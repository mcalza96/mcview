//! T-RUST-19EW: las seis formas de nombrar una función valen en las
//! cuatro consultas (`--orient`, `--sequence` en entrada y en `--to`,
//! `--duplicates`, `--calls`) y en sus tools MCP equivalentes; la misma
//! forma lleva al mismo símbolo, comparado por id. Trampas: nombre
//! ambiguo en `--calls` (error con los ids, nunca una elección), archivo
//! con `#` exacto que gana como ruta, identificador con línea vieja
//! (uno solo en la ruta vale; con varios manda el que contiene la línea;
//! sin ninguno, error) y error con ejemplo válido y nombres del archivo.

mod common;
use common::*;
use serde_json::{json, Value};

const TOML_19EW: &str = "[project]\nname = \"fx\"\nlanguage = \"rust\"\nroot = \".\"\n\n\
[roots]\ndirs = [\"src\"]\nproduct_dirs = [\"src\"]\n";

/// `objetivo` vive una sola vez (`src/a.rs:1`), tiene un duplicado
/// exacto en `src/b.rs` (`otro`) para que `--duplicates` lo toque, y
/// `fantasma` vive en ambos archivos para el nombre ambiguo.
fn proyecto_formas(nombre: &str) -> Dir {
    let d = fixture(&format!("19ew-{nombre}"));
    write(&d, "mcview.toml", TOML_19EW);
    write(
        &d,
        "src/a.rs",
        "pub fn objetivo() -> i32 {\n    let x = helper();\n    let y = x + 1;\n    let z = y + 1;\n    z\n}\npub fn helper() -> i32 { 1 }\npub fn fantasma() -> i32 { 1 }\npub fn caller() -> i32 { objetivo() + fantasma() }\n",
    );
    write(
        &d,
        "src/b.rs",
        "pub fn otro() -> i32 {\n    let x = helper();\n    let y = x + 1;\n    let z = y + 1;\n    z\n}\npub fn fantasma() -> i32 { 2 }\n",
    );
    d
}

/// Las seis formas de `T-RUST-19EW` para el mismo símbolo.
const FORMAS: [&str; 6] = [
    "objetivo",
    "src/a.rs::objetivo",
    "src/a.rs:objetivo",
    "src/a.rs:1",
    "src/a.rs:1:objetivo",
    "src/a.rs#objetivo",
];

fn ids_en_duplicados(v: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(grupos) = v["type12"].as_array() {
        for g in grupos {
            if let Some(syms) = g["symbols"].as_array() {
                for s in syms {
                    ids.push(format!(
                        "{}:{}:{}",
                        s["file"].as_str().unwrap_or(""),
                        s["line"],
                        s["name"].as_str().unwrap_or("")
                    ));
                }
            }
        }
    }
    ids
}

#[test]
fn las_seis_formas_llevan_al_mismo_simbolo_en_las_cuatro_consultas() {
    let d = proyecto_formas("tabla");
    for forma in FORMAS {
        let calls = json(&d.0, &["--calls", forma]);
        assert_eq!(calls["target"], "src/a.rs:1:objetivo", "calls {forma}: {calls}");

        let seq = json(&d.0, &["--sequence", forma]);
        assert_eq!(seq["starts_at"], "src/a.rs:1", "sequence {forma}: {seq}");
        assert_eq!(seq["of_candidates"], 1, "sequence {forma}: {seq}");

        let hasta = json(&d.0, &["--sequence", "caller", "--to", forma]);
        assert!(
            hasta.get("error").is_none_or(|e| e.is_null()),
            "sequence --to {forma}: {hasta}"
        );
        assert_eq!(hasta["starts_at"], "src/a.rs:9", "sequence --to {forma}: {hasta}");
        assert_eq!(hasta["dst"], forma, "sequence --to {forma}: {hasta}");

        let orient = json(&d.0, &["--orient", forma, "--no-twins"]);
        assert_eq!(orient["kind"], "symbol", "orient {forma}: {orient}");
        assert_eq!(orient["files"], json!(["src/a.rs"]), "orient {forma}: {orient}");

        let dups = json(&d.0, &["--duplicates", forma]);
        assert!(
            ids_en_duplicados(&dups).iter().any(|id| id == "src/a.rs:1:objetivo"),
            "duplicates {forma}: {dups}"
        );

        let p = mcp(&d.0, "mcview_process", json!({"target": forma}));
        assert_eq!(p["starts_at"], "src/a.rs:1", "mcp_process {forma}: {p}");
        let p_to = mcp(
            &d.0,
            "mcview_process",
            json!({"target": "caller", "to": forma}),
        );
        assert!(
            p_to.get("error").is_none_or(|e| e.is_null()),
            "mcp_process --to {forma}: {p_to}"
        );
        let o = mcp(&d.0, "mcview_orient", json!({"target": forma}));
        assert_eq!(o["files"], json!(["src/a.rs"]), "mcp_orient {forma}: {o}");
        let c = mcp(&d.0, "mcview_calls", json!({"target": forma}));
        assert_eq!(c["target"], "src/a.rs:1:objetivo", "mcp_calls {forma}: {c}");
        let du = mcp(&d.0, "mcview_duplicates", json!({"target": forma}));
        assert!(
            ids_en_duplicados(&du).iter().any(|id| id == "src/a.rs:1:objetivo"),
            "mcp_duplicates {forma}: {du}"
        );
    }
}

