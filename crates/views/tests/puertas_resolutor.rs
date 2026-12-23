//! Las puertas de `[surfaces]` se leen igual en `--atlas`, `--blueprint` y
//! `--sequence` (AUD-16): el atlas tenía una copia vieja del resolutor, sin
//! `ruta::símbolo` ni `ruta:línea`, que ensanchaba un nombre suelto a su archivo.

use mcview_views::graph::{Graph, Symbol};
use mcview_views::{blueprint_build, from_surface, pagerank, ProjectConfig};
use std::collections::{BTreeMap, BTreeSet};

fn simbolo(name: &str, line: u32, end: u32) -> Symbol {
    Symbol {
        id: format!("app/a.py:{line}:{name}"),
        name: name.to_owned(),
        kind: "function".to_owned(),
        file: "app/a.py".to_owned(),
        line,
        end,
    }
}

/// `login` llama a `valida`; `aparte` vive en el mismo archivo y nadie lo llama.
fn grafo() -> Graph {
    let edges = BTreeMap::from([(
        "app/a.py:4:login".to_owned(),
        vec!["app/a.py:1:valida".to_owned()],
    )]);
    Graph {
        symbols: vec![
            simbolo("valida", 1, 2),
            simbolo("login", 4, 6),
            simbolo("aparte", 8, 9),
        ],
        edges: edges.clone(),
        strong_edges: edges,
        ..Graph::default()
    }
}

const FORMAS: [&str; 4] = ["app/a.py:login", "app/a.py::login", "app/a.py:4", "login"];

fn con_puerta(puerta: &str) -> ProjectConfig {
    ProjectConfig {
        surfaces: BTreeMap::from([("web".to_owned(), vec![puerta.to_owned()])]),
        modules: BTreeMap::from([("A".to_owned(), vec!["app/".to_owned()])]),
        ..ProjectConfig::default()
    }
}

fn ids(xs: &[&str]) -> BTreeSet<String> {
    xs.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn el_atlas_entra_por_el_simbolo_en_las_cuatro_formas() {
    let g = grafo();
    for forma in FORMAS {
        let r = from_surface(&g, &con_puerta(forma), "web");
        assert_eq!(r.error, None, "{forma}");
        assert_eq!(r.entries, ids(&["app/a.py:4:login"]), "{forma}: entradas");
        assert_eq!(
            r.reachable,
            ids(&["app/a.py:4:login", "app/a.py:1:valida"]),
            "{forma}: `aparte` no se alcanza"
        );
    }
}

#[test]
fn el_despacho_se_reconoce_en_las_cuatro_formas() {
    let mut g = grafo();
    g.roots_by_reason = BTreeMap::from([(
        "tool".to_owned(),
        vec!["app/a.py:8:aparte".to_owned()],
    )]);
    for forma in FORMAS {
        let mut cfg = con_puerta("login");
        cfg.dispatch = BTreeMap::from([
            ("at".to_owned(), forma.to_owned()),
            ("opens".to_owned(), "decorator:tool".to_owned()),
        ]);
        let seam = from_surface(&g, &cfg, "web").seam.expect("costura");
        assert_eq!(seam.puerta, ids(&["app/a.py:4:login"]), "{forma}");
        assert_eq!(seam.via, ids(&["app/a.py:8:aparte"]), "{forma}");
    }
}

#[test]
fn el_plano_ubica_la_puerta_en_su_modulo_en_las_cuatro_formas() {
    let g = grafo();
    for forma in FORMAS {
        let cfg = con_puerta(forma);
        let plano = blueprint_build(&g, &cfg, &pagerank(&g, &cfg), None);
        assert_eq!(plano.doors[0].enters, ["A"], "{forma}");
    }
}
