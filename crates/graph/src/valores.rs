//! Module-level values that name functions: a table, a registry, a
//! `partial`. Whoever uses the value reaches what is written inside it.
//!
//! Each language says what the names mean: which value a use refers to and
//! what each name inside a value is ([`Valores`]). Following the chain is
//! the same for all of them and lives here once.
//!
//! No edges and no roots: only `via_uses` and `const_member_lines`, for the
//! brief. Rust and Go do not need it, their constants are symbols.

use std::collections::{BTreeMap, BTreeSet};

use mcview_facts::{FileFacts, PyImport, RefSite};

use crate::resolve_index::ResolveIndex;
use crate::{archivos_modulo_py, buscar_py, Graph, ViaUse};

/// A value: the file that declares it and its name there.
pub(crate) type Clave = (String, String);

/// What a name written inside a value is.
pub(crate) enum Nombrado {
    /// Another value: the chain goes on.
    Valor(Clave),
    Simbolos(Vec<String>),
}

pub(crate) struct Miembro {
    pub(crate) line: u32,
    /// As written.
    pub(crate) name: String,
    pub(crate) es: Nombrado,
}

pub(crate) struct Uso {
    pub(crate) rel: String,
    pub(crate) line: u32,
    /// As written.
    pub(crate) name: String,
    pub(crate) valor: Clave,
}

#[derive(Default)]
pub(crate) struct Valores {
    pub(crate) miembros: BTreeMap<Clave, Vec<Miembro>>,
    pub(crate) usos: Vec<Uso>,
}

impl Valores {
    /// Every symbol a value reaches, through the values its members name.
    fn alcanza<'a>(&'a self, valor: &'a Clave) -> BTreeSet<&'a str> {
        let mut out = BTreeSet::new();
        let mut vistos = BTreeSet::from([valor]);
        let mut cola = vec![valor];
        while let Some(v) = cola.pop() {
            for m in self.miembros.get(v).into_iter().flatten() {
                match &m.es {
                    Nombrado::Valor(otro) => {
                        if vistos.insert(otro) {
                            cola.push(otro);
                        }
                    }
                    Nombrado::Simbolos(ids) => out.extend(ids.iter().map(String::as_str)),
                }
            }
        }
        out
    }

    /// Writes down the line where each value names a symbol, and one
    /// [`ViaUse`] per use of a value and symbol it reaches.
    pub(crate) fn enlazar(&self, g: &mut Graph, idx: &ResolveIndex) {
        let mut alcance: BTreeMap<&Clave, BTreeSet<&str>> = BTreeMap::new();
        for ((rel, _), miembros) in &self.miembros {
            for m in miembros {
                match &m.es {
                    Nombrado::Simbolos(ids) => {
                        let lineas = g.const_member_lines.entry(rel.clone()).or_default();
                        for sid in ids {
                            let cur = lineas.entry(sid.clone()).or_insert(m.line);
                            *cur = m.line.min(*cur);
                        }
                    }
                    // The file of the outer value depends on what the inner
                    // one names, even if nobody uses the outer one.
                    Nombrado::Valor(v) if v.0 != *rel => {
                        for sid in alcance.entry(v).or_insert_with(|| self.alcanza(v)).iter() {
                            g.via_uses.entry((*sid).to_owned()).or_default().push(ViaUse {
                                origin: String::new(),
                                symbol: String::new(),
                                file: rel.clone(),
                                line: m.line,
                                via: m.name.clone(),
                            });
                        }
                    }
                    Nombrado::Valor(_) => {}
                }
            }
        }
        for uso in &self.usos {
            let (origin, symbol) = match idx.owner(&uso.rel, uso.line as i64) {
                Some(o) => (idx.sym_key(o).to_owned(), idx.name(o).to_owned()),
                None => (String::new(), String::new()),
            };
            let destinos =
                alcance.entry(&uso.valor).or_insert_with(|| self.alcanza(&uso.valor));
            for sid in destinos.iter() {
                g.via_uses.entry((*sid).to_owned()).or_default().push(ViaUse {
                    origin: origin.clone(),
                    symbol: symbol.clone(),
                    file: uso.rel.clone(),
                    line: uso.line,
                    via: uso.name.clone(),
                });
            }
        }
        for filas in g.via_uses.values_mut() {
            filas.sort();
            filas.dedup();
        }
    }
}

