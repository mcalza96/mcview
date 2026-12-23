//! Candados de T-RUST-19CV: `--diff` avisa cuando un subcomando propio pierde
//! a quien lo lanzaba, de punta a punta sobre fixtures git reales.
//!
//! Cada caso arma su repo temporal, commitea la base, hace el cambio y lee
//! `invocaciones_perdidas` del `--diff HEAD~1 --json`. Sin comandos de Unix:
//! corre igual en Windows.

mod common;
use common::*;

use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git corre");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn commit(dir: &Path, msg: &str) {
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", msg]);
}

fn diff_json(dir: &Path) -> Value {
    let (code, out, err) = run(dir, &["--diff", "HEAD~1", "--json"]);
    assert_eq!(code, 0, "stderr: {err}\nstdout: {out}");
    serde_json::from_str(&out).expect("JSON válido")
}

/// `(palabras, evidencia)` de cada fila, en el orden de la salida.
fn perdidas(v: &Value) -> Vec<(Vec<String>, Vec<String>)> {
    v["invocaciones_perdidas"]
        .as_array()
        .unwrap_or_else(|| panic!("invocaciones_perdidas: {v}"))
        .iter()
        .map(|p| {
            let words = |k: &str| -> Vec<String> {
                p[k].as_array()
                    .unwrap()
                    .iter()
                    .map(|w| w.as_str().unwrap().to_owned())
                    .collect()
            };
            (words("palabras"), words("evidencia"))
        })
        .collect()
}

const TOML: &str = "[project]\nname = \"mini\"\nroot = \".\"\n\n\
     [roots]\ndirs = [\"app/\", \"tests/\"]\nproduct_dirs = [\"app/\"]\n\n\
     [areas]\ntest = [\"tests/\"]\n\n\
     [modules]\n\"App\" = [\"app/\", \"tests/\"]\n";

/// El subcomando existe como literal en el código del proyecto.
const CLI: &str = "SUBCOMMANDS = {\"limpiar\": limpiar, \"diff\": diff}\n\n\
     def limpiar():\n    return 0\n\n\
     def diff():\n    return 1\n";

/// `CLI` es una variable: el binario no es literal.
const WORKER: &str = "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    subprocess.run([CLI, \"limpiar\"])\n";

/// CLI que declara `config` y `limpiar` como literales.
const CLI_DOS: &str = "SUBCOMMANDS = {\"config\": config, \"limpiar\": limpiar}\n\n\
     def config():\n    return 0\n\n\
     def limpiar():\n    return 0\n";

/// Repo temporal con `app/cli.py` y el lanzador que pida el caso,
/// commiteados como base.
fn base(nombre: &str, worker_rel: &str, worker: &str) -> Dir {
    base_cli(nombre, CLI, worker_rel, worker)
}

fn base_cli(nombre: &str, cli: &str, worker_rel: &str, worker: &str) -> Dir {
    let dir = fixture(nombre);
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    write(&dir, "mcview.toml", TOML);
    write(&dir, "app/cli.py", cli);
    write(&dir, worker_rel, worker);
    commit(&dir, "base");
    Dir(dir)
}

/// Base con `antes` en el lanzador; HEAD lo reescribe a `despues`. Devuelve
/// las filas del `--diff HEAD~1`.
fn filas_tras_reescribir(
    nombre: &str,
    cli: &str,
    rel: &str,
    antes: &str,
    despues: &str,
) -> Vec<(Vec<String>, Vec<String>)> {
    let dir = base_cli(nombre, cli, rel, antes);
    write(&dir.0, rel, despues);
    commit(&dir.0, "reescribe");
    perdidas(&diff_json(&dir.0))
}

/// Base con `antes` en el lanzador; HEAD borra el archivo.
fn filas_tras_borrar(
    nombre: &str,
    cli: &str,
    rel: &str,
    antes: &str,
) -> Vec<(Vec<String>, Vec<String>)> {
    let dir = base_cli(nombre, cli, rel, antes);
    fs::remove_file(dir.0.join(rel)).unwrap();
    commit(&dir.0, "borra");
    perdidas(&diff_json(&dir.0))
}

