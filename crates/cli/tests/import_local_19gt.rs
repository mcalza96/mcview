//! T-RUST-19GT: un `import` dentro de una función no es un uso.
//! Si la función usa el símbolo, la fila lleva la línea, el texto y el
//! motivo del primer uso real; si solo lo importa, va a `import_only`
//! fuera de `uses`/`firm_users` y de los archivos directos de
//! `--impact`. A nivel de archivo o de clase, igual que hoy. En frío,
//! con caché y por MCP; texto y JSON. Nombres inventados.

mod common;
use common::*;

use serde_json::{json, Value};
use std::path::Path;

fn espacio19gt() -> Dir {
    let dir = fixture("import-local-19gt");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini19gt\"\nroot = \".\"\nlanguage = \"python\"\n\n\
         [areas]\ntest = [\"tests/\"]\n\n\
         [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
         [modules]\n\"App\" = [\"src/\"]\n",
    );
    write(
        &dir,
        "src/base19gt.py",
        "def hoja19gt(x):\n    return x + 1\n\n\n\
         def otra19gt(x):\n    return x + 2\n\n\n\
         class Caja19gt:\n    def metodo19gt(self, x):\n        return x + 3\n",
    );
    write(
        &dir,
        "src/usa19gt.py",
        "def uso_normal19gt(x):\n    from base19gt import hoja19gt\n    return hoja19gt(x)\n\n\n\
         def sin_uso19gt(x):\n    from base19gt import hoja19gt\n    return x + 1\n\n\n\
         def uso_alias19gt(x):\n    from base19gt import hoja19gt as h19gt\n    return h19gt(x)\n\n\n\
         def uso_valor19gt(x):\n    from base19gt import hoja19gt\n    return map(hoja19gt, [x])\n\n\n\
         def uso_doble19gt(x):\n    from base19gt import hoja19gt\n    a = hoja19gt(x)\n    return hoja19gt(a)\n\n\n\
         def uso_try19gt(x):\n    try:\n        from base19gt import hoja19gt\n    except ImportError:\n        from base19gt import hoja19gt\n    return hoja19gt(x)\n\n\n\
         def fuera19gt(x):\n    from base19gt import hoja19gt\n    def dentro19gt(y):\n        return hoja19gt(y)\n    return dentro19gt\n\n\n\
         def uso_metodo19gt(x):\n    from base19gt import Caja19gt\n    return Caja19gt().metodo19gt(x)\n\n\n\
         def sin_uso_clase19gt(x):\n    from base19gt import Caja19gt\n    return x + 1\n",
    );
    write(
        &dir,
        "src/sinuso19gt.py",
        "def solo_importa19gt(x):\n    from base19gt import hoja19gt\n    return x + 1\n",
    );
    write(
        &dir,
        "src/arriba19gt.py",
        "from base19gt import hoja19gt\n\n\ndef uso_arriba19gt(x):\n    return hoja19gt(x)\n",
    );
    write(&dir, "src/solo_arriba19gt.py", "from base19gt import hoja19gt\n");
    write(
        &dir,
        "src/clase19gt.py",
        "class Contenedora19gt:\n    from base19gt import Caja19gt\n    medida19gt = 1\n",
    );
    write(&dir, "src/pq19gt/__init__.py", "");
    write(&dir, "src/pq19gt/base19gt.py", "def f19gt(x):\n    return x + 5\n");
    write(
        &dir,
        "src/usa_mod19gt.py",
        "def uso_modulo19gt(x):\n    import pq19gt.base19gt\n    return pq19gt.base19gt.f19gt(x)\n",
    );
    dir
}

fn brief(dir: &Path, target: &str) -> Value {
    json(dir, &["--orient", target, "--no-twins"])
}

fn objetivo(v: &Value) -> &Value {
    let ts = v["symbol_targets"].as_array().expect("symbol_targets");
    assert_eq!(ts.len(), 1, "{v}");
    &ts[0]
}

