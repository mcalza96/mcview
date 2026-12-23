//! T-RUST-19EP: un método de la biblioteca estándar llamado sobre un
//! receptor cuyo tipo no es del proyecto (`String`, `&HashSet`) no crea
//! arista —ni firme ni débil— a un método propio homónimo, aunque el
//! nombre tenga una sola definición en el repo. El receptor sí tipado
//! como tipo propio conserva su arista firme aunque el método se llame
//! `as_bytes` o `contains`.

mod common;
use common::*;

use mcview_facts::{FileFacts, RefSite};
use mcview_graph::{build, Graph};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Dos crates del workspace sin dependencia declarada entre ellos
/// (`aa` define el método propio, `bb` llama): el grafo se construye
/// con el `RsCtx` real, que lee los `Cargo.toml` del disco.
fn construir(nombre: &str, a_src: &str, b_src: &str) -> Graph {
    let root = std::env::temp_dir().join(format!("mcview-19ep-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut map: BTreeMap<String, FileFacts> = BTreeMap::new();
    for (dir, src) in [("aa", a_src), ("bb", b_src)] {
        let src_dir = root.join("crates").join(dir).join("src");
        std::fs::create_dir_all(&src_dir).expect("fixture src/");
        std::fs::write(
            root.join("crates").join(dir).join("Cargo.toml"),
            format!("[package]\nname = \"{dir}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        )
        .expect("Cargo.toml fixture");
        std::fs::write(src_dir.join("lib.rs"), src).expect("lib.rs fixture");
        let rel = format!("crates/{dir}/src/lib.rs");
        map.insert(rel.clone(), hechos_rust(&rel, src));
    }
    let mut cfg = config(Vec::new());
    cfg.language = "rust".to_owned();
    cfg.root = root.clone();
    let g = build(&map, &cfg);
    let _ = std::fs::remove_dir_all(&root);
    g
}

/// Un solo crate (`aa`) con varios archivos en disco: el alias de tipo
/// puede vivir en `tipos.rs` y usarse desde `uso.rs`, como en el ticket.
fn construir_un_crate(nombre: &str, ficheros: &[(&str, &str)]) -> Graph {
    let root = std::env::temp_dir().join(format!("mcview-19ep-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let crate_dir = root.join("crates").join("aa");
    std::fs::create_dir_all(crate_dir.join("src")).expect("fixture src/");
    std::fs::write(
        crate_dir.join("Cargo.toml"),
        "[package]\nname = \"aa\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("Cargo.toml fixture");
    let mut map: BTreeMap<String, FileFacts> = BTreeMap::new();
    for (rel, src) in ficheros {
        let ruta = root.join(rel);
        if let Some(padre) = ruta.parent() {
            std::fs::create_dir_all(padre).expect("fixture carpeta/");
        }
        std::fs::write(&ruta, src).expect("fixture archivo");
        map.insert(rel.to_string(), hechos_rust(rel, src));
    }
    let mut cfg = config(Vec::new());
    cfg.language = "rust".to_owned();
    cfg.root = root.clone();
    let g = build(&map, &cfg);
    let _ = std::fs::remove_dir_all(&root);
    g
}

fn id_de(g: &Graph, archivo: &str, nombre: &str) -> String {
    let encontrados: Vec<&String> = g
        .symbols
        .keys()
        .filter(|id| id.starts_with(archivo) && id.ends_with(&format!(":{nombre}")))
        .collect();
    assert_eq!(
        encontrados.len(),
        1,
        "un solo símbolo {nombre} en {archivo}: {encontrados:?}"
    );
    encontrados[0].clone()
}

fn fuertes(g: &Graph, origen: &str) -> Vec<String> {
    g.strong_edges
        .get(origen)
        .map(|s| s.iter().cloned().collect())
        .unwrap_or_default()
}

fn todas(g: &Graph, origen: &str) -> Vec<String> {
    g.edges
        .get(origen)
        .map(|s| s.iter().cloned().collect())
        .unwrap_or_default()
}

const A_BOLSA: &str = "pub struct Bolsa;\n\
impl Bolsa {\n\
    pub fn as_bytes(&self) -> &[u8] { b\"\" }\n\
    pub fn contains(&self, _x: &i32) -> bool { true }\n\
}\n";

/// El ejemplo del ticket, con dos crates sin dependencia declarada:
/// `as_bytes` sobre el `String` que devuelve una función propia y sobre
/// el `String` que devuelve `join` no enlazan a `Bolsa::as_bytes`, y
/// `contains` sobre un `&HashSet` por parámetro no enlaza a
/// `Bolsa::contains`.
#[test]
fn receptor_sobre_tipo_no_propio_no_enlaza_al_homonimo() {
    let b_src = "use std::collections::HashSet;\n\
fn limpia(t: &str) -> String { t.trim().to_owned() }\n\
pub fn desde_llamada(t: &str) -> usize { let limpio = limpia(t); limpio.as_bytes().len() }\n\
pub fn desde_metodo(v: &[String]) -> usize { let j = v.join(\",\"); j.as_bytes().len() }\n\
pub fn desde_hashset(s: &HashSet<i32>) -> bool { s.contains(&1) }\n";
    let g = construir("no-propio", A_BOLSA, b_src);
    let archivo_b = "crates/bb/src/lib.rs";
    let archivo_a = "crates/aa/src/lib.rs";
    let destino_bytes = id_de(&g, archivo_a, "as_bytes");
    let destino_contains = id_de(&g, archivo_a, "contains");
    for (llamante, destino) in [
        ("desde_llamada", destino_bytes.as_str()),
        ("desde_metodo", destino_bytes.as_str()),
        ("desde_hashset", destino_contains.as_str()),
    ] {
        let origen = id_de(&g, archivo_b, llamante);
        assert!(
            !todas(&g, &origen).contains(&destino.to_owned()),
            "{llamante} no debe enlazar a {destino}: {:?}",
            todas(&g, &origen)
        );
        assert!(
            !fuertes(&g, &origen).contains(&destino.to_owned()),
            "{llamante} no debe enlazar firme a {destino}: {:?}",
            fuertes(&g, &origen)
        );
    }
}

/// Un tipo externo homónimo de un tipo del proyecto sin ese método:
/// el receptor tipado como el tipo importado no enlaza al `id` de otro
/// tipo propio solo porque el tipo homónimo exista en el repo.
#[test]
fn receptor_externo_homonimo_de_tipo_propio_no_enlaza() {
    let a_src = "pub struct Externo;\n\
pub struct Cosa;\n\
impl Cosa { pub fn id(&self) -> String { String::new() } }\n";
    let b_src = "use fake::Externo;\n\
pub fn desde_externo(x: &Externo) -> String { x.id() }\n";
    let g = construir("homonimo", a_src, b_src);
    let origen = id_de(&g, "crates/bb/src/lib.rs", "desde_externo");
    let destino = id_de(&g, "crates/aa/src/lib.rs", "id");
    assert!(
        !todas(&g, &origen).contains(&destino),
        "sin arista al homónimo: {:?}",
        todas(&g, &origen)
    );
    assert!(fuertes(&g, &origen).is_empty(), "sin arista firme: {:?}", fuertes(&g, &origen));
}

/// Punto 4 del ticket: el receptor sí es del proyecto, así que la
/// arista firme se conserva aunque el método se llame `as_bytes` o
/// `contains` (nombres de la biblioteca estándar).
#[test]
fn receptor_propio_conserva_la_arista_firme() {
    let b_src = "pub struct Propia;\n\
impl Propia {\n\
    pub fn as_bytes(&self) -> &[u8] { b\"x\" }\n\
    pub fn contains(&self, _x: &i32) -> bool { true }\n\
}\n\
pub fn desde_propia(p: &Propia) -> bool { p.as_bytes().len() == 1 && p.contains(&1) }\n";
    let g = construir("propio", "pub fn nada() {}\n", b_src);
    let origen = id_de(&g, "crates/bb/src/lib.rs", "desde_propia");
    for destino in ["as_bytes", "contains"] {
        let destino = id_de(&g, "crates/bb/src/lib.rs", destino);
        assert!(
            fuertes(&g, &origen).contains(&destino),
            "arista firme a Propia::{destino}: {:?}",
            fuertes(&g, &origen)
        );
    }
}

const USO_SACO: &str = "use crate::tipos::Saco;\n\
pub fn alias_param(b: &Saco) { b.vaciar(); }\n";

const OTRO_VACIAR: &str = "pub struct Otra;\n\
impl Otra {\n\
    pub fn vaciar(&self) {}\n\
}\n";

/// Devolución 1, punto 1: el receptor tipado con un alias propio de un
/// tipo propio conserva la arista firme a ese tipo (y no al homónimo).
#[test]
fn alias_a_tipo_propio_conserva_la_arista_firme() {
    let tipos = "pub struct Bolsa;\n\
impl Bolsa {\n\
    pub fn vaciar(&self) {}\n\
}\n\
pub type Saco = Bolsa;\n";
    let g = construir_un_crate(
        "alias-propio",
        &[
            ("crates/aa/src/lib.rs", "pub mod tipos;\npub mod otro;\npub mod uso;\n"),
            ("crates/aa/src/tipos.rs", tipos),
            ("crates/aa/src/otro.rs", OTRO_VACIAR),
            ("crates/aa/src/uso.rs", USO_SACO),
        ],
    );
    let origen = id_de(&g, "crates/aa/src/uso.rs", "alias_param");
    let destino = id_de(&g, "crates/aa/src/tipos.rs", "vaciar");
    let homonimo = id_de(&g, "crates/aa/src/otro.rs", "vaciar");
    assert!(
        fuertes(&g, &origen).contains(&destino),
        "arista firme al alias resuelto Bolsa::vaciar: {:?}",
        fuertes(&g, &origen)
    );
    assert!(
        !todas(&g, &origen).contains(&homonimo),
        "sin arista al homónimo Otra::vaciar: {:?}",
        todas(&g, &origen)
    );
}

/// Devolución 1, punto 1: un alias a un tipo que no es del proyecto
/// (`type Texto = String;`) sigue sin arista al homónimo propio.
#[test]
fn alias_a_tipo_no_propio_no_enlaza_al_homonimo() {
    let tipos = "pub struct Bolsa;\n\
impl Bolsa {\n\
    pub fn as_bytes(&self) -> &[u8] { b\"\" }\n\
}\n\
pub type Texto = String;\n";
    let uso = "use crate::tipos::Texto;\n\
pub fn alias_texto(t: &Texto) -> usize { t.as_bytes().len() }\n";
    let g = construir_un_crate(
        "alias-no-propio",
        &[
            ("crates/aa/src/lib.rs", "pub mod tipos;\npub mod uso;\n"),
            ("crates/aa/src/tipos.rs", tipos),
            ("crates/aa/src/uso.rs", uso),
        ],
    );
    let origen = id_de(&g, "crates/aa/src/uso.rs", "alias_texto");
    let destino = id_de(&g, "crates/aa/src/tipos.rs", "as_bytes");
    assert!(
        !todas(&g, &origen).contains(&destino),
        "sin arista de alias a String al homónimo: {:?}",
        todas(&g, &origen)
    );
    assert!(
        !fuertes(&g, &origen).contains(&destino),
        "sin arista firme: {:?}",
        fuertes(&g, &origen)
    );
}

/// Devolución 1, punto 1: el lado derecho del alias puede ser genérico
/// (`type Saco = Bolsa<i32>;`); la cabecera es el tipo dueño del método.
#[test]
fn alias_generico_a_tipo_propio_conserva_la_arista_firme() {
    let tipos = "pub struct Bolsa<T>(pub T);\n\
impl<T> Bolsa<T> {\n\
    pub fn vaciar(&self) {}\n\
}\n\
pub type Saco = Bolsa<i32>;\n";
    let g = construir_un_crate(
        "alias-generico",
        &[
            ("crates/aa/src/lib.rs", "pub mod tipos;\npub mod otro;\npub mod uso;\n"),
            ("crates/aa/src/tipos.rs", tipos),
            ("crates/aa/src/otro.rs", OTRO_VACIAR),
            ("crates/aa/src/uso.rs", USO_SACO),
        ],
    );
    let origen = id_de(&g, "crates/aa/src/uso.rs", "alias_param");
    let destino = id_de(&g, "crates/aa/src/tipos.rs", "vaciar");
    let homonimo = id_de(&g, "crates/aa/src/otro.rs", "vaciar");
    assert!(
        fuertes(&g, &origen).contains(&destino),
        "arista firme a Bolsa<i32>::vaciar vía el alias: {:?}",
        fuertes(&g, &origen)
    );
    assert!(
        !todas(&g, &origen).contains(&homonimo),
        "sin arista al homónimo Otra::vaciar: {:?}",
        todas(&g, &origen)
    );
}

/// Punto 2 del ticket, lado grafo: un receptor cuyo tipo no consta en
/// el proyecto con un nombre de método nativo nunca da arista firme,
/// aunque haya un solo candidato sin dueño conocido.
#[test]
fn receptor_desconocido_con_metodo_nativo_nunca_es_firme() {
    let llamante = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 10)],
        ref_sites: vec![RefSite {
            is_call: true,
            line: 3,
            name: "push".to_owned(),
            fuerza: 1.0,
            lexico: false,
            path: "Externo::push".to_owned(),
            origin: String::new(),
        }],
        ..Default::default()
    };
    let destino = FileFacts {
        symbols: vec![sym("push", "function", 1, 5)],
        ..Default::default()
    };
    let mut map: BTreeMap<String, FileFacts> = BTreeMap::new();
    map.insert("bin.rs".to_owned(), llamante);
    map.insert("otro.rs".to_owned(), destino);
    let mut cfg = config(vec![("bin", vec!["bin.rs:arrancar".to_owned()])]);
    cfg.language = "rust".to_owned();
    cfg.root = PathBuf::from(".");
    let g = build(&map, &cfg);
    assert!(
        todas(&g, "bin.rs:1:arrancar").contains(&"otro.rs:1:push".to_owned()),
        "el candidato sin dueño recibe la evidencia débil: {:?}",
        todas(&g, "bin.rs:1:arrancar")
    );
    assert!(
        fuertes(&g, "bin.rs:1:arrancar").is_empty(),
        "pero nunca firme con tipo desconocido y nombre nativo: {:?}",
        fuertes(&g, "bin.rs:1:arrancar")
    );
}
