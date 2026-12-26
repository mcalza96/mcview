//! T-RUST-19EZ (cli): `--orient <file>::<symbol> --impact` answers
//! what breaks if that function changes — the complete firm chain,
//! product first, no cap — and `mcview_orient` with `impact: true`
//! answers the same. Each language fixture is also checked against
//! the naive calculation: follow `--orient`'s `symbol_targets` uses
//! step by step and collect the files.

mod common;
use common::*;

use serde_json::json;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Stdio};

/// The chain answer for `target` in `dir`, as `--json` gives it.
fn impacto_json(dir: &Path, target: &str) -> serde_json::Value {
    json(dir, &["--orient", target, "--impact"])
}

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

/// The naive calculation (acceptance): start from the target, read
/// its firm `symbol_targets` uses, queue each using symbol, and
/// repeat — stopping at module-level uses and at non-product uses
/// (the tests in these fixtures). Same files as `--impact` or the
/// chain is wrong.
fn ingenuo(dir: &Path, target: &str) -> BTreeSet<String> {
    let mut files: BTreeSet<String> = BTreeSet::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    seen.insert(target.to_owned());
    let mut queue: Vec<String> = vec![target.to_owned()];
    let mut i = 0;
    while i < queue.len() {
        let cur = queue[i].clone();
        i += 1;
        let v = json(dir, &["--orient", &cur, "--no-twins"]);
        let targets = v["symbol_targets"]
            .as_array()
            .unwrap_or_else(|| panic!("symbol_targets for {cur}: {v}"));
        for st in targets {
            for u in st["uses"].as_array().expect("uses") {
                files.insert(u["file"].as_str().expect("file").to_owned());
                if u["module_ref"] == true || u["product"] == false {
                    continue;
                }
                let sym = u["symbol"].as_str().unwrap_or("");
                if sym.is_empty() {
                    continue;
                }
                let next = format!("{}::{}", u["file"].as_str().unwrap(), sym);
                if seen.insert(next.clone()) {
                    queue.push(next);
                }
            }
        }
    }
    files
}

fn config_minima(dir: &Dir, language: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
             [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
             [areas]\ntest = [\"tests/\"]\n\n\
             [modules]\n\"App\" = [\"src/\"]\n"
        ),
    );
}

/// TypeScript: precioFinal <- conRecargo <- totalConRecargo, plus a
/// reach through the REGISTRO_P constant and a module-level naming.
fn espacio_ts() -> Dir {
    let dir = fixture("impact-ts");
    config_minima(&dir, "typescript");
    write(
        &dir,
        "src/precios.ts",
        "export function precioFinal(n: number) { return n + 1; }\n",
    );
    write(
        &dir,
        "src/medio.ts",
        "import { precioFinal } from \"./precios\";\n\
         export function conRecargo(n: number) { return precioFinal(n) + 2; }\n",
    );
    write(
        &dir,
        "src/cima.ts",
        "import { conRecargo } from \"./medio\";\n\
         export function totalConRecargo(n: number) { return conRecargo(n); }\n",
    );
    write(
        &dir,
        "src/registro.ts",
        "import { precioFinal } from \"./precios\";\n\
         export const REGISTRO_P = { apply: precioFinal };\n\
         export function desdeRegistro(n: number) { return REGISTRO_P.apply(n); }\n",
    );
    write(
        &dir,
        "src/externo.ts",
        "import { REGISTRO_P } from \"./registro\";\n\
         export function vistaRegistro(n: number) { return REGISTRO_P.apply(n); }\n",
    );
    dir
}

