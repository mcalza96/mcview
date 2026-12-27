//! What `--exists` and `--diff` say about copies, in the four languages:
//! a file is never a copy of itself however its path is written, a small
//! function (few top-level statements) is compared whole or named as not
//! compared, and code that moved into a new function is not a duplicate.

mod common;
use common::*;

use serde_json::{json, Value};
use std::path::Path;

struct Lang {
    id: &'static str,
    ext: &'static str,
    /// Prelude every file of the language needs.
    head: &'static str,
    /// One loop with its conditions inside: a single top-level statement.
    small: fn(&str) -> String,
    /// Same shape as `small`, other names inside.
    small_other_refs: fn(&str) -> String,
    /// Reads one field: trivial, every getter looks like this.
    getter: fn(&str) -> String,
    /// Five top-level statements.
    big: fn(&str) -> String,
    /// What `big` leaves behind when its body goes to `target`.
    delegate: fn(&str, &str) -> String,
}

fn langs() -> [Lang; 4] {
    [
        Lang {
            id: "python",
            ext: "py",
            head: "",
            small: |n| format!("def {n}(rows, box):\n    for row in rows:\n        if row.ready():\n            box.append(shape(row))\n        else:\n            box.reject(row)\n\n\n"),
            small_other_refs: |n| format!("def {n}(rows, box):\n    for row in rows:\n        if row.closed():\n            box.discard(paint(row))\n        else:\n            box.forget(row)\n\n\n"),
            getter: |n| format!("def {n}(box):\n    return box.{n}_field\n\n\n"),
            big: |n| format!("def {n}(rows, box):\n    total = weigh(rows)\n    limit = total * 2\n    for row in rows:\n        if row.size > limit:\n            box.append(shape(row))\n    box.close()\n    return total + limit\n\n\n"),
            delegate: |n, t| format!("def {n}(rows, box):\n    return {t}(rows, box)\n\n\n"),
        },
        Lang {
            id: "typescript",
            ext: "ts",
            head: "",
            small: |n| format!("export function {n}(rows: any[], box: any): void {{\n  for (const row of rows) {{\n    if (row.ready()) {{\n      box.append(shape(row));\n    }} else {{\n      box.reject(row);\n    }}\n  }}\n}}\n\n"),
            small_other_refs: |n| format!("export function {n}(rows: any[], box: any): void {{\n  for (const row of rows) {{\n    if (row.closed()) {{\n      box.discard(paint(row));\n    }} else {{\n      box.forget(row);\n    }}\n  }}\n}}\n\n"),
            getter: |n| format!("export function {n}(box: any): number {{\n  return box.{n}Field;\n}}\n\n"),
            big: |n| format!("export function {n}(rows: any[], box: any): number {{\n  const total = weigh(rows);\n  const limit = total * 2;\n  for (const row of rows) {{\n    if (row.size > limit) {{\n      box.append(shape(row));\n    }}\n  }}\n  box.close();\n  return total + limit;\n}}\n\n"),
            delegate: |n, t| format!("export function {n}(rows: any[], box: any): number {{\n  return {t}(rows, box);\n}}\n\n"),
        },
        Lang {
            id: "go",
            ext: "go",
            head: "package demo\n\n",
            small: |n| format!("func {n}(rows []Row, box *Box) {{\n\tfor _, row := range rows {{\n\t\tif row.Ready() {{\n\t\t\tbox.Append(shape(row))\n\t\t}} else {{\n\t\t\tbox.Reject(row)\n\t\t}}\n\t}}\n}}\n\n"),
            small_other_refs: |n| format!("func {n}(rows []Row, box *Box) {{\n\tfor _, row := range rows {{\n\t\tif row.Closed() {{\n\t\t\tbox.Discard(paint(row))\n\t\t}} else {{\n\t\t\tbox.Forget(row)\n\t\t}}\n\t}}\n}}\n\n"),
            getter: |n| format!("func {n}(box *Box) int {{\n\treturn box.{n}Field\n}}\n\n"),
            big: |n| format!("func {n}(rows []Row, box *Box) int {{\n\ttotal := weigh(rows)\n\tlimit := total * 2\n\tfor _, row := range rows {{\n\t\tif row.Size > limit {{\n\t\t\tbox.Append(shape(row))\n\t\t}}\n\t}}\n\tbox.Close()\n\treturn total + limit\n}}\n\n"),
            delegate: |n, t| format!("func {n}(rows []Row, box *Box) int {{\n\treturn {t}(rows, box)\n}}\n\n"),
        },
        Lang {
            id: "rust",
            ext: "rs",
            head: "",
            small: |n| format!("pub fn {n}(rows: &[Row], sink: &mut Sink) {{\n    for row in rows {{\n        if row.ready() {{\n            sink.append(shape(row));\n        }} else {{\n            sink.reject(row);\n        }}\n    }}\n}}\n\n"),
            small_other_refs: |n| format!("pub fn {n}(rows: &[Row], sink: &mut Sink) {{\n    for row in rows {{\n        if row.closed() {{\n            sink.discard(paint(row));\n        }} else {{\n            sink.forget(row);\n        }}\n    }}\n}}\n\n"),
            getter: |n| format!("pub fn {n}(sink: &Sink) -> u32 {{\n    sink.{n}_field\n}}\n\n"),
            big: |n| format!("pub fn {n}(rows: &[Row], sink: &mut Sink) -> u32 {{\n    let total = weigh(rows);\n    let limit = total * 2;\n    for row in rows {{\n        if row.size > limit {{\n            sink.append(shape(row));\n        }}\n    }}\n    sink.close();\n    total + limit\n}}\n\n"),
            delegate: |n, t| format!("pub fn {n}(rows: &[Row], sink: &mut Sink) -> u32 {{\n    {t}(rows, sink)\n}}\n\n"),
        },
    ]
}

