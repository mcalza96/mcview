//! Regression locks for the MCP stdio server (`mcview --mcp`, T-RUST-08).
//!
//! Each test drives the built binary over stdio with real JSON-RPC lines
//! and asserts on the parsed RESULT (exact shapes/messages), including the
//! cache behaviour of a long-lived server: editing `mcview.toml` must be
//! picked up by the next call (mtime invalidation, as in `mcp_server.py`).

mod common;
use common::*;

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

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

    fn call(&mut self, id: u32, name: &str, arguments: serde_json::Value) -> serde_json::Value {
        let req = serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        });
        let resp = self.send(&req.to_string());
        payload(&resp)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The parsed payload inside a `tools/call` result text.
fn payload(resp: &serde_json::Value) -> serde_json::Value {
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .expect("result text");
    serde_json::from_str(text).expect("payload is JSON")
}

fn fixture(name: &str) -> Dir {
    let dir = common::fixture(&format!("mcp-{name}"));
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("main.py"),
        "def main():\n    helper()\n\ndef helper():\n    return 1\n",
    )
    .unwrap();
    dir
}

#[test]
fn initialize_and_tools_list_keep_the_contract() {
    let dir = fixture("init");
    let mut srv = Server::start(&dir);
    let init = srv.send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#);
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(init["result"]["serverInfo"]["name"], "mcview");
    assert_eq!(init["result"]["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        init["result"]["capabilities"]["tools"],
        serde_json::json!({})
    );
    let instructions = init["result"]["instructions"]
        .as_str()
        .expect("instructions");
    assert!(instructions.starts_with("# mcview — structural understanding"));
    // Clients cut long server instructions (measured: ~4.9k characters reached
    // the agent, and `ask_the_user` was past the cut). Keep the whole text, and
    // with it the stop rule and the caveats, well inside that.
    assert!(instructions.chars().count() < 3500, "{}", instructions.chars().count());
    for must in ["ask_the_user", "caveat", "mcview_exists", "mcview_orient", "DEAD_CANDIDATE"] {
        assert!(instructions.contains(must), "instructions lost {must}");
    }

    let list = srv.send(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
    let tools = list["result"]["tools"].as_array().expect("tools array");
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "mcview_orient",
            "mcview_process",
            "mcview_route",
            "mcview_exists",
            "mcview_blueprint",
            "mcview_map",
            "mcview_status",
            "mcview_locks",
            "mcview_primitives",
            "mcview_seams",
            "mcview_diff",
            "mcview_init",
            "mcview_duplicates",
            "mcview_latency",
            "mcview_calls",
        ]
    );
    let orient = &tools[0];
    assert_eq!(
        orient["inputSchema"]["required"],
        serde_json::json!(["target"])
    );
    assert!(orient["description"]
        .as_str()
        .unwrap()
        .contains("PRIMARY TOOL"));
    // T-RUST-19DL: la forma del target se nombra en inglés y con la sintaxis
    // del producto (`path::symbol` / `path:line`) en las tools que la aceptan.
    for tool in [orient, &tools[1]] {
        assert!(
            tool["inputSchema"]["properties"]["target"]["description"]
                .as_str()
                .unwrap()
                .contains("path::symbol"),
            "{} nombra las formas del target",
            tool["name"]
        );
    }
}

#[test]
fn duplicates_tool_lists_all_and_filters_by_target() {
    // T-RUST-17A: mcview_duplicates sin target = proyecto entero;
    // con target = solo los que lo tocan; target malo = error sin adivinar.
    let dir = fixture("duplicates");
    fs::write(
        dir.join("app").join("a.py"),
        "def first():\n    x = compute(1)\n    y = compute(2)\n    total = x + y\n    return total\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("b.py"),
        "def second():\n    a = compute(9)\n    b = compute(8)\n    s = a + b\n    return s\n",
    )
    .unwrap();
    let mut srv = Server::start(&dir);
    let p = srv.call(1, "mcview_duplicates", serde_json::json!({}));
    assert_eq!(p["project"], "mini", "proyecto: {p}");
    assert_eq!(p["target"], serde_json::Value::Null);
    assert_eq!(p["type12_grupos"], 1, "un grupo idéntico: {p}");
    assert_eq!(p["total"], 1, "total: {p}");
    assert_eq!(
        p["type12"][0]["symbols"].as_array().map(|a| a.len()),
        Some(2),
        "ambos lugares: {p}"
    );

    let p = srv.call(2, "mcview_duplicates", serde_json::json!({"target": "App"}));
    assert_eq!(p["target"], "App");
    assert_eq!(p["total"], 1, "con target App: {p}");

    let p = srv.call(
        3,
        "mcview_duplicates",
        serde_json::json!({"target": "no-existe-xyz"}),
    );
    assert!(
        p["error"].as_str().is_some_and(|e| e.contains("no-existe-xyz")),
        "target malo nombra el error: {p}"
    );
}

