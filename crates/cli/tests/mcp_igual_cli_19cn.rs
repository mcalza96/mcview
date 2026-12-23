//! T-RUST-19CN: `mcview_map` y `mcview_duplicates` responden lo mismo que
//! `--map --json` y `--duplicates --json`; el MCP solo agrega `caveat` y
//! `_seconds`.

mod common;
use common::*;
use serde_json::{json, Value};

fn sin_lo_propio(mut v: Value) -> Value {
    let campos = v.as_object_mut().unwrap();
    assert!(campos.remove("caveat").is_some_and(|c| c.is_string()), "falta caveat");
    assert!(campos.remove("_seconds").is_some(), "falta _seconds");
    v
}

fn proyecto(nombre: &str) -> Dir {
    let d = Dir(fixture(nombre));
    write(&d.0, "mcview.toml", "[project]\nname = \"par\"\nroot = \".\"\nlanguage = \"python\"\n");
    let cuerpo = "(a, b):\n    x = a + b\n    y = x * 2\n    z = y - a\n    return z\n";
    for (archivo, nombre) in [("a", "uno"), ("b", "dos"), ("generated/c", "tres")] {
        write(&d.0, &format!("src/{archivo}.py"), &format!("def {nombre}{cuerpo}"));
    }
    write(&d.0, "src/main.py", "from src.a import uno\n\ndef main():\n    return uno(1, 2)\n");
    d
}

#[test]
fn duplicates_igual_en_mcp_y_cli() {
    let d = proyecto("19cn-duplicates");
    let todos = json(&d.0, &["--duplicates"]);
    assert_eq!(todos["total"], 1, "{todos}");
    assert_eq!(sin_lo_propio(mcp(&d.0, "mcview_duplicates", json!({}))), todos);
    for (target, total) in [("src/a.py", json!(1)), ("src/main.py", json!(0)), ("no-existe", Value::Null)] {
        let cli = json(&d.0, &["--duplicates", target]);
        assert_eq!(cli["total"], total, "{cli}");
        let herramienta = mcp(&d.0, "mcview_duplicates", json!({"target": target}));
        assert_eq!(sin_lo_propio(herramienta), cli, "{target}");
    }
}

#[test]
fn map_igual_en_mcp_y_cli() {
    let d = proyecto("19cn-map");
    let mut cli = json(&d.0, &["--map"]);
    assert_eq!(cli["files"].as_array().unwrap().len(), 4, "{cli}");
    assert_eq!(sin_lo_propio(mcp(&d.0, "mcview_map", json!({}))), cli);
    // `limit` recorta las filas, no la concentración.
    cli["files"].as_array_mut().unwrap().truncate(1);
    assert_eq!(sin_lo_propio(mcp(&d.0, "mcview_map", json!({"limit": 1}))), cli);
}
