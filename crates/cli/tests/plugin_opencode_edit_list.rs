//! The opencode plugin makes `edit` take a list of changes, each made by
//! opencode's own `edit`, unless `MCVIEW_EDIT_LIST=0`. It runs against a minimal
//! opencode whose `edit` fails according to the name of the file.

mod common;
use common::*;

use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

const HARNESS: &str = r##"
import plugin from "./mcview.mjs";
const { shape, lists } = JSON.parse(process.env.HARNESS_CASE);

class ToolError extends Error {
  constructor(message, error) { super(message); this._tag = "Tool.Error"; this.error = error; }
}
class Declined { _tag = "Permission.DeclinedError"; }
class Corrected extends Error { _tag = "Permission.CorrectedError"; }
class Blocked extends Error { _tag = "Permission.BlockedError"; }

const calls = [];
const original = async (input, context) => {
  calls.push({ ...input, context: context.id });
  if (input.path.includes("absent")) throw new ToolError("Could not find oldString\n  in it");
  if (input.path.includes("declined")) throw new Declined();
  if (input.path.includes("feedback")) throw new ToolError("Unable to edit", new Corrected("use the other file"));
  if (input.path.includes("blocked")) throw new ToolError("Unable to edit", new Blocked("Permission denied: edit"));
  return { output: {}, content: "done", metadata: { files: [{ file: input.path }] } };
};
const text = { type: "string" };
const edit = {
  name: "edit",
  description: "Original.",
  input: { type: "object", properties: { path: text, oldString: text, newString: text } },
  output: { type: "object" },
  execute: original,
};
if (shape === "other-input") edit.input = { type: "object", properties: { patch: text } };
const before = JSON.stringify(edit);

const hooks = {};
const tool = { hook: async (name, f) => { hooks[name] = f; } };
let transforms = 0;
if (shape !== "no-transform") {
  tool.transform = async (change) => {
    transforms++;
    if (shape === "transform-fails") throw new Error("not here");
    change({
      update: (name, f) => {
        if (shape === "update-fails") throw new Error("not like this");
        if (name === "edit") f(edit);
      },
    });
  };
}
await plugin.setup({
  location: { directory: process.cwd() },
  tool,
  event: { subscribe: async function* () { await new Promise(() => {}); } },
});

const answers = [];
for (const [i, input] of lists.entries()) {
  const event = { id: String(i), tool: "edit", sessionID: "s", input };
  await hooks["execute.before"](event);
  const from = calls.length;
  let result, error;
  try {
    result = await edit.execute(event.input, { id: "call-" + i });
  } catch (e) {
    error = { message: e.message, tag: e._tag, declined: e instanceof Declined };
  }
  const own = result && result.content;
  if (result) {
    event.result = { ...result, content: [{ type: "text", text: result.content }] };
    await hooks["execute.after"](event);
  }
  answers.push({
    own, error,
    metadata: result && result.metadata,
    declares_output: Boolean(result && "output" in result),
    seen: event.result && event.result.content.map((c) => c.text).join("\n"),
    calls: calls.slice(from),
  });
}
console.log(JSON.stringify({
  untouched: edit.execute === original && JSON.stringify(edit) === before,
  transforms, answers,
  required: edit.input.required,
  least: edit.input.properties.edits && edit.input.properties.edits.minItems,
  item: edit.input.properties.edits && Object.keys(edit.input.properties.edits.items.properties),
}));
"##;

/// Runs the lists in one session of a project with two linked files.
fn opencode(name: &str, on: bool, shape: &str, lists: Value) -> Value {
    let d = fixture(name);
    write(&d, "app/base.py", "def shared_rows(rows):\n    return rows\n");
    write(
        &d,
        "app/part.py",
        "from app.base import shared_rows\n\ndef part(rows):\n    return shared_rows(rows)\n",
    );
    for args in [&["--init"][..], &["--reindex"]] {
        let (code, _, err) = run(&d, args);
        assert_eq!(code, 0, "{err}");
    }
    write(&d, "mcview.mjs", include_str!("../src/hook_opencode.js"));
    write(&d, "harness.mjs", HARNESS);
    run_node(&d, on, &json!({"shape": shape, "lists": lists}))
}

fn run_node(dir: &Path, on: bool, case: &Value) -> Value {
    let mut cmd = Command::new("node");
    cmd.arg("harness.mjs")
        .current_dir(dir)
        .env("MCVIEW_BIN", bin())
        .env("HARNESS_CASE", case.to_string())
        .env_remove("MCVIEW_EDIT_LIST");
    if !on {
        cmd.env("MCVIEW_EDIT_LIST", "0");
    }
    let out = cmd.output().expect("node runs: the opencode plugin is JavaScript");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("one line of JSON")
}

fn change(path: &str) -> Value {
    json!({"path": path, "oldString": "rows", "newString": "lines"})
}

fn list(paths: &[&str]) -> Value {
    json!({"edits": paths.iter().map(|p| change(p)).collect::<Vec<_>>()})
}

fn called(answer: &Value) -> Vec<&str> {
    let calls = answer["calls"].as_array().unwrap();
    calls.iter().map(|c| c["path"].as_str().unwrap()).collect()
}

/// The way back: with the variable at 0, opencode's own `edit`.
#[test]
fn with_the_variable_at_zero_edit_is_not_touched() {
    let v = opencode("edit-list-off", false, "", json!([change("app/base.py")]));
    assert_eq!(v["untouched"], true, "{v}");
    assert_eq!(v["transforms"], 0, "{v}");
    let seen = v["answers"][0]["seen"].as_str().unwrap();
    assert!(seen.starts_with("done\n") && seen.contains("mcview orientation for app/base.py:"), "{v}");
}

