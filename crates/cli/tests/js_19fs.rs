//! Candados T-RUST-19FS (nivel CLI): la lista exacta de `--impact` en la
//! cadena `.ts` ← `.js` ← `.ts` con `import` y con `require`, el `.js`
//! de más de 256 KB que no se lee y se cuenta en el alcance, un `.mjs`
//! compilado junto a su `.ts` que no cambia duplicados ni homónimos
//! (solo revive a quien usa), y `.d.ts` fuera. Nombres sintéticos.

mod common;
use common::*;

use std::collections::BTreeSet;
use std::path::Path;

fn escribe_config(dir: &Path, raices: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
             [roots]\ndirs = [{raices}]\nproduct_dirs = [{raices}]\n\n\
             [modules]\n\"App\" = [\"src/\", \"app/\"]\n\n\
             [areas]\ntest = [\"tests/\"]\n"
        ),
    );
}

fn impacto(dir: &Path, target: &str) -> serde_json::Value {
    json(dir, &["--orient", target, "--impact"])
}

const ORIGEN: &str = "export function destino_zafiro(): number {\n  return 3;\n}\n";
const APP_TS: &str = "import { puente_insignia } from \"./intermedio\";\n\
                      export function arranque_principal(): number {\n  return puente_insignia();\n}\n";

fn revisa_cadena(dir: &Path) {
    let v = impacto(dir, "src/origen.ts::destino_zafiro");
    let imp = &v["impact"][0];
    let product_files: Vec<&str> = imp["product_files"]
        .as_array()
        .unwrap_or_else(|| panic!("product_files: {imp}"))
        .iter()
        .map(|f| f.as_str().expect("ruta"))
        .collect();
    assert_eq!(
        product_files,
        vec!["src/app.ts", "src/intermedio.js"],
        "lista exacta de archivos que alcanzan al destino: {imp}"
    );
    assert!(
        imp["other"].as_array().is_some_and(|a| a.is_empty()),
        "sin filas fuera de producto: {imp}"
    );
    let filas: BTreeSet<&str> = imp["product"]
        .as_array()
        .unwrap_or_else(|| panic!("product: {imp}"))
        .iter()
        .map(|r| r["file"].as_str().expect("file de fila"))
        .collect();
    assert_eq!(
        filas,
        BTreeSet::from(["src/app.ts", "src/intermedio.js"]),
        "las filas de producto son el puente y la raíz: {imp}"
    );
    assert_eq!(
        v["scope"]["files_by_language"]["typescript"], 3,
        "el .js cuenta en la fila typescript: {}",
        v["scope"]
    );
    assert!(
        v["scope"].get("js_omitted").is_none(),
        "sin omitidos no se afirma el cero: {}",
        v["scope"]
    );
}

// Acceptance: lista exacta de `--impact` en `.ts` ← `.js` ← `.ts` con
// `import` en el `.js`.
#[test]
fn impacto_cadena_con_import_lista_exacta() {
    let dir = fixture("js19fs-import");
    escribe_config(&dir, "\"src/app.ts\"");
    write(&dir, "src/origen.ts", ORIGEN);
    write(
        &dir,
        "src/intermedio.js",
        "import { destino_zafiro } from \"./origen\";\n\
         export function puente_insignia(): number {\n  return destino_zafiro();\n}\n",
    );
    write(&dir, "src/app.ts", APP_TS);
    revisa_cadena(&dir);
}

// Acceptance: la misma cadena con `require` desestructurado en el `.js`.
#[test]
fn impacto_cadena_con_require_lista_exacta() {
    let dir = fixture("js19fs-require");
    escribe_config(&dir, "\"src/app.ts\"");
    write(&dir, "src/origen.ts", ORIGEN);
    write(
        &dir,
        "src/intermedio.js",
        "const { destino_zafiro } = require(\"./origen\");\n\
         function puente_insignia() {\n  return destino_zafiro();\n}\n\
         module.exports = { puente_insignia };\n",
    );
    write(&dir, "src/app.ts", APP_TS);
    revisa_cadena(&dir);
}

