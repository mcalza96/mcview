//! Candados T-RUST-19FG (nivel grafo/extractor): `valor.nombre` no
//! cuenta como uso firme de una función libre propia que se llama
//! igual. Punto 1: miembro de un paquete externo con certeza (import
//! directo, namespace, paquete de Go, Python) sin arista alguna.
//! Punto 2: receptor de origen desconocido deja la arista ambigua
//! (`by-name-only`), nunca firme, si el destino es una función libre.
//! Punto 3: la clave de un objeto literal no es uso; la abreviada sí.
//! Punto 4: un nombre que solo puede venir del `export *` de un
//! barril propio a un paquete externo es externo. Los métodos y los
//! receptores conocidos (módulo propio, clase, tabla, `require`,
//! `import().then`) conservan la firmeza. Nombres sintéticos.

mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcview_facts::Config;
use mcview_graph::{build, Graph};

const PKG: &str = "{\"name\":\"raiz\",\"version\":\"1.0.0\",\"dependencies\":{\"zod\":\"^3.0.0\",\"ramda\":\"^0.29.0\",\"lucide-react\":\"^1.0.0\"}}\n";

fn arbol_tmp(nom: &str, ficheros: Vec<(&str, &str)>) -> Dir {
    let dir = fixture(nom);
    for (rel, contenido) in ficheros {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(p, contenido).expect("write");
    }
    dir
}

fn grafo_ts(dir: &Path, ficheros: Vec<(&str, &str)>, raiz: &str) -> Graph {
    build(
        &hechos(ficheros),
        &config_en(dir, vec![("bin", vec![raiz.to_owned()])]),
    )
}

fn config_py() -> Config {
    let mut cfg = config_python();
    cfg.root_decorators.insert("raiz".to_owned());
    cfg
}

fn grafo_py(ficheros: Vec<(&str, &str)>) -> Graph {
    build(&hechos_python(ficheros), &config_py())
}

fn config_go(root: &Path) -> Config {
    let mut cfg = config_python();
    cfg.language = "go".to_owned();
    cfg.root = root.to_path_buf();
    cfg.product_dirs = vec!["".to_owned()];
    cfg
}

fn grafo_go(dir: &Path, ficheros: Vec<(&str, &str)>) -> Graph {
    let mut hechos_go: BTreeMap<String, mcview_facts::FileFacts> = BTreeMap::new();
    for (rel, src) in ficheros {
        hechos_go.insert(
            rel.to_owned(),
            mcview_extract::extract_go(src).unwrap_or_else(|| panic!("{rel}: extract_go")),
        );
    }
    build(&hechos_go, &config_go(dir))
}

fn aristas(g: &Graph, dueno: &str) -> BTreeSet<String> {
    g.edges.get(dueno).cloned().unwrap_or_default()
}

fn firmes(g: &Graph, dueno: &str) -> BTreeSet<String> {
    g.strong_edges.get(dueno).cloned().unwrap_or_default()
}

/// Id del símbolo `nombre` en `archivo` (el primero por línea).
fn id_de(g: &Graph, archivo: &str, nombre: &str) -> String {
    let mut v: Vec<&mcview_graph::Symbol> = g
        .symbols
        .values()
        .filter(|s| s.file == archivo && s.name == nombre)
        .collect();
    v.sort_by_key(|s| s.line);
    v.first()
        .map(|s| s.id())
        .unwrap_or_else(|| panic!("{archivo} no define {nombre}"))
}

/// Id de la función libre `nombre` en `archivo` (sin dueño).
fn id_libre(g: &Graph, archivo: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .filter(|s| {
            s.file == archivo && s.name == nombre && !g.dueno.contains_key(&s.id())
        })
        .min_by_key(|s| s.line)
        .map(|s| s.id())
        .unwrap_or_else(|| panic!("{archivo} no define la libre {nombre}"))
}

/// Id del método `nombre` en `archivo` (con dueño).
fn id_metodo(g: &Graph, archivo: &str, nombre: &str) -> String {
    g.symbols
        .values()
        .filter(|s| s.file == archivo && s.name == nombre && g.dueno.contains_key(&s.id()))
        .min_by_key(|s| s.line)
        .map(|s| s.id())
        .unwrap_or_else(|| panic!("{archivo} no define el método {nombre}"))
}

fn sin_aristas_a(g: &Graph, destino: &str) {
    let todas: BTreeSet<String> = g.edges.values().flatten().cloned().collect();
    assert!(
        !todas.contains(destino),
        "ninguna arista debería llegar a {destino}, aristas: {todas:?}"
    );
}

