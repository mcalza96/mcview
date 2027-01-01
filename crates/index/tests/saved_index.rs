//! `Index::with_saved` answers from the last complete index without looking
//! at the tree, writes nothing, and gives no answer when a part of it is
//! missing, damaged or from another config. No snapshot is kept on Windows
//! (there is no tree stamp to trust), so there it never answers.

mod common;
use common::{fixture, Dir};

use mcview_index::{freshness, Freshness, Index};
use std::path::{Path, PathBuf};

const PACK: &str = ".mcview/cache/pack.frm";
const META: &str = ".mcview/tree.meta";

fn project(name: &str) -> (Dir, PathBuf) {
    let dir = fixture(name);
    std::fs::create_dir_all(dir.join("src")).expect("mkdir");
    std::fs::write(dir.join("src/store.rs"), "pub fn load() -> u8 { 1 }\n").expect("write");
    std::fs::write(
        dir.join("src/screen.rs"),
        "use crate::store::load;\npub fn paint() -> u8 { load() }\n",
    )
    .expect("write");
    let cfg = dir.join("mcview.toml");
    std::fs::write(
        &cfg,
        "[project]\nname = \"fixture\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src\"]\nproduct_dirs = [\"src\"]\n",
    )
    .expect("write");
    assert_eq!(Index::reindex(&cfg).expect("reindex").symbols, 2);
    (dir, cfg)
}

fn saved_symbols(cfg: &Path) -> Option<usize> {
    Index::with_saved(cfg, |index| index.views_graph().symbols.len())
}

fn state(dir: &Path) -> Vec<(Vec<u8>, std::time::SystemTime)> {
    [PACK, META]
        .iter()
        .map(|f| {
            let p = dir.join(f);
            let at = std::fs::metadata(&p).expect("meta").modified().expect("mtime");
            (std::fs::read(&p).expect("bytes"), at)
        })
        .collect()
}

fn add_symbol(dir: &Path) {
    std::fs::write(
        dir.join("src/store.rs"),
        "pub fn load() -> u8 { 1 }\npub fn erase() -> u8 { 0 }\n",
    )
    .expect("edit");
}

#[cfg(unix)]
#[test]
fn it_answers_with_what_was_stored_and_writes_nothing() {
    let (dir, cfg) = project("saved-answers");
    assert_eq!(freshness(&cfg), Freshness::Current);
    assert_eq!(saved_symbols(&cfg), Some(2));
    add_symbol(&dir);
    let before = state(&dir);
    assert_eq!(freshness(&cfg), Freshness::Stale);
    assert_eq!(saved_symbols(&cfg), Some(2), "the new symbol is not in it yet");
    let users = Index::with_saved(&cfg, |index| {
        let brief = index.orient_with("src/store.rs", false).expect("orients");
        index.generated_files();
        serde_json::to_value(&brief).expect("json")["symbols"].clone()
    });
    assert_eq!(users, Some(serde_json::json!(1)));
    assert_eq!(state(&dir), before, "nothing was written");
    // The ordinary way of opening keeps answering with the tree of now.
    let mut index = Index::open(&cfg).expect("opens");
    assert_eq!(index.views_graph().symbols.len(), 3);
}

#[test]
fn it_gives_no_answer_when_it_is_not_whole_or_not_ours() {
    let (dir, cfg) = project("saved-none");
    assert_eq!(saved_symbols(&cfg).is_some(), cfg!(unix));
    let pack = std::fs::read(dir.join(PACK)).expect("pack");
    let half = &pack[..pack.len() / 2];
    for damaged in [half, b"not a pack".as_slice(), b"".as_slice()] {
        std::fs::write(dir.join(PACK), damaged).expect("damage");
        assert_eq!(saved_symbols(&cfg), None);
    }
    std::fs::remove_file(dir.join(PACK)).expect("remove");
    assert_eq!(saved_symbols(&cfg), None);
    std::fs::write(dir.join(PACK), &pack).expect("restore");
    assert_eq!(saved_symbols(&cfg).is_some(), cfg!(unix));

    let text = std::fs::read_to_string(&cfg).expect("toml");
    std::fs::write(&cfg, format!("{text}# other\n")).expect("config");
    assert_eq!(saved_symbols(&cfg), None, "the config changed");
    std::fs::write(&cfg, text).expect("config");

    std::fs::write(dir.join(META), b"not a snapshot").expect("damage");
    assert_eq!(saved_symbols(&cfg), None);
    assert_eq!(freshness(&cfg), Freshness::Unknown);
}

#[test]
fn renewing_leaves_it_current_and_whole() {
    let (dir, cfg) = project("saved-renew");
    add_symbol(&dir);
    Index::renew(&cfg).expect("renews");
    if cfg!(unix) {
        assert_eq!(freshness(&cfg), Freshness::Current);
        assert_eq!(saved_symbols(&cfg), Some(3));
        // Nothing left to do: a second time writes nothing.
        let before = state(&dir);
        Index::renew(&cfg).expect("renews");
        assert_eq!(state(&dir), before);
        // Current but without its graph is completed too.
        let whole = std::fs::read(dir.join(PACK)).expect("pack");
        add_symbol_file(&dir);
        drop(Index::open(&cfg).expect("opens without asking for the graph"));
        assert_ne!(std::fs::read(dir.join(PACK)).expect("pack"), whole);
        assert_eq!(saved_symbols(&cfg), None);
        Index::renew(&cfg).expect("renews");
        assert_eq!(saved_symbols(&cfg), Some(4));
    }
    assert_eq!(
        Index::open(&cfg).expect("opens").views_graph().symbols.len(),
        if cfg!(unix) { 4 } else { 3 }
    );
}

fn add_symbol_file(dir: &Path) {
    std::fs::write(dir.join("src/extra.rs"), "pub fn more() -> u8 { 3 }\n").expect("write");
}
