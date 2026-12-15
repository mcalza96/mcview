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
//! After grouping, the 18N rules still hold: one file only is not a
//! homonym; no/empty skeleton is not comparable; a single variant
//! with every copy exactly 1 statement is trivial — but a DIVERGED
//! 1-statement group always shows.
//!
//! Fingerprints reuse `duplicates::blake2b_hex` with the oracle's `h[:8]`
//! convention; statement counts reuse `duplicates::statement_count`.

use serde::{Deserialize, Serialize};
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

/// One homonym: a function name defined in 2+ files, its copies
/// grouped by body shape. `divergent` marks more than one variant.
/// `adapter_of` (T-RUST-19P rule 8): when the group stopped being
/// divergent because every copy adapts one shared third function,
/// that function's name travels here (`adaptadores de X`); `None`
/// otherwise. It serializes only when present, so groups without
/// adapters read exactly as before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomonymGroup {
    pub name: String,
    pub files: Vec<String>,
    pub variants: Vec<HomonymVariant>,
    pub divergent: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adapter_of: Option<String>,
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
pub fn analyze(entries: &[HomonymEntry]) -> Vec<HomonymGroup> {
    let mut by_name: BTreeMap<&str, Vec<&HomonymEntry>> = BTreeMap::new();
    for e in entries {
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
        by_name.entry(e.name.as_str()).or_default().push(e);
    }
    let mut out = Vec::new();
    for (name, defs) in by_name {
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
        });
    }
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
