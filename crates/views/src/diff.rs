//! Diff mode — what a change did to the repository, over EXPORTED snapshots.
//!
//! Rust mirror of `views/diff.py`'s `compare` and `verdict`. The snapshot
//! itself is NOT built here: building one is extraction + `git worktree`
//! subprocess work (`snapshot_of`, out of scope for this ticket). The input
//! is the serialized snapshot the oracle export carries — symbols by
//! (file, name) with their area, dead/weak sets, heatmap rows and
//! concentration, skeleton fingerprints (`esqueletos`) and skeleton
//! n-grams (`grams`) — exactly what `Snapshot.__init__` computes once.
//!
//! Parity notes:
//! - Iteration follows the export's list order (the oracle's dict
//!   insertion order), never a hash table. Python iterates *sets*
//!   (`nuevos`, `dead - dead`, touched files), whose order depends on the
//!   process hash seed; the emitted *contents* are exact either way, and
//!   the twin tie-break (`j > best`, first maximum wins) follows the
//!   exported `grams` order, as Python follows `before.grams.items()`.
//! - `round(x, 2)` is Python's round-half-even on the decimal value,
//!   mirrored with `round_ties_even` (as in `heatmap::deletion_risk`).
//! - The heat sum goes through Neumaier compensated summation, like
//!   CPython's `sum()` (see `heatmap`'s note); the touched-file order is
//!   the export's first-seen order.

use crate::heatmap::{Concentration, FileMass};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// A symbol identity without the line: `(file, name)`. This is the key
/// `Snapshot` uses so that inserting one line above does not rename
/// everything below it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SymKey {
    pub file: String,
    pub name: String,
}

/// One exported snapshot symbol: `(file, name, area)` as `Snapshot` stores.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SnapshotSymbol {
    pub file: String,
    pub name: String,
    pub area: String,
}

/// One `grams` entry: skeleton 5-grams of one (file, name), sorted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GramEntry {
    pub file: String,
    pub name: String,
    pub grams: Vec<String>,
}

/// One `esqueletos` entry: the 8-hex-char skeleton fingerprint prefix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EsqueletoEntry {
    pub file: String,
    pub name: String,
    pub fingerprint: String,
}

/// One FIRM edge (`strong_edges`) at snapshot time, with the line of each
/// end. Identity across snapshots is `(origin file, origin name) ->
/// (target file, target name)`: a line shift is not a new edge.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SnapshotEdge {
    pub origin_file: String,
    pub origin_name: String,
    pub origin_line: u32,
    pub target_file: String,
    pub target_name: String,
    pub target_line: u32,
}

/// One direct, firm use of `target` from product code, at the call site
/// `line` of `origin` (T-RUST-19DM). The snapshot keeps the sites, already
/// filtered (real calls only, no test code, no impl of the target's own
/// type); `compare` asks whether a symbol lost its last one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProductUse {
    pub target_file: String,
    pub target_name: String,
    pub origin_file: String,
    pub origin_name: String,
    /// 1-based line of the call in `origin`.
    pub line: u32,
}

/// The serialized `Snapshot`: everything `compare` reads, nothing more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// `(file, name, area)` triples, in export (insertion) order.
    pub symbols: Vec<SnapshotSymbol>,
    pub dead: Vec<SymKey>,
    pub weak: Vec<SymKey>,
    /// `ALIVE_NOT_PRODUCT`: reachable, but never from a product root (a
    /// test, a script, a directory left out of `product_dirs`). Default
    /// keeps every golden and old snapshot readable: absent means none.
    #[serde(default)]
    pub alive_not_product: Vec<SymKey>,
    /// `heatmap.by_file` rows.
    pub rows: Vec<FileMass>,
    pub conc: Concentration,
    pub esqueletos: Vec<EsqueletoEntry>,
    pub grams: Vec<GramEntry>,
    /// `cfg.jaccard_threshold` at snapshot time; `compare` reads the
    /// BEFORE snapshot's threshold, as Python does.
    pub jaccard_threshold: f64,
    /// Firm edges with both ends resolved, deduplicated by symbol pair.
    /// Default keeps the pre-edge goldens (and any hand-built snapshot)
    /// deserializable: no edges means no new-edge signal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<SnapshotEdge>,
    /// Direct firm uses from product code, one per call site (T-RUST-19DM).
    /// Default keeps every old golden and memoized snapshot readable: no
    /// uses means no `lost_last_product_use`, never a false loss.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub product_uses: Vec<ProductUse>,
}

