//! Diff mode — what a change did to the repository, over EXPORTED snapshots.
//!
//! Rust mirror of `views/diff.py`'s `compare` and `verdict`. The snapshot
//! itself is NOT built here: building one is extraction + `git worktree`
//! subprocess work (`snapshot_of`, out of scope for this ticket). The input
//! is the serialized snapshot the oracle export carries — symbols by
//! (file, name) with their area, dead/weak sets, heatmap rows and
//! concentration and skeleton n-grams
//! (`grams`) — exactly what `Snapshot.__init__` computes once.
//!
//! Parity notes:
//! - Iteration follows the export's list order (the oracle's dict
//!   insertion order), never a hash table. Python iterates *sets*
//!   (`nuevos`, `dead - dead`, touched files), whose order depends on the
//!   process hash seed; the emitted *contents* are exact either way.
//! - T-RUST-19DG: every old function over the jaccard threshold is a twin
//!   (the oracle kept only the first maximum), each with a `confidence`,
//!   and the list is sorted by confidence descending. The extra evidence
//!   (statements, calls, fields) travels in the snapshot's `grams`
//!   entries; an old snapshot without it still compares, with size 0.
//!   The headline counts new functions by their best twin; a twin whose
//!   original left the head is a move (counted apart, never counted as a
//!   duplicate), and a test-test pair is a shared template, not a duplicate.
//! - `round(x, 2)` is Python's round-half-even on the decimal value,
//!   mirrored with `round_ties_even` (as in `heatmap::deletion_risk`).
//! - The heat sum goes through Neumaier compensated summation, like
//!   CPython's `sum()` (see `heatmap`'s note); the touched-file order is
//!   the export's first-seen order.

use crate::display::display;
use crate::exists::{is_zero, names_agree};
use crate::heatmap::{py_sum, Concentration, FileMass};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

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

/// One `grams` entry: skeleton 5-grams of one (file, name), sorted, plus
/// the evidence the twin confidence reads (T-RUST-19DG): the skeleton's
/// top-level statements, the calls it makes and the fields/attributes it
/// reads. Defaults keep the pre-19DG goldens and cached snapshots readable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GramEntry {
    pub file: String,
    pub name: String,
    pub grams: Vec<String>,
    /// Top-level statements of the skeleton (`duplicates::statement_count`).
    #[serde(default)]
    pub statements: usize,
    /// Names of the functions this one calls, sorted and deduplicated.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<String>,
    /// Field/attribute names read inside the function (Python/TS
    /// attributes), sorted and deduplicated; a name that is also a call
    /// stays only in `calls`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    /// Every name the body uses except its own locals, sorted and
    /// deduplicated: what the function is about, where the skeleton only
    /// says how it is laid out. Empty in a snapshot written before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// True when the symbol lives in test scope at snapshot time: its area
    /// is `test`, or it carries `#[test]`/`#[cfg(test)]`. The diff still
    /// checks callers: a real test is an entry point nothing calls, while a
    /// helper in test scope is called by tests (T-RUST-19DG).
    #[serde(default, skip_serializing_if = "is_false")]
    pub test: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One function under the minimum statements. Its shape alone proves
/// nothing, so it is compared whole: same skeleton and same names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmallEntry {
    pub file: String,
    pub name: String,
    /// `duplicates::small_fingerprint`: `None` when the body is trivial.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    pub statements: usize,
    /// Every name the body references, sorted and deduplicated.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refs: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub test: bool,
}

impl SmallEntry {
    fn same_body(&self, other: &SmallEntry) -> bool {
        self.fingerprint.is_some()
            && self.fingerprint == other.fingerprint
            && self.refs == other.refs
    }

    fn key(&self) -> (&str, &str) {
        (self.file.as_str(), self.name.as_str())
    }