fn debil_a(g: &Graph, dueno: &str, destino: &str) {
    assert!(
        aristas(g, dueno).contains(destino),
        "la arista ambigua debería existir {dueno} -> {destino}, aristas: {:?}",
        aristas(g, dueno)
    );
    assert!(
        !firmes(g, dueno).contains(destino),
        "no debería ser firme {dueno} -> {destino}, firmes: {:?}",
        firmes(g, dueno)
    );
}

fn firme_a(g: &Graph, dueno: &str, destino: &str) {
    assert!(
        firmes(g, dueno).contains(destino),
        "debería ser firme {dueno} -> {destino}, firmes: {:?} aristas: {:?}",
        firmes(g, dueno),
        aristas(g, dueno)
    );
}

// ------------------------------------------------------------------ TS

const TS_PROPIO: &str = "export function sello(x: any) { return x; }\n\
                         export function marca(x: any) { return x; }\n";

#[test]
fn ts_punto1_importado_y_namespace_externos_no_atribuyen() {
    const USA: &str = "import { z } from \"zod\";\n\
                       import * as R from \"ramda\";\n\
                       export function por_importado(x: any) { return z.sello(x); }\n\
                       export function por_namespace(x: any) { return R.marca(x); }\n";
    let dir = arbol_tmp(
        "ts-p1",
        vec![("package.json", PKG), ("src/propio.ts", TS_PROPIO), ("src/usa.ts", USA)],
    );
    let g = grafo_ts(
        &dir,
        vec![("src/propio.ts", TS_PROPIO), ("src/usa.ts", USA)],
        "src/usa.ts:3:por_importado",
    );
    sin_aristas_a(&g, &id_de(&g, "src/propio.ts", "sello"));
    sin_aristas_a(&g, &id_de(&g, "src/propio.ts", "marca"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_punto2_receptor_parametro_debil_y_subindice() {
    const USA: &str = "export function por_miembro(res: any) { return res.sello(1); }\n\
                       export function por_subindice(res: any) { return res[\"marca\"](1); }\n";
    let dir = arbol_tmp(
        "ts-p2",
        vec![("package.json", PKG), ("src/propio.ts", TS_PROPIO), ("src/usa.ts", USA)],
    );
    let g = grafo_ts(
        &dir,
        vec![("src/propio.ts", TS_PROPIO), ("src/usa.ts", USA)],
        "src/usa.ts:1:por_miembro",
    );
    let sello = id_de(&g, "src/propio.ts", "sello");
    let marca = id_de(&g, "src/propio.ts", "marca");
    debil_a(&g, "src/usa.ts:1:por_miembro", &sello);
    debil_a(&g, "src/usa.ts:2:por_subindice", &marca);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_punto3_clave_no_es_uso_y_abreviada_si() {
    const USA: &str = "export function con_clave() { return { sello: true }; }\n\
                       import { marca } from \"./propio\";\n\
                       export function con_abreviada() { return { marca }; }\n";
    let dir = arbol_tmp(
        "ts-p3",
        vec![("package.json", PKG), ("src/propio.ts", TS_PROPIO), ("src/usa.ts", USA)],
    );
    let g = grafo_ts(
        &dir,
        vec![("src/propio.ts", TS_PROPIO), ("src/usa.ts", USA)],
        "src/usa.ts:1:con_clave",
    );
    let sello = id_de(&g, "src/propio.ts", "sello");
    let marca = id_de(&g, "src/propio.ts", "marca");
    sin_aristas_a(&g, &sello);
    assert!(
        dead(&g).contains(&sello),
        "sello no debería vivir por la clave, DEAD: {:?}",
        dead(&g)
    );
    firme_a(&g, "src/usa.ts:3:con_abreviada", &marca);
    // Nivel extractor: la clave viaja marcada y el grafo la omite.
    let f = mcview_extract::extract_typescript("export function u() { return { sello: true }; }\n")
        .expect("hechos ts");
    let sitio = f
        .ref_sites
        .iter()
        .find(|r| r.name == "sello" && !r.lexico)
        .expect("el sitio de la clave viaja en los hechos");
    assert_eq!(sitio.origin, "object-key", "la clave lleva la marca");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_punto4_barril_solo_externo() {
    const PROPIO: &str = "export function Enlace(x: any) { return x; }\n";
    const BARREL: &str = "export * from \"lucide-react\";\n";
    const USA_NS: &str = "import * as iconos from \"./iconos\";\n\
                          export function por_ns(x: any) { return iconos.Enlace(x); }\n";
    const USA_NOMBRADO: &str = "import { Enlace } from \"./iconos\";\n\
                                export function por_nombre(x: any) { return Enlace(x); }\n";
    let dir = arbol_tmp(
        "ts-p4",
        vec![
            ("package.json", PKG),
            ("src/propio.ts", PROPIO),
            ("src/iconos.ts", BARREL),
            ("src/usa_ns.ts", USA_NS),
            ("src/usa_nom.ts", USA_NOMBRADO),
        ],
    );
    let g = grafo_ts(
        &dir,
        vec![
            ("src/propio.ts", PROPIO),
            ("src/iconos.ts", BARREL),
            ("src/usa_ns.ts", USA_NS),
        ],
        "src/usa_ns.ts:2:por_ns",
    );
    let enlace = id_de(&g, "src/propio.ts", "Enlace");
    sin_aristas_a(&g, &enlace);
    let g2 = grafo_ts(
        &dir,
        vec![
            ("src/propio.ts", PROPIO),
            ("src/iconos.ts", BARREL),
            ("src/usa_nom.ts", USA_NOMBRADO),
        ],
        "src/usa_nom.ts:2:por_nombre",
    );
    sin_aristas_a(&g2, &id_de(&g2, "src/propio.ts", "Enlace"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_trampas_receptores_conocidos_siguen_firmes() {
    // ns propio, require propio, import().then, tabla constante.
    const PROPIO: &str = "export function sello(x: any) { return x; }\n\
                          export function marca(x: any) { return x; }\n\
                          export function timbra(x: any) { return x; }\n";
    const USA: &str = "import * as ns from \"./propio\";\n\
                       function local(x: any) { return x; }\n\
                       const API = { local };\n\
                       export function por_ns(x: any) { return ns.sello(x); }\n\
                       export function por_require(x: any) { return require(\"./propio\").marca(x); }\n\
                       export function por_then(x: any) { return import(\"./propio\").then((m) => m.timbra(x)); }\n\
                       export function por_tabla(x: any) { return API.local(x); }\n";
    let dir = arbol_tmp(
        "ts-trampas",
        vec![("package.json", PKG), ("src/propio.ts", PROPIO), ("src/usa.ts", USA)],
    );
    let g = grafo_ts(
        &dir,
        vec![("src/propio.ts", PROPIO), ("src/usa.ts", USA)],
        "src/usa.ts:4:por_ns",
    );
    firme_a(&g, "src/usa.ts:4:por_ns", &id_de(&g, "src/propio.ts", "sello"));
    firme_a(&g, "src/usa.ts:5:por_require", &id_de(&g, "src/propio.ts", "marca"));
    firme_a(&g, "src/usa.ts:6:por_then", &id_de(&g, "src/propio.ts", "timbra"));
    firme_a(&g, "src/usa.ts:7:por_tabla", &id_de(&g, "src/usa.ts", "local"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_trampa_barril_con_propio_gana_el_propio() {
    const PROPIO: &str = "export function Enlace(x: any) { return x; }\n";
    const BARREL: &str = "export * from \"lucide-react\";\n\
                          export * from \"./propio\";\n";
    const USA: &str = "import * as iconos from \"./iconos\";\n\
                       export function usa(x: any) { return iconos.Enlace(x); }\n";
    let dir = arbol_tmp(
        "ts-p4-mixto",
        vec![
            ("package.json", PKG),
            ("src/propio.ts", PROPIO),
            ("src/iconos.ts", BARREL),
            ("src/usa.ts", USA),
        ],
    );
    let g = grafo_ts(
        &dir,
        vec![
            ("src/propio.ts", PROPIO),
            ("src/iconos.ts", BARREL),
            ("src/usa.ts", USA),
        ],
        "src/usa.ts:2:usa",
    );
    firme_a(&g, "src/usa.ts:2:usa", &id_de(&g, "src/propio.ts", "Enlace"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_trampa_sombra_local_no_es_externo() {
    const USA: &str = "import { z } from \"zod\";\n\
                       export function sombreado(z: any) { return z.sello(1); }\n";
    let dir = arbol_tmp(
        "ts-sombra",
        vec![("package.json", PKG), ("src/propio.ts", TS_PROPIO), ("src/usa.ts", USA)],
    );
    let g = grafo_ts(
        &dir,
        vec![("src/propio.ts", TS_PROPIO), ("src/usa.ts", USA)],
        "src/usa.ts:2:sombreado",
    );
    // El parámetro tapa al import: no hay supresión de externo, pero
    // el receptor es un valor cualquiera y la libre no va firme.
    debil_a(&g, "src/usa.ts:2:sombreado", &id_de(&g, "src/propio.ts", "sello"));
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ PY

const PY_PROPIO: &str = "def sello(x):\n    return x\n";

#[test]
fn py_punto1_externo_no_atribuye() {
    const USA: &str = "import externo\n\n\n@raiz\ndef usa(x):\n    return externo.sello(x)\n";
    const USA2: &str =
        "from externo import subm\n\n\n@raiz\ndef usa2(x):\n    return subm.sello(x)\n";
    let g = grafo_py(vec![("propio.py", PY_PROPIO), ("usa.py", USA)]);
    let sello = id_de(&g, "propio.py", "sello");
    sin_aristas_a(&g, &sello);
    assert!(dead(&g).contains(&sello), "sello DEAD, hubo {:?}", dead(&g));
    let g2 = grafo_py(vec![("propio.py", PY_PROPIO), ("usa.py", USA2)]);
    sin_aristas_a(&g2, &id_de(&g2, "propio.py", "sello"));
}

#[test]
fn py_punto2_desconocido_debil() {
    const USA: &str = "@raiz\ndef por_param(r):\n    return r.sello(1)\n\n\n@raiz\ndef por_asignado():\n    x = fabricar()\n    return x.sello(1)\n";
    let g = grafo_py(vec![("propio.py", PY_PROPIO), ("usa.py", USA)]);
    let sello = id_de(&g, "propio.py", "sello");
    debil_a(&g, "usa.py:2:por_param", &sello);
    debil_a(&g, "usa.py:7:por_asignado", &sello);
    assert!(
        nivel(&g, &sello).contains(&"ALIVE_PRODUCT_WEAK") && !dead(&g).contains(&sello),
        "sello vive débil, niveles: {:?}",
        nivel(&g, &sello)
    );
}

#[test]
fn py_trampa_modulo_propio_y_clase_metodo_firmes() {
    const PROPIO: &str = "def sello(x):\n    return x\n\n\nclass Cosa:\n    def labra(self):\n        return 1\n";
    const USA: &str = "import propio\n\n\n@raiz\ndef por_modulo(x):\n    return propio.sello(x)\n\n\n@raiz\ndef por_clase(c):\n    return c.labra()\n";
    let g = grafo_py(vec![("propio.py", PROPIO), ("usa.py", USA)]);
    firme_a(&g, "usa.py:5:por_modulo", &id_libre(&g, "propio.py", "sello"));
    firme_a(&g, "usa.py:10:por_clase", &id_de(&g, "propio.py", "labra"));
}

#[test]
fn py_trampa_sombra_no_es_externo() {
    const USA: &str = "import externo\n\n\n@raiz\ndef sombreado(externo):\n    return externo.sello(1)\n";
    let g = grafo_py(vec![("propio.py", PY_PROPIO), ("usa.py", USA)]);
    debil_a(&g, "usa.py:5:sombreado", &id_de(&g, "propio.py", "sello"));
}

// ------------------------------------------------------------------ GO

fn arbol_go(nom: &str, ficheros: Vec<(&str, &str)>) -> Dir {
    let mut todos = vec![("go.mod", "module example.com/m\n\ngo 1.21\n")];
    todos.extend(ficheros);
    arbol_tmp(nom, todos)
}

#[test]
fn go_punto1_paquete_externo_no_atribuye() {
    const PROPIO: &str = "package main\n\nfunc Seriala(v int) {}\n";
    const USA: &str = "package main\n\nimport \"encoding/json\"\n\nfunc usa() { json.Seriala(1) }\n";
    let dir = arbol_go(
        "go-p1",
        vec![("cmd/app/propio.go", PROPIO), ("cmd/app/usa.go", USA)],
    );
    let g = grafo_go(
        &dir,
        vec![("cmd/app/propio.go", PROPIO), ("cmd/app/usa.go", USA)],
    );
    sin_aristas_a(&g, &id_libre(&g, "cmd/app/propio.go", "Seriala"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn go_punto2_desconocido_libre_debil_y_metodo_firme() {
    const PROPIO: &str = "package main\n\ntype Caja struct{}\n\nfunc (Caja) Labra() {}\n\nfunc Sella() {}\n";
    const USA: &str = "package main\n\nfunc por_valor(c Caja) { c.Sella() }\n\nfunc por_metodo(c Caja) { c.Labra() }\n";
    let dir = arbol_go(
        "go-p2",
        vec![("cmd/app/propio.go", PROPIO), ("cmd/app/usa.go", USA)],
    );
    let g = grafo_go(
        &dir,
        vec![("cmd/app/propio.go", PROPIO), ("cmd/app/usa.go", USA)],
    );
    debil_a(&g, "cmd/app/usa.go:3:por_valor", &id_libre(&g, "cmd/app/propio.go", "Sella"));
    firme_a(
        &g,
        "cmd/app/usa.go:5:por_metodo",
        &id_metodo(&g, "cmd/app/propio.go", "Labra"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn go_trampa_paquete_propio_firme() {
    const HELLO: &str = "package hello\n\nfunc Saluda() string { return \"hola\" }\n";
    const USER: &str = "package user\n\nimport h \"example.com/m/pkg/hello\"\n\nfunc Usa() string { return h.Saluda() }\n";
    let dir = arbol_go(
        "go-propio",
        vec![("pkg/hello/hello.go", HELLO), ("pkg/user/user.go", USER)],
    );
    let g = grafo_go(
        &dir,
        vec![("pkg/hello/hello.go", HELLO), ("pkg/user/user.go", USER)],
    );
    firme_a(
        &g,
        "pkg/user/user.go:5:Usa",
        &id_libre(&g, "pkg/hello/hello.go", "Saluda"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn go_trampa_sombra_local_no_es_externo() {
    const PROPIO: &str = "package propio\n\nfunc Seriala(v int) {}\n";
    const USA: &str = "package main\n\nimport \"encoding/json\"\n\ntype Envoltura struct{}\n\nfunc (Envoltura) Seriala(v int) {}\n\nfunc sombreado(json Envoltura) { json.Seriala(1) }\n";
    let dir = arbol_go(
        "go-sombra",
        vec![("pkg/propio/propio.go", PROPIO), ("cmd/app/usa.go", USA)],
    );
    let g = grafo_go(
        &dir,
        vec![("pkg/propio/propio.go", PROPIO), ("cmd/app/usa.go", USA)],
    );
    // El parámetro tapa al paquete: la llamada va al método de
    // Envoltura (firme), nunca a la libre homónima del paquete.
    let dueno = id_de(&g, "cmd/app/usa.go", "sombreado");
    firme_a(&g, &dueno, &id_metodo(&g, "cmd/app/usa.go", "Seriala"));
    assert!(
        !aristas(&g, &dueno).contains(&id_libre(&g, "pkg/propio/propio.go", "Seriala")),
        "la libre homónima no recibe la llamada tapada"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ Rust

#[test]
fn rust_caso_fijo_el_receptor_tipado_no_atribuye_a_la_libre() {
    const TIPOS: &str = "pub struct Caja { pub ok: bool }\n\
                         impl Caja {\n    \
                             pub fn dobla(&self) -> i32 { 2 }\n\
                         }\n\
                         pub fn dobla() -> i32 { 99 }\n\
                         pub fn sola() -> i32 { 7 }\n";
    const USO: &str = "use crate::tipos::{sola, Caja};\n\
                       pub fn por_metodo(c: Caja) -> i32 { c.dobla() }\n\
                       pub fn por_libre() -> i32 { sola() }\n\
                       pub fn arrancar() -> i32 { por_libre() }\n";
    let mut cfg = config(vec![("bin", vec!["crates/fx/src/uso.rs:arrancar".to_owned()])]);
    cfg.language = "rust".to_owned();
    let files: BTreeMap<String, mcview_facts::FileFacts> = [
        ("crates/fx/src/tipos.rs", TIPOS),
        ("crates/fx/src/uso.rs", USO),
    ]
    .iter()
    .map(|(rel, src)| {
        (
            (*rel).to_owned(),
            mcview_extract::extract_rust_for_path(rel, src).expect("el fixture parsea"),
        )
    })
    .collect();
    let g = build(&files, &cfg);
    let por_metodo = id_de(&g, "crates/fx/src/uso.rs", "por_metodo");
    // El receptor tipado nombra al método; con una libre homónima en
    // el pool la evidencia queda débil para ambas, pero la libre
    // nunca recibe el acceso como uso firme (el puerto ya era bueno).
    assert!(
        aristas(&g, &por_metodo).contains(&id_metodo(&g, "crates/fx/src/tipos.rs", "dobla")),
        "c.dobla() llega al método, aristas: {:?}",
        aristas(&g, &por_metodo)
    );
    assert!(
        !firmes(&g, &por_metodo).contains(&id_libre(&g, "crates/fx/src/tipos.rs", "dobla")),
        "la libre dobla no recibe el acceso c.dobla() firme"
    );
    firme_a(
        &g,
        &id_de(&g, "crates/fx/src/uso.rs", "por_libre"),
        &id_libre(&g, "crates/fx/src/tipos.rs", "sola"),
    );
}