#[test]
fn a_borrar_quien_lanza_lista_la_invocacion_perdida() {
    let dir = base("inv-a", "app/worker.py", WORKER);
    fs::remove_file(dir.0.join("app/worker.py")).unwrap();
    commit(&dir.0, "borra worker");

    let v = diff_json(&dir.0);
    assert_eq!(
        perdidas(&v),
        vec![(
            vec!["limpiar".to_owned()],
            vec!["app/worker.py:6".to_owned()]
        )],
        "{v}"
    );
    // La señal del veredicto nombra el subcomando y su evidencia.
    let signals = v["signals"].as_array().unwrap();
    assert!(
        signals
            .iter()
            .any(|s| s.as_str().unwrap().contains("limpiar (app/worker.py:6)")),
        "{v}"
    );
    assert_eq!(v["verdict"], "review", "{v}");

    // El texto nombra la sección y la fila, y dice lo que no se ve.
    let (code, out, err) = run(&dir.0, &["--diff", "HEAD~1"]);
    assert_eq!(code, 0, "stderr: {err}");
    assert!(out.contains("SUBCOMANDOS DEL PROYECTO SIN INVOCACIÓN"), "{out}");
    assert!(out.contains("limpiar  ← app/worker.py:6"), "{out}");
    assert!(out.contains("scripts de shell"), "{out}");
    assert!(out.contains("pasada a un auxiliar"), "{out}");
}

#[test]
fn b_mover_la_llamada_a_otro_archivo_no_avisa() {
    let dir = base("inv-b", "app/worker.py", WORKER);
    fs::remove_file(dir.0.join("app/worker.py")).unwrap();
    write(
        &dir.0,
        "app/other.py",
        "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    subprocess.run([CLI, \"limpiar\"])\n",
    );
    commit(&dir.0, "mueve la llamada");

    let v = diff_json(&dir.0);
    assert!(perdidas(&v).is_empty(), "{v}");
}

#[test]
fn c_una_llamada_a_git_con_el_nombre_de_un_subcomando_propio_no_avisa() {
    let dir = base(
        "inv-c",
        "app/worker.py",
        "import subprocess\n\ndef main():\n    subprocess.run([\"git\", \"diff\"])\n",
    );
    fs::remove_file(dir.0.join("app/worker.py")).unwrap();
    commit(&dir.0, "borra la llamada a git");

    let v = diff_json(&dir.0);
    assert!(perdidas(&v).is_empty(), "{v}");
}

#[test]
fn d_borrar_la_invocacion_y_el_subcomando_no_avisa() {
    let dir = base("inv-d", "app/worker.py", WORKER);
    fs::remove_file(dir.0.join("app/worker.py")).unwrap();
    write(&dir.0, "app/cli.py", "def diff():\n    return 1\n");
    commit(&dir.0, "retira el subcomando");

    let v = diff_json(&dir.0);
    assert!(perdidas(&v).is_empty(), "{v}");
}

#[test]
fn e_la_unica_invocacion_que_queda_en_un_test_cuenta() {
    let dir = base("inv-e", "app/worker.py", WORKER);
    fs::remove_file(dir.0.join("app/worker.py")).unwrap();
    write(
        &dir.0,
        "tests/test_worker.py",
        "import subprocess\n\nCLI = \"mini\"\n\ndef test_limpia():\n    subprocess.run([CLI, \"limpiar\"])\n",
    );
    commit(&dir.0, "la llamada pasa a un test");

    let v = diff_json(&dir.0);
    assert_eq!(
        perdidas(&v),
        vec![(
            vec!["limpiar".to_owned()],
            vec!["app/worker.py:6".to_owned()]
        )],
        "{v}"
    );
}

