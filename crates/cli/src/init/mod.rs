//! `mcview --init`: propone lenguaje y raíces a partir de los manifiestos y
//! del código; no gobierna nada.
//!
//! Determinismo: el recorrido usa el orden de `read_dir`, nunca ordena la
//! caminata. Los conteos con empates conservan el orden de primera
//! aparición, como `Counter.most_common`.

mod common;
mod go;
mod js;
mod python;
mod render;
pub(crate) mod rust;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use mcview_views::signals::{es_archivo_de_test, DIRS_TEST};
use self::common::{Findings, has_real_root, under_src_root, walk, entry_file, detect_external, under_external, cuenta_para_raiz, WalkDir, Lector, EXAMPLE_DIRS, AUX_DIRS, SRC_DIRS};
use self::python::{detect_py};
use self::go::{detect_go, modulos_anidados};
use self::js::{detect_ts, js_framework_convention_dirs, js_nested_framework_package};
use self::rust::{detect_rs, rust_root_counts};
use self::render::{declaradas, render, findings_json, solo_raices_sin_producto};
use super::invocaciones::podado;
use crate::cmd_common::json_for_display;
use mcview_views::display::display;

// ------------------------------- T-RUST-19AL retorno (h/i, M-758)

/// El manifiesto de la RAÍZ manda sobre el conteo: `Cargo.toml` ⇒ rust,
/// `go.mod` ⇒ go, `pyproject.toml`/`setup.py` ⇒ python, `package.json` ⇒
/// typescript. El conteo solo desempata entre varios reclamantes del mismo
/// nivel o ninguno (entonces decide la lógica de siempre).
///
/// Un manifiesto reclama el árbol solo con presencia real del lenguaje
/// (más de un archivo suelto): un `Cargo.toml` huérfano con un `.rs`
/// suelto no vuelve rust el árbol (candado
/// `stray_cargo_without_rs_majority_stays_python`).
///
/// Con un reclamante gana ese; con varios, un compilado (`Cargo.toml`,
/// `go.mod`) declara el proyecto principal y el resto puede ser tooling
/// (h/i: `go.mod` + `package.json` de herramientas ⇒ go aunque haya más
/// `.ts`); entre varios del mismo nivel no hay reclamo y decide el conteo.
fn reclamo_por_manifiesto(root: &Path, py: usize, ts: usize, rs: usize, go: usize) -> Option<String> {
    let mut c: Vec<&str> = Vec::new();
    if root.join("Cargo.toml").is_file() && rs > 1 {
        c.push("rust");
    }
    if root.join("go.mod").is_file() && go > 1 {
        c.push("go");
    }
    if (root.join("pyproject.toml").is_file() || root.join("setup.py").is_file()) && py > 1 {
        c.push("python");
    }
    if root.join("package.json").is_file() && ts > 1 {
        c.push("typescript");
    }
    if c.len() == 1 {
        return Some(c[0].to_string());
    }
    if c.len() > 1 {
        let comp: Vec<&str> = c
            .iter()
            .copied()
            .filter(|l| *l == "rust" || *l == "go")
            .collect();
        if comp.len() == 1 {
            return Some(comp[0].to_string());
        }
    }
    None
}

/// Si el manifiesto eligió el lenguaje y queda una carpeta de otro
/// lenguaje, el resumen la nombra para que no quede invisible («web/:
/// 1406 .ts sin medir; corre --init dentro»). Vale para cualquier
/// lenguaje, sin nombres propios: agrupa por directorio de primer nivel
/// y nombra hasta tres con dos o más archivos.
fn notas_sin_medir(
    elegido: &str,
    py: &[String],
    ts: &[String],
    rs: &[String],
    go: &[String],
) -> Vec<String> {
    let otros: Vec<(&[String], &str)> = match elegido {
        "rust" => vec![(py, ".py"), (ts, ".ts"), (go, ".go")],
        "go" => vec![(py, ".py"), (ts, ".ts"), (rs, ".rs")],
        "python" => vec![(ts, ".ts"), (rs, ".rs"), (go, ".go")],
        _ => vec![(py, ".py"), (rs, ".rs"), (go, ".go")],
    };
    let mut notas = Vec::new();
    for (archivos, ext) in otros {
        if archivos.is_empty() {
            continue;
        }
        let mut por_dir: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for f in archivos {
            if let Some((top, _)) = f.split_once('/') {
                *por_dir.entry(top.to_string()).or_default() += 1;
            }
        }
        let mut dirs: Vec<(String, usize)> =
            por_dir.into_iter().filter(|(_, n)| *n >= 2).collect();
        dirs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (d, n) in dirs.into_iter().take(3) {
            notas.push(format!("{d}/: {n} {ext} sin medir; corre --init dentro"));
        }
    }
    notas
}

/// `a/, b/, c/, +N more`: las primeras tres carpetas.
fn nombra_hasta_tres(dirs: &[String]) -> String {
    let mut out: Vec<String> = dirs.iter().take(3).map(|d| format!("{d}/")).collect();
    if dirs.len() > 3 {
        out.push(format!("+{} more", dirs.len() - 3));
    }
    out.join(", ")
}

// ------------------------------------------------------------------ detect

