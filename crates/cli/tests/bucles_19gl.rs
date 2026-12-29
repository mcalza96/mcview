//! T-RUST-19GL: `--sequence` marca `loop` / `inside a loop` en Python,
//! Go y TypeScript/JavaScript, además de Rust (T-RUST-19FY).
//! El archivo decide el lenguaje; ante la duda, sin marca.

mod common;
use common::*;

use serde_json::{json, Value};
use std::path::Path;

fn buscar<'a>(n: &'a Value, name: &str) -> Option<&'a Value> {
    if n["name"] == Value::String(name.to_owned()) {
        return Some(n);
    }
    n["steps"].as_array()?.iter().find_map(|s| buscar(s, name))
}

fn secuencia(dir: &Path, entry: &str) -> Value {
    json(dir, &["--sequence", entry])
}

fn buscar_paso<'a>(v: &'a Value, name: &str) -> &'a Value {
    buscar(&v["tree"], name).unwrap_or_else(|| panic!("step {name} in {v}"))
}

fn pasos_con<'a>(v: &'a Value, name: &str) -> Vec<&'a Value> {
    fn recoger<'a>(n: &'a Value, name: &str, out: &mut Vec<&'a Value>) {
        if n["name"] == Value::String(name.to_owned()) {
            out.push(n);
        }
        if let Some(s) = n["steps"].as_array() {
            for p in s {
                recoger(p, name, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(t) = v.get("tree") {
        recoger(t, name, &mut out);
    }
    out
}

const TOML_PY: &str = "[project]\nname = \"mini19gl\"\nroot = \".\"\nlanguage = \"python\"\n\
     [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n";
const TOML_GO: &str = "[project]\nname = \"mini19gl\"\nroot = \".\"\nlanguage = \"go\"\n\
     [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n";
const TOML_TS: &str = "[project]\nname = \"mini19gl\"\nroot = \".\"\nlanguage = \"typescript\"\n\
     [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n";

// ---------------------------------------------------------------- Python

fn proyecto_python() -> Dir {
    let d = fixture("bucles-19gl-py");
    write(&d.0, "mcview.toml", TOML_PY);
    write(
        &d.0,
        "src/app.py",
        "def guardar_z(x):\n    s = 0\n    for i in range(x):\n        s = i\n    return s\n\n\n\
         def plana(x):\n    return x + 1\n\n\n\
         def fabrica():\n    return [1, 2]\n\n\n\
         def vigente():\n    return False\n\n\n\
         def transforma(y):\n    return plana(y)\n\n\n\
         def ambos(v):\n    total = 0\n    for x in v:\n        total += guardar_z(x)\n    return total\n\n\n\
         def solo_llamante(v):\n    total = 0\n    for x in v:\n        total += plana(x)\n    return total\n\n\n\
         def solo_llamada(x):\n    return guardar_z(x)\n\n\n\
         def en_cabecera():\n    total = 0\n    for x in fabrica():\n        total += plana(x)\n    return total\n\n\n\
         def en_condicion():\n    while vigente():\n        return plana(1)\n    return 0\n\n\n\
         def en_retorno():\n    for x in [1]:\n        return plana(x)\n    return 0\n\n\n\
         def en_raise():\n    for x in [1]:\n        raise ValueError(plana(x))\n    return 0\n\n\n\
         def en_else(v):\n    total = 0\n    for x in v:\n        total += 1\n    else:\n        total += plana(1)\n    return total\n\n\n\
         def definida_dentro(v):\n    total = 0\n    for x in v:\n        def interna(y):\n            return plana(y)\n        total += interna(x)\n    return total\n\n\n\
         def con_comprension(v):\n    xs = [guardar_z(y) for y in v]\n    ys = [plana(y) for y in fabrica() if vigente()]\n    return len(xs) + len(ys)\n\n\n\
         def con_map_lambda(v):\n    xs = list(map(lambda y: plana(y), v))\n    return len(xs)\n\n\n\
         def con_sorted(v):\n    return sorted(v, key=lambda y: plana(y))\n\n\n\
         def con_filter(v):\n    xs = list(filter(lambda y: plana(y) > 0, v))\n    return len(xs)\n\n\n\
         def con_map_nombre(v):\n    xs = list(map(transforma, v))\n    return len(xs)\n\n\n\
         def fabrica2(y):\n    return [y]\n\n\n\
         def agen19():\n    return []\n\n\n\
         async def con_await(v):\n    total = 0\n    async for x in agen19():\n        total += await plana(x)\n    return total\n\n\n\
         def con_yield(v):\n    for x in v:\n        yield plana(x)\n\n\n\
         def en_while_else():\n    total = 0\n    while vigente():\n        total += 1\n    else:\n        total += plana(1)\n    return total\n\n\n\
         def con_doble(v):\n    xs = [plana(z) for y in v for z in fabrica2(y)]\n    return len(xs)\n\n\n\
         def con_dict(v):\n    return {plana(y): y for y in v}\n\n\n\
         def con_set(v):\n    return {plana(y) for y in v}\n\n\n\
         def con_any(v):\n    return any(plana(y) > 0 for y in v)\n\n\n\
         class Caja19:\n    def guardar_metodo(self, x):\n        s = 0\n        for i in range(x):\n            s = i\n        return s\n    def recargar_metodo(self, v):\n        total = 0\n        for x in v:\n            total += self.guardar_metodo(x)\n        return total\n",
    );
    d
}

#[test]
fn python_bucle_en_ambos_solo_llamante_y_solo_llamada() {
    let d = proyecto_python();
    let v = secuencia(&d.0, "ambos");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    let pel = buscar_paso(&v, "guardar_z");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
    let (code, text, _) = run(&d.0, &["--sequence", "ambos"]);
    assert_eq!(code, 0, "{text}");
    let linea = text.lines().find(|l| l.contains("guardar_z")).expect("step line");
    assert!(linea.contains("loop, inside a loop"), "{text}");
    let m = mcp(&d.0, "mcview_process", json!({"target": "ambos"}));
    let pel = buscar_paso(&m, "guardar_z");
    assert_eq!(pel["has_loop"], json!(true), "{m}");
    assert_eq!(pel["inside_loop"], json!(true), "{m}");

    let v = secuencia(&d.0, "solo_llamante");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    let pel = buscar_paso(&v, "plana");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
    assert!(pel.get("has_loop").is_none(), "{v}");

    let v = secuencia(&d.0, "solo_llamada");
    assert!(v["tree"].get("has_loop").is_none(), "{v}");
    let pel = buscar_paso(&v, "guardar_z");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert!(pel.get("inside_loop").is_none(), "{v}");
}

#[test]
fn python_posiciones_y_cortes() {
    let d = proyecto_python();
    // El iterable del `for` corre una vez; el cuerpo, en cada vuelta.
    let v = secuencia(&d.0, "en_cabecera");
    assert!(buscar_paso(&v, "fabrica").get("inside_loop").is_none(), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");
    // La condición del `while` cuenta; lo del `return` no.
    let v = secuencia(&d.0, "en_condicion");
    assert_eq!(buscar_paso(&v, "vigente")["inside_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");
    // `return` y `raise` no cuentan.
    let v = secuencia(&d.0, "en_retorno");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");
    let v = secuencia(&d.0, "en_raise");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");
    // El `else` del bucle corre una vez.
    let v = secuencia(&d.0, "en_else");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");
    // Una función definida dentro y no pasada a un recorrido no hereda.
    let v = secuencia(&d.0, "definida_dentro");
    if let Some(pel) = buscar(&v["tree"], "plana") {
        assert!(pel.get("inside_loop").is_none(), "{v}");
    }
}

#[test]
fn python_comprension_y_recorrido_con_funcion() {
    let d = proyecto_python();
    let v = secuencia(&d.0, "con_comprension");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "guardar_z")["inside_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "fabrica").get("inside_loop").is_none(), "{v}");
    assert_eq!(buscar_paso(&v, "vigente")["inside_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "con_map_lambda");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "con_sorted");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "con_filter");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "con_map_nombre");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");

    // El segundo iterable de una comprensión corre en cada vuelta.
    let v = secuencia(&d.0, "con_doble");
    assert_eq!(buscar_paso(&v, "fabrica2")["inside_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "con_dict");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "con_set");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "con_any");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");
}

#[test]
fn python_async_await_yield_y_else_de_while() {
    let d = proyecto_python();
    let v = secuencia(&d.0, "con_await");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "agen19").get("inside_loop").is_none(), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "con_yield");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "en_while_else");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");
}

#[test]
fn python_llamada_ambigua_nunca_marca() {
    let d = fixture("bucles-19gl-py-amb");
    write(&d.0, "mcview.toml", TOML_PY);
    write(
        &d.0,
        "src/app.py",
        "class Alfa19:\n    def guardar(self, x):\n        s = 0\n        for i in range(x):\n            s = i\n        return s\n\n\n\
         class Beta19:\n    def guardar(self, x):\n        s = 0\n        for i in range(x):\n            s = i\n        return s\n\n\n\
         def ambigua(v):\n    a = Alfa19()\n    b = Beta19()\n    total = 0\n    for x in v:\n        total += a.guardar(x) + b.guardar(x)\n    return total\n",
    );
    let v = secuencia(&d.0, "ambigua");
    let pasos: Vec<&Value> = v["tree"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["name"] == "guardar")
        .collect();
    assert_eq!(pasos.len(), 2, "{v}");
    for p in &pasos {
        assert_eq!(p["has_loop"], json!(true), "{v}");
        assert!(p.get("inside_loop").is_none(), "{v}");
    }
}

#[test]
fn python_map_redefinido_no_cuenta() {
    let d = fixture("bucles-19gl-py-red");
    write(&d.0, "mcview.toml", TOML_PY);
    write(
        &d.0,
        "src/app.py",
        "def plana(x):\n    return x + 1\n\n\n\
         def map(f, xs):\n    return [f(x) for x in xs]\n\n\n\
         def entrada(v):\n    xs = list(map(lambda y: plana(y), v))\n    return len(xs)\n",
    );
    let v = secuencia(&d.0, "entrada");
    assert!(v["tree"].get("has_loop").is_none(), "{v}");
    if let Some(pel) = buscar(&v["tree"], "plana") {
        assert!(pel.get("inside_loop").is_none(), "{v}");
    }
}

#[test]
fn python_metodo_de_clase() {
    let d = proyecto_python();
    let v = secuencia(&d.0, "recargar_metodo");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    let pel = buscar_paso(&v, "guardar_metodo");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
}

#[test]
fn python_archivo_ilegible_sin_marca_y_sin_error() {
    let d = proyecto_python();
    std::fs::write(d.0.join("src").join("roto.py"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    let v = secuencia(&d.0, "ambos");
    assert_eq!(buscar_paso(&v, "guardar_z")["inside_loop"], json!(true), "{v}");
    let (code, text, _) = run(&d.0, &["--sequence", "ambos"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("loop, inside a loop"), "{text}");
}

// ------------------------------------------------------------------- Go

fn proyecto_go() -> Dir {
    let d = fixture("bucles-19gl-go");
    write(&d.0, "mcview.toml", TOML_GO);
    write(
        &d.0,
        "src/app.go",
        "package app19\n\n\
         import (\n\t\"slices\"\n\t\"sort\"\n)\n\n\
         func GuardarZ(x int) int {\n\ts := 0\n\tfor i := 0; i < x; i++ {\n\t\ts = i\n\t}\n\treturn s\n}\n\n\
         func Plana(x int) int { return x + 1 }\n\n\
         func Fabrica() []int { return []int{1, 2} }\n\n\
         func Vigente() bool { return false }\n\n\
         func Inicial() int { return 0 }\n\n\
         func Paso(i int) int { return i + 1 }\n\n\
         func Compara(a int, b int) int {\n\tif a < b {\n\t\treturn -1\n\t}\n\treturn 1\n}\n\n\
         func Menor(i int, j int) bool { return i < j }\n\n\
         func Ambos(v []int) int {\n\ts := 0\n\tfor _, x := range v {\n\t\ts += GuardarZ(x)\n\t}\n\treturn s\n}\n\n\
         func SoloLlamante(v []int) int {\n\ts := 0\n\tfor _, x := range v {\n\t\ts += Plana(x)\n\t}\n\treturn s\n}\n\n\
         func SoloLlamada(x int) int { return GuardarZ(x) }\n\n\
         func EnCabecera() int {\n\ts := 0\n\tfor _, x := range Fabrica() {\n\t\ts += Plana(x)\n\t}\n\treturn s\n}\n\n\
         func EnCondicion() int {\n\tfor Vigente() {\n\t\treturn Plana(1)\n\t}\n\treturn 0\n}\n\n\
         func EnClasico() int {\n\ts := 0\n\tfor i := Inicial(); Vigente(); Paso(i) {\n\t\ts += Plana(i)\n\t}\n\treturn s\n}\n\n\
         func EnRetorno() int {\n\tfor range []int{1} {\n\t\treturn Plana(1)\n\t}\n\treturn 0\n}\n\n\
         func DefinidaDentro(v []int) int {\n\ts := 0\n\tfor _, x := range v {\n\t\tinterna := func(y int) int { return Plana(y) }\n\t\ts += interna(x)\n\t}\n\treturn s\n}\n\n\
         func ConOrden(v []int) int {\n\tslices.SortFunc(v, func(a int, b int) int { return Compara(a, b) })\n\treturn len(v)\n}\n\n\
         func ConSlice(v []int) int {\n\tsort.Slice(v, func(i int, j int) bool { return Menor(i, j) })\n\treturn len(v)\n}\n\n\
         func EsPar(x int) bool { return x%2 == 0 }\n\n\
         func ConContains(v []int) bool {\n\treturn slices.ContainsFunc(v, EsPar)\n}\n",
    );
    d
}

#[test]
fn go_bucle_en_ambos_solo_llamante_y_solo_llamada() {
    let d = proyecto_go();
    let v = secuencia(&d.0, "Ambos");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    let pel = buscar_paso(&v, "GuardarZ");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "SoloLlamante");
    assert_eq!(buscar_paso(&v, "Plana")["inside_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "Plana").get("has_loop").is_none(), "{v}");

    let v = secuencia(&d.0, "SoloLlamada");
    assert!(v["tree"].get("has_loop").is_none(), "{v}");
    let pel = buscar_paso(&v, "GuardarZ");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert!(pel.get("inside_loop").is_none(), "{v}");
}

#[test]
fn go_posiciones_y_cortes() {
    let d = proyecto_go();
    let v = secuencia(&d.0, "EnCabecera");
    assert!(buscar_paso(&v, "Fabrica").get("inside_loop").is_none(), "{v}");
    assert_eq!(buscar_paso(&v, "Plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "EnCondicion");
    assert_eq!(buscar_paso(&v, "Vigente")["inside_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "Plana").get("inside_loop").is_none(), "{v}");

    // Inicialización una vez; condición y paso, en cada vuelta.
    let v = secuencia(&d.0, "EnClasico");
    assert!(buscar_paso(&v, "Inicial").get("inside_loop").is_none(), "{v}");
    assert_eq!(buscar_paso(&v, "Vigente")["inside_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "Paso")["inside_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "Plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "EnRetorno");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "Plana").get("inside_loop").is_none(), "{v}");

    let v = secuencia(&d.0, "DefinidaDentro");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    if let Some(pel) = buscar(&v["tree"], "Plana") {
        assert!(pel.get("inside_loop").is_none(), "{v}");
    }
}

#[test]
fn go_recorrido_con_funcion() {
    let d = proyecto_go();
    let v = secuencia(&d.0, "ConOrden");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "Compara")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "ConSlice");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "Menor")["inside_loop"], json!(true), "{v}");

    // Con una función nombrada de argumento, el recorrido es bucle propio.
    let v = secuencia(&d.0, "ConContains");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    if let Some(pel) = buscar(&v["tree"], "EsPar") {
        assert!(pel.get("has_loop").is_none(), "{v}");
    }
}

#[test]
fn go_llamada_ambigua_nunca_marca() {
    let d = fixture("bucles-19gl-go-amb");
    write(&d.0, "mcview.toml", TOML_GO);
    write(
        &d.0,
        "src/app.go",
        "package app19\n\n\
         type Alfa19 struct{}\n\n\
         type Beta19 struct{}\n\n\
         func (Alfa19) Guardar19(x int) int {\n\ts := 0\n\tfor i := 0; i < x; i++ {\n\t\ts = i\n\t}\n\treturn s\n}\n\n\
         func (Beta19) Guardar19(x int) int {\n\ts := 0\n\tfor i := 0; i < x; i++ {\n\t\ts = i\n\t}\n\treturn s\n}\n\n\
         func Ambigua(v []int) int {\n\tvar a Alfa19\n\tvar b Beta19\n\ts := 0\n\
         \tfor _, x := range v {\n\t\ts += a.Guardar19(x) + b.Guardar19(x)\n\t}\n\treturn s\n}\n",
    );
    let v = secuencia(&d.0, "Ambigua");
    let pasos = pasos_con(&v, "Guardar19");
    assert_eq!(pasos.len(), 2, "{v}");
    for p in &pasos {
        assert_eq!(p["has_loop"], json!(true), "{v}");
        assert!(p.get("inside_loop").is_none(), "{v}");
    }
}

#[test]
fn go_archivo_ilegible_sin_marca_y_sin_error() {
    let d = proyecto_go();
    std::fs::write(d.0.join("src").join("roto.go"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    let v = secuencia(&d.0, "Ambos");
    assert_eq!(buscar_paso(&v, "GuardarZ")["inside_loop"], json!(true), "{v}");
    let (code, text, _) = run(&d.0, &["--sequence", "Ambos"]);
    assert_eq!(code, 0, "{text}");
}

// ------------------------------------------------------------- TypeScript

fn proyecto_ts() -> Dir {
    let d = fixture("bucles-19gl-ts");
    write(&d.0, "mcview.toml", TOML_TS);
    write(
        &d.0,
        "src/app.ts",
        "export function guardarZ(x: number): number {\n  let s = 0;\n  for (let i = 0; i < x; i++) { s = i; }\n  return s;\n}\n\
         export function plana(x: number): number { return x + 1; }\n\
         export function fabrica(): number[] { return [1, 2]; }\n\
         export function vigente(): boolean { return false; }\n\
         export function ambos(v: number[]): number {\n  let t = 0;\n  for (const x of v) { t += guardarZ(x); }\n  return t;\n}\n\
         export function soloLlamante(v: number[]): number {\n  let t = 0;\n  for (const x of v) { t += plana(x); }\n  return t;\n}\n\
         export function soloLlamada(x: number): number {\n  return guardarZ(x);\n}\n\
         export function enCabecera(): number {\n  let t = 0;\n  for (const x of fabrica()) { t += plana(x); }\n  return t;\n}\n\
         export function enCondicion(): number {\n  while (vigente()) { return plana(1); }\n  return 0;\n}\n\
         export function enDo(): number {\n  let t = 0;\n  do { t += plana(1); } while (vigente());\n  return t;\n}\n\
         export function enRetorno(): number {\n  for (const x of [1]) { return plana(x); }\n  return 0;\n}\n\
         export function enLanzamiento(): number {\n  for (const x of [1]) { throw plana(x); }\n  return 0;\n}\n\
         export function definidaDentro(v: number[]): number {\n  let t = 0;\n  for (const x of v) {\n    const interna = (y: number): number => plana(y);\n    t += interna(x);\n  }\n  return t;\n}\n\
         export function conMapa(v: number[]): number {\n  const ys = v.map((y) => plana(y));\n  return ys.length;\n}\n\
         export function conForEach(v: number[]): number {\n  v.forEach((y) => { plana(y); });\n  return v.length;\n}\n\
         export function conMapaLiteral(): number {\n  const ys = [1, 2].map((y) => guardarZ(y));\n  return ys.length;\n}\n\
         export function conEncadenado(s: string): number {\n  const ys = s.split(\",\").map((y) => plana(y.length));\n  return ys.length;\n}\n\
         export async function conAwait(v: number[]): Promise<number> {\n  let t = 0;\n  for (const x of v) { t += await plana(x); }\n  return t;\n}\n\
         export function enForIn(o: object): number {\n  let t = 0;\n  for (const k in o) { t += plana(1); }\n  return t;\n}\n\
         export function conDesde(v: unknown): number {\n  const ys = Array.from(v as any).map((y) => plana(y));\n  return ys.length;\n}\n\
         export function conClaves(o: object): number {\n  const ys = Object.keys(o).map((k) => plana(k.length));\n  return ys.length;\n}\n\
         export function conTipoArray(v: Array<number>): number {\n  const ys = v.map((y) => plana(y));\n  return ys.length;\n}\n\
         export function conVariableAnotada(): number {\n  const xs: number[] = fabrica();\n  const ys = xs.map((y) => plana(y));\n  return ys.length;\n}\n\
         export function* conYield(v: number[]) {\n  for (const x of v) { yield plana(x); }\n}\n\
         export class CajaTs {\n  guardarMetodo(x: number): number {\n    let s = 0;\n    for (let i = 0; i < x; i++) { s = i; }\n    return s;\n  }\n  recargarMetodo(v: number[]): number {\n    let t = 0;\n    for (const x of v) { t += this.guardarMetodo(x); }\n    return t;\n  }\n}\n",
    );
    d
}

#[test]
fn typescript_bucle_en_ambos_solo_llamante_y_solo_llamada() {
    let d = proyecto_ts();
    let v = secuencia(&d.0, "ambos");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    let pel = buscar_paso(&v, "guardarZ");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
    let (code, text, _) = run(&d.0, &["--sequence", "ambos"]);
    assert_eq!(code, 0, "{text}");
    let linea = text.lines().find(|l| l.contains("guardarZ")).expect("step line");
    assert!(linea.contains("loop, inside a loop"), "{text}");

    let v = secuencia(&d.0, "soloLlamante");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "plana").get("has_loop").is_none(), "{v}");

    let v = secuencia(&d.0, "soloLlamada");
    assert!(v["tree"].get("has_loop").is_none(), "{v}");
    let pel = buscar_paso(&v, "guardarZ");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert!(pel.get("inside_loop").is_none(), "{v}");
}

#[test]
fn typescript_posiciones_y_cortes() {
    let d = proyecto_ts();
    let v = secuencia(&d.0, "enCabecera");
    assert!(buscar_paso(&v, "fabrica").get("inside_loop").is_none(), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "enCondicion");
    assert_eq!(buscar_paso(&v, "vigente")["inside_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");

    let v = secuencia(&d.0, "enDo");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "vigente")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "enRetorno");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");

    let v = secuencia(&d.0, "enLanzamiento");
    assert!(buscar_paso(&v, "plana").get("inside_loop").is_none(), "{v}");

    let v = secuencia(&d.0, "definidaDentro");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    if let Some(pel) = buscar(&v["tree"], "plana") {
        assert!(pel.get("inside_loop").is_none(), "{v}");
    }

    // `await` y `yield` no cortan; `for…in` también es bucle.
    let v = secuencia(&d.0, "conAwait");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");
    let v = secuencia(&d.0, "conYield");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");
    let v = secuencia(&d.0, "enForIn");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");
}

#[test]
fn typescript_recorrido_con_funcion_y_receptor_visto() {
    let d = proyecto_ts();
    let v = secuencia(&d.0, "conMapa");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "conMapaLiteral");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    let pel = buscar_paso(&v, "guardarZ");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "conEncadenado");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    let v = secuencia(&d.0, "conForEach");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{v}");

    for entrada in ["conDesde", "conClaves", "conTipoArray", "conVariableAnotada"] {
        let v = secuencia(&d.0, entrada);
        assert_eq!(v["tree"]["has_loop"], json!(true), "{entrada}: {v}");
        assert_eq!(buscar_paso(&v, "plana")["inside_loop"], json!(true), "{entrada}: {v}");
    }
}

#[test]
fn typescript_receptor_desconocido_sin_marca() {
    let d = fixture("bucles-19gl-ts-desc");
    write(&d.0, "mcview.toml", TOML_TS);
    write(
        &d.0,
        "src/app.ts",
        "export function plana(x: number): number { return x + 1; }\n\
         export function conDesconocido(u) {\n  const ys = u.map((y) => plana(y));\n  return ys.length;\n}\n",
    );
    let v = secuencia(&d.0, "conDesconocido");
    assert!(v["tree"].get("has_loop").is_none(), "{v}");
    if let Some(pel) = buscar(&v["tree"], "plana") {
        assert!(pel.get("inside_loop").is_none(), "{v}");
    }
}

#[test]
fn typescript_metodo_de_clase() {
    let d = proyecto_ts();
    let v = secuencia(&d.0, "recargarMetodo");
    assert_eq!(v["tree"]["has_loop"], json!(true), "{v}");
    let pel = buscar_paso(&v, "guardarMetodo");
    assert_eq!(pel["has_loop"], json!(true), "{v}");
    assert_eq!(pel["inside_loop"], json!(true), "{v}");
}

#[test]
fn typescript_llamada_ambigua_nunca_marca() {
    let d = fixture("bucles-19gl-ts-amb");
    write(&d.0, "mcview.toml", TOML_TS);
    write(
        &d.0,
        "src/app.ts",
        "export class AlfaTs {\n  guardar(x: number): number {\n    let s = 0;\n    for (let i = 0; i < x; i++) { s = i; }\n    return s;\n  }\n}\n\
         export class BetaTs {\n  guardar(x: number): number {\n    let s = 0;\n    for (let i = 0; i < x; i++) { s = i; }\n    return s;\n  }\n}\n\
         export function ambiguaTs(v: number[]): number {\n  const a = new AlfaTs();\n  const b = new BetaTs();\n  let t = 0;\n  for (const x of v) { t += a.guardar(x) + b.guardar(x); }\n  return t;\n}\n",
    );
    let v = secuencia(&d.0, "ambiguaTs");
    // Solo los pasos directos: `new AlfaTs()` también cuelga el método de su clase.
    let pasos: Vec<&Value> = v["tree"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["name"] == "guardar")
        .collect();
    assert_eq!(pasos.len(), 2, "{v}");
    for p in &pasos {
        assert_eq!(p["has_loop"], json!(true), "{v}");
        assert!(p.get("inside_loop").is_none(), "{v}");
    }
}

#[test]
fn typescript_archivo_ilegible_sin_marca_y_sin_error() {
    let d = proyecto_ts();
    std::fs::write(d.0.join("src").join("roto.ts"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    let v = secuencia(&d.0, "ambos");
    assert_eq!(buscar_paso(&v, "guardarZ")["inside_loop"], json!(true), "{v}");
    let (code, text, _) = run(&d.0, &["--sequence", "ambos"]);
    assert_eq!(code, 0, "{text}");
}
