//! T-RUST-19FL (cli): `--impact` does not skip intermediate constant
//! files (A), dynamic-import forms reach an exported constant (B),
//! and type names in a module constant or a type alias keep the
//! chain going (C). The A and C cases assert the exact product file
//! list, B one exact list per form. Invented names, `/` paths.

mod common;
use common::*;

use serde_json::json;
use std::path::Path;

fn config_19fl(dir: &Dir) {
    write(
        dir,
        "mcview.toml",
        "[project]\nname = \"mini19fl\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
}

fn product_files(dir: &Path, target: &str) -> Vec<String> {
    let v = json(dir, &["--orient", target, "--impact"]);
    v["impact"][0]["product_files"]
        .as_array()
        .unwrap_or_else(|| panic!("product_files: {v}"))
        .iter()
        .map(|f| f.as_str().expect("route").to_owned())
        .collect()
}

fn fila_de(dir: &Path, target: &str, file: &str) -> serde_json::Value {
    let v = json(dir, &["--orient", target, "--impact"]);
    v["impact"][0]["product"]
        .as_array()
        .unwrap_or_else(|| panic!("product rows: {v}"))
        .iter()
        .find(|r| r["file"] == file)
        .unwrap_or_else(|| panic!("row for {file}: {v}"))
        .clone()
}

/// A: sesion19fl <- sellada19 (base) <- tramite19 (uso) <- boton19
/// (fin), plus libre19 (otro file) naming sellada19 with nobody using
/// it afterwards. Exact list: every defining file of the chain.
#[test]
fn impacto_a_lista_exacta_con_intermedio_y_sin_uso() {
    let dir = fixture("impact19fl-a");
    config_19fl(&dir);
    write(
        &dir,
        "src/base19.ts",
        "export function folio19() { return 1; }\n\
         export const carpeta19 = { use(f: any) { return this; }, action(f: any) { return this; } };\n\
         export const sellada19 = carpeta19.use(async () => folio19());\n",
    );
    write(
        &dir,
        "src/uso19.ts",
        "import { sellada19 } from \"./base19\";\n\
         export const tramite19 = sellada19.action(async () => 1);\n",
    );
    write(
        &dir,
        "src/libre19.ts",
        "import { sellada19 } from \"./base19\";\n\
         export const libre19 = sellada19.action(async () => 2);\n",
    );
    write(
        &dir,
        "src/fin19.ts",
        "import { tramite19 } from \"./uso19\";\n\
         export function boton19() { return tramite19; }\n",
    );
    let target = "src/base19.ts::folio19";
    assert_eq!(
        product_files(&dir.0, target),
        vec!["src/base19.ts", "src/fin19.ts", "src/libre19.ts", "src/uso19.ts"],
        "exact file list"
    );
    // The intermediate file carries the line of its own constant.
    let uso = fila_de(&dir.0, target, "src/uso19.ts");
    assert_eq!(uso["line"], 2, "uso row: {uso}");
    assert_eq!(uso["via"], "sellada19", "uso row: {uso}");
    // MCP answers the same list.
    let raw = mcp_text(
        &dir.0,
        "mcview_orient",
        json!({"target": target, "impact": true}),
    );
    let p: serde_json::Value = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("MCP impact is one JSON doc: {e}\n{raw}"));
    assert_eq!(
        p["impact"][0]["product_files"],
        json!(["src/base19.ts", "src/fin19.ts", "src/libre19.ts", "src/uso19.ts"]),
        "MCP product_files: {p}"
    );
}

/// B: three exported constants in h19, one per dynamic form in its
/// own file; each impact list is exact.
#[test]
fn impacto_b_tres_formas_lista_exacta_por_forma() {
    let dir = fixture("impact19fl-b");
    config_19fl(&dir);
    write(
        &dir,
        "src/h19.ts",
        "export function internaA19() { return 1; }\n\
         export function internaB19() { return 2; }\n\
         export function internaC19() { return 3; }\n\
         export const trabajoA19 = { run: internaA19 };\n\
         export const trabajoB19 = { run: internaB19 };\n\
         export const trabajoC19 = { run: internaC19 };\n",
    );
    write(
        &dir,
        "src/formaThen19.ts",
        "export const cargas19 = { a: () => import(\"./h19\").then((m) => m.trabajoA19) };\n\
         export function usaThen19() { return cargas19.a(); }\n",
    );
    write(
        &dir,
        "src/formaDestructure19.ts",
        "export async function usaDestructure19() { const { trabajoB19 } = await import(\"./h19\"); return trabajoB19; }\n",
    );
    write(
        &dir,
        "src/formaInline19.ts",
        "export async function usaInline19() { return (await import(\"./h19\")).trabajoC19; }\n",
    );
    assert_eq!(
        product_files(&dir.0, "src/h19.ts::internaA19"),
        vec!["src/formaThen19.ts", "src/h19.ts"],
        "then form"
    );
    assert_eq!(
        product_files(&dir.0, "src/h19.ts::internaB19"),
        vec!["src/formaDestructure19.ts", "src/h19.ts"],
        "destructured form"
    );
    assert_eq!(
        product_files(&dir.0, "src/h19.ts::internaC19"),
        vec!["src/formaInline19.ts", "src/h19.ts"],
        "inline form"
    );
}

