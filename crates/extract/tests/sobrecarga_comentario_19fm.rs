//! Candados T-RUST-19FM (nivel extractor): un comentario entre firmas
//! de sobrecarga, o entre la última firma y el cuerpo, no corta la
//! racha; cualquier otra sentencia entre medio sí la corta. Los
//! nombres son inventados para estos casos.

mod common;
use common::*;
use mcview_extract::extract_python;

// Punto 1: comentario de línea entre firmas no corta la racha.
#[test]
fn comentario_linea_entre_firmas_no_corta() {
    let f = hechos(
        "export function doblaLinea(v: string): string;\n\
         // nota entre firmas\n\
         export function doblaLinea(v: number): number;\n\
         export function doblaLinea(v: unknown) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaLinea")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![4], "una doblaLinea, en el cuerpo: {:?}", f.symbols);
}

// Punto 1: comentario de bloque entre firmas no corta la racha.
#[test]
fn comentario_bloque_entre_firmas_no_corta() {
    let f = hechos(
        "export function doblaBloque(v: string): string;\n\
         /* nota entre firmas */\n\
         export function doblaBloque(v: number): number;\n\
         export function doblaBloque(v: unknown) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaBloque")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![4], "una doblaBloque, en el cuerpo: {:?}", f.symbols);
}

// Punto 1: JSDoc entre firmas no corta la racha (el ejemplo del ticket).
#[test]
fn comentario_jsdoc_entre_firmas_no_corta() {
    let f = hechos(
        "export function doblaJsdoc(v: string): string;\n\
         /** nota entre firmas\n\
          * más nota */\n\
         export function doblaJsdoc(v: unknown) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaJsdoc")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![4], "una doblaJsdoc, en el cuerpo: {:?}", f.symbols);
}

// Punto 1: varios comentarios seguidos entre firmas no cortan la racha.
#[test]
fn varios_comentarios_entre_firmas_no_cortan() {
    let f = hechos(
        "export function doblaVarios(v: string): string;\n\
         // primera nota\n\
         /* segunda nota */\n\
         /** tercera nota */\n\
         export function doblaVarios(v: unknown) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaVarios")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![5], "una doblaVarios, en el cuerpo: {:?}", f.symbols);
}

// Punto 1: comentario entre la última firma y el cuerpo no corta la racha.
#[test]
fn comentario_entre_ultima_firma_y_cuerpo_no_corta() {
    let f = hechos(
        "export function doblaCuerpo(v: string): string;\n\
         export function doblaCuerpo(v: number): number;\n\
         // nota antes del cuerpo\n\
         export function doblaCuerpo(v: unknown) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaCuerpo")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![4], "una doblaCuerpo, en el cuerpo: {:?}", f.symbols);
}

// Punto 2: sin `export` vale igual.
#[test]
fn comentario_entre_firmas_sin_export() {
    let f = hechos(
        "function doblaSimple(v: string): string;\n\
         // nota\n\
         function doblaSimple(v: unknown) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaSimple")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![3], "una doblaSimple, en el cuerpo: {:?}", f.symbols);
}

// Punto 2: con `export default` vale igual.
#[test]
fn comentario_entre_firmas_export_default() {
    let f = hechos(
        "export default function doblaDefault(v: string): string;\n\
         /* nota */\n\
         export default function doblaDefault(v: unknown) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaDefault")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![3], "una doblaDefault, en el cuerpo: {:?}", f.symbols);
}

// Punto 2: con `async` vale igual.
#[test]
fn comentario_entre_firmas_async() {
    let f = hechos(
        "export async function doblaAsync(v: string): Promise<string>;\n\
         // nota\n\
         export async function doblaAsync(v: unknown) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaAsync")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![3], "una doblaAsync, en el cuerpo: {:?}", f.symbols);
}

// Punto 2 y trampa: solo firmas con `declare` y comentario queda la primera.
#[test]
fn comentario_solo_firmas_declare_queda_la_primera() {
    let f = hechos(
        "declare function solaDeclare(v: string): string;\n\
         /* nota */\n\
         declare function solaDeclare(v: number): number;\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "solaDeclare")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![1], "una solaDeclare, en la primera firma: {:?}", f.symbols);
}

// Trampa: solo firmas (estilo .d.ts) con comentario queda la primera.
#[test]
fn comentario_solo_firmas_sin_cuerpo_queda_la_primera() {
    let f = hechos(
        "function solaFirma(v: string): string;\n\
         /** nota */\n\
         function solaFirma(v: number): number;\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "solaFirma")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![1], "una solaFirma, en la primera firma: {:?}", f.symbols);
}

// Punto 2: vale igual dentro de un bloque.
#[test]
fn comentario_entre_firmas_dentro_de_un_bloque() {
    let f = hechos(
        "export function envoltorioFm() {\n\
         \u{20} function doblaBloqueInterno(v: string): string;\n\
         \u{20} // nota dentro del bloque\n\
         \u{20} function doblaBloqueInterno(v: unknown) { return v; }\n\
         \u{20} return doblaBloqueInterno(\"x\");\n\
         }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaBloqueInterno")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![4], "una doblaBloqueInterno, en su cuerpo: {:?}", f.symbols);
    let de_envoltorio: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "envoltorioFm")
        .map(|s| s.line)
        .collect();
    assert_eq!(de_envoltorio, vec![1], "la envoltura sigue siendo símbolo: {:?}", f.symbols);
}

// Trampa: otra sentencia entre medio sí corta la racha, aunque haya comentario.
#[test]
fn sentencia_entre_firmas_si_corta_aunque_haya_comentario() {
    let f = hechos(
        "export function cortadaFm(v: string): string;\n\
         // nota\n\
         export const entreFm = 1;\n\
         export function cortadaFm(v: unknown) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "cortadaFm")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![1, 4], "dos cortadaFm separadas por la constante: {:?}", f.symbols);
}

// Trampa: dos funciones con cuerpo y un comentario entre medio no se juntan.
#[test]
fn dos_con_cuerpo_y_comentario_no_se_juntan() {
    let f = hechos(
        "export function repetidaFm(v: number) { return v; }\n\
         // nota\n\
         export function repetidaFm(v: string) { return v; }\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "repetidaFm")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![1, 3], "dos repetidaFm con cuerpo: {:?}", f.symbols);
}

// Control Python (fuera de alcance): `@overload` con comentarios ya
// resolvía bien; este candado lo deja escrito.
#[test]
fn sobrecarga_py_con_comentarios_ya_resuelve() {
    let f = extract_python(
        "from typing import overload\n\
         \n\
         @overload\n\
         def doblaPy(v: str) -> str: ...\n\
         # nota entre firmas\n\
         @overload\n\
         def doblaPy(v: int) -> int: ...\n\
         # nota antes del cuerpo\n\
         def doblaPy(v):\n\
         \u{20}   return v\n",
    );
    let lineas: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "doblaPy")
        .map(|s| s.line)
        .collect();
    assert_eq!(lineas, vec![9], "una doblaPy, en el cuerpo: {:?}", f.symbols);
}
