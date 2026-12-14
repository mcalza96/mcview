//! T-RUST-18J (PEP 562, carga diferida): `__getattr__`/`__dir__` definidos
//! a nivel de módulo los llama el intérprete sin que ningún texto los
//! nombre, así que el extractor emite un sitio a nivel de módulo por cada
//! uno (línea 0, sin dueño → `module_refs` → semilla viva en el grafo).
//!
//! Candados: el `__getattr__` de módulo emite un sitio (rojo sin el fix);
//! el método `__getattr__` dentro de una clase y una función normal con
//! nombre parecido (`getattr_cache`) no emiten ninguno.
//!
//! Nombres inventados; el caso real vive en `Scrapling@47eb841`
//! (`scrapling/__init__.py:26`, `:35`).

use mcview_extract::extract_python;

fn sites_named<'a>(
    facts: &'a mcview_facts::FileFacts,
    name: &str,
) -> Vec<&'a mcview_facts::RefSite> {
    facts.ref_sites.iter().filter(|r| r.name == name).collect()
}

const MODULO_GETATTR: &str = "def __getattr__(name):\n    return name\n";

const MODULO_DIR: &str = "def __dir__():\n    return sorted(globals())\n";

const CLASE_GETATTR: &str = "class Caja:\n    def __getattr__(self, name):\n        return name\n";

const CEBO: &str = "def getattr_cache(name):\n    return name\n";

#[test]
fn getattr_de_modulo_emite_sitio() {
    let facts = extract_python(MODULO_GETATTR);
    let sitios = sites_named(&facts, "__getattr__");
    assert_eq!(
        sitios.len(),
        1,
        "el interprete lo llama solo: un sitio: {sitios:?}"
    );
    assert_eq!(
        sitios[0].line, 0,
        "a nivel de modulo, sin dueno: {sitios:?}"
    );
}

#[test]
fn dir_de_modulo_emite_sitio() {
    let facts = extract_python(MODULO_DIR);
    let sitios = sites_named(&facts, "__dir__");
    assert_eq!(
        sitios.len(),
        1,
        "el interprete lo llama solo: un sitio: {sitios:?}"
    );
}

#[test]
fn metodo_getattr_en_clase_no_emite() {
    let facts = extract_python(CLASE_GETATTR);
    let sitios = sites_named(&facts, "__getattr__");
    assert!(
        sitios.is_empty(),
        "dentro de una clase la semantica es otra: {sitios:?}"
    );
}

#[test]
fn funcion_normal_parecida_no_emite() {
    let facts = extract_python(CEBO);
    let sitios = sites_named(&facts, "getattr_cache");
    assert!(
        sitios.is_empty(),
        "un nombre parecido sin llamada no revive: {sitios:?}"
    );
}
