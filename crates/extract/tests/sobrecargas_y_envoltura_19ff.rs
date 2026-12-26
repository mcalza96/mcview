//! Candados T-RUST-19FF (nivel extractor): las firmas de sobrecarga y su
//! cuerpo son un solo símbolo (en la línea del cuerpo; sin cuerpo, en la
//! primera firma), una envoltura con nombre propio vuelve función a la
//! constante, y `export { a as b }` registra el alias exportado → local.
//! Los nombres son inventados para estos casos.

mod common;
use common::*;
use mcview_extract::extract_python;

// Punto 1 (TypeScript): firmas + cuerpo = un símbolo, en la línea del cuerpo.
#[test]
fn sobrecarga_ts_queda_en_el_cuerpo() {
    let f = hechos(
        "export function recorta(v: string): string;\n\
         export function recorta(v: number): number;\n\
         export function recorta(v: unknown) {\n\
         \u{20} return String(v);\n\
         }\n",
    );
    let de_recorta: Vec<(u32, u32)> = f
        .symbols
        .iter()
        .filter(|s| s.name == "recorta")
        .map(|s| (s.line, s.end))
        .collect();
    assert_eq!(
        de_recorta,
        vec![(3, 5)],
        "una sola recorta, en el cuerpo (línea 3): {:?}",
        f.symbols
    );
}

// Punto 1 (TypeScript): solo firmas (archivo de declaraciones) = un
// símbolo, en la primera.
#[test]
fn sobrecarga_ts_solo_firmas_queda_la_primera() {
    let f = hechos(
        "declare function marca(v: string): string;\n\
         declare function marca(v: number): number;\n",
    );
    let de_marca: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "marca")
        .map(|s| s.line)
        .collect();
    assert_eq!(de_marca, vec![1], "una marca, en la primera firma: {:?}", f.symbols);
}

// Punto 1 (TypeScript): las firmas dentro de un bloque ambiental también
// son una sola función.
#[test]
fn sobrecarga_ts_ambiental_solo_firmas() {
    let f = hechos(
        "declare global {\n\
         \u{20} function vigila(v: string): string;\n\
         \u{20} function vigila(v: number): number;\n\
         }\n",
    );
    let de_vigila: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "vigila")
        .map(|s| s.line)
        .collect();
    assert_eq!(de_vigila, vec![2], "una vigila, en la primera firma: {:?}", f.symbols);
}

// Trampa (punto 1): los métodos de clase no son símbolos en la fila TS
// (precedente de las esperas por función), así que sus sobrecargas no
// crean símbolos repetidos: solo queda la clase.
#[test]
fn metodos_sobrecargados_no_crean_simbolos() {
    let f = hechos(
        "export class Caja {\n\
         \u{20} abre(v: string): string;\n\
         \u{20} abre(v: number): number;\n\
         \u{20} abre(v: unknown) { return v; }\n\
         }\n",
    );
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(nombres, vec!["abre", "Caja"], "la clase y su método, una vez: {:?}", f.symbols);
    let abre = f.symbols.iter().find(|s| s.name == "abre").map(|s| (s.line, s.end));
    assert_eq!(abre, Some((4, 4)), "el que tiene cuerpo, no sus firmas");
}

// Trampa (punto 1): mismo nombre en ámbitos o ramas distintas no es
// sobrecarga: cada declaración queda.
#[test]
fn mismo_nombre_en_otros_alcances_no_se_junta() {
    let f = hechos(
        "function externaUno() {\n\
         \u{20} function auxiliar() { return 1; }\n\
         \u{20} return auxiliar();\n\
         }\n\
         function externaDos() {\n\
         \u{20} function auxiliar() { return 2; }\n\
         \u{20} return auxiliar();\n\
         }\n\
         if (externaUno()) { function rama() { return 1; } } else { function rama() { return 2; } }\n",
    );
    let auxiliares = f.symbols.iter().filter(|s| s.name == "auxiliar").count();
    let ramas = f.symbols.iter().filter(|s| s.name == "rama").count();
    assert_eq!(auxiliares, 2, "dos auxiliar en ámbitos distintos: {:?}", f.symbols);
    assert_eq!(ramas, 2, "dos rama en ramas distintas: {:?}", f.symbols);
}

// Punto 2: envoltura con nombre propio y función escrita ahí mismo =
// función; lo que se llama dentro del cuerpo pertenece a ella.
#[test]
fn envoltura_generica_es_funcion() {
    let f = hechos(
        "function ayuda(v: number): number { return v * 2; }\n\
         export const tarjeta = envolturaPropia((v: number) => ayuda(v));\n",
    );
    let de_tarjeta: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "tarjeta")
        .map(|s| s.line)
        .collect();
    assert_eq!(de_tarjeta, vec![2], "tarjeta es función por la envoltura: {:?}", f.symbols);
    assert!(
        f.ref_sites.iter().any(|r| r.name == "ayuda" && r.line == 2),
        "la llamada dentro del cuerpo envuelto es el sitio de la línea 2: {:?}",
        f.ref_sites
    );
}

