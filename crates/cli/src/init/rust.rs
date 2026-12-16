use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path};
use super::common::{Findings, join_rel, normpath, under_external, WalkDir, glob_rel};




#[derive(Debug, Default, PartialEq)]
pub struct RustRootCounts {
    pub crates: usize,
    pub bins: usize,
    pub libs: usize,
    pub extra_dirs: usize,
    pub tests: usize,
    pub product: usize,
    pub test: usize,
}

/// Raíces Rust declaradas, producto vs test (M-441): conteos de entradas
/// DECLARADAS, no de símbolos expandidos.
pub fn rust_root_counts(f: &Findings) -> RustRootCounts {
    RustRootCounts {
        crates: f.rust_crates.len(),
        bins: f.rust_bins.len(),
        libs: f.rust_libs.len(),
        extra_dirs: f.rust_extra_dirs.len(),
        tests: f.test_dirs.len(),
        product: f.rust_bins.len() + f.rust_libs.len() + f.rust_extra_dirs.len(),
        test: f.test_dirs.len(),
    }
}

// ------------------------------------------------------------------- toml

type Table = toml::map::Map<String, toml::Value>;

fn parse_toml(path: &Path) -> Table {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return Table::new(),
    };
    match toml::from_str::<toml::Value>(&text) {
        Ok(toml::Value::Table(t)) => t,
        _ => Table::new(),
    }
}

fn table_get<'a>(t: &'a Table, key: &str) -> Option<&'a Table> {
    match t.get(key) {
        Some(toml::Value::Table(inner)) => Some(inner),
        _ => None,
    }
}

