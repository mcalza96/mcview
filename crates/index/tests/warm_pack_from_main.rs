//! T-RUST-19AY candado (b), actualizado por T-RUST-19BC: un pack escrito por
//! el camino de escritura actual se lee en caliente sin re-extraer nada.
//! (El pack de main, con los hechos en texto plano, ya no se sirve: se
//! descarta y se reextrae; eso lo fija
//! `cache::tests::old_text_facts_are_discarded_and_replaced`.)
//!
//! El pack guarda la misma forma normalizada que escribe la recolección
//! (`compact_value(pretty)`), comprimida, así que un pack propio debe
//! servirse entero. Para observarlo desde afuera sin contar reparses, una de
//! las entradas guarda hechos con una marca que la extracción real del
//! archivo no produce: si el archivo se re-parseara, la marca desaparecería.

use mcview_extract::cache::{cache_key, compact_value, DiskCache};
use mcview_extract::{extract_for_path, facts_json};
use mcview_facts::SymbolFact;
use mcview_index::Index;
use std::path::PathBuf;

fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mcview-index-warm-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp root");
    dir
}

/// Texto tal como lo guardaba main: pretty y después compacto.
fn main_text(facts: &mcview_facts::FileFacts) -> String {
    compact_value(&serde_json::to_string_pretty(&facts_json(facts)).expect("facts always serialize"))
}

#[test]
fn pack_written_through_the_api_is_read_warm_without_reparsing() {
    let root = temp_root("main-pack");
    std::fs::create_dir_all(root.join("src")).expect("src/");
    std::fs::write(root.join("mcview.toml"), "[project]\nname = \"warm\"\nlanguage = \"rust\"\n")
        .expect("config");

    // a.rs: hechos reales, escritos por el camino de main.
    let src_a = "pub fn alfa() {}\n";
    std::fs::write(root.join("src/a.rs"), src_a).expect("a.rs");
    let facts_a = extract_for_path("src/a.rs", src_a).expect("a.rs extrae");

    // b.rs: hechos con una marca que la extracción no produce.
    let src_b = "pub fn beta() {}\n";
    std::fs::write(root.join("src/b.rs"), src_b).expect("b.rs");
    let mut facts_b = extract_for_path("src/b.rs", src_b).expect("b.rs extrae");
    facts_b.symbols.push(SymbolFact {
        name: "desde_el_pack".to_owned(),
        kind: "function".to_owned(),
        line: 1,
        end: 1,
        module: String::new(),
    });

    {
        let cache = DiskCache::new(&root);
        let key_a = cache_key(src_a.as_bytes(), "src/a.rs");
        let key_b = cache_key(src_b.as_bytes(), "src/b.rs");
        cache.put(&key_a, &main_text(&facts_a));
        cache.put(&key_b, &main_text(&facts_b));
        cache.flush();
    }

    let idx = Index::open(&root.join("mcview.toml")).expect("index opens");
    assert_eq!(
        idx.facts().get("src/a.rs"),
        Some(&facts_a),
        "a.rs sale del pack, idéntico a main"
    );
    let got_b = idx.facts().get("src/b.rs").expect("b.rs en el índice");
    assert!(
        got_b.symbols.iter().any(|s| s.name == "desde_el_pack"),
        "b.rs se re-extrajo: la marca del pack no sobrevivió"
    );
    let _ = std::fs::remove_dir_all(&root);
}