/// Detección de `--init`. `generados` es el conjunto que el índice ya tiene
/// (T-OPT-11): si viene, no se releen cabeceras para resolverlo. `declarada`
/// es el `[project] root` y el lenguaje de una config que ya existe: si viene,
/// la raíz no se elige.
pub fn detect(
    root: &Path,
    generados: Option<&BTreeSet<String>>,
    declarada: Option<(&str, &str)>,
) -> Findings {
    let walked = walk(root);
    // T-RUST-19AS: el código externo se aparta ANTES de contar: ni los
    // conteos por lenguaje, ni los crates/bins/libs, ni las raíces lo
    // llevan. Se sigue leyendo del disco para resolver llamadas.
    let external = detect_external(root, &walked);
    let walked: Vec<WalkDir> = walked
        .into_iter()
        .filter(|d| !under_external(&d.rel, &external))
        .collect();
    let mut py: Vec<String> = Vec::new();
    let mut ts: Vec<String> = Vec::new();
    let mut rs: Vec<String> = Vec::new();
    let mut go: Vec<String> = Vec::new();
    let mut has_cargo = root.join("Cargo.toml").is_file();
    for d in &walked {
        for f in &d.files {
            let rel = if d.rel == "." {
                f.clone()
            } else {
                format!("{}/{}", d.rel, f)
            };
            if f.ends_with(".py") {
                py.push(rel);
            } else if f.ends_with(".ts") || f.ends_with(".tsx") {
                ts.push(rel);
            } else if f.ends_with(".rs") {
                rs.push(rel);
            } else if f.ends_with(".go") {
                go.push(rel);
            } else if f == "Cargo.toml" {
                has_cargo = true;
            }
        }
    }

    // Go sin `go.mod` en la raíz: al proponer una config nueva o cuando la que
    // ya existe es de Go. A una de otro lenguaje no se le cambia.
    let anidados = if declarada.is_none_or(|(_, lenguaje)| lenguaje == "go") {
        modulos_anidados(root, &walked, &go, py.len().max(rs.len()))
    } else {
        Vec::new()
    };
    let has_go_mod = root.join("go.mod").is_file() || !anidados.is_empty();

    let mut out = Findings {
        language: if ts.len() > py.len() {
            "typescript".to_string()
        } else {
            "python".to_string()
        },
        n_py: py.len(),
        n_ts: ts.len(),
        n_rs: rs.len(),
        n_go: go.len(),
        src_root: declarada.map_or(".", |(raiz, _)| raiz).to_string(),
        external,
        ..Findings::default()
    };
    // T-RUST-19AL retorno (h/i, M-758): el manifiesto de la RAÍZ manda
    // sobre el conteo (ver `reclamo_por_manifiesto`); el conteo solo
    // desempata entre varios reclamantes del mismo nivel o ninguno.
    let reclamo = reclamo_por_manifiesto(root, py.len(), ts.len(), rs.len(), go.len());
    if let Some(leng) = reclamo.as_deref() {
        out.language = leng.to_string();
        out.notes
            .extend(notas_sin_medir(leng, &py, &ts, &rs, &go));
    }
    // Un manifiesto compilado que reclama deja fuera el estrechamiento al
    // paquete anidado: la raíz del proyecto es donde está el `Cargo.toml`
    // o el `go.mod`, no un `package.json` anidado con framework.
    let frena_extra = matches!(reclamo.as_deref(), Some("rust") | Some("go"));
    // T-RUST-19AB: el proyecto anidado único con framework es su propio
    // paquete (solo con TypeScript dominante y sin dominio Rust: la regla es
    // por manifiesto con dependencia de framework, y estrechar la raíz solo
    // vale cuando todo el código vive bajo ese paquete).
    let mut todas: Vec<String> = Vec::new();
    todas.extend(py.iter().cloned());
    todas.extend(ts.iter().cloned());
    todas.extend(rs.iter().cloned());
    todas.extend(go.iter().cloned());
    let domina_ts = ts.len() > py.len();
    let domina_rs = has_cargo && !rs.is_empty() && rs.len() > py.len() && rs.len() > ts.len();
    // T-RUST-19AL: Go domina con `go.mod` y más `.go` que el resto
    // (incluido Rust: un dominio doble no decide solo).
    let domina_go =
        has_go_mod && !go.is_empty() && go.len() > py.len() && go.len() > ts.len() && go.len() > rs.len();
    out.js_extra_pkg = if domina_ts && !domina_rs && !domina_go && !frena_extra {
        js_nested_framework_package(root, &walked, &todas)
    } else {
        None
    };

    // -- dónde vive el código fuente: solo si `src/` es un contenedor real.
    // T-RUST-19AB: un directorio que el framework carga por convención
    // (`app/` de Next con `next` en el manifiesto, `src/pages` de astro…)
    // nunca es la raíz del proyecto: es donde el framework busca, no donde
    // vive el proyecto. Sin esto, `root = "app"` + `dirs = ["/"]` no casa
    // con ningún archivo y toda la app sale DEAD.
    let conv_dirs: BTreeSet<String> = js_framework_convention_dirs(root)
        .into_iter()
        .map(|(d, _)| d)
        .collect();
    let files: &[String] = if !py.is_empty() { &py } else { &ts };
    let candidatas = if declarada.is_none() && anidados.is_empty() { SRC_DIRS } else { &[] };
    // T-RUST-19FD (since 0.7.0): una candidata solo es la raíz cuando
    // TODO el código contable que se mediría desde `.` vive adentro
    // (`cuenta_para_raiz`: sin tests, ejemplos, herramientas, generado,
    // externo —ya apartado del paseo— ni configuración suelta de la
    // raíz). Con código contable afuera la raíz queda `.` y la nota lo
    // dice con los conteos y un ejemplo: adentro/afuera era invisible
    // y el afuera salía `did not resolve` sin decir que existía. El
    // mínimo de 3 adentro se conserva: sin él, dos archivos en `src/`
    // estrechaban una raíz que el umbral viejo nunca estrechaba.
    let attrs_raiz = mcview_facts::generated::load_gitattributes(root);
    for cand in candidatas {
        let d = root.join(cand);
        if !d.is_dir() {
            continue;
        }
        let pref = format!("{cand}/");
        let inside = files.iter().filter(|f| f.starts_with(&pref)).count();
        if conv_dirs.contains(&pref) {
            out.notes.push(format!(
                "`{cand}/` holds {inside} of {} source files but is a framework convention directory, not the project root",
                files.len()
            ));
            continue;
        }
        let mut dentro = 0usize;
        let mut fuera: Vec<&String> = Vec::new();
        for f in files {
            if !cuenta_para_raiz(root, f, cand, &attrs_raiz) {
                continue;
            }
            if f.starts_with(&pref) {
                dentro += 1;
            } else {
                fuera.push(f);
            }
        }
        if dentro >= 3 && fuera.is_empty() {
            out.src_root = cand.to_string();
            out.notes.push(format!(
                "`{cand}/` holds {inside} of {} source files",
                files.len()
            ));
            break;
        }
        if dentro >= 3 && !fuera.is_empty() {
            out.notes.push(format!(
                "`{cand}/` holds {dentro} of {} source files; {} would be left outside the root (e.g. `{}`), so the root stays `.`",
                dentro + fuera.len(),
                fuera.len(),
                display(fuera[0].as_str())
            ));
        }
    }
    // T-RUST-19AB: proyecto anidado único con framework (p. ej. el `apps/web`
    // de un monorepo sin agregación): la raíz del proyecto es el paquete cuyo
    // manifiesto declara la dependencia, no el directorio actual.
    if declarada.is_none() && out.src_root == "." {
        if let Some(d) = out.js_extra_pkg.clone() {
            out.src_root = d.clone();
            out.notes.push(format!(
                "`{d}/` is the framework project (its manifest declares the dependency): the project root, not `.`"
            ));
        }
    }

    // -- los directorios que existen (relativos a la raíz del config).
    for d in &walked {
        let rel = classify_rel(&d.rel, &out.src_root);
        if d.name.starts_with("scratch") && !out.scratch_dirs.contains(&rel) {
            out.scratch_dirs.push(rel);
        } else if DIRS_TEST.contains(&d.name.as_str()) && !out.test_dirs.contains(&rel) {
            out.test_dirs.push(rel);
        } else if EXAMPLE_DIRS.contains(&d.name.as_str()) && !out.example_dirs.contains(&rel) {
            // T-RUST-19Y: los ejemplos van a su área propia, no a auxiliary.
            out.example_dirs.push(rel);
        } else if AUX_DIRS.contains(&d.name.as_str())
            && !(d.name == "scripts" && under_src_root(&d.rel, &out.src_root))
            && !out.aux_dirs.contains(&rel)
        {
            out.aux_dirs.push(rel);
        }
    }

    // T-RUST-19Y, punto 1: archivos de test fuera de un directorio de
    // test (`test_*.py`, `conftest.py`, `*.test.ts`…), a cualquier
    // profundidad —el recorrido ya baja a carpetas ocultas como `.github/`.
    {
        let mut files: Vec<String> = Vec::new();
        files.extend(py.iter().cloned());
        files.extend(ts.iter().cloned());
        files.extend(go.iter().cloned());
        let mut vistos = std::collections::BTreeSet::new();
        for f in &files {
            if !es_archivo_de_test(f) || !vistos.insert(f.clone()) {
                continue;
            }
            // Como `classify_rel`: la comparación es contra la raíz del
            // config, no contra la raíz del repo.
            let rel = if out.src_root != "." {
                match f.strip_prefix(&format!("{}/", out.src_root)) {
                    Some(r) => r,
                    None => f.as_str(),
                }
            } else {
                f.as_str()
            };
            let bajo_test = out.test_dirs.iter().any(|t| {
                let pref = format!("{t}/");
                rel == t || rel.starts_with(&pref)
            });
            if !bajo_test {
                out.test_files.push(f.clone());
            }
        }
        out.test_files.sort();
    }

    // Sin reclamo del manifiesto decide el conteo de siempre: un workspace
    // Rust se declara solo con `Cargo.toml` en el árbol + más `.rs` que
    // `.py` y que `.ts` (lógica 04I); igual para Go con `go.mod`.
    if reclamo.is_none() {
        if has_cargo && !rs.is_empty() && rs.len() > py.len() && rs.len() > ts.len() {
            out.language = "rust".to_string();
        }

        // T-RUST-19AL: un módulo Go se declara solo: `go.mod` en la raíz +
        // más `.go` que de cualquier otro lenguaje. En un repo con `go.mod`
        // y frontend TS informa los dos lenguajes y elige Go.
        if has_go_mod && !go.is_empty() && go.len() > py.len() && go.len() > ts.len() && go.len() > rs.len() {
            out.language = "go".to_string();
            if !anidados.is_empty() {
                // La resolución de imports lee solo el `go.mod` de la raíz.
                out.notes.push(format!(
                    "no go.mod at the root; Go modules in: {}. From here, uses across packages \
                     are matched by name only; run --init inside a module for exact ones",
                    nombra_hasta_tres(&anidados)
                ));
            }
        }
    }

    // Código generado (T-RUST-18K): se informa, no se excluye. El índice
    // los conserva (área `generated`); `--status` y duplicados los apartan
    // al presentar. T-OPT-11: el lector comparte la lectura con los
    // detectores de lenguaje; con el conjunto ya dado por el índice, no
    // se rastrea. Se resuelve al final, cuando ya se leyeron las fuentes.
    let mut lector = Lector::new(
        root,
        if generados.is_some() {
            None
        } else {
            let mut fuentes: Vec<String> = Vec::new();
            fuentes.extend(py.iter().cloned());
            fuentes.extend(ts.iter().cloned());
            fuentes.extend(rs.iter().cloned());
            fuentes.extend(go.iter().cloned());
            Some(fuentes)
        },
    );

    match out.language.as_str() {
        "rust" => detect_rs(root, &walked, &mut out),
        "go" => detect_go(root, &go, &anidados, &mut out),
        "typescript" => detect_ts(root, &walked, &mut out, &mut lector),
        _ => detect_py(root, &py, &mut out, &mut lector),
    }
    out.generated = match generados {
        Some(conjunto) => conjunto.iter().cloned().collect(),
        None => lector.fin().into_iter().collect(),
    };
    out
}