#[test]
fn unknown_method_and_unknown_tool_errors() {
    let dir = fixture("errors");
    let mut srv = Server::start(&dir);
    let resp = srv.send(r#"{"jsonrpc":"2.0","id":7,"method":"bogus/method"}"#);
    assert_eq!(resp["error"]["code"], -32601);
    assert_eq!(resp["error"]["message"], "method not found: bogus/method");

    let p = srv.call(8, "nope", serde_json::json!({}));
    assert_eq!(p["error"], "unknown tool: nope");
    assert!(
        p.get("_seconds").is_some(),
        "timing field present like Python"
    );
}

#[test]
fn missing_target_is_an_iserror_keyerror() {
    let dir = fixture("keyerr");
    let mut srv = Server::start(&dir);
    let req = serde_json::json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "mcview_orient", "arguments": {}},
    });
    let resp = srv.send(&req.to_string());
    assert_eq!(resp["result"]["isError"], true);
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("KeyError: 'target'"),
        "first line is the Python KeyError, fue: {text:?}"
    );
}

/// T-RUST-19DD: un target de `--orient` que no resuelve es un error, no un
/// orient vacío: rc=2 por CLI (mensaje en stderr, objeto con `error` en
/// `--json`) e `isError` por MCP. Un target válido sigue en rc=0.
#[test]
fn unresolved_orient_is_exit_2_over_cli_and_iserror_over_mcp() {
    let dir = fixture("orient-noresolve");

    let (code, _out, err) = run(&dir, &["--orient", "no-existe-xyz"]);
    assert_eq!(code, 2, "CLI: mismo código que los demás errores de uso");
    assert!(
        err.contains("did not resolve: no-existe-xyz"),
        "el mensaje va a stderr, fue: {err:?}"
    );

    let (code, out, _err) = run(&dir, &["--orient", "no-existe-xyz", "--json"]);
    assert_eq!(code, 2, "--json también sale con 2");
    let v: serde_json::Value = serde_json::from_str(&out).expect("--json mantiene su objeto");
    assert!(
        v["error"]
            .as_str()
            .is_some_and(|e| e.contains("no-existe-xyz")),
        "el objeto conserva el campo de error: {v}"
    );

    let (code, _out, _err) = run(&dir, &["--orient", "App"]);
    assert_eq!(code, 0, "un target válido sigue en 0");

    let mut srv = Server::start(&dir);
    let req = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "mcview_orient", "arguments": {"target": "no-existe-xyz"}},
    });
    let resp = srv.send(&req.to_string());
    assert_eq!(resp["result"]["isError"], true, "MCP: {resp}");
    let p = payload(&resp);
    assert!(
        p["error"]
            .as_str()
            .is_some_and(|e| e.contains("no-existe-xyz")),
        "el payload conserva el error: {p}"
    );

    let req = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "mcview_orient", "arguments": {"target": "App"}},
    });
    let resp = srv.send(&req.to_string());
    assert_ne!(
        resp["result"]["isError"], true,
        "un target válido no es error: {resp}"
    );
}