fn uso<'v>(v: &'v Value, simbolo: &str) -> &'v Value {
    objetivo(v)["uses"]
        .as_array()
        .expect("uses")
        .iter()
        .find(|u| u["symbol"] == simbolo)
        .unwrap_or_else(|| panic!("uso de {simbolo} en {v}"))
}

fn importes<'v>(v: &'v Value) -> &'v [Value] {
    objetivo(v)["import_only"]
        .as_array()
        .map_or(&[], Vec::as_slice)
}

/// Primera línea que contiene `aguja` desde la línea que contiene
/// `inicio` (ambas subcadenas del archivo): la línea del uso o del
/// import dentro de esa función concreta.
fn linea_tras(dir: &Path, archivo: &str, inicio: &str, aguja: &str) -> u32 {
    let contenido = std::fs::read_to_string(dir.join(archivo)).expect("archivo del fixture");
    let lineas: Vec<&str> = contenido.lines().collect();
    let start = lineas
        .iter()
        .position(|l| l.contains(inicio))
        .unwrap_or_else(|| panic!("{inicio} no está en {archivo}"));
    lineas[start..]
        .iter()
        .position(|l| l.contains(aguja))
        .map(|i| (start + i + 1) as u32)
        .unwrap_or_else(|| panic!("{aguja} tras {inicio} no está en {archivo}"))
}

/// Cada fila con `text` cita la línea de su propio `line`.
fn textos_son_la_linea(dir: &Path, v: &Value) {
    for t in v["symbol_targets"].as_array().expect("targets") {
        for u in t["uses"].as_array().expect("uses") {
            let Some(texto) = u.get("text").and_then(Value::as_str) else {
                continue;
            };
            let linea = u["line"].as_u64().expect("line") as usize;
            let contenido =
                std::fs::read_to_string(dir.join(u["file"].as_str().expect("file"))).unwrap();
            assert_eq!(texto, contenido.lines().nth(linea - 1).unwrap_or_default(), "{u}");
        }
    }
}

