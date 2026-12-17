//! T-RUST-19BF: una ruta `X::m` se resuelve por el dueño exacto del `impl`
//! (AST: `method_owners`) o por el trait `X` (`impl_methods`), no entre todos
//! los homónimos de `m`.
//!
//! Candados (a)-(h) del ticket:
//! (a) `Pila::new()` con `impl Pila` e `impl Otra` ⇒ solo `Pila::new`, firme
//!     si `Pila` es único;
//! (b) `Vec::new()` / `String::from(x)` con dueños conocidos ajenos ⇒ ninguna
//!     arista;
//! (c) `Trait::m` ⇒ a los `impl Trait for _` (débiles), no a otros `m`;
//! (d) `Self::m()` dentro de `impl Pila` ⇒ `Pila::m`;
//! (e) dueño desconocido (método en macro) ⇒ sigue débil;
//! (f) dos `struct Pila` ⇒ nada firme, débil a ambos;
//! (g) el dueño es el `impl` que envuelve, no el `type` anterior del archivo;
//! (h) `impl<T> Trait for Wrapper<T>` ⇒ dueño `Wrapper`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::{Config, FileFacts, ImplMethod, MethodOwner, RefSite, SymbolFact};
use mcview_graph::{build, Graph};

fn config() -> Config {
    Config {
        name: "fixture".to_owned(),
        root: PathBuf::from("."),
        language: "rust".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        plugin_entrypoints: Default::default(),
        root_dirs: Vec::new(),
        product_dirs: Vec::new(),
        external_dirs: Vec::new(),
        excluded_patterns: Vec::new(),
        ignored_dirs: BTreeSet::new(),
        areas: BTreeMap::new(),
        modules: BTreeMap::new(),
        crosscutting_modules: Vec::new(),
        exclude_duplicates: Vec::new(),
        seams: toml::Value::Table(Default::default()),
        services: toml::Value::Table(Default::default()),
        observability: Vec::new(),
        transport: Vec::new(),
        locks: Vec::new(),
        surfaces: [("bin".to_owned(), vec!["bin.rs:arrancar".to_owned()])]
            .into_iter()
            .collect(),
        dispatch: toml::Value::Table(Default::default()),
        min_statements: 4,
        min_statements_block: 3,
        jaccard_threshold: 0.80,
        primitives: Default::default(),
        generated_dirs: mcview_facts::generated::DEFAULT_GENERATED_DIRS
            .iter()
            .map(|s| s.to_string())
            .collect(),
        generated_files: mcview_facts::generated::DEFAULT_GENERATED_FILES
            .iter()
            .map(|s| s.to_string())
            .collect(),
        latency_sinks: Default::default(),
    }
}

fn sym(name: &str, kind: &str, line: u32, end: u32) -> SymbolFact {
    SymbolFact {
        name: name.to_owned(),
        kind: kind.to_owned(),
        line,
        end,
        module: String::new(),
    }
}

fn site(line: u32, name: &str, path: &str) -> RefSite {
    RefSite {
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: true,
        path: path.to_owned(),
    }
}

fn dueno(line: u32, name: &str, owner: &str) -> MethodOwner {
    MethodOwner {
        line,
        name: name.to_owned(),
        owner: owner.to_owned(),
    }
}

fn impl_de(line: u32, name: &str, rasgo: &str) -> ImplMethod {
    ImplMethod {
        line,
        name: name.to_owned(),
        trait_name: rasgo.to_owned(),
        trait_path: rasgo.to_owned(),
    }
}

fn aristas(g: &Graph, src: &str) -> BTreeSet<String> {
    g.edges.get(src).cloned().unwrap_or_default()
}

fn firmes(g: &Graph, src: &str) -> BTreeSet<String> {
    g.strong_edges.get(src).cloned().unwrap_or_default()
}

fn grafo(files: &[(&str, FileFacts)]) -> Graph {
    let map: BTreeMap<String, FileFacts> = files
        .iter()
        .map(|(rel, f)| ((*rel).to_owned(), f.clone()))
        .collect();
    build(&map, &config())
}

const BIN: &str = "bin.rs:1:arrancar";