// ------------------------------------------------- T-RUST-19AA: aviso de config
// desfasada sobre TODAS las raíces (sigue a 19V, M-544).
//
// 19V solo miraba `convention_roots` de Next: en Python, Rust o
// librerías TS no había nada que avisar y una config vieja degradaba
// DEAD en silencio (fastmcp: 1 raíz declarada contra 45 derivadas).
// `--status` compara barato lo que `--init` detectaría hoy (un paseo por
// el árbol, sin reindexar) contra lo declarado y, si faltan raíces,
// devuelve la línea para stderr. El JSON de stdout queda intacto.
//
// Lo comparado es todo lo que `render` escribiría en `dirs` más los
// objetivos calificados de `[surfaces]` (`a.py:main`, `build.rs:main`):
// archivos de convención (19V), entradas de proceso y API pública (19O
// Python, 19N librería TS compilada), bins/libs y `build.rs` de Rust
// (19S), directorios de convención del framework que no cubre ningún
// archivo contado (19AQ: `render` los escribe en `dirs` aunque un `app/`
// vacío no tenga archivos de convención), tests sueltos, directorios de
// test y de ejemplos y scripts de CI (19Y).
//
// La comparación usa la misma fuente que `render`: cada raíz contada es
// una que la config recién generada declara, con granularidad de archivo
// (19V: una config que declara 1 de 3 archivos avisa 1/3). Un directorio
// de convención con archivos ya contados es redundante y no se suma: si
// la comparación usara otra fuente que `render`, una config recién
// generada avisaría desfasada (19AQ).
//
// El comando sugerido es `mcview --init --json`: `--init` no tiene
// `--diff` (`--diff` compara índices entre refs git, no configs) y
// `--json` es su vista previa no destructiva («or --json to see what it
// would derive»).
/// Aviso de config desfasada sobre todas las raíces. `generados` es el
/// conjunto que el índice ya tiene (T-OPT-11): si viene, la detección no
/// relee cabeceras para decidir el aviso.
///
/// Se detecta desde la carpeta del toml, como `--init`: ahí está el
/// manifiesto, que con `root = "src"` queda fuera de `cfg.root`. De lo
/// detectado cuenta solo lo que el índice lee: lo que existe bajo
/// `cfg.root` y `[exclude]` no aparta.
pub(crate) fn aviso_desfasada(
    cfg: &mcview_facts::Config,
    toml: &Path,
    generados: Option<&BTreeSet<String>>,
) -> Option<String> {
    let avisos: Vec<String> = [sin_efecto(cfg), raices_de_menos(cfg, toml, generados)]
        .into_iter()
        .flatten()
        .collect();
    (!avisos.is_empty()).then(|| avisos.join("; "))
}

