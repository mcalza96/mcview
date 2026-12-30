//! T-RUST-19GX: con un objetivo símbolo, la respuesta corta de MCP (sin
//! `full`) y la terminal responden solo por la función: el resto del
//! archivo se resume en `file_summary` / una línea. Nombres 19gx.

mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

fn config_19gx(dir: &Dir, language: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini19gx\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
             [areas]\ntest = [\"tests/\"]\n\n\
             [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
             [modules]\n\"App\" = [\"src/\"]\n"
        ),
    );
}

fn mcp_orient(dir: &Path, args: Value) -> Value {
    mcp(dir, "mcview_orient", args)
}

fn objetivos(v: &Value) -> &Vec<Value> {
    v["symbol_targets"]
        .as_array()
        .unwrap_or_else(|| panic!("symbol_targets en {v}"))
}

/// La fila de `full` puesta en la forma corta: fuera `product: true`,
/// `same_file: false` y los nulos; `text` sin la sangría inicial.
fn en_forma_corta(fila: &Value) -> Value {
    let mut f = fila.clone();
    if let Some(o) = f.as_object_mut() {
        if o.get("product") == Some(&Value::Bool(true)) {
            o.remove("product");
        }
        if o.get("same_file") == Some(&Value::Bool(false)) {
            o.remove("same_file");
        }
        o.retain(|_, x| !x.is_null());
        if let Some(t) = o.get("text").and_then(Value::as_str) {
            let t = t.trim_start().to_owned();
            o.insert("text".to_owned(), Value::String(t));
        }
    }
    f
}