#[test]
fn import_local_con_uso_muestra_el_uso_real_y_sin_uso_va_apartado() {
    let dir = espacio19gt();
    let v = brief(&dir.0, "src/base19gt.py::hoja19gt");
    let t = objetivo(&v);
    // Firmes: las que usan de verdad, la de arriba y la de módulo.
    let mut firmes: Vec<&str> = t["uses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["symbol"].as_str().unwrap_or(""))
        .collect();
    firmes.sort_unstable();
    assert_eq!(
        firmes,
        ["", "dentro19gt", "uso_alias19gt", "uso_arriba19gt", "uso_doble19gt", "uso_normal19gt", "uso_try19gt", "uso_valor19gt"],
        "{t}"
    );
    assert_eq!(t["firm_users"], 3, "{t}");
    assert_eq!(t["firm_users_production"], 3, "{t}");
    assert_eq!(v["firm_users"], 3, "{v}");
    assert_eq!(v["firm_users_production"], 3, "{v}");
    // Línea, texto y motivo del primer uso real, nunca del import.
    for (simbolo, funcion, aguja) in [
        ("uso_normal19gt", "def uso_normal19gt", "return hoja19gt(x)"),
        ("uso_alias19gt", "def uso_alias19gt", "return h19gt(x)"),
        ("uso_valor19gt", "def uso_valor19gt", "return map(hoja19gt, [x])"),
        ("uso_try19gt", "def uso_try19gt", "return hoja19gt(x)"),
        ("dentro19gt", "def dentro19gt", "return hoja19gt(y)"),
    ] {
        let u = uso(&v, simbolo);
        assert_eq!(
            u["line"],
            linea_tras(&dir.0, "src/usa19gt.py", funcion, aguja),
            "{simbolo}: {u}"
        );
        assert!(u["text"].as_str().is_some_and(|s| s.contains(aguja.trim())), "{u}");
    }
    assert_eq!(uso(&v, "uso_normal19gt")["why"], "imported from base19gt", "{v}");
    assert_eq!(
        uso(&v, "uso_alias19gt")["why"],
        "imported from base19gt (hoja19gt as h19gt)",
        "{v}"
    );
    // Dos usos: manda el primero.
    assert_eq!(
        uso(&v, "uso_doble19gt")["line"],
        linea_tras(&dir.0, "src/usa19gt.py", "def uso_doble19gt", "a = hoja19gt(x)"),
        "{v}"
    );
    // Import arriba: la fila de la función lleva su uso real; sin
    // recortar de más, la de módulo de solo-import sigue como hoy.
    let arriba = uso(&v, "uso_arriba19gt");
    assert_eq!(arriba["file"], "src/arriba19gt.py", "{arriba}");
    assert_eq!(
        arriba["line"],
        linea_tras(&dir.0, "src/arriba19gt.py", "def uso_arriba19gt", "return hoja19gt(x)"),
        "{arriba}"
    );
    let modulo = t["uses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["file"] == "src/solo_arriba19gt.py")
        .expect("fila de módulo como hoy");
    assert_eq!(modulo["line"], 0, "{modulo}");
    assert!(modulo.get("text").is_none() && modulo.get("why").is_none(), "{modulo}");
    // Import-only: sin_uso y fuera (la anidada usa dentro), más la del
    // archivo propio. Nunca las de arriba ni las de clase.
    assert_eq!(
        importes(&v),
        [
            json!({
                "symbol": "solo_importa19gt",
                "file": "src/sinuso19gt.py",
                "line": linea_tras(&dir.0, "src/sinuso19gt.py", "def solo_importa19gt", "from base19gt import hoja19gt"),
                "product": true,
            }),
            json!({
                "symbol": "sin_uso19gt",
                "file": "src/usa19gt.py",
                "line": linea_tras(&dir.0, "src/usa19gt.py", "def sin_uso19gt", "from base19gt import hoja19gt"),
                "product": true,
            }),
            json!({
                "symbol": "fuera19gt",
                "file": "src/usa19gt.py",
                "line": linea_tras(&dir.0, "src/usa19gt.py", "def fuera19gt", "from base19gt import hoja19gt"),
                "product": true,
            }),
        ],
        "{t}"
    );
    // La nota no dice «complete» ocultando los import-only.
    let nota = t["name_mentions"]["note"].as_str().expect("note");
    assert!(nota.contains("import only"), "{nota}");
    assert!(!nota.contains("complete"), "{nota}");
    textos_son_la_linea(&dir.0, &v);
    // Sin import-only, la clave se omite.
    let v2 = brief(&dir.0, "src/base19gt.py::otra19gt");
    assert!(objetivo(&v2).get("import_only").is_none(), "{v2}");
}

#[test]
fn texto_muestra_import_only_en_una_linea_y_los_usos_reales() {
    let dir = espacio19gt();
    let (code, out, err) = run(&dir.0, &["--orient", "src/base19gt.py::hoja19gt", "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("firm users: 3 (3 in production)"), "{out}");
    let real = linea_tras(&dir.0, "src/usa19gt.py", "def uso_normal19gt", "return hoja19gt(x)");
    assert!(
        out.contains(&format!(
            "← uso_normal19gt  src/usa19gt.py:{real} [product] (imported from base19gt)"
        )),
        "{out}"
    );
    assert!(out.contains("import only: solo_importa19gt src/sinuso19gt.py:2"), "{out}");
    assert!(!out.contains("← sin_uso19gt"), "{out}");
    assert!(!out.contains("← fuera19gt"), "{out}");
    assert!(!out.contains("listed above are complete"), "{out}");
}

#[test]
fn impact_excluye_el_archivo_solo_importa_en_frio_caliente_y_mcp() {
    let dir = espacio19gt();
    let v = json(&dir.0, &["--orient", "src/base19gt.py::hoja19gt", "--impact"]);
    let imp = &v["impact"][0];
    let files: Vec<&str> = imp["product_files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert!(files.contains(&"src/usa19gt.py"), "{imp}");
    assert!(!files.contains(&"src/sinuso19gt.py"), "{imp}");
    for fila in imp["product"].as_array().unwrap() {
        assert_ne!(fila["symbol"], "solo_importa19gt", "{fila}");
        assert_ne!(fila["symbol"], "sin_uso19gt", "{fila}");
    }
    // Caliente: la segunda corrida lee el caché en disco.
    let fria = |dir: &Path| -> Value {
        let (code, out, err) =
            run(dir, &["--orient", "src/base19gt.py::hoja19gt", "--impact", "--json"]);
        assert_eq!(code, 0, "{err}");
        serde_json::from_str(&out).expect("json de impact")
    };
    let _ = std::fs::remove_dir_all(dir.0.join(".mcview"));
    let a = fria(&dir.0);
    let b = fria(&dir.0);
    assert_eq!(a["impact"][0]["product_files"], b["impact"][0]["product_files"], "caliente == fría");
    assert!(
        !b["impact"][0]["product_files"].as_array().unwrap().iter().any(|f| f == "src/sinuso19gt.py"),
        "{b}"
    );
    // MCP: mismos archivos directos.
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/base19gt.py::hoja19gt", "impact": true}),
    );
    assert_eq!(p["impact"][0]["product_files"], b["impact"][0]["product_files"], "{p}");
}

#[test]
fn orient_igual_en_frio_caliente_y_mcp() {
    let dir = espacio19gt();
    let corrida = |dir: &Path| -> Value {
        let (code, out, err) = run(dir, &["--orient", "src/base19gt.py::hoja19gt", "--no-twins", "--json"]);
        assert_eq!(code, 0, "{err}");
        serde_json::from_str(&out).expect("json de orient")
    };
    let _ = std::fs::remove_dir_all(dir.0.join(".mcview"));
    let fria = corrida(&dir.0);
    let caliente = corrida(&dir.0);
    assert_eq!(fria["symbol_targets"], caliente["symbol_targets"], "caliente == fría");
    assert!(!objetivo(&caliente)["import_only"].as_array().unwrap().is_empty(), "{caliente}");
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/base19gt.py::hoja19gt", "twins": false, "full": true}),
    );
    assert_eq!(p["symbol_targets"], caliente["symbol_targets"], "MCP == CLI: {p}");
}

#[test]
fn modulo_importado_y_metodo_de_clase_importada_usan_la_linea_real() {
    let dir = espacio19gt();
    // `import pq19gt.base19gt` + `pq19gt.base19gt.f19gt(x)`.
    let v = brief(&dir.0, "src/pq19gt/base19gt.py::f19gt");
    let u = uso(&v, "uso_modulo19gt");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa_mod19gt.py", "def uso_modulo19gt", "return pq19gt.base19gt.f19gt(x)")
    );
    assert_eq!(
        u["why"],
        "pq19gt.base19gt.f19gt, pq19gt.base19gt imported from pq19gt.base19gt",
        "{u}"
    );
    // Método de una clase importada dentro de la función.
    let v = brief(&dir.0, "src/base19gt.py::metodo19gt");
    let u = uso(&v, "uso_metodo19gt");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa19gt.py", "def uso_metodo19gt", "return Caja19gt().metodo19gt(x)"),
        "{u}"
    );
    // El receptor no se conoce con la clase importada localmente:
    // es la resolución de hoy y no cambia; la línea sí es la real.
    assert_eq!(u["why"], "only definition with this name; receiver type unknown", "{u}");
    // La clase importada y construida es uso real; importarla sin
    // usarla en otra función va a import_only.
    let v = brief(&dir.0, "src/base19gt.py::Caja19gt");
    assert!(objetivo(&v)["uses"].as_array().unwrap().iter().any(|u| u["symbol"] == "uso_metodo19gt"), "{v}");
    assert!(
        importes(&v).iter().any(|u| u["symbol"] == "sin_uso_clase19gt"),
        "{v}"
    );
    // Import a nivel de clase: como hoy, fila firme con la línea del
    // import y nada en import_only.
    let clase = uso(&v, "Contenedora19gt");
    assert_eq!(
        clase["line"],
        linea_tras(&dir.0, "src/clase19gt.py", "class Contenedora19gt", "from base19gt import Caja19gt"),
        "{clase}"
    );
    assert!(!importes(&v).iter().any(|u| u["symbol"] == "Contenedora19gt"), "{v}");
}

#[test]
fn status_no_cambia_con_import_local_sin_uso() {
    let dir = espacio19gt();
    let v = brief(&dir.0, "src/base19gt.py::hoja19gt");
    assert_ne!(objetivo(&v)["state"], "DEAD_CANDIDATE", "{v}");
    let contiene = |nivel: &str| -> bool {
        let (code, out, err) = run(&dir.0, &["--status", nivel, "--json"]);
        assert_eq!(code, 0, "{err}");
        let lista: Value = serde_json::from_str(&out).expect("json de status");
        lista.to_string().contains("hoja19gt")
    };
    assert!(!contiene("DEAD_CANDIDATE"), "sigue viva, no muerta");
    assert!(
        ["ALIVE_PRODUCT", "ALIVE_NOT_PRODUCT", "ALIVE_PRODUCT_WEAK", "ALIVE_BY_NESTING"]
            .iter()
            .any(|nivel| contiene(nivel)),
        "hoja19gt no aparece en ningún nivel vivo"
    );
}

// ---------------------------------------------------------------------
// Devolución 19GT-2: reexportación que el grafo no enlaza desde la
// lectura (módulo intermedio perezoso, como el caso real), defecto 2
// y lecturas sin arista. Fixture aparte para no tocar las aserciones
// exactas de `espacio19gt`.
// ---------------------------------------------------------------------

fn espacio_re19gt() -> Dir {
    let dir = fixture("import-local-re-19gt");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"minire19gt\"\nroot = \".\"\nlanguage = \"python\"\n\n\
         [areas]\ntest = [\"tests/\"]\n\n\
         [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
         [modules]\n\"App\" = [\"src/\"]\n",
    );
    write(
        &dir,
        "src/nucleo_re19gt.py",
        "def hoja_re19gt(x):\n    return x + 1\n\n\n\
         class GestorRe19gt:\n    def __init__(self, p):\n        self.p = p\n    def metodo_re19gt(self, x):\n        return x + 3\n\n\n\
         class ErrorRe19gt(Exception):\n    pass\n",
    );
    // Reexportación perezosa (PEP 562): el grafo enlaza el `import`
    // por nombre único, pero no la lectura vía este módulo.
    write(
        &dir,
        "src/servicio_re19gt.py",
        "def __getattr__(nombre_re19gt):\n    from nucleo_re19gt import GestorRe19gt, hoja_re19gt, ErrorRe19gt\n    return {\"GestorRe19gt\": GestorRe19gt, \"hoja_re19gt\": hoja_re19gt, \"ErrorRe19gt\": ErrorRe19gt}[nombre_re19gt]\n",
    );
    write(
        &dir,
        "src/servicio_plano19gt.py",
        "from nucleo_re19gt import hoja_re19gt\n",
    );
    write(
        &dir,
        "src/usa_re19gt.py",
        "def re_llamada19gt(x):\n    from servicio_re19gt import hoja_re19gt\n    return hoja_re19gt(x)\n\n\n\
         def re_valor19gt(x):\n    from servicio_re19gt import hoja_re19gt\n    return map(hoja_re19gt, [x])\n\n\n\
         def re_alias19gt(x):\n    from servicio_re19gt import hoja_re19gt as hr19gt\n    return hr19gt(x)\n\n\n\
         def re_plano19gt(x):\n    from servicio_plano19gt import hoja_re19gt\n    return hoja_re19gt(x)\n\n\n\
         def re_sin_uso19gt(x):\n    from servicio_re19gt import hoja_re19gt\n    return x + 1\n\n\n\
         def re_except19gt(x):\n    from servicio_re19gt import ErrorRe19gt\n    try:\n        raise ErrorRe19gt()\n    except ErrorRe19gt:\n        return 0\n\n\n\
         def re_metodo19gt(x):\n    from servicio_re19gt import GestorRe19gt\n    return GestorRe19gt(x).metodo_re19gt(x)\n\n\n\
         def re_atributo19gt(x):\n    from servicio_re19gt import GestorRe19gt\n    return GestorRe19gt.metodo_re19gt\n\n\n\
         def re_sin_uso_gestor19gt(x):\n    from servicio_re19gt import GestorRe19gt\n    return x + 1\n\n\n\
         def re_anot_cadena19gt(x):\n    from servicio_re19gt import GestorRe19gt\n    y19gt: \"GestorRe19gt\" = x\n    return y19gt\n\n\n\
         def re_global_solo19gt(x):\n    global hoja_re19gt\n    from servicio_re19gt import hoja_re19gt\n    return x + 1\n\n\n\
         def re_clase_local19gt(x):\n    from servicio_re19gt import GestorRe19gt\n    class LocalRe19gt(GestorRe19gt):\n        pass\n    return LocalRe19gt\n\n\n\
         def re_clase_enlazada19gt(x):\n    from nucleo_re19gt import GestorRe19gt\n    class LocalEnlazada19gt(GestorRe19gt):\n        pass\n    return LocalEnlazada19gt\n\n\n\
         def re_fuera_enlazada19gt(x):\n    from nucleo_re19gt import hoja_re19gt\n    def dentro_enlazada19gt(y):\n        return hoja_re19gt(y)\n    return dentro_enlazada19gt\n\n\n\
         def re_fuera_suelta19gt(x):\n    from servicio_re19gt import hoja_re19gt\n    def dentro_suelta19gt(y):\n        return hoja_re19gt(y)\n    return dentro_suelta19gt\n\n\n\
         def re_fuera_anot19gt(x):\n    from servicio_re19gt import GestorRe19gt\n    def dentro_anot19gt(y: \"GestorRe19gt\"):\n        return y\n    return dentro_anot19gt\n\n\n\
         def re_decorada19gt(x):\n    from servicio_re19gt import hoja_re19gt\n    @hoja_re19gt\n    def interna_deco19gt(y):\n        return y\n    return interna_deco19gt\n\n\n\
         def re_defecto19gt(x):\n    from servicio_re19gt import hoja_re19gt\n    def interna_def19gt(y=hoja_re19gt):\n        return y\n    return interna_def19gt\n\n\n\
         def re_no_local19gt(x):\n    from servicio_re19gt import hoja_re19gt\n    def dentro_nl19gt(y):\n        nonlocal hoja_re19gt\n        return hoja_re19gt(y)\n    return dentro_nl19gt\n\n\n\
         def re_estrella19gt(x):\n    from nucleo_re19gt import *\n    return x + 1\n",
    );
    // Defecto 2: el archivo importa arriba `VistaRe19gt` con otro
    // nombre local; `VistaRe19gt.base...` no es un import.
    write(
        &dir,
        "src/ajustes_re19gt.py",
        "from otro_re19gt.modulo_ext19gt import VistaRe19gt as VistaBaseRe19gt\n\n\n\
         class VistaRe19gt(VistaBaseRe19gt):\n    base_re19gt = 1\n\n\n\
         class PanelRe19gt:\n    def busca_re19gt(self):\n        return VistaRe19gt.base_re19gt\n",
    );
    dir
}

