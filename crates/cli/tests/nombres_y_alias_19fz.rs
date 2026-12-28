//! T-RUST-19FZ: paquetes escritos con otro nombre (renombrados de
//! dependencia y `[lib] name`) y alias de `Result` seguidos hasta el
//! contenedor. Nombres inventados; un caso por punto del ticket.

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;

const BASE_REAL: &str = r#"pub fn comun19() -> i32 {
    1
}

pub struct Cosa19;

impl Cosa19 {
    pub fn fabrica19() -> Result<Self, String> {
        Ok(Self)
    }
    pub fn sostiene19(&self) -> i32 {
        1
    }
}
"#;

fn proyecto(name: &str, files: &[(&str, &str)]) -> Dir {
    let d = fixture(name);
    for (p, t) in files {
        write(&d.0, p, t);
    }
    let (code, out, err) = run(&d.0, &["--init"]);
    assert_eq!(code, 0, "--init: {out} {err}");
    d
}

fn llamada(dir: &Path, spec: &str, nombre: &str) -> Value {
    let v = json(dir, &["--calls", spec]);
    v["calls"]
        .as_array()
        .expect("calls")
        .iter()
        .find(|c| c["name"] == nombre)
        .unwrap_or_else(|| panic!("sin llamada {nombre} en {spec}: {v}"))
        .clone()
}

fn firme(dir: &Path, spec: &str, nombre: &str, destino: &str) {
    let c = llamada(dir, spec, nombre);
    assert_eq!(c["strong"], true, "{spec} {nombre}: {c}");
    assert_eq!(c["target_count"], 1, "{spec} {nombre}: {c}");
    let target = c["targets"][0].as_str().expect("target");
    assert!(
        target.starts_with(destino),
        "{spec} {nombre} -> {target}, se esperaba bajo {destino}"
    );
}

fn dudoso(dir: &Path, spec: &str, nombre: &str) {
    let c = llamada(dir, spec, nombre);
    assert_eq!(c["strong"], false, "{spec} {nombre}: {c}");
}

fn pkg(name: &str, extra: &str) -> String {
    format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{extra}")
}

/// A1: renombrado inline, de tabla, de dev/build/target; llamada
/// calificada, `use` y receptor por tipo.
#[test]
fn renombrado_inline_tabla_dev_build_y_target() {
    let llama_toml = r#"[package]
name = "llama19"
version = "0.1.0"
edition = "2021"

[dependencies]
base19 = { package = "base-real", path = "../base-real" }

[dev-dependencies]
base_dev19 = { package = "base-real", path = "../base-real" }

[build-dependencies]
base_bld19 = { package = "base-real", path = "../base-real" }

[target.'cfg(unix)'.dependencies]
base_tgt19 = { package = "base-real", path = "../base-real" }

[dependencies.base_tab19]
package = "base-real"
path = "../base-real"
"#;
    let llama_lib = r#"pub fn caso() -> i32 {
    base19::comun19()
}

pub fn caso_tab() -> i32 {
    base_tab19::comun19()
}

pub fn caso_dev() -> i32 {
    base_dev19::comun19()
}

pub fn caso_bld() -> i32 {
    base_bld19::comun19()
}

pub fn caso_tgt() -> i32 {
    base_tgt19::comun19()
}

pub fn caso_tipo() -> i32 {
    let r = base19::Cosa19::fabrica19().unwrap();
    r.sostiene19()
}
"#;
    let p = proyecto(
        "renombre-a",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"base-real\", \"llama19\"]\nresolver = \"2\"\n",
            ),
            (
                "crates/base-real/Cargo.toml",
                &pkg("base-real", ""),
            ),
            ("crates/base-real/src/lib.rs", BASE_REAL),
            ("crates/llama19/Cargo.toml", llama_toml),
            ("crates/llama19/src/lib.rs", llama_lib),
            (
                "crates/llama19/src/importa19.rs",
                "use base19::Cosa19;\n\npub fn caso_imp() -> i32 {\n    let r = Cosa19::fabrica19().unwrap();\n    r.sostiene19()\n}\n",
            ),
        ],
    );
    // `importa19.rs` no cuelga del arbol de modulos a proposito: la
    // resolucion por archivo usa su propio `use`.
    for caso in ["caso", "caso_tab", "caso_dev", "caso_tgt"] {
        firme(
            &p.0,
            &format!("crates/llama19/src/lib.rs:{caso}"),
            "comun19",
            "crates/base-real/src/lib.rs",
        );
    }
    // Devolución 1 (F3): un `[build-dependencies]` no vale en `src/`
    // (antes afirmaba desde aquí). `caso_dev` sí sigue firme: en
    // `src/` el nombre no está en `[dependencies]` y dev no choca.
    dudoso(
        &p.0,
        "crates/llama19/src/lib.rs:caso_bld",
        "comun19",
    );
    firme(
        &p.0,
        "crates/llama19/src/lib.rs:caso_tipo",
        "sostiene19",
        "crates/base-real/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama19/src/importa19.rs:caso_imp",
        "sostiene19",
        "crates/base-real/src/lib.rs",
    );
}

/// A2: renombrado heredado del workspace (punteado e inline), con la
/// definicion en `[workspace.dependencies]` inline y en tabla.
#[test]
fn renombrado_heredado_del_workspace() {
    let raiz = r#"[workspace]
members = ["base-real", "llama19", "llama2-19"]
resolver = "2"

[workspace.dependencies]
base19 = { package = "base-real", path = "crates/base-real" }

[workspace.dependencies.basetab19]
package = "base-real"
path = "crates/base-real"
"#;
    let p = proyecto(
        "renombre-b",
        &[
            ("Cargo.toml", raiz),
            ("crates/base-real/Cargo.toml", &pkg("base-real", "")),
            ("crates/base-real/src/lib.rs", BASE_REAL),
            (
                "crates/llama19/Cargo.toml",
                "[package]\nname = \"llama19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbase19.workspace = true\n",
            ),
            (
                "crates/llama19/src/lib.rs",
                "pub fn caso() -> i32 {\n    base19::comun19()\n}\n",
            ),
            (
                "crates/llama2-19/Cargo.toml",
                "[package]\nname = \"llama2-19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbase19 = { workspace = true }\nbasetab19.workspace = true\n",
            ),
            (
                "crates/llama2-19/src/lib.rs",
                "pub fn caso() -> i32 {\n    base19::comun19()\n}\n\npub fn caso_tab() -> i32 {\n    basetab19::comun19()\n}\n",
            ),
        ],
    );
    firme(
        &p.0,
        "crates/llama19/src/lib.rs:caso",
        "comun19",
        "crates/base-real/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama2-19/src/lib.rs:caso",
        "comun19",
        "crates/base-real/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama2-19/src/lib.rs:caso_tab",
        "comun19",
        "crates/base-real/src/lib.rs",
    );
}

/// A3: `[lib] name` de un paquete miembro.
#[test]
fn nombre_lib_de_un_paquete_miembro() {
    let p = proyecto(
        "apodo-c",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"apodo-dir\", \"llama19\"]\nresolver = \"2\"\n",
            ),
            (
                "crates/apodo-dir/Cargo.toml",
                &pkg("apodo-dir", "\n[lib]\nname = \"apodo19\"\n"),
            ),
            ("crates/apodo-dir/src/lib.rs", BASE_REAL),
            (
                "crates/llama19/Cargo.toml",
                "[package]\nname = \"llama19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\napodo-dir = { path = \"../apodo-dir\" }\n",
            ),
            (
                "crates/llama19/src/lib.rs",
                "pub fn caso() -> i32 {\n    apodo19::comun19()\n}\n\npub fn caso_tipo() -> i32 {\n    let r = apodo19::Cosa19::fabrica19().unwrap();\n    r.sostiene19()\n}\n",
            ),
        ],
    );
    firme(
        &p.0,
        "crates/llama19/src/lib.rs:caso",
        "comun19",
        "crates/apodo-dir/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama19/src/lib.rs:caso_tipo",
        "sostiene19",
        "crates/apodo-dir/src/lib.rs",
    );
}

