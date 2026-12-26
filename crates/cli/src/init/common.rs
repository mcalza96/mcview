use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use mcview_facts::DEFAULT_IGNORED;
use mcview_views::signals::{es_archivo_de_test, DIRS_TEST};




pub(crate) const NOT_A_ROOT: &[&str] = &[
    "property",
    "staticmethod",
    "classmethod",
    "abstractmethod",
    "cached_property",
    "dataclass",
    "wraps",
    "lru_cache",
    "cache",
    "override",
    "overload",
    "contextmanager",
    "asynccontextmanager",
    "singledispatch",
    "total_ordering",
    "final",
    "runtime_checkable",
    "fixture",
    "pytest.fixture",
    "parametrize",
    "pytest.mark.parametrize",
];

pub(crate) const HTTP_METHODS: &[&str] = &[
    "get",
    "post",
    "put",
    "patch",
    "delete",
    "head",
    "options",
    "trace",
    "route",
    "api_route",
    "websocket",
    "add_api_route",
];

/// Directorios de ejemplos (T-RUST-19Y): `examples/` y sus alias
/// `example/` y `samples/`, a cualquier profundidad. Ya no van en
/// `AUX_DIRS`: cada archivo ejecutable bajo ellos es raíz, en un área
/// propia `examples` que no cuenta como producto.
pub(crate) const EXAMPLE_DIRS: &[&str] = &["examples", "example", "samples"];

pub(crate) const AUX_DIRS: &[&str] = &[
    "scripts",
    "tools",
    "bench",
    "benchmarks",
    "eval",
    "evals",
];

pub(crate) const SRC_DIRS: &[&str] = &["src", "app", "lib", "source"];

#[derive(Debug, Default)]
pub struct Findings {
    pub language: String,
    pub n_py: usize,
    pub n_ts: usize,
    pub n_rs: usize,
    pub n_go: usize,
    /// Ruta del módulo del `go.mod` raíz (`""` sin `go.mod`, T-RUST-19AL).
    pub go_module: String,
    /// Archivos Go `package main` con `func main()` (T-ONB-01): no de
    /// test, no generados, no bajo carpetas de ejemplo. Van a `dirs` y a
    /// `product_dirs` como los bins de Rust, con su procedencia al lado:
    /// Go ejecuta ese `main` sin que nadie lo llame.
    pub go_bins: Vec<(String, String)>,
    /// Carpetas de paquete de una biblioteca Go (T-ONB-01): módulo sin
    /// ningún `main`. Cada entrada es una carpeta (sin recursión) cuyos
    /// nombres exportados son la API; se escribe como la clave nueva
    /// `[roots] go_packages`, nunca en `dirs`. Bajo `internal/` no entra.
    pub go_packages: Vec<(String, String)>,
    /// (name, uses, nfiles, example)
    pub decorators: Vec<(String, usize, usize, String)>,
    pub maybe_decorators: Vec<(String, usize, usize, String)>,
    pub route_methods: Vec<String>,
    pub route_objects: Vec<String>,
    pub maybe_route_objects: Vec<(String, usize)>,
    pub entrypoints: Vec<(String, String)>,
    /// Candidatas a punto de carga de plugin (T-RUST-19AR): `(archivo:func,
    /// motivo)` de cada fábrica de nivel de módulo que devuelve una instancia
    /// de una clase con base punteada. Sugerencia comentada en el toml,
    /// nunca raíz automática: lo que el anfitrión carga lo declara el dueño.
    pub plugin_candidates: Vec<(String, String)>,
    /// Puntos de carga ya declarados a mano (`[roots] plugin_entrypoints`
    /// en un toml previo): `--init --force` los conserva.
    pub plugin_entrypoints: Vec<String>,
    pub test_dirs: Vec<String>,
    /// Archivos de test fuera de un directorio de test (T-RUST-19Y):
    /// `test_*.py`, `*_test.py`, `conftest.py`, `*.test.ts`, `*.spec.ts`
    /// a cualquier profundidad. Van a `dirs` y al área `test` como los
    /// directorios, pero el toml los nombra uno por uno: un patrón `**`
    /// no casa con el `startswith` de `area_of`.
    pub test_files: Vec<String>,
    /// Directorios de ejemplos (T-RUST-19Y): van a `dirs` y al área
    /// `examples`, nunca a `product_dirs`.
    pub example_dirs: Vec<String>,
    pub aux_dirs: Vec<String>,
    pub scratch_dirs: Vec<String>,
    pub src_root: String,
    pub notes: Vec<String>,
    pub door_candidates: Option<Vec<(String, usize)>>,
    pub convention_roots: Option<Vec<String>>,
    pub rust_crates: Vec<String>,
    pub rust_bins: Vec<(String, String)>,
    pub rust_libs: Vec<(String, String)>,
    pub rust_extra_dirs: Vec<(String, String)>,
    /// Directorios que el framework JS carga por convención (M-466): el
    /// `--init` contaba `page.tsx`/`route.ts` como «loaded by framework
    /// CONVENTION» pero no los declaraba, y en openship quedaban 238 DEAD en
    /// `apps/dashboard/src/app` y `apps/web/src/app`. Para cada paquete con el
    /// framework en dependencias se agrega su directorio si existe: Next
    /// `app/` (`src/app/`) y `pages/` (`src/pages/`), react-router
    /// `app/routes`, astro `src/pages`, sveltekit `src/routes`. Van a `dirs` y
    /// a `product_dirs`: sin ellos, las páginas quedan DEAD.
    pub convention_dirs: Vec<(String, String)>,
    /// Archivos de código generado detectados (T-RUST-18K + rutas
    /// conocidas T-RUST-18U): cabecera `@generated`/`DO NOT EDIT`/`Code
    /// generated`, `linguist-generated` en `.gitattributes` o ruta
    /// conocida (`.react-router/`…, `*.gen.ts`, `routeTree.gen.ts`).
    /// `--init` solo lo informa: no se escribe en el
    /// toml y el índice los conserva (área `generated`, M-417 opción B).
    pub generated: Vec<String>,
    /// Costuras de red por defecto (T-RUST-19I, vista latency 2/3, M-468):
    /// `(patron, clase)` para `[latency] sinks`, derivadas de las
    /// dependencias del `package.json` (raíz + paquetes del workspace).
    /// Vacío cuando no hay `package.json` en la raíz: nada de donde derivar.
    pub latency_sinks: Vec<(String, String)>,
    /// Paquete JS anidado que ES el proyecto (T-RUST-19AB): cuando la raíz
    /// donde se corre `--init` no agrega paquetes y todo el código vive bajo
    /// un único subpaquete con framework, los pases por paquete lo incluyen
    /// para que sus convenciones y entradas no queden invisibles.
    pub js_extra_pkg: Option<String>,
    /// Código externo (vendorizado, T-RUST-19AS): `(directorio, porqué)`,
    /// con `/` final. Se sigue leyendo para resolver llamadas, pero no da
    /// raíces ni hallazgos; `render` lo escribe como `external = [...]`
    /// para que el usuario pueda quitar entradas a mano.
    pub external: Vec<(String, String)>,
}

