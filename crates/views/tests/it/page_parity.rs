//! Parity tests for `page` against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test it page_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! Las páginas del golden están guardadas con el bloque del motor reemplazado por
//! `<MOTOR/>`: the embedded base64 payload is verified separately
//! against `vendor/mermaid.min.js.gz` byte for byte, and the loader
//! difiere del diseño anterior (no CDN fallback URL — the
//! acceptance forbids network references). Everything outside that
//! block —head, CSS, sections, tables, journey SVG— must match byte
//! for byte.

use mcview_golden::Golden;
use mcview_views::flow::trace;
use mcview_views::page::{
    bridge_diagram, render, render_bridges, render_sequence, BriefFlow, RENDERER_GZ,
};
use mcview_views::{
    neighbors_by_module, orient, pagerank, Bridge, Catalog, Crossing, Crossings,
    DuplicateRow, Duplicates, FlowCrossings, FlowGuard, FlowOutcome, FlowResult, Graph,
    NeighborModule, OrientBrief, ProjectConfig, StepNode, TraceOutcome, TraceResult,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::common::*;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[derive(Deserialize, Serialize)]
struct CaseOracle {
    comando: String,
    page_normalized: String,
    #[serde(default)]
    diagram: String,
}

#[derive(Deserialize, Serialize)]
struct PageOracle {
    brief: CaseOracle,
    brief_min: CaseOracle,
    bridges: CaseOracle,
    sequence: CaseOracle,
    sequence_error: CaseOracle,
}

fn oracle() -> Golden<PageOracle> {
    let path = manifest_dir().join("tests/golden/page.json");
    Golden::open(path)
}

/// Same normalization the golden applies: the motor block (from the
/// gzip script tag to `</body>`) becomes `<MOTOR/>`.
fn normalize(page: &str) -> String {
    let start = page
        .find("<script id=\"mermaid-gz\"")
        .expect("motor block present");
    let end = page.find("</body>").expect("</body> present");
    format!("{}<MOTOR/>{}", &page[..start], &page[end..])
}

fn headings(page: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = page;
    while let Some(i) = rest.find("<h2>") {
        rest = &rest[i + 4..];
        let j = rest.find("</h2>").expect("<h2> closes");
        out.push(rest[..j].to_owned());
        rest = &rest[j + 5..];
    }
    out
}

fn assert_page_eq(
    o: &mut Golden<PageOracle>,
    case: fn(&mut PageOracle) -> &mut CaseOracle,
    mine: &str,
    label: &str,
) {
    let got = normalize(mine);
    o.check_with(
        |o| &mut case(o).page_normalized,
        got,
        |expected, actual| {
            let at = actual
                .bytes()
                .zip(expected.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(actual.len().min(expected.len()));
            let lo = at.saturating_sub(80);
            panic!(
                "{label}: normalized page differs at byte {at}\n  mine: {:?}\n  orac: {:?}",
                &actual[lo..(at + 120).min(actual.len())],
                &expected[lo..(at + 120).min(expected.len())]
            );
        },
    );
    let expected = case(o.value_mut());
    assert_eq!(
        headings(mine),
        headings(&expected.page_normalized),
        "{label}: section headings"
    );
    assert_eq!(
        headings(mine).len(),
        headings(&expected.page_normalized).len(),
        "{label}: section count"
    );
    println!(
        "{label}: {} sections, normalized {} bytes identical",
        headings(mine).len(),
        expected.page_normalized.len()
    );
}

fn brief_full() -> OrientBrief {
    let mut temperatura = BTreeMap::new();
    temperatura.insert("ALIVE_PRODUCT".to_owned(), 3);
    temperatura.insert("ALIVE_PRODUCT_WEAK".to_owned(), 2);
    temperatura.insert("ALIVE_NOT_PRODUCT".to_owned(), 1);
    temperatura.insert("ALIVE_BY_NESTING".to_owned(), 1);
    temperatura.insert("DEAD_CANDIDATE".to_owned(), 0);
    temperatura.insert("ALIVE_PROVEN".to_owned(), 5);
    OrientBrief {
        target: "Demo<&>".to_owned(),
        kind: "module <x>".to_owned(),
        seam: None,
        files: vec!["demo/a.py".into(), "demo/b.py".into(), "demo/c.py".into()],
        symbols: 7,
        firm_users: 3,
        firm_users_production: 2,
        mass_pct: 3.14159,
        cohesion: 0.42,
        transversal_declarado: false,
        temperatura,
        frios: 2,
        calientes: vec![],
        incoming: vec![],
        outgoing: vec![],
        incoming_total: 0,
        outgoing_total: 0,
        incoming_ambiguous: 0,
        incoming_rest: vec![],
        outgoing_ambiguous: 0,
        duplicates: vec![DuplicateRow {
            kind: "casi".to_owned(),
            jaccard: 0.5,
            what: "viejo <gemelo>".to_owned(),
            where_: vec!["demo/a.py:1".into(), "otra/b.py:2".into()],
            generado: false,
        }],
        homonyms: vec![],
        cross_type: vec![],
        public_functions: vec![],
        candidates: vec![],
        excluded: vec![],
        symbol_targets: vec![],
        sin_definiciones: false,
        users_note: String::new(),
    }
}

fn brief_min() -> OrientBrief {
    OrientBrief {
        target: "Minimo".to_owned(),
        kind: "file".to_owned(),
        seam: None,
        files: vec![],
        symbols: 0,
        firm_users: 0,
        firm_users_production: 0,
        mass_pct: 0.0,
        cohesion: 0.05,
        transversal_declarado: false,
        temperatura: BTreeMap::new(),
        frios: 0,
        calientes: vec![],
        incoming: vec![],
        outgoing: vec![],
        incoming_total: 0,
        outgoing_total: 0,
        incoming_ambiguous: 0,
        incoming_rest: vec![],
        outgoing_ambiguous: 0,
        duplicates: vec![],
        homonyms: vec![],
        cross_type: vec![],
        public_functions: vec![],
        candidates: vec![],
        excluded: vec![],
        symbol_targets: vec![],
        sin_definiciones: false,
        users_note: String::new(),
    }
}

fn flow_full() -> (
    FlowOutcome,
    Vec<NeighborModule>,
    Vec<NeighborModule>,
    Crossings,
) {
    let result = FlowResult {
        guards: vec![FlowGuard {
            id: "g1".to_owned(),
            name: "valida <x>".to_owned(),
            loc: "seg.py:9".to_owned(),
            fraccion: 0.666,
            en: 2,
            from: 3,
        }],
        crossings: FlowCrossings::default(),
        paths: vec![
            vec![
                "entrada_web".to_owned(),
                "valida".to_owned(),
                "puerta_demo".to_owned(),
            ],
            vec![
                "cli_main".to_owned(),
                "valida".to_owned(),
                "puerta_demo".to_owned(),
            ],
        ],
        raices_que_llegan: 2,
        ..Default::default()
    };
    let usan = vec![
        NeighborModule {
            module: "Entrada <Web>".to_owned(),
            refs: 12.4,
        },
        NeighborModule {
            module: "CLI".to_owned(),
            refs: 3.6,
        },
    ];
    let depende = vec![NeighborModule {
        module: "Datos".to_owned(),
        refs: 9.5,
    }];
    let crossings = Crossings {
        entra: vec![Crossing {
            kind: "path".to_owned(),
            literal: "POST /x".to_owned(),
            project: "web".to_owned(),
            src: vec!["demo/a.py:1".into()],
            hacia: vec!["web/r.py:2".into()],
        }],
        sale: vec![Crossing {
            kind: "tool".to_owned(),
            literal: "tool_y".to_owned(),
            project: "datos".to_owned(),
            src: vec!["demo/b.py:3".into()],
            hacia: vec!["datos/s.py:4".into()],
        }],
    };
    (
        FlowOutcome::Traced(Box::new(result)),
        usan,
        depende,
        crossings,
    )
}

fn step(id: &str, name: &str, loc: &str, steps: Vec<StepNode>) -> StepNode {
    StepNode {
        id: id.to_owned(),
        name: name.to_owned(),
        loc: loc.to_owned(),
        line: None,
        steps,
        pruned: 0,
        off_path: None,
        ejecutado: None,
        repeats: None,
        times: None,
        already_told: None,
        hidden: None,
        has_loop: false,
        inside_loop: false,
    }
}

fn sequence_result() -> TraceResult {
    let mut s2 = step("s2", "procesa", "svc.py:3", vec![]);
    s2.ejecutado = Some(false);
    s2.repeats = Some(true);
    s2.times = Some(3);
    s2.pruned = 3;
    let mut s1 = step(
        "s1",
        "valida <entrada>",
        "seg.py:2",
        vec![s2, step("s3", "registra", "datos.py:4", vec![])],
    );
    s1.ejecutado = Some(true);
    let mut s5 = step("s5", "responde", "web.py:6", vec![]);
    s5.ejecutado = Some(false);
    let mut s4 = step("s4", "cruza", "web.py:5", vec![s5]);
    s4.ejecutado = Some(true);
    s4.already_told = Some("svc.py:3".to_owned());
    s4.hidden = Some(2);
    let mut root = step("s0", "arranca_demo", "app/main.py:1", vec![s1, s4]);
    root.off_path = Some(2);
    TraceResult {
        entry: "arranca_demo".to_owned(),
        steps_before_collapse: 5,
        steps: 5,
        dst: Some("destino_final".to_owned()),
        starts_at: "raiz.py:1:entry".to_owned(),
        of_candidates: 1,
        tree: root,
        en_algun_camino: None,
        runtime_observados: None,
        candidates: vec![],
        excluded: vec![],
    }
}

fn bridges_full() -> (Vec<Bridge>, BTreeMap<String, Catalog>) {
    let mk = |from: Option<&str>,
              to: Option<&str>,
              kind: &str,
              literal: &str,
              usos: usize,
              exacto: bool,
              in_product: Option<bool>,
              recurso: Option<bool>,
              compartido: Option<Vec<&str>>| Bridge {
        from: from.map(str::to_owned),
        to: to.map(str::to_owned),
        kind: kind.to_owned(),
        literal: literal.to_owned(),
        compartido_por: compartido.map(|v| v.iter().map(|s| s.to_string()).collect()),
        usos,
        exacto,
        in_product,
        contra: None,
        recurso,
    };
    let bridges = vec![
        mk(
            Some("alfa"),
            Some("beta"),
            "tool",
            "hacer_x",
            3,
            true,
            Some(true),
            None,
            None,
        ),
        mk(
            Some("alfa"),
            Some("beta"),
            "table",
            "tabla_y",
            1,
            true,
            Some(true),
            None,
            None,
        ),
        mk(
            Some("beta"),
            Some("gamma"),
            "rpc",
            "rpc_z",
            2,
            true,
            Some(false),
            None,
            None,
        ),
        mk(
            Some("gamma"),
            Some("alfa"),
            "path",
            "ruta/q",
            1,
            false,
            None,
            None,
            None,
        ),
        mk(
            None,
            None,
            "table",
            "compartida",
            5,
            true,
            None,
            Some(true),
            Some(vec!["alfa", "beta", "inventado"]),
        ),
        mk(
            Some("inventado"),
            Some("alfa"),
            "tool",
            "tool_inventada",
            4,
            true,
            Some(true),
            None,
            None,
        ),
    ];
    let catalogs: BTreeMap<String, Catalog> = ["alfa", "beta", "gamma"]
        .iter()
        .map(|n| (n.to_string(), Catalog::default()))
        .collect();
    (bridges, catalogs)
}

fn lanes() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("s1".to_owned(), "web ▸ rutas".to_owned()),
        ("s2".to_owned(), "web ▸ fondo".to_owned()),
        ("s3".to_owned(), "otro ▸ borde".to_owned()),
        ("s4".to_owned(), "web ▸ fondo".to_owned()),
        ("s5".to_owned(), "otro ▸ borde".to_owned()),
    ])
}

