//! The strict gate in Rust (T-RUST-14A): `cargo test --workspace`, the
//! selfchecks (`check_portability` and `check_python_ratchet`, ported from
//! their Python originals, plus `check_golden_provenance` from T-RUST-19BZ
//! and `check_invisibles` from T-SEG-03), each run from the tree root.
//!
//! Since T-RUST-19DY it also takes `-p PAQUETE` selectors (or `--workspace`):
//! the tests run for those packages and every own check still runs. With
//! selectors, if `GATE_BASE..GATE_HEAD` changes anything outside
//! `crates/<unidad>/src/` (or the short documentation list), it runs the
//! whole workspace instead: the selection only sees `crates/`, and tests of
//! one package read files of others they do not depend on.
//!
//! T-RUST-19EJ adds `--entrega` (the delivery gate declared as
//! `gate_entrega` in `.agent-relay/proyecto.toml`): the motor expands
//! `{seleccion}` (`[seleccion]` there) into the touched packages and their
//! dependents, and entrega honors the selectors as given even when the
//! diff leaves `crates/<unidad>/src/`; the run then says in one line that
//! the selection is partial, and the full workspace still decides at
//! merge. When the motor expands to `--workspace` (selection reaches
//! every unit, the diff touches no unit, or anything is unclear),
//! entrega recomputes that closure itself from `GATE_BASE..GATE_HEAD`
//! instead of running everything (a documentation-only diff runs
//! `xtask` plus the own checks). Merge mode (no `--entrega`) is
//! unchanged. Every run also reports per-part timings
//! on stderr at the end (compile as cargo itself measures it, each selected
//! package, each own check); stdout's `<code> <label>` lines and the JUnit
//! keep their shape.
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
//! truth (T-RUST-19G), with `latencia` the timing table of the README
//! (T-RUST-19CU), and with `oraculo-rust` the comparison of resolved calls
//! against `rustc`'s MIR; all four are separate commands, never the gate.

mod golden_provenance;
mod invisibles;
mod latencia;
mod oraculo_rust;
mod portability;
mod python_ratchet;
mod regresion;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;
use xtask::{corpus, util};

