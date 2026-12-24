//! Candado T-RUST-19FA (nivel índice, caché): el grafo TS lee los
//! `package.json` para decidir paquetes externos con certeza, así que
//! editar un manifiesto debe mover la clave de caché — un resultado
//! derivado no puede quedar viejo en silencio. Mismo árbol, dos
//! aperturas: entre medio solo cambia el `package.json`.

mod common;
use common::{fixture, Dir};

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcview_facts::Config;
use mcview_index::Index;

const OWN: &str = "export function z(x: number) { return x; }\n";
const DIR_T: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
const SIN_DEP: &str = "{\"name\":\"raiz\",\"version\":\"1.0.0\"}\n";
const CON_DEP: &str =
    "{\"name\":\"raiz\",\"version\":\"1.0.0\",\"dependencies\":{\"zod\":\"^3.0.0\"}}\n";

fn arbol_tmp(nom: &str) -> Dir {
    let dir = fixture(nom);
    for (rel, contenido) in [
        ("package.json", SIN_DEP),
        ("src/own.ts", OWN),
        ("src/dir.ts", DIR_T),
    ] {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(p, contenido).expect("write");
    }
    dir
}

fn cfg_tmp(root: &Path) -> Config {
    Config {
        name: "fixture".to_owned(),
        root: root.to_path_buf(),
        language: "typescript".to_owned(),
        surfaces: BTreeMap::from([("bin".to_owned(), vec!["src/dir.ts:2:direct".to_owned()])]),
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

fn llega_a_z(idx: &mut Index) -> bool {
    let g = idx.views_graph();
    let aristas: BTreeSet<&String> = g
        .edges
        .get("src/dir.ts:2:direct")
        .map(|v| v.iter().collect())
        .unwrap_or_default();
    aristas.contains(&"src/own.ts:1:z".to_owned())
}

#[test]
fn si_cambia_un_package_json_la_clave_de_cache_se_mueve() {
    let dir = arbol_tmp("pkg-cache-19fa");
    let mut antes = Index::from_config(cfg_tmp(&dir)).expect("índice antes");
    let hash_antes = antes.facts_hash();
    assert!(
        llega_a_z(&mut antes),
        "sin la declaración, el homólogo recibe el uso (como hoy)"
    );

    std::fs::write(dir.join("package.json"), CON_DEP).expect("rewrite package.json");

    let mut despues = Index::from_config(cfg_tmp(&dir)).expect("índice después");
    assert_ne!(
        hash_antes,
        despues.facts_hash(),
        "editar un package.json debe mover la clave de caché"
    );
    assert!(
        !llega_a_z(&mut despues),
        "con zod declarado, ningún uso llega al homólogo propio"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
