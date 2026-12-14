//! Espejo de `graph/weave.py`: los repositorios como UN grafo, sobre el
//! `Graph` interno ya construido por proyecto.
//!
//! No hay vista nueva: el merge expone el mismo contrato (`symbols`,
//! `strong_edges`, `product_roots`, cfg) con cada id prefijado
//! `proyecto▸id` y las costuras como aristas reales registradas en
//! `applied_seams` — una llamada probada por el AST y un literal que
//! calza entre repos no son la misma evidencia, y quien dibuja o falla
//! tiene que poder distinguirlas. Las tablas y RPCs NO se tejen: van
//! aparte como estado compartido (eso es `seams::join`, en views).
//!
//! Frontera declarada, igual que en el puerto de seams: la ENTRADA son
//! grafos ya resueltos (`build` de este crate) + `Config` + el catálogo
//! de literales de `seams.detect` por proyecto. Cargar los `.toml`,
//! extraer hechos y detectar literales es la mitad de archivos/fábrica
//! (`config`/`extract`/`views::seams`), fuera de este crate. Lo que sí
//! vive acá es todo `weave.build` menos esa mitad: deduplicar configs
//! por raíz, fusionar prefijado, unir costuras.
//!
//! Determinismo declarado: proyectos en orden de rótulo (`BTreeMap`);
//! el join itera consumidor → kind en `CALL_KINDS` → literal ORDENADO
//! → productor → locs en el orden entregado (Python itera el dict de
//! `detect`, cuyo orden es el del walk: el multiconjunto de seams y los
//! pesos son los mismos; la paridad compara ordenado, ver el test). La
//! acumulación flotante de `weights` sigue el `BTreeMap`.
//!
//! Los `levels` del weave son la UNIÓN de los niveles por proyecto
//! calculados ANTES de unir costuras (igual que Python, que los cachea
//! en `Weave.__init__`): las aristas de seam no promueven a vivo a
//! nadie. `Weave::levels` devuelve ese caché; `graph.levels()` sobre el
//! grafo fusionado recalcularía con las costuras puestas y NO es lo
//! mismo.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mcview_facts::{split_surface_target, Config};

use crate::Graph;

/// El separador de prefijo entre proyecto e id (`weave.SEP`).
pub const SEP: &str = "▸";
/// Los kinds que se unen como arista (`weave.CALL_KINDS`).
pub const CALL_KINDS: [&str; 2] = ["path", "tool"];

/// literal → locs (`"archivo:línea"`).
pub type LocMap = BTreeMap<String, Vec<String>>;
/// kind → literal → locs. La forma del catálogo de `seams.detect`.
pub type SideMap = BTreeMap<String, LocMap>;

/// El catálogo de costuras de un proyecto (la mitad que el weave lee:
/// `consumes` del consumidor y `exports` del productor; `touches`
/// entra solo para la búsqueda de literales de `resolve`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
pub struct SeamCatalog {
    #[serde(default)]
    pub exports: SideMap,
    #[serde(default)]
    pub touches: SideMap,
    #[serde(default)]
    pub consumes: SideMap,
    #[serde(default)]
    pub declarado: bool,
}

/// Una costura aplicada: el literal que unió dos repos y los símbolos
/// que contiene cada extremo, ya prefijados.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AppliedSeam {
    pub kind: String,
    pub literal: String,
    pub from: String,
    pub to: String,
}

/// Un proyecto listo para tejer: su grafo resuelto, su config y su
/// catálogo de seams.
#[derive(Debug, Clone)]
pub struct ProjectInput {
    pub graph: Graph,
    pub cfg: Config,
    pub catalog: SeamCatalog,
}

/// La `cfg` que ven las vistas: cada consulta se despacha a la `.toml`
/// del proyecto que el prefijo nombra. Sin esto, `module_of`
/// clasificaría un archivo de un repo con las líneas del otro.
#[derive(Debug, Clone)]
pub struct WeaveConfig {
    cfgs: BTreeMap<String, Config>,
    pub name: String,
    /// Módulos recompuestos con prefijo: `"backend▸Svc" -> ["svc/"]`.
    pub modules: BTreeMap<String, Vec<String>>,
    /// Superficies recompuestas, destinos prefijados incluidos: en el
    /// weave una ruta es `proyecto▸ruta`, y una puerta que apunte a una
    /// ruta desnuda no resuelve a nada.
    pub surfaces: BTreeMap<String, Vec<String>>,
    pub root: String,
}