#[test]
fn candado_a_pila_new_solo_a_pila() {
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(3, "new", "Pila::new")],
        ..Default::default()
    };
    let pila = FileFacts {
        symbols: vec![sym("Pila", "type", 1, 10), sym("new", "function", 2, 5)],
        method_owners: vec![dueno(2, "new", "Pila")],
        ..Default::default()
    };
    let otra = FileFacts {
        symbols: vec![sym("Otra", "type", 1, 10), sym("new", "function", 2, 5)],
        method_owners: vec![dueno(2, "new", "Otra")],
        ..Default::default()
    };
    let g = grafo(&[("bin.rs", bin), ("pila.rs", pila), ("otra.rs", otra)]);

    assert!(
        aristas(&g, BIN).contains("pila.rs:2:new"),
        "Pila::new llega a Pila::new: {:?}",
        aristas(&g, BIN)
    );
    assert!(
        !aristas(&g, BIN).contains("otra.rs:2:new"),
        "Pila::new no llega a Otra::new: {:?}",
        aristas(&g, BIN)
    );
    assert!(
        firmes(&g, BIN).contains("pila.rs:2:new"),
        "con Pila único la arista es firme: {:?}",
        firmes(&g, BIN)
    );
}

#[test]
fn candado_extra_alias_del_tipo_en_la_ruta() {
    // `use pila::Pila as Stack;` y una llamada `Stack::new()`: el alias se
    // lee como el tipo real, igual que en `name` (defs.rs de ripgrep llama
    // `Separator::new` con `use …::ContextSeparator as Separator`).
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(3, "new", "Stack::new")],
        alias: [("Stack".to_owned(), "Pila".to_owned())].into_iter().collect(),
        ..Default::default()
    };
    let pila = FileFacts {
        symbols: vec![sym("Pila", "type", 1, 10), sym("new", "function", 2, 5)],
        method_owners: vec![dueno(2, "new", "Pila")],
        ..Default::default()
    };
    let otra = FileFacts {
        symbols: vec![sym("Otra", "type", 1, 10), sym("new", "function", 2, 5)],
        method_owners: vec![dueno(2, "new", "Otra")],
        ..Default::default()
    };
    let g = grafo(&[("bin.rs", bin), ("pila.rs", pila), ("otra.rs", otra)]);

    assert!(
        aristas(&g, BIN).contains("pila.rs:2:new"),
        "Stack::new (alias de Pila) llega a Pila::new: {:?}",
        aristas(&g, BIN)
    );
    assert!(
        !aristas(&g, BIN).contains("otra.rs:2:new"),
        "Stack::new no llega a Otra::new: {:?}",
        aristas(&g, BIN)
    );
}

#[test]
fn candado_b_tipo_externo_no_deja_arista() {
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(3, "new", "Vec::new"), site(4, "from", "String::from")],
        ..Default::default()
    };
    let pila = FileFacts {
        symbols: vec![sym("Pila", "type", 1, 10), sym("new", "function", 2, 5)],
        method_owners: vec![dueno(2, "new", "Pila")],
        ..Default::default()
    };
    let otra = FileFacts {
        symbols: vec![sym("Otra", "type", 1, 10), sym("new", "function", 2, 5)],
        method_owners: vec![dueno(2, "new", "Otra")],
        ..Default::default()
    };
    let a = FileFacts {
        symbols: vec![sym("A", "type", 1, 10), sym("from", "function", 2, 5)],
        method_owners: vec![dueno(2, "from", "A")],
        ..Default::default()
    };
    let b = FileFacts {
        symbols: vec![sym("B", "type", 1, 10), sym("from", "function", 2, 5)],
        method_owners: vec![dueno(2, "from", "B")],
        ..Default::default()
    };
    let g = grafo(&[
        ("bin.rs", bin),
        ("pila.rs", pila),
        ("otra.rs", otra),
        ("a.rs", a),
        ("b.rs", b),
    ]);

    assert!(
        aristas(&g, BIN).is_empty(),
        "Vec::new y String::from no reparten a homónimos con otro dueño: {:?}",
        aristas(&g, BIN)
    );
}

