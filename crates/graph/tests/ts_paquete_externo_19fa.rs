//! Candados T-RUST-19FA (nivel grafo): un nombre importado de un paquete
//! externo con certeza (módulo de Node o declarado en un `package.json`
//! del proyecto sin que ningún `package.json` propio tenga ese nombre) no
//! se atribuye a ningún símbolo propio; en cualquier otro caso, el
//! comportamiento es el de hoy. Los hechos entran por el extractor real y
//! el grafo se arma con `build` sobre un árbol temporal con los
//! `package.json`/`tsconfig.json` en disco: solo API previa al fix, así
//! que en main los casos de supresión caen por aserción sobre
//! aristas/DEAD, no por compilación.

mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcview_graph::build;

const OWN: &str = "export function z(x: number) { return x; }\n\
                   export function pick(x: number) { return x; }\n";
const PKG: &str = "{\"name\":\"raiz\",\"version\":\"1.0.0\",\"dependencies\":{\"zod\":\"^3.0.0\",\"ramda\":\"^0.29.0\",\"lodash\":\"^4.0.0\",\"@scope/pkg\":\"^1.0.0\"}}\n";

fn arbol_tmp(nom: &str, ficheros: Vec<(&str, &str)>) -> Dir {
    let dir = fixture(nom);
    for (rel, contenido) in ficheros {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(p, contenido).expect("write");
    }
    dir
}

fn grafo(dir: &Path, ficheros: Vec<(&str, &str)>, raiz: &str) -> mcview_graph::Graph {
    build(
        &hechos(ficheros),
        &config_en(dir, vec![("bin", vec![raiz.to_owned()])]),
    )
}

fn aristas_de(g: &mcview_graph::Graph, dueno: &str) -> BTreeSet<String> {
    g.edges.get(dueno).cloned().unwrap_or_default()
}

fn sin_aristas(g: &mcview_graph::Graph, destino: &str) {
    let todas: BTreeSet<String> = g.edges.values().flatten().cloned().collect();
    assert!(
        !todas.contains(destino),
        "ninguna arista debería llegar a {destino}, aristas: {todas:?}"
    );
    assert!(
        dead(g).contains(destino),
        "sin usos, {destino} debería estar DEAD, niveles: {:?}",
        nivel(g, destino)
    );
}

fn limpia(dir: &Dir) {
    let _ = std::fs::remove_dir_all(dir);
}

// Do 1 · nombre pelado desde un paquete declarado.
#[test]
fn nombrado_declarado_no_atribuye_al_homologo() {
    const DIR: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
    let dir = arbol_tmp("nombrado", vec![("package.json", PKG), ("src/own.ts", OWN), ("src/dir.ts", DIR)]);
    let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    assert!(
        aristas_de(&g, "src/dir.ts:2:direct").is_empty(),
        "direct no debería tener aristas: {:?}",
        aristas_de(&g, "src/dir.ts:2:direct")
    );
    sin_aristas(&g, "src/own.ts:1:z");
    limpia(&dir);
}

// Do 1 · renombrado: el local no existe en el proyecto; el importado, sí.
#[test]
fn renombrado_declarado_no_atribuye_al_homologo() {
    const TYP: &str = "import { pick as z2 } from \"ramda\";\nexport function ren() { return z2(1); }\n";
    let dir = arbol_tmp("renombrado", vec![("package.json", PKG), ("src/own.ts", OWN), ("src/typ.ts", TYP)]);
    let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/typ.ts", TYP)], "src/typ.ts:2:ren");
    sin_aristas(&g, "src/own.ts:2:pick");
    limpia(&dir);
}

// Do 1 · importación por defecto de un paquete declarado.
#[test]
fn por_defecto_declarado_no_atribuye_al_homologo() {
    const DIR: &str = "import z from \"zod\";\nexport function direct() { return z(1); }\n";
    let dir = arbol_tmp("defecto", vec![("package.json", PKG), ("src/own.ts", OWN), ("src/dir.ts", DIR)]);
    let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    sin_aristas(&g, "src/own.ts:1:z");
    limpia(&dir);
}

// Do 1 · espacio de nombres: ni el miembro ni el subíndice llegan al homólogo.
#[test]
fn espacio_de_nombres_declarado_no_atribuye_al_homologo() {
    const DIR: &str = "import * as R from \"ramda\";\n\
                       export function direct() { return R.pick(1); }\n\
                       export function via_sub() { return R[\"pick\"](1); }\n";
    let dir = arbol_tmp("espacio", vec![("package.json", PKG), ("src/own.ts", OWN), ("src/dir.ts", DIR)]);
    let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    sin_aristas(&g, "src/own.ts:2:pick");
    limpia(&dir);
}

