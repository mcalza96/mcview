//! The strict gate in Rust (T-RUST-14A): `cargo test --workspace`, the
//! selfchecks (`check_dead_names`, `check_portability`,
//! `check_python_ratchet`, ported from their Python originals, plus
//! `check_golden_provenance` from T-RUST-19BZ) and the no-crate-generators
//! rule, each run from the tree root.
//!
//! Since T-RUST-19DY it also takes `-p PAQUETE` selectors (or `--workspace`):
//! the tests run for those packages and every own check still runs. With
//! selectors, if `GATE_BASE..GATE_HEAD` changes anything outside
//! `crates/<unidad>/src/` (or the short documentation list), it runs the
//! whole workspace instead: the selection only sees `crates/`, and tests of
//! one package read files of others they do not depend on.
//!
//! The observable contract is the Python gate's, byte for byte in
//! stdout: one `<code> <label>` line per run, the JUnit payload at
//! `<root>/.gate/junit.xml` always written (one testcase per run, a
//! `<failure>` when the run exits nonzero), exit 1 if any run is
//! nonzero and 0 only if all are. Labels keep their historic
//! `selfcheck/check_*.py` names so relay reads the same JUnit. The
//! gate entry point is this binary (`cargo run -p xtask`), as declared
//! in `.agent-relay/proyecto.toml` since T-RUST-14B. With a `corpus` first
//! argument it instead runs the external DEAD corpus measurement (T-RUST-18Q),
//! with a `regresion` first argument the real-repo regression with fixed
//! truth (T-RUST-19G), and with `latencia` the timing table of the README
//! (T-RUST-19CU); the last two are separate commands, never the gate.

mod dead_names;
mod golden_provenance;
mod latencia;
mod oraculo_rust;
mod portability;
mod python_ratchet;
mod regresion;
mod util;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use xtask::corpus;

/// The checks, in the sorted order the Python glob produced (the new
/// `check_golden_provenance` keeps its place in that order).
const CHECK_LABELS: [&str; 4] = [
    "selfcheck/check_dead_names.py",
    "selfcheck/check_golden_provenance",
    "selfcheck/check_portability.py",
    "selfcheck/check_python_ratchet.py",
];

/// The packages one gate run tests, or the whole workspace (T-RUST-19DY).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Alcance {
    Workspace,
    Paquetes(Vec<String>),
}

/// What the gate command line asked for: root, `-p` selectors, `--workspace`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Pedido {
    root: Option<PathBuf>,
    paquetes: Vec<String>,
    workspace: bool,
}

impl Alcance {
    /// The arguments `cargo test` receives for this scope.
    fn args(&self) -> Vec<String> {
        match self {
            Alcance::Workspace => vec!["--workspace".to_owned()],
            Alcance::Paquetes(ps) => ps
                .iter()
                .flat_map(|p| ["-p".to_owned(), p.clone()])
                .collect(),
        }
    }
}

/// Parses the gate arguments: `[raíz] [-p PAQUETE]... [--workspace]`.
fn parse_args(crudos: &[String]) -> Result<Pedido, String> {
    let mut pedido = Pedido::default();
    let mut resto = crudos;
    if let Some(first) = crudos.first().filter(|a| !a.starts_with('-')) {
        pedido.root = Some(PathBuf::from(first));
        resto = &crudos[1..];
    }
    let mut i = 0;
    while i < resto.len() {
        match resto[i].as_str() {
            "-p" | "--package" => {
                let valor = resto
                    .get(i + 1)
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| format!("{} sin paquete", resto[i]))?;
                if !pedido.paquetes.contains(valor) {
                    pedido.paquetes.push(valor.clone());
                }
                i += 2;
            }
            "--workspace" => {
                pedido.workspace = true;
                i += 1;
            }
            otro => return Err(format!("argumento desconocido: {otro}")),
        }
    }
    Ok(pedido)
}

