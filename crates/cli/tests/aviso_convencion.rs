//! Candados de T-RUST-19AA (sigue a 19V): `--status` avisa por stderr
//! cuando el `mcview.toml` declara menos raíces de las que `--init`
//! detecta hoy — convención (19V), API pública Python (19O) y
//! `build.rs`/bins de Rust (19S) — sin tocar el JSON de stdout.
//!
//! - Config vieja Next (declara 1 de 3 archivos de convención) ⇒ avisa
//!   en stderr y el stdout sigue siendo un array JSON parseable, sin la
//!   línea del aviso.
//! - Config vieja Python (1 raíz) con paquete de 3 `__init__` públicos
//!   ⇒ avisa.
//! - Rust con `build.rs` no declarado ⇒ avisa.
//! - Config al día (la que escribe `--init` hoy) ⇒ no avisa.
//! - El aviso nunca contamina stdout (JSON intacto, candado 4).

mod common;
use common::*;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};


fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-cli-19v-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Mini-Next: 3 archivos que el framework carga por convención.
fn write_next(dir: &Path) {
    write(
        dir,
        "package.json",
        "{\"name\": \"mini\", \"dependencies\": {\"next\": \"14.0.0\"}}",
    );
    for rel in [
        "app/page.tsx",
        "app/layout.tsx",
        "app/dashboard/page.tsx",
    ] {
        write(
            dir,
            rel,
            "export default function X() { return null; }\n",
        );
    }
}

/// Paquete Python con 3 `__init__.py` públicos: `pkg` reexporta
/// `foo`/`bar`, `pkg.sub1` reexporta `bar`, `pkg.sub2` reexporta `baz`.
/// `--init` deriva 9 raíces (archivos + superficies `archivo:Nombre`).
fn write_py_pkg(dir: &Path) {
    write(dir, "pyproject.toml", "[project]\nname = \"pkg\"\n");
    write(
        dir,
        "pkg/__init__.py",
        "from .a import foo\nfrom .sub1 import bar\n__all__ = [\"foo\", \"bar\"]\n",
    );
    write(dir, "pkg/a.py", "foo = 1\n");
    write(
        dir,
        "pkg/sub1/__init__.py",
        "from .b import bar\n__all__ = [\"bar\"]\n",
    );
    write(dir, "pkg/sub1/b.py", "bar = 2\n");
    write(
        dir,
        "pkg/sub2/__init__.py",
        "from .c import baz\n__all__ = [\"baz\"]\n",
    );
    write(dir, "pkg/sub2/c.py", "baz = 3\n");
}

/// Crate Rust con `build.rs`: `--init` deriva `src/main.rs` (bin) y
/// `build.rs:main` (el script ejecuta su `main` aunque no esté en `dirs`).
fn write_rs_crate(dir: &Path) {
    write(
        dir,
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    write(dir, "src/main.rs", "fn main() {\n    println!(\"hi\");\n}\n");
    write(
        dir,
        "build.rs",
        "fn main() {\n    println!(\"cargo:rerun-if-changed=build.rs\");\n}\n",
    );
}

const AVISO: &str = "hoy se detectan";

#[test]
fn config_vieja_avisa_y_json_queda_intacto() {
    let dir = fixture("vieja");
    write_next(&dir);
    // Solo `app/dashboard/` declarado: 1 de 3 archivos de convención.
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"vieja\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"app/dashboard/\"]\nproduct_dirs = [\"app/dashboard/\"]\n",
    );
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        err.contains("mcview.toml declara 1 raíces, hoy se detectan 3"),
        "el aviso por stderr: {err:?}"
    );
    assert!(
        err.contains("mcview --init --json"),
        "sugiere la vista previa existente: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
    assert!(
        !out.contains(AVISO),
        "el aviso no contamina stdout: {out}"
    );
}

#[test]
fn config_vieja_python_avisa() {
    let dir = fixture("py-vieja");
    write_py_pkg(&dir);
    // 1 raíz declarada contra 9 derivadas (3 `__init__` públicos).
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"pkg\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"pkg/a.py\"]\nproduct_dirs = [\"pkg/a.py\"]\n",
    );
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        err.contains("mcview.toml declara 1 raíces, hoy se detectan 9"),
        "el aviso por stderr: {err:?}"
    );
    assert!(
        err.contains("mcview --init --json"),
        "sugiere la vista previa existente: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
    assert!(
        !out.contains(AVISO),
        "el aviso no contamina stdout: {out}"
    );
}

