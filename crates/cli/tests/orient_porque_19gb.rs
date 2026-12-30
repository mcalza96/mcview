//! T-RUST-19GB: `--orient` de un símbolo muestra por qué cada uso es de
//! esa función (`why`, de la resolución que el grafo ya guardó) y la
//! línea del uso (`text`, el mismo lector que `uses_text` en --impact).
//! Nunca se inventa: sin sitio guardado no hay `why`; sin línea real
//! del uso (la línea es la definición del llamante) no hay `text`.
//! Enmienda 2: una referencia que no es llamada y un uso a nivel de
//! módulo enlazados en firme sí dejan sitio guardado (marcado
//! `not_call`, invisible para `--calls`) con la misma prueba.
//! Nombres inventados, rutas con `/`.

mod common;
use common::*;

use serde_json::{json, Value};
use std::path::Path;

fn config_19gb(dir: &Dir, language: &str) {
    write(
        dir,
        "mcview.toml",
        &format!(
            "[project]\nname = \"mini19gb\"\nroot = \".\"\nlanguage = \"{language}\"\n\n\
             [areas]\ntest = [\"tests/\"]\n\n\
             [roots]\ndirs = [\"src/\", \"tests/\"]\nproduct_dirs = [\"src/\"]\n\n\
             [modules]\n\"App\" = [\"src/\"]\n"
        ),
    );
}

fn brief(dir: &Path, target: &str) -> Value {
    json(dir, &["--orient", target, "--no-twins"])
}

/// The (single) symbol target, or the one at `line` in its file.
fn objetivo(v: &Value) -> &Value {
    let ts = v["symbol_targets"].as_array().expect("symbol_targets");
    assert_eq!(ts.len(), 1, "{v}");
    &ts[0]
}

fn uso<'v>(v: &'v Value, simbolo: &str) -> &'v Value {
    let t = objetivo(v);
    t["uses"]
        .as_array()
        .expect("uses")
        .iter()
        .find(|u| u["symbol"] == simbolo)
        .unwrap_or_else(|| panic!("uso de {simbolo} en {t}"))
}

/// La fila a nivel de módulo (`symbol` vacío) de `archivo`, si está.
fn uso_modulo<'v>(v: &'v Value, archivo: &str) -> &'v Value {
    let t = objetivo(v);
    t["uses"]
        .as_array()
        .expect("uses")
        .iter()
        .find(|u| u["file"] == archivo && u.get("module_ref") == Some(&json!(true)))
        .unwrap_or_else(|| panic!("uso de módulo en {archivo} en {t}"))
}

/// Every row with `text` quotes the file line at its own `line`.
fn textos_son_la_linea(dir: &Path, v: &Value) {
    for t in v["symbol_targets"].as_array().expect("targets") {
        for clave in ["uses", "ambiguous_uses"] {
            for u in t[clave].as_array().expect("filas") {
                let Some(texto) = u.get("text") else { continue };
                let texto = texto.as_str().unwrap_or_else(|| panic!("text: {u}"));
                let archivo = u["file"].as_str().expect("file");
                let linea = u["line"].as_u64().expect("line") as usize;
                assert!(linea > 0, "{u}");
                let contenido =
                    std::fs::read_to_string(dir.join(archivo)).expect("archivo del fixture");
                let real = contenido
                    .lines()
                    .nth(linea - 1)
                    .unwrap_or_else(|| panic!("{archivo}:{linea} en {u}"));
                assert_eq!(texto, real, "{archivo}:{linea}: {u}");
            }
        }
    }
}

fn linea_de(dir: &Path, archivo: &str, aguja: &str) -> u32 {
    let contenido = std::fs::read_to_string(dir.join(archivo)).expect("archivo del fixture");
    contenido
        .lines()
        .position(|l| l.contains(aguja))
        .map(|i| i as u32 + 1)
        .unwrap_or_else(|| panic!("{aguja} no está en {archivo}"))
}

/// Quitar `text` y `why` de cada fila deja la fila de antes.
fn sin_texto_ni_porque(u: &Value) -> Value {
    let mut x = u.clone();
    let o = x.as_object_mut().expect("fila");
    o.remove("text");
    o.remove("why");
    x
}

// ---------------------------------------------------------------- Python

fn espacio_py19gb() -> Dir {
    let dir = fixture("orient19gb-py");
    config_19gb(&dir, "python");
    write(
        &dir,
        "src/base19gb.py",
        "class Base19gb:\n    def heredado19gb(self, n):\n        return n + 1\n\n    def propio_base19gb(self, n):\n        return self.heredado19gb(n)\n\n\nclass Child19gb(Base19gb):\n    def via_super19gb(self, n):\n        return super().heredado19gb(n)\n\n    def propio_child19gb(self, n):\n        return n + 2\n\n    def via_self_child19gb(self, n):\n        return self.heredado19gb(n)\n\n\ndef make19gb():\n    return Child19gb()\n\n\ndef libre19gb(n):\n    return n + 3\n\n\ndef unico19gb(n):\n    return n + 9\n\n\ndef via_globals19gb(n):\n    return globals()[\"libre19gb\"](n)\n\n\ndef helper_mismo19gb(n):\n    return libre19gb(n)\n\n\nclass Holder19gb:\n    def __init__(self):\n        self.store19gb: Base19gb = Base19gb()\n\n\ninstancia19gb: Child19gb = Child19gb()\n",
    );
    write(
        &dir,
        "src/usa19gb.py",
        "from base19gb import Base19gb, Child19gb, Holder19gb, instancia19gb, libre19gb, make19gb\nfrom base19gb import libre19gb as libre_alias19gb\nimport base19gb as b19gb\n\n\ndef receptor_anotado19gb(s: Child19gb, n):\n    return s.heredado19gb(n)\n\n\ndef receptor_retorno19gb(n):\n    return make19gb().heredado19gb(n)\n\n\ndef receptor_campo19gb(h: Holder19gb, n):\n    return h.store19gb.heredado19gb(n)\n\n\ndef usa_unico19gb(n):\n    return unico19gb(n)\n\n\ndef usa_libre19gb(n):\n    return libre19gb(n)\n\n\ndef aplicar19gb(f, n):\n    return f(n)\n\n\ndef pasado19gb(n):\n    return aplicar19gb(libre19gb, n)\n\n\ndef con_comillas19gb(s: Child19gb, n):\n    return s.heredado19gb(n)  # \"comillas\" {llaves} \\ rara\n\n\ndef usa_alias19gb(n):\n    return libre_alias19gb(n)\n\n\ndef usa_modulo19gb(n):\n    return b19gb.libre19gb(n)\n\n\ndef via_clase19gb(n):\n    return Child19gb.propio_child19gb(n)\n\n\ndef via_clase_heredada19gb(n):\n    return Child19gb.heredado19gb(n)\n\n\ndef usa_instancia19gb(n):\n    return instancia19gb.heredado19gb(n)\n",
    );
    dir
}