/// Files whose change cannot alter a gate result: documentation only.
/// `README.md` and `CHANGELOG.md` are not here because tests read them
/// (`crates/cli/tests/skill_nombres.rs`, `version_changelog.rs`), and a
/// `docs/*.py` counts for `check_python_ratchet`.
fn es_documentacion(p: &str) -> bool {
    if matches!(p, "LICENSE" | "AGENTS.md" | "CLAUDE.md") {
        return true;
    }
    let Some(resto) = p.strip_prefix("docs/") else {
        return false;
    };
    matches!(
        resto.rsplit_once('.').map(|(_, ext)| ext),
        Some("md" | "png")
    )
}

/// Whether `p` is inside a unit's `src/`: the only place the dependency
/// selection fully covers. A unit's tests and fixtures are read by other
/// packages' tests that do not declare the dependency (T-RUST-19DY point 4),
/// and a manifest, a build script or any other file can change the build.
fn cubierta(p: &str) -> bool {
    let mut partes = p.split('/');
    partes.next() == Some("crates")
        && partes.next().is_some_and(|u| !u.is_empty())
        && partes.next() == Some("src")
        && partes.next().is_some()
}

/// Paths changed between `base` and `head`, NUL-separated so git never
/// quotes a name, and without rename detection so both sides count.
fn cambios(root: &Path, base: &str, head: &str) -> Result<Vec<String>, String> {
    let out = Command::new("git")
        .args(["diff", "--name-only", "--no-renames", "-z", base, head])
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("git diff falló: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("git diff {base}..{head} falló: {}", err.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The test scope of the run. Without selectors, today's: the workspace.
/// With selectors, them only when `GATE_BASE..GATE_HEAD` changes nothing
/// outside `crates/<unidad>/src/` (and the documentation list); anything
/// else that could change a result runs the workspace (fail-closed). The
/// second value says why the workspace was chosen, for the gate log.
fn alcance(
    root: &Path,
    paquetes: &[String],
    workspace: bool,
    base: Option<&str>,
    head: Option<&str>,
) -> (Alcance, Option<String>) {
    if paquetes.is_empty() {
        return (Alcance::Workspace, None);
    }
    if workspace {
        return (Alcance::Workspace, Some("--workspace pedido".to_owned()));
    }
    let (Some(base), Some(head)) = (base, head) else {
        return (
            Alcance::Workspace,
            Some("falta GATE_BASE o GATE_HEAD: corre la completa".to_owned()),
        );
    };
    match cambios(root, base, head) {
        Err(e) => (Alcance::Workspace, Some(format!("{e}: corre la completa"))),
        Ok(cambios) => {
            let fuera: Vec<&String> = cambios
                .iter()
                .filter(|p| !cubierta(p) && !es_documentacion(p))
                .collect();
            if fuera.is_empty() {
                (Alcance::Paquetes(paquetes.to_vec()), None)
            } else {
                let muestra: Vec<&str> = fuera.iter().take(3).map(|p| p.as_str()).collect();
                (
                    Alcance::Workspace,
                    Some(format!(
                        "cambió fuera de crates/<unidad>/src: {}: corre la completa",
                        muestra.join(", ")
                    )),
                )
            }
        }
    }
}

/// Package names of the workspace at `root`, from the members' manifests
/// (plus the root's own `[package]`, when it has one).
fn paquetes_del_workspace(root: &Path) -> Result<Vec<String>, String> {
    let manifiesto = root.join("Cargo.toml");
    let texto = std::fs::read_to_string(&manifiesto)
        .map_err(|e| format!("no se pudo leer {}: {e}", manifiesto.display()))?;
    let m: toml::Value = toml::from_str(&texto)
        .map_err(|e| format!("{} no parsea: {e}", manifiesto.display()))?;
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(members) = m
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(toml::Value::as_array)
    {
        for member in members {
            if let Some(rel) = member.as_str() {
                dirs.push(root.join(rel));
            }
        }
    }
    if m.get("package").is_some() {
        dirs.push(root.to_path_buf());
    }
    if dirs.is_empty() {
        return Err(format!(
            "{} no declara [workspace] members ni [package]",
            manifiesto.display()
        ));
    }
    let mut out = Vec::new();
    for dir in dirs {
        let ruta = dir.join("Cargo.toml");
        let texto = std::fs::read_to_string(&ruta)
            .map_err(|e| format!("no se pudo leer {}: {e}", ruta.display()))?;
        let m: toml::Value = toml::from_str(&texto)
            .map_err(|e| format!("{} no parsea: {e}", ruta.display()))?;
        if let Some(nombre) = m
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
        {
            out.push(nombre.to_owned());
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// A selector that names no workspace package is an error: never a green
/// run of zero tests.
fn validar_paquetes(root: &Path, paquetes: &[String]) -> Result<(), String> {
    let conocidos = paquetes_del_workspace(root)?;
    let faltan: Vec<&str> = paquetes
        .iter()
        .filter(|p| !conocidos.iter().any(|c| c == *p))
        .map(String::as_str)
        .collect();
    if faltan.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "paquete(s) que no existen en el workspace: {}",
            faltan.join(", ")
        ))
    }
}

/// One gate run: the tests of `alcance` (through `cargo`), then every own
/// check and `no-crate-generators`, which run the same with selectors.
fn correr(
    root: &Path,
    alcance: &Alcance,
    mut cargo: impl FnMut(&[String]) -> i32,
) -> Vec<(String, i32)> {
    let mut results = vec![("cargo-test".to_owned(), cargo(&alcance.args()))];
    for label in CHECK_LABELS {
        results.push((label.to_owned(), run_check(label, root)));
    }
    results.push(("no-crate-generators".to_owned(), no_crate_generators(root)));
    results
}

/// The gate's exit code: 0 only if every result is green.
fn veredicto(results: &[(String, i32)]) -> i32 {
    if results.iter().any(|(_, code)| *code != 0) {
        1
    } else {
        0
    }
}

/// `cargo test` with `args` (`--workspace` or the `-p` selectors), with its
/// output kept (it used to be discarded):
/// when it fails, the lines that name the failing tests go to stderr, so a
/// CI log says WHICH test failed (owner OK, 2026-12-17). The exit code, and
/// so the verdict, is the same as before; a green run prints nothing more.
fn run_tests(root: &Path, args: &[String]) -> i32 {
    let out = match Command::new("cargo")
        .arg("test")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => o,
        Err(_) => return 127,
    };
    let code = util::exit_code(out.status);
    if code != 0 {
        for line in failure_lines(&String::from_utf8_lossy(&out.stdout))
            .into_iter()
            .chain(failure_lines(&String::from_utf8_lossy(&out.stderr)))
        {
            eprintln!("{line}");
        }
    }
    code
}

/// The lines of a `cargo test` output that say what failed: each `test …
/// FAILED`, each `---- name stdout ----` block (up to 20 lines of it), the
/// panics, the failing `test result` and the compile errors. At most 400.
fn failure_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_block = 0usize;
    for line in text.lines() {
        if line.starts_with("---- ") {
            in_block = 20;
            out.push(line.to_owned());
            continue;
        }
        let wanted = (line.starts_with("test ") && line.ends_with("FAILED"))
            || line.contains("panicked at")
            || line.starts_with("test result: FAILED")
            || line.starts_with("error")
            || line.starts_with("     Running ");
        // A failure block ends at the run's summary or at the next binary.
        if line.starts_with("test result") || line.starts_with("     Running ") {
            in_block = 0;
        }
        if in_block > 0 {
            in_block -= 1;
            out.push(line.to_owned());
        } else if wanted {
            out.push(line.to_owned());
        }
        if out.len() >= 400 {
            break;
        }
    }
    // A `Running` line alone says nothing: keep only those followed by a failure.
    let mut kept = Vec::new();
    for (i, l) in out.iter().enumerate() {
        let next_is_running = out.get(i + 1).is_none_or(|n| n.starts_with("     Running "));
        if l.starts_with("     Running ") && next_is_running {
            continue;
        }
        kept.push(l.clone());
    }
    kept
}

