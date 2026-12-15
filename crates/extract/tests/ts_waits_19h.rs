//! Candados T-RUST-19H (fila TypeScript, nivel hechos, parte 1 de 3 de la
//! vista `--latency`): esperas por función (`await` ordenados con línea,
//! callee, vars definidas y usadas), `Promise.all`/`allSettled` como un
//! paso con hijas, `<Suspense>` con línea e hijos y directiva del archivo.
//!
//! Solo usa la API previa al fix (`extract_typescript`, `facts_json`), así
//! que en main falla por aserción sobre el resultado, no por compilación:
//! en main `facts_json` no trae `waits`/`suspense`/`directive` y los
//! `assert_eq!` caen con `Null`.

use mcview_extract::{extract_typescript, facts_json};
use serde_json::Value;

fn json(src: &str) -> Value {
    let f = extract_typescript(src);
    assert!(f.is_some(), "no hubo hechos para el fixture");
    facts_json(&f.unwrap())
}

fn pasos(v: &Value, funcion: &str) -> Vec<Value> {
    let waits = v.get("waits").and_then(|w| w.as_array());
    assert!(waits.is_some(), "sin waits en {v}");
    let fila = waits.unwrap().iter().find(|w| w["name"] == funcion);
    assert!(fila.is_some(), "sin función {funcion} en {v}");
    let steps = fila.unwrap().get("steps").and_then(|s| s.as_array());
    assert!(steps.is_some(), "sin steps en {v}");
    steps.unwrap().clone()
}

#[test]
fn dos_await_independientes_son_dos_pasos_sin_dependencia() {
    // Candado 1: dos esperas sin relación ⇒ dos pasos, ninguno depende.
    let v = json(
        "async function carga(): Promise<void> {\n\
         \u{20} await fetch(\"/a\");\n\
         \u{20} await fetch(\"/b\");\n\
         }\n",
    );
    let p = pasos(&v, "carga");
    assert_eq!(p.len(), 2, "dos await ⇒ dos pasos, fue: {p:?}");
    assert_eq!(p[0]["line"], 2, "línea del primer await, fue: {:?}", p[0]);
    assert_eq!(p[1]["line"], 3, "línea del segundo await, fue: {:?}", p[1]);
    assert_eq!(
        p[0]["callee"], "fetch",
        "callee del primero, fue: {:?}",
        p[0]
    );
    assert_eq!(
        p[1]["callee"], "fetch",
        "callee del segundo, fue: {:?}",
        p[1]
    );
    assert_eq!(
        p[0]["depends"], false,
        "el primero no depende, fue: {:?}",
        p[0]
    );
    assert_eq!(
        p[1]["depends"], false,
        "independientes ⇒ sin dependencia, fue: {:?}",
        p[1]
    );
}

#[test]
fn await_que_usa_lo_definido_marca_dependencia() {
    // Candado 2: el segundo usa la variable del primero ⇒ dependencia.
    let v = json(
        "async function doble(id: string): Promise<void> {\n\
         \u{20} const usuario = await leeUsuario(id);\n\
         \u{20} await guardaLog(usuario);\n\
         }\n",
    );
    let p = pasos(&v, "doble");
    assert_eq!(p.len(), 2, "dos await ⇒ dos pasos, fue: {p:?}");
    assert_eq!(
        p[0]["defines"],
        Value::Array(vec!["usuario".into()]),
        "define usuario, fue: {:?}",
        p[0]
    );
    assert_eq!(
        p[0]["uses"],
        Value::Array(vec!["id".into()]),
        "lee id en sus argumentos, fue: {:?}",
        p[0]
    );
    assert_eq!(
        p[1]["uses"],
        Value::Array(vec!["usuario".into()]),
        "lee usuario, fue: {:?}",
        p[1]
    );
    assert_eq!(
        p[0]["depends"], false,
        "el primero no depende, fue: {:?}",
        p[0]
    );
    assert_eq!(
        p[1]["depends"], true,
        "usa lo definido por el previo ⇒ depende, fue: {:?}",
        p[1]
    );
}

#[test]
fn promise_all_de_tres_es_un_paso_con_tres_hijas() {
    // Candado 3: `Promise.all` con 3 llamadas ⇒ un solo paso con sus hijas.
    let v = json(
        "async function todo(): Promise<void> {\n\
         \u{20} const [a, b, c] = await Promise.all([uno(), dos(), tres()]);\n\
         }\n",
    );
    let p = pasos(&v, "todo");
    assert_eq!(p.len(), 1, "el all es un solo paso, fue: {p:?}");
    assert_eq!(
        p[0]["callee"], "Promise.all",
        "callee del paso, fue: {:?}",
        p[0]
    );
    assert_eq!(
        p[0]["parallel"],
        Value::Array(vec!["uno".into(), "dos".into(), "tres".into()]),
        "las 3 hijas, fue: {:?}",
        p[0]
    );
    assert_eq!(
        p[0]["defines"],
        Value::Array(vec!["a".into(), "b".into(), "c".into()]),
        "define el patrón, fue: {:?}",
        p[0]
    );
}

#[test]
fn promise_allsettled_tambien_agrupa_hijas() {
    // Candado 3 (vale también `allSettled`).
    let v = json(
        "async function todo(): Promise<void> {\n\
         \u{20} await Promise.allSettled([uno(), dos(), tres()]);\n\
         }\n",
    );
    let p = pasos(&v, "todo");
    assert_eq!(p.len(), 1, "el allSettled es un solo paso, fue: {p:?}");
    assert_eq!(
        p[0]["callee"], "Promise.allSettled",
        "callee del paso, fue: {:?}",
        p[0]
    );
    assert_eq!(
        p[0]["parallel"].as_array().map(|a| a.len()),
        Some(3),
        "las 3 hijas, fue: {:?}",
        p[0]
    );
}