impl WeaveConfig {
    fn new(cfgs: BTreeMap<String, Config>, name: String) -> Self {
        let mut modules: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut surfaces: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (e, c) in &cfgs {
            for (m, v) in &c.modules {
                modules.insert(format!("{e}{SEP}{m}"), v.clone());
            }
            for (s, targets) in &c.surfaces {
                surfaces.insert(
                    format!("{e}{SEP}{s}"),
                    targets.iter().map(|t| format!("{e}{SEP}{t}")).collect(),
                );
            }
        }
        WeaveConfig {
            cfgs,
            name,
            modules,
            surfaces,
            root: String::new(),
        }
    }

    fn split<'a>(&'a self, rel: &'a str) -> (Option<&'a Config>, &'a str) {
        match rel.split_once(SEP) {
            Some((label, rest)) => (self.cfgs.get(label), rest),
            None => (self.cfgs.get(rel), ""),
        }
    }

    pub fn module_of(&self, rel: &str) -> String {
        match self.split(rel) {
            (Some(cfg), rest) => {
                let label = rel.split(SEP).next().unwrap_or(rel);
                format!("{label}{SEP}{}", cfg.module_of(rest))
            }
            (None, _) => rel.to_string(),
        }
    }

    pub fn area_of(&self, rel: &str) -> String {
        match self.split(rel) {
            (Some(cfg), rest) => cfg.area_of(rest).to_string(),
            (None, _) => "core".to_string(),
        }
    }

    pub fn is_product_dir(&self, rel: &str) -> bool {
        match self.split(rel) {
            (Some(cfg), rest) => cfg.is_product_dir(rest),
            (None, _) => true,
        }
    }

    pub fn is_root_dir(&self, rel: &str) -> bool {
        match self.split(rel) {
            (Some(cfg), rest) => cfg.is_root_dir(rest),
            (None, _) => false,
        }
    }

    pub fn excluded_from_duplicates(&self, rel: &str) -> bool {
        match self.split(rel) {
            (Some(cfg), rest) => cfg.excluded_from_duplicates(rest),
            (None, _) => false,
        }
    }
}

/// El weave ya construido: el grafo fusionado (con las costuras como
/// aristas), su config compuesta y los niveles cacheados pre-join.
pub struct Weave {
    pub cfg: WeaveConfig,
    pub graph: Graph,
    pub applied_seams: Vec<AppliedSeam>,
    levels: BTreeMap<String, BTreeSet<String>>,
    projects: BTreeMap<String, ProjectInput>,
}

impl Weave {
    /// Los niveles tal como Python los cachea: unión por proyecto,
    /// sin que las costuras promuevan a nadie.
    pub fn levels(&self) -> &BTreeMap<String, BTreeSet<String>> {
        &self.levels
    }

    /// Los rótulos conservados tras la deduplicación por raíz.
    pub fn labels(&self) -> Vec<&String> {
        self.projects.keys().collect()
    }

    /// Los proyectos conservados tras la deduplicación (T-RUST-07C: el
    /// índice convierte el weave a grafo de vistas + `ProjectConfig`
    /// compuesta; las vistas no reimplementan esa unión).
    pub fn projects(&self) -> &BTreeMap<String, ProjectInput> {
        &self.projects
    }

    /// `proyecto▸target`: el target lo resuelve el resolver del propio
    /// proyecto (módulos, rutas, símbolos y literales de seam, igual
    /// que `locks._resolve` delega en `orient.resolve`) y el resultado
    /// vuelve prefijado. Reimplementar la semántica de un nombre acá
    /// sería una segunda verdad sobre qué significa un nombre.
    pub fn resolve(&self, target: &str) -> (BTreeSet<String>, Option<String>) {
        let (label, rest) = match target.split_once(SEP) {
            Some((label, rest)) => (label, Some(rest)),
            None => (target, None),
        };
        let Some(project) = self.projects.get(label).filter(|_| rest.is_some()) else {
            let names: Vec<&str> = self.projects.keys().map(String::as_str).collect();
            return (
                BTreeSet::new(),
                Some(format!(
                    "«{target}» must be «project{SEP}target». Projects: {}",
                    names.join(", ")
                )),
            );
        };
        let (ids, err) = resolve_in_project(
            &project.graph,
            &project.cfg,
            &project.catalog,
            rest.expect("filtrado arriba"),
        );
        match err {
            Some(e) => (BTreeSet::new(), Some(e)),
            None => (
                ids.iter().map(|i| format!("{label}{SEP}{i}")).collect(),
                None,
            ),
        }
    }
}

