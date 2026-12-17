//! T-RUST-19BO: `--orient` «WHO USES IT» no lista archivos sin evidencia firme
//! de uso del objetivo.
//!
//! Candados del ticket:
//! (a) `a.rs` con métodos comunes y `b.rs` sin referencia a `a` ⇒ `b.rs`
//!     no aparece en la lista fuerte de vecinos de `a.rs`.
//! (b) `c.rs` con `use crate::a::Tipo; Tipo::run()` sí aparece.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use mcview_extract::extract_rust_for_path;
use mcview_facts::config::discover;
use mcview_facts::{Config, FileFacts, MethodOwner, RefSite, SymbolFact};
use mcview_graph::{build, Graph};
use std::fs;
use std::path::Path;

fn config() -> Config {
    Config {
        name: "fixture".to_owned(),
        root: PathBuf::from("."),
        language: "rust".to_owned(),
        root_decorators: BTreeSet::new(),
        route_methods: BTreeSet::new(),
        route_objects: BTreeSet::new(),
        route_object_prefixes: Vec::new(),
        plugin_entrypoints: Default::default(),
        root_dirs: Vec::new(),
        product_dirs: Vec::new(),
        external_dirs: Vec::new(),
        excluded_patterns: Vec::new(),
        ignored_dirs: BTreeSet::new(),
        areas: BTreeMap::new(),
        modules: BTreeMap::new(),
        crosscutting_modules: Vec::new(),
        exclude_duplicates: Vec::new(),
        seams: toml::Value::Table(Default::default()),
        services: toml::Value::Table(Default::default()),
        observability: Vec::new(),
        transport: Vec::new(),
        locks: Vec::new(),
        surfaces: [("bin".to_owned(), vec!["bin.rs:arrancar".to_owned()])]
            .into_iter()
            .collect(),
        dispatch: toml::Value::Table(Default::default()),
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
        latency_sinks: Default::default(),
    }
}

fn sym(name: &str, kind: &str, line: u32, end: u32) -> SymbolFact {
    SymbolFact {
        name: name.to_owned(),
        kind: kind.to_owned(),
        line,
        end,
        module: String::new(),
    }
}

fn site(line: u32, name: &str, path: &str) -> RefSite {
    RefSite {
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: true,
        path: path.to_owned(),
    }
}

fn dueno(line: u32, name: &str, owner: &str) -> MethodOwner {
    MethodOwner {
        line,
        name: name.to_owned(),
        owner: owner.to_owned(),
    }
}

fn grafo(files: &[(&str, FileFacts)]) -> Graph {
    let map: BTreeMap<String, FileFacts> = files
        .iter()
        .map(|(rel, f)| ((*rel).to_owned(), f.clone()))
        .collect();
    build(&map, &config())
}

fn symboles_en(g: &Graph, file: &str) -> BTreeSet<String> {
    g.symbols
        .values()
        .filter(|s| s.file == file)
        .map(|s| s.id())
        .collect()
}

fn aristas_fuertes_entrantes_desde(g: &Graph, destino_file: &str, desde_file: &str) -> Vec<(String, String, f64)> {
    let destinos = symboles_en(g, destino_file);
    let mut out = Vec::new();
    for ((origin, target), w) in &g.weights {
        if !destinos.contains(target) {
            continue;
        }
        let orig_file = g
            .symbols
            .get(origin)
            .map(|s| s.file.as_str())
            .unwrap_or(origin.as_str());
        if orig_file != desde_file {
            continue;
        }
        let firme = g
            .strong_edges
            .get(origin)
            .is_some_and(|ts| ts.contains(target))
            || g
                .strong_module_refs
                .get(origin)
                .is_some_and(|ts| ts.contains(target));
        if firme {
            out.push((origin.clone(), target.clone(), *w));
        }
    }
    out
}