/// T-RUST-19DF: `mcview_orient` carries the same firm-user counts as
/// `--orient --json` for the same target.
#[test]
fn orient_payload_carries_the_same_firm_users_as_the_cli() {
    let dir = common::fixture("firmusers");
    for (p, t) in [
        (
            "Cargo.toml",
            "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        ("src/lib.rs", "pub mod dec;\npub mod app;\n"),
        ("src/dec.rs", "pub fn decide(x: u32) -> bool {\n    x > 2\n}\n"),
        (
            "src/app.rs",
            "use crate::dec::decide;\n\npub fn a() -> bool {\n    decide(1)\n}\n",
        ),
        (
            "tests/t.rs",
            "use fx::dec::decide;\n\n#[test]\nfn t() {\n    assert!(decide(3));\n}\n",
        ),
    ] {
        let path = dir.join(p);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, t).unwrap();
    }
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");

    let mut srv = Server::start(&dir);
    let p = srv.call(
        1,
        "mcview_orient",
        serde_json::json!({"target": "src/dec.rs"}),
    );

    let (code, out, _err) = run(&dir, &["--orient", "src/dec.rs", "--no-twins", "--json"]);
    assert_eq!(code, 0, "{out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("cli json");
    assert!(
        v["firm_users"].as_u64().unwrap_or(0) >= 1,
        "app.rs uses decide: {v}"
    );
    assert_eq!(p["firm_users"], v["firm_users"], "MCP vs CLI: {p} vs {v}");
    assert_eq!(
        p["firm_users_production"], v["firm_users_production"],
        "MCP vs CLI: {p} vs {v}"
    );
}

/// AUD-13: `mcview_orient` es la ficha de `--orient --json`, con los mismos
/// gemelos y homónimos, y trae `flow` solo cuando se pide.
#[test]
fn orient_tool_gives_the_same_brief_as_the_cli() {
    let dir = fixture("orientparity");
    let copy = |name: &str| {
        format!(
            "def {name}(x):\n    a = compute(x)\n    b = compute(a)\n    if a > b:\n        \
             return a\n    return a + b\n\ndef compute(x):\n    return x + 1\n"
        )
    };
    fs::write(dir.join("app/a.py"), copy("first")).unwrap();
    fs::write(dir.join("app/b.py"), copy("second")).unwrap();
    let mut srv = Server::start(&dir);
    let mut both = |target: &str, mut args: serde_json::Value, flags: &[&str]| {
        args["full"] = serde_json::json!(true);
        let mut p = srv.call(1, "mcview_orient", args);
        for own in ["_seconds", "caveat", "twins_caveat"] {
            p.as_object_mut().unwrap().remove(own);
        }
        let mut cmd = vec!["--orient", target, "--json"];
        cmd.extend(flags);
        let (code, out, _) = run(&dir, &cmd);
        assert_eq!(code, 0, "{out}");
        let cli: serde_json::Value = serde_json::from_str(&out).expect("cli json");
        assert_eq!(p, cli, "{target} {flags:?}");
        p
    };
    for target in ["App", "app/a.py", "first"] {
        let p = both(target, serde_json::json!({"target": target}), &["--no-twins"]);
        assert!(p.get("flow").is_none(), "sin pedirlo no hay flow: {p}");
        both(
            target,
            serde_json::json!({"target": target, "twins": true, "flow": true}),
            &["--flow"],
        );
    }
    let p = both("App", serde_json::json!({"target": "App", "twins": true}), &[]);
    assert!(!p["duplicates"].as_array().unwrap().is_empty(), "{p}");
    assert!(!p["public_functions"].as_array().unwrap().is_empty(), "{p}");
}

#[test]
fn map_and_status_payloads_on_fixture() {
    let dir = fixture("payloads");
    let mut srv = Server::start(&dir);
    let map = srv.call(1, "mcview_map", serde_json::json!({}));
    assert_eq!(map["project"], "mini");
    assert_eq!(
        map["caveat"]
            .as_str()
            .unwrap()
            .contains("STRUCTURAL CENTRALITY"),
        true
    );
    assert_eq!(map["files"][0]["file"], "app/main.py");
    assert!(
        map["files"][0].get("mass").is_none(),
        "mass stripped like Python"
    );

    let status = srv.call(2, "mcview_status", serde_json::json!({}));
    assert_eq!(status["project"], "mini");
    assert_eq!(status["symbols"], 2);
    assert_eq!(status["levels"]["ALIVE_PRODUCT"], 2);
    assert_eq!(status["levels"]["DEAD_CANDIDATE"], 0);
}

/// AUD-13: `mcview_status` lista las mismas filas que `--status --json`
/// (señal, estado y orden), cuenta aparte el generado y trae como campo el
/// aviso de config desfasada que la terminal da por stderr.
#[test]
fn status_tool_lists_the_same_rows_as_the_cli() {
    let dir = fixture("statusparity");
    fs::write(
        dir.join("app/a.py"),
        "def zeta():\n    return 2\n\ndef check_input():\n    return 3\n",
    )
    .unwrap();
    fs::write(dir.join("app/b_pb2.py"), "def made():\n    return 4\n").unwrap();
    // `app/main.py` queda como única raíz: lo demás está muerto.
    let toml = fs::read_to_string(dir.join("mcview.toml")).unwrap();
    fs::write(
        dir.join("mcview.toml"),
        toml.replace("dirs = [\"app/\"]", "dirs = [\"app/main.py\"]")
            .replace("[modules]", "[generated]\nfiles = [\"app/b_pb2.py\"]\n\n[modules]"),
    )
    .unwrap();
    // Una raíz que `--init` detecta y la config no declara.
    fs::write(dir.join("pyproject.toml"), "[project]\nname = \"app\"\n").unwrap();
    fs::write(
        dir.join("app/__init__.py"),
        "from .a import zeta\n__all__ = [\"zeta\"]\n",
    )
    .unwrap();
    let mut srv = Server::start(&dir);
    for level in ["DEAD_CANDIDATE", "ALIVE_PRODUCT"] {
        for limit in [0, 1, 25] {
            let p = srv.call(
                1,
                "mcview_status",
                serde_json::json!({"level": level, "limit": limit}),
            );
            let (code, out, err) = run(
                &dir,
                &["--status", level, "--limit", &limit.to_string(), "--json"],
            );
            assert_eq!(code, 0, "{err}");
            let cli: serde_json::Value = serde_json::from_str(&out).expect("cli json");
            assert_eq!(p["symbols"], cli, "{level} {limit}");
            let aviso = p["aviso_config"].as_str().expect("aviso de config desfasada");
            assert!(aviso.contains("hoy se detectan"), "{aviso}");
            assert!(err.contains(aviso), "{err}");
        }
    }
    let dead = srv.call(2, "mcview_status", serde_json::json!({"level": "DEAD_CANDIDATE"}));
    assert_eq!(dead["omitidos_generado"], 1, "{dead}");
    assert_eq!(dead["symbols"][0]["name"], "check_input", "la señal va primero: {dead}");
    assert_eq!(dead["symbols"][0]["señal"], "chequeo");
    assert_eq!(dead["symbols"][1]["señal"], serde_json::Value::Null);
}

/// AUD-23: `aviso_config` trae también el aviso de `dirs = ["./"]`.
#[test]
fn status_says_that_dot_slash_declares_nothing() {
    let dir = fixture("status-dot-slash");
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"x\"\nroot = \".\"\n\n[roots]\ndirs = [\"./\"]\n",
    )
    .unwrap();
    let mut srv = Server::start(&dir);
    let p = srv.call(1, "mcview_status", serde_json::json!({"level": "DEAD_CANDIDATE"}));
    let aviso = p["aviso_config"].as_str().unwrap_or_default();
    assert!(aviso.contains("\"./\" en [roots] dirs no casa con ningún archivo"), "{p}");
}