fn seams_len(cfg: &Config) -> usize {
    cfg.seams.as_table().map(|t| t.len()).unwrap_or(0)
}

/// La deduplicación por raíz de `weave.build`: por cada raíz fisíca
/// gana el rótulo que DECLARA MÁS seams (desempate alfabético), no el
/// primero alfabético — ese criterio eligió una variante sin `[seams]`
/// y dejó un repo sin junturas, medido en producción.
pub fn choose_labels(projects: &BTreeMap<String, ProjectInput>) -> Vec<String> {
    let mut by_winner: Vec<&String> = projects.keys().collect();
    by_winner.sort_by(|a, b| {
        seams_len(&projects[*b].cfg)
            .cmp(&seams_len(&projects[*a].cfg))
            .then(a.cmp(b))
    });
    let mut seen_roots: BTreeSet<PathBuf> = BTreeSet::new();
    let mut kept: Vec<String> = Vec::new();
    for label in by_winner {
        if seen_roots.insert(projects[label].cfg.root.clone()) {
            kept.push(label.clone());
        }
    }
    kept.sort();
    kept
}

/// El símbolo que CONTIENE una línea (`archivo:línea`): el más interno
/// gana — una llamada dentro de un método anidado pertenece al método,
/// no a la clase que lo envuelve. Desempate declarado: a igual línea
/// de partida, el primer id en orden `BTreeMap`.
fn symbol_at(graph: &Graph, loc: &str) -> Option<(String, i64)> {
    let (file, line) = loc.split_once(':')?;
    let n: i64 = line.parse().ok()?;
    let mut best: Option<(&String, i64)> = None;
    for (sid, s) in &graph.symbols {
        if s.file == file
            && s.line <= n
            && n <= s.end
            && best.is_none_or(|(_, start)| s.line > start)
        {
            best = Some((sid, s.line));
        }
    }
    best.map(|(sid, _)| (sid.clone(), n))
}