fn filas(v: &Value, lista: &str) -> Vec<Value> {
    v.get(lista)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// MCP corto contra `full: true`, uso a uso, al reponer lo omitido.
fn comprueba_restauracion(corto: &Value, completo: &Value) {
    assert!(
        corto.get("abbreviated").is_none(),
        "fixture chico sin recorte: {corto}"
    );
    let cortos = objetivos(corto);
    let completos = objetivos(completo);
    assert_eq!(cortos.len(), completos.len(), "{corto} vs {completo}");
    for (c, f) in cortos.iter().zip(completos) {
        for lista in ["uses", "ambiguous_uses", "linked", "import_only"] {
            let esperado: Vec<Value> = filas(f, lista).iter().map(en_forma_corta).collect();
            assert_eq!(filas(c, lista), esperado, "{lista}: {c} vs {f}");
        }
        assert_eq!(
            c.get("name_mentions"),
            f.get("name_mentions"),
            "name_mentions: {c} vs {f}"
        );
        // En cada uso corto no queda ningún valor omitible.
        for lista in ["uses", "ambiguous_uses", "linked", "import_only"] {
            for fila in filas(c, lista) {
                let o = fila.as_object().unwrap();
                assert_ne!(o.get("product"), Some(&Value::Bool(true)), "{fila}");
                assert_ne!(o.get("same_file"), Some(&Value::Bool(false)), "{fila}");
                assert!(o.values().all(|x| !x.is_null()), "{fila}");
                if let Some(t) = o.get("text").and_then(Value::as_str) {
                    assert_eq!(t, t.trim_start(), "{fila}");
                }
            }
        }
    }
}

/// Lo que queda en el MCP corto y el resumen del archivo.
fn comprueba_claves_y_resumen(corto: &Value, completo: &Value) {
    let permitidas = [
        "target",
        "kind",
        "files",
        "firm_users",
        "firm_users_production",
        "symbol_targets",
        "caveat",
        "abbreviated",
        "homonyms",
        "duplicates",
        "cross_type",
        "file_summary",
        "excluded",
        "candidates",
        "flow",
        "twins_caveat",
        "_seconds",
    ];
    for k in corto.as_object().unwrap().keys() {
        assert!(permitidas.contains(&k.as_str()), "clave fuera: {k} en {corto}");
    }
    assert_eq!(corto["target"], completo["target"], "{corto}");
    assert_eq!(corto["kind"], completo["kind"], "{corto}");
    let r = &corto["file_summary"];
    assert_eq!(r["symbols"], completo["symbols"], "{corto} vs {completo}");
    assert_eq!(r["incoming_total"], completo["incoming_total"], "{corto}");
    assert_eq!(r["outgoing_total"], completo["outgoing_total"], "{corto}");
    for k in ["files", "firm_users", "firm_users_production"] {
        assert_eq!(corto[k], completo[k], "{k}: {corto}");
    }
    assert!(
        r["hint"].as_str().unwrap_or_default().contains("full: true"),
        "el resumen dice cómo pedir el detalle: {r}"
    );
    for fuera in ["cohesion", "mass_pct", "temperatura", "calientes", "incoming", "outgoing"] {
        assert!(corto.get(fuera).is_none(), "fuera del corto: {fuera} en {corto}");
    }
    let caveat = corto["caveat"].as_str().expect("caveat");
    assert!(caveat.contains("absent `product` means product"), "{caveat}");
    assert!(!caveat.contains("STRUCTURAL CENTRALITY"), "{caveat}");
    assert!(!caveat.contains("Cohesion below"), "{caveat}");
    assert_eq!(caveat.matches('.').count(), 1, "una sola frase: {caveat}");
    assert!(caveat.ends_with('.'), "{caveat}");
}

/// La terminal corta: símbolo, repetidos que lo incluyen y la línea del
/// archivo; sin las secciones del archivo. Por archivo, como siempre.
fn comprueba_terminal(dir: &Path, target: &str, archivo: &str) {
    let (code, out, err) = run(dir, &["--orient", target, "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("THE SYMBOL"), "{out}");
    assert!(out.contains(&format!("mcview --orient {archivo}")), "{out}");
    for fuera in [
        "cohesion",
        "TEMPERATURE",
        "WHO USES IT",
        "WHAT IT DEPENDS ON",
        "(the rest of this brief",
    ] {
        assert!(!out.contains(fuera), "sección de archivo fuera: {fuera}\n{out}");
    }
    let (code, out_archivo, err) = run(dir, &["--orient", archivo, "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out_archivo.contains("WHO USES IT") && out_archivo.contains("cohesion"),
        "por archivo sigue la ficha entera:\n{out_archivo}"
    );
    assert!(!out_archivo.contains("THE SYMBOL"), "{out_archivo}");
}

fn comprueba_lenguaje(dir: &Path, target: &str, archivo: &str, nombre: &str) {
    let completo = mcp_orient(
        dir,
        json!({"target": target, "twins": false, "full": true}),
    );
    let corto = mcp_orient(
        dir,
        json!({"target": target, "twins": false, "full": false}),
    );
    comprueba_claves_y_resumen(&corto, &completo);
    comprueba_restauracion(&corto, &completo);
    // --json y `full: true` no cambian: traen `product` y la ficha.
    let cli = json(dir, &["--orient", target, "--no-twins"]);
    assert_eq!(objetivos(&cli).len(), objetivos(&completo).len(), "{cli}");
    assert!(cli.get("cohesion").is_some(), "json entero: {cli}");
    let texto_cli = serde_json::to_string(&cli).unwrap();
    let hay_producto = objetivos(&completo).iter().any(|st| {
        ["uses", "ambiguous_uses"]
            .iter()
            .flat_map(|l| filas(st, l))
            .any(|f| f.get("product") == Some(&Value::Bool(true)))
    });
    assert!(!hay_producto || texto_cli.contains("\"product\":true"), "{cli}");
    comprueba_terminal(dir, target, archivo);
    let _ = nombre;
}

// ---------------------------------------------------------------- Python

fn espacio_py19gx() -> Dir {
    let dir = fixture("corto19gx-py");
    config_19gx(&dir, "python");
    write(
        &dir,
        "src/base19gx.py",
        "def empuja19gx(n):\n    return n + 1\n\n\ndef ayuda19gx(n):\n    return empuja19gx(n)\n\n\ndef solitaria19gx(n):\n    return n + 2\n",
    );
    write(
        &dir,
        "src/usa19gx.py",
        "from base19gx import empuja19gx\n\n\ndef usa19gx(n):\n    return empuja19gx(n)\n",
    );
    write(
        &dir,
        "src/homonimo19gx.py",
        "def empuja19gx(n):\n    return n + 100\n",
    );
    write(
        &dir,
        "tests/test_usa19gx.py",
        "from base19gx import empuja19gx\n\n\ndef test_usa19gx():\n    assert empuja19gx(1) == 2\n",
    );
    dir
}

#[test]
fn python_el_corto_responde_solo_por_el_simbolo() {
    let dir = espacio_py19gx();
    comprueba_lenguaje(&dir.0, "src/base19gx.py::empuja19gx", "src/base19gx.py", "empuja19gx");
    // Sin usos: también corto, con su línea de archivo.
    comprueba_lenguaje(
        &dir.0,
        "src/base19gx.py::solitaria19gx",
        "src/base19gx.py",
        "solitaria19gx",
    );
    let (code, out, err) = run(
        &dir.0,
        &["--orient", "src/base19gx.py::solitaria19gx", "--no-twins"],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("nobody uses this symbol"), "{out}");
}

// ------------------------------------------------------------------ Rust

fn espacio_rs19gx() -> Dir {
    let dir = fixture("corto19gx-rs");
    config_19gx(&dir, "rust");
    write(
        &dir,
        "src/lib.rs",
        "pub mod base19gx;\npub mod usa19gx;\npub mod homonimo19gx;\n",
    );
    write(
        &dir,
        "src/base19gx.rs",
        "pub fn empuja19gx(n: u32) -> u32 {\n    n + 1\n}\n\npub fn ayuda19gx(n: u32) -> u32 {\n    empuja19gx(n)\n}\n\npub fn solitaria19gx(n: u32) -> u32 {\n    n + 2\n}\n",
    );
    write(
        &dir,
        "src/usa19gx.rs",
        "use crate::base19gx::empuja19gx;\n\npub fn usa19gx(n: u32) -> u32 {\n    empuja19gx(n)\n}\n",
    );
    write(
        &dir,
        "src/homonimo19gx.rs",
        "pub fn empuja19gx(n: u32) -> u32 {\n    n + 100\n}\n",
    );
    dir
}

#[test]
fn rust_el_corto_responde_solo_por_el_simbolo() {
    let dir = espacio_rs19gx();
    comprueba_lenguaje(&dir.0, "src/base19gx.rs::empuja19gx", "src/base19gx.rs", "empuja19gx");
}

// -------------------------------------------------------------------- Go

fn espacio_go19gx() -> Dir {
    let dir = fixture("corto19gx-go");
    config_19gx(&dir, "go");
    write(&dir, "go.mod", "module example.com/app19gx\n\ngo 1.21\n");
    write(
        &dir,
        "src/base19gx.go",
        "package app19gx\n\nfunc Empuja19gx(n int) int {\n\treturn n + 1\n}\n\nfunc Ayuda19gx(n int) int {\n\treturn Empuja19gx(n)\n}\n\nfunc Solitaria19gx(n int) int {\n\treturn n + 2\n}\n",
    );
    write(
        &dir,
        "src/usa19gx.go",
        "package app19gx\n\nfunc Usa19gx(n int) int {\n\treturn Empuja19gx(n)\n}\n",
    );
    write(
        &dir,
        "src/homonimo19gx/homonimo19gx.go",
        "package homonimo19gx\n\nfunc Empuja19gx(n int) int {\n\treturn n + 100\n}\n",
    );
    dir
}

#[test]
fn go_el_corto_responde_solo_por_el_simbolo() {
    let dir = espacio_go19gx();
    comprueba_lenguaje(&dir.0, "src/base19gx.go::Empuja19gx", "src/base19gx.go", "Empuja19gx");
}

// ------------------------------------------------------------ TypeScript

fn espacio_ts19gx() -> Dir {
    let dir = fixture("corto19gx-ts");
    config_19gx(&dir, "typescript");
    write(
        &dir,
        "src/base19gx.ts",
        "export function empuja19gx(n: number): number {\n  return n + 1;\n}\n\nexport function ayuda19gx(n: number): number {\n  return empuja19gx(n);\n}\n\nexport function solitaria19gx(n: number): number {\n  return n + 2;\n}\n",
    );
    write(
        &dir,
        "src/usa19gx.ts",
        "import { empuja19gx } from \"./base19gx\";\n\nexport function usa19gx(n: number): number {\n  return empuja19gx(n);\n}\n",
    );
    write(
        &dir,
        "src/homonimo19gx.ts",
        "export function empuja19gx(n: number): number {\n  return n + 100;\n}\n",
    );
    write(
        &dir,
        "tests/test_usa19gx.ts",
        "import { empuja19gx } from \"../src/base19gx\";\n\nexport function testUsa19gx(): boolean {\n  return empuja19gx(1) === 2;\n}\n",
    );
    dir
}

#[test]
fn typescript_el_corto_responde_solo_por_el_simbolo() {
    let dir = espacio_ts19gx();
    comprueba_lenguaje(&dir.0, "src/base19gx.ts::empuja19gx", "src/base19gx.ts", "empuja19gx");
}

// ------------------------------------------------------- homónimos y twins

fn espacio_homonimos19gx() -> Dir {
    let dir = fixture("corto19gx-homonimos");
    config_19gx(&dir, "python");
    let cuerpo = |nombre: &str| {
        format!(
            "def {nombre}(x):\n    a = computa19gx(x)\n    b = computa19gx(a)\n    if a > b:\n        return a\n    return a + b\n"
        )
    };
    // La vecina tiene otra forma: su grupo de duplicados es aparte.
    let vecina = "def vecina19gx(x):\n    a = computa19gx(x)\n    b = computa19gx(a)\n    while a > b:\n        a = b + 1\n        b = computa19gx(b)\n    return a + b\n";
    let mut base = String::from("def computa19gx(x):\n    return x + 1\n\n\n");
    base.push_str(&cuerpo("copia19gx"));
    base.push('\n');
    base.push_str(vecina);
    write(&dir, "src/base19gx.py", &base);
    let mut otro = String::from("def computa19gx(x):\n    return x + 1\n\n\n");
    otro.push_str(&cuerpo("copia19gx"));
    otro.push('\n');
    otro.push_str(vecina);
    write(&dir, "src/otro19gx.py", &otro);
    dir
}

#[test]
fn el_homonimo_del_simbolo_queda_y_el_de_la_vecina_no() {
    let dir = espacio_homonimos19gx();
    let target = "src/base19gx.py::copia19gx";
    let completo = mcp_orient(
        &dir.0,
        json!({"target": target, "twins": true, "full": true}),
    );
    let corto = mcp_orient(
        &dir.0,
        json!({"target": target, "twins": true, "full": false}),
    );
    let nombres = |v: &Value| -> Vec<String> {
        v["homonyms"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter_map(|h| h["name"].as_str().map(str::to_owned))
            .collect()
    };
    assert!(nombres(&completo).iter().any(|n| n == "vecina19gx"), "{completo}");
    assert_eq!(nombres(&corto), vec!["copia19gx".to_owned()], "{corto}");
    for h in corto["homonyms"].as_array().unwrap() {
        let claves: Vec<&str> = h.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(claves, vec!["name", "files"], "{h}");
    }
    assert!(corto.get("twins_caveat").is_some(), "{corto}");
    // Los duplicados que quedan incluyen al símbolo pedido.
    let linea = objetivos(&corto)[0]["line"].as_u64().unwrap();
    let loc = format!("src/base19gx.py:{linea}");
    let dups_corto = corto["duplicates"].as_array().unwrap();
    assert!(!dups_corto.is_empty(), "con twins hay duplicado de la copia: {corto}");
    for d in dups_corto {
        let donde: Vec<&str> = d["where"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(donde.iter().any(|w| *w == loc), "duplicado sin el símbolo: {d} ({loc})");
    }
    assert!(
        completo["duplicates"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["what"].as_str() == Some("vecina19gx")),
        "el completo sí trae el de la vecina: {completo}"
    );
    // En terminal, tras el símbolo, el homónimo pedido y no el otro.
    let (code, out, err) = run(&dir.0, &["--orient", target, "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("HOMONYMS"), "{out}");
    assert!(out.contains("copia19gx"), "{out}");
    assert!(!out.contains("vecina19gx"), "{out}");
}

// ------------------------------------------------- copias entre tipos

#[test]
fn copia_entre_tipos_del_simbolo_queda_y_la_vecina_no() {
    let dir = fixture("corto19gx-cross");
    config_19gx(&dir, "rust");
    let cuerpo = |nombre: &str| {
        format!(
            "    pub fn {nombre}(&self, x: u32) -> u32 {{\n        let a = x + 1;\n        let b = a * 2;\n        if b > 10 {{\n            return b + 1;\n        }}\n        b + a\n    }}\n"
        )
    };
    write(
        &dir,
        "src/lib.rs",
        "pub mod base19gx;\npub mod usa19gx;\npub mod otro19gx;\n",
    );
    write(
        &dir,
        "src/base19gx.rs",
        &format!(
            "pub struct Alfa19gx;\n\npub struct Gamma19gx;\n\nimpl Alfa19gx {{\n{}}}\n\nimpl Gamma19gx {{\n{}}}\n",
            cuerpo("mismo19gx"),
            cuerpo("vecino19gx")
        ),
    );
    write(
        &dir,
        "src/otro19gx.rs",
        &format!(
            "pub struct Beta19gx;\n\npub struct Delta19gx;\n\nimpl Beta19gx {{\n{}}}\n\nimpl Delta19gx {{\n{}}}\n",
            cuerpo("mismo19gx"),
            cuerpo("vecino19gx")
        ),
    );
    write(
        &dir,
        "src/usa19gx.rs",
        "use crate::base19gx::Alfa19gx;\n\npub fn usa19gx(x: u32) -> u32 {\n    Alfa19gx.mismo19gx(x)\n}\n",
    );
    let target = "Alfa19gx::mismo19gx";
    let nombres = |v: &Value| -> Vec<String> {
        v["cross_type"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .filter_map(|c| c["name"].as_str().map(str::to_owned))
            .collect()
    };
    let completo = mcp_orient(&dir.0, json!({"target": target, "twins": false, "full": true}));
    assert_eq!(
        nombres(&completo),
        vec!["mismo19gx".to_owned(), "vecino19gx".to_owned()],
        "{completo}"
    );
    let corto = mcp_orient(&dir.0, json!({"target": target, "twins": false, "full": false}));
    assert_eq!(nombres(&corto), vec!["mismo19gx".to_owned()], "{corto}");
    let (code, out, err) = run(&dir.0, &["--orient", target, "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("COPIAS ENTRE TIPOS"), "{out}");
    assert!(out.contains("mismo19gx"), "{out}");
    assert!(!out.contains("vecino19gx"), "{out}");
}

// -------------------------------------------- varios símbolos con un nombre

#[test]
fn varios_simbolos_con_el_mismo_nombre_quedan_cortos() {
    let dir = fixture("corto19gx-varios");
    config_19gx(&dir, "python");
    write(&dir, "src/aaa19gx.py", "def gemela19gx(n):\n    return n + 1\n");
    write(&dir, "src/bbb19gx.py", "def gemela19gx(n):\n    return n + 2\n");
    write(
        &dir,
        "src/usaaa19gx.py",
        "from aaa19gx import gemela19gx\n\n\ndef usa_aaa19gx(n):\n    return gemela19gx(n)\n",
    );
    write(
        &dir,
        "src/usbbb19gx.py",
        "from bbb19gx import gemela19gx\n\n\ndef usa_bbb19gx(n):\n    return gemela19gx(n)\n",
    );
    let completo = mcp_orient(&dir.0, json!({"target": "gemela19gx", "twins": false, "full": true}));
    let corto = mcp_orient(&dir.0, json!({"target": "gemela19gx", "twins": false, "full": false}));
    assert_eq!(objetivos(&completo).len(), 2, "{completo}");
    comprueba_claves_y_resumen(&corto, &completo);
    comprueba_restauracion(&corto, &completo);
    let (code, out, err) = run(&dir.0, &["--orient", "gemela19gx", "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.matches("THE SYMBOL").count(), 2, "{out}");
    assert!(out.contains("mcview --orient src/aaa19gx.py"), "{out}");
    assert!(out.contains("mcview --orient src/bbb19gx.py"), "{out}");
}

// ---------------------------------------------------------------- archivo

#[test]
fn por_archivo_el_mcp_corto_es_el_de_siempre() {
    let dir = espacio_py19gx();
    let mut p = mcp_orient(
        &dir.0,
        json!({"target": "src/base19gx.py", "twins": false, "full": false}),
    );
    for propia in ["_seconds", "caveat", "twins_caveat"] {
        p.as_object_mut().unwrap().remove(propia);
    }
    let cli = json(&dir.0, &["--orient", "src/base19gx.py", "--no-twins"]);
    assert_eq!(p, cli, "archivo: {p} vs {cli}");
    assert!(p.get("file_summary").is_none(), "{p}");
    assert!(p.get("cohesion").is_some(), "{p}");
}

// ------------------------------------------------------------------- flow

#[test]
fn con_flow_el_simbolo_queda_corto_y_el_flow_se_imprime() {
    let dir = espacio_py19gx();
    let target = "src/base19gx.py::empuja19gx";
    let corto = mcp_orient(
        &dir.0,
        json!({"target": target, "twins": false, "flow": true, "full": false}),
    );
    assert!(corto.get("flow").is_some(), "{corto}");
    assert!(corto.get("cohesion").is_none(), "{corto}");
    assert!(corto.get("file_summary").is_some(), "{corto}");
    let completo = mcp_orient(
        &dir.0,
        json!({"target": target, "twins": false, "flow": true, "full": true}),
    );
    assert_eq!(corto["flow"], completo["flow"], "flow igual: {corto} vs {completo}");
    let (code, out, err) = run(&dir.0, &["--orient", target, "--no-twins", "--flow"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("HOW YOU GET IN"), "{out}");
    assert!(!out.contains("cohesion"), "{out}");
    assert!(out.contains("mcview --orient src/base19gx.py"), "{out}");
}

// ------------------------------------------------------------ muchos usos

/// El recorte de antes (cap_lists de `mcp_brief` tal cual era).
fn cap_simulado(v: &mut Value, cap: usize) {
    match v {
        Value::Object(o) => {
            let mut omitidos: Vec<(String, usize)> = Vec::new();
            for (k, x) in o.iter_mut() {
                let es = matches!(x, Value::Array(a) if a.len() > cap);
                if es {
                    let a = x.as_array_mut().unwrap();
                    omitidos.push((format!("{k}_omitted"), a.len() - cap));
                    a.truncate(cap);
                }
                cap_simulado(x, cap);
            }
            for (k, n) in omitidos {
                let antes = o.get(&k).and_then(Value::as_u64).unwrap_or(0);
                o.insert(k, Value::from(antes + n as u64));
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| cap_simulado(x, cap)),
        _ => {}
    }
}

fn largo_pretty(v: &Value) -> usize {
    serde_json::to_string_pretty(v).map_or(0, |s| s.len())
}

#[test]
fn con_muchos_usos_el_corto_no_omite_mas_que_hoy() {
    let dir = fixture("corto19gx-muchos");
    config_19gx(&dir, "python");
    write(
        &dir,
        "src/base19gx.py",
        "def objetivo19gx(n):\n    return n + 1\n",
    );
    for i in 0..60 {
        write(
            &dir,
            &format!("src/usa{i:02}19gx.py"),
            "from base19gx import objetivo19gx\n\n\n\
             def usa19gx(n):\n    return objetivo19gx(n) + 1111111111 + 2222222222 + 3333333333\n",
        );
    }
    let target = "src/base19gx.py::objetivo19gx";
    let completo = mcp_orient(&dir.0, json!({"target": target, "twins": false, "full": true}));
    assert_eq!(objetivos(&completo)[0]["uses"].as_array().unwrap().len(), 60, "{completo}");
    let corto = mcp_orient(&dir.0, json!({"target": target, "twins": false, "full": false}));
    let mostrados = objetivos(&corto)[0]["uses"].as_array().unwrap().len();
    let omitidos = objetivos(&corto)[0]["uses_omitted"].as_u64().unwrap_or(0) as usize;
    assert_eq!(mostrados + omitidos, 60, "{corto}");
    // Lo que hoy omitiría el recorte viejo sobre la respuesta entera.
    let mut viejo = completo.clone();
    if let Some(o) = viejo.as_object_mut() {
        o.remove("_seconds");
        o.remove("abbreviated");
    }
    for st in viejo["symbol_targets"].as_array_mut().unwrap() {
        if let Some(m) = st["name_mentions"].as_object_mut() {
            m.remove("note");
        }
    }
    if largo_pretty(&viejo) > 8_000 {
        if let Some(h) = viejo.get_mut("homonyms") {
            cap_simulado(h, 5);
        }
        for cap in [40, 20, 10, 5, 3] {
            if largo_pretty(&viejo) <= 8_000 {
                break;
            }
            cap_simulado(&mut viejo, cap);
        }
    }
    let viejo_omitidos = viejo["symbol_targets"][0]["uses_omitted"].as_u64().unwrap_or(0) as usize;
    let viejo_mostrados = viejo["symbol_targets"][0]["uses"].as_array().unwrap().len();
    assert_eq!(viejo_mostrados + viejo_omitidos, 60, "{viejo}");
    assert!(
        omitidos <= viejo_omitidos,
        "corto omite {omitidos}, hoy omitía {viejo_omitidos}: {corto}"
    );
    // Reciprocidad de la restauración en lo mostrado.
    for (i, fila) in objetivos(&corto)[0]["uses"].as_array().unwrap().iter().enumerate() {
        assert_eq!(*fila, en_forma_corta(&objetivos(&completo)[0]["uses"][i]), "{fila}");
    }
}
