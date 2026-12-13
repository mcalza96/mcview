//! Resolución cross-file y grafo — espejo Rust de `Project` en
//! `extraction/core.py` (pasos 1-2 de `_build`, `_resolve`, `_refer`,
//! `_seed_from_surfaces`, `levels`) y del PageRank de `views/heatmap.py`.
//!
//! Opera solo sobre el contrato de hechos por archivo (`FileFacts`, espejo
//! serializable del de Python: sin `src` ni árbol) más la config. Sin
//! `HashMap` en ningún camino que afecte salidas: todo `BTreeMap`/`BTreeSet`
//! o vectores en el orden de los hechos.

pub mod astx;
pub mod blocks;
pub mod contracts;
pub mod markov;
pub mod paths;
pub mod runtime;
pub mod weave;
mod builtin_methods;

pub use builtin_methods::{is_builtin_method, BUILTIN_METHODS};
// El contrato (hechos por archivo) y la config son los de `mcview-facts`:
// una sola fuente de verdad. Este crate solo resuelve y construye el grafo.
pub use mcview_facts::{split_surface_target, Config, FileFacts};

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Lo que un atributo vale contra una referencia léxica (`ATTRIBUTE_WEIGHT`).
pub const ATTRIBUTE_WEIGHT: f64 = 0.25;

#[derive(Debug, Clone, PartialEq)]
pub struct Symbol {
    pub name: String,
    pub kind: String,
    pub file: String,
    pub line: i64,
    pub end: i64,
}

