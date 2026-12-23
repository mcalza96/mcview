//! `mcview --latency RUTA` (T-RUST-19J, parte 3 de 3 de la vista
//! `--latency`): qué esperas bloquean una navegación Next.js y dónde.
//!
//! La cadena se arma desde el sistema de archivos (aquí, no en las
//! vistas): proxy o middleware (si su `matcher` la cubre; si no se puede
//! decidir, se dice y se incluye), los `layout.tsx` de la raíz a la hoja
//! y la `page.tsx` u hoja `route.ts`. El cómputo puro vive en
//! `views::latency`; esta capa solo resuelve archivos, convierte hechos
//! y presenta. `latency_payload` es la misma tubería para la herramienta
//! MCP `mcview_latency`.

use super::Ctx;
use super::cmd_common::json_for_display;
use mcview_views::display::display;
use mcview_views::latency as lat;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Facts `--latency` reads (T-OPT-08): the file directive, the import
/// bindings (alias seeds), the awaits, the JSX suspense boundaries and the
/// export names they resolve. Symbols, ref sites, skeletons and the rest
/// are skipped on decode.
#[derive(serde::Deserialize)]
struct LatencyFacts {
    #[serde(default)]
    directive: String,
    #[serde(default)]
    imports: BTreeMap<String, mcview_facts::ImportBinding>,
    #[serde(default)]
    waits: Vec<mcview_facts::FunctionWaits>,
    #[serde(default)]
    suspense: Vec<mcview_facts::SuspenseBoundary>,
    #[serde(default)]
    named_exports: Vec<String>,
    #[serde(default)]
    default_exports: Vec<String>,
}

impl mcview_index::FactsSubset for LatencyFacts {
    type Out = mcview_facts::FileFacts;
    const FIELDS: &'static [&'static str] = &[
        "default_exports",
        "directive",
        "imports",
        "named_exports",
        "suspense",
        "waits",
    ];

    fn from_facts(f: &mcview_facts::FileFacts) -> Self::Out {
        mcview_facts::FileFacts {
            directive: f.directive.clone(),
            imports: f.imports.clone(),
            waits: f.waits.clone(),
            suspense: f.suspense.clone(),
            named_exports: f.named_exports.clone(),
            default_exports: f.default_exports.clone(),
            ..Default::default()
        }
    }

    fn from_json(text: &str) -> Option<Self::Out> {
        serde_json::from_str::<LatencyFacts>(text)
            .ok()
            .map(|s| mcview_facts::FileFacts {
                directive: s.directive,
                imports: s.imports,
                waits: s.waits,
                suspense: s.suspense,
                named_exports: s.named_exports,
                default_exports: s.default_exports,
                ..Default::default()
            })
    }
}

const CODE_EXTS: &[&str] = &["tsx", "ts", "jsx", "js", "mts", "cts", "mjs", "cjs"];
const PAGE_NAMES: &[&str] = &["page.tsx", "page.ts", "page.jsx", "page.js"];
const ROUTE_NAMES: &[&str] = &["route.ts", "route.tsx", "route.js", "route.jsx"];
const LAYOUT_NAMES: &[&str] = &["layout.tsx", "layout.ts", "layout.jsx", "layout.js"];
const LOADING_NAMES: &[&str] = &["loading.tsx", "loading.ts", "loading.jsx", "loading.js"];
const ROOT_NAMES: &[&str] = &["proxy", "middleware"];

fn first_existing(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    names
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())
}

/// Hijos directorio (ordenados) de `dir`.
fn child_dirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return out,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            if let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) {
                out.push((name, path));
            }
        }
    }
    out.sort();
    out
}

fn es_grupo(nombre: &str) -> bool {
    nombre.starts_with('(') && nombre.ends_with(')')
}

fn es_paralela(nombre: &str) -> bool {
    nombre.starts_with('@')
}

fn es_dinamico(nombre: &str) -> bool {
    nombre.starts_with('[')
}

