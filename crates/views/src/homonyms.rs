//! Divergent homonyms — the same function name defined in 2+ files,
//! grouped by body shape (T-RUST-18N, ruido abajo en T-RUST-18T).
//!
//! The clones that mattered most diverged (`widthOf`, `isRecord`,
//! `fetchCached`): exact copies were almost always noise. On openship
//! (M-450) 18N gave 562 groups, 556 divergent, almost all noise:
//! co-located tests (`*.test.tsx`), generic verbs, framework
//! conventions (`GET`/`generateMetadata`/`clientLoader`), `escapeHtml`
//! as a function vs a const arrow with the same body. So `analyze` is
//! the one chokepoint (CLI and MCP share it) applying the M-450 rules
//! before grouping, tightened by the PO's retornos (M-474, M-482):
//!
//! 0. test files by name (`*.test.*`, `*.spec.*`, `__tests__/`) never
//!    enter — not just the configured test dirs;
//! 1. module-level functions enter, exported OR local (M-482
//!    corrige a M-474: «solo exportadas» borraba justo lo valioso —
//!    en thinkrail `isRecord` son `function` locales y en openship
//!    `formatBytes` caía de 8 a 3 archivos). `exported` still comes
//!    from the caller (`homonym_entries`: TypeScript trusts
//!    `named_exports` + `default_exports`, Python treats a public
//!    module-level name as exported, other languages carry no signal
//!    and are not punished) but it only feeds rule 4 now. No closures
//!    or handlers defined inside another function or component
//!    (`handleSubmit`, `onAbort`): nesting comes from the caller as
//!    `top_level` (`homonym_entries` reads it off the per-file symbols,
//!    classes included);
//! 2. OUT `export default` (`default_export`: the framework calls it by
//!    place, not by name) and framework-convention FILES (M-474): the
//!    framework calls them by place, so same-name copies across them
//!    are the convention working, not a clone — `page`, `layout`,
//!    `loading`, `not-found`, `error`, `route`, `opengraph-image`,
//!    `twitter-image` (any extension). The M-450 convention NAMES not
//!    covered by the file rule stay out too (`generateMetadata`,
//!    `generateStaticParams`, `loader`, `action`, `clientLoader`, the
//!    `default` literal); the old verb-in-`route.ts` branch died as
//!    subsumed by the file rule;
//! 3. OUT class/object methods (se mantiene): they are never
//!    `function` symbols, and anything contained in a function/class
//!    range dies under rule 1 too;
//! 4. OUT local non-exported components with a PascalCase name
//!    (`Field`, `SectionCard`: nobody can import them, so they are not
//!    confusable — an exported `Page` outside convention files still
//!    counts);
//! 5. OUT single lowercase-word names (`list`, `create`, `remove`,
//!    `update`, `get`, `disconnect`: they dominate the top today) — one
//!    all-lowercase-alpha token; `save_record` or `GET` survive the
//!    letter test. The old M-450 verb filter stays dead;
//! 6. equivalent bodies share a variant whatever the form:
//!    `function f(x){return e}` ≡ `const f = (x) => e`. The tree-style
//!    skeleton of an expression-bodied arrow is a bare expression row
//!    (`call_expression(…)`); the same body behind `return` is
//!    `return_statement(call_expression(…))`. Canonicalization wraps
//!    the bare row, so both hash alike. Single-word rows (Rust) and
//!    `Module(…)` rows (Python) are out of scope: without tree roots
//!    the wrap cannot tell an expression from a statement;
//!
//! 7. delegation between layers is not divergence (T-RUST-18Y,
//!    retorno 1 afina la premisa falsa): a copy delegates to another
//!    variant only through THAT symbol — its body reaches the shared
//!    name through another module (`svc.f()`: `member_calls`, the
//!    qualified edge the graph resolves by name) or its file imports
//!    that symbol (`import { f }`, `import { f as g }`, `mod.f` at
//!    module scope: `file_refs`, what the graph files under
//!    `module_refs`) or its body calls it through a written Rust
//!    path (`crate::m::f`, `super::f`, `self::f`, `Tipo::f`:
//!    `qualified_calls`, T-RUST-19T — the extractor resolves the
//!    path to a `::` name while a bare call resolves to nothing, so
//!    a path call is delegation, never recursion). A bare
//!    self-reference is the copy calling
//!    itself (recursion, `every(isRecord)`), never another layer;
//!    importing the module for another name (`import { otraCosa }`)
//!    leaves another name, so it never fires. The exemption is per
//!    pair: the group still diverges while any cross-file pair of
//!    distinct bodies has no delegation edge between them.
//!    Two copies with no edge between them still diverge
//!    (`isRecord` in three files, none reaching it through a
//!    module).
//!
//! 8. adapters of one shared third function are not divergence
//!    (T-RUST-19P, retorno 1 afina la premisa falsa): every copy is
//!    short (at most `ADAPTER_MAX_STATEMENTS` statements — coarse
//!    factory shapes read 1 and never trip it), every copy calls the
//!    same third function `X` (not the group) anywhere in its own
//!    range, nested closures included (factories return an arrow;
//!    the shared call lives inside), `X` resolves to a definition
//!    of its own in the repo in EVERY copy — defined in the same
//!    file or imported through a relative specifier (`./x`,
//!    `../x`); a bare-spec import (`express`,
//!    `@modelcontextprotocol/server`, `node:fs`) names a package
//!    or the runtime, and a member-only use (`Math.floor`: a
//!    global, `srv.f()`: unresolvable by name) binds nothing of
//!    its own, so neither ever poses as the adapted function —, no
//!    copy calls any other PROJECT function in bare form
//!    (relatively imported or same-file-defined — bare-spec
//!    imports like framework types count as glue, as do params,
//!    locals and globals), `X` is lowercase-led (a shared `Options`
//!    type is not an adapted function), and every copy shares the
//!    same control shape (same multiset of `if`/`throw`/loop tokens
//!    over the whole skeleton, nests included) AND the same guards
//!    (the predicate of every `if`/ternary, consequence dropped:
//!    `return`/`await` wrapping stays deaf — emitting the answer IS
//!    the glue — but a guard of its own, `if (!seconds)` vs
//!    `if (seconds === null || …)`, keeps the group divergent). A
//!    variant with an extra validation of its own changes the shape
//!    or the guards, so the group stays divergent. Adapters show as
//!    `adaptadores de X` (`adapter_of`) instead of divergentes. The
//!    rule is deliberately deaf in three directions:
//!    member-called project functions, same-repo-bare-spec extra
//!    calls, and member-only shared calls (`srv.f()` through a
//!    namespace import) never trip it (a missed adapter, never a
//!    hidden clone).
//!
//! 9. homonyms only compare like with like (T-RUST-19AH): free
//!    functions with free functions, methods with methods of the same
//!    owner type (`Lexer::next_is` vs `Parser::next_is` never meet —
//!    the group key is `(name, owner)`); `impl Trait` methods never
//!    enter a group by name (`FromStr for A` vs `FromStr for B` is not
//!    a clone). Class/object methods of other languages keep their
//!    older rule (not top-level, out);
//! 10. variants under mutually exclusive platform conditions are not
//!    divergence (T-RUST-19AH, extended to Go in T-RUST-19AN):
//!    `#[cfg(unix)] f` vs `#[cfg(windows)] f` (own or enclosing
//!    `impl`/`mod` attributes, `target_os` / `target_family` /
//!    `target_arch` included, `not`/`any`/`all` nesting understood)
//!    and Go files carrying the same conditions in `cfgs` (the
//!    extractor puts the `_linux`/`_windows` filename suffix and the
//!    `//go:build` / `// +build` constraints there as `target_os` /
//!    `target_arch` / `unix` predicates) and Python `sys.platform` /
//!    `os.name` / `platform.system` branches show as `por plataforma`
//!    (`platform`), never as divergentes. Two free functions with
//!    different ordinary guards carry no condition and stay divergent.
//!    The conditions are language machinery, never repo/folder/package
//!    names.
//!
//! 11. divergent variants carry their resemblance (T-RUST-19AI): every
//!    divergent group reports its CLOSEST pair (the maximum over
//!    variant pairs, never the minimum) with a 0-to-1 similarity over
//!    the canonical skeletons plus at most 5 differences (rows or
//!    calls in one and missing in the other, each with `file:line`).
//!    `orient` orders divergent groups by that similarity, highest
//!    first. The text reads `copias que difieren en (iguales salvo:
//!    …)`, never a defect verdict — the caveat says shape is not equivalence.
//! 12. copies across types (T-RUST-19AI): same-named methods of
//!    DIFFERENT owners (what 19AH took out of the groups) are
//!    compared with the same similarity and reported apart as
//!    `copias entre tipos`, one entry per name, only when the closest
//!    cross-owner pair is almost identical (high general threshold).
//!    They never return to `divergent`; `impl Trait` and platform
//!    conditioned copies stay out.
//!
//! After grouping, the 18N rules still hold: one file only is not a
//! homonym; no/empty skeleton is not comparable; a single variant
//! with every copy exactly 1 statement is trivial — but a DIVERGED
//! 1-statement group always shows.
//!
//! Fingerprints reuse `duplicates::blake2b_hex` with the oracle's `h[:8]`
//! convention; statement counts reuse `duplicates::statement_count`.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

