//! Focused orientation — the brief for ONE target area, computed.
//!
//! Rust mirror of `views/orient.py` minus `print_rows` (CLI presentation,
//! T-RUST-07). Everything expensive arrives precomputed (`rank`, `levels`,
//! `dups`), exactly as in Python: this view composes, it does not
//! recompute. `duplicates.analyze` itself is T-RUST-05J; `dups` here is a
//! parameter in the exported shape the oracle writes for the parity test.
//!
//! Parity notes (what makes the output comparable with the oracle):
//! accumulation follows the export's order — `graph.weights` as listed,
//! symbols in export order — and neighbor rows keep first-seen order so
//! the stable sort by mass breaks ties the way Python's dict order does.
//! Every `sum()` the oracle calls is mirrored through `py_sum`
//! (Neumaier), as in `heatmap`. The one sum Python takes over a `set`
//! (`sum(file_mass[a] for a in files)`) is taken here over the sorted
//! files: a set's iteration order is hash-seed noise, and the Rust side
//! is deterministic by construction; the values agree to within float
//! summation noise (measured in the parity test).
//!
//! Two declared deltas, both unreachable on this repository's config:
//! `resolve`'s seam-literal step searches a caller-supplied catalog
//! (`seam_search`, the pure half of `views/seams.py:search`); building
//! that catalog (`seams.detect`) walks ASTs the exported graph does not
//! carry, so `orient` resolves seam literals against an empty catalog —
//! which is also what the oracle returns here, where `[seams]` is not
//! declared. And `coincidencias` comes out in sorted module order
//! (`BTreeMap`) where Python lists it in toml order; the exact/prefix
//! resolution that consumes it is unaffected.

use crate::atlas::py_round;
use crate::config::ProjectConfig;
use crate::display::display;
use crate::graph::Graph;
use crate::heatmap::py_sum;
use crate::product::es_producto;
use mcview_facts::split_surface_target;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Same threshold as `heatmap.by_file`: at or below this a symbol is cold.
pub const FRIO: f64 = 1e-12;
/// Below this cohesion a target is not a unit: crosscutting infrastructure.
pub const COHESION_MINIMA: f64 = 0.15;
/// Default number of rows kept per section (`orient`'s `top`).
pub const DEFAULT_TOP: usize = 8;
/// T-RUST-19GO (4): firm incoming files named beyond the shown rows.
pub const MAX_INCOMING_REST: usize = 40;

/// T-RUST-19GO (2): marca de los usos por implementación que el grafo
/// guarda en `via_uses` (`via` = `impl:<tipo implementado>`): no es un
/// uso por constante — `--orient` lo lista como uso firme del trait con
/// motivo «implements …», `--impact` y el conteo de `--status` lo ignoran.
fn tipo_de_impl(via: &str) -> Option<&str> {
    via.strip_prefix("impl:")
}

/// One seam hit: where a literal appears, on which side and of which kind.
/// Mirror of a `seams.search` tuple `(side, kind, locs)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SeamHit {
    pub side: String,
    pub kind: String,
    #[serde(rename = "where")]
    pub where_: Vec<String>,
}

/// The injection-mounted modules-only check of `seams.detect`'s output:
/// side -> kind -> literal -> locations. `detect` itself (AST walk) is not
/// ported here; see the module note.
pub type SeamCatalog = BTreeMap<String, BTreeMap<String, BTreeMap<String, Vec<String>>>>;

/// `views/seams.py:search`: a literal appears on any of the three sides
/// when it matches exactly or contains the asked string; its locations
/// come out sorted.
pub fn seam_search(catalog: &SeamCatalog, literal: &str) -> Vec<SeamHit> {
    let mut out = Vec::new();
    for side in ["exports", "touches", "consumes"] {
        let Some(kinds) = catalog.get(side) else { continue };
        for (kind, mapping) in kinds {
            for (lit, locs) in mapping {
                if lit == literal || lit.contains(literal) {
                    let mut sorted = locs.clone();
                    sorted.sort();
                    out.push(SeamHit {
                        side: side.to_owned(),
                        kind: kind.clone(),
                        where_: sorted,
                    });
                }
            }
        }
    }
    out
}

/// Una definición concreta de un nombre: dónde vive y si es producto.
/// `qualified_choices` es la forma que la elige como target
/// (`path::symbol` o `path:line`, T-RUST-19DL).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolChoice {
    pub file: String,
    pub name: String,
    pub line: u32,
    /// `false` = código externo declarado (`external = [...]`): se lee
    /// para resolver, pero no es producto.
    pub product: bool,
}

impl SymbolChoice {
    /// La forma corta `path::symbol`. Solo elige una definición si el nombre
    /// no se repite en el archivo: para un grupo usa `qualified_choices`.
    pub fn qualified(&self) -> String {
        format!("{}::{}", self.file, self.name)
    }
}

/// Las formas calificadas de un grupo de definiciones, cada una distinta de
/// las demás y resolviendo a UNA sola: `path::symbol` cuando el par
/// (archivo, nombre) es único en el grafo, `path:line` cuando dos homónimas
/// comparten archivo (T-RUST-19DL). Una definición que ninguna de las dos
/// formas puede distinguir de otra no se lista dos veces.
pub fn qualified_choices(graph: &Graph, choices: &[SymbolChoice]) -> Vec<String> {
    let mut homonyms: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for s in &graph.symbols {
        *homonyms
            .entry((s.file.as_str(), s.name.as_str()))
            .or_default() += 1;
    }
    let mut out: Vec<String> = Vec::new();
    for c in choices {
        let repeated = homonyms
            .get(&(c.file.as_str(), c.name.as_str()))
            .copied()
            .unwrap_or(0)
            > 1;
        let qualified = if repeated {
            format!("{}:{}", c.file, c.line)
        } else {
            c.qualified()
        };
        if !out.contains(&qualified) {
            out.push(qualified);
        }
    }
    out
}

/// A resolved target: an area (files), optionally pinned to exact symbols
/// (a surface door is usually a handler, not a file) or to a seam literal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolvedTarget {
    pub kind: String,
    pub name: String,
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seam: Option<Vec<SeamHit>>,
    /// Las definiciones que la resolución conservó (producto si hay
    /// producto), en orden de grafo. Vacío para módulo, ruta y costura.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<SymbolChoice>,
    /// Definiciones externas que se dejaron fuera porque había producto.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<SymbolChoice>,
}

/// The unresolved-target error: declared modules named, coincidencias
/// listed — an error that orients nobody helps nobody.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResolveError {
    pub error: String,
    pub modules: Vec<String>,
    pub coincidencias: Vec<String>,
}

/// `resolve`'s result: what Python returns as one dict, split by outcome.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ResolveOutcome {
    Target(ResolvedTarget),
    Error(ResolveError),
}

/// `orient`'s error: either `resolve`'s dict, returned untouched, or the
/// bare "has no analyzable symbols" message.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum OrientError {
    Resolve {
        error: String,
        modules: Vec<String>,
        coincidencias: Vec<String>,
    },
    Message {
        error: String,
    },
}

fn fold(s: &str) -> String {
    // Python `str.casefold()`; `to_lowercase` agrees on every name this
    // codebase declares (its casefold specials are not Σ/ß-class chars).
    s.to_lowercase()
}

/// `views/orient.py:_by_module`: the files of a declared module, sorted.
fn by_module(graph: &Graph, cfg: &ProjectConfig, name: &str) -> ResolvedTarget {
    let files: BTreeSet<String> = graph
        .symbols
        .iter()
        .filter(|s| cfg.module_of(&s.file) == name)
        .map(|s| s.file.clone())
        .collect();
    ResolvedTarget {
        kind: "module".to_owned(),
        name: name.to_owned(),
        files: files.into_iter().collect(),
        symbol_ids: None,
        seam: None,
        choices: Vec::new(),
        excluded: Vec::new(),
    }
}

/// El selector de un target calificado (T-RUST-19EW): `ruta::símbolo`,
/// `ruta:símbolo`, `ruta:línea`, `ruta:línea:símbolo` (el id exacto) o
/// `ruta#símbolo`. Las variantes que comparten selección se distinguen
/// solo donde la salida histórica las distinguía (paso 0.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QualifiedTarget<'a> {
    Symbol { path: &'a str, symbol: &'a str },
    SingleSymbol { path: &'a str, symbol: &'a str },
    HashSymbol { path: &'a str, symbol: &'a str },
    Line { path: &'a str, line: u32 },
    Id {
        path: &'a str,
        line: u32,
        symbol: &'a str,
    },
}

/// Parsea las formas calificadas de T-RUST-19EW, de la más específica a
/// la más general: primero el id `ruta:línea:símbolo` (un entero entre
/// dos puntos simples), después `ruta::símbolo`, `ruta#símbolo`,
/// `ruta:línea` y por último `ruta:símbolo` de un solo dos puntos. El
/// parseo es desde la derecha: en `C:\repo\a.rs:10:f` la unidad no es un
/// selector y la ruta conserva su dos puntos. `Tipo::método` sin archivo
/// parsea como `ruta::símbolo`, no matchea ningún archivo y el target
/// sigue su curso como nombre.
pub fn parse_qualified_target(target: &str) -> Option<QualifiedTarget<'_>> {
    let t = target.trim().trim_end_matches('/');
    let es_selector = |s: &str| {
        !s.is_empty()
            && !s.bytes().all(|b| b.is_ascii_digit())
            && !s.contains('/')
            && !s.contains('\\')
            && !s.contains('#')
    };
    if let Some((head, symbol)) = t.rsplit_once(':') {
        if es_selector(symbol) {
            if let Some((path, linea)) = head.rsplit_once(':') {
                if !path.is_empty()
                    && !path.ends_with(':')
                    && !linea.is_empty()
                    && linea.bytes().all(|b| b.is_ascii_digit())
                {
                    if let Ok(line) = linea.parse() {
                        return Some(QualifiedTarget::Id { path, line, symbol });
                    }
                }
            }
        }
    }
    if let Some((path, symbol)) = t.rsplit_once("::") {
        if !path.is_empty() && !symbol.is_empty() {
            return Some(QualifiedTarget::Symbol { path, symbol });
        }
    }
    if let Some((path, symbol)) = t.rsplit_once('#') {
        if !path.is_empty()
            && !symbol.is_empty()
            && !symbol.contains('/')
            && !symbol.contains('\\')
            && !symbol.contains(':')
        {
            return Some(QualifiedTarget::HashSymbol { path, symbol });
        }
    }
    let (path, selector) = t.rsplit_once(':')?;
    if path.is_empty() || selector.is_empty() || path.ends_with(':') {
        return None;
    }
    if selector.bytes().all(|b| b.is_ascii_digit()) {
        return Some(QualifiedTarget::Line {
            path,
            line: selector.parse().ok()?,
        });
    }
    if !es_selector(selector) {
        return None;
    }
    Some(QualifiedTarget::SingleSymbol {
        path,
        symbol: selector,
    })
}

/// Los símbolos de la ruta que el selector elige: por nombre, o por línea
/// (el span que la contiene, el más ajustado). Orden de grafo. Para el id
/// `ruta:línea:símbolo` manda el id exacto; si la línea ya no calza vale
/// el único `símbolo` de la ruta, y con varios el que contiene la línea
/// (el más ajustado si hay más de uno conteniéndola); si ninguno, vacío
/// y el llamador sigue hasta el error, nunca adivina (T-RUST-19EW).
fn select_qualified<'g>(
    graph: &'g Graph,
    q: &QualifiedTarget<'_>,
) -> Vec<&'g crate::graph::Symbol> {
    let norm = |p: &str| p.strip_prefix("./").unwrap_or(p).replace('\\', "/");
    match q {
        QualifiedTarget::Symbol { path, symbol }
        | QualifiedTarget::SingleSymbol { path, symbol }
        | QualifiedTarget::HashSymbol { path, symbol } => {
            let path = norm(path);
            graph
                .symbols
                .iter()
                .filter(|s| s.file == path && s.name == *symbol)
                .collect()
        }
        QualifiedTarget::Line { path, line } => {
            let path = norm(path);
            let mut inside: Vec<&crate::graph::Symbol> = graph
                .symbols
                .iter()
                .filter(|s| s.file == path && s.line <= *line && *line <= s.end)
                .collect();
            if let Some(min) = inside.iter().map(|s| s.end.saturating_sub(s.line)).min() {
                inside.retain(|s| s.end.saturating_sub(s.line) == min);
            }
            inside
        }
        QualifiedTarget::Id { path, line, symbol } => {
            let path = norm(path);
            let named: Vec<&crate::graph::Symbol> = graph
                .symbols
                .iter()
                .filter(|s| s.file == path && s.name == *symbol)
                .collect();
            let exact: Vec<&crate::graph::Symbol> =
                named.iter().filter(|s| s.line == *line).copied().collect();
            if !exact.is_empty() {
                return exact;
            }
            if named.len() == 1 {
                return named;
            }
            let mut inside: Vec<&crate::graph::Symbol> = named
                .into_iter()
                .filter(|s| s.line <= *line && *line <= s.end)
                .collect();
            if let Some(min) = inside.iter().map(|s| s.end.saturating_sub(s.line)).min() {
                inside.retain(|s| s.end.saturating_sub(s.line) == min);
            }
            inside
        }
    }
}

/// Normaliza un segmento escrito para comparar rutas: en Rust el
/// nombre del crate se escribe con `_` donde el paquete usa `-`
/// (`mcview-facts` = `mcview_facts`).
fn norm_seg(s: &str) -> String {
    s.replace('-', "_")
}

/// Segmentos de la ruta del archivo, sin la extensión del último
/// (`crates/facts/src/config.rs` → `[crates, facts, src, config]`).
fn segs_de_ruta(file: &str) -> Vec<String> {
    let mut segs: Vec<String> = file
        .replace('\\', "/")
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .map(norm_seg)
        .collect();
    if let Some(last) = segs.last_mut() {
        if let Some((stem, _ext)) = last.rsplit_once('.') {
            if !stem.is_empty() {
                *last = stem.to_owned();
            }
        }
    }
    segs
}

/// Dónde vive un candidato para calzar el prefijo de la consulta: el
/// directorio de su crate (`""` en el paquete raíz), los segmentos de
/// su módulo dentro del crate y los de su ruta de archivo. El módulo
/// definidor (`symmod`, que el grafo ya calculó) manda; sin él se
/// reutiliza el de `reexports` (`modulo_de_rel`/`crate_dir_de_rel`),
/// que conoce los paquetes y sus directorios.
struct ModuloCand {
    dir: String,
    modulo: Vec<String>,
    ruta: Vec<String>,
}

fn modulo_cand(graph: &Graph, cand: &crate::graph::Symbol) -> ModuloCand {
    let ruta = segs_de_ruta(&cand.file);
    if let Some(sm) = graph.symmod.get(&cand.id).filter(|s| !s.is_empty()) {
        let segs: Vec<String> = sm.split("::").filter(|s| !s.is_empty()).map(norm_seg).collect();
        let dirs: BTreeSet<String> = graph.crate_names.values().map(|d| norm_seg(d)).collect();
        if !dirs.is_empty()
            && segs.first().is_some_and(|f| dirs.contains(f))
        {
            let mut segs = segs.into_iter();
            let dir = segs.next().unwrap_or_default();
            return ModuloCand {
                dir,
                modulo: segs.collect(),
                ruta,
            };
        }
        return ModuloCand {
            dir: String::new(),
            modulo: segs,
            ruta,
        };
    }
    let rel = mcview_graph::reexports::modulo_de_rel(&cand.file);
    match mcview_graph::reexports::crate_dir_de_rel(&cand.file) {
        Some(d) => {
            let dir = norm_seg(d);
            let modulo: Vec<String> = match rel.first() {
                Some(first) if norm_seg(first) == dir => rel[1..].to_vec(),
                _ => rel,
            };
            ModuloCand {
                dir,
                modulo: modulo.into_iter().map(|s| norm_seg(&s)).collect(),
                ruta,
            }
        }
        None => ModuloCand {
            dir: String::new(),
            modulo: rel.into_iter().map(|s| norm_seg(&s)).collect(),
            ruta,
        },
    }
}

/// ¿`r` aparece en `m` en orden, saltando segmentos? Es la omisión de
/// módulos intermedios de una reexportación (`mcview_facts::Config`
/// por `mcview_facts::config::Config`).
fn es_subsecuencia(r: &[String], m: &[String]) -> bool {
    let mut it = m.iter();
    r.iter().all(|x| it.any(|y| y == x))
}

/// ¿El resto escrito (ya sin el primer segmento validador) calza con
/// el candidato? Vale la ruta del módulo o del archivo, una parte
/// final de cualquiera de las dos y, solo si `omitir`, la omisión de
/// módulos intermedios.
fn calza_resto(r: &[String], mc: &ModuloCand, omitir: bool) -> bool {
    if r.is_empty() {
        return omitir || mc.modulo.is_empty();
    }
    r == mc.modulo.as_slice()
        || mc.modulo.ends_with(r)
        || (!mc.modulo.is_empty() && r.ends_with(mc.modulo.as_slice()))
        || r == mc.ruta.as_slice()
        || mc.ruta.ends_with(r)
        || r.ends_with(mc.ruta.as_slice())
        || (omitir
            && (es_subsecuencia(r, &mc.modulo) || es_subsecuencia(r, &mc.ruta)))
}

/// ¿`cand` es del tipo/trait `owner` según el dueño real que el
/// extractor calculó? `dueno` (de `method_owners`) manda cuando está;
/// sin él, el trait que lo envuelve según `impl_methods`
/// (`impl_traits`, la declaración del propio trait). Sin dueño
/// conocido no calza: nunca se adivina por el archivo.
fn dueno_real_calza(graph: &Graph, cand: &crate::graph::Symbol, owner: &str) -> bool {
    if let Some(d) = graph.dueno.get(&cand.id) {
        return d == owner;
    }
    graph
        .impl_traits
        .get(&cand.id)
        .is_some_and(|ts| ts.iter().any(|t| t == owner))
}

/// T-RUST-19GO (5) rework: los símbolos que nombra una consulta
/// calificada sin archivo — `Tipo::método`, `módulo::fn`,
/// `módulo::Tipo`, `crate::…`, `crate_nombre::…::Tipo::método`. El
/// último segmento busca el símbolo; si el penúltimo empieza en
/// mayúscula es el tipo dueño (validado contra el dueño real) y el
/// resto, el prefijo de módulo. El primer segmento del prefijo debe
/// ser `crate`, el nombre real de un crate del workspace (`-` y `_`
/// equivalentes) o un módulo de la ruta del candidato; con el nombre
/// del crate delante el resto calza dentro de ese crate aunque omita
/// módulos intermedios. Vacío si nada calza (el llamador sigue al
/// error de hoy, nunca a otro símbolo de igual nombre); si calzan
/// varios, quedan todos.
fn matches_por_nombre_calificado<'g>(graph: &'g Graph, obj: &str) -> Vec<&'g crate::graph::Symbol> {
    let segs: Vec<&str> = obj.split("::").collect();
    if segs.len() < 2 || segs.iter().any(|s| s.is_empty()) {
        return Vec::new();
    }
    let (qual, last) = segs.split_at(segs.len() - 1);
    let last = last[0];
    let mut named: Vec<&crate::graph::Symbol> = graph
        .symbols
        .iter()
        .filter(|s| s.name == last)
        .collect();
    let owner = qual.last().copied().filter(|q| {
        q.chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase())
    });
    let prefix: Vec<String> = match owner {
        Some(_) => qual[..qual.len() - 1].iter().map(|s| norm_seg(s)).collect(),
        None => qual.iter().map(|s| norm_seg(s)).collect(),
    };
    named.retain(|s| {
        if let Some(owner) = owner {
            if !dueno_real_calza(graph, s, owner) {
                return false;
            }
        }
        if prefix.is_empty() {
            return true;
        }
        let mc = modulo_cand(graph, s);
        let first = prefix[0].as_str();
        if first == "crate" {
            return calza_resto(&prefix[1..], &mc, true);
        }
        if let Some(dir) = graph.crate_names.get(first) {
            return norm_seg(dir) == mc.dir && calza_resto(&prefix[1..], &mc, true);
        }
        // Sin nombre de crate: el primer segmento debe ser un módulo
        // de la ruta del propio candidato.
        if mc
            .modulo
            .iter()
            .chain(mc.ruta.iter())
            .any(|m| m == first)
        {
            return calza_resto(&prefix, &mc, false);
        }
        false
    });
    named
}

impl ResolvedTarget {
    /// The symbols a symbol target stands for: the resolved ids, or
    /// every definition of the name when only a bare name was typed.
    /// `None` for a file, a module or a seam. One place, so what the
    /// brief lists and what the index loads for it never differ.
    pub fn symbols(&self, graph: &Graph) -> Option<BTreeSet<String>> {
        (self.kind == "symbol").then(|| match &self.symbol_ids {
            Some(ids) => ids.iter().cloned().collect(),
            None => graph
                .symbols
                .iter()
                .filter(|s| s.name == self.name)
                .map(|s| s.id.clone())
                .collect(),
        })
    }
}

/// Los ids de las definiciones que `choices` describe: el mismo par
/// (archivo, nombre) sobre el grafo. Un solo criterio para
/// `--sequence` y el paso de surfaces de `orient`.
pub(crate) fn ids_of_choices(graph: &Graph, choices: &[SymbolChoice]) -> BTreeSet<String> {
    graph
        .symbols
        .iter()
        .filter(|s| choices.iter().any(|c| c.file == s.file && c.name == s.name))
        .map(|s| s.id.clone())
        .collect()
}

/// Up to three names similar to `obj` (T-ONB-04): symbol names, file
/// paths and basenames, and declared module names, closest first
/// (distance, then name) so the suggestion is deterministic.
fn similar_names(graph: &Graph, cfg: &ProjectConfig, obj: &str) -> Vec<String> {
    let typed = fold(obj);
    let typed_len = typed.chars().count();
    if typed.is_empty() {
        return Vec::new();
    }
    let mut pool: BTreeSet<String> = BTreeSet::new();
    for s in &graph.symbols {
        pool.insert(s.name.clone());
        pool.insert(s.file.clone());
        if let Some(base) = s.file.rsplit('/').next() {
            pool.insert(base.to_owned());
        }
    }
    pool.extend(cfg.modules.keys().cloned());
    let mut scored: Vec<(usize, String)> = pool
        .into_iter()
        .filter_map(|cand| {
            let folded = fold(&cand);
            let len = folded.chars().count();
            // The length gap is a lower bound of the distance: most of a
            // large repository is discarded without computing it.
            if len.abs_diff(typed_len) > 6 {
                return None;
            }
            let d = mcview_facts::edit_distance(&typed, &folded);
            let close = (d <= 2 && d * 3 <= typed_len.max(len)) || (d <= 6 && d * 4 < typed_len);
            close.then_some((d, cand))
        })
        .collect();
    scored.sort();
    scored.truncate(3);
    scored.into_iter().map(|(_, c)| c).collect()
}

/// La línea de ejemplo válido del error de T-RUST-19EW, en inglés como
/// toda la salida visible.
pub(crate) const VALID_FORMS_LINE: &str = "  valid forms (since 0.7.0): name, path::symbol, \
     path:symbol, path:line, path:line:symbol, path#symbol";

/// `(ruta, símbolo)` de un target calificado, con la ruta normalizada
/// a la forma del grafo; el símbolo es `""` en la forma `ruta:línea`.
fn qualified_parts(obj: &str) -> Option<(String, String)> {
    let norm = |p: &str| p.strip_prefix("./").unwrap_or(p).replace('\\', "/");
    match parse_qualified_target(obj)? {
        QualifiedTarget::Symbol { path, symbol }
        | QualifiedTarget::SingleSymbol { path, symbol }
        | QualifiedTarget::HashSymbol { path, symbol } => {
            Some((norm(path), symbol.to_owned()))
        }
        QualifiedTarget::Line { path, .. } => Some((norm(path), String::new())),
        QualifiedTarget::Id { path, symbol, .. } => Some((norm(path), symbol.to_owned())),
    }
}

/// Los nombres parecidos a `symbol` entre los definidos en `file`
/// (T-RUST-19EW); sin símbolo tipeado, o sin parecidos, los nombres del
/// archivo en orden, hasta ocho.
fn names_in_file(graph: &Graph, file: &str, symbol: &str) -> Vec<String> {
    let pool: BTreeSet<String> = graph
        .symbols
        .iter()
        .filter(|s| s.file == file)
        .map(|s| s.name.clone())
        .collect();
    if symbol.is_empty() || symbol.bytes().all(|b| b.is_ascii_digit()) {
        return pool.into_iter().take(8).collect();
    }
    let typed = fold(symbol);
    let typed_len = typed.chars().count();
    let mut scored: Vec<(usize, String)> = pool
        .iter()
        .filter_map(|cand| {
            let folded = fold(cand);
            let len = folded.chars().count();
            if len.abs_diff(typed_len) > 6 {
                return None;
            }
            let d = mcview_facts::edit_distance(&typed, &folded);
            let close = (d <= 2 && d * 3 <= typed_len.max(len)) || (d <= 6 && d * 4 < typed_len);
            close.then_some((d, cand.clone()))
        })
        .collect();
    if scored.is_empty() {
        return pool.into_iter().take(8).collect();
    }
    scored.sort();
    scored.truncate(3);
    scored.into_iter().map(|(_, c)| c).collect()
}

/// `path` without a leading `\\?\` verbatim prefix, when what follows is
/// a drive path (`C:/...`): the `\\?\` form and the plain form name the
/// same file on Windows and must compare equal here.
fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy().replace('\\', "/");
    if let Some(rest) = s.strip_prefix("//?/") {
        let b = rest.as_bytes();
        if b.len() > 2 && b[1] == b':' && b[2] == b'/' {
            return PathBuf::from(rest);
        }
    }
    p.to_path_buf()
}

/// The index path of `candidate` under `index_root`, `/`-joined; `None`
/// when the candidate is not under the root (an existing file outside
/// the walked root stays unresolved, T-ONB-04).
fn rel_index_path(candidate: &Path, index_root: &Path) -> Option<String> {
    let join = |rel: &Path| -> String {
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    };
    if let Ok(rel) = candidate.strip_prefix(index_root) {
        return Some(join(rel));
    }
    let plain_c = strip_verbatim(candidate);
    let plain_r = strip_verbatim(index_root);
    if let Ok(rel) = plain_c.strip_prefix(&plain_r) {
        return Some(join(rel));
    }
    let real_c = candidate.canonicalize().ok()?;
    let real_r = index_root.canonicalize().ok()?;
    real_c.strip_prefix(&real_r).ok().map(join)
}

/// The file part of a typed target and the selector suffix that
/// follows it (`::symbol`, `:line`, ...), shared by the translation
/// below and by the outside/excluded explanation (T-RUST-19FD).
fn target_path_parts(obj: &str) -> (String, String) {
    match parse_qualified_target(obj) {
        Some(QualifiedTarget::Symbol { path, symbol }) => {
            (path.to_owned(), format!("::{symbol}"))
        }
        Some(QualifiedTarget::SingleSymbol { path, symbol }) => {
            (path.to_owned(), format!(":{symbol}"))
        }
        Some(QualifiedTarget::HashSymbol { path, symbol }) => {
            (path.to_owned(), format!("#{symbol}"))
        }
        Some(QualifiedTarget::Line { path, line }) => (path.to_owned(), format!(":{line}")),
        Some(QualifiedTarget::Id { path, line, symbol }) => {
            (path.to_owned(), format!(":{line}:{symbol}"))
        }
        None => {
            let (arch, simbolo) = split_surface_target(obj);
            let es_file_symbol = !arch.is_empty()
                && arch != obj
                && (arch.contains('/') || arch.contains('\\'))
                && !simbolo.is_empty()
                && !simbolo.contains('/')
                && !simbolo.contains('\\');
            if es_file_symbol {
                (arch, format!(":{simbolo}"))
            } else {
                (obj.to_owned(), String::new())
            }
        }
    }
}

/// Last-attempt path translation (T-ONB-04): `obj` as typed from the
/// project root, the cwd or absolute (both separators accepted) that
/// names an existing file under the indexed root becomes the index
/// path, keeping any `::symbol` / `:line` / `:symbol` selector. Needs
/// `cfg.index_root`; without it there is nothing to translate against.
fn translate_target_path(
    cfg: &ProjectConfig,
    files_all: &BTreeSet<&str>,
    obj: &str,
) -> Option<String> {
    if cfg.index_root.as_os_str().is_empty() {
        return None;
    }
    let (raw_path, suffix) = target_path_parts(obj);
    let path_norm = raw_path.replace('\\', "/");
    let p = Path::new(&path_norm);
    let mut candidates: Vec<PathBuf> = Vec::new();
    if p.is_absolute() {
        candidates.push(mcview_facts::absolute(p));
    } else {
        let mut bases: Vec<PathBuf> = Vec::new();
        if !cfg.project_root.as_os_str().is_empty() {
            bases.push(cfg.project_root.clone());
        }
        if let Ok(cwd) = std::env::current_dir() {
            bases.push(cwd);
        }
        bases.push(cfg.index_root.clone());
        bases.dedup();
        for b in &bases {
            candidates.push(mcview_facts::absolute(&b.join(p)));
        }
    }
    let index_root = mcview_facts::absolute(&cfg.index_root);
    for cand in &candidates {
        if !cand.is_file() {
            continue;
        }
        let Some(rel) = rel_index_path(cand, &index_root) else {
            continue;
        };
        if rel.is_empty() || !files_all.contains(rel.as_str()) {
            continue;
        }
        return Some(format!("{rel}{suffix}"));
    }
    None
}

/// `/`-joined relative path of `path` under `base`, if it lives there.
fn slash_rel(path: &Path, base: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    if rel.as_os_str().is_empty() {
        return None;
    }
    Some(
        rel.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
    )
}

/// The project base an outside-root explanation is bounded by
/// (T-RUST-19FD): the folder holding `mcview.toml` when the config
/// carries it, else the cwd when the walked root lives under it (an
/// index opened without a config path, as the MCP server does, still
/// runs from the project folder). Canonical, so symlink escapes are
/// seen for what they leave.
fn base_proyecto(cfg: &ProjectConfig, index_real: &Path) -> Option<PathBuf> {
    if !cfg.project_root.as_os_str().is_empty() {
        return mcview_facts::absolute(&cfg.project_root)
            .canonicalize()
            .ok();
    }
    let cwd = std::env::current_dir().ok()?.canonicalize().ok()?;
    index_real.starts_with(&cwd).then_some(cwd)
}

/// The configured root as the user wrote it (T-RUST-19FD): the walked
/// root relative to the project base, or `.` when they coincide.
/// `None` without a base to compare.
fn configured_root_rel(index_real: &Path, project_real: &Path) -> String {
    if index_real == project_real {
        return ".".to_owned();
    }
    slash_rel(index_real, project_real).unwrap_or_else(|| {
        index_real
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".".to_owned())
    })
}

