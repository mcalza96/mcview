//! Structural redundancy — clones over exported skeletons.
//!
//! Rust mirror of `views/duplicates.py` (118 lines). The skeleton itself is
//! NOT computed here: that is AST work (out of scope for this ticket, it
//! arrives with the Rust extraction). The input is the exported candidate
//! entries — functions already filtered by the oracle export (`kind`,
//! duplicates exclusion and the minimum-statements rule are applied
//! upstream, because the export carries the skeleton, not the AST) — each
//! with its skeleton string and its nested blocks. `analyze` then applies
//! exactly the Python criteria:
//!
//! - Type-1/2: identical BLAKE2b-128 fingerprint of the skeleton.
//! - Type-3: AllPairs prefix filtering over skeleton 5-grams, Jaccard
//!   threshold `t`, pairs sharing fewer than 3 grams discarded, ranked by
//!   duplicated volume (`jaccard * tokens`).
//! - Minimum statements (M-360, single rule): `analyze` itself queues
//!   functions with ≥ [`MIN_STATEMENTS_FN`] statements and blocks
//!   with ≥ [`MIN_STATEMENTS_BLOCK`]. This is the same rule the CLI
//!   prefilter applies (`duplicate_entries`, cfg defaults 4/3), now
//!   enforced at the one chokepoint every caller shares — the MCP path
//!   fed raw skeletons and produced trivial 1-statement groups. A
//!   higher cfg minimum still filters upstream; a lower one is floored
//!   here: 4/3 is the rule, not a default.
//! - Copies bypass (T-RUST-18D, M-381): the same function name with an
//!   identical skeleton in ≥ [`MIN_DISTINCT_FILES_BYPASS`] distinct files
//!   is reported no matter its size, so small functions copied across
//!   files survive the floor above. Same-shape functions with different
//!   names stay hidden (they are not copies); near pairs (Type-3) keep
//!   the floor.
//!
//! Parity notes (what makes this comparable with the oracle):
//! - The fingerprint is the full 16-byte BLAKE2b hex of the skeleton
//!   (the codebase has no BLAKE2 crate; the implementation below is the
//!   RFC 7693 core, verified against `hashlib.blake2b` vectors in tests).
//! - Python iterates sets (`_ngrams` results, candidate indexes), whose
//!   order depends on the process hash seed; the pair *set* is exact
//!   either way (AllPairs prefix filtering is exact for any choice of
//!   rarest grams), but tie order in the output list is not reproducible
//!   across seeds. Here every set is a `BTreeSet`, gram ids are assigned
//!   in sorted order, candidates ascend, and the final sort is stable —
//!   so two Rust runs are bit-identical, and parity is asserted on the
//!   groups/pairs themselves, not on hash-order accidents.
//! - `tokens` mirrors Python `len(skeleton)`: a count of characters
//!   (Unicode scalar values), not bytes.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// `N_GRAMA` in the oracle: skeleton n-grams of this size.
pub const N_GRAMA: usize = 5;

/// Minimum statements for a function skeleton to enter the queue
/// (M-360): the CLI's rule (`min_statements` default), enforced here so
/// CLI and MCP see the same groups.
///
/// T-RUST-18D (M-381): an identical copy in [`MIN_DISTINCT_FILES_BYPASS`]
/// or more distinct files is reported regardless of size — small
/// functions that would otherwise be hidden by this floor still form a
/// group when the SAME function name spans enough files. The name rule
/// is what the measurement picked: shape alone in 3+ files re-lists the
/// trivial getters the 16D floor hides (M-359) and inflates the MCP back;
/// a copy is the same function copied, not two names sharing a shape.
/// Near pairs (Type-3) keep the floor: only identical copies bypass.
pub const MIN_STATEMENTS_FN: usize = 4;

/// Minimum statements for a nested block to enter the queue (M-360):
/// the CLI's `min_statements_block` default, same single rule.
pub const MIN_STATEMENTS_BLOCK: usize = 3;

/// Distinct files that let an identical copy bypass the
/// minimum-statements floor (T-RUST-18D, M-381): the same function name
/// with the same skeleton in 3 or more different files is reported no
/// matter how small. Below this, small copies stay hidden by the 16D
/// floor — as do same-shape functions with different names.
pub const MIN_DISTINCT_FILES_BYPASS: usize = 3;

/// One exported candidate (`kind == "function"` upstream) with its
/// skeleton and nested blocks. `skeleton: None` mirrors the oracle's
/// falsy-skeleton case: no fingerprint for the function itself, but its
/// blocks still enter the queue when `with_blocks` is set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkeletonEntry {
    pub name: String,
    pub file: String,
    pub line: u32,
    pub kind: String,
    #[serde(default)]
    pub skeleton: Option<String>,
    #[serde(default)]
    pub blocks: Vec<SkeletonBlock>,
}

/// One nested block of an entry: `(line, label, skeleton)` as
/// `project.blocks(...)` yields it. The exported symbol name is
/// `"{entry.name}/{label}"`, like the oracle's `core.Fragment`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkeletonBlock {
    pub line: u32,
    pub label: String,
    pub skeleton: String,
}

/// A symbol (or nested block) as it appears in a clone group or pair.
/// Mirrors the `name`/`file`/`line`/`kind` contract both `Symbol` and
/// `core.Fragment` present to consumers.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DupSymbol {
    pub name: String,
    pub file: String,
    pub line: u32,
    pub kind: String,
}

impl DupSymbol {
    /// `"file:line"` — the `loc` property.
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// One Type-1/2 group: identical skeleton fingerprint. `fingerprint` is
/// the oracle's `h[:8]` (first 8 hex chars of the 16-byte digest).
/// `espejo` (T-RUST-18P) marca pares intencionales —mismo archivo o tipo
/// con nombres opuestos o versiones sync/async— que van al final del
/// reporte sin esconderse.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Type12Group {
    pub fingerprint: String,
    pub symbols: Vec<DupSymbol>,
    #[serde(default)]
    pub espejo: bool,
}

