//! Parity harness (T2): run the Rust extractor over every `.py` the golden
//! (`crates/facts/tests/golden/facts.json`) exports, compare field by field,
//! print counts, exit 1 on any delta.
//!
//! `cargo run -p mcview-extract --example parity`

use mcview_extract::extract_file;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn walk_py(dir: &Path, root: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if name != "vendor" && name != "target" && name != ".git" {
                walk_py(&p, root, out);
            }
        } else if p.extension().map(|x| x == "py").unwrap_or(false) {
            out.push(
                p.strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
        }
    }
}

fn main() {
    let root = repo_root();
    let golden_text =
        std::fs::read_to_string(root.join("crates/facts/tests/golden/facts.json")).unwrap();
    let golden: BTreeMap<String, mcview_facts::FileFacts> =
        serde_json::from_str(&golden_text).unwrap();

    let mut tot_g = [0usize; 6];
    let mut tot_r = [0usize; 6];
    let mut bad_files = 0usize;

    // T-RUST-12C: los textos salen del corpus congelado del test
    // (`tests/corpus/`), igual que `tests/parity.rs` desde T-RUST-03C.
    let corpus = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    println!("file\tsymbols\tlocales\talias\tbranches\trefs\tdecorators\tstatus");
    for (file, want) in &golden {
        // T-RUST-14C (D-18): el corpus en disco va como `.py.txt`; la
        // clave del golden declara el lenguaje al extractor (ver el test).
        let src = std::fs::read_to_string(corpus.join(format!("{file}.txt")))
            .unwrap_or_else(|e| panic!("read {file}: {e}"));
        let got = extract_file(Path::new(file), &src).expect("registered .py");
        let fields_g = [
            want.symbols.len(),
            want.locales.len(),
            want.alias.len(),
            want.branches.len(),
            want.ref_sites.len(),
            want.decorators.len(),
        ];
        let fields_r = [
            got.symbols.len(),
            got.locales.len(),
            got.alias.len(),
            got.branches.len(),
            got.ref_sites.len(),
            got.decorators.len(),
        ];
        for i in 0..6 {
            tot_g[i] += fields_g[i];
            tot_r[i] += fields_r[i];
        }
        let mut notes: Vec<String> = vec![];
        if got.symbols != want.symbols {
            notes.push(format!(
                "symbols delta: {:?}",
                first_diff_sym(&got.symbols, &want.symbols)
            ));
        }
        if got.locales != want.locales {
            notes.push(format!(
                "locales delta: {:?}",
                first_diff_loc(&got.locales, &want.locales)
            ));
        }
        if got.alias != want.alias {
            notes.push(format!(
                "alias golden_only={:?} rust_only={:?}",
                diff_keys(&want.alias, &got.alias),
                diff_keys(&got.alias, &want.alias)
            ));
        }
        if got.branches != want.branches {
            notes.push(format!(
                "branches delta: {:?}",
                first_diff_br(&got.branches, &want.branches)
            ));
        }
        if got.ref_sites != want.ref_sites {
            notes.push(format!(
                "ref_sites delta: {:?}",
                first_diff_ref(&got.ref_sites, &want.ref_sites)
            ));
        }
        if got.decorators != want.decorators {
            notes.push(format!(
                "decorators delta: {:?}",
                first_diff_dec(&got.decorators, &want.decorators)
            ));
        }
        let status = if notes.is_empty() {
            "OK".to_owned()
        } else {
            bad_files += 1;
            notes.join(" | ")
        };
        println!(
            "{file}\t{}\t{}\t{}\t{}\t{}\t{}\t{status}",
            fields_g[0], fields_g[1], fields_g[2], fields_g[3], fields_g[4], fields_g[5]
        );
    }
    println!(
        "TOTAL golden symbols={} locales={} alias={} branches={} ref_sites={} decorators={}",
        tot_g[0], tot_g[1], tot_g[2], tot_g[3], tot_g[4], tot_g[5]
    );
    println!(
        "TOTAL rust   symbols={} locales={} alias={} branches={} ref_sites={} decorators={}",
        tot_r[0], tot_r[1], tot_r[2], tot_r[3], tot_r[4], tot_r[5]
    );
    println!("files={} mismatched={}", golden.len(), bad_files);

    let mut repo_py = vec![];
    walk_py(&root, &root, &mut repo_py);
    repo_py.sort();
    let uncovered: Vec<&String> = repo_py
        .iter()
        .filter(|f| !golden.contains_key(*f))
        .collect();
    println!(
        "repo .py (sin vendor/target/.git)={} uncovered_by_golden={}",
        repo_py.len(),
        uncovered.len()
    );
    for f in &uncovered {
        println!("UNCOVERED {f}");
    }

    if bad_files > 0 {
        std::process::exit(1);
    }
}