/// A4 (negativos): dos `[lib] name` iguales no traducen; el nombre de
/// carpeta de otro paquete gana sobre un `[lib] name` ajeno.
#[test]
fn lib_en_colision_no_traduce() {
    let p = proyecto(
        "apodo-d",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"alfa19\", \"beta19\", \"beta-dir\", \"llama19\"]\nresolver = \"2\"\n",
            ),
            (
                "crates/alfa19/Cargo.toml",
                &pkg("alfa19", "\n[lib]\nname = \"apodo19\"\n"),
            ),
            (
                "crates/alfa19/src/lib.rs",
                "pub fn comun19() -> i32 {\n    1\n}\n",
            ),
            (
                "crates/beta19/Cargo.toml",
                &pkg("beta19", "\n[lib]\nname = \"apodo19\"\n"),
            ),
            (
                "crates/beta19/src/lib.rs",
                "pub fn comun19() -> i32 {\n    2\n}\n",
            ),
            (
                "crates/beta-dir/Cargo.toml",
                &pkg("beta-dir", ""),
            ),
            (
                "crates/beta-dir/src/lib.rs",
                "pub fn comun19() -> i32 {\n    3\n}\n",
            ),
            (
                "crates/llama19/Cargo.toml",
                "[package]\nname = \"llama19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nalfa19 = { path = \"../alfa19\" }\nbeta19 = { path = \"../beta19\" }\nbeta-dir = { path = \"../beta-dir\" }\n",
            ),
            (
                "crates/llama19/src/lib.rs",
                "pub fn caso_apodo() -> i32 {\n    apodo19::comun19()\n}\n\npub fn caso_carpeta() -> i32 {\n    beta_dir::comun19()\n}\n",
            ),
        ],
    );
    // apodo19 lo declaran dos paquetes: no hay traduccion firme.
    dudoso(
        &p.0,
        "crates/llama19/src/lib.rs:caso_apodo",
        "comun19",
    );
    // beta_dir es la carpeta de beta-dir (y alfa19 declara ese mismo
    // nombre como [lib]): manda la carpeta.
    firme(
        &p.0,
        "crates/llama19/src/lib.rs:caso_carpeta",
        "comun19",
        "crates/beta-dir/src/lib.rs",
    );
}

/// A5 (negativo): renombrado a un paquete de fuera sigue externo.
#[test]
fn renombrado_externo_sigue_externo() {
    let p = proyecto(
        "externo-e",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"base-real\", \"llama19\"]\nresolver = \"2\"\n",
            ),
            ("crates/base-real/Cargo.toml", &pkg("base-real", "")),
            ("crates/base-real/src/lib.rs", BASE_REAL),
            (
                "crates/llama19/Cargo.toml",
                "[package]\nname = \"llama19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nfuera19 = { package = \"noexiste19\", version = \"1.0\" }\n",
            ),
            (
                "crates/llama19/src/lib.rs",
                "pub fn caso() -> i32 {\n    fuera19::comun19()\n}\n",
            ),
        ],
    );
    dudoso(&p.0, "crates/llama19/src/lib.rs:caso", "comun19");
    let users = firm_users(&p.0, "crates/base-real/src/lib.rs");
    assert!(
        !users.iter().any(|u| u == "crates/llama19/src/lib.rs"),
        "el homonimo del repo no gana usuario firme: {users:?}"
    );
}

/// A6: dos paquetes renombran igual a paquetes distintos; cada
/// renombrado vale solo para quien lo declara.
#[test]
fn dos_paquetes_renombran_igual_a_distintos() {
    let p = proyecto(
        "renombre-f",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"pa19\", \"pb19\", \"llama-a19\", \"llama-b19\"]\nresolver = \"2\"\n",
            ),
            ("crates/pa19/Cargo.toml", &pkg("pa19", "")),
            (
                "crates/pa19/src/lib.rs",
                "pub fn comun19() -> i32 {\n    1\n}\n",
            ),
            ("crates/pb19/Cargo.toml", &pkg("pb19", "")),
            (
                "crates/pb19/src/lib.rs",
                "pub fn comun19() -> i32 {\n    2\n}\n",
            ),
            (
                "crates/llama-a19/Cargo.toml",
                "[package]\nname = \"llama-a19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbase19 = { package = \"pa19\", path = \"../pa19\" }\n",
            ),
            (
                "crates/llama-a19/src/lib.rs",
                "pub fn caso() -> i32 {\n    base19::comun19()\n}\n",
            ),
            (
                "crates/llama-b19/Cargo.toml",
                "[package]\nname = \"llama-b19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbase19 = { package = \"pb19\", path = \"../pb19\" }\n",
            ),
            (
                "crates/llama-b19/src/lib.rs",
                "pub fn caso() -> i32 {\n    base19::comun19()\n}\n",
            ),
        ],
    );
    firme(
        &p.0,
        "crates/llama-a19/src/lib.rs:caso",
        "comun19",
        "crates/pa19/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama-b19/src/lib.rs:caso",
        "comun19",
        "crates/pb19/src/lib.rs",
    );
}

/// A7 (negativo): un modulo propio con el nombre del renombrado gana,
/// directo en la raiz y via `use crate::…`.
#[test]
fn el_modulo_propio_gana_al_renombrado() {
    let p = proyecto(
        "modpropio-g",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"base-real\", \"llama19\"]\nresolver = \"2\"\n",
            ),
            ("crates/base-real/Cargo.toml", &pkg("base-real", "")),
            ("crates/base-real/src/lib.rs", BASE_REAL),
            (
                "crates/llama19/Cargo.toml",
                "[package]\nname = \"llama19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbase19 = { package = \"base-real\", path = \"../base-real\" }\n",
            ),
            (
                "crates/llama19/src/lib.rs",
                "pub mod base19;\npub mod usa19;\n\npub fn caso() -> i32 {\n    base19::comun19()\n}\n",
            ),
            (
                "crates/llama19/src/base19.rs",
                "pub fn comun19() -> i32 {\n    99\n}\n",
            ),
            (
                "crates/llama19/src/usa19.rs",
                "use crate::base19;\n\npub fn caso_usa() -> i32 {\n    base19::comun19()\n}\n",
            ),
        ],
    );
    firme(
        &p.0,
        "crates/llama19/src/lib.rs:caso",
        "comun19",
        "crates/llama19/src/base19.rs",
    );
    firme(
        &p.0,
        "crates/llama19/src/usa19.rs:caso_usa",
        "comun19",
        "crates/llama19/src/base19.rs",
    );
}

