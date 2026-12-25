//! Git worktree facts shared by the hook (which index to read) and the
//! extract cache (which pack to seed from): the top of a linked worktree
//! and the top of its main checkout. One definition, so both callers see
//! the same repository the same way.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `std::fs::canonicalize` without Windows' verbatim prefix: `\\?\D:\x`
/// comes back as `D:\x` (and `\\?\UNC\s\x` as `\\s\x`). A verbatim
/// path is refused as a child process's working directory, and it never
/// matches the plain paths an agent's event carries.
pub fn canon(p: &Path) -> Option<PathBuf> {
    let c = std::fs::canonicalize(p).ok()?;
    Some(PathBuf::from(plain_path(&c.to_string_lossy())))
}

pub fn plain_path(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        s.to_owned()
    }
}

/// For a linked git worktree: its top folder and the main checkout's, both
/// canonical. `None` outside git or in the main checkout itself. A
/// submodule is not a linked worktree (its common dir is not `.git`), so
/// it stays `None` too.
pub fn worktree_tops(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let out = Command::new("git")
        .args(["rev-parse", "--show-toplevel", "--git-common-dir"])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?;
    let mut lines = text.lines();
    let top = canon(Path::new(lines.next()?.trim()))?;
    let common = Path::new(lines.next()?.trim());
    let common = if common.is_absolute() {
        common.to_path_buf()
    } else {
        dir.join(common)
    };
    let common = canon(&common)?;
    if common.file_name()? != ".git" {
        return None;
    }
    let main_top = common.parent()?.to_path_buf();
    (main_top != top).then_some((top, main_top))
}

/// Los archivos seguidos por git (en el índice) bajo `root`, relativos a
/// `root` y con `/` en todo sistema, como los escribe `git ls-files`
/// desde esa carpeta. Una sola consulta a git; sin repositorio o si git
/// falla, el conjunto vacío (quien llama decide igual que sin git).
/// T-RUST-19FP: es la única lectura del índice que alimenta la regla de
/// `build`/`out`/`coverage` en [`crate::exclude`].
pub fn tracked_files(root: &Path) -> BTreeSet<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z", "--cached"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let Ok(out) = out else { return BTreeSet::new() };
    if !out.status.success() {
        return BTreeSet::new();
    }
    out.stdout
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).replace('\\', "/"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let st = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("git");
        assert!(st.success(), "git {args:?}");
    }

    #[test]
    fn a_linked_worktree_names_its_top_and_the_main_checkout() {
        let base = crate::tmp_test::fixture("facts-worktree");
        let main = base.join("main");
        std::fs::create_dir_all(&main).expect("main");
        std::fs::write(main.join("a.txt"), "a\n").expect("a.txt");
        git(&main, &["init", "-q", "."]);
        git(&main, &["add", "-A"]);
        git(&main, &["commit", "-q", "-m", "base"]);
        let wt = base.join("wt");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                wt.to_str().expect("utf8"),
                "-b",
                "wt",
            ],
        );
        let (top, main_top) = worktree_tops(&wt).expect("linked worktree");
        assert_eq!(top, canon(&wt).expect("wt canonical"));
        assert_eq!(main_top, canon(&main).expect("main canonical"));
        assert_eq!(
            worktree_tops(&main),
            None,
            "the main checkout is not a worktree"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
