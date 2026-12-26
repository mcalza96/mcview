//! Candados T-RUST-19FS (nivel grafo): los usos que pasan por archivos
//! JavaScript se siguen (import y require), el sondeo prefiere la fuente
//! TypeScript, un `.js` CommonJS es módulo y sus nombres libres no se
//! unen a otros archivos, y JavaScript nunca sale DEAD_CANDIDATE. Los
//! hechos entran por la extracción consciente de la ruta. Nombres
//! sintéticos.

mod common;
use common::*;

use std::collections::BTreeSet;

use mcview_facts::Config;
use mcview_graph::{build, Graph};

fn config_raiz(raiz: &str) -> Config {
    let mut c = config(vec![]);
    c.root_dirs = vec![raiz.to_owned()];
    c.product_dirs = vec![raiz.to_owned()];
    c
}

fn id_de(g: &Graph, archivo: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .filter(|s| s.file == archivo && s.name == nombre)
        .min_by_key(|s| s.line)
        .map(|s| s.id())
        .unwrap_or_else(|| panic!("{archivo} no define {nombre}"))
}

fn aristas(g: &Graph, dueno: &str) -> BTreeSet<String> {
    g.edges.get(dueno).cloned().unwrap_or_default()
}

const ORIGEN: &str = "export function destino_zafiro(): number {\n  return 7;\n}\n";
const APP_TS: &str = "import { puente_insignia } from \"./intermedio\";\n\
                      export function arranque_principal(): number {\n  return puente_insignia();\n}\n";

// Punto 1 + Acceptance: la cadena `.ts` ← `.js` ← `.ts` con `import`
// enlaza completa y mantiene vivo al destino.
#[test]
fn import_desde_js_llega_al_ts_y_mantiene_vivo() {
    let intermedio = "import { destino_zafiro } from \"./origen\";\n\
                      export function puente_insignia(): number {\n  return destino_zafiro();\n}\n";
    let g = build(
        &hechos_por_ruta(vec![
            ("origen.ts", ORIGEN),
            ("intermedio.js", intermedio),
            ("app.ts", APP_TS),
        ]),
        &config_raiz("app.ts"),
    );
    let arranque = id_de(&g, "app.ts", "arranque_principal");
    let puente = id_de(&g, "intermedio.js", "puente_insignia");
    let destino = id_de(&g, "origen.ts", "destino_zafiro");
    assert!(
        aristas(&g, &arranque).contains(&puente),
        "app.ts llega al puente .js por el sondeo sin extensión: {:?}",
        aristas(&g, &arranque)
    );
    assert!(
        aristas(&g, &puente).contains(&destino),
        "el puente .js llega al destino .ts: {:?}",
        aristas(&g, &puente)
    );
    assert!(
        !dead(&g).contains(&destino),
        "el destino usado desde .js no es DEAD_CANDIDATE: {:?}",
        dead(&g)
    );
}

// acceptance: la misma cadena con `require` desestructurado en el `.js`.
#[test]
fn require_desestructurado_desde_js_llega_al_ts() {
    let intermedio = "const { destino_zafiro } = require(\"./origen\");\n\
                      function puente_insignia() {\n  return destino_zafiro();\n}\n\
                      module.exports = { puente_insignia };\n";
    let g = build(
        &hechos_por_ruta(vec![
            ("origen.ts", ORIGEN),
            ("intermedio.js", intermedio),
            ("app.ts", APP_TS),
        ]),
        &config_raiz("app.ts"),
    );
    let puente = id_de(&g, "intermedio.js", "puente_insignia");
    let destino = id_de(&g, "origen.ts", "destino_zafiro");
    assert!(
        aristas(&g, &puente).contains(&destino),
        "el require desestructurado del .js llega al destino: {:?}",
        aristas(&g, &puente)
    );
    assert!(
        !dead(&g).contains(&destino),
        "el destino del require no es DEAD_CANDIDATE: {:?}",
        dead(&g)
    );
}

// acceptance: la misma cadena con `require` de objeto entero y miembro.
#[test]
fn require_de_objeto_desde_js_llega_al_ts() {
    let intermedio = "const origen = require(\"./origen\");\n\
                      function puente_insignia() {\n  return origen.destino_zafiro();\n}\n\
                      module.exports = { puente_insignia };\n";
    let g = build(
        &hechos_por_ruta(vec![
            ("origen.ts", ORIGEN),
            ("intermedio.js", intermedio),
            ("app.ts", APP_TS),
        ]),
        &config_raiz("app.ts"),
    );
    let puente = id_de(&g, "intermedio.js", "puente_insignia");
    let destino = id_de(&g, "origen.ts", "destino_zafiro");
    assert!(
        aristas(&g, &puente).contains(&destino),
        "el miembro del require llega al destino: {:?}",
        aristas(&g, &puente)
    );
}