/// A8: el renombrado vale en reexportaciones y en comodines.
#[test]
fn renombrado_en_reexporte_y_comodin() {
    let homonimo = r#"pub struct Cosa19;

impl Cosa19 {
    pub fn fabrica19() -> Result<Self, String> {
        Ok(Self)
    }
    pub fn sostiene19(&self) -> i32 {
        55
    }
}
"#;
    let p = proyecto(
        "reexpo-h",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"base-real\", \"fachada19\", \"llama19\"]\nresolver = \"2\"\n",
            ),
            ("crates/base-real/Cargo.toml", &pkg("base-real", "")),
            ("crates/base-real/src/lib.rs", BASE_REAL),
            (
                "crates/fachada19/Cargo.toml",
                "[package]\nname = \"fachada19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbase19 = { package = \"base-real\", path = \"../base-real\" }\n",
            ),
            (
                "crates/fachada19/src/lib.rs",
                "pub use base19::Cosa19;\npub use base19::comun19;\n",
            ),
            (
                "crates/llama19/Cargo.toml",
                "[package]\nname = \"llama19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nfachada19 = { path = \"../fachada19\" }\nbase19 = { package = \"base-real\", path = \"../base-real\" }\n",
            ),
            (
                "crates/llama19/src/lib.rs",
                "pub mod hom19;\npub mod via_fachada19;\npub mod via_globo19;\n",
            ),
            ("crates/llama19/src/hom19.rs", homonimo),
            (
                "crates/llama19/src/via_fachada19.rs",
                "pub fn caso() -> i32 {\n    fachada19::comun19()\n}\n\npub fn caso_tipo() -> i32 {\n    let r = fachada19::Cosa19::fabrica19().unwrap();\n    r.sostiene19()\n}\n",
            ),
            (
                "crates/llama19/src/via_globo19.rs",
                "use base19::*;\n\npub fn caso_globo() -> i32 {\n    let r = Cosa19::fabrica19().unwrap();\n    r.sostiene19()\n}\n",
            ),
        ],
    );
    firme(
        &p.0,
        "crates/llama19/src/via_fachada19.rs:caso",
        "comun19",
        "crates/base-real/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama19/src/via_fachada19.rs:caso_tipo",
        "sostiene19",
        "crates/base-real/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama19/src/via_globo19.rs:caso_globo",
        "sostiene19",
        "crates/base-real/src/lib.rs",
    );
}

/// B1: alias de `Result` en el mismo archivo: generico, concreto,
/// argumento en otra posicion, lista de `T` y alias de alias.
#[test]
fn alias_result_en_el_mismo_archivo() {
    let lib = r#"pub struct Error19;

pub type Res19<T> = std::result::Result<T, Error19>;
pub type Fija19<E> = Result<CosaFija19, E>;
pub type Lista19<T> = Result<Vec<T>, Error19>;
pub type Mixta19<T> = Result<CosaMixta19, T>;
pub type Doble19<T> = Res19<T>;

pub struct Cosa19;

impl Cosa19 {
    pub fn fabrica19() -> Res19<Self> {
        Ok(Self)
    }
    pub fn fabrica_doble19() -> Doble19<Self> {
        Ok(Self)
    }
    pub fn sostiene19(&self) -> i32 {
        1
    }
}

pub struct CosaFija19;

impl CosaFija19 {
    pub fn fabrica19() -> Fija19<Error19> {
        Ok(Self)
    }
    pub fn sostiene19(&self) -> i32 {
        2
    }
}

pub struct CosaMixta19;

impl CosaMixta19 {
    pub fn fabrica19() -> Mixta19<Error19> {
        Ok(Self)
    }
    pub fn sostiene19(&self) -> i32 {
        3
    }
}

pub struct CosaLista19;

impl CosaLista19 {
    pub fn fabrica19() -> Lista19<Self> {
        Ok(vec![Self])
    }
    pub fn sostiene19(&self) -> i32 {
        4
    }
}

pub fn caso_res() -> Res19<i32> {
    let c = Cosa19::fabrica19()?;
    Ok(c.sostiene19())
}

pub fn caso_doble() -> Doble19<i32> {
    let c = Cosa19::fabrica_doble19()?;
    Ok(c.sostiene19())
}

pub fn caso_fija() -> Fija19<i32> {
    let c = CosaFija19::fabrica19()?;
    Ok(c.sostiene19())
}

pub fn caso_mixta() -> Mixta19<i32> {
    let c = CosaMixta19::fabrica19()?;
    Ok(c.sostiene19())
}

pub fn caso_lista() -> Lista19<i32> {
    let v = CosaLista19::fabrica19()?;
    for x in v {
        return Ok(x.sostiene19());
    }
    Ok(0)
}
"#;
    let p = proyecto(
        "alias-i",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"uno19\"]\nresolver = \"2\"\n",
            ),
            ("crates/uno19/Cargo.toml", &pkg("uno19", "")),
            ("crates/uno19/src/lib.rs", lib),
        ],
    );
    for caso in ["caso_res", "caso_doble", "caso_fija", "caso_mixta"] {
        firme(
            &p.0,
            &format!("crates/uno19/src/lib.rs:{caso}"),
            "sostiene19",
            "crates/uno19/src/lib.rs",
        );
    }
    firme(
        &p.0,
        "crates/uno19/src/lib.rs:caso_lista",
        "sostiene19",
        "crates/uno19/src/lib.rs",
    );
    // Cada caso apunta al sostiene de su propio tipo, no a otro.
    let destino = |caso: &str| -> String {
        llamada(&p.0, &format!("crates/uno19/src/lib.rs:{caso}"), "sostiene19")
            ["targets"][0]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_ne!(destino("caso_res"), destino("caso_fija"));
    assert_ne!(destino("caso_res"), destino("caso_lista"));
    assert_ne!(destino("caso_fija"), destino("caso_mixta"));
}

/// B2: alias de otro paquete (concreto importado y generico con
/// nombre propio) y de otro archivo del mismo paquete.
#[test]
fn alias_de_otro_paquete_y_de_otro_archivo() {
    let origen_lib = r#"pub struct ErrorOrig19;

pub type ResOrig19<T> = Result<T, ErrorOrig19>;
pub type MiResOrig19 = Result<CosaOrig19, ErrorOrig19>;

pub struct CosaOrig19;

impl CosaOrig19 {
    pub fn fabrica_res19() -> ResOrig19<Self> {
        Ok(Self)
    }
    pub fn fabrica_mi19() -> MiResOrig19 {
        Ok(Self)
    }
    pub fn sostiene19(&self) -> i32 {
        7
    }
}
"#;
    let llama_lib = r#"use origen19::ResOrig19;

pub fn fabrica_local19() -> origen19::MiResOrig19 {
    origen19::CosaOrig19::fabrica_mi19()
}

pub fn fabrica_gen19() -> ResOrig19<origen19::CosaOrig19> {
    origen19::CosaOrig19::fabrica_res19()
}

pub fn caso_res() -> Result<i32, String> {
    let c = origen19::CosaOrig19::fabrica_res19()?;
    Ok(c.sostiene19())
}

pub fn caso_mi() -> Result<i32, String> {
    let c = fabrica_local19()?;
    Ok(c.sostiene19())
}

pub fn caso_gen() -> Result<i32, String> {
    let c = fabrica_gen19()?;
    Ok(c.sostiene19())
}
"#;
    let p = proyecto(
        "alias-j",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"origen19\", \"llama19\", \"uno19\"]\nresolver = \"2\"\n",
            ),
            ("crates/origen19/Cargo.toml", &pkg("origen19", "")),
            ("crates/origen19/src/lib.rs", origen_lib),
            (
                "crates/llama19/Cargo.toml",
                "[package]\nname = \"llama19\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\norigen19 = { path = \"../origen19\" }\n",
            ),
            ("crates/llama19/src/lib.rs", llama_lib),
            ("crates/uno19/Cargo.toml", &pkg("uno19", "")),
            (
                "crates/uno19/src/lib.rs",
                "pub mod defs19;\npub mod usa19;\n",
            ),
            (
                "crates/uno19/src/defs19.rs",
                "pub struct ErrorDefs19;\n\npub type ResDefs19<T> = Result<T, ErrorDefs19>;\npub type MiDefs19 = Result<CosaDefs19, ErrorDefs19>;\n\npub struct CosaDefs19;\n\nimpl CosaDefs19 {\n    pub fn fabrica19() -> ResDefs19<Self> {\n        Ok(Self)\n    }\n    pub fn fabrica_mi19() -> MiDefs19 {\n        Ok(Self)\n    }\n    pub fn sostiene19(&self) -> i32 {\n        8\n    }\n}\n",
            ),
            (
                "crates/uno19/src/usa19.rs",
                "use crate::defs19::{MiDefs19, ResDefs19};\n\npub fn fabrica_usa19() -> MiDefs19 {\n    crate::defs19::CosaDefs19::fabrica_mi19()\n}\n\npub fn fabrica_gen_usa19() -> ResDefs19<crate::defs19::CosaDefs19> {\n    crate::defs19::CosaDefs19::fabrica19()\n}\n\npub fn caso_usa() -> Result<i32, String> {\n    let c = fabrica_usa19()?;\n    Ok(c.sostiene19())\n}\n\npub fn caso_gen_usa() -> Result<i32, String> {\n    let c = fabrica_gen_usa19()?;\n    Ok(c.sostiene19())\n}\n\npub fn caso_directo() -> Result<i32, String> {\n    let c = crate::defs19::CosaDefs19::fabrica19()?;\n    Ok(c.sostiene19())\n}\n",
            ),
        ],
    );
    for caso in ["caso_res", "caso_mi", "caso_gen"] {
        firme(
            &p.0,
            &format!("crates/llama19/src/lib.rs:{caso}"),
            "sostiene19",
            "crates/origen19/src/lib.rs",
        );
    }
    for caso in ["caso_usa", "caso_gen_usa", "caso_directo"] {
        firme(
            &p.0,
            &format!("crates/uno19/src/usa19.rs:{caso}"),
            "sostiene19",
            "crates/uno19/src/defs19.rs",
        );
    }
}

