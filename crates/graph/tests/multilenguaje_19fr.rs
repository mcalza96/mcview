//! Candados T-RUST-19FR: con `go` o `rust` declarado, cada archivo se
//! resuelve con las reglas de su lenguaje (contextos, alias de
//! tsconfig, importes de Python) y el pase por nombre solo ofrece
//! candidatos del mismo lenguaje que el sitio. Nombres sintéticos.

mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcview_facts::{Config, FileFacts};
use mcview_graph::{build, Graph};

fn arbol(nom: &str, ficheros: Vec<(&str, &str)>) -> Dir {
    let dir = fixture(nom);
    for (rel, contenido) in ficheros {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(p, contenido).expect("write");
    }
    dir
}

fn config_lang(root: &Path, lang: &str) -> Config {
    let mut c = config_en(root, vec![]);
    c.language = lang.to_owned();
    c
}

fn hechos_go(ficheros: Vec<(&str, &str)>) -> BTreeMap<String, FileFacts> {
    ficheros
        .into_iter()
        .map(|(rel, src)| {
            let f = mcview_extract::extract_go(src)
                .unwrap_or_else(|| panic!("{rel}: el extractor Go no dio hechos"));
            (rel.to_owned(), f)
        })
        .collect()
}

fn id_de(g: &Graph, archivo: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .filter(|s| s.file == archivo && s.name == nombre)
        .min_by_key(|s| s.line)
        .map(|s| s.id())
        .unwrap_or_else(|| panic!("{archivo} no define {nombre}"))
}

fn aristas(g: &Graph, dueno: &str) -> BTreeSet<String> {
    g.edges.get(dueno).cloned().unwrap_or_default()
}

fn firmes(g: &Graph, dueno: &str) -> BTreeSet<String> {
    g.strong_edges.get(dueno).cloned().unwrap_or_default()
}

const TSCONFIG_ALIAS: &str = "{\n  \"compilerOptions\": {\n    \"baseUrl\": \".\",\n    \"paths\": { \"@/*\": [\"src/*\"] }\n  }\n}\n";
const TS_A: &str = "import { objetivo } from \"@/b\";\n\
                    export function llamador() {\n  return objetivo();\n}\n";
const TS_B: &str = "export function objetivo() {\n  return 1;\n}\n";
const GO_MAIN: &str = "package main\n\nfunc main() {\n\tsaluda()\n}\n\nfunc saluda() {}\n";

#[test]
fn go_declarado_resuelve_alias_typescript_como_typescript_declarado() {
    let dir = arbol(
        "19fr-go-ts",
        vec![
            ("tsconfig.json", TSCONFIG_ALIAS),
            ("src/a.ts", TS_A),
            ("src/b.ts", TS_B),
            ("main.go", GO_MAIN),
        ],
    );
    let mut mapa = hechos(vec![("src/a.ts", TS_A), ("src/b.ts", TS_B)]);
    mapa.extend(hechos_go(vec![("main.go", GO_MAIN)]));
    let g = build(&mapa, &config_lang(&dir, "go"));
    let llamador = id_de(&g, "src/a.ts", "llamador");
    let objetivo = id_de(&g, "src/b.ts", "objetivo");
    assert!(
        firmes(&g, &llamador).contains(&objetivo),
        "con `go` declarado el alias `@/b` llega firme a b.ts: {:?}",
        firmes(&g, &llamador)
    );
    let main_go = id_de(&g, "main.go", "main");
    let saluda = id_de(&g, "main.go", "saluda");
    assert!(
        aristas(&g, &main_go).contains(&saluda),
        "el lado Go sigue resolviendo en su paquete: {:?}",
        aristas(&g, &main_go)
    );
    // Mismo subgrafo TypeScript que declarado `typescript` a secas.
    let mapa_ts = hechos(vec![("src/a.ts", TS_A), ("src/b.ts", TS_B)]);
    let g_ts = build(&mapa_ts, &config_lang(&dir, "typescript"));
    assert_eq!(
        firmes(&g, &llamador),
        firmes(&g_ts, &llamador),
        "las firmes TypeScript no cambian por declarar `go`"
    );
}