#[test]
fn brief_page_matches_oracle() {
    let mut o = oracle();
    let (outcome, usan, depende, crossings) = flow_full();
    let mine = render(
        &brief_full(),
        Some(BriefFlow {
            flow: &outcome,
            usan: &usan,
            depende: &depende,
            crossings: Some(&crossings),
        }),
        &o.value().brief.comando,
    );
    assert_page_eq(&mut o, |o| &mut o.brief, &mine, "brief");
    let again = render(
        &brief_full(),
        Some(BriefFlow {
            flow: &outcome,
            usan: &usan,
            depende: &depende,
            crossings: Some(&crossings),
        }),
        &o.value().brief.comando,
    );
    assert_eq!(mine, again, "brief page is deterministic");
}

#[test]
fn brief_minimal_page_matches_oracle() {
    let mut o = oracle();
    let mine = render(&brief_min(), None, &o.value().brief_min.comando);
    assert_page_eq(&mut o, |o| &mut o.brief_min, &mine, "brief_min");
}

#[test]
fn bridges_page_matches_oracle_and_invents_no_node() {
    let mut o = oracle();
    let (bridges, catalogs) = bridges_full();
    o.check(
        |o| &mut o.bridges.diagram,
        bridge_diagram(&bridges, &catalogs),
        "bridge diagram",
    );
    let mine = render_bridges(&bridges, &catalogs, &o.value().bridges.comando);
    assert_page_eq(&mut o, |o| &mut o.bridges, &mine, "bridges");
    // The invented bridge (`inventado` is not a catalog) draws nothing:
    // no node, no edge, in the diagram figure.
    let start = mine
        .find("<pre class=\"mermaid\">")
        .expect("diagram figure");
    let end = mine[start..].find("</pre>").expect("figure closes") + start;
    let drawn = &mine[start..end];
    assert!(
        !drawn.contains("inventado"),
        "invented project must not be drawn:\n{drawn}"
    );
    assert!(
        !drawn.contains("P3"),
        "only the three catalogs get nodes:\n{drawn}"
    );
    assert!(drawn.contains("DB"), "shared-state cylinder drawn");
}