/// The checks, in the sorted order the Python glob produced (the new
/// `check_golden_provenance` keeps its place in that order).
const CHECK_LABELS: [&str; 4] = [
    "selfcheck/check_golden_provenance",
    "selfcheck/check_invisibles",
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
    entrega: bool,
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
            "--entrega" => {
                pedido.entrega = true;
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

/// Whether `p` shapes every crate's build: the root manifests, the toolchain
/// config, or a `.cargo/` file (git paths always carry `/`).
fn moldea_workspace(p: &str) -> bool {
    matches!(p, "Cargo.toml" | "Cargo.lock")
        || p.starts_with(".cargo/")
        || p.starts_with("rust-toolchain")
}

/// Workspace units at `root`: (member dir as written in the root manifest,
/// package name); the root package, when present, is the empty dir. A
/// manifest that does not read or parse is an error.
fn unidades_del_workspace(root: &Path) -> Result<Vec<(String, String)>, String> {
    let manifiesto = root.join("Cargo.toml");
    let texto = std::fs::read_to_string(&manifiesto)
        .map_err(|e| format!("no se pudo leer {}: {e}", manifiesto.display()))?;
    let m: toml::Value = toml::from_str(&texto)
        .map_err(|e| format!("{} no parsea: {e}", manifiesto.display()))?;
    let mut dirs: Vec<String> = Vec::new();
    if let Some(members) = m
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(toml::Value::as_array)
    {
        for member in members {
            if let Some(rel) = member.as_str() {
                let rel = rel.trim_end_matches('/');
                if !rel.is_empty() {
                    dirs.push(rel.to_owned());
                }
            }
        }
    }
    if m.get("package").is_some() {
        dirs.push(String::new());
    }
    if dirs.is_empty() {
        return Err(format!(
            "{} no declara [workspace] members ni [package]",
            manifiesto.display()
        ));
    }
    let mut out = Vec::new();
    for rel in dirs {
        let ruta = if rel.is_empty() {
            root.join("Cargo.toml")
        } else {
            root.join(&rel).join("Cargo.toml")
        };
        let texto = std::fs::read_to_string(&ruta)
            .map_err(|e| format!("no se pudo leer {}: {e}", ruta.display()))?;
        let m: toml::Value = toml::from_str(&texto)
            .map_err(|e| format!("{} no parsea: {e}", ruta.display()))?;
        if let Some(nombre) = m
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
        {
            out.push((rel, nombre.to_owned()));
        }
    }
    Ok(out)
}

/// Package names every dependency table of a unit manifest names (a renamed
/// entry counts by its `package`): normal, dev, build and target-specific.
fn dependencias_de(texto: &str) -> Result<BTreeSet<String>, String> {
    let m: toml::Value = toml::from_str(texto).map_err(|e| e.to_string())?;
    const TABLAS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];
    let mut tablas: Vec<&toml::Value> = TABLAS.iter().filter_map(|t| m.get(*t)).collect();
    if let Some(targets) = m.get("target").and_then(toml::Value::as_table) {
        for t in targets.values() {
            tablas.extend(TABLAS.iter().filter_map(|k| t.get(*k)));
        }
    }
    let mut out = BTreeSet::new();
    for tabla in tablas {
        if let Some(tabla) = tabla.as_table() {
            for (k, v) in tabla {
                out.insert(
                    v.get("package")
                        .and_then(toml::Value::as_str)
                        .unwrap_or(k)
                        .to_owned(),
                );
            }
        }
    }
    Ok(out)
}

/// Touched packages plus every package that depends on them, from `cambios`
/// and the manifests at `root`; second value: every workspace package.
fn tocados_y_dependientes(
    root: &Path,
    cambios: &[String],
) -> Result<(BTreeSet<String>, BTreeSet<String>), String> {
    let unidades = unidades_del_workspace(root)?;
    let nombres: BTreeSet<String> = unidades.iter().map(|(_, n)| n.clone()).collect();
    if nombres.is_empty() {
        return Err("el workspace no declara paquetes".to_owned());
    }
    let mut alcanzados = BTreeSet::new();
    for (rel, nombre) in &unidades {
        if rel.is_empty() {
            continue;
        }
        let prefijo = format!("{rel}/");
        if cambios.iter().any(|p| p == rel || p.starts_with(&prefijo)) {
            alcanzados.insert(nombre.clone());
        }
    }
    let mut grafo: Vec<(String, BTreeSet<String>)> = Vec::new();
    for (rel, nombre) in &unidades {
        let ruta = if rel.is_empty() {
            root.join("Cargo.toml")
        } else {
            root.join(rel).join("Cargo.toml")
        };
        let texto = std::fs::read_to_string(&ruta)
            .map_err(|e| format!("no se pudo leer {}: {e}", ruta.display()))?;
        let deps = dependencias_de(&texto)
            .map_err(|e| format!("{} no parsea: {e}", ruta.display()))?;
        grafo.push((
            nombre.clone(),
            deps.intersection(&nombres).cloned().collect(),
        ));
    }
    loop {
        let nuevas: Vec<String> = grafo
            .iter()
            .filter(|(u, deps)| {
                !alcanzados.contains(u) && deps.iter().any(|d| alcanzados.contains(d))
            })
            .map(|(u, _)| u.clone())
            .collect();
        if nuevas.is_empty() {
            break;
        }
        alcanzados.extend(nuevas);
    }
    Ok((alcanzados, nombres))
}

/// The one partial-selection line of a delivery run (stderr, via `main`).
fn motivo_parcial(fuera: &[String]) -> String {
    let muestra: Vec<&str> = fuera.iter().take(3).map(String::as_str).collect();
    format!(
        "selección parcial de entrega: cambió fuera de crates/<unidad>/src ({}): \
         corre los paquetes tocados y sus dependientes; la completa corre al merge",
        muestra.join(", ")
    )
}

/// Delivery scope (T-RUST-19EJ): with selectors (the motor already expanded
/// them to touched packages plus dependents), honor them even when the diff
/// leaves `crates/<unidad>/src/`; the second value says so in one line when
/// it does. Without selectors, recompute that closure from
/// `GATE_BASE..GATE_HEAD`: documentation-only diffs run `xtask` plus the own
/// checks, a root-manifest change runs the workspace (fail-closed), and
/// anything unreadable runs the workspace too. Merge mode never comes here.
fn alcance_entrega(
    root: &Path,
    paquetes: &[String],
    base: Option<&str>,
    head: Option<&str>,
) -> (Alcance, Option<String>) {
    if !paquetes.is_empty() {
        return match (base, head) {
            (Some(b), Some(h)) => match cambios(root, b, h) {
                Ok(cambios) => {
                    let fuera: Vec<String> = cambios
                        .iter()
                        .filter(|p| !cubierta(p) && !es_documentacion(p))
                        .cloned()
                        .collect();
                    let motivo = if fuera.is_empty() {
                        None
                    } else {
                        Some(motivo_parcial(&fuera))
                    };
                    (Alcance::Paquetes(paquetes.to_vec()), motivo)
                }
                Err(_) => (
                    Alcance::Paquetes(paquetes.to_vec()),
                    Some(
                        "selección parcial de entrega: sin GATE_BASE..GATE_HEAD legible: \
                         corren los paquetes pedidos; la completa corre al merge"
                            .to_owned(),
                    ),
                ),
            },
            _ => (
                Alcance::Paquetes(paquetes.to_vec()),
                Some(
                    "selección parcial de entrega: sin GATE_BASE..GATE_HEAD: \
                     corren los paquetes pedidos; la completa corre al merge"
                        .to_owned(),
                ),
            ),
        };
    }
    let (Some(base), Some(head)) = (base, head) else {
        return (
            Alcance::Workspace,
            Some("falta GATE_BASE o GATE_HEAD: corre la completa".to_owned()),
        );
    };
    let cambios = match cambios(root, base, head) {
        Err(e) => return (Alcance::Workspace, Some(format!("{e}: corre la completa"))),
        Ok(c) => c,
    };
    if cambios.is_empty() {
        return (
            Alcance::Workspace,
            Some("sin cambios en GATE_BASE..GATE_HEAD: corre la completa".to_owned()),
        );
    }
    if cambios.iter().all(|p| es_documentacion(p)) {
        return (
            Alcance::Paquetes(vec!["xtask".to_owned()]),
            Some(
                "selección parcial de entrega: solo documentación: corren xtask y \
                 los controles; la completa corre al merge"
                    .to_owned(),
            ),
        );
    }
    if cambios.iter().any(|p| moldea_workspace(p)) {
        return (
            Alcance::Workspace,
            Some("cambió la raíz del workspace: corre la completa".to_owned()),
        );
    }
    match tocados_y_dependientes(root, &cambios) {
        Err(e) => (Alcance::Workspace, Some(format!("{e}: corre la completa"))),
        Ok((alcanzados, todos)) => {
            if alcanzados == todos {
                return (
                    Alcance::Workspace,
                    Some(
                        "selección de entrega: alcanza todo el workspace: \
                         corre la completa"
                            .to_owned(),
                    ),
                );
            }
            if alcanzados.is_empty() {
                return (
                    Alcance::Paquetes(vec!["xtask".to_owned()]),
                    Some(
                        "selección parcial de entrega: sin paquetes bajo crates/: \
                         corren xtask y los controles; la completa corre al merge"
                            .to_owned(),
                    ),
                );
            }
            let fuera: Vec<String> = cambios
                .iter()
                .filter(|p| !cubierta(p) && !es_documentacion(p))
                .cloned()
                .collect();
            let motivo = if fuera.is_empty() {
                "selección parcial de entrega: corren los paquetes tocados y sus \
                 dependientes; la completa corre al merge"
                    .to_owned()
            } else {
                motivo_parcial(&fuera)
            };
            (
                Alcance::Paquetes(alcanzados.into_iter().collect()),
                Some(motivo),
            )
        }
    }
}

/// Package names of the workspace at `root`, from the members' manifests
/// (plus the root's own `[package]`, when it has one).
fn paquetes_del_workspace(root: &Path) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = unidades_del_workspace(root)?
        .into_iter()
        .map(|(_, n)| n)
        .collect();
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

/// One part's wall time, reported on stderr at the end (T-RUST-19EJ);
/// `compilar` is the seconds cargo itself printed for that invocation.
#[derive(Debug, Clone, PartialEq)]
struct Tiempo {
    etiqueta: String,
    total: f64,
    compilar: Option<f64>,
}

/// The compile seconds cargo itself reported (`Finished ... in X.XXs` on
/// stderr), when it printed one. Past a minute cargo prints `Xm Ys`
/// (`in 1m 23.45s`): sum both parts, or a long Windows compile reads as
/// no compile time at all (T-RUST-19EK, from the 2026-12-23 run logs).
fn tiempo_de_compilacion(stderr: &str) -> Option<f64> {
    let mut hallado = None;
    for linea in stderr.lines() {
        if linea.contains("Finished") {
            if let Some((_, resto)) = linea.rsplit_once(" in ") {
                let mut total = 0.0f64;
                let mut vale = !resto.trim().is_empty();
                for token in resto.split_whitespace() {
                    if let Some(min) = token.strip_suffix('m') {
                        match min.parse::<f64>() {
                            Ok(min) => total += min * 60.0,
                            Err(_) => vale = false,
                        }
                    } else if let Some(seg) = token.strip_suffix('s') {
                        match seg.parse::<f64>() {
                            Ok(seg) => total += seg,
                            Err(_) => vale = false,
                        }
                    } else {
                        vale = false;
                    }
                }
                if vale {
                    hallado = Some(total);
                }
            }
        }
    }
    hallado
}

/// The closing timing lines (stderr only, so stdout's `<code> <label>`
/// lines and the JUnit keep their exact shape).
fn imprimir_tiempos(tiempos: &[Tiempo], total: f64) {
    for t in tiempos {
        match t.compilar {
            Some(c) => eprintln!(
                "[xtask] tiempo {}: {:.1}s (compilar {:.1}s)",
                t.etiqueta, t.total, c
            ),
            None => eprintln!("[xtask] tiempo {}: {:.1}s", t.etiqueta, t.total),
        }
    }
    eprintln!("[xtask] tiempo total: {:.1}s", total);
}

/// One gate run: the tests of `alcance` (through `cargo`, one invocation
/// per selected package so each one's time is its own; the workspace runs
/// in a single invocation as always), then every own check, which run the
/// same with selectors.
fn correr(
    root: &Path,
    alcance: &Alcance,
    mut cargo: impl FnMut(&[String]) -> (i32, f64, Option<f64>),
) -> (Vec<(String, i32)>, Vec<Tiempo>) {
    let mut tiempos = Vec::new();
    let codigo = match alcance {
        Alcance::Paquetes(ps) if !ps.is_empty() => {
            let mut code = 0;
            for p in ps {
                let (c, total, compilar) = cargo(&["-p".to_owned(), p.clone()]);
                tiempos.push(Tiempo {
                    etiqueta: format!("cargo-test -p {p}"),
                    total,
                    compilar,
                });
                if code == 0 {
                    code = c;
                }
            }
            code
        }
        _ => {
            let (code, total, compilar) = cargo(&alcance.args());
            tiempos.push(Tiempo {
                etiqueta: "cargo-test".to_owned(),
                total,
                compilar,
            });
            code
        }
    };
    let mut results = vec![("cargo-test".to_owned(), codigo)];
    for label in CHECK_LABELS {
        let inicio = Instant::now();
        let code = run_check(label, root);
        tiempos.push(Tiempo {
            etiqueta: label.to_owned(),
            total: inicio.elapsed().as_secs_f64(),
            compilar: None,
        });
        results.push((label.to_owned(), code));
    }
    (results, tiempos)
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
fn run_tests(root: &Path, args: &[String]) -> (i32, f64, Option<f64>) {
    let inicio = Instant::now();
    let out = match Command::new("cargo")
        .arg("test")
        .args(args)
        .current_dir(root)
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => o,
        Err(_) => return (127, inicio.elapsed().as_secs_f64(), None),
    };
    let total = inicio.elapsed().as_secs_f64();
    let code = util::exit_code(out.status);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let compilar = tiempo_de_compilacion(&stderr);
    if code != 0 {
        for line in failure_lines(&String::from_utf8_lossy(&out.stdout))
            .into_iter()
            .chain(failure_lines(&stderr))
        {
            eprintln!("{line}");
        }
    }
    (code, total, compilar)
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
        "selfcheck/check_golden_provenance" => golden_provenance::check(root),
        "selfcheck/check_invisibles" => invisibles::check(root),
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
        let (alcance, motivo) = if pedido.entrega {
            alcance_entrega(&root, &pedido.paquetes, base.as_deref(), head.as_deref())
        } else {
            alcance(
                &root,
                &pedido.paquetes,
                pedido.workspace,
                base.as_deref(),
                head.as_deref(),
            )
        };
        if let Some(motivo) = &motivo {
            eprintln!("[xtask] {motivo}");
        }
        let inicio = Instant::now();
        let (corridas, tiempos) = correr(&root, &alcance, |args| run_tests(&root, args));
        results = corridas;
        for (label, code) in &results {
            println!("{code} {label}");
        }
        imprimir_tiempos(&tiempos, inicio.elapsed().as_secs_f64());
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
        let base = commit(repo.path(), &[("crates/views/tests/it/parity.rs", "a\n")]);
        let head = commit(repo.path(), &[("crates/views/tests/it/parity.rs", "b\n")]);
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
            ("selfcheck/check_portability.py".to_owned(), 1),
        ];
        assert_eq!(veredicto(&rojo), 1, "un control rojo es rojo");
        assert_eq!(veredicto(&[("cargo-test".to_owned(), 0)]), 0);
    }

    #[test]
    fn entrega_parsea_la_bandera_y_los_selectores() {
        let args: Vec<String> = [".", "--entrega", "-p", "alfa", "-p", "beta"]
            .iter()
            .map(|a| (*a).to_owned())
            .collect();
        let p = parse_args(&args).expect("parsea");
        assert!(p.entrega);
        assert_eq!(p.paquetes, ["alfa", "beta"]);
        let sin_bandera = parse_args(&[".".to_owned()]).expect("parsea");
        assert!(!sin_bandera.entrega);
    }

    #[test]
    fn entrega_con_selectores_honra_aunque_salga_de_src() {
        // T-RUST-19EJ punto 2: un cambio bajo tests/ obliga al workspace
        // completo en el merge, pero en la entrega corren los paquetes
        // pedidos y se dice en una línea que la selección es parcial.
        let repo = repo();
        let base = commit(repo.path(), &[("crates/views/tests/it/parity.rs", "a\n")]);
        let head = commit(repo.path(), &[("crates/views/tests/it/parity.rs", "b\n")]);
        let (a, motivo) = alcance_entrega(repo.path(), &pedido(&["mcview-views"]), Some(&base), Some(&head));
        assert_eq!(a, sel(&["mcview-views"]));
        assert!(
            motivo.as_deref().is_some_and(|m| m.contains("parcial")),
            "{motivo:?}"
        );
        // El modo merge, en cambio, sigue corriendo todo con ese diff.
        assert_eq!(
            alcance(repo.path(), &pedido(&["mcview-views"]), false, Some(&base), Some(&head)).0,
            Alcance::Workspace
        );
    }

    #[test]
    fn entrega_sin_selectores_calcula_tocados_y_dependientes() {
        let repo = repo();
        let manifiesto = |nombre: &str, deps: &str| {
            format!("[package]\nname = \"{nombre}\"\nversion = \"0.1.0\"\n{deps}")
        };
        let base = commit(
            repo.path(),
            &[
                (
                    "Cargo.toml",
                    "[workspace]\nmembers = [\"crates/alfa\", \"crates/beta\", \"crates/gama\", \"crates/delta\"]\n",
                ),
                ("crates/alfa/Cargo.toml", &manifiesto("alfa", "")),
                (
                    "crates/beta/Cargo.toml",
                    &manifiesto("beta", "[dependencies]\nalfa = { path = \"../alfa\" }\n"),
                ),
                (
                    "crates/gama/Cargo.toml",
                    &manifiesto("gama", "[dependencies]\nbeta = { path = \"../beta\" }\n"),
                ),
                // delta no depende de nadie: el cierre de alfa no es todo el
                // workspace (si lo fuera, correría la completa, como el motor).
                ("crates/delta/Cargo.toml", &manifiesto("delta", "")),
                ("crates/alfa/src/lib.rs", "pub fn a() {}\n"),
                ("crates/gama/src/lib.rs", "pub fn g() {}\n"),
            ],
        );
        // Tocar alfa alcanza a beta y a gama, que dependen (en cadena) de él.
        let head = commit(repo.path(), &[("crates/alfa/src/lib.rs", "pub fn a2() {}\n")]);
        let (a, motivo) = alcance_entrega(repo.path(), &[], Some(&base), Some(&head));
        assert_eq!(a, sel(&["alfa", "beta", "gama"]));
        assert!(
            motivo.as_deref().is_some_and(|m| m.contains("parcial")),
            "{motivo:?}"
        );
        // Tocar la hoja gama no arrastra a nadie más.
        let head2 = commit(repo.path(), &[("crates/gama/src/lib.rs", "pub fn g2() {}\n")]);
        let (a2, _) = alcance_entrega(repo.path(), &[], Some(&head), Some(&head2));
        assert_eq!(a2, sel(&["gama"]));
    }

    #[test]
    fn entrega_solo_documentacion_corre_xtask() {
        let repo = repo();
        let base = commit(repo.path(), &[("docs/THEORY.md", "a\n")]);
        let head = commit(repo.path(), &[("docs/THEORY.md", "b\n")]);
        let (a, motivo) = alcance_entrega(repo.path(), &[], Some(&base), Some(&head));
        assert_eq!(a, sel(&["xtask"]));
        assert!(
            motivo.as_deref().is_some_and(|m| m.contains("solo documentación")),
            "{motivo:?}"
        );
    }

    #[test]
    fn entrega_cambio_de_raiz_o_sin_manifest_corre_todo() {
        // Fail-closed: la raíz del workspace moldea todo; sin manifest
        // legible tampoco se puede calcular el cierre.
        let raiz = repo();
        let base = commit(
            raiz.path(),
            &[
                ("Cargo.toml", "[workspace]\nmembers = [\"crates/alfa\"]\n"),
                ("crates/alfa/src/lib.rs", "a\n"),
            ],
        );
        let head = commit(
            raiz.path(),
            &[("Cargo.toml", "[workspace]\nmembers = [\"crates/alfa\", \"crates/beta\"]\n")],
        );
        assert_eq!(
            alcance_entrega(raiz.path(), &[], Some(&base), Some(&head)).0,
            Alcance::Workspace
        );
        let pelado = repo();
        let b2 = commit(pelado.path(), &[("crates/alfa/src/lib.rs", "a\n")]);
        let h2 = commit(pelado.path(), &[("crates/alfa/src/lib.rs", "b\n")]);
        assert_eq!(
            alcance_entrega(pelado.path(), &[], Some(&b2), Some(&h2)).0,
            Alcance::Workspace
        );
    }

    #[test]
    fn dependencias_de_lee_todas_las_tablas_y_el_renombrado() {
        let texto = "\
[dependencies]\nrenombrada = { package = \"alfa-real\", path = \"../alfa\" }\n\
[dev-dependencies]\nbeta = \"1\"\n\
[target.'cfg(unix)'.build-dependencies]\ngama = \"1\"\n";
        let deps = dependencias_de(texto).expect("parsea");
        assert!(deps.contains("alfa-real"), "{deps:?}");
        assert!(deps.contains("beta"), "{deps:?}");
        assert!(deps.contains("gama"), "{deps:?}");
        assert!(!deps.contains("renombrada"), "{deps:?}");
    }

    #[test]
    fn tiempo_de_compilacion_lee_el_finished_de_cargo() {
        let stderr = "   Compiling alfa v0.1.0\n    Finished `test` profile [unoptimized] target(s) in 12.34s\n";
        assert_eq!(tiempo_de_compilacion(stderr), Some(12.34));
        assert_eq!(tiempo_de_compilacion("sin compilar\n"), None);
    }

    #[test]
    fn tiempo_de_compilacion_lee_minutos_y_segundos() {
        // T-RUST-19EK: una corrida de Windows de 252 s no dejaba línea
        // `(compilar Xs)` en el registro; cargo imprime `1m 23.45s` pasado
        // el minuto y el parser solo aceptaba segundos sueltos.
        let stderr = "    Finished `test` profile [unoptimized] target(s) in 1m 23.45s\n";
        assert_eq!(tiempo_de_compilacion(stderr), Some(83.45));
        let stderr = "    Finished `test` profile [unoptimized] target(s) in 2m 3s\n";
        assert_eq!(tiempo_de_compilacion(stderr), Some(123.0));
    }

    #[test]
    fn correr_mide_cada_paquete_y_propaga_el_rojo() {
        let dir = TempDir::new("xtask-correr").expect("tempdir");
        let llamadas: std::cell::RefCell<Vec<Vec<String>>> = std::cell::RefCell::new(Vec::new());
        let (results, tiempos) = correr(dir.path(), &sel(&["alfa", "beta"]), |args| {
            llamadas.borrow_mut().push(args.to_vec());
            if args.iter().any(|a| a == "beta") {
                (3, 0.5, Some(0.2))
            } else {
                (0, 0.25, Some(0.1))
            }
        });
        assert_eq!(results[0], ("cargo-test".to_owned(), 3));
        let etiquetas: Vec<&str> = tiempos.iter().map(|t| t.etiqueta.as_str()).collect();
        assert!(etiquetas.contains(&"cargo-test -p alfa"), "{etiquetas:?}");
        assert!(etiquetas.contains(&"cargo-test -p beta"), "{etiquetas:?}");
        assert_eq!(llamadas.borrow().len(), 2, "un cargo por paquete, sin repetir");
    }
}
