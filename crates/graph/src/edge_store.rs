//! Aristas con ids internados durante `graph::build` (T-RUST-19BW).

use crate::intern::{InternTable, SymId};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default)]
pub(crate) struct EdgeStore {
    pub edges: BTreeMap<SymId, BTreeSet<SymId>>,
    pub strong_edges: BTreeMap<SymId, BTreeSet<SymId>>,
    pub weights: BTreeMap<(SymId, SymId), f64>,
    pub call_order: BTreeMap<SymId, Vec<(i64, SymId)>>,
    // El archivo también es un id internado: la clave String se arma una
    // sola vez al materializar, no en cada sitio.
    pub module_refs: BTreeMap<SymId, BTreeSet<SymId>>,
    pub strong_module_refs: BTreeMap<SymId, BTreeSet<SymId>>,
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
) {
    let s = |id: SymId| intern.resolve(id).to_owned();
    for (o, ds) in es.edges {
        let ok = s(o);
        out_edges
            .entry(ok)
            .or_default()
            .extend(ds.iter().map(|&d| s(d)));
    }
    for (o, ds) in es.strong_edges {
        let ok = s(o);
        out_strong
            .entry(ok)
            .or_default()
            .extend(ds.iter().map(|&d| s(d)));
    }
    for ((o, d), w) in es.weights {
        out_weights.insert((s(o), s(d)), w);
    }
    for (o, rows) in es.call_order {
        let ok = s(o);
        out_call
            .entry(ok)
            .or_default()
            .extend(rows.into_iter().map(|(ln, d)| (ln, s(d))));
    }
    for (f, ds) in es.module_refs {
        out_mod
            .entry(s(f))
            .or_default()
            .extend(ds.iter().map(|&d| s(d)));
    }
    for (f, ds) in es.strong_module_refs {
        out_smod
            .entry(s(f))
            .or_default()
            .extend(ds.iter().map(|&d| s(d)));
    }
}