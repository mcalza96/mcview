//! T-RUST-19DI: `callers_outside_diff` counts only real calls, at the real
//! line.
//!
//! The graph keeps trait→impl dispatch links in `strong_edges` (they keep
//! impls alive), with the impl's line in `call_order`. They are not calls:
//! `synthetic_call_order` marks them and the caller view drops them. A firm
//! edge without a call site inside the caller is not a caller either.

use mcview_views::graph::{Graph, Symbol};
use mcview_views::orient::{call_site_with, firm_callers_from_outside};
use std::collections::{BTreeMap, BTreeSet};

fn simbolo(id: &str, name: &str, file: &str, line: u32, end: u32) -> Symbol {
    Symbol {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: "function".to_owned(),
        file: file.to_owned(),
        line,
        end,
    }
}

/// Trait method in `a.rs`, production and `#[cfg(test)]` impls in `b.rs`,
/// a real call in `c.rs`, and two bad callers: one with no site, one whose
/// site falls outside its own definition.
fn graph() -> Graph {
    let trait_m = "a.rs:1:correr".to_owned();
    let prod = "b.rs:10:correr".to_owned();
    let test = "b.rs:20:correr".to_owned();
    let call = "c.rs:1:usar".to_owned();
    let sin_sitio = "d.rs:1:suelto".to_owned();
    let fuera = "e.rs:1:fuera".to_owned();
    Graph {
        symbols: vec![
            simbolo(&trait_m, "correr", "a.rs", 1, 3),
            simbolo(&prod, "correr", "b.rs", 10, 12),
            simbolo(&test, "correr", "b.rs", 20, 22),
            simbolo(&call, "usar", "c.rs", 1, 5),
            simbolo(&sin_sitio, "suelto", "d.rs", 1, 4),
            simbolo(&fuera, "fuera", "e.rs", 1, 4),
        ],
        strong_edges: BTreeMap::from([
            (trait_m.clone(), vec![prod.clone(), test.clone()]),
            (call.clone(), vec![prod.clone()]),
            (sin_sitio.clone(), vec![prod.clone()]),
            (fuera.clone(), vec![prod.clone()]),
        ]),
        call_order: BTreeMap::from([
            // A real call in the trait's default body (line 2) and the
            // dispatch links to both impls (lines 10 and 20 of b.rs).
            (trait_m.clone(), vec![(2u32, prod.clone()), (10, prod.clone()), (20, test.clone())]),
            (call.clone(), vec![(3u32, prod.clone())]),
            (fuera.clone(), vec![(50u32, prod.clone())]),
        ]),
        synthetic_call_order: BTreeMap::from([(
            trait_m,
            vec![(10u32, prod.clone()), (20, test)],
        )]),
        ..Graph::default()
    }
}

#[test]
fn a_dispatch_site_is_not_a_call_site() {
    let g = graph();
    assert_eq!(call_site_with(&g, &g.index(), "a.rs:1:correr", "b.rs:20:correr"), None);
    // Same pair with a real site and a dispatch site: the real one wins.
    assert_eq!(call_site_with(&g, &g.index(), "a.rs:1:correr", "b.rs:10:correr"), Some(2));
    assert_eq!(call_site_with(&g, &g.index(), "c.rs:1:usar", "b.rs:10:correr"), Some(3));
}

#[test]
fn a_caller_without_a_site_inside_itself_does_not_enter() {
    let g = graph();
    assert_eq!(call_site_with(&g, &g.index(), "d.rs:1:suelto", "b.rs:10:correr"), None, "no site");
    assert_eq!(call_site_with(&g, &g.index(), "e.rs:1:fuera", "b.rs:10:correr"), None, "site line 50 outside e.rs:1-4");
}

#[test]
fn test_impl_does_not_inherit_the_trait_method_callers() {
    let g = graph();
    let files: BTreeSet<String> = ["b.rs".to_owned()].into_iter().collect();
    let out = firm_callers_from_outside(&g, &files);
    assert_eq!(
        out.get("b.rs:10:correr"),
        // a.rs:2 is a real call in the trait's default body; the dispatch
        // sites (10 and 20) never count.
        Some(&vec!["a.rs:2".to_owned(), "c.rs:3".to_owned()])
    );
    assert_eq!(out.get("b.rs:20:correr"), None, "cfg(test) impl: weak evidence only");
}