impl Symbol {
    pub fn id(&self) -> String {
        format!("{}:{}:{}", self.file, self.line, self.name)
    }
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// Vista interna de los hechos de un archivo, en la forma en que la
/// resolución los consume. Es el adaptador acotado de la entrada: `build`
/// recibe el `FileFacts` del contrato (`mcview-facts`) y lo convierte aquí,
/// una sola vez; de ahí en adelante el interior trabaja como siempre.
#[derive(Debug, Clone, Default)]
struct Facts {
    /// `(name, kind, line, end)` en orden de walk.
    symbols: Vec<(String, String, i64, i64)>,
    /// `((line, name), bound)` — nombres ligados en ese scope (propios + heredados).
    locales: Vec<((i64, String), Vec<String>)>,
    /// alias → nombre real.
    alias: BTreeMap<String, String>,
    /// `(line, mark)` con mark `"cond#branch"` etc.
    branches: Vec<(i64, String)>,
    /// `(line, name, fuerza, lexico, path)` en orden de walk.
    ref_sites: Vec<(i64, String, f64, bool, String)>,
    /// `((line, name), [decorator names])` para cada def/class.
    decorators: Vec<((i64, String), Vec<String>)>,
}

impl From<&mcview_facts::FileFacts> for Facts {
    fn from(f: &mcview_facts::FileFacts) -> Self {
        Facts {
            symbols: f
                .symbols
                .iter()
                .map(|s| (s.name.clone(), s.kind.clone(), s.line as i64, s.end as i64))
                .collect(),
            locales: f
                .locales
                .iter()
                .map(|scope| {
                    (
                        (scope.line as i64, scope.name.clone()),
                        scope.names.clone(),
                    )
                })
                .collect(),
            alias: f.alias.clone(),
            branches: f
                .branches
                .iter()
                .map(|b| (b.line as i64, b.mark.clone()))
                .collect(),
            ref_sites: f
                .ref_sites
                .iter()
                .map(|r| {
                    (
                        r.line as i64,
                        r.name.clone(),
                        r.fuerza,
                        r.lexico,
                        r.path.clone(),
                    )
                })
                .collect(),
            decorators: f
                .decorators
                .iter()
                .map(|d| {
                    (
                        (d.line as i64, d.name.clone()),
                        d.decorators.clone(),
                    )
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub symbols: BTreeMap<String, Symbol>,
    /// ids por archivo, ordenados por span ascendente (el más ajustado primero).
    pub by_file: BTreeMap<String, Vec<String>>,
    pub by_name: BTreeMap<String, Vec<String>>,
    pub edges: BTreeMap<String, BTreeSet<String>>,
    pub strong_edges: BTreeMap<String, BTreeSet<String>>,
    pub weights: BTreeMap<(String, String), f64>,
    pub call_order: BTreeMap<String, Vec<(i64, String)>>,
    pub branches: BTreeMap<String, String>,
    pub roots: BTreeSet<String>,
    pub product_roots: BTreeSet<String>,
    pub reasons: BTreeMap<String, i64>,
    pub roots_by_reason: BTreeMap<String, BTreeSet<String>>,
    pub module_refs: BTreeMap<String, BTreeSet<String>>,
    pub strong_module_refs: BTreeMap<String, BTreeSet<String>>,
    /// Pares `(i, j)` que un literal emparejó entre repos (los seams del
    /// weave): `markov::transitions` los deja fuera por defecto. En un
    /// proyecto simple está vacío, igual que `applied_seams` en Python.
    pub seams: BTreeSet<(String, String)>,
    /// symbol id → nombres ligados en su scope (propios + heredados).
    pub locales: BTreeMap<String, BTreeSet<String>>,
}

impl Graph {
    pub fn file_of(&self, extremo: &str) -> String {
        match self.symbols.get(extremo) {
            Some(s) => s.file.clone(),
            None => extremo.to_string(),
        }
    }

    fn owner(&self, rel: &str, line: i64) -> Option<String> {
        let lst = self.by_file.get(rel)?;
        for sid in lst {
            if let Some(s) = self.symbols.get(sid) {
                if s.line <= line && line <= s.end {
                    return Some(sid.clone());
                }
            }
        }
        None
    }

    fn close(&self, seed: &BTreeSet<String>, edges: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
        let mut seen: BTreeSet<String> = seed.clone();
        let mut queue: VecDeque<String> = seed.iter().cloned().collect();
        while let Some(cur) = queue.pop_front() {
            if let Some(targets) = edges.get(&cur) {
                for t in targets {
                    if seen.insert(t.clone()) {
                        queue.push_back(t.clone());
                    }
                }
            }
        }
        seen.retain(|s| self.symbols.contains_key(s));
        seen
    }

    fn by_containment(&self, alive: &BTreeSet<String>) -> BTreeSet<String> {
        let mut alive = alive.clone();
        loop {
            let mut changed = false;
            for (rel, lst) in &self.by_file {
                let _ = rel;
                let spans: Vec<(i64, i64)> = lst
                    .iter()
                    .filter(|sid| alive.contains(*sid))
                    .map(|sid| {
                        let s = &self.symbols[sid];
                        (s.line, s.end)
                    })
                    .collect();
                for sid in lst {
                    if alive.contains(sid) {
                        continue;
                    }
                    let s = &self.symbols[sid];
                    if spans.iter().any(|&(a, b)| a < s.line && s.end <= b) {
                        alive.insert(sid.clone());
                        changed = true;
                    }
                }
            }
            if !changed {
                return alive;
            }
        }
    }

    fn alive_fixpoint(&self, seed: &BTreeSet<String>) -> BTreeSet<String> {
        let mut alive = self.close(seed, &self.edges);
        loop {
            let grown = self.close(&self.by_containment(&alive), &self.edges);
            if grown == alive {
                return grown;
            }
            alive = grown;
        }
    }

    /// Espejo de `Project.levels`.
    pub fn levels(&self) -> BTreeMap<String, BTreeSet<String>> {
        let mut seed: BTreeSet<String> = self.roots.clone();
        for targets in self.module_refs.values() {
            seed.extend(targets.iter().cloned());
        }

        let mut seed_product: BTreeSet<String> = self.product_roots.clone();
        let product_files: BTreeSet<String> = self
            .product_roots
            .iter()
            .map(|r| self.symbols[r].file.clone())
            .collect();
        for rel in &product_files {
            if let Some(targets) = self.module_refs.get(rel) {
                seed_product.extend(targets.iter().cloned());
            }
        }

        let mut seed_strong: BTreeSet<String> = self.roots.clone();
        for targets in self.strong_module_refs.values() {
            seed_strong.extend(targets.iter().cloned());
        }

        let reachable = self.alive_fixpoint(&seed);
        let no_containment = self.close(&seed, &self.edges);
        let product = self.alive_fixpoint(&seed_product);
        let strong = self.close(&seed_strong, &self.strong_edges);

        let dead: BTreeSet<String> = self
            .symbols
            .keys()
            .filter(|s| !reachable.contains(*s))
            .cloned()
            .collect();

        let inter = |a: &BTreeSet<String>, b: &BTreeSet<String>| -> BTreeSet<String> {
            a.intersection(b).cloned().collect()
        };
        let diff = |a: &BTreeSet<String>, b: &BTreeSet<String>| -> BTreeSet<String> {
            a.difference(b).cloned().collect()
        };

        let mut out = BTreeMap::new();
        out.insert("ALIVE_PRODUCT".to_string(), inter(&product, &strong));
        out.insert("ALIVE_PRODUCT_WEAK".to_string(), diff(&product, &strong));
        out.insert("ALIVE_NOT_PRODUCT".to_string(), diff(&reachable, &product));
        out.insert(
            "ALIVE_BY_NESTING".to_string(),
            diff(&reachable, &no_containment),
        );
        out.insert("DEAD_CANDIDATE".to_string(), dead);
        out
    }
}

/// Construye el grafo desde hechos por archivo + config. Espejo de
/// `Project._build` (sin la parte de lectura de archivos: eso es extracción)
/// seguido de `_seed_from_surfaces`, igual que `__init__` en Python.
pub fn build(facts_by_file: &BTreeMap<String, FileFacts>, cfg: &Config) -> Graph {
    // Adaptador de entrada: del contrato de `mcview-facts` a la vista
    // interna, una conversión por archivo y nada más.
    let converted: BTreeMap<String, Facts> = facts_by_file
        .iter()
        .map(|(rel, facts)| (rel.clone(), Facts::from(facts)))
        .collect();
    let facts_by_file = &converted;
    let mut g = Graph::default();
    // Hechos por archivo ya resueltos en el inventario global de Python se
    // guardan aparte para la pasada de resolución.
    let mut alias_by_file: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();

    // Paso 1 — composición del inventario.
    for (rel, facts) in facts_by_file {
        for (name, kind, line, end) in &facts.symbols {
            let s = Symbol {
                name: name.clone(),
                kind: kind.clone(),
                file: rel.clone(),
                line: *line,
                end: *end,
            };
            let id = s.id();
            g.symbols.insert(id.clone(), s);
            g.by_file.entry(rel.clone()).or_default().push(id.clone());
            g.by_name.entry(name.clone()).or_default().push(id);
        }
        for ((line, name), bound) in &facts.locales {
            g.locales.insert(
                format!("{rel}:{line}:{name}"),
                bound.iter().cloned().collect(),
            );
        }
        if !facts.alias.is_empty() {
            alias_by_file.insert(rel.clone(), facts.alias.clone());
        }
        for (ln, mark) in &facts.branches {
            g.branches.insert(format!("{rel}:{ln}"), mark.clone());
        }
    }
    // sort estable por span ascendente: el más ajustado primero.
    let spans: BTreeMap<String, i64> = g
        .symbols
        .values()
        .map(|s| (s.id(), s.end - s.line))
        .collect();
    for lst in g.by_file.values_mut() {
        lst.sort_by_key(|sid| spans[sid]);
    }

    // Paso 2 — resolución cross-file y razones de raíz.
    for (rel, facts) in facts_by_file {
        resolve(&mut g, rel, facts, cfg, &alias_by_file);
    }
    seed_from_surfaces(&mut g, cfg);
    g
}

fn resolve(
    g: &mut Graph,
    rel: &str,
    facts: &Facts,
    cfg: &Config,
    alias_by_file: &BTreeMap<String, BTreeMap<String, String>>,
) {
    let is_root_module = cfg.is_root_dir(rel);
    // {name: id} sobre by_file ya ordenado: el último gana (el de mayor span).
    let mut index: BTreeMap<String, String> = BTreeMap::new();
    if let Some(lst) = g.by_file.get(rel) {
        for sid in lst {
            index.insert(g.symbols[sid].name.clone(), sid.clone());
        }
    }

    // Entradas efectivas: las del extractor más una vacía por símbolo sin
    // entrada. Espejo del padding de `extraction/rs.py` (el extractor Rust
    // solo emite entradas no vacías) y de `_extract` en Python (una por
    // def): sin esto, un archivo raíz cuyos símbolos no llevan atributos
    // —p. ej. `main.rs` declarado en `dirs`/`product_dirs`— no siembra
    // ninguna raíz y el producto queda invisible.
    let mut conocidas: BTreeSet<(i64, String)> = facts
        .decorators
        .iter()
        .map(|((line, name), _)| (*line, name.clone()))
        .collect();
    let mut efectivas: Vec<((i64, String), Vec<String>)> = facts.decorators.clone();
    for (name, _kind, line, _end) in &facts.symbols {
        if conocidas.insert((*line, name.clone())) {
            efectivas.push(((*line, name.clone()), Vec::new()));
        }
    }
    for ((_, name), decs) in &efectivas {
        let mut reason: Option<String> = None;
        for d in decs {
            reason = cfg.root_reason(d);
            if reason.is_some() {
                break;
            }
        }
        if reason.is_none() && is_root_module {
            reason = Some("root_module".to_string());
        }
        // `extraction/rs.py:_resolve` (T-RUST-04Q): en proyectos Rust el
        // código bajo `#[test]`/`#[cfg(test)]` es puerta de entrada aunque
        // el archivo no esté en `dirs` — la misma razón `root_module`.
        if reason.is_none() && cfg.language == "rust" && decs.iter().any(|d| d == "test") {
            reason = Some("root_module".to_string());
        }
        if let (Some(reason), Some(sid)) = (reason, index.get(name)) {
            let sid = sid.clone();
            g.roots.insert(sid.clone());
            *g.reasons.entry(reason.clone()).or_insert(0) += 1;
            g.roots_by_reason
                .entry(reason.clone())
                .or_default()
                .insert(sid.clone());
            // `test` se comporta como `root_module` para el producto
            // (T-RUST-04Q4): paridad con el puente `rs.py`, que mapeaba el
            // marcador de test a `root_module` —producto solo en dirs de
            // producto—. Las demás razones sí productizan siempre.
            if (reason != "root_module" && reason != "test") || cfg.is_product_dir(rel) {
                g.product_roots.insert(sid);
            }
        }
    }

    let alias = alias_by_file.get(rel);
    for (line, name, fuerza, lexico, path) in &facts.ref_sites {
        refer(g, rel, *line, name, *fuerza, *lexico, path, alias);
    }
}

/// Ruta calificada por trait o por tipo (`Ejecutor::titular`,
/// `relay_avisos::compromiso::Ejecutor::titular`, `Efectos::fabrica`): el
/// penúltimo segmento es el nombre del trait/tipo —en mayúscula— y el último
/// el método. Es evidencia de despacho: un local homónimo ligado por el
/// llamante (`let titular = ejecutor.titular(..)`) no la sombrea, porque lo
/// escrito no es una lectura del local sino una llamada a través del trait
/// (T-RUST-04Q4). Las rutas resueltas por módulo (penúltimo en minúscula) y
/// las peladas no califican: a esas sí las recorta el local, como siempre.
fn despacho_calificado(path: &str, name: &str) -> bool {
    if path.is_empty() || path == name {
        return false;
    }
    let mut segs = path.rsplit("::");
    match (segs.next(), segs.next()) {
        (Some(last), Some(prev)) => {
            last == name
                && prev
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_uppercase())
        }
        _ => false,
    }
}

fn refer(
    g: &mut Graph,
    rel: &str,
    line: i64,
    name: &str,
    fuerza: f64,
    lexico: bool,
    path: &str,
    alias: Option<&BTreeMap<String, String>>,
) {
    let mut targets: Option<&Vec<String>> = g.by_name.get(name);
    if targets.is_none() {
        // El alias es fallback, nunca override: solo si el nombre directo no resolvió.
        let real = alias.and_then(|a| a.get(name));
        targets = real.and_then(|r| g.by_name.get(r));
    }
    let targets = match targets {
        Some(t) if !t.is_empty() => t.clone(),
        _ => return,
    };

    let source = g.owner(rel, line);
    if let Some(src) = &source {
        // El recorte por local es para lecturas simples: una ruta calificada
        // por trait/tipo es despacho, no la lectura del local (arriba).
        if lexico && !despacho_calificado(path, name) {
            if let Some(bound) = g.locales.get(src) {
                if bound.contains(name) {
                    return;
                }
            }
        }
    }

    let unambiguous = targets.len() == 1;
    let cuota = fuerza / targets.len() as f64;
    match &source {
        Some(src) => {
            g.edges
                .entry(src.clone())
                .or_default()
                .extend(targets.iter().cloned());
            for t in &targets {
                *g.weights.entry((src.clone(), t.clone())).or_insert(0.0) += cuota;
            }
            let metodo_nativo = !lexico && is_builtin_method(name);
            if unambiguous && !metodo_nativo {
                g.strong_edges
                    .entry(src.clone())
                    .or_default()
                    .extend(targets.iter().cloned());
                g.call_order
                    .entry(src.clone())
                    .or_default()
                    .push((line, targets[0].clone()));
            }
        }
        None => {
            g.module_refs
                .entry(rel.to_string())
                .or_default()
                .extend(targets.iter().cloned());
            for t in &targets {
                *g.weights.entry((rel.to_string(), t.clone())).or_insert(0.0) += cuota;
            }
            if unambiguous {
                g.strong_module_refs
                    .entry(rel.to_string())
                    .or_default()
                    .extend(targets.iter().cloned());
            }
        }
    }
}

fn seed_from_surfaces(g: &mut Graph, cfg: &Config) {
    for (_name, objetivos) in &cfg.surfaces {
        for t in objetivos {
            let (file_of, symbol) = split_surface_target(t);
            let mut ids: BTreeSet<String> = g
                .symbols
                .values()
                .filter(|s| s.name == symbol && (file_of.is_empty() || s.file == file_of))
                .map(|s| s.id())
                .collect();
            if ids.is_empty() {
                ids = g
                    .symbols
                    .values()
                    .filter(|s| s.file == *t)
                    .map(|s| s.id())
                    .collect();
            }
            if ids.is_empty() {
                continue;
            }
            g.roots.extend(ids.iter().cloned());
            g.product_roots.extend(ids.iter().cloned());
            *g.reasons.entry("surface".to_string()).or_insert(0) += ids.len() as i64;
            g.roots_by_reason
                .entry("surface".to_string())
                .or_default()
                .extend(ids);
        }
    }
}

// ---------------------------------------------------------------- PageRank

pub const AMORTIGUACION: f64 = 0.85;
pub const ITERACIONES: usize = 60;
pub const TOLERANCIA: f64 = 1e-9;

fn is_product_file(cfg: &Config, file: &str) -> bool {
    if cfg.is_root_dir(file) && !cfg.is_product_dir(file) {
        return false;
    }
    true
}

/// Espejo de `views/heatmap.pagerank` (misma iteración, mismo tratamiento de
/// sumideros: la masa sin salida vuelve a las entradas).
pub fn pagerank(g: &Graph, cfg: &Config, d: f64, solo_producto: bool) -> BTreeMap<String, f64> {
    let nodes: Vec<String> = g
        .symbols
        .keys()
        .filter(|sid| {
            if solo_producto {
                is_product_file(cfg, &g.symbols[*sid].file)
            } else {
                true
            }
        })
        .cloned()
        .collect();
    let n = nodes.len();
    if n == 0 {
        return BTreeMap::new();
    }
    let idx: BTreeMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_str(), i))
        .collect();

    let mut outgoing: Vec<Vec<(usize, f64)>> = vec![Vec::new(); n];
    for ((origin, target), w) in &g.weights {
        let (i, j) = match (idx.get(origin.as_str()), idx.get(target.as_str())) {
            (Some(&i), Some(&j)) => (i, j),
            _ => continue,
        };
        if i == j {
            continue;
        }
        outgoing[i].push((j, *w));
    }
    for lst in outgoing.iter_mut() {
        let total: f64 = lst.iter().map(|(_, w)| *w).sum();
        if total != 0.0 {
            for (_, w) in lst.iter_mut() {
                *w /= total;
            }
        }
    }

    let mut roots: Vec<usize> = g
        .product_roots
        .iter()
        .filter_map(|r| idx.get(r.as_str()).copied())
        .collect();
    if roots.is_empty() {
        roots = g
            .roots
            .iter()
            .filter_map(|r| idx.get(r.as_str()).copied())
            .collect();
        if roots.is_empty() {
            roots = (0..n).collect();
        }
    }
    let mut p = vec![0.0f64; n];
    for &i in &roots {
        p[i] = 1.0 / roots.len() as f64;
    }

    let mut rank = p.clone();
    for _ in 0..ITERACIONES {
        let mut nuevo = vec![0.0f64; n];
        let mut colgante = 0.0f64;
        for (i, r) in rank.iter().enumerate() {
            if *r == 0.0 {
                continue;
            }
            if !outgoing[i].is_empty() {
                for &(j, w) in &outgoing[i] {
                    nuevo[j] += d * r * w;
                }
            } else {
                colgante += r;
            }
        }
        let fuga = (1.0 - d) + d * colgante;
        for i in 0..n {
            nuevo[i] += fuga * p[i];
        }
        let delta: f64 = (0..n).map(|i| (nuevo[i] - rank[i]).abs()).sum();
        rank = nuevo;
        if delta < TOLERANCIA {
            break;
        }
    }

    nodes
        .into_iter()
        .enumerate()
        .map(|(i, s)| (s, rank[i]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> Config {
        Config {
            name: String::new(),
            root: std::path::PathBuf::from("."),
            language: "python".to_owned(),
            root_decorators: BTreeSet::new(),
            route_methods: BTreeSet::new(),
            route_objects: BTreeSet::new(),
            route_object_prefixes: Vec::new(),
            root_dirs: Vec::new(),
            product_dirs: Vec::new(),
            excluded_patterns: Vec::new(),
            ignored_dirs: mcview_facts::DEFAULT_IGNORED
                .iter()
                .map(|s| s.to_string())
                .collect(),
            areas: BTreeMap::new(),
            modules: BTreeMap::new(),
            crosscutting_modules: Vec::new(),
            exclude_duplicates: Vec::new(),
            seams: toml::Value::Table(Default::default()),
            services: toml::Value::Table(Default::default()),
            observability: Vec::new(),
            transport: Vec::new(),
            locks: Vec::new(),
            surfaces: BTreeMap::new(),
            dispatch: toml::Value::Table(Default::default()),
            min_statements: 4,
            min_statements_block: 3,
            jaccard_threshold: 0.80,
        }
    }

    fn facts(symbols: &[(&str, &str, i64, i64)], refs: &[(i64, &str, f64, bool)]) -> FileFacts {
        use mcview_facts::{RefSite, SymbolFact};
        FileFacts {
            symbols: symbols
                .iter()
                .map(|(n, k, l, e)| SymbolFact {
                    name: n.to_string(),
                    kind: k.to_string(),
                    line: *l as u32,
                    end: *e as u32,
                    // T-RUST-04Q: only the Rust row resolves modules.
                    module: String::new(),
                })
                .collect(),
            ref_sites: refs
                .iter()
                .map(|(l, n, f, x)| RefSite {
                    line: *l as u32,
                    name: n.to_string(),
                    fuerza: *f,
                    lexico: *x,
                    // T-RUST-04Q: only the Rust row resolves paths.
                    path: String::new(),
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn local_sombreado_no_referencia_al_homonimo() {
        let mut f = facts(&[("foo", "function", 1, 10)], &[(3, "foo", 1.0, true)]);
        f.locales = vec![mcview_facts::LocaleScope {
            line: 1,
            name: "foo".to_string(),
            names: vec!["foo".to_string()],
        }];
        let mut map = BTreeMap::new();
        map.insert("a.py".to_string(), f);
        let g = build(&map, &test_config());
        assert!(g.edges.is_empty(), "un nombre ligado local no crea arista");
        assert!(g.weights.is_empty());
    }

    #[test]
    fn alias_es_fallback_y_metodo_builtin_se_debilita() {
        // `real` existe; el sitio usa el alias `aka` (fallback) y un atributo
        // `.replace` único que no debe entrar a strong_edges ni a call_order.
        let mut fa = facts(
            &[("caller", "function", 1, 20)],
            &[
                (2, "aka", 1.0, true),
                (3, "replace", 0.25, false),
                (4, "real", 1.0, true),
            ],
        );
        fa.alias = [("aka".to_string(), "real".to_string())].into_iter().collect();
        let fb = facts(
            &[
                ("real", "function", 1, 5),
                ("replace", "function", 6, 9),
            ],
            &[],
        );
        let mut map = BTreeMap::new();
        map.insert("a.py".to_string(), fa);
        map.insert("b.py".to_string(), fb);
        let g = build(&map, &test_config());
        let caller = "a.py:1:caller";
        let strong = g.strong_edges.get(caller).cloned().unwrap_or_default();
        assert!(strong.contains("b.py:1:real"), "alias resuelve a real: {strong:?}");
        assert!(
            !strong.contains("b.py:6:replace"),
            "método builtin no es evidencia fuerte: {strong:?}"
        );
        assert!(
            g.edges[caller].contains("b.py:6:replace"),
            "pero la arista débil queda"
        );
        assert_eq!(
            g.call_order.get(caller).cloned().unwrap_or_default(),
            vec![(2, "b.py:1:real".to_string()), (4, "b.py:1:real".to_string())]
        );
    }

    #[test]
    fn referencia_ambigua_reparte_la_cuota() {
        let fa = facts(&[("caller", "function", 1, 9)], &[(2, "dup", 1.0, true)]);
        let fb = facts(&[("dup", "function", 1, 3)], &[]);
        let fc = facts(&[("dup", "function", 1, 3)], &[]);
        let mut map = BTreeMap::new();
        map.insert("a.py".to_string(), fa);
        map.insert("b.py".to_string(), fb);
        map.insert("c.py".to_string(), fc);
        let g = build(&map, &test_config());
        assert_eq!(g.weights[&("a.py:1:caller".to_string(), "b.py:1:dup".to_string())], 0.5);
        assert_eq!(g.weights[&("a.py:1:caller".to_string(), "c.py:1:dup".to_string())], 0.5);
        assert!(!g.strong_edges.contains_key("a.py:1:caller"));
    }

    #[test]
    fn superficie_por_archivo_y_simbolo_siembra_raiz() {
        let fa = facts(
            &[("main", "function", 1, 3), ("otra", "function", 5, 7)],
            &[],
        );
        let fb = facts(&[("main", "function", 1, 3)], &[]);
        let mut map = BTreeMap::new();
        map.insert("cli.py".to_string(), fa);
        map.insert("api.py".to_string(), fb);
        let mut cfg = test_config();
        cfg.surfaces = [(
            "puerta".to_string(),
            vec!["cli.py:main".to_string()],
        )]
        .into_iter()
        .collect();
        let g = build(&map, &cfg);
        assert_eq!(
            g.roots.iter().cloned().collect::<Vec<_>>(),
            vec!["cli.py:1:main".to_string()]
        );
        assert!(g.product_roots.contains("cli.py:1:main"));
        assert_eq!(g.reasons.get("surface"), Some(&1));
    }

    #[test]
    fn archivo_raiz_sin_atributos_siembra_y_marca_producto() {
        // T-RUST-07E: el extractor Rust solo emite entradas de decoradores
        // no vacías; un `main.rs` declarado como ARCHIVO en `dirs` y en
        // `product_dirs` no siembra nada si la resolución no rellena las
        // entradas vacías por símbolo (espejo de `extraction/rs.py`).
        let fmain = facts(
            &[
                ("main", "function", 1, 5),
                ("local_helper", "function", 7, 9),
            ],
            &[],
        );
        let flib = facts(&[("helper", "function", 1, 3)], &[]);
        let mut map = BTreeMap::new();
        map.insert("crates/binapp/src/main.rs".to_string(), fmain);
        map.insert("crates/libx/src/lib.rs".to_string(), flib);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        cfg.root_dirs = vec!["crates/binapp/src/main.rs".to_string()];
        cfg.product_dirs = vec!["crates/binapp/src/main.rs".to_string()];
        let g = build(&map, &cfg);
        assert_eq!(
            g.roots.iter().cloned().collect::<Vec<_>>(),
            vec![
                "crates/binapp/src/main.rs:1:main".to_string(),
                "crates/binapp/src/main.rs:7:local_helper".to_string()
            ],
            "todo símbolo del archivo raíz es raíz root_module, haya atributos o no"
        );
        assert_eq!(
            g.product_roots, g.roots,
            "el archivo también es product_dirs"
        );
        assert_eq!(g.reasons.get("root_module"), Some(&2));
        assert!(
            g.levels()["ALIVE_PRODUCT"].contains("crates/binapp/src/main.rs:1:main"),
            "el producto se ve en los niveles"
        );
    }

    #[test]
    fn codigo_test_solo_es_raiz_en_proyectos_rust() {
        // T-RUST-04Q/T-RUST-07E: `#[test]`/`#[cfg(test)]` siembra
        // `root_module` fuera de `dirs` SOLO en la fila Rust
        // (`extraction/rs.py:_resolve`); en Python un decorador `test`
        // no es raíz (`extraction/core.py:_resolve` no tiene esa regla).
        let mut f = facts(&[("proves", "function", 1, 3)], &[]);
        f.decorators = vec![mcview_facts::DecoratorEntry {
            line: 1,
            name: "proves".to_string(),
            decorators: vec!["test".to_string()],
        }];
        let mut map = BTreeMap::new();
        map.insert("crates/libx/src/lib.rs".to_string(), f);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        let g = build(&map, &cfg);
        assert!(
            g.roots.contains("crates/libx/src/lib.rs:1:proves"),
            "en Rust, el código test es puerta de entrada"
        );
        assert!(
            !g.product_roots.contains("crates/libx/src/lib.rs:1:proves"),
            "pero no producto: está fuera de product_dirs"
        );
        cfg.language = "python".to_string();
        let g = build(&map, &cfg);
        assert!(g.roots.is_empty(), "en Python la regla test no existe");
    }
}
