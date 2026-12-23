//! `mcview --debt` (T-RUST-19BV): a panel of structural-debt signals,
//! every one reused from the command that already computes it —
//! duplicates (`cmd_duplicates::compute`), split declared lines
//! (`cmd_modules::split_lines`, the `--modules` contrast), concentration
//! (`cmd_map::file_rows` plus `heatmap::by_module`, as `--map` and
//! `--modules` compute them), liveness grades (`cmd_status::listado`,
//! the `--status` listing) — plus product files over a line threshold.
//! Duplicate groups and near pairs made only of test code are set
//! aside and counted, under the same test-code rule as liveness.
//! There is deliberately no total score: a composite number is not
//! refutable, and once it exists it becomes the goal instead of the
//! code. `--since REF` computes the same panel at REF through
//! `Index::with_ref_index`, the detached-worktree mechanism `--diff`
//! already uses, and prints before → after per signal.

use super::cmd_common::{config_dir_abs, json_for_display, repo_of};
use mcview_views::display::display;
use super::{Args, Ctx};
use mcview_index::Index;
use mcview_views::duplicates::{group_is_generated, DupSymbol, DuplicatesReport};
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::Path;

/// Product files with more than this many lines are listed.
pub(crate) const LONG_FILE_LINES: usize = 1500;

/// Examples per signal shown in the panel; the rest is one command away.
const TOP: usize = 3;

/// The panel's own caveat, in text and JSON alike.
pub(crate) const CAVEAT_DEBT: &str = "Caveat: moving code from one file to another can improve one \
signal without paying down debt; read the signals together. \
DEAD_CANDIDATE is a hypothesis, not a deletion order.";

// ---------------------------------------------------------------- panel

