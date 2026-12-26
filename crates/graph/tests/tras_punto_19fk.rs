//! Candados T-RUST-19FK: un nombre después de un punto (`x.f`,
//! `x.f()`, `x?.f`, `x["f"]`) no es uso firme de un símbolo de otro
//! archivo solo porque el nombre es único: el receptor tiene que
//! llevar a él (módulo o namespace importado, reexporte, tabla de
//! constantes que lo contiene, clase dueña del miembro o tipo
//! conocido del receptor). Si no, queda ambiguo (`by-name-only`),
//! para función libre, clase, tipo y constante como destino. Un
//! receptor importado que no es módulo (objeto, enum, instancia) no
//! da firmeza por sí solo. La declaración de un miembro de enum,
//! una clave de objeto y una propiedad de clase, interfaz o tipo no
//! son usos de un homónimo; la forma abreviada `{ auth }` sí es un
//! uso del `auth` visible ahí. TypeScript y Python, más un control
//! en Go y otro en Rust (ya correctos). Nombres sintéticos.

mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcview_facts::Config;
use mcview_graph::{build, Graph};

const PKG: &str = "{\"name\":\"raiz\",\"version\":\"1.0.0\"}\n";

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
        .filter(|s| s.file == archivo && s.name == nombre && !g.dueno.contains_key(&s.id()))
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

