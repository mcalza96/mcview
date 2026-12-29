//! Parity tests for `duplicates` and `diff` against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test it diff_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! Ordering caveat (measured, not assumed): `analyze`
//! feeds its candidate search from Python sets and `compare` iterates
//! set differences, so list order in the golden output depends on the
//! process hash seed. The parity asserted here is therefore exact on
//! the *contents* — groups, pairs and signals as sets, plus every
//! scalar field — with list order canonicalized before comparison.
//! Type-1/2 group order and membership ARE asserted in golden order:
//! both sides derive them from first-seen order over the same entry
//! list. Floats are re-parsed with the std parser in document order,
//! as in `heatmap_parity.rs`, to keep the 1-ulp `serde_json` parse
//! difference out of an otherwise bit-exact comparison.

use mcview_golden::Golden;
use mcview_views::{
    analyze, blake2b_hex, compare_with_fan_in, ngrams, verdict, Concentration, DiffReport,
    DuplicatesReport, FileMass, GramEntry, SkeletonEntry, Snapshot, SnapshotSymbol, SymKey,
    Type3Pair, DEFAULT_FAN_IN, MIN_STATEMENTS_FN, N_GRAMA,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/diff")
}

/// Every `"key": <number>` literal of `text`, in document order, parsed
/// with the std parser (see the module note on the 1-ulp caveat).
fn exact_floats(text: &str, key: &str) -> Vec<f64> {
    let pat = format!("\"{key}\": ");
    text.split(&pat)
        .skip(1)
        .map(|part| {
            let lit: String = part
                .chars()
                .take_while(|c| {
                    c.is_ascii_digit()
                        || *c == '.'
                        || *c == '-'
                        || *c == 'e'
                        || *c == '+'
                        || *c == 'n'
                })
                .collect();
            lit.parse::<f64>()
                .unwrap_or_else(|e| panic!("float literal for {key}: {lit:?}: {e}"))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// duplicates fixture

#[derive(Deserialize, Serialize)]
struct DupConfig {
    jaccard_threshold: f64,
    #[allow(dead_code)]
    min_statements: i64,
    #[allow(dead_code)]
    min_statements_block: i64,
}

#[derive(Deserialize, Serialize)]
struct Synthetic {
    entries: Vec<SkeletonEntry>,
    expected: DuplicatesReport,
    expected_no_blocks: DuplicatesReport,
}

#[derive(Deserialize, Serialize)]
struct DupFixture {
    config: DupConfig,
    entries: Vec<SkeletonEntry>,
    expected: DuplicatesReport,
    expected_no_blocks: DuplicatesReport,
    synthetic: Synthetic,
}

fn dup_fixture() -> Golden<DupFixture> {
    let path = golden_dir().join("duplicates.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    let mut golden: Golden<DupFixture> = Golden::open(path);
    let f = golden.value_mut();
    // Jaccard literals in document order: expected.type3, then
    // expected_no_blocks.type3, then the synthetic pair (sorted-keys dump).
    let jacs = exact_floats(&text, "jaccard");
    let total = f.expected.type3.len()
        + f.expected_no_blocks.type3.len()
        + f.synthetic.expected.type3.len()
        + f.synthetic.expected_no_blocks.type3.len();
    assert_eq!(jacs.len(), total, "jaccard literals vs type3 pairs");
    let mut it = jacs.into_iter();
    for report in [
        &mut f.expected,
        &mut f.expected_no_blocks,
        &mut f.synthetic.expected,
        &mut f.synthetic.expected_no_blocks,
    ] {
        for p in &mut report.type3 {
            p.jaccard = it.next().expect("jaccard literal");
        }
    }
    golden
}

/// Canonical order for Type-3 pairs: the oracle emits them in
/// hash-set discovery order (see the module note); the pair contents
/// and scores are the parity contract.
fn pair_key(p: &Type3Pair) -> (String, String, u32, String, String, u32) {
    (
        p.a.file.clone(),
        p.a.name.clone(),
        p.a.line,
        p.b.file.clone(),
        p.b.name.clone(),
        p.b.line,
    )
}

fn canonical_pairs(mut pairs: Vec<Type3Pair>) -> Vec<Type3Pair> {
    pairs.sort_by(|a, b| {
        pair_key(a)
            .cmp(&pair_key(b))
            .then_with(|| a.jaccard.partial_cmp(&b.jaccard).unwrap())
            .then_with(|| a.tokens.cmp(&b.tokens))
    });
    pairs
}

fn assert_report_eq(
    mine: &DuplicatesReport,
    g: &mut Golden<DupFixture>,
    field: fn(&mut DupFixture) -> &mut DuplicatesReport,
    what: &str,
) {
    g.check(
        |f| &mut field(f).analizadas,
        mine.analizadas,
        &format!("{what}: analizadas"),
    );
    g.check(
        |f| &mut field(f).blocks,
        mine.blocks,
        &format!("{what}: blocks"),
    );
    g.check(
        |f| &mut field(f).type12,
        mine.type12.clone(),
        &format!("{what}: type12 groups (exact, oracle order)"),
    );
    let expected = canonical_pairs(field(g.value_mut()).type3.clone());
    g.check_against(
        |f| &mut field(f).type3,
        &expected,
        canonical_pairs(mine.type3.clone()),
        &format!("{what}: type3 pairs ({} pairs)", mine.type3.len()),
    );
}

#[test]
fn blake2b_matches_hashlib_vectors() {
    // Vectors from `hashlib.blake2b(data, digest_size=16).hexdigest()`
    // (and one 64-byte digest), measured with the oracle interpreter.
    assert_eq!(blake2b_hex(b"", 16), "cae66941d9efbd404e4d88758ea67670");
    assert_eq!(blake2b_hex(b"abc", 16), "cf4ab791c62b8d2b2109c90275287816");
    assert_eq!(
        blake2b_hex(&vec![b'a'; 128], 16),
        "1271d28e731afb57bdfba6bdaf3501be"
    );
    assert_eq!(
        blake2b_hex(&vec![b'a'; 129], 16),
        "68b7bafbad5055c4ebe6eb170a0f8524"
    );
    assert_eq!(
        blake2b_hex(b"FunctionDef ( Arguments ) Assign ( Name ( Load )", 16),
        "26cd69b4e1402058f71e78c801f89567"
    );
    assert_eq!(
        blake2b_hex("1234567890".repeat(30).as_bytes(), 16),
        "99cb0db39c7146339a5d9b6b3603a691"
    );
    assert_eq!(
        blake2b_hex(b"abc", 64),
        "ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d17d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923"
    );
}

#[test]
fn ngrams_tokenize_like_the_oracle() {
    assert_eq!(N_GRAMA, 5);
    // Parentheses are spaced, commas dropped, windows of 5 joined by " ".
    let grams = ngrams("Call(Name,Load)");
    assert_eq!(
        grams,
        BTreeSet::from(["Call ( Name Load )".to_owned()]),
        "5 tokens -> exactly one gram"
    );
    assert!(
        ngrams("a b c d").is_empty(),
        "fewer than 5 tokens -> no grams"
    );
    assert_eq!(ngrams("").len(), 0);
    let two = ngrams("a b c d e f");
    assert_eq!(two.len(), 2, "6 tokens -> 2 windows");
    assert!(two.contains("a b c d e") && two.contains("b c d e f"));
}

#[test]
fn analyze_matches_oracle_over_this_repo() {
    let mut f = dup_fixture();
    assert_eq!(f.value().config.jaccard_threshold, 0.80, "oracle threshold");

    let threshold = f.value().config.jaccard_threshold;
    let mine = analyze(&f.value().entries, threshold, MIN_STATEMENTS_FN, true);
    assert_report_eq(&mine, &mut f, |f| &mut f.expected, "repo, with blocks");
    println!(
        "repo duplicates: analizadas={} blocks={} type12={} type3={}",
        mine.analizadas,
        mine.blocks,
        mine.type12.len(),
        mine.type3.len()
    );
    assert!(
        mine.analizadas > 0 && mine.blocks > 0,
        "fixture is non-trivial"
    );
    assert!(!mine.type12.is_empty(), "repo has exact clone groups");
    assert!(!mine.type3.is_empty(), "repo has near pairs");

    let mine_nb = analyze(&f.value().entries, threshold, MIN_STATEMENTS_FN, false);
    assert_report_eq(&mine_nb, &mut f, |f| &mut f.expected_no_blocks, "repo, no blocks");
    assert_eq!(mine_nb.blocks, 0, "with_blocks=False queues no blocks");
}

#[test]
fn analyze_matches_oracle_on_the_synthetic_twins() {
    let mut f = dup_fixture();
    let threshold = f.value().config.jaccard_threshold;

    let mine = analyze(&f.value().synthetic.entries, threshold, MIN_STATEMENTS_FN, true);
    assert_report_eq(&mine, &mut f, |f| &mut f.synthetic.expected, "synthetic, with blocks");

    // The declared case, spelled out: twin_a/twin_b share a skeleton
    // (one Type-1/2 group), near_c is its Type-3 near-twin, and the
    // nested `if` blocks of twin_a/near_c form a second exact group.
    assert_eq!(mine.analizadas, 6, "4 functions + 2 blocks");
    assert_eq!(mine.blocks, 2);
    assert_eq!(mine.type12.len(), 2, "function twins + block twins");
    let fn_group = mine
        .type12
        .iter()
        .find(|g| g.symbols.iter().any(|x| x.name == "twin_a"))
        .expect("twin_a group");
    let names: Vec<&str> = fn_group.symbols.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["twin_a", "twin_b"], "declared structural twins");
    assert_eq!(mine.type3.len(), 1, "one near pair: twin_a ~ near_c");
    let pair = &mine.type3[0];
    let pair_names = [pair.a.name.as_str(), pair.b.name.as_str()];
    assert!(
        (pair_names == ["twin_a", "near_c"]) || (pair_names == ["near_c", "twin_a"]),
        "near pair is twin_a/near_c, got {pair_names:?}"
    );
    assert!(
        pair.jaccard >= 0.80 && pair.jaccard < 1.0,
        "near, not exact: {}",
        pair.jaccard
    );

    let mine_nb = analyze(&f.value().synthetic.entries, threshold, MIN_STATEMENTS_FN, false);
    assert_report_eq(&mine_nb, &mut f, |f| &mut f.synthetic.expected_no_blocks, "synthetic, no blocks");
    assert_eq!(
        mine_nb.type12.len(),
        1,
        "without blocks only the function twins remain"
    );
}

#[test]
fn analyze_is_deterministic_across_two_runs() {
    let f = dup_fixture();
    let threshold = f.value().config.jaccard_threshold;
    let a = analyze(&f.value().entries, threshold, MIN_STATEMENTS_FN, true);
    let b = analyze(&f.value().entries, threshold, MIN_STATEMENTS_FN, true);
    assert_eq!(a, b, "two runs over the repo fixture differ");
    let c = analyze(&f.value().synthetic.entries, threshold, MIN_STATEMENTS_FN, true);
    let d = analyze(&f.value().synthetic.entries, threshold, MIN_STATEMENTS_FN, true);
    assert_eq!(c, d, "two runs over the synthetic fixture differ");
}

// ---------------------------------------------------------------------------
// diff fixture

#[derive(Deserialize, Serialize)]
struct ExpectedVerdict {
    label: String,
    signals: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct SnapFixture {
    #[allow(dead_code)]
    before_ref: String,
    #[allow(dead_code)]
    after_ref: String,
    before: Snapshot,
    after: Snapshot,
    expected_compare: DiffReport,
    expected_verdict: ExpectedVerdict,
}

fn snap_fixture() -> Golden<SnapFixture> {
    let path = golden_dir().join("snapshots.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing golden {}: {e}", path.display()));
    let mut golden: Golden<SnapFixture> = Golden::open(path);
    let f = golden.value_mut();
    // Patch "pct" literals in document order (after.rows, then
    // before.rows under sorted keys) into the snapshots, and the single
    // expected heat, with the std parser (module note).
    let pcts = exact_floats(&text, "pct");
    assert_eq!(
        pcts.len(),
        f.after.rows.len() + f.before.rows.len(),
        "pct literals vs rows"
    );
    for (row, p) in f.after.rows.iter_mut().zip(pcts.iter().copied()) {
        row.pct = p;
    }
    for (row, p) in f
        .before
        .rows
        .iter_mut()
        .zip(pcts.iter().skip(f.after.rows.len()).copied())
    {
        row.pct = p;
    }
    let heats = exact_floats(&text, "change_heat_pct");
    assert_eq!(heats.len(), 1, "one expected heat literal");
    f.expected_compare.change_heat_pct = heats[0];
    let jacs = exact_floats(&text, "jaccard");
    assert_eq!(
        jacs.len(),
        f.expected_compare.duplicacion_introducida.len(),
        "jaccard literals vs duplicacion_introducida"
    );
    for (row, j) in f
        .expected_compare
        .duplicacion_introducida
        .iter_mut()
        .zip(jacs)
    {
        row.jaccard = j;
    }
    golden
}

fn canonical_report(mut r: DiffReport) -> DiffReport {
    r.duplicacion_introducida.sort_by(|a, b| {
        (a.file.clone(), a.name.clone(), a.twin.clone()).cmp(&(
            b.file.clone(),
            b.name.clone(),
            b.twin.clone(),
        ))
    });
    r.huerfanos_nuevos
        .sort_by(|a, b| (a.file.clone(), a.name.clone()).cmp(&(b.file.clone(), b.name.clone())));
    r
}

#[test]
fn compare_and_verdict_match_oracle_over_exported_snapshots() {
    let mut f = snap_fixture();

    // Measured counts of the exported pair (75bf096^ -> 75bf096).
    assert_eq!(f.value().before.symbols.len(), 346, "before symbols");
    assert_eq!(f.value().after.symbols.len(), 339, "after symbols");
    assert_eq!(f.value().before.grams.len(), 178, "before grams");
    assert_eq!(f.value().after.grams.len(), 175, "after grams");
    assert_eq!(f.value().before.dead.len(), 4, "before dead");
    assert_eq!(f.value().after.dead.len(), 5, "after dead");
    assert_eq!(f.value().before.weak.len(), 184, "before weak");
    assert_eq!(f.value().after.weak.len(), 174, "after weak");

    let mine = compare_with_fan_in(&f.value().before, &f.value().after, DEFAULT_FAN_IN);
    println!(
        "diff: net_total={} debiles_delta={} heat={} files_touched={} dup_intro={} huerfanos={}",
        mine.net_total,
        mine.debiles_delta,
        mine.change_heat_pct,
        mine.files_touched,
        mine.duplicacion_introducida.len(),
        mine.huerfanos_nuevos.len()
    );
    let expected = canonical_report(f.value().expected_compare.clone());
    f.check_against(
        |f| &mut f.expected_compare,
        &expected,
        canonical_report(mine.clone()),
        "compare exact",
    );

    let v = verdict(&mine);
    f.check(|f| &mut f.expected_verdict.label, v.label.clone(), "verdict label");
    f.check(|f| &mut f.expected_verdict.signals, v.signals.clone(), "verdict signals");
    // T-RUST-19DM: three symbols that existed before became orphans, so the
    // verdict is no longer `clean` even though none of them is `nuevo`.
    assert_eq!(v.label, "review");
    assert_eq!(
        v.signals,
        [
            "3 existing symbol(s) lost every reference: _index_by_name (graph/paths.py), bypasses (graph/paths.py), resolve_sinks (graph/paths.py)",
            "NET-REDUCE: 7 fewer symbols",
        ]
    );
}

#[test]
fn compare_is_deterministic_across_two_runs() {
    let f = snap_fixture();
    assert_eq!(
        compare_with_fan_in(&f.value().before, &f.value().after, DEFAULT_FAN_IN),
        compare_with_fan_in(&f.value().before, &f.value().after, DEFAULT_FAN_IN)
    );
    assert_eq!(
        verdict(&compare_with_fan_in(&f.value().before, &f.value().after, DEFAULT_FAN_IN)),
        verdict(&compare_with_fan_in(&f.value().before, &f.value().after, DEFAULT_FAN_IN))
    );
    let once = serde_json::to_string(&f.value().after).expect("serialize snapshot");
    assert_eq!(serde_json::to_string(&f.value().after).unwrap(), once);
}

fn sym(file: &str, name: &str, area: &str) -> SnapshotSymbol {
    SnapshotSymbol {
        file: file.to_owned(),
        name: name.to_owned(),
        area: area.to_owned(),
    }
}

fn gram_entry(file: &str, name: &str, grams: &BTreeSet<String>) -> GramEntry {
    GramEntry {
        file: file.to_owned(),
        name: name.to_owned(),
        grams: grams.iter().cloned().collect(),
        statements: 0,
        calls: Vec::new(),
        fields: Vec::new(),
        names: Vec::new(),
        test: false,
    }
}

fn bare_snapshot(symbols: Vec<SnapshotSymbol>) -> Snapshot {
    Snapshot {
        symbols,
        dead: Vec::new(),
        weak: Vec::new(),
        alive_not_product: Vec::new(),
        rows: Vec::new(),
        conc: Concentration {
            archivos_50pct: None,
            archivos_80pct: None,
            total: 0,
        },
        grams: Vec::new(),
        small: Vec::new(),
        jaccard_threshold: 0.80,
        edges: Vec::new(),
        product_uses: Vec::new(),
    }
}

#[test]
fn verdict_review_branches_on_synthetic_snapshots() {
    // Hand-built pair (no oracle): a new structural twin that nothing
    // references must fire `introduces …` and `adds …` -> "review".
    let skel = "FunctionDef ( Arguments ) Assign ( Name ( Load ) Call ( Attribute ( Load ) ) Return ( Name ( Load ) )";
    let grams = ngrams(skel);
    assert!(grams.len() >= 3);

    let mut before = bare_snapshot(vec![
        sym("core/a.py", "foo", "core"),
        sym("core/b.py", "bar", "core"),
    ]);
    before.grams.push(gram_entry("core/a.py", "foo", &grams));
    before.rows.push(FileMass {
        file: "core/a.py".into(),
        mass: 1.0,
        pct: 60.0,
        symbols: 1,
        frios: 0,
    });

    let mut after = bare_snapshot(vec![
        sym("core/a.py", "foo", "core"),
        sym("core/b.py", "bar", "core"),
        sym("core/c.py", "twin", "core"),
    ]);
    after.grams.push(gram_entry("core/a.py", "foo", &grams));
    after.grams.push(gram_entry("core/c.py", "twin", &grams));
    after.dead.push(SymKey {
        file: "core/c.py".into(),
        name: "twin".into(),
    });
    after.rows.push(FileMass {
        file: "core/a.py".into(),
        mass: 1.0,
        pct: 60.0,
        symbols: 1,
        frios: 0,
    });
    after.rows.push(FileMass {
        file: "core/c.py".into(),
        mass: 0.0,
        pct: 5.0,
        symbols: 1,
        frios: 0,
    });

    let d = compare_with_fan_in(&before, &after, DEFAULT_FAN_IN);
    assert_eq!(
        d.duplicacion_introducida.len(),
        1,
        "twin introduced: {:?}",
        d.duplicacion_introducida
    );
    assert_eq!(d.duplicacion_introducida[0].twin, "foo (core/a.py)");
    assert_eq!(d.duplicacion_introducida[0].jaccard, 1.0);
    assert_eq!(d.huerfanos_nuevos.len(), 1);
    assert!(d.huerfanos_nuevos[0].nuevo, "the orphan is the new symbol");

    let v = verdict(&d);
    assert_eq!(v.label, "review");
    assert_eq!(
        v.signals,
        [
            "introduces 0 likely duplicates, 1 shape-only",
            "adds 1 symbol(s) that nothing references",
        ]
    );

    // Cold-core branch: net core growth with heat below 0.05%.
    let mut before2 = bare_snapshot(vec![sym("core/a.py", "foo", "core")]);
    before2.rows.push(FileMass {
        file: "core/a.py".into(),
        mass: 1.0,
        pct: 99.0,
        symbols: 1,
        frios: 0,
    });
    let mut after2 = bare_snapshot(vec![
        sym("core/a.py", "foo", "core"),
        sym("core/z.py", "cold", "core"),
    ]);
    after2.rows.push(FileMass {
        file: "core/z.py".into(),
        mass: 0.0,
        pct: 0.0,
        symbols: 1,
        frios: 1,
    });
    let d2 = compare_with_fan_in(&before2, &after2, DEFAULT_FAN_IN);
    assert_eq!(d2.change_heat_pct, 0.0);
    let v2 = verdict(&d2);
    assert_eq!(
        v2.label, "clean",
        "cold-core signal is informative only: {:?}",
        v2.signals
    );
    assert_eq!(
        v2.signals,
        ["adds surface to the core in a cold zone (mass < 0.05%): informative only"]
    );

    // Identical snapshots: clean, no signals.
    let d3 = compare_with_fan_in(&before, &before, DEFAULT_FAN_IN);
    let v3 = verdict(&d3);
    assert_eq!((v3.label.as_str(), v3.signals.len()), ("clean", 0));
}
