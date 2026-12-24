//! Candado T-RUST-19FH (nivel índice, caché): el grafo TS lee el
//! `tsconfig.json` y el `package.json` de *arriba* de la raíz medida
//! (hasta la carpeta del `mcview.toml`), así que editarlos debe mover
//! la clave de caché igual que editar los de dentro —un resultado
//! derivado no puede quedar viejo en silencio. Mismo árbol, dos
//! aperturas: entre medio solo cambia el archivo de arriba.

mod common;
use common::{fixture, Dir};

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcview_facts::Config;
use mcview_index::Index;

fn arbol19fh(nom: &str, ficheros: Vec<(&str, &str)>) -> Dir {
    let dir = fixture(nom);
    for (rel, contenido) in ficheros {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(p, contenido).expect("write");
    }
    dir
}

fn cfg19fh(proyecto: &Path, superficie: &str) -> Config {
    Config {
        name: "fixture".to_owned(),
        root: proyecto.join("src"),
        config_dir: Some(proyecto.to_path_buf()),
        language: "typescript".to_owned(),
        surfaces: BTreeMap::from([("bin".to_owned(), vec![superficie.to_owned()])]),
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

fn llega_a(idx: &mut Index, dueno: &str, destino: &str) -> bool {
    let g = idx.views_graph();
    let aristas: BTreeSet<&String> = g
        .edges
        .get(dueno)
        .map(|v| v.iter().collect())
        .unwrap_or_default();
    aristas.contains(&destino.to_owned())
}

/// Editar el tsconfig de arriba (solo eso) mueve la clave y el grafo.
#[test]
fn si_cambia_el_tsconfig_de_arriba_la_clave_se_mueve() {
    const U: &str = "import { f } from \"@/a\";\nexport function u() { return f(); }\n";
    const A: &str = "export function f() { return 1; }\n";
    const B: &str = "export function f() { return 2; }\n";
    let dir = arbol19fh(
        "cache-tsconfig-arriba-19fh",
        vec![
            (
                "tsconfig.json",
                "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"./src/x/*\"]}}}",
            ),
            ("src/u.ts", U),
            ("src/x/a.ts", A),
            ("src/y/a.ts", B),
        ],
    );
    let mut antes = Index::from_config(cfg19fh(&dir, "u.ts:2:u")).expect("índice antes");
    let hash_antes = antes.facts_hash();
    assert!(
        llega_a(&mut antes, "u.ts:2:u", "x/a.ts:1:f"),
        "con el mapeo a x/, el uso llega a x/a"
    );
    assert!(
        !llega_a(&mut antes, "u.ts:2:u", "y/a.ts:1:f"),
        "y no recibe el uso con el mapeo a x/"
    );

    std::fs::write(
        dir.join("tsconfig.json"),
        "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"./src/y/*\"]}}}",
    )
    .expect("rewrite tsconfig de arriba");

    let mut despues = Index::from_config(cfg19fh(&dir, "u.ts:2:u")).expect("índice después");
    assert_ne!(
        hash_antes,
        despues.facts_hash(),
        "editar el tsconfig de arriba debe mover la clave de caché"
    );
    assert!(
        llega_a(&mut despues, "u.ts:2:u", "y/a.ts:1:f"),
        "con el mapeo nuevo, el uso llega a y/a (nada viejo servido)"
    );
    assert!(
        !llega_a(&mut despues, "u.ts:2:u", "x/a.ts:1:f"),
        "x/a ya no recibe el uso"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// Editar el `package.json` de arriba (solo eso) mueve la clave igual.
#[test]
fn si_cambia_el_package_de_arriba_la_clave_se_mueve() {
    const OWN: &str = "export function z(x: number) { return x; }\n";
    const DIR_T: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
    let dir = arbol19fh(
        "cache-package-arriba-19fh",
        vec![
            ("package.json", "{\"name\":\"raiz19fh\",\"version\":\"1.0.0\"}\n"),
            ("src/own.ts", OWN),
            ("src/dir.ts", DIR_T),
        ],
    );
    let mut antes = Index::from_config(cfg19fh(&dir, "dir.ts:2:direct")).expect("índice antes");
    let hash_antes = antes.facts_hash();
    assert!(
        llega_a(&mut antes, "dir.ts:2:direct", "own.ts:1:z"),
        "sin la declaración arriba, el homólogo recibe el uso (como hoy)"
    );

    std::fs::write(
        dir.join("package.json"),
        "{\"name\":\"raiz19fh\",\"version\":\"1.0.0\",\"dependencies\":{\"zod\":\"^3.0.0\"}}\n",
    )
    .expect("rewrite package.json de arriba");

    let mut despues =
        Index::from_config(cfg19fh(&dir, "dir.ts:2:direct")).expect("índice después");
    assert_ne!(
        hash_antes,
        despues.facts_hash(),
        "editar el package.json de arriba debe mover la clave de caché"
    );
    assert!(
        !llega_a(&mut despues, "dir.ts:2:direct", "own.ts:1:z"),
        "con zod declarado arriba, ningún uso llega al homólogo propio"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