/// C (Edi form): Edi named only in the constant's type arguments and
/// `as`; who uses the constant (useCtx19, then its caller) is in the
/// impact. Exact list.
#[test]
fn impacto_c_edi_en_argumentos_lista_exacta() {
    let dir = fixture("impact19fl-c-edi");
    config_19fl(&dir);
    write(&dir, "src/base19.ts", "export interface Edi19 { x: number }\n");
    write(
        &dir,
        "src/medio19.ts",
        "import type { Edi19 } from \"./base19\";\n\
         export const Ctx19 = createContext19<Edi19>({} as Edi19);\n\
         declare function createContext19<T>(v: T): any;\n\
         export function useCtx19() { return Ctx19; }\n",
    );
    write(
        &dir,
        "src/fin19.ts",
        "import { useCtx19 } from \"./medio19\";\n\
         export function usaUseCtx19() { return useCtx19(); }\n",
    );
    assert_eq!(
        product_files(&dir.0, "src/base19.ts::Edi19"),
        vec!["src/fin19.ts", "src/medio19.ts"],
        "exact file list"
    );
    let medio = fila_de(&dir.0, "src/base19.ts::Edi19", "src/medio19.ts");
    assert_eq!(medio["line"], 2, "medio row names the constant line: {medio}");
}

/// C (tabla form): `typeof Base` in the constant's annotation; who
/// uses the constant reaches Base. Exact list.
#[test]
fn impacto_c_tabla_typeof_lista_exacta() {
    let dir = fixture("impact19fl-c-tabla");
    config_19fl(&dir);
    write(&dir, "src/base19.ts", "export class Base19<T> {}\n");
    write(
        &dir,
        "src/medio19.ts",
        "import { Base19 } from \"./base19\";\n\
         export const tabla19: Record<string, typeof Base19<any>> = {};\n",
    );
    write(
        &dir,
        "src/fin19.ts",
        "import { tabla19 } from \"./medio19\";\n\
         export function usaTabla19() { return tabla19; }\n",
    );
    assert_eq!(
        product_files(&dir.0, "src/base19.ts::Base19"),
        vec!["src/fin19.ts", "src/medio19.ts"],
        "exact file list"
    );
    let fin = fila_de(&dir.0, "src/base19.ts::Base19", "src/fin19.ts");
    assert_eq!(fin["via"], "tabla19", "fin row via: {fin}");
}

/// C (alias forms): Mapa and Mapa2 in medio19, used from fin19.
/// Each target's exact list.
#[test]
fn impacto_c_alias_mapa_mapa2_lista_exacta() {
    let dir = fixture("impact19fl-c-alias");
    config_19fl(&dir);
    write(
        &dir,
        "src/base19.ts",
        "export class Base19<T> {}\n\
         export class Concreta19<T> {}\n",
    );
    write(
        &dir,
        "src/medio19.ts",
        "import { Base19, Concreta19 } from \"./base19\";\n\
         export type Mapa19 = { a: Concreta19<typeof Base19<any>> };\n\
         export type Mapa2_19 = { a: typeof Base19 };\n",
    );
    write(
        &dir,
        "src/fin19.ts",
        "import { Mapa19, Mapa2_19 } from \"./medio19\";\n\
         export function usaMapa19(m: Mapa19) { return m; }\n\
         export function usaMapa2_19(m: Mapa2_19) { return m; }\n",
    );
    assert_eq!(
        product_files(&dir.0, "src/base19.ts::Base19"),
        vec!["src/fin19.ts", "src/medio19.ts"],
        "Base exact list"
    );
    assert_eq!(
        product_files(&dir.0, "src/base19.ts::Concreta19"),
        vec!["src/fin19.ts", "src/medio19.ts"],
        "Concreta exact list"
    );
}

