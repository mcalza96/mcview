//! T-RUST-19FL (graph): the constant chain does not skip links.
//! A — a file that defines an intermediate constant of the chain
//! earns its own module-level `via` row (even when nobody later uses
//! the outer constant); B — the three `import()` forms reach an
//! exported constant like a static import; C — type names inside a
//! module constant's value or annotation (`typeof`, type arguments,
//! `satisfies`, `keyof typeof`, indexed access) are members of that
//! constant, so who uses the constant reaches them `via`. Type-only
//! mentions never move levels: they ride `via_uses` only.

mod common;
use common::*;

use std::collections::BTreeMap;

use mcview_graph::build;

fn grafo(ficheros: Vec<(&str, &str)>) -> mcview_graph::Graph {
    build(&hechos(ficheros), &config(vec![]))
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

fn id_de(g: &mcview_graph::Graph, file: &str, name: &str) -> String {
    g.symbols
        .values()
        .find(|s| s.file == file && s.name == name)
        .map(|s| s.id().to_owned())
        .unwrap_or_else(|| panic!("sin símbolo {name} en {file}: {:?}", g.symbols.keys().collect::<Vec<_>>()))
}

fn arista_fuerte(g: &mcview_graph::Graph, origen: &str, destino: &str) -> bool {
    g.strong_edges
        .get(origen)
        .is_some_and(|ds| ds.contains(destino))
}

const BASE_A: &[(&str, &str)] = &[
    (
        "src/base.ts",
        "export function folio() { return 1; }\n\
         export const carpeta = { use(f: any) { return this; }, action(f: any) { return this; } };\n\
         export const sellada = carpeta.use(async () => folio());\n",
    ),
    (
        "src/uso.ts",
        "import { sellada } from \"./base\";\n\
         export const tramite = sellada.action(async () => 1);\n\
         export const libre = sellada.action(async () => 2);\n",
    ),
    (
        "src/fin.ts",
        "import { tramite } from \"./uso\";\n\
         export function boton() { return tramite; }\n",
    ),
];

#[test]
fn cadena_entre_archivos_deja_fila_en_el_intermedio_y_sin_uso_tambien() {
    let g = grafo(BASE_A.iter().copied().collect());
    let folio = "src/base.ts:1:folio";
    assert_eq!(
        filas(&g, folio),
        vec![
            (String::new(), "src/uso.ts".to_owned(), 2, "sellada".to_owned()),
            (String::new(), "src/uso.ts".to_owned(), 3, "sellada".to_owned()),
            ("boton".to_owned(), "src/fin.ts".to_owned(), 2, "tramite".to_owned()),
        ],
        "via_uses de folio: {:?}",
        g.via_uses
    );
    // Sin arista nueva: la fila intermedia es información de ficha.
    assert!(
        !g.edges.values().flatten().any(|d| d == folio)
            || g.strong_module_refs
                .get("src/uso.ts")
                .is_none_or(|ds| !ds.contains(folio)),
        "uso.ts no gana module_ref a folio: {:?}",
        g.strong_module_refs.get("src/uso.ts")
    );
}

#[test]
fn ciclo_de_constantes_entre_archivos_termina_sin_inventar() {
    let g = grafo(vec![
        ("src/a.ts", "import { B } from \"./b\";\nexport const A = { x: B };\n"),
        ("src/b.ts", "import { A } from \"./a\";\nexport const B = { y: A };\n"),
        ("src/c.ts", "export function compute() { return 1; }\n"),
        (
            "src/user.ts",
            "import { A } from \"./a\";\nexport function usa() { return A; }\n",
        ),
    ]);
    assert!(
        g.via_uses.get("src/c.ts:1:compute").is_none(),
        "el ciclo no inventa destinos: {:?}",
        g.via_uses
    );
}

const BASE_B: &[(&str, &str)] = &[
    (
        "src/h.ts",
        "export function interna() { return 1; }\n\
         export const trabajo = { run: interna };\n",
    ),
    (
        "src/main.ts",
        "export const cargas = { a: () => import(\"./h\").then((m) => m.trabajo) };\n\
         export async function usaDirecto() { const { trabajo } = await import(\"./h\"); return trabajo; }\n\
         export async function usaInline() { return (await import(\"./h\")).trabajo; }\n\
         export function usaCargas() { return cargas.a(); }\n",
    ),
];

#[test]
fn import_dinamico_tres_formas_llegan_a_la_constante() {
    let g = grafo(BASE_B.iter().copied().collect());
    let interna = "src/h.ts:1:interna";
    let filas = filas(&g, interna);
    assert_eq!(filas.len(), 4, "filas de interna: {filas:?}");
    for esperada in [
        (String::new(), "src/main.ts".to_owned(), 1, "trabajo".to_owned()),
        ("usaDirecto".to_owned(), "src/main.ts".to_owned(), 2, "trabajo".to_owned()),
        ("usaInline".to_owned(), "src/main.ts".to_owned(), 3, "trabajo".to_owned()),
        ("usaCargas".to_owned(), "src/main.ts".to_owned(), 4, "cargas".to_owned()),
    ] {
        assert!(filas.contains(&esperada), "falta {esperada:?} en {filas:?}");
    }
}

#[test]
fn import_dinamico_sombra_no_cuenta() {
    let g = grafo(vec![
        (
            "src/h.ts",
            "export function interna() { return 1; }\n\
             export const trabajo = { run: interna };\n",
        ),
        (
            "src/main.ts",
            "const { trabajo } = await import(\"./h\");\n\
             export function tapado(trabajo: any) { return trabajo; }\n\
             export const cargas2 = { a: () => import(\"./h\").then((m) => { const elegir = (m: any) => m.trabajo; return elegir; }) };\n\
             export function usaCargas2() { return cargas2.a(); }\n",
        ),
    ]);
    assert!(
        filas(&g, "src/h.ts:1:interna").is_empty(),
        "ni el parámetro ni el callback tapado suman: {:?}",
        g.via_uses
    );
}

#[test]
fn tipo_en_el_valor_de_la_constante_cuenta_como_miembro() {
    let g = grafo(vec![
        ("src/base.ts", "export interface Edi { x: number }\n"),
        (
            "src/medio.ts",
            "import type { Edi } from \"./base\";\n\
             export const Ctx = createContext<Edi>({} as Edi);\n\
             declare function createContext<T>(v: T): any;\n\
             export function useCtx() { return Ctx; }\n",
        ),
    ]);
    let edi = "src/base.ts:1:Edi";
    assert_eq!(
        filas(&g, edi),
        vec![("useCtx".to_owned(), "src/medio.ts".to_owned(), 4, "Ctx".to_owned())],
        "via_uses de Edi: {:?}",
        g.via_uses
    );
    assert_eq!(
        g.const_member_lines.get("src/medio.ts").and_then(|m| m.get(edi)),
        Some(&2),
        "línea real del miembro de tipo: {:?}",
        g.const_member_lines
    );
}

#[test]
fn anotacion_de_la_constante_typeof_y_genericos_cuentan() {
    let g = grafo(vec![
        ("src/base.ts", "export class Base<T> {}\n"),
        (
            "src/medio.ts",
            "import { Base } from \"./base\";\n\
             export const tabla: Record<string, typeof Base<any>> = {};\n\
             export function usaTabla() { return tabla; }\n",
        ),
    ]);
    assert_eq!(
        filas(&g, "src/base.ts:1:Base"),
        vec![("usaTabla".to_owned(), "src/medio.ts".to_owned(), 3, "tabla".to_owned())],
        "via_uses de Base: {:?}",
        g.via_uses
    );
}

#[test]
fn satisfies_keyof_e_indexed_typeof_cuentan_en_la_constante() {
    let g = grafo(vec![
        (
            "src/base.ts",
            "export function compute() { return 1; }\n\
             export class Concreta<T> {}\n",
        ),
        (
            "src/medio.ts",
            "import { compute, Concreta } from \"./base\";\n\
             export const SAT = { run: compute } satisfies Record<string, Concreta>;\n\
             export function usaSAT() { return SAT.run(1); }\n\
             export const tabla = { run: compute };\n\
             export const claves: keyof typeof tabla = \"run\" as never;\n\
             export function usaClaves() { return claves; }\n\
             export const registro = { run: compute };\n\
             export const campo: (typeof registro)[string] = \"run\" as never;\n\
             export function usaCampo() { return campo; }\n",
        ),
    ]);
    let concreta = filas(&g, "src/base.ts:2:Concreta");
    assert!(
        concreta.contains(&("usaSAT".to_owned(), "src/medio.ts".to_owned(), 3, "SAT".to_owned())),
        "satisfies nombra a Concreta vía SAT: {concreta:?}"
    );
    let compute = filas(&g, "src/base.ts:1:compute");
    for esperada in [
        ("usaClaves".to_owned(), "src/medio.ts".to_owned(), 6, "claves".to_owned()),
        ("usaCampo".to_owned(), "src/medio.ts".to_owned(), 9, "campo".to_owned()),
    ] {
        assert!(compute.contains(&esperada), "falta {esperada:?} en {compute:?}");
    }
}

#[test]
fn alias_mapa_mapa2_emails_y_p_ya_enlazan_por_tipo() {
    let g = grafo(vec![
        (
            "src/base.ts",
            "export class Base<T> {}\n\
             export class Concreta<T> {}\n\
             export function useRun() { return 1; }\n",
        ),
        (
            "src/medio.ts",
            "import { Base, Concreta, useRun } from \"./base\";\n\
             export type Mapa = { a: Concreta<typeof Base<any>> };\n\
             export type Mapa2 = { a: typeof Base };\n\
             export const emails = crea<Concreta<typeof Base<any>>>(() => 1);\n\
             export default emails;\n\
             declare function crea<T>(f: any): any;\n\
             export function P(p: { run: ReturnType<typeof useRun> }) { return p; }\n",
        ),
        (
            "src/fin.ts",
            "import { Mapa, Mapa2, P } from \"./medio\";\n\
             import emails from \"./medio\";\n\
             export function usaMapa(m: Mapa) { return m; }\n\
             export function usaMapa2(m: Mapa2) { return m; }\n\
             export function usaEmails() { return emails; }\n\
             export function llamaP() { return P; }\n",
        ),
    ]);
    let base = id_de(&g, "src/base.ts", "Base");
    let concreta = id_de(&g, "src/base.ts", "Concreta");
    let userun = id_de(&g, "src/base.ts", "useRun");
    let mapa = id_de(&g, "src/medio.ts", "Mapa");
    let mapa2 = id_de(&g, "src/medio.ts", "Mapa2");
    let emails = id_de(&g, "src/medio.ts", "emails");
    let p = id_de(&g, "src/medio.ts", "P");
    let usa_mapa = id_de(&g, "src/fin.ts", "usaMapa");
    let usa_mapa2 = id_de(&g, "src/fin.ts", "usaMapa2");
    let usa_emails = id_de(&g, "src/fin.ts", "usaEmails");
    let llama_p = id_de(&g, "src/fin.ts", "llamaP");
    for (origen, destino, que) in [
        (&mapa, &base, "Mapa usa typeof Base"),
        (&mapa, &concreta, "Mapa usa Concreta"),
        (&mapa2, &base, "Mapa2 usa typeof Base"),
        (&emails, &base, "emails usa typeof Base en sus argumentos"),
        (&emails, &concreta, "emails usa Concreta en sus argumentos"),
        (&p, &userun, "P usa typeof useRun en su parámetro"),
        (&usa_mapa, &mapa, "usaMapa usa el alias"),
        (&usa_mapa2, &mapa2, "usaMapa2 usa el alias"),
        (&usa_emails, &emails, "usaEmails usa el default"),
        (&llama_p, &p, "llamaP usa P"),
    ] {
        assert!(
            arista_fuerte(&g, origen, destino),
            "{que}: fuerte {origen} -> {destino} ausente en {:?}",
            g.strong_edges.get(origen)
        );
    }
}

#[test]
fn tipo_solo_no_mueve_niveles() {
    let ficheros: Vec<(&str, &str)> = vec![
        ("src/base.ts", "export interface Edi { x: number }\n"),
        (
            "src/medio.ts",
            "import type { Edi } from \"./base\";\n\
             export const Ctx = createContext<Edi>({} as Edi);\n\
             declare function createContext<T>(v: T): any;\n\
             export function useCtx() { return Ctx; }\n",
        ),
        (
            "src/fin.ts",
            "import { useCtx } from \"./medio\";\n\
             export function usaUseCtx() { return useCtx(); }\n",
        ),
    ];
    let cfg = config(vec![("raiz", vec!["src/fin.ts:usaUseCtx".to_owned()])]);
    let mut con = hechos(ficheros.clone());
    let g_con = build(&con, &cfg);
    for f in con.values_mut() {
        f.const_tables.clear();
        f.const_uses.clear();
    }
    let g_sin = build(&con, &cfg);
    assert_eq!(g_con.levels(), g_sin.levels(), "niveles idénticos");
    assert_eq!(g_con.module_refs, g_sin.module_refs, "refs de módulo idénticas");
    assert_eq!(
        g_con.strong_module_refs, g_sin.strong_module_refs,
        "refs firmes idénticas"
    );
}

#[test]
fn typeof_de_valor_sigue_siendo_uso_de_valor_y_local_tapa_al_import() {
    // `typeof trabajo === "string"` es el operador de valor sobre la
    // constante: el miembro sigue siendo el de siempre.
    let g = grafo(vec![
        (
            "src/h.ts",
            "export function interna() { return 1; }\n\
             export const trabajo = { run: interna };\n",
        ),
        (
            "src/main.ts",
            "import { trabajo } from \"./h\";\n\
             export const T = { es: typeof trabajo === \"string\" };\n\
             export function usaT() { return T.es; }\n",
        ),
    ]);
    assert_eq!(
        filas(&g, "src/h.ts:1:interna"),
        vec![
            (String::new(), "src/main.ts".to_owned(), 2, "trabajo".to_owned()),
            ("usaT".to_owned(), "src/main.ts".to_owned(), 3, "T".to_owned()),
        ],
        "via_uses de interna: {:?}",
        g.via_uses
    );
    // Un parámetro homónimo tapa al import también en posición de tipo.
    let g2 = grafo(vec![
        ("src/base.ts", "export class Base<T> {}\n"),
        (
            "src/medio.ts",
            "import { Base } from \"./base\";\n\
             export const T = { run: (Base: any) => Base };\n\
             export function usaT() { return T.run(1); }\n",
        ),
    ]);
    assert!(
        filas(&g2, "src/base.ts:1:Base").is_empty(),
        "el parámetro Base tapa al import: {:?}",
        g2.via_uses
    );
}

#[test]
fn el_grafo_por_partes_conserva_la_fila_intermedia() {
    use mcview_graph::weave::{self, ProjectInput, SeamCatalog, SEP};
    let g = grafo(BASE_A.iter().copied().collect());
    let mut proyectos: BTreeMap<String, ProjectInput> = BTreeMap::new();
    proyectos.insert(
        "uno".to_owned(),
        ProjectInput {
            graph: g.clone(),
            cfg: config(vec![]),
            catalog: SeamCatalog::default(),
        },
    );
    let tejido = weave::build(&proyectos);
    let pre = format!("uno{SEP}");
    let folio = format!("{pre}src/base.ts:1:folio");
    let filas = tejido
        .graph
        .via_uses
        .get(&folio)
        .cloned()
        .unwrap_or_default();
    assert!(
        filas.iter().any(|f| f.origin.is_empty()
            && f.file == format!("{pre}src/uso.ts")
            && f.line == 2
            && f.via == "sellada"),
        "fila intermedia prefijada: {filas:?}"
    );
}

#[test]
fn control_python_y_rust_no_ganan_via() {
    let py = build(
        &hechos_python(vec![
            ("src/calc.py", "def compute(x):\n    return x\n"),
            (
                "src/table.py",
                "TABLE = {'run': compute}\n\n\ndef via_table():\n    return TABLE['run'](1)\n",
            ),
        ]),
        &config_python(),
    );
    assert!(py.via_uses.is_empty(), "Python sin filas via: {:?}", py.via_uses);

    let mut cfg_rs = config(vec![]);
    cfg_rs.language = "rust".to_owned();
    let mut hechos_rs: BTreeMap<String, mcview_facts::FileFacts> = BTreeMap::new();
    hechos_rs.insert(
        "src/lib.rs".to_owned(),
        hechos_rust(
            "src/lib.rs",
            "pub fn compute(x: i32) -> i32 { x }\n\
             pub const TABLE: &[fn(i32) -> i32] = &[compute];\n\
             pub fn via_table() -> i32 { TABLE[0](1) }\n",
        ),
    );
    let rs = build(&hechos_rs, &cfg_rs);
    assert!(rs.via_uses.is_empty(), "Rust sin filas via: {:?}", rs.via_uses);
}

const BASE_PLANTILLA: (&str, &str) = (
    "src/base.ts",
    "export function computa() { return 1; }\n\
     export const plantilla = { run: computa };\n",
);
const VAL_INFER: (&str, &str) = ("src/val.ts", "export type infer<T> = T;\n");

#[test]
fn typeof_con_import_type_en_anotacion_cuenta() {
    let g = grafo(vec![
        BASE_PLANTILLA,
        (
            "src/medio.ts",
            "import type { plantilla } from \"./base\";\n\
             export const derivada: typeof plantilla = {} as never;\n\
             export function usaDerivada() { return derivada; }\n",
        ),
    ]);
    let f = filas(&g, "src/base.ts:1:computa");
    assert!(
        f.contains(&("usaDerivada".to_owned(), "src/medio.ts".to_owned(), 3, "derivada".to_owned())),
        "typeof con import type: {f:?}"
    );
}

#[test]
fn typeof_con_import_type_alias_en_argumentos_cuenta() {
    let g = grafo(vec![
        BASE_PLANTILLA,
        (
            "src/medio.ts",
            "import type { plantilla as molde } from \"./base\";\n\
             export const derivada = crea<typeof molde>(1);\n\
             declare function crea<T>(v: any): any;\n\
             export function usaDerivada() { return derivada; }\n",
        ),
    ]);
    let f = filas(&g, "src/base.ts:1:computa");
    assert!(
        f.contains(&("usaDerivada".to_owned(), "src/medio.ts".to_owned(), 4, "derivada".to_owned())),
        "typeof con import type alias: {f:?}"
    );
}

#[test]
fn infer_de_constante_importada_en_anotacion_cuenta() {
    let g = grafo(vec![
        BASE_PLANTILLA,
        VAL_INFER,
        (
            "src/medio.ts",
            "import { plantilla } from \"./base\";\n\
             import * as v from \"./val\";\n\
             export const derivada: v.infer<typeof plantilla> = {} as never;\n\
             export function usaDerivada() { return derivada; }\n",
        ),
        (
            "src/fin.ts",
            "import { derivada } from \"./medio\";\n\
             export function usaFin() { return derivada; }\n",
        ),
    ]);
    let f = filas(&g, "src/base.ts:1:computa");
    assert!(
        f.contains(&("usaDerivada".to_owned(), "src/medio.ts".to_owned(), 4, "derivada".to_owned())),
        "infer en medio: {f:?}"
    );
    assert!(
        f.contains(&("usaFin".to_owned(), "src/fin.ts".to_owned(), 2, "derivada".to_owned())),
        "infer en fin: {f:?}"
    );
}

#[test]
fn infer_de_constante_local_en_anotacion_cuenta() {
    let g = grafo(vec![
        ("src/base.ts", "export function computa() { return 1; }\n"),
        VAL_INFER,
        (
            "src/medio.ts",
            "import { computa } from \"./base\";\n\
             import * as v from \"./val\";\n\
             export const plantilla = { run: computa };\n\
             export const derivada: v.infer<typeof plantilla> = {} as never;\n\
             export function usaDerivada() { return derivada; }\n",
        ),
        (
            "src/fin.ts",
            "import { derivada } from \"./medio\";\n\
             export function usaFin() { return derivada; }\n",
        ),
    ]);
    let f = filas(&g, "src/base.ts:1:computa");
    assert!(
        f.contains(&("usaDerivada".to_owned(), "src/medio.ts".to_owned(), 5, "derivada".to_owned())),
        "infer local en medio: {f:?}"
    );
    assert!(
        f.contains(&("usaFin".to_owned(), "src/fin.ts".to_owned(), 2, "derivada".to_owned())),
        "infer local en fin: {f:?}"
    );
}

#[test]
fn infer_de_constante_en_alias_sigue_la_cadena() {
    // `v.infer<typeof plantilla>` en un alias: la constante no es
    // símbolo, así que la cadena viaja por `via` con origen en el
    // alias (quien usa el alias llega al miembro de la constante).
    let g = grafo(vec![
        BASE_PLANTILLA,
        VAL_INFER,
        (
            "src/medio.ts",
            "import { plantilla } from \"./base\";\n\
             import * as v from \"./val\";\n\
             export type Derivada = v.infer<typeof plantilla>;\n",
        ),
        (
            "src/fin.ts",
            "import type { Derivada } from \"./medio\";\n\
             export function usaFin(d: Derivada) { return d; }\n",
        ),
    ]);
    let f = filas(&g, "src/base.ts:1:computa");
    assert!(
        f.contains(&("Derivada".to_owned(), "src/medio.ts".to_owned(), 3, "plantilla".to_owned())),
        "infer en alias: {f:?} (via_uses: {:?})",
        g.via_uses
    );
    let der = id_de(&g, "src/medio.ts", "Derivada");
    let usa = id_de(&g, "src/fin.ts", "usaFin");
    assert!(arista_fuerte(&g, &usa, &der), "usaFin -> Derivada: {:?}", g.strong_edges.get(&usa));
}

#[test]
fn typeof_import_type_en_alias_sigue_la_cadena() {
    let g = grafo(vec![
        BASE_PLANTILLA,
        (
            "src/medio.ts",
            "import type { plantilla } from \"./base\";\n\
             export type Derivada = typeof plantilla;\n",
        ),
        (
            "src/fin.ts",
            "import type { Derivada } from \"./medio\";\n\
             export function usaFin(d: Derivada) { return d; }\n",
        ),
    ]);
    let f = filas(&g, "src/base.ts:1:computa");
    assert!(
        f.contains(&("Derivada".to_owned(), "src/medio.ts".to_owned(), 2, "plantilla".to_owned())),
        "typeof import type en alias: {f:?} (via_uses: {:?})",
        g.via_uses
    );
}

#[test]
fn typeof_namespace_solo_tipo_cuenta() {
    let g = grafo(vec![
        BASE_PLANTILLA,
        (
            "src/medio.ts",
            "import type * as b from \"./base\";\n\
             export const derivada: typeof b.plantilla = {} as never;\n\
             export function usaDerivada() { return derivada; }\n",
        ),
    ]);
    let f = filas(&g, "src/base.ts:1:computa");
    assert!(
        f.contains(&("usaDerivada".to_owned(), "src/medio.ts".to_owned(), 3, "derivada".to_owned())),
        "typeof namespace solo-tipo: {f:?}"
    );
}

#[test]
fn typeof_de_clase_con_import_type_es_uso_firme() {
    // Una clase sí es símbolo: `typeof Base` deja arista firme al
    // archivo del `import type`, nunca al homónimo de un tercero.
    let g = grafo(vec![
        ("src/base.ts", "export class Base<T> { x?: T; }\n"),
        ("src/ajena.ts", "export class Base<T> { y?: T; }\n"),
        (
            "src/medio.ts",
            "import type { Base } from \"./base\";\n\
             export type Pelado = typeof Base;\n\
             export type Generico = Record<string, typeof Base<any>>;\n\
             export interface Caja { a: typeof Base }\n\
             export function dentro() { const r: typeof Base = null as any; return r; }\n\
             export function tapada(Base: number) { const r: typeof Base = 1; return r; }\n",
        ),
    ]);
    let base = id_de(&g, "src/base.ts", "Base");
    let ajena = id_de(&g, "src/ajena.ts", "Base");
    for nombre in ["Pelado", "Generico", "Caja", "dentro"] {
        let origen = id_de(&g, "src/medio.ts", nombre);
        assert!(
            arista_fuerte(&g, &origen, &base),
            "{nombre} -> Base: {:?}",
            g.strong_edges.get(&origen)
        );
        assert!(!arista_fuerte(&g, &origen, &ajena), "{nombre} -> homónima ajena");
    }
    let tapada = id_de(&g, "src/medio.ts", "tapada");
    assert!(!arista_fuerte(&g, &tapada, &base), "un parámetro tapa al import");
}

#[test]
fn miembro_de_constante_desestructurada_de_import_dinamico_cuenta() {
    // `auth.api.salir()` usa `auth`, no un export `api` del módulo; en
    // el módulo entero (`m.auth`) el export es el miembro.
    let g = grafo(vec![
        ("src/calc.ts", "export function computa() { return 1; }\n"),
        ("src/otra.ts", "export function ajena() { return 1; }\n"),
        (
            "src/auth.ts",
            "import { computa } from \"./calc\";\n\
             import { ajena } from \"./otra\";\n\
             export const auth = crea({ a: () => computa() });\n\
             export const api = crea({ a: () => ajena() });\n",
        ),
        (
            "src/usa.ts",
            "export async function miembro() { const { auth } = await import(\"./auth\"); await auth.api.salir(); }\n\
             export async function indice() { const { auth } = await import(\"./auth\"); return auth[\"api\"]; }\n\
             export async function entero() { const m = await import(\"./auth\"); return m.auth; }\n",
        ),
    ]);
    let quienes = |destino: &str| -> Vec<String> {
        filas(&g, destino)
            .into_iter()
            .filter(|f| f.1 == "src/usa.ts")
            .map(|f| f.0)
            .collect()
    };
    assert_eq!(quienes("src/calc.ts:1:computa"), vec!["miembro", "indice", "entero"]);
    assert!(quienes("src/otra.ts:1:ajena").is_empty(), "`api` no es el export nombrado");
}