// Trampas (punto 2): un método de un valor y una función dentro de un
// objeto argumento no vuelven función a la constante.
#[test]
fn envoltura_trampas_no_vuelven_funcion() {
    let f = hechos(
        "const lista = [1, 2];\n\
         const total = lista.map((x) => x + 1);\n\
         const servidor = levantarServidor({ alIniciar: () => 1 });\n",
    );
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert!(
        !nombres.contains(&"total") && !nombres.contains(&"servidor"),
        "`map` y el objeto argumento no crean funciones: {:?}",
        f.symbols
    );
}

// Punto 2: la lista fija sigue valiendo, también con punto en el callee
// y con identificador como argumento.
#[test]
fn envoltura_lista_fija_sigue_valiendo() {
    let f = hechos(
        "const panel = memo(ComponenteGrande);\n\
         const otro = React.memo(() => null);\n",
    );
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(nombres, vec!["panel", "otro"], "memo y React.memo siguen siendo función: {:?}", f.symbols);
}

// Retorno (punto 2): dentro de una función, un patrón no es función y
// el nombre del símbolo jamás es el texto del patrón (`{ result }`).
#[test]
fn retorno_patron_en_funcion_no_es_funcion() {
    let f = hechos(
        "function prueba() {\n\
         \u{20} const { result } = renderHook(() => useX());\n\
         \u{20} return result;\n\
         }\n",
    );
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(nombres, vec!["prueba"], "el patrón no crea función: {:?}", f.symbols);
}

// Retorno (punto 2): dentro de una función, una constante con nombre
// simple envuelta en una llamada genérica es un valor, no una función.
#[test]
fn retorno_constantes_locales_no_son_funciones() {
    let f = hechos(
        "function prueba() {\n\
         \u{20} const total = useMemo(() => 1, [1]);\n\
         \u{20} const t = setTimeout(() => 1, 5);\n\
         \u{20} return total;\n\
         }\n",
    );
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(nombres, vec!["prueba"], "`useMemo` y `setTimeout` locales son valores: {:?}", f.symbols);
}

// Retorno (punto 2): el patrón tampoco es función a nivel de módulo.
#[test]
fn retorno_patron_en_modulo_no_es_funcion() {
    let f = hechos("const { a } = envolver(() => 1);\n");
    assert!(f.symbols.is_empty(), "sin símbolos desde el patrón: {:?}", f.symbols);
}

// Retorno (punto 2): la envoltura genérica sigue siendo función en el
// módulo, exportada o no, con nombre simple.
#[test]
fn retorno_envoltura_en_modulo_sigue_siendolo() {
    let f = hechos(
        "export const camel = memoizar((s) => s);\n\
         const suelto = envolverPropia((s) => s);\n",
    );
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(nombres, vec!["camel", "suelto"], "ambas envolturas de módulo son función: {:?}", f.symbols);
}

// Una función que llega después de otro argumento configura un valor: solo
// el primer argumento es lo envuelto.
#[test]
fn envoltura_solo_mira_el_primer_argumento() {
    let f = hechos(
        "export const relaciones = relations(tabla, ({ many }) => ({ x: many(otra) }));\n\
         export const conRetardo = retardar(/* ms */ (v) => v, 300);\n",
    );
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(nombres, vec!["conRetardo"], "{:?}", f.symbols);
}

// Retorno (punto 2): la vía de la lista fija no cambia, tampoco dentro
// de funciones.
#[test]
fn retorno_lista_fija_en_funcion_sigue() {
    let f = hechos(
        "function prueba() {\n\
         \u{20} const panel = memo(() => null);\n\
         \u{20} return panel;\n\
         }\n",
    );
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(nombres, vec!["panel", "prueba"], "`memo` local sigue siendo función: {:?}", f.symbols);
}

// Punto 3 (extractor): `export { a as b }` registra b → a; el alias
// `default` vive en `default_exports` y no en el mapa.
#[test]
fn alias_export_local_registra_exportado_y_local() {
    let f = hechos(
        "function baseInterna(v: number): number { return v; }\n\
         export { baseInterna as publica };\n",
    );
    assert_eq!(
        f.export_aliases.get("publica").map(|s| s.as_str()),
        Some("baseInterna"),
        "publica → baseInterna: {:?}",
        f.export_aliases
    );
    assert!(f.named_exports.contains(&"baseInterna".to_owned()), "el nombre local sigue en named_exports: {:?}", f.named_exports);

    let g = hechos(
        "function unica(v: number): number { return v; }\n\
         export { unica as default };\n",
    );
    assert!(g.default_exports.contains(&"unica".to_owned()), "el default sigue en su fila: {:?}", g.default_exports);
    assert!(!g.export_aliases.contains_key("default"), "default no entra al mapa de alias: {:?}", g.export_aliases);
}