/// One Type-3 pair. `a` is the earlier representative (prefix owner),
/// `b` the later one being probed — as in the oracle. `espejo` igual
/// que en [`Type12Group`]: el par va al final, no se descarta.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Type3Pair {
    pub jaccard: f64,
    pub a: DupSymbol,
    pub b: DupSymbol,
    pub tokens: usize,
    #[serde(default)]
    pub espejo: bool,
}

/// The result of `analyze`, with the oracle's dict keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DuplicatesReport {
    /// Total fingerprints queued (`analizadas` in the oracle dict).
    pub analizadas: usize,
    /// Nested-block fingerprints queued.
    pub blocks: usize,
    pub type12: Vec<Type12Group>,
    pub type3: Vec<Type3Pair>,
}

/// `views/duplicates.py:_ngrams`: tokenize by spacing parentheses and
/// dropping commas, then every window of `N_GRAMA` tokens joined by a
/// single space. A skeleton with fewer than 5 tokens yields no grams.
pub fn ngrams(s: &str) -> BTreeSet<String> {
    let spaced = s.replace('(', " ( ").replace(')', " ) ").replace(',', " ");
    let toks: Vec<&str> = spaced.split_whitespace().collect();
    let mut out = BTreeSet::new();
    if toks.len() < N_GRAMA {
        return out;
    }
    for w in toks.windows(N_GRAMA) {
        out.insert(w.join(" "));
    }
    out
}

/// Top-level statements in a transported skeleton: the count the
/// minimum-statements rule (`cfg.min_statements`) compares against, read
/// off the shape itself because the facts carry the skeleton, not the AST
/// (mirrors `extraction/rs.py:_piezas` for the `|`-joined rows).
///
/// - Python row: `Module([s1, s2, …])` — elements of the outer list, with
///   nested brackets and quoted strings (which may hold commas/brackets)
///   skipped at depth.
/// - Rust row: one shape per statement joined by `|`.
pub fn statement_count(skeleton: &str) -> usize {
    if skeleton.is_empty() {
        return 0;
    }
    let Some(rest) = skeleton.strip_prefix("Module([") else {
        return skeleton.matches('|').count() + 1;
    };
    if rest.starts_with(']') {
        return 0;
    }
    let mut depth: i32 = 1; // inside Module([
    let mut commas = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in rest.chars() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 1 => commas += 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
    }
    commas + 1
}

// ---------------------------------------------------------------------------
// Pares espejo (T-RUST-18P): atenuar, no esconder. Un grupo o par es espejo
// cuando sus copias viven en el mismo archivo o tipo y sus nombres son
// opuestos (next/previous, get/set, ...) o versiones sync/async
// (`fetch`/`fetch_async`, `foo`/`afoo`). Se marcan (`espejo: true`) y van
// al final del reporte; conteos y lugares no cambian.

/// Pares de fichas opuestas (minusculas). `prev` vale como `previous`
/// abreviado frente a `next`; `prev` frente a `previous` no es espejo
/// (sinonimos, no opuestos) y por eso no aparece.
const PARES_OPUESTOS: &[(&str, &str)] = &[
    ("next", "previous"),
    ("next", "prev"),
    ("get", "set"),
    ("open", "close"),
    ("push", "pop"),
    ("up", "down"),
    ("first", "last"),
    ("min", "max"),
    ("start", "end"),
];

/// Canon de una ficha: los opuestos colapsan al primer lado del par.
fn canon_opuesto(ficha: &str) -> &str {
    for (a, b) in PARES_OPUESTOS {
        if ficha == *a || ficha == *b {
            return *a;
        }
    }
    ficha
}

/// `(resto, tenia_afijo)`: quita un afijo sync/async al nombre ya en
/// minusculas. Sufijos `_async`/`_sync` (o camel `async`/`sync`),
/// prefijos `async_`/`sync_` (o camel) y `a` + minuscula (`afoo`).
fn sin_afijo_sync(minusculas: &str) -> (String, bool) {
    for suf in ["_async", "_sync"] {
        if let Some(resto) = minusculas.strip_suffix(suf) {
            if !resto.is_empty() {
                return (resto.to_owned(), true);
            }
        }
    }
    for suf in ["async", "sync"] {
        if let Some(resto) = minusculas.strip_suffix(suf) {
            if !resto.is_empty() {
                return (resto.to_owned(), true);
            }
        }
        if let Some(resto) = minusculas.strip_prefix(suf) {
            if !resto.is_empty() {
                return (resto.to_owned(), true);
            }
        }
    }
    if let Some(resto) = minusculas.strip_prefix('a') {
        if resto.len() >= 2 && resto.starts_with(|c: char| c.is_ascii_lowercase()) {
            return (resto.to_owned(), true);
        }
    }
    (minusculas.to_owned(), false)
}

/// Parte un nombre en fichas por `_`, `-`, espacios y bordes camelCase,
/// en minusculas (`nextPage` → `["next", "page"]`).
fn fichas(nombre: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut actual = String::new();
    let mut previa_minuscula = false;
    for c in nombre.chars() {
        if c == '_' || c == '-' || c == ' ' {
            if !actual.is_empty() {
                toks.push(std::mem::take(&mut actual));
            }
            previa_minuscula = false;
        } else if c.is_uppercase() && previa_minuscula {
            if !actual.is_empty() {
                toks.push(std::mem::take(&mut actual));
            }
            actual.extend(c.to_lowercase());
            previa_minuscula = false;
        } else {
            previa_minuscula = c.is_lowercase();
            actual.extend(c.to_lowercase());
        }
    }
    if !actual.is_empty() {
        toks.push(actual);
    }
    toks
}

/// `(base, padre)`: sin la etiqueta `/bloque`; el padre es lo previo al
/// ultimo `::` o `.` (el tipo o modulo), vacio cuando no hay.
fn base_y_padre(nombre: &str) -> (&str, &str) {
    let sin_bloque = nombre.split('/').next().unwrap_or(nombre);
    if let Some(i) = sin_bloque.rfind("::") {
        (&sin_bloque[i + 2..], &sin_bloque[..i])
    } else if let Some(i) = sin_bloque.rfind('.') {
        (&sin_bloque[i + 1..], &sin_bloque[..i])
    } else {
        (sin_bloque, "")
    }
}

