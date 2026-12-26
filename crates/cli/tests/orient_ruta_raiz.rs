//! T-ONB-04: `--orient` y compañía aceptan la ruta desde la raíz del
//! repo. Con `root = "src"` el índice guarda `paquete/modulo.py` y la
//! ruta que uno copia del editor (`src/paquete/modulo.py`) debe resolver
//! también — relativa a la raíz del proyecto, a la carpeta actual o
//! absoluta, con `::símbolo` y `:línea` — sin cambiar ninguna lectura
//! que ya resolvía, y sin resolver archivos fuera de `root`.

mod common;
use common::*;
use std::path::Path;

fn proyecto_onb04(dir: &Path) {
    write(
        dir,
        "mcview.toml",
        "[project]\nname = \"onb04\"\nroot = \"src\"\n\n\
         [roots]\ndirs = [\"paquete/\"]\nproduct_dirs = [\"paquete/\"]\n\n\
         [modules]\n\"Paquete\" = [\"paquete/\"]\n",
    );
    write(
        dir,
        "src/paquete/modulo.py",
        "def funcion_alpha():\n    return 1\n\ndef funcion_beta():\n    return funcion_alpha()\n",
    );
    write(
        dir,
        "src/paquete/otro.py",
        "def funcion_gamma():\n    return funcion_beta()\n",
    );
    // Mismo sufijo que el archivo indexado, pero FUERA de `root`:
    // existe en disco y aun así no debe resolver.
    write(dir, "paquete/modulo.py", "def funcion_fuera():\n    return 0\n");
    write(dir, "fuera.py", "def funcion_fuera():\n    return 0\n");
}

#[test]
fn ruta_desde_la_raiz_resuelve_en_orient_sequence_duplicates_y_mcp() {
    let dir = fixture("ruta-raiz");
    proyecto_onb04(&dir.0);

    let (code, out, err) = run(&dir.0, &["--orient", "src/paquete/modulo.py", "--no-twins"]);
    assert_eq!(code, 0, "la ruta de repo resuelve: {out} {err}");
    assert!(
        out.contains("ORIENTATION — paquete/modulo.py"),
        "el brief es el del índice: {out}"
    );

    let (code, out, err) = run(
        &dir.0,
        &["--orient", "src/paquete/modulo.py::funcion_alpha", "--no-twins"],
    );
    assert_eq!(code, 0, "::símbolo con ruta de repo: {out} {err}");
    assert!(
        out.contains("paquete/modulo.py::funcion_alpha"),
        "elige la definición: {out}"
    );

    let (code, out, err) = run(
        &dir.0,
        &["--orient", "src/paquete/modulo.py:1", "--no-twins"],
    );
    assert_eq!(code, 0, ":línea con ruta de repo: {out} {err}");
    assert!(out.contains("paquete/modulo.py:1"), "elige por línea: {out}");

    let (code, out, err) = run(
        &dir.0,
        &["--sequence", "src/paquete/modulo.py::funcion_alpha"],
    );
    assert_eq!(code, 0, "--sequence hereda el resolutor: {out} {err}");
    assert!(
        out.contains("starts at paquete/modulo.py:1"),
        "la secuencia parte del símbolo: {out}"
    );

    let (code, out, err) = run(&dir.0, &["--duplicates", "src/paquete/modulo.py"]);
    assert_eq!(code, 0, "--duplicates hereda el resolutor: {out} {err}");
    assert!(
        out.contains("(target: src/paquete/modulo.py)"),
        "recorta por el archivo traducido: {out}"
    );

    let v = mcp(
        &dir.0,
        "mcview_orient",
        serde_json::json!({"target": "src/paquete/modulo.py"}),
    );
    assert_eq!(v["target"], "paquete/modulo.py", "mcview_orient: {v}");
    assert_eq!(v["files"], serde_json::json!(["paquete/modulo.py"]), "{v}");
}

#[test]
fn ejecutar_desde_una_subcarpeta_resuelve_relativo_al_cwd_y_a_la_raiz() {
    let dir = fixture("ruta-subcarpeta");
    proyecto_onb04(&dir.0);
    let sub = dir.0.join("src/paquete");

    for target in ["modulo.py", "../paquete/modulo.py", "src/paquete/modulo.py"] {
        let (code, out, err) = run(&sub, &["--orient", target, "--no-twins"]);
        assert_eq!(code, 0, "{target} desde la subcarpeta: {out} {err}");
        assert!(
            out.contains("ORIENTATION — paquete/modulo.py"),
            "{target}: {out}"
        );
    }
}

