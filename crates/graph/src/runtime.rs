//! Espejo de `graph/runtime.py`: lo que ACTUALMENTE corrió, según el
//! censo que la sonda del proyecto deja en `<root>/.mcview/` y
//! `<root>/.salud/`.
//!
//! Es nunca excluyente: un símbolo en el censo queda CONFIRMADO con su
//! primer `t`; uno que no aparece no se descarta ni se marca falso
//! (puede no haber corrido en la ventana observada). Nada de este
//! módulo degrada a nadie: solo promueve.
//!
//! Determinismo declarado: los archivos se leen en el orden de Python
//! (`.mcview` antes que `.salud`, glob ordenado dentro de cada uno) y
//! la iteración de salidas es `BTreeMap`. La única desviación: un
//! archivo que no se puede leer se SALTA en vez de propagar el error
//! de `open` de Python — el censo es append-only y un archivo ilegible
//! no debe tumbar al lector; la línea cortada final sí se salta igual
//! que en Python (JSON inválido por línea).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::Graph;

/// Los directorios que la sonda puede dejar: `.salud` es el nombre del
/// lado del producto, que no se renombró junto con la herramienta.
pub const DIRS: [&str; 2] = [".mcview", ".salud"];

/// Una fila del censo ya destilada: la línea que la sonda selló y el
/// timestamp de la primera ejecución observada.
#[derive(Debug, Clone, PartialEq)]
pub struct CensusRow {
    pub line: Option<i64>,
    pub t: i64,
}

fn as_int(value: Option<&serde_json::Value>) -> Option<i64> {
    match value {
        Some(serde_json::Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        _ => None,
    }
}

/// `{archivo_relativo: {nombre: fila}}` de todo lo observado: el `t`
/// más temprano por (archivo, nombre) entre ambos directorios.
pub fn read_rows(root: &Path) -> BTreeMap<String, BTreeMap<String, CensusRow>> {
    let mut out: BTreeMap<String, BTreeMap<String, CensusRow>> = BTreeMap::new();
    for d in DIRS {
        let dir = root.join(d);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<std::path::PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        // `glob("*.jsonl")` ordenado, filtrado a los del censo por nombre.
        paths.retain(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.ends_with(".jsonl") && name.contains("liveness")
        });
        for path in paths {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            for line in text.lines() {
                let Ok(r) = serde_json::from_str::<serde_json::Value>(line) else {
                    continue; // append-only: la última línea puede venir cortada
                };
                let f = r.get("f").and_then(|v| v.as_str());
                let q = r.get("q").and_then(|v| v.as_str());
                let (Some(f), Some(q)) = (f, q) else {
                    continue;
                };
                if f.is_empty() || q.is_empty() {
                    continue;
                }
                // `q.split(".")[-1]`: el nombre es el último segmento.
                let name = q.rsplit('.').next().unwrap_or(q);
                let t = as_int(r.get("t")).unwrap_or(0);
                let row = CensusRow {
                    line: as_int(r.get("l")),
                    t,
                };
                let prev = out.entry(f.to_string()).or_default().get(name);
                if prev.is_none() || t < prev.expect("prev presente").t {
                    out.entry(f.to_string())
                        .or_default()
                        .insert(name.to_string(), row);
                }
            }
        }
    }
    out
}

/// `{symbol id: timestamp de su primera ejecución}`.
///
/// El `f` del censo es la ruta DENTRO del contenedor (`/app/pkg/...`):
/// se recorta por el sufijo más largo que sea un archivo conocido del
/// proyecto, sin declarar prefijo. El calce exige archivo + nombre +
/// línea a ±3 (la sonda sella la primera línea del code object y el
/// inventario la del `def`: con decoradores no coinciden).
pub fn observed(graph: &Graph, root: &Path) -> BTreeMap<String, i64> {
    let census = read_rows(root);
    if census.is_empty() {
        return BTreeMap::new();
    }
    let known: BTreeSet<String> = graph.symbols.values().map(|s| s.file.clone()).collect();
    let mut by_suffix: BTreeMap<String, String> = BTreeMap::new();
    for f in census.keys() {
        let parts: Vec<&str> = f.trim_matches('/').split('/').collect();
        for i in 0..parts.len() {
            let cand = parts[i..].join("/");
            if known.contains(&cand) {
                by_suffix.insert(f.clone(), cand);
                break;
            }
        }
    }
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    for (f, names) in &census {
        let Some(rel) = by_suffix.get(f) else {
            continue;
        };
        for (sid, s) in &graph.symbols {
            if &s.file != rel {
                continue;
            }
            if let Some(seen) = names.get(&s.name) {
                if (seen.line.unwrap_or(s.line) - s.line).abs() <= 3 {
                    out.insert(sid.clone(), seen.t);
                }
            }
        }
    }
    out
}

