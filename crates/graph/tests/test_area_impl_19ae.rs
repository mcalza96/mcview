//! T-RUST-19AE (lado grafo):
//! (c) `fn` con `#[test]` (o bajo `#[cfg(test)]`) en `src/` es área test:
//! raíz viva pero nunca producto (ni DEAD ni ALIVE_PRODUCT).
//! (d) tipos y fns asociados de un `impl Trait for T` viven si el impl lo
//! está (aquí: el tipo implementado está vivo por el producto).
//!
//! Candados (rojos en main por aserción: en main el `#[test]` en producto
//! productizaba, y el tipo asociado moría con el trait sin uso).
//! Nombres sintéticos (`_ae`); hechos a mano como en `impl_externo_19m`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::{Config, FileFacts, ImplMethod, RefSite, SymbolFact};
use mcview_graph::build;

fn config(producto: Vec<String>) -> Config {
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
        product_dirs: producto,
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

fn metodo(linea: u32, nombre: &str, rasgo: &str) -> ImplMethod {
    ImplMethod {
        line: linea,
        name: nombre.to_owned(),
        trait_name: rasgo.to_owned(),
        trait_path: rasgo.to_owned(),
    }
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

#[test]
fn el_test_en_src_es_area_test_nunca_dead_de_producto() {
    // `prueba_ae` lleva `#[test]` (decorador `test`) y vive bajo un
    // `product_dirs`: en main sembraba raíz de producto (ALIVE_PRODUCT);
    // con 19AE (c) es raíz test: viva pero ALIVE_NOT_PRODUCT. `ayuda_ae`
    // (usada por el producto) sigue ALIVE_PRODUCT y `huerfana_ae` (sin
    // uso ni marca) sigue DEAD: ni todo-vivo ni todo-muerto.
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 10)],
        ref_sites: vec![site(3, "ayuda_ae", "src::lib_ae::ayuda_ae")],
        ..Default::default()
    };
    let lib = FileFacts {
        symbols: vec![
            sym("ayuda_ae", "function", 1, 5),
            sym("prueba_ae", "function", 7, 12),
            sym("huerfana_ae", "function", 14, 18),
        ],
        decorators: vec![mcview_facts::DecoratorEntry {
            line: 7,
            name: "prueba_ae".to_owned(),
            decorators: vec!["test".to_owned()],
        }],
        ref_sites: vec![site(9, "ayuda_ae", "src::lib_ae::ayuda_ae")],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("bin.rs".to_owned(), bin);
    map.insert("src/lib_ae.rs".to_owned(), lib);
    let g = build(
        &map,
        &config(vec!["bin.rs".to_owned(), "src/lib_ae.rs".to_owned()]),
    );

    let prueba = nivel(&g, "src/lib_ae.rs:7:prueba_ae");
    assert!(
        prueba.contains(&"ALIVE_NOT_PRODUCT"),
        "el #[test] en src/ vive como área test: {prueba:?}"
    );
    assert!(
        !prueba.contains(&"ALIVE_PRODUCT")
            && !prueba.contains(&"ALIVE_PRODUCT_WEAK"),
        "el #[test] en src/ nunca es producto: {prueba:?}"
    );
    let ayuda = nivel(&g, "src/lib_ae.rs:1:ayuda_ae");
    assert!(
        ayuda.contains(&"ALIVE_PRODUCT"),
        "la ayuda usada por el producto sigue siéndolo: {ayuda:?}"
    );
    let huerfana = nivel(&g, "src/lib_ae.rs:14:huerfana_ae");
    assert!(
        huerfana.contains(&"DEAD_CANDIDATE"),
        "la suelta sin uso ni marca sigue DEAD: {huerfana:?}"
    );
}