impl Findings {
    /// Ruta del proyecto → ruta relativa a `[project] root`, que es como el
    /// lector del toml compara todas las suyas. Lo de fuera queda igual.
    pub(crate) fn in_config(&self, rel: &str) -> String {
        if self.src_root == "." {
            return rel.to_string();
        }
        let base = self.src_root.trim_end_matches('/');
        rel.strip_prefix(base)
            .and_then(|r| r.strip_prefix('/'))
            .unwrap_or(rel)
            .to_string()
    }
}

/// Una definición, compartida por el fallback de `render` y el resumen: cada
/// copia que olvidaba un finder (`rust_bins`) le decía a un proyecto con
/// raíces reales que no había encontrado nada.
///
/// T-RUST-19Y: los directorios de test y de ejemplos y los archivos de test
/// sueltos también son raíces reales: sin esto no llegarían a `dirs`.
pub fn has_real_root(f: &Findings) -> bool {
    !f.decorators.is_empty()
        || !f.route_methods.is_empty()
        || !f.entrypoints.is_empty()
        || f.convention_roots.as_ref().is_some_and(|v| !v.is_empty())
        || !f.rust_bins.is_empty()
        || !f.rust_libs.is_empty()
        || !f.go_bins.is_empty()
        || !f.go_packages.is_empty()
        || !f.example_dirs.is_empty()
        || !f.test_dirs.is_empty()
        || !f.test_files.is_empty()
}

// ------------------------------------------------------------------- utils

pub(crate) fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

// ------------------------------------------- T-OPT-11: una lectura por fuente

/// Lee las fuentes del árbol una vez y, sobre ese mismo texto, resuelve el
/// detector de generados: `--init` ya no reabre cada archivo para mirar su
/// cabecera. Con el conjunto de generados ya resuelto (el índice de
/// `--status`), no rastrea nada y solo lee.
pub(crate) struct Lector {
    root: PathBuf,
    /// Fuentes en las que se buscan generados; `None` cuando el conjunto de
    /// generados ya viene dado.
    fuentes: Option<HashSet<String>>,
    leidos: HashSet<String>,
    generados: BTreeSet<String>,
}

impl Lector {
    pub(crate) fn new(root: &Path, fuentes: Option<Vec<String>>) -> Lector {
        Lector {
            root: root.to_path_buf(),
            fuentes: fuentes.map(|f| f.into_iter().collect()),
            leidos: HashSet::new(),
            generados: BTreeSet::new(),
        }
    }