/// `dirs` se compara por prefijo con rutas relativas a `root`, que nunca
/// empiezan por `./` ni por `/`: la entrada que quiso decir «todo el árbol»
/// no declara nada.
fn sin_efecto(cfg: &mcview_facts::Config) -> Option<String> {
    let d = cfg.root_dirs.iter().find(|d| *d == "./" || *d == "/")?;
    Some(format!(
        "mcview.toml: \"{d}\" en [roots] dirs no casa con ningún archivo y no declara ninguna raíz: \
         pon los archivos que arrancan el proyecto, relativos a root y sin \"./\" delante"
    ))
}

fn raices_de_menos(
    cfg: &mcview_facts::Config,
    toml: &Path,
    generados: Option<&BTreeSet<String>>,
) -> Option<String> {
    let raiz = cfg.root.canonicalize().ok()?;
    let carpeta = std::path::absolute(toml).ok()?.parent()?.canonicalize().ok()?;
    let (base, declarada) = match raiz.strip_prefix(&carpeta) {
        Ok(r) if r.as_os_str().is_empty() => (&carpeta, ".".to_string()),
        Ok(r) => (&carpeta, r.to_string_lossy().replace('\\', "/")),
        // `root = "../otro"`: el proyecto vive fuera de la carpeta del toml.
        Err(_) => (&raiz, ".".to_string()),
    };
    let mut carpetas = cfg.dir_excludes();
    let patrones: Vec<regex::Regex> = cfg
        .excluded_patterns
        .iter()
        .filter_map(|p| regex::Regex::new(p).ok())
        .collect();
    let hallado = detect(base, generados, Some((&declarada, &cfg.language)));
    // Sin raíces reales `--init` no escribe `dirs`: esa config está al día.
    if cfg.root_dirs.is_empty() && !has_real_root(&hallado) {
        return None;
    }
    let mut derivadas = raices_derivadas(&hallado);
    derivadas.retain(|r| {
        let archivo = entry_file(r);
        raiz.join(archivo).exists()
            && !podado(&mut carpetas, archivo)
            && !patrones.iter().any(|p| p.is_match(archivo))
    });
    if derivadas.is_empty() {
        return None;
    }
    let m = derivadas.len();
    let n = derivadas.iter().filter(|r| raiz_declarada(cfg, r)).count();
    if n < m {
        Some(format!(
            "mcview.toml declara {n} raíces, hoy se detectan {m}: corre mcview --init --json y compara"
        ))
    } else {
        None
    }
}

/// Todas las raíces que `--init` derivaría hoy. Espeja lo que `render`
/// pone en `dirs` más los objetivos calificados de `[surfaces]`, relativas
/// a `[project] root` como ahí.
fn raices_derivadas(f: &Findings) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        if !v.iter().any(|x| x == s) {
            v.push(s.to_string());
        }
    };
    if let Some(conv) = &f.convention_roots {
        for c in conv {
            push(&f.in_config(c));
        }
    }
    for (rel, _) in &f.entrypoints {
        push(&f.in_config(rel));
    }
    for (rel, _) in &f.rust_bins {
        push(&f.in_config(rel));
    }
    // T-ONB-01: los `main.go` de Go que `--init` escribiría en `dirs`.
    // `go_packages` no entra: no es una raíz de `dirs`, es la API que el
    // grafo productiza por su clave propia.
    for (rel, _) in &f.go_bins {
        push(&f.in_config(rel));
    }
    for (rel, _) in &f.rust_libs {
        push(&f.in_config(rel));
    }
    for (rel, _) in &f.rust_extra_dirs {
        push(&f.in_config(rel));
    }
    // T-RUST-19Y: `render` escribe los directorios con `/` final.
    for t in &f.test_dirs {
        push(&format!("{t}/"));
    }
    for t in &f.test_files {
        push(&f.in_config(t));
    }
    for t in &f.example_dirs {
        push(&format!("{t}/"));
    }
    // T-RUST-19AQ: `render` escribe los directorios de convención en
    // `dirs` (con `/` final); cuentan aquí cuando ninguna otra raíz ya
    // vive bajo ellos (p. ej. un `app/` vacío, sin archivos de
    // convención). Si sus archivos ya están contados, el directorio es
    // redundante y no se suma: la granularidad del aviso sigue siendo por
    // archivo (19V: una config que declara 1 de 3 archivos avisa 1/3).
    // Sin contarlos nunca, borrar a mano un directorio de convención
    // vacío no avisaría y se perdería 19AA; contándolos siempre, una
    // config recién generada avisaría desfasada.
    for (d, _) in &f.convention_dirs {
        let dir = f.in_config(d);
        let dir = if dir.ends_with('/') {
            dir
        } else {
            format!("{dir}/")
        };
        // `/`: la carpeta de convención es la raíz misma y lo cubre todo.
        if !v.iter().any(|r| dir == "/" || r.starts_with(dir.as_str())) {
            v.push(dir);
        }
    }
    v
}

