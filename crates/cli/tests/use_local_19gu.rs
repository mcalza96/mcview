//! T-RUST-19GU: un `use` dentro de una función no es un uso (Rust).
//! Si la función usa el nombre, la fila lleva la línea, el texto y el
//! motivo del primer uso real; si solo lo trae, va a `import_only`
//! fuera de `uses`/`firm_users` y de los archivos directos de
//! `--impact`. Formas del `use`: simple, con llaves, anidado, `as`,
//! `self`, dentro de un bloque interno. Usos reales: llamada, valor,
//! tipo, patrón, `Tipo::metodo`, argumento de macro. Dudas firmes
//! como hoy: glob, traits por sus métodos, `pub use`, `#[cfg]`.
//! En frío, con caché y por MCP; texto y JSON. Nombres inventados.

mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn workspace(name: &str, files: &[(&str, &str)]) -> Dir {
    let d = fixture(name);
    for (rel, text) in files {
        write(&d, rel, text);
    }
    let (code, _, err) = run(&d, &["--init"]);
    assert_eq!(code, 0, "{err}");
    d
}

const CARGO: (&str, &str) = (
    "Cargo.toml",
    "[package]\nname = \"fx19gu\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
);

fn espacio19gu() -> Dir {
    workspace(
        "use-local-19gu",
        &[
            CARGO,
            (
                "src/lib.rs",
                "pub mod base19gu;\npub mod usa19gu;\npub mod intermed19gu;\n",
            ),
            (
                "src/base19gu.rs",
                "pub fn hoja19gu(x: u8) -> u8 { x + 1 }\n\
                 pub fn otra19gu(x: u8) -> u8 { x + 2 }\n\
                 pub struct Caja19gu { pub n: u8 }\n\
                 impl Caja19gu { pub fn metodo19gu(&self) -> u8 { self.n } }\n\
                 pub enum Modo19gu { Doh19gu(u8), Plano19gu }\n\
                 pub trait Marca19gu { fn marca19gu(&self) -> u8; }\n\
                 pub struct Cosa19gu;\n\
                 impl Marca19gu for Cosa19gu { fn marca19gu(&self) -> u8 { 7 } }\n\
                 pub mod sub19gu { pub fn hoja_sub19gu(x: u8) -> u8 { x + 9 } }\n\
                 #[macro_export]\n\
                 macro_rules! doble19gu { ($e:expr) => {{ let v19gu = $e; v19gu + v19gu }} }\n",
            ),
            (
                "src/intermed19gu.rs",
                "pub use crate::base19gu::{hoja19gu, Modo19gu};\n",
            ),
            (
                "src/usa19gu.rs",
                "pub fn uso_normal19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::hoja19gu;\n    \
                 hoja19gu(x)\n\
                 }\n\n\
                 pub fn sin_uso19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::hoja19gu;\n    \
                 x + 1\n\
                 }\n\n\
                 pub fn uso_llaves19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::{hoja19gu, otra19gu};\n    \
                 hoja19gu(x) + otra19gu(x)\n\
                 }\n\n\
                 pub fn sin_uso_llaves19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::{hoja19gu, otra19gu};\n    \
                 x + 1\n\
                 }\n\n\
                 pub fn uso_anidado19gu(x: u8) -> u8 {\n    \
                 use crate::{base19gu::{hoja19gu}};\n    \
                 hoja19gu(x)\n\
                 }\n\n\
                 pub fn uso_sub19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::{sub19gu::{hoja_sub19gu}};\n    \
                 hoja_sub19gu(x)\n\
                 }\n\n\
                 pub fn uso_alias19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::hoja19gu as h19gu;\n    \
                 h19gu(x)\n\
                 }\n\n\
                 pub fn sin_uso_alias19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::hoja19gu as h19gu;\n    \
                 x + 1\n\
                 }\n\n\
                 pub fn uso_self19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::{self};\n    \
                 base19gu::hoja19gu(x)\n\
                 }\n\n\
                 pub fn sin_uso_self19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::{self};\n    \
                 x + 1\n\
                 }\n\n\
                 pub fn uso_bloque19gu(x: u8) -> u8 {\n    \
                 let y = {\n        \
                 use crate::base19gu::hoja19gu;\n        \
                 hoja19gu(x)\n    \
                 };\n    \
                 y\n\
                 }\n\n\
                 pub fn sin_uso_bloque19gu(x: u8) -> u8 {\n    \
                 let y = {\n        \
                 use crate::base19gu::hoja19gu;\n        \
                 x + 1\n    \
                 };\n    \
                 y\n\
                 }\n\n\
                 pub fn uso_valor19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::hoja19gu;\n    \
                 let f = hoja19gu;\n    \
                 f(x)\n\
                 }\n\n\
                 pub fn uso_tipo19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::Caja19gu;\n    \
                 let c: Caja19gu =\n        \
                 Caja19gu { n: x };\n    \
                 c.n\n\
                 }\n\n\
                 pub fn sin_uso_tipo19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::Caja19gu;\n    \
                 x + 1\n\
                 }\n\n\
                 pub fn fabrica_modo19gu(x: u8) -> crate::base19gu::Modo19gu {\n    \
                 crate::base19gu::Modo19gu::Doh19gu(x)\n\
                 }\n\n\
                 pub fn uso_patron19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::Modo19gu;\n    \
                 match fabrica_modo19gu(x) { Modo19gu::Doh19gu(v) => v, Modo19gu::Plano19gu => 0 }\n\
                 }\n\n\
                 pub fn uso_patron_var19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::Modo19gu::Doh19gu;\n    \
                 match crate::base19gu::Modo19gu::Doh19gu(x) { Doh19gu(v) => v, _ => 0 }\n\
                 }\n\n\
                 pub fn uso_calificado19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::Caja19gu;\n    \
                 Caja19gu::metodo19gu(&Caja19gu { n: x })\n\
                 }\n\n\
                 pub fn uso_macro19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::hoja19gu;\n    \
                 let v = vec![hoja19gu];\n    \
                 v[0](x)\n\
                 }\n\n\
                 pub fn fuera19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::hoja19gu;\n    \
                 fn dentro19gu(y: u8) -> u8 { hoja19gu(y) }\n    \
                 dentro19gu(x)\n\
                 }\n\n\
                 pub fn uso_reexp19gu(x: u8) -> u8 {\n    \
                 use crate::intermed19gu::hoja19gu;\n    \
                 hoja19gu(x)\n\
                 }\n\n\
                 pub fn sin_uso_reexp19gu(x: u8) -> u8 {\n    \
                 use crate::intermed19gu::hoja19gu;\n    \
                 x + 1\n\
                 }\n\n\
                 pub fn fuera_reexp19gu(x: u8) -> u8 {\n    \
                 use crate::intermed19gu::hoja19gu;\n    \
                 fn dentro_reexp19gu(y: u8) -> u8 { hoja19gu(y) }\n    \
                 dentro_reexp19gu(x)\n\
                 }\n\n\
                 pub fn sombrea19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::hoja19gu;\n    \
                 let hoja19gu = |y: u8| y + 5;\n    \
                 hoja19gu(x)\n\
                 }\n\n\
                 pub fn uso_trait_metodo19gu(c: &crate::base19gu::Cosa19gu) -> u8 {\n    \
                 use crate::base19gu::Marca19gu;\n    \
                 c.marca19gu()\n\
                 }\n\n\
                 pub fn sin_uso_trait19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::Marca19gu;\n    \
                 x + 1\n\
                 }\n\n\
                 pub fn uso_trait_anon19gu(c: &crate::base19gu::Cosa19gu) -> u8 {\n    \
                 use crate::base19gu::Marca19gu as _;\n    \
                 c.marca19gu()\n\
                 }\n\n\
                 pub fn fuera_cota19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::Marca19gu;\n    \
                 fn dentro_cota19gu<T: Marca19gu>() -> u8 { 3 }\n    \
                 dentro_cota19gu::<crate::base19gu::Cosa19gu>() + x\n\
                 }\n\n\
                 pub fn uso_glob19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::*;\n    \
                 hoja19gu(x)\n\
                 }\n\n\
                 pub fn sin_uso_glob19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::*;\n    \
                 x + 1\n\
                 }\n\n\
                 pub fn uso_cfg19gu(x: u8) -> u8 {\n    \
                 #[cfg(any())]\n    \
                 use crate::base19gu::hoja19gu;\n    \
                 x + 1\n\
                 }\n\n\
                 pub fn uso_macro_calificado19gu(x: u8) -> u8 {\n    \
                 use crate::base19gu::Modo19gu;\n    \
                 let v = vec![Modo19gu::Plano19gu];\n    \
                 x + v.len() as u8\n\
                 }\n\n\
                 pub fn uso_macro_inv19gu(x: u8) -> u8 {\n    \
                 use crate::doble19gu;\n    \
                 doble19gu!(x)\n\
                 }\n\n\
                 pub fn sin_uso_macro_inv19gu(x: u8) -> u8 {\n    \
                 use crate::doble19gu;\n    \
                 x + 1\n\
                 }\n",
            ),
            (
                "src/arriba19gu.rs",
                // Archivo sin declarar en lib.rs igual cuenta como hoy;
                // se declara aparte abajo si hace falta. Este archivo
                // solo prueba el `use` a nivel de archivo.
                "use crate::base19gu::hoja19gu;\n\
                 pub fn uso_arriba19gu(x: u8) -> u8 { hoja19gu(x) }\n",
            ),
        ],
    )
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

fn entre_usos(v: &Value, simbolo: &str) -> bool {
    objetivo(v)["uses"]
        .as_array()
        .map_or(false, |us| us.iter().any(|u| u["symbol"] == simbolo))
}

fn importes<'v>(v: &'v Value) -> &'v [Value] {
    objetivo(v)["import_only"]
        .as_array()
        .map_or(&[], Vec::as_slice)
}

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

