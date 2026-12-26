//! T-RUST-19EY (graph): indirect uses through a module-level constant
//! land in `via_uses` (brief information only), never as edges. The
//! module reference from the defining file keeps its pair and gains the
//! real naming line in `const_member_lines`.

mod common;
use common::*;

use std::collections::{BTreeMap, BTreeSet};

use mcview_facts::Config;
use mcview_graph::build;

fn grafo(ficheros: Vec<(&str, &str)>) -> (mcview_graph::Graph, Config) {
    let cfg = config(vec![(
        "raiz",
        vec![
            "src/user.ts:outside".to_owned(),
            "src/table.ts:viaTable".to_owned(),
        ],
    )]);
    let g = build(&hechos(ficheros), &cfg);
    (g, cfg)
}

fn filas(g: &mcview_graph::Graph, target: &str) -> Vec<(String, String, u32, String)> {
    g.via_uses
        .get(target)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|f| (f.symbol.clone(), f.file.clone(), f.line, f.via.clone()))
        .collect()
}

const EJEMPLO: &[(&str, &str)] = &[
    (
        "src/calc.ts",
        "export function compute(x: number) { return x + 1; }\n",
    ),
    (
        "src/table.ts",
        "import { compute } from \"./calc\";\n\
         export const TABLE = { ret: { label: \"r\", run: compute } };\n\
         export function viaTable(k: \"ret\") { return TABLE[k].run(1); }\n",
    ),
    (
        "src/user.ts",
        "import { TABLE } from \"./table\";\n\
         export function outside() { return TABLE.ret.run(2); }\n",
    ),
];

#[test]
fn el_ejemplo_del_ticket_lista_a_via_table_y_outside_con_via() {
    let (g, _cfg) = grafo(EJEMPLO.iter().copied().collect());
    let compute = "src/calc.ts:1:compute";
    assert_eq!(
        filas(&g, compute),
        vec![
            ("viaTable".to_owned(), "src/table.ts".to_owned(), 3, "TABLE".to_owned()),
            ("outside".to_owned(), "src/user.ts".to_owned(), 2, "TABLE".to_owned()),
        ],
        "via_uses de compute: {:?}",
        g.via_uses
    );
    // La línea real donde la tabla nombra a `compute`.
    assert_eq!(
        g.const_member_lines
            .get("src/table.ts")
            .and_then(|m| m.get(compute)),
        Some(&2),
        "líneas de miembro: {:?}",
        g.const_member_lines
    );
    // Sin arista nueva: nadie gana un borde al símbolo por la constante.
    let via_table = "src/table.ts:3:viaTable";
    let outside = "src/user.ts:2:outside";
    for origen in [via_table, outside] {
        assert!(
            !g.edges
                .get(origen)
                .is_some_and(|ds| ds.contains(compute))
                && !g.strong_edges
                    .get(origen)
                    .is_some_and(|ds| ds.contains(compute)),
            "{origen} no debe tener arista a compute"
        );
    }
    // El uso de módulo de siempre sigue ahí (firme, único destino).
    assert!(
        g.strong_module_refs
            .get("src/table.ts")
            .is_some_and(|ds| ds.contains(compute)),
        "module_refs firmes: {:?}",
        g.strong_module_refs
    );
}

#[test]
fn cadena_entre_constantes_y_ciclo_que_termina() {
    let (g, _cfg) = grafo(vec![
        (
            "src/calc.ts",
            "export function compute(x: number) { return x + 1; }\n",
        ),
        (
            "src/table.ts",
            "import { compute } from \"./calc\";\n\
             export const A = { f: compute };\n\
             export const B = { a: A };\n\
             export const C = { b: B };\n\
             export const D = { e: E };\n\
             export const E = { d: D };\n\
             export function viaC() { return C.b.a.f(1); }\n",
        ),
        (
            "src/user.ts",
            "import { C, D } from \"./table\";\n\
             export function outside() { return C.b.a.f(2) + (D ? 1 : 0); }\n",
        ),
    ]);
    let compute = "src/calc.ts:1:compute";
    assert_eq!(
        filas(&g, compute),
        vec![
            ("viaC".to_owned(), "src/table.ts".to_owned(), 7, "C".to_owned()),
            ("outside".to_owned(), "src/user.ts".to_owned(), 2, "C".to_owned()),
        ],
        "via_uses de compute: {:?}",
        g.via_uses
    );
    // El ciclo D→E→D no cuelga y no inventa destinos: D no nombra a
    // `compute` por ninguna cadena, así que `outside` no suma fila por D
    // (la única fila de fuera es la de C, arriba).
    assert!(
        g.via_uses
            .values()
            .flatten()
            .all(|f| f.via == "C" || f.via == "A" || f.via == "B"),
        "vias: {:?}",
        g.via_uses
    );
}

