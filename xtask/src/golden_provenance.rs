//! `check_golden_provenance` (T-RUST-19BZ): a golden never changes in
//! silence. For every `crates/*/tests/golden/**` file that differs from
//! `origin/main`, some commit of the branch must name the file or its golden
//! directory in its message. The base is the merge-base, so commits that
//! landed on main meanwhile do not count as the branch's.
//!
//! A base that cannot be resolved is an ERROR, never a pass (T-RUST-19DV):
//! a shallow clone or a repo without `origin/main` cannot tell what the
//! branch changed, and going green there is how a golden slipped into a PR.
//! The message says what is missing and how to fix it.
//!
//! Goldens are snapshots of mcview's own output (regenerated with
//! `MCVIEW_BLESS=1 cargo test -p <crate> --test <test>`); the mention in the
//! commit message is what makes a regeneration reviewable in the PR diff.

use std::path::Path;
use std::process::Command;

/// Run `git <args>` in `root`, returning stdout.
fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("`git {}` falló: {e}", args.join(" ")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        return Err(format!("`git {}` falló: {}", args.join(" "), err.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A golden is a versioned data file under `crates/*/tests/golden/`; the
/// per-crate README that documents its provenance is not one.
pub fn es_golden(path: &str) -> bool {
    let p = path.replace('\\', "/");
    p.starts_with("crates/")
        && p.contains("/tests/golden/")
        && !p.ends_with("/README.md")
}

fn dirname(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// Golden paths that no commit message names, by file or by golden
/// directory (case-insensitive: the paths are lowercase).
pub fn sin_mencion(goldens: &[String], messages: &str) -> Vec<String> {
    let msg = messages.to_lowercase();
    goldens
        .iter()
        .filter(|g| {
            let path = g.to_lowercase();
            let dir = dirname(&path);
            !msg.contains(&path) && !msg.contains(dir)
        })
        .cloned()
        .collect()
}

/// The error when there is no base to compare with: what is missing and how
/// to fix it. A shallow clone needs the history, not just the branch.
fn sin_base(root: &Path, err: &str) -> String {
    let superficial = matches!(
        git(root, &["rev-parse", "--is-shallow-repository"]),
        Ok(out) if out.trim() == "true"
    );
    let arreglo = if superficial {
        "el clon es superficial: corre `git fetch --unshallow` para traer el historial completo"
    } else {
        "corre `git fetch origin main` para traer la rama base"
    };
    format!(
        "no se pudo comparar con origin/main: {err}. \
         {arreglo}; sin la base el control no puede saber qué goldens cambió la rama."
    )
}

/// Goldens changed against `origin/main` that no branch commit names.
fn revisar(root: &Path) -> Result<Vec<String>, String> {
    let base = match git(root, &["merge-base", "origin/main", "HEAD"]) {
        Ok(out) => out.trim().to_owned(),
        // Sin base no se miró nada: error, nunca «sin faltas» (T-RUST-19DV).
        Err(e) => return Err(sin_base(root, &e)),
    };
    let diff = git(root, &["diff", "--name-only", &format!("{base}..HEAD")])?;
    let goldens: Vec<String> = diff
        .lines()
        .filter(|l| es_golden(l))
        .map(str::to_owned)
        .collect();
    if goldens.is_empty() {
        return Ok(Vec::new());
    }
    let log = git(root, &["log", "--format=%B", &format!("{base}..HEAD")])?;
    Ok(sin_mencion(&goldens, &log))
}

/// `(exit_code, stdout_lines)` — the gate prints the lines when it fails.
pub fn check(root: &Path) -> (i32, Vec<String>) {
    match revisar(root) {
        Ok(faltan) if faltan.is_empty() => (
            0,
            vec!["✓ todo golden cambiado está nombrado por un commit de la rama.".to_owned()],
        ),
        Ok(faltan) => {
            let mut lines = vec![format!(
                "✗ {} golden(s) cambiados sin que ningún commit de la rama los nombre:",
                faltan.len()
            )];
            for g in &faltan {
                lines.push(format!("  ✗ {g}"));
            }
            lines.push(
                "  nombra el archivo o su directorio golden en el mensaje del commit que lo cambia."
                    .to_owned(),
            );
            (1, lines)
        }
        Err(e) => (2, vec![format!("  ✗ {e}")]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    fn commit(dir: &Path, msg: &str) {
        util_git(dir, &["add", "-A"]);
        util_git(dir, &["commit", "-q", "-m", msg]);
    }

    fn util_git(dir: &Path, args: &[&str]) {
        git(dir, args).unwrap_or_else(|e| panic!("{e}"));
    }

    #[test]
    fn es_golden_solo_datos_bajo_tests_golden() {
        assert!(es_golden("crates/views/tests/golden/atlas.json"));
        assert!(es_golden("crates/facts/tests/golden/graph.json"));
        assert!(es_golden("crates/views/tests/golden/diff/duplicates.json"));
        assert!(!es_golden("crates/views/tests/golden/README.md"));
        assert!(!es_golden("crates/views/tests/it/atlas_parity.rs"));
        assert!(!es_golden("crates/golden/src/lib.rs"));
        assert!(!es_golden("docs/golden/atlas.json"));
    }

    /// A git repo with one commit and no `origin/main`.
    fn repo_sin_origin(d: &Path) {
        util_git(d, &["init", "-q"]);
        util_git(d, &["config", "user.email", "dev@example.com"]);
        util_git(d, &["config", "user.name", "dev"]);
        std::fs::write(d.join("a.txt"), "a\n").expect("write");
        commit(d, "base");
    }

    /// Candado (T-RUST-19DV): sin `origin/main` no se comparó nada, así que es
    /// error con el arreglo en el mensaje, nunca verde.
    #[test]
    fn sin_origin_main_es_error_con_el_arreglo() {
        let td = TempDir::new("mcview-golden-prov").expect("tempdir");
        let d = td.path();
        repo_sin_origin(d);
        let err = revisar(d).expect_err("sin origin/main debe ser error, no verde");
        assert!(err.contains("git fetch origin main"), "{err}");
        let (code, lines) = check(d);
        assert_eq!(code, 2, "{lines:?}");
        assert!(lines.join("\n").contains("git fetch origin main"), "{lines:?}");
    }

    /// Candado (T-RUST-19DV): un clon superficial sin ancestro común tampoco
    /// puede comparar; el mensaje nombra `--unshallow`.
    #[test]
    fn clon_superficial_sin_ancestro_comun_es_error() {
        let td = TempDir::new("mcview-golden-prov").expect("tempdir");
        let origen = td.path().join("origen");
        let clon = td.path().join("clon");
        std::fs::create_dir_all(&origen).expect("mkdir");
        util_git(&origen, &["init", "-q"]);
        util_git(&origen, &["config", "user.email", "dev@example.com"]);
        util_git(&origen, &["config", "user.name", "dev"]);
        std::fs::write(origen.join("a.txt"), "a\n").expect("write");
        commit(&origen, "base");
        util_git(&origen, &["branch", "-M", "main"]);
        let origen_s = origen.to_str().expect("utf8");
        let clon_s = clon.to_str().expect("utf8");
        util_git(
            td.path(),
            &["clone", "-q", "--depth", "1", "--no-local", origen_s, clon_s],
        );
        util_git(&clon, &["config", "user.email", "dev@example.com"]);
        util_git(&clon, &["config", "user.name", "dev"]);
        util_git(&clon, &["checkout", "-q", "--orphan", "otra"]);
        std::fs::write(clon.join("b.txt"), "b\n").expect("write");
        commit(&clon, "rama sin ancestro común");
        let err = revisar(&clon).expect_err("un clon superficial sin ancestro común es error");
        assert!(err.contains("--unshallow"), "{err}");
    }

    /// Candado (T-RUST-19DV): un push a main deja `origin/main` igual a
    /// `HEAD`: no hay nada de la rama que comparar y sale verde.
    #[test]
    fn push_a_main_es_verde() {
        let td = TempDir::new("mcview-golden-prov").expect("tempdir");
        let d = td.path();
        repo_sin_origin(d);
        util_git(d, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        assert!(revisar(d).expect("revisar").is_empty());
        assert_eq!(check(d).0, 0);
    }

    /// Candado (T-RUST-19DV): el caso de GitHub, `HEAD` es el merge commit de
    /// la PR sobre `main`. Un golden cambiado en la rama sin nombrar es rojo;
    /// nombrado en un commit de la rama, verde.
    #[test]
    fn merge_commit_de_pr_compara_contra_main() {
        let td = TempDir::new("mcview-golden-prov").expect("tempdir");
        let d = td.path();
        util_git(d, &["init", "-q"]);
        util_git(d, &["config", "user.email", "dev@example.com"]);
        util_git(d, &["config", "user.name", "dev"]);
        std::fs::create_dir_all(d.join("crates/views/tests/golden")).expect("mkdir");
        std::fs::write(d.join("crates/views/tests/golden/atlas.json"), "{}\n").expect("write");
        commit(d, "base");
        util_git(d, &["branch", "-M", "main"]);
        util_git(d, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        util_git(d, &["checkout", "-q", "-b", "pr"]);
        std::fs::write(d.join("crates/views/tests/golden/atlas.json"), "{\"x\":1}\n")
            .expect("write");
        commit(d, "cambio sin nombrar el golden");
        util_git(d, &["checkout", "-q", "main"]);
        util_git(
            d,
            &["merge", "-q", "--no-ff", "pr", "-m", "Merge pull request #1"],
        );
        assert_eq!(
            revisar(d).expect("revisar"),
            vec!["crates/views/tests/golden/atlas.json".to_owned()],
            "un golden cambiado en la PR sin mención debe ser rojo"
        );

        util_git(d, &["checkout", "-q", "pr"]);
        util_git(
            d,
            &[
                "commit",
                "-q",
                "--amend",
                "-m",
                "regenera crates/views/tests/golden/atlas.json con BLESS",
            ],
        );
        util_git(d, &["checkout", "-q", "main"]);
        util_git(d, &["reset", "-q", "--hard", "origin/main"]);
        util_git(
            d,
            &["merge", "-q", "--no-ff", "pr", "-m", "Merge pull request #1"],
        );
        assert!(
            revisar(d).expect("revisar").is_empty(),
            "con un commit de la rama nombrando el golden debe ser verde"
        );
    }

    #[test]
    fn sin_mencion_por_archivo_o_directorio() {
        let goldens = vec![
            "crates/views/tests/golden/atlas.json".to_owned(),
            "crates/facts/tests/golden/graph.json".to_owned(),
        ];
        // Nada nombrado: ambos faltan.
        assert_eq!(sin_mencion(&goldens, "otra cosa"), goldens);
        // El archivo exacto cubre ese golden.
        let m = sin_mencion(&goldens, "regenera crates/views/tests/golden/atlas.json");
        assert_eq!(m, vec!["crates/facts/tests/golden/graph.json".to_owned()]);
        // El directorio golden cubre a sus archivos.
        assert!(sin_mencion(&goldens, "BLESS de crates/views/tests/golden").len() == 1);
        assert!(sin_mencion(&goldens, "BLESS de crates/views/tests/golden crates/facts/tests/golden")
            .is_empty());
        // Un prefijo parcial no cubre.
        assert!(!sin_mencion(&goldens, "crates/views/tests/golden/atla").is_empty());
    }

    /// Candado (c) del ticket, de punta a punta sobre un repo git temporal:
    /// un golden cambiado en un commit que no lo nombra es rojo; el mismo
    /// cambio con un mensaje que lo nombra es verde.
    #[test]
    fn candado_c_rojo_a_verde() {
        let td = TempDir::new("mcview-golden-prov").expect("tempdir");
        let d = td.path();
        util_git(d, &["init", "-q"]);
        util_git(d, &["config", "user.email", "dev@example.com"]);
        util_git(d, &["config", "user.name", "dev"]);
        std::fs::create_dir_all(d.join("crates/views/tests/golden")).expect("mkdir");
        std::fs::write(d.join("crates/views/tests/golden/atlas.json"), "{}\n").expect("write");
        util_git(d, &["add", "-A"]);
        util_git(d, &["commit", "-q", "-m", "base"]);
        util_git(d, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
        util_git(d, &["checkout", "-q", "-b", "dev"]);
        std::fs::write(d.join("crates/views/tests/golden/atlas.json"), "{\"x\":1}\n").expect("write");

        commit(d, "cambio sin nombrar el golden");
        assert_eq!(
            revisar(d).expect("revisar"),
            vec!["crates/views/tests/golden/atlas.json".to_owned()],
            "un golden cambiado sin mención debe ser rojo"
        );

        std::fs::write(d.join("crates/views/tests/golden/atlas.json"), "{\"x\":2}\n").expect("write");
        commit(d, "regenera crates/views/tests/golden/atlas.json con BLESS");
        assert!(
            revisar(d).expect("revisar").is_empty(),
            "con el mensaje nombrando el golden debe ser verde"
        );
    }
}
