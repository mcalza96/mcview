//! T-RUST-19EY (cli): `--orient src/calc.ts::compute` says who reaches
//! `compute` through the `TABLE` constant — in text with `(via TABLE)`,
//! in JSON with the `via` field, and through the MCP tool as well. The
//! module reference from the defining file keeps its place and gains
//! the real line; `firm_users` does not move.

mod common;
use common::*;

use serde_json::json;

fn fixture_via() -> Dir {
    let dir = fixture("via19ey");
    write(
        &dir,
        "mcview.toml",
        "[project]\n\
         name = \"mini\"\n\
         root = \".\"\n\
         language = \"typescript\"\n\n\
         [roots]\n\
         dirs = [\"src/\"]\n\n\
         [modules]\n\
         \"App\" = [\"src/\"]\n",
    );
    write(
        &dir,
        "src/calc.ts",
        "export function compute(x: number) { return x + 1; }\n",
    );
    write(
        &dir,
        "src/table.ts",
        "import { compute } from \"./calc\";\n\
         export const TABLE = { ret: { label: \"r\", run: compute } };\n\
         export function viaTable(k: \"ret\") { return TABLE[k].run(1); }\n",
    );
    write(
        &dir,
        "src/user.ts",
        "import { TABLE } from \"./table\";\n\
         export function outside() { return TABLE.ret.run(2); }\n",
    );
    dir
}

fn filas_via(v: &serde_json::Value) -> Vec<serde_json::Value> {
    v["symbol_targets"][0]["uses"]
        .as_array()
        .expect("symbol_targets.uses")
        .iter()
        .filter(|u| !u["via"].as_str().unwrap_or("").is_empty())
        .cloned()
        .collect()
}

#[test]
fn el_json_lista_los_usos_via_sin_mover_firm_users() {
    let dir = fixture_via();
    let v = json(&dir.0, &["--orient", "src/calc.ts::compute", "--no-twins"]);
    let t = &v["symbol_targets"][0];
    let vias = filas_via(&v);
    assert_eq!(vias.len(), 2, "{v}");
    let por_simbolo: std::collections::BTreeMap<&str, &serde_json::Value> = vias
        .iter()
        .map(|u| (u["symbol"].as_str().unwrap(), u))
        .collect();
    let via_table = por_simbolo["viaTable"];
    assert_eq!(via_table["file"], "src/table.ts");
    assert_eq!(via_table["line"], 3);
    assert_eq!(via_table["via"], "TABLE");
    let outside = por_simbolo["outside"];
    assert_eq!(outside["file"], "src/user.ts");
    assert_eq!(outside["line"], 2);
    assert_eq!(outside["via"], "TABLE");
    // El uso de módulo se conserva y trae la línea real (2, no 0).
    let modulo = t["uses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["module_ref"] == true)
        .unwrap_or_else(|| panic!("fila de módulo en {t}"));
    assert_eq!(modulo["file"], "src/table.ts");
    assert_eq!(modulo["line"], 2, "línea real de la definición de TABLE: {t}");
    // La definición de diseño: lo indirecto no suma usuarios firmes.
    assert_eq!(t["firm_users"], 1, "{t}");
    assert_eq!(v["firm_users"], 1, "{v}");
}

#[test]
fn el_texto_dice_via_table_en_la_fila_y_el_mcp_trae_lo_mismo() {
    let dir = fixture_via();
    let (code, out, err) = run(&dir.0, &["--orient", "src/calc.ts::compute", "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("(via TABLE)"),
        "el texto nombra la constante:\n{out}"
    );
    let v = json(&dir.0, &["--orient", "src/calc.ts::compute", "--no-twins"]);
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/calc.ts::compute", "twins": false, "full": true}),
    );
    assert_eq!(filas_via(&p), filas_via(&v), "MCP vs CLI: {p} vs {v}");
    assert_eq!(p["firm_users"], v["firm_users"], "MCP vs CLI: {p} vs {v}");
}
