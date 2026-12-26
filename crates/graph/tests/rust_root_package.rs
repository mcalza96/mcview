//! Names written in a package that lives at the repository root, and receivers
//! written as a value.

mod common;
use common::{config, fixture, Dir};
use std::collections::BTreeMap;

use mcview_extract::extract_rust_for_path;
use mcview_facts::FileFacts;
use mcview_graph::{build, Graph};

fn project(name: &str, files: &[(&str, &str)]) -> (Dir, Graph) {
    let d = fixture(name);
    let mut map: BTreeMap<String, FileFacts> = BTreeMap::new();
    for (p, t) in files {
        let path = d.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, t).unwrap();
        if p.ends_with(".rs") {
            let f = extract_rust_for_path(p, t).unwrap_or_else(|| panic!("{p} parses"));
            map.insert((*p).to_owned(), f);
        }
    }
    let mut cfg = config(vec![("src/main.rs", vec!["main".to_owned()])]);
    cfg.root = d.to_path_buf();
    cfg.language = "rust".to_owned();
    let g = build(&map, &cfg);
    (d, g)
}

fn id(g: &Graph, rel: &str, name: &str) -> String {
    g.symbols
        .values()
        .find(|s| s.file == rel && s.name == name)
        .unwrap_or_else(|| panic!("no symbol {name} in {rel}"))
        .id()
}

fn firm(g: &Graph, from: (&str, &str), to: (&str, &str)) -> bool {
    g.strong_edges
        .get(&id(g, from.0, from.1))
        .is_some_and(|s| s.contains(&id(g, to.0, to.1)))
}

fn linked(g: &Graph, from: (&str, &str), to: (&str, &str)) -> bool {
    g.edges
        .get(&id(g, from.0, from.1))
        .is_some_and(|s| s.contains(&id(g, to.0, to.1)))
}

#[test]
fn a_binary_reaches_the_library_of_its_own_package() {
    let (_d, g) = project(
        "root_pkg_bin",
        &[
            ("Cargo.toml", "[package]\nname = \"tin-lamp\"\n"),
            ("src/main.rs", "fn main() {\n    tin_lamp::main();\n    tin_lamp::glow::warm();\n}\n"),
            ("src/lib.rs", "pub mod glow;\npub fn main() {}\n"),
            ("src/glow.rs", "pub fn warm() {}\n"),
            ("src/bin/other.rs", "fn warm() {}\nfn main() {}\n"),
        ],
    );
    let main = ("src/main.rs", "main");
    assert!(firm(&g, main, ("src/lib.rs", "main")));
    assert!(firm(&g, main, ("src/glow.rs", "warm")));
    assert!(!linked(&g, main, main));
    assert!(!linked(&g, main, ("src/bin/other.rs", "warm")));
}

#[test]
fn the_library_name_wins_over_the_package_name() {
    let (_d, g) = project(
        "root_pkg_lib_name",
        &[
            ("Cargo.toml", "[package]\nname = \"tin-lamp\"\n\n[lib]\nname = \"lamp_core\"\n"),
            ("src/main.rs", "fn main() {\n    lamp_core::start();\n}\nfn start() {}\n"),
            ("src/lib.rs", "pub fn start() {}\n"),
        ],
    );
    let main = ("src/main.rs", "main");
    assert!(firm(&g, main, ("src/lib.rs", "start")));
    assert!(!linked(&g, main, ("src/main.rs", "start")));
}

#[test]
fn a_dependency_of_the_root_package_is_external() {
    let (_d, g) = project(
        "root_pkg_dep",
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"tin-lamp\"\n\n[dependencies]\nwirebox = \"1\"\npantry = \"1\"\n",
            ),
            (
                "src/main.rs",
                "mod coil;\nmod pantry;\nuse crate::pantry::shelve;\nfn main() {\n    wirebox::tighten();\n    shelve();\n}\n",
            ),
            ("src/coil.rs", "pub fn tighten() {}\n"),
            ("src/pantry.rs", "pub fn shelve() {}\n"),
        ],
    );
    let main = ("src/main.rs", "main");
    assert!(!linked(&g, main, ("src/coil.rs", "tighten")));
    // `pantry` is also a dependency, but the project's own module wins.
    assert!(firm(&g, main, ("src/pantry.rs", "shelve")));
}

#[test]
fn a_package_next_to_the_root_one_is_not_external() {
    let (_d, g) = project(
        "root_pkg_sibling",
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"tin-lamp\"\n\n[dependencies]\ntin-wick = { version = \"1\", path = \"wick\" }\n",
            ),
            ("src/lib.rs", "pub use tin_wick::trim;\npub fn glow() {\n    tin_wick::trim();\n}\n"),
            ("src/main.rs", "fn main() {\n    tin_lamp::trim();\n}\nfn trim() {}\n"),
            ("wick/src/lib.rs", "pub fn trim() {}\n"),
        ],
    );
    let trim = ("wick/src/lib.rs", "trim");
    assert!(linked(&g, ("src/lib.rs", "glow"), trim));
    // The library re-exports it: the binary's own `trim` is not it.
    assert!(linked(&g, ("src/main.rs", "main"), trim));
    assert!(!linked(&g, ("src/main.rs", "main"), ("src/main.rs", "trim")));
}

#[test]
fn a_receiver_written_as_a_value_goes_to_its_own_type() {
    let (_d, g) = project(
        "unit_receiver",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n"),
            ("crates/depot/Cargo.toml", "[package]\nname = \"depot\"\n"),
            (
                "crates/depot/src/lib.rs",
                "pub struct Crane;\nimpl Crane {\n    pub fn lift(&self) {}\n}\npub enum Gear { Low, High }\nimpl Gear {\n    pub fn shift(&self) {}\n}\n",
            ),
            (
                "crates/yard/Cargo.toml",
                "[package]\nname = \"yard\"\n\n[dependencies]\ndepot = { path = \"../depot\" }\n",
            ),
            (
                "crates/yard/src/lib.rs",
                "pub struct Winch;\nimpl Winch {\n    pub fn lift(&self) {\n        depot::Crane.lift()\n    }\n    pub fn shift(&self) {\n        depot::Gear::High.shift()\n    }\n}\n",
            ),
        ],
    );
    let (yard, depot) = ("crates/yard/src/lib.rs", "crates/depot/src/lib.rs");
    assert!(firm(&g, (yard, "lift"), (depot, "lift")));
    assert!(!linked(&g, (yard, "lift"), (yard, "lift")));
    assert!(firm(&g, (yard, "shift"), (depot, "shift")));
    assert!(!linked(&g, (yard, "shift"), (yard, "shift")));
}