    /// Contenido del archivo (vacío si no se pudo leer), como [`read`].
    /// Si es fuente y se leyó entero, anota el veredicto de su cabecera.
    pub(crate) fn leer(&mut self, rel: &str) -> String {
        match std::fs::read_to_string(self.root.join(rel)) {
            Ok(texto) => {
                let generado = cabecera_generada(&texto);
                self.registrar(rel, generado);
                texto
            }
            Err(_) => String::new(),
        }
    }

    /// Anota una lectura hecha fuera del lector (p. ej. en paralelo): solo
    /// cuenta si el archivo es fuente y se leyó entero.
    pub(crate) fn registrar(&mut self, rel: &str, generado: bool) {
        let Some(fuentes) = &self.fuentes else { return };
        if !fuentes.contains(rel) {
            return;
        }
        self.leidos.insert(rel.to_string());
        if generado {
            self.generados.insert(rel.to_string());
        }
    }

    /// El conjunto de generados completo, igual que `is_generated_with`: lo ya
    /// visto al leer, más ruta/atributos para cada fuente, y la cabecera de
    /// las que ningún detector leyó.
    pub(crate) fn fin(self) -> BTreeSet<String> {
        let Some(fuentes) = self.fuentes else {
            return BTreeSet::new();
        };
        use mcview_facts::generated::{
            is_generated_with, load_gitattributes, path_is_generated, DEFAULT_GENERATED_DIRS,
            DEFAULT_GENERATED_FILES,
        };
        let attrs = load_gitattributes(&self.root);
        let mut out = self.generados;
        for rel in fuentes {
            if out.contains(&rel) {
                continue;
            }
            if self.leidos.contains(&rel) {
                if path_is_generated(
                    &rel,
                    DEFAULT_GENERATED_DIRS,
                    DEFAULT_GENERATED_FILES,
                ) || attrs.veredicto(&rel) == Some(true)
                {
                    out.insert(rel);
                }
            } else if is_generated_with(
                &self.root,
                &rel,
                &attrs,
                DEFAULT_GENERATED_DIRS,
                DEFAULT_GENERATED_FILES,
            ) {
                out.insert(rel);
            }
        }
        out
    }
}

/// Si la cabecera de un texto leído entero trae una marca de generado: las
/// primeras `HEAD_LINES` líneas, como las arma `is_generated_with`.
pub(crate) fn cabecera_generada(texto: &str) -> bool {
    let cabecera: String = texto
        .lines()
        .take(mcview_facts::generated::HEAD_LINES)
        .collect::<Vec<_>>()
        .join("\n");
    mcview_facts::generated::head_is_generated(&cabecera)
}

/// Un `scripts/` DENTRO de la raíz de código (p. ej. `src/scripts/` con
/// `root = "src"`) es producto, no tooling (T-RUST-18C): en isbetter.ai ese
/// directorio lleva el 57% de la masa. Solo el componente `scripts` se exime,
/// y solo bajo `src_root`; el resto de `AUX_DIRS`, los `DIRS_TEST` y `scratch`
/// se marcan igual dentro que fuera de la raíz.
pub(crate) fn under_src_root(rel: &str, src_root: &str) -> bool {
    src_root != "." && (rel == src_root || rel.starts_with(&format!("{src_root}/")))
}

pub(crate) fn is_aux(rel: &str, src_root: &str) -> bool {
    if es_archivo_de_test(rel) {
        return true;
    }
    let under = under_src_root(rel, src_root);
    rel.split('/').any(|p| {
        DIRS_TEST.contains(&p)
            || EXAMPLE_DIRS.contains(&p)
            || p.starts_with("scratch")
            || (AUX_DIRS.contains(&p) && !(under && p == "scripts"))
    })
}

/// Archivos sueltos en la RAÍZ del proyecto que son configuración, no
/// código que obligue a ampliar la raíz (T-RUST-19FD): `setup.py` ya
/// cuenta como manifiesto en `reclamo_por_manifiesto` (no como fuente
/// del proyecto) y `*.config.*` (`next.config.ts`, `vite.config.ts`…)
/// es la convención con que las herramientas JS nombran su
/// configuración. Solo en la raíz y solo esos dos patrones ya
/// reconocidos: un `main.py` suelto que importa de `app/` cuenta como
/// código igual que antes, y un `*.config.ts` bajo una carpeta cuenta
/// como código medido si la raíz es `.`. El resto de lo que no cuenta
/// ya lo dice [`is_aux`] (tests —`conftest.py` incluido—, ejemplos,
/// auxiliares) y el detector de generados.
pub(crate) fn es_config_raiz(rel: &str) -> bool {
    !rel.contains('/') && (rel == "setup.py" || rel.contains(".config."))
}