fn sin_arista_a(g: &Graph, dueno: &str, destino: &str) {
    assert!(
        !aristas(g, dueno).contains(destino),
        "sin arista {dueno} -> {destino}, aristas: {:?}",
        aristas(g, dueno)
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

#[test]
fn ts_propiedad_enum_y_receptor_importado_no_modulo_debiles() {
    // Caso «Why» de TS: `stores.auth.team` lee una propiedad de un
    // objeto importado y `Svc.Asana` un miembro de un enum importado;
    // ninguno es uso firme de la función `auth` ni de la clase
    // `Asana` de otro archivo. Los usos reales de las mismas
    // funciones (import y llamada pelada) siguen firmes.
    const SRV: &str = "export default function auth() { return 1; }\n\
                       export class Asana { x = 1; }\n\
                       export function error(m: any) { return m; }\n\
                       export const TOKEN = () => 7;\n";
    const ST: &str = "export const stores = { auth: { team: 1 } };\n\
                      export enum Svc { Asana = \"asana\" }\n";
    const USA: &str = "import { stores, Svc } from \"../b/st\";\n\
                       import auth from \"../a/srv\";\n\
                       import { error, TOKEN } from \"../a/srv\";\n\
                       export function usaPropiedad() { return stores.auth.team; }\n\
                       export function usaEnum() { return Svc.Asana; }\n\
                       export function usaClave() { return { service: Svc.Asana }; }\n\
                       export function usaReal() { return auth(); }\n\
                       export function usaRealError(m: any) { return error(m); }\n\
                       export function usaTokenReal() { return TOKEN(); }\n\
                       export function porParametro(v: any) { return v.Asana; }\n\
                       export function porParametroToken(v: any) { return v.TOKEN; }\n\
                       export function porLogger(log: any) { return log.error(\"x\"); }\n";
    let ficheros = vec![
        ("a/srv.ts", SRV),
        ("b/st.ts", ST),
        ("c/uso.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-why",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "c/uso.ts:4:usaPropiedad");
    let auth = id_libre(&g, "a/srv.ts", "auth");
    let asana = id_de(&g, "a/srv.ts", "Asana");
    let error = id_libre(&g, "a/srv.ts", "error");
    let token = id_libre(&g, "a/srv.ts", "TOKEN");
    debil_a(&g, &id_de(&g, "c/uso.ts", "usaPropiedad"), &auth);
    debil_a(&g, &id_de(&g, "c/uso.ts", "usaEnum"), &asana);
    debil_a(&g, &id_de(&g, "c/uso.ts", "usaClave"), &asana);
    debil_a(&g, &id_de(&g, "c/uso.ts", "porParametro"), &asana);
    debil_a(&g, &id_de(&g, "c/uso.ts", "porParametroToken"), &token);
    debil_a(&g, &id_de(&g, "c/uso.ts", "porLogger"), &error);
    firme_a(&g, &id_de(&g, "c/uso.ts", "usaReal"), &auth);
    firme_a(&g, &id_de(&g, "c/uso.ts", "usaRealError"), &error);
    firme_a(&g, &id_de(&g, "c/uso.ts", "usaTokenReal"), &token);
    // La declaración del miembro del enum en b/st.ts no es un uso de
    // la clase homónima: ni marcada la lleva el archivo.
    let refs_modulo = g.module_refs.get("b/st.ts").cloned().unwrap_or_default();
    assert!(
        !refs_modulo.contains(&asana),
        "module_refs de b/st.ts no debería llegar a la clase Asana: {refs_modulo:?}"
    );
    assert!(
        !dead(&g).contains(&auth),
        "auth no muere: tiene el uso real firme y el ambiguo vivo débil"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_subindice_y_encadenamiento_opcional_debiles() {
    const SRV: &str = "export default function auth() { return 1; }\n\
                       export class Asana { x = 1; }\n";
    const ST: &str = "export const stores = { auth: { team: 1 } };\n\
                      export enum Svc { Asana = \"asana\" }\n";
    const USA: &str = "import { stores } from \"../b/st\";\n\
                       import auth from \"../a/srv\";\n\
                       export function porSubindice() { return stores[\"auth\"]; }\n\
                       export function porSubindiceClase(v: any) { return v[\"Asana\"]; }\n\
                       export function porOpcional(v: any) { return v?.Asana; }\n\
                       export function usaReal() { return auth(); }\n";
    let ficheros = vec![
        ("a/srv.ts", SRV),
        ("b/st.ts", ST),
        ("c/uso.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-subindice",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "c/uso.ts:3:porSubindice");
    let auth = id_libre(&g, "a/srv.ts", "auth");
    let asana = id_de(&g, "a/srv.ts", "Asana");
    debil_a(&g, &id_de(&g, "c/uso.ts", "porSubindice"), &auth);
    debil_a(
        &g,
        &id_de(&g, "c/uso.ts", "porSubindiceClase"),
        &asana,
    );
    debil_a(&g, &id_de(&g, "c/uso.ts", "porOpcional"), &asana);
    firme_a(&g, &id_de(&g, "c/uso.ts", "usaReal"), &auth);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_trampas_receptores_que_llevan_al_destino_firmes() {
    const MOD: &str = "export function sello(x: any) { return x; }\n\
                       export function marca(x: any) { return x; }\n\
                       export function timbra(x: any) { return x; }\n\
                       export class Cosa {\n\
                         static labra(x: any) { return x; }\n\
                         hace(x: any) { return x; }\n\
                       }\n";
    const BARRIL: &str = "export * as ns from \"./mod\";\n\
                          export * from \"./mod\";\n";
    const TABLA: &str = "export function local(x: any) { return x; }\n\
                         export const API = { local };\n\
                         export const API2 = { renombrada: local };\n";
    const USA: &str = "import * as ns from \"./mod\";\n\
                       import * as barril from \"./barril\";\n\
                       import { Cosa } from \"./mod\";\n\
                       import { API, API2 } from \"./tabla\";\n\
                       function ayuda(x: any) { return x; }\n\
                       const LOCAL = { ayuda };\n\
                       const LOCAL2 = { renombrada: ayuda };\n\
                       export function porNs(x: any) { return ns.sello(x); }\n\
                       export function porBarrilNs(x: any) { return barril.ns.timbra(x); }\n\
                       export function porBarrilEstrella(x: any) { return barril.marca(x); }\n\
                       export function porRequire(x: any) { return require(\"./mod\").sello(x); }\n\
                       export async function porAwait(x: any) { const m = await import(\"./mod\"); return m.sello(x); }\n\
                       export function porThen(x: any) { return import(\"./mod\").then((m: any) => m.marca(x)); }\n\
                       export function porTablaImportada(x: any) { return API.local(x); }\n\
                       export function porTablaLocal(x: any) { return LOCAL.ayuda(x); }\n\
                       export function viaTablaRenombradaLocal(x: any) { return LOCAL2.renombrada(x); }\n\
                       export function viaTablaRenombradaImportada(x: any) { return API2.renombrada(x); }\n\
                       export function porClaseEstatico(x: any) { return Cosa.labra(x); }\n\
                       export function porInstancia(x: any, c: any) { return c.hace(x); }\n\
                       export function porSubindiceNs(x: any) { return ns[\"sello\"](x); }\n\
                       export function porOpcional(x: any) { return ns?.marca(x); }\n";
    let ficheros = vec![
        ("src/mod.ts", MOD),
        ("src/barril.ts", BARRIL),
        ("src/tabla.ts", TABLA),
        ("src/usa.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-trampas19fk",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "src/usa.ts:8:porNs");
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porNs"),
        &id_libre(&g, "src/mod.ts", "sello"),
    );
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porBarrilNs"),
        &id_libre(&g, "src/mod.ts", "timbra"),
    );
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porBarrilEstrella"),
        &id_libre(&g, "src/mod.ts", "marca"),
    );
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porRequire"),
        &id_libre(&g, "src/mod.ts", "sello"),
    );
    // `const m = await import("./mod"); m.sello(x)`: hoy la arista
    // existe pero queda ambigua. Firmarla exigiría que el sitio de
    // `m.sello` ganara ruta, y la aserción
    // `variable_con_await_import_sigue_como_hoy`
    // (`ts_dynamic_then_19ex.rs:181`) fija que ese sitio no gana
    // ruta nueva; el candado «Locks» manda reportarla sin tocarla.
    debil_a(
        &g,
        &id_de(&g, "src/usa.ts", "porAwait"),
        &id_libre(&g, "src/mod.ts", "sello"),
    );
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porThen"),
        &id_libre(&g, "src/mod.ts", "marca"),
    );
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porTablaImportada"),
        &id_libre(&g, "src/tabla.ts", "local"),
    );
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porTablaLocal"),
        &id_libre(&g, "src/usa.ts", "ayuda"),
    );
    // `{ f: g }`: el uso llega a `g` por la tabla (vía de constante),
    // en la ficha, sin arista firme por nombre.
    let ayuda = id_libre(&g, "src/usa.ts", "ayuda");
    let vias_ayuda = g.via_uses.get(&ayuda).cloned().unwrap_or_default();
    assert!(
        vias_ayuda.iter().any(|v| v.via == "LOCAL2"),
        "vía LOCAL2.renombrada -> ayuda: {vias_ayuda:?}"
    );
    let local_tabla = id_libre(&g, "src/tabla.ts", "local");
    let vias_local = g.via_uses.get(&local_tabla).cloned().unwrap_or_default();
    assert!(
        vias_local.iter().any(|v| v.via == "API2"),
        "vía API2.renombrada -> local: {vias_local:?}"
    );
    // `Clase.estatico()`: en TS el método no es símbolo del grafo;
    // el uso firme es el de la clase, como hoy.
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porClaseEstatico"),
        &id_de(&g, "src/mod.ts", "Cosa"),
    );
    // `ns["sello"]` con namespace relativo: hoy queda ambiguo, no
    // firme. Marcarlo como la forma con punto exigiría cambiar la
    // aserción de `indice_literal_emite_sitio_atributo`
    // (`ts_dynamic_index_text.rs:83`), que fija `path` vacío para el
    // subíndice literal relativo, y el candado «Locks» manda
    // reportarla sin tocarla. Queda débil, nunca firme de más.
    debil_a(
        &g,
        &id_de(&g, "src/usa.ts", "porSubindiceNs"),
        &id_libre(&g, "src/mod.ts", "sello"),
    );
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porOpcional"),
        &id_libre(&g, "src/mod.ts", "marca"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_declaraciones_y_ligaduras_no_son_usos_y_abreviada_si() {
    const SRV: &str = "export function sello(x: any) { return x; }\n\
                       export function marca(x: any) { return x; }\n\
                       export function error(x: any) { return x; }\n";
    const ST: &str = "export class ConPropiedad { sello = 1; }\n\
                      export interface Forma { marca: number }\n\
                      export type Alias = { marca: string };\n";
    const USA: &str = "import { sello, marca } from \"./srv\";\n\
                       export function conClave() { return { sello: true, marca: 2 }; }\n\
                       export function conAbreviada() { return { sello, marca }; }\n\
                       export function conCatch() { try { return 1; } catch (error) { return 1; } }\n\
                       export function conDesestructuracion(x: any) { const { error: renombrado } = x; return renombrado; }\n\
                       export function conDesestructuracionCorta(x: any) { const { error } = x; return error; }\n\
                       export function conParametro(error: any) { return error; }\n";
    let ficheros = vec![
        ("src/srv.ts", SRV),
        ("src/st.ts", ST),
        ("src/usa.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-declaraciones",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "src/usa.ts:2:conClave");
    let sello = id_libre(&g, "src/srv.ts", "sello");
    let marca = id_libre(&g, "src/srv.ts", "marca");
    let error = id_libre(&g, "src/srv.ts", "error");
    // Claves de objeto: no son usos.
    sin_arista_a(&g, &id_de(&g, "src/usa.ts", "conClave"), &sello);
    sin_arista_a(&g, &id_de(&g, "src/usa.ts", "conClave"), &marca);
    // La abreviada sí es uso del importado visible ahí.
    firme_a(&g, &id_de(&g, "src/usa.ts", "conAbreviada"), &sello);
    firme_a(&g, &id_de(&g, "src/usa.ts", "conAbreviada"), &marca);
    // Declaraciones de propiedad/clave en tipos y clases: no son usos
    // del homónimo de otro archivo.
    sin_arista_a(&g, &id_de(&g, "src/st.ts", "ConPropiedad"), &sello);
    sin_arista_a(&g, &id_de(&g, "src/st.ts", "Forma"), &marca);
    sin_arista_a(&g, &id_de(&g, "src/st.ts", "Alias"), &marca);
    // Ligaduras: catch, desestructuración y parámetro no usan la
    // función libre homónima de otro archivo.
    sin_arista_a(&g, &id_de(&g, "src/usa.ts", "conCatch"), &error);
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "conDesestructuracion"),
        &error,
    );
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "conDesestructuracionCorta"),
        &error,
    );
    sin_arista_a(&g, &id_de(&g, "src/usa.ts", "conParametro"), &error);
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ PY