#[test]
fn f_lo_mismo_con_command_en_rust() {
    let dir = base(
        "inv-f",
        "app/worker.rs",
        "use std::process::Command;\n\nfn main() {\n    let bin = \"mini\";\n    Command::new(bin).arg(\"limpiar\");\n}\n",
    );
    write(
        &dir.0,
        "app/cli.rs",
        "pub fn limpiar() {}\n\npub const SUB: &str = \"limpiar\";\n",
    );
    fs::remove_file(dir.0.join("app/worker.rs")).unwrap();
    commit(&dir.0, "borra el lanzador Rust");

    let v = diff_json(&dir.0);
    assert_eq!(
        perdidas(&v),
        vec![(
            vec!["limpiar".to_owned()],
            vec!["app/worker.rs:5".to_owned()]
        )],
        "{v}"
    );
}

#[test]
fn g_un_commit_que_no_toca_invocaciones_no_avisa() {
    let dir = base("inv-g", "app/worker.py", WORKER);
    write(
        &dir.0,
        "app/cli.py",
        &format!("{CLI}\n# comentario nuevo\n"),
    );
    commit(&dir.0, "comentario");

    let v = diff_json(&dir.0);
    assert!(perdidas(&v).is_empty(), "{v}");
}

#[test]
fn h_binario_literal_declarado_en_cargo_toml() {
    let dir = base(
        "inv-h",
        "app/worker.rs",
        "use std::process::Command;\n\nfn main() {\n    Command::new(\"mibin\").arg(\"correr\");\n}\n",
    );
    write(
        &dir.0,
        "Cargo.toml",
        "[package]\nname = \"mibin\"\nversion = \"0.1.0\"\n\n[[bin]]\nname = \"mibin\"\npath = \"src/main.rs\"\n",
    );
    write(&dir.0, "app/cli.rs", "pub const SUB: &str = \"correr\";\n");
    fs::remove_file(dir.0.join("app/worker.rs")).unwrap();
    commit(&dir.0, "borra el lanzador literal");

    let v = diff_json(&dir.0);
    assert_eq!(
        perdidas(&v),
        vec![(vec!["correr".to_owned()], vec!["app/worker.rs:4".to_owned()])],
        "{v}"
    );
}

// ---------------------------------------------------------------------------
// Ronda 1: la misma invocación escrita de otra forma, y las pérdidas que no
// se veían porque la cadena se cortaba en un método que no era `arg`/`args`.
// ---------------------------------------------------------------------------

const PY_BASE: &str = "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    subprocess.run([CLI, \"config\", \"limpiar\", \"--json\"])\n";

#[test]
fn i1_python_comentario_despues_del_binario_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i1",
        CLI_DOS,
        "app/worker.py",
        PY_BASE,
        "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    subprocess.run([CLI, # el binario\n \"config\", \"limpiar\", \"--json\"])\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i2_python_comentario_despues_del_subcomando_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i2",
        CLI_DOS,
        "app/worker.py",
        PY_BASE,
        "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    subprocess.run([CLI, \"config\", # el subcomando\n \"limpiar\", \"--json\"])\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i3_python_lista_sumada_a_otra_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i3",
        CLI_DOS,
        "app/worker.py",
        PY_BASE,
        "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    extra = [\"--verboso\"]\n    subprocess.run([CLI, \"config\", \"limpiar\", \"--json\"] + extra)\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i4_python_lista_en_variable_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i4",
        CLI_DOS,
        "app/worker.py",
        PY_BASE,
        "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    cmd = [CLI, \"config\", \"limpiar\", \"--json\"]\n    subprocess.run(cmd)\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

const RS_BASE: &str = "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).args([\"config\", \"limpiar\"]).status();\n}\n";

