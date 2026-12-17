//! Parity tests for `seams` against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test seams_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! Byte-stability is checked by running it twice and diffing the sha256
//! sums (see the T-RUST-05E report).
//!
//! Ordering note: counts and catalogs compare EXACTLY (loc lists keep the
//! export order). `join`, `crossings` and `search` compare after a
//! canonical sort: Python's stable sort over insertion-ordered dicts only
//! pins the primary keys (`not exacto`, `-usos`), which this port keeps;
//! the full bridge/crossing SETS must be equal.

use mcview_views::{
    crossings, detect, join, reachability, scan_mentions, search, workspace_catalogs, Bridge,
    Catalog, Crossings, ProjectInput, ReachRow, DEFAULT_TOPE_BYTES,
};
use mcview_golden::Golden;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    std::fs::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .expect("repo root canonicalizes")
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/seams")
}

#[derive(Deserialize, Serialize)]
struct RepoGolden {
    meta: RepoMeta,
    input: ProjectInput,
    expected: Catalog,
}

#[derive(Deserialize, Serialize, PartialEq, Debug)]
struct RepoMeta {
    files: usize,
    decorator_calls: usize,
    attr_calls: usize,
    string_constants: usize,
    route_prefixes: usize,
}

#[derive(Deserialize, Serialize)]
struct SyntheticGolden {
    projects: BTreeMap<String, SyntheticProject>,
    join_expected: Vec<Bridge>,
    crossings_expected: Crossings,
    search_expected: BTreeMap<String, Vec<(String, String, Vec<String>)>>,
    mentions_expected: BTreeMap<String, BTreeSet<String>>,
    reachability_expected: Vec<ReachRow>,
    workspace_expected: WorkspaceExpected,
}

#[derive(Deserialize, Serialize)]
struct SyntheticProject {
    input: ProjectInput,
    #[serde(default)]
    expected: Option<Catalog>,
}

#[derive(Deserialize, Serialize)]
struct WorkspaceExpected {
    all: Vec<String>,
    except_backend: Vec<String>,
}

fn load<T: for<'de> Deserialize<'de> + Serialize>(name: &str) -> Golden<T> {
    Golden::open(golden_dir().join(name))
}

fn synthetic() -> Golden<SyntheticGolden> {
    load("synthetic.json")
}

fn catalogs(g: &mut Golden<SyntheticGolden>) -> BTreeMap<String, Catalog> {
    let mut out = BTreeMap::new();
    let names: Vec<String> = g.value().projects.keys().cloned().collect();
    for name in names {
        let input = g.value().projects[&name].input.clone();
        if g.value().projects[&name].expected.is_none() {
            continue;
        }
        let mine = detect(&input);
        g.check(
            |g| g.projects.get_mut(&name).unwrap().expected.as_mut().unwrap(),
            mine.clone(),
            &format!("detect({name}) vs oracle"),
        );
        out.insert(name, mine);
    }
    out
}

fn bridge_key(b: &Bridge) -> (String, String, String, String, String, bool, Option<bool>) {
    (
        b.kind.clone(),
        b.literal.clone(),
        b.from.clone().unwrap_or_default(),
        b.to.clone().unwrap_or_default(),
        b.contra.clone().unwrap_or_default(),
        b.exacto,
        b.in_product,
    )
}

#[test]
fn repo_detect_is_the_documented_empty_catalog() {
    let mut g: Golden<RepoGolden> = load("repo.json");
    // This repository declares no [seams]: the oracle output is empty, and
    // the meta counts are what its scan would have walked (sobre el corpus
    // congelado de T-RUST-03C, no sobre el árbol vivo).
    assert_eq!(
        g.value().meta,
        RepoMeta {
            files: 61,
            decorator_calls: 0,
            attr_calls: 3044,
            string_constants: 7034,
            route_prefixes: 0,
        },
        "repo scan counts (regenerate the golden with the oracle script)"
    );
    let mine = detect(&g.value().input);
    g.check(|g| &mut g.expected, mine, "Rust detect over the repo input");
    assert!(!g.value().expected.declarado, "mcview.toml declares no [seams]");
    assert!(
        g.value().expected.exports.is_empty()
            && g.value().expected.touches.is_empty()
            && g.value().expected.consumes.is_empty(),
        "empty catalog"
    );
}

#[test]
fn synthetic_detect_matches_oracle_exactly() {
    let mut g = synthetic();
    let cats = catalogs(&mut g);
    let backend = &cats["backend"];
    let frontend = &cats["frontend"];

    // At least one bridge of each declared class is exercised below; here
    // the catalog-level witnesses:
    assert_eq!(
        backend.exports["path"]["/api/v1/ingestion/internal/{id}/reingest"],
        vec!["routes/ops.py:22"],
        "full mounted path (prefix chain reconstructed by the oracle)"
    );
    assert_eq!(
        frontend.exports["path"]["/api/grants"],
        vec!["app/api/grants/route.ts:1"],
        "App Router convention export"
    );
    assert!(
        backend
            .in_product
            .contains(&("path".to_string(), "/api/grants".to_string())),
        "product consumption is marked: {:?}",
        backend.in_product
    );
    assert!(
        !backend
            .in_product
            .contains(&("path".to_string(), "/api/status".to_string())),
        "tests-only consumption is not in_product"
    );
    assert!(
        !backend
            .in_product
            .contains(&("tool".to_string(), "frontend__render".to_string())),
        "tests-only tool consumption is not in_product"
    );

    // Literal with no counterpart stays in the catalog but joins nothing
    // (asserted in the join test).
    assert!(frontend.consumes["path"].contains_key("/api/v1/unknown/thing"));
    assert!(backend.exports["tool"].contains_key("retrieval__summarize"));
    assert!(backend.exports["tool"].contains_key("ghost__tool"));
}

