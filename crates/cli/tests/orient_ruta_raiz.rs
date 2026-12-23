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
    let dir = Dir(fixture("ruta-raiz"));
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
    let dir = Dir(fixture("ruta-subcarpeta"));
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
    let dir = Dir(fixture("ruta-absoluta"));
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
    let dir = Dir(fixture("ruta-backslash"));
    proyecto_onb04(&dir.0);
    let target = "src/paquete/modulo.py".replace('/', "\\");
    let (code, out, err) = run(&dir.0, &["--orient", &target, "--no-twins"]);
    assert_eq!(code, 0, "separador \\: {out} {err}");
    assert!(out.contains("ORIENTATION — paquete/modulo.py"), "{out}");
}

#[test]
fn la_lectura_actual_gana_sobre_la_traduccion() {
    let dir = Dir(fixture("ruta-actual-gana"));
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
    let dir = Dir(fixture("ruta-sugerencia"));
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

// Un nombre corto está a dos letras de casi cualquier otro: no se sugiere.
#[test]
fn un_nombre_corto_sin_parecido_no_sugiere_nada() {
    let dir = Dir(fixture("ruta-corto"));
    proyecto_onb04(&dir.0);
    write(&dir.0, "src/paquete/corto.py", "def abc():\n    return 1\n");

    let (code, _out, err) = run(&dir.0, &["--orient", "xyc", "--no-twins"]);
    assert_eq!(code, 2, "{err}");
    assert!(!err.contains("did you mean"), "{err}");
}