    /// The entry the twin confidence reads.
    fn as_gram(&self) -> GramEntry {
        GramEntry {
            file: self.file.clone(),
            name: self.name.clone(),
            grams: Vec::new(),
            statements: self.statements,
            calls: self.refs.clone(),
            fields: Vec::new(),
            names: self.refs.clone(),
            test: self.test,
        }
    }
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
    /// Every origin merged into this edge is test code: its area is `test`
    /// or that very definition (file, line and name) sits in test scope. A
    /// production function that shares its name with a test is not one.
    /// Default keeps the goldens and old snapshots readable.
    #[serde(default, skip_serializing_if = "is_false")]
    pub origin_test: bool,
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
    pub grams: Vec<GramEntry>,
    /// Functions under the minimum statements, which have no `grams`.
    /// Default keeps the goldens and old snapshots readable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub small: Vec<SmallEntry>,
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
    /// `(file, name) -> symbol`, built once for the loops that look ids up:
    /// a repeated key keeps the FIRST one, exactly what the old linear
    /// `find` returned.
    fn index(&self) -> HashMap<(&str, &str), &SnapshotSymbol> {
        let mut by_key = HashMap::with_capacity(self.symbols.len());
        for s in &self.symbols {
            by_key
                .entry((s.file.as_str(), s.name.as_str()))
                .or_insert(s);
        }
        by_key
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

/// The components behind one twin's [`DupIntroducida::confidence`], all
/// visible in the report (T-RUST-19DG). Each score is in `0..=1`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TwinComponents {
    /// Shape jaccard (`jaccard` before rounding): the skeleton n-gram overlap.
    pub shape: f64,
    /// Size agreement: statement-count ratio times how substantial the
    /// smaller function is (`MIN_STATEMENTS_FN` statements saturate it).
    pub size: f64,
    /// Shared references, weighted by rarity: a call only this pair makes is
    /// full evidence (`1`), a call every function makes is almost none; a
    /// field/attribute read counts half. `0` when they share nothing.
    pub refs: f64,
    /// Top-level statements of the new function and of its twin.
    pub statements: usize,
    pub twin_statements: usize,
    /// Calls both functions make (sorted).
    #[serde(default)]
    pub shared_calls: Vec<String>,
    /// Fields/attributes both read (sorted); a name that is also a shared
    /// call is not repeated here.
    #[serde(default)]
    pub shared_fields: Vec<String>,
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
    /// `0..=1`: how much the twin looks like a real duplicate and not a
    /// shape coincidence. At or above [`ALTA_CONFIANZA`] it is counted as
    /// a likely duplicate; below, as shape-only.
    #[serde(default)]
    pub confidence: f64,
    /// The components `confidence` is computed from.
    #[serde(default)]
    pub components: TwinComponents,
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

/// Un subcomando del propio proyecto que tenía una invocación de producción
/// en la base y ninguna en HEAD (T-RUST-19CV): `palabras` son las palabras
/// del subcomando (`config env-cache`) y `evidencia`, `archivo:línea` de cada
/// invocación perdida en la base. La lectura de invocaciones vive en el CLI
/// (`cmd_diff`), que llena la lista; `compare` la deja vacía.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct InvocacionPerdida {
    pub palabras: Vec<String>,
    pub evidencia: Vec<String>,
}

/// Un símbolo que una entrada alcanzaba en la base y ya no alcanza en HEAD
/// (T-RUST-19EA): `nivel` es su nivel de vida en HEAD, o `"gone"` si el
/// símbolo ya no existe allí. La identidad es la de [`SymKey`] (`file`,
/// `name`), la misma con que `compare` empareja los snapshots: mover un
/// símbolo de línea no es una pérdida de alcance.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SimboloAlcancePerdido {
    pub symbol: String,
    pub path: String,
    pub nivel: String,
}

