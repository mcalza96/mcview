//! Mirrored reader for `mcview.toml` — the Rust twin of
//! `extraction/config.py:load`/`discover`.
//!
//! Every field python's `load` consumes on the extraction/resolution path is
//! mirrored here with the same defaults and the same normalisations (name
//! falls back to the config directory's basename, `root` is joined to that
//! directory and normalised, surface scalars become one-element lists,
//! `route_object_suffixes` lands in `route_object_prefixes` exactly as
//! Python names it). Fields python keeps as free-form dicts (`seams`,
//! `services`, `dispatch`, `locks`) stay `toml::Value`: the reader must not
//! reject the real toml because of a shape it does not interpret yet.
//!
//! Deliberately NOT mirrored: `excluded_patterns` regex evaluation. Python
//! compiles the patterns; the approved dependency set for this crate is
//! serde/serde_json/toml, so the patterns are carried as the exact strings
//! from the toml and matching belongs to the crate that proves it needs a
//! regex engine.

use crate::exclude::DirExcludes;
use crate::worktree::canon;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Python's `DEFAULT_IGNORED`, same names.
pub const DEFAULT_IGNORED: &[&str] = &[
    "__pycache__",
    ".venv",
    "venv",
    "node_modules",
    ".git",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    "build",
    "dist",
    ".mcview",
    ".codegraph",
    ".next",
    ".turbo",
    ".vercel",
    "out",
    "coverage",
    ".svelte-kit",
];

/// True if `dir` is its own git tree: it holds a `.git` entry, file
/// (linked worktree or submodule) or directory (nested repo). The file
/// walk prunes such a subdirectory for every language; the project root
/// itself is never checked, so a root with `.git` indexes as always.
/// General git rule: that folder is another tree, not part of this one.
pub fn is_git_tree(dir: &Path) -> bool {
    dir.join(".git").symlink_metadata().is_ok()
}

/// T-SEG-05, la única regla para un archivo fuente alcanzado por un
/// enlace: se lee solo si su destino real queda dentro de la raíz del
/// proyecto. `es_enlace` lo dice quien camina (`file_type` o el
/// `symlink_metadata` que ya pagó por la huella), así un archivo común
/// no paga ni un stat ni un `canonicalize` extra, y `root_canon` se
/// calcula una vez por caminata. Sin raíz real o sin destino real
/// (enlace roto) no hay prueba de estar dentro: no vale.
pub fn enlace_archivo_dentro(root_canon: Option<&Path>, path: &Path, es_enlace: bool) -> bool {
    if !es_enlace {
        return true;
    }
    let (Some(root), Some(real)) = (root_canon, canon(path)) else {
        return false;
    };
    real.starts_with(root)
}

/// T-SEG-05: el aviso que cuenta los archivos omitidos por la regla de
/// arriba, una línea por caminata que omitió alguno.
pub fn avisar_enlaces_omitidos(omitidos: usize) {
    if omitidos > 0 {
        eprintln!(
            "warning: {omitidos} source file(s) omitted: symbolic link target missing or outside the project root"
        );
    }
}

/// T-SEG-04: whether this process met a symbolic link inside `.mcview`.
/// The rule only records it here; whoever presents to the user (the CLI)
/// prints the one-line warning. The hook never does.
static STATE_LINK_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Takes (and clears) the «a link inside `.mcview` was not followed» flag.
pub fn take_state_link_seen() -> bool {
    STATE_LINK_SEEN.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// T-SEG-04, la única regla de estado: una ruta bajo `.mcview/` es
/// válida solo si ningún componente, desde `.mcview` hasta el último
/// (archivo incluido), es un enlace simbólico. En Windows `is_symlink`
/// cubre también el punto de unión y no confunde una carpeta de
/// OneDrive. Un componente que todavía no existe no invalida: lo creará `create_dir_all` como carpeta real. Fuera de `.mcview/`
/// la regla no mira (un proyecto alcanzado por un enlace funciona
/// igual). Al fallar, deja el aviso registrado para la CLI.
pub fn state_path_ok(path: &Path) -> bool {
    let Some(mcview) = path
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == ".mcview"))
    else {
        return true;
    };
    let Ok(rel) = path.strip_prefix(mcview) else {
        return true;
    };
    let mut actual = mcview.to_path_buf();
    let mut prefijos = vec![actual.clone()];
    for c in rel.components() {
        actual.push(c.as_os_str());
        prefijos.push(actual.clone());
    }
    for p in &prefijos {
        if let Ok(m) = std::fs::symlink_metadata(p) {
            if m.file_type().is_symlink() {
                STATE_LINK_SEEN.store(true, std::sync::atomic::Ordering::Relaxed);
                return false;
            }
        }
    }
    true
}