fn entre_usos(v: &Value, simbolo: &str) -> bool {
    objetivo(v)["uses"]
        .as_array()
        .map_or(false, |us| us.iter().any(|u| u["symbol"] == simbolo))
}

#[test]
fn reexportacion_leida_sin_arista_sigue_firme_con_su_linea() {
    let dir = espacio_re19gt();
    let v = brief(&dir.0, "src/nucleo_re19gt.py::hoja_re19gt");
    // llamada, valor y alias leen el nombre (sin arista desde la
    // lectura vía el módulo perezoso): firmes, con su línea real.
    for (simbolo, funcion, aguja) in [
        ("re_llamada19gt", "def re_llamada19gt", "return hoja_re19gt(x)"),
        ("re_valor19gt", "def re_valor19gt", "return map(hoja_re19gt, [x])"),
        ("re_alias19gt", "def re_alias19gt", "return hr19gt(x)"),
    ] {
        let u = uso(&v, simbolo);
        assert_eq!(
            u["line"],
            linea_tras(&dir.0, "src/usa_re19gt.py", funcion, aguja),
            "{simbolo}: {u}"
        );
        assert!(u["text"].as_str().is_some_and(|s| s.contains(aguja.trim())), "{u}");
        assert!(
            !importes(&v).iter().any(|u| u["symbol"] == simbolo),
            "{simbolo} no debe ir a import_only: {v}"
        );
    }
    // La reexportación plana sí enlaza la lectura: prueba de hoy.
    let plano = uso(&v, "re_plano19gt");
    assert_eq!(
        plano["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def re_plano19gt", "return hoja_re19gt(x)"),
        "{plano}"
    );
    assert_eq!(plano["why"], "imported from servicio_plano19gt", "{plano}");
    // Sin lectura alguna: apartado, con la línea del import.
    assert!(
        importes(&v).iter().any(|u| {
            u["symbol"] == "re_sin_uso19gt"
                && u["line"]
                    == linea_tras(
                        &dir.0,
                        "src/usa_re19gt.py",
                        "def re_sin_uso19gt",
                        "from servicio_re19gt import hoja_re19gt"
                    )
        }),
        "{v}"
    );
    textos_son_la_linea(&dir.0, &v);
    // `global` solo también cuenta como lectura.
    let g = uso(&v, "re_global_solo19gt");
    assert_eq!(
        g["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def re_global_solo19gt", "global hoja_re19gt"),
        "{g}"
    );
}

