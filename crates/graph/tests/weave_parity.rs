//! Paridad de `weave`/`runtime` contra el oráculo único
//! (`selfcheck/oracle_dump.py` → `crates/graph/tests/golden/weave.json`,
//! T-RUST-03E).
//!
//! El workspace sintético (backend + frontend + un rótulo que pierde la
//! deduplicación) viaja en el golden como ENTRADAS: grafo por proyecto,
//! cfg y catálogo de seams tal como `seams.detect` los produce. Este
//! test reconstruye esas entradas, corre el port y compara las SALIDAS
//! del `weave.build` real campo a campo; el censo de runtime se
//! escribe en un tempdir desde el golden y se compara contra
//! `read_rows`/`observed`/`summary` de Python.
//!
//! Tolerancias declaradas (el reporte de T-RUST-03E mide cada una):
//! * `weights`: desvío relativo ≤ 1e-9 (la cuota de seam es 1.0 exacta;
//!   el resto viene de la suma flotante por proyecto de Python).
//! * `applied_seams` y las entradas de `call_order` que cruzan de
//!   proyecto: se comparan como multiconjuntos ordenados. Python itera
//!   el dict de literales de `detect` (orden del walk); el port itera
//!   ordenado. Las entradas del MISMO proyecto sí se comparan en
//!   orden exacto.
//! * Todo lo demás (ids, archivos, niveles, resolve, cfg, censo) es
//!   exacto.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mcview_facts::Config;
use mcview_graph::runtime::{self, CensusRow};
use mcview_graph::weave::{self, ProjectInput, SeamCatalog, SEP};
use mcview_graph::{Graph, Symbol};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[derive(Deserialize)]
struct SymGolden {
    id: String,
    name: String,
    kind: String,
    file: String,
    line: i64,
    end: i64,
}

#[derive(Deserialize)]
struct WeightGolden {
    from: String,
    to: String,
    weight: f64,
}