/// Si la raíz derivada ya es raíz con la config cargada: bajo un `dirs`
/// declarado, como objetivo exacto en `[surfaces]`, o como archivo en
/// `[services]`. Para objetivos calificados (`a.py:main`) vale el
/// objetivo exacto o que su archivo ya sea raíz.
fn raiz_declarada(cfg: &mcview_facts::Config, rel: &str) -> bool {
    if cfg.is_root_dir(rel) {
        return true;
    }
    // Objetivo calificado (`a.py:main`): su archivo ya puede ser raíz.
    let archivo = entry_file(rel);
    for objetivos in cfg.surfaces.values() {
        for t in objetivos {
            if t == rel {
                return true;
            }
            let (f, _) = mcview_facts::split_surface_target(t);
            let f = if f.is_empty() { t.as_str() } else { f.as_str() };
            if f == rel || f == archivo {
                return true;
            }
        }
    }
    if let toml::Value::Table(servicios) = &cfg.services {
        for v in servicios.values() {
            if v.as_str().is_some_and(|s| s == rel || s == archivo) {
                return true;
            }
        }
    }
    false
}

fn classify_rel(dir_rel: &str, src_root: &str) -> String {
    if src_root == "." {
        return dir_rel.to_string();
    }
    if dir_rel == src_root {
        return ".".to_string();
    }
    if let Some(rest) = dir_rel.strip_prefix(&format!("{src_root}/")) {
        return rest.to_string();
    }
    // Fuera de la base: el oráculo recomputa contra la raíz del proyecto.
    dir_rel.to_string()
}

// -------------------------------------------------------------- detect: py

// --------------------------------------------------------------------- CLI

/// Ruta para mostrar: con `/`, sin el prefijo extendido de Windows.
fn ruta_para_mostrar(p: &Path) -> String {
    p.display()
        .to_string()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/")
}

/// T-ONB-03: `--init` en una subcarpeta de un repo git que tiene arriba
/// un `mcview.toml` o un manifiesto escribe donde se pidió, y avisa dónde
/// está esa raíz. Un paquete de un monorepo es un uso legítimo: avisa, no
/// falla. La búsqueda no pasa de la raíz del repo; sin repo no hay aviso.
fn aviso_raiz_superior(root: &Path) -> Option<String> {
    const MANIFIESTOS: &[&str] =
        &["Cargo.toml", "go.mod", "pyproject.toml", "setup.py", "package.json"];
    let cwd = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let git = cwd.ancestors().find(|a| a.join(".git").exists())?;
    let arriba: Vec<&Path> = cwd
        .ancestors()
        .skip(1)
        .take_while(|a| a.starts_with(git))
        .collect();
    // Una config ya escrita manda sobre un manifiesto más cercano, y nunca
    // se propone `--force`: borraría lo que alguien ajustó a mano.
    if let Some(dir) = arriba.iter().find(|a| a.join("mcview.toml").is_file()) {
        let dir = ruta_para_mostrar(dir);
        return Some(format!(
            "{dir} already has a mcview.toml. The one written here covers only this folder.\n    \
             To use the one above instead, delete this one and run mcview from here."
        ));
    }
    let (dir, manifiesto) = arriba.iter().find_map(|a| {
        let m = MANIFIESTOS.iter().find(|m| a.join(m).is_file())?;
        Some((ruta_para_mostrar(a), m))
    })?;
    Some(format!(
        "{dir} has a {manifiesto}: it looks like the project root. The mcview.toml written \
         here covers only this folder.\n    \
         To configure the project instead, run: cd {dir} && mcview --init"
    ))
}

/// Calcula y escribe la propuesta de `mcview.toml` en `root` (T-ONB-09):
/// la misma detección y render que `run`, sin su salida larga. Devuelve el
/// texto escrito. Falla sin escribir cuando no hay archivos de un lenguaje
/// soportado, igual que `run`. El llamador decide si el archivo ya existe:
/// `setup` solo lo invoca cuando el proyecto no está configurado.
pub(crate) fn proponer(root: &Path) -> Result<String, String> {
    let findings = detect(root, None, None);
    if findings.n_py + findings.n_ts + findings.n_rs + findings.n_go == 0 {
        return Err(format!(
            "no supported source files found under {}: mcview reads Python (.py), \
             TypeScript (.ts/.tsx), Rust (.rs) and Go (.go); nothing was written",
            ruta_para_mostrar(root)
        ));
    }
    let texto = render(root, &findings);
    let target = root.join("mcview.toml");
    std::fs::write(&target, &texto)
        .map_err(|e| format!("could not write {}: {e}", target.display()))?;
    Ok(texto)
}