#[test]
fn reexportacion_except_metodo_atributo_y_anotacion_cadena() {
    let dir = espacio_re19gt();
    // except: la primera lectura es el `raise`.
    let v = brief(&dir.0, "src/nucleo_re19gt.py::ErrorRe19gt");
    let u = uso(&v, "re_except19gt");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def re_except19gt", "raise ErrorRe19gt()"),
        "{u}"
    );
    let v = brief(&dir.0, "src/nucleo_re19gt.py::GestorRe19gt");
    for (simbolo, funcion, aguja) in [
        ("re_metodo19gt", "def re_metodo19gt", "return GestorRe19gt(x).metodo_re19gt(x)"),
        ("re_atributo19gt", "def re_atributo19gt", "return GestorRe19gt.metodo_re19gt"),
        ("re_anot_cadena19gt", "def re_anot_cadena19gt", "\"GestorRe19gt\""),
    ] {
        let u = uso(&v, simbolo);
        assert_eq!(
            u["line"],
            linea_tras(&dir.0, "src/usa_re19gt.py", funcion, aguja),
            "{simbolo}: {u}"
        );
        assert!(
            !importes(&v).iter().any(|u| u["symbol"] == simbolo),
            "{simbolo} no debe ir a import_only: {v}"
        );
    }
    assert!(
        importes(&v).iter().any(|u| u["symbol"] == "re_sin_uso_gestor19gt"),
        "{v}"
    );
    textos_son_la_linea(&dir.0, &v);
}

