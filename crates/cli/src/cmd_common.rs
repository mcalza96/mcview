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

/// T-RUST-19FI (since 0.7.0): `NO_DIRECT_USE` se acepta donde se aceptan
/// los niveles, pero NO es un nivel: no entra en `ORDEN`, en el censo de
/// `mcview_status` sin nivel ni en `levels` del grafo. Es una consulta
/// (qué funciones no usa directamente el producto), no un estado.
pub(crate) const CONSULTA: &str = "NO_DIRECT_USE";

pub(crate) const GLOSA: [(&str, &str); 6] = [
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
    (
        "NO_DIRECT_USE",
        "a query, not a liveness level: product functions with no firm direct use from product code — a hypothesis, NOT a deletion order (since 0.7.0)",
    ),
];

/// Campos JSON cuyo valor es una identidad para volver a pedir el dato
/// (`--orient <file>`, `--sequence <symbol>`, un `file:symbol` de
/// superficie): conservan el valor crudo, byte a byte, para que el valor
/// se pueda reutilizar tal cual en la siguiente llamada (T-SEG-01, punto
/// 3). El resto de los strings de una respuesta JSON se muestran con
/// [`mcview_views::display::display_json_value`].
const JSON_IDENTITY_KEYS: &[&str] = &[
    "target",
    "file",
    "files",
    "product_files",
    "other_files",
    "symbol",
    "symbols",
    "name",
    "names",
    "loc",
    "id",
    "ids",
    "entry",
    "dst",
    "starts_at",
    "path",
    "paths",
    "module",
    "modules",
    "candidates",
    "reachable_ids",
    "where",
    "where_",
    "already_in",
    "src",
    "from",
    "to",
    "literal",
    "literales",
    "route",
    "surface",
];

fn json_escape_value(value: &mut serde_json::Value, raw: bool) {
    match value {
        serde_json::Value::String(s) => {
            if !raw {
                *s = mcview_views::display_json_value(s);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                json_escape_value(item, raw);
            }
        }
        serde_json::Value::Object(map) => {
            let mut nuevo = serde_json::Map::with_capacity(map.len());
            for (k, mut v) in std::mem::take(map).into_iter() {
                let clave = mcview_views::display_json_value(&k);
                let crudo = JSON_IDENTITY_KEYS.contains(&k.as_str());
                json_escape_value(&mut v, crudo);
                nuevo.insert(clave, v);
            }
            *map = nuevo;
        }
        _ => {}
    }
}

/// El valor JSON listo para mostrar: identidades crudas (reutilizables),
/// el resto escapado visible en lo que el JSON no escapa solo. Un payload
/// normal no cambia ni un byte. Lo comparten las respuestas MCP y el
/// `--json` de la CLI para que no diverjan.
pub(crate) fn json_for_display(mut value: serde_json::Value) -> serde_json::Value {
    json_escape_value(&mut value, false);
    value
}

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
    format!("{}, {CONSULTA}", ORDEN.join(", "))
}

/// `true` si `--status`/`mcview_status` aceptan el valor: un nivel de
/// `ORDEN` o la consulta `NO_DIRECT_USE` (T-RUST-19FI, since 0.7.0).
pub(crate) fn status_valido(valor: &str) -> bool {
    ORDEN.contains(&valor) || valor == CONSULTA
}

/// T-SEG-04: si la regla de estado dejó un enlace sin seguir, la CLI lo
/// avisa una vez en stderr, en inglés, y sigue sin caché. El `hook`
/// nunca llama esto dentro de su contexto.
pub(crate) fn warn_state_link() {
    if mcview_facts::take_state_link_seen() {
        eprintln!(
            "mcview: warning: a symbolic link inside .mcview is not followed; running without the .mcview cache"
        );
    }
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
        let nombres: Vec<String> = coincidencias.iter().map(|c| mcview_views::display(c)).collect();
        let _ = writeln!(out, "  ambiguous between: {}", nombres.join(", "));
    } else if !modules.is_empty() {
        let nombres: Vec<String> = modules.iter().map(|c| mcview_views::display(c)).collect();
        let _ = writeln!(out, "  declared modules: {}", nombres.join(", "));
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
