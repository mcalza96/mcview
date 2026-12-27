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
//!   functions with at least the caller's `min_statements` and blocks
//!   with ≥ [`MIN_STATEMENTS_BLOCK`]. A `min_statements` under
//!   [`MIN_STATEMENTS_FN`] is floored to it: 4 is the rule, not a
//!   default. A higher block minimum filters upstream
//!   (`duplicate_entries`, `cfg.min_statements_block`).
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
//!   across seeds. Here tokens and 5-token windows are interned to dense
//!   ids (exact: no hash collision can merge two grams), each signature is
//!   a sorted, deduplicated `Vec<u64>`, candidates ascend, and the final
//!   sort is stable — so two Rust runs are bit-identical, and parity is
//!   asserted on the groups/pairs themselves, not on hash-order accidents.
//! - `tokens` mirrors Python `len(skeleton)`: a count of characters
//!   (Unicode scalar values), not bytes.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// `N_GRAMA` in the oracle: skeleton n-grams of this size.
pub const N_GRAMA: usize = 5;

/// Minimum statements for a function skeleton to enter the queue
/// (M-360): the default of `[duplicates] min_statements` and the lowest
/// value it can take. Enforced here so CLI and MCP see the same groups.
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
/// Under [`MIN_STATEMENTS_FN`] two functions are twins only when their whole
/// skeleton and all the names they reference match. That still pairs every
/// getter with every other one, so there must be at least this many names.
pub const MIN_SMALL_REFS: usize = 2;

/// The fingerprint of a whole skeleton under the minimum statements, or
/// `None` when it uses too few names to call two of them the same.
pub fn small_fingerprint(skeleton: &str, refs: usize) -> Option<String> {
    if skeleton.is_empty() || refs < MIN_SMALL_REFS {
        return None;
    }
    Some(blake2b_hex(skeleton.as_bytes(), 8))
}