/// Lo que una entrada de `--diff --from` dejó de alcanzar entre la base y
/// HEAD (T-RUST-19EA). `compare` lo deja vacío (el alcance se corre en el
/// CLI, como las invocaciones) y el CLI lo llena; sin `--from` no aparece.
/// Si la entrada no resuelve en la base, `error` lo dice y `perdidos` va
/// vacío; si no existe en HEAD, `existe_en_head` es falso y la lista trae
/// igual todo lo que alcanzaba. `perdidos_fuera` cuenta los símbolos que
/// el `limit` dejó fuera de `perdidos`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlcancePerdido {
    pub entrada: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub existe_en_head: bool,
    pub perdidos: Vec<SimboloAlcancePerdido>,
    pub perdidos_fuera: usize,
    pub caveat: String,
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
    /// Twin pairs dropped because the original no longer exists in the head
    /// (it moved file or was removed): a move is not a duplicate. Reported
    /// apart and never counted as likely or shape-only. Default keeps the
    /// goldens and old reports readable (T-RUST-19DG).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub movidas: usize,
    /// Pairs with the same layout that work on other names: not duplicates,
    /// counted apart.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub other_names: usize,
    /// New functions under the minimum statements with no identical twin:
    /// their shape was not compared, so the report does not vouch for them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub too_small: Vec<SymKey>,
    /// Subcommands of this project that had a production invocation in the
    /// base and none in HEAD (T-RUST-19CV). `compare` leaves it empty (the
    /// scan needs the repository, not the snapshots) and the CLI fills it;
    /// default keeps the goldens and old reports readable.
    #[serde(default)]
    pub invocaciones_perdidas: Vec<InvocacionPerdida>,
    /// Por entrada pedida con `--from`, lo que dejó de alcanzar entre la
    /// base y HEAD (T-RUST-19EA). `compare` lo deja vacío y el CLI lo
    /// llena; vacío también es «no se pidió», así que el JSON solo lo
    /// trae cuando se pidió. Default keeps the goldens readable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alcance_perdido: Vec<AlcancePerdido>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiffConcentration {
    pub before: Option<usize>,
    pub after: Option<usize>,
}

/// Python `round(x, 2)`: round-half-even on the scaled decimal value.
fn round2(x: f64) -> f64 {
    (x * 100.0).round_ties_even() / 100.0
}

/// Default `--fan-in`: a destination counts as shared from 5 firm callers.
pub const DEFAULT_FAN_IN: usize = 5;

/// At or above this confidence a structural twin is counted as a likely
/// duplicate; below it, as shape-only (T-RUST-19DG).
///
/// The weights make the cut structural, not a taste: a 1-statement twin
/// tops out at `0.4 + 0.35·0.25 + 0.25·1 = 0.7375` (shape full, refs at the
/// pair-only maximum, size at the `MIN_STATEMENTS_FN` floor), while a twin
/// with full shape and full size already reaches `0.75`. So every getter
/// stays shape-only and every same-shape same-size twin counts, without a
/// magic number in between.
pub const ALTA_CONFIANZA: f64 = 0.75;

/// Weights of the confidence: shape is the base evidence, size tells a
/// trivial match from a substantial one, refs (calls/fields) is what shape
/// alone cannot see. They sum to 1.
const PESO_FORMA: f64 = 0.4;
const PESO_TAMANO: f64 = 0.35;
const PESO_REFS: f64 = 0.25;

/// How many functions call each name and how many read each field across
/// both snapshots, so a shared reference weighs what it is worth: a call
/// every function makes separates nothing, a call only the pair makes is the
/// strongest evidence (T-RUST-19DG).
#[derive(Default)]
struct RefStats {
    calls: BTreeMap<String, usize>,
    fields: BTreeMap<String, usize>,
}

impl RefStats {
    fn of(before: &Snapshot, after: &Snapshot) -> Self {
        // One entry per function identity: a function alive on both sides
        // appears in both snapshots and must not weigh twice.
        let mut by_key: BTreeMap<(&str, &str), &GramEntry> = BTreeMap::new();
        for g in before.grams.iter().chain(after.grams.iter()) {
            by_key.insert((g.file.as_str(), g.name.as_str()), g);
        }
        let mut st = RefStats::default();
        for g in by_key.values() {
            for c in &g.calls {
                *st.calls.entry(c.clone()).or_default() += 1;
            }
            for f in &g.fields {
                *st.fields.entry(f.clone()).or_default() += 1;
            }
        }
        st
    }

    /// Evidence of the shared names: `1/df` each, the fraction of functions
    /// that make that call. A call only the pair makes is `0.5`.
    fn shared(&self, names: &[String], df: &BTreeMap<String, usize>) -> f64 {
        names
            .iter()
            .map(|n| 1.0 / df.get(n).copied().filter(|&d| d > 0).unwrap_or(1) as f64)
            .sum()
    }
}

