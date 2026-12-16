//! T-RUST-19E locks: the packed cache (`pack.frm`) + closing sweep.
//!
//! All four tests drive only surface that exists on main too (the
//! `mcview-extract` binary, `DiskCache::new/get/put`, `cache_key`,
//! `cache_dir`) plus the filesystem. On main every one fails by assertion:
//! main never writes a pack, never deletes stale entries, and its
//! thread-shared tmp file tears under concurrent writers.

use mcview_extract::cache::{cache_dir, cache_key, DiskCache};
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    let exe = std::env::current_exe().expect("test executable path");
    let mut dir: Option<&Path> = exe.parent();
    for _ in 0..8 {
        let Some(d) = dir else { break };
        let cand = d.join(format!("mcview-extract{}", std::env::consts::EXE_SUFFIX));
        if cand.is_file() {
            return cand;
        }
        dir = d.parent();
    }
    panic!("mcview-extract binary not found above {}", exe.display());
}

fn temp_project(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mcview-cache-compact-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    for (rel, body) in [
        ("src/a.rs", "pub fn alfa() {}\n"),
        ("src/b.rs", "pub fn beta() {}\n"),
    ] {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdirs");
        std::fs::write(&p, body).expect("write fixture file");
    }
    dir
}

fn run(root: &Path, envs: &[(&str, &str)]) -> Vec<u8> {
    let out = Command::new(bin())
        .arg(root)
        .envs(envs.iter().copied())
        .output()
        .expect("run mcview-extract");
    assert_eq!(
        out.status.code(),
        Some(0),
        "mcview-extract fails: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn pack_path(root: &Path) -> PathBuf {
    cache_dir(root).join(mcview_extract::cache::PACK_NAME)
}

/// Keys inside the pack, via `python3` (gzip+framing live outside the
/// crate's API on purpose: the test pins the on-disk contract, not a
/// helper). Understands the binary frame (`MCVPACK1`, retorno-2) and the
/// legacy 19E JSON object.
fn pack_keys(root: &Path) -> Vec<String> {
    let out = Command::new("python3")
        .arg("-c")
        .arg("import gzip,json,struct,sys\ndata=open(sys.argv[1],'rb').read()\nraw=data\ntry:\n raw=gzip.decompress(data)\nexcept Exception:\n pass\nmagic=b'MCVPACK1'\nks=[]\nif raw[:8]==magic:\n n=struct.unpack('<I',raw[8:12])[0]\n p=12\n for _ in range(n):\n  kl=struct.unpack('<I',raw[p:p+4])[0]\n  p+=4\n  ks.append(raw[p:p+kl].decode())\n  p+=kl\n  vl=struct.unpack('<I',raw[p:p+4])[0]\n  p+=4\n  p+=vl\nelse:\n ks=list(json.loads(raw).keys())\nprint('\\n'.join(sorted(ks)))")
        .arg(pack_path(root))
        .output()
        .expect("run python3");
    assert!(
        out.status.success(),
        "pack must gunzip and parse as a JSON object: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() {
        Vec::new()
    } else {
        text.lines().map(|l| l.to_owned()).collect()
    }
}

fn live_keys(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.join("src")];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let rel = p
                    .strip_prefix(root)
                    .expect("under root")
                    .to_string_lossy()
                    .replace('\\', "/");
                let bytes = std::fs::read(&p).expect("read fixture");
                out.push(cache_key(&bytes, &rel));
            }
        }
    }
    out.sort();
    out
}

