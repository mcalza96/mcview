//! The seam catalog of one project: the one place that turns its `[seams]`
//! section and its sources into what `--seams`, `--bridges`, `--reach`,
//! `--orient`, the weave and the workshop read.
//!
//! The scan is not part of the index: it reads the sources again, and only
//! when a view asks for the catalog of a project that declares `[seams]`.
//! Without the section nothing is read, and the facts cache holds nothing
//! that could be stale.

use crate::Index;
use mcview_views::seams::{Catalog, ProjectInput, PyObservations, SeamsConfig, TsObservations};
use rayon::prelude::*;
use std::collections::BTreeMap;

/// What the projects of one workspace bring to `--bridges`.
#[derive(Default)]
pub struct WorkspaceSeams {
    /// By project name, only those declaring `[seams]`.
    pub catalogs: BTreeMap<String, Catalog>,
    /// Of each one in `catalogs`: an empty catalog means something else
    /// where seams are not detected.
    pub languages: BTreeMap<String, String>,
    /// The projects with a config and no `[seams]`.
    pub undeclared: Vec<String>,
}

/// Whether the project declares `[seams]` at all.
pub(crate) fn declared(cfg: &mcview_facts::Config) -> bool {
    matches!(&cfg.seams, toml::Value::Table(t) if !t.is_empty())
}

pub(crate) fn catalog(index: &Index) -> Catalog {
    let cfg = &index.cfg;
    if !declared(cfg) {
        return Catalog::default();
    }
    let seams: SeamsConfig = match cfg.seams.clone().try_into() {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "mcview: warning: {}: `[seams]` cannot be read, so no seam is detected: {}",
                mcview_facts::display(&cfg.name),
                mcview_facts::display_message(&e.to_string())
            );
            return Catalog { declarado: true, ..Catalog::default() };
        }
    };
    let mut input = ProjectInput {
        name: cfg.name.clone(),
        language: cfg.language.clone(),
        seams: Some(seams),
        ..ProjectInput::default()
    };
    match cfg.language.as_str() {
        "python" => {
            let files = scan(index, mcview_extract::seams::scan_python);
            input.py = PyObservations {
                is_product: index.file_hashes.keys().map(|f| (f.clone(), is_product(index, f))).collect(),
                ..mcview_extract::seams::link_python(files)
            };
        }
        "typescript" => {
            let mut files = scan(index, mcview_extract::seams::scan_typescript);
            for f in &mut files {
                f.not_product = !is_product(index, &f.rel);
            }
            input.ts = TsObservations { files };
        }
        _ => {}
    }
    mcview_views::seams::detect(&input)
}

/// Every indexed source through `one`, in path order. Copied code
/// (`external`) is not the project's: its literals join nothing.
fn scan<T: Send>(index: &Index, one: fn(&str, &str, bool) -> Option<T>) -> Vec<T> {
    let rels: Vec<&String> = index.file_hashes.keys().filter(|f| !index.pcfg.is_external(f)).collect();
    rels.par_iter()
        .filter_map(|rel| {
            let src = std::fs::read_to_string(index.cfg.root.join(rel.as_str())).ok()?;
            one(rel, &src, mcview_views::signals::es_test("", rel))
        })
        .collect()
}

/// `views/seams.py:_is_product`: a literal only a test or a loose script
/// writes proves no production relation.
fn is_product(index: &Index, rel: &str) -> bool {
    index.pcfg.is_product(rel)
        && !mcview_views::signals::es_test("", rel)
        && !rel.starts_with("scripts/")
}
