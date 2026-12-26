//! The type of the receiver decides which method a call uses: the details
//! that belong to one language. What the four share is in
//! `crates/cli/tests/receiver_matrix.rs`. Invented names.

mod common;
use common::*;

use std::collections::BTreeSet;

use mcview_graph::{build, Graph};

fn graph(language: &str, files: &[(&str, &str)]) -> Graph {
    let mut cfg = config(Vec::new());
    cfg.language = language.to_owned();
    build(&hechos_por_ruta(files.to_vec()), &cfg)
}

/// Is `id` (`file:line:name`) the symbol `name` of `file` at `line`?
fn is(id: &str, file: &str, line: u32, name: &str) -> bool {
    id == format!("{file}:{line}:{name}")
}

/// Functions with a firm edge to the symbol of `file` at `line`. The type
/// itself, which holds its methods, is not a caller.
fn users(g: &Graph, file: &str, line: u32, name: &str) -> BTreeSet<String> {
    assert!(
        g.symbols.keys().any(|id| is(id, file, line, name)),
        "no symbol {file}:{line}:{name} in {:?}",
        g.symbols.keys().collect::<Vec<_>>()
    );
    g.strong_edges
        .iter()
        .filter(|(_, to)| to.iter().any(|id| is(id, file, line, name)))
        .filter(|(from, _)| g.symbols.get(*from).is_some_and(|s| s.kind == "function"))
        .map(|(from, _)| from.rsplit(':').next().unwrap_or_default().to_owned())
        .collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

// ---- Rust ----

const RUST_LIB: &str = "pub mod kiln;\npub mod use_it;\n";
const RUST_KILN: &str = "\
pub struct Kiln;
impl Kiln {
    pub fn fire(&self) -> u8 { 1 }
    pub fn make() -> Self { Kiln }
}
pub struct Oven;
impl Oven {
    pub fn fire(&self) -> u8 { 2 }
}
pub trait Heat {
    fn warm(&self) -> u8 { 3 }
}
pub fn fire() -> u8 { 4 }
";

fn rust(use_it: &str) -> Graph {
    graph(
        "rust",
        &[("src/lib.rs", RUST_LIB), ("src/kiln.rs", RUST_KILN), ("src/use_it.rs", use_it)],
    )
}

#[test]
fn rust_constructor_that_returns_self_gives_its_type() {
    let g = rust("use crate::kiln::Kiln;\npub fn start() -> u8 { let k = Kiln::make(); k.fire() }\n");
    assert_eq!(users(&g, "src/kiln.rs", 3, "fire"), set(&["start"]));
    assert_eq!(users(&g, "src/kiln.rs", 8, "fire"), set(&[]));
    assert_eq!(users(&g, "src/kiln.rs", 13, "fire"), set(&[]), "never the free function");
}

#[test]
fn rust_generic_with_a_trait_bound_uses_the_trait_method() {
    let g = rust("use crate::kiln::Heat;\npub fn start<T: Heat>(t: &T) -> u8 { t.warm() }\n");
    assert_eq!(users(&g, "src/kiln.rs", 11, "warm"), set(&["start"]));
}

#[test]
fn rust_two_receivers_in_one_line_go_each_to_its_own_type() {
    let g = rust(
        "use crate::kiln::{Kiln, Oven};\n\
         pub fn start(k: &Kiln) -> u8 { k.fire() }\n\
         pub fn both(k: &Kiln, o: &Oven) -> u8 { k.fire() + o.fire() }\n",
    );
    assert_eq!(users(&g, "src/kiln.rs", 3, "fire"), set(&["start", "both"]));
    assert_eq!(users(&g, "src/kiln.rs", 8, "fire"), set(&["both"]));
}

#[test]
fn rust_a_lifetime_named_like_a_function_does_not_use_it() {
    let g = rust("pub fn start<'fire>(x: &'fire str) -> &'fire str { x }\n");
    assert_eq!(users(&g, "src/kiln.rs", 13, "fire"), set(&[]));
}

#[test]
fn rust_receiver_inside_a_macro_keeps_its_type() {
    let g = rust("use crate::kiln::Oven;\npub fn start(o: &Oven) { println!(\"{}\", o.fire()); }\n");
    assert_eq!(users(&g, "src/kiln.rs", 8, "fire"), set(&["start"]));
    assert_eq!(users(&g, "src/kiln.rs", 3, "fire"), set(&[]));
}

// ---- Go ----

const GO_KILN: &str = "\
package kiln

type Kiln struct{}

func (k *Kiln) Fire() int { return 1 }

type Oven struct{}

func (o *Oven) Fire() int { return 2 }

func Both() (*Kiln, *Oven) { return &Kiln{}, &Oven{} }
";

fn go(use_it: &str) -> Graph {
    // The module name that the imports start with is read from the disk.
    let dir = fixture("receivers-go");
    std::fs::write(dir.join("go.mod"), "module demo\n\ngo 1.22\n").unwrap();
    let mut cfg = config_en(&dir, Vec::new());
    cfg.language = "go".to_owned();
    build(&hechos_por_ruta(vec![("kiln/kiln.go", GO_KILN), ("use/use.go", use_it)]), &cfg)
}

/// Only the first value of a multiple return is followed (`v, err := f()`);
/// the second one is not given the type of the first.
#[test]
fn go_first_value_of_a_multiple_return_has_its_type() {
    let g = go(
        "package use\n\nimport \"demo/kiln\"\n\nfunc First() int {\n\tk, _ := kiln.Both()\n\treturn k.Fire()\n}\n\n\
         func Second() int {\n\t_, o := kiln.Both()\n\treturn o.Fire()\n}\n",
    );
    assert_eq!(users(&g, "kiln/kiln.go", 5, "Fire"), set(&["First"]));
}

#[test]
fn go_type_switch_gives_each_case_its_type() {
    let g = go(
        "package use\n\nimport \"demo/kiln\"\n\nfunc Start(v any) int {\n\tswitch x := v.(type) {\n\
         \tcase *kiln.Kiln:\n\t\treturn x.Fire()\n\t}\n\treturn 0\n}\n",
    );
    assert_eq!(users(&g, "kiln/kiln.go", 5, "Fire"), set(&["Start"]));
    assert_eq!(users(&g, "kiln/kiln.go", 9, "Fire"), set(&[]));
}

#[test]
fn go_two_receivers_in_one_line_go_each_to_its_own_type() {
    let g = go(
        "package use\n\nimport \"demo/kiln\"\n\nfunc One(k *kiln.Kiln) int { return k.Fire() }\n\n\
         func Two(k *kiln.Kiln, o *kiln.Oven) int { return k.Fire() + o.Fire() }\n",
    );
    assert_eq!(users(&g, "kiln/kiln.go", 5, "Fire"), set(&["One", "Two"]));
    assert_eq!(users(&g, "kiln/kiln.go", 9, "Fire"), set(&["Two"]));
}

// ---- TypeScript ----

const TS_KILN: &str = "\
export class Kiln {
  fire(): number { return 1; }
  again(): this { return this; }
}
export class Oven {
  fire(): number { return 2; }
}
export class Small extends Kiln {
  start(): number { return this.fire(); }
}
export default new Kiln();
";