/// El texto y el JSON dicen `×2` de un paso repetido; la página también (AUD-16).
#[test]
fn sequence_page_shows_the_repeat_counter() {
    let mut repetido = step("s1", "guardar", "src/b.rs:1", vec![]);
    repetido.times = Some(2);
    let mut r = sequence_result();
    r.tree = step("s0", "rep", "src/main.rs:3", vec![repetido]);
    let html = render_sequence(&TraceOutcome::Traced(Box::new(r)), "mcview", &|_| {
        "B".to_owned()
    });
    assert_eq!(html.matches("×2").count(), 1, "el contador sale una vez");
}

#[test]
fn sequence_page_matches_oracle() {
    let mut o = oracle();
    let lane_map = lanes();
    let lane_of = |sid: &str| lane_map.get(sid).cloned().unwrap_or_default();
    let mine = render_sequence(
        &TraceOutcome::Traced(Box::new(sequence_result())),
        &o.value().sequence.comando,
        &lane_of,
    );
    assert_page_eq(&mut o, |o| &mut o.sequence, &mine, "sequence");
    let err = render_sequence(
        &TraceOutcome::Error("sin camino <x>".to_owned()),
        &o.value().sequence_error.comando,
        &lane_of,
    );
    assert_page_eq(&mut o, |o| &mut o.sequence_error, &err, "sequence_error");
}

