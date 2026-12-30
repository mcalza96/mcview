//! T-RUST-19GZ paso 3: `super.m()` de TS/JS partido en líneas (o con
//! un comentario entre medio) no llega a la redefinición del hijo.
//! Lo decide el árbol: el lector guarda el receptor escrito `super`
//! y el grafo lo marca en la prueba (`#super`); `--orient` lo lee sin
//! mirar el texto de la línea. Cada prueba dice si falla sin el
//! cambio o protege algo que ya funcionaba. Nombres inventados.

mod common;
use common::*;
use std::path::Path;
use std::process::Command;

fn objetivo_n(ruta: &str, contenido: &str, aguja: &str, n: usize) -> String {
    let linea = contenido
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(aguja))
        .nth(n - 1)
        .map(|(i, _)| i)
        .unwrap_or_else(|| panic!("{aguja} (#{n}) no está en {ruta}"))
        + 1;
    format!("{ruta}:{linea}")
}

fn proyecto_ts(nombre: &str, files: &[(&str, &str)]) -> Dir {
    let dir = fixture(&format!("herencia-via-19gz-paso3-{nombre}"));
    for (path, body) in files {
        write(&dir, path, body);
    }
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    dir
}

/// El (único) `symbol_targets[0]` en frío (`common::json` pone
/// `MCVIEW_EXTRACT_NO_CACHE=1`).
fn destino(dir: &Path, target: &str) -> serde_json::Value {
    json(dir, &["--orient", target, "--no-twins"])["symbol_targets"][0].clone()
}

/// El mismo destino en caliente (caché activada: se quita el
/// `env_remove` que `common::json` pone siempre).
fn destino_caliente(dir: &Path, target: &str) -> serde_json::Value {
    let out = Command::new(bin())
        .args(["--orient", target, "--no-twins", "--json"])
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{target}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
        ["symbol_targets"][0]
        .clone()
}

/// `reached_via` normalizado (`Null` si no aparece).
fn via_de(st: &serde_json::Value) -> serde_json::Value {
    st.get("reached_via").cloned().unwrap_or(serde_json::Value::Null)
}

/// Llamadores de la (única) entrada de `reached_via`; vacío si no hay.
fn llamadores_de(st: &serde_json::Value) -> Vec<String> {
    match st.get("reached_via").and_then(|v| v.as_array()) {
        Some(via) if via.len() == 1 => via[0]["uses"]
            .as_array()
            .expect("uses de reached_via")
            .iter()
            .map(|u| u["symbol"].as_str().unwrap_or("").to_owned())
            .collect(),
        otro => panic!("se esperaba una entrada de reached_via: {otro:?} en {st}"),
    }
}

/// Frío y caliente (×2) dan el mismo `reached_via` y los llamadores
/// esperados. Devuelve el destino en frío.
fn comprueba(
    dir: &Path,
    target: &str,
    esperados: &[&str],
) -> serde_json::Value {
    let fria = destino(dir, target);
    if esperados.is_empty() {
        assert!(fria.get("reached_via").is_none(), "{fria}");
    } else {
        assert_eq!(llamadores_de(&fria), esperados, "{fria}");
    }
    // En caliente la prueba `#super` viaja en el blob derivado: la
    // segunda corrida la lee del disco y debe decir lo mismo.
    for vez in 1..=2 {
        let caliente = destino_caliente(dir, target);
        assert_eq!(via_de(&caliente), via_de(&fria), "caliente {vez}: {caliente}");
    }
    fria
}

const SPLIT_TS: &str = "export class TiloBaseP3 {\n\
     \x20 correTiloP3(): number { return 1; }\n\
}\n\
export class TiloHijaP3 extends TiloBaseP3 {\n\
\x20 correTiloP3(): number { return 2; }\n\
\x20 unoTiloP3(): number { return super.correTiloP3(); }\n\
\x20 dosTiloP3(): number { return super\n\
\x20   .correTiloP3(); }\n\
}\n\
export function lanzaTiloP3(b: TiloBaseP3): number { return b.correTiloP3(); }\n";

/// Falla sin el cambio: el `super` partido quedaba en `reached_via`
/// (la línea grabada era solo `    .correTiloP3(); }`).
#[test]
fn ts_super_partido_en_dos_lineas_no_llega_al_hijo() {
    let dir = proyecto_ts("split", &[("src/app.ts", SPLIT_TS)]);
    let target = objetivo_n("src/app.ts", SPLIT_TS, "correTiloP3(): number", 2);
    let st = comprueba(&dir, &target, &["lanzaTiloP3"]);
    let via = &st["reached_via"][0];
    assert_eq!(via["owner"], "TiloBaseP3", "{via:?}");
    // El `why` no cambia: sigue siendo la etiqueta, no «super() in…».
    assert_eq!(via["uses"][0]["why"], "receiver is TiloBaseP3", "{via:?}");
    assert_eq!(via["uses"][0]["line"], 10, "{via:?}");
}

