//! T-RUST-19DH: `--exists` compares calls/fields, not only shape. A renamed
//! copy of `firm_callers_from_outside` is found by shape; the same logic
//! rewritten (`for` instead of `filter`/`map`) is found because it shares its
//! calls and fields; an unrelated draft stays «nothing similar».

mod common;
use common::*;
use serde_json::Value;
use std::path::Path;
use std::process::{Command, Stdio};

/// The real function, verbatim from `crates/views/src/orient.rs:700`.
const ORIGINAL: &str = r#"pub fn firm_callers_from_outside(
    graph: &Graph,
    files: &BTreeSet<String>,
) -> BTreeMap<String, Vec<String>> {
    let inside: BTreeSet<&str> = graph
        .symbols
        .iter()
        .filter(|s| files.contains(&s.file))
        .map(|s| s.id.as_str())
        .collect();
    let mut callers: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (src, dsts) in &graph.strong_edges {
        if inside.contains(src.as_str()) {
            continue;
        }
        for d in dsts {
            if inside.contains(d.as_str()) {
                callers.entry(d.as_str()).or_default().insert(src.as_str());
            }
        }
    }
    callers
        .into_iter()
        .map(|(target, srcs)| {
            let sites = srcs
                .into_iter()
                .map(|src| {
                    let site = graph.call_order.get(src).and_then(|calls| {
                        calls.iter().find(|(_, t)| t == target).map(|(l, _)| *l)
                    });
                    match (graph.symbol(src), site) {
                        (Some(c), Some(l)) => format!("{}:{l}", c.file),
                        (Some(c), None) => c.loc(),
                        (None, _) => src.to_owned(),
                    }
                })
                .collect();
            (target.to_owned(), sites)
        })
        .collect()
}
"#;

/// The same function with every identifier renamed: shape is name-blind, so
/// this is the case that already works.
const RENAMED: &str = r#"pub fn llamadores_firmes_desde_afuera(grafo: &Graph, archivos: &BTreeSet<String>) -> BTreeMap<String, Vec<String>> {
    let adentro: BTreeSet<&str> = grafo
        .symbols
        .iter()
        .filter(|s| archivos.contains(&s.file))
        .map(|s| s.id.as_str())
        .collect();
    let mut llamadores: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (src, dsts) in &grafo.strong_edges {
        if adentro.contains(src.as_str()) {
            continue;
        }
        for d in dsts {
            if adentro.contains(d.as_str()) {
                llamadores.entry(d.as_str()).or_default().insert(src.as_str());
            }
        }
    }
    llamadores
        .into_iter()
        .map(|(target, srcs)| {
            let sites = srcs
                .into_iter()
                .map(|src| {
                    let site = grafo.call_order.get(src).and_then(|calls| {
                        calls.iter().find(|(_, t)| t == target).map(|(l, _)| *l)
                    });
                    match (grafo.symbol(src), site) {
                        (Some(c), Some(l)) => format!("{}:{l}", c.file),
                        (Some(c), None) => c.loc(),
                        (None, _) => src.to_owned(),
                    }
                })
                .collect();
            (target.to_owned(), sites)
        })
        .collect()
}
"#;

/// The ticket's failing draft: the same logic with `for` instead of
/// `filter`/`map`, same fields and calls. The skeleton differs; the refs do
/// not.
const REWRITE: &str = r#"pub fn llamadores_externos(graph: &Graph, files: &BTreeSet<String>) -> BTreeMap<String, Vec<String>> {
    let mut dentro = BTreeSet::new();
    for s in &graph.symbols {
        if files.contains(&s.file) { dentro.insert(s.id.as_str()); }
    }
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (src, dsts) in &graph.strong_edges {
        if dentro.contains(src.as_str()) { continue; }
        for d in dsts {
            if dentro.contains(d.as_str()) {
                let loc = graph.symbol(src).map(|c| c.loc()).unwrap_or_else(|| src.to_owned());
                out.entry(d.to_owned()).or_default().push(loc);
            }
        }
    }
    out
}
"#;

/// A draft with nothing to do with the function above.
const UNRELATED: &str = r#"pub fn promedio(valores: &[f64]) -> f64 {
    if valores.is_empty() {
        return 0.0;
    }
    let mut suma = 0.0;
    for v in valores {
        suma += v;
    }
    suma / valores.len() as f64
}
"#;

