//! T-RUST-04R acceptance (b): run the Rust extractor over the repo's own
//! `crates/` (no `target/`, no `vendor/`) in one command and report
//! symbol totals by `kind`, total `ref_sites`, and the orphan list —
//! symbols with no incoming `ref_site` of the same name in this run.
//! Output is fully sorted (paths, then line, then name); the run is
//! repeated once in-process and the whole summary must match byte for
//! byte before anything is printed as final.
//!
//! `cargo run -p mcview-extract --example rust_workspace`

use mcview_extract::extract_file;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn collect(dir: &Path, root: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if name != "target" && name != "vendor" {
                collect(&p, root, out);
            }
        } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
            out.push(
                p.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

fn summary(root: &Path) -> String {
    let mut files = Vec::new();
    collect(&root.join("crates"), root, &mut files);
    files.sort();

    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut totals = [0usize; 5]; // symbols, locales, branches, ref_sites, decorators
    let mut referenced: BTreeSet<String> = BTreeSet::new();
    let mut all_facts: Vec<(String, mcview_extract::FileFacts)> = Vec::new();
    for rel in &files {
        let src =
            std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"));
        let facts = extract_file(Path::new(rel), &src).unwrap_or_else(|| panic!("{rel}: no facts"));
        totals[0] += facts.symbols.len();
        totals[1] += facts.locales.len();
        totals[2] += facts.branches.len();
        totals[3] += facts.ref_sites.len();
        totals[4] += facts.decorators.len();
        for s in &facts.symbols {
            *by_kind.entry(s.kind.clone()).or_default() += 1;
        }
        for r in &facts.ref_sites {
            referenced.insert(r.name.clone());
        }
        all_facts.push((rel.clone(), facts));
    }
    let mut orphans: Vec<String> = Vec::new();
    for (rel, facts) in &all_facts {
        for s in &facts.symbols {
            if !referenced.contains(&s.name) {
                orphans.push(format!("{rel}:{} {} {}", s.line, s.kind, s.name));
            }
        }
    }
    orphans.sort();

    let mut out = String::new();
    out.push_str(&format!("files={}\n", files.len()));
    out.push_str(&format!(
        "symbols={} locales={} branches={} ref_sites={} decorators={}\n",
        totals[0], totals[1], totals[2], totals[3], totals[4]
    ));
    for (kind, n) in &by_kind {
        out.push_str(&format!("kind {kind}={n}\n"));
    }
    out.push_str(&format!("orphans={}\n", orphans.len()));
    for o in &orphans {
        out.push_str(&format!("ORPHAN {o}\n"));
    }
    out
}

fn main() {
    let root = repo_root();
    let first = summary(&root);
    let second = summary(&root);
    assert_eq!(first, second, "two runs over crates/ must agree");
    print!("{first}");
    println!("deterministic=true");
}
