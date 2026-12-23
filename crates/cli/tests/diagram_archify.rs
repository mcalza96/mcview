//! T-DIA-01: `--diagram --archify` sobre proyectos sintéticos.
//! Candados (a) usos firmes sin test, (b) trait→impl como `implements`,
//! (c) ids sin choques, (d) omitidos contados, (e) salida byte a byte
//! estable. Sin archify ni Node: solo se parsea el JSON emitido.

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;
use std::process::Command;

fn config_abc(dir: &Path) {
    write(
        dir,
        "mcview.toml",
        "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n[modules]\nA = [\"src/a\"]\nB = [\"src/b\"]\nC = [\"src/c\"]\n",
    );
}

fn conexion<'a>(doc: &'a Value, from: &str, to: &str) -> Option<&'a Value> {
    doc["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["from"] == from && c["to"] == to)
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git corre");
    assert!(
        out.status.success(),
        "git {args:?} en {dir:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn git_salida(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git corre");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Devolución 1 (puntos 1–3): sin pin no aparece ninguna de las tres
/// claves de evidencia — ni `meta.repository`, ni `sources`, ni `citations`.
fn sin_evidencia(doc: &Value) {
    assert!(doc["meta"].get("repository").is_none(), "{doc}");
    for c in doc["components"].as_array().unwrap() {
        assert!(c.get("sources").is_none(), "{c}");
    }
    for c in doc["connections"].as_array().unwrap() {
        assert!(c.get("citations").is_none(), "{c}");
    }
}

fn tarjeta(doc: &Value) -> Vec<String> {
    doc["cards"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap().to_owned())
        .collect()
}

/// Proyecto A→B (3 usos), B→C (1 uso) commiteado en un repo temporal:
/// `HEAD` existe y todo archivo citado está limpio hasta que el test
/// lo toque. El remoto lo pone cada test (o ninguno).
fn repo_fixture(name: &str) -> Dir {
    let dir = Dir(fixture(name));
    config_abc(&dir.0);
    write(&dir.0, "src/lib.rs", "pub mod a;\npub mod b;\npub mod c;\n");
    write(
        &dir.0,
        "src/a.rs",
        "use crate::b::la_b;\npub fn f1() -> i32 { la_b() }\npub fn f2() -> i32 { la_b() }\npub fn f3() -> i32 { la_b() }\n",
    );
    write(
        &dir.0,
        "src/b.rs",
        "use crate::c::la_c;\n\npub fn la_b() -> i32 { la_c() }\n",
    );
    write(&dir.0, "src/c.rs", "pub fn la_c() -> i32 { 1 }\n");
    git(&dir.0, &["init", "-q"]);
    git(&dir.0, &["config", "user.email", "dia@example.com"]);
    git(&dir.0, &["config", "user.name", "Dia"]);
    git(&dir.0, &["add", "."]);
    git(&dir.0, &["commit", "-qm", "fixture"]);
    dir
}

fn archify(dir: &Path, extra: &[&str]) -> Value {
    let mut args = vec!["--diagram", "--archify"];
    args.extend_from_slice(extra);
    let (code, out, err) = run(dir, &args);
    assert_eq!(code, 0, "{err}");
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("salida no JSON: {e}\n{out}"))
}