/// B3 (negativos): un `struct Result` propio no es contenedor; un
/// ciclo de alias termina sin afirmar; un alias ambiguo entre dos
/// comodines no afirma un solo tipo.
#[test]
fn alias_negativos_struct_ciclo_y_cfg() {
    let lib = r#"pub struct CosaS19;

impl CosaS19 {
    pub fn sostiene19(&self) -> i32 {
        1
    }
}

pub struct Result<T> {
    pub valor: T,
}

impl<T> Result<T> {
    pub fn nuevo19(v: T) -> Self {
        Self { valor: v }
    }
    pub fn sostiene19(&self) -> i32 {
        42
    }
}

pub fn fabrica_s19() -> Result<CosaS19> {
    Result::nuevo19(CosaS19)
}

pub fn caso_s19() -> i32 {
    let r = fabrica_s19();
    r.sostiene19()
}

pub type CicloA19 = CicloB19;
pub type CicloB19 = CicloA19;

pub fn fabrica_c19() -> CicloA19 {
    loop {}
}

pub fn caso_c19() -> i32 {
    let c = fabrica_c19();
    c.sostiene19()
}

#[cfg(feature = "uno19")]
pub type MiCfg19 = Vec<CosaS19>;
#[cfg(not(feature = "uno19"))]
pub type MiCfg19 = Vec<CosaCfg19>;

pub struct CosaCfg19;

impl CosaCfg19 {
    pub fn sostiene19(&self) -> i32 {
        3
    }
}

pub fn fabrica_cfg19() -> MiCfg19 {
    loop {}
}

pub fn caso_cfg19() -> i32 {
    let c = fabrica_cfg19();
    c.sostiene19()
}
"#;
    let lib = format!("pub mod a19;\npub mod b19;\npub mod usa_amb19;\n{lib}");
    let p = proyecto(
        "alias-k",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"uno19\"]\nresolver = \"2\"\n",
            ),
            ("crates/uno19/Cargo.toml", &pkg("uno19", "")),
            ("crates/uno19/src/lib.rs", &lib),
            (
                "crates/uno19/src/a19.rs",
                "pub struct CosaAmbA19;\n\nimpl CosaAmbA19 {\n    pub fn sostiene19(&self) -> i32 {\n        11\n    }\n}\n\npub type ResAmb19<T> = Result<CosaAmbA19, T>;\n",
            ),
            (
                "crates/uno19/src/b19.rs",
                "pub struct CosaAmbB19;\n\nimpl CosaAmbB19 {\n    pub fn sostiene19(&self) -> i32 {\n        12\n    }\n}\n\npub type ResAmb19<T> = Result<CosaAmbB19, T>;\n",
            ),
            (
                "crates/uno19/src/usa_amb19.rs",
                "use super::a19::*;\nuse super::b19::*;\n\npub fn fabrica_amb19() -> ResAmb19<String> {\n    loop {}\n}\n\npub fn caso_amb19() -> i32 {\n    let c = fabrica_amb19()?;\n    c.sostiene19()\n}\n",
            ),
        ],
    );
    // El receptor es el struct Result propio: su sostiene, no el de
    // CosaS19 (que iria si Result se leyera como contenedor).
    let linea_result = lib
        .lines()
        .position(|l| l.contains("pub fn sostiene19"))
        .unwrap();
    let _ = linea_result;
    let primera = lib
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains("pub fn sostiene19"))
        .nth(1)
        .map(|(i, _)| i + 1)
        .unwrap();
    let c = llamada(&p.0, "crates/uno19/src/lib.rs:caso_s19", "sostiene19");
    assert_eq!(c["strong"], true, "caso_s19: {c}");
    assert_eq!(
        c["targets"][0].as_str().unwrap(),
        format!("crates/uno19/src/lib.rs:{primera}:sostiene19"),
        "caso_s19 -> {c}"
    );
    dudoso(&p.0, "crates/uno19/src/lib.rs:caso_c19", "sostiene19");
    // Dos definiciones bajo `cfg` en el mismo modulo: termina (el
    // sitio existe); su resolucion queda como hoy.
    let _c = llamada(&p.0, "crates/uno19/src/lib.rs:caso_cfg19", "sostiene19");
    // Alias ambiguo entre dos comodin: no afirma un solo tipo.
    dudoso(&p.0, "crates/uno19/src/usa_amb19.rs:caso_amb19", "sostiene19");
}

/// Devolución 1, F1: el alias de la raíz no gana a un `use crate::…::*`
/// del módulo que lo usa; sin expansión, el uso queda dudoso.
#[test]
fn f1_alias_raiz_no_gana_a_comodin() {
    let lib = r#"pub struct CosaRaiz2fz;
impl CosaRaiz2fz { pub fn sostiene2fz(&self) -> i32 { 33 } }
pub struct CosaGlob2fz;
impl CosaGlob2fz { pub fn sostiene2fz(&self) -> i32 { 11 } }
pub type ResGlob2fz<T> = Result<CosaRaiz2fz, T>;
pub mod glob2fz {
    pub type ResGlob2fz<T> = Result<crate::CosaGlob2fz, T>;
}
pub mod usa_glob2fz {
    use crate::glob2fz::*;
    pub fn fabrica_glob2fz() -> ResGlob2fz<String> { loop {} }
    pub fn caso_glob2fz() -> i32 {
        let c = fabrica_glob2fz().unwrap();
        c.sostiene2fz()
    }
}
"#;
    let p = proyecto(
        "alias-f1-2fz",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"uno2fz\"]\nresolver = \"2\"\n",
            ),
            ("crates/uno2fz/Cargo.toml", &pkg("uno2fz", "")),
            ("crates/uno2fz/src/lib.rs", lib),
        ],
    );
    dudoso(
        &p.0,
        "crates/uno2fz/src/lib.rs:caso_glob2fz",
        "sostiene2fz",
    );
}

