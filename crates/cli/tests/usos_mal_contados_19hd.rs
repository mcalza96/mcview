//! T-RUST-19HD (cli): `--orient` deja de contar tres usos mal contados.
//!
//! 1. La clase TS ya no figura como usuaria de sus propios miembros
//!    (solo el enlace de contención, apartado como `linked`); un uso
//!    real escrito en el cuerpo de la clase sigue saliendo.
//! 2. Una función propia llamada como una nativa (`max`) enlaza solo
//!    si el nombre está a la vista de verdad: mismo paquete en Go,
//!    mismo módulo o importado en Python.
//! 3. Leer una pieza de un objeto TS (`api.uno()`, desestructuración
//!    sencilla) ya no cuenta como leerlo entero; entero, resto,
//!    `[clave]`, alias, anidado o `typeof` quedan como hoy.
//!
//! Cada caso corre en frío (`MCVIEW_EXTRACT_NO_CACHE=1`) y en
//! caliente (sin la variable), y los tres ejemplos principales
//! también por texto y MCP. Nombres inventados.
//!
//! Vuelta 2: `Object.assign(destino, { … })` a nivel de módulo suma
//! las piezas a la tabla del destino — `<Caja.Titulo/>`,
//! `<Caja.Titulo>…</Caja.Titulo>` y `Caja.Titulo` acotan a `Titulo`
//! en el mismo archivo y en otro; el destino pelado o pasado entero
//! queda como hoy (alcance entero, decidido: acotar solo el pelado
//! es dudoso cuando el objeto se pasa entero). Un objeto con spread
//! o clave calculada, de superficie o de una fuente asignada, no
//! acota. Tampoco acota una base reasignada en el archivo ni el
//! lado izquierdo pelado de una asignación. En Go, el paquete es
//! (carpeta, nombre): `p_test` no ve lo definido en `p`.
//!
//! Vuelta 3: la forma declarada `const Caja = Object.assign(Raiz,
//! { … })` — ejecutar la tabla pelada (`<Caja>`, `<Caja/>`, `Caja()`,
//! `new Caja()`) acota a la raíz del `Object.assign` cuando es una
//! función, clase o constante con nombre (pelada de `forwardRef`/
//! `memo` vale lo que esa expresión nombra); pasarla entera como
//! valor conserva el alcance de hoy. Sin raíz segura, o con una
//! fuente no llana, queda entero como hoy.
//!
//! Vuelta 4: manda la clave escrita, no el valor — `{ Boton: CajaBoton }`
//! leído como `<Caja.Boton/>`, `"uno": hazUno`, el método `uno() { … }`
//! del objeto— y una pieza cuyo valor no es un símbolo del proyecto
//! (`{ Fuera: Base.Popup }`, `{ n: 3 }`) acota a nada: las demás piezas
//! no reciben esa lectura. Entero, clave no escrita, spread/clave
//! calculada y anidados quedan como hoy.

mod common;
use common::*;

use serde_json::{json, Value};
use std::process::{Command, Stdio};
use std::io::Write as _;

fn toml(dir: &Dir, lang: &str, dirs: &[&str]) {
    let ds = dirs.iter().map(|d| format!("\"{d}/\"")).collect::<Vec<_>>().join(", ");
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"{lang}\"\n\n\
             [roots]\ndirs = [{ds}]\n\n[modules]\n\"App\" = [{ds}]\n"
        ),
    );
}

fn orient(dir: &Dir, target: &str, frio: bool) -> Value {
    let mut cmd = Command::new(bin());
    cmd.args(["--orient", target, "--no-twins", "--json"]).current_dir(&dir.0);
    if frio {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    } else {
        cmd.env_remove("MCVIEW_EXTRACT_NO_CACHE");
    }
    let out = cmd.output().unwrap();
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{target}: {}", String::from_utf8_lossy(&out.stdout)))
}

fn texto(dir: &Dir, target: &str, frio: bool) -> String {
    let mut cmd = Command::new(bin());
    cmd.args(["--orient", target, "--no-twins"]).current_dir(&dir.0);
    if frio {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    } else {
        cmd.env_remove("MCVIEW_EXTRACT_NO_CACHE");
    }
    let out = cmd.output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn mcp_orient(dir: &Dir, target: &str, frio: bool) -> Value {
    let mut cmd = Command::new(bin());
    cmd.arg("--mcp").current_dir(&dir.0);
    if frio {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    } else {
        cmd.env_remove("MCVIEW_EXTRACT_NO_CACHE");
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let req = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "mcview_orient", "arguments": {"target": target, "twins": false, "full": true}}});
    writeln!(child.stdin.take().unwrap(), "{req}").unwrap();
    let out = child.wait_with_output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    serde_json::from_str(v["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
}

/// Una corrida caliente sin `--orient` (no construye el derivado):
/// deja la instantánea rápida escrita tal cual, para que la
/// siguiente lectura caliente tenga que materializar los hechos
/// desde la caché empaquetada.
fn existe_en_caliente(dir: &Dir, nombre: &str) {
    let out = Command::new(bin())
        .args(["--exists", nombre])
        .current_dir(&dir.0)
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
}

/// Proyección comparable frío/caliente de un objetivo.
fn proyeccion(v: &Value) -> Value {
    let mut filas = Vec::new();
    for t in v["symbol_targets"].as_array().cloned().unwrap_or_default() {
        let usos: Vec<Value> = t["uses"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|u| {
                json!([u["symbol"], u["file"], u["line"], u["via"].as_str().unwrap_or(""), u["module_ref"]])
            })
            .collect();
        filas.push(json!({
            "symbol": t["symbol"], "file": t["file"], "line": t["line"],
            "firm_users": t["firm_users"], "uses": usos,
            "linked": t["linked"].as_array().map(|a| a.len()).unwrap_or(0),
        }));
    }
    json!(filas)
}

/// Frío, caliente y segundo caliente deben decir lo mismo.
fn frio_y_caliente(dir: &Dir, target: &str) -> Value {
    let fria = orient(dir, target, true);
    let caliente = orient(dir, target, false);
    let otra = orient(dir, target, false);
    assert_eq!(proyeccion(&fria), proyeccion(&caliente), "frío vs caliente {target}");
    assert_eq!(proyeccion(&caliente), proyeccion(&otra), "caliente vs caliente {target}");
    fria
}

fn objetivo<'a>(v: &'a Value, file: &str) -> &'a Value {
    v["symbol_targets"]
        .as_array()
        .expect("symbol_targets")
        .iter()
        .find(|t| t["file"] == file)
        .unwrap_or_else(|| panic!("objetivo en {file}: {v}"))
}

fn usos(t: &Value) -> &Vec<Value> {
    t["uses"].as_array().expect("uses")
}

fn tiene_uso(t: &Value, simbolo: &str, archivo: &str) -> bool {
    usos(t).iter().any(|u| u["symbol"] == simbolo && u["file"] == archivo)
}

fn tiene_via(t: &Value, simbolo: &str, via: &str) -> bool {
    usos(t).iter().any(|u| u["symbol"] == simbolo && u["via"] == via)
}

fn sin_uso_de(t: &Value, simbolo: &str) -> bool {
    !usos(t).iter().any(|u| u["symbol"] == simbolo)
}

// --------------------------------------------------------------- TS: clase

fn proyecto_ts1_extra() -> Dir {
    let dir = fixture("19hd-ts1-extra");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/a.ts",
        "export class CajaUno {\n\
         \x20 abreUno() { return 1; }\n\
         \x20 correUno() { return this.abreUno(); }\n}\n\
         export class CajaDos {\n\
         \x20 abreDos() { return 1; }\n\
         \x20 campo = this.abreDos();\n}\n\
         export class CajaTres {\n\
         \x20 constructor() { this.abreTres(); }\n\
         \x20 abreTres() { return 1; }\n}\n\
         export class CajaCuatro { constructor() { this.abreCuatro(); } abreCuatro() { return 1; } }\n\
         export class CajaCinco {\n\
         \x20 abreCinco() { return 1; }\n\
         \x20 static { this.abreCinco(); }\n}\n\
         function marcaZumbadora(fn: unknown) { return fn; }\n\
         export class CajaSeis {\n\
         \x20 abreSeis() { return 1; }\n\
         \x20 @marcaZumbadora(this.abreSeis)\n\
         \x20 correSeis() { return 2; }\n}\n",
    );
    dir
}

#[test]
fn ts_clase_sola_no_cuenta_como_usuaria_de_su_metodo() {
    let dir = fixture("19hd-ts1-clase");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/a.ts",
        "export class CajaZumbadora {\n abreZumbadora() { return 1; }\n}\n",
    );
    let v = frio_y_caliente(&dir, "src/a.ts::abreZumbadora");
    let t = objetivo(&v, "src/a.ts");
    assert_eq!(t["firm_users"], 0, "{t}");
    assert!(usos(t).is_empty(), "{t}");
    assert_eq!(t["linked"].as_array().unwrap().len(), 1, "{t}");
    assert_eq!(t["linked"][0]["symbol"], "CajaZumbadora", "{t}");
    // La vivacidad no se mueve: sigue viva por anidamiento/producto.
    assert_eq!(t["state"], "ALIVE_NOT_PRODUCT", "{t}");
    let txt = texto(&dir, "src/a.ts::abreZumbadora", true);
    assert!(txt.contains("nobody uses this symbol"), "{txt}");
    let txt_caliente = texto(&dir, "src/a.ts::abreZumbadora", false);
    assert!(txt_caliente.contains("nobody uses this symbol"), "{txt_caliente}");
    let m = mcp_orient(&dir, "src/a.ts::abreZumbadora", true);
    assert_eq!(proyeccion(&m), proyeccion(&v), "MCP vs CLI");
}

#[test]
fn ts_usos_reales_en_el_cuerpo_de_la_clase_siguen() {
    let dir = proyecto_ts1_extra();
    for (metodo, quien) in [
        ("abreUno", "correUno"),
        ("abreDos", "CajaDos"),
        ("abreTres", "CajaTres"),
        ("abreCuatro", "CajaCuatro"),
        ("abreCinco", "CajaCinco"),
        ("abreSeis", "CajaSeis"),
    ] {
        let v = frio_y_caliente(&dir, &format!("src/a.ts::{metodo}"));
        let t = objetivo(&v, "src/a.ts");
        assert!(
            tiene_uso(t, quien, "src/a.ts"),
            "{metodo}: debe seguir contando el uso de {quien}: {t}"
        );
    }
}