#[test]
fn python_receptor_heredado_super_importacion_mismo_unico_y_pasado() {
    let dir = espacio_py19gb();
    // Heredado: el tipo ligado es Child19gb aunque el método viva en Base.
    let v = brief(
        &dir.0,
        "src/base19gb.py::heredado19gb",
    );
    assert_eq!(
        uso(&v, "receptor_anotado19gb")["why"],
        "receiver is Child19gb, defined in Base19gb",
        "{v}"
    );
    assert_eq!(
        uso(&v, "receptor_retorno19gb")["why"],
        "receiver is Child19gb (return), defined in Base19gb",
        "{v}"
    );
    assert_eq!(uso(&v, "receptor_campo19gb")["why"], "receiver is Base19gb", "{v}");
    assert_eq!(uso(&v, "propio_base19gb")["why"], "receiver is Base19gb", "{v}");
    assert_eq!(
        uso(&v, "via_super19gb")["why"],
        "super() in Child19gb, defined in Base19gb",
        "{v}"
    );
    assert_eq!(
        uso(&v, "via_self_child19gb")["why"],
        "receiver is Child19gb, defined in Base19gb",
        "{v}"
    );
    assert_eq!(
        uso(&v, "via_clase_heredada19gb")["why"],
        "via class Child19gb, defined in Base19gb",
        "{v}"
    );
    // Una variable de módulo importada no es un retorno de llamada,
    // aunque su etiqueta guardada sea `return`: sin `(return)`.
    assert_eq!(
        uso(&v, "usa_instancia19gb")["why"],
        "receiver is Child19gb, defined in Base19gb",
        "{v}"
    );
    assert_eq!(uso(&v, "via_super19gb")["same_file"], true, "{v}");
    // La línea con comillas, llaves y barra llega tal cual en `text`.
    let raras = uso(&v, "con_comillas19gb");
    let texto = raras["text"].as_str().expect("text");
    assert!(texto.contains("\"comillas\""), "{raras}");
    assert!(texto.contains("{llaves}"), "{raras}");
    assert!(texto.contains('\\'), "{raras}");
    textos_son_la_linea(&dir.0, &v);
    // Quitar los dos campos deja la fila de antes, clave por clave.
    let linea = linea_de(&dir.0, "src/usa19gb.py", "def receptor_anotado19gb");
    let linea_uso = linea + 1;
    assert_eq!(
        sin_texto_ni_porque(uso(&v, "receptor_anotado19gb")),
        json!({
            "symbol": "receptor_anotado19gb",
            "file": "src/usa19gb.py",
            "line": linea_uso,
            "product": true,
            "same_file": false,
        }),
        "{v}"
    );
    // Importación, mismo archivo, único y pasada como valor.
    let v = brief(&dir.0, "src/base19gb.py::libre19gb");
    assert_eq!(uso(&v, "usa_libre19gb")["why"], "imported from base19gb", "{v}");
    assert_eq!(
        uso(&v, "usa_alias19gb")["why"],
        "imported from base19gb (libre19gb as libre_alias19gb)",
        "{v}"
    );
    assert_eq!(
        uso(&v, "usa_modulo19gb")["why"],
        "b19gb.libre19gb, b19gb imported from base19gb",
        "{v}"
    );
    let mismo = uso(&v, "helper_mismo19gb");
    assert_eq!(mismo["same_file"], true, "{v}");
    assert_eq!(mismo["why"], "only definition with this name", "{v}");
    let pasado = uso(&v, "pasado19gb");
    assert!(pasado.get("text").is_some(), "la pasada prueba su línea: {pasado}");
    // Enmienda 2: pasada como valor enlazada en firme por el import.
    assert_eq!(pasado["why"], "imported from base19gb", "{pasado}");
    // globals() en el mismo archivo: el sitio enlaza en firme al
    // símbolo de este archivo (enmienda 2: fila marcada con ese motivo).
    let glob = uso(&v, "via_globals19gb");
    assert!(glob.get("text").is_some(), "{glob}");
    assert_eq!(glob["why"], "defined in this file", "{glob}");
    textos_son_la_linea(&dir.0, &v);
    // Nombre único en todo el proyecto, llamada pelada desde otro archivo.
    let v = brief(&dir.0, "src/base19gb.py::unico19gb");
    assert_eq!(
        uso(&v, "usa_unico19gb")["why"],
        "only definition with this name",
        "{v}"
    );
    textos_son_la_linea(&dir.0, &v);
    let v = brief(&dir.0, "src/base19gb.py::propio_child19gb");
    assert_eq!(uso(&v, "via_clase19gb")["why"], "via class Child19gb", "{v}");
    // Único en el mismo archivo (aplicar19gb solo existe ahí).
    let v = brief(&dir.0, "src/usa19gb.py::aplicar19gb");
    assert_eq!(
        uso(&v, "pasado19gb")["why"],
        "only definition with this name",
        "{v}"
    );
}

#[test]
fn python_texto_cli_lleva_why_entre_parentesis_y_no_el_codigo() {
    let dir = espacio_py19gb();
    let (code, out, err) = run(
        &dir.0,
        &["--orient", "src/base19gb.py::heredado19gb", "--no-twins"],
    );
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("(receiver is Child19gb, defined in Base19gb)"),
        "why en texto: {out}"
    );
    assert!(
        out.contains("(receiver is Child19gb (return), defined in Base19gb)"),
        "{out}"
    );
    assert!(
        out.contains("(super() in Child19gb, defined in Base19gb)"),
        "{out}"
    );
    assert!(
        !out.contains("# \"comillas\""),
        "el código no se muestra en texto: {out}"
    );
}

#[test]
fn python_cache_caliente_igual_a_fria_y_mcp_una_linea_por_fila() {
    let dir = espacio_py19gb();
    // Fría (sin caché en disco) y caliente (la segunda lee el derivado).
    let (code, fria, err) =
        run(&dir.0, &["--orient", "src/base19gb.py::heredado19gb", "--no-twins", "--json"]);
    assert_eq!(code, 0, "{err}");
    let (code, caliente, err) =
        run(&dir.0, &["--orient", "src/base19gb.py::heredado19gb", "--no-twins", "--json"]);
    assert_eq!(code, 0, "{err}");
    let vf: Value = serde_json::from_str(&fria).expect("json frío");
    let vc: Value = serde_json::from_str(&caliente).expect("json caliente");
    assert_eq!(vf["symbol_targets"], vc["symbol_targets"], "caliente == fría");
    // MCP: una línea por fila de uses, JSON válido, mismos valores que la CLI.
    let raw = mcp_text(
        &dir.0,
        "mcview_orient",
        json!({"target": "src/base19gb.py::heredado19gb", "twins": false, "full": true}),
    );
    let p: Value = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("un solo JSON: {e}\n{raw}"));
    assert_eq!(p["symbol_targets"], vc["symbol_targets"], "MCP == CLI: {p}");
    let t = objetivo(&vc);
    let total = ["uses", "ambiguous_uses", "linked"]
        .iter()
        .map(|k| t[k].as_array().map_or(0, |a| a.len()))
        .sum::<usize>();
    let filas: Vec<&str> = raw
        .lines()
        .filter(|l| l.trim_start().starts_with('{') && l.contains("\"same_file\""))
        .collect();
    assert_eq!(filas.len(), total, "una línea por fila:\n{raw}");
    for l in &filas {
        let l = l.trim().trim_end_matches(',');
        assert_eq!(l.matches('{').count(), 1, "una llave estructural: {l}");
        let fila: Value = serde_json::from_str(l).expect("fila JSON");
        assert!(fila.get("text").is_some() || fila.get("why").is_none(), "{fila}");
    }
}