/// Devolución 1, F4 (+e01): sin `use` ni ruta escrita válida, el alias
/// del hermano no se encuentra (ni pelado ni `hermano::Alias`); con
/// `super::` sí, como en Rust.
#[test]
fn f4_alias_hermano_solo_por_ruta_valida() {
    let lib = r#"pub struct CosaAlfa2fz;
impl CosaAlfa2fz { pub fn sostiene2fz(&self) -> i32 { 11 } }
pub struct CosaBeta2fz;
impl CosaBeta2fz { pub fn sostiene2fz(&self) -> i32 { 22 } }
pub mod alfa2fz {
    pub type ResHerm2fz<T> = Result<crate::CosaAlfa2fz, T>;
}
pub mod beta2fz {
    pub fn fabrica_beta2fz() -> ResHerm2fz<String> { loop {} }
    pub fn caso_beta2fz() -> i32 {
        let c = fabrica_beta2fz().unwrap();
        c.sostiene2fz()
    }
}
pub mod gam2fz {
    pub fn fabrica_gam2fz() -> alfa2fz::ResHerm2fz<String> { loop {} }
    pub fn caso_gam2fz() -> i32 {
        let c = fabrica_gam2fz().unwrap();
        c.sostiene2fz()
    }
}
pub mod delta2fz {
    pub fn fabrica_delta2fz() -> super::alfa2fz::ResHerm2fz<String> { loop {} }
    pub fn caso_delta2fz() -> i32 {
        let c = fabrica_delta2fz().unwrap();
        c.sostiene2fz()
    }
}
"#;
    let p = proyecto(
        "alias-f4-2fz",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"uno2fz\"]\nresolver = \"2\"\n",
            ),
            ("crates/uno2fz/Cargo.toml", &pkg("uno2fz", "")),
            ("crates/uno2fz/src/lib.rs", lib),
        ],
    );
    dudoso(&p.0, "crates/uno2fz/src/lib.rs:caso_beta2fz", "sostiene2fz");
    dudoso(&p.0, "crates/uno2fz/src/lib.rs:caso_gam2fz", "sostiene2fz");
    // Control: `super::alfa2fz::…` sí llega al alias del hermano.
    let primera = lib
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("pub fn sostiene2fz"))
        .map(|(i, _)| i + 1)
        .unwrap();
    let c = llamada(&p.0, "crates/uno2fz/src/lib.rs:caso_delta2fz", "sostiene2fz");
    assert_eq!(c["strong"], true, "caso_delta2fz: {c}");
    assert_eq!(
        c["targets"][0].as_str().unwrap(),
        format!("crates/uno2fz/src/lib.rs:{primera}:sostiene2fz"),
        "caso_delta2fz -> {c}"
    );
}

/// Devolución 1, F2: en el paquete raíz el tipo concreto pelado de la
/// derecha no se sustituye por el argumento; manda el concreto.
#[test]
fn f2_concreto_pelado_no_es_parametro() {
    let lib = r#"pub mod usa2fz;
pub struct CosaReal2fz;
impl CosaReal2fz { pub fn sostiene2fz(&self) -> i32 { 11 } }
pub struct CosaArg2fz;
impl CosaArg2fz { pub fn sostiene2fz(&self) -> i32 { 22 } }
pub type ResReal2fz<T> = Result<Vec<CosaReal2fz>, T>;
"#;
    let usa = r#"use crate::{CosaArg2fz, ResReal2fz};
pub fn fabrica_real2fz() -> ResReal2fz<CosaArg2fz> { loop {} }
pub fn caso_real2fz() -> i32 {
    let v = fabrica_real2fz().unwrap();
    for x in v { return x.sostiene2fz(); }
    0
}
"#;
    let p = proyecto(
        "alias-f2-2fz",
        &[
            ("Cargo.toml", &pkg("uno2fzr", "")),
            ("src/lib.rs", lib),
            ("src/usa2fz.rs", usa),
        ],
    );
    let primera = lib
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("pub fn sostiene2fz"))
        .map(|(i, _)| i + 1)
        .unwrap();
    let c = llamada(&p.0, "src/usa2fz.rs:caso_real2fz", "sostiene2fz");
    assert_eq!(c["strong"], true, "caso_real2fz: {c}");
    assert_eq!(
        c["targets"][0].as_str().unwrap(),
        format!("src/lib.rs:{primera}:sostiene2fz"),
        "caso_real2fz -> {c} (debe ser CosaReal2fz, no el argumento)"
    );
}

/// Devolución 1, F3: el renombrado vale según la sección que mira el
/// archivo (`src` normal, tests/ejemplos dev, `build.rs` build); en
/// `src`, dev solo si el nombre no está en `[dependencies]`; si
/// `[target.…]` da dos paquetes para el mismo nombre, no se traduce.
#[test]
fn f3_renombrado_segun_seccion_y_archivo() {
    let llama_toml = r#"[package]
name = "llama2fz"
version = "0.1.0"
edition = "2021"

[dependencies]
base2fz = { package = "pa2fz", path = "../pa2fz" }

[dev-dependencies]
base2fz = { package = "pb2fz", path = "../pb2fz" }
base_dev2fz = { package = "pb2fz", path = "../pb2fz" }

[build-dependencies]
base_bld2fz = { package = "pb2fz", path = "../pb2fz" }
"#;
    let llama_lib = r#"pub fn caso_src2fz() -> i32 { base2fz::comun2fz() }

pub fn caso_src_bld2fz() -> i32 { base_bld2fz::comun2fz() }

#[cfg(test)]
pub mod pruebas2fz {
    pub fn caso_prueba_src2fz() -> i32 { base_dev2fz::comun2fz() }
}
"#;
    let p = proyecto(
        "renombre-f3-2fz",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"pa2fz\", \"pb2fz\", \"llama2fz\"]\nresolver = \"2\"\n",
            ),
            ("crates/pa2fz/Cargo.toml", &pkg("pa2fz", "")),
            (
                "crates/pa2fz/src/lib.rs",
                "pub fn comun2fz() -> i32 {\n    1\n}\n",
            ),
            ("crates/pb2fz/Cargo.toml", &pkg("pb2fz", "")),
            (
                "crates/pb2fz/src/lib.rs",
                "pub fn comun2fz() -> i32 {\n    2\n}\n",
            ),
            ("crates/llama2fz/Cargo.toml", llama_toml),
            ("crates/llama2fz/src/lib.rs", llama_lib),
            (
                "crates/llama2fz/tests/it2fz.rs",
                "pub fn caso_test2fz() -> i32 { base2fz::comun2fz() }\n",
            ),
            (
                "crates/llama2fz/examples/ej2fz.rs",
                "pub fn caso_ej2fz() -> i32 { base2fz::comun2fz() }\n",
            ),
            (
                "crates/llama2fz/build.rs",
                "pub fn caso_build2fz() -> i32 { base_bld2fz::comun2fz() }\n",
            ),
        ],
    );
    firme(
        &p.0,
        "crates/llama2fz/src/lib.rs:caso_src2fz",
        "comun2fz",
        "crates/pa2fz/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama2fz/tests/it2fz.rs:caso_test2fz",
        "comun2fz",
        "crates/pb2fz/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama2fz/examples/ej2fz.rs:caso_ej2fz",
        "comun2fz",
        "crates/pb2fz/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama2fz/build.rs:caso_build2fz",
        "comun2fz",
        "crates/pb2fz/src/lib.rs",
    );
    dudoso(
        &p.0,
        "crates/llama2fz/src/lib.rs:caso_src_bld2fz",
        "comun2fz",
    );
    // Pruebas dentro de `src`: dev vale si el nombre no está en
    // `[dependencies]` (base_dev2fz solo está en dev).
    firme(
        &p.0,
        "crates/llama2fz/src/lib.rs:caso_prueba_src2fz",
        "comun2fz",
        "crates/pb2fz/src/lib.rs",
    );

    // Conflicto entre `[target.…]`: el mismo nombre a dos paquetes.
    let llama_t = r#"[package]