/// Why an existing file under the configured root was not measured
/// (T-RUST-19FD): the `[exclude]` entry that keeps it out, by the same
/// rules the walk prunes with — a declared directory rule (name or
/// path, [`mcview_facts::DirRule`]) over any ancestor folder, or an
/// exclude pattern over the root-relative path. `None` when no rule
/// matches (the file is simply not in the graph for another reason)
/// and the error keeps its current shape.
fn causa_exclusion(cfg: &ProjectConfig, rel: &str) -> Option<String> {
    let mut ancestros: Vec<String> = Vec::new();
    let mut prefijo = String::new();
    for seg in rel.split('/').take(rel.split('/').count().saturating_sub(1)) {
        if !prefijo.is_empty() {
            prefijo.push('/');
        }
        prefijo.push_str(seg);
        ancestros.push(prefijo.clone());
    }
    let declaradas: Vec<mcview_facts::DirRule> = cfg
        .declared_exclude_dirs
        .iter()
        .map(|d| mcview_facts::DirRule::parse(d))
        .collect();
    let mut seguidos: Option<std::collections::BTreeSet<String>> = None;
    for entry in &cfg.ignored_dirs {
        let regla = mcview_facts::DirRule::parse(entry);
        if !ancestros.iter().any(|a| regla.matches(a)) {
            continue;
        }
        // T-RUST-19FP: una fija condicional no explica a un archivo que
        // git sigue (la carpeta no se poda y el archivo entra); una
        // entrada declarada sí, aunque git lo siga.
        let es_declarada = declaradas.contains(&regla)
            || !mcview_facts::DEFAULT_IGNORED.contains(&entry.as_str());
        let condicional = matches!(&regla, mcview_facts::DirRule::Name(n)
            if mcview_facts::CONDITIONAL_IGNORED.contains(&n.as_str()));
        if condicional && !es_declarada {
            let seg = seguidos
                .get_or_insert_with(|| mcview_facts::tracked_files(&cfg.index_root));
            if seg.contains(rel) {
                continue;
            }
        }
        return Some(format!("excluded by the ignore rules (`{entry}`)"));
    }
    for patron in &cfg.excluded_patterns {
        if regex::Regex::new(patron).is_ok_and(|rx| rx.is_match(rel)) {
            return Some(format!("excluded by an [exclude] pattern (`{patron}`)"));
        }
    }
    None
}

/// One extra error line for a target that names an existing file the
/// measured tree does not hold (T-RUST-19FD, since 0.7.0): outside the
/// configured root, or under it but excluded. The file is never
/// resolved — only explained — and its text is never read beyond
/// existence. The path is tried exactly as in
/// [`translate_target_path`] (project root, cwd, absolute) and then
/// checked against the *real* roots: a candidate whose canonical
/// path escapes the project (a link pointing out, `..` leaving it, a
/// path from another folder) keeps the plain error, as before.
fn explicar_fuera_o_excluido(
    cfg: &ProjectConfig,
    files_all: &BTreeSet<&str>,
    obj: &str,
) -> Option<String> {
    if cfg.index_root.as_os_str().is_empty() {
        return None;
    }
    let (raw_path, _suffix) = target_path_parts(obj);
    // A bare name is a symbol target, not a file: only a path (with a
    // separator or an extension) can name the file this explains.
    if raw_path.is_empty()
        || !(raw_path.contains('/')
            || raw_path.contains('\\')
            || raw_path.contains('.'))
    {
        return None;
    }
    let path_norm = raw_path.replace('\\', "/");
    let p = Path::new(&path_norm);
    let mut candidates: Vec<PathBuf> = Vec::new();
    if p.is_absolute() {
        candidates.push(mcview_facts::absolute(p));
    } else {
        let mut bases: Vec<PathBuf> = Vec::new();
        if !cfg.project_root.as_os_str().is_empty() {
            bases.push(cfg.project_root.clone());
        }
        if let Ok(cwd) = std::env::current_dir() {
            bases.push(cwd);
        }
        bases.push(cfg.index_root.clone());
        bases.dedup();
        for b in &bases {
            candidates.push(mcview_facts::absolute(&b.join(p)));
        }
    }
    let index_root = mcview_facts::absolute(&cfg.index_root);
    let index_real = index_root.canonicalize().ok()?;
    let project_real = base_proyecto(cfg, &index_real);
    let root_rel = project_real.as_ref().map(|p| configured_root_rel(&index_real, p));
    for cand in &candidates {
        if !cand.is_file() {
            continue;
        }
        let Ok(real) = cand.canonicalize() else {
            continue;
        };
        if let Some(rel) = slash_rel(&real, &index_real) {
            if files_all.contains(rel.as_str()) {
                continue;
            }
            if let Some(causa) = causa_exclusion(cfg, &rel) {
                let raiz = root_rel.as_deref().unwrap_or(".");
                return Some(format!(
                    "{} exists under the configured root (`{}`) but is {} and was not measured",
                    display(&rel),
                    display(raiz),
                    causa
                ));
            }
            // Existe pero no se analiza: sin sugerir otro archivo.
            let raiz = root_rel.as_deref().unwrap_or(".");
            return Some(format!(
                "{} exists under the configured root (`{}`) but is not analyzed by mcview and was not measured",
                display(&rel),
                display(raiz)
            ));
        }
        if let (Some(project), Some(raiz)) = (&project_real, &root_rel) {
            if *project != index_real {
                if let Some(rel) = slash_rel(&real, project) {
                    return Some(format!(
                        "{} exists in the project but outside the configured root ({}), so it was not measured",
                        display(&rel),
                        display(raiz)
                    ));
                }
            }
        }
    }
    None
}

/// `views/orient.py:resolve` against an empty seam catalog (see the
/// module note): the calls `orient` itself makes.
pub fn resolve(graph: &Graph, cfg: &ProjectConfig, target: &str) -> ResolveOutcome {
    resolve_with_seams(graph, cfg, target, &SeamCatalog::new())
}

/// `views/orient.py:resolve`: a declared module, a path, or a symbol name,
/// tried in that order — surfaces first, then the qualified forms of
/// T-RUST-19EW (`ruta::símbolo`, `ruta:símbolo`, `ruta:línea`,
/// `ruta:línea:símbolo`, `ruta#símbolo`), `file:symbol`, module (exact,
/// then prefix), path, symbol name, seam
/// literal. Nothing is guessed: if nothing resolves, the candidates come
/// back in the error. As a last attempt (T-ONB-04), an existing file
/// path under the indexed root typed from the project root, the cwd or
/// absolute translates to the index path; the error then names up to
/// three similar names after its unchanged first line.
pub fn resolve_with_seams(
    graph: &Graph,
    cfg: &ProjectConfig,
    target: &str,
    catalog: &SeamCatalog,
) -> ResolveOutcome {
    resolve_inner(graph, cfg, target, catalog, true, false)
}

fn resolve_inner(
    graph: &Graph,
    cfg: &ProjectConfig,
    target: &str,
    catalog: &SeamCatalog,
    allow_translation: bool,
    explicar_fuera: bool,
) -> ResolveOutcome {
    let obj = target.trim().trim_end_matches('/');
    let plegado = fold(obj);

    let index: BTreeMap<&str, &crate::graph::Symbol> =
        graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut files_all: BTreeSet<&str> = graph.symbols.iter().map(|s| s.file.as_str()).collect();
    // Un archivo sin símbolos también es una ruta que resuelve.
    files_all.extend(graph.analyzed_files.iter().map(String::as_str));

    // 0 — declared surface, the most specific thing anybody said.
    for (name, targets) in &cfg.surfaces {
        if fold(name) != plegado {
            continue;
        }
        let mut archivos: BTreeSet<String> = BTreeSet::new();
        let mut exactos: BTreeSet<String> = BTreeSet::new();
        for t in targets {
            match resolve_with_seams(graph, cfg, t, catalog) {
                ResolveOutcome::Error(_) => continue,
                ResolveOutcome::Target(d) => {
                    archivos.extend(d.files.iter().cloned());
                    match d.symbol_ids {
                        Some(ids) => exactos.extend(ids),
                        None if !d.choices.is_empty() => {
                            exactos.extend(ids_of_choices(graph, &d.choices))
                        }
                        None => exactos.extend(
                            graph
                                .symbols
                                .iter()
                                .filter(|s| &s.name == t)
                                .map(|s| s.id.clone()),
                        ),
                    }
                }
            }
        }
        if !exactos.is_empty() {
            let files: BTreeSet<String> = exactos
                .iter()
                .filter_map(|id| index.get(id.as_str()))
                .map(|s| s.file.clone())
                .collect();
            return ResolveOutcome::Target(ResolvedTarget {
                kind: "surface".to_owned(),
                name: name.clone(),
                files: files.into_iter().collect(),
                symbol_ids: Some(exactos.into_iter().collect()),
                seam: None,
                choices: Vec::new(),
                excluded: Vec::new(),
            });
        }
        if !archivos.is_empty() {
            return ResolveOutcome::Target(ResolvedTarget {
                kind: "surface".to_owned(),
                name: name.clone(),
                files: archivos.into_iter().collect(),
                symbol_ids: None,
                seam: None,
                choices: Vec::new(),
                excluded: Vec::new(),
            });
        }
        // Declared but nothing under it resolved: fall through, as Python.
    }

    // 0.4 — las formas calificadas de T-RUST-19EW: la ruta elige la
    // definición, sea producto o externa (T-RUST-19DL). Un `Tipo::método`
    // sin archivo no matchea y sigue su curso como nombre. La ruta exacta
    // gana (T-RUST-19EW): un archivo cuyo nombre trae `#` o `:` no se
    // parte como selector. `ruta:símbolo` conserva la salida del paso
    // 0.5 (sin `choices`), que es la que `--sequence` siempre listó.
    let obj_slash = obj.replace('\\', "/");
    let exact_file = files_all.contains(obj) || files_all.contains(obj_slash.as_str());
    if !exact_file {
        if let Some(q) = parse_qualified_target(obj) {
            let selected = select_qualified(graph, &q);
            if !selected.is_empty() {
                let ids: BTreeSet<String> = selected.iter().map(|s| s.id.clone()).collect();
                let files: BTreeSet<String> = selected.iter().map(|s| s.file.clone()).collect();
                let choices: Vec<SymbolChoice> =
                    if matches!(q, QualifiedTarget::SingleSymbol { .. }) {
                        Vec::new()
                    } else {
                        selected
                            .iter()
                            .map(|s| SymbolChoice {
                                file: s.file.clone(),
                                name: s.name.clone(),
                                line: s.line,
                                product: !cfg.is_external(&s.file),
                            })
                            .collect()
                    };
                return ResolveOutcome::Target(ResolvedTarget {
                    kind: "symbol".to_owned(),
                    name: obj.to_owned(),
                    files: files.into_iter().collect(),
                    symbol_ids: Some(ids.into_iter().collect()),
                    seam: None,
                    choices,
                    excluded: Vec::new(),
                });
            }
        }
    }

    // 0.5 — `file.py:symbol`, a first-class target form.
    let (arch_obj, simbolo_obj) = split_surface_target(obj);
    if !arch_obj.is_empty() && !exact_file {
        let ids: BTreeSet<String> = graph
            .symbols
            .iter()
            .filter(|s| s.name == simbolo_obj && s.file == arch_obj)
            .map(|s| s.id.clone())
            .collect();
        if !ids.is_empty() {
            let files: BTreeSet<String> = ids
                .iter()
                .filter_map(|id| index.get(id.as_str()))
                .map(|s| s.file.clone())
                .collect();
            return ResolveOutcome::Target(ResolvedTarget {
                kind: "symbol".to_owned(),
                name: obj.to_owned(),
                files: files.into_iter().collect(),
                symbol_ids: Some(ids.into_iter().collect()),
                seam: None,
                choices: Vec::new(),
                excluded: Vec::new(),
            });
        }
    }

    // T-RUST-19GO (5): consulta calificada sin archivo (`Tipo::método`,
    // `módulo::Tipo`, `crate::…`). `archivo::símbolo` ya tuvo su turno
    // arriba (0.4) y conserva la prioridad; si nada calza con el
    // calificador, se sigue el curso de hoy y nunca se responde sobre
    // otro símbolo de igual nombre. Con varias definiciones calzando,
    // quedan todas como choices (el nombre repetido de hoy).
    if obj.contains("::") {
        let selected = matches_por_nombre_calificado(graph, obj);
        if !selected.is_empty() {
            let mut kept: Vec<&crate::graph::Symbol> = Vec::new();
            let mut left_out: Vec<&crate::graph::Symbol> = Vec::new();
            for s in &selected {
                if cfg.is_external(&s.file) {
                    left_out.push(s);
                } else {
                    kept.push(s);
                }
            }
            if kept.is_empty() {
                kept = left_out;
                left_out = Vec::new();
            }
            let choice = |s: &crate::graph::Symbol| SymbolChoice {
                file: s.file.clone(),
                name: s.name.clone(),
                line: s.line,
                product: !cfg.is_external(&s.file),
            };
            let ids: BTreeSet<String> =
                kept.iter().map(|s| s.id.clone()).collect();
            let files: BTreeSet<String> =
                kept.iter().map(|s| s.file.clone()).collect();
            return ResolveOutcome::Target(ResolvedTarget {
                kind: "symbol".to_owned(),
                name: obj.to_owned(),
                files: files.into_iter().collect(),
                symbol_ids: Some(ids.into_iter().collect()),
                seam: None,
                choices: kept.iter().map(|s| choice(s)).collect(),
                excluded: left_out.iter().map(|s| choice(s)).collect(),
            });
        }
    }

    // 1 — declared module (exact, then by prefix).
    for name in cfg.modules.keys() {
        if fold(name) == plegado {
            return ResolveOutcome::Target(by_module(graph, cfg, name));
        }
    }
    let coincidencias: Vec<String> = cfg
        .modules
        .keys()
        .filter(|n| fold(n).contains(&plegado))
        .cloned()
        .collect();
    if coincidencias.len() == 1 {
        return ResolveOutcome::Target(by_module(graph, cfg, &coincidencias[0]));
    }

    // T-RUST-19R: la raíz (`.`) es el alcance de todo el árbol:
    // cuenta los homónimos de todos los archivos sin cambiar lo que
    // cada subcarpeta reporta por sí sola.
    if obj == "." || obj.is_empty() {
        let all: Vec<String> = files_all.iter().map(|s| s.to_string()).collect();
        if !all.is_empty() {
            return ResolveOutcome::Target(ResolvedTarget {
                kind: "path".to_owned(),
                name: ".".to_owned(),
                files: all,
                symbol_ids: None,
                seam: None,
                choices: Vec::new(),
                excluded: Vec::new(),
            });
        }
    }

    // 2 — path: file or directory, relative to the project root.
    let path_files: Vec<String> = files_all
        .iter()
        .filter(|a| **a == obj || a.starts_with(&format!("{obj}/")))
        .map(|a| a.to_string())
        .collect();
    if !path_files.is_empty() {
        return ResolveOutcome::Target(ResolvedTarget {
            kind: "path".to_owned(),
            name: obj.to_owned(),
            files: path_files,
            symbol_ids: None,
            seam: None,
            choices: Vec::new(),
            excluded: Vec::new(),
        });
    }

    // 3 — symbol name: it orients on the file where it lives. A name
    // defined in product and in declared external code starts from the
    // product one; the external definitions are named, not mixed in
    // (T-RUST-19DL). With several product definitions, all stay.
    let named: Vec<&crate::graph::Symbol> =
        graph.symbols.iter().filter(|s| s.name == obj).collect();
    if !named.is_empty() {
        let mut kept: Vec<&crate::graph::Symbol> = Vec::new();
        let mut left_out: Vec<&crate::graph::Symbol> = Vec::new();
        for s in &named {
            if cfg.is_external(&s.file) {
                left_out.push(s);
            } else {
                kept.push(s);
            }
        }
        if kept.is_empty() {
            kept = left_out;
            left_out = Vec::new();
        }
        let choice = |s: &crate::graph::Symbol| SymbolChoice {
            file: s.file.clone(),
            name: s.name.clone(),
            line: s.line,
            product: !cfg.is_external(&s.file),
        };
        let name_files: BTreeSet<String> = kept.iter().map(|s| s.file.clone()).collect();
        return ResolveOutcome::Target(ResolvedTarget {
            kind: "symbol".to_owned(),
            name: obj.to_owned(),
            files: name_files.into_iter().collect(),
            symbol_ids: None,
            seam: None,
            choices: kept.iter().map(|s| choice(s)).collect(),
            excluded: left_out.iter().map(|s| choice(s)).collect(),
        });
    }

    // 4 — a seam literal: a table, an RPC, a route, a tool.
    let findings = seam_search(catalog, obj);
    if !findings.is_empty() {
        let files: BTreeSet<String> = findings
            .iter()
            .flat_map(|f| f.where_.iter())
            .map(|loc| loc.split(':').next().unwrap_or(loc).to_owned())
            .collect();
        return ResolveOutcome::Target(ResolvedTarget {
            kind: "seam".to_owned(),
            name: obj.to_owned(),
            files: files.into_iter().collect(),
            symbol_ids: None,
            seam: Some(findings),
            choices: Vec::new(),
            excluded: Vec::new(),
        });
    }

    // Last attempt (T-ONB-04): everything above failed, so a current
    // reading always wins over this translation. The recursive call
    // carries allow_translation=false: it either resolves now or the
    // original error stands (naming the target as typed).
    if allow_translation {
        if let Some(translated) = translate_target_path(cfg, &files_all, obj) {
            if translated != obj {
                if let ResolveOutcome::Target(d) =
                    resolve_inner(graph, cfg, &translated, catalog, false, explicar_fuera)
                {
                    return ResolveOutcome::Target(d);
                }
            }
        }
    }

    // Con aviso de fuera: sin sugerencias.
    let linea_fuera = if explicar_fuera {
        explicar_fuera_o_excluido(cfg, &files_all, obj)
    } else {
        None
    };
    let mut error = format!("did not resolve: {}", display(target));
    let similares = if linea_fuera.is_none() {
        similar_names(graph, cfg, obj)
    } else {
        Vec::new()
    };
    if !similares.is_empty() {
        let nombres: Vec<String> = similares.iter().map(|s| display(s)).collect();
        error.push_str(&format!("\n  did you mean: {}", nombres.join(", ")));
    }
    // T-RUST-19EW: un intento calificado que no resuelve muestra un
    // ejemplo de forma válida y, si el archivo existe, los nombres
    // parecidos de ese archivo. Un nombre pelado conserva su error
    // exacto histórico.
    if parse_qualified_target(obj).is_some() || obj.contains("::") || obj.contains('#') {
        error.push_str(&format!("\n{VALID_FORMS_LINE}"));
        if let Some((file, symbol)) = qualified_parts(obj) {
            if files_all.contains(file.as_str()) {
                let nombres = names_in_file(graph, &file, &symbol);
                if !nombres.is_empty() {
                    let listados: Vec<String> =
                        nombres.iter().map(|s| display(s)).collect();
                    error.push_str(&format!("\n  in {}: {}", display(&file), listados.join(", ")));
                }
            }
        }
    }
    // T-RUST-19FD (since 0.7.0): a target naming an existing file the
    // measured tree does not hold says why — outside the configured
    // root, or under it but excluded. Only `orient` asks for this line:
    // `--impact` keeps its own error shape (T-RUST-19FB territory).
    if let Some(linea) = &linea_fuera {
        error.push_str(&format!("\n  {linea}"));
    }
    ResolveOutcome::Error(ResolveError {
        error,
        modules: cfg.modules.keys().cloned().collect(),
        coincidencias,
    })
}

/// One `neighbors` row: a file on the other side of the target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NeighborRow {
    pub file: String,
    pub refs: f64,
    pub mass_pct: f64,
}

/// `neighbors`' result: who enters, where it exits, and how many files
/// link only ambiguously (counted, not listed — weak evidence).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Neighbors {
    pub incoming: Vec<NeighborRow>,
    pub outgoing: Vec<NeighborRow>,
    pub incoming_ambiguous: usize,
    pub outgoing_ambiguous: usize,
    /// Every incoming file with at least one firm reference, before the
    /// `top` cap (T-RUST-19DF), mapped to the origin symbols that reference
    /// the target firmly. A file linked only ambiguously is not here; it is
    /// in `incoming_ambiguous`. The origins keep the production tally
    /// honest: a test symbol inside a `src/` file does not make its file
    /// production. Internal plumbing of `orient`, kept out of the
    /// serialized shape.
    #[serde(skip)]
    pub firm_incoming: BTreeMap<String, BTreeSet<String>>,
}

/// `true` if `origin -> target` is firm evidence: a strong edge or a
/// strong module reference. The same rule separates firm neighbor rows
/// from ambiguous ones (T-RUST-19BO) and counts `firm_users`
/// (T-RUST-19DF).
fn firme(graph: &Graph, origin: &str, target: &str) -> bool {
    graph
        .strong_edges
        .get(origin)
        .is_some_and(|ts| ts.iter().any(|t| t == target))
        || graph
            .strong_module_refs
            .get(origin)
            .is_some_and(|ts| ts.iter().any(|t| t == target))
}

/// `true` si la referencia firme desde `origin` a alguno de `targets` es de
/// producto. `origin` puede ser un símbolo (arista fuerte) o un archivo
/// (referencia de módulo: el origen es el archivo, no un símbolo).
///
/// Un archivo de producto cuenta salvo que TODOS sus usos del objetivo
/// vengan de símbolos bajo `#[test]`/`#[cfg(test)]`: un `use`/`import` cuyo
/// único uso es un test no convierte al archivo en producción (src/solo.rs
/// del fixture Rust). Sin usos de símbolo (llamada a nivel de módulo) el
/// archivo habla por sí mismo.
fn origen_es_producto<F>(
    graph: &Graph,
    index: &BTreeMap<&str, &crate::graph::Symbol>,
    cfg: &ProjectConfig,
    origin: &str,
    targets: &BTreeSet<String>,
    test_sym: &F,
) -> bool
where
    F: Fn(&str, u32, &str) -> bool,
{
    if let Some(s) = index.get(origin) {
        return es_producto(cfg, s, test_sym);
    }
    if !cfg.is_product(origin) {
        return false;
    }
    let mut usos = false;
    for (o, destinations) in &graph.strong_edges {
        let Some(so) = index.get(o.as_str()) else {
            continue;
        };
        if so.file.as_str() != origin || !destinations.iter().any(|d| targets.contains(d)) {
            continue;
        }
        usos = true;
        if !test_sym(&so.file, so.line, &so.name) {
            return true;
        }
    }
    !usos
}

/// Files that firmly reference any of `targets` from another symbol, and
/// how many of them have at least one reference from a product origin.
/// The target's own file counts (a helper beside the symbol is a user);
/// a symbol calling itself (recursion) does not. When a name lives in
/// several files `targets` holds every id of it, so their users add up once
/// per file. A firm module reference (its origin is the file) counts too,
/// for a file and a symbol target alike.
fn firm_users_of_symbols<F>(
    graph: &Graph,
    targets: &BTreeSet<String>,
    cfg: &ProjectConfig,
    test_sym: &F,
) -> (usize, usize)
where
    F: Fn(&str, u32, &str) -> bool,
{
    let index: BTreeMap<&str, &crate::graph::Symbol> =
        graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let idx = graph.index();
    let mut users: BTreeSet<&str> = BTreeSet::new();
    let mut production: BTreeSet<&str> = BTreeSet::new();
    for (origin, destinations) in &graph.strong_edges {
        let Some(so) = index.get(origin.as_str()) else {
            continue;
        };
        for destination in destinations {
            if destination == origin || !targets.contains(destination) {
                continue;
            }
            // T-RUST-19GT: un import dentro de la función sin ningún
            // uso real tampoco cuenta (la ficha lo aparta aparte).
            if solo_importa(graph, &idx, origin, destination).is_some() {
                continue;
            }
            // T-RUST-19GO (1): un enlace de viveza sin sitio real no
            // cuenta como uso (la ficha ya lo aparta a `linked`).
            if only_a_link(graph, &idx, origin, destination) {
                continue;
            }
            users.insert(so.file.as_str());
            if es_producto(cfg, so, test_sym) {
                production.insert(so.file.as_str());
            }
        }
    }
    for (origin, destinations) in &graph.strong_module_refs {
        if !destinations.iter().any(|d| targets.contains(d)) {
            continue;
        }
        users.insert(origin.as_str());
        if origen_es_producto(graph, &index, cfg, origin, targets, test_sym) {
            production.insert(origin.as_str());
        }
    }
    // T-RUST-19GO (2): implementar el trait es uso firme en `--orient`.
    // T-RUST-19GP (D): un tipo `NS.Tipo` también es uso firme del tipo.
    // Una sola pasada: `users`/`production` son conjuntos, el orden de
    // inserción no cuenta y un `via` no es `impl:` y `ns:` a la vez.
    for (target, filas) in &graph.via_uses {
        if !targets.contains(target.as_str()) {
            continue;
        }
        for f in filas {
            if tipo_de_impl(&f.via).is_none() && !f.via.starts_with("ns:") {
                continue;
            }
            users.insert(f.file.as_str());
            if origen_es_producto(graph, &index, cfg, &f.file, targets, test_sym) {
                production.insert(f.file.as_str());
            }
        }
    }
    (users.len(), production.len())
}

/// The file/module tally over `neighbors`: same incoming files, with a file
/// in production only when one of its firm references comes from a product
/// origin (a product symbol, or a product file for a module reference).
fn firm_users_of_files<F>(
    graph: &Graph,
    v: &Neighbors,
    index: &BTreeMap<&str, &crate::graph::Symbol>,
    targets: &BTreeSet<String>,
    cfg: &ProjectConfig,
    test_sym: &F,
) -> (usize, usize)
where
    F: Fn(&str, u32, &str) -> bool,
{
    let production = v
        .firm_incoming
        .values()
        .filter(|origins| {
            origins.iter().any(|id| {
                origen_es_producto(graph, index, cfg, id, targets, test_sym)
            })
        })
        .count();
    (v.firm_incoming.len(), production)
}

/// Who enters the target and where it exits to, aggregated per file,
/// ordered by the mass of the file on the OTHER side. Only neighbors with
/// at least one unambiguous reference are listed; the ambiguous-only ones
/// are counted separately.
pub fn neighbors(
    graph: &Graph,
    inside: &BTreeSet<String>,
    files: &BTreeSet<String>,
    file_mass: &BTreeMap<String, f64>,
) -> Neighbors {
    let index: BTreeMap<&str, &crate::graph::Symbol> =
        graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let file_of = |extremo: &str| -> String {
        index
            .get(extremo)
            .map(|s| s.file.clone())
            .unwrap_or_else(|| extremo.to_owned())
    };

    let mut seen_in: Vec<String> = Vec::new();
    let mut seen_out: Vec<String> = Vec::new();
    let mut incoming: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    let mut outgoing: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    let mut firm_incoming: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    // T-RUST-19GO (1+2): el trait de cada implementación (canal
    // `impl:` de `via_uses`) y cuántas entradas sintéticas trae cada
    // par. El enlace trait→método que `enlazar_impl_trait_19m` crea
    // para la viveza no cuenta como uso en ningún sentido; si entre
    // los dos archivos hay además un uso real, su peso queda.
    let impl_files: BTreeMap<String, BTreeSet<String>> = graph
        .via_uses
        .iter()
        .filter_map(|(trait_id, filas)| {
            let files: BTreeSet<String> = filas
                .iter()
                .filter(|f| tipo_de_impl(&f.via).is_some())
                .map(|f| f.file.clone())
                .collect();
            (!files.is_empty()).then_some((trait_id.clone(), files))
        })
        .collect();
    let mut sinteticos: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (o, es) in &graph.synthetic_call_order {
        for (_, t) in es {
            *sinteticos.entry((o.clone(), t.clone())).or_default() += 1;
        }
    }

    for w in &graph.weights {
        let origin = w.origin.as_str();
        let target_node = w.target.as_str();
        let o_dentro = inside.contains(origin) || files.contains(&file_of(origin));
        let d_inside = inside.contains(target_node);
        if o_dentro == d_inside {
            continue; // interno, o ajeno al target
        }
        let mut peso = w.weight;
        if let Some(archivos_impl) = impl_files.get(origin) {
            if archivos_impl.contains(&file_of(target_node)) {
                if let Some(n) =
                    sinteticos.get(&(origin.to_owned(), target_node.to_owned()))
                {
                    peso = (peso - *n as f64).max(0.0);
                }
            }
        }
        if peso <= 0.0 {
            continue;
        }
        let unambiguous = firme(graph, origin, target_node);
        let (side, seen) = if d_inside {
            (&mut incoming, &mut seen_in)
        } else {
            (&mut outgoing, &mut seen_out)
        };
        let other = file_of(if d_inside { origin } else { target_node });
        let e = side.entry(other.clone()).or_insert_with(|| {
            seen.push(other.clone());
            (0.0, 0.0)
        });
        e.0 += peso;
        if unambiguous {
            e.1 += peso;
            if d_inside {
                firm_incoming
                    .entry(other.clone())
                    .or_default()
                    .insert(origin.to_owned());
            }
        }
    }

    // T-RUST-19GO (2) rework: implementar cuenta como uso firme entre
    // el archivo del impl y el del trait (1.0 por archivo), en los dos
    // sentidos según el lado del target: la fila entra cuando el trait
    // está en `inside` (no cuando su archivo está en `files`), y el
    // archivo del impl ve al trait en «de qué depende» cuando el impl
    // está en el target y el trait no. No mueve la viveza.
    for (trait_id, archivos) in &impl_files {
        let Some(tsym) = index.get(trait_id.as_str()) else {
            continue;
        };
        let trait_dentro = inside.contains(trait_id);
        for archivo in archivos {
            if trait_dentro {
                if files.contains(archivo) {
                    continue;
                }
                let e = incoming.entry(archivo.clone()).or_insert_with(|| {
                    seen_in.push(archivo.clone());
                    (0.0, 0.0)
                });
                e.0 += 1.0;
                e.1 += 1.0;
                firm_incoming
                    .entry(archivo.clone())
                    .or_default()
                    .insert(archivo.clone());
            } else if files.contains(archivo) && !files.contains(&tsym.file) {
                let e = outgoing.entry(tsym.file.clone()).or_insert_with(|| {
                    seen_out.push(tsym.file.clone());
                    (0.0, 0.0)
                });
                e.0 += 1.0;
                e.1 += 1.0;
            }
        }
    }

    // Tipo `NS.Tipo`: solo destinos de `inside`, sin copiar el mapa.
    for dest_id in inside {
        let Some(filas) = graph.via_uses.get(dest_id) else {
            continue;
        };
        let mut vistos: BTreeSet<&str> = BTreeSet::new();
        for f in filas.iter().filter(|f| f.via.starts_with("ns:")) {
            if !vistos.insert(f.file.as_str()) || files.contains(&f.file) {
                continue;
            }
            if incoming.get(&f.file).is_some_and(|e| e.1 > 0.0) {
                continue;
            }
            let e = incoming.entry(f.file.clone()).or_insert_with(|| {
                seen_in.push(f.file.clone());
                (0.0, 0.0)
            });
            if e.1 == 0.0 {
                e.0 = 0.0;
            }
            e.0 += 1.0;
            e.1 += 1.0;
            firm_incoming
                .entry(f.file.clone())
                .or_default()
                .insert(f.file.clone());
        }
    }

    // El otro sentido: el archivo que escribe `NS.Tipo` depende del que lo define.
    for (dest_id, filas) in &graph.via_uses {
        if inside.contains(dest_id)
            || !filas.iter().any(|f| f.via.starts_with("ns:") && files.contains(&f.file))
        {
            continue;
        }
        let Some(tsym) = index.get(dest_id.as_str()) else {
            continue;
        };
        if files.contains(&tsym.file) || outgoing.get(&tsym.file).is_some_and(|e| e.1 > 0.0) {
            continue;
        }
        let e = outgoing.entry(tsym.file.clone()).or_insert_with(|| {
            seen_out.push(tsym.file.clone());
            (0.0, 0.0)
        });
        *e = (1.0, 1.0);
    }

    // Sin símbolos: vecinos desde `file_refs`.
    if inside.is_empty() {
        for (origen, destinos) in &graph.file_refs {
            if files.contains(origen) {
                continue;
            }
            if destinos.iter().any(|d| files.contains(d)) && !incoming.contains_key(origen) {
                let e = incoming.entry(origen.clone()).or_insert_with(|| {
                    seen_in.push(origen.clone());
                    (0.0, 0.0)
                });
                e.0 += 1.0;
                e.1 += 1.0;
                firm_incoming
                    .entry(origen.clone())
                    .or_default()
                    .insert(origen.clone());
            }
        }
        for objetivo in files {
            if let Some(destinos) = graph.file_refs.get(objetivo) {
                for dest in destinos {
                    if files.contains(dest) || outgoing.contains_key(dest) {
                        continue;
                    }
                    let e = outgoing.entry(dest.clone()).or_insert_with(|| {
                        seen_out.push(dest.clone());
                        (0.0, 0.0)
                    });
                    e.0 += 1.0;
                    e.1 += 1.0;
                }
            }
        }
    }

    fn rows(
        agregado: &BTreeMap<String, (f64, f64)>,
        seen: &[String],
        file_mass: &BTreeMap<String, f64>,
    ) -> (Vec<NeighborRow>, usize) {
        let mut rows: Vec<NeighborRow> = seen
            .iter()
            .filter_map(|a| {
                let &(p, f) = agregado.get(a)?;
                (f > 0.0).then(|| NeighborRow {
                    file: a.clone(),
                    refs: py_round(p, 1),
                    mass_pct: 100.0 * file_mass.get(a).copied().unwrap_or(0.0),
                })
            })
            .collect();
        // Stable: ties keep first-seen order, as Python's dict order does.
        rows.sort_by(|a, b| {
            b.mass_pct
                .partial_cmp(&a.mass_pct)
                .unwrap_or(Ordering::Equal)
                .then_with(|| b.refs.partial_cmp(&a.refs).unwrap_or(Ordering::Equal))
        });
        let ambiguous = agregado.values().filter(|&&(_, f)| f <= 0.0).count();
        (rows, ambiguous)
    }

    let (inbound, ent_amb) = rows(&incoming, &seen_in, file_mass);
    let (outbound, sal_amb) = rows(&outgoing, &seen_out, file_mass);
    Neighbors {
        incoming: inbound,
        outgoing: outbound,
        incoming_ambiguous: ent_amb,
        outgoing_ambiguous: sal_amb,
        firm_incoming,
    }
}