fn git(d: &Path, args: &[&str]) {
    let st = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(d)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "git {args:?}");
}

/// A Rust project with the real function indexed, `--init` and one commit.
fn proyecto(nombre: &str) -> Dir {
    let d = Dir(fixture(nombre));
    write(
        &d.0,
        "Cargo.toml",
        "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&d.0, "src/lib.rs", "pub mod orient;\n");
    write(
        &d.0,
        "src/orient.rs",
        &format!("use std::collections::{{BTreeMap, BTreeSet}};\n{ORIGINAL}"),
    );
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&d.0)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    git(&d.0, &["init", "-q"]);
    git(&d.0, &["add", "-A"]);
    git(&d.0, &["commit", "-q", "-m", "base"]);
    d
}

fn existe(d: &Path, rel: &str) -> Value {
    let (code, out, err) = run(d, &["--exists", rel, "--json"]);
    assert_eq!(code, 0, "{err}");
    serde_json::from_str(&out).unwrap_or_else(|_| panic!("json: {out}"))
}

fn match_en(v: &Value, archivo: &str) -> Value {
    v["by_shape"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["already_in"].as_str().unwrap().starts_with(archivo))
        .unwrap_or_else(|| panic!("no match in {archivo}: {v}"))
        .clone()
}

#[test]
fn la_copia_renombrada_se_encuentra_por_forma() {
    let d = proyecto("dh-copia");
    write(&d.0, "src/copia.rs", RENAMED);
    let v = existe(&d.0, "src/copia.rs");
    let m = match_en(&v, "src/orient.rs");
    assert_eq!(m["signal"], "shape", "{v}");
}

#[test]
fn la_reescritura_con_las_mismas_llamadas_encuentra_la_original() {
    let d = proyecto("dh-reescritura");
    write(&d.0, "src/reescritura.rs", REWRITE);
    let v = existe(&d.0, "src/reescritura.rs");
    let m = match_en(&v, "src/orient.rs");
    assert_eq!(m["signal"], "calls", "{v}");
    assert!(m["overlap"].as_f64().unwrap() >= 0.75, "{v}");
}

/// Ronda 2: con una copia de la original en el repo, las dos ubicaciones
/// salen antes que cualquier otra. Sin el arreglo, el empate entre copias
/// borraba la lista entera.
#[test]
fn con_una_copia_en_el_repo_el_borrador_avisa_y_nombra_las_dos() {
    let d = proyecto("dh-dos-copias");
    write(
        &d.0,
        "src/zz_copia.rs",
        &format!(
            "use std::collections::{{BTreeMap, BTreeSet}};\n{}",
            ORIGINAL.replacen("firm_callers_from_outside", "quien_llama_de_afuera", 1)
        ),
    );
    // Relleno: en un repo real un nombre compartido por dos copias sigue
    // siendo raro. En un corpus de dos símbolos el ancla los descartaría y
    // el test mediría otra cosa que el empate entre copias.
    let relleno: Vec<String> = (0..20)
        .map(|i| {
            format!(
                "fn relleno_{i:02}(a: &mut Vec<u32>) -> usize {{ let b: Vec<u32> = a.iter().map(|x| x.clone()).collect(); a.push(b.len()); a.len() }}"
            )
        })
        .collect();
    write(&d.0, "src/relleno.rs", &relleno.join("\n"));
    write(&d.0, "src/reescritura.rs", REWRITE);
    let v = existe(&d.0, "src/reescritura.rs");
    let shape = v["by_shape"].as_array().unwrap();
    assert!(shape.len() >= 2, "{v}");
    let primeras: Vec<&str> = shape
        .iter()
        .take(2)
        .map(|m| m["already_in"].as_str().unwrap())
        .collect();
    assert!(
        primeras.iter().any(|s| s.starts_with("src/orient.rs")),
        "{v}"
    );
    assert!(
        primeras.iter().any(|s| s.starts_with("src/zz_copia.rs")),
        "{v}"
    );
}

#[test]
fn un_borrador_sin_relacion_sigue_sin_parecerse_a_nada() {
    let d = proyecto("dh-otro");
    write(&d.0, "src/otro.rs", UNRELATED);
    let (code, out, err) = run(&d.0, &["--exists", "src/otro.rs"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("nothing similar"), "{out}");
}