#[test]
fn ts_miembros_varios_no_inventan_uso() {
    let dir = fixture("19hd-ts1-miembros");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/a.ts",
        "export class CajaEstatica {\n static abreEstatico() { return 1; }\n}\n\
         export class CajaFlecha {\n abreFlecha = () => 1;\n}\n\
         export class CajaFlechaUsada {\n abreFlechaUsada = () => 1;\n correFlecha() { return this.abreFlechaUsada(); }\n}\n\
         export class CajaAccesores {\n get valorZumbador() { return 1; }\n set valorZumbador(v: number) {}\n}\n\
         export function abreSuelta() { return 9; }\n\
         export const anonima = class {\n abreSuelta() { return 1; }\n};\n\
         export function fabricaZumbadora() {\n class InteriorZumbadora {\n abreInterior() { return 1; }\n }\n return InteriorZumbadora;\n}\n\
         export class BaseZumbadora {\n abreHerencia() { return 1; }\n}\n\
         export class HijaZumbadora extends BaseZumbadora {\n abreHerencia() { return 2; }\n}\n\
         export interface FormaZumbadora {\n abreInterfaz(): number;\n}\n\
         export class RedondaZumbadora implements FormaZumbadora {\n abreInterfaz() { return 1; }\n}\n\
         export function abreLiteral() { return 9; }\n\
         export const literal = {\n abreLiteral() { return 1; }\n};\n",
    );
    for metodo in ["abreEstatico", "abreFlecha", "abreSuelta", "abreInterior", "abreInterfaz", "abreLiteral"] {
        let v = frio_y_caliente(&dir, &format!("src/a.ts::{metodo}"));
        let t = objetivo(&v, "src/a.ts");
        assert_eq!(t["firm_users"], 0, "{metodo}: {t}");
        assert!(usos(t).is_empty(), "{metodo}: {t}");
    }
    // La flecha sí usada cuenta desde el método que la llama.
    let v = frio_y_caliente(&dir, "src/a.ts::abreFlechaUsada");
    let t = objetivo(&v, "src/a.ts");
    assert!(tiene_uso(t, "correFlecha", "src/a.ts"), "{t}");
    // Herencia: ni la base ni la redefinición tienen uso firme de su clase.
    let v = orient(&dir, "src/a.ts::abreHerencia", true);
    for t in v["symbol_targets"].as_array().unwrap() {
        assert_eq!(t["firm_users"], 0, "{t}");
    }
    // Getter/setter: no son símbolo; no debe inventarse un uso firme.
    let v = orient(&dir, "src/a.ts::valorZumbador", true);
    assert!(v["symbol_targets"].as_array().map(|a| a.is_empty()).unwrap_or(true), "{v}");
}

// --------------------------------------------------------------- Go / Python: nativa propia

fn proyecto_go(extra_a: &str, b: &str) -> Dir {
    let dir = fixture("19hd-go");
    toml(&dir, "go", &["paquete"]);
    write(&dir, "go.mod", "module ejemplozumbador\n\ngo 1.22\n");
    write(&dir, "paquete/a.go", extra_a);
    if !b.is_empty() {
        write(&dir, "paquete/b.go", b);
    }
    dir
}

#[test]
fn go_max_propia_en_el_mismo_paquete_enlaza() {
    let dir = proyecto_go(
        "package demo\nfunc max(a, b int) int { return a }\nfunc UsaMismo() int { return max(1, 2) }\n",
        "package demo\nfunc UsaOtro() int { return max(3, 4) }\n",
    );
    let v = frio_y_caliente(&dir, "paquete/a.go::max");
    let t = objetivo(&v, "paquete/a.go");
    assert!(tiene_uso(t, "UsaMismo", "paquete/a.go"), "{t}");
    assert!(tiene_uso(t, "UsaOtro", "paquete/b.go"), "{t}");
    let m = mcp_orient(&dir, "paquete/a.go::max", true);
    assert_eq!(proyeccion(&m), proyeccion(&v), "MCP vs CLI");
    let txt = texto(&dir, "paquete/a.go::max", true);
    assert!(txt.contains("UsaOtro"), "{txt}");
}

#[test]
fn go_max_cares_no_enlazan_de_mas() {
    // Variable local y parámetro llamados `max` tapan.
    let dir = proyecto_go(
        "package demo\nfunc max(a, b int) int { return a }\n",
        "package demo\nfunc UsaVar() int { max := func(x, y int) int { return x }; return max(1, 2) }\n\
         func UsaParam(max func(int, int) int) int { return max(1, 2) }\n",
    );
    let v = frio_y_caliente(&dir, "paquete/a.go::max");
    let t = objetivo(&v, "paquete/a.go");
    assert_eq!(t["firm_users"], 0, "{t}");
    assert!(usos(t).is_empty(), "{t}");

    // Un método `max` no es la función `max`, y viceversa.
    let dir = proyecto_go(
        "package demo\nfunc max(a, b int) int { return a }\ntype CosaZ struct{}\nfunc (c CosaZ) max(a, b int) int { return b }\n",
        "package demo\nfunc Usa() int { return max(1, 2) }\n",
    );
    let v = frio_y_caliente(&dir, "paquete/a.go::max");
    let t = objetivo(&v, "paquete/a.go");
    assert!(tiene_uso(t, "Usa", "paquete/b.go"), "{t}");
    let v = orient(&dir, "paquete/a.go:4", true);
    let tm = objetivo(&v, "paquete/a.go");
    assert_eq!(tm["firm_users"], 0, "método max: {tm}");

    // Uso sin llamar: la función como valor también cuenta.
    let dir = proyecto_go(
        "package demo\nfunc max(a, b int) int { return a }\n",
        "package demo\nvar OperacionZ = max\n",
    );
    let v = frio_y_caliente(&dir, "paquete/a.go::max");
    let t = objetivo(&v, "paquete/a.go");
    assert!(tiene_uso(t, "OperacionZ", "paquete/b.go"), "{t}");
}

#[test]
fn go_max_otro_paquete_y_archivos_de_prueba() {
    // Otro paquete define `max`; este lo usa como builtin: sin enlace.
    let dir = fixture("19hd-go-otros");
    toml(&dir, "go", &["uno", "dos"]);
    write(&dir, "go.mod", "module ejemplozumbador\n\ngo 1.22\n");
    write(&dir, "uno/a.go", "package uno\nfunc Usa() int { return max(1, 2) }\n");
    write(&dir, "dos/b.go", "package dos\nfunc max(a, b int) int { return a }\n");
    let v = frio_y_caliente(&dir, "dos/b.go::max");
    let t = objetivo(&v, "dos/b.go");
    assert_eq!(t["firm_users"], 0, "{t}");

    // Un archivo de prueba del paquete sí puede usarla.
    let dir = proyecto_go("package demo\nfunc max(a, b int) int { return a }\n", "");
    write(
        &dir,
        "paquete/a_test.go",
        "package demo\nimport \"testing\"\nfunc TestUsaZ(t *testing.T) { if max(1, 2) != 1 { t.Fail() } }\n",
    );
    let v = frio_y_caliente(&dir, "paquete/a.go::max");
    let t = objetivo(&v, "paquete/a.go");
    assert!(tiene_uso(t, "TestUsaZ", "paquete/a_test.go"), "{t}");

    // Definida solo en el archivo de prueba: el paquete normal no la ve.
    let dir = fixture("19hd-go-testdefine");
    toml(&dir, "go", &["paquete"]);
    write(&dir, "go.mod", "module ejemplozumbador\n\ngo 1.22\n");
    write(&dir, "paquete/a_test.go", "package demo\nfunc max(a, b int) int { return a }\n");
    write(&dir, "paquete/b.go", "package demo\nfunc Usa() int { return max(1, 2) }\n");
    let v = frio_y_caliente(&dir, "paquete/a_test.go::max");
    let t = objetivo(&v, "paquete/a_test.go");
    assert_eq!(t["firm_users"], 0, "{t}");
}

#[test]
fn go_tipo_propio_con_nombre_predeclarado_enlaza() {
    let dir = proyecto_go(
        "package demo\ntype error struct{ msg string }\nfunc (e error) Error() string { return e.msg }\nfunc HazZ() error { return error{msg: \"x\"} }\n",
        "",
    );
    let v = frio_y_caliente(&dir, "paquete/a.go::error");
    let t = objetivo(&v, "paquete/a.go");
    assert!(tiene_uso(t, "HazZ", "paquete/a.go"), "{t}");
}

fn proyecto_py(files: &[(&str, &str)]) -> Dir {
    let dir = fixture("19hd-py");
    toml(&dir, "python", &["src"]);
    for (rel, contenido) in files {
        write(&dir, rel, contenido);
    }
    dir
}

#[test]
fn py_max_propia_de_modulo_e_importada_enlaza() {
    let dir = proyecto_py(&[
        ("src/m.py", "def max(a, b):\n    return a if a > b else b\ndef usa_zumb():\n    return max(1, 2)\n"),
        ("src/u.py", "from m import max\ndef corre_zumb():\n    return max(3, 4)\n"),
    ]);
    let v = frio_y_caliente(&dir, "src/m.py::max");
    let t = objetivo(&v, "src/m.py");
    assert!(tiene_uso(t, "usa_zumb", "src/m.py"), "{t}");
    assert!(tiene_uso(t, "corre_zumb", "src/u.py"), "{t}");
    let m = mcp_orient(&dir, "src/m.py::max", true);
    assert_eq!(proyeccion(&m), proyeccion(&v), "MCP vs CLI");
}

