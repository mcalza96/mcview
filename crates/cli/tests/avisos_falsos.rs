//! What `--exists` and `--diff` must not claim, in the four languages: that
//! two functions are copies because they are laid out alike.

mod common;
use common::*;

struct Lang {
    id: &'static str,
    ext: &'static str,
    head: &'static str,
    /// A run of guards over the five given names.
    guards: fn(&str, [&str; 5]) -> String,
}

const WORDS: [&str; 5] = ["weigh", "label", "stamp", "seal", "ship"];
const OTHERS: [&str; 5] = ["knead", "proof", "bake", "cool", "slice"];

fn langs() -> [Lang; 4] {
    [
        Lang {
            id: "python",
            ext: "py",
            head: "",
            guards: |n, w| format!(
                "def {n}(row):\n{}    return row\n\n\n",
                w.map(|c| format!("    if {c}(row):\n        return None\n")).concat()
            ),
        },
        Lang {
            id: "typescript",
            ext: "ts",
            head: "",
            guards: |n, w| format!(
                "export function {n}(row: any): any {{\n{}  return row;\n}}\n\n",
                w.map(|c| format!("  if ({c}(row)) {{\n    return null;\n  }}\n")).concat()
            ),
        },
        Lang {
            id: "go",
            ext: "go",
            head: "package demo\n\n",
            guards: |n, w| format!(
                "func {n}(row *Row) error {{\n{}\treturn nil\n}}\n\n",
                w.map(|c| format!("\tif err := {c}(row); err != nil {{\n\t\treturn err\n\t}}\n")).concat()
            ),
        },
        Lang {
            id: "rust",
            ext: "rs",
            head: "",
            guards: |n, w| format!(
                "pub fn {n}(row: &Row) -> Option<u32> {{\n{}    Some(1)\n}}\n\n",
                w.map(|c| format!("    if {c}(row) {{\n        return None;\n    }}\n")).concat()
            ),
        },
    ]
}

impl Lang {
    fn project(&self, name: &str, files: &[(&str, String)]) -> Dir {
        let dir = fixture(&format!("avisos-{name}-{}", self.id));
        write(&dir, "mcview.toml", &format!(
            "[project]\nname = \"fx\"\nroot = \"src\"\nlanguage = \"{}\"\n\n[roots]\ndirs = [\"app/main\", \"app/old\", \"app/new\"]\nproduct_dirs = [\"app/main\"]\n",
            self.id
        ));
        write(&dir, "go.mod", "module example.com/demo\n\ngo 1.22\n");
        write(&dir, "Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n");
        for (stem, body) in files {
            write(&dir, &self.file(stem), body);
        }
        git_en(&dir, &["init", "-q"]);
        git_en(&dir, &["add", "."]);
        git_en(&dir, &["commit", "-q", "-m", "base"]);
        dir
    }

    fn file(&self, stem: &str) -> String {
        format!("src/app/{stem}.{}", self.ext)
    }

    fn with_head(&self, body: String) -> String {
        format!("{}{body}", self.head)
    }
}

#[test]
fn the_same_layout_over_other_names_is_not_a_copy() {
    for l in langs() {
        let dir = l.project("forma", &[("old", l.with_head((l.guards)("dispatch", WORDS)))]);
        write(&dir, &l.file("new"), &l.with_head((l.guards)("prepare", OTHERS)));

        let out = json(&dir, &["--exists", &l.file("new")]);
        assert_eq!(out["by_shape"].as_array().unwrap().len(), 0, "{}: {out}", l.id);
        assert_eq!(out["other_names"], 1, "{}: {out}", l.id);

        let out = json(&dir, &["--diff", "HEAD"]);
        assert_eq!(out["duplicacion_introducida"].as_array().unwrap().len(), 0, "{}: {out}", l.id);
        assert_eq!(out["other_names"], 1, "{}: {out}", l.id);
    }
}

#[test]
fn a_copy_that_swaps_one_of_its_calls_is_still_a_copy() {
    for l in langs() {
        let dir = l.project("copia", &[("old", l.with_head((l.guards)("dispatch", WORDS)))]);
        let mut words = WORDS;
        words[2] = "knead";
        write(&dir, &l.file("new"), &l.with_head((l.guards)("prepare", words)));

        let out = json(&dir, &["--exists", &l.file("new")]);
        assert_eq!(out["by_shape"].as_array().unwrap().len(), 1, "{}: {out}", l.id);
        assert!(out.get("other_names").is_none(), "{}: {out}", l.id);

        let out = json(&dir, &["--diff", "HEAD"]);
        assert_eq!(out["duplicacion_introducida"].as_array().unwrap().len(), 1, "{}: {out}", l.id);
        assert!(out.get("other_names").is_none(), "{}: {out}", l.id);
    }
}