/// Nucleo comparable de un simbolo: fichas de la base sin afijo sync/async
/// y con opuestos canonizados. Vacio cuando no hay nada que comparar.
fn nucleo(sim: &DupSymbol) -> Vec<String> {
    let (base, _) = base_y_padre(&sim.name);
    let (sin, _) = sin_afijo_sync(&base.to_lowercase());
    fichas(&sin)
        .iter()
        .map(|f| canon_opuesto(f).to_owned())
        .collect()
}

/// Dos copias forman par espejo: mismo archivo o mismo tipo con nombre,
/// bases distintas y nucleos iguales.
pub fn es_espejo(a: &DupSymbol, b: &DupSymbol) -> bool {
    let (base_a, padre_a) = base_y_padre(&a.name);
    let (base_b, padre_b) = base_y_padre(&b.name);
    if base_a.to_lowercase() == base_b.to_lowercase() {
        return false;
    }
    if a.file != b.file && (padre_a.is_empty() || padre_a != padre_b) {
        return false;
    }
    let (na, nb) = (nucleo(a), nucleo(b));
    !na.is_empty() && na == nb
}

/// Un grupo es espejo cuando todos los nucleos coinciden, hay mas de un
/// nombre distinto y comparten archivo o tipo. Para dos simbolos equivale
/// a [`es_espejo`].
pub fn grupo_es_espejo(symbols: &[DupSymbol]) -> bool {
    if symbols.len() < 2 {
        return false;
    }
    let nucleos: Vec<Vec<String>> = symbols.iter().map(nucleo).collect();
    if nucleos.iter().any(|n| n.is_empty()) || nucleos.windows(2).any(|w| w[0] != w[1]) {
        return false;
    }
    // Nombres distintos por BASE (`main/if` vs `main/else` son el mismo
    // nombre: bloques de una funcion, no un par opuesto).
    let mut bases: Vec<String> = symbols
        .iter()
        .map(|s| base_y_padre(&s.name).0.to_lowercase())
        .collect();
    bases.sort();
    bases.dedup();
    if bases.len() < 2 {
        return false;
    }
    if symbols.iter().all(|s| s.file == symbols[0].file) {
        return true;
    }
    let (_, padre0) = base_y_padre(&symbols[0].name);
    !padre0.is_empty() && symbols.iter().all(|s| base_y_padre(&s.name).1 == padre0)
}

