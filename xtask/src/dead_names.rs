//! `check_dead_names` in Rust (T-RUST-14A): a name assigned and never
//! read inside its function is work that does not happen.
//!
//! The Python check walked CPython's `ast`; this port walks the same
//! shape through `mcview-extract`'s `py_ast` translator (built for
//! exactly that parity), so `Assign`/`AnnAssign` targets, `Load` reads
//! and `global`/`nonlocal` escapes mean the same thing on both sides.
//! Plain assignments only, underscore-prefixed names exempt — the
//! deliberately narrow boundary of the original is preserved.

use mcview_extract::py_ast::{Ctx, Kind, PyNode, Translator};
use mcview_extract::python_extract::walk;
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

fn exempt(name: &str) -> bool {
    name.starts_with('_') || name == "self" || name == "cls"
}

fn dead_names(py: &PyNode, label: &str, out: &mut Vec<String>) {
    for fn_node in walk(py) {
        let (fn_name, _) = match &fn_node.kind {
            Kind::Function { name, .. } => (name.clone(), ()),
            _ => continue,
        };
        let subtree = walk(fn_node);
        // Plain assignment only, first line wins (dict setdefault).
        let mut stored: Vec<(String, u32)> = Vec::new();
        let remember = |id: &str, line: u32, stored: &mut Vec<(String, u32)>| {
            if !stored.iter().any(|(n, _)| n == id) {
                stored.push((id.to_owned(), line));
            }
        };
        for n in &subtree {
            match &n.kind {
                Kind::Generic { op } if *op == "Assign" => {
                    let targets = &n.children[..n.children.len().saturating_sub(1)];
                    for t in targets {
                        if let Kind::Name { id, .. } = &t.kind {
                            remember(id, t.line.unwrap_or(0), &mut stored);
                        }
                    }
                }
                Kind::AnnAssign { .. } => {
                    // value present iff a third child (right) exists.
                    if n.children.len() >= 3 {
                        if let Kind::Name { id, .. } = &n.children[0].kind {
                            let line = n.children[0].line.unwrap_or(0);
                            remember(id, line, &mut stored);
                        }
                    }
                }
                _ => {}
            }
        }
        let read: HashSet<String> = subtree
            .iter()
            .filter_map(|n| match &n.kind {
                Kind::Name { id, ctx: Ctx::Load } => Some(id.clone()),
                _ => None,
            })
            .collect();
        let outer: BTreeSet<String> = subtree
            .iter()
            .flat_map(|n| match &n.kind {
                Kind::Global { names } | Kind::Nonlocal { names } => names.clone(),
                _ => Vec::new(),
            })
            .collect();
        stored.sort_by_key(|(_, line)| *line);
        for (name, line) in stored {
            if exempt(&name) || read.contains(&name) || outer.contains(&name) {
                continue;
            }
            out.push(format!(
                "{label}:{line}  `{name}` in {fn_name}(): assigned and never read"
            ));
        }
    }
}

fn py_files(root: &Path) -> Vec<(String, PathBuf)> {
    fn visit(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name == ".git" || name == "target" {
                    continue;
                }
                visit(&p, root, out);
            } else if p.extension().is_some_and(|e| e == "py") {
                if let Ok(rel) = p.strip_prefix(root) {
                    let rel_s = rel.to_string_lossy().replace('\\', "/");
                    if rel_s.contains("__pycache__")
                        || rel_s.starts_with("build/")
                        || rel_s.starts_with("vendor/")
                    {
                        continue;
                    }
                    out.push((rel_s, p));
                }
            }
        }
    }
    let mut out = Vec::new();
    visit(root, root, &mut out);
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// `(exit_code, stdout_lines)` — the gate discards the lines, as it did
/// with the Python subprocess's DEVNULL stdout.
pub fn check(root: &Path) -> (i32, Vec<String>) {
    let mut failures: Vec<String> = Vec::new();
    let mut parser = tree_sitter::Parser::new();
    let lang_ok = parser
        .set_language(&tree_sitter_python::LANGUAGE.into())
        .is_ok();
    for (rel, path) in py_files(root) {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let src = String::from_utf8_lossy(&bytes).into_owned();
        if !lang_ok {
            failures.push(format!("{rel}: does not parse — sin gramática Python"));
            continue;
        }
        let Some(tree) = parser.parse(&src, None) else {
            failures.push(format!("{rel}: does not parse — sin árbol de parseo"));
            continue;
        };
        let ts_root = tree.root_node();
        if ts_root.has_error() {
            failures.push(format!("{rel}: does not parse — error de sintaxis"));
            continue;
        }
        let py = Translator::new(&src).translate_module(ts_root);
        dead_names(&py, &rel, &mut failures);
    }
    let mut lines: Vec<String> = failures.iter().map(|f| format!("  ✗ {f}")).collect();
    if failures.is_empty() {
        lines.push("  ✓ dead names: no value is computed and then dropped".to_owned());
    }
    (if failures.is_empty() { 0 } else { 1 }, lines)
}

#[cfg(test)]
mod tests {
    use super::check;
    use std::io::Write as _;

    #[test]
    fn candado_nombre_asignado_y_no_leido() {
        let dir = crate::util::TempDir::new("mcview-deadnames").unwrap();
        let src = dir.path().join("m.py");
        let mut fh = std::fs::File::create(&src).unwrap();
        fh.write_all(b"def f():\n    x = 1\n    y = 2\n    return x\n").unwrap();
        let (code, lines) = check(dir.path());
        assert_eq!(code, 1);
        assert!(lines.iter().any(|l| l.contains("`y` in f()")), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("`x` in f()")), "{lines:?}");
    }
}
