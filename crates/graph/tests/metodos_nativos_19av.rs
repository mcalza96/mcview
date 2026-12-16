//! Candados (a)-(e) de T-RUST-19AV: una llamada por receptor a un método
//! nativo sin evidencia de tipo no reparte aristas entre los homónimos del
//! repo, pero todo lo que hoy angosta el destino sigue igual.
//!
//! (a) `Pila::push` sin llamadas queda DEAD aunque otro archivo haga
//!     `v.push(1)`;
//! (b) el homónimo del mismo archivo sigue vivo;
//! (c) la ruta calificada `Pila::push` sigue viva;
//! (d) un método no nativo (`recalcular`) sigue repartiendo igual;
//! (e) el despacho por trait propio (`dyn MiTrait` + `.push()`) no cambia.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::{Config, FileFacts, RefSite, SymbolFact};
use mcview_graph::build;

fn config(caller: &str) -> Config {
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
        product_dirs: vec![caller.to_owned()],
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
        surfaces: [("bin".to_owned(), vec![format!("{caller}:usar")])]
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
        ..Default::default()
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

fn site(line: u32, name: &str, path: &str, lexico: bool) -> RefSite {
    RefSite {
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico,
        path: path.to_owned(),
    }
}

/// Llamada por receptor sobre un receptor concreto (`s.m()`): el extractor
/// la marca no léxica y sin ruta (T-RUST-04Q4).
fn receptor(line: u32, name: &str) -> RefSite {
    site(line, name, "", false)
}

fn nivel(g: &mcview_graph::Graph, id: &str) -> Vec<&'static str> {
    g.levels()
        .iter()
        .filter(|(_, ids)| ids.contains(id))
        .map(|(k, _)| match k.as_str() {
            "ALIVE_PRODUCT_WEAK" => "ALIVE_PRODUCT_WEAK",
            "ALIVE_PRODUCT" => "ALIVE_PRODUCT",
            "ALIVE_NOT_PRODUCT" => "ALIVE_NOT_PRODUCT",
            "ALIVE_BY_NESTING" => "ALIVE_BY_NESTING",
            _ => "DEAD_CANDIDATE",
        })
        .collect()
}

fn mapa(files: Vec<(&str, FileFacts)>) -> BTreeMap<String, FileFacts> {
    files
        .into_iter()
        .map(|(rel, facts)| (rel.to_owned(), facts))
        .collect()
}

/// (a) `Pila::push` no tiene llamadas y en otro archivo se llama `push` por
/// receptor sobre un valor de tipo desconocido (`v.push(1)`): el nombre es
/// nativo y no hay evidencia que angoste el destino, así que no hay arista
/// y `Pila::push` es DEAD.
#[test]
fn receptor_nativo_sin_evidencia_no_mantiene_vivo_al_homonimo() {
    let otro = FileFacts {
        symbols: vec![sym("usar", "function", 1, 10)],
        ref_sites: vec![receptor(3, "push")],
        ..Default::default()
    };
    let pila = FileFacts {
        symbols: vec![sym("Pila", "type", 1, 2), sym("push", "function", 3, 6)],
        ..Default::default()
    };
    let util = FileFacts {
        symbols: vec![sym("push", "function", 1, 4)],
        ..Default::default()
    };
    let g = build(&mapa(vec![("otro.rs", otro), ("pila.rs", pila), ("util.rs", util)]), &config("otro.rs"));

    assert!(
        nivel(&g, "pila.rs:3:push").contains(&"DEAD_CANDIDATE"),
        "Pila::push sin llamadas no debe vivir por un Vec::push ajeno: {:?}",
        nivel(&g, "pila.rs:3:push")
    );
    assert!(
        nivel(&g, "util.rs:1:push").contains(&"DEAD_CANDIDATE"),
        "el otro homónimo tampoco recibe la arista: {:?}",
        nivel(&g, "util.rs:1:push")
    );
}