#[derive(Clone, Debug)]
pub(crate) struct DuplicateExample {
    pub(crate) copies: usize,
    pub(crate) names: Vec<String>,
    pub(crate) symbols: Vec<String>,
    pub(crate) generated: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct NearExample {
    pub(crate) jaccard: f64,
    pub(crate) tokens: usize,
    pub(crate) a: String,
    pub(crate) b: String,
    pub(crate) generated: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct SplitExample {
    pub(crate) module: String,
    pub(crate) symbols: usize,
    pub(crate) groups: usize,
    pub(crate) concentration: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct ConcentrationExample {
    pub(crate) unit: String,
    pub(crate) mass_pct: f64,
    pub(crate) symbol_pct: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct SymbolExample {
    pub(crate) name: String,
    pub(crate) loc: String,
}

#[derive(Clone, Debug)]
pub(crate) struct LongFile {
    pub(crate) file: String,
    pub(crate) lines: usize,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DebtPanel {
    pub(crate) project: String,
    pub(crate) duplicate_groups: usize,
    pub(crate) redundant_copies: usize,
    pub(crate) duplicate_examples: Vec<DuplicateExample>,
    pub(crate) duplicate_test_groups_omitted: usize,
    pub(crate) near_pairs: usize,
    pub(crate) near_test_pairs_omitted: usize,
    pub(crate) near_examples: Vec<NearExample>,
    pub(crate) split_lines: usize,
    pub(crate) split_symbols: usize,
    pub(crate) split_examples: Vec<SplitExample>,
    pub(crate) heaviest_unit: String,
    pub(crate) heaviest_mass_pct: f64,
    pub(crate) heaviest_symbol_pct: f64,
    pub(crate) concentration_examples: Vec<ConcentrationExample>,
    pub(crate) files_50pct: Option<usize>,
    pub(crate) files_80pct: Option<usize>,
    pub(crate) files_total: usize,
    pub(crate) weak: usize,
    pub(crate) weak_examples: Vec<SymbolExample>,
    pub(crate) alive_not_product_in_product: usize,
    pub(crate) alive_not_product_examples: Vec<SymbolExample>,
    pub(crate) alive_not_product_tests_omitted: usize,
    pub(crate) dead: usize,
    pub(crate) dead_generated_omitted: usize,
    pub(crate) dead_examples: Vec<SymbolExample>,
    pub(crate) long_files: Vec<LongFile>,
}

fn symbol_examples<'a>(
    filas: impl Iterator<Item = &'a super::cmd_status::Fila>,
) -> Vec<SymbolExample> {
    filas
        .take(TOP)
        .map(|f| SymbolExample {
            name: f.name.clone(),
            loc: f.loc(),
        })
        .collect()
}

fn count_lines(bytes: &[u8]) -> usize {
    if bytes.is_empty() {
        return 0;
    }
    let newlines = bytes.iter().filter(|&&b| b == b'\n').count();
    if bytes.last() == Some(&b'\n') {
        newlines
    } else {
        newlines + 1
    }
}

/// The whole panel over one index: every signal comes from its own
/// command's computation (see the module doc), never re-derived here.
pub(crate) fn compute(index: &mut Index, inflation: f64) -> DebtPanel {
    let pcfg = index.project_config().clone();
    let rank = index.pagerank().clone();
    let mut panel = DebtPanel {
        project: pcfg.name.clone(),
        ..DebtPanel::default()
    };

    // Duplicates: identical groups (types 1/2) and redundant copies,
    // near pairs (type 3) — the report `--duplicates` prints.
    let (report, generated) = super::cmd_duplicates::compute(index, None).unwrap_or_else(|_| {
        (
            DuplicatesReport {
                analizadas: 0,
                blocks: 0,
                type12: Vec::new(),
                type3: Vec::new(),
            },
            BTreeSet::new(),
        )
    });
    // Groups and pairs made only of test code are set aside and
    // counted, with the same rule as the liveness grades below
    // (`test_scope`, or a test by name or file): writing a repeated
    // test is not debt. A group mixing product and test stays.
    // `--duplicates` is untouched: it reads the full report.
    let scope = index.test_scope();
    let es_test_symbol = |s: &DupSymbol| {
        scope.is_test(&s.file, s.line, &s.name) || mcview_views::signals::es_test(&s.name, &s.file)
    };
    let grupo_es_test = |symbols: &[DupSymbol]| {
        !symbols.is_empty() && symbols.iter().all(|s| es_test_symbol(s))
    };
    let (grupos_test, mut groups): (Vec<_>, Vec<_>) = report
        .type12
        .iter()
        .partition(|g| grupo_es_test(&g.symbols));
    panel.duplicate_test_groups_omitted = grupos_test.len();
    panel.duplicate_groups = groups.len();
    panel.redundant_copies = groups
        .iter()
        .map(|g| g.symbols.len().saturating_sub(1))
        .sum();
    groups.sort_by(|a, b| {
        group_is_generated(&a.symbols, &generated)
            .cmp(&group_is_generated(&b.symbols, &generated))
            .then_with(|| b.symbols.len().cmp(&a.symbols.len()))
            .then_with(|| a.fingerprint.cmp(&b.fingerprint))
    });
    panel.duplicate_examples = groups
        .iter()
        .take(TOP)
        .map(|g| {
            let mut names: Vec<String> = g.symbols.iter().map(|s| s.name.clone()).collect();
            names.sort();
            names.dedup();
            DuplicateExample {
                copies: g.symbols.len(),
                names,
                symbols: g
                    .symbols
                    .iter()
                    .map(|s| format!("{}  {}", s.loc(), s.name))
                    .collect(),
                generated: group_is_generated(&g.symbols, &generated),
            }
        })
        .collect();
    let (pares_test, mut pairs): (Vec<_>, Vec<_>) = report
        .type3
        .iter()
        .partition(|p| es_test_symbol(&p.a) && es_test_symbol(&p.b));
    panel.near_test_pairs_omitted = pares_test.len();
    panel.near_pairs = pairs.len();
    let pair_generated = |p: &mcview_views::duplicates::Type3Pair| {
        group_is_generated(&[p.a.clone(), p.b.clone()], &generated)
    };
    pairs.sort_by(|a, b| {
        pair_generated(a)
            .cmp(&pair_generated(b))
            .then_with(|| {
                b.jaccard
                    .partial_cmp(&a.jaccard)
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| b.tokens.cmp(&a.tokens))
            .then_with(|| a.a.loc().cmp(&b.a.loc()))
    });
    panel.near_examples = pairs
        .iter()
        .take(TOP)
        .map(|p| NearExample {
            jaccard: p.jaccard,
            tokens: p.tokens,
            a: format!("{}  {}", p.a.loc(), p.a.name),
            b: format!("{}  {}", p.b.loc(), p.b.name),
            generated: pair_generated(p),
        })
        .collect();

    // Split declared lines: the `--modules` contrast (SPLIT).
    let contrast = super::cmd_modules::split_lines(index, &pcfg, inflation);
    panel.split_lines = contrast.partidos.len();
    panel.split_symbols = contrast.partidos.iter().map(|p| p.symbols).sum();
    let mut partidos: Vec<&mcview_views::communities::Partido> = contrast.partidos.iter().collect();
    partidos.sort_by(|a, b| {
        b.symbols
            .cmp(&a.symbols)
            .then_with(|| {
                a.concentration
                    .partial_cmp(&b.concentration)
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| a.module.cmp(&b.module))
    });
    panel.split_examples = partidos
        .iter()
        .take(TOP)
        .map(|p| SplitExample {
            module: p.module.clone(),
            symbols: p.symbols,
            groups: p.grupos,
            concentration: p.concentration,
        })
        .collect();

    // Concentration: the heaviest declared line (or folder, when none
    // is declared) against its share of symbols, plus how many files
    // hold 50% / 80% of the usage mass (`--map`).
    let (_file_rows, conc) = super::cmd_map::file_rows(index);
    panel.files_50pct = conc.archivos_50pct;
    panel.files_80pct = conc.archivos_80pct;
    panel.files_total = conc.total;
    let module_rows = {
        let vgraph = index.views_graph();
        mcview_views::heatmap::by_module(vgraph, &pcfg, &rank)
    };
    let total_symbols: usize = module_rows.iter().map(|r| r.symbols).sum();
    let symbol_pct = |symbols: usize| -> f64 {
        if total_symbols == 0 {
            0.0
        } else {
            100.0 * symbols as f64 / total_symbols as f64
        }
    };
    if let Some(top) = module_rows.first() {
        panel.heaviest_unit = top.module.clone();
        panel.heaviest_mass_pct = top.pct;
        panel.heaviest_symbol_pct = symbol_pct(top.symbols);
    }
    panel.concentration_examples = module_rows
        .iter()
        .take(TOP)
        .map(|r| ConcentrationExample {
            unit: r.module.clone(),
            mass_pct: r.pct,
            symbol_pct: symbol_pct(r.symbols),
        })
        .collect();

    // Liveness: the `--status` listings, unmodified. ALIVE_NOT_PRODUCT
    // is narrowed to product directories, which is the debt in it:
    // code held up only from outside product, sitting in product.
    let weak = super::cmd_status::listado(index, "ALIVE_PRODUCT_WEAK");
    panel.weak = weak.filas.len();
    panel.weak_examples = symbol_examples(weak.filas.iter());
    let alive_not_product = super::cmd_status::listado(index, "ALIVE_NOT_PRODUCT");
    // Test code living next to product (`#[cfg(test)]`, test files) is
    // alive from outside product by design: counting it would make
    // writing a test look like taking on debt.
    let scope = index.test_scope();
    let (tests, in_product): (Vec<_>, Vec<_>) = alive_not_product
        .filas
        .iter()
        .filter(|f| pcfg.is_product(&f.file))
        .partition(|f| {
            scope.is_test(&f.file, f.line, &f.name)
                || mcview_views::signals::es_test(&f.name, &f.file)
        });
    panel.alive_not_product_tests_omitted = tests.len();
    panel.alive_not_product_in_product = in_product.len();
    panel.alive_not_product_examples = symbol_examples(in_product.into_iter());
    let dead = super::cmd_status::listado(index, "DEAD_CANDIDATE");
    panel.dead_generated_omitted = dead.omitidos_generado;
    panel.dead = dead.filas.len();
    panel.dead_examples = symbol_examples(dead.filas.iter());

    // Long product files, counted on disk under the index's root
    // (the ref worktree's root while `--since` computes the before).
    // The file list comes from `collected_files`, not `facts()`: a
    // full facts decode just for the names would make `--debt` slower
    // than the commands it reuses.
    let root = index.config().root.clone();
    for rel in &index.collected_files() {
        if !pcfg.is_product(rel) {
            continue;
        }
        let Ok(bytes) = std::fs::read(root.join(rel)) else {
            continue;
        };
        let lines = count_lines(&bytes);
        if lines > LONG_FILE_LINES {
            panel.long_files.push(LongFile {
                file: rel.clone(),
                lines,
            });
        }
    }
    panel
        .long_files
        .sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.file.cmp(&b.file)));

    panel
}

// ------------------------------------------------------------------ JSON

fn panel_json(p: &DebtPanel) -> serde_json::Value {
    serde_json::json!({
        "project": p.project,
        "signals": {
            "duplicates": {
                "groups": p.duplicate_groups,
                "redundant_copies": p.redundant_copies,
                "test_groups_omitted": p.duplicate_test_groups_omitted,
                "examples": p.duplicate_examples.iter().map(|e| serde_json::json!({
                    "copies": e.copies,
                    "names": e.names,
                    "symbols": e.symbols,
                    "generated": e.generated,
                })).collect::<Vec<_>>(),
            },
            "near_duplicates": {
                "pairs": p.near_pairs,
                "test_pairs_omitted": p.near_test_pairs_omitted,
                "examples": p.near_examples.iter().map(|e| serde_json::json!({
                    "jaccard": e.jaccard,
                    "tokens": e.tokens,
                    "a": e.a,
                    "b": e.b,
                    "generated": e.generated,
                })).collect::<Vec<_>>(),
            },
            "split_lines": {
                "lines": p.split_lines,
                "symbols": p.split_symbols,
                "examples": p.split_examples.iter().map(|e| serde_json::json!({
                    "module": e.module,
                    "symbols": e.symbols,
                    "groups": e.groups,
                    "concentration": e.concentration,
                })).collect::<Vec<_>>(),
            },
            "concentration": {
                "heaviest_unit": p.heaviest_unit,
                "heaviest_mass_pct": p.heaviest_mass_pct,
                "heaviest_symbol_pct": p.heaviest_symbol_pct,
                "files_50pct": p.files_50pct,
                "files_80pct": p.files_80pct,
                "files": p.files_total,
                "examples": p.concentration_examples.iter().map(|e| serde_json::json!({
                    "unit": e.unit,
                    "mass_pct": e.mass_pct,
                    "symbol_pct": e.symbol_pct,
                })).collect::<Vec<_>>(),
            },
            "liveness": {
                "ALIVE_PRODUCT_WEAK": p.weak,
                "ALIVE_NOT_PRODUCT_in_product_dirs": p.alive_not_product_in_product,
                "DEAD_CANDIDATE": p.dead,
                "dead_generated_omitted": p.dead_generated_omitted,
                "alive_not_product_tests_omitted": p.alive_not_product_tests_omitted,
                "examples": {
                    "ALIVE_PRODUCT_WEAK": p.weak_examples.iter().map(|e| serde_json::json!({
                        "name": e.name, "loc": e.loc,
                    })).collect::<Vec<_>>(),
                    "ALIVE_NOT_PRODUCT_in_product_dirs": p.alive_not_product_examples.iter().map(|e| serde_json::json!({
                        "name": e.name, "loc": e.loc,
                    })).collect::<Vec<_>>(),
                    "DEAD_CANDIDATE": p.dead_examples.iter().map(|e| serde_json::json!({
                        "name": e.name, "loc": e.loc,
                    })).collect::<Vec<_>>(),
                },
            },
            "long_files": {
                "threshold_lines": LONG_FILE_LINES,
                "files": p.long_files.len(),
                "examples": p.long_files.iter().take(TOP).map(|f| serde_json::json!({
                    "file": f.file, "lines": f.lines,
                })).collect::<Vec<_>>(),
            },
        },
        "caveat": CAVEAT_DEBT,
    })
}

fn delta(before: usize, after: usize) -> i64 {
    after as i64 - before as i64
}

fn opt_delta(before: Option<usize>, after: Option<usize>) -> serde_json::Value {
    match (before, after) {
        (Some(b), Some(a)) => serde_json::json!(delta(b, a)),
        _ => serde_json::Value::Null,
    }
}

fn delta_json(before: &DebtPanel, after: &DebtPanel) -> serde_json::Value {
    serde_json::json!({
        "duplicates": {
            "groups": delta(before.duplicate_groups, after.duplicate_groups),
            "redundant_copies": delta(before.redundant_copies, after.redundant_copies),
            "test_groups_omitted": delta(
                before.duplicate_test_groups_omitted,
                after.duplicate_test_groups_omitted,
            ),
        },
        "near_duplicates": {
            "pairs": delta(before.near_pairs, after.near_pairs),
            "test_pairs_omitted": delta(
                before.near_test_pairs_omitted,
                after.near_test_pairs_omitted,
            ),
        },
        "split_lines": {
            "lines": delta(before.split_lines, after.split_lines),
            "symbols": delta(before.split_symbols, after.split_symbols),
        },
        "concentration": {
            "heaviest_mass_pct": after.heaviest_mass_pct - before.heaviest_mass_pct,
            "heaviest_symbol_pct": after.heaviest_symbol_pct - before.heaviest_symbol_pct,
            "files_50pct": opt_delta(before.files_50pct, after.files_50pct),
            "files_80pct": opt_delta(before.files_80pct, after.files_80pct),
        },
        "liveness": {
            "ALIVE_PRODUCT_WEAK": delta(before.weak, after.weak),
            "ALIVE_NOT_PRODUCT_in_product_dirs": delta(
                before.alive_not_product_in_product,
                after.alive_not_product_in_product,
            ),
            "DEAD_CANDIDATE": delta(before.dead, after.dead),
        },
        "long_files": {
            "files": delta(before.long_files.len(), after.long_files.len()),
        },
    })
}

// ------------------------------------------------------------------ text

fn count_text(before: Option<usize>, after: usize) -> String {
    match before {
        Some(b) => format!("{b} → {after} ({:+})", delta(b, after)),
        None => format!("{after}"),
    }
}

fn opt_text(before: Option<usize>, after: Option<usize>) -> String {
    let show = |v: Option<usize>| v.map(|n| n.to_string()).unwrap_or_else(|| "None".to_owned());
    match (before, after) {
        (Some(b), Some(a)) => format!("{} → {} ({:+})", show(Some(b)), show(Some(a)), delta(b, a)),
        _ => show(after),
    }
}

fn print_panel(after: &DebtPanel, before: Option<&DebtPanel>, reference: Option<&str>) {
    let b = |f: &dyn Fn(&DebtPanel) -> usize| before.map(f);
    match reference {
        Some(r) => println!("\n  DEBT — {} (since {}; examples from the working tree)", display(&after.project), display(r)),
        None => println!("\n  DEBT — {}", display(&after.project)),
    }
    println!("  Structural-debt signals. There is no total score on purpose: read them together.\n");

    println!(
        "  Duplicates (identical): {} groups · {} redundant copies",
        count_text(b(&|p: &DebtPanel| p.duplicate_groups), after.duplicate_groups),
        count_text(b(&|p: &DebtPanel| p.redundant_copies), after.redundant_copies),
    );
    for e in &after.duplicate_examples {
        let marca = if e.generated { "  [generated]" } else { "" };
        println!("      ×{}  {}{}", e.copies, e.names.iter().map(|n| display(n)).collect::<Vec<_>>().join(", "), marca);
        for s in e.symbols.iter().take(TOP) {
            println!("            {}", display(s));
        }
        if e.symbols.len() > TOP {
            println!("            … and {} more copies", e.symbols.len() - TOP);
        }
    }
    if after.duplicate_groups > after.duplicate_examples.len() {
        println!(
            "      … and {} more groups — mcview --duplicates",
            after.duplicate_groups - after.duplicate_examples.len()
        );
    } else if after.duplicate_groups > 0 {
        println!("      … all of them — mcview --duplicates");
    }
    if after.duplicate_test_groups_omitted > 0 {
        println!(
            "      ({} duplicate groups are test code, set aside — mcview --duplicates lists them)",
            after.duplicate_test_groups_omitted
        );
    }

    println!(
        "  Near duplicates (type 3): {} pairs",
        count_text(b(&|p: &DebtPanel| p.near_pairs), after.near_pairs)
    );
    for e in &after.near_examples {
        let marca = if e.generated { "  [generated]" } else { "" };
        println!("      {:.2}  ~{} tok  {} ~ {}{}", e.jaccard, e.tokens, display(&e.a), display(&e.b), marca);
    }
    if after.near_pairs > after.near_examples.len() {
        println!(
            "      … and {} more pairs — mcview --duplicates",
            after.near_pairs - after.near_examples.len()
        );
    } else if after.near_pairs > 0 {
        println!("      … all of them — mcview --duplicates");
    }
    if after.near_test_pairs_omitted > 0 {
        println!(
            "      ({} near pairs are test code, set aside — mcview --duplicates lists them)",
            after.near_test_pairs_omitted
        );
    }

    println!(
        "  Split declared lines: {} lines · {} symbols",
        count_text(b(&|p: &DebtPanel| p.split_lines), after.split_lines),
        count_text(b(&|p: &DebtPanel| p.split_symbols), after.split_symbols),
    );
    for e in &after.split_examples {
        println!(
            "      {:28} {:4} sym across {:2} groups · {:.0}% in the largest",
            display(&e.module.chars().take(28).collect::<String>()),
            e.symbols,
            e.groups,
            e.concentration * 100.0
        );
    }
    if after.split_lines > after.split_examples.len() {
        println!(
            "      … and {} more lines — mcview --modules",
            after.split_lines - after.split_examples.len()
        );
    } else if after.split_lines > 0 {
        println!("      … all of them — mcview --modules");
    }

    println!(
        "  Concentration: heaviest line {} holds {:.2}% of the mass with {:.2}% of the symbols",
        display(&after.heaviest_unit), after.heaviest_mass_pct, after.heaviest_symbol_pct
    );
    for e in &after.concentration_examples {
        println!(
            "      {:28} {:6.2}% mass · {:6.2}% symbols",
            display(&e.unit.chars().take(28).collect::<String>()),
            e.mass_pct,
            e.symbol_pct
        );
    }
    println!(
        "      {} files concentrate 50% of usage · {} hold 80%   (of {})",
        opt_text(before.and_then(|p| p.files_50pct), after.files_50pct),
        opt_text(before.and_then(|p| p.files_80pct), after.files_80pct),
        after.files_total
    );
    println!("      … the rest — mcview --map");

    println!(
        "  Liveness: {} ALIVE_PRODUCT_WEAK · {} ALIVE_NOT_PRODUCT in product dirs · {} DEAD_CANDIDATE",
        count_text(b(&|p: &DebtPanel| p.weak), after.weak),
        count_text(
            b(&|p: &DebtPanel| p.alive_not_product_in_product),
            after.alive_not_product_in_product
        ),
        count_text(b(&|p: &DebtPanel| p.dead), after.dead),
    );
    for (label, examples, shown_total) in [
        ("ALIVE_PRODUCT_WEAK", &after.weak_examples, after.weak),
        (
            "ALIVE_NOT_PRODUCT_in_product_dirs",
            &after.alive_not_product_examples,
            after.alive_not_product_in_product,
        ),
        ("DEAD_CANDIDATE", &after.dead_examples, after.dead),
    ] {
        for e in examples {
            println!("      {label}: {} ({})", display(&e.name), display(&e.loc));
        }
        if shown_total > examples.len() {
            println!(
                "      … and {} more — mcview --status {}",
                shown_total - examples.len(),
                if label == "ALIVE_NOT_PRODUCT_in_product_dirs" {
                    "ALIVE_NOT_PRODUCT"
                } else {
                    label
                }
            );
        }
    }
    if after.alive_not_product_tests_omitted > 0 {
        println!(
            "      ({} ALIVE_NOT_PRODUCT symbols are test code, set aside)",
            after.alive_not_product_tests_omitted
        );
    }
    if after.dead_generated_omitted > 0 {
        println!(
            "      ({} DEAD_CANDIDATE in generated code, set aside — as --status does)",
            after.dead_generated_omitted
        );
    }

    println!(
        "  Long product files (>{LONG_FILE_LINES} lines): {} files",
        count_text(
            before.map(|p| p.long_files.len()),
            after.long_files.len()
        )
    );
    for f in after.long_files.iter().take(TOP) {
        println!("      {}  {} lines", display(&f.file), f.lines);
    }
    if after.long_files.len() > TOP {
        println!("      … and {} more", after.long_files.len() - TOP);
    }

    println!("\n  {CAVEAT_DEBT}\n");
}

// ------------------------------------------------------------------- run

pub(crate) fn run(ctx: &mut Ctx) -> i32 {
    let panel = compute(&mut ctx.index, ctx.args.inflation);
    if ctx.args.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(panel_json(&panel))).unwrap()
        );
    } else {
        print_panel(&panel, None, None);
    }
    0
}

/// `--debt --since REF`: the before panel comes from a detached
/// worktree of REF, removed afterwards even on failure — the same
/// mechanism (and the same cleanup) as `--diff REF`. A REF git cannot
/// check out exits 1 with git's own message and leaves nothing behind.
pub(crate) fn run_since(args: &Args, cfg_path: &str, reference: &str) {
    let repo = match repo_of(&config_dir_abs(cfg_path)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let inflation = args.inflation;
    let before = match Index::with_ref_index(&repo, Some(reference), Path::new(cfg_path), |idx| {
        compute(idx, inflation)
    }) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let after = match Index::with_ref_index(&repo, None, Path::new(cfg_path), |idx| {
        compute(idx, inflation)
    }) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    if args.json {
        let out = serde_json::json!({
            "project": after.project,
            "since": reference,
            "before": panel_json(&before),
            "after": panel_json(&after),
            "delta": delta_json(&before, &after),
            "caveat": CAVEAT_DEBT,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(out)).unwrap()
        );
    } else {
        print_panel(&after, Some(&before), Some(reference));
    }
}
