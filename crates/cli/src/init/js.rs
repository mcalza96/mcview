use std::collections::{BTreeSet};
use std::path::{Path};
use super::common::{Findings, read, is_aux, join_rel, normpath, basename_posix, WalkDir, glob_rel};





/// `"(?:main|module|bin)"\s*:\s*"([^"]+)"` con finditer (package.json).
fn package_json_entrypoints(src: &str) -> Vec<String> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != '"' {
                j += 1;
            }
            let key: String = chars[i + 1..j].iter().collect();
            if ["main", "module", "bin"].contains(&key.as_str()) && j < chars.len() {
                let mut k = j + 1;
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
                            out.push(chars[start..m].iter().collect());
                            i = m + 1;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

// -------------------------------------------------------------- detect: ts

/// Nombres que Next.js carga por NOMBRE dentro del App Router (T-RUST-19D):
/// además de `page`/`layout`/`route` (que ya estaban), `loading`, `error`,
/// `not-found`, `template`, `global-error` y `default` (rutas paralelas).
/// Vale cualquier extensión de código JS/TS (`page.js` en un proyecto JS es
/// la misma convención que `page.tsx`); fuera quedan `.d.ts` y los
/// componentes con mayúscula (`Error.tsx` no es la convención `error`).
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
    const EXTS: &[&str] = &["ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs"];
    if name.ends_with(".d.ts") {
        return false;
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) => {
            STEMS.contains(&stem) && EXTS.contains(&ext.to_ascii_lowercase().as_str())
        }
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

pub(crate) fn detect_ts(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    let mut conv: Vec<String> = Vec::new();
    for d in walked {
        for f in &d.files {
            if is_next_convention_file(f) {
                conv.push(if d.rel == "." {
                    f.clone()
                } else {
                    format!("{}/{}", d.rel, f)
                });
            }
        }
    }
    if !conv.is_empty() {
        out.door_candidates = Some(
            conv.iter()
                .filter(|f| is_next_door_file(f))
                .map(|f| (f.clone(), 1usize))
                .collect(),
        );
        out.notes.push(format!(
            "{} files loaded by framework convention (Next.js page/layout/route/loading/error/…) — those are the roots, and `ts.py` already declares them: nothing to write here",
            conv.len()
        ));
        out.convention_roots = Some(conv);
    }
    detect_next_special_roots(root, walked, out);
    detect_server_actions(root, walked, out);
    detect_astro_endpoints(root, walked, out);
    detect_react_router_routes(root, walked, out);
    detect_react_router_root(root, walked, out);
    let pkg = root.join("package.json");
    if pkg.exists() {
        for entry in package_json_entrypoints(&read(&pkg)) {
            // Solo archivos reales: un `main` que apunta a `dist/` (salida
            // de build) o a un archivo que no existe no es una raíz
            // (retorno 18H: con convención ya no se pisa con `./` y el
            // fantasma quedaría en `dirs`).
            if root.join(&entry).is_file() {
                out.entrypoints
                    .push((entry, "declared in package.json".to_string()));
            }
        }
    }
    // Paquetes del workspace (T-RUST-18H): cada package.json declara sus
    // propias entradas (`exports`, además de `main`/`module`/`bin`). Sin
    // esto, un monorepo como runonweb (19 entradas en
    // `packages/runonweb`) no propone ninguna raíz y cae al fallback caro.
    // La raíz keeps su escáner literal (paridad con el oráculo); los
    // paquetes del workspace exigen que el archivo exista.
    let legacy: BTreeSet<String> = package_json_entrypoints(&read(&pkg))
        .into_iter()
        .map(|s| {
            s.strip_prefix("./")
                .unwrap_or(&s)
                .to_string()
        })
        .collect();
    for pkg_dir in js_package_dirs(root) {
        let manifest = if pkg_dir.is_empty() {
            root.join("package.json")
        } else {
            root.join(&pkg_dir).join("package.json")
        };
        // La raíz ya aportó `main`/`module`/`bin` por el escáner literal
        // (paridad con el oráculo); aquí solo suma sus `exports`, si tiene.
        let skip_legacy = manifest == pkg;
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
            // En la raíz el escáner literal ya aportó main/module/bin.
            if skip_legacy && legacy.contains(&target) {
                continue;
            }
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
    // Directorios de convención del framework (M-466, retorno 2 T-RUST-18H):
    // lo que el framework carga por nombre (`app/` de Next, `app/routes` de
    // react-router, `src/pages` de astro, `src/routes` de sveltekit) no sale
    // de `package.json`, así que sin esto queda fuera de `dirs` y sus
    // páginas se leen como DEAD.
    out.convention_dirs = js_framework_convention_dirs(root);
    // Costuras de red por defecto (T-RUST-19I, vista latency 2/3, M-468).
    detect_latency_sinks(root, out);
}

// -------------------------------------------- detect: next special roots

/// Nombres de dependencia declarados en un manifiesto (`dependencies`,
/// `devDependencies` o `peerDependencies`, como `has_dep` de
/// `js_framework_convention_dirs`).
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
    for pkg_dir in js_package_dirs(root) {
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
    for pkg_dir in js_package_dirs(root) {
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
        if !out.entrypoints.iter().any(|(e, _)| e == &rel) {
            out.entrypoints.push((
                rel,
                "Next.js proxy/middleware/instrumentation — called by the framework by location, not imported".to_string(),
            ));
        }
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

fn detect_server_actions(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    const EXTS: &[&str] = &["ts", "tsx", "js", "jsx", "mts", "cts", "mjs", "cjs"];
    let src_root = out.src_root.clone();
    let mut hits: Vec<String> = Vec::new();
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
            let stripped = strip_ts_comments(&read(&root.join(&rel)));
            if has_use_server_directive(&stripped) {
                hits.push(rel);
            }
        }
    }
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

// ------------------------------------------------- detect: js workspaces

/// Directorios de paquetes JS/TS del repo (T-RUST-18H), relativos a la
/// raíz (`""` = la raíz misma): la raíz más cada directorio que calce con
/// `workspaces` del package.json raíz o con `packages:` de
/// `pnpm-workspace.yaml`. Solo directorios con package.json propio.
/// Ordenados para un `--init` determinista.
fn js_package_dirs(root: &Path) -> Vec<String> {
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
    let mut dirs: Vec<String> = vec![String::new()];
    for pat in patterns {
        let mut hits = glob_rel(root, &pat);
        hits.sort();
        for hit in hits {
            if root.join(&hit).is_dir()
                && root.join(&hit).join("package.json").is_file()
                && !dirs.contains(&hit)
            {
                dirs.push(hit);
            }
        }
    }
    dirs.sort();
    dirs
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

/// Entradas declaradas de un package.json (T-RUST-18H): `main`, `module`,
/// `bin` (string o mapa nombre→ruta) y cada string bajo `exports` (sea
/// ruta directa o mapa de condiciones `types`/`import`/`default`).
/// Rutas relativas al directorio del paquete, con `./` inicial quitado.
/// Solo código JS/TS: fuera quedan `package.json` (patrón
/// `"./package.json": "./package.json"`), `.css` y `.d.ts` — existen en el
/// árbol pero no son raíces del grafo (openship: `packages/ui` exporta
/// `globals.css`, `packages/openship` expone su manifiesto).
fn js_package_entry_targets(pkg_src: &str) -> Vec<String> {
    fn code_ext_ok(target: &str) -> bool {
        let base = target.rsplit('/').next().unwrap_or(target);
        let lower = base.to_ascii_lowercase();
        for d in [".d.ts", ".d.mts", ".d.cts"] {
            if lower.ends_with(d) {
                return false;
            }
        }
        matches!(
            lower.rsplit('.').next().unwrap_or(""),
            "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs"
        )
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(pkg_src) else {
        return Vec::new();
    };
    let Some(obj) = v.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for key in ["main", "module"] {
        if let Some(s) = obj.get(key).and_then(|x| x.as_str()) {
            out.push(s.to_string());
        }
    }
    match obj.get("bin") {
        Some(serde_json::Value::String(s)) => out.push(s.clone()),
        Some(serde_json::Value::Object(map)) => {
            let mut names: Vec<&String> = map.keys().collect();
            names.sort();
            for n in names {
                if let Some(s) = map[n].as_str() {
                    out.push(s.to_string());
                }
            }
        }
        _ => {}
    }
    fn walk_exports(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::String(s) => out.push(s.clone()),
            serde_json::Value::Object(map) => {
                for (_, child) in map {
                    walk_exports(child, out);
                }
            }
            _ => {}
        }
    }
    if let Some(exports) = obj.get("exports") {
        walk_exports(exports, &mut out);
    }
    out.into_iter()
        .filter_map(|s| {
            let s = s.strip_prefix("./").unwrap_or(&s).to_string();
            if s.is_empty() || s.starts_with('.') || s.starts_with('/') {
                return None;
            }
            if !code_ext_ok(&s) {
                return None;
            }
            Some(s)
        })
        .collect()
}

// ------------------------------------------------- detect: js conventions

/// Directorios que el framework JS carga por convención (M-466, retorno 2
/// T-RUST-18H), relativos a la raíz con `/` final: para cada paquete del
/// workspace con el framework en dependencias (`dependencies`,
/// `devDependencies` o `peerDependencies`), su directorio de convención si
/// existe en el árbol. Next usa el App Router (`app/`, `src/app/`) y el Pages
/// Router (`pages/`, `src/pages/`); react-router `app/routes`; astro
/// `src/pages`; sveltekit `src/routes`. Solo directorios reales, ordenados
/// para un `--init` determinista.
fn js_framework_convention_dirs(root: &Path) -> Vec<(String, String)> {
    fn has_dep(manifest: &serde_json::Value, name: &str) -> bool {
        ["dependencies", "devDependencies", "peerDependencies"]
            .iter()
            .any(|k| {
                manifest
                    .get(k)
                    .and_then(|d| d.as_object())
                    .is_some_and(|d| d.contains_key(name))
            })
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for pkg_dir in js_package_dirs(root) {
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
        let label = if pkg_dir.is_empty() {
            "package.json".to_string()
        } else {
            format!("{pkg_dir}/package.json")
        };
        let mut cands: Vec<(&str, &str)> = Vec::new();
        if has_dep(&manifest, "next") {
            cands.extend(
                ["app", "src/app", "pages", "src/pages"]
                    .iter()
                    .map(|d| (*d, "next")),
            );
        }
        if has_dep(&manifest, "react-router") {
            cands.push(("app/routes", "react-router"));
        }
        if has_dep(&manifest, "astro") {
            cands.push(("src/pages", "astro"));
        }
        if has_dep(&manifest, "@sveltejs/kit") {
            cands.push(("src/routes", "sveltekit"));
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

/// Astro endpoint verbs (T-RUST-18B): `src/pages/**/*.ts` files exporting one
/// of these are HTTP endpoints — Astro calls them by name and location,
/// exactly like a page.
const ASTRO_VERBS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "ALL"];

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
        .push(("astro_route".to_string(), uses, files.len(), example));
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

/// Exports de framework que React Router v7 llama por nombre y ubicación
/// en `app/root.tsx` (T-RUST-18Z). Espejo de
/// `REACT_ROUTER_ROOT_EXPORTS` en `crates/extract/src/typescript.rs`: el
/// extractor emite sobre ellos el decorador de abajo y aquí se declara.
const RR_ROOT_NAMED: &[&str] = &[
    "Layout",
    "ErrorBoundary",
    "meta",
    "links",
    "loader",
    "HydrateFallback",
];

/// Nombre del decorador que el extractor emite sobre esos exports.
/// Declarado en `[roots] decorators`, los enraíza como producto.
const RR_ROOT_DECORATOR: &str = "react_router_root";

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
    for name in RR_ROOT_NAMED {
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
                        if RR_ROOT_NAMED.contains(&local) {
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
        .push((RR_ROOT_DECORATOR.to_string(), uses, files.len(), example));
    out.notes.push(format!(
        "{} root.tsx file(s) export React Router framework names (Layout/ErrorBoundary/…) — rooted as product via the `react_router_root` decorator below",
        files.len()
    ));
}
