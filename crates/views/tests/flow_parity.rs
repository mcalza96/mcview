//! Float literals are re-parsed with the std parser (serde_json differs
//! by 1 ulp on some literals; see heatmap_parity.rs): patching is
//! per-key over the whole document in sorted-keys dump order — per
//! target: `refs` runs depende rows then usan rows, `mass_pct` runs
//! gates then targets, `fraccion` runs guards then steps, and `mass`
//! runs targets rows.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test flow_parity`; todo cambio se
//! revisa en el diff del PR.

use mcview_golden::Golden;
use mcview_views::flow::{mermaid, mermaid_sequence, trace};
use mcview_views::{
    internal_parts, neighbors_by_module, FlowCrossing, FlowCrossings, FlowGuard, FlowOutcome,
    FlowResult, Graph, InternalPart, NeighborModule, ProjectConfig,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn exact_floats(text: &str, key: &str) -> Vec<f64> {
    let pat = format!("\"{key}\": ");
    text.split(&pat)
        .skip(1)
        .map(|part| {
            let lit: String = part
                .chars()
                .take_while(|c| {
                    c.is_ascii_digit() || *c == '.' || *c == '-' || *c == 'e' || *c == '+'
                })
                .collect();
            lit.parse::<f64>()
                .unwrap_or_else(|e| panic!("float literal for {key}: {lit:?}: {e}"))
        })
        .collect()
}

fn graph() -> Graph {
    let path = repo_root().join("crates/facts/tests/golden/graph.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    let mut g: Graph =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("graph.json deserialize: {e}"));
    let weights = exact_floats(&text, "weight");
    assert_eq!(weights.len(), g.weights.len(), "weight literals vs weights");
    for (entry, w) in g.weights.iter_mut().zip(weights) {
        entry.weight = w;
    }
    let masses = exact_floats(&text, "mass");
    assert_eq!(masses.len(), g.pagerank.len(), "mass literals vs pagerank");
    for (entry, m) in g.pagerank.iter_mut().zip(masses) {
        entry.mass = m;
    }
    g
}

fn rank_of(g: &Graph) -> BTreeMap<String, f64> {
    g.pagerank.iter().map(|e| (e.id.clone(), e.mass)).collect()
}

#[derive(Clone, Deserialize, Serialize)]
struct TargetOracle {
    name: String,
    kind: String,
    files: Vec<String>,
    trace: FlowResult,
    usan: Vec<NeighborModule>,
    depende: Vec<NeighborModule>,
    parts: Vec<InternalPart>,
    mermaid_sequence: String,
    mermaid_map: String,
}

#[derive(Deserialize, Serialize)]
struct FlowOracle {
    config: ProjectConfig,
    targets: BTreeMap<String, TargetOracle>,
}

fn oracle() -> Golden<FlowOracle> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/flow.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing oracle {}: {e}", path.display()));
    let mut golden: Golden<FlowOracle> = Golden::open(path);
    let o = golden.value_mut();

    // Patch float literals in document order (sorted-keys dump; targets
    // in key order). Per target, alphabetically: depende (refs),
    // trace{gates(mass_pct), guards(fraccion), steps(fraccion),
    // targets(mass, mass_pct)}, usan (refs).
    let refs = exact_floats(&text, "refs");
    let total_refs: usize = o
        .targets
        .values()
        .map(|t| t.depende.len() + t.usan.len())
        .sum();
    assert_eq!(refs.len(), total_refs, "refs literals vs rows");
    let mut refs_iter = refs.iter();
    for t in o.targets.values_mut() {
        for row in t.depende.iter_mut() {
            row.refs = *refs_iter.next().expect("refs chunk");
        }
        // usan rows come after this target's trace block in the dump,
        // and targets are sequential blocks, so the next refs in the
        // document are this target's usan rows.
        for row in t.usan.iter_mut() {
            row.refs = *refs_iter.next().expect("refs chunk");
        }
    }

    let mass_pcts = exact_floats(&text, "mass_pct");
    let total_mp: usize = o
        .targets
        .values()
        .map(|t| t.trace.gates.len() + t.trace.targets.len())
        .sum();
    assert_eq!(mass_pcts.len(), total_mp, "mass_pct literals vs rows");
    let mut mp_iter = mass_pcts.iter();
    for t in o.targets.values_mut() {
        for row in t.trace.gates.iter_mut() {
            row.mass_pct = *mp_iter.next().expect("mass_pct chunk");
        }
        for row in t.trace.targets.iter_mut() {
            row.mass_pct = *mp_iter.next().expect("mass_pct chunk");
        }
    }

    let fraccions = exact_floats(&text, "fraccion");
    let total_fr: usize = o
        .targets
        .values()
        .map(|t| t.trace.guards.len() + t.trace.steps.len())
        .sum();
    assert_eq!(fraccions.len(), total_fr, "fraccion literals vs rows");
    let mut fr_iter = fraccions.iter();
    for t in o.targets.values_mut() {
        for row in t.trace.guards.iter_mut() {
            row.fraccion = *fr_iter.next().expect("fraccion chunk");
        }
        for row in t.trace.steps.iter_mut() {
            row.fraccion = *fr_iter.next().expect("fraccion chunk");
        }
    }

    let masses = exact_floats(&text, "mass");
    let total_m: usize = o.targets.values().map(|t| t.trace.targets.len()).sum();
    assert_eq!(masses.len(), total_m, "mass literals vs target rows");
    let mut m_iter = masses.iter();
    for t in o.targets.values_mut() {
        for row in t.trace.targets.iter_mut() {
            row.mass = *m_iter.next().expect("mass chunk");
        }
    }
    golden
}

fn files_of(g: &Graph, cfg: &ProjectConfig, t: &TargetOracle) -> BTreeSet<String> {
    match t.kind.as_str() {
        "module" => {
            let mut files: BTreeSet<String> = BTreeSet::new();
            for s in &g.symbols {
                if cfg.module_of(&s.file) == t.name {
                    files.insert(s.file.clone());
                }
            }
            files
        }
        "path" => BTreeSet::from([t.name.clone()]),
        other => panic!("unknown target kind {other:?}"),
    }
}

fn run_case(
    g: &Graph,
    cfg: &ProjectConfig,
    rank: &BTreeMap<String, f64>,
    t: &TargetOracle,
) -> (
    FlowOutcome,
    Vec<NeighborModule>,
    Vec<NeighborModule>,
    Vec<InternalPart>,
) {
    let files = files_of(g, cfg, t);
    assert_eq!(
        files.iter().cloned().collect::<Vec<String>>(),
        t.files,
        "{}: derived files vs oracle files",
        t.name
    );
    let inside: BTreeSet<String> = g
        .symbols
        .iter()
        .filter(|s| files.contains(&s.file))
        .map(|s| s.id.clone())
        .collect();
    let outcome = trace(g, cfg, &inside, rank);
    let (usan, depende) = neighbors_by_module(g, cfg, &inside, &files);
    let parts = internal_parts(&files, 5);
    (outcome, usan, depende, parts)
}

#[test]
fn flow_matches_oracle_exactly() {
    let g = graph();
    let mut o = oracle();
    let cfg = o.value().config.clone();
    let rank = rank_of(&g);
    assert_eq!(o.value().targets.len(), 2, "golden targets (check_view + fixed)");

    let keys: Vec<String> = o.value().targets.keys().cloned().collect();
    for key in keys {
        let t = o.value().targets[&key].clone();
        assert_eq!(&key, &t.name, "target key vs name");
        let (outcome, usan, depende, parts) = run_case(&g, &cfg, &rank, &t);
        let traced = match &outcome {
            FlowOutcome::Traced(r) => r.as_ref(),
            FlowOutcome::Error(e) => panic!("{key}: unexpected trace error {e}"),
        };
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().trace,
            traced.clone(),
            &format!("{key}: trace exact"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().usan,
            usan.clone(),
            &format!("{key}: neighbors_by_module (usan) exact"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().depende,
            depende.clone(),
            &format!("{key}: neighbors_by_module (depende) exact"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().parts,
            parts.clone(),
            &format!("{key}: internal_parts exact"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().mermaid_sequence,
            mermaid_sequence(&outcome, &t.name, 9),
            &format!("{key}: mermaid_sequence byte-identical"),
        );
        o.check(
            |o| &mut o.targets.get_mut(&key).unwrap().mermaid_map,
            mermaid(&outcome, &t.name, &usan, &depende, &parts),
            &format!("{key}: mermaid map byte-identical"),
        );
        // Counts, against the oracle literals (not derived from the run).
        assert_eq!(
            traced.gates.len(),
            6.min(traced.gates_total),
            "{key}: gates rows"
        );
        assert!(!traced.paths.is_empty(), "{key}: sequence paths nonempty");
        assert!(
            !traced.camino_ejemplo.is_empty(),
            "{key}: example path nonempty"
        );
    }
}

#[test]
fn flow_is_deterministic_across_two_runs() {
    let g = graph();
    let o = oracle();
    let cfg = o.value().config.clone();
    let rank = rank_of(&g);
    for (key, t) in &o.value().targets {
        let (a_out, a_usan, a_dep, a_parts) = run_case(&g, &cfg, &rank, t);
        let (b_out, b_usan, b_dep, b_parts) = run_case(&g, &cfg, &rank, t);
        assert_eq!(a_out, b_out, "{key}: trace differs between runs");
        assert_eq!(a_usan, b_usan, "{key}: usan differs between runs");
        assert_eq!(a_dep, b_dep, "{key}: depende differs between runs");
        assert_eq!(a_parts, b_parts, "{key}: parts differs between runs");
        assert_eq!(
            mermaid_sequence(&a_out, &t.name, 9),
            mermaid_sequence(&b_out, &t.name, 9),
            "{key}: sequence mermaid differs between runs"
        );
        assert_eq!(
            mermaid(&a_out, &t.name, &a_usan, &a_dep, &a_parts),
            mermaid(&b_out, &t.name, &b_usan, &b_dep, &b_parts),
            "{key}: map mermaid differs between runs"
        );
    }
}

#[test]
fn flow_error_and_crossings_shapes() {
    // Nothing from outside enters an empty target: the error dict and
    // its mermaid rendering (nickname truncates at 60 code points).
    let g = Graph::default();
    let cfg = ProjectConfig::default();
    let inside = BTreeSet::new();
    let rank = BTreeMap::new();
    let outcome = trace(&g, &cfg, &inside, &rank);
    assert_eq!(
        outcome,
        FlowOutcome::Error(
            "nothing from outside enters this target through an unambiguous \
             reference — not enough evidence to trace a flow"
                .to_owned()
        ),
        "empty target is the traceback error, not an empty route"
    );
    assert_eq!(
        mermaid_sequence(&outcome, "anything", 9),
        "flowchart LR\n  err[\"nothing from outside enters this target through an unambigu…\"]",
        "sequence mermaid of the error"
    );
    assert_eq!(
        mermaid(&outcome, "anything", &[], &[], &[]),
        "flowchart LR\n  err[\"nothing from outside enters this target through an unambigu…\"]",
        "map mermaid of the error"
    );

    // A traced result with no paths renders the placeholder too.
    let empty = FlowOutcome::Traced(Box::new(FlowResult::default()));
    assert_eq!(
        mermaid_sequence(&empty, "x", 9),
        "flowchart LR\n  err[\"no paths to trace\"]",
        "no paths to trace"
    );

    // Crossings (attached by the caller, as the CLI does) draw thick
    // edges in/out of the subgraph; oracle targets carry none.
    let mut r = FlowResult::default();
    r.paths = vec![vec!["root".to_owned(), "door".to_owned()]];
    r.crossings = FlowCrossings {
        entra: vec![FlowCrossing {
            project: "other-proj".to_owned(),
            literal: "some-literal".to_owned(),
        }],
        sale: vec![FlowCrossing {
            project: "downstream".to_owned(),
            literal: "out-literal".to_owned(),
        }],
    };
    let out = mermaid_sequence(&FlowOutcome::Traced(Box::new(r)), "target", 9);
    assert!(
        out.contains("  IN0([\"other-proj<br/><i>some-literal</i>\"])"),
        "entra crossing drawn:\n{out}"
    );
    assert!(out.contains("  IN0 ==> DENTRO"), "entra thick edge:\n{out}");
    assert!(
        out.contains("  OUT0([\"downstream<br/><i>out-literal</i>\"])"),
        "sale crossing drawn:\n{out}"
    );
    assert!(out.contains("  DENTRO ==> OUT0"), "sale thick edge:\n{out}");

    // Guards note: first three guards, percent with {:.0}.
    let mut r = FlowResult::default();
    r.paths = vec![vec!["a".to_owned(), "b".to_owned()]];
    r.guards = vec![FlowGuard {
        id: "g".to_owned(),
        name: "guardian".to_owned(),
        loc: "f.py:1".to_owned(),
        fraccion: 0.75,
        en: 3,
        from: 4,
    }];
    let out = mermaid_sequence(&FlowOutcome::Traced(Box::new(r)), "t", 9);
    assert!(
        out.contains("  GUARD[\"crosses first:<br/>guardian 75%\"]"),
        "guards note:\n{out}"
    );
}