/// Teje los proyectos: fusiona prefijando y une las costuras que un
/// literal casa entre consumidor y productor (`path`/`tool`).
///
/// Los proyectos que pierden la deduplicación por raíz quedan fuera
/// del weave (sus grafos y catálogos se ignoran), igual que en Python.
pub fn build(projects: &BTreeMap<String, ProjectInput>) -> Weave {
    let kept: BTreeMap<String, ProjectInput> = choose_labels(projects)
        .into_iter()
        .map(|e| (e.clone(), projects[&e].clone()))
        .collect();

    let cfgs: BTreeMap<String, Config> = kept
        .iter()
        .map(|(e, p)| (e.clone(), p.cfg.clone()))
        .collect();
    let name = kept.keys().cloned().collect::<Vec<_>>().join(" + ");
    let cfg = WeaveConfig::new(cfgs, name);

    let mut graph = Graph::default();
    let mut levels: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (label, p) in &kept {
        let pre = format!("{label}{SEP}");
        let g = &p.graph;
        for (sid, s) in &g.symbols {
            let mut s2 = s.clone();
            s2.file = format!("{pre}{}", s.file);
            graph.symbols.insert(format!("{pre}{sid}"), s2);
        }
        for (file, ids) in &g.by_file {
            graph
                .by_file
                .entry(format!("{pre}{file}"))
                .or_default()
                .extend(ids.iter().map(|i| format!("{pre}{i}")));
        }
        for (n, ids) in &g.by_name {
            graph
                .by_name
                .entry(n.clone())
                .or_default()
                .extend(ids.iter().map(|i| format!("{pre}{i}")));
        }
        for (o, ds) in &g.strong_edges {
            graph
                .strong_edges
                .entry(format!("{pre}{o}"))
                .or_default()
                .extend(ds.iter().map(|d| format!("{pre}{d}")));
        }
        for (o, ds) in &g.edges {
            graph
                .edges
                .entry(format!("{pre}{o}"))
                .or_default()
                .extend(ds.iter().map(|d| format!("{pre}{d}")));
        }
        // `weights` se acarrea prefijado, no se recalcula: la masa de
        // un símbolo dentro de su proyecto no cambia porque otros repos
        // se sumen al grafo.
        for ((o, d), w) in &g.weights {
            *graph
                .weights
                .entry((format!("{pre}{o}"), format!("{pre}{d}")))
                .or_insert(0.0) += *w;
        }
        for (o, calls) in &g.call_order {
            graph.call_order.insert(
                format!("{pre}{o}"),
                calls
                    .iter()
                    .map(|(ln, d)| (*ln, format!("{pre}{d}")))
                    .collect(),
            );
        }
        for (k, v) in &g.branches {
            graph.branches.insert(format!("{pre}{k}"), v.clone());
        }
        graph
            .product_roots
            .extend(g.product_roots.iter().map(|r| format!("{pre}{r}")));
        graph
            .roots
            .extend(g.roots.iter().map(|r| format!("{pre}{r}")));
        for (reason, count) in &g.reasons {
            *graph.reasons.entry(reason.clone()).or_insert(0) += *count;
        }
        for (reason, ids) in &g.roots_by_reason {
            graph
                .roots_by_reason
                .entry(reason.clone())
                .or_default()
                .extend(ids.iter().map(|i| format!("{pre}{i}")));
        }
        for (f, ds) in &g.module_refs {
            graph
                .module_refs
                .entry(format!("{pre}{f}"))
                .or_default()
                .extend(ds.iter().map(|d| format!("{pre}{d}")));
        }
        for (f, ds) in &g.strong_module_refs {
            graph
                .strong_module_refs
                .entry(format!("{pre}{f}"))
                .or_default()
                .extend(ds.iter().map(|d| format!("{pre}{d}")));
        }
        for (k, v) in &g.locales {
            graph.locales.insert(format!("{pre}{k}"), v.clone());
        }
        for (lvl, ids) in g.levels() {
            levels
                .entry(lvl)
                .or_default()
                .extend(ids.iter().map(|i| format!("{pre}{i}")));
        }
    }

    // El join: por cada literal que un consumidor pide y un productor
    // exporta, una arista por par de extremos que resuelven a símbolo.
    let mut applied_seams: Vec<AppliedSeam> = Vec::new();
    for (consumer, input) in &kept {
        for kind in CALL_KINDS {
            let Some(literals) = input.catalog.consumes.get(kind) else {
                continue;
            };
            for (literal, locs) in literals {
                for (producer, other) in &kept {
                    if producer == consumer {
                        continue;
                    }
                    let Some(sink) = other
                        .catalog
                        .exports
                        .get(kind)
                        .and_then(|m| m.get(literal))
                        .filter(|locs| !locs.is_empty())
                    else {
                        continue;
                    };
                    for lc in locs {
                        let Some((a, line)) = symbol_at(&input.graph, lc) else {
                            continue;
                        };
                        for ld in sink {
                            let Some((b, _)) = symbol_at(&other.graph, ld) else {
                                continue;
                            };
                            let ia = format!("{consumer}{SEP}{a}");
                            let ib = format!("{producer}{SEP}{b}");
                            graph
                                .strong_edges
                                .entry(ia.clone())
                                .or_default()
                                .insert(ib.clone());
                            graph
                                .edges
                                .entry(ia.clone())
                                .or_default()
                                .insert(ib.clone());
                            // Sin cuota el otro repo queda con masa cero:
                            // el caminante cruza la costura sin cargar nada.
                            *graph.weights.entry((ia.clone(), ib.clone())).or_insert(0.0) += 1.0;
                            // La costura entra en el orden de llamada en
                            // su línea real, no al final.
                            graph
                                .call_order
                                .entry(ia.clone())
                                .or_default()
                                .push((line, ib.clone()));
                            graph.seams.insert((ia.clone(), ib.clone()));
                            applied_seams.push(AppliedSeam {
                                kind: kind.to_string(),
                                literal: literal.clone(),
                                from: ia,
                                to: ib,
                            });
                        }
                    }
                }
            }
        }
    }

    Weave {
        cfg,
        graph,
        applied_seams,
        levels,
        projects: kept,
    }
}

