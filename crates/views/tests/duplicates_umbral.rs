//! Candados T-RUST-16D (M-360): the minimum-statements rule lives in
//! `duplicates::analyze` (fn >= 4, block >= 3), so the CLI (which
//! pre-filters entries upstream) and the MCP (which feeds raw
//! skeletons) yield the same groups for the same target; and
//! `orient::duplicates_of_target` caps each row's places inside-first
//! (4 inside + 4 outside), dropping rows with no place inside.

use mcview_views::duplicates::{
    analyze, statement_count, DuplicatesReport, SkeletonBlock, SkeletonEntry,
    MIN_STATEMENTS_BLOCK, MIN_STATEMENTS_FN,
};
use mcview_views::orient::{
    duplicates_of_target, DupSymbol as OrientDupSymbol, DupType12, DupType3, Duplicates,
};
use std::collections::BTreeSet;

fn entry(name: &str, file: &str, skeleton: &str, blocks: Vec<(&str, u32, &str)>) -> SkeletonEntry {
    SkeletonEntry {
        name: name.to_owned(),
        file: file.to_owned(),
        line: 1,
        kind: "function".to_owned(),
        skeleton: Some(skeleton.to_owned()),
        blocks: blocks
            .into_iter()
            .map(|(label, line, skel)| SkeletonBlock {
                line,
                label: label.to_owned(),
                skeleton: skel.to_owned(),
            })
            .collect(),
    }
}

fn nombres(grupo: &mcview_views::duplicates::Type12Group) -> Vec<&str> {
    grupo.symbols.iter().map(|s| s.name.as_str()).collect()
}

/// Raw corpus as the MCP path feeds it (no upstream prefilter):
/// trivial 1-stmt twins, 3-stmt twins under the floor, a real 4-stmt
/// twin pair, 2-stmt block twins under the floor, real 3-stmt block
/// twins, and a near pair over long shared skeletons.
fn corpus_crudo() -> Vec<SkeletonEntry> {
    let palabras: Vec<String> = (1..=20).map(|i| format!("w{i}")).collect();
    let cerca_a = format!("{} |a|b|c", palabras.join(" "));
    let cerca_b = format!("{} |a|b|c", {
        let mut p = palabras.clone();
        p.push("w21".to_owned());
        p.join(" ")
    });
    vec![
        entry("micro_a", "src/lib.rs", "Assign", vec![("if", 2, "uno|dos")]),
        entry("micro_b", "src/lib.rs", "Assign", vec![("if", 2, "uno|dos")]),
        entry("tres_a", "src/lib.rs", "uno|dos|tres", vec![]),
        entry("tres_b", "src/lib.rs", "uno|dos|tres", vec![]),
        entry(
            "real_a",
            "src/lib.rs",
            "Assign|Return|Call|Store",
            vec![],
        ),
        entry(
            "real_b",
            "src/other.rs",
            "Assign|Return|Call|Store",
            vec![],
        ),
        entry(
            "outer_a",
            "src/lib.rs",
            "Alpha|Beta|Gamma|Delta",
            vec![("for", 3, "uno|dos|tres")],
        ),
        entry(
            "outer_b",
            "src/lib.rs",
            "Epsilon|Zeta|Eta|Theta",
            vec![("for", 3, "uno|dos|tres")],
        ),
        entry("near_a", "src/lib.rs", &cerca_a, vec![]),
        entry("near_b", "src/other.rs", &cerca_b, vec![]),
    ]
}

/// The CLI way (`index::derived::duplicate_entries`): entries already
/// pre-filtered by the same 4/3 rule upstream.
fn corpus_como_cli(entries: &[SkeletonEntry]) -> Vec<SkeletonEntry> {
    entries
        .iter()
        .map(|e| {
            let mut e = e.clone();
            if e.skeleton
                .as_deref()
                .is_none_or(|s| statement_count(s) < MIN_STATEMENTS_FN)
            {
                e.skeleton = None;
            }
            e.blocks
                .retain(|b| statement_count(&b.skeleton) >= MIN_STATEMENTS_BLOCK);
            e
        })
        .collect()
}