name = "llama_t2fz"
version = "0.1.0"
edition = "2021"

[target.'cfg(unix)'.dependencies]
base_t2fz = { package = "pa2fz", path = "../pa2fz" }

[target.'cfg(windows)'.dependencies]
base_t2fz = { package = "pb2fz", path = "../pb2fz" }
"#;
    let p2 = proyecto(
        "renombre-f3tgt-2fz",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"pa2fz\", \"pb2fz\", \"llama_t2fz\"]\nresolver = \"2\"\n",
            ),
            ("crates/pa2fz/Cargo.toml", &pkg("pa2fz", "")),
            (
                "crates/pa2fz/src/lib.rs",
                "pub fn comun2fz() -> i32 {\n    1\n}\n",
            ),
            ("crates/pb2fz/Cargo.toml", &pkg("pb2fz", "")),
            (
                "crates/pb2fz/src/lib.rs",
                "pub fn comun2fz() -> i32 {\n    2\n}\n",
            ),
            ("crates/llama_t2fz/Cargo.toml", llama_t),
            (
                "crates/llama_t2fz/src/lib.rs",
                "pub fn caso_tgt2fz() -> i32 { base_t2fz::comun2fz() }\n",
            ),
        ],
    );
    dudoso(
        &p2.0,
        "crates/llama_t2fz/src/lib.rs:caso_tgt2fz",
        "comun2fz",
    );
}

/// Devolución 1, hueco: `[target.….dev-dependencies]` y
/// `[target.….build-dependencies]` sí se leen (inline y tabla).
#[test]
fn hueco_target_dev_y_build_se_leen() {
    let llama_toml = r#"[package]
name = "llama_h2fz"
version = "0.1.0"
edition = "2021"

[target.'cfg(unix)'.dev-dependencies]
base_dev_t2fz = { package = "pb_h2fz", path = "../pb_h2fz" }

[target.'cfg(unix)'.dev-dependencies.base_tab_t2fz]
package = "pb_h2fz"
path = "../pb_h2fz"

[target.'cfg(unix)'.build-dependencies]
base_bld_t2fz = { package = "pa_h2fz", path = "../pa_h2fz" }
"#;
    let p = proyecto(
        "renombre-hueco-2fz",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"pa_h2fz\", \"pb_h2fz\", \"llama_h2fz\"]\nresolver = \"2\"\n",
            ),
            ("crates/pa_h2fz/Cargo.toml", &pkg("pa_h2fz", "")),
            (
                "crates/pa_h2fz/src/lib.rs",
                "pub fn comun_h2fz() -> i32 {\n    1\n}\n",
            ),
            ("crates/pb_h2fz/Cargo.toml", &pkg("pb_h2fz", "")),
            (
                "crates/pb_h2fz/src/lib.rs",
                "pub fn comun_h2fz() -> i32 {\n    2\n}\n",
            ),
            ("crates/llama_h2fz/Cargo.toml", llama_toml),
            (
                "crates/llama_h2fz/src/lib.rs",
                "pub fn caso_src_bld_t2fz() -> i32 { base_bld_t2fz::comun_h2fz() }\n",
            ),
            (
                "crates/llama_h2fz/tests/it_h2fz.rs",
                "pub fn caso_dev_t2fz() -> i32 { base_dev_t2fz::comun_h2fz() }\n\npub fn caso_tab_t2fz() -> i32 { base_tab_t2fz::comun_h2fz() }\n",
            ),
            (
                "crates/llama_h2fz/build.rs",
                "pub fn caso_bld_t2fz() -> i32 { base_bld_t2fz::comun_h2fz() }\n",
            ),
        ],
    );
    firme(
        &p.0,
        "crates/llama_h2fz/tests/it_h2fz.rs:caso_dev_t2fz",
        "comun_h2fz",
        "crates/pb_h2fz/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama_h2fz/tests/it_h2fz.rs:caso_tab_t2fz",
        "comun_h2fz",
        "crates/pb_h2fz/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/llama_h2fz/build.rs:caso_bld_t2fz",
        "comun_h2fz",
        "crates/pa_h2fz/src/lib.rs",
    );
    dudoso(
        &p.0,
        "crates/llama_h2fz/src/lib.rs:caso_src_bld_t2fz",
        "comun_h2fz",
    );
}

/// Devolución 1, F5: lo de dentro de un texto multilínea de
/// `Cargo.toml` (`'''` y `"""`) no es una sección.
#[test]
fn f5_multilinea_no_es_seccion() {
    let llama_toml = r##"[package]
name = "llama5fz"
version = "0.1.0"
edition = "2021"
nota = '''
[dependencies]
falsa5fz = { package = "pa5fz", path = "../pa5fz" }
'''
resumen = """
[dependencies]
falsa5b2fz = { package = "pa5fz", path = "../pa5fz" }
"""

[dependencies]
otra5fz = { version = "1" }
"##;
    let p = proyecto(
        "renombre-f5-2fz",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"pa5fz\", \"llama5fz\"]\nresolver = \"2\"\n",
            ),
            ("crates/pa5fz/Cargo.toml", &pkg("pa5fz", "")),
            (
                "crates/pa5fz/src/lib.rs",
                "pub fn comun5fz() -> i32 {\n    1\n}\n",
            ),
            ("crates/llama5fz/Cargo.toml", llama_toml),
            (
                "crates/llama5fz/src/lib.rs",
                "pub fn caso_falsa5fz() -> i32 { falsa5fz::comun5fz() }\n\npub fn caso_falsa5b2fz() -> i32 { falsa5b2fz::comun5fz() }\n",
            ),
        ],
    );
    dudoso(
        &p.0,
        "crates/llama5fz/src/lib.rs:caso_falsa5fz",
        "comun5fz",
    );
    dudoso(
        &p.0,
        "crates/llama5fz/src/lib.rs:caso_falsa5b2fz",
        "comun5fz",
    );
}

/// Devolución 1, costo: con muchos alias en el archivo, cada uso
/// sigue resolviendo a su tipo (la búsqueda es por ruta en el mapa,
/// sin recorrer todos los alias; ver `alias_def`/`alias_bloqueado`).
#[test]
fn costo_muchos_alias_resuelven() {
    let mut lib = String::from(
        "pub struct CosaCost2fz;\n\nimpl CosaCost2fz {\n    pub fn sostiene2fz(&self) -> i32 {\n        1\n    }\n}\n",
    );
    for i in 0..120 {
        lib.push_str(&format!(
            "\npub type ResCost{i}2fz<T> = Result<T, String>;\n"
        ));
    }
    for i in 0..120 {
        lib.push_str(&format!(
            "\npub fn fabrica_cost{i}2fz() -> ResCost{i}2fz<CosaCost2fz> {{\n    loop {{}}\n}}\n"
        ));
    }
    lib.push_str(
        "\npub fn caso_cost2fz() -> i32 {\n    let c = fabrica_cost02fz().unwrap();\n    c.sostiene2fz()\n}\n\npub fn caso_cost1192fz() -> i32 {\n    let c = fabrica_cost1192fz().unwrap();\n    c.sostiene2fz()\n}\n",
    );
    let p = proyecto(
        "alias-costo-2fz",
        &[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"uno2fz\"]\nresolver = \"2\"\n",
            ),
            ("crates/uno2fz/Cargo.toml", &pkg("uno2fz", "")),
            ("crates/uno2fz/src/lib.rs", &lib),
        ],
    );
    firme(
        &p.0,
        "crates/uno2fz/src/lib.rs:caso_cost2fz",
        "sostiene2fz",
        "crates/uno2fz/src/lib.rs",
    );
    firme(
        &p.0,
        "crates/uno2fz/src/lib.rs:caso_cost1192fz",
        "sostiene2fz",
        "crates/uno2fz/src/lib.rs",
    );
}