// ---------------------------------------------------------------------
// resolve por proyecto: el espejo de `locks._resolve` sobre
// `orient.resolve`, limitado a lo que el resultado necesita (archivos
// o símbolos exactos, o el mensaje de error). La búsqueda de literales
// de seam lee el catálogo ya detectado del proyecto — en Python
// `orient.resolve` re-detecta en el paso 4; el resultado es el mismo.

fn fold(s: &str) -> String {
    s.to_lowercase()
}

enum OrientOutcome {
    Files(BTreeSet<String>),
    Symbols(BTreeSet<String>),
    Error(String),
}

fn by_module(graph: &Graph, cfg: &Config, name: &str) -> OrientOutcome {
    let files: BTreeSet<String> = graph
        .by_file
        .keys()
        .filter(|f| cfg.module_of(f) == name)
        .cloned()
        .collect();
    OrientOutcome::Files(files)
}

fn seam_files(catalog: &SeamCatalog, obj: &str) -> BTreeSet<String> {
    let mut files: BTreeSet<String> = BTreeSet::new();
    for side in [&catalog.exports, &catalog.touches, &catalog.consumes] {
        for mapping in side.values() {
            for (lit, locs) in mapping {
                if lit == obj || lit.contains(obj) {
                    for loc in locs {
                        files.insert(loc.split(':').next().unwrap_or(loc).to_string());
                    }
                }
            }
        }
    }
    files
}

fn orient_resolve(
    graph: &Graph,
    cfg: &Config,
    catalog: &SeamCatalog,
    target: &str,
) -> OrientOutcome {
    let obj = target.trim().trim_end_matches('/');
    let plegado = fold(obj);

    // 0 — superficie declarada: lo más específico que alguien dijo.
    for (name, targets) in &cfg.surfaces {
        if fold(name) != plegado {
            continue;
        }
        let mut archivos: BTreeSet<String> = BTreeSet::new();
        let mut exactos: BTreeSet<String> = BTreeSet::new();
        for t in targets {
            match orient_resolve(graph, cfg, catalog, t) {
                OrientOutcome::Error(_) => continue,
                OrientOutcome::Files(files) => {
                    archivos.extend(files);
                    exactos.extend(
                        graph
                            .symbols
                            .iter()
                            .filter(|(_, s)| &s.name == t)
                            .map(|(sid, _)| sid.clone()),
                    );
                }
                OrientOutcome::Symbols(ids) => {
                    exactos.extend(ids.iter().cloned());
                    archivos.extend(
                        ids.iter()
                            .filter_map(|i| graph.symbols.get(i))
                            .map(|s| s.file.clone()),
                    );
                }
            }
        }
        if !exactos.is_empty() {
            return OrientOutcome::Symbols(exactos);
        }
        if !archivos.is_empty() {
            return OrientOutcome::Files(archivos);
        }
        // Declarada pero nada resolvió: sigue, como en Python.
    }

    // 0.5 — `file.py:symbol`, forma de primera clase.
    let (arch_obj, simbolo_obj) = split_surface_target(obj);
    if !arch_obj.is_empty() {
        let ids: BTreeSet<String> = graph
            .symbols
            .iter()
            .filter(|(_, s)| s.name == simbolo_obj && s.file == arch_obj)
            .map(|(sid, _)| sid.clone())
            .collect();
        if !ids.is_empty() {
            return OrientOutcome::Symbols(ids);
        }
    }

    // 1 — módulo declarado (exacto, luego por prefijo único).
    for name in cfg.modules.keys() {
        if fold(name) == plegado {
            return by_module(graph, cfg, name);
        }
    }
    let coincidencias: Vec<&String> = cfg
        .modules
        .keys()
        .filter(|n| fold(n).contains(&plegado))
        .collect();
    if coincidencias.len() == 1 {
        return by_module(graph, cfg, coincidencias[0]);
    }

    // 2 — ruta: archivo o directorio.
    let files: BTreeSet<String> = graph
        .by_file
        .keys()
        .filter(|a| *a == obj || a.starts_with(&format!("{obj}/")))
        .cloned()
        .collect();
    if !files.is_empty() {
        return OrientOutcome::Files(files);
    }

    // 3 — nombre de símbolo: orienta sobre su archivo.
    if let Some(ids) = graph.by_name.get(obj) {
        let files: BTreeSet<String> = ids
            .iter()
            .filter_map(|i| graph.symbols.get(i))
            .map(|s| s.file.clone())
            .collect();
        if !files.is_empty() {
            return OrientOutcome::Files(files);
        }
    }

    // 4 — literal de seam.
    let files = seam_files(catalog, obj);
    if !files.is_empty() {
        return OrientOutcome::Files(files);
    }

    OrientOutcome::Error(format!("did not resolve: {target}"))
}