#[test]
fn ruta_absoluta_bajo_root_resuelve_y_fuera_de_root_no() {
    let dir = fixture("ruta-absoluta");
    proyecto_onb04(&dir.0);

    let adentro = dir.0.join("src/paquete/modulo.py");
    let adentro = adentro.to_string_lossy().into_owned();
    let (code, out, err) = run(&dir.0, &["--orient", &adentro, "--no-twins"]);
    assert_eq!(code, 0, "absoluta bajo root: {out} {err}");
    assert!(out.contains("ORIENTATION — paquete/modulo.py"), "{out}");

    let afuera = dir.0.join("paquete/modulo.py");
    let afuera = afuera.to_string_lossy().into_owned();
    let (code, _out, err) = run(&dir.0, &["--orient", &afuera, "--no-twins"]);
    assert_eq!(code, 2, "absoluta fuera de root no resuelve: {err}");
    assert!(
        err.contains(&format!("did not resolve: {afuera}")),
        "nombra el target tal cual: {err}"
    );

    let (code, _out, err) = run(&dir.0, &["--orient", "fuera.py", "--no-twins"]);
    assert_eq!(code, 2, "existente fuera de root sigue sin resolver: {err}");
}

#[test]
fn separador_invertido_en_la_ruta_tambien_resuelve() {
    let dir = fixture("ruta-backslash");
    proyecto_onb04(&dir.0);
    let target = "src/paquete/modulo.py".replace('/', "\\");
    let (code, out, err) = run(&dir.0, &["--orient", &target, "--no-twins"]);
    assert_eq!(code, 0, "separador \\: {out} {err}");
    assert!(out.contains("ORIENTATION — paquete/modulo.py"), "{out}");
}

