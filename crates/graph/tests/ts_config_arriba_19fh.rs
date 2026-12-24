//! Candados T-RUST-19FH (nivel grafo): con la raíz medida en una
//! subcarpeta (`root = "src"`), el `tsconfig.json`/`jsconfig.json` y el
//! `package.json` de arriba —hasta la carpeta del `mcview.toml`, nunca
//! más allá— se leen igual que los de dentro: `paths`, `baseUrl`,
//! `extends`, dependencias externas, `imports` (`#…`) y nombres de
//! paquetes propios. Nada de fuera de la raíz entra al grafo. Solo API
//! previa al fix (`build` + `Config`), así que en main los casos de
//! resolución caen por aserción sobre aristas/DEAD, no por compilación.
//!
//! Fixtures con nombres inventados: `u.ts` importa `{ f }` desde
//! `@/x/a` y hay otra `f` en `y/a.ts`.

mod common;
use common::*;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mcview_facts::Config;
use mcview_graph::build;

const U: &str = "import { f } from \"@/x/a\";\nexport function u() { return f(); }\n";
const A: &str = "export function f() { return 1; }\n";
const B: &str = "export function f() { return 2; }\n";
const TSCONFIG_ARRIBA: &str =
    "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"./src/*\"]}}}";

fn arbol_tmp19fh(nom: &str, ficheros: Vec<(&str, &str)>) -> Dir {
    let dir = fixture(nom);
    for (rel, contenido) in ficheros {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(p, contenido).expect("write");
    }
    dir
}

/// Config con la raíz medida en `raiz_abs` (una subcarpeta de
/// `<proyecto>`) y el techo de búsqueda en `<proyecto>` —la carpeta
/// del `mcview.toml`, T-RUST-19FH—, salvo `con_techo = false`.
fn cfg_bajo_en(proyecto: &Path, raiz_abs: &Path, con_techo: bool) -> Config {
    let mut c = config_en(
        raiz_abs,
        vec![("bin", vec!["u.ts:2:u".to_owned()])],
    );
    if con_techo {
        c.config_dir = Some(proyecto.to_path_buf());
    }
    c
}

fn grafo19fh(
    proyecto: &Path,
    raiz_abs: &Path,
    ficheros: Vec<(&str, &str)>,
) -> mcview_graph::Graph {
    build(
        &hechos(ficheros),
        &cfg_bajo_en(proyecto, raiz_abs, true),
    )
}

fn aristas_de19fh(g: &mcview_graph::Graph, dueno: &str) -> BTreeSet<String> {
    g.edges.get(dueno).cloned().unwrap_or_default()
}

fn solo_a_x(g: &mcview_graph::Graph) {
    let dueno = "u.ts:2:u";
    let id_x = "x/a.ts:1:f";
    let id_y = "y/a.ts:1:f";
    assert_eq!(
        aristas_de19fh(g, dueno),
        BTreeSet::from([id_x.to_owned()]),
        "la arista va solo a x/a, aristas de {dueno}: {:?}",
        aristas_de19fh(g, dueno)
    );
    assert!(
        g.strong_edges
            .get(dueno)
            .is_some_and(|v| v.contains(&id_x.to_owned())),
        "destino único ⇒ arista firme, fuertes de {dueno}: {:?}",
        g.strong_edges.get(dueno)
    );
    let muertos = dead(g);
    assert!(!muertos.contains(id_x), "x/a vive, DEAD trae {muertos:?}");
    assert!(muertos.contains(id_y), "la homónima de y/a sigue DEAD, DEAD trae {muertos:?}");
}

fn ambas_vivas19fh(g: &mcview_graph::Graph) {
    let aristas = aristas_de19fh(g, "u.ts:2:u");
    assert!(
        aristas.contains("x/a.ts:1:f") && aristas.contains("y/a.ts:1:f"),
        "sin alias aplicado el nombre abraza a ambas, aristas: {aristas:?}"
    );
    let muertos = dead(g);
    assert!(
        !muertos.contains("y/a.ts:1:f"),
        "sin alias aplicado y/a sigue viva, DEAD trae {muertos:?}"
    );
}

fn limpia19fh(dir: &Dir) {
    let _ = std::fs::remove_dir_all(dir);
}

/// El principal de «Why»: `tsconfig.json` un nivel sobre `root = "src"`.
#[test]
fn alias_del_tsconfig_de_arriba_resuelve_solo_a_x() {
    let dir = arbol_tmp19fh(
        "19fh-principal",
        vec![
            ("tsconfig.json", TSCONFIG_ARRIBA),
            ("package.json", "{\"name\":\"repro19fh\"}\n"),
            ("src/u.ts", U),
            ("src/x/a.ts", A),
            ("src/y/a.ts", B),
        ],
    );
    let raiz = dir.join("src");
    let g = grafo19fh(
        &dir,
        &raiz,
        vec![("u.ts", U), ("x/a.ts", A), ("y/a.ts", B)],
    );
    solo_a_x(&g);
    limpia19fh(&dir);
}

/// `baseUrl` de arriba sin `paths`: el bare cuelga del baseUrl de arriba.
#[test]
fn base_url_de_arriba_resuelve_el_bare() {
    const U_BARE: &str = "import { f } from \"x/a\";\nexport function u() { return f(); }\n";
    let dir = arbol_tmp19fh(
        "19fh-baseurl",
        vec![
            ("tsconfig.json", "{\"compilerOptions\": {\"baseUrl\": \"src\"}}\n"),
            ("src/u.ts", U_BARE),
            ("src/x/a.ts", A),
            ("src/y/a.ts", B),
        ],
    );
    let raiz = dir.join("src");
    let g = grafo19fh(
        &dir,
        &raiz,
        vec![("u.ts", U_BARE), ("x/a.ts", A), ("y/a.ts", B)],
    );
    solo_a_x(&g);
    limpia19fh(&dir);
}

/// `extends` desde adentro hacia un archivo de arriba: los `paths` de
/// la base se calculan desde donde vive la base.
#[test]
fn extends_desde_adentro_apunta_al_de_arriba() {
    let dir = arbol_tmp19fh(
        "19fh-extends",
        vec![
            (
                "tsconfig.base.json",
                "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"./src/*\"]}}}",
            ),
            ("src/tsconfig.json", "{\"extends\": \"../tsconfig.base.json\"}\n"),
            ("src/u.ts", U),
            ("src/x/a.ts", A),
            ("src/y/a.ts", B),
        ],
    );
    let raiz = dir.join("src");
    let g = grafo19fh(
        &dir,
        &raiz,
        vec![("u.ts", U), ("x/a.ts", A), ("y/a.ts", B)],
    );
    solo_a_x(&g);
    limpia19fh(&dir);
}

/// El `jsconfig.json` de arriba vale igual que el tsconfig.
#[test]
fn jsconfig_de_arriba_resuelve_el_alias() {
    let dir = arbol_tmp19fh(
        "19fh-jsconfig",
        vec![
            ("jsconfig.json", TSCONFIG_ARRIBA),
            ("src/u.ts", U),
            ("src/x/a.ts", A),
            ("src/y/a.ts", B),
        ],
    );
    let raiz = dir.join("src");
    let g = grafo19fh(
        &dir,
        &raiz,
        vec![("u.ts", U), ("x/a.ts", A), ("y/a.ts", B)],
    );
    solo_a_x(&g);
    limpia19fh(&dir);
}

/// Trampa: un alias que apunta fuera de la raíz no resuelve a un
/// homónimo de dentro (ni entra en pánico): queda el pase por nombre.
#[test]
fn alias_que_apunta_fuera_no_elige_un_homologo_de_adentro() {
    const U_TILDE: &str = "import { f } from \"~/x/a\";\nexport function u() { return f(); }\n";
    let dir = arbol_tmp19fh(
        "19fh-fuera",
        vec![
            (
                "tsconfig.json",
                "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"~/*\": [\"./lib/*\"]}}}",
            ),
            ("src/u.ts", U_TILDE),
            ("src/x/a.ts", A),
            ("src/y/a.ts", B),
        ],
    );
    let raiz = dir.join("src");
    let g = grafo19fh(
        &dir,
        &raiz,
        vec![("u.ts", U_TILDE), ("x/a.ts", A), ("y/a.ts", B)],
    );
    ambas_vivas19fh(&g);
    limpia19fh(&dir);
}

/// Trampa: sin `mcview.toml` (config armada a mano, raíz implícita) no
/// se sube sobre la raíz medida aunque haya un tsconfig arriba.
#[test]
fn sin_toml_no_se_sube_sobre_la_raiz() {
    let dir = arbol_tmp19fh(
        "19fh-sintecho",
        vec![
            ("tsconfig.json", TSCONFIG_ARRIBA),
            ("src/u.ts", U),
            ("src/x/a.ts", A),
            ("src/y/a.ts", B),
        ],
    );
    let raiz: PathBuf = dir.join("src");
    let mut c = config_en(&raiz, vec![("bin", vec!["u.ts:2:u".to_owned()])]);
    c.config_dir = None;
    let g = build(&hechos(vec![("u.ts", U), ("x/a.ts", A), ("y/a.ts", B)]), &c);
    ambas_vivas19fh(&g);
    limpia19fh(&dir);
}

/// Punto 2 · dependencias: el `package.json` de arriba declara `zod`;
/// el import no se atribuye al `z` propio aunque un manifiesto de
/// adentro (sin dependencias) esté más cerca del archivo.
#[test]
fn dependencias_del_package_de_arriba_son_externas() {
    const OWN: &str = "export function z(x: number) { return x; }\n";
    const DIR_T: &str = "import { z } from \"zod\";\nexport function u() { return z(1); }\n";
    let dir = arbol_tmp19fh(
        "19fh-dep-arriba",
        vec![
            (
                "package.json",
                "{\"name\":\"repro19fh\",\"dependencies\":{\"zod\":\"^3.0.0\"}}\n",
            ),
            ("src/package.json", "{\"name\":\"interno\"}\n"),
            ("src/own.ts", OWN),
            ("src/dir.ts", DIR_T),
        ],
    );
    let raiz = dir.join("src");
    let mut c = cfg_bajo_en(&dir, &raiz, true);
    c.surfaces = std::collections::BTreeMap::from([(
        "bin".to_owned(),
        vec!["dir.ts:2:u".to_owned()],
    )]);
    let g = build(&hechos(vec![("own.ts", OWN), ("dir.ts", DIR_T)]), &c);
    assert!(
        aristas_de19fh(&g, "dir.ts:2:u").is_empty(),
        "zod declarado arriba no llega al homólogo: {:?}",
        aristas_de19fh(&g, "dir.ts:2:u")
    );
    assert!(
        dead(&g).contains("own.ts:1:z"),
        "el z propio sigue DEAD, DEAD trae {:?}",
        dead(&g)
    );
    limpia19fh(&dir);
}

/// Punto 2 · `imports`: el `#lib/…` del `package.json` de arriba
/// resuelve contra su propia carpeta y aterriza bajo la raíz.
#[test]
fn imports_del_package_de_arriba_resuelven() {
    const PAGE: &str = "import { f } from \"#lib/a\";\nexport function u() { return f(); }\n";
    let dir = arbol_tmp19fh(
        "19fh-imports-arriba",
        vec![
            (
                "package.json",
                "{\"imports\": {\"#lib/*\": \"./src/lib/*\"}}\n",
            ),
            ("src/app/page.ts", PAGE),
            ("src/lib/a.ts", A),
            ("src/lib/b.ts", B),
        ],
    );
    let raiz = dir.join("src");
    let mut c = cfg_bajo_en(&dir, &raiz, true);
    c.surfaces = std::collections::BTreeMap::from([(
        "bin".to_owned(),
        vec!["app/page.ts:2:u".to_owned()],
    )]);
    let g = build(
        &hechos(vec![
            ("app/page.ts", PAGE),
            ("lib/a.ts", A),
            ("lib/b.ts", B),
        ]),
        &c,
    );
    assert_eq!(
        aristas_de19fh(&g, "app/page.ts:2:u"),
        BTreeSet::from(["lib/a.ts:1:f".to_owned()]),
        "el # de arriba va solo a lib/a: {:?}",
        aristas_de19fh(&g, "app/page.ts:2:u")
    );
    assert!(dead(&g).contains("lib/b.ts:1:f"), "DEAD trae {:?}", dead(&g));
    limpia19fh(&dir);
}

/// Trampa monorepo: un paquete propio con `package.json` hermano de la
/// raíz medida nunca vuelve externo por la dependencia declarada arriba.
#[test]
fn paquete_propio_hermano_no_es_externo_por_el_de_arriba() {
    const U_ORG: &str = "import { f } from \"@org/lib\";\nexport function u() { return f(); }\n";
    let dir = arbol_tmp19fh(
        "19fh-hermano",
        vec![
            (
                "package.json",
                "{\"name\":\"raiz19fh\",\"dependencies\":{\"@org/lib\":\"^1.0.0\"}}\n",
            ),
            ("packages/lib/package.json", "{\"name\":\"@org/lib\"}\n"),
            ("apps/web/src/own.ts", A),
            ("apps/web/src/u.ts", U_ORG),
        ],
    );
    let raiz = dir.join("apps/web/src");
    let mut c = cfg_bajo_en(&dir, &raiz, true);
    c.surfaces = std::collections::BTreeMap::from([(
        "bin".to_owned(),
        vec!["u.ts:2:u".to_owned()],
    )]);
    let g = build(&hechos(vec![("own.ts", A), ("u.ts", U_ORG)]), &c);
    assert!(
        aristas_de19fh(&g, "u.ts:2:u").contains("own.ts:1:f"),
        "@org/lib es propio: el uso llega a f, aristas: {:?}",
        aristas_de19fh(&g, "u.ts:2:u")
    );
    limpia19fh(&dir);
}

/// Punto 2 · nombres propios: el `name` del `package.json` ancestro
/// protege a ese mismo paquete (autorreferencia) de volverse externo.
#[test]
fn el_nombre_del_package_ancestro_no_es_externo() {
    const OWN: &str = "export function z(x: number) { return x; }\n";
    const DIR_T: &str = "import { z } from \"zod\";\nexport function u() { return z(1); }\n";
    let dir = arbol_tmp19fh(
        "19fh-autonombre",
        vec![
            (
                "package.json",
                "{\"name\":\"zod\",\"dependencies\":{\"zod\":\"^3.0.0\"}}\n",
            ),
            ("src/own.ts", OWN),
            ("src/dir.ts", DIR_T),
        ],
    );
    let raiz = dir.join("src");
    let mut c = cfg_bajo_en(&dir, &raiz, true);
    c.surfaces = std::collections::BTreeMap::from([(
        "bin".to_owned(),
        vec!["dir.ts:2:u".to_owned()],
    )]);
    let g = build(&hechos(vec![("own.ts", OWN), ("dir.ts", DIR_T)]), &c);
    assert!(
        aristas_de19fh(&g, "dir.ts:2:u").contains("own.ts:1:z"),
        "zod es el nombre del paquete ancestro: llega al homólogo, aristas: {:?}",
        aristas_de19fh(&g, "dir.ts:2:u")
    );
    limpia19fh(&dir);
}

/// Trampa grafo por partes: la configuración sale del disco, así que un
/// subconjunto de hechos da lo mismo que el conjunto completo.
#[test]
fn grafo_por_partes_ve_el_tsconfig_de_arriba_igual() {
    let dir = arbol_tmp19fh(
        "19fh-partes",
        vec![
            ("tsconfig.json", TSCONFIG_ARRIBA),
            ("src/u.ts", U),
            ("src/x/a.ts", A),
            ("src/y/a.ts", B),
        ],
    );
    let raiz = dir.join("src");
    let completo = grafo19fh(
        &dir,
        &raiz,
        vec![("u.ts", U), ("x/a.ts", A), ("y/a.ts", B)],
    );
    let parcial = grafo19fh(&dir, &raiz, vec![("u.ts", U), ("x/a.ts", A)]);
    assert_eq!(
        aristas_de19fh(&completo, "u.ts:2:u"),
        aristas_de19fh(&parcial, "u.ts:2:u"),
        "por partes y completo deben dar lo mismo"
    );
    solo_a_x(&completo);
    limpia19fh(&dir);
}

/// Trampa caché del grafo: una construcción nueva relee el tsconfig de
/// arriba; si el mapeo cambia, la arista cambia con él.
#[test]
fn si_cambia_el_tsconfig_de_arriba_la_construccion_nueva_lo_ve() {
    const U_A: &str = "import { f } from \"@/a\";\nexport function u() { return f(); }\n";
    let dir = arbol_tmp19fh(
        "19fh-cambio",
        vec![
            (
                "tsconfig.json",
                "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"./src/x/*\"]}}}",
            ),
            ("src/u.ts", U_A),
            ("src/x/a.ts", A),
            ("src/y/a.ts", B),
        ],
    );
    let raiz = dir.join("src");
    let antes = grafo19fh(
        &dir,
        &raiz,
        vec![("u.ts", U_A), ("x/a.ts", A), ("y/a.ts", B)],
    );
    solo_a_x(&antes);
    std::fs::write(
        dir.join("tsconfig.json"),
        "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"./src/y/*\"]}}}",
    )
    .expect("rewrite tsconfig de arriba");
    let despues = grafo19fh(
        &dir,
        &raiz,
        vec![("u.ts", U_A), ("x/a.ts", A), ("y/a.ts", B)],
    );
    assert_eq!(
        aristas_de19fh(&despues, "u.ts:2:u"),
        BTreeSet::from(["y/a.ts:1:f".to_owned()]),
        "con el mapeo nuevo la arista va solo a y/a: {:?}",
        aristas_de19fh(&despues, "u.ts:2:u")
    );
    assert!(
        dead(&despues).contains("x/a.ts:1:f"),
        "x/a queda DEAD, DEAD trae {:?}",
        dead(&despues)
    );
    limpia19fh(&dir);
}