fn es_importe(v: &Value, simbolo: &str, archivo: &str, inicio: &str, aguja: &str, dir: &Path) -> bool {
    importes(v).iter().any(|u| {
        u["symbol"] == simbolo
            && u["file"] == archivo
            && u["line"] == linea_tras(dir, archivo, inicio, aguja)
    })
}

#[test]
fn con_uso_muestra_el_real_y_sin_uso_va_apartado() {
    let dir = espacio19gu();
    let v = brief(&dir.0, "src/base19gu.rs::hoja19gu");
    for (simbolo, funcion, aguja) in [
        ("uso_normal19gu", "pub fn uso_normal19gu", "hoja19gu(x)"),
        ("uso_llaves19gu", "pub fn uso_llaves19gu", "hoja19gu(x) + otra19gu(x)"),
        ("uso_anidado19gu", "pub fn uso_anidado19gu", "hoja19gu(x)"),
        ("uso_alias19gu", "pub fn uso_alias19gu", "h19gu(x)"),
        ("uso_self19gu", "pub fn uso_self19gu", "base19gu::hoja19gu(x)"),
        ("uso_bloque19gu", "pub fn uso_bloque19gu", "hoja19gu(x)"),
        ("uso_valor19gu", "pub fn uso_valor19gu", "let f = hoja19gu;"),
        ("uso_macro19gu", "pub fn uso_macro19gu", "vec![hoja19gu]"),
        ("dentro19gu", "fn dentro19gu", "hoja19gu(y)"),
        ("uso_reexp19gu", "pub fn uso_reexp19gu", "hoja19gu(x)"),
        ("uso_glob19gu", "pub fn uso_glob19gu", "hoja19gu(x)"),
    ] {
        let u = uso(&v, simbolo);
        assert_eq!(
            u["line"],
            linea_tras(&dir.0, "src/usa19gu.rs", funcion, aguja),
            "{simbolo}: {u}"
        );
        assert!(
            u["text"].as_str().is_some_and(|s| s.contains(aguja.trim())),
            "{simbolo}: {u}"
        );
        assert!(
            !importes(&v).iter().any(|u| u["symbol"] == simbolo),
            "{simbolo} no debe ir a import_only: {v}"
        );
    }
    // Sin lectura: apartados con la línea del `use`, nunca firmes.
    for (simbolo, funcion) in [
        ("sin_uso19gu", "pub fn sin_uso19gu"),
        ("sin_uso_llaves19gu", "pub fn sin_uso_llaves19gu"),
        ("sin_uso_alias19gu", "pub fn sin_uso_alias19gu"),
        ("sin_uso_bloque19gu", "pub fn sin_uso_bloque19gu"),
        ("sin_uso_reexp19gu", "pub fn sin_uso_reexp19gu"),
        ("sombrea19gu", "pub fn sombrea19gu"),
        ("fuera19gu", "pub fn fuera19gu"),
    ] {
        assert!(!entre_usos(&v, simbolo), "{simbolo} no debe ser firme: {v}");
        assert!(
            es_importe(&v, simbolo, "src/usa19gu.rs", funcion, "use crate::", &dir.0),
            "{simbolo} debe ir a import_only con su `use`: {v}"
        );
    }
    // El `self` sin uso no crea uso firme de la función hoja.
    assert!(!entre_usos(&v, "sin_uso_self19gu"), "{v}");
    assert!(!importes(&v).iter().any(|u| u["symbol"] == "sin_uso_self19gu"), "{v}");
    // Glob sin uso: como hoy, ni firme ni apartado.
    assert!(!importes(&v).iter().any(|u| u["symbol"] == "sin_uso_glob19gu"), "{v}");
    // `#[cfg]`: firme como hoy, con la línea del `use`.
    let cfg_u = uso(&v, "uso_cfg19gu");
    assert_eq!(
        cfg_u["line"],
        linea_tras(&dir.0, "src/usa19gu.rs", "pub fn uso_cfg19gu", "use crate::base19gu::hoja19gu;"),
        "{cfg_u}"
    );
    assert!(!importes(&v).iter().any(|u| u["symbol"] == "uso_cfg19gu"), "{v}");
    // La macro invocada tras traerla: firme con la línea de la
    // invocación; sin invocarla, a `import_only`.
    let vm = brief(&dir.0, "src/base19gu.rs::doble19gu");
    let u = uso(&vm, "uso_macro_inv19gu");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa19gu.rs", "pub fn uso_macro_inv19gu", "doble19gu!(x)"),
        "{u}"
    );
    assert!(!entre_usos(&vm, "sin_uso_macro_inv19gu"), "{vm}");
    assert!(
        es_importe(&vm, "sin_uso_macro_inv19gu", "src/usa19gu.rs", "pub fn sin_uso_macro_inv19gu", "use crate::doble19gu;", &dir.0),
        "{vm}"
    );
    // La otra función de las llaves también import_only en su ficha.
    let v2 = brief(&dir.0, "src/base19gu.rs::otra19gu");
    assert!(entre_usos(&v2, "uso_llaves19gu"), "{v2}");
    assert!(importes(&v2).iter().any(|u| u["symbol"] == "sin_uso_llaves19gu"), "{v2}");
    textos_son_la_linea(&dir.0, &v);
}

