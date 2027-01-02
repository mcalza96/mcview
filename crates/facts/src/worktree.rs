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

/// `git -C dir`, the only way this product starts git, so every query reads
/// a project the same way. A folder that only looks like a git directory is
/// not a repository: git refuses, and the caller goes on as without git. The
/// git of the last years does that with `safe.bareRepository`; older ones
/// ignore it, so the folder is looked for here too. `core.fsmonitor` goes
/// empty, not `false`: git before 2.36 takes the value as a name.
pub fn git_in(dir: &Path) -> Command {
    let mut git = Command::new("git");
    git.args([
        "-c",
        "safe.bareRepository=explicit",
        "-c",
        "core.fsmonitor=",
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "log.showSignature=false",
        "-C",
    ]);
    git.arg(dir);
    // A relative `GIT_DIR` (git sets one for its hooks) is read from `dir`.
    let chosen = std::env::var_os("GIT_DIR").is_some_and(|d| Path::new(&d).is_absolute());
    if !chosen && in_a_lookalike(dir) {
        git.env("GIT_DIR", "/dev/null");
    }
    git
}

/// Going up from `dir` as git does: is there a folder laid out like a git
/// directory before any `.git`?
fn in_a_lookalike(dir: &Path) -> bool {
    let Ok(real) = std::fs::canonicalize(dir) else { return false };
    let has = |d: &Path, name: &str| d.join(name).symlink_metadata().is_ok();
    for d in real.ancestors() {
        if has(d, ".git") {
            return false;
        }
        // `commondir` is how a linked worktree's git directory says that
        // the other two are elsewhere.
        let complete = has(d, "refs") && has(d, "objects");
        if has(d, "HEAD") && (complete || has(d, "commondir")) {
            return true;
        }
    }
    false
}

/// For a linked git worktree: its top folder and the main checkout's, both
/// canonical. `None` outside git or in the main checkout itself. A
/// submodule is not a linked worktree (its common dir is not `.git`), so
/// it stays `None` too.
pub fn worktree_tops(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let out = git_in(dir)
        .args(["rev-parse", "--show-toplevel", "--git-common-dir"])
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
    ls_files(root, &["--cached"]).unwrap_or_default()
}

/// The files of `folder` (relative to `root`, with `/`) that git does not
/// ignore, tracked or still to be added, relative to `root`. `None` without a
/// repository or if git fails.
pub fn files_not_ignored(root: &Path, folder: &str) -> Option<BTreeSet<String>> {
    ls_files(root, &["--cached", "--others", "--exclude-standard", "--", folder])
}

/// `git ls-files` from `root`, with `/` on every system; `None` if git fails.
fn ls_files(root: &Path, args: &[&str]) -> Option<BTreeSet<String>> {
    let out = git_in(root)
        .args(["--literal-pathspecs", "ls-files", "-z"])
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    Some(
        out.stdout
            .split(|b| *b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).replace('\\', "/"))
            .collect(),
    )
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

    /// A project may carry a folder with the layout of a git directory
    /// (fixtures do): its index never passes for the project's.
    #[test]
    fn a_folder_laid_out_like_a_git_directory_is_not_the_repository() {
        let tmp = crate::tmp_test::fixture("looks-like-git");
        let base = tmp.path().to_path_buf();
        let (other, outer) = (base.join("other"), base.join("outer"));
        let inner = outer.join("lib");
        for d in [&other, &inner] {
            std::fs::create_dir_all(d).unwrap();
        }
        git(&other, &["init", "-q"]);
        std::fs::write(other.join("elsewhere.py"), "x = 1\n").unwrap();
        git(&other, &["add", "."]);
        git(&outer, &["init", "-q"]);
        std::fs::write(inner.join("mine.py"), "y = 1\n").unwrap();
        git(&outer, &["add", "."]);
        for name in ["HEAD", "config", "index"] {
            std::fs::copy(other.join(".git").join(name), inner.join(name)).unwrap();
        }
        for name in ["objects", "refs"] {
            std::fs::create_dir_all(inner.join(name)).unwrap();
        }
        let seen = tracked_files(&inner);
        assert!(seen.is_empty(), "{seen:?}");
        // The same with a git that does not know the setting.
        let old = ["-c", "safe.bareRepository=all", "ls-files"];
        let out = git_in(&inner).args(old).output().expect("git");
        assert!(!out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        // `HEAD` and `refs` alone are two names like any other.
        std::fs::rename(inner.join("objects"), base.join("objects")).unwrap();
        assert_eq!(tracked_files(&inner).into_iter().collect::<Vec<_>>(), ["mine.py"]);
        std::fs::write(inner.join("commondir"), "../../other/.git\n").unwrap();
        let out = git_in(&inner).args(old).output().expect("git");
        assert!(!out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        let top = tracked_files(&outer);
        assert!(top.contains("lib/mine.py"), "{top:?}");
    }

    /// What the repository's own config says about these does not count.
    #[test]
    fn the_settings_of_git_in_win_over_the_repository() {
        let tmp = crate::tmp_test::fixture("git-settings");
        let dir = tmp.path();
        git(dir, &["init", "-q"]);
        for (key, value) in [
            ("core.fsmonitor", ""),
            ("core.hooksPath", "/dev/null"),
            ("log.showSignature", "false"),
        ] {
            git(dir, &["config", key, "true"]);
            let out = git_in(dir).args(["config", key]).output().expect("git");
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), value, "{key}");
        }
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