/// (b) El homónimo del mismo archivo sigue vivo: `p.push()` en el archivo
/// que define `Pila` angosta el destino y el método no es DEAD.
#[test]
fn homonimo_del_mismo_archivo_sigue_vivo() {
    let pila = FileFacts {
        symbols: vec![
            sym("Pila", "type", 1, 2),
            sym("push", "function", 3, 6),
            sym("usar", "function", 10, 20),
        ],
        ref_sites: vec![receptor(12, "push")],
        ..Default::default()
    };
    let g = build(&mapa(vec![("pila.rs", pila)]), &config("pila.rs"));

    assert!(
        !nivel(&g, "pila.rs:3:push").contains(&"DEAD_CANDIDATE"),
        "el homónimo del mismo archivo sigue vivo: {:?}",
        nivel(&g, "pila.rs:3:push")
    );
}

/// (c) La ruta calificada por tipo (`Pila::push(&mut p)`) sigue viva aunque
/// haya otros homónimos.
#[test]
fn ruta_calificada_sigue_viva() {
    let otro = FileFacts {
        symbols: vec![sym("usar", "function", 1, 10)],
        ref_sites: vec![site(3, "push", "Pila::push", false)],
        ..Default::default()
    };
    let pila = FileFacts {
        symbols: vec![sym("Pila", "type", 1, 2), sym("push", "function", 3, 6)],
        ..Default::default()
    };
    let util = FileFacts {
        symbols: vec![sym("push", "function", 1, 4)],
        ..Default::default()
    };
    let g = build(&mapa(vec![("otro.rs", otro), ("pila.rs", pila), ("util.rs", util)]), &config("otro.rs"));

    assert!(
        !nivel(&g, "pila.rs:3:push").contains(&"DEAD_CANDIDATE"),
        "la ruta calificada mantiene vivo el método: {:?}",
        nivel(&g, "pila.rs:3:push")
    );
}

/// (d) Un método no nativo sigue repartiendo como hoy: dos `recalcular` y
/// una llamada por receptor dejan a ambos vivos, débiles (ambiguo).
#[test]
fn metodo_no_nativo_sigue_repartiendo() {
    let otro = FileFacts {
        symbols: vec![sym("usar", "function", 1, 10)],
        ref_sites: vec![receptor(3, "recalcular")],
        ..Default::default()
    };
    let a = FileFacts {
        symbols: vec![sym("recalcular", "function", 1, 5)],
        ..Default::default()
    };
    let b = FileFacts {
        symbols: vec![sym("recalcular", "function", 1, 5)],
        ..Default::default()
    };
    let g = build(&mapa(vec![("otro.rs", otro), ("a.rs", a), ("b.rs", b)]), &config("otro.rs"));

    for id in ["a.rs:1:recalcular", "b.rs:1:recalcular"] {
        assert_eq!(
            nivel(&g, id),
            vec!["ALIVE_PRODUCT_WEAK"],
            "sin cambio de niveles: {id}"
        );
    }
}

/// (e) Despacho por trait propio (`dyn MiTrait` + `.push()`): el sitio llega
/// con la ruta del trait y todos los `impl` posibles siguen vivos.
#[test]
fn despacho_por_trait_propio_no_cambia() {
    let otro = FileFacts {
        symbols: vec![sym("usar", "function", 1, 10)],
        ref_sites: vec![site(3, "push", "MiTrait::push", false)],
        ..Default::default()
    };
    let decl = FileFacts {
        symbols: vec![sym("MiTrait", "type", 1, 5), sym("push", "function", 2, 4)],
        ..Default::default()
    };
    let a = FileFacts {
        symbols: vec![sym("push", "function", 1, 5)],
        ..Default::default()
    };
    let b = FileFacts {
        symbols: vec![sym("push", "function", 1, 5)],
        ..Default::default()
    };
    let g = build(
        &mapa(vec![
            ("otro.rs", otro),
            ("decl.rs", decl),
            ("a.rs", a),
            ("b.rs", b),
        ]),
        &config("otro.rs"),
    );

    for id in ["a.rs:1:push", "b.rs:1:push"] {
        assert!(
            !nivel(&g, id).contains(&"DEAD_CANDIDATE"),
            "el despacho por trait sigue repartiendo: {id} {:?}",
            nivel(&g, id)
        );
    }
}