#[test]
fn los_asociados_del_impl_viven_si_el_impl_vive() {
    // `RasgoAe` propio nunca usado (`dyn`/cotas: nadie lo nombra); el impl
    // vive porque `TipoAe` lo usa el producto. En main `rinde_ae` y
    // `ProductoAe` morían (el trait no arrastra); con 19AE (d) el tipo
    // dueño y el destino compartido del bloque los mantienen vivos.
    // `senuelo_ae` (libre, sin uso) sigue DEAD.
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 10)],
        ref_sites: vec![site(3, "TipoAe", "lib_ae::TipoAe")],
        ..Default::default()
    };
    let lib = FileFacts {
        symbols: vec![
            sym("RasgoAe", "type", 1, 6),
            sym("TipoAe", "type", 8, 12),
            sym("rinde_ae", "function", 15, 20),
            sym("ProductoAe", "type", 14, 14),
            sym("senuelo_ae", "function", 22, 26),
        ],
        impl_methods: vec![
            metodo(15, "rinde_ae", "RasgoAe"),
            metodo(14, "ProductoAe", "RasgoAe"),
        ],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("bin.rs".to_owned(), bin);
    map.insert("lib_ae.rs".to_owned(), lib);
    let g = build(
        &map,
        &config(vec!["bin.rs".to_owned(), "lib_ae.rs".to_owned()]),
    );

    for id in ["lib_ae.rs:15:rinde_ae", "lib_ae.rs:14:ProductoAe"] {
        let n = nivel(&g, id);
        assert!(
            !n.contains(&"DEAD_CANDIDATE"),
            "el asociado del impl vivo no debe ser DEAD ({id}): {n:?}"
        );
    }
    let senuelo = nivel(&g, "lib_ae.rs:22:senuelo_ae");
    assert!(
        senuelo.contains(&"DEAD_CANDIDATE"),
        "la libre sin uso sigue DEAD: {senuelo:?}"
    );
}

#[test]
fn dos_impls_del_mismo_trait_no_se_cruzan() {
    // Dos bloques `impl RasgoAe` (para `TipoVivoAe` y `TipoMuertoAe`) en el
    // mismo archivo comparten (archivo, trait): sin partir por dueño, la
    // estrella cruzaría los bloques y el impl muerto reviviría por el vivo
    // (falso positivo). Solo el producto usa `TipoVivoAe`.
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 10)],
        ref_sites: vec![site(3, "TipoVivoAe", "lib_ae::TipoVivoAe")],
        ..Default::default()
    };
    let lib = FileFacts {
        symbols: vec![
            sym("RasgoAe", "type", 1, 6),
            sym("TipoVivoAe", "type", 8, 12),
            sym("rinde_vivo_ae", "function", 15, 20),
            sym("ProductoVivoAe", "type", 14, 14),
            sym("TipoMuertoAe", "type", 22, 26),
            sym("rinde_muerto_ae", "function", 29, 34),
            sym("ProductoMuertoAe", "type", 28, 28),
        ],
        impl_methods: vec![
            metodo(15, "rinde_vivo_ae", "RasgoAe"),
            metodo(14, "ProductoVivoAe", "RasgoAe"),
            metodo(29, "rinde_muerto_ae", "RasgoAe"),
            metodo(28, "ProductoMuertoAe", "RasgoAe"),
        ],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("bin.rs".to_owned(), bin);
    map.insert("lib_ae.rs".to_owned(), lib);
    let g = build(
        &map,
        &config(vec!["bin.rs".to_owned(), "lib_ae.rs".to_owned()]),
    );

    for id in ["lib_ae.rs:15:rinde_vivo_ae", "lib_ae.rs:14:ProductoVivoAe"] {
        let n = nivel(&g, id);
        assert!(
            !n.contains(&"DEAD_CANDIDATE"),
            "el asociado del impl vivo no debe ser DEAD ({id}): {n:?}"
        );
    }
    for id in [
        "lib_ae.rs:29:rinde_muerto_ae",
        "lib_ae.rs:28:ProductoMuertoAe",
    ] {
        let n = nivel(&g, id);
        assert!(
            n.contains(&"DEAD_CANDIDATE"),
            "el asociado del impl muerto sigue DEAD ({id}): {n:?}"
        );
    }
}
