//! Vistas internadas para resolución (T-RUST-19BW retorno): `by_file`, `by_name` y
//! `owner` sobre `SymId` sin clonar ids en el bucle caliente.

use crate::intern::{InternTable, SymId};
use crate::Graph;
use std::collections::{HashMap, HashSet};

#[derive(Debug)]
pub(crate) struct ResolveIndex {
    pub intern: InternTable,
    // Solo se consultan por clave (nunca se iteran): el hash no cambia
    // ninguna salida y saca la comparación de Strings del bucle caliente.
    by_file: HashMap<String, Vec<SymId>>,
    by_name: HashMap<String, Vec<SymId>>,
    sym_line: Vec<i64>,
    sym_end: Vec<i64>,
    sym_file: Vec<String>,
    sym_name: Vec<String>,
    symmod: Vec<Option<String>>,
    // `contains` sobre el nombre ligado en cada sitio: hash O(1) en vez de
    // comparar Strings en un árbol.
    locales: HashMap<SymId, HashSet<String>>,
    top_level: HashSet<SymId>,
    file_id: HashMap<String, SymId>,
    // Dueño y traits por símbolo con nombres internados (T-RUST-19BW): el
    // despacho calificado los consulta por target y comparaba Strings.
    dueno: HashMap<SymId, SymId>,
    impl_traits: HashMap<SymId, HashSet<SymId>>,
}

impl ResolveIndex {
    pub(crate) fn build(g: &Graph) -> Self {
        let mut intern = InternTable::default();
        for id in g.symbols.keys() {
            intern.intern(id);
        }
        let mut file_id = HashMap::new();
        for rel in g.by_file.keys() {
            file_id.insert(rel.clone(), intern.intern(rel));
        }
        let n = intern.len();
        let mut sym_line = vec![0; n];
        let mut sym_end = vec![0; n];
        let mut sym_file = vec![String::new(); n];
        let mut sym_name = vec![String::new(); n];
        let mut symmod = vec![None; n];
        for (sid, s) in &g.symbols {
            let id = intern.get(sid);
            sym_line[id as usize] = s.line;
            sym_end[id as usize] = s.end;
            sym_file[id as usize] = s.file.clone();
            sym_name[id as usize] = s.name.clone();
            if let Some(m) = g.symmod.get(sid) {
                symmod[id as usize] = Some(m.clone());
            }
        }
        let by_file = g
            .by_file
            .iter()
            .map(|(rel, lst)| {
                (
                    rel.clone(),
                    lst.iter().map(|s| intern.get(s)).collect(),
                )
            })
            .collect();
        let by_name = g
            .by_name
            .iter()
            .map(|(name, lst)| {
                (
                    name.clone(),
                    lst.iter().map(|s| intern.get(s)).collect(),
                )
            })
            .collect();
        let mut locales = HashMap::new();
        for (k, bound) in &g.locales {
            if let Some(id) = intern.try_get(k) {
                locales.insert(id, bound.iter().cloned().collect());
            }
        }
        let top_level: HashSet<SymId> = g.top_level.iter().map(|s| intern.get(s)).collect();
        // Nombres de dueño/trait: se internan después de fijar los ids de
        // símbolo (los de arriba ya no cambian) y se guardan como u32.
        let dueno: HashMap<SymId, SymId> = g
            .dueno
            .iter()
            .map(|(k, v)| (intern.get(k), intern.intern(v)))
            .collect();
        let impl_traits: HashMap<SymId, HashSet<SymId>> = g
            .impl_traits
            .iter()
            .map(|(k, ts)| (intern.get(k), ts.iter().map(|t| intern.intern(t)).collect()))
            .collect();
        Self {
            intern,
            by_file,
            by_name,
            sym_line,
            sym_end,
            sym_file,
            sym_name,
            symmod,
            locales,
            top_level,
            file_id,
            dueno,
            impl_traits,
        }
    }

    pub(crate) fn file_sym(&self, rel: &str) -> SymId {
        *self
            .file_id
            .get(rel)
            .expect("archivo conocido en resolve")
    }

    pub(crate) fn owner(&self, rel: &str, line: i64) -> Option<SymId> {
        let lst = self.by_file.get(rel)?;
        for &id in lst {
            let i = id as usize;
            if self.sym_line[i] <= line && line <= self.sym_end[i] {
                return Some(id);
            }
        }
        None
    }

    pub(crate) fn by_name_targets(&self, name: &str) -> Option<&[SymId]> {
        self.by_name.get(name).map(|v| v.as_slice())
    }

    pub(crate) fn file(&self, id: SymId) -> &str {
        &self.sym_file[id as usize]
    }

    pub(crate) fn name(&self, id: SymId) -> &str {
        &self.sym_name[id as usize]
    }

    pub(crate) fn symmod(&self, id: SymId) -> Option<&str> {
        self.symmod[id as usize].as_deref()
    }

    pub(crate) fn dueno(&self, id: SymId) -> Option<SymId> {
        self.dueno.get(&id).copied()
    }

    pub(crate) fn impl_traits(&self, id: SymId) -> Option<&HashSet<SymId>> {
        self.impl_traits.get(&id)
    }

    pub(crate) fn name_id(&self, s: &str) -> Option<SymId> {
        self.intern.try_get(s)
    }

    pub(crate) fn locales(&self, id: SymId) -> Option<&HashSet<String>> {
        self.locales.get(&id)
    }

    pub(crate) fn top_level(&self, id: SymId) -> bool {
        self.top_level.contains(&id)
    }

    pub(crate) fn sym_key(&self, id: SymId) -> &str {
        self.intern.resolve(id)
    }

    pub(crate) fn file_syms(&self, rel: &str) -> Option<&[SymId]> {
        self.by_file.get(rel).map(|v| v.as_slice())
    }

    /// La tabla de internado, sola: el resto de las vistas de resolución se
    /// libera antes de materializar las aristas al `Graph` público.
    pub(crate) fn into_intern(self) -> InternTable {
        self.intern
    }
}