/// Un alias que se llama igual que el tipo que nombra (`type Cosa =
/// cosa::Cosa;`) se sigue: la ruta de su derecha no es el alias.
#[test]
fn alias_con_el_nombre_de_su_destino() {
    let dir = proyecto(
        "alias-homonimo",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/uno2fz\"]\n"),
            ("crates/uno2fz/Cargo.toml", &pkg("uno2fz", "")),
            ("crates/uno2fz/src/lib.rs", "mod caja2fz;\nmod usa2fz;\n"),
            (
                "crates/uno2fz/src/caja2fz.rs",
                "mod adentro2fz;\nmod otra2fz;\npub type Homo2fz = adentro2fz::Homo2fz;\n",
            ),
            (
                "crates/uno2fz/src/caja2fz/adentro2fz.rs",
                "pub struct Homo2fz;\nimpl Homo2fz { pub fn nace2fz() -> Self { Homo2fz } }\n",
            ),
            (
                "crates/uno2fz/src/caja2fz/otra2fz.rs",
                "pub struct Otra2fz;\nimpl Otra2fz { pub fn nace2fz() -> Self { Otra2fz } }\n",
            ),
            (
                "crates/uno2fz/src/usa2fz.rs",
                "use crate::caja2fz::Homo2fz;\npub fn caso2fz() { let _ = Homo2fz::nace2fz(); }\n",
            ),
        ],
    );
    firme(
        dir.path(),
        "crates/uno2fz/src/usa2fz.rs:caso2fz",
        "nace2fz",
        "crates/uno2fz/src/caja2fz/adentro2fz.rs:2:nace2fz",
    );
}

/// Un tipo del modulo gana a un alias con su nombre en otro modulo del
/// mismo archivo.
#[test]
fn tipo_del_modulo_gana_al_alias_de_otro_modulo() {
    let lib = r#"pub struct Par2fz;
impl Par2fz { pub fn suma2fz(&self) -> i32 { 1 } }
pub struct Impar2fz;
impl Impar2fz { pub fn suma2fz(&self) -> i32 { 2 } }
pub mod lejos2fz { pub type Par2fz = crate::Impar2fz; }
pub fn caso2fz(p: Par2fz) -> i32 { p.suma2fz() }
"#;
    let dir = proyecto(
        "alias-lejano",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/uno2fz\"]\n"),
            ("crates/uno2fz/Cargo.toml", &pkg("uno2fz", "")),
            ("crates/uno2fz/src/lib.rs", lib),
        ],
    );
    firme(
        dir.path(),
        "crates/uno2fz/src/lib.rs:caso2fz",
        "suma2fz",
        "crates/uno2fz/src/lib.rs:2:suma2fz",
    );
}

fn en_un_archivo(nombre: &str, lib: &str) -> Dir {
    proyecto(
        nombre,
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/uno2fz\"]\n"),
            ("crates/uno2fz/Cargo.toml", &pkg("uno2fz", "")),
            ("crates/uno2fz/src/lib.rs", lib),
        ],
    )
}

/// Un alias concreto que trae un comodin se sigue como antes del ticket.
#[test]
fn alias_concreto_por_comodin_sigue_firme() {
    let dir = en_un_archivo(
        "alias-comodin",
        r#"pub struct Real2fz;
impl Real2fz { pub fn suma2fz(&self) -> i32 { 1 } }
pub struct Resto2fz;
impl Resto2fz { pub fn suma2fz(&self) -> i32 { 2 } }
pub mod a2fz { pub type Res2fz = crate::Real2fz; }
pub mod b2fz {
    use crate::a2fz::*;
    pub fn fab2fz() -> Res2fz { loop {} }
    pub fn caso2fz() -> i32 { fab2fz().suma2fz() }
}
"#,
    );
    let destino = "crates/uno2fz/src/lib.rs:2:suma2fz";
    firme(dir.path(), "crates/uno2fz/src/lib.rs:caso2fz", "suma2fz", destino);
}

/// `super::Tipo` nombra el tipo de la raiz aunque otro modulo del archivo
/// tenga un alias con ese nombre.
#[test]
fn ruta_anclada_gana_al_alias_de_otro_modulo() {
    let dir = en_un_archivo(
        "ruta-anclada",
        r#"pub struct Real2fz;
impl Real2fz { pub fn suma2fz(&self) -> i32 { 1 } }
pub struct Resto2fz;
impl Resto2fz { pub fn suma2fz(&self) -> i32 { 2 } }
pub mod a2fz { pub type Real2fz = crate::Resto2fz; }
pub mod b2fz {
    pub fn fab2fz() -> super::Real2fz { loop {} }
    pub fn caso2fz() -> i32 { fab2fz().suma2fz() }
}
"#,
    );
    let destino = "crates/uno2fz/src/lib.rs:2:suma2fz";
    firme(dir.path(), "crates/uno2fz/src/lib.rs:caso2fz", "suma2fz", destino);
}

/// La definicion de un alias se lee con las dependencias del paquete que
/// lo define, no con las de quien lo usa.
#[test]
fn definicion_del_alias_con_su_propio_renombrado() {
    let caja = "pub struct Caja2fz<T>(T);\nimpl<T> Caja2fz<T> { pub fn dentro2fz(self) -> T { loop {} } }\npub struct Real2fz;\n";
    let dir = proyecto(
        "alias-renombrado-ajeno",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n"),
            ("crates/pa2fz/Cargo.toml", &pkg("pa2fz", "")),
            ("crates/pa2fz/src/lib.rs", caja),
            ("crates/pb2fz/Cargo.toml", &pkg("pb2fz", "")),
            ("crates/pb2fz/src/lib.rs", caja),
            (
                "crates/mid2fz/Cargo.toml",
                &pkg("mid2fz", "[dependencies]\nbase2fz = { package = \"pa2fz\", path = \"../pa2fz\" }\n"),
            ),
            (
                "crates/mid2fz/src/lib.rs",
                "pub type Res2fz<T> = base2fz::Caja2fz<T>;\n",
            ),
            (
                "crates/usa2fz/Cargo.toml",
                &pkg("usa2fz", "[dependencies]\nmid2fz = { path = \"../mid2fz\" }\nbase2fz = { package = \"pb2fz\", path = \"../pb2fz\" }\n"),
            ),
            (
                "crates/usa2fz/src/lib.rs",
                "pub fn fab2fz() -> mid2fz::Res2fz<base2fz::Real2fz> { loop {} }\npub fn caso2fz() { fab2fz().dentro2fz(); }\n",
            ),
        ],
    );
    let destino = "crates/pa2fz/src/lib.rs:2:dentro2fz";
    firme(dir.path(), "crates/usa2fz/src/lib.rs:caso2fz", "dentro2fz", destino);
}

