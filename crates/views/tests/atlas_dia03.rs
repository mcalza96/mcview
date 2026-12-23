//! T-DIA-03 locks: (a) the DIA-02 geometry holds at the atlas module
//! level, embedded in the canvas page; (b) a product module whose tests
//! are the majority does not come out `ALIVE_NOT_PRODUCT` (its colour
//! is the dominant level without tests, and the excluded count is what
//! the page's tooltip reads off `symbols` minus the counted statuses);
//! (c) no visible Spanish text on the page. (d) is `pagina_dom.rs`.

mod common;

use mcview_views::atlas::{build, build_excluding_tests};
use mcview_views::canvas::{page_datos, page_datos_dia};
use mcview_views::diagram::{Diagram, DiagramEdge, DiagramNode, EdgeKind};
use mcview_views::diagram_layout::layout;
use mcview_views::graph::{Graph, Symbol};
use mcview_views::ProjectConfig;
use std::collections::{BTreeMap, BTreeSet};

fn simbolo_mk(id: &str, name: &str, file: &str) -> Symbol {
    Symbol {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: "function".to_owned(),
        file: file.to_owned(),
        line: 1,
        end: 9,
    }
}

fn proyecto_mk() -> ProjectConfig {
    ProjectConfig {
        modules: [
            ("Prod".to_owned(), vec!["prod/".to_owned()]),
            ("Otro".to_owned(), vec!["otro/".to_owned()]),
        ]
        .into_iter()
        .collect(),
        ..ProjectConfig::default()
    }
}

/// Prod: 2 product symbols `ALIVE_PRODUCT`, 3 test symbols (same file)
/// `ALIVE_NOT_PRODUCT`; Otro: 1 product symbol. Tests are named
/// `prueba_*`, which is the predicate the CLI builds from the facts.
fn grafo_prod() -> Graph {
    Graph {
        symbols: vec![
            simbolo_mk("p1", "real_a", "prod/x.rs"),
            simbolo_mk("p2", "real_b", "prod/x.rs"),
            simbolo_mk("p3", "prueba_a", "prod/x.rs"),
            simbolo_mk("p4", "prueba_b", "prod/x.rs"),
            simbolo_mk("p5", "prueba_c", "prod/x.rs"),
            simbolo_mk("o1", "vecino", "otro/y.rs"),
        ],
        strong_edges: BTreeMap::from([("p1".to_owned(), vec!["o1".to_owned()])]),
        call_order: BTreeMap::from([("p1".to_owned(), vec![(3, "o1".to_owned())])]),
        ..Graph::default()
    }
}

fn estatus_mk(g: &Graph) -> BTreeMap<String, String> {
    g.symbols
        .iter()
        .map(|s| {
            let st = if s.name.starts_with("prueba_") {
                "ALIVE_NOT_PRODUCT"
            } else {
                "ALIVE_PRODUCT"
            };
            (s.id.clone(), st.to_owned())
        })
        .collect()
}

fn rango_mk(g: &Graph) -> BTreeMap<String, f64> {
    g.symbols.iter().map(|s| (s.id.clone(), 1.0)).collect()
}

fn dominante_de(conteos: &BTreeMap<String, usize>) -> &str {
    conteos
        .iter()
        .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
        .map(|(k, _)| k.as_str())
        .unwrap_or("")
}