fn run_check(label: &str, root: &Path) -> i32 {
    // The Python gate ran each check as a subprocess with DEVNULL
    // stdout; the ported checks return their lines. Stdout keeps its
    // contract (one `<code> <label>` line per check) and the lines go to
    // stderr only when the check fails, so a CI log says WHY.
    let (code, lines) = match label {
        "selfcheck/check_dead_names.py" => dead_names::check(root),
        "selfcheck/check_golden_provenance" => golden_provenance::check(root),
        "selfcheck/check_portability.py" => portability::check(root),
        "selfcheck/check_python_ratchet.py" => python_ratchet::check(root),
        _ => (2, Vec::new()),
    };
    for line in failed_check_lines(code, &lines) {
        eprintln!("{line}");
    }
    code
}

/// The check's lines to report: all of them when it failed, none when it
/// passed (a green check stays as quiet as it was).
fn failed_check_lines<'a>(code: i32, lines: &'a [String]) -> &'a [String] {
    if code == 0 {
        &[]
    } else {
        lines
    }
}

fn no_crate_generators(root: &Path) -> i32 {
    let mut hallados: Vec<String> = Vec::new();
    let crates = root.join("crates");
    if let Ok(entries) = std::fs::read_dir(&crates) {
        for entry in entries.flatten() {
            let tests = entry.path().join("tests");
            if let Ok(gen_files) = std::fs::read_dir(&tests) {
                for gf in gen_files.flatten() {
                    let fname = gf.file_name().to_string_lossy().into_owned();
                    if fname.starts_with("gen_") && fname.ends_with(".py") {
                        let crate_name = entry.file_name().to_string_lossy().into_owned();
                        hallados.push(format!("crates/{crate_name}/tests/{fname}"));
                    }
                }
            }
        }
    }
    hallados.sort();
    for p in &hallados {
        println!("generador en crates: {p}");
    }
    if hallados.is_empty() {
        0
    } else {
        1
    }
}

