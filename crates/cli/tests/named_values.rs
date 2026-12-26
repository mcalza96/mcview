//! Whoever uses a value uses what is written inside it: a table over several
//! lines, one table inside another, a macro. The same program in Rust, Go,
//! TypeScript and Python must give the same answer. Then, what decides whose
//! a name is: a crate in a folder called `core`, a workspace that is not at
//! the root, a parameter that hides an import only inside its function.

mod common;
use common::*;
use std::collections::BTreeSet;
use std::path::Path;

fn project(name: &str, language: &str, dirs: &str, files: &[(&str, &str)]) -> Dir {
    let dir = fixture(name);
    for (path, body) in files {
        write(&dir, path, body);
    }
    let config = format!(
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
         [roots]\ndirs = [\"{dirs}\"]\nproduct_dirs = [\"{dirs}\"]\n"
    );
    write(&dir, "mcview.toml", &config);
    dir
}

/// The files a change to `target` reaches, by name and without extension.
fn reached(dir: &Path, target: &str) -> BTreeSet<String> {
    let answer = json(dir, &["--orient", target, "--impact"]);
    let mut out = BTreeSet::new();
    for one in answer["impact"].as_array().expect("impact") {
        for list in ["product", "other"] {
            for user in one[list].as_array().into_iter().flatten() {
                let file = Path::new(user["file"].as_str().unwrap());
                out.insert(file.file_stem().unwrap().to_str().unwrap().to_owned());
            }
        }
    }
    out
}

/// The files that name `target` with certainty.
fn users(dir: &Path, target: &str) -> BTreeSet<String> {
    let answer = json(dir, &["--orient", target]);
    let uses = answer["symbol_targets"][0]["uses"].as_array().expect("uses of the symbol");
    let stem = |f: &str| Path::new(f).file_stem().unwrap().to_str().unwrap().to_owned();
    uses.iter().map(|u| stem(u["file"].as_str().unwrap())).collect()
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn rust_table() {
    let dir = project(
        "named-values-rust",
        "rust",
        "src/",
        &[
            ("Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            (
                "src/lib.rs",
                "pub mod steps;\npub mod tables;\npub mod by_table;\npub mod by_outer;\n\
                 pub mod by_macro;\npub mod apart;\n",
            ),
            ("src/steps.rs", "pub fn grind(x: i32) -> i32 { x }\n"),
            (
                "src/tables.rs",
                "use crate::steps;\npub type Step = fn(i32) -> i32;\n\
                 pub const STEPS: &[Step] = &[\n    steps::grind,\n];\n\
                 pub const MORE: &[&[Step]] = &[\n    STEPS,\n];\npub const LIMIT: usize = 3;\n",
            ),
            (
                "src/by_table.rs",
                "use crate::tables::STEPS;\npub fn run() -> usize { STEPS.len() }\n",
            ),
            (
                "src/by_outer.rs",
                "use crate::tables::MORE;\npub fn run() -> usize { MORE.len() }\n",
            ),
            (
                "src/by_macro.rs",
                "pub fn run() { println!(\"{}\", crate::tables::STEPS.len()); }\n",
            ),
            ("src/apart.rs", "use crate::tables::LIMIT;\npub fn run() -> usize { LIMIT }\n"),
        ],
    );
    let expected = names(&["tables", "by_table", "by_outer", "by_macro"]);
    assert_eq!(reached(&dir, "src/steps.rs::grind"), expected);
}

#[test]
fn go_table() {
    let dir = project(
        "named-values-go",
        "go",
        "src/",
        &[
            ("go.mod", "module demo\n\ngo 1.22\n"),
            ("src/steps/steps.go", "package steps\n\nfunc Grind(x int) int { return x }\n"),
            (
                "src/tables/tables.go",
                "package tables\n\nimport \"demo/src/steps\"\n\nvar Steps = []func(int) int{\n\
                 \tsteps.Grind,\n}\n\nvar More = [][]func(int) int{\n\tSteps,\n}\n\n\
                 const Limit = 3\n",
            ),
            (
                "src/by_table.go",
                "package demo\n\nimport \"demo/src/tables\"\n\n\
                 func ByTable() int { return len(tables.Steps) }\n",
            ),
            (
                "src/by_outer.go",
                "package demo\n\nimport \"demo/src/tables\"\n\n\
                 func ByOuter() int { return len(tables.More) }\n",
            ),
            (
                "src/apart.go",
                "package demo\n\nimport \"demo/src/tables\"\n\n\
                 func Apart() int { return tables.Limit }\n",
            ),
        ],
    );
    let expected = names(&["tables", "by_table", "by_outer"]);
    assert_eq!(reached(&dir, "src/steps/steps.go::Grind"), expected);
}

#[test]
fn typescript_table() {
    let dir = project(
        "named-values-typescript",
        "typescript",
        "src/",
        &[
            ("package.json", "{\"name\": \"demo\"}\n"),
            ("src/steps.ts", "export function grind(x: number) { return x; }\n"),
            (
                "src/tables.ts",
                "import { grind } from './steps';\nexport const STEPS = [\n  grind,\n];\n\
                 export const MORE = [\n  STEPS,\n];\nexport const LIMIT = 3;\n",
            ),
            (
                "src/by_table.ts",
                "import { STEPS } from './tables';\n\
                 export function run() { return STEPS.length; }\n",
            ),
            (
                "src/by_outer.ts",
                "import { MORE } from './tables';\n\
                 export function run() { return MORE.length; }\n",
            ),
            (
                "src/apart.ts",
                "import { LIMIT } from './tables';\nexport function run() { return LIMIT; }\n",
            ),
        ],
    );
    let expected = names(&["tables", "by_table", "by_outer"]);
    assert_eq!(reached(&dir, "src/steps.ts::grind"), expected);
}

#[test]
fn python_table() {
    let dir = project(
        "named-values-python",
        "python",
        "src/",
        &[
            ("src/pkg/__init__.py", ""),
            ("src/pkg/steps.py", "def grind(x):\n    return x\n"),
            (
                "src/pkg/tables.py",
                "from functools import partial\nfrom pkg.steps import grind\n\n\
                 STEPS = [\n    partial(grind, 1),\n]\nMORE = {\n    'a': STEPS,\n}\nLIMIT = 3\n",
            ),
            (
                "src/pkg/by_table.py",
                "from pkg.tables import STEPS\n\n\ndef run():\n    return len(STEPS)\n",
            ),
            (
                "src/pkg/by_outer.py",
                "from pkg import tables\n\n\ndef run():\n    return len(tables.MORE)\n",
            ),
            (
                "src/pkg/by_alias.py",
                "from pkg.tables import MORE as M\n\n\ndef run():\n    return len(M)\n",
            ),
            (
                "src/pkg/apart.py",
                "from pkg.tables import LIMIT\n\n\ndef run(STEPS):\n    return LIMIT, STEPS\n",
            ),
        ],
    );
    let expected = names(&["tables", "by_table", "by_outer", "by_alias"]);
    assert_eq!(reached(&dir, "src/pkg/steps.py::grind"), expected);
}

const MANIFEST: &str = "[package]\nname = \"demo-core\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

/// `core` is the folder of a crate of the project and also a library of the
/// language: `core::mem` is not ours, `core::settings` is.
#[test]
fn a_crate_in_a_folder_called_core() {
    let dir = project(
        "named-values-core",
        "rust",
        "crates/",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n"),
            ("crates/core/Cargo.toml", MANIFEST),
            (
                "crates/core/src/lib.rs",
                "pub use settings::Settings;\npub mod settings;\npub mod near;\n\
                 pub mod std_user;\n",
            ),
            (
                "crates/core/src/settings.rs",
                "pub struct Settings { pub size: usize }\nimpl Settings {\n    \
                 pub fn load() -> Settings { Settings { size: 1 } }\n}\n\
                 pub fn grade() -> i32 { 1 }\npub fn swap() {}\n",
            ),
            (
                "crates/core/src/near.rs",
                "use crate::settings::{grade, Settings};\n\
                 pub fn run() -> usize { Settings::load().size }\n\
                 pub fn sum() -> i32 { grade() }\n",
            ),
            (
                "crates/core/src/std_user.rs",
                "pub fn run(a: &mut i32, b: &mut i32) { core::mem::swap(a, b) }\n",
            ),
            (
                "crates/app/Cargo.toml",
                "[package]\nname = \"demo-app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
                 [dev-dependencies]\ndemo-core = { path = \"../core\" }\n",
            ),
            (
                "crates/app/src/lib.rs",
                "use demo_core::settings::grade;\n\
                 pub fn far() -> usize { demo_core::Settings::load().size }\n\
                 pub fn sum() -> i32 { grade() }\n",
            ),
        ],
    );
    for ours in ["load", "grade"] {
        let who = users(&dir, &format!("crates/core/src/settings.rs::{ours}"));
        assert_eq!(who, names(&["near", "lib"]), "{ours}");
    }
    let swap = users(&dir, "crates/core/src/settings.rs::swap");
    assert_eq!(swap, names(&[]));
}

/// The workspace hangs from a folder: `crate::` starts at each package, not
/// at the root of the repository.
#[test]
fn a_workspace_below_the_root() {
    let package = |name: &str, deps: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{deps}")
    };
    let base = package("base", "");
    let shell = package("shell", "[dependencies]\nbase = { path = \"../base\" }\n");
    let dir = project(
        "named-values-below",
        "rust",
        "rust/",
        &[
            ("README.md", "demo\n"),
            ("rust/Cargo.toml", "[workspace]\nmembers = [\"base\", \"shell\"]\n"),
            ("rust/base/Cargo.toml", &base),
            ("rust/base/src/lib.rs", "pub mod parts;\npub mod inside;\n"),
            ("rust/base/src/parts/mod.rs", "pub mod gear;\n"),
            ("rust/base/src/parts/gear.rs", "pub fn turn() -> i32 { 1 }\n"),
            (
                "rust/base/src/inside.rs",
                "use crate::parts::gear;\npub fn run() -> i32 { gear::turn() }\n",
            ),
            ("rust/shell/Cargo.toml", &shell),
            ("rust/shell/src/main.rs", "use base::parts::gear;\nfn main() { gear::turn(); }\n"),
            ("rust/shell/src/gear.rs", "pub fn turn() -> i32 { 2 }\n"),
        ],
    );
    let ours = users(&dir, "rust/base/src/parts/gear.rs::turn");
    assert_eq!(ours, names(&["inside", "main"]));
}

/// The parameter `os` hides the module inside its function, not in the class.
#[test]
fn a_parameter_hides_an_import_only_in_its_function() {
    let dir = project(
        "named-values-scope",
        "python",
        "src/",
        &[
            ("src/pkg/__init__.py", ""),
            (
                "src/pkg/disk.py",
                "class Disk:\n    def unroll(self):\n        return 1\n\n\
                 \x20   def twice(self):\n        return self.unroll()\n",
            ),
            (
                "src/pkg/box.py",
                "import os\n\n\nclass Box:\n    home = os.path.unroll('~')\n\n\
                 \x20   def os(self, os):\n        return os\n",
            ),
        ],
    );
    assert_eq!(users(&dir, "src/pkg/disk.py::unroll"), names(&["disk"]));
}