/// (b): without the filter Prod's tests win the colour; excluding them
/// the product symbols dominate, `symbols` still counts everything,
/// and the set-aside count is `symbols` minus what `statuses` counted.
#[test]
fn el_color_del_modulo_deja_los_tests_aparte() {
    let g = grafo_prod();
    let cfg = proyecto_mk();
    let st = estatus_mk(&g);
    let rank = rango_mk(&g);
    let roots: BTreeSet<String> = ["p1".to_owned(), "o1".to_owned()].into_iter().collect();
    let es_test = |_: &str, _: u32, name: &str| name.starts_with("prueba_");

    let con_tests = build(&g, &cfg, &rank, &st, &roots, None, None, "layer");
    let nodo_con = con_tests
        .levels
        .module_
        .nodes
        .iter()
        .find(|n| n.id == "Prod")
        .expect("modulo Prod");
    assert_eq!(
        dominante_de(nodo_con.statuses.as_ref().expect("conteos")),
        "ALIVE_NOT_PRODUCT",
        "control: sin el filtro ganan los tests"
    );

    let sin_tests =
        build_excluding_tests(&g, &cfg, &rank, &st, &roots, None, None, "layer", &es_test);
    let nodo = sin_tests
        .levels
        .module_
        .nodes
        .iter()
        .find(|n| n.id == "Prod")
        .expect("modulo Prod");
    let conteos = nodo.statuses.as_ref().expect("conteos sin tests");
    assert_eq!(dominante_de(conteos), "ALIVE_PRODUCT");
    assert_eq!(conteos.get("ALIVE_NOT_PRODUCT"), None);
    assert_eq!(nodo.symbols, Some(6 - 1), "symbols cuenta tambien los tests");
    let contados: usize = conteos.values().sum();
    assert_eq!(nodo.symbols.unwrap() - contados, 3, "excluded (tests) en el tooltip");

    // The file level keeps every symbol counted (module-only change).
    let archivo = sin_tests
        .levels
        .file
        .nodes
        .iter()
        .find(|n| n.id == "prod/x.rs")
        .expect("archivo prod/x.rs");
    assert_eq!(
        archivo.statuses.as_ref().expect("conteos archivo").get("ALIVE_NOT_PRODUCT"),
        Some(&3)
    );

    // The page carries the filtered counts and the excluded line.
    let datos = serde_json::to_string(&sin_tests).unwrap();
    let pagina = page_datos("demo", &datos);
    assert!(pagina.contains("excluded (tests)"), "la pagina dice cuantos quedaron aparte");
    assert!(pagina.contains("← back"), "boton volver en ingles");
    assert!(pagina.contains(">theme<"), "boton tema en ingles");
    assert!(pagina.contains("wheel = zoom"), "pista en ingles");
    assert!(pagina.contains("connections"), "conteo de conexiones en ingles");
    for visible in [
        "← volver",
        "conexiones",
        "rueda = zoom",
        "arrastrar = mover",
        ">tema<",
        "mass de uso",
        "ocultar ",
        " tras la seam",
    ] {
        assert!(!pagina.contains(visible), "texto visible en espanol: {visible}");
    }
}