#[test]
fn tipo_patron_calificado_y_sub_anidado() {
    let dir = espacio19gu();
    // Tipo: la primera lectura es la anotación.
    let v = brief(&dir.0, "src/base19gu.rs::Caja19gu");
    let u = uso(&v, "uso_tipo19gu");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa19gu.rs", "pub fn uso_tipo19gu", "let c: Caja19gu ="),
        "{u}"
    );
    let u = uso(&v, "uso_calificado19gu");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa19gu.rs", "pub fn uso_calificado19gu", "Caja19gu::metodo19gu"),
        "{u}"
    );
    assert!(!entre_usos(&v, "sin_uso_tipo19gu"), "{v}");
    assert!(
        es_importe(&v, "sin_uso_tipo19gu", "src/usa19gu.rs", "pub fn sin_uso_tipo19gu", "use crate::", &dir.0),
        "{v}"
    );
    let v = brief(&dir.0, "src/base19gu.rs::metodo19gu");
    let u = uso(&v, "uso_calificado19gu");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa19gu.rs", "pub fn uso_calificado19gu", "Caja19gu::metodo19gu"),
        "{u}"
    );
    // Patrón con el enum importado y con la variante importada
    // (construida con su ruta: la arista de hoy al enum).
    let v = brief(&dir.0, "src/base19gu.rs::Modo19gu");
    for (simbolo, aguja) in [
        ("uso_patron19gu", "match fabrica_modo19gu(x)"),
        ("uso_patron_var19gu", "match crate::base19gu::Modo19gu::Doh19gu(x)"),
        ("uso_macro_calificado19gu", "vec![Modo19gu::Plano19gu]"),
    ] {
        let u = uso(&v, simbolo);
        assert_eq!(
            u["line"],
            linea_tras(&dir.0, "src/usa19gu.rs", &format!("pub fn {simbolo}"), aguja),
            "{simbolo}: {u}"
        );
    }
    // Sub anidado con llaves.
    let v = brief(&dir.0, "src/base19gu.rs::hoja_sub19gu");
    let u = uso(&v, "uso_sub19gu");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa19gu.rs", "pub fn uso_sub19gu", "hoja_sub19gu(x)"),
        "{u}"
    );
    textos_son_la_linea(&dir.0, &v);
}

