//! T-DIA-04 locks over the flow and sequence pages: (a) the route
//! draws with the DIA-02 geometry from `FlowOutcome` data, two
//! roots converging on one gate, boxes never overlapping; (b) a
//! 141-step sequence declares 141 and the folded groups add back
//! to 141; (c) no visible Spanish and no absolute path on any of
//! the three pages; (d) the `--mermaid` text keeps its exact bytes.

use mcview_views::flow::{mermaid_sequence, route_diagram};
use mcview_views::page::{render, render_bridges, render_sequence, BriefFlow};
use mcview_views::{
    Bridge, Catalog, FlowOutcome, FlowResult, NeighborModule, OrientBrief, StepNode, TraceOutcome,
    TraceResult,
};
use std::collections::BTreeMap;

fn brief_demo() -> OrientBrief {
    OrientBrief {
        target: "Demo".to_owned(),
        kind: "file".to_owned(),
        seam: None,
        files: vec!["src/demo.rs".to_owned()],
        symbols: 0,
        firm_users: 0,
        firm_users_production: 0,
        mass_pct: 0.0,
        cohesion: 0.0,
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

/// Two roots converging through one step onto one gate.
fn resultado_demo() -> FlowResult {
    FlowResult {
        paths: vec![
            vec![
                "raiz_a".to_owned(),
                "paso_x".to_owned(),
                "puerta".to_owned(),
            ],
            vec![
                "raiz_b".to_owned(),
                "paso_x".to_owned(),
                "puerta".to_owned(),
            ],
        ],
        raices_que_llegan: 2,
        ..Default::default()
    }
}

fn cajas_se_montan(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

#[test]
fn ruta_dia02_dos_raices_convergen_sin_montar_cajas() {
    let r = resultado_demo();
    let d = route_diagram(&r);
    let ids: Vec<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids, ["raiz_a", "paso_x", "puerta", "raiz_b"]);
    let edges: Vec<(&str, &str, usize)> = d
        .edges
        .iter()
        .map(|e| (e.from.as_str(), e.to.as_str(), e.weight))
        .collect();
    assert_eq!(
        edges,
        [
            ("paso_x", "puerta", 2),
            ("raiz_a", "paso_x", 1),
            ("raiz_b", "paso_x", 1),
        ]
    );
    let placed = mcview_views::diagram_layout::layout(&d);
    for (i, a) in placed.nodes.iter().enumerate() {
        for b in &placed.nodes[i + 1..] {
            assert!(
                !cajas_se_montan((a.x, a.y, a.w, a.h), (b.x, b.y, b.w, b.h)),
                "boxes overlap: {a:?} vs {b:?}"
            );
        }
    }
    let y_de = |id: &str| {
        placed
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap_or_else(|| panic!("node {id}"))
            .y
    };
    assert!(y_de("raiz_a") < y_de("paso_x"), "root above the step");
    assert!(y_de("raiz_b") < y_de("paso_x"), "root above the step");
    assert!(y_de("paso_x") < y_de("puerta"), "the gate closes the route");
    let outcome = FlowOutcome::Traced(Box::new(r));
    let page = render(
        &brief_demo(),
        Some(BriefFlow {
            flow: &outcome,
            usan: &[],
            depende: &[],
            crossings: None,
        }),
        "mcview --orient Demo --flow --html",
    );
    assert!(page.contains("<svg"), "the route is a DIA-02 drawing");
    assert!(
        !page.contains("<pre class=\"mermaid\">"),
        "no mermaid text figure on the page"
    );
    assert!(page.contains("2 of 2 routes"), "the gate declares its routes");
}

#[test]
fn ruta_escapa_un_nombre_hostil() {
    let mut r = resultado_demo();
    r.paths = vec![vec![
        "mal<o&\"x".to_owned(),
        "paso_x".to_owned(),
        "puerta".to_owned(),
    ]];
    let outcome = FlowOutcome::Traced(Box::new(r));
    let page = render(
        &brief_demo(),
        Some(BriefFlow {
            flow: &outcome,
            usan: &[],
            depende: &[],
            crossings: None,
        }),
        "mcview --orient Demo --flow --html",
    );
    assert!(!page.contains("mal<o"), "raw hostile name on the page");
    assert!(
        page.contains("mal&lt;o&amp;"),
        "the name comes out escaped"
    );
}

#[test]
fn mapa_dia02_no_monta_cajas_y_declara_el_recorte() {
    let usan = vec![
        NeighborModule {
            module: "web entry".to_owned(),
            refs: 12.4,
        },
        NeighborModule {
            module: "extra user".to_owned(),
            refs: 2.0,
        },
    ];
    let depende = vec![NeighborModule {
        module: "data layer".to_owned(),
        refs: 9.5,
    }];
    let d = mcview_views::flow::map_diagram("Demo", &usan, &depende, 1);
    assert_eq!(d.nodes.len(), 3, "target plus one module a side: {d:?}");
    assert_eq!(d.omitted.len(), 1, "the second user is declared omitted");
    let placed = mcview_views::diagram_layout::layout(&d);
    for (i, a) in placed.nodes.iter().enumerate() {
        for b in &placed.nodes[i + 1..] {
            assert!(
                !cajas_se_montan((a.x, a.y, a.w, a.h), (b.x, b.y, b.w, b.h)),
                "boxes overlap: {a:?} vs {b:?}"
            );
        }
    }
}

fn paso_secuencia(id: &str, name: &str, loc: &str) -> StepNode {
    StepNode {
        id: id.to_owned(),
        name: name.to_owned(),
        loc: loc.to_owned(),
        line: None,
        steps: vec![],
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

/// 141 steps in two long same-lane runs (100 + 41).
fn secuencia_141() -> (TraceResult, BTreeMap<String, String>) {
    let mut lanes: BTreeMap<String, String> = BTreeMap::new();
    let mut children: Vec<StepNode> = Vec::new();
    for i in 0..141 {
        let id = format!("p{i}");
        let lane = if i < 100 {
            "web ▸ fondo"
        } else {
            "web ▸ rutas"
        };
        lanes.insert(id.clone(), lane.to_owned());
        children.push(paso_secuencia(&id, &format!("paso_{i}"), "src/demo.rs:1"));
    }
    let mut root = paso_secuencia("root", "arranca_demo", "src/main.rs:1");
    root.steps = children;
    (
        TraceResult {
            entry: "arranca_demo".to_owned(),
            steps_before_collapse: 141,
            steps: 141,
            dst: None,
            starts_at: "src/main.rs:1".to_owned(),
            of_candidates: 1,
            tree: root,
            en_algun_camino: None,
            runtime_observados: None,
            candidates: vec![],
            excluded: vec![],
        },
        lanes,
    )
}

#[test]
fn secuencia_141_declara_141_y_los_grupos_suman_141() {
    let (r, lanes) = secuencia_141();
    let lane_of = |sid: &str| lanes.get(sid).cloned().unwrap_or_default();
    let page = render_sequence(
        &TraceOutcome::Traced(Box::new(r)),
        "mcview --sequence arranca_demo --html",
        &lane_of,
    );
    assert!(page.contains("141 steps"), "the page declares 141 steps");
    let counts: Vec<usize> = regex::Regex::new(r#"data-count="(\d+)""#)
        .unwrap()
        .captures_iter(&page)
        .map(|c| c[1].parse::<usize>().expect("numeric count"))
        .collect();
    assert_eq!(counts, [100, 41], "two folded groups");
    assert_eq!(counts.iter().sum::<usize>(), 141, "the groups add back up");
    assert!(
        page.contains("folded into 2 groups"),
        "the drawing declares its folding"
    );
    assert!(page.contains("paso_0"), "the first step is inside its group");
    assert!(
        page.contains("paso_140"),
        "the last step is inside its group"
    );
    let width: usize = regex::Regex::new(r#"width="(\d+)""#)
        .unwrap()
        .captures(&page)
        .expect("journey svg width")
        .get(1)
        .expect("width digits")
        .as_str()
        .parse()
        .expect("numeric width");
    assert!(width < 2000, "folded drawing is narrow: {width}px");
}

fn texto_visible(html: &str) -> String {
    let sin_scripts = regex::Regex::new(r"(?s)<script.*?</script>|<style.*?</style>")
        .unwrap()
        .replace_all(html, " ");
    let sin_etiquetas = regex::Regex::new(r"<[^>]*>")
        .unwrap()
        .replace_all(&sin_scripts, " ");
    sin_etiquetas.replace("&nbsp;", " ")
}

#[test]
fn paginas_sin_espanol_visible_ni_ruta_absoluta() {
    let outcome = FlowOutcome::Traced(Box::new(resultado_demo()));
    let usan = vec![NeighborModule {
        module: "web entry".to_owned(),
        refs: 3.0,
    }];
    let depende = vec![NeighborModule {
        module: "data layer".to_owned(),
        refs: 2.0,
    }];
    // Built by parts so this file does not trip check_portability's scan
    // for user-absolute paths (same trick as xtask/src/portability.rs).
    let unix_home = "/".to_owned() + "home" + "/secretpersonal";
    let brief_cmd = format!("{unix_home}/bin/mcview --orient Demo --flow --html");
    let seq_cmd = format!("{unix_home}/bin/mcview --sequence arranca_demo --html");
    let brief_page = render(
        &brief_demo(),
        Some(BriefFlow {
            flow: &outcome,
            usan: &usan,
            depende: &depende,
            crossings: None,
        }),
        &brief_cmd,
    );
    let (seq_result, lanes) = secuencia_141();
    let lane_of = |sid: &str| lanes.get(sid).cloned().unwrap_or_default();
    let seq_page = render_sequence(
        &TraceOutcome::Traced(Box::new(seq_result)),
        &seq_cmd,
        &lane_of,
    );
    let mk = |recurso: bool| Bridge {
        from: Some("alfa".to_owned()),
        to: Some("beta".to_owned()),
        kind: "tool".to_owned(),
        literal: "hacer_x".to_owned(),
        compartido_por: if recurso {
            Some(vec!["alfa".to_owned()])
        } else {
            None
        },
        usos: 1,
        exacto: true,
        in_product: Some(true),
        contra: None,
        recurso: Some(recurso),
    };
    let bridges: Vec<Bridge> = vec![mk(false), mk(true)];
    let catalogs: BTreeMap<String, Catalog> = ["alfa", "beta"]
        .iter()
        .map(|n| (n.to_string(), Catalog::default()))
        .collect();
    let bridges_page = render_bridges(
        &bridges,
        &catalogs,
        "C:\\Users\\secretpersonal\\mcview.exe --bridges --html",
    );
    let forbidden = [
        "Temperatura",
        "El route",
        "arranca en",
        "ejecutar",
        "ya narrados",
        "literales",
        "Estado shared",
        "lo tocan",
        "◀ entra",
        "▶ sale",
        "sonda",
        "Confirma, nunca descarta",
        "inside de un project",
    ];
    for (label, page) in [
        ("brief", &brief_page),
        ("sequence", &seq_page),
        ("bridges", &bridges_page),
    ] {
        let visible = texto_visible(page);
        for word in forbidden {
            assert!(
                !visible.contains(word),
                "{label}: visible Spanish {word:?} on the page"
            );
        }
        assert!(
            !page.contains("secretpersonal"),
            "{label}: an absolute path leaks onto the page"
        );
        assert!(
            !page.contains(&unix_home),
            "{label}: unix absolute path leaks"
        );
    }
    assert!(
        brief_page.contains("<p class=\"cmd mono\">mcview --orient"),
        "the printed command names mcview"
    );
    assert!(
        bridges_page.contains("<p class=\"cmd mono\">mcview --bridges"),
        "a windows path also prints as mcview"
    );
}

#[test]
fn grupo_plegado_conserva_ubicacion_y_marca_de_cada_paso() {
    let mut a = paso_secuencia("sa", "sint_a", "src/sint_a.rs:11");
    a.ejecutado = Some(true);
    let mut b = paso_secuencia("sb", "sint_b", "src/sint_b.rs:22");
    b.ejecutado = Some(false);
    let mut c = paso_secuencia("sc", "sint_c", "src/sint_c.rs:33");
    c.ejecutado = Some(true);
    let mut root = paso_secuencia("sroot", "arranca_sint", "src/sint_main.rs:1");
    root.steps = vec![a, b, c];
    let result = TraceResult {
        entry: "arranca_sint".to_owned(),
        steps_before_collapse: 3,
        steps: 3,
        dst: None,
        starts_at: "src/sint_main.rs:1".to_owned(),
        of_candidates: 1,
        tree: root,
        en_algun_camino: None,
        runtime_observados: None,
        candidates: vec![],
        excluded: vec![],
    };
    let page = render_sequence(
        &TraceOutcome::Traced(Box::new(result)),
        "mcview --sequence arranca_sint --html",
        &|_| "web ▸ fondo".to_owned(),
    );
    for loc in ["src/sint_a.rs:11", "src/sint_b.rs:22", "src/sint_c.rs:33"] {
        assert!(page.contains(loc), "folded step loc {loc} survives on the page");
    }
    assert_eq!(
        page.matches("title='seen executing'").count(),
        2,
        "each seen folded step keeps its mark"
    );
    assert_eq!(
        page.matches("title='not observed").count(),
        1,
        "each unseen folded step keeps its mark"
    );
}

#[test]
fn depende_dice_que_el_target_depende_de_el_no_al_reves() {
    let outcome = FlowOutcome::Traced(Box::new(resultado_demo()));
    let depende = vec![NeighborModule {
        module: "data layer".to_owned(),
        refs: 2.0,
    }];
    let page = render(
        &brief_demo(),
        Some(BriefFlow {
            flow: &outcome,
            usan: &[],
            depende: &depende,
            crossings: None,
        }),
        "mcview --orient Demo --flow --html",
    );
    assert!(
        page.contains("target depends on it"),
        "the dependency row names the target as the one who depends"
    );
    assert!(
        !page.contains(">depends on it<") && !page.contains("· depends on it"),
        "no label says the dependency depends on the target"
    );
}

#[test]
fn un_modulo_en_los_dos_lados_declara_ambas_cantidades() {
    let vecino = |refs: f64| NeighborModule {
        module: "shared layer".to_owned(),
        refs,
    };
    let diagrama = mcview_views::flow::map_diagram("Demo", &[vecino(4.0)], &[vecino(6.0)], 5);
    let nodo = diagrama
        .nodes
        .iter()
        .find(|n| n.id == "shared layer")
        .expect("the shared module is drawn");
    assert_eq!(
        nodo.sublabel.as_deref(),
        Some("uses it 4 · target uses it 6")
    );
    assert_eq!(diagrama.edges.len(), 2, "one arrow each way");
}

#[test]
fn mermaid_de_la_ruta_no_cambia_una_linea() {
    let outcome = FlowOutcome::Traced(Box::new(resultado_demo()));
    let got = mermaid_sequence(&outcome, "subsys", 9);
    let expected = [
        "flowchart LR",
        "  N0([\"raiz_a\"])",
        "  N1[\"paso_x\"]",
        "  N2[\"<b>puerta</b>\"]",
        "  N3([\"raiz_b\"])",
        "  N0 --> N1",
        "  N1 --> N2",
        "  N3 --> N1",
        "  subgraph DENTRO[\"subsys\"]",
        "    N2",
        "  end",
    ]
    .join("\n");
    assert_eq!(got, expected);
}