#[test]
fn synthetic_join_and_crossings_match_oracle() {
    let mut g = synthetic();
    let cats = catalogs(&mut g);

    let mut mine = join(&cats);
    // Primary sort keys are Python's: (not exacto, -usos).
    assert!(
        mine.windows(2)
            .all(|w| (!w[0].exacto, std::cmp::Reverse(w[0].usos))
                <= (!w[1].exacto, std::cmp::Reverse(w[1].usos))),
        "bridges keep the (not exacto, -usos) order"
    );
    mine.sort_by_key(bridge_key);
    let mut expected = g.value().join_expected.clone();
    expected.sort_by_key(bridge_key);
    g.check_against(
        |g| &mut g.join_expected,
        &expected,
        mine,
        "bridge sets vs oracle",
    );

    // One bridge of each class the fixture declares.
    let has_exact_tool = expected
        .iter()
        .any(|b| b.exacto && b.kind == "tool" && !b.recurso());
    let has_exact_path = expected.iter().any(|b| b.exacto && b.kind == "path");
    let has_shared = expected.iter().any(|b| b.recurso() && b.kind == "table")
        && expected.iter().any(|b| b.recurso() && b.kind == "rpc");
    let has_test_only = expected.iter().any(|b| b.in_product == Some(false));
    assert!(
        has_exact_tool && has_exact_path && has_shared && has_test_only,
        "fixture declares exact tool/path, shared table+rpc, test-only bridges"
    );
    assert!(
        !expected.iter().any(|b| b.literal.contains("summarize")
            || b.literal.contains("ghost")
            || b.literal.contains("unknown")),
        "literals without counterpart produce no bridge"
    );

    let files: BTreeSet<String> = ["api.py", "routes/ops.py", "worker.py"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let others: BTreeMap<String, Catalog> = [("frontend".to_string(), cats["frontend"].clone())]
        .into_iter()
        .collect();
    let mut mine_c = crossings(&cats["backend"], &files, &others);
    let mut exp_c = g.value().crossings_expected.clone();
    for v in [
        &mut mine_c.sale,
        &mut mine_c.entra,
        &mut exp_c.sale,
        &mut exp_c.entra,
    ] {
        v.sort_by(|a, b| (&a.kind, &a.literal, &a.project).cmp(&(&b.kind, &b.literal, &b.project)));
    }
    g.check_against(
        |g| &mut g.crossings_expected,
        &exp_c,
        mine_c.clone(),
        "crossings exact (both projects of the fixture)",
    );
    assert_eq!(exp_c, mine_c, "crossings exact (both projects of the fixture)");
    assert_eq!(mine_c.sale.len(), 1, "one sale: /api/grants");
    assert_eq!(mine_c.entra.len(), 2, "tool + path enter from the frontend");
}

trait Recurso {
    fn recurso(&self) -> bool;
}
impl Recurso for Bridge {
    fn recurso(&self) -> bool {
        self.recurso == Some(true)
    }
}

#[test]
fn synthetic_workspace_catalogs_selection_matches_oracle() {
    let mut g = synthetic();
    let inputs: BTreeMap<String, ProjectInput> = g
        .value()
        .projects
        .iter()
        .map(|(name, p)| (name.clone(), p.input.clone()))
        .collect();

    let all = workspace_catalogs(&inputs, None);
    let names: Vec<String> = all.keys().cloned().collect();
    g.check(
        |g| &mut g.workspace_expected.all,
        names,
        "declared projects only",
    );
    for (name, cat) in &all {
        assert_eq!(
            cat,
            g.value().projects[name].expected.as_ref().unwrap(),
            "workspace catalog {name}"
        );
    }

    let except = workspace_catalogs(&inputs, Some("backend"));
    let names: Vec<String> = except.keys().cloned().collect();
    g.check(
        |g| &mut g.workspace_expected.except_backend,
        names,
        "excepto excludes by cfg name",
    );
}

#[test]
fn synthetic_search_matches_oracle() {
    let mut g = synthetic();
    let cats = catalogs(&mut g);
    let probes: Vec<String> = g.value().search_expected.keys().cloned().collect();
    for probe in probes {
        let (proj, term) = probe.split_once('|').expect("probe is proj|term");
        let mut mine = search(&cats[proj], term);
        mine.sort();
        g.check(
            |g| g.search_expected.get_mut(&probe).unwrap(),
            mine,
            &format!("search {probe}"),
        );
    }
}

#[test]
fn synthetic_mentions_and_reachability_match_oracle() {
    let mut g = synthetic();
    let cats = catalogs(&mut g);
    let backend = cats["backend"].clone();

    let root = repo_root();
    let dirs: Vec<String> = ["backend", "frontend"]
        .iter()
        .map(|d| {
            root.join("crates/views/tests/golden/seams/synthetic")
                .join(d)
                .display()
                .to_string()
        })
        .collect();
    let lits: Vec<String> = backend.exports["tool"].keys().cloned().collect();
    let raw = scan_mentions(&lits, &dirs, &[], DEFAULT_TOPE_BYTES);
    // Oracle mentions are repo-relative; strip the repo prefix here.
    let prefix = format!("{}/", root.display());
    let prefix = if cfg!(windows) { prefix.replace('\\', "/") } else { prefix };
    let mut mine: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (lit, paths) in &raw {
        let normalized: BTreeSet<String> = paths
            .iter()
            .map(|p| {
                let rel = p
                    .strip_prefix(&prefix)
                    .unwrap_or_else(|| panic!("mention path {p} lacks the repo prefix"));
                // T-RUST-14C (D-18): el fixture sintético va en disco como
                // `.py.txt`; el golden nombra la ruta `.py` declarada.
                match rel.strip_suffix(".py.txt") {
                    Some(stem) => format!("{stem}.py"),
                    None => rel.to_string(),
                }
            })
            .collect();
        mine.insert(lit.clone(), normalized);
    }
    g.check(
        |g| &mut g.mentions_expected,
        mine,
        "scan_mentions over the fixture dirs",
    );

    let rows = reachability(
        &backend,
        &g.value().mentions_expected,
        &["docs/".to_string(), "tests/".to_string()],
        &["tool".to_string()],
        &["page.ts".to_string()],
    );
    g.check(
        |g| &mut g.reachability_expected,
        rows,
        "reachability rows vs oracle",
    );
}

#[test]
fn reachability_status_branches() {
    let mut cat = Catalog::default();
    cat.declarado = true;
    for (lit, loc) in [
        ("live_tool", "a.py:1"),
        ("inert_tool", "b.py:2"),
        ("orphan_tool", "c.py:3"),
    ] {
        cat.exports
            .entry("tool".to_string())
            .or_default()
            .insert(lit.to_string(), vec![loc.to_string()]);
    }
    let mentions: BTreeMap<String, BTreeSet<String>> = [
        ("live_tool", BTreeSet::from(["src/main.py".to_string()])),
        ("inert_tool", BTreeSet::from(["docs/guide.md".to_string()])),
        ("orphan_tool", BTreeSet::new()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();

    let rows = reachability(
        &cat,
        &mentions,
        &["docs/".to_string()],
        &["tool".to_string()],
        &[],
    );
    let by_lit: BTreeMap<&str, &str> = rows
        .iter()
        .map(|r| (r.literal.as_str(), r.status.as_str()))
        .collect();
    assert_eq!(by_lit["live_tool"], "REACHABLE");
    assert_eq!(by_lit["inert_tool"], "INERT_ONLY");
    assert_eq!(by_lit["orphan_tool"], "ORPHAN");
    assert_eq!(rows[0].status, "ORPHAN", "status order: ORPHAN first");
    assert_eq!(rows[2].status, "REACHABLE");

    // Selectors win over inert: only the selector artifact counts.
    let rows = reachability(
        &cat,
        &mentions,
        &[],
        &["tool".to_string()],
        &["main.py".to_string()],
    );
    let by_lit: BTreeMap<&str, &str> = rows
        .iter()
        .map(|r| (r.literal.as_str(), r.status.as_str()))
        .collect();
    assert_eq!(
        by_lit["live_tool"], "REACHABLE",
        "mentioned in the selector artifact"
    );
    assert_eq!(
        by_lit["inert_tool"], "INERT_ONLY",
        "mentioned only outside selectors"
    );
}

#[test]
fn consume_tool_patterns_anchor_at_the_start() {
    // Python re.match anchors at the start: a pattern must not match
    // mid-string. (Unit-level: the predicate is the port's, expected
    // values traced from seams.detect.)
    let input: ProjectInput = serde_json::from_value(serde_json::json!({
        "name": "p", "language": "python",
        "seams": {"consumes_tool": ["retrieval__[a-z_]+"]},
        "py": {
            "decorators": [], "calls": [], "route_prefixes": [],
            "is_product": {"api.py": true},
            "strings": [
                {"file": "api.py", "line": 1, "value": "xretrieval__query"},
                {"file": "api.py", "line": 2, "value": "retrieval__query"},
                {"file": "api.py", "line": 3, "value": "retrieval__query_plus"},
            ]
        },
        "ts": {"files": []}
    }))
    .expect("input deserializes");
    let cat = detect(&input);
    let tool: Vec<&String> = cat
        .consumes
        .get("tool")
        .map(|m| m.keys().collect())
        .unwrap_or_default();
    assert_eq!(
        tool,
        vec!["retrieval__query", "retrieval__query_plus"],
        "anchored pattern matches only at the start (suffix after the match is fine)"
    );
}