/// Jaccard of a function's 5-grams against another entry's.
fn jaccard_of(g: &BTreeSet<&str>, other: &GramEntry) -> f64 {
    let o: BTreeSet<&str> = other.grams.iter().map(String::as_str).collect();
    let inter = g.intersection(&o).count();
    let union = g.len() + o.len() - inter;
    if union == 0 {
        return 0.0;
    }
    inter as f64 / union as f64
}

/// The confidence of one twin and its components (T-RUST-19DG).
fn twin_confidence(
    nuevo: &GramEntry,
    original: &GramEntry,
    shape: f64,
    stats: &RefStats,
) -> (f64, TwinComponents) {
    let (a, b) = (nuevo.statements, original.statements);
    let (menor, mayor) = (a.min(b), a.max(b));
    let acuerdo = if mayor == 0 {
        0.0
    } else {
        menor as f64 / mayor as f64
    };
    // A 1-statement body matches everything: its substance caps at the
    // same floor `duplicates` uses to decide a function is worth queuing.
    let sustancia = (menor as f64 / crate::duplicates::MIN_STATEMENTS_FN as f64).min(1.0);
    let size = acuerdo * sustancia;

    let mut shared_calls: Vec<String> = nuevo
        .calls
        .iter()
        .filter(|c| original.calls.contains(c))
        .cloned()
        .collect();
    shared_calls.sort();
    let mut shared_fields: Vec<String> = nuevo
        .fields
        .iter()
        .filter(|f| original.fields.contains(f) && !shared_calls.contains(f))
        .cloned()
        .collect();
    shared_fields.sort();
    // Two functions that share one call only the pair makes reach 1; the
    // same call made by every function is worth `2/N`, not 1: a constructor
    // everyone calls separates nothing. Fields count half.
    let evidencia =
        |names: &[String], df: &BTreeMap<String, usize>| (2.0 * stats.shared(names, df)).min(1.0);
    let refs = if !shared_calls.is_empty() {
        evidencia(&shared_calls, &stats.calls)
    } else if !shared_fields.is_empty() {
        0.5 * evidencia(&shared_fields, &stats.fields)
    } else {
        0.0
    };
    let confidence = PESO_FORMA * shape + PESO_TAMANO * size + PESO_REFS * refs;
    (
        confidence,
        TwinComponents {
            shape,
            size,
            refs,
            statements: a,
            twin_statements: b,
            shared_calls,
            shared_fields,
        },
    )
}

const ALIVE_PRODUCT: &str = "ALIVE_PRODUCT";
const ALIVE_PRODUCT_WEAK: &str = "ALIVE_PRODUCT_WEAK";
const ALIVE_NOT_PRODUCT: &str = "ALIVE_NOT_PRODUCT";
const DEAD_CANDIDATE: &str = "DEAD_CANDIDATE";

/// The liveness grade of every symbol of a snapshot. `DEAD_CANDIDATE` wins
/// over the weaker grades, so a symbol listed in two sets reads as dead.
pub fn levels(s: &Snapshot) -> BTreeMap<SymKey, &'static str> {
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