#[test]
fn status_unknown_level_is_an_error_naming_the_valid_levels() {
    // T-RUST-19DS: `mcview_status {level}` tenía el mismo problema que
    // `--status`: un nivel inexistente volvía como `total: 0`.
    let dir = fixture("status-bad-level");
    let mut srv = Server::start(&dir);
    let req = serde_json::json!({
        "jsonrpc": "2.0", "id": 11, "method": "tools/call",
        "params": {"name": "mcview_status", "arguments": {"level": "INVENTADO"}},
    });
    let resp = srv.send(&req.to_string());
    assert_eq!(resp["result"]["isError"], true, "{resp}");
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("INVENTADO"), "nombra lo pedido: {text:?}");
    for level in [
        "ALIVE_PRODUCT",
        "ALIVE_PRODUCT_WEAK",
        "ALIVE_NOT_PRODUCT",
        "ALIVE_BY_NESTING",
        "DEAD_CANDIDATE",
    ] {
        assert!(text.contains(level), "no nombra {level}: {text:?}");
    }
}

#[test]
fn toml_edit_invalidates_the_cached_project() {
    let dir = fixture("cache");
    let mut srv = Server::start(&dir);
    let before = srv.call(1, "mcview_status", serde_json::json!({}));
    assert_eq!(before["project"], "mini");

    let toml = dir.join("mcview.toml");
    let text = fs::read_to_string(&toml).unwrap().replace("mini", "mini2");
    std::thread::sleep(std::time::Duration::from_millis(30));
    fs::write(&toml, text).unwrap();

    let after = srv.call(2, "mcview_status", serde_json::json!({}));
    assert_eq!(
        after["project"], "mini2",
        "el servidor vivo ve el toml editado (invalidación por mtime)"
    );
}

/// Una fila de la sonda de ejecución, en una carpeta documentada.
fn deja_sonda(dir: &Path, carpeta: &str, archivo: &str, nombre: &str, linea: u32) {
    let fila = format!("{{\"f\":\"/srv/{archivo}\",\"q\":\"{nombre}\",\"l\":{linea},\"t\":80}}\n");
    write(dir, &format!("{carpeta}/liveness-1.jsonl"), &fila);
}

/// AUD-26: la sonda llega con el servidor ya en marcha y sin que cambie el
/// código; la llamada siguiente la refleja.
#[test]
fn status_sees_a_runtime_probe_that_lands_after_the_first_call() {
    for carpeta in [".mcview", ".salud"] {
        let dir = fixture(&format!("sonda-status{carpeta}"));
        let toml = fs::read_to_string(dir.0.join("mcview.toml")).unwrap();
        write(&dir.0, "mcview.toml", &toml.replace("dirs = [\"app/\"]\nproduct", "dirs = [\"app/main.py\"]\nproduct"));
        write(&dir.0, "app/a.py", "def zeta():\n    return 2\n");
        let mut srv = Server::start(&dir.0);
        let mut zeta = || {
            let p = srv.call(1, "mcview_status", serde_json::json!({"level": "DEAD_CANDIDATE"}));
            assert_eq!(p["total"], 1, "{carpeta}: {p}");
            assert_eq!(p["symbols"][0]["name"], "zeta", "{carpeta}: {p}");
            p["symbols"][0]["status"].clone()
        };
        assert_eq!(zeta(), "DEAD_CANDIDATE", "{carpeta}: sin sonda");
        deja_sonda(&dir.0, carpeta, "app/a.py", "zeta", 1);
        assert_eq!(zeta(), "ALIVE_PROVEN", "{carpeta}: con sonda");
    }
}

/// AUD-26: lo mismo para las marcas de `mcview_process` con `runtime`.
#[test]
fn process_sees_a_runtime_probe_that_lands_after_the_first_call() {
    for carpeta in [".mcview", ".salud"] {
        let dir = fixture(&format!("sonda-process{carpeta}"));
        let mut srv = Server::start(&dir.0);
        let mut relato = || {
            let args = serde_json::json!({"target": "main", "runtime": true});
            let p = srv.call(1, "mcview_process", args);
            assert_eq!(p["tree"]["steps"][0]["name"], "helper", "{carpeta}: {p}");
            assert_eq!(p["tree"]["ejecutado"], false, "{carpeta}: main no está en la sonda: {p}");
            let sin_censo = p["runtime_caveat"].as_str().unwrap().contains("No runtime census found");
            (p["tree"]["steps"][0]["ejecutado"].clone(), sin_censo)
        };
        assert_eq!(relato(), (false.into(), true), "{carpeta}: sin sonda");
        deja_sonda(&dir.0, carpeta, "app/main.py", "helper", 4);
        assert_eq!(relato(), (true.into(), false), "{carpeta}: con sonda");
    }
}

