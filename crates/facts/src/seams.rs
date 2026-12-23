//! What a source says that can be a seam between projects: the literals of
//! its decorators, calls and strings. `mcview-extract` makes these
//! observations and `mcview_views::seams` reads them against `[seams]`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One decorator call on a function definition, as written.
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
    /// The attribute of that same call (`@router.get(...)` → `get`).
    #[serde(default)]
    pub attr: Option<String>,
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

/// `(file, router variable) → full mounted prefix`. A router mounted twice
/// has one row per mount.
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
    /// Whether each file is product code.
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
    /// yields any.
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
    /// Code that is not product: what it consumes proves no production
    /// relation.
    #[serde(default)]
    pub not_product: bool,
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