impl Snapshot {
    fn symbol(&self, key: &SymKey) -> Option<&SnapshotSymbol> {
        self.symbols
            .iter()
            .find(|s| s.file == key.file && s.name == key.name)
    }

    /// `Snapshot.by_area`: symbol count per area.
    pub fn by_area(&self) -> BTreeMap<String, i64> {
        let mut d: BTreeMap<String, i64> = BTreeMap::new();
        for s in &self.symbols {
            *d.entry(s.area.clone()).or_default() += 1;
        }
        d
    }
}

/// A new function whose skeleton already existed before the change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DupIntroducida {
    pub name: String,
    pub file: String,
    pub area: String,
    pub jaccard: f64,
    /// `"{twin_name} ({twin_file})"`.
    pub twin: String,
}

/// A symbol that is dead after the change and was not dead before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HuerfanoNuevo {
    pub name: String,
    pub file: String,
    pub area: String,
    /// True when the symbol was born in this diff (it is not in the before
    /// snapshot): a new symbol nothing references, not an old one that lost
    /// its callers. Both force `review`; the word only says which.
    pub nuevo: bool,
}

/// A symbol defined before and after that had at least one direct, firm
/// use from product code in the base and none in the head (T-RUST-19DM).
/// Different question from [`PerdidaProduccion`]: that one asks whether the
/// symbol is still *reachable* from a product root (its liveness grade), this
/// one whether product code still *calls* it directly. A symbol can be
/// `ALIVE_NOT_PRODUCT` in the base already and lose its last real caller
/// without any grade changing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LostProductUse {
    pub symbol: String,
    pub path: String,
    /// Distinct product call sites of the symbol in the base.
    pub base_uses: usize,
    /// The same in the head; zero by construction (a non-zero one is not a
    /// loss and is not listed).
    pub head_uses: usize,
    /// `file:line` of each base use, ordered by file and line.
    pub evidence_lines: Vec<String>,
}

/// A symbol that lost its product use but stayed alive: it existed before
/// and after, and went from `ALIVE_PRODUCT` to a weaker grade. A symbol
/// that became `DEAD_CANDIDATE` is not here: it is in
/// [`DiffReport::huerfanos_nuevos`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PerdidaProduccion {
    pub name: String,
    pub file: String,
    /// Liveness grade before the change (`ALIVE_PRODUCT`).
    pub antes: String,
    /// Liveness grade after it (`ALIVE_NOT_PRODUCT` or
    /// `ALIVE_PRODUCT_WEAK`).
    pub ahora: String,
}

/// A firm edge that the branch adds into a symbol the base already called
/// from many places. `origin` is `file:line`; `target` is the destination
/// symbol id (`file:line:name`); `callers` is the destination's firm fan-in
/// in the BASE snapshot.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NewEdge {
    pub origin: String,
    pub target: String,
    pub callers: usize,
}

/// The typed signals of `compare` — no single score, by design.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiffReport {
    pub duplicacion_introducida: Vec<DupIntroducida>,
    pub huerfanos_nuevos: Vec<HuerfanoNuevo>,
    /// Symbols still present that were `ALIVE_PRODUCT` and now are alive
    /// only through tests or an ambiguous name. Default keeps old reports
    /// readable.
    #[serde(default)]
    pub perdieron_produccion: Vec<PerdidaProduccion>,
    /// Symbols defined before and after that lost their last direct product
    /// use (T-RUST-19DM): at least one firm call from product code in the
    /// base, none in the head. Default keeps old reports readable.
    #[serde(default)]
    pub lost_last_product_use: Vec<LostProductUse>,
    /// Firm edges new in the branch, with their destination's base fan-in,
    /// ordered by `callers` descending and filtered at the `fan_in` the
    /// report was computed with ([`compare_with_fan_in`]).
    #[serde(default)]
    pub new_edges: Vec<NewEdge>,
    pub net_symbols: BTreeMap<String, i64>,
    pub net_total: i64,
    pub debiles_delta: i64,
    pub concentration: DiffConcentration,
    pub change_heat_pct: f64,
    pub files_touched: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiffConcentration {
    pub before: Option<usize>,
    pub after: Option<usize>,
}

