//! Mutaciones de resolución hacia `EdgeStore` internado (T-RUST-19BW).

use crate::edge_store::EdgeStore;
use crate::intern::SymId;
use crate::resolve_index::ResolveIndex;
use crate::Graph;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default)]
pub(crate) struct RootAccum {
    pub roots: BTreeSet<String>,
    pub product_roots: BTreeSet<String>,
    pub reasons: BTreeMap<String, i64>,
    pub roots_by_reason: BTreeMap<String, BTreeSet<String>>,
}

impl RootAccum {
    pub(crate) fn merge_into(&self, g: &mut Graph) {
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
}

/// Destino de las mutaciones de resolución durante `build`.
pub(crate) struct BuildOut<'a> {
    pub es: &'a mut EdgeStore,
    pub roots: &'a mut RootAccum,
    pub idx: &'a ResolveIndex,
}

impl BuildOut<'_> {
    fn sid_str(&self, id: SymId) -> String {
        self.idx.intern.resolve(id).to_owned()
    }

    pub(crate) fn root(&mut self, sid: SymId) {
        self.roots.roots.insert(self.sid_str(sid));
    }

    pub(crate) fn decorator_root(&mut self, reason: String, sid: SymId, productize: bool) {
        let s = self.sid_str(sid);
        self.roots.roots.insert(s.clone());
        *self.roots.reasons.entry(reason.clone()).or_insert(0) += 1;
        self.roots
            .roots_by_reason
            .entry(reason)
            .or_default()
            .insert(s.clone());
        if productize {
            self.roots.product_roots.insert(s);
        }
    }

    pub(crate) fn product_root(&mut self, sid: SymId) {
        self.roots.product_roots.insert(self.sid_str(sid));
    }

    pub(crate) fn reason(&mut self, reason: String, sid: SymId, producto: bool) {
        let s = self.sid_str(sid);
        self.roots.roots.insert(s.clone());
        *self.roots.reasons.entry(reason.clone()).or_insert(0) += 1;
        self.roots
            .roots_by_reason
            .entry(reason)
            .or_default()
            .insert(s.clone());
        if producto {
            self.roots.product_roots.insert(s);
        }
    }

    pub(crate) fn emit_symbol_edges(
        &mut self,
        src: Option<SymId>,
        rel: &str,
        line: i64,
        chosen: &[SymId],
        extra: &[SymId],
        cuota: f64,
        cuota_extra: f64,
        unambiguous: bool,
        metodo_nativo: bool,
    ) {
        match src {
            Some(src) => {
                self.es
                    .edges
                    .entry(src)
                    .or_default()
                    .extend(chosen.iter().copied());
                for &t in chosen {
                    *self.es.weights.entry((src, t)).or_insert(0.0) += cuota;
                }
                if !extra.is_empty() {
                    self.es
                        .edges
                        .entry(src)
                        .or_default()
                        .extend(extra.iter().copied());
                    for &t in extra {
                        *self.es.weights.entry((src, t)).or_insert(0.0) += cuota_extra;
                    }
                }
                if unambiguous && !metodo_nativo {
                    self.es
                        .strong_edges
                        .entry(src)
                        .or_default()
                        .extend(chosen.iter().copied());
                    self.es
                        .call_order
                        .entry(src)
                        .or_default()
                        .push((line, chosen[0]));
                }
            }
            None => {
                self.es
                    .module_refs
                    .entry(rel.to_string())
                    .or_default()
                    .extend(chosen.iter().copied());
                let rel_id = self.idx.file_sym(rel);
                for &t in chosen {
                    *self.es.weights.entry((rel_id, t)).or_insert(0.0) += cuota;
                }
                if !extra.is_empty() {
                    self.es
                        .module_refs
                        .entry(rel.to_string())
                        .or_default()
                        .extend(extra.iter().copied());
                    for &t in extra {
                        *self.es.weights.entry((rel_id, t)).or_insert(0.0) += cuota_extra;
                    }
                }
                if unambiguous {
                    self.es
                        .strong_module_refs
                        .entry(rel.to_string())
                        .or_default()
                        .extend(chosen.iter().copied());
                }
            }
        }
    }

    pub(crate) fn emit_firm_link(
        &mut self,
        src: SymId,
        linea: i64,
        dst: SymId,
        weight: f64,
        strong: bool,
    ) {
        self.es.edges.entry(src).or_default().insert(dst);
        if strong {
            self.es.strong_edges.entry(src).or_default().insert(dst);
        }
        *self.es.weights.entry((src, dst)).or_insert(0.0) += weight;
        if strong {
            self.es.call_order.entry(src).or_default().push((linea, dst));
        }
    }

    pub(crate) fn emit_ts_resuelto(
        &mut self,
        rel: &str,
        line: i64,
        fuerza: f64,
        destinos: &[SymId],
    ) {
        if destinos.is_empty() {
            return;
        }
        let cuota = fuerza / destinos.len() as f64;
        let src = self.idx.owner(rel, line);
        let uni = destinos.len() == 1;
        self.emit_symbol_edges(
            src,
            rel,
            line,
            destinos,
            &[],
            cuota,
            cuota,
            uni,
            false,
        );
    }
}