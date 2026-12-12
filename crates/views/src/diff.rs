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

/// The serialized `Snapshot`: everything `compare` reads, nothing more.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// `(file, name, area)` triples, in export (insertion) order.
    pub symbols: Vec<SnapshotSymbol>,
    pub dead: Vec<SymKey>,
    pub weak: Vec<SymKey>,
    /// `heatmap.by_file` rows.
    pub rows: Vec<FileMass>,
    pub conc: Concentration,
    pub esqueletos: Vec<EsqueletoEntry>,
    pub grams: Vec<GramEntry>,
    /// `cfg.jaccard_threshold` at snapshot time; `compare` reads the
    /// BEFORE snapshot's threshold, as Python does.
    pub jaccard_threshold: f64,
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
    /// True when the symbol itself is new (not in the before snapshot).
    pub nuevo: bool,
}

/// The typed signals of `compare` — no single score, by design.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DiffReport {
    pub duplicacion_introducida: Vec<DupIntroducida>,
    pub huerfanos_nuevos: Vec<HuerfanoNuevo>,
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

/// `views/diff.py:compare(before, after)` over the exported snapshots.
pub fn compare(before: &Snapshot, after: &Snapshot) -> DiffReport {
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

    // -- net per area ----------------------------------------------------------
    let a_antes = before.by_area();
    let a_despues = after.by_area();
    let mut neto: BTreeMap<String, i64> = BTreeMap::new();
    for k in a_antes.keys().chain(a_despues.keys()) {
        neto.entry(k.clone()).or_insert_with(|| {
            a_despues.get(k).copied().unwrap_or(0) - a_antes.get(k).copied().unwrap_or(0)
        });
    }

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

/// The reading of a `DiffReport`: a label plus the signals that fired.
/// NOT a score — see the module note.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub label: String,
    pub signals: Vec<String>,
}

/// `views/diff.py:verdict(d)`.
pub fn verdict(d: &DiffReport) -> Verdict {
    let mut signals: Vec<String> = Vec::new();
    if !d.duplicacion_introducida.is_empty() {
        signals.push(format!(
            "introduces {} function(s) with a structural twin already in the repo",
            d.duplicacion_introducida.len()
        ));
    }
    let nuevos_huerfanos = d.huerfanos_nuevos.iter().filter(|h| h.nuevo).count();
    if nuevos_huerfanos > 0 {
        signals.push(format!(
            "adds {nuevos_huerfanos} symbol(s) that nothing references"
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
    if signals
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
