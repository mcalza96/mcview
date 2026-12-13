//! Espejo de `graph/markov.py`: la cadena donde el sistema DECIDE.
//!
//! `transitions` normaliza por fila el reparto de referencias; los seams
//! quedan FUERA por defecto (un 1.0 escrito a mano no es una
//! probabilidad); `expected_visits` itera hasta que deja de moverse en vez
//! de invertir (sin numpy en el camino principal); `decisions` ordena por
//! cuánto flujo decide cada nodo; `forks` afirma lo demostrable (llamadas
//! en ramas distintas del mismo condicional).
//!
//! Órdenes fijados y declarados (Python los deja al orden de inserción,
//! que sigue el `os.walk` del árbol):
//! * ramas empatadas en probabilidad: `(-p, destino)`;
//! * decisiones empatadas en peso: `(-peso, id)`;
//! * `forks`: `(id, condicional)`.
//! * la acumulación flotante de `expected_visits` itera en orden canónico
//!   (`BTreeMap`): sumar en orden de dict ya dio una clase de bug en
//!   `check_determinism`, no se reintroduce.
//!
//! `annotate_with_runtime` queda fuera declarado: ningún consumidor actual
//! del crate lo necesita (lo usa `views/decisions.py`, que este ticket no
//! toca).

use std::collections::{BTreeMap, BTreeSet};

use crate::Graph;

pub const TOLERANCE: f64 = 1e-9;
pub const MAX_PASSES: usize = 200;

/// Los pares `(i, j)` que un literal emparejado unió: derivación única,
/// leída del proyecto (el grafo interno guarda los seams; en un proyecto
/// simple están vacíos, igual que `applied_seams` en Python).
pub fn seam_pairs(graph: &Graph) -> BTreeSet<(String, String)> {
    graph.seams.clone()
}

/// `{i: [(j, P(i→j)), …]}`: la fila de la matriz, normalizada.
/// Los seams quedan fuera por defecto (se leen del grafo, igual que
/// Python los lee del proyecto); pasar `Some(set())` vacío los mete.
/// Restringido al subgrafo si llega `inside`.
pub fn transitions(
    graph: &Graph,
    inside: Option<&BTreeSet<String>>,
    seams: Option<&BTreeSet<(String, String)>>,
) -> BTreeMap<String, Vec<(String, f64)>> {
    let owned;
    let seams: &BTreeSet<(String, String)> = match seams {
        Some(s) => s,
        None => {
            owned = seam_pairs(graph);
            &owned
        }
    };
    transitions_inner(graph, inside, seams)
}

fn transitions_inner(
    graph: &Graph,
    inside: Option<&BTreeSet<String>>,
    seams: &BTreeSet<(String, String)>,
) -> BTreeMap<String, Vec<(String, f64)>> {
    let mut raw: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for ((i, j), w) in &graph.weights {
        if let Some(dentro) = inside {
            if !dentro.contains(i) || !dentro.contains(j) {
                continue;
            }
        }
        if i == j || seams.contains(&(i.clone(), j.clone())) {
            continue;
        }
        *raw.entry(i.clone()).or_default().entry(j.clone()).or_insert(0.0) += *w;
    }
    let mut out: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
    for (i, ds) in &raw {
        let total: f64 = ds.values().sum();
        if total <= 0.0 {
            continue;
        }
        let mut ramas: Vec<(String, f64)> =
            ds.iter().map(|(j, w)| (j.clone(), w / total)).collect();
        ramas.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .expect("probabilidad finita")
                .then(a.0.cmp(&b.0))
        });
        out.insert(i.clone(), ramas);
    }
    out
}