/// The fraction of the target's references that stay inside it, over the
/// complete graph. Below `COHESION_MINIMA` the target is crosscutting.
pub fn cohesion(graph: &Graph, inside: &BTreeSet<String>) -> f64 {
    let mut internal = 0.0f64;
    let mut total = 0.0f64;
    for w in &graph.weights {
        if !inside.contains(&w.origin) {
            continue;
        }
        total += w.weight;
        if inside.contains(&w.target) {
            internal += w.weight;
        }
    }
    if total == 0.0 {
        0.0
    } else {
        internal / total
    }
}

/// One symbol of a duplicate group/pair, in the exported shape
/// (`duplicates.analyze` hands Python objects with the same contract:
/// `name`, `file`, `line` — a symbol or a block fragment).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DupSymbol {
    pub name: String,
    pub file: String,
    pub line: u32,
}

impl DupSymbol {
    /// `"file:line"` — the `loc` of `extraction/core.py:Symbol`/`Fragment`.
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// One identical-fingerprint group (`dups["type12"]` entry).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DupType12 {
    pub symbols: Vec<DupSymbol>,
}

/// One near-duplicate pair (`dups["type3"]` entry).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DupType3 {
    pub a: DupSymbol,
    pub b: DupSymbol,
    pub jaccard: f64,
}

/// Precomputed duplicates, as `duplicates.analyze` returns them; arriving
/// as a parameter is what keeps `orient` a composition, not a recompute.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Duplicates {
    #[serde(default)]
    pub type12: Vec<DupType12>,
    #[serde(default)]
    pub type3: Vec<DupType3>,
}

/// One row of the brief's duplicates section: a twin touching the target.
/// `generado` (T-RUST-18K) marca las filas cuyas copias viven todas en
/// código generado: van al final, no se esconden. Se omite al serializar
/// cuando es falso para no mover los dorados del oráculo (que no lo emite).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DuplicateRow {
    pub kind: String,
    pub jaccard: f64,
    pub what: String,
    #[serde(rename = "where")]
    pub where_: Vec<String>,
    #[serde(default, skip_serializing_if = "es_falso")]
    pub generado: bool,
}

/// `skip_serializing_if` para `DuplicateRow.generado`: solo se emite la
/// marca cuando la fila es generada.
fn es_falso(b: &bool) -> bool {
    !b
}

fn es_cero_usize(n: &usize) -> bool {
    *n == 0
}

fn es_cero_u32(n: &u32) -> bool {
    *n == 0
}

/// Places shown per row (M-360): at most this many inside the target
/// and this many outside, inside first. Without the cap a single
/// trivial group listed a thousand places (measured: 1,122 on
/// agent-relay's `crates/relay-rules` via MCP).
const MAX_LUGARES_DENTRO: usize = 4;
const MAX_LUGARES_FUERA: usize = 4;

/// `where_` of one row: inside places first (group order preserved),
/// then outside places, capped at [`MAX_LUGARES_DENTRO`] +
/// [`MAX_LUGARES_FUERA`]. Callers only invoke it for rows with at least
/// one place inside the target.
fn lugares_acotados(lugares: Vec<String>, dentro: Vec<bool>) -> Vec<String> {
    let mut adentro: Vec<String> = Vec::new();
    let mut afuera: Vec<String> = Vec::new();
    for (lugar, es_dentro) in lugares.into_iter().zip(dentro) {
        if es_dentro {
            adentro.push(lugar);
        } else {
            afuera.push(lugar);
        }
    }
    adentro.truncate(MAX_LUGARES_DENTRO);
    afuera.truncate(MAX_LUGARES_FUERA);
    adentro.extend(afuera);
    adentro
}

/// The twins that TOUCH the target — the "this already exists" before
/// writing. Identical groups first (in `dups` order), then near pairs.
/// A row appears only when at least one of its places is inside the
/// target, and its `where_` is capped inside-first (M-360). Rows whose
/// copies ALL live in generated files (T-RUST-18K, area `generated`)
/// sink to the end marked `generado`: they are still listed. The `top`
/// cap applies PER SECTION (up to `top` handwritten + up to `top`
/// generated): sorting the generated last and then cutting once would
/// hide them whenever the handwritten ones fill the preview (measured:
/// kiri `orient crates` shows 8 handwritten rows and the api-proto
/// groups would vanish instead of sinking to the end).
pub fn duplicates_of_target(
    dups: &Duplicates,
    files: &BTreeSet<String>,
    top: usize,
    generated: &BTreeSet<String>,
) -> Vec<DuplicateRow> {
    let generated_row =
        |files: &[&str]| !files.is_empty() && files.iter().all(|f| generated.contains(*f));
    let mut normales: Vec<DuplicateRow> = Vec::new();
    let mut generadas: Vec<DuplicateRow> = Vec::new();
    let mut guarda = |fila: DuplicateRow| {
        if fila.generado {
            generadas.push(fila);
        } else {
            normales.push(fila);
        }
    };
    for grupo in &dups.type12 {
        if grupo.symbols.iter().any(|s| files.contains(&s.file)) {
            let mut names: Vec<&str> = grupo.symbols.iter().map(|s| s.name.as_str()).collect();
            names.sort();
            names.dedup();
            guarda(DuplicateRow {
                kind: "identical".to_owned(),
                jaccard: 1.0,
                what: names.first().copied().unwrap_or("").to_owned(),
                generado: generated_row(
                    &grupo.symbols.iter().map(|s| s.file.as_str()).collect::<Vec<_>>(),
                ),
                where_: lugares_acotados(
                    grupo.symbols.iter().map(DupSymbol::loc).collect(),
                    grupo
                        .symbols
                        .iter()
                        .map(|s| files.contains(&s.file))
                        .collect(),
                ),
            });
        }
    }
    for pair in &dups.type3 {
        if files.contains(&pair.a.file) || files.contains(&pair.b.file) {
            guarda(DuplicateRow {
                kind: "casi".to_owned(),
                jaccard: py_round(pair.jaccard, 2),
                what: pair.a.name.clone(),
                generado: generated_row(&[pair.a.file.as_str(), pair.b.file.as_str()]),
                where_: lugares_acotados(
                    vec![pair.a.loc(), pair.b.loc()],
                    vec![
                        files.contains(&pair.a.file),
                        files.contains(&pair.b.file),
                    ],
                ),
            });
        }
    }
    normales.truncate(top);
    generadas.truncate(top);
    normales.extend(generadas);
    normales
}

/// Names shown in one row of [`twins_of_symbols`].
const MAX_TWIN_NAMES: usize = 4;

/// The lines of one asked symbol.
#[derive(Clone, Debug, Deserialize)]
pub struct SymbolSpan {
    pub file: String,
    pub line: u32,
    #[serde(default)]
    pub end_line: u32,
}

impl SymbolSpan {
    fn holds(&self, file: &str, line: u32) -> bool {
        self.file == file && (self.line..=self.end_line.max(self.line)).contains(&line)
    }
}

impl From<&SymbolTarget> for SymbolSpan {
    fn from(st: &SymbolTarget) -> Self {
        SymbolSpan { file: st.file.clone(), line: st.line, end_line: st.end_line }
    }
}

/// Which of the asked symbols hold a place, by position; empty when none does.
fn holders(asked: &[SymbolSpan], file: &str, line: u32) -> Vec<usize> {
    (0..asked.len()).filter(|i| asked[*i].holds(file, line)).collect()
}

/// Whether places repeat code of an asked symbol out of it: some are held by
/// an asked symbol and not all by the same ones. Two symbols that answer to
/// one name can be each other's twin.
fn crosses_symbol(holders: &[Vec<usize>]) -> bool {
    holders.iter().any(|h| *h != holders[0])
}

/// Whether a duplicates row says that code of an asked symbol, whole or one
/// of its blocks, is also somewhere else. `places` are `"file:line"`.
pub fn repeats_symbol<'a>(
    places: impl IntoIterator<Item = &'a str>,
    asked: &[SymbolSpan],
) -> bool {
    let held: Vec<Vec<usize>> = places
        .into_iter()
        .filter_map(|place| {
            let (file, line) = place.rsplit_once(':')?;
            Some(holders(asked, file, line.parse().ok()?))
        })
        .collect();
    crosses_symbol(&held)
}

/// The same items, first one of each key, then the second of each…: a cut
/// list keeps as many keys as it can.
fn one_of_each<T, K: Ord>(items: Vec<T>, key: impl Fn(&T) -> K) -> Vec<T> {
    let mut seen: BTreeMap<K, usize> = BTreeMap::new();
    let mut turns: Vec<(usize, T)> = items
        .into_iter()
        .map(|item| {
            let turn = seen.entry(key(&item)).or_default();
            *turn += 1;
            (*turn, item)
        })
        .collect();
    turns.sort_by_key(|(turn, _)| *turn);
    turns.into_iter().map(|(_, item)| item).collect()
}

/// The twins of the asked symbols: the whole symbol first, then its blocks,
/// generated code last. Unlike [`duplicates_of_target`], which answers for a
/// file, each row names the code on the other side and not only the first
/// name of its group, and no row is cut: each output says what it leaves out.
/// Also returns the groups that are not about those symbols.
fn twins_of_symbols(
    dups: &Duplicates,
    asked: &[SymbolSpan],
    files: &BTreeSet<String>,
    generated: &BTreeSet<String>,
) -> (Vec<DuplicateRow>, Duplicates) {
    let held = |s: &DupSymbol| holders(asked, &s.file, s.line);
    let row_of = |kind: &str, jaccard: f64, members: &[&DupSymbol]| {
        let places: Vec<Vec<usize>> = members.iter().map(|s| held(s)).collect();
        if !crosses_symbol(&places) {
            return None;
        }
        let (own, mut others): (Vec<&DupSymbol>, Vec<&DupSymbol>) =
            members.iter().copied().partition(|s| !held(s).is_empty());
        let own = one_of_each(own, |s| held(s));
        others.sort_by_key(|s| !asked.iter().any(|a| a.file == s.file));
        let others = one_of_each(others, |s| s.file.as_str());
        let mut names: Vec<&str> = Vec::new();
        for s in own.iter().take(1).chain(&others).chain(own.iter().skip(1)) {
            // Another block of the same symbol is not a name on the other side.
            let twin = held(s).is_empty() || held(s) != held(own[0]);
            if (names.is_empty() || twin) && !names.contains(&s.name.as_str()) {
                names.push(&s.name);
            }
        }
        names.truncate(MAX_TWIN_NAMES);
        let whole = own
            .iter()
            .any(|s| asked.iter().any(|a| a.file == s.file && a.line == s.line));
        let row = DuplicateRow {
            kind: kind.to_owned(),
            jaccard,
            what: names.join(", "),
            generado: members.iter().all(|s| generated.contains(&s.file)),
            where_: own
                .iter()
                .take(MAX_LUGARES_DENTRO)
                .chain(others.iter().take(MAX_LUGARES_FUERA))
                .map(|s| s.loc())
                .collect(),
        };
        Some((row.generado, !whole, row))
    };
    let mut rows: Vec<(bool, bool, DuplicateRow)> = Vec::new();
    let mut rest = Duplicates::default();
    for group in &dups.type12 {
        match row_of("identical", 1.0, &group.symbols.iter().collect::<Vec<_>>()) {
            Some(row) => rows.push(row),
            None if group.symbols.iter().any(|s| files.contains(&s.file)) => {
                rest.type12.push(group.clone());
            }
            None => {}
        }
    }
    for pair in &dups.type3 {
        match row_of("casi", py_round(pair.jaccard, 2), &[&pair.a, &pair.b]) {
            Some(row) => rows.push(row),
            None if files.contains(&pair.a.file) || files.contains(&pair.b.file) => {
                rest.type3.push(pair.clone());
            }
            None => {}
        }
    }
    rows.sort_by_key(|(generated, block, _)| (*generated, *block));
    (rows.into_iter().map(|(_, _, row)| row).collect(), rest)
}

/// One hot symbol inside the target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caliente {
    pub symbol: String,
    pub loc: String,
    pub mass_pct: f64,
}

/// One function of a module or file target and its firm callers from
/// outside it (T-RUST-19CD): counting the files that import a module says
/// nothing about which of its functions they call.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PublicFunction {
    pub symbol: String,
    pub loc: String,
    /// Last line of the definition, from the AST (T-RUST-19DC): a caller
    /// that needs the range does not have to guess it by indentation.
    #[serde(default)]
    pub end_line: u32,
    /// Distinct calling symbols outside the target, firm edges only: the
    /// total, not the length of `first`.
    pub callers: usize,
    /// The first three, `file:line` of the call when known (`callers` says
    /// how many there are in all).
    pub first: Vec<String>,
}

/// The line of the real call `src -> dst`, if there is one: a `call_order`
/// site that is not one of the graph's synthetic links (trait→impl dispatch,
/// owner→item, …) and that falls inside `src`'s definition. A dispatch edge
/// carries the impl's line, not a call in the trait method: it is not a
/// caller (T-RUST-19DI).
pub fn call_site_with(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
    src: &str,
    dst: &str,
) -> Option<u32> {
    let s = idx.get(src)?;
    let sinteticos = graph.synthetic_call_order.get(src);
    graph.call_order.get(src)?.iter().find_map(|(l, t)| {
        if t != dst || *l < s.line || (s.end != 0 && *l > s.end) {
            return None;
        }
        if sinteticos.is_some_and(|ss| ss.iter().any(|(sl, st)| sl == l && st == t)) {
            return None;
        }
        Some(*l)
    })
}

/// T-RUST-19GT (devolución): lo que el extractor decidió, agregado
/// sobre las sentencias de import de `src` hacia un destino: la
/// primera sentencia, la primera lectura en el cuerpo propio (0 si
/// no hay) y las lecturas en anidadas.
struct ImportDeUso {
    linea: u32,
    propia: u32,
    anidadas: Vec<u32>,
}

/// T-RUST-19GT: `(primer uso real, imports de src -> dst)`.
/// El uso real es la primera entrada de `call_order` que no es la
/// sentencia de import dentro de la función (las líneas de import se
/// descuentan una a una, así que un uso en la misma línea del import
/// sigue contando); sin sitios de import es exactamente
/// [`call_site_with`]. Solo aplica a funciones/métodos: un import a
/// nivel de clase (o de archivo) se lee como hoy.
fn linea_real_y_import(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
    src: &str,
    dst: &str,
) -> (Option<u32>, Option<ImportDeUso>) {
    let Some(s) = idx.get(src) else {
        return (None, None);
    };
    if !matches!(s.kind.as_str(), "function" | "method") {
        return (call_site_with(graph, idx, src, dst), None);
    }
    let dentro = |l: u32| l >= s.line && (s.end == 0 || l <= s.end);
    let mut por_linea: BTreeMap<u32, usize> = BTreeMap::new();
    let mut import: Option<ImportDeUso> = None;
    for f in graph.import_sites.get(src).into_iter().flatten() {
        if f.target == dst && dentro(f.line) {
            let imp = import.get_or_insert_with(|| ImportDeUso {
                linea: f.line,
                propia: 0,
                anidadas: Vec::new(),
            });
            if f.own_read > 0 && (imp.propia == 0 || f.own_read < imp.propia) {
                imp.propia = f.own_read;
            }
            imp.anidadas.extend(f.nested_reads.iter().copied());
            *por_linea.entry(f.line).or_default() += 1;
        }
    }
    if por_linea.is_empty() {
        return (call_site_with(graph, idx, src, dst), None);
    }
    let sinteticos = graph.synthetic_call_order.get(src);
    let real = graph.call_order.get(src).and_then(|orden| {
        orden.iter().find_map(|(l, t)| {
            if t != dst || !dentro(*l) {
                return None;
            }
            if sinteticos.is_some_and(|ss| ss.iter().any(|(sl, st)| sl == l && st == t)) {
                return None;
            }
            if let Some(n) = por_linea.get_mut(l) {
                if *n > 0 {
                    *n -= 1;
                    return None;
                }
            }
            Some(*l)
        })
    });
    (real, import)
}

/// T-RUST-19GT (devolución): el símbolo de `file` de menor rango que
/// contiene `linea` (el dueño por línea del grafo en ese archivo).
fn dueno_en_linea<'a>(graph: &'a Graph, file: &str, linea: u32) -> Option<&'a str> {
    graph
        .symbols
        .iter()
        .filter(|s| {
            s.file == file && s.line <= linea && (s.end == 0 || linea <= s.end)
        })
        .min_by_key(|s| {
            (
                if s.end == 0 {
                    u32::MAX
                } else {
                    s.end.saturating_sub(s.line)
                },
                std::cmp::Reverse(s.line),
            )
        })
        .map(|s| s.id.as_str())
}

/// T-RUST-19GT (devolución): el símbolo dueño de una lectura anidada
/// ya sale en `uses` de `dst` (arista firme, ni solo-importa ni solo
/// enlace de vivacidad), el mismo corte que la lista de usos.
fn anidado_es_firme(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
    dueno: &str,
    dst: &str,
) -> bool {
    dueno != dst
        && graph
            .strong_edges
            .get(dueno)
            .is_some_and(|ds| ds.iter().any(|d| d == dst))
        && solo_importa(graph, idx, dueno, dst).is_none()
        && !only_a_link(graph, idx, dueno, dst)
}

/// T-RUST-19GT (devolución): la línea de la primera lectura que
/// mantiene firme a `src` cuando ninguna arista de lectura llega a
/// `dst`: la primera propia, o la primera anidada cuyo dueño no sale
/// ya en `uses` de `dst` (punto 3: el uso nunca desaparece de los
/// dos lados). `None` si no hay lectura que lo mantenga.
fn linea_firme_sin_real(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
    src: &str,
    dst: &str,
    import: &ImportDeUso,
) -> Option<u32> {
    if import.propia > 0 {
        return Some(import.propia);
    }
    if import.anidadas.is_empty() {
        return None;
    }
    let file = idx.get(src)?.file.clone();
    for linea in &import.anidadas {
        match dueno_en_linea(graph, &file, *linea) {
            Some(d) if d == src => return Some(*linea),
            Some(d) if !anidado_es_firme(graph, idx, d, dst) => return Some(*linea),
            _ => continue,
        }
    }
    None
}

/// T-RUST-19GT (devolución): `src -> dst` va a `import_only` solo si
/// el extractor no halló lectura del nombre en el cuerpo propio de
/// `src`, ninguna arista de lectura llega a `dst` y toda lectura
/// anidada ya sale en `uses` de `dst`: su línea de import.
fn solo_importa(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
    src: &str,
    dst: &str,
) -> Option<u32> {
    // Sin import registrado para este par no hay nada que apartar
    // (y no se escanea `call_order` en balde).
    if !graph
        .import_sites
        .get(src)
        .is_some_and(|fs| fs.iter().any(|f| f.target == dst))
    {
        return None;
    }
    let (real, import) = linea_real_y_import(graph, idx, src, dst);
    let import = import?;
    if real.is_some() || linea_firme_sin_real(graph, idx, src, dst, &import).is_some() {
        return None;
    }
    Some(import.linea)
}

/// Whether `src -> dst` exists only because the graph keeps `dst` alive
/// through `src` (a trait or type and its methods, the methods of one `impl`
/// among themselves): no written use says so. A class counts here too
/// (T-RUST-19HD): the TS class→method link is containment the same way, and
/// a written use in the class body (constructor, field initializer, static
/// block, decorator) still leaves a real site, counted with multiplicity so
/// a same-line real use is not swallowed by the synthetic entry at the
/// method's line.
pub(crate) fn only_a_link(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
    src: &str,
    dst: &str,
) -> bool {
    let Some(s) = idx.get(src) else {
        return false;
    };
    let sinteticos = graph.synthetic_call_order.get(src);
    let Some(ss) = sinteticos.filter(|ss| ss.iter().any(|(_, t)| t == dst)) else {
        return false;
    };
    // Real site: a call_order entry to `dst` inside `src` that outnumbers
    // the synthetic entries at the same line (the link is added once per
    // pair; each written use adds its own entry).
    let cuenta = |orden: &Vec<(u32, String)>| {
        let mut por_linea: std::collections::BTreeMap<i64, usize> =
            std::collections::BTreeMap::new();
        for (l, _) in orden.iter().filter(|(_, t)| *t == dst) {
            *por_linea.entry(*l as i64).or_default() += 1;
        }
        por_linea
    };
    let sint = cuenta(ss);
    let hay_real = graph.call_order.get(src).is_some_and(|orden| {
        cuenta(orden).iter().any(|(l, n)| {
            *l >= s.line as i64
                && (s.end == 0 || *l <= s.end as i64)
                && *n > sint.get(l).copied().unwrap_or(0)
        })
    });
    !hay_real
}

/// For every symbol in `files`, the distinct symbols outside `files` that
/// call it through a firm edge, each as the `file:line` of the real call
/// (T-RUST-19DI: a synthetic link or a site outside the caller is not a
/// call, and a caller without a call site does not enter). Shared by
/// `public_functions` and `--diff`'s `changed_symbols` (T-RUST-19DC).
pub fn firm_callers_from_outside(
    graph: &Graph,
    files: &BTreeSet<String>,
) -> BTreeMap<String, Vec<String>> {
    let inside: BTreeSet<&str> = graph
        .symbols
        .iter()
        .filter(|s| files.contains(&s.file))
        .map(|s| s.id.as_str())
        .collect();
    let mut callers: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let idx = graph.index();
    for (src, dsts) in &graph.strong_edges {
        if inside.contains(src.as_str()) {
            continue;
        }
        for d in dsts {
            if inside.contains(d.as_str()) && call_site_with(graph, &idx, src, d).is_some() {
                callers.entry(d.as_str()).or_default().insert(src.as_str());
            }
        }
    }
    callers
        .into_iter()
        .map(|(target, srcs)| {
            let sites = srcs
                .into_iter()
                .filter_map(|src| {
                    let c = idx.get(src)?;
                    let l = call_site_with(graph, &idx, src, target)?;
                    Some(format!("{}:{l}", c.file))
                })
                .collect();
            (target.to_owned(), sites)
        })
        .collect()
}

/// Every function or method in `files` whose name is not private by
/// convention (`_x`), with its firm callers from outside those files,
/// most called first.
pub fn public_functions(graph: &Graph, files: &BTreeSet<String>) -> Vec<PublicFunction> {
    let callers = firm_callers_from_outside(graph, files);
    let mut out: Vec<PublicFunction> = graph
        .symbols
        .iter()
        .filter(|s| files.contains(&s.file))
        .filter(|s| (s.kind == "function" || s.kind == "method") && !s.name.starts_with('_'))
        .map(|s| {
            let who = callers.get(&s.id);
            PublicFunction {
                symbol: s.name.clone(),
                loc: s.loc(),
                end_line: s.end,
                callers: who.map(|w| w.len()).unwrap_or(0),
                first: who.map(|w| w.iter().take(3).cloned().collect()).unwrap_or_default(),
            }
        })
        .collect();
    out.sort_by(|a, b| b.callers.cmp(&a.callers).then_with(|| a.loc.cmp(&b.loc)));
    out
}

/// One use of a symbol target (T-RUST-19EV): who references it. `line` is
/// the call site when the graph kept one inside the caller, else the
/// caller's definition line; a module-level reference (`module_ref`) has
/// no calling symbol, carries `line: 0` unless a constant table of that
/// file names the target (T-RUST-19EY: then the real naming line), and
/// is listed only when no symbol of that file is. `product` is the same cut
/// [`es_producto`] applies to firm users (a module reference asks
/// [`origen_es_producto`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolUse {
    /// Calling symbol's name; empty for a module-level reference.
    pub symbol: String,
    pub file: String,
    pub line: u32,
    pub product: bool,
    /// The caller lives in the target symbol's own file. Shown apart in
    /// text; it still counts in `firm_users` (see `firm_users_of_symbols`).
    pub same_file: bool,
    /// Omitted from JSON when false: an ordinary symbol-to-symbol use.
    #[serde(default, skip_serializing_if = "es_falso")]
    pub module_ref: bool,
    /// T-RUST-19EY (since 0.7.0): the module-level constant this use
    /// reaches the target through, as written by the user (`"TABLE"`),
    /// for an indirect use of a function named in that constant's
    /// value. Empty (and omitted from JSON) for a direct use. A `via`
    /// use is brief information only: it is listed in `uses` but never
    /// counts in `firm_users`/`firm_users_production`, and it does not
    /// change liveness, mass or any edge.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub via: String,
    /// T-RUST-19GB: the text of the real use line (cut to
    /// [`MAX_USES_TEXT`] like `uses_text` in `--impact`), when the row's
    /// `line` is a real site inside the caller and the line could be
    /// read. Empty (omitted) otherwise: a fallback definition line is
    /// never quoted as if it were the use.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// T-RUST-19GB: why this use is of this symbol, in one
    /// short English phrase read from the resolution the graph recorded
    /// for that site (`Graph::call_sites`, including the marked
    /// non-call and module-level rows of amendment 2), or
    /// `through <constant>` for a `via` use. Empty (omitted) when the
    /// graph recorded no motive for that site: it is never deduced
    /// from the line text or the name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

/// T-RUST-19GY: los usos firmes del método de una base (directa o
/// indirecta) que el método destino redefine o implementa y que
/// pueden despachar a esta redefinición. No suman a `firm_users` ni
/// a `uses`: «puede llegar aquí, no es seguro que llegue». `symbol`
/// es el nombre del método base y `owner` el tipo que lo define;
/// `uses` son los usos firmes de ese método base tal como los lista
/// `symbol_targets` para él (misma función, sin otro resolvedor),
/// ya sin los que van justo a la base (`super().m()`, `super.m()`,
/// una ruta `Trait::m` calificada a otro tipo) ni los cuyo receptor
/// ya se resolvió a otra clase concreta que no puede llegar aquí.
/// Omitida del JSON cuando no hay ninguno.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReachedVia {
    pub symbol: String,
    pub owner: String,
    pub file: String,
    pub line: u32,
    /// Firm uses of the base method that may run this override.
    pub uses: Vec<SymbolUse>,
    /// `uses.len()`: every call that may reach this override through
    /// this base method (the terminal shows at most 8 rows).
    pub total: usize,
    /// T-RUST-19HC: true when `symbol`/`owner`/`file`/`line` name a
    /// factory function (not a base method): the calls reach this
    /// method only when that function returns this class. Omitted
    /// from JSON when false, so inheritance entries serialize exactly
    /// as before.
    #[serde(default, skip_serializing_if = "es_falso")]
    pub factory_return: bool,
}

/// T-RUST-19GT: una función que importa el símbolo dentro de su
/// cuerpo y nunca lo usa fuera de la sentencia de import. No es un
/// uso: no cuenta en `firm_users`/`uses` ni en `--impact`; se lista
/// aparte con la línea del import. `symbol` es quien importa.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImportOnlyUse {
    pub symbol: String,
    pub file: String,
    pub line: u32,
    pub product: bool,
}

/// One analyzed file that writes a symbol's name as an identifier,
/// with the first line where it does (T-RUST-19GI).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NameMentionFile {
    pub file: String,
    pub line: u32,
    /// T-RUST-19GK: `archivo::nombre` of the other symbol every
    /// written occurrence in this file was explained by; omitted
    /// (empty) when the file is still to be checked.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub other_symbol: String,
}

/// Product files kept in [`NameMentions::files`], sorted by path; the
/// totals are always exact (T-RUST-19GI).
pub const MAX_NAME_MENTION_FILES: usize = 20;

/// Files that write a function's name as an identifier without being
/// confirmed as its users (T-RUST-19GI): neither the symbol's own
/// file, nor a firm-use file, nor a listed ambiguous-use file. Test
/// files are counted apart and never listed. T-RUST-19GK: a product
/// file whose every written occurrence the graph explains by another
/// symbol of the same written name (its definition, a resolved
/// import, or a firm use on that line) is counted apart in
/// `other_symbol_total` and marked in its `files` entry; anything
/// unexplained — ambiguous, by-name or unresolved included — stays
/// to be checked. Computed by the index over the analyzed files;
/// this view only carries it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NameMentions {
    /// The written name that was searched for.
    pub name: String,
    /// Production files that write `name`, not confirmed as users.
    pub product_total: usize,
    /// Non-production (test) files that write `name`, counted apart.
    pub test_total: usize,
    /// T-RUST-19GK: of `product_total`, the files explained by another
    /// symbol of the same name. Omitted from JSON when zero.
    #[serde(default, skip_serializing_if = "es_cero_usize")]
    pub other_symbol_total: usize,
    /// The first [`MAX_NAME_MENTION_FILES`] production files: those
    /// still to be checked first, then the other-symbol ones, each
    /// group sorted by path (T-RUST-19GK).
    pub files: Vec<NameMentionFile>,
    /// Files not checked — unreadable, unanalyzable, or omitted for
    /// size (T-RUST-19GI retorno B): while any is missing,
    /// completeness is not claimed. Omitted from JSON when zero.
    #[serde(default, skip_serializing_if = "es_cero_usize")]
    pub unread_files: usize,
}

/// The brief of ONE symbol target (T-RUST-19EV): the symbol itself, its
/// liveness state and who uses it — firm uses first and complete here,
/// ambiguous ones apart. One entry per symbol when the name matches
/// several definitions, each with only its own uses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolTarget {
    pub symbol: String,
    pub file: String,
    pub line: u32,
    pub end_line: u32,
    /// Liveness level (`levels`): the first of DEAD_CANDIDATE,
    /// ALIVE_PRODUCT_WEAK, ALIVE_NOT_PRODUCT, ALIVE_BY_NESTING,
    /// ALIVE_PRODUCT that lists the symbol; `unknown` when none does
    /// (external code the levels never grade).
    pub state: String,
    /// Distinct files with a firm use here; for a single-symbol target
    /// this is the brief's `firm_users` by construction.
    pub firm_users: usize,
    pub firm_users_production: usize,
    /// Firm uses, complete: external files first, then same-file ones.
    pub uses: Vec<SymbolUse>,
    /// Ambiguous uses (weak edges only), apart and not counted above.
    pub ambiguous_uses: Vec<SymbolUse>,
    /// T-RUST-19GY: calls to a base method this method overrides or
    /// implements that may dispatch to it, apart and never counted
    /// in `firm_users`/`uses`. Omitted from JSON when empty, so a
    /// target that overrides nothing serializes exactly as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reached_via: Vec<ReachedVia>,
    /// Who keeps the symbol alive without using it: the trait or type it
    /// belongs to and, in Rust, the other methods of its `impl`. Not uses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked: Vec<SymbolUse>,
    /// T-RUST-19GT: funciones que importan el símbolo dentro de su
    /// cuerpo sin usarlo nunca fuera del import. No cuentan como
    /// usos; omitidos del JSON cuando no hay ninguno.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub import_only: Vec<ImportOnlyUse>,
    /// T-RUST-19GI: analyzed files that write this function's name
    /// without being confirmed as users. `None` (and omitted from
    /// JSON) when the caller did not compute it — the pure view
    /// composition and every non-function/method target keep their
    /// previous shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_mentions: Option<NameMentions>,
}