/// The symbols that are real tests in one snapshot: their area is `test`,
/// or they live in test scope and nothing calls them. A test is an entry
/// point (the harness invokes it by name, no code calls it); a helper in
/// test scope is called by tests, so it is not a test (T-RUST-19DG).
fn test_symbols(s: &Snapshot) -> BTreeSet<SymKey> {
    let areas: BTreeMap<(&str, &str), &str> = s
        .symbols
        .iter()
        .map(|sym| ((sym.file.as_str(), sym.name.as_str()), sym.area.as_str()))
        .collect();
    let called: BTreeSet<(&str, &str)> = s
        .edges
        .iter()
        .map(|e| (e.target_file.as_str(), e.target_name.as_str()))
        .collect();
    s.grams
        .iter()
        .filter(|g| {
            let key = (g.file.as_str(), g.name.as_str());
            areas.get(&key) == Some(&"test") || (g.test && !called.contains(&key))
        })
        .map(|g| SymKey {
            file: g.file.clone(),
            name: g.name.clone(),
        })
        .collect()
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

    let after_grams: HashMap<(&str, &str), &GramEntry> =
        after.grams.iter().map(|g| ((g.file.as_str(), g.name.as_str()), g)).collect();

    // -- duplication introduced: a new function whose skeleton ALREADY existed --
    let threshold = before.jaccard_threshold;
    let stats = RefStats::of(before, after);
    let before_tests = test_symbols(before);
    let after_tests = test_symbols(after);
    let mut dup_intro: Vec<DupIntroducida> = Vec::new();
    let mut movidas: usize = 0;
    let mut other_names: usize = 0;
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
        // Every old function over the threshold is a structural twin, not
        // just the best one: the jaccard alone cannot tell a renamed copy
        // from a getter, and hiding the rest would drop the real one when
        // a trivial getter ties higher. Confidence orders them (19DG).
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
            if j < threshold {
                continue;
            }
            let twin_key = SymKey {
                file: old.file.clone(),
                name: old.name.clone(),
            };
            // Two tests sharing a template (the same setup helpers) are a
            // false positive, not a duplicate (T-RUST-19DG).
            if before_tests.contains(&twin_key) && after_tests.contains(&sid) {
                continue;
            }
            // A move is not a duplicate: if the original is not in the head
            // anymore, the pair is a copy at another address, counted apart.
            // If it is still alive, it is a twin.
            if !after_keys.contains(&twin_key) {
                movidas += 1;
                continue;
            }
            // Neither is an extraction: the original kept its name but its
            // body went to the new function, so the head holds one copy.
            let still_twin = after_grams
                .get(&(old.file.as_str(), old.name.as_str()))
                .is_some_and(|now| jaccard_of(&g, now) >= threshold);
            if !still_twin {
                movidas += 1;
                continue;
            }
            // The same layout over other names is not a copy.
            if !names_agree(&g_entry.names, &old.names) {
                other_names += 1;
                continue;
            }
            let (confidence, components) = twin_confidence(g_entry, old, j, &stats);
            dup_intro.push(DupIntroducida {
                name: s.name.clone(),
                file: s.file.clone(),
                area: s.area.clone(),
                jaccard: round2(j),
                twin: format!("{} ({})", old.name, old.file),
                confidence,
                components,
            });
        }
    }
    // Under the floor: the whole body decides, and what has no twin is told.
    let mut too_small: Vec<SymKey> = Vec::new();
    let mut by_body: HashMap<&str, Vec<&SmallEntry>> = HashMap::new();
    for old in &before.small {
        if let Some(h) = &old.fingerprint {
            by_body.entry(h.as_str()).or_default().push(old);
        }
    }
    // A function of the head and the names it uses, whatever its size: the
    // original may have grown over the floor in this same change.
    let mut after_body: HashMap<(&str, &str), (Option<&str>, BTreeSet<&str>)> = HashMap::new();
    for g in &after.grams {
        let used = g.calls.iter().chain(&g.fields).map(String::as_str).collect();
        after_body.insert((g.file.as_str(), g.name.as_str()), (None, used));
    }
    for e in &after.small {
        let used = e.refs.iter().map(String::as_str).collect();
        after_body.insert(e.key(), (e.fingerprint.as_deref(), used));
    }
    let area: HashMap<(&str, &str), &str> = after
        .symbols
        .iter()
        .map(|s| ((s.file.as_str(), s.name.as_str()), s.area.as_str()))
        .collect();
    for e in &after.small {
        let sid = SymKey { file: e.file.clone(), name: e.name.clone() };
        if !nuevos.contains(&sid) {
            continue;
        }
        let mut matched = false;
        for old in e.fingerprint.as_deref().and_then(|h| by_body.get(h)).into_iter().flatten() {
            if !e.same_body(old) || (e.test && old.test) {
                continue;
            }
            // Same two rules as above: a move and an extraction leave one
            // copy. An original edited in the same change is still a copy:
            // it keeps the shape, or at least half of the names it used.
            matched = true;
            let still_there = after_body.get(&old.key()).is_some_and(|(shape, used)| {
                let kept = old.refs.iter().filter(|n| used.contains(n.as_str())).count();
                *shape == old.fingerprint.as_deref() || kept * 2 >= old.refs.len().max(1)
            });
            if !still_there {
                movidas += 1;
                continue;
            }
            let (confidence, components) =
                twin_confidence(&e.as_gram(), &old.as_gram(), 1.0, &stats);
            dup_intro.push(DupIntroducida {
                name: e.name.clone(),
                file: e.file.clone(),
                area: area.get(&e.key()).copied().unwrap_or_default().to_owned(),
                jaccard: 1.0,
                twin: format!("{} ({})", old.name, old.file),
                confidence,
                components,
            });
        }
        if !matched {
            too_small.push(sid);
        }
    }
    // Confidence descending; the rest only makes equal scores stable.
    dup_intro.sort_by(|a, b| {
        b.confidence
            .total_cmp(&a.confidence)
            .then_with(|| b.jaccard.total_cmp(&a.jaccard))
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.twin.cmp(&b.twin))
    });

    // -- new orphans -----------------------------------------------------------
    let before_dead: BTreeSet<&SymKey> = before.dead.iter().collect();
    let after_idx = after.index();
    let mut huerfanos: Vec<HuerfanoNuevo> = Vec::new();
    for sid in &after.dead {
        if before_dead.contains(sid) {
            continue;
        }
        let Some(sym) = after_idx.get(&(sid.file.as_str(), sid.name.as_str())) else {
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
        movidas,
        other_names,
        too_small,
        // El escaneo de invocaciones necesita el repositorio, no las
        // instantáneas: lo llena el CLI y `verdict` lo lee si viene.
        invocaciones_perdidas: Vec::new(),
        alcance_perdido: Vec::new(),
    }
}