/// `locks._resolve` sobre el grafo interno: destino declarado →
/// símbolos (los `symbol_ids` exactos si los hay; si no, todos los
/// símbolos de los archivos resueltos).
pub fn resolve_in_project(
    graph: &Graph,
    cfg: &Config,
    catalog: &SeamCatalog,
    target: &str,
) -> (BTreeSet<String>, Option<String>) {
    match orient_resolve(graph, cfg, catalog, target) {
        OrientOutcome::Error(e) => (BTreeSet::new(), Some(e)),
        OrientOutcome::Symbols(ids) => (ids, None),
        OrientOutcome::Files(files) => {
            let ids: BTreeSet<String> = graph
                .symbols
                .iter()
                .filter(|(_, s)| files.contains(&s.file))
                .map(|(sid, _)| sid.clone())
                .collect();
            if ids.is_empty() {
                // Python lee `d.get('class', '?')` y `orient.resolve`
                // nunca setea "class": el mensaje lleva siempre '?'.
                (
                    BTreeSet::new(),
                    Some(format!("«{target}» resolved to ? with no symbols")),
                )
            } else {
                (ids, None)
            }
        }
    }
}

// ---------------------------------------------------------------------
// Los dos puntos de entrada con caché de Python:
// * `mcp_server.py` — `CACHE.weave(ws_root)`: cacheado por raíz de
//   workspace, invalidado por el mtime más nuevo de cualquier árbol
//   de proyecto. Medido sin caché: ~21 s por llamada, repetido.
// * `mcview.py` — `CACHE_WEAVE()`: sin caché, `build` directo sobre
//   los configs del workspace. Acá es simplemente `build`.
// La enumeración de configs del workspace (`config.workspace_configs`)
// es compartida por ambos y vive acá porque es el insumo de los dos.

/// `config.workspace_configs`: los `mcview*.toml` de la raíz por
/// rótulo (`mcview.toml` → `principal`; `mcview.<nombre>.toml` →
/// `<nombre>`), salvo `mcview.workspace.toml`.
pub fn workspace_configs(root: &Path) -> BTreeMap<String, PathBuf> {
    let mut out: BTreeMap<String, PathBuf> = BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("mcview") && n.ends_with(".toml"))
        })
        .collect();
    paths.sort();
    for path in paths {
        let base = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .trim_end_matches(".toml")
            .to_string();
        let label = match base.split_once('.') {
            Some((_, rest)) => rest.to_string(),
            None => "principal".to_string(),
        };
        if label != "workspace" {
            out.insert(label, path);
        }
    }
    out
}

/// `mcp_server._Cache._newest`: el mtime más nuevo entre los archivos
/// `.py`/`.ts`/`.tsx`/`.astro`/`.toml` del árbol, con los directorios ignorados
/// podados. El `.toml` cuenta: editar la config también invalida.
pub fn newest_mtime(root: &Path, ignored: &BTreeSet<String>) -> f64 {
    use std::time::UNIX_EPOCH;
    let mut newest = 0.0f64;
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if !ignored.contains(&name) {
                    stack.push(path);
                }
                continue;
            }
            let fname = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if fname.ends_with(".py")
                || fname.ends_with(".ts")
                || fname.ends_with(".tsx")
                || fname.ends_with(".astro")
                || fname.ends_with(".toml")
            {
                if let Ok(meta) = entry.metadata() {
                    if let Ok(modified) = meta.modified() {
                        if let Ok(d) = modified.duration_since(UNIX_EPOCH) {
                            newest = newest.max(d.as_secs_f64());
                        }
                    }
                }
            }
        }
    }
    newest
}