/// The values of the Python files. The names are read where the extractor
/// left them, as uses with their import, and followed like any other.
pub(crate) fn valores_py(
    g: &Graph,
    idx: &ResolveIndex,
    hechos: &BTreeMap<String, FileFacts>,
    enlaces: &BTreeMap<String, Vec<PyImport>>,
    modulos: &BTreeMap<String, Vec<String>>,
) -> Valores {
    // `X = …` twice in a file (`try`/`except`): one value, both contents.
    let mut tablas: BTreeMap<&str, BTreeMap<&str, Vec<(u32, &str)>>> = BTreeMap::new();
    for (rel, f) in hechos {
        if mcview_extract::language_family_for_path(rel) == Some("python") {
            for t in &f.const_tables {
                let dentro = t.members.iter().map(|m| (m.line, m.name.as_str()));
                tablas.entry(rel).or_default().entry(&t.name).or_default().extend(dentro);
            }
        }
    }
    let mut out = Valores::default();
    if tablas.is_empty() {
        return out;
    }
    let existe = |a: &str| hechos.contains_key(a);
    let valor_en = |archivo: &str, nombre: &str| -> Vec<Clave> {
        let hay = tablas.get(archivo).is_some_and(|m| m.contains_key(nombre));
        hay.then(|| (archivo.to_owned(), nombre.to_owned())).into_iter().collect()
    };
    let simbolo_en = |archivo: &str, nombre: &str| -> Vec<String> {
        let de_modulo = |sid: &&String| {
            g.top_level.contains(*sid) && g.symbols.get(*sid).is_some_and(|s| s.name == nombre)
        };
        g.by_file.get(archivo).into_iter().flatten().filter(de_modulo).cloned().collect()
    };
    // Names that can lead to a value: its own, or the one an import gives it.
    let mut plausibles: BTreeSet<&str> = tablas.values().flat_map(|m| m.keys().copied()).collect();
    let importados = enlaces.values().flatten();
    plausibles.extend(importados.filter(|l| l.local != l.imported).map(|l| l.local.as_str()));
    for (rel, f) in hechos {
        let propias = tablas.get(rel.as_str());
        let mut de_linea: BTreeMap<(u32, &str), Vec<&RefSite>> = BTreeMap::new();
        for s in &f.ref_sites {
            if propias.is_some() && idx.owner(rel, s.line as i64).is_none() {
                de_linea.entry((s.line, s.name.as_str())).or_default().push(s);
            }
            if !plausibles.contains(s.name.as_str()) || tapado(idx, rel, s) {
                continue;
            }
            for valor in destinos_py(rel, s, enlaces, modulos, &existe, &valor_en) {
                // Inside its own file, a use out of any function is part of
                // building the module.
                if valor.0 == *rel && idx.owner(rel, s.line as i64).is_none() {
                    continue;
                }
                out.usos.push(Uso { rel: rel.clone(), line: s.line, name: s.name.clone(), valor });
            }
        }
        for (nombre, dentro) in propias.into_iter().flatten() {
            let mut miembros = Vec::new();
            for &(line, name) in dentro {
                for s in de_linea.get(&(line, name)).into_iter().flatten() {
                    let ids = destinos_py(rel, s, enlaces, modulos, &existe, &simbolo_en);
                    let mut con = |es| miembros.push(Miembro { line, name: name.to_owned(), es });
                    if !ids.is_empty() {
                        con(Nombrado::Simbolos(ids));
                        continue;
                    }
                    for v in destinos_py(rel, s, enlaces, modulos, &existe, &valor_en) {
                        con(Nombrado::Valor(v));
                    }
                }
            }
            out.miembros.insert((rel.clone(), (*nombre).to_owned()), miembros);
        }
    }
    out
}

/// Whether a bare name is a local of the function that writes it.
fn tapado(idx: &ResolveIndex, rel: &str, s: &RefSite) -> bool {
    s.lexico
        && idx
            .owner(rel, s.line as i64)
            .and_then(|o| idx.locales(o))
            .is_some_and(|ligados| ligados.contains(&s.name))
}

/// What a Python use refers to: a name of its file, one an import brought,
/// or a member of a module of the project. `declara` says what a file
/// declares under a name. An attribute of anything else is not followed.
fn destinos_py<T: Ord>(
    rel: &str,
    s: &RefSite,
    enlaces: &BTreeMap<String, Vec<PyImport>>,
    modulos: &BTreeMap<String, Vec<String>>,
    existe: &dyn Fn(&str) -> bool,
    declara: &dyn Fn(&str, &str) -> Vec<T>,
) -> Vec<T> {
    let en_modulo = |spec: &str, nombre: &str| -> Vec<T> {
        archivos_modulo_py(spec, rel, modulos, existe)
            .iter()
            .flat_map(|f| {
                buscar_py(enlaces, modulos, existe, declara, f, nombre, &mut BTreeSet::new())
            })
            .collect()
    };
    let path = s.path.as_str();
    let mut out: Vec<T> = if path.is_empty() && s.lexico {
        declara(rel, &s.name)
    } else if let Some(ligaduras) = path.strip_prefix(mcview_facts::PY_IMPORT_PATH_PREFIX) {
        ligaduras
            .split(';')
            .filter_map(|l| l.split_once('|'))
            .flat_map(|(spec, imp)| en_modulo(spec, if imp == "*" { &s.name } else { imp }))
            .collect()
    } else {
        path.strip_prefix(mcview_facts::PY_MODULE_PATH_PREFIX)
            .or_else(|| {
                path.strip_prefix(mcview_facts::KNOWN_RECEIVER_PATH_PREFIX)
                    .filter(|r| r.starts_with('.'))
            })
            .map(|modulo| en_modulo(modulo, &s.name))
            .unwrap_or_default()
    };
    out.sort();
    out.dedup();
    out
}