#[test]
fn py_propiedad_y_atributo_de_receptor_no_modulo_debiles() {
    // Caso «Why» de Python: `stores.auth.team` con `stores` importado
    // (objeto, no módulo) y `svc.Asana` con receptor parámetro no
    // son uso firme de la función ni de la clase de otro archivo;
    // el uso real importado sigue firme.
    const SRV: &str = "def auth():\n    return 1\n\n\nclass Asana:\n    x = 1\n";
    const ST: &str = "class T:\n    team = 1\n\n\nclass S:\n    auth = T()\n\n\nstores = S()\n\n\nclass Svc:\n    Asana = \"asana\"\n";
    const USA: &str = "from pk.st import stores, Svc\n\
                       from pk.srv import auth\n\n\n\
                       @raiz\ndef usa_propiedad():\n    return stores.auth.team\n\n\n\
                       @raiz\ndef usa_enum():\n    return Svc.Asana\n\n\n\
                       @raiz\ndef usa_enum_param(svc):\n    return svc.Asana\n\n\n\
                       @raiz\ndef usa_logger(log):\n    return log.auth()\n\n\n\
                       @raiz\ndef usa_real():\n    return auth()\n";
    let g = grafo_py(vec![
        ("pk/__init__.py", ""),
        ("pk/srv.py", SRV),
        ("pk/st.py", ST),
        ("uso.py", USA),
    ]);
    let auth = id_libre(&g, "pk/srv.py", "auth");
    let asana = id_de(&g, "pk/srv.py", "Asana");
    debil_a(&g, &id_de(&g, "uso.py", "usa_propiedad"), &auth);
    debil_a(&g, &id_de(&g, "uso.py", "usa_enum"), &asana);
    debil_a(&g, &id_de(&g, "uso.py", "usa_enum_param"), &asana);
    debil_a(&g, &id_de(&g, "uso.py", "usa_logger"), &auth);
    firme_a(&g, &id_de(&g, "uso.py", "usa_real"), &auth);
    assert!(
        !dead(&g).contains(&auth),
        "auth vive: uso real firme más el ambiguo débil"
    );
}

