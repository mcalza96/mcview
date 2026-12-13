//! Live-index timing probe (T-RUST-10B bench): open the index once,
//! then answer repeated queries in-process. This is the embedder/MCP
//! shape — the point of the library — timed end to end.
//!
//! Usage: live_query <mcview.toml> <orient-target> [queries]
//! Prints one JSON line: open ms, best orient-query ms, census ms,
//! duplicates ms (first, i.e. uncached-in-process) and duplicate counts.

use std::path::Path;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("uso: live_query <mcview.toml> <target> [queries]");
        std::process::exit(2);
    }
    let config = Path::new(&args[1]);
    let target = &args[2];
    let queries: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(5);

    let t0 = Instant::now();
    let mut index = mcview_index::Index::open(config).expect("open index");
    let open_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let mut best = f64::INFINITY;
    let mut first_ms = 0.0f64;
    for i in 0..queries.max(1) {
        let t = Instant::now();
        let brief = index.orient(target).expect("orient target must resolve");
        assert!(!brief.target.is_empty());
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if i == 0 {
            first_ms = ms;
        }
        best = best.min(ms);
    }

    let t = Instant::now();
    let census = index.census();
    let census_ms = t.elapsed().as_secs_f64() * 1000.0;

    let t = Instant::now();
    let dups = index.duplicates().clone();
    let duplicates_ms = t.elapsed().as_secs_f64() * 1000.0;

    println!(
        "{}",
        serde_json::json!({
            "open_ms": open_ms,
            "queries": queries,
            "query_ms_min": best,
            "first_query_ms": first_ms,
            "census_ms": census_ms,
            "duplicates_ms": duplicates_ms,
            "symbols": census.symbols,
            "files": census.files,
            "duplicates": {
                "analizadas": dups.analizadas,
                "blocks": dups.blocks,
                "type12": dups.type12.len(),
                "type3": dups.type3.len(),
            },
        })
    );
}