#[test]
fn trait_por_metodo_queda_firme_y_sin_metodo_va_apartado() {
    let dir = espacio19gu();
    let v = brief(&dir.0, "src/base19gu.rs::Marca19gu");
    // El trait se usa por su método, sin nombrarlo: firme como hoy.
    assert!(entre_usos(&v, "uso_trait_metodo19gu"), "{v}");
    // Traído anónimo (`as _`): tampoco se lee nunca; firme como hoy.
    assert!(entre_usos(&v, "uso_trait_anon19gu"), "{v}");
    assert!(!importes(&v).iter().any(|u| u["symbol"] == "uso_trait_anon19gu"), "{v}");
    assert!(!entre_usos(&v, "sin_uso_trait19gu"), "{v}");
    assert!(
        es_importe(&v, "sin_uso_trait19gu", "src/usa19gu.rs", "pub fn sin_uso_trait19gu", "use crate::", &dir.0),
        "{v}"
    );
    // Cota en una función anidada: la interna es el uso firme (la
    // cota deja sitio con dueño la anidada) y la de afuera, que solo
    // importa, va a `import_only`.
    let u = uso(&v, "dentro_cota19gu");
    assert_eq!(
        u["line"],
        linea_tras(&dir.0, "src/usa19gu.rs", "fn dentro_cota19gu", "fn dentro_cota19gu<T: Marca19gu>"),
        "{u}"
    );
    assert!(!entre_usos(&v, "fuera_cota19gu"), "{v}");
    assert!(
        es_importe(&v, "fuera_cota19gu", "src/usa19gu.rs", "pub fn fuera_cota19gu", "use crate::", &dir.0),
        "{v}"
    );
}