/// Candado 1 (T2): concurrent writers (MCP+CLI threads on one `DiskCache`)
/// never surface a torn value: every observed read is one whole write (or
/// a miss), and the final state equals one of the writes. The reader
/// samples both the entry (`get`) and main's shared tmp file
/// (`.tmp-<pid>-<key>`, derived from this process's own pid): on main all
/// writers truncate+rewrite that one file, so a racing reader deterministi-
/// cally catches a partial mix and the assertion fires. The fixed code
/// keeps entries in memory behind a mutex and never creates that tmp path,
/// so the reader only ever sees whole writes.
#[test]
fn concurrent_puts_keep_cache_legible() {
    use std::sync::{Arc, Barrier};
    use std::sync::atomic::{AtomicUsize, Ordering};
    const WRITERS: usize = 4;
    const ROUNDS: usize = 150;
    const PAYLOAD: usize = 512 * 1024;
    const READS: usize = 30_000;

    let root = temp_project("race");
    let cache = Arc::new(DiskCache::new(&root));
    let key = cache_key(b"contended", "src/a.rs");
    let a = "A".repeat(PAYLOAD);
    let b = "B".repeat(PAYLOAD);
    // Main's tmp path for this process+key (the fixed code never makes it).
    let tmp = cache_dir(&root).join(format!(".tmp-{}-{key}", std::process::id()));

    // Rendezvous so all writers collide instead of serializing by chance.
    let start = Arc::new(Barrier::new(WRITERS + 1));
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let bad = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for w in 0..WRITERS {
        let (cache, start, done, key, a, b) = (
            Arc::clone(&cache),
            Arc::clone(&start),
            Arc::clone(&done),
            key.clone(),
            a.clone(),
            b.clone(),
        );
        handles.push(std::thread::spawn(move || {
            let mine = if w % 2 == 0 { &a } else { &b };
            start.wait();
            for _ in 0..ROUNDS {
                cache.put(&key, mine);
                if done.load(Ordering::SeqCst) {
                    break;
                }
            }
        }));
    }
    let is_whole = |v: &str| v == a || v == b;
    let mut checked = 0usize;
    start.wait();
    for _ in 0..READS {
        // Entry read: any Some(_) must be a whole write.
        if let Some(v) = cache.get(&key) {
            if !is_whole(&v) {
                if bad.fetch_add(1, Ordering::SeqCst) < 3 {
                    eprintln!("torn entry: {} bytes", v.len());
                }
                break;
            }
        }
        // Tmp read: while a writer is mid-write this is a partial mix.
        if let Ok(bytes) = std::fs::read(&tmp) {
            let v = String::from_utf8_lossy(&bytes).into_owned();
            if !is_whole(&v) {
                if bad.fetch_add(1, Ordering::SeqCst) < 3 {
                    eprintln!("torn tmp: {} bytes", v.len());
                }
                break;
            }
        }
        checked += 1;
    }
    done.store(true, Ordering::SeqCst);
    for h in handles {
        h.join().expect("writer joins");
    }
    assert!(checked > 0, "the reader sampled nothing");
    assert_eq!(
        bad.load(Ordering::SeqCst),
        0,
        "concurrent puts surfaced a torn value"
    );
    let last = cache.get(&key).expect("key present after the race");
    assert!(
        last == a || last == b,
        "final cache state is neither write: {} bytes",
        last.len()
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Candado 2 (T2): `MCVIEW_EXTRACT_NO_CACHE=1` neither reads nor touches
/// the cache — the pack it finds stays byte-identical and no entry is
/// created. (The first assertion is the red-on-main one: main writes no
/// pack, so it fails there with "no pack after an enabled run".)
#[test]
fn no_cache_run_leaves_pack_untouched() {
    let root = temp_project("nocache");
    let warm = run(&root, &[]);
    let pack = pack_path(&root);
    assert!(pack.is_file(), "an enabled run writes the pack");
    let before = std::fs::read(&pack).expect("read pack");

    std::fs::write(root.join("src/b.rs"), "pub fn beta2() {}\n").expect("edit one file");
    let uncached = run(&root, &[("MCVIEW_EXTRACT_NO_CACHE", "1")]);
    let oracle = run(&root, &[("MCVIEW_EXTRACT_NO_CACHE", "1")]);
    assert_eq!(uncached, oracle, "disabled runs are deterministic");
    assert_ne!(uncached, warm, "a disabled run re-extracts, it never reads stale cache");
    assert_eq!(
        std::fs::read(&pack).expect("read pack after"),
        before,
        "a disabled run must not rewrite the pack"
    );
    assert!(
        !root.join(".mcview").exists()
            || std::fs::read_dir(cache_dir(&root))
                .expect("cache dir")
                .filter(|e| e.as_ref().is_ok_and(|e| {
                    e.file_name().to_string_lossy().ends_with(".json")
                }))
                .count()
                == 0,
        "a disabled run creates no per-file entries"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Candado 3 (T2): a corrupt pack (garbage bytes) or an old-format one is
/// discarded wholesale and regenerated — the run succeeds with oracle
/// output and the pack parses again afterwards. On main the planted
/// garbage sits untouched, so "the pack parses after the run" fails.
#[test]
fn corrupt_pack_is_discarded_and_regenerated() {
    let root = temp_project("corrupt");
    let oracle = run(&root, &[("MCVIEW_EXTRACT_NO_CACHE", "1")]);
    assert_eq!(run(&root, &[]), oracle, "warm cached == uncached oracle");

    std::fs::write(pack_path(&root), b"this is not gzip, just garbage bytes {{{")
        .expect("plant garbage pack");
    let after = run(&root, &[]);
    assert_eq!(after, oracle, "a corrupt pack must fall back to extraction");
    // …and the run heals the pack (this assertion is red on main: the
    // garbage file is still there, it never parses).
    let keys = pack_keys(&root);
    assert_eq!(keys, live_keys(&root), "regenerated pack holds exactly the live keys");
    assert_eq!(run(&root, &[]), oracle, "warm again after healing");
    let _ = std::fs::remove_dir_all(&root);
}

/// T0 + aceptación 1: after two versions back to back, zero entries from
/// the old one survive — neither legacy per-file entries from another
/// extractor build nor keys for files that no longer exist. On main the
/// planted files sit untouched, so "no legacy entries remain" fails.
#[test]
fn sweep_drops_old_version_and_orphan_entries() {
    let root = temp_project("sweep");
    let _ = run(&root, &[]);
    assert!(pack_path(&root).is_file(), "an enabled run writes the pack");

    // Simulate "another extractor version": legacy per-file entries whose
    // middle segment is a foreign code hash, plus one for changed content.
    let dir = cache_dir(&root);
    let foreign = format!(
        "{}-{}-{}",
        "0".repeat(64),
        "f".repeat(64),
        "abcdef0123456789"
    );
    std::fs::write(dir.join(format!("{foreign}.json")), "{\"stale\": true}")
        .expect("plant foreign legacy entry");
    // …and an orphan inside the current build: a file that exists now…
    std::fs::write(root.join("src/ghost.rs"), "pub fn fantasma() {}\n").expect("add ghost");
    let _ = run(&root, &[]);
    assert!(
        pack_keys(&root).len() == live_keys(&root).len(),
        "pack tracks the live set while the ghost exists"
    );
    // …then vanishes before the next run.
    std::fs::remove_file(root.join("src/ghost.rs")).expect("delete ghost");
    let out = run(&root, &[]);
    let oracle = run(&root, &[("MCVIEW_EXTRACT_NO_CACHE", "1")]);
    assert_eq!(out, oracle, "output stays oracle-clean through the sweep");

    let leftovers: Vec<String> = std::fs::read_dir(&dir)
        .expect("cache dir")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "no legacy per-file entries survive the sweep: {leftovers:?}"
    );
    assert_eq!(
        pack_keys(&root),
        live_keys(&root),
        "the pack holds exactly the live keys: no foreign, no orphan"
    );
    let _ = std::fs::remove_dir_all(&root);
}