/// La caché del servidor (`mcp_server.CACHE.weave`): un weave por raíz
/// de workspace, reutilizado mientras el sello no cambie.
#[derive(Default)]
pub struct WeaveCache {
    entries: BTreeMap<String, (f64, Weave)>,
}

impl WeaveCache {
    pub fn new() -> Self {
        WeaveCache::default()
    }

    /// Devuelve el weave cacheado para `ws_root` si el sello calza;
    /// si no, corre `build` una vez y lo guarda. El sello lo calcula
    /// el llamador (p. ej. con [`newest_mtime`] sobre las raíces de
    /// sus configs), que es donde viven los archivos.
    pub fn weave<F: FnOnce() -> Weave>(&mut self, ws_root: &str, stamp: f64, build: F) -> &Weave {
        match self.entries.get(ws_root) {
            Some((hit_stamp, _)) if *hit_stamp == stamp => {}
            _ => {
                let w = build();
                self.entries.insert(ws_root.to_string(), (stamp, w));
            }
        }
        &self.entries[ws_root].1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Symbol;
    use std::path::PathBuf;

    fn cfg(seams_keys: &[&str], root: &str) -> Config {
        let mut seams = toml::map::Map::new();
        for k in seams_keys {
            seams.insert(k.to_string(), toml::Value::String(String::new()));
        }
        Config {
            name: String::new(),
            root: PathBuf::from(root),
            language: "python".to_string(),
            root_decorators: BTreeSet::new(),
            route_methods: BTreeSet::new(),
            route_objects: BTreeSet::new(),
            route_object_prefixes: Vec::new(),
            root_dirs: Vec::new(),
            product_dirs: Vec::new(),
            excluded_patterns: Vec::new(),
            ignored_dirs: BTreeSet::new(),
            areas: BTreeMap::new(),
            modules: BTreeMap::new(),
            crosscutting_modules: Vec::new(),
            exclude_duplicates: Vec::new(),
            seams: toml::Value::Table(seams),
            services: toml::Value::Table(toml::map::Map::new()),
            observability: Vec::new(),
            transport: Vec::new(),
            locks: Vec::new(),
            surfaces: BTreeMap::new(),
            dispatch: toml::Value::Table(toml::map::Map::new()),
            min_statements: 4,
            min_statements_block: 3,
            jaccard_threshold: 0.80,
            primitives: Default::default(),
            // T-RUST-18U: la config real siempre trae los defectos (load
            // los suma); el helper de tests los replica a mano.
            generated_dirs: mcview_facts::generated::DEFAULT_GENERATED_DIRS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            generated_files: mcview_facts::generated::DEFAULT_GENERATED_FILES
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        }
    }

    fn sym(file: &str, name: &str, line: i64, end: i64) -> Symbol {
        Symbol {
            name: name.to_string(),
            kind: "function".to_string(),
            file: file.to_string(),
            line,
            end,
        }
    }

    fn graph_with(symbols: Vec<Symbol>) -> Graph {
        let mut g = Graph::default();
        for s in symbols {
            let id = s.id();
            g.by_file
                .entry(s.file.clone())
                .or_default()
                .push(id.clone());
            g.by_name
                .entry(s.name.clone())
                .or_default()
                .push(id.clone());
            g.symbols.insert(id, s);
        }
        g
    }

    fn project(graph: Graph, cfg: Config, catalog: SeamCatalog) -> ProjectInput {
        ProjectInput {
            graph,
            cfg,
            catalog,
        }
    }

    /// Candado con respuesta conocida: la deduplicación elige el que
    /// declara más seams (no el alfabético), desempata alfabético, y
    /// la costura une consumidor→productor con cuota 1.0 registrada
    /// en `applied_seams`, aristas y orden de llamada.
    #[test]
    fn deduplica_y_teje_con_respuesta_conocida() {
        // backendcopy pierde contra backend: misma raíz, menos seams.
        let mut projects: BTreeMap<String, ProjectInput> = BTreeMap::new();
        projects.insert(
            "backendcopy".to_string(),
            project(
                Graph::default(),
                cfg(&[], "backend"),
                SeamCatalog::default(),
            ),
        );
        projects.insert(
            "backend".to_string(),
            project(
                graph_with(vec![sym("a.py", "caller", 1, 3)]),
                cfg(&["exports_tool"], "backend"),
                {
                    let mut catalog = SeamCatalog::default();
                    catalog.consumes.insert(
                        "tool".to_string(),
                        [("retrieval__query".to_string(), vec!["a.py:2".to_string()])]
                            .into_iter()
                            .collect(),
                    );
                    catalog
                },
            ),
        );
        projects.insert(
            "frontend".to_string(),
            project(
                graph_with(vec![sym("b.py", "handler", 5, 7)]),
                cfg(&["exports_tool"], "frontend"),
                {
                    let mut catalog = SeamCatalog::default();
                    catalog.exports.insert(
                        "tool".to_string(),
                        [("retrieval__query".to_string(), vec!["b.py:6".to_string()])]
                            .into_iter()
                            .collect(),
                    );
                    catalog
                },
            ),
        );
        assert_eq!(choose_labels(&projects), vec!["backend", "frontend"]);

        let w = build(&projects);
        assert_eq!(w.cfg.name, "backend + frontend");
        assert_eq!(w.applied_seams.len(), 1);
        let seam = &w.applied_seams[0];
        assert_eq!(seam.from, "backend▸a.py:1:caller");
        assert_eq!(seam.to, "frontend▸b.py:5:handler");
        assert!(w.graph.strong_edges["backend▸a.py:1:caller"].contains("frontend▸b.py:5:handler"));
        assert_eq!(
            w.graph.weights[&(
                "backend▸a.py:1:caller".to_string(),
                "frontend▸b.py:5:handler".to_string()
            )],
            1.0
        );
        assert_eq!(
            w.graph.call_order["backend▸a.py:1:caller"],
            vec![(2, "frontend▸b.py:5:handler".to_string())]
        );
        assert!(w.graph.seams.contains(&(
            "backend▸a.py:1:caller".to_string(),
            "frontend▸b.py:5:handler".to_string()
        )));

        // resolve: formato de error exacto y prefijo al resolver.
        let (ids, err) = w.resolve("backend");
        assert!(ids.is_empty());
        assert_eq!(
            err.as_deref(),
            Some("«backend» must be «project▸target». Projects: backend, frontend")
        );
        let (ids, err) = w.resolve("frontend▸handler");
        assert_eq!(err, None);
        assert_eq!(ids, BTreeSet::from(["frontend▸b.py:5:handler".to_string()]));
    }

    /// El símbolo que contiene la línea es el más interno, y un loc
    /// sin línea válida no resuelve.
    #[test]
    fn symbol_at_el_mas_interno() {
        let g = graph_with(vec![
            Symbol {
                name: "Cls".to_string(),
                kind: "class".to_string(),
                file: "a.py".to_string(),
                line: 1,
                end: 20,
            },
            sym("a.py", "method", 5, 9),
        ]);
        assert_eq!(
            symbol_at(&g, "a.py:7").map(|x| x.0),
            Some("a.py:5:method".to_string())
        );
        assert_eq!(
            symbol_at(&g, "a.py:2").map(|x| x.0),
            Some("a.py:1:Cls".to_string())
        );
        assert_eq!(symbol_at(&g, "a.py:99"), None);
        assert_eq!(symbol_at(&g, "a.py:x"), None);
        assert_eq!(symbol_at(&g, "a.py"), None);
    }

    /// La caché del servidor: mismo sello reutiliza sin reconstruir;
    /// sello nuevo reconstruye una vez.
    #[test]
    fn cache_reutiliza_con_mismo_sello() {
        let mut cache = WeaveCache::new();
        let builds = std::cell::Cell::new(0);
        let mk = |builds: &std::cell::Cell<i32>| {
            builds.set(builds.get() + 1);
            build(&BTreeMap::new())
        };
        let primero = cache.weave("ws", 1.0, || mk(&builds)).graph.symbols.len();
        let segundo = cache.weave("ws", 1.0, || mk(&builds)).graph.symbols.len();
        assert_eq!((primero, segundo, builds.get()), (0, 0, 1));
        let _ = cache.weave("ws", 2.0, || mk(&builds));
        assert_eq!(builds.get(), 2);
        let _ = cache.weave("otro-ws", 2.0, || mk(&builds));
        assert_eq!(builds.get(), 3);
    }
}
