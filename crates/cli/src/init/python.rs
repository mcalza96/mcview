use std::collections::{BTreeSet, HashMap};
use std::path::{Path};
use super::common::{Findings, read, is_aux, workflow_roots, under_external, Counter, entry_file, NOT_A_ROOT, HTTP_METHODS, glob_rel, join_rel, normpath, seg_match, Lector};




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
pub(crate) fn scan_module_level_decorators(src: &str) -> Vec<String> {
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
pub(crate) fn pyproject_script_entries(src: &str) -> Vec<(String, Option<String>)> {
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
pub(crate) fn main_block_func(src: &str, defs: &BTreeSet<String>) -> Option<String> {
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
pub(crate) fn server_starter_func(src: &str) -> Option<String> {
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
/// `[project.scripts]` (o `[project.entry-points]`, vía `origin`) nombra (si está definido aquí) > la única llamada del
/// bloque `__main__` a este archivo > la función que arranca el servidor.
fn qualify_entrypoint(
    rel: &str,
    src: &str,
    script_func: Option<&str>,
    origin: &str,
) -> Option<(String, String)> {
    let defs = module_level_defs(src);
    if let Some(f) = script_func {
        if defs.contains(f) {
            return Some((
                format!("{rel}:{f}"),
                format!("{origin} (calls `{f}()`)"),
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

// ------------------------------------------------- plugin entry points

/// Nombre de una `def` a columna 0 (`def f(`, `def\tf(`, `async def f(`):
/// `None` si no es una definición nombrable.
fn nombre_def_col0(linea: &str) -> Option<String> {
    let resto = linea
        .strip_prefix("async ")
        .or_else(|| linea.strip_prefix("async\t"))
        .unwrap_or(linea);
    let resto = resto
        .strip_prefix("def ")
        .or_else(|| resto.strip_prefix("def\t"))?;
    let nombre: String = resto
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if nombre.is_empty() {
        None
    } else {
        Some(nombre)
    }
}

/// Nombre de una `class` a columna 0 con alguna base punteada
/// (`class P(host.Base)`): la base viene de fuera del archivo y la clase
/// es una subclase de algo externo. `None` sin bases, con bases propias
/// (`class Q(Base)`) o en definición multilínea (fail-closed).
fn clase_con_base_externa(linea: &str) -> Option<String> {
    let resto = linea
        .strip_prefix("class ")
        .or_else(|| linea.strip_prefix("class\t"))?;
    let nombre: String = resto
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if nombre.is_empty() {
        return None;
    }
    let resto = &resto[nombre.len()..];
    let abre = resto.find('(')?;
    let cierra = resto.rfind(')')?;
    if cierra <= abre || !resto[cierra..].contains(':') {
        return None;
    }
    if alguna_base_punteada(&resto[abre + 1..cierra]) {
        Some(nombre)
    } else {
        None
    }
}

/// Alguna base con `.` a profundidad 0 (`host.Base`, `a.b.C`): las partes
/// con `=` (`metaclass=`, `keyword=`) no son bases.
fn alguna_base_punteada(bases: &str) -> bool {
    let mut prof: i32 = 0;
    let mut actual = String::new();
    let mut partes: Vec<String> = Vec::new();
    for c in bases.chars() {
        match c {
            '(' | '[' | '{' => {
                prof += 1;
                actual.push(c);
            }
            ')' | ']' | '}' => {
                prof -= 1;
                actual.push(c);
            }
            ',' if prof == 0 => partes.push(std::mem::take(&mut actual)),
            _ => actual.push(c),
        }
    }
    partes.push(actual);
    partes.iter().any(|p| {
        let p = p.trim();
        !p.is_empty() && !p.contains('=') && p.contains('.')
    })
}

/// T-RUST-19AR: candidatas a punto de carga de plugin. Una función de nivel
/// de módulo cuyo cuerpo devuelve `Clase(...)` con la clase definida en el
/// mismo archivo y con base punteada es la forma que un anfitrión externo
/// carga por nombre (`PLUGIN_ENTRY` en el ticket): nadie del proyecto la
/// llama. Sin lista fija de nombres: lo que cuenta es la forma (fábrica de
/// una clase con base externa), no el nombre. Escáner de líneas como el
/// resto del archivo (sin tree-sitter): lo multilínea no se detecta.
pub(crate) fn plugin_entry_candidates(src: &str) -> Vec<(String, String)> {
    let lineas: Vec<&str> = src.lines().collect();
    let mut externas: BTreeSet<String> = BTreeSet::new();
    let mut defs: Vec<(String, usize)> = Vec::new();
    for (i, linea) in lineas.iter().enumerate() {
        if linea.starts_with(' ') || linea.starts_with('\t') {
            continue;
        }
        let t = linea.trim_start();
        if t.is_empty() || t.starts_with('#') || t.starts_with('@') {
            continue;
        }
        if let Some(n) = clase_con_base_externa(linea) {
            externas.insert(n);
        } else if let Some(n) = nombre_def_col0(linea) {
            defs.push((n, i));
        }
    }
    if externas.is_empty() || defs.is_empty() {
        return Vec::new();
    }
    let mut fuera: Vec<(String, String)> = Vec::new();
    for (f, inicio) in &defs {
        let mut j = inicio + 1;
        while j < lineas.len() {
            let cuerpo = lineas[j];
            if !cuerpo.starts_with(' ') && !cuerpo.starts_with('\t') {
                let t = cuerpo.trim_start();
                if t.is_empty() || t.starts_with('#') || t.starts_with('@') {
                    j += 1;
                    continue;
                }
                break;
            }
            let t = cuerpo.trim_start();
            let es_retorno = t
                .strip_prefix("return")
                .is_some_and(|r| r.is_empty() || r.starts_with(|c: char| c.is_whitespace() || c == '('));
            if es_retorno {
                let ret = &t["return".len()..];
                for c in &externas {
                    if ret.contains(&format!("{c}("))
                        && !fuera.iter().any(|(x, y)| x == f && y == c)
                    {
                        fuera.push((f.clone(), c.clone()));
                    }
                }
            }
            j += 1;
        }
    }
    fuera
}

// -------------------------------------------------------------- detect: py

pub(crate) fn detect_py(
    root: &Path,
    py: &[String],
    out: &mut Findings,
    lector: &mut Lector,
) {
    let src_root = out.src_root.clone();
    let mut bare = Counter::new();
    let mut where_: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut objs = Counter::new();
    let mut methods = Counter::new();
    let mut proto = Counter::new();
    let mut puertas = Counter::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut by_file: HashMap<String, Vec<usize>> = HashMap::new();

    let pyproject = root.join("pyproject.toml");
    if pyproject.exists() {
        for (target, func) in pyproject_script_entries(&read(&pyproject)) {
            let rel = format!("{}.py", target.replace('.', "/"));
            if !root.join(&rel).exists() {
                continue;
            }
            let src = read(&root.join(&rel));
            match qualify_entrypoint(&rel, &src, func.as_deref(), "declared in [project.scripts]") {
                Some((q, why)) => add_entrypoint(&q, &why, out, &mut seen, &mut by_file),
                None => {
                    add_entrypoint(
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
                add_entrypoint(&rel, &why, out, &mut seen, &mut by_file);
            }
        }
    }

    // T-RUST-19Y, punto 3: lo que CI invoca en `.github/workflows/*.yml`
    // es raíz con comentario de origen. Entra el archivo entero: si
    // además tiene `__main__` con llamada nombrable, el pase de abajo lo
    // califica (la calificada desplaza al archivo en `add_entrypoint`).
    // Sin excepciones por área: si CI lo corre, es una entrada (aunque
    // viva bajo `scripts/` o `tests/`).
    for (rel, why) in workflow_roots(root) {
        // T-RUST-19AS: lo externo no da raíces aunque CI lo invoque: se
        // lee para resolver, pero no es entrada del proyecto.
        if under_external(&rel, &out.external) {
            continue;
        }
        add_entrypoint(&rel, &why, out, &mut seen, &mut by_file);
    }

    // Un solo recorrido y una sola lectura por archivo (T-OPT-11): los
    // tres pases por fuente (decoradores, arranque de proceso y fábricas
    // de plugin) comparten el mismo texto.
    for p in py {
        if is_aux(p, &src_root) {
            continue;
        }
        let src = lector.leer(p);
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
        // -- lo que de verdad arranca un proceso.
        //
        // La raíz es LO QUE ARRANCA, no el archivo: si el bloque `__main__`
        // (o `[project.scripts]`, o el arranque del servidor) llama a una
        // función definida en el propio archivo, la entrada se califica
        // (`a.py:main`) y el archivo sale de `dirs`; lo demás del archivo
        // vive solo si esa llamada lo alcanza. Sin llamada nombrable,
        // archivo entero como antes.
        let has_server = src.contains("uvicorn.run(")
            || src.contains(".run_forever(")
            || src.contains(".serve_forever(");
        let has_main =
            src.contains("__name__ == \"__main__\"") || src.contains("__name__ == '__main__'");
        if has_server || has_main {
            match qualify_entrypoint(p, &src, None, "declared in [project.scripts]") {
                Some((q, why)) => {
                    add_entrypoint(&q, &why, out, &mut seen, &mut by_file);
                }
                None => {
                    if has_server {
                        add_entrypoint(
                            p,
                            "starts a server (uvicorn.run / serve_forever)",
                            out,
                            &mut seen,
                            &mut by_file,
                        );
                    } else {
                        add_entrypoint(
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
        // T-RUST-19AR: fábricas de clases con base externa (posibles
        // puntos de carga del anfitrión): sugerencia comentada en el toml,
        // nunca raíz automática y nunca por nombre fijo.
        for (func, clase) in plugin_entry_candidates(&src) {
            out.plugin_candidates.push((
                format!("{p}:{func}"),
                format!("returns {clase}() (class with external base)"),
            ));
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

    // T-RUST-19O: la API pública de las librerías que publica el repo.
    detect_lib_entries(root, out, &mut seen, &mut by_file);
}

/// Una entrada de proceso/archivo, con la regla 18I: el archivo entero nunca
/// desplaza a una llamada calificada del mismo archivo (una calificada sí
/// mejora un archivo entero).
fn add_entrypoint(
    rel: &str,
    why: &str,
    out: &mut Findings,
    seen: &mut BTreeSet<String>,
    by_file: &mut HashMap<String, Vec<usize>>,
) {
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
}

// ------------------------------------------- detect: published library API
//
// T-RUST-19O, gemelo Python de T-RUST-19N (librería TS compilada): `--init`
// en librerías Python no declaraba la API pública como raíz. Caso:
// `github.com/PrefectHQ/fastmcp`: solo los archivos del CLI eran raíces y
// la librería salía DEAD.
//
// Punto 1: se leen de `pyproject.toml` los paquetes que se publican:
// `[project] name` (layout `src/` o plano), `hatch ... wheel.packages`,
// `setuptools` (`packages` o `packages.find`), `poetry.packages`,
// `uv.workspace.members` (cada miembro con su pyproject), y
// `[project.entry-points]` además de `[project.scripts]` (los scripts de los
// miembros también: la raíz ya leía solo los suyos).
// Punto 2: por paquete, raíz su `__init__.py` (y el de cada subpaquete con
// `__init__.py` propio) y lo que reexporta (`__all__` si lo define; si no,
// los nombres importados que no empiezan con `_`), con comentario. Los
// módulos planos no se declaran enteros (ver `declare_pkg_tree`).
// Punto 3: nombres (y archivos/dirs) con `_` inicial nunca son raíz.
// Punto 4: lo irresoluble va a `notes` (sale como comentario en el toml).
//
// El `__init__.py` como raíz de archivo alcanza por las aristas de import
// normales (medido en fixture: `from demo.mod import Cosa` + `__getattr__`
// perezoso + `TYPE_CHECKING` mantienen viva a `Cosa` y `huerfana` sigue
// DEAD). Las superficies `__init__.py:Nombre` siembran además los nombres
// definidos ahí; para los solo importados no siembran nada (el seed busca el
// símbolo en ese archivo) pero documentan la API en el toml.

/// Un import en un `__init__.py`: `spec` punteado (`""` = `from . import`),
/// `level` puntos (`0` = absoluto), nombres ligados.
struct InitImport {
    spec: String,
    level: usize,
    names: Vec<String>,
}

/// Imports de un `__init__.py` con su spec (`from .x import n`, `from .
/// import m`, `import a.b`). Sin `__future__` (directiva, no API).
fn init_imports(src: &str) -> Vec<InitImport> {
    let mut out = Vec::new();
    for st in init_statements(src) {
        if let Some(rest) = st.strip_prefix("from ") {
            if let Some((module, names)) = rest.split_once(" import ") {
                let module = module.trim();
                if module == "__future__" {
                    continue;
                }
                let dots = module.chars().take_while(|&c| c == '.').count();
                let (level, spec) = if dots > 0 {
                    (dots, module[dots..].to_string())
                } else {
                    (0, module.to_string())
                };
                let mut names_vec = Vec::new();
                let mut names_s = names.trim().to_string();
                if names_s.starts_with('(') && names_s.ends_with(')') {
                    names_s = names_s[1..names_s.len() - 1].to_string();
                }
                // T-RUST-19AF: `from x import *` no liga un nombre local,
                // pero sí reexporta (se resuelve contra el módulo citado en
                // `declare_pkg_tree`); viaja como `"*"` para distinguirlo
                // del import nombrado. (`from x import a, *` no es Python
                // válido, así que la estrella nunca convive con nombres.)
                if names_s.trim() == "*" {
                    out.push(InitImport {
                        spec,
                        level,
                        names: vec!["*".to_string()],
                    });
                    continue;
                }
                for item in split_top_commas(&names_s) {
                    let b = bound_name(&item);
                    if b.is_empty() || b == "*" {
                        continue;
                    }
                    names_vec.push(b);
                }
                if names_vec.is_empty() {
                    continue;
                }
                out.push(InitImport { spec, level, names: names_vec });
            }
            continue;
        }
        if let Some(rest) = st.strip_prefix("import ") {
            for item in split_top_commas(rest) {
                let parts: Vec<&str> = item.split_whitespace().collect();
                if parts.is_empty() {
                    continue;
                }
                // `import a.b [as c]`: el spec es la ruta; el ligado no es
                // un reexport nombrable (es el módulo): no da superficie.
                let spec = parts[0].to_string();
                if spec == "__future__" || spec.is_empty() {
                    continue;
                }
                out.push(InitImport { spec, level: 0, names: Vec::new() });
            }
            continue;
        }
    }
    out
}

/// Resuelve el spec de un import de `__init__.py` a archivo relativo:
/// relativo contra el paquete (`level` puntos), absoluto contra el propio
/// tope o contra otro paquete publicado conocido. `None` si no existe
/// (externo o namespace): se calla, no es raíz.
fn resolve_import_file(
    root: &Path,
    pkg_rel: &str,
    top: &str,
    known_tops: &std::collections::HashMap<String, String>,
    spec: &str,
    level: usize,
) -> Option<String> {
    let base: String = if level > 0 {
        let mut dir = pkg_rel.to_string();
        for _ in 1..level {
            dir = match dir.rfind('/') {
                Some(i) => dir[..i].to_string(),
                None => String::new(),
            };
        }
        if spec.is_empty() {
            return None;
        }
        normpath(&join_rel(&dir, &spec.replace('.', "/")))
    } else {
        let mut parts: Vec<&str> = spec.split('.').collect();
        if parts.is_empty() || parts[0].is_empty() {
            return None;
        }
        let dir = if parts[0] == top {
            parts.remove(0);
            // `from <top> import x`: x vive bajo el propio paquete (o es su
            // `__init__` cuando no queda resto).
            let pkg_top: String = pkg_rel.to_string();
            if parts.is_empty() {
                return Some(normpath(&join_rel(&pkg_top, "__init__.py")));
            }
            normpath(&join_rel(&pkg_top, &parts.join("/")))
        } else if let Some(known) = known_tops.get(parts[0]) {
            parts.remove(0);
            if parts.is_empty() {
                return Some(normpath(&join_rel(known, "__init__.py")));
            }
            normpath(&join_rel(known, &parts.join("/")))
        } else {
            return None;
        };
        dir
    };
    if root.join(format!("{base}.py")).is_file() {
        return Some(format!("{base}.py"));
    }
    if root.join(&base).join("__init__.py").is_file() {
        return Some(normpath(&join_rel(&base, "__init__.py")));
    }
    None
}

/// `def f`, `async def f` o `class C` a columna 0 (nada indentado).
/// Devuelve el nombre o `None` si la línea no abre una definición.
fn nombre_def_clase(linea: &str) -> Option<String> {
    let resto = linea
        .strip_prefix("def ")
        .or_else(|| linea.strip_prefix("class "))
        .or_else(|| {
            let r = linea.strip_prefix("async")?;
            let r = r.strip_prefix(|c: char| c.is_whitespace())?;
            r.strip_prefix("def ")
        })?;
    let nombre: String = resto
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let ok = matches!(nombre.chars().next(), Some(c) if c.is_ascii_alphabetic() || c == '_');
    if ok {
        Some(nombre)
    } else {
        None
    }
}

/// Definidos a nivel de módulo (T-RUST-19AF): `class`/`def` a columna 0,
/// con o sin decoradores encima. Solo la forma general del lenguaje: nada
/// indentado (ni bajo `if`, ni métodos, ni anidados) cuenta — fail-closed.
/// El escaneo salta strings triple-comilladas (con escapes y comillas
/// simples de una línea) para no leer ejemplos dentro de docstrings.
fn top_level_defined(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut triple: Option<char> = None;
    for linea in src.split('\n') {
        if triple.is_none() {
            if let Some(nombre) = nombre_def_clase(linea) {
                if is_public_name(&nombre) && !out.contains(&nombre) {
                    out.push(nombre);
                }
            }
        }
        // Avanza el estado de strings para la próxima línea.
        let cs: Vec<char> = linea.chars().collect();
        let mut i = 0;
        let mut simple: Option<char> = None;
        while i < cs.len() {
            let c = cs[i];
            if triple.is_none() && simple.is_none() && c == '#' {
                break; // comentario: nada más abre strings en esta línea
            }
            if c == '\\' {
                i += 2;
                continue;
            }
            if (c == '"' || c == '\'') && simple.is_none() {
                if i + 2 < cs.len() && cs[i + 1] == c && cs[i + 2] == c {
                    if triple == Some(c) {
                        triple = None;
                    } else if triple.is_none() {
                        triple = Some(c);
                    }
                    i += 3;
                    continue;
                }
                if triple.is_none() {
                    if simple == Some(c) {
                        simple = None;
                    } else {
                        simple = Some(c);
                    }
                }
            }
            i += 1;
        }
    }
    out
}

/// Nombres que aporta el fuente de un módulo citado por estrella
/// (T-RUST-19AF): su `__all__` si lo define; si no, sus públicos
/// (definidos a nivel de módulo más importados, sin `_` inicial).
fn star_names_from_src(src: &str) -> Vec<String> {
    let (all, importados) = init_public_names(src);
    if !all.is_empty() {
        return all;
    }
    let mut nombres = importados;
    for n in top_level_defined(src) {
        if !nombres.contains(&n) {
            nombres.push(n);
        }
    }
    nombres.sort();
    nombres
}

/// Un paquete publicado: dir relativo a la raíz, nombre para el `why`,
/// procedencia (`pyproject…` / `miembro/pyproject…`).
struct LibPkg {
    dir: String,
    dotted: String,
    origin: String,
}

fn is_ident(s: &str) -> bool {
    let mut cs = s.chars();
    match cs.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Punto 3: `_` inicial nunca es raíz por esto.
fn is_public_name(name: &str) -> bool {
    is_ident(name) && !name.starts_with('_')
}

/// Sentencias lógicas de un `__init__.py`: une continuaciones (`\` y
/// paréntesis/corchetes/llaves) y quita comentarios respetando strings
/// (incluso triples multilínea); `;` a profundidad 0 separa. El indentado
/// NO se filtra a propósito: el `__getattr__` perezoso (fastmcp, Scrapling)
/// y los bloques `if TYPE_CHECKING:` declaran la API con imports
/// indentados, y un `__init__.py` es declarativo (un import local a función
/// fuera de esos dos idiomas es ruido, fail-open documentado).
fn init_statements(src: &str) -> Vec<String> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth: usize = 0;
    let mut i = 0;
    let push = |cur: &mut String, out: &mut Vec<String>| {
        let s = cur.trim().to_string();
        if !s.is_empty() {
            out.push(s);
        }
        cur.clear();
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            let triple = i + 2 < chars.len() && chars[i + 1] == c && chars[i + 2] == c;
            if triple {
                cur.push(c);
                cur.push(c);
                cur.push(c);
                i += 3;
                while i < chars.len() {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        cur.push(chars[i]);
                        cur.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    cur.push(chars[i]);
                    if chars[i] == c
                        && i + 2 < chars.len()
                        && chars[i + 1] == c
                        && chars[i + 2] == c
                    {
                        cur.push(c);
                        cur.push(c);
                        i += 3;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            cur.push(c);
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] != '\n' {
                    cur.push(chars[i]);
                    cur.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if chars[i] == c {
                    cur.push(c);
                    i += 1;
                    break;
                }
                if chars[i] == '\n' {
                    // String simple cortado por salto: se cierra y el salto
                    // separa (como el escáner de decoradores).
                    push(&mut cur, &mut out);
                    i += 1;
                    break;
                }
                cur.push(chars[i]);
                i += 1;
            }
            continue;
        }
        if c == '\\' && i + 1 < chars.len() && chars[i + 1] == '\n' {
            i += 2;
            continue;
        }
        match c {
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                cur.push(c);
            }
            ';' if depth == 0 => push(&mut cur, &mut out),
            '\n' if depth == 0 => push(&mut cur, &mut out),
            _ => cur.push(c),
        }
        i += 1;
    }
    push(&mut cur, &mut out);
    out
}

/// Strings literales de un fragmento (`__all__ = [...]`): comilla simple o
/// doble, con escapes.
fn quoted_strings(s: &str) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' || c == '\'' {
            let mut v = String::new();
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    v.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if chars[i] == c {
                    i += 1;
                    break;
                }
                v.push(chars[i]);
                i += 1;
            }
            out.push(v);
        } else {
            i += 1;
        }
    }
    out
}

/// Parte por comas a profundidad 0 (los statements ya vienen balanceados).
fn split_top_commas(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth: usize = 0;
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if let Some(q) = quote {
            cur.push(c);
            if c == '\\' {
                if let Some(n) = it.next() {
                    cur.push(n);
                }
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                quote = Some(c);
                cur.push(c);
            }
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                cur.push(c);
            }
            ',' if depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// El nombre ligado por un item de import (`a` / `a as b`).
fn bound_name(item: &str) -> String {
    let parts: Vec<&str> = item.split_whitespace().collect();
    if parts.len() >= 3 && parts[parts.len() - 2] == "as" {
        parts[parts.len() - 1].to_string()
    } else if parts.len() == 1 && parts[0].contains('.') && !parts[0].contains('(') {
        // `import a.b` liga `a` (sin `as`).
        parts[0].split('.').next().unwrap_or("").to_string()
    } else {
        parts.first().unwrap_or(&"").to_string()
    }
}

/// `(nombres __all__, nombres importados)` de un `__init__.py`, ya sin `_`
/// inicial (punto 3). `__all__` manda cuando existe (con `=` o `+=`); si no,
/// los nombres ligados por `from…import` / `import` (con `as`, sin `*`).
pub(crate) fn init_public_names(src: &str) -> (Vec<String>, Vec<String>) {
    let mut all: Vec<String> = Vec::new();
    let mut imported: Vec<String> = Vec::new();
    let push = |v: &mut Vec<String>, n: String| {
        let n = n.trim().trim_matches(',').to_string();
        if is_public_name(&n) && !v.contains(&n) {
            v.push(n);
        }
    };
    for st in init_statements(src) {
        if let Some(rest) = st.strip_prefix("__all__") {
            let rest = rest.trim_start();
            let body = rest
                .strip_prefix("+=")
                .or_else(|| rest.strip_prefix('='));
            if let Some(list) = body {
                for n in quoted_strings(list) {
                    push(&mut all, n);
                }
            }
            continue;
        }
        if let Some(rest) = st.strip_prefix("from ") {
            if let Some((module, names)) = rest.split_once(" import ") {
                // `from __future__ import …` es directiva del compilador,
                // nunca API pública.
                if module.trim() == "__future__" {
                    continue;
                }
                let mut names = names.trim().to_string();
                if names.starts_with('(') && names.ends_with(')') {
                    names = names[1..names.len() - 1].to_string();
                }
                for item in split_top_commas(&names) {
                    let b = bound_name(&item);
                    if b.is_empty() || b == "*" {
                        continue;
                    }
                    push(&mut imported, b);
                }
            }
            continue;
        }
        if let Some(rest) = st.strip_prefix("import ") {
            for item in split_top_commas(rest) {
                let b = bound_name(&item);
                if !b.is_empty() {
                    push(&mut imported, b);
                }
            }
            continue;
        }
    }
    (all, imported)
}

// ------------------------------------------------- pyproject: qué se publica

fn toml_table<'a>(doc: &'a toml::Value, keys: &[&str]) -> Option<&'a toml::Table> {
    let mut v = doc;
    for k in keys {
        v = v.get(*k)?;
    }
    v.as_table()
}

fn toml_strs(v: &toml::Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn has_init(root: &Path, dir_rel: &str) -> bool {
    root.join(dir_rel).join("__init__.py").is_file()
}

/// Nombre de proyecto → nombre de módulo (`-` a `_`, más variante en
/// minúsculas): `fastmcp-slim` → `fastmcp_slim`.
fn project_name_candidates(name: &str) -> Vec<String> {
    let norm = name.replace('-', "_");
    let lower = norm.to_lowercase();
    if lower == norm { vec![norm] } else { vec![norm, lower] }
}

fn seg_hit(patterns: &[String], dotted: &str) -> bool {
    let text: Vec<char> = dotted.chars().collect();
    patterns.iter().any(|p| {
        seg_match(
            &p.chars().collect::<Vec<_>>(),
            &text,
        )
    })
}

/// Paquetes que un pyproject publica con base en `base_rel` (`""` = raíz).
/// Lo irresoluble va a `missing` (punto 4), no se calla.
fn base_published_pkgs(
    root: &Path,
    base_rel: &str,
    doc: &toml::Value,
    origin_base: &str,
    missing: &mut Vec<String>,
) -> Vec<LibPkg> {
    let mut out: Vec<LibPkg> = Vec::new();
    let mut seen_dir: BTreeSet<String> = BTreeSet::new();
    let mut emit = |dir: String, dotted: String, origin: String, out: &mut Vec<LibPkg>| {
        let dir = normpath(&dir);
        if seen_dir.insert(dir.clone()) {
            out.push(LibPkg { dir, dotted, origin });
        }
    };
    // [project] name, layout src/ o plano.
    if let Some(name) = doc
        .get("project")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
    {
        let mut ok = false;
        for cand in project_name_candidates(name) {
            for layout in [format!("src/{cand}"), cand.clone()] {
                let dir = normpath(&join_rel(base_rel, &layout));
                if has_init(root, &dir) {
                    let how = if layout.starts_with("src/") {
                        "src layout"
                    } else {
                        "flat layout"
                    };
                    emit(
                        dir,
                        cand.clone(),
                        format!("{origin_base} [project] name '{name}' ({how})"),
                        &mut out,
                    );
                    ok = true;
                    break;
                }
            }
            if ok {
                break;
            }
        }
        if !ok {
            missing.push(format!(
                "{origin_base} [project] name '{name}': no `__init__.py` under it (src/ nor flat): not declared"
            ));
        }
    }
    // [tool.hatch.build.targets.wheel] packages (rutas: `fastmcp`, `src/x`).
    if let Some(pkgs) = toml_table(doc, &["tool", "hatch", "build", "targets", "wheel"])
        .and_then(|t| t.get("packages"))
    {
        for entry in toml_strs(pkgs) {
            let dir = normpath(&join_rel(base_rel, &entry));
            if has_init(root, &dir) {
                emit(
                    dir,
                    entry.replace('/', "."),
                    format!("{origin_base} [tool.hatch.build.targets.wheel] packages"),
                    &mut out,
                );
            } else {
                missing.push(format!(
                    "{origin_base} [tool.hatch.build.targets.wheel] packages: '{entry}' has no `__init__.py`: not declared"
                ));
            }
        }
    }
    // [tool.setuptools] packages (punteados) o packages.find.
    if let Some(pkgs) = toml_table(doc, &["tool", "setuptools"]).and_then(|t| t.get("packages")) {
        if pkgs.is_array() {
            for dotted in toml_strs(pkgs) {
                let dir = normpath(&join_rel(base_rel, &dotted.replace('.', "/")));
                if has_init(root, &dir) {
                    emit(
                        dir,
                        dotted.clone(),
                        format!("{origin_base} [tool.setuptools] packages"),
                        &mut out,
                    );
                } else {
                    missing.push(format!(
                        "{origin_base} [tool.setuptools] packages: '{dotted}' has no `__init__.py`: not declared"
                    ));
                }
            }
        } else if let Some(find) = pkgs.as_table().and_then(|t| t.get("find")) {
            let map = find.as_table();
            let wheres = map
                .and_then(|t| t.get("where"))
                .map(toml_strs)
                .unwrap_or_else(|| vec![".".to_string()]);
            let include = map
                .and_then(|t| t.get("include"))
                .map(toml_strs)
                .unwrap_or_else(|| vec!["*".to_string()]);
            let exclude = map
                .and_then(|t| t.get("exclude"))
                .map(toml_strs)
                .unwrap_or_default();
            for w in wheres {
                let wrel = normpath(&join_rel(base_rel, &w));
                for (dir, dotted) in find_subpackages(root, &wrel) {
                    if seg_hit(&include, &dotted) && !seg_hit(&exclude, &dotted) {
                        emit(
                            dir,
                            dotted.clone(),
                            format!("{origin_base} [tool.setuptools] packages.find"),
                            &mut out,
                        );
                    }
                }
            }
        }
    }
    // [tool.poetry] packages ({include, from} o string).
    if let Some(arr) = toml_table(doc, &["tool", "poetry"])
        .and_then(|t| t.get("packages"))
        .and_then(|v| v.as_array())
    {
        for item in arr {
            let (include, from) = match item {
                toml::Value::String(s) => (s.clone(), String::new()),
                toml::Value::Table(t) => (
                    t.get("include")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    t.get("from")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                ),
                _ => continue,
            };
            if include.is_empty() {
                continue;
            }
            let dir = normpath(&join_rel(base_rel, &join_rel(&from, &include)));
            if has_init(root, &dir) {
                emit(
                    dir,
                    include.replace('/', "."),
                    format!("{origin_base} [tool.poetry] packages"),
                    &mut out,
                );
            } else {
                missing.push(format!(
                    "{origin_base} [tool.poetry] packages: '{include}' has no `__init__.py`: not declared"
                ));
            }
        }
    }
    out
}

/// Subpaquetes bajo `wrel`: dirs con `__init__.py` (recursivo, ordenado),
/// con su nombre punteado relativo a `wrel`. Los dirs sin `__init__` se
/// atraviesan (namespaces), como `find_packages`.
fn find_subpackages(root: &Path, wrel: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![wrel.to_string()];
    while let Some(dir) = stack.pop() {
        let abs = if dir.is_empty() {
            root.to_path_buf()
        } else {
            root.join(&dir)
        };
        let mut names: Vec<String> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&abs) {
            for e in rd.flatten() {
                names.push(e.file_name().to_string_lossy().into_owned());
            }
        }
        names.sort();
        for n in names {
            if n.starts_with('.') {
                continue;
            }
            let rel = normpath(&join_rel(&dir, &n));
            if !root.join(&rel).is_dir() {
                continue;
            }
            if root.join(&rel).join("__init__.py").is_file() {
                let dotted = if wrel.is_empty() || wrel == "." {
                    rel.replace('/', ".")
                } else {
                    rel.strip_prefix(&format!("{wrel}/"))
                        .unwrap_or(&rel)
                        .replace('/', ".")
                };
                out.push((rel.clone(), dotted));
            }
            stack.push(rel);
        }
    }
    out.sort();
    out
}

/// Miembros del workspace uv con pyproject propio (ordenados).
fn workspace_member_dirs(root: &Path, doc: &toml::Value) -> Vec<String> {
    let mut patterns: Vec<String> = Vec::new();
    if let Some(arr) = doc
        .get("tool")
        .and_then(|t| t.get("uv"))
        .and_then(|u| u.get("workspace"))
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
    {
        for i in arr {
            if let Some(s) = i.as_str() {
                patterns.push(s.to_string());
            }
        }
    }
    let mut dirs: Vec<String> = Vec::new();
    for pat in patterns {
        let mut hits = glob_rel(root, &pat);
        hits.sort();
        for hit in hits {
            if root.join(&hit).is_dir()
                && root.join(&hit).join("pyproject.toml").is_file()
                && !dirs.contains(&hit)
            {
                dirs.push(hit);
            }
        }
    }
    dirs.sort();
    dirs
}

/// `mod:func` de consola: `None` si malformado; sin `:` solo vale para
/// entry-points (los scripts exigen callable, como antes).
fn parse_console_target(s: &str, colon_optional: bool) -> Option<(String, Option<String>)> {
    match s.split_once(':') {
        Some((m, f)) => {
            if m.is_empty()
                || !m
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                || f.is_empty()
                || !f.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return None;
            }
            Some((m.to_string(), Some(f.to_string())))
        }
        None => {
            if !colon_optional
                || s.is_empty()
                || !s
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
            {
                return None;
            }
            Some((s.to_string(), None))
        }
    }
}

/// Objetivos de consola de un pyproject vía TOML: `[project.scripts]` más
/// cada grupo de `[project.entry-points]`. (Los scripts de la raíz los sigue
/// leyendo el escáner textual de antes, sin cambios.)
fn toml_console_targets(doc: &toml::Value) -> Vec<(String, Option<String>, String)> {
    let mut out = Vec::new();
    if let Some(scripts) = doc
        .get("project")
        .and_then(|p| p.get("scripts"))
        .and_then(|v| v.as_table())
    {
        let mut names: Vec<&String> = scripts.keys().collect();
        names.sort();
        for n in names {
            if let Some(s) = scripts[n].as_str() {
                if let Some((m, f)) = parse_console_target(s, false) {
                    out.push((m, f, "declared in [project.scripts]".to_string()));
                }
            }
        }
    }
    if let Some(groups) = doc
        .get("project")
        .and_then(|p| p.get("entry-points"))
        .and_then(|v| v.as_table())
    {
        let mut gnames: Vec<&String> = groups.keys().collect();
        gnames.sort();
        for g in gnames {
            if let Some(table) = groups[g].as_table() {
                let mut names: Vec<&String> = table.keys().collect();
                names.sort();
                for n in names {
                    if let Some(s) = table[n].as_str() {
                        if let Some((m, f)) = parse_console_target(s, true) {
                            out.push((m, f, format!("declared in [project.entry-points] '{g}'")));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Inserción de la fase lib (T-RUST-19O): solo agrega, nunca desplaza. La
/// raíz archivo (`__init__.py`, módulos) convive con los nombres
/// reexportados (`__init__.py:Nombre`); y una raíz archivo de lib nunca
/// pisa una entrada de proceso (la precisión 18I manda).
fn add_lib_entrypoint(
    rel: &str,
    why: &str,
    out: &mut Findings,
    seen: &mut BTreeSet<String>,
    by_file: &mut HashMap<String, Vec<usize>>,
) {
    if !seen.insert(rel.to_string()) {
        return;
    }
    let file = entry_file(rel).to_string();
    match by_file.get(&file) {
        None => {
            by_file.insert(file, vec![out.entrypoints.len()]);
            out.entrypoints.push((rel.to_string(), why.to_string()));
        }
        Some(pos) => {
            if pos.iter().any(|&i| out.entrypoints[i].0 == rel) {
                return;
            }
            if rel.contains(':') {
                let mut v = pos.clone();
                v.push(out.entrypoints.len());
                by_file.insert(file, v);
                out.entrypoints.push((rel.to_string(), why.to_string()));
            }
        }
    }
}

/// Declara el `__init__.py` de un paquete y lo que reexporta:
/// `__init__.py:Nombre` a `[surfaces]` más `archivo:Nombre` donde el
/// `__init__` lo importa (el seed siembra el símbolo donde está definido;
/// el `__init__:Nombre` solo documenta cuando es puro import). Recursa en
/// subpaquetes con `__init__.py` propio. Los módulos planos no se declaran
/// enteros: medido en FreeHand, declarar `tui.py` entero revive `confirm`
/// y rompe la aceptación 3 (19G); si el módulo provee lo reexportado, sus
/// nombres igual quedan como raíz vía la superficie. Nada con `_` inicial
/// (punto 3).
#[allow(clippy::too_many_arguments)]
fn declare_pkg_tree(
    root: &Path,
    pkg_rel: &str,
    dotted: &str,
    origin: &str,
    top: &str,
    known_tops: &std::collections::HashMap<String, String>,
    out: &mut Findings,
    seen: &mut BTreeSet<String>,
    by_file: &mut HashMap<String, Vec<usize>>,
) {
    let init_rel = join_rel(pkg_rel, "__init__.py");
    let src = read(&root.join(&init_rel));
    let (all, imported) = init_public_names(&src);
    let (public, via_all) = if all.is_empty() {
        (imported, false)
    } else {
        (all, true)
    };
    // T-RUST-19AF: estrellas del propio init (`from .x import *`): lo del
    // módulo citado (`__all__` si lo define; si no, los públicos). Cada una
    // guarda su archivo resuelto para la semilla `archivo:Nombre` de abajo.
    // La semilla se guarda AUNQUE el nombre ya esté en `public` (el `__all__`
    // propio del init declara la superficie pero no siembra dónde está
    // definido; sin semilla el símbolo sigue DEAD — M-710). Solo se
    // desduplica entre estrellas. `from . import *` (spec vacío) no resuelve
    // y se calla, igual que el import irresoluble.
    let mut estrellas: Vec<(String, String, String)> = Vec::new();
    for imp in init_imports(&src) {
        if imp.spec.is_empty() || !imp.names.iter().any(|n| n == "*") {
            continue;
        }
        let Some(archivo) =
            resolve_import_file(root, pkg_rel, top, known_tops, &imp.spec, imp.level)
        else {
            continue;
        };
        let nombres = star_names_from_src(&read(&root.join(&archivo)));
        for n in nombres {
            if !estrellas.iter().any(|(x, _, _)| x == &n) {
                estrellas.push((n, archivo.clone(), imp.spec.clone()));
            }
        }
    }
    let mut mostrados = public.clone();
    for (n, _, _) in &estrellas {
        mostrados.push(n.clone());
    }
    let shown = if mostrados.len() <= 10 {
        mostrados.join(", ")
    } else {
        format!(
            "{} … and {} more",
            mostrados[..10].join(", "),
            mostrados.len() - 10
        )
    };
    let why_init = if mostrados.is_empty() {
        format!("public API of published package '{dotted}' ({origin}): no public re-exports found")
    } else {
        format!("public API of published package '{dotted}' ({origin}): re-exports {shown}")
    };
    add_lib_entrypoint(&init_rel, &why_init, out, seen, by_file);
    for n in &public {
        let why = if via_all {
            format!("re-exported by {init_rel} (__all__ of published package '{dotted}')")
        } else {
            format!("re-exported by {init_rel} (imported name: no __all__ in {init_rel})")
        };
        add_lib_entrypoint(&format!("{init_rel}:{n}"), &why, out, seen, by_file);
    }
    // Lo importado por el `__init__`, sembrado donde está definido: el seed
    // `archivo:Nombre` revive el símbolo aunque la arista de import no
    // resuelva (cadenas perezosas, namespaces). Sin `_` inicial (punto 3);
    // lo irresoluble (externo) se calla.
    for imp in init_imports(&src) {
        if imp.spec.is_empty() {
            continue;
        }
        let Some(file) = resolve_import_file(root, pkg_rel, top, known_tops, &imp.spec, imp.level)
        else {
            continue;
        };
        for n in &imp.names {
            if !is_public_name(n) {
                continue;
            }
            add_lib_entrypoint(
                &format!("{file}:{n}"),
                &format!("provides re-exported '{n}' to {init_rel} (imported from '{}')", imp.spec),
                out,
                seen,
                by_file,
            );
        }
    }
    // T-RUST-19AF: lo traído por estrella, declarado y sembrado igual que el
    // import nombrado: superficie `__init__:Nombre` (no-op si el `__all__`
    // propio ya la declaró) más semilla `archivo:Nombre` donde está definido
    // (la que revive el símbolo — M-710). Sin estrellas el bloque es vacío
    // y la salida no se mueve.
    for (n, archivo, spec) in &estrellas {
        add_lib_entrypoint(
            &format!("{init_rel}:{n}"),
            &format!("re-exported by {init_rel} (star import from '{spec}')"),
            out,
            seen,
            by_file,
        );
        add_lib_entrypoint(
            &format!("{archivo}:{n}"),
            &format!("provides re-exported '{n}' to {init_rel} (star import from '{spec}')"),
            out,
            seen,
            by_file,
        );
    }
    let mut names: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root.join(pkg_rel)) {
        for e in rd.flatten() {
            names.push(e.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort();
    for n in names {
        if n.starts_with('_') || n.starts_with('.') {
            continue;
        }
        let rel = join_rel(pkg_rel, &n);
        // Solo subpaquetes con `__init__.py` propio (su `__init__` es la
        // raíz, no sus módulos): el resto del árbol no es API declarada.
        if root.join(&rel).is_dir() && root.join(&rel).join("__init__.py").is_file() {
            declare_pkg_tree(
                root,
                &normpath(&rel),
                &format!("{dotted}.{n}"),
                origin,
                top,
                known_tops,
                out,
                seen,
                by_file,
            );
        }
    }
}

/// Punto 1+2 del ticket: paquetes publicados (raíz + miembros uv) y sus
/// puntos de consola; punto 4: lo irresoluble a `notes`.
pub(crate) fn detect_lib_entries(
    root: &Path,
    out: &mut Findings,
    seen: &mut BTreeSet<String>,
    by_file: &mut HashMap<String, Vec<usize>>,
) {
    let read_doc = |base_rel: &str| -> Option<toml::Value> {
        let p = if base_rel.is_empty() {
            root.join("pyproject.toml")
        } else {
            root.join(base_rel).join("pyproject.toml")
        };
        std::fs::read_to_string(p)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
    };
    let Some(root_doc) = read_doc("") else {
        return;
    };
    let mut bases = vec![String::new()];
    for m in workspace_member_dirs(root, &root_doc) {
        if !bases.contains(&m) {
            bases.push(m);
        }
    }
    // Pre-pase: paquetes de todas las bases, para que los imports absolutos
    // cruzados entre miembros resuelvan (`known_tops` global).
    let mut per_base: Vec<(String, toml::Value, String, Vec<LibPkg>, Vec<String>)> = Vec::new();
    let mut known_tops: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for base in &bases {
        let doc = if base.is_empty() {
            root_doc.clone()
        } else {
            match read_doc(base) {
                Some(d) => d,
                None => continue,
            }
        };
        let origin_base = if base.is_empty() {
            "pyproject".to_string()
        } else {
            format!("{base}/pyproject")
        };
        let mut missing: Vec<String> = Vec::new();
        let pkgs = base_published_pkgs(root, base, &doc, &origin_base, &mut missing);
        for pkg in &pkgs {
            let top_name = pkg.dotted.split('.').next().unwrap_or("").to_string();
            if !top_name.is_empty() {
                known_tops.entry(top_name).or_insert_with(|| pkg.dir.clone());
            }
        }
        per_base.push((base.clone(), doc, origin_base, pkgs, missing));
    }
    for (base, doc, origin_base, pkgs, missing) in &per_base {
        for (module, func, origin) in toml_console_targets(&doc) {
            if base.is_empty() && origin == "declared in [project.scripts]" {
                // Los scripts de la raíz ya los leyó el escáner textual.
                continue;
            }
            let origin = if base.is_empty() {
                origin
            } else {
                origin.replacen("[project.", &format!("{base}/pyproject [project."), 1)
            };
            let rel = normpath(&join_rel(base, &format!("{}.py", module.replace('.', "/"))));
            if !root.join(&rel).is_file() {
                continue;
            }
            let src = read(&root.join(&rel));
            match qualify_entrypoint(&rel, &src, func.as_deref(), &origin) {
                Some((q, why)) => add_entrypoint(&q, &why, out, seen, by_file),
                None => add_entrypoint(&rel, &origin, out, seen, by_file),
            }
        }
        for pkg in pkgs {
            let top_name = pkg.dotted.split('.').next().unwrap_or("");
            declare_pkg_tree(
                root,
                &pkg.dir,
                &pkg.dotted,
                &pkg.origin,
                top_name,
                &known_tops,
                out,
                seen,
                by_file,
            );
        }
        out.notes.extend(missing.iter().cloned());
    }
}

#[cfg(test)]
mod tests_19o {
    use super::*;
    use std::path::PathBuf;

    fn mktree(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcview-19o-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wfile(dir: &Path, rel: &str, content: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    fn lib_entries(dir: &Path) -> (Vec<(String, String)>, Vec<String>) {
        let mut out = Findings::default();
        let mut seen = BTreeSet::new();
        let mut by_file: HashMap<String, Vec<usize>> = HashMap::new();
        detect_lib_entries(dir, &mut out, &mut seen, &mut by_file);
        (out.entrypoints, out.notes)
    }

    fn rels(entries: &[(String, String)]) -> Vec<&str> {
        entries.iter().map(|(r, _)| r.as_str()).collect()
    }

    fn why_of<'a>(entries: &'a [(String, String)], rel: &str) -> &'a str {
        entries
            .iter()
            .find(|(r, _)| r == rel)
            .map(|(_, w)| w.as_str())
            .unwrap_or_else(|| panic!("falta {rel} en {entries:?}"))
    }

    #[test]
    fn src_layout_con_all() {
        // Candado 1: paquete `src/` con `__all__`.
        let dir = mktree("srcall");
        wfile(&dir, "pyproject.toml", "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n");
        wfile(
            &dir,
            "src/demo/__init__.py",
            "from demo.mod import Cosa\n\n__all__ = [\"Cosa\"]\n\ndef _priv():\n    return 1\n",
        );
        wfile(&dir, "src/demo/mod.py", "class Cosa:\n    pass\n");
        wfile(&dir, "src/demo/_oculto.py", "X = 1\n");
        wfile(&dir, "src/demo/sub/__init__.py", "__all__ = [\"S\"]\n");
        let (entries, _) = lib_entries(&dir);
        let r = rels(&entries);
        assert!(r.contains(&"src/demo/__init__.py"), "init raíz: {r:?}");
        assert!(
            r.contains(&"src/demo/__init__.py:Cosa"),
            "reexport con __all__: {r:?}"
        );
        assert!(
            why_of(&entries, "src/demo/__init__.py:Cosa").contains("__all__"),
            "procedencia __all__"
        );
        assert!(
            !r.contains(&"src/demo/mod.py"),
            "el módulo plano no es raíz entera: {r:?}"
        );
        assert!(
            r.contains(&"src/demo/sub/__init__.py"),
            "el subpaquete declara su init: {r:?}"
        );
        assert!(
            r.contains(&"src/demo/sub/__init__.py:S"),
            "reexport del subpaquete: {r:?}"
        );
        assert!(
            why_of(&entries, "src/demo/sub/__init__.py").contains("[project] name"),
            "procedencia en el subpaquete"
        );
        assert!(
            !r.iter().any(|x| x.contains("_priv") || x.contains("_oculto")),
            "nada con _ inicial: {r:?}"
        );
    }

    #[test]
    fn plano_sin_all_con_reexports() {
        // Candado 2: paquete plano sin `__all__`, con reexports.
        let dir = mktree("flat");
        wfile(&dir, "pyproject.toml", "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n");
        wfile(
            &dir,
            "demo/__init__.py",
            "from demo.sub import Cosa as Cosa\nfrom demo import _oculto\nimport demo.otro\n",
        );
        wfile(&dir, "demo/sub.py", "class Cosa:\n    pass\n");
        wfile(&dir, "demo/otro.py", "Y = 2\n");
        wfile(&dir, "demo/_oculto.py", "X = 1\n");
        let (entries, _) = lib_entries(&dir);
        let r = rels(&entries);
        assert!(r.contains(&"demo/__init__.py"), "init raíz: {r:?}");
        assert!(
            r.contains(&"demo/__init__.py:Cosa"),
            "importado sin __all__: {r:?}"
        );
        assert!(
            why_of(&entries, "demo/__init__.py:Cosa").contains("no __all__"),
            "procedencia sin __all__"
        );
        assert!(
            !r.contains(&"demo/sub.py"),
            "el módulo plano no es raíz entera: {r:?}"
        );
        assert!(
            !r.contains(&"demo/otro.py"),
            "otro tampoco: {r:?}"
        );
        assert!(
            !r.iter().any(|x| x.contains("_oculto")),
            "módulo _oculto fuera: {r:?}"
        );
    }

    #[test]
    fn hatch_packages() {
        // Candado 3: `[tool.hatch.build.targets.wheel] packages`.
        let dir = mktree("hatch");
        wfile(
            &dir,
            "pyproject.toml",
            "[project]\nname = \"otro\"\nversion = \"0.1.0\"\n\n[tool.hatch.build.targets.wheel]\npackages = [\"libq\"]\n",
        );
        wfile(&dir, "libq/__init__.py", "from libq.mod import Cosa\n");
        wfile(&dir, "libq/mod.py", "class Cosa:\n    pass\n");
        let (entries, notes) = lib_entries(&dir);
        let r = rels(&entries);
        assert!(r.contains(&"libq/__init__.py"), "hatch resuelve: {r:?}");
        assert!(
            why_of(&entries, "libq/__init__.py").contains("hatch"),
            "procedencia hatch"
        );
        assert!(
            r.contains(&"libq/__init__.py:Cosa"),
            "reexport sin __all__: {r:?}"
        );
        assert!(
            notes.iter().any(|n| n.contains("'otro'")),
            "el nombre que no resuelve se dice: {notes:?}"
        );
    }

    #[test]
    fn uv_workspace_dos_miembros() {
        // Candado 4: workspace uv con 2 miembros, cada uno con su pyproject.
        let dir = mktree("uvws");
        wfile(
            &dir,
            "pyproject.toml",
            "[project]\nname = \"meta\"\nversion = \"0.1.0\"\n\n[tool.uv.workspace]\nmembers = [\"a\", \"b\"]\n",
        );
        wfile(&dir, "a/pyproject.toml", "[project]\nname = \"pa\"\nversion = \"0.1.0\"\n");
        wfile(&dir, "a/pa/__init__.py", "__all__ = [\"A\"]\n");
        wfile(&dir, "b/pyproject.toml", "[project]\nname = \"pb\"\nversion = \"0.1.0\"\n");
        wfile(&dir, "b/pb/__init__.py", "__all__ = [\"B\"]\n");
        let (entries, notes) = lib_entries(&dir);
        let r = rels(&entries);
        assert!(r.contains(&"a/pa/__init__.py"), "miembro a: {r:?}");
        assert!(r.contains(&"b/pb/__init__.py"), "miembro b: {r:?}");
        assert!(r.contains(&"a/pa/__init__.py:A"), "API de a: {r:?}");
        assert!(r.contains(&"b/pb/__init__.py:B"), "API de b: {r:?}");
        assert!(
            why_of(&entries, "a/pa/__init__.py").contains("a/pyproject"),
            "procedencia del miembro"
        );
        assert!(
            notes.iter().any(|n| n.contains("'meta'")),
            "la raíz meta sin paquete se dice: {notes:?}"
        );
    }

    #[test]
    fn privada_nunca_es_raiz() {
        // Candado 5 (unidad): `_` inicial nunca se declara, ni el nombre ni
        // el módulo. El DEAD de verdad se afirma en crates/cli/tests/init.rs.
        let dir = mktree("priv");
        wfile(&dir, "pyproject.toml", "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n");
        wfile(
            &dir,
            "demo/__init__.py",
            "from demo._priv import _cosa\nfrom demo.mod import Cosa\n__all__ = [\"Cosa\", \"_cosa\"]\n",
        );
        wfile(&dir, "demo/mod.py", "class Cosa:\n    pass\n");
        wfile(&dir, "demo/_priv.py", "def _cosa():\n    return 1\n");
        let (entries, _) = lib_entries(&dir);
        let r = rels(&entries);
        let has_private = r.iter().any(|x| {
            let file = x.rsplit_once(':').map(|(f, _)| f).unwrap_or(x);
            if file
                .split('/')
                .any(|seg| seg.starts_with('_') && seg != "__init__.py")
            {
                return true;
            }
            x.rsplit(':').next().unwrap_or("").starts_with('_')
        });
        assert!(!has_private, "nada con _ inicial: {r:?}");
        assert!(
            !r.contains(&"demo/__init__.py:_cosa"),
            "ni siquiera vía __all__: {r:?}"
        );
    }

    #[test]
    fn entry_points() {
        // Candado 6: `[project.entry-points]` califica como `[project.scripts]`.
        let dir = mktree("entrypoints");
        wfile(
            &dir,
            "pyproject.toml",
            "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[project.entry-points.grupo]\nhook = \"pkg.mod:arranca\"\n",
        );
        wfile(&dir, "demo/__init__.py", "X = 1\n");
        wfile(&dir, "pkg/mod.py", "def arranca():\n    return 1\n");
        let (entries, _) = lib_entries(&dir);
        let r = rels(&entries);
        assert!(r.contains(&"pkg/mod.py:arranca"), "entry-point califica: {r:?}");
        assert!(
            why_of(&entries, "pkg/mod.py:arranca").contains("[project.entry-points] 'grupo'"),
            "procedencia del grupo"
        );
    }

    #[test]
    fn all_manda_sobre_type_checking_y_getattr() {
        // El idioma real (fastmcp/Scrapling): `__all__` + imports en
        // `TYPE_CHECKING` y en `__getattr__` perezoso.
        let src = "from demo.base import Base as Base\n\nif TYPE_CHECKING:\n    from demo.mod import Cosa as Cosa\n\ndef __getattr__(name):\n    if name == \"Cosa\":\n        from demo.mod import Cosa\n        return Cosa\n\n__all__ = [\"Base\", \"Cosa\"]\n";
        let (all, _) = init_public_names(src);
        assert_eq!(all, vec!["Base".to_string(), "Cosa".to_string()]);
        // Sin `__all__`: cuentan los tres idiomas (incluido el indentado).
        let src2 = "from demo.base import Base as Base\n\nif TYPE_CHECKING:\n    from demo.mod import Cosa as Cosa\n";
        let (all2, imported) = init_public_names(src2);
        assert!(all2.is_empty());
        assert_eq!(imported, vec!["Base".to_string(), "Cosa".to_string()]);
        // `+=`, alias, `*` fuera, `_` fuera.
        let (all3, _) = init_public_names("__all__ = [\"A\"]\n__all__ += ['B', \"_c\"]\nfrom x import *\n");
        assert_eq!(all3, vec!["A".to_string(), "B".to_string()]);
    }
}

#[cfg(test)]
mod tests_19af {
    use super::*;
    use std::path::PathBuf;

    fn mktree(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mcview-19af-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wfile(dir: &Path, rel: &str, content: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, content).unwrap();
    }

    fn lib_entries(dir: &Path) -> Vec<String> {
        let mut out = Findings::default();
        let mut seen = BTreeSet::new();
        let mut by_file: HashMap<String, Vec<usize>> = HashMap::new();
        detect_lib_entries(dir, &mut out, &mut seen, &mut by_file);
        out.entrypoints.into_iter().map(|(r, _)| r).collect()
    }

    #[test]
    fn estrella_con_all_trae_lo_listado() {
        // `from ._exc import *` trae el `__all__` del citado (relativo);
        // superficie en el init más semilla donde está definido.
        let dir = mktree("all");
        wfile(
            &dir,
            "pyproject.toml",
            "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        wfile(&dir, "demo/__init__.py", "from ._exc import *\n");
        wfile(
            &dir,
            "demo/_exc.py",
            "class FallaCritica:\n    pass\n\ndef _secreta():\n    return 1\n\n__all__ = [\"FallaCritica\", \"_secreta\"]\n",
        );
        let r = lib_entries(&dir);
        assert!(
            r.contains(&"demo/__init__.py:FallaCritica".to_string()),
            "superficie de la estrella: {r:?}"
        );
        assert!(
            r.contains(&"demo/_exc.py:FallaCritica".to_string()),
            "semilla donde está definido: {r:?}"
        );
        assert!(
            !r.iter().any(|x| x.contains("_secreta")),
            "ni siquiera vía __all__ va lo con `_`: {r:?}"
        );
    }

    #[test]
    fn estrella_sin_all_trae_solo_publicos() {
        // Sin `__all__`: definidos a nivel de módulo más importados, sin
        // `_`; nada anidado ni de docstrings; la estrella a lo inexistente
        // se calla (fail-open).
        let dir = mktree("sinall");
        wfile(
            &dir,
            "pyproject.toml",
            "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        wfile(
            &dir,
            "demo/__init__.py",
            "from demo._otro import *\nfrom demo._nada import *\n",
        );
        wfile(
            &dir,
            "demo/_otro.py",
            "\"\"\"Doc con ejemplo:\n\ndef falso():\n    pass\n\"\"\"\nfrom demo.base import Ayuda as Ayuda\n\nclass ServicioPublico:\n    def metodo(self):\n        def anidado():\n            return 1\n        return anidado()\n\nasync def atiende():\n    return 2\n\ndef _ayuda():\n    return 3\n\n@deco\ndef con_deco():\n    return 4\n\nif True:\n    def condicional():\n        return 5\n",
        );
        wfile(&dir, "demo/base.py", "class Ayuda:\n    pass\n");
        let r = lib_entries(&dir);
        for n in ["ServicioPublico", "atiende", "con_deco", "Ayuda"] {
            assert!(
                r.contains(&format!("demo/__init__.py:{n}")),
                "superficie {n}: {r:?}"
            );
            assert!(
                r.contains(&format!("demo/_otro.py:{n}")),
                "semilla {n}: {r:?}"
            );
        }
        for n in ["_ayuda", "falso", "anidado", "condicional", "metodo"] {
            assert!(
                !r.iter().any(|x| x.ends_with(&format!(":{n}"))),
                "{n} fuera: {r:?}"
            );
        }
    }

    #[test]
    fn definidos_nivel_modulo_formas() {
        // Formas generales del lenguaje: `async def`, decoradores,
        // herencia; fuera: indentados, comentarios y strings.
        let src = "import os\n\n@deco(arg=1)\nclass C(Base):\n    pass\n\nasync def f():\n    pass\n\n# def fantasma():\n    pass\n\nx = \"\"\"def fantasma2():\"\"\"\n";
        assert_eq!(
            top_level_defined(src),
            vec!["C".to_string(), "f".to_string()]
        );
        assert!(top_level_defined("").is_empty());
    }

    #[test]
    fn estrella_doble_all_con_base_externa() {
        // M-710 candado 1: el init declara su propio `__all__` con X y el
        // citado también; X hereda de una base externa. La semilla debe
        // existir aunque la superficie ya la cubra el `__all__` propio.
        let dir = mktree("dobleall");
        wfile(
            &dir,
            "pyproject.toml",
            "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        wfile(
            &dir,
            "demo/__init__.py",
            "from ._m import *\n__all__ = [\"X\"]\n",
        );
        wfile(
            &dir,
            "demo/_m.py",
            "from demo.base import Base\n__all__ = [\"X\"]\nclass X(Base):\n    pass\n",
        );
        wfile(&dir, "demo/base.py", "class Base:\n    pass\n");
        let r = lib_entries(&dir);
        assert!(
            r.contains(&"demo/__init__.py:X".to_string()),
            "superficie: {r:?}"
        );
        assert!(
            r.contains(&"demo/_m.py:X".to_string()),
            "semilla aunque el __all__ propio ya cubre: {r:?}"
        );
    }

    #[test]
    fn estrella_doble_all_herencia_mismo_modulo() {
        // M-710 candado 2: X subclase de otra clase del mismo `_m`.
        let dir = mktree("herencia");
        wfile(
            &dir,
            "pyproject.toml",
            "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        wfile(
            &dir,
            "demo/__init__.py",
            "from ._m import *\n__all__ = [\"X\"]\n",
        );
        wfile(
            &dir,
            "demo/_m.py",
            "__all__ = [\"X\"]\nclass Base:\n    pass\nclass X(Base):\n    pass\n",
        );
        let r = lib_entries(&dir);
        assert!(
            r.contains(&"demo/__init__.py:X".to_string()),
            "superficie: {r:?}"
        );
        assert!(
            r.contains(&"demo/_m.py:X".to_string()),
            "semilla con herencia en el mismo módulo: {r:?}"
        );
    }

    #[test]
    fn estrella_varias_lineas_cada_una_reexporta() {
        // M-710 candado 3: varias estrellas seguidas, cada una lo suyo.
        let dir = mktree("multiestrella");
        wfile(
            &dir,
            "pyproject.toml",
            "[project]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        wfile(
            &dir,
            "demo/__init__.py",
            "from ._a import *\nfrom ._b import *\n",
        );
        wfile(
            &dir,
            "demo/_a.py",
            "__all__ = [\"A\"]\nclass A:\n    pass\n",
        );
        wfile(
            &dir,
            "demo/_b.py",
            "__all__ = [\"B\"]\nclass B:\n    pass\n",
        );
        let r = lib_entries(&dir);
        for (f, n) in [("demo/_a.py", "A"), ("demo/_b.py", "B")] {
            assert!(
                r.contains(&format!("demo/__init__.py:{n}")),
                "superficie {n}: {r:?}"
            );
            assert!(
                r.contains(&format!("{f}:{n}")),
                "semilla {n} en {f}: {r:?}"
            );
        }
    }
}

#[cfg(test)]
mod tests_19ar {
    use super::*;

    const ENCHUFE: &str = "import host\nclass P(host.Base):\n    def init(self):\n        return 1\ndef PLUGIN_ENTRY():\n    return P()\n";

    #[test]
    fn fabrica_de_clase_externa_es_candidata() {
        assert_eq!(
            plugin_entry_candidates(ENCHUFE),
            vec![("PLUGIN_ENTRY".to_owned(), "P".to_owned())],
            "forma PLUGIN_ENTRY sin nombres fijos"
        );
    }

    #[test]
    fn fabrica_de_clase_interna_no_es_candidata() {
        let src = "from paq.base import Base\nclass Q(Base):\n    def init(self):\n        return 2\ndef fabrica():\n    return Q()\n";
        assert!(
            plugin_entry_candidates(src).is_empty(),
            "base propia: sin cambio"
        );
    }

    #[test]
    fn metodo_que_devuelve_no_es_candidato() {
        let src = "import host\nclass P(host.Base):\n    def fabrica(self):\n        return P()\n";
        assert!(
            plugin_entry_candidates(src).is_empty(),
            "el punto de carga es función de módulo, no método"
        );
    }

    #[test]
    fn sin_fabrica_no_hay_candidatas() {
        let src = "import host\nclass P(host.Base):\n    def init(self):\n        return 1\n";
        assert!(plugin_entry_candidates(src).is_empty());
    }

    #[test]
    fn varias_bases_con_una_punteada_cuenta() {
        let src = "class P(Mezcla, host.Base):\n    pass\ndef arranca():\n    return P()\n";
        assert_eq!(
            plugin_entry_candidates(src),
            vec![("arranca".to_owned(), "P".to_owned())]
        );
    }

    #[test]
    fn metaclass_no_es_base_externa() {
        let src = "class P(metaclass=Meta):\n    pass\ndef arranca():\n    return P()\n";
        assert!(
            plugin_entry_candidates(src).is_empty(),
            "metaclass no es herencia externa"
        );
    }
}