fn xml_escape_attr(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#09;"),
            _ => out.push(c),
        }
    }
    out
}

fn xml_escape_text(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => out.push_str("&#13;"),
            _ => out.push(c),
        }
    }
    out
}

/// The JUnit payload with ElementTree's exact write shape (single-quoted
/// declaration, ` />` empty elements, no trailing newline).
fn junit_xml(results: &[(String, i32)]) -> String {
    let failures = results.iter().filter(|(_, c)| *c != 0).count();
    let mut xml = format!(
        "<?xml version='1.0' encoding='UTF-8'?>\n\
         <testsuites tests=\"{}\" failures=\"{failures}\" errors=\"0\" skipped=\"0\">\
         <testsuite name=\"selfcheck\" tests=\"{}\" failures=\"{failures}\" errors=\"0\" skipped=\"0\">",
        results.len(),
        results.len()
    );
    for (label, code) in results {
        let name = xml_escape_attr(label);
        if *code == 0 {
            xml.push_str(&format!(
                "<testcase classname=\"selfcheck\" name=\"{name}\" />"
            ));
        } else {
            xml.push_str(&format!(
                "<testcase classname=\"selfcheck\" name=\"{name}\">\
                 <failure message=\"exit {code}\">{} exit {code}</failure></testcase>",
                xml_escape_text(label)
            ));
        }
    }
    xml.push_str("</testsuite></testsuites>");
    xml
}