fn str_array(t: &Table, key: &str) -> Vec<String> {
    match t.get(key) {
        Some(toml::Value::Array(items)) => items
            .iter()
            .filter_map(|v| {
                if let toml::Value::String(s) = v {
                    Some(s.clone())
                } else {
                    None
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

// -------------------------------------------------------------- detect: rs

fn has_package(crate_dir: &Path) -> bool {
    let t = parse_toml(&crate_dir.join("Cargo.toml"));
    table_get(&t, "package").is_some()
}

fn outermost(crates: &[String]) -> Vec<String> {
    let uniq: BTreeSet<&String> = crates.iter().collect();
    let mut out: Vec<String> = Vec::new();
    for d in uniq {
        let under = |o: &String| d == o || d.starts_with(&format!("{o}/"));
        if !out.iter().any(under) {
            out.retain(|o| !(o == d || o.starts_with(&format!("{d}/"))));
            out.push(d.clone());
        }
    }
    out.sort();
    out
}

pub(crate) fn rust_crates(root: &Path, walked: &[WalkDir]) -> Vec<String> {
    let top = parse_toml(&root.join("Cargo.toml"));
    let ws: Table = table_get(&top, "workspace").cloned().unwrap_or_default();

    if root.join("Cargo.toml").is_file() {
        let mut excluded: BTreeSet<String> = BTreeSet::new();
        for g in str_array(&ws, "exclude") {
            for hit in glob_rel(root, &g) {
                if root.join(&hit).is_dir() {
                    excluded.insert(hit);
                }
            }
        }
        let mut crates: Vec<String> = Vec::new();
        if table_get(&top, "package").is_some() {
            crates.push(String::new());
        }
        let mut members = str_array(&ws, "members");
        if members.is_empty() {
            members = str_array(&ws, "default-members");
        }
        for g in members {
            let mut hits = glob_rel(root, &g);
            hits.sort();
            for hit in hits {
                if root.join(&hit).is_dir()
                    && root.join(&hit).join("Cargo.toml").is_file()
                    && !excluded.contains(&hit)
                    && !crates.contains(&hit)
                {
                    crates.push(hit);
                }
            }
        }
        crates.sort();
        return crates;
    }

    // Sin manifiesto raíz: cada `Cargo.toml` del árbol es un crate candidato.
    let mut found: Vec<String> = Vec::new();
    for d in walked {
        if d.files.iter().any(|f| f == "Cargo.toml") {
            found.push(if d.rel == "." {
                String::new()
            } else {
                d.rel.clone()
            });
        }
    }
    found.sort();
    let with_package: Vec<String> = found
        .into_iter()
        .filter(|d| {
            let dir = if d.is_empty() {
                root.to_path_buf()
            } else {
                root.join(d)
            };
            has_package(&dir)
        })
        .collect();
    outermost(&with_package)
}

/// Rutas declaradas `[[bin]]` / `[[example]]` / `[[bench]]` con `path`
/// propio (T-RUST-19S): `(nombre, path)`; sin `path` se omite (el defecto
/// `examples/<nombre>.rs` ya lo cubre el directorio).
fn named_target_paths(manifest: &Path, section: &str) -> Vec<(String, Option<String>)> {
    let t = parse_toml(manifest);
    let bins: Vec<toml::Value> = match t.get(section) {
        Some(toml::Value::Array(a)) => a.clone(),
        Some(v @ toml::Value::Table(_)) => vec![v.clone()],
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for b in bins {
        let toml::Value::Table(bt) = b else { continue };
        let name = match bt.get("name") {
            Some(toml::Value::String(s)) if !s.is_empty() => s.clone(),
            _ => continue,
        };
        let path = match bt.get("path") {
            Some(toml::Value::String(s)) => Some(s.clone()),
            _ => None,
        };
        out.push((name, path));
    }
    out
}

/// Script de build del crate (T-RUST-19S): `[package] build`. `false` lo
/// apaga (sin script); una cadena es ruta propia del crate; `true` o
/// ausente es el `build.rs` por defecto. Solo existe si el archivo está.
fn build_script_of(root: &Path, crate_dir: &str, manifest_rel: &str) -> Option<String> {
    let t = parse_toml(&root.join(manifest_rel));
    let pkg = table_get(&t, "package")?;
    match pkg.get("build") {
        Some(toml::Value::Boolean(false)) => None,
        Some(toml::Value::String(s)) if !s.is_empty() => {
            let rel = normpath(&join_rel(crate_dir, s));
            root.join(&rel).is_file().then(|| rel)
        }
        _ => {
            let rel = normpath(&join_rel(crate_dir, "build.rs"));
            root.join(&rel).is_file().then(|| rel)
        }
    }
}

fn path_dep_dirs(root: &Path, manifest_rel: &str, crate_dir: &str) -> Vec<String> {
    let t = parse_toml(&root.join(manifest_rel));
    let mut out = Vec::new();
    fn visit(v: &toml::Value, crate_dir: &str, root: &Path, out: &mut Vec<String>) {
        match v {
            toml::Value::Table(t) => {
                for (k, val) in t {
                    if k == "path" {
                        if let toml::Value::String(s) = val {
                            let rel = normpath(&join_rel(crate_dir, s));
                            if root.join(&rel).is_dir() {
                                out.push(rel);
                            }
                            continue;
                        }
                    }
                    visit(val, crate_dir, root, out);
                }
            }
            toml::Value::Array(a) => {
                for item in a {
                    visit(item, crate_dir, root, out);
                }
            }
            _ => {}
        }
    }
    visit(&toml::Value::Table(t), crate_dir, root, &mut out);
    out
}

pub(crate) fn detect_rs(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    let crates = rust_crates(root, walked);
    // T-RUST-19AS: un miembro del workspace bajo código externo no es un
    // crate del proyecto (el paseo ya filtra lo externo sin manifiesto;
    // esto cubre el miembro declarado a mano).
    let crates: Vec<String> = crates
        .into_iter()
        .filter(|c| c.is_empty() || !under_external(c, &out.external))
        .collect();
    let manifest_of = |m: &str| {
        if m.is_empty() {
            "Cargo.toml".to_string()
        } else {
            format!("{m}/Cargo.toml")
        }
    };

    let mut bins: Vec<(String, String)> = Vec::new();
    let mut seen_bins: BTreeSet<String> = BTreeSet::new();
    let mut crate_has_bin: BTreeSet<String> = BTreeSet::new();
    let add_bin = |krate: &str,
                   rel: &str,
                   why: String,
                   bins: &mut Vec<(String, String)>,
                   seen: &mut BTreeSet<String>,
                   has: &mut BTreeSet<String>| {
        if seen.insert(rel.to_string()) {
            bins.push((rel.to_string(), why));
        }
        has.insert(krate.to_string());
    };

    for m in &crates {
        let manifest = manifest_of(m);
        for section in ["bin", "example", "bench"] {
            for (name, path) in named_target_paths(&root.join(&manifest), section) {
                let Some(path) = path else { continue };
                if path.is_empty() {
                    continue;
                }
                let rel = normpath(&join_rel(m, &path));
                if !root.join(&rel).is_file() {
                    continue;
                }
                // `[[example]]` / `[[bench]]` con ruta bajo el directorio
                // convencional ya es raíz por `examples/` / `benches/` (no
                // producto, como sus vecinas): solo la ruta propia fuera de
                // ahí necesita entrada en `rust_bins`.
                if section != "bin" {
                    let conv = normpath(&join_rel(
                        m,
                        if section == "example" { "examples" } else { "benches" },
                    ));
                    if root.join(&conv).is_dir() && rel.starts_with(&format!("{conv}/")) {
                        continue;
                    }
                }
                add_bin(
                    m,
                    &rel,
                    format!("[[{section}]] {name} in {manifest}"),
                    &mut bins,
                    &mut seen_bins,
                    &mut crate_has_bin,
                );
            }
        }
        // Script de build (T-RUST-19S): Cargo ejecuta su `main` aunque no
        // esté en `dirs`. Va calificado (`build.rs:main`) a entrypoints —
        // la raíz es la llamada, no el archivo: una suelta sin uso sigue
        // DEAD. Llega a `[services]` (proceso que arranca) y a `[surfaces]`
        // (ese solo símbolo como raíz), sin tocar `rust_bins`.
        if let Some(rel) = build_script_of(root, m, &manifest) {
            let target = format!("{rel}:main");
            if !out.entrypoints.iter().any(|(r, _)| r == &target) {
                out.entrypoints.push((
                    target,
                    format!("build script in {manifest} (Cargo runs its main)"),
                ));
            }
        }
        let main_rs = normpath(&join_rel(m, "src/main.rs"));
        if root.join(&main_rs).is_file() {
            add_bin(
                m,
                &main_rs,
                format!("src/main.rs in {manifest}"),
                &mut bins,
                &mut seen_bins,
                &mut crate_has_bin,
            );
        }
        let bin_dir_rel = normpath(&join_rel(m, "src/bin"));
        let bin_dir = root.join(&bin_dir_rel);
        if bin_dir.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&bin_dir) {
                let mut names: Vec<String> = rd
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|f| f.ends_with(".rs"))
                    .collect();
                names.sort();
                for f in names {
                    let rel = normpath(&join_rel(m, &format!("src/bin/{f}")));
                    if root.join(&rel).is_file() {
                        add_bin(
                            m,
                            &rel,
                            format!("src/bin/{f} in {manifest}"),
                            &mut bins,
                            &mut seen_bins,
                            &mut crate_has_bin,
                        );
                    }
                }
            }
        }
    }

    // Lib interna vs publicada: clausura de path-deps desde los crates con bin.
    let owner = |rel: &str| -> Option<String> {
        let mut best: Option<&String> = None;
        for m in &crates {
            if !m.is_empty()
                && (rel == m.as_str() || rel.starts_with(&format!("{m}/")))
                && best.is_none_or(|b| m.len() > b.len())
            {
                best = Some(m);
            }
        }
        best.cloned()
    };
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for m in &crates {
        edges.entry(m.clone()).or_default();
        for dep in path_dep_dirs(root, &manifest_of(m), m) {
            if let Some(o) = owner(&dep) {
                if o != *m {
                    edges.get_mut(m).unwrap().insert(o);
                }
            }
        }
    }
    let mut reached: BTreeSet<String> = crate_has_bin.clone();
    let mut stack: Vec<String> = crate_has_bin.into_iter().collect();
    while let Some(a) = stack.pop() {
        if let Some(bs) = edges.get(&a) {
            for b in bs {
                if reached.insert(b.clone()) {
                    stack.push(b.clone());
                }
            }
        }
    }

    let mut libs: Vec<(String, String)> = Vec::new();
    for m in &crates {
        if reached.contains(m) {
            continue;
        }
        let lib_rs = normpath(&join_rel(m, "src/lib.rs"));
        if root.join(&lib_rs).is_file() {
            libs.push((
                lib_rs,
                format!("src/lib.rs in {} (no bins reach it)", manifest_of(m)),
            ));
        }
    }

    let mut extra: Vec<(String, String)> = Vec::new();
    for m in &crates {
        for d in ["examples", "benches"] {
            let rel = normpath(&join_rel(m, d));
            if root.join(&rel).is_dir() {
                extra.push((format!("{rel}/"), format!("{d}/ in {}", manifest_of(m))));
            }
        }
    }

    out.notes.push(format!(
        "Cargo workspace: {} crate(s), {} bin(s), {} .rs files",
        crates.len(),
        bins.len(),
        out.n_rs
    ));
    out.rust_crates = crates;
    out.rust_bins = bins;
    out.rust_libs = libs;
    out.rust_extra_dirs = extra;
}