/// Baja `segs` desde `dir`: exacto, luego grupos/paralelas (transparentes),
/// luego dinámicos. Lo primero que da hoja gana.
fn match_route(dir: &Path, segs: &[&str]) -> Option<PathBuf> {
    if segs.is_empty() {
        return Some(dir.to_path_buf());
    }
    let hijos = child_dirs(dir);
    if let Some((_, p)) = hijos.iter().find(|(n, _)| n == segs[0]) {
        if let Some(hoja) = match_route(p, &segs[1..]) {
            return Some(hoja);
        }
    }
    for (n, p) in &hijos {
        if es_grupo(n) || es_paralela(n) {
            if let Some(hoja) = match_route(p, segs) {
                return Some(hoja);
            }
        }
    }
    for (n, p) in &hijos {
        if es_dinamico(n) {
            if let Some(hoja) = match_route(p, &segs[1..]) {
                return Some(hoja);
            }
        }
    }
    None
}

/// `rel` con `/` desde `root` hasta `path` (ambos absolutos o ambos relativos).
fn rel_of(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root)
        .ok()
        .map(|r| r.to_string_lossy().replace('\\', "/"))
}

/// ¿Trae `dir` (o su subárbol cercano) alguna hoja Next?
fn trae_hojas(dir: &Path) -> bool {
    let mut pila: Vec<(PathBuf, usize)> = vec![(dir.to_path_buf(), 0)];
    while let Some((d, h)) = pila.pop() {
        if h > 6 {
            continue;
        }
        let hijos = child_dirs(&d);
        for base in ["page", "layout", "route", "loading"] {
            for ext in CODE_EXTS {
                if d.join(format!("{base}.{ext}")).is_file() {
                    return true;
                }
            }
        }
        for (_, sub) in hijos {
            pila.push((sub, h + 1));
        }
    }
    false
}

/// Directorios `app/` candidatos bajo `root` (con hojas Next dentro),
/// ordenados. Poda los ignorados del facts.
fn app_dirs(root: &Path) -> Vec<PathBuf> {
    let ignorados: BTreeSet<&str> = mcview_facts::DEFAULT_IGNORED.iter().copied().collect();
    let mut out = Vec::new();
    let mut pila: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, hondo)) = pila.pop() {
        if hondo > 5 {
            continue;
        }
        for (nombre, ruta) in child_dirs(&dir) {
            if ignorados.contains(nombre.as_str()) {
                continue;
            }
            if nombre == "app" && trae_hojas(&ruta) {
                out.push(ruta.clone());
            }
            pila.push((ruta, hondo + 1));
        }
    }
    out.sort();
    out
}