/// One function definition entering the analysis: the exported facts
/// row (name/file/line) plus its body skeleton for shape grouping.
/// `top_level` and `exported` are caller-computed (rules 2 and 3):
/// `homonym_entries` derives nesting from the per-file symbols
/// (functions contained in a function/class range are not top-level)
/// and export from the language's own signal. `exported` only feeds
/// rule 4 now (M-482: exported OR local count); `default_export`
/// marks membership in the file's `default_exports` (out: the
/// framework calls it by place). `calls`, `member_calls` and
/// `file_refs` are the delegation evidence (T-RUST-18Y retorno 1):
/// the distinct names this copy references inside its own body
/// (`calls`: bare identifier uses — recursion and `every(f)` live
/// here, the copy calling itself), the distinct member names it
/// reaches through another module there (`member_calls`: `mod.f`,
/// `m["f"]` — non-lexical sites, the outward edge), and the
/// distinct names its file references outside every symbol range
/// (`file_refs` — what the graph files under `module_refs`:
/// `import { f }`, `import { f as g }`, `mod.f` at module scope).
/// All travel as bare names (the graph's by-name pass).
/// `qualified_calls` (T-RUST-19T) are the bare names this copy
/// calls through a written Rust path (`crate::m::f`, `super::f`,
/// `self::f`, `Tipo::f`): the extractor resolves them to a
/// `::`-joined path ending in the called name, while a bare call
/// resolves to nothing — so a path call is delegation through
/// another layer, never recursion. TypeScript/Python paths stay
/// empty (only the Rust row resolves paths), so their behavior
/// never changes.
/// `file_defs` (T-RUST-19P rule 8) lists the function names defined
/// in the same file: a bare call to one of them reaches another
/// project function even though it was never imported.
/// `subtree_calls`/`subtree_member_calls` (rule 8) are the same
/// evidence over the copy's WHOLE range, nested closures included
/// (factories like `originValidation` return an arrow and the shared
/// call lives inside it) — rule 7 keeps the innermost-only `calls`
/// untouched. `import_specs` maps the file's local import names to
/// their raw specifier (`"./x"` vs `"express"`): rule 8 tells
/// project calls (relative specs, same-file defs) apart from
/// framework/platform glue (bare specs, params, locals, globals).
#[derive(Clone, Debug, PartialEq)]
pub struct HomonymEntry {
    pub name: String,
    pub file: String,
    pub line: u32,
    pub top_level: bool,
    pub exported: bool,
    pub default_export: bool,
    pub skeleton: String,
    pub calls: Vec<String>,
    pub member_calls: Vec<String>,
    pub file_refs: Vec<String>,
    /// Bare names called through a written Rust path (T-RUST-19T):
    /// `crate::m::f`, `super::f`, `self::f`, `Tipo::f`. Subset of
    /// `calls` by name (lexico sites whose resolved path is
    /// `::`-joined and ends in the called name); rule 7 reads them
    /// as delegation, `calls` alone stays recursion.
    pub qualified_calls: Vec<String>,
    pub file_defs: Vec<String>,
    pub subtree_calls: Vec<String>,
    pub subtree_member_calls: Vec<String>,
    pub import_specs: BTreeMap<String, String>,
    /// T-RUST-19AH: tipo dueño del `impl` que contiene la función
    /// (`Lexer` en `impl Lexer { … }`); `""` en funciones libres. Los
    /// grupos solo comparan libres con libres o métodos con el mismo
    /// dueño.
    pub owner: String,
    /// T-RUST-19AH: método dentro de `impl Trait for T`. Nunca forma
    /// grupo por nombre (ni siquiera con el mismo dueño).
    pub trait_impl: bool,
    /// T-RUST-19AH: predicados `cfg(…)` crudos que condicionan la copia
    /// (`unix`, `target_os = "linux"`, propios o del `impl`/`mod`
    /// envolvente). La normalización a plataforma vive aquí abajo.
    pub cfgs: Vec<String>,
}

/// One definition site of a homonym group, in the exported shape
/// (`name`/`file`/`line`, like `duplicates::DupSymbol`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomonymSymbol {
    pub name: String,
    pub file: String,
    pub line: u32,
}

impl HomonymSymbol {
    /// `"file:line"` — the `loc` property.
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// One body variant: the copies sharing a skeleton fingerprint, in
/// `(file, line)` order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomonymVariant {
    pub fingerprint: String,
    pub symbols: Vec<HomonymSymbol>,
}

/// The closest variant pair of a divergent group (T-RUST-19AI): the
/// maximum similarity over variant pairs, never the minimum. `a` and
/// `b` are `file:line` places (the first copy of each variant, in
/// `(file, line)` order); `diffs` lists at most 5 differences (rows
/// or calls in one and missing in the other, each with its own
/// `file:line`). `None` on every non-divergent group, so existing
/// JSON reads exactly as before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClosestPair {
    pub similarity: f64,
    pub a: String,
    pub b: String,
    #[serde(default)]
    pub diffs: Vec<String>,
}

/// One almost-identical same-named method pair across owner types
/// (T-RUST-19AI, `copias entre tipos`): what 19AH took out of the
/// groups, compared with the same shape similarity and reported
/// apart. One entry per name (its closest cross-owner pair), only
/// when that pair reaches [`CROSS_TYPE_MIN_SIMILARITY`]. Never
/// `divergent`; `impl Trait` and platform-conditioned copies never
/// enter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CrossTypeCopy {
    pub name: String,
    pub owner_a: String,
    pub owner_b: String,
    pub similarity: f64,
    pub a: HomonymSymbol,
    pub b: HomonymSymbol,
    #[serde(default)]
    pub diffs: Vec<String>,
}

/// Minimum shape similarity for a cross-type pair to be reported
/// (T-RUST-19AI): 0.85 of shared shape tokens (Dice) — a single extra
/// branch in a typical multi-statement body stays above, unrelated
/// bodies fall far below. A plain language-agnostic bar: no repo,
/// folder, package or symbol name plays any role.
pub const CROSS_TYPE_MIN_SIMILARITY: f64 = 0.85;

/// How different two variants may read while still counting as near
/// copies in the synthetic locks: kept next to the threshold so the
/// story stays in one place (locks assert against these directly).
pub const HIGH_SIMILARITY: f64 = 0.85;

