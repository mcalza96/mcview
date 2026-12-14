use std::collections::{HashMap};
use std::path::{Path, PathBuf};
use mcview_facts::DEFAULT_IGNORED;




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

pub(crate) const TEST_DIRS: &[&str] = &["tests", "test", "__tests__", "spec", "specs", "e2e"];

pub(crate) const AUX_DIRS: &[&str] = &[
    "scripts",
    "tools",
    "bench",
    "benchmarks",
    "eval",
    "evals",
    "examples",
];

pub(crate) const SRC_DIRS: &[&str] = &["src", "app", "lib", "source"];

#[derive(Debug, Default)]
pub struct Findings {
    pub language: String,
    pub n_py: usize,
    pub n_ts: usize,
    pub n_rs: usize,
    /// (name, uses, nfiles, example)
    pub decorators: Vec<(String, usize, usize, String)>,
    pub maybe_decorators: Vec<(String, usize, usize, String)>,
    pub route_methods: Vec<String>,
    pub route_objects: Vec<String>,
    pub maybe_route_objects: Vec<(String, usize)>,
    pub entrypoints: Vec<(String, String)>,
    pub test_dirs: Vec<String>,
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
}

/// Una definición, compartida por el fallback de `render` y el resumen: cada
/// copia que olvidaba un finder (`rust_bins`) le decía a un proyecto con
/// raíces reales que no había encontrado nada.
pub fn has_real_root(f: &Findings) -> bool {
    !f.decorators.is_empty()
        || !f.route_methods.is_empty()
        || !f.entrypoints.is_empty()
        || f.convention_roots.as_ref().is_some_and(|v| !v.is_empty())
        || !f.rust_bins.is_empty()
        || !f.rust_libs.is_empty()
}

// ------------------------------------------------------------------- utils

pub(crate) fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Un `scripts/` DENTRO de la raíz de código (p. ej. `src/scripts/` con
/// `root = "src"`) es producto, no tooling (T-RUST-18C): en isbetter.ai ese
/// directorio lleva el 57% de la masa. Solo el componente `scripts` se exime,
/// y solo bajo `src_root`; el resto de `AUX_DIRS`, los `TEST_DIRS` y `scratch`
/// se marcan igual dentro que fuera de la raíz.
pub(crate) fn under_src_root(rel: &str, src_root: &str) -> bool {
    src_root != "." && (rel == src_root || rel.starts_with(&format!("{src_root}/")))
}

pub(crate) fn is_aux(rel: &str, src_root: &str) -> bool {
    let under = under_src_root(rel, src_root);
    rel.split('/').any(|p| {
        TEST_DIRS.contains(&p)
            || p.starts_with("scratch")
            || (AUX_DIRS.contains(&p) && !(under && p == "scripts"))
    })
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

/// Como `os.walk` con el filtro de `_walk`: no desciende a ignorados ni a
/// ocultos; orden de `scandir` conservado (directorios y archivos por
/// separado, como hace `os.walk`).
pub(crate) fn walk(root: &Path) -> Vec<WalkDir> {
    fn rec(dir: &Path, rel: &str, name: &str, out: &mut Vec<WalkDir>) {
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
                if DEFAULT_IGNORED.contains(&fname.as_str()) || fname.starts_with('.') {
                    continue;
                }
                let child_rel = if rel == "." {
                    fname.clone()
                } else {
                    format!("{rel}/{fname}")
                };
                subdirs.push((entry.path(), child_rel, fname));
            } else if entry.path().is_dir() {
                // Enlace simbólico a directorio: `os.walk` lo lista en
                // dirnames pero no desciende (followlinks=False).
                continue;
            } else {
                files.push(fname);
            }
        }
        out.push(WalkDir {
            rel: rel.to_string(),
            name: name.to_string(),
            files,
        });
        for (p, r, n) in subdirs {
            rec(&p, &r, &n, out);
        }
    }
    let mut out = Vec::new();
    let root_name = root
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string());
    rec(root, ".", &root_name, &mut out);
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
