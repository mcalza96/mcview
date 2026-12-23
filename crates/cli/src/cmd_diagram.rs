//! `mcview --diagram --archify`: the common diagram model
//! (`mcview_views::diagram`) exported as archify JSON on stdout.
//! Without `--archify` this exits 2 for now; DIA-02 adds the native
//! drawing on the same model.

use super::Ctx;
use super::cmd_common::status_map_from;
use mcview_views::diagram::{Diagram, EdgeKind, OmitReason};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Longest path an archify citation accepts (`sourceReferences.path`).
const CITATION_PATH_MAX: usize = 240;

pub(crate) fn run(ctx: &mut Ctx) -> i32 {
    if !ctx.args.archify {
        eprintln!(
            "mcview: --diagram requires --archify for now (it prints archify JSON on stdout)"
        );
        return 2;
    }
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    let status_map = status_map_from(&ctx.census.levels);
    let min_refs = ctx.args.min_refs;
    let index = &mut ctx.index;

    // The test predicate is settled before the graph is borrowed again:
    // `test_scope` borrows the index immutably and `views_graph` mutably.
    // A symbol is test code by scope (`#[cfg(test)]`/`#[test]`), by its
    // file, or by a `test` area — the rules `--status`/`--debt` carve out.
    let sitios: Vec<(String, u32, String)> = {
        let vgraph = index.views_graph();
        vgraph
            .symbols
            .iter()
            .map(|s| (s.file.clone(), s.line, s.name.clone()))
            .collect()
    };
    let en_test: BTreeSet<(String, u32, String)> = {
        let scope = index.test_scope();
        sitios
            .into_iter()
            .filter(|(file, line, name)| {
                scope.is_test(file, *line, name)
                    || pcfg.area_of(file) == "test"
                    || mcview_views::signals::es_test(name, file)
            })
            .collect()
    };

    let (diagram, title) = {
        let vgraph = index.views_graph();
        let sym_idx = vgraph.index();
        let roots: BTreeSet<String> = vgraph
            .product_roots
            .iter()
            .filter(|r| {
                sym_idx
                    .get(r)
                    .map(|s| pcfg.is_product(&s.file))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        let es_test = |file: &str, line: u32, name: &str| {
            en_test.contains(&(file.to_owned(), line, name.to_owned()))
        };
        let d = mcview_views::diagram::build(
            vgraph,
            &pcfg,
            &rank,
            &status_map,
            &roots,
            es_test,
            min_refs,
        );
        let title = if pcfg.name.is_empty() {
            "mcview diagram".to_owned()
        } else {
            pcfg.name.clone()
        };
        (d, title)
    };
    println!("{}", serde_json::to_string_pretty(&archify(&diagram, &title)).unwrap());
    0
}

/// One valid, collision-free archify id per node name.
fn ids_arquify(diagram: &Diagram) -> BTreeMap<String, String> {
    let mut nombres: Vec<&str> = diagram.nodes.iter().map(|n| n.id.as_str()).collect();
    nombres.sort();
    nombres.dedup();
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    for name in nombres {
        let base = sanitizar(name);
        let mut cand = base.clone();
        let mut n = 2usize;
        while used.contains(&cand) {
            cand = format!("{base}-{n}");
            n += 1;
        }
        used.insert(cand.clone());
        ids.insert(name.to_owned(), cand);
    }
    ids
}

/// `^[a-zA-Z][a-zA-Z0-9_-]*$`: anything else becomes `-`, and a leading
/// non-letter gets an `m` in front.
fn sanitizar(nombre: &str) -> String {
    let mut s: String = nombre
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if s.is_empty() || !s.chars().next().unwrap().is_ascii_alphabetic() {
        s.insert(0, 'm');
    }
    s
}

/// `"archivo:línea"` → archify citation `{path (≤240 chars), line}`.
fn cita(evidencia: &str) -> Option<Value> {
    let (path, line): (&str, Option<u64>) = match evidencia.rsplit_once(':') {
        Some((p, l)) => match l.parse::<u64>() {
            Ok(n) if n >= 1 && !p.is_empty() => (p, Some(n)),
            _ => (evidencia, None),
        },
        None => (evidencia, None),
    };
    // A cut path would name a file that does not exist: no citation then.
    if path.is_empty() || path.chars().count() > CITATION_PATH_MAX {
        return None;
    }
    let mut c = json!({ "path": path });
    if let Some(n) = line {
        c["line"] = json!(n);
    }
    Some(c)
}

/// The diagram model as an archify document (`schema_version` 1,
/// `layout.mode: "auto"`, every node `backend`). Deterministic: node and
/// connection order are the model's, citations are capped at 3.
fn archify(diagram: &Diagram, title: &str) -> Value {
    let ids = ids_arquify(diagram);
    let mut components: Vec<Value> = diagram
        .nodes
        .iter()
        .map(|n| {
            json!({
                "id": ids[&n.id],
                "type": "backend",
                "label": if n.name.is_empty() { n.id.as_str() } else { n.name.as_str() },
                "sublabel": format!("{:.1}% mass - {} symbols", n.mass_pct, n.symbols),
            })
        })
        .collect();
    if components.is_empty() {
        components.push(json!({
            "id": "empty",
            "type": "backend",
            "label": "(empty project)",
            "sublabel": "0 symbols",
        }));
    }
    let mut connections: Vec<Value> = Vec::new();
    for e in &diagram.edges {
        let mut c = json!({
            "from": ids[&e.from],
            "to": ids[&e.to],
        });
        match e.kind {
            EdgeKind::Uses => c["label"] = json!(e.weight.to_string()),
            EdgeKind::Implements => {
                c["label"] = json!("implements");
                c["variant"] = json!("dashed");
            }
        }
        let citas: Vec<Value> = e.evidence.iter().filter_map(|ev| cita(ev)).take(3).collect();
        if !citas.is_empty() {
            c["citations"] = json!(citas);
        }
        connections.push(c);
    }
    let omitidos = |reason: OmitReason| diagram.omitted_count(reason);
    let mut items: Vec<String> = vec![
        format!("Omitted by threshold: {} edge(s)", omitidos(OmitReason::Threshold)),
        format!("Omitted from test code: {} edge(s)", omitidos(OmitReason::Test)),
        "Caveat: only firm (unambiguous) edges are drawn; weak edges are left out.".to_owned(),
        "Implements edges are the graph trait-to-impl-method link, drawn dashed.".to_owned(),
    ];
    if omitidos(OmitReason::Synthetic) > 0 {
        items.insert(
            2,
            format!(
                "Omitted synthetic links: {} edge(s)",
                omitidos(OmitReason::Synthetic)
            ),
        );
    }
    json!({
        "diagram_type": "architecture",
        "schema_version": 1,
        "meta": {
            "title": title,
            "subtitle": "Modules and their firm dependencies (mcview --diagram --archify)",
            "output": "diagram.html",
        },
        "layout": { "mode": "auto" },
        "components": components,
        "connections": connections,
        "cards": [{
            "dot": "slate",
            "title": "Omitted and caveat",
            "items": items,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodo(id: &str) -> mcview_views::diagram::DiagramNode {
        mcview_views::diagram::DiagramNode {
            id: id.to_owned(),
            name: id.to_owned(),
            mass_pct: 1.0,
            symbols: 1,
            files: vec!["a/x.rs".to_owned()],
        }
    }

    /// Candado (c): `a b` and `a-b` normalize alike but get distinct ids,
    /// and every id matches the archify pattern.
    #[test]
    fn ids_distintos_para_nombres_que_se_normalizan_igual() {
        let diagram = Diagram {
            nodes: vec![nodo("a b"), nodo("a-b"), nodo("9x")],
            ..Diagram::default()
        };
        let ids = ids_arquify(&diagram);
        let mut values: Vec<&String> = ids.values().collect();
        values.sort();
        values.dedup();
        assert_eq!(values.len(), 3, "{ids:?}");
        for v in &values {
            let mut chars = v.chars();
            assert!(chars.next().unwrap().is_ascii_alphabetic(), "{v}");
            assert!(
                v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "{v}"
            );
        }
    }
}
