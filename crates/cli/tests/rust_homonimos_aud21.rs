//! AUD-21: en Rust, una llamada sin ruta va a la función de su archivo, no a
//! la homónima de otro. Lo cuidaba el fixture `selfcheck/rust_homonym`, cuyo
//! lector era el selfcheck en Python ya retirado.

mod common;
use common::*;

#[test]
fn la_llamada_sin_ruta_va_a_la_homonima_de_su_archivo() {
    let dir = fixture("aud21-homonimas");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"h\"\nlanguage = \"rust\"\n\n[roots]\ndirs = [\"src/lib.rs\"]\nproduct_dirs = [\"src/lib.rs\"]\n",
    );
    write(
        &dir,
        "src/lib.rs",
        "mod alfa;\nmod beta;\npub fn entra() -> i32 { alfa::llama_alfa() }\n",
    );
    write(
        &dir,
        "src/alfa.rs",
        "fn gemela() -> i32 { 1 }\npub fn llama_alfa() -> i32 { gemela() + 1 }\n",
    );
    write(&dir, "src/beta.rs", "fn gemela() -> i32 { 2 }\n");

    let muertos = json(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    let muertos: Vec<&str> = muertos
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["loc"].as_str().unwrap())
        .collect();
    assert_eq!(muertos, ["src/beta.rs:1"], "solo la homónima que nadie llama");
}