/// Falla sin el cambio: el texto de la línea no reconoce un
/// comentario entre `super` y `.m()`.
#[test]
fn ts_super_con_comentario_entre_medio_no_llega_al_hijo() {
    let app = "export class MiraBaseP3 {\n\
               \x20 correMiraP3(): number { return 1; }\n\
}\n\
export class MiraHijaP3 extends MiraBaseP3 {\n\
\x20 correMiraP3(): number { return 2; }\n\
\x20 dosMiraP3(): number { return super /* nota */ .correMiraP3(); }\n\
}\n\
export function lanzaMiraP3(b: MiraBaseP3): number { return b.correMiraP3(); }\n";
    let dir = proyecto_ts("comentario", &[("src/app.ts", app)]);
    let target = objetivo_n("src/app.ts", app, "correMiraP3(): number", 2);
    let st = comprueba(&dir, &target, &["lanzaMiraP3"]);
    assert_eq!(st["reached_via"][0]["uses"][0]["why"], "receiver is MiraBaseP3", "{st}");
}

/// Falla sin el cambio: la cadena `this.adelante()` de la base solo
/// llega a la redefinición si `llama_version_superior` reconoce el
/// `super.adelante()` del hijo, y con un comentario entre medio el
/// cuerpo pegado no contiene `super.adelante`.
#[test]
fn ts_super_con_comentario_en_la_cadena_no_corta() {
    let app = "export class ZancA5762 {\n\
               \x20 cargaZanc5762(): number { return 0; }\n\
               \x20 adelanteZanc5762(): number { return this.cargaZanc5762(); }\n\
}\n\
export class ZancB5762 extends ZancA5762 {\n\
\x20 cargaZanc5762(): number { return 1; }\n\
\x20 adelanteZanc5762(): number { return super /* nota */ .adelanteZanc5762(); }\n\
}\n";
    let dir = proyecto_ts("llama-comentario", &[("src/app.ts", app)]);
    let target = objetivo_n("src/app.ts", app, "cargaZanc5762(): number", 2);
    let st = comprueba(&dir, &target, &["adelanteZanc5762"]);
    assert_eq!(st["reached_via"][0]["owner"], "ZancA5762", "{st}");
}

/// Protege algo que hoy funciona: `super.m()` en la misma línea ya
/// se excluía por el texto.
#[test]
fn ts_super_normal_misma_linea_no_llega_al_hijo() {
    let app = "export class PonaBaseP3 {\n\
               \x20 correPonaP3(): number { return 1; }\n\
}\n\
export class PonaHijaP3 extends PonaBaseP3 {\n\
\x20 correPonaP3(): number { return 2; }\n\
\x20 unoPonaP3(): number { return super.correPonaP3(); }\n\
}\n\
export function lanzaPonaP3(b: PonaBaseP3): number { return b.correPonaP3(); }\n";
    let dir = proyecto_ts("normal", &[("src/app.ts", app)]);
    let target = objetivo_n("src/app.ts", app, "correPonaP3(): number", 2);
    comprueba(&dir, &target, &["lanzaPonaP3"]);
}

/// Falla sin el cambio: el `super.m()` partido dentro de un
/// `constructor` quedaba en `reached_via` como el de un método.
#[test]
fn ts_super_partido_en_un_constructor_no_llega_al_hijo() {
    let app = "export class QuinaBaseP3 {\n\
               \x20 correQuinaP3(): number { return 1; }\n\
}\n\
export class QuinaHijaP3 extends QuinaBaseP3 {\n\
\x20 constructor() { super\n\
\x20   .correQuinaP3(); }\n\
\x20 correQuinaP3(): number { return 2; }\n\
}\n\
export function lanzaQuinaP3(b: QuinaBaseP3): number { return b.correQuinaP3(); }\n";
    let dir = proyecto_ts("ctor-supm", &[("src/app.ts", app)]);
    let target = objetivo_n("src/app.ts", app, "correQuinaP3(): number", 2);
    comprueba(&dir, &target, &["lanzaQuinaP3"]);
}

