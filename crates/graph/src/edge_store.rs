//! Aristas con ids internados durante `graph::build` (T-RUST-19BW).

use crate::intern::{InternTable, SymId};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Mutaciones por inserción en el bucle caliente: hash O(1) en vez de árbol.
/// El orden no se pierde: `materialize_edges` vuelca a los BTreeMap
/// públicos, donde el contenido (y no el orden de inserción) es la salida.
/// Un sitio de llamada registrado en el punto de decisión
/// (T-RUST-19BE): línea, nombre escrito, `resolution` (etiqueta en
/// inglés), tipo de receptor si se supo, si la arista elegida es firme
/// y los destinos elegidos/extra como ids internados.
#[derive(Debug, Clone)]
pub(crate) struct CallSiteRow {
    pub line: i64,
    pub name: String,
    pub resolution: String,
    pub receiver_type: Option<String>,
    /// T-RUST-19GB enmienda 1: prueba del enlace del punto de decisión
    /// (ver `CallSite::proof`); viaja con la fila, no decide nada.
    pub proof: Option<String>,
    pub strong: bool,
    /// T-RUST-19GB enmienda 2: sitio que no es llamada (referencia
    /// pasada, propiedad leída, nivel de módulo): viaja con la fila,
    /// pero `--calls` nunca lo lista ni lo cuenta.
    pub not_call: bool,
    /// T-RUST-19GY devolución 2: ver `CallSite::exact_construction`.
    pub exact_construction: bool,
    pub chosen: Vec<SymId>,
    pub extra: Vec<SymId>,
}

#[derive(Debug, Default)]
pub(crate) struct EdgeStore {
    pub edges: HashMap<SymId, HashSet<SymId>>,
    pub strong_edges: HashMap<SymId, HashSet<SymId>>,
    pub weights: HashMap<(SymId, SymId), f64>,
    pub call_order: HashMap<SymId, Vec<(i64, SymId)>>,
    /// T-RUST-19BE: sitios por símbolo dueño, en orden de aparición.
    pub call_sites: HashMap<SymId, Vec<CallSiteRow>>,
    /// T-RUST-19GB enmienda 2: sitios marcados que no son llamada
    /// (referencias, nivel de módulo bajo la clave del archivo), en
    /// el mismo orden de aparición; van a un campo aparte del grafo.
    pub marked_sites: HashMap<SymId, Vec<CallSiteRow>>,
    /// T-RUST-19GT: sentencias de import dentro de una función
    /// (dueño → (destino, línea, lectura propia, lecturas anidadas)),
    /// en orden de aparición. No es arista ni fila de sitio: solo
    /// `--orient`/`--impact` la leen.
    pub import_sites: HashMap<SymId, Vec<(SymId, i64, i64, Vec<i64>)>>,
    /// T-RUST-19GE (A): llamadas reales sin dueño (nivel de módulo),
    /// bajo la clave de archivo internada. Las filas marcadas de módulo
    /// no distinguen una llamada de una referencia, y solo una llamada
    /// a una clase construye su `__init__`; esta lista temporal, que se
    /// materializa para `enlazar_init_py` y no llega al grafo público,
    /// guarda solo las invocaciones reales enlazadas en firme.
    pub module_call_sites: HashMap<SymId, Vec<CallSiteRow>>,
    // El archivo también es un id internado: la clave String se arma una
    // sola vez al materializar, no en cada sitio.
    pub module_refs: HashMap<SymId, HashSet<SymId>>,
    pub strong_module_refs: HashMap<SymId, HashSet<SymId>>,
}

fn volcar(
    src: HashMap<SymId, HashSet<SymId>>,
    intern: &InternTable,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) {
    let s = |id: SymId| intern.resolve(id).to_owned();
    for (o, ds) in src {
        let mut ds: Vec<SymId> = ds.into_iter().collect();
        ds.sort_unstable();
        out.entry(s(o)).or_default().extend(ds.into_iter().map(s));
    }
}

pub(crate) fn materialize_edges(
    es: EdgeStore,
    intern: &InternTable,
    out_edges: &mut BTreeMap<String, BTreeSet<String>>,
    out_strong: &mut BTreeMap<String, BTreeSet<String>>,
    out_weights: &mut BTreeMap<(String, String), f64>,
    out_call: &mut BTreeMap<String, Vec<(i64, String)>>,
    out_mod: &mut BTreeMap<String, BTreeSet<String>>,
    out_smod: &mut BTreeMap<String, BTreeSet<String>>,
    out_sites: &mut BTreeMap<String, Vec<crate::CallSite>>,
    out_marked: &mut BTreeMap<String, Vec<crate::CallSite>>,
    out_imports: &mut BTreeMap<String, Vec<crate::ImportSite>>,
    out_module_calls: &mut BTreeMap<String, Vec<crate::CallSite>>,
) {
    let s = |id: SymId| intern.resolve(id).to_owned();
    volcar(es.edges, intern, out_edges);
    volcar(es.strong_edges, intern, out_strong);
    for ((o, d), w) in es.weights {
        out_weights.insert((s(o), s(d)), w);
    }
    for (o, rows) in es.call_order {
        out_call
            .entry(s(o))
            .or_default()
            .extend(rows.into_iter().map(|(ln, d)| (ln, s(d))));
    }
    volcar(es.module_refs, intern, out_mod);
    volcar(es.strong_module_refs, intern, out_smod);
    for (o, rows) in es.call_sites {
        out_sites.insert(
            s(o),
            rows.into_iter()
                .map(|r| crate::CallSite {
                    line: r.line,
                    name: r.name,
                    resolution: r.resolution,
                    receiver_type: r.receiver_type,
                    proof: r.proof,
                    strong: r.strong,
                    not_call: r.not_call,
                    exact_construction: r.exact_construction,
                    targets: r.chosen.iter().map(|&d| s(d)).collect(),
                    weak_targets: r.extra.iter().map(|&d| s(d)).collect(),
                })
                .collect(),
        );
    }
    for (o, rows) in es.marked_sites {
        out_marked.insert(
            s(o),
            rows.into_iter()
                .map(|r| crate::CallSite {
                    line: r.line,
                    name: r.name,
                    resolution: r.resolution,
                    receiver_type: r.receiver_type,
                    proof: r.proof,
                    strong: r.strong,
                    not_call: r.not_call,
                    exact_construction: r.exact_construction,
                    targets: r.chosen.iter().map(|&d| s(d)).collect(),
                    weak_targets: r.extra.iter().map(|&d| s(d)).collect(),
                })
                .collect(),
        );
    }
    for (o, rows) in es.import_sites {
        out_imports.entry(s(o)).or_default().extend(
            rows.into_iter().map(|(d, l, propia, anidadas)| crate::ImportSite {
                target: s(d),
                line: l as u32,
                own_read: propia as u32,
                nested_reads: anidadas.into_iter().map(|x| x as u32).collect(),
            }),
        );
    }
    // T-RUST-19GE (A): las llamadas reales de nivel de módulo, igual.
    for (o, rows) in es.module_call_sites {
        out_module_calls.insert(
            s(o),
            rows.into_iter()
                .map(|r| crate::CallSite {
                    line: r.line,
                    name: r.name,
                    resolution: r.resolution,
                    receiver_type: r.receiver_type,
                    proof: r.proof,
                    strong: r.strong,
                    not_call: r.not_call,
                    exact_construction: r.exact_construction,
                    targets: r.chosen.iter().map(|&d| s(d)).collect(),
                    weak_targets: r.extra.iter().map(|&d| s(d)).collect(),
                })
                .collect(),
        );
    }
}
