//! Despacho por trait en el lado Rust (T-RUST-04Q4): un sitio con ruta
//! calificada por trait (`Ejecutor::titular`) o por tipo (`Efectos::fabrica`)
//! es evidencia de despacho, no una lectura de local — aunque el llamante
//! ligue un local con el mismo nombre (`let titular = ejecutor.titular(..)`),
//! el recorte por locales no debe suprimirlo. Sin esa regla el método del
//! `impl Trait` (y su cadena) queda DEAD_CANDIDATE; con ella queda ALIVE
//! débil (débil si el nombre es ambiguo: varios `titular`). Un sitio pelado
//! o resuelto por módulo sí sigue sujeto al recorte (candado `secreto`).
//!
//! El segundo test fija la paridad de método con el puente 04Q3: el
//! marcador `test` siembra raíz, y es producto solo en directorios de
//! producto (en `rs.py` el test se mapeaba a `root_module`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_facts::{Config, DecoratorEntry, FileFacts, LocaleScope, RefSite, SymbolFact};
use mcview_graph::build;

fn config() -> Config {
    Config {
        name: "fixture".to_owned(),
        root: PathBuf::from("."),
        language: "rust".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        root_dirs: Vec::new(),
        product_dirs: vec!["motor.rs".to_owned(), "efectos.rs".to_owned()],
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
        surfaces: [(
            "bin".to_owned(),
            vec!["motor.rs:pasar".to_owned()],
        )]
        .into_iter()
        .collect(),
        dispatch: toml::Value::Table(Default::default()),
        min_statements: 4,
        min_statements_block: 3,
        jaccard_threshold: 0.80,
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
fn despacho_por_trait_no_lo_recorta_el_local_homonimo() {
    // `pasar` (producto, raíz por superficie) llama por el trait y además
    // liga un local `titular`: el sitio `Ejecutor::titular` no es la lectura
    // de ese local. `titular` existe dos veces (decl en decl.rs, impl en
    // efectos.rs): el nombre es ambiguo, así que la arista es débil.
    // La declaración del trait vive en otro archivo (T-RUST-07F): con la
    // preferencia por el mismo archivo de `_refer_rust`, un homónimo en el
    // archivo del llamante se queda con el sitio —espejo exacto del puente
    // Python— y el despacho solo rescata `impl`s cuando no hay homónimo
    // local. El candado de este test es el recorte por local, no ese caso.
    let motor = FileFacts {
        symbols: vec![
            sym("pasar", "function", 1, 20),
            sym("secreto", "function", 40, 45),
        ],
        locales: vec![LocaleScope {
            line: 1,
            name: "pasar".to_owned(),
            names: vec!["titular".to_owned(), "fabrica".to_owned(), "secreto".to_owned()],
        }],
        ref_sites: vec![
            site(3, "titular", "Ejecutor::titular"),
            site(4, "fabrica", "Efectos::fabrica"),
            site(5, "secreto", "motor::secreto"),
        ],
        ..Default::default()
    };
    let efectos = FileFacts {
        symbols: vec![
            sym("titular", "function", 1, 10),
            sym("dev_titular_terminado", "function", 12, 15),
        ],
        ref_sites: vec![site(2, "dev_titular_terminado", "")],
        ..Default::default()
    };
    let fabrica = FileFacts {
        symbols: vec![sym("fabrica", "function", 1, 5)],
        ..Default::default()
    };
    let decl = FileFacts {
        symbols: vec![sym("titular", "function", 1, 3)],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("motor.rs".to_owned(), motor);
    map.insert("efectos.rs".to_owned(), efectos);
    map.insert("fabrica.rs".to_owned(), fabrica);
    map.insert("decl.rs".to_owned(), decl);
    let g = build(&map, &config());

    let impl_titular = "efectos.rs:1:titular";
    assert!(
        !nivel(&g, impl_titular).contains(&"DEAD_CANDIDATE"),
        "el impl de trait llamado por el trait no debe ser DEAD: {:?}",
        nivel(&g, impl_titular)
    );
    assert!(
        nivel(&g, impl_titular).contains(&"ALIVE_PRODUCT_WEAK"),
        "sin prueba de construcción por símbolo: ALIVE débil: {:?}",
        nivel(&g, impl_titular)
    );
    assert!(
        !nivel(&g, "efectos.rs:12:dev_titular_terminado").contains(&"DEAD_CANDIDATE"),
        "la cadena que cuelga del impl tampoco debe ser DEAD: {:?}",
        nivel(&g, "efectos.rs:12:dev_titular_terminado")
    );
    assert!(
        nivel(&g, "fabrica.rs:1:fabrica").contains(&"ALIVE_PRODUCT"),
        "la llamada calificada por tipo con destino único es fuerte: {:?}",
        nivel(&g, "fabrica.rs:1:fabrica")
    );
    // Candado: el sitio resuelto por módulo sí lo recorta el local homónimo.
    assert!(
        nivel(&g, "motor.rs:40:secreto").contains(&"DEAD_CANDIDATE"),
        "un sitio sin calificar por trait/tipo sigue sujeto al local: {:?}",
        nivel(&g, "motor.rs:40:secreto")
    );
}

#[test]
fn test_siembra_raiz_y_es_producto_solo_en_producto() {
    let mut cfg = config();
    cfg.root_decorators = ["test".to_owned()].into_iter().collect();
    cfg.product_dirs = vec!["src/".to_owned()];
    cfg.surfaces = BTreeMap::new();
    let en_src = FileFacts {
        symbols: vec![sym("prueba_src", "function", 1, 5)],
        decorators: vec![DecoratorEntry {
            line: 1,
            name: "prueba_src".to_owned(),
            decorators: vec!["test".to_owned()],
        }],
        ..Default::default()
    };
    let en_tests = FileFacts {
        symbols: vec![sym("prueba_tests", "function", 1, 5)],
        decorators: vec![DecoratorEntry {
            line: 1,
            name: "prueba_tests".to_owned(),
            decorators: vec!["test".to_owned()],
        }],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("src/modulo.rs".to_owned(), en_src);
    map.insert("tests/integracion.rs".to_owned(), en_tests);
    let g = build(&map, &cfg);
    assert!(
        nivel(&g, "src/modulo.rs:1:prueba_src").contains(&"ALIVE_PRODUCT"),
        "test en src es raíz de producto: {:?}",
        nivel(&g, "src/modulo.rs:1:prueba_src")
    );
    assert!(
        nivel(&g, "tests/integracion.rs:1:prueba_tests").contains(&"ALIVE_NOT_PRODUCT"),
        "test en tests/ es raíz sin producto: {:?}",
        nivel(&g, "tests/integracion.rs:1:prueba_tests")
    );
}
