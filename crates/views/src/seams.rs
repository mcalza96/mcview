//! Seams between projects, over the literals the oracle exports.
//!
//! Rust port of `views/seams.py` (T-RUST-05E), with the parity boundary the
//! epic decided (M-2): this module computes over EXPORTED literals —
//! decorator/call/string observations, the reconstructed route prefixes and,
//! for TypeScript, the call/string observations of the text scan. Re-parsing
//! Python sources with `ast` (route-prefix reconstruction included) stays
//! with the extraction line (T-RUST-02/04) and is out of scope here; the
//! oracle script under `crates/views/tests/` exports those inputs from the
//! real Python functions, and `crates/views/tests/seams_parity.rs` checks
//! this module against them.
//!
//! `print_rows`/`print_bridges`/`print_crossings`/`print_reach` are CLI
//! presentation and stay in Python (T-RUST-07).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub type LiteralMap = BTreeMap<String, Vec<String>>;
pub type SideMap = BTreeMap<String, LiteralMap>;

/// One project's seam catalog: `{exports, touches, consumes}` by kind, plus
/// the declared flag and the consumed literals seen in product code.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub exports: SideMap,
    #[serde(default)]
    pub touches: SideMap,
    #[serde(default)]
    pub consumes: SideMap,
    #[serde(default)]
    pub declarado: bool,
    #[serde(default)]
    pub in_product: Vec<(String, String)>,
}

fn push(map: &mut SideMap, kind: &str, lit: &str, loc: String) {
    map.entry(kind.to_string())
        .or_default()
        .entry(lit.to_string())
        .or_default()
        .push(loc);
}

/// The `[seams]` declaration. Every field is optional, as in the toml dict:
/// the declaration counts (and `declarado` is true) when ANY key is present,
/// mirroring the Python `if not c` check over the raw dict.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SeamsConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exports_tool: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exports_route: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches_table: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches_rpc: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumes_route: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumes_tool: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exports_route_files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exports_route_base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inert: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selectors: Option<Vec<String>>,
    /// Keys this port does not read (e.g. future declarations): presence
    /// still makes the dict truthy in Python, so it counts for `declarado`.
    #[serde(default, skip_serializing, flatten)]
    pub extra: BTreeMap<String, serde::de::IgnoredAny>,
}

impl SeamsConfig {
    pub fn declared(&self) -> bool {
        self.exports_tool.is_some()
            || self.exports_route.is_some()
            || self.touches_table.is_some()
            || self.touches_rpc.is_some()
            || self.consumes_route.is_some()
            || self.consumes_tool.is_some()
            || self.exports_route_files.is_some()
            || self.exports_route_base.is_some()
            || self.inert.is_some()
            || self.selectors.is_some()
            || !self.extra.is_empty()
    }

    fn list<'a>(field: &'a Option<Vec<String>>) -> &'a [String] {
        field.as_deref().unwrap_or(&[])
    }
}

