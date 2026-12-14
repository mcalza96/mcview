//! Candados de desvíos de primitiva (T-RUST-17B, etapa 1 de D-19).
//!
//! Fixture sintética con nombres inventados: un canónico que usa el marcador
//! crudo y no debe salir, un desvío por ruta completa y otro por literal
//! `Command::new("kill")`. En main estos tests compilan y fallan por
//! aserción sobre la salida (la bandera/la herramienta no existen).

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn fixture(name: &str, con_primitivas: bool) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-prim-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    let primitivas = if con_primitivas {
        "\n[primitives.pid_alive]\n\
         canonical = \"relay_core::proceso::viva\"\n\
         raw = [\"nix::sys::signal::kill\", \"Command::new(\\\"kill\\\")\"]\n"
    } else {
        ""
    };
    fs::write(
        dir.join("mcview.toml"),
        format!(
            "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
             [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n\n\
             [modules]\n\"App\" = [\"src/\"]\n{primitivas}"
        ),
    )
    .unwrap();
    fs::write(
        dir.join("src/proceso.rs"),
        "pub fn viva(pid: i32) -> bool {\n    \
         nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/daemon.rs"),
        "pub fn vivo(pid: i32) -> bool {\n    \
         nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok()\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/consumidor.rs"),
        "pub trait Maquina {\n    fn vivo(&self, pid: i32) -> bool;\n}\n\n\
         pub struct Real;\n\n\
         impl Maquina for Real {\n    fn vivo(&self, pid: i32) -> bool {\n        \
         std::process::Command::new(\"kill\")\n            \
         .args([\"-0\", &pid.to_string()])\n            \
         .status()\n            \
         .map(|s| s.success())\n            \
         .unwrap_or(false)\n    }\n}\n",
    )
    .unwrap();
    dir
}

#[test]
fn desvio_sale_y_canonico_no() {
    let dir = fixture("desvio", true);
    let out = Command::new(bin())
        .arg("--primitives")
        .current_dir(&dir)
        .output()
        .expect("mcview --primitives runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "salida: {stdout}");
    assert!(stdout.contains("daemon.rs"), "desvío por ruta: {stdout}");
    assert!(
        stdout.contains("consumidor.rs"),
        "desvío por literal: {stdout}"
    );
    assert!(
        !stdout.contains("proceso.rs"),
        "el canónico no sale: {stdout}"
    );
}

#[test]
fn sin_primitivas_declaradas_mensaje() {
    let dir = fixture("sin", false);
    let out = Command::new(bin())
        .arg("--primitives")
        .current_dir(&dir)
        .output()
        .expect("mcview --primitives runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "salida: {stdout}");
    assert!(
        stdout.contains("no hay primitivas declaradas"),
        "mensaje de no declaradas: {stdout}"
    );
}

// --------------------------------------------------------------------- MCP

struct Server {
    child: Child,
    stdin: ChildStdin,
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
            .expect("mcview --mcp runs");
        let stdin = child.stdin.take().expect("stdin piped");
        let stdout = BufReader::new(child.stdout.take().expect("stdout piped"));
        Server {
            child,
            stdin,
            stdout,
        }
    }

    fn send(&mut self, line: &str) -> serde_json::Value {
        writeln!(self.stdin, "{line}").expect("write to server");
        self.stdin.flush().expect("flush to server");
        let mut buf = String::new();
        let n = self.stdout.read_line(&mut buf).expect("read from server");
        assert!(n > 0, "server closed stdout");
        serde_json::from_str(&buf).expect("server speaks JSON lines")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn mcp_lista_desvios_y_no_el_canonico() {
    let dir = fixture("mcp", true);
    let mut srv = Server::start(&dir);
    let payload = srv.send(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
    let tools = payload["result"]["tools"].as_array().expect("tools array");
    assert!(
        tools.iter().any(|t| t["name"] == "mcview_primitives"),
        "mcview_primitives en tools/list"
    );
    let resp = srv.send(
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"mcview_primitives","arguments":{}}}"#,
    );
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .expect("result text");
    assert!(text.contains("daemon.rs"), "desvío en MCP: {text}");
    assert!(text.contains("consumidor.rs"), "literal en MCP: {text}");
    assert!(
        !text.contains("proceso.rs"),
        "canónico fuera en MCP: {text}"
    );
}