#[test]
fn las_formas_tras_el_prefijo_de_proyecto_valen_en_sequence_y_to() {
    let d = fixture("19ew-weave");
    write(
        &d,
        "mcview.one.toml",
        "[project]\nname = \"one\"\nroot = \"one\"\nlanguage = \"python\"\n\
         [roots]\ndirs = [\"a.py\"]\nproduct_dirs = [\"a.py\"]\n",
    );
    write(
        &d,
        "mcview.toml",
        "[project]\nname = \"one\"\nroot = \"one\"\nlanguage = \"python\"\n\
         [roots]\ndirs = [\"a.py\"]\nproduct_dirs = [\"a.py\"]\n",
    );
    write(
        &d,
        "mcview.workspace.toml",
        "[[routes]]\nname = \"r1\"\nsrc = \"one▸a.py::entrada\"\ndst = \"one▸a.py:11\"\n",
    );
    write(
        &d,
        "one/a.py",
        "def entrada(x):\n    medio(x)\n    return aparte(x)\n\n\n\
         def medio(x):\n    return salida(x)\n\n\n\
         def salida(x):\n    return x\n\n\n\
         def aparte(x):\n    return x\n",
    );
    // El nombre suelto tras `▸` abarca su archivo (4, como en 19DL);
    // las formas con ruta fijan solo el símbolo (3).
    for (forma, en_camino) in [
        ("one▸salida", 4),
        ("one▸a.py::salida", 3),
        ("one▸a.py:salida", 3),
        ("one▸a.py:10", 3),
        ("one▸a.py:10:salida", 3),
        ("one▸a.py#salida", 3),
    ] {
        let v = json(
            &d.0,
            &["--config", "mcview.one.toml", "--sequence", "one▸a.py::entrada", "--to", forma],
        );
        assert_eq!(v["en_algun_camino"], en_camino, "{forma}: {v}");
    }
    let p = mcp(
        &d.0,
        "mcview_process",
        json!({"target": "one▸a.py#entrada", "to": "one▸a.py#salida"}),
    );
    assert!(p.get("error").is_none_or(|e| e.is_null()), "{p}");
}

#[test]
fn la_forma_de_ayuda_y_del_mcp_nombran_las_formas_en_una_linea() {
    let d = proyecto_formas("ayuda");
    let (_code, out, _err) = run(&d.0, &["--help"]);
    assert!(
        out.lines().any(|l| {
            l.contains("path::symbol")
                && l.contains("path:symbol")
                && l.contains("path:line:symbol")
                && l.contains("path#symbol")
                && l.contains("(since 0.7.0)")
        }),
        "la ayuda nombra las formas en una línea:\n{out}"
    );
}

