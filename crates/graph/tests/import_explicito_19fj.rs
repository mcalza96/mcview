//! Candados T-RUST-19FJ: un import explícito a un módulo/paquete propio
//! manda sobre otra función del mismo nombre. Cada caso trae un
//! homónimo presente y comprueba las dos cosas: la importada gana el
//! uso firme y la homónima no lo tiene. Nombres sintéticos.

mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcview_facts::Config;
use mcview_graph::{build, Graph};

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

fn firme_a(g: &Graph, dueno: &str, destino: &str) {
    assert!(
        firmes(g, dueno).contains(destino),
        "debería ser firme {dueno} -> {destino}, firmes: {:?} aristas: {:?}",
        firmes(g, dueno),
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

fn sin_arista_a(g: &Graph, dueno: &str, destino: &str) {
    assert!(
        !aristas(g, dueno).contains(destino),
        "no debería llegar {dueno} -> {destino}, aristas: {:?}",
        aristas(g, dueno)
    );
}

fn sin_aristas_a(g: &Graph, destino: &str) {
    let todas: BTreeSet<String> = g.edges.values().flatten().cloned().collect();
    assert!(
        !todas.contains(destino),
        "ninguna arista debería llegar a {destino}, aristas: {todas:?}"
    );
}

// ------------------------------------------------------------------ PY

fn config_py() -> Config {
    let mut cfg = config_python();
    cfg.root_decorators.insert("raiz".to_owned());
    cfg
}

fn grafo_py(ficheros: Vec<(&str, &str)>) -> Graph {
    build(&hechos_python(ficheros), &config_py())
}

const PY_IMPL: &str = "def sello(x):\n    return x\n";
const PY_HOMO: &str = "def sello(x):\n    return x\n";

#[test]
fn py_absoluto_importa_firme_y_alias_tambien() {
    let usa = "from pk.dom.impl import sello\n\
               from pk.dom.impl import sello as marca\n\n\n\
               @raiz\ndef usa(x):\n    return sello(x)\n\n\n\
               @raiz\ndef usa_alias(x):\n    return marca(x)\n";
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    let bueno = id_de(&g, "pk/dom/impl.py", "sello");
    let homo = id_de(&g, "otro/homo.py", "sello");
    firme_a(&g, &id_de(&g, "usa.py", "usa"), &bueno);
    firme_a(&g, &id_de(&g, "usa.py", "usa_alias"), &bueno);
    sin_arista_a(&g, &id_de(&g, "usa.py", "usa"), &homo);
    sin_arista_a(&g, &id_de(&g, "usa.py", "usa_alias"), &homo);
}

#[test]
fn py_relativo_un_punto_y_dos_puntos() {
    let usa = "from .impl import sello\n\n\n@raiz\ndef usa(x):\n    return sello(x)\n";
    let usa2 =
        "from ..dom.impl import sello\n\n\n@raiz\ndef usa2(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        ("pk/dom/usa.py", usa),
        ("pk/app/usa2.py", usa2),
    ]);
    let bueno = id_de(&g, "pk/dom/impl.py", "sello");
    let homo = id_de(&g, "otro/homo.py", "sello");
    firme_a(&g, &id_de(&g, "pk/dom/usa.py", "usa"), &bueno);
    firme_a(&g, &id_de(&g, "pk/app/usa2.py", "usa2"), &bueno);
    sin_arista_a(&g, &id_de(&g, "pk/app/usa2.py", "usa2"), &homo);
    let _ = homo;
}

