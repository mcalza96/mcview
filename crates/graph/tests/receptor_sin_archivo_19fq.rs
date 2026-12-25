//! Candados T-RUST-19FQ: en TypeScript, `X.f()` con `X` ligado por un
//! import (nombrado, por defecto o `* as`) cuyo especificador no
//! resuelve a ningún archivo del proyecto no es uso firme de la única
//! función libre homónima de otro archivo: queda ambiguo
//! (`by-name-only`), sin desaparecer. Siguen firmes el paquete propio
//! sin entrada encontrada, el nombre importado directo y las formas
//! que sí resuelven; un especificador externo con certeza no une nada.
//! Controles en Python, Go y Rust. Nombres sintéticos.

mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcview_facts::Config;
use mcview_graph::{build, Graph};

const PKG: &str = "{\"name\":\"raiz\",\"version\":\"1.0.0\"}\n";
const PKG_DEPS: &str = "{\"name\":\"raiz\",\"version\":\"1.0.0\",\
                        \"dependencies\":{\"extpkg\":\"1.0.0\"}}\n";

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
fn ts_ejemplo_y_lectura_llamada_sin_archivo_debiles() {
    // El ejemplo del ticket y las formas `X.f` / `X.f()`: import
    // nombrado desde un especificador pelado que no resuelve y por
    // defecto desde una ruta generada no versionada.
    const LIB: &str = "export function deploy(x: any) { return x; }\n\
                       export function alfa(x: any) { return x; }\n\
                       export function beta(x: any) { return x; }\n";
    const USA: &str = "import { F } from \"ext\";\n\
                       import Fdef from \"./gen/x\";\n\
                       export function go(x: any) { return F.deploy(x); }\n\
                       export function porLectura(x: any) { return F.alfa; }\n\
                       export function porLlamada(x: any) { return Fdef.beta(x); }\n";
    let ficheros = vec![("a/d.ts", LIB), ("b/u.ts", USA)];
    let dir = arbol_tmp(
        "ts-sinarchivo-formas",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "b/u.ts:go");
    let deploy = id_libre(&g, "a/d.ts", "deploy");
    debil_a(&g, &id_de(&g, "b/u.ts", "go"), &deploy);
    debil_a(
        &g,
        &id_de(&g, "b/u.ts", "porLectura"),
        &id_libre(&g, "a/d.ts", "alfa"),
    );
    debil_a(
        &g,
        &id_de(&g, "b/u.ts", "porLlamada"),
        &id_libre(&g, "a/d.ts", "beta"),
    );
    // El uso no desaparece: ambiguo no crea un muerto falso.
    assert!(
        !dead(&g).contains(&deploy),
        "deploy no muere: el uso ambiguo lo mantiene vivo débil"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_opcional_subindice_y_cadena_sin_archivo_debiles() {
    const LIB: &str = "export function gamma(x: any) { return x; }\n\
                       export function delta(x: any) { return x; }\n\
                       export function epsilon(x: any) { return x; }\n\
                       export function tetasub(x: any) { return x; }\n";
    const USA: &str = "import * as NS from \"ext2/generado\";\n\
                       import { Fsub } from \"ext\";\n\
                       import Frel from \"./gen/z\";\n\
                       import Fcad from \"./gen/y\";\n\
                       export function porOpcional(x: any) { return NS?.gamma(x); }\n\
                       export function porSubindice(x: any) { return Fsub[\"delta\"](x); }\n\
                       export function porSubindiceRel(x: any) { return Frel[\"tetasub\"](x); }\n\
                       export function porCadena(x: any) { return Fcad.g.epsilon(x); }\n";
    let ficheros = vec![("a/d.ts", LIB), ("b/u.ts", USA)];
    let dir = arbol_tmp(
        "ts-sinarchivo-cadena",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "b/u.ts:porOpcional");
    debil_a(
        &g,
        &id_de(&g, "b/u.ts", "porOpcional"),
        &id_libre(&g, "a/d.ts", "gamma"),
    );
    debil_a(
        &g,
        &id_de(&g, "b/u.ts", "porSubindice"),
        &id_libre(&g, "a/d.ts", "delta"),
    );
    // El subíndice con especificador relativo ya viajaba sin marca y
    // quedaba ambiguo; la forma sigue cubierta.
    debil_a(
        &g,
        &id_de(&g, "b/u.ts", "porSubindiceRel"),
        &id_libre(&g, "a/d.ts", "tetasub"),
    );
    debil_a(
        &g,
        &id_de(&g, "b/u.ts", "porCadena"),
        &id_libre(&g, "a/d.ts", "epsilon"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_trampas_paquete_propio_directo_y_externo() {
    const LIB: &str = "export function zeta(x: any) { return x; }\n\
                       export function eta(x: any) { return x; }\n\
                       export function omikron(x: any) { return x; }\n";
    const USA: &str = "import * as dom from \"@m/dom\";\n\
                       import { eta } from \"ext\";\n\
                       import * as extpkg from \"extpkg\";\n\
                       export function porPaquete(x: any) { return dom.zeta(x); }\n\
                       export function porDirecto(x: any) { return eta(x); }\n\
                       export function porExterno(x: any) { return extpkg.omikron(x); }\n";
    let ficheros = vec![("otro/lib.ts", LIB), ("src/usa.ts", USA)];
    // El paquete propio existe en disco (su `package.json`), pero su
    // entrada declarada no está entre los archivos del grafo.
    let dir = arbol_tmp(
        "ts-sinarchivo-trampas",
        vec![
            ("package.json", PKG_DEPS),
            (
                "packages/dom/package.json",
                "{\"name\":\"@m/dom\",\"main\":\"dist/index.js\"}\n",
            ),
            ("otro/lib.ts", LIB),
            ("src/usa.ts", USA),
        ],
    );
    let g = grafo_ts(&dir, ficheros, "src/usa.ts:porPaquete");
    // Paquete propio sin entrada encontrada: firme, como hoy.
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porPaquete"),
        &id_libre(&g, "otro/lib.ts", "zeta"),
    );
    // El nombre importado directo no cambia: firme por nombre único.
    firme_a(
        &g,
        &id_de(&g, "src/usa.ts", "porDirecto"),
        &id_libre(&g, "otro/lib.ts", "eta"),
    );
    // Especificador externo con certeza (declarado y no propio): no se
    // une a nada, ni firme ni ambiguo.
    sin_arista_a(
        &g,
        &id_de(&g, "src/usa.ts", "porExterno"),
        &id_libre(&g, "otro/lib.ts", "omikron"),
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_trampas_que_resuelven_siguen_firmes() {
    const MOD: &str = "export function iota(x: any) { return x; }\n\
                       export function lamda(x: any) { return x; }\n\
                       export function muu(x: any) { return x; }\n\
                       export function nuu(x: any) { return x; }\n";
    const OTRO: &str = "export function iota(x: any) { return x; }\n\
                        export function lamda(x: any) { return x; }\n\
                        export function muu(x: any) { return x; }\n\
                        export function nuu(x: any) { return x; }\n\
                        export function xi(x: any) { return x; }\n";
    const BARRIL: &str = "export * from \"./mod\";\n";
    const TABLA: &str = "export function xi(x: any) { return x; }\n\
                         export const APIF = { xi };\n";
    const USA: &str = "import * as ns from \"./mod\";\n\
                       import * as barril from \"./barril\";\n\
                       import { APIF } from \"./tabla\";\n\
                       export function porNs(x: any) { return ns.iota(x); }\n\
                       export function porBarril(x: any) { return barril.lamda(x); }\n\
                       export async function porAwait(x: any) { return (await import(\"./mod\")).muu(x); }\n\
                       export function porThen(x: any) { return import(\"./mod\").then((m: any) => m.nuu(x)); }\n\
                       export function porTabla(x: any) { return APIF.xi(x); }\n";
    let ficheros = vec![
        ("src/mod.ts", MOD),
        ("src/otro.ts", OTRO),
        ("src/barril.ts", BARRIL),
        ("src/tabla.ts", TABLA),
        ("src/usa.ts", USA),
    ];
    let dir = arbol_tmp(
        "ts-sinarchivo-resuelven",
        {
            let mut v = vec![("package.json", PKG)];
            v.extend(ficheros.iter().copied());
            v
        },
    );
    let g = grafo_ts(&dir, ficheros, "src/usa.ts:porNs");
    for (uso, nombre, archivo) in [
        ("porNs", "iota", "src/mod.ts"),
        ("porBarril", "lamda", "src/mod.ts"),
        ("porAwait", "muu", "src/mod.ts"),
        ("porThen", "nuu", "src/mod.ts"),
        ("porTabla", "xi", "src/tabla.ts"),
    ] {
        let dueno = id_de(&g, "src/usa.ts", uso);
        firme_a(&g, &dueno, &id_libre(&g, archivo, nombre));
        if archivo != "src/otro.ts" {
            sin_arista_a(&g, &dueno, &id_libre(&g, "src/otro.ts", nombre));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ PY

fn config_py() -> Config {
    let mut cfg = config_python();
    cfg.root_decorators.insert("raiz".to_owned());
    cfg
}

#[test]
fn py_control_import_sin_modulo_no_une() {
    // Control: Python ya no unía este caso — un import absoluto sin
    // ningún prefijo del proyecto no produce arista; el uso real
    // importado del módulo propio sigue firme.
    const SRV: &str = "def deploy_p():\n    return 1\n";
    const USA: &str = "from genmod import Fdep\n\
                       from pk.srv import deploy_p\n\n\n\
                       def por_sin():\n    return Fdep.deploy_p()\n\n\n\
                       def usa_real():\n    return deploy_p()\n";
    let g = build(
        &hechos_python(vec![
            ("pk/__init__.py", ""),
            ("pk/srv.py", SRV),
            ("uso.py", USA),
        ]),
        &config_python(),
    );
    let destino = id_libre(&g, "pk/srv.py", "deploy_p");
    sin_arista_a(&g, &id_de(&g, "uso.py", "por_sin"), &destino);
    firme_a(&g, &id_de(&g, "uso.py", "usa_real"), &destino);
}

#[test]
fn py_trampa_metodo_de_clase_sigue_firme() {
    // Trampa del método de clase como destino: solo cambian los
    // destinos de nivel superior. En TypeScript el método no es un
    // símbolo del grafo, así que el predicado compartido
    // (`es_objetivo_tras_punto`) se verifica en Python, donde el
    // método sí lo es: `c.labra_p()` sigue firme al método.
    const MOD: &str = "class CosaP:\n    def labra_p(self):\n        return 1\n\n    @staticmethod\n    def estatico_p():\n        return 2\n\n    def hace_p(self):\n        return self.labra_p()\n";
    const USA: &str = "from pk.mod import CosaP\n\n\n\
                       @raiz\ndef por_instancia(c):\n    return c.labra_p()\n\n\n\
                       @raiz\ndef por_clase():\n    return CosaP.estatico_p()\n";
    let ficheros = vec![("pk/mod.py", MOD), ("uso.py", USA)];
    let mut hechos_py: BTreeMap<String, mcview_facts::FileFacts> = BTreeMap::new();
    for (rel, src) in &ficheros {
        hechos_py.insert(rel.to_string(), mcview_extract::extract_python(src));
    }
    hechos_py.insert("pk/__init__.py".into(), mcview_extract::extract_python(""));
    let g = build(&hechos_py, &config_py());
    firme_a(
        &g,
        &id_de(&g, "uso.py", "por_instancia"),
        &id_de(&g, "pk/mod.py", "labra_p"),
    );
}

// ------------------------------------------------------------------ GO

fn config_go(root: &Path) -> Config {
    let mut cfg = config_python();
    cfg.language = "go".to_owned();
    cfg.root = root.to_path_buf();
    cfg.product_dirs = vec!["".to_owned()];
    cfg
}

#[test]
fn go_control_import_sin_paquete_no_une() {
    // Control: Go ya dejaba ambiguo este caso — un selector sobre un
    // paquete importado que no resuelve a ningún directorio del
    // proyecto no produce arista; el import correcto sí es firme.
    const HELLO: &str = "package hello\n\nfunc DeployG() {}\n";
    const SIN: &str = "package user\n\nimport h \"example.com/m/pkg/noexiste\"\n\nfunc Usa() { h.DeployG() }\n";
    const BIEN: &str = "package otro\n\nimport h \"example.com/m/pkg/hello\"\n\nfunc UsaBien() { h.DeployG() }\n";
    let dir = arbol_tmp(
        "go-sinarchivo",
        vec![
            ("go.mod", "module example.com/m\n\ngo 1.21\n"),
            ("pkg/hello/hello.go", HELLO),
            ("pkg/user/user.go", SIN),
            ("pkg/otro/otro.go", BIEN),
        ],
    );
    let mut hechos_go: BTreeMap<String, mcview_facts::FileFacts> = BTreeMap::new();
    for (rel, src) in [
        ("pkg/hello/hello.go", HELLO),
        ("pkg/user/user.go", SIN),
        ("pkg/otro/otro.go", BIEN),
    ] {
        hechos_go.insert(
            rel.to_owned(),
            mcview_extract::extract_go(src).unwrap_or_else(|| panic!("{rel}: extract_go")),
        );
    }
    let g = build(&hechos_go, &config_go(&dir));
    let destino = id_libre(&g, "pkg/hello/hello.go", "DeployG");
    sin_arista_a(&g, &id_de(&g, "pkg/user/user.go", "Usa"), &destino);
    firme_a(&g, &id_de(&g, "pkg/otro/otro.go", "UsaBien"), &destino);
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ Rust

#[test]
fn rust_control_receptor_tipado_no_firma_la_libre() {
    // Control: Rust ya resolvía bien el caso tras un punto — el
    // receptor tipado nombra al método y la libre homónima nunca va
    // firme por ahí; la llamada pelada a la libre sí es firme.
    const TIPOS: &str = "pub struct CajaF { pub ok: bool }\n\
                         impl CajaF {\n    \
                             pub fn dobla_f(&self) -> i32 { 2 }\n\
                         }\n\
                         pub fn dobla_f() -> i32 { 99 }\n\
                         pub fn sola_f() -> i32 { 7 }\n";
    const USO: &str = "use crate::tipos::{sola_f, CajaF};\n\
                       pub fn por_metodo(c: CajaF) -> i32 { c.dobla_f() }\n\
                       pub fn por_libre() -> i32 { sola_f() }\n\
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
        aristas(&g, &por_metodo).contains(&id_metodo(&g, "crates/fx/src/tipos.rs", "dobla_f")),
        "c.dobla_f() llega al método, aristas: {:?}",
        aristas(&g, &por_metodo)
    );
    assert!(
        !firmes(&g, &por_metodo).contains(&id_libre(&g, "crates/fx/src/tipos.rs", "dobla_f")),
        "la libre dobla_f no recibe el acceso c.dobla_f() firme"
    );
    firme_a(
        &g,
        &id_de(&g, "crates/fx/src/uso.rs", "por_libre"),
        &id_libre(&g, "crates/fx/src/tipos.rs", "sola_f"),
    );
}