fn ts(use_it: &str) -> Graph {
    graph("typescript", &[("src/kiln.ts", TS_KILN), ("src/use.ts", use_it)])
}

#[test]
fn ts_this_reaches_the_inherited_method() {
    let g = ts("export const nothing = 1;\n");
    assert!(users(&g, "src/kiln.ts", 2, "fire").contains("start"));
    assert_eq!(users(&g, "src/kiln.ts", 6, "fire"), set(&[]));
}

#[test]
fn ts_default_exported_instance_has_the_type_of_its_class() {
    let g = ts("import kiln from './kiln';\nexport function start(): number { return kiln.fire(); }\n");
    assert!(users(&g, "src/kiln.ts", 2, "fire").contains("start"));
}

#[test]
fn ts_type_parameter_bound_and_union_with_null_give_the_type() {
    let g = ts(
        "import { Oven } from './kiln';\n\
         export function bound<T extends Oven>(x: T): number { return x.fire(); }\n\
         export function maybe(x: Oven | null): number { return x ? x.fire() : 0; }\n",
    );
    assert_eq!(users(&g, "src/kiln.ts", 6, "fire"), set(&["bound", "maybe"]));
}

#[test]
fn ts_value_of_an_external_function_is_not_asserted() {
    let g = ts("import { any } from 'faraway';\nexport function run(): number { const x = any(); return x.fire(); }\n");
    assert!(!users(&g, "src/kiln.ts", 2, "fire").contains("run"));
    assert_eq!(users(&g, "src/kiln.ts", 6, "fire"), set(&[]));
}

