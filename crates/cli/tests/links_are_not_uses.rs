//! Belonging together is not calling. A trait and its methods, or the
//! methods of one `impl`, keep each other alive without using each other. And
//! in Go a call on an interface only reaches the types that have all of its
//! methods, never a type that happens to share one name. Invented names.

mod common;
use common::*;
use serde_json::Value;

fn workspace(name: &str, files: &[(&str, &str)]) -> Dir {
    let d = fixture(name);
    for (rel, text) in files {
        write(&d, rel, text);
    }
    let (code, _, err) = run(&d, &["--init"]);
    assert_eq!(code, 0, "{err}");
    d
}

fn target(d: &Dir, what: &str) -> Value {
    json(&d.0, &["--orient", what])["symbol_targets"][0].clone()
}

fn callers(t: &Value, key: &str) -> Vec<String> {
    let rows = t[key].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut out: Vec<String> =
        rows.iter().map(|u| u["symbol"].as_str().unwrap().to_owned()).collect();
    out.sort();
    out
}

fn steps(d: &Dir, entry: &str) -> Vec<String> {
    let v = json(&d.0, &["--sequence", entry]);
    let rows = v["tree"]["steps"].as_array().unwrap_or_else(|| panic!("{v}"));
    rows.iter()
        .filter_map(|s| s["id"].as_str())
        .map(|id| id.rsplit(':').next().unwrap().to_owned())
        .collect()
}

const RUST: &[(&str, &str)] = &[
    ("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
    (
        "src/lib.rs",
        "pub trait Oven {\n    fn heat(&self);\n    fn cool(&self);\n}\n\n\
         pub struct Clay;\n\n\
         impl Oven for Clay {\n    fn heat(&self) {\n        fuel();\n    }\n    \
         fn cool(&self) {\n        vent();\n    }\n}\n\n\
         pub fn fuel() {}\n\npub fn vent() {}\n\n\
         pub fn bake(c: &Clay) {\n    c.heat();\n}\n",
    ),
];

#[test]
fn the_other_methods_of_an_impl_are_not_users() {
    let d = workspace("links_users", RUST);
    let heat = target(&d, "src/lib.rs:9");
    assert_eq!(callers(&heat, "uses"), ["bake"], "{heat}");
    assert!(callers(&heat, "linked").contains(&"cool".to_owned()), "{heat}");
    let cool = target(&d, "src/lib.rs:12");
    assert!(callers(&cool, "uses").is_empty(), "{cool}");
    assert_eq!(cool["firm_users"], 0, "{cool}");
    assert_ne!(cool["state"], "DEAD_CANDIDATE", "the links still keep it: {cool}");
    let (_, text, _) = run(&d, &["--orient", "src/lib.rs:12"]);
    assert!(text.contains("not uses"), "{text}");
}

#[test]
fn the_other_methods_of_an_impl_are_not_steps() {
    let d = workspace("links_steps", RUST);
    assert_eq!(steps(&d, "src/lib.rs:9"), ["fuel"]);
    let (_, text, _) = run(&d, &["--sequence", "src/lib.rs:bake", "--all", "--full"]);
    let marked = |name: &str| text.lines().any(|l| l.ends_with(&format!(":{name}  ~type")));
    assert!(!marked("heat") && !marked("fuel"), "{text}");
    assert!(marked("vent"), "only the impl leads there: {text}");
}

#[test]
fn what_a_mentioned_type_names_is_marked() {
    let d = workspace(
        "links_attr",
        &[
            RUST[0],
            (
                "src/lib.rs",
                "#[derive(Serialize)]\npub struct Tile {\n    #[serde(serialize_with = \"glaze\")]\n    \
                 pub tint: u8,\n}\n\npub fn glaze() {}\n\npub fn lay() -> Tile {\n    todo!()\n}\n",
            ),
        ],
    );
    let (_, text, _) = run(&d, &["--sequence", "src/lib.rs:lay", "--all", "--full"]);
    assert!(text.lines().any(|l| l.ends_with(":glaze  ~type")), "{text}");
}

fn go(caller: &str, extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut files = vec![
        ("go.mod".to_owned(), "module example.com/m\n\ngo 1.23\n".to_owned()),
        (
            "kiln/kiln.go".to_owned(),
            format!(
                "package kiln\n\ntype Door interface {{\n\tOpen() string\n\tSeal(n int)\n}}\n\n\
                 type Book struct{{}}\n\nfunc (b *Book) Open() string {{ return \"\" }}\n\n{caller}"
            ),
        ),
    ];
    files.extend(extra.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())));
    files
}