/// Writes `<root>/.gate/junit.xml`; failing to write it changes nothing,
/// as before.
fn escribir_junit(root: &Path, results: &[(String, i32)]) {
    let gate_dir = root.join(".gate");
    if std::fs::create_dir_all(&gate_dir).is_ok() {
        let _ = std::fs::write(gate_dir.join("junit.xml"), junit_xml(results));
    }
}

fn main() {
    // Subcomando de medición (T-RUST-18Q): `corpus <manifiesto>` corre la
    // medición del corpus externo; sin subcomando corre el gate estricto.
    let crudos: Vec<String> = std::env::args().skip(1).collect();
    if crudos.first().map(|s| s.as_str()) == Some("corpus") {
        std::process::exit(corpus::run(&crudos[1..]));
    }
    if crudos.first().map(|s| s.as_str()) == Some("regresion") {
        std::process::exit(regresion::run(&crudos[1..]));
    }
    if crudos.first().map(|s| s.as_str()) == Some("latencia") {
        std::process::exit(latencia::run(&crudos[1..]));
    }
    if crudos.first().map(|s| s.as_str()) == Some("oraculo-rust") {
        std::process::exit(oraculo_rust::run(&crudos[1..]));
    }
    let pedido = match parse_args(&crudos) {
        Ok(pedido) => pedido,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let root = pedido.root.clone().unwrap_or_else(|| {
        // xtask lives at <root>/xtask; the manifest dir is the Python
        // __file__-derived root's equivalent when run through cargo.
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        manifest
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    });
    let mut results: Vec<(String, i32)> = Vec::new();
    if !pedido.paquetes.is_empty() {
        if let Err(e) = validar_paquetes(&root, &pedido.paquetes) {
            eprintln!("{e}");
            println!("2 selectores");
            results.push(("selectores".to_owned(), 2));
        }
    }
    if results.is_empty() {
        let base = std::env::var("GATE_BASE").ok();
        let head = std::env::var("GATE_HEAD").ok();
        let (alcance, motivo) = alcance(
            &root,
            &pedido.paquetes,
            pedido.workspace,
            base.as_deref(),
            head.as_deref(),
        );
        if let Some(motivo) = &motivo {
            eprintln!("[xtask] {motivo}");
        }
        results = correr(&root, &alcance, |args| run_tests(&root, args));
        for (label, code) in &results {
            println!("{code} {label}");
        }
    }
    escribir_junit(&root, &results);
    std::process::exit(veredicto(&results));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap_or_else(|e| panic!("git {args:?}: {e}"));
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// A git repo for the path cases: the selection reads only path names.
    fn repo() -> TempDir {
        let dir = TempDir::new("xtask-alcance").expect("tempdir");
        git(dir.path(), &["init", "-q"]);
        git(dir.path(), &["config", "user.email", "t@example.com"]);
        git(dir.path(), &["config", "user.name", "t"]);
        dir
    }

    fn commit(dir: &Path, archivos: &[(&str, &str)]) -> String {
        for (rel, texto) in archivos {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().expect("padre")).expect("dirs");
            std::fs::write(&p, texto).expect("escribe");
        }
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "c"]);
        git(dir, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    fn pedido(paquetes: &[&str]) -> Vec<String> {
        paquetes.iter().map(|p| (*p).to_owned()).collect()
    }

    fn sel(paquetes: &[&str]) -> Alcance {
        Alcance::Paquetes(pedido(paquetes))
    }

    #[test]
    fn failed_check_lines_reports_only_failures() {
        let lines = vec!["  ✗ falta origin/main".to_owned()];
        assert!(failed_check_lines(0, &lines).is_empty(), "un check verde calla");
        assert_eq!(failed_check_lines(2, &lines), lines.as_slice());
    }

    #[test]
    fn failure_lines_name_the_failing_test_and_drop_the_green_ones() {
        let out = [
            "     Running tests/a.rs (target/a)",
            "running 2 tests",
            "test ok_one ... ok",
            "test bad_one ... FAILED",
            "",
            "failures:",
            "",
            "---- bad_one stdout ----",
            "thread 'bad_one' panicked at tests/a.rs:9:5:",
            "assertion failed",
            "",
            "test result: FAILED. 1 passed; 1 failed",
            "     Running tests/b.rs (target/b)",
            "test fine ... ok",
            "test result: ok. 1 passed",
        ]
        .join("\n");
        let got = failure_lines(&out);
        assert!(got.iter().any(|l| l == "test bad_one ... FAILED"), "{got:?}");
        assert!(got.iter().any(|l| l.starts_with("---- bad_one")), "{got:?}");
        assert!(got.iter().any(|l| l.contains("panicked at tests/a.rs:9:5")), "{got:?}");
        assert!(got.iter().any(|l| l.contains("tests/a.rs (target/a)")), "{got:?}");
        assert!(!got.iter().any(|l| l.contains("tests/b.rs")), "{got:?}");
        assert!(!got.iter().any(|l| l.contains("ok_one")), "{got:?}");
    }

    #[test]
    fn solo_crates_views_conserva_los_selectores() {
        let repo = repo();
        let base = commit(repo.path(), &[("crates/views/src/lib.rs", "a\n")]);
        let head = commit(repo.path(), &[("crates/views/src/lib.rs", "b\n")]);
        let (a, motivo) = alcance(
            repo.path(),
            &pedido(&["mcview-views"]),
            false,
            Some(&base),
            Some(&head),
        );
        assert_eq!(a, sel(&["mcview-views"]), "{motivo:?}");
    }

    #[test]
    fn xtask_junto_a_crates_views_corre_todo() {
        let repo = repo();
        let base = commit(repo.path(), &[("crates/views/src/lib.rs", "a\n")]);
        let head = commit(
            repo.path(),
            &[("crates/views/src/lib.rs", "b\n"), ("xtask/src/main.rs", "x\n")],
        );
        let (a, motivo) = alcance(
            repo.path(),
            &pedido(&["mcview-views"]),
            false,
            Some(&base),
            Some(&head),
        );
        assert_eq!(a, Alcance::Workspace);
        assert!(motivo.as_deref().is_some_and(|m| m.contains("xtask")), "{motivo:?}");
    }

    #[test]
    fn cargo_toml_raiz_corre_todo() {
        let repo = repo();
        let base = commit(repo.path(), &[("Cargo.toml", "a\n")]);
        let head = commit(repo.path(), &[("Cargo.toml", "b\n")]);
        assert_eq!(
            alcance(repo.path(), &pedido(&["mcview-views"]), false, Some(&base), Some(&head)).0,
            Alcance::Workspace
        );
    }

    #[test]
    fn ruta_desconocida_corre_todo() {
        let repo = repo();
        let base = commit(repo.path(), &[("scripts/humo.sh", "a\n")]);
        let head = commit(repo.path(), &[("scripts/humo.sh", "b\n")]);
        assert_eq!(
            alcance(repo.path(), &pedido(&["mcview-views"]), false, Some(&base), Some(&head)).0,
            Alcance::Workspace
        );
    }

    #[test]
    fn sin_gate_base_corre_todo() {
        let repo = repo();
        let head = commit(repo.path(), &[("crates/views/src/lib.rs", "a\n")]);
        assert_eq!(
            alcance(repo.path(), &pedido(&["mcview-views"]), false, None, Some(&head)).0,
            Alcance::Workspace
        );
        assert_eq!(
            alcance(repo.path(), &pedido(&["mcview-views"]), false, Some(&head), None).0,
            Alcance::Workspace
        );
    }

    #[test]
    fn git_que_falla_corre_todo() {
        let repo = repo();
        let head = commit(repo.path(), &[("crates/views/src/lib.rs", "a\n")]);
        assert_eq!(
            alcance(repo.path(), &pedido(&["mcview-views"]), false, Some("no-existe"), Some(&head)).0,
            Alcance::Workspace
        );
    }

    #[test]
    fn sin_selectores_hace_lo_de_hoy() {
        let dir = TempDir::new("xtask-sin-selectores").expect("tempdir");
        assert_eq!(
            alcance(dir.path(), &[], false, None, None),
            (Alcance::Workspace, None),
            "sin selectores no se consulta git"
        );
        assert_eq!(
            alcance(dir.path(), &pedido(&["a"]), true, None, None).0,
            Alcance::Workspace,
            "--workspace manda"
        );
    }

    #[test]
    fn un_test_de_otro_crate_corre_todo() {
        // Punto 4: extract recorre los fixtures de todos los crates sin
        // depender de ellos; un cambio bajo tests/ no puede quedar fuera.
        let repo = repo();
        let base = commit(repo.path(), &[("crates/views/tests/parity.rs", "a\n")]);
        let head = commit(repo.path(), &[("crates/views/tests/parity.rs", "b\n")]);
        assert_eq!(
            alcance(repo.path(), &pedido(&["mcview-views"]), false, Some(&base), Some(&head)).0,
            Alcance::Workspace
        );
    }

    #[test]
    fn documentacion_no_cambia_el_alcance() {
        let repo = repo();
        let base = commit(repo.path(), &[("docs/THEORY.md", "a\n")]);
        let head = commit(repo.path(), &[("docs/THEORY.md", "b\n")]);
        assert_eq!(
            alcance(repo.path(), &pedido(&["mcview-views"]), false, Some(&base), Some(&head)).0,
            sel(&["mcview-views"])
        );
    }

    #[test]
    fn parsea_raiz_selectores_y_workspace() {
        let args: Vec<String> = ["." , "-p", "a", "--package", "b"]
            .iter()
            .map(|a| (*a).to_owned())
            .collect();
        let p = parse_args(&args).expect("parsea");
        assert_eq!(p.root, Some(PathBuf::from(".")));
        assert_eq!(p.paquetes, ["a", "b"]);
        assert!(!p.workspace);
        assert!(parse_args(&["--workspace".to_owned()]).expect("parsea").workspace);
        assert!(parse_args(&[".".to_owned(), "-p".to_owned()]).is_err());
    }

    #[test]
    fn un_paquete_que_no_existe_da_error() {
        let ws = TempDir::new("xtask-ws").expect("tempdir");
        std::fs::create_dir_all(ws.path().join("crates/alfa")).expect("dirs");
        std::fs::write(
            ws.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/alfa\"]\n",
        )
        .expect("escribe");
        std::fs::write(
            ws.path().join("crates/alfa/Cargo.toml"),
            "[package]\nname = \"alfa\"\nversion = \"0.1.0\"\n",
        )
        .expect("escribe");
        assert!(validar_paquetes(ws.path(), &pedido(&["alfa"])).is_ok());
        let err = validar_paquetes(ws.path(), &pedido(&["no-existe"])).expect_err("debe fallar");
        assert!(err.contains("no-existe"), "{err}");
    }

    #[test]
    fn un_proyecto_sin_workspace_valida_su_paquete() {
        let dir = TempDir::new("xtask-paquete-solo").expect("tempdir");
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[package]\nname = \"solo\"\nversion = \"0.1.0\"\n",
        )
        .expect("escribe");
        assert!(validar_paquetes(dir.path(), &pedido(&["solo"])).is_ok());
        assert!(validar_paquetes(dir.path(), &pedido(&["otro"])).is_err());
    }

    #[test]
    fn un_control_en_rojo_apaga_la_seleccion() {
        let rojo = [
            ("cargo-test".to_owned(), 0),
            ("selfcheck/check_dead_names.py".to_owned(), 1),
        ];
        assert_eq!(veredicto(&rojo), 1, "un control rojo es rojo");
        assert_eq!(veredicto(&[("cargo-test".to_owned(), 0)]), 0);
    }
}