/// El mismo comando armado por partes, una sentencia por palabra.
const RS_PARTES: &str = "use std::process::Command;\n\nfn main(b: &str) {\n    let mut c = Command::new(b);\n    c.arg(\"config\");\n    c.arg(\"limpiar\");\n    c.status();\n}\n";

#[test]
fn i5_rust_env_antes_de_los_argumentos_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i5",
        CLI_DOS,
        "app/worker.rs",
        RS_BASE,
        "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).env(\"A\", \"1\").args([\"config\", \"limpiar\"]).status();\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i6_rust_current_dir_antes_de_los_argumentos_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i6",
        CLI_DOS,
        "app/worker.rs",
        RS_BASE,
        "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).current_dir(\"/\").args([\"config\", \"limpiar\"]).status();\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i7_rust_args_con_referencia_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i7",
        CLI_DOS,
        "app/worker.rs",
        RS_BASE,
        "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).args(&[\"config\", \"limpiar\"]).status();\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i8_rust_comentario_dentro_del_arreglo_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i8",
        CLI_DOS,
        "app/worker.rs",
        RS_BASE,
        "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).args([\"config\", // c\n \"limpiar\"]).status();\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i9_rust_command_en_variable_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i9",
        CLI_DOS,
        "app/worker.rs",
        RS_BASE,
        "use std::process::Command;\n\nfn main(b: &str) {\n    let mut c = Command::new(b);\n    c.args([\"config\", \"limpiar\"]);\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i13_rust_command_por_partes_junto_con_args_no_avisa() {
    let filas = filas_tras_reescribir("inv-i13", CLI_DOS, "app/worker.rs", RS_PARTES, RS_BASE);
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i14_rust_command_por_partes_junto_con_arg_arg_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-i14",
        CLI_DOS,
        "app/worker.rs",
        RS_PARTES,
        "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).arg(\"config\").arg(\"limpiar\").status();\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i10_rust_argumentos_movidos_a_un_auxiliar_no_avisan() {
    // Caso real (agent-relay 1577d0494): la cadena se reemplaza por un
    // arreglo de argumentos pasado a una función auxiliar.
    let filas = filas_tras_reescribir(
        "inv-i10",
        CLI_DOS,
        "app/worker.rs",
        "use std::process::Command;\n\nfn main(exe: &str) {\n    Command::new(&exe).arg(\"motor\").arg(\"run\").arg(\"--casa\");\n}\n",
        "fn main(exe: &str) {\n    let args = [\"motor\", \"run\", \"--casa\", exe];\n    aux(&exe, &args);\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn i11_el_cli_que_nombra_el_subcomando_no_calla_el_aviso_python() {
    let dir = base_cli(
        "inv-i11",
        CLI_DOS,
        "app/worker.py",
        "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    subprocess.run([CLI, \"config\", \"limpiar\"])\n",
    );
    write(
        &dir.0,
        "app/cli.py",
        "import sys\n\nif sys.argv[1:] == [\"config\", \"limpiar\"]:\n    print(\"nada\")\n",
    );
    fs::remove_file(dir.0.join("app/worker.py")).unwrap();
    commit(&dir.0, "el CLI recibe el subcomando");

    let v = diff_json(&dir.0);
    assert_eq!(
        perdidas(&v),
        vec![(
            vec!["config".to_owned(), "limpiar".to_owned()],
            vec!["app/worker.py:6".to_owned()]
        )],
        "{v}"
    );
}

#[test]
fn i12_el_cli_que_nombra_el_subcomando_no_calla_el_aviso_rust() {
    let dir = base_cli(
        "inv-i12",
        CLI_DOS,
        "app/worker.rs",
        RS_BASE,
    );
    write(
        &dir.0,
        "app/tabla.rs",
        "fn despacho(args: &[&str]) {\n    match args {\n        [\"config\", \"limpiar\"] => println!(\"config\"),\n        _ => {}\n    }\n}\n",
    );
    fs::remove_file(dir.0.join("app/worker.rs")).unwrap();
    commit(&dir.0, "el CLI recibe el subcomando");

    let v = diff_json(&dir.0);
    assert_eq!(
        perdidas(&v),
        vec![(
            vec!["config".to_owned(), "limpiar".to_owned()],
            vec!["app/worker.rs:4".to_owned()]
        )],
        "{v}"
    );
}