pub fn run(json: bool, force: bool) -> i32 {
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut findings = detect(&root, None, None);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(findings_json(&findings))).unwrap()
        );
        return 0;
    }
    // T-ONB-03: sin ningún archivo de un lenguaje soportado no se escribe
    // nada (ni con `--force`): una config vacía diría «0 files» para
    // siempre. Con `--json` la forma se conserva tal cual, arriba.
    if findings.n_py + findings.n_ts + findings.n_rs + findings.n_go == 0 {
        eprintln!(
            "  no supported source files found under {}: mcview reads Python (.py), \
             TypeScript (.ts/.tsx), Rust (.rs) and Go (.go). Nothing was written; \
             add a source file in one of those languages and run mcview --init again.",
            ruta_para_mostrar(&root)
        );
        return 1;
    }
    let target = root.join("mcview.toml");
    if target.exists() && !force {
        eprintln!(
            "  {} already exists. Read it before replacing it — it may carry roots that were added because of a real false positive. Use --force to overwrite, or --json to see what it would derive.",
            target.display()
        );
        return 1;
    }
    // T-RUST-19I: `--init --force` re-deriva todo MENOS `[latency]` cuando
    // ya existe editada a mano: la tabla del usuario manda sobre los
    // defectos (también vale vacía: vaciarla a propósito es una edición).
    if force {
        if let Ok(text) = std::fs::read_to_string(&target) {
            if let Ok(doc) = toml::from_str::<toml::Value>(&text) {
                if matches!(doc.get("latency"), Some(toml::Value::Table(_))) {
                    findings.latency_sinks = mcview_facts::latency_sinks_of(doc.get("latency"))
                        .into_iter()
                        .map(|s| (s.patron, s.clase))
                        .collect();
                }
                // T-RUST-19AR: `--init --force` conserva los puntos de carga
                // declarados a mano (`[roots] plugin_entrypoints`): la lista
                // del dueño manda sobre la detección, igual que `[latency]`.
                if let Some(vals) = doc.get("roots").and_then(|r| r.get("plugin_entrypoints")) {
                    let mut v: Vec<String> = Vec::new();
                    match vals {
                        toml::Value::Array(items) => {
                            for i in items {
                                if let Some(s) = i.as_str() {
                                    v.push(s.to_owned());
                                }
                            }
                        }
                        toml::Value::String(s) => v.push(s.clone()),
                        _ => {}
                    }
                    findings.plugin_entrypoints = v;
                }
            }
        }
    }
    if let Err(e) = std::fs::write(&target, render(&root, &findings)) {
        eprintln!("{e}");
        return 1;
    }
    println!("\n  wrote {}", target.display());
    // T-ONB-03: en una subcarpeta, el aviso de la raíz va con el resumen.
    if let Some(aviso) = aviso_raiz_superior(&root) {
        println!("\n  ⚠ {aviso}");
    }
    if findings.language == "rust" {
        let rc = rust_root_counts(&findings);
        println!(
            "  rust · {} .rs files · {} crate(s) · {} bin(s) · {} published lib(s) · {} tests/ dir(s) · {} examples/benches dir(s)",
            findings.n_rs, rc.crates, rc.bins, rc.libs, rc.tests, rc.extra_dirs
        );
        let d = declaradas(&findings);
        println!(
            "  declared roots: {} product · {} test · {} other",
            d.product.len(),
            d.tests,
            d.dirs.len() - d.product.len() - d.tests
        );
        // T-RUST-19AL retorno (h): si el manifiesto eligió y quedó una
        // carpeta de otro lenguaje, el resumen la nombra.
        for n in findings.notes.iter().filter(|n| n.contains("sin medir")) {
            println!("  {}", display(n));
        }
    } else if findings.language == "go" {
        // T-RUST-19AL: el resumen informa los dos lenguajes (cuenta TS)
        // y la ruta del módulo como raíz de la decisión.
        println!("  go · {} .go files · {} .ts/.tsx", findings.n_go, findings.n_ts);
        if !findings.go_module.is_empty() {
            println!("  module {}", display(&findings.go_module));
        }
        let shown = |n: &&String| n.contains("sin medir") || n.starts_with("no go.mod");
        for n in findings.notes.iter().filter(shown) {
            println!("  {}", display(n));
        }
    } else {
        let n_dec = findings.decorators.len();
        let n_ent = findings.entrypoints.len();
        println!(
            "  {} · {} .py · {} .ts/.tsx",
            findings.language, findings.n_py, findings.n_ts
        );
        let n_conv = findings
            .convention_roots
            .as_ref()
            .map(|v| v.len())
            .unwrap_or(0);
        println!(
            "  {} registration decorator(s) · {} route method(s) · {} entrypoint(s){}",
            n_dec,
            findings.route_methods.len(),
            n_ent,
            if n_conv > 0 {
                format!(" · {n_conv} loaded by framework CONVENTION")
            } else {
                String::new()
            }
        );
        // T-RUST-19Y: cuántos directorios de ejemplos y archivos de test
        // sueltos declaró (informativo; las raíces ya están en el toml).
        if !findings.example_dirs.is_empty() || !findings.test_files.is_empty() {
            println!(
                "  {} example dir(s) · {} loose test file(s)",
                findings.example_dirs.len(),
                findings.test_files.len()
            );
        }
    }
    // T-RUST-19FD: la nota de la raíz que no se estrechó sale también en
    // el resumen, con la misma redacción que lleva el toml.
    for n in findings
        .notes
        .iter()
        .filter(|n| n.contains("would be left outside the root"))
    {
        println!("  {}", display(n));
    }
    if solo_raices_sin_producto(&findings) {
        println!("\n  ⚠ only test roots were found: no product root is declared, so the census");
        println!("    will not serve until you declare where this project starts (see mcview.toml).");
    }
    if !has_real_root(&findings) {
        println!("\n  ⚠ nothing real was found: no root is declared, so code nobody calls");
        println!("    will read as dead. Put the files that start this project in `dirs`: the file");
        println!("    says how.");
    }
    // T-RUST-19DQ: el cierre dice, en orden, cómo juzgar si las raíces están
    // bien: leer el archivo (cada raíz dice de dónde salió; las candidatas
    // comentadas se juzgan con el usuario), mirar el censo y el mapa, y
    // preguntar algo cuya respuesta ya se conoce. Si algo no calza, se
    // corrigen las raíces y se vuelve a medir.
    println!("\n  Next, in order:");
    println!("    1. Read mcview.toml: every root says where it came from, and the");
    println!("       commented candidates are yours to judge with the user.");
    println!("    2. mcview              the census: roots vs files, and DEAD_CANDIDATE");
    println!("       (hundreds in a healthy repo usually means missing roots; zero in");
    println!("       an old repo, too many).");
    println!("    3. mcview --map        does the mass look like your system?");
    println!("    4. mcview --orient <X> ask it something whose answer you already know");
    println!("    If a step does not fit, fix the roots and re-run 2 and 3. Only then");
    println!("    believe a number.");
    // T-RUST-18K: el generado solo se informa (área `generated`, M-417).
    if findings.generated.is_empty() {
        println!("  generated: none detected");
    } else {
        let muestra: Vec<String> = findings
            .generated
            .iter()
            .take(12)
            .map(|s| display(s))
            .collect();
        let resto = findings.generated.len().saturating_sub(muestra.len());
        let cola = if resto > 0 {
            format!(" … and {resto} more")
        } else {
            String::new()
        };
        println!(
            "  generated: {} file(s) ({}{}) — informative only, still indexed",
            findings.generated.len(),
            muestra.join(", "),
            cola
        );
    }
    // T-RUST-19AS: el resumen nombra lo externo (con el porqué de cada
    // entrada); sin entradas dice que no hay, como el generado.
    if findings.external.is_empty() {
        println!("  external: none detected");
    } else {
        let muestra: Vec<String> = findings
            .external
            .iter()
            .take(12)
            .map(|(d, _)| display(d))
            .collect();
        let resto = findings.external.len().saturating_sub(muestra.len());
        let cola = if resto > 0 {
            format!(" … and {resto} more")
        } else {
            String::new()
        };
        println!(
            "  external: {} dir(s) ({}{}) — read for calls, no findings",
            findings.external.len(),
            muestra.join(", "),
            cola
        );
    }
    // T-RUST-19DE: the same card the hook and the MCP instructions carry,
    // from the single source in `crate::card::CARD` (no hand copy).
    println!("\nThe command for each question:\n{}", crate::card::CARD);
    println!();
    0
}