/// The `NEW EDGES INTO SHARED SYMBOLS` section, or `None` when the report
/// has no new edge (then the section does not appear at all).
///
/// One row per destination, in the order the edges already carry (most
/// base callers first): the destination, its base callers, and every
/// product origin grouped by file with its lines. Test origins collapse
/// to a count (`N in tests`), read from [`SnapshotEdge::origin_test`]. No destination and no product origin line is dropped; the JSON
/// `new_edges` keeps every row (T-RUST-19GQ). `after` only classifies
/// origins; it changes no edge.
pub fn new_edges_section(edges: &[NewEdge], after: &Snapshot) -> Option<String> {
    if edges.is_empty() {
        return None;
    }
    // A line can hold two definitions: it is test code only if all are.
    let mut by_line: BTreeMap<(&str, u32), bool> = BTreeMap::new();
    for e in &after.edges {
        by_line
            .entry((e.origin_file.as_str(), e.origin_line))
            .and_modify(|t| *t &= e.origin_test)
            .or_insert(e.origin_test);
    }
    let es_test = |origin: &str| -> bool {
        origin
            .rsplit_once(':')
            .and_then(|(file, line)| Some((file, line.parse::<u32>().ok()?)))
            .and_then(|key| by_line.get(&key).copied())
            .unwrap_or(false)
    };

    // Group by destination, keeping the edges' order for the rows.
    let mut orden: Vec<&str> = Vec::new();
    let mut por_destino: BTreeMap<&str, (usize, Vec<&str>, usize)> = BTreeMap::new();
    for e in edges {
        let slot = por_destino.entry(e.target.as_str()).or_insert_with(|| {
            orden.push(e.target.as_str());
            (e.callers, Vec::new(), 0)
        });
        if es_test(&e.origin) {
            slot.2 += 1;
        } else {
            slot.1.push(e.origin.as_str());
        }
    }

    let mut out = String::from("  NEW EDGES INTO SHARED SYMBOLS");
    for target in orden {
        let (callers, product, n_tests) = por_destino.remove(target).expect("grouped");
        // Grouped by file, with each file's lines in numeric order.
        let mut por_archivo: BTreeMap<&str, BTreeSet<u32>> = BTreeMap::new();
        for o in product {
            let (file, line) = o.rsplit_once(':').unwrap_or((o, "0"));
            por_archivo.entry(file).or_default().insert(line.parse().unwrap_or(0));
        }
        let caller = if callers == 1 { "caller" } else { "callers" };
        let mut fila = format!("\n    {}  ({callers} {caller})", display(target));
        if !por_archivo.is_empty() {
            let origenes: Vec<String> = por_archivo
                .iter()
                .map(|(file, lines)| {
                    let lines: Vec<String> = lines.iter().map(u32::to_string).collect();
                    format!("{}:{}", display(file), lines.join(","))
                })
                .collect();
            fila.push_str(" ← ");
            fila.push_str(&origenes.join(", "));
        }
        if n_tests > 0 {
            fila.push_str(&format!(" · {n_tests} in tests"));
        }
        out.push_str(&fila);
    }
    Some(out)
}