/// Si `rel` es código que se mediría desde `.` y por tanto obliga a no
/// estrechar la raíz a `cand` cuando vive fuera (T-RUST-19FD): todo lo
/// que el recorrido ya trata aparte no cuenta —tests, ejemplos,
/// herramientas (`scripts/` y demás AUX_DIRS, salvo `scripts/` bajo la
/// propia candidata), generado (ruta, cabecera o `.gitattributes`, la
/// misma regla de [`crate::init::common::Lector::fin`])— y la
/// configuración suelta de la raíz ([`es_config_raiz`]). El código
/// externo ni entra en las listas: el paseo lo aparta antes de contar.
pub(crate) fn cuenta_para_raiz(
    root: &Path,
    rel: &str,
    cand: &str,
    attrs: &mcview_facts::generated::AttrRules,
) -> bool {
    if is_aux(rel, cand) || es_config_raiz(rel) {
        return false;
    }
    !mcview_facts::generated::is_generated_with(
        root,
        rel,
        attrs,
        mcview_facts::generated::DEFAULT_GENERATED_DIRS,
        mcview_facts::generated::DEFAULT_GENERATED_FILES,
    )
}

pub(crate) fn join_rel(a: &str, b: &str) -> String {
    if b.starts_with('/') || a.is_empty() {
        b.to_string()
    } else if b.is_empty() {
        a.to_string()
    } else {
        format!("{a}/{b}")
    }
}

/// `posixpath.normpath` lexical, para rutas relativas con `/`.
pub(crate) fn normpath(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if matches!(parts.last(), Some(s) if *s != "..") {
                    parts.pop();
                } else {
                    parts.push("..");
                }
            }
            s => parts.push(s),
        }
    }
    if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

pub(crate) fn basename_posix(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

// -------------------------------------------------------------------- walk

pub(crate) struct WalkDir {
    /// Relativo a la raíz: `"."` para la raíz, si no `a/b`.
    pub(crate) rel: String,
    pub(crate) name: String,
    pub(crate) files: Vec<String>,
}

/// Como `os.walk` con el filtro de `_walk`: no desciende a ignorados;
/// orden de `scandir` conservado (directorios y archivos por separado,
/// como hace `os.walk`).
///
/// T-RUST-19Y: a diferencia del oráculo (que salta todo lo oculto), se
/// desciende a carpetas ocultas como `.github/`: ahí viven tests
/// (`.github/agentic/tests`) y scripts que invocan los workflows. Solo
/// `DEFAULT_IGNORED` (`.git`, `.venv`, …) poda el recorrido.
/// T-RUST-19FP: la poda es la regla única de `DirExcludes` —una
/// `build`/`out`/`coverage` con fuentes seguidas por git no se poda y
/// dentro solo cuentan los archivos seguidos—, armada acá con las
/// fijas del proyecto, porque la detección aún no tiene config.
pub(crate) fn walk(root: &Path) -> Vec<WalkDir> {
    fn rec(
        dir: &Path,
        rel: &str,
        name: &str,
        excludes: &mut mcview_facts::DirExcludes,
        out: &mut Vec<WalkDir>,
    ) {
        let rd = match std::fs::read_dir(dir) {
            Ok(r) => r,
            Err(_) => return,
        };
        let mut files: Vec<String> = Vec::new();
        let mut subdirs: Vec<(PathBuf, String, String)> = Vec::new();
        for entry in rd.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            let ft = entry.file_type().ok();
            if ft.is_some_and(|t| t.is_dir()) {
                let child_rel = if rel == "." {
                    fname.clone()
                } else {
                    format!("{rel}/{fname}")
                };
                if excludes.is_excluded(&child_rel) {
                    continue;
                }
                // Issue #163: a build or cache output (Cargo's `target/`,
                // any tool following the Cache Directory Tagging spec)
                // carries `CACHEDIR.TAG`. Without this, `target/debug/examples`
                // counted as an example root and the declared-vs-detected
                // comparison changed with whether the tree was built. By the
                // tag, not by the name: a `target/` of real source stays.
                if entry.path().join("CACHEDIR.TAG").is_file() {
                    continue;
                }
                subdirs.push((entry.path(), child_rel, fname));
            } else if ft.map_or(true, |t| t.is_symlink()) && entry.path().is_dir() {
                // Enlace simbólico a directorio: `os.walk` lo lista en
                // dirnames pero no desciende (followlinks=False). Solo un
                // enlace (o un tipo desconocido) puede ser directorio: un
                // archivo regular se ahorra el `stat` (T-OPT-11).
                continue;
            } else {
                // T-RUST-19FP: dentro de una rescatada solo lo seguido
                // cuenta; el resto de archivos entra como siempre.
                let file_rel = if rel == "." {
                    fname.clone()
                } else {
                    format!("{rel}/{fname}")
                };
                if excludes.allows_file(&file_rel) {
                    files.push(fname);
                }
            }
        }
        out.push(WalkDir {
            rel: rel.to_string(),
            name: name.to_string(),
            files,
        });
        for (p, r, n) in subdirs {
            rec(&p, &r, &n, excludes, out);
        }
    }
    let mut excludes = mcview_facts::DirExcludes::new();
    excludes.set_root(root);
    for d in DEFAULT_IGNORED {
        excludes.builtin(d);
    }
    let mut out = Vec::new();
    let root_name = root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string());
    rec(root, ".", &root_name, &mut excludes, &mut out);
    out
}