/// CPython's built-in `sum()` for floats (Neumaier compensated summation);
/// see `heatmap` for why every oracle `sum()` is mirrored through here.
fn py_sum(items: impl Iterator<Item = f64>) -> f64 {
    let mut sum = 0.0f64;
    let mut compensated = 0.0f64;
    for x in items {
        let t = sum + x;
        if sum.abs() >= x.abs() {
            compensated += (sum - t) + x;
        } else {
            compensated += (x - t) + sum;
        }
        sum = t;
    }
    sum + compensated
}

/// Python `round(x, 2)`: round-half-even on the scaled decimal value.
fn round2(x: f64) -> f64 {
    (x * 100.0).round_ties_even() / 100.0
}

/// Default `--fan-in`: a destination counts as shared from 5 firm callers.
pub const DEFAULT_FAN_IN: usize = 5;

const ALIVE_PRODUCT: &str = "ALIVE_PRODUCT";
const ALIVE_PRODUCT_WEAK: &str = "ALIVE_PRODUCT_WEAK";
const ALIVE_NOT_PRODUCT: &str = "ALIVE_NOT_PRODUCT";
const DEAD_CANDIDATE: &str = "DEAD_CANDIDATE";

/// The liveness grade of every symbol of a snapshot. `DEAD_CANDIDATE` wins
/// over the weaker grades, so a symbol listed in two sets reads as dead.
fn levels(s: &Snapshot) -> BTreeMap<SymKey, &'static str> {
    let dead: BTreeSet<&SymKey> = s.dead.iter().collect();
    let weak: BTreeSet<&SymKey> = s.weak.iter().collect();
    let not_product: BTreeSet<&SymKey> = s.alive_not_product.iter().collect();
    let mut out: BTreeMap<SymKey, &'static str> = BTreeMap::new();
    for sym in &s.symbols {
        let key = SymKey {
            file: sym.file.clone(),
            name: sym.name.clone(),
        };
        let level = if dead.contains(&key) {
            DEAD_CANDIDATE
        } else if weak.contains(&key) {
            ALIVE_PRODUCT_WEAK
        } else if not_product.contains(&key) {
            ALIVE_NOT_PRODUCT
        } else {
            ALIVE_PRODUCT
        };
        out.insert(key, level);
    }
    out
}

/// `views/diff.py:compare(before, after)` over the exported snapshots,
/// with the default fan-in ([`DEFAULT_FAN_IN`]).
pub fn compare(before: &Snapshot, after: &Snapshot) -> DiffReport {
    compare_with_fan_in(before, after, DEFAULT_FAN_IN)
}