/// AUD-13: el servidor vivo nota la edición, el archivo nuevo y el borrado en
/// cada extensión registrada. El borrado es de un archivo viejo: quitarlo no
/// mueve el mtime más nuevo del árbol.
#[test]
fn a_live_server_sees_edits_new_files_and_deletions_in_every_language() {
    let source = |lang: &str, name: &str| match lang {
        "python" => format!("def {name}():\n    return 1\n"),
        "typescript" => format!("export function {name}() {{ return 1 }}\n"),
        "astro" => format!("---\nfunction {name}() {{ return 1 }}\n---\n"),
        "rust" => format!("pub fn {name}() -> i32 {{ 1 }}\n"),
        "go" => format!("package app\n\nfunc {name}() int {{ return 1 }}\n"),
        other => panic!("lenguaje sin caso en este test: {other}"),
    };
    for lang in mcview_extract::LANGUAGES {
        for ext in lang.extensions {
            let dir = fixture(&format!("vivo{}", ext.replace('.', "-")));
            fs::remove_file(dir.join("app/main.py")).unwrap();
            // Los archivos `.astro` se leen en proyectos TypeScript.
            let project = if lang.id == "astro" { "typescript" } else { lang.id };
            let toml = dir.join("mcview.toml");
            let text = fs::read_to_string(&toml)
                .unwrap()
                .replace("root = \".\"", &format!("root = \".\"\nlanguage = \"{project}\""));
            fs::write(&toml, text).unwrap();
            let one = dir.join(format!("app/one{ext}"));
            let old = dir.join(format!("app/old{ext}"));
            fs::write(&one, source(lang.id, "uno")).unwrap();
            fs::write(&old, source(lang.id, "vieja")).unwrap();
            fs::File::options()
                .write(true)
                .open(&old)
                .unwrap()
                .set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000))
                .unwrap();

            let mut srv = Server::start(&dir);
            let mut resolves = |name: &str| {
                let p = srv.call(1, "mcview_orient", serde_json::json!({"target": name}));
                p.get("error").is_none()
            };
            assert!(resolves("uno") && resolves("vieja"), "{ext}: punto de partida");

            fs::write(&one, source(lang.id, "editada")).unwrap();
            assert!(resolves("editada"), "{ext}: no vio la edición");
            assert!(!resolves("uno"), "{ext}: sigue dando el símbolo anterior");

            fs::write(dir.join(format!("app/two{ext}")), source(lang.id, "nueva")).unwrap();
            assert!(resolves("nueva"), "{ext}: no vio el archivo nuevo");

            fs::remove_file(&old).unwrap();
            assert!(!resolves("vieja"), "{ext}: no vio el borrado");
        }
    }
}

#[test]
fn process_with_to_routes_inside_the_project() {
    // T-RUST-19CB: `mcview_process` con `to` narra la ruta dentro del
    // repo (sin weave) y, si B no se alcanza, lo dice con el alcance de A.
    let dir = fixture("process-to");
    fs::write(
        dir.join("app").join("other.py"),
        "def other():\n    return 2\n",
    )
    .unwrap();
    let mut srv = Server::start(&dir);
    let p = srv.call(
        1,
        "mcview_process",
        serde_json::json!({"target": "main", "to": "helper"}),
    );
    assert_eq!(p["dst"], "helper", "destino en el resultado: {p}");
    assert!(
        p["en_algun_camino"].as_u64().unwrap_or(0) >= 2,
        "main y helper en algún camino: {p}"
    );
    assert!(
        p["tree"]["steps"]
            .as_array()
            .map(|a| a.iter().any(|s| s["name"] == "helper"))
            .unwrap_or(false),
        "la narración contiene el paso a helper: {p}"
    );

    let p = srv.call(
        2,
        "mcview_process",
        serde_json::json!({"target": "main", "to": "other"}),
    );
    let err = p["error"].as_str().unwrap_or("");
    assert!(
        err.contains("no path from «main» to «other»"),
        "mensaje explícito: {p}"
    );
    assert!(
        err.contains("reaches 2 symbols"),
        "dice cuántos símbolos alcanza main: {p}"
    );
}

#[test]
fn missing_config_payload_carries_next_step() {
    // `temp_base` esquiva el TMPDIR dentro del worktree que pone el arnés
    // de relay: el walk-up del server encontraría el mcview.toml del repo
    // y este caso dejaría de ser «sin config».
    let dir = common::fixture("mcp-nocfg");
    let mut srv = Server::start(&dir);
    let req = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "mcview_map", "arguments": {}},
    });
    let resp = srv.send(&req.to_string());
    let p = payload(&resp);
    // En Windows el proceso ve la carpeta tal como la creó la prueba;
    // `canonicalize` agrega `\\?\` y el nombre largo. En Mac hace falta
    // (`/var` es un enlace a `/private/var`).
    let cwd = if cfg!(windows) {
        dir.to_string_lossy().into_owned()
    } else {
        fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned()
    };
    assert_eq!(
        p["error"],
        format!(
            "No mcview.toml found walking up from {cwd}. Declaring the roots is \
             mandatory — without them reachability declares the whole project \
             dead. Run `mcview --init` to derive a starter config from what this \
             project already declares, then read what it wrote before believing \
             any number."
        )
    );
    assert_eq!(p["next"], "mcview --init");
    let init = srv.call(2, "mcview_init", serde_json::json!({}));
    assert!(
        init["error"].as_str().unwrap().contains("Run `mcview --init`"),
        "{init}"
    );
    assert!(
        p.get("_seconds").is_none(),
        "sin _seconds, como el _Missing de Python"
    );
}