impl Lang {
    fn file(&self, stem: &str) -> String {
        format!("src/{stem}.{}", self.ext)
    }

    fn put(&self, dir: &Path, stem: &str, bodies: &[String]) {
        write(dir, &self.file(stem), &format!("{}{}", self.head, bodies.concat()));
    }

    /// A committed project whose `src/old` holds `bodies`.
    fn project(&self, name: &str, root: &str, bodies: &[String]) -> Dir {
        let dir = fixture(&format!("copias-{name}-{}", self.id));
        write(&dir, "mcview.toml", &format!(
            "[project]\nname = \"fx\"\nroot = \"{root}\"\nlanguage = \"{}\"\n\n[roots]\ndirs = [\"old.{}\"]\n",
            self.id, self.ext
        ));
        write(&dir, "go.mod", "module example.com/demo\n\ngo 1.22\n");
        self.put(&dir, "old", bodies);
        git_en(&dir, &["init", "-q"]);
        git_en(&dir, &["add", "."]);
        git_en(&dir, &["commit", "-q", "-m", "base"]);
        dir
    }
}

fn names(v: &Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| m["name"].as_str().or(m.as_str()).unwrap().to_owned())
        .collect()
}

#[test]
fn a_file_is_not_a_copy_of_itself_however_its_path_is_written() {
    for l in langs() {
        // `src` as the root: what the index calls `old.x` the user calls `src/old.x`.
        let dir = l.project("rutas", "src", &[(l.big)("gather")]);
        let plain = l.file("old");
        let dotted = format!("./{plain}");
        let absolute = dir.join(&plain).to_string_lossy().into_owned();
        for (from, path) in [
            (dir.to_path_buf(), plain.clone()),
            (dir.to_path_buf(), dotted),
            (dir.to_path_buf(), absolute),
            (dir.join("src"), format!("old.{}", l.ext)),
        ] {
            let out = json(&from, &["--exists", &path]);
            assert!(names(&out, "by_shape").is_empty(), "{} {path}: {out}", l.id);
            assert!(names(&out, "by_name").is_empty(), "{} {path}: {out}", l.id);
        }
    }
}

#[test]
fn a_draft_outside_the_root_is_still_compared_with_the_file_of_that_name() {
    for l in langs() {
        let dir = l.project("borrador", "src", &[(l.big)("gather")]);
        let name = format!("old.{}", l.ext);
        write(&dir, &name, &format!("{}{}", l.head, (l.big)("collect")));
        let out = json(&dir, &["--exists", &name]);
        assert_eq!(names(&out, "by_shape"), ["collect"], "{}: {out}", l.id);
    }
}

#[test]
fn exists_finds_a_small_copy_and_names_the_small_ones_it_did_not_compare() {
    for l in langs() {
        let dir = l.project("exists", ".", &[(l.small)("gather"), (l.getter)("width")]);
        l.put(&dir, "draft", &[(l.small)("collect"), (l.getter)("height")]);
        let file = l.file("draft");
        let out = json(&dir, &["--exists", &file]);
        assert_eq!(names(&out, "by_shape"), ["collect"], "{}: {out}", l.id);
        assert_eq!(names(&out, "too_small"), ["height"], "{}: {out}", l.id);
        let text = std::fs::read_to_string(dir.join(&file)).unwrap();
        let over_mcp = mcp(&dir, "mcview_exists", json!({"content": text, "path": file}));
        assert_eq!(over_mcp["too_small"], out["too_small"], "{}: {over_mcp}", l.id);
        let (code, _, err) = run(&dir, &["--exists", &file]);
        assert_eq!(code, 0);
        assert!(err.contains("1 function(s) too small to compare by shape") && err.contains("height"), "{}: {err}", l.id);
    }
}