/// One homonym: a function name defined in 2+ files, its copies
/// grouped by body shape. `divergent` marks more than one variant.
/// `adapter_of` (T-RUST-19P rule 8): when the group stopped being
/// divergent because every copy adapts one shared third function,
/// that function's name travels here (`adaptadores de X`); `None`
/// otherwise. It serializes only when present, so groups without
/// adapters read exactly as before.
/// `platform` (T-RUST-19AH rule 10): when the group stopped being
/// divergent because every copy lives under a mutually exclusive
/// platform condition, the differing conditions travel here (`por
/// plataforma`); `None` otherwise. Same `skip_serializing_if`
/// contract: existing JSON keys read exactly as before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomonymGroup {
    pub name: String,
    pub files: Vec<String>,
    pub variants: Vec<HomonymVariant>,
    pub divergent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// T-RUST-19AI: the closest variant pair and its differences.
    /// Present on divergent groups only; `None` otherwise, so
    /// non-divergent groups (and every pre-19AI consumer) read
    /// exactly as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closest: Option<ClosestPair>,
}

impl HomonymGroup {
    /// Total copies across variants.
    pub fn copies(&self) -> usize {
        self.variants.iter().map(|v| v.symbols.len()).sum()
    }
}

/// Group homonym entries by name and body shape (T-RUST-18N,
/// noise rules T-RUST-18T). Entries arrive in deterministic caller
/// order (walk order from the index); groups come out sorted by name,
/// variants in first-seen order, symbols in `(file, line)` order.
/// T-RUST-19AH: the group key is `(name, owner)` — free functions only
/// compare with free functions, methods only with methods of the same
/// owner type (`Lexer::next_is` vs `Parser::next_is` never meet);
/// `impl Trait` methods never enter at all.
pub fn analyze(entries: &[HomonymEntry]) -> Vec<HomonymGroup> {
    let mut by_key: BTreeMap<(&str, &str), Vec<&HomonymEntry>> = BTreeMap::new();
    for e in entries {
        // (19AH-a/b): los métodos de `impl Trait` nunca forman grupo.
        if e.trait_impl {
            continue;
        }
        if e.skeleton.is_empty() {
            continue;
        }
        if is_test_file(&e.file) {
            continue;
        }
        if !e.top_level {
            continue;
        }
        // (M-482): exported OR local count; out `export default`
        // (rule 2), local PascalCase components nobody can import
        // (rule 4), and single lowercase-word names (rule 5).
        if e.default_export {
            continue;
        }
        if !e.exported && is_local_component(&e.name) {
            continue;
        }
        if is_single_lowercase_word(&e.name) {
            continue;
        }
        // Rule 4 (M-474): archivos de convención por nombre.
        if is_convention_file(&e.file) {
            continue;
        }
        if is_framework_convention(e) {
            continue;
        }
        by_key
            .entry((e.name.as_str(), e.owner.as_str()))
            .or_default()
            .push(e);
    }
    let mut out = Vec::new();
    for ((name, _owner), defs) in by_key {
        let files: BTreeSet<&str> = defs.iter().map(|e| e.file.as_str()).collect();
        if files.len() < 2 {
            continue;
        }
        let mut order: Vec<String> = Vec::new();
        let mut variants: BTreeMap<String, Vec<HomonymSymbol>> = BTreeMap::new();
        let mut skel_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut fp_of: BTreeMap<(String, u32), String> = BTreeMap::new();
        for e in &defs {
            let canon = canonical_skeleton(&e.skeleton);
            let fp = crate::duplicates::blake2b_hex(canon.as_bytes(), 16)[..8].to_owned();
            if !variants.contains_key(&fp) {
                order.push(fp.clone());
            }
            fp_of.insert((e.file.clone(), e.line), fp.clone());
            variants.entry(fp.clone()).or_default().push(HomonymSymbol {
                name: e.name.clone(),
                file: e.file.clone(),
                line: e.line,
            });
            skel_of.entry(fp).or_default().push(e.skeleton.clone());
        }
        for syms in variants.values_mut() {
            syms.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| a.line.cmp(&b.line)));
        }
        // Rule 7 (T-RUST-18Y retorno 1): delegation is per pair of
        // variants — the group still diverges while any cross-file
        // pair of distinct bodies has no delegation edge between
        // them.
        let mut divergent = has_undelegated_pair(name, &defs, &fp_of, &order);
        // Rule 10 (T-RUST-19AH): variants under mutually exclusive
        // platform conditions are not divergence (`#[cfg(unix)]` vs
        // `#[cfg(windows)]`, `sys.platform` branches) — they show as
        // `por plataforma`. Checked before rule 8: an explicit
        // condition beats shape inference.
        let mut platform = None;
        if divergent {
            if let Some(p) = platform_of(&defs, &fp_of) {
                divergent = false;
                platform = Some(p);
            }
        }
        // Rule 8 (T-RUST-19P): adapters of one shared third function
        // stop being divergent and carry its name instead.
        let mut adapter_of = None;
        if divergent {
            if let Some(x) = adapter_target(name, &defs) {
                divergent = false;
                adapter_of = Some(x);
            }
        }
        if adapter_of.is_none()
            && !divergent
            && skel_of.values().all(|ss| {
                ss.iter()
                    .all(|s| crate::duplicates::statement_count(s) == 1)
            })
        {
            continue;
        }
        // T-RUST-19AI: the closest variant pair (maximum similarity,
        // never the minimum) travels on divergent groups only.
        let closest = if divergent {
            let mut views: Vec<(String, String, BTreeSet<String>)> = Vec::new();
            for fp in &order {
                let mut members: Vec<&&HomonymEntry> = defs
                    .iter()
                    .filter(|e| fp_of.get(&(e.file.clone(), e.line)) == Some(fp))
                    .collect();
                members.sort_by(|a, b| {
                    a.file.cmp(&b.file).then_with(|| a.line.cmp(&b.line))
                });
                let first = members.first().expect("variant just indexed");
                let mut calls = BTreeSet::new();
                for m in &members {
                    calls.extend(call_names(m));
                }
                views.push((
                    canonical_skeleton(&first.skeleton),
                    format!("{}:{}", first.file, first.line),
                    calls,
                ));
            }
            best_pair(&views).map(|(similarity, a, b, diffs)| ClosestPair {
                similarity,
                a,
                b,
                diffs,
            })
        } else {
            None
        };
        out.push(HomonymGroup {
            name: name.to_owned(),
            files: files.into_iter().map(str::to_owned).collect(),
            variants: order
                .into_iter()
                .map(|fp| HomonymVariant {
                    fingerprint: fp.clone(),
                    symbols: variants.remove(&fp).expect("variant just indexed"),
                })
                .collect(),
            divergent,
            adapter_of,
            platform,
            closest,
        });
    }
    // T-RUST-19AI: divergent groups lead, ordered by closest-pair
    // similarity (highest first, ties by name); the rest keep their
    // name order. The sort is stable, so nothing else moves.
    out.sort_by(|a, b| match (a.divergent, b.divergent) {
        (true, true) => b
            .closest_similarity()
            .partial_cmp(&a.closest_similarity())
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name)),
        (true, false) => Ordering::Less,
        (false, true) => Ordering::Greater,
        (false, false) => a.name.cmp(&b.name),
    });
    out
}

impl HomonymGroup {
    /// Closest-pair similarity, or below zero when the group carries
    /// none (never divergent then): only an ordering helper.
    fn closest_similarity(&self) -> f64 {
        self.closest.as_ref().map(|c| c.similarity).unwrap_or(-1.0)
    }
}

/// The bare call names one copy uses (T-RUST-19AI diffs): plain,
/// member and path calls together — what the copy reaches by name,
/// whatever the spelling.
fn call_names(e: &HomonymEntry) -> BTreeSet<String> {
    e.calls
        .iter()
        .chain(e.member_calls.iter())
        .chain(e.qualified_calls.iter())
        .cloned()
        .collect()
}

