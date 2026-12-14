//! `mcview --init` en Rust (T-RUST-07D): gemelo de `extraction/bootstrap.py`
//! congelado como oráculo para Python/TypeScript, más la lógica corregida del
//! 04I para Rust (tomada de su rama/reporte como especificación, sin pasar por
//! `bootstrap.py`). Propone lenguaje y raíces; no gobierna nada.
//!
//! Determinismo: el recorrido usa el orden de `read_dir` (el mismo orden de
//! `os.scandir` que ve el oráculo Python sobre el mismo árbol), nunca ordena
//! la caminata. Los conteos con empates conservan el orden de primera
//! aparición, como `Counter.most_common`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use mcview_facts::DEFAULT_IGNORED;

const NOT_A_ROOT: &[&str] = &[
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
const HTTP_METHODS: &[&str] = &[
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
const TEST_DIRS: &[&str] = &["tests", "test", "__tests__", "spec", "specs", "e2e"];
const AUX_DIRS: &[&str] = &[
    "scripts",
    "tools",
    "bench",
    "benchmarks",
    "eval",
    "evals",
    "examples",
];
const SRC_DIRS: &[&str] = &["src", "app", "lib", "source"];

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
}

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

// ------------------------------------------------------------------- utils

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Un `scripts/` DENTRO de la raíz de código (p. ej. `src/scripts/` con
/// `root = "src"`) es producto, no tooling (T-RUST-18C): en isbetter.ai ese
/// directorio lleva el 57% de la masa. Solo el componente `scripts` se exime,
/// y solo bajo `src_root`; el resto de `AUX_DIRS`, los `TEST_DIRS` y `scratch`
/// se marcan igual dentro que fuera de la raíz.
fn under_src_root(rel: &str, src_root: &str) -> bool {
    src_root != "." && (rel == src_root || rel.starts_with(&format!("{src_root}/")))
}

fn is_aux(rel: &str, src_root: &str) -> bool {
    let under = under_src_root(rel, src_root);
    rel.split('/').any(|p| {
        TEST_DIRS.contains(&p)
            || p.starts_with("scratch")
            || (AUX_DIRS.contains(&p) && !(under && p == "scripts"))
    })
}

fn join_rel(a: &str, b: &str) -> String {
    if b.starts_with('/') || a.is_empty() {
        b.to_string()
    } else if b.is_empty() {
        a.to_string()
    } else {
        format!("{a}/{b}")
    }
}

/// `posixpath.normpath` lexical, para rutas relativas con `/`.
fn normpath(p: &str) -> String {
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

fn basename_posix(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

// -------------------------------------------------------------------- walk

struct WalkDir {
    /// Relativo a la raíz: `"."` para la raíz, si no `a/b`.
    rel: String,
    name: String,
    files: Vec<String>,
}

/// Como `os.walk` con el filtro de `_walk`: no desciende a ignorados ni a
/// ocultos; orden de `scandir` conservado (directorios y archivos por
/// separado, como hace `os.walk`).
fn walk(root: &Path) -> Vec<WalkDir> {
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

struct Counter {
    order: Vec<String>,
    counts: Vec<usize>,
    index: HashMap<String, usize>,
}

impl Counter {
    fn new() -> Counter {
        Counter {
            order: Vec::new(),
            counts: Vec::new(),
            index: HashMap::new(),
        }
    }
    fn inc(&mut self, name: &str) {
        if let Some(&i) = self.index.get(name) {
            self.counts[i] += 1;
        } else {
            self.index.insert(name.to_string(), self.order.len());
            self.order.push(name.to_string());
            self.counts.push(1);
        }
    }
    fn contains(&self, name: &str) -> bool {
        self.index.contains_key(name)
    }
    /// `Counter.most_common`: cuenta desc, empates en orden de aparición.
    fn most_common(&self) -> Vec<(String, usize)> {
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

// ------------------------------------------------------- python decorators
//
// El oráculo usa `ast.parse` + `_decorator_name`. Aquí un escáner de líneas
// acotado a lo que el oráculo lee: decoradores de funciones a nivel de
// módulo (`def`/`async def` en columna 0, sus `@` también). Un decorador
// dentro de una clase o función está indentado y nunca se cuenta, que es el
// discriminador que importa. La paridad byte a byte sobre este repo y los
// fixtures es la evidencia de que el alcance basta.

fn paren_delta(line: &str) -> i64 {
    let mut depth: i64 = 0;
    let mut quote: Option<char> = None;
    let mut prev = '\0';
    for c in line.chars() {
        if let Some(q) = quote {
            if c == q && prev != '\\' {
                quote = None;
            }
        } else if c == '#' {
            break;
        } else if c == '"' || c == '\'' {
            quote = Some(c);
        } else if matches!(c, '(' | '[' | '{') {
            depth += 1;
        } else if matches!(c, ')' | ']' | '}') {
            depth -= 1;
        }
        prev = c;
    }
    depth
}

fn parse_ident(chars: &[char], i: &mut usize) -> Option<String> {
    let start = *i;
    if *i >= chars.len() || !(chars[*i].is_ascii_alphabetic() || chars[*i] == '_') {
        return None;
    }
    while *i < chars.len() && (chars[*i].is_ascii_alphanumeric() || chars[*i] == '_') {
        *i += 1;
    }
    Some(chars[start..*i].iter().collect())
}

/// `_decorator_name` aplicado a la línea que sigue al `@`: cadena punteada
/// inicial; `a` → `a`, `a.b` → `a.b`, `a.b.c` → `c` (el valor no es un
/// `Name`, así que solo queda el atributo). Si tras la cadena viene algo que
/// no es `(` ni fin de línea/comentario (un subíndice, un resultado de
/// llamada…), el oráculo devuelve `""` y el nombre se descarta.
fn decorator_name_of_line(rest: &str) -> Option<String> {
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    let skip_ws = |i: &mut usize| {
        while *i < chars.len() && (chars[*i] == ' ' || chars[*i] == '\t') {
            *i += 1;
        }
    };
    skip_ws(&mut i);
    let mut segs = vec![parse_ident(&chars, &mut i)?];
    loop {
        let save = i;
        skip_ws(&mut i);
        if i < chars.len() && chars[i] == '.' {
            i += 1;
            skip_ws(&mut i);
            segs.push(parse_ident(&chars, &mut i)?);
        } else {
            i = save;
            break;
        }
    }
    skip_ws(&mut i);
    match chars.get(i) {
        None | Some('(') | Some('#') => Some(match segs.len() {
            1 => segs[0].clone(),
            2 => format!("{}.{}", segs[0], segs[1]),
            _ => segs[segs.len() - 1].clone(),
        }),
        _ => None,
    }
}

fn is_top_level_def(line: &str) -> bool {
    let rest = line
        .strip_prefix("async ")
        .or_else(|| line.strip_prefix("async\t"))
        .unwrap_or(line);
    rest.starts_with("def ") || rest.starts_with("def\t")
}

/// Blanquea el contenido de strings y comentarios conservando los saltos de
/// línea: un `@router.get` dentro de un triple-string (plantillas de test)
/// no es un decorador para el AST, y sin esto el escáner lo contaba.
fn mask_strings(src: &str) -> String {
    #[derive(Clone, Copy, PartialEq)]
    enum St {
        Normal,
        Single(char),
        Triple(char),
        Comment,
    }
    let chars: Vec<char> = src.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut st = St::Normal;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match st {
            St::Normal => {
                if c == '#' {
                    st = St::Comment;
                    out.push(' ');
                } else if c == '"' || c == '\'' {
                    if i + 2 < chars.len() && chars[i + 1] == c && chars[i + 2] == c {
                        st = St::Triple(c);
                        out.extend([' ', ' ', ' ']);
                        i += 3;
                        continue;
                    }
                    st = St::Single(c);
                    out.push(' ');
                } else {
                    out.push(c);
                }
            }
            St::Comment => {
                if c == '\n' {
                    st = St::Normal;
                    out.push('\n');
                } else {
                    out.push(' ');
                }
            }
            St::Single(q) => {
                if c == '\\' && i + 1 < chars.len() && chars[i + 1] != '\n' {
                    out.push(' ');
                    out.push(' ');
                    i += 2;
                    continue;
                }
                if c == q {
                    st = St::Normal;
                }
                if c == '\n' {
                    st = St::Normal;
                    out.push('\n');
                } else {
                    out.push(' ');
                }
            }
            St::Triple(q) => {
                if c == '\\' && i + 1 < chars.len() && chars[i + 1] != '\n' {
                    out.push(' ');
                    out.push(' ');
                    i += 2;
                    continue;
                }
                if c == q && i + 2 < chars.len() && chars[i + 1] == q && chars[i + 2] == q {
                    st = St::Normal;
                    out.extend([' ', ' ', ' ']);
                    i += 3;
                    continue;
                }
                out.push(if c == '\n' { '\n' } else { ' ' });
            }
        }
        i += 1;
    }
    out.into_iter().collect()
}

/// Nombres de decorador de las funciones de nivel de módulo, en orden.
fn scan_module_level_decorators(src: &str) -> Vec<String> {
    let masked = mask_strings(src);
    let src = &masked;
    let mut out: Vec<String> = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut depth: i64 = 0;
    for line in src.lines() {
        if depth > 0 {
            depth = (depth + paren_delta(line)).max(0);
            continue;
        }
        if let Some(rest) = line.strip_prefix('@') {
            if let Some(name) = decorator_name_of_line(rest) {
                pending.push(name);
            }
            depth = paren_delta(line).max(0);
            continue;
        }
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if is_top_level_def(line) {
            out.append(&mut pending);
            continue;
        }
        if !line.starts_with(|c: char| c.is_whitespace()) {
            pending.clear();
        }
    }
    out
}

// -------------------------------------------------------------- regex-lite
//
// Los patrones del oráculo son tres regex fijas; se implementan como
// escáneres directos, sin motor de expresiones.

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// `([\w/]+\.py)` con `finditer`: corridas de `[\w/]` seguidas de `.py`.
fn find_py_refs(s: &str) -> Vec<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut resume = 0usize;
    let mut i = 0usize;
    while i + 2 < bytes.len() {
        if bytes[i] == b'.' && &bytes[i + 1..i + 3] == b"py" {
            let mut start = i;
            while start > resume && (is_word_byte(bytes[start - 1]) || bytes[start - 1] == b'/') {
                start -= 1;
            }
            if start < i {
                out.push(s[start..i + 3].to_string());
                resume = i + 3;
                i = resume;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// `\[project\.scripts\](.*?)(\n\[|\Z)` (DOTALL) y luego `=\s*"([\w.]+)(:([\w]+))?"`:
/// el módulo punteado más la función que el script de consola llama, si la
/// declara (`foo = "app.main:main"` → `("app.main", Some("main"))`). Sin `:` o
/// malformada, la función es `None` y el archivo entra entero, como antes.
fn pyproject_script_entries(src: &str) -> Vec<(String, Option<String>)> {
    let Some(pos) = src.find("[project.scripts]") else {
        return Vec::new();
    };
    let rest = &src[pos + "[project.scripts]".len()..];
    let block = match rest.find("\n[") {
        Some(e) => &rest[..e],
        None => rest,
    };
    let chars: Vec<char> = block.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '=' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && chars[j] == '"' {
                let start = j + 1;
                let mut k = start;
                while k < chars.len()
                    && (chars[k].is_ascii_alphanumeric() || chars[k] == '_' || chars[k] == '.')
                {
                    k += 1;
                }
                if k > start && k < chars.len() && chars[k] == ':' {
                    let module: String = chars[start..k].iter().collect();
                    let fstart = k + 1;
                    let mut m = fstart;
                    while m < chars.len() && (chars[m].is_ascii_alphanumeric() || chars[m] == '_') {
                        m += 1;
                    }
                    let func: String = chars[fstart..m].iter().collect();
                    if !func.is_empty() && m < chars.len() && chars[m] == '"' && !module.is_empty()
                    {
                        out.push((module, Some(func)));
                        i = m + 1;
                        continue;
                    }
                    out.push((module, None));
                    i = k + 1;
                    continue;
                }
                // Sin `:` no es un script de consola válido (`mod:func`): se
                // ignora, como antes (ni archivo entero ni llamada).
            }
        }
        i += 1;
    }
    out
}

/// Nombres definidos a nivel de módulo: `def f(`, `async def f(`, `class C`
/// en la columna 0. Contra esto se mide lo que el bloque `__main__` llama:
/// solo una llamada a lo definido AQUÍ califica la raíz (`file:func`).
fn module_level_defs(src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in src.lines() {
        let rest = line
            .strip_prefix("async def ")
            .or_else(|| line.strip_prefix("def "))
            .or_else(|| line.strip_prefix("class "));
        if let Some(rest) = rest {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                out.insert(name);
            }
        }
    }
    out
}

/// Llamadas de nombre desnudo (`ident(` sin `.` delante, sin contar la
/// definición) dentro de una línea del bloque `__main__`. Incluye llamadas
/// anidadas: `sys.exit(main())` y `asyncio.run(main())` aportan `main`.
fn bare_calls_in_line(line: &str) -> Vec<String> {
    let stripped = line.trim_start();
    if stripped.starts_with("def ")
        || stripped.starts_with("async def ")
        || stripped.starts_with("class ")
    {
        return Vec::new();
    }
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'(' {
                let mut k = start;
                while k > 0 && (bytes[k - 1] == b' ' || bytes[k - 1] == b'\t') {
                    k -= 1;
                }
                if k == 0 || bytes[k - 1] != b'.' {
                    out.push(line[start..i].to_string());
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Lo que el bloque `if __name__ == "__main__":` le pide a SU propio archivo:
/// `Some(f)` si llama a exactamente una función definida a nivel de módulo,
/// `None` si no hay bloque, llama a varias, o llama a algo importado (ese
/// caso queda como archivo entero, como antes — resolver el import es otra
/// medición). `raise SystemExit(main())` cuenta como una sola: `main`.
fn main_block_func(src: &str, defs: &BTreeSet<String>) -> Option<String> {
    let lines: Vec<&str> = src.lines().collect();
    let mut called: BTreeSet<String> = BTreeSet::new();
    let mut in_block = false;
    let mut block_indent = 0usize;
    for line in &lines {
        if !in_block {
            let t = line.trim_start();
            if t.starts_with("if ") && t.contains("__name__") && t.contains("__main__") {
                let indent = line.len() - t.len();
                in_block = true;
                block_indent = indent;
                if let Some(colon) = line.find(':') {
                    for name in bare_calls_in_line(&line[colon + 1..]) {
                        called.insert(name);
                    }
                }
            }
            continue;
        }
        let t = line.trim_start();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let indent = line.len() - t.len();
        if indent <= block_indent {
            in_block = false;
            // La línea que cierra puede abrir otro `if __name__`: reevaluarla.
            let t2 = line.trim_start();
            if t2.starts_with("if ") && t2.contains("__name__") && t2.contains("__main__") {
                let indent2 = line.len() - t2.len();
                in_block = true;
                block_indent = indent2;
                if let Some(colon) = line.find(':') {
                    for name in bare_calls_in_line(&line[colon + 1..]) {
                        called.insert(name);
                    }
                }
            }
            continue;
        }
        for name in bare_calls_in_line(line) {
            called.insert(name);
        }
    }
    let local: Vec<String> = called.intersection(defs).cloned().collect();
    if local.len() == 1 {
        Some(local.into_iter().next().unwrap_or_default())
    } else {
        None
    }
}

/// Función de nivel de módulo que contiene la primera marca de arranque de
/// servidor (`uvicorn.run(`, `.run_forever(`, `.serve_forever(`). `None` si la
/// marca está a nivel de módulo (el archivo entero corre al importarse) o si
/// no hay `def`/`class` que la contenga (p. ej. dentro del `__main__`).
fn server_starter_func(src: &str) -> Option<String> {
    let lines: Vec<&str> = src.lines().collect();
    let mark = lines.iter().position(|l| {
        l.contains("uvicorn.run(") || l.contains(".run_forever(") || l.contains(".serve_forever(")
    })?;
    let t = lines[mark].trim_start();
    let indent = lines[mark].len() - t.len();
    if indent == 0 {
        return None;
    }
    for line in lines[..mark].iter().rev() {
        let u = line.trim_start();
        if u.is_empty() || u.starts_with('#') || u.starts_with('@') {
            continue;
        }
        let ind = line.len() - u.len();
        if ind > 0 {
            continue;
        }
        for prefix in ["async def ", "def ", "class "] {
            if let Some(rest) = u.strip_prefix(prefix) {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
        // Otra línea a nivel de módulo (`if __name__`, asignación, import):
        // la marca no está dentro de una función nombrable.
        return None;
    }
    None
}

/// Entrada calificada (`archivo:func`, con su procedencia) cuando el archivo
/// declara a qué llama, o `None` para archivo entero como antes. Orden: lo que
/// `[project.scripts]` nombra (si está definido aquí) > la única llamada del
/// bloque `__main__` a este archivo > la función que arranca el servidor.
fn qualify_entrypoint(rel: &str, src: &str, script_func: Option<&str>) -> Option<(String, String)> {
    let defs = module_level_defs(src);
    if let Some(f) = script_func {
        if defs.contains(f) {
            return Some((
                format!("{rel}:{f}"),
                format!("declared in [project.scripts] (calls `{f}()`)"),
            ));
        }
    }
    if let Some(f) = main_block_func(src, &defs) {
        return Some((
            format!("{rel}:{f}"),
            format!("`__main__` calls `{f}()` — the root is the call, not the file"),
        ));
    }
    if let Some(f) = server_starter_func(src) {
        return Some((
            format!("{rel}:{f}"),
            format!("starts a server in `{f}()` (uvicorn.run / serve_forever)"),
        ));
    }
    None
}

/// `"a.py:main"` → `"a.py"`; `"a.py"` → `"a.py"`. El `:` separa archivo de
/// símbolo en todo el toml (`split_surface_target`); aquí solo el archivo.
fn entry_file(rel: &str) -> &str {
    match rel.rsplit_once(':') {
        Some((file, _)) if !file.is_empty() => file,
        _ => rel,
    }
}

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

// -------------------------------------------------------------------- glob
//
// Subconjunto de `glob.glob` para los patrones de workspace: segmentos con
// `*`, `?` y clases `[...]`, sin recursión `**` especial (como el oráculo,
// que tampoco la activa).

fn seg_match(pat: &[char], text: &[char]) -> bool {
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
fn glob_rel(root: &Path, pattern: &str) -> Vec<String> {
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

// ------------------------------------------------------------------ detect

pub fn detect(root: &Path) -> Findings {
    let walked = walk(root);
    let mut py: Vec<String> = Vec::new();
    let mut ts: Vec<String> = Vec::new();
    let mut rs: Vec<String> = Vec::new();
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
            } else if f == "Cargo.toml" {
                has_cargo = true;
            }
        }
    }

    let mut out = Findings {
        language: if ts.len() > py.len() {
            "typescript".to_string()
        } else {
            "python".to_string()
        },
        n_py: py.len(),
        n_ts: ts.len(),
        n_rs: rs.len(),
        src_root: ".".to_string(),
        ..Findings::default()
    };

    // -- dónde vive el código fuente: solo si `src/` es un contenedor real.
    let files: &[String] = if !py.is_empty() { &py } else { &ts };
    for cand in SRC_DIRS {
        let d = root.join(cand);
        if !d.is_dir() {
            continue;
        }
        let pref = format!("{cand}/");
        let inside = files.iter().filter(|f| f.starts_with(&pref)).count();
        if (inside as f64) >= (files.len() as f64 * 0.5).max(3.0) {
            out.src_root = cand.to_string();
            out.notes.push(format!(
                "`{cand}/` holds {inside} of {} source files",
                files.len()
            ));
            break;
        }
    }

    // -- los directorios que existen (relativos a la raíz del config).
    for d in &walked {
        let rel = classify_rel(&d.rel, &out.src_root);
        if d.name.starts_with("scratch") && !out.scratch_dirs.contains(&rel) {
            out.scratch_dirs.push(rel);
        } else if TEST_DIRS.contains(&d.name.as_str()) && !out.test_dirs.contains(&rel) {
            out.test_dirs.push(rel);
        } else if AUX_DIRS.contains(&d.name.as_str())
            && !(d.name == "scripts" && under_src_root(&d.rel, &out.src_root))
            && !out.aux_dirs.contains(&rel)
        {
            out.aux_dirs.push(rel);
        }
    }

    // Un workspace Rust se declara solo: `Cargo.toml` en el árbol + más `.rs`
    // que `.py` y que `.ts` (lógica 04I).
    if has_cargo && !rs.is_empty() && rs.len() > py.len() && rs.len() > ts.len() {
        out.language = "rust".to_string();
    }

    // Código generado (T-RUST-18K): se informa, no se excluye. El índice
    // los conserva (área `generated`); `--status` y duplicados los apartan
    // al presentar.
    {
        let mut fuentes: Vec<String> = Vec::new();
        fuentes.extend(py.iter().cloned());
        fuentes.extend(ts.iter().cloned());
        fuentes.extend(rs.iter().cloned());
        let mut gen: Vec<String> = mcview_facts::generated::scan(root, &fuentes)
            .into_iter()
            .collect();
        gen.sort();
        out.generated = gen;
    }

    if out.language == "rust" {
        detect_rs(root, &walked, &mut out);
        return out;
    }
    if out.language == "typescript" {
        detect_ts(root, &walked, &mut out);
        return out;
    }
    detect_py(root, &py, &mut out);
    out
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

fn detect_py(root: &Path, py: &[String], out: &mut Findings) {
    let src_root = out.src_root.clone();
    let mut bare = Counter::new();
    let mut where_: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut objs = Counter::new();
    let mut methods = Counter::new();
    let mut proto = Counter::new();
    let mut puertas = Counter::new();

    for p in py {
        if is_aux(p, &src_root) {
            continue;
        }
        let src = read(&root.join(p));
        for name in scan_module_level_decorators(&src) {
            if name.is_empty() {
                continue;
            }
            let last = name.rsplit('.').next().unwrap_or(&name);
            if NOT_A_ROOT.contains(&last) || NOT_A_ROOT.contains(&name.as_str()) {
                continue;
            }
            if let Some(dot) = name.rfind('.') {
                let (obj, meth) = (&name[..dot], &name[dot + 1..]);
                if HTTP_METHODS.contains(&meth) {
                    objs.inc(obj);
                    methods.inc(meth);
                    puertas.inc(p);
                } else {
                    proto.inc(obj);
                }
                continue;
            }
            bare.inc(&name);
            where_.entry(name).or_default().insert(p.clone());
        }
    }

    for (name, n) in bare.most_common() {
        let files = where_.get(&name).map(|s| s.len()).unwrap_or(0);
        let example = where_
            .get(&name)
            .and_then(|s| s.iter().next().cloned())
            .unwrap_or_default();
        let row = (name, n, files, example);
        if files >= 2 {
            out.decorators.push(row);
        } else {
            out.maybe_decorators.push(row);
        }
    }
    out.door_candidates = Some(
        puertas
            .most_common()
            .into_iter()
            .filter(|(f, _)| !is_aux(f, &src_root))
            .collect(),
    );
    out.route_methods = methods.most_common().into_iter().map(|(m, _)| m).collect();
    out.route_objects = objs.most_common().into_iter().map(|(o, _)| o).collect();
    out.maybe_route_objects = proto
        .most_common()
        .into_iter()
        .filter(|(o, n)| !objs.contains(o) && *n >= 2)
        .collect();

    // -- lo que de verdad arranca un proceso.
    //
    // La raíz es LO QUE ARRANCA, no el archivo: si el bloque `__main__` (o
    // `[project.scripts]`, o el arranque del servidor) llama a una función
    // definida en el propio archivo, la entrada se califica (`a.py:main`) y
    // el archivo sale de `dirs`; lo demás del archivo vive solo si esa
    // llamada lo alcanza. Sin llamada nombrable, archivo entero como antes.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut by_file: HashMap<String, Vec<usize>> = HashMap::new();
    let add = |rel: &str,
               why: &str,
               out: &mut Findings,
               seen: &mut BTreeSet<String>,
               by_file: &mut HashMap<String, Vec<usize>>| {
        if !seen.insert(rel.to_string()) {
            return;
        }
        let file = entry_file(rel).to_string();
        let qualified = rel.contains(':');
        match by_file.get(&file) {
            None => {
                by_file.insert(file, vec![out.entrypoints.len()]);
                out.entrypoints.push((rel.to_string(), why.to_string()));
            }
            Some(pos) => {
                if pos.iter().any(|&i| out.entrypoints[i].0 == rel) {
                    return;
                }
                if !qualified {
                    // El archivo entero nunca desplaza a una llamada
                    // calificada del mismo archivo.
                    return;
                }
                if let Some(&i) = pos.iter().find(|&&i| !out.entrypoints[i].0.contains(':')) {
                    out.entrypoints[i] = (rel.to_string(), why.to_string());
                } else {
                    let mut v = pos.clone();
                    v.push(out.entrypoints.len());
                    by_file.insert(file, v);
                    out.entrypoints.push((rel.to_string(), why.to_string()));
                }
            }
        }
    };

    let pyproject = root.join("pyproject.toml");
    if pyproject.exists() {
        for (target, func) in pyproject_script_entries(&read(&pyproject)) {
            let rel = format!("{}.py", target.replace('.', "/"));
            if !root.join(&rel).exists() {
                continue;
            }
            let src = read(&root.join(&rel));
            match qualify_entrypoint(&rel, &src, func.as_deref()) {
                Some((q, why)) => add(&q, &why, out, &mut seen, &mut by_file),
                None => {
                    add(
                        &rel,
                        "declared in [project.scripts]",
                        out,
                        &mut seen,
                        &mut by_file,
                    );
                }
            }
        }
    }

    for name in [
        "Dockerfile",
        "Procfile",
        "docker-compose.yml",
        "docker-compose.yaml",
    ] {
        let p = root.join(name);
        if !p.exists() {
            continue;
        }
        for rel in find_py_refs(&read(&p)) {
            if root.join(&rel).exists() {
                let why = format!("runs in {name}");
                add(&rel, &why, out, &mut seen, &mut by_file);
            }
        }
    }

    for p in py {
        if is_aux(p, &src_root) {
            continue;
        }
        let src = read(&root.join(p));
        let has_server = src.contains("uvicorn.run(")
            || src.contains(".run_forever(")
            || src.contains(".serve_forever(");
        let has_main =
            src.contains("__name__ == \"__main__\"") || src.contains("__name__ == '__main__'");
        if !has_server && !has_main {
            continue;
        }
        match qualify_entrypoint(p, &src, None) {
            Some((q, why)) => {
                add(&q, &why, out, &mut seen, &mut by_file);
            }
            None => {
                if has_server {
                    add(
                        p,
                        "starts a server (uvicorn.run / serve_forever)",
                        out,
                        &mut seen,
                        &mut by_file,
                    );
                } else {
                    add(
                        p,
                        "has an `if __name__ == \"__main__\"` block",
                        out,
                        &mut seen,
                        &mut by_file,
                    );
                }
            }
        }
    }
}

// -------------------------------------------------------------- detect: ts

fn detect_ts(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    const CONV: &[&str] = &[
        "route.ts",
        "route.tsx",
        "page.tsx",
        "layout.tsx",
        "middleware.ts",
    ];
    let mut conv: Vec<String> = Vec::new();
    for d in walked {
        for f in &d.files {
            if CONV.contains(&f.as_str()) {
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
                .filter(|f| ["page.tsx", "route.ts", "route.tsx"].contains(&basename_posix(f)))
                .map(|f| (f.clone(), 1usize))
                .collect(),
        );
        out.notes.push(format!(
            "{} files loaded by framework convention (route/page/layout) — those are the roots, and `ts.py` already declares them: nothing to write here",
            conv.len()
        ));
        out.convention_roots = Some(conv);
    }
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
    fn at(b: &[u8], i: usize, kw: &str) -> bool {
        let k = kw.as_bytes();
        i + k.len() <= b.len() && b[i..i + k.len()] == *k
    }
    fn skip_ws(b: &[u8], mut i: usize) -> usize {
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
    fn at(b: &[u8], i: usize, kw: &str) -> bool {
        let k = kw.as_bytes();
        i + k.len() <= b.len() && b[i..i + k.len()] == *k
    }
    fn skip_ws(b: &[u8], mut i: usize) -> usize {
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

fn rust_crates(root: &Path, walked: &[WalkDir]) -> Vec<String> {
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

fn bin_targets(manifest: &Path) -> Vec<(String, Option<String>)> {
    let t = parse_toml(manifest);
    let bins: Vec<toml::Value> = match t.get("bin") {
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

fn detect_rs(root: &Path, walked: &[WalkDir], out: &mut Findings) {
    let crates = rust_crates(root, walked);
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
        for (name, path) in bin_targets(&root.join(&manifest)) {
            let Some(path) = path else { continue };
            if path.is_empty() {
                continue;
            }
            let rel = normpath(&join_rel(m, &path));
            if root.join(&rel).is_file() {
                add_bin(
                    m,
                    &rel,
                    format!("[[bin]] {name} in {manifest}"),
                    &mut bins,
                    &mut seen_bins,
                    &mut crate_has_bin,
                );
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

/// El `.toml` propuesto, con la procedencia de cada raíz al lado. Gemelo de
/// `bootstrap.py:render` (con el bloque Rust del 04I).
pub fn render(root: &Path, f: &Findings) -> String {
    let name = project_name(root);
    let src_root = &f.src_root;
    let pref = if src_root == "." {
        String::new()
    } else {
        format!("{}/", src_root.trim_end_matches('/'))
    };
    let in_config = |rel: &str| -> String {
        if !pref.is_empty() && rel.starts_with(&pref) {
            rel[pref.len()..].to_string()
        } else {
            rel.to_string()
        }
    };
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
        "# Before believing any number this produces, run the four checks in the `mcview-install`"
            .into(),
        "# skill — above all the first: if the root count approaches the file count, the roots"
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

    // Los ARCHIVOS entrypoint, no su directorio padre — TODOS, no solo 10:
    // en un monorepo (openship, 47) truncar dejaba raíces fuera de `dirs`.
    // Las entradas calificadas (`a.py:main`) NO van a `dirs`: el archivo
    // entero como raíz es justo lo que impide discriminar (T-RUST-18I); su
    // llamada va a `[surfaces]`, que siembra ese solo símbolo como raíz.
    let mut dirs: Vec<String> = f
        .entrypoints
        .iter()
        .filter(|(rel, _)| !rel.contains(':'))
        .map(|(rel, _)| in_config(rel))
        .collect();
    if !f.rust_bins.is_empty() {
        let mut rebuilt: Vec<String> = f.rust_bins.iter().map(|(rel, _)| in_config(rel)).collect();
        rebuilt.extend(dirs);
        dirs = rebuilt;
    }
    let mut product: Vec<String> = dirs.clone();
    if !f.rust_libs.is_empty() {
        dirs.extend(f.rust_libs.iter().map(|(rel, _)| in_config(rel)));
    }
    for t in &f.test_dirs {
        if !dirs.contains(&format!("{t}/")) {
            dirs.push(format!("{t}/"));
        }
    }
    for (d, _) in &f.rust_extra_dirs {
        if !dirs.contains(d) {
            dirs.push(d.clone());
        }
    }
    // Convención del framework (M-466): los directorios que el framework
    // carga por nombre son raíces y son producto. Sin ellos, `dirs` solo
    // llevaría las entradas de `package.json` y las páginas quedarían DEAD.
    for (d, _) in &f.convention_dirs {
        let dir = in_config(d);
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

    if let Some(conv) = &f.convention_roots {
        l.push("#".into());
        l.push(format!(
            "# {} files are loaded BY NAME by the framework",
            conv.len()
        ));
        l.push(
            "#   (page/layout/route/middleware). They are roots and they are product, and they"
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
        for (rel, why) in f.convention_dirs.iter().take(10) {
            l.push(format!("#   {} — {why}", in_config(rel)));
        }
        if f.convention_dirs.len() > 10 {
            l.push(format!(
                "#   … and {} more framework directories, all listed in `dirs` and `product_dirs` below",
                f.convention_dirs.len() - 10
            ));
        }
        // Con workspaces (`apps/*`, `packages/*`) las entradas declaradas
        // YA están en `dirs`: pisarlas con `["./"]` borraba las 47 raíces y
        // el candado «nada de fallback en un workspace» lo prohíbe. Solo sin
        // entrypoints ni directorios de convención (Next.js puro sin
        // dependencias declaradas) `dirs` sigue siendo todo el repo.
        if f.entrypoints.is_empty() && f.convention_dirs.is_empty() {
            dirs = vec!["./".to_string()];
            product = dirs.clone();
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
            "#   entrypoint. Falling back to whole directories, which is the EXPENSIVE mistake —"
                .into(),
        );
        l.push(
            "#   measured on a 448-file project it gave 649 roots and the flow stopped saying"
                .into(),
        );
        l.push(
            "#   anything, because when everything is an entrance there is no 'how do you get in'."
                .into(),
        );
        l.push(
            "#   Find what really starts this project and replace this line. See `mcview-install`."
                .into(),
        );
        dirs = vec!["./".to_string()];
        product = dirs.clone();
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

    if !f.test_dirs.is_empty() || !f.aux_dirs.is_empty() {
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
        if !f.test_dirs.is_empty() {
            let ps: Vec<String> = f.test_dirs.iter().map(|d| format!("\"{d}/\"")).collect();
            l.push(format!("test = [{}]", ps.join(", ")));
        }
    }

    if !f.test_dirs.is_empty() {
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
        let ps: Vec<String> = f.test_dirs.iter().map(|d| format!("\"{d}/\"")).collect();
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
    l.push("# See the `mcview-install` skill.".into());
    l.push("".into());

    l.join("\n")
}

// --------------------------------------------------------------------- CLI

fn findings_json(f: &Findings) -> serde_json::Value {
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
    map.insert("decorators".into(), dec(&f.decorators));
    map.insert("maybe_decorators".into(), dec(&f.maybe_decorators));
    map.insert("route_methods".into(), json!(f.route_methods));
    map.insert("route_objects".into(), json!(f.route_objects));
    map.insert("maybe_route_objects".into(), pairs(&f.maybe_route_objects));
    map.insert("entrypoints".into(), pairs_s(&f.entrypoints));
    map.insert("test_dirs".into(), json!(f.test_dirs));
    map.insert("aux_dirs".into(), json!(f.aux_dirs));
    map.insert("scratch_dirs".into(), json!(f.scratch_dirs));
    map.insert("src_root".into(), json!(f.src_root));
    map.insert("generated".into(), json!(f.generated));
    map.insert("notes".into(), json!(f.notes));
    // Orden de inserción como en el dict del oráculo: la clave de cada camino
    // aparece solo cuando ese camino corrió.
    if f.language == "rust" {
        map.insert("rust_crates".into(), json!(f.rust_crates));
        map.insert("rust_bins".into(), pairs_s(&f.rust_bins));
        map.insert("rust_libs".into(), pairs_s(&f.rust_libs));
        map.insert("rust_extra_dirs".into(), pairs_s(&f.rust_extra_dirs));
    } else if f.language == "typescript" {
        if let Some(conv) = &f.convention_roots {
            if !conv.is_empty() {
                map.insert("convention_roots".into(), json!(conv));
                map.insert("convention_dirs".into(), pairs_s(&f.convention_dirs));
                if let Some(doors) = &f.door_candidates {
                    map.insert("door_candidates".into(), pairs(doors));
                }
            }
        }
    } else if let Some(doors) = &f.door_candidates {
        map.insert("door_candidates".into(), pairs(doors));
    }
    serde_json::Value::Object(map)
}

/// Despacho de `--init`: corre antes del descubrimiento de config, como en
/// `mcview.py`. Devuelve el código de salida.
pub fn run(json: bool, force: bool) -> i32 {
    let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let findings = detect(&root);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&findings_json(&findings)).unwrap()
        );
        return 0;
    }
    let target = root.join("mcview.toml");
    if target.exists() && !force {
        eprintln!(
            "  {} already exists. Read it before replacing it — it may carry roots that were added because of a real false positive. Use --force to overwrite, or --json to see what it would derive.",
            target.display()
        );
        return 1;
    }
    if let Err(e) = std::fs::write(&target, render(&root, &findings)) {
        eprintln!("{e}");
        return 1;
    }
    println!("\n  wrote {}", target.display());
    if findings.language == "rust" {
        let rc = rust_root_counts(&findings);
        println!(
            "  rust · {} .rs files · {} crate(s) · {} bin(s) · {} published lib(s) · {} tests/ dir(s) · {} examples/benches dir(s)",
            findings.n_rs, rc.crates, rc.bins, rc.libs, rc.tests, rc.extra_dirs
        );
        println!(
            "  declared roots: {} product · {} test",
            rc.product, rc.test
        );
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
    }
    if !has_real_root(&findings) {
        println!("\n  ⚠ nothing real was found: it fell back to whole directories, which is");
        println!("    the expensive mistake. Open the file — it says what to do instead.");
    } else {
        println!("\n  Every root says where it came from. Read it before believing a number:");
        println!("    mcview --map          does the mass look like your system?");
        println!("    mcview --orient <X>   ask it something whose answer you already know");
    }
    // T-RUST-18K: el generado solo se informa (área `generated`, M-417).
    if findings.generated.is_empty() {
        println!("  generated: none detected");
    } else {
        let muestra: Vec<&str> = findings
            .generated
            .iter()
            .take(12)
            .map(|s| s.as_str())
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
    println!();
    0
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let src = "[project]\nname = \"x\"\n\n[project.scripts]\nrun = \"c:main\"\nfoo = \"app.main:main\"\n";
        assert_eq!(
            pyproject_script_entries(src),
            vec![
                ("c".to_string(), Some("main".to_string())),
                ("app.main".to_string(), Some("main".to_string())),
            ]
        );
        // Sin sección: nada; sin `:`: se ignora como antes.
        assert!(pyproject_script_entries("[project]\nname = \"x\"\n").is_empty());
        assert!(pyproject_script_entries("[project.scripts]\nrun = \"c\"\n").is_empty());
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
}