// Punto 1: el sondeo sin extensión prueba `.ts` antes que `.js`.
#[test]
fn sondeo_sin_extension_prefiere_ts_sobre_js() {
    let g = build(
        &hechos_por_ruta(vec![
            ("x.ts", "export function marca_ts_uva(): number {\n  return 1;\n}\n"),
            (
                "x.js",
                "export function marca_js_pera() {\n  return 2;\n}\n",
            ),
            (
                "app.ts",
                "import { marca_ts_uva } from \"./x\";\n\
                 export function arranque_principal(): number {\n  return marca_ts_uva();\n}\n",
            ),
        ]),
        &config_raiz("app.ts"),
    );
    let arranque = id_de(&g, "app.ts", "arranque_principal");
    let en_ts = id_de(&g, "x.ts", "marca_ts_uva");
    let en_js = id_de(&g, "x.js", "marca_js_pera");
    assert!(
        aristas(&g, &arranque).contains(&en_ts),
        "el import sin extensión va a la fuente .ts: {:?}",
        aristas(&g, &arranque)
    );
    assert!(
        !aristas(&g, &arranque).contains(&en_js),
        "y no al homónimo .js vecino: {:?}",
        aristas(&g, &arranque)
    );
}

// Trampa: `./x.js` escrito en TypeScript sigue yendo a `./x.ts` cuando
// existe, aunque el `x.js` real esté al lado.
#[test]
fn especificador_js_en_ts_va_a_la_fuente_ts() {
    let g = build(
        &hechos_por_ruta(vec![
            ("x.ts", "export function marca_ts_uva(): number {\n  return 1;\n}\n"),
            (
                "x.js",
                "export function marca_js_pera() {\n  return 2;\n}\n",
            ),
            (
                "app.ts",
                "import { marca_ts_uva } from \"./x.js\";\n\
                 export function arranque_principal(): number {\n  return marca_ts_uva();\n}\n",
            ),
        ]),
        &config_raiz("app.ts"),
    );
    let arranque = id_de(&g, "app.ts", "arranque_principal");
    let en_ts = id_de(&g, "x.ts", "marca_ts_uva");
    let en_js = id_de(&g, "x.js", "marca_js_pera");
    assert!(
        aristas(&g, &arranque).contains(&en_ts),
        "`./x.js` desde TypeScript resuelve a `x.ts`: {:?}",
        aristas(&g, &arranque)
    );
    assert!(
        !aristas(&g, &arranque).contains(&en_js),
        "y no al `x.js` real vecino: {:?}",
        aristas(&g, &arranque)
    );
}

// Trampa inversa: sin fuente `.ts`, `./x.js` sí va al `x.js` real.
#[test]
fn especificador_js_sin_fuente_ts_va_al_js_real() {
    let g = build(
        &hechos_por_ruta(vec![
            (
                "x.js",
                "export function marca_js_pera() {\n  return 2;\n}\n",
            ),
            (
                "app.ts",
                "import { marca_js_pera } from \"./x.js\";\n\
                 export function arranque_principal(): number {\n  return marca_js_pera();\n}\n",
            ),
        ]),
        &config_raiz("app.ts"),
    );
    let arranque = id_de(&g, "app.ts", "arranque_principal");
    let en_js = id_de(&g, "x.js", "marca_js_pera");
    assert!(
        aristas(&g, &arranque).contains(&en_js),
        "sin `x.ts`, `./x.js` llega al archivo real: {:?}",
        aristas(&g, &arranque)
    );
}

// Punto 2: un `.js` con `module.exports`/`require(` es módulo y sus
// nombres libres pelados no se unen a símbolos de otros archivos.
#[test]
fn js_commonjs_es_modulo_y_su_nombre_libre_no_se_une() {
    let mapa = hechos_por_ruta(vec![
        (
            "origen.ts",
            "export function destino_libre(): number {\n  return 1;\n}\n",
        ),
        (
            "suelto.js",
            "function llamador_libre() {\n  return destino_libre();\n}\n\
             module.exports = { llamador_libre };\n",
        ),
    ]);
    assert!(
        mapa["suelto.js"].is_module,
        "el .js con module.exports es módulo"
    );
    let g = build(&mapa, &config(vec![]));
    let llamador = id_de(&g, "suelto.js", "llamador_libre");
    let destino = id_de(&g, "origen.ts", "destino_libre");
    assert!(
        !aristas(&g, &llamador).contains(&destino),
        "el nombre libre del .js CommonJS no se une a otro archivo: {:?}",
        aristas(&g, &llamador)
    );
    assert!(
        dead(&g).contains(&destino),
        "el destino sin uso firme sigue candidato: {:?}",
        dead(&g)
    );
}

