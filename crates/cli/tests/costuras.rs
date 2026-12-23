//! AUD-22: con `[seams]` declarado, el binario encuentra en las fuentes las
//! costuras de Python y TypeScript, las entrega igual por la terminal y por
//! el MCP, y dice por qué cuando no hay ninguna.

mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

const BACK: &str = "[project]\nname = \"back\"\nroot = \"back\"\n[roots]\ndirs = [\"app\"]\nproduct_dirs = [\"app\"]\n";
const BACK_SEAMS: &str = "[seams]\nexports_tool = [\"mcp.tool\"]\nexports_route = [\"router\"]\n\
    touches_table = [\"table\"]\ntouches_rpc = [\"rpc\"]\n";
const FRONT: &str = "[project]\nname = \"front\"\nroot = \"front\"\nlanguage = \"typescript\"\n[roots]\ndirs = [\"app\"]\nproduct_dirs = [\"app\"]\n\
    [seams]\nexports_route_files = [\"route.ts\"]\ntouches_table = [\"from\"]\nconsumes_route = [\"/api/v1/\"]\n\
    consumes_tool = [\"^[a-z]+__[a-z_]+$\"]\n";

/// Un backend en Python y un frontend en TypeScript que se tocan solo por
/// literales, con casos dudosos que no deben unir nada.
fn workspace(name: &str) -> Dir {
    let d = Dir(fixture(name));
    write(&d.0, "mcview.toml", &format!("{BACK}{BACK_SEAMS}"));
    write(&d.0, "mcview.front.toml", FRONT);
    write(&d.0, "back/app/main.py", "from fastapi import FastAPI\nfrom app import ops\n\napp = FastAPI()\napp.include_router(ops.router, prefix=\"/api/v1\")\n\n\ndef main():\n    return ops.status()\n");
    write(
        &d.0,
        "back/app/ops.py",
        "from fastapi import APIRouter\n\nrouter = APIRouter(prefix=\"/ops\")\n\n\n\
         @router.get(\"/status\")\ndef status():\n    return db.table(\"plans\")\n\n\n\
         @mcp.tool(name=\"ops__run\")\ndef run():\n    return db.rpc(\"do_run\")\n\n\n\
         @mcp.tool(name=\"ops__ghost\")\ndef ghost(kind):\n    return db.table(f\"{kind}_log\")\n",
    );
    write(&d.0, "back/app/loose.py", "from fastapi import APIRouter\n\nrouter = APIRouter()\n\n\n@router.get(\"/api/v1/nowhere\")\ndef lost():\n    return 1\n");
    write(&d.0, "front/app/page.ts", "import { db } from './db';\nexport async function load(id: string) {\n  await fetch(`${BASE}/api/v1/ops/status`);\n  await fetch(`/api/v1/ops/${id}`);\n  await fetch('/api/v1/nowhere');\n  call('ops__run');\n  return db.from('plans');\n}\n");
    write(&d.0, "front/app/page.test.ts", "export function probe() {\n  call('ops__ghost');\n  return fetch('/api/v1/ops/status');\n}\n");
    write(&d.0, "front/app/(web)/api/ping/route.ts", "export function GET() {\n  return Array.from('abc');\n}\n");
    d
}

fn keys(v: &Value) -> Vec<&str> {
    v.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default()
}

fn front(dir: &Path, args: &[&str]) -> Value {
    json(dir, &[&["--config", "mcview.front.toml"], args].concat())
}

#[test]
fn seams_finds_each_declared_literal_and_leaves_out_the_doubtful() {
    let d = workspace("costuras-seams");
    let back = json(&d.0, &["--seams"]);
    assert_eq!(back["exports"]["path"], json!({"/api/v1/ops/status": ["app/ops.py:7"]}));
    assert_eq!(back["exports"]["tool"], json!({"ops__ghost": ["app/ops.py:17"], "ops__run": ["app/ops.py:12"]}));
    assert_eq!(back["touches"], json!({"rpc": {"do_run": ["app/ops.py:13"]}, "table": {"plans": ["app/ops.py:8"]}}));
    let f = front(&d.0, &["--seams"]);
    assert_eq!(keys(&f["exports"]["path"]), ["/api/ping"]);
    assert_eq!(f["touches"], json!({"table": {"plans": ["app/page.ts:7"]}}));
    assert_eq!(keys(&f["consumes"]["path"]), ["/api/v1/nowhere", "/api/v1/ops/status"]);
    assert_eq!(keys(&f["consumes"]["tool"]), ["ops__ghost", "ops__run"]);
    // Lo que solo nombra una prueba no es de producto.
    assert_eq!(f["in_product"], json!([["path", "/api/v1/nowhere"], ["path", "/api/v1/ops/status"], ["tool", "ops__run"]]));
    let (_, text, _) = run(&d.0, &["--seams"]);
    assert!(text.contains("/api/v1/ops/status") && !text.contains("nowhere"), "{text}");
}