/// One file reached by the impact chain of a symbol (T-RUST-19EZ,
/// since 0.7.0): the file, the line and symbol it arrives through,
/// the symbol it uses next on the way to the target (`uses`, in
/// `uses_file`), an optional `via`, and the distance. One row per
/// file, on its shortest path from product code when there is one.
/// `same_file` marks the target's own file (never hidden);
/// `module_ref` marks a module-level arrival, where the branch ends.
/// Both flags are omitted from JSON when false.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImpactRow {
    pub file: String,
    pub line: u32,
    /// Arriving symbol; empty for a module-level use.
    pub symbol: String,
    /// Next step toward the target: the symbol this row uses.
    pub uses: String,
    pub uses_file: String,
    /// T-RUST-19FC (since 0.7.0): the line in `file` where `symbol`
    /// (or the module-level use) actually uses `uses`, when the graph
    /// kept a real site for the step; `0` (omitted) when it did not —
    /// `line` then still carries its previous value, uninterpreted.
    /// For a `via` step this is the line where the constant is used,
    /// and for a module-level step the line where a table of `file`
    /// names `uses`, when the graph recorded one.
    #[serde(default, skip_serializing_if = "es_cero_u32")]
    pub uses_line: u32,
    /// T-RUST-19FC (since 0.7.0): the text of `uses_line`, cut to
    /// [`MAX_USES_TEXT`] characters, on product rows. Empty (omitted)
    /// when there is no real site or the line could not be read.
    /// Presentation layers escape it like any other repo text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub uses_text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub via: String,
    pub distance: usize,
    #[serde(default, skip_serializing_if = "es_falso")]
    pub same_file: bool,
    #[serde(default, skip_serializing_if = "es_falso")]
    pub module_ref: bool,
}

/// The files the chain reaches only by crossing a link that keeps a
/// method alive while its type or trait is (since 0.7.3): the type is
/// used there, but no use of the function itself was seen. Same rows
/// as the main lists, never repeated in them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImpactTypeOnly {
    pub product_total: usize,
    pub other_total: usize,
    pub product_files: Vec<String>,
    pub other_files: Vec<String>,
    pub product: Vec<ImpactRow>,
    pub other: Vec<ImpactRow>,
}

/// A branch that ended at a module-level use while other files
/// import that file (T-RUST-19EZ, since 0.7.0): its users cannot be
/// followed from here, and they are named instead of guessed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImpactModuleEnd {
    pub file: String,
    pub line: u32,
    /// The symbol the module-level use reaches.
    pub uses: String,
    pub uses_file: String,
    /// How many other files import `file` (strong module references
    /// to a symbol defined there) and are not listed as reached.
    pub importers_total: usize,
    /// The first [`MAX_IMPACT_IMPORTERS`] of them, in order.
    pub importers: Vec<String>,
}

/// Importers named per module-terminated branch (since 0.7.0).
pub const MAX_IMPACT_IMPORTERS: usize = 5;

/// Files named for ambiguous uses per chain (since 0.7.0).
pub const MAX_IMPACT_AMBIGUOUS: usize = 10;

/// Characters kept of a proof line's text (T-RUST-19FC, since 0.7.0).
pub const MAX_USES_TEXT: usize = 120;

/// One proof line cut to [`MAX_USES_TEXT`] characters (T-RUST-19FC):
/// a longer line keeps its first 119 characters and ends in `…`, so
/// the kept text never exceeds the bound it announces.
fn recortar_texto_de_linea(texto: &str) -> String {
    let texto = texto.trim_end_matches('\r');
    if texto.chars().count() <= MAX_USES_TEXT {
        return texto.to_owned();
    }
    let mut corte: String = texto.chars().take(MAX_USES_TEXT - 1).collect();
    corte.push('…');
    corte
}

/// T-RUST-19GB: the recorded call site of one use, searched by caller,
/// destination AND line (a caller may call the same name to different
/// destinations on different lines). `None` when the graph recorded no
/// call there (a value passed as an argument leaves no row): the use
/// then carries no `why`, never a deduced one.
fn sitio_de_uso<'a>(
    graph: &'a Graph,
    origin: &str,
    dest: &str,
    line: u32,
) -> Option<&'a crate::graph::CallSite> {
    graph
        .call_sites
        .get(origin)?
        .iter()
        .find(|s| {
            s.line == line
                && (s.targets.iter().any(|t| t == dest)
                    || s.weak_targets.iter().any(|t| t == dest))
        })
}

/// T-RUST-19GB enmienda 2: la primera línea real de un uso a nivel de
/// módulo de `dest` en `file`, de las filas marcadas que el grafo
/// guardó bajo la clave del archivo. `None` si solo hay import (sin
/// fila) o también si el grafo no las guardó (Rust: los sitios sin
/// dueño no se anotan).
fn primera_linea_de_modulo(graph: &Graph, file: &str, dest: &str) -> Option<u32> {
    graph
        .call_sites
        .get(file)?
        .iter()
        .filter(|s| {
            s.line > 0
                && (s.targets.iter().any(|t| t == dest)
                    || s.weak_targets.iter().any(|t| t == dest))
        })
        .map(|s| s.line)
        .min()
}

/// T-RUST-19GB: the phrase the label alone supports, or empty when it
/// cannot support a true sentence. `receiver_type` is the type tied to
/// the receiver expression (the chosen type after the receiver chain),
/// not the owner of the method found up the hierarchy; `trait` is the
/// exception, whose type is the trait dispatched through. `return`/
/// `field`/`constructor` only arise from a chain ending in a value of
/// that type, so there the receiver object does exist. (An associated
/// Rust call `Tipo::m` carries no receiver object, but it also carries
/// a `path|` proof, which is read before this fallback is reached.)
fn frase_base(resolution: &str, rt: Option<&str>) -> String {
    match resolution {
        "self" => rt.map(|t| format!("self is {t}")).unwrap_or_default(),
        "trait" => rt.map(|t| format!("through trait {t}")).unwrap_or_default(),
        "annotation" => rt.map(|t| format!("receiver is {t}")).unwrap_or_default(),
        "return" => rt
            .map(|t| format!("receiver is {t} (return)"))
            .unwrap_or_default(),
        "field" => rt
            .map(|t| format!("receiver is {t} (field)"))
            .unwrap_or_default(),
        "constructor" => rt
            .map(|t| format!("receiver is {t} (constructor)"))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// The spec as written in the caller's file: a TS/JS relative spec
/// keeps its quotes, a dotted Python module or a Go path does not.
fn spec_escrito(spec: &str) -> String {
    if spec.starts_with("./") || spec.starts_with("../") {
        format!("\"{spec}\"")
    } else {
        spec.to_owned()
    }
}

/// T-RUST-19GB enmienda 1: the phrase a recorded `proof` supports
/// (format in `mcview_graph::CallSite::proof`), or `None` when the
/// proof is malformed or names nothing usable -- the caller then
/// falls back to the label, never to a guess.
fn frase_de_prueba(
    proof: &str,
    site: &crate::graph::CallSite,
    rt: Option<&str>,
) -> Option<String> {
    let mut partes = proof.split('|');
    let dueno_de = |owner: &str| -> String {
        match (rt, owner) {
            (Some(t), o) if !o.is_empty() && o != t => format!(", defined in {o}"),
            _ => String::new(),
        }
    };
    match partes.next()? {
        "imp" => {
            let spec = partes.next().filter(|s| !s.is_empty())?;
            let importado = partes.next().unwrap_or("");
            let local = partes.next().unwrap_or("");
            let desde = spec_escrito(spec);
            if importado.is_empty() || importado == "*" || importado == local {
                Some(format!("imported from {desde}"))
            } else {
                Some(format!("imported from {desde} ({importado} as {local})"))
            }
        }
        "mod" => {
            let spec = partes.next().filter(|s| !s.is_empty())?;
            let receptor = partes.next().unwrap_or("");
            let miembro = partes.next().unwrap_or("");
            if receptor.is_empty() || miembro.is_empty() {
                Some(format!("imported from {}", spec_escrito(spec)))
            } else {
                Some(format!(
                    "{receptor}.{miembro}, {receptor} imported from {}",
                    spec_escrito(spec)
                ))
            }
        }
        "pkg" => {
            let spec = partes.next().filter(|s| !s.is_empty())?;
            Some(format!("package {spec}"))
        }
        "samepkg" => Some("same package".to_owned()),
        "path" => {
            let ruta = partes.next().filter(|s| !s.is_empty())?;
            Some(format!("path {ruta}"))
        }
        "own" => {
            let owner = partes.next().unwrap_or("");
            let base = frase_base(&site.resolution, rt);
            (!base.is_empty() && !owner.is_empty())
                .then(|| format!("{base}, defined in {owner}"))
        }
        "sup" => {
            let owner = partes.next().unwrap_or("");
            rt.map(|t| format!("super() in {t}{}", dueno_de(owner)))
        }
        "cls" => {
            let owner = partes.next().unwrap_or("");
            rt.map(|t| format!("via class {t}{}", dueno_de(owner)))
        }
        "var" => {
            let owner = partes.next().unwrap_or("");
            rt.map(|t| format!("receiver is {t}{}", dueno_de(owner)))
        }
        // T-RUST-19HC: `fab|<sid de la fábrica>` (solo Python): el
        // receptor sale de esa fábrica y este método llega solo si
        // devuelve esta clase; no es un método heredado.
        "fab" => {
            let sid = partes.next().filter(|s| !s.is_empty())?;
            let nombre = ultimo_segmento(sid.rsplit(':').next().unwrap_or(sid));
            (!nombre.is_empty())
                .then(|| format!("from {nombre}() when it returns this class"))
        }
        // T-RUST-19GB enmienda 2: `ctor|Clase[|prueba]` es el enlace
        // sintético de construcción (`Clase(...)` -> `__init__`): la
        // clase va escrita en la prueba y la importación, si el sitio
        // a la clase la guardó, se cita detrás.
        "ctor" => {
            let clase = partes.next().filter(|s| !s.is_empty())?;
            let base = format!("constructs {clase}");
            let resto: Vec<&str> = partes.collect();
            if resto.is_empty() {
                return Some(base);
            }
            let interna = resto.join("|");
            match frase_de_prueba(&interna, site, rt) {
                Some(frase) => Some(format!("{base}, {frase}")),
                None => Some(base),
            }
        }
        _ => None,
    }
}

/// T-RUST-19GB: one short English phrase per recorded resolution, or
/// empty when neither the recorded proof nor the label can support a
/// true sentence (enmienda 1, point 4: a qualified path with no proof
/// of the link says nothing, instead of repeating the target's file).
/// - With `proof`, the phrase is the proof's (module/package/path as
///   written in the caller, defining owner, `super()`, via class).
/// - `unique-name` is a single firm candidate after the graph's scope
///   filters; only when the graph holds one definition of the name in
///   all is it "only definition with this name" (the weaker evidence
///   the label carries is not dressed up).
fn frase_del_sitio(
    site: &crate::graph::CallSite,
    same_file: bool,
    _target_file: &str,
    target_name: &str,
    nombres: &BTreeMap<String, usize>,
) -> String {
    let rt = site
        .receiver_type
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    if let Some(prueba) = site
        .proof
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        if let Some(frase) = frase_de_prueba(prueba, site, rt) {
            return frase;
        }
    }
    match site.resolution.as_str() {
        "self" | "trait" | "annotation" | "return" | "field" | "constructor" => {
            frase_base(&site.resolution, rt)
        }
        "qualified-path" | "same-file" => {
            if same_file {
                "defined in this file".to_owned()
            } else {
                String::new()
            }
        }
        "unique-name" => {
            let unico = nombres.get(target_name) == Some(&1);
            let sin_receptor = site.proof.as_deref() == Some("sinrecv");
            match (unico, sin_receptor) {
                (true, false) => "only definition with this name",
                (true, true) => "only definition with this name; receiver type unknown",
                (false, false) => "only candidate in scope",
                (false, true) => "matched by name; receiver type unknown",
            }
            .to_owned()
        }
        "by-name-only" => "by name only".to_owned(),
        _ => String::new(),
    }
}

/// T-RUST-19GB: proof for the uses `symbol_targets` lists -- the disk
/// reader `--impact` already uses (one read per file, cut by
/// [`recortar_texto_de_linea`]) plus how many definitions each name has
/// in the graph, for the `unique-name` phrase. `--impact` passes `None`
/// and keeps its exact output.
struct PruebaDeUso<'a> {
    leer: &'a dyn Fn(&str, u32) -> String,
    nombres: &'a BTreeMap<String, usize>,
}

impl PruebaDeUso<'_> {
    /// The row's `text`: only a real use line is ever quoted.
    fn texto(&self, file: &str, line: u32, real: bool) -> String {
        if real && line > 0 {
            recortar_texto_de_linea(&(self.leer)(file, line))
        } else {
            String::new()
        }
    }

    /// The row's `why`: a `via` use says its constant; a direct use
    /// says what the site recorded at (caller, destination, line).
    /// Anything else stays empty.
    #[allow(clippy::too_many_arguments)]
    fn motivo(
        &self,
        graph: &Graph,
        origin: Option<&str>,
        dest: &str,
        line: u32,
        real: bool,
        same_file: bool,
        target_file: &str,
        target_name: &str,
        via: &str,
    ) -> String {
        if !real || line == 0 {
            return String::new();
        }
        if !via.is_empty() {
            return format!("through {via}");
        }
        let Some(origin) = origin else {
            return String::new();
        };
        sitio_de_uso(graph, origin, dest, line)
            .map(|s| frase_del_sitio(s, same_file, target_file, target_name, self.nombres))
            .unwrap_or_default()
    }
}

/// A file NOT listed as reached that holds ambiguous uses of
/// something on the chain (T-RUST-19EZ, since 0.7.0): its first line
/// to look at, and how many uses it has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImpactDoubt {
    pub file: String,
    pub line: u32,
    /// Symbol holding that first use; empty at module level.
    pub symbol: String,
    pub uses: usize,
    /// T-RUST-19GM: `line` is the calling symbol's definition line,
    /// not a recorded use site (the graph kept no site for this
    /// use): look at the definition and find the use inside it.
    /// Omitted from JSON when false: an ordinary row whose `line`
    /// is the recorded use.
    #[serde(default, skip_serializing_if = "es_falso")]
    pub line_is_definition: bool,
    /// T-RUST-19GM (second round): the destination function this
    /// doubt may be a use of — the chain symbol past the caller
    /// (`symbol`), possibly an intermediate the chain passes
    /// through — chosen to match the shown `line` (several at the
    /// chosen line: alphabetical by name). Omitted when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub may_use: String,
    // Internal completion state (never serialized): who uses, the
    // destinations this doubt represents, and the line every count
    // was taken with, so the real site line can be filled in last
    // (and re-filled after a subset load) without moving any count.
    #[serde(skip)]
    origen_id: Option<String>,
    #[serde(skip)]
    destinos_ids: Vec<String>,
    #[serde(skip)]
    linea_base: u32,
    #[serde(skip)]
    linea_base_es_definicion: bool,
}

/// Ambiguous uses the chain did not follow (T-RUST-19EZ, since
/// 0.7.0), only in files the chain does not already list: a file that
/// is listed is known to be reached, so a doubt there adds nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImpactDoubts {
    pub uses_total: usize,
    pub files_total: usize,
    /// The first [`MAX_IMPACT_AMBIGUOUS`] files, product first, or
    /// every file when the full list was asked for (T-RUST-19GM).
    pub files: Vec<ImpactDoubt>,
    /// T-RUST-19GM: files in `files_total` that `files` does not
    /// name (the default cap); omitted when zero.
    #[serde(default, skip_serializing_if = "es_cero_usize")]
    pub files_omitted: usize,
}

/// What the impact answer was measured over (T-RUST-19FB, since
/// 0.7.0): the indexed root, how many files were indexed per
/// language, and whether the project declares which files are its
/// tests (`[areas] test`). Without that declaration, `note` says
/// tests may appear as product. One block per answer, never per
/// symbol.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImpactScope {
    pub root: String,
    pub files_by_language: BTreeMap<String, usize>,
    /// T-RUST-19FS: JavaScript files left unread for exceeding 256 KB
    /// (bundled code); counted next to `files_by_language`. Omitted when
    /// zero, like the other optional counts.
    #[serde(default, skip_serializing_if = "es_cero_usize")]
    pub js_omitted: usize,
    pub tests_declared: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// What the walk of one chain actually followed and what it could
/// not assure (T-RUST-19FC, since 0.7.0): the firm steps followed,
/// split by the classes the graph itself distinguishes — a direct
/// symbol-to-symbol use, a use through a module-level constant
/// (`via`), and a module-level use (the branch ends there) — plus
/// the ambiguous uses of EVERY symbol on the chain (not only the
/// target), split into the ones that fall in files already listed
/// and the rest, which are exactly the `ambiguous` block's total.
/// The graph does not split a direct use into a call and a value
/// reference (a function passed as an argument rides as a direct
/// use; its proof line shows it), so no such count is claimed.
/// `via_steps`/`module_steps` are omitted when zero: a language
/// that never delivers that class (only TypeScript records `via`
/// uses today) omits the datum instead of stating a zero.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImpactEvidence {
    pub direct_steps: usize,
    #[serde(default, skip_serializing_if = "es_cero_usize")]
    pub via_steps: usize,
    #[serde(default, skip_serializing_if = "es_cero_usize")]
    pub module_steps: usize,
    pub ambiguous_uses: usize,
    pub ambiguous_in_listed_files: usize,
}

/// The impact chain of ONE symbol (T-RUST-19EZ, since 0.7.0): every
/// file that reaches it directly or indirectly, product first and
/// the rest apart with its own total, plus what the chain could not
/// assure (ambiguous uses on the way and module-terminated branches
/// that other files import). The reached files are complete; the
/// warnings are capped and carry their totals. Both are omitted from
/// JSON when empty: nothing to warn about, nothing printed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolImpact {
    pub symbol: String,
    pub file: String,
    pub line: u32,
    pub end_line: u32,
    pub state: String,
    pub product_total: usize,
    pub other_total: usize,
    /// Reached product files, sorted, no repeats (T-RUST-19FB,
    /// since 0.7.0): the `product` rows' files, up front.
    #[serde(default)]
    pub product_files: Vec<String>,
    /// Reached non-product files, sorted, no repeats (T-RUST-19FB,
    /// since 0.7.0): the `other` rows' files. The MCP answer carries
    /// only this list for the non-product side; text and CLI JSON
    /// keep the full `other` rows.
    #[serde(default)]
    pub other_files: Vec<String>,
    pub product: Vec<ImpactRow>,
    pub other: Vec<ImpactRow>,
    /// T-RUST-19FC (since 0.7.0): steps followed by class and the
    /// ambiguous uses of the whole chain, with the split the
    /// `ambiguous` block does not state. Where to look for the
    /// doubts themselves stays in `ambiguous`/`module_terminated`.
    #[serde(default)]
    pub evidence: ImpactEvidence,
    /// Files reached only because a type or trait is used (since
    /// 0.7.3), apart from the lists above; omitted without any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_only: Option<ImpactTypeOnly>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambiguous: Option<ImpactDoubts>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub module_terminated: Vec<ImpactModuleEnd>,
}

