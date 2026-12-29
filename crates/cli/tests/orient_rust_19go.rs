//! T-RUST-19GO: `--orient` en Rust por nombre y por archivo (nombres
//! inventados): la relación trait→impl no cuenta al revés, implementar
//! cuenta como uso firme del trait, los tipos escritos con ruta cuentan,
//! la lista de usuarios no se corta en silencio y las consultas
//! calificadas Tipo::método / módulo::Tipo / crate::… resuelven.

mod common;
use common::*;
use serde_json::{json, Value};

fn workspace(name: &str, files: &[(&str, &str)]) -> Dir {
    let d = fixture(name);
    for (rel, text) in files {
        write(&d, rel, text);
    }
    let (code, _, err) = run(&d, &["--init"]);
    assert_eq!(code, 0, "{err}");
    d
}

const CARGO: (&str, &str) = (
    "Cargo.toml",
    "[package]\nname = \"fx19go\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
);

fn principal() -> Dir {
    workspace(
        "19go_principal",
        &[
            CARGO,
            (
                "src/lib.rs",
                "pub mod base_n;\npub mod impl_n;\npub mod uso_tunel;\npub mod uso_cerrojo;\n\
                 pub mod uso_ruta;\npub mod uso_simple;\npub mod uso_variante;\n\
                 pub mod privada { pub trait Cerrojo {} }\n",
            ),
            (
                "src/base_n.rs",
                "pub trait Marca { fn marca(&self); }\n",
            ),
            (
                "src/impl_n.rs",
                "pub trait TunelN { fn abrir(&self); }\n\
                 pub struct Molde { pub n: u8 }\n\
                 pub enum ModoN { DohN(u8), PlanoN }\n\
                 impl crate::base_n::Marca for Molde { fn marca(&self) {} }\n",
            ),
            (
                "src/uso_tunel.rs",
                "pub fn b(c: impl crate::impl_n::TunelN) { c.abrir() }\n",
            ),
            (
                "src/uso_cerrojo.rs",
                "use crate::privada;\npub struct Q19;\nimpl privada::Cerrojo for Q19 {}\n",
            ),
            (
                "src/uso_ruta.rs",
                "pub fn a(c: &crate::impl_n::Molde) -> u8 { c.n }\n",
            ),
            (
                "src/uso_simple.rs",
                "use crate::impl_n::{Molde, TunelN};\n\
                 pub fn e(c: &Molde, t: impl TunelN) -> u8 { t.abrir(); c.n }\n",
            ),
            (
                "src/uso_variante.rs",
                "pub fn d(x: u8) -> u8 { match x { crate::impl_n::ModoN::DohN(v) => v, _ => 0 } }\n",
            ),
        ],
    )
}

fn orient(d: &Dir, target: &str) -> Value {
    json(&d.0, &["--orient", target, "--no-twins"])
}

