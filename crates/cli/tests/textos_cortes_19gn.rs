//! T-RUST-19GN: `--map`, `--status`, `--exists` and `--route` must not
//! say something false, say the size of a cut and (for `--route`) where
//! the full list lives. The no-cut cases inside each test must stay
//! silent: no notice is added when nothing was cut.

mod common;
use common::*;

/// A tiny Python project with no `[modules]`, one root and six dead
/// functions with invented names.
fn project19gn(name: &str) -> Dir {
    let d = fixture(name);
    write(
        &d,
        "mcview.toml",
        "[project]\nname = \"gn19\"\nroot = \".\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"app/main.py\"]\nproduct_dirs = [\"app/main.py\"]\n",
    );
    write(
        &d,
        "app/main.py",
        "from app.hand19gn import arranca19gn\n\n\ndef main19gn():\n    return arranca19gn()\n",
    );
    let mut hand = String::from("def arranca19gn():\n    return 1\n");
    for i in 0..6 {
        hand.push_str(&format!("\n\ndef zzgndead{i}19gn():\n    return {i}\n"));
    }
    write(&d, "app/hand19gn.py", &hand);
    d
}

#[test]
fn map_says_the_rows_are_files_not_folders() {
    let d = project19gn("gn-map");
    let (code, out, err) = run(&d, &["--map"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("Every row below is a file"),
        "las filas son archivos y debe decirlo: {out}"
    );
    assert!(
        !out.contains("is a folder"),
        "nada de carpetas en `--map`: {out}"
    );
    // Sin corte ni aviso falso cuando sí hay módulos declarados.
    let text = std::fs::read_to_string(d.join("mcview.toml")).unwrap();
    std::fs::write(d.join("mcview.toml"), format!("{text}\n[modules]\nApp = [\"app/\"]\n")).unwrap();
    let (code, out, err) = run(&d, &["--map"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        !out.contains("Every row below"),
        "con módulos no va el aviso de filas: {out}"
    );
}

#[test]
fn status_says_shown_total_and_how_to_see_the_rest() {
    let d = project19gn("gn-status");
    let (code, out, err) = run(&d, &["--status", "DEAD_CANDIDATE", "--limit", "2"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("4 omitted by --limit (showing 2 of 6 symbols)"),
        "texto: cuántos muestra, el total y el corte: {out}"
    );
    assert!(out.contains("raise --limit"), "texto: cómo ver el resto: {out}");

    // `--json` keeps the bare array on stdout; the notice goes to stderr,
    // like the generated-code count already does.
    let (code, out, err) = run(&d, &["--status", "DEAD_CANDIDATE", "--limit", "2", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout sigue siendo el array");
    assert_eq!(v.as_array().unwrap().len(), 2, "{v}");
    assert!(
        err.contains("4 omitted by --limit (showing 2 of 6 symbols)"),
        "json: el aviso va por stderr: {err:?}"
    );

    // MCP is an object: the same datum rides as a field, with no prose notice.
    let p = mcp(
        &d,
        "mcview_status",
        serde_json::json!({"level": "DEAD_CANDIDATE", "limit": 2}),
    );
    assert_eq!(p["total"], 6, "{p}");
    assert_eq!(p["symbols"].as_array().unwrap().len(), 2, "{p}");
    assert_eq!(p["symbols_omitted"], 4, "{p}");

    // Sin corte no hay aviso en ninguna superficie.
    let (code, out, _err) = run(&d, &["--status", "DEAD_CANDIDATE", "--limit", "200"]);
    assert_eq!(code, 0);
    assert!(!out.contains("omitted by --limit"), "sin corte, silencio: {out}");
    let (code, _out, err) = run(&d, &["--status", "DEAD_CANDIDATE", "--limit", "200", "--json"]);
    assert_eq!(code, 0);
    assert!(!err.contains("omitted by --limit"), "sin corte, silencio: {err:?}");
    let p = mcp(
        &d,
        "mcview_status",
        serde_json::json!({"level": "DEAD_CANDIDATE", "limit": 200}),
    );
    assert!(p.get("symbols_omitted").is_none(), "sin corte, sin campo: {p}");
}

fn candidate19gn(big_only: bool) -> String {
    // The big-only draft needs its own name and body: with the same one
    // as the mixed draft it matches that file's copy in the index.
    let mut s = if big_only {
        String::from(
            "def zzgnsolo19gn(q):\n    a = q + kappa19gn(q)\n    b = a + lambda19gn(a)\n    c = b + mu19gn(b)\n    d = c + nu19gn(c)\n    return d\n",
        )
    } else {
        String::from(
            "def zzgnbig19gn(q):\n    a = q + alpha19gn(q)\n    b = a + beta19gn(a)\n    c = b + gamma19gn(b)\n    d = c + delta19gn(c)\n    return d\n",
        )
    };
    if !big_only {
        for i in 0..5 {
            s.push_str(&format!("\n\ndef zzgntiny{i}19gn():\n    return {i}\n"));
        }
    }
    s
}

#[test]
fn exists_says_how_many_compared_and_how_many_not() {
    let d = project19gn("gn-exists");
    write(&d, "app/cand19gn.py", &candidate19gn(false));
    let (code, out, err) = run(&d, &["--exists", "app/cand19gn.py"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("nothing similar among the 1 symbols compared"),
        "stdout no afirma sobre las no comparadas: {out}"
    );
    assert!(out.contains("5 too small to compare by shape"), "cuántas no: {out}");
    assert!(
        !out.contains("among the 6 symbols analyzed"),
        "la frase vieja afirmaba de más: {out}"
    );
    assert!(err.contains("too small to compare by shape"), "stderr conserva la nota: {err:?}");

    let v = json(&d, &["--exists", "app/cand19gn.py"]);
    assert_eq!(v["new"], 6, "{v}");
    assert_eq!(v["compared"], 1, "{v}");
    assert_eq!(v["not_compared"], 5, "{v}");

    let text = std::fs::read_to_string(d.join("app/cand19gn.py")).unwrap();
    let p = mcp(
        &d,
        "mcview_exists",
        serde_json::json!({"content": text, "path": "app/cand19gn.py"}),
    );
    assert_eq!(p["compared"], 1, "{p}");
    assert_eq!(p["not_compared"], 5, "{p}");

    // Cuando se compararon todas, la frase queda idéntica a la de siempre.
    write(&d, "app/candbig19gn.py", &candidate19gn(true));
    let (code, out, err) = run(&d, &["--exists", "app/candbig19gn.py"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out, "  nothing similar among the 1 symbols analyzed\n", "{out}");
    assert!(!err.contains("too small"), "sin no comparadas no avisa: {err:?}");
    let v = json(&d, &["--exists", "app/candbig19gn.py"]);
    assert!(v.get("compared").is_none(), "sin corte no agrega campos: {v}");
    assert!(v.get("not_compared").is_none(), "sin corte no agrega campos: {v}");
}

fn route_workspace19gn(name: &str) -> Dir {
    let d = fixture(name);
    write(
        &d,
        "mcview.one.toml",
        "[project]\nname = \"one\"\nroot = \"one\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"a.py\"]\nproduct_dirs = [\"a.py\"]\n",
    );
    write(
        &d,
        "mcview.workspace.toml",
        "[[routes]]\nname = \"rchain19gn\"\nsrc = \"one▸a.py::zzgnf0019gn\"\ndst = \"one▸a.py::zzgnf2019gn\"\n\n\
         [[routes]]\nname = \"rshort19gn\"\nsrc = \"one▸a.py::zzgnf0019gn\"\ndst = \"one▸a.py::zzgnf0219gn\"\n",
    );
    let mut chain = String::new();
    for i in 0..21 {
        if i < 20 {
            chain.push_str(&format!("def zzgnf{i:02}19gn(x):\n    return zzgnf{:02}19gn(x)\n\n\n", i + 1));
        } else {
            chain.push_str("def zzgnf2019gn(x):\n    return x\n");
        }
    }
    write(&d, "one/a.py", &chain);
    d
}

#[test]
fn route_marks_the_cut_and_says_where_the_full_list_is() {
    let d = route_workspace19gn("gn-route");
    let (code, out, err) = run(&d, &["--config", "mcview.one.toml", "--route", "rchain19gn"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("… and 7 more chokepoints (full list in --json)"),
        "cuellos: marca el corte y da el texto completo: {out}"
    );
    assert!(
        out.contains("… and 7 more on the path (full list in --json)"),
        "camino: marca el corte y da el texto completo: {out}"
    );

    // `--json` and MCP already carry both lists whole.
    let v = json(&d, &["--config", "mcview.one.toml", "--route", "rchain19gn"]);
    assert_eq!(v["chokepoints"].as_array().unwrap().len(), 19, "{v}");
    assert_eq!(v["shortest_path"].as_array().unwrap().len(), 21, "{v}");
    let p = mcp(
        &d,
        "mcview_route",
        serde_json::json!({"name": "rchain19gn", "project": "one"}),
    );
    assert_eq!(p["chokepoints"].as_array().unwrap().len(), 19, "{p}");
    assert_eq!(p["shortest_path"].as_array().unwrap().len(), 21, "{p}");

    // Sin corte no hay aviso.
    let (code, out, err) = run(&d, &["--config", "mcview.one.toml", "--route", "rshort19gn"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        !out.contains("full list in --json"),
        "sin corte, silencio: {out}"
    );
}