/// Shape tokens of one canonical skeleton (T-RUST-19AI measure):
/// lowercase ASCII alphanumeric runs (`if_statement`, `block`,
/// `x_gt_0`), sorted for multiset comparison. Only spelling is
/// normalized (case is an extractor convention, never a shape
/// difference); no repo, folder, package or symbol name plays any
/// role — the tokens ARE the shape.
fn shape_tokens(skel: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in skel.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.sort();
    out
}

/// Shape similarity between two canonical skeletons (T-RUST-19AI):
/// Sørensen–Dice over the token multisets (0.0 disjoint, 1.0 same
/// bag), rounded to 3 decimals. Deterministic, symmetric, general to
/// the language: a one-row change in a typical body reads high, a
/// rewrite with other code reads low (known limit, kept, not fixed).
fn shape_similarity(a: &str, b: &str) -> f64 {
    let ta = shape_tokens(a);
    let tb = shape_tokens(b);
    if ta.is_empty() && tb.is_empty() {
        return 1.0;
    }
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let (mut i, mut j, mut shared) = (0usize, 0usize, 0usize);
    while i < ta.len() && j < tb.len() {
        match ta[i].cmp(&tb[j]) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => {
                shared += 1;
                i += 1;
                j += 1;
            }
        }
    }
    let raw = 2.0 * shared as f64 / (ta.len() + tb.len()) as f64;
    (raw * 1000.0).round() / 1000.0
}

/// One shape row cut for display: at most 120 chars, so a deep nest
/// never floods the line. Deterministic by construction.
fn short_row(row: &str) -> String {
    const MAX: usize = 120;
    if row.chars().count() <= MAX {
        return row.to_owned();
    }
    let cut: String = row.chars().take(MAX).collect();
    format!("{cut}…")
}

/// Differences between two variants (T-RUST-19AI): canonical rows in
/// one and missing in the other (multiset), then call names in one
/// and missing in the other — each with its own `file:line`, rows
/// first, sorted, at most 5. What names a condition, a constant, a
/// branch or a call is the row (or call) text itself.
fn pair_diffs(
    canon_a: &str,
    canon_b: &str,
    calls_a: &BTreeSet<String>,
    calls_b: &BTreeSet<String>,
    loc_a: &str,
    loc_b: &str,
) -> Vec<String> {
    let mut counts: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for r in canon_a.split('|') {
        counts.entry(r).or_default().0 += 1;
    }
    for r in canon_b.split('|') {
        counts.entry(r).or_default().1 += 1;
    }
    let mut rows: Vec<String> = Vec::new();
    for (row, (na, nb)) in &counts {
        for _ in *nb..*na {
            rows.push(format!("solo en {loc_a}: {}", short_row(row)));
        }
        for _ in *na..*nb {
            rows.push(format!("solo en {loc_b}: {}", short_row(row)));
        }
    }
    rows.sort();
    let mut calls: Vec<String> = Vec::new();
    for c in calls_a.difference(calls_b) {
        calls.push(format!("solo en {loc_a}: llamada a '{c}'"));
    }
    for c in calls_b.difference(calls_a) {
        calls.push(format!("solo en {loc_b}: llamada a '{c}'"));
    }
    calls.sort();
    rows.into_iter()
        .chain(calls)
        .take(5)
        .collect()
}

/// The closest pair among variant views
/// (`(canonical skeleton, loc, call names)`): maximum similarity,
/// ties broken by place so the winner is deterministic. Places come
/// out ordered (`a <= b`). `None` with fewer than two views.
fn best_pair(
    views: &[(String, String, BTreeSet<String>)],
) -> Option<(f64, String, String, Vec<String>)> {
    let mut best: Option<(f64, String, String)> = None;
    let mut best_diffs: Vec<String> = Vec::new();
    for (i, (ca, la, na)) in views.iter().enumerate() {
        for (cb, lb, nb) in &views[i + 1..] {
            let s = shape_similarity(ca, cb);
            let (a, b) = if la <= lb {
                (la.clone(), lb.clone())
            } else {
                (lb.clone(), la.clone())
            };
            let better = match &best {
                None => true,
                Some((bs, ba, bb)) => {
                    s > *bs || (s == *bs && (&a, &b) < (ba, bb))
                }
            };
            if better {
                let (fa, fb, cxa, cxb) = if la <= lb {
                    (la.as_str(), lb.as_str(), na, nb)
                } else {
                    (lb.as_str(), la.as_str(), nb, na)
                };
                best_diffs = pair_diffs(ca, cb, cxa, cxb, fa, fb);
                best = Some((s, a, b));
            }
        }
    }
    best.map(|(s, a, b)| (s, a, b, best_diffs))
}