#[test]
fn j1_rust_borrar_current_dir_mas_args_se_ve() {
    let filas = filas_tras_borrar(
        "inv-j1",
        CLI_DOS,
        "app/worker.rs",
        "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).current_dir(\"/\").args([\"config\", \"limpiar\"]);\n}\n",
    );
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert_eq!(filas[0].0, ["config", "limpiar"]);
    assert!(filas[0].1[0].starts_with("app/worker.rs:"), "{filas:?}");
}

#[test]
fn j2_rust_borrar_args_con_referencia_se_ve() {
    let filas = filas_tras_borrar(
        "inv-j2",
        CLI_DOS,
        "app/worker.rs",
        "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).args(&[\"config\", \"limpiar\"]);\n}\n",
    );
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert_eq!(filas[0].0, ["config", "limpiar"]);
    assert!(filas[0].1[0].starts_with("app/worker.rs:"), "{filas:?}");
}

// ---------------------------------------------------------------------------
// Ronda 2: una ruta con espacios no rompe `--diff`, y las formas que todavía
// avisaban de más (el `*args`, la lista a un auxiliar, el `Command` por partes
// y `vec![...]`).
// ---------------------------------------------------------------------------

#[test]
fn k1_archivo_nuevo_con_espacios_no_rompe_el_diff() {
    let dir = base("inv-k1", "app/worker.py", WORKER);
    write(&dir.0, "app/mi archivo nuevo.py", "x = 1\n");
    commit(&dir.0, "archivo nuevo con espacios");

    // `diff_json` ya exige código 0 y JSON válido: la base no tiene la ruta y
    // git repite el nombre tal cual en la respuesta de ausente.
    let v = diff_json(&dir.0);
    assert!(perdidas(&v).is_empty(), "{v}");
}

#[test]
fn k2_archivo_con_espacios_que_existe_en_la_base_conserva_su_fila() {
    let dir = base_cli("inv-k2", CLI_DOS, "app/mi worker.py", PY_BASE);
    fs::remove_file(dir.0.join("app/mi worker.py")).unwrap();
    commit(&dir.0, "borra el lanzador con espacios");

    let v = diff_json(&dir.0);
    let filas = perdidas(&v);
    assert_eq!(filas.len(), 1, "{v}");
    assert_eq!(filas[0].0, ["config", "limpiar"]);
    assert!(filas[0].1[0].starts_with("app/mi worker.py:"), "{v}");
}

#[test]
fn k3_nombre_con_mas_de_dos_espacios() {
    let dir = base("inv-k3", "app/worker.py", WORKER);
    // Nombre nuevo (ausente en la base) con varios espacios: la cabecera de
    // `cat-file` repite la ruta entera antes de `missing`.
    write(&dir.0, "app/mi  archivo   raro.py", "x = 1\n");
    commit(&dir.0, "archivo nuevo con varios espacios");

    let v = diff_json(&dir.0);
    assert!(perdidas(&v).is_empty(), "{v}");
}