// Punto 2 (contraste): un `.js` pelado, sin marcas CommonJS ni ES, es un
// script global: no ve lo que exporta un módulo sin importarlo, así que
// su nombre libre no se une a él.
#[test]
fn js_sin_marcas_es_script_y_su_nombre_libre_no_se_une_a_un_modulo() {
    let mapa = hechos_por_ruta(vec![
        (
            "origen.ts",
            "export function destino_libre(): number {\n  return 1;\n}\n",
        ),
        (
            "suelto.js",
            "function llamador_libre() {\n  return destino_libre();\n}\n",
        ),
    ]);
    assert!(
        !mapa["suelto.js"].is_module,
        "sin import/export ni marcas CommonJS no es módulo"
    );
    let g = build(&mapa, &config(vec![]));
    let llamador = id_de(&g, "suelto.js", "llamador_libre");
    let destino = id_de(&g, "origen.ts", "destino_libre");
    assert!(
        !aristas(&g, &llamador).contains(&destino),
        "el script .js no alcanza la exportación de un módulo: {:?}",
        aristas(&g, &llamador)
    );
}

// Punto 4: un símbolo JavaScript nunca es DEAD_CANDIDATE, aunque nadie
// lo use; el mismo símbolo en `.ts` sí puede serlo.
#[test]
fn js_nunca_es_dead_candidate() {
    let g = build(
        &hechos_por_ruta(vec![
            (
                "huerfano.js",
                "export function sin_uso_uva() {\n  return 1;\n}\n",
            ),
            (
                "huerfano.ts",
                "export function sin_uso_pera(): number {\n  return 1;\n}\n",
            ),
        ]),
        &config(vec![]),
    );
    let en_js = id_de(&g, "huerfano.js", "sin_uso_uva");
    let en_ts = id_de(&g, "huerfano.ts", "sin_uso_pera");
    assert!(
        !dead(&g).contains(&en_js),
        "el símbolo .js no sale DEAD_CANDIDATE: {:?}",
        dead(&g)
    );
    assert!(
        dead(&g).contains(&en_ts),
        "el símbolo .ts sin uso sí sale: {:?}",
        dead(&g)
    );
}

// Trampa: `.d.ts` sigue fuera del sondeo de importes: con `x.ts` y
// `x.d.ts` en el árbol, `./x` va a la fuente, nunca a la declaración.
#[test]
fn declaracion_dts_no_es_destino_del_sondeo() {
    let g = build(
        &hechos_por_ruta(vec![
            (
                "x.d.ts",
                "export declare function marca_uva_decl(): number;\n",
            ),
            (
                "x.ts",
                "export function marca_uva_decl(): number {\n  return 1;\n}\n",
            ),
            (
                "app.ts",
                "import { marca_uva_decl } from \"./x\";\n\
                 export function arranque_principal(): number {\n  return marca_uva_decl();\n}\n",
            ),
        ]),
        &config_raiz("app.ts"),
    );
    let arranque = id_de(&g, "app.ts", "arranque_principal");
    let en_ts = id_de(&g, "x.ts", "marca_uva_decl");
    assert!(
        aristas(&g, &arranque).contains(&en_ts),
        "`./x` resuelve a la fuente `x.ts`: {:?}",
        aristas(&g, &arranque)
    );
    assert!(
        !aristas(&g, &arranque)
            .iter()
            .any(|t| t.starts_with("x.d.ts:")),
        "y nunca a `x.d.ts`: {:?}",
        aristas(&g, &arranque)
    );
}

// Acceptance: con `go` declarado, un `.js` se resuelve con las reglas de
// TypeScript igual que declarado `typescript`.
#[test]
fn js_resuelve_como_typescript_con_go_declarado() {
    let intermedio = "import { destino_zafiro } from \"./origen\";\n\
                      export function puente_insignia(): number {\n  return destino_zafiro();\n}\n";
    let mapa = hechos_por_ruta(vec![
        ("origen.ts", ORIGEN),
        ("intermedio.js", intermedio),
        ("app.ts", APP_TS),
    ]);
    let mut cfg_go = config_raiz("app.ts");
    cfg_go.language = "go".to_owned();
    let g = build(&mapa, &cfg_go);
    let puente = id_de(&g, "intermedio.js", "puente_insignia");
    let destino = id_de(&g, "origen.ts", "destino_zafiro");
    assert!(
        aristas(&g, &puente).contains(&destino),
        "con `go` declarado el .js sigue los usos como TypeScript: {:?}",
        aristas(&g, &puente)
    );
    assert!(
        !dead(&g).contains(&destino),
        "y el destino no queda DEAD_CANDIDATE: {:?}",
        dead(&g)
    );
    // El mismo grafo declarado `typescript`, sin diferencias en la cadena.
    let g_ts = build(&mapa, &config_raiz("app.ts"));
    assert_eq!(
        aristas(&g, &puente),
        aristas(&g_ts, &puente),
        "las aristas del puente no cambian por declarar `go`"
    );
}
