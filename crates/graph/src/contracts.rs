//! Espejo de `graph/contracts.py`: el candado sobre una CONEXIÓN.
//!
//! La primitiva es una sola: quitar los nodos que garantizan la conexión
//! y preguntar si el sumidero sigue alcanzable. Tres clases (`crosses`,
//! `requires`, `cannot_reach`) difieren solo en qué se quita; el veredicto
//! se decide sobre el grafo fuerte y lo ambiguo solo marca SOSPECHA.
//!
//! Orden de expansión fijado y declarado: Python itera `set`s (origen,
//! vecinos) cuyo orden depende de la semilla de hash; aquí todo se expande
//! ordenado, así el camino testigo es el más corto lexicográficamente
//! menor. Sobre el corpus de paridad ambos coinciden (medido en el
//! reporte de T-RUST-03D).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::Graph;

pub const PASS: &str = "PASS";
pub const BROKEN: &str = "BROKEN";
pub const SUSPECT: &str = "SUSPECT";
pub const EMPTY: &str = "EMPTY";

/// Las tres clases de contrato. `parse` rechaza lo desconocido igual que
/// el `ValueError` de Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Crosses,
    Requires,
    CannotReach,
}

impl Kind {
    pub fn parse(kind: &str) -> Result<Kind, String> {
        match kind {
            "crosses" => Ok(Kind::Crosses),
            "requires" => Ok(Kind::Requires),
            "cannot_reach" => Ok(Kind::CannotReach),
            otro => Err(format!("unknown contract kind: {otro}")),
        }
    }
}

/// Quién tiene una arista hacia el objetivo (la relación de HERMANOS: el
/// guardián no está en el camino, lo llama quien sí está).
pub fn callers_of(
    edges: &BTreeMap<String, BTreeSet<String>>,
    target: &BTreeSet<String>,
) -> BTreeSet<String> {
    edges
        .iter()
        .filter(|(_, ds)| ds.iter().any(|d| target.contains(d)))
        .map(|(o, _)| o.clone())
        .collect()
}

/// El camino más corto `src`→`dst` evitando `without`, o `None` si no lo
/// hay. Devuelve el camino (no un booleano) porque el hallazgo de un
/// candado roto ES el bypass, con su evidencia.
pub fn reaches(
    edges: &BTreeMap<String, BTreeSet<String>>,
    src: &BTreeSet<String>,
    dst: &BTreeSet<String>,
    without: &BTreeSet<String>,
) -> Option<Vec<String>> {
    let origin: Vec<String> = src.iter().filter(|s| !without.contains(*s)).cloned().collect();
    let sink: BTreeSet<&String> = dst.iter().filter(|d| !without.contains(*d)).collect();
    if origin.is_empty() || sink.is_empty() {
        return None;
    }
    let mut prev: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    for d in &origin {
        prev.insert(d.clone(), None);
        queue.push_back(d.clone());
    }
    while let Some(n) = queue.pop_front() {
        if sink.contains(&n) {
            let mut path = vec![n.clone()];
            while let Some(Some(p)) = prev.get(path.last().expect("camino no vacío")).cloned() {
                path.push(p);
            }
            path.reverse();
            return Some(path);
        }
        if let Some(siguientes) = edges.get(&n) {
            for nxt in siguientes {
                if prev.contains_key(nxt) || without.contains(nxt) {
                    continue;
                }
                prev.insert(nxt.clone(), Some(n.clone()));
                queue.push_back(nxt.clone());
            }
        }
    }
    None
}

/// Un contrato sobre un grafo. Devuelve el camino que lo VIOLA, o `None`
/// si se sostiene. Toda la asimetría entre clases vive en `remove`.
pub fn evaluate(
    edges: &BTreeMap<String, BTreeSet<String>>,
    src: &BTreeSet<String>,
    dst: &BTreeSet<String>,
    kind: Kind,
    guarantee: &BTreeSet<String>,
) -> Option<Vec<String>> {
    match kind {
        Kind::CannotReach => reaches(edges, src, dst, &BTreeSet::new()),
        Kind::Crosses => reaches(edges, src, dst, guarantee),
        Kind::Requires => {
            // Quitar también G impide que un camino "pase por" el guardián
            // y cuente como protegido sin haberlo llamado nunca.
            let mut remove = callers_of(edges, guarantee);
            remove.extend(guarantee.iter().cloned());
            reaches(edges, src, dst, &remove)
        }
    }
}

/// El veredicto del contrato en los dos grados de evidencia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub verdict: String,
    pub path: Option<Vec<String>>,
    pub evidence: Option<String>,
    pub why: Option<String>,
}

/// El contrato en ambos grados de evidencia: se decide sobre el grafo
/// fuerte; si ahí se sostiene, se reevalúa sobre el completo y un bypass
/// que solo existe con aristas ambiguas sale SOSPECHOSO sin romper.
pub fn verify(
    graph: &Graph,
    src: &BTreeSet<String>,
    dst: &BTreeSet<String>,
    kind: Kind,
    guarantee: &BTreeSet<String>,
) -> Verdict {
    verify_edges(&graph.strong_edges, &graph.edges, src, dst, kind, guarantee)
}