/// AUD-13: ruta entre proyectos, `proyecto▸punto` y `workspace` dan lo mismo
/// que `--route`, `--sequence` y `--bridges`.
#[test]
fn workspace_answers_are_the_same_as_the_cli() {
    let dir = fixture("workspace");
    for (name, body) in [
        ("a", "def main():\n    helper()\n\ndef helper():\n    db.table(\"users\")\n"),
        ("b", "def serve():\n    db.table(\"users\")\n"),
    ] {
        fs::create_dir_all(dir.join(name)).unwrap();
        fs::write(dir.join(name).join("x.py"), body).unwrap();
        fs::write(
            dir.join(format!("mcview.{name}.toml")),
            format!(
                "[project]\nname = \"{name}\"\nroot = \"{name}\"\n\n[roots]\ndirs = [\"x.py\"]\n\n\
                 [seams.touches]\ntable = [\"table\"]\n"
            ),
        )
        .unwrap();
    }
    fs::write(
        dir.join("mcview.workspace.toml"),
        "[[routes]]\nname = \"r1\"\nsrc = \"a▸main\"\ndst = \"a▸helper\"\n\n\
         [[routes]]\nname = \"rota\"\nsrc = \"a▸nada\"\ndst = \"a▸helper\"\n",
    )
    .unwrap();
    let mut srv = Server::start(&dir);
    let mut same = |tool: &str, args: serde_json::Value, field: Option<&str>, flags: &[&str]| {
        let mut p = srv.call(1, tool, args);
        if let Some(f) = field {
            p = p[f].take();
        } else {
            for own in ["_seconds", "caveat", "weight_caveat", "ask_the_user"] {
                p.as_object_mut().unwrap().remove(own);
            }
        }
        let (code, out, err) = run(&dir, flags);
        assert_eq!(code, 0, "{err}");
        let cli: serde_json::Value = serde_json::from_str(&out).expect("cli json");
        assert_eq!(p, cli, "{flags:?}");
        p
    };
    let p = same("mcview_route", serde_json::json!({"name": "r1"}), None, &["--route", "r1", "--json"]);
    assert_eq!(p["projects"], serde_json::json!(["a"]));
    let p = same("mcview_route", serde_json::json!({"name": "rota"}), None, &["--route", "rota", "--json"]);
    assert!(p["error"].is_string(), "{p}");
    let main = "a▸x.py:main";
    let p = same(
        "mcview_process",
        serde_json::json!({"target": main}),
        None,
        &["--sequence", main, "--json"],
    );
    assert_eq!(p["tree"]["steps"].as_array().unwrap().len(), 1, "{p}");
    same(
        "mcview_process",
        serde_json::json!({"target": main, "to": "a▸helper"}),
        None,
        &["--sequence", main, "--to", "a▸helper", "--json"],
    );
    let p = same(
        "mcview_process",
        serde_json::json!({"target": main, "all": true}),
        None,
        &["--sequence", main, "--all", "--json"],
    );
    assert_eq!(p["reachable"], 2, "{p}");
    same(
        "mcview_process",
        serde_json::json!({"target": "a▸nada"}),
        None,
        &["--sequence", "a▸nada", "--json"],
    );
    let p = same(
        "mcview_seams",
        serde_json::json!({"workspace": true}),
        Some("bridges"),
        &["--bridges", "--json"],
    );
    assert!(p.is_array(), "{p}");

    // Lo que ofrece `ask_the_user` sirve tal cual como nuevo objetivo.
    let p = srv.call(2, "mcview_process", serde_json::json!({"target": "a▸x.py"}));
    let cands = p["ask_the_user"]["candidates"].as_array().expect("candidatos").clone();
    assert_eq!(cands.len(), 2, "{p}");
    for cand in cands {
        let p = srv.call(3, "mcview_process", serde_json::json!({"target": cand}));
        assert_eq!(p["of_candidates"], 1, "{cand}: {p}");
    }
}

fn fixture_locks(name: &str, locks: &str) -> Dir {
    let dir = fixture(name);
    let toml = dir.join("mcview.toml");
    let mut text = fs::read_to_string(&toml).unwrap();
    text.push_str(locks);
    fs::write(&toml, text).unwrap();
    dir
}

#[test]
fn locks_tool_reports_broken_count() {
    // T-RUST-19CA: el resultado MCP lleva `"broken": N` además del `count`.
    let dir = fixture_locks(
        "locksbroken",
        "\n[[locks]]\nname = \"main cannot reach helper\"\nsrc = \"app/main.py:main\"\n\
         dst = \"app/main.py:helper\"\ncannot_reach = true\n",
    );
    let mut srv = Server::start(&dir);
    let p = srv.call(1, "mcview_locks", serde_json::json!({}));
    assert_eq!(p["broken"], 1, "{p}");
    assert_eq!(p["count"]["BROKEN"], 1, "{p}");

    let dir = fixture_locks(
        "lockspass",
        "\n[[locks]]\nname = \"helper cannot reach main\"\nsrc = \"app/main.py:helper\"\n\
         dst = \"app/main.py:main\"\ncannot_reach = true\n",
    );
    let mut srv = Server::start(&dir);
    let p = srv.call(1, "mcview_locks", serde_json::json!({}));
    assert_eq!(p["broken"], 0, "{p}");
    assert_eq!(p["count"]["PASS"], 1, "{p}");
}