#[test]
fn formas_del_valor_llegan_al_grafo() {
    let (g, _cfg) = grafo(vec![
        (
            "src/calc.ts",
            "export function compute(x: number) { return x + 1; }\n",
        ),
        (
            "src/table.ts",
            "import { compute } from \"./calc\";\n\
             export const L = [compute];\n\
             export const M = new Map([[\"k\", compute]]);\n\
             export const S = \"x\" + compute(1);\n\
             export const SAT = { run: compute } satisfies Record<string, unknown>;\n\
             export const ASC = { run: compute } as const;\n\
             export const ARR = { run: (v: number) => compute(v) };\n\
             export function usaL() { return L[0](1); }\n\
             export function usaM() { return M.get(\"k\")(1); }\n\
             export function usaS() { return S.length; }\n\
             export function usaSAT() { return SAT.run(1); }\n\
             export function usaASC() { return ASC.run(1); }\n\
             export function usaARR() { return ARR.run(1); }\n",
        ),
    ]);
    let compute = "src/calc.ts:1:compute";
    let mut por_linea: Vec<(u32, String)> = filas(&g, compute)
        .iter()
        .map(|(_, _, linea, via)| (*linea, via.clone()))
        .collect();
    por_linea.sort();
    let vias: Vec<String> = por_linea.into_iter().map(|(_, via)| via).collect();
    assert_eq!(
        vias,
        vec!["L", "M", "S", "SAT", "ASC", "ARR"],
        "filas: {:?}",
        filas(&g, compute)
    );
}

#[test]
fn alias_reexport_y_namespace_cuentan() {
    let (g, _cfg) = grafo(vec![
        (
            "src/calc.ts",
            "export function compute(x: number) { return x + 1; }\n",
        ),
        (
            "src/table.ts",
            "import { compute } from \"./calc\";\n\
             export const TABLE = { run: compute };\n",
        ),
        (
            "src/barrel.ts",
            "export { TABLE } from \"./table\";\n",
        ),
        (
            "src/user.ts",
            "import { TABLE as T } from \"./table\";\n\
             import { TABLE } from \"./barrel\";\n\
             import * as t from \"./table\";\n\
             export function porAlias() { return T.run(1); }\n\
             export function porBarrel() { return TABLE.run(2); }\n\
             export function porNamespace() { return t.TABLE.run(3); }\n",
        ),
    ]);
    let compute = "src/calc.ts:1:compute";
    assert_eq!(
        filas(&g, compute),
        vec![
            ("porAlias".to_owned(), "src/user.ts".to_owned(), 4, "T".to_owned()),
            ("porBarrel".to_owned(), "src/user.ts".to_owned(), 5, "TABLE".to_owned()),
            (
                "porNamespace".to_owned(),
                "src/user.ts".to_owned(),
                6,
                "TABLE".to_owned()
            ),
        ],
        "via_uses de compute: {:?}",
        g.via_uses
    );
}

#[test]
fn dos_tablas_homonimas_van_a_dueno_segun_el_import() {
    let (g, _cfg) = grafo(vec![
        (
            "src/uno.ts",
            "export function fa() { return 1; }\n\
             export const TABLE = { run: fa };\n",
        ),
        (
            "src/dos.ts",
            "export function fb() { return 2; }\n\
             export const TABLE = { run: fb };\n",
        ),
        (
            "src/user.ts",
            "import { TABLE as TA } from \"./uno\";\n\
             import { TABLE as TB } from \"./dos\";\n\
             export function usaA() { return TA.run(); }\n\
             export function usaB() { return TB.run(); }\n",
        ),
    ]);
    assert_eq!(
        filas(&g, "src/uno.ts:1:fa"),
        vec![("usaA".to_owned(), "src/user.ts".to_owned(), 3, "TA".to_owned())],
        "via_uses de fa: {:?}",
        g.via_uses
    );
    assert_eq!(
        filas(&g, "src/dos.ts:1:fb"),
        vec![("usaB".to_owned(), "src/user.ts".to_owned(), 4, "TB".to_owned())],
        "via_uses de fb: {:?}",
        g.via_uses
    );
}

#[test]
fn sombra_importacion_sin_uso_y_let_no_suman() {
    // T-RUST-19FL retorno 1: la mención solo-de-tipo (`typeof TABLE`)
    // sí suma por `via` (ver ts_constantes_19fl); aquí quedan los
    // casos que siguen sin sumar filas.
    let (g, _cfg) = grafo(vec![
        (
            "src/calc.ts",
            "export function compute(x: number) { return x + 1; }\n",
        ),
        (
            "src/table.ts",
            "import { compute } from \"./calc\";\n\
             export const TABLE = { run: compute };\n\
             let LET = { run: compute };\n\
             export function porParametro(TABLE: number) { return TABLE; }\n\
             export function porLocal() {\n\
             \tconst TABLE = { run: compute };\n\
             \treturn TABLE.run(1);\n\
             }\n\
             export function usaLet() { return LET.run(1); }\n",
        ),
        (
            "src/user.ts",
            "import { TABLE } from \"./table\";\n\
             export function sinUso() { return 2; }\n",
        ),
    ]);
    let compute = "src/calc.ts:1:compute";
    assert!(
        filas(&g, compute).is_empty(),
        "sin filas por sombra/sin-uso/let: {:?}",
        g.via_uses
    );
}