#[test]
fn l1_python_splat_de_una_lista_conocida_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-l1",
        CLI_DOS,
        "app/worker.py",
        PY_BASE,
        "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    args = [\"config\", \"limpiar\"]\n    subprocess.run([CLI, *args])\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn l2_python_lista_pasada_a_un_auxiliar_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-l2",
        CLI_DOS,
        "app/worker.py",
        PY_BASE,
        "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    lanza(CLI, [\"config\", \"limpiar\", \"--json\"])\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn l3_rust_command_armado_por_partes_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-l3",
        CLI_DOS,
        "app/worker.rs",
        RS_BASE,
        "use std::process::Command;\n\nfn main(b: &str) {\n    let mut c = Command::new(b);\n    c.arg(\"config\");\n    c.arg(\"limpiar\");\n    c.status();\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn l4_rust_args_con_vec_no_avisa() {
    let filas = filas_tras_reescribir(
        "inv-l4",
        CLI_DOS,
        "app/worker.rs",
        RS_BASE,
        "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).args(vec![\"config\", \"limpiar\"]).status();\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn j3_python_borrar_el_splat_se_ve() {
    let filas = filas_tras_borrar(
        "inv-j3",
        CLI_DOS,
        "app/worker.py",
        "import subprocess\n\nCLI = \"mini\"\n\ndef main():\n    args = [\"config\", \"limpiar\"]\n    subprocess.run([CLI, *args])\n",
    );
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert_eq!(filas[0].0, ["config", "limpiar"]);
    assert!(filas[0].1[0].starts_with("app/worker.py:"), "{filas:?}");
}

#[test]
fn j4_rust_borrar_el_command_por_partes_se_ve() {
    let filas = filas_tras_borrar(
        "inv-j4",
        CLI_DOS,
        "app/worker.rs",
        "use std::process::Command;\n\nfn main(b: &str) {\n    let mut c = Command::new(b);\n    c.arg(\"config\");\n    c.arg(\"limpiar\");\n}\n",
    );
    // Una sola fila: el Command armado por partes es una invocación, no un
    // prefijo por sentencia.
    assert_eq!(filas.len(), 1, "{filas:?}");
    let (_, evidencia) = filas
        .iter()
        .find(|f| f.0 == ["config", "limpiar"])
        .unwrap_or_else(|| panic!("{filas:?}"));
    assert!(evidencia[0].starts_with("app/worker.rs:"), "{filas:?}");
}

#[test]
fn m1_rust_cadena_env_por_partes_no_avisa() {
    // T-RUST-19EA: `config` entra por una cadena sobre la variable y
    // `limpiar` por una sentencia suelta después; el orden en el archivo
    // manda, así que el subcomando no se perdió.
    let filas = filas_tras_reescribir(
        "inv-m1",
        CLI_DOS,
        "app/worker.rs",
        RS_PARTES,
        "use std::process::Command;\n\nfn main(b: &str) {\n    let mut c = Command::new(b);\n    c.env(\"A\", \"1\").arg(\"config\");\n    c.arg(\"limpiar\");\n    c.status();\n}\n",
    );
    assert!(filas.is_empty(), "{filas:?}");
}

#[test]
fn m2_rust_quitar_limpiar_de_la_cadena_por_partes_se_ve() {
    // La otra mitad del candado: quitar de verdad `c.arg("limpiar")` sigue
    // avisando «config limpiar».
    let filas = filas_tras_reescribir(
        "inv-m2",
        CLI_DOS,
        "app/worker.rs",
        RS_PARTES,
        "use std::process::Command;\n\nfn main(b: &str) {\n    let mut c = Command::new(b);\n    c.env(\"A\", \"1\").arg(\"config\");\n    c.status();\n}\n",
    );
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert_eq!(filas[0].0, ["config", "limpiar"], "{filas:?}");
    assert!(filas[0].1[0].starts_with("app/worker.rs:"), "{filas:?}");
}

#[test]
fn j5_rust_borrar_args_con_vec_se_ve() {
    let filas = filas_tras_borrar(
        "inv-j5",
        CLI_DOS,
        "app/worker.rs",
        "use std::process::Command;\n\nfn main(b: &str) {\n    Command::new(b).args(vec![\"config\", \"limpiar\"]);\n}\n",
    );
    assert_eq!(filas.len(), 1, "{filas:?}");
    assert_eq!(filas[0].0, ["config", "limpiar"]);
    assert!(filas[0].1[0].starts_with("app/worker.rs:"), "{filas:?}");
}