#[test]
fn el_impacto_ts_cuadra_con_el_calculo_ingenuo_paso_a_paso() {
    let dir = espacio_ts();
    let target = "src/precios.ts::precioFinal";
    let v = impacto_json(&dir.0, target);
    // Only the chain: target, kind and impact — no brief sections.
    let keys: BTreeSet<&str> = v
        .as_object()
        .expect("object")
        .keys()
        .map(|k| k.as_str())
        .collect();
    assert_eq!(keys, ["impact", "kind", "scope", "target"].into_iter().collect::<BTreeSet<_>>(), "{v}");
    assert_eq!(archivos_impacto(&v), ingenuo(&dir.0, target), "{v}");
    let imp = &v["impact"][0];
    assert_eq!(imp["symbol"], "precioFinal", "{imp}");
    assert_eq!(imp["other_total"], 0, "{imp}");
    // The via reach through the constant is followed, flagged.
    let registro = imp["product"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["via"] == "REGISTRO_P")
        .unwrap_or_else(|| panic!("via row: {imp}"));
    assert_eq!(registro["distance"], 1, "{registro}");
    assert_eq!(registro["uses"], "precioFinal", "{registro}");
    // Indirect distance: cima reaches precioFinal only through medio.
    let cima = imp["product"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["file"] == "src/cima.ts")
        .unwrap_or_else(|| panic!("cima row: {imp}"));
    assert_eq!(cima["distance"], 2, "{cima}");
    assert_eq!(cima["uses"], "conRecargo", "{cima}");
    // Text says the same, with (via ...) and the distance.
    let (code, out, err) = run(&dir.0, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("IMPACT"), "{out}");
    assert!(out.contains("(via REGISTRO_P)"), "{out}");
    assert!(out.contains("distance 2"), "{out}");
    assert!(!out.contains("firm users:"), "solo la cadena, sin la ficha: {out}");
    assert!(!out.contains("of the project's mass"), "{out}");
    // MCP impact:true gives the same chain and nothing else.
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": target, "impact": true}),
    );
    // T-RUST-19FB: the MCP summarizes `other` (total + routes, no
    // rows); the product rows and file lists are the same chain.
    assert_eq!(p["impact"][0]["product"], v["impact"][0]["product"], "MCP vs CLI product: {p} vs {v}");
    assert_eq!(p["impact"][0]["product_files"], v["impact"][0]["product_files"], "MCP vs CLI product_files: {p} vs {v}");
    assert_eq!(p["impact"][0]["other_files"], v["impact"][0]["other_files"], "MCP vs CLI other_files: {p} vs {v}");
    assert_eq!(p["impact"][0]["other_total"], v["impact"][0]["other_total"], "MCP vs CLI other_total: {p} vs {v}");
    assert!(p["impact"][0].get("other").is_none(), "MCP summarizes other: {p}");
    assert_eq!(p["scope"], v["scope"], "MCP vs CLI scope: {p} vs {v}");
    assert_eq!(p["kind"], "symbol", "{p}");
    assert!(p.get("mass_pct").is_none(), "solo la cadena: {p}");
    assert!(p["caveat"].as_str().is_some_and(|c| c.contains("firm")), "{p}");
}

/// Python: misma forma — objetivo <- medio <- cima.
fn espacio_py() -> Dir {
    let dir = fixture("impact-py");
    config_minima(&dir, "python");
    write(&dir, "src/precios.py", "def precio_final(n):\n    return n + 1\n");
    write(
        &dir,
        "src/medio.py",
        "from precios import precio_final\n\n\ndef con_recargo(n):\n    return precio_final(n) + 2\n",
    );
    write(
        &dir,
        "src/cima.py",
        "from medio import con_recargo\n\n\ndef total(n):\n    return con_recargo(n)\n",
    );
    dir
}

#[test]
fn el_impacto_python_cuadra_con_el_calculo_ingenuo() {
    let dir = espacio_py();
    let target = "src/precios.py::precio_final";
    let v = impacto_json(&dir.0, target);
    assert_eq!(archivos_impacto(&v), ingenuo(&dir.0, target), "{v}");
    let imp = &v["impact"][0];
    let cima = imp["product"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["file"] == "src/cima.py")
        .unwrap_or_else(|| panic!("cima row: {imp}"));
    assert_eq!(cima["distance"], 2, "{cima}");
    assert_eq!(cima["uses"], "con_recargo", "{cima}");
}

/// Rust: objetivo <- medio <- cima, a same-file helper marked, and a
/// test the chain must not continue through.
fn espacio_rs() -> Dir {
    let dir = fixture("impact-rs");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &dir,
        "src/lib.rs",
        "pub mod objetivo;\npub mod medio;\npub mod cima;\n",
    );
    write(
        &dir,
        "src/objetivo.rs",
        "pub fn objetivo19(n: u32) -> u32 {\n    n + 1\n}\n\n\
         pub fn ayuda19(n: u32) -> u32 {\n    objetivo19(n)\n}\n",
    );
    write(
        &dir,
        "src/medio.rs",
        "use crate::objetivo::objetivo19;\n\n\
         pub fn medio19(n: u32) -> u32 {\n    objetivo19(n) + 2\n}\n",
    );
    write(
        &dir,
        "src/cima.rs",
        "use crate::medio::medio19;\n\n\
         pub fn cima19(n: u32) -> u32 {\n    medio19(n)\n}\n",
    );
    write(
        &dir,
        "tests/t.rs",
        "use fx::objetivo::objetivo19;\n\n\
         pub fn llamador19(n: u32) -> u32 {\n    objetivo19(n)\n}\n\n\
         #[test]\nfn comprueba19() {\n    assert_eq!(llamador19(1), 2);\n}\n",
    );
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&dir.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    dir
}