// Do 1 · require desestructurado (pelado y renombrado) y objeto entero.
#[test]
fn require_declarado_no_atribuye_al_homologo() {
    const A: &str = "const { pick } = require(\"ramda\");\nexport function a() { return pick(1); }\n";
    const B: &str = "const { pick: z2 } = require(\"ramda\");\nexport function b() { return z2(1); }\n";
    const C: &str = "const R = require(\"ramda\");\nexport function c() { return R.pick(1); }\n";
    let dir = arbol_tmp("require", vec![
        ("package.json", PKG),
        ("src/own.ts", OWN),
        ("src/a.js", A),
        ("src/b.js", B),
        ("src/c.js", C),
    ]);
    let g = grafo(
        &dir,
        vec![("src/own.ts", OWN), ("src/a.js", A), ("src/b.js", B), ("src/c.js", C)],
        "src/a.js:2:a",
    );
    sin_aristas(&g, "src/own.ts:2:pick");
    limpia(&dir);
}

// Do 1 · reexportación desde un paquete declarado: el blanco es un script
// (tope no exportado), así que sin el fix el sitio de la cláusula lo revive.
#[test]
fn reexport_declarado_no_atribuye_al_homologo() {
    const SCRIPT: &str = "function pick(x: number) { return x; }\n";
    const BARREL: &str = "export { pick } from \"ramda\";\n";
    let dir = arbol_tmp("reexp", vec![("package.json", PKG), ("src/script.ts", SCRIPT), ("src/barrel.ts", BARREL)]);
    let g = grafo(&dir, vec![("src/script.ts", SCRIPT), ("src/barrel.ts", BARREL)], "src/barrel.ts:1:pick");
    sin_aristas(&g, "src/script.ts:1:pick");
    limpia(&dir);
}

// Do 2 · módulo de Node, con prefijo, pelado y con subruta.
#[test]
fn modulo_de_node_no_atribuye_al_homologo() {
    const OWN2: &str = "export function readFileSync(x: string) { return x; }\n\
                        export function readFile(x: string) { return x; }\n";
    const A: &str = "import { readFileSync } from \"node:fs\";\nexport function a() { return readFileSync(\"a\"); }\n";
    const B: &str = "import { readFileSync } from \"fs\";\nexport function b() { return readFileSync(\"a\"); }\n";
    const C: &str = "import { readFile } from \"fs/promises\";\nexport function c() { return readFile(\"a\"); }\n";
    let dir = arbol_tmp("node", vec![("src/own.ts", OWN2), ("src/a.ts", A), ("src/b.ts", B), ("src/c.ts", C)]);
    let g = grafo(&dir, vec![("src/own.ts", OWN2), ("src/a.ts", A), ("src/b.ts", B), ("src/c.ts", C)], "src/a.ts:2:a");
    sin_aristas(&g, "src/own.ts:1:readFileSync");
    sin_aristas(&g, "src/own.ts:2:readFile");
    limpia(&dir);
}

// Do 2 · declarado en un ancestro, no en el package.json más cercano.
#[test]
fn declarado_en_un_ancestro_tambien_es_externo() {
    const DIR: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
    let dir = arbol_tmp("ancestro", vec![
        ("package.json", PKG),
        ("src/package.json", "{\"name\":\"interno\",\"version\":\"1.0.0\"}\n"),
        ("src/own.ts", OWN),
        ("src/deep/dir.ts", DIR),
    ]);
    let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/deep/dir.ts", DIR)], "src/deep/dir.ts:2:direct");
    sin_aristas(&g, "src/own.ts:1:z");
    limpia(&dir);
}

// Do 2 · devDependencies, peerDependencies y optionalDependencies valen.
#[test]
fn declarado_en_dev_peer_u_optional_tambien_es_externo() {
    const DIR: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
    for (campo, valor) in [
        ("devDependencies", "^3.0.0"),
        ("peerDependencies", "^3.0.0"),
        ("optionalDependencies", "^3.0.0"),
    ] {
        let pkg = format!("{{\"name\":\"raiz\",\"{campo}\":{{\"zod\":\"{valor}\"}}}}\n");
        let dir = arbol_tmp(&format!("campo-{campo}"), vec![("package.json", &pkg), ("src/own.ts", OWN), ("src/dir.ts", DIR)]);
        let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
        sin_aristas(&g, "src/own.ts:1:z");
        limpia(&dir);
    }
}

