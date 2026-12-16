//! Medición temporal de T-RUST-19BF (no se entrega): arma el grafo desde los
//! hechos del índice y vuelca conteos y conjuntos para comparar antes/después
//! sobre el MISMO pack de hechos.
//!
//! Uso: `medir_19bf <mcview.toml> [prefijo-de-dump]`

use std::collections::BTreeSet;
use std::path::PathBuf;

fn main() {
    let config = std::env::args()
        .nth(1)
        .expect("uso: medir_19bf <mcview.toml> [prefijo-de-dump]");
    let prefijo = std::env::args().nth(2);
    eprintln!("[19bf] abriendo índice {config}");
    let mut idx = mcview_index::Index::open(&PathBuf::from(&config)).expect("abre el índice");
    let facts = idx.facts().clone();
    let cfg = idx.config().clone();
    eprintln!(
        "[19bf] {} archivos con hechos; construyendo grafo",
        facts.len()
    );
    let g = mcview_graph::build(&facts, &cfg);
    eprintln!("[19bf] grafo listo; contando");
    let vacio: BTreeSet<String> = BTreeSet::new();
    let mut edges = 0usize;
    let mut strong = 0usize;
    let mut weak = 0usize;
    let mut strong_lines: Vec<String> = Vec::new();
    let mut edge_lines: Vec<String> = Vec::new();
    for (src, dsts) in &g.edges {
        let st = g.strong_edges.get(src).unwrap_or(&vacio);
        for dst in dsts {
            edges += 1;
            edge_lines.push(format!("{src}\t{dst}"));
            if st.contains(dst) {
                strong += 1;
                strong_lines.push(format!("{src}\t{dst}"));
            } else {
                weak += 1;
            }
        }
    }
    let niveles = g.levels();
    let dead = niveles.get("DEAD_CANDIDATE").cloned().unwrap_or_default();
    println!(
        "symbols={} edges={} strong={} weak={} dead={}",
        g.symbols.len(),
        edges,
        strong,
        weak,
        dead.len()
    );
    if let Some(p) = prefijo {
        strong_lines.sort();
        edge_lines.sort();
        std::fs::write(format!("{p}.dead"), dead.iter().map(|s| format!("{s}\n")).collect::<String>())
            .expect("dump dead");
        std::fs::write(format!("{p}.strong"), strong_lines.join("\n")).expect("dump strong");
        std::fs::write(format!("{p}.edges"), edge_lines.join("\n")).expect("dump edges");
    }
    // Depuración puntual: tercer argumento = filtro de id; imprime aristas
    // entrantes/salientes, dueño y traits de los símbolos que lo contienen.
    if let Some(filtro) = std::env::args().nth(3) {
        for (src, dsts) in &g.edges {
            for dst in dsts {
                if dst.contains(&filtro) || src.contains(&filtro) {
                    let st = g.strong_edges.get(src).is_some_and(|s| s.contains(dst));
                    println!("EDGE {src} -> {dst} strong={st}");
                }
            }
        }
        for (sid, d) in &g.dueno {
            if sid.contains(&filtro) {
                println!("DUENO {sid} = {d}");
            }
        }
        for (sid, ts) in &g.impl_traits {
            if sid.contains(&filtro) {
                println!("TRAITS {sid} = {ts:?}");
            }
        }
    }
}