/// `analyze(project, with_blocks)` over the exported entries, with the
/// Jaccard threshold explicit (the oracle reads `cfg.jaccard_threshold`).
/// Entries are consumed in export order, which is the order the oracle
/// iterates `project.symbols`. The minimum-statements rule (M-360) is
/// applied here — see the module note — so pre-filtered (CLI) and raw
/// (MCP) entries yield the same report. The T-RUST-18D bypass lives here
/// too: small functions still queue, and the same function name in
/// [`MIN_DISTINCT_FILES_BYPASS`] distinct files survives regardless of
/// size.
///
/// Espejos (T-RUST-18P): los grupos/pares marcados con [`grupo_es_espejo`]
/// van al final de su lista (orden estable, sin descartar nada).
/// van al final de su lista (orden estable, sin descartar nada).
pub fn analyze(entries: &[SkeletonEntry], threshold: f64, with_blocks: bool) -> DuplicatesReport {
    // `(symbol, skeleton, fingerprint, meets_floor)`: small functions
    // queue with `false` so the exact-group filter below can apply the
    // 18D bypass; blocks keep their floor upstream of this flag.
    let mut fingerprints: Vec<(DupSymbol, String, String, bool)> = Vec::new();
    let mut blocks = 0usize;
    for e in entries {
        if e.kind != "function" {
            continue;
        }
        if let Some(esq) = &e.skeleton {
            if !esq.is_empty() {
                let sym = DupSymbol {
                    name: e.name.clone(),
                    file: e.file.clone(),
                    line: e.line,
                    kind: e.kind.clone(),
                };
                let grande = statement_count(esq) >= MIN_STATEMENTS_FN;
                fingerprints.push((sym, esq.clone(), blake2b_hex(esq.as_bytes(), 16), grande));
            }
        }
        if !with_blocks {
            continue;
        }
        for b in &e.blocks {
            if statement_count(&b.skeleton) < MIN_STATEMENTS_BLOCK {
                continue;
            }
            let frag = DupSymbol {
                name: format!("{}/{}", e.name, b.label),
                file: e.file.clone(),
                line: b.line,
                kind: "block".to_owned(),
            };
            fingerprints.push((
                frag,
                b.skeleton.clone(),
                blake2b_hex(b.skeleton.as_bytes(), 16),
                // Blocks keep their floor (filtered above): no 18D bypass.
                true,
            ));
            blocks += 1;
        }
    }

    // -- Type-1/2: identical fingerprint (first-seen order preserved). --
    // The 16D floor hides small copies; the 18D bypass keeps them when
    // the SAME function name with this skeleton spans
    // MIN_DISTINCT_FILES_BYPASS distinct files. Filtering is per member
    // (not per group) so a small function that shares its skeleton with
    // a real block group does not ride along: it only shows when its own
    // copies span enough files. Shape alone is not a copy: 1-statement
    // getters share skeletons across hundreds of files (M-359), and
    // listing them re-inflates what the floor removed.
    let mut order: Vec<String> = Vec::new();
    let mut groups: Vec<Vec<(DupSymbol, String, bool)>> = Vec::new();
    let mut index_of: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for (s, esq, h, grande) in &fingerprints {
        let idx = match index_of.get(h) {
            Some(&i) => i,
            None => {
                let i = groups.len();
                index_of.insert(h.clone(), i);
                order.push(h.clone());
                groups.push(Vec::new());
                i
            }
        };
        groups[idx].push((s.clone(), esq.clone(), *grande));
    }
    let mut exact: Vec<(String, Vec<(DupSymbol, String)>)> = Vec::new();
    for (h, v) in order.into_iter().zip(groups) {
        let mut kept: Vec<(DupSymbol, String)> = v
            .iter()
            .filter(|(_, _, grande)| *grande)
            .map(|(s, esq, _)| (s.clone(), esq.clone()))
            .collect();
        // Small copies that are the same function in enough files.
        let mut by_name: BTreeMap<&str, Vec<(DupSymbol, String)>> = BTreeMap::new();
        for (s, esq, grande) in &v {
            if !grande {
                by_name
                    .entry(s.name.as_str())
                    .or_default()
                    .push((s.clone(), esq.clone()));
            }
        }
        for members in by_name.into_values() {
            let files: BTreeSet<&str> = members.iter().map(|(s, _)| s.file.as_str()).collect();
            if files.len() >= MIN_DISTINCT_FILES_BYPASS {
                kept.extend(members);
            }
        }
        if kept.len() > 1 {
            exact.push((h, kept));
        }
    }

    // -- Type-3: skeleton n-grams, one representative per fingerprint. --
    // Near pairs keep the floor: only fingerprints that meet it field a
    // representative, so small bypass groups never seed a near pair.
    let t = threshold;
    let unicos: Vec<(DupSymbol, String)> = {
        // first floor-meeting entry of every fingerprint group, in
        // first-seen order
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        let mut out: Vec<(DupSymbol, String)> = Vec::new();
        for (i, (_, _, h, grande)) in fingerprints.iter().enumerate() {
            if !grande {
                continue;
            }
            let gi = index_of[h.as_str()];
            if seen.insert(gi) {
                let (s, esq, _, _) = &fingerprints[i];
                out.push((s.clone(), esq.clone()));
            }
        }
        out
    };

    // Gram ids in sorted order (deterministic analogue of the oracle's
    // set-iteration assignment; see the module note).
    let mut gram_ids: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    let mut grams: Vec<BTreeSet<u32>> = Vec::with_capacity(unicos.len());
    for (_, esq) in &unicos {
        let mut set = BTreeSet::new();
        for ng in ngrams(esq) {
            let next = gram_ids.len() as u32;
            let id = *gram_ids.entry(ng).or_insert(next);
            set.insert(id);
        }
        grams.push(set);
    }
    let mut freq: Vec<usize> = vec![0; gram_ids.len()];
    for g in &grams {
        for &id in g {
            freq[id as usize] += 1;
        }
    }

    let mut index: std::collections::BTreeMap<u32, Vec<usize>> = std::collections::BTreeMap::new();
    let mut pairs: Vec<Type3Pair> = Vec::new();
    for (i, (s_i, esq_i)) in unicos.iter().enumerate() {
        let g_i = &grams[i];
        let mut candidatos: BTreeSet<usize> = BTreeSet::new();
        for ng in g_i {
            if let Some(posting) = index.get(ng) {
                candidatos.extend(posting.iter().copied());
            }
        }
        for j in candidatos {
            let g_j = &grams[j];
            if !(t * g_i.len() as f64 <= g_j.len() as f64
                && g_j.len() as f64 <= g_i.len() as f64 / t)
            {
                continue;
            }
            let comunes = g_i.intersection(g_j).count();
            if comunes < 3 {
                continue;
            }
            let union = g_i.len() + g_j.len() - comunes;
            if union > 0 && comunes as f64 / union as f64 >= t {
                let (s_j, esq_j) = &unicos[j];
                pairs.push(Type3Pair {
                    jaccard: comunes as f64 / union as f64,
                    a: s_j.clone(),
                    b: s_i.clone(),
                    tokens: std::cmp::min(esq_i.chars().count(), esq_j.chars().count()) / 10,
                    espejo: false,
                });
            }
        }
        // Prefix: the globally rarest grams, `|g| - ceil(t*|g| - 1e-9) + 1` of them.
        let prefijo = g_i.len() as i64 - (t * g_i.len() as f64 - 1e-9).ceil() as i64 + 1;
        let mut sorted: Vec<u32> = g_i.iter().copied().collect();
        sorted.sort_by_key(|&id| (freq[id as usize], id));
        for ng in sorted.into_iter().take(prefijo.max(0) as usize) {
            index.entry(ng).or_default().push(i);
        }
    }

    // Rank by duplicated VOLUME, not by similarity (stable, as Python).
    pairs.sort_by(|a, b| {
        (b.jaccard * b.tokens as f64)
            .partial_cmp(&(a.jaccard * a.tokens as f64))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Type-1/2 groups sorted by descending size (stable over first-seen).
    exact.sort_by(|a, b| b.1.len().cmp(&a.1.len()));

    // T-RUST-18P: espejos al final, sin esconder (orden estable en ambas
    // listas, asi el resto del reporte no se mueve).
    let mut type12: Vec<Type12Group> = exact
        .into_iter()
        .map(|(h, v)| {
            let symbols: Vec<DupSymbol> = v.into_iter().map(|(s, _)| s).collect();
            let espejo = grupo_es_espejo(&symbols);
            Type12Group {
                fingerprint: h[..8].to_owned(),
                symbols,
                espejo,
            }
        })
        .collect();
    type12.sort_by_key(|g| g.espejo);
    for p in pairs.iter_mut() {
        p.espejo = grupo_es_espejo(&[p.a.clone(), p.b.clone()]);
    }
    pairs.sort_by_key(|p| p.espejo);

    DuplicatesReport {
        analizadas: fingerprints.len(),
        blocks,
        type12,
        type3: pairs,
    }
}

impl DuplicatesReport {
    /// Total listed entries: identical groups plus near pairs.
    pub fn total(&self) -> usize {
        self.type12.len() + self.type3.len()
    }
}

/// The entries of `report` that TOUCH `files` (T-RUST-17A): every
/// identical group with at least one symbol in `files`, every near pair
/// with at least one side in `files`, with ALL their places kept — no
/// cap here (the 4+4 cap is `orient`'s, and stays there). Fingerprint
/// counts (`analizadas`/`blocks`) stay the project's, as in `analyze`.
pub fn for_files(report: &DuplicatesReport, files: &BTreeSet<String>) -> DuplicatesReport {
    DuplicatesReport {
        analizadas: report.analizadas,
        blocks: report.blocks,
        type12: report
            .type12
            .iter()
            .filter(|g| g.symbols.iter().any(|s| files.contains(&s.file)))
            .cloned()
            .collect(),
        type3: report
            .type3
            .iter()
            .filter(|p| files.contains(&p.a.file) || files.contains(&p.b.file))
            .cloned()
            .collect(),
    }
}

/// Código generado, área `generated` (T-RUST-18K, decisión M-417 opción B):
/// un grupo idéntico es generado cuando TODAS sus copias viven en archivos
/// generados; un par casi idéntico, cuando ambos lados lo son. Una copia a
/// mano mezclada con generado sigue siendo una señal real y va primero.
pub fn group_is_generated(symbols: &[DupSymbol], generated: &BTreeSet<String>) -> bool {
    !symbols.is_empty() && symbols.iter().all(|s| generated.contains(&s.file))
}

/// Los grupos generados al final, sin esconderlos (M-417): orden estable,
/// los de código a mano conservan su orden relativo y los generados el
/// suyo. El conteo total no cambia, solo el orden de presentación.
pub fn sort_generated_last(report: &mut DuplicatesReport, generated: &BTreeSet<String>) {
    report
        .type12
        .sort_by_key(|g| group_is_generated(&g.symbols, generated));
    report.type3.sort_by_key(|p| {
        group_is_generated(std::slice::from_ref(&p.a), generated)
            && group_is_generated(std::slice::from_ref(&p.b), generated)
    });
}

// ---------------------------------------------------------------------------
// Co-change filter (T-RUST-17C): over `analyze`'s groups, keep only the
// copies that changed together in git within a window, or groups with at
// least `min_copies` copies; everything else is discarded WITH its reason
// visible. Method (declared here, as the ticket requires): one
// `git log -U0 -p` pass with the Rust funcname pattern pinned for this
// pass alone (`core.attributesFile` points at a one-line `*.rs diff=rust`
// file plus `-c diff.rust.xfuncname=fn …`, the `userdiff=rust` equivalent,
// so the result does not depend on the repo's `.gitattributes` or the
// user's git config), attributing each hunk to the function named in its
// header — or, when the header carries no context (new-file hunks), to
// the `fn` defined in its added lines — and timestamping it with the
// commit. A pair of copies co-changed once per matched pair of events
// that share a commit, or — when `window_days > 0` — whose timestamps
// differ by at most that many days (greedy matching, each event used
// once).
//
// `window_days`, the co-change threshold (`min_cochanges`) and `min_copies`
// are DESIGN choices: there is deliberately NO `Default` here. The caller
// must declare them (the PM decides after seeing the measurements per
// option, T-RUST-17C pt. 3 — nobody tunes them to fit an expected outcome).
// `window_days = 0` means same-commit only. `min_copies = usize::MAX`
// disables the copies bypass; the ticket's rule is 3.
//
// Without git (no binary, or `root` is not a repository) the filter says so
// in `notice`, keeps the whole report untouched and discards nothing:
// it invents no co-change it could not measure.

/// Explicit co-change parameters. No `Default` on purpose (see above).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CochangeOptions {
    /// N: maximum gap in days between the two copies' change events.
    /// `0` = only changes in the same commit count.
    pub window_days: i64,
    /// Co-change threshold: matched co-change events a pair needs.
    /// `0` disables the threshold (every pair passes).
    pub min_cochanges: usize,
    /// Copies bypass: groups with at least this many copies are kept
    /// without measuring co-change (ticket rule: 3; `usize::MAX` = off).
    pub min_copies: usize,
}

/// One kept/discarded group or pair, with the visible reason.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CochangeRow {
    /// `"type12"` or `"type3"`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jaccard: Option<f64>,
    pub symbols: Vec<DupSymbol>,
    pub reason: String,
}