#[test]
fn config_vieja_rust_avisa() {
    let dir = fixture("rs-vieja");
    write_rs_crate(&dir);
    // `src/main.rs` declarado, `build.rs` fuera: 1 de 2.
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/main.rs\"]\nproduct_dirs = [\"src/main.rs\"]\n",
    );
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        err.contains("mcview.toml declara 1 raíces, hoy se detectan 2"),
        "el aviso por stderr: {err:?}"
    );
    assert!(
        err.contains("mcview --init --json"),
        "sugiere la vista previa existente: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
    assert!(
        !out.contains(AVISO),
        "el aviso no contamina stdout: {out}"
    );
}

#[test]
fn config_al_dia_no_avisa() {
    let dir = fixture("aldia");
    write_next(&dir);
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        !err.contains(AVISO),
        "con la config de hoy no hay aviso: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
}

#[test]
fn config_al_dia_rust_no_avisa() {
    let dir = fixture("rs-aldia");
    write_rs_crate(&dir);
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        !err.contains(AVISO),
        "con la config de hoy no hay aviso: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
}

#[test]
fn config_al_dia_python_no_avisa() {
    let dir = fixture("py-aldia");
    write_py_pkg(&dir);
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert_eq!(code, 0, "sale 0: {out} {err}");
    assert!(
        !err.contains(AVISO),
        "con la config de hoy no hay aviso: {err:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo JSON");
    assert!(v.is_array(), "stdout es el array de siempre: {out}");
}