fn incoming_files(v: &Value) -> Vec<String> {
    v["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["file"].as_str().unwrap().to_owned())
        .collect()
}

fn uses_files(st: &Value, key: &str) -> Vec<String> {
    st[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["file"].as_str().unwrap().to_owned())
        .collect()
}

fn primer_objetivo(d: &Dir, target: &str) -> Value {
    let v = orient(d, target);
    v["symbol_targets"][0].clone()
}

#[test]
fn archivo_no_lista_al_trait_y_el_trait_si_al_impl() {
    let d = principal();
    let de_impl = orient(&d, "src/impl_n.rs");
    let inc = incoming_files(&de_impl);
    assert!(
        !inc.iter().any(|f| f == "src/base_n.rs"),
        "base_n.rs no debe figurar como usuario de impl_n.rs: {inc:?}"
    );
    assert!(inc.iter().any(|f| f == "src/uso_simple.rs"), "{inc:?}");
    let de_base = orient(&d, "src/base_n.rs");
    let inc = incoming_files(&de_base);
    assert!(
        inc.iter().any(|f| f == "src/impl_n.rs"),
        "impl_n.rs sí debe figurar como usuario de base_n.rs: {inc:?}"
    );
}

#[test]
fn implementar_cuenta_como_uso_firme_del_trait() {
    let d = principal();
    let st = primer_objetivo(&d, "Marca");
    let files = uses_files(&st, "uses");
    assert!(files.iter().any(|f| f == "src/impl_n.rs"), "Marca: {st}");
    let fila = st["uses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["file"] == "src/impl_n.rs")
        .unwrap();
    assert!(
        fila["why"].as_str().unwrap_or_default().contains("implements"),
        "el motivo debe decir que lo implementa: {fila}"
    );
    assert!(st["firm_users"].as_u64().unwrap_or(0) >= 1, "{st}");
    // Ruta escrita en la cabecera, impl vacío.
    let st = primer_objetivo(&d, "Cerrojo");
    let files = uses_files(&st, "uses");
    assert!(files.iter().any(|f| f == "src/uso_cerrojo.rs"), "Cerrojo: {st}");
}

#[test]
fn tipos_con_ruta_cuentan_como_uso() {
    let d = principal();
    let st = primer_objetivo(&d, "TunelN");
    let files = uses_files(&st, "uses");
    assert!(files.iter().any(|f| f == "src/uso_tunel.rs"), "TunelN: {st}");
    assert!(files.iter().any(|f| f == "src/uso_simple.rs"), "TunelN: {st}");
    // La variante escrita con su ruta usa al enum.
    let st = primer_objetivo(&d, "ModoN");
    let files = uses_files(&st, "uses");
    assert!(files.iter().any(|f| f == "src/uso_variante.rs"), "ModoN: {st}");
}

#[test]
fn consultas_calificadas_resuelven_como_archivo_simbolo() {
    let d = principal();
    for (calificada, por_archivo) in [
        ("Molde::marca", "src/impl_n.rs::marca"),
        ("impl_n::Molde", "src/impl_n.rs::Molde"),
        ("crate::impl_n::Molde::marca", "src/impl_n.rs::marca"),
        ("fx19go::impl_n::Molde", "src/impl_n.rs::Molde"),
        ("crate::base_n::Marca", "src/base_n.rs::Marca"),
    ] {
        let a = orient(&d, calificada)["symbol_targets"].clone();
        let b = orient(&d, por_archivo)["symbol_targets"].clone();
        assert_eq!(a, b, "{calificada} debe dar lo mismo que {por_archivo}");
        assert!(!a.as_array().unwrap().is_empty(), "{calificada}");
    }
    let (code, out, err) = run(&d, &["--orient", "Molde::inexistente19"]);
    assert_ne!(code, 0, "Tipo::inexistente debe dar error: {out} {err}");
    assert!(
        format!("{out}{err}").contains("did not resolve"),
        "tipo::inexistente debe dar el error de hoy: {out} {err}"
    );
}

#[test]
fn trait_tambien_usado_de_verdad_en_ambos_sentidos() {
    let d = workspace(
        "19go_ambos",
        &[
            CARGO,
            ("src/lib.rs", "pub mod base2;\npub mod impl2;\n"),
            (
                "src/base2.rs",
                "pub trait Marca2 { fn marca2(&self); }\n\
                 pub fn lee2(m: &crate::impl2::Molde2) -> u8 { m.n }\n",
            ),
            (
                "src/impl2.rs",
                "pub struct Molde2 { pub n: u8 }\n\
                 impl crate::base2::Marca2 for Molde2 { fn marca2(&self) {} }\n\
                 pub fn usa2(m: &dyn crate::base2::Marca2) { m.marca2() }\n",
            ),
        ],
    );
    let de_impl = orient(&d, "src/impl2.rs");
    assert!(
        incoming_files(&de_impl).iter().any(|f| f == "src/base2.rs"),
        "el uso real base2→impl2 se mantiene: {}",
        de_impl["incoming"]
    );
    let de_base = orient(&d, "src/base2.rs");
    assert!(
        incoming_files(&de_base).iter().any(|f| f == "src/impl2.rs"),
        "impl2 usa a base2: {}",
        de_base["incoming"]
    );
}

#[test]
fn ruta_ambigua_queda_dudosa_y_la_calificada_resuelve() {
    let d = workspace(
        "19go_ambigua",
        &[
            CARGO,
            (
                "src/lib.rs",
                "pub mod aa19;\npub mod bb19;\npub mod usoamb19;\n",
            ),
            ("src/aa19.rs", "pub struct Gemelo19 { pub n: u8 }\n"),
            ("src/bb19.rs", "pub struct Gemelo19 { pub n: u8 }\n"),
            (
                "src/usoamb19.rs",
                "pub fn u19(x: &Gemelo19) -> u8 { x.n }\n\
                 pub fn v19(y: &crate::aa19::Gemelo19) -> u8 { y.n }\n",
            ),
        ],
    );
    let v = orient(&d, "Gemelo19");
    let targets = v["symbol_targets"].as_array().unwrap();
    assert_eq!(targets.len(), 2, "{v}");
    assert!(
        targets.iter().any(|st| {
            uses_files(st, "ambiguous_uses")
                .iter()
                .any(|f| f == "src/usoamb19.rs")
        }),
        "el nombre pelado con dos definiciones queda dudoso: {targets:?}"
    );
    let de_aa = targets
        .iter()
        .find(|st| st["file"] == "src/aa19.rs")
        .unwrap();
    assert!(
        uses_files(de_aa, "uses").iter().any(|f| f == "src/usoamb19.rs"),
        "la ruta crate::aa19::Gemelo19 sí resuelve en firme: {de_aa}"
    );
    // Y la consulta calificada por módulo elige solo la de aa19.
    let cal = orient(&d, "aa19::Gemelo19");
    assert_eq!(cal["symbol_targets"].as_array().unwrap().len(), 1, "{cal}");
    assert_eq!(cal["symbol_targets"][0]["file"], "src/aa19.rs", "{cal}");
}

#[test]
fn viveza_igual_para_un_trait_solo_implementado() {
    let d = workspace(
        "19go_viveza",
        &[
            CARGO,
            ("src/lib.rs", "pub mod base3;\npub mod impl3;\n"),
            ("src/base3.rs", "pub trait Marca3 { fn marca3(&self); }\n"),
            (
                "src/impl3.rs",
                "pub struct Molde3 { pub n: u8 }\n\
                 impl crate::base3::Marca3 for Molde3 { fn marca3(&self) {} }\n",
            ),
        ],
    );
    let st = primer_objetivo(&d, "Marca3");
    assert_eq!(st["state"], "DEAD_CANDIDATE", "la viveza no cambia: {st}");
    assert!(
        uses_files(&st, "uses").iter().any(|f| f == "src/impl3.rs"),
        "implementar cuenta en --orient aunque no revive: {st}"
    );
}

#[test]
fn tipo_metodo_con_dos_tipos_del_mismo_nombre() {
    let d = workspace(
        "19go_dos_tipos",
        &[
            CARGO,
            ("src/lib.rs", "pub mod aa19;\npub mod bb19;\n"),
            (
                "src/aa19.rs",
                "pub struct Molde19 { pub n: u8 }\n\
                 impl Molde19 { pub fn marca19(&self) -> u8 { self.n } }\n",
            ),
            (
                "src/bb19.rs",
                "pub struct Molde19 { pub n: u8 }\n\
                 impl Molde19 { pub fn marca19(&self) -> u8 { self.n } }\n",
            ),
        ],
    );
    let v = orient(&d, "Molde19::marca19");
    let targets = v["symbol_targets"].as_array().unwrap();
    assert_eq!(targets.len(), 2, "calzan los dos: {v}");
    assert_eq!(v["candidates"].as_array().unwrap().len(), 2, "{v}");
}

#[test]
fn mas_de_48_usuarios_no_se_corta_en_silencio() {
    let mut files: Vec<(String, String)> = vec![
        (
            "src/lib.rs".to_owned(),
            std::iter::once("pub mod destino19;".to_owned())
                .chain((0..50).map(|i| format!("pub mod u{i:02};")))
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        (
            "src/destino19.rs".to_owned(),
            "pub struct Destino19 { pub n: u8 }\n".to_owned(),
        ),
    ];
    for i in 0..50 {
        files.push((
            format!("src/u{i:02}.rs"),
            format!(
                "pub fn f{i}(x: &crate::destino19::Destino19) -> u8 {{ x.n }}\n"
            ),
        ));
    }
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let mut todos: Vec<(&str, &str)> = vec![CARGO];
    todos.extend(refs);
    let d = workspace("19go_cincuenta", &todos);

    let v = orient(&d, "src/destino19.rs");
    assert_eq!(v["incoming"].as_array().unwrap().len(), 8, "{v}");
    assert_eq!(v["incoming_total"], 50, "{v}");
    let rest = v["incoming_rest"]
        .as_array()
        .unwrap_or_else(|| panic!("falta incoming_rest: {v}"));
    assert_eq!(rest.len(), 40, "{v}");
    let mostrados = incoming_files(&v);
    let shown: std::collections::BTreeSet<&str> =
        mostrados.iter().map(String::as_str).collect();
    assert!(
        rest.iter().all(|f| !shown.contains(f.as_str().unwrap())),
        "incoming_rest no repite incoming: {v}"
    );

    let (_, text, _) = run(&d, &["--orient", "src/destino19.rs", "--no-twins"]);
    let una = rest[0].as_str().unwrap();
    assert!(text.contains("+2 more"), "debe decir +2 more:\n{text}");
    assert!(
        text.lines().any(|l| l.trim() == una),
        "los de más van solo con la ruta ({una}):\n{text}"
    );

    // MCP (full) y --json coinciden en el campo nuevo.
    let por_mcp = mcp(
        &d.0,
        "mcview_orient",
        json!({"target": "src/destino19.rs", "full": true}),
    );
    assert_eq!(por_mcp["incoming_rest"], v["incoming_rest"], "MCP vs --json");
    assert_eq!(por_mcp["incoming"], v["incoming"], "MCP vs --json incoming");
}

#[test]
fn alfa_no_responde_sobre_beta_y_el_dueno_real_manda() {
    let d = workspace(
        "19go_alfa",
        &[
            CARGO,
            (
                "src/lib.rs",
                "pub mod par19;\npub mod def19;\npub mod implfuera19;\n",
            ),
            (
                "src/par19.rs",
                "pub struct Alfa19 { pub n: u8 }\n\
                 pub struct Beta19 { pub n: u8 }\n\
                 impl Alfa19 {\n    pub fn solo_beta(&self) -> u8 { self.n }\n}\n\
                 impl Beta19 {\n    pub fn solo_beta(&self) -> u8 { self.n }\n}\n\
                 pub fn libre19() -> u8 { 7 }\n\
                 pub trait MarcaPar19 { fn marca_par19(&self); }\n\
                 pub struct CosaPar19;\n\
                 impl MarcaPar19 for CosaPar19 { fn marca_par19(&self) {} }\n",
            ),
            (
                "src/def19.rs",
                "pub struct MoldeFuera19 { pub n: u8 }\n",
            ),
            (
                "src/implfuera19.rs",
                "impl crate::def19::MoldeFuera19 {\n    pub fn marcafuera19(&self) -> u8 { self.n }\n}\n",
            ),
        ],
    );
    // Dos tipos en el mismo archivo, un método homónimo en cada `impl`:
    // el dueño real (no el archivo) decide.
    let v = orient(&d, "Alfa19::solo_beta");
    let targets = v["symbol_targets"].as_array().unwrap();
    assert_eq!(targets.len(), 1, "{v}");
    assert_eq!(targets[0]["file"], "src/par19.rs", "{v}");
    assert_eq!(targets[0]["line"], 4, "el solo_beta de Alfa19: {v}");
    let v = orient(&d, "Beta19::solo_beta");
    let targets = v["symbol_targets"].as_array().unwrap();
    assert_eq!(targets.len(), 1, "{v}");
    assert_eq!(targets[0]["line"], 7, "el solo_beta de Beta19: {v}");
    // El `impl` puede vivir en otro archivo que el tipo.
    let v = orient(&d, "MoldeFuera19::marcafuera19");
    let targets = v["symbol_targets"].as_array().unwrap();
    assert_eq!(targets.len(), 1, "{v}");
    assert_eq!(targets[0]["file"], "src/implfuera19.rs", "{v}");
    // Por el trait responde su declaración, no el método del `impl`.
    let v = orient(&d, "MarcaPar19::marca_par19");
    let targets = v["symbol_targets"].as_array().unwrap();
    assert_eq!(targets.len(), 1, "{v}");
    assert_eq!(targets[0]["line"], 10, "la declaración en el trait: {v}");
    // Sin dueño conocido (función libre del mismo archivo) no resuelve.
    let (code, out, err) = run(&d, &["--orient", "Alfa19::libre19"]);
    assert_ne!(code, 0, "Alfa19::libre19 no tiene dueño: {out} {err}");
    // Caché (segunda lectura) y MCP dan lo mismo que la primera.
    let parse = |args: &[&str]| -> Value {
        let (code, out, err) = run(&d, args);
        assert_eq!(code, 0, "{err}");
        serde_json::from_slice(out.as_bytes()).unwrap()
    };
    let fria = parse(&["--orient", "Alfa19::solo_beta", "--json", "--no-twins"]);
    let tibia = parse(&["--orient", "Alfa19::solo_beta", "--json", "--no-twins"]);
    assert_eq!(fria, tibia);
    let por_mcp = mcp(
        &d.0,
        "mcview_orient",
        json!({"target": "Alfa19::solo_beta", "full": true}),
    );
    assert_eq!(por_mcp["symbol_targets"], tibia["symbol_targets"], "MCP vs caché");
}

#[test]
fn el_primer_segmento_es_crate_modulo_o_crate_real() {
    let d = principal();
    // Un primer segmento que no es `crate`, ni módulo del archivo, ni un
    // crate del workspace no resuelve, aunque el resto calce.
    let (code, out, err) = run(&d, &["--orient", "nada19::impl_n::Molde"]);
    assert_ne!(code, 0, "nada19 no existe: {out} {err}");
    assert!(
        format!("{out}{err}").contains("did not resolve"),
        "debe dar el error de hoy: {out} {err}"
    );
    // Con el crate real delante se puede omitir el módulo intermedio.
    for calificada in ["fx19go::Molde", "fx19go::Marca"] {
        let v = orient(&d, calificada);
        let targets = v["symbol_targets"].as_array().unwrap();
        assert_eq!(targets.len(), 1, "{calificada}: {v}");
    }
    let v = orient(&d, "fx19go::Molde");
    assert_eq!(v["symbol_targets"][0]["file"], "src/impl_n.rs", "{v}");
    let v = orient(&d, "fx19go::Marca");
    assert_eq!(v["symbol_targets"][0]["file"], "src/base_n.rs", "{v}");
    // Crate + módulo + dueño + método.
    let a = orient(&d, "fx19go::impl_n::Molde::marca")["symbol_targets"].clone();
    let b = orient(&d, "src/impl_n.rs::marca")["symbol_targets"].clone();
    assert_eq!(a, b, "fx19go::impl_n::Molde::marca == archivo::marca");
    // Si calzan varios dentro del crate, se listan todos.
    let d = workspace(
        "19go_crate_gemelos",
        &[
            CARGO,
            ("src/lib.rs", "pub mod aa19;\npub mod bb19;\n"),
            ("src/aa19.rs", "pub struct Gemelo19 { pub n: u8 }\n"),
            ("src/bb19.rs", "pub struct Gemelo19 { pub n: u8 }\n"),
        ],
    );
    let v = orient(&d, "fx19go::Gemelo19");
    let targets = v["symbol_targets"].as_array().unwrap();
    assert_eq!(targets.len(), 2, "calzan los dos del crate: {v}");
}

#[test]
fn crate_del_workspace_con_guion_y_directorio_distinto() {
    let d = fixture("19go_ws");
    write(
        &d,
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/algo19\"]\nresolver = \"2\"\n",
    );
    write(
        &d,
        "crates/algo19/Cargo.toml",
        "[package]\nname = \"algo-facts19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &d,
        "crates/algo19/src/lib.rs",
        "pub mod config19;\npub use config19::Config19;\n",
    );
    write(
        &d,
        "crates/algo19/src/config19.rs",
        "pub struct Config19 { pub n: u8 }\nimpl Config19 {\n    pub fn load19(&self) -> u8 { self.n }\n}\n",
    );
    write(
        &d,
        "mcview.toml",
        "[project]\nname = \"ws19\"\nroot = \".\"\nlanguage = \"rust\"\n\n[roots]\ndirs = [\"crates/algo19/src/lib.rs\"]\n",
    );
    // El nombre del paquete (en la forma escrita en Rust y con guion)
    // manda sobre el directorio `algo19`; el módulo `config19` se puede
    // omitir (reexportación en la raíz) solo dentro de ese crate.
    for calificada in [
        "algo_facts19::Config19::load19",
        "algo-facts19::config19::Config19::load19",
        "algo_facts19::config19::Config19",
    ] {
        let v = orient(&d, calificada);
        let targets = v["symbol_targets"].as_array().unwrap();
        assert_eq!(targets.len(), 1, "{calificada}: {v}");
        assert_eq!(
            targets[0]["file"], "crates/algo19/src/config19.rs",
            "{calificada}: {v}"
        );
    }
    let (code, out, err) = run(&d, &["--orient", "nada19::config19::Config19::load19"]);
    assert_ne!(code, 0, "nada19 no es un crate del workspace: {out} {err}");
}

#[test]
fn el_archivo_del_impl_depende_del_trait() {
    let d = principal();
    let de_impl = orient(&d, "src/impl_n.rs");
    let salidas: Vec<String> = de_impl["outgoing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["file"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        salidas.iter().any(|f| f == "src/base_n.rs"),
        "impl_n.rs implementa Marca: base_n.rs va en de qué depende: {salidas:?}"
    );
    let de_base = orient(&d, "src/base_n.rs");
    let salidas: Vec<String> = de_base["outgoing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["file"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        !salidas.iter().any(|f| f == "src/impl_n.rs"),
        "el trait no depende del impl: {salidas:?}"
    );
}

#[test]
fn lo_nuevo_da_igual_leyendo_del_cache() {
    let d = principal();
    let parse = |args: &[&str]| -> Value {
        let (code, out, err) = run(&d, args);
        assert_eq!(code, 0, "{err}");
        serde_json::from_slice(out.as_bytes()).unwrap()
    };
    // Primera corrida sin MCVIEW_EXTRACT_NO_CACHE: puebla el caché.
    let fria = parse(&["--orient", "Marca", "--json", "--no-twins"]);
    // Segunda: lee el derivado del caché empaquetado.
    let tibia = parse(&["--orient", "Marca", "--json", "--no-twins"]);
    assert_eq!(fria, tibia);
    let st = &tibia["symbol_targets"][0];
    assert!(
        uses_files(st, "uses").iter().any(|f| f == "src/impl_n.rs"),
        "desde el caché también cuenta implementar: {st}"
    );
}
