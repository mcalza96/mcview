//! Condensación en bloques de `graph/blocks.py`: una cadena lineal donde
//! cada nodo tiene una entrada y una salida es UN hecho. Cuatro cortes
//! (fork probado, confluencia, seam, cambio de lane) y los ciclos puros.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub name: String,
    pub pct: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub weight: f64,
    pub seam: bool,
    pub p: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockNode {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
    pub steps: usize,
    pub pct: f64,
    pub lane: String,
    pub collapsed: bool,
    /// true si el bloque es un ciclo puro sin cabeza.
    pub cycle: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockEdge {
    pub from: String,
    pub to: String,
    pub weight: f64,
    pub seam: bool,
    pub p: Option<f64>,
}

pub fn condense(
    nodes: &[Node],
    edges: &[Edge],
    lane_of: &BTreeMap<String, String>,
    forking: &BTreeSet<String>,
) -> (Vec<BlockNode>, Vec<BlockEdge>) {
    let mut by_id: BTreeMap<&str, &Node> = BTreeMap::new();
    for n in nodes {
        by_id.insert(n.id.as_str(), n);
    }
    let lane = |id: &str| -> String { lane_of.get(id).cloned().unwrap_or_default() };

    let mut out_edges: BTreeMap<&str, Vec<&Edge>> = BTreeMap::new();
    let mut in_edges: BTreeMap<&str, Vec<&Edge>> = BTreeMap::new();
    for a in edges {
        if by_id.contains_key(a.from.as_str()) && by_id.contains_key(a.to.as_str()) {
            out_edges.entry(a.from.as_str()).or_default().push(a);
            in_edges.entry(a.to.as_str()).or_default().push(a);
        }
    }
    let out_len = |id: &str| out_edges.get(id).map(|v| v.len()).unwrap_or(0);
    let in_len = |id: &str| in_edges.get(id).map(|v| v.len()).unwrap_or(0);

    let cuts = |prev: &str, nxt: &str, edge: &Edge| -> bool {
        in_len(nxt) != 1
            || out_len(prev) != 1
            || forking.contains(prev)
            || edge.seam
            || lane(prev) != lane(nxt)
    };

    // Cabezas de bloque: todo lo que no puede ser continuación de nadie.
    let mut heads: Vec<String> = Vec::new();
    for n in nodes {
        let i = &n.id;
        let inbound = in_edges.get(i.as_str());
        let ilen = inbound.map(|v| v.len()).unwrap_or(0);
        if ilen != 1 {
            heads.push(i.clone());
        } else {
            let e = inbound.unwrap()[0];
            if cuts(&e.from, i, e) {
                heads.push(i.clone());
            }
        }
    }

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut blocks: Vec<Vec<String>> = Vec::new();
    let mut of_block: BTreeMap<String, usize> = BTreeMap::new();
    for head in &heads {
        if seen.contains(head) {
            continue;
        }
        let mut chain = vec![head.clone()];
        seen.insert(head.clone());
        let mut current = head.clone();
        while out_len(&current) == 1 {
            let a = out_edges[current.as_str()][0];
            let nxt = a.to.clone();
            if seen.contains(&nxt) || cuts(&current, &nxt, a) {
                break;
            }
            chain.push(nxt.clone());
            seen.insert(nxt.clone());
            current = nxt;
        }
        let k = blocks.len();
        for i in &chain {
            of_block.insert(i.clone(), k);
        }
        blocks.push(chain);
    }

    // Ciclos puros: nada fuera llega a ellos, así que no tienen cabeza.
    let mut cycle_flags: Vec<bool> = vec![false; blocks.len()];
    for n in nodes {
        if !seen.contains(&n.id) {
            of_block.insert(n.id.clone(), blocks.len());
            cycle_flags.push(true);
            blocks.push(vec![n.id.clone()]);
            seen.insert(n.id.clone());
        }
    }

    let mut out_nodes: Vec<BlockNode> = Vec::new();
    for (idx, members) in blocks.iter().enumerate() {
        let head = by_id[members[0].as_str()];
        let tail = by_id[members[members.len() - 1].as_str()];
        out_nodes.push(BlockNode {
            id: format!("block{idx}"),
            name: if members.len() == 1 {
                head.name.clone()
            } else {
                format!("{} → {}", head.name, tail.name)
            },
            members: members.clone(),
            steps: members.len(),
            pct: head.pct,
            lane: lane(&head.id),
            collapsed: members.len() > 1,
            cycle: cycle_flags[idx],
        });
    }

    // Pesos entre bloques: primer valor manda en `p`; weight=max, seam=or.
    let mut weight: Vec<BlockEdge> = Vec::new();
    let mut weight_idx: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for a in edges {
        let (i, j) = match (of_block.get(&a.from), of_block.get(&a.to)) {
            (Some(&i), Some(&j)) => (i, j),
            _ => continue,
        };
        if i == j {
            continue;
        }
        match weight_idx.get(&(i, j)) {
            None => {
                weight_idx.insert((i, j), weight.len());
                weight.push(BlockEdge {
                    from: format!("block{i}"),
                    to: format!("block{j}"),
                    weight: a.weight,
                    seam: a.seam,
                    p: a.p,
                });
            }
            Some(&k) => {
                let prev = &mut weight[k];
                if a.weight > prev.weight {
                    prev.weight = a.weight;
                }
                prev.seam = prev.seam || a.seam;
            }
        }
    }
    (out_nodes, weight)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str) -> Node {
        Node {
            id: id.to_string(),
            name: id.to_string(),
            pct: 0.0,
        }
    }

    #[test]
    fn cadena_lineal_colapsa_y_confluencia_corta() {
        // a -> b -> c -> d, con e -> c (confluencia en c): b no continúa a c.
        let nodes: Vec<Node> = ["a", "b", "c", "d", "e"].iter().map(|i| node(i)).collect();
        let edges: Vec<Edge> = [
            ("a", "b"),
            ("b", "c"),
            ("c", "d"),
            ("e", "c"),
        ]
        .iter()
        .map(|(f, t)| Edge {
            from: f.to_string(),
            to: t.to_string(),
            weight: 1.0,
            seam: false,
            p: None,
        })
        .collect();
        let lanes: BTreeMap<String, String> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|i| (i.to_string(), "L".to_string()))
            .collect();
        let (out, _) = condense(&nodes, &edges, &lanes, &BTreeSet::new());
        let by_name: BTreeMap<&str, &BlockNode> =
            out.iter().map(|b| (b.name.as_str(), b)).collect();
        assert_eq!(
            by_name["a → b"].members,
            vec!["a".to_string(), "b".to_string()],
            "a-b es una cadena de una entrada y una salida"
        );
        assert!(by_name.contains_key("c → d"));
        assert_eq!(by_name["e"].members, vec!["e".to_string()]);
    }

    #[test]
    fn ciclo_puro_queda_como_bloque_propio() {
        let nodes: Vec<Node> = ["x", "y"].iter().map(|i| node(i)).collect();
        let edges: Vec<Edge> = [("x", "y"), ("y", "x")]
            .iter()
            .map(|(f, t)| Edge {
                from: f.to_string(),
                to: t.to_string(),
                weight: 1.0,
                seam: false,
                p: None,
            })
            .collect();
        let lanes: BTreeMap<String, String> = ["x", "y"]
            .iter()
            .map(|i| (i.to_string(), "L".to_string()))
            .collect();
        let (out, _) = condense(&nodes, &edges, &lanes, &BTreeSet::new());
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|b| b.cycle));
    }
}
