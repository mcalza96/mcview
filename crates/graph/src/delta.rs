//! Acumulación por archivo y fusión determinista (T-RUST-19BW).

use crate::edge_store::EdgeStore;
use crate::intern::InternTable;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default, Clone)]
pub(crate) struct FileDelta {
    pub roots: BTreeSet<String>,
    pub product_roots: BTreeSet<String>,
    pub reasons: BTreeMap<String, i64>,
    pub roots_by_reason: BTreeMap<String, BTreeSet<String>>,
    pub edges: BTreeMap<String, BTreeSet<String>>,
    pub strong_edges: BTreeMap<String, BTreeSet<String>>,
    pub weights: BTreeMap<(String, String), f64>,
    pub call_order: BTreeMap<String, Vec<(i64, String)>>,
    pub module_refs: BTreeMap<String, BTreeSet<String>>,
    pub strong_module_refs: BTreeMap<String, BTreeSet<String>>,
}

impl FileDelta {
    pub(crate) fn merge_roots_into(&self, g: &mut super::Graph) {
        g.roots.extend(self.roots.iter().cloned());
        g.product_roots.extend(self.product_roots.iter().cloned());
        for (r, n) in &self.reasons {
            *g.reasons.entry(r.clone()).or_insert(0) += n;
        }
        for (r, ids) in &self.roots_by_reason {
            g.roots_by_reason
                .entry(r.clone())
                .or_default()
                .extend(ids.iter().cloned());
        }
    }

    pub(crate) fn merge_into_edges(&self, es: &mut EdgeStore, intern: &mut InternTable) {
        let mut ids: BTreeSet<String> = BTreeSet::new();
        ids.extend(self.edges.keys().cloned());
        ids.extend(self.strong_edges.keys().cloned());
        ids.extend(self.call_order.keys().cloned());
        for (a, b) in self.weights.keys() {
            ids.insert(a.clone());
            ids.insert(b.clone());
        }
        for vs in self.module_refs.values().chain(self.strong_module_refs.values()) {
            ids.extend(vs.iter().cloned());
        }
        for id in ids {
            intern.intern(&id);
        }
        for (k, vs) in &self.edges {
            let ok = intern.get(k);
            es.edges
                .entry(ok)
                .or_default()
                .extend(vs.iter().map(|s| intern.get(s)));
        }
        for (k, vs) in &self.strong_edges {
            let ok = intern.get(k);
            es.strong_edges
                .entry(ok)
                .or_default()
                .extend(vs.iter().map(|s| intern.get(s)));
        }
        for ((a, b), w) in &self.weights {
            let ak = intern.get(a);
            let bk = intern.get(b);
            *es.weights.entry((ak, bk)).or_insert(0.0) += w;
        }
        for (k, rows) in &self.call_order {
            let ok = intern.get(k);
            es.call_order
                .entry(ok)
                .or_default()
                .extend(rows.iter().map(|(ln, s)| (*ln, intern.get(s))));
        }
        for (f, vs) in &self.module_refs {
            es.module_refs
                .entry(f.clone())
                .or_default()
                .extend(vs.iter().map(|s| intern.get(s)));
        }
        for (f, vs) in &self.strong_module_refs {
            es.strong_module_refs
                .entry(f.clone())
                .or_default()
                .extend(vs.iter().map(|s| intern.get(s)));
        }
    }
}