impl SymbolImpact {
    /// The destination ids the shown doubts represent (T-RUST-19GM,
    /// second round): exactly the `ambiguous.files` this answer
    /// lists (10 by default, every one with the full list), so a
    /// caller can load recorded sites for only those destinations.
    pub fn destinos_de_dudas_mostradas(&self) -> BTreeSet<String> {
        self.ambiguous
            .as_ref()
            .map(|dudas| {
                dudas
                    .files
                    .iter()
                    .flat_map(|d| d.destinos_ids.iter().cloned())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Fill each shown doubt's real `line` (and `may_use`) from the
/// graph's recorded sites (T-RUST-19GM, second round).
///
/// Everything — which files are doubts, their order, `symbol`,
/// `uses` and every total — was already computed with the base
/// line (the caller's definition, a table line, or `call_order`);
/// this only replaces `line` (plus the additive `line_is_definition`
/// / `may_use`), so it can run again after a caller loads the
/// sites subset for the shown destinations and reach the same
/// answer: no site found restores the base line exactly.
///
/// Per using symbol (or module file) the sites are scanned once
/// for every destination the shown doubts need, never once per
/// doubt: a `call_order` site wins over a recorded one for the
/// same destination, and the first recorded site (in recorded
/// order) inside the caller wins among recorded ones, as before.
/// Among the
/// destinations a doubt represents, the smallest candidate line
/// is the shown one and `may_use` is its function's name (tie:
/// alphabetical by name). Without any candidate, `may_use` falls
/// back to that alphabetical first destination.
pub fn completar_lineas_de_dudas(graph: &Graph, impacts: &mut [SymbolImpact]) {
    // Needed destinations per origin key: a symbol id for a use
    // from a symbol, the file itself for a module-level use.
    let mut necesarios: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut de_modulo: BTreeMap<String, bool> = BTreeMap::new();
    for imp in impacts.iter() {
        let Some(dudas) = &imp.ambiguous else { continue };
        for d in &dudas.files {
            if d.destinos_ids.is_empty() {
                continue;
            }
            let clave = d.origen_id.clone().unwrap_or_else(|| d.file.clone());
            de_modulo.entry(clave.clone()).or_insert(d.origen_id.is_none());
            necesarios
                .entry(clave)
                .or_default()
                .extend(d.destinos_ids.iter().cloned());
        }
    }
    if necesarios.is_empty() {
        return;
    }
    let idx = graph.index();
    let nombre_de = |dest: &str| {
        idx.get(dest).map(|s| s.name.clone()).unwrap_or_default()
    };
    // Candidate line per origin, then per destination.
    let mut candidatos: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    for (clave, destinos) in &necesarios {
        let mut por_destino: BTreeMap<String, u32> = BTreeMap::new();
        if de_modulo.get(clave).copied().unwrap_or(false) {
            // Module level: table line or first recorded module
            // site for the destination, the smaller that exists.
            let tabla = graph.const_member_lines.get(clave);
            let mut en_sitio: BTreeMap<String, u32> = BTreeMap::new();
            if let Some(filas) = graph.call_sites.get(clave) {
                for sitio in filas {
                    if sitio.line == 0 {
                        continue;
                    }
                    for t in sitio.targets.iter().chain(&sitio.weak_targets) {
                        if destinos.contains(t) {
                            let e = en_sitio.entry(t.clone()).or_insert(sitio.line);
                            *e = (*e).min(sitio.line);
                        }
                    }
                }
            }
            for dest in destinos {
                let mut mejor: Option<u32> =
                    tabla.and_then(|m| m.get(dest)).copied().filter(|l| *l > 0);
                if let Some(l) = en_sitio.get(dest) {
                    mejor = Some(mejor.map_or(*l, |m| m.min(*l)));
                }
                if let Some(l) = mejor {
                    por_destino.insert(dest.clone(), l);
                }
            }
        } else {
            let Some(o) = idx.get(clave.as_str()) else { continue };
            let dentro = |l: u32| l >= o.line && (o.end == 0 || l <= o.end);
            // `call_order` first match per destination, synthetic
            // links excluded (as `call_site_with` does).
            let mut de_orden: BTreeMap<String, u32> = BTreeMap::new();
            if let Some(orden) = graph.call_order.get(clave) {
                let sinteticos: BTreeSet<(u32, String)> = graph
                    .synthetic_call_order
                    .get(clave)
                    .map(|ss| ss.iter().cloned().collect())
                    .unwrap_or_default();
                for (l, t) in orden {
                    if destinos.contains(t)
                        && dentro(*l)
                        && !sinteticos.contains(&(*l, t.clone()))
                        && !de_orden.contains_key(t)
                    {
                        de_orden.insert(t.clone(), *l);
                    }
                }
            }
            // First recorded site per destination, one scan.
            let mut registrados: BTreeMap<String, u32> = BTreeMap::new();
            if let Some(filas) = graph.call_sites.get(clave) {
                for sitio in filas {
                    if !dentro(sitio.line) {
                        continue;
                    }
                    for t in sitio.targets.iter().chain(&sitio.weak_targets) {
                        if destinos.contains(t) && !registrados.contains_key(t) {
                            registrados.insert(t.clone(), sitio.line);
                        }
                    }
                }
            }
            for dest in destinos {
                if let Some(l) = de_orden.get(dest).or_else(|| registrados.get(dest)) {
                    por_destino.insert(dest.clone(), *l);
                }
            }
        }
        candidatos.insert(clave.clone(), por_destino);
    }
    for imp in impacts.iter_mut() {
        let Some(dudas) = &mut imp.ambiguous else { continue };
        for d in &mut dudas.files {
            if d.destinos_ids.is_empty() {
                continue;
            }
            let clave = d.origen_id.clone().unwrap_or_else(|| d.file.clone());
            let elegida = d
                .destinos_ids
                .iter()
                .filter_map(|dest| {
                    candidatos
                        .get(&clave)
                        .and_then(|m| m.get(dest))
                        .map(|l| (*l, nombre_de(dest), dest.clone()))
                })
                .min_by(|a, b| {
                    a.0.cmp(&b.0)
                        .then_with(|| a.1.cmp(&b.1))
                        .then_with(|| a.2.cmp(&b.2))
                });
            match elegida {
                Some((linea, nombre, _)) => {
                    d.line = linea;
                    d.may_use = nombre;
                    d.line_is_definition = false;
                }
                None => {
                    d.line = d.linea_base;
                    d.line_is_definition = d.linea_base_es_definicion;
                    if let Some(dest) = d
                        .destinos_ids
                        .iter()
                        .min_by(|a, b| nombre_de(a).cmp(&nombre_de(b)).then_with(|| a.cmp(b)))
                    {
                        d.may_use = nombre_de(dest);
                    }
                }
            }
        }
    }
}

/// The complete brief for a target (`views/orient.py:orient`'s dict).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrientBrief {
    pub target: String,
    pub kind: String,
    pub seam: Option<Vec<SeamHit>>,
    pub files: Vec<String>,
    pub symbols: usize,
    /// Files that firmly use the target (T-RUST-19DF): the number that
    /// answers "is any product use left?". For a file or module target,
    /// distinct files outside it. For a symbol target, distinct files with a
    /// firm reference to that symbol from another symbol (its own file
    /// counts; recursion does not). Weak-only homonyms never count.
    pub firm_users: usize,
    /// The same users, but only files with at least one firm reference from
    /// a product origin: a product symbol ([`es_producto`]), or a product
    /// file when the reference is a module reference (one whose only uses of
    /// the target are inline tests does not count).
    pub firm_users_production: usize,
    pub mass_pct: f64,
    pub cohesion: f64,
    pub transversal_declarado: bool,
    pub temperatura: BTreeMap<String, usize>,
    pub frios: usize,
    pub calientes: Vec<Caliente>,
    pub incoming: Vec<NeighborRow>,
    pub outgoing: Vec<NeighborRow>,
    pub incoming_total: usize,
    pub outgoing_total: usize,
    pub incoming_ambiguous: usize,
    pub outgoing_ambiguous: usize,
    /// T-RUST-19GO (4): rutas de los demás archivos firmes de
    /// `incoming` tras las filas mostradas, solo la ruta, hasta
    /// [`MAX_INCOMING_REST`] (el resto lo dice `incoming_total`).
    /// Omitido del JSON cuando está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incoming_rest: Vec<String>,
    pub duplicates: Vec<DuplicateRow>,
    /// Divergent homonyms touching the target (T-RUST-18N): same name
    /// in 2+ files, grouped by body shape. Empty when the caller did
    /// not compute them — and omitted from JSON then, so briefs
    /// without homonyms serialize exactly as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub homonyms: Vec<crate::homonyms::HomonymGroup>,
    /// Almost-identical same-named methods of different owner types
    /// touching the target (T-RUST-19AI, `copias entre tipos`): what
    /// 19AH took out of the groups, compared with the same shape
    /// similarity and reported apart. Empty (and omitted from JSON)
    /// when none reaches the bar, so briefs without them serialize
    /// exactly as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cross_type: Vec<crate::homonyms::CrossTypeCopy>,
    /// T-RUST-19CD: for a module or file target, its functions with their
    /// firm callers from outside. Empty (and omitted from JSON) for a
    /// symbol target.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub public_functions: Vec<PublicFunction>,
    /// T-RUST-19DL: con varias definiciones del mismo nombre, cada una con
    /// la forma calificada que la elige (`ruta::símbolo`). Vacío con una.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<String>,
    /// T-RUST-19DL: definiciones externas (`external = [...]`) que quedaron
    /// fuera porque el nombre también existe en producto.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
    /// T-RUST-19EV (since 0.7.0): for a symbol target, one entry per
    /// symbol with its state and its own firm and ambiguous uses. Empty
    /// (and omitted from JSON) for a file, module or seam target, whose
    /// sections below keep describing the file or module as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbol_targets: Vec<SymbolTarget>,
    /// Archivo analizado con 0 símbolos.
    #[serde(default, skip_serializing_if = "es_falso", rename = "no_definitions")]
    pub sin_definiciones: bool,
    /// Rust/Go sin definiciones: usuarios no seguidos (ver texto).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub users_note: String,
}

/// Liveness state of one symbol id: the first level in the priority
/// below that lists it (dead and weak win over the stronger grades, as in
/// `diff::levels`), `unknown` when no level lists it.
fn symbol_state(levels: &BTreeMap<String, Vec<String>>, id: &str) -> String {
    for level in [
        "DEAD_CANDIDATE",
        "ALIVE_PRODUCT_WEAK",
        "ALIVE_NOT_PRODUCT",
        "ALIVE_BY_NESTING",
        "ALIVE_PRODUCT",
    ] {
        if levels.get(level).is_some_and(|ids| ids.iter().any(|i| i == id)) {
            return level.to_owned();
        }
    }
    for (level, ids) in levels {
        if ids.iter().any(|i| i == id) {
            return level.clone();
        }
    }
    "unknown".to_owned()
}

/// One firm use in reverse-index form (T-RUST-19EZ): the display row
/// [`SymbolUse`] plus the using symbol's id. `None` is a module-level
/// use, where a reverse chain ends: there is no symbol to follow.
struct FirmUse {
    u: SymbolUse,
    origin: Option<String>,
    /// The use kept a real site (a call/reference line inside the
    /// origin, a const-use line, or a table line naming the target),
    /// as opposed to `line` being the origin's definition fallback
    /// (T-RUST-19FC): only then does the step carry a proof line.
    real_site: bool,
    /// A liveness link (type to method, trait to `impl`, embedded
    /// type) and nothing else: no use of the destination was seen.
    link: bool,
}

fn ordena_uses(uses: &mut [UsoAmbiguo]) {
    uses.sort_by(|a, b| {
        a.u.same_file
            .cmp(&b.u.same_file)
            .then_with(|| a.u.file.cmp(&b.u.file))
            .then_with(|| a.u.line.cmp(&b.u.line))
            .then_with(|| a.u.symbol.cmp(&b.u.symbol))
            .then_with(|| a.u.via.cmp(&b.u.via))
    });
}

/// A file's module-level reference is usually the import of a use the
/// list already names: it stays only when it adds a file or a product
/// cut, so the counts by file do not move.
fn sin_imports_uses(uses: &mut Vec<UsoAmbiguo>) {
    let named: BTreeSet<(String, bool)> = uses
        .iter()
        .filter(|x| !x.u.module_ref)
        .map(|x| (x.u.file.clone(), x.u.product))
        .collect();
    uses.retain(|x| !x.u.module_ref || !named.contains(&(x.u.file.clone(), x.u.product)));
}

fn sin_imports_firm(uses: &mut Vec<FirmUse>) {
    let named: BTreeSet<(String, bool)> = uses
        .iter()
        .filter(|x| !x.u.module_ref)
        .map(|x| (x.u.file.clone(), x.u.product))
        .collect();
    uses.retain(|x| !x.u.module_ref || !named.contains(&(x.u.file.clone(), x.u.product)));
}

/// The firm uses of every symbol, indexed once by destination
/// (T-RUST-19EZ): the single rule `symbol_targets` lists and
/// `--impact` walks, built in one pass over the edges instead of
/// rescanning them per symbol. Each bucket is exactly the `uses` of
/// that destination in `symbol_targets`: strong edges from another
/// symbol, strong module references (trimmed by `sin_imports_firm`),
/// then indirect uses through a module-level constant flagged `via`.
/// `wanted` restricts the buckets built (the brief asks for one or
/// two destinations; `--impact` walks unknown ground and wants all).
/// T-RUST-19GT: functions whose only link to a destination is the
/// import statement inside them come back in the second map instead
/// of the firm buckets, so `--impact` never walks through them.
fn reverse_firm_uses<F>(
    graph: &Graph,
    cfg: &ProjectConfig,
    test_sym: &F,
    wanted: Option<&BTreeSet<String>>,
    prueba: Option<&PruebaDeUso<'_>>,
) -> (BTreeMap<String, Vec<FirmUse>>, BTreeMap<String, Vec<ImportOnlyUse>>)
where
    F: Fn(&str, u32, &str) -> bool,
{
    let idx = graph.index();
    let index: BTreeMap<&str, &crate::graph::Symbol> =
        graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    // Indexed form of `origen_es_producto` for one destination: whether
    // the file has a strong use of it from a non-test symbol, or from
    // any symbol at all. Precomputing both sets keeps the module
    // product cut identical without rescanning the edges per file.
    let mut file_uses_any: BTreeSet<(String, String)> = BTreeSet::new();
    let mut file_uses_nontest: BTreeSet<(String, String)> = BTreeSet::new();
    for (origin, destinations) in &graph.strong_edges {
        let Some(o) = idx.get(origin.as_str()) else {
            continue;
        };
        for d in destinations {
            if wanted.is_some_and(|w| !w.contains(d.as_str())) {
                continue;
            }
            // T-RUST-19GT: un import local sin uso no es uso del archivo.
            if solo_importa(graph, &idx, origin, d).is_some() {
                continue;
            }
            file_uses_any.insert((o.file.clone(), d.clone()));
            if !test_sym(&o.file, o.line, &o.name) {
                file_uses_nontest.insert((o.file.clone(), d.clone()));
            }
        }
    }
    let module_product = |origin: &str, dest: &str| -> bool {
        if let Some(s) = index.get(origin) {
            return es_producto(cfg, s, test_sym);
        }
        if !cfg.is_product(origin) {
            return false;
        }
        if file_uses_nontest.contains(&(origin.to_owned(), dest.to_owned())) {
            return true;
        }
        !file_uses_any.contains(&(origin.to_owned(), dest.to_owned()))
    };
    let mut out: BTreeMap<String, Vec<FirmUse>> = BTreeMap::new();
    let mut out_import: BTreeMap<String, Vec<ImportOnlyUse>> = BTreeMap::new();
    for (origin, destinations) in &graph.strong_edges {
        let Some(o) = idx.get(origin.as_str()) else {
            continue;
        };
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for dest in destinations {
            if dest == origin || !seen.insert(dest.as_str()) {
                continue;
            }
            if wanted.is_some_and(|w| !w.contains(dest.as_str())) {
                continue;
            }
            let Some(s) = idx.get(dest.as_str()) else {
                continue;
            };
            // T-RUST-19GT: con al menos un uso real enlazado, la fila
            // lleva su primer uso real; si lo único es el import y el
            // extractor no halló lectura (propia, o anidada sin cubrir
            // por un uso firme), va aparte. T-RUST-19GT (devolución,
            // punto 2): si hay lectura pero ninguna arista de lectura
            // llega a `dest`, la fila sigue firme con la línea y el
            // texto de la primera lectura; el motivo se busca en esa
            // línea y, sin sitio allí, en la del import (el de esta
            // arista, como hoy), nunca uno inventado.
            let (real, import) = linea_real_y_import(graph, &idx, origin, dest);
            let firme_sin_real = if real.is_none() {
                import
                    .as_ref()
                    .and_then(|imp| linea_firme_sin_real(graph, &idx, origin, dest, imp))
            } else {
                None
            };
            let sitio = real.or(firme_sin_real);
            if sitio.is_none() {
                if let Some(imp) = &import {
                    out_import.entry(dest.clone()).or_default().push(ImportOnlyUse {
                        symbol: o.name.clone(),
                        file: o.file.clone(),
                        line: imp.linea,
                        product: es_producto(cfg, o, test_sym),
                    });
                    continue;
                }
            }
            let linea = sitio.unwrap_or(o.line);
            let (texto, motivo) = match prueba {
                Some(p) => {
                    let mut motivo = p.motivo(
                        graph,
                        Some(origin.as_str()),
                        dest.as_str(),
                        linea,
                        sitio.is_some(),
                        o.file == s.file,
                        &s.file,
                        &s.name,
                        "",
                    );
                    if motivo.is_empty() {
                        if let Some(imp) = &import {
                            if imp.linea != linea {
                                motivo = p.motivo(
                                    graph,
                                    Some(origin.as_str()),
                                    dest.as_str(),
                                    imp.linea,
                                    true,
                                    o.file == s.file,
                                    &s.file,
                                    &s.name,
                                    "",
                                );
                            }
                        }
                    }
                    (
                        p.texto(&o.file, linea, sitio.is_some()),
                        motivo,
                    )
                }
                None => (String::new(), String::new()),
            };
            out.entry(dest.clone()).or_default().push(FirmUse {
                u: SymbolUse {
                    symbol: o.name.clone(),
                    file: o.file.clone(),
                    line: linea,
                    product: es_producto(cfg, o, test_sym),
                    same_file: o.file == s.file,
                    module_ref: false,
                    via: String::new(),
                    text: texto,
                    why: motivo,
                },
                origin: Some(origin.clone()),
                real_site: sitio.is_some(),
                link: sitio.is_none()
                    && graph
                        .synthetic_call_order
                        .get(origin)
                        .is_some_and(|ss| ss.iter().any(|(_, t)| t == dest)),
            });
        }
    }
    for (origin, destinations) in &graph.strong_module_refs {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for dest in destinations {
            if !seen.insert(dest.as_str()) {
                continue;
            }
            if wanted.is_some_and(|w| !w.contains(dest.as_str())) {
                continue;
            }
            let Some(s) = idx.get(dest.as_str()) else {
                continue;
            };
            // T-RUST-19EY: la línea real donde una tabla del
            // archivo nombra al símbolo, si la hay (antes 0).
            let linea_tabla = graph
                .const_member_lines
                .get(origin)
                .and_then(|m| m.get(dest))
                .copied()
                .unwrap_or(0);
            // T-RUST-19GB enmienda 2: con prueba (solo `--orient`; sin
            // ella, `--impact` conserva su salida exacta) la línea es
            // la primera de uso real: la de la tabla que nombra al
            // destino o la del sitio de módulo guardado, la menor de
            // las dos que haya. Si solo hay import, no hay ninguna y
            // la fila queda en 0 como hoy. La cita lleva el motivo de
            // ese mismo sitio.
            let (linea, texto, motivo) = match prueba {
                Some(p) => {
                    let linea_real = [linea_tabla, primera_linea_de_modulo(graph, origin, dest).unwrap_or(0)]
                        .into_iter()
                        .filter(|l| *l > 0)
                        .min()
                        .unwrap_or(0);
                    (
                        linea_real,
                        p.texto(origin, linea_real, linea_real > 0),
                        p.motivo(
                            graph,
                            Some(origin.as_str()),
                            dest.as_str(),
                            linea_real,
                            linea_real > 0,
                            *origin == s.file,
                            &s.file,
                            &s.name,
                            "",
                        ),
                    )
                }
                None => (linea_tabla, String::new(), String::new()),
            };
            out.entry(dest.clone()).or_default().push(FirmUse {
                u: SymbolUse {
                    symbol: String::new(),
                    file: origin.clone(),
                    line: linea,
                    product: module_product(origin, dest),
                    same_file: *origin == s.file,
                    module_ref: true,
                    via: String::new(),
                    text: texto,
                    why: motivo,
                },
                origin: None,
                real_site: linea > 0,
                link: false,
            });
        }
    }
    for uses in out.values_mut() {
        sin_imports_firm(uses);
    }
    // T-RUST-19EY: usos indirectos por constante de nivel de
    // módulo, en la lista firme con su `via`. No pasan por
    // `sin_imports` (no son la referencia de módulo que una
    // llamada ya nombra) ni cuentan en `firm_users`: quien ya usa
    // al símbolo directo en la misma línea no se repite.
    for (dest, filas) in &graph.via_uses {
        if wanted.is_some_and(|w| !w.contains(dest.as_str())) {
            continue;
        }
        let Some(s) = idx.get(dest.as_str()) else {
            continue;
        };
        let uses = out.entry(dest.clone()).or_default();
        let directos: BTreeSet<(String, String, u32)> = uses
            .iter()
            .filter(|x| x.u.via.is_empty())
            .map(|x| (x.u.symbol.clone(), x.u.file.clone(), x.u.line))
            .collect();
        let mut vistos_via: BTreeSet<(String, String, u32, String)> = BTreeSet::new();
        for vu in filas {
            if !vu.origin.is_empty() && vu.origin == *dest {
                continue;
            }
            let clave_directa = (vu.symbol.clone(), vu.file.clone(), vu.line);
            if directos.contains(&clave_directa) {
                continue;
            }
            if !vistos_via.insert((
                vu.symbol.clone(),
                vu.file.clone(),
                vu.line,
                vu.via.clone(),
            )) {
                continue;
            }
            // T-RUST-19GO (2): fila de implementación — solo `--orient`
            // (con prueba); `--impact` pasa sin prueba y no la ve, así
            // su cadena queda intacta.
            let tipo_impl = tipo_de_impl(&vu.via);
            if tipo_impl.is_some() && prueba.is_none() {
                continue;
            }
            let product = if !vu.origin.is_empty() {
                idx.get(vu.origin.as_str())
                    .map(|o| es_producto(cfg, o, test_sym))
                    .unwrap_or(false)
            } else {
                cfg.is_product(&vu.file)
            };
            let (texto, motivo) = match prueba {
                Some(p) => (
                    p.texto(&vu.file, vu.line, vu.line > 0),
                    p.motivo(
                        graph,
                        (!vu.origin.is_empty()).then_some(vu.origin.as_str()),
                        dest.as_str(),
                        vu.line,
                        vu.line > 0,
                        vu.file == s.file,
                        &s.file,
                        &s.name,
                        &vu.via,
                    ),
                ),
                None => (String::new(), String::new()),
            };
            // `ns:` es firme también sin prueba.
            let ns_tipo = vu.via.strip_prefix("ns:");
            let (motivo, via_sale, symbol_sale) = if let Some(ns) = ns_tipo {
                let m = if prueba.is_some() {
                    format!("type {} through namespace {}", s.name, ns)
                } else {
                    String::new()
                };
                (m, String::new(), vu.symbol.clone())
            } else {
                match tipo_impl {
                    Some(tipo) => {
                        let m = if tipo.is_empty() {
                            format!("implements {}", s.name)
                        } else {
                            format!("implements {} for {}", s.name, tipo)
                        };
                        (m, String::new(), String::new())
                    }
                    None => (motivo, vu.via.clone(), vu.symbol.clone()),
                }
            };
            uses.push(FirmUse {
                u: SymbolUse {
                    symbol: symbol_sale,
                    file: vu.file.clone(),
                    line: vu.line,
                    product,
                    same_file: vu.file == s.file,
                    module_ref: vu.origin.is_empty(),
                    via: via_sale,
                    text: texto,
                    why: motivo,
                },
                origin: if vu.origin.is_empty() {
                    None
                } else {
                    Some(vu.origin.clone())
                },
                real_site: vu.line > 0,
                link: false,
            });
        }
    }
    for uses in out.values_mut() {
        uses.sort_by(|a, b| {
            a.u.same_file
                .cmp(&b.u.same_file)
                .then_with(|| a.u.file.cmp(&b.u.file))
                .then_with(|| a.u.line.cmp(&b.u.line))
                .then_with(|| a.u.symbol.cmp(&b.u.symbol))
                .then_with(|| a.u.via.cmp(&b.u.via))
        });
    }
    for filas in out_import.values_mut() {
        filas.sort_by(|a, b| {
            a.file
                .cmp(&b.file)
                .then_with(|| a.line.cmp(&b.line))
                .then_with(|| a.symbol.cmp(&b.symbol))
        });
    }
    (out, out_import)
}

/// One ambiguous use as `--impact` carries it (T-RUST-19GM): the
/// row — always with its base line, exactly as `--orient` has
/// always produced it — plus the using symbol's id (`None` at
/// module level, where the file is the user), the destination
/// ids it represents (one here; `--impact`'s dedup may merge
/// more into it), and whether the base line is only the caller's
/// definition. The real site line is filled in afterwards, once
/// the shown doubts are known ([`completar_lineas_de_dudas`]), so
/// no sorting, dedup or counting ever sees it. `--orient`
/// discards all of this extra state and keeps its lines.
#[derive(Clone)]
struct UsoAmbiguo {
    u: SymbolUse,
    origen: Option<String>,
    destinos_ids: Vec<String>,
    linea_es_definicion: bool,
}

/// [`reverse_ambiguous_uses_detalle`] keeping the using/destination ids
/// and the definition flag. The lines are exactly the ones this
/// index has always produced (a `call_order` site or the
/// caller's definition; a table line at module level).
fn reverse_ambiguous_uses_detalle<F>(
    graph: &Graph,
    cfg: &ProjectConfig,
    test_sym: &F,
    wanted: Option<&BTreeSet<String>>,
    prueba: Option<&PruebaDeUso<'_>>,
) -> BTreeMap<String, Vec<UsoAmbiguo>>
where
    F: Fn(&str, u32, &str) -> bool,
{
    let idx = graph.index();
    let mut out: BTreeMap<String, Vec<UsoAmbiguo>> = BTreeMap::new();
    for (origin, destinations) in &graph.edges {
        let Some(o) = idx.get(origin.as_str()) else {
            continue;
        };
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for dest in destinations {
            if dest == origin || !seen.insert(dest.as_str()) {
                continue;
            }
            if wanted.is_some_and(|w| !w.contains(dest.as_str())) {
                continue;
            }
            let Some(s) = idx.get(dest.as_str()) else {
                continue;
            };
            if graph
                .strong_edges
                .get(origin)
                .is_some_and(|ds| ds.iter().any(|d| d == dest))
            {
                continue;
            }
            let sitio = call_site_with(graph, &idx, origin, dest);
            // Base line, as always: the real site line of a
            // doubtful use is filled in at the very end, once the
            // shown doubts are known (T-RUST-19GM, second round).
            let linea = sitio.unwrap_or(o.line);
            let (texto, motivo) = match prueba {
                Some(p) => (
                    p.texto(&o.file, linea, sitio.is_some()),
                    p.motivo(
                        graph,
                        Some(origin.as_str()),
                        dest.as_str(),
                        linea,
                        sitio.is_some(),
                        o.file == s.file,
                        &s.file,
                        &s.name,
                        "",
                    ),
                ),
                None => (String::new(), String::new()),
            };
            out.entry(dest.clone()).or_default().push(UsoAmbiguo {
                origen: Some(origin.clone()),
                destinos_ids: vec![dest.clone()],
                linea_es_definicion: sitio.is_none(),
                u: SymbolUse {
                    symbol: o.name.clone(),
                    file: o.file.clone(),
                    line: linea,
                    product: es_producto(cfg, o, test_sym),
                    same_file: o.file == s.file,
                    module_ref: false,
                    via: String::new(),
                    text: texto,
                    why: motivo,
                },
            });
        }
    }
    for (origin, destinations) in &graph.module_refs {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for dest in destinations {
            if !seen.insert(dest.as_str()) {
                continue;
            }
            if wanted.is_some_and(|w| !w.contains(dest.as_str())) {
                continue;
            }
            let Some(s) = idx.get(dest.as_str()) else {
                continue;
            };
            if graph
                .strong_module_refs
                .get(origin)
                .is_some_and(|ds| ds.iter().any(|d| d == dest))
            {
                continue;
            }
            let linea_tabla = graph
                .const_member_lines
                .get(origin)
                .and_then(|m| m.get(dest))
                .copied()
                .unwrap_or(0);
            // Enmienda 2, igual que en las firmes (solo con prueba):
            // primera línea real entre la de tabla y la del sitio de
            // módulo guardado, con su motivo.
            let (linea, texto, motivo) = match prueba {
                Some(p) => {
                    let linea_real = [linea_tabla, primera_linea_de_modulo(graph, origin, dest).unwrap_or(0)]
                        .into_iter()
                        .filter(|l| *l > 0)
                        .min()
                        .unwrap_or(0);
                    (
                        linea_real,
                        p.texto(origin, linea_real, linea_real > 0),
                        p.motivo(
                            graph,
                            Some(origin.as_str()),
                            dest.as_str(),
                            linea_real,
                            linea_real > 0,
                            *origin == s.file,
                            &s.file,
                            &s.name,
                            "",
                        ),
                    )
                }
                None => (linea_tabla, String::new(), String::new()),
            };
            out.entry(dest.clone()).or_default().push(UsoAmbiguo {
                // A module-level row has no caller definition to
                // fall back to: its line is a table/site line or 0.
                origen: None,
                destinos_ids: vec![dest.clone()],
                linea_es_definicion: false,
                u: SymbolUse {
                    symbol: String::new(),
                    file: origin.clone(),
                    line: linea,
                    product: cfg.is_product(origin),
                    same_file: *origin == s.file,
                    module_ref: true,
                    via: String::new(),
                    text: texto,
                    why: motivo,
                },
            });
        }
    }
    for uses in out.values_mut() {
        sin_imports_uses(uses);
        ordena_uses(uses);
    }
    // Lo ya firme por `ns:` no queda dudoso.
    let firmes_ns: BTreeSet<(String, String, u32, String)> = graph
        .via_uses
        .iter()
        .flat_map(|(dest, filas)| {
            filas
                .iter()
                .filter(|f| f.via.starts_with("ns:"))
                .map(move |f| {
                    (
                        dest.clone(),
                        f.file.clone(),
                        f.line,
                        f.symbol.clone(),
                    )
                })
        })
        .collect();
    if !firmes_ns.is_empty() {
        out.retain(|dest, uses| {
            uses.retain(|x| {
                !firmes_ns.contains(&(
                    dest.clone(),
                    x.u.file.clone(),
                    x.u.line,
                    x.u.symbol.clone(),
                ))
            });
            !uses.is_empty()
        });
    }
    out
}

/// T-RUST-19GY: el último segmento escrito de un nombre (`a::b::m`
/// o `a.b.m` → `m`; los genéricos se cortan en `<`).
fn ultimo_segmento(nombre: &str) -> String {
    let cabeza = nombre.split('<').next().unwrap_or(nombre).trim();
    let ultimo = cabeza.rsplit("::").next().unwrap_or(cabeza);
    ultimo.rsplit('.').next().unwrap_or(ultimo).trim().to_owned()
}

fn es_tipo_en_vistas(s: &crate::graph::Symbol) -> bool {
    matches!(s.kind.as_str(), "class" | "type" | "interface")
}

/// T-RUST-19GY: el contenedor inmediato de `s` en su archivo cuando
/// ese contenedor es un tipo (la clase o interfaz que lo define);
/// una función anidada dentro de un método no hereda el tipo del
/// método que la contiene, así que ahí no hay dueño.
fn dueno_inmediato<'g>(
    por_archivo: &BTreeMap<&'g str, Vec<&'g crate::graph::Symbol>>,
    s: &'g crate::graph::Symbol,
) -> Option<&'g crate::graph::Symbol> {
    let mut mejor: Option<&crate::graph::Symbol> = None;
    for c in por_archivo.get(s.file.as_str()).into_iter().flatten() {
        if c.id == s.id || c.line > s.line || c.end == 0 || c.end < s.end {
            continue;
        }
        let gana = match mejor {
            None => true,
            Some(m) => {
                let span_c = c.end - c.line;
                let span_m = m.end - m.line;
                span_c < span_m || (span_c == span_m && c.line > m.line)
            }
        };
        if gana {
            mejor = Some(c);
        }
    }
    mejor.filter(|c| es_tipo_en_vistas(c))
}

/// T-RUST-19GY devolución 1: los tipos base transitivos de `inicio`
/// recorriendo solo `bases_directas` (la herencia real publicada por
/// el grafo: la cabecera de la declaración). Nada de aristas de
/// mención: un campo anotado o un parámetro que nombra a otro tipo
/// no lo convierte en base.
fn ancestros_tipo(graph: &Graph, inicio: &str) -> BTreeSet<String> {
    let mut vistos: BTreeSet<String> = BTreeSet::new();
    let mut pila: Vec<String> = vec![inicio.to_owned()];
    while let Some(actual) = pila.pop() {
        for d in graph.bases_directas.get(actual.as_str()).into_iter().flatten() {
            if vistos.insert(d.clone()) {
                pila.push(d.clone());
            }
        }
    }
    vistos.remove(inicio);
    vistos
}

/// T-RUST-19GY devolución 1: el único tipo llamado `nombre` (último
/// segmento). Con más de un candidato no se afirma ninguno.
fn tipo_unico_por_nombre<'g>(
    tipos: &[&'g crate::graph::Symbol],
    nombre: &str,
) -> Option<&'g crate::graph::Symbol> {
    let mut candidatos = tipos.iter().filter(|s| ultimo_segmento(&s.name) == nombre);
    let uno = candidatos.next()?;
    candidatos.next().is_none().then_some(*uno)
}

/// T-RUST-19GY devolución 1: `true` si el dueño que el extractor
/// calculó para `m` (`dueno`, solo un nombre) es el tipo `tipo_id`.
/// El nombre pelado no basta con homónimos: solo afirma si tras
/// acotar (un solo candidato en el proyecto, mismo módulo definidor
/// en Rust o mismo directorio en Go) queda ese id; si hay más de un
/// candidato, no se afirma nada.
fn dueno_llega_a_id(
    graph: &Graph,
    tipos: &[&crate::graph::Symbol],
    m: &crate::graph::Symbol,
    tipo_id: &str,
    tipo_nombre: &str,
) -> bool {
    let Some(d) = graph.dueno.get(&m.id) else { return false };
    let buscado = ultimo_segmento(d);
    if buscado != tipo_nombre {
        return false;
    }
    let candidatos: Vec<&crate::graph::Symbol> = tipos
        .iter()
        .copied()
        .filter(|s| ultimo_segmento(&s.name) == buscado)
        .collect();
    if candidatos.len() == 1 {
        return candidatos[0].id == tipo_id;
    }
    // Mismo módulo definidor que el método (Rust).
    let acotados: Vec<&crate::graph::Symbol> = match graph.symmod.get(&m.id) {
        Some(modulo_m) => candidatos
            .iter()
            .copied()
            .filter(|s| graph.symmod.get(&s.id) == Some(modulo_m))
            .collect(),
        None => Vec::new(),
    };
    if acotados.len() == 1 {
        return acotados[0].id == tipo_id;
    }
    if !m.file.ends_with(".go") {
        return false;
    }
    // Mismo directorio (el paquete de Go).
    fn dir_de(archivo: &str) -> &str {
        archivo.rsplit_once('/').map_or("", |(d, _)| d)
    }
    let en_dir: Vec<&crate::graph::Symbol> = candidatos
        .iter()
        .copied()
        .filter(|s| dir_de(&s.file) == dir_de(&m.file))
        .collect();
    en_dir.len() == 1 && en_dir[0].id == tipo_id
}

/// T-RUST-19GY devolución 3: el id del tipo dueño de un método, por
/// contención (Python/TypeScript, y los métodos de un trait en Rust)
/// o por el `dueno` que el extractor calculó resuelto a un único id
/// (`dueno_llega_a_id`: mismo criterio de homónimos que el resto de
/// la vista). Sin dueño afirmable no se devuelve ninguno.
fn dueno_id_de<'g>(
    graph: &Graph,
    por_archivo: &BTreeMap<&'g str, Vec<&'g crate::graph::Symbol>>,
    tipos: &[&'g crate::graph::Symbol],
    m: &'g crate::graph::Symbol,
) -> Option<String> {
    if let Some(c) = dueno_inmediato(por_archivo, m) {
        return Some(c.id.clone());
    }
    let buscado = ultimo_segmento(graph.dueno.get(&m.id)?);
    tipos
        .iter()
        .filter(|s| ultimo_segmento(&s.name) == buscado)
        .find(|s| dueno_llega_a_id(graph, tipos, m, &s.id, &buscado))
        .map(|s| s.id.clone())
}

/// T-RUST-19GY devolución 3: ¿este método llama a la versión
/// superior de sí mismo entre los `candidatos` (métodos del mismo
/// nombre de antepasados en el camino a la dueña del método
/// contenedor)? Vale la prueba grabada (`sup|`/`cls|`/`path|`: en
/// Python `super().m()` y `Base.m(self)`, en Rust la ruta al trait)
/// y, en TypeScript, la línea escrita `super.m()`, que el grafo
/// graba como anotación sobre la base (mismo criterio que
/// `es_super_en_via`). Sin lector de líneas no se afirma por texto.
///
/// Devolución 4: el resultado es de tres valores. `Some(true)` si
/// una fila cargada a un candidato trae la prueba (o la línea lo
/// dice), `Some(false)` si la fila a un candidato está cargada y no
/// es de la versión superior, o si el cuerpo del método se pudo
/// leer entero y no escribe ninguna llamada a la versión superior.
/// `None` si la fila necesaria no está cargada y el cuerpo no se
/// puede leer: con el grafo leído del disco el subconjunto de
/// sitios puede no traerla, y por falta de dato nunca se corta.
///
/// Devolución 6: se corta solo con certeza. Aunque haya una fila a
/// un candidato sin prueba de `super`, el cuerpo leído manda
/// cuando muestra una forma dudosa, y entonces no se corta
/// (`None`): `super(X, self).m`/`super(X, cls).m` (sin resolver a
/// cuál llega), `super` indirecto (`getattr(super(), "m")`,
/// `s = super(); s.m()`, `super` y `.m` en líneas distintas) o una
/// llamada a otro método propio (`self.x()`/`this.x()`, en Rust
/// también `Trait::x(self)`) cuyo cuerpo sí llama a la versión
/// superior de `m`, un solo nivel (`nivel` 1 al entrar, 0 al
/// revisar ese otro método). Sin cuerpo leído se conserva el
/// criterio de la devolución 4 (fila a candidato: no llama; sin
/// fila ni cuerpo: no se afirma nada).
#[allow(clippy::too_many_arguments)]
fn llama_version_superior(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
    leer_linea: Option<&dyn Fn(&str, u32) -> String>,
    metodo_id: &str,
    nombre: &str,
    candidatos: &BTreeSet<String>,
    metodos_por_tipo: &BTreeMap<String, BTreeMap<String, Vec<String>>>,
    dueno_tipo: &str,
    nivel: u32,
) -> Option<bool> {
    let origen = idx.get(metodo_id);
    let mut fila_a_candidato = false;
    // Devolución 6, forma 3 por filas: destinos de llamadas sobre el
    // propio objeto (prueba `propio`) o por ruta (`path|`, en Rust
    // `Trait::x(self)`), distintas de `nombre`, que pueden ser el
    // otro método propio a revisar.
    let mut otros_por_filas: BTreeSet<String> = BTreeSet::new();
    if let Some(filas) = graph.call_sites.get(metodo_id) {
        for sitio in filas {
            if nivel > 0 && sitio.name != nombre {
                let es_propio_o_ruta = sitio.proof.as_deref().is_some_and(|p| {
                    p.starts_with("path|") || p.split('|').any(|seg| seg == "propio")
                });
                if es_propio_o_ruta {
                    otros_por_filas.extend(sitio.targets.iter().cloned());
                    otros_por_filas.extend(sitio.weak_targets.iter().cloned());
                }
            }
            if !sitio.targets.iter().any(|t| candidatos.contains(t))
                && !sitio.weak_targets.iter().any(|t| candidatos.contains(t))
            {
                continue;
            }
            fila_a_candidato = true;
            if let Some(p) = sitio.proof.as_deref() {
                // `#super`: T-RUST-19GZ paso 3, `super.m()` de TS/JS
                // partido en líneas o con comentario entre medio, que
                // el texto pegado de abajo no reconoce.
                if p.starts_with("sup|")
                    || p.starts_with("cls|")
                    || p.starts_with("path|")
                    || es_super_escrito(p)
                {
                    return Some(true);
                }
            }
            if let (Some(leer), Some(origen)) = (leer_linea, origen) {
                let texto = leer(&origen.file, sitio.line);
                if texto.contains(&format!("super().{nombre}"))
                    || texto.contains(&format!("super.{nombre}"))
                {
                    return Some(true);
                }
            }
        }
    }
    // El cuerpo escrito (sin espacios, para que `super()` partido
    // en varias líneas también cuente) se lee siempre que se pueda:
    // una fila a un candidato sin prueba no basta para cortar si el
    // cuerpo muestra una forma dudosa de las de arriba (caso
    // `super(Lado, self)` de la devolución 6, donde la fila débil
    // llegaba a candidatos y el cuerpo decía lo contrario).
    let (leer, origen) = match (leer_linea, origen) {
        (Some(leer), Some(origen)) => (leer, origen),
        _ => return fila_a_candidato.then_some(false),
    };
    let mut cuerpo = String::new();
    let mut leido = false;
    for linea in origen.line..=origen.line.max(origen.end) {
        let texto = leer(&origen.file, linea);
        leido |= !texto.trim().is_empty();
        cuerpo.extend(texto.chars().filter(|c| !c.is_whitespace()));
    }
    if !leido {
        return fila_a_candidato.then_some(false);
    }
    let escribe_superior = cuerpo.contains(&format!("super().{nombre}"))
        || cuerpo.contains(&format!("super.{nombre}"))
        || (nombre == "constructor" && cuerpo.contains("super("))
        || {
            // Nombre del tipo dueño de cada candidato: del `dueno`
            // del grafo cuando lo trae (métodos de `impl`), y si no
            // (el método de un trait no lo trae) del mapa de la
            // cadena, que ya liga cada tipo con sus métodos.
            let nombres_candidatos: Vec<String> = candidatos
                .iter()
                .filter_map(|cid| {
                    if let Some(d) = graph.dueno.get(cid) {
                        return Some(ultimo_segmento(d));
                    }
                    metodos_por_tipo.iter().find_map(|(tid, metodos)| {
                        let contiene = metodos
                            .get(nombre)
                            .is_some_and(|ids| ids.contains(cid));
                        contiene
                            .then(|| idx.get(tid.as_str()))
                            .flatten()
                            .map(|s| ultimo_segmento(&s.name))
                    })
                })
                .collect();
            // `Trait.m(...)` y, en Rust, `Trait::m(self)` o
            // `<dyn Trait>::m(self)` / `<Tipo as Trait>::m(self)`.
            nombres_candidatos.iter().any(|dn| {
                cuerpo.contains(&format!("{dn}.{nombre}("))
                    || cuerpo.contains(&format!("{dn}::{nombre}("))
                    || cuerpo.contains(&format!("{dn}>::{nombre}("))
            })
        };
    // `super(F, self).m(...)`: un `super(` seguido, sin otra llamada
    // de por medio, de `).m(` (con lo ya pegado sin espacios).
    let escribe_super_clase = !escribe_superior
        && cuerpo.match_indices("super(").any(|(i, _)| {
            let resto = &cuerpo[i + "super(".len()..];
            let hasta = resto.find(");").unwrap_or(resto.len()).min(60);
            resto.get(..hasta).is_some_and(|t| t.contains(&format!(").{nombre}(")))
        });
    if escribe_superior || escribe_super_clase {
        return Some(true);
    }
    // Devolución 6, forma 3: una llamada a otro método de la misma
    // clase (`self.x()`, `this.x()`, `cls.x()`, o en Rust
    // `Ruta::x(self)`) cuyo cuerpo sí llama a la versión superior.
    // Los nombres salen de las filas de arriba y del cuerpo pegado,
    // y los ids, de los métodos del tipo dueño ya armados para la
    // cadena (nada de recorrer todo el proyecto). Un solo nivel:
    // al revisar el otro método no se vuelve a expandir esta forma.
    let mut duda_otro = false;
    if nivel > 0 {
        let mut por_revisar: BTreeSet<String> = otros_por_filas;
        for patron in ["self.", "this.", "cls.", "::"] {
            for (i, _) in cuerpo.match_indices(patron) {
                let resto = &cuerpo[i + patron.len()..];
                let ident: String = resto
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if ident.is_empty() || ident == nombre {
                    continue;
                }
                if resto[ident.len()..].starts_with('(') {
                    if let Some(ids) =
                        metodos_por_tipo.get(dueno_tipo).and_then(|m| m.get(&ident))
                    {
                        por_revisar.extend(ids.iter().cloned());
                    }
                }
            }
        }
        por_revisar.retain(|id| id != metodo_id);
        for id in por_revisar {
            match llama_version_superior(
                graph,
                idx,
                leer_linea,
                &id,
                nombre,
                candidatos,
                metodos_por_tipo,
                dueno_tipo,
                0,
            ) {
                Some(true) => return Some(true),
                None => duda_otro = true,
                Some(false) => {}
            }
        }
    }
    // Devolución 6, formas 1 y 2: hay duda y no se corta.
    // 1. `super(X, self).m` / `super(X, cls).m`: un `super(` con
    //    argumentos (una coma dentro) seguido de `).m`.
    let forma_super_con_clase = cuerpo.match_indices("super(").any(|(i, _)| {
        let resto = &cuerpo[i + "super(".len()..];
        resto
            .find(&format!(").{nombre}"))
            .is_some_and(|j| resto[..j].contains(','))
    });
    // 2. `super` como valor (asignado, pasado a `getattr`, devuelto)
    //    mientras el cuerpo nombra a `m` como llamada o como texto
    //    entrecomillado: el acceso real puede ser ese `super` con
    //    otro nombre o en otra línea. `super().otro()` y
    //    `super.otro()` son accesos directos a otro método y no
    //    cuentan; los directos a `m` ya volvieron `Some(true)`.
    let menciona_m = cuerpo.contains(&format!(".{nombre}("))
        || cuerpo.contains(&format!("\"{nombre}\""))
        || cuerpo.contains(&format!("'{nombre}'"));
    let super_como_valor = cuerpo.match_indices("super").any(|(i, _)| {
        let antes_ok = i == 0
            || !cuerpo[..i]
                .chars()
                .last()
                .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.');
        if !antes_ok {
            return false;
        }
        let resto = &cuerpo[i + "super".len()..];
        // Frontera tras `super`: si sigue un identificador, es otro
        // nombre (`superClase`), no el `super` de la herencia.
        if resto
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
        {
            return false;
        }
        if resto.starts_with(&format!("().{nombre}"))
            || resto.starts_with(&format!(".{nombre}"))
        {
            return false;
        }
        (resto.starts_with("()") && !resto.starts_with("()."))
            || (!resto.starts_with('(') && !resto.starts_with('.'))
    });
    if forma_super_con_clase || (menciona_m && super_como_valor) || duda_otro {
        return None;
    }
    Some(false)
}

