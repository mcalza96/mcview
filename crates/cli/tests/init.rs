//! Candados de `mcview --init` en Rust (T-RUST-07D): gemelos de los de
//! `selfcheck/check_init_rust.py` del 04I, más la paridad Python/TypeScript
//! contra `bootstrap.py` congelado. Cada test afirma sobre el RESULTADO
//! (resumen y toml escritos), nunca sobre "corrió": en main el binario ni
//! conoce `--init`, y estos tests caen por aserción, no por excepción.

mod common;
use common::*;
use std::fs;
use std::path::Path;



fn toml(dir: &Path) -> String {
    fs::read_to_string(dir.join("mcview.toml")).unwrap()
}

fn line_starting(text: &str, prefix: &str) -> String {
    text.lines()
        .find(|l| l.starts_with(prefix))
        .unwrap_or_else(|| panic!("no line starting {prefix:?} in:\n{text}"))
        .to_string()
}

fn copy_tree(src: &Path, dst: &Path) {
    for entry in fs::read_dir(src).unwrap().flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            fs::create_dir_all(&to).unwrap();
            copy_tree(&from, &to);
        } else {
            fs::copy(&from, &to).unwrap();
        }
    }
}

#[test]
fn rust_fixture_proposes_rust_with_real_roots_no_false_warning() {
    let dir = fixture("fixture");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../selfcheck/rust_init_fixture");
    copy_tree(&src, &dir);

    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    // M-441: el resumen cuenta Rust y NO advierte fallback habiendo bins.
    assert!(out.contains("rust · 12 .rs files"), "resumen rust: {out}");
    assert!(out.contains("4 crate(s)"), "cuenta crates: {out}");
    assert!(out.contains("3 bin(s)"), "cuenta bins: {out}");
    assert!(
        out.contains("declared roots: 3 product · 2 test · 3 other"),
        "desglose producto/test: {out}"
    );
    assert!(
        !out.contains("nothing real was found"),
        "sin advertencia falsa: {out}"
    );

    let text = toml(&dir);
    assert!(
        text.contains("language = \"rust\""),
        "language rust:\n{text}"
    );
    let dirs = line_starting(&text, "dirs = ");
    for root in [
        "crates/alfa/src/main.rs",
        "crates/alfa/src/bin/tool.rs",
        "crates/beta/src/main.rs",
        "crates/alfa/tests/",
        "crates/beta/tests/",
        "crates/alfa/examples/",
        "crates/beta/benches/",
        "crates/gamma/src/lib.rs",
    ] {
        assert!(dirs.contains(root), "dirs debe contener {root}: {dirs}");
    }
    assert!(
        !dirs.contains("crates/delta/src/lib.rs"),
        "lib interna sin raíz propia: {dirs}"
    );
    assert!(
        !dirs.contains("\"./\""),
        "nada de fallback en un workspace: {dirs}"
    );
    let prod = line_starting(&text, "product_dirs = ");
    assert!(
        prod.contains("crates/alfa/src/main.rs"),
        "producto=bins: {prod}"
    );
    assert!(
        prod.contains("crates/alfa/src/bin/tool.rs"),
        "producto incluye src/bin: {prod}"
    );
    for non_product in ["tests/", "examples/", "benches/", "lib.rs"] {
        assert!(
            !prod.contains(non_product),
            "product_dirs no contiene {non_product}: {prod}"
        );
    }
}

#[test]
fn rust_without_any_bin_or_lib_warns_and_falls_back() {
    let dir = fixture("nobin");
    write(
        &dir,
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"solo\"]\n",
    );
    write(
        &dir,
        "solo/Cargo.toml",
        "[package]\nname = \"solo\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "solo/src/foo.rs", "pub fn f() {}\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(out.contains("0 bin(s)"), "cuenta 0 bins: {out}");
    assert!(
        out.contains("nothing real was found"),
        "la advertencia SÍ sale en fallback real: {out}"
    );
    let text = toml(&dir);
    assert!(!text.contains("\ndirs = "), "sin raíces no se escribe `dirs`: {text}");
}

#[test]
fn lone_crate_at_root_proposes_its_main() {
    let dir = fixture("lone");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"solo\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "src/lib.rs", "pub fn f() {}\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(out.contains("rust ·"), "lenguaje rust: {out}");
    assert!(
        !out.contains("nothing real was found"),
        "sin advertencia: {out}"
    );
    let dirs = line_starting(&toml(&dir), "dirs = ");
    assert!(dirs.contains("src/main.rs"), "dirs con el main: {dirs}");
    let prod = line_starting(&toml(&dir), "product_dirs = ");
    assert_eq!(
        prod, "product_dirs = [\"src/main.rs\"]",
        "producto = el main"
    );
}

#[test]
fn init_guard_json_and_force() {
    let dir = fixture("guard");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"solo\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "src/lib.rs", "pub fn f() {}\n");
    write(&dir, "mcview.toml", "sentinel\n");

    let (code, _out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 1, "sin --force no pisa: {err}");
    assert!(err.contains("already exists"), "mensaje del guard: {err}");
    assert_eq!(toml(&dir), "sentinel\n", "el archivo quedó intacto");

    // --json inspecciona sin el guard de escritura.
    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "--init --json sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json válido");
    assert_eq!(v["language"], "rust", "json language");
    assert_eq!(v["n_rs"], 2, "json n_rs");
    assert_eq!(v["rust_bins"][0][0], "src/main.rs", "json rust_bins");

    let (code, _out, _err) = run(&dir, &["--init", "--force"]);
    assert_eq!(code, 0, "--force sale 0");
    assert!(
        toml(&dir).starts_with("# Generated by `mcview --init`"),
        "el --force sí escribió la propuesta"
    );
}

#[test]
fn python_tree_proposes_python_unchanged() {
    let dir = fixture("pyplain");
    write(&dir, "a.py", "X = 1\n");
    write(&dir, "b.py", "Y = 2\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        out.contains("python · 2 .py · 0 .ts/.tsx"),
        "resumen python: {out}"
    );
    assert!(
        out.contains("nothing real was found"),
        "sin raíces reales, la advertencia sale: {out}"
    );
    let text = toml(&dir);
    assert!(
        !text.contains("language ="),
        "python es el default, sin línea:\n{text}"
    );
    assert!(!text.contains("\ndirs = "), "sin raíces no se escribe `dirs`: {text}");
}

/// AUD-23: sin entradas, ni el resumen ni el toml dicen que «todo es raíz»:
/// dicen que no hay ninguna y qué escribir.
#[test]
fn sin_entradas_dice_que_no_hay_raices() {
    let dir = fixture("sinraices");
    write(&dir, "a.py", "X = 1\n");
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "{err}");
    let text = toml(&dir);
    assert!(out.contains("no root is declared"), "{out}");
    assert!(text.contains("NO ROOT IS DECLARED"), "{text}");
    assert!(text.contains("dirs = [\"path/to/main_file\"]"), "{text}");
    for t in [&out, &text] {
        assert!(!t.to_lowercase().contains("whole directories"), "{t}");
    }
}

#[test]
fn python_registry_routes_and_entrypoints() {
    let dir = fixture("pyreg");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"x\"\nversion = \"0.1.0\"\n\n[project.scripts]\nfoo = \"app.main:main\"\n",
    );
    write(
        &dir,
        "app/main.py",
        "@register\ndef handler():\n    pass\n\nif __name__ == \"__main__\":\n    handler()\n",
    );
    write(
        &dir,
        "app/other.py",
        "@register\ndef other():\n    pass\n\n@router.get(\"/x\")\ndef route():\n    pass\n",
    );
    write(
        &dir,
        "app/conf.py",
        "@pytest.fixture\ndef fx():\n    pass\n",
    );
    write(&dir, "Dockerfile", "python3 app/main.py\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        !out.contains("nothing real was found"),
        "sin advertencia: {out}"
    );
    let text = toml(&dir);
    assert!(text.contains("root = \"app\""), "src_root app: {text}");
    assert!(
        text.contains("decorators = [\"register\"]"),
        "registro en 2+ archivos: {text}"
    );
    assert!(
        text.contains("route_methods = [\"get\"]"),
        "ruta http: {text}"
    );
    // T-RUST-18I: la raíz es lo que `__main__` llama (`handler`, definido en
    // el archivo; el `main` de scripts no existe ahí), no el archivo entero:
    // `main.py` sale de `dirs` y su llamada va a `[surfaces]`; `[services]`
    // sigue nombrando el archivo.
    assert!(
        !text.contains("dirs = "),
        "sin raíces de archivo entero: {text}"
    );
    assert!(
        text.contains("= [\"main.py:handler\"]"),
        "la raíz es lo que __main__ llama: {text}"
    );
    assert!(
        text.contains("main = \"main.py\""),
        "services sigue nombrando el archivo: {text}"
    );
}

#[test]
fn python_main_block_call_is_the_root_not_the_file() {
    // T-RUST-18I: la raíz es lo que el bloque `__main__` llama (`a:main`),
    // no el archivo entero: `ayuda` no tiene ningún uso y sale DEAD, y el
    // archivo no va a `dirs`. `[services]` sigue nombrando el archivo (el
    // alcance del proceso se deriva del grafo).
    let dir = fixture("pymain18i");
    write(
        &dir,
        "a.py",
        "def main():\n    return 1\n\ndef ayuda():\n    return 2\n\nif __name__ == \"__main__\":\n    main()\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        !text.contains("dirs = "),
        "sin raíces de archivo entero: {text}"
    );
    assert!(
        text.contains("[surfaces]"),
        "la llamada va a surfaces: {text}"
    );
    assert!(
        text.contains("= [\"a.py:main\"]"),
        "la raíz es lo que __main__ llama: {text}"
    );
    assert!(
        text.contains("a = \"a.py\""),
        "services sigue nombrando el archivo: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("ayuda"), "lo sin uso sale DEAD: {out}");
    assert!(!out.contains("a.py:1:main"), "la llamada sigue viva: {out}");
}

#[test]
fn python_server_starter_func_is_the_root_not_the_file() {
    // T-RUST-18I: el arranque del servidor califica igual (`b:serve`): lo que
    // solo `serve` NO alcanza sale DEAD y el archivo no va a `dirs`.
    let dir = fixture("pyserve18i");
    write(
        &dir,
        "b.py",
        "def serve():\n    import w\n    w.httpd.serve_forever()\n\ndef suelto():\n    return 1\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("= [\"b.py:serve\"]"),
        "la raíz es quien arranca el servidor: {text}"
    );
    assert!(
        !text.contains("dirs = "),
        "sin raíces de archivo entero: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("suelto"), "lo sin uso sale DEAD: {out}");
}

#[test]
fn python_project_scripts_func_is_the_root_not_the_file() {
    // T-RUST-18I: `[project.scripts] run = "c:main"` califica (`c:main`):
    // `resto` no tiene ningún uso y sale DEAD.
    let dir = fixture("pyscripts18i");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"x\"\nversion = \"0.1.0\"\n\n[project.scripts]\nrun = \"c:main\"\n",
    );
    write(
        &dir,
        "c.py",
        "def main():\n    return 1\n\ndef resto():\n    return 2\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("= [\"c.py:main\"]"),
        "la raíz es lo que scripts llama: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("resto"), "lo sin uso sale DEAD: {out}");
    assert!(!out.contains("c.py:1:main"), "la llamada sigue viva: {out}");
}

#[test]
fn python_imported_main_call_keeps_whole_file() {
    // Contrapeso T-RUST-18I: si `__main__` llama a algo IMPORTADO (no
    // definido en el archivo), no hay llamada nombrable y el archivo entra
    // entero, como antes — resolver el import es otra medición.
    let dir = fixture("pyimported18i");
    write(
        &dir,
        "hand.py",
        "def arranca():\n    return 1\n\ndef huerfana():\n    return 2\n",
    );
    write(
        &dir,
        "main.py",
        "from hand import arranca\n\nif __name__ == \"__main__\":\n    arranca()\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        line_starting(&text, "dirs = ").contains("\"main.py\""),
        "archivo entero como antes: {text}"
    );
    assert!(!text.contains("[surfaces]"), "sin surfaces activas: {text}");
}

#[test]
fn typescript_convention_roots_count_as_real() {
    let dir = fixture("tsconv");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"main\": \"index.ts\", \"dependencies\": {\"next\": \"14.0.0\"}}\n",
    );
    write(&dir, "a.ts", "export const a = 1;\n");
    write(&dir, "b.ts", "export const b = 1;\n");
    write(&dir, "app/page.tsx", "export default 1;\n");
    write(&dir, "app/route.ts", "export const r = 1;\n");
    write(&dir, "app/layout.tsx", "export const m = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        out.contains("loaded by framework CONVENTION"),
        "cuenta las de convención: {out}"
    );
    assert!(
        !out.contains("nothing real was found"),
        "sin advertencia falsa: {out}"
    );
    let text = toml(&dir);
    assert!(
        text.contains("language = \"typescript\""),
        "language typescript: {text}"
    );
    assert_eq!(line_starting(&text, "dirs = "), "dirs = [\"app/\"]");
    assert_eq!(
        line_starting(&text, "product_dirs = "),
        "product_dirs = [\"app/\"]"
    );
    assert!(
        !text.contains("declared in package.json"),
        "un main que no existe no se propone ni como comentario: {text}"
    );
}

#[test]
fn convention_without_framework_is_not_a_root() {
    // T-RUST-19AQ: la misma convención SIN `next` declarado no es raíz del
    // framework: los `page`/`route`/`layout` son módulos comunes y, sin
    // otra entrada real, cae al fallback con su advertencia.
    let dir = fixture("tsconvsin");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"main\": \"index.ts\"}\n",
    );
    write(&dir, "a.ts", "export const a = 1;\n");
    write(&dir, "b.ts", "export const b = 1;\n");
    write(&dir, "app/page.tsx", "export default 1;\n");
    write(&dir, "app/route.ts", "export const r = 1;\n");
    write(&dir, "app/layout.tsx", "export const m = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        !out.contains("loaded by framework CONVENTION"),
        "sin next no hay convención: {out}"
    );
    assert!(
        out.contains("nothing real was found"),
        "sin entradas reales avisa el fallback: {out}"
    );
    let text = toml(&dir);
    assert!(!text.contains("\ndirs = "), "sin raíces no se escribe `dirs`: {text}");
}

#[test]
fn stray_cargo_without_rs_majority_stays_python() {
    let dir = fixture("stray");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "a.py", "X = 1\n");
    write(&dir, "b.py", "Y = 2\n");
    write(&dir, "c.py", "Z = 3\n");
    write(&dir, "uno.rs", "pub fn f() {}\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        out.contains("python · 3 .py"),
        "un Cargo.toml suelto no vuelve rust el árbol: {out}"
    );
    assert!(
        !toml(&dir).contains("language = \"rust\""),
        "sin language rust: {}",
        toml(&dir)
    );
}