/// Same-named methods of different owner types, compared with the
/// same shape similarity and reported apart (T-RUST-19AI, `copias
/// entre tipos`): one entry per name holding its closest cross-owner
/// pair, only when that pair reaches [`CROSS_TYPE_MIN_SIMILARITY`].
/// Entry filters mirror `analyze` (tests, nesting, exports,
/// conventions, single-word names); free functions never enter (this
/// is between types), `impl Trait` methods never enter, and
/// platform-conditioned copies never enter. Candidate pairs span
/// owners AND files (same-file siblings are not copies). Never
/// `divergent`: this list only grows beside the groups. Sorted by
/// similarity, highest first, ties by name — deterministic.
pub fn cross_type_copies(entries: &[HomonymEntry]) -> Vec<CrossTypeCopy> {
    let mut by_name: BTreeMap<&str, Vec<&HomonymEntry>> = BTreeMap::new();
    for e in entries {
        if e.trait_impl {
            continue;
        }
        if e.owner.is_empty() {
            continue;
        }
        if e.skeleton.is_empty() {
            continue;
        }
        if is_test_file(&e.file) {
            continue;
        }
        if !e.top_level {
            continue;
        }
        if e.default_export {
            continue;
        }
        if !e.exported && is_local_component(&e.name) {
            continue;
        }
        if is_single_lowercase_word(&e.name) {
            continue;
        }
        if is_convention_file(&e.file) {
            continue;
        }
        if is_framework_convention(e) {
            continue;
        }
        if !platform_key(e).is_empty() {
            continue;
        }
        by_name.entry(e.name.as_str()).or_default().push(e);
    }
    let mut out = Vec::new();
    for (name, defs) in by_name {
        let mut ordered: Vec<&HomonymEntry> = defs;
        ordered.sort_by(|a, b| {
            a.file
                .cmp(&b.file)
                .then_with(|| a.line.cmp(&b.line))
                .then_with(|| a.owner.cmp(&b.owner))
        });
        let canons: Vec<String> =
            ordered.iter().map(|e| canonical_skeleton(&e.skeleton)).collect();
        let mut best: Option<(f64, usize, usize)> = None;
        for i in 0..ordered.len() {
            for j in i + 1..ordered.len() {
                if ordered[i].owner == ordered[j].owner {
                    continue;
                }
                if ordered[i].file == ordered[j].file {
                    continue;
                }
                let s = shape_similarity(&canons[i], &canons[j]);
                let better = match best {
                    None => true,
                    Some((bs, bi, bj)) => {
                        let (la, lb) = (
                            format!("{}:{}", ordered[i].file, ordered[i].line),
                            format!("{}:{}", ordered[j].file, ordered[j].line),
                        );
                        let (oa, ob) = (
                            format!("{}:{}", ordered[bi].file, ordered[bi].line),
                            format!("{}:{}", ordered[bj].file, ordered[bj].line),
                        );
                        s > bs || (s == bs && (la, lb) < (oa, ob))
                    }
                };
                if better {
                    best = Some((s, i, j));
                }
            }
        }
        if let Some((s, i, j)) = best {
            if s >= CROSS_TYPE_MIN_SIMILARITY {
                let (a, b) = (ordered[i], ordered[j]);
                let (la, lb) = (
                    format!("{}:{}", a.file, a.line),
                    format!("{}:{}", b.file, b.line),
                );
                let diffs = pair_diffs(
                    &canons[i],
                    &canons[j],
                    &call_names(a),
                    &call_names(b),
                    &la,
                    &lb,
                );
                out.push(CrossTypeCopy {
                    name: name.to_owned(),
                    owner_a: a.owner.clone(),
                    owner_b: b.owner.clone(),
                    similarity: s,
                    a: HomonymSymbol {
                        name: a.name.clone(),
                        file: a.file.clone(),
                        line: a.line,
                    },
                    b: HomonymSymbol {
                        name: b.name.clone(),
                        file: b.file.clone(),
                        line: b.line,
                    },
                    diffs,
                });
            }
        }
    }
    out.sort_by(|a, b| {
        b.similarity
            .partial_cmp(&a.similarity)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

/// Whether a copy reaches the shared name through another layer
/// (rule 7, T-RUST-18Y retorno 1 + T-RUST-19T): its body references
/// the name as a module member (`member_calls`: `svc.f()`,
/// `m["f"]` — the call edge the graph resolves by name), through a
/// written Rust path (`qualified_calls`: `crate::m::f`, `super::f`,
/// `self::f`, `Tipo::f` — resolved to a `::` path, so never a bare
/// self-reference), or its file imports THAT symbol (`file_refs`:
/// `import { f }`, `import { f as g }`, `mod.f` at module scope —
/// what the graph files under `module_refs`). A bare in-body
/// reference (`calls`: recursion, `every(f)`) is the copy calling
/// itself, never delegation; a file importing the module for
/// another name leaves that other name, so it never fires either.
/// Bare names on both sides (the graph's by-name pass):
/// `this.f` on a local receiver and a module-scope stray use of the
/// name (top-level call, annotation, re-export) can still
/// over-fire — same documented approximation as before.
fn reaches_shared(e: &HomonymEntry, name: &str) -> bool {
    e.member_calls.iter().any(|c| c == name)
        || e.qualified_calls.iter().any(|c| c == name)
        || e.file_refs.iter().any(|r| r == name)
}

/// Whether the variant pair (`a`, `b`: fingerprints) is delegated:
/// a copy of one side reaches the shared name while a copy of the
/// other side lives in another file. The target must be another
/// variant in another file: a recursive copy whose only out-of-file
/// company shares its own body is not a layer calling another, it
/// is the same code twice. Same-file pairs never count (overloads
/// in one file are not divergence evidence).
fn pair_delegated(
    name: &str,
    defs: &[&HomonymEntry],
    fp_of: &BTreeMap<(String, u32), String>,
    a: &str,
    b: &str,
) -> bool {
    let reaches = |fp: &str, other: &str| {
        defs.iter().any(|e| {
            fp_of.get(&(e.file.clone(), e.line)) == Some(&fp.to_owned())
                && reaches_shared(e, name)
                && defs.iter().any(|o| {
                    o.file != e.file
                        && fp_of.get(&(o.file.clone(), o.line)) == Some(&other.to_owned())
                })
        })
    };
    reaches(a, b) || reaches(b, a)
}

/// Whether any cross-file pair of distinct variants has no
/// delegation edge between its sides (rule 7 exime por par, no por
/// grupo: one delegated pair does not silence the rest).
fn has_undelegated_pair(
    name: &str,
    defs: &[&HomonymEntry],
    fp_of: &BTreeMap<(String, u32), String>,
    order: &[String],
) -> bool {
    for (i, a) in order.iter().enumerate() {
        for b in &order[i + 1..] {
            let spans_files = defs.iter().any(|e| {
                fp_of.get(&(e.file.clone(), e.line)) == Some(a)
                    && defs.iter().any(|o| {
                        o.file != e.file && fp_of.get(&(o.file.clone(), o.line)) == Some(b)
                    })
            });
            if spans_files && !pair_delegated(name, defs, fp_of, a, b) {
                return true;
            }
        }
    }
    false
}

/// Rule 8 (T-RUST-19P): short adapters of one shared third function
/// are not divergence. Threshold: every copy fits in
/// `ADAPTER_MAX_STATEMENTS` statements (framework glue is thin;
/// on coarse factory shapes the cap reads 1 and never bites — the
/// control-shape and call guards below still constrain).
pub const ADAPTER_MAX_STATEMENTS: usize = 25;

/// Rule 10 (T-RUST-19AH, Go in T-RUST-19AN): variants under mutually
/// exclusive platform conditions are not divergence — they show as `por
/// plataforma`. Every copy must carry a platform condition, and every
/// pair of copies in different variants must be mutually exclusive.
/// Conditions are language-general, never repo/folder/package names:
/// Rust and Go `cfg`-style predicates over the platform dimensions
/// (`unix` / `windows`, `target_os`, `target_family`, `target_arch`,
/// with `not`/`any`/`all` nesting) and Python platform-query APIs
/// (`sys.platform`, `os.name`, `platform.system`). Two free functions
/// with different ordinary guards carry no condition and stay
/// divergent (lock d). Returns the display label (`unix/windows`,
/// `os:linux/os:windows`, `sys.platform`), or `None`.
fn platform_of(
    defs: &[&HomonymEntry],
    fp_of: &BTreeMap<(String, u32), String>,
) -> Option<String> {
    let mut key_of: BTreeMap<(String, u32), PlatformKey> = BTreeMap::new();
    for e in defs {
        let k = platform_key(e);
        if k.is_empty() {
            return None;
        }
        key_of.insert((e.file.clone(), e.line), k);
    }
    let copies: Vec<(&&HomonymEntry, &PlatformKey)> = defs
        .iter()
        .map(|e| (e, &key_of[&(e.file.clone(), e.line)]))
        .collect();
    let all_python = copies.iter().all(|(_, k)| matches!(k, PlatformKey::Python(_)));
    if all_python {
        // Los esqueletos borran los literales comparados: dos copias
        // condicionadas a la API de plataforma con cuerpos distintos
        // son variantes por plataforma.
        let mut labels: BTreeSet<String> = BTreeSet::new();
        for (_, k) in &copies {
            labels.insert(k.display());
        }
        return Some(labels.into_iter().collect::<Vec<_>>().join("/"));
    }
    let all_rust = copies.iter().all(|(_, k)| matches!(k, PlatformKey::Rust { .. }));
    if !all_rust {
        // Esquemas mezclados (un `cfg` contra un `sys.platform`) no
        // prueban exclusión.
        return None;
    }
    for (i, (a, ka)) in copies.iter().enumerate() {
        for (b, kb) in &copies[i + 1..] {
            let fa = &fp_of[&(a.file.clone(), a.line)];
            let fb = &fp_of[&(b.file.clone(), b.line)];
            if fa == fb {
                continue;
            }
            if !platform_exclusive(ka, kb) {
                return None;
            }
        }
    }
    let mut labels: BTreeSet<String> = BTreeSet::new();
    for (_, k) in &copies {
        labels.insert(k.display());
    }
    if labels.len() < 2 {
        return None;
    }
    Some(labels.into_iter().collect::<Vec<_>>().join("/"))
}

/// One copy's platform condition: Rust and Go `cfg`-style evidence
/// (positive and negated canonical tokens) or Python platform-API
/// evidence (the matched query APIs). Anything else carries nothing.
#[derive(Clone, Debug, PartialEq)]
enum PlatformKey {
    Rust {
        pos: BTreeSet<String>,
        neg: BTreeSet<String>,
    },
    Python(Vec<String>),
}

impl PlatformKey {
    fn is_empty(&self) -> bool {
        match self {
            PlatformKey::Rust { pos, neg } => pos.is_empty() && neg.is_empty(),
            PlatformKey::Python(apis) => apis.is_empty(),
        }
    }

    fn display(&self) -> String {
        match self {
            PlatformKey::Rust { pos, neg } => {
                let mut parts: Vec<String> = pos.iter().cloned().collect();
                parts.extend(neg.iter().map(|t| format!("not:{t}")));
                parts.join("+")
            }
            PlatformKey::Python(apis) => apis.join("+"),
        }
    }
}

/// The platform condition on one copy (rule 10): Rust reads `cfgs`,
/// Go reads the same `cfgs` (T-RUST-19AN: the extractor translates
/// the `_goos`/`_goarch` filename suffix and the `//go:build` /
/// `// +build` constraints into `target_os` / `target_arch` /
/// `unix` predicates, so both languages share the token scheme),
/// Python reads platform-query API use in the body. Other languages
/// carry no signal and never count as conditioned.
fn platform_key(e: &HomonymEntry) -> PlatformKey {
    let lower = e.file.to_ascii_lowercase();
    if lower.ends_with(".rs") || lower.ends_with(".go") {
        let mut pos = BTreeSet::new();
        let mut neg = BTreeSet::new();
        for pred in &e.cfgs {
            let (p, n) = cfg_atoms(pred, false);
            pos.extend(p);
            neg.extend(n);
        }
        return PlatformKey::Rust { pos, neg };
    }
    if lower.ends_with(".py") || lower.ends_with(".pyi") {
        return PlatformKey::Python(python_platform_apis(e));
    }
    PlatformKey::Python(Vec::new())
}

/// Whether two conditioned copies are mutually exclusive (rule 10).
/// Rust compares `cfg` tokens; Python, whose skeletons erase the
/// compared literals, treats two platform-conditioned copies with
/// different bodies as exclusive variants. Mixed schemes (a Rust
/// `cfg` against a Python `sys.platform`) never prove exclusivity.
fn platform_exclusive(a: &PlatformKey, b: &PlatformKey) -> bool {
    match (a, b) {
        (
            PlatformKey::Rust { pos: pa, neg: na },
            PlatformKey::Rust { pos: pb, neg: nb },
        ) => {
            if pa.intersection(nb).next().is_some() || pb.intersection(na).next().is_some() {
                return true;
            }
            // Un mundo positivo compartido (`windows` en ambos) deja
            // convivir a las copias: no hay exclusión.
            if pa.intersection(pb).next().is_some() {
                return false;
            }
            pa.iter().any(|t| pb.iter().any(|u| plat_incompatible(t, u)))
        }
        (PlatformKey::Python(_), PlatformKey::Python(_)) => true,
        _ => false,
    }
}

/// The Python platform-query APIs one copy uses (rule 10): the
/// language's own introspection surface (`sys.platform`, `os.name`,
/// `platform.system`), read off the body's bare and member calls. No
/// repo, folder or package name plays any role.
fn python_platform_apis(e: &HomonymEntry) -> Vec<String> {
    let mut out = Vec::new();
    let has = |n: &str| e.calls.iter().any(|c| c == n);
    let has_member = |n: &str| e.member_calls.iter().any(|c| c == n);
    if has("sys") && has_member("platform") {
        out.push("sys.platform".to_owned());
    }
    if has("os") && has_member("name") {
        out.push("os.name".to_owned());
    }
    if has("platform") && has_member("system") {
        out.push("platform.system".to_owned());
    }
    out
}

/// The positive and negated canonical platform tokens of one `cfg`
/// predicate (rule 10): `unix`/`windows` bare, `target_os = "…"`,
/// `target_family = "…"` and `target_arch = "…"` with quotes stripped,
/// through `not`/`any`/`all` nesting. Every other key (`feature`,
/// `test`, `go1.21`, `cgo`, …) is not platform evidence and drops out.
fn cfg_atoms(pred: &str, neg: bool) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut pos = BTreeSet::new();
    let mut negated = BTreeSet::new();
    let mut put = |tok: String, n: bool| {
        if n {
            negated.insert(tok);
        } else {
            pos.insert(tok);
        }
    };
    let t = pred.trim();
    for (head, rest) in [("any(", "any"), ("all(", "all"), ("not(", "not")] {
        if t.starts_with(head) && t.ends_with(')') {
            let inner = &t[head.len()..t.len() - 1];
            if rest == "not" {
                let (p, n) = cfg_atoms(inner, !neg);
                pos.extend(p);
                negated.extend(n);
            } else {
                for part in split_top_level(inner) {
                    let (p, n) = cfg_atoms(part, neg);
                    pos.extend(p);
                    negated.extend(n);
                }
            }
            return (pos, negated);
        }
    }
    if let Some((k, v)) = t.split_once('=') {
        let key = k.trim();
        let val = v.trim().trim_matches('"').trim().to_owned();
        if val.is_empty() {
            return (pos, negated);
        }
        match key {
            "target_os" => put(format!("os:{val}"), neg),
            "target_family" => put(format!("fam:{val}"), neg),
            "target_arch" => put(format!("arch:{val}"), neg),
            _ => {}
        }
        return (pos, negated);
    }
    match t {
        "unix" => put("unix".to_owned(), neg),
        "windows" => put("windows".to_owned(), neg),
        _ => {}
    }
    (pos, negated)
}

/// Whether two canonical platform tokens cannot hold together (rule
/// 10): same dimension with different values (`unix` vs `windows`,
/// `os:linux` vs `os:windows`), or the cross pairs rustc itself
/// guarantees (`unix` vs `os:windows`, `windows` vs `os:linux`,
/// `windows` vs `fam:unix`, `os:windows` vs `fam:unix`, and their
/// mirrors). Anything unprovable stays compatible — a missed platform
/// mark, never a hidden clone.
fn plat_incompatible(t: &str, u: &str) -> bool {
    if t == u {
        return false;
    }
    let (dt, _) = plat_dim(t);
    let (du, _) = plat_dim(u);
    if dt == du {
        return true;
    }
    plat_cross(t, u) || plat_cross(u, t)
}

/// The dimension of a canonical platform token: `os:…` → OS,
/// `fam:…` → family, `arch:…` → architecture, bare (`unix` /
/// `windows`) → its own lane. Same dimension with different values
/// never holds together; `arch` never excludes another dimension (a
/// `linux/amd64` file still excludes a `windows` one through `os`).
fn plat_dim(tok: &str) -> (&str, &str) {
    if let Some(v) = tok.strip_prefix("os:") {
        ("os", v)
    } else if let Some(v) = tok.strip_prefix("fam:") {
        ("fam", v)
    } else if let Some(v) = tok.strip_prefix("arch:") {
        ("arch", v)
    } else {
        ("plat", tok)
    }
}

/// One direction of the cross-dimension pairs (`unix` excludes the
/// Windows OS and family; `windows` excludes anything non-Windows).
fn plat_cross(t: &str, u: &str) -> bool {
    match t {
        "unix" => u == "windows" || u == "os:windows" || u == "fam:windows",
        "windows" => {
            u == "unix"
                || u.starts_with("os:") && u != "os:windows"
                || u.starts_with("fam:") && u != "fam:windows"
        }
        _ => {
            if let Some(v) = t.strip_prefix("os:") {
                if v == "windows" {
                    return u == "unix" || u == "fam:unix";
                }
                return u == "windows" || u == "fam:windows";
            }
            if let Some(v) = t.strip_prefix("fam:") {
                if v == "windows" {
                    return u == "windows" || u == "os:windows";
                }
                return u == "windows" || u == "os:windows";
            }
            false
        }
    }
}
/// Whether a skeleton node name carries substantive control flow
/// (`if`/`throw`/loops — never `return`: emitting the answer IS the
/// framework glue of an adapter, `res.status(...); return` vs
/// `return c.json(...)`, so returns are deaf by design). Tokens are
/// whole node names (never substrings: `formattedValue` and
/// `qualified_identifier` carry no `for`/`if`); a token counts when
/// it starts with a hint and either holds an underscore
/// (`if_statement`, `for_in_statement`) or is a bare keyword
/// (`If`, `while`, …). Covers tree rows, Rust rows and Python
/// elements in one pass, nested shapes included.
fn is_control_token(token: &str) -> bool {
    const HINTS: &[&str] = &[
        "if", "throw", "raise", "try", "except", "catch", "finally", "for", "while", "loop",
        "switch", "match", "break", "continue",
    ];
    const BARE: &[&str] = &[
        "if", "throw", "raise", "try", "except", "catch", "finally", "for", "while", "loop",
        "switch", "match", "break", "continue",
    ];
    HINTS
        .iter()
        .any(|h| token.starts_with(h) && (token.contains('_') || BARE.contains(&token)))
}

/// The control-flow signature of one copy: the sorted multiset of
/// control tokens in its WHOLE skeleton (nested shapes included —
/// factories carry the branch inside the returned arrow). Rule 8
/// requires it identical across copies: a variant with an extra
/// validation of its own (another `if`, a `throw`) changes the
/// signature, so the group stays divergent. `return` is deaf on
/// purpose (see `is_control_token`).
fn control_key(skeleton: &str) -> Vec<String> {
    let mut key = Vec::new();
    let mut token = String::new();
    let mut flush = |token: &mut String| {
        if !token.is_empty() {
            let t = token.to_lowercase();
            if is_control_token(&t) {
                key.push(t);
            }
            token.clear();
        }
    };
    for ch in skeleton.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            token.push(ch);
        } else {
            flush(&mut token);
        }
    }
    flush(&mut token);
    key.sort();
    key
}