/// AUD-13: el MCP y `--locks`/`--propose` responden lo mismo. Un extremo o una
/// garantía que no es texto da EMPTY con su motivo en los dos: nunca un PASS
/// que no verificó nada, ni un BROKEN sobre el proyecto entero.
#[test]
fn locks_tool_gives_the_same_answer_as_the_cli() {
    let missing = "missing `src` and/or `dst`";
    let no_source = "the source did not resolve to any symbol in the project";
    let no_sink = "the sink did not resolve to any symbol in the project";
    let no_guarantee = "the guarantee did not resolve to any symbol in the project";
    let (main, helper) = ("\"app/main.py:main\"", "\"app/main.py:helper\"");
    let cases = [
        (main, helper, "cannot_reach = true", "BROKEN", None),
        (helper, main, "cannot_reach = true", "PASS", None),
        ("[]", helper, "cannot_reach = true", "EMPTY", Some(missing)),
        ("[\"main\"]", helper, "cannot_reach = true", "EMPTY", Some(no_source)),
        (main, "[\"helper\"]", "cannot_reach = true", "EMPTY", Some(no_sink)),
        (main, helper, "crosses = 3", "EMPTY", Some(no_guarantee)),
        (main, helper, "requires = [\"helper\"]", "EMPTY", Some(no_guarantee)),
    ];
    let mut toml = String::new();
    for (src, dst, kind, _, _) in &cases {
        toml.push_str(&format!("\n[[locks]]\nsrc = {src}\ndst = {dst}\n{kind}\n"));
    }
    let dir = fixture_locks("locksparity", &toml);
    let mut srv = Server::start(&dir);
    let mut p = srv.call(1, "mcview_locks", serde_json::json!({}));
    for (row, (src, dst, kind, verdict, why)) in p["locks"].as_array().unwrap().iter().zip(&cases) {
        assert_eq!(row["verdict"], *verdict, "{src} {dst} {kind}: {row}");
        if let Some(why) = why {
            assert_eq!(row["why"], *why, "{src} {dst} {kind}");
        }
    }
    let same = |p: &mut serde_json::Value, args: &[&str]| {
        for own in ["_seconds", "caveat", "broken", "exit_code"] {
            p.as_object_mut().unwrap().remove(own);
        }
        let (_, out, _) = run(&dir, args);
        let cli: serde_json::Value = serde_json::from_str(&out).expect("cli json");
        assert_eq!(*p, cli, "{args:?}");
    };
    same(&mut p, &["--locks", "--json"]);
    for (from, to) in [("main", "helper"), ("helper", "main"), ("main", "no-existe")] {
        let mut p = srv.call(2, "mcview_locks", serde_json::json!({"from": from, "to": to}));
        // Proponer no verifica nada: no hay código que entregar.
        assert!(p.get("exit_code").is_none(), "{from} {to}: {p}");
        same(&mut p, &["--propose", from, to, "--json"]);
    }
}

/// Un solo contrato, por la terminal y por el MCP: (código, stderr, fila).
/// La fila tiene que ser la misma en los dos.
fn one_lock(tag: &str, lock: &str) -> (i32, String, serde_json::Value) {
    let dir = fixture_locks(tag, &format!("\n[[locks]]\nname = \"mi contrato\"\n{lock}\n"));
    let (code, out, err) = run(&dir, &["--locks", "--json"]);
    let cli: serde_json::Value = serde_json::from_str(&out).expect("cli json");
    let mcp = Server::start(&dir).call(1, "mcview_locks", serde_json::json!({}));
    assert_eq!(mcp["locks"], cli["locks"], "{lock}");
    let (plain_code, _, plain_err) = run(&dir, &["--locks"]);
    assert_eq!((plain_code, &plain_err), (code, &err), "{lock}: con y sin --json");
    // El agente que pregunta por el MCP lee el mismo código que la terminal.
    assert_eq!(mcp["exit_code"], code, "{lock}: {mcp}");
    assert!(cli.get("exit_code").is_none(), "{lock}: {cli}");
    (code, err, cli["locks"][0].clone())
}

/// AUD-13: un contrato mal escrito no verifica nada, así que `--locks` no
/// puede salir en verde. Sale 1 y nombra el contrato y el campo.
fn assert_badly_written(tag: &str, lock: &str, fields: &[&str]) {
    let (code, err, row) = one_lock(tag, lock);
    assert_eq!(row["verdict"], "EMPTY", "{lock}: {row}");
    assert!(row["why"].is_string(), "{lock}: {row}");
    assert_eq!(code, 1, "{lock}: {err}");
    assert_eq!(row["mistyped"], serde_json::json!(fields), "{lock}");
    for field in fields {
        let says = format!("«mi contrato» is badly written: `{field}` must be text");
        assert!(err.contains(&says), "{lock}: {err}");
    }
}

#[test]
fn a_lock_whose_src_is_a_list_fails_the_gate() {
    assert_badly_written(
        "lockssrclist",
        "src = [\"main\"]\ndst = \"helper\"\ncannot_reach = true",
        &["src"],
    );
}

#[test]
fn a_lock_whose_dst_is_a_list_fails_the_gate() {
    assert_badly_written(
        "locksdstlist",
        "src = \"main\"\ndst = [\"helper\"]\ncannot_reach = true",
        &["dst"],
    );
}

#[test]
fn a_lock_whose_src_is_a_number_fails_the_gate() {
    assert_badly_written(
        "lockssrcnum",
        "src = 3\ndst = \"helper\"\ncannot_reach = true",
        &["src"],
    );
}

#[test]
fn a_lock_whose_dst_is_a_bool_fails_the_gate() {
    assert_badly_written(
        "locksdstbool",
        "src = \"main\"\ndst = true\ncannot_reach = true",
        &["dst"],
    );
}

