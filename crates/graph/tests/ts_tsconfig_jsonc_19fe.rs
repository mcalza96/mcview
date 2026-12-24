//! Candados T-RUST-19FE (nivel grafo): el `tsconfig.json`/`jsconfig.json`
//! se lee como lo lee TypeScript — comentarios `//` y `/* */`, comas
//! finales y BOM (Do 1); `extends` como lista con el último que define
//! mandando por campo (Do 2); un comentario sin cerrar no resuelve pero
//! tampoco cuelga ni entra en pánico (Do 3 y trampas). Los hechos entran
//! por el extractor real (`extract_typescript`) y el grafo se arma con
//! `build`: solo API previa al fix, así que en main caen por aserción
//! sobre DEAD/aristas, no por compilación.
//!
//! Fixtures con nombres inventados que replican el patrón del ticket: una
//! página que importa `{ f }` desde `@/lib/a` con otra `f` en `lib/b`.

mod common;
use common::*;

use std::collections::BTreeSet;
use std::path::Path;

use mcview_graph::build;

const PAGE: &str = "import { f } from \"@/lib/a\";\n\
                    export function page() {\n\
                    \treturn f();\n\
                    }\n";
const LIB_A: &str = "export function f() {\n\treturn 1;\n}\n";
const LIB_B: &str = "export function f() {\n\treturn 2;\n}\n";

fn arbol(nom: &str, ficheros: Vec<(&str, &str)>) -> Dir {
    let dir = fixture(nom);
    for (rel, contenido) in ficheros {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(p, contenido).expect("write");
    }
    dir
}

fn grafo(dir: &Path, extra: Vec<(&str, &str)>) -> mcview_graph::Graph {
    let mut ficheros = vec![
        ("src/app/page.tsx", PAGE),
        ("src/lib/a.ts", LIB_A),
        ("src/lib/b.ts", LIB_B),
    ];
    ficheros.extend(extra);
    build(
        &hechos(ficheros),
        &config_en(
            dir,
            vec![("bin", vec!["src/app/page.tsx:page".to_owned()])],
        ),
    )
}

fn solo_a_lib_a(g: &mcview_graph::Graph, pagina: &str, a: &str, b: &str) {
    let dueno = format!("{pagina}:2:page");
    let id_a = format!("{a}:1:f");
    let id_b = format!("{b}:1:f");
    let aristas: BTreeSet<String> = g.edges.get(&dueno).cloned().unwrap_or_default();
    assert_eq!(
        aristas,
        BTreeSet::from([id_a.clone()]),
        "arista solo a lib/a, aristas de {dueno}: {aristas:?}"
    );
    assert!(
        g.strong_edges
            .get(&dueno)
            .is_some_and(|v| v.contains(&id_a)),
        "destino único ⇒ arista firme, fuertes de {dueno}: {:?}",
        g.strong_edges.get(&dueno)
    );
    let muertos = dead(g);
    assert!(
        !muertos.contains(&id_a),
        "lib/a vive, DEAD trae {muertos:?}"
    );
    assert!(
        muertos.contains(&id_b),
        "la homónima de lib/b sigue DEAD, DEAD trae {muertos:?}"
    );
}

fn ambas_vivas(g: &mcview_graph::Graph) {
    let muertos = dead(g);
    assert!(
        !muertos.contains("src/lib/b.ts:1:f"),
        "sin alias aplicado ambas quedan vivas por el pase por nombre, DEAD trae {muertos:?}"
    );
}