#[test]
fn py_init_define_reexporta_nombrado_y_estrella() {
    let usa = "from pk.dom import sello\n\n\n@raiz\ndef usa(x):\n    return sello(x)\n";
    // Definido en el propio __init__.
    let g = grafo_py(vec![
        ("pk/dom/__init__.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    firme_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "pk/dom/__init__.py", "sello"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "otro/homo.py", "sello"),
    );
    // Cadena de reexporte nombrado por __init__.
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("pk/dom/__init__.py", "from .impl import sello\n"),
        ("otro/homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    firme_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "pk/dom/impl.py", "sello"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "otro/homo.py", "sello"),
    );
    // Cadena de reexporte por `*` en el __init__.
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("pk/dom/__init__.py", "from .impl import *\n"),
        ("otro/homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    firme_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "pk/dom/impl.py", "sello"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "otro/homo.py", "sello"),
    );
}

#[test]
fn py_estrella_directo_firme_y_doble_ambiguo() {
    let usa = "from pk.dom.impl import *\n\n\n@raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    firme_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "pk/dom/impl.py", "sello"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "otro/homo.py", "sello"),
    );
    // Dos módulos importados con `*` declaran el nombre: ambiguo.
    let usa2 = "from pa.mod import *\nfrom pb.mod import *\n\n\n\
                @raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("pa/mod.py", PY_IMPL),
        ("pb/mod.py", PY_HOMO),
        ("usa.py", usa2),
    ]);
    let dueno = id_de(&g, "usa.py", "usa");
    debil_a(&g, &dueno, &id_de(&g, "pa/mod.py", "sello"));
    debil_a(&g, &dueno, &id_de(&g, "pb/mod.py", "sello"));
}

#[test]
fn py_modulo_como_nombre_y_desde_paquete() {
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        (
            "usa.py",
            "import pk.dom.impl as m\n\n\n@raiz\ndef usa(x):\n    return m.sello(x)\n",
        ),
    ]);
    firme_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "pk/dom/impl.py", "sello"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "otro/homo.py", "sello"),
    );
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("pk/dom/__init__.py", ""),
        ("otro/homo.py", PY_HOMO),
        (
            "usa.py",
            "from pk.dom import impl\n\n\n@raiz\ndef usa(x):\n    return impl.sello(x)\n",
        ),
    ]);
    firme_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "pk/dom/impl.py", "sello"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "otro/homo.py", "sello"),
    );
}

#[test]
fn py_trampa_dos_util_y_ruta_completa() {
    let usa = "from util import sello\n\n\n@raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("a/util.py", PY_IMPL),
        ("b/util.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    let dueno = id_de(&g, "usa.py", "usa");
    debil_a(&g, &dueno, &id_de(&g, "a/util.py", "sello"));
    debil_a(&g, &dueno, &id_de(&g, "b/util.py", "sello"));
    // Con la ruta entera, solo uno.
    let usa2 = "from a.util import sello\n\n\n@raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("a/util.py", PY_IMPL),
        ("b/util.py", PY_HOMO),
        ("usa.py", usa2),
    ]);
    firme_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "a/util.py", "sello"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "b/util.py", "sello"),
    );
}

