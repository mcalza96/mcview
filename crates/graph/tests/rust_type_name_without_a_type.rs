//! A Rust path may name something that is only known as a function: the type
//! of that name comes from a macro. The graph is built without that type.

use std::collections::BTreeMap;

use mcview_extract::extract_rust_for_path;
use mcview_facts::{Config, FileFacts};
use mcview_graph::build;

mod common;
use common::*;

const MAIN: &str = "mod make;\n\
make::kind!(Basket);\n\
#[allow(non_snake_case)]\n\
fn Basket() -> u32 { 1 }\n\
impl Basket {\n    \
    fn open() -> Basket { Basket {} }\n    \
    fn close(&self) {}\n\
}\n\
fn main() { Basket::open().close(); }\n";

#[test]
fn a_function_with_the_name_of_an_unseen_type_does_not_stop_the_graph() {
    let mut c: Config = config(vec![("bin", vec!["src/main.rs:main".to_owned()])]);
    c.language = "rust".to_owned();
    let facts: FileFacts = extract_rust_for_path("src/main.rs", MAIN).expect("it parses");
    let g = build(&BTreeMap::from([("src/main.rs".to_owned(), facts)]), &c);
    let id = |name: &str| {
        let s = g.symbols.values().find(|s| s.name == name);
        s.unwrap_or_else(|| panic!("{name} is missing")).id()
    };
    assert_eq!(g.symbols[&id("Basket")].kind, "function");
    let firm = g.strong_edges.get(&id("main")).cloned().unwrap_or_default();
    for method in ["open", "close"] {
        assert!(firm.contains(&id(method)), "{method}: {firm:?}");
    }
}
