//! Candados T-RUST-19FE (CLI): el aceptación del ticket — dos funciones
//! homónimas en archivos distintos, importadas por alias, con el
//! `tsconfig.json` comentado: `--impact` da el uso como firme (Do 1) —
//! y si el archivo existe pero no se puede leer, `mcview` lo dice una
//! vez por stderr nombrándolo y que sus alias no se aplicaron (Do 3).

mod common;
use common::*;

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

const PAGE: &str = "import { f } from \"@/lib/a\";\n\
                    export function page() {\n\
                    \treturn f();\n\
                    }\n";
const LIB_A: &str = "export function f() {\n\treturn 1;\n}\n";
const LIB_B: &str = "export function f() {\n\treturn 2;\n}\n";
const TSCONFIG_COMENTADO: &str = "{\n\
    // el que genera `tsc --init` trae comentarios\n\
    \"compilerOptions\": {\n\
    \t\"baseUrl\": \".\",\n\
    \t/* los alias del proyecto */\n\
    \t\"paths\": { \"@/*\": [\"src/*\"], }, // coma final, comentario de por medio\n\
    },\n\
    }\n";
const TSCONFIG_SIN_CERRAR: &str =
    "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]} /* abierto\n}";

/// Corre el binario en `dir` y devuelve (stdout JSON, stderr, código).
fn correr_json(dir: &Path, args: &[&str]) -> (Value, String, i32) {
    let out = Command::new(bin())
        .args(args)
        .env("MCVIEW_EXTRACT_NO_CACHE", "1")
        .current_dir(dir)
        .output()
        .expect("mcview binary runs");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let v: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|_| panic!("{args:?}: stdout no es JSON: {stdout}"));
    (
        v,
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

fn espacio(nombre: &str, tsconfig: &str) -> Dir {
    let dir = fixture(nombre);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    write(&dir, "tsconfig.json", tsconfig);
    write(&dir, "src/app/page.tsx", PAGE);
    write(&dir, "src/lib/a.ts", LIB_A);
    write(&dir, "src/lib/b.ts", LIB_B);
    dir
}

/// Archivos de las filas de impacto (`product` y `other`).
fn archivos_impacto(v: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(rows) = v["impact"][0]["product"].as_array() {
        for r in rows {
            out.insert(r["file"].as_str().expect("file row").to_owned());
        }
    }
    if let Some(rows) = v["impact"][0]["other"].as_array() {
        for r in rows {
            out.insert(r["file"].as_str().expect("file row").to_owned());
        }
    }
    out
}

/// Aceptación: con el tsconfig comentado, el import por alias es firme:
/// `--impact` de `lib/a` incluye a la página y el de la homónima no.
#[test]
fn impacto_firme_con_tsconfig_comentado() {
    let dir = espacio("jsonc-impacto", TSCONFIG_COMENTADO);
    let (v, stderr, code) = correr_json(
        &dir,
        &["--orient", "src/lib/a.ts::f", "--impact", "--json"],
    );
    assert_eq!(code, 0, "stderr: {stderr}");
    let files = archivos_impacto(&v);
    assert!(
        files.contains("src/app/page.tsx"),
        "la página llega firme a lib/a, impacto: {files:?} (respuesta: {v})"
    );
    let (v_b, stderr_b, code_b) = correr_json(
        &dir,
        &["--orient", "src/lib/b.ts::f", "--impact", "--json"],
    );
    assert_eq!(code_b, 0, "stderr: {stderr_b}");
    let files_b = archivos_impacto(&v_b);
    assert!(
        !files_b.contains("src/app/page.tsx"),
        "la homónima no recibe el uso del alias, impacto: {files_b:?} (respuesta: {v_b})"
    );
    assert!(
        !stderr.contains("could not be read"),
        "con el tsconfig legible no hay aviso: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Do 3: el archivo existe y no se puede leer (comentario sin cerrar):
/// el aviso por stderr nombra el archivo y que sus alias no se
/// aplicaron, una sola vez, y el comando igual responde.
#[test]
fn tsconfig_ilegible_avisa_una_vez() {
    let dir = espacio("jsonc-ilegible", TSCONFIG_SIN_CERRAR);
    let (v, stderr, code) = correr_json(
        &dir,
        &["--orient", "src/lib/a.ts::f", "--impact", "--json"],
    );
    assert_eq!(code, 0, "el aviso no es una falla; stderr: {stderr}");
    let frase = "tsconfig.json could not be read, so its aliases were not applied";
    assert_eq!(
        stderr.matches(frase).count(),
        1,
        "el aviso sale una vez y nombra el archivo; stderr: {stderr}"
    );
    let files = archivos_impacto(&v);
    assert!(
        !files.contains("src/app/page.tsx"),
        "sin alias aplicado el uso no es firme y --impact no lo sigue: {files:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
