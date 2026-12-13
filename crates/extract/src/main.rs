//! `mcview-extract`: the disposable Rust bridge binary (D-14).
//!
//! Reads a project root (plus an optional `mcview.toml`), emits ONE JSON
//! object on stdout: `relpath → FileFacts` with the field names of the
//! `crates/facts` contract, byte-stable (`BTreeMap` + ordered
//! serialization, pretty with 2 spaces + trailing newline — the same shape
//! as the oracle's `json.dumps(..., sort_keys=True, indent=2) + "\n"`).
//! Deterministic: two runs print byte-identical output.
//!
//! No views, no graph — only per-file facts through the language registry
//! (`extract_for_path`, the Rust row of T-RUST-04R). Errors go to stderr;
//! stdout is only the JSON.
//!
//! puente desechable (D-14); se retira en el corte a Rust.

use mcview_extract::extract_for_path;
use mcview_facts::Config;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn usage() -> ! {
    eprintln!("uso: mcview-extract <root> [ruta-a-mcview.toml]");
    std::process::exit(2);
}

/// `root`-relative path with `/` separators (the contract's `rel`).
fn rel_of(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root)
        .ok()
        .map(|r| r.to_string_lossy().replace('\\', "/"))
}

/// One file's facts in the contract's JSON shape, keys inserted in sorted
/// order so the output does not depend on the map's backing type.
fn facts_json(f: &mcview_facts::FileFacts) -> serde_json::Value {
    let mut o = serde_json::Map::new();
    o.insert(
        "alias".to_owned(),
        serde_json::Value::Object(
            f.alias
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        serde_json::Value::String(v.clone()),
                    )
                })
                .collect(),
        ),
    );
    o.insert(
        "blocks".to_owned(),
        serde_json::Value::Array(
            f.blocks
                .iter()
                .map(|b| {
                    let mut e = serde_json::Map::new();
                    e.insert("label".to_owned(), serde_json::Value::String(b.label.clone()));
                    e.insert("line".to_owned(), serde_json::json!(b.line));
                    e.insert(
                        "name".to_owned(),
                        serde_json::Value::String(b.name.clone()),
                    );
                    e.insert(
                        "skeleton".to_owned(),
                        serde_json::Value::String(b.skeleton.clone()),
                    );
                    e.insert("start".to_owned(), serde_json::json!(b.start));
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "branches".to_owned(),
        serde_json::Value::Array(
            f.branches
                .iter()
                .map(|b| {
                    let mut e = serde_json::Map::new();
                    e.insert("line".to_owned(), serde_json::json!(b.line));
                    e.insert(
                        "mark".to_owned(),
                        serde_json::Value::String(b.mark.clone()),
                    );
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "decorators".to_owned(),
        serde_json::Value::Array(
            f.decorators
                .iter()
                .map(|d| {
                    let mut e = serde_json::Map::new();
                    e.insert(
                        "decorators".to_owned(),
                        serde_json::Value::Array(
                            d.decorators
                                .iter()
                                .map(|s| serde_json::Value::String(s.clone()))
                                .collect(),
                        ),
                    );
                    e.insert("line".to_owned(), serde_json::json!(d.line));
                    e.insert(
                        "name".to_owned(),
                        serde_json::Value::String(d.name.clone()),
                    );
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "locales".to_owned(),
        serde_json::Value::Array(
            f.locales
                .iter()
                .map(|l| {
                    let mut e = serde_json::Map::new();
                    e.insert("line".to_owned(), serde_json::json!(l.line));
                    e.insert(
                        "name".to_owned(),
                        serde_json::Value::String(l.name.clone()),
                    );
                    e.insert(
                        "names".to_owned(),
                        serde_json::Value::Array(
                            l.names
                                .iter()
                                .map(|s| serde_json::Value::String(s.clone()))
                                .collect(),
                        ),
                    );
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "ref_sites".to_owned(),
        serde_json::Value::Array(
            f.ref_sites
                .iter()
                .map(|r| {
                    let mut e = serde_json::Map::new();
                    e.insert("fuerza".to_owned(), serde_json::json!(r.fuerza));
                    e.insert("lexico".to_owned(), serde_json::json!(r.lexico));
                    e.insert("line".to_owned(), serde_json::json!(r.line));
                    e.insert(
                        "name".to_owned(),
                        serde_json::Value::String(r.name.clone()),
                    );
                    e.insert(
                        "path".to_owned(),
                        serde_json::Value::String(r.path.clone()),
                    );
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "skeletons".to_owned(),
        serde_json::Value::Array(
            f.skeletons
                .iter()
                .map(|s| {
                    let mut e = serde_json::Map::new();
                    e.insert("line".to_owned(), serde_json::json!(s.line));
                    e.insert(
                        "name".to_owned(),
                        serde_json::Value::String(s.name.clone()),
                    );
                    e.insert(
                        "skeleton".to_owned(),
                        match &s.skeleton {
                            Some(x) => serde_json::Value::String(x.clone()),
                            None => serde_json::Value::Null,
                        },
                    );
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "symbols".to_owned(),
        serde_json::Value::Array(
            f.symbols
                .iter()
                .map(|s| {
                    let mut e = serde_json::Map::new();
                    e.insert("end".to_owned(), serde_json::json!(s.end));
                    e.insert(
                        "kind".to_owned(),
                        serde_json::Value::String(s.kind.clone()),
                    );
                    e.insert("line".to_owned(), serde_json::json!(s.line));
                    e.insert(
                        "module".to_owned(),
                        serde_json::Value::String(s.module.clone()),
                    );
                    e.insert(
                        "name".to_owned(),
                        serde_json::Value::String(s.name.clone()),
                    );
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    serde_json::Value::Object(o)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 || args.len() > 3 {
        usage();
    }
    let root = PathBuf::from(&args[1]);
    if !root.is_dir() {
        eprintln!(
            "mcview-extract: la raíz no existe o no es un directorio: {}",
            root.display()
        );
        std::process::exit(1);
    }

    // Exclusions when a config comes along; without one, every `.rs` under
    // the root except `target/`. `target/` never holds sources (build
    // output), so it is skipped in both modes.
    let mut ignored: BTreeMap<String, ()> = BTreeMap::new();
    let mut patterns: Vec<regex::Regex> = Vec::new();
    if args.len() == 3 {
        let cfg_path = Path::new(&args[2]);
        let cfg = Config::load(cfg_path).unwrap_or_else(|e| {
            eprintln!("mcview-extract: no se pudo leer la config: {e}");
            std::process::exit(1);
        });
        for d in &cfg.ignored_dirs {
            ignored.insert(d.clone(), ());
        }
        for p in &cfg.excluded_patterns {
            match regex::Regex::new(p) {
                Ok(rx) => patterns.push(rx),
                // Fail-open with a warning, never silent: an invalid pattern
                // excludes nothing. (`regex` is not Python `re`; exotic
                // constructs may differ — simple path patterns behave the same.)
                Err(e) => eprintln!(
                    "mcview-extract: aviso: patrón inválido {p:?}, se ignora ({e})"
                ),
            }
        }
    }
    ignored.insert("target".to_owned(), ());

    // Recursive walk, dirs pruned on the way down. Sorted visits so stderr
    // warnings (if any) are deterministic too; the JSON is a BTreeMap anyway.
    let mut pending = vec![root.clone()];
    let mut out: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    while let Some(dir) = pending.pop() {
        let mut entries: Vec<PathBuf> = Vec::new();
        let Ok(rd) = std::fs::read_dir(&dir) else {
            eprintln!("mcview-extract: aviso: no se pudo leer {}", dir.display());
            continue;
        };
        for e in rd.flatten() {
            entries.push(e.path());
        }
        entries.sort();
        for path in entries.into_iter().rev() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if path.is_dir() {
                if !ignored.contains_key(&name) {
                    pending.push(path);
                }
                continue;
            }
            let Some(rel) = rel_of(&root, &path) else {
                continue;
            };
            if !rel.ends_with(".rs") {
                continue;
            }
            if patterns.iter().any(|rx| rx.is_match(&rel)) {
                continue;
            }
            let Ok(src) = std::fs::read_to_string(&path) else {
                eprintln!("mcview-extract: aviso: no se pudo leer {rel}, se omite");
                continue;
            };
            // Through the registry (the Rust row): zero graph/view logic here.
            if let Some(facts) = extract_for_path(&rel, &src) {
                out.insert(rel, facts_json(&facts));
            }
        }
    }

    let mut text = serde_json::to_string_pretty(&out).unwrap_or_else(|e| {
        eprintln!("mcview-extract: no se pudo serializar: {e}");
        std::process::exit(1);
    });
    text.push('\n');
    print!("{text}");
}