#[test]
fn rust_declarado_resuelve_alias_typescript_y_su_lado_rust() {
    let dir = arbol(
        "19fr-rust-ts",
        vec![
            ("Cargo.toml", "[package]\nname = \"mezcla\"\nversion = \"0.1.0\"\n"),
            ("tsconfig.json", TSCONFIG_ALIAS),
            ("src/a.ts", TS_A),
            ("src/b.ts", TS_B),
        ],
    );
    let src_rs = "pub fn arrancar() -> i32 {\n    ayuda()\n}\n\npub fn ayuda() -> i32 {\n    1\n}\n";
    let mut mapa = hechos(vec![("src/a.ts", TS_A), ("src/b.ts", TS_B)]);
    mapa.insert(
        "src/lib.rs".to_owned(),
        hechos_rust("src/lib.rs", src_rs),
    );
    let g = build(&mapa, &config_lang(&dir, "rust"));
    let llamador = id_de(&g, "src/a.ts", "llamador");
    let objetivo = id_de(&g, "src/b.ts", "objetivo");
    assert!(
        firmes(&g, &llamador).contains(&objetivo),
        "con `rust` declarado el alias `@/b` llega firme a b.ts: {:?}",
        firmes(&g, &llamador)
    );
    let arrancar = id_de(&g, "src/lib.rs", "arrancar");
    let ayuda = id_de(&g, "src/lib.rs", "ayuda");
    assert!(
        aristas(&g, &arrancar).contains(&ayuda),
        "el lado Rust sigue resolviendo en su crate: {:?}",
        aristas(&g, &arrancar)
    );
}

#[test]
fn go_declarado_resuelve_importes_python_por_archivo() {
    let dir = arbol("19fr-go-py", vec![("main.go", GO_MAIN)]);
    let util = "def f():\n    return 1\n";
    let uso = "from util import f\n\n\ndef g():\n    return f()\n";
    let mut mapa = hechos_python(vec![("util.py", util), ("uso.py", uso)]);
    mapa.extend(hechos_go(vec![("main.go", GO_MAIN)]));
    let g = build(&mapa, &config_lang(&dir, "go"));
    let g_py = id_de(&g, "uso.py", "g");
    let f = id_de(&g, "util.py", "f");
    assert!(
        firmes(&g, &g_py).contains(&f),
        "con `go` declarado `from util import f` llega firme a util.py: {:?}",
        firmes(&g, &g_py)
    );
    let main_go = id_de(&g, "main.go", "main");
    let saluda = id_de(&g, "main.go", "saluda");
    assert!(
        aristas(&g, &main_go).contains(&saluda),
        "el lado Go sigue resolviendo: {:?}",
        aristas(&g, &main_go)
    );
}

#[test]
fn mismo_nombre_en_go_y_typescript_no_cruza() {
    let dir = arbol("19fr-mismo-nombre", vec![]);
    let go_a = "package pkg\n\nfunc Relacionar() {\n\trequest()\n}\n";
    let go_b = "package pkg\n\nfunc request() {}\n";
    let ts_b = "export function request() {\n  return 1;\n}\n";
    let ts_c = "function llamador() {\n  return request();\n}\n";
    let mut mapa = hechos_go(vec![("pkg/a.go", go_a), ("pkg/b.go", go_b)]);
    mapa.extend(hechos(vec![("web/b.tsx", ts_b), ("web/c.ts", ts_c)]));
    let g = build(&mapa, &config_lang(&dir, "go"));
    let relacionar = id_de(&g, "pkg/a.go", "Relacionar");
    let request_go = id_de(&g, "pkg/b.go", "request");
    let request_ts = id_de(&g, "web/b.tsx", "request");
    assert_eq!(
        firmes(&g, &relacionar),
        BTreeSet::from([request_go.clone()]),
        "el uso Go queda firme en el `request` Go y en ninguno más"
    );
    assert!(
        !aristas(&g, &relacionar).contains(&request_ts),
        "ninguna arista Go→TypeScript por el pase por nombre"
    );
    let llamador = id_de(&g, "web/c.ts", "llamador");
    assert_eq!(
        firmes(&g, &llamador),
        BTreeSet::from([request_ts.clone()]),
        "el uso TypeScript queda firme en el `request` TypeScript y en ninguno más"
    );
    assert!(
        !aristas(&g, &llamador).contains(&request_go),
        "ninguna arista TypeScript→Go por el pase por nombre"
    );
}