// Punto 1 (Python): `@overload` + cuerpo = un símbolo, en el cuerpo.
#[test]
fn sobrecarga_py_queda_en_el_cuerpo() {
    let f = extract_python(
        "from typing import overload\n\
         \n\
         @overload\n\
         def dobla(v: str) -> str: ...\n\
         @overload\n\
         def dobla(v: int) -> int: ...\n\
         def dobla(v):\n\
         \u{20}   return v\n",
    );
    let de_dobla: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "dobla")
        .map(|s| s.line)
        .collect();
    assert_eq!(de_dobla, vec![7], "una dobla, en el cuerpo (línea 7): {:?}", f.symbols);
}

// Punto 1 (Python): las tres formas de nombrar `overload` valen igual.
#[test]
fn sobrecarga_py_las_tres_formas() {
    let f = extract_python(
        "import typing\n\
         import typing as t2\n\
         from typing import overload as ol\n\
         \n\
         @typing.overload\n\
         def uno(v: str) -> str: ...\n\
         @typing.overload\n\
         def uno(v: int) -> int: ...\n\
         def uno(v):\n\
         \u{20}   return v\n\
         \n\
         @t2.overload\n\
         def dos(v: str) -> str: ...\n\
         @t2.overload\n\
         def dos(v: int) -> int: ...\n\
         def dos(v):\n\
         \u{20}   return v\n\
         \n\
         @ol\n\
         def tres(v: str) -> str: ...\n\
         @ol\n\
         def tres(v: int) -> int: ...\n\
         def tres(v):\n\
         \u{20}   return v\n",
    );
    for (nombre, linea) in [("uno", 9), ("dos", 16), ("tres", 23)] {
        let lineas: Vec<u32> = f
            .symbols
            .iter()
            .filter(|s| s.name == nombre)
            .map(|s| s.line)
            .collect();
        assert_eq!(lineas, vec![linea], "una {nombre} en su cuerpo: {:?}", f.symbols);
    }
}

// Punto 1 (Python): solo firmas (stub) = un símbolo, en la primera.
#[test]
fn sobrecarga_py_solo_firmas() {
    let f = extract_python(
        "from typing import overload\n\
         \n\
         @overload\n\
         def sola(v: str) -> str: ...\n\
         @overload\n\
         def sola(v: int) -> int: ...\n",
    );
    let de_sola: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "sola")
        .map(|s| s.line)
        .collect();
    assert_eq!(de_sola, vec![4], "una sola, en la primera firma: {:?}", f.symbols);
}

// Trampa (punto 1, Python): métodos sobrecargados dentro de una clase
// siguen la misma regla.
#[test]
fn sobrecarga_py_metodos_de_clase() {
    let f = extract_python(
        "from typing import overload\n\
         \n\
         class Caja:\n\
         \u{20}   @overload\n\
         \u{20}   def abre(self, v: str) -> str: ...\n\
         \u{20}   @overload\n\
         \u{20}   def abre(self, v: int) -> int: ...\n\
         \u{20}   def abre(self, v):\n\
         \u{20}       return v\n",
    );
    let de_abre: Vec<u32> = f
        .symbols
        .iter()
        .filter(|s| s.name == "abre")
        .map(|s| s.line)
        .collect();
    assert_eq!(de_abre, vec![8], "un abre, en el cuerpo: {:?}", f.symbols);
}

// Trampas (punto 1, Python): redefinir sin `@overload` y definir en
// ramas `if`/`else` no son sobrecargas.
#[test]
fn trampas_py_no_se_juntan() {
    let f = extract_python(
        "def repetida(v):\n\
         \u{20}   return v\n\
         \n\
         def repetida(v, extra):\n\
         \u{20}   return v\n\
         \n\
         if True:\n\
         \u{20}   def porRama(v: str) -> str: ...\n\
         else:\n\
         \u{20}   def porRama(v: int) -> int: ...\n",
    );
    let repetidas = f.symbols.iter().filter(|s| s.name == "repetida").count();
    let por_ramas = f.symbols.iter().filter(|s| s.name == "porRama").count();
    assert_eq!(repetidas, 2, "dos repetida sin decorar: {:?}", f.symbols);
    assert_eq!(por_ramas, 2, "dos porRama en ramas distintas: {:?}", f.symbols);
}