// ----------------------------------------------------------------- counter

pub(crate) struct Counter {
    order: Vec<String>,
    counts: Vec<usize>,
    index: HashMap<String, usize>,
}

impl Counter {
    pub(crate) fn new() -> Counter {
        Counter {
            order: Vec::new(),
            counts: Vec::new(),
            index: HashMap::new(),
        }
    }
    pub(crate) fn inc(&mut self, name: &str) {
        if let Some(&i) = self.index.get(name) {
            self.counts[i] += 1;
        } else {
            self.index.insert(name.to_string(), self.order.len());
            self.order.push(name.to_string());
            self.counts.push(1);
        }
    }
    pub(crate) fn contains(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }
    /// `Counter.most_common`: cuenta desc, empates en orden de aparición.
    pub(crate) fn most_common(&self) -> Vec<(String, usize)> {
        let mut v: Vec<(String, usize)> = self
            .order
            .iter()
            .cloned()
            .zip(self.counts.iter().copied())
            .collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        v
    }
}


/// `"a.py:main"` → `"a.py"`; `"a.py"` → `"a.py"`. El `:` separa archivo de
/// símbolo en todo el toml (`split_surface_target`); aquí solo el archivo.
pub(crate) fn entry_file(rel: &str) -> &str {
    match rel.rsplit_once(':') {
        Some((file, _)) if !file.is_empty() => file,
        _ => rel,
    }
}

// ----------------------------------------------- T-RUST-19AS: código externo

/// Nombres de carpeta que marcan código de terceros (T-RUST-19AS): en
/// cualquier nivel del árbol, con `/` posix.
pub(crate) const EXTERNAL_DIR_NAMES: &[&str] = &["vendor", "vendored", "third_party", "third-party"];

/// Manifiestos que acreditan origen ajeno dentro de la carpeta externa o
/// de sus hijas directas (T-RUST-19AS).
pub(crate) const EXTERNAL_MANIFESTS: &[&str] = &[
    "Cargo.toml",
    "go.mod",
    "package.json",
    "pyproject.toml",
    "setup.py",
];

/// Si `rel` (archivo o directorio, posix relativo a la raíz) vive bajo una
/// de las entradas externas `(directorio, porqué)`, que llevan `/` final.
pub(crate) fn under_external(rel: &str, external: &[(String, String)]) -> bool {
    external.iter().any(|(d, _)| {
        let p = d.trim_end_matches('/');
        !p.is_empty() && (rel == p || rel.starts_with(&format!("{p}/")))
    })
}

/// Hija directa de `parent` en el paseo (T-RUST-19AS: la señal de
/// manifiesto vale en la carpeta o en sus hijas directas, no más abajo).
fn es_hija_directa(parent: &str, rel: &str) -> bool {
    match rel.strip_prefix(&format!("{parent}/")) {
        Some(rest) => !rest.is_empty() && !rest.contains('/'),
        None => false,
    }
}

/// Valores `path = "..."` de un `Cargo.toml` (T-RUST-19AS): la forma en que
/// el proyecto usa código ajeno como dependencia por ruta (también dentro
/// de `[patch]`). Solo la clave exacta `path` con cadena.
pub(crate) fn cargo_path_deps(texto: &str) -> Vec<String> {
    let doc: toml::Value = match toml::from_str(texto) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let mut rutas = Vec::new();
    fn visita(v: &toml::Value, rutas: &mut Vec<String>) {
        match v {
            toml::Value::Table(t) => {
                for (k, val) in t {
                    if k == "path" {
                        if let toml::Value::String(s) = val {
                            rutas.push(s.clone());
                        }
                    } else {
                        visita(val, rutas);
                    }
                }
            }
            toml::Value::Array(items) => {
                for item in items {
                    visita(item, rutas);
                }
            }
            _ => {}
        }
    }
    visita(&doc, &mut rutas);
    rutas
}

