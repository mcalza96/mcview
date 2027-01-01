//! The terminal and the MCP server share the cache: neither rewrites what the
//! other computed when nothing changed.

mod common;
use common::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

/// Every file of the cache folder with its bytes.
fn files(cache: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(cache)
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.path().is_file())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
        .collect()
}

#[test]
fn neither_channel_discards_the_cache_of_the_other() {
    let d = fixture("one-cache");
    write(&d.0, "mcview.toml", "# a comment\n[project]\nname = \"cache\"\nroot = \".\"\nlanguage = \"python\"\n");
    write(&d.0, "horno.py", "def hornear(pan):\n    return pan\n");
    write(&d.0, "tienda.py", "from horno import hornear\n\ndef vender(pan):\n    return hornear(pan)\n");
    let terminal = || assert_eq!(run(&d.0, &["--orient", "horno.py", "--json"]).0, 0);
    let server = || mcp(&d.0, "mcview_orient", json!({"target": "horno.py"}));
    let cache = d.0.join(".mcview/cache");

    terminal();
    let before = files(&cache);
    assert!(!before.is_empty(), "the terminal wrote no cache");
    server();
    assert!(files(&cache) == before, "the MCP server rewrote the terminal's cache");
    terminal();
    assert!(files(&cache) == before, "the terminal rewrote the MCP server's cache");

    // The other way round the terminal may add what the MCP server did not
    // need; from then on both leave it as it is.
    std::fs::remove_dir_all(&cache).unwrap();
    server();
    terminal();
    let before = files(&cache);
    server();
    terminal();
    assert!(files(&cache) == before, "the cache changes on every change of channel");
}