#[test]
fn py_trampas_modulo_self_y_clase_firmes() {
    const MOD: &str = "def sello(x):\n    return x\n\n\nclass Cosa:\n    def labra(self):\n        return 1\n\n    @staticmethod\n    def estatico():\n        return 2\n\n    def hace(self):\n        return self.labra()\n";
    const USA: &str = "import pk.mod as m\n\
                       from pk import mod\n\
                       from pk.mod import Cosa\n\n\n\
                       @raiz\ndef por_modulo_alias(x):\n    return m.sello(x)\n\n\n\
                       @raiz\ndef por_modulo_importado(x):\n    return mod.sello(x)\n\n\n\
                       @raiz\ndef por_clase():\n    return Cosa.estatico()\n\n\n\
                       @raiz\ndef por_instancia(c):\n    return c.labra()\n";
    let g = grafo_py(vec![
        ("pk/__init__.py", ""),
        ("pk/mod.py", MOD),
        ("uso.py", USA),
    ]);
    let sello = id_libre(&g, "pk/mod.py", "sello");
    firme_a(&g, &id_de(&g, "uso.py", "por_modulo_alias"), &sello);
    firme_a(&g, &id_de(&g, "uso.py", "por_modulo_importado"), &sello);
    firme_a(
        &g,
        &id_de(&g, "uso.py", "por_clase"),
        &id_de(&g, "pk/mod.py", "estatico"),
    );
    firme_a(
        &g,
        &id_de(&g, "uso.py", "por_instancia"),
        &id_de(&g, "pk/mod.py", "labra"),
    );
    // `self.labra()` dentro del método: uso firme del método.
    firme_a(
        &g,
        &id_de(&g, "pk/mod.py", "hace"),
        &id_de(&g, "pk/mod.py", "labra"),
    );
}