/// T-RUST-19GY devolución 4: los métodos de la versión superior que
/// un definidor puede llamar para que la cadena de `super()` llegue
/// a la dueña: los métodos llamados `c_name` de cada antepasado del
/// definidor que está en el camino hacia la dueña (ella incluida).
/// Es el conjunto que `llama_version_superior` consulta; el índice
/// carga también sus filas de sitios (ver
/// [`candidatos_contenedores`]).
fn candidatos_de_definidor(
    graph: &Graph,
    metodos_por_tipo: &BTreeMap<String, BTreeMap<String, Vec<String>>>,
    ancestros: &BTreeMap<String, BTreeSet<String>>,
    r_id: &str,
    c_owner: &str,
    c_name: &str,
) -> BTreeSet<String> {
    let mut candidatos: BTreeSet<String> = BTreeSet::new();
    for a_id in ancestros_consulta(ancestros, graph, r_id).iter() {
        let en_camino = a_id.as_str() == c_owner
            || ancestros_consulta(ancestros, graph, a_id.as_str()).contains(c_owner);
        if en_camino {
            if let Some(ids_a) = metodos_por_tipo.get(a_id.as_str()).and_then(|m| m.get(c_name)) {
                candidatos.extend(ids_a.iter().cloned());
            }
        }
    }
    candidatos
}

/// T-RUST-19GY devolución 3: los pares (dueño, método) de la cadena
/// del destino cuyo método nunca corre sobre una instancia del
/// destino: hay un definidor más derivado que la dueña (en la
/// propia cadena) que redefine el método sin que la cadena de
/// llamadas a la versión superior llegue hasta la dueña. Si no se
/// puede saber, el par no se corta y la llamada se mantiene.
/// `metodos_por_tipo` liga cada tipo con sus métodos directos por
/// nombre (contención o `dueno` resuelto a id).
fn calcular_contenedores_cortados(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
    metodos_por_tipo: &BTreeMap<String, BTreeMap<String, Vec<String>>>,
    ancestros: &BTreeMap<String, BTreeSet<String>>,
    cadena: &BTreeSet<String>,
    leer_linea: Option<&dyn Fn(&str, u32) -> String>,
) -> BTreeSet<(String, String)> {
    let mut cortados: BTreeSet<(String, String)> = BTreeSet::new();
    for c_owner in cadena {
        let Some(metodos_c) = metodos_por_tipo.get(c_owner) else { continue };
        for c_name in metodos_c.keys() {
            let mut definidores: Vec<(String, Vec<String>)> = Vec::new();
            for r_id in cadena {
                if r_id == c_owner {
                    continue;
                }
                if !ancestros_consulta(ancestros, graph, r_id).contains(c_owner) {
                    continue;
                }
                if let Some(ids) = metodos_por_tipo.get(r_id).and_then(|m| m.get(c_name)) {
                    definidores.push((r_id.clone(), ids.clone()));
                }
            }
            if definidores.is_empty() {
                continue;
            }
            // Devolución 4: se corta solo si algún definidor
            // afirma que no llama (`Some(false)`); si en alguno no
            // se puede saber (`None`, falta la fila y el cuerpo no
            // se pudo leer), el par no se corta.
            let algun_no_llama = definidores.iter().any(|(r_id, ids)| {
                let candidatos =
                    candidatos_de_definidor(graph, metodos_por_tipo, ancestros, r_id, c_owner, c_name);
                if candidatos.is_empty() {
                    // Sin versión superior que llamar: no llama.
                    return true;
                }
                let mut desconocido = false;
                let llama = ids.iter().any(|id| {
                    match llama_version_superior(
                        graph,
                        idx,
                        leer_linea,
                        id,
                        c_name,
                        &candidatos,
                        metodos_por_tipo,
                        r_id,
                        1,
                    ) {
                        Some(true) => true,
                        Some(false) => false,
                        None => {
                            desconocido = true;
                            false
                        }
                    }
                });
                !llama && !desconocido
            });
            if algun_no_llama {
                cortados.insert((c_owner.clone(), c_name.clone()));
            }
        }
    }
    cortados
}

/// T-RUST-19GY: un método base ya localizado (interno, no se serializa).
struct MetodoBase {
    id: String,
    dueno: Option<String>,
    dueno_nombre: String,
    escrito: String,
    file: String,
    line: u32,
}

/// T-RUST-19GY: qué bases redefine un destino y con qué tipos puede
/// relacionarse un receptor para que la llamada sí pueda llegarle.
/// Devolución 3: `cadena` es la clase del destino y sus antepasados
/// en `bases_directas` (en Rust, el tipo de la `impl` y el trait con
/// sus supertraits), y `contenedores_cortados` los pares
/// (dueño, método) cuyo método nunca corre sobre el destino porque
/// un definidor anterior en esa cadena lo redefine sin llamar a la
/// versión superior.
struct BasesDeDestino {
    metodos: Vec<MetodoBase>,
    relacionados: BTreeSet<String>,
    nombres_relacionados: BTreeSet<String>,
    cadena: BTreeSet<String>,
    contenedores_cortados: BTreeSet<(String, String)>,
}

/// T-RUST-19GY: los métodos llamados `escrito` del tipo `tipo_id`
/// (por contención, siempre por id; en Rust también por el dueño que
/// el extractor calculó, `aceptar_dueno`, resuelto a id en
/// `dueno_llega_a_id` — nunca por el nombre pelado a secas).
fn metodos_del_tipo<'g>(
    graph: &Graph,
    por_archivo: &BTreeMap<&'g str, Vec<&'g crate::graph::Symbol>>,
    por_nombre: &BTreeMap<String, Vec<&'g crate::graph::Symbol>>,
    tipos: &[&'g crate::graph::Symbol],
    tipo_id: &str,
    tipo_nombre: &str,
    escrito: &str,
    excluir: &str,
    aceptar_dueno: bool,
) -> Vec<MetodoBase> {
    let mut out = Vec::new();
    for m in por_nombre.get(escrito).into_iter().flatten() {
        if m.id == excluir {
            continue;
        }
        let por_contencion =
            dueno_inmediato(por_archivo, m).is_some_and(|c| c.id == tipo_id);
        let por_dueno =
            aceptar_dueno && dueno_llega_a_id(graph, tipos, m, tipo_id, tipo_nombre);
        if por_contencion || por_dueno {
            out.push(MetodoBase {
                id: m.id.clone(),
                dueno: Some(tipo_id.to_owned()),
                dueno_nombre: tipo_nombre.to_owned(),
                escrito: ultimo_segmento(&m.name),
                file: m.file.clone(),
                line: m.line,
            });
        }
    }
    out
}

/// T-RUST-19GY devolución 5: los antepasados de un tipo ya calculados
/// una vez por tipo de la cadena (antes se recalculaban dentro de los
/// tres bucles de cortes y candidatos). Si un tipo no está en el mapa
/// se calcula en el momento, para no cambiar ninguna respuesta.
fn ancestros_consulta<'a>(
    ancestros: &'a BTreeMap<String, BTreeSet<String>>,
    graph: &Graph,
    id: &str,
) -> std::borrow::Cow<'a, BTreeSet<String>> {
    match ancestros.get(id) {
        Some(s) => std::borrow::Cow::Borrowed(s),
        None => std::borrow::Cow::Owned(ancestros_tipo(graph, id)),
    }
}

/// T-RUST-19GY devolución 5: igual que [`ancestros_consulta`] pero
/// guardando el resultado en el mapa, para calcularlo una sola vez.
fn ancestros_guardados(
    ancestros: &mut BTreeMap<String, BTreeSet<String>>,
    graph: &Graph,
    id: &str,
) -> BTreeSet<String> {
    if let Some(s) = ancestros.get(id) {
        return s.clone();
    }
    let s = ancestros_tipo(graph, id);
    ancestros.insert(id.to_owned(), s.clone());
    s
}

/// T-RUST-19GY devolución 5: la cadena de un destino y los datos que
/// la vista necesita para llenarla, con un solo criterio (antes
/// `cadena_del_destino` repetía el de `bases_de_destinos` y ambos
/// podían divergir). `contencion` es la clase que contiene al
/// destino y sus antepasados, en ese orden; `dueno_impl` y
/// `traits_rust` son el tipo y los traits de un método de `impl`
/// en Rust, ya resueltos por id.
#[derive(Default)]
struct DatosCadena {
    cadena: BTreeSet<String>,
    contencion: Vec<String>,
    dueno_impl: Option<(String, String)>,
    traits_rust: BTreeSet<String>,
}

/// T-RUST-19GY devolución 5: lo que la carga de sitios y la vista
/// comparten por consulta: la cadena de cada destino, los métodos
/// directos solo de los tipos de esas cadenas (con sus antepasados)
/// y los antepasados calculados una vez por tipo. Si ninguna cadena
/// pasa de un tipo no hay nada que cortar ni cargar, y no se arman
/// los métodos de todo el proyecto como antes.
struct CadenaYMetodos<'g> {
    destinos: BTreeMap<String, DatosCadena>,
    ancestros: BTreeMap<String, BTreeSet<String>>,
    metodos_por_tipo: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    por_archivo: BTreeMap<&'g str, Vec<&'g crate::graph::Symbol>>,
    tipos: Vec<&'g crate::graph::Symbol>,
}

fn cadena_y_metodos<'g>(
    graph: &'g Graph,
    idx: &crate::graph::SymbolIndex<'g>,
    ids: &BTreeSet<String>,
) -> CadenaYMetodos<'g> {
    let vacio = CadenaYMetodos {
        destinos: BTreeMap::new(),
        ancestros: BTreeMap::new(),
        metodos_por_tipo: BTreeMap::new(),
        por_archivo: BTreeMap::new(),
        tipos: Vec::new(),
    };
    let destinos_simb: Vec<(&String, &crate::graph::Symbol)> = ids
        .iter()
        .filter_map(|id| idx.get(id.as_str()).map(|s| (id, s)))
        .collect();
    if destinos_simb.is_empty() {
        return vacio;
    }
    // La lista global de tipos solo hace falta con destinos Rust
    // (homónimos) o para resolver dueños al armar los métodos.
    let mut tipos: Vec<&crate::graph::Symbol> = Vec::new();
    let mut tipos_listos = false;
    if destinos_simb.iter().any(|(_, s)| s.file.ends_with(".rs")) {
        tipos = graph.symbols.iter().filter(|s| es_tipo_en_vistas(s)).collect();
        tipos_listos = true;
    }
    // Dueño inmediato solo en los archivos de los destinos.
    let archivos_destino: BTreeSet<&str> =
        destinos_simb.iter().map(|(_, s)| s.file.as_str()).collect();
    let mut por_archivo_destino: BTreeMap<&str, Vec<&crate::graph::Symbol>> = BTreeMap::new();
    for s in &graph.symbols {
        if archivos_destino.contains(s.file.as_str()) {
            por_archivo_destino.entry(s.file.as_str()).or_default().push(s);
        }
    }
    let mut ancestros: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut destinos: BTreeMap<String, DatosCadena> = BTreeMap::new();
    for (id, t) in &destinos_simb {
        let mut datos = DatosCadena::default();
        // Devolución 3: en Go no hay cadena (una estructura incrustada
        // ejecuta siempre el método del tipo incrustado).
        if !t.file.ends_with(".go") {
            // Python/TypeScript (y un método de trait en Rust): el tipo
            // que contiene al destino y sus antepasados transitivos.
            if let Some(owner) = dueno_inmediato(&por_archivo_destino, t) {
                let anc = ancestros_guardados(&mut ancestros, graph, &owner.id);
                datos.contencion.push(owner.id.clone());
                datos.contencion.extend(anc);
                datos.cadena.extend(datos.contencion.iter().cloned());
            }
            // Rust: un método de `impl Trait for Tipo`. El tipo dueño
            // (por `dueno`, solo si su nombre es único) encabeza la
            // cadena; el trait sale de `impl_traits` solo si es un
            // único candidato (por las bases directas del dueño o por
            // nombre único en el proyecto), con sus supertraits.
            if t.file.ends_with(".rs") {
                let traits: Vec<String> = graph
                    .impl_traits
                    .get(t.id.as_str())
                    .cloned()
                    .unwrap_or_default();
                if let Some(d) = graph.dueno.get(t.id.as_str()).cloned() {
                    let nombre_tipo = ultimo_segmento(&d);
                    if let Some(owner) = tipo_unico_por_nombre(&tipos, &nombre_tipo) {
                        datos.dueno_impl = Some((owner.id.clone(), nombre_tipo));
                        datos.cadena.insert(owner.id.clone());
                        let nombres_impl: BTreeSet<String> =
                            traits.iter().map(|n| ultimo_segmento(n)).collect();
                        let candidatos: Vec<&String> = graph
                            .bases_directas
                            .get(&owner.id)
                            .into_iter()
                            .flatten()
                            .filter(|b| {
                                idx.get(b.as_str()).is_some_and(|s| {
                                    nombres_impl.contains(&ultimo_segmento(&s.name))
                                })
                            })
                            .collect();
                        if candidatos.len() == 1 {
                            datos.traits_rust.insert(candidatos[0].clone());
                        }
                    }
                }
                for nombre_trait in &traits {
                    let buscado = ultimo_segmento(nombre_trait);
                    if let Some(tipo) = tipo_unico_por_nombre(&tipos, &buscado) {
                        datos.traits_rust.insert(tipo.id.clone());
                    }
                }
                let traits_ids: Vec<String> = datos.traits_rust.iter().cloned().collect();
                for trait_id in traits_ids {
                    datos.cadena.insert(trait_id.clone());
                    let anc = ancestros_guardados(&mut ancestros, graph, &trait_id);
                    datos.cadena.extend(anc);
                }
            }
        }
        destinos.insert((*id).clone(), datos);
    }
    // Tipos que pueden aparecer al cortar: la cadena y los antepasados
    // de cada tipo de la cadena, calculados una vez por tipo.
    let tipos_cadena: BTreeSet<String> = destinos
        .values()
        .flat_map(|d| d.cadena.iter().cloned())
        .collect();
    let mut relevantes: BTreeSet<String> = tipos_cadena.clone();
    for tipo_id in &tipos_cadena {
        let anc = ancestros_guardados(&mut ancestros, graph, tipo_id);
        relevantes.extend(anc);
    }
    let hay_corte = destinos.values().any(|d| d.cadena.len() > 1);
    if hay_corte {
        for tipo_id in &relevantes {
            let _ = ancestros_guardados(&mut ancestros, graph, tipo_id);
        }
        if !tipos_listos {
            tipos = graph.symbols.iter().filter(|s| es_tipo_en_vistas(s)).collect();
        }
    }
    // Métodos base que la vista puede buscar (contención con bases o
    // trait de Rust): hacen falta los archivos de esos tipos.
    let potencial_metodos = destinos
        .values()
        .any(|d| d.contencion.len() > 1 || !d.traits_rust.is_empty());
    let mut por_archivo: BTreeMap<&str, Vec<&crate::graph::Symbol>> = BTreeMap::new();
    let mut metodos_por_tipo: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    if hay_corte || potencial_metodos {
        let mut archivos: BTreeSet<&str> = BTreeSet::new();
        let mut nombres_relevantes: BTreeSet<String> = BTreeSet::new();
        for tipo_id in &relevantes {
            if let Some(s) = idx.get(tipo_id.as_str()) {
                archivos.insert(s.file.as_str());
                nombres_relevantes.insert(ultimo_segmento(&s.name));
            }
        }
        if hay_corte {
            // En Rust (y Go) un método de la cadena puede vivir en otro
            // archivo: su dueño escrito lo delata. Esos archivos también
            // entran, y ningún otro.
            for (metodo_id, dueno) in &graph.dueno {
                if !nombres_relevantes.contains(&ultimo_segmento(dueno)) {
                    continue;
                }
                if let Some(s) = idx.get(metodo_id.as_str()) {
                    if matches!(s.kind.as_str(), "function" | "method") {
                        archivos.insert(s.file.as_str());
                    }
                }
            }
        }
        for s in &graph.symbols {
            if archivos.contains(s.file.as_str()) {
                por_archivo.entry(s.file.as_str()).or_default().push(s);
            }
        }
        if hay_corte {
            // Mismo criterio de dueño que antes (`dueno_id_de`), pero
            // solo sobre los archivos de arriba: un método cuyo dueño
            // es un tipo relevante está en el archivo de ese tipo (por
            // contención) o su `dueno` nombra a ese tipo.
            let mut acumulado: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
            for s in &graph.symbols {
                if !archivos.contains(s.file.as_str())
                    || !matches!(s.kind.as_str(), "function" | "method")
                {
                    continue;
                }
                if let Some(owner_id) = dueno_id_de(graph, &por_archivo, &tipos, s) {
                    if relevantes.contains(&owner_id) {
                        acumulado
                            .entry((owner_id, ultimo_segmento(&s.name)))
                            .or_default()
                            .insert(s.id.clone());
                    }
                }
            }
            for ((owner, nombre), metodos) in acumulado {
                metodos_por_tipo
                    .entry(owner)
                    .or_default()
                    .insert(nombre, metodos.into_iter().collect());
            }
        }
    }
    CadenaYMetodos {
        destinos,
        ancestros,
        metodos_por_tipo,
        por_archivo,
        tipos,
    }
}

/// T-RUST-19GY devolución 4: los destinos cuyas filas de
/// `call_sites` debe cargar el índice además de las de los propios
/// destinos: las versiones superiores (`candidatos`) de los métodos
/// contenedores de la cadena de cada destino en `ids`. Sin esas
/// filas, `llama_version_superior` no veía un `super().m()` ya
/// guardado en disco (su destino es la versión superior, no el
/// destino consultado) y cortaba la llamada. Solo se nombran los
/// ids: el subconjunto se sigue decodificando sin traer el archivo
/// entero de sitios.
pub fn candidatos_contenedores(graph: &Graph, ids: &BTreeSet<String>) -> BTreeSet<String> {
    let idx = graph.index();
    let datos = cadena_y_metodos(graph, &idx, ids);
    let mut out: BTreeSet<String> = BTreeSet::new();
    // Devolución 5: con cadenas de un solo tipo no hay contenedores
    // que cortar y `cadena_y_metodos` ni siquiera armó los métodos.
    if datos.metodos_por_tipo.is_empty() {
        return out;
    }
    for det in datos.destinos.values() {
        // Devolución 6, forma 3: en caliente también hacen falta
        // las filas que llegan a los métodos propios de cada tipo
        // de la cadena (el `self.x()` del definidor llega a un
        // método que no es el destino, su base ni un candidato);
        // sin ellas la forma 3 solo se vería en frío. Siguen siendo
        // solo los tipos de la cadena, ya armados arriba.
        for tipo_id in &det.cadena {
            if let Some(metodos) = datos.metodos_por_tipo.get(tipo_id) {
                for ids in metodos.values() {
                    out.extend(ids.iter().cloned());
                }
            }
        }
        for c_owner in &det.cadena {
            let Some(metodos_c) = datos.metodos_por_tipo.get(c_owner) else { continue };
            for c_name in metodos_c.keys() {
                for r_id in &det.cadena {
                    if r_id == c_owner
                        || !ancestros_consulta(&datos.ancestros, graph, r_id).contains(c_owner)
                    {
                        continue;
                    }
                    if datos
                        .metodos_por_tipo
                        .get(r_id)
                        .and_then(|m| m.get(c_name))
                        .is_none()
                    {
                        continue;
                    }
                    out.extend(candidatos_de_definidor(
                        graph,
                        &datos.metodos_por_tipo,
                        &datos.ancestros,
                        r_id,
                        c_owner,
                        c_name,
                    ));
                }
            }
        }
    }
    out
}

/// T-RUST-19GY devolución 1: las bases (directas e indirectas del
/// proyecto) que redefine cada destino, desde el grafo ya leído. La
/// herencia sale solo de `bases_directas` (la cabecera declarada,
/// publicada por el grafo y el blob v13): Python/TypeScript por
/// contención clase→método, Rust por el trait de cada
/// `impl Trait for Tipo` (que en `bases_directas` del tipo es su base
/// directa). Nunca de una arista de mención. Devolución 3: en Go no
/// se afirma nada (una estructura incrustada ejecuta siempre el
/// método del tipo incrustado) y la respuesta vuelve a ser la de
/// antes de este ticket, byte por byte.
fn bases_de_destinos(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
    ids: &BTreeSet<String>,
    leer_linea: Option<&dyn Fn(&str, u32) -> String>,
) -> BTreeMap<String, BasesDeDestino> {
    // Devolución 5: la cadena y los métodos de la cadena salen de la
    // misma función que usa la carga de sitios; aquí solo se rellenan
    // los relacionados y los métodos base de cada destino.
    let datos = cadena_y_metodos(graph, idx, ids);
    // Métodos por nombre solo para los nombres buscados, y solo si hay
    // bases que buscar (contención con antepasados o trait de Rust).
    let potencial_metodos = datos
        .destinos
        .values()
        .any(|d| d.contencion.len() > 1 || !d.traits_rust.is_empty());
    let mut por_nombre: BTreeMap<String, Vec<&crate::graph::Symbol>> = BTreeMap::new();
    if potencial_metodos {
        let escritos: BTreeSet<String> = ids
            .iter()
            .filter_map(|id| idx.get(id.as_str()))
            .map(|s| ultimo_segmento(&s.name))
            .collect();
        for s in &graph.symbols {
            if matches!(s.kind.as_str(), "function" | "method") {
                let nombre = ultimo_segmento(&s.name);
                if escritos.contains(&nombre) {
                    por_nombre.entry(nombre).or_default().push(s);
                }
            }
        }
    }
    // Inversa de `bases_directas` (solo ese dato), para los
    // descendientes. Solo hace falta si un destino con contención
    // puede tener métodos base (sus relacionados sí se miran entonces).
    let necesita_hijos = datos.destinos.values().any(|d| {
        !d.contencion.is_empty() && (d.contencion.len() > 1 || !d.traits_rust.is_empty())
    });
    let mut hijos: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    if necesita_hijos {
        for (src, dests) in &graph.bases_directas {
            if idx.get(src.as_str()).is_some_and(es_tipo_en_vistas) {
                for d in dests {
                    if idx.get(d.as_str()).is_some_and(es_tipo_en_vistas) {
                        hijos.entry(d.as_str()).or_default().push(src.as_str());
                    }
                }
            }
        }
    }
    let mut out: BTreeMap<String, BasesDeDestino> = BTreeMap::new();
    for id in ids {
        let Some(t) = idx.get(id.as_str()) else { continue };
        let escrito = ultimo_segmento(&t.name);
        let mut info = BasesDeDestino {
            metodos: Vec::new(),
            relacionados: BTreeSet::new(),
            nombres_relacionados: BTreeSet::new(),
            cadena: BTreeSet::new(),
            contenedores_cortados: BTreeSet::new(),
        };
        // Devolución 3: en Go una estructura incrustada no despacha
        // a quien la contiene; sin `reached_via` la respuesta queda
        // byte por byte como antes de este ticket.
        if t.file.ends_with(".go") {
            out.insert(id.clone(), info);
            continue;
        }
        let agrega = |metodos: Vec<MetodoBase>, info: &mut BasesDeDestino| {
            for m in metodos {
                if !info.metodos.iter().any(|previo| previo.id == m.id) {
                    info.metodos.push(m);
                }
            }
        };
        // Los relacionados de una cadena de tipos, con su nombre pelado;
        // `en_cadena` suma además la cadena que manda en los cortes.
        let agrega_tipos =
            |info: &mut BasesDeDestino, tipo_ids: &[String], en_cadena: bool| {
                for tipo_id in tipo_ids {
                    info.relacionados.insert(tipo_id.clone());
                    if en_cadena {
                        info.cadena.insert(tipo_id.clone());
                    }
                    if let Some(s) = idx.get(tipo_id.as_str()) {
                        info.nombres_relacionados.insert(ultimo_segmento(&s.name));
                    }
                }
            };
        let agrega_metodos_de =
            |info: &mut BasesDeDestino, tipo_ids: &[String], aceptar_dueno: bool| {
                for tipo_id in tipo_ids {
                    let Some(s) = idx.get(tipo_id.as_str()) else { continue };
                    let nombre = ultimo_segmento(&s.name);
                    let metodos = metodos_del_tipo(
                        graph,
                        &datos.por_archivo,
                        &por_nombre,
                        &datos.tipos,
                        tipo_id,
                        &nombre,
                        &escrito,
                        id.as_str(),
                        aceptar_dueno,
                    );
                    agrega(metodos, info);
                }
            };
        if let Some(det) = datos.destinos.get(id.as_str()) {
            // Python/TypeScript (y un método de trait en Rust): el tipo
            // que contiene al destino y sus bases transitivas.
            if !det.contencion.is_empty() {
                let owner_id = det.contencion[0].clone();
                // Descendientes: una instancia de una subclase del
                // destino sí corre esta redefinición.
                let mut pila: Vec<String> = vec![owner_id.clone()];
                let mut descendientes: BTreeSet<String> = BTreeSet::new();
                while let Some(actual) = pila.pop() {
                    for h in hijos.get(actual.as_str()).into_iter().flatten() {
                        if descendientes.insert((*h).to_owned()) {
                            pila.push((*h).to_owned());
                        }
                    }
                }
                // Devolución 3: la cadena del destino (su clase y sus
                // antepasados, sin descendientes) manda en los cortes.
                agrega_tipos(&mut info, &det.contencion, true);
                let descendientes: Vec<String> = descendientes.into_iter().collect();
                agrega_tipos(&mut info, &descendientes, false);
                agrega_metodos_de(&mut info, &det.contencion[1..], false);
            }
            // Rust: un método de `impl Trait for Tipo`. El trait y sus
            // supertraits ya vienen resueltos en `det`; el método del
            // trait se busca por contención o por `dueno` resuelto a id.
            if t.file.ends_with(".rs") {
                if let Some((owner_id, nombre_tipo)) = &det.dueno_impl {
                    info.relacionados.insert(owner_id.clone());
                    // Devolución 3: el tipo de la `impl` encabeza la
                    // cadena del destino en Rust.
                    info.cadena.insert(owner_id.clone());
                    info.nombres_relacionados.insert(nombre_tipo.clone());
                }
                for trait_id in &det.traits_rust {
                    let mut cadena_trait: Vec<String> = vec![trait_id.clone()];
                    cadena_trait.extend(
                        ancestros_consulta(&datos.ancestros, graph, trait_id)
                            .iter()
                            .cloned(),
                    );
                    // Devolución 3: el trait y sus supertraits siguen
                    // en la cadena del destino.
                    agrega_tipos(&mut info, &cadena_trait, true);
                    agrega_metodos_de(&mut info, &cadena_trait, true);
                }
            }
            // Devolución 3: los contenedores cortados de este destino,
            // de su cadena ya llenada y los métodos directos por tipo.
            // Devolución 5: con un solo tipo en la cadena no hay nadie
            // que redefina el contenedor; no hay nada que cortar.
            if det.cadena.len() > 1 {
                info.contenedores_cortados = calcular_contenedores_cortados(
                    graph,
                    idx,
                    &datos.metodos_por_tipo,
                    &datos.ancestros,
                    &det.cadena,
                    leer_linea,
                );
            }
        }
        info.metodos
            .sort_by(|a, b| a.dueno_nombre.cmp(&b.dueno_nombre).then_with(|| a.id.cmp(&b.id)));
        out.insert(id.clone(), info);
    }
    out
}

/// ¿La prueba marca que el receptor escrito es la palabra clave
/// `super` de TS/JS? (T-RUST-19GZ paso 3)
fn es_super_escrito(prueba: &str) -> bool {
    prueba.split('|').any(|seg| seg == "#super")
}