/// The guard signature of one copy (T-RUST-19P retorno 1): the
/// sorted multiset of branch predicates in its WHOLE skeleton,
/// nested shapes included — `if(PRED)` for every `if_statement` /
/// `if_expression` (with an `else` mark when it carries an
/// alternative) and `cond(PRED)` for every ternary. The consequence
/// is dropped on purpose: `return`/`await` wrapping is glue (the
/// ticket's `res.status(…).json(…); return` vs
/// `return c.json(…)`), but a guard of its own (`if (!seconds)`
/// vs `if (seconds === null || …)`) changes the predicates, so the
/// group stays divergent. Rust/Python rows carry bare kinds
/// (`If`, no predicate), which this cannot see — there the
/// control multiset above still constrains.
fn guard_key(skeleton: &str) -> Vec<String> {
    let mut key = Vec::new();
    for row in skeleton.split('|') {
        collect_guards(row.trim(), &mut key);
    }
    key.sort();
    key
}

/// Walk one shape node recording its branch predicates: the first
/// child of every `if`/`conditional` node, consequence and
/// alternative dropped.
fn collect_guards(node: &str, out: &mut Vec<String>) {
    let Some(paren) = node.find('(') else { return };
    if !node.ends_with(')') {
        return;
    }
    let root = &node[..paren];
    let kids = split_top_level(&node[paren + 1..node.len() - 1]);
    if (root == "if_statement" || root == "if_expression") && !kids.is_empty() {
        let mut mark = format!("if({})", kids[0].trim());
        if kids.len() > 2 {
            mark.push_str("else");
        }
        out.push(mark);
    } else if root == "conditional_expression" && !kids.is_empty() {
        out.push(format!("cond({})", kids[0].trim()));
    }
    for k in kids {
        collect_guards(k.trim(), out);
    }
}

