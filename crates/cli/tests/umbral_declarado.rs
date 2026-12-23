//! AUD-17: `[duplicates] min_statements` vale igual en `--duplicates`,
//! `--exists` y sus gemelos del MCP. Sin declararlo rige 4, y 4 es también
//! el mínimo posible.

mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

/// Una función de `n` sentencias; el nombre no entra en la forma.
fn funcion(nombre: &str, n: usize) -> String {
    let mut s = format!("def {nombre}(a, b):\n");
    for i in 1..n {
        s.push_str(&format!("    v{i} = a + b * {i}\n"));
    }
    s.push_str("    return a\n");
    s
}

/// Gemelas de 3, 4 y 7 sentencias, cada copia en su archivo.
fn proyecto(nombre: &str) -> Dir {
    let d = Dir(fixture(nombre));
    for lado in ["a", "b"] {
        let texto: Vec<String> = [("tres", 3), ("cuatro", 4), ("siete", 7)]
            .iter()
            .map(|(base, n)| funcion(&format!("{base}_{lado}"), *n))
            .collect();
        write(&d.0, &format!("src/{lado}.py"), &texto.join("\n\n"));
    }
    d
}

fn declara(dir: &Path, min: Option<u32>) {
    let mut toml = "[project]\nname = \"umbral\"\nroot = \".\"\nlanguage = \"python\"\n".to_owned();
    if let Some(m) = min {
        toml.push_str(&format!("\n[duplicates]\nmin_statements = {m}\n"));
    }
    write(dir, "mcview.toml", &toml);
}

/// Los grupos de gemelas, por la CLI; el MCP tiene que dar los mismos.
fn gemelas(dir: &Path) -> Vec<String> {
    let cli = json(dir, &["--duplicates"]);
    let mcp = mcp(dir, "mcview_duplicates", json!({}));
    for campo in ["analizadas", "total", "type12", "type3"] {
        assert_eq!(cli[campo], mcp[campo], "{campo}");
    }
    let mut grupos: Vec<String> = cli["type12"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| {
            let nombres = g["symbols"].as_array().unwrap().iter();
            nombres.map(|s| s["name"].as_str().unwrap()).min().unwrap().to_owned()
        })
        .collect();
    grupos.sort();
    grupos
}

/// Las funciones de un candidato que `--exists` reconoce por su forma. Usa
/// el caché a propósito: el memo de `--exists` no puede fijar el umbral.
fn por_forma(dir: &Path) -> Vec<String> {
    let texto: Vec<String> = [("x3", 3), ("x4", 4), ("x7", 7)]
        .iter()
        .map(|(nombre, n)| funcion(nombre, *n))
        .collect();
    let texto = texto.join("\n\n");
    write(dir, "nuevo/c.py", &texto);
    let (rc, out, err) = run(dir, &["--exists", "nuevo/c.py", "--json"]);
    assert_eq!(rc, 0, "{err}");
    let cli: Value = serde_json::from_str(&out).unwrap();
    let mcp = mcp(dir, "mcview_exists", json!({"content": texto, "path": "nuevo/c.py"}));
    std::fs::remove_file(dir.join("nuevo/c.py")).unwrap();
    for campo in ["new", "by_name", "by_shape"] {
        assert_eq!(cli[campo], mcp[campo], "{campo}");
    }
    cli["by_shape"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn duplicates_respeta_el_umbral_declarado() {
    let d = proyecto("umbral-dup");
    for (min, esperado) in [
        (None, vec!["cuatro_a", "siete_a"]),
        (Some(6), vec!["siete_a"]),
        (Some(8), vec![]),
        (Some(2), vec!["cuatro_a", "siete_a"]),
    ] {
        declara(&d.0, min);
        assert_eq!(gemelas(&d.0), esperado, "min_statements = {min:?}");
    }
}

#[test]
fn encabezado_muestra_el_minimo_efectivo() {
    // T-RUST-19EM (#323): con `min_statements = 2` el análisis nunca bajó
    // de 4 (`MIN_STATEMENTS_FN`) ni el de bloques de 3
    // (`MIN_STATEMENTS_BLOCK`), pero el encabezado decía ≥2 en ambos. El
    // encabezado muestra el mínimo aplicado de verdad en `--duplicates`
    // y en el resumen; con 6 declarados, muestra 6.
    let d = proyecto("umbral-encabezado");
    for (min_fn, min_blk, esp_fn, esp_blk) in [(2, 2, 4, 3), (6, 6, 6, 6)] {
        write(
            &d.0,
            "mcview.toml",
            &format!(
                "[project]\nname = \"umbral\"\nroot = \".\"\nlanguage = \"python\"\n\
                 \n[duplicates]\nmin_statements = {min_fn}\nmin_statements_block = {min_blk}\n"
            ),
        );
        for args in [&["--duplicates"][..], &[][..]] {
            let (rc, out, err) = run(&d.0, args);
            assert_eq!(rc, 0, "{err}");
            assert!(
                out.contains(&format!("functions (≥{esp_fn} statements")),
                "min_statements = {min_fn} con {args:?} dice ≥{esp_fn}:\n{out}"
            );
            assert!(
                out.contains(&format!("nested blocks with ≥{esp_blk}")),
                "min_statements_block = {min_blk} con {args:?} dice ≥{esp_blk}:\n{out}"
            );
        }
    }
}

#[test]
fn exists_respeta_el_umbral_declarado() {
    let d = proyecto("umbral-exists");
    for (min, esperado) in [
        (None, vec!["x4", "x7"]),
        (Some(6), vec!["x7"]),
        (Some(8), vec![]),
        (Some(2), vec!["x4", "x7"]),
    ] {
        declara(&d.0, min);
        assert_eq!(por_forma(&d.0), esperado, "min_statements = {min:?}");
    }
}