// ------------------------------------------------------------------ GO

#[test]
fn go_control_tras_punto_ya_resuelto() {
    // Control: Go ya resolvía bien el caso en 19FG — el acceso sobre
    // un valor no atribuye firme a la libre homónima y sí al método.
    const PROPIO: &str = "package main\n\ntype CajaGo struct{}\n\nfunc (CajaGo) LabraGo() {}\n\nfunc CodificaLibre() {}\n";
    const USA: &str = "package main\n\nfunc por_valor(c CajaGo) { c.CodificaLibre() }\n\nfunc por_metodo(c CajaGo) { c.LabraGo() }\n";
    let dir = arbol_go(
        "go-control-19fk",
        vec![("cmd/app/propio.go", PROPIO), ("cmd/app/usa.go", USA)],
    );
    let g = grafo_go(
        &dir,
        vec![("cmd/app/propio.go", PROPIO), ("cmd/app/usa.go", USA)],
    );
    debil_a(
        &g,
        "cmd/app/usa.go:3:por_valor",
        &id_libre(&g, "cmd/app/propio.go", "CodificaLibre"),
    );
    firme_a(
        &g,
        "cmd/app/usa.go:5:por_metodo",
        &id_metodo(&g, "cmd/app/propio.go", "LabraGo"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn arbol_go(nom: &str, ficheros: Vec<(&str, &str)>) -> Dir {
    let mut todos = vec![("go.mod", "module example.com/m\n\ngo 1.21\n")];
    todos.extend(ficheros);
    arbol_tmp(nom, todos)
}

// ------------------------------------------------------------------ Rust

#[test]
fn rust_control_tras_punto_ya_resuelto() {
    // Control: Rust ya resolvía bien el caso — el receptor tipado
    // nombra al método y la libre homónima nunca va firme por ahí;
    // la llamada pelada a la libre sí es firme.
    const TIPOS: &str = "pub struct CajaR { pub ok: bool }\n\
                         impl CajaR {\n    \
                             pub fn doblaR(&self) -> i32 { 2 }\n\
                         }\n\
                         pub fn doblaR() -> i32 { 99 }\n\
                         pub fn solaR() -> i32 { 7 }\n";
    const USO: &str = "use crate::tipos::{solaR, CajaR};\n\
                       pub fn por_metodo(c: CajaR) -> i32 { c.doblaR() }\n\
                       pub fn por_libre() -> i32 { solaR() }\n\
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
    assert!(
        aristas(&g, &por_metodo).contains(&id_metodo(&g, "crates/fx/src/tipos.rs", "doblaR")),
        "c.doblaR() llega al método, aristas: {:?}",
        aristas(&g, &por_metodo)
    );
    assert!(
        !firmes(&g, &por_metodo).contains(&id_libre(&g, "crates/fx/src/tipos.rs", "doblaR")),
        "la libre doblaR no recibe el acceso c.doblaR() firme"
    );
    firme_a(
        &g,
        &id_de(&g, "crates/fx/src/uso.rs", "por_libre"),
        &id_libre(&g, "crates/fx/src/tipos.rs", "solaR"),
    );
}

// ------------------------------------------------------------------ Retorno
// Cinco usos reales que en `main` 3e65de4 eran firmes y el primer
// intento de este ticket perdió. Cada uno se resuelve por su
// especificador, nunca por nombre único: con un homónimo en un tercer
// archivo, el uso va al archivo del especificador y no al otro.

#[test]
fn ts_for_of_in_usan_el_lado_derecho() {
    // En un `for_in_statement` solo liga el lado izquierdo (`left`):
    // el identificador del lado derecho (`lista`, `pasos`) es un uso.
    const A: &str = "export function* lista(): Generator<number> { yield 1; }\n\
                     export const pasos = () => [1];\n";
    const OTRO: &str = "export function* lista(): Generator<number> { yield 2; }\n\
                        export const pasos = () => [2];\n";
    const USA: &str = "import { lista, pasos } from \"./a\";\n\
                       export function usaOf() { for (const x of lista) { return x; } return 0; }\n\
                       export function usaIn() { for (const k in pasos) { return k; } return \"\"; }\n\
                       export function conForPropio() { for (const lista of [1]) { return lista; } return 0; }\n";
    let ficheros = vec![
        ("src/a.ts", A),
        ("src/otro.ts", OTRO),
        ("src/usa.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-for19fk-retorno",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "src/usa.ts:2:usaOf");
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "usaOf"),
        &id_libre(&g, "src/a.ts", "lista"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "usaOf"),
        &id_libre(&g, "src/otro.ts", "lista"),
    );
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "usaIn"),
        &id_libre(&g, "src/a.ts", "pasos"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "usaIn"),
        &id_libre(&g, "src/otro.ts", "pasos"),
    );
    // El lado izquierdo sí liga: no es uso del `lista` importado.
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "conForPropio"),
        &id_libre(&g, "src/a.ts", "lista"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_namespace_reexportado_con_alias() {
    // `barril` reexporta `f` como `efe`: el namespace `b.efe()` lleva
    // al `f` de `a.ts` aplicando el alias del reexporte.
    const A: &str = "export function f() { return 1; }\n";
    const OTRO: &str = "export function efe() { return 2; }\n";
    const BARRIL: &str = "export { f as efe } from \"./a\";\n";
    const USA: &str = "import * as b from \"./barril\";\n\
                       export function porBarril() { return b.efe(); }\n";
    let ficheros = vec![
        ("src/a.ts", A),
        ("src/otro.ts", OTRO),
        ("src/barril.ts", BARRIL),
        ("src/usa.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-aliasreexp19fk",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "src/usa.ts:2:porBarril");
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porBarril"),
        &id_libre(&g, "src/a.ts", "f"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "porBarril"),
        &id_libre(&g, "src/otro.ts", "efe"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_desestructura_await_import_con_alias() {
    // La clave de una desestructuración de un `await import(…)`
    // nombra un miembro del módulo, como la de un `require`. La de un
    // objeto cualquiera sigue sin ser uso.
    const A: &str = "export class K {}\n\
                     export function marca() { return 1; }\n";
    const OTRO: &str = "export class K {}\n\
                        export function marca() { return 2; }\n";
    const USA: &str = "export async function porDesestructura() { const { K: Otra } = await import(\"./a\"); return Otra; }\n\
                       export function conObjeto(objeto: any) { const { marca: otra } = objeto; return otra; }\n";
    let ficheros = vec![
        ("src/a.ts", A),
        ("src/otro.ts", OTRO),
        ("src/usa.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-desest19fk",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "src/usa.ts:1:porDesestructura");
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porDesestructura"),
        &id_de(&g, "src/a.ts", "K"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "porDesestructura"),
        &id_de(&g, "src/otro.ts", "K"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "conObjeto"),
        &id_libre(&g, "src/a.ts", "marca"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "conObjeto"),
        &id_libre(&g, "src/otro.ts", "marca"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_miembro_de_await_import_pelado() {
    // Sin llamada ni variable ligada: `(await import(…)).K` nombra el
    // miembro `K` del módulo del especificador. El caso con variable
    // ligada (`const m = await import(…); m.X()`) sigue como hoy por
    // el candado de `ts_dynamic_then_19ex.rs`.
    const A: &str = "export class K {}\n";
    const OTRO: &str = "export class K {}\n";
    const USA: &str = "export async function porPelo() { return (await import(\"./a\")).K; }\n";
    let ficheros = vec![
        ("src/a.ts", A),
        ("src/otro.ts", OTRO),
        ("src/usa.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-pelo19fk",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "src/usa.ts:1:porPelo");
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porPelo"),
        &id_de(&g, "src/a.ts", "K"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "porPelo"),
        &id_de(&g, "src/otro.ts", "K"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_tipo_por_import() {
    // `import("./a").T` en parámetro, propiedad y retorno: el tipo
    // del módulo que el especificador nombra.
    const A: &str = "export type T = { x: number };\n";
    const OTRO: &str = "export type T = boolean;\n";
    const USA: &str = "export interface Forma { opciones?: import(\"./a\").T }\n\
                       export function porParametro(opciones: import(\"./a\").T) { return opciones; }\n\
                       export function porRetorno(): import(\"./a\").T { return { x: 1 }; }\n";
    let ficheros = vec![
        ("src/a.ts", A),
        ("src/otro.ts", OTRO),
        ("src/usa.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-tipoimp19fk",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "src/usa.ts:2:porParametro");
    for dueno in ["Forma", "porParametro", "porRetorno"] {
        firme_a(
            &g,
            &id_de(&g, "src/usa.ts", dueno),
            &id_de(&g, "src/a.ts", "T"),
        );
        sin_arista_a(
            &g,
            &id_de(&g, "src/usa.ts", dueno),
            &id_de(&g, "src/otro.ts", "T"),
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
