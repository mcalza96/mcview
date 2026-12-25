//! T-RUST-19FO (cli): `--orient src/base.ts::Base --impact` atraviesa la
//! clase cuyas conversiones `<Tipo>valor` la hacían desaparecer en main
//! (se leía con la gramática TSX): la lista exacta de archivos es la cadena
//! uso.ts (directo) -> cima.ts (a un paso).

mod common;
use common::*;

use serde_json::json;
use std::path::Path;

fn config_minima(dir: &Dir) {
    write(
        dir,
        "mcview.toml",
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
         [areas]\ntest = [\"tests/\"]\n\n\
         [modules]\n\"App\" = [\"src/\"]\n",
    );
}

/// `Base` con las conversiones del ticket, quien la instancia y quien usa
/// a quien la instancia.
fn espacio_clase() -> Dir {
    let dir = fixture("impact-cast-clase");
    config_minima(&dir);
    write(
        &dir,
        "src/base.ts",
        "export abstract class Base {\n\
         \tconstructor({ a }: Opciones = {}) { this.a = a }\n\
         \tbusca(d: Dir) {\n\
         \t\tconst r = this.items.find((i) => { return hexlify((<Mensaje>i).destino) === d.txt() });\n\
         \t\treturn (<Moneda>r)?.indice;\n\
         \t}\n\
         }\n",
    );
    write(
        &dir,
        "src/uso.ts",
        "import { Base } from \"./base\";\n\
         export function usaBase(d: Dir) {\n\
         \tconst b = new Base();\n\
         \treturn b.busca(d);\n\
         }\n",
    );
    write(
        &dir,
        "src/cima.ts",
        "import { usaBase } from \"./uso\";\n\
         export function cima(d: Dir) { return usaBase(d); }\n",
    );
    dir
}

fn impacto_json(dir: &Path, target: &str) -> serde_json::Value {
    json(dir, &["--orient", target, "--impact"])
}

#[test]
fn el_impacto_atraviesa_la_clase_con_conversiones() {
    let dir = espacio_clase();
    let target = "src/base.ts::Base";
    // La clase resuelve (en main ni siquiera existía como símbolo).
    let (code, out, err) = run(&dir.0, &["--orient", target, "--no-twins"]);
    assert_eq!(code, 0, "orient Base: {err}\n{out}");
    assert!(out.contains("Base"), "{out}");

    let v = impacto_json(&dir.0, target);
    let imp = &v["impact"][0];
    assert_eq!(imp["symbol"], "Base", "{imp}");
    assert_eq!(imp["other_total"], 0, "{imp}");
    // La lista exacta de archivos de la cadena, ni uno más.
    assert_eq!(
        imp["product_files"],
        json!(["src/cima.ts", "src/uso.ts"]),
        "{imp}"
    );
    assert_eq!(imp["other_files"], json!([]), "{imp}");
    let uso = imp["product"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["file"] == "src/uso.ts")
        .unwrap_or_else(|| panic!("uso row: {imp}"));
    assert_eq!(uso["distance"], 1, "{uso}");
    assert_eq!(uso["uses"], "Base", "{uso}");
    let cima = imp["product"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["file"] == "src/cima.ts")
        .unwrap_or_else(|| panic!("cima row: {imp}"));
    assert_eq!(cima["distance"], 2, "{cima}");
    assert_eq!(cima["uses"], "usaBase", "{cima}");
}
