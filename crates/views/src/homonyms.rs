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
//! before grouping, tightened by the PO's retorno (M-474):
//!
//! 1. test files by name (`*.test.*`, `*.spec.*`, `__tests__/`) never
//!    enter — not just the configured test dirs;
//! 2. only module-level functions enter (no closures or handlers
//!    defined inside another function or component: `handleSubmit`,
//!    `onAbort`; no methods: class and object methods are never
//!    `function` symbols, and anything contained in a function/class
//!    range dies here too). Nesting comes from the caller as
//!    `top_level` (`homonym_entries` reads it off the per-file symbols,
//!    classes included);
//! 3. only EXPORTED, non-default functions enter (M-474): a local `Field`
//!    or `SectionCard` nobody can import is not a confusable homonym.
//!    `exported` comes from the caller (`homonym_entries`: TypeScript
//!    trusts `named_exports` + `default_exports`, Python treats a public
//!    module-level name as exported, other languages carry no signal
//!    and are not punished). The old M-450 verb filter (a lowercase
//!    word only survived divergent and all-exported) is gone: under
//!    this rule an identical exported `load` stays as one
//!    non-divergent variant, and a private copy still kills the group;
//! 4. framework-convention FILES never enter (M-474): the framework
//!    calls them by place, so same-name copies across them are the
//!    convention working, not a clone — `page`, `layout`, `loading`,
//!    `not-found`, `error`, `route`, `opengraph-image`, `twitter-image`
//!    (any extension). The M-450 convention NAMES not covered by the
//!    file rule stay out too (`generateMetadata`, `generateStaticParams`,
//!    `loader`, `action`, `clientLoader`, the `default` literal); the
//!    old verb-in-`route.ts` branch died as subsumed by the file rule;
//! 5. equivalent bodies share a variant whatever the form:
//!    `function f(x){return e}` ≡ `const f = (x) => e`. The tree-style
//!    skeleton of an expression-bodied arrow is a bare expression row
//!    (`call_expression(…)`); the same body behind `return` is
//!    `return_statement(call_expression(…))`. Canonicalization wraps
//!    the bare row, so both hash alike. Single-word rows (Rust) and
//!    `Module(…)` rows (Python) are out of scope: without tree roots
//!    the wrap cannot tell an expression from a statement;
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
/// and export from the language's own signal. `default_export`
/// marks membership in the file's `default_exports` (rule 3: only
/// non-default functions count).
#[derive(Clone, Debug, PartialEq)]
pub struct HomonymEntry {
    pub name: String,
    pub file: String,
    pub line: u32,
    pub top_level: bool,
    pub exported: bool,
    pub default_export: bool,
    pub skeleton: String,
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HomonymGroup {
    pub name: String,
    pub files: Vec<String>,
    pub variants: Vec<HomonymVariant>,
    pub divergent: bool,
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
        // Rule 3 (M-474): solo exportadas y no default.
        if !e.exported || e.default_export {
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
        for e in &defs {
            let canon = canonical_skeleton(&e.skeleton);
            let fp = crate::duplicates::blake2b_hex(canon.as_bytes(), 16)[..8].to_owned();
            if !variants.contains_key(&fp) {
                order.push(fp.clone());
            }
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
        let divergent = order.len() > 1;
        if !divergent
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
        });
    }
    out
}

/// Rule 1 (M-450): test files by NAME — `*.test.*`, `*.spec.*`
/// or any `__tests__/` segment — never enter, whatever the
/// configured test dirs say.
fn is_test_file(file: &str) -> bool {
    if file.split('/').any(|seg| seg == "__tests__") {
        return true;
    }
    let base = file.rsplit('/').next().unwrap_or(file);
    base.contains(".test.") || base.contains(".spec.")
}

/// Rule 4 (M-474): framework-convention FILES — the framework calls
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

/// Rule 4 (M-450, kept): framework-convention NAMES the file rule does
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

/// Rule 5 (retorno): the same body in another form hashes alike.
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