/// `analyze`'s report after co-change filtering, plus the audit trail:
/// every discarded group/pair appears in `discarded` with its reason, and
/// every survivor in `kept` with its own. Without git, `git_available` is
/// false, `notice` explains it and `report` is the input unchanged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CochangeFiltered {
    pub report: DuplicatesReport,
    pub kept: Vec<CochangeRow>,
    pub discarded: Vec<CochangeRow>,
    pub git_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
}

/// Change events per `(file, fn)`: `(commit timestamp, commit sha)` sorted,
/// from one `git log -U0 -p` pass over `files` (paths relative to `root`).
/// The funcname pattern is pinned (`diff.rust.xfuncname=fn …`) so the
/// attribution does not depend on local git configuration.
pub fn git_cochange_events(
    root: &Path,
    files: &[String],
) -> Result<BTreeMap<(String, String), Vec<(i64, String)>>, String> {
    // Where is `root` inside its repository? `git log` reports paths from
    // the repo root; the report's paths are relative to `root`.
    let prefix = {
        let out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["rev-parse", "--show-prefix"])
            .output()
            .map_err(|e| format!("sin git ejecutable: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "sin repositorio git en {}: {}",
                root.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    if files.is_empty() {
        return Ok(BTreeMap::new());
    }
    // Attributes override (deterministic attribution): the pinned
    // `diff.rust.xfuncname` pattern only applies where git assigns the
    // `rust` driver. Pointing `core.attributesFile` at a one-line file
    // (`*.rs diff=rust`) assigns it for this pass alone, so the hunk
    // context does not depend on the repo's `.gitattributes` or the
    // user's config. Only `.rs` files are logged, so overriding the
    // attributes file cannot change any other driver's hunks. If the
    // override file cannot be written, the pass still runs with the
    // repo's own attribution.
    static ATTR_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let attr_path = std::env::temp_dir().join(format!(
        "mcview-cochange-{}.attrs",
        std::process::id() as u64 * 1_000_000
            + ATTR_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let pinned = std::fs::write(&attr_path, "*.rs diff=rust\n").is_ok();
    if !pinned {
        let _ = std::fs::remove_file(&attr_path);
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root);
    if pinned {
        // `core.attributesFile` debe ir antes del subcomando `log`.
        cmd.arg("-c").arg(format!(
            "core.attributesFile={}",
            attr_path.display()
        ));
    }
    cmd.args([
        "-c",
        "diff.rust.xfuncname=fn[[:space:]][A-Za-z_][A-Za-z0-9_]*",
        "log",
        "-U0",
        "--format=%x00%ct%x00%H",
        "-p",
        "--diff-filter=AMRT",
    ]);
    let out = cmd
        .arg("--")
        .args(files)
        .output()
        .map_err(|e| format!("sin git ejecutable: {e}"))?;
    let _ = std::fs::remove_file(&attr_path);
    if !out.status.success() {
        return Err(format!(
            "git log fallo en {}: {}",
            root.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut by_key: BTreeMap<(String, String), Vec<(i64, String)>> = BTreeMap::new();
    let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new(); // (sha, file, fn)
    let mut cur: Option<(i64, String)> = None;
    let mut cur_file: Option<String> = None;
    // Candidate functions of the hunk being read: the header context plus
    // any `fn` defined in its added lines. New-file hunks carry no header
    // context (`@@ -0,0 … @@` with nothing after it), so without the
    // added-lines fallback a file's very first commit would be invisible.
    let mut pending: BTreeSet<String> = BTreeSet::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix('\0') {
            flush_hunk(&mut pending, &cur, &cur_file, &prefix, &mut by_key, &mut seen);
            cur_file = None;
            let mut it = rest.split('\0');
            if let (Some(ts), Some(sha)) = (it.next(), it.next()) {
                cur = ts.parse::<i64>().ok().map(|t| (t, sha.to_owned()));
            }
            continue;
        }
        if line.starts_with("diff --git ") {
            flush_hunk(&mut pending, &cur, &cur_file, &prefix, &mut by_key, &mut seen);
            cur_file = None;
            continue;
        }
        if let Some(path) = line.strip_prefix("+++ ") {
            cur_file = path.strip_prefix("b/").filter(|p| *p != "/dev/null").map(str::to_owned);
            continue;
        }
        if line.starts_with("@@") {
            flush_hunk(&mut pending, &cur, &cur_file, &prefix, &mut by_key, &mut seen);
            if let Some(f_name) = fn_name_in_hunk_header(line) {
                pending.insert(f_name);
            }
            continue;
        }
        if let Some(added) = line.strip_prefix('+') {
            if let Some(f_name) = fn_defined_in_added_line(added) {
                pending.insert(f_name);
            }
        }
    }
    flush_hunk(&mut pending, &cur, &cur_file, &prefix, &mut by_key, &mut seen);
    for evs in by_key.values_mut() {
        evs.sort();
        evs.dedup();
    }
    Ok(by_key)
}

/// Record one event per candidate fn of the hunk just finished, stamped
/// with its commit, deduplicated per `(sha, file, fn)`.
#[allow(clippy::too_many_arguments)]
fn flush_hunk(
    pending: &mut BTreeSet<String>,
    cur: &Option<(i64, String)>,
    cur_file: &Option<String>,
    prefix: &str,
    by_key: &mut BTreeMap<(String, String), Vec<(i64, String)>>,
    seen: &mut BTreeSet<(String, String, String)>,
) {
    let (Some((ts, sha)), Some(file)) = (cur, cur_file) else {
        pending.clear();
        return;
    };
    if pending.is_empty() {
        return;
    }
    let file = file
        .strip_prefix(prefix)
        .filter(|p| !p.is_empty())
        .unwrap_or(file.as_str())
        .to_owned();
    for f_name in std::mem::take(pending) {
        if seen.insert((sha.clone(), file.clone(), f_name.clone())) {
            by_key.entry((file.clone(), f_name)).or_default().push((*ts, sha.clone()));
        }
    }
}

/// `fn` defined by an added line of a `-U0` hunk (`pub`, `pub(…)`,
/// `unsafe`, `async`, `extern` prefixes tolerated): the fallback that
/// attributes new-file hunks, whose header carries no context.
/// Comment lines (`//…`) never count; a `fn` inside a block comment or a
/// string is noise the heuristic accepts and the doc declares.
fn fn_defined_in_added_line(line: &str) -> Option<String> {
    let t = line.trim_start();
    if t.starts_with("//") {
        return None;
    }
    let mut words = t.split(|c: char| {
        c.is_whitespace() || c == '(' || c == '<' || c == ';' || c == ':'
    });
    while let Some(w) = words.next() {
        if w == "fn" {
            let name: String = words
                .next()
                .unwrap_or("")
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

/// Function name named in a `-U0` hunk header (`@@ … @@ <ctx>`): the word
/// after `fn` in the context git picked with the pinned xfuncname pattern.
fn fn_name_in_hunk_header(header: &str) -> Option<String> {
    let ctx = header.rsplit("@@ ").next()?;
    let mut words = ctx.split_whitespace();
    while let Some(w) = words.next() {
        if w == "fn" {
            let name: String = words
                .next()?
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

/// Events of one copy: its file + base function (`name` before `/`, then
/// after the last `::`/`>` for qualified method names).
fn events_for(
    sym: &DupSymbol,
    events: &BTreeMap<(String, String), Vec<(i64, String)>>,
) -> Vec<(i64, String)> {
    let base = sym.name.split('/').next().unwrap_or(&sym.name);
    let tail = base
        .rsplit("::")
        .next()
        .unwrap_or(base)
        .rsplit('>')
        .next()
        .unwrap_or(base)
        .trim();
    let mut out: Vec<(i64, String)> = Vec::new();
    for cand in [base, tail] {
        if let Some(evs) = events.get(&(sym.file.clone(), cand.to_owned())) {
            out.extend(evs.iter().cloned());
        }
    }
    out.sort();
    out.dedup();
    out
}

struct PairStat {
    cochanges: usize,
    same_commit: usize,
    min_gap_secs: Option<i64>,
    n_a: usize,
    n_b: usize,
}

fn pair_stat(a: &[(i64, String)], b: &[(i64, String)], window_days: i64) -> PairStat {
    let window_secs = window_days.saturating_mul(86_400);
    let mut used = vec![false; b.len()];
    let mut cochanges = 0usize;
    for (ta, sa) in a {
        for (j, (tb, sb)) in b.iter().enumerate() {
            if used[j] {
                continue;
            }
            let same = sa == sb;
            let within = window_days > 0 && (ta - tb).abs() <= window_secs;
            if same || within {
                used[j] = true;
                cochanges += 1;
                break;
            }
            if *tb > ta + window_secs && window_days > 0 {
                break;
            }
        }
    }
    let same_commit = {
        let in_a: BTreeSet<&str> = a.iter().map(|(_, s)| s.as_str()).collect();
        b.iter().map(|(_, s)| s.as_str()).filter(|s| in_a.contains(s)).collect::<BTreeSet<_>>().len()
    };
    let min_gap_secs = a
        .iter()
        .flat_map(|(ta, _)| b.iter().map(move |(tb, _)| (ta - tb).abs()))
        .min();
    PairStat {
        cochanges,
        same_commit,
        min_gap_secs,
        n_a: a.len(),
        n_b: b.len(),
    }
}

fn gap_text(secs: Option<i64>) -> String {
    match secs {
        Some(s) => format!("{:.1}", s as f64 / 86_400.0),
        None => "sin eventos".to_owned(),
    }
}

/// Filter `report` by git co-change over `root` (see module note). Groups
/// with `>= opts.min_copies` copies are kept as-is; the rest need a pair of
/// copies with at least `opts.min_cochanges` matched co-change events
/// inside `opts.window_days` (0 = same commit only). Every kept and
/// discarded group carries its reason. Without git: `git_available=false`,
/// `notice` set, report untouched, nothing discarded.
pub fn filter_by_cochange(
    report: &DuplicatesReport,
    root: &Path,
    opts: &CochangeOptions,
) -> CochangeFiltered {
    let mut files: Vec<String> = Vec::new();
    for g in &report.type12 {
        for s in &g.symbols {
            if s.file.ends_with(".rs") && !files.contains(&s.file) {
                files.push(s.file.clone());
            }
        }
    }
    for p in &report.type3 {
        for s in [&p.a, &p.b] {
            if s.file.ends_with(".rs") && !files.contains(&s.file) {
                files.push(s.file.clone());
            }
        }
    }
    files.sort();
    let events = match git_cochange_events(root, &files) {
        Ok(e) => e,
        Err(why) => {
            let reason = format!(
                "conservado sin filtro (sin git): no se puede filtrar por co-cambio — {why}"
            );
            let mut kept = Vec::new();
            for g in &report.type12 {
                kept.push(CochangeRow {
                    kind: "type12".to_owned(),
                    fingerprint: Some(g.fingerprint.clone()),
                    jaccard: None,
                    symbols: g.symbols.clone(),
                    reason: reason.clone(),
                });
            }
            for p in &report.type3 {
                kept.push(CochangeRow {
                    kind: "type3".to_owned(),
                    fingerprint: None,
                    jaccard: Some(p.jaccard),
                    symbols: vec![p.a.clone(), p.b.clone()],
                    reason: reason.clone(),
                });
            }
            return CochangeFiltered {
                report: report.clone(),
                kept,
                discarded: Vec::new(),
                git_available: false,
                notice: Some(format!(
                    "sin git en {}: no se puede filtrar por co-cambio; el reporte se conserva completo ({why})",
                    root.display()
                )),
            };
        }
    };

    let evaluate = |symbols: &[DupSymbol]| -> (bool, String) {
        if opts.min_copies >= 2 && symbols.len() >= opts.min_copies {
            return (
                true,
                format!(
                    "conserva: {} copias (>= min_copias={})",
                    symbols.len(),
                    opts.min_copies
                ),
            );
        }
        let mut best: Option<(&DupSymbol, &DupSymbol, PairStat)> = None;
        for (i, x) in symbols.iter().enumerate() {
            for y in &symbols[i + 1..] {
                let st = pair_stat(&events_for(x, &events), &events_for(y, &events), opts.window_days);
                let better = match &best {
                    None => true,
                    Some((_, _, b)) => {
                        st.cochanges > b.cochanges
                            || (st.cochanges == b.cochanges && st.min_gap_secs < b.min_gap_secs)
                    }
                };
                if better {
                    best = Some((x, y, st));
                }
            }
        }
        let Some((x, y, st)) = best else {
            return (false, "descarta: sin par de copias que evaluar".to_owned());
        };
        let window_desc = if opts.window_days == 0 {
            "mismo commit".to_owned()
        } else {
            format!("ventana {} dias", opts.window_days)
        };
        let detail = format!(
            "mejor par {} {} <-> {} {}: co-cambios={} (umbral {}), {} ; mismo commit={}; brecha minima={} dias; eventos {}/{}",
            x.name,
            x.loc(),
            y.name,
            y.loc(),
            st.cochanges,
            opts.min_cochanges,
            window_desc,
            st.same_commit,
            gap_text(st.min_gap_secs),
            st.n_a,
            st.n_b
        );
        if opts.min_cochanges == 0 || st.cochanges >= opts.min_cochanges {
            (true, format!("conserva: co-cambio suficiente — {detail}"))
        } else {
            (false, format!("descarta: sin co-cambio suficiente — {detail}"))
        }
    };

    let mut kept = Vec::new();
    let mut discarded = Vec::new();
    let mut type12 = Vec::new();
    for g in &report.type12 {
        let (keep, reason) = evaluate(&g.symbols);
        let row = CochangeRow {
            kind: "type12".to_owned(),
            fingerprint: Some(g.fingerprint.clone()),
            jaccard: None,
            symbols: g.symbols.clone(),
            reason,
        };
        if keep {
            type12.push(g.clone());
            kept.push(row);
        } else {
            discarded.push(row);
        }
    }
    let mut type3 = Vec::new();
    for p in &report.type3 {
        let pair = vec![p.a.clone(), p.b.clone()];
        let (keep, reason) = evaluate(&pair);
        let row = CochangeRow {
            kind: "type3".to_owned(),
            fingerprint: None,
            jaccard: Some(p.jaccard),
            symbols: pair,
            reason,
        };
        if keep {
            type3.push(p.clone());
            kept.push(row);
        } else {
            discarded.push(row);
        }
    }
    CochangeFiltered {
        report: DuplicatesReport {
            analizadas: report.analizadas,
            blocks: report.blocks,
            type12,
            type3,
        },
        kept,
        discarded,
        git_available: true,
        notice: None,
    }
}

/// `analyze` + `filter_by_cochange` in one call, for callers that already
/// have the entries and the repository root.
pub fn analyze_filtered(
    entries: &[SkeletonEntry],
    threshold: f64,
    with_blocks: bool,
    root: &Path,
    opts: &CochangeOptions,
) -> CochangeFiltered {
    let report = analyze(entries, threshold, with_blocks);
    filter_by_cochange(&report, root, opts)
}

// ---------------------------------------------------------------------------
// BLAKE2b (RFC 7693), keyless sequential mode — the digest the oracle takes
// from `hashlib.blake2b(..., digest_size=16)`. No crate in the workspace
// provides it, and the fingerprint bytes are part of the parity contract.

const BLAKE2B_IV: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];

const BLAKE2B_SIGMA: [[usize; 16]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];

fn blake2b_g(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64) {
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
    v[d] = (v[d] ^ v[a]).rotate_right(32);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(24);
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
    v[d] = (v[d] ^ v[a]).rotate_right(16);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(63);
}

fn blake2b_compress(h: &mut [u64; 8], block: &[u8; 128], t: u128, last: bool) {
    let mut m = [0u64; 16];
    for i in 0..16 {
        m[i] = u64::from_le_bytes(block[i * 8..i * 8 + 8].try_into().expect("8 bytes"));
    }
    let mut v = [0u64; 16];
    v[..8].copy_from_slice(h);
    v[8..].copy_from_slice(&BLAKE2B_IV);
    v[12] ^= t as u64;
    v[13] ^= (t >> 64) as u64;
    if last {
        v[14] = !v[14];
    }
    for round in &BLAKE2B_SIGMA {
        blake2b_g(&mut v, 0, 4, 8, 12, m[round[0]], m[round[1]]);
        blake2b_g(&mut v, 1, 5, 9, 13, m[round[2]], m[round[3]]);
        blake2b_g(&mut v, 2, 6, 10, 14, m[round[4]], m[round[5]]);
        blake2b_g(&mut v, 3, 7, 11, 15, m[round[6]], m[round[7]]);
        blake2b_g(&mut v, 0, 5, 10, 15, m[round[8]], m[round[9]]);
        blake2b_g(&mut v, 1, 6, 11, 12, m[round[10]], m[round[11]]);
        blake2b_g(&mut v, 2, 7, 8, 13, m[round[12]], m[round[13]]);
        blake2b_g(&mut v, 3, 4, 9, 14, m[round[14]], m[round[15]]);
    }
    for i in 0..8 {
        h[i] ^= v[i] ^ v[i + 8];
    }
}

/// Keyless BLAKE2b of `data` at `outlen` bytes (1..=64), as the raw digest.
pub fn blake2b(data: &[u8], outlen: usize) -> Vec<u8> {
    debug_assert!((1..=64).contains(&outlen));
    let mut h = BLAKE2B_IV;
    // Parameter block: digest length, no key, fanout 1, depth 1 (sequential).
    h[0] ^= 0x0101_0000 ^ (outlen as u64);
    let mut offset = 0usize;
    let mut t: u128 = 0;
    loop {
        let remaining = data.len() - offset;
        if remaining > 128 {
            let mut block = [0u8; 128];
            block.copy_from_slice(&data[offset..offset + 128]);
            t += 128;
            blake2b_compress(&mut h, &block, t, false);
            offset += 128;
        } else {
            let mut block = [0u8; 128];
            block[..remaining].copy_from_slice(&data[offset..]);
            t += remaining as u128;
            blake2b_compress(&mut h, &block, t, true);
            break;
        }
    }
    let mut out = Vec::with_capacity(64);
    for w in h {
        out.extend_from_slice(&w.to_le_bytes());
    }
    out.truncate(outlen);
    out
}

/// Lowercase hex of `blake2b(data, digest_size)` — `hashlib...hexdigest()`.
pub fn blake2b_hex(data: &[u8], digest_size: usize) -> String {
    blake2b(data, digest_size)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::statement_count;

    #[test]
    fn statement_count_reads_top_level_only() {
        assert_eq!(statement_count(""), 0);
        assert_eq!(statement_count("Module([])"), 0);
        assert_eq!(statement_count("Module([Return(value=Constant(value='_'))])"), 1);
        // Nested commas (call args, tuples) are not statement separators.
        assert_eq!(
            statement_count("Module([Expr(value=Call(func=Name(id='_'), args=[Constant(value='_'), Constant(value='_')], keywords=[])), Return(value=None)])"),
            2
        );
        // Commas/brackets inside quoted strings do not count.
        assert_eq!(
            statement_count("Module([Expr(value=Constant(value='a,b]c')), Pass()])"),
            2
        );
        assert_eq!(
            statement_count("Module([Expr(value=Constant(value=\"x,y\")), Pass(), Pass()])"),
            3
        );
    }

    #[test]
    fn statement_count_reads_pipe_joined_rows() {
        assert_eq!(statement_count("Assign|Return"), 2);
        assert_eq!(statement_count("Assign"), 1);
    }
}
