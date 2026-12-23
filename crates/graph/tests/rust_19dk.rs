//! T-RUST-19DK (lado grafo): la ruta `T::m` que el extractor sintetiza desde
//! `self.m()` dentro de `impl T`/`impl Trait for T` despacha por dueño aunque
//! el `impl` que define `m` esté en otro archivo del crate, y no se lleva al
//! homónimo de otro tipo. Si ningún `impl` de `T` define `m` (Deref, método
//! por defecto), el sitio conserva el reparto que tenía sin ruta: nunca una
//! arista firme equivocada. Dos `T` homónimos en módulos distintos quedan
//! ambiguos (débiles), nunca firmes.

mod common;
use common::*;
use std::collections::{BTreeMap, BTreeSet};
use mcview_facts::{Config, FileFacts, MethodOwner, RefSite};
use mcview_graph::{build, Graph};

fn config_rust() -> Config {
    let mut c = config(vec![("bin", vec!["bin.rs:arrancar".to_owned()])]);
    c.language = "rust".to_owned();
    c
}

/// Llamada por receptor: no léxica y con la ruta que el extractor sintetiza.
fn receptor(line: u32, name: &str, path: &str) -> RefSite {
    RefSite { is_call: true,
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: false,
        path: path.to_owned(),
        origin: String::new(),
    }
}

fn dueno(line: u32, name: &str, owner: &str) -> MethodOwner {
    MethodOwner {
        line,
        name: name.to_owned(),
        owner: owner.to_owned(),
    }
}

fn grafo(files: &[(&str, FileFacts)]) -> Graph {
    let map: BTreeMap<String, FileFacts> = files
        .iter()
        .map(|(rel, f)| ((*rel).to_owned(), f.clone()))
        .collect();
    build(&map, &config_rust())
}

fn firmes(g: &Graph, src: &str) -> BTreeSet<String> {
    g.strong_edges.get(src).cloned().unwrap_or_default()
}

fn aristas(g: &Graph, src: &str) -> BTreeSet<String> {
    g.edges.get(src).cloned().unwrap_or_default()
}

const LLAMANTE: &str = "wb/mod.rs:3:reemplazar";

#[test]
fn self_resuelve_al_impl_del_mismo_tipo_en_otro_archivo_y_no_al_homonimo() {
    let mod_rs = FileFacts {
        symbols: vec![
            sym("Workbench", "type", 1, 10),
            sym("reemplazar", "function", 3, 8),
        ],
        ref_sites: vec![receptor(4, "replace_text", "Workbench::replace_text")],
        method_owners: vec![dueno(3, "reemplazar", "Workbench")],
        ..Default::default()
    };
    let edit_rs = FileFacts {
        symbols: vec![sym("replace_text", "function", 2, 6)],
        method_owners: vec![dueno(2, "replace_text", "Workbench")],
        ..Default::default()
    };
    let other_rs = FileFacts {
        symbols: vec![sym("Pane", "type", 1, 10), sym("replace_text", "function", 2, 6)],
        method_owners: vec![dueno(2, "replace_text", "Pane")],
        ..Default::default()
    };
    let g = grafo(&[
        ("wb/mod.rs", mod_rs),
        ("wb/edit.rs", edit_rs),
        ("other.rs", other_rs),
    ]);
    assert_eq!(
        firmes(&g, LLAMANTE),
        BTreeSet::from(["wb/edit.rs:2:replace_text".to_owned()]),
        "self.replace_text() es firme al impl de Workbench, esté donde esté"
    );
    assert!(
        !aristas(&g, LLAMANTE).contains("other.rs:2:replace_text"),
        "el homónimo de Pane no recibe el sitio: {:?}",
        aristas(&g, LLAMANTE)
    );
}

#[test]
fn sin_impl_del_tipo_para_el_metodo_se_conserva_el_reparto_debil() {
    // Deref (o método por defecto): `A` no define `m`; hoy el sitio sin ruta
    // repartía evidencia débil entre los homónimos. La ruta `A::m` no debe
    // borrar ese reparto ni volverlo firme.
    let a_rs = FileFacts {
        symbols: vec![sym("A", "type", 1, 10), sym("n", "function", 3, 8)],
        ref_sites: vec![receptor(4, "m", "A::m")],
        method_owners: vec![dueno(3, "n", "A")],
        ..Default::default()
    };
    let b_rs = FileFacts {
        symbols: vec![sym("B", "type", 1, 10), sym("m", "function", 2, 6)],
        method_owners: vec![dueno(2, "m", "B")],
        ..Default::default()
    };
    let g = grafo(&[("a.rs", a_rs), ("b.rs", b_rs)]);
    let src = "a.rs:3:n";
    assert!(
        aristas(&g, src).contains("b.rs:2:m"),
        "el reparto débil de siempre se conserva: {:?}",
        aristas(&g, src)
    );
    assert!(
        firmes(&g, src).is_empty(),
        "sin impl de A para m no hay arista firme: {:?}",
        firmes(&g, src)
    );
}