/// One decorator call on a function definition, as exported by the oracle.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecoratorObs {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub line: u64,
    /// The decorator name when it is a bare name (`@tool(...)`).
    #[serde(default)]
    pub func_name: Option<String>,
    /// The object name when the decorator is an attribute call
    /// (`@router.get(...)` → `router`).
    #[serde(default)]
    pub attr_value: Option<String>,
    /// The `name="..."` keyword literal, if any.
    #[serde(default)]
    pub kwarg_name: Option<String>,
    /// The first positional argument when it is a string literal.
    #[serde(default)]
    pub arg_literal: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallObs {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub line: u64,
    #[serde(default)]
    pub attr: String,
    #[serde(default)]
    pub arg_literal: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StringObs {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub line: u64,
    #[serde(default)]
    pub value: String,
}

/// `(file, router variable) → full mounted prefix`, reconstructed by the
/// oracle (`seams.route_prefixes`); in Rust it arrives as data.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutePrefix {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub var: String,
    #[serde(default)]
    pub prefix: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PyObservations {
    #[serde(default)]
    pub decorators: Vec<DecoratorObs>,
    #[serde(default)]
    pub calls: Vec<CallObs>,
    #[serde(default)]
    pub strings: Vec<StringObs>,
    #[serde(default)]
    pub route_prefixes: Vec<RoutePrefix>,
    /// `seams._is_product` per file, as exported.
    #[serde(default)]
    pub is_product: BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TsCallObs {
    #[serde(default)]
    pub line: u64,
    /// Member property name (`db.table(...)` → `table`), if a member call.
    #[serde(default)]
    pub prop: Option<String>,
    /// String fragments per argument child, in order (empty for non-string
    /// children); the port takes the first literal of the first child that
    /// yields any, exactly as `detect_ts` does.
    #[serde(default)]
    pub arg_child_strings: Vec<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TsStringObs {
    #[serde(default)]
    pub line: u64,
    /// Fragments of the literal/template (one for a plain string).
    #[serde(default)]
    pub lits: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TsFileObs {
    #[serde(default)]
    pub rel: String,
    #[serde(default)]
    pub calls: Vec<TsCallObs>,
    #[serde(default)]
    pub strings: Vec<TsStringObs>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TsObservations {
    #[serde(default)]
    pub files: Vec<TsFileObs>,
}

/// Everything `detect` needs about one project, in exported form.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProjectInput {
    #[serde(default)]
    pub name: String,
    /// `cfg.language`; anything but `"typescript"` takes the Python path.
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub seams: Option<SeamsConfig>,
    #[serde(default)]
    pub py: PyObservations,
    #[serde(default)]
    pub ts: TsObservations,
}

impl ProjectInput {
    pub fn declared(&self) -> bool {
        self.seams.as_ref().is_some_and(|c| c.declared())
    }

    fn cfg(&self) -> SeamsConfig {
        self.seams.clone().unwrap_or_default()
    }
}

fn method_kinds(cfg: &SeamsConfig) -> BTreeMap<String, &'static str> {
    let mut metodos: BTreeMap<String, &'static str> = BTreeMap::new();
    for m in SeamsConfig::list(&cfg.touches_table) {
        metodos.insert(m.clone(), "table");
    }
    for m in SeamsConfig::list(&cfg.touches_rpc) {
        metodos.insert(m.clone(), "rpc");
    }
    metodos
}

/// Python `re.match` anchors at the start; the `regex` crate does not, so
/// each declared pattern is anchored explicitly. An invalid pattern is a
/// loud error here exactly as `re.compile` raises there.
fn compile_patterns(cfg: &SeamsConfig) -> Vec<(regex::Regex, String)> {
    SeamsConfig::list(&cfg.consumes_tool)
        .iter()
        .map(|p| {
            let rx = regex::Regex::new(&format!("^(?:{p})"))
                .unwrap_or_else(|e| panic!("invalid consumes_tool pattern {p:?}: {e}"));
            (rx, "tool".to_string())
        })
        .collect()
}

/// The literals this project exports, touches and consumes (Python path,
/// over the exported observations). Undeclared projects return the empty,
/// undeclared catalog.
pub fn detect(input: &ProjectInput) -> Catalog {
    if !input.declared() {
        return Catalog::default();
    }
    if input.language == "typescript" {
        return detect_ts(input);
    }
    let cfg = input.cfg();
    let tools: BTreeSet<&str> = SeamsConfig::list(&cfg.exports_tool)
        .iter()
        .map(String::as_str)
        .collect();
    let route_objects: BTreeSet<&str> = SeamsConfig::list(&cfg.exports_route)
        .iter()
        .map(String::as_str)
        .collect();
    let metodos = method_kinds(&cfg);
    let prefijos_consumo = SeamsConfig::list(&cfg.consumes_route).to_vec();
    let patrones = compile_patterns(&cfg);
    let prefixes: BTreeMap<(String, String), String> = input
        .py
        .route_prefixes
        .iter()
        .map(|r| ((r.file.clone(), r.var.clone()), r.prefix.clone()))
        .collect();
    let is_product = |file: &str| input.py.is_product.get(file).copied().unwrap_or(true);

    let mut exporta: SideMap = BTreeMap::new();
    let mut toca: SideMap = BTreeMap::new();
    let mut consume: SideMap = BTreeMap::new();
    let mut en_producto: BTreeSet<(String, String)> = BTreeSet::new();

    for dec in &input.py.decorators {
        let loc = format!("{}:{}", dec.file, dec.line);
        if let Some(name) = &dec.func_name {
            if tools.contains(name.as_str()) {
                if let Some(tool_name) = &dec.kwarg_name {
                    if !tool_name.is_empty() {
                        push(&mut exporta, "tool", tool_name, loc);
                    }
                }
            }
        } else if let Some(var) = &dec.attr_value {
            if route_objects.contains(var.as_str()) {
                if let Some(path) = &dec.arg_literal {
                    let entera = format!(
                        "{}{}",
                        prefixes
                            .get(&(dec.file.clone(), var.clone()))
                            .map(String::as_str)
                            .unwrap_or(""),
                        path
                    );
                    let lit = if entera.is_empty() {
                        "/".to_string()
                    } else {
                        entera
                    };
                    push(&mut exporta, "path", &lit, loc);
                }
            }
        }
    }

    for call in &input.py.calls {
        if let Some(kind) = metodos.get(&call.attr) {
            if let Some(lit) = &call.arg_literal {
                if !lit.is_empty() {
                    push(&mut toca, kind, lit, format!("{}:{}", call.file, call.line));
                }
            }
        }
    }

    for s in &input.py.strings {
        let loc = format!("{}:{}", s.file, s.line);
        let producto = is_product(&s.file);
        if !prefijos_consumo.is_empty()
            && prefijos_consumo
                .iter()
                .any(|p| s.value.starts_with(p.as_str()))
        {
            push(&mut consume, "path", &s.value, loc);
            if producto {
                en_producto.insert(("path".to_string(), s.value.clone()));
            }
        } else {
            for (rx, kind) in &patrones {
                if rx.is_match(&s.value) {
                    push(&mut consume, kind, &s.value, loc);
                    if producto {
                        en_producto.insert((kind.clone(), s.value.clone()));
                    }
                    break;
                }
            }
        }
    }

    Catalog {
        exports: exporta,
        touches: toca,
        consumes: consume,
        declarado: true,
        in_product: en_producto.into_iter().collect(),
    }
}

/// In the App Router the route IS the file path:
/// `app/api/x/[id]/route.ts` → `/api/x/[id]`.
fn path_by_convention(rel: &str, files: &[String], base: &str) -> Option<String> {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if !files.iter().any(|f| f == name) {
        return None;
    }
    let dirpart = rel.rsplit_once('/').map(|(a, _)| a).unwrap_or(rel);
    let mut dirs: Vec<&str> = dirpart.split('/').collect();
    if let Some(pos) = dirs.iter().position(|d| *d == base) {
        dirs = dirs[pos + 1..].to_vec();
    }
    if dirs.is_empty() {
        Some("/".to_string())
    } else {
        Some(format!("/{}", dirs.join("/")))
    }
}

/// Same contract as `detect`, over the exported TS observations. Note the
/// asymmetry kept from Python: TS consumption always counts as in product
/// (there is no per-file product check on this side).
pub fn detect_ts(input: &ProjectInput) -> Catalog {
    if !input.declared() {
        return Catalog::default();
    }
    let cfg = input.cfg();
    let metodos = method_kinds(&cfg);
    let prefixes = SeamsConfig::list(&cfg.consumes_route).to_vec();
    let patterns = compile_patterns(&cfg);
    let file_path = SeamsConfig::list(&cfg.exports_route_files).to_vec();
    let base_path = cfg.exports_route_base.as_deref().unwrap_or("app");

    let mut exporta: SideMap = BTreeMap::new();
    let mut toca: SideMap = BTreeMap::new();
    let mut consume: SideMap = BTreeMap::new();
    let mut en_producto: BTreeSet<(String, String)> = BTreeSet::new();

    for f in &input.ts.files {
        if !file_path.is_empty() {
            if let Some(path) = path_by_convention(&f.rel, &file_path, base_path) {
                push(&mut exporta, "path", &path, format!("{}:1", f.rel));
            }
        }
        for call in &f.calls {
            let kind = call.prop.as_ref().and_then(|p| metodos.get(p));
            if let Some(kind) = kind {
                let lit = call
                    .arg_child_strings
                    .iter()
                    .find(|child| !child.is_empty())
                    .and_then(|child| child.first());
                if let Some(lit) = lit {
                    push(&mut toca, kind, lit, format!("{}:{}", f.rel, call.line));
                }
            }
        }
        for s in &f.strings {
            let loc = format!("{}:{}", f.rel, s.line);
            for lit in &s.lits {
                if !prefixes.is_empty() && prefixes.iter().any(|p| lit.starts_with(p.as_str())) {
                    push(&mut consume, "path", lit, loc.clone());
                    en_producto.insert(("path".to_string(), lit.clone()));
                } else {
                    for (rx, kind) in &patterns {
                        if rx.is_match(lit) {
                            push(&mut consume, kind, lit, loc.clone());
                            en_producto.insert((kind.clone(), lit.clone()));
                            break;
                        }
                    }
                }
            }
        }
    }

    Catalog {
        exports: exporta,
        touches: toca,
        consumes: consume,
        declarado: true,
        in_product: en_producto.into_iter().collect(),
    }
}

/// Where a literal appears, on any of the three sides.
pub fn search(catalog: &Catalog, literal: &str) -> Vec<(String, String, Vec<String>)> {
    let mut out = Vec::new();
    for (side, map) in [
        ("exports", &catalog.exports),
        ("touches", &catalog.touches),
        ("consumes", &catalog.consumes),
    ] {
        for (kind, mapping) in map {
            for (lit, locs) in mapping {
                if lit == literal || lit.contains(literal) {
                    let mut sorted = locs.clone();
                    sorted.sort();
                    out.push((side.to_string(), kind.clone(), sorted));
                }
            }
        }
    }
    out
}

/// One bridge between projects. Optional fields mirror the heterogeneous
/// Python dicts: directed exact bridges carry `from`/`to`/`in_product`,
/// suffix hints would carry `contra` (unreachable today — see `join`), and
/// shared-resource bridges carry `compartido_por`/`recurso`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bridge {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    pub kind: String,
    pub literal: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compartido_por: Option<Vec<String>>,
    pub usos: usize,
    pub exacto: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_product: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contra: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurso: Option<bool>,
}

/// The bridges: literals one project exports (or touches) and another
/// consumes, plus shared resources (two projects touching the same
/// table/RPC). Only exact kinds join; in Python the suffix-match branch
/// for paths is unreachable because `path` is itself an exact kind — that
/// shape is kept here for fidelity.
pub fn join(catalogs: &BTreeMap<String, Catalog>) -> Vec<Bridge> {
    const EXACTOS: [&str; 4] = ["tool", "table", "rpc", "path"];
    let mut ofrece: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for (proj, cat) in catalogs {
        for side in [&cat.exports, &cat.touches] {
            for (kind, mapping) in side {
                for lit in mapping.keys() {
                    ofrece
                        .entry((kind.clone(), lit.clone()))
                        .or_default()
                        .push(proj.clone());
                }
            }
        }
    }

    let mut bridges: Vec<Bridge> = Vec::new();
    for (proj, cat) in catalogs {
        let en_prod: BTreeSet<(String, String)> = cat.in_product.iter().cloned().collect();
        for (kind, mapping) in &cat.consumes {
            for (lit, locs) in mapping {
                if EXACTOS.contains(&kind.as_str()) {
                    let in_product = en_prod.contains(&(kind.clone(), lit.clone()));
                    if let Some(owners) = ofrece.get(&(kind.clone(), lit.clone())) {
                        for owner in owners {
                            if owner != proj {
                                bridges.push(Bridge {
                                    from: Some(proj.clone()),
                                    to: Some(owner.clone()),
                                    kind: kind.clone(),
                                    literal: lit.clone(),
                                    usos: locs.len(),
                                    exacto: true,
                                    in_product: Some(in_product),
                                    ..Default::default()
                                });
                            }
                        }
                    }
                } else if kind == "path" {
                    for ((t2, lit2), duenios) in &ofrece {
                        if t2 != "path" || !lit.ends_with(lit2.as_str()) || lit2.len() < 6 {
                            continue;
                        }
                        for owner in duenios {
                            if owner != proj {
                                bridges.push(Bridge {
                                    from: Some(proj.clone()),
                                    to: Some(owner.clone()),
                                    kind: "path".to_string(),
                                    literal: lit.clone(),
                                    usos: locs.len(),
                                    exacto: false,
                                    contra: Some(lit2.clone()),
                                    ..Default::default()
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    let mut por_recurso: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    for (proj, cat) in catalogs {
        for (kind, mapping) in &cat.touches {
            for lit in mapping.keys() {
                por_recurso
                    .entry((kind.clone(), lit.clone()))
                    .or_default()
                    .insert(proj.clone());
            }
        }
    }
    for ((kind, lit), proys) in &por_recurso {
        if proys.len() > 1 {
            let usos: usize = proys
                .iter()
                .map(|p| catalogs[p].touches[kind][lit].len())
                .sum();
            bridges.push(Bridge {
                kind: kind.clone(),
                literal: lit.clone(),
                compartido_por: Some(proys.iter().cloned().collect()),
                usos,
                exacto: true,
                recurso: Some(true),
                ..Default::default()
            });
        }
    }

    bridges.sort_by(|a, b| {
        (!a.exacto)
            .cmp(&(!b.exacto))
            .then_with(|| b.usos.cmp(&a.usos))
    });
    bridges
}

/// The catalogs of the workspace projects that declare `[seams]`, over
/// exported inputs (the Python original loads `mcview*.toml` files and
/// builds live projects; here the selection and detection are the same,
/// the inputs arrive as data).
pub fn workspace_catalogs(
    inputs: &BTreeMap<String, ProjectInput>,
    excepto: Option<&str>,
) -> BTreeMap<String, Catalog> {
    let mut out = BTreeMap::new();
    for input in inputs.values() {
        if !input.declared() || Some(input.name.as_str()) == excepto {
            continue;
        }
        out.insert(input.name.clone(), detect(input));
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crossing {
    pub kind: String,
    pub literal: String,
    pub project: String,
    pub src: Vec<String>,
    pub hacia: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crossings {
    #[serde(default)]
    pub sale: Vec<Crossing>,
    #[serde(default)]
    pub entra: Vec<Crossing>,
}

/// Where this target's flow leaves the repository (`sale`) and enters it
/// (`entra`), by exact literal only.
pub fn crossings(
    cat_propio: &Catalog,
    files: &BTreeSet<String>,
    otros: &BTreeMap<String, Catalog>,
) -> Crossings {
    fn in_target(locs: &[String], files: &BTreeSet<String>) -> Vec<String> {
        locs.iter()
            .filter(|l| files.contains(l.split(':').next().unwrap_or(l.as_str())))
            .cloned()
            .collect()
    }
    fn sorted(v: &[String]) -> Vec<String> {
        let mut s = v.to_vec();
        s.sort();
        s
    }

    let mut sale = Vec::new();
    let mut entra = Vec::new();
    for (kind, mapping) in &cat_propio.consumes {
        for (lit, locs) in mapping {
            let aqui = in_target(locs, files);
            if aqui.is_empty() {
                continue;
            }
            for (proj, cat) in otros {
                for side in [&cat.exports, &cat.touches] {
                    if let Some(target_node) = side.get(kind).and_then(|m| m.get(lit)) {
                        sale.push(Crossing {
                            kind: kind.clone(),
                            literal: lit.clone(),
                            project: proj.clone(),
                            src: sorted(&aqui),
                            hacia: sorted(target_node),
                        });
                    }
                }
            }
        }
    }
    for side in [&cat_propio.exports, &cat_propio.touches] {
        for (kind, mapping) in side {
            for (lit, locs) in mapping {
                let aqui = in_target(locs, files);
                if aqui.is_empty() {
                    continue;
                }
                for (proj, cat) in otros {
                    if let Some(origin) = cat.consumes.get(kind).and_then(|m| m.get(lit)) {
                        entra.push(Crossing {
                            kind: kind.clone(),
                            literal: lit.clone(),
                            project: proj.clone(),
                            src: sorted(origin),
                            hacia: sorted(&aqui),
                        });
                    }
                }
            }
        }
    }
    Crossings { sale, entra }
}

pub const DEFAULT_TOPE_BYTES: u64 = 2_000_000;

/// Where each literal appears, in ANY text file under the given dirs.
/// Directories starting with `.` or named in `ignored_dirs` are pruned;
/// files over `tope_bytes`, unreadable or not valid UTF-8 are skipped —
/// binaries are skipped by decoding failure, not by an extension list.
/// La ruta con `/` en todo sistema: las menciones se comparan con
/// patrones escritos con `/` (`inert`, prefijos del repo).
fn ruta_con_barras(path: &std::path::Path) -> String {
    let s = path.display().to_string();
    if cfg!(windows) {
        s.replace('\\', "/")
    } else {
        s
    }
}

pub fn scan_mentions(
    literals: &[String],
    dirs: &[String],
    ignored_dirs: &[String],
    tope_bytes: u64,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut mentions: BTreeMap<String, BTreeSet<String>> = literals
        .iter()
        .map(|l| (l.clone(), BTreeSet::new()))
        .collect();
    if literals.is_empty() {
        return mentions;
    }
    fn walk(
        dir: &Path,
        ignored: &[String],
        tope: u64,
        lits: &[String],
        out: &mut BTreeMap<String, BTreeSet<String>>,
    ) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir {
                if ignored.iter().any(|i| i == &name) || name.starts_with('.') {
                    continue;
                }
                walk(&path, ignored, tope, lits, out);
            } else if path.is_file() {
                let size = std::fs::metadata(&path)
                    .map(|m| m.len())
                    .unwrap_or(u64::MAX);
                if size > tope {
                    continue;
                }
                let Ok(txt) = std::fs::read_to_string(&path) else {
                    continue;
                };
                for lit in lits {
                    if txt.contains(lit.as_str()) {
                        out.entry(lit.clone())
                            .or_default()
                            .insert(ruta_con_barras(&path));
                    }
                }
            }
        }
    }
    for d in dirs {
        walk(
            Path::new(d),
            ignored_dirs,
            tope_bytes,
            literals,
            &mut mentions,
        );
    }
    mentions
}

pub const REACH_STATUSES: [&str; 3] = ["ORPHAN", "INERT_ONLY", "REACHABLE"];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReachRow {
    pub literal: String,
    pub kind: String,
    pub status: String,
    pub declared_in: Vec<String>,
    pub mentioned_in: Vec<String>,
    pub n_mentions: usize,
}

/// Classifies each exported literal by where it is mentioned: ORPHAN
/// (nowhere but its declaration), INERT_ONLY (only artifacts that do not
/// make it selectable) or REACHABLE. When `selectors` is non-empty it
/// wins over `inert`, as in Python.
pub fn reachability(
    catalog: &Catalog,
    mentions: &BTreeMap<String, BTreeSet<String>>,
    inert: &[String],
    kinds: &[String],
    selectors: &[String],
) -> Vec<ReachRow> {
    let count_of = |path: &str| -> bool {
        if !selectors.is_empty() {
            selectors.iter().any(|m| path.contains(m.as_str()))
        } else {
            !inert.iter().any(|m| path.contains(m.as_str()))
        }
    };
    let empty = BTreeSet::new();
    let mut rows = Vec::new();
    for (kind, mapping) in &catalog.exports {
        if !kinds.iter().any(|k| k == kind) {
            continue;
        }
        for (lit, locs) in mapping {
            let own_names: BTreeSet<&String> = locs.iter().collect();
            let otros: BTreeSet<&String> = mentions
                .get(lit)
                .unwrap_or(&empty)
                .iter()
                .filter(|r| !own_names.iter().any(|p| r.contains(p.as_str())))
                .collect();
            let vivas = otros.iter().any(|r| count_of(r));
            let status = if otros.is_empty() {
                "ORPHAN"
            } else if !vivas {
                "INERT_ONLY"
            } else {
                "REACHABLE"
            };
            rows.push(ReachRow {
                literal: lit.clone(),
                kind: kind.clone(),
                status: status.to_string(),
                declared_in: own_names.iter().take(2).map(|s| s.to_string()).collect(),
                mentioned_in: otros.iter().take(6).map(|s| s.to_string()).collect(),
                n_mentions: otros.len(),
            });
        }
    }
    let order = |status: &str| {
        REACH_STATUSES
            .iter()
            .position(|s| *s == status)
            .unwrap_or(usize::MAX)
    };
    rows.sort_by(|a, b| {
        order(&a.status)
            .cmp(&order(&b.status))
            .then_with(|| a.n_mentions.cmp(&b.n_mentions))
            .then_with(|| a.literal.cmp(&b.literal))
    });
    rows
}
