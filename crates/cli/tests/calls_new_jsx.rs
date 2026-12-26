//! `--calls` lists `new C()` and `<C/>` as calls, and a member of a module
//! re-exported whole (`export * as X`) belongs to that module only.

mod common;
use common::*;
use serde_json::Value;
use std::process::{Command, Stdio};

fn project(name: &str) -> Dir {
    let d = fixture(name);
    for (p, t) in [
        ("package.json", "{\"name\":\"fx\",\"version\":\"1.0.0\"}"),
        ("tsconfig.json", "{\"compilerOptions\":{\"jsx\":\"react-jsx\"}}"),
        ("src/lib.tsx", "export class Box { x = 1; }\nexport function Button() { return <div />; }\n"),
        ("src/menu.ts", "export { Button as Item } from './lib';\n"),
        ("src/index.ts", "export * as Menu from './menu';\n"),
        ("src/other.tsx", "export function Item() { return 1; }\nexport function Missing() { return 1; }\n"),
        ("src/use.tsx", "import { Box, Button } from './lib';\nimport { Menu } from './index';\nexport function build() {\n  return new Box();\n}\nexport function render() {\n  return <div><Button /></div>;\n}\nexport function member() {\n  return <Menu.Item />;\n}\nexport function missing() {\n  return <Menu.Missing />;\n}\n"),
    ] {
        let path = d.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, t).unwrap();
    }
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&d)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    d
}

/// `(name, strong, targets)` of every call of `target`.
fn calls(d: &Dir, target: &str) -> Vec<(String, bool, Vec<String>)> {
    let out = Command::new(bin())
        .args(["--calls", target, "--json"])
        .current_dir(d)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    v["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["name"].as_str().unwrap().to_owned(),
                c["strong"].as_bool().unwrap(),
                c["targets"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| t.as_str().unwrap().to_owned())
                    .collect(),
            )
        })
        .collect()
}

fn one(name: &str, target: &str) -> Vec<(String, bool, Vec<String>)> {
    vec![(name.to_owned(), true, vec![target.to_owned()])]
}

#[test]
fn new_is_a_call() {
    let d = project("calls-new");
    assert_eq!(calls(&d, "build"), one("Box", "lib.tsx:1:Box"));
}

#[test]
fn a_component_is_a_call_and_a_tag_is_not() {
    let d = project("calls-jsx");
    assert_eq!(calls(&d, "render"), one("Button", "lib.tsx:2:Button"));
}

#[test]
fn a_member_of_a_namespace_reexport_stays_in_its_module() {
    let d = project("calls-namespace");
    assert_eq!(calls(&d, "member"), one("Item", "lib.tsx:2:Button"));
    assert_eq!(calls(&d, "missing"), vec![("Missing".to_owned(), false, vec![])]);
}