#[test]
fn py_trampa_externo_con_carpeta_propia_homonima() {
    // `externo` no es un módulo del proyecto (no hay externo.py ni
    // __init__): el import no resuelve hacia dentro y nada va firme.
    let usa = "from externo import sello\n\n\n@raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("propio.py", PY_IMPL),
        ("externo/paquete.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    let dueno = id_de(&g, "usa.py", "usa");
    assert!(
        !firmes(&g, &dueno).contains(&id_de(&g, "propio.py", "sello")),
        "el externo no va firme a propio, firmes: {:?}",
        firmes(&g, &dueno)
    );
    assert!(
        !firmes(&g, &dueno).contains(&id_de(&g, "externo/paquete.py", "sello")),
        "el externo no va firme al paquete homónimo, firmes: {:?}",
        firmes(&g, &dueno)
    );
}

#[test]
fn py_trampa_reexportes_en_circulo_terminan() {
    let usa = "from a import sello\n\n\n@raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("a/__init__.py", "from ..b import sello\n"),
        ("b/__init__.py", "from ..a import sello\n"),
        ("homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    sin_aristas_a(&g, &id_de(&g, "homo.py", "sello"));
}

#[test]
fn py_trampa_try_except_no_gana_en_silencio() {
    let usa = "try:\n    from pk.dom.impl import sello\n\
               except ImportError:\n    from otro.homo import sello\n\n\n\
               @raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    let dueno = id_de(&g, "usa.py", "usa");
    debil_a(&g, &dueno, &id_de(&g, "pk/dom/impl.py", "sello"));
    debil_a(&g, &dueno, &id_de(&g, "otro/homo.py", "sello"));
}

#[test]
fn py_trampa_import_dentro_de_funcion() {
    let usa = "@raiz\ndef dentro(x):\n    from pk.dom.impl import sello\n    return sello(x)\n\n\n\
               @raiz\ndef fuera(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    let bueno = id_de(&g, "pk/dom/impl.py", "sello");
    firme_a(&g, &id_de(&g, "usa.py", "dentro"), &bueno);
    let fuera = id_de(&g, "usa.py", "fuera");
    assert!(
        !firmes(&g, &fuera).contains(&bueno),
        "fuera de la función el import no liga, firmes: {:?}",
        firmes(&g, &fuera)
    );
}

#[test]
fn py_type_checking_cuenta_igual() {
    let usa = "from typing import TYPE_CHECKING\n\n\
               if TYPE_CHECKING:\n    from pk.dom.impl import sello\n\n\n\
               @raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    firme_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "pk/dom/impl.py", "sello"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "usa.py", "usa"),
        &id_de(&g, "otro/homo.py", "sello"),
    );
}

#[test]
fn py_sombra_local_tapa_al_import() {
    let usa = "from pk.dom.impl import sello\n\n\n\
               @raiz\ndef por_param(sello):\n    return sello(1)\n\n\n\
               @raiz\ndef por_variable(x):\n    sello = x\n    return sello(1)\n\n\n\
               @raiz\ndef por_anidada(x):\n    def sello(y):\n        return y\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("pk/dom/impl.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    let bueno = id_de(&g, "pk/dom/impl.py", "sello");
    sin_arista_a(&g, &id_de(&g, "usa.py", "por_param"), &bueno);
    sin_arista_a(&g, &id_de(&g, "usa.py", "por_variable"), &bueno);
    let dueno = id_de(&g, "usa.py", "por_anidada");
    assert!(
        !firmes(&g, &dueno).contains(&bueno),
        "la anidada tapa al import (nunca firme), firmes: {:?}",
        firmes(&g, &dueno)
    );
    assert!(
        aristas(&g, &dueno).contains(&id_de(&g, "usa.py", "sello")),
        "la llamada llega a la definición anidada, aristas: {:?}",
        aristas(&g, &dueno)
    );
}

#[test]
fn py_modulo_que_no_declara_no_inventa() {
    let usa = "from pk.dom.impl import sello\n\n\n@raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("pk/dom/impl.py", "def otra(x):\n    return x\n"),
        ("homo.py", PY_HOMO),
        ("usa.py", usa),
    ]);
    sin_aristas_a(&g, &id_de(&g, "homo.py", "sello"));
}

#[test]
fn py_raiz_de_imports_en_subcarpeta() {
    let usa = "from pk.dom.impl import sello\n\n\n@raiz\ndef usa(x):\n    return sello(x)\n";
    let g = grafo_py(vec![
        ("src/pk/dom/impl.py", PY_IMPL),
        ("otro/homo.py", PY_HOMO),
        ("src/app/usa.py", usa),
    ]);
    firme_a(
        &g,
        &id_de(&g, "src/app/usa.py", "usa"),
        &id_de(&g, "src/pk/dom/impl.py", "sello"),
    );
    sin_arista_a(
        &g,
        &id_de(&g, "src/app/usa.py", "usa"),
        &id_de(&g, "otro/homo.py", "sello"),
    );
}

#[test]
fn py_extractor_marca_enlace_y_lista_modulo() {
    let f = mcview_extract::extract_python(
        "from pk.dom.impl import sello as marca\n\n\
         def usa(x):\n    return marca(x)\n\n\
         def otra(sello):\n    return sello(1)\n",
    );
    let sitio = f
        .ref_sites
        .iter()
        .find(|r| r.name == "marca" && r.line == 4)
        .expect("el sitio de marca viaja en los hechos");
    assert!(
        sitio.path.starts_with(mcview_facts::PY_IMPORT_PATH_PREFIX)
            && sitio.path.contains("pk.dom.impl|sello"),
        "marca con su enlace, path: {:?}",
        sitio.path
    );
    let sitio_sombra = f
        .ref_sites
        .iter()
        .find(|r| r.name == "sello" && r.line == 7)
        .expect("el sitio tapado viaja en los hechos");
    assert_eq!(
        sitio_sombra.path, "",
        "el parámetro tapa al import: sin marca, path: {:?}",
        sitio_sombra.path
    );
    assert_eq!(
        f.py_imports,
        vec![mcview_facts::PyImport {
            local: "marca".to_owned(),
            imported: "sello".to_owned(),
            spec: "pk.dom.impl".to_owned(),
        }]
    );
}

// ------------------------------------------------------------------ TS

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

