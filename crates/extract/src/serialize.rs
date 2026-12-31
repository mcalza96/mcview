//! Canonical `FileFacts` JSON shape (T-RUST-10B): the on-disk facts cache
//! stores this exact text and the per-file hash is computed over it.

use serde_json::{json, Map, Value};

/// Top-level keys in stored order. The pack and the per-file hash are these
/// bytes, so the order is part of the contract, not a preference.
const KEYS: [&str; 32] = [
    "alias",
    "ambient",
    "blocks",
    "branches",
    "decorators",
    "imports",
    "is_module",
    "locales",
    "reexports",
    "ref_sites",
    "skeletons",
    "symbols",
    "waits",
    "suspense",
    "directive",
    "macro_uses",
    "default_exports",
    "named_exports",
    "strings",
    "impl_methods",
    "impl_headers",
    "method_owners",
    "cfg_conds",
    "decl_fields",
    "pattern_receivers",
    "deferred_receivers",
    "fn_returns",
    "const_tables",
    "const_uses",
    "predeclared_refs",
    "mutated_consts",
    "const_use_collisions",
];

/// One file's facts in the contract's JSON shape: what `FileFacts` derives,
/// in the order of [`KEYS`]. Six keys serde skips when empty are always
/// written here; a field missing from [`KEYS`] goes last instead of being
/// lost, since a warm run would read it back as empty (T-RUST-19F).
pub fn facts_json(f: &mcview_facts::FileFacts) -> Value {
    let Ok(Value::Object(mut fields)) = serde_json::to_value(f) else {
        unreachable!("facts always serialize to an object");
    };
    let mut out = Map::new();
    for key in KEYS {
        let value = fields.remove(key).or_else(|| match key {
            "ambient" | "blocks" | "reexports" | "skeletons" => Some(json!([])),
            "imports" => Some(json!({})),
            "is_module" => Some(json!(false)),
            _ => None,
        });
        if let Some(mut value) = value {
            // `cfg_conds` rows keep their declaration order; the rest sort.
            if key != "cfg_conds" {
                value.sort_all_objects();
            }
            out.insert(key.to_owned(), value);
        }
    }
    out.extend(fields);
    Value::Object(out)
}