/// Carpetas de código externo (T-RUST-19AS): se llaman `vendor/`,
/// `vendored/`, `third_party/` o `third-party/` (cualquier nivel) Y tienen
/// al menos una señal de origen ajeno: manifiesto propio dentro (o en sus
/// hijas directas), `modules.txt` (Go) o `composer/installed.json` (PHP),
/// o el proyecto la usa como dependencia por ruta (`path = "..."` en un
/// `Cargo.toml`, también bajo `[patch]`). Sin señal es un módulo propio
/// con ese nombre y sigue contando como código del proyecto.
pub(crate) fn detect_external(root: &Path, walked: &[WalkDir]) -> Vec<(String, String)> {
    let mut candidatas: Vec<String> = walked
        .iter()
        .filter(|d| d.rel != "." && EXTERNAL_DIR_NAMES.contains(&d.name.as_str()))
        .map(|d| d.rel.clone())
        .collect();
    candidatas.sort();
    candidatas.dedup();
    // Solo las más externas: una `vendor/` dentro de otra no duplica.
    let mut fuera: Vec<String> = Vec::new();
    for c in candidatas {
        if !fuera
            .iter()
            .any(|o| c == *o || c.starts_with(&format!("{o}/")))
        {
            fuera.push(c);
        }
    }
    let bajo_fuera = |rel: &str| {
        fuera
            .iter()
            .any(|o| rel == o || rel.starts_with(&format!("{o}/")))
    };
    // Manifiestos propios (fuera de las candidatas): los `path` que
    // apuntan bajo una candidata la acreditan como dependencia por ruta.
    let mut propios: Vec<String> = Vec::new();
    for d in walked {
        if d.files.iter().any(|f| f == "Cargo.toml") && !bajo_fuera(&d.rel) {
            propios.push(d.rel.clone());
        }
    }
    let mut rutas_por_manifiesto: Vec<(String, String)> = Vec::new();
    for dir in &propios {
        let rel_manifiesto = if dir == "." {
            "Cargo.toml".to_string()
        } else {
            format!("{dir}/Cargo.toml")
        };
        let texto = read(&root.join(&rel_manifiesto));
        if texto.is_empty() {
            continue;
        }
        let base = if dir == "." { String::new() } else { dir.clone() };
        for p in cargo_path_deps(&texto) {
            rutas_por_manifiesto.push((normpath(&join_rel(&base, &p)), rel_manifiesto.clone()));
        }
    }

    let mut resultado: Vec<(String, String)> = Vec::new();
    for dir in &fuera {
        let mut porques: Vec<String> = Vec::new();
        for m in EXTERNAL_MANIFESTS {
            if root.join(dir).join(m).is_file() {
                porques.push(format!("trae {m}"));
                continue;
            }
            let mut hijas: Vec<String> = walked
                .iter()
                .filter(|d| es_hija_directa(dir, &d.rel))
                .filter(|d| root.join(&d.rel).join(m).is_file())
                .map(|d| d.rel.clone())
                .collect();
            hijas.sort();
            for h in hijas {
                porques.push(format!("trae {m} en {h}/"));
            }
        }
        if root.join(dir).join("modules.txt").is_file() {
            porques.push("trae modules.txt (vendored Go)".to_string());
        }
        if root.join(dir).join("composer/installed.json").is_file() {
            porques.push("trae composer/installed.json (vendored PHP)".to_string());
        }
        let mut usos: Vec<String> = rutas_por_manifiesto
            .iter()
            .filter(|(resuelta, _)| resuelta == dir || resuelta.starts_with(&format!("{dir}/")))
            .map(|(_, manifiesto)| manifiesto.clone())
            .collect();
        usos.sort();
        usos.dedup();
        for manifiesto in usos {
            porques.push(format!("usado como dependencia por ruta en {manifiesto}"));
        }
        if !porques.is_empty() {
            porques.sort();
            porques.dedup();
            resultado.push((format!("{dir}/"), porques.join("; ")));
        }
    }
    resultado.sort();
    resultado
}

// -------------------------------------------------------------------- glob
//
// Subconjunto de `glob.glob` para los patrones de workspace: segmentos con
// `*`, `?` y clases `[...]`, sin recursión `**` especial (como el oráculo,
// que tampoco la activa).

pub(crate) fn seg_match(pat: &[char], text: &[char]) -> bool {
    if pat.is_empty() {
        return text.is_empty();
    }
    match pat[0] {
        '*' => (0..=text.len()).any(|k| seg_match(&pat[1..], &text[k..])),
        '?' => !text.is_empty() && seg_match(&pat[1..], &text[1..]),
        '[' => {
            // Clase: [!...] niega; soporta rangos a-z y literales.
            let mut i = 1;
            let neg = i < pat.len() && pat[i] == '!';
            if neg {
                i += 1;
            }
            let mut matched = false;
            let mut first = true;
            let mut prev: Option<char> = None;
            let mut closed = false;
            while i < pat.len() {
                if pat[i] == ']' && !first {
                    closed = true;
                    break;
                }
                first = false;
                if pat[i] == '-' && prev.is_some() && i + 1 < pat.len() && pat[i + 1] != ']' {
                    if let Some(c) = text.first() {
                        if *c >= prev.unwrap() && *c <= pat[i + 1] {
                            matched = true;
                        }
                    }
                    i += 2;
                    prev = None;
                    continue;
                }
                if !text.is_empty() && text[0] == pat[i] {
                    matched = true;
                }
                prev = Some(pat[i]);
                i += 1;
            }
            if !closed {
                // `[` sin cerrar es literal en fnmatch.
                !text.is_empty() && text[0] == '[' && seg_match(&pat[1..], &text[1..])
            } else {
                !text.is_empty() && (matched != neg) && seg_match(&pat[i + 1..], &text[1..])
            }
        }
        c => !text.is_empty() && text[0] == c && seg_match(&pat[1..], &text[1..]),
    }
}