/// Candado (a): A→B con peso 3 y sus líneas; el `#[test]` de A y el
/// archivo de test de A que usan C no entran. Candado (e): dos corridas,
/// bytes idénticos.
#[test]
fn usos_firmes_con_peso_tres_y_sin_test() {
    let dir = Dir(fixture("dia-usos"));
    config_abc(&dir.0);
    write(
        &dir.0,
        "src/lib.rs",
        "pub mod a;\npub mod a_test;\npub mod b;\npub mod c;\n",
    );
    write(
        &dir.0,
        "src/a.rs",
        "use crate::b::la_b;\n\
         pub fn f1() -> i32 { la_b() }\npub fn f2() -> i32 { la_b() }\npub fn f3() -> i32 { la_b() }\n\
         #[cfg(test)]\nmod pruebas {\n    #[test]\n    fn prueba() -> i32 { crate::c::la_c() }\n}\n",
    );
    write(
        &dir.0,
        "src/a_test.rs",
        "use crate::c::la_c;\n\npub fn desde_archivo_test() -> i32 { la_c() }\n",
    );
    write(
        &dir.0,
        "src/b.rs",
        "use crate::c::la_c;\n\npub fn la_b() -> i32 { la_c() }\n",
    );
    write(&dir.0, "src/c.rs", "pub fn la_c() -> i32 { 1 }\n");

    let doc = archify(&dir.0, &[]);
    assert_eq!(doc["diagram_type"], "architecture");
    assert_eq!(doc["schema_version"], 1);
    assert_eq!(doc["layout"]["mode"], "auto");
    for c in doc["components"].as_array().unwrap() {
        assert_eq!(c["type"], "backend", "{c}");
    }
    let ab = conexion(&doc, "A", "B").unwrap_or_else(|| panic!("falta A→B: {doc}"));
    assert_eq!(ab["label"], "3", "{ab}");
    assert!(ab.get("variant").is_none(), "{ab}");
    // Fixture sin git: la devolución 1 (punto 3) manda sin pin — ni
    // citations; las líneas del candado (a) quedan en el modelo.
    assert!(ab.get("citations").is_none(), "{ab}");
    assert!(conexion(&doc, "B", "C").is_some(), "{doc}");
    assert!(conexion(&doc, "A", "C").is_none(), "el test no entra: {doc}");
    let items: Vec<&str> = doc["cards"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap())
        .collect();
    // Las dos salidas de test (el `#[test]` y el archivo) agregan en una
    // sola arista omitida A→C.
    assert!(
        items.iter().any(|i| i.starts_with("Omitted from test code: 1")),
        "{items:?}"
    );

    // (e) bytes idénticos en dos corridas.
    let args = ["--diagram", "--archify"];
    let (_, out1, _) = run(&dir.0, &args);
    let (_, out2, _) = run(&dir.0, &args);
    assert_eq!(out1, out2);
}

/// Candado (b): trait en A implementado en B → conexión `implements`
/// con `variant: "dashed"`, nunca un `uses` más por ese enlace.
#[test]
fn rasgo_implementado_en_otro_modulo_sale_implements() {
    let dir = Dir(fixture("dia-rasgo"));
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n[modules]\nA = [\"a/\"]\nB = [\"b/\"]\nC = [\"c/\"]\n",
    );
    write(
        &dir.0,
        "a/t.rs",
        "pub trait Rasgo {\n    fn metodo(&self) -> i32;\n}\n",
    );
    write(
        &dir.0,
        "b/i.rs",
        "pub struct Cosa;\nimpl Rasgo for Cosa {\n    fn metodo(&self) -> i32 { 1 }\n}\n",
    );
    write(&dir.0, "c/z.rs", "pub fn suelo() -> i32 { 2 }\n");

    let doc = archify(&dir.0, &[]);
    let imp = conexion(&doc, "A", "B").unwrap_or_else(|| panic!("falta A→B: {doc}"));
    assert_eq!(imp["variant"], "dashed", "{imp}");
    assert_eq!(imp["label"], "implements", "{imp}");
}

/// Candado (c): dos módulos que se normalizan igual reciben ids
/// distintos y válidos.
#[test]
fn nombres_que_se_normalizan_igual_dan_ids_distintos() {
    let dir = Dir(fixture("dia-ids"));
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n[modules]\n\"a b\" = [\"ab/\"]\n\"a-b\" = [\"a-b/\"]\n",
    );
    write(&dir.0, "ab/x.rs", "pub fn uno() -> i32 { dos() }\n");
    write(&dir.0, "a-b/y.rs", "pub fn dos() -> i32 { 1 }\n");

    let doc = archify(&dir.0, &[]);
    let ids: Vec<&str> = doc["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 2, "{doc}");
    assert_ne!(ids[0], ids[1], "{ids:?}");
    for id in &ids {
        let mut chars = id.chars();
        assert!(chars.next().unwrap().is_ascii_alphabetic(), "{id}");
        assert!(
            id.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
            "{id}"
        );
    }
}

