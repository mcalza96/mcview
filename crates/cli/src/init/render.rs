use std::collections::{BTreeSet};
use std::path::{Path, PathBuf};
use super::common::{Findings, has_real_root, basename_posix, entry_file};




// ------------------------------------------------------------------ render

fn project_name(root: &Path) -> String {
    let abs: PathBuf = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(root)
    };
    let mut norm = PathBuf::new();
    for c in abs.components() {
        match c {
            std::path::Component::RootDir => norm.push("/"),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                norm.pop();
            }
            std::path::Component::Normal(s) => norm.push(s),
            std::path::Component::Prefix(p) => norm.push(p.as_os_str()),
        }
    }
    norm.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "project".to_string())
}

/// Clave única para `[services]` (T-RUST-18H retorno): el tallo del archivo
/// (`index` de `index.ts`) colisiona en cuanto dos paquetes exportan un
/// `index` — el toml repetía `index = ...` y no parseaba (openship, línea
/// 58: duplicate key). Primer candidato el tallo; si está tomado, se califica
/// subiendo por los directorios (saltando `src`/`lib`/`app`/`pages`, que no
/// discriminan) hasta desempatar; último recurso, sufijo `-2`, `-3`.
/// Solo `[A-Za-z0-9_-]` (clave TOML sin comillas); lo demás va a `_`.
fn unique_service_key(rel: &str, used: &mut BTreeSet<String>) -> String {
    fn clean(s: &str) -> String {
        let c: String = s
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if c.is_empty() {
            "_".to_string()
        } else {
            c
        }
    }
    const SKIP: &[&str] = &["src", "lib", "app", "pages"];
    let base = basename_posix(rel);
    let stem = match base.rfind('.') {
        Some(i) => &base[..i],
        None => base,
    };
    let mut chain: Vec<&str> = vec![stem];
    let mut cands: Vec<String> = vec![clean(stem)];
    if let Some(i) = rel.rfind('/') {
        for seg in rel[..i].rsplit('/') {
            if SKIP.contains(&seg) {
                continue;
            }
            chain.push(seg);
            cands.push(
                chain
                    .iter()
                    .rev()
                    .map(|s| clean(s))
                    .collect::<Vec<_>>()
                    .join("-"),
            );
        }
    }
    for cand in &cands {
        if used.insert(cand.clone()) {
            return cand.clone();
        }
    }
    let full = cands.last().cloned().unwrap_or_else(|| "_".to_string());
    let mut n = 2usize;
    loop {
        let cand = format!("{full}-{n}");
        if used.insert(cand.clone()) {
            return cand;
        }
        n += 1;
    }
}