#[test]
fn bridges_join_the_projects_and_the_mcp_answers_the_same() {
    let d = workspace("costuras-bridges");
    let bridges = json(&d.0, &["--bridges"]);
    let seen: Vec<String> = bridges
        .as_array()
        .unwrap()
        .iter()
        .map(|b| format!("{} {} {}", b["kind"].as_str().unwrap(), b["literal"].as_str().unwrap(), b["in_product"]))
        .collect();
    assert_eq!(seen.len(), 4, "{seen:?}");
    for b in ["path /api/v1/ops/status true", "tool ops__run true", "tool ops__ghost false", "table plans null"] {
        assert!(seen.iter().any(|s| s == b), "{b}: {seen:?}");
    }
    let p = mcp(&d.0, "mcview_seams", json!({"workspace": true}));
    assert_eq!(p["bridges"], bridges);
    assert_eq!(p["catalog"], json(&d.0, &["--seams"]));
    assert!(p.get("note").is_none() && p.get("bridges_notes").is_none(), "{p}");
}

#[test]
fn reach_tells_a_tool_nobody_names_from_one_somebody_does() {
    let d = workspace("costuras-reach");
    let status = |dir: &Path| -> Vec<String> {
        json(dir, &["--reach"])
            .as_array()
            .unwrap()
            .iter()
            .map(|r| format!("{} {}", r["literal"].as_str().unwrap(), r["status"].as_str().unwrap()))
            .collect()
    };
    assert_eq!(status(&d.0), ["ops__ghost ORPHAN", "ops__run ORPHAN"]);
    write(&d.0, "back/app/select.py", "TOOLS = [\"ops__run\"]\n");
    assert_eq!(status(&d.0), ["ops__ghost ORPHAN", "ops__run REACHABLE"]);
}

#[test]
fn orient_resolves_a_seam_literal_and_only_a_whole_one() {
    let d = workspace("costuras-orient");
    for (target, side) in [("plans", "touches"), ("do_run", "touches"), ("/api/v1/ops/status", "exports"), ("ops__run", "exports")] {
        let b = json(&d.0, &["--orient", target]);
        assert_eq!((&b["kind"], &b["files"]), (&json!("seam"), &json!(["app/ops.py"])), "{target}: {b}");
        assert_eq!(b["seam"][0]["side"], side, "{target}");
        let p = mcp(&d.0, "mcview_orient", json!({"target": target}));
        assert_eq!((&p["kind"], &p["seam"], &p["files"]), (&b["kind"], &b["seam"], &b["files"]));
    }
    let (_, text, _) = run(&d.0, &["--orient", "plans"]);
    assert!(text.contains("touches/table") && text.contains("app/ops.py:8"), "{text}");
    // Un trozo de literal no es un objetivo, y un símbolo gana a la costura.
    let (code, out, err) = run(&d.0, &["--orient", "plan"]);
    assert!(code != 0 && (out + &err).contains("did not resolve"));
    assert_eq!(json(&d.0, &["--orient", "ghost"])["kind"], "symbol");
}

#[test]
fn a_surface_can_be_declared_by_its_route() {
    let d = workspace("costuras-surface");
    write(&d.0, "mcview.toml", &format!("{BACK}{BACK_SEAMS}[surfaces]\n\"status page\" = [\"/api/v1/ops/status\"]\n"));
    let b = json(&d.0, &["--orient", "status page"]);
    assert_eq!((&b["kind"], &b["files"]), (&json!("surface"), &json!(["app/ops.py"])), "{b}");
}

#[test]
fn a_seam_written_outside_any_function_still_says_who_touches_it() {
    let d = workspace("costuras-sin-simbolos");
    write(&d.0, "back/app/job.py", "db.table(\"queue\")\n");
    let b = json(&d.0, &["--orient", "queue"]);
    assert_eq!((&b["kind"], &b["seam"][0]["where"]), (&json!("seam"), &json!(["app/job.py:1"])), "{b}");
}

#[test]
fn cross_draws_the_crossings_in_the_diagram() {
    let d = workspace("costuras-cross");
    let base = ["--orient", "app/ops.py", "--flow", "--mermaid", "sequence"];
    let (_, plain, _) = run(&d.0, &base);
    let (_, crossed, err) = run(&d.0, &[&base[..], &["--cross"]].concat());
    assert!(!plain.contains("front"), "{plain}");
    assert!(crossed.contains("IN0([\"front<br/>") && crossed.contains("IN0 ==> DENTRO"), "{crossed}{err}");
    let v = json(&d.0, &["--orient", "app/ops.py", "--flow", "--cross"]);
    assert_eq!(v["flow"]["crossings"]["entra"][0]["project"], "front");
    assert!(v["flow"]["crossings"]["entra"][0]["hacia"].is_array(), "{v}");
}