/// Protege algo que hoy funciona: la cadena de constructores con
/// `super()` a secas deja pasar el `this.carga()` del constructor
/// de la base hasta la redefinición del hijo.
#[test]
fn ts_super_a_secas_en_constructor_sigue_llegando() {
    let app = "export class RunaA5763 {\n\
               \x20 constructor() { this.cargaRuna5763(); }\n\
               \x20 cargaRuna5763(): number { return 0; }\n\
}\n\
export class RunaB5763 extends RunaA5763 {\n\
\x20 constructor() { super(); }\n\
\x20 cargaRuna5763(): number { return 1; }\n\
}\n";
    let dir = proyecto_ts("ctor-super", &[("src/app.ts", app)]);
    let target = objetivo_n("src/app.ts", app, "cargaRuna5763(): number", 2);
    let st = comprueba(&dir, &target, &["RunaA5763"]);
    assert_eq!(st["reached_via"][0]["owner"], "RunaA5763", "{st}");
}

/// Falla sin el cambio: en JavaScript el `super` partido también
/// quedaba en `reached_via`. La llamada del hijo sí es firme hacia
/// la base (se afirma orientando a la base), así que sin la marca
/// el hijo la contaba como llegada.
#[test]
fn js_super_partido_en_dos_lineas_no_llega_al_hijo() {
    let app = "export class SolaBaseP3 {\n\
               \x20 correSolaP3() { return 1; }\n\
}\n\
export class SolaHijaP3 extends SolaBaseP3 {\n\
\x20 correSolaP3() { return 2; }\n\
\x20 dosSolaP3() { return super\n\
\x20   .correSolaP3(); }\n\
}\n\
export function lanzaSolaP3(b) { return b.correSolaP3(); }\n";
    let dir = proyecto_ts("js-split", &[("src/app.js", app)]);
    // La llamada `super` es firme hacia la base y su `why` no cambia.
    let base = destino(&dir, &objetivo_n("src/app.js", app, "correSolaP3() {", 1));
    let usos_base: Vec<&str> = base["uses"]
        .as_array()
        .expect("uses de la base")
        .iter()
        .map(|u| u["symbol"].as_str().unwrap_or(""))
        .collect();
    assert!(usos_base.contains(&"dosSolaP3"), "{base}");
    let dos = base["uses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["symbol"] == "dosSolaP3")
        .expect("uso de dosSolaP3");
    assert_eq!(dos["why"], "receiver is SolaBaseP3", "{base}");
    let target = objetivo_n("src/app.js", app, "correSolaP3() {", 2);
    comprueba(&dir, &target, &[]);
}

/// Protege algo que hoy funciona: una llamada normal por la base
/// (`b.m()` con `b` anotado de la base) sigue saliendo en
/// `reached_via`; la marca `#super` no debe tocarla.
#[test]
fn ts_llamada_normal_por_la_base_sigue_en_reached_via() {
    let app = "export class TanaBaseP3 {\n\
               \x20 correTanaP3(): number { return 1; }\n\
}\n\
export class TanaHijaP3 extends TanaBaseP3 {\n\
\x20 correTanaP3(): number { return 2; }\n\
}\n\
export function lanzaTanaP3(b: TanaBaseP3): number { return b.correTanaP3(); }\n";
    let dir = proyecto_ts("base-normal", &[("src/app.ts", app)]);
    let target = objetivo_n("src/app.ts", app, "correTanaP3(): number", 2);
    let st = comprueba(&dir, &target, &["lanzaTanaP3"]);
    assert_eq!(st["reached_via"][0]["uses"][0]["why"], "receiver is TanaBaseP3", "{st}");
}

/// Protege una llamada real: `super.m()` y `b.m()` en la misma línea
/// comparten línea de sitio. La marca de la primera no puede ocultar
/// la segunda, que sí puede llegar al hijo, tampoco si su tipo no se
/// conoce (`any`).
#[test]
fn ts_super_y_llamada_normal_en_la_misma_linea_no_se_pierde() {
    for (nombre, corte, tipo) in [
        ("linea-nota", " /* nota */ ", "FaroBaseP3"),
        ("linea-corte", "\n    ", "FaroBaseP3"),
        ("linea-any", " /* nota */ ", "any"),
    ] {
        let app = format!(
            "export class FaroBaseP3 {{\n\
             \x20 correFaroP3(): number {{ return 1; }}\n\
             }}\n\
             export class FaroHijaP3 extends FaroBaseP3 {{\n\
             \x20 correFaroP3(): number {{ return 2; }}\n\
             \x20 mezclaFaroP3(b: {tipo}): number {{ super{corte}.correFaroP3(); return b.correFaroP3(); }}\n\
             }}\n\
             export function lanzaFaroP3(b: FaroBaseP3): number {{ return b.correFaroP3(); }}\n"
        );
        let dir = proyecto_ts(nombre, &[("src/app.ts", app.as_str())]);
        let target = objetivo_n("src/app.ts", &app, "correFaroP3(): number", 2);
        comprueba(&dir, &target, &["mezclaFaroP3", "lanzaFaroP3"]);
    }
}
