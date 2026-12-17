//! T-RUST-19CJ: `exists` reads a candidate in its own language (it used to
//! read every file as Python and answer «nothing similar among the 0
//! symbols analyzed» for Rust), an extension no language reads is an error,
//! and `mcview_exists` / `mcview_diff` answer over MCP instead of a stub.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const RUST_TOTAL: &str = "pub fn total(items: &[u32]) -> u32 {\n\
    let mut sum = 0;\n\
    for item in items {\n\
        if *item > 10 {\n\
            sum += item * 2;\n\
        } else {\n\
            sum += item;\n\
        }\n\
    }\n\
    let extra = sum / 3;\n\
    sum + extra\n\
}\n";

const TS_TOTAL: &str = "export function total(items: number[]): number {\n\
  let sum = 0;\n\
  for (const item of items) {\n\
    if (item > 10) {\n\
      sum += item * 2;\n\
    } else {\n\
      sum += item;\n\
    }\n\
  }\n\
  const extra = sum / 3;\n\
  return sum + extra;\n\
}\n";

fn git(d: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(d)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "git {args:?}");
}

/// A git repository with `files`, `mcview --init` and one commit.
fn project(name: &str, files: &[(&str, &str)]) -> Dir {
    let d = std::env::temp_dir().join(format!("mcview-19cj-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    for (p, t) in files {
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
    git(&d, &["init", "-q"]);
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "base"]);
    Dir(d)
}

fn rust_project(name: &str) -> Dir {
    project(
        name,
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            ("src/lib.rs", "pub mod sums;\n"),
            ("src/sums.rs", RUST_TOTAL),
        ],
    )
}

fn exists(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .arg("--exists")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn rust_candidate_finds_the_same_shape() {
    let p = rust_project("rs");
    let cand = RUST_TOTAL.replace("total", "suma_otra");
    std::fs::write(p.0.join("src/nuevo.rs"), cand).unwrap();
    let (code, out, err) = exists(&p.0, &["src/nuevo.rs", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["new"], 1, "{v}");
    let shapes = v["by_shape"].as_array().unwrap();
    assert!(
        shapes.iter().any(|s| s["already_in"].as_str().unwrap().starts_with("src/sums.rs")),
        "the copy of `total` is found by shape: {v}"
    );
}

#[test]
fn typescript_candidate_finds_the_same_shape() {
    let p = project(
        "ts",
        &[
            ("package.json", "{\"name\": \"fx\", \"version\": \"0.0.0\"}\n"),
            ("src/sums.ts", TS_TOTAL),
        ],
    );
    std::fs::write(p.0.join("src/nuevo.ts"), TS_TOTAL.replace("total", "otra")).unwrap();
    let (code, out, err) = exists(&p.0, &["src/nuevo.ts", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(
        v["by_shape"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["already_in"].as_str().unwrap().starts_with("src/sums.ts")),
        "{v}"
    );
}

#[test]
fn stdin_takes_the_language_from_lang() {
    let p = rust_project("stdin");
    let mut child = Command::new(bin())
        .args(["--exists", "-", "--lang", "rust", "--json"])
        .current_dir(&p.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"fn total(a: u32) -> u32 { a }\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        v["by_name"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["name"] == "total"),
        "{v}"
    );
}

#[test]
fn an_extension_no_language_reads_exits_2() {
    let p = rust_project("ext");
    std::fs::write(p.0.join("notes.md"), "# notes\n").unwrap();
    let (code, out, err) = exists(&p.0, &["notes.md"]);
    assert_eq!(code, 2, "stdout: {out}");
    assert!(err.contains("no language reads «.md» files"), "{err}");
    assert!(!out.contains("nothing similar"), "{out}");
}

#[test]
fn a_candidate_without_symbols_says_so() {
    let p = rust_project("vacio");
    std::fs::write(p.0.join("src/vacio.rs"), "// nothing here\n").unwrap();
    let (code, out, _) = exists(&p.0, &["src/vacio.rs"]);
    assert_eq!(code, 0);
    assert!(out.contains("no rust functions or classes found"), "{out}");
}

struct Server {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
}

impl Server {
    fn start(cwd: &Path) -> Server {
        let mut child = Command::new(bin())
            .arg("--mcp")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut s = Server { child, stdin, stdout };
        s.send(&json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}));
        s
    }

    fn send(&mut self, msg: &Value) -> Value {
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    /// The tool's payload; `Err(text)` when the result is `isError`.
    fn call(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let r = self.send(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":name,"arguments":args}}));
        let text = r["result"]["content"][0]["text"].as_str().unwrap().to_owned();
        if r["result"]["isError"] == true {
            return Err(text);
        }
        Ok(serde_json::from_str(&text).unwrap())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[test]
fn mcp_exists_and_diff_answer() {
    let p = rust_project("mcp");
    let mut srv = Server::start(&p.0);

    let e = srv
        .call(
            "mcview_exists",
            json!({"content": RUST_TOTAL.replace("total", "otra"), "path": "src/x.rs"}),
        )
        .unwrap();
    assert!(e.get("error").is_none(), "no stub: {e}");
    assert_eq!(e["language"], "rust", "{e}");
    assert!(!e["by_shape"].as_array().unwrap().is_empty(), "{e}");

    std::fs::write(
        p.0.join("src/sums.rs"),
        format!("{RUST_TOTAL}\npub fn doble(a: u32) -> u32 {{\n    a * 2\n}}\n"),
    )
    .unwrap();
    let d = srv.call("mcview_diff", json!({"ref": "HEAD"})).unwrap();
    assert!(d.get("error").is_none(), "no stub: {d}");
    assert_eq!(d["ref"], "HEAD");
    assert_eq!(d["net_total"], 1, "one function added: {d}");

    let bad = srv.call("mcview_exists", json!({"content": "x", "path": "a.md"}));
    assert!(bad.unwrap_err().contains("no language reads"));
}
