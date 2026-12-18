//! Tabla de ids internos para la construcción del grafo (T-RUST-19BW).

use std::collections::BTreeMap;

pub type SymId = u32;

#[derive(Debug, Default)]
pub(crate) struct InternTable {
    strs: Vec<String>,
    index: BTreeMap<String, SymId>,
}

impl InternTable {
    pub(crate) fn intern(&mut self, s: &str) -> SymId {
        if let Some(&id) = self.index.get(s) {
            return id;
        }
        let id = self.strs.len() as SymId;
        self.strs.push(s.to_owned());
        self.index.insert(s.to_owned(), id);
        id
    }

    pub(crate) fn get(&self, s: &str) -> SymId {
        *self.index.get(s).expect("sym internado")
    }

    pub(crate) fn try_get(&self, s: &str) -> Option<SymId> {
        self.index.get(s).copied()
    }

    pub(crate) fn resolve(&self, id: SymId) -> &str {
        &self.strs[id as usize]
    }

    pub(crate) fn len(&self) -> usize {
        self.strs.len()
    }
}