#[test]
fn a_lock_whose_guarantee_is_not_text_fails_the_gate() {
    assert_badly_written(
        "locksreqlist",
        "src = \"main\"\ndst = \"helper\"\nrequires = [\"main\"]",
        &["requires"],
    );
    assert_badly_written(
        "lockscrossnum",
        "src = \"main\"\ndst = \"helper\"\ncrosses = 3",
        &["crosses"],
    );
}

/// `[]`, `0` y `false` tampoco son texto: en la 0.3.1 valían por el proyecto
/// entero y salían 1.
#[test]
fn a_lock_with_an_empty_non_text_endpoint_fails_the_gate() {
    for (tag, src, dst, fields) in [
        ("locksemptylist", "[]", "\"helper\"", &["src"][..]),
        ("lockszero", "0", "\"helper\"", &["src"]),
        ("locksfalse", "\"main\"", "false", &["dst"]),
        ("locksboth", "[]", "0", &["src", "dst"]),
    ] {
        assert_badly_written(
            tag,
            &format!("src = {src}\ndst = {dst}\ncannot_reach = true"),
            fields,
        );
    }
}

/// Lo que ya salía 0 o 1 con todos los campos en texto sigue igual, y nunca
/// se anuncia como mal escrito.
#[test]
fn a_lock_written_in_text_keeps_its_verdict_and_exit_code() {
    for (tag, lock, verdict, expected) in [
        ("lockstxtbroken", "src = \"main\"\ndst = \"helper\"\ncannot_reach = true", "BROKEN", 1),
        (
            "lockstxtpass",
            "src = \"app/main.py:helper\"\ndst = \"app/main.py:main\"\ncannot_reach = true",
            "PASS",
            0,
        ),
        ("lockstxtsrc", "src = \"no_existe\"\ndst = \"helper\"\ncannot_reach = true", "EMPTY", 0),
        ("lockstxtdst", "src = \"main\"\ndst = \"no_existe\"\ncannot_reach = true", "EMPTY", 0),
        ("lockstxtreq", "src = \"main\"\ndst = \"helper\"\nrequires = \"no_existe\"", "EMPTY", 0),
        ("lockstxtnosrc", "dst = \"helper\"\ncannot_reach = true", "EMPTY", 0),
    ] {
        let (code, err, row) = one_lock(tag, lock);
        assert_eq!((row["verdict"].as_str(), code), (Some(verdict), expected), "{lock}: {row}");
        assert!(row.get("mistyped").is_none(), "{lock}: {row}");
        assert!(!err.contains("badly written"), "{lock}: {err}");
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn diff_tool_lists_new_edges_into_shared_symbols() {
    let dir = common::fixture("mcp-diff");
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    let mut core = String::from("def shared():\n    return 1\n\ndef lonely():\n    return 2\n\n");
    for i in 0..6 {
        core.push_str(&format!("def c{i}():\n    return shared()\n\n"));
    }
    core.push_str("def l1():\n    return lonely()\n");
    fs::write(dir.join("app/core.py"), core).unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);
    fs::write(
        dir.join("app/nuevo.py"),
        "from core import lonely, shared\n\n\
         def caller_shared():\n    return shared()\n\n\
         def caller_lonely():\n    return lonely()\n",
    )
    .unwrap();

    let mut srv = Server::start(&dir);
    let p = srv.call(1, "mcview_diff", serde_json::json!({"ref": base}));
    let edges = p["new_edges"].as_array();
    assert_eq!(edges.map(Vec::len), Some(1), "new_edges: {p}");
    assert_eq!(edges.unwrap()[0]["callers"], 6, "{p}");
    assert!(p["net_symbols"].is_object(), "{p}");
    assert!(p["caveat"].as_str().unwrap().contains("Typed signals"), "{p}");
}

#[test]
fn negative_limit_is_rejected_and_zero_still_works() {
    let guarda = common::fixture("mcp-neg-limit");
    let dir = guarda.path().to_path_buf();
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::write(
        dir.join("app/main.py"),
        "def main():\n    helper()\n\ndef helper():\n    return 1\n",
    )
    .unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);

    let mut srv = Server::start(&dir);
    for (id, name, args) in [
        (1, "mcview_map", serde_json::json!({"limit": -3})),
        (
            2,
            "mcview_status",
            serde_json::json!({"level": "ALIVE_PRODUCT", "limit": -3}),
        ),
        (
            3,
            "mcview_diff",
            serde_json::json!({"ref": base, "limit": -3}),
        ),
    ] {
        let req = serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": args},
        });
        let resp = srv.send(&req.to_string());
        assert_eq!(resp["result"]["isError"], true, "{name}: {resp}");
        let text = resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            text.contains("0 or more"),
            "{name} error should say '0 or more': {text:?}"
        );
    }

    let map_zero = srv.call(4, "mcview_map", serde_json::json!({"limit": 0}));
    assert_eq!(map_zero["files"].as_array().map(Vec::len), Some(0), "{map_zero}");

    let status_zero = srv.call(
        5,
        "mcview_status",
        serde_json::json!({"level": "ALIVE_PRODUCT", "limit": 0}),
    );
    assert_eq!(
        status_zero["symbols"].as_array().map(Vec::len),
        Some(0),
        "{status_zero}"
    );

    let diff_zero = srv.call(6, "mcview_diff", serde_json::json!({"ref": base, "limit": 0}));
    assert!(diff_zero["net_symbols"].is_object(), "{diff_zero}");
}
