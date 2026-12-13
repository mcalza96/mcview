//! `check_python_ratchet` in Rust (T-RUST-14A): the `.py` line count only
//! goes down (D-15), against the ceiling in `selfcheck/python_ceiling.txt`.
//!
//! T-RUST-14A widened the counted set: ANY `.py` counts, except the test
//! data under `crates/*/tests/`, `docs/liveness_probe.py` and the relay
//! shortcuts under `scripts/`. The set still resolves from the git index
//! (`git ls-files`), never the live tree.

use crate::util;
use std::collections::BTreeMap;
use std::path::Path;

const CEILING_REL: &str = "selfcheck/python_ceiling.txt";

/// Counted or not, under the T-RUST-14A definition.
fn es_producto(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.len() >= 3 && parts[0] == "crates" && parts[2] == "tests" {
        return false;
    }
    if rel == "docs/liveness_probe.py" {
        return false;
    }
    if parts[0] == "scripts" {
        return false;
    }
    true
}

fn archivos_producto(root: &Path) -> Result<Vec<String>, String> {
    let mut files: Vec<String> = util::ls_files(root, Some("*.py"))?
        .into_iter()
        .filter(|p| es_producto(p))
        .collect();
    files.sort();
    Ok(files)
}

fn conteo(root: &Path, archivos: &[String]) -> (usize, BTreeMap<String, usize>) {
    let mut total = 0usize;
    let mut por_dir: BTreeMap<String, usize> = BTreeMap::new();
    for rel in archivos {
        let n = util::count_lines(&root.join(rel));
        total += n;
        let key = match rel.split_once('/') {
            Some((head, _)) => head.to_owned(),
            None => ".".to_owned(),
        };
        *por_dir.entry(key).or_insert(0) += n;
    }
    (total, por_dir)
}

fn veredicto(total: usize, techo: usize) -> (i32, Vec<String>) {
    if total > techo {
        return (
            1,
            vec![format!(
                "✗ Python de producto subió a {total} líneas, sobre el techo de \
                 {techo} (+{}). D-15: Python está congelado; lo nuevo va en Rust \
                 y las líneas `.py` de producto solo bajan.",
                total - techo
            )],
        );
    }
    if total < techo {
        return (
            0,
            vec![
                format!("✓ Python de producto: {total} líneas (techo {techo})."),
                format!(
                    "  Aviso: bajó desde {techo}; baja el techo en \
                     selfcheck/python_ceiling.txt a {total} (el número solo baja)."
                ),
            ],
        );
    }
    (
        0,
        vec![format!(
            "✓ Python de producto: {total} líneas, igual al techo {techo}."
        )],
    )
}

fn py_list(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|s| format!("'{s}'")).collect();
    format!("[{}]", inner.join(", "))
}