#[test]
fn la_lectura_actual_gana_sobre_la_traduccion() {
    let dir = fixture("ruta-actual-gana");
    proyecto_onb04(&dir.0);

    // `paquete/modulo.py` ya resuelve como ruta del índice; la copia que
    // vive fuera de `root` en el disco no debe secuestrar la lectura.
    let (code, out, err) = run(&dir.0, &["--orient", "paquete/modulo.py", "--no-twins"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("funcion_alpha"), "es el archivo del índice: {out}");
    assert!(!out.contains("funcion_fuera"), "no la copia de fuera: {out}");

    let (code, out, err) = run(&dir.0, &["--orient", "funcion_alpha", "--no-twins"]);
    assert_eq!(code, 0, "el símbolo por nombre sigue igual: {out} {err}");
    assert!(out.contains("funcion_alpha"), "{out}");
}

#[test]
fn al_no_resolver_la_primera_linea_queda_y_se_sugiere_el_nombre_parecido() {
    let dir = fixture("ruta-sugerencia");
    proyecto_onb04(&dir.0);

    let (code, _out, err) = run(&dir.0, &["--orient", "funcion_alfa", "--no-twins"]);
    assert_eq!(code, 2, "sin resolver sale 2: {err}");
    let primera = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    assert_eq!(
        primera.trim(),
        "did not resolve: funcion_alfa",
        "la primera línea no cambia: {err}"
    );
    assert!(err.contains("did you mean:"), "agrega parecidos: {err}");
    assert!(err.contains("funcion_alpha"), "el parecido correcto: {err}");
    let linea = err
        .lines()
        .find(|l| l.contains("did you mean:"))
        .unwrap_or("");
    let nombres = linea.split(':').nth(1).unwrap_or("");
    assert!(
        nombres.split(',').filter(|n| !n.trim().is_empty()).count() <= 3,
        "hasta tres: {err}"
    );

    // La forma JSON no cambia: mismas claves, la sugerencia va en el texto.
    let v = json(&dir.0, &["--orient", "funcion_alfa", "--no-twins"]);
    let mut claves: Vec<&String> = v.as_object().unwrap().keys().collect();
    claves.sort();
    assert_eq!(
        claves,
        ["coincidencias", "error", "modules"],
        "claves intactas: {v}"
    );
    let error = v["error"].as_str().unwrap();
    assert!(
        error.starts_with("did not resolve: funcion_alfa\n"),
        "primera línea intacta en JSON: {error:?}"
    );
    assert!(error.contains("funcion_alpha"), "{error:?}");
}

/// Proyecto mínimo de un lenguaje con `root` estrechada y un archivo
/// que existe fuera de ella (T-RUST-19FD): el error lo explica.
/// `files` son `(rel, contenido)` ya escritos por quien llama.
fn proyecto_lenguaje_19fd(dir: &Path, lang: &str, root: &str, files: &[(&str, &str)]) {
    let toml = format!("[project]\nname = \"fd\"\nroot = \"{root}\"\nlanguage = \"{lang}\"\n\n\
     [roots]\ndirs = [\"./\"]\n");
    write(dir, "mcview.toml", &toml);
    for (rel, contenido) in files {
        write(dir, rel, contenido);
    }
}

// Un nombre corto está a dos letras de casi cualquier otro: no se sugiere.
#[test]
fn un_nombre_corto_sin_parecido_no_sugiere_nada() {
    let dir = fixture("ruta-corto");
    proyecto_onb04(&dir.0);
    write(&dir.0, "src/paquete/corto.py", "def abc():\n    return 1\n");

    let (code, _out, err) = run(&dir.0, &["--orient", "xyc", "--no-twins"]);
    assert_eq!(code, 2, "{err}");
    assert!(!err.contains("did you mean"), "{err}");
}

// ── T-RUST-19FD: un archivo existente fuera de la raíz configurada (o
// bajo ella pero excluido) lo dice en el error, sin resolverlo.

/// Python: el archivo existe en el proyecto, la raíz es `src`, y por
/// eso no se midió. Primera línea intacta, en CLI, `--json` y MCP; la
/// ruta también vale relativa a la cwd y absoluta.
#[test]
fn fuera_de_raiz_lo_dice_en_python_cli_json_y_mcp() {
    let dir = fixture("fuera-raiz-py-19fd");
    proyecto_onb04(&dir.0);

    let (code, _out, err) = run(&dir.0, &["--orient", "fuera.py::funcion_fuera", "--no-twins"]);
    assert_eq!(code, 2, "sigue sin resolver: {err}");
    let primera = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    assert_eq!(
        primera.trim(),
        "did not resolve: fuera.py::funcion_fuera",
        "la primera línea no cambia: {err}"
    );
    assert!(
        err.contains("exists in the project but outside the configured root"),
        "dice que existe fuera: {err}"
    );
    assert!(err.contains("(src)"), "nombra la raíz configurada: {err}");
    assert!(err.contains("was not measured"), "dice que no se midió: {err}");
    assert!(!err.contains("def funcion_fuera"), "el texto del archivo no se muestra: {err}");

    // Relativa a la carpeta actual (una subcarpeta del proyecto).
    let (code, _out, err) = run(
        &dir.0.join("paquete"),
        &["--orient", "../fuera.py::funcion_fuera", "--no-twins"],
    );
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("exists in the project but outside the configured root"),
        "desde cwd también: {err}"
    );

    // Absoluta al mismo archivo: el mismo aviso.
    let abs = dir.0.join("fuera.py").to_string_lossy().into_owned();
    let target = format!("{abs}::funcion_fuera");
    let (code, _out, err) = run(&dir.0, &["--orient", &target, "--no-twins"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("exists in the project but outside the configured root"),
        "absoluta también: {err}"
    );

    // La forma JSON conserva las claves; el aviso va dentro de `error`.
    let v = json(&dir.0, &["--orient", "fuera.py::funcion_fuera", "--no-twins"]);
    let mut claves: Vec<&String> = v.as_object().unwrap().keys().collect();
    claves.sort();
    assert_eq!(claves, ["coincidencias", "error", "modules"], "claves intactas: {v}");
    assert!(
        v["error"].as_str().unwrap().contains("outside the configured root"),
        "json también lo dice: {v}"
    );

    // Y el MCP lleva el mismo texto en su error.
    let v = mcp(
        &dir.0,
        "mcview_orient",
        serde_json::json!({"target": "fuera.py::funcion_fuera"}),
    );
    assert!(
        v["error"].as_str().unwrap_or_default().contains("outside the configured root"),
        "mcp también lo dice: {v}"
    );
}

/// TypeScript, Rust y Go: el mismo aviso cuando el archivo existe
/// fuera de la raíz configurada.
#[test]
fn fuera_de_raiz_lo_dice_en_ts_rust_y_go() {
    // TypeScript con root = "src".
    let dir = fixture("fuera-raiz-ts-19fd");
    proyecto_lenguaje_19fd(
        &dir.0,
        "typescript",
        "src",
        &[
            ("src/index.ts", "export function adentro() { return 1; }\n"),
            ("core/fx.ts", "export function tasa(x: number) { return x; }\n"),
        ],
    );
    let (code, _out, err) = run(&dir.0, &["--orient", "core/fx.ts::tasa", "--no-twins"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("core/fx.ts exists in the project but outside the configured root (src)"),
        "ts lo dice: {err}"
    );

    // Rust con root = "src".
    let dir = fixture("fuera-raiz-rs-19fd");
    proyecto_lenguaje_19fd(
        &dir.0,
        "rust",
        "src",
        &[
            ("src/lib.rs", "pub fn adentro() {}\n"),
            ("extra.rs", "pub fn suelta() {}\n"),
        ],
    );
    let (code, _out, err) = run(&dir.0, &["--orient", "extra.rs::suelta", "--no-twins"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("extra.rs exists in the project but outside the configured root (src)"),
        "rust lo dice: {err}"
    );

    // Go con root = "src".
    let dir = fixture("fuera-raiz-go-19fd");
    proyecto_lenguaje_19fd(
        &dir.0,
        "go",
        "src",
        &[
            ("src/main.go", "package main\n\nfunc main() {}\n"),
            ("fdir/fuera.go", "package fdir\n\nfunc Fuera() {}\n"),
        ],
    );
    let (code, _out, err) = run(&dir.0, &["--orient", "fdir/fuera.go::Fuera", "--no-twins"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("fdir/fuera.go exists in the project but outside the configured root (src)"),
        "go lo dice: {err}"
    );
}

/// Bajo la raíz pero excluido: el error dice la causa concreta, sea un
/// patrón de `[exclude].patterns` o una carpeta de `[exclude].dirs`.
#[test]
fn bajo_la_raiz_pero_excluido_lo_dice_con_la_causa() {
    let dir = fixture("excluido-raiz-19fd");
    proyecto_lenguaje_19fd(
        &dir.0,
        "python",
        ".",
        &[
            ("src/a.py", "def adentro():\n    return 1\n"),
            ("src/skip.py", "def skipme():\n    return 1\n"),
            ("fixtures/leaf.py", "def leaf():\n    return 1\n"),
        ],
    );
    let base = std::fs::read_to_string(dir.0.join("mcview.toml")).unwrap();
    write(
        &dir.0,
        "mcview.toml",
        &format!("{base}\n[exclude]\npatterns = [\"^src/skip\"]\ndirs = [\"fixtures/\"]\n"),
    );

    let (code, _out, err) = run(&dir.0, &["--orient", "src/skip.py::skipme", "--no-twins"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("exists under the configured root") && err.contains("[exclude] pattern (`^src/skip`)"),
        "el patrón es la causa: {err}"
    );

    let (code, _out, err) = run(&dir.0, &["--orient", "fixtures/leaf.py::leaf", "--no-twins"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("exists under the configured root") && err.contains("(`fixtures/`)"),
        "la carpeta excluida es la causa: {err}"
    );
}

/// Una ruta de otra carpeta conserva el error actual, sin el aviso:
/// no se mira fuera del proyecto, ni siguiendo un enlace hacia
/// afuera.
#[test]
fn una_ruta_de_otra_carpeta_conserva_el_error_sin_aviso() {
    let dir = fixture("otra-carpeta-19fd");
    proyecto_onb04(&dir.0);

    // Ruta absoluta a un archivo real de otro árbol (este repo).
    let ajeno = repo_root().join("CHANGELOG.md");
    let target = ajeno.to_string_lossy().into_owned();
    let (code, _out, err) = run(&dir.0, &["--orient", &target, "--no-twins"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("did not resolve:"), "{err}");
    assert!(!err.contains("exists in the project"), "sin aviso de otro árbol: {err}");
    assert!(!err.contains("was not measured"), "sin aviso de otro árbol: {err}");

    // Un enlace dentro del proyecto que apunta afuera tampoco vale.
    let destino = repo_root().join("CHANGELOG.md");
    let link = dir.0.join("enlace_fuera.py");
    if enlace(&destino, &link).is_ok() {
        let (code, _out, err) = run(&dir.0, &["--orient", "enlace_fuera.py", "--no-twins"]);
        assert_eq!(code, 2, "{err}");
        assert!(
            !err.contains("exists in the project") && !err.contains("was not measured"),
            "el enlace hacia afuera no se sigue: {err}"
        );
    }
}