/// Extrae los patrones del `matcher` (`export const config = { matcher: …
/// }`): de cada `matcher`, el primer `[...]` balanceado y sus cadenas.
/// `None` cuando no hay ninguno legible.
fn extract_matcher(texto: &str) -> Option<Vec<String>> {
    let mut patrones: Vec<String> = Vec::new();
    let mut desde = 0;
    while let Some(pos) = texto[desde..].find("matcher") {
        let base = desde + pos + "matcher".len();
        let resto = &texto[base..];
        // Primer `[` cercano (si aparece `;` o `}` antes, no es el matcher).
        let abre = resto.find('[').unwrap_or(usize::MAX);
        let corta = resto.find([';', '}']).unwrap_or(usize::MAX);
        if abre == usize::MAX || corta < abre || abre > 300 {
            desde = base;
            continue;
        }
        let mut hondo = 0;
        let mut comilla: Option<char> = None;
        let mut actual = String::new();
        let mut dentro: Vec<String> = Vec::new();
        let chars: Vec<char> = resto[abre..].chars().collect();
        let mut i = 0;
        let mut cierra: Option<usize> = None;
        while i < chars.len() {
            let c = chars[i];
            if let Some(q) = comilla {
                if c == '\\' && i + 1 < chars.len() {
                    actual.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if c == q {
                    dentro.push(std::mem::take(&mut actual));
                    comilla = None;
                } else {
                    actual.push(c);
                }
            } else if c == '\'' || c == '"' {
                comilla = Some(c);
            } else if c == '[' {
                hondo += 1;
            } else if c == ']' {
                hondo -= 1;
                if hondo == 0 {
                    cierra = Some(i);
                    break;
                }
            }
            i += 1;
        }
        if cierra.is_some() {
            for d in dentro {
                if !d.is_empty() && !patrones.contains(&d) {
                    patrones.push(d);
                }
            }
        }
        desde = base + 1;
    }
    if patrones.is_empty() {
        None
    } else {
        Some(patrones)
    }
}

/// Resuelve un spec con alias `@/` al archivo bajo `root` (la forma que
/// Next mapea por `paths`: primero `<root>/…`, luego `<root>/src/…`),
/// probando extensiones TS/JS e `index.*`. `None` si no hay archivo.
fn resuelve_alias(root: &Path, spec: &str) -> Option<PathBuf> {
    let rel = spec.strip_prefix("@/")?;
    if rel.is_empty() || rel.contains("..") {
        return None;
    }
    for base in [root.join(rel), root.join("src").join(rel)] {
        if base.is_file() {
            return Some(base);
        }
        for ext in CODE_EXTS {
            let cand = base.with_extension(ext);
            if cand.is_file() {
                return Some(cand);
            }
        }
        for ext in CODE_EXTS {
            let cand = base.join(format!("index.{ext}"));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Semillas por alias `@/` (T-RUST-19J retorno 1, punto B): por cada
/// archivo eslabón, los ids de los símbolos que sus imports `@/` nombran
/// en el archivo donde viven. El grafo resuelve `@/` con tsconfig y cae
/// al pase por nombre; cuando el nombre es ambiguo (u otra razón) la
/// arista se pierde y la page no alcanza lo transitivo. Sembrar el destino
/// exacto del spec no inventa alcance: es el archivo que el import nombra.
fn semillas_alias(
    root: &Path,
    facts: &std::collections::BTreeMap<String, mcview_facts::FileFacts>,
    vgraph: &mcview_views::graph::Graph,
    links: &[lat::ChainLink],
) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for link in links {
        let Some(origen) = facts.get(&link.file) else {
            continue;
        };
        let mut vistos: BTreeSet<String> = BTreeSet::new();
        for visto in &origen.imports {
            let spec = visto.1.spec.clone();
            let nombrado = visto.1.imported.clone();
            if !spec.starts_with("@/") {
                continue;
            }
            let Some(destino) = resuelve_alias(root, &spec) else {
                continue;
            };
            let rel = match rel_of(root, &destino) {
                Some(r) => r,
                None => continue,
            };
            // Qué nombres sembrar: el importado tal cual; `default` y `*`
            // se abren con lo que el destino declara exportar.
            let mut nombres: Vec<String> = Vec::new();
            if nombrado == "*" || nombrado == "default" {
                if let Some(fdest) = facts.get(&rel) {
                    if nombrado == "*" {
                        nombres.extend(fdest.named_exports.iter().cloned());
                    }
                    nombres.extend(fdest.default_exports.iter().cloned());
                }
            } else {
                nombres.push(nombrado);
            }
            for nombre in nombres {
                for s in vgraph.symbols.iter().filter(|s| s.file == rel && s.name == nombre) {
                    if vistos.insert(s.id.clone()) {
                        out.entry(link.file.clone()).or_default().push(s.id.clone());
                    }
                }
            }
        }
        if let Some(ids) = out.get_mut(&link.file) {
            ids.sort();
        }
    }
    out
}

/// Entrada resuelta: ruta URL, directorio `app` y archivo hoja.
struct Entrada {
    route: String,
    app_dir: PathBuf,
    hoja: PathBuf,
}

/// Resuelve la entrada (ruta Next o archivo `page`/`route`) a su directorio
/// `app` y su archivo hoja.
fn resolve_entrada(root: &Path, input: &str) -> Result<Entrada, String> {
    let limpio = input.trim().trim_end_matches('/').to_owned();
    let limpio = if limpio.is_empty() { "/".to_owned() } else { limpio };
    // ¿Archivo? Relativo al root, con o sin `/` inicial, o absoluto.
    let mut candidatos: Vec<PathBuf> = Vec::new();
    let crudo = Path::new(input.trim()).to_path_buf();
    if crudo.is_absolute() {
        candidatos.push(crudo);
    } else {
        candidatos.push(root.join(input.trim()));
        candidatos.push(root.join(input.trim().trim_start_matches('/')));
    }
    for cand in &candidatos {
        if cand.is_file() {
            let nombre = cand
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let base = nombre.rsplit('.').nth(1).unwrap_or("");
            let es_hoja = (base == "page" || base == "route")
                && cand
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| CODE_EXTS.contains(&e.to_lowercase().as_str()));
            if !es_hoja {
                return Err(format!(
                    "no es una hoja page/route: {} (dame una ruta Next como /portal/planta/[id] o un archivo page.tsx/route.ts)",
                    cand.display()
                ));
            }
            // Directorio `app` ancestro más cercano.
            let mut app: Option<PathBuf> = None;
            let mut cur = cand.parent().map(|p| p.to_path_buf());
            while let Some(d) = cur {
                if d.file_name().map(|n| n == "app").unwrap_or(false) {
                    app = Some(d);
                    break;
                }
                if d == root {
                    break;
                }
                cur = d.parent().map(|p| p.to_path_buf());
            }
            let Some(app_dir) = app else {
                return Err(format!(
                    "el archivo no está bajo ningún directorio app/: {}",
                    cand.display()
                ));
            };
            let hoja_dir = cand.parent().unwrap_or(&app_dir).to_path_buf();
            let seg = rel_of(&app_dir, &hoja_dir).unwrap_or_default();
            let route = if seg.is_empty() {
                "/".to_owned()
            } else {
                format!("/{seg}")
            };
            return Ok(Entrada {
                route,
                app_dir,
                hoja: hoja_dir,
            });
        }
    }
    // Ruta Next.
    if !limpio.starts_with('/') {
        return Err(format!(
            "dame una ruta Next (/portal/planta/[id]) o un archivo page.tsx/route.ts, fue: {input}"
        ));
    }
    let segs: Vec<&str> = limpio.split('/').filter(|s| !s.is_empty()).collect();
    let apps = app_dirs(root);
    if apps.is_empty() {
        return Err("no hay ningún directorio app/ con páginas bajo el root".to_owned());
    }
    let mut opciones: Vec<(PathBuf, PathBuf)> = Vec::new();
    for app in &apps {
        if let Some(hoja) = match_route(app, &segs) {
            let tiene_hoja = PAGE_NAMES
                .iter()
                .chain(ROUTE_NAMES.iter())
                .any(|n| hoja.join(n).is_file());
            if tiene_hoja {
                opciones.push((app.clone(), hoja));
            }
        }
    }
    if opciones.is_empty() {
        let apps_txt = apps
            .iter()
            .filter_map(|a| rel_of(root, a))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "la ruta {limpio} no resuelve a ninguna página (app/: {apps_txt})"
        ));
    }
    opciones.sort();
    let (app_dir, hoja) = opciones.remove(0);
    Ok(Entrada {
        route: limpio,
        app_dir,
        hoja,
    })
}

