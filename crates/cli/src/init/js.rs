use std::collections::{BTreeSet};
use std::path::{Path, PathBuf};
use mcview_extract::typescript::{
    ASTRO_ROUTE_DECORATOR, ASTRO_VERBS, REACT_ROUTER_ROOT_DECORATOR, REACT_ROUTER_ROOT_EXPORTS,
};
use super::common::{Findings, read, is_aux, workflow_roots, under_external, join_rel, normpath, basename_posix, WalkDir, workspace_dirs, Lector, cabecera_generada};





// -------------------------------------------------------------- detect: ts

/// Nombres que Next.js carga por NOMBRE dentro del App Router (T-RUST-19D):
/// además de `page`/`layout`/`route` (que ya estaban), `loading`, `error`,
/// `not-found`, `template`, `global-error` y `default` (rutas paralelas).
/// Vale cualquier extensión de código JS/TS (`page.js` en un proyecto JS es
/// la misma convención que `page.tsx`); fuera quedan `.d.ts` y los
/// componentes con mayúscula (`Error.tsx` no es la convención `error`).
fn is_js_code_file(name: &str) -> bool {
    const EXTS: &[&str] = &["ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs"];
    if name.ends_with(".d.ts") {
        return false;
    }
    match name.rsplit_once('.') {
        Some((_, ext)) => EXTS.contains(&ext.to_ascii_lowercase().as_str()),
        None => false,
    }
}

fn is_next_convention_file(name: &str) -> bool {
    const STEMS: &[&str] = &[
        "page",
        "layout",
        "template",
        "error",
        "loading",
        "not-found",
        "global-error",
        "default",
        "route",
    ];
    if !is_js_code_file(name) {
        return false;
    }
    match name.rsplit_once('.') {
        Some((stem, _)) => STEMS.contains(&stem),
        None => false,
    }
}

/// Tallo de convención con puerta propia (`page`, `route`): lo que el
/// usuario entra por URL. `error`/`loading`/`not-found` los renderiza el
/// framework, no son puertas y no van a `[surfaces]`.
fn is_next_door_file(rel: &str) -> bool {
    let base = basename_posix(rel);
    let stem = match base.rsplit_once('.') {
        Some((s, _)) => s,
        None => base,
    };
    stem == "page" || stem == "route"
}

pub(crate) fn detect_ts(root: &Path, walked: &[WalkDir], out: &mut Findings, lector: &mut Lector) {
    let mut conv: Vec<(String, bool)> = Vec::new();
    let mut has_next_conv = false;
    let mut has_rr_conv = false;
    for d in walked {
        for f in &d.files {
            let rel = if d.rel == "." {
                f.clone()
            } else {
                format!("{}/{}", d.rel, f)
            };
            // T-RUST-19AQ: la convención de Next solo vale con `next`
            // declarado en el `package.json` más cercano y bajo uno de sus
            // directorios de convención (`app/`, `src/app/`, `pages/`,
            // `src/pages/`). Sin framework o fuera de sitio es un módulo
            // común, no una raíz por convención.
            if is_next_convention_file(f) && framework_convention_cover(root, &rel, "next") {
                has_next_conv = true;
                let door = is_next_door_file(&rel);
                conv.push((rel, door));
            } else if is_js_code_file(f)
                && !is_aux(&rel, &out.src_root)
                && framework_convention_cover(root, &rel, "@react-router/dev")
            {
                has_rr_conv = true;
                conv.push((rel, true));
            }
        }
    }
    if !conv.is_empty() {
        // T-RUST-19AB: las convenciones se declaran relativas a la raíz del
        // proyecto (el paquete con el framework), no al directorio donde se
        // corrió `--init`. Con raíz `.` es identidad.
        let base = out.src_root.clone();
        let mut conv_paths: Vec<String> = Vec::with_capacity(conv.len());
        let mut doors: Vec<(String, usize)> = Vec::new();
        for (r, is_door) in conv {
            let stripped = if base != "." {
                r.strip_prefix(&format!("{base}/")).unwrap_or(&r).to_string()
            } else {
                r
            };
            if is_door {
                doors.push((stripped.clone(), 1usize));
            }
            conv_paths.push(stripped);
        }
        out.door_candidates = Some(doors);
        let label = match (has_next_conv, has_rr_conv) {
            (true, true) => "Next.js / React Router",
            (false, true) => "React Router app/routes/…",
            _ => "Next.js page/layout/route/loading/error/…",
        };
        out.notes.push(format!(
            "{} files loaded by framework convention ({label}) — those are the roots, declared below",
            conv_paths.len()
        ));
        out.convention_roots = Some(conv_paths);
    }
    detect_next_special_roots(root, walked, out);
    detect_server_actions(root, walked, out, lector);
    detect_astro_endpoints(root, walked, out);
    detect_react_router_routes(root, walked, out);
    detect_react_router_root(root, walked, out);
    // Entradas declaradas en cada package.json (T-RUST-18H), la raíz y los
    // paquetes del workspace: sin las de los paquetes, un monorepo como
    // runonweb (19 entradas en `packages/runonweb`) no propone ninguna raíz
    // y cae al fallback caro. Solo archivos reales: un `main` que apunta a
    // `dist/` (salida de build) no es una raíz.
    let extra_pkg = out.js_extra_pkg.clone();
    for pkg_dir in js_package_dirs_extra(root, extra_pkg.as_deref()) {
        let manifest = if pkg_dir.is_empty() {
            root.join("package.json")
        } else {
            root.join(&pkg_dir).join("package.json")
        };
        let Ok(src) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let why = if pkg_dir.is_empty() {
            "declared in package.json".to_string()
        } else {
            format!("declared in {pkg_dir}/package.json")
        };
        let mut seen_here: BTreeSet<String> = BTreeSet::new();
        for target in js_package_entry_targets(&src) {
            let rel = normpath(&join_rel(&pkg_dir, &target));
            if rel.starts_with("..") || rel == "." {
                continue;
            }
            if !root.join(&rel).is_file() || !seen_here.insert(rel.clone()) {
                continue;
            }
            if !out.entrypoints.iter().any(|(e, _)| e == &rel) {
                out.entrypoints.push((rel, why.clone()));
            }
        }
    }
    // Entradas de librería compilada → fuentes (T-RUST-19N): `main`/`types`/
    // `bin`/`exports` que apuntan a `dist/` no existen en el árbol (es salida
    // de build) y el pase de arriba las calla; aquí se traducen vía tsconfig
    // (`outDir`/`rootDir`, con `extends`) o `src/` paralelo y se declaran
    // como raíces; lo irresoluble queda dicho en el toml.
    detect_compiled_entries(root, walked, out);
    // Directorios de convención del framework (M-466, retorno 2 T-RUST-18H):
    // lo que el framework carga por nombre (`app/` de Next, `app/routes` de
    // react-router, `src/pages` de astro, `src/routes` de sveltekit) no sale
    // de `package.json`, así que sin esto queda fuera de `dirs` y sus
    // páginas se leen como DEAD.
    out.convention_dirs = js_framework_convention_dirs_extra(root, out.js_extra_pkg.as_deref());
    // T-RUST-19Y, punto 3 (lado TS): `node x.js`, `tsx x.ts`, `bash x.sh`
    // en `.github/workflows/*.yml` son raíces con comentario de origen.
    // Sin excepciones por área: si CI lo corre, es una entrada.
    for (rel, why) in workflow_roots(root) {
        // T-RUST-19AS: lo externo no da raíces aunque CI lo invoque.
        if under_external(&rel, &out.external) {
            continue;
        }
        if !out.entrypoints.iter().any(|(e, _)| e == &rel) {
            out.entrypoints.push((rel, why));
        }
    }
    // Costuras de red por defecto (T-RUST-19I, vista latency 2/3, M-468).
    detect_latency_sinks(root, out);
}

// -------------------------------------------- detect: next special roots

/// Dependencia de framework → sus directorios de convención (T-RUST-19AB):
/// la misma tabla que `js_framework_convention_dirs` deriva por manifiesto;
/// también decide qué directorios nunca son la raíz del proyecto y qué
/// paquete anidado sí lo es. General por framework, nunca por nombre de
/// repo, carpeta o paquete conocido.
pub(crate) const JS_FRAMEWORK_CONVENTIONS: &[(&str, &[&str])] = &[
    ("next", &["app", "src/app", "pages", "src/pages"]),
    ("react-router", &["app/routes"]),
    ("@react-router/dev", &["app/routes"]),
    ("astro", &["src/pages"]),
    ("sveltekit", &["src/routes"]),
];

/// Nombres de dependencia declarados en un manifiesto (`dependencies`,
/// `devDependencies` o `peerDependencies`).
fn js_has_dep(manifest: &serde_json::Value, name: &str) -> bool {
    ["dependencies", "devDependencies", "peerDependencies"]
        .iter()
        .any(|k| {
            manifest
                .get(k)
                .and_then(|d| d.as_object())
                .is_some_and(|d| d.contains_key(name))
        })
}

/// Nombres de dependencia declarados en un manifiesto (`dependencies`,
/// `devDependencies` o `peerDependencies`).
fn js_dep_names(manifest: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    for k in ["dependencies", "devDependencies", "peerDependencies"] {
        if let Some(deps) = manifest.get(k).and_then(|d| d.as_object()) {
            out.extend(deps.keys().cloned());
        }
    }
    out
}

/// Costuras de red por defecto (T-RUST-19I, vista latency 2/3, M-468):
/// `[latency] sinks` según las dependencias del `package.json` de la raíz
/// y de cada paquete del workspace (unión). `fetch` y `ky` van siempre;
/// el resto solo si su dependencia está. Orden canónico fijo para un
/// `--init` determinista. La igualación de patrones la define la vista
/// (parte 3 de M-468); aquí solo se declaran.
fn latency_sinks_for(deps: &BTreeSet<String>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![
        ("fetch".to_string(), "http".to_string()),
        ("ky.*".to_string(), "http".to_string()),
    ];
    let has = |name: &str| deps.contains(name);
    if deps.iter().any(|d| d.starts_with("@supabase/")) {
        for (patron, clase) in [
            ("*.from", "db"),
            ("*.rpc", "db"),
            ("*.auth.getUser", "auth"),
            ("*.auth.getSession", "auth"),
            ("*.storage.from", "db"),
        ] {
            out.push((patron.to_string(), clase.to_string()));
        }
    }
    if has("@prisma/client") {
        for (patron, clase) in [
            ("prisma.*.find*", "db"),
            ("prisma.*.create*", "db"),
            ("prisma.*.update*", "db"),
            ("prisma.*.delete*", "db"),
            ("*.$queryRaw*", "db"),
        ] {
            out.push((patron.to_string(), clase.to_string()));
        }
    }
    if has("axios") {
        out.push(("axios.*".to_string(), "http".to_string()));
    }
    if has("drizzle-orm") {
        for (patron, clase) in [
            ("db.select", "db"),
            ("db.insert", "db"),
            ("db.update", "db"),
            ("db.delete", "db"),
            ("db.execute", "db"),
        ] {
            out.push((patron.to_string(), clase.to_string()));
        }
    }
    if has("pg") {
        out.push(("*.query".to_string(), "db".to_string()));
    }
    if has("mongodb") {
        out.push(("collection.*".to_string(), "db".to_string()));
    }
    if has("redis") || has("ioredis") {
        out.push(("redis.*".to_string(), "db".to_string()));
    }
    out
}

