//! Candado T-RUST-19FQ (cli): `--orient <file>::<symbol> --impact` en
//! TypeScript no lista un archivo que solo llega a la función por
//! `X.f()` con `X` importado de un especificador que no resuelve a
//! ningún archivo del proyecto (el uso queda ambiguo, no firme); el
//! uso real importado sí está, y la lista es exacta.

mod common;
use common::*;

use std::collections::BTreeSet;

/// Files in the impact rows (product and other together).
fn archivos_impacto(v: &serde_json::Value) -> BTreeSet<String> {
    let imp = &v["impact"][0];
    let mut out = BTreeSet::new();
    for clave in ["product", "other"] {
        for r in imp[clave].as_array().expect("rows array") {
            out.insert(r["file"].as_str().expect("file").to_owned());
        }
    }
    out
}

#[test]
fn impacto_ts_sin_archivo_lista_exacta() {
    let dir = fixture("impacto-sin-archivo-19fq");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"a/\", \"b/\", \"c/\"]\nproduct_dirs = [\"a/\", \"b/\", \"c/\"]\n\n\
         [areas]\ntest = [\"c/\"]\n\n\
         [modules]\n\"App\" = [\"a/\", \"b/\", \"c/\"]\n",
    );
    // El ejemplo del ticket: `F` viene de un especificador que no
    // resuelve a ningún archivo del proyecto.
    write(
        &dir,
        "a/d.ts",
        "export function deploy(x: any) { return x; }\n",
    );
    write(
        &dir,
        "b/u.ts",
        "import { F } from \"ext\";\n\
         export function go(x: any) { return F.deploy(x); }\n",
    );
    // El uso real: trae `deploy` de su archivo y la llama pelada.
    write(
        &dir,
        "c/v.ts",
        "import { deploy } from \"../a/d\";\n\
         export function usaReal(x: any) { return deploy(x); }\n",
    );
    let v = json(&dir, &["--orient", "a/d.ts::deploy", "--impact"]);
    let esperados: BTreeSet<String> = ["c/v.ts".to_owned()].into_iter().collect();
    assert_eq!(
        archivos_impacto(&v),
        esperados,
        "impacto de deploy: {v}"
    );
}
