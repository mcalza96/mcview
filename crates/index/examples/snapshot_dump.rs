//! Dump del `Snapshot` de un proyecto (`Index::snapshot`) en JSON: la
//! medición antes/después de un cambio de resolución compara sobre el mismo
//! árbol aristas firmes (`edges`), débiles (`weak`) y `DEAD_CANDIDATE` (`dead`).
//!
//! `cargo run -p mcview-index --example snapshot_dump -- <ruta/mcview.toml>`

use mcview_index::Index;
use std::path::Path;

fn main() {
    let toml = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "mcview.toml".to_owned());
    let mut idx = Index::open(Path::new(&toml)).expect("el proyecto abre");
    let snap = idx.snapshot();
    println!("{}", serde_json::to_string(&snap).expect("el snapshot serializa"));
}