/// Arma la cadena de navegación: proxy/middleware + layouts + hoja.
fn build_chain(root: &Path, entrada: &Entrada) -> (Vec<lat::ChainLink>, Vec<String>) {
    let mut avisos: Vec<String> = Vec::new();
    let mut links: Vec<lat::ChainLink> = Vec::new();

    // proxy/middleware: el más cercano manda (proxy antes que middleware).
    let mut padres: Vec<PathBuf> = Vec::new();
    if let Some(p) = entrada.app_dir.parent() {
        padres.push(p.to_path_buf());
        if let Some(g) = p.parent() {
            if g.starts_with(root) || g == root {
                padres.push(g.to_path_buf());
            }
        }
    }
    let mut borde: Option<(PathBuf, lat::LinkKind)> = None;
    let mut otros: Vec<String> = Vec::new();
    for dir in &padres {
        // En cada directorio el proxy manda sobre el middleware.
        let mut uno: Option<(PathBuf, lat::LinkKind)> = None;
        for stem in ROOT_NAMES {
            for ext in CODE_EXTS {
                let cand = dir.join(format!("{stem}.{ext}"));
                if cand.is_file() {
                    uno = Some((
                        cand,
                        if *stem == "proxy" {
                            lat::LinkKind::Proxy
                        } else {
                            lat::LinkKind::Middleware
                        },
                    ));
                    break;
                }
            }
            if uno.is_some() {
                break;
            }
        }
        if let Some((cand, kind)) = uno {
            if borde.is_none() {
                borde = Some((cand, kind));
            } else if let Some(rel) = rel_of(root, &cand) {
                otros.push(rel);
            }
        }
        // Sin `break`: los más lejanos se anotan como `otros`.
    }
    if let Some((ruta, kind)) = borde {
        let rel = rel_of(root, &ruta).unwrap_or_default();
        let mut link = lat::ChainLink::with_kind(&rel, kind, "(borde)", false);
        let texto = std::fs::read_to_string(&ruta).unwrap_or_default();
        match extract_matcher(&texto) {
            Some(patrones) => {
                // Tri-estado por patrón (A): cubre, no cubre o no se pudo
                // decidir. Basta un patrón que cubra para incluir; si
                // ninguno cubre pero alguno es indecidible, se incluye con
                // aviso en vez de afirmar que no cubre.
                let mut cubre = false;
                let mut indecidible = false;
                for p in &patrones {
                    match lat::matcher_covers_opt(p, &entrada.route) {
                        Some(true) => cubre = true,
                        None => indecidible = true,
                        Some(false) => {}
                    }
                }
                link.matcher = Some(patrones.clone());
                if cubre || indecidible {
                    if indecidible && !cubre {
                        avisos.push(format!(
                            "el matcher de {rel} no pude decidir si cubre {} ({}): se incluye",
                            entrada.route,
                            patrones.join(", ")
                        ));
                    }
                    links.push(link);
                } else {
                    avisos.push(format!(
                        "el matcher de {rel} no cubre {} ({}): se excluye del cómputo",
                        entrada.route,
                        patrones.join(", ")
                    ));
                }
            }
            None => {
                link.nota = Some(
                    "matcher no declarado o ilegible: no se puede decidir si la cubre; se incluye"
                        .to_owned(),
                );
                links.push(link);
            }
        }
        for o in otros {
            avisos.push(format!("hay otro borde en {o}: se usa el más cercano ({rel})"));
        }
    }

    // Layouts de la raíz a la hoja + hoja.
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut cur = entrada.app_dir.clone();
    dirs.push(cur.clone());
    while cur != entrada.hoja {
        let mut avanzo = false;
        // La hoja es descendiente directa o vía grupos/paralelas: se
        // reconstruye bajando con match de a un segmento conocido. Como ya
        // resolvimos, basta caminar por prefijo de ruta.
        let resto = rel_of(&cur, &entrada.hoja).unwrap_or_default();
        let primero = resto.split('/').next().unwrap_or("");
        if primero.is_empty() {
            break;
        }
        let sig = cur.join(primero);
        if sig.is_dir() {
            cur = sig;
            dirs.push(cur.clone());
            avanzo = true;
        }
        if !avanzo {
            break;
        }
    }
    // Si la hoja quedó fuera (grupos intermedios), se completa por prefijo.
    if *dirs.last().unwrap_or(&entrada.app_dir) != entrada.hoja {
        // Camino por componentes del rel hoja-app, sean o no exactos.
        dirs.clear();
        dirs.push(entrada.app_dir.clone());
        let resto = rel_of(&entrada.app_dir, &entrada.hoja).unwrap_or_default();
        let mut acc = entrada.app_dir.clone();
        for parte in resto.split('/').filter(|s| !s.is_empty()) {
            acc = acc.join(parte);
            dirs.push(acc.clone());
        }
    }
    for dir in &dirs {
        let rel = rel_of(root, dir).unwrap_or_default();
        let app_pref = rel_of(root, &entrada.app_dir).unwrap_or_default();
        let segmento = rel
            .strip_prefix(app_pref.as_str())
            .map(|s| s.trim_start_matches('/').to_owned())
            .unwrap_or_default();
        if let Some(layout) = first_existing(dir, LAYOUT_NAMES) {
            let lrel = rel_of(root, &layout).unwrap_or_default();
            let mut link = lat::ChainLink::with_kind(&lrel, lat::LinkKind::Layout, &segmento, false);
            link.has_loading = LOADING_NAMES.iter().any(|n| dir.join(n).is_file());
            links.push(link);
        }
    }
    // Hoja: page manda sobre route.
    let hoja_file = first_existing(&entrada.hoja, PAGE_NAMES)
        .map(|p| (p, lat::LinkKind::Page))
        .or_else(|| first_existing(&entrada.hoja, ROUTE_NAMES).map(|p| (p, lat::LinkKind::Route)));
    if let Some((ruta, kind)) = hoja_file {
        let app_pref = rel_of(root, &entrada.app_dir).unwrap_or_default();
        let hoja_rel = rel_of(root, &entrada.hoja).unwrap_or_default();
        let segmento = hoja_rel
            .strip_prefix(app_pref.as_str())
            .map(|s| s.trim_start_matches('/').to_owned())
            .unwrap_or_default();
        let mut link = lat::ChainLink::with_kind(
            &rel_of(root, &ruta).unwrap_or_default(),
            kind,
            &segmento,
            false,
        );
        link.has_loading = LOADING_NAMES.iter().any(|n| entrada.hoja.join(n).is_file());
        links.push(link);
    }
    (links, avisos)
}