// ---------------------------------------------------------------- TypeScript

fn espacio_ts19gb() -> Dir {
    let dir = fixture("orient19gb-ts");
    config_19gb(&dir, "typescript");
    write(
        &dir,
        "src/base19gb.ts",
        "export class Store19gb {\n  save19gb(n: number): number {\n    return n + 1;\n  }\n  run19gb(n: number): number {\n    return this.save19gb(n);\n  }\n  static estatico19gb(n: number): number {\n    return n + 4;\n  }\n}\n\nexport class Child19gb extends Store19gb {\n  own19gb(n: number): number {\n    return n + 2;\n  }\n}\n\nexport function make19gb(): Child19gb {\n  return new Child19gb();\n}\n\nexport function libre19gb(n: number): number {\n  return n + 3;\n}\n\nexport function helperMismo19gb(n: number): number {\n  return libre19gb(n);\n}\n\nexport class Holder19gb {\n  store19gb: Store19gb = new Store19gb();\n}\n",
    );
    write(
        &dir,
        "src/usa19gb.ts",
        "import { Child19gb, Holder19gb, libre19gb, make19gb, Store19gb } from \"./base19gb\";\nimport { libre19gb as libreAlias19gb } from \"./base19gb\";\nimport * as baseNs19gb from \"./base19gb\";\n\nexport function receptorAnotado19gb(s: Child19gb, n: number): number {\n  return s.save19gb(n);\n}\n\nexport function receptorRetorno19gb(n: number): number {\n  return make19gb().save19gb(n);\n}\n\nexport function receptorConstructor19gb(n: number): number {\n  return new Store19gb().save19gb(n);\n}\n\nexport function receptorCampo19gb(h: Holder19gb, n: number): number {\n  return h.store19gb.save19gb(n);\n}\n\nexport function usaLibre19gb(n: number): number {\n  return libre19gb(n);\n}\n\nexport function aplicar19gb(f: (n: number) => number, n: number): number {\n  return f(n);\n}\n\nexport function pasado19gb(n: number): number {\n  return aplicar19gb(libre19gb, n);\n}\n\nexport function usaAlias19gb(n: number): number {\n  return libreAlias19gb(n);\n}\n\nexport function usaNamespace19gb(n: number): number {\n  return baseNs19gb.libre19gb(n);\n}\n\nexport function viaClase19gb(n: number): number {\n  return Store19gb.estatico19gb(n);\n}\n",
    );
    dir
}

#[test]
fn typescript_receptor_importacion_mismo_unico_y_pasado() {
    let dir = espacio_ts19gb();
    let v = brief(&dir.0, "src/base19gb.ts::save19gb");
    assert_eq!(
        uso(&v, "receptorAnotado19gb")["why"],
        "receiver is Child19gb, defined in Store19gb",
        "{v}"
    );
    assert_eq!(
        uso(&v, "receptorRetorno19gb")["why"],
        "receiver is Child19gb (return), defined in Store19gb",
        "{v}"
    );
    assert_eq!(uso(&v, "receptorConstructor19gb")["why"], "receiver is Store19gb", "{v}");
    assert_eq!(uso(&v, "receptorCampo19gb")["why"], "receiver is Store19gb", "{v}");
    assert_eq!(uso(&v, "run19gb")["why"], "receiver is Store19gb", "{v}");
    textos_son_la_linea(&dir.0, &v);
    let v = brief(&dir.0, "src/base19gb.ts::libre19gb");
    assert_eq!(
        uso(&v, "usaLibre19gb")["why"],
        "imported from \"./base19gb\"",
        "{v}"
    );
    assert_eq!(
        uso(&v, "usaAlias19gb")["why"],
        "imported from \"./base19gb\" (libre19gb as libreAlias19gb)",
        "{v}"
    );
    assert_eq!(
        uso(&v, "usaNamespace19gb")["why"],
        "imported from \"./base19gb\"",
        "{v}"
    );
    let mismo = uso(&v, "helperMismo19gb");
    assert_eq!(mismo["same_file"], true, "{v}");
    assert_eq!(mismo["why"], "only definition with this name", "{v}");
    let pasado = uso(&v, "pasado19gb");
    assert!(pasado.get("text").is_some(), "{pasado}");
    assert_eq!(pasado["why"], "imported from \"./base19gb\"", "{pasado}");
    textos_son_la_linea(&dir.0, &v);
    let v = brief(&dir.0, "src/base19gb.ts::estatico19gb");
    assert_eq!(uso(&v, "viaClase19gb")["why"], "via class Store19gb", "{v}");
    let v = brief(&dir.0, "src/usa19gb.ts::aplicar19gb");
    assert_eq!(
        uso(&v, "pasado19gb")["why"],
        "only definition with this name",
        "{v}"
    );
}

#[test]
fn typescript_via_constante_lleva_su_motivo() {
    let dir = fixture("orient19gb-ts-via");
    config_19gb(&dir, "typescript");
    write(
        &dir,
        "src/precios19gb.ts",
        "export function precio19gb(n: number) {\n  return n + 1;\n}\n",
    );
    write(
        &dir,
        "src/registro19gb.ts",
        "import { precio19gb } from \"./precios19gb\";\nexport const REGISTRO19GB = {\n  apply: precio19gb,\n};\n",
    );
    write(
        &dir,
        "src/usa19gb.ts",
        "import { REGISTRO19GB } from \"./registro19gb\";\nexport function usaTabla19gb(n: number) {\n  const r = REGISTRO19GB.apply(n);\n  return r;\n}\n",
    );
    let v = brief(&dir.0, "src/precios19gb.ts::precio19gb");
    let usa = uso(&v, "usaTabla19gb");
    assert_eq!(usa["via"], "REGISTRO19GB", "{v}");
    assert_eq!(usa["why"], "through REGISTRO19GB", "{v}");
    textos_son_la_linea(&dir.0, &v);
}

// ---------------------------------------------------------------- Go