#[test]
fn anidada_enlazada_aparta_y_suelta_deja_firme_a_la_de_afuera() {
    let dir = espacio_re19gt();
    let v = brief(&dir.0, "src/nucleo_re19gt.py::hoja_re19gt");
    // Enlazada: dentro usa y fuera solo importa.
    let dentro = uso(&v, "dentro_enlazada19gt");
    assert_eq!(
        dentro["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def dentro_enlazada19gt", "return hoja_re19gt(y)"),
        "{dentro}"
    );
    assert!(
        importes(&v).iter().any(|u| u["symbol"] == "re_fuera_enlazada19gt"),
        "{v}"
    );
    // Suelta (sin arista): dentro no sale; fuera queda firme con la
    // línea de la lectura anidada. Nunca desaparecen los dos lados.
    assert!(!entre_usos(&v, "dentro_suelta19gt"), "{v}");
    let fuera = uso(&v, "re_fuera_suelta19gt");
    assert_eq!(
        fuera["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def re_fuera_suelta19gt", "return hoja_re19gt(y)"),
        "{fuera}"
    );
    // Decorador y argumento por defecto sueltos: firme la de afuera
    // con la línea de esa lectura; la interna no sale por sí sola.
    assert!(!entre_usos(&v, "interna_deco19gt"), "{v}");
    let deco = uso(&v, "re_decorada19gt");
    assert_eq!(
        deco["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def re_decorada19gt", "@hoja_re19gt"),
        "{deco}"
    );
    assert!(!entre_usos(&v, "interna_def19gt"), "{v}");
    let defto = uso(&v, "re_defecto19gt");
    assert_eq!(
        defto["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def re_defecto19gt", "def interna_def19gt"),
        "{defto}"
    );
    // nonlocal en la anidada: la lectura cuenta para la de afuera y
    // su primera línea es la del `nonlocal`.
    assert!(!entre_usos(&v, "dentro_nl19gt"), "{v}");
    let nl = uso(&v, "re_no_local19gt");
    assert_eq!(
        nl["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def re_no_local19gt", "nonlocal hoja_re19gt"),
        "{nl}"
    );
    // `import *` no se aparta a import_only.
    assert!(
        !importes(&v).iter().any(|u| u["symbol"] == "re_estrella19gt"),
        "{v}"
    );
    textos_son_la_linea(&dir.0, &v);
}