/// Crea una carpeta de estado bajo `.mcview/`, dejando en `.mcview/` un
/// `.gitignore` con `*` si no lo hay: git ignora el estado local sin que
/// se toque el `.gitignore` del usuario (T-ONB-03). `.mcview` se poda al
/// caminar el árbol, así que ese archivo no entra en ninguna huella.
///
/// T-RUST-19ER: si la raíz del proyecto (el padre de `.mcview`) ya no
/// existe, no crea nada y devuelve `NotFound`. Un proyecto borrado con
/// el índice abierto no debe resucitar como carpeta fantasma con
/// `.mcview/...` adentro cuando algo guarda al cerrar. Si la raíz
/// existe y falta `.mcview`, se crea como siempre. Esta es la única
/// regla: todo el que escribe bajo `.mcview` pasa por aquí.
///
/// T-SEG-04: si algún componente desde `.mcview` hasta `dir` es un
/// enlace, no crea nada y devuelve error: el llamador trabaja sin
/// caché, sin escribir ni borrar nada.
pub fn create_state_dir(dir: &Path) -> std::io::Result<()> {
    let mcview = dir
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == ".mcview"));
    if let Some(root) = mcview.and_then(|m| m.parent()) {
        // Una raíz vacía es un `.mcview` relativo: su padre es el cwd,
        // que existe por definición del proceso.
        if !root.as_os_str().is_empty() && !root.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("la raíz del proyecto ya no existe: {}", root.display()),
            ));
        }
    }
    if !state_path_ok(dir) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "a symbolic link inside .mcview is not followed: {}",
                dir.display()
            ),
        ));
    }
    std::fs::create_dir_all(dir)?;
    if let Some(mcview) = mcview {
        let path = mcview.join(".gitignore");
        // Sin él todavía: `create_new` nunca pisa el que ya esté.
        if state_path_ok(&path) {
            if let Ok(mut f) = std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
                use std::io::Write;
                let _ = f.write_all(b"*\n");
            }
        }
    }
    Ok(())
}

/// One declared primitive (T-RUST-17B, etapa 1 de D-19): the canonical
/// implementation plus the raw markers reimplementations use. A marker is
/// either a call path (`nix::sys::signal::kill`) or a call path with its
/// required string literal (`Command::new("kill")`); a lone quoted string
/// (`"kill"`) matches the literal alone. The exact `[primitives.<nombre>]`
/// shape the ticket fixes: `canonical` a qualified `modulo::funcion`, `raw`
/// a list of markers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrimitiveDecl {
    pub canonical: String,
    pub raw: Vec<String>,
}