#[test]
fn py_max_cares_no_enlazan_de_mas() {
    // Función anidada y parámetro tapan al de módulo; el método no cuenta.
    let dir = proyecto_py(&[(
        "src/m.py",
        "def max(a, b):\n    return a\n\
         def exterior_zumb():\n    def max(a, b):\n        return b\n    return max(1, 2)\n\
         def por_parametro(max):\n    return max(1, 2)\n\
         class CosaZumbadora:\n    def max(self, a, b):\n        return b\n\
         def por_metodo(c):\n    return c.max(1, 2)\n",
    )]);
    let v = frio_y_caliente(&dir, "src/m.py::max");
    let t = objetivo(&v, "src/m.py");
    // Solo el objetivo de módulo (línea 1): sin usos firmes de los otros.
    let modulo = v["symbol_targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["line"] == 1)
        .unwrap_or_else(|| panic!("objetivo de módulo: {v}"))
        .clone();
    assert_eq!(modulo["line"], 1, "{modulo}");
    assert_eq!(modulo["firm_users"], 0, "{modulo}");
    // La anidada sí recibe el uso de su propio ámbito.
    let v = orient(&dir, "src/m.py:4", true);
    let anidada = objetivo(&v, "src/m.py");
    assert!(tiene_uso(&anidada, "exterior_zumb", "src/m.py"), "{anidada}");

    // Import con `as`: enlaza al nombre importado, no al local.
    let dir = proyecto_py(&[
        ("src/m.py", "def otra_zumb(a, b):\n    return a\n"),
        ("src/u.py", "from m import otra_zumb as max\ndef corre_zumb():\n    return max(1, 2)\n"),
    ]);
    let v = frio_y_caliente(&dir, "src/m.py::otra_zumb");
    let t = objetivo(&v, "src/m.py");
    assert!(tiene_uso(t, "corre_zumb", "src/u.py"), "{t}");

    // `import *` y `builtins.max` no ligan el nombre: queda como hoy.
    for u in [
        "from m import *\ndef corre_zumb():\n    return max(1, 2)\n",
        "import builtins\ndef corre_zumb():\n    return builtins.max(1, 2)\n",
    ] {
        let dir = proyecto_py(&[
            ("src/m.py", "def max(a, b):\n    return a\n"),
            ("src/u.py", u),
        ]);
        let v = frio_y_caliente(&dir, "src/m.py::max");
        let t = objetivo(&v, "src/m.py");
        assert_eq!(t["firm_users"], 0, "{t}");
    }

    // Reasignación: `max = doble` ya no es la `max` del otro módulo.
    let dir = proyecto_py(&[
        ("src/m.py", "def max(a, b):\n    return a\n"),
        ("src/u.py", "def doble_zumb(a, b):\n    return a + b\nmax = doble_zumb\ndef corre_zumb():\n    return max(1, 2)\n"),
    ]);
    let v = frio_y_caliente(&dir, "src/m.py::max");
    let t = objetivo(&v, "src/m.py");
    assert_eq!(t["firm_users"], 0, "{t}");

    // Uso sin llamar: la función como valor cuenta.
    let dir = proyecto_py(&[(
        "src/m.py",
        "def max(a, b):\n    return a\noperacion_zumb = max\n",
    )]);
    let v = frio_y_caliente(&dir, "src/m.py::max");
    let t = objetivo(&v, "src/m.py");
    assert_eq!(t["firm_users"], 1, "{t}");
}

// --------------------------------------------------------------- TS: pieza de objeto

const API_Z: &str =
    "export function piezaUnoZ() { return 1; }\nexport function piezaDosZ() { return 2; }\nexport const apiZumbadora = { piezaUnoZ, piezaDosZ };\n";

fn proyecto_ts3(api: &str, uso: &str) -> Dir {
    let dir = fixture("19hd-ts3");
    toml(&dir, "typescript", &["src"]);
    write(&dir, "src/api.ts", api);
    write(&dir, "src/use.ts", uso);
    dir
}

#[test]
fn ts3_pieza_nombrada_solo_cuenta_para_ella() {
    let dir = proyecto_ts3(
        API_Z,
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora() { return apiZumbadora.piezaUnoZ(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    let t = objetivo(&v, "src/api.ts");
    assert!(sin_uso_de(t, "correZumbadora"), "dos no debe recibir el uso de corre: {t}");
    let v = frio_y_caliente(&dir, "src/api.ts::piezaUnoZ");
    let t = objetivo(&v, "src/api.ts");
    assert!(tiene_uso(t, "correZumbadora", "src/use.ts"), "{t}");
    let txt = texto(&dir, "src/api.ts::piezaDosZ", true);
    assert!(!txt.contains("(via apiZumbadora)"), "{txt}");
    let m = mcp_orient(&dir, "src/api.ts::piezaDosZ", true);
    assert_eq!(proyeccion(&m), proyeccion(&orient(&dir, "src/api.ts::piezaDosZ", true)), "MCP vs CLI");
    // En caliente también vía MCP no aparece.
    let m2 = mcp_orient(&dir, "src/api.ts::piezaDosZ", false);
    assert_eq!(proyeccion(&m), proyeccion(&m2), "MCP frío vs caliente");
}

#[test]
fn ts3_dos_piezas_en_la_misma_linea_cada_una_la_suya() {
    let dir = proyecto_ts3(
        API_Z,
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora() { apiZumbadora.piezaUnoZ(); return apiZumbadora.piezaDosZ(); }\n",
    );
    for pieza in ["piezaUnoZ", "piezaDosZ"] {
        let v = frio_y_caliente(&dir, &format!("src/api.ts::{pieza}"));
        let t = objetivo(&v, "src/api.ts");
        assert!(tiene_uso(t, "correZumbadora", "src/use.ts"), "{pieza}: {t}");
        assert!(!tiene_via(t, "correZumbadora", "apiZumbadora"), "{pieza} sin vía: {t}");
    }
}

#[test]
fn ts3_casos_que_quedan_como_hoy() {
    // Objeto entero: todas las piezas reciben la vía, como hoy.
    let dir = proyecto_ts3(
        API_Z,
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora(x: unknown) { return x(apiZumbadora); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(tiene_via(objetivo(&v, "src/api.ts"), "correZumbadora", "apiZumbadora"), "{v}");

    // Desestructuración con resto: entero, como hoy.
    let dir = proyecto_ts3(
        API_Z,
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora() { const { piezaUnoZ, ...restoZ } = apiZumbadora; return piezaUnoZ(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(tiene_via(objetivo(&v, "src/api.ts"), "correZumbadora", "apiZumbadora"), "{v}");

    // Acceso con clave variable o literal entre corchetes: como hoy.
    for uso in [
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora(clave: string) { return apiZumbadora[clave](); }\n",
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora() { return apiZumbadora[\"piezaUnoZ\"](); }\n",
    ] {
        let dir = proyecto_ts3(API_Z, uso);
        let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
        assert!(tiene_via(objetivo(&v, "src/api.ts"), "correZumbadora", "apiZumbadora"), "{v}");
    }

    // Objeto anidado y objeto dentro de otro: como hoy.
    let dir = proyecto_ts3(
        "export function computeZumbadora() { return 1; }\nexport const tablaZumbadora = { retZumbadora: { runZumbadora: computeZumbadora } };\n",
        "import { tablaZumbadora } from \"./api\";\nexport function correZumbadora() { return tablaZumbadora.retZumbadora.runZumbadora(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::computeZumbadora");
    assert!(tiene_via(objetivo(&v, "src/api.ts"), "correZumbadora", "tablaZumbadora"), "{v}");

    let dir = proyecto_ts3(
        &format!("{API_Z}export const cajaZumbadora = {{ apiZumbadora }};\n"),
        "import { cajaZumbadora } from \"./api\";\nexport function correZumbadora() { return cajaZumbadora.apiZumbadora.piezaUnoZ(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(tiene_via(objetivo(&v, "src/api.ts"), "correZumbadora", "cajaZumbadora"), "{v}");

    // `typeof` del objeto entero (y de una pieza en tipo): como hoy.
    let dir = proyecto_ts3(
        API_Z,
        "import { apiZumbadora } from \"./api\";\nexport type TipoApiZ = typeof apiZumbadora;\nexport function correZumbadora(x: TipoApiZ) { return x; }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(tiene_via(objetivo(&v, "src/api.ts"), "TipoApiZ", "apiZumbadora"), "{v}");

    // `Object.assign` con el objeto entero como destino: como hoy.
    let dir = proyecto_ts3(
        "export function tituloZumbador() { return 1; }\nexport function otroZumbador() { return 2; }\nexport const raizZumbadora = { tituloZumbador, otroZumbador };\n",
        "import { raizZumbadora, tituloZumbador } from \"./api\";\nexport function correZumbadora() { return Object.assign(raizZumbadora, { tituloZumbador }); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::otroZumbador");
    assert!(tiene_via(objetivo(&v, "src/api.ts"), "correZumbadora", "raizZumbadora"), "{v}");
}

#[test]
fn ts3_casos_nombrados_que_si_acotan() {
    // Desestructuración sencilla: solo la pieza.
    let dir = proyecto_ts3(
        API_Z,
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora() { const { piezaUnoZ } = apiZumbadora; return piezaUnoZ(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(sin_uso_de(objetivo(&v, "src/api.ts"), "correZumbadora"), "{v}");

    // Acceso opcional por su nombre: solo la pieza.
    let dir = proyecto_ts3(
        API_Z,
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora() { return apiZumbadora?.piezaUnoZ(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(sin_uso_de(objetivo(&v, "src/api.ts"), "correZumbadora"), "{v}");

    // `as const` no cambia la lectura por pieza.
    let dir = proyecto_ts3(
        "export function piezaUnoZ() { return 1; }\nexport function piezaDosZ() { return 2; }\nexport const apiZumbadora = { piezaUnoZ, piezaDosZ } as const;\n",
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora() { return apiZumbadora.piezaUnoZ(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(sin_uso_de(objetivo(&v, "src/api.ts"), "correZumbadora"), "{v}");

    // Reexportación por un barril: solo la pieza.
    let dir = fixture("19hd-ts3-reexport");
    toml(&dir, "typescript", &["src"]);
    write(&dir, "src/api.ts", API_Z);
    write(&dir, "src/barril.ts", "export { apiZumbadora } from \"./api\";\n");
    write(
        &dir,
        "src/use.ts",
        "import { apiZumbadora } from \"./barril\";\nexport function correZumbadora() { return apiZumbadora.piezaUnoZ(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(sin_uso_de(objetivo(&v, "src/api.ts"), "correZumbadora"), "{v}");

    // `export default { … }`: como hoy (sin vía desde el uso punteado).
    let dir = proyecto_ts3(
        "export function piezaUnoZ() { return 1; }\nexport function piezaDosZ() { return 2; }\nexport default { piezaUnoZ, piezaDosZ };\n",
        "import apiZumbadora from \"./api\";\nexport function correZumbadora() { return apiZumbadora.piezaUnoZ(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(sin_uso_de(objetivo(&v, "src/api.ts"), "correZumbadora"), "{v}");
    let v = frio_y_caliente(&dir, "src/api.ts::piezaUnoZ");
    assert!(tiene_uso(objetivo(&v, "src/api.ts"), "correZumbadora", "src/use.ts"), "{v}");

    // JSX con miembro: solo el componente nombrado.
    let dir = fixture("19hd-ts3-jsx");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/api.tsx",
        "export function TituloZumbador() { return null; }\nexport function OtroZumbador() { return null; }\nexport const CajaZumbadora = { TituloZumbador, OtroZumbador };\n",
    );
    write(
        &dir,
        "src/use.tsx",
        "import { cajaZumbadora } from \"./api\";\nexport function AppZumbadora() { return <cajaZumbadora.TituloZumbador />; }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::OtroZumbador");
    assert!(sin_uso_de(objetivo(&v, "src/api.tsx"), "AppZumbadora"), "{v}");
    let v = frio_y_caliente(&dir, "src/api.tsx::TituloZumbador");
    assert!(tiene_uso(objetivo(&v, "src/api.tsx"), "AppZumbadora", "src/use.tsx"), "{v}");

    // Vuelta 4: alias en la definición (`{ piezaUnoZ: otraZ }`) acota
    // a la clave escrita, no al objeto entero como hasta la vuelta 3.
    let dir = proyecto_ts3(
        "export function otraZumbadora() { return 1; }\nexport function piezaDosZ() { return 2; }\nexport const apiZumbadora = { piezaUnoZ: otraZumbadora, piezaDosZ };\n",
        "import { apiZumbadora } from \"./api\";\nexport function correZumbadora() { return apiZumbadora.piezaUnoZ(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::piezaDosZ");
    assert!(sin_uso_de(objetivo(&v, "src/api.ts"), "correZumbadora"), "{v}");
    let v = frio_y_caliente(&dir, "src/api.ts::otraZumbadora");
    assert!(tiene_uso(objetivo(&v, "src/api.ts"), "correZumbadora", "src/use.ts"), "{v}");
}

// --------------------------------------------------------------- Vuelta 2: Object.assign

const COMP_Z: &str =
    "export function TituloZumbador() { return null; }\nexport function TextoZumbador() { return null; }\n";

const USO_CAJA_Z: &str = "import { CajaZumbadora } from \"./api\";\n\
     export function AppTitulo() { return <CajaZumbadora.TituloZumbador />; }\n\
     export function AppTexto() { return <CajaZumbadora.TextoZumbador>hola</CajaZumbadora.TextoZumbador>; }\n\
     export function AppExpr() { return CajaZumbadora.TituloZumbador; }\n\
     export function AppBare() { return <CajaZumbadora />; }\n\
     export function AppWhole(x: unknown) { return x(CajaZumbadora); }\n";

fn proyecto_assign(api: &str, uso: &str) -> Dir {
    let dir = fixture("19hd-assign");
    toml(&dir, "typescript", &["src"]);
    write(&dir, "src/comp.tsx", COMP_Z);
    write(&dir, "src/api.tsx", api);
    write(&dir, "src/use.tsx", uso);
    dir
}

#[test]
fn ts_assign_acota_jsx_y_expresion_en_mismo_y_otro_archivo() {
    let dir = proyecto_assign(
        "import { TituloZumbador, TextoZumbador } from \"./comp\";\n\
         export const CajaZumbadora = {};\n\
         Object.assign(CajaZumbadora, { TituloZumbador: TituloZumbador, TextoZumbador });\n\
         export function AppTituloLocal() { return <CajaZumbadora.TituloZumbador />; }\n\
         export function AppTextoLocal() { return <CajaZumbadora.TextoZumbador>hola</CajaZumbadora.TextoZumbador>; }\n\
         export function AppExprLocal() { return CajaZumbadora.TituloZumbador; }\n",
        USO_CAJA_Z,
    );
    let v = frio_y_caliente(&dir, "src/comp.tsx::TituloZumbador");
    let t = objetivo(&v, "src/comp.tsx");
    assert!(tiene_via(t, "AppTitulo", "CajaZumbadora"), "otro archivo, autocerrado: {t}");
    assert!(tiene_via(t, "AppExpr", "CajaZumbadora"), "otro archivo, expresión: {t}");
    assert!(tiene_uso(t, "AppTituloLocal", "src/api.tsx"), "mismo archivo: {t}");
    assert!(tiene_uso(t, "AppExprLocal", "src/api.tsx"), "mismo archivo: {t}");
    assert!(sin_uso_de(t, "AppTexto"), "Texto no recibe la de Titulo: {t}");
    assert!(sin_uso_de(t, "AppTextoLocal"), "Texto no recibe la local: {t}");
    // El destino pelado y el pasado entero quedan como hoy: alcance entero.
    assert!(tiene_via(t, "AppBare", "CajaZumbadora"), "pelado, como hoy: {t}");
    assert!(tiene_via(t, "AppWhole", "CajaZumbadora"), "entero, como hoy: {t}");

    let v = frio_y_caliente(&dir, "src/comp.tsx::TextoZumbador");
    let t = objetivo(&v, "src/comp.tsx");
    assert!(tiene_via(t, "AppTexto", "CajaZumbadora"), "otro archivo, apertura/cierre: {t}");
    assert!(tiene_uso(t, "AppTextoLocal", "src/api.tsx"), "mismo archivo: {t}");
    assert!(sin_uso_de(t, "AppTitulo"), "Titulo no recibe la de Texto: {t}");
    assert!(sin_uso_de(t, "AppExprLocal"), "Titulo no recibe la local: {t}");
    assert!(tiene_via(t, "AppBare", "CajaZumbadora"), "pelado, como hoy: {t}");
}

#[test]
fn ts_assign_sobre_funcion_raiz_cuenta_las_piezas() {
    let dir = proyecto_assign(
        "import { TituloZumbador, TextoZumbador } from \"./comp\";\n\
         export function RaizZumbadora() { return null; }\n\
         Object.assign(RaizZumbadora, { TituloZumbador: TituloZumbador, TextoZumbador });\n\
         export { RaizZumbadora as CajaZumbadora };\n",
        USO_CAJA_Z,
    );
    let v = frio_y_caliente(&dir, "src/comp.tsx::TituloZumbador");
    let t = objetivo(&v, "src/comp.tsx");
    assert!(tiene_via(t, "AppTitulo", "CajaZumbadora"), "{t}");
    assert!(tiene_via(t, "AppExpr", "CajaZumbadora"), "{t}");
    assert!(sin_uso_de(t, "AppTexto"), "{t}");
    let v = frio_y_caliente(&dir, "src/comp.tsx::TextoZumbador");
    let t = objetivo(&v, "src/comp.tsx");
    assert!(tiene_via(t, "AppTexto", "CajaZumbadora"), "{t}");
    assert!(sin_uso_de(t, "AppTitulo"), "{t}");
    // La arista directa al destino pelado queda como hoy.
    let v = frio_y_caliente(&dir, "src/api.tsx::RaizZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_uso(t, "AppBare", "src/use.tsx"), "pelado a Raiz, como hoy: {t}");
}

#[test]
fn ts_assign_con_spread_o_clave_calculada_no_acota() {
    // Una fuente con spread tras una llana: entero, como hoy (sin perderla).
    let dir = proyecto_assign(
        "import { TituloZumbador, TextoZumbador } from \"./comp\";\n\
         export const OtrosZumbadores = { TituloZumbador: TextoZumbador };\n\
         export const CajaZumbadora = {};\n\
         Object.assign(CajaZumbadora, { TituloZumbador: TituloZumbador, TextoZumbador });\n\
         Object.assign(CajaZumbadora, { ...OtrosZumbadores });\n",
        USO_CAJA_Z,
    );
    let v = frio_y_caliente(&dir, "src/comp.tsx::TextoZumbador");
    let t = objetivo(&v, "src/comp.tsx");
    assert!(tiene_via(t, "AppTitulo", "CajaZumbadora"), "spread: entero: {t}");

    // Una fuente con clave calculada tras una llana: entero, como hoy.
    let dir = proyecto_assign(
        "import { TituloZumbador, TextoZumbador } from \"./comp\";\n\
         export const CajaZumbadora = {};\n\
         Object.assign(CajaZumbadora, { TituloZumbador: TituloZumbador, TextoZumbador });\n\
         export const claveZumbadora = \"TituloZumbador\";\n\
         Object.assign(CajaZumbadora, { [claveZumbadora]: TextoZumbador });\n",
        USO_CAJA_Z,
    );
    let v = frio_y_caliente(&dir, "src/comp.tsx::TextoZumbador");
    let t = objetivo(&v, "src/comp.tsx");
    assert!(tiene_via(t, "AppTitulo", "CajaZumbadora"), "calculada: entero: {t}");
}

// --------------------------------------------------------------- Vuelta 2: riesgos TS de la vuelta 1

#[test]
fn ts3_spread_en_la_definicion_no_pierde_piezas_reales() {
    let dir = fixture("19hd-ts3-spreaddef");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/comp.ts",
        "export function unoOtraZ() { return 10; }\nexport function dosOtraZ() { return 20; }\n",
    );
    write(
        &dir,
        "src/api.ts",
        "import { unoOtraZ, dosOtraZ } from \"./comp\";\n\
         export const otrosZumbadores = { unoZumbador: unoOtraZ, dosZumbador: dosOtraZ };\n\
         export function unoZumbador() { return 1; }\n\
         export function dosZumbador() { return 2; }\n\
         export const apiDespues = { unoZumbador, dosZumbador, ...otrosZumbadores };\n\
         export const apiAntes = { ...otrosZumbadores, unoZumbador, dosZumbador };\n",
    );
    write(
        &dir,
        "src/use.ts",
        "import { apiDespues, apiAntes } from \"./api\";\n\
         export function correDespues() { return apiDespues.unoZumbador(); }\n\
         export function correAntes() { return apiAntes.unoZumbador(); }\n",
    );
    // Con spread detrás, `unoZumbador` es el de `otros`: su uso no se pierde.
    // Con spread delante manda lo escrito, pero entero tampoco pierde nada.
    for (pieza, corre, api) in [
        ("unoOtraZ", "correDespues", "apiDespues"),
        ("dosOtraZ", "correDespues", "apiDespues"),
        ("unoOtraZ", "correAntes", "apiAntes"),
        ("dosOtraZ", "correAntes", "apiAntes"),
    ] {
        let v = frio_y_caliente(&dir, &format!("src/comp.ts::{pieza}"));
        let t = objetivo(&v, "src/comp.ts");
        assert!(tiene_via(t, corre, api), "{pieza} desde {corre} vía {api}: {t}");
    }
}

#[test]
fn ts3_base_reasignada_y_escritura_de_pieza_no_pierden_uso_real() {
    let dir = fixture("19hd-ts3-reasignada");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/api.ts",
        "export function unoZumbador() { return 1; }\n\
         export function dosZumbador() { return 2; }\n\
         export const apiZumbadora = { unoZumbador, dosZumbador };\n\
         export const otraZumbadora = { unoZumbador: dosZumbador, dosZumbador: unoZumbador };\n",
    );
    write(
        &dir,
        "src/use.ts",
        "import { apiZumbadora, otraZumbadora } from \"./api\";\n\
         apiZumbadora = otraZumbadora;\n\
         export function correReasignado() { return apiZumbadora.unoZumbador(); }\n\
         export function correLet() { let apiLet = apiZumbadora; apiLet = otraZumbadora; return apiLet.unoZumbador(); }\n\
         export function correEscritura() { apiZumbadora.unoZumbador = otraZumbadora; return correReasignado; }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::dosZumbador");
    let t = objetivo(&v, "src/api.ts");
    // Tras reasignar, `api.unoZumbador()` es la pieza de `otra` (dos): no se pierde.
    assert!(tiene_via(t, "correReasignado", "apiZumbadora"), "reasignado: {t}");
    // El `let` reasignado conserva la vía entera de la asignación.
    assert!(tiene_via(t, "correLet", "otraZumbadora"), "let reasignado: {t}");
    // Escribir `api.unoZumbador = …` no acota: conserva el alcance de hoy.
    assert!(tiene_via(t, "correEscritura", "apiZumbadora"), "escritura de pieza: {t}");
    let v = frio_y_caliente(&dir, "src/api.ts::unoZumbador");
    let t = objetivo(&v, "src/api.ts");
    assert!(tiene_uso(t, "correReasignado", "src/use.ts"), "{t}");
    assert!(tiene_uso(t, "correEscritura", "src/use.ts"), "{t}");
}

// --------------------------------------------------------------- Vuelta 2: riesgos Go

#[test]
fn go_paquetes_p_y_p_test_en_la_misma_carpeta_no_se_mecen() {
    // `demo_test` no ve el `max` de `demo` sin calificar; el interno sí.
    let dir = proyecto_go(
        "package demo\nfunc max(a, b int) int { return a }\nfunc UsaNormal() int { return max(1, 2) }\n",
        "",
    );
    write(
        &dir,
        "paquete/a_ext_test.go",
        "package demo_test\nimport \"testing\"\nfunc TestUsaExterno(t *testing.T) { if max(1, 2) != 1 { t.Fail() } }\n",
    );
    write(
        &dir,
        "paquete/a_int_test.go",
        "package demo\nfunc UsaInternoTest() int { return max(5, 6) }\n",
    );
    let v = frio_y_caliente(&dir, "paquete/a.go::max");
    let t = objetivo(&v, "paquete/a.go");
    assert!(tiene_uso(t, "UsaNormal", "paquete/a.go"), "{t}");
    assert!(tiene_uso(t, "UsaInternoTest", "paquete/a_int_test.go"), "{t}");
    assert!(sin_uso_de(t, "TestUsaExterno"), "el externo no lo ve: {t}");

    // Definido solo en el externo: el normal no lo toma como propio.
    let dir = fixture("19hd-go-extdefine");
    toml(&dir, "go", &["paquete"]);
    write(&dir, "go.mod", "module ejemplozumbador\n\ngo 1.22\n");
    write(&dir, "paquete/a.go", "package demo\nfunc UsaNormal() int { return max(1, 2) }\n");
    write(&dir, "paquete/b_ext_test.go", "package demo_test\nfunc max(a, b int) int { return a }\n");
    let v = frio_y_caliente(&dir, "paquete/b_ext_test.go::max");
    let t = objetivo(&v, "paquete/b_ext_test.go");
    assert_eq!(t["firm_users"], 0, "{t}");
    assert!(usos(t).is_empty(), "{t}");
}

#[test]
fn go_cambio_de_contenido_con_cache_caliente_coincide_con_frio() {
    let dir = fixture("19hd-go-cambio");
    toml(&dir, "go", &["paquete"]);
    write(&dir, "go.mod", "module ejemplozumbador\n\ngo 1.22\n");
    write(&dir, "paquete/a.go", "package demo\nfunc UsaNormal() int { return max(1, 2) }\n");
    write(&dir, "paquete/b.go", "package demo\nfunc OtraZ() int { return 1 }\n");
    // Siembra la caché con los hechos pelados de `a.go` (sin `max` propio).
    existe_en_caliente(&dir, "UsaNormal");

    // `b.go` pasa a definir `max`: la primera corrida caliente no es
    // `--orient`; frío y caliente deben decir lo mismo después.
    write(&dir, "paquete/b.go", "package demo\nfunc max(a, b int) int { return a }\n");
    existe_en_caliente(&dir, "UsaNormal");
    let frio = orient(&dir, "paquete/b.go::max", true);
    let caliente = orient(&dir, "paquete/b.go::max", false);
    let otra_caliente = orient(&dir, "paquete/b.go::max", false);
    assert_eq!(proyeccion(&frio), proyeccion(&caliente), "define: frío vs caliente");
    assert_eq!(proyeccion(&caliente), proyeccion(&otra_caliente), "define: caliente x2");
    assert!(tiene_uso(objetivo(&caliente, "paquete/b.go"), "UsaNormal", "paquete/a.go"), "{caliente}");

    // Cambia el archivo que usa: renombra quien llama, sigue enlazando.
    write(&dir, "paquete/a.go", "package demo\nfunc UsaNormalDos() int { return max(1, 2) }\n");
    existe_en_caliente(&dir, "UsaNormalDos");
    let frio = orient(&dir, "paquete/b.go::max", true);
    let caliente = orient(&dir, "paquete/b.go::max", false);
    assert_eq!(proyeccion(&frio), proyeccion(&caliente), "renombra: frío vs caliente");
    assert!(tiene_uso(objetivo(&caliente, "paquete/b.go"), "UsaNormalDos", "paquete/a.go"), "{caliente}");

    // `b.go` deja de definirlo: vuelve el predeclarado, frío = caliente.
    write(&dir, "paquete/b.go", "package demo\nfunc OtraZ() int { return 1 }\n");
    existe_en_caliente(&dir, "UsaNormalDos");
    let frio = orient(&dir, "paquete/b.go::max", true);
    let caliente = orient(&dir, "paquete/b.go::max", false);
    assert_eq!(proyeccion(&frio), proyeccion(&caliente), "desdefine: frío vs caliente");
    assert!(
        caliente["symbol_targets"].as_array().map(|a| a.is_empty()).unwrap_or(true),
        "sin max propio en b.go: {caliente}"
    );
}

// --------------------------------------------------------------- Vuelta 3: Object.assign declarada

const DECLARADA_Z3: &str =
    "function TroncoZumbador() { return null; }\n\
     function RamaZumbadora() { return null; }\n\
     function HojaZumbadora() { return null; }\n\
     export const MazoZumbador = Object.assign(TroncoZumbador, { RamaZumbadora: RamaZumbadora, HojaZumbadora: HojaZumbadora });\n";

fn proyecto_vuelta3(api: &str, uso: &str) -> Dir {
    let dir = fixture("19hd-v3decl");
    toml(&dir, "typescript", &["src"]);
    write(&dir, "src/api.tsx", api);
    write(&dir, "src/use.tsx", uso);
    dir
}

#[test]
fn ts3_declarada_pelada_solo_la_raiz_en_mismo_y_otro_archivo() {
    let dir = proyecto_vuelta3(
        &format!(
            "{DECLARADA_Z3}export function ArmaLocal() {{ return (<MazoZumbador>\n\
             <MazoZumbador.RamaZumbadora />\n</MazoZumbador>); }}\n"
        ),
        "import { MazoZumbador } from \"./api\";\n\
         export function ArmaRama() { return <MazoZumbador><MazoZumbador.RamaZumbadora /></MazoZumbador>; }\n\
         export function ArmaPelada() { return <MazoZumbador />; }\n\
         export function ArmaLlama() { return MazoZumbador(); }\n\
         export function ArmaMulti() { return (<MazoZumbador>\n<MazoZumbador.HojaZumbadora />\n</MazoZumbador>); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::TroncoZumbador");
    let t = objetivo(&v, "src/api.tsx");
    for quien in ["ArmaRama", "ArmaPelada", "ArmaLlama", "ArmaMulti"] {
        assert!(tiene_via(t, quien, "MazoZumbador"), "raíz desde {quien}: {t}");
    }
    assert!(tiene_uso(t, "ArmaLocal", "src/api.tsx"), "raíz local: {t}");

    let v = frio_y_caliente(&dir, "src/api.tsx::RamaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_uso(t, "ArmaRama", "src/use.tsx"), "{t}");
    assert!(tiene_uso(t, "ArmaLocal", "src/api.tsx"), "{t}");
    for quien in ["ArmaPelada", "ArmaLlama", "ArmaMulti"] {
        assert!(sin_uso_de(t, quien), "la pelada no ejecuta la pieza ({quien}): {t}");
    }

    let v = frio_y_caliente(&dir, "src/api.tsx::HojaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_uso(t, "ArmaMulti", "src/use.tsx"), "{t}");
    for quien in ["ArmaRama", "ArmaPelada", "ArmaLlama", "ArmaLocal"] {
        assert!(sin_uso_de(t, quien), "Hoja no recibe la de {quien}: {t}");
    }
    let txt = texto(&dir, "src/api.tsx::HojaZumbadora", true);
    assert!(!txt.contains("(via MazoZumbador)"), "{txt}");
    assert!(!txt.contains("ArmaRama"), "{txt}");
    let m = mcp_orient(&dir, "src/api.tsx::HojaZumbadora", true);
    assert_eq!(proyeccion(&m), proyeccion(&v), "MCP vs CLI");
}

#[test]
fn ts3_declarada_con_alias_acota_y_entera_conserva() {
    let dir = proyecto_vuelta3(
        DECLARADA_Z3,
        "import { MazoZumbador as OtroZumbador } from \"./api\";\n\
         export function ArmaRama() { return <OtroZumbador><OtroZumbador.RamaZumbadora /></OtroZumbador>; }\n\
         export function ArmaLlama() { return OtroZumbador(); }\n\
         export function ArmaEntera(x: unknown) { return x(OtroZumbador); }\n\
         export function ArmaCopia() { const copiaZumbadora = { ...OtroZumbador }; return OtroZumbador[\"RamaZumbadora\"]; }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::TroncoZumbador");
    let t = objetivo(&v, "src/api.tsx");
    for quien in ["ArmaRama", "ArmaLlama", "ArmaEntera"] {
        assert!(tiene_via(t, quien, "OtroZumbador"), "{quien}: {t}");
    }

    let v = frio_y_caliente(&dir, "src/api.tsx::RamaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_uso(t, "ArmaRama", "src/use.tsx"), "{t}");
    assert!(sin_uso_de(t, "ArmaLlama"), "{t}");
    assert!(tiene_via(t, "ArmaEntera", "OtroZumbador"), "entera: {t}");
    assert!(tiene_via(t, "ArmaCopia", "OtroZumbador"), "spread/subíndice: {t}");

    let v = frio_y_caliente(&dir, "src/api.tsx::HojaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(sin_uso_de(t, "ArmaRama"), "{t}");
    assert!(sin_uso_de(t, "ArmaLlama"), "{t}");
    assert!(tiene_via(t, "ArmaEntera", "OtroZumbador"), "entera: {t}");
    assert!(tiene_via(t, "ArmaCopia", "OtroZumbador"), "spread: {t}");
}

#[test]
fn ts3_declarada_por_indice_y_con_forwardref() {
    let dir = fixture("19hd-v3barril");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/api.tsx",
        "import { forwardRef } from \"react\";\n\
         function TroncoZumbador() { return null; }\n\
         function RamaZumbadora() { return null; }\n\
         function HojaZumbadora() { return null; }\n\
         export const MazoZumbador = Object.assign(forwardRef(TroncoZumbador), { RamaZumbadora: RamaZumbadora, HojaZumbadora: HojaZumbadora });\n",
    );
    write(&dir, "src/index.tsx", "export { MazoZumbador } from \"./api\";\n");
    write(
        &dir,
        "src/use.tsx",
        "import { MazoZumbador } from \"./index\";\n\
         export function ArmaRama() { return <MazoZumbador><MazoZumbador.RamaZumbadora /></MazoZumbador>; }\n\
         export function ArmaPelada() { return <MazoZumbador />; }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::TroncoZumbador");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_via(t, "ArmaRama", "MazoZumbador"), "forwardRef: {t}");
    assert!(tiene_via(t, "ArmaPelada", "MazoZumbador"), "forwardRef pelada: {t}");

    let v = frio_y_caliente(&dir, "src/api.tsx::RamaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_uso(t, "ArmaRama", "src/use.tsx"), "{t}");
    assert!(sin_uso_de(t, "ArmaPelada"), "{t}");

    let v = frio_y_caliente(&dir, "src/api.tsx::HojaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(sin_uso_de(t, "ArmaRama"), "{t}");
    assert!(sin_uso_de(t, "ArmaPelada"), "{t}");
}

#[test]
fn ts3_declarada_como_valor_entero_conserva_todas_las_piezas() {
    let dir = proyecto_vuelta3(
        DECLARADA_Z3,
        "import { MazoZumbador } from \"./api\";\n\
         export function ArmaEntera(x: unknown) { return x(MazoZumbador); }\n\
         export function ArmaAsignacion() { const copiaZumbadora = MazoZumbador; return copiaZumbadora; }\n\
         export function ArmaSpread() { const copiaZumbadora = { ...MazoZumbador }; return copiaZumbadora; }\n\
         export function ArmaClave(claveZumbadora: string) { return MazoZumbador[claveZumbadora]; }\n",
    );
    for pieza in ["RamaZumbadora", "HojaZumbadora"] {
        let v = frio_y_caliente(&dir, &format!("src/api.tsx::{pieza}"));
        let t = objetivo(&v, "src/api.tsx");
        for quien in ["ArmaEntera", "ArmaAsignacion", "ArmaSpread", "ArmaClave"] {
            assert!(tiene_via(t, quien, "MazoZumbador"), "{pieza} entera desde {quien}: {t}");
        }
    }
}

#[test]
fn ts3_declarada_raiz_desconocida_o_fuente_no_llana_no_pierde_nada() {
    let uso = "import { MazoZumbador } from \"./api\";\n\
               export function ArmaPelada() { return <MazoZumbador />; }\n";
    for api in [
        // Raíz anónima: no se sabe a quién acotar.
        "function RamaZumbadora() { return null; }\n\
         function HojaZumbadora() { return null; }\n\
         export const MazoZumbador = Object.assign(() => null, { RamaZumbadora: RamaZumbadora, HojaZumbadora: HojaZumbadora });\n",
        // Envoltura desconocida: no está en la lista fija de envoltorios.
        "function TroncoZumbador() { return null; }\n\
         function RamaZumbadora() { return null; }\n\
         function HojaZumbadora() { return null; }\n\
         export const MazoZumbador = Object.assign(ocultaZumbadora(TroncoZumbador), { RamaZumbadora: RamaZumbadora, HojaZumbadora: HojaZumbadora });\n",
        // Fuente con spread tras una llana: entero, como hoy.
        "function TroncoZumbador() { return null; }\n\
         function RamaZumbadora() { return null; }\n\
         function HojaZumbadora() { return null; }\n\
         const otrosZumbadores = { HojaZumbadora };\n\
         export const MazoZumbador = Object.assign(TroncoZumbador, { RamaZumbadora: RamaZumbadora, ...otrosZumbadores });\n",
        // Fuente con clave calculada: entero, como hoy.
        "function TroncoZumbador() { return null; }\n\
         function RamaZumbadora() { return null; }\n\
         function HojaZumbadora() { return null; }\n\
         const claveZumbadora = \"HojaZumbadora\";\n\
         export const MazoZumbador = Object.assign(TroncoZumbador, { RamaZumbadora: RamaZumbadora, [claveZumbadora]: HojaZumbadora });\n",
    ] {
        let dir = proyecto_vuelta3(api, uso);
        let v = frio_y_caliente(&dir, "src/api.tsx::HojaZumbadora");
        let t = objetivo(&v, "src/api.tsx");
        assert!(
            tiene_via(t, "ArmaPelada", "MazoZumbador"),
            "sin raíz segura no se pierde la pieza: {t}"
        );
    }
}

#[test]
fn ts3_raiz_clase_o_constante_flecha_y_destino_funcion_e_importada() {
    // Raíz clase declarada y raíz constante funcional.
    let dir = fixture("19hd-v3clase");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/api.tsx",
        "class TroncoZumbador { render() { return null; } }\n\
         const RamaZumbadora = () => null;\n\
         function HojaZumbadora() { return null; }\n\
         export const MazoZumbador = Object.assign(TroncoZumbador, { RamaZumbadora: RamaZumbadora, HojaZumbadora: HojaZumbadora });\n\
         export const MazoFlechaZumbadora = Object.assign(RamaZumbadora, { HojaZumbadora: HojaZumbadora });\n",
    );
    write(
        &dir,
        "src/use.tsx",
        "import { MazoZumbador, MazoFlechaZumbadora } from \"./api\";\n\
         export function ArmaClase() { return <MazoZumbador />; }\n\
         export function ArmaFlecha() { return <MazoFlechaZumbadora />; }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::TroncoZumbador");
    assert!(tiene_via(objetivo(&v, "src/api.tsx"), "ArmaClase", "MazoZumbador"), "{v}");
    let v = frio_y_caliente(&dir, "src/api.tsx::RamaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_via(t, "ArmaFlecha", "MazoFlechaZumbadora"), "{t}");
    assert!(sin_uso_de(t, "ArmaClase"), "pieza del de clase: {t}");
    let v = frio_y_caliente(&dir, "src/api.tsx::HojaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(sin_uso_de(t, "ArmaClase"), "{t}");
    assert!(sin_uso_de(t, "ArmaFlecha"), "{t}");

    // Instrucción sobre una función: la pelada es el destino mismo.
    let dir = proyecto_vuelta3(
        "export function TroncoZumbador() { return null; }\n\
         function RamaZumbadora() { return null; }\n\
         function HojaZumbadora() { return null; }\n\
         Object.assign(TroncoZumbador, { RamaZumbadora: RamaZumbadora, HojaZumbadora: HojaZumbadora });\n\
         export { TroncoZumbador as MazoZumbador };\n",
        "import { MazoZumbador } from \"./api\";\n\
         export function ArmaPelada() { return <MazoZumbador />; }\n\
         export function ArmaEntera(x: unknown) { return x(MazoZumbador); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::TroncoZumbador");
    assert!(tiene_uso(objetivo(&v, "src/api.tsx"), "ArmaPelada", "src/use.tsx"), "{v}");
    let v = frio_y_caliente(&dir, "src/api.tsx::HojaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(sin_uso_de(t, "ArmaPelada"), "{t}");
    assert!(tiene_via(t, "ArmaEntera", "MazoZumbador"), "entera: {t}");

    // Raíz importada desde otro archivo del proyecto.
    let dir = proyecto_vuelta3(
        "import { TroncoZumbador } from \"./tronco\";\n\
         function RamaZumbadora() { return null; }\n\
         function HojaZumbadora() { return null; }\n\
         export const MazoZumbador = Object.assign(TroncoZumbador, { RamaZumbadora: RamaZumbadora, HojaZumbadora: HojaZumbadora });\n",
        "import { MazoZumbador } from \"./api\";\n\
         export function ArmaPelada() { return <MazoZumbador />; }\n",
    );
    write(&dir, "src/tronco.tsx", "export function TroncoZumbador() { return null; }\n");
    let v = frio_y_caliente(&dir, "src/tronco.tsx::TroncoZumbador");
    assert!(tiene_via(objetivo(&v, "src/tronco.tsx"), "ArmaPelada", "MazoZumbador"), "{v}");
    let v = frio_y_caliente(&dir, "src/api.tsx::HojaZumbadora");
    assert!(sin_uso_de(objetivo(&v, "src/api.tsx"), "ArmaPelada"), "{v}");
}

// --------------------------------------------------------------- Vuelta 4: clave escrita

#[test]
fn ts4_declarada_alias_y_fuera_acotan_en_mismo_y_otro_archivo() {
    let dir = fixture("19hd-v4decl");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/api.tsx",
        "import { BaseInventadaZ } from \"libinventada\";\n\
         function PivoteZumbador() { return null; }\n\
         function PiezaBotonZumbadora() { return null; }\n\
         function PiezaTextoZumbadora() { return null; }\n\
         export const MazoZumbador = Object.assign(PivoteZumbador, { BotonZumbador: PiezaBotonZumbadora, FueraZumbador: BaseInventadaZ.PopupZumbador, TextoZumbador: PiezaTextoZumbadora });\n\
         export function UsaLocalZumbadora() { return <MazoZumbador><MazoZumbador.BotonZumbador /><MazoZumbador.FueraZumbador /></MazoZumbador>; }\n",
    );
    write(
        &dir,
        "src/use.tsx",
        "import { MazoZumbador } from \"./api\";\n\
         export function UsaZumbadora() { return <MazoZumbador><MazoZumbador.BotonZumbador /><MazoZumbador.FueraZumbador /></MazoZumbador>; }\n\
         export function UsaPiezaZumbadora() { return <MazoZumbador.BotonZumbador />; }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::PivoteZumbador");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_via(t, "UsaZumbadora", "MazoZumbador"), "raíz pelada: {t}");
    assert!(tiene_uso(t, "UsaLocalZumbadora", "src/api.tsx"), "raíz local: {t}");
    assert!(sin_uso_de(t, "UsaPiezaZumbadora"), "la pieza sola no ejecuta la raíz: {t}");

    let v = frio_y_caliente(&dir, "src/api.tsx::PiezaBotonZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_uso(t, "UsaZumbadora", "src/use.tsx"), "otro archivo: {t}");
    assert!(tiene_uso(t, "UsaPiezaZumbadora", "src/use.tsx"), "pieza sola: {t}");
    assert!(tiene_uso(t, "UsaLocalZumbadora", "src/api.tsx"), "mismo archivo: {t}");

    let v = frio_y_caliente(&dir, "src/api.tsx::PiezaTextoZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    for quien in ["UsaZumbadora", "UsaPiezaZumbadora", "UsaLocalZumbadora"] {
        assert!(sin_uso_de(t, quien), "Texto no recibe la de Boton/Fuera ({quien}): {t}");
    }
    let txt = texto(&dir, "src/api.tsx::PiezaTextoZumbadora", true);
    assert!(!txt.contains("(via MazoZumbador)"), "{txt}");
    assert!(!txt.contains("UsaZumbadora"), "{txt}");
    let m = mcp_orient(&dir, "src/api.tsx::PiezaTextoZumbadora", true);
    assert_eq!(proyeccion(&m), proyeccion(&v), "MCP vs CLI");
}

#[test]
fn ts4_literal_clave_alias_texto_metodo_y_sin_simbolo() {
    let api = "export function hazPiezaZumbadora() { return 1; }\n\
               export function dosZumbadora() { return 2; }\n\
               export const libInventadaZumbadora = { valorZumbador: () => 3 };\n\
               export const apiZumbadora = {\n\
               \x20 unoZumbador: hazPiezaZumbadora,\n\
               \x20 \"fueraZumbador\": libInventadaZumbadora.valorZumbador,\n\
               \x20 dosZumbadora,\n\
               \x20 cuatroZumbador: 4,\n\
               \x20 tresZumbadora() { return hazPiezaZumbadora(); }\n\
               };\n";
    let dir = proyecto_ts3(
        api,
        "import { apiZumbadora } from \"./api\";\n\
         export function correUno() { return apiZumbadora.unoZumbador(); }\n\
         export function correFuera() { return apiZumbadora.fueraZumbador(); }\n\
         export function correCuatro() { return apiZumbadora.cuatroZumbador; }\n\
         export function correTres() { return apiZumbadora.tresZumbadora(); }\n\
         export function correDestructure() { const { unoZumbador } = apiZumbadora; return unoZumbador(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::hazPiezaZumbadora");
    let t = objetivo(&v, "src/api.ts");
    for quien in ["correUno", "correTres", "correDestructure"] {
        assert!(tiene_uso(t, quien, "src/use.ts"), "{quien} sí acota a hazPieza: {t}");
    }
    for quien in ["correFuera", "correCuatro"] {
        assert!(sin_uso_de(t, quien), "{quien} no es hazPieza: {t}");
    }
    let v = frio_y_caliente(&dir, "src/api.ts::dosZumbadora");
    let t = objetivo(&v, "src/api.ts");
    for quien in ["correUno", "correFuera", "correCuatro", "correTres", "correDestructure"] {
        assert!(sin_uso_de(t, quien), "dos no recibe la de {quien}: {t}");
    }

    // Entero y clave no escrita en el objeto: como hoy.
    let dir = proyecto_ts3(
        api,
        "import { apiZumbadora } from \"./api\";\n\
         export function correEntera(x: unknown) { return x(apiZumbadora); }\n\
         export function correNoEscrita() { return apiZumbadora.noEscritaZumbadora(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::dosZumbadora");
    let t = objetivo(&v, "src/api.ts");
    assert!(tiene_via(t, "correEntera", "apiZumbadora"), "entera: {t}");
    assert!(tiene_via(t, "correNoEscrita", "apiZumbadora"), "no escrita: {t}");
}

#[test]
fn ts4_assign_instruccion_alias_metodo_y_fuera() {
    let dir = fixture("19hd-v4instr");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/api.tsx",
        "import { BaseInventadaZ } from \"libinventada\";\n\
         function RamaZumbadora() { return null; }\n\
         function HojaZumbadora() { return null; }\n\
         export const MazoObjZumbador = {};\n\
         Object.assign(MazoObjZumbador, { RamaClaveZumbadora: RamaZumbadora, FueraClaveZumbadora: BaseInventadaZ.PopupZumbador, HojaClaveZumbadora: HojaZumbadora, SoloClaveZumbadora() { return null; } });\n",
    );
    write(
        &dir,
        "src/use.tsx",
        "import { MazoObjZumbador } from \"./api\";\n\
         export function UsaRamaZumbadora() { return <MazoObjZumbador.RamaClaveZumbadora />; }\n\
         export function UsaSoloZumbadora() { return <MazoObjZumbador.SoloClaveZumbadora />; }\n\
         export function UsaFueraZumbadora() { return MazoObjZumbador.FueraClaveZumbadora; }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::RamaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_uso(t, "UsaRamaZumbadora", "src/use.tsx"), "alias en otro archivo: {t}");
    assert!(sin_uso_de(t, "UsaSoloZumbadora"), "el método no es Rama: {t}");
    assert!(sin_uso_de(t, "UsaFueraZumbadora"), "Fuera no es Rama: {t}");
    let v = frio_y_caliente(&dir, "src/api.tsx::HojaZumbadora");
    let t = objetivo(&v, "src/api.tsx");
    for quien in ["UsaRamaZumbadora", "UsaSoloZumbadora", "UsaFueraZumbadora"] {
        assert!(sin_uso_de(t, quien), "Hoja no recibe la de {quien}: {t}");
    }
}

// --------------------------------------------------------------- Vuelta 5: revisión independiente (P1-P5)

const API_MUT_Z5: &str =
    "export function unoZ5() { return 1; }\nexport function dosZ5() { return 2; }\nexport const apiZ5 = { unoZ5, dosZ5 };\n";

#[test]
fn ts5_pieza_escrita_no_pierde_la_lectura_posterior() {
    // P1: mutar y leer en el mismo archivo (asignación pelada, patrón y
    // `delete`): el objeto no se acota, las dos piezas reciben la vía.
    for mutacion in [
        "apiZ5.unoZ5 = dosZ5;",
        "[apiZ5.unoZ5] = [dosZ5];",
        "delete apiZ5.unoZ5;",
    ] {
        let dir = proyecto_ts3(
            API_MUT_Z5,
            &format!(
                "import {{ apiZ5, dosZ5 }} from \"./api\";\n\
                 export function mutaZ5() {{ {mutacion} }}\n\
                 export function leeZ5() {{ return apiZ5.unoZ5(); }}\n"
            ),
        );
        // `dosZ5` solo recibía la vía entera: es la lectura que se perdía
        // al acotar tras mutar. `unoZ5` conserva además su arista directa.
        let v = frio_y_caliente(&dir, "src/api.ts::dosZ5");
        let t = objetivo(&v, "src/api.ts");
        assert!(
            tiene_via(t, "leeZ5", "apiZ5"),
            "{mutacion}: la lectura posterior no se pierde: {t}"
        );
        let v = frio_y_caliente(&dir, "src/api.ts::unoZ5");
        let t = objetivo(&v, "src/api.ts");
        assert!(tiene_uso(t, "leeZ5", "src/use.ts"), "{mutacion}: {t}");
    }
}

#[test]
fn ts5_assign_desde_otro_archivo_tapa_el_objeto_en_todas_partes() {
    // P1 global: quien muta está en un tercer archivo y quien lee en
    // otro; aun así el objeto queda entero en todas partes.
    let dir = fixture("19hd-v5-muta");
    toml(&dir, "typescript", &["src"]);
    write(&dir, "src/api.ts", API_MUT_Z5);
    write(
        &dir,
        "src/muta.ts",
        "import { apiZ5, dosZ5 } from \"./api\";\nObject.assign(apiZ5, { unoZ5: dosZ5 });\n",
    );
    write(
        &dir,
        "src/lee.ts",
        "import { apiZ5 } from \"./api\";\nexport function leeZ5() { return apiZ5.unoZ5(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::dosZ5");
    let t = objetivo(&v, "src/api.ts");
    assert!(tiene_via(t, "leeZ5", "apiZ5"), "desde otro archivo tampoco acota: {t}");
    let v = frio_y_caliente(&dir, "src/api.ts::unoZ5");
    let t = objetivo(&v, "src/api.ts");
    assert!(tiene_uso(t, "leeZ5", "src/lee.ts"), "{t}");
}

#[test]
fn ts5_pelada_y_entera_en_la_misma_linea_queda_entera() {
    // P2: ejecución pelada y valor entero en la misma línea: entero como
    // hoy; la pelada sola sigue acotando a la raíz.
    let dir = proyecto_vuelta3(
        "function RaizZ5() { return null; }\n\
         function TituloZ5() { return null; }\n\
         function TextoZ5() { return null; }\n\
         export const CajaZ5 = Object.assign(RaizZ5, { TituloZ5: TituloZ5, TextoZ5: TextoZ5 });\n",
        "import { CajaZ5 } from \"./api\";\n\
         export function UsaBareYEnteroZ5(x: unknown) { return (<span><CajaZ5 />{x(CajaZ5)}</span>); }\n\
         export function UsaBareSoloZ5() { return <CajaZ5 />; }\n\
         export function UsaEnteroSoloZ5(x: unknown) { return x(CajaZ5); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::TextoZ5");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_via(t, "UsaBareYEnteroZ5", "CajaZ5"), "entera en la línea: {t}");
    assert!(tiene_via(t, "UsaEnteroSoloZ5", "CajaZ5"), "entera sola: {t}");
    assert!(sin_uso_de(t, "UsaBareSoloZ5"), "la pelada sola no es Texto: {t}");
    let v = frio_y_caliente(&dir, "src/api.tsx::TituloZ5");
    let t = objetivo(&v, "src/api.tsx");
    assert!(tiene_via(t, "UsaBareYEnteroZ5", "CajaZ5"), "Titulo entera: {t}");
    assert!(sin_uso_de(t, "UsaBareSoloZ5"), "Titulo pelada sola: {t}");
    let v = frio_y_caliente(&dir, "src/api.tsx::RaizZ5");
    let t = objetivo(&v, "src/api.tsx");
    for quien in ["UsaBareYEnteroZ5", "UsaBareSoloZ5", "UsaEnteroSoloZ5"] {
        assert!(tiene_via(t, quien, "CajaZ5"), "raíz desde {quien}: {t}");
    }
}

#[test]
fn ts5_clave_repetida_gana_la_ultima_en_objeto_y_assign() {
    // P3 en el mismo objeto literal: gana la última escrita.
    let dir = proyecto_ts3(
        "export function fUnoZ5() { return 1; }\nexport function fDosZ5() { return 2; }\nexport function fTresZ5() { return 3; }\nexport const apiDupZ5 = { unoDupZ5: fUnoZ5, unoDupZ5: fDosZ5, tresDupZ5: fTresZ5 };\n",
        "import { apiDupZ5 } from \"./api\";\nexport function correDupZ5() { return apiDupZ5.unoDupZ5(); }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.ts::fDosZ5");
    assert!(tiene_uso(objetivo(&v, "src/api.ts"), "correDupZ5", "src/use.ts"), "{v}");
    let v = frio_y_caliente(&dir, "src/api.ts::fUnoZ5");
    assert!(sin_uso_de(objetivo(&v, "src/api.ts"), "correDupZ5"), "sobreescrita: {v}");
    let v = frio_y_caliente(&dir, "src/api.ts::fTresZ5");
    assert!(sin_uso_de(objetivo(&v, "src/api.ts"), "correDupZ5"), "otra pieza: {v}");

    // P3 en las fuentes de un mismo `Object.assign`: gana la última fuente.
    let dir = proyecto_vuelta3(
        "function RaizDupZ5() { return null; }\n\
         function TitAZ5() { return null; }\n\
         function TitBZ5() { return null; }\n\
         export const CajaDupZ5 = Object.assign(RaizDupZ5, { TitDupZ5: TitAZ5 }, { TitDupZ5: TitBZ5 });\n",
        "import { CajaDupZ5 } from \"./api\";\nexport function UsaTitDupZ5() { return <CajaDupZ5.TitDupZ5 />; }\n",
    );
    let v = frio_y_caliente(&dir, "src/api.tsx::TitBZ5");
    assert!(tiene_uso(objetivo(&v, "src/api.tsx"), "UsaTitDupZ5", "src/use.tsx"), "{v}");
    let v = frio_y_caliente(&dir, "src/api.tsx::TitAZ5");
    assert!(sin_uso_de(objetivo(&v, "src/api.tsx"), "UsaTitDupZ5"), "fuente tapada: {v}");
}

#[test]
fn ts5_clave_en_dos_instrucciones_no_inventa_uso_firme() {
    // P3 entre instrucciones: la clave no acota a ninguna de las dos
    // piezas; una clave sin repetir de esas mismas instrucciones sí.
    let dir = fixture("19hd-v5-dupinstr");
    toml(&dir, "typescript", &["src"]);
    write(
        &dir,
        "src/api.tsx",
        "export function TituloZ5A() { return null; }\n\
         export function TituloZ5B() { return null; }\n\
         export function OtraPiezaZ5() { return null; }\n\
         export const CajaZ5 = {};\n\
         Object.assign(CajaZ5, { TituloZ5: TituloZ5A, OtraZ5: OtraPiezaZ5 });\n\
         Object.assign(CajaZ5, { TituloZ5: TituloZ5B });\n",
    );
    write(
        &dir,
        "src/use.tsx",
        "import { CajaZ5 } from \"./api\";\n\
         export function UsaTitZ5() { return <CajaZ5.TituloZ5 />; }\n\
         export function UsaOtraZ5() { return <CajaZ5.OtraZ5 />; }\n",
    );
    for pieza in ["TituloZ5A", "TituloZ5B"] {
        let v = frio_y_caliente(&dir, &format!("src/api.tsx::{pieza}"));
        assert!(
            sin_uso_de(objetivo(&v, "src/api.tsx"), "UsaTitZ5"),
            "{pieza}: sin uso firme nuevo entre instrucciones: {v}"
        );
    }
    let v = frio_y_caliente(&dir, "src/api.tsx::OtraPiezaZ5");
    assert!(tiene_uso(objetivo(&v, "src/api.tsx"), "UsaOtraZ5", "src/use.tsx"), "otra clave sí: {v}");
}

#[test]
fn py5_del_de_modulo_tapa_el_nombre() {
    // P5: `del max` tapa igual que una reasignación, propio o importado.
    let dir = proyecto_py(&[(
        "src/m.py",
        "def max(a, b):\n    return a\ndel max\ndef usa_del_z5():\n    return max(1, 2)\n",
    )]);
    let v = frio_y_caliente(&dir, "src/m.py::max");
    let t = objetivo(&v, "src/m.py");
    assert_eq!(t["firm_users"], 0, "{t}");

    let dir = proyecto_py(&[
        ("src/m.py", "def max(a, b):\n    return a\n"),
        ("src/u.py", "from m import max\ndel max\ndef corre_del_z5():\n    return max(1, 2)\n"),
    ]);
    let v = frio_y_caliente(&dir, "src/m.py::max");
    let t = objetivo(&v, "src/m.py");
    // El `from m import max` sigue contando como enlace del módulo; lo
    // que `del` tapa es la llamada posterior.
    assert!(sin_uso_de(t, "corre_del_z5"), "{t}");
}

#[test]
fn go5_predeclarado_definido_en_el_paquete_en_varios_archivos() {
    // P4 (vía barata): sin segunda lectura, el grafo enlaza el
    // predeclarado definido en otro archivo del paquete, en frío y en
    // caliente, y no enlaza si ningún archivo del paquete lo define.
    let dir = fixture("19hd-v5-go");
    toml(&dir, "go", &["paquete"]);
    write(&dir, "go.mod", "module ejemplozumbador\n\ngo 1.22\n");
    write(&dir, "paquete/define.go", "package demo\nfunc max(a, b int) int { return a }\n");
    write(&dir, "paquete/uno.go", "package demo\nfunc UsaUnoZ5() int { return max(1, 2) }\n");
    write(&dir, "paquete/dos.go", "package demo\nfunc UsaDosZ5() int { return max(3, 4) }\n");
    write(&dir, "paquete/tres.go", "package demo\nfunc UsaTresZ5() int { return len(\"abc\") }\n");
    let v = frio_y_caliente(&dir, "paquete/define.go::max");
    let t = objetivo(&v, "paquete/define.go");
    assert!(tiene_uso(t, "UsaUnoZ5", "paquete/uno.go"), "{t}");
    assert!(tiene_uso(t, "UsaDosZ5", "paquete/dos.go"), "{t}");
    assert!(sin_uso_de(t, "UsaTresZ5"), "len sin definir no enlaza: {t}");
}

// --------------------------------------------------------------- Vuelta 6: segunda revisión (F1-F3)

const API_MUT_Z6: &str =
    "export function unoZ6() { return 1; }\nexport function dosZ6() { return 2; }\nexport const apiZ6 = { unoZ6, dosZ6 };\n";

fn proyecto_mut_z6(muta: &str) -> Dir {
    let dir = fixture("19hd-v6-muta");
    toml(&dir, "typescript", &["src"]);
    write(&dir, "src/api.ts", API_MUT_Z6);
    write(&dir, "src/muta.ts", muta);
    write(
        &dir,
        "src/lee.ts",
        "import { apiZ6 } from \"./api\";\nexport function leeZ6() { return apiZ6.unoZ6(); }\n",
    );
    dir
}

fn lee_ve_entero_z6(dir: &Dir, caso: &str) {
    let v = frio_y_caliente(dir, "src/api.ts::dosZ6");
    assert!(
        tiene_via(objetivo(&v, "src/api.ts"), "leeZ6", "apiZ6"),
        "{caso}: la lectura posterior no se pierde: {v}"
    );
    let v = frio_y_caliente(dir, "src/api.ts::unoZ6");
    assert!(tiene_uso(objetivo(&v, "src/api.ts"), "leeZ6", "src/lee.ts"), "{caso}: {v}");
}

#[test]
fn ts6_escrituras_compuestas_y_parentesis_no_pierden_la_lectura() {
    // F2 (solo formas directas): quien muta está en un tercer archivo;
    // la lectura de `leeZ6` en otro no se acota a `unoZ6` solo.
    for mutacion in [
        "apiZ6.unoZ6 += dosZ6;",
        "apiZ6.unoZ6 ||= dosZ6;",
        "apiZ6.unoZ6 &&= dosZ6;",
        "apiZ6.unoZ6 ??= dosZ6;",
        "(apiZ6).unoZ6 = dosZ6;",
    ] {
        let dir = proyecto_mut_z6(&format!(
            "import {{ apiZ6, dosZ6 }} from \"./api\";\n{mutacion}\n"
        ));
        lee_ve_entero_z6(&dir, mutacion);
    }
}

#[test]
fn ts6_assign_declarador_y_destino_pelado_tapan_api_ajena() {
    // F1: `Object.assign` sobre la tabla ajena como declarador (con y
    // sin export, y con paréntesis por fuera) o con el destino pelado
    // de paréntesis/`as` también es escritura de la pieza.
    for (caso, muta) in [
        (
            "declarador export",
            "export const outZ6 = Object.assign(apiZ6, { unoZ6: dosZ6 });\n",
        ),
        (
            "declarador sin export",
            "const outZ6 = Object.assign(apiZ6, { unoZ6: dosZ6 });\n",
        ),
        (
            "declarador entre paréntesis",
            "export const outZ6 = (Object.assign(apiZ6, { unoZ6: dosZ6 }));\n",
        ),
        ("destino entre paréntesis", "Object.assign((apiZ6), { unoZ6: dosZ6 });\n"),
        ("destino con as", "Object.assign(apiZ6 as unknown, { unoZ6: dosZ6 });\n"),
    ] {
        let dir = proyecto_mut_z6(&format!(
            "import {{ apiZ6, dosZ6 }} from \"./api\";\n{muta}"
        ));
        lee_ve_entero_z6(&dir, caso);
    }
}

#[test]
fn ts6_destino_pelado_en_definidor_suma_piezas() {
    // F1 (b) en el archivo definidor: el destino pelado de paréntesis
    // o con `as` suma las piezas igual que el pelado, y acota.
    for destino in ["(CajaZ6)", "CajaZ6 as unknown"] {
        let dir = proyecto_vuelta3(
            &format!(
                "function RaizZ6() {{ return null; }}\n\
                 function TituloZ6() {{ return null; }}\n\
                 function TextoZ6() {{ return null; }}\n\
                 export const CajaZ6 = {{}};\n\
                 Object.assign({destino}, {{ TituloZ6: TituloZ6, TextoZ6: TextoZ6 }});\n"
            ),
            "import { CajaZ6 } from \"./api\";\n\
             export function UsaTituloZ6() { return <CajaZ6.TituloZ6 />; }\n",
        );
        let v = frio_y_caliente(&dir, "src/api.tsx::TituloZ6");
        assert!(
            tiene_uso(objetivo(&v, "src/api.tsx"), "UsaTituloZ6", "src/use.tsx"),
            "destino {destino}: {v}"
        );
        let v = frio_y_caliente(&dir, "src/api.tsx::TextoZ6");
        assert!(sin_uso_de(objetivo(&v, "src/api.tsx"), "UsaTituloZ6"), "{v}");
    }
}

#[test]
fn ts6_patron_muy_anidado_no_se_cae_ni_pierde_la_lectura() {
    // F3: un patrón de doscientos niveles (pasado el tope de la
    // búsqueda, que sigue con pila explícita) no desborda la pila y
    // la escritura sigue contando: el objeto queda entero como hoy.
    // Más hondo no entra en este arnés debug: otros paseos del
    // extractor desbordan a esa profundidad ya sin este patrón.
    let abre = "[".repeat(200);
    let cierra = "]".repeat(200);
    let dir = proyecto_mut_z6(&format!(
        "import {{ apiZ6, dosZ6 }} from \"./api\";\n{abre}apiZ6.unoZ6{cierra} = [dosZ6];\n"
    ));
    let txt = texto(&dir, "src/api.ts::dosZ6", true);
    assert!(txt.contains("leeZ6"), "{txt}");
    lee_ve_entero_z6(&dir, "patrón anidado");
}
