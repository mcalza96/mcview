//! T-RUST-19GE: (A) un constructor llamado a nivel de módulo (o en el
//! cuerpo de una clase) cuenta como uso firme del `__init__` propio o
//! heredado, atribuido al archivo y la línea; usar la clase sin llamarla
//! no cuenta. (B) Una función anidada en otra nunca es destino firme de
//! `x.m()`, y un método del proyecto no lo es por nombre único cuando `x`
//! viene de un paquete de fuera (import o llamada a algo de ese paquete).
//! Con `x` parámetro sin tipo no cambia nada, y `self`/`cls`/tipo
//! conocido/módulo o clase importada del proyecto siguen firmes.
//! Nombres inventados; lo que deja de ser firme queda `by-name-only`.

mod common;
use common::*;
use std::collections::BTreeSet;
use std::path::Path;

fn proyecto(nombre: &str, files: &[(&str, &str)]) -> Dir {
    let dir = fixture(&format!("ctor19ge-{nombre}"));
    for (path, body) in files {
        write(&dir, path, body);
    }
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    dir
}

fn objetivo(ruta: &str, contenido: &str, aguja: &str) -> String {
    objetivo_n(ruta, contenido, aguja, 1)
}

fn objetivo_n(ruta: &str, contenido: &str, aguja: &str, n: usize) -> String {
    let linea = contenido
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(aguja))
        .nth(n - 1)
        .unwrap_or_else(|| panic!("{aguja} (#{n}) no está en {ruta}"))
        .0
        + 1;
    format!("{ruta}:{linea}")
}