#[test]
fn candado_c_trait_despacha_a_sus_impls() {
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(3, "m", "Trait::m")],
        ..Default::default()
    };
    let a = FileFacts {
        symbols: vec![sym("A", "type", 1, 10), sym("m", "function", 2, 5)],
        method_owners: vec![dueno(2, "m", "A")],
        impl_methods: vec![impl_de(2, "m", "Trait")],
        ..Default::default()
    };
    let b = FileFacts {
        symbols: vec![sym("B", "type", 1, 10), sym("m", "function", 2, 5)],
        method_owners: vec![dueno(2, "m", "B")],
        impl_methods: vec![impl_de(2, "m", "Trait")],
        ..Default::default()
    };
    let c = FileFacts {
        symbols: vec![sym("C", "type", 1, 10), sym("m", "function", 2, 5)],
        method_owners: vec![dueno(2, "m", "C")],
        ..Default::default()
    };
    let g = grafo(&[("bin.rs", bin), ("a.rs", a), ("b.rs", b), ("c.rs", c)]);

    let e = aristas(&g, BIN);
    assert!(e.contains("a.rs:2:m"), "Trait::m alcanza a A::m: {e:?}");
    assert!(e.contains("b.rs:2:m"), "Trait::m alcanza a B::m: {e:?}");
    assert!(
        !e.contains("c.rs:2:m"),
        "Trait::m no alcanza a un m sin el trait: {e:?}"
    );
    assert!(
        firmes(&g, BIN).is_empty(),
        "el despacho por trait es débil: {:?}",
        firmes(&g, BIN)
    );
}

#[test]
fn candado_d_self_dentro_del_impl() {
    let pila = FileFacts {
        symbols: vec![
            sym("Pila", "type", 1, 30),
            sym("metodo", "function", 10, 20),
            sym("m", "function", 12, 15),
        ],
        ref_sites: vec![site(11, "m", "Self::m")],
        method_owners: vec![dueno(10, "metodo", "Pila"), dueno(12, "m", "Pila")],
        ..Default::default()
    };
    let otra = FileFacts {
        symbols: vec![sym("Otra", "type", 1, 10), sym("m", "function", 2, 5)],
        method_owners: vec![dueno(2, "m", "Otra")],
        ..Default::default()
    };
    let g = grafo(&[("pila.rs", pila), ("otra.rs", otra)]);

    let src = "pila.rs:10:metodo";
    assert!(
        aristas(&g, src).contains("pila.rs:12:m"),
        "Self::m dentro de impl Pila llega a Pila::m: {:?}",
        aristas(&g, src)
    );
    assert!(
        !aristas(&g, src).contains("otra.rs:2:m"),
        "Self::m no llega a Otra::m: {:?}",
        aristas(&g, src)
    );
}

#[test]
fn candado_e_dueno_desconocido_sigue_debil() {
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(3, "m", "Algo::m")],
        ..Default::default()
    };
    let algo = FileFacts {
        symbols: vec![sym("Algo", "type", 1, 10)],
        ..Default::default()
    };
    // Método generado por macro: el extractor no ve el `impl`, no hay dueño.
    let generado = FileFacts {
        symbols: vec![sym("m", "function", 1, 5)],
        ..Default::default()
    };
    let otra = FileFacts {
        symbols: vec![sym("Otra", "type", 1, 10), sym("m", "function", 2, 5)],
        method_owners: vec![dueno(2, "m", "Otra")],
        ..Default::default()
    };
    let g = grafo(&[
        ("bin.rs", bin),
        ("algo.rs", algo),
        ("generado.rs", generado),
        ("otra.rs", otra),
    ]);

    assert!(
        aristas(&g, BIN).contains("generado.rs:1:m"),
        "sin dueño el candidato se mantiene: {:?}",
        aristas(&g, BIN)
    );
    assert!(
        !aristas(&g, BIN).contains("otra.rs:2:m"),
        "la ruta Algo::m no reparte a Otra::m: {:?}",
        aristas(&g, BIN)
    );
    assert!(
        !firmes(&g, BIN).contains("generado.rs:1:m"),
        "sin dueño la arista es débil: {:?}",
        firmes(&g, BIN)
    );
}