fn cajas_se_cruzan(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

fn dentro_del_marco(r: (i32, i32, i32, i32), ancho: i32, alto: i32) -> bool {
    r.0 >= 0 && r.1 >= 0 && r.2 >= 0 && r.3 >= 0 && r.0 + r.2 <= ancho && r.1 + r.3 <= alto
}

/// (a): a star over the placed DIA-02 diagram, and that same placement
/// embedded in the canvas page (boxes inside the frame, none hanging
/// over another, weight labels inside) while `datos` still parses to
/// the input model.
#[test]
fn la_geometria_dia02_se_cumple_en_el_nivel_de_modulos() {
    let ids = ["A", "B", "C", "D", "E"];
    let diagrama = Diagram {
        nodes: ids
            .iter()
            .map(|id| DiagramNode {
                id: id.to_string(),
                name: id.to_string(),
                mass_pct: 10.0,
                symbols: 1,
                files: vec![format!("src/{id}.rs")],
                sublabel: None,
            })
            .collect(),
        edges: ids[1..]
            .iter()
            .enumerate()
            .map(|(i, id)| DiagramEdge {
                from: "A".to_owned(),
                to: id.to_string(),
                kind: EdgeKind::Uses,
                weight: 2 + i,
                evidence: vec![format!("src/A.rs:{}", 7 + i)],
            })
            .collect(),
        omitted: Vec::new(),
    };
    let colocado = layout(&diagrama);
    assert_eq!(colocado.nodes.len(), 5);
    for (i, a) in colocado.nodes.iter().enumerate() {
        assert!(
            dentro_del_marco((a.x, a.y, a.w, a.h), colocado.width, colocado.height),
            "caja fuera del marco: {a:?}"
        );
        for b in &colocado.nodes[i + 1..] {
            assert!(
                !cajas_se_cruzan((a.x, a.y, a.w, a.h), (b.x, b.y, b.w, b.h)),
                "cajas superpuestas: {a:?} {b:?}"
            );
        }
    }
    for e in &colocado.edges {
        assert!(
            dentro_del_marco(e.label_rect, colocado.width, colocado.height),
            "etiqueta fuera del marco: {:?}",
            e.label_rect
        );
        // (c) of DIA-02: no segment crosses a third-party box.
        for seg in e.points.windows(2) {
            for n in &colocado.nodes {
                if n.id == e.from || n.id == e.to {
                    continue;
                }
                let (x, y, w, h) = (n.x, n.y, n.w, n.h);
                let cruza = if seg[0].1 == seg[1].1 {
                    seg[0].1 > y
                        && seg[0].1 < y + h
                        && seg[0].0.min(seg[1].0) < x + w
                        && x < seg[0].0.max(seg[1].0)
                } else {
                    seg[0].0 > x
                        && seg[0].0 < x + w
                        && seg[0].1.min(seg[1].1) < y + h
                        && y < seg[0].1.max(seg[1].1)
                };
                assert!(!cruza, "la flecha {}->{} cruza {}", e.from, e.to, n.id);
            }
        }
    }

    // The same placement inside the canvas page, over an atlas model.
    let g = grafo_prod();
    let cfg = proyecto_mk();
    let st = estatus_mk(&g);
    let rank = rango_mk(&g);
    let roots: BTreeSet<String> = ["p1".to_owned()].into_iter().collect();
    let modelo = build(&g, &cfg, &rank, &st, &roots, None, None, "layer");
    let datos = serde_json::to_string(&modelo).unwrap();
    let pagina = page_datos_dia("demo", &datos, Some(&colocado));

    let apertura = "const DIA = ";
    let ini = pagina.find(apertura).expect("literal DIA") + apertura.len();
    let fin = pagina[ini..].find(";\n").expect("fin del literal DIA") + ini;
    let dia: serde_json::Value =
        serde_json::from_str(&pagina[ini..fin].replace("<\\/", "</")).expect("dia json");
    assert_eq!(dia["nodes"].as_array().expect("nodos dia").len(), 5);
    assert_eq!(dia["edges"].as_array().expect("arcos dia").len(), 4);
    let ancho = dia["width"].as_i64().expect("ancho dia") as i32;
    let alto = dia["height"].as_i64().expect("alto dia") as i32;
    for n in dia["nodes"].as_array().expect("nodos dia") {
        let r = (
            n["x"].as_i64().expect("x") as i32,
            n["y"].as_i64().expect("y") as i32,
            n["w"].as_i64().expect("w") as i32,
            n["h"].as_i64().expect("h") as i32,
        );
        assert!(dentro_del_marco(r, ancho, alto), "caja dia fuera del marco: {n}");
    }
    for e in dia["edges"].as_array().expect("arcos dia") {
        let r = e["label_rect"].as_array().expect("rect etiqueta");
        let rect = (
            r[0].as_i64().expect("lx") as i32,
            r[1].as_i64().expect("ly") as i32,
            r[2].as_i64().expect("lw") as i32,
            r[3].as_i64().expect("lh") as i32,
        );
        assert!(dentro_del_marco(rect, ancho, alto), "etiqueta dia fuera: {rect:?}");
    }

    // (c) also on the DIA page, and `datos` still deserializes to the model.
    assert!(pagina.contains("← back"));
    assert!(!pagina.contains("← volver"));
    assert!(!pagina.contains("conexiones"));
    let apertura_datos = "<script id=datos type=\"application/json\">";
    let ini_d = pagina.find(apertura_datos).expect("script datos") + apertura_datos.len();
    let fin_d = pagina[ini_d..].find("</script>").expect("cierre datos") + ini_d;
    let datos_leidos: serde_json::Value =
        serde_json::from_str(&pagina[ini_d..fin_d].replace("<\\/", "</")).expect("datos json");
    assert_eq!(
        datos_leidos,
        serde_json::to_value(&modelo).unwrap(),
        "datos sigue siendo el modelo de entrada"
    );
}

/// A hostile module name cannot close the `dia` script or come out raw:
/// display names go through `figure::escape` and `</` is written `<\/`.
#[test]
fn un_nombre_hostil_no_cierra_el_script_dia() {
    let hostil = "</script><b>x</b>";
    let diagrama = Diagram {
        nodes: vec![DiagramNode {
            id: hostil.to_owned(),
            name: hostil.to_owned(),
            mass_pct: 1.0,
            symbols: 1,
            files: Vec::new(),
            sublabel: None,
        }],
        edges: Vec::new(),
        omitted: Vec::new(),
    };
    let colocado = layout(&diagrama);
    let pagina = page_datos_dia("demo", "{}", Some(&colocado));
    assert_eq!(
        pagina.matches("</script>").count(),
        2,
        "datos y el script principal: ningun nombre cierra un script\n{pagina}"
    );
    assert!(pagina.contains("&lt;/script&gt;"), "nombre visible escapado con figure::escape");
}