/// The same verdict over explicit edge maps (T-RUST-07C: the locks view
/// works over the exported views graph, which carries both maps as
/// sorted lists; `verify` delegates here so there is one verdict logic).
pub fn verify_edges(
    strong: &BTreeMap<String, BTreeSet<String>>,
    full: &BTreeMap<String, BTreeSet<String>>,
    src: &BTreeSet<String>,
    dst: &BTreeSet<String>,
    kind: Kind,
    guarantee: &BTreeSet<String>,
) -> Verdict {
    if dst.is_empty() {
        return Verdict {
            verdict: EMPTY.to_string(),
            path: None,
            evidence: None,
            why: Some("the sink did not resolve to any symbol in the project".to_string()),
        };
    }
    if kind != Kind::CannotReach && guarantee.is_empty() {
        return Verdict {
            verdict: EMPTY.to_string(),
            path: None,
            evidence: None,
            why: Some(
                "the guarantee did not resolve to any symbol in the project".to_string(),
            ),
        };
    }
    // Un contrato cuya garantía SE TRAGA el sumidero siempre pasa sin
    // verificar nada: se rechaza en vez de reportarlo.
    if kind == Kind::Crosses && dst.iter().all(|d| guarantee.contains(d)) {
        return Verdict {
            verdict: EMPTY.to_string(),
            path: None,
            evidence: None,
            why: Some(
                "the guarantee contains the sink: the contract would always pass \
                 without verifying anything. Declare the step BEFORE the sink."
                    .to_string(),
            ),
        };
    }
    if let Some(path) = evaluate(strong, src, dst, kind, guarantee) {
        return Verdict {
            verdict: BROKEN.to_string(),
            path: Some(path),
            evidence: Some("unambiguous".to_string()),
            why: None,
        };
    }
    if let Some(path) = evaluate(full, src, dst, kind, guarantee) {
        return Verdict {
            verdict: SUSPECT.to_string(),
            path: Some(path),
            evidence: Some("ambiguous".to_string()),
            why: Some(
                "only exists if ambiguous-name edges are admitted — it does not \
                 break the contract, but it is where a hole the strong graph \
                 cannot see would be"
                    .to_string(),
            ),
        };
    }
    Verdict {
        verdict: PASS.to_string(),
        path: None,
        evidence: Some("unambiguous".to_string()),
        why: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(pairs: &[(&str, &[&str])]) -> BTreeMap<String, BTreeSet<String>> {
        pairs
            .iter()
            .map(|(o, ds)| (o.to_string(), ds.iter().map(|d| d.to_string()).collect()))
            .collect()
    }

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    /// Candado sobre la primitiva (espejo de `selfcheck/check_contracts.py`):
    /// cada caso trae la respuesta escrita al lado, y los que importan son
    /// los que la formulación anterior contestaba mal.
    #[test]
    fn casos_con_respuesta_conocida() {
        // crosses: el único camino pasa por el cuello → se sostiene.
        let g = edges(&[("R", &["A"]), ("A", &["CHOKE"]), ("CHOKE", &["S"])]);
        assert_eq!(
            evaluate(&g, &set(&["R"]), &set(&["S"]), Kind::Crosses, &set(&["CHOKE"])),
            None
        );
        // crosses: el camino corto cruza pero el largo no (el caso que
        // rompía el muestreo de un camino por raíz).
        let g = edges(&[
            ("R", &["A", "X"]),
            ("A", &["CHOKE"]),
            ("CHOKE", &["S"]),
            ("X", &["Y"]),
            ("Y", &["Z"]),
            ("Z", &["S"]),
        ]);
        assert!(
            evaluate(&g, &set(&["R"]), &set(&["S"]), Kind::Crosses, &set(&["CHOKE"])).is_some()
        );
        // requires: el guardián es hermano, no interpone — no es bypass.
        let g = edges(&[("GET", &["GUARD", "CLIENTE"]), ("CLIENTE", &["S"])]);
        assert_eq!(
            evaluate(&g, &set(&["GET"]), &set(&["S"]), Kind::Requires, &set(&["GUARD"])),
            None
        );
        // requires: una ruta no lo llama.
        let g = edges(&[("GET", &["GUARD", "DB"]), ("OTRA", &["DB"]), ("DB", &["S"])]);
        assert!(
            evaluate(
                &g,
                &set(&["GET", "OTRA"]),
                &set(&["S"]),
                Kind::Requires,
                &set(&["GUARD"])
            )
            .is_some()
        );
        // cannot_reach: hay camino / no lo hay.
        let g = edges(&[("R", &["A"]), ("A", &["S"])]);
        assert!(
            evaluate(&g, &set(&["R"]), &set(&["S"]), Kind::CannotReach, &set(&[])).is_some()
        );
        let g = edges(&[("R", &["A"]), ("B", &["S"])]);
        assert_eq!(
            evaluate(&g, &set(&["R"]), &set(&["S"]), Kind::CannotReach, &set(&[])),
            None
        );
        // kind desconocido se rechaza como el ValueError de Python.
        assert!(Kind::parse("atraviesa").is_err());
    }
}
