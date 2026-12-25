//! One destination written in a way that used to read as ambiguous:
//! `use crate::m::{self, X}` binds the module `m`, and the platform variants
//! of one function (`#[cfg]` in Rust, file suffix or `//go:build` in Go) are
//! one function, not homonyms.

mod common;
use common::{config, fixture};
use std::collections::BTreeMap;

use mcview_graph::{build, Graph};

fn graph(name: &str, language: &str, files: &[(&str, &str)]) -> Graph {
    let dir = fixture(name);
    let mut facts = BTreeMap::new();
    for (path, text) in files {
        let full = dir.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
        if let Some(f) = mcview_extract::extract_for_path(path, text) {
            facts.insert((*path).to_owned(), f);
        }
    }
    let mut cfg = config(Vec::new());
    cfg.root = dir.to_path_buf();
    cfg.language = language.to_owned();
    build(&facts, &cfg)
}

/// `file:line` of every firm destination called `name` from `caller`.
fn firm(g: &Graph, caller: &str, name: &str) -> Vec<String> {
    let from = g.symbols.values().find(|s| s.name == caller).expect("caller").id();
    let mut out: Vec<String> = g
        .strong_edges
        .get(&from)
        .into_iter()
        .flatten()
        .filter_map(|id| g.symbols.get(id))
        .filter(|s| s.name == name)
        .map(|s| format!("{}:{}", s.file, s.line))
        .collect();
    out.sort();
    out
}

const WORKSPACE: (&str, &str) = ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n");
const CRATE: (&str, &str) = (
    "crates/x-y/Cargo.toml",
    "[package]\nname = \"x-y\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
);

#[test]
fn self_inside_a_use_group_binds_the_module() {
    for (i, (import, module)) in [
        ("use crate::route::{self, Mode};", "route"),
        ("use crate::route::{Mode, self};", "route"),
        ("use crate::route::{self};", "route"),
        ("use crate::{route::{self, Mode}};", "route"),
        ("use crate::route::{self as r, Mode};", "r"),
    ]
    .into_iter()
    .enumerate()
    {
        let user = format!("{import}\npub fn caller() {{ {module}::allows(); }}\n");
        let g = graph(
            &format!("self_use_072_{i}"),
            "rust",
            &[
                WORKSPACE,
                CRATE,
                ("crates/x-y/src/lib.rs", "pub mod route;\npub mod role;\npub mod user;\n"),
                ("crates/x-y/src/route.rs", "pub enum Mode { One }\npub fn allows() {}\n"),
                ("crates/x-y/src/role.rs", "pub fn allows() {}\n"),
                ("crates/x-y/src/user.rs", &user),
            ],
        );
        assert_eq!(firm(&g, "caller", "allows"), ["crates/x-y/src/route.rs:2"], "{import}");
    }
}

#[test]
fn cfg_variants_of_a_function_are_one_destination() {
    let g = graph(
        "cfg_variants_072",
        "rust",
        &[
            WORKSPACE,
            CRATE,
            ("crates/x-y/src/lib.rs", "pub mod so;\npub mod far;\n"),
            (
                "crates/x-y/src/so.rs",
                "pub fn near() { gone() }\n#[cfg(unix)]\npub fn gone() {}\n#[cfg(windows)]\npub fn gone() {}\n",
            ),
            ("crates/x-y/src/far.rs", "use crate::so;\npub fn distant() { so::gone() }\n"),
        ],
    );
    let both = ["crates/x-y/src/so.rs:3", "crates/x-y/src/so.rs:5"];
    assert_eq!(firm(&g, "near", "gone"), both);
    assert_eq!(firm(&g, "distant", "gone"), both);
}

#[test]
fn go_platform_files_are_one_destination() {
    let g = graph(
        "go_variants_072",
        "go",
        &[
            ("go.mod", "module mini\n\ngo 1.21\n"),
            ("main.go", "package main\n\nfunc main() { gone() }\n"),
            ("gone_linux.go", "package main\n\nfunc gone() {}\n"),
            ("gone_other.go", "//go:build !linux\n\npackage main\n\nfunc gone() {}\n"),
        ],
    );
    assert_eq!(firm(&g, "main", "gone"), ["gone_linux.go:3", "gone_other.go:5"]);
}

/// Conditions alone prove nothing: equal ones do not exclude each other, and
/// different owners are different functions.
#[test]
fn conditioned_homonyms_that_are_not_variants_stay_ambiguous() {
    let script = |f: &str| format!("//go:build ignore\n\npackage main\n\nfunc {f}() {{ gone() }}\n\nfunc gone() {{}}\n");
    let (one, two) = (script("one"), script("two"));
    let g = graph(
        "go_same_conditions_072",
        "go",
        &[("go.mod", "module mini\n\ngo 1.21\n"), ("a.go", &one), ("b.go", &two)],
    );
    assert!(firm(&g, "one", "gone").is_empty());

    let g = graph(
        "cfg_owners_072",
        "rust",
        &[
            WORKSPACE,
            CRATE,
            (
                "crates/x-y/src/lib.rs",
                "pub struct A;\npub struct B;\nimpl A {\n    #[cfg(unix)]\n    pub fn gone(&self) {}\n}\nimpl B {\n    #[cfg(windows)]\n    pub fn gone(&self) {}\n}\npub fn caller() { make().gone() }\n",
            ),
        ],
    );
    assert!(firm(&g, "caller", "gone").is_empty());
}