/// C (emails form): generic type arguments on the call that defines
/// the constant; the default-export user reaches Base. Exact list.
#[test]
fn impacto_c_emails_generico_lista_exacta() {
    let dir = fixture("impact19fl-c-emails");
    config_19fl(&dir);
    write(
        &dir,
        "src/base19.ts",
        "export class Base19<T> {}\n\
         export class Concreta19<T> {}\n",
    );
    write(
        &dir,
        "src/medio19.ts",
        "import { Base19, Concreta19 } from \"./base19\";\n\
         export const emails19 = crea19<Concreta19<typeof Base19<any>>>(() => 1);\n\
         export default emails19;\n\
         declare function crea19<T>(f: any): any;\n",
    );
    write(
        &dir,
        "src/fin19.ts",
        "import emails19 from \"./medio19\";\n\
         export function usaEmails19() { return emails19; }\n",
    );
    assert_eq!(
        product_files(&dir.0, "src/base19.ts::Base19"),
        vec!["src/fin19.ts", "src/medio19.ts"],
        "exact file list"
    );
}

/// C (P form, confirmar): `ReturnType<typeof useRun19>` in a
/// parameter type; the caller of P is in the impact. Exact list.
#[test]
fn impacto_c_p_return_type_lista_exacta() {
    let dir = fixture("impact19fl-c-p");
    config_19fl(&dir);
    write(&dir, "src/base19.ts", "export function useRun19() { return 1; }\n");
    write(
        &dir,
        "src/medio19.ts",
        "import { useRun19 } from \"./base19\";\n\
         export function P19(p: { run: ReturnType<typeof useRun19> }) { return p; }\n",
    );
    write(
        &dir,
        "src/fin19.ts",
        "import { P19 } from \"./medio19\";\n\
         export function llamaP19() { return P19; }\n",
    );
    assert_eq!(
        product_files(&dir.0, "src/base19.ts::useRun19"),
        vec!["src/fin19.ts", "src/medio19.ts"],
        "exact file list"
    );
}

/// C (retorno 1): `typeof plantilla19` in a constant's annotation,
/// with the constant brought in by `import type`; who uses the
/// derived constant (and its caller) reaches the member. Exact list.
#[test]
fn impacto_c_typeof_import_type_lista_exacta() {
    let dir = fixture("impact19fl-c-typeof-import-type");
    config_19fl(&dir);
    write(
        &dir,
        "src/base19.ts",
        "export function computa19() { return 1; }\n\
         export const plantilla19 = { run: computa19 };\n",
    );
    write(
        &dir,
        "src/medio19.ts",
        "import type { plantilla19 } from \"./base19\";\n\
         export const derivada19: typeof plantilla19 = {} as never;\n\
         export function usaDerivada19() { return derivada19; }\n",
    );
    write(
        &dir,
        "src/fin19.ts",
        "import { usaDerivada19 } from \"./medio19\";\n\
         export function usaFin19() { return usaDerivada19(); }\n",
    );
    assert_eq!(
        product_files(&dir.0, "src/base19.ts::computa19"),
        vec!["src/base19.ts", "src/fin19.ts", "src/medio19.ts"],
        "exact file list"
    );
    let fin = fila_de(&dir.0, "src/base19.ts::computa19", "src/fin19.ts");
    assert_eq!(fin["uses"], "usaDerivada19", "fin row uses: {fin}");
}

/// C (retorno 1): `v.infer<typeof plantilla19>` in a type alias; who
/// uses the alias reaches the member of the module constant. Exact
/// list.
#[test]
fn impacto_c_infer_alias_lista_exacta() {
    let dir = fixture("impact19fl-c-infer-alias");
    config_19fl(&dir);
    write(
        &dir,
        "src/base19.ts",
        "export function computa19() { return 1; }\n\
         export const plantilla19 = { run: computa19 };\n",
    );
    write(&dir, "src/val19.ts", "export type infer<T> = T;\n");
    write(
        &dir,
        "src/medio19.ts",
        "import { plantilla19 } from \"./base19\";\n\
         import * as v19 from \"./val19\";\n\
         export type Derivada19 = v19.infer<typeof plantilla19>;\n",
    );
    write(
        &dir,
        "src/fin19.ts",
        "import type { Derivada19 } from \"./medio19\";\n\
         export function usaFin19(d: Derivada19) { return d; }\n",
    );
    assert_eq!(
        product_files(&dir.0, "src/base19.ts::computa19"),
        vec!["src/base19.ts", "src/fin19.ts", "src/medio19.ts"],
        "exact file list"
    );
}