fn espacio_go19gb() -> Dir {
    let dir = fixture("orient19gb-go");
    config_19gb(&dir, "go");
    write(
        &dir,
        "go.mod",
        "module example.com/app19gb\n\ngo 1.21\n",
    );
    write(
        &dir,
        "src/store19gb.go",
        "package app19gb\n\ntype Store19gb struct{}\n\nfunc (s *Store19gb) Save19gb(n int) int {\n\treturn n + 1\n}\n\nfunc (s *Store19gb) Run19gb(n int) int {\n\treturn s.Save19gb(n)\n}\n\ntype Child19gb struct {\n\tStore19gb\n}\n\nfunc Libre19gb(n int) int {\n\treturn n + 3\n}\n\nfunc Make19gb() *Store19gb {\n\treturn &Store19gb{}\n}\n\ntype Holder19gb struct {\n\tStore *Store19gb\n}\n",
    );
    write(
        &dir,
        "src/pkg19gb/pkg19gb.go",
        "package pkg19gb\n\nfunc DesdePkg19gb(n int) int {\n\treturn n + 7\n}\n",
    );
    write(
        &dir,
        "src/usa19gb.go",
        "package app19gb\n\nimport (\n\t\"example.com/app19gb/src/pkg19gb\"\n\tpkgalias19gb \"example.com/app19gb/src/pkg19gb\"\n)\n\nfunc ReceptorAnotado19gb(s *Store19gb, n int) int {\n\treturn s.Save19gb(n)\n}\n\nfunc ReceptorRetorno19gb(n int) int {\n\treturn Make19gb().Save19gb(n)\n}\n\nfunc ReceptorCampo19gb(h *Holder19gb, n int) int {\n\treturn h.Store.Save19gb(n)\n}\n\nfunc ReceptorEmbebido19gb(c *Child19gb, n int) int {\n\treturn c.Save19gb(n)\n}\n\nfunc UsaLibre19gb(n int) int {\n\treturn Libre19gb(n)\n}\n\nfunc UsaPkg19gb(n int) int {\n\treturn pkg19gb.DesdePkg19gb(n)\n}\n\nfunc Aplicar19gb(f func(int) int, n int) int {\n\treturn f(n)\n}\n\nfunc Pasado19gb(n int) int {\n\treturn Aplicar19gb(Libre19gb, n)\n}\n\nfunc UsaPkgAlias19gb(n int) int {\n\treturn pkgalias19gb.DesdePkg19gb(n)\n}\n",
    );
    dir
}

#[test]
fn go_receptor_importacion_mismo_y_pasado() {
    let dir = espacio_go19gb();
    let v = brief(&dir.0, "src/store19gb.go::Save19gb");
    assert_eq!(uso(&v, "ReceptorAnotado19gb")["why"], "receiver is Store19gb", "{v}");
    assert_eq!(
        uso(&v, "ReceptorRetorno19gb")["why"],
        "receiver is Store19gb (return)",
        "{v}"
    );
    assert_eq!(uso(&v, "ReceptorCampo19gb")["why"], "receiver is Store19gb", "{v}");
    // Embebido: el método promovido es de Store, el receptor es Child.
    assert_eq!(
        uso(&v, "ReceptorEmbebido19gb")["why"],
        "receiver is Child19gb, defined in Store19gb",
        "{v}"
    );
    assert_eq!(uso(&v, "Run19gb")["why"], "receiver is Store19gb", "{v}");
    textos_son_la_linea(&dir.0, &v);
    // Mismo paquete, otro archivo.
    let v = brief(&dir.0, "src/store19gb.go::Libre19gb");
    assert_eq!(uso(&v, "UsaLibre19gb")["why"], "same package", "{v}");
    let pasado = uso(&v, "Pasado19gb");
    assert!(pasado.get("text").is_some(), "{pasado}");
    assert_eq!(pasado["why"], "same package", "{pasado}");
    textos_son_la_linea(&dir.0, &v);
    // Importación de otro paquete.
    let v = brief(&dir.0, "src/pkg19gb/pkg19gb.go::DesdePkg19gb");
    assert_eq!(
        uso(&v, "UsaPkg19gb")["why"],
        "package example.com/app19gb/src/pkg19gb",
        "{v}"
    );
    assert_eq!(
        uso(&v, "UsaPkgAlias19gb")["why"],
        "package example.com/app19gb/src/pkg19gb",
        "{v}"
    );
    // Mismo archivo: Aplicar19gb vive en el archivo del llamante.
    let v = brief(&dir.0, "src/usa19gb.go::Aplicar19gb");
    let fila = uso(&v, "Pasado19gb");
    assert_eq!(fila["same_file"], true, "{v}");
    assert_eq!(fila["why"], "defined in this file", "{v}");
}

#[test]
fn go_nombre_unico_sin_go_mod() {
    // Sin go.mod el pase global por nombre es el único camino (fail-open
    // documentado en refer_go): destino único ⇒ unique-name.
    let dir = fixture("orient19gb-go-unico");
    config_19gb(&dir, "go");
    write(
        &dir,
        "src/a19gb/a19gb.go",
        "package a19gb\n\nfunc Unico19gb(n int) int {\n\treturn n + 9\n}\n",
    );
    write(
        &dir,
        "src/b19gb/b19gb.go",
        "package b19gb\n\nfunc UsaUnico19gb(n int) int {\n\treturn Unico19gb(n)\n}\n",
    );
    let v = brief(&dir.0, "src/a19gb/a19gb.go::Unico19gb");
    assert_eq!(
        uso(&v, "UsaUnico19gb")["why"],
        "only definition with this name",
        "{v}"
    );
    textos_son_la_linea(&dir.0, &v);
}

// ---------------------------------------------------------------- Rust