#[cfg(test)]
mod tests {
    use super::common::*;
    use super::python::*;
    use std::collections::BTreeSet;

    #[test]
    fn main_block_names_the_call_not_the_file() {
        // T-RUST-18I: `sys.exit(main())`, `asyncio.run(main())` y la llamada
        // directa cuentan como UNA sola llamada a lo definido en el archivo.
        let defs: BTreeSet<String> = ["main", "ayuda"].iter().map(|s| s.to_string()).collect();
        assert_eq!(
            main_block_func(
                "def main():\n    pass\n\nif __name__ == \"__main__\":\n    main()\n",
                &defs
            ),
            Some("main".to_string())
        );
        assert_eq!(
            main_block_func(
                "def main():\n    pass\n\nif __name__ == '__main__':\n    sys.exit(main())\n",
                &defs
            ),
            Some("main".to_string())
        );
        assert_eq!(
            main_block_func(
                "def main():\n    pass\n\nif __name__ == \"__main__\":\n    asyncio.run(main())\n",
                &defs
            ),
            Some("main".to_string())
        );
        // `raise SystemExit(main())` (agent-relay) también es una sola.
        assert_eq!(
            main_block_func(
                "def main():\n    pass\n\nif __name__ == \"__main__\":\n    raise SystemExit(main())\n",
                &defs
            ),
            Some("main".to_string())
        );
        // Una línea: `if __name__ == "__main__": main()`.
        assert_eq!(
            main_block_func(
                "def main():\n    pass\n\nif __name__ == \"__main__\": main()\n",
                &defs
            ),
            Some("main".to_string())
        );
        // Dos llamadas locales: ambiguo, archivo entero.
        assert_eq!(
            main_block_func(
                "def main():\n    pass\ndef ayuda():\n    pass\n\nif __name__ == \"__main__\":\n    ayuda()\n    main()\n",
                &defs
            ),
            None
        );
        // Llamada a lo importado (no definido aquí): archivo entero.
        let defs_otro: BTreeSet<String> = ["otro"].iter().map(|s| s.to_string()).collect();
        assert_eq!(
            main_block_func(
                "from hand import arranca\n\nif __name__ == \"__main__\":\n    arranca()\n",
                &defs_otro
            ),
            None
        );
        // Sin bloque: nada.
        assert_eq!(main_block_func("def main():\n    pass\n", &defs), None);
    }

    #[test]
    fn server_starter_names_the_enclosing_func() {
        // T-RUST-18I: la marca dentro de `serve()` califica `serve`.
        assert_eq!(
            server_starter_func("def serve():\n    httpd.serve_forever()\n"),
            Some("serve".to_string())
        );
        assert_eq!(
            server_starter_func(
                "import x\n\ndef cmd():\n    x.uvicorn.run(app)\n\ndef otro():\n    pass\n"
            ),
            Some("cmd".to_string())
        );
        // Marca a nivel de módulo: el archivo entero corre al importarse.
        assert_eq!(server_starter_func("import x\nuvicorn.run(app)\n"), None);
        // Marca dentro del `__main__` sin `def` que la contenga: nada.
        assert_eq!(
            server_starter_func(
                "def f():\n    pass\n\nif __name__ == \"__main__\":\n    uvicorn.run(app)\n"
            ),
            None
        );
        // Sin marca: nada.
        assert_eq!(server_starter_func("def f():\n    pass\n"), None);
    }

    #[test]
    fn script_entries_keep_module_and_func() {
        // T-RUST-18I: `[project.scripts]` declara módulo Y función.
        let scripts = |src: &str| console_scripts(&toml::from_str(src).unwrap());
        let s = |x: &str| x.to_string();
        let src = "[project]\nname = \"x\"\n\n[project.scripts]\nrun = \"c:main\"\nfoo = \"app.main:main\"\n";
        assert_eq!(
            scripts(src),
            vec![
                (s("run"), s("c"), Some(s("main"))),
                (s("foo"), s("app.main"), Some(s("main"))),
            ]
        );
        // Sin sección: nada; sin `:`: se ignora como antes.
        assert!(scripts("[project]\nname = \"x\"\n").is_empty());
        assert!(scripts("[project.scripts]\nrun = \"c\"\n").is_empty());
        // Extras y atributos son válidos en Python: queda el módulo.
        assert_eq!(
            scripts("[project.scripts]\na = \"m:f [extra]\"\nb = \"m:C.f\"\n"),
            vec![(s("a"), s("m"), None), (s("b"), s("m"), None)]
        );
    }

    #[test]
    fn decorator_names_follow_the_oracle_rules() {
        // `a` → a, `a.b` → a.b, `a.b.c` → c; subíndice/llamada de llamada → nada.
        let src = "\
@register
def a(): pass

@pkg.register(1, 2)
def b(): pass

@x.y.z
def c(): pass

@handlers[0]
def d(): pass

@dataclass
class E: pass

class F:
    @register
    def m(self): pass

@register
def g(): pass

TPL = '''
@router.get(\"/x\")
def inside_string(): pass
'''
";
        let names = scan_module_level_decorators(src);
        assert_eq!(names, vec!["register", "pkg.register", "z", "register"]);
    }