// ---- Python ----

const PY_KILN: &str = "\
class Kiln:
    def fire(self) -> int:
        return 1

    def __enter__(self):
        return self

    def get(self) -> int:
        return 3


class Oven:
    def fire(self) -> int:
        return 2


class Small(Kiln):
    pass
";

fn py(use_it: &str) -> Graph {
    graph("python", &[("kiln.py", PY_KILN), ("use_it.py", use_it)])
}

#[test]
fn py_with_block_gives_the_type_that_enter_returns() {
    let g = py("from kiln import Small\n\n\ndef start():\n    with Small() as k:\n        return k.fire()\n");
    assert_eq!(users(&g, "kiln.py", 2, "fire"), set(&["start"]));
    assert_eq!(users(&g, "kiln.py", 13, "fire"), set(&[]));
}

#[test]
fn py_method_named_like_a_builtin_one_is_used_when_the_type_is_known() {
    let g = py("from kiln import Kiln\n\n\ndef start(k: Kiln):\n    return k.get()\n");
    assert_eq!(users(&g, "kiln.py", 8, "get"), set(&["start"]));
}

#[test]
fn py_a_method_of_an_unknown_value_is_not_asserted() {
    let g = py("def start(k):\n    return k.fire()\n");
    assert_eq!(users(&g, "kiln.py", 2, "fire"), set(&[]));
    assert_eq!(users(&g, "kiln.py", 13, "fire"), set(&[]));
}

#[test]
fn py_a_call_uses_the_function_of_its_own_file_before_a_homonym() {
    let g = py("def fire():\n    return 1\n\n\ndef start():\n    return fire()\n");
    assert_eq!(users(&g, "use_it.py", 1, "fire"), set(&["start"]));
    assert_eq!(users(&g, "kiln.py", 2, "fire"), set(&[]));
}

#[test]
fn py_a_function_inside_another_is_only_visible_there() {
    let g = py(
        "def outer():\n    def inner():\n        return 1\n    return inner()\n\n\n\
         def other(inner):\n    return inner()\n",
    );
    assert_eq!(users(&g, "use_it.py", 2, "inner"), set(&["outer"]));
}

#[test]
fn py_a_bare_name_never_means_a_method() {
    let g = py("glaze = object()\n\n\ndef start():\n    return glaze.x\n\n\ndef other():\n    return get.level\n");
    assert_eq!(users(&g, "kiln.py", 8, "get"), set(&[]));
}

#[test]
fn py_a_method_is_named_bare_inside_the_body_of_its_class() {
    let g = py(
        "class Vat:\n    @property\n    def depth(self):\n        return 1\n\n    \
         @depth.setter\n    def depth(self, v):\n        pass\n\n    \
         def pour(self):\n        return 2\n\n    tip = pour\n",
    );
    let used = |line: u32, name: &str| {
        g.strong_edges
            .values()
            .flatten()
            .any(|id| is(id, "use_it.py", line, name))
    };
    assert!(used(10, "pour"), "alias in the class body");
}