/// Do 1 (el principal): `tsconfig.json` con comentarios `//` y `/* */` y
/// comas finales — una de ellas seguida de un comentario antes de `}` —
/// resuelve el alias y el uso es firme solo hacia `lib/a`.
#[test]
fn comentarios_y_comas_finales_resuelven_el_alias() {
    let tsconfig = "{\n\
        // el archivo que genera `tsc --init` trae comentarios\n\
        \"compilerOptions\": {\n\
        \t\"baseUrl\": \".\",\n\
        \t/* los alias del proyecto */\n\
        \t\"paths\": { \"@/*\": [\"src/*\"], }, // coma final tras comentario\n\
        },\n\
        }\n";
    let dir = arbol(
        "jsonc-comentarios",
        vec![
            ("tsconfig.json", tsconfig),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![]);
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Do 1: el `jsconfig.json` comentado resuelve igual que el tsconfig.
#[test]
fn jsconfig_comentado_resuelve_el_alias() {
    let jsconfig = "{\n// js\n\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]}}\n}\n";
    let dir = arbol(
        "jsonc-jsconfig",
        vec![
            ("jsconfig.json", jsconfig),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![]);
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Do 1: un BOM inicial no rompe la lectura.
#[test]
fn bom_inicial_resuelve_el_alias() {
    let tsconfig = "\u{FEFF}{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]}}}";
    let dir = arbol(
        "jsonc-bom",
        vec![
            ("tsconfig.json", tsconfig),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![]);
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Trampa: `//` y `/*` dentro de un string no son comentarios; si la
/// limpieza los cortara, el parseo se rompería y el alias no aplicaría.
#[test]
fn marcadores_dentro_de_un_string_no_son_comentario() {
    let tsconfig = "{\"descripcion\": \"ver https://ejemplo.test/a/*b*/ y //notas\", \
                    \"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]}}}";
    let dir = arbol(
        "jsonc-strings",
        vec![
            ("tsconfig.json", tsconfig),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![]);
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Do 2: con `extends` como lista, `paths` vale el del último que los
/// define. `a.json` apunta `@/*` a `otro/` (señuelo con su propia `f`);
/// `b.json`, el último, a `src/`.
#[test]
fn extends_lista_el_ultimo_paths_manda() {
    let dir = arbol(
        "extends-lista-paths",
        vec![
            (
                "tsconfig.json",
                "{\"extends\": [\"./a.json\", \"./b.json\"]}",
            ),
            (
                "a.json",
                "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"otro/*\"]}}}",
            ),
            (
                "b.json",
                "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]}}}",
            ),
            ("otro/lib/a.ts", LIB_A),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![("otro/lib/a.ts", LIB_A)]);
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let muertos = dead(&g);
    assert!(
        muertos.contains("otro/lib/a.ts:1:f"),
        "el señuelo de a.json no revive, DEAD trae {muertos:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Do 2 por campo: `paths` viene del último que los define (`b.json`, sin
/// `baseUrl`) y el `baseUrl` del anterior que sí lo define (`a.json`).
#[test]
fn extends_lista_define_por_campo() {
    let dir = arbol(
        "extends-lista-campos",
        vec![
            (
                "tsconfig.json",
                "{\"extends\": [\"./a.json\", \"./b.json\"]}",
            ),
            (
                "a.json",
                "{\"compilerOptions\": {\"baseUrl\": \"src\", \"paths\": {\"@/*\": [\"nada/*\"]}}}",
            ),
            ("b.json", "{\"compilerOptions\": {\"paths\": {\"@/*\": [\"*\"]}}}"),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![]);
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Do 2: los `paths` del propio archivo mandan sobre toda la lista.
#[test]
fn lo_propio_manda_sobre_extends_lista() {
    let dir = arbol(
        "extends-lista-propio",
        vec![
            (
                "tsconfig.json",
                "{\"extends\": [\"./a.json\"], \"compilerOptions\": {\"baseUrl\": \".\", \
                 \"paths\": {\"@/*\": [\"src/*\"]}}}",
            ),
            (
                "a.json",
                "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"otro/*\"]}}}",
            ),
            ("otro/lib/a.ts", LIB_A),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![]);
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Trampa: los ciclos de `extends` también a través de listas se cortan;
/// sin `paths` en la cadena cae al pase por nombre y termina.
#[test]
fn ciclo_de_extends_por_lista_no_cuelga() {
    let dir = arbol(
        "extends-lista-ciclo",
        vec![
            ("tsconfig.json", "{\"extends\": [\"./mid.json\"]}"),
            ("mid.json", "{\"extends\": [\"./tsconfig.json\"]}"),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![]);
    ambas_vivas(&g);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Trampa y Do 3: un comentario sin cerrar no entra en pánico; el archivo
/// no se puede leer (el aviso va por stderr y lo cubre el test del CLI),
/// sus alias no aplican y la resolución cae al pase por nombre.
#[test]
fn comentario_sin_cerrar_cae_al_nombre_sin_colgarse() {
    let tsconfig = "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"src/*\"]} /* abierto\n}";
    let dir = arbol(
        "jsonc-sin-cerrar",
        vec![
            ("tsconfig.json", tsconfig),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![]);
    ambas_vivas(&g);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Trampa: el `extends` de paquete conserva su conducta — no se resuelve
/// (nada de `node_modules`) — y los `paths` propios igual aplican.
#[test]
fn extends_de_paquete_conserva_su_conducta() {
    let dir = arbol(
        "extends-paquete",
        vec![
            (
                "tsconfig.json",
                "{\"extends\": \"@acme/base\", \"compilerOptions\": {\"baseUrl\": \".\", \
                 \"paths\": {\"@/*\": [\"src/*\"]}}}",
            ),
            ("src/app/page.tsx", PAGE),
            ("src/lib/a.ts", LIB_A),
            ("src/lib/b.ts", LIB_B),
        ],
    );
    let g = grafo(&dir, vec![]);
    solo_a_lib_a(&g, "src/app/page.tsx", "src/lib/a.ts", "src/lib/b.ts");
    let _ = std::fs::remove_dir_all(&dir);
}