fn espacio_rs19gb() -> Dir {
    let dir = fixture("orient19gb-rs");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"fx19gb\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &dir,
        "src/lib.rs",
        "pub mod base19gb;\npub mod caja19gb;\npub mod usa19gb;\n",
    );
    write(
        &dir,
        "src/base19gb.rs",
        "pub struct Store19gb;\n\nimpl Store19gb {\n    pub fn new19gb() -> Store19gb {\n        Store19gb\n    }\n    pub fn save19gb(&self, n: u32) -> u32 {\n        n + 1\n    }\n    pub fn run19gb(&self, n: u32) -> u32 {\n        self.save19gb(n)\n    }\n}\n\npub struct Otro19gb;\n\nimpl Otro19gb {\n    pub fn save19gb(&self, n: u32) -> u32 {\n        n + 2\n    }\n}\n\npub trait Tratar19gb {\n    fn tratar19gb(&self, n: u32) -> u32;\n}\n\nimpl Tratar19gb for Store19gb {\n    fn tratar19gb(&self, n: u32) -> u32 {\n        self.save19gb(n)\n    }\n}\n\npub fn libre19gb(n: u32) -> u32 {\n    n + 3\n}\n\npub fn make19gb() -> Store19gb {\n    Store19gb::new19gb()\n}\n\npub struct Holder19gb {\n    pub store19gb: Store19gb,\n}\n\npub fn fantasma19gb(n: u32) -> u32 {\n    n\n}\n\npub fn llama_fantasma19gb(n: u32) -> u32 {\n    fantasma19gb(n)\n}\n\npub fn ayudante_unico19gb(n: u32) -> u32 {\n    n + 5\n}\n\npub fn dos_destinos19gb(a: &Store19gb, b: &Otro19gb, n: u32) -> u32 {\n    a.save19gb(n) + b.save19gb(n)\n}\n",
    );
    write(
        &dir,
        "src/caja19gb.rs",
        "pub fn fantasma19gb(n: u32) -> u32 {\n    n + 100\n}\n",
    );
    write(
        &dir,
        "src/usa19gb.rs",
        "use crate::base19gb::{libre19gb, make19gb, Holder19gb, Store19gb};\nuse crate::base19gb::libre19gb as libre_alias19gb;\n\npub fn receptor_anotado19gb(s: &Store19gb, n: u32) -> u32 {\n    s.save19gb(n)\n}\n\npub fn receptor_retorno19gb(n: u32) -> u32 {\n    make19gb().save19gb(n)\n}\n\npub fn receptor_constructor19gb(n: u32) -> u32 {\n    Store19gb::new19gb().save19gb(n)\n}\n\npub fn receptor_campo19gb(h: &Holder19gb, n: u32) -> u32 {\n    h.store19gb.save19gb(n)\n}\n\npub fn receptor_patron19gb(c: Holder19gb, n: u32) -> u32 {\n    let Holder19gb { store19gb } = c;\n    store19gb.save19gb(n)\n}\n\npub fn trait_dyn19gb(s: &dyn crate::base19gb::Tratar19gb, n: u32) -> u32 {\n    s.tratar19gb(n)\n}\n\npub fn usa_libre19gb(n: u32) -> u32 {\n    libre19gb(n)\n}\n\npub fn ruta_calificada19gb(n: u32) -> u32 {\n    crate::base19gb::libre19gb(n)\n}\n\npub fn aplicar19gb(f: fn(u32) -> u32, n: u32) -> u32 {\n    f(n)\n}\n\npub fn pasado19gb(n: u32) -> u32 {\n    aplicar19gb(libre19gb, n)\n}\n\npub fn usa_unico19gb(n: u32) -> u32 {\n    ayudante_unico19gb(n)\n}\n\npub fn usa_alias19gb(n: u32) -> u32 {\n    libre_alias19gb(n)\n}\n\npub fn usa_asociada19gb(s: &Store19gb, n: u32) -> u32 {\n    Store19gb::save19gb(s, n)\n}\n",
    );
    let st = std::process::Command::new(bin())
        .arg("--init")
        .current_dir(&dir.0)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    dir
}