/// The names one copy calls anywhere in its own range, nested
/// closures included (`subtree_calls`/`subtree_member_calls`):
/// factories return an arrow and the shared call lives inside it,
/// so the innermost-only `calls` (rule 7's) would see nothing.
fn body_refs(e: &HomonymEntry) -> BTreeSet<String> {
    e.subtree_calls
        .iter()
        .chain(e.subtree_member_calls.iter())
        .cloned()
        .collect()
}

/// Whether a bare name of one copy is linked to a project-external
/// binding it can only be glue through: imported from a BARE
/// specifier (`express`, `@modelcontextprotocol/server` — the
/// framework, the platform, or the adapted package itself) rather
/// than defined or relatively imported. Types in signatures
/// (`Request`, `FastifyReply`: bare-spec `import type`) land here
/// on purpose: annotations are not calls.
fn is_external_name(e: &HomonymEntry, name: &str) -> bool {
    match e.import_specs.get(name) {
        Some(spec) => !is_relative_spec(spec),
        None => true,
    }
}

/// A relative specifier (`./x`, `../x`) names a project file.
/// Anything else (bare packages, empty = params/locals/globals)
/// never marks a project call by itself.
fn is_relative_spec(spec: &str) -> bool {
    spec == "." || spec == ".." || spec.starts_with("./") || spec.starts_with("../")
}

/// Whether a bare call of one copy reaches another PROJECT function
/// (rule 8): relatively imported (`import { h } from "./h"`) or
/// defined in the same file (`file_defs`). Params, locals, globals
/// and bare-spec imports (framework types, the adapted package)
/// count as glue.
fn is_project_call(e: &HomonymEntry, name: &str) -> bool {
    e.file_defs.iter().any(|d| d == name)
        || (!is_external_name(e, name) && e.file_refs.iter().any(|r| r == name))
}

/// Whether the candidate adapted function resolves to a
/// definition of its own in the repo, in one copy (T-RUST-19P
/// retorno 1): defined in the same file (`file_defs`) or imported
/// through a RELATIVE specifier (`import { f } from "./f"`).
/// Bare-spec imports (`express`, `@modelcontextprotocol/server`,
/// `node:fs`) name a package or the runtime — never a repo
/// definition — and member-only uses (`Math.floor`, `srv.f()`)
/// bind nothing of their own, so they never pose as `X`. Every
/// copy must resolve it: one copy reaching a native while the
/// others reach a helper is still divergence.
fn is_repo_defined(e: &HomonymEntry, cand: &str) -> bool {
    e.file_defs.iter().any(|d| d == cand)
        || e.import_specs.get(cand).is_some_and(|s| is_relative_spec(s))
}

/// Whether the candidate can be the adapted function at all:
/// lowercase-led (a shared `Options` type or `new HttpError()` in
/// every copy is not an adapted function — functions go lowercase
/// in TS/Rust/Python by convention).
fn is_function_like(cand: &str) -> bool {
    cand.chars().next().is_none_or(|c| !c.is_ascii_uppercase())
}

/// The shared third function a divergent group adapts (rule 8), or
/// `None`. Every copy must be short, call one common third function
/// `X` (never the group) in its subtree, resolve `X` to a repo-owned
/// definition in every copy (same-file def or relative import —
/// natives, globals and package/runtime imports never qualify),
/// call no other project function in bare form, and share the same
/// control shape AND the same guards — so an extra validation of
/// its own, or a guard of its own, keeps the group divergent.
/// Deterministic: names more copies call bare first, then by name.
fn adapter_target(name: &str, defs: &[&HomonymEntry]) -> Option<String> {
    if defs
        .iter()
        .any(|e| crate::duplicates::statement_count(&e.skeleton) > ADAPTER_MAX_STATEMENTS)
    {
        return None;
    }
    let first = defs.first()?;
    let first_key = control_key(&first.skeleton);
    let first_guards = guard_key(&first.skeleton);
    if defs.iter().any(|e| {
        control_key(&e.skeleton) != first_key || guard_key(&e.skeleton) != first_guards
    }) {
        return None;
    }
    let mut common: Option<BTreeSet<String>> = None;
    for e in defs {
        let mut refs = body_refs(e);
        refs.remove(name);
        common = Some(match common {
            None => refs,
            Some(c) => c.intersection(&refs).cloned().collect(),
        });
    }
    let common = common.unwrap_or_default();
    let mut cands: Vec<&String> = common
        .iter()
        .filter(|c| is_function_like(c))
        .filter(|c| defs.iter().all(|e| is_repo_defined(e, c)))
        .collect();
    cands.sort_by(|a, b| {
        let score =
            |c: &String| defs.iter().filter(|e| e.subtree_calls.iter().any(|x| x == c)).count();
        score(b).cmp(&score(a)).then_with(|| a.cmp(b))
    });
    for cand in cands {
        if defs.iter().all(|e| {
            e.subtree_calls
                .iter()
                .all(|c| c == cand || c == name || !is_project_call(e, c))
        }) {
            return Some((*cand).clone());
        }
    }
    None
}

