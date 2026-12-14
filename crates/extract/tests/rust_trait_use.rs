//! Usos de trait que no son construcción ni llamada (T-RUST-18F, lado
//! extractor, grupo b): un trait nombrado solo bajo `dyn` (`&mut dyn
//! ContenedorU`), en una cota genérica (`W: DuraderoU`) o tras `&dyn`
//! (`m: &dyn MaquinaU`) es un uso del trait —el extractor no emitía sitio
//! ahí y el trait salía DEAD aunque sus métodos vivieran por despacho—.
//! La cabecera `impl ContenedorU for ...` sigue sin ser sitio (es la
//! declaración del impl, no un uso) y los parámetros genéricos tampoco.
//!
//! Nombres inventados (tema riego); en main cada caso cae por aserción
//! sobre los sitios emitidos, nunca por excepción ni error de import.

use mcview_extract::extract_rust;

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const RIEGO_U: &str = r#"pub trait ContenedorU: Send {
    fn guardar(&mut self, n: u32);
}

pub fn alimentar(salida: &mut dyn ContenedorU, n: u32) {
    salida.guardar(n);
}

pub trait DuraderoU: Send {
    fn vaciar(&mut self);
}

pub struct CajaU<W> {
    w: W,
}

impl<W: DuraderoU> CajaU<W> {
    pub fn dentro(&mut self) -> &mut W {
        &mut self.w
    }
}

impl DuraderoU for u32 {
    fn vaciar(&mut self) {}
}

pub trait MaquinaU {
    fn ver(&self) -> Vec<String>;
}

pub fn traer(m: &dyn MaquinaU) -> Vec<String> {
    m.ver()
}
"#;

#[test]
fn dyn_y_cotas_emiten_sitio_del_trait() {
    let facts = extract_rust(RIEGO_U).expect("parse");
    // `&mut dyn ContenedorU` (línea 5) y `&dyn MaquinaU` (línea 31): el
    // trait en posición de tipo dinámico es un uso y emite sitio.
    let contenedor = sites_named(&facts, "ContenedorU");
    assert!(
        contenedor.iter().any(|r| r.line == 5),
        "dyn ContenedorU debe emitir sitio: {:?}",
        facts.ref_sites
    );
    let maquina = sites_named(&facts, "MaquinaU");
    assert!(
        maquina.iter().any(|r| r.line == 31),
        "dyn MaquinaU debe emitir sitio: {:?}",
        facts.ref_sites
    );
    // `W: DuraderoU` (línea 17): la cota genérica es un uso del trait.
    let duradero = sites_named(&facts, "DuraderoU");
    assert!(
        duradero.iter().any(|r| r.line == 17),
        "la cota DuraderoU debe emitir sitio: {:?}",
        facts.ref_sites
    );
}

#[test]
fn impl_header_y_parametros_no_emiten_sitio() {
    let facts = extract_rust(RIEGO_U).expect("parse");
    // `impl DuraderoU for u32` (línea 23) declara el impl, no usa el trait:
    // ningún sitio puede colgar de esa línea (todos cuelgan de la cota,
    // línea 17).
    let duradero = sites_named(&facts, "DuraderoU");
    assert!(
        duradero.iter().all(|r| r.line == 17),
        "el impl header no es sitio: {:?}",
        facts.ref_sites
    );
    // Los parámetros genéricos (`W` en `CajaU<W>`, línea 13) son
    // declaraciones, no usos.
    assert!(
        sites_named(&facts, "W").is_empty(),
        "el parámetro W no emite sitio: {:?}",
        facts.ref_sites
    );
}