#[test]
fn cross_is_refused_where_the_diagram_has_no_place_for_it() {
    let d = workspace("costuras-mapa");
    let (code, _, err) = run(&d.0, &["--orient", "app/ops.py", "--flow", "--cross", "--mermaid", "map"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("--cross"), "{err}");
}

#[test]
fn the_weave_crosses_projects_through_a_seam() {
    let d = workspace("costuras-weave");
    let (code, out, err) = run(&d.0, &["--sequence", "front▸app/page.ts:load", "--all"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("status"), "{out}");
}

#[test]
fn an_empty_catalog_says_why() {
    let d = workspace("costuras-vacio");
    write(&d.0, "mcview.toml", &format!("{BACK}[seams]\ntouches_table = [\"nothing\"]\n"));
    for modo in ["--seams", "--reach", "--bridges"] {
        let (_, out, _) = run(&d.0, &[modo]);
        assert!(out.contains("back: `[seams]` is declared, but no literal in the code matches it"), "{modo}: {out}");
        let (_, out, err) = run(&d.0, &[modo, "--json"]);
        serde_json::from_str::<Value>(&out).unwrap();
        assert!(err.contains("Keys read in python: exports_tool"), "{modo}: {err}");
    }
    let p = mcp(&d.0, "mcview_seams", json!({"workspace": true}));
    assert!(p["note"].as_str().unwrap().contains("no literal in the code matches it"), "{p}");
    assert_eq!(p["bridges_notes"].as_array().unwrap().len(), 1, "{p}");
}

/// Sin puentes, el motivo sale de lo que cada proyecto declara, y es el mismo
/// en la terminal, en `--json` y por el MCP.
#[test]
fn no_bridges_says_why_and_blames_only_a_missing_declaration() {
    let d = workspace("costuras-sin-puentes");
    write(&d.0, "mcview.workspace.toml", "[workspace]\nname = \"w\"\n");
    let check = |why: &str| {
        let (_, out, _) = run(&d.0, &["--bridges"]);
        assert!(out.contains(&format!("  {why}\n")), "{out}");
        assert_eq!(out.contains("undeclared"), why.contains("undeclared"), "{out}");
        let (_, out, err) = run(&d.0, &["--bridges", "--json"]);
        assert_eq!(serde_json::from_str::<Value>(&out).unwrap(), json!([]));
        assert!(err.contains(why), "{err}");
        let p = mcp(&d.0, "mcview_seams", json!({"workspace": true}));
        assert_eq!((&p["bridges"], &p["bridges_notes"]), (&json!([]), &json!([why])));
    };
    write(&d.0, "mcview.toml", BACK);
    check("none. `[seams]` is undeclared on one side: back.");
    write(&d.0, "mcview.toml", &format!("{BACK}[seams]\ntouches_rpc = [\"rpc\"]\n"));
    check("none. Every project declares `[seams]`, and no literal of one matches another's.");
    std::fs::remove_file(d.0.join("mcview.front.toml")).unwrap();
    check("none. back is the only project here: a bridge needs two.");
}

#[test]
fn a_language_without_detection_says_so() {
    let d = Dir(fixture("costuras-rust"));
    write(&d.0, "mcview.toml", "[project]\nname = \"r\"\nlanguage = \"rust\"\n[seams]\ntouches_table = [\"table\"]\n");
    write(&d.0, "src/lib.rs", "pub fn a(db: Db) {\n    db.table(\"users\");\n}\n");
    for modo in ["--seams", "--reach", "--bridges"] {
        let (_, out, _) = run(&d.0, &[modo]);
        assert!(out.contains("only in Python and TypeScript, not in rust"), "{modo}: {out}");
        assert!(!out.contains("is [seams] declared?"), "{modo}: {out}");
    }
}

#[test]
fn an_unreadable_declaration_is_named_not_ignored() {
    let d = workspace("costuras-rota");
    write(&d.0, "mcview.toml", &format!("{BACK}[seams]\ntouches_table = \"table\"\n"));
    let (code, _, err) = run(&d.0, &["--seams"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("`[seams]` cannot be read"), "{err}");
    write(&d.0, "mcview.toml", &format!("{BACK}[seams]\nconsumes_tool = [\"(\"]\ntouches_table = [\"table\"]\n"));
    let (code, out, err) = run(&d.0, &["--seams"]);
    assert_eq!(code, 0, "{err}");
    assert!(err.contains("invalid pattern") && out.contains("plans"), "{out}{err}");
}

/// La declaración llega después que la caché: los hechos guardados no saben
/// de costuras, y no tienen por qué saber.
#[test]
fn a_cache_written_before_the_declaration_hides_nothing() {
    let d = workspace("costuras-cache");
    write(&d.0, "mcview.toml", BACK);
    let (_, out, _) = run(&d.0, &["--seams"]);
    assert!(out.contains("no `[seams]` in the .toml"), "{out}");
    run(&d.0, &["--orient", "app/ops.py"]);
    write(&d.0, "mcview.toml", &format!("{BACK}{BACK_SEAMS}"));
    let (_, out, err) = run(&d.0, &["--seams", "--json"]);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(keys(&v["touches"]["table"]), ["plans"], "{err}");
}
