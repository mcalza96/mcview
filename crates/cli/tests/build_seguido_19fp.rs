//! T-RUST-19FP: una carpeta `build`, `out` o `coverage` con al menos un
//! archivo fuente seguido por git no se poda, y dentro solo entra lo
//! seguido. Un test por punto y por trampa del ticket, uno por lenguaje
//! para el punto 1, y la lista exacta de `--impact` a través de
//! `src/build/x.ts`. Rutas siempre con `/` (Windows incluido).

mod common;
use common::*;

use serde_json::json;
use std::path::Path;

/// Toml mínimo del proyecto: raíz `.` y producto en `src/`.
fn toml19(language: &str, extra: &str) -> String {
    format!(
        "[project]\nname = \"fp19\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n{extra}"
    )
}

/// Carpeta fixture ya con `git init` hecho (nada seguido todavía).
fn repo19(tag: &str) -> Dir {
    let dir = fixture(tag);
    git_en(&dir.0, &["init", "-q", "."]);
    dir
}

fn orienta19(dir: &Path, target: &str) -> (i32, String, String) {
    run(dir, &["--orient", target, "--no-twins"])
}

#[test]
fn python_build_seguido_resuelve_19fp() {
    let dir = repo19("build-py-19fp");
    write(&dir.0, "mcview.toml", &toml19("python", ""));
    write(
        &dir.0,
        "src/build/modulo19fp.py",
        "def vivo19fp():\n    return 1\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    let (code, out, err) = orienta19(&dir.0, "src/build/modulo19fp.py::vivo19fp");
    assert_eq!(code, 0, "resuelve: {err}\n{out}");
    assert!(out.contains("vivo19fp"), "{out}");
}

#[test]
fn typescript_build_seguido_resuelve_19fp() {
    let dir = repo19("build-ts-19fp");
    write(&dir.0, "mcview.toml", &toml19("typescript", ""));
    write(
        &dir.0,
        "src/build/modulo19fp.ts",
        "export function vivo19fp(n: number) { return n + 1; }\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    let (code, out, err) = orienta19(&dir.0, "src/build/modulo19fp.ts::vivo19fp");
    assert_eq!(code, 0, "resuelve: {err}\n{out}");
    assert!(out.contains("vivo19fp"), "{out}");
}

#[test]
fn go_build_seguido_resuelve_19fp() {
    let dir = repo19("build-go-19fp");
    write(&dir.0, "mcview.toml", &toml19("go", ""));
    write(
        &dir.0,
        "src/build/modulo19fp.go",
        "package build\n\nfunc Vivo19fp() int { return 1 }\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    let (code, out, err) = orienta19(&dir.0, "src/build/modulo19fp.go::Vivo19fp");
    assert_eq!(code, 0, "resuelve: {err}\n{out}");
    assert!(out.contains("Vivo19fp"), "{out}");
}

#[test]
fn rust_build_seguido_resuelve_19fp() {
    let dir = repo19("build-rs-19fp");
    write(&dir.0, "mcview.toml", &toml19("rust", ""));
    write(
        &dir.0,
        "src/build/modulo19fp.rs",
        "pub fn vivo19fp() -> i32 { 1 }\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    let (code, out, err) = orienta19(&dir.0, "src/build/modulo19fp.rs::vivo19fp");
    assert_eq!(code, 0, "resuelve: {err}\n{out}");
    assert!(out.contains("vivo19fp"), "{out}");
}

#[test]
fn out_y_coverage_seguidos_resuelven_19fp() {
    let dir = repo19("build-out-coverage-19fp");
    write(&dir.0, "mcview.toml", &toml19("python", ""));
    write(&dir.0, "src/out/uno19fp.py", "def uno19fp():\n    return 1\n");
    write(
        &dir.0,
        "a/b/coverage/dos19fp.py",
        "def dos19fp():\n    return 2\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    let (code, out, err) = orienta19(&dir.0, "src/out/uno19fp.py::uno19fp");
    assert_eq!(code, 0, "`out` seguida resuelve: {err}\n{out}");
    let (code, out, err) = orienta19(&dir.0, "a/b/coverage/dos19fp.py::dos19fp");
    assert_eq!(code, 0, "`coverage` seguida a cualquier profundidad: {err}\n{out}");
}

#[test]
fn dentro_de_build_solo_entra_lo_seguido_19fp() {
    let dir = repo19("build-solo-seguidos-19fp");
    write(&dir.0, "mcview.toml", &toml19("python", ""));
    write(
        &dir.0,
        "src/build/a19fp.py",
        "def vivo19fp():\n    return 1\n",
    );
    write(
        &dir.0,
        "src/build/gen19fp.py",
        "def gen19fp():\n    return 2\n",
    );
    git_en(&dir.0, &["add", "mcview.toml", "src/build/a19fp.py"]);
    let (code, out, err) = orienta19(&dir.0, "src/build/a19fp.py::vivo19fp");
    assert_eq!(code, 0, "lo seguido entra: {err}\n{out}");
    let (code, _out, err) = orienta19(&dir.0, "src/build/gen19fp.py::gen19fp");
    assert_eq!(code, 2, "lo no seguido no entra: {err}");
    assert!(
        err.contains("excluded by the ignore rules (`build`)"),
        "lo no seguido dice por qué quedó fuera: {err}"
    );
}

#[test]
fn sin_git_build_sigue_podada_19fp() {
    let dir = fixture("build-sin-git-19fp");
    write(&dir.0, "mcview.toml", &toml19("python", ""));
    write(
        &dir.0,
        "src/build/a19fp.py",
        "def vivo19fp():\n    return 1\n",
    );
    let (code, _out, err) = orienta19(&dir.0, "src/build/a19fp.py::vivo19fp");
    assert_eq!(code, 2, "sin git, como antes: {err}");
    assert!(
        err.contains("excluded by the ignore rules (`build`)"),
        "sin git se explica como antes: {err}"
    );
}

#[test]
fn git_roto_build_sigue_podada_19fp() {
    let dir = fixture("build-git-roto-19fp");
    write(&dir.0, "mcview.toml", &toml19("python", ""));
    write(
        &dir.0,
        "src/build/a19fp.py",
        "def vivo19fp():\n    return 1\n",
    );
    write(&dir.0, ".git", "gitdir: no-existe-19fp\n");
    let (code, _out, err) = orienta19(&dir.0, "src/build/a19fp.py::vivo19fp");
    assert_eq!(code, 2, "si git falla, como antes: {err}");
}

#[test]
fn dist_seguida_sigue_podada_19fp() {
    let dir = repo19("build-dist-19fp");
    write(&dir.0, "mcview.toml", &toml19("python", ""));
    write(
        &dir.0,
        "src/dist/a19fp.py",
        "def vivo19fp():\n    return 1\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    let (code, _out, err) = orienta19(&dir.0, "src/dist/a19fp.py::vivo19fp");
    assert_eq!(code, 2, "`dist` no cambia aunque esté en git: {err}");
    assert!(
        err.contains("excluded by the ignore rules (`dist`)"),
        "corta por `dist`: {err}"
    );
}

#[test]
fn declarada_en_toml_poda_aunque_este_seguida_19fp() {
    let dir = repo19("build-declarada-19fp");
    write(
        &dir.0,
        "mcview.toml",
        &toml19("python", "\n[exclude]\ndirs = [\"build/\"]\n"),
    );
    write(
        &dir.0,
        "src/build/a19fp.py",
        "def vivo19fp():\n    return 1\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    let (code, _out, err) = orienta19(&dir.0, "src/build/a19fp.py::vivo19fp");
    assert_eq!(code, 2, "lo declarado en el toml poda siempre: {err}");
    assert!(
        err.contains("excluded by the ignore rules"),
        "dice que está excluido: {err}"
    );
}

#[test]
fn cache_cambia_cuando_build_pasa_a_seguida_y_vuelve_19fp() {
    let dir = repo19("build-cache-19fp");
    write(&dir.0, "mcview.toml", &toml19("python", ""));
    write(
        &dir.0,
        "src/build/a19fp.py",
        "def vivo19fp():\n    return 1\n",
    );
    // Primera corrida sin seguir: siembra la caché en disco.
    let (code, _out, _err) = orienta19(&dir.0, "src/build/a19fp.py::vivo19fp");
    assert_eq!(code, 2, "antes de seguir no resuelve");
    git_en(&dir.0, &["add", "src/build/a19fp.py"]);
    let (code, out, err) = orienta19(&dir.0, "src/build/a19fp.py::vivo19fp");
    assert_eq!(code, 0, "al pasar a seguida la caché no sirve la vieja: {err}\n{out}");
    git_en(&dir.0, &["rm", "-q", "--cached", "src/build/a19fp.py"]);
    let (code, _out, _err) = orienta19(&dir.0, "src/build/a19fp.py::vivo19fp");
    assert_eq!(code, 2, "al dejar de estar seguida vuelve a podar");
}

#[test]
fn orient_no_dice_ignorado_si_git_lo_sigue_19fp() {
    let dir = repo19("build-orient-19fp");
    write(&dir.0, "mcview.toml", &toml19("python", ""));
    write(
        &dir.0,
        "src/build/a19fp.py",
        "def vivo19fp():\n    return 1\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    let (code, _out, err) = orienta19(&dir.0, "src/build/a19fp.py::no_existe19fp");
    assert_eq!(code, 2, "el símbolo no existe: {err}");
    assert!(
        !err.contains("excluded by the ignore rules"),
        "ya no dice que está ignorado: {err}"
    );
}

#[test]
fn repo_anidado_dentro_de_build_sigue_fuera_19fp() {
    let dir = repo19("build-anidado-19fp");
    write(&dir.0, "mcview.toml", &toml19("python", ""));
    write(
        &dir.0,
        "src/build/a19fp.py",
        "def vivo19fp():\n    return 1\n",
    );
    write(
        &dir.0,
        "src/build/interno/b19fp.py",
        "def interna19fp():\n    return 2\n",
    );
    git_en(&dir.0.join("src/build/interno"), &["init", "-q", "."]);
    git_en(&dir.0.join("src/build/interno"), &["add", "-A"]);
    git_en(
        &dir.0.join("src/build/interno"),
        &["commit", "-q", "-m", "interno19fp"],
    );
    git_en(&dir.0, &["add", "-A"]);
    let (code, out, err) = orienta19(&dir.0, "src/build/a19fp.py::vivo19fp");
    assert_eq!(code, 0, "la carpeta rescatada sí entra: {err}\n{out}");
    let (code, _out, err) = orienta19(&dir.0, "src/build/interno/b19fp.py::interna19fp");
    assert_ne!(code, 0, "el repo anidado sigue fuera (is_git_tree): {err}");
}

#[test]
fn diff_no_agrega_la_carpeta_build_entera_19fp() {
    let dir = repo19("build-diff-19fp");
    write(&dir.0, "mcview.toml", &toml19("typescript", ""));
    write(
        &dir.0,
        "src/build/x19fp.ts",
        "export function base19fp(n: number) { return n + 1; }\n",
    );
    write(
        &dir.0,
        "src/main19fp.ts",
        "import { base19fp } from \"./build/x19fp\";\n\
         export function cima19fp(n: number) { return base19fp(n); }\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    git_en(&dir.0, &["commit", "-q", "-m", "base19fp"]);
    // Solo cambia el cuerpo: la base y el árbol actual ven la misma
    // carpeta seguida, así que nada salta como agregado o quitado.
    write(
        &dir.0,
        "src/build/x19fp.ts",
        "export function base19fp(n: number) { return n + 2; }\n",
    );
    let v = json(&dir.0, &["--diff", "HEAD"]);
    assert_eq!(v["net_total"], 0, "sin símbolos nuevos ni idos: {v}");
    assert_eq!(
        v["huerfanos_nuevos"],
        json!([]),
        "ningún huérfano nuevo por la carpeta: {v}"
    );
}

#[test]
fn reach_ve_menciones_en_build_seguida_y_no_en_lo_no_seguido_19fp() {
    let dir = repo19("build-reach-19fp");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"fp19\"\nroot = \".\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [seams]\nexports_tool = [\"mcp.tool\"]\n",
    );
    write(
        &dir.0,
        "app/ops19fp.py",
        "@mcp.tool(name=\"herramienta19fp\")\ndef correr19fp():\n    return 1\n",
    );
    // `otro19fp.py` seguido rescata `app/build`; el literal vive solo
    // en un archivo todavía no seguido.
    write(&dir.0, "app/build/otro19fp.py", "OTRO19FP = 1\n");
    write(
        &dir.0,
        "app/build/gen19fp.py",
        "NOMBRES19FP = [\"herramienta19fp\"]\n",
    );
    git_en(&dir.0, &["add", "mcview.toml", "app/ops19fp.py", "app/build/otro19fp.py"]);
    let estado = |d: &Path| -> String {
        let v = json(d, &["--reach"]);
        v.as_array()
            .expect("lista de reach")
            .iter()
            .find(|r| r["literal"] == "herramienta19fp")
            .expect("fila de la herramienta")
            ["status"]
            .as_str()
            .expect("status")
            .to_owned()
    };
    assert_eq!(estado(&dir.0), "ORPHAN", "lo no seguido no nombra");
    git_en(&dir.0, &["add", "app/build/gen19fp.py"]);
    assert_eq!(estado(&dir.0), "REACHABLE", "al seguirlo, sí nombra");
}

#[test]
fn init_cuenta_build_seguida_y_no_lo_no_seguido_19fp() {
    let dir = repo19("build-init-19fp");
    write(
        &dir.0,
        "Cargo.toml",
        "[package]\nname = \"fp19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&dir.0, "src/lib.rs", "pub fn libre19fp() {}\n");
    write(&dir.0, "src/build/main.rs", "fn main() {}\n");
    write(&dir.0, "src/build/gen19fp.rs", "pub fn gen19fp() {}\n");
    let n_rs = |d: &Path| -> u64 {
        let (code, out, err) = run(d, &["--init", "--json"]);
        assert_eq!(code, 0, "--init --json: {err}\n{out}");
        let v: serde_json::Value = serde_json::from_str(&out).expect("json");
        v["n_rs"].as_u64().expect("n_rs")
    };
    assert_eq!(n_rs(&dir.0), 1, "sin nada seguido, `build` no cuenta");
    git_en(&dir.0, &["add", "src/build/main.rs"]);
    assert_eq!(n_rs(&dir.0), 2, "seguido el main, cuenta; el generado no");
    git_en(&dir.0, &["add", "src/build/gen19fp.rs"]);
    assert_eq!(n_rs(&dir.0), 3, "al seguir el otro, cuentan los dos");
}

#[test]
fn exists_encuentra_la_forma_en_build_seguida_19fp() {
    let dir = repo19("build-exists-19fp");
    write(
        &dir.0,
        "Cargo.toml",
        "[package]\nname = \"fx19fp\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    // Como en `exists_19cj`: `--init` declara la config y el crate
    // publica el módulo; la diferencia es que el archivo vive en
    // `src/build/`, seguido por git.
    write(&dir.0, "src/lib.rs", "pub mod build;\n");
    let original = "pub fn total19fp(items: &[u32]) -> u32 {\n    let mut sum = 0;\n    for item in items {\n        if *item > 10 {\n            sum += *item * 2;\n        } else {\n            sum += *item;\n        }\n    }\n    let extra = sum / 3;\n    sum + extra\n}\n";
    write(&dir.0, "src/build/sumas19fp.rs", original);
    write(&dir.0, "src/build/mod.rs", "pub mod sumas19fp;\n");
    let st = std::process::Command::new(bin())
        .arg("--init")
        .current_dir(&dir.0)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("--init runs");
    assert!(st.success(), "--init");
    git_en(&dir.0, &["add", "-A"]);
    git_en(&dir.0, &["commit", "-q", "-m", "base19fp"]);
    // La candidata vive fuera de `build` y no está seguida: el índice
    // de `--exists` solo la encuentra si la carpeta rescatada entró.
    write(
        &dir.0,
        "src/nuevo19fp.rs",
        &original.replace("total19fp", "otra19fp"),
    );
    let (code, out, err) = run(&dir.0, &["--exists", "src/nuevo19fp.rs", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(&out).expect("json");
    assert!(
        v["by_shape"]
            .as_array()
            .expect("by_shape")
            .iter()
            .any(|s| s["already_in"].as_str().is_some_and(|f| f.starts_with("src/build/sumas19fp.rs"))),
        "la forma de la carpeta seguida está en el índice: {v}"
    );
}

#[test]
fn impacto_exacto_a_traves_de_src_build_19fp() {
    let dir = repo19("build-impacto-19fp");
    write(&dir.0, "mcview.toml", &toml19("typescript", ""));
    write(
        &dir.0,
        "src/build/objetivo19fp.ts",
        "export function blanco19fp(n: number) { return n + 1; }\n",
    );
    write(
        &dir.0,
        "src/build/x.ts",
        "import { blanco19fp } from \"./objetivo19fp\";\n\
         export function medio19fp(n: number) { return blanco19fp(n); }\n",
    );
    write(
        &dir.0,
        "src/main19fp.ts",
        "import { medio19fp } from \"./build/x\";\n\
         export function cima19fp(n: number) { return medio19fp(n); }\n",
    );
    git_en(&dir.0, &["add", "-A"]);
    let v = json(
        &dir.0,
        &["--orient", "src/build/objetivo19fp.ts::blanco19fp", "--impact"],
    );
    let imp = &v["impact"][0];
    assert_eq!(
        imp["product_files"],
        json!(["src/build/x.ts", "src/main19fp.ts"]),
        "lista exacta a través de src/build/x.ts: {v}"
    );
    assert_eq!(imp["other_total"], 0, "{imp}");
}