fn sym_mod(name: &str, kind: &str, line: u32, end: u32, module: &str) -> mcview_facts::SymbolFact {
    let mut s = sym(name, kind, line, end);
    s.module = module.to_owned();
    s
}

#[test]
fn self_con_dos_t_homonimos_no_queda_firme_en_el_t_que_no_llama() {
    // Devolución ronda 1: `a::T` no define `shared_m` (llega por Deref a
    // `Inner`), `b::T` sí. `self.shared_m()` dentro de `a::T` no puede
    // quedar firme en `b::T::shared_m`; sí queda la evidencia débil de la
    // base.
    let lib_rs = FileFacts {
        symbols: vec![sym("Inner", "type", 1, 10), sym("shared_m", "function", 3, 5)],
        method_owners: vec![dueno(3, "shared_m", "Inner")],
        ..Default::default()
    };
    let a_rs = FileFacts {
        symbols: vec![
            sym_mod("T", "type", 1, 10, "a"),
            sym_mod("run_a", "function", 7, 9, "a"),
        ],
        ref_sites: vec![receptor(8, "shared_m", "T::shared_m")],
        method_owners: vec![dueno(7, "run_a", "T")],
        ..Default::default()
    };
    let b_rs = FileFacts {
        symbols: vec![
            sym_mod("T", "type", 1, 10, "b"),
            sym_mod("shared_m", "function", 3, 5, "b"),
        ],
        method_owners: vec![dueno(3, "shared_m", "T")],
        ..Default::default()
    };
    let g = grafo(&[
        ("src/lib.rs", lib_rs),
        ("src/a/mod.rs", a_rs),
        ("src/b/mod.rs", b_rs),
    ]);
    let src = "src/a/mod.rs:7:run_a";
    assert!(
        firmes(&g, src).is_empty(),
        "a::T no define shared_m: ninguna arista firme, menos al homónimo b::T: {:?}",
        firmes(&g, src)
    );
    assert!(
        aristas(&g, src).contains("src/b/mod.rs:3:shared_m"),
        "la evidencia débil de la base se conserva: {:?}",
        aristas(&g, src)
    );
}

#[test]
fn self_con_dos_t_homonimos_y_el_metodo_en_el_mismo_t_sigue_firme() {
    // Lo ya logrado: si `a::T` sí define `shared_m`, el impl del mismo T
    // (mismo módulo que la llamada) se puede distinguir del homónimo y
    // queda firme solo él.
    let a_rs = FileFacts {
        symbols: vec![
            sym_mod("T", "type", 1, 10, "a"),
            sym_mod("shared_m", "function", 5, 7, "a"),
            sym_mod("run_a", "function", 8, 10, "a"),
        ],
        ref_sites: vec![receptor(9, "shared_m", "T::shared_m")],
        method_owners: vec![dueno(5, "shared_m", "T"), dueno(8, "run_a", "T")],
        ..Default::default()
    };
    let b_rs = FileFacts {
        symbols: vec![
            sym_mod("T", "type", 1, 10, "b"),
            sym_mod("shared_m", "function", 3, 5, "b"),
        ],
        method_owners: vec![dueno(3, "shared_m", "T")],
        ..Default::default()
    };
    let g = grafo(&[("src/a/mod.rs", a_rs), ("src/b/mod.rs", b_rs)]);
    let src = "src/a/mod.rs:8:run_a";
    assert_eq!(
        firmes(&g, src),
        BTreeSet::from(["src/a/mod.rs:5:shared_m".to_owned()]),
        "el impl del mismo T se distingue del homónimo"
    );
}

#[test]
fn dos_tipos_homonimos_en_modulos_distintos_no_quedan_firmes() {
    let a_rs = FileFacts {
        symbols: vec![sym("T", "type", 1, 10), sym("n", "function", 3, 8), sym("m", "function", 5, 7)],
        ref_sites: vec![receptor(6, "m", "T::m")],
        method_owners: vec![dueno(3, "n", "T"), dueno(5, "m", "T")],
        ..Default::default()
    };
    let b_rs = FileFacts {
        symbols: vec![sym("T", "type", 1, 10), sym("m", "function", 2, 6)],
        method_owners: vec![dueno(2, "m", "T")],
        ..Default::default()
    };
    let g = grafo(&[("a.rs", a_rs), ("b.rs", b_rs)]);
    let src = "a.rs:3:n";
    assert!(
        firmes(&g, src).is_empty(),
        "dos T homónimos: ninguna arista firme que los mezcle: {:?}",
        firmes(&g, src)
    );
}
