//! T-RUST-19EG extremo a extremo (extractor real + grafo): en un
//! `main.rs` declarado exacto solo `main` siembra por archivo; lo que el
//! compilador o el enlazador entran solos y lo que un `macro_rules!`
//! invocado llama siguen vivos, y una carpeta o un `lib.rs` declarados
//! no cambian. Nombres sintéticos (`_eg`); ningún fixture compila un
//! crate real, todo pasa por `extract_rust_for_path` + `build`.

mod common;
use common::*;

use mcview_graph::build;
use std::collections::{BTreeMap, BTreeSet};

fn config_rust(root_dirs: Vec<&str>, product_dirs: Vec<&str>) -> mcview_facts::Config {
    let mut cfg = config(vec![]);
    cfg.language = "rust".to_owned();
    cfg.root_dirs = root_dirs.iter().map(|s| s.to_string()).collect();
    cfg.product_dirs = product_dirs.iter().map(|s| s.to_string()).collect();
    cfg
}

fn muertos_por_nombre(g: &mcview_graph::Graph) -> BTreeSet<String> {
    dead(g)
        .iter()
        .map(|id| g.symbols[id].name.clone())
        .collect()
}

const SINTETICO_EG: &str = r#"use std::fmt;

#[global_allocator]
static ALLOC_EG: std::alloc::System = std::alloc::System;

#[panic_handler]
fn panica_eg(_info: &std::panic::PanicInfo) -> ! { loop {} }

#[no_mangle]
pub extern "C" fn expuesta_eg() {}

#[unsafe(no_mangle)]
pub extern "C" fn expuesta_segura_eg() {}

#[export_name = "exportada_eg"]
pub extern "C" fn exportada_eg() {}

fn llamada_desde_macro_eg() {}

macro_rules! invoca_macro_eg {
    () => { llamada_desde_macro_eg(); };
}

fn usada_por_main_eg() {}

struct TipoEg(u32);
impl fmt::Display for TipoEg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { write!(f, "{}", self.0) }
}
struct ConDropEg;
impl Drop for ConDropEg {
    fn drop(&mut self) {}
}
fn en_tabla_eg() {}
static TABLA_EG: &[fn()] = &[en_tabla_eg];

fn muerta_eg() { muerta_secundaria_eg(); }
fn muerta_secundaria_eg() {}

fn ayuda_prueba_eg() {}
#[test]
fn prueba_eg() { ayuda_prueba_eg(); }

fn main() {
    usada_por_main_eg();
    invoca_macro_eg!();
    let t = TipoEg(1);
    let _d = ConDropEg;
    for f in TABLA_EG { f(); }
    println!("{}", t.to_string());
}
"#;

#[test]
fn sintetico_exacto_dos_muertas_y_ningun_intrinseco_es_falso() {
    let mut map = BTreeMap::new();
    map.insert(
        "src/main.rs".to_owned(),
        hechos_rust("src/main.rs", SINTETICO_EG),
    );
    let cfg = config_rust(vec!["src/main.rs"], vec!["src/main.rs"]);
    let g = build(&map, &cfg);
    assert_eq!(
        muertos_por_nombre(&g),
        BTreeSet::from(["muerta_eg".to_owned(), "muerta_secundaria_eg".to_owned()]),
        "exactamente las dos muertas de verdad: {:?}",
        g.levels()
    );
    let id_main = g
        .symbols
        .values()
        .find(|s| s.file == "src/main.rs" && s.name == "main")
        .map(|s| s.id())
        .expect("main está en el fixture");
    assert!(g.roots.contains(&id_main), "main siembra: {:?}", g.roots);
    assert!(
        g.product_roots.contains(&id_main),
        "main es raíz de producto: {:?}",
        g.product_roots
    );
    for nombre in [
        "ALLOC_EG",
        "panica_eg",
        "expuesta_eg",
        "expuesta_segura_eg",
        "exportada_eg",
        "llamada_desde_macro_eg",
        "fmt",
        "drop",
        "en_tabla_eg",
        "ayuda_prueba_eg",
    ] {
        assert!(
            !muertos_por_nombre(&g).contains(nombre),
            "{nombre} sigue vivo"
        );
    }
}

#[test]
fn llamada_pelada_de_macro_definida_en_otro_archivo_sigue_viva() {
    // T-RUST-19EG punto 4 cruzado: la macro vive en `lib.rs`, se invoca
    // desde `main.rs` y llama pelado a una función de la raíz del crate.
    // El grafo lee la fuente de disco (`cfg.root`) para ver el cuerpo,
    // como ya hace con las rutas `$crate::…`.
    let root = std::env::temp_dir().join(format!("mcview-19eg-cruce-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let src_dir = root.join("src");
    std::fs::create_dir_all(&src_dir).expect("temporal del fixture");
    let lib_src = "pub fn destino_cruzado_eg() {}\nmacro_rules! invocada_cruzada_eg {\n    () => { destino_cruzado_eg() };\n}\npub(crate) use invocada_cruzada_eg;\n";
    let main_src = "fn main() { invocada_cruzada_eg!(); }\n";
    std::fs::write(src_dir.join("lib.rs"), lib_src).expect("lib.rs del fixture");
    std::fs::write(src_dir.join("main.rs"), main_src).expect("main.rs del fixture");

    let mut map = BTreeMap::new();
    map.insert("src/lib.rs".to_owned(), hechos_rust("src/lib.rs", lib_src));
    map.insert("src/main.rs".to_owned(), hechos_rust("src/main.rs", main_src));
    let mut cfg = config_rust(vec!["src/main.rs"], vec!["src/main.rs"]);
    cfg.root = root.clone();
    let g = build(&map, &cfg);
    let muertos = muertos_por_nombre(&g);
    let _ = std::fs::remove_dir_all(&root);
    assert!(
        !muertos.contains("destino_cruzado_eg"),
        "la llamada pelada cruza a la invocación: {muertos:?}"
    );
    assert!(
        !muertos.contains("invocada_cruzada_eg"),
        "la macro invocada vive: {muertos:?}"
    );
}

#[test]
fn carpeta_declarada_sigue_viva_sin_angostar() {
    let src = "fn main() {}\nfn suelta_eg() {}\n";
    let mut map = BTreeMap::new();
    map.insert("tests/punto_eg.rs".to_owned(), hechos_rust("tests/punto_eg.rs", src));
    let cfg = config_rust(vec!["tests/"], vec![]);
    let g = build(&map, &cfg);
    assert!(
        muertos_por_nombre(&g).is_empty(),
        "la carpeta declarada siembra todo su archivo como antes: {:?}",
        g.levels()
    );
}

#[test]
fn lib_declarado_sigue_sembrando_todo() {
    let src = "pub fn publica_eg() {}\nfn interna_eg() {}\n";
    let mut map = BTreeMap::new();
    map.insert("src/lib.rs".to_owned(), hechos_rust("src/lib.rs", src));
    let cfg = config_rust(vec!["src/lib.rs"], vec![]);
    let g = build(&map, &cfg);
    assert!(
        muertos_por_nombre(&g).is_empty(),
        "el lib.rs declarado es API pública: {:?}",
        g.levels()
    );
}