const TS_IMPL: &str = "export function sello(x: any) { return x; }\n";
const TS_HOMO: &str = "export function sello(x: any) { return x; }\n";
const TS_INDICE: &str = "export { sello } from \"./impl\";\n";
const TS_USA: &str = "import { sello } from \"@m/dom\";\n\
                      export function usa(x: any) { return sello(x); }\n";

#[test]
fn ts_paquete_propio_entrada_existente_y_reexporte() {
    let dir = arbol_tmp(
        "ts-pkg-entrada",
        vec![
            (
                "packages/dom/package.json",
                "{\"name\":\"@m/dom\",\"exports\":{\".\":\"./src/index.ts\"}}\n",
            ),
            ("packages/dom/src/index.ts", TS_INDICE),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", TS_USA),
        ],
    );
    let g = grafo_ts(
        &dir,
        vec![
            ("packages/dom/src/index.ts", TS_INDICE),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", TS_USA),
        ],
        "src/usa.ts:2:usa",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/dom/src/impl.ts", "sello"));
    sin_arista_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_paquete_propio_dist_no_versionado_cae_al_alias() {
    let tsconfig = "{\"compilerOptions\":{\"baseUrl\":\".\",\
                    \"paths\":{\"@m/dom\":[\"packages/dom/src/index.ts\"]}}}\n";
    let dir = arbol_tmp(
        "ts-pkg-alias",
        vec![
            ("package.json", "{\"name\":\"raiz\"}\n"),
            ("tsconfig.json", tsconfig),
            (
                "packages/dom/package.json",
                "{\"name\":\"@m/dom\",\"main\":\"dist/index.js\"}\n",
            ),
            ("packages/dom/src/index.ts", TS_INDICE),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", TS_USA),
        ],
    );
    let g = grafo_ts(
        &dir,
        vec![
            ("packages/dom/src/index.ts", TS_INDICE),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", TS_USA),
        ],
        "src/usa.ts:2:usa",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/dom/src/impl.ts", "sello"));
    sin_arista_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_paquete_propio_sin_entrada_ni_alias_cae_a_src_index() {
    let dir = arbol_tmp(
        "ts-pkg-respaldo",
        vec![
            (
                "packages/dom/package.json",
                "{\"name\":\"@m/dom\",\"main\":\"dist/index.js\",\"module\":\"dist/index.mjs\"}\n",
            ),
            ("packages/dom/src/index.ts", TS_INDICE),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", TS_USA),
        ],
    );
    let g = grafo_ts(
        &dir,
        vec![
            ("packages/dom/src/index.ts", TS_INDICE),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", TS_USA),
        ],
        "src/usa.ts:2:usa",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/dom/src/impl.ts", "sello"));
    sin_arista_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_paquete_propio_con_subruta() {
    let usa = "import { sello } from \"@m/dom/impl\";\n\
               export function usa(x: any) { return sello(x); }\n";
    let dir = arbol_tmp(
        "ts-pkg-subruta",
        vec![
            (
                "packages/dom/package.json",
                "{\"name\":\"@m/dom\",\"exports\":{\".\":\"./src/index.ts\",\"./impl\":\"./src/impl.ts\"}}\n",
            ),
            ("packages/dom/src/index.ts", "export const nada = 1;\n"),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", usa),
        ],
    );
    let g = grafo_ts(
        &dir,
        vec![
            ("packages/dom/src/index.ts", "export const nada = 1;\n"),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", usa),
        ],
        "src/usa.ts:2:usa",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/dom/src/impl.ts", "sello"));
    sin_arista_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_paquetes_duplicados_quedan_ambiguos() {
    let dir = arbol_tmp(
        "ts-pkg-duplicado",
        vec![
            (
                "packages/dom/package.json",
                "{\"name\":\"@m/dom\",\"exports\":{\".\":\"./src/index.ts\"}}\n",
            ),
            ("packages/dom/src/index.ts", TS_IMPL),
            (
                "packages/otro/package.json",
                "{\"name\":\"@m/dom\",\"exports\":{\".\":\"./src/index.ts\"}}\n",
            ),
            ("packages/otro/src/index.ts", TS_HOMO),
            ("src/usa.ts", TS_USA),
        ],
    );
    let g = grafo_ts(
        &dir,
        vec![
            ("packages/dom/src/index.ts", TS_IMPL),
            ("packages/otro/src/index.ts", TS_HOMO),
            ("src/usa.ts", TS_USA),
        ],
        "src/usa.ts:2:usa",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    debil_a(&g, &dueno, &id_de(&g, "packages/dom/src/index.ts", "sello"));
    debil_a(&g, &dueno, &id_de(&g, "packages/otro/src/index.ts", "sello"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ts_namespace_de_paquete_propio_firme() {
    let usa = "import * as dom from \"@m/dom\";\n\
               export function usa(x: any) { return dom.sello(x); }\n";
    let dir = arbol_tmp(
        "ts-pkg-namespace",
        vec![
            (
                "packages/dom/package.json",
                "{\"name\":\"@m/dom\",\"exports\":{\".\":\"./src/index.ts\"}}\n",
            ),
            ("packages/dom/src/index.ts", TS_INDICE),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", usa),
        ],
    );
    let g = grafo_ts(
        &dir,
        vec![
            ("packages/dom/src/index.ts", TS_INDICE),
            ("packages/dom/src/impl.ts", TS_IMPL),
            ("otro/homo.ts", TS_HOMO),
            ("src/usa.ts", usa),
        ],
        "src/usa.ts:2:usa",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/dom/src/impl.ts", "sello"));
    sin_arista_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ GO

#[test]
fn go_control_paquete_propio_firme_con_homonimo() {
    let dir = arbol_tmp(
        "go-control",
        vec![
            ("go.mod", "module example.com/m\n\ngo 1.21\n"),
            (
                "pkg/hello/hello.go",
                "package hello\n\nfunc Saluda() string { return \"hola\" }\n",
            ),
            (
                "pkg/homo/homo.go",
                "package homo\n\nfunc Saluda() string { return \"x\" }\n",
            ),
            (
                "pkg/user/user.go",
                "package user\n\nimport h \"example.com/m/pkg/hello\"\n\nfunc Usa() string { return h.Saluda() }\n",
            ),
        ],
    );
    let mut hechos_go: BTreeMap<String, mcview_facts::FileFacts> = BTreeMap::new();
    for (rel, src) in [
        (
            "pkg/hello/hello.go",
            "package hello\n\nfunc Saluda() string { return \"hola\" }\n",
        ),
        (
            "pkg/homo/homo.go",
            "package homo\n\nfunc Saluda() string { return \"x\" }\n",
        ),
        (
            "pkg/user/user.go",
            "package user\n\nimport h \"example.com/m/pkg/hello\"\n\nfunc Usa() string { return h.Saluda() }\n",
        ),
    ] {
        hechos_go.insert(
            rel.to_owned(),
            mcview_extract::extract_go(src).unwrap_or_else(|| panic!("{rel}: extract_go")),
        );
    }
    let mut cfg = config_python();
    cfg.language = "go".to_owned();
    cfg.root = dir.to_path_buf();
    cfg.product_dirs = vec!["".to_owned()];
    let g = build(&hechos_go, &cfg);
    let dueno = id_de(&g, "pkg/user/user.go", "Usa");
    firme_a(&g, &dueno, &id_de(&g, "pkg/hello/hello.go", "Saluda"));
    sin_arista_a(&g, &dueno, &id_de(&g, "pkg/homo/homo.go", "Saluda"));
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ Rust

#[test]
fn rust_control_use_propio_firme_con_homonimo() {
    let mut cfg = config(vec![(
        "bin",
        vec!["crates/fx/src/uso.rs:arrancar".to_owned()],
    )]);
    cfg.language = "rust".to_owned();
    let files: BTreeMap<String, mcview_facts::FileFacts> = [
        ("crates/fx/src/a.rs", "pub fn sola() -> i32 { 1 }\n"),
        ("crates/fx/src/b.rs", "pub fn sola() -> i32 { 2 }\n"),
        (
            "crates/fx/src/uso.rs",
            "use crate::a::sola;\npub fn por_libre() -> i32 { sola() }\npub fn arrancar() -> i32 { por_libre() }\n",
        ),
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
    let dueno = id_de(&g, "crates/fx/src/uso.rs", "por_libre");
    firme_a(&g, &dueno, &id_de(&g, "crates/fx/src/a.rs", "sola"));
    sin_arista_a(&g, &dueno, &id_de(&g, "crates/fx/src/b.rs", "sola"));
}