fn pad_to(s: &str, width: usize) -> String {
    let n = s.chars().count();
    if n >= width {
        s.to_string()
    } else {
        format!("{}{}", s, " ".repeat(width - n))
    }
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Lo que `render` escribe en `dirs` y `product_dirs`. El resumen de `--init`
/// cuenta esto mismo: con una cuenta aparte anunciaba otra cosa. Vacío si no
/// hay ninguna raíz que declarar.
#[derive(Default)]
pub(crate) struct Declaradas {
    pub dirs: Vec<String>,
    pub product: Vec<String>,
    /// Cuántas de `dirs` son tests.
    pub tests: usize,
}

pub(crate) fn declaradas(f: &Findings) -> Declaradas {
    // Páginas de Next cuyo paquete no declara directorio de convención ni
    // entradas: con solo los tests en `dirs`, los tests serían las únicas
    // raíces.
    let sin_carpeta = f.convention_roots.as_ref().is_some_and(|v| !v.is_empty())
        && f.entrypoints.is_empty()
        && f.convention_dirs.is_empty();
    if sin_carpeta || !has_real_root(f) {
        return Declaradas::default();
    }
    // Los ARCHIVOS entrypoint, no su directorio padre — TODOS, no solo 10:
    // en un monorepo (openship, 47) truncar dejaba raíces fuera de `dirs`.
    // Las entradas calificadas (`a.py:main`) NO van a `dirs`: el archivo
    // entero como raíz es justo lo que impide discriminar (T-RUST-18I); su
    // llamada va a `[surfaces]`, que siembra ese solo símbolo como raíz.
    let mut dirs: Vec<String> = f
        .entrypoints
        .iter()
        .filter(|(rel, _)| !rel.contains(':'))
        .map(|(rel, _)| f.in_config(rel))
        .collect();
    if !f.rust_bins.is_empty() {
        let mut rebuilt: Vec<String> = f.rust_bins.iter().map(|(rel, _)| f.in_config(rel)).collect();
        rebuilt.extend(dirs);
        dirs = rebuilt;
    }
    // T-ONB-01: los `package main` con `func main()` son producto, como
    // los bins de Rust: van a `dirs` y quedan en `product` (la primera
    // copia de `dirs` de abajo).
    for (rel, _) in &f.go_bins {
        let rel = f.in_config(rel);
        if !dirs.contains(&rel) {
            dirs.push(rel);
        }
    }
    let mut product = dirs.clone();
    if !f.rust_libs.is_empty() {
        dirs.extend(f.rust_libs.iter().map(|(rel, _)| f.in_config(rel)));
    }
    // T-RUST-19Y: ejemplos y archivos de test sueltos son raíces (van a
    // `dirs`) pero no producto. Los duplicados se evitan como en el resto.
    for t in &f.example_dirs {
        let dir = format!("{t}/");
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    let sin_tests = dirs.len();
    for t in &f.test_files {
        let rel = f.in_config(t);
        if !dirs.contains(&rel) {
            dirs.push(rel);
        }
    }
    for t in &f.test_dirs {
        if !dirs.contains(&format!("{t}/")) {
            dirs.push(format!("{t}/"));
        }
    }
    let tests = dirs.len() - sin_tests;
    for (d, _) in &f.rust_extra_dirs {
        let dir = f.in_config(d);
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    // Convención del framework (M-466): los directorios que el framework
    // carga por nombre son raíces y son producto. Sin ellos, `dirs` solo
    // llevaría las entradas de `package.json` y las páginas quedarían DEAD.
    for (d, _) in &f.convention_dirs {
        let dir = f.in_config(d);
        let dir = if dir.ends_with('/') {
            dir
        } else {
            format!("{dir}/")
        };
        if !dirs.contains(&dir) {
            dirs.push(dir.clone());
        }
        if !product.contains(&dir) {
            product.push(dir);
        }
    }
    Declaradas { dirs, product, tests }
}

/// T-ONB-01 (punto 5): hay raíces declaradas pero ninguna de producto
/// (solo tests —o ejemplos—) y tampoco paquetes Go de biblioteca que
/// productizar. El resumen de `--init` y el archivo avisan lo mismo.
pub(crate) fn solo_raices_sin_producto(f: &Findings) -> bool {
    let d = declaradas(f);
    !d.dirs.is_empty() && d.product.is_empty() && f.go_packages.is_empty()
}

/// El `.toml` propuesto, con la procedencia de cada raíz al lado.
pub fn render(root: &Path, f: &Findings) -> String {
    let name = project_name(root);
    let src_root = &f.src_root;
    let in_config = |rel: &str| f.in_config(rel);
    let door_label = |rel: &str| -> String {
        let in_cfg = in_config(rel);
        let dirname = match in_cfg.rfind('/') {
            Some(i) => &in_cfg[..i],
            None => "",
        };
        let parts: Vec<&str> = dirname
            .split('/')
            .filter(|x| !x.is_empty() && !(x.starts_with('(') && x.ends_with(')')))
            .filter(|x| !["app", "src", "pages"].contains(x))
            .collect();
        if parts.is_empty() {
            "root".to_string()
        } else {
            parts.join("-")
        }
    };

    let mut l: Vec<String> = vec![
        "# Generated by `mcview --init`. It is a PROPOSAL, not a verdict — review it.".into(),
        "#".into(),
        "# Every root below says where it came from. That comment is the point: a config whose"
            .into(),
        "# roots came out of `[project.scripts]` can be audited; one that came out of somebody's"
            .into(),
        "# judgement cannot, and in six months nobody knows whether a line is there for a reason."
            .into(),
        "#".into(),
        "# Before believing any number this produces, run the four checks in the `mcview`"
            .into(),
        "# skill (skills/mcview, references/instalar.md) — above all the first: if the root count approaches the file count, the roots"
            .into(),
        "# are wrong and every later measurement is noise wearing the shape of data.".into(),
        "".into(),
        "[project]".into(),
        format!("name = \"{name}\""),
        format!("root = \"{src_root}\""),
    ];
    if f.language != "python" {
        l.push(format!("language = \"{}\"", f.language));
    }
    for n in &f.notes {
        l.push(format!("# {n}"));
    }

    // T-RUST-19AS: código externo (vendorizado). Se sigue leyendo para
    // resolver llamadas —lo que el proyecto llama de ahí cuenta como
    // uso—, pero no produce hallazgos: ni DEAD_CANDIDATE, ni homónimos,
    // ni copias entre tipos. Cada entrada dice por qué; borra una línea
    // para volver a contar esa carpeta como código propio.
    //
    // OJO TOML: va aquí, dentro de `[project]` (antes de `[roots]`). Tras
    // cualquier otra cabecera caería en esa tabla y el lector no la vería.
    if !f.external.is_empty() {
        l.push("".into());
        l.push("# External (vendored) code: still read to resolve calls — what the".into());
        l.push("# project calls from here counts as use — but it produces no".into());
        l.push("# findings: no DEAD_CANDIDATE, no homonyms, no cross-type copies.".into());
        l.push("# Delete a line to count that folder as your own code again.".into());
        for (dir, why) in &f.external {
            l.push(format!("#   {} — {why}", in_config(dir)));
        }
        let ps: Vec<String> = f
            .external
            .iter()
            .map(|(d, _)| format!("\"{}\"", in_config(d)))
            .collect();
        l.push(format!("external = [{}]", ps.join(", ")));
    }

    l.push("".into());
    l.push("[roots]".into());

    if !f.decorators.is_empty() {
        l.push(
            "# Decorators that REGISTER into a dispatch dict: their target is reachable by".into(),
        );
        l.push("# name and no call graph edge points at it. Each one below is used across".into());
        l.push("# several files, which is what tells a registry from a local helper.".into());
        for (dec, uses, nfiles, example) in f.decorators.iter().take(8) {
            l.push(format!(
                "#   {dec}: {uses} uses in {nfiles} files (e.g. {example})"
            ));
        }
        let names: Vec<String> = f
            .decorators
            .iter()
            .take(8)
            .map(|d| format!("\"{}\"", d.0))
            .collect();
        l.push(format!("decorators = [{}]", names.join(", ")));
    }

    if !f.route_methods.is_empty() {
        l.push(
            "# HTTP routes: `@<object>.<method>(...)`. The framework calls these; nothing".into(),
        );
        l.push("# in the code does.".into());
        let ms: Vec<String> = f.route_methods.iter().map(|m| format!("\"{m}\"")).collect();
        l.push(format!("route_methods = [{}]", ms.join(", ")));
        let os_: Vec<String> = f
            .route_objects
            .iter()
            .take(6)
            .map(|o| format!("\"{o}\""))
            .collect();
        l.push(format!("route_objects = [{}]", os_.join(", ")));
    }

    for (dec, uses, nfiles, example) in f.maybe_decorators.iter().take(6) {
        l.push(format!(
            "#   candidate — `{dec}`: {uses} uses but only in {nfiles} file ({example}). One file is not enough to declare a registry; look at it."
        ));
    }
    for (obj, n) in f.maybe_route_objects.iter().take(4) {
        l.push(format!(
            "#   candidate — `{obj}` is decorated on with a NON-http method {n} times: if it registers protocol handlers, add it to route_objects."
        ));
    }

    if !f.entrypoints.is_empty() {
        l.push("# Processes that actually start. Each root is what the process CALLS".into());
        l.push("# (`file:func` — what `__main__`, the server start or `[project.scripts]`".into());
        l.push("# invokes), or the whole file when no single call can be named — which is".into());
        l.push("# what keeps reachability able to discriminate.".into());
        for (rel, why) in f.entrypoints.iter().take(10) {
            l.push(format!("#   {} — {why}", in_config(rel)));
        }
        if f.entrypoints.len() > 10 {
            l.push(format!(
                "#   … and {} more entrypoints, all listed in `dirs`, `[services]` and `[surfaces]` below",
                f.entrypoints.len() - 10
            ));
        }
    }

    if !f.rust_bins.is_empty() {
        l.push("# Rust binaries that start a process: each workspace member's [[bin]]".into());
        l.push("# (declared path), src/main.rs or src/bin/*.rs. Files, not directories — the same rule.".into());
        for (rel, why) in &f.rust_bins {
            l.push(format!("#   {} — {why}", in_config(rel)));
        }
    }

    if !f.rust_libs.is_empty() {
        l.push("# A library crate no binary reaches: its `src/lib.rs` is the entrance".into());
        l.push("# (a published lib without binaries — an internal lib is reached from".into());
        l.push("# the bins and needs no root).".into());
        for (rel, why) in &f.rust_libs {
            l.push(format!("#   {} — {why}", in_config(rel)));
        }
    }

    if !f.go_bins.is_empty() {
        l.push("# Go binaries that start a process: each `package main` file with".into());
        l.push("# `func main()` (cmd/*/main.go included). Files, not directories — the same rule.".into());
        for (rel, why) in &f.go_bins {
            l.push(format!("#   {} — {why}", in_config(rel)));
        }
    }

    let Declaradas { dirs, product, .. } = declaradas(f);

    if let Some(conv) = &f.convention_roots {
        l.push("#".into());
        l.push(format!(
            "# {} files are loaded BY NAME by the framework",
            conv.len()
        ));
        if f.convention_dirs.is_empty() {
            l.push("#   (page/layout/route/loading/error/not-found/…), but none of their directories is".into());
            l.push("#   declared here: add the ones this project serves to `dirs` and `product_dirs`.".into());
        } else {
            l.push(
                "#   (page/layout/route/loading/error/not-found/…). They are roots and they are product, and they"
                    .into(),
            );
            l.push(
                "#   are found by convention: each framework directory below declares one, so"
                    .into(),
            );
            l.push(
                "#   that what only it touches is not read as dead, and it is product so it is"
                    .into(),
            );
            l.push("#   not read as tests.".into());
        }
        for (rel, why) in f.convention_dirs.iter().take(10) {
            l.push(format!("#   {} — {why}", in_config(rel)));
        }
        if f.convention_dirs.len() > 10 {
            l.push(format!(
                "#   … and {} more framework directories, all listed in `dirs` and `product_dirs` below",
                f.convention_dirs.len() - 10
            ));
        }
    }

    if !has_real_root(f) {
        l.push("".into());
        l.push("#".into());
        l.push(
            "# ⚠ NOTHING REAL WAS FOUND: no registration decorators, no HTTP routes, no process"
                .into(),
        );
        l.push(
            "#   entrypoint. NO ROOT IS DECLARED (`dirs` are path prefixes"
                .into(),
        );
        l.push(
            "#   relative to `root`), so code nobody calls will read as dead. Find what really"
                .into(),
        );
        l.push("#   starts this project and declare those files here, e.g.".into());
        l.push("#   dirs = [\"path/to/main_file\"]. See the `mcview` skill (skills/mcview, references/instalar.md).".into());
    }

    if solo_raices_sin_producto(f) {
        l.push("".into());
        l.push(
            "# ⚠ ONLY TEST ROOTS WERE FOUND: every root above is a test (or an example),"
                .into(),
        );
        l.push(
            "#   and none of them is product. The census will not serve until you declare"
                .into(),
        );
        l.push(
            "#   where this project starts: declare those files as roots and as product"
                .into(),
        );
        l.push(
            "#   (or, for a Go library, the package folders in `go_packages` below).".into(),
        );
    }

    if !dirs.is_empty() {
        let ds: Vec<String> = dirs.iter().map(|d| format!("\"{d}\"")).collect();
        l.push(format!("dirs = [{}]", ds.join(", ")));
    }
    if !product.is_empty() {
        l.push(
            "# …of those, the ones that are NOT tests. Without this second list the heat map"
                .into(),
        );
        l.push("# and the paths fill up with tests and bury the real system.".into());
        let ps: Vec<String> = product.iter().map(|d| format!("\"{d}\"")).collect();
        l.push(format!("product_dirs = [{}]", ps.join(", ")));
    }

    if !f.go_packages.is_empty() {
        l.push(if f.go_bins.is_empty() {
            "# Go library packages: this module has no `main`, so it is a library and".into()
        } else {
            "# Go library packages: their modules have no `main`, so each is a library and".into()
        });
        l.push("# its API is the exported names of these packages. One entry per package".into());
        l.push("# folder, declared here and NOT in `dirs`: no recursion (a subfolder is".into());
        l.push("# not covered), and nothing under `internal/` is API.".into());
        for (dir, why) in &f.go_packages {
            l.push(format!("#   {} — {why}", in_config(dir)));
        }
        let ps: Vec<String> = f
            .go_packages
            .iter()
            .map(|(d, _)| format!("\"{}\"", in_config(d)))
            .collect();
        l.push(format!("go_packages = [{}]", ps.join(", ")));
    }

    if !f.plugin_entrypoints.is_empty() {
        l.push(
            "# Entry points the host loads BY NAME (declared by the project,".into(),
        );
        l.push("# kept from the previous config by `--init --force`).".into());
        let ps: Vec<String> = f
            .plugin_entrypoints
            .iter()
            .map(|p| format!("\"{p}\""))
            .collect();
        l.push(format!("plugin_entrypoints = [{}]", ps.join(", ")));
    }
    {
        let declaradas: BTreeSet<&str> =
            f.plugin_entrypoints.iter().map(|s| s.as_str()).collect();
        let pendientes: Vec<&(String, String)> = f
            .plugin_candidates
            .iter()
            .filter(|(t, _)| {
                t.rsplit(':').next().is_some_and(|n| !declaradas.contains(n))
            })
            .collect();
        if !pendientes.is_empty() {
            l.push(
                "# Plugin load points the host may call BY NAME (T-RUST-19AR):".into(),
            );
            l.push(
                "# module-level factories returning an instance of a class with an".into(),
            );
            l.push(
                "# external (dotted) base. None of this is a root yet: uncomment".into(),
            );
            l.push(
                "# the line and keep only what your host actually loads.".into(),
            );
            // M-778: la línea propuesta se descomenta TAL CUAL (nombres
            // desnudos, como los lee `[roots] plugin_entrypoints`); el
            // archivo y la clase van en la evidencia de abajo, no en la
            // clave (la forma `ruta:NOMBRE` no siembra nada y `--status`
            // avisa).
            let mut nombres: Vec<&str> = pendientes
                .iter()
                .filter_map(|(t, _)| t.rsplit(':').next())
                .collect();
            nombres.sort_unstable();
            nombres.dedup();
            let ps: Vec<String> = nombres.iter().map(|n| format!("\"{n}\"")).collect();
            l.push(format!("# plugin_entrypoints = [{}]", ps.join(", ")));
            for (target, why) in pendientes.iter().take(10) {
                let (archivo, func) = target
                    .rsplit_once(':')
                    .unwrap_or((target.as_str(), "?"));
                l.push(format!("#   {archivo} — {func} {why}"));
            }
            if pendientes.len() > 10 {
                l.push(format!(
                    "#   … and {} more factory candidates, same rule",
                    pendientes.len() - 10
                ));
            }
        }
    }

    if !f.scratch_dirs.is_empty() {
        l.push("".into());
        l.push("# A scratch pad is not the system: it is where things get tried. Measured".into());
        l.push("# here, leaving it in added 33 symbols to the inventory and diluted every".into());
        l.push("# percentage computed over it.".into());
        l.push("[exclude]".into());
        let ps: Vec<String> = f
            .scratch_dirs
            .iter()
            .map(|d| format!("\"^{d}/\""))
            .collect();
        l.push(format!("patterns = [{}]", ps.join(", ")));
    }

    if !f.test_dirs.is_empty()
        || !f.test_files.is_empty()
        || !f.aux_dirs.is_empty()
        || !f.example_dirs.is_empty()
    {
        l.push("".into());
        l.push(
            "# An auxiliary directory is cold BY DESIGN: tooling, benchmarks, evaluation.".into(),
        );
        l.push("# Without declaring it, the map reads it as dead periphery.".into());
        l.push("[areas]".into());
        if !f.aux_dirs.is_empty() {
            let ps: Vec<String> = f.aux_dirs.iter().map(|d| format!("\"{d}/\"")).collect();
            l.push(format!("auxiliary = [{}]", ps.join(", ")));
        }
        if !f.example_dirs.is_empty() {
            // T-RUST-19Y: área propia de ejemplos, fuera de producto. Cada
            // archivo bajo estos directorios es raíz (está en `dirs`), así
            // que lo que solo un ejemplo toca no sale DEAD.
            let ps: Vec<String> = f.example_dirs.iter().map(|d| format!("\"{d}/\"")).collect();
            l.push(format!("examples = [{}]", ps.join(", ")));
        }
        if !f.test_dirs.is_empty() || !f.test_files.is_empty() {
            // T-RUST-19D: los tests de Next.js viven junto al código
            // (`*.test.*`, `*.spec.*`) o en `__tests__/` a cualquier
            // profundidad: enumerar cada directorio a mano rota en cuanto
            // aparece uno nuevo. Se declara el patrón, no la lista.
            //
            // T-RUST-19Y: además, cada archivo de test fuera de un
            // directorio de test (`test_*.py`, `conftest.py`,
            // `*.test.ts`…) se nombra uno por uno: un patrón `**` no casa
            // con el `startswith` de `area_of` y el archivo quedaría en
            // `core`.
            if f.language == "typescript" {
                let mut ps: Vec<String> = vec![
                    "\"**/__tests__/**\"".to_string(),
                    "\"**/*.test.*\"".to_string(),
                    "\"**/*.spec.*\"".to_string(),
                ];
                for t in &f.test_files {
                    ps.push(format!("\"{}\"", in_config(t)));
                }
                l.push(format!("test = [{}]", ps.join(", ")));
            } else {
                let mut ps: Vec<String> =
                    f.test_dirs.iter().map(|d| format!("\"{d}/\"")).collect();
                for t in &f.test_files {
                    let rel = format!("\"{}\"", in_config(t));
                    if !ps.contains(&rel) {
                        ps.push(rel);
                    }
                }
                l.push(format!("test = [{}]", ps.join(", ")));
            }
        }
    }

    if !f.test_dirs.is_empty() || !f.test_files.is_empty() {
        l.push("".into());
        l.push("[duplicates]".into());
        l.push(
            "# Tests MUST be roots (or everything only they touch comes out dead), but their"
                .into(),
        );
        l.push(
            "# internal duplication is noise: two near-identical tests are normal, not debt."
                .into(),
        );
        let mut ps: Vec<String> = f.test_dirs.iter().map(|d| format!("\"{d}/\"")).collect();
        for t in &f.test_files {
            let rel = format!("\"{}\"", in_config(t));
            if !ps.contains(&rel) {
                ps.push(rel);
            }
        }
        l.push(format!("exclude = [{}]", ps.join(", ")));
    }

    if !f.entrypoints.is_empty() {
        l.push("".into());
        l.push(
            "# One entry per process that starts. What each service REACHES is derived from".into(),
        );
        l.push(
            "# the graph, not declared — that is why a file can belong to several at once,".into(),
        );
        l.push("# which is the truth about a shared `services/` directory.".into());
        l.push("[services]".into());
        // Claves únicas: el tallo solo (`index`) colisiona entre paquetes y
        // el toml no parseaba (openship: `index` ×4). Se califica por
        // paquete/directorio hasta desempatar.
        //
        // El valor es el ARCHIVO, aunque la raíz sea su llamada (`a.py:main`
        // en `[surfaces]`): el alcance del proceso se calcula sobre el grafo
        // y una llamada sola lo recortaría por construcción (T-RUST-18I).
        let mut used: BTreeSet<String> = BTreeSet::new();
        let mut svc_files: Vec<(String, String)> = Vec::new();
        for (rel, why) in &f.entrypoints {
            let file = in_config(entry_file(rel));
            if !svc_files.iter().any(|(f, _)| f == &file) {
                svc_files.push((file, why.clone()));
            }
        }
        for (file, why) in &svc_files {
            let svc = unique_service_key(file, &mut used);
            let left = format!("{svc} = \"{file}\"");
            l.push(format!("{}# {why}", pad_to(&left, 46)));
        }

        // Entradas calificadas (`a.py:main`): la raíz es la llamada, no el
        // archivo. Van a `[surfaces]` —`file:symbol` siembra ESE símbolo como
        // raíz— agrupadas por archivo; los nombres son tallos propuestos,
        // la agrupación por responsabilidad la declara el dueño.
        let qualified: Vec<(&str, &str)> = f
            .entrypoints
            .iter()
            .filter(|(rel, _)| rel.contains(':'))
            .map(|(rel, why)| (rel.as_str(), why.as_str()))
            .collect();
        if !qualified.is_empty() {
            l.push("".into());
            l.push("# Process entries: WHAT each process CALLS, not the file it lives in.".into());
            l.push("# Declaring the file would make every symbol in it a root and".into());
            l.push("# reachability could not discriminate. Group and RENAME these doors by".into());
            l.push("# responsibility; the targets are what the measurement found.".into());
            l.push("[surfaces]".into());
            let mut grouped: Vec<(String, Vec<String>)> = Vec::new();
            for (rel, _) in &qualified {
                let target = in_config(rel);
                let file = in_config(entry_file(rel));
                match grouped.iter_mut().find(|(f, _)| f == &file) {
                    Some((_, ts)) => {
                        if !ts.contains(&target) {
                            ts.push(target);
                        }
                    }
                    None => grouped.push((file, vec![target])),
                }
            }
            let mut used_door: BTreeSet<String> = BTreeSet::new();
            for (file, targets) in &grouped {
                let door = unique_service_key(file, &mut used_door);
                let ts: Vec<String> = targets.iter().map(|t| format!("\"{t}\"")).collect();
                let left = format!("{door} = [{}]", ts.join(", "));
                let why = f
                    .entrypoints
                    .iter()
                    .find(|(rel, _)| in_config(rel) == targets[0])
                    .map(|(_, w)| w.as_str())
                    .unwrap_or("");
                l.push(format!("{}# {why}", pad_to(&left, 46)));
            }
        }
    }

    if !f.decorators.is_empty() {
        l.push("".into());
        l.push(
            "# A registration decorator is also a SEAM: whoever consumes this project by".into(),
        );
        l.push(
            "# name comes in through the id it registers. Derived from the same finding that"
                .into(),
        );
        l.push(
            "# produced `[roots] decorators` — the rest of the section cannot be derived.".into(),
        );
        l.push("[seams]".into());
        let ns: Vec<String> = f
            .decorators
            .iter()
            .take(8)
            .map(|d| format!("\"{}\"", d.0))
            .collect();
        l.push(format!("exports_tool = [{}]", ns.join(", ")));
    }

    // Costuras de red por defecto (T-RUST-19I, vista latency 2/3, M-468):
    // derivadas de las dependencias del package.json; editables — un
    // `--init --force` posterior conserva la tabla editada a mano.
    if !f.latency_sinks.is_empty() {
        l.push("".into());
        l.push("# Network seams: calls that leave the process, derived from package.json deps — edit freely, `--init --force` keeps your hand-edited [latency].".into());
        l.push("[latency]".into());
        l.push("sinks = [".into());
        for (patron, clase) in &f.latency_sinks {
            l.push(format!("  {{ patron = \"{patron}\", clase = \"{clase}\" }},"));
        }
        l.push("]".into());
    }

    if let Some(doors) = &f.door_candidates {
        if !doors.is_empty() {
            l.push("".into());
            l.push(
                "# THE DOORS A USER ENTERS THROUGH. Uncomment, GROUP and NAME them — the grouping"
                    .into(),
            );
            l.push(
                "# is the part no measurement can give you: these files declare routes, but which"
                    .into(),
            );
            l.push(
                "# ones are 'the web app' and which are 'the Telegram webhook' is a statement"
                    .into(),
            );
            l.push(
                "# about the product. Until this exists, any flow starting from a module begins at"
                    .into(),
            );
            l.push("# its heaviest symbol, which is a guess dressed as an entry point.".into());
            l.push("# [surfaces]".into());
            for (rel, n) in doors.iter().take(12) {
                let cuenta = if *n > 1 {
                    format!("{n} routes")
                } else {
                    "loaded by convention".to_string()
                };
                let linea = format!("# \"{}\" = [\"{}\"]", door_label(rel), in_config(rel));
                let pad = (62usize).saturating_sub(char_len(&linea)).max(1);
                l.push(format!("{linea}{}# {cuenta}", " ".repeat(pad)));
            }
            if doors.len() > 12 {
                l.push(format!(
                    "#   … and {} more files declaring routes, left out to keep this readable — not because they are not doors.",
                    doors.len() - 12
                ));
            }
        }
    }

    l.push("".into());
    l.push(
        "# NOT written here, and not by omission — nothing in the file system knows them:".into(),
    );
    l.push(
        "#   [modules]   the lines of work. A module is NOT a directory: 'retrieval' can live"
            .into(),
    );
    l.push(
        "#               in three at once. Declaring them by responsibility is what makes the"
            .into(),
    );
    l.push(
        "#               map readable; declaring them by folder measures physical proximity."
            .into(),
    );
    l.push(
        "#               Not derivable, and this was MEASURED, not assumed: MCL over the call"
            .into(),
    );
    l.push(
        "#               graph covers 33% of the symbols in groups of at most 40, which are".into(),
    );
    l.push(
        "#               SUB-modules. Proposing them gave 61 lines covering 16% of the files —"
            .into(),
    );
    l.push(
        "#               worse than the directory fallback, which at least covers all of it."
            .into(),
    );
    l.push(
        "#               `mcview --modules` uses those groups for what they do measure: whether"
            .into(),
    );
    l.push(
        "#               a line you declared is really one thing (SPLIT) or two names for one"
            .into(),
    );
    l.push("#               (MERGED).".into());
    l.push(
        "#   [seams]     the rest of it: the tables, the routes and the literals through which"
            .into(),
    );
    l.push("#               this project joins others.".into());
    l.push("#   [[locks]]   the contracts over connections.".into());
    l.push("# See the `mcview` skill (skills/mcview, references/instalar.md).".into());
    // T-RUST-19DE: la misma tarjeta del hook y del MCP, desde `card::CARD`
    // (una fuente, sin copia a mano). Comentada línea por línea para que el
    // toml siga siendo toml.
    l.push("#".into());
    l.push("# The command for each question (the same card the hook and the MCP carry):".into());
    for linea in crate::card::CARD.lines() {
        l.push(format!("# {linea}"));
    }
    l.push("".into());

    let lineas: Vec<String> = l.into_iter().map(lista_larga_por_linea).collect();
    lineas.join("\n")
}

/// Largo desde el que una lista se escribe con una entrada por línea.
const LISTA_LARGA: usize = 400;

/// Parte una línea `clave = ["a", "b", …]` larga en una entrada por línea.
///
/// Con cientos de pruebas, `dirs`, `test` y `exclude` eran tres líneas de
/// decenas de miles de caracteres: leer el comienzo del archivo las traía
/// enteras. Solo cambia la escritura: si las dos formas no se leen igual, o
/// no es una lista de textos, la línea queda como estaba.
fn lista_larga_por_linea(linea: String) -> String {
    if linea.len() <= LISTA_LARGA || linea.starts_with('#') {
        return linea;
    }
    let Some((clave, resto)) = linea.split_once(" = [\"") else {
        return linea;
    };
    let Some(dentro) = resto.strip_suffix("\"]") else {
        return linea;
    };
    let mut partida = format!("{clave} = [\n");
    for entrada in dentro.split("\", \"") {
        partida.push_str(&format!("  \"{entrada}\",\n"));
    }
    partida.push(']');
    let leida = |t: &str| toml::from_str::<toml::Value>(t).ok();
    match (leida(&linea), leida(&partida)) {
        (Some(a), Some(b)) if a == b => partida,
        _ => linea,
    }
}

#[cfg(test)]
mod tests_lista_larga {
    use super::lista_larga_por_linea;

    fn linea(n: usize) -> String {
        let rutas: Vec<String> = (0..n).map(|i| format!("\"apps/web/prueba_{i}.test.ts\"")).collect();
        format!("dirs = [{}]", rutas.join(", "))
    }

    #[test]
    fn una_lista_larga_va_una_por_linea_y_se_lee_igual() {
        let antes = linea(50);
        let ahora = lista_larga_por_linea(antes.clone());
        assert_eq!(ahora.lines().count(), 52);
        assert_eq!(
            toml::from_str::<toml::Value>(&antes).unwrap(),
            toml::from_str::<toml::Value>(&ahora).unwrap()
        );
    }

    #[test]
    fn lo_corto_los_comentarios_y_lo_que_no_es_lista_quedan_igual() {
        let rara = format!("nombre = \"{}\"", "x".repeat(500));
        let con_comillas = format!("dirs = [\"a\\\", \\\"b\", \"{}\"]", "y".repeat(500));
        for l in [linea(3), format!("# {}", linea(50)), rara] {
            assert_eq!(lista_larga_por_linea(l.clone()), l);
        }
        assert_eq!(
            toml::from_str::<toml::Value>(&con_comillas).unwrap(),
            toml::from_str::<toml::Value>(&lista_larga_por_linea(con_comillas.clone())).unwrap()
        );
    }
}

pub(crate) fn findings_json(f: &Findings) -> serde_json::Value {
    use serde_json::json;
    let dec = |rows: &[(String, usize, usize, String)]| {
        json!(rows
            .iter()
            .map(|(a, b, c, d)| json!([a, b, c, d]))
            .collect::<Vec<_>>())
    };
    let pairs = |rows: &[(String, usize)]| {
        json!(rows.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>())
    };
    let pairs_s = |rows: &[(String, String)]| {
        json!(rows.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>())
    };
    let mut map = serde_json::Map::new();
    map.insert("language".into(), json!(f.language));
    map.insert("n_py".into(), json!(f.n_py));
    map.insert("n_ts".into(), json!(f.n_ts));
    map.insert("n_rs".into(), json!(f.n_rs));
    map.insert("n_go".into(), json!(f.n_go));
    map.insert("decorators".into(), dec(&f.decorators));
    map.insert("maybe_decorators".into(), dec(&f.maybe_decorators));
    map.insert("route_methods".into(), json!(f.route_methods));
    map.insert("route_objects".into(), json!(f.route_objects));
    map.insert("maybe_route_objects".into(), pairs(&f.maybe_route_objects));
    map.insert("entrypoints".into(), pairs_s(&f.entrypoints));
    map.insert("test_dirs".into(), json!(f.test_dirs));
    map.insert("test_files".into(), json!(f.test_files));
    map.insert("example_dirs".into(), json!(f.example_dirs));
    map.insert("aux_dirs".into(), json!(f.aux_dirs));
    map.insert("scratch_dirs".into(), json!(f.scratch_dirs));
    map.insert("src_root".into(), json!(f.src_root));
    map.insert("generated".into(), json!(f.generated));
    map.insert("notes".into(), json!(f.notes));
    map.insert(
        "external".into(),
        json!(f
            .external
            .iter()
            .map(|(a, b)| json!([a, b]))
            .collect::<Vec<_>>()),
    );
    // Orden de inserción como en el dict del oráculo: la clave de cada camino
    // aparece solo cuando ese camino corrió.
    if f.language == "rust" {
        map.insert("rust_crates".into(), json!(f.rust_crates));
        map.insert("rust_bins".into(), pairs_s(&f.rust_bins));
        map.insert("rust_libs".into(), pairs_s(&f.rust_libs));
        map.insert("rust_extra_dirs".into(), pairs_s(&f.rust_extra_dirs));
    }
    if f.language == "go" {
        // T-RUST-19AL: la ruta del módulo viaja en el JSON, como las
        // claves por lenguaje del resto (solo cuando Go corrió).
        if !f.go_module.is_empty() {
            map.insert("go_module".into(), json!(f.go_module));
        }
        map.insert("go_bins".into(), pairs_s(&f.go_bins));
        map.insert("go_packages".into(), pairs_s(&f.go_packages));
    } else if f.language == "typescript" {
        let conv = f.convention_roots.as_deref().unwrap_or_default();
        if !conv.is_empty() {
            map.insert("convention_roots".into(), json!(conv));
        }
        // Sin archivos de convención (react-router, astro, sveltekit) el
        // toml declara igual estas carpetas.
        if !conv.is_empty() || !f.convention_dirs.is_empty() {
            map.insert("convention_dirs".into(), pairs_s(&f.convention_dirs));
        }
        if let (false, Some(doors)) = (conv.is_empty(), &f.door_candidates) {
            map.insert("door_candidates".into(), pairs(doors));
        }
    } else if let Some(doors) = &f.door_candidates {
        map.insert("door_candidates".into(), pairs(doors));
    }
    if !f.latency_sinks.is_empty() {
        map.insert("latency_sinks".into(), pairs_s(&f.latency_sinks));
    }
    // T-RUST-19AR: solo cuando el camino Python detectó algo (como el resto
    // de claves por camino).
    if !f.plugin_candidates.is_empty() {
        map.insert("plugin_candidates".into(), pairs_s(&f.plugin_candidates));
    }
    serde_json::Value::Object(map)
}

#[cfg(test)]
mod tests_19ar_retorno {
    //! Candado (f) de T-RUST-19AR (M-778): la línea que propone `--init`
    //! se descomenta tal cual (nombres detectados; archivo y clase en la
    //! evidencia, no en la clave). La mitad viva la cubre (d) en
    //! `graph/tests/plugin_19ar.rs`: declarado el nombre desnudo,
    //! `PLUGIN_ENTRY` y su clase viven.
    use super::*;

    fn hallazgos() -> Findings {
        Findings {
            language: "python".to_owned(),
            src_root: ".".to_owned(),
            plugin_candidates: vec![(
                "src/x/plugin.py:PLUGIN_ENTRY".to_owned(),
                "returns P() (class with external base)".to_owned(),
            )],
            ..Default::default()
        }
    }

    #[test]
    fn la_linea_propuesta_se_descomenta_tal_cual() {
        let toml = render(Path::new("demo"), &hallazgos());
        let linea = toml
            .lines()
            .find(|l| l.starts_with("# plugin_entrypoints = "))
            .expect("propone la clave comentada");
        // Sin editar: quitar `# ` deja una línea válida de `[roots]`.
        let viva = linea.strip_prefix("# ").unwrap().to_owned();
        assert_eq!(viva, "plugin_entrypoints = [\"PLUGIN_ENTRY\"]");
        let doc: toml::Value = toml::from_str(&format!("[roots]\n{viva}\n")).expect("parsea tal cual");
        let nombres: Vec<String> = doc
            .get("roots")
            .and_then(|r| r.get("plugin_entrypoints"))
            .and_then(toml::Value::as_array)
            .map(|a| a.iter().filter_map(toml::Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        assert_eq!(nombres, vec!["PLUGIN_ENTRY".to_owned()]);
        // La evidencia (archivo y clase) va aparte, nunca en la clave.
        assert!(
            toml.lines().any(|l| l.contains("src/x/plugin.py")
                && l.contains("PLUGIN_ENTRY")
                && l.contains("P()")),
            "archivo y clase en la evidencia: {toml}"
        );
        assert!(
            !toml.lines().any(|l| l.contains("plugin.py:PLUGIN_ENTRY")),
            "la forma ruta:NOMBRE no aparece: {toml}"
        );
    }
}