fn b64_decode(text: &str) -> Vec<u8> {
    fn val(c: u8) -> u32 {
        match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("bad base64 byte {c}"),
        }
    }
    let bytes: Vec<u8> = text
        .bytes()
        .filter(|c| *c != b'\n' && *c != b'\r')
        .collect();
    assert_eq!(bytes.len() % 4, 0, "base64 length multiple of 4");
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().filter(|c| **c == b'=').count();
        let n = chunk.iter().fold(0u32, |a, c| {
            if *c == b'=' {
                a << 6
            } else {
                (a << 6) | val(*c)
            }
        });
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    out
}

#[test]
fn embedded_renderer_is_the_versioned_asset_byte_for_byte() {
    let vendor = std::fs::read(repo_root().join("vendor/mermaid.min.js.gz"))
        .expect("vendor asset readable from the repo root");
    assert_eq!(
        RENDERER_GZ,
        vendor.as_slice(),
        "include_bytes! asset vs vendor file"
    );
    let (outcome, usan, depende, crossings) = flow_full();
    let page = render(
        &brief_full(),
        Some(BriefFlow {
            flow: &outcome,
            usan: &usan,
            depende: &depende,
            crossings: Some(&crossings),
        }),
        "mcview.py --orient Demo --flow --html",
    );
    let marker = "type=\"application/gzip-base64\">";
    let start = page.find(marker).expect("embedded payload present") + marker.len();
    let end = page[start..].find("</script>").expect("payload closes") + start;
    let decoded = b64_decode(&page[start..end]);
    assert_eq!(
        decoded, vendor,
        "base64 payload decodes to the vendor asset"
    );
    println!(
        "renderer payload: {} asset bytes, {} base64 chars",
        vendor.len(),
        end - start
    );
}