/// Destino de las mutaciones de resolución: grafo vivo o delta por archivo.
pub(crate) enum BuildOut<'a> {
    Graph(&'a mut super::Graph),
    Delta(&'a mut FileDelta),
}

impl BuildOut<'_> {
    pub(crate) fn root(&mut self, sid: String) {
        match self {
            BuildOut::Graph(g) => {
                g.roots.insert(sid);
            }
            BuildOut::Delta(d) => {
                d.roots.insert(sid);
            }
        }
    }

    pub(crate) fn decorator_root(&mut self, reason: String, sid: String, productize: bool) {
        match self {
            BuildOut::Graph(g) => {
                g.roots.insert(sid.clone());
                *g.reasons.entry(reason.clone()).or_insert(0) += 1;
                g.roots_by_reason
                    .entry(reason)
                    .or_default()
                    .insert(sid.clone());
                if productize {
                    g.product_roots.insert(sid);
                }
            }
            BuildOut::Delta(d) => {
                d.roots.insert(sid.clone());
                *d.reasons.entry(reason.clone()).or_insert(0) += 1;
                d.roots_by_reason
                    .entry(reason)
                    .or_default()
                    .insert(sid.clone());
                if productize {
                    d.product_roots.insert(sid);
                }
            }
        }
    }

    pub(crate) fn product_root(&mut self, sid: String) {
        match self {
            BuildOut::Graph(g) => {
                g.product_roots.insert(sid);
            }
            BuildOut::Delta(d) => {
                d.product_roots.insert(sid);
            }
        }
    }

    pub(crate) fn reason(&mut self, reason: String, sid: String, producto: bool) {
        match self {
            BuildOut::Graph(g) => {
                g.roots.insert(sid.clone());
                *g.reasons.entry(reason.clone()).or_insert(0) += 1;
                g.roots_by_reason
                    .entry(reason)
                    .or_default()
                    .insert(sid.clone());
                if producto {
                    g.product_roots.insert(sid);
                }
            }
            BuildOut::Delta(d) => {
                d.roots.insert(sid.clone());
                *d.reasons.entry(reason.clone()).or_insert(0) += 1;
                d.roots_by_reason
                    .entry(reason)
                    .or_default()
                    .insert(sid.clone());
                if producto {
                    d.product_roots.insert(sid);
                }
            }
        }
    }

    pub(crate) fn emit_symbol_edges(
        &mut self,
        src: Option<String>,
        rel: &str,
        line: i64,
        chosen: &[String],
        extra: &[String],
        cuota: f64,
        cuota_extra: f64,
        unambiguous: bool,
        metodo_nativo: bool,
    ) {
        match self {
            BuildOut::Graph(g) => emit_symbol_edges_graph(
                g, src, rel, line, chosen, extra, cuota, cuota_extra, unambiguous, metodo_nativo,
            ),
            BuildOut::Delta(d) => emit_symbol_edges_delta(
                d, src, rel, line, chosen, extra, cuota, cuota_extra, unambiguous, metodo_nativo,
            ),
        }
    }

    pub(crate) fn emit_firm_link(
        &mut self,
        src: String,
        linea: i64,
        dst: String,
        weight: f64,
        strong: bool,
    ) {
        match self {
            BuildOut::Graph(g) => {
                g.edges.entry(src.clone()).or_default().insert(dst.clone());
                if strong {
                    g.strong_edges
                        .entry(src.clone())
                        .or_default()
                        .insert(dst.clone());
                }
                *g.weights.entry((src.clone(), dst.clone())).or_insert(0.0) += weight;
                if strong {
                    g.call_order.entry(src).or_default().push((linea, dst));
                }
            }
            BuildOut::Delta(d) => {
                d.edges.entry(src.clone()).or_default().insert(dst.clone());
                if strong {
                    d.strong_edges
                        .entry(src.clone())
                        .or_default()
                        .insert(dst.clone());
                }
                *d.weights.entry((src.clone(), dst.clone())).or_insert(0.0) += weight;
                if strong {
                    d.call_order.entry(src).or_default().push((linea, dst));
                }
            }
        }
    }

    pub(crate) fn emit_ts_resuelto(
        &mut self,
        g: &super::Graph,
        rel: &str,
        line: i64,
        fuerza: f64,
        destinos: &[String],
    ) {
        if destinos.is_empty() {
            return;
        }
        let cuota = fuerza / destinos.len() as f64;
        match g.owner(rel, line) {
            Some(src) => {
                let chosen = destinos.to_vec();
                let uni = destinos.len() == 1;
                self.emit_symbol_edges(
                    Some(src),
                    rel,
                    line,
                    &chosen,
                    &[],
                    cuota,
                    cuota,
                    uni,
                    false,
                );
            }
            None => {
                let chosen = destinos.to_vec();
                let uni = destinos.len() == 1;
                self.emit_symbol_edges(None, rel, line, &chosen, &[], cuota, cuota, uni, false);
            }
        }
    }
}