// Punto 3: un `.js` de más de 256 KB no se lee y la salida que lista los
// archivos por lenguaje dice cuántos quedaron fuera.
#[test]
fn js_grande_no_se_lee_y_el_alcance_lo_cuenta() {
    let dir = fixture("js19fs-grande");
    escribe_config(&dir, "\"src/app.ts\"");
    write(&dir, "src/origen.ts", ORIGEN);
    write(
        &dir,
        "src/app.ts",
        "import { destino_zafiro } from \"./origen\";\n\
         export function arranque_principal(): number {\n  return destino_zafiro();\n}\n",
    );
    let mut grande = String::from("export function grande_insignia() {\n  return 1;\n}\n");
    while grande.len() <= 256 * 1024 {
        grande.push_str("// relleno para pasar el tope\n");
    }
    write(&dir, "src/grande.js", &grande);
    let v = impacto(&dir, "src/origen.ts::destino_zafiro");
    assert_eq!(
        v["scope"]["js_omitted"], 1,
        "el alcance cuenta el .js omitido: {}",
        v["scope"]
    );
    assert_eq!(
        v["scope"]["files_by_language"]["typescript"], 2,
        "el .js grande no cuenta entre los leídos: {}",
        v["scope"]
    );
    let (code, out, err) = run(&dir, &["--orient", "src/origen.ts::destino_zafiro", "--impact"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("JavaScript files not read (> 256 KB): 1"),
        "el texto del alcance dice cuántos quedaron fuera: {out}"
    );
    assert!(
        out.contains("files by language: typescript 2"),
        "junto a los archivos por lenguaje: {out}"
    );
}

// Trampa: `.d.ts` sigue fuera (no cuenta como archivo leído).
#[test]
fn dts_sigue_fuera_del_alcance() {
    let dir = fixture("js19fs-dts");
    escribe_config(&dir, "\"src/app.ts\"");
    write(
        &dir,
        "src/x.d.ts",
        "export declare function marca_decl_uva(): number;\n",
    );
    write(
        &dir,
        "src/x.ts",
        "export function marca_decl_uva(): number {\n  return 1;\n}\n",
    );
    write(
        &dir,
        "src/app.ts",
        "import { marca_decl_uva } from \"./x\";\n\
         export function arranque_principal(): number {\n  return marca_decl_uva();\n}\n",
    );
    let v = impacto(&dir, "src/x.ts::marca_decl_uva");
    assert_eq!(
        v["scope"]["files_by_language"]["typescript"], 2,
        "app.ts y x.ts; el .d.ts no se lee: {}",
        v["scope"]
    );
}

// Acceptance: un `.mjs` compilado junto a su `.ts` no cambia las filas
// de `--duplicates` ni de homónimos, y en `--status DEAD_CANDIDATE` solo
// deja de salir el símbolo TypeScript que el `.mjs` usa.
#[test]
fn mjs_compilado_no_cambia_duplicados_ni_homonimos() {
    let gemela = "export function gemelaRegistro(): number {\n  const a = 1;\n  const b = a + 1;\n  if (b > 1) {\n    return b;\n  }\n  return a;\n}\n";
    let gemela_distinta = "export function gemelaRegistro(): number {\n  return 99;\n}\n";
    let montar = |dir: &Dir, con_mjs: bool| {
        escribe_config(dir, "\"app/main.ts\"");
        write(
            dir,
            "app/origen.ts",
            "export function destino_unico(): number {\n  return 41;\n}\n",
        );
        write(dir, "app/a.ts", gemela);
        write(dir, "app/b.ts", gemela);
        write(dir, "app/c.ts", gemela_distinta);
        write(
            dir,
            "app/core.ts",
            "function marca_local(): number {\n  return 5;\n}\n\
             export function trabajo(): number {\n  const a = marca_local();\n  const b = a + 1;\n  if (b > 1) {\n    return b;\n  }\n  return a;\n}\n",
        );
        write(
            dir,
            "app/main.ts",
            "import { gemela } from \"./a\";\n\
             export function arranque_principal(): number {\n  return gemelaRegistro();\n}\n",
        );
        if con_mjs {
            write(
                dir,
                "app/core.mjs",
                "import { destino_unico } from \"./origen\";\n\
                 export function trabajo() {\n  const a = destino_unico();\n  const b = a + 1;\n  if (b > 1) {\n    return b;\n  }\n  return a;\n}\n",
            );
        }
    };

    let sin = fixture("js19fs-sin-mjs");
    montar(&sin, false);
    let con = fixture("js19fs-con-mjs");
    montar(&con, true);

    // Duplicados: la misma salida, con el grupo de gemelas presente.
    let (code_sin, dup_sin, err_sin) = run(&sin, &["--duplicates"]);
    let (code_con, dup_con, err_con) = run(&con, &["--duplicates"]);
    assert_eq!((code_sin, code_con), (0, 0), "{err_sin} {err_con}");
    assert!(dup_sin.contains("gemela"), "hay grupo de gemelas: {dup_sin}");
    assert_eq!(
        dup_con, dup_sin,
        "el .mjs compilado no cambia --duplicates"
    );

    // Homónimos: el mismo valor JSON, con el grupo de gemela presente.
    let hom_sin = json(&sin, &["--orient", "App"])["homonyms"].clone();
    let hom_con = json(&con, &["--orient", "App"])["homonyms"].clone();
    let nombres: Vec<&str> = hom_sin
        .as_array()
        .unwrap_or_else(|| panic!("homonyms es lista: {hom_sin}"))
        .iter()
        .filter_map(|g| g["name"].as_str())
        .collect();
    assert!(nombres.contains(&"gemelaRegistro"), "grupo homónimo presente: {nombres:?}");
    assert_eq!(hom_con, hom_sin, "el .mjs no cambia los homónimos");

    // DEAD_CANDIDATE: con el .mjs solo sale `destino_unico` de la lista.
    let filas_dead = |dir: &Dir| -> BTreeSet<String> {
        let (code, out, err) = run(dir, &["--status", "DEAD_CANDIDATE"]);
        assert_eq!(code, 0, "{err}");
        out.lines()
            .filter(|l| l.contains("app/"))
            .map(|l| l.trim().to_owned())
            .collect()
    };
    let dead_sin = filas_dead(&sin);
    let dead_con = filas_dead(&con);
    assert!(
        dead_sin.iter().any(|l| l.contains("destino_unico")),
        "sin el .mjs, destino_unico es DEAD_CANDIDATE: {dead_sin:?}"
    );
    assert!(
        !dead_con.iter().any(|l| l.contains("destino_unico")),
        "con el .mjs usándolo, deja de serlo: {dead_con:?}"
    );
    assert!(
        !dead_sin.iter().chain(dead_con.iter()).any(|l| l.contains("core.mjs")),
        "ningún símbolo del .mjs sale DEAD_CANDIDATE"
    );
    let sin_destino: BTreeSet<String> = dead_sin
        .iter()
        .filter(|l| !l.contains("destino_unico"))
        .cloned()
        .collect();
    assert_eq!(dead_con, sin_destino, "el resto de filas no se mueve");
}
