//! Candados de T-RUST-19DS: `--status` con un estado que no existe dice
//! cuáles existen, en vez de contestar «0 symbols» como si el nivel
//! estuviera vacío. Fixture sintético mínimo (patrón de `parity.rs`):
//! hermético, sin procesos salvo el propio binario.

mod common;
use common::*;
use std::path::Path;

/// La lista válida, copiada a propósito en el test: si `ORDEN` cambia,
/// este candado obliga a revisar el mensaje y la documentación.
const ESTADOS: [&str; 5] = [
    "ALIVE_PRODUCT",
    "ALIVE_PRODUCT_WEAK",
    "ALIVE_NOT_PRODUCT",
    "ALIVE_BY_NESTING",
    "DEAD_CANDIDATE",
];

fn write_toml(dir: &Path) {
    write_file(
        dir,
        "mcview.toml",
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    );
    write_file(
        dir,
        "app/main.py",
        "def main():\n    helper()\n\ndef helper():\n    return 1\n",
    );
}

fn assert_nombra_los_validos(err: &str) {
    for estado in ESTADOS {
        assert!(
            err.contains(estado),
            "stderr no nombra el estado válido {estado}: {err:?}"
        );
    }
}

#[test]
fn estado_desconocido_en_texto_sale_2_y_nombra_los_validos() {
    let dir = fixture("status-inventado");
    write_toml(&dir);
    let (code, out, err) = run(&dir, &["--status", "INVENTADO"]);
    assert_eq!(code, 2, "un estado desconocido es error de uso: {err}");
    assert_eq!(out, "", "stdout no finge una respuesta vacía");
    assert!(
        err.contains("INVENTADO"),
        "el error nombra lo pedido: {err:?}"
    );
    assert_nombra_los_validos(&err);
}

#[test]
fn estado_desconocido_con_json_no_imprime_una_lista_vacia() {
    let dir = fixture("status-inventado-json");
    write_toml(&dir);
    let (code, out, err) = run(&dir, &["--status", "INVENTADO", "--json"]);
    assert_eq!(code, 2, "un estado desconocido es error de uso: {err}");
    assert_eq!(out, "", "`[]` parecería una respuesta: no se imprime");
    assert_nombra_los_validos(&err);
}

#[test]
fn sin_valor_nombra_los_validos() {
    let dir = fixture("status-sin-valor");
    write_toml(&dir);
    let (code, out, err) = run(&dir, &["--status"]);
    assert_eq!(code, 2, "falta el valor: {err}");
    assert_eq!(out, "");
    assert!(
        err.contains("needs a value"),
        "conserva el diagnóstico de siempre: {err:?}"
    );
    assert_nombra_los_validos(&err);
}

#[test]
fn cada_estado_valido_responde_igual_que_hoy() {
    let dir = fixture("status-validos");
    write_toml(&dir);
    for estado in ESTADOS {
        let (code, out, err) = run(&dir, &["--status", estado]);
        assert_eq!(code, 0, "{estado}: {err}");
        let primera = out.lines().next().unwrap_or("");
        assert!(
            primera.starts_with(&format!("{estado} — ")),
            "{estado}: la primera línea sigue siendo el nivel y su glosa: {out:?}"
        );
        let segunda = out.lines().nth(1).unwrap_or("");
        assert!(
            segunda.trim_end().ends_with(" symbols"),
            "{estado}: la segunda línea sigue siendo el conteo: {out:?}"
        );

        let (code, out, err) = run(&dir, &["--status", estado, "--json"]);
        assert_eq!(code, 0, "{estado} --json: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).expect("--json es JSON");
        assert!(v.is_array(), "{estado}: sigue siendo un arreglo: {out}");
    }
}

#[test]
fn estado_valido_con_cero_simbolos_sigue_siendo_cero_y_codigo_0() {
    let dir = fixture("status-vacio");
    write_toml(&dir);
    // Sin homónimos, ALIVE_PRODUCT_WEAK está vacío: eso NO es un error.
    let (code, out, err) = run(&dir, &["--status", "ALIVE_PRODUCT_WEAK"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("  0 symbols"),
        "un nivel válido vacío dice 0 symbols: {out:?}"
    );

    let (code, out, err) = run(&dir, &["--status", "ALIVE_PRODUCT_WEAK", "--json"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.trim(), "[]", "y su JSON es la lista vacía de siempre");
}

#[test]
fn minusculas_no_son_alias() {
    let dir = fixture("status-minusculas");
    write_toml(&dir);
    // Decisión de T-RUST-19DS: se compara exacto, `dead_candidate` no
    // se acepta y no se inventan alias (`dead` tampoco).
    let (code, _out, err) = run(&dir, &["--status", "dead_candidate"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("DEAD_CANDIDATE"), "{err:?}");
}