fn has_wild(seg: &str) -> bool {
    seg.contains('*') || seg.contains('?') || seg.contains('[')
}

/// `glob.glob(root/pattern)` como rutas relativas a `root` (`""` = la raíz).
pub(crate) fn glob_rel(root: &Path, pattern: &str) -> Vec<String> {
    let segs: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let mut cur: Vec<String> = vec![String::new()];
    for seg in segs {
        if seg == "." {
            continue;
        }
        let mut next: Vec<String> = Vec::new();
        if has_wild(seg) {
            let pat: Vec<char> = seg.chars().collect();
            for base in &cur {
                let dir = if base.is_empty() {
                    root.to_path_buf()
                } else {
                    root.join(base)
                };
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    for entry in rd.flatten() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        if name.starts_with('.') && !seg.starts_with('.') {
                            continue;
                        }
                        if seg_match(&pat, &name.chars().collect::<Vec<_>>()) {
                            next.push(join_rel(base, &name));
                        }
                    }
                }
            }
        } else {
            for base in &cur {
                let cand = join_rel(base, seg);
                if root.join(&cand).exists() {
                    next.push(cand);
                }
            }
        }
        cur = next;
        if cur.is_empty() {
            break;
        }
    }
    cur
}

/// Miembros de un workspace: las carpetas que calzan con algún patrón y
/// traen `manifiesto`. Ordenadas y sin repetir.
pub(crate) fn workspace_dirs(root: &Path, patrones: &[String], manifiesto: &str) -> Vec<String> {
    let mut dirs: Vec<String> = patrones
        .iter()
        .flat_map(|p| glob_rel(root, p))
        .filter(|d| root.join(d).join(manifiesto).is_file())
        .collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

// --------------------------------------------- detect: workflow scripts
//
// T-RUST-19Y, punto 3: scripts que invoca CI. Se lee
// `.github/workflows/*.yml|*.yaml` y de cada `run:` (una línea o bloque
// `|`) se extraen los archivos del repo que aparecen: `python x.py`,
// `uv run x.py`, `node x.js`, `tsx x.ts`, `bash x.sh` y módulos
// `python -m paquete.mod`. Cada archivo existente se declara raíz con
// comentario de origen. Sin YAML ni red: escáner de líneas, sin
// dependencias.

/// Archivos del repo que invocan los workflows (rel, porqué), ordenados.
pub(crate) fn workflow_roots(root: &Path) -> Vec<(String, String)> {
    let dir = root.join(".github/workflows");
    let mut manifests: Vec<PathBuf> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(n) = p.file_name().and_then(|s| s.to_str()) {
                    if n.ends_with(".yml") || n.ends_with(".yaml") {
                        manifests.push(p);
                    }
                }
            }
        }
    }
    manifests.sort();
    let mut out: Vec<(String, String)> = Vec::new();
    for m in &manifests {
        let wf = m
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let src = read(m);
        for script in run_scripts(&src) {
            for rel in script_files(root, &script) {
                let why = format!("runs in .github/workflows/{wf}");
                if !out.iter().any(|(r, _)| r == &rel) {
                    out.push((rel, why));
                }
            }
        }
    }
    out.sort();
    out
}

/// Textos de cada `run:` del workflow: el resto de su línea más las
/// líneas del bloque más indentadas que el `run:` (forma `run: |`).
fn run_scripts(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let lines: Vec<&str> = src.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let indent = line.len() - line.trim_start().len();
        // `run:` llega como paso (`run: x`, `run: |`) o como ítem de
        // lista (`- run: x`); el `- ` no es parte del script.
        let mut head = line.trim_start();
        if let Some(rest) = head.strip_prefix("- ") {
            head = rest.trim_start();
        } else if head.starts_with('-') && !head.starts_with("--") {
            head = head[1..].trim_start();
        }
        let rest = match head.strip_prefix("run:") {
            Some(r) => r,
            None => {
                i += 1;
                continue;
            }
        };
        let mut script = rest.trim().to_string();
        // `run: |` (o `>`): el script son las líneas más indentadas.
        if script == "|" || script == ">" || script == "|-" || script == ">-" {
            script.clear();
            let mut j = i + 1;
            while j < lines.len() {
                let l = lines[j];
                if l.trim().is_empty() {
                    j += 1;
                    continue;
                }
                let ind = l.len() - l.trim_start().len();
                if ind <= indent {
                    break;
                }
                if !script.is_empty() {
                    script.push('\n');
                }
                script.push_str(l.trim());
                j += 1;
            }
            i = j;
        } else {
            // `run: x` en una línea: los `|`/`&&` separan comandos igual.
            i += 1;
        }
        if !script.is_empty() {
            out.push(script);
        }
    }
    out
}

