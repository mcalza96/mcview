use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(crate) const ORDEN: [&str; 5] = [
    "ALIVE_PRODUCT",
    "ALIVE_PRODUCT_WEAK",
    "ALIVE_NOT_PRODUCT",
    "ALIVE_BY_NESTING",
    "DEAD_CANDIDATE",
];

pub(crate) const GLOSA: [(&str, &str); 5] = [
    (
        "ALIVE_PRODUCT",
        "reachable from a real root, by an unambiguous name",
    ),
    (
        "ALIVE_PRODUCT_WEAK",
        "reachable ONLY via an ambiguous name (homonyms)",
    ),
    (
        "ALIVE_NOT_PRODUCT",
        "reachable, but never from a product root",
    ),
    (
        "ALIVE_BY_NESTING",
        "alive only through nesting (its own, or its only caller's)",
    ),
    (
        "DEAD_CANDIDATE",
        "unreachable from every root — a hypothesis, NOT a deletion order",
    ),
];

pub(crate) fn glosa(status: &str) -> &str {
    GLOSA
        .iter()
        .find(|(k, _)| *k == status)
        .map(|(_, g)| *g)
        .unwrap_or("")
}

/// T-RUST-19DS: los estados que `--status` (y `mcview_status`) aceptan,
/// en una sola línea para los mensajes de error. `ORDEN` es la única
/// fuente: un nombre que no está ahí es un error, nunca un nivel vacío.
///
/// La comparación es exacta y sensible a mayúsculas: `dead_candidate` NO
/// se acepta, y no hay alias (`dead` no es `DEAD_CANDIDATE`).
pub(crate) fn estados_validos() -> String {
    ORDEN.join(", ")
}

pub(crate) fn round2(x: f64) -> f64 {
    (x * 100.0).round_ties_even() / 100.0
}

pub(crate) fn print_orient_error(
    out: &mut impl std::io::Write,
    error: &str,
    modules: &[String],
    coincidencias: &[String],
) {
    let _ = writeln!(out, "\n  {error}");
    if !coincidencias.is_empty() {
        let _ = writeln!(out, "  ambiguous between: {}", coincidencias.join(", "));
    } else if !modules.is_empty() {
        let _ = writeln!(out, "  declared modules: {}", modules.join(", "));
    }
    let _ = writeln!(out);
}

pub(crate) fn print_no_modules() {
    println!("\n  \u{26a0} no [modules] in the .toml: grouping by DIRECTORY. Every row below");
    println!("    is a folder, so this measures proximity, not lines of work. Declaring");
    println!("    them by responsibility is what makes this table mean something.");
}

/// `str(float)` de Python para los jaccards de `--exists`: `1.0` no `1`.
pub(crate) fn py_float(v: f64) -> String {
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{s}.0")
    }
}

/// `os.path.dirname(os.path.abspath(cfg))` — the workspace root the
/// weave/route/workshop branches discover configs from.
pub(crate) fn config_dir_abs(cfg_path: &str) -> PathBuf {
    let p = Path::new(cfg_path);
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    abs.parent()
        .map(|d| d.to_path_buf())
        .unwrap_or_else(|| abs.clone())
}

/// Workspace label of a config path (`mcview.toml` → `principal`,
/// `mcview.<label>.toml` → label), as `config.workspace_configs`.
pub(crate) fn config_label(cfg_path: &str) -> String {
    let base = Path::new(cfg_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = base.trim_end_matches(".toml");
    match stem.split_once('.') {
        Some((_, rest)) => rest.to_owned(),
        None => "principal".to_owned(),
    }
}

/// Python slice length for `xs[:limit]` (negative counts from the end).
pub(crate) fn py_slice_len(n: usize, limit: i64) -> usize {
    if limit >= 0 {
        (limit as usize).min(n)
    } else {
        (n as i64 + limit).max(0) as usize
    }
}

/// Python `repr` of a short string (single-quoted unless it contains one).
pub(crate) fn py_repr(s: &str) -> String {
    if !s.contains('\'') {
        format!("'{s}'")
    } else if !s.contains('"') {
        format!("\"{s}\"")
    } else {
        let escaped = s.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{escaped}'")
    }
}

/// Python dict repr for the locks count (`{'PASS': 2}`).
pub(crate) fn py_count_repr(count: &[(String, i64)]) -> String {
    let parts: Vec<String> = count
        .iter()
        .map(|(k, v)| format!("{}: {}", py_repr(k), v))
        .collect();
    format!("{{{}}}", parts.join(", "))
}

/// `git -C dir ARGS` with its trimmed stdout; `None` on any failure.
pub(crate) fn git_capture(dir: &Path, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The git repository `dir` sits in, wherever the command was typed.
pub(crate) fn repo_of(dir: &Path) -> Result<PathBuf, String> {
    git_capture(dir, &["rev-parse", "--show-toplevel"])
        .filter(|top| !top.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| format!("{}: not inside a git repository", dir.display()))
}

/// `git -C repo ARGS` with its raw stdout: bytes, not text, for `-z`
/// listings and paths that are not UTF-8. The error names the command and
/// git's own stderr, never a bare "failed".
pub(crate) fn git_bytes(repo: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("git {}: {e}", args.join(" ")))?;
    if !out.status.success() {
        return Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

/// The entries of a NUL-separated git listing (`-z`), paths as git wrote them.
pub(crate) fn nul_names(raw: Vec<u8>) -> Vec<String> {
    raw.split(|b| *b == 0)
        .filter(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect()
}

/// Project root inside its git repository: the lexical prefix a repo-relative
/// path is stripped of to become project-relative (the graph's `file`), and
/// the scope a git command is limited to.
pub(crate) struct RepoPaths {
    prefix: PathBuf,
    pub(crate) scope: String,
}

impl RepoPaths {
    pub(crate) fn new(root: &Path, repo: &Path) -> Self {
        // Canonicalize both sides: on macOS `/tmp` is a symlink to
        // `/private/tmp` and git reports the physical toplevel.
        let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let prefix = canon(root)
            .strip_prefix(canon(repo))
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let scope = if prefix.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            prefix.to_string_lossy().into_owned()
        };
        RepoPaths { prefix, scope }
    }

    /// Repo-relative → project-relative, `/`-separated; `None` outside.
    pub(crate) fn rel(&self, p: &str) -> Option<String> {
        Path::new(p)
            .strip_prefix(&self.prefix)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/"))
    }
}


/// `{s: level}` with Python's dict order (`ORDEN`): the level sets
/// overlap (a symbol can be both WEAK and BY_NESTING) and the later
/// level wins — BY_NESTING over WEAK. Iterating a `BTreeMap` would
/// invert that (alphabetical puts WEAK last).
pub(crate) fn status_map_from(
    levels: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, String> {
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    for level in ORDEN {
        if let Some(ids) = levels.get(level) {
            for id in ids {
                map.insert(id.clone(), level.to_owned());
            }
        }
    }
    map
}

/// Prefix runtime-proven ids for a weave trace: the main index's ids
/// are unprefixed; over the weave they carry the config's label.
pub(crate) fn weave_obs(proven: &BTreeSet<String>, label: &str) -> BTreeSet<String> {
    proven
        .iter()
        .map(|id| format!("{label}▸{id}"))
        .collect()
}
