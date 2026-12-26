//! The slice of project configuration the views read.
//!
//! Python's views go through `project.cfg` (`_is_product`, `module_of`,
//! `area_of`, `surfaces`, `crosscutting_modules`, `observability`,
//! `transport`, and —atlas/blueprint— `name`, `dispatch`, `seams`);
//! the exported graph carries none of that, so the config travels
//! separately. The fields are mirrored here with `extraction/config.py`'s
//! exact rules and serde defaults, so a config JSON written before a field
//! existed still deserializes (empty means "nothing declared", Python's
//! default for every one of them); whoever builds a graph (a later ticket)
//! fills this from the `mcview.toml` reader.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn path_vacia(p: &std::path::PathBuf) -> bool {
    p.as_os_str().is_empty()
}

/// `root_dirs`/`product_dirs` are prefix lists; `modules` and `areas` map a
/// name to its declared prefixes. Empty means "nothing declared", which is
/// Python's default for every one of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectConfig {
    /// `[project] name` — the label the atlas/blueprint models carry.
    #[serde(default)]
    pub name: String,
    /// Absolute walked root: index paths (`Symbol.file`) are relative to
    /// it. Lets the shared resolver translate a path typed from the repo
    /// root, the cwd or absolute into the index path (T-ONB-04, last
    /// attempt only). Empty in pure-graph uses: no translation.
    #[serde(default, skip_serializing_if = "path_vacia")]
    pub index_root: std::path::PathBuf,
    /// Absolute directory holding `mcview.toml` (may be an ancestor of
    /// `index_root` when the config declares e.g. `root = "src"`).
    #[serde(default, skip_serializing_if = "path_vacia")]
    pub project_root: std::path::PathBuf,
    #[serde(default)]
    pub root_dirs: Vec<String>,
    #[serde(default)]
    pub product_dirs: Vec<String>,
    /// `[project] external` (or top-level): directories of copied code
    /// (vendor). They are read to resolve calls but are not product, so a
    /// bare name prefers its product definition (T-RUST-19DL).
    #[serde(default)]
    pub external_dirs: Vec<String>,
    /// `[exclude].patterns` verbatim (T-RUST-19FD): matched against the
    /// path relative to the configured root when an unresolved target
    /// names an existing file, to name the cause. Empty in pure-graph
    /// uses, as declared.
    #[serde(default)]
    pub excluded_patterns: Vec<String>,
    /// `[exclude].dirs` plus the project defaults, verbatim
    /// (`Config::ignored_dirs`, T-RUST-19FD): same use as
    /// [`Self::excluded_patterns`]. Empty means nothing declared and no
    /// defaults carried over.
    #[serde(default)]
    pub ignored_dirs: Vec<String>,
    /// `[exclude].dirs` as declared, verbatim (T-RUST-19FP): a declared
    /// entry explains an excluded file even when git follows the
    /// folder; a builtin conditional (`build`/`out`/`coverage`) does
    /// not explain a file git follows. Empty in pure-graph uses, as
    /// declared.
    #[serde(default)]
    pub declared_exclude_dirs: Vec<String>,
    #[serde(default)]
    pub modules: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub areas: BTreeMap<String, Vec<String>>,
    /// `[surfaces]`: a door a user walks through -> its targets (a handler,
    /// a `file:symbol`, a module...). Read by `orient::resolve` first;
    /// scalar declarations arrive already normalised to a one-element list
    /// by whoever builds this config, as Python does.
    #[serde(default)]
    pub surfaces: BTreeMap<String, Vec<String>>,
    /// Modules that are plumbing by nature (top-level `crosscutting_modules`).
    #[serde(default)]
    pub crosscutting_modules: Vec<String>,
    /// `[consumption] observability`: files that only WATCH a value.
    #[serde(default)]
    pub observability: Vec<String>,
    /// `[consumption] transport`: files that only RELAY a value.
    #[serde(default)]
    pub transport: Vec<String>,
    /// `[dispatch]`: only `at`/`opens` are read by the views; the map is
    /// kept whole so "declared but empty of keys" stays distinguishable
    /// from "not declared", as Python's `if disp:` sees it.
    #[serde(default)]
    pub dispatch: BTreeMap<String, String>,
    /// `[seams]`: seam label → declared literals.
    #[serde(default)]
    pub seams: BTreeMap<String, Vec<String>>,
    /// `[services]`: process name → its entrypoint file (`config.py:266`).
    /// Read by `services::reach`; empty means nothing declared.
    #[serde(default)]
    pub services: BTreeMap<String, String>,
    /// `[[locks]]` rows as written (`config.py:259` keeps them as raw
    /// dicts; `locks::read_rows` normalizes). Raw JSON values so the
    /// "exactly one kind" check sees the declaration as Python does.
    #[serde(default)]
    pub locks: Vec<serde_json::Value>,
}

impl ProjectConfig {
    /// `config.py:module_of`: longest matching declared prefix wins; with
    /// no declaration, the 2-level directory (or the file itself).
    pub fn module_of(&self, rel: &str) -> String {
        let mut best: Option<&str> = None;
        let mut longest: i64 = -1;
        for (name, prefixes) in &self.modules {
            for prefix in prefixes {
                if rel.starts_with(prefix.as_str()) && (prefix.len() as i64) > longest {
                    best = Some(name.as_str());
                    longest = prefix.len() as i64;
                }
            }
        }
        if let Some(name) = best {
            return name.to_owned();
        }
        let parts: Vec<&str> = rel.split('/').collect();
        if parts.len() > 2 {
            parts[..2].join("/")
        } else {
            parts.first().copied().unwrap_or("").to_owned()
        }
    }

    /// `config.py:area_of`: longest matching declared area, else `"core"`.
    pub fn area_of(&self, rel: &str) -> &str {
        let mut best = "core";
        let mut longest: i64 = -1;
        for (name, prefixes) in &self.areas {
            for prefix in prefixes {
                if rel.starts_with(prefix.as_str()) && (prefix.len() as i64) > longest {
                    best = name.as_str();
                    longest = prefix.len() as i64;
                }
            }
        }
        best
    }

    pub fn is_root_dir(&self, rel: &str) -> bool {
        self.root_dirs.iter().any(|prefix| rel.starts_with(prefix.as_str()))
    }

    pub fn is_product_dir(&self, rel: &str) -> bool {
        self.product_dirs.iter().any(|prefix| rel.starts_with(prefix.as_str()))
    }

    /// `config.py:is_external`: a copied-code directory, matched by path
    /// component (`vendor/` does not match `vendored/`), declared with or
    /// without its trailing slash.
    pub fn is_external(&self, rel: &str) -> bool {
        self.external_dirs.iter().any(|d| {
            let p = d.trim_end_matches('/');
            !p.is_empty() && (rel == p || rel.starts_with(&format!("{p}/")))
        })
    }

    /// `true` when the file is product; the rule itself lives in
    /// [`mcview_facts::archivo_es_producto`], shared with the graph.
    pub fn is_product(&self, rel: &str) -> bool {
        mcview_facts::archivo_es_producto(
            self.area_of(rel),
            self.is_root_dir(rel),
            self.is_product_dir(rel),
        )
    }
}