/// One network seam (T-RUST-19I, vista latency 2/3, M-468): a call that
/// leaves the process, declared as
/// ```toml
/// [latency]
/// sinks = [ { patron = "fetch", clase = "http" } ]
/// ```
/// `--init` derives the defaults from the `package.json` dependencies; the
/// user edits them freely and `--init --force` keeps the hand-edited table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LatencySink {
    pub patron: String,
    pub clase: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub name: String,
    /// Absolute, lexically normalised (project root of `project.root`).
    pub root: PathBuf,
    /// Carpeta del `mcview.toml` del que salió esta config (T-RUST-19FH),
    /// absoluta y normalizada; `None` en configs armadas a mano o sin
    /// toml (raíz implícita). La búsqueda de configuración TS
    /// (`tsconfig.json`/`jsconfig.json`/`package.json`) puede subir desde
    /// `root` hasta aquí —nunca más allá—; sin toml no sube nada.
    pub config_dir: Option<PathBuf>,
    /// `"python"` (default) | `"typescript"`.
    pub language: String,
    pub root_decorators: BTreeSet<String>,
    pub route_methods: BTreeSet<String>,
    pub route_objects: BTreeSet<String>,
    /// From toml key `route_object_suffixes` (python keeps this name there
    /// and the `*_prefixes` name in the dataclass; both are mirrored).
    pub route_object_prefixes: Vec<String>,
    /// Nombres de funciones de nivel de módulo que un anfitrión externo
    /// carga por nombre (puntos de entrada de plugin, T-RUST-19AR):
    /// `[roots] plugin_entrypoints = ["PLUGIN_ENTRY"]`. El proyecto los
    /// declara; el código nunca adivina por lista fija de nombres.
    pub plugin_entrypoints: BTreeSet<String>,
    pub root_dirs: Vec<String>,
    pub product_dirs: Vec<String>,
    /// `[roots] go_packages = [".", "doc"]` (T-ONB-01): carpetas de
    /// paquete Go de una biblioteca (módulo sin ningún `main`) cuyos
    /// nombres exportados son la API pública y cuentan como producto.
    /// Cada entrada es UNA carpeta de paquete, sin recursión: un archivo
    /// cuenta solo si vive directamente en la carpeta declarada. Lo que
    /// está bajo `internal/` nunca es API, aunque se declare.
    pub go_packages: Vec<String>,
    /// Código externo (vendorizado, T-RUST-19AS): carpetas `vendor/`,
    /// `vendored/`, `third_party/`/`third-party/` con señal de origen
    /// ajeno, declaradas por `--init` como `external = [...]` arriba.
    /// Se SIGUE leyendo para resolver llamadas (lo que el proyecto llama
    /// de ahí cuenta como uso), pero no produce hallazgos: ni
    /// `DEAD_CANDIDATE`, ni homónimos, ni copias entre tipos. Borrar una
    /// entrada a mano vuelve a contar esa carpeta como código propio.
    pub external_dirs: Vec<String>,
    /// Regex pattern strings, verbatim (see module note).
    pub excluded_patterns: Vec<String>,
    /// `[exclude].dirs` + los defaults del proyecto. Las formas (nombre,
    /// nombre con barra final, ruta) y su una sola regla viven en
    /// [`crate::exclude`]; usa [`Config::dir_excludes`] para podar.
    pub ignored_dirs: BTreeSet<String>,
    /// Lo que `[exclude].dirs` declara, tal cual (T-RUST-19FP): una
    /// entrada declarada poda siempre, aunque git siga la carpeta; sin
    /// esta distinción, declarar `build` se fundiría con la fija
    /// condicional del mismo nombre.
    pub declared_exclude_dirs: Vec<String>,
    pub areas: BTreeMap<String, Vec<String>>,
    pub modules: BTreeMap<String, Vec<String>>,
    pub crosscutting_modules: Vec<String>,
    pub exclude_duplicates: Vec<String>,
    pub seams: toml::Value,
    pub services: toml::Value,
    pub observability: Vec<String>,
    pub transport: Vec<String>,
    pub locks: Vec<toml::Value>,
    /// `[generated]` (T-RUST-18U): directorios y archivos que entran al
    /// área `generated` aunque no traigan marca. Se SUMAN a los defectos
    /// (`generated::DEFAULT_GENERATED_DIRS` / `DEFAULT_GENERATED_FILES`):
    /// declarar la sección nunca achica la detección.
    /// ```toml
    /// [generated]
    /// dirs = ["app/codegen/"]   # además de .react-router/, .next/, ...
    /// files = ["*.g.ts"]        # además de *.gen.ts, routeTree.gen.ts
    /// ```
    pub generated_dirs: Vec<String>,
    pub generated_files: Vec<String>,
    pub surfaces: BTreeMap<String, Vec<String>>,
    pub dispatch: toml::Value,
    pub min_statements: i64,
    pub min_statements_block: i64,
    pub jaccard_threshold: f64,
    /// `[primitives.<nombre>]`: declared primitives (T-RUST-17B).
    pub primitives: BTreeMap<String, PrimitiveDecl>,
    /// `[latency] sinks`: declared network seams (T-RUST-19I, M-468).
    /// Entries without string `patron`+`clase` read as undeclared, never
    /// as an error (same leniency as every other section: `load` only
    /// fails on unreadable/invalid toml).
    pub latency_sinks: Vec<LatencySink>,
}

impl Default for Config {
    // Cerco de tests (retorno T-RUST-19I): los literales `Config { ... }`
    // cierran con `..Default::default()` para que el próximo campo nuevo
    // no vuelva a romperlos. La vía productiva sigue siendo `Config::load`.
    fn default() -> Self {
        Config {
            name: String::new(),
            root: PathBuf::new(),
            config_dir: None,
            language: String::new(),
            root_decorators: BTreeSet::new(),
            route_methods: BTreeSet::new(),
            route_objects: BTreeSet::new(),
            route_object_prefixes: Vec::new(),
            plugin_entrypoints: BTreeSet::new(),
            root_dirs: Vec::new(),
            product_dirs: Vec::new(),
            go_packages: Vec::new(),
            external_dirs: Vec::new(),
            excluded_patterns: Vec::new(),
            ignored_dirs: BTreeSet::new(),
            declared_exclude_dirs: Vec::new(),
            areas: BTreeMap::new(),
            modules: BTreeMap::new(),
            crosscutting_modules: Vec::new(),
            exclude_duplicates: Vec::new(),
            seams: toml::Value::Table(toml::map::Map::new()),
            services: toml::Value::Table(toml::map::Map::new()),
            observability: Vec::new(),
            transport: Vec::new(),
            locks: Vec::new(),
            generated_dirs: Vec::new(),
            generated_files: Vec::new(),
            surfaces: BTreeMap::new(),
            dispatch: toml::Value::Table(toml::map::Map::new()),
            min_statements: 0,
            min_statements_block: 0,
            jaccard_threshold: 0.0,
            primitives: BTreeMap::new(),
            latency_sinks: Vec::new(),
        }
    }
}