    #[test]
    fn glob_matches_workspace_patterns() {
        assert!(seg_match(
            &"*".chars().collect::<Vec<_>>(),
            &"alfa".chars().collect::<Vec<_>>()
        ));
        assert!(seg_match(
            &"crate-?".chars().collect::<Vec<_>>(),
            &"crate-1".chars().collect::<Vec<_>>()
        ));
        assert!(!seg_match(
            &"crate-?".chars().collect::<Vec<_>>(),
            &"crate-12".chars().collect::<Vec<_>>()
        ));
        assert!(seg_match(
            &"[a-c]x".chars().collect::<Vec<_>>(),
            &"bx".chars().collect::<Vec<_>>()
        ));
        assert!(!seg_match(
            &"[!a-c]x".chars().collect::<Vec<_>>(),
            &"bx".chars().collect::<Vec<_>>()
        ));
    }

    /// Los de `fuentes` que el índice toma por generados: el oráculo de
    /// `Lector`, que resuelve lo mismo con otra lectura.
    fn generados(dir: &std::path::Path, fuentes: &[&str]) -> Vec<String> {
        use mcview_facts::generated::{
            is_generated_with, load_gitattributes, DEFAULT_GENERATED_DIRS, DEFAULT_GENERATED_FILES,
        };
        let attrs = load_gitattributes(dir);
        fuentes
            .iter()
            .filter(|rel| {
                is_generated_with(dir, rel, &attrs, DEFAULT_GENERATED_DIRS, DEFAULT_GENERATED_FILES)
            })
            .map(|rel| rel.to_string())
            .collect()
    }

    /// T-OPT-11: el conjunto de generados que `detect` informa es el mismo
    /// que da el índice archivo por archivo, aunque salga de la misma lectura que
    /// hacen los detectores de lenguaje (aquí, `detect_py`).
    #[test]
    fn generados_igual_que_el_indice_en_python() {
        let dir = crate::tmp_test::fixture("opt11-py");
        let w = |rel: &str, texto: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, texto).unwrap();
        };
        w("a.py", "// @generated by x\nprint(1)\n");
        w("b.py", "print(2)\n");
        w("c.ts", "// DO NOT EDIT\n");
        w(".gitattributes", "b.py linguist-generated\n");
        let f = super::detect(&dir, None, None);
        assert_eq!(f.generated, generados(&dir, &["a.py", "b.py", "c.ts"]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-OPT-11: ídem por el camino paralelo de `detect_ts` (server actions)
    /// y las rutas conocidas del detector de generados.
    #[test]
    fn generados_igual_que_el_indice_en_typescript() {
        let dir = crate::tmp_test::fixture("opt11-ts");
        let w = |rel: &str, texto: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, texto).unwrap();
        };
        w("package.json", r#"{"name":"x","version":"1.0.0"}"#);
        w("src/a.ts", "// @generated by x\nexport const a = 1;\n");
        w("src/b.ts", "export const b = 2;\n");
        w("src/c.gen.ts", "export const c = 3;\n");
        w(".gitattributes", "src/b.ts linguist-generated\n");
        let f = super::detect(&dir, None, None);
        assert_eq!(
            f.generated,
            generados(&dir, &["src/a.ts", "src/b.ts", "src/c.gen.ts"])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests_19aq {
    //! Candados (d)(e) de T-RUST-19AQ: una config recién generada cuadra con
    //! lo que `--status` detecta (misma fuente que `render`); quitar una
    //! raíz a mano mantiene el aviso (19AA intacto).
    use super::{aviso_desfasada, detect};
    use super::render::render;

    fn mktree(name: &str) -> crate::tmp_test::Dir {
        let dir = crate::tmp_test::fixture(name);
        dir
    }

    fn w(dir: &std::path::Path, rel: &str, content: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    fn genera(dir: &std::path::Path) -> String {
        let f = detect(dir, None, None);
        let t = render(dir, &f);
        std::fs::write(dir.join("mcview.toml"), &t).unwrap();
        t
    }

    fn aviso(dir: &std::path::Path) -> Option<String> {
        let cfg = mcview_facts::Config::load(&dir.join("mcview.toml")).expect("el toml generado parsea");
        aviso_desfasada(&cfg, &dir.join("mcview.toml"), None)
    }

    /// T-RUST-19AQ (d): `--init` en un árbol limpio y luego `--status` ⇒
    /// sin aviso de raíces.
    #[test]
    fn recien_generado_no_avisa() {
        let dir = mktree("limpio");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","dependencies":{"next":"14.0.0"}}"#);
        w(&dir, "app/dashboard/page.tsx", "export default function P() {}\n");
        w(&dir, "src/index.ts", "export const y = 2;\n");
        genera(&dir);
        assert_eq!(aviso(&dir), None, "recién generado no avisa");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19AQ (d2): un `app/` vacío (sin archivos de convención) tampoco
    /// avisa recién generado: el directorio de convención es raíz declarada.
    #[test]
    fn app_vacio_recien_generado_no_avisa() {
        let dir = mktree("vacio");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","dependencies":{"next":"14.0.0"}}"#);
        w(&dir, "app/.gitkeep", "");
        w(&dir, "src/index.ts", "export const y = 2;\n");
        genera(&dir);
        assert_eq!(aviso(&dir), None, "app vacío no avisa: {:?}", std::fs::read_to_string(dir.join("mcview.toml")).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19AQ (e): la misma config con una raíz menos ⇒ el aviso sigue
    /// saliendo (no se pierde 19AA).
    #[test]
    fn config_con_una_raiz_menos_avisa() {
        let dir = mktree("editada");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","dependencies":{"next":"14.0.0"}}"#);
        w(&dir, "app/dashboard/page.tsx", "export default function P() {}\n");
        w(&dir, "src/index.ts", "export const y = 2;\n");
        let t = genera(&dir);
        assert!(t.contains("\"app/\""), "el toml declara app/: {t}");
        let editada = t.replace("\"app/\"", "\"otra/\"");
        std::fs::write(dir.join("mcview.toml"), &editada).unwrap();
        assert!(aviso(&dir).is_some(), "quitar una raíz avisa (19AA)");
        let _ = std::fs::remove_dir_all(&dir);
    }
}