/// Cuántas veces se espera pasar por cada nodo partiendo de la entrada.
/// La cadena es absorbente: en cada paso el flujo continúa con
/// probabilidad `damping`. Itera hasta que deja de moverse.
pub fn expected_visits(
    p: &BTreeMap<String, Vec<(String, f64)>>,
    entry: &BTreeSet<String>,
    damping: f64,
) -> BTreeMap<String, f64> {
    let mut visits: BTreeMap<String, f64> =
        entry.iter().map(|e| (e.clone(), 1.0)).collect();
    let mut front: BTreeMap<String, f64> = visits.clone();
    for _ in 0..MAX_PASSES {
        let mut nxt: BTreeMap<String, f64> = BTreeMap::new();
        for (i, mass) in &front {
            if let Some(ramas) = p.get(i) {
                for (j, prob) in ramas {
                    *nxt.entry(j.clone()).or_insert(0.0) += mass * prob * damping;
                }
            }
        }
        let movement: f64 = nxt.values().sum();
        if movement < TOLERANCE {
            break;
        }
        for (j, v) in &nxt {
            *visits.entry(j.clone()).or_insert(0.0) += *v;
        }
        front = nxt;
    }
    visits
}

/// Un nodo donde el flujo SE ABRE de verdad: dos o más ramas y la mayor
/// por debajo del umbral. Ordenado por cuánto flujo decide (`visitas ×
/// apertura`), con desempate canónico por id.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub id: String,
    pub branches: Vec<(String, f64)>,
    pub largest: f64,
    pub weight: f64,
}

pub fn decisions(
    p: &BTreeMap<String, Vec<(String, f64)>>,
    visits: &BTreeMap<String, f64>,
    threshold: f64,
    min_branches: usize,
) -> Vec<Decision> {
    let mut out: Vec<Decision> = Vec::new();
    for (i, ramas) in p {
        if ramas.len() < min_branches || ramas[0].1 >= threshold {
            continue;
        }
        out.push(Decision {
            id: i.clone(),
            branches: ramas.clone(),
            largest: ramas[0].1,
            weight: visits.get(i).copied().unwrap_or(0.0) * (1.0 - ramas[0].1),
        });
    }
    out.sort_by(|a, b| {
        b.weight
            .partial_cmp(&a.weight)
            .expect("peso finito")
            .then(a.id.cmp(&b.id))
    });
    out
}

/// Una bifurcación demostrable: llamadas en ramas DISTINTAS del mismo
/// condicional. Sin probabilidad: saber que hay dos alternativas no dice
/// con qué frecuencia se toma cada una.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkOption {
    pub branch: String,
    pub targets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fork {
    pub id: String,
    pub conditional: String,
    pub options: Vec<ForkOption>,
}

pub fn forks(graph: &Graph, inside: Option<&BTreeSet<String>>) -> Vec<Fork> {
    let mut out: Vec<Fork> = Vec::new();
    for (sid, calls) in &graph.call_order {
        if let Some(dentro) = inside {
            if !dentro.contains(sid) {
                continue;
            }
        }
        let file = graph.symbols[sid].file.clone();
        let mut by_cond: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
        for (line, target) in calls {
            if let Some(dentro) = inside {
                if !dentro.contains(target) {
                    continue;
                }
            }
            let mark = match graph.branches.get(&format!("{file}:{line}")) {
                Some(m) => m,
                None => continue,
            };
            // `partition("#")`: parte por el primer `#`; una marca sin
            // `#` (no la produce la extracción) deja rama vacía.
            let (cond, branch) = match mark.split_once('#') {
                Some((c, r)) => (c, r),
                None => (mark.as_str(), ""),
            };
            by_cond
                .entry(cond.to_string())
                .or_default()
                .entry(branch.to_string())
                .or_default()
                .insert(target.clone());
        }
        for (cond, ramas) in &by_cond {
            if ramas.len() < 2 {
                continue;
            }
            out.push(Fork {
                id: sid.clone(),
                conditional: format!("{file}:{cond}"),
                options: ramas
                    .iter()
                    .map(|(r, ds)| ForkOption {
                        branch: r.clone(),
                        targets: ds.iter().cloned().collect(),
                    })
                    .collect(),
            });
        }
    }
    out
}