fn strings(value: Option<&toml::Value>) -> Vec<String> {
    match value {
        Some(toml::Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        // Python's surfaces normalisation accepts a scalar as a one-tuple;
        // the same tolerance is harmless for the other list fields.
        Some(toml::Value::String(single)) => vec![single.clone()],
        _ => Vec::new(),
    }
}

fn string_set(value: Option<&toml::Value>) -> BTreeSet<String> {
    strings(value).into_iter().collect()
}

fn string_map(value: Option<&toml::Value>) -> BTreeMap<String, Vec<String>> {
    match value {
        Some(toml::Value::Table(table)) => table
            .iter()
            .map(|(key, entry)| (key.clone(), strings(Some(entry))))
            .collect(),
        _ => BTreeMap::new(),
    }
}

fn table_or_empty(value: Option<&toml::Value>) -> toml::Value {
    match value {
        Some(toml::Value::Table(_)) => value.cloned().unwrap(),
        _ => toml::Value::Table(toml::map::Map::new()),
    }
}

fn int_or(value: Option<&toml::Value>, fallback: i64) -> i64 {
    match value {
        Some(toml::Value::Integer(i)) => *i,
        Some(toml::Value::Float(f)) => *f as i64,
        _ => fallback,
    }
}

fn float_or(value: Option<&toml::Value>, fallback: f64) -> f64 {
    match value {
        Some(toml::Value::Float(f)) => *f,
        Some(toml::Value::Integer(i)) => *i as f64,
        _ => fallback,
    }
}

/// `[primitives.<nombre>]` → declared primitives (T-RUST-17B): `canonical`
/// a qualified `modulo::funcion`, `raw` one string or a list of markers.
/// Anything else (missing table, non-string entries) reads as undeclared,
/// never as an error.
fn primitives_of(value: Option<&toml::Value>) -> BTreeMap<String, PrimitiveDecl> {
    let mut out = BTreeMap::new();
    let Some(toml::Value::Table(table)) = value else {
        return out;
    };
    for (name, entry) in table {
        let canonical = entry
            .get("canonical")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let raw = strings(entry.get("raw"));
        if canonical.is_empty() && raw.is_empty() {
            continue;
        }
        out.insert(
            name.clone(),
            PrimitiveDecl { canonical, raw },
        );
    }
    out
}

/// `[latency] sinks = [ { patron, clase } ]` (T-RUST-19I, M-468).
/// Anything else (missing table, missing array, non-string entries) reads
/// as undeclared, never as an error. Shared with `--init --force`, which
/// keeps the hand-edited table instead of re-deriving it.
pub fn latency_sinks_of(latency: Option<&toml::Value>) -> Vec<LatencySink> {
    let Some(items) = latency
        .and_then(|l| l.get("sinks"))
        .and_then(toml::Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|s| {
            Some(LatencySink {
                patron: s.get("patron")?.as_str()?.to_owned(),
                clase: s.get("clase")?.as_str()?.to_owned(),
            })
        })
        .collect()
}

/// Lexical `normpath`/`abspath` twin: resolves `.`/`..` without touching fs.
fn normalise(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

/// `path` against the cwd, `.`/`..` resolved without touching fs.
pub fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        normalise(path)
    } else {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        normalise(&cwd.join(path))
    }
}

/// La única regla de «archivo de producto»: fuera del área `test` y no es
/// una raíz declarada fuera de `product_dirs` (tests sueltos, scripts de
/// ejemplo). Recibe las tres respuestas ya calculadas porque hay dos structs
/// de config (el de aquí y el recorte que leen las vistas) y una sola regla.
pub fn archivo_es_producto(area: &str, es_raiz: bool, es_dir_de_producto: bool) -> bool {
    area != "test" && (!es_raiz || es_dir_de_producto)
}

impl Config {
    /// `config.py:load` twin. Errors only on unreadable/invalid toml.
    pub fn load(toml_path: &Path) -> Result<Config, String> {
        Config::load_with_text(toml_path).map(|(cfg, _)| cfg)
    }

    /// [`Config::load`] with the text it was read from, for whoever needs
    /// to identify exactly that config without reading the file again.
    pub fn load_with_text(toml_path: &Path) -> Result<(Config, String), String> {
        let text = std::fs::read_to_string(toml_path)
            .map_err(|e| format!("{}: {e}", toml_path.display()))?;
        let cfg = Config::from_text(toml_path, &text)?;
        Ok((cfg, text))
    }