#[test]
fn el_impacto_rust_cuadra_con_el_calculo_ingenuo_y_marca_el_mismo_archivo() {
    let dir = espacio_rs();
    let target = "src/objetivo.rs::objetivo19";
    let v = impacto_json(&dir.0, target);
    assert_eq!(archivos_impacto(&v), ingenuo(&dir.0, target), "{v}");
    let imp = &v["impact"][0];
    // Same-file helper: shown apart with its mark, in production too.
    let same = imp["product"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["file"] == "src/objetivo.rs")
        .unwrap_or_else(|| panic!("same-file row: {imp}"));
    assert_eq!(same["same_file"], true, "{same}");
    assert_eq!(same["distance"], 1, "{same}");
    // The test file is apart, and nothing is reached through it.
    let otros: Vec<&str> = imp["other"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["file"].as_str().unwrap())
        .collect();
    assert_eq!(otros, ["tests/t.rs"], "{imp}");
    assert_eq!(imp["other_total"], otros.len() as u64, "{imp}");
    // Text marks "(same file)" and names the chain's sections.
    let (code, out, err) = run(&dir.0, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("(same file)"), "{out}");
    assert!(out.contains("product:"), "{out}");
    assert!(out.contains("other:"), "{out}");
}

#[test]
fn la_lista_de_impacto_no_tiene_tope_en_texto_ni_en_json() {
    let dir = fixture("impact-muchos");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"fxmany\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    let mut mods = String::from("pub mod objetivo;\n");
    write(
        &dir,
        "src/objetivo.rs",
        "pub fn blanco19(n: u32) -> u32 {\n    n\n}\n",
    );
    for i in 0..15 {
        let name = format!("user{i:02}");
        mods.push_str(&format!("pub mod {name};\n"));
        write(
            &dir,
            &format!("src/{name}.rs"),
            &format!(
                "use crate::objetivo::blanco19;\n\npub fn {name}19(n: u32) -> u32 {{\n    blanco19(n)\n}}\n"
            ),
        );
    }
    write(&dir, "src/lib.rs", &mods);
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&dir.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    let v = impacto_json(&dir.0, "src/objetivo.rs::blanco19");
    assert_eq!(v["impact"][0]["product_total"], 15, "{v}");
    let (code, out, err) = run(&dir.0, &["--orient", "src/objetivo.rs::blanco19", "--impact"]);
    assert_eq!(code, 0, "{err}");
    // Ordinary --orient caps its firm list in text; --impact does not.
    assert!(!out.contains("more firm uses"), "{out}");
    for i in 0..15 {
        assert!(out.contains(&format!("src/user{i:02}.rs")), "user{i:02} in text:\n{out}");
    }
}

#[test]
fn una_rama_de_modulo_sin_segunda_punta_se_advierte_en_texto_y_json() {
    let dir = fixture("impact-modulo");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"fxmod\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &dir,
        "src/lib.rs",
        "pub mod objetivo;\npub mod mente;\npub mod importa;\n",
    );
    write(
        &dir,
        "src/objetivo.rs",
        "pub fn blanco19(n: u32) -> u32 {\n    n + 1\n}\n",
    );
    // mente only re-exports at module level: no symbol of mente
    // calls blanco19, so the branch ends there — while importa
    // imports a symbol of mente.
    write(
        &dir,
        "src/mente.rs",
        "pub use crate::objetivo::blanco19;\n\npub fn en_mente19() -> u32 {\n    7\n}\n",
    );
    write(
        &dir,
        "src/importa.rs",
        "use crate::mente::en_mente19;\n\npub fn importa19() -> u32 {\n    en_mente19()\n}\n",
    );
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&dir.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    let target = "src/objetivo.rs::blanco19";
    let v = impacto_json(&dir.0, target);
    let imp = &v["impact"][0];
    let mente = imp["product"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["file"] == "src/mente.rs")
        .unwrap_or_else(|| panic!("module row should be listed: {imp}"));
    assert_eq!(mente["module_ref"], true, "{mente}");
    let ends = imp["module_terminated"]
        .as_array()
        .unwrap_or_else(|| panic!("module_terminated warning expected: {imp}"));
    assert!(
        ends.iter().any(|e| e["file"] == "src/mente.rs"
            && e["importers"].as_array().is_some_and(|a| a.iter().any(|i| i == "src/importa.rs"))),
        "the importer is named: {imp}"
    );
    // importa19 is behind the ended branch: not a row.
    assert!(
        !archivos_impacto(&v).contains("src/importa.rs"),
        "behind a module end the chain does not go: {v}"
    );
    let (code, out, err) = run(&dir.0, &["--orient", target, "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("not assured:"), "{out}");
    assert!(out.contains("src/mente.rs"), "{out}");
    assert!(out.contains("src/importa.rs"), "{out}");
}

#[test]
fn un_archivo_como_objetivo_de_impacto_es_un_error_que_dice_como_pedirlo() {
    let dir = espacio_rs();
    let (code, out, err) = run(&dir.0, &["--orient", "src/objetivo.rs", "--impact"]);
    assert_eq!(code, 2, "{out}{err}");
    assert!(err.contains("--impact needs a symbol target"), "{err}");
    assert!(err.contains("<file>::<symbol>"), "{err}");
    // The MCP answers with the same error, not a guessed chain.
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/objetivo.rs", "impact": true}),
    );
    assert!(
        p["error"].as_str().is_some_and(|e| e.contains("--impact needs a symbol target")),
        "{p}"
    );
}