fn go_workspace(name: &str, caller: &str, extra: &[(&str, &str)]) -> Dir {
    let files = go(caller, extra);
    let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    workspace(name, &files)
}

const KNOCK: &str = "func Knock(d Door) string { return d.Open() }\n";
const HATCH: &str = "package kiln\n\ntype Hatch struct{}\n\n\
    func (h Hatch) Open() string { return \"\" }\n\nfunc (h Hatch) Seal(n int) {}\n";

#[test]
fn sharing_one_name_does_not_satisfy_an_interface() {
    let d = go_workspace("links_go_none", KNOCK, &[]);
    let open = target(&d, "kiln/kiln.go::Open");
    assert!(callers(&open, "uses").is_empty(), "{open}");
    assert_eq!(callers(&open, "ambiguous_uses"), ["Knock"], "{open}");
}

#[test]
fn the_only_type_with_every_method_is_the_target() {
    let d = go_workspace("links_go_one", KNOCK, &[("kiln/hatch.go", HATCH)]);
    let open = target(&d, "kiln/hatch.go::Open");
    assert_eq!(callers(&open, "uses"), ["Knock"], "{open}");
    let book = target(&d, "kiln/kiln.go::Open");
    assert!(callers(&book, "uses").is_empty(), "{book}");
    assert!(callers(&book, "ambiguous_uses").is_empty(), "{book}");
}

#[test]
fn a_type_of_the_tests_is_out_of_sight_of_the_code() {
    let fake = "package kiln\n\ntype fake struct{}\n\n\
        func (f fake) Open() string { return \"\" }\n\nfunc (f fake) Seal(n int) {}\n";
    let d = go_workspace(
        "links_go_fake",
        KNOCK,
        &[("kiln/hatch.go", HATCH), ("kiln/fake_test.go", fake)],
    );
    let open = target(&d, "kiln/hatch.go::Open");
    assert_eq!(callers(&open, "uses"), ["Knock"], "{open}");
}

#[test]
fn two_types_with_every_method_leave_the_call_in_doubt() {
    let lid = HATCH.replace("Hatch", "Lid").replace("(h ", "(l ");
    let d = go_workspace(
        "links_go_two",
        KNOCK,
        &[("kiln/hatch.go", HATCH), ("kiln/lid.go", &lid)],
    );
    for file in ["kiln/hatch.go", "kiln/lid.go"] {
        let open = target(&d, &format!("{file}::Open"));
        assert!(callers(&open, "uses").is_empty(), "{open}");
        assert_eq!(callers(&open, "ambiguous_uses"), ["Knock"], "{open}");
    }
}

#[test]
fn methods_may_come_from_an_embedded_interface_or_type() {
    // `Gate` adds one method to `Door`; `Portal` gets two from `Hatch`.
    let more = "package kiln\n\ntype Gate interface {\n\tDoor\n\tLock()\n}\n\n\
        type Portal struct{ Hatch }\n\nfunc (p Portal) Lock() {}\n\n\
        func Pass(g Gate) { g.Lock(); g.Open() }\n";
    let d = go_workspace("links_go_embed", "", &[("kiln/hatch.go", HATCH), ("kiln/gate.go", more)]);
    let open = target(&d, "kiln/hatch.go::Open");
    assert_eq!(callers(&open, "uses"), ["Pass"], "{open}");
    let lock = target(&d, "kiln/gate.go::Lock");
    assert_eq!(callers(&lock, "uses"), ["Pass"], "{lock}");
}

#[test]
fn what_an_interface_method_returns_is_followed() {
    let more = "package kiln\n\ntype Shelf interface{ First() *Hatch }\n\n\
        func Look(s Shelf) { s.First().Seal(1) }\n";
    let d = go_workspace("links_go_ret", "", &[("kiln/hatch.go", HATCH), ("kiln/shelf.go", more)]);
    let seal = target(&d, "kiln/hatch.go::Seal");
    assert_eq!(callers(&seal, "uses"), ["Look"], "{seal}");
}