fn fixture_abc() -> Graph {
    let a = FileFacts {
        symbols: vec![
            sym("Tipo", "type", 1, 10),
            sym("new", "function", 2, 5),
            sym("run", "function", 6, 10),
        ],
        method_owners: vec![dueno(2, "new", "Tipo"), dueno(6, "run", "Tipo")],
        ..Default::default()
    };
    let b = FileFacts {
        symbols: vec![
            sym("Otro", "type", 1, 10),
            sym("new", "function", 2, 5),
            sym("run", "function", 6, 10),
            sym("arrancar", "function", 12, 20),
        ],
        ref_sites: vec![
            site(13, "new", "Otro::new"),
            site(14, "run", "Otro::run"),
        ],
        method_owners: vec![dueno(2, "new", "Otro"), dueno(6, "run", "Otro")],
        ..Default::default()
    };
    let c = FileFacts {
        symbols: vec![sym("usar", "function", 1, 15)],
        ref_sites: vec![
            site(3, "new", "Tipo::new"),
            site(4, "run", "Tipo::run"),
        ],
        ..Default::default()
    };
    let bin = FileFacts {
        symbols: vec![sym("arrancar", "function", 1, 3)],
        ref_sites: vec![site(2, "usar", "usar")],
        ..Default::default()
    };
    grafo(&[("a.rs", a), ("b.rs", b), ("c.rs", c), ("bin.rs", bin)])
}

#[test]
fn candado_a_b_no_es_usuario_firme_de_a() {
    let g = fixture_abc();
    let fuertes = aristas_fuertes_entrantes_desde(&g, "a.rs", "b.rs");
    assert!(
        fuertes.is_empty(),
        "b.rs no debe dejar aristas firmes hacia a.rs: {fuertes:?}"
    );
}

fn recoger_rust(root: &Path, cfg: &Config, out: &mut BTreeMap<String, FileFacts>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for ent in entries.flatten() {
        let path = ent.path();
        if ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            let name = ent.file_name().to_string_lossy().into_owned();
            if cfg.ignored_dirs.contains(&name) {
                continue;
            }
            recoger_rust(&path, cfg, out);
            continue;
        }
        if path.extension().and_then(|s| s.to_str()) != Some("rs") {
            continue;
        }
        let Ok(rel) = path.strip_prefix(cfg.root.as_path()) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        if let Some(f) = extract_rust_for_path(&rel, &src) {
            out.insert(rel, f);
        }
    }
}

#[test]
fn candado_relay_reglas_no_firme_hacia_merge_cadena() {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let agent_dir = PathBuf::from(home).join("agent-relay");
    let agent = agent_dir.as_path();
    let Some(cfg_path) = discover(None, Some(agent)) else {
        return;
    };
    let Ok(mut cfg) = Config::load(&cfg_path) else {
        return;
    };
    cfg.root = agent.to_path_buf();
    let mut facts = BTreeMap::new();
    recoger_rust(agent, &cfg, &mut facts);
    let g = build(&facts, &cfg);
    let destino = "crates/relay-engine/src/merge_cadena.rs";
    let fuertes = aristas_fuertes_entrantes_desde(
        &g,
        destino,
        "crates/relay-engine/src/reglas/mod.rs",
    );
    assert!(
        fuertes.is_empty(),
        "reglas/mod.rs no debe tener aristas firmes hacia merge_cadena.rs: {fuertes:?}"
    );
    for falso in [
        "crates/relay-cli/src/cmd/away.rs",
        "crates/relay-request/src/alarmas.rs",
        "crates/relay-engine/src/lanzador/lanzar.rs",
    ] {
        let fuertes = aristas_fuertes_entrantes_desde(&g, destino, falso);
        assert!(
            fuertes.is_empty(),
            "{falso} no debe tener aristas firmes hacia merge_cadena.rs: {fuertes:?}"
        );
    }
}

#[test]
fn candado_b_c_si_es_usuario_firme_de_a() {
    let g = fixture_abc();
    let fuertes = aristas_fuertes_entrantes_desde(&g, "a.rs", "c.rs");
    assert!(
        !fuertes.is_empty(),
        "c.rs debe referenciar firmemente símbolos de a.rs: pesos={:?}",
        g.weights
            .iter()
            .filter(|((o, _), _)| g.symbols.get(o).is_some_and(|s| s.file == "c.rs"))
            .collect::<Vec<_>>()
    );
}