/// T-RUST-19GY: va justo a la base, no despacha a la redefinición:
/// una llamada `super().m()` (Python: la prueba `sup|` que el grafo
/// grabó), `super.m()` (TypeScript: la marca `#super` que el grafo
/// graba desde el receptor escrito `super` del lector, T-RUST-19GZ
/// paso 3; sin ella, la línea real grabada trae la forma escrita),
/// o la ruta de vuelta en `why` cuando la prueba habla.
///
/// Devolución 6: el texto se mira por el receptor de la llamada a
/// este método, no por la línea entera: un comentario final
/// (`return b.m()  # super().m()`) no vuelve super a la llamada
/// normal que lo precede. Se recorta primero el comentario de fin
/// de línea (fuera de comillas) y después solo cuenta un `.m` cuyo
/// receptor inmediato es `super` (`super.m` en TypeScript) o
/// `super(...)` (en Python, con o sin argumentos).
fn es_super_en_via(
    graph: &Graph,
    uso: &SymbolUse,
    origen: Option<&str>,
    base_id: &str,
    metodo: &str,
) -> bool {
    if let Some(o) = origen {
        if let Some(sitio) = sitio_de_uso(graph, o, base_id, uso.line) {
            if sitio
                .proof
                .as_deref()
                .is_some_and(|p| p.starts_with("sup|") || es_super_escrito(p))
            {
                return true;
            }
        }
    }
    if uso.why.starts_with("super(") {
        return true;
    }
    let texto = uso.text.trim();
    // Parte de código antes del comentario final de la línea.
    let mut fin = texto.len();
    let mut comilla: Option<char> = None;
    let mut escapar = false;
    for (i, c) in texto.char_indices() {
        if escapar {
            escapar = false;
            continue;
        }
        match comilla {
            Some(_) if c == '\\' => escapar = true,
            Some(q) if c == q => comilla = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => comilla = Some(c),
            None if c == '#' => {
                fin = i;
                break;
            }
            None if c == '/' && texto[i + 1..].starts_with('/') => {
                fin = i;
                break;
            }
            None => {}
        }
    }
    let codigo = &texto[..fin];
    let aguja = format!(".{metodo}");
    // El receptor es `super` como token completo: el carácter
    // anterior no es de identificador ni un punto.
    let es_super_token = |cabeza: &str| -> bool {
        let Some(cabeza) = cabeza.strip_suffix("super") else {
            return false;
        };
        !cabeza
            .chars()
            .last()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
    };
    codigo.match_indices(&aguja).any(|(i, _)| {
        let tras = &codigo[i + aguja.len()..];
        if tras
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
        {
            return false;
        }
        let antes = codigo[..i].trim_end();
        if es_super_token(antes) {
            return true;
        }
        if !antes.ends_with(')') {
            return false;
        }
        // El `(` que abre el paréntesis final del receptor, contando
        // hacia atrás: en `super(...)` la cabeza es `super`.
        let mut profundidad = 0i32;
        let mut apertura = None;
        for (j, ch) in antes.char_indices().rev() {
            match ch {
                ')' => profundidad += 1,
                '(' => {
                    profundidad -= 1;
                    if profundidad == 0 {
                        apertura = Some(j);
                        break;
                    }
                }
                _ => {}
            }
        }
        apertura.is_some_and(|j| es_super_token(antes[..j].trim_end()))
    })
}

/// T-RUST-19GY: el receptor de esta llamada ya se resolvió a un
/// tipo concreto del proyecto que no puede ser el destino (ni su
/// base, ni una subclase suya): la llamada no llega a la
/// redefinición buscada. Sin sitio grabado, sin tipo de receptor o
/// con un tipo fuera del proyecto no se excluye nada: no hay con
/// qué afirmar la otra clase. Una ruta `<Tipo as Trait>::m`
/// calificada a otro tipo tampoco llega (la del propio destino
/// sería uso firme directo, no de la base). Una construcción exacta
/// de la base (devolución 2) tampoco llega: el objeto es la base.
#[allow(clippy::too_many_arguments)]
fn receptor_puede_llegar(
    graph: &Graph,
    tipos_por_nombre: &BTreeMap<String, Vec<&crate::graph::Symbol>>,
    origen: Option<&str>,
    base_id: &str,
    linea: u32,
    relacionados: &BTreeSet<String>,
    nombres_relacionados: &BTreeSet<String>,
) -> bool {
    let Some(o) = origen else { return false };
    let Some(sitio) = sitio_de_uso(graph, o, base_id, linea) else {
        return true;
    };
    if sitio.resolution == "trait" {
        return true;
    }
    // T-RUST-19GY devolución 2: el objeto salió solo de construcciones
    // escritas de esta misma clase (`x = Base()`); nunca corre la
    // redefinición de una subclase.
    if sitio.exact_construction {
        return false;
    }
    if let Some(prueba) = sitio.proof.as_deref() {
        // T-RUST-19GY: `Base.m(...)` escrita con la clase — va justo
        // a ese método, no despacha a la redefinición de una
        // subclase (en Python es la llamada sin ligar; el grafo la
        // marca `cls|`).
        if prueba.starts_with("cls|") {
            return false;
        }
        if let Some(resto) = prueba.strip_prefix("path|") {
            if let Some((cabeza, _)) = resto.split_once(" as ") {
                let tipo = ultimo_segmento(cabeza.trim_start_matches('<').trim());
                return nombres_relacionados.contains(&tipo);
            }
            return true;
        }
    }
    let Some(rt) = sitio
        .receiver_type
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
    else {
        return true;
    };
    let mut limpio = rt;
    loop {
        let siguiente = limpio
            .trim_start_matches('&')
            .trim_start()
            .strip_prefix("dyn ")
            .or_else(|| limpio.trim_start_matches('&').trim_start().strip_prefix("impl "))
            .unwrap_or_else(|| limpio.trim_start_matches('&').trim_start());
        if siguiente == limpio {
            break;
        }
        limpio = siguiente;
    }
    let nombre = ultimo_segmento(limpio);
    if nombre.is_empty() || nombres_relacionados.contains(&nombre) {
        return true;
    }
    match tipos_por_nombre.get(&nombre) {
        None => true,
        Some(candidatos) => candidatos.iter().any(|c| relacionados.contains(&c.id)),
    }
}

/// One [`SymbolTarget`] per id in `ids` (T-RUST-19EV): state plus its own
/// uses, from the reverse index [`reverse_firm_uses`] /
/// [`reverse_ambiguous_uses_detalle`] — so the distinct files here count the
/// brief's `firm_users`, with the same product cut; same-file uses
/// ride along flagged `same_file`. T-RUST-19EY: indirect uses through
/// a module-level constant ride along in `uses` flagged with `via`;
/// they are exempt from the count (distinct files are tallied over
/// direct uses only) and a strong module reference carries the real
/// line where a constant of that file names the target, when the
/// graph recorded one. Ordering is external files first, then
/// same-file, each by file, line and symbol.
fn symbol_targets<F>(
    graph: &Graph,
    cfg: &ProjectConfig,
    levels: &BTreeMap<String, Vec<String>>,
    test_sym: &F,
    ids: &BTreeSet<String>,
    leer_linea: Option<&dyn Fn(&str, u32) -> String>,
) -> Vec<SymbolTarget>
where
    F: Fn(&str, u32, &str) -> bool,
{
    let idx = graph.index();
    // T-RUST-19GB: cuántas definiciones tiene cada nombre en el grafo,
    // para no afirmar "only definition" de un nombre con homónimos.
    // Solo los nombres pedidos, y solo si alguien va a citarlos.
    let mut nombres: BTreeMap<String, usize> = match leer_linea {
        Some(_) => ids.iter().filter_map(|id| Some((idx.get(id)?.name.clone(), 0))).collect(),
        None => BTreeMap::new(),
    };
    if !nombres.is_empty() {
        for s in &graph.symbols {
            if let Some(n) = nombres.get_mut(&s.name) {
                *n += 1;
            }
        }
    }
    let prueba = leer_linea.map(|leer| PruebaDeUso { leer, nombres: &nombres });
    // T-RUST-19GY: las bases que cada destino redefine, del grafo ya
    // leído; sus usos firmes se piden en el mismo índice inverso
    // que los del destino (la MISMA función, sin otro resolvedor).
    let bases = bases_de_destinos(graph, &idx, ids, leer_linea);
    let mut buscados: BTreeSet<String> = ids.clone();
    for info in bases.values() {
        for m in &info.metodos {
            buscados.insert(m.id.clone());
        }
    }
    let (firm, import_only) =
        reverse_firm_uses(graph, cfg, test_sym, Some(&buscados), prueba.as_ref());
    // T-RUST-19HC: con detalle (origen de cada fila) para apartar los
    // usos que llegan por una fábrica de varias clases; el resto sale
    // exactamente como antes.
    let ambiguous_det =
        reverse_ambiguous_uses_detalle(graph, cfg, test_sym, Some(ids), prueba.as_ref());
    // Devolución 5: esas tablas solo se usan para filtrar filas de un
    // método base; sin ninguna fila firme en ellos no se arman.
    let hay_que_filtrar = bases.values().any(|info| {
        info.metodos
            .iter()
            .any(|m| firm.get(&m.id).is_some_and(|filas| !filas.is_empty()))
    });
    let mut tipos_por_nombre: BTreeMap<String, Vec<&crate::graph::Symbol>> = BTreeMap::new();
    // Devolución 3: por archivo y tipos, para el dueño del método que
    // contiene una llamada sobre el propio objeto.
    let mut por_archivo_origen: BTreeMap<&str, Vec<&crate::graph::Symbol>> = BTreeMap::new();
    let mut tipos_origen: Vec<&crate::graph::Symbol> = Vec::new();
    if hay_que_filtrar {
        for s in &graph.symbols {
            por_archivo_origen.entry(s.file.as_str()).or_default().push(s);
            if es_tipo_en_vistas(s) {
                tipos_por_nombre.entry(ultimo_segmento(&s.name)).or_default().push(s);
                tipos_origen.push(s);
            }
        }
    }
    ids.iter()
        .filter_map(|id| {
            let s = idx.get(id)?;
            let part = |linked: bool| -> Vec<SymbolUse> {
                let is_link = |x: &&FirmUse| {
                    x.origin.as_ref().is_some_and(|src| only_a_link(graph, &idx, src, id))
                };
                let all = firm.get(id).into_iter().flatten();
                all.filter(|x| is_link(x) == linked).map(|x| x.u.clone()).collect()
            };
            let uses = part(false);
            // T-RUST-19HC: los usos ambiguos cuya llamada registrada
            // lleva la prueba `fab|<sid>` son llamadas a través de una
            // fábrica de varias clases: salen de `ambiguous_uses` y
            // van a `reached_via` (abajo), nunca a `uses`. Sin origen
            // o sin sitio registrado quedan ambiguos, como hoy.
            let mut ambiguous_uses: Vec<SymbolUse> = Vec::new();
            let mut fab_uses: BTreeMap<String, Vec<SymbolUse>> = BTreeMap::new();
            for fila in ambiguous_det.get(id).into_iter().flatten() {
                // El sitio registrado se busca por origen y destino
                // (no por la línea de la fila, que a veces es la de la
                // definición del llamante): si en esa línea hay
                // sitios, mandan los de la línea; si las fábricas de
                // los candidatos no coinciden en una sola, duda.
                let fab = fila.origen.as_deref().and_then(|o| {
                    let sitios = graph.call_sites.get(o)?;
                    let con_destino: Vec<&crate::graph::CallSite> = sitios
                        .iter()
                        .filter(|s| {
                            s.targets.iter().any(|t| t == id)
                                || s.weak_targets.iter().any(|t| t == id)
                        })
                        .collect();
                    if con_destino.is_empty() {
                        return None;
                    }
                    let en_linea: Vec<&&crate::graph::CallSite> = con_destino
                        .iter()
                        .filter(|s| s.line == fila.u.line)
                        .collect();
                    let base: Vec<&&crate::graph::CallSite> = if en_linea.is_empty() {
                        con_destino.iter().collect()
                    } else {
                        en_linea
                    };
                    let mut sids: Vec<String> = Vec::new();
                    let mut linea_sitio: Option<u32> = None;
                    for s in &base {
                        if let Some(p) = s.proof.as_deref() {
                            if let Some(sid) = p.strip_prefix("fab|") {
                                if idx.get(sid).is_some() {
                                    if !sids.iter().any(|x| x == sid) {
                                        sids.push(sid.to_owned());
                                    }
                                    if linea_sitio.is_none() {
                                        linea_sitio = Some(s.line);
                                    }
                                }
                            }
                        }
                    }
                    (sids.len() == 1)
                        .then(|| (sids.into_iter().next().unwrap(), linea_sitio.unwrap_or(fila.u.line)))
                });
                match fab {
                    Some((sid, linea_sitio))
                        if !fila.u.module_ref && fila.u.via.is_empty() =>
                    {
                        let mut uso = fila.u.clone();
                        uso.line = linea_sitio;
                        fab_uses.entry(sid).or_default().push(uso);
                    }
                    _ => ambiguous_uses.push(fila.u.clone()),
                }
            }
            // T-RUST-19EY: los usos con `via` se listan pero no suman:
            // `firm_users` sigue contando solo la evidencia firme
            // directa (aristas y referencias de módulo), como siempre.
            let firm_files: BTreeSet<&str> = uses
                .iter()
                .filter(|u| u.via.is_empty())
                .map(|u| u.file.as_str())
                .collect();
            let firm_prod: BTreeSet<&str> = uses
                .iter()
                .filter(|u| u.product && u.via.is_empty())
                .map(|u| u.file.as_str())
                .collect();
            // T-RUST-19GY: los usos firmes de cada método base que
            // pueden despachar aquí, con los filtros del ticket:
            // fuera los enlaces de contención y los sintéticos (el
            // tipo que mantiene vivo a su método no es una llamada),
            // los `super().m()`/`super.m()` y las rutas calificadas
            // a otro tipo (van justo a la base), los usos por
            // constante (nombran la función base exacta, como el
            // conteo ya los aparta) y los de receptor ya resuelto a
            // otra clase concreta que no puede llegar aquí, y (devolución
            // 3) las del propio objeto cuyo contenedor está cortado en
            // la cadena del destino. Una llamada a `B.m` en una cadena
            // A→B→C sale solo en la entrada de B: es el uso firme de B,
            // no de A.
            let mut reached_via: Vec<ReachedVia> = Vec::new();
            if let Some(info) = bases.get(id) {
                for mb in &info.metodos {
                    let Some(filas) = firm.get(&mb.id) else { continue };
                    let mut via_uses: Vec<SymbolUse> = Vec::new();
                    for x in filas {
                        if !x.u.via.is_empty() || x.u.module_ref {
                            continue;
                        }
                        let Some(origen) = x.origin.as_deref() else { continue };
                        if only_a_link(graph, &idx, origen, &mb.id) {
                            continue;
                        }
                        // La fila del propio tipo base (su clase
                        // contiene al método) no es una llamada,
                        // salvo que traiga un sitio de llamada real
                        // en su línea: en TypeScript el constructor
                        // no es símbolo y sus llamadas salen del
                        // símbolo de la clase (devolución 4).
                        let es_contenedor = mb.dueno.as_deref() == Some(origen)
                            || idx.get(origen).is_some_and(|o| {
                                es_tipo_en_vistas(o)
                                    && o.file == mb.file
                                    && o.line <= mb.line
                                    && o.end >= mb.line
                                    && o.end > 0
                            });
                        let llamada_real = sitio_de_uso(graph, origen, &mb.id, x.u.line)
                            .is_some_and(|s| s.strong && !s.not_call);
                        if es_contenedor && !llamada_real {
                            continue;
                        }
                        if es_super_en_via(graph, &x.u, Some(origen), &mb.id, &mb.escrito) {
                            continue;
                        }
                        if !receptor_puede_llegar(
                            graph,
                            &tipos_por_nombre,
                            Some(origen),
                            &mb.id,
                            x.u.line,
                            &info.relacionados,
                            &info.nombres_relacionados,
                        ) {
                            continue;
                        }
                        // Devolución 3: una llamada sobre el propio
                        // objeto (prueba con segmento `propio`) cuyo
                        // método contenedor está redefinido en la
                        // cadena del destino sin llegar a la versión
                        // de la dueña nunca corre sobre el destino.
                        // Sobre otro objeto la marca no viene y la
                        // llamada no cambia; sin dueño afirmable del
                        // contenedor tampoco se corta nada.
                        let es_propio = sitio_de_uso(graph, origen, &mb.id, x.u.line)
                            .and_then(|s| s.proof.as_deref())
                            .is_some_and(|p| p.split('|').any(|seg| seg == "propio"));
                        if es_propio {
                            if let Some(sym_origen) = idx.get(origen) {
                                if let Some(owner_id) = dueno_id_de(
                                    graph,
                                    &por_archivo_origen,
                                    &tipos_origen,
                                    sym_origen,
                                ) {
                                    let clave =
                                        (owner_id, ultimo_segmento(&sym_origen.name));
                                    if info.contenedores_cortados.contains(&clave) {
                                        continue;
                                    }
                                }
                            }
                        }
                        via_uses.push(x.u.clone());
                    }
                    if !via_uses.is_empty() {
                        let total = via_uses.len();
                        reached_via.push(ReachedVia {
                            symbol: mb.escrito.clone(),
                            owner: mb.dueno_nombre.clone(),
                            file: mb.file.clone(),
                            line: mb.line,
                            uses: via_uses,
                            total,
                            factory_return: false,
                        });
                    }
                }
            }
            // T-RUST-19HC: las entradas de fábrica, tras las de
            // herencia, agrupadas por el `sid` exacto de la función
            // que devuelve varias clases (nunca por nombre pelado).
            let mut por_archivo_fab: Option<BTreeMap<&str, Vec<&crate::graph::Symbol>>> =
                None;
            for (sidfab, usos_fab) in &fab_uses {
                let Some(m) = idx.get(sidfab.as_str()) else { continue };
                let total = usos_fab.len();
                // El dueño de una fábrica-método: el `dueno` publicado
                // si está (Rust/TS), o la clase que lo contiene
                // (Python no publica `dueno` de métodos).
                let owner = match graph.dueno.get(sidfab.as_str()) {
                    Some(o) => ultimo_segmento(o),
                    None => {
                        let por_archivo = por_archivo_fab.get_or_insert_with(|| {
                            let mut mapa: BTreeMap<&str, Vec<&crate::graph::Symbol>> =
                                BTreeMap::new();
                            for s in &graph.symbols {
                                mapa.entry(s.file.as_str()).or_default().push(s);
                            }
                            mapa
                        });
                        dueno_inmediato(por_archivo, m)
                            .map(|s| ultimo_segmento(&s.name))
                            .unwrap_or_default()
                    }
                };
                reached_via.push(ReachedVia {
                    symbol: ultimo_segmento(&m.name),
                    owner,
                    file: m.file.clone(),
                    line: m.line,
                    uses: usos_fab.clone(),
                    total,
                    factory_return: true,
                });
            }
            Some(SymbolTarget {
                symbol: s.name.clone(),
                file: s.file.clone(),
                line: s.line,
                end_line: s.end,
                state: symbol_state(levels, id),
                firm_users: firm_files.len(),
                firm_users_production: firm_prod.len(),
                uses,
                ambiguous_uses,
                reached_via,
                linked: part(true),
                import_only: import_only.get(id).cloned().unwrap_or_default(),
                name_mentions: None,
            })
        })
        .collect()
}

/// Direct-use tally of one symbol (T-RUST-19FI, since 0.7.0): the firm
/// evidence [`reverse_firm_uses`] lists, cut to direct symbol-to-symbol
/// uses — a module reference (an import or a re-export) and an indirect
/// `via` use never count as direct — plus the ambiguous uses
/// [`reverse_ambiguous_uses_detalle`] keeps apart. A use from the symbol itself
/// (recursion) is already gone from both reverse indexes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UseTally {
    /// Firm direct uses from product code.
    pub direct_product: usize,
    /// Firm direct uses whose origin is a test (decorator scope, a test
    /// name or file, or the `test` area).
    pub direct_test: usize,
    /// Ambiguous uses (weak edges and weak module references alike).
    pub ambiguous: usize,
    /// First firm indirect (`via`) use from product code, as
    /// `(file, line)`: proof the name is written somewhere, never a
    /// direct use.
    pub via_first: Option<(String, u32)>,
}

/// Tallies the direct uses of every id in `ids` in one pass over the
/// graph (T-RUST-19FI, since 0.7.0), counting over the same edges
/// `--orient` lists its firm and ambiguous uses from, plus the links it
/// tells apart as `linked` (they do keep the symbol alive) — no second
/// resolver, and no per-use listing built just to count it: the
/// module-reference trim (`sin_imports_uses`) is applied to the
/// ambiguous count, and a use from the symbol itself (recursion)
/// never counts. `test_sym` answers the decorator scope (`#[test]` /
/// `#[cfg(test)]`), as everywhere else; a test origin also matches by
/// name, file or area here, so a test living in a product file counts
/// as a test even when the caller only passes the decorator scope.
pub fn use_tally<F>(
    graph: &Graph,
    cfg: &ProjectConfig,
    test_sym: &F,
    ids: &BTreeSet<String>,
) -> BTreeMap<String, UseTally>
where
    F: Fn(&str, u32, &str) -> bool,
{
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Clase {
        Producto,
        Test,
        Otro,
    }
    let idx = graph.index();
    let mut clases: BTreeMap<&str, Clase> = BTreeMap::new();
    for s in &graph.symbols {
        let clase = if test_sym(&s.file, s.line, &s.name)
            || crate::signals::es_test(&s.name, &s.file)
            || cfg.area_of(&s.file) == "test"
        {
            Clase::Test
        } else if es_producto(cfg, s, test_sym) {
            Clase::Producto
        } else {
            Clase::Otro
        };
        clases.entry(s.id.as_str()).or_insert(clase);
    }
    let mut out: BTreeMap<String, UseTally> = BTreeMap::new();
    for id in ids {
        out.insert(id.clone(), UseTally::default());
    }
    let buscados: &BTreeSet<String> = ids;
    // Firm direct uses: strong symbol-to-symbol edges (a module
    // reference is an import/re-export, never a direct use).
    for (origin, destinations) in &graph.strong_edges {
        let Some(clase) = clases.get(origin.as_str()).copied() else {
            continue;
        };
        if clase == Clase::Otro {
            continue;
        }
        let mut vistos: Vec<&str> = Vec::new();
        for dest in destinations {
            if dest == origin
                || !buscados.contains(dest.as_str())
                || vistos.contains(&dest.as_str())
            {
                continue;
            }
            vistos.push(dest.as_str());
            let tally = out.get_mut(dest).expect("dest sondeado en ids");
            match clase {
                Clase::Producto => tally.direct_product += 1,
                Clase::Test => tally.direct_test += 1,
                Clase::Otro => {}
            }
        }
    }
    // Indirect firm uses through a module-level constant: proof the
    // name is written somewhere, never a direct use.
    for (dest, filas) in &graph.via_uses {
        let Some(tally) = out.get_mut(dest) else {
            continue;
        };
        for vu in filas {
            if !vu.origin.is_empty() && vu.origin == *dest {
                continue;
            }
            // T-RUST-19GO (2): la implementación no es prueba de
            // `--status` (la viveza no cambia).
            if tipo_de_impl(&vu.via).is_some() {
                continue;
            }
            // `ns:` no crea prueba de status.
            if vu.via.starts_with("ns:") {
                continue;
            }
            let producto = if !vu.origin.is_empty() {
                idx.get(vu.origin.as_str())
                    .map(|o| es_producto(cfg, o, test_sym))
                    .unwrap_or(false)
            } else {
                cfg.is_product(&vu.file)
            };
            if producto {
                let sitio = (vu.file.clone(), vu.line);
                if tally
                    .via_first
                    .as_ref()
                    .is_none_or(|previo| sitio < *previo)
                {
                    tally.via_first = Some(sitio);
                }
            }
        }
    }
    // Ambiguous uses: weak edges with no firm counterpart, trimmed of
    // the module references a named use already covers — the same
    // count `symbol_targets` lists apart.
    let mut nombrados: BTreeMap<&str, BTreeSet<(String, bool)>> = BTreeMap::new();
    for (origin, destinations) in &graph.edges {
        let Some(o) = idx.get(origin.as_str()) else {
            continue;
        };
        let producto = es_producto(cfg, o, test_sym);
        let mut vistos: Vec<&str> = Vec::new();
        for dest in destinations {
            if dest == origin
                || !buscados.contains(dest.as_str())
                || vistos.contains(&dest.as_str())
            {
                continue;
            }
            vistos.push(dest.as_str());
            if graph
                .strong_edges
                .get(origin)
                .is_some_and(|ds| ds.iter().any(|d| d == dest))
            {
                continue;
            }
            out.get_mut(dest).expect("dest sondeado en ids").ambiguous += 1;
            nombrados
                .entry(dest.as_str())
                .or_default()
                .insert((o.file.clone(), producto));
        }
    }
    for (origin, destinations) in &graph.module_refs {
        let producto = cfg.is_product(origin);
        let mut vistos: Vec<&str> = Vec::new();
        for dest in destinations {
            if !buscados.contains(dest.as_str()) || vistos.contains(&dest.as_str()) {
                continue;
            }
            vistos.push(dest.as_str());
            if graph
                .strong_module_refs
                .get(origin)
                .is_some_and(|ds| ds.iter().any(|d| d == dest))
            {
                continue;
            }
            if nombrados
                .get(dest.as_str())
                .is_some_and(|set| set.contains(&(origin.clone(), producto)))
            {
                continue;
            }
            out.get_mut(dest).expect("dest sondeado en ids").ambiguous += 1;
        }
    }
    out
}

/// A [`SymbolImpact`] candidate row before the one-row-per-file cut:
/// a reached symbol, a module-level use, or a use whose origin id the
/// graph does not carry as a symbol.
struct ImpactCand {
    file: String,
    line: u32,
    /// Real use site of the step, or 0 when the graph kept none
    /// (T-RUST-19FC); `line` above keeps its previous meaning.
    uses_line: u32,
    symbol: String,
    uses: String,
    uses_file: String,
    via: String,
    distance: usize,
    product: bool,
    module_ref: bool,
    module_end: bool,
}

impl ImpactCand {
    fn nuevo(fu: &FirmUse, usado: &crate::graph::Symbol, distance: usize) -> Self {
        let module_end = fu.origin.is_none();
        ImpactCand {
            file: fu.u.file.clone(),
            line: fu.u.line,
            uses_line: if fu.real_site { fu.u.line } else { 0 },
            symbol: if module_end { String::new() } else { fu.u.symbol.clone() },
            uses: usado.name.clone(),
            uses_file: usado.file.clone(),
            via: fu.u.via.clone(),
            distance,
            product: fu.u.product,
            module_ref: module_end || fu.u.module_ref,
            module_end,
        }
    }

    /// The best arrival first: product code, then the shortest path,
    /// then line and names in a fixed order.
    fn orden(&self, b: &Self) -> std::cmp::Ordering {
        b.product
            .cmp(&self.product)
            .then_with(|| self.distance.cmp(&b.distance))
            .then_with(|| self.line.cmp(&b.line))
            .then_with(|| self.symbol.cmp(&b.symbol))
            .then_with(|| self.uses_file.cmp(&b.uses_file))
            .then_with(|| self.uses.cmp(&b.uses))
            .then_with(|| self.via.cmp(&b.via))
            .then_with(|| self.module_ref.cmp(&b.module_ref))
    }
}

/// The candidate rows of every file reached from `tid` without crossing
/// a liveness link: the same walk as the full chain, minus those steps.
fn sin_enlaces_de_vida<F>(
    cfg: &ProjectConfig,
    test_sym: &F,
    idx: &crate::graph::SymbolIndex,
    firm: &BTreeMap<String, Vec<FirmUse>>,
    tid: &str,
) -> BTreeMap<String, Vec<ImpactCand>>
where
    F: Fn(&str, u32, &str) -> bool,
{
    let mut out: BTreeMap<String, Vec<ImpactCand>> = BTreeMap::new();
    let mut vistos: BTreeSet<&str> = BTreeSet::from([tid]);
    let mut cola = std::collections::VecDeque::from([(tid, 0)]);
    while let Some((cur, d)) = cola.pop_front() {
        let Some(sym) = idx.get(cur) else { continue };
        if cur != tid && es_prueba(cfg, test_sym, sym) {
            continue;
        }
        for fu in firm.get(cur).into_iter().flatten().filter(|fu| !fu.link) {
            if let Some(oid) = fu.origin.as_deref().filter(|o| idx.get(o).is_some()) {
                if !vistos.insert(oid) {
                    continue;
                }
                cola.push_back((oid, d + 1));
            }
            out.entry(fu.u.file.clone())
                .or_default()
                .push(ImpactCand::nuevo(fu, sym, d + 1));
        }
    }
    out
}

/// Files that import each file through a strong module reference to
/// some symbol defined in it (T-RUST-19EZ): who could reach a
/// module-terminated branch from the other side.
fn importadores_de_archivo(
    graph: &Graph,
    idx: &crate::graph::SymbolIndex,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (origin, destinations) in &graph.strong_module_refs {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for dest in destinations {
            if !seen.insert(dest.as_str()) {
                continue;
            }
            if let Some(s) = idx.get(dest.as_str()) {
                out.entry(s.file.clone())
                    .or_default()
                    .insert(origin.clone());
            }
        }
    }
    out
}

/// `true` for a symbol the chain must not continue through: one under
/// `#[test]`/`#[cfg(test)]`, or in a declared test area. Other
/// non-product symbols are listed apart but still traversed.
fn es_prueba<F>(cfg: &ProjectConfig, test_sym: &F, s: &crate::graph::Symbol) -> bool
where
    F: Fn(&str, u32, &str) -> bool,
{
    test_sym(&s.file, s.line, &s.name) || cfg.area_of(&s.file) == "test"
}

/// Counts one followed step in [`ImpactEvidence`] by the class the
/// graph distinguishes (T-RUST-19FC): `via` first, then a
/// module-level step, then a direct symbol-to-symbol use.
fn cuenta_paso(evidence: &mut ImpactEvidence, via: &str, module_level: bool) {
    if !via.is_empty() {
        evidence.via_steps += 1;
    } else if module_level {
        evidence.module_steps += 1;
    } else {
        evidence.direct_steps += 1;
    }
}

/// The ambiguous uses in files the chain does not list, one entry per
/// file, product files first ([`ImpactDoubts`]); `None` without any.
/// By default only the first [`MAX_IMPACT_AMBIGUOUS`] files ride
/// along and the rest is counted in `files_omitted`; with
/// `completa` (T-RUST-19GM, the asked-for full list) every file does.
fn dudas_fuera_de_la_lista(
    mut usos: Vec<UsoAmbiguo>,
    ya_listado: &dyn Fn(&str, bool) -> bool,
    completa: bool,
) -> Option<ImpactDoubts> {
    usos.retain(|x| !ya_listado(&x.u.file, x.u.product));
    let uses_total = usos.len();
    let mut por_archivo: BTreeMap<String, Vec<UsoAmbiguo>> = BTreeMap::new();
    for x in usos {
        por_archivo.entry(x.u.file.clone()).or_default().push(x);
    }
    let mut files: Vec<(bool, ImpactDoubt)> = por_archivo
        .into_iter()
        .filter_map(|(file, us)| {
            let uses = us.len();
            // The use to look at first: product code before the rest.
            let x = us.into_iter().min_by(|a, b| {
                b.u.product
                    .cmp(&a.u.product)
                    .then_with(|| a.u.line.cmp(&b.u.line))
                    .then_with(|| a.u.symbol.cmp(&b.u.symbol))
            })?;
            let duda = ImpactDoubt {
                file,
                line: x.u.line,
                symbol: x.u.symbol,
                uses,
                line_is_definition: x.linea_es_definicion,
                may_use: String::new(),
                origen_id: x.origen,
                destinos_ids: x.destinos_ids,
                linea_base: x.u.line,
                linea_base_es_definicion: x.linea_es_definicion,
            };
            Some((x.u.product, duda))
        })
        .collect();
    // Stable: files keep their order inside each group.
    files.sort_by_key(|(de_producto, _)| !de_producto);
    let files_total = files.len();
    let files: Vec<ImpactDoubt> = files
        .into_iter()
        .take(if completa { usize::MAX } else { MAX_IMPACT_AMBIGUOUS })
        .map(|(_, d)| d)
        .collect();
    let files_omitted = files_total - files.len();
    (files_total > 0).then_some(ImpactDoubts {
        uses_total,
        files_total,
        files,
        files_omitted,
    })
}