fn diff_keys(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<String> {
    a.iter()
        .filter(|(k, v)| b.get(*k) != Some(*v))
        .map(|(k, v)| format!("{k}->{v}"))
        .collect()
}

fn first_diff_sym(
    got: &[mcview_facts::SymbolFact],
    want: &[mcview_facts::SymbolFact],
) -> Option<String> {
    for i in 0..got.len().max(want.len()) {
        let g = got.get(i);
        let w = want.get(i);
        if g != w {
            return Some(format!(
                "at {i}: rust={g:?} golden={w:?} (lens {}/{})",
                got.len(),
                want.len()
            ));
        }
    }
    None
}

fn first_diff_loc(
    got: &[mcview_facts::LocaleScope],
    want: &[mcview_facts::LocaleScope],
) -> Option<String> {
    for i in 0..got.len().max(want.len()) {
        let g = got.get(i);
        let w = want.get(i);
        if g != w {
            let extra = match (g, w) {
                (Some(g), Some(w)) => {
                    let only_g: Vec<&String> =
                        g.names.iter().filter(|n| !w.names.contains(n)).collect();
                    let only_w: Vec<&String> =
                        w.names.iter().filter(|n| !g.names.contains(n)).collect();
                    format!(" only_rust={only_g:?} only_golden={only_w:?}")
                }
                _ => String::new(),
            };
            return Some(format!("at {i}: rust={g:?} golden={w:?}{extra}"));
        }
    }
    None
}

fn first_diff_br(
    got: &[mcview_facts::BranchMark],
    want: &[mcview_facts::BranchMark],
) -> Option<String> {
    let gm: BTreeMap<u32, &str> = got.iter().map(|b| (b.line, b.mark.as_str())).collect();
    let wm: BTreeMap<u32, &str> = want.iter().map(|b| (b.line, b.mark.as_str())).collect();
    let mut shown = 0;
    let mut parts = vec![];
    for (l, m) in &wm {
        if gm.get(l) != Some(m) {
            parts.push(format!("{l}:golden={m},rust={:?}", gm.get(l)));
            shown += 1;
            if shown >= 5 {
                break;
            }
        }
    }
    for (l, m) in &gm {
        if !wm.contains_key(l) {
            parts.push(format!("{l}:rust_only={m}"));
            shown += 1;
            if shown >= 5 {
                break;
            }
        }
    }
    Some(parts.join(", "))
}

fn first_diff_ref(got: &[mcview_facts::RefSite], want: &[mcview_facts::RefSite]) -> Option<String> {
    for i in 0..got.len().max(want.len()) {
        let g = got.get(i);
        let w = want.get(i);
        if g != w {
            let ctx_g: Vec<String> = got
                .iter()
                .skip(i.saturating_sub(2))
                .take(5)
                .map(|r| format!("{}:{}", r.line, r.name))
                .collect();
            let ctx_w: Vec<String> = want
                .iter()
                .skip(i.saturating_sub(2))
                .take(5)
                .map(|r| format!("{}:{}", r.line, r.name))
                .collect();
            return Some(format!("at {i}: rust={g:?} golden={w:?} rust_ctx={ctx_g:?} golden_ctx={ctx_w:?} (lens {}/{})", got.len(), want.len()));
        }
    }
    None
}

fn first_diff_dec(
    got: &[mcview_facts::DecoratorEntry],
    want: &[mcview_facts::DecoratorEntry],
) -> Option<String> {
    for i in 0..got.len().max(want.len()) {
        let g = got.get(i);
        let w = want.get(i);
        if g != w {
            return Some(format!("at {i}: rust={g:?} golden={w:?}"));
        }
    }
    None
}
