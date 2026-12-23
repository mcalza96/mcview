//! T-RUST-19EQ (B) extremo a extremo (extractor real + grafo): un trait
//! usado solo vía UFCS dentro de una repetición de un `macro_rules!`
//! invocado desde otro archivo vive, junto a su método; una macro
//! definida y nunca invocada no revive a ninguno. Nombres sintéticos
//! (`19eq`); ningún fixture compila un crate real, todo pasa por
//! `extract_rust_for_path` + `build`.

mod common;
use common::*;

use mcview_graph::build;
use std::collections::{BTreeMap, BTreeSet};

fn config_rust(root_dirs: Vec<&str>) -> mcview_facts::Config {
    let mut cfg = config(vec![]);
    cfg.language = "rust".to_owned();
    cfg.root_dirs = root_dirs.iter().map(|s| s.to_string()).collect();
    cfg
}

fn muertos_por_nombre(g: &mcview_graph::Graph) -> BTreeSet<String> {
    dead(g)
        .iter()
        .map(|id| g.symbols[id].name.clone())
        .collect()
}

const LIB_MACRO_EQ: &str = "pub mod error19eq;\n\nmacro_rules! imprime19eq {\n    ($fmt:literal, $($arg:expr),*) => {\n        eprintln!(concat!(\"[e]: \", $fmt), $($crate::error19eq::Limpia19eq::limpia19eq($arg)),*)\n    };\n}\n";
const ERROR_EQ: &str = "pub trait Limpia19eq {\n    fn limpia19eq(&self) -> u32;\n}\n\npub struct Cosa19eq;\n\nimpl Limpia19eq for Cosa19eq {\n    fn limpia19eq(&self) -> u32 {\n        1\n    }\n}\n";

fn fixture_cruce_eq(main_src: &str) -> (std::path::PathBuf, mcview_graph::Graph) {
    // La macro vive en lib.rs y se invoca (o no) desde main.rs: el grafo
    // lee la fuente de disco (`cfg.root`) para las rutas `$crate::…`,
    // como ya hace con las llamadas peladas del cuerpo (19EG).
    // Directorio único por llamada: los #[test] corren en paralelo en el
    // mismo proceso y compartir ruta hacía que uno borrara el fixture
    // del otro a mitad de la escritura.
    static SECUENCIA_19EQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SECUENCIA_19EQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "mcview-19eq-cruce-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let src_dir = root.join("src");
    std::fs::create_dir_all(&src_dir).expect("temporal del fixture");
    std::fs::write(src_dir.join("lib.rs"), LIB_MACRO_EQ).expect("lib.rs del fixture");
    std::fs::write(src_dir.join("error19eq.rs"), ERROR_EQ).expect("error.rs del fixture");
    std::fs::write(src_dir.join("main.rs"), main_src).expect("main.rs del fixture");

    let mut map = BTreeMap::new();
    map.insert(
        "src/lib.rs".to_owned(),
        hechos_rust("src/lib.rs", LIB_MACRO_EQ),
    );
    map.insert(
        "src/error19eq.rs".to_owned(),
        hechos_rust("src/error19eq.rs", ERROR_EQ),
    );
    map.insert(
        "src/main.rs".to_owned(),
        hechos_rust("src/main.rs", main_src),
    );
    let mut cfg = config_rust(vec!["src/main.rs"]);
    cfg.root = root.clone();
    let g = build(&map, &cfg);
    (root, g)
}

#[test]
fn macro_cruzada_con_repeticion_revive_al_trait_y_al_metodo() {
    // La macro se invoca desde main y su cuerpo usa el trait solo vía
    // UFCS dentro de una repetición; método y trait viven.
    let main_src = "fn main() {\n    imprime19eq!(\"{}\", 1);\n}\n";
    let (root, g) = fixture_cruce_eq(main_src);
    let muertos = muertos_por_nombre(&g);
    let _ = std::fs::remove_dir_all(&root);
    assert!(
        !muertos.contains("limpia19eq"),
        "el método de la repetición invocada vive: {muertos:?}"
    );
    assert!(
        !muertos.contains("Limpia19eq"),
        "el trait calificador de la ruta $crate vive: {muertos:?}"
    );
}

#[test]
fn macro_cruzada_sin_invocar_no_revive_al_trait() {
    // Contrario: definida y nunca invocada, la macro no revive ni al
    // método ni al trait.
    let main_src = "fn main() {}\n";
    let (root, g) = fixture_cruce_eq(main_src);
    let muertos = muertos_por_nombre(&g);
    let _ = std::fs::remove_dir_all(&root);
    assert!(
        muertos.contains("limpia19eq"),
        "el método sigue DEAD sin invocación: {muertos:?}"
    );
    assert!(
        muertos.contains("Limpia19eq"),
        "el trait sigue DEAD sin invocación: {muertos:?}"
    );
}