#[test]
fn impact_sin_orient_o_con_flow_html_mermaid_se_rechaza() {
    let dir = espacio_ts();
    for args in [
        &["--impact"][..],
        &["--orient", "src/precios.ts::precioFinal", "--impact", "--flow"],
        &["--orient", "src/precios.ts::precioFinal", "--impact", "--html"],
        &["--orient", "src/precios.ts::precioFinal", "--impact", "--mermaid"],
        &["--orient", "src/precios.ts::precioFinal", "--flow", "--impact"],
    ] {
        let (code, out, err) = run(&dir.0, args);
        assert_eq!(code, 2, "{args:?}: {out}{err}");
        assert_eq!(out, "", "{args:?}");
        assert!(
            err.starts_with("mcview: --impact has no effect in this command"),
            "{args:?}: {err}"
        );
    }
    // impact + flow is also rejected by the MCP, with words.
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/precios.ts::precioFinal", "impact": true, "flow": true}),
    );
    assert!(
        p["error"].as_str().is_some_and(|e| e.contains("impact cannot combine with flow")),
        "{p}"
    );
}

#[test]
fn un_simbolo_sin_usuarios_lo_dice_sin_declararlo_seguro_de_borrar() {
    let dir = espacio_ts();
    write(
        &dir,
        "src/sola.ts",
        "export function solitaria19(n: number) { return n; }\n",
    );
    let (code, out, err) = run(&dir.0, &["--orient", "src/sola.ts::solitaria19", "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("no firm uses"), "{out}");
    assert!(
        out.contains("does not prove it is safe to delete"),
        "{out}"
    );
    let v = impacto_json(&dir.0, "src/sola.ts::solitaria19");
    assert_eq!(v["impact"][0]["product_total"], 0, "{v}");
    assert_eq!(v["impact"][0]["other_total"], 0, "{v}");
}

#[test]
fn ayuda_y_documentacion_nombran_el_impacto_y_su_que_sigue() {
    let dir = fixture("impact-ayuda");
    let (code, out, err) = run(&dir, &["--help"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("--impact"), "{out}");
    let root = repo_root();
    let leer = |rel: &str| {
        std::fs::read_to_string(root.join(rel))
            .unwrap_or_else(|e| panic!("{rel}: {e}"))
    };
    for rel in ["docs/commands.md", "docs/reading-output.md"] {
        let text = leer(rel);
        assert!(text.contains("--impact"), "{rel} names --impact");
        assert!(
            text.contains("derived type"),
            "{rel} explains executing code"
        );
    }
    let instr = leer("crates/cli/src/mcp_instructions.txt");
    assert!(instr.contains("impact: true"), "mcp_instructions: {instr}");
    let cli_ref = leer("skills/mcview/references/cli.md");
    assert!(cli_ref.contains("--impact"), "skill cli.md names --impact");
    let mcp_ref = leer("skills/mcview/references/mcp.md");
    assert!(mcp_ref.contains("impact"), "skill mcp.md names impact");
    let skill = leer("skills/mcview/SKILL.md");
    assert!(skill.contains("--impact"), "SKILL.md names --impact");
    // The changelog's section of the release that shipped the flag carries
    // the (since ...) mark.
    let change = leer("CHANGELOG.md");
    let released = change
        .split("\n## [0.7.0]")
        .nth(1)
        .expect("0.7.0 section")
        .split("\n## ")
        .next()
        .expect("section end");
    assert!(released.contains("--impact"), "{released}");
    assert!(
        released.contains("(since 0.7.0)"),
        "the since mark travels with the new flag: {released}"
    );
}