/// Candidatos a archivo del repo dentro de un script: tras `python`,
/// `uv run`, `node`, `tsx`, `bash`/`sh`, o tras `python -m` (módulo
/// punteado). Solo existen y son código (`.py`/`.js`/`.ts`/`.tsx`/`.sh`).
fn script_files(root: &Path, script: &str) -> Vec<String> {
    let mut out = Vec::new();
    for chunk in script.split(['\n', '|', ';']) {
        // `cmd1 && cmd2`: cada lado nombra su propio archivo.
        for part in chunk.split("&&") {
            let toks: Vec<&str> = part.split_whitespace().collect();
            let mut k = 0;
            while k < toks.len() {
                let t = toks[k].trim_matches(|c| c == '\'' || c == '"');
                if t == "python" || t == "python3" {
                    if toks.get(k + 1).is_some_and(|n| *n == "-m") {
                        if let Some(m) = toks.get(k + 2) {
                            if let Some(rel) = module_file(root, m, "__main__.py") {
                                push_new(&mut out, rel);
                            }
                        }
                        k += 3;
                        continue;
                    }
                    if let Some(f) = toks.get(k + 1) {
                        if let Some(rel) = repo_file(root, f) {
                            push_new(&mut out, rel);
                        }
                    }
                    k += 2;
                    continue;
                }
                // `uv run [--flag]* [-m mod | archivo]`.
                if t == "uv" && toks.get(k + 1).is_some_and(|n| *n == "run") {
                    let mut j = k + 2;
                    while j < toks.len() && toks[j].starts_with('-') {
                        // Flags con valor (`--package foo`): el valor no es
                        // el archivo que corre.
                        if [
                            "--package",
                            "--project",
                            "--directory",
                            "--manifest-path",
                            "--with",
                            "--python",
                        ]
                        .contains(&toks[j])
                        {
                            j += 2;
                        } else {
                            j += 1;
                        }
                    }
                    if toks.get(j).is_some_and(|n| *n == "-m") {
                        if let Some(m) = toks.get(j + 1) {
                            if let Some(rel) = module_file(root, m, "__main__.py") {
                                push_new(&mut out, rel);
                            }
                        }
                    } else if let Some(f) = toks.get(j) {
                        if let Some(rel) = repo_file(root, f) {
                            push_new(&mut out, rel);
                        }
                    }
                    k = j + 1;
                    continue;
                }
                if t == "node" || t == "tsx" || t == "bash" || t == "sh" {
                    if let Some(f) = toks.get(k + 1) {
                        if let Some(rel) = repo_file(root, f) {
                            push_new(&mut out, rel);
                        }
                    }
                    k += 2;
                    continue;
                }
                k += 1;
            }
        }
    }
    out
}

fn push_new(out: &mut Vec<String>, rel: String) {
    if !out.contains(&rel) {
        out.push(rel);
    }
}

/// `x.py` (o `dir/x.js`, `x.sh`…) tal cual si existe en el repo.
fn repo_file(root: &Path, tok: &str) -> Option<String> {
    let t = tok.trim_matches(|c| c == '\'' || c == '"');
    if !t.ends_with(".py")
        && !t.ends_with(".js")
        && !t.ends_with(".ts")
        && !t.ends_with(".tsx")
        && !t.ends_with(".sh")
    {
        return None;
    }
    let clean = t.trim_start_matches("./");
    if clean.contains("..") || clean.starts_with('/') {
        return None;
    }
    root.join(clean).is_file().then(|| clean.to_string())
}

/// Módulo punteado (`python -m paquete.mod`, `[project.scripts]`) →
/// `paquete/mod.py` si existe en el repo
/// (también bajo `src/`/`app`/… si el layout lo usa). Si ningún archivo
/// lleva ese nombre, el módulo es un paquete y manda `en_paquete`: un
/// script lo importa (`__init__.py`, #327), `python -m` lo ejecuta
/// (`__main__.py`).
pub(crate) fn module_file(root: &Path, tok: &str, en_paquete: &str) -> Option<String> {
    let m = tok.trim_matches(|c| c == '\'' || c == '"').trim_end_matches(':');
    if m.is_empty() || m.starts_with('-') || m.contains('/') || m.contains("..") {
        return None;
    }
    let path = m.replace('.', "/");
    for rel in [format!("{path}.py"), format!("{path}/{en_paquete}")] {
        if root.join(&rel).is_file() {
            return Some(rel);
        }
        for cand in SRC_DIRS {
            let pref = format!("{cand}/{rel}");
            if root.join(&pref).is_file() {
                return Some(pref);
            }
        }
    }
    None
}