fn candados_inner() -> Result<Vec<String>, String> {
    let mut fallos: Vec<String> = Vec::new();
    let td = util::TempDir::new("mcview-ratchet")?;
    let d = td.path();
    util::git_run(d, &["init", "-q"])?;
    for sub in ["views", "selfcheck", "docs", "scripts", "crates/x/tests"] {
        std::fs::create_dir_all(d.join(sub))
            .map_err(|e| format!("no se pudo crear {sub}: {e}"))?;
    }
    let producto = d.join("views/producto.py");
    std::fs::write(&producto, "a = 1\nb = 2\nc = 3\n")
        .map_err(|e| format!("no se pudo escribir producto.py: {e}"))?;
    std::fs::write(d.join("selfcheck/herramienta.py"), "x = 1\ny = 2\n")
        .map_err(|e| format!("no se pudo escribir herramienta.py: {e}"))?;
    std::fs::write(d.join("docs/liveness_probe.py"), "l = 1\n")
        .map_err(|e| format!("no se pudo escribir liveness_probe.py: {e}"))?;
    std::fs::write(d.join("scripts/atajo.py"), "s = 1\n")
        .map_err(|e| format!("no se pudo escribir atajo.py: {e}"))?;
    std::fs::write(d.join("crates/x/tests/fixture.py"), "f = 1\n")
        .map_err(|e| format!("no se pudo escribir fixture.py: {e}"))?;
    std::fs::write(d.join("suelto.py"), "s = 1\n".repeat(9))
        .map_err(|e| format!("no se pudo escribir suelto.py: {e}"))?;
    util::git_run(
        d,
        &[
            "add",
            "views/producto.py",
            "selfcheck/herramienta.py",
            "docs/liveness_probe.py",
            "scripts/atajo.py",
            "crates/x/tests/fixture.py",
        ],
    )?;

    // 1. The set comes from the index under the T-RUST-14A definition:
    //    selfcheck counts now; docs/liveness_probe.py, scripts/ and
    //    crates/*/tests/ do not; the untracked file does not.
    let archivos = archivos_producto(d)?;
    let esperado = vec![
        "selfcheck/herramienta.py".to_owned(),
        "views/producto.py".to_owned(),
    ];
    if archivos != esperado {
        fallos.push(format!(
            "candado 1: el conjunto fue {}, se esperaba {}",
            py_list(&archivos),
            py_list(&esperado)
        ));
    }

    // 2. One extra product line over the ceiling is red.
    {
        use std::io::Write as _;
        let mut fh = std::fs::OpenOptions::new()
            .append(true)
            .open(&producto)
            .map_err(|e| format!("no se pudo abrir producto.py: {e}"))?;
        fh.write_all(b"d = 4\n")
            .map_err(|e| format!("no se pudo agregar a producto.py: {e}"))?;
    }
    let (total, _) = conteo(d, &archivos_producto(d)?);
    let (codigo, _) = veredicto(total, 5);
    if codigo != 1 {
        fallos.push(format!(
            "candado 2: con una línea de más el conteo dio {total} y el veredicto no fue rojo"
        ));
    }

    // 3. One fewer line is green with the lower-the-ceiling warning.
    std::fs::write(&producto, "a = 1\nb = 2\n")
        .map_err(|e| format!("no se pudo reescribir producto.py: {e}"))?;
    let (total, _) = conteo(d, &archivos_producto(d)?);
    let (codigo, lineas) = veredicto(total, 5);
    if codigo != 0 || !lineas.iter().any(|l| l.contains("baja el techo")) {
        fallos.push(format!(
            "candado 3: con una línea de menos el conteo dio {total} y faltó el aviso de bajar el techo"
        ));
    }
    Ok(fallos)
}

fn candados() -> Vec<String> {
    match candados_inner() {
        Ok(f) => f,
        Err(e) => vec![format!("candados: no se pudieron correr ({e})")],
    }
}

/// `(exit_code, stdout_lines)` — the gate discards the lines.
pub fn check(root: &Path) -> (i32, Vec<String>) {
    let fallos_candados = candados();
    let mut lines: Vec<String> = fallos_candados.iter().map(|f| format!("  ✗ {f}")).collect();
    if !root.join(".git").exists() {
        lines.push(format!(
            "  ✗ {} no es un repo git (sin `.git` no hay índice del que resolver el conjunto); este check corre solo en el repo.",
            root.display()
        ));
        return (2, lines);
    }
    let techo = match std::fs::read_to_string(root.join(CEILING_REL)) {
        Ok(text) => match text.trim().parse::<usize>() {
            Ok(n) => n,
            Err(e) => {
                lines.push(format!(
                    "  ✗ no se pudo leer el techo en selfcheck/python_ceiling.txt: {e}"
                ));
                return (2, lines);
            }
        },
        Err(e) => {
            lines.push(format!(
                "  ✗ no se pudo leer el techo en selfcheck/python_ceiling.txt: {e}"
            ));
            return (2, lines);
        }
    };
    let archivos = match archivos_producto(root) {
        Ok(a) => a,
        Err(e) => {
            lines.push(format!("  ✗ {e}"));
            return (2, lines);
        }
    };
    let (total, por_dir) = conteo(root, &archivos);
    let (codigo, verdict_lines) = veredicto(total, techo);
    lines.extend(verdict_lines);
    if codigo == 1 {
        let detalle: Vec<String> = por_dir
            .iter()
            .map(|(d, n)| format!("{d}: {n}"))
            .collect();
        lines.push(format!("  Conteo por directorio: {}", detalle.join(", ")));
    }
    if !fallos_candados.is_empty() {
        return (1, lines);
    }
    (codigo, lines)
}

#[cfg(test)]
mod tests {
    #[test]
    fn candados_del_trinquete() {
        assert!(super::candados().is_empty(), "{:?}", super::candados());
    }

    #[test]
    fn conjunto_t14a() {
        assert!(super::es_producto("selfcheck/run_gate.py"));
        assert!(super::es_producto("skills/x.py"));
        assert!(!super::es_producto("crates/cli/tests/mcp_parity.py"));
        assert!(!super::es_producto("crates/extract/tests/corpus/gate.py"));
        assert!(!super::es_producto("docs/liveness_probe.py"));
        assert!(!super::es_producto("scripts/gestion.py"));
        assert!(super::es_producto("docs/otra.py"));
        assert!(super::es_producto("crates/cli/src/x.py"));
    }
}
