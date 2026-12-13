//! Espejo de `graph/paths.py`: un camino RAÍZ→SUMIDERO por raíz que
//! llega (el más corto, caminando hacia atrás desde el sumidero) y las
//! guardas descubiertas (a quién llaman los del camino sin estar en él).
//!
//! Orden de expansión fijado y declarado: sumideros ordenados, vecinos
//! ordenados (igual que Python, que ordena ambos extremos). Sin `HashSet`
//! en ningún camino que afecte salidas: todo `BTreeSet`/`BTreeMap`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::Graph;

fn incoming(edges: &BTreeMap<String, BTreeSet<String>>) -> BTreeMap<String, BTreeSet<String>> {
    let mut inv: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (o, ds) in edges {
        for d in ds {
            inv.entry(d.clone()).or_default().insert(o.clone());
        }
    }
    inv
}

/// Un camino RAÍZ→SUMIDERO por raíz que llega, el más corto (BFS hacia
/// atrás desde los sumideros). `top` acota el largo del camino en nodos,
/// como en Python.
pub fn paths_to(
    graph: &Graph,
    sinks: &BTreeSet<String>,
    roots: &BTreeSet<String>,
    top: usize,
) -> Vec<Vec<String>> {
    let inv = incoming(&graph.edges);
    let mut seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for s in sinks.iter() {
        seen.insert(s.clone(), vec![s.clone()]);
        queue.push_back(s.clone());
    }
    let mut halladas: BTreeSet<String> = BTreeSet::new();
    let mut paths: Vec<Vec<String>> = Vec::new();
    while let Some(n) = queue.pop_front() {
        let cur = seen[&n].clone();
        if cur.len() > top {
            continue;
        }
        if let Some(previos) = inv.get(&n) {
            for prev in previos {
                if seen.contains_key(prev) {
                    continue;
                }
                let mut camino = vec![prev.clone()];
                camino.extend(cur.iter().cloned());
                seen.insert(prev.clone(), camino.clone());
                if roots.contains(prev) && !halladas.contains(prev) {
                    halladas.insert(prev.clone());
                    paths.push(camino);
                }
                queue.push_back(prev.clone());
            }
        }
    }
    paths
}

/// Una guarda descubierta: un nodo que los del camino LLAMAN sin estar
/// en él (el guardián es hermano, no corte). `fraccion` = caminos que lo
/// tocan / caminos totales.
#[derive(Debug, Clone, PartialEq)]
pub struct Guard {
    pub id: String,
    pub name: String,
    pub loc: String,
    pub fraccion: f64,
    pub en: usize,
    pub from: usize,
}

/// Nodos que los caminos al sumidero llaman sin pisar, sobre el umbral.
/// Orden total declarado: `(-fraccion, loc, id)`, igual que Python.
pub fn discovered_guards(
    graph: &Graph,
    paths: &[Vec<String>],
    threshold: f64,
) -> Vec<Guard> {
    if paths.is_empty() {
        return Vec::new();
    }
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    let sinks: BTreeSet<&String> = paths.iter().map(|c| c.last().expect("camino no vacío")).collect();
    for c in paths {
        let en_camino: BTreeSet<&String> = c.iter().collect();
        let mut vecinos: BTreeSet<&String> = BTreeSet::new();
        for n in &c[..c.len() - 1] {
            if let Some(ds) = graph.edges.get(n) {
                vecinos.extend(ds.iter());
            }
        }
        for v in vecinos {
            if sinks.contains(v) || en_camino.contains(v) {
                continue;
            }
            *count.entry(v.clone()).or_insert(0) += 1;
        }
    }
    let total = paths.len();
    let mut out: Vec<Guard> = count
        .into_iter()
        .filter(|(_, v)| *v as f64 / total as f64 >= threshold)
        .map(|(id, v)| {
            let s = &graph.symbols[&id];
            Guard {
                id: id.clone(),
                name: s.name.clone(),
                loc: s.loc(),
                fraccion: v as f64 / total as f64,
                en: v,
                from: total,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.fraccion
            .partial_cmp(&a.fraccion)
            .expect("fracción finita")
            .then(a.loc.cmp(&b.loc))
            .then(a.id.cmp(&b.id))
    });
    out
}