#[test]
fn await_en_if_y_en_for_se_marcan() {
    // Candado 4: dentro de `if` ⇒ condicional; dentro de `for` ⇒ bucle.
    let v = json(
        "async function cond(x: boolean, ids: string[]): Promise<void> {\n\
         \u{20} if (x) {\n\
         \u{20}\u{20} await marca();\n\
         \u{20} }\n\
         \u{20} for (const id of ids) {\n\
         \u{20}\u{20} await procesa(id);\n\
         \u{20} }\n\
         }\n",
    );
    let p = pasos(&v, "cond");
    assert_eq!(p.len(), 2, "dos await ⇒ dos pasos, fue: {p:?}");
    assert_eq!(
        p[0]["conditional"], true,
        "en if ⇒ condicional, fue: {:?}",
        p[0]
    );
    assert_eq!(p[0]["in_loop"], false, "fuera de bucle, fue: {:?}", p[0]);
    assert_eq!(p[1]["conditional"], false, "fuera de if, fue: {:?}", p[1]);
    assert_eq!(p[1]["in_loop"], true, "en for ⇒ bucle, fue: {:?}", p[1]);
    assert_eq!(
        p[1]["line"], 6,
        "línea del await en el for, fue: {:?}",
        p[1]
    );
}

#[test]
fn suspense_envuelve_componente_con_linea_y_nombre() {
    // Candado 5: `<Suspense>` envolviendo un componente ⇒ límite con línea
    // y nombre del hijo.
    let v = json(
        "function Panel(): JSX.Element {\n\
         \u{20} return (\n\
         \u{20}\u{20} <Suspense fallback=\"cargando\">\n\
         \u{20}\u{20}\u{20} <Perfil />\n\
         \u{20}\u{20} </Suspense>\n\
         \u{20} );\n\
         }\n",
    );
    let presente = v.get("suspense").and_then(|s| s.as_array());
    assert!(presente.is_some(), "sin suspense en {v}");
    let bordes = presente.unwrap();
    assert_eq!(bordes.len(), 1, "un Suspense ⇒ un límite, fue: {bordes:?}");
    assert_eq!(
        bordes[0]["line"], 3,
        "línea del Suspense, fue: {:?}",
        bordes[0]
    );
    assert_eq!(
        bordes[0]["children"],
        Value::Array(vec!["Perfil".into()]),
        "el hijo envuelto, fue: {:?}",
        bordes[0]
    );
}

#[test]
fn suspense_con_hijo_autocerrado_registra_nombre_del_hijo() {
    // Candado T-RUST-19X: el hijo autocerrado `<Hijo/>` de un `<Suspense>`
    // se registra por nombre, y un `<Suspense/>` autocerrado también es
    // borde (vacío). Antes del fix el segundo caso no llegaba a
    // `limites_suspense` (brazo inalcanzable): 0 bordes en vez de 1.
    let v = json(
        "function Panel(): JSX.Element {\n\
         \u{20} return (\n\
         \u{20}\u{20} <Suspense fallback=\"cargando\">\n\
         \u{20}\u{20}\u{20} <Hijo />\n\
         \u{20}\u{20} </Suspense>\n\
         \u{20} );\n\
         }\n",
    );
    let bordes = v.get("suspense").and_then(|s| s.as_array());
    assert!(bordes.is_some(), "sin suspense en {v}");
    let bordes = bordes.unwrap();
    assert_eq!(bordes.len(), 1, "un Suspense ⇒ un límite, fue: {bordes:?}");
    assert_eq!(
        bordes[0]["children"],
        Value::Array(vec!["Hijo".into()]),
        "el hijo autocerrado, fue: {:?}",
        bordes[0]
    );
    let solo = json(
        "function Panel(): JSX.Element {\n\
         \u{20} return <Suspense />;\n\
         }\n",
    );
    let bordes_solo = solo.get("suspense").and_then(|s| s.as_array());
    assert!(bordes_solo.is_some(), "sin suspense en {solo}");
    let bordes_solo = bordes_solo.unwrap();
    assert_eq!(
        bordes_solo.len(),
        1,
        "un Suspense autocerrado ⇒ un límite vacío, fue: {bordes_solo:?}"
    );
    assert_eq!(
        bordes_solo[0]["children"],
        Value::Array(vec![]),
        "sin hijos, fue: {:?}",
        bordes_solo[0]
    );
}

#[test]
fn directiva_use_client_presente_y_ausente_no_inventada() {
    // Candado 6: con `'use client'` ⇒ directiva registrada; sin ella ⇒ la
    // clave ausente, no inventada. El caso presente va primero: en main cae
    // por aserción (no hay clave `directive`).
    let v = json(
        "\"use client\";\n\
         export async function boton(): Promise<void> {\n\
         \u{20} await envia();\n\
         }\n",
    );
    assert_eq!(v["directive"], "use client", "directiva presente, fue: {v}");
    let sin = json("async function puro(): Promise<void> {\n\u{20} await envia();\n}\n");
    assert!(
        sin.get("directive").is_none(),
        "sin directiva la clave no se inventa, fue: {sin}"
    );
}