#[test]
fn py_a_name_imported_from_outside_is_not_a_homonym_of_the_project() {
    let kiln = "def stoke(x):\n    return x\n";
    let from = |module: &str| {
        let use_it = format!("from {module} import stoke\n\n\ndef start():\n    return stoke(1)\n");
        graph("python", &[("kiln.py", kiln), ("use_it.py", &use_it)])
    };
    assert_eq!(users(&from("kiln"), "kiln.py", 1, "stoke"), set(&["start"]));
    assert_eq!(users(&from("faraway"), "kiln.py", 1, "stoke"), set(&[]));
}

// ---- What the written type leaves out ----

#[test]
fn py_a_method_only_a_subclass_has_is_the_one_called() {
    let shapes = "\
class Shape:
    def area(self):
        return 0
class Round(Shape):
    def spin(self):
        return 1
class Wheel:
    def spin(self):
        return 2
";
    let user = "\
from shapes import Shape, Round
class Bench:
    def __init__(self, shape: Shape):
        self.shape = shape
    def start(self):
        assert isinstance(self.shape, Round)
        return self.shape.spin()
";
    let g = graph("python", &[("shapes.py", shapes), ("bench.py", user)]);
    assert_eq!(users(&g, "shapes.py", 5, "spin"), set(&["start"]));
    assert_eq!(users(&g, "shapes.py", 8, "spin"), set(&[]), "Wheel is no Shape");
}

#[test]
fn py_two_subclasses_with_the_method_stay_in_doubt() {
    let shapes = "\
class Shape:
    pass
class Round(Shape):
    def spin(self):
        return 1
class Oval(Shape):
    def spin(self):
        return 2
";
    let user = "from shapes import Shape\ndef start(shape: Shape):\n    return shape.spin()\n";
    let g = graph("python", &[("shapes.py", shapes), ("bench.py", user)]);
    assert_eq!(users(&g, "shapes.py", 4, "spin"), set(&[]));
    assert_eq!(users(&g, "shapes.py", 7, "spin"), set(&[]));
}

#[test]
fn ts_a_method_only_a_subclass_has_is_the_one_called() {
    let shapes = "\
export class Shape { area() { return 0; } }
export class Round extends Shape {
  spin() { return 1; }
}
export class Wheel {
  spin() { return 2; }
}
";
    let user = "\
import { Shape, Round } from './shapes';
export function start(shape: Shape) {
  if (shape instanceof Round) { return shape.spin(); }
  return 0;
}
";
    let g = graph("typescript", &[("src/shapes.ts", shapes), ("src/bench.ts", user)]);
    assert_eq!(users(&g, "src/shapes.ts", 3, "spin"), set(&["start"]));
    assert_eq!(users(&g, "src/shapes.ts", 6, "spin"), set(&[]), "Wheel is no Shape");
}

#[test]
fn ts_an_import_never_reaches_what_a_module_does_not_export() {
    let hidden = "interface Parcel { id: string }\nexport function open(p: Parcel) { return p.id; }\n";
    let shown = "export interface Crate { id: string }\n";
    let user = "\
import { Parcel, Crate } from '@acme/parcels';
export function start(p: Parcel, c: Crate) { return [p, c]; }
";
    let g = graph(
        "typescript",
        &[("src/hidden.ts", hidden), ("src/shown.ts", shown), ("src/bench.ts", user)],
    );
    assert_eq!(users(&g, "src/hidden.ts", 1, "Parcel"), set(&["open"]));
    assert_eq!(users(&g, "src/shown.ts", 1, "Crate"), set(&["start"]), "exported: by its name");
}

#[test]
fn ts_the_only_exported_homonym_of_an_unknown_import_is_a_doubt() {
    let hidden = "interface Parcel { id: string }\nexport function open(p: Parcel) { return p.id; }\n";
    let shown = "export interface Parcel { id: string }\n";
    let user = "import { Parcel } from 'parcels';\nexport function start(p: Parcel) { return p; }\n";
    let g = graph(
        "typescript",
        &[("src/hidden.ts", hidden), ("src/shown.ts", shown), ("src/bench.ts", user)],
    );
    assert_eq!(users(&g, "src/shown.ts", 1, "Parcel"), set(&[]));
}