#[test]
fn candado_f_dos_pilas_no_dan_arista_firme() {
    // Dos `struct Pila` en módulos distintos, cada una con su `impl`.
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(3, "m", "Pila::m")],
        ..Default::default()
    };
    let pila_a = FileFacts {
        symbols: vec![sym("Pila", "type", 1, 10), sym("m", "function", 2, 5)],
        method_owners: vec![dueno(2, "m", "Pila")],
        ..Default::default()
    };
    let pila_b = FileFacts {
        symbols: vec![sym("Pila", "type", 1, 10), sym("m", "function", 2, 5)],
        method_owners: vec![dueno(2, "m", "Pila")],
        ..Default::default()
    };
    let g = grafo(&[("bin.rs", bin), ("a.rs", pila_a), ("b.rs", pila_b)]);
    let e = aristas(&g, BIN);
    assert!(e.contains("a.rs:2:m") && e.contains("b.rs:2:m"), "{e:?}");
    assert!(
        firmes(&g, BIN).is_empty(),
        "con dos Pila no hay arista firme: {:?}",
        firmes(&g, BIN)
    );

    // Un solo método `m` pero dos tipos `Pila`: tampoco firme.
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(3, "m", "Pila::m")],
        ..Default::default()
    };
    let pila_a = FileFacts {
        symbols: vec![sym("Pila", "type", 1, 10), sym("m", "function", 2, 5)],
        method_owners: vec![dueno(2, "m", "Pila")],
        ..Default::default()
    };
    let pila_b = FileFacts {
        symbols: vec![sym("Pila", "type", 1, 10)],
        ..Default::default()
    };
    let g = grafo(&[("bin.rs", bin), ("a.rs", pila_a), ("b.rs", pila_b)]);
    assert!(aristas(&g, BIN).contains("a.rs:2:m"));
    assert!(
        firmes(&g, BIN).is_empty(),
        "Pila homónima en dos módulos ⇒ débil: {:?}",
        firmes(&g, BIN)
    );
}

#[test]
fn candado_g_dueno_es_el_impl_no_el_tipo_anterior() {
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(3, "metodo", "X::metodo")],
        ..Default::default()
    };
    // En x.rs, `Y` aparece antes del método de `impl X`: la heurística
    // posicional diría Y; el AST dice X.
    let x = FileFacts {
        symbols: vec![
            sym("X", "type", 1, 40),
            sym("Y", "type", 10, 12),
            sym("metodo", "function", 14, 20),
        ],
        method_owners: vec![dueno(14, "metodo", "X")],
        ..Default::default()
    };
    let y = FileFacts {
        symbols: vec![sym("Y", "type", 1, 10), sym("metodo", "function", 2, 5)],
        method_owners: vec![dueno(2, "metodo", "Y")],
        ..Default::default()
    };
    let g = grafo(&[("bin.rs", bin), ("x.rs", x), ("y.rs", y)]);

    assert!(
        aristas(&g, BIN).contains("x.rs:14:metodo"),
        "X::metodo llega al método de impl X: {:?}",
        aristas(&g, BIN)
    );
    assert!(
        !aristas(&g, BIN).contains("y.rs:2:metodo"),
        "X::metodo no llega al método de impl Y: {:?}",
        aristas(&g, BIN)
    );
}

#[test]
fn candado_h_impl_generico_dueno_es_la_cabeza() {
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 20)],
        ref_sites: vec![site(3, "m", "Wrapper::m")],
        ..Default::default()
    };
    let wrapper = FileFacts {
        symbols: vec![
            sym("Wrapper", "type", 1, 40),
            sym("m", "function", 10, 12),
        ],
        method_owners: vec![dueno(10, "m", "Wrapper")],
        impl_methods: vec![impl_de(10, "m", "Trait")],
        ..Default::default()
    };
    let otra = FileFacts {
        symbols: vec![sym("Otra", "type", 1, 10), sym("m", "function", 2, 5)],
        method_owners: vec![dueno(2, "m", "Otra")],
        ..Default::default()
    };
    let g = grafo(&[("bin.rs", bin), ("wrapper.rs", wrapper), ("otra.rs", otra)]);

    assert!(
        aristas(&g, BIN).contains("wrapper.rs:10:m"),
        "Wrapper::m alcanza a impl<T> Trait for Wrapper<T>: {:?}",
        aristas(&g, BIN)
    );
    assert!(
        firmes(&g, BIN).contains("wrapper.rs:10:m"),
        "Wrapper único ⇒ firme: {:?}",
        firmes(&g, BIN)
    );
    assert!(
        !aristas(&g, BIN).contains("otra.rs:2:m"),
        "Wrapper::m no llega a Otra::m: {:?}",
        aristas(&g, BIN)
    );
}