/// Deriva `latency_sinks` (T-RUST-19I): unión de dependencias de la raíz y
/// de los paquetes del workspace. Sin `package.json` en la raíz no hay
/// sección: nada de donde derivar.
fn detect_latency_sinks(root: &Path, out: &mut Findings) {
    if !root.join("package.json").is_file() {
        return;
    }
    let mut deps: BTreeSet<String> = BTreeSet::new();
    let extra_pkg = out.js_extra_pkg.clone();
    for pkg_dir in js_package_dirs_extra(root, extra_pkg.as_deref()) {
        let manifest_path = if pkg_dir.is_empty() {
            root.join("package.json")
        } else {
            root.join(&pkg_dir).join("package.json")
        };
        let Ok(src) = std::fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&src) else {
            continue;
        };
        deps.extend(js_dep_names(&manifest));
    }
    out.latency_sinks = latency_sinks_for(&deps);
}

/// `middleware`/`proxy`/`instrumentation.ts` en la raíz del paquete o en su
/// `src/` (T-RUST-19D): Next.js los llama por NOMBRE y UBICACIÓN (el
/// proxy/middleware en cada petición, `instrumentation.register()` al
/// arrancar) aunque nada los importe. Sin declararlos como entradas quedan
/// fuera de `dirs` y salen DEAD. Vale cualquier extensión de código JS/TS;
/// fuera queda `.d.ts`. Se revisa cada paquete del workspace (`""` = la
/// raíz): en un monorepo el middleware vive en `apps/web/`, no en `/`.
/// (T-RUST-19AC): solo valen si el `package.json` más cercano al archivo
/// declara `next` en `dependencies`/`devDependencies`/`peerDependencies`;
/// sin `next` cercano no es proxy Next y no se declara (falso positivo).
fn is_next_special_root(name: &str) -> bool {
    const NAMES: &[&str] = &["middleware", "proxy", "instrumentation"];
    const EXTS: &[&str] = &["ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs"];
    if name.ends_with(".d.ts") {
        return false;
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) => {
            NAMES.contains(&stem) && EXTS.contains(&ext.to_ascii_lowercase().as_str())
        }
        None => false,
    }
}

fn detect_next_special_roots(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    let mut hits: Vec<String> = Vec::new();
    let extra_pkg = out.js_extra_pkg.clone();
    for pkg_dir in js_package_dirs_extra(root, extra_pkg.as_deref()) {
        for sub in ["", "src"] {
            let dir_rel = if pkg_dir.is_empty() {
                if sub.is_empty() {
                    ".".to_string()
                } else {
                    sub.to_string()
                }
            } else if sub.is_empty() {
                pkg_dir.clone()
            } else {
                format!("{pkg_dir}/{sub}")
            };
            let Some(wd) = walked.iter().find(|d| d.rel == dir_rel) else {
                continue;
            };
            for f in &wd.files {
                if !is_next_special_root(f) {
                    continue;
                }
                let rel = if dir_rel == "." {
                    f.clone()
                } else {
                    format!("{dir_rel}/{f}")
                };
                if !hits.contains(&rel) {
                    hits.push(rel);
                }
            }
        }
    }
    hits.sort();
    for rel in hits {
        // T-RUST-19AC: sin `next` en el `package.json` más cercano no es
        // middleware Next (un `middleware.ts` genérico no es proxy).
        if !nearest_pkg_declares_next(root, &rel) {
            continue;
        }
        if !out.entrypoints.iter().any(|(e, _)| e == &rel) {
            out.entrypoints.push((
                rel,
                "Next.js proxy/middleware/instrumentation — called by the framework by location, not imported".to_string(),
            ));
        }
    }
}

/// ¿Declara `next` este manifiesto ya leído (T-RUST-19AC)? Vale en
/// `dependencies`, `devDependencies` o `peerDependencies`; la comparación
/// es por nombre exacto de dependencia, nunca por repo, carpeta o paquete.
fn manifest_src_declares_next(src: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(src) else {
        return false;
    };
    ["dependencies", "devDependencies", "peerDependencies"]
        .iter()
        .any(|k| {
            v.get(k)
                .and_then(|d| d.as_object())
                .is_some_and(|d| d.contains_key("next"))
        })
}

/// La convención de Next solo vale con Next declarado y en su sitio
/// (T-RUST-19AQ): el archivo cuenta como raíz por convención si el
/// `package.json` más cercano al archivo declara `next` Y el archivo vive
/// bajo uno de sus directorios de convención (`app/`, `src/app/`, `pages/`,
/// `src/pages/`). Sin el framework no hay convención (`src/store/loading.ts`
/// en un repo sin `next` es un módulo común), y fuera de `app/` o `pages/`
/// un `page.ts` es solo un nombre (`lib/page.ts` no es una ruta). General
/// por framework (la tabla `JS_FRAMEWORK_CONVENTIONS`), nunca por nombre de
/// repo, carpeta o paquete conocido.
fn framework_convention_cover(root: &Path, rel: &str, dep: &str) -> bool {
    let subs: &[&str] = JS_FRAMEWORK_CONVENTIONS
        .iter()
        .find(|(d, _)| *d == dep)
        .map(|(_, s)| *s)
        .unwrap_or(&[]);
    let mut dir: String = match rel.rsplit_once('/') {
        Some((d, _)) => d.to_string(),
        None => ".".to_string(),
    };
    loop {
        let manifest = if dir == "." {
            root.join("package.json")
        } else {
            root.join(&dir).join("package.json")
        };
        if manifest.is_file() {
            let Ok(src) = std::fs::read_to_string(&manifest) else {
                return false;
            };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&src) else {
                return false;
            };
            if !js_has_dep(&v, dep) {
                return false;
            }
            let resto = if dir == "." {
                rel
            } else {
                let pref = format!("{dir}/");
                let Some(r) = rel.strip_prefix(&pref) else {
                    return false;
                };
                r
            };
            return subs.iter().any(|s| resto.starts_with(&format!("{s}/")));
        }
        if dir == "." {
            return false;
        }
        dir = match dir.rsplit_once('/') {
            Some((p, _)) => p.to_string(),
            None => ".".to_string(),
        };
    }
}

/// ¿Declara `next` el `package.json` más cercano al archivo (T-RUST-19AC)?
/// Sube desde el directorio del archivo hasta la raíz: el primer
/// `package.json` que exista decide. Sin manifiesto cercano no hay Next.
fn nearest_pkg_declares_next(root: &Path, rel: &str) -> bool {
    let mut dir: String = match rel.rsplit_once('/') {
        Some((d, _)) => d.to_string(),
        None => ".".to_string(),
    };
    loop {
        let manifest = if dir == "." {
            root.join("package.json")
        } else {
            root.join(&dir).join("package.json")
        };
        if manifest.is_file() {
            let Ok(src) = std::fs::read_to_string(&manifest) else {
                return false;
            };
            return manifest_src_declares_next(&src);
        }
        if dir == "." {
            return false;
        }
        dir = match dir.rsplit_once('/') {
            Some((p, _)) => p.to_string(),
            None => ".".to_string(),
        };
    }
}

// ------------------------------------------------ detect: server actions

/// Server Actions de React (T-RUST-19D): un archivo con `'use server'` al
/// inicio exporta funciones que Next.js llama por nombre (el cliente solo
/// manda el ID), y una función con `'use server'` en el cuerpo es el mismo
/// contrato a nivel de función. En ambos casos el ARCHIVO es raíz de
/// producto aunque nada lo importe: sin esto sale DEAD.
/// Heurística: el literal aparece donde solo cabe una directiva — antes
/// solo inicio, `{` o `;`, y después `;`, `}` o fin de línea/archivo — ya
/// sin comentarios. Así no cuentan `const x = "use server"`,
/// `{'use server': 1}` ni un comentario. Sin paridad con el extractor: el
/// decorador no existe ahí y el ticket manda raíces de archivo, no tocar
/// el extractor.
fn has_use_server_directive(stripped: &str) -> bool {
    for quote in ['\'', '"'] {
        let needle = format!("{quote}use server{quote}");
        let mut from = 0;
        while let Some(i) = stripped[from..].find(&needle) {
            let s = from + i;
            let e = s + needle.len();
            let prev_ok = stripped[..s]
                .chars()
                .rev()
                .find(|c| !c.is_whitespace())
                .is_none_or(|c| c == '{' || c == ';');
            let next_ok = stripped[e..].chars().find(|c| !c.is_whitespace()).is_none_or(
                |c| c == ';' || c == '}' || c == '\n' || c == '\r',
            );
            if prev_ok && next_ok {
                return true;
            }
            from = e;
        }
    }
    false
}

fn detect_server_actions(
    root: &Path,
    walked: &[WalkDir],
    out: &mut Findings,
    lector: &mut Lector,
) {
    const EXTS: &[&str] = &["ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs"];
    let src_root = out.src_root.clone();
    let mut files: Vec<String> = Vec::new();
    for d in walked {
        for f in &d.files {
            let lower = f.to_ascii_lowercase();
            if lower.ends_with(".d.ts")
                || !EXTS.iter().any(|e| lower.ends_with(&format!(".{e}")))
            {
                continue;
            }
            let rel = if d.rel == "." {
                f.clone()
            } else {
                format!("{}/{}", d.rel, f)
            };
            if is_aux(&rel, &src_root) {
                continue;
            }
            files.push(rel);
        }
    }
    let mut hits = leer_buscando_use_server(root, &files, lector);
    hits.sort();
    for rel in hits {
        if !out.entrypoints.iter().any(|(e, _)| e == &rel) {
            out.entrypoints.push((
                rel,
                "server action ('use server' — invoked by the framework, not imported)"
                    .to_string(),
            ));
        }
    }
}

/// Lee `files` en paralelo y devuelve las rutas con la directiva
/// `'use server'`. Cada archivo se lee una vez: el mismo texto alimenta al
/// detector de generados (`lector`) y al de server actions. El orden de
/// `files` se conserva al anotar en el lector; el resultado se ordena donde
/// se usa, como antes.
fn leer_buscando_use_server(root: &Path, files: &[String], lector: &mut Lector) -> Vec<String> {
    // Cuatro hilos bastan: más solo agregan contención de malloc y syscalls
    // sobre archivos pequeños (medido: 4 hilos es el mínimo reloj y el
    // mismo CPU que 1; 8 y 12 suben el CPU del proceso).
    let n = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(4)
        .min(files.len().max(1));
    let tam = files.len().div_ceil(n).max(1);
    let mut hits: Vec<String> = Vec::new();
    std::thread::scope(|s| {
        let mut handles = Vec::new();
        for grupo in files.chunks(tam) {
            handles.push(s.spawn(move || {
                let mut hits: Vec<String> = Vec::new();
                let mut leidos: Vec<(String, bool)> = Vec::new();
                for rel in grupo {
                    let Ok(src) = std::fs::read_to_string(root.join(rel)) else {
                        continue;
                    };
                    leidos.push((rel.clone(), cabecera_generada(&src)));
                    // La directiva exige el texto tal cual: sin "use server"
                    // en el fuente, el stripper (que copia el archivo entero)
                    // no puede cambiar el veredicto.
                    if !src.contains("use server") {
                        continue;
                    }
                    if has_use_server_directive(&strip_ts_comments(&src)) {
                        hits.push(rel.clone());
                    }
                }
                (hits, leidos)
            }));
        }
        for h in handles {
            match h.join() {
                Ok((h_hits, h_leidos)) => {
                    hits.extend(h_hits);
                    for (rel, generado) in h_leidos {
                        lector.registrar(&rel, generado);
                    }
                }
                Err(payload) => std::panic::resume_unwind(payload),
            }
        }
    });
    hits
}