// Do 2 · versiones locales (workspace:/file:/link:/portal:) no son certeza.
#[test]
fn version_local_no_es_certeza_y_queda_como_hoy() {
    const DIR: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
    for (esquema, version) in [
        ("workspace", "workspace:*"),
        ("file", "file:../zod"),
        ("link", "link:../zod"),
        ("portal", "portal:../zod"),
    ] {
        let pkg = format!("{{\"name\":\"raiz\",\"dependencies\":{{\"zod\":\"{version}\"}}}}\n");
        let dir = arbol_tmp(&format!("local-{esquema}"), vec![("package.json", &pkg), ("src/own.ts", OWN), ("src/dir.ts", DIR)]);
        let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
        assert!(
            aristas_de(&g, "src/dir.ts:2:direct").contains("src/own.ts:1:z"),
            "{version}: como hoy debería llegar al homólogo, aristas: {:?}",
            aristas_de(&g, "src/dir.ts:2:direct")
        );
        limpia(&dir);
    }
}

// Do 3 · sin declaración en ningún package.json, todo queda como hoy.
#[test]
fn sin_declaracion_queda_como_hoy() {
    const DIR: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
    let dir = arbol_tmp("sindecl", vec![
        ("package.json", "{\"name\":\"raiz\",\"version\":\"1.0.0\"}\n"),
        ("src/own.ts", OWN),
        ("src/dir.ts", DIR),
    ]);
    let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    assert!(
        aristas_de(&g, "src/dir.ts:2:direct").contains("src/own.ts:1:z"),
        "sin declaración debería quedar como hoy, aristas: {:?}",
        aristas_de(&g, "src/dir.ts:2:direct")
    );
    limpia(&dir);
}

// Trampa monorepo: un package.json propio con ese nombre gana aunque la
// versión declarada parezca externa (`*`, `^1.0.0`).
#[test]
fn nombre_de_paquete_propio_sigue_llegando() {
    const LIB: &str = "export function f() { return 1; }\n";
    const DIR: &str = "import { f } from \"@org/lib\";\nexport function direct() { return f(); }\n";
    let dir = arbol_tmp("monorepo", vec![
        ("package.json", "{\"name\":\"raiz\",\"dependencies\":{\"@org/lib\":\"^1.0.0\"}}\n"),
        ("packages/lib/package.json", "{\"name\":\"@org/lib\",\"version\":\"1.0.0\"}\n"),
        ("packages/lib/src/index.ts", LIB),
        ("apps/web/src/dir.ts", DIR),
    ]);
    let g = grafo(
        &dir,
        vec![("packages/lib/src/index.ts", LIB), ("apps/web/src/dir.ts", DIR)],
        "apps/web/src/dir.ts:2:direct",
    );
    assert!(
        aristas_de(&g, "apps/web/src/dir.ts:2:direct").contains("packages/lib/src/index.ts:1:f"),
        "@org/lib es del proyecto: debería llegar a f, aristas: {:?}",
        aristas_de(&g, "apps/web/src/dir.ts:2:direct")
    );
    limpia(&dir);
}

// Trampa subrutas: lodash/fp es de lodash; @scope/pkg/sub es de @scope/pkg.
#[test]
fn subrutas_pertenecen_al_paquete_declarado() {
    const OWN2: &str = "export function fp(x: number) { return x; }\n\
                        export function sub(x: number) { return x; }\n";
    const A: &str = "import { fp } from \"lodash/fp\";\nexport function a() { return fp(1); }\n";
    const B: &str = "import { sub } from \"@scope/pkg/sub\";\nexport function b() { return sub(1); }\n";
    let dir = arbol_tmp("subrutas", vec![("package.json", PKG), ("src/own.ts", OWN2), ("src/a.ts", A), ("src/b.ts", B)]);
    let g = grafo(&dir, vec![("src/own.ts", OWN2), ("src/a.ts", A), ("src/b.ts", B)], "src/a.ts:2:a");
    sin_aristas(&g, "src/own.ts:1:fp");
    sin_aristas(&g, "src/own.ts:2:sub");
    limpia(&dir);
}

