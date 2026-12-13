//! Shared plumbing for the gate checks: git index reads, temp dirs and
//! line counting. Everything resolves the file set from `git ls-files`
//! (the index, not the live tree), as the Python checks did.

use std::path::{Path, PathBuf};
use std::process::Command;

/// `git ls-files -z [-- <pattern>]` in `root`; paths as listed by git.
pub fn ls_files(root: &Path, pattern: Option<&str>) -> Result<Vec<String>, String> {
    let mut cmd = Command::new("git");
    cmd.arg("ls-files").arg("-z");
    if let Some(p) = pattern {
        cmd.arg("--").arg(p);
    }
    let out = cmd
        .current_dir(root)
        .output()
        .map_err(|e| format!("`git ls-files` falló en {}: {e}", root.display()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let detalle = format!("{err}{stdout}").trim().to_owned();
        let detalle = if !err.is_empty() {
            err.trim().to_owned()
        } else {
            detalle
        };
        return Err(format!(
            "`git ls-files` falló en {}: {detalle}",
            root.display()
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok(text.split('\0').filter(|s| !s.is_empty()).map(str::to_owned).collect())
}

/// Run a git command in `root`, erroring with the Python checks' wording.
pub fn git_run(root: &Path, args: &[&str]) -> Result<(), String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("`git {}` falló: {e}", args.join(" ")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        return Err(format!("`git {}` falló: {}", args.join(" "), err.trim()));
    }
    Ok(())
}

/// A disposable directory under the system temp dir, removed on drop.
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    pub fn new(prefix: &str) -> Result<TempDir, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "{prefix}-{}-{nanos}-{}",
            std::process::id(),
            nanos
        ));
        std::fs::create_dir_all(&path)
            .map_err(|e| format!("no se pudo crear {}: {e}", path.display()))?;
        Ok(TempDir { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Lines in a file the way iterating a binary file handle counts them:
/// the final unterminated line counts, an empty file is zero, and a
/// missing file (deleted in the tree but still in the index) is zero.
pub fn count_lines(path: &Path) -> usize {
    let Ok(bytes) = std::fs::read(path) else {
        return 0;
    };
    if bytes.is_empty() {
        return 0;
    }
    let newlines = bytes.iter().filter(|&&b| b == b'\n').count();
    if bytes.last() == Some(&b'\n') {
        newlines
    } else {
        newlines + 1
    }
}

/// Process exit code the way Python's `subprocess.returncode` reports it
/// (negative signal number when the child dies by signal, on unix).
pub fn exit_code(status: std::process::ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return -sig;
        }
    }
    -1
}