#[test]
fn anidada_reexportada_no_duplica_el_uso() {
    let dir = espacio19gu();
    let v = brief(&dir.0, "src/base19gu.rs::hoja19gu");
    // Enlazada por el reexporte: la interna cuenta y la de afuera va
    // aparte, o nadie desaparece (nunca los dos ni ninguno).
    let dentro_firme = entre_usos(&v, "dentro_reexp19gu");
    let fuera_importe = importes(&v).iter().any(|u| u["symbol"] == "fuera_reexp19gu");
    let fuera_firme = entre_usos(&v, "fuera_reexp19gu");
    assert!(dentro_firme ^ fuera_firme, "uno de los dos lados: {v}");
    assert_eq!(fuera_importe, !fuera_firme, "{v}");
    if fuera_firme {
        let u = uso(&v, "fuera_reexp19gu");
        assert_eq!(
            u["line"],
            linea_tras(&dir.0, "src/usa19gu.rs", "fn dentro_reexp19gu", "hoja19gu(y)"),
            "{u}"
        );
    }
}

#[test]
fn texto_y_status_no_cambian_por_el_import_local() {
    let dir = espacio19gu();
    let (code, out, err) = run(&dir.0, &["--orient", "src/base19gu.rs::hoja19gu", "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("import only:"), "{out}");
    assert!(!out.contains("← sin_uso19gu"), "{out}");
    assert!(!out.contains("← fuera19gu"), "{out}");
    let real = linea_tras(&dir.0, "src/usa19gu.rs", "pub fn uso_normal19gu", "hoja19gu(x)");
    assert!(out.contains(&format!("src/usa19gu.rs:{real}")), "{out}");
    // La arista del grafo se conserva: hoja sigue viva por usos reales.
    let v = brief(&dir.0, "src/base19gu.rs::hoja19gu");
    assert_ne!(objetivo(&v)["state"], "DEAD_CANDIDATE", "{v}");
}

#[test]
fn impact_excluye_solo_importa_en_frio_caliente_y_mcp() {
    let dir = espacio19gu();
    // Archivo propio con una función que solo importa y usa en otra
    // ya cubierto por usa19gu.rs; el directo de impact sale de los
    // firmes: sin_uso19gu no debe aparecer como fila.
    let v = json(&dir.0, &["--orient", "src/base19gu.rs::hoja19gu", "--impact"]);
    let imp = &v["impact"][0];
    for fila in imp["product"].as_array().unwrap() {
        assert_ne!(fila["symbol"], "sin_uso19gu", "{fila}");
        assert_ne!(fila["symbol"], "fuera19gu", "{fila}");
    }
    assert!(
        imp["product_files"].as_array().unwrap().iter().any(|f| f == "src/usa19gu.rs"),
        "{imp}"
    );
    let fria = |dir: &Path| -> Value {
        let (code, out, err) =
            run(dir, &["--orient", "src/base19gu.rs::hoja19gu", "--impact", "--json"]);
        assert_eq!(code, 0, "{err}");
        serde_json::from_str(&out).expect("json de impact")
    };
    let _ = std::fs::remove_dir_all(dir.0.join(".mcview"));
    let a = fria(&dir.0);
    let b = fria(&dir.0);
    assert_eq!(a["impact"][0]["product_files"], b["impact"][0]["product_files"], "caliente == fría");
    let p = mcp(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/base19gu.rs::hoja19gu", "impact": true}),
    );
    assert_eq!(p["impact"][0]["product_files"], b["impact"][0]["product_files"], "{p}");
}

#[test]
fn orient_igual_en_frio_caliente_y_mcp() {
    let dir = espacio19gu();
    let corrida = |dir: &Path| -> Value {
        let (code, out, err) = run(dir, &["--orient", "src/base19gu.rs::hoja19gu", "--no-twins", "--json"]);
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
        json!({"target": "src/base19gu.rs::hoja19gu", "twins": false, "full": true}),
    );
    assert_eq!(p["symbol_targets"], caliente["symbol_targets"], "MCP == CLI: {p}");
    // `--calls` sigue listando la llamada real, sin la línea del `use`.
    let (code, out, err) = run(&dir.0, &["--calls", "uso_normal19gu"]);
    assert_eq!(code, 0, "{err}");
    let real = linea_tras(&dir.0, "src/usa19gu.rs", "pub fn uso_normal19gu", "hoja19gu(x)");
    assert!(out.contains(&format!("{real}: hoja19gu")), "{out}");
}
