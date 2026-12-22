//! `check_python_ratchet` in Rust (T-RUST-14C, D-18): ZERO versioned
//! `.py` files in the repo. The set resolves from the git index
//! (`git ls-files`), never the live tree, and there is no exempt path:
//! test data lives on disk as `.py.txt`, so every `.py` the index holds
//! is a violation. The ceiling in `selfcheck/python_ceiling.txt` must
//! itself be 0 — raising it back is a red gate, not a migration tool.

use crate::util;
use std::path::Path;

const CEILING_REL: &str = "selfcheck/python_ceiling.txt";

/// Every `.py` in the index, sorted. No exclusions (D-18).
fn archivos_py(root: &Path) -> Result<Vec<String>, String> {
    let mut files = util::ls_files(root, Some("*.py"))?;
    files.sort();
    Ok(files)
}

fn veredicto(n_archivos: usize, techo: usize) -> (i32, Vec<String>) {
    if techo != 0 {
        return (
            1,
            vec![format!(
                "✗ el techo en {CEILING_REL} debe ser 0 (D-18: cero \
                 archivos `.py` versionados); es {techo}."
            )],
        );
    }
    if n_archivos > 0 {
        return (
            1,
            vec![format!(
                "✗ hay {n_archivos} archivo(s) `.py` versionados, \
                 techo 0 (D-18). Los datos de prueba van como `.py.txt` \
                 y se leen declarando el lenguaje; el resto va en Rust."
            )],
        );
    }
    (
        0,
        vec!["✓ 0 archivos `.py` versionados (techo 0, D-18).".to_owned()],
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
    for rel in [
        "views/producto.py",
        "selfcheck/herramienta.py",
        "docs/liveness_probe.py",
        "scripts/atajo.py",
        "crates/x/tests/fixture.py",
    ] {
        std::fs::write(d.join(rel), "x = 1\n")
            .map_err(|e| format!("no se pudo escribir {rel}: {e}"))?;
    }
    std::fs::write(d.join("suelto.py"), "s = 1\n")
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

    // 1. The set comes from the index with NO exemptions: test data,
    //    docs/ and scripts/ count too; the untracked file does not.
    let archivos = archivos_py(d)?;
    let esperado = vec![
        "crates/x/tests/fixture.py".to_owned(),
        "docs/liveness_probe.py".to_owned(),
        "scripts/atajo.py".to_owned(),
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

    // 2. Any versioned `.py` over ceiling 0 is red.
    let (codigo, _) = veredicto(archivos.len(), 0);
    if codigo != 1 {
        fallos.push(format!(
            "candado 2: con {} archivos y techo 0 el veredicto no fue rojo",
            archivos.len()
        ));
    }

    // 3. Zero files is green; a nonzero ceiling is red by itself.
    if veredicto(0, 0).0 != 0 {
        fallos.push("candado 3: con 0 archivos y techo 0 el veredicto no fue verde".to_owned());
    }
    if veredicto(0, 3).0 == 0 {
        fallos.push("candado 3b: un techo distinto de 0 no fue rojo".to_owned());
    }
    Ok(fallos)
}

fn candados() -> Vec<String> {
    match candados_inner() {
        Ok(f) => f,
        Err(e) => vec![format!("candados: no se pudieron correr ({e})")],
    }
}

/// `(exit_code, stdout_lines)` — the gate prints the lines when it fails.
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
    let archivos = match archivos_py(root) {
        Ok(a) => a,
        Err(e) => {
            lines.push(format!("  ✗ {e}"));
            return (2, lines);
        }
    };
    let (codigo, verdict_lines) = veredicto(archivos.len(), techo);
    lines.extend(verdict_lines);
    if codigo == 1 && !archivos.is_empty() {
        for rel in &archivos {
            lines.push(format!("  ✗ {rel}"));
        }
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
    fn veredicto_techo_cero() {
        assert_eq!(super::veredicto(0, 0).0, 0);
        assert_eq!(super::veredicto(1, 0).0, 1);
        assert_eq!(super::veredicto(5, 0).0, 1);
        assert_ne!(super::veredicto(0, 3).0, 0, "el techo debe ser 0");
        assert_ne!(super::veredicto(3, 3).0, 0, "subir el techo no es vía");
    }
}
