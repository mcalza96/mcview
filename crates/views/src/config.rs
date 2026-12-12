//! The slice of project configuration the heatmap reads.
//!
//! Python's heatmap goes through `project.cfg` (`_is_product`, `module_of`,
//! `area_of`); the exported graph carries none of that, so the config
//! travels separately. Only the four fields the heatmap queries are
//! mirrored here, with `extraction/config.py`'s exact rules; whoever builds
//! a graph (a later ticket) fills this from the `mcview.toml` reader.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `root_dirs`/`product_dirs` are prefix lists; `modules` and `areas` map a
/// name to its declared prefixes. Empty means "nothing declared", which is
/// Python's default for every one of them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProjectConfig {
    #[serde(default)]
    pub root_dirs: Vec<String>,
    #[serde(default)]
    pub product_dirs: Vec<String>,
    #[serde(default)]
    pub modules: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub areas: BTreeMap<String, Vec<String>>,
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

    /// `views/heatmap.py:_is_product`: a declared root directory that is
    /// not product (tests, loose scripts) stays OUT of the map.
    pub fn is_product(&self, rel: &str) -> bool {
        !(self.is_root_dir(rel) && !self.is_product_dir(rel))
    }
}