    fn from_text(toml_path: &Path, text: &str) -> Result<Config, String> {
        let doc: toml::Value =
            toml::from_str(text).map_err(|e| format!("{}: {e}", toml_path.display()))?;

        let base = absolute(toml_path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let project = doc.get("project");
        let roots = doc.get("roots");
        let exclude = doc.get("exclude");
        let duplicates = doc.get("duplicates");
        let consumption = doc.get("consumption");

        let name = project
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| {
                base.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
        let root_raw = project
            .and_then(|p| p.get("root"))
            .and_then(toml::Value::as_str)
            .unwrap_or(".");
        let root = normalise(&base.join(root_raw));
        // T-SEG-01, punto 6: un `mcview.toml` clonado no puede apuntar
        // `root` fuera del repositorio: el índice se lee bajo `root` y su
        // `.mcview/` se escribe ahí, así que un `../` o una ruta absoluta
        // ajena haría leer (y escribir) fuera del árbol clonado. Se compara
        // la ruta real (un enlace del repo que lleva fuera no pasa, y una
        // ruta absoluta que llega al mismo árbol por un enlace sí); si
        // alguna no existe, la escrita.
        // T-SEG-05: sin repositorio git el tope es la carpeta del propio
        // `mcview.toml` (un ZIP descomprimido tampoco puede apuntar
        // `root` a otra carpeta ni escribir su `.mcview/` ahí): `root`
        // tiene que quedar dentro de esa carpeta.
        let (tope, en_git) = match base.ancestors().find(|a| a.join(".git").exists()) {
            Some(git) => (git.to_path_buf(), true),
            None => (base.clone(), false),
        };
        let dentro = match (canon(&root), canon(&tope)) {
            (Some(real), Some(tope_real)) => real.starts_with(tope_real),
            _ => root.starts_with(&tope),
        };
        if !dentro {
            return Err(if en_git {
                format!(
                    "{}: project.root {:?} resolves outside the repository ({})",
                    toml_path.display(),
                    root_raw,
                    tope.display()
                )
            } else {
                format!(
                    "{}: project.root {:?} resolves outside the folder containing mcview.toml ({}); point project.root inside that folder (for example \".\" or a subfolder such as \"src\")",
                    toml_path.display(),
                    root_raw,
                    tope.display()
                )
            });
        }

        let declared_exclude_dirs = strings(exclude.and_then(|e| e.get("dirs")));
        let mut ignored_dirs: BTreeSet<String> =
            DEFAULT_IGNORED.iter().map(|s| s.to_string()).collect();
        ignored_dirs.extend(declared_exclude_dirs.iter().cloned());

        let locks = match doc.get("locks") {
            Some(toml::Value::Array(items)) => items.clone(),
            _ => Vec::new(),
        };

        // T-RUST-18U: la sección suma a los defectos, nunca los reemplaza.
        let generated = doc.get("generated");
        let mut generated_dirs: Vec<String> = super::generated::DEFAULT_GENERATED_DIRS
            .iter()
            .map(|s| s.to_string())
            .collect();
        for d in strings(generated.and_then(|g| g.get("dirs"))) {
            if !generated_dirs.contains(&d) {
                generated_dirs.push(d);
            }
        }
        let mut generated_files: Vec<String> = super::generated::DEFAULT_GENERATED_FILES
            .iter()
            .map(|s| s.to_string())
            .collect();
        for f in strings(generated.and_then(|g| g.get("files"))) {
            if !generated_files.contains(&f) {
                generated_files.push(f);
            }
        }

        Ok(Config {
            name,
            root,
            config_dir: Some(base),
            language: project
                .and_then(|p| p.get("language"))
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| "python".to_owned()),
            root_decorators: string_set(roots.and_then(|r| r.get("decorators"))),
            route_methods: string_set(roots.and_then(|r| r.get("route_methods"))),
            route_objects: string_set(roots.and_then(|r| r.get("route_objects"))),
            route_object_prefixes: strings(roots.and_then(|r| r.get("route_object_suffixes"))),
            plugin_entrypoints: string_set(roots.and_then(|r| r.get("plugin_entrypoints"))),
            root_dirs: strings(roots.and_then(|r| r.get("dirs"))),
            product_dirs: strings(roots.and_then(|r| r.get("product_dirs"))),
            go_packages: strings(roots.and_then(|r| r.get("go_packages"))),
            // T-RUST-19AS: `external = [...]` vive en `[project]` (donde
            // lo escribe `--init`) o a nivel top-level, nunca bajo otra
            // cabecera (TOML la absorbería en esa tabla). Se aceptan ambas
            // posiciones y se unen.
            external_dirs: {
                let mut v = strings(doc.get("external"));
                v.extend(strings(project.and_then(|p| p.get("external"))));
                v.sort();
                v.dedup();
                v
            },
            excluded_patterns: strings(exclude.and_then(|e| e.get("patterns"))),
            ignored_dirs,
            declared_exclude_dirs,
            areas: string_map(doc.get("areas")),
            modules: string_map(doc.get("modules")),
            crosscutting_modules: strings(doc.get("crosscutting_modules")),
            exclude_duplicates: strings(duplicates.and_then(|d| d.get("exclude"))),
            seams: table_or_empty(doc.get("seams")),
            services: table_or_empty(doc.get("services")),
            observability: strings(consumption.and_then(|c| c.get("observability"))),
            transport: strings(consumption.and_then(|c| c.get("transport"))),
            locks,
            surfaces: string_map(doc.get("surfaces")),
            dispatch: table_or_empty(doc.get("dispatch")),
            min_statements: int_or(duplicates.and_then(|d| d.get("min_statements")), 4),
            min_statements_block: int_or(duplicates.and_then(|d| d.get("min_statements_block")), 3),
            jaccard_threshold: float_or(duplicates.and_then(|d| d.get("jaccard_threshold")), 0.80),
            primitives: primitives_of(doc.get("primitives")),
            latency_sinks: latency_sinks_of(doc.get("latency")),
            generated_dirs,
            generated_files,
        })
    }

    /// Line of work. With no declaration, the 2-level directory (python rule).
    pub fn module_of(&self, rel: &str) -> String {
        let mut best: Option<&str> = None;
        let mut longest: i64 = -1;
        for (name, prefixes) in &self.modules {
            for prefix in prefixes {
                if rel.starts_with(prefix.as_str()) && (prefix.len() as i64) > longest {
                    best = Some(name.as_str());
                    longest = prefix.len() as i64;
                }
            }
        }
        if let Some(name) = best {
            return name.to_owned();
        }
        let parts: Vec<&str> = rel.split('/').collect();
        if parts.len() > 2 {
            parts[..2].join("/")
        } else {
            parts.first().copied().unwrap_or("").to_owned()
        }
    }

    /// `core` | declared area — whatever is not declared is core.
    pub fn area_of(&self, rel: &str) -> &str {
        let mut best = "core";
        let mut longest: i64 = -1;
        for (name, prefixes) in &self.areas {
            for prefix in prefixes {
                if rel.starts_with(prefix.as_str()) && (prefix.len() as i64) > longest {
                    best = name.as_str();
                    longest = prefix.len() as i64;
                }
            }
        }
        best
    }

    pub fn excluded_from_duplicates(&self, rel: &str) -> bool {
        self.exclude_duplicates
            .iter()
            .any(|prefix| rel.starts_with(prefix.as_str()))
    }

    pub fn is_root_dir(&self, rel: &str) -> bool {
        self.root_dirs
            .iter()
            .any(|prefix| rel.starts_with(prefix.as_str()))
    }

    pub fn is_product_dir(&self, rel: &str) -> bool {
        self.product_dirs
            .iter()
            .any(|prefix| rel.starts_with(prefix.as_str()))
    }

    /// T-ONB-01: `true` solo si el archivo vive DIRECTAMENTE en una
    /// carpeta declarada en `[roots] go_packages` (sin recursión: la
    /// carpeta del paquete, no sus subcarpetas). La raíz del módulo se
    /// declara `"."` (o `""`/`"./"`): casa con los archivos sin carpeta.
    pub fn is_go_package_dir(&self, rel: &str) -> bool {
        let dir = rel
            .rsplit_once('/')
            .map(|(d, _)| d)
            .unwrap_or_default();
        self.go_packages.iter().any(|entry| {
            let entry = entry.trim_end_matches('/');
            let entry = entry.strip_prefix("./").unwrap_or(entry);
            let entry = if entry == "." { "" } else { entry };
            entry == dir
        })
    }

    /// T-RUST-19EG: `true` solo si el archivo está declarado en `dirs`
    /// como archivo exacto (`src/main.rs`, sin barra final) y ninguna
    /// entrada de carpeta lo cubre por prefijo. Si una carpeta también
    /// lo cubre, manda la carpeta (todos los símbolos son raíz): las
    /// dos lecturas conviven y la regla vieja es la conservadora.
    pub fn is_exact_root_file(&self, rel: &str) -> bool {
        let mut exacto = false;
        for entry in &self.root_dirs {
            if rel == entry.as_str() && !entry.ends_with('/') {
                exacto = true;
            } else if rel.starts_with(entry.as_str()) {
                return false;
            }
        }
        exacto
    }

    /// `true` si el archivo es de producto ([`archivo_es_producto`]).
    pub fn is_product(&self, rel: &str) -> bool {
        archivo_es_producto(self.area_of(rel), self.is_root_dir(rel), self.is_product_dir(rel))
    }

    /// Las reglas de `[exclude].dirs` para podar un recorrido: los defaults
    /// del proyecto no avisan si faltan, las entradas declaradas sí
    /// (T-RUST-19DT).
    pub fn dir_excludes(&self) -> DirExcludes {
        // Declarada manda sobre la fija del mismo nombre (T-RUST-19FP):
        // `build` declarado en el toml poda siempre, aunque git lo siga.
        // La igualdad es por regla ya interpretada, así `build` y
        // `build/` cuentan como la misma declaración. Las configs
        // armadas a mano (sin `declared_exclude_dirs`) conservan la
        // lectura de siempre: lo que no es un default, declara.
        let declaradas: Vec<crate::exclude::DirRule> = self
            .declared_exclude_dirs
            .iter()
            .map(|d| crate::exclude::DirRule::parse(d))
            .collect();
        let mut out = DirExcludes::new();
        out.set_root(&self.root);
        let named = [&self.root_dirs, &self.product_dirs, &self.external_dirs, &self.generated_dirs];
        for folder in named.into_iter().flatten() {
            out.keep(folder);
        }
        for entry in &self.ignored_dirs {
            let regla = crate::exclude::DirRule::parse(entry);
            if declaradas.contains(&regla) || !DEFAULT_IGNORED.contains(&entry.as_str()) {
                out.declare(entry);
            } else {
                out.builtin(entry);
            }
        }
        out
    }

    /// Carpeta de código externo (T-RUST-19AS): la entrada se declara con
    /// o sin `/` final; casa el prefijo por componente (`vendor/` no casa
    /// con `vendored/`).
    pub fn is_external(&self, rel: &str) -> bool {
        self.external_dirs.iter().any(|d| {
            let p = d.trim_end_matches('/');
            !p.is_empty() && (rel == p || rel.starts_with(&format!("{p}/")))
        })
    }

    /// Why this decorator marks a root, or `None` (python rule, verbatim).
    pub fn root_reason(&self, decorator: &str) -> Option<String> {
        if decorator.is_empty() {
            return None;
        }
        if self.root_decorators.contains(decorator) {
            return Some(decorator.to_owned());
        }
        if let Some((base, method)) = decorator.rsplit_once('.') {
            if self.route_methods.contains(method)
                && (self.route_objects.contains(base)
                    || self
                        .route_object_prefixes
                        .iter()
                        .any(|suffix| base.ends_with(suffix.as_str())))
            {
                return Some("http_route".to_owned());
            }
            if self.route_objects.contains(base) && !self.route_methods.contains(method) {
                return Some("protocol_handler".to_owned());
            }
        }
        None
    }
}

/// `"cli.py:main"` → `("cli.py", "main")`; `"_handle_text"` → `("", "_handle_text")`.
/// Python's `rsplit(":", 1)` rule, including the empty-file case.
pub fn split_surface_target(target: &str) -> (String, String) {
    match target.rsplit_once(':') {
        Some((file, symbol)) if !file.is_empty() => (file.to_owned(), symbol.to_owned()),
        _ => (String::new(), target.to_owned()),
    }
}

/// Finds the config by walking up from `src` (or the cwd): `mcview.toml`, or
/// `mcview.<name>.toml` when a name is given. Python's `discover` twin.
pub fn discover(name: Option<&str>, src: Option<&Path>) -> Option<PathBuf> {
    let file = match name {
        Some(name) => format!("mcview.{name}.toml"),
        None => "mcview.toml".to_owned(),
    };
    let start = match src {
        Some(src) => absolute(src),
        None => absolute(Path::new(".")),
    };
    let mut current: Option<&Path> = Some(start.as_path());
    while let Some(dir) = current {
        let candidate = dir.join(&file);
        if candidate.exists() {
            return Some(candidate);
        }
        current = dir.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raiz_temp(tag: &str) -> crate::tmp_test::Dir {
        let dir = crate::tmp_test::fixture(tag);
        dir
    }

    #[test]
    fn create_state_dir_no_resucita_una_raiz_borrada() {
        // T-RUST-19ER: la raíz ya no existe ⇒ no se crea ninguna carpeta.
        let root = raiz_temp("borrada");
        let dir = root.join(".mcview").join("cache");
        std::fs::remove_dir_all(&root).expect("borrar la raíz");
        let err = create_state_dir(&dir);
        assert!(
            err.is_err(),
            "sin raíz no hay estado que crear: {err:?}"
        );
        assert!(!root.exists(), "la raíz borrada no resucita: {}", root.display());
    }

    /// T-SEG-04: un enlace en cualquier componente desde `.mcview`
    /// hasta el último invalida la ruta; sin enlace (o sin `.mcview`,
    /// como un proyecto alcanzado por un enlace) es válida.
    #[test]
    fn state_path_ok_rechaza_enlaces_desde_mcview_hacia_adentro() {
        let root = raiz_temp("seg04");
        let fuera = raiz_temp("seg04-fuera");
        std::fs::write(fuera.join("x.txt"), "externo").expect("externo");
        #[cfg(unix)]
        let enlace = |target: &Path, link: &Path| std::os::unix::fs::symlink(target, link);
        #[cfg(windows)]
        let enlace = |target: &Path, link: &Path| {
            if target.is_dir() {
                std::os::windows::fs::symlink_dir(target, link)
            } else {
                std::os::windows::fs::symlink_file(target, link)
            }
        };
        #[cfg(not(any(unix, windows)))]
        let enlace = |_target: &Path, _link: &Path| {
            Err::<(), _>(std::io::ErrorKind::Unsupported.into())
        };
        // `.mcview` mismo enlace.
        match enlace(&fuera, &root.join(".mcview")) {
            Ok(()) => {}
            Err(e) => {
                eprintln!("skipped: cannot create a symbolic link on this system ({e})");
                return;
            }
        }
        assert!(!state_path_ok(&root.join(".mcview")));
        assert!(!state_path_ok(&root.join(".mcview/cache")));
        assert!(create_state_dir(&root.join(".mcview/cache")).is_err());
        assert_eq!(
            std::fs::read_to_string(fuera.join("x.txt")).expect("externo"),
            "externo"
        );
        assert!(!fuera.join("cache").exists(), "no creó nada al otro lado");
        // Archivo final enlace, con `.mcview` real.
        let _ = std::fs::remove_file(root.join(".mcview"));
        std::fs::create_dir_all(root.join(".mcview/cache")).expect("carpetas");
        match enlace(&fuera.join("x.txt"), &root.join(".mcview/cache/pack.frm")) {
            Ok(()) => assert!(!state_path_ok(&root.join(".mcview/cache/pack.frm"))),
            Err(e) => eprintln!("skipped file link ({e})"),
        }
        // Sin `.mcview` en la ruta, la regla no mira.
        assert!(state_path_ok(&fuera.join("x.txt")));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&fuera);
    }

    /// T-SEG-05: sin `.git`, `project.root` fuera de la carpeta del toml
    /// (relativo con `../` o absoluto) no carga, y el error dice qué
    /// cambiar; dentro de esa carpeta (`.` o una subcarpeta) sí.
    #[test]
    fn load_root_sin_git_fuera_de_la_carpeta_se_rechaza() {
        let base = raiz_temp("seg05-root");
        let proyecto = base.join("proyecto");
        let fuera = base.join("outside");
        std::fs::create_dir_all(proyecto.join("src")).expect("src");
        std::fs::create_dir_all(&fuera).expect("outside");
        let toml = proyecto.join("mcview.toml");
        let escribe = |root: &str| {
            std::fs::write(
                &toml,
                format!("[project]\nname = \"seg05\"\nroot = \"{root}\"\nlanguage = \"python\"\n"),
            )
            .expect("toml");
        };
        for root in ["../outside", &fuera.to_string_lossy().replace('\\', "/")] {
            escribe(root);
            let err = Config::load(&toml).expect_err("root fuera de la carpeta del toml");
            assert!(
                err.contains("outside the folder containing mcview.toml"),
                "el error lo dice: {err}"
            );
            assert!(
                err.contains("point project.root inside that folder"),
                "el error dice qué cambiar: {err}"
            );
        }
        for root in [".", "src"] {
            escribe(root);
            let cfg = Config::load(&toml).expect("root dentro de la carpeta del toml");
            assert!(cfg.root.starts_with(&proyecto), "root dentro: {:?}", cfg.root);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn create_state_dir_crea_mcview_cuando_la_raiz_existe() {
        // T-RUST-19ER: raíz presente sin `.mcview` ⇒ se crea como siempre,
        // con su `.gitignore` de estado.
        let root = raiz_temp("presente");
        let dir = root.join(".mcview").join("cache");
        create_state_dir(&dir).expect("crear estado");
        assert!(dir.is_dir(), "la carpeta de estado existe");
        let gitignore = root.join(".mcview").join(".gitignore");
        assert_eq!(
            std::fs::read_to_string(&gitignore).expect(".gitignore de estado"),
            "*\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