/// El resumen: cuántos confirmados, de cuántos, porcentaje y ventana.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub observed: usize,
    pub of: usize,
    pub pct: f64,
    pub window_s: i64,
}

pub fn summary(graph: &Graph, observed: &BTreeMap<String, i64>) -> Summary {
    let total = graph.symbols.len();
    let pct = if total > 0 {
        let raw = observed.len() as f64 / total as f64 * 100.0;
        // `round(x, 1)` de Python: mitad al par sobre el decimal.
        (raw * 10.0).round_ties_even() / 10.0
    } else {
        0.0
    };
    let window_s = if observed.is_empty() {
        0
    } else {
        observed.values().max().expect("no vacío") - observed.values().min().expect("no vacío")
    };
    Summary {
        observed: observed.len(),
        of: total,
        pct,
        window_s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Symbol;

    fn graph_with(pairs: &[(&str, &str, i64, i64)]) -> Graph {
        let mut g = Graph::default();
        for &(file, name, line, end) in pairs {
            let s = Symbol {
                name: name.to_string(),
                kind: "function".to_string(),
                file: file.to_string(),
                line,
                end,
            };
            g.symbols.insert(s.id(), s);
        }
        g
    }

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mcview-runtime-test-{}-{}",
            std::process::id(),
            tag
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".mcview")).expect("tempdir");
        dir
    }

    /// Candado con respuesta conocida: línea cortada se salta, el `t`
    /// más temprano gana entre directorios, ±3 entra y ±4 no, y un
    /// archivo sin "liveness" en el nombre no se lee.
    #[test]
    fn censo_con_respuesta_conocida() {
        let root = temp_root("censo");
        let g = graph_with(&[
            ("a.py", "f", 10, 12),
            ("a.py", "g", 20, 22),
            ("b.py", "h", 5, 6),
        ]);
        std::fs::write(
            root.join(".mcview").join("liveness-1.jsonl"),
            concat!(
                "{\"f\": \"/app/a.py\", \"q\": \"m.f\", \"l\": 13, \"t\": 100}\n",
                "{\"f\": \"/app/a.py\", \"q\": \"m.g\", \"l\": 24, \"t\": 50}\n",
                "{\"f\": \"/app/b.py\", \"q\": \"m.h\", \"l\": 5, \"t\": 70}\n",
                "{\"f\": \"/app/a.py\", \"q\": \"m.f\", \"l\": 99, \"t\": 200}\n",
                "{\"f\": \"/app/a.py\", \"q\": \"m.f\", \"l\":",
            ),
        )
        .expect("escribir censo");
        std::fs::write(
            root.join(".mcview").join("notes.jsonl"),
            "{\"f\": \"/app/a.py\", \"q\": \"m.f\", \"l\": 10, \"t\": 1}\n",
        )
        .expect("escribir notas");
        std::fs::create_dir_all(root.join(".salud")).expect("tempdir salud");
        std::fs::write(
            root.join(".salud").join("liveness-2.jsonl"),
            "{\"f\": \"/app/a.py\", \"q\": \"m.f\", \"l\": 11, \"t\": 80}\n",
        )
        .expect("escribir censo salud");

        let rows = read_rows(&root);
        // f a ±3 entra con el t de .salud (80 < 100); g a +4 queda en el
        // censo pero no confirma; notes.jsonl nunca se leyó (si entrara,
        // f tendría t=1).
        assert_eq!(
            rows["/app/a.py"]["f"],
            CensusRow {
                line: Some(11),
                t: 80
            }
        );
        assert_eq!(rows["/app/a.py"]["g"].t, 50);
        assert_eq!(rows["/app/b.py"]["h"].t, 70);

        let obs = observed(&g, &root);
        assert_eq!(obs.len(), 2);
        assert_eq!(obs["a.py:10:f"], 80);
        assert_eq!(obs["b.py:5:h"], 70);
        assert!(!obs.contains_key("a.py:20:g"));

        let s = summary(&g, &obs);
        assert_eq!(s.observed, 2);
        assert_eq!(s.of, 3);
        assert_eq!(s.pct, 66.7);
        assert_eq!(s.window_s, 10);

        let vacio = summary(&g, &BTreeMap::new());
        assert_eq!((vacio.pct, vacio.window_s), (0.0, 0));
        let _ = std::fs::remove_dir_all(&root);
    }
}