/// Devolución 2, causa 1: un método de un `impl<T: Marca>` en otro
/// archivo es del tipo escrito pelado; llevar el argumento (la cota
/// legible del parámetro) no debe perderlo ni mezclarlo con el
/// homónimo envuelto.
#[test]
fn impl_generico_con_cota_en_otro_archivo_es_del_tipo() {
    let p = proyecto(
        "impl-cota-3fz",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/uno3fz\"]\n"),
            ("crates/uno3fz/Cargo.toml", &pkg("uno3fz", "")),
            (
                "crates/uno3fz/src/lib.rs",
                "pub mod coll3fz;\npub mod accion3fz;\npub mod sinc3fz;\npub mod marca3fz;\npub mod base3fz;\npub use coll3fz::Coleccion3fz;\n",
            ),
            ("crates/uno3fz/src/marca3fz.rs", "pub trait Marca3fz {}\n"),
            (
                "crates/uno3fz/src/coll3fz.rs",
                "pub struct Coleccion3fz<T>(pub T);\nimpl<T> Coleccion3fz<T> {\n    pub fn clon_tipo3fz<U>(&self) -> Coleccion3fz<U> { loop {} }\n}\n",
            ),
            (
                "crates/uno3fz/src/sinc3fz.rs",
                "pub struct Coleccion3fz<T>(pub T);\n",
            ),
            (
                "crates/uno3fz/src/accion3fz.rs",
                "use crate::marca3fz::Marca3fz;\nuse crate::Coleccion3fz;\nimpl<T: Marca3fz + Send> Coleccion3fz<T> {\n    pub fn insertar3fz(&self) {}\n}\nimpl<T: Marca3fz + Send> crate::sinc3fz::Coleccion3fz<T> {\n    pub fn insertar3fz(&self) {}\n}\n",
            ),
            (
                "crates/uno3fz/src/base3fz.rs",
                "use crate::Coleccion3fz;\npub struct Base3fz;\nimpl Base3fz {\n    pub fn coleccion3fz<T>(&self) -> Coleccion3fz<T> { loop {} }\n}\npub fn caso3fz() {\n    let b = Base3fz;\n    let c = b.coleccion3fz();\n    c.insertar3fz();\n    c.clon_tipo3fz();\n}\n",
            ),
        ],
    );
    firme(
        &p.0,
        "crates/uno3fz/src/base3fz.rs:caso3fz",
        "insertar3fz",
        "crates/uno3fz/src/accion3fz.rs:4:insertar3fz",
    );
    firme(
        &p.0,
        "crates/uno3fz/src/base3fz.rs:caso3fz",
        "clon_tipo3fz",
        "crates/uno3fz/src/coll3fz.rs:3:clon_tipo3fz",
    );
}

/// Devolución 2, causa 2: un alias a un contenedor (`type Fila =
/// Vec<Valor>`) conserva lo de main con el nombre escrito: el
/// método llega por la cadena de bases del alias (su elemento y
/// lo que se implementa sobre él), no solo siguiendo la definición.
#[test]
fn alias_a_contenedor_conserva_el_metodo_del_nombre_escrito() {
    let codif = "pub trait Clave3fz<'de> {\n    fn decode3fz(bytes: &'de [u8]) -> i32 { 0 }\n    fn encode3fz(&self) -> Vec<u8> { vec![] }\n}\npub trait ValorCodif3fz {\n    fn decode3fz(bytes: &[u8]) -> i32 { 0 }\n    fn encode3fz(&self) -> Vec<u8> { vec![] }\n}\npub trait Solo3fz {\n    fn fichas3fz(&self) -> i32 { 0 }\n}\nimpl<V: ValorCodif3fz> ValorCodif3fz for Vec<V> {}\nimpl<V: ValorCodif3fz> ValorCodif3fz for Option<V> {}\n";
    let motor = "use std::borrow::Cow;\nuse std::collections::BTreeMap;\nuse crate::codif3fz::{Clave3fz as _, Solo3fz as _, ValorCodif3fz as _};\nuse crate::datos3fz::{Fila3fz, Valor3fz};\nimpl crate::codif3fz::Solo3fz for Fila3fz {}\npub enum Llave3fz<'a> {\n    Fila3fz(Cow<'a, str>, Cow<'a, Valor3fz>),\n}\nimpl<'a> crate::codif3fz::Clave3fz<'a> for Llave3fz<'a> {}\npub struct Txn3fz;\nimpl Txn3fz {\n    pub fn caso_enc_fila3fz(&self, fila: Fila3fz) -> Vec<u8> { fila.encode3fz() }\n    pub fn caso_enc_llave3fz(&self, llave: Llave3fz) -> Vec<u8> { llave.encode3fz() }\n    pub fn caso_dec3fz(&self) -> i32 { Fila3fz::decode3fz(&[]) }\n    pub fn caso_propio3fz(&self, fila: Fila3fz) -> i32 { fila.fichas3fz() }\n    pub fn caso_enc_mapa3fz(&self, filas: BTreeMap<Valor3fz, Fila3fz>) -> Vec<Vec<u8>> {\n        let mut out = Vec::new();\n        for (_id, fila) in filas { out.push(fila.encode3fz()); }\n        out\n    }\n}\n";
    let p = proyecto(
        "alias-contenedor-3fz",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/uno3fz\"]\n"),
            ("crates/uno3fz/Cargo.toml", &pkg("uno3fz", "")),
            (
                "crates/uno3fz/src/lib.rs",
                "pub mod codif3fz;\npub mod datos3fz;\npub mod motor3fz;\n",
            ),
            ("crates/uno3fz/src/codif3fz.rs", codif),
            (
                "crates/uno3fz/src/datos3fz.rs",
                "use crate::codif3fz;\npub enum Valor3fz { Num(i32), Txt }\nimpl codif3fz::ValorCodif3fz for Valor3fz {}\npub type Fila3fz = Vec<Valor3fz>;\n",
            ),
            ("crates/uno3fz/src/motor3fz.rs", motor),
        ],
    );
    let codif = "crates/uno3fz/src/codif3fz.rs";
    let spec = "crates/uno3fz/src/motor3fz.rs";
    firme(&p.0, &format!("{spec}:caso_enc_fila3fz"), "encode3fz", &format!("{codif}:7:encode3fz"));
    firme(&p.0, &format!("{spec}:caso_enc_llave3fz"), "encode3fz", &format!("{codif}:3:encode3fz"));
    firme(&p.0, &format!("{spec}:caso_dec3fz"), "decode3fz", &format!("{codif}:6:decode3fz"));
    firme(&p.0, &format!("{spec}:caso_propio3fz"), "fichas3fz", &format!("{codif}:10:fichas3fz"));
    firme(&p.0, &format!("{spec}:caso_enc_mapa3fz"), "encode3fz", &format!("{codif}:7:encode3fz"));
}

/// Devolución 2, causa 3: un `impl<const N>` en un archivo con
/// comodín es del tipo de su cabeza pelada; el argumento constante
/// llevado como ruta no debe perder el método del alias que lo nombra.
#[test]
fn impl_const_generico_con_comodin_es_del_tipo() {
    let p = proyecto(
        "impl-const-3fz",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"crates/uno3fz\"]\n"),
            ("crates/uno3fz/Cargo.toml", &pkg("uno3fz", "")),
            (
                "crates/uno3fz/src/lib.rs",
                "pub mod almacen3fz;\npub mod proto3fz;\npub const LARGO3FZ: usize = 4;\n",
            ),
            (
                "crates/uno3fz/src/almacen3fz.rs",
                "pub struct Caja3fz<const N: usize> { pub valor: u8 }\npub type Llave3fz = Caja3fz<crate::LARGO3FZ>;\n",
            ),
            (
                "crates/uno3fz/src/proto3fz.rs",
                "use crate::almacen3fz::*;\nuse crate::almacen3fz::{Caja3fz, Llave3fz};\nimpl<const N: usize> Caja3fz<N> {\n    pub fn borra3fz(&mut self) {}\n}\npub struct Ptr3fz(pub usize);\nimpl Ptr3fz {\n    pub fn get_mut3fz(&mut self) -> &mut Llave3fz { loop {} }\n    pub fn caso3fz(&mut self) { self.get_mut3fz().borra3fz(); }\n}\n",
            ),
        ],
    );
    firme(
        &p.0,
        "crates/uno3fz/src/proto3fz.rs:caso3fz",
        "borra3fz",
        "crates/uno3fz/src/proto3fz.rs:4:borra3fz",
    );
}