#[test]
fn clase_local_que_hereda_y_anotacion_anidada_en_cadena() {
    let dir = espacio_re19gt();
    let v = brief(&dir.0, "src/nucleo_re19gt.py::GestorRe19gt");
    // Herencia sin arista desde la base: la clase local no sale en
    // uses; la función queda firme con la línea de la clase.
    assert!(!entre_usos(&v, "LocalRe19gt"), "{v}");
    let u = uso(&v, "re_clase_local19gt");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def re_clase_local19gt", "class LocalRe19gt(GestorRe19gt)"),
        "{u}"
    );
    // Herencia enlazada: la clase sale en uses y la función que
    // importa va a import_only.
    assert!(entre_usos(&v, "LocalEnlazada19gt"), "{v}");
    assert!(
        importes(&v).iter().any(|u| u["symbol"] == "re_clase_enlazada19gt"),
        "{v}"
    );
    // Anotación en cadena dentro de una anidada sin arista: la de
    // afuera queda firme con la línea de la firma anidada.
    assert!(!entre_usos(&v, "dentro_anot19gt"), "{v}");
    let an = uso(&v, "re_fuera_anot19gt");
    assert_eq!(
        an["line"],
        linea_tras(&dir.0, "src/usa_re19gt.py", "def re_fuera_anot19gt", "def dentro_anot19gt"),
        "{an}"
    );
    textos_son_la_linea(&dir.0, &v);
}

#[test]
fn defecto2_una_linea_que_no_es_import_no_se_anota_como_import() {
    let dir = espacio_re19gt();
    let v = brief(&dir.0, "src/ajustes_re19gt.py::VistaRe19gt");
    let u = uso(&v, "busca_re19gt");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/ajustes_re19gt.py", "def busca_re19gt", "return VistaRe19gt.base_re19gt"),
        "{u}"
    );
    assert!(importes(&v).is_empty(), "{v}");
    textos_son_la_linea(&dir.0, &v);
}