#[test]
fn rust_receptor_self_trait_importacion_mismo_y_dos_destinos() {
    let dir = espacio_rs19gb();
    let v = brief(&dir.0, "src/base19gb.rs::save19gb");
    // Dos símbolos `save19gb` (Store y Otro): la ficha trae uno por símbolo.
    let ts = v["symbol_targets"].as_array().expect("targets");
    assert_eq!(ts.len(), 2, "{v}");
    let por_linea = |linea: u32| -> &Value {
        ts.iter()
            .find(|t| t["line"] == json!(linea))
            .unwrap_or_else(|| panic!("target en línea {linea}: {v}"))
    };
    // La primera definición de save19gb es la de Store (la de Otro va después).
    let linea_store = linea_de(&dir.0, "src/base19gb.rs", "pub fn save19gb(&self, n: u32) -> u32 {");
    let store = por_linea(linea_store);
    let uso_store = |simbolo: &str| -> &Value {
        store["uses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["symbol"] == simbolo)
            .unwrap_or_else(|| panic!("{simbolo} en {store}"))
    };
    assert_eq!(uso_store("receptor_anotado19gb")["why"], "receiver is Store19gb", "{store}");
    assert_eq!(
        uso_store("receptor_retorno19gb")["why"],
        "receiver is Store19gb (return)",
        "{store}"
    );
    assert_eq!(
        uso_store("receptor_constructor19gb")["why"],
        "receiver is Store19gb (constructor)",
        "{store}"
    );
    assert_eq!(uso_store("receptor_campo19gb")["why"], "receiver is Store19gb", "{store}");
    assert_eq!(
        uso_store("receptor_patron19gb")["why"],
        "receiver is Store19gb (field)",
        "{store}"
    );
    assert_eq!(uso_store("run19gb")["why"], "self is Store19gb", "{store}");
    assert_eq!(uso_store("tratar19gb")["why"], "self is Store19gb", "{store}");
    // El mismo llamante, dos llamadas `save19gb` en líneas distintas:
    // cada una lleva el motivo y el texto de SU línea.
    let dos = uso_store("dos_destinos19gb");
    assert_eq!(dos["why"], "receiver is Store19gb", "{store}");
    let linea_a = linea_de(&dir.0, "src/base19gb.rs", "a.save19gb(n) + b.save19gb(n)");
    assert_eq!(dos["line"], linea_a, "{store}");
    let otro = ts.iter().find(|t| t["line"] != json!(linea_store)).expect("otro target");
    let dos_otro = otro["uses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["symbol"] == "dos_destinos19gb")
        .unwrap_or_else(|| panic!("dos_destinos en {otro}"));
    assert_eq!(dos_otro["why"], "receiver is Otro19gb", "{otro}");
    assert_eq!(dos_otro["line"], linea_a, "{otro}");
    assert!(
        dos["text"].as_str().is_some_and(|t| t.contains("a.save19gb(n)")),
        "{dos}"
    );
    assert!(
        dos_otro["text"].as_str().is_some_and(|t| t.contains("b.save19gb(n)")),
        "{dos_otro}"
    );
    textos_son_la_linea(&dir.0, &v);
    // Constructor asociado sin objeto: la fila de new19gb lleva su texto.
    let v = brief(&dir.0, "src/base19gb.rs::new19gb");
    let ctor = uso(&v, "receptor_constructor19gb");
    assert!(ctor.get("text").is_some(), "{ctor}");
    assert_eq!(ctor["why"], "path Store19gb::new19gb", "{ctor}");
    textos_son_la_linea(&dir.0, &v);
    // Trait: el destino es el método declarado del trait.
    let linea_trait = linea_de(&dir.0, "src/base19gb.rs", "fn tratar19gb(&self, n: u32) -> u32;");
    let v = brief(
        &dir.0,
        &format!("src/base19gb.rs:{}:tratar19gb", linea_trait),
    );
    assert_eq!(
        uso(&v, "trait_dyn19gb")["why"],
        "through trait Tratar19gb",
        "{v}"
    );
    textos_son_la_linea(&dir.0, &v);
    // Importación por use y por ruta calificada: mismo motivo de archivo.
    let v = brief(&dir.0, "src/base19gb.rs::libre19gb");
    assert_eq!(
        uso(&v, "usa_libre19gb")["why"],
        "path base19gb::libre19gb",
        "{v}"
    );
    assert_eq!(
        uso(&v, "ruta_calificada19gb")["why"],
        "path base19gb::libre19gb",
        "{v}"
    );
    assert_eq!(
        uso(&v, "usa_alias19gb")["why"],
        "path base19gb::libre19gb",
        "{v}"
    );
    let pasado = uso(&v, "pasado19gb");
    assert!(pasado.get("text").is_some(), "{pasado}");
    assert_eq!(pasado["why"], "path base19gb::libre19gb", "{pasado}");
    textos_son_la_linea(&dir.0, &v);
    let v = brief(&dir.0, "src/base19gb.rs::save19gb");
    let ts2 = v["symbol_targets"].as_array().expect("targets");
    let store2 = ts2
        .iter()
        .find(|t| t["line"] == json!(linea_store))
        .unwrap_or_else(|| panic!("store en {v}"));
    let asoc = store2["uses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["symbol"] == "usa_asociada19gb")
        .unwrap_or_else(|| panic!("usa_asociada19gb en {store2}"));
    assert_eq!(asoc["why"], "path Store19gb::save19gb", "{store2}");
    // Mismo archivo entre homónimos: la definición de este archivo manda.
    let v = brief(&dir.0, "src/base19gb.rs::fantasma19gb");
    let fila = uso(&v, "llama_fantasma19gb");
    assert_eq!(fila["same_file"], true, "{v}");
    assert_eq!(fila["why"], "defined in this file", "{v}");
    // Mismo archivo: aplicar19gb vive en el archivo del llamante.
    let v = brief(&dir.0, "src/usa19gb.rs::aplicar19gb");
    let fila = uso(&v, "pasado19gb");
    assert_eq!(fila["same_file"], true, "{v}");
    assert_eq!(fila["why"], "defined in this file", "{v}");
    // Nombre único pelado sin uso ni ruta: el grafo solo tiene el nombre
    // (evidencia débil): queda ambiguo, con la línea del llamante, sin
    // text ni why inventados.
    let v = brief(&dir.0, "src/base19gb.rs::ayudante_unico19gb");
    let t = objetivo(&v);
    assert!(t["uses"].as_array().unwrap().is_empty(), "{t}");
    let amb = &t["ambiguous_uses"].as_array().expect("ambiguous")[0];
    assert_eq!(amb["symbol"], "usa_unico19gb", "{t}");
    assert!(amb.get("text").is_none(), "sin línea real, sin text: {amb}");
    assert!(amb.get("why").is_none(), "sin sitio firme, sin why: {amb}");
}

// ------------------------------------------------------------- enmienda 2

fn espacio_py_mod19gb() -> Dir {
    let dir = fixture("orient19gb2-py");
    config_19gb(&dir, "python");
    write(
        &dir,
        "src/base19gb.py",
        "def libre19gb(n):\n    return n + 3\n\n\ndef aplicar19gb(f, n):\n    return f(n)\n\n\nclass Encoder19gb:\n    def __init__(self, n=0):\n        self.n = n\n\n\nclass Ws19gb:\n    @property\n    def closed19gb(self):\n        return True\n",
    );
    write(
        &dir,
        "src/solo_modulo19gb.py",
        "from base19gb import libre19gb\n\nRESULTADO19GB = libre19gb(3)\n\nif __name__ == '__main__':\n    print(libre19gb(4))\n",
    );
    write(
        &dir,
        "src/solo_cb19gb.py",
        "from base19gb import libre19gb\n\nCALLBACK19GB = libre19gb\n",
    );
    write(&dir, "src/solo_imp19gb.py", "from base19gb import libre19gb\n");
    write(
        &dir,
        "src/solo_prop19gb.py",
        "from base19gb import Ws19gb\n\nws19gb: Ws19gb = Ws19gb()\nCERRADO19GB = ws19gb.closed19gb\n",
    );
    write(
        &dir,
        "src/usa19gb.py",
        "from base19gb import Encoder19gb, Ws19gb, aplicar19gb, libre19gb\n\n\ndef pasado19gb(n):\n    return aplicar19gb(libre19gb, n)\n\n\ndef lee_prop19gb(ws: Ws19gb):\n    return ws.closed19gb\n\n\ndef construye19gb(n):\n    return Encoder19gb(n)\n",
    );
    dir
}

#[test]
fn python_modulo_pasado_propiedad_y_construccion() {
    let dir = espacio_py_mod19gb();
    let v = brief(&dir.0, "src/base19gb.py::libre19gb");
    // Uso a nivel de módulo: la línea pasa a la primera de uso real
    // (la asignación), no a la del import, y lleva su prueba.
    let modulo = uso_modulo(&v, "src/solo_modulo19gb.py");
    assert_eq!(
        modulo["line"],
        linea_de(&dir.0, "src/solo_modulo19gb.py", "RESULTADO19GB = libre19gb(3)"),
        "{modulo}"
    );
    assert_eq!(modulo["why"], "imported from base19gb", "{modulo}");
    // Función pasada como valor a nivel de módulo.
    let cb = uso_modulo(&v, "src/solo_cb19gb.py");
    assert_eq!(
        cb["line"],
        linea_de(&dir.0, "src/solo_cb19gb.py", "CALLBACK19GB = libre19gb"),
        "{cb}"
    );
    assert_eq!(cb["why"], "imported from base19gb", "{cb}");
    // Solo import y ningún uso: la fila queda como hoy (línea 0).
    let imp = uso_modulo(&v, "src/solo_imp19gb.py");
    assert_eq!(imp["line"], 0, "{imp}");
    assert!(imp.get("text").is_none(), "{imp}");
    assert!(imp.get("why").is_none(), "{imp}");
    assert_eq!(uso(&v, "pasado19gb")["why"], "imported from base19gb", "{v}");
    textos_son_la_linea(&dir.0, &v);
    // Propiedad leída dentro de una función y a nivel de módulo.
    let v = brief(&dir.0, "src/base19gb.py::closed19gb");
    assert_eq!(uso(&v, "lee_prop19gb")["why"], "receiver is Ws19gb", "{v}");
    let prop_mod = uso_modulo(&v, "src/solo_prop19gb.py");
    assert_eq!(
        prop_mod["line"],
        linea_de(&dir.0, "src/solo_prop19gb.py", "CERRADO19GB = ws19gb.closed19gb"),
        "{prop_mod}"
    );
    assert_eq!(prop_mod["why"], "receiver is Ws19gb", "{prop_mod}");
    textos_son_la_linea(&dir.0, &v);
    // Construcción: `Encoder19gb(n)` llega a `__init__`.
    let v = brief(&dir.0, "src/base19gb.py::__init__");
    assert_eq!(
        uso(&v, "construye19gb")["why"],
        "constructs Encoder19gb, imported from base19gb",
        "{v}"
    );
    textos_son_la_linea(&dir.0, &v);
}

#[test]
fn python_calls_no_muestra_los_sitios_nuevos() {
    let dir = espacio_py_mod19gb();
    let nombres = |target: &str| -> Vec<String> {
        let v = json(&dir.0, &["--calls", target, "--json"]);
        v["calls"]
            .as_array()
            .expect("calls")
            .iter()
            .map(|c| c["name"].as_str().expect("name").to_owned())
            .collect()
    };
    // La pasada como valor no es una llamada del llamante.
    assert_eq!(nombres("src/usa19gb.py::pasado19gb"), ["aplicar19gb"]);
    // La propiedad leída tampoco deja fila en --calls.
    assert!(nombres("src/usa19gb.py::lee_prop19gb").is_empty());
    // La construcción deja la llamada a la clase, no a `__init__`.
    assert_eq!(nombres("src/usa19gb.py::construye19gb"), ["Encoder19gb"]);
}

fn espacio_ts_mod19gb() -> Dir {
    let dir = fixture("orient19gb2-ts");
    config_19gb(&dir, "typescript");
    write(
        &dir,
        "src/base19gb.tsx",
        "export function libre19gb(n: number): number {\n  return n + 3;\n}\n\nexport function aplicar19gb(f: (n: number) => number, n: number): number {\n  return f(n);\n}\n\nexport class Store19gb {\n  save19gb(n: number): number {\n    return n + 1;\n  }\n}\n\nexport function Widget19gb(props: { usado19gb: number }) {\n  return props.usado19gb;\n}\n",
    );
    write(
        &dir,
        "src/solo19gb.tsx",
        "import { libre19gb } from \"./base19gb\";\n\nexport const RESULTADO19GB = libre19gb(3);\nexport const CB19GB = libre19gb;\n",
    );
    write(
        &dir,
        "src/solo_jsx19gb.tsx",
        "import { Widget19gb } from \"./base19gb\";\n\nexport const EL19GB = <Widget19gb usado19gb={2} />;\n",
    );
    write(
        &dir,
        "src/usa19gb.tsx",
        "import { aplicar19gb, libre19gb, Store19gb, Widget19gb } from \"./base19gb\";\n\nexport function pasado19gb(n: number): number {\n  return aplicar19gb(libre19gb, n);\n}\n\nexport function valor19gb(s: Store19gb): (n: number) => number {\n  return s.save19gb;\n}\n\nexport function construye19gb(n: number): Store19gb {\n  return new Store19gb();\n}\n\nexport function Vista19gb() {\n  return <Widget19gb usado19gb={1} />;\n}\n",
    );
    dir
}

#[test]
fn typescript_modulo_pasado_miembro_jsx_y_construccion() {
    let dir = espacio_ts_mod19gb();
    let v = brief(&dir.0, "src/base19gb.tsx::libre19gb");
    let modulo = uso_modulo(&v, "src/solo19gb.tsx");
    assert_eq!(
        modulo["line"],
        linea_de(&dir.0, "src/solo19gb.tsx", "RESULTADO19GB = libre19gb(3)"),
        "{modulo}"
    );
    assert_eq!(modulo["why"], "imported from \"./base19gb\"", "{modulo}");
    assert_eq!(uso(&v, "pasado19gb")["why"], "imported from \"./base19gb\"", "{v}");
    textos_son_la_linea(&dir.0, &v);
    // Miembro leído como valor (sin llamada).
    let v = brief(&dir.0, "src/base19gb.tsx::save19gb");
    assert_eq!(uso(&v, "valor19gb")["why"], "receiver is Store19gb", "{v}");
    textos_son_la_linea(&dir.0, &v);
    // Componente JSX dentro de una función y a nivel de módulo.
    let v = brief(&dir.0, "src/base19gb.tsx::Widget19gb");
    assert_eq!(uso(&v, "Vista19gb")["why"], "imported from \"./base19gb\"", "{v}");
    let jsx_mod = uso_modulo(&v, "src/solo_jsx19gb.tsx");
    assert_eq!(
        jsx_mod["line"],
        linea_de(&dir.0, "src/solo_jsx19gb.tsx", "EL19GB = <Widget19gb"),
        "{jsx_mod}"
    );
    assert_eq!(jsx_mod["why"], "imported from \"./base19gb\"", "{jsx_mod}");
    textos_son_la_linea(&dir.0, &v);
    // Construcción con `new`: la fila es la de la clase.
    let v = brief(&dir.0, "src/base19gb.tsx::Store19gb");
    assert_eq!(
        uso(&v, "construye19gb")["why"],
        "imported from \"./base19gb\"",
        "{v}"
    );
    textos_son_la_linea(&dir.0, &v);
}

fn espacio_go_mod19gb() -> Dir {
    let dir = fixture("orient19gb2-go");
    config_19gb(&dir, "go");
    write(&dir, "go.mod", "module example.com/app19gb\n\ngo 1.21\n");
    write(
        &dir,
        "src/store19gb.go",
        "package app19gb\n\ntype Store19gb struct{}\n\nfunc (s *Store19gb) Save19gb(n int) int {\n\treturn n + 1\n}\n\nfunc Libre19gb(n int) int {\n\treturn n + 3\n}\n\nfunc Aplicar19gb(f func(int) int) int {\n\treturn f(1)\n}\n",
    );
    write(
        &dir,
        "src/usa19gb.go",
        "package app19gb\n\nvar Resultado19gb = Libre19gb(3)\n\nvar Callback19gb = Libre19gb\n\nfunc Pasado19gb(n int) int {\n\treturn Aplicar19gb(Libre19gb)\n}\n\nfunc LeeValor19gb(s *Store19gb) int {\n\treturn Aplicar19gb(s.Save19gb)\n}\n\nfunc Construye19gb(n int) *Store19gb {\n\treturn &Store19gb{}\n}\n",
    );
    dir
}

#[test]
fn go_paquete_pasado_miembro_y_construccion() {
    let dir = espacio_go_mod19gb();
    let v = brief(&dir.0, "src/store19gb.go::Libre19gb");
    // A nivel de paquete: el var inicializador y el pasado como valor.
    assert_eq!(uso(&v, "Resultado19gb")["why"], "same package", "{v}");
    assert_eq!(uso(&v, "Callback19gb")["why"], "same package", "{v}");
    assert_eq!(uso(&v, "Pasado19gb")["why"], "same package", "{v}");
    textos_son_la_linea(&dir.0, &v);
    // Método leído como valor pasado a otra función.
    let v = brief(&dir.0, "src/store19gb.go::Save19gb");
    assert_eq!(uso(&v, "LeeValor19gb")["why"], "receiver is Store19gb", "{v}");
    textos_son_la_linea(&dir.0, &v);
    // Construcción: el literal compuesto nombra al tipo del mismo paquete.
    let v = brief(&dir.0, "src/store19gb.go::Store19gb");
    assert_eq!(uso(&v, "Construye19gb")["why"], "same package", "{v}");
    textos_son_la_linea(&dir.0, &v);
}

fn espacio_rs_mod19gb() -> Dir {
    let dir = fixture("orient19gb2-rs");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"fx19gb\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&dir, "src/lib.rs", "pub mod base19gb;\npub mod usa19gb;\n");
    write(
        &dir,
        "src/base19gb.rs",
        "pub fn libre19gb(n: u32) -> u32 {\n    n + 3\n}\n\npub fn aplicar19gb(f: fn(u32) -> u32, n: u32) -> u32 {\n    f(n)\n}\n\npub struct Store19gb {\n    pub closed19gb: bool,\n}\n\nimpl Store19gb {\n    pub fn new19gb(n: u32) -> Store19gb {\n        Store19gb { closed19gb: true }\n    }\n    pub fn estatica19gb(s: &Store19gb, n: u32) -> u32 {\n        n + 2\n    }\n}\n",
    );
    write(
        &dir,
        "src/usa19gb.rs",
        "use crate::base19gb::{aplicar19gb, libre19gb, Store19gb};\n\npub static RESULTADO19GB: u32 = libre19gb(3);\n\npub static CALLBACK19GB: fn(u32) -> u32 = libre19gb;\n\npub fn pasado19gb(n: u32) -> u32 {\n    aplicar19gb(libre19gb, n)\n}\n\npub fn valor19gb(s: &Store19gb) -> fn(&Store19gb, u32) -> u32 {\n    Store19gb::estatica19gb\n}\n\npub fn construye19gb(n: u32) -> Store19gb {\n    Store19gb::new19gb(n)\n}\n\npub fn literal19gb() -> Store19gb {\n    Store19gb { closed19gb: true }\n}\n",
    );
    let st = std::process::Command::new(bin())
        .arg("--init")
        .current_dir(&dir.0)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    dir
}

#[test]
fn rust_static_pasado_asociada_y_construccion() {
    let dir = espacio_rs_mod19gb();
    let v = brief(&dir.0, "src/base19gb.rs::libre19gb");
    // A nivel de módulo (static): llamada y pasado como valor.
    assert_eq!(
        uso(&v, "RESULTADO19GB")["why"],
        "path base19gb::libre19gb",
        "{v}"
    );
    assert_eq!(
        uso(&v, "CALLBACK19GB")["why"],
        "path base19gb::libre19gb",
        "{v}"
    );
    assert_eq!(uso(&v, "pasado19gb")["why"], "path base19gb::libre19gb", "{v}");
    textos_son_la_linea(&dir.0, &v);
    // Asociada pasada como valor, sin llamada.
    let v = brief(&dir.0, "src/base19gb.rs::estatica19gb");
    assert_eq!(
        uso(&v, "valor19gb")["why"],
        "path Store19gb::estatica19gb",
        "{v}"
    );
    textos_son_la_linea(&dir.0, &v);
    // Construcción: `::new` es llamada; el literal nombra al tipo.
    let v = brief(&dir.0, "src/base19gb.rs::new19gb");
    assert_eq!(uso(&v, "construye19gb")["why"], "path Store19gb::new19gb", "{v}");
    let v = brief(&dir.0, "src/base19gb.rs::Store19gb");
    assert!(uso(&v, "literal19gb").get("text").is_some(), "{v}");
    textos_son_la_linea(&dir.0, &v);
}

// ------------------------------------------------- frases que dudan

/// Un `x.m()` unido por el nombre, sin saber el tipo de `x`, lo dice:
/// la frase no puede sonar a prueba del receptor. (En Rust y
/// TypeScript ese uso no es firme: va a `ambiguous_uses`.)
#[test]
fn por_nombre_sin_tipo_de_receptor_lo_dice() {
    let casos = [
        (
            "python",
            "src/a19gb.py",
            "class Caja19gb:\n    def cerrar19gb(self):\n        return 1\n",
            "src/b19gb.py",
            "def usa19gb(x):\n    return x.cerrar19gb()\n",
        ),
        (
            "go",
            "src/a19gb/a19gb.go",
            "package a19gb\n\ntype Caja19gb struct{}\n\nfunc (c *Caja19gb) Cerrar19gb() int {\n\treturn 1\n}\n",
            "src/b19gb/b19gb.go",
            "package b19gb\n\nfunc usa19gb() int {\n\tx := externo.Nuevo()\n\treturn x.Cerrar19gb()\n}\n",
        ),
    ];
    for (lenguaje, def, codigo, usa, llamada) in casos {
        let dir = fixture(&format!("orient19gb-sinrecv-{lenguaje}"));
        config_19gb(&dir, lenguaje);
        write(&dir, def, codigo);
        write(&dir, usa, llamada);
        let metodo = if lenguaje == "go" { "Cerrar19gb" } else { "cerrar19gb" };
        let v = brief(&dir.0, &format!("{def}::{metodo}"));
        assert_eq!(
            uso(&v, "usa19gb")["why"],
            "only definition with this name; receiver type unknown",
            "{lenguaje}: {v}"
        );
        textos_son_la_linea(&dir.0, &v);
    }
}

/// `w = W(); w.m()` tiene un objeto, no la clase, y `from . import x`
/// se cita con un solo punto.
#[test]
fn python_objeto_local_y_modulo_relativo() {
    let dir = fixture("orient19gb-py-objeto");
    config_19gb(&dir, "python");
    write(&dir, "src/pq19gb/__init__.py", "");
    write(
        &dir,
        "src/pq19gb/caja19gb.py",
        "class Caja19gb:\n    def cerrar19gb(self):\n        return 1\n\n    @staticmethod\n    def crear19gb():\n        return 2\n\n\ndef suelta19gb():\n    return 3\n",
    );
    write(
        &dir,
        "src/pq19gb/usa19gb.py",
        "from . import caja19gb as _caja19gb\nfrom .caja19gb import Caja19gb\n\n\ndef objeto19gb():\n    w = Caja19gb()\n    return w.cerrar19gb()\n\n\ndef clase19gb():\n    return Caja19gb.crear19gb()\n\n\ndef modulo19gb():\n    return _caja19gb.suelta19gb()\n",
    );
    let v = brief(&dir.0, "src/pq19gb/caja19gb.py::cerrar19gb");
    assert_eq!(uso(&v, "objeto19gb")["why"], "receiver is Caja19gb", "{v}");
    let v = brief(&dir.0, "src/pq19gb/caja19gb.py::crear19gb");
    assert_eq!(uso(&v, "clase19gb")["why"], "via class Caja19gb", "{v}");
    let v = brief(&dir.0, "src/pq19gb/caja19gb.py::suelta19gb");
    assert_eq!(
        uso(&v, "modulo19gb")["why"],
        "_caja19gb.suelta19gb, _caja19gb imported from .caja19gb",
        "{v}"
    );
}

/// Cada forma de nombrar el objetivo (nombre solo incluido) dice lo
/// mismo sin caché, en frío y en caliente, también a nivel de módulo.
#[test]
fn nombre_solo_igual_con_y_sin_cache() {
    let dir = espacio_py_mod19gb();
    write(&dir, "src/suelto19gb.py", "def arranca19gb():\n    return 1\n");
    write(&dir, "src/inicio19gb.py", "from suelto19gb import arranca19gb\n\narranca19gb()\n");
    let formas = [
        "arranca19gb",
        "src/suelto19gb.py::arranca19gb",
        "src/suelto19gb.py:1:arranca19gb",
    ];
    for forma in formas {
        let _ = std::fs::remove_dir_all(dir.0.join(".mcview"));
        let fria = brief(&dir.0, forma);
        let caliente = brief(&dir.0, forma);
        assert_eq!(fria["symbol_targets"], caliente["symbol_targets"], "{forma}");
        let fila = uso_modulo(&caliente, "src/inicio19gb.py");
        assert_eq!(fila["line"], 3, "{forma}: {fila}");
        assert_eq!(fila["why"], "imported from suelto19gb", "{forma}: {fila}");
    }
}