/// [`compare`] with the `--fan-in N` threshold: `new_edges` keeps only the
/// branch's new firm edges whose destination had at least `fan_in` firm
/// callers in the base.
pub fn compare_with_fan_in(before: &Snapshot, after: &Snapshot, fan_in: usize) -> DiffReport {
    let key_of = |s: &SnapshotSymbol| SymKey {
        file: s.file.clone(),
        name: s.name.clone(),
    };
    let before_keys: BTreeSet<SymKey> = before.symbols.iter().map(key_of).collect();
    let after_keys: BTreeSet<SymKey> = after.symbols.iter().map(key_of).collect();
    let nuevos: BTreeSet<SymKey> = after_keys.difference(&before_keys).cloned().collect();
    let gone: BTreeSet<SymKey> = before_keys.difference(&after_keys).cloned().collect();

    // -- duplication introduced: a new function whose skeleton ALREADY existed --
    let threshold = before.jaccard_threshold;
    let mut dup_intro: Vec<DupIntroducida> = Vec::new();
    for s in after.symbols.iter().filter(|s| nuevos.contains(&key_of(s))) {
        let sid = key_of(s);
        let Some(g_entry) = after
            .grams
            .iter()
            .find(|g| g.file == sid.file && g.name == sid.name)
        else {
            continue;
        };
        if g_entry.grams.is_empty() {
            continue;
        }
        let g: BTreeSet<&str> = g_entry.grams.iter().map(String::as_str).collect();
        let mut best = 0.0f64;
        let mut contra: Option<&GramEntry> = None;
        for old in &before.grams {
            if old.file == sid.file && old.name == sid.name {
                continue;
            }
            let gv: BTreeSet<&str> = old.grams.iter().map(String::as_str).collect();
            let inter = g.intersection(&gv).count();
            if inter < 3 {
                continue;
            }
            let union = g.len() + gv.len() - inter;
            let j = inter as f64 / union as f64;
            if j > best {
                best = j;
                contra = Some(old);
            }
        }
        if best >= threshold {
            if let Some(contra) = contra {
                dup_intro.push(DupIntroducida {
                    name: s.name.clone(),
                    file: s.file.clone(),
                    area: s.area.clone(),
                    jaccard: round2(best),
                    twin: format!("{} ({})", contra.name, contra.file),
                });
            }
        }
    }

    // -- new orphans -----------------------------------------------------------
    let before_dead: BTreeSet<&SymKey> = before.dead.iter().collect();
    let mut huerfanos: Vec<HuerfanoNuevo> = Vec::new();
    for sid in &after.dead {
        if before_dead.contains(sid) {
            continue;
        }
        let Some(sym) = after.symbol(sid) else {
            continue;
        };
        huerfanos.push(HuerfanoNuevo {
            name: sym.name.clone(),
            file: sym.file.clone(),
            area: sym.area.clone(),
            nuevo: nuevos.contains(sid),
        });
    }

    // -- lost product use, still alive ----------------------------------------
    // A symbol that existed before and after, `ALIVE_PRODUCT` before and now
    // alive only through a test (`ALIVE_NOT_PRODUCT`) or an ambiguous name
    // (`ALIVE_PRODUCT_WEAK`). `DEAD_CANDIDATE` wins over both and is already
    // in `huerfanos_nuevos`, so the two lists never duplicate a symbol.
    let before_levels = levels(before);
    let after_levels = levels(after);
    let mut perdieron: Vec<PerdidaProduccion> = Vec::new();
    let mut seen_loss: BTreeSet<SymKey> = BTreeSet::new();
    for s in &before.symbols {
        let sid = key_of(s);
        if !seen_loss.insert(sid.clone()) {
            continue;
        }
        let (Some(&antes), Some(&ahora)) = (before_levels.get(&sid), after_levels.get(&sid))
        else {
            continue;
        };
        if antes == ALIVE_PRODUCT && matches!(ahora, ALIVE_NOT_PRODUCT | ALIVE_PRODUCT_WEAK) {
            perdieron.push(PerdidaProduccion {
                name: s.name.clone(),
                file: s.file.clone(),
                antes: antes.to_owned(),
                ahora: ahora.to_owned(),
            });
        }
    }

    // -- lost last product use ------------------------------------------------
    // Direct product call sites per target, base and head. A symbol defined
    // in both with at least one base use and no head use lost its last one.
    // `perdieron_produccion` above reads the liveness grade (reachability
    // from a product root); this reads the direct calls, so it also sees the
    // symbol that was already ALIVE_NOT_PRODUCT in the base (#2060).
    let sites = |s: &Snapshot| -> BTreeMap<SymKey, BTreeSet<(String, u32)>> {
        let mut m: BTreeMap<SymKey, BTreeSet<(String, u32)>> = BTreeMap::new();
        for u in &s.product_uses {
            m.entry(SymKey {
                file: u.target_file.clone(),
                name: u.target_name.clone(),
            })
            .or_default()
            .insert((u.origin_file.clone(), u.line));
        }
        m
    };
    let base_sites = sites(before);
    let head_sites = sites(after);
    let mut lost: Vec<LostProductUse> = Vec::new();
    let mut seen_lost: BTreeSet<SymKey> = BTreeSet::new();
    for s in &before.symbols {
        let sid = key_of(s);
        if !seen_lost.insert(sid.clone()) || !after_keys.contains(&sid) {
            continue;
        }
        let Some(base_hits) = base_sites.get(&sid) else {
            continue;
        };
        if head_sites.get(&sid).is_some_and(|h| !h.is_empty()) {
            continue;
        }
        lost.push(LostProductUse {
            symbol: s.name.clone(),
            path: s.file.clone(),
            base_uses: base_hits.len(),
            head_uses: 0,
            evidence_lines: base_hits
                .iter()
                .map(|(file, line)| format!("{file}:{line}"))
                .collect(),
        });
    }

    // -- net per area ----------------------------------------------------------
    let a_antes = before.by_area();
    let a_despues = after.by_area();
    let mut neto: BTreeMap<String, i64> = BTreeMap::new();
    for k in a_antes.keys().chain(a_despues.keys()) {
        neto.entry(k.clone()).or_insert_with(|| {
            a_despues.get(k).copied().unwrap_or(0) - a_antes.get(k).copied().unwrap_or(0)
        });
    }

    // -- new firm edges into already-shared symbols ---------------------------
    // Identity is the symbol pair, not the line: a line shift is not a new
    // edge. The fan-in counted is the BASE one, before the branch's calls.
    let pair = |e: &SnapshotEdge| {
        (
            (e.origin_file.clone(), e.origin_name.clone()),
            (e.target_file.clone(), e.target_name.clone()),
        )
    };
    let before_pairs: BTreeSet<((String, String), (String, String))> =
        before.edges.iter().map(pair).collect();
    let mut base_callers: BTreeMap<(String, String), BTreeSet<(String, String)>> = BTreeMap::new();
    for e in &before.edges {
        base_callers
            .entry((e.target_file.clone(), e.target_name.clone()))
            .or_default()
            .insert((e.origin_file.clone(), e.origin_name.clone()));
    }
    let mut new_edges: Vec<NewEdge> = Vec::new();
    let mut seen_pairs: BTreeSet<((String, String), (String, String))> = BTreeSet::new();
    for e in &after.edges {
        let key = pair(e);
        if before_pairs.contains(&key) || !seen_pairs.insert(key) {
            continue;
        }
        let callers = base_callers
            .get(&(e.target_file.clone(), e.target_name.clone()))
            .map(|s| s.len())
            .unwrap_or(0);
        new_edges.push(NewEdge {
            origin: format!("{}:{}", e.origin_file, e.origin_line),
            target: format!("{}:{}:{}", e.target_file, e.target_line, e.target_name),
            callers,
        });
    }
    new_edges.sort_by(|a, b| {
        b.callers
            .cmp(&a.callers)
            .then_with(|| a.origin.cmp(&b.origin))
            .then_with(|| a.target.cmp(&b.target))
    });
    new_edges.retain(|e| e.callers >= fan_in);

    // -- mass ------------------------------------------------------------------
    let mass_after: BTreeMap<&str, f64> = after
        .rows
        .iter()
        .map(|f| (f.file.as_str(), f.pct))
        .collect();
    // Touched files in first-seen order (new files from `after`, then gone).
    let mut touched: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for s in after.symbols.iter().filter(|s| nuevos.contains(&key_of(s))) {
        if seen.insert(s.file.clone()) {
            touched.push(s.file.clone());
        }
    }
    for s in before.symbols.iter().filter(|s| gone.contains(&key_of(s))) {
        if seen.insert(s.file.clone()) {
            touched.push(s.file.clone());
        }
    }
    let heat = py_sum(
        touched
            .iter()
            .map(|a| mass_after.get(a.as_str()).copied().unwrap_or(0.0)),
    );
    let files_touched = touched.len();

    DiffReport {
        net_total: neto.values().sum(),
        duplicacion_introducida: dup_intro,
        huerfanos_nuevos: huerfanos,
        perdieron_produccion: perdieron,
        lost_last_product_use: lost,
        new_edges,
        net_symbols: neto,
        debiles_delta: after.weak.len() as i64 - before.weak.len() as i64,
        concentration: DiffConcentration {
            before: before.conc.archivos_50pct,
            after: after.conc.archivos_50pct,
        },
        change_heat_pct: round2(heat),
        files_touched,
    }
}