#[test]
fn astro_endpoint_verbs_become_decorator_roots() {
    // T-RUST-18B: los endpoints de Astro (src/pages/**/*.ts exportando un
    // verbo HTTP) son raíces de producto por convención. El init declara el
    // decorador `astro_route` que el extractor ya emite para esos verbos.
    let dir = fixture("astro");
    write(&dir, "package.json", "{\"name\": \"x\"}\n");
    write(
        &dir,
        "src/pages/api/battles/index.ts",
        "import type { APIRoute } from \"astro\";\n\nexport const prerender = false;\n\nexport const POST: APIRoute = () => new Response(\"x\");\n",
    );
    write(
        &dir,
        "src/pages/api/battles/[id].ts",
        "import type { APIRoute } from \"astro\";\n\nexport const GET: APIRoute = () => new Response(\"x\");\n",
    );
    write(
        &dir,
        "src/pages/preview-frame.ts",
        "export const GET = () => new Response(\"x\");\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("language = \"typescript\""),
        "language typescript: {text}"
    );
    assert!(
        text.contains("decorators = [\"astro_route\"]"),
        "declara el decorador astro_route: {text}"
    );
    assert!(
        !out.contains("NOTHING REAL WAS FOUND"),
        "los endpoints Astro son raíces reales: {out}"
    );
}

