use std::collections::{BTreeSet, HashMap};
use std::path::{Path};
use super::common::{Findings, read, is_aux, Counter, entry_file, NOT_A_ROOT, HTTP_METHODS};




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

// -------------------------------------------------------------- detect: py

pub(crate) fn detect_py(root: &Path, py: &[String], out: &mut Findings) {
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