/// The `NEW EDGES INTO SHARED SYMBOLS` section, or `None` when the report
/// has no new edge (then the section does not appear at all).
pub fn new_edges_section(edges: &[NewEdge]) -> Option<String> {
    if edges.is_empty() {
        return None;
    }
    let mut out = String::from("  NEW EDGES INTO SHARED SYMBOLS");
    for e in edges {
        let caller = if e.callers == 1 { "caller" } else { "callers" };
        out.push_str(&format!(
            "\n    {} → {}  ({} {caller})",
            e.origin, e.target, e.callers
        ));
    }
    Some(out)
}

/// At most five names in a signal line; the full list stays in the JSON field.
fn few_names(names: &[String]) -> String {
    const MAX: usize = 5;
    if names.len() <= MAX {
        return names.join(", ");
    }
    format!("{}, and {} more", names[..MAX].join(", "), names.len() - MAX)
}

/// The reading of a `DiffReport`: a label plus the signals that fired.
/// NOT a score — see the module note.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub label: String,
    pub signals: Vec<String>,
}

/// `views/diff.py:verdict(d)`.
///
/// `clean` is not "no signals": a report with any orphan, any lost product
/// reachability or any lost last product use is `review` even if the label
/// would otherwise be clean (T-RUST-19DM). Other signals (NET-REDUCE, cold
/// surface) stay informative without forcing review, as before.
pub fn verdict(d: &DiffReport) -> Verdict {
    let mut signals: Vec<String> = Vec::new();
    let mut revisar = false;
    if !d.duplicacion_introducida.is_empty() {
        revisar = true;
        signals.push(format!(
            "introduces {} function(s) with a structural twin already in the repo",
            d.duplicacion_introducida.len()
        ));
    }
    let nuevos_huerfanos = d.huerfanos_nuevos.iter().filter(|h| h.nuevo).count();
    if nuevos_huerfanos > 0 {
        revisar = true;
        signals.push(format!(
            "adds {nuevos_huerfanos} symbol(s) that nothing references"
        ));
    }
    let viejos_huerfanos = d.huerfanos_nuevos.len() - nuevos_huerfanos;
    if viejos_huerfanos > 0 {
        revisar = true;
        let names: Vec<String> = d
            .huerfanos_nuevos
            .iter()
            .filter(|h| !h.nuevo)
            .map(|h| format!("{} ({})", h.name, h.file))
            .collect();
        signals.push(format!(
            "{viejos_huerfanos} existing symbol(s) lost every reference: {}",
            few_names(&names)
        ));
    }
    if !d.perdieron_produccion.is_empty() {
        revisar = true;
        let names: Vec<String> = d
            .perdieron_produccion
            .iter()
            .map(|p| format!("{} ({})", p.name, p.file))
            .collect();
        signals.push(format!(
            "{} símbolo(s) quedaron vivos solo por tests o por nombre ambiguo: {}",
            d.perdieron_produccion.len(),
            names.join(", ")
        ));
    }
    if !d.lost_last_product_use.is_empty() {
        revisar = true;
        let names: Vec<String> = d
            .lost_last_product_use
            .iter()
            .map(|p| format!("{} ({})", p.symbol, p.path))
            .collect();
        signals.push(format!(
            "{} symbol(s) lost their last direct product use: {}",
            d.lost_last_product_use.len(),
            few_names(&names)
        ));
    }
    if d.net_symbols.get("core").copied().unwrap_or(0) > 0 && d.change_heat_pct < 0.05 {
        signals.push("adds surface to the core in a cold zone (mass < 0.05%)".to_owned());
    }
    if d.net_total < 0 {
        signals.push(format!("NET-REDUCE: {} fewer symbols", d.net_total.abs()));
    }

    if signals.is_empty() {
        return Verdict {
            label: "clean".to_owned(),
            signals,
        };
    }
    if revisar
        || signals
            .iter()
            .any(|s| s.starts_with("introduces") || s.starts_with("adds"))
    {
        return Verdict {
            label: "review".to_owned(),
            signals,
        };
    }
    Verdict {
        label: "clean".to_owned(),
        signals,
    }
}
