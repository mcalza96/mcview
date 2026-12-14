//! Candados de T-RUST-17B (desvíos de primitiva, etapa 1 de D-19).
//!
//! Solo Superficie estable: el binario compilado sobre fixtures
//! sintéticas, con aserciones sobre el RESULTADO (filas listadas, mensaje
//! de no declaradas). En main estos tests fallan por aserción (el flag
//! `--primitives` y la herramienta `mcview_primitives` no existen), nunca
//! por error de compilación ni de import.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn fixture(name: &str, with_primitives: bool) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-prim-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    let mut toml = "[project]\nname = \"prim\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n\n\
         [modules]\n\"App\" = [\"src/\"]\n"
        .to_owned();
    if with_primitives {
        toml.push_str(
            "\n[primitives.pid_alive]\ncanonical = \"canon::viva\"\n\
             raw = [\"nix::sys::signal::kill\", \"Command::new(\\\"kill\\\")\"]\n",
        );
    }
    fs::write(dir.join("mcview.toml"), toml).unwrap();
    fs::write(
        dir.join("src").join("canon.rs"),
        "use nix::sys::signal::kill;\nuse nix::unistd::Pid;\n\
         pub fn viva(pid: i32) -> bool {\n    kill(Pid::from_raw(pid), None).is_ok()\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("src").join("desvio.rs"),
        "use nix::sys::signal::kill;\nuse nix::unistd::Pid;\n\
         pub fn vivo(pid: i32) -> bool {\n    kill(Pid::from_raw(pid), None).is_ok()\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("src").join("casp.rs"),
        "use std::process::Command;\n\
         pub fn vivo_shell(pid: i32) -> bool {\n    Command::new(\"kill\").args([\"-0\", &pid.to_string()]).status().is_ok()\n}\n\
         pub fn lista() -> bool {\n    Command::new(\"ps\").output().is_ok()\n}\n",
    )
    .unwrap();
    dir
}

fn run(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(dir)
        .env("MCVIEW_EXTRACT_NO_CACHE", "1")
        .output()
        .expect("mcview binary runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn desvio_por_ruta_sale() {
    let dir = fixture("ruta", true);
    let (code, out, _) = run(&dir, &["--primitives"]);
    assert_eq!(code, 0, "exit 0 con [primitives]");
    assert!(
        out.contains("src/desvio.rs:3") && out.contains("vivo"),
        "el desvío por ruta de llamada sale: {out}"
    );
}

#[test]
fn canonico_no_sale() {
    let dir = fixture("canon", true);
    let (code, out, _) = run(&dir, &["--primitives"]);
    assert_eq!(code, 0, "exit 0 con [primitives]");
    assert!(
        !out.contains("src/canon.rs:"),
        "el canónico no sale aunque use el marcador crudo: {out}"
    );
}

#[test]
fn desvio_por_comando_con_literal_sale_y_ps_no() {
    let dir = fixture("casp", true);
    let (code, out, _) = run(&dir, &["--primitives"]);
    assert_eq!(code, 0, "exit 0 con [primitives]");
    assert!(
        out.contains("src/casp.rs:2") && out.contains("vivo_shell"),
        "Command::new(\"kill\") sale (llamada + literal): {out}"
    );
    assert!(
        !out.contains("src/casp.rs:5"),
        "Command::new(\"ps\") no sale (el literal manda): {out}"
    );
}

#[test]
fn sin_primitives_dice_no_declaradas() {
    let dir = fixture("nada", false);
    let (code, out, _) = run(&dir, &["--primitives"]);
    assert_eq!(code, 0, "exit 0 también sin [primitives]");
    assert!(
        out.contains("no hay primitivas declaradas"),
        "sin [primitives], mensaje de no declaradas: {out}"
    );
}

#[test]
fn json_declara_y_lista() {
    let dir = fixture("json", true);
    let (code, out, _) = run(&dir, &["--primitives", "--json"]);
    assert_eq!(code, 0, "exit 0 con --json");
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout es JSON");
    assert_eq!(v["declared"], serde_json::json!(["pid_alive"]));
    let nombres: Vec<&str> = v["deviations"]
        .as_array()
        .expect("deviations array")
        .iter()
        .map(|d| d["name"].as_str().unwrap())
        .collect();
    assert!(nombres.contains(&"vivo"), "el desvío sale en JSON: {v}");
    assert!(
        !nombres.contains(&"viva"),
        "el canónico no sale en JSON: {v}"
    );
}

struct Server {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
}

impl Server {
    fn start(cwd: &std::path::Path) -> Server {
        let mut child = Command::new(bin())
            .arg("--mcp")
            .current_dir(cwd)
            .env("MCVIEW_EXTRACT_NO_CACHE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("mcview --mcp runs");
        let stdin = child.stdin.take().expect("stdin piped");
        let stdout = BufReader::new(child.stdout.take().expect("stdout piped"));
        Server {
            child,
            stdin,
            stdout,
        }
    }

    fn call(&mut self, id: u32, name: &str) -> serde_json::Value {
        let req = serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": {}},
        });
        writeln!(self.stdin, "{}", req).expect("write to server");
        self.stdin.flush().expect("flush to server");
        let mut buf = String::new();
        let n = self.stdout.read_line(&mut buf).expect("read from server");
        assert!(n > 0, "server closed stdout");
        let resp: serde_json::Value = serde_json::from_str(&buf).expect("server speaks JSON lines");
        let text = resp["result"]["content"][0]["text"]
            .as_str()
            .expect("result text");
        serde_json::from_str(text).expect("payload is JSON")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn mcp_primitives_lista_desvio_sin_canonico() {
    let dir = fixture("mcp", true);
    let mut srv = Server::start(&dir);
    let payload = srv.call(2, "mcview_primitives");
    assert_eq!(payload["declared"], serde_json::json!(["pid_alive"]));
    let filas = payload["deviations"].as_array().expect("deviations array");
    assert!(!filas.is_empty(), "hay desvíos: {payload}");
    assert!(
        filas.iter().any(|d| d["name"] == "vivo"
            && d["file"] == "src/desvio.rs"
            && d["marker"] == "nix::sys::signal::kill"),
        "el desvío sale por MCP: {payload}"
    );
    assert!(
        filas.iter().any(|d| d["name"] == "vivo_shell"),
        "el desvío con literal sale por MCP: {payload}"
    );
    assert!(
        filas.iter().all(|d| d["name"] != "viva"),
        "el canónico no sale por MCP: {payload}"
    );
    assert!(
        payload["caveat"].as_str().is_some(),
        "el caveat viaja con la respuesta: {payload}"
    );
}