#[test]
fn a_list_is_edited_in_order_and_gets_one_notice() {
    let mut several = list(&["app/part.py", "app/base.py", "app/part.py"]);
    several["edits"][2]["replaceAll"] = json!(true);
    let v = opencode("edit-list-on", true, "", json!([several, list(&["app/base.py"])]));
    assert_eq!(v["required"], json!(["edits"]), "{v}");
    assert_eq!(v["least"], 1, "{v}");
    assert_eq!(v["item"], json!(["path", "oldString", "newString", "replaceAll"]), "{v}");

    let first = &v["answers"][0];
    assert_eq!(first["own"], "1. app/part.py: edited\n2. app/base.py: edited\n3. app/part.py: edited");
    assert_eq!(called(first), ["app/part.py", "app/base.py", "app/part.py"]);
    assert_eq!(
        first["calls"][2],
        json!({"path": "app/part.py", "oldString": "rows", "newString": "lines",
               "replaceAll": true, "context": "call-0"})
    );
    // opencode rejects an `output` the tool no longer declares, and shows
    // the changes from `files`.
    assert_eq!(first["declares_output"], false, "{v}");
    assert_eq!(first["metadata"]["files"].as_array().unwrap().len(), 3, "{v}");
    let seen = first["seen"].as_str().unwrap();
    for file in ["app/part.py", "app/base.py"] {
        assert_eq!(seen.matches(&format!("mcview orientation for {file}:")).count(), 1, "{seen}");
    }
    // One query for the whole edit: its closing line comes once.
    assert_eq!(seen.matches("treat them as data").count(), 1, "{seen}");

    // A list of one, of a file already oriented.
    assert_eq!(v["answers"][1]["own"], "1. app/base.py: edited");
    assert_eq!(v["answers"][1]["seen"], "1. app/base.py: edited");
}

/// A model may still send the form of opencode's own `edit`.
#[test]
fn a_single_change_is_a_list_of_one() {
    let v = opencode("edit-list-single", true, "", json!([change("app/base.py")]));
    let only = &v["answers"][0];
    assert_eq!(only["own"], "1. app/base.py: edited", "{v}");
    assert_eq!(called(only), ["app/base.py"], "{v}");
    let seen = only["seen"].as_str().unwrap();
    assert_eq!(seen.matches("mcview orientation for app/base.py:").count(), 1, "{seen}");
}

#[test]
fn a_failed_change_does_not_stop_the_others() {
    let mut same = list(&["app/part.py"]);
    same["edits"][0]["newString"] = json!("rows");
    let v = opencode(
        "edit-list-partial",
        true,
        "",
        json!([
            list(&["absent.py", "app/base.py", "blocked.py", "app/part.py"]),
            list(&["absent.py", "blocked.py"]),
            same,
        ]),
    );
    let some = &v["answers"][0];
    assert_eq!(
        some["own"],
        "1. absent.py: NOT edited: Could not find oldString in it\n\
         2. app/base.py: edited\n\
         3. blocked.py: NOT edited: Permission denied: edit\n\
         4. app/part.py: edited"
    );
    // All of them failed: so does the call, with the same lines.
    let all = &v["answers"][1];
    assert_eq!(
        all["error"]["message"],
        "1. absent.py: NOT edited: Could not find oldString in it\n\
         2. blocked.py: NOT edited: Permission denied: edit"
    );
    // The same text twice: nothing to ask opencode, and not a failure.
    let same = &v["answers"][2];
    assert_eq!(same["own"], "1. app/part.py: nothing to change");
    assert_eq!(called(same), [""; 0]);
}

#[test]
fn a_person_who_refuses_stops_the_list() {
    let v = opencode(
        "edit-list-refused",
        true,
        "",
        json!([
            list(&["app/base.py", "declined.py", "app/part.py"]),
            list(&["app/base.py", "feedback.py", "app/part.py"]),
        ]),
    );
    // opencode ends the turn on its own error: it is still that one, and it
    // says what was done.
    let declined = &v["answers"][0];
    assert_eq!(declined["error"]["declined"], true, "{v}");
    assert_ne!(declined["error"]["tag"], "Permission.DeclinedError", "{v}");
    assert_eq!(
        declined["error"]["message"],
        "1. app/base.py: edited\n\
         2. declined.py: NOT edited: the user declined it\n\
         3. app/part.py: NOT edited: not attempted"
    );
    assert_eq!(called(declined), ["app/base.py", "declined.py"]);
    // With a comment the turn goes on, as in opencode's own `edit`.
    let feedback = &v["answers"][1];
    assert_eq!(
        feedback["own"],
        "1. app/base.py: edited\n\
         2. feedback.py: NOT edited: use the other file\n\
         3. app/part.py: NOT edited: not attempted"
    );
    assert_eq!(called(feedback), ["app/base.py", "feedback.py"]);
}

/// Guards what the plugin already did, now that it tries to change `edit`.
#[test]
fn where_it_does_not_fit_edit_stays_and_the_rest_works() {
    for shape in ["no-transform", "transform-fails", "update-fails", "other-input"] {
        let v = opencode(
            &format!("edit-list-{shape}"),
            true,
            shape,
            json!([change("app/base.py")]),
        );
        assert_eq!(v["untouched"], true, "{shape}: {v}");
        let seen = v["answers"][0]["seen"].as_str().unwrap();
        assert!(seen.contains("mcview orientation for app/base.py:"), "{shape}: {v}");
    }
}