// Trampa alias de tsconfig que no resuelve: no es un paquete externo.
#[test]
fn alias_de_tsconfig_que_no_resuelve_queda_como_hoy() {
    const TSCONFIG: &str = "{\"compilerOptions\":{\"baseUrl\":\".\",\"paths\":{\"@/lib/*\":[\"./src/lib/*\"]}}}\n";
    const OWN2: &str = "export function f() { return 1; }\n";
    const DIR: &str = "import { f } from \"@/lib/ghost\";\nexport function direct() { return f(); }\n";
    let dir = arbol_tmp("alias-roto", vec![
        ("package.json", PKG),
        ("tsconfig.json", TSCONFIG),
        ("src/own.ts", OWN2),
        ("src/dir.ts", DIR),
    ]);
    let g = grafo(&dir, vec![("src/own.ts", OWN2), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    assert!(
        aristas_de(&g, "src/dir.ts:2:direct").contains("src/own.ts:1:f"),
        "el alias sin resolver queda como hoy, aristas: {:?}",
        aristas_de(&g, "src/dir.ts:2:direct")
    );
    limpia(&dir);
}

// Trampa `imports` (#…) que no resuelve: no es un paquete externo.
#[test]
fn imports_que_no_resuelve_queda_como_hoy() {
    const OWN2: &str = "export function f() { return 1; }\n";
    const DIR: &str = "import { f } from \"#lib/ghost\";\nexport function direct() { return f(); }\n";
    let dir = arbol_tmp("imports-roto", vec![
        ("package.json", "{\"imports\":{\"#lib/*\":\"./src/lib/*\"}}\n"),
        ("src/own.ts", OWN2),
        ("src/dir.ts", DIR),
    ]);
    let g = grafo(&dir, vec![("src/own.ts", OWN2), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    assert!(
        aristas_de(&g, "src/dir.ts:2:direct").contains("src/own.ts:1:f"),
        "el # sin resolver queda como hoy, aristas: {:?}",
        aristas_de(&g, "src/dir.ts:2:direct")
    );
    limpia(&dir);
}

// Trampa alias de tsconfig que tapa el nombre del paquete: gana el alias.
#[test]
fn alias_de_tsconfig_que_tapa_el_nombre_gana() {
    const TSCONFIG: &str = "{\"compilerOptions\":{\"baseUrl\":\".\",\"paths\":{\"zod\":[\"./src/shim.ts\"]}}}\n";
    const SHIM: &str = "export function z(x: number) { return x; }\n";
    const DIR: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
    let dir = arbol_tmp("alias-tapa", vec![
        ("package.json", PKG),
        ("tsconfig.json", TSCONFIG),
        ("src/shim.ts", SHIM),
        ("src/own.ts", OWN),
        ("src/dir.ts", DIR),
    ]);
    let g = grafo(&dir, vec![("src/shim.ts", SHIM), ("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    assert_eq!(
        aristas_de(&g, "src/dir.ts:2:direct"),
        BTreeSet::from(["src/shim.ts:1:z".to_owned()]),
        "el alias gana: la arista va solo al shim"
    );
    limpia(&dir);
}

// Trampa función local: dentro del archivo que importa de zod, la z local
// del mismo archivo sigue recibiendo sus usos.
#[test]
fn la_funcion_local_del_mismo_archivo_sigue_recibiendo() {
    const DIR: &str = "import { z } from \"zod\";\n\
                       function z(x: number) { return x; }\n\
                       export function direct() { return z(1); }\n";
    let dir = arbol_tmp("local", vec![("package.json", PKG), ("src/own.ts", OWN), ("src/dir.ts", DIR)]);
    let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:3:direct");
    assert_eq!(
        aristas_de(&g, "src/dir.ts:3:direct"),
        BTreeSet::from(["src/dir.ts:2:z".to_owned()]),
        "solo la z local del mismo archivo"
    );
    limpia(&dir);
}

// Trampa package.json ausente o inválido: como hoy, sin fallar.
#[test]
fn package_json_invalido_queda_como_hoy() {
    const DIR: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
    let dir = arbol_tmp("invalido", vec![("package.json", "{esto no es json\n"), ("src/own.ts", OWN), ("src/dir.ts", DIR)]);
    let g = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    assert!(
        aristas_de(&g, "src/dir.ts:2:direct").contains("src/own.ts:1:z"),
        "package.json inválido: como hoy, aristas: {:?}",
        aristas_de(&g, "src/dir.ts:2:direct")
    );
    limpia(&dir);
}

// Trampa caché: si cambia el package.json, una construcción nueva lee el
// manifiesto nuevo (nada de memo entre construcciones).
#[test]
fn si_cambia_el_package_json_la_construccion_nueva_lo_ve() {
    const DIR: &str = "import { z } from \"zod\";\nexport function direct() { return z(1); }\n";
    let dir = arbol_tmp("cache", vec![
        ("package.json", "{\"name\":\"raiz\",\"version\":\"1.0.0\"}\n"),
        ("src/own.ts", OWN),
        ("src/dir.ts", DIR),
    ]);
    let antes = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    assert!(aristas_de(&antes, "src/dir.ts:2:direct").contains("src/own.ts:1:z"));
    std::fs::write(dir.join("package.json"), PKG).expect("rewrite");
    let despues = grafo(&dir, vec![("src/own.ts", OWN), ("src/dir.ts", DIR)], "src/dir.ts:2:direct");
    sin_aristas(&despues, "src/own.ts:1:z");
    limpia(&dir);
}

// Trampa grafo por partes: el cálculo sale del disco (package.json), no
// del conjunto de hechos, así que un subconjunto da lo mismo que el todo.
#[test]
fn grafo_por_partes_da_lo_mismo_que_el_completo() {
    const LIB: &str = "export function f() { return 1; }\n";
    const DIR: &str = "import { f } from \"@org/lib\";\nexport function direct() { return f(); }\n";
    const EXTRA: &str = "export function extra() { return 0; }\n";
    let dir = arbol_tmp("partes", vec![
        ("package.json", "{\"name\":\"raiz\",\"dependencies\":{\"@org/lib\":\"^1.0.0\"}}\n"),
        ("packages/lib/package.json", "{\"name\":\"@org/lib\",\"version\":\"1.0.0\"}\n"),
        ("packages/lib/src/index.ts", LIB),
        ("apps/web/src/dir.ts", DIR),
        ("src/extra.ts", EXTRA),
    ]);
    let completo = grafo(
        &dir,
        vec![
            ("packages/lib/src/index.ts", LIB),
            ("apps/web/src/dir.ts", DIR),
            ("src/extra.ts", EXTRA),
        ],
        "apps/web/src/dir.ts:2:direct",
    );
    let parcial = grafo(
        &dir,
        vec![("apps/web/src/dir.ts", DIR), ("packages/lib/src/index.ts", LIB)],
        "apps/web/src/dir.ts:2:direct",
    );
    assert_eq!(
        aristas_de(&completo, "apps/web/src/dir.ts:2:direct"),
        aristas_de(&parcial, "apps/web/src/dir.ts:2:direct"),
        "por partes y completo deben dar lo mismo"
    );
    assert!(
        aristas_de(&parcial, "apps/web/src/dir.ts:2:direct").contains("packages/lib/src/index.ts:1:f"),
        "y @org/lib sigue llegando a f por ser paquete propio"
    );
    limpia(&dir);
}

#[allow(dead_code)]
fn _tipos(_: &BTreeMap<String, String>) {}

// Un nombre local tapa al del paquete: `path` como parámetro, variable
// local o variable de un `for` es otro objeto, y sus miembros siguen
// llegando a los símbolos del proyecto.
#[test]
fn un_nombre_local_que_tapa_al_paquete_conserva_los_usos_de_sus_miembros() {
    const STORE: &str = "export function save() { return 1; }\nexport function flush() { return 2; }\nexport function drop() { return 3; }\nexport function read() { return 4; }\n";
    const USA: &str = "import { z } from \"zod\";\nexport function real() { return z.save(); }\nexport function param(z: any) { return z.save(); }\nexport function anidada(z: any) { return () => z[\"read\"]; }\nexport function ciclo(xs: any[]) { for (const z of xs) { z.flush(); } }\nexport function propia(x: any) { const z = x.y; return z.drop(); }\n";
    let dir = arbol_tmp("tapado", vec![
        ("package.json", PKG),
        ("src/store.ts", STORE),
        ("src/usa.ts", USA),
    ]);
    let archivos = || vec![("src/store.ts", STORE), ("src/usa.ts", USA)];
    let g = grafo(&dir, archivos(), "src/usa.ts:2:real");
    let llega = |quien: &str, a: &str| aristas_de(&g, quien).contains(a);
    assert!(!llega("src/usa.ts:2:real", "src/store.ts:1:save"), "este sí es del paquete");
    assert!(llega("src/usa.ts:3:param", "src/store.ts:1:save"), "parámetro");
    assert!(llega("src/usa.ts:4:anidada", "src/store.ts:4:read"), "función anidada");
    assert!(llega("src/usa.ts:5:ciclo", "src/store.ts:2:flush"), "variable de un for");
    assert!(llega("src/usa.ts:6:propia", "src/store.ts:3:drop"), "variable local");
    limpia(&dir);
}