// ------------------------------------------------- detect: js workspaces

/// Directorios de paquetes JS/TS del repo (T-RUST-18H), relativos a la
/// raíz (`""` = la raíz misma): la raíz más cada directorio que calce con
/// `workspaces` del package.json raíz o con `packages:` de
/// `pnpm-workspace.yaml`. Solo directorios con package.json propio.
/// Ordenados para un `--init` determinista.
pub(crate) fn js_package_dirs(root: &Path) -> Vec<String> {
    let mut patterns: Vec<String> = Vec::new();
    if let Ok(src) = std::fs::read_to_string(root.join("package.json")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&src) {
            match v.get("workspaces") {
                Some(serde_json::Value::Array(items)) => {
                    for i in items {
                        if let Some(s) = i.as_str() {
                            patterns.push(s.to_string());
                        }
                    }
                }
                Some(serde_json::Value::Object(map)) => {
                    if let Some(pkgs) = map.get("packages") {
                        if let Some(items) = pkgs.as_array() {
                            for i in items {
                                if let Some(s) = i.as_str() {
                                    patterns.push(s.to_string());
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if let Ok(src) = std::fs::read_to_string(root.join("pnpm-workspace.yaml")) {
        patterns.extend(pnpm_workspace_patterns(&src));
    }
    let mut dirs = workspace_dirs(root, &patterns, "package.json");
    if !dirs.contains(&String::new()) {
        dirs.insert(0, String::new());
    }
    dirs
}

/// `js_package_dirs` más el paquete anidado que es el proyecto (T-RUST-19AB):
/// sin él, las convenciones y entradas de ese paquete serían invisibles para
/// los pases por paquete.
pub(crate) fn js_package_dirs_extra(root: &Path, extra_pkg: Option<&str>) -> Vec<String> {
    let mut dirs = js_package_dirs(root);
    if let Some(d) = extra_pkg {
        if !d.is_empty() && !dirs.contains(&d.to_string()) {
            dirs.push(d.to_string());
            dirs.sort();
        }
    }
    dirs
}

/// Paquete anidado único que ES el proyecto (T-RUST-19AB): si la raíz donde
/// se corre `--init` no agrega paquetes (sin `workspaces` efectivos) y TODO
/// el código fuente vive bajo un único subpaquete cuyo manifiesto declara
/// una dependencia de framework con su directorio de convención presente, la
/// raíz del proyecto es ese subpaquete, no el directorio actual. General por
/// manifiesto y dependencia, nunca por nombre de repo, carpeta o paquete.
pub(crate) fn js_nested_framework_package(
    root: &Path,
    walked: &[WalkDir],
    sources: &[String],
) -> Option<String> {
    if sources.is_empty() {
        return None;
    }
    // Modo agregado: la raíz ya cubre los paquetes vía `workspaces`.
    if js_package_dirs(root).len() > 1 {
        return None;
    }
    let mut owners: Vec<String> = Vec::new();
    for d in walked {
        if d.rel == "." {
            continue;
        }
        if !root.join(&d.rel).join("package.json").is_file() {
            continue;
        }
        let Ok(src) = std::fs::read_to_string(root.join(&d.rel).join("package.json")) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&src) else {
            continue;
        };
        let mut is_owner = false;
        for (dep, subs) in JS_FRAMEWORK_CONVENTIONS {
            if !js_has_dep(&manifest, dep) {
                continue;
            }
            if subs
                .iter()
                .any(|s| root.join(&d.rel).join(s).is_dir())
            {
                is_owner = true;
                break;
            }
        }
        if is_owner && !owners.contains(&d.rel) {
            owners.push(d.rel.clone());
        }
    }
    if owners.len() != 1 {
        return None;
    }
    let d = owners.pop().unwrap_or_default();
    // Nada fuera: estrechar la raíz no puede esconder código del mapa.
    let pref = format!("{d}/");
    if !sources.iter().all(|f| f == &d || f.starts_with(&pref)) {
        return None;
    }
    Some(d)
}

/// `packages:` de `pnpm-workspace.yaml`: la lista simple de primer nivel
/// (`- 'patron'`). Para en la próxima clave sin indentar; el resto del
/// archivo (builds permitidos, overrides) no se interpreta.
fn pnpm_workspace_patterns(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_packages = false;
    for line in src.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            in_packages = trimmed == "packages:";
            continue;
        }
        if in_packages {
            let item = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("-\t"));
            match item {
                Some(pat) => out.push(
                    pat.trim().trim_matches('\'').trim_matches('"').to_string(),
                ),
                None => break,
            }
        }
    }
    out.retain(|p| !p.is_empty());
    out
}

/// Entradas declaradas de un package.json (T-RUST-18H + T-RUST-19N):
/// `main`, `module`, `types` (string), `bin` (string o mapa nombre→ruta) y
/// cada string bajo `exports` (ruta directa, arreglo de alternativas o mapa
/// de condiciones `types`/`import`/`default` y subrutas `'.'`, `'./x'`).
/// Devuelve (ruta, procedencia): la ruta relativa al paquete con `./`
/// inicial quitado; fuera quedan `..`, absolutas y vacías. Sin filtro de
/// extensión: el pase de archivos existentes filtra código (T-RUST-18H) y el
/// pase de compiladas mapea `.d.ts` a su fuente (T-RUST-19N).
fn js_package_declared_entries(pkg_src: &str) -> Vec<(String, String)> {
    fn push(out: &mut Vec<(String, String)>, raw: &str, origin: String) {
        let t = raw.strip_prefix("./").unwrap_or(raw);
        if t.is_empty() || t.starts_with('.') || t.starts_with('/') {
            return;
        }
        out.push((t.to_string(), origin));
    }
    fn walk(
        v: &serde_json::Value,
        trail: &mut Vec<String>,
        out: &mut Vec<(String, String)>,
    ) {
        match v {
            serde_json::Value::String(s) => {
                let origin = if trail.is_empty() {
                    "package.json exports".to_string()
                } else {
                    format!("package.json exports {}", trail.join(" "))
                };
                push(out, s, origin);
            }
            // `exports` admite arreglos de alternativas (fallback entre
            // condiciones): el 18H los callaba, aquí cuentan igual.
            serde_json::Value::Array(items) => {
                for i in items {
                    walk(i, trail, out);
                }
            }
            serde_json::Value::Object(map) => {
                for (k, child) in map {
                    trail.push(k.clone());
                    walk(child, trail, out);
                    trail.pop();
                }
            }
            // `null` bloquea la subruta a propósito (`"./x": null`): no es
            // raíz ni aviso; números y bools no son rutas.
            _ => {}
        }
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(pkg_src) else {
        return Vec::new();
    };
    let Some(obj) = v.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for key in ["main", "module", "types"] {
        if let Some(s) = obj.get(key).and_then(|x| x.as_str()) {
            push(&mut out, s, format!("package.json {key}"));
        }
    }
    match obj.get("bin") {
        Some(serde_json::Value::String(s)) => {
            push(&mut out, s, "package.json bin".to_string())
        }
        Some(serde_json::Value::Object(map)) => {
            let mut names: Vec<&String> = map.keys().collect();
            names.sort();
            for n in names {
                if let Some(s) = map[n].as_str() {
                    push(&mut out, s, format!("package.json bin:{n}"));
                }
            }
        }
        _ => {}
    }
    if let Some(exports) = obj.get("exports") {
        walk(exports, &mut Vec::new(), &mut out);
    }
    out
}

/// Entradas declaradas de un package.json (T-RUST-18H): `main`, `module`,
/// `bin` (string o mapa nombre→ruta) y cada string bajo `exports` (sea
/// ruta directa o mapa de condiciones `types`/`import`/`default`).
/// Rutas relativas al directorio del paquete, con `./` inicial quitado.
/// Un `bin` es un ejecutable por definición y vale con cualquier extensión
/// o sin ella; del resto, solo código JS/TS: fuera quedan `package.json` (patrón
/// `"./package.json": "./package.json"`), `.css` y `.d.ts` — existen en el
/// árbol pero no son raíces del grafo (openship: `packages/ui` exporta
/// `globals.css`, `packages/openship` expone su manifiesto).
fn js_package_entry_targets(pkg_src: &str) -> Vec<String> {
    fn code_ext_ok(target: &str) -> bool {
        entry_like_code(target)
            && {
                let base = target.rsplit('/').next().unwrap_or(target);
                let lower = base.to_ascii_lowercase();
                !(lower.ends_with(".d.ts") || lower.ends_with(".d.mts") || lower.ends_with(".d.cts"))
            }
    }
    js_package_declared_entries(pkg_src)
        .into_iter()
        .filter(|(s, origin)| origin.starts_with("package.json bin") || code_ext_ok(s))
        .map(|(s, _)| s)
        .collect()
}

// -------------------------------------------- detect: compiled lib entries

/// ¿Parece entrada de código (fuente o compilada)? `package.json` (el
/// autopatrón `"./package.json": "./package.json"`), `.css` y `.json` no
/// son raíces del grafo (T-RUST-18H) y tampoco avisos: se callan como antes.
fn entry_like_code(target: &str) -> bool {
    let base = target.rsplit('/').next().unwrap_or(target);
    let lower = base.to_ascii_lowercase();
    for d in [".d.ts", ".d.mts", ".d.cts"] {
        if lower.ends_with(d) {
            return true;
        }
    }
    matches!(
        lower.rsplit('.').next().unwrap_or(""),
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs"
    )
}

/// (base_sin_extensión, extensiones_fuente) para una entrada compilada
/// (T-RUST-19N): `index.js`→(`index`, [ts, tsx]); `index.d.ts`→(`index`,
/// [ts, tsx]); `index.mjs`→(`index`, [mts, ts]). Fuente ya (`.ts`/…) o
/// extensión desconocida: `None` (sin mapeo que intentar).
fn split_compiled(target: &str) -> Option<(String, Vec<&'static str>)> {
    let lower = target.to_ascii_lowercase();
    for (suf, exts) in [
        ("d.mts", vec!["mts", "ts"]),
        ("d.cts", vec!["cts", "ts"]),
        ("d.ts", vec!["ts", "tsx"]),
    ] {
        if lower.ends_with(&format!(".{suf}")) {
            let base = &target[..target.len() - suf.len() - 1];
            if base.is_empty() {
                return None;
            }
            return Some((base.to_string(), exts));
        }
    }
    let (base, ext) = target.rsplit_once('.')?;
    let exts = match ext.to_ascii_lowercase().as_str() {
        "js" => vec!["ts", "tsx"],
        "jsx" => vec!["tsx", "ts"],
        "mjs" => vec!["mts", "ts"],
        "cjs" => vec!["cts", "ts"],
        _ => return None,
    };
    if base.is_empty() {
        return None;
    }
    Some((base.to_string(), exts))
}

/// `"clave": "valor"` por barrido literal (T-RUST-19N): como
/// `package_json_entrypoints`, porque los tsconfig traen comentarios y
/// comas colgantes que rompen `serde_json`.
fn tsconfig_str_field(src: &str, key: &str) -> Option<String> {
    let chars: Vec<char> = src.chars().collect();
    let want: Vec<char> = format!("\"{key}\"").chars().collect();
    let mut i = 0;
    while i + want.len() <= chars.len() {
        if chars[i..i + want.len()] == want[..] {
            let mut k = i + want.len();
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            if k < chars.len() && chars[k] == ':' {
                k += 1;
                while k < chars.len() && chars[k].is_whitespace() {
                    k += 1;
                }
                if k < chars.len() && chars[k] == '"' {
                    let start = k + 1;
                    let mut m = start;
                    while m < chars.len() && chars[m] != '"' {
                        m += 1;
                    }
                    if m > start {
                        return Some(chars[start..m].iter().collect());
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// `(outDir, rootDir, extends)` de un tsconfig ya leído (T-RUST-19FE):
/// estructurado vía el JSONC compartido de `mcview_facts` (comentarios,
/// comas finales y BOM como TypeScript; `extends` como string o lista).
/// Si ni así parsea, el barrido literal de siempre, para no perder los
/// archivos que antes se leían por esa vía.
fn tsconfig_campos(src: &str) -> (Option<String>, Option<String>, Vec<String>) {
    let v = serde_json::from_str::<serde_json::Value>(src).ok().or_else(|| {
        serde_json::from_str::<serde_json::Value>(&mcview_facts::sin_comentarios_jsonc(src)).ok()
    });
    if let Some(v) = v {
        let co = v.get("compilerOptions");
        let campo = |clave: &str| {
            co.and_then(|c| c.get(clave))
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.to_owned())
        };
        let extends = match v.get("extends") {
            Some(serde_json::Value::String(s)) => vec![s.clone()],
            Some(serde_json::Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str().map(|s| s.to_owned()))
                .collect(),
            _ => Vec::new(),
        };
        return (campo("outDir"), campo("rootDir"), extends);
    }
    let clean = strip_ts_comments(src);
    let extends = tsconfig_str_field(&clean, "extends").into_iter().collect();
    (
        tsconfig_str_field(&clean, "outDir"),
        tsconfig_str_field(&clean, "rootDir"),
        extends,
    )
}

/// `(outDir, rootDir)` efectivos del paquete (T-RUST-19N): su
/// `tsconfig.json` más la cadena de `extends` (solo rutas relativas:
/// `./base.json`, `../base`, `../base/tsconfig.json`; un `extends` de
/// paquete npm no se resuelve: `node_modules` no se commitea). El hijo
/// manda y lo que no define lo hereda del padre; con `extends` como
/// lista (TS 5), tras el propio archivo manda el último de la lista que
/// defina cada campo (T-RUST-19FE). Sin tsconfig: `(None, None)` y el
/// que resuelve cae al `src/` paralelo.
fn tsconfig_dirs(root: &Path, pkg_dir: &str) -> (Option<String>, Option<String>) {
    fn norm_opt(s: Option<String>) -> Option<String> {
        s.and_then(|v| {
            let t = v
                .strip_prefix("./")
                .unwrap_or(&v)
                .trim_end_matches('/')
                .to_string();
            if t.is_empty() {
                None
            } else {
                Some(t)
            }
        })
    }
    fn rec(
        path: &Path,
        depth: u8,
        vistos: &mut BTreeSet<PathBuf>,
    ) -> (Option<String>, Option<String>) {
        if depth > 4 || !vistos.insert(path.to_path_buf()) {
            return (None, None);
        }
        let Ok(src) = std::fs::read_to_string(path) else {
            return (None, None);
        };
        let (out, rootd, extends) = tsconfig_campos(&src);
        let (mut acc_out, mut acc_root) = (None, None);
        for e in extends.iter().rev() {
            if !e.starts_with('.') {
                continue;
            }
            let dir = path.parent().unwrap_or(Path::new("."));
            let base = dir.join(e);
            let cands = [
                base.clone(),
                base.with_extension("json"),
                base.join("tsconfig.json"),
            ];
            for c in cands {
                if c.is_file() {
                    let (p_out, p_root) = rec(&c, depth + 1, vistos);
                    if acc_out.is_none() {
                        acc_out = p_out;
                    }
                    if acc_root.is_none() {
                        acc_root = p_root;
                    }
                    break;
                }
            }
            if acc_out.is_some() && acc_root.is_some() {
                break;
            }
        }
        (out.or(acc_out), rootd.or(acc_root))
    }
    let base = if pkg_dir.is_empty() {
        root.to_path_buf()
    } else {
        root.join(pkg_dir)
    };
    let start = base.join("tsconfig.json");
    if !start.is_file() {
        return (None, None);
    }
    let mut vistos: BTreeSet<PathBuf> = BTreeSet::new();
    let (out, rootd) = rec(&start, 0, &mut vistos);
    (norm_opt(out), norm_opt(rootd))
}

/// Traduce una entrada compilada a su fuente (T-RUST-19N + T-RUST-19AC).
/// Devuelve (rel_fuente, vía): primero `outDir`/`rootDir` del tsconfig (el
/// resto tras quitar el `outDir` vive bajo el `rootDir` con la extensión
/// cambiada); si no hay tsconfig o no cuadra, `src/` paralelo (quitando un
/// primer segmento típico de salida — `dist`, `lib`, … — o con la ruta
/// entera); si tampoco cuadra, búsqueda por nombre de archivo en el árbol
/// fuente bajo el paquete (mismo tallo con extensión de fuente, sin suponer
/// nombres de directorios: vale `distribution`/`source`, `lib/`, `build/`,
/// `out/`). La primera candidata que exista en el árbol gana; la búsqueda
/// por nombre prefiere el mayor calce de sufijo y es determinista.
fn resolve_compiled_entry(
    root: &Path,
    walked: &[WalkDir],
    pkg_dir: &str,
    target: &str,
    out_dir: Option<&str>,
    root_dir: Option<&str>,
    src_root: &str,
) -> Option<(String, &'static str)> {
    const KNOWN_OUT: &[&str] = &[
        "dist", "lib", "build", "out", "esm", "cjs", "es", "umd", "types",
    ];
    let (base, exts) = split_compiled(target)?;
    let base_rel = normpath(&join_rel(pkg_dir, &base));
    if base_rel.starts_with("..") {
        return None;
    }
    // 1) vía tsconfig: el resto tras el outDir, bajo el rootDir.
    if let Some(od) = out_dir {
        let od_rel = normpath(&join_rel(pkg_dir, od));
        let rem = base_rel
            .strip_prefix(&format!("{od_rel}/"))
            .map(|s| s.to_string())
            .or(if base_rel == od_rel {
                Some(String::new())
            } else {
                None
            });
        if let Some(rem) = rem {
            if !rem.is_empty() {
                let under = match root_dir {
                    Some(rd) if !rd.is_empty() => {
                        normpath(&join_rel(&normpath(&join_rel(pkg_dir, rd)), &rem))
                    }
                    _ => normpath(&join_rel(pkg_dir, &rem)),
                };
                for e in &exts {
                    let cand = format!("{under}.{e}");
                    if root.join(&cand).is_file() {
                        return Some((cand, "outDir/rootDir"));
                    }
                }
            }
        }
    }
    // 2) `src/` paralelo (T-RUST-19N.5): con el primer segmento quitado si
    // es salida conocida (o el outDir declarado que no cuadró arriba), y
    // con la ruta entera como último intento.
    let stripped = {
        let first = base.split('/').next().unwrap_or("");
        let is_out = Some(first) == out_dir.map(|o| o.rsplit('/').next().unwrap_or(o))
            || KNOWN_OUT.contains(&first);
        if is_out {
            base.split_once('/').map(|(_, r)| r).unwrap_or("").to_string()
        } else {
            base.clone()
        }
    };
    let src_base = join_rel(pkg_dir, "src");
    let mut bases = vec![normpath(&join_rel(&src_base, &stripped))];
    let full = normpath(&join_rel(&src_base, &base));
    if full != bases[0] {
        bases.push(full);
    }
    for b in bases {
        if b.starts_with("..") || b == "." || b.is_empty() {
            continue;
        }
        for e in &exts {
            let cand = format!("{b}.{e}");
            if root.join(&cand).is_file() {
                return Some((cand, "src/"));
            }
        }
    }
    // 3) Búsqueda por nombre en el árbol fuente (T-RUST-19AC): mismo tallo
    // de archivo con extensión de fuente, bajo el paquete y fuera de
    // auxiliares (tests/ejemplos). Sin suponer nombres de directorios.
    if let Some(found) = search_source_by_stem(walked, pkg_dir, &base, &exts, src_root) {
        return Some((found, "por nombre"));
    }
    None
}

/// Búsqueda por nombre de archivo en el árbol fuente (T-RUST-19AC): todos
/// los archivos bajo `pkg_dir` (según `walked`, que ya poda ignorados como
/// `node_modules`) cuyo tallo coincide con el de la entrada compilada y
/// cuya extensión es una de fuente, fuera de auxiliares. Gana el mayor
/// calce de sufijo de ruta (p. ej. `distribution/sub/x` prefiere
/// `source/sub/x.ts` sobre `source/x.ts`); empates por ruta más corta y
/// luego alfabético. Determinista y general: no nombra directorios.
fn search_source_by_stem(
    walked: &[WalkDir],
    pkg_dir: &str,
    base_sin_ext: &str,
    exts: &[&str],
    src_root: &str,
) -> Option<String> {
    let stem = base_sin_ext.rsplit('/').next().unwrap_or(base_sin_ext);
    if stem.is_empty() {
        return None;
    }
    let target_parts: Vec<&str> = base_sin_ext.split('/').collect();
    let mut cands: Vec<(String, usize, usize)> = Vec::new();
    for d in walked {
        let under = if pkg_dir.is_empty() {
            true
        } else {
            d.rel == pkg_dir || d.rel.starts_with(&format!("{pkg_dir}/"))
        };
        if !under {
            continue;
        }
        for f in &d.files {
            let lower = f.to_ascii_lowercase();
            if lower.ends_with(".d.ts") || lower.ends_with(".d.mts") || lower.ends_with(".d.cts") {
                continue;
            }
            let Some((fst, fext)) = f.rsplit_once('.') else {
                continue;
            };
            if fst != stem {
                continue;
            }
            if !exts.iter().any(|e| fext.eq_ignore_ascii_case(e)) {
                continue;
            }
            let rel = if d.rel == "." {
                f.clone()
            } else {
                format!("{}/{}", d.rel, f)
            };
            if is_aux(&rel, src_root) {
                continue;
            }
            // Calce de sufijo entre la base compilada y la candidata sin
            // extensión (tallos ya iguales): cuenta segmentos iguales desde
            // el final.
            let (score, nparts) = {
                let cand_no_ext = rel.rsplit_once('.').map(|(b, _)| b).unwrap_or(rel.as_str());
                let cand_parts: Vec<&str> = cand_no_ext.split('/').collect();
                let mut score = 0usize;
                let mut ti = target_parts.len();
                let mut ci = cand_parts.len();
                while ti > 0 && ci > 0 && target_parts[ti - 1] == cand_parts[ci - 1] {
                    score += 1;
                    ti -= 1;
                    ci -= 1;
                }
                (score, cand_parts.len())
            };
            cands.push((rel, score, nparts));
        }
    }
    if cands.is_empty() {
        return None;
    }
    cands.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)).then(a.0.cmp(&b.0)));
    Some(cands.remove(0).0)
}

/// Patrones del comodín de subruta `"./*"` de `exports` (retorno M-571 de
/// T-RUST-19AC): todos los strings bajo esa clave, sea string, arreglo de
/// alternativas o mapa de condiciones. Vacío si no hay objeto `exports` o
/// no trae `"./*"`. Ordenado y sin duplicados para un `--init`
/// determinista.
fn js_exports_wildcard_patterns(pkg_src: &str) -> Vec<String> {
    fn strings(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::String(s) => out.push(s.clone()),
            serde_json::Value::Array(items) => {
                for i in items {
                    strings(i, out);
                }
            }
            serde_json::Value::Object(map) => {
                for (_, child) in map {
                    strings(child, out);
                }
            }
            _ => {}
        }
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(pkg_src) else {
        return Vec::new();
    };
    let Some(wild) = v
        .get("exports")
        .and_then(|e| e.as_object())
        .and_then(|m| m.get("./*"))
    else {
        return Vec::new();
    };
    let mut pats = Vec::new();
    strings(wild, &mut pats);
    pats.sort();
    pats.dedup();
    pats
}

/// Extensiones de código fuente en orden canónico (retorno M-571).
pub(crate) const SOURCE_EXTS: &[&str] = &["ts", "tsx", "mts", "cts", "js", "jsx", "mjs", "cjs"];

/// Extensiones fuente que publica el comodín (retorno M-571): las que salen
/// de mapear cada patrón con `*` igual que la entrada principal (p. ej.
/// `./esm/*.mjs` → `mts`, `ts`; `./*.js` → `ts`, `tsx`); si ningún patrón
/// trae extensión conocida, todas. Sin suponer nombres de directorios.
fn wildcard_source_exts(patterns: &[String]) -> Vec<&'static str> {
    let mut got: Vec<&'static str> = Vec::new();
    for p in patterns {
        let file = p.rsplit('/').next().unwrap_or(p);
        if !file.contains('*') {
            continue;
        }
        let probe = file.replace('*', "probe");
        if !probe.contains('.') {
            return SOURCE_EXTS.to_vec();
        }
        if let Some((_, exts)) = split_compiled(&probe) {
            for e in exts {
                if !got.contains(&e) {
                    got.push(e);
                }
            }
        }
    }
    if got.is_empty() {
        return SOURCE_EXTS.to_vec();
    }
    SOURCE_EXTS
        .iter()
        .copied()
        .filter(|e| got.contains(e))
        .collect()
}

/// Directorio fuente que publica el comodín `./*` (retorno M-571): el mismo
/// que la entrada principal —el padre de la fuente a la que resuelven `.`/
/// `main`/`module`/`bin`—, si no el `rootDir` del tsconfig, si no `src/`
/// paralelo. Devuelve (rel_dir, vía). General por lenguaje: nunca por
/// nombre de repo, carpeta o paquete conocido.
fn wildcard_source_dir(
    root: &Path,
    walked: &[WalkDir],
    pkg_dir: &str,
    declared: &[(String, String)],
    out_dir: Option<&str>,
    root_dir: Option<&str>,
    src_root: &str,
) -> Option<(String, &'static str)> {
    fn parent(rel: &str, pkg_dir: &str) -> String {
        match rel.rsplit_once('/') {
            Some((d, _)) => d.to_string(),
            None if pkg_dir.is_empty() => ".".to_string(),
            None => pkg_dir.to_string(),
        }
    }
    for (target, origin) in declared {
        let main = origin == "package.json main"
            || origin == "package.json module"
            || origin.starts_with("package.json bin")
            || origin == "package.json exports"
            || origin == "package.json exports ."
            || origin.starts_with("package.json exports . ");
        if !main || target.contains('*') {
            continue;
        }
        let rel = normpath(&join_rel(pkg_dir, target));
        if rel.starts_with("..") || rel == "." {
            continue;
        }
        if root.join(&rel).is_file() {
            return Some((parent(&rel, pkg_dir), "entrada principal"));
        }
        if let Some((src_rel, _)) =
            resolve_compiled_entry(root, walked, pkg_dir, target, out_dir, root_dir, src_root)
        {
            return Some((parent(&src_rel, pkg_dir), "entrada principal"));
        }
    }
    if let Some(rd) = root_dir {
        let d = normpath(&join_rel(pkg_dir, rd));
        if !d.starts_with("..") && root.join(&d).is_dir() {
            return Some((d, "rootDir"));
        }
    }
    let src = normpath(&join_rel(pkg_dir, "src"));
    if root.join(&src).is_dir() {
        return Some((src, "src/"));
    }
    None
}

/// Módulos de primer nivel del directorio fuente (retorno M-571): archivos
/// de código hijos DIRECTOS de `src_dir` con extensión publicada, fuera de
/// auxiliares (tests/ejemplos) y de `.d.*`. Lo anidado (`src/nested/x.ts`)
/// no lo publica `./*` (`*` no cruza `/`). Ordenados para un `--init`
/// determinista.
fn wildcard_top_modules(
    walked: &[WalkDir],
    src_dir: &str,
    exts: &[&str],
    src_root: &str,
) -> Vec<String> {
    let Some(wd) = walked.iter().find(|d| d.rel == src_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for f in &wd.files {
        let lower = f.to_ascii_lowercase();
        if lower.ends_with(".d.ts") || lower.ends_with(".d.mts") || lower.ends_with(".d.cts") {
            continue;
        }
        let Some((_, ext)) = f.rsplit_once('.') else {
            continue;
        };
        if !exts.iter().any(|e| ext.eq_ignore_ascii_case(e)) {
            continue;
        }
        let rel = if src_dir == "." {
            f.clone()
        } else {
            format!("{src_dir}/{f}")
        };
        if is_aux(&rel, src_root) {
            continue;
        }
        out.push(rel);
    }
    out.sort();
    out
}

/// Entradas de librería compilada → fuentes (T-RUST-19N + T-RUST-19AC):
/// `main`/`types`/`bin`/`exports` que apuntan a salida de build no existen
/// en el árbol y el pase de existentes las calla; aquí se traducen vía
/// `outDir`/`rootDir` del tsconfig (con `extends`), `src/` paralelo o
/// búsqueda por nombre en el árbol fuente y se declaran como raíces de
/// producto con su procedencia. Lo irresoluble va a `notes` (sale como
/// comentario en el toml) en vez de callarse.
fn detect_compiled_entries(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    let mut missing: BTreeSet<(String, String)> = BTreeSet::new();
    let extra_pkg = out.js_extra_pkg.clone();
    for pkg_dir in js_package_dirs_extra(root, extra_pkg.as_deref()) {
        let manifest = if pkg_dir.is_empty() {
            root.join("package.json")
        } else {
            root.join(&pkg_dir).join("package.json")
        };
        let Ok(src) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let declared = js_package_declared_entries(&src);
        if declared.is_empty() {
            continue;
        }
        let (out_dir, root_dir) = tsconfig_dirs(root, &pkg_dir);
        for (target, origin) in &declared {
            if !entry_like_code(target) {
                continue;
            }
            // El comodín `./*` no nombra archivos sino un patrón de subruta:
            // lo expande el pase de abajo; aquí solo metería ruido en
            // `notes` (retorno M-571 de T-RUST-19AC).
            if target.contains('*') {
                continue;
            }
            let rel = normpath(&join_rel(&pkg_dir, &target));
            if rel.starts_with("..") || rel == "." {
                continue;
            }
            // Existe tal cual: ya la aportó el pase de existentes.
            if root.join(&rel).is_file() {
                continue;
            }
            match resolve_compiled_entry(
                root,
                walked,
                &pkg_dir,
                &target,
                out_dir.as_deref(),
                root_dir.as_deref(),
                &out.src_root,
            ) {
                Some((src_rel, via)) => {
                    if !out.entrypoints.iter().any(|(e, _)| e == &src_rel) {
                        out.entrypoints.push((
                            src_rel.clone(),
                            format!("{origin} -> {src_rel} vía {via}"),
                        ));
                    }
                }
                None => {
                    missing.insert((origin.clone(), target.clone()));
                }
            }
        }
        // Comodín `./*` (retorno M-571): publica cada módulo de primer
        // nivel del directorio fuente (`import 'pkg/middleware'` vale por
        // él); sin esto, al dejar de ser raíz Next, `src/middleware.ts` no
        // es raíz de ninguna forma y lo que solo él reexporta sale DEAD.
        let wild = js_exports_wildcard_patterns(&src);
        if !wild.is_empty() {
            let src_root = out.src_root.clone();
            let exts = wildcard_source_exts(&wild);
            let dir = wildcard_source_dir(
                root,
                walked,
                &pkg_dir,
                &declared,
                out_dir.as_deref(),
                root_dir.as_deref(),
                &src_root,
            );
            let mut any = false;
            if let Some((d, via)) = dir {
                for rel in wildcard_top_modules(walked, &d, &exts, &src_root) {
                    any = true;
                    if !out.entrypoints.iter().any(|(e, _)| e == &rel) {
                        out.entrypoints.push((
                            rel.clone(),
                            format!("package.json exports ./* -> {rel} vía {via}"),
                        ));
                    }
                }
            }
            if !any {
                missing.insert(("package.json exports ./*".to_string(), wild.join(" ")));
            }
        }
    }
    // T-RUST-19N.4: lo irresoluble se dice en el toml en vez de callarse
    // (`notes` sale como comentarios arriba del toml propuesto).
    for (origin, target) in missing {
        out.notes.push(format!(
            "{origin}: \"{target}\" no resolvió a ninguna fuente (ni vía tsconfig ni por nombre en el árbol) — no se declara raíz"
        ));
    }
}

// ------------------------------------------------- detect: js conventions

/// Directorios que el framework JS carga por convención (M-466, retorno 2
/// T-RUST-18H), relativos a la raíz con `/` final: para cada paquete del
/// workspace con el framework en dependencias (`dependencies`,
/// `devDependencies` o `peerDependencies`), su directorio de convención si
/// existe en el árbol. Next usa el App Router (`app/`, `src/app/`) y el Pages
/// Router (`pages/`, `src/pages/`); react-router `app/routes`; astro
/// `src/pages`; sveltekit `src/routes`; react-email su carpeta de
/// plantillas (`emails/`, o la de `--dir` en `email dev`/`email export`,
/// T-RUST-19EQ A). Solo directorios reales, ordenados para un `--init`
/// determinista.
pub(crate) fn js_framework_convention_dirs(root: &Path) -> Vec<(String, String)> {
    js_framework_convention_dirs_extra(root, None)
}

/// Directorios de convención incluyendo el paquete anidado que es el
/// proyecto (T-RUST-19AB): sin él, sus `app/` o `src/app/` quedarían fuera
/// de `dirs` y sus páginas saldrían DEAD.
pub(crate) fn js_framework_convention_dirs_extra(
    root: &Path,
    extra_pkg: Option<&str>,
) -> Vec<(String, String)> {
    js_framework_convention_dirs_in(root, &js_package_dirs_extra(root, extra_pkg))
}

/// Carpetas de plantillas de react-email de un manifiesto (T-RUST-19EQ,
/// causa A): el valor de `--dir` de todo script que corre `email dev` o
/// `email export` (formas `--dir valor` y `--dir=valor`, comillas fuera);
/// sin ningún `--dir`, la convención por defecto `emails`. Un valor
/// vacío, absoluto o que es otro flag no nombra carpeta del paquete.
fn react_email_template_dirs(manifest: &serde_json::Value) -> Vec<String> {
    fn limpio(v: &str) -> Option<String> {
        let v = v.trim().trim_matches(['"', '\'']);
        let v = v.strip_prefix("./").unwrap_or(v).trim_end_matches('/');
        if v.is_empty() || v.starts_with('/') || v.starts_with('-') {
            return None;
        }
        Some(v.to_string())
    }
    let mut out: Vec<String> = Vec::new();
    if let Some(scripts) = manifest.get("scripts").and_then(|s| s.as_object()) {
        for script in scripts.values().filter_map(|v| v.as_str()) {
            let toks: Vec<&str> = script.split_whitespace().collect();
            let es_email = toks.windows(2).any(|w| {
                w[0].rsplit('/').next() == Some("email") && matches!(w[1], "dev" | "export")
            });
            if !es_email {
                continue;
            }
            for (i, t) in toks.iter().enumerate() {
                let v = if *t == "--dir" {
                    toks.get(i + 1).copied()
                } else if let Some(v) = t.strip_prefix("--dir=") {
                    Some(v)
                } else {
                    None
                };
                if let Some(v) = v.and_then(limpio) {
                    if !out.contains(&v) {
                        out.push(v);
                    }
                }
            }
        }
    }
    if out.is_empty() {
        out.push("emails".to_string());
    }
    out
}

fn js_framework_convention_dirs_in(root: &Path, pkg_dirs: &[String]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for pkg_dir in pkg_dirs {
        let manifest_path = if pkg_dir.is_empty() {
            root.join("package.json")
        } else {
            root.join(pkg_dir).join("package.json")
        };
        let Ok(src) = std::fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&src) else {
            continue;
        };
        let label = if pkg_dir.is_empty() {
            "package.json".to_string()
        } else {
            format!("{pkg_dir}/package.json")
        };
        let mut cands: Vec<(&str, &str)> = Vec::new();
        for (dep, subs) in JS_FRAMEWORK_CONVENTIONS {
            if js_has_dep(&manifest, dep) {
                cands.extend(subs.iter().map(|d| (*d, *dep)));
            }
        }
        // T-RUST-19EQ (A): react-email carga por convención la carpeta de
        // plantillas del paquete que la declara como dependencia
        // (`emails/`, o la de `--dir` en `email dev`/`email export`): va
        // por el mismo mecanismo de directorios de convención, declarada
        // producto. Sin la dependencia, una carpeta `emails/` no significa
        // nada y no se declara.
        let email_dirs: Vec<String> = if js_has_dep(&manifest, "react-email") {
            react_email_template_dirs(&manifest)
        } else {
            Vec::new()
        };
        for sub in &email_dirs {
            cands.push((sub.as_str(), "react-email"));
        }
        for (sub, fw) in cands {
            let rel = normpath(&join_rel(&pkg_dir, sub));
            if rel.starts_with("..") || rel == "." {
                continue;
            }
            if !root.join(&rel).is_dir() {
                continue;
            }
            let rel = format!("{rel}/");
            if out.iter().any(|(d, _)| d == &rel) {
                continue;
            }
            out.push((rel, format!("framework convention ({fw}) in {label}")));
        }
    }
    out.sort();
    out
}

// ------------------------------------------------- detect: astro endpoints

/// `export const GET` / `export [async] function GET` with a word boundary
/// after the verb (so `GETTER` does not count).
fn has_exported_verb(src: &str, verb: &str) -> bool {
    for prefix in [
        "export const ",
        "export let ",
        "export var ",
        "export function ",
        "export async function ",
    ] {
        let needle = format!("{prefix}{verb}");
        let mut from = 0;
        while let Some(i) = src[from..].find(&needle) {
            let after = from + i + needle.len();
            if src[after..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_')
            {
                return true;
            }
            from = after;
        }
    }
    false
}

/// Astro endpoints: `*/pages/**/*.ts` files exporting an HTTP verb. The
/// extractor already emits those verbs as `astro_route` decorators, so
/// declaring that decorator here roots them as product through the existing
/// decorator machinery.
fn detect_astro_endpoints(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    let src_root = out.src_root.clone();
    let mut uses = 0usize;
    let mut files: BTreeSet<String> = BTreeSet::new();
    for d in walked {
        for f in &d.files {
            let rel = if d.rel == "." {
                f.clone()
            } else {
                format!("{}/{}", d.rel, f)
            };
            if is_aux(&rel, &src_root) {
                continue;
            }
            if !rel.split('/').any(|s| s == "pages") {
                continue;
            }
            let base = basename_posix(&rel);
            let is_ts = base.ends_with(".ts")
                || base.ends_with(".tsx")
                || base.ends_with(".mts")
                || base.ends_with(".cts");
            if !is_ts || base.ends_with(".d.ts") {
                continue;
            }
            let src = read(&root.join(&rel));
            let mut n = 0;
            for v in ASTRO_VERBS {
                if has_exported_verb(&src, v) {
                    n += 1;
                }
            }
            if n > 0 {
                uses += n;
                files.insert(rel);
            }
        }
    }
    if files.is_empty() {
        return;
    }
    let example = files.iter().next().cloned().unwrap_or_default();
    out.decorators
        .push((ASTRO_ROUTE_DECORATOR.to_string(), uses, files.len(), example));
    out.notes.push(format!(
        "{} Astro endpoint file(s) under pages/ export HTTP verbs (GET/POST/…) — rooted as product via the `astro_route` decorator below",
        files.len()
    ));
}

// ------------------------------------------------- detect: react-router routes.ts

/// Un `app/routes.ts` de React Router v7 nombra archivos de código (los que
/// sirven cada URL). Fuera quedan rutas (`/mail`), bare imports
/// (`@react-router/dev/routes`) y tipos (`.d.ts`): no son raíces del grafo.
fn rr_is_code_target(s: &str) -> bool {
    if s.contains('\n') {
        return false;
    }
    let base = s.rsplit('/').next().unwrap_or(s);
    let lower = base.to_ascii_lowercase();
    if lower.ends_with(".d.ts") {
        return false;
    }
    matches!(
        lower.rsplit('.').next().unwrap_or(""),
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs"
    )
}

/// Quita comentarios `//` y `/* … */` respetando strings `'...'`, `"..."` y
/// `` `...` `` con escapes: una ruta comentada no declara nada.
fn strip_ts_comments(src: &str) -> String {
    let b = src.as_bytes();
    let n = b.len();
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        let c = b[i];
        if c == b'\'' || c == b'"' || c == b'`' {
            let q = c;
            out.push(c);
            i += 1;
            while i < n {
                let d = b[i];
                out.push(d);
                i += 1;
                if d == b'\\' {
                    if i < n {
                        out.push(b[i]);
                        i += 1;
                    }
                } else if d == q {
                    break;
                }
            }
        } else if c == b'/' && i + 1 < n && b[i + 1] == b'/' {
            while i < n && b[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && i + 1 < n && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < n && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(n);
        } else {
            out.push(c);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Archivos que nombra la config de rutas de React Router v7 (`src` ya sin
/// comentarios): el primer string de `index(...)` / `layout(...)`, el segundo
/// de `route(...)`. `prefix(...)` no nombra archivo. Las llamadas anidadas
/// (hijos dentro de `layout` o `prefix`) salen del mismo barrido porque el
/// cursor avanza por palabra, no por llamada.
fn rr_route_files(src: &str) -> Vec<String> {
    fn is_word(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
    }
    pub(crate) fn at(b: &[u8], i: usize, kw: &str) -> bool {
        let k = kw.as_bytes();
        i + k.len() <= b.len() && b[i..i + k.len()] == *k
    }
    pub(crate) fn skip_ws(b: &[u8], mut i: usize) -> usize {
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t' || b[i] == b'\n' || b[i] == b'\r') {
            i += 1;
        }
        i
    }
    /// Literales string de los argumentos de nivel superior de la llamada
    /// que abre en `open` (el `(` ya consumido), en orden.
    fn top_strings(b: &[u8], open: usize) -> Vec<String> {
        let mut lits: Vec<String> = Vec::new();
        let mut paren = 0i32;
        let mut brack = 0i32;
        let mut brace = 0i32;
        let mut i = open;
        while i < b.len() {
            let c = b[i];
            if c == b'\'' || c == b'"' || c == b'`' {
                let q = c;
                let mut s: Vec<u8> = Vec::new();
                i += 1;
                while i < b.len() {
                    let d = b[i];
                    if d == b'\\' {
                        if i + 1 < b.len() {
                            s.push(b[i + 1]);
                            i += 2;
                        } else {
                            i += 1;
                        }
                    } else if d == q {
                        i += 1;
                        break;
                    } else {
                        s.push(d);
                        i += 1;
                    }
                }
                if paren == 0 && brack == 0 && brace == 0 {
                    lits.push(String::from_utf8_lossy(&s).into_owned());
                }
            } else if c == b'(' {
                paren += 1;
                i += 1;
            } else if c == b')' {
                if paren == 0 && brack == 0 && brace == 0 {
                    break;
                }
                paren -= 1;
                i += 1;
            } else if c == b'[' {
                brack += 1;
                i += 1;
            } else if c == b']' {
                brack -= 1;
                i += 1;
            } else if c == b'{' {
                brace += 1;
                i += 1;
            } else if c == b'}' {
                brace -= 1;
                i += 1;
            } else {
                i += 1;
            }
        }
        lits
    }
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let mut hit: Option<(&str, usize)> = None;
        for kw in ["index", "route", "layout"] {
            if at(b, i, kw) {
                let before_ok = i == 0 || !is_word(b[i - 1]);
                let after = skip_ws(b, i + kw.len());
                if before_ok && after < b.len() && b[after] == b'(' {
                    hit = Some((kw, after + 1));
                    break;
                }
            }
        }
        match hit {
            Some((kw, open)) => {
                let lits = top_strings(b, open);
                let want = match kw {
                    "route" => lits.get(1),
                    _ => lits.first(),
                };
                if let Some(s) = want {
                    let s = s.trim();
                    if !s.is_empty() && rr_is_code_target(s) {
                        out.push(s.to_string());
                    }
                }
                i += 1;
            }
            None => i += 1,
        }
    }
    out
}

/// Rutas de React Router v7 (T-RUST-18X): `app/routes.ts` declara con
/// `route()` / `index()` / `layout()` qué archivo sirve cada URL; esos
/// archivos son entradas aunque nada los importe. Sin esto, en openship
/// `apps/email/client` quedaban 20 DEAD (`MailPage`, `ComposePage`,
/// `clientLoader`, `Layout`).
fn detect_react_router_routes(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    let src_root = out.src_root.clone();
    let mut manifests: Vec<(String, String)> = Vec::new();
    for d in walked {
        for f in &d.files {
            if f != "routes.ts" {
                continue;
            }
            if !(d.rel == "app" || d.rel.ends_with("/app")) {
                continue;
            }
            let rel = format!("{}/routes.ts", d.rel);
            if is_aux(&rel, &src_root) {
                continue;
            }
            manifests.push((rel, d.rel.clone()));
        }
    }
    manifests.sort();
    for (rel, app_dir) in manifests {
        let stripped = strip_ts_comments(&read(&root.join(&rel)));
        let why = format!("declared in {rel} (React Router)");
        for target in rr_route_files(&stripped) {
            let cand = normpath(&join_rel(&app_dir, &target));
            if cand.starts_with("..") || cand == "." {
                continue;
            }
            if !root.join(&cand).is_file() {
                continue;
            }
            if !out.entrypoints.iter().any(|(e, _)| e == &cand) {
                out.entrypoints.push((cand, why.clone()));
            }
        }
    }
}

// ------------------------------------------------- detect: react-router root.tsx

/// Si `rel` es el `root.tsx` de React Router (`app/root.tsx` a cualquier
/// profundidad): el basename decide y el padre debe ser `app`.
fn is_rr_root_rel(rel: &str) -> bool {
    let mut segs = rel.split('/');
    if segs.next_back() != Some("root.tsx") {
        return false;
    }
    segs.next_back() == Some("app")
}

/// Exports de framework que declara este `root.tsx` ya sin comentarios:
/// `export [async] function|const|let|var NOMBRE`, `export { … }` (el local
/// antes de `as`) y el `default` (`export default …` o `… as default`).
/// Un helper `export const` sin uso no sale aquí: sigue DEAD.
fn rr_root_exports(stripped: &str) -> Vec<String> {
    fn is_word(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
    }
    pub(crate) fn at(b: &[u8], i: usize, kw: &str) -> bool {
        let k = kw.as_bytes();
        i + k.len() <= b.len() && b[i..i + k.len()] == *k
    }
    pub(crate) fn skip_ws(b: &[u8], mut i: usize) -> usize {
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t' || b[i] == b'\n' || b[i] == b'\r') {
            i += 1;
        }
        i
    }
    let mut out: Vec<String> = Vec::new();
    let mut push = |nm: &str| {
        if !nm.is_empty() && !out.iter().any(|s| s == nm) {
            out.push(nm.to_owned());
        }
    };
    // 1) `export const NOMBRE` / `export [async] function NOMBRE`, con
    // frontera de palabra tras el nombre (`LayoutX` no es `Layout`).
    for name in REACT_ROUTER_ROOT_EXPORTS {
        for prefix in [
            "export const ",
            "export let ",
            "export var ",
            "export function ",
            "export async function ",
        ] {
            let needle = format!("{prefix}{name}");
            let mut from = 0;
            while let Some(i) = stripped[from..].find(&needle) {
                let after = from + i + needle.len();
                if stripped[after..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_alphanumeric() && c != '_')
                {
                    push(name);
                    break;
                }
                from = after;
            }
        }
    }
    // 2) `export { A, B as C }` y 3) el `default`: se barren los tokens
    // `export` a bytes, como `rr_route_files`.
    let b = stripped.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if at(b, i, "export") && (i == 0 || !is_word(b[i - 1])) {
            let j = skip_ws(b, i + 6);
            if j < b.len() && b[j] == b'd' {
                if at(b, j, "default")
                    && (j + 7 >= b.len() || !is_word(b[j + 7]))
                {
                    push("default");
                }
            } else if j < b.len() && b[j] == b'{' {                if let Some(off) = b[j..].iter().position(|&c| c == b'}') {
                    for spec in stripped[j + 1..j + off].split(',') {
                        let toks: Vec<&str> = spec.split_whitespace().collect();
                        if toks.is_empty() {
                            continue;
                        }
                        let (local, alias) = if toks.len() >= 3 && toks[1] == "as" {
                            (toks[0], Some(toks[2]))
                        } else {
                            (toks[0], None)
                        };
                        if REACT_ROUTER_ROOT_EXPORTS.contains(&local) {
                            push(local);
                        }
                        if alias == Some("default") {
                            push("default");
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

/// `app/root.tsx` de React Router v7 (T-RUST-18Z): el framework llama sus
/// exports por nombre y ubicación, así que cuentan como vivos aunque nada
/// los importe. El extractor ya los marca con `react_router_root`; aquí se
/// declara ese decorador para enraizarlos como producto, igual que
/// `astro_route` (T-RUST-18B). Sin esto, en openship
/// `apps/email/client/app/root.tsx` quedan DEAD `Layout:65` y
/// `ErrorBoundary:105` (falsos).
fn detect_react_router_root(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    let src_root = out.src_root.clone();
    let mut files: BTreeSet<String> = BTreeSet::new();
    let mut uses = 0usize;
    for d in walked {
        for f in &d.files {
            let rel = if d.rel == "." {
                f.clone()
            } else {
                format!("{}/{}", d.rel, f)
            };
            if !is_rr_root_rel(&rel) {
                continue;
            }
            if is_aux(&rel, &src_root) {
                continue;
            }
            let n = rr_root_exports(&strip_ts_comments(&read(&root.join(&rel))));
            if n.is_empty() {
                continue;
            }
            uses += n.len();
            files.insert(rel);
        }
    }
    if files.is_empty() {
        return;
    }
    let example = files.iter().next().cloned().unwrap_or_default();
    out.decorators
        .push((REACT_ROUTER_ROOT_DECORATOR.to_string(), uses, files.len(), example));
    out.notes.push(format!(
        "{} root.tsx file(s) export React Router framework names (Layout/ErrorBoundary/…) — rooted as product via the `react_router_root` decorator below",
        files.len()
    ));
}

#[cfg(test)]
mod tests_19n {
    //! Candados de T-RUST-19N (librería TS compilada → fuentes): árboles
    //! sintéticos, sin red. Cada uno arma un `package.json` (+ `tsconfig`
    //! cuando toca), corre `detect_ts` y afirma sobre el RESULTADO.
    use super::super::common::{walk, Findings, Lector};
    use super::*;

    fn mktree(name: &str) -> crate::tmp_test::Dir {
        let dir = crate::tmp_test::fixture(name);
        dir
    }

    fn w(dir: &Path, rel: &str, content: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    fn detect(dir: &Path) -> Findings {
        let walked = walk(dir);
        let mut out = Findings::default();
        detect_ts(dir, &walked, &mut out, &mut Lector::new(dir, None));
        out
    }

    fn has(entries: &[(String, String)], file: &str) -> bool {
        entries.iter().any(|(e, _)| e == file)
    }

    fn why_of<'a>(entries: &'a [(String, String)], file: &str) -> &'a str {
        entries
            .iter()
            .find(|(e, _)| e == file)
            .map(|(_, w)| w.as_str())
            .unwrap_or("")
    }

    /// T-RUST-19N.1: `main dist/index.js` + `outDir`/`rootDir` ⇒
    /// `src/index.ts` raíz (`types` al mismo archivo no duplica).
    #[test]
    fn main_dist_con_outdir_rootdir_da_src_index() {
        let dir = mktree("main");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","main":"./dist/index.js","types":"./dist/index.d.ts"}"#);
        w(&dir, "tsconfig.json", r#"{"compilerOptions":{"outDir":"./dist","rootDir":"./src"}}"#);
        w(&dir, "src/index.ts", "export const x = 1;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "src/index.ts"), "entrypoints: {:?}", out.entrypoints);
        assert_eq!(out.entrypoints.iter().filter(|(e, _)| e == "src/index.ts").count(), 1, "sin duplicado main+types");
        let why = why_of(&out.entrypoints, "src/index.ts");
        assert!(why.contains("package.json main"), "procedencia main: {why}");
        assert!(why.contains("outDir/rootDir"), "vía tsconfig: {why}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19N.2: `bin` objeto con 2 comandos ⇒ ambas fuentes.
    #[test]
    fn bin_objeto_con_dos_comandos_da_ambas_fuentes() {
        let dir = mktree("bin");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","bin":{"cmd-a":"dist/cli-a.js","cmd-b":"dist/cli-b.js"}}"#);
        w(&dir, "tsconfig.json", r#"{"compilerOptions":{"outDir":"dist","rootDir":"src"}}"#);
        w(&dir, "src/cli-a.ts", "export const a = 1;\n");
        w(&dir, "src/cli-b.ts", "export const b = 2;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "src/cli-a.ts"), "entrypoints: {:?}", out.entrypoints);
        assert!(has(&out.entrypoints, "src/cli-b.ts"), "entrypoints: {:?}", out.entrypoints);
        assert!(why_of(&out.entrypoints, "src/cli-a.ts").contains("package.json bin:cmd-a"), "procedencia bin: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19N.3: `exports` con condiciones e subruta ⇒ resueltas
    /// (condiciones `import`/`require`/`types` y subruta `./extra`).
    #[test]
    fn exports_con_condiciones_y_subruta_resueltas() {
        let dir = mktree("exports");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","exports":{".":{"types":"./dist/index.d.ts","import":"./dist/index.mjs","require":"./dist/index.cjs"},"./extra":"./dist/extra.js"}}"#);
        w(&dir, "tsconfig.json", r#"{"compilerOptions":{"outDir":"dist","rootDir":"src"}}"#);
        w(&dir, "src/index.ts", "export const x = 1;\n");
        w(&dir, "src/extra.ts", "export const e = 1;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "src/index.ts"), "entrypoints: {:?}", out.entrypoints);
        assert!(has(&out.entrypoints, "src/extra.ts"), "entrypoints: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19N: `exports` como arreglo de alternativas también cuenta.
    #[test]
    fn exports_arreglo_de_alternativas_cuenta() {
        let dir = mktree("exparr");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","exports":{".":["./dist/a.js","./dist/b.js"]}}"#);
        w(&dir, "tsconfig.json", r#"{"compilerOptions":{"outDir":"dist","rootDir":"src"}}"#);
        w(&dir, "src/a.ts", "export const a = 1;\n");
        w(&dir, "src/b.ts", "export const b = 1;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "src/a.ts"), "entrypoints: {:?}", out.entrypoints);
        assert!(has(&out.entrypoints, "src/b.ts"), "entrypoints: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19N.4: tsconfig con `extends` que define `outDir` ⇒ vale.
    #[test]
    fn tsconfig_con_extends_que_define_outdir_vale() {
        let dir = mktree("extends");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","main":"dist/index.js"}"#);
        w(&dir, "tsconfig.json", r#"{"extends":"./tsconfig.base.json","compilerOptions":{"strict":true}}"#);
        w(&dir, "tsconfig.base.json", r#"{"compilerOptions":{"outDir":"dist","rootDir":"src"}}"#);
        w(&dir, "src/index.ts", "export const x = 1;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "src/index.ts"), "entrypoints: {:?}", out.entrypoints);
        assert!(why_of(&out.entrypoints, "src/index.ts").contains("outDir/rootDir"), "vía extends: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19FE: el tsconfig comentado con `extends` como lista se lee
    /// por la misma vía JSONC: el último de la lista que define manda
    /// (`outDir` de `b`), y lo que no define (`rootDir`) viene del primero.
    #[test]
    fn tsconfig_comentado_con_extends_lista_da_outdir_y_rootdir() {
        let dir = mktree("extends-lista-comentado");
        w(
            &dir,
            "tsconfig.json",
            "{\n  // la base manda tras este archivo\n  \"extends\": [\"./a.json\", /* la última gana */ \"./b.json\"],\n  \"compilerOptions\": { \"strict\": true, },\n}\n",
        );
        w(&dir, "a.json", r#"{"compilerOptions":{"rootDir":"src"}}"#);
        w(&dir, "b.json", r#"{"compilerOptions":{"outDir":"build2"}}"#);
        let (out_dir, root_dir) = tsconfig_dirs(&dir, "");
        assert_eq!(out_dir.as_deref(), Some("build2"), "outDir del último de la lista");
        assert_eq!(root_dir.as_deref(), Some("src"), "rootDir heredado del primero");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19N.5: `package.json` sin tsconfig con `src/` paralelo ⇒
    /// `src/<ruta>` (se quita el segmento de salida `dist/`).
    #[test]
    fn sin_tsconfig_con_src_paralelo_cae_a_src() {
        let dir = mktree("sin-tsconfig");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","main":"dist/index.js"}"#);
        w(&dir, "src/index.ts", "export const x = 1;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "src/index.ts"), "entrypoints: {:?}", out.entrypoints);
        assert!(why_of(&out.entrypoints, "src/index.ts").contains("src/"), "vía src/: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19N.6: entrada inexistente ⇒ aviso en el toml, no silencio
    /// (no es raíz y `notes` —que `render` escribe como comentario— la nombra).
    #[test]
    fn entrada_inexistente_se_avisa_en_el_toml() {
        let dir = mktree("fantasma");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","main":"dist/ghost.js"}"#);
        w(&dir, "tsconfig.json", r#"{"compilerOptions":{"outDir":"dist","rootDir":"src"}}"#);
        w(&dir, "src/real.ts", "export const r = 1;\n");
        let out = detect(&dir);
        assert!(!has(&out.entrypoints, "dist/ghost.js"), "el fantasma no es raíz: {:?}", out.entrypoints);
        assert!(!out.entrypoints.iter().any(|(e, _)| e.contains("ghost")), "ninguna raíz fantasma: {:?}", out.entrypoints);
        assert!(out.notes.iter().any(|n| n.contains("dist/ghost.js")), "el aviso nombra la entrada: {:?}", out.notes);
        let text = super::super::render::render(&dir, &out);
        assert!(text.contains("dist/ghost.js"), "el toml dice lo irresoluble:\n{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests_19ac {
    //! Candados de T-RUST-19AC (entrada general de librería TS + `next`
    //! cercano para middleware): árboles sintéticos, sin red. Regla general
    //! por lenguaje/framework, nunca por nombre de repo, carpeta o paquete.
    use super::super::common::{walk, Findings, Lector};
    use super::*;

    fn mktree(name: &str) -> crate::tmp_test::Dir {
        let dir = crate::tmp_test::fixture(name);
        dir
    }

    fn w(dir: &Path, rel: &str, content: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    fn detect(dir: &Path) -> Findings {
        let walked = walk(dir);
        let mut out = Findings::default();
        detect_ts(dir, &walked, &mut out, &mut Lector::new(dir, None));
        out
    }

    fn has(entries: &[(String, String)], file: &str) -> bool {
        entries.iter().any(|(e, _)| e == file)
    }

    /// T-RUST-19AC.1: `exports ./distribution/index.js` + `source/index.ts`
    /// (sin tsconfig) ⇒ raíz `source/index.ts` por búsqueda por nombre.
    #[test]
    fn exports_distribution_con_source_por_nombre() {
        let dir = mktree("dist-source");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","exports":{".":"./distribution/index.js"}}"#);
        w(&dir, "source/index.ts", "export const x = 1;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "source/index.ts"), "entrypoints: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19AC.2: tsconfig con `outDir build` y `rootDir lib` ⇒ raíz
    /// `lib/...` vía tsconfig, sin suponer `dist/`/`src/`.
    #[test]
    fn tsconfig_build_lib_da_lib() {
        let dir = mktree("build-lib");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","main":"./build/index.js"}"#);
        w(&dir, "tsconfig.json", r#"{"compilerOptions":{"outDir":"build","rootDir":"lib"}}"#);
        w(&dir, "lib/index.ts", "export const x = 1;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "lib/index.ts"), "entrypoints: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19AC.3: paquete sin `next` con `src/middleware.ts` ⇒ no se
    /// declara como proxy Next.
    #[test]
    fn sin_next_middleware_no_es_proxy() {
        let dir = mktree("sin-next");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","dependencies":{"react":"18.0.0"}}"#);
        w(&dir, "src/middleware.ts", "export function middleware() {}\n");
        let out = detect(&dir);
        assert!(!has(&out.entrypoints, "src/middleware.ts"), "no es proxy sin next: {:?}", out.entrypoints);
        assert!(!has(&out.entrypoints, "middleware.ts"), "no es proxy sin next: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Retorno M-571.1: `exports` con comodín `./*` publica cada módulo de
    /// primer nivel de la fuente: `src/a.ts` y `src/b.ts` son raíz, con la
    /// misma resolución que la entrada principal. La otra mitad del candado
    /// (lo que solo `src/b.ts` reexporta vive por ser raíz) está en
    /// `crates/graph/tests/ts_wildcard_19ac.rs`.
    #[test]
    fn exports_comodin_publica_modulos_de_primer_nivel() {
        let dir = mktree("comodin");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","exports":{"./*":{"import":{"types":"./esm/*.d.mts","default":"./esm/*.mjs"},"default":"./*.js"}}}"#);
        w(&dir, "src/a.ts", "export const a = 1;\n");
        w(&dir, "src/b.ts", "export { hola } from \"./nested/impl.ts\";\n");
        w(&dir, "src/nested/impl.ts", "export function hola(): number {\n\treturn 1;\n}\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "src/a.ts"), "a.ts raíz por ./*: {:?}", out.entrypoints);
        assert!(has(&out.entrypoints, "src/b.ts"), "b.ts raíz por ./*: {:?}", out.entrypoints);
        assert!(out.entrypoints.iter().any(|(e, w)| e == "src/a.ts" && w.contains("exports ./*")), "procedencia ./*: {:?}", out.entrypoints);
        assert!(!has(&out.entrypoints, "src/nested/impl.ts"), "lo anidado no lo publica ./*: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Retorno M-571.2: subruta explícita `./shallow` resuelve a su fuente
    /// igual que la entrada principal.
    #[test]
    fn exports_subruta_explicita_resuelve_a_fuente() {
        let dir = mktree("shallow");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","exports":{".":"./dist/index.js","./shallow":"./dist/shallow.js"}}"#);
        w(&dir, "tsconfig.json", r#"{"compilerOptions":{"outDir":"dist","rootDir":"src"}}"#);
        w(&dir, "src/index.ts", "export const x = 1;\n");
        w(&dir, "src/shallow.ts", "export const s = 1;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "src/shallow.ts"), "entrypoints: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Retorno M-571.3: el comodín no publica lo anidado ni tests: solo el
    /// primer nivel del directorio fuente es raíz.
    #[test]
    fn exports_comodin_no_publica_anidados_ni_tests() {
        let dir = mktree("comodin-fondo");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","exports":{"./*":"./dist/*.js"}}"#);
        w(&dir, "tsconfig.json", r#"{"compilerOptions":{"outDir":"dist","rootDir":"src"}}"#);
        w(&dir, "src/a.ts", "export const a = 1;\n");
        w(&dir, "src/nested/x.ts", "export const x = 1;\n");
        w(&dir, "src/a.test.ts", "export const t = 1;\n");
        let out = detect(&dir);
        assert!(has(&out.entrypoints, "src/a.ts"), "entrypoints: {:?}", out.entrypoints);
        assert!(!has(&out.entrypoints, "src/nested/x.ts"), "anidado no raíz: {:?}", out.entrypoints);
        assert!(!has(&out.entrypoints, "src/a.test.ts"), "test no raíz: {:?}", out.entrypoints);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests_19aq {
    //! Candados de T-RUST-19AQ (convención de framework solo con el
    //! framework declarado y en su sitio): árboles sintéticos, sin red.
    //! Regla general por framework y ubicación, nunca por nombre de repo,
    //! carpeta o paquete conocido.
    use super::super::common::{walk, Findings, Lector};
    use super::*;

    fn mktree(name: &str) -> crate::tmp_test::Dir {
        let dir = crate::tmp_test::fixture(name);
        dir
    }

    fn w(dir: &Path, rel: &str, content: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    fn detect(dir: &Path) -> Findings {
        let walked = walk(dir);
        let mut out = Findings::default();
        detect_ts(dir, &walked, &mut out, &mut Lector::new(dir, None));
        out
    }

    fn conv(out: &Findings) -> &[String] {
        out.convention_roots.as_deref().unwrap_or(&[])
    }

    /// T-RUST-19AQ (a): repo TS sin `next` en `package.json`, con
    /// `src/store/loading.ts` ⇒ no es raíz por convención.
    #[test]
    fn sin_next_loading_no_es_convencion() {
        let dir = mktree("sin-next");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","dependencies":{"react":"18.0.0"}}"#);
        w(&dir, "src/store/loading.ts", "export const x = 1;\n");
        w(&dir, "src/index.ts", "export const y = 2;\n");
        let out = detect(&dir);
        assert!(conv(&out).is_empty(), "sin next no hay convención: {:?}", conv(&out));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19AQ (b): repo con `next` y `app/dashboard/page.tsx` ⇒ sí
    /// es raíz por convención.
    #[test]
    fn con_next_page_en_app_si_es_convencion() {
        let dir = mktree("con-next");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","dependencies":{"next":"14.0.0"}}"#);
        w(&dir, "app/dashboard/page.tsx", "export default function P() {}\n");
        let out = detect(&dir);
        assert!(conv(&out).iter().any(|c| c == "app/dashboard/page.tsx"), "conv: {:?}", conv(&out));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19AQ (c): con `next`, pero un `page.ts` fuera de `app/` y de
    /// `pages/` ⇒ no es raíz por convención.
    #[test]
    fn con_next_page_fuera_de_app_no_es_convencion() {
        let dir = mktree("fuera-de-app");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0","dependencies":{"next":"14.0.0"}}"#);
        w(&dir, "lib/page.ts", "export const z = 3;\n");
        let out = detect(&dir);
        assert!(!conv(&out).iter().any(|c| c == "lib/page.ts"), "fuera de app/pages no es convención: {:?}", conv(&out));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-RUST-19AQ (paquete anidado): con `next` en `apps/web/package.json`
    /// y `apps/web/app/page.tsx` ⇒ sí es convención; `apps/web/lib/page.ts`
    /// ⇒ no lo es.
    #[test]
    fn paquete_anidado_solo_su_app_es_convencion() {
        let dir = mktree("anidado");
        w(&dir, "package.json", r#"{"name":"root","version":"1.0.0","private":true}"#);
        w(&dir, "apps/web/package.json", r#"{"name":"web","version":"1.0.0","dependencies":{"next":"14.0.0"}}"#);
        w(&dir, "apps/web/app/page.tsx", "export default function P() {}\n");
        w(&dir, "apps/web/lib/page.ts", "export const z = 3;\n");
        let out = detect(&dir);
        assert!(conv(&out).iter().any(|c| c == "apps/web/app/page.tsx"), "conv: {:?}", conv(&out));
        assert!(!conv(&out).iter().any(|c| c == "apps/web/lib/page.ts"), "lib fuera de app no es convención: {:?}", conv(&out));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn con_react_router_dev_declara_rutas_como_raices() {
        let dir = mktree("con-rr-dev");
        w(
            &dir,
            "package.json",
            r#"{"name":"x","version":"1.0.0","dependencies":{"react-router":"7.0.0"},"devDependencies":{"@react-router/dev":"7.0.0"}}"#,
        );
        w(&dir, "app/routes.ts", "export default [];\n");
        w(&dir, "app/routes/home.tsx", "export default function Home() { return null; }\n");
        let out = detect(&dir);
        assert!(
            conv(&out).iter().any(|c| c == "app/routes/home.tsx"),
            "conv: {:?}",
            conv(&out)
        );
        assert!(
            out.convention_dirs.iter().any(|(d, _)| d == "app/routes/"),
            "convention_dirs: {:?}",
            out.convention_dirs
        );
        assert!(
            out.notes.iter().any(|n| n.contains("React Router")),
            "notes: {:?}",
            out.notes
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sin_react_router_dev_no_declara_rutas_de_app_routes() {
        let dir = mktree("sin-rr-dev");
        w(&dir, "package.json", r#"{"name":"x","version":"1.0.0"}"#);
        w(&dir, "app/routes.ts", "export default [];\n");
        w(&dir, "app/routes/home.tsx", "export default function Home() { return null; }\n");
        let out = detect(&dir);
        assert!(conv(&out).is_empty(), "sin @react-router/dev no hay convención: {:?}", conv(&out));
        assert!(
            out.convention_dirs.is_empty(),
            "sin @react-router/dev no hay convention_dirs: {:?}",
            out.convention_dirs
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