#[test]
fn estados_y_aristas_no_se_mueven_con_la_constante() {
    let mut con = hechos(EJEMPLO.iter().copied().collect());
    let cfg = config(vec![(
        "raiz",
        vec![
            "src/user.ts:outside".to_owned(),
            "src/table.ts:viaTable".to_owned(),
        ],
    )]);
    let g_con = build(&con, &cfg);
    for f in con.values_mut() {
        f.const_tables.clear();
        f.const_uses.clear();
    }
    let g_sin = build(&con, &cfg);
    assert_eq!(g_con.levels(), g_sin.levels(), "niveles idénticos");
    assert_eq!(g_con.edges, g_sin.edges, "aristas idénticas");
    assert_eq!(g_con.strong_edges, g_sin.strong_edges, "aristas firmes idénticas");
    assert_eq!(g_con.weights, g_sin.weights, "pesos idénticos");
    assert_eq!(g_con.call_order, g_sin.call_order, "orden de llamada idéntico");
    assert_eq!(g_con.module_refs, g_sin.module_refs, "refs de módulo idénticas");
    assert_eq!(
        g_con.strong_module_refs, g_sin.strong_module_refs,
        "refs de módulo firmes idénticas"
    );
    assert!(!g_con.via_uses.is_empty(), "con constantes sí hay filas via");
    assert!(g_sin.via_uses.is_empty(), "sin constantes no hay filas via");
}

#[test]
fn el_grafo_por_partes_da_lo_mismo_que_el_completo() {
    use mcview_graph::weave::{self, ProjectInput, SeamCatalog, SEP};
    let (g, cfg) = grafo(EJEMPLO.iter().copied().collect());
    let mut proyectos: BTreeMap<String, ProjectInput> = BTreeMap::new();
    proyectos.insert(
        "uno".to_owned(),
        ProjectInput {
            graph: g.clone(),
            cfg,
            catalog: SeamCatalog::default(),
        },
    );
    let tejido = weave::build(&proyectos);
    let pre = format!("uno{SEP}");
    // Cada fila completa aparece prefijada, ni una más ni una menos.
    let esperado: BTreeMap<String, Vec<mcview_graph::ViaUse>> = g
        .via_uses
        .iter()
        .map(|(target, filas)| {
            (
                format!("{pre}{target}"),
                filas
                    .iter()
                    .map(|f| mcview_graph::ViaUse {
                        origin: if f.origin.is_empty() {
                            String::new()
                        } else {
                            format!("{pre}{}", f.origin)
                        },
                        symbol: f.symbol.clone(),
                        file: format!("{pre}{}", f.file),
                        line: f.line,
                        via: f.via.clone(),
                    })
                    .collect(),
            )
        })
        .collect();
    assert_eq!(tejido.graph.via_uses, esperado, "via por partes");
    let lineas: BTreeMap<String, BTreeMap<String, u32>> = tejido
        .graph
        .const_member_lines
        .iter()
        .map(|(f, m)| {
            (
                f.strip_prefix(&pre).unwrap_or(f).to_owned(),
                m.iter()
                    .map(|(t, l)| (t.strip_prefix(&pre).unwrap_or(t).to_owned(), *l))
                    .collect(),
            )
        })
        .collect();
    assert_eq!(lineas, g.const_member_lines, "líneas de miembro por partes");
}

#[test]
fn sin_constantes_el_grafo_no_cambia_de_forma() {
    let (g, _cfg) = grafo(vec![(
        "src/a.ts",
        "export function alfa() { return 1; }\nexport function beta() { return alfa(); }\n",
    )]);
    assert!(g.via_uses.is_empty());
    assert!(g.const_member_lines.is_empty());
    let _cubierto: BTreeSet<String> = BTreeSet::new();
}

/// A name imported from a package (it resolves to no project file) never
/// reaches a same-named function of the project through the table.
#[test]
fn a_package_import_does_not_reach_a_homonym_through_a_table() {
    let (g, _cfg) = grafo(vec![
        (
            "src/own.ts",
            "export function z(n: number) { return n; }\nexport function pick(n: number) { return n; }\n",
        ),
        (
            "src/table.ts",
            "import { z } from \"zod\";\nimport * as R from \"ramda\";\n\
             export const TABLE = { a: z(1), b: R.pick };\n\
             export function viaTable() { return TABLE.a; }\n",
        ),
    ]);
    assert!(g.via_uses.is_empty(), "via_uses: {:?}", g.via_uses);
}