#[test]
fn pages_carry_no_network_reference() {
    let o = oracle();
    let (outcome, usan, depende, crossings) = flow_full();
    let brief = render(
        &brief_full(),
        Some(BriefFlow {
            flow: &outcome,
            usan: &usan,
            depende: &depende,
            crossings: Some(&crossings),
        }),
        &o.value().brief.comando,
    );
    let (bridges, catalogs) = bridges_full();
    let bridges_page = render_bridges(&bridges, &catalogs, &o.value().bridges.comando);
    for (label, page) in [("brief", &brief), ("bridges", &bridges_page)] {
        assert!(
            page.starts_with("<!doctype html>"),
            "{label}: doctype first"
        );
        // Every http:// on these pages is an SVG namespace identifier
        // (the DIA-02 route/neighbourhood drawings), never a fetched
        // reference — the same allowance the sequence page makes below.
        assert_eq!(
            page.matches("http://").count(),
            page.matches("http://www.w3.org/2000/svg").count(),
            "{label}: the only http:// is the SVG namespace"
        );
        assert!(!page.contains("https://"), "{label}: no https:// reference");
        assert!(!page.contains("cdn.jsdelivr"), "{label}: no CDN fallback");
    }
    // The sequence page embeds the journey SVG, whose xmlns is a
    // namespace identifier, not a fetched reference: it is the only
    // http:// string allowed, and there is no https:// at all.
    let lane_map = lanes();
    let seq = render_sequence(
        &TraceOutcome::Traced(Box::new(sequence_result())),
        &o.value().sequence.comando,
        &|sid: &str| lane_map.get(sid).cloned().unwrap_or_default(),
    );
    assert!(!seq.contains("https://"), "sequence: no https:// reference");
    assert_eq!(
        seq.matches("http://www.w3.org/2000/svg").count(),
        1,
        "sequence: the only http:// is the SVG namespace"
    );
    assert_eq!(
        seq.matches("http://").count(),
        1,
        "sequence: no other http:// reference"
    );
}

#[test]
fn brief_page_over_this_repo_is_structurally_sound() {
    let g: Graph = serde_json::from_str(
        &std::fs::read_to_string(repo_root().join("crates/facts/tests/golden/graph.json"))
            .expect("graph golden readable"),
    )
    .expect("graph golden deserializes");
    #[derive(Deserialize)]
    struct FlowGold {
        config: ProjectConfig,
        targets: BTreeMap<String, serde_json::Value>,
    }
    let flow_gold: FlowGold = serde_json::from_str(
        &std::fs::read_to_string(manifest_dir().join("tests/golden/flow.json"))
            .expect("flow golden readable"),
    )
    .expect("flow golden deserializes");
    let cfg = &flow_gold.config;
    let rank = pagerank(&g, cfg);
    let target = flow_gold
        .targets
        .values()
        .next()
        .and_then(|t| t.get("name"))
        .and_then(|n| n.as_str())
        .expect("a golden target name")
        .to_owned();
    let brief = orient(&g, cfg, &rank, &g.levels, None::<&Duplicates>, &BTreeSet::new(), &|_: &str, _: u32, _: &str| false, &target, 8)
        .unwrap_or_else(|e| panic!("orient({target}) errored: {e:?}"));
    let files: BTreeSet<String> = brief.files.iter().cloned().collect();
    let inside: BTreeSet<String> = g
        .symbols
        .iter()
        .filter(|s| files.contains(&s.file))
        .map(|s| s.id.clone())
        .collect();
    let outcome = trace(&g, cfg, &inside, &rank);
    let (usan, depende) = neighbors_by_module(&g, cfg, &inside, &files);
    let page = render(
        &brief,
        Some(BriefFlow {
            flow: &outcome,
            usan: &usan,
            depende: &depende,
            crossings: None,
        }),
        &format!("mcview.py --orient {target} --flow --html"),
    );
    assert!(
        page.starts_with("<!doctype html>"),
        "real page: doctype first"
    );
    assert!(
        !page.contains("https://"),
        "real page: no https:// reference"
    );
    assert!(page.contains("mermaid-gz"), "real page: embedded renderer");
    assert!(
        page.contains("<svg"),
        "real page: route and neighbourhood are DIA-02 drawings"
    );
    assert!(
        !page.contains("<pre class=\"mermaid\">"),
        "real page: no mermaid text figure"
    );
    let heads = headings(&page);
    assert!(
        heads.contains(&"Temperature".to_owned()),
        "real page: Temperature section"
    );
    println!(
        "real-repo page for {target}: {} sections {:?}",
        heads.len(),
        heads
    );
    if let Ok(out) = std::env::var("MCVIEW_PAGE_OUT") {
        std::fs::write(&out, &page).unwrap_or_else(|e| panic!("writing {out}: {e}"));
    }
}