/// Convierte los `waits` de los hechos a las referencias que iguala la vista.
fn await_refs(facts: &std::collections::BTreeMap<String, mcview_facts::FileFacts>) -> Vec<lat::AwaitRef> {
    let mut out = Vec::new();
    for (rel, ff) in facts {
        for w in &ff.waits {
            for s in &w.steps {
                out.push(lat::AwaitRef {
                    file: rel.clone(),
                    func: w.name.clone(),
                    func_line: w.line,
                    line: s.line,
                    callee: s.callee.clone(),
                    defines: s.defines.clone(),
                    uses: s.uses.clone(),
                    literals: s.literals.clone(),
                    parallel: s.parallel.clone(),
                });
            }
        }
    }
    out.sort_by(|a: &lat::AwaitRef, b: &lat::AwaitRef| {
        (&a.file, a.line, &a.func).cmp(&(&b.file, b.line, &b.func))
    });
    out
}

/// La tubería completa (CLI y MCP comparten esta función): cadena +
/// cómputo. `root` es el `project.root` absoluto de los hechos.
pub(crate) fn latency_payload(
    root: &Path,
    facts: &std::collections::BTreeMap<String, mcview_facts::FileFacts>,
    sinks_cfg: &[mcview_facts::LatencySink],
    vgraph: &mcview_views::graph::Graph,
    input: &str,
    depth: usize,
) -> Result<lat::LatencyReport, String> {
    let entrada = resolve_entrada(root, input)?;
    let (links, mut avisos) = build_chain(root, &entrada);
    if links.is_empty() {
        return Err(format!(
            "la ruta {} no deja cadena: sin proxy/middleware, layouts ni hoja",
            entrada.route
        ));
    }
    let sinks: Vec<lat::LatencySink> = sinks_cfg
        .iter()
        .map(|s| lat::LatencySink {
            patron: s.patron.clone(),
            clase: s.clase.clone(),
        })
        .collect();
    let awaits = await_refs(facts);
    let mut envueltos: BTreeSet<String> = BTreeSet::new();
    for l in &links {
        if let Some(ff) = facts.get(&l.file) {
            for b in &ff.suspense {
                envueltos.extend(b.children.iter().cloned());
            }
        }
    }
    // Archivos "use client" (C) y semillas por alias `@/` (B).
    let cliente: BTreeSet<String> = facts
        .iter()
        .filter(|(_, ff)| ff.directive == "use client")
        .map(|(rel, _)| rel.clone())
        .collect();
    let extra = semillas_alias(root, facts, &vgraph, &links);
    let mut informe = lat::analyze(&vgraph, &awaits, &sinks, &links, &envueltos, depth, &entrada.route, &extra, &cliente);
    if sinks.is_empty() {
        avisos.push(
            "sin [latency] en el .toml: no hay costuras declaradas que igualar (las secciones salen vacías)"
                .to_owned(),
        );
    }
    informe.avisos = avisos;
    Ok(informe)
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let input = args.latency.clone().unwrap_or_default();
    let depth = args.depth.max(0) as usize;
    let root = ctx.facts_cfg.root.clone();
    let sinks = ctx.index.config().latency_sinks.clone();
    let vgraph = ctx.index.views_graph().clone();
    let facts = ctx.index.facts_subset::<LatencyFacts>();
    match latency_payload(&root, &facts, &sinks, &vgraph, &input, depth) {
        Err(e) => {
            eprintln!("mcview: {}", display(&e));
            std::process::exit(1);
        }
        Ok(informe) => {
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(
                        serde_json::to_value(&informe).unwrap()
                    ))
                    .unwrap()
                );
                return;
            }
            print!("{}", lat::report(&informe));
            return;
        }
    }
}
