//! T-RUST-19GP (A) en la vista: un archivo analizado sin símbolos
//! resuelve como ruta y la ficha dice que no define funciones ni
//! clases, con quien lo usa por `file_refs` (el import que lo nombra).

use mcview_views::config::ProjectConfig;
use mcview_views::graph::{Graph, Symbol};
use mcview_views::orient::{orient, resolve, ResolveOutcome};
use std::collections::{BTreeMap, BTreeSet};

fn simbolo(id: &str, name: &str, file: &str, line: u32) -> Symbol {
    Symbol {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: "function".to_owned(),
        file: file.to_owned(),
        line,
        end: line + 2,
    }
}

#[test]
fn archivo_sin_definiciones_resuelve_y_lista_importador() {
    let mut file_refs = BTreeMap::new();
    file_refs.insert(
        "usa.ts".to_owned(),
        vec!["solo.ts".to_owned()],
    );
    let g = Graph {
        symbols: vec![simbolo("usa.ts:2:g", "g", "usa.ts", 2)],
        analyzed_files: vec!["solo.ts".to_owned(), "usa.ts".to_owned()],
        file_refs,
        ..Graph::default()
    };
    let cfg = ProjectConfig::default();
    match resolve(&g, &cfg, "solo.ts") {
        ResolveOutcome::Target(d) => {
            assert_eq!(d.kind, "path");
            assert_eq!(d.files, vec!["solo.ts"]);
        }
        ResolveOutcome::Error(e) => panic!("solo.ts debió resolver: {e:?}"),
    }
    let brief = orient(
        &g,
        &cfg,
        &BTreeMap::new(),
        &BTreeMap::new(),
        None,
        &BTreeSet::new(),
        &|_, _, _| false,
        "solo.ts",
        8,
    )
    .unwrap_or_else(|e| panic!("ficha de solo.ts: {e:?}"));
    assert_eq!(brief.symbols, 0);
    assert!(brief.sin_definiciones, "{brief:?}");
    assert_eq!(brief.incoming_total, 1, "{brief:?}");
    assert_eq!(brief.incoming[0].file, "usa.ts", "{brief:?}");
}

#[test]
fn archivo_inexistente_sigue_sin_resolver() {
    let g = Graph {
        symbols: vec![simbolo("usa.ts:2:g", "g", "usa.ts", 2)],
        analyzed_files: vec!["solo.ts".to_owned(), "usa.ts".to_owned()],
        ..Graph::default()
    };
    match resolve(&g, &ProjectConfig::default(), "no_existe.ts") {
        ResolveOutcome::Target(d) => panic!("no debió resolver: {d:?}"),
        ResolveOutcome::Error(e) => {
            assert!(e.error.starts_with("did not resolve: no_existe.ts"), "{e:?}")
        }
    }
}