/// Umbral: por omisión a lo más 3 salientes por nodo y lo cortado va
/// contado en la tarjeta; con `--min-refs` manda el piso de peso.
/// Candado (d).
#[test]
fn umbral_deja_tres_salientes_y_cuenta_lo_omitido() {
    let dir = Dir(fixture("dia-umbral"));
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n[modules]\nA = [\"src/a.rs\"]\nB = [\"src/b.rs\"]\nC = [\"src/c.rs\"]\nD = [\"src/d.rs\"]\nE = [\"src/e.rs\"]\n",
    );
    write(
        &dir.0,
        "src/lib.rs",
        "pub mod a;\npub mod b;\npub mod c;\npub mod d;\npub mod e;\n",
    );
    let mut cuerpo = String::from("use crate::b::la_b;\nuse crate::c::la_c;\nuse crate::d::la_d;\nuse crate::e::la_e;\n\npub fn usa() -> i32 {\n");
    for (nombre, veces) in [("la_b", 5), ("la_c", 4), ("la_d", 3), ("la_e", 2)] {
        for _ in 0..veces {
            cuerpo.push_str(&format!("    let _ = {nombre}();\n"));
        }
    }
    cuerpo.push_str("    0\n}\n");
    write(&dir.0, "src/a.rs", &cuerpo);
    for (modulo, nombre) in [("b", "la_b"), ("c", "la_c"), ("d", "la_d"), ("e", "la_e")] {
        write(
            &dir.0,
            &format!("src/{modulo}.rs"),
            &format!("pub fn {nombre}() -> i32 {{ 1 }}\n"),
        );
    }

    let doc = archify(&dir.0, &[]);
    let salientes: Vec<&str> = doc["connections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["from"] == "A")
        .map(|c| c["to"].as_str().unwrap())
        .collect();
    assert_eq!(salientes, ["B", "C", "D"], "{doc}");
    let items: Vec<&str> = doc["cards"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i.as_str().unwrap())
        .collect();
    assert!(
        items.iter().any(|i| i.starts_with("Omitted by threshold: 1")),
        "{items:?}"
    );

    let doc4 = archify(&dir.0, &["--min-refs", "4"]);
    let salientes4: Vec<&str> = doc4["connections"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["from"] == "A")
        .map(|c| c["to"].as_str().unwrap())
        .collect();
    assert_eq!(salientes4, ["B", "C"], "{doc4}");
}

/// Sin `--archify`, `--diagram` sale 0 con la página propia (T-DIA-02),
/// no con el JSON de archify. La regla del umbral por omisión va escrita
/// en `--help`.
#[test]
fn sin_archify_sale_la_pagina_y_la_ayuda_escribe_la_regla() {
    let dir = Dir(fixture("dia-sin-archify"));
    config_abc(&dir.0);
    write(&dir.0, "a/x.rs", "pub fn f() -> i32 { 1 }\n");
    let (code, out, err) = run(&dir.0, &["--diagram"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.starts_with("<!doctype html>"), "{out}");
    assert!(out.contains("<svg"), "{out}");

    let (code, out, _) = run(&dir.0, &["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("--diagram"), "{out}");
    assert!(out.contains("at most 3 outgoing edges per node"), "{out}");
    assert!(out.contains("--min-refs"), "{out}");
}

/// Devolución 1, punto 1: repo con `origin` https y commit actual →
/// `meta.repository {url, revision}`, `sources` por componente con su
/// símbolo más pesado y `citations` en las flechas, todo contra `HEAD`.
#[test]
fn repositorio_con_remoto_trae_meta_fuentes_y_citas() {
    let dir = repo_fixture("dia-repo-remoto");
    git(
        &dir.0,
        &["remote", "add", "origin", "https://github.com/example/diagram-demo.git"],
    );
    let doc = archify(&dir.0, &[]);
    let revision = git_salida(&dir.0, &["rev-parse", "HEAD"]);
    assert_eq!(revision.len(), 40);
    assert_eq!(
        doc["meta"]["repository"]["url"],
        "https://github.com/example/diagram-demo.git"
    );
    assert_eq!(doc["meta"]["repository"]["revision"], revision);
    assert!(doc["meta"]["repository"].get("link_mode").is_none(), "{doc}");
    for c in doc["components"].as_array().unwrap() {
        let s = c["sources"]
            .as_array()
            .unwrap_or_else(|| panic!("componente con símbolos sin sources: {c}"));
        assert_eq!(s.len(), 1, "{c}");
        assert!(s[0]["line"].as_u64().unwrap() >= 1, "{c}");
    }
    let ab = conexion(&doc, "A", "B").unwrap_or_else(|| panic!("falta A→B: {doc}"));
    let citas = ab["citations"].as_array().unwrap();
    assert_eq!(citas.len(), 3, "{ab}");
    assert!(citas.iter().all(|c| c["path"] == "src/a.rs"), "{citas:?}");
    assert!(
        !tarjeta(&doc)
            .iter()
            .any(|i| i.starts_with("Repository evidence omitted")),
        "{doc}"
    );
}

/// Devolución 1, punto 1: un remoto con credenciales sale limpio — ni
/// el usuario ni el token aparecen en ningún byte de la salida.
#[test]
fn remoto_con_credenciales_no_las_imprime() {
    let dir = repo_fixture("dia-repo-credencial");
    git(
        &dir.0,
        &[
            "remote",
            "add",
            "origin",
            "https://usuario:token@github.com/example/diagram-demo.git",
        ],
    );
    let (code, out, err) = run(&dir.0, &["--diagram", "--archify"]);
    assert_eq!(code, 0, "{err}");
    assert!(!out.contains("usuario"), "{out}");
    assert!(!out.contains("token"), "{out}");
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        doc["meta"]["repository"]["url"],
        "https://github.com/example/diagram-demo.git"
    );
}

/// Devolución 1, punto 1: remoto SSH (`git@host:path`) → pin presente.
#[test]
fn remoto_ssh_trae_meta_repository() {
    let dir = repo_fixture("dia-repo-ssh");
    git(
        &dir.0,
        &["remote", "add", "origin", "git@github.com:example/diagram-demo.git"],
    );
    let doc = archify(&dir.0, &[]);
    assert_eq!(
        doc["meta"]["repository"]["url"],
        "git@github.com:example/diagram-demo.git"
    );
    assert_eq!(doc["meta"]["repository"]["revision"].as_str().unwrap().len(), 40);
    assert!(doc["meta"]["repository"].get("link_mode").is_none(), "{doc}");
}

/// Devolución 1, punto 1: host fuera de las forjas públicas conocidas →
/// `link_mode: "local-only"`.
#[test]
fn remoto_de_otro_host_lleva_local_only() {
    let dir = repo_fixture("dia-repo-otro-host");
    git(
        &dir.0,
        &["remote", "add", "origin", "https://git.example.com/team/diagram-demo.git"],
    );
    let doc = archify(&dir.0, &[]);
    assert_eq!(doc["meta"]["repository"]["link_mode"], "local-only");
}

/// Devolución 1, punto 2: un archivo con cambios sin commitear no se
/// cita — su flecha queda sin `citations`, su componente sin `sources`
/// (símbolo más pesado citable no hay en ese archivo único) y la
/// tarjeta cuenta la flecha.
#[test]
fn archivo_modificado_queda_sin_citas_y_la_tarjeta_cuenta() {
    let dir = repo_fixture("dia-repo-modificado");
    git(
        &dir.0,
        &["remote", "add", "origin", "https://github.com/example/diagram-demo.git"],
    );
    write(
        &dir.0,
        "src/a.rs",
        "use crate::b::la_b;\npub fn f1() -> i32 { la_b() }\npub fn f2() -> i32 { la_b() }\npub fn f3() -> i32 { la_b() }\npub fn extra() -> i32 { 9 }\n",
    );
    let doc = archify(&dir.0, &[]);
    assert!(doc["meta"].get("repository").is_some(), "{doc}");
    let ab = conexion(&doc, "A", "B").unwrap_or_else(|| panic!("falta A→B: {doc}"));
    assert!(ab.get("citations").is_none(), "{ab}");
    let bc = conexion(&doc, "B", "C").unwrap_or_else(|| panic!("falta B→C: {doc}"));
    assert!(bc.get("citations").is_some(), "{bc}");
    let comp_a = doc["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "A")
        .unwrap();
    assert!(comp_a.get("sources").is_none(), "{comp_a}");
    assert!(
        tarjeta(&doc)
            .iter()
            .any(|i| i.starts_with("Citations omitted for uncommitted or untracked files: 1")),
        "{doc}"
    );
}

/// Devolución 1, punto 3: sin git no hay pin ni evidencia, y la tarjeta
/// dice por qué.
#[test]
fn sin_git_no_hay_evidencia_y_la_tarjeta_dice_porque() {
    let dir = Dir(fixture("dia-sin-git"));
    config_abc(&dir.0);
    write(&dir.0, "src/lib.rs", "pub mod a;\npub mod b;\npub mod c;\n");
    write(&dir.0, "src/a.rs", "pub fn f() -> i32 { crate::b::la_b() }\n");
    write(&dir.0, "src/b.rs", "pub fn la_b() -> i32 { 1 }\n");
    write(&dir.0, "src/c.rs", "pub fn la_c() -> i32 { 1 }\n");
    let doc = archify(&dir.0, &[]);
    sin_evidencia(&doc);
    assert!(
        tarjeta(&doc)
            .iter()
            .any(|i| i.starts_with("Repository evidence omitted: no git repository")),
        "{doc}"
    );
}

/// Devolución 1, punto 3: repo con commit pero sin remoto `origin` →
/// tampoco hay pin, y la tarjeta dice por qué.
#[test]
fn sin_remoto_no_hay_evidencia_y_la_tarjeta_dice_porque() {
    let dir = repo_fixture("dia-repo-sin-remoto");
    let doc = archify(&dir.0, &[]);
    sin_evidencia(&doc);
    assert!(
        tarjeta(&doc)
            .iter()
            .any(|i| i.starts_with("Repository evidence omitted: no usable origin remote")),
        "{doc}"
    );
}

/// Un proyecto en una subcarpeta del repositorio cita rutas desde la raíz
/// del repositorio, no desde la del proyecto: así las busca archify.
#[test]
fn proyecto_en_subcarpeta_cita_rutas_del_repositorio() {
    let dir = Dir(fixture("dia-subcarpeta"));
    let sub = dir.0.join("paquetes").join("demo");
    std::fs::create_dir_all(&sub).unwrap();
    config_abc(&sub);
    write(&sub, "src/lib.rs", "pub mod a;\npub mod b;\npub mod c;\n");
    write(&sub, "src/a.rs", "use crate::b::la_b;\npub fn f1() -> i32 { la_b() }\n");
    write(&sub, "src/b.rs", "use crate::c::la_c;\npub fn la_b() -> i32 { la_c() }\n");
    write(&sub, "src/c.rs", "pub fn la_c() -> i32 { 1 }\n");
    git(&dir.0, &["init", "-q"]);
    git(&dir.0, &["config", "user.email", "dia@example.com"]);
    git(&dir.0, &["config", "user.name", "Dia"]);
    git(&dir.0, &["add", "."]);
    git(&dir.0, &["commit", "-qm", "fixture"]);
    git(
        &dir.0,
        &["remote", "add", "origin", "https://github.com/example/diagram-demo.git"],
    );
    let doc = archify(&sub, &[]);
    let ab = conexion(&doc, "A", "B").unwrap_or_else(|| panic!("falta A→B: {doc}"));
    assert_eq!(ab["citations"][0]["path"], "paquetes/demo/src/a.rs", "{doc}");
    for c in doc["components"].as_array().unwrap() {
        let path = c["sources"][0]["path"].as_str().unwrap_or_else(|| panic!("{c}"));
        assert!(path.starts_with("paquetes/demo/src/"), "{c}");
    }
}
