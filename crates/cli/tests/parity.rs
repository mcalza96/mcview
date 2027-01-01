//! Regression locks for the thin CLI (T-RUST-07, recorte M-179).
//!
//! Each test asserts on the RESULT (exact messages / exact JSON shapes), not
//! on "it ran". They run the built binary over tiny synthetic fixtures, so
//! they stay fast and hermetic.

mod common;
use common::*;
use std::fs;
use std::process::Command;


fn write_toml(dir: &std::path::Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("app").join("main.py"),
        "def main():\n    helper()\n\ndef helper():\n    return 1\n",
    )
    .unwrap();
    fs::write(dir.join("app").join("tool.py"), "VALUE = 1\n").unwrap();
}

fn run(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(dir)
        .output()
        .expect("mcview binary runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn run_stdin(dir: &std::path::Path, args: &[&str], input: &str) -> (i32, String, String) {
    use std::io::Write as _;
    use std::process::Stdio;
    let mut child = Command::new(bin())
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("mcview binary runs");
    child
        .stdin
        .as_mut()
        .expect("stdin piped")
        .write_all(input.as_bytes())
        .expect("stdin written");
    let out = child.wait_with_output().expect("mcview binary finishes");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn missing_config_reports_literal_and_code_1() {
    let dir = fixture("nocfg");
    let (code, _out, err) = run(&dir, &[]);
    // En Windows el proceso ve la carpeta tal como la creó la prueba
    // (`canonicalize` agrega `\\?\`); en Mac `/var` es un enlace.
    let cwd = if cfg!(windows) {
        dir.to_string_lossy().into_owned()
    } else {
        fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned()
    };
    assert_eq!(code, 1, "config ausente sale con código 1");
    assert_eq!(
        err,
        format!(
            "could not find mcview.toml walking up from {cwd}.\n\
             Declaring the roots is mandatory. Run `mcview --init` at the project \
             root to derive a starter mcview.toml from what this project already \
             declares, read what it wrote, and check it with `mcview --map` before \
             believing a number — or write mcview.toml by hand, or pass \
             --config <path>.\n"
        ),
        "mensaje de config ausente, literal"
    );
}

#[test]
fn missing_project_config_names_the_variant() {
    let dir = fixture("noproj");
    let (code, _out, err) = run(&dir, &["--project", "nose"]);
    assert_eq!(code, 1);
    assert!(
        err.starts_with("could not find mcview.nose.toml walking up from "),
        "nombra mcview.nose.toml, fue: {err:?}"
    );
}

#[test]
fn to_without_weave_narrates_the_route_inside_the_project() {
    // T-RUST-19CB (a): sin weave, `--to` resuelve el destino en el mismo
    // repo y narra la ruta de A hacia B con `route_inside`.
    let dir = fixture("toinside");
    write_toml(&dir);
    let (code, out, _err) = run(&dir, &["--sequence", "main", "--to", "helper"]);
    assert_eq!(code, 0, "--to sale con código 0");
    assert!(out.contains("SEQUENCE — main"), "narra desde main:\n{out}");
    assert!(out.contains("helper"), "la narración contiene la ruta:\n{out}");
    assert!(
        !out.contains("needs the workspace weave"),
        "el literal ya no es la respuesta:\n{out}"
    );
}

#[test]
fn to_unreachable_without_weave_says_no_path_and_how_far_a_gets() {
    // T-RUST-19CB (b): B no alcanzable = mensaje explícito (no un
    // recorrido vacío), nombrando cuántos símbolos alcanza A; exit 0.
    let dir = fixture("tounreachable");
    write_toml(&dir);
    fs::write(
        dir.join("app").join("other.py"),
        "def other():\n    return 2\n",
    )
    .unwrap();
    let (code, out, _err) = run(&dir, &["--sequence", "main", "--to", "other"]);
    assert_eq!(code, 0, "--to sin ruta sale con código 0");
    assert!(
        out.contains("no path from «main» to «other»"),
        "mensaje explícito:\n{out}"
    );
    assert!(
        out.contains("reaches 2 symbols"),
        "dice cuántos símbolos alcanza main:\n{out}"
    );
}

#[test]
fn unknown_target_does_not_resolve() {
    let dir = fixture("noresolve");
    write_toml(&dir);
    // T-RUST-19DD: no resolver es un error de uso (rc=2), con el mensaje
    // en stderr; antes salía 0 y el mensaje iba a stdout.
    let (code, _out, err) = run(&dir, &["--orient", "no-existe-xyz"]);
    assert_eq!(code, 2, "did not resolve sale con 2, como los demás errores de uso");
    assert!(
        err.contains("did not resolve: no-existe-xyz"),
        "nombra el target, fue: {err:?}"
    );
    assert!(
        err.contains("declared modules: App"),
        "lista los módulos declarados, fue: {err:?}"
    );
}

#[test]
fn summary_json_shape_on_fixture() {
    let dir = fixture("sumjson");
    write_toml(&dir);
    let (code, out, _err) = run(&dir, &["--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["project"], "mini");
    assert_eq!(v["symbols"], 2, "main, helper");
    assert_eq!(
        v["duplicates"],
        serde_json::json!({"type12_grupos": 0, "type3_pares": 0}),
        "REDUNDANCY calculada: sin gemelos en este fixture"
    );
    for k in [
        "ALIVE_PRODUCT",
        "ALIVE_PRODUCT_WEAK",
        "ALIVE_NOT_PRODUCT",
        "ALIVE_BY_NESTING",
        "DEAD_CANDIDATE",
    ] {
        assert!(v["levels"][k].is_object(), "nivel {k} presente");
    }
}

const TWIN_A: &str = "def first():\n    x = compute(1)\n    y = compute(2)\n    total = x + y\n    return total\n";
const TWIN_B: &str = "def second():\n    a = compute(9)\n    b = compute(8)\n    s = a + b\n    return s\n";

#[test]
fn summary_counts_identical_twins_and_no_duplicates_nulls() {
    let dir = fixture("twins");
    write_toml(&dir);
    write_file(&dir, "app/a.py", TWIN_A);
    write_file(&dir, "app/b.py", TWIN_B);
    let (code, out, _err) = run(&dir, &["--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["duplicates"]["type12_grupos"], 1, "un grupo idéntico: {out}");
    assert_eq!(v["duplicates"]["type3_pares"], 0, "sin pares type3: {out}");
    let (code, out, _err) = run(&dir, &[]);
    assert_eq!(code, 0);
    // T-RUST-18D: la cola incluye las chicas (main/helper de 1 stmt
    // encolan aunque no agrupan), por eso 4 y no 2; el grupo real sigue
    // siendo 1 y los pares near 0.
    assert!(
        out.contains("REDUNDANCY (4 fingerprints: functions (≥4 statements, or identical in ≥3 files)"),
        "encabezado REDUNDANCY con el mínimo del config, fue: {out}"
    );
    assert!(out.contains("Type-1/2 (identical skeleton): 1 groups"), "fue: {out}");
    let (code, out, _err) = run(&dir, &["--json", "--no-duplicates"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["duplicates"], serde_json::Value::Null, "--no-duplicates anula");
    let (code, out, _err) = run(&dir, &["--no-duplicates"]);
    assert_eq!(code, 0);
    assert!(!out.contains("REDUNDANCY"), "sin sección con --no-duplicates, fue: {out}");
}

#[test]
fn summary_counts_nested_blocks() {
    let dir = fixture("blocks");
    write_toml(&dir);
    let blk = |name: &str| {
        format!(
            "def {name}(flag):\n    if flag:\n        x = compute(1)\n        y = compute(2)\n        return x + y\n    return 0\n"
        )
    };
    write_file(&dir, "app/a.py", &blk("alpha"));
    write_file(&dir, "app/b.py", &blk("beta"));
    let (code, out, _err) = run(&dir, &[]);
    assert_eq!(code, 0);
    assert!(
        out.contains("2 nested blocks with ≥3"),
        "los bloques if gemelos cuentan, fue: {out}"
    );
    assert!(out.contains("alpha/if"), "nombra el bloque, fue: {out}");
}

#[test]
fn duplicates_mode_lists_all_groups_and_pairs() {
    // T-RUST-17A: `--duplicates` lista TODOS (sin el preview 6+6 del
    // resumen); con target solo los que lo tocan; `--all` se acepta.
    let dir = fixture("duplicatesall");
    write_toml(&dir);
    // 8 funciones con el mismo esqueleto en un archivo: un grupo ×8.
    let mut many = String::new();
    for i in 0..8 {
        many.push_str(&format!(
            "def twin{i}():\n    x = compute({i})\n    y = compute({i})\n    total = x + y\n    return total\n"
        ));
    }
    write_file(&dir, "app/many.py", &many);
    write_file(&dir, "app/a.py", TWIN_A);

    let (code, out, _err) = run(&dir, &["--duplicates"]);
    assert_eq!(code, 0);
    assert!(out.contains("DUPLICATES — mini"), "encabezado, fue: {out}");
    assert!(
        out.contains("Type-1/2 (identical skeleton): 1 groups"),
        "un grupo idéntico, fue: {out}"
    );
    assert!(out.contains("×9"), "los 9 lugares sin recorte, fue: {out}");
    for i in 0..8 {
        assert!(out.contains(&format!("twin{i}")), "twin{i} listado, fue: {out}");
    }
    assert!(out.contains("Total: 1 (1 identical groups + 0 near pairs)"), "total, fue: {out}");

    let (code, out, _err) = run(&dir, &["--duplicates", "--all", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["total"], 1, "json total: {out}");
    assert_eq!(v["type12_grupos"], 1);
    assert_eq!(v["type3_pares"], 0);
    assert_eq!(v["type12"][0]["symbols"].as_array().map(|a| a.len()), Some(9));

    // Con target (módulo App): el grupo toca App, sale entero.
    let (code, out, _err) = run(&dir, &["--duplicates", "App", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["target"], "App");
    assert_eq!(v["total"], 1, "con target App: {out}");

    // Target que no resuelve: error con candidatas, nada adivinado.
    let (code, out, _err) = run(&dir, &["--duplicates", "no-existe-xyz", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert!(
        v["error"].as_str().is_some_and(|e| e.contains("no-existe-xyz")),
        "error nombra el target, fue: {out}"
    );
}

#[test]
fn orient_twins_by_default_and_not_with_no_twins() {
    let dir = fixture("orienttwins");
    write_toml(&dir);
    write_file(&dir, "app/a.py", TWIN_A);
    write_file(&dir, "app/b.py", TWIN_B);
    let (code, out, _err) = run(&dir, &["--orient", "App"]);
    assert_eq!(code, 0);
    assert!(out.contains("── ALREADY EXISTS ──"), "default trae gemelos, fue: {out}");
    assert!(out.contains("first"), "nombra el gemelo, fue: {out}");
    let (code, out, _err) = run(&dir, &["--orient", "App", "--no-twins"]);
    assert_eq!(code, 0);
    assert!(!out.contains("ALREADY EXISTS"), "--no-twins los omite, fue: {out}");
    let (code, out, _err) = run(&dir, &["--orient", "App", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["duplicates"].as_array().map(|a| a.len()), Some(1), "json: {out}");
    assert_eq!(v["duplicates"][0]["kind"], "identical");
}

const EXISTS_CANDIDATE: &str =
    "def helper():\n    a = compute(1)\n    b = compute(2)\n    c = a + b\n    return c\n";
const EXISTS_DUP: &str =
    "def helper():\n    x = compute(9)\n    y = compute(8)\n    z = x + y\n    return z\n";

#[test]
fn exists_reports_shape_and_name_matches() {
    let dir = fixture("exists");
    write_toml(&dir);
    write_file(&dir, "app/dup.py", EXISTS_DUP);
    write_file(&dir, "app/candidate.py", EXISTS_CANDIDATE);
    let (code, out, _err) = run(&dir, &["--exists", "app/candidate.py"]);
    assert_eq!(code, 0);
    // El orden entre archivos sigue el del directorio (os.walk): se
    // afirman las tres líneas literales, no su orden entre archivos.
    assert!(
        out.contains("  ⚠ helper: identical shape (jaccard 1.0) to app/dup.py:1\n"),
        "forma idéntica literal, fue: {out:?}"
    );
    assert!(
        out.contains("  · helper: 2 definitions already have that name: app/dup.py:1, app/main.py:4\n"),
        "nombre agrupado (T-RUST-19GR punto C), fue: {out:?}"
    );
    let (code, out, _err) = run(&dir, &["--exists", "app/candidate.py", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["new"], 1);
    assert_eq!(v["by_shape"][0]["jaccard"], 1.0);
    assert_eq!(v["by_shape"][0]["kind"], "identical");
    let wheres: Vec<&str> = v["by_name"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["already_in"].as_str().unwrap())
        .collect();
    assert!(wheres.contains(&"app/dup.py:1"), "nombres: {wheres:?}");
}

#[test]
fn exists_missing_file_exits_1_with_errno_2() {
    let dir = fixture("existsmissing");
    write_toml(&dir);
    let (code, _out, err) = run(&dir, &["--exists", "no-existe.py"]);
    assert_eq!(code, 1, "mismo código que el traceback de CPython");
    assert!(err.contains("(os error 2)"), "errno 2 visible, fue: {err:?}");
}

#[test]
fn exists_stdin_novel_function_says_nothing_similar() {
    let dir = fixture("existsstdin");
    write_toml(&dir);
    let mut child = Command::new(bin())
        .args(["--exists", "-"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("mcview binary runs");
    use std::io::Write;
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"def brand_new_function_xyz():\n    return 42\n")
        .unwrap();
    let out = child.wait_with_output().expect("mcview binary runs");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "  nothing similar among the 0 symbols compared by shape (1 too small to compare by shape, not checked for near copies)\n"
    );
}

#[test]
fn flow_mermaid_and_html_over_fixture() {
    let dir = fixture("flowfix");
    write_toml(&dir);
    write_file(
        &dir,
        "app/work.py",
        "def work():\n    helper()\n\ndef helper():\n    return 1\n",
    );
    write_file(&dir, "start.py", "def start():\n    work()\n");
    let (code, out, _err) = run(&dir, &["--orient", "App", "--flow"]);
    assert_eq!(code, 0);
    assert!(out.contains("── HOW YOU GET IN ──"), "flow de texto, fue: {out}");
    assert!(out.contains("work"), "la puerta es work, fue: {out}");
    let (code, out, _err) = run(&dir, &["--orient", "App", "--flow", "--mermaid", "map"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("flowchart TB"), "mermaid de mapa, fue: {out}");
    assert!(out.contains("subgraph OBJ[\"App\"]"), "el target es App, fue: {out}");
    let (code, out, _err) = run(&dir, &["--orient", "App", "--flow", "--mermaid"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("flowchart LR"), "mermaid de secuencia, fue: {out}");
    let (code, out, _err) = run(&dir, &["--orient", "App", "--flow", "--html"]);
    assert_eq!(code, 0);
    assert!(out.starts_with("<!doctype html>"), "página completa, fue: {out:.80}");
    assert!(out.contains("<h2>Temperature</h2>"), "sección de temperatura");
    assert!(out.contains("<h2>The route</h2>"), "sección de ruta");
    assert!(
        out.contains("<svg"),
        "la ruta se dibuja con DIA-02, no con texto mermaid"
    );
    assert!(
        !out.contains("<pre class=\"mermaid\">"),
        "sin figura mermaid en la página"
    );
    let (code, out, _err) = run(&dir, &["--orient", "App", "--flow", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["flow"]["target"], "App");
    assert_eq!(v["flow"]["gates_total"], 1, "una puerta: {out}");
}

#[test]
fn rust_fixture_product_file_seeds_and_marks_product() {
    // T-RUST-07E: fixture Rust multi-crate con `product_dirs` como ARCHIVO
    // (`crates/binapp/src/main.rs`, sin atributos en `main`/`local_helper`).
    // Candado: sobre agent-relay esto daba ALIVE_PRODUCT=0 porque la
    // siembra `root_module` solo veía símbolos con atributos. Los conteos
    // son los que mide Python sobre el mismo fixture (verificado a mano).
    let dir = fixture("rust07e");
    write_file(
        &dir,
        "mcview.toml",
        "[project]\nname = \"fix07e\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"crates/binapp/src/main.rs\", \"crates/binapp/tests/\"]\n\
         product_dirs = [\"crates/binapp/src/main.rs\"]\n",
    );
    write_file(
        &dir,
        "crates/binapp/Cargo.toml",
        "[package]\nname = \"binapp\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
         [dependencies]\nlibx = { path = \"../libx\" }\n",
    );
    write_file(
        &dir,
        "crates/libx/Cargo.toml",
        "[package]\nname = \"libx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write_file(
        &dir,
        "crates/binapp/src/main.rs",
        "fn main() {\n    local_helper();\n    libx::helper();\n}\n\n\
         fn local_helper() -> i32 {\n    1\n}\n",
    );
    write_file(
        &dir,
        "crates/libx/src/lib.rs",
        "pub fn helper() -> i32 {\n    2\n}\n\n\
         pub fn dead_fn() -> i32 {\n    3\n}\n\n\
         #[cfg(test)]\nmod pruebas {\n    #[test]\n    fn proves() {\n        assert_eq!(super::helper(), 2);\n    }\n}\n",
    );
    write_file(
        &dir,
        "crates/binapp/tests/it.rs",
        "#[test]\nfn counts() {\n    assert_eq!(libx::helper(), 2);\n}\n",
    );
    let (code, out, _err) = run(&dir, &["--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(
        v["symbols"], 6,
        "main, local_helper, helper, dead_fn, proves, counts: {out}"
    );
    assert_eq!(
        v["roots"],
        serde_json::json!({"root_module": 3}),
        "main (archivo raíz, T-RUST-19EG: solo ella siembra) + counts (tests/) + proves (#[cfg(test)]): {out}"
    );
    assert_eq!(
        v["levels"]["ALIVE_PRODUCT"]["n"], 3,
        "main, local_helper, helper: {out}"
    );
    assert_eq!(v["levels"]["ALIVE_PRODUCT_WEAK"]["n"], 0, "{out}");
    assert_eq!(
        v["levels"]["ALIVE_NOT_PRODUCT"]["n"], 2,
        "counts, proves: {out}"
    );
    assert_eq!(v["levels"]["DEAD_CANDIDATE"]["n"], 1, "dead_fn: {out}");
}

#[test]
fn seams_undeclared_branch_is_literal() {
    let dir = fixture("seams");
    write_toml(&dir);
    let (code, out, _err) = run(&dir, &["--seams"]);
    assert_eq!(code, 0);
    assert_eq!(
        out,
        "\n  mini: no `[seams]` in the .toml — nothing declared to detect.\n\
         \u{20} It is optional: without it the rest of the tool works the same.\n\n"
    );
}

fn write_dead_tree(dir: &std::path::Path) {
    fs::create_dir_all(dir.join("sub")).unwrap();
    fs::write(
        dir.join("sub/a.py"),
        "def vivo():\n    return 1\n\ndef muerto():\n    return 2\n",
    )
    .unwrap();
    fs::write(
        dir.join("b.py"),
        "from sub.a import vivo\nx = vivo()\n# muerto en comentario\n\
         s = \"muerto en string\"\nclass C:\n    muerto: int = 3\n",
    )
    .unwrap();
    fs::write(dir.join("nota.md"), "muerto en doc\nvivo tambien\n").unwrap();
    fs::write(
        dir.join("dyn.py"),
        "import importlib\nimportlib.import_module(\"muerto\")\n",
    )
    .unwrap();
}

#[test]
fn check_dead_symbols_json_matches_the_python_contract() {
    let dir = fixture("checkdead");
    write_dead_tree(&dir);
    let root = dir.to_string_lossy().into_owned();
    let (code, out, err) = run(
        &dir,
        &[
            "--check-dead",
            "--root",
            &root,
            "--symbols",
            "vivo,muerto",
            "--json",
        ],
    );
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json output");
    let rows = v["symbols"].as_array().expect("symbols array");
    assert_eq!(rows.len(), 2, "{out}");
    let vivo = &rows[0];
    assert_eq!(vivo["name"], "vivo", "{out}");
    assert_eq!(vivo["codigo_externo"], 2, "{out}");
    assert_eq!(vivo["doc"], 1, "{out}");
    assert_eq!(vivo["verdict"], "ALIVE — real reference", "{out}");
    let muerto = &rows[1];
    assert_eq!(muerto["name"], "muerto", "{out}");
    assert_eq!(muerto["codigo_externo"], 0, "{out}");
    assert_eq!(muerto["string"], 2, "{out}");
    assert_eq!(muerto["doc"], 1, "{out}");
    assert_eq!(muerto["homonimo"], 1, "{out}");
    assert_eq!(muerto["comentario"], 1, "{out}");
    assert_eq!(muerto["verdict"], "REVIEW — only in strings", "{out}");
    assert_eq!(v["importacion_dinamica"].as_array().unwrap().len(), 1, "{out}");
}

#[test]
fn check_dead_json_stdin_excludes_the_own_file() {
    let dir = fixture("checkdeadstdin");
    write_dead_tree(&dir);
    fs::write(dir.join("c.py"), "y = muerto()\n").unwrap();
    let root = dir.to_string_lossy().into_owned();
    let input = "[{\"name\":\"muerto\",\"loc\":\"sub/a.py:5\"}]";
    let (code, out, err) = run_stdin(
        &dir,
        &["--check-dead", "--root", &root, "--json-stdin", "--json"],
        input,
    );
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json output");
    // b.py has no code use of muerto (comment/string/homonym only); c.py does.
    assert_eq!(v["symbols"][0]["codigo_externo"], 1, "{out}");
    assert_eq!(v["symbols"][0]["loc"], "sub/a.py:5", "{out}");
}

#[test]
fn check_dead_rust_solo_rs_es_alivo() {
    // T-RUST-16A: un símbolo usado solo desde un `.rs` es ALIVE (antes el
    // escáner ni abría `.rs`: todo salía «no references»).
    let dir = fixture("checkdeadrs");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/lib.rs"),
        "pub fn solo_rs() -> i32 { 1 }\n\
         pub fn mismo_rs() -> i32 { 2 }\n\
         pub fn muerto_rs() -> i32 { 3 }\n\
         fn interno() -> i32 { mismo_rs() }\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.rs"),
        "fn main() -> i32 {\n    let _ = \"muerto_rs\";\n    solo_rs()\n}\n\
         // muerto_rs en comentario\n",
    )
    .unwrap();
    let root = dir.to_string_lossy().into_owned();
    let input = "[{\"name\":\"solo_rs\",\"loc\":\"src/lib.rs:1\"},\
                  {\"name\":\"mismo_rs\",\"loc\":\"src/lib.rs:2\"},\
                  {\"name\":\"muerto_rs\",\"loc\":\"src/lib.rs:3\"}]";
    let (code, out, err) = run_stdin(
        &dir,
        &["--check-dead", "--root", &root, "--json-stdin", "--json"],
        input,
    );
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json output");
    let fila = |n: &str| {
        v["symbols"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == n)
            .unwrap_or_else(|| panic!("falta {n}: {out}"))
            .clone()
    };
    // Usado solo desde otro `.rs`: ALIVE con un código externo.
    let solo = fila("solo_rs");
    assert_eq!(solo["codigo_externo"], 1, "{out}");
    assert_eq!(solo["verdict"], "ALIVE — real reference", "{out}");
    // Usado solo en su propio `.rs`, en otra línea: también ALIVE (solo
    // se excluye la línea exacta de la definición).
    let mismo = fila("mismo_rs");
    assert_eq!(mismo["codigo_externo"], 1, "{out}");
    assert_eq!(mismo["verdict"], "ALIVE — real reference", "{out}");
    // Solo comentario y string en `.rs`: nunca ALIVE.
    let muerto = fila("muerto_rs");
    assert_eq!(muerto["codigo_externo"], 0, "{out}");
    assert_eq!(muerto["comentario"], 1, "{out}");
    assert_eq!(muerto["string"], 1, "{out}");
    assert_eq!(muerto["verdict"], "REVIEW — only in strings", "{out}");
}

#[test]
fn check_dead_astro_frontmatter_y_script_son_codigo() {
    // T-RUST-18A: un símbolo usado solo desde un `.astro` (frontmatter o
    // `<script>`) es ALIVE; el que ningún `.astro` usa sigue DEAD.
    let dir = fixture("checkdeadastro");
    fs::write(
        dir.join("lib.ts"),
        "export function vive_astro() {}\n\
         export function vive_script() {}\n\
         export function muerta_astro() {}\n",
    )
    .unwrap();
    fs::write(
        dir.join("Layout.astro"),
        "---\n\
         import { vive_astro } from \"./lib\";\n\
         vive_astro();\n\
         ---\n\
         <h1>Hola</h1>\n",
    )
    .unwrap();
    fs::write(
        dir.join("Widget.astro"),
        "<div>\n\
         <script>\n\
         import { vive_script } from \"./lib\";\n\
         vive_script();\n\
         </script>\n\
         </div>\n",
    )
    .unwrap();
    let root = dir.to_string_lossy().into_owned();
    let input = "[{\"name\":\"vive_astro\",\"loc\":\"lib.ts:1\"},\
                  {\"name\":\"vive_script\",\"loc\":\"lib.ts:2\"},\
                  {\"name\":\"muerta_astro\",\"loc\":\"lib.ts:3\"}]";
    let (code, out, err) = run_stdin(
        &dir,
        &["--check-dead", "--root", &root, "--json-stdin", "--json"],
        input,
    );
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json output");
    let fila = |n: &str| {
        v["symbols"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == n)
            .unwrap_or_else(|| panic!("falta {n}: {out}"))
            .clone()
    };
    // Usada solo desde el frontmatter de un `.astro`: ALIVE.
    let vive = fila("vive_astro");
    assert_eq!(vive["codigo_externo"], 2, "{out}");
    assert_eq!(vive["verdict"], "ALIVE — real reference", "{out}");
    // Usada solo desde un `<script>` de un `.astro`: ALIVE.
    let script = fila("vive_script");
    assert_eq!(script["codigo_externo"], 2, "{out}");
    assert_eq!(script["verdict"], "ALIVE — real reference", "{out}");
    // Ningún `.astro` la usa: sigue DEAD.
    let muerta = fila("muerta_astro");
    assert_eq!(muerta["codigo_externo"], 0, "{out}");
    assert_eq!(muerta["verdict"], "no references", "{out}");
}

#[test]
fn check_dead_without_candidates_exits_1() {
    let dir = fixture("checkdeadempty");
    let root = dir.to_string_lossy().into_owned();
    let (code, _out, err) = run(&dir, &["--check-dead", "--root", &root]);
    assert_eq!(code, 1);
    assert_eq!(err, "faltan --symbols o --json-stdin\n");
}

/// `--check-dead` over `root`, which it cannot check, in text and JSON and
/// with both ways of naming the candidates: always exit 2 with `message`,
/// never a verdict.
fn assert_check_dead_reads_nothing(dir: &std::path::Path, root: &str, message: &str) {
    let base = ["--check-dead", "--root", root];
    let input = "[{\"name\":\"brumosa\",\"loc\":\"lib/nube.py:1\"}]";
    for candidates in [&["--symbols", "brumosa"][..], &["--json-stdin"]] {
        // `--symbols` does not read stdin: it may exit before the input is written.
        let run = |args: &[&str]| match candidates {
            ["--json-stdin"] => run_stdin(dir, args, input),
            _ => run(dir, args),
        };
        let args = [&base[..], candidates].concat();
        let (code, out, err) = run(&args);
        assert_eq!(code, 2, "{args:?}: {out}{err}");
        assert_eq!(out, "", "{args:?}");
        assert!(err.starts_with(&format!("mcview: {message}")), "{args:?}: {err}");
        assert!(!err.contains("no references"), "{args:?}: {err}");

        let args = [&args[..], &["--json"]].concat();
        let (code, out, json_err) = run(&args);
        assert_eq!(code, 2, "{args:?}: {out}{json_err}");
        let v: serde_json::Value = serde_json::from_str(&out).expect("json output");
        let error = v["error"].as_str().expect("error is text");
        assert_eq!(err, format!("mcview: {error}\n"), "{args:?}");
        assert_eq!(v, serde_json::json!({ "error": error }), "{args:?}");
    }
}

#[test]
fn check_dead_missing_root_exits_2() {
    let dir = fixture("checkdeadmissing");
    assert_check_dead_reads_nothing(&dir, "no-existe", "--root «no-existe» could not be read: ");
}

#[test]
fn check_dead_file_as_root_exits_2() {
    let dir = fixture("checkdeadfileroot");
    fs::write(dir.join("nube.py"), "brumosa()\n").unwrap();
    assert_check_dead_reads_nothing(&dir, "nube.py", "--root «nube.py» could not be read: ");
}

#[test]
fn check_dead_empty_root_exits_2() {
    let dir = fixture("checkdeademptyroot");
    fs::create_dir_all(dir.join("vacia")).unwrap();
    assert_check_dead_reads_nothing(
        &dir,
        "vacia",
        "--root «vacia» has no file this check can read\n",
    );
}

#[test]
fn check_dead_root_without_readable_files_exits_2() {
    let dir = fixture("checkdeadotherfiles");
    // An extension it does not look at, at both levels, and a folder it skips.
    fs::create_dir_all(dir.join("otros/sub")).unwrap();
    fs::create_dir_all(dir.join("otros/node_modules")).unwrap();
    fs::write(dir.join("otros/foto.png"), "brumosa").unwrap();
    fs::write(dir.join("otros/sub/datos.bin"), "brumosa").unwrap();
    fs::write(dir.join("otros/node_modules/nube.js"), "brumosa()\n").unwrap();
    assert_check_dead_reads_nothing(
        &dir,
        "otros",
        "--root «otros» has no file this check can read\n",
    );
}

#[test]
fn check_dead_error_escapes_the_root() {
    let dir = fixture("checkdeadescape");
    assert_check_dead_reads_nothing(
        &dir,
        "no\u{202e}existe",
        "--root «no\\u{202e}existe» could not be read: ",
    );
}

#[cfg(unix)]
#[test]
fn check_dead_root_without_permission_exits_2() {
    use std::os::unix::fs::PermissionsExt;
    let dir = fixture("checkdeadnoperm");
    let root = dir.join("cerrada");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("nube.py"), "brumosa()\n").unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o000)).unwrap();
    // root reads it anyway: nothing to check there.
    let blocked = fs::read_dir(&root).is_err();
    let result = std::panic::catch_unwind(|| {
        if blocked {
            assert_check_dead_reads_nothing(
                &dir,
                "cerrada",
                "--root «cerrada» could not be read: ",
            );
        } else {
            eprintln!("skipped: this user reads a folder without permissions");
        }
    });
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

#[test]
fn check_dead_with_one_file_read_keeps_its_answer() {
    let dir = fixture("checkdeadonefile");
    // An empty file counts as read, also when it is in a subfolder.
    for (root, file) in [("codigo", "codigo/nube.py"), ("hondo", "hondo/sub/vacio.py")] {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, if root == "codigo" { "x = 1\n" } else { "" }).unwrap();
        let args = ["--check-dead", "--root", root, "--symbols", "brumosa"];
        let (code, out, err) = run(&dir, &args);
        assert_eq!((code, err.as_str()), (0, ""), "{root}: {out}");
        assert!(out.contains("1/1 with no real reference at all."), "{root}: {out}");
        let (code, out, err) = run(&dir, &[&args[..], &["--json"]].concat());
        assert_eq!((code, err.as_str()), (0, ""), "{root}: {out}");
        let v: serde_json::Value = serde_json::from_str(&out).expect("json output");
        assert_eq!(v["symbols"][0]["verdict"], "no references", "{root}: {out}");
    }
    // Without candidates it still exits 1, before looking at the root.
    let (code, _, err) = run(&dir, &["--check-dead", "--root", "no-existe", "--symbols", ","]);
    assert_eq!((code, err.as_str()), (1, "nothing to verify\n"));
}

const TS_TWIN: &str = "export function sumPositive(items: number[]): number {\n  let total = 0;\n  for (const x of items) {\n    if (x > 0) {\n      total += x;\n    }\n  }\n  const doubled = total * 2;\n  const halved = doubled / 2;\n  return halved;\n}\n";
const TS_MAIN: &str = "import { sumPositive as a } from \"./a\";\nimport { sumPositive as b } from \"./b\";\nimport { sumPositive as c } from \"./c\";\nconsole.log(a([1]), b([2]), c([3]));\n";

fn write_ts_toml(dir: &std::path::Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"dupts\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/main.ts\"]\nproduct_dirs = [\"src/main.ts\"]\n",
    )
    .unwrap();
}

#[test]
fn summary_counts_identical_typescript_twins() {
    // T-RUST-18L: the dup-ts case (same 5-statement `sumPositive` in three
    // files) must form one Type-1/2 group. On main the TS extractor emits
    // no skeletons, so both asserts below fall on the result (0 groups).
    let dir = fixture("tstwins");
    write_ts_toml(&dir);
    write_file(&dir, "src/main.ts", TS_MAIN);
    write_file(&dir, "src/a.ts", TS_TWIN);
    write_file(&dir, "src/b.ts", TS_TWIN);
    write_file(&dir, "src/c.ts", TS_TWIN);
    let (code, out, _err) = run(&dir, &["--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["duplicates"]["type12_grupos"], 1, "un grupo idéntico TS: {out}");
    let (code, out, _err) = run(&dir, &["--orient", "src", "--json"]);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    let dups = v["duplicates"].as_array().expect("duplicates array");
    assert_eq!(dups.len(), 1, "una fila de gemelos: {out}");
    assert_eq!(dups[0]["kind"], "identical");
    let places = dups[0]["where"].as_array().expect("where array");
    assert_eq!(places.len(), 3, "los tres archivos: {out}");
    for f in ["src/a.ts", "src/b.ts", "src/c.ts"] {
        assert!(
            places.iter().any(|p| p.as_str().is_some_and(|s| s.contains(f))),
            "{f} en la fila: {out}"
        );
    }
}

/// T-RUST-19CA: `--locks` es gate de flujo: sale 1 si algún contrato queda
/// BROKEN, 0 si ninguno (texto y `--json`). La salida no cambia.
#[test]
fn locks_exit_code_is_one_only_when_a_contract_is_broken() {
    let dir = fixture("locksgate");
    write_toml(&dir);
    let toml = dir.join("mcview.toml");
    let mut base = fs::read_to_string(&toml).unwrap();
    base.push_str(
        "\n[[locks]]\nname = \"main cannot reach helper\"\nsrc = \"app/main.py:main\"\n\
         dst = \"app/main.py:helper\"\ncannot_reach = true\n",
    );
    fs::write(&toml, &base).unwrap();

    let (code, out, _err) = run(&dir, &["--locks"]);
    assert_eq!(code, 1, "un contrato BROKEN es gate: {out}");
    let (code, out, _err) = run(&dir, &["--locks", "--json"]);
    assert_eq!(code, 1, "también con --json: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["count"]["BROKEN"], 1, "{out}");
    assert!(v.get("broken").is_none(), "la salida del CLI no cambia: {out}");

    let dir = fixture("lockspass");
    write_toml(&dir);
    let toml = dir.join("mcview.toml");
    let mut base = fs::read_to_string(&toml).unwrap();
    base.push_str(
        "\n[[locks]]\nname = \"helper cannot reach main\"\nsrc = \"app/main.py:helper\"\n\
         dst = \"app/main.py:main\"\ncannot_reach = true\n",
    );
    fs::write(&toml, &base).unwrap();

    let (code, out, _err) = run(&dir, &["--locks"]);
    assert_eq!(code, 0, "todo cumplido: {out}");
    let (code, out, _err) = run(&dir, &["--locks", "--json"]);
    assert_eq!(code, 0, "todo cumplido con --json: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON válido");
    assert_eq!(v["count"]["PASS"], 1, "{out}");

    let dir = fixture("lockshelp");
    let (code, out, _err) = run(&dir, &["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("--locks"), "el --help nombra --locks: {out}");
    assert!(
        out.contains("BROKEN") && out.contains("exits 1"),
        "el --help documenta el gate: {out}"
    );
}