/// `(strong, resolution, targets)` de la fila `--calls` de `metodo`.
fn llamada(dir: &Path, llamador: &str, metodo: &str) -> (bool, String, Vec<String>) {
    let answer = json(dir, &["--calls", llamador]);
    let fila = answer["calls"]
        .as_array()
        .expect("calls")
        .iter()
        .find(|c| c["name"].as_str() == Some(metodo))
        .unwrap_or_else(|| panic!("sin fila {metodo} en {llamador}: {answer}"));
    (
        fila["strong"].as_bool().unwrap_or(false),
        fila["resolution"].as_str().unwrap_or("").to_owned(),
        fila["targets"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|t| t.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    )
}

/// Símbolos que usan con certeza a `target`.
fn quien(dir: &Path, target: &str) -> BTreeSet<String> {
    let answer = json(dir, &["--orient", target, "--no-twins"]);
    answer["symbol_targets"][0]["uses"]
        .as_array()
        .expect("uses")
        .iter()
        .map(|u| u["symbol"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// Usos firmes a nivel de módulo de `target`: `(file, line, why)`.
fn usos_modulo(dir: &Path, target: &str) -> Vec<(String, u32, String)> {
    let answer = json(dir, &["--orient", target, "--no-twins"]);
    answer["symbol_targets"][0]["uses"]
        .as_array()
        .expect("uses")
        .iter()
        .filter(|u| u["symbol"].as_str() == Some(""))
        .map(|u| {
            (
                u["file"].as_str().unwrap_or("").to_owned(),
                u["line"].as_u64().unwrap_or(0) as u32,
                u["why"].as_str().unwrap_or("").to_owned(),
            )
        })
        .collect()
}

/// Símbolos con uso ambiguo (duda visible) de `target`.
fn ambiguos(dir: &Path, target: &str) -> BTreeSet<String> {
    let answer = json(dir, &["--orient", target, "--no-twins"]);
    answer["symbol_targets"][0]["ambiguous_uses"]
        .as_array()
        .expect("ambiguous_uses")
        .iter()
        .map(|u| u["symbol"].as_str().unwrap_or("").to_owned())
        .collect()
}

const CONF_TEJO: &str = r#"class ConfigTejo:
    def __init__(self):
        pass

class HijaTejo(ConfigTejo):
    pass
"#;

#[test]
fn constructor_nivel_modulo_cuenta_propio_y_heredado() {
    let app = r#"from conf_tejo import ConfigTejo

plataforma_tejo = ConfigTejo()
"#;
    let otra = r#"from conf_tejo import HijaTejo

hija_tejo = HijaTejo()
"#;
    let dir = proyecto(
        "modulo",
        &[
            ("src/conf_tejo.py", CONF_TEJO),
            ("src/app.py", app),
            ("src/otra.py", otra),
        ],
    );
    let base = objetivo("src/conf_tejo.py", CONF_TEJO, "def __init__");
    let usos = usos_modulo(&dir, &base);
    let linea_base = app.lines().position(|l| l.contains("plataforma_tejo =")).unwrap() as u32 + 1;
    let linea_hija = otra.lines().position(|l| l.contains("hija_tejo =")).unwrap() as u32 + 1;
    assert!(
        usos.iter().any(|(f, l, w)| f == "src/app.py" && *l == linea_base && w.contains("constructs ConfigTejo")),
        "base: {usos:?} (línea {linea_base})"
    );
    assert!(
        usos.iter().any(|(f, l, w)| f == "src/otra.py" && *l == linea_hija && w.contains("constructs HijaTejo")),
        "heredado: {usos:?} (línea {linea_hija})"
    );
    // --impact ve el mismo archivo como alcanzado en firme.
    let impacto = json(&dir, &["--orient", &base, "--impact"]);
    let archivos: Vec<&str> = impacto["impact"][0]["product_files"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
        .unwrap_or_default();
    assert!(archivos.contains(&"src/app.py"), "impact: {archivos:?}");
}

#[test]
fn constructor_en_cuerpo_de_clase_y_en_funcion_siguen_firmes() {
    let app = r#"from conf_tejo import ConfigTejo

def fabrica_tejo():
    return ConfigTejo()

class ContenedorTejo:
    pieza = ConfigTejo()
"#;
    let dir = proyecto("clase", &[("src/conf_tejo.py", CONF_TEJO), ("src/app.py", app)]);
    let base = objetivo("src/conf_tejo.py", CONF_TEJO, "def __init__");
    let firmes = quien(&dir, &base);
    assert!(firmes.contains("fabrica_tejo"), "función: {firmes:?}");
    assert!(firmes.contains("ContenedorTejo"), "clase: {firmes:?}");
}

#[test]
fn usar_clase_sin_llamarla_no_cuenta() {
    let app = r#"from conf_tejo import ConfigTejo

alias_tejo = ConfigTejo

def solo_referencia():
    return ConfigTejo
"#;
    let dir = proyecto("sin-llamar", &[("src/conf_tejo.py", CONF_TEJO), ("src/app.py", app)]);
    let base = objetivo("src/conf_tejo.py", CONF_TEJO, "def __init__");
    let usos = usos_modulo(&dir, &base);
    assert!(usos.is_empty(), "módulo sin llamada: {usos:?}");
    let firmes = quien(&dir, &base);
    assert!(!firmes.contains("solo_referencia"), "referencia: {firmes:?}");
}

const ANIDADAS_TEJO: &str = r#"def envoltorio_tejo():
    def lee_anidada_tejo():
        return 9
    return lee_anidada_tejo()
"#;

#[test]
fn anidada_por_punto_nunca_firme_pero_pelada_si() {
    let app = r#"from paquete_inventado_tejo import fabrica_tejo

def por_parametro(x):
    return x.lee_anidada_tejo()

def por_cadena(u):
    return fabrica_tejo(u).lee_anidada_tejo()

def por_asignada(u):
    r = fabrica_tejo(u)
    return r.lee_anidada_tejo()
"#;
    let dir = proyecto(
        "anidada",
        &[("src/anidadas.py", ANIDADAS_TEJO), ("src/app.py", app)],
    );
    let destino = objetivo("src/anidadas.py", ANIDADAS_TEJO, "def lee_anidada_tejo");
    for llamador in ["por_parametro", "por_cadena", "por_asignada"] {
        let (strong, resolution, targets) = llamada(&dir, llamador, "lee_anidada_tejo");
        assert!(!strong, "{llamador}: {targets:?}");
        assert_eq!(resolution, "by-name-only", "{llamador}: {targets:?}");
        assert!(
            targets.iter().any(|t| t.contains("lee_anidada_tejo")),
            "{llamador}: la duda sigue visible: {targets:?}"
        );
        assert!(
            ambiguos(&dir, &destino).contains(llamador),
            "{llamador} en ambiguos"
        );
    }
    // El uso pelado dentro del mismo cuerpo sí es firme (no hay punto).
    let (strong, _, targets) = llamada(&dir, "envoltorio_tejo", "lee_anidada_tejo");
    assert!(strong, "pelada: {targets:?}");
    assert!(targets.iter().any(|t| t.contains("lee_anidada_tejo")), "{targets:?}");
}

const DEFS_TEJO: &str = r#"class UnicoTejo:
    def lee_asig_tejo(self):
        return 1
    def lee_with_tejo(self):
        return 1
    def lee_for_tejo(self):
        return 1
    def lee_cadena_tejo(self):
        return 1
    def lee_atrib_tejo(self):
        return 1
    def lee_param_tejo(self):
        return 1
    def lee_propia_tejo(self):
        return 1
    def lee_local_tejo(self):
        return 1
    def lee_passthrough_tejo(self):
        return 1

def libre_modulo_tejo(x):
    return x
"#;

const FABRICA_PROPIA_TEJO: &str = r#"def fabrica_propia_tejo():
    return None
"#;

#[test]
fn metodo_con_receptor_externo_no_firme_y_queda_duda() {
    let app = r#"from paquete_inventado_tejo import fabrica_tejo
import paquete_inventado2_tejo as afuera_tejo

def por_asignada(u):
    r = fabrica_tejo(u)
    return r.lee_asig_tejo()

def por_with(u):
    with fabrica_tejo(u) as f:
        return f.lee_with_tejo()

def por_for():
    for x in fabrica_tejo():
        return x.lee_for_tejo()
    return None

def por_cadena(u):
    return fabrica_tejo(u).lee_cadena_tejo()

def por_atributo(u):
    x = afuera_tejo.cosa_tejo
    return x.lee_atrib_tejo()
"#;
    let dir = proyecto("externo", &[("src/defs.py", DEFS_TEJO), ("src/app.py", app)]);
    for (llamador, metodo) in [
        ("por_asignada", "lee_asig_tejo"),
        ("por_with", "lee_with_tejo"),
        ("por_for", "lee_for_tejo"),
        ("por_cadena", "lee_cadena_tejo"),
        ("por_atributo", "lee_atrib_tejo"),
    ] {
        let (strong, resolution, targets) = llamada(&dir, llamador, metodo);
        assert!(!strong, "{llamador} ({metodo}): {targets:?}");
        assert_eq!(resolution, "by-name-only", "{llamador} ({metodo})");
        assert!(
            targets.iter().any(|t| t.contains(metodo)),
            "{llamador}: la duda sigue visible: {targets:?}"
        );
        let destino = objetivo("src/defs.py", DEFS_TEJO, &format!("def {metodo}"));
        assert!(!quien(&dir, &destino).contains(llamador), "{llamador} firme");
        assert!(
            ambiguos(&dir, &destino).contains(llamador),
            "{llamador} en ambiguos de {metodo}"
        );
    }
}

#[test]
fn receptor_sin_dato_y_de_proyecto_siguen_firmes() {
    let app = r#"import defs
from fabrica_propia_tejo import fabrica_propia_tejo
from defs import UnicoTejo

def por_parametro(r):
    return r.lee_param_tejo()

def por_llamada_propia_importada():
    r = fabrica_propia_tejo()
    return r.lee_propia_tejo()

def fabrica_local_tejo():
    return None

def por_llamada_local():
    r = fabrica_local_tejo()
    return r.lee_local_tejo()

def por_modulo_propio(x):
    return defs.libre_modulo_tejo(x)

def por_clase_propia():
    return UnicoTejo.lee_param_tejo()
"#;
    let dir = proyecto(
        "firmes",
        &[
            ("src/defs.py", DEFS_TEJO),
            ("src/fabrica_propia_tejo.py", FABRICA_PROPIA_TEJO),
            ("src/app.py", app),
        ],
    );
    // B3: parámetro sin tipo ni anotación — sin cambio.
    let (strong, _, targets) = llamada(&dir, "por_parametro", "lee_param_tejo");
    assert!(strong, "parámetro: {targets:?}");
    // Llamada a función del proyecto (importada o local): no es externa.
    let (strong, _, targets) = llamada(&dir, "por_llamada_propia_importada", "lee_propia_tejo");
    assert!(strong, "propia importada: {targets:?}");
    let (strong, _, targets) = llamada(&dir, "por_llamada_local", "lee_local_tejo");
    assert!(strong, "propia local: {targets:?}");
    // B5: módulo propio y clase importada del proyecto.
    let (strong, _, targets) = llamada(&dir, "por_modulo_propio", "libre_modulo_tejo");
    assert!(strong, "módulo propio: {targets:?}");
    let (strong, _, targets) = llamada(&dir, "por_clase_propia", "lee_param_tejo");
    assert!(strong, "clase propia: {targets:?}");
}

#[test]
fn passthrough_de_iterables_no_debilita() {
    // `takewhile`/`reversed` devuelven elementos de su argumento: el
    // receptor no viene del módulo que los define.
    let app = r#"from itertools import takewhile

def items_proyecto_tejo():
    return []

def por_takewhile():
    for x in takewhile(lambda v: True, items_proyecto_tejo()):
        return x.lee_passthrough_tejo()
    return None

def por_reversed():
    for x in reversed(items_proyecto_tejo()):
        return x.lee_passthrough_tejo()
    return None
"#;
    let dir = proyecto("passthrough", &[("src/defs.py", DEFS_TEJO), ("src/app.py", app)]);
    for llamador in ["por_takewhile", "por_reversed"] {
        let (strong, _, targets) = llamada(&dir, llamador, "lee_passthrough_tejo");
        assert!(strong, "{llamador}: {targets:?}");
    }
}

#[test]
fn self_cls_y_anotacion_siguen_firmes() {
    let app = r#"class DuenoTejo:
    def lee_self_tejo(self):
        return 1
    def propio_self(self):
        return self.lee_self_tejo()
    def lee_cls_tejo(self):
        return 2
    @classmethod
    def propio_cls(cls):
        return cls.lee_cls_tejo()
    def lee_anot_tejo(self):
        return 3

def por_anotacion(x: DuenoTejo):
    return x.lee_anot_tejo()
"#;
    let dir = proyecto("conocidos", &[("src/app.py", app)]);
    for (llamador, metodo) in [
        ("propio_self", "lee_self_tejo"),
        ("propio_cls", "lee_cls_tejo"),
        ("por_anotacion", "lee_anot_tejo"),
    ] {
        let (strong, _, targets) = llamada(&dir, llamador, metodo);
        assert!(strong, "{llamador} ({metodo}): {targets:?}");
        let destino = objetivo("src/app.py", app, &format!("def {metodo}"));
        assert!(quien(&dir, &destino).contains(llamador), "{llamador} firme");
    }
}
