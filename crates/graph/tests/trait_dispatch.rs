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
        plugin_entrypoints: Default::default(),
        root_dirs: Vec::new(),
        product_dirs: vec!["motor.rs".to_owned(), "efectos.rs".to_owned()],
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

fn site(line: u32, name: &str, path: &str) -> RefSite {
    RefSite {
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: true,
        path: path.to_owned(),
    }
}

fn site_call(line: u32, name: &str, path: &str) -> RefSite {
    // Llamada por receptor: el extractor la marca no léxica (T-RUST-04Q4).
    RefSite {
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: false,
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

/// T-RUST-16C: el método de un `impl Trait for T` vive si el trait tiene un
/// sitio de llamada vivo por despacho (`dyn Trait`), aunque el receptor
/// concreto no se resuelva. El caso que el 04Q4 no cubría: la declaración
/// del trait vive en el MISMO archivo que el llamante, y la preferencia por
/// el homónimo del mismo archivo se quedaba con el sitio —el impl de otro
/// archivo quedaba DEAD aunque `pasar` lo despacha vía `dyn Regable`.
/// Candado (b): el método de otro trait que nadie llama sigue DEAD.
#[test]
fn impl_via_dyn_vive_aunque_la_declaracion_este_en_el_archivo_llamante() {
    let motor = FileFacts {
        symbols: vec![
            sym("Regable", "type", 1, 10),
            sym("regar", "function", 2, 3),
            sym("Segable", "type", 12, 18),
            sym("segar", "function", 13, 14),
            sym("pasar", "function", 20, 30),
        ],
        ref_sites: vec![site_call(22, "regar", "Regable::regar")],
        ..Default::default()
    };
    let cajas = FileFacts {
        symbols: vec![
            sym("regar", "function", 1, 5),
            sym("segar", "function", 7, 10),
        ],
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    map.insert("motor.rs".to_owned(), motor);
    map.insert("cajas.rs".to_owned(), cajas);
    let g = build(&map, &config());

    assert!(
        !nivel(&g, "cajas.rs:1:regar").contains(&"DEAD_CANDIDATE"),
        "el impl usado solo vía dyn Trait no debe ser DEAD: {:?}",
        nivel(&g, "cajas.rs:1:regar")
    );
    assert!(
        nivel(&g, "cajas.rs:7:segar").contains(&"DEAD_CANDIDATE"),
        "el método de trait que nadie llama sigue DEAD: {:?}",
        nivel(&g, "cajas.rs:7:segar")
    );
}

#[test]
fn test_siembra_raiz_test_nunca_producto_19ae() {
    // T-RUST-19AE (c): el `#[test]` en `src/` es área test, nunca producto.
    // Antes (T-RUST-04Q4) sembraba raíz de producto (ALIVE_PRODUCT) cuando
    // el archivo estaba en `product_dirs`; ahora es raíz test viva pero
    // ALIVE_NOT_PRODUCT, con `root_decorators = ["test"]` explícito o sin
    // él. El `test` en `tests/` sigue igual: raíz sin producto.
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
        nivel(&g, "src/modulo.rs:1:prueba_src").contains(&"ALIVE_NOT_PRODUCT"),
        "test en src es área test viva: {:?}",
        nivel(&g, "src/modulo.rs:1:prueba_src")
    );
    assert!(
        !nivel(&g, "src/modulo.rs:1:prueba_src").contains(&"ALIVE_PRODUCT")
            && !nivel(&g, "src/modulo.rs:1:prueba_src").contains(&"ALIVE_PRODUCT_WEAK"),
        "test en src nunca es producto: {:?}",
        nivel(&g, "src/modulo.rs:1:prueba_src")
    );
    assert!(
        nivel(&g, "tests/integracion.rs:1:prueba_tests").contains(&"ALIVE_NOT_PRODUCT"),
        "test en tests/ es raíz sin producto: {:?}",
        nivel(&g, "tests/integracion.rs:1:prueba_tests")
    );
}