#[test]
fn a_small_function_with_the_same_shape_and_other_names_is_not_a_copy() {
    for l in langs() {
        let dir = l.project("distinta", ".", &[(l.small)("gather")]);
        l.put(&dir, "draft", &[(l.small_other_refs)("sweep")]);
        let out = json(&dir, &["--exists", &l.file("draft")]);
        assert!(names(&out, "by_shape").is_empty(), "{}: {out}", l.id);
        let diff = json(&dir, &["--diff", "HEAD"]);
        assert!(names(&diff, "duplicacion_introducida").is_empty(), "{}: {diff}", l.id);
        assert_eq!(names(&diff, "too_small"), ["sweep"], "{}: {diff}", l.id);
        let (_, text, _) = run(&dir, &["--diff", "HEAD"]);
        assert!(text.contains("1 function(s) too small to compare by shape"), "{}: {text}", l.id);
    }
}

#[test]
fn diff_reports_a_copy_big_or_small() {
    for l in langs() {
        let dir = l.project("copia", ".", &[(l.big)("gather"), (l.small)("sweep")]);
        l.put(&dir, "extra", &[(l.big)("collect"), (l.small)("brush")]);
        let diff = json(&dir, &["--diff", "HEAD"]);
        let mut dup = names(&diff, "duplicacion_introducida");
        dup.sort();
        assert_eq!(dup, ["brush", "collect"], "{}: {diff}", l.id);
        assert!(names(&diff, "too_small").is_empty(), "{}: {diff}", l.id);
    }
}

#[test]
fn code_that_moved_into_a_new_function_is_not_a_duplicate() {
    for l in langs() {
        // The old function keeps its name and now calls the new one.
        let dir = l.project("extraida", ".", &[(l.big)("gather"), (l.small)("sweep")]);
        l.put(&dir, "old", &[(l.delegate)("gather", "collect"), (l.delegate)("sweep", "brush")]);
        l.put(&dir, "extra", &[(l.big)("collect"), (l.small)("brush")]);
        let diff = json(&dir, &["--diff", "HEAD"]);
        assert!(names(&diff, "duplicacion_introducida").is_empty(), "{}: {diff}", l.id);
        assert_eq!(diff["movidas"], 2, "{}: {diff}", l.id);
        assert!(!names(&diff, "too_small").contains(&"brush".to_owned()), "{}: {diff}", l.id);
    }
}

#[test]
fn a_copy_is_reported_although_the_original_was_edited_in_the_same_change() {
    for l in langs() {
        let dir = l.project("editada", ".", &[(l.big)("gather"), (l.small)("sweep")]);
        let edited = [(l.big)("gather"), (l.small)("sweep")].concat().replace("shape(", "contour(");
        l.put(&dir, "old", &[edited]);
        l.put(&dir, "extra", &[(l.big)("collect"), (l.small)("brush")]);
        let diff = json(&dir, &["--diff", "HEAD"]);
        let mut dup = names(&diff, "duplicacion_introducida");
        dup.sort();
        assert_eq!(dup, ["brush", "collect"], "{}: {diff}", l.id);
    }
}

#[test]
fn a_project_that_raised_the_minimum_does_not_hear_of_small_copies() {
    for l in langs() {
        let dir = l.project("minimo", ".", &[(l.small)("gather")]);
        let mut toml = std::fs::read_to_string(dir.join("mcview.toml")).unwrap();
        toml.push_str("\n[duplicates]\nmin_statements = 6\n");
        write(&dir, "mcview.toml", &toml);
        git_en(&dir, &["commit", "-qam", "minimum"]);
        l.put(&dir, "draft", &[(l.small)("collect")]);
        let out = json(&dir, &["--exists", &l.file("draft")]);
        assert!(names(&out, "by_shape").is_empty(), "{}: {out}", l.id);
        assert_eq!(names(&out, "too_small"), ["collect"], "{}: {out}", l.id);
        let diff = json(&dir, &["--diff", "HEAD"]);
        assert!(names(&diff, "duplicacion_introducida").is_empty(), "{}: {diff}", l.id);
        assert_eq!(names(&diff, "too_small"), ["collect"], "{}: {diff}", l.id);
    }
}
