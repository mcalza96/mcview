//! T-RUST-19GO (rework, punto 3): la cabecera `impl Trait for Tipo` no
//! es un `ref_site` (viaja en su propio campo de los hechos, omitido si
//! está vacío, y el caché de hechos lo conserva).

use mcview_extract::{extract_rust, facts_json};

const FUENTE: &str = "pub trait RasgoH19 { fn m19(&self); }\n\
     pub struct CosaH19;\n\
     impl RasgoH19 for CosaH19 { fn m19(&self) {} }\n\
     pub fn usa19(x: &dyn RasgoH19) { x.m19(); }\n";

#[test]
fn cabecera_impl_viaja_en_su_campo_y_no_como_sitio() {
    let facts = extract_rust(FUENTE).expect("parsea");
    let del_rasgo: Vec<&mcview_facts::RefSite> = facts
        .ref_sites
        .iter()
        .filter(|r| r.name == "RasgoH19")
        .collect();
    assert!(
        del_rasgo.iter().all(|r| r.line != 3),
        "la cabecera (línea 3) nunca es sitio: {del_rasgo:?} de {:?}",
        facts.ref_sites
    );
    assert!(
        del_rasgo.iter().any(|r| r.line == 4),
        "el `dyn` (línea 4) sí es sitio: {del_rasgo:?}"
    );
    let v = facts_json(&facts);
    let filas = v["impl_headers"]
        .as_array()
        .unwrap_or_else(|| panic!("falta impl_headers: {v}"));
    assert_eq!(filas.len(), 1, "{v}");
    assert_eq!(filas[0]["trait_name"], "RasgoH19", "{v}");
    assert_eq!(filas[0]["for_type"], "CosaH19", "{v}");
    assert_eq!(filas[0]["line"], 3, "{v}");
    // El caché (la misma proyección) relee el campo igual.
    let de_vuelta: mcview_facts::FileFacts =
        serde_json::from_value(v).expect("la proyección relee como FileFacts");
    assert_eq!(
        facts_json(&de_vuelta)["impl_headers"],
        facts_json(&facts)["impl_headers"]
    );
    // Sin impl: la clave no se inventa.
    let sin = extract_rust("pub fn f19() -> u8 { 7 }\n").expect("parsea");
    assert!(
        facts_json(&sin).get("impl_headers").is_none(),
        "sin impl no hay clave: {}",
        facts_json(&sin)
    );
}