#[test]
fn trampa_nombre_ambiguo_en_calls_es_error_con_los_ids() {
    let d = proyecto_formas("ambiguo");
    let (code, _out, err) = run(&d.0, &["--calls", "fantasma"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("src/a.rs:8:fantasma"), "{err}");
    assert!(err.contains("src/b.rs:7:fantasma"), "{err}");
    assert!(err.contains("exact id"), "{err}");
}

#[test]
fn trampa_archivo_con_numeral_sigue_resolviendo_como_archivo() {
    let d = proyecto_formas("numeral");
    write(&d, "src/raro#1.rs", "pub fn rara() -> i32 { 3 }\n");
    let o = json(&d.0, &["--orient", "src/raro#1.rs", "--no-twins"]);
    assert_eq!(o["files"], json!(["src/raro#1.rs"]), "{o}");
    let seq = json(&d.0, &["--sequence", "src/raro#1.rs"]);
    assert_eq!(seq["starts_at"], "src/raro#1.rs:1", "{seq}");
    assert_eq!(seq["of_candidates"], 1, "{seq}");
}

#[test]
fn trampa_linea_vieja_un_solo_nombre_en_la_ruta_vale() {
    let d = proyecto_formas("linea-vieja-una");
    let calls = json(&d.0, &["--calls", "src/a.rs:999:objetivo"]);
    assert_eq!(calls["target"], "src/a.rs:1:objetivo", "{calls}");
    let seq = json(&d.0, &["--sequence", "src/a.rs:999:objetivo"]);
    assert_eq!(seq["starts_at"], "src/a.rs:1", "{seq}");
}

/// Dos `handle` en el mismo archivo, como en 19DL ronda 1: el primero
/// ocupa las líneas 4-6 y el segundo las 10-12 de `src/c.rs`.
fn proyecto_homonimos(nombre: &str) -> Dir {
    let d = fixture(&format!("19ew-{nombre}"));
    write(&d, "mcview.toml", TOML_19EW);
    write(
        &d,
        "src/c.rs",
        "struct A;\nstruct B;\n\nimpl A {\n    pub fn handle(&self) -> u32 {\n        first_step()\n    }\n}\n\nimpl B {\n    pub fn handle(&self) -> u32 {\n        second_step()\n    }\n}\n\nfn first_step() -> u32 { 1 }\nfn second_step() -> u32 { 2 }\n",
    );
    d
}

#[test]
fn trampa_linea_vieja_con_varios_manda_el_que_contiene_la_linea() {
    let d = proyecto_homonimos("linea-vieja-varias");
    // Línea 6: dentro del primer `handle` (su línea declarada es 5).
    let calls = json(&d.0, &["--calls", "src/c.rs:6:handle"]);
    assert_eq!(calls["target"], "src/c.rs:5:handle", "{calls}");
    // Línea 999: ningún `handle` la contiene ⇒ error, nunca adivinar.
    let (code, _out, err) = run(&d.0, &["--calls", "src/c.rs:999:handle"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("did not resolve: src/c.rs:999:handle"), "{err}");
    assert!(err.contains("path::symbol"), "{err}");
    assert!(err.contains("in src/c.rs:"), "{err}");
    assert!(err.contains("handle"), "{err}");
}

#[test]
fn error_al_no_resolver_muestra_ejemplo_y_nombres_del_archivo() {
    let d = proyecto_formas("error-forma");
    for args in [
        &["--orient", "src/a.rs::objetvo"][..],
        &["--calls", "src/a.rs::objetvo"][..],
        &["--sequence", "src/a.rs::objetvo"][..],
    ] {
        let (code, _out, err) = run(&d.0, args);
        assert_eq!(code, 2, "{args:?}: {err}");
        // La primera línea no cambia; `--calls` la imprime escapada en
        // una sola línea física, por eso se compara el prefijo.
        assert!(
            err.trim_start().starts_with("did not resolve: src/a.rs::objetvo"),
            "{args:?}: {err}"
        );
        assert!(err.contains("path::symbol"), "{args:?}: {err}");
        assert!(err.contains("(since 0.7.0)"), "{args:?}: {err}");
        assert!(err.contains("in src/a.rs:"), "{args:?}: {err}");
        assert!(err.contains("objetivo"), "{args:?}: {err}");
    }
}