fn emit_symbol_edges_graph(
    g: &mut super::Graph,
    src: Option<String>,
    rel: &str,
    line: i64,
    chosen: &[String],
    extra: &[String],
    cuota: f64,
    cuota_extra: f64,
    unambiguous: bool,
    metodo_nativo: bool,
) {
    match src {
        Some(src) => {
            g.edges
                .entry(src.clone())
                .or_default()
                .extend(chosen.iter().cloned());
            for t in chosen {
                *g.weights.entry((src.clone(), t.clone())).or_insert(0.0) += cuota;
            }
            if !extra.is_empty() {
                g.edges
                    .entry(src.clone())
                    .or_default()
                    .extend(extra.iter().cloned());
                for t in extra {
                    *g.weights.entry((src.clone(), t.clone())).or_insert(0.0) += cuota_extra;
                }
            }
            if unambiguous && !metodo_nativo {
                g.strong_edges
                    .entry(src.clone())
                    .or_default()
                    .extend(chosen.iter().cloned());
                g.call_order
                    .entry(src)
                    .or_default()
                    .push((line, chosen[0].clone()));
            }
        }
        None => {
            g.module_refs
                .entry(rel.to_string())
                .or_default()
                .extend(chosen.iter().cloned());
            for t in chosen {
                *g.weights
                    .entry((rel.to_string(), t.clone()))
                    .or_insert(0.0) += cuota;
            }
            if !extra.is_empty() {
                g.module_refs
                    .entry(rel.to_string())
                    .or_default()
                    .extend(extra.iter().cloned());
                for t in extra {
                    *g.weights
                        .entry((rel.to_string(), t.clone()))
                        .or_insert(0.0) += cuota_extra;
                }
            }
            if unambiguous {
                g.strong_module_refs
                    .entry(rel.to_string())
                    .or_default()
                    .extend(chosen.iter().cloned());
            }
        }
    }
}

fn emit_symbol_edges_delta(
    d: &mut FileDelta,
    src: Option<String>,
    rel: &str,
    line: i64,
    chosen: &[String],
    extra: &[String],
    cuota: f64,
    cuota_extra: f64,
    unambiguous: bool,
    metodo_nativo: bool,
) {
    match src {
        Some(src) => {
            d.edges
                .entry(src.clone())
                .or_default()
                .extend(chosen.iter().cloned());
            for t in chosen {
                *d.weights.entry((src.clone(), t.clone())).or_insert(0.0) += cuota;
            }
            if !extra.is_empty() {
                d.edges
                    .entry(src.clone())
                    .or_default()
                    .extend(extra.iter().cloned());
                for t in extra {
                    *d.weights.entry((src.clone(), t.clone())).or_insert(0.0) += cuota_extra;
                }
            }
            if unambiguous && !metodo_nativo {
                d.strong_edges
                    .entry(src.clone())
                    .or_default()
                    .extend(chosen.iter().cloned());
                d.call_order
                    .entry(src)
                    .or_default()
                    .push((line, chosen[0].clone()));
            }
        }
        None => {
            d.module_refs
                .entry(rel.to_string())
                .or_default()
                .extend(chosen.iter().cloned());
            for t in chosen {
                *d.weights
                    .entry((rel.to_string(), t.clone()))
                    .or_insert(0.0) += cuota;
            }
            if !extra.is_empty() {
                d.module_refs
                    .entry(rel.to_string())
                    .or_default()
                    .extend(extra.iter().cloned());
                for t in extra {
                    *d.weights
                        .entry((rel.to_string(), t.clone()))
                        .or_insert(0.0) += cuota_extra;
                }
            }
            if unambiguous {
                d.strong_module_refs
                    .entry(rel.to_string())
                    .or_default()
                    .extend(chosen.iter().cloned());
            }
        }
    }
}