#[test]
fn grupo_trivial_no_sale_y_el_real_si() {
    let report = analyze(&corpus_crudo(), 0.80, true);
    let grupos: Vec<Vec<&str>> = report.type12.iter().map(nombres).collect();

    // Under the floor: 1-stmt functions and 2-stmt blocks never queue.
    assert!(
        grupos.iter().all(|g| !g.contains(&"micro_a") && !g.contains(&"micro_b")),
        "1-stmt twins must not form a group: {grupos:?}"
    );
    assert!(
        grupos.iter().all(|g| !g.contains(&"tres_a") && !g.contains(&"tres_b")),
        "3-stmt twins are under the fn floor: {grupos:?}"
    );
    assert!(
        report
            .type3
            .iter()
            .all(|p| p.a.name != "micro_a" && p.b.name != "micro_a"),
        "trivial twins must not appear as near pairs either"
    );

    // At/over the floor: real groups survive — a 4-stmt function twin
    // pair and a 3-stmt block twin pair.
    assert!(
        grupos
            .iter()
            .any(|g| g.iter().any(|n| *n == "real_a") && g.iter().any(|n| *n == "real_b")),
        "real 4-stmt twin group expected: {grupos:?}"
    );
    assert!(
        grupos.iter().any(|g| g
            .iter()
            .any(|n| *n == "outer_a/for")
            && g.iter().any(|n| *n == "outer_b/for")),
        "real 3-stmt block twin group expected: {grupos:?}"
    );
    assert!(
        report
            .type3
            .iter()
            .any(|p| (p.a.name == "near_a" && p.b.name == "near_b")
                || (p.a.name == "near_b" && p.b.name == "near_a")),
        "real near pair must survive the floor: {:?}",
        report.type3
    );
}

#[test]
fn cli_y_mcp_dan_los_mismos_grupos() {
    let crudo = corpus_crudo();
    let cli = corpus_como_cli(&crudo);

    let via_mcp = analyze(&crudo, 0.80, true);
    let via_cli = analyze(&cli, 0.80, true);
    assert_eq!(via_mcp, via_cli, "analyze must erase the upstream difference");

    // Same brief rows for the same target, both ways.
    let files: BTreeSet<String> = ["src/lib.rs".to_owned()].into_iter().collect();
    let filas_mcp = duplicates_of_target(&a_orient(&via_mcp), &files, 8, &BTreeSet::new());
    let filas_cli = duplicates_of_target(&a_orient(&via_cli), &files, 8, &BTreeSet::new());
    assert_eq!(filas_mcp, filas_cli);
    assert!(!filas_mcp.is_empty(), "the target has real twins to show");
    for fila in &filas_mcp {
        assert!(
            fila.where_.iter().any(|l| l.starts_with("src/lib.rs:")),
            "every row touches the target: {fila:?}"
        );
        assert!(fila.where_.len() <= 8, "capped row: {fila:?}");
    }
}

/// `derived::orient_duplicates` reshaping, redone here (the views
/// crate owns both shapes; index/cli stay untouched).
fn a_orient(r: &DuplicatesReport) -> Duplicates {
    let conv = |s: &mcview_views::duplicates::DupSymbol| OrientDupSymbol {
        name: s.name.clone(),
        file: s.file.clone(),
        line: s.line,
    };
    Duplicates {
        type12: r.type12
            .iter()
            .map(|g| DupType12 {
                symbols: g.symbols.iter().map(conv).collect(),
            })
            .collect(),
        type3: r.type3
            .iter()
            .map(|p| DupType3 {
                a: conv(&p.a),
                b: conv(&p.b),
                jaccard: p.jaccard,
            })
            .collect(),
    }
}

#[test]
fn tope_dentro_primero_cuatro_y_cuatro() {
    let files: BTreeSet<String> = ["in.rs".to_owned()].into_iter().collect();
    let sim = |name: &str, file: &str, line: u32| OrientDupSymbol {
        name: name.to_owned(),
        file: file.to_owned(),
        line,
    };
    // Interleaved inside/outside: the cap keeps group order within
    // each side, inside first.
    let mut symbols = Vec::new();
    for i in 1..=6u32 {
        symbols.push(sim(&format!("out{i}"), "out.rs", i));
        symbols.push(sim(&format!("in{i}"), "in.rs", i));
    }
    let dups = Duplicates {
        type12: vec![
            DupType12 { symbols },
            // No place inside the target: the row must not appear.
            DupType12 {
                symbols: vec![sim("solo_out", "out.rs", 9)],
            },
        ],
        type3: vec![DupType3 {
            a: sim("lejos", "out.rs", 1),
            b: sim("cerca", "in.rs", 2),
            jaccard: 0.9,
        }],
    };

    let filas = duplicates_of_target(&dups, &files, 8, &BTreeSet::new());
    assert_eq!(filas.len(), 2, "outside-only group must be dropped: {filas:?}");

    let identica = &filas[0];
    assert_eq!(identica.kind, "identical");
    assert_eq!(
        identica.where_,
        [
            "in.rs:1", "in.rs:2", "in.rs:3", "in.rs:4", "out.rs:1", "out.rs:2", "out.rs:3",
            "out.rs:4"
        ],
        "4 inside + 4 outside, inside first"
    );

    let casi = &filas[1];
    assert_eq!(casi.kind, "casi");
    assert_eq!(casi.where_, ["in.rs:2", "out.rs:1"], "inside place first");
}