/// AUD-12: `[exclude]` (carpetas y patrones) aparta también del aviso.
#[test]
fn lo_excluido_no_cuenta_para_el_aviso() {
    let dir = fixture("excluida");
    write_rs_crate(&dir);
    write(&dir, "fixtures/uno/tests/t.rs", "fn t() {}\n");
    write(&dir, "muestras/examples/e.rs", "fn main() {}\n");
    let base = "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
                [roots]\ndirs = [\"src/main.rs\", \"build.rs\"]\n";
    write(&dir, "mcview.toml", base);
    let (_, _, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert!(
        err.contains("mcview.toml declara 2 raíces, hoy se detectan 4"),
        "sin `[exclude]` cuentan: {err:?}"
    );
    write(
        &dir,
        "mcview.toml",
        &format!("{base}\n[exclude]\ndirs = [\"fixtures/\"]\npatterns = [\"^muestras/\"]\n"),
    );
    let (_, _, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert!(!err.contains(AVISO), "excluidas no cuentan: {err:?}");
}

/// AUD-12: con `root = "src"` el manifiesto vive junto al toml, no bajo la
/// raíz. Recién generada calla; sin raíces, avisa igual que el layout plano.
#[test]
fn layout_src_se_detecta_desde_la_carpeta_del_toml() {
    let dir = fixture("src-layout");
    write_py_pkg(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::rename(dir.join("pkg"), dir.join("src/pkg")).unwrap();
    write(&dir, "tests/test_a.py", "def test_a():\n    pass\n");
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let text = fs::read_to_string(dir.join("mcview.toml")).unwrap();
    assert!(text.contains("root = \"src\""), "{text}");
    let (_, _, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert!(!err.contains(AVISO), "recién generada no avisa: {err:?}");

    write(&dir, "mcview.toml", "[project]\nname = \"pkg\"\nroot = \"src\"\n");
    let (_, _, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert!(
        err.contains("mcview.toml declara 0 raíces, hoy se detectan 9"),
        "la API pública bajo src/ cuenta: {err:?}"
    );
}

/// AUD-23: `dirs = ["./"]` no casa con ninguna ruta. `--status` lo dice (y
/// `mcview_status`, ver `mcp.rs`), la lista es la de una config sin `dirs` y las
/// raíces que faltan dejan de callarse.
#[test]
fn dirs_punto_barra_avisa_que_no_declara_nada() {
    let dir = fixture("punto-barra");
    write(&dir, "a.py", "def suelta():\n    return 1\n");
    let base = "[project]\nname = \"x\"\nroot = \".\"\n\n[roots]\n";
    let status = ["--status", "DEAD_CANDIDATE", "--json"];

    write(&dir, "mcview.toml", base);
    let (_, sin_dirs, err) = run(&dir, &status);
    assert!(sin_dirs.contains("suelta"), "{sin_dirs}");
    assert!(!err.contains("no casa con ningún archivo"), "{err:?}");

    let linea = "dirs = [\"./\"]\nproduct_dirs = [\"./\"]\n";
    write(&dir, "mcview.toml", &format!("{base}{linea}"));
    let (code, out, err) = run(&dir, &status);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, sin_dirs, "lo muerto no cambia y stdout queda intacto");
    let aviso = "\"./\" en [roots] dirs no casa con ningún archivo y no declara ninguna raíz";
    assert!(err.contains(aviso), "{err:?}");
    assert!(!err.contains(AVISO), "nada que detectar aquí: {err:?}");

    write(&dir, "tests/test_a.py", "def test_a():\n    pass\n");
    let (_, _, err) = run(&dir, &status);
    assert!(err.contains(aviso), "{err:?}");
    assert!(
        err.contains("mcview.toml declara 0 raíces, hoy se detectan 1"),
        "la línea ya no tapa lo que falta: {err:?}"
    );
}

/// AUD-23: páginas de Next en paquetes que el `package.json` raíz no nombra.
/// `--init` no declara su carpeta: lo dice en el toml, sin `./`, y `--status`
/// las cuenta como raíces que faltan.
#[test]
fn paginas_sin_carpeta_declarada_lo_dicen() {
    let dir = fixture("sin-carpeta");
    write(&dir, "package.json", "{\"name\": \"m\"}");
    for web in ["w1", "w2"] {
        write_next(&dir.join(web));
    }
    let (code, _, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "{err}");
    let text = fs::read_to_string(dir.join("mcview.toml")).unwrap();
    assert!(text.contains("none of their directories is"), "{text}");
    assert!(!text.contains("\ndirs = "), "{text}");
    let (_, _, err) = run(&dir, &["--status", "DEAD_CANDIDATE", "--json"]);
    assert!(err.contains("mcview.toml declara 0 raíces, hoy se detectan 6"), "{err:?}");
}

// ── Candado T-RUST-19CM (movido de `tests/helpers_en_common.rs`) ──────────
// Los helpers de test compartidos viven UNA sola vez, en `tests/common/mod.rs`
// de su crate. La lista de pendientes solo se achica.

/// Helpers que solo pueden definirse en `tests/common/mod.rs` (T-RUST-19CM, Do 1).
const HELPERS: &[&str] = &[
    "bin",
    "repo_root",
    "Dir",
    "config",
    "sym",
    "fixture",
    "run",
    "exact_floats",
    "hechos",
    "sites_named",
    "dead",
];

/// Archivos que todavía definen un helper de la lista fuera de `common/`.
/// Solo puede achicarse: si un archivo ya no viola la regla, se borra de aquí.
const PENDIENTES: &[&str] = &[
    "crates/cli/tests/aviso_convencion.rs",
    "crates/cli/tests/cache_three_runs_homonyms_19f.rs",
    "crates/cli/tests/cache_three_runs_ts.rs",
    "crates/cli/tests/diff_new_edges.rs",
    "crates/cli/tests/generated.rs",
    "crates/cli/tests/hook_grok.rs",
    "crates/cli/tests/hook_shell.rs",
    "crates/cli/tests/init.rs",
    "crates/cli/tests/latency.rs",
    "crates/cli/tests/mcp.rs",
    "crates/cli/tests/parity.rs",
    "crates/cli/tests/plugin_19ar_retorno.rs",
    "crates/cli/tests/primitives.rs",
    "crates/cli/tests/signals.rs",
    "crates/extract/tests/cache_compact.rs",
    "crates/extract/tests/cache_parity.rs",
    "crates/extract/tests/extract_bin.rs",
    "crates/extract/tests/python_facts.rs",
    "crates/extract/tests/rust_19w.rs",
    "crates/extract/tests/rust_facts.rs",
    "crates/extract/tests/ts_parity.rs",
    "crates/graph/tests/build_script.rs",
    "crates/graph/tests/external_trait.rs",
    "crates/graph/tests/go_19am.rs",
    "crates/graph/tests/impl_externo_19m.rs",
    "crates/graph/tests/macro_uso_19ae.rs",
    "crates/graph/tests/metodos_nativos_19av.rs",
    "crates/graph/tests/parity.rs",
    "crates/graph/tests/plugin_19ar.rs",
    "crates/graph/tests/py_pep562.rs",
    "crates/graph/tests/receiver_cross_file.rs",
    "crates/graph/tests/rust_19bf.rs",
    "crates/graph/tests/rust_19bo.rs",
    "crates/graph/tests/test_area_impl_19ae.rs",
    "crates/graph/tests/trait_dispatch.rs",
    "crates/graph/tests/ts_alcance_19c.rs",
    "crates/graph/tests/ts_barrel_19n.rs",
    "crates/graph/tests/ts_package_imports_19ap.rs",
    "crates/graph/tests/ts_tipo_valor_19ag.rs",
    "crates/graph/tests/ts_tsconfig_paths.rs",
    "crates/graph/tests/ts_wildcard_19ac.rs",
    "crates/index/tests/nested_git.rs",
    "crates/views/tests/diff_parity.rs",
    "crates/views/tests/generated_18k.rs",
    "crates/views/tests/heatmap_parity.rs",
    "crates/views/tests/orient_consumption_parity.rs",
    "crates/views/tests/rust_19bo.rs",
    "crates/views/tests/services_route_locks_parity.rs",
];

/// Los `tests/*.rs` de cada crate (los de `tests/common/` no entran).
fn test_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut crates: Vec<PathBuf> = fs::read_dir(root.join("crates"))
        .expect("crates/")
        .flatten()
        .map(|e| e.path())
        .collect();
    crates.sort();
    for crate_dir in crates {
        let Ok(entries) = fs::read_dir(crate_dir.join("tests")) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "rs"))
            .collect();
        files.sort();
        out.extend(files);
    }
    out
}

/// Helpers de la lista definidos en el nivel superior del archivo. Rustfmt deja
/// los ítems de nivel superior en la columna 0; lo anidado va sangrado.
fn definidos(src: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    for line in src.lines() {
        let line = line.strip_prefix("pub ").unwrap_or(line);
        let Some(rest) = line
            .strip_prefix("fn ")
            .or_else(|| line.strip_prefix("struct "))
        else {
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if let Some(h) = HELPERS.iter().find(|h| **h == name) {
            out.push(*h);
        }
    }
    out
}

fn violaciones(files: &[(String, Vec<&'static str>)], pendientes: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let actual: BTreeSet<(&str, &str)> = files
        .iter()
        .flat_map(|(f, hs)| hs.iter().map(move |h| (f.as_str(), *h)))
        .collect();
    for (f, h) in &actual {
        if !pendientes.contains(f) {
            out.push(format!(
                "{f}: define `{h}` fuera de tests/common/; usa `common::{h}` (mod common; use common::*;)"
            ));
        }
    }
    for f in pendientes {
        if !actual.iter().any(|(af, _)| af == f) {
            out.push(format!("{f}: ya no viola la regla; bórralo de PENDIENTES"));
        }
    }
    out
}

#[test]
fn helpers_de_test_solo_en_common() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files: Vec<(String, Vec<&'static str>)> = test_files(&root)
        .iter()
        .map(|p| {
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, definidos(&fs::read_to_string(p).unwrap()))
        })
        .collect();
    let errores = violaciones(&files, PENDIENTES);
    assert!(errores.is_empty(), "\n{}", errores.join("\n"));
}

#[test]
fn candado_detecta_violacion_nueva_y_entrada_vieja() {
    let nueva = vec![("crates/x/tests/nuevo.rs".to_owned(), vec!["bin"])];
    let errores = violaciones(&nueva, &[]);
    assert!(
        errores.iter().any(|e| e.contains("`bin`") && e.contains("common::bin")),
        "una copia nueva de bin debe fallar con qué usar: {errores:?}"
    );

    let sin_violar = vec![("crates/x/tests/viejo.rs".to_owned(), vec![])];
    let errores = violaciones(&sin_violar, &["crates/x/tests/viejo.rs"]);
    assert!(
        errores.iter().any(|e| e.contains("bórralo de PENDIENTES")),
        "una entrada que ya no viola debe fallar: {errores:?}"
    );

    let migrado = vec![("crates/x/tests/viejo.rs".to_owned(), vec!["bin"])];
    assert!(
        violaciones(&migrado, &["crates/x/tests/viejo.rs"]).is_empty(),
        "lista y árbol de acuerdo: verde"
    );
}