/// The impact chain of every symbol `target` resolves to
/// (T-RUST-19EZ, since 0.7.0): who reaches each symbol, directly or
/// indirectly, following exactly the firm uses of [`symbol_targets`]
/// (module-level constants included, flagged `via`). The reverse
/// index is built once and walked breadth-first per symbol, so the
/// row shown for a file is its shortest path to the target — from
/// product code when any reaches it, so an inline test never hides
/// the product code of its file — ties broken by the index order. A module-level use adds its file and
/// ends that branch; a test symbol is listed and not traversed;
/// ambiguous uses are named, never followed. A file or module
/// target is an error: the chain is per symbol.
pub fn impact<F>(
    graph: &Graph,
    cfg: &ProjectConfig,
    levels: &BTreeMap<String, Vec<String>>,
    test_sym: &F,
    target: &str,
) -> Result<Vec<SymbolImpact>, OrientError>
where
    F: Fn(&str, u32, &str) -> bool,
{
    impact_con_lineas(graph, cfg, levels, test_sym, &|_, _| String::new(), target, false)
}

/// [`impact`] with every doubtful file named (T-RUST-19GM): the
/// `ambiguous` list is not capped at [`MAX_IMPACT_AMBIGUOUS`]. The
/// caller asked for the whole list with `--full` / `full: true`.
pub fn impact_full<F>(
    graph: &Graph,
    cfg: &ProjectConfig,
    levels: &BTreeMap<String, Vec<String>>,
    test_sym: &F,
    target: &str,
) -> Result<Vec<SymbolImpact>, OrientError>
where
    F: Fn(&str, u32, &str) -> bool,
{
    impact_con_lineas(graph, cfg, levels, test_sym, &|_, _| String::new(), target, true)
}

/// [`impact`] with a proof-line reader (T-RUST-19FC, since 0.7.0):
/// `line_text(file, line)` returns the raw text of that line in
/// `file` (empty when unreadable or out of range); the view cuts it
/// to [`MAX_USES_TEXT`] characters. The caller owns the disk — and
/// reads each file once, however many rows it carries.
#[allow(clippy::too_many_arguments)]
pub fn impact_with_lines<F, G>(
    graph: &Graph,
    cfg: &ProjectConfig,
    levels: &BTreeMap<String, Vec<String>>,
    test_sym: &F,
    line_text: &G,
    target: &str,
) -> Result<Vec<SymbolImpact>, OrientError>
where
    F: Fn(&str, u32, &str) -> bool,
    G: Fn(&str, u32) -> String,
{
    impact_con_lineas(graph, cfg, levels, test_sym, line_text, target, false)
}

/// [`impact_with_lines`] with every doubtful file named
/// (T-RUST-19GM): see [`impact_full`].
#[allow(clippy::too_many_arguments)]
pub fn impact_with_lines_full<F, G>(
    graph: &Graph,
    cfg: &ProjectConfig,
    levels: &BTreeMap<String, Vec<String>>,
    test_sym: &F,
    line_text: &G,
    target: &str,
) -> Result<Vec<SymbolImpact>, OrientError>
where
    F: Fn(&str, u32, &str) -> bool,
    G: Fn(&str, u32) -> String,
{
    impact_con_lineas(graph, cfg, levels, test_sym, line_text, target, true)
}

#[allow(clippy::too_many_arguments)]
fn impact_con_lineas<F, G>(
    graph: &Graph,
    cfg: &ProjectConfig,
    levels: &BTreeMap<String, Vec<String>>,
    test_sym: &F,
    line_text: &G,
    target: &str,
    completa: bool,
) -> Result<Vec<SymbolImpact>, OrientError>
where
    F: Fn(&str, u32, &str) -> bool,
    G: Fn(&str, u32) -> String,
{
    let target_node = match resolve(graph, cfg, target) {
        ResolveOutcome::Error(e) => {
            return Err(OrientError::Resolve {
                error: e.error,
                modules: e.modules,
                coincidencias: e.coincidencias,
            });
        }
        ResolveOutcome::Target(t) => t,
    };
    let ids: BTreeSet<String> = if target_node.kind == "symbol" {
        target_node
            .symbol_ids
            .as_ref()
            .map(|ids| ids.iter().cloned().collect())
            .unwrap_or_else(|| {
                graph
                    .symbols
                    .iter()
                    .filter(|s| s.name == target_node.name)
                    .map(|s| s.id.clone())
                    .collect()
            })
    } else if target_node
        .symbol_ids
        .as_ref()
        .is_some_and(|ids| !ids.is_empty())
    {
        target_node.symbol_ids.unwrap().into_iter().collect()
    } else {
        return Err(OrientError::Message {
            error: format!(
                "--impact needs a symbol target, not a {} ('{}'): ask with --orient <file>::<symbol> --impact (since 0.7.0)",
                target_node.kind,
                display(&target_node.name)
            ),
        });
    };
    if ids.is_empty() {
        return Err(OrientError::Message {
            error: format!(
                "{} has no analyzable symbols",
                display(&target_node.name)
            ),
        });
    }
    let idx = graph.index();
    // T-RUST-19GB: --impact keeps its exact output; its rows carry
    // their own proof (`uses_text`), so the reverse index builds no
    // `text`/`why` for it.
    // T-RUST-19GT: los import-only no entran en ningún balde del
    // impacto (ni directos ni cadena); la vista no los lista aquí.
    let (firm, _import_only) = reverse_firm_uses(graph, cfg, test_sym, None, None);
    let ambiguous = reverse_ambiguous_uses_detalle(graph, cfg, test_sym, None, None);
    let importers = importadores_de_archivo(graph, &idx);
    let mut out: Vec<SymbolImpact> = Vec::new();
    for tid in &ids {
        let Some(tsym) = idx.get(tid.as_str()) else {
            continue;
        };
        let mut dist: BTreeMap<String, usize> = BTreeMap::new();
        dist.insert(tid.clone(), 0);
        let mut cola: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        cola.push_back(tid.clone());
        let mut cands: Vec<ImpactCand> = Vec::new();
        let mut expanded_files: BTreeSet<String> = BTreeSet::new();
        let mut ambiguous_seen: Vec<UsoAmbiguo> = Vec::new();
        let mut evidence = ImpactEvidence::default();
        let mut cruza_enlace = false;
        while let Some(cur) = cola.pop_front() {
            let Some(cur_sym) = idx.get(cur.as_str()) else {
                continue;
            };
            // T-RUST-19FC: the ambiguous uses of EVERY symbol the
            // chain reached — a test leaf included, though the chain
            // does not continue through it — so a zero in `evidence`
            // is a counted zero, not an unasked one.
            if let Some(rows) = ambiguous.get(cur.as_str()) {
                ambiguous_seen.extend(rows.iter().cloned());
            }
            if cur != *tid && es_prueba(cfg, test_sym, cur_sym) {
                continue;
            }
            if cur != *tid {
                expanded_files.insert(cur_sym.file.clone());
            }
            let d = dist[cur.as_str()];
            let Some(bucket) = firm.get(cur.as_str()) else {
                continue;
            };
            for fu in bucket {
                let next = d + 1;
                match &fu.origin {
                    None => {
                        cuenta_paso(&mut evidence, &fu.u.via, true);
                        cands.push(ImpactCand::nuevo(fu, cur_sym, next));
                    }
                    Some(oid) => {
                        let conocido = idx.get(oid.as_str()).is_some();
                        if conocido && dist.contains_key(oid.as_str()) {
                            continue;
                        }
                        cuenta_paso(&mut evidence, &fu.u.via, false);
                        cands.push(ImpactCand::nuevo(fu, cur_sym, next));
                        if conocido {
                            cruza_enlace |= fu.link;
                            dist.insert(oid.clone(), next);
                            cola.push_back(oid.clone());
                        }
                    }
                }
            }
        }
        // Module-terminated warnings: a branch that ended at a
        // module-level use in a file no expanded symbol covers,
        // while other files import that file.
        let mut module_terminated: Vec<ImpactModuleEnd> = Vec::new();
        {
            let mut ends: Vec<&ImpactCand> = cands
                .iter()
                .filter(|c| c.module_end && !expanded_files.contains(&c.file))
                .collect();
            ends.sort_by(|a, b| {
                a.file
                    .cmp(&b.file)
                    .then_with(|| a.line.cmp(&b.line))
                    .then_with(|| a.uses_file.cmp(&b.uses_file))
                    .then_with(|| a.uses.cmp(&b.uses))
            });
            let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new();
            for c in ends {
                if !seen.insert((c.file.clone(), c.uses_file.clone(), c.uses.clone())) {
                    continue;
                }
                let imps: Vec<String> = importers
                    .get(c.file.as_str())
                    .map(|s| {
                        s.iter()
                            .filter(|f| *f != &c.file)
                            .cloned()
                            .collect::<Vec<String>>()
                    })
                    .unwrap_or_default();
                if imps.is_empty() {
                    continue;
                }
                module_terminated.push(ImpactModuleEnd {
                    file: c.file.clone(),
                    line: c.line,
                    uses: c.uses.clone(),
                    uses_file: c.uses_file.clone(),
                    importers_total: imps.len(),
                    importers: imps,
                });
            }
        }
        // One row per reached file: product code wins over any other
        // arrival whatever its distance (an inline test that calls the
        // target directly must not hide the product code of its file),
        // then the shortest path, then line and names in a fixed order.
        let mut por_archivo: BTreeMap<String, Vec<ImpactCand>> = BTreeMap::new();
        for c in cands {
            por_archivo.entry(c.file.clone()).or_default().push(c);
        }
        // Second walk, only when the chain crossed a liveness link:
        // a file it also reaches keeps the path that proves it, and
        // one it does not goes apart (`type_only`).
        let mut confirmados = cruza_enlace
            .then(|| sin_enlaces_de_vida(cfg, test_sym, &idx, &firm, tid));
        let mut solo_por_tipo: BTreeSet<String> = BTreeSet::new();
        let mut product: Vec<ImpactRow> = Vec::new();
        let mut other: Vec<ImpactRow> = Vec::new();
        for (file, mut cs) in por_archivo {
            cs.sort_by(ImpactCand::orden);
            let mut c = cs.into_iter().next().expect("non-empty bucket");
            if let Some(conf) = &mut confirmados {
                let mejor = conf
                    .remove(&file)
                    .and_then(|v| v.into_iter().min_by(ImpactCand::orden))
                    .filter(|m| m.product == c.product);
                match mejor {
                    Some(m) => c = m,
                    None => {
                        solo_por_tipo.insert(file.clone());
                    }
                }
            }
            // T-RUST-19FC: the proof text rides on product rows,
            // read through the caller's one-read-per-file closure.
            let uses_text = if c.product && c.uses_line > 0 {
                recortar_texto_de_linea(&line_text(&file, c.uses_line))
            } else {
                String::new()
            };
            let lista = if c.product { &mut product } else { &mut other };
            lista.push(ImpactRow {
                file: file.clone(),
                line: c.line,
                symbol: c.symbol,
                uses: c.uses,
                uses_file: c.uses_file,
                uses_line: c.uses_line,
                uses_text,
                via: c.via,
                distance: c.distance,
                same_file: file == tsym.file,
                module_ref: c.module_ref,
            });
        }
        for lista in [&mut product, &mut other] {
            lista.sort_by(|a, b| a.distance.cmp(&b.distance).then_with(|| a.file.cmp(&b.file)));
        }
        // A listed file is already known to be reached. The exception is
        // a product file listed only through a test: its product code
        // may still be behind the doubt, so the doubt is kept.
        let en_producto: BTreeSet<&str> = product.iter().map(|r| r.file.as_str()).collect();
        let en_otros: BTreeSet<&str> = other.iter().map(|r| r.file.as_str()).collect();
        let ya_listado = |file: &str, de_producto: bool| {
            en_producto.contains(file) || (!de_producto && en_otros.contains(file))
        };
        for end in &mut module_terminated {
            end.importers.retain(|f| !ya_listado(f, cfg.is_product(f)));
            end.importers_total = end.importers.len();
            end.importers.truncate(MAX_IMPACT_IMPORTERS);
        }
        module_terminated.retain(|end| end.importers_total > 0);
        // Dedup exactly as before, on the base line: the first
        // row wins and keeps the place, later rows with the same
        // key only add their destinations to it (T-RUST-19GM,
        // second round), so the counts cannot move when the real
        // site lines differ.
        {
            let mut vistos: BTreeMap<(String, String, u32, String, bool), usize> =
                BTreeMap::new();
            let mut unicos: Vec<UsoAmbiguo> = Vec::with_capacity(ambiguous_seen.len());
            for mut x in ambiguous_seen {
                let clave = (
                    x.u.symbol.clone(),
                    x.u.file.clone(),
                    x.u.line,
                    x.u.via.clone(),
                    x.u.module_ref,
                );
                match vistos.get(&clave) {
                    Some(&i) => {
                        for d in std::mem::take(&mut x.destinos_ids) {
                            if !unicos[i].destinos_ids.contains(&d) {
                                unicos[i].destinos_ids.push(d);
                            }
                        }
                    }
                    None => {
                        vistos.insert(clave, unicos.len());
                        unicos.push(x);
                    }
                }
            }
            ambiguous_seen = unicos;
        }
        // T-RUST-19FC: the evidence split is taken with the same
        // listed predicate `dudas_fuera_de_la_lista` applies, so
        // `ambiguous_uses - ambiguous_in_listed_files` is exactly
        // the `uses_total` of the `ambiguous` block (0 when none).
        evidence.ambiguous_uses = ambiguous_seen.len();
        evidence.ambiguous_in_listed_files = ambiguous_seen
            .iter()
            .filter(|x| ya_listado(&x.u.file, x.u.product))
            .count();
        let ambiguous = dudas_fuera_de_la_lista(ambiguous_seen, &ya_listado, completa);
        let rutas = |filas: &[ImpactRow]| -> Vec<String> {
            let unicas: BTreeSet<&String> = filas.iter().map(|r| &r.file).collect();
            unicas.into_iter().cloned().collect()
        };
        let type_only = (!solo_por_tipo.is_empty()).then(|| {
            let aparta = |filas: &mut Vec<ImpactRow>| {
                let (aparte, quedan) = std::mem::take(filas)
                    .into_iter()
                    .partition(|r| solo_por_tipo.contains(&r.file));
                *filas = quedan;
                aparte
            };
            let product: Vec<ImpactRow> = aparta(&mut product);
            let other: Vec<ImpactRow> = aparta(&mut other);
            ImpactTypeOnly {
                product_total: product.len(),
                other_total: other.len(),
                product_files: rutas(&product),
                other_files: rutas(&other),
                product,
                other,
            }
        });
        let product_files = rutas(&product);
        let other_files = rutas(&other);
        out.push(SymbolImpact {
            symbol: tsym.name.clone(),
            file: tsym.file.clone(),
            line: tsym.line,
            end_line: tsym.end,
            state: symbol_state(levels, tid),
            product_total: product.len(),
            other_total: other.len(),
            product_files,
            other_files,
            product,
            other,
            evidence,
            type_only,
            ambiguous,
            module_terminated,
        });
    }
    // Last step, after every count and order is settled: the
    // shown doubts get their real site line (and `may_use`) from
    // whatever sites this graph already carries. A caller whose
    // graph lacks them loads only the shown destinations' sites
    // and runs this again (T-RUST-19GM, second round).
    completar_lineas_de_dudas(graph, &mut out);
    Ok(out)
}

/// Nota de reexporte por índice: nombra hasta 3 y el resto lo cuenta.
fn nota_reexportes_19gp(graph: &Graph, files: &BTreeSet<String>) -> String {
    let indices: Vec<&String> = graph
        .file_reexports
        .iter()
        .filter(|(_, ds)| ds.iter().any(|d| files.contains(d)))
        .map(|(origen, _)| origen)
        .collect();
    if indices.is_empty() {
        return String::new();
    }
    let mut partes: Vec<String> = indices
        .iter()
        .take(3)
        .map(|ind| {
            let n = graph
                .file_refs
                .iter()
                .filter(|(origen, ds)| {
                    *origen != *ind
                        && !files.contains(*origen)
                        && ds.iter().any(|d| d == *ind)
                })
                .count();
            if n == 1 {
                format!("{ind} re-exports this file; the 1 file that imports {ind} is not counted here")
            } else {
                format!("{ind} re-exports this file; the {n} files that import {ind} are not counted here")
            }
        })
        .collect();
    let resto = indices.len().saturating_sub(3);
    if resto == 1 {
        partes.push("and 1 more file re-exports this file, not counted here".to_owned());
    } else if resto > 1 {
        partes.push(format!(
            "and {resto} more files re-export this file, not counted here"
        ));
    }
    partes.join("; ")
}

/// The complete brief for a target. Everything expensive (rank, levels,
/// duplicates) arrives precomputed: this view composes, it does not
/// recompute. An unresolved target returns `resolve`'s error untouched.
/// `generated` (T-RUST-18K) es el conjunto de archivos generados: las filas
/// de duplicados con todas sus copias ahí van al final marcadas.
///
/// `test_sym` answers `(archivo, línea, nombre)` for the symbols under
/// `#[test]`/`#[cfg(test)]`: what keeps an inline test in a `src/` file from
/// counting as production (T-RUST-19DF). A caller without facts passes
/// `|_, _, _| false`; one on the fast path can decode only the files asked.
#[allow(clippy::too_many_arguments)]
pub fn orient<F>(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    levels: &BTreeMap<String, Vec<String>>,
    dups: Option<&Duplicates>,
    generated: &BTreeSet<String>,
    test_sym: &F,
    target: &str,
    top: usize,
) -> Result<OrientBrief, OrientError>
where
    F: Fn(&str, u32, &str) -> bool,
{
    orient_with_seams(
        graph, cfg, rank, levels, dups, generated, test_sym, target, top,
        &SeamCatalog::new(),
    )
}

/// [`orient`] with a proof-line reader (T-RUST-19GB): like
/// [`impact_with_lines`], `line_text(file, line)` returns the raw text
/// of that line; each use of a symbol target whose line is a real site
/// then carries it as `text` (and its recorded motive as `why`). The
/// caller owns the disk and reads each file once.
#[allow(clippy::too_many_arguments)]
pub fn orient_with_lines<F, G>(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    levels: &BTreeMap<String, Vec<String>>,
    dups: Option<&Duplicates>,
    generated: &BTreeSet<String>,
    test_sym: &F,
    target: &str,
    top: usize,
    line_text: &G,
) -> Result<OrientBrief, OrientError>
where
    F: Fn(&str, u32, &str) -> bool,
    G: Fn(&str, u32) -> String,
{
    orient_with_seams_lines(
        graph, cfg, rank, levels, dups, generated, test_sym, target, top,
        &SeamCatalog::new(),
        line_text,
    )
}

/// [`orient`], where the target may also be a literal of `seams`.
#[allow(clippy::too_many_arguments)]
pub fn orient_with_seams<F>(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    levels: &BTreeMap<String, Vec<String>>,
    dups: Option<&Duplicates>,
    generated: &BTreeSet<String>,
    test_sym: &F,
    target: &str,
    top: usize,
    seams: &SeamCatalog,
) -> Result<OrientBrief, OrientError>
where
    F: Fn(&str, u32, &str) -> bool,
{
    orient_with_seams_lines(
        graph, cfg, rank, levels, dups, generated, test_sym, target, top, seams,
        &|_, _| String::new(),
    )
}

/// [`orient_with_seams`] with a proof-line reader (T-RUST-19GB); see
/// [`orient_with_lines`].
#[allow(clippy::too_many_arguments)]
pub fn orient_with_seams_lines<F, G>(
    graph: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    levels: &BTreeMap<String, Vec<String>>,
    dups: Option<&Duplicates>,
    generated: &BTreeSet<String>,
    test_sym: &F,
    target: &str,
    top: usize,
    seams: &SeamCatalog,
    line_text: &G,
) -> Result<OrientBrief, OrientError>
where
    F: Fn(&str, u32, &str) -> bool,
    G: Fn(&str, u32) -> String,
{
    // T-RUST-19FD: only this path explains an outside/excluded file.
    let target_node = match resolve_inner(graph, cfg, target, seams, true, true) {
        ResolveOutcome::Error(e) => {
            return Err(OrientError::Resolve {
                error: e.error,
                modules: e.modules,
                coincidencias: e.coincidencias,
            });
        }
        ResolveOutcome::Target(t) => t,
    };

    let files: BTreeSet<String> = target_node.files.iter().cloned().collect();
    let inside: BTreeSet<String> = graph
        .symbols
        .iter()
        .filter(|s| files.contains(&s.file))
        .map(|s| s.id.clone())
        .collect();
    // Sin símbolos hay ficha si el archivo está analizado.
    if inside.is_empty() && target_node.seam.is_none() && files.is_empty() {
        return Err(OrientError::Message {
            error: format!(
                "{} has no analyzable symbols",
                display(&target_node.name)
            ),
        });
    }
    let sin_definiciones = inside.is_empty() && target_node.seam.is_none();
    let users_note = if sin_definiciones
        && !files.is_empty()
        && files.iter().all(|f| f.ends_with(".rs"))
    {
        "mcview does not follow users through pub use or mod".to_owned()
    } else if sin_definiciones
        && !files.is_empty()
        && files.iter().all(|f| f.ends_with(".go"))
    {
        "mcview does not follow users through the same package".to_owned()
    } else if sin_definiciones && !files.is_empty() {
        nota_reexportes_19gp(graph, &files)
    } else {
        String::new()
    };

    let index: BTreeMap<&str, &crate::graph::Symbol> =
        graph.symbols.iter().map(|s| (s.id.as_str(), s)).collect();

    let total_mass = {
        let t = py_sum(rank.values().copied());
        if t == 0.0 {
            1.0
        } else {
            t
        }
    };
    let mut file_mass: BTreeMap<String, f64> = BTreeMap::new();
    for (sid, r) in rank {
        if let Some(s) = index.get(sid.as_str()) {
            *file_mass.entry(s.file.clone()).or_default() += r / total_mass;
        }
    }
    // Python sums this over a set; sorted order here (see module note).
    let target_mass = py_sum(files.iter().map(|a| file_mass.get(a).copied().unwrap_or(0.0)));

    // Temperature: how liveness is distributed inside the target.
    let mut temperatura: BTreeMap<String, usize> = BTreeMap::new();
    for (status, sids) in levels {
        temperatura.insert(
            status.clone(),
            sids.iter().filter(|id| inside.contains(*id)).count(),
        );
    }
    let frios = inside
        .iter()
        .filter(|sid| rank.get(*sid).copied().unwrap_or(0.0) <= FRIO)
        .count();

    let mut calientes: Vec<Caliente> = inside
        .iter()
        .filter_map(|sid| {
            let &r = rank.get(sid)?;
            (r > FRIO).then(|| {
                let s = index[sid.as_str()];
                Caliente {
                    symbol: s.name.clone(),
                    loc: s.loc(),
                    mass_pct: 100.0 * r / total_mass,
                }
            })
        })
        .collect();
    calientes.sort_by(|a, b| {
        b.mass_pct
            .partial_cmp(&a.mass_pct)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.loc.cmp(&b.loc))
    });
    calientes.truncate(top);

    // Un objetivo símbolo (por nombre o `archivo:símbolo`) cuenta referencias
    // a ESE símbolo; un archivo o módulo sigue contando archivos de afuera.
    let target_symbols = target_node.symbols(graph);
    let v = neighbors(graph, &inside, &files, &file_mass);
    let (firm_users, firm_users_production) = match &target_symbols {
        Some(ids) => firm_users_of_symbols(graph, ids, cfg, test_sym),
        None => firm_users_of_files(graph, &v, &index, &inside, cfg, test_sym),
    };
    // T-RUST-19GO (4): tras las filas mostradas, los demás archivos
    // firmes por su ruta (hasta el tope); `incoming` no cambia.
    let incoming_rest: Vec<String> = v
        .incoming
        .iter()
        .skip(top)
        .take(MAX_INCOMING_REST)
        .map(|r| r.file.clone())
        .collect();

    // T-RUST-19EV: la ficha de un símbolo empieza por el símbolo; un
    // archivo o módulo no lleva esta sección (vacía y omitida).
    let asked = match &target_symbols {
        Some(ids) => symbol_targets(
            graph,
            cfg,
            levels,
            test_sym,
            ids,
            Some(line_text as &dyn Fn(&str, u32) -> String),
        ),
        None => Vec::new(),
    };
    let duplicates = dups.map_or_else(Vec::new, |d| {
        if asked.is_empty() {
            return duplicates_of_target(d, &files, top, generated);
        }
        let spans: Vec<SymbolSpan> = asked.iter().map(SymbolSpan::from).collect();
        let (mut rows, rest) = twins_of_symbols(d, &spans, &files, generated);
        rows.extend(duplicates_of_target(&rest, &files, top, generated));
        rows
    });

    Ok(OrientBrief {
        target: target_node.name.clone(),
        kind: target_node.kind.clone(),
        seam: target_node.seam.clone(),
        files: files.iter().cloned().collect(),
        symbols: inside.len(),
        firm_users,
        firm_users_production,
        mass_pct: 100.0 * target_mass,
        cohesion: py_round(cohesion(graph, &inside), 3),
        transversal_declarado: cfg.crosscutting_modules.contains(&target_node.name),
        temperatura,
        frios,
        calientes,
        incoming_total: v.incoming.len(),
        outgoing_total: v.outgoing.len(),
        incoming: v.incoming.into_iter().take(top).collect(),
        outgoing: v.outgoing.into_iter().take(top).collect(),
        incoming_ambiguous: v.incoming_ambiguous,
        outgoing_ambiguous: v.outgoing_ambiguous,
        incoming_rest,
        duplicates,
        // Homonyms arrive from the caller (the index fills them from
        // facts after resolving the target's files); `orient` itself
        // stays a pure composition over the exported graph.
        homonyms: Vec::new(),
        cross_type: Vec::new(),
        // Filled by the caller, like the homonyms: `orient` keeps the
        // oracle's keys.
        public_functions: Vec::new(),
        // T-RUST-19DL: la elección entre definiciones homónimas viaja al
        // brief; vacía (y omitida del JSON) cuando hay una sola.
        candidates: if target_node.choices.len() > 1 {
            qualified_choices(graph, &target_node.choices)
        } else {
            Vec::new()
        },
        excluded: qualified_choices(graph, &target_node.excluded),
        symbol_targets: asked,
        sin_definiciones,
        users_note,
    })
}

#[cfg(test)]
mod tests_19ew {
    use super::*;
    use crate::graph::Symbol;

    fn sym19(id: &str, name: &str, file: &str, line: u32, end: u32) -> Symbol {
        Symbol {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: "function".to_owned(),
            file: file.to_owned(),
            line,
            end,
        }
    }

    fn grafo19() -> Graph {
        Graph {
            symbols: vec![
                sym19("src/a.rs:1:objetivo", "objetivo", "src/a.rs", 1, 5),
                sym19("src/c.rs:5:handle", "handle", "src/c.rs", 5, 7),
                sym19("src/c.rs:11:handle", "handle", "src/c.rs", 11, 13),
                sym19("src/x:1:y", "y", "src/x", 1, 2),
                sym19("src/x#y:1:z", "z", "src/x#y", 1, 2),
                sym19("a.rs:1:Tipo::metodo", "Tipo::metodo", "a.rs", 1, 3),
                sym19("C:/repo/a.rs:10:f", "f", "C:/repo/a.rs", 10, 12),
            ],
            ..Graph::default()
        }
    }

    fn ids19(graph: &Graph, target: &str) -> Option<Vec<String>> {
        match resolve(graph, &ProjectConfig::default(), target) {
            ResolveOutcome::Target(d) => Some(
                d.symbol_ids
                    .unwrap_or_else(|| ids_of_choices(graph, &d.choices).into_iter().collect()),
            ),
            ResolveOutcome::Error(_) => None,
        }
    }

    #[test]
    fn parseo_de_las_seis_formas_y_la_unidad_windows() {
        assert_eq!(parse_qualified_target("objetivo"), None);
        assert_eq!(
            parse_qualified_target("src/a.rs::objetivo"),
            Some(QualifiedTarget::Symbol { path: "src/a.rs", symbol: "objetivo" })
        );
        assert_eq!(
            parse_qualified_target("src/a.rs:objetivo"),
            Some(QualifiedTarget::SingleSymbol { path: "src/a.rs", symbol: "objetivo" })
        );
        assert_eq!(
            parse_qualified_target("src/a.rs:1"),
            Some(QualifiedTarget::Line { path: "src/a.rs", line: 1 })
        );
        assert_eq!(
            parse_qualified_target("src/a.rs:1:objetivo"),
            Some(QualifiedTarget::Id { path: "src/a.rs", line: 1, symbol: "objetivo" })
        );
        assert_eq!(
            parse_qualified_target("src/a.rs#objetivo"),
            Some(QualifiedTarget::HashSymbol { path: "src/a.rs", symbol: "objetivo" })
        );
        assert_eq!(
            parse_qualified_target(r"C:\repo\a.rs:10:f"),
            Some(QualifiedTarget::Id { path: r"C:\repo\a.rs", line: 10, symbol: "f" })
        );
        assert_eq!(
            parse_qualified_target("C:/repo/a.rs#f"),
            Some(QualifiedTarget::HashSymbol { path: "C:/repo/a.rs", symbol: "f" })
        );
        assert_eq!(parse_qualified_target("C:/repo/a.rs"), None);
    }

    #[test]
    fn la_unidad_no_es_un_selector_y_resuelve_por_las_seis() {
        let g = grafo19();
        let esperado = Some(vec!["C:/repo/a.rs:10:f".to_owned()]);
        for forma in [
            "f",
            "C:/repo/a.rs::f",
            "C:/repo/a.rs:f",
            "C:/repo/a.rs:10",
            "C:/repo/a.rs:10:f",
            r"C:\repo\a.rs:10:f",
            "C:/repo/a.rs#f",
        ] {
            // El nombre pelado `f` también vive en `C:/repo/a.rs` en este
            // grafo mínimo: todas las formas fijan el mismo id.
            assert_eq!(ids19(&g, forma), esperado, "{forma}");
        }
    }

    #[test]
    fn tipo_metodo_sin_ruta_sigue_resolviendo_como_nombre() {
        let g = grafo19();
        assert_eq!(
            ids19(&g, "Tipo::metodo"),
            Some(vec!["a.rs:1:Tipo::metodo".to_owned()])
        );
    }

    #[test]
    fn el_archivo_exacto_con_numeral_gana_como_ruta() {
        let g = grafo19();
        match resolve(&g, &ProjectConfig::default(), "src/x#y") {
            ResolveOutcome::Target(d) => {
                assert_eq!(d.kind, "path");
                assert_eq!(d.files, vec!["src/x#y".to_owned()]);
            }
            ResolveOutcome::Error(e) => panic!("debió resolver como archivo: {e:?}"),
        }
    }

    #[test]
    fn linea_vieja_uno_vale_varios_el_que_contiene_ninguno_error() {
        let g = grafo19();
        assert_eq!(
            ids19(&g, "src/a.rs:999:objetivo"),
            Some(vec!["src/a.rs:1:objetivo".to_owned()])
        );
        assert_eq!(
            ids19(&g, "src/c.rs:6:handle"),
            Some(vec!["src/c.rs:5:handle".to_owned()])
        );
        assert_eq!(
            ids19(&g, "src/c.rs:11:handle"),
            Some(vec!["src/c.rs:11:handle".to_owned()])
        );
        assert_eq!(ids19(&g, "src/c.rs:999:handle"), None);
        match resolve(&g, &ProjectConfig::default(), "src/c.rs:999:handle") {
            ResolveOutcome::Error(e) => {
                assert!(e.error.starts_with("did not resolve: src/c.rs:999:handle"), "{}", e.error);
                assert!(e.error.contains("path::symbol"), "{}", e.error);
                assert!(e.error.contains("in src/c.rs:"), "{}", e.error);
                assert!(e.error.contains("handle"), "{}", e.error);
            }
            ResolveOutcome::Target(d) => panic!("debió dar error: {d:?}"),
        }
    }

    #[test]
    fn error_de_nombre_pelado_conserva_su_primera_linea_exacta() {
        let g = grafo19();
        match resolve(&g, &ProjectConfig::default(), "nada") {
            ResolveOutcome::Error(e) => {
                assert_eq!(e.error.lines().next().unwrap(), "did not resolve: nada");
            }
            ResolveOutcome::Target(d) => panic!("debió dar error: {d:?}"),
        }
    }
}