#[derive(Deserialize)]
struct GraphGolden {
    symbols: Vec<SymGolden>,
    edges: BTreeMap<String, Vec<String>>,
    strong_edges: BTreeMap<String, Vec<String>>,
    weights: Vec<WeightGolden>,
    call_order: BTreeMap<String, Vec<(i64, String)>>,
    branches: BTreeMap<String, String>,
    roots: Vec<String>,
    product_roots: Vec<String>,
    reasons: BTreeMap<String, i64>,
    roots_by_reason: BTreeMap<String, Vec<String>>,
    module_refs: BTreeMap<String, Vec<String>>,
    strong_module_refs: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
struct CfgGolden {
    name: String,
    root_token: String,
    language: String,
    modules: BTreeMap<String, Vec<String>>,
    areas: BTreeMap<String, Vec<String>>,
    surfaces: BTreeMap<String, Vec<String>>,
    root_dirs: Vec<String>,
    product_dirs: Vec<String>,
    exclude_duplicates: Vec<String>,
    seams_len: usize,
}

#[derive(Deserialize)]
struct InputGolden {
    cfg: CfgGolden,
    catalog: SeamCatalog,
    graph: GraphGolden,
}

#[derive(Deserialize)]
struct LabelMeta {
    root_token: String,
    seams_len: usize,
}

#[derive(Deserialize)]
struct LabelsGolden {
    all: Vec<String>,
    kept: Vec<String>,
    meta: BTreeMap<String, LabelMeta>,
}

#[derive(Deserialize)]
struct AppliedGolden {
    kind: String,
    literal: String,
    from: String,
    to: String,
}

#[derive(Deserialize)]
struct ResolveGolden {
    target: String,
    ids: Vec<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct ProbeGolden {
    method: String,
    arg: String,
    result: serde_json::Value,
}

#[derive(Deserialize)]
struct ExpectedGolden {
    cfg: ExpectedCfg,
    symbols: Vec<SymGolden>,
    edges: BTreeMap<String, Vec<String>>,
    strong_edges: BTreeMap<String, Vec<String>>,
    weights: Vec<WeightGolden>,
    call_order: BTreeMap<String, Vec<(i64, String)>>,
    branches: BTreeMap<String, String>,
    product_roots: Vec<String>,
    roots_by_reason: BTreeMap<String, Vec<String>>,
    seams: Vec<(String, String)>,
    applied_seams: Vec<AppliedGolden>,
    levels: BTreeMap<String, Vec<String>>,
    by_file: BTreeMap<String, Vec<String>>,
    by_name: BTreeMap<String, Vec<String>>,
    resolve: Vec<ResolveGolden>,
    cfg_probes: BTreeMap<String, ProbeGolden>,
}

#[derive(Deserialize)]
struct ExpectedCfg {
    name: String,
    modules: BTreeMap<String, Vec<String>>,
    surfaces: BTreeMap<String, Vec<String>>,
    root: String,
}

#[derive(Deserialize)]
struct RowGolden {
    line: Option<i64>,
    t: i64,
}

#[derive(Deserialize)]
struct SummaryGolden {
    observed: usize,
    of: usize,
    pct: f64,
    window_s: i64,
}

#[derive(Deserialize)]
struct RuntimeGolden {
    census_files: BTreeMap<String, String>,
    read_rows: BTreeMap<String, BTreeMap<String, RowGolden>>,
    observed_backend: BTreeMap<String, i64>,
    summary_backend: SummaryGolden,
    observed_weave: BTreeMap<String, i64>,
    summary_weave: SummaryGolden,
}

#[derive(Deserialize)]
struct WeaveGolden {
    labels: LabelsGolden,
    inputs: BTreeMap<String, InputGolden>,
    expected: ExpectedGolden,
    runtime: RuntimeGolden,
}

fn golden() -> WeaveGolden {
    let path = repo_root().join("crates/graph/tests/golden/weave.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    serde_json::from_str(&text).expect("weave.json válido")
}

fn to_set_map(m: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, BTreeSet<String>> {
    m.iter()
        .map(|(k, v)| (k.clone(), v.iter().cloned().collect()))
        .collect()
}

fn build_graph(g: &GraphGolden) -> Graph {
    let mut graph = Graph::default();
    for s in &g.symbols {
        graph.symbols.insert(
            s.id.clone(),
            Symbol {
                name: s.name.clone(),
                kind: s.kind.clone(),
                file: s.file.clone(),
                line: s.line,
                end: s.end,
            },
        );
    }
    // by_file ordenado por span ascendente, como en `build`.
    let spans: BTreeMap<&str, i64> = graph
        .symbols
        .iter()
        .map(|(id, s)| (id.as_str(), s.end - s.line))
        .collect();
    for (id, s) in &graph.symbols {
        graph
            .by_file
            .entry(s.file.clone())
            .or_default()
            .push(id.clone());
        graph
            .by_name
            .entry(s.name.clone())
            .or_default()
            .push(id.clone());
    }
    for lst in graph.by_file.values_mut() {
        lst.sort_by_key(|sid| spans[sid.as_str()]);
    }
    graph.edges = to_set_map(&g.edges);
    graph.strong_edges = to_set_map(&g.strong_edges);
    for w in &g.weights {
        graph
            .weights
            .insert((w.from.clone(), w.to.clone()), w.weight);
    }
    graph.call_order = g.call_order.clone();
    graph.branches = g.branches.clone();
    graph.roots = g.roots.iter().cloned().collect();
    graph.product_roots = g.product_roots.iter().cloned().collect();
    graph.reasons = g.reasons.clone();
    graph.roots_by_reason = to_set_map(&g.roots_by_reason);
    graph.module_refs = to_set_map(&g.module_refs);
    graph.strong_module_refs = to_set_map(&g.strong_module_refs);
    graph
}

fn build_cfg(c: &CfgGolden) -> Config {
    let mut seams = toml::map::Map::new();
    for i in 0..c.seams_len {
        seams.insert(format!("k{i}"), toml::Value::String(String::new()));
    }
    // Nota: `seams_len` es el CONTEO que Python ve en su dict; el
    // contenido no entra al join (el catálogo viaja aparte).
    Config {
        name: c.name.clone(),
        root: PathBuf::from(&c.root_token),
        language: c.language.clone(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        plugin_entrypoints: Default::default(),
        root_dirs: c.root_dirs.clone(),
        product_dirs: c.product_dirs.clone(),
        external_dirs: Vec::new(),
        excluded_patterns: Vec::new(),
        ignored_dirs: BTreeSet::new(),
        areas: c.areas.clone(),
        modules: c.modules.clone(),
        crosscutting_modules: Vec::new(),
        exclude_duplicates: c.exclude_duplicates.clone(),
        seams: toml::Value::Table(seams),
        services: toml::Value::Table(toml::map::Map::new()),
        observability: Vec::new(),
        transport: Vec::new(),
        locks: Vec::new(),
        surfaces: c.surfaces.clone(),
        dispatch: toml::Value::Table(toml::map::Map::new()),
        min_statements: 4,
        min_statements_block: 3,
        jaccard_threshold: 0.80,
        primitives: Default::default(),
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

fn rel(a: f64, b: f64) -> f64 {
    if b != 0.0 {
        (a - b).abs() / b.abs()
    } else {
        (a - b).abs()
    }
}

fn label_of(id: &str) -> &str {
    id.split(SEP).next().unwrap_or(id)
}

#[test]
fn weave_campo_a_campo_contra_el_oraculo() {
    let g = golden();
    let exp = &g.expected;

    // Entradas: los conservados con su grafo real; el que pierde la
    // deduplicación viaja como dummy (misma raíz, cero seams) para que
    // el `build` de Rust ejerza la misma elección que Python.
    let mut projects: BTreeMap<String, ProjectInput> = BTreeMap::new();
    for label in &g.labels.all {
        match g.inputs.get(label) {
            Some(input) => {
                projects.insert(
                    label.clone(),
                    ProjectInput {
                        graph: build_graph(&input.graph),
                        cfg: build_cfg(&input.cfg),
                        catalog: input.catalog.clone(),
                    },
                );
            }
            None => {
                let meta = &g.labels.meta[label];
                projects.insert(
                    label.clone(),
                    ProjectInput {
                        graph: Graph::default(),
                        cfg: build_cfg(&CfgGolden {
                            name: label.clone(),
                            root_token: meta.root_token.clone(),
                            language: "python".to_string(),
                            modules: BTreeMap::new(),
                            areas: BTreeMap::new(),
                            surfaces: BTreeMap::new(),
                            root_dirs: Vec::new(),
                            product_dirs: Vec::new(),
                            exclude_duplicates: Vec::new(),
                            seams_len: meta.seams_len,
                        }),
                        catalog: SeamCatalog::default(),
                    },
                );
            }
        };
    }
    assert_eq!(
        weave::choose_labels(&projects),
        g.labels.kept,
        "deduplicación por raíz"
    );

    let w = weave::build(&projects);
    assert_eq!(
        w.labels(),
        g.labels.kept.iter().collect::<Vec<_>>(),
        "rótulos del weave"
    );

    // cfg compuesta.
    assert_eq!(w.cfg.name, exp.cfg.name);
    assert_eq!(w.cfg.modules, exp.cfg.modules);
    assert_eq!(w.cfg.surfaces, exp.cfg.surfaces);
    assert_eq!(w.cfg.root, exp.cfg.root);

    // símbolos.
    assert_eq!(
        w.graph.symbols.len(),
        exp.symbols.len(),
        "conteo de símbolos"
    );
    for want in &exp.symbols {
        let have = w
            .graph
            .symbols
            .get(&want.id)
            .unwrap_or_else(|| panic!("símbolo {} ausente", want.id));
        assert_eq!(have.name, want.name, "nombre de {}", want.id);
        assert_eq!(have.kind, want.kind, "kind de {}", want.id);
        assert_eq!(have.file, want.file, "file de {}", want.id);
        assert_eq!(have.line, want.line, "line de {}", want.id);
        assert_eq!(have.end, want.end, "end de {}", want.id);
    }

    // aristas.
    assert_eq!(w.graph.edges, to_set_map(&exp.edges), "edges");
    assert_eq!(
        w.graph.strong_edges,
        to_set_map(&exp.strong_edges),
        "strong_edges"
    );

    // weights con tolerancia 1e-9.
    assert_eq!(
        w.graph.weights.len(),
        exp.weights.len(),
        "conteo de weights"
    );
    let mut max_rel = 0.0f64;
    for want in &exp.weights {
        let have = w
            .graph
            .weights
            .get(&(want.from.clone(), want.to.clone()))
            .unwrap_or_else(|| panic!("weight {}->{} ausente", want.from, want.to));
        max_rel = max_rel.max(rel(*have, want.weight));
    }

    // call_order: mismo proyecto en orden exacto; cruzadas como
    // multiconjunto (Python itera el dict de detect; el port, ordenado).
    assert_eq!(
        w.graph.call_order.len(),
        exp.call_order.len(),
        "orígenes call_order"
    );
    for (origin, want_calls) in &exp.call_order {
        let have_calls = w
            .graph
            .call_order
            .get(origin)
            .unwrap_or_else(|| panic!("call_order de {origin} ausente"));
        let split = |calls: &[(i64, String)]| {
            let (mut same, mut cross): (Vec<(i64, String)>, Vec<(i64, String)>) =
                (Vec::new(), Vec::new());
            for c in calls {
                if label_of(&c.1) == label_of(origin) {
                    same.push(c.clone());
                } else {
                    cross.push(c.clone());
                }
            }
            cross.sort();
            (same, cross)
        };
        let (have_same, have_cross) = split(have_calls);
        let (want_same, want_cross) = split(want_calls);
        assert_eq!(have_same, want_same, "call_order propio de {origin}");
        assert_eq!(have_cross, want_cross, "call_order cruzado de {origin}");
    }

    assert_eq!(w.graph.branches, exp.branches, "branches");
    assert_eq!(
        w.graph.product_roots,
        exp.product_roots.iter().cloned().collect::<BTreeSet<_>>(),
        "product_roots"
    );
    assert_eq!(
        w.graph.roots_by_reason,
        to_set_map(&exp.roots_by_reason),
        "roots_by_reason"
    );
    assert_eq!(
        w.graph.seams,
        exp.seams.iter().cloned().collect::<BTreeSet<_>>(),
        "seams (markov.seam_pairs)"
    );

    let mut have_applied: Vec<(String, String, String, String)> = w
        .applied_seams
        .iter()
        .map(|s| {
            (
                s.kind.clone(),
                s.literal.clone(),
                s.from.clone(),
                s.to.clone(),
            )
        })
        .collect();
    have_applied.sort();
    let want_applied: Vec<(String, String, String, String)> = exp
        .applied_seams
        .iter()
        .map(|s| {
            (
                s.kind.clone(),
                s.literal.clone(),
                s.from.clone(),
                s.to.clone(),
            )
        })
        .collect();
    assert_eq!(have_applied, want_applied, "applied_seams");

    assert_eq!(w.levels(), &to_set_map(&exp.levels), "levels");

    let have_by_file: BTreeMap<String, Vec<String>> = w
        .graph
        .by_file
        .iter()
        .map(|(f, ids)| {
            let mut ids = ids.clone();
            ids.sort();
            (f.clone(), ids)
        })
        .collect();
    assert_eq!(&have_by_file, &exp.by_file, "by_file");
    let have_by_name: BTreeMap<String, Vec<String>> = w
        .graph
        .by_name
        .iter()
        .map(|(f, ids)| {
            let mut ids = ids.clone();
            ids.sort();
            (f.clone(), ids)
        })
        .collect();
    assert_eq!(&have_by_name, &exp.by_name, "by_name");

    for case in &exp.resolve {
        let (ids, err) = w.resolve(&case.target);
        assert_eq!(err, case.error, "error de resolve {}", case.target);
        assert_eq!(
            ids.iter().cloned().collect::<Vec<_>>(),
            case.ids,
            "ids de resolve {}",
            case.target
        );
    }

    for (name, probe) in &exp.cfg_probes {
        let have = match probe.method.as_str() {
            "module_of" => serde_json::Value::String(w.cfg.module_of(&probe.arg)),
            "area_of" => serde_json::Value::String(w.cfg.area_of(&probe.arg)),
            "is_product_dir" => serde_json::Value::Bool(w.cfg.is_product_dir(&probe.arg)),
            "is_root_dir" => serde_json::Value::Bool(w.cfg.is_root_dir(&probe.arg)),
            "excluded_from_duplicates" => {
                serde_json::Value::Bool(w.cfg.excluded_from_duplicates(&probe.arg))
            }
            other => panic!("método de sonda desconocido: {other}"),
        };
        assert_eq!(&have, &probe.result, "sonda cfg {name}");
    }

    eprintln!(
        "weave: simbolos={} edges={} seams={} weights_max_rel={max_rel:e}",
        w.graph.symbols.len(),
        w.graph.edges.len(),
        w.applied_seams.len(),
    );
    assert!(max_rel <= 1e-9, "weights supera 1e-9: {max_rel:e}");
}

#[test]
fn runtime_contra_el_oraculo() {
    let g = golden();
    let rt = &g.runtime;

    let root = std::env::temp_dir().join(format!("mcview-weave-parity-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (rel, content) in &rt.census_files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("padre")).expect("tempdir censo");
        std::fs::write(&path, content).expect("escribir censo");
    }

    let want_rows: BTreeMap<String, BTreeMap<String, CensusRow>> = rt
        .read_rows
        .iter()
        .map(|(f, names)| {
            (
                f.clone(),
                names
                    .iter()
                    .map(|(n, r)| {
                        (
                            n.clone(),
                            CensusRow {
                                line: r.line,
                                t: r.t,
                            },
                        )
                    })
                    .collect(),
            )
        })
        .collect();
    assert_eq!(runtime::read_rows(Path::new(&root)), want_rows, "read_rows");

    let backend = build_graph(&g.inputs["backend"].graph);
    let obs = runtime::observed(&backend, &root);
    assert_eq!(obs, rt.observed_backend, "observed(backend)");
    let s = runtime::summary(&backend, &obs);
    assert_eq!(s.observed, rt.summary_backend.observed);
    assert_eq!(s.of, rt.summary_backend.of);
    assert_eq!(s.pct, rt.summary_backend.pct);
    assert_eq!(s.window_s, rt.summary_backend.window_s);

    // Sobre el weave el sufijo del censo nunca calza con el archivo
    // prefijado: el algoritmo da {} y el port lo reproduce sin trato.
    let mut projects: BTreeMap<String, ProjectInput> = g
        .inputs
        .iter()
        .map(|(label, input)| {
            (
                label.clone(),
                ProjectInput {
                    graph: build_graph(&input.graph),
                    cfg: build_cfg(&input.cfg),
                    catalog: input.catalog.clone(),
                },
            )
        })
        .collect();
    // El perdedor de la deduplicación no está en `inputs`: sin él el
    // build sigue siendo el mismo weave.
    let _ = &mut projects;
    let w = weave::build(&projects);
    let obs_w = runtime::observed(&w.graph, &root);
    assert_eq!(obs_w, rt.observed_weave, "observed(weave)");
    let sw = runtime::summary(&w.graph, &obs_w);
    assert_eq!(sw.observed, rt.summary_weave.observed);
    assert_eq!(sw.of, rt.summary_weave.of);
    assert_eq!(sw.pct, rt.summary_weave.pct);
    assert_eq!(sw.window_s, rt.summary_weave.window_s);

    let _ = std::fs::remove_dir_all(&root);
    eprintln!(
        "runtime: filas={} observed_backend={} observed_weave={}",
        want_rows.len(),
        rt.observed_backend.len(),
        rt.observed_weave.len(),
    );
}