/// Rule 0: test files by NAME — `*.test.*`, `*.spec.*`
/// or any `__tests__/` segment — never enter, whatever the
/// configured test dirs say.
fn is_test_file(file: &str) -> bool {
    if file.split('/').any(|seg| seg == "__tests__") {
        return true;
    }
    let base = file.rsplit('/').next().unwrap_or(file);
    base.contains(".test.") || base.contains(".spec.")
}

/// Rule 4 (M-482): a LOCAL non-exported component with a PascalCase
/// name (`Field`, `SectionCard`) nobody can import is not a confusable
/// homonym. Exported PascalCase still counts (an exported `Page`
/// outside convention files homonymizes); lowercase locals
/// (`isRecord`, `formatBytes`) count too.
fn is_local_component(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

/// Rule 5 (M-482): single lowercase-word names (`list`, `create`,
/// `remove`, `update`, `get`, `disconnect`) dominate the top and say
/// nothing — one all-lowercase-alpha token never enters, exported or
/// not. Anything else (`GET`, `save_record`, `isRecord`, camelCase,
/// digits) survives this letter test.
fn is_single_lowercase_word(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase())
}

/// Rule 2 (M-474): framework-convention FILES — the framework calls
/// them by place, so same-name copies across them are the convention
/// working, not a clone. The stem (base without extension) decides:
/// `page`, `layout`, `loading`, `not-found`, `error`, `route`,
/// `opengraph-image`, `twitter-image`, any extension.
fn is_convention_file(file: &str) -> bool {
    let base = file.rsplit('/').next().unwrap_or(file);
    let stem = base.split('.').next().unwrap_or(base);
    matches!(
        stem,
        "page" | "layout" | "loading" | "not-found" | "error" | "route" | "opengraph-image"
            | "twitter-image"
    )
}

/// Rule 2 (M-450, kept): framework-convention NAMES the file rule does
/// not cover — the framework calls them by name and place, so same-name
/// copies across files are the convention working, not a clone to
/// report. The old verb-in-`route.ts` branch died as subsumed by the
/// file rule above. The `default` literal stays as belt and braces (no
/// extractor names a symbol `default`).
fn is_framework_convention(entry: &HomonymEntry) -> bool {
    let name = entry.name.as_str();
    if matches!(
        name,
        "generateMetadata" | "generateStaticParams" | "loader" | "action" | "clientLoader"
            | "default"
    ) {
        return true;
    }
    false
}

/// Rule 6: the same body in another form hashes alike.
/// `function f(x){return e}` and `const f = (x) => e` carry the
/// same body down different tree paths: behind `return` the shape
/// is one row (`return_statement(call_expression(…))`); behind an
/// expression-bodied arrow the extractor rows are the expression's
/// own parts (`member_expression(…)|arguments(…)`), rendered one
/// level shallower — same leaves, one extra level of detail.
/// Canonicalization re-roots both at the expression: a lone
/// `return_statement(`/`return_expression(` row maps to `≡` plus
/// its inner parts truncated to depth 1, and an all-expression row
/// set maps to `≡` plus its rows truncated the same way, so both
/// forms land on one key. Block bodies (any `*_statement`,
/// `*_declaration` or `*_block` row) and `Module(…)` rows (Python)
/// travel untouched: their form is already explicit, and Python
/// `lambda`-vs-`def` stays out of scope. The `≡` mark cannot
/// collide with a raw skeleton; the trivial 1-statement rule keeps
/// reading the ORIGINAL skeleton, so merging never changes what
/// counts as trivial.
fn canonical_skeleton(skeleton: &str) -> String {
    if skeleton.starts_with("Module(") {
        return skeleton.to_owned();
    }
    let rows: Vec<&str> = skeleton.split('|').collect();
    if rows.len() == 1 {
        if let Some(inner) = strip_return_row(rows[0]) {
            // `return <expr>`: se comparan los HIJOS de la expresión
            // (las filas que la flecha emite fragmentadas), no la
            // expresión entera.
            if let Some(children) = child_parts(inner) {
                let key: Vec<String> =
                    children.iter().map(|p| truncate_depth1(p)).collect();
                return format!("≡{}", key.join(","));
            }
            return skeleton.to_owned();
        }
    }
    if rows.iter().all(|r| is_expression_part(r)) {
        let key: Vec<String> = rows.iter().map(|r| truncate_depth1(r)).collect();
        return format!("≡{}", key.join(","));
    }
    skeleton.to_owned()
}

/// `return_statement(<inner>)` / `return_expression(<inner>)` →
/// `<inner>`, else `None`. Bare `return;` has no parens and never
/// matches.
fn strip_return_row(row: &str) -> Option<&str> {
    for prefix in ["return_statement(", "return_expression("] {
        if let Some(rest) = row.strip_prefix(prefix) {
            if rest.ends_with(')') {
                return Some(&rest[..rest.len() - 1]);
            }
        }
    }
    None
}

/// Los hijos de una expresión con forma `root(p1, p2, …)`: las
/// partes que la flecha emite como filas. Una hoja (sin paréntesis)
/// se compara consigo misma; lo malformado no canoniza.
fn child_parts(expr: &str) -> Option<Vec<&str>> {
    let Some(paren) = expr.find('(') else {
        return Some(vec![expr]);
    };
    if !expr.ends_with(')') {
        return None;
    }
    Some(split_top_level(&expr[paren + 1..expr.len() - 1]))
}

/// A row holding an expression part rather than a statement: its
/// root names no statement, declaration or block.
fn is_expression_part(row: &str) -> bool {
    let root = row_root(row);
    !(root.ends_with("_statement")
        || root.ends_with("_declaration")
        || root.ends_with("_block"))
}

/// The root kind of one shape row (`call_expression(…)` → `call_expression`).
fn row_root(row: &str) -> &str {
    match row.find('(') {
        Some(i) => &row[..i],
        None => row,
    }
}

/// One shape node truncated to depth 1: root plus its immediate
/// children's roots (`arguments(regex(…),string(…))` →
/// `arguments(regex,string)`). Leaves travel as they are.
fn truncate_depth1(node: &str) -> String {
    let Some(paren) = node.find('(') else {
        return node.to_owned();
    };
    if !node.ends_with(')') {
        return node.to_owned();
    }
    let inner = &node[paren + 1..node.len() - 1];
    let kinds: Vec<&str> = split_top_level(inner).iter().map(|p| row_root(p)).collect();
    format!("{}({})", &node[..paren], kinds.join(","))
}

/// Top-level comma split honoring `()`/`[]`/`{}` and quotes (shape
/// rows carry no text, but robustness is free).
fn split_top_level(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth: i32 = 0;
    let mut quote: Option<char> = None;
    let mut start = 0;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
        } else if c == '(' || c == '[' || c == '{' {
            depth += 1;
        } else if c == ')' || c == ']' || c == '}' {
            depth -= 1;
        } else if c == ',' && depth == 0 {
            out.push(s[start..i].trim());
            start = i + 1;
        }
        i += 1;
    }
    out.push(s[start..].trim());
    out
}

/// The groups that TOUCH `files` (same contract as
/// `duplicates::for_files`): every group with at least one copy in
/// `files`, with ALL its places kept — no cap.
pub fn homonyms_of_target(groups: &[HomonymGroup], files: &BTreeSet<String>) -> Vec<HomonymGroup> {
    groups
        .iter()
        .filter(|g| {
            g.variants
                .iter()
                .flat_map(|v| &v.symbols)
                .any(|s| files.contains(&s.file))
        })
        .cloned()
        .collect()
}