/// What `--exists` and `--diff` say about the functions whose shape they did
/// not compare; `None` when there are none.
pub fn too_small_note(names: &[String]) -> Option<String> {
    let first = names.first()?;
    let more = match names.len() - 1 {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    Some(format!(
        "{} function(s) too small to compare by shape, not checked for near copies: {}{more}",
        names.len(),
        crate::display::display(first)
    ))
}

/// Minimum statements for a nested block to enter the queue (M-360):
/// the CLI's `min_statements_block` default, same single rule.
pub const MIN_STATEMENTS_BLOCK: usize = 3;

/// The minimum `analyze` actually applies for functions when the
/// declared `min_statements` is `min_statements` (T-RUST-19EM, #323):
/// the declared value floored to [`MIN_STATEMENTS_FN`]. The single
/// place the CLI headers read, so what is printed is what ran: with
/// `[duplicates] min_statements = 2` the queue never went under 4.
pub fn effective_min_statements(min_statements: usize) -> usize {
    min_statements.max(MIN_STATEMENTS_FN)
}

/// The minimum actually applied for nested blocks (T-RUST-19EM, #323):
/// the declared `min_statements_block` floored to
/// [`MIN_STATEMENTS_BLOCK`]. Blocks are filtered upstream by the
/// declared minimum and again here, so the applied floor is the max.
pub fn effective_min_statements_block(min_statements_block: usize) -> usize {
    min_statements_block.max(MIN_STATEMENTS_BLOCK)
}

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

/// Tokens of a skeleton, as `views/duplicates.py:_ngrams` sees them after
/// `s.replace('(', " ( ").replace(')', " ) ").replace(',', " ")` and
/// `split_whitespace`: parentheses are their own token, commas and
/// whitespace separate, everything else is part of a token. Slices borrow
/// from `s`, so no per-token allocation.
fn tokens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in s.char_indices() {
        if c == '(' || c == ')' || c == ',' || c.is_whitespace() {
            if let Some(st) = start.take() {
                out.push(&s[st..i]);
            }
            if c == '(' || c == ')' {
                out.push(&s[i..i + c.len_utf8()]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(st) = start {
        out.push(&s[st..]);
    }
    out
}

/// `views/duplicates.py:_ngrams`: tokenize by spacing parentheses and
/// dropping commas, then every window of `N_GRAMA` tokens joined by a
/// single space. A skeleton with fewer than 5 tokens yields no grams.
pub fn ngrams(s: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for_each_ngram(s, |g| {
        out.insert(g.to_owned());
    });
    out
}

/// Every n-gram of `s`, in window order, handed to `f` as the joined text
/// of one reusable buffer (T-OPT-07): `ngrams` keeps the set, the exists
/// signature only needs to hash each gram once, so materializing the whole
/// `BTreeSet<String>` was pure allocation. Same tokenization and same
/// windows as [`ngrams`]; the buffer is only valid inside the call.
pub(crate) fn for_each_ngram(s: &str, mut f: impl FnMut(&str)) {
    let toks = tokens(s);
    if toks.len() < N_GRAMA {
        return;
    }
    let mut gram = String::new();
    for w in toks.windows(N_GRAMA) {
        gram.clear();
        for (i, t) in w.iter().enumerate() {
            if i > 0 {
                gram.push(' ');
            }
            gram.push_str(t);
        }
        f(&gram);
    }
}

/// Common elements of two sorted, duplicate-free slices (merge walk).
fn intersection_count(a: &[u64], b: &[u64]) -> usize {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    n
}

/// The top-level statements of a transported skeleton, each as its own
/// slice, read off the shape itself because the facts carry the skeleton,
/// not the AST (mirrors `extraction/rs.py:_piezas` for the `|`-joined rows).
///
/// - Python row: `Module([s1, s2, …])` — elements of the outer list, with
///   nested brackets and quoted strings (which may hold commas/brackets)
///   skipped at depth.
/// - Every other row: one shape per statement joined by `|`.
pub fn statements(skeleton: &str) -> Vec<&str> {
    if skeleton.is_empty() {
        return Vec::new();
    }
    let Some(rest) = skeleton.strip_prefix("Module([") else {
        return skeleton.split('|').collect();
    };
    if rest.starts_with(']') {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut end = rest.len();
    let mut depth: i32 = 1; // inside Module([
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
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
            ',' if depth == 1 => {
                out.push(rest[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
        if depth == 0 {
            end = i;
            break;
        }
    }
    out.push(rest[start..end].trim());
    out
}

/// How many [`statements`] a skeleton has: the count the
/// minimum-statements rule (`cfg.min_statements`) compares against.
pub fn statement_count(skeleton: &str) -> usize {
    statements(skeleton).len()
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
/// applied here — see the module note — with `min_statements` (the
/// project's `cfg.min_statements`) floored to [`MIN_STATEMENTS_FN`]. The T-RUST-18D bypass lives here
/// too: small functions still queue, and the same function name in
/// [`MIN_DISTINCT_FILES_BYPASS`] distinct files survives regardless of
/// size.
///
/// Espejos (T-RUST-18P): los grupos/pares marcados con [`grupo_es_espejo`]
/// van al final de su lista (orden estable, sin descartar nada).
pub fn analyze(
    entries: &[SkeletonEntry],
    threshold: f64,
    min_statements: usize,
    with_blocks: bool,
) -> DuplicatesReport {
    let min_statements = effective_min_statements(min_statements);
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
                let grande = statement_count(esq) >= min_statements;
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

    // Exact gram ids, dense: tokens are interned once (slices, no string
    // per window), every 5-token window gets an id, and a signature is the
    // sorted, deduplicated `Vec<u64>` of its window ids. Two windows are
    // the same gram exactly when their token ids coincide, so no hash
    // collision can merge distinct grams.
    let mut token_ids: HashMap<&str, u32> = HashMap::new();
    let mut window_ids: HashMap<[u32; N_GRAMA], u64> = HashMap::new();
    let mut grams: Vec<Vec<u64>> = Vec::with_capacity(unicos.len());
    for (_, esq) in &unicos {
        let ids: Vec<u32> = tokens(esq)
            .into_iter()
            .map(|tok| {
                let next = token_ids.len() as u32;
                *token_ids.entry(tok).or_insert(next)
            })
            .collect();
        let mut firma: Vec<u64> = Vec::with_capacity(ids.len().saturating_sub(N_GRAMA - 1));
        for w in ids.windows(N_GRAMA) {
            let key: [u32; N_GRAMA] = w.try_into().expect("N_GRAMA tokens");
            let next = window_ids.len() as u64;
            firma.push(*window_ids.entry(key).or_insert(next));
        }
        firma.sort_unstable();
        firma.dedup();
        grams.push(firma);
    }
    let mut freq: Vec<usize> = vec![0; window_ids.len()];
    for g in &grams {
        for &id in g {
            freq[id as usize] += 1;
        }
    }

    // Postings by dense gram id: no hashing in the pair loop.
    let mut index: Vec<Vec<usize>> = vec![Vec::new(); window_ids.len()];
    let mut pairs: Vec<Type3Pair> = Vec::new();
    let chars: Vec<usize> = unicos.iter().map(|(_, e)| e.chars().count()).collect();
    let largos: Vec<usize> = grams.iter().map(|g| g.len()).collect();
    for (i, (s_i, _)) in unicos.iter().enumerate() {
        let g_i = &grams[i];
        let li = g_i.len();
        // Size discard: the best possible Jaccard is min/max, so a pair
        // outside [t*|g_i|, |g_i|/t] cannot reach the threshold.
        let menor = t * li as f64;
        let mayor = li as f64 / t;
        let mut candidatos: Vec<usize> = Vec::new();
        for ng in g_i {
            for &j in &index[*ng as usize] {
                let lj = largos[j];
                if menor <= lj as f64 && lj as f64 <= mayor {
                    candidatos.push(j);
                }
            }
        }
        candidatos.sort_unstable();
        candidatos.dedup();
        for j in candidatos {
            let g_j = &grams[j];
            let lj = g_j.len();
            debug_assert!(menor <= lj as f64 && lj as f64 <= mayor);
            let comunes = intersection_count(g_i, g_j);
            if comunes < 3 {
                continue;
            }
            let union = li + lj - comunes;
            if union > 0 && comunes as f64 / union as f64 >= t {
                let (s_j, _) = &unicos[j];
                pairs.push(Type3Pair {
                    jaccard: comunes as f64 / union as f64,
                    a: s_j.clone(),
                    b: s_i.clone(),
                    tokens: std::cmp::min(chars[i], chars[j]) / 10,
                    espejo: false,
                });
            }
        }
        // Prefix: the globally rarest grams, `|g| - ceil(t*|g| - 1e-9) + 1` of them.
        let prefijo = li as i64 - (t * li as f64 - 1e-9).ceil() as i64 + 1;
        let k = prefijo.max(0) as usize;
        if k > 0 {
            let mut ordenados: Vec<(usize, u64)> =
                g_i.iter().map(|&id| (freq[id as usize], id)).collect();
            if k < ordenados.len() {
                ordenados.select_nth_unstable(k - 1);
                ordenados.truncate(k);
            }
            ordenados.sort_unstable();
            for (_, ng) in ordenados {
                index[ng as usize].push(i);
            }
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
    use super::{statement_count, statements};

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

    #[test]
    fn statement_count_reads_both_transports() {
        // Rust/TS row: `|`-joined shapes, kinds carry no pipe.
        assert_eq!(statement_count(""), 0);
        assert_eq!(statement_count("expression_statement"), 1);
        assert_eq!(
            statement_count("let_declaration|expression_statement(call_expression(a,b))"),
            2
        );
        // Python row: Module([dump, dump]) — nested commas are deeper.
        assert_eq!(statement_count("Module([])"), 0);
        assert_eq!(statement_count("Module([Assign()])"), 1);
        assert_eq!(
            statement_count("Module([Assign(Call(Name(), Load()), BinOp()), Return(Name())])"),
            2
        );
    }

    #[test]
    fn statements_splits_only_at_the_top_level() {
        assert_eq!(statements("a|b(c,d)|e"), ["a", "b(c,d)", "e"]);
        assert_eq!(
            statements(r"Module([Assign(Name(), [Load(), 'a, \'b']), Expr(Call()), Return()])"),
            [r"Assign(Name(), [Load(), 'a, \'b'])", "Expr(Call())", "Return()"]
        );
    }
}