#[test]
fn workspace_package_exports_become_entrypoints() {
    // T-RUST-18H: cada paquete del workspace declara sus entradas
    // (`exports`, más `main`/`module`/`bin`) y el init las propone como
    // raíces de archivo con procedencia. Sin esto, un monorepo con todo
    // bajo `packages/*` cae al fallback de todo el repo.
    let dir = fixture("tsws");
    write(
        &dir,
        "package.json",
        "{\"name\": \"mono\", \"private\": true, \"workspaces\": [\"packages/*\"]}\n",
    );
    write(&dir, "pnpm-workspace.yaml", "packages:\n  - 'packages/*'\n");
    write(
        &dir,
        "packages/runonweb/package.json",
        "{\"name\": \"runonweb\", \"main\": \"./src/main.ts\", \"bin\": {\"cli\": \"./src/cli.ts\"}, \"exports\": {\".\": \"./src/index.ts\", \"./ocr\": {\"types\": \"./src/ocr/index.ts\", \"import\": \"./src/ocr/index.ts\", \"default\": \"./src/ocr/index.ts\"}}}",
    );
    write(&dir, "packages/runonweb/src/main.ts", "export const m = 1;\n");
    write(&dir, "packages/runonweb/src/cli.ts", "export const c = 1;\n");
    write(&dir, "packages/runonweb/src/index.ts", "export const i = 1;\n");
    write(&dir, "packages/runonweb/src/ocr/index.ts", "export const o = 1;\n");

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    let entries = v.get("entrypoints").and_then(|e| e.as_array()).expect("entrypoints");
    let rels: Vec<&str> = entries
        .iter()
        .map(|e| e[0].as_str().expect("rel"))
        .collect();
    assert_eq!(
        rels,
        vec![
            "packages/runonweb/src/main.ts",
            "packages/runonweb/src/cli.ts",
            "packages/runonweb/src/index.ts",
            "packages/runonweb/src/ocr/index.ts",
        ],
        "main+bin+exports (types/import/default colapsan en una): {out}"
    );
    assert!(
        entries.iter().all(|e| e[1].as_str().unwrap_or("").contains("packages/runonweb/package.json")),
        "procedencia por paquete: {out}"
    );
    assert!(
        !out.contains("nothing real was found"),
        "las entradas son raíces reales: {out}"
    );

    // Una entrada fantasma (no existe el archivo) no se propone.
    let dir2 = fixture("tswsghost");
    write(&dir2, "package.json", "{\"name\": \"x\"}\n");
    write(&dir2, "pnpm-workspace.yaml", "packages:\n  - 'packages/*'\n");
    write(
        &dir2,
        "packages/p/package.json",
        "{\"name\": \"p\", \"exports\": {\".\": \"./src/real.ts\", \"./otro\": \"./src/falta.ts\"}}",
    );
    write(&dir2, "packages/p/src/real.ts", "export const r = 1;\n");
    let (code, out, _err) = run(&dir2, &["--init", "--json"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    let rels: Vec<&str> = v
        .get("entrypoints")
        .and_then(|e| e.as_array())
        .map(|a| a.iter().map(|e| e[0].as_str().expect("rel")).collect())
        .unwrap_or_default();
    assert_eq!(rels, vec!["packages/p/src/real.ts"], "solo archivos reales: {out}");
}

#[test]
fn duplicate_index_stems_get_unique_service_keys_and_valid_toml() {
    // Retorno T-RUST-18H (falla 1): dos paquetes exportando `index.ts`
    // escribían `index = ...` dos veces y el toml no parseaba (openship,
    // línea 58: duplicate key). Las claves se califican por paquete.
    let dir = fixture("tssvcdup");
    write(
        &dir,
        "package.json",
        "{\"name\": \"m\", \"private\": true, \"workspaces\": [\"packages/*\"]}\n",
    );
    write(
        &dir,
        "packages/alfa/package.json",
        "{\"name\": \"alfa\", \"exports\": {\".\": \"./src/index.ts\"}}",
    );
    write(&dir, "packages/alfa/src/index.ts", "export const a = 1;\n");
    write(
        &dir,
        "packages/beta/package.json",
        "{\"name\": \"beta\", \"exports\": {\".\": \"./src/index.ts\", \"./cli\": \"./src/cli.ts\"}}",
    );
    write(&dir, "packages/beta/src/index.ts", "export const b = 1;\n");
    write(&dir, "packages/beta/src/cli.ts", "export const c = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let table: toml::Table = text.parse().expect("el toml generado debe parsear");
    let svc = table
        .get("services")
        .and_then(|s| s.as_table())
        .expect("[services] presente");
    assert_eq!(svc.len(), 3, "un servicio por entrypoint: {svc:?}");
    for key in ["index", "beta-index", "cli"] {
        assert!(svc.contains_key(key), "clave única {key}: {svc:?}");
    }
    assert!(
        !line_starting(&text, "dirs = ").contains("\"./\""),
        "sin fallback: {}",
        line_starting(&text, "dirs = ")
    );
}

#[test]
fn workspace_apps_and_packages_keep_entrypoints_in_dirs_despite_convention() {
    // Retorno T-RUST-18H (falla 2, forma openship en chico): con workspaces
    // `apps/*` + `packages/*` y archivos de convención, `dirs` y
    // `product_dirs` llevan las entradas detectadas, no `["./"]`, y no
    // quedan solo como comentarios.
    let dir = fixture("tswsconv");
    write(
        &dir,
        "package.json",
        "{\"name\": \"m\", \"private\": true, \"workspaces\": [\"apps/*\", \"packages/*\"]}\n",
    );
    write(
        &dir,
        "apps/web/package.json",
        "{\"name\": \"web\", \"main\": \"./src/main.ts\"}",
    );
    write(&dir, "apps/web/src/main.ts", "export const m = 1;\n");
    write(&dir, "apps/web/app/page.tsx", "export default 1;\n");
    write(
        &dir,
        "packages/lib/package.json",
        "{\"name\": \"lib\", \"exports\": {\".\": \"./src/index.ts\"}}",
    );
    write(&dir, "packages/lib/src/index.ts", "export const i = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    let dirs = line_starting(&text, "dirs = ");
    for root in ["apps/web/src/main.ts", "packages/lib/src/index.ts"] {
        assert!(dirs.contains(root), "dirs lleva {root}: {dirs}");
    }
    assert!(!dirs.contains("\"./\""), "nada de fallback: {dirs}");
    let prod = line_starting(&text, "product_dirs = ");
    for root in ["apps/web/src/main.ts", "packages/lib/src/index.ts"] {
        assert!(prod.contains(root), "product lleva {root}: {prod}");
    }
}

#[test]
fn next_app_dir_is_a_product_root_and_page_is_not_dead() {
    // M-466 (retorno 2 T-RUST-18H): el `--init` solo tomaba entradas de
    // `package.json` y dejaba fuera lo que el framework carga por convención;
    // en openship quedaban 238 DEAD en `apps/dashboard/src/app` y
    // `apps/web/src/app`. Para cada paquete con `next` en dependencias, su
    // `app/` (`src/app/`) y `pages/` van a `dirs` y a `product_dirs`.
    let dir = fixture("tsnextconv");
    write(
        &dir,
        "package.json",
        "{\"name\": \"m\", \"private\": true, \"workspaces\": [\"apps/*\", \"packages/*\"]}\n",
    );
    write(
        &dir,
        "apps/web/package.json",
        "{\"name\": \"web\", \"dependencies\": {\"next\": \"15.0.0\"}}\n",
    );
    write(
        &dir,
        "apps/web/src/app/page.tsx",
        "export default function Page() { return 1; }\n",
    );
    write(
        &dir,
        "packages/x/package.json",
        "{\"name\": \"x\", \"exports\": {\".\": \"./src/index.ts\"}}",
    );
    write(&dir, "packages/x/src/index.ts", "export const x = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    let dirs = line_starting(&text, "dirs = ");
    assert!(
        dirs.contains("apps/web/src/app/"),
        "dirs lleva el app router: {dirs}"
    );
    assert!(
        dirs.contains("packages/x/src/index.ts"),
        "dirs lleva el exports: {dirs}"
    );
    assert!(!dirs.contains("\"./\""), "nada de fallback: {dirs}");
    let prod = line_starting(&text, "product_dirs = ");
    assert!(
        prod.contains("apps/web/src/app/"),
        "product lleva el app router: {prod}"
    );

    // …y page.tsx no es DEAD: con su directorio como raíz, el grafo lo ve vivo.
    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(!out.contains("page.tsx"), "page.tsx vivo: {out}");
}

#[test]
fn react_email_emails_dir_is_product_and_template_not_dead() {
    // T-RUST-19EQ (A): un paquete con `react-email` en dependencias carga
    // por convención todo su `emails/`; esa carpeta va a `dirs` y a
    // `product_dirs` como las demás convenciones, y la plantilla (su
    // tipo de props y su componente) no sale DEAD.
    let dir = fixture("emaileqdefecto");
    write(
        &dir,
        "package.json",
        "{\"name\": \"m\", \"private\": true, \"workspaces\": [\"packages/*\"]}\n",
    );
    write(
        &dir,
        "packages/correo/package.json",
        "{\"name\": \"correo19eq\", \"dependencies\": {\"react-email\": \"2.0.0\"}}\n",
    );
    write(
        &dir,
        "packages/correo/emails/bienvenida.tsx",
        "type BienvenidaProps = { nombre: string };\nexport default function Bienvenida({ nombre }: BienvenidaProps) { return nombre; }\n",
    );
    write(
        &dir,
        "packages/x/package.json",
        "{\"name\": \"x\", \"exports\": {\".\": \"./src/index.ts\"}}",
    );
    write(&dir, "packages/x/src/index.ts", "export const x = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let dirs = line_starting(&text, "dirs = ");
    assert!(
        dirs.contains("packages/correo/emails/"),
        "dirs lleva emails/ del paquete react-email: {dirs}"
    );
    let prod = line_starting(&text, "product_dirs = ");
    assert!(
        prod.contains("packages/correo/emails/"),
        "product lleva emails/: {prod}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(!out.contains("bienvenida.tsx"), "la plantilla vive: {out}");
    assert!(!out.contains("Bienvenida"), "props y componente viven: {out}");
}

#[test]
fn react_email_dir_flag_dir_is_product_and_not_dead() {
    // T-RUST-19EQ (A): con `--dir` en `email dev`/`email export` manda esa
    // carpeta, declarada como la convención por defecto cuando no hay flag.
    let dir = fixture("emaileqdir");
    write(
        &dir,
        "package.json",
        "{\"name\": \"m\", \"private\": true, \"workspaces\": [\"packages/*\"]}\n",
    );
    write(
        &dir,
        "packages/correo/package.json",
        "{\"name\": \"correo19eq\", \"dependencies\": {\"react-email\": \"2.0.0\"}, \"scripts\": {\"email\": \"email dev --dir plantillas\", \"email:export\": \"email export --dir=plantillas\"}}\n",
    );
    write(
        &dir,
        "packages/correo/plantillas/despedida.tsx",
        "export default function Despedida() { return 1; }\n",
    );
    write(
        &dir,
        "packages/x/package.json",
        "{\"name\": \"x\", \"exports\": {\".\": \"./src/index.ts\"}}",
    );
    write(&dir, "packages/x/src/index.ts", "export const x = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let prod = line_starting(&text, "product_dirs = ");
    assert!(
        prod.contains("packages/correo/plantillas/"),
        "product lleva la carpeta de --dir: {prod}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(
        !out.contains("despedida.tsx"),
        "la plantilla de --dir vive: {out}"
    );
}

#[test]
fn emails_dir_without_react_email_dep_stays_dead() {
    // T-RUST-19EQ (A), contrario: sin `react-email` en dependencias, una
    // carpeta `emails/` es un módulo común y su plantilla sigue DEAD.
    let dir = fixture("emaileqsin");
    write(
        &dir,
        "package.json",
        "{\"name\": \"m\", \"private\": true, \"workspaces\": [\"packages/*\"]}\n",
    );
    write(
        &dir,
        "packages/correo/package.json",
        "{\"name\": \"correo19eq\", \"dependencies\": {\"otro19eq\": \"2.0.0\"}}\n",
    );
    write(
        &dir,
        "packages/correo/emails/bienvenida.tsx",
        "export default function Bienvenida() { return 1; }\n",
    );
    write(
        &dir,
        "packages/x/package.json",
        "{\"name\": \"x\", \"exports\": {\".\": \"./src/index.ts\"}}",
    );
    write(&dir, "packages/x/src/index.ts", "export const x = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let dirs = line_starting(&text, "dirs = ");
    assert!(
        !dirs.contains("packages/correo/emails/"),
        "sin la dependencia emails/ no se declara: {dirs}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(
        out.contains("bienvenida.tsx"),
        "la plantilla sin convención sigue DEAD: {out}"
    );
}

#[test]
fn scripts_inside_src_root_is_not_auxiliary() {
    // T-RUST-18C: un `scripts/` dentro de la raíz de código (root = src,
    // como `src/scripts/` de isbetter.ai) es producto, no auxiliary.
    let dir = fixture("srcscripts");
    write(&dir, "package.json", "{\"name\": \"x\"}\n");
    write(&dir, "src/index.ts", "export const i = 1;\n");
    write(&dir, "src/scripts/a.ts", "export const a = 1;\n");
    write(&dir, "src/scripts/b.ts", "export const b = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(text.contains("root = \"src\""), "src_root src: {text}");
    assert!(
        !text.contains("auxiliary"),
        "src/scripts/ no es auxiliary: {text}"
    );
}

#[test]
fn top_level_scripts_outside_src_root_stays_auxiliary() {
    // Contrapeso: un `scripts/` FUERA de la raíz de código sigue siendo
    // tooling y se declara auxiliary.
    let dir = fixture("topscripts");
    write(&dir, "package.json", "{\"name\": \"x\"}\n");
    write(&dir, "src/a.ts", "export const a = 1;\n");
    write(&dir, "src/b.ts", "export const b = 1;\n");
    write(&dir, "src/c.ts", "export const c = 1;\n");
    write(&dir, "scripts/tool.ts", "export const t = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(text.contains("root = \"src\""), "src_root src: {text}");
    assert!(
        text.contains("auxiliary = [\"scripts/\"]"),
        "scripts/ de afuera sigue auxiliary: {text}"
    );
}

#[test]
fn python_scripts_inside_app_root_counts_decorators() {
    // T-RUST-18C a nivel archivo: `is_aux` ya no salta `app/scripts/*.py`,
    // así que sus decoradores cuentan como raíces.
    let dir = fixture("pyscripts");
    write(&dir, "app/scripts/a.py", "@register\ndef a():\n    pass\n");
    write(&dir, "app/scripts/b.py", "@register\ndef b():\n    pass\n");
    write(&dir, "app/c.py", "X = 1\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(text.contains("root = \"app\""), "src_root app: {text}");
    assert!(
        text.contains("decorators = [\"register\"]"),
        "el registro en app/scripts cuenta: {text}"
    );
    assert!(
        !text.contains("auxiliary"),
        "app/scripts/ no es auxiliary: {text}"
    );
}

#[test]
fn react_router_routes_ts_files_become_entrypoints() {
    // T-RUST-18X: `app/routes.ts` de React Router v7 declara con
    // `route()` / `index()` / `layout()` qué archivo sirve cada URL; esos
    // archivos son entradas aunque nada los importe. Sin esto, en openship
    // `apps/email/client` quedaban 20 DEAD (`MailPage`, `ComposePage`,
    // `clientLoader`, `Layout`). Forma openship en chico, con `prefix`
    // anidado, un fantasma (no existe) y una ruta comentada (no declara).
    let dir = fixture("tsrrroutes");
    write(
        &dir,
        "package.json",
        "{\"name\": \"mail\", \"dependencies\": {\"react-router\": \"^7.0.0\"}}\n",
    );
    write(
        &dir,
        "app/routes.ts",
        "import { type RouteConfig, index, layout, prefix, route } from '@react-router/dev/routes';\n\nexport default [\n  index('page.tsx'),\n  route('/login', '(auth)/login/page.tsx'),\n  // route('/viejo', 'viejo/page.tsx'),\n  layout('(routes)/layout.tsx', [\n    route('/compose', '(routes)/mail/compose/page.tsx'),\n    prefix('/mail', [index('(routes)/mail/page.tsx')]),\n  ]),\n  route('/api/x', 'mailto-handler.ts'),\n  route('/falta', 'falta/page.tsx'),\n] satisfies RouteConfig;\n",
    );
    write(&dir, "app/page.tsx", "export default function Page() { return 1; }\n");
    write(
        &dir,
        "app/(auth)/login/page.tsx",
        "export default function LoginPage() { return 1; }\nexport function clientLoader() { return 1; }\n",
    );
    write(
        &dir,
        "app/(routes)/layout.tsx",
        "export default function MailLayout() { return 1; }\n",
    );
    write(
        &dir,
        "app/(routes)/mail/compose/page.tsx",
        "export default function ComposePage() { return 1; }\n",
    );
    write(
        &dir,
        "app/(routes)/mail/page.tsx",
        "export function clientLoader() { return 1; }\nexport default function MailPage() { return 1; }\n",
    );
    write(&dir, "app/mailto-handler.ts", "export const x = 1;\n");

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    let entries = v.get("entrypoints").and_then(|e| e.as_array()).expect("entrypoints");
    let rels: Vec<&str> = entries
        .iter()
        .map(|e| e[0].as_str().expect("rel"))
        .collect();
    assert_eq!(
        rels,
        vec![
            "app/page.tsx",
            "app/(auth)/login/page.tsx",
            "app/(routes)/layout.tsx",
            "app/(routes)/mail/compose/page.tsx",
            "app/(routes)/mail/page.tsx",
            "app/mailto-handler.ts",
        ],
        "index+route+layout+prefix anidado, en orden declarado: {out}"
    );
    assert!(
        entries.iter().all(|e| e[1]
            .as_str()
            .unwrap_or("")
            .contains("app/routes.ts (React Router)")),
        "procedencia routes.ts: {out}"
    );
    assert!(
        !out.contains("nothing real was found"),
        "las rutas son raíces reales: {out}"
    );

    // Fantasma y ruta comentada: no se proponen.
    assert!(
        !out.contains("falta/page.tsx") && !out.contains("viejo/page.tsx"),
        "ni fantasmas ni comentadas: {out}"
    );

    let (code, out, _err) = run(&dir, &["--init", "--force"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    let dirs = line_starting(&text, "dirs = ");
    // Con `root = "app"`, las entradas van en el espacio del config.
    for root in [
        "page.tsx",
        "(routes)/mail/page.tsx",
        "(routes)/mail/compose/page.tsx",
    ] {
        assert!(dirs.contains(root), "dirs lleva {root}: {dirs}");
    }
    assert!(!dirs.contains("\"./\""), "nada de fallback: {dirs}");

    // Candado: `routes.ts` con `route` a un `page.tsx` → su export default
    // y `clientLoader` vivos, no DEAD_CANDIDATE.
    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    for vivo in [
        "compose/page.tsx",
        "mail/page.tsx",
        "ComposePage",
        "MailPage",
        "clientLoader",
    ] {
        assert!(!out.contains(vivo), "{vivo} vivo, no DEAD: {out}");
    }
}

#[test]
fn react_router_root_tsx_framework_exports_are_roots() {
    // T-RUST-18Z: `app/root.tsx` es entrada por convención en React Router
    // v7 — sus exports de framework (`Layout`, `ErrorBoundary`, `default`,
    // `meta`, `links`, `loader`, `HydrateFallback`) cuentan como vivos
    // aunque nada los importe. Forma openship en chico
    // (`apps/email/client/app/root.tsx` con `Layout:65`,
    // `ErrorBoundary:105` falsos y `getServerTrpc` + `HotkeyRecorder`
    // reales). Un helper `export const` sin uso sigue DEAD.
    let dir = fixture("tsrrroot");
    write(
        &dir,
        "package.json",
        "{\"name\": \"mail\", \"dependencies\": {\"react-router\": \"^7.0.0\"}}\n",
    );
    write(
        &dir,
        "apps/email/client/app/root.tsx",
        "import { Links, Meta, Scripts } from \"react-router\";\n\
        export function Layout({ children }: { children: React.ReactNode }) {\n\
          return <html><body>{children}</body></html>;\n\
        }\n\
        \n\
        export function ErrorBoundary() {\n\
          return <p>algo fallo</p>;\n\
        }\n\
        \n\
        export default function App() {\n\
          return <Scripts />;\n\
        }\n\
        \n\
        export const meta = () => [{ title: \"x\" }];\n\
        export const links = () => [];\n\
        export const loader = async () => null;\n\
        export const HydrateFallback = () => <p>cargando</p>;\n\
        export function getServerTrpc() { return 1; }\n\
        export const HotkeyRecorder = () => 1;\n\
        export const helper = () => 1;\n",
    );

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    let decs = v.get("decorators").and_then(|e| e.as_array()).expect("decorators");
    assert!(
        decs.iter().any(|d| d[0] == "react_router_root"),
        "declara react_router_root: {out}"
    );
    assert!(
        !out.contains("NOTHING REAL WAS FOUND"),
        "el root.tsx es raíz real: {out}"
    );

    let (code, out, _err) = run(&dir, &["--init", "--force"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        toml(&dir).contains("decorators = [\"react_router_root\"]"),
        "el toml declara react_router_root"
    );

    // Candados: framework vivo, helpers sin uso DEAD.
    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    for vivo in [
        "Layout",
        "ErrorBoundary",
        "App",
        "meta",
        "links",
        "loader",
        "HydrateFallback",
    ] {
        assert!(!out.contains(vivo), "{vivo} vivo, no DEAD: {out}");
    }
    for muerto in ["getServerTrpc", "HotkeyRecorder", "helper"] {
        assert!(out.contains(muerto), "{muerto} sin uso sigue DEAD: {out}");
    }
}

#[test]
fn next_proxy_middleware_instrumentation_are_product_roots() {
    // T-RUST-19D: `proxy.ts`/`middleware.ts`/`instrumentation.ts` en la raíz
    // del paquete o en su `src/` los llama Next.js por nombre y ubicación
    // aunque nada los importe. Sin declararlos como entradas quedan fuera
    // de `dirs` y salen DEAD.
    let dir = fixture("tsnextspecial");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"dependencies\": {\"next\": \"15.0.0\"}}\n",
    );
    write(&dir, "proxy.ts", "export default function p() { return 1; }\n");
    write(&dir, "src/instrumentation.ts", "export function register() {}\n");
    write(&dir, "src/otro.ts", "export const o = 1;\n");

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    let rels: Vec<&str> = v
        .get("entrypoints")
        .and_then(|e| e.as_array())
        .map(|a| a.iter().map(|e| e[0].as_str().expect("rel")).collect())
        .unwrap_or_default();
    assert!(
        rels.contains(&"proxy.ts"),
        "proxy.ts es entrada: {rels:?}"
    );
    assert!(
        rels.contains(&"src/instrumentation.ts"),
        "src/instrumentation.ts es entrada: {rels:?}"
    );
    assert!(
        !rels.contains(&"src/otro.ts"),
        "un módulo común no es entrada: {rels:?}"
    );

    let (code, out, _err) = run(&dir, &["--init", "--force"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    for root in ["proxy.ts", "src/instrumentation.ts"] {
        assert!(
            line_starting(&text, "dirs = ").contains(root),
            "dirs lleva {root}: {}",
            line_starting(&text, "dirs = ")
        );
        assert!(
            line_starting(&text, "product_dirs = ").contains(root),
            "product lleva {root}"
        );
    }
    // En un monorepo el middleware vive en la raíz del paquete, no en `/`.
    let dir2 = fixture("tsnextspecialws");
    write(
        &dir2,
        "package.json",
        "{\"name\": \"m\", \"private\": true, \"workspaces\": [\"apps/*\"]}\n",
    );
    write(
        &dir2,
        "apps/web/package.json",
        "{\"name\": \"web\", \"dependencies\": {\"next\": \"15.0.0\"}}\n",
    );
    write(
        &dir2,
        "apps/web/middleware.ts",
        "export function middleware() { return 1; }\n",
    );
    // Igual que openship (`apps/dashboard/src/proxy.ts`): el especial bajo
    // `src/` del paquete también es raíz.
    write(
        &dir2,
        "apps/web/src/proxy.ts",
        "export function proxy() { return 1; }\n",
    );
    let (code, out, _err) = run(&dir2, &["--init", "--json"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    let rels: Vec<&str> = v
        .get("entrypoints")
        .and_then(|e| e.as_array())
        .map(|a| a.iter().map(|e| e[0].as_str().expect("rel")).collect())
        .unwrap_or_default();
    assert!(
        rels.contains(&"apps/web/middleware.ts"),
        "middleware del paquete es entrada: {rels:?}"
    );
    assert!(
        rels.contains(&"apps/web/src/proxy.ts"),
        "proxy bajo src/ del paquete es entrada: {rels:?}"
    );
}

#[test]
fn next_convention_files_beyond_page_layout_are_roots() {
    // T-RUST-19D: el App Router también carga `loading`, `error`,
    // `not-found`, `template`, `global-error` y `default` por nombre. Sin
    // ellos en la detección, `app/error.tsx` no cuenta como convención.
    let dir = fixture("tsnextconv19d");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"dependencies\": {\"next\": \"15.0.0\"}}\n",
    );
    for f in [
        "app/page.tsx",
        "app/loading.tsx",
        "app/error.tsx",
        "app/not-found.tsx",
        "app/template.jsx",
        "app/global-error.jsx",
        "app/default.ts",
    ] {
        write(&dir, f, "export default function X() { return 1; }\n");
    }

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    let conv: Vec<&str> = v
        .get("convention_roots")
        .and_then(|e| e.as_array())
        .map(|a| a.iter().map(|e| e.as_str().expect("rel")).collect())
        .unwrap_or_default();
    for f in [
        "app/loading.tsx",
        "app/error.tsx",
        "app/not-found.tsx",
        "app/template.jsx",
        "app/global-error.jsx",
        "app/default.ts",
    ] {
        assert!(conv.contains(&f), "{f} es raíz de convención: {conv:?}");
    }
    // Un componente con mayúscula NO es la convención (`Error.tsx` ≠ `error`).
    let dir2 = fixture("tsnextconvcase");
    write(&dir2, "package.json", "{\"name\": \"x\"}\n");
    write(
        &dir2,
        "lib/Error.tsx",
        "export function Error() { return 1; }\n",
    );
    let (code, out, _err) = run(&dir2, &["--init", "--json"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    assert!(
        v.get("convention_roots").is_none(),
        "Error.tsx con mayúscula no es convención: {out}"
    );
}

#[test]
fn server_actions_are_product_roots() {
    // T-RUST-19D: `'use server'` al inicio del archivo o en el cuerpo de
    // una función marca una server action: Next.js la llama por nombre
    // aunque nada la importe. El archivo es raíz de producto. Un string
    // igual en una asignación o en un comentario no cuenta.
    let dir = fixture("tsserveract");
    write(&dir, "package.json", "{\"name\": \"x\"}\n");
    write(
        &dir,
        "app/actions.ts",
        "'use server';\nexport async function guarda() { return 1; }\n",
    );
    write(
        &dir,
        "app/form.tsx",
        "export async function guarda() { \"use server\"; return 1; }\n",
    );
    write(
        &dir,
        "app/plain.ts",
        "export const x = \"use server\";\nexport const y = 1;\n",
    );
    write(
        &dir,
        "app/nota.ts",
        "// 'use server'\nexport const z = 1;\n",
    );

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    let entries: Vec<(&str, &str)> = v
        .get("entrypoints")
        .and_then(|e| e.as_array())
        .map(|a| {
            a.iter()
                .map(|e| (e[0].as_str().expect("rel"), e[1].as_str().expect("why")))
                .collect()
        })
        .unwrap_or_default();
    let rels: Vec<&str> = entries.iter().map(|(r, _)| *r).collect();
    assert!(
        rels.contains(&"app/actions.ts"),
        "directiva al inicio es raíz: {rels:?}"
    );
    assert!(
        rels.contains(&"app/form.tsx"),
        "directiva en el cuerpo es raíz: {rels:?}"
    );
    assert!(
        !rels.contains(&"app/plain.ts"),
        "string en asignación no cuenta: {rels:?}"
    );
    assert!(
        !rels.contains(&"app/nota.ts"),
        "comentario no cuenta: {rels:?}"
    );
    assert!(
        entries.iter().all(|(r, w)| !r.contains("actions") || w.contains("use server")),
        "la procedencia dice server action: {entries:?}"
    );

    let (code, out, _err) = run(&dir, &["--init", "--force"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        line_starting(&text, "product_dirs = ").contains("actions.ts"),
        "la action es producto: {}",
        line_starting(&text, "product_dirs = ")
    );
}

#[test]
fn typescript_test_areas_use_patterns_not_dir_lists() {
    // T-RUST-19D: los tests de Next.js viven junto al código (`*.test.*`,
    // `*.spec.*`) o en `__tests__/` a cualquier profundidad: `[areas] test`
    // declara el patrón, no la lista de directorios a mano.
    let dir = fixture("tstestpat");
    write(&dir, "package.json", "{\"name\": \"x\"}\n");
    write(&dir, "a.ts", "export const a = 1;\n");
    write(&dir, "__tests__/a.test.ts", "export const t = 1;\n");
    write(&dir, "sub/__tests__/b.spec.ts", "export const t = 1;\n");
    write(&dir, "sub/c.test.ts", "export const t = 1;\n");

    let (code, out, _err) = run(&dir, &["--init", "--force"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    assert_eq!(
        line_starting(&text, "test = "),
        "test = [\"**/__tests__/**\", \"**/*.test.*\", \"**/*.spec.*\", \"sub/c.test.ts\"]",
        "patrones más el suelto con nombre propio: {text}"
    );
    // T-RUST-19Y: el suelto (`sub/c.test.ts`, junto al código y fuera de
    // `__tests__/`) también es raíz: lo que solo él toca no sale DEAD.
    // Un patrón `**` no casa con el `startswith` de `area_of`, así que el
    // archivo se nombra uno por uno.
    assert!(
        line_starting(&text, "dirs = ").contains("sub/c.test.ts"),
        "el test suelto es raíz: {text}"
    );
}

fn count_patron(text: &str) -> usize {
    text.lines().filter(|l| l.contains("patron = ")).count()
}

#[test]
fn latency_supabase_deps_derive_their_sinks() {
    // T-RUST-19I candado 1: package.json con `@supabase/supabase-js` ⇒ el
    // toml trae sus sinks (M-468).
    let dir = fixture("latsup");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"dependencies\": {\"next\": \"14.0.0\", \"@supabase/supabase-js\": \"2.0.0\"}}",
    );
    write(
        &dir,
        "app/page.tsx",
        "export default function P() { return 1; }\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    assert!(text.contains("[latency]"), "sección latency: {text}");
    for sink in [
        "fetch",
        "ky.*",
        "*.from",
        "*.rpc",
        "*.auth.getUser",
        "*.auth.getSession",
        "*.storage.from",
    ] {
        assert!(
            text.contains(&format!("patron = \"{sink}\"")),
            "falta el sink {sink}: {text}"
        );
    }
    assert!(
        !text.contains("prisma"),
        "sin prisma no hay sinks de prisma: {text}"
    );
    assert!(
        !text.contains("axios"),
        "sin axios no hay sinks de axios: {text}"
    );
}

#[test]
fn latency_prisma_deps_derive_their_sinks() {
    // T-RUST-19I candado 2: con `@prisma/client` ⇒ los suyos.
    let dir = fixture("latprisma");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"dependencies\": {\"@prisma/client\": \"5.0.0\"}}",
    );
    write(&dir, "a.ts", "export const a = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    for sink in [
        "fetch",
        "ky.*",
        "prisma.*.find*",
        "prisma.*.create*",
        "prisma.*.update*",
        "prisma.*.delete*",
        "*.$queryRaw*",
    ] {
        assert!(
            text.contains(&format!("patron = \"{sink}\"")),
            "falta el sink {sink}: {text}"
        );
    }
    assert!(
        !text.contains("supabase") && !text.contains("*.from"),
        "sin supabase no hay sinks de supabase: {text}"
    );
}

#[test]
fn latency_without_deps_is_just_the_baseline() {
    // T-RUST-19I candado 3: sin dependencias ⇒ solo los defectos (fetch,
    // ky), nada específico de ninguna librería.
    let dir = fixture("latbase");
    write(&dir, "package.json", "{\"name\": \"x\"}");
    write(&dir, "a.ts", "export const a = 1;\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    assert_eq!(count_patron(&text), 2, "solo los dos defectos: {text}");
    assert!(text.contains("patron = \"fetch\""), "fetch: {text}");
    assert!(text.contains("patron = \"ky.*\""), "ky: {text}");
}

#[test]
fn latency_hand_edited_table_survives_force() {
    // T-RUST-19I candado 4: `[latency]` editado a mano ⇒ `--init` no lo
    // pisa: sin --force el guard frena, con --force re-deriva todo menos
    // la tabla del usuario.
    let dir = fixture("latkeep");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"dependencies\": {\"@supabase/supabase-js\": \"2.0.0\"}}",
    );
    write(&dir, "a.ts", "export const a = 1;\n");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"x\"\nroot = \".\"\n\n[latency]\nsinks = [\n  { patron = \"mano.mia\", clase = \"http\" },\n]\n",
    );

    let (code, _out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 1, "sin --force no pisa: {err}");
    assert!(
        toml(&dir).contains("mano.mia"),
        "el guard dejó el archivo intacto"
    );

    let (code, out, _err) = run(&dir, &["--init", "--force"]);
    assert_eq!(code, 0, "--force sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml reescrito debe parsear"
    );
    assert!(
        text.contains("patron = \"mano.mia\""),
        "la edición a mano sigue: {text}"
    );
    assert!(
        !text.contains("*.auth.getUser"),
        "no mezcló los derivados de supabase sobre la edición: {text}"
    );
}

#[test]
fn python_lib_api_roots_keep_public_alive() {
    // T-RUST-19O: la API publicada es raíz (su `__init__.py` + superficies
    // `archivo:Nombre` donde está definido lo que el `__init__` importa);
    // `_privada` sin uso en un módulo privado sigue DEAD.
    let dir = fixture("pylib19o");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    write(
        &dir,
        "demo/__init__.py",
        "from demo.mod import Cosa\n\n__all__ = [\"Cosa\"]\n",
    );
    write(
        &dir,
        "demo/mod.py",
        "class Cosa:\n    pass\n\ndef ayuda(c):\n    return c\n",
    );
    write(&dir, "demo/_secreto.py", "def _privada():\n    return 1\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        !out.contains("nothing real was found"),
        "la API publicada es raíz real: {out}"
    );
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    assert!(
        line_starting(&text, "dirs = ").contains("demo/__init__.py"),
        "el init es raíz: {text}"
    );
    assert!(
        !line_starting(&text, "dirs = ").contains("demo/mod.py"),
        "el módulo plano no es raíz entera: {text}"
    );
    assert!(
        text.contains("= [\"demo/__init__.py:Cosa\"]"),
        "el reexport va a surfaces: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("_privada"), "lo privado sin uso sale DEAD: {out}");
    assert!(out.contains("ayuda"), "lo no importado sale DEAD: {out}");
    assert!(!out.contains("Cosa"), "la API vive: {out}");
}

#[test]
fn init_rust_build_por_defecto_es_entrypoint_calificado() {
    // T-RUST-19S candado 1 (lado init): `build.rs` por defecto se declara
    // como lo que Cargo ejecuta —su `main`— vía entrypoint calificado
    // (`build.rs:main`), que render lleva a `[services]` (archivo) y a
    // `[surfaces]` (ese solo símbolo), nunca a `dirs` de archivo entero.
    let dir = fixture("builddefecto");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"solo\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "build.rs", "fn main() {}\n");
    write(&dir, "src/main.rs", "fn main() {}\n");

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "--init --json sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json válido");
    let eps: Vec<&str> = v["entrypoints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e[0].as_str().unwrap())
        .collect();
    assert!(
        eps.contains(&"build.rs:main"),
        "el build por defecto es entrypoint calificado: {eps:?}"
    );

    let (code, _out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "--init sale 0");
    let text = toml(&dir);
    assert!(
        text.contains("build.rs:main"),
        "surfaces siembra ese solo símbolo: {text}"
    );
    let dirs = line_starting(&text, "dirs = ");
    assert!(
        !dirs.contains("build.rs"),
        "el archivo entero no es raíz: {dirs}"
    );
}

#[test]
fn init_rust_build_propio_reemplaza_al_defecto() {
    // T-RUST-19S candado 2: `[package] build = "otro.rs"` declara ese
    // archivo (su `main`) y apaga el `build.rs` por defecto aunque exista.
    let dir = fixture("buildpropio");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"solo\"\nversion = \"0.1.0\"\nbuild = \"otro.rs\"\n",
    );
    write(&dir, "build.rs", "fn main() {}\n");
    write(&dir, "otro.rs", "fn main() {}\n");
    write(&dir, "src/main.rs", "fn main() {}\n");

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "--init --json sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json válido");
    let eps: Vec<&str> = v["entrypoints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e[0].as_str().unwrap())
        .collect();
    assert!(
        eps.contains(&"otro.rs:main"),
        "la ruta propia es entrypoint: {eps:?}"
    );
    assert!(
        !eps.iter().any(|e| e.starts_with("build.rs")),
        "el defecto queda apagado: {eps:?}"
    );

    let (code, _out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "--init sale 0");
    let text = toml(&dir);
    assert!(text.contains("otro.rs:main"), "surfaces: {text}");
    assert!(!text.contains("build.rs"), "ni dirs ni surfaces: {text}");
}

#[test]
fn init_rust_targets_con_path_propio_son_bins() {
    // T-RUST-19S candado 3: `[[bin]]`, `[[example]]` y `[[bench]]` con
    // `path` propio son raíces. La ruta bajo el directorio convencional
    // ya la cubre `examples/` / `benches/`; la de fuera entra a `rust_bins`.
    let dir = fixture("targetspath");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"solo\"\nversion = \"0.1.0\"\n\n\
         [[bin]]\nname = \"cli\"\npath = \"tools/cli.rs\"\n\n\
         [[example]]\nname = \"demo\"\npath = \"tools/demo.rs\"\n\n\
         [[bench]]\nname = \"conv\"\npath = \"benches/conv.rs\"\n",
    );
    write(&dir, "tools/cli.rs", "fn main() {}\n");
    write(&dir, "tools/demo.rs", "fn main() {}\n");
    write(&dir, "benches/conv.rs", "fn main() {}\n");
    write(&dir, "src/main.rs", "fn main() {}\n");

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "--init --json sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json válido");
    let bins: Vec<&str> = v["rust_bins"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e[0].as_str().unwrap())
        .collect();
    assert!(
        bins.contains(&"tools/cli.rs"),
        "[[bin]] con path propio es bin: {bins:?}"
    );
    assert!(
        bins.contains(&"tools/demo.rs"),
        "[[example]] fuera de examples/ es bin: {bins:?}"
    );
    assert!(
        !bins.contains(&"benches/conv.rs"),
        "la ruta convencional ya la cubre benches/: {bins:?}"
    );

    let (code, _out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "--init sale 0");
    let text = toml(&dir);
    let dirs = line_starting(&text, "dirs = ");
    assert!(dirs.contains("tools/cli.rs"), "dirs: {dirs}");
    assert!(dirs.contains("tools/demo.rs"), "dirs: {dirs}");
    assert!(dirs.contains("benches/"), "el directorio sigue: {dirs}");
}

#[test]
fn init_tests_under_hidden_dirs_are_test_area() {
    // T-RUST-19Y candado 1: tests bajo carpetas ocultas (`.github/x/tests`)
    // van al área test, como en la raíz. Lo que solo el test toca vive.
    let dir = fixture("hidden19y");
    write(&dir, "lib/nucleo.py", "def muerta():\n    return 1\n");
    write(
        &dir,
        ".github/x/tests/t_prueba.py",
        "def ayuda_test():\n    return 2\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado debe parsear"
    );
    assert!(
        line_starting(&text, "dirs = ").contains(".github/x/tests/"),
        "el dir de tests oculto es raíz: {text}"
    );
    assert!(
        line_starting(&text, "test = ").contains(".github/x/tests/"),
        "el dir de tests oculto es área test: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("muerta"), "lo sin uso sale DEAD: {out}");
    assert!(
        !out.contains("ayuda_test"),
        "lo que solo el test toca vive: {out}"
    );
}

#[test]
fn init_scattered_test_files_are_test_roots() {
    // T-RUST-19Y candado 1 (archivos): `test_*.py`, `*_test.py` y
    // `conftest.py` fuera de un directorio de test también son área test.
    let dir = fixture("loose19y");
    write(&dir, "lib/nucleo.py", "def muerta():\n    return 1\n");
    write(&dir, "conftest.py", "def ayuda_conf():\n    return 1\n");
    write(&dir, "test_suelto.py", "def ayuda_suelto():\n    return 1\n");
    write(&dir, "otro_test.py", "def ayuda_otro():\n    return 1\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let dirs = line_starting(&text, "dirs = ");
    for f in ["conftest.py", "test_suelto.py", "otro_test.py"] {
        assert!(dirs.contains(f), "el test suelto {f} es raíz: {dirs}");
    }
    let area = line_starting(&text, "test = ");
    for f in ["conftest.py", "test_suelto.py", "otro_test.py"] {
        assert!(area.contains(f), "el test suelto {f} es área test: {area}");
    }
    assert!(
        !text.contains("product_dirs"),
        "los tests no son producto: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("muerta"), "lo sin uso sale DEAD: {out}");
    for vivo in ["ayuda_conf", "ayuda_suelto", "ayuda_otro"] {
        assert!(!out.contains(vivo), "el test suelto {vivo} vive: {out}");
    }
}

#[test]
fn init_examples_are_roots_outside_product() {
    // T-RUST-19Y candado 2: `examples/a.py` con una función usada solo
    // ahí queda viva, en su área propia y fuera de producto.
    let dir = fixture("ejemplos19y");
    write(&dir, "lib/nucleo.py", "def muerta():\n    return 1\n");
    write(
        &dir,
        "examples/a.py",
        "def solo_ejemplo():\n    return 3\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        line_starting(&text, "dirs = ").contains("examples/"),
        "examples/ es raíz: {text}"
    );
    assert!(
        line_starting(&text, "examples = ").contains("examples/"),
        "examples/ tiene área propia: {text}"
    );
    assert!(
        !text.contains("product_dirs"),
        "los ejemplos no son producto: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("muerta"), "lo sin uso sale DEAD: {out}");
    assert!(
        !out.contains("solo_ejemplo"),
        "lo usado solo en el ejemplo vive: {out}"
    );
}

#[test]
fn init_workflow_run_declares_repo_file_as_root() {
    // T-RUST-19Y candado 3: un `run: uv run .github/flows/f.py` declara
    // `f.py` raíz con comentario de origen.
    let dir = fixture("workflow19y");
    write(&dir, "lib/nucleo.py", "def muerta():\n    return 1\n");
    write(&dir, ".github/flows/f.py", "def flujo():\n    return 5\n");
    write(
        &dir,
        ".github/workflows/ci.yml",
        "jobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - run: uv run .github/flows/f.py\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        line_starting(&text, "dirs = ").contains(".github/flows/f.py"),
        "el script de CI es raíz: {text}"
    );
    assert!(
        text.contains("runs in .github/workflows/ci.yml"),
        "con comentario de origen: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("muerta"), "lo sin uso sale DEAD: {out}");
    assert!(!out.contains("flujo"), "el script de CI vive: {out}");
}

#[test]
fn init_workflow_run_block_and_python_module_forms() {
    // T-RUST-19Y candado 3 (formas): bloque `run: |` con `&&`, `python -m`
    // y `bash x.sh` también declaran su archivo.
    let dir = fixture("workflowbloque19y");
    write(&dir, "jobs/__init__.py", "");
    write(&dir, "jobs/lanza.py", "def corre():\n    return 1\n");
    write(&dir, "herramientas/genera.sh", "#!/bin/bash\necho hola\n");
    write(&dir, "scripts/paso.py", "def paso():\n    return 1\n");
    write(
        &dir,
        ".github/workflows/ci.yml",
        "jobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - run: |\n          python -m jobs.lanza && bash herramientas/genera.sh\n      - run: python scripts/paso.py\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let dirs = line_starting(&text, "dirs = ");
    for f in ["jobs/lanza.py", "herramientas/genera.sh", "scripts/paso.py"] {
        assert!(dirs.contains(f), "el script {f} es raíz: {dirs}");
    }
}

#[test]
fn python_m_de_un_paquete_va_a_su_main() {
    // `python -m paquete` ejecuta `__main__.py`, no el `__init__.py` que
    // importa un `[project.scripts]` (#327).
    let dir = fixture("19em-python-m");
    write(&dir, "jobs/__init__.py", "");
    write(&dir, "jobs/__main__.py", "def corre():\n    return 1\n");
    write(
        &dir,
        ".github/workflows/ci.yml",
        "jobs:\n  t:\n    runs-on: ubuntu-latest\n    steps:\n      - run: python -m jobs\n",
    );
    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let dirs = line_starting(&text, "dirs = ");
    assert!(dirs.contains("jobs/__main__.py"), "{dirs}");
    assert!(!dirs.contains("jobs/__init__.py"), "{dirs}");
}

#[test]
fn init_script_without_workflow_nor_example_stays_dead() {
    // T-RUST-19Y candado 4: un script sin workflow ni ejemplo sigue DEAD.
    let dir = fixture("suelto19y");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"x\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "scripts/herramienta.py", "def suelta():\n    return 4\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        !text
            .lines()
            .any(|l| l.starts_with("dirs = ") && l.contains("herramienta.py")),
        "el script suelto no es raíz: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("suelta"), "el script suelto sigue DEAD: {out}");
}

#[test]
fn init_dead_library_function_stays_dead() {
    // T-RUST-19Y candado 5: una función muerta de la librería sigue DEAD
    // aunque el resto del proyecto tenga raíces reales.
    let dir = fixture("libmuerta19y");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"x\"\nversion = \"0.1.0\"\n\n[project.scripts]\nrun = \"c:main\"\n",
    );
    write(
        &dir,
        "c.py",
        "from lib.nucleo import usada\n\ndef main():\n    usada()\n",
    );
    write(
        &dir,
        "lib/nucleo.py",
        "def usada():\n    return 1\n\ndef muerta():\n    return 2\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("muerta"), "la función muerta sigue DEAD: {out}");
    assert!(!out.contains("usada"), "la usada desde la raíz vive: {out}");
    assert!(!out.contains("c.py:1:main"), "la raíz vive: {out}");
}

#[test]
fn next_app_router_at_repo_root_is_project_root() {
    // T-RUST-19AB candado 1: Next con `app/` en la raíz del repo. La raíz
    // del proyecto es la carpeta del `package.json` que declara `next`
    // (la raíz donde se corre), no `app/`; las convenciones van relativas
    // a esa raíz y ninguna sale DEAD.
    let dir = fixture("tsnextrootab");
    write(
        &dir,
        "package.json",
        "{\"name\": \"m\", \"dependencies\": {\"next\": \"15.0.0\"}}\n",
    );
    write(
        &dir,
        "app/(grupo)/x/page.tsx",
        "export default function Page() { return 1; }\n",
    );
    write(
        &dir,
        "app/api/y/route.ts",
        "export async function GET() { return Response.json({}); }\nexport async function POST() { return Response.json({}); }\n",
    );
    write(
        &dir,
        "app/layout.tsx",
        "export default function Layout({children}: any) { return children; }\n",
    );
    write(
        &dir,
        "app/loading.tsx",
        "export default function Loading() { return 1; }\n",
    );
    write(
        &dir,
        "app/not-found.tsx",
        "export default function NotFound() { return 1; }\n",
    );
    write(
        &dir,
        "middleware.ts",
        "import { NextResponse } from 'next/server';\nexport function middleware() { return NextResponse.next(); }\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("root = \".\""),
        "la raíz es la del package.json con next, no app/: {text}"
    );
    assert!(
        !text.contains("root = \"app\""),
        "app/ no es la raíz del proyecto: {text}"
    );
    let dirs = line_starting(&text, "dirs = ");
    assert!(dirs.contains("app/"), "dirs lleva el app router: {dirs}");
    assert!(
        !dirs.contains("\"/\""),
        "sin raíz que no casa con ningún archivo: {dirs}"
    );
    let prod = line_starting(&text, "product_dirs = ");
    assert!(
        prod.contains("app/"),
        "product lleva el app router: {prod}"
    );

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "init --json sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    assert_eq!(
        v.get("src_root").and_then(|s| s.as_str()),
        Some("."),
        "src_root es la raíz: {v:?}"
    );
    let conv: Vec<&str> = v
        .get("convention_roots")
        .and_then(|e| e.as_array())
        .map(|a| a.iter().map(|e| e.as_str().expect("rel")).collect())
        .unwrap_or_default();
    for f in ["app/(grupo)/x/page.tsx", "app/api/y/route.ts"] {
        assert!(conv.contains(&f), "{f} relativa a la raíz: {conv:?}");
    }

    // …y nada de la app sale DEAD: páginas, layouts, route handlers con
    // GET/POST y el middleware están bajo raíces.
    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    for f in [
        "page.tsx",
        "route.ts",
        "layout.tsx",
        "loading.tsx",
        "not-found.tsx",
        "middleware.ts",
    ] {
        assert!(!out.contains(f), "{f} vivo: {out}");
    }
}

#[test]
fn next_nested_package_is_project_root() {
    // T-RUST-19AB candado 2: monorepo sin agregación con el proyecto Next
    // en `apps/web/app`. La raíz del proyecto es `apps/web` (la carpeta
    // del `package.json` que declara `next`) y las convenciones van
    // relativas a ella.
    let dir = fixture("tsnextnestab");
    write(
        &dir,
        "apps/web/package.json",
        "{\"name\": \"web\", \"dependencies\": {\"next\": \"15.0.0\"}}\n",
    );
    write(
        &dir,
        "apps/web/app/page.tsx",
        "export default function Page() { return 1; }\n",
    );
    write(
        &dir,
        "apps/web/app/api/y/route.ts",
        "export async function GET() { return Response.json({}); }\n",
    );
    write(
        &dir,
        "apps/web/app/layout.tsx",
        "export default function Layout({children}: any) { return children; }\n",
    );
    write(
        &dir,
        "apps/web/middleware.ts",
        "import { NextResponse } from 'next/server';\nexport function middleware() { return NextResponse.next(); }\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("root = \"apps/web\""),
        "la raíz es el paquete con next: {text}"
    );
    let dirs = line_starting(&text, "dirs = ");
    assert!(dirs.contains("app/"), "dirs lleva el app router: {dirs}");
    assert!(
        !dirs.contains("apps/web"),
        "las raíces van relativas al proyecto: {dirs}"
    );
    let prod = line_starting(&text, "product_dirs = ");
    assert!(
        prod.contains("app/"),
        "product lleva el app router: {prod}"
    );

    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "init --json sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json de init");
    assert_eq!(
        v.get("src_root").and_then(|s| s.as_str()),
        Some("apps/web"),
        "src_root es el paquete: {v:?}"
    );
    let conv: Vec<&str> = v
        .get("convention_roots")
        .and_then(|e| e.as_array())
        .map(|a| a.iter().map(|e| e.as_str().expect("rel")).collect())
        .unwrap_or_default();
    for f in ["app/page.tsx", "app/api/y/route.ts", "app/layout.tsx"] {
        assert!(conv.contains(&f), "{f} relativa a la raíz: {conv:?}");
    }

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    for f in ["page.tsx", "route.ts", "layout.tsx", "middleware.ts"] {
        assert!(!out.contains(f), "{f} vivo: {out}");
    }
}

#[test]
fn python_lib_star_reexport_all_keeps_listed_class_alive() {
    // T-RUST-19AF candado 1: `from ._exc import *` en el `__init__.py`
    // público reexporta el `__all__` de `_exc`: la clase listada vive;
    // lo público no listado no lo trae la estrella y sigue DEAD.
    let dir = fixture("pylib19af");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "demo/__init__.py", "from ._exc import *\n");
    write(
        &dir,
        "demo/_exc.py",
        "class FallaCritica:\n    pass\n\nclass AyudaInterna:\n    pass\n\n__all__ = [\"FallaCritica\"]\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("demo/__init__.py:FallaCritica"),
        "la estrella con __all__ va a surfaces: {text}"
    );
    assert!(
        !text.contains("AyudaInterna"),
        "lo no listado no se declara: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(
        !out.contains("FallaCritica"),
        "la API reexportada vive: {out}"
    );
    assert!(
        out.contains("AyudaInterna"),
        "lo no listado sigue DEAD: {out}"
    );
}

#[test]
fn python_lib_star_reexport_sin_all_solo_publicos_viven() {
    // T-RUST-19AF candado 2: sin `__all__`, la estrella reexporta los
    // públicos sin `_` (viven); el nombre con `_` no se reexporta (DEAD).
    let dir = fixture("pylib19af2");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "demo/__init__.py", "from demo._otro import *\n");
    write(
        &dir,
        "demo/_otro.py",
        "class ServicioPublico:\n    pass\n\ndef _ayuda():\n    return 1\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("demo/__init__.py:ServicioPublico"),
        "el público sin __all__ va a surfaces: {text}"
    );
    assert!(!text.contains("_ayuda"), "el `_` no se declara: {text}");

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(
        !out.contains("ServicioPublico"),
        "el público reexportado vive: {out}"
    );
    assert!(out.contains("_ayuda"), "el `_` sigue DEAD: {out}");
}

#[test]
fn python_lib_star_doble_all_con_base_vive() {
    // M-710: init con 7 estrellas + `__all__` propio con el nombre; el citado
    // también declara `__all__` y define `class CloseError(NetworkError)`.
    // La semilla debe existir aunque el `__all__` propio ya cubra la
    // superficie; si no, CloseError sigue DEAD (devolución M-710).
    // Cubre además que el `__init__` plano (sin `src/`) es raíz 19O.
    let dir = fixture("pylib19af710");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    write(
        &dir,
        "demo/__init__.py",
        "from ._exceptions import *\nfrom ._a import *\nfrom ._b import *\nfrom ._c import *\nfrom ._d import *\nfrom ._e import *\nfrom ._f import *\n__all__ = [\"CloseError\"]\n",
    );
    write(
        &dir,
        "demo/_exceptions.py",
        "__all__ = [\"CloseError\"]\nclass NetworkError(Exception):\n    pass\nclass CloseError(NetworkError):\n    pass\n",
    );
    for m in ["a", "b", "c", "d", "e", "f"] {
        write(
            &dir,
            &format!("demo/_{m}.py"),
            &format!("__all__ = [\"Dummy{m}\"]\nclass Dummy{m}:\n    pass\n"),
        );
    }

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("demo/__init__.py:CloseError"),
        "superficie del doble __all__: {text}"
    );
    assert!(
        text.contains("demo/_exceptions.py:CloseError"),
        "semilla donde está definida: {text}"
    );
    assert!(
        line_starting(&text, "dirs = ").contains("demo/__init__.py"),
        "el init plano es raíz 19O: {text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(
        !out.contains("CloseError"),
        "CloseError vive con doble __all__ y base: {out}"
    );
}

#[test]
fn python_lib_star_multiples_estrellas_viven() {
    // M-710 candado 3: varias estrellas seguidas, cada una reexporta lo suyo;
    // la herencia en el mismo módulo no pierde el nombre.
    let dir = fixture("pylib19afmulti");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    write(
        &dir,
        "demo/__init__.py",
        "from ._a import *\nfrom ._b import *\n",
    );
    write(
        &dir,
        "demo/_a.py",
        "__all__ = [\"A\"]\nclass A:\n    pass\n",
    );
    write(
        &dir,
        "demo/_b.py",
        "__all__ = [\"B\"]\nclass Base:\n    pass\nclass B(Base):\n    pass\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    for (f, n) in [("demo/_a.py", "A"), ("demo/_b.py", "B")] {
        assert!(
            text.contains(&format!("demo/__init__.py:{n}")),
            "superficie {n}: {text}"
        );
        assert!(
            text.contains(&format!("{f}:{n}")),
            "semilla {n} en {f}: {text}"
        );
    }

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(!out.contains("class    A "), "A vive: {out}");
    assert!(!out.contains("class    B "), "B vive: {out}");
}

#[test]
fn init_go_mod_elige_go_e_informa_modulo() {
    // T-RUST-19AL candado (d): `--init` en un árbol con `go.mod` ⇒
    // `language = "go"` y la ruta del módulo.
    // REESCRITURA retorno h/i (M-758, 2026-12-15): la versión anterior
    // codificaba que el conteo manda («elige Go por tener más archivos»,
    // 2 .go contra 1 .ts). Ahora el manifiesto de la raíz manda: con
    // `go.mod` + `package.json` de herramientas y MÁS `.ts` que `.go`,
    // sigue eligiendo Go (candado i), e informa los dos lenguajes.
    let dir = fixture("go");
    write(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"devDependencies\": {\"typescript\": \"5.0.0\"}}\n",
    );
    write(&dir, "main.go", "package main\n\nfunc main() {}\n");
    write(&dir, "srv/srv.go", "package srv\n\nfunc Run() {}\n");
    write(&dir, "web/app.ts", "export const x = 1\n");
    write(&dir, "web/a.ts", "export const a = 1\n");
    write(&dir, "web/b.ts", "export const b = 1\n");

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(out.contains("go · 2 .go files"), "resumen go: {out}");
    assert!(out.contains("3 .ts/.tsx"), "informa el frontend: {out}");
    assert!(out.contains("module example.com/m"), "módulo: {out}");
    assert!(
        out.contains("web/: 3 .ts sin medir; corre --init dentro"),
        "el resumen nombra la carpeta sin medir: {out}"
    );
    let text = toml(&dir);
    assert!(text.contains("language = \"go\""), "language go:\n{text}");

    // --json inspecciona sin el guard de escritura.
    let (code, out, _err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "--init --json sale 0: {out}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json válido");
    assert_eq!(v["language"], "go", "json language");
    assert_eq!(v["n_go"], 2, "json n_go");
    assert_eq!(v["n_ts"], 3, "json n_ts");
    assert_eq!(v["go_module"], "example.com/m", "json go_module");
}

/// `n` Go files of `package pkg` in `dir`, which gets its own `go.mod`.
fn go_module(root: &std::path::Path, dir: &str, pkg: &str, n: usize) {
    write(root, &format!("{dir}/go.mod"), &format!("module example.com/{pkg}\n\ngo 1.23\n"));
    for i in 0..n {
        write(root, &format!("{dir}/f{i}.go"), &format!("package {pkg}\n\nfunc Do{i}() {{}}\n"));
    }
}

fn init_text(root: &std::path::Path) -> (String, String) {
    let (code, out, _err) = run(root, &["--init"]);
    assert_eq!(code, 0, "{out}");
    (toml(root), out)
}

/// Go modules in subfolders and no manifest at the root: Go when it
/// dominates, with the programs as roots and the module without `main` as API.
#[test]
fn init_nested_go_modules_choose_go() {
    let dir = fixture("go-nested");
    go_module(&dir, "engine", "engine", 4);
    go_module(&dir, "server", "main", 1);
    write(&dir, "server/main.go", "package main\n\nfunc main() {}\n");
    for name in ["a", "b", "c"] {
        write(&dir, &format!("app/{name}.ts"), "export const x = 1\n");
    }
    let (text, out) = init_text(&dir);
    assert!(text.contains("language = \"go\""), "{text}");
    assert!(text.contains("server/main.go"), "{text}");
    assert!(text.contains("go_packages = [\"engine\"]"), "{text}");
    // Three `.ts` in `app/` do not become the root: no Go would be measured.
    assert!(text.contains("root = \".\""), "{text}");
    assert!(out.contains("no go.mod at the root; Go modules in: engine/, server/."), "{out}");
    let (code, out, err) = run(&dir, &["--orient", "engine/f0.go#Do0"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("ALIVE_PRODUCT"), "{out}");
}

/// Go in tests, examples, tools or third-party copies does not decide.
#[test]
fn init_nested_go_outside_the_product_does_not_count() {
    for (i, sub) in ["testdata/m", "examples/go", "tools/gen", "vendor/example.org/a/b", "third_party/example.org/a/b", "vendored/b"].iter().enumerate() {
        let dir = fixture(&format!("go-nested-out{i}"));
        write(&dir, "tool.py", "def main():\n    pass\n\nif __name__ == \"__main__\":\n    main()\n");
        write(&dir, "lib.py", "def helper():\n    pass\n");
        go_module(&dir, sub, "m", 5);
        let (text, out) = init_text(&dir);
        assert!(!text.contains("language = \"go\""), "{sub}: {text}");
        assert!(text.contains("tool.py"), "{sub}: {text}");
        assert!(!out.contains("no go.mod"), "{sub}: {out}");
    }
}

/// A program outside every module is still a root; a loose package is not API.
#[test]
fn init_nested_go_keeps_a_program_outside_the_modules() {
    let dir = fixture("go-nested-loose");
    go_module(&dir, "lib", "lib", 3);
    write(&dir, "main.go", "package main\n\nfunc main() {}\n");
    write(&dir, "loose/p.go", "package loose\n\nfunc P() {}\n");
    let (text, _) = init_text(&dir);
    assert!(text.contains("dirs = [\"main.go\"]"), "{text}");
    assert!(text.contains("go_packages = [\"lib\"]"), "{text}");
}

/// Neither generated files nor tests decide.
#[test]
fn init_nested_go_generated_or_test_files_do_not_count() {
    let dir = fixture("go-nested-generated");
    write(&dir, "run.py", "def main():\n    pass\n\nif __name__ == \"__main__\":\n    main()\n");
    write(&dir, "lib.py", "def helper():\n    pass\n");
    go_module(&dir, "gen", "gen", 1);
    for i in 0..4 {
        write(&dir, &format!("gen/m{i}.pb.go"), "// Code generated by protoc-gen-go. DO NOT EDIT.\npackage gen\n");
        write(&dir, &format!("gen/f{i}_test.go"), "package gen\n");
    }
    let (text, _) = init_text(&dir);
    assert!(text.contains("run.py"), "{text}");
    assert!(!text.contains("language = \"go\""), "{text}");
}

/// What `--init` just wrote is not reported as stale by `--status`.
#[test]
fn a_fresh_nested_go_config_is_not_stale() {
    let dir = fixture("go-nested-fresh");
    go_module(&dir, "backend", "main", 5);
    write(&dir, "backend/main.go", "package main\n\nfunc main() {}\n");
    write(&dir, "job.py", "def main():\n    pass\n\nif __name__ == \"__main__\":\n    main()\n");
    let (text, _) = init_text(&dir);
    assert!(text.contains("language = \"go\""), "{text}");
    let (_, out, err) = run(&dir, &["--status"]);
    assert!(!format!("{out}{err}").contains("hoy se detectan"), "{out}{err}");
}

/// JavaScript counts as another language, and a root manifest keeps its own.
#[test]
fn init_nested_go_yields_to_javascript_and_to_a_root_manifest() {
    let dir = fixture("go-nested-js");
    go_module(&dir, "gen", "gen", 3);
    write(&dir, "web/one.ts", "export const x = 1\n");
    for i in 0..6 {
        write(&dir, &format!("web/f{i}.js"), "export const x = 1\n");
    }
    let (text, _) = init_text(&dir);
    assert!(text.contains("language = \"typescript\""), "{text}");

    let dir = fixture("go-nested-manifest");
    go_module(&dir, "gen", "gen", 3);
    write(&dir, "package.json", "{\"name\": \"x\"}\n");
    write(&dir, "index.ts", "export const x = 1\n");
    let (text, _) = init_text(&dir);
    assert!(text.contains("language = \"typescript\""), "{text}");
}

/// The stale-roots notice of a config that exists does not change language.
#[test]
fn nested_go_does_not_change_the_notice_of_an_existing_config() {
    let dir = fixture("go-nested-status");
    go_module(&dir, "server", "main", 5);
    write(&dir, "server/main.go", "package main\n\nfunc main() {}\n");
    write(&dir, "web/a.ts", "export const a = 1\n");
    write(
        &dir,
        "mcview.toml",
        "[project]\nroot = \".\"\nlanguage = \"typescript\"\n\n[roots]\ndirs = [\"web/a.ts\"]\n",
    );
    let (_, out, err) = run(&dir, &["--status"]);
    assert!(!format!("{out}{err}").contains("hoy se detectan"), "{out}{err}");
}

#[test]
fn init_go_main_y_cmd_son_producto_y_ejemplos_y_generados_no() {
    // T-ONB-01 punto 1: cada `package main` con `func main()` (cmd/
    // incluido) va a `dirs` y a `product_dirs` con su procedencia; el
    // de ejemplos sigue siendo ejemplo y el generado no se declara.
    let dir = fixture("go-bin-prod");
    write(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write(&dir, "main.go", "package main\n\nfunc main() {}\n");
    write(&dir, "cmd/tool/main.go", "package main\n\nfunc main() {}\n");
    write(&dir, "pkg/p.go", "package pkg\n\nfunc Run() {}\n");
    write(
        &dir,
        "examples/demo/main.go",
        "package main\n\nfunc main() {}\n",
    );
    write(
        &dir,
        "gen/gen.go",
        "// Code generated by x. DO NOT EDIT.\npackage main\n\nfunc main() {}\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        !out.contains("only test roots were found"),
        "con producto no hay aviso de solo tests: {out}"
    );
    let text = toml(&dir);
    let dirs = line_starting(&text, "dirs = ");
    for root in ["\"main.go\"", "\"cmd/tool/main.go\"", "\"examples/\""] {
        assert!(dirs.contains(root), "dirs debe contener {root}: {dirs}");
    }
    assert!(!dirs.contains("gen/gen.go"), "el generado no se declara: {dirs}");
    assert!(
        !dirs.contains("examples/demo/main.go"),
        "el ejemplo no va como archivo: {dirs}"
    );
    let prod = line_starting(&text, "product_dirs = ");
    for root in ["\"main.go\"", "\"cmd/tool/main.go\""] {
        assert!(prod.contains(root), "producto debe contener {root}: {prod}");
    }
    assert!(
        !prod.contains("examples/demo/main.go"),
        "el ejemplo no es producto: {prod}"
    );
    assert!(!prod.contains("gen/gen.go"), "el generado no es producto: {prod}");
    for line in ["#   main.go — package main with func main()"] {
        assert!(text.contains(line), "procedencia de {line}:\n{text}");
    }
    assert!(
        text.contains("#   cmd/tool/main.go — package main with func main()"),
        "procedencia cmd:\n{text}"
    );
}

#[test]
fn init_go_cabeceras_bloque_ignore_y_testdata_no_son_producto() {
    // T-ONB-01 retorno ronda 1: una licencia /* */ no esconde el
    // `package main`; un archivo tras `//go:build ignore` no se
    // compila y no es producto; `testdata/` tampoco, ni bin ni paquete.
    let dir = fixture("go-cabeceras");
    write(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write(
        &dir,
        "arranque.go",
        "/* Copyright de ejemplo.\n   Segunda línea de la licencia. */\npackage main\n\nfunc main() {}\n",
    );
    write(
        &dir,
        "taller.go",
        "//go:build ignore\n\npackage main\n\nfunc main() {}\n",
    );
    write(
        &dir,
        "datos/testdata/semilla.go",
        "package main\n\nfunc main() {}\n",
    );
    write(
        &dir,
        "paso/abandonado.go",
        "// +build ignore\n\npackage main\n\nfunc main() {}\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let prod = line_starting(&text, "product_dirs = ");
    assert!(prod.contains("\"arranque.go\""), "la licencia /* */ no esconde el bin: {prod}");
    assert!(!prod.contains("taller.go"), "el ignore no es producto: {prod}");
    assert!(!prod.contains("semilla.go"), "testdata no es producto: {prod}");
    assert!(!prod.contains("abandonado.go"), "el +build ignore no es producto: {prod}");

    // Sin ningún bin real, la biblioteca tampoco cuenta lo excluido.
    let dir = fixture("go-cabeceras-lib");
    write(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write(
        &dir,
        "visible.go",
        "/* Aviso legal. */\npackage visible\n\nfunc Vista() {}\n",
    );
    write(
        &dir,
        "extra/aviso.go",
        "/* Aviso legal.\n   Dos líneas. */\npackage aviso\n\nfunc Avisar() {}\n",
    );
    write(
        &dir,
        "semillas/testdata/lector.go",
        "package lector\n\nfunc Leer() {}\n",
    );
    write(
        &dir,
        "taller/fabrica.go",
        "//go:build ignore\n\npackage fabrica\n\nfunc Hacer() {}\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let paquetes = line_starting(&text, "go_packages = ");
    assert_eq!(paquetes, "go_packages = [\".\", \"extra\"]", "paquetes reales:\n{text}");
    assert!(!paquetes.contains("testdata"), "testdata fuera: {paquetes}");
    assert!(!paquetes.contains("taller"), "el ignore fuera: {paquetes}");
}

#[test]
fn init_go_biblioteca_sin_main_declara_go_packages_sin_internal() {
    // T-ONB-01 punto 4: sin ningún `main`, el módulo es una biblioteca y
    // sus paquetes (fuera de `internal/`) van a `[roots] go_packages`,
    // una carpeta por paquete y sin recursión extra.
    let dir = fixture("go-lib");
    write(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write(&dir, "lib.go", "package demo\n\nfunc Exterior() {}\n");
    write(
        &dir,
        "doc/doc.go",
        "package doc\n\ntype Lector struct{}\n\nfunc (l Lector) Leer() string { return \"\" }\n",
    );
    write(
        &dir,
        "pkg/sub/sub.go",
        "package sub\n\nfunc Profunda() {}\n",
    );
    write(
        &dir,
        "internal/priv/priv.go",
        "package priv\n\nfunc Secreta() string { return \"s\" }\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        !out.contains("only test roots were found"),
        "la biblioteca ya declara su producto: {out}"
    );
    let text = toml(&dir);
    let paquetes = line_starting(&text, "go_packages = ");
    assert_eq!(
        paquetes, "go_packages = [\".\", \"doc\", \"pkg/sub\"]",
        "una carpeta por paquete, ordenadas:\n{text}"
    );
    assert!(
        !paquetes.contains("internal"),
        "internal/ fuera de la API: {paquetes}"
    );
    assert!(
        text.contains("package doc (library:"),
        "procedencia del paquete:\n{text}"
    );
    assert!(
        !text.contains("NOTHING REAL WAS FOUND"),
        "hay raíces reales (los paquetes):\n{text}"
    );
}

#[test]
fn init_solo_tests_avisa_en_terminal_y_en_el_archivo() {
    // T-ONB-01 punto 5: hay raíces pero ninguna de producto; `--init`
    // avisa en la terminal y en el toml que el censo no servirá hasta
    // declarar por dónde arranca el proyecto.
    let dir = fixture("go-solo-tests");
    write(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write(
        &dir,
        "x_test.go",
        "package demo\n\nimport \"testing\"\n\nfunc TestX(t *testing.T) {}\n",
    );
    write(
        &dir,
        "y_test.go",
        "package demo\n\nimport \"testing\"\n\nfunc TestY(t *testing.T) {}\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        out.contains("only test roots were found"),
        "el aviso en la terminal: {out}"
    );
    let text = toml(&dir);
    assert!(
        text.contains("ONLY TEST ROOTS WERE FOUND"),
        "el aviso en el archivo:\n{text}"
    );
    assert!(
        text.contains("census will not serve until you declare"),
        "el porqué en el archivo:\n{text}"
    );
    let dirs = line_starting(&text, "dirs = ");
    assert!(dirs.contains("x_test.go"), "los tests sí son raíces: {dirs}");
    assert!(
        !text.contains("\nproduct_dirs = "),
        "ningún producto declarado:\n{text}"
    );
}

#[test]
fn init_cargo_manda_sobre_conteo_y_nombra_subcarpeta() {
    // T-RUST-19AL retorno candado (h, M-758): raíz con `Cargo.toml` y una
    // subcarpeta con más `.ts` que `.rs` ⇒ `language = "rust"` y el
    // resumen nombra la subcarpeta sin medirla.
    let dir = fixture("manifestomanda");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"solo\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "src/lib.rs", "pub fn f() {}\n");
    write(&dir, "src/extra.rs", "pub fn g() {}\n");
    for (i, name) in ["a", "b", "c", "d", "e"].iter().enumerate() {
        write(&dir, &format!("web/{name}.ts"), &format!("export const v{i} = 1\n"));
    }

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(out.contains("rust · 3 .rs"), "resumen rust: {out}");
    assert!(
        out.contains("web/: 5 .ts sin medir; corre --init dentro"),
        "el resumen nombra la subcarpeta: {out}"
    );
    let text = toml(&dir);
    assert!(
        text.contains("language = \"rust\""),
        "language rust:\n{text}"
    );
    let dirs = line_starting(&text, "dirs = ");
    assert!(dirs.contains("src/main.rs"), "dirs con el main: {dirs}");
}

// ==================== T-RUST-19AS: código vendorizado como externo ===
//
// Una carpeta `vendor/` (o `vendored/`, `third_party/`, `third-party/`)
// con señal de origen ajeno se declara en `external = [...]` (con el
// porqué comentado): se sigue leyendo para resolver llamadas, pero no da
// raíces ni hallazgos (DEAD_CANDIDATE, homónimos, copias entre tipos).
// Cada test falla en main por ASERCIÓN sobre el resultado (la clave
// `external` no existe ahí), nunca por excepción ni error de import.

/// Proyecto Rust con una biblioteca copiada bajo `vendor/` (con su propio
/// `Cargo.toml`) y usada como dependencia por ruta desde `app/`.
fn write_vendor_app(dir: &Path) {
    write(
        dir,
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"app\"]\n",
    );
    write(
        dir,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlibx = { path = \"../vendor/libx\" }\n",
    );
    write(
        dir,
        "app/src/main.rs",
        "fn main() {\n    let _ = libx::usada();\n    let _ = llamadora();\n}\n\nfn llamadora() -> i32 {\n    libx::usada() + 1\n}\n",
    );
    // Lo propio sin uso vive en OTRO archivo: la raíz cubre su propio
    // archivo y todo lo de `main.rs` está vivo por construcción.
    write(
        dir,
        "app/src/ayuda.rs",
        "pub fn resto() -> i32 {\n    3\n}\n",
    );
    write(
        dir,
        "vendor/libx/Cargo.toml",
        "[package]\nname = \"libx\"\nversion = \"0.1.0\"\n",
    );
    write(
        dir,
        "vendor/libx/src/lib.rs",
        "pub fn usada() -> i32 {\n    1\n}\n\npub fn huerfana() -> i32 {\n    2\n}\n",
    );
}

#[test]
fn vendor_con_manifiesto_es_external_y_no_da_raices() {
    let dir = fixture("vendor19as");
    write_vendor_app(&dir);

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    assert!(
        out.contains("external:"),
        "el resumen nombra lo externo: {out}"
    );
    assert!(
        out.contains("vendor/"),
        "el resumen dice qué carpeta: {out}"
    );
    assert!(
        out.contains("rust · 2 .rs"),
        "el conteo lleva solo lo propio: {out}"
    );
    let text = toml(&dir);
    assert!(
        text.parse::<toml::Table>().is_ok(),
        "el toml generado parsea"
    );
    assert!(
        text.contains("external = [\"vendor/\"]"),
        "external declarado:\n{text}"
    );
    assert!(
        text.contains("trae Cargo.toml en vendor/libx/"),
        "el porqué de cada entrada viaja comentado:\n{text}"
    );
    let dirs = line_starting(&text, "dirs = ");
    assert!(!dirs.contains("vendor"), "nada de vendor en raíces: {dirs}");
    assert!(
        dirs.contains("app/src/main.rs"),
        "la raíz propia sigue: {dirs}"
    );
    let prod = line_starting(&text, "product_dirs = ");
    assert!(
        !prod.contains("vendor"),
        "nada de vendor en producto: {prod}"
    );
}

#[test]
fn vendor_sin_uso_no_sale_en_dead_y_la_llamada_resuelve() {
    let dir = fixture("vendordead19as");
    write_vendor_app(&dir);

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(out.contains("resto"), "lo propio sin uso sale DEAD: {out}");
    assert!(
        !out.contains("huerfana"),
        "(a) lo externo sin uso no sale en DEAD: {out}"
    );
    assert!(
        !out.contains("usada"),
        "(b) la llamada al vendor resuelve igual que hoy: usada viva: {out}"
    );
    assert!(
        !out.contains("llamadora"),
        "(b) la función del proyecto que llama al vendor sigue viva: {out}"
    );
}

#[test]
fn src_vendor_sin_manifiesto_sigue_siendo_propio() {
    // Contrapeso (c): un módulo propio que se llama `vendor` sin ninguna
    // señal de origen ajeno sigue siendo código del proyecto.
    let dir = fixture("srcvendor19as");
    write(
        &dir,
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"app\"]\n",
    );
    write(
        &dir,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "app/src/main.rs", "fn main() {}\n");
    write(
        &dir,
        "app/src/vendor/mod.rs",
        "pub fn dentro() -> i32 {\n    1\n}\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        !text.contains("external = "),
        "sin señal no hay external:\n{text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(
        out.contains("dentro"),
        "(c) el módulo propio llamado vendor sigue muerto: {out}"
    );
}

#[test]
fn third_party_con_manifiesto_es_external() {
    let dir = fixture("tparty19as");
    write(&dir, "package.json", "{\"name\": \"x\"}\n");
    write(&dir, "src/a.ts", "export const a = 1;\n");
    write(
        &dir,
        "third_party/liby/package.json",
        "{\"name\": \"liby\"}\n",
    );
    write(
        &dir,
        "third_party/liby/index.ts",
        "export const y = 2;\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("external = [\"third_party/\"]"),
        "third_party declarado:\n{text}"
    );
    assert!(
        text.contains("trae package.json en third_party/liby/"),
        "el porqué de cada entrada viaja comentado:\n{text}"
    );
}

#[test]
fn homonima_entre_third_party_y_proyecto_no_forma_grupo() {
    // (d) Tres copias divergentes de `isRecord`: dos propias y una en
    // third_party/ (con package.json). En main el grupo trae las tres
    // variantes; con el filtro, la externa no entra: el grupo queda con
    // las dos propias. El grupo presente es el control positivo de que
    // el pipeline agrupa.
    let dir = fixture("homonima19as");
    write(
        &dir,
        "third_party/liby/package.json",
        "{\"name\": \"liby\"}\n",
    );
    write(
        &dir,
        "third_party/liby/helper.py",
        "def isRecord(x):\n    try:\n        return isinstance(x, dict)\n    except Exception:\n        return False\n",
    );
    write(
        &dir,
        "app/a.py",
        "def isRecord(x):\n    if x is None:\n        return False\n    return isinstance(x, dict)\n",
    );
    write(
        &dir,
        "app/b.py",
        "def isRecord(x):\n    return type(x) is dict\n",
    );
    // `external` a nivel top-level ANTES de [roots]: dentro de [roots]
    // TOML la leería como roots.external y el lector no la vería.
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"x\"\nroot = \".\"\n\nexternal = [\"third_party/\"]\n\n[roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n[modules]\n\"App\" = [\"app/\", \"third_party/\"]\n",
    );

    let (code, out, err) = run(&dir, &["--orient", "App", "--json"]);
    assert_eq!(code, 0, "orient sale 0: {out} {err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("stdout es JSON");
    let grupos = v
        .get("homonyms")
        .unwrap_or_else(|| panic!("orient --json trae homonyms, fue: {v}"));
    let g = grupos
        .as_array()
        .expect("homonyms es lista")
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("isRecord"))
        .unwrap_or_else(|| panic!("isRecord agrupa (control positivo), fue: {grupos}"));
    let variantes = g
        .get("variants")
        .and_then(|x| x.as_array())
        .map(Vec::len)
        .unwrap_or(0);
    let archivos: Vec<&str> = g
        .get("files")
        .and_then(|x| x.as_array())
        .map(|fs| {
            fs.iter()
                .filter_map(|f| f.as_str())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    assert_eq!(
        variantes, 2,
        "(d) la copia externa no forma grupo: solo las dos propias: {g}"
    );
    assert!(
        archivos.iter().all(|f| !f.contains("third_party")),
        "(d) ningún símbolo externo en el grupo: {archivos:?}"
    );
}

#[test]
fn borrar_external_a_mano_devuelve_el_codigo_a_propio() {
    let dir = fixture("borrarext19as");
    write_vendor_app(&dir);

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("external = [\"vendor/\"]"),
        "init declara external:\n{text}"
    );
    // (e) la entrada borrada a mano vuelve a contar como propia: se quita
    // la línea `external = ...` (los comentarios no mandan).
    let sin: Vec<&str> = text
        .lines()
        .filter(|l| !l.contains("external = ") && !l.starts_with("#   vendor/"))
        .collect();
    fs::write(dir.join("mcview.toml"), sin.join("\n")).unwrap();

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(
        out.contains("huerfana"),
        "(e) sin la entrada, lo externo vuelve a contar: {out}"
    );
}

#[test]
fn vendor_usado_por_ruta_es_external_sin_manifiesto() {
    // Sin `Cargo.toml` propio: solo el uso como dependencia por ruta lo
    // acredita como externo.
    let dir = fixture("vendorpath19as");
    write(
        &dir,
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"app\"]\n",
    );
    write(
        &dir,
        "app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlibx = { path = \"../vendor/libx\" }\n",
    );
    write(&dir, "app/src/main.rs", "fn main() {}\n");
    write(
        &dir,
        "vendor/libx/src/lib.rs",
        "pub fn ayuda() -> i32 {\n    1\n}\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("external = [\"vendor/\"]"),
        "el uso por ruta acredita:\n{text}"
    );
    assert!(
        text.contains("usado como dependencia por ruta en app/Cargo.toml"),
        "el porqué de cada entrada viaja comentado:\n{text}"
    );

    let (code, out, _err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out}");
    assert!(
        !out.contains("ayuda"),
        "lo externo por ruta no sale en DEAD: {out}"
    );
}

#[test]
fn vendor_con_modules_txt_es_external() {
    let dir = fixture("vendormod19as");
    write(&dir, "go.mod", "module ejemplo\n\ngo 1.21\n");
    write(&dir, "main.go", "package main\n\nfunc main() {}\n");
    write(&dir, "vendor/modules.txt", "# explicit\n");
    write(
        &dir,
        "vendor/libx/x.go",
        "package libx\n\nfunc Ayuda() int {\n    return 1\n}\n",
    );

    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert!(
        text.contains("external = [\"vendor/\"]"),
        "modules.txt acredita:\n{text}"
    );
    assert!(
        text.contains("trae modules.txt (vendored Go)"),
        "el porqué de cada entrada viaja comentado:\n{text}"
    );
}

#[test]
fn build_output_with_cachedir_tag_is_not_an_example_root() {
    // Issue #163: `cargo build` leaves `target/debug/examples`; the
    // detection must not depend on whether the tree was built.
    let dir = fixture("cachedir");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"solo\"\nversion = \"0.1.0\"\n",
    );
    write(&dir, "src/main.rs", "fn main() {}\n");
    write(&dir, "src/lib.rs", "pub fn f() {}\n");
    write(&dir, "examples/demo.rs", "fn main() {}\n");
    let (code, out, err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "{err}");
    let limpio: serde_json::Value = serde_json::from_str(&out).expect("json válido");

    write(
        &dir,
        "target/CACHEDIR.TAG",
        "Signature: 8a477f597d28d172789f06886806bc55\n",
    );
    write(&dir, "target/debug/examples/demo-1a2b.rs", "fn main() {}\n");
    let (code, out, err) = run(&dir, &["--init", "--json"]);
    assert_eq!(code, 0, "{err}");
    let compilado: serde_json::Value = serde_json::from_str(&out).expect("json válido");
    assert_eq!(
        compilado["example_dirs"],
        serde_json::json!(["examples"]),
        "la salida de build no es una raíz de ejemplos: {out}"
    );
    assert_eq!(limpio, compilado, "árbol limpio y compilado dan lo mismo");

    // Sin la marca, una carpeta `target/` es código propio y se recorre.
    let otro = fixture("target-propio");
    write(
        &otro,
        "Cargo.toml",
        "[package]\nname = \"solo\"\nversion = \"0.1.0\"\n",
    );
    write(&otro, "src/main.rs", "fn main() {}\n");
    write(&otro, "target/examples/demo.rs", "fn main() {}\n");
    let (code, out, err) = run(&otro, &["--init", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json válido");
    assert_eq!(v["example_dirs"], serde_json::json!(["target/examples"]), "{out}");
}

// ── AUD-12: un solo lector por manifiesto ─────────────────────────────────

/// `(raíz, porqué)` de `entrypoints` en `--init --json`.
fn entradas(dir: &Path) -> Vec<String> {
    json(dir, &["--init"])["entrypoints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e[0].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn project_scripts_de_la_raiz_vale_en_toda_forma_toml() {
    for (nombre, scripts) in [
        ("simples", "[project.scripts]\nz = 'mod.cli:main'\n"),
        ("tabla", "[project]\nscripts = { z = \"mod.cli:main\" }\n"),
        ("dobles", "[project.scripts]\nz = \"mod.cli:main\"\n"),
    ] {
        let dir = fixture(&format!("aud12-{nombre}"));
        write(&dir, "pyproject.toml", scripts);
        write(&dir, "mod/cli.py", "def main():\n    return 1\n");
        assert_eq!(entradas(&dir), ["mod/cli.py:main"], "{nombre}");
    }
}

#[test]
fn project_scripts_conserva_orden_extras_y_layout_src() {
    let dir = fixture("aud12-orden");
    write(
        &dir,
        "pyproject.toml",
        "[project.scripts]\nz = \"zeta:run\"\na = \"alfa:run [extra]\"\nm = \"demo.cli:main\"\n",
    );
    write(&dir, "zeta.py", "def run():\n    return 1\n");
    write(&dir, "alfa.py", "def run():\n    return 1\n");
    write(&dir, "src/demo/cli.py", "def main():\n    return 1\n");
    assert_eq!(
        entradas(&dir),
        ["zeta.py:run", "alfa.py", "src/demo/cli.py:main"],
        "orden del archivo, `[extra]` como archivo entero y módulo bajo src/"
    );
}

#[test]
fn project_scripts_a_un_paquete_va_a_su_init() {
    // T-RUST-19EM (#327): `demo = "demo:main"` con `main` en el
    // `__init__.py` del paquete informaba 0 puntos de entrada, con y sin
    // carpeta `src/`; ahora el paquete resuelve a su `__init__.py`.
    for (nombre, init, esperado) in [
        ("src", "src/demo/__init__.py", "src/demo/__init__.py:main"),
        ("plano", "demo/__init__.py", "demo/__init__.py:main"),
    ] {
        let dir = fixture(&format!("19em-pkg-{nombre}"));
        write(
            &dir,
            "pyproject.toml",
            "[project]\nname = \"x\"\nversion = \"0.1.0\"\n\n[project.scripts]\ndemo = \"demo:main\"\n",
        );
        write(&dir, init, "def main():\n    return 1\n");
        assert_eq!(entradas(&dir), [esperado], "{nombre}: el paquete es la entrada");
    }
    // Un script a un módulo del paquete (`demo.cli`) sigue igual: el
    // archivo exacto gana aunque el paquete tenga su `__init__.py`.
    let dir = fixture("19em-modcli");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"x\"\nversion = \"0.1.0\"\n\n[project.scripts]\ndemo = \"demo.cli:main\"\n",
    );
    write(&dir, "demo/__init__.py", "");
    write(&dir, "demo/cli.py", "def main():\n    return 1\n");
    assert_eq!(entradas(&dir), ["demo/cli.py:main"], "demo.cli sigue a cli.py");
    // Si el `__init__.py` solo reexporta (`from .cli import main`), no se
    // inventa la calificación `__init__.py:main`: entra el archivo entero,
    // como el `qualify_entrypoint` de siempre para lo no definido ahí.
    let dir = fixture("19em-reexporta");
    write(
        &dir,
        "pyproject.toml",
        "[project]\nname = \"x\"\nversion = \"0.1.0\"\n\n[project.scripts]\ndemo = \"demo:main\"\n",
    );
    write(&dir, "demo/__init__.py", "from .cli import main\n");
    write(&dir, "demo/cli.py", "def main():\n    return 1\n");
    assert_eq!(
        entradas(&dir),
        ["demo/__init__.py"],
        "reexporta sin definir: archivo entero, sin calificar"
    );
}

#[test]
fn package_json_de_la_raiz_se_lee_como_el_de_un_paquete() {
    let dir = fixture("aud12-pkg");
    let entrada = "\"main\": \"./lib/index.ts\", \"config\": {\"main\": \"lib/otro.ts\"}, \"bin\": \"./bin/cli\"";
    write(
        &dir,
        "package.json",
        &format!("{{\"name\": \"r\", \"workspaces\": [\"packages/*\"], {entrada}}}"),
    );
    write(&dir, "packages/p/package.json", &format!("{{\"name\": \"p\", {entrada}}}"));
    for base in ["", "packages/p/"] {
        write(&dir, &format!("{base}lib/index.ts"), "export function a() { return 1; }\n");
        write(&dir, &format!("{base}lib/otro.ts"), "export const b = 2;\n");
        write(&dir, &format!("{base}bin/cli"), "#!/usr/bin/env node\n");
    }
    assert_eq!(
        entradas(&dir),
        [
            "lib/index.ts",
            "bin/cli",
            "packages/p/lib/index.ts",
            "packages/p/bin/cli",
        ],
        "sin `./`, sin claves anidadas y con el bin sin extensión"
    );
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "{out} {err}");
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(!out.contains("lib/index.ts"), "la raíz declarada vive: {out}");
}

#[test]
fn external_se_escribe_relativo_a_root() {
    let dir = fixture("aud12-external");
    write(&dir, "pyproject.toml", "[project]\nname = \"demo\"\n");
    write(&dir, "src/demo/__init__.py", "");
    write(&dir, "src/demo/a.py", "x = 1\n");
    write(&dir, "src/demo/b.py", "y = 1\n");
    write(&dir, "src/demo/vendor/lib/pyproject.toml", "[project]\nname = \"lib\"\n");
    write(&dir, "src/demo/vendor/lib/l.py", "def ajena():\n    return 1\n");
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "{out} {err}");
    let text = toml(&dir);
    assert!(text.contains("root = \"src\""), "{text}");
    assert_eq!(line_starting(&text, "external = "), "external = [\"demo/vendor/\"]");
    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(!out.contains("ajena"), "lo externo no da hallazgos: {out}");
}

#[test]
fn json_informa_las_carpetas_de_convencion_que_el_toml_declara() {
    let dir = fixture("aud12-convencion");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"main\": \"index.ts\", \"dependencies\": {\"react-router\": \"7.0.0\"}}",
    );
    write(&dir, "index.ts", "export const a = 1;\n");
    write(&dir, "app/routes/home.tsx", "export default function H() { return null; }\n");
    let v = json(&dir, &["--init"]);
    assert_eq!(v["convention_dirs"][0][0], "app/routes/", "{v}");
    assert!(v.get("convention_roots").is_none(), "eso es de Next: {v}");
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(line_starting(&toml(&dir), "dirs = ").contains("\"app/routes/\""));
}

#[test]
fn init_go_carpetas_que_no_son_producto_ni_cambian_la_biblioteca() {
    // Un `main` auxiliar, de test o en carpeta que Go salta no vuelve
    // programa a la biblioteca, y esas carpetas tampoco son su API.
    let main = "package main\n\nfunc main() {}\n";
    let dir = fixture("go-carpetas-lib");
    write(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write(&dir, "m.go", "\u{feff}/*\nLicencia\n*/\npackage m\n\nfunc Api() {}\n");
    for rel in ["scripts/gen.go", "tools/x/main.go", "test/e/main.go", "_viejo/main.go"] {
        write(&dir, rel, main);
    }
    write(&dir, "_viejo/api/z.go", "package api\n\nfunc Z() {}\n");
    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    assert_eq!(line_starting(&text, "go_packages = "), "go_packages = [\".\"]", "{text}");
    assert!(!text.contains("\nproduct_dirs = "), "ningún main auxiliar es producto:\n{text}");

    // Bajo `cmd/`, un nombre auxiliar sí es un programa.
    let dir = fixture("go-carpetas-cmd");
    write(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write(&dir, "cmd/bench/main.go", &format!("/* c */ {main}"));
    // La alternativa a `ignore` sí se compila.
    write(&dir, "main.go", &format!("//go:build ignore || linux\n\n{main}"));
    let (code, out, _err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out}");
    let text = toml(&dir);
    let prod = line_starting(&text, "product_dirs = ");
    assert!(prod.contains("\"cmd/bench/main.go\"") && prod.contains("\"main.go\""), "{text}");
}

// ------------------------------------------------------------- T-RUST-19FD

/// El ejemplo del ticket, de punta a punta: `app/` tiene 3 de 4
/// archivos contables y `core/fx.py` afuera obliga a `root = "."`; la
/// nota dice los conteos y el ejemplo; después `--impact` lista los
/// tres de `app/` y nada de lo vivo sale DEAD por el cambio de
/// prefijo.
#[test]
fn init_con_codigo_fuera_de_app_no_estrecha_py_y_el_impacto_llega() {
    let dir = fixture("fuera-app-19fd");
    write(&dir, "pyproject.toml", "[project]\nname = \"why\"\n");
    write(&dir, "core/fx.py", "def tasa(x):\n    return x * 2\n");
    for n in ["a", "b", "c"] {
        write(
            &dir,
            &format!("app/{n}.py"),
            &format!(
                "from core.fx import tasa\n\n@register\ndef handler_{n}():\n    return tasa(1)\n"
            ),
        );
    }

    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let nota = "`app/` holds 3 of 4 source files; 1 would be left outside the root (e.g. `core/fx.py`), so the root stays `.`";
    assert!(out.contains(nota), "el resumen dice la nota: {out}");
    let text = toml(&dir);
    assert!(text.contains("root = \".\""), "con código afuera la raíz es `.`: {text}");
    assert!(!text.contains("root = \"app\""), "app/ no estrecha: {text}");
    assert!(text.contains(nota), "la nota va al toml: {text}");

    let (code, out, err) = run(&dir, &["--orient", "core/fx.py::tasa", "--impact"]);
    assert_eq!(code, 0, "impacto resuelve: {out} {err}");
    for n in ["a", "b", "c"] {
        assert!(out.contains(&format!("app/{n}.py")), "impacto lista app/{n}.py: {out}");
    }

    let (code, out, err) = run(&dir, &["--status", "DEAD_CANDIDATE"]);
    assert_eq!(code, 0, "status sale 0: {out} {err}");
    assert!(!out.contains("tasa"), "tasa vive con root `.`: {out}");
    for n in ["a", "b", "c"] {
        assert!(
            !out.contains(&format!("handler_{n}")),
            "handler_{n} vive con root `.`: {out}"
        );
    }
}

/// El mismo punto en TypeScript: `src/` con código contable en
/// `core/` no estrecha y la nota lo dice.
#[test]
fn init_con_codigo_fuera_de_src_no_estrecha_ts() {
    let dir = fixture("fuera-src-ts-19fd");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"exports\": {\".\": \"./src/index.ts\"}}",
    );
    write(
        &dir,
        "core/fx.ts",
        "export function tasa(x: number) { return x * 2; }\n",
    );
    for n in ["a", "b", "c"] {
        write(
            &dir,
            &format!("src/{n}.ts"),
            &format!(
                "import {{ tasa }} from \"../core/fx.js\";\nexport function handler_{n}() {{ return tasa(1); }}\n"
            ),
        );
    }
    write(&dir, "src/index.ts", "export { handler_a } from \"./a.js\";\n");

    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    assert!(
        out.contains("1 would be left outside the root (e.g. `core/fx.ts`)"),
        "la nota nombra el de afuera: {out}"
    );
    let text = toml(&dir);
    assert!(text.contains("root = \".\""), "con código afuera la raíz es `.`: {text}");
    assert!(!text.contains("root = \"src\""), "src/ no estrecha: {text}");
}

/// Rust y Go no cambian: sus archivos no pasaban por la regla de
/// `src/app/lib/source` y siguen con `root = "."` aunque haya un
/// `.rs` suelto fuera de `src/`.
#[test]
fn init_rust_y_go_no_estrechan_con_la_regla_nueva() {
    let dir = fixture("rs-raiz-19fd");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&dir, "src/lib.rs", "pub fn vive() {}\n");
    write(&dir, "src/main.rs", "fn main() { demo::vive(); }\n");
    write(&dir, "extra.rs", "pub fn suelta() {}\n");
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let text = toml(&dir);
    assert!(text.contains("root = \".\""), "rust sigue en `.`: {text}");
    assert!(!text.contains("would be left outside"), "sin nota de estrechamiento: {text}");

    let dir = fixture("go-raiz-19fd");
    write(&dir, "go.mod", "module example.com/m\n\ngo 1.23\n");
    write(&dir, "main.go", "package main\n\nfunc main() {}\n");
    write(&dir, "pkg/api.go", "package pkg\n\nfunc Api() {}\n");
    write(&dir, "pkg/otra.go", "package pkg\n\nfunc Otra() {}\n");
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let text = toml(&dir);
    assert!(text.contains("root = \".\""), "go sigue en `.`: {text}");
    assert!(!text.contains("would be left outside"), "sin nota de estrechamiento: {text}");
}

/// Trampa 1: un `src/` normal, con tests, ejemplos y scripts afuera,
/// sigue siendo la raíz: eso ya se trata aparte y no cuenta.
#[test]
fn init_src_normal_con_auxiliares_afuera_sigue_siendo_raiz() {
    let dir = fixture("src-normal-19fd");
    write(&dir, "pyproject.toml", "[project]\nname = \"x\"\n");
    for n in ["a", "b", "c"] {
        write(&dir, &format!("src/{n}.py"), "X = 1\n");
    }
    write(&dir, "tests/test_x.py", "def test_x():\n    pass\n");
    write(&dir, "examples/e.py", "print(1)\n");
    write(&dir, "scripts/tool.py", "print(2)\n");
    write(&dir, "docs/nota.md", "# nota\n");

    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let text = toml(&dir);
    assert!(text.contains("root = \"src\""), "src normal sigue raíz: {text}");
    assert!(!text.contains("would be left outside"), "sin nota de afuera: {text}");
}

/// Trampa 2a: la configuración suelta en la raíz (`setup.py`,
/// `conftest.py`, `next.config.ts`) no obliga a ampliar.
#[test]
fn init_config_suelta_en_la_raiz_no_obliga_a_ampliar() {
    let dir = fixture("cfg-raiz-py-19fd");
    write(&dir, "pyproject.toml", "[project]\nname = \"x\"\n");
    for n in ["a", "b", "c"] {
        write(&dir, &format!("src/{n}.py"), "X = 1\n");
    }
    write(&dir, "setup.py", "from setuptools import setup\nsetup()\n");
    write(&dir, "conftest.py", "def util():\n    return 1\n");
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let text = toml(&dir);
    assert!(text.contains("root = \"src\""), "setup/conftest no amplían: {text}");

    let dir = fixture("cfg-raiz-ts-19fd");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"exports\": {\".\": \"./src/index.ts\"}}",
    );
    for n in ["a", "b", "c"] {
        write(&dir, &format!("src/{n}.ts"), "export const x = 1;\n");
    }
    write(
        &dir,
        "next.config.ts",
        "export default { reactStrictMode: true };\n",
    );
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let text = toml(&dir);
    assert!(text.contains("root = \"src\""), "next.config no amplía: {text}");
}

/// Trampa 2b: un `main.py` suelto que importa de `app/` sí es código
/// y obliga a ampliar, con el ejemplo en la nota.
#[test]
fn init_main_suelto_que_importa_de_app_obliga_a_ampliar() {
    let dir = fixture("main-suelto-19fd");
    write(&dir, "pyproject.toml", "[project]\nname = \"x\"\n");
    for n in ["a", "b", "c"] {
        write(&dir, &format!("app/{n}.py"), "def corre():\n    return 1\n");
    }
    write(
        &dir,
        "main.py",
        "from app.a import corre\n\ndef main():\n    corre()\n",
    );

    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    assert!(
        out.contains("1 would be left outside the root (e.g. `main.py`)"),
        "la nota nombra main.py: {out}"
    );
    let text = toml(&dir);
    assert!(text.contains("root = \".\""), "main.py suelto amplía: {text}");
}

/// Trampa: lo generado tampoco cuenta —ni por ruta (`routeTree.gen.ts`)
/// ni por cabecera (`@generated`)— y el código externo con
/// manifiesto propio tampoco.
#[test]
fn init_generado_y_externo_afuera_no_obligan_a_ampliar() {
    let dir = fixture("gen-raiz-19fd");
    write(
        &dir,
        "package.json",
        "{\"name\": \"x\", \"exports\": {\".\": \"./src/index.ts\"}}",
    );
    for n in ["a", "b", "c"] {
        write(&dir, &format!("src/{n}.ts"), "export const x = 1;\n");
    }
    write(&dir, "routeTree.gen.ts", "export const gen = 1;\n");
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let text = toml(&dir);
    assert!(text.contains("root = \"src\""), "gen por ruta no amplía: {text}");

    let dir = fixture("ext-raiz-19fd");
    write(&dir, "pyproject.toml", "[project]\nname = \"x\"\n");
    for n in ["a", "b", "c"] {
        write(&dir, &format!("src/{n}.py"), "X = 1\n");
    }
    write(&dir, "vendor/lib/pyproject.toml", "[project]\nname = \"vend\"\n");
    write(&dir, "vendor/lib/mod.py", "Y = 2\n");
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "init sale 0: {out} {err}");
    let text = toml(&dir);
    assert!(text.contains("root = \"src\""), "externo vendorizado no amplía: {text}");
}