/// At most five names in a signal line; the full list stays in the JSON field.
fn few_names(names: &[String]) -> String {
    const MAX: usize = 5;
    let mostrados: Vec<String> = names.iter().map(|n| display(n)).collect();
    if names.len() <= MAX {
        return mostrados.join(", ");
    }
    format!(
        "{}, and {} more",
        mostrados[..MAX].join(", "),
        names.len() - MAX
    )
}

/// The reading of a `DiffReport`: a label plus the signals that fired.
/// NOT a score — see the module note.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub label: String,
    pub signals: Vec<String>,
}

/// The best twin of each new function, in report order: the list is sorted
/// by confidence, so the first row of each `(file, name)` is its best.
/// The verdict and the text list share this so the headline and the list
/// can never disagree (T-RUST-19DG).
pub fn best_twins(dups: &[DupIntroducida]) -> Vec<&DupIntroducida> {
    let mut seen: BTreeSet<(&str, &str)> = BTreeSet::new();
    dups.iter()
        .filter(|h| seen.insert((h.file.as_str(), h.name.as_str())))
        .collect()
}

/// `views/diff.py:verdict(d)`.
///
/// `clean` is not "no signals": a report with any orphan, any lost product
/// reachability or any lost last product use is `review` even if the label
/// would otherwise be clean (T-RUST-19DM). New core surface in a cold zone
/// is informative only (T-RUST-19GQ): its signal says so and never forces
/// review; NET-REDUCE and moved twins stay informative too. Which signals
/// decide is tracked explicitly (`revisar`), never read off their wording.
pub fn verdict(d: &DiffReport) -> Verdict {
    let mut signals: Vec<String> = Vec::new();
    let mut revisar = false;
    if !d.duplicacion_introducida.is_empty() {
        revisar = true;
        // One count per new function, once, by its best twin: a function
        // matching four old ones is one duplicate, not four (T-RUST-19DG).
        let mejores = best_twins(&d.duplicacion_introducida);
        let altos = mejores
            .iter()
            .filter(|h| h.confidence >= ALTA_CONFIANZA)
            .count();
        let solo_forma = mejores.len() - altos;
        signals.push(format!(
            "introduces {altos} likely duplicates, {solo_forma} shape-only"
        ));
    }
    // A move is not a duplicate: counted apart, and it never turns the
    // verdict into review by itself.
    if d.movidas > 0 {
        signals.push(format!("{} moved twin(s), not counted", d.movidas));
    }
    if d.other_names > 0 {
        signals.push(format!(
            "{} pair(s) with the same shape but other names, not counted",
            d.other_names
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
            "{} symbol(s) stayed alive only through tests or an ambiguous name: {}",
            d.perdieron_produccion.len(),
            names.iter().map(|n| display(n)).collect::<Vec<_>>().join(", ")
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
    if !d.invocaciones_perdidas.is_empty() {
        revisar = true;
        let rows: Vec<String> = d
            .invocaciones_perdidas
            .iter()
            .map(|p| match p.evidencia.first() {
                Some(e) => format!("{} ({e})", p.palabras.join(" ")),
                None => p.palabras.join(" "),
            })
            .collect();
        signals.push(format!(
            "{} project subcommand(s) with no production invocation: {}",
            d.invocaciones_perdidas.len(),
            few_names(&rows)
        ));
    }
    if d.net_symbols.get("core").copied().unwrap_or(0) > 0 && d.change_heat_pct < 0.05 {
        // T-RUST-19GQ: a datum, not a decision — `revisar` stays as it was.
        signals.push(
            "adds surface to the core in a cold zone (mass < 0.05%): informative only"
                .to_owned(),
        );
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
    if revisar {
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
