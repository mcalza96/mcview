//! T-RUST-19EC retorno 2: lectura de los `use` de un archivo Rust y de
//! las reexportaciones entre crates del workspace.
//!
//! Acá vive el único analizador de cuerpos de `use` (`parse_use_items`):
//! de sus resultados sale tanto la clausura de crates reexportados y los
//! alias ruta→ruta real que carga `RsCtx` al construirse, como el primer
//! segmento (crate escrito) de cada nombre ligado (`origenes`), que la
//! invocación de macro usa como ruta en `lib.rs`.
//!
//! Los recorridos tokenizan por caracteres (`char_indices`) o cortan en
//! límites de caracteres ASCII buscados con `find`: ningún índice de
//! byte cae dentro de un carácter multibyte.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Prefijo común de las dos lecturas de `use`: visibilidad opcional
/// (`pub` → 1, `pub(…)` → 2, pelado → 0) seguida de `use` y un espacio.
/// `t` va sin espacios iniciales. Devuelve el resto tras `use` (con su
/// espacio inicial, como lo consumían ambas lecturas).
fn tras_use(t: &str) -> Option<(u8, &str)> {
    let (vis, resto): (u8, &str) = if let Some(r) = t.strip_prefix("pub(") {
        match r.find(')') {
            Some(fin) => (2, r[fin + 1..].trim_start()),
            None => (2, ""),
        }
    } else if t == "pub" || t.starts_with("pub ") || t.starts_with("pub\t") {
        (1, t[3..].trim_start())
    } else {
        (0, t)
    };
    let tras = resto.strip_prefix("use")?;
    if tras
        .as_bytes()
        .first()
        .map(|b| b.is_ascii_whitespace())
        .unwrap_or(false)
    {
        Some((vis, tras))
    } else {
        None
    }
}

/// Cuerpos de las sentencias `use` al inicio de línea (texto entre `use`
/// y `;`, puede abarcar líneas). Espejo del ancla
/// `^[ \t]*(?:pub(?:\([^)]*\))?\s*)?use\s+` de `_USE_STMT`: no filtra por
/// profundidad, así un `use` dentro de un cuerpo también cuenta (es la
/// lectura que `parse_use_names` espeja de Python).
pub(crate) fn use_statements(src: &str) -> Vec<String> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        // inicio de línea
        let mut j = i;
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
            j += 1;
        }
        let rest = &src[j..];
        if let Some((_, after_use)) = tras_use(rest) {
            let body_start = src.len() - after_use.len();
            if let Some(semi) = src[body_start..].find(';') {
                out.push(src[body_start..body_start + semi].to_string());
                i = body_start + semi + 1;
                // saltar hasta el inicio de la próxima línea
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                continue;
            }
        }
        // avanzar a la próxima línea
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        if i < bytes.len() {
            i += 1;
        } else {
            break;
        }
    }
    out
}

/// Primer segmento (crate escrito) de cada nombre que un `use` trae al
/// archivo: nombre ligado → origen (`use a::{b::c, d as e}` liga `c`→`a`
/// y `e`→`a`). Se deriva del único analizador (`parse_use_items`); los
/// glob no ligan nombre propio y no entran.
pub(crate) fn origenes(src: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for stmt in use_statements(src) {
        for (bound, written, glob) in parse_use_items(&stmt) {
            if glob || bound.is_empty() {
                continue;
            }
            if let Some(origen) = written.first() {
                out.insert(bound, origen.clone());
            }
        }
    }
    out
}

/// Profundidad de llaves al inicio de cada línea (textual: saltea strings
/// dobles y comentarios; las comillas simples de lifetimes no abren nada).
/// Solo compara bytes ASCII, nunca corta el texto.
fn profundidades_linea(src: &str) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::new();
    let mut depth: i32 = 0;
    let mut en_str = false;
    let mut en_bloque = false;
    for linea in src.lines() {
        out.push(depth);
        let b = linea.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if en_bloque {
                if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    en_bloque = false;
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }
            if en_str {
                if b[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if b[i] == b'"' {
                    en_str = false;
                }
                i += 1;
                continue;
            }
            if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
                break;
            }
            if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                en_bloque = true;
                i += 2;
                continue;
            }
            if b[i] == b'"' {
                en_str = true;
            } else if b[i] == b'{' {
                depth += 1;
            } else if b[i] == b'}' {
                depth -= 1;
            }
            i += 1;
        }
    }
    out
}

/// Sentencias `use` de nivel superior (profundidad 0) con su visibilidad:
/// 0 pelado, 1 `pub`, 2 `pub(…)`. Cuerpo entre `use` y `;` (puede
/// abarcar líneas). A diferencia de `use_statements`, esta lectura arma
/// el cuerpo línea a línea y exige profundidad 0: es la que ve los
/// `use` que un crate deja a la vista de otros archivos/crates. El
/// prefijo `pub`/`use` lo parsea el mismo `tras_use` de ambas.
fn usos_declaracion(src: &str) -> Vec<(u8, String)> {
    let depths = profundidades_linea(src);
    let lineas: Vec<&str> = src.lines().collect();
    let mut out: Vec<(u8, String)> = Vec::new();
    let mut i = 0;
    while i < lineas.len() {
        if depths.get(i).copied().unwrap_or(0) != 0 {
            i += 1;
            continue;
        }
        let mut t = lineas[i].trim();
        while let Some(r) = t.strip_prefix("#[") {
            match r.find(']') {
                Some(fin) => t = r[fin + 1..].trim_start(),
                None => break,
            }
        }
        if let Some((vis, tras)) = tras_use(t) {
            let mut cuerpo = tras.to_string();
            let mut j = i;
            while !cuerpo.contains(';') && j + 1 < lineas.len() {
                j += 1;
                cuerpo.push(' ');
                cuerpo.push_str(lineas[j]);
            }
            if let Some(fin) = cuerpo.find(';') {
                out.push((vis, cuerpo[..fin].to_string()));
                i = j;
            }
        }
        i += 1;
    }
    out
}

/// `(nombre ligado, ruta escrita completa, es_glob)` de un cuerpo de
/// `use`, anidado y `as` consciente. Un glob liga sin nombre propio:
/// `(«», prefijo, true)`. Tokeniza por caracteres: todo índice sale de
/// `char_indices`, ningún corte cae dentro de un carácter multibyte.
fn parse_use_items(stmt: &str) -> Vec<(String, Vec<String>, bool)> {
    let mut toks: Vec<String> = Vec::new();
    let mut chars = stmt.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c.is_ascii_alphanumeric() || c == '_' {
            let start = i;
            let mut end = i + c.len_utf8();
            while let Some(&(j, c2)) = chars.peek() {
                if c2.is_ascii_alphanumeric() || c2 == '_' {
                    end = j + c2.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            toks.push(stmt[start..end].to_string());
        } else if c == ':' && chars.peek().map(|&(_, c2)| c2 == ':').unwrap_or(false) {
            toks.push("::".to_string());
            chars.next();
        } else if matches!(c, '{' | '}' | ',' | '*') {
            toks.push(c.to_string());
        }
    }
    fn items(
        toks: &[String],
        pos: &mut usize,
        prefix: &[String],
        out: &mut Vec<(String, Vec<String>, bool)>,
    ) {
        loop {
            if *pos >= toks.len() || toks[*pos] == "}" {
                return;
            }
            let mut segs: Vec<String> = Vec::new();
            let mut es_glob = false;
            while *pos < toks.len() {
                match toks[*pos].as_str() {
                    "::" => *pos += 1,
                    "*" => {
                        es_glob = true;
                        *pos += 1;
                    }
                    "{" | "}" | "," => break,
                    w if w == "as" => break,
                    w => {
                        segs.push(w.to_string());
                        *pos += 1;
                    }
                }
            }
            let mut full: Vec<String> = prefix.to_vec();
            full.extend(segs.iter().cloned());
            if *pos < toks.len() && toks[*pos] == "{" {
                *pos += 1;
                items(toks, pos, &full, out);
                if *pos < toks.len() && toks[*pos] == "}" {
                    *pos += 1;
                }
            } else if *pos < toks.len() && toks[*pos] == "as" {
                *pos += 1;
                if *pos < toks.len() {
                    out.push((toks[*pos].clone(), full, false));
                    *pos += 1;
                }
            } else if es_glob {
                out.push((String::new(), full, true));
            } else if !full.is_empty() {
                // `a::{self}` liga `a` mismo: el escrito es el prefijo.
                if full.last().map(|s| s.as_str()) == Some("self") && full.len() > 1 {
                    let escrito = full[..full.len() - 1].to_vec();
                    out.push((escrito.last().cloned().unwrap_or_default(), escrito, false));
                } else {
                    out.push((full.last().cloned().unwrap_or_default(), full, false));
                }
            }
            if *pos < toks.len() && toks[*pos] == "," {
                *pos += 1;
            } else {
                return;
            }
        }
    }
    let mut out: Vec<(String, Vec<String>, bool)> = Vec::new();
    let mut pos = 0;
    items(&toks, &mut pos, &[], &mut out);
    out
}

/// Resuelve la ruta escrita de un `use` contra el módulo del archivo:
/// `crate::`/nombre del propio crate → raíz del crate, otro crate del
/// workspace → su directorio, cabeza ligada por otro `use` del mismo
/// archivo → esa ruta, `super::` sin resolver (`None`), y lo demás
/// relativo al módulo del archivo.
fn resolver_escrito(
    w: &[String],
    modulo: &[String],
    own: &str,
    nombre_a_dir: &BTreeMap<String, String>,
    locales: &BTreeMap<String, Vec<String>>,
) -> Option<Vec<String>> {
    let head = w.first()?;
    if head == "crate" {
        let mut r = vec![own.to_string()];
        r.extend(w[1..].iter().cloned());
        return Some(r);
    }
    if head == "self" {
        let mut r = modulo.to_vec();
        r.extend(w[1..].iter().cloned());
        return Some(r);
    }
    if head == "super" {
        return None;
    }
    if let Some(real) = locales.get(head) {
        let mut r = real.clone();
        r.extend(w[1..].iter().cloned());
        return Some(r);
    }
    if let Some(d) = nombre_a_dir.get(head) {
        let mut r = vec![d.clone()];
        r.extend(w[1..].iter().cloned());
        return Some(r);
    }
    let mut r = modulo.to_vec();
    r.extend(w.iter().cloned());
    Some(r)
}

/// Clausura transitiva de aristas crate→crate (sin el propio nodo).
fn clausura_crates(
    aristas: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for nodo in aristas.keys() {
        let mut vistos: BTreeSet<String> = BTreeSet::new();
        let mut pila: Vec<String> = aristas
            .get(nodo)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .collect();
        while let Some(cur) = pila.pop() {
            if cur == *nodo || !vistos.insert(cur.clone()) {
                continue;
            }
            if let Some(siguientes) = aristas.get(&cur) {
                pila.extend(siguientes.iter().cloned());
            }
        }
        out.insert(nodo.clone(), vistos);
    }
    out
}

/// Junta los `.rs` bajo `dir` (recursivo, textual).
fn recoger_rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            recoger_rs(&p, out);
        } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
            out.push(p);
        }
    }
}

/// Segmentos de módulo de un archivo bajo `src/` (sin el crate):
/// `lib.rs`/`main.rs` → raíz, `foo/mod.rs` → `foo`, `foo/bar.rs` → `foo::bar`.
fn modulo_de_archivo(rel_src: &std::path::Path) -> Vec<String> {
    let mut segs: Vec<String> = rel_src
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if segs.first().map(|s| s.as_str()) == Some("bin") {
        return Vec::new();
    }
    if let Some(last) = segs.last_mut() {
        *last = last.strip_suffix(".rs").unwrap_or(last.as_str()).to_string();
    }
    if matches!(segs.last().map(|s| s.as_str()), Some("lib" | "main" | "mod")) {
        segs.pop();
    }
    segs.retain(|s| !s.is_empty());
    segs
}

/// Escanea el `src/` de cada crate buscando los `use` de nivel superior
/// que reexportan nombres de otro crate (aristas crate→crate, `pub`
/// aparte del resto) y los alias de módulo/ítem que esos mismos `use`
/// ligan en cada archivo. Devuelve `(pub_reach, any_reach, aliases)`:
/// la clausura de crates que cada crate trae a la vista vía `pub use` /
/// cualquier `use`, y cada ruta ligada (`facade::shapes`, `crate::raiz`)
/// → (ruta real arraigada, es `pub use`).
pub(crate) fn cargar(
    dirs: &[(String, std::path::PathBuf)],
    nombre_a_dir: &BTreeMap<String, String>,
) -> (
    BTreeMap<String, BTreeSet<String>>,
    BTreeMap<String, BTreeSet<String>>,
    BTreeMap<String, (String, bool)>,
) {
    let mut pub_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut any_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut aliases: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for (dir_name, dir_path) in dirs {
        let own = dir_name.replace('-', "_");
        let src_dir = dir_path.join("src");
        let mut archivos: Vec<std::path::PathBuf> = Vec::new();
        recoger_rs(&src_dir, &mut archivos);
        archivos.sort();
        for f in &archivos {
            let Ok(txt) = std::fs::read_to_string(f) else {
                continue;
            };
            let Ok(rel_src) = f.strip_prefix(&src_dir) else {
                continue;
            };
            let mut modulo: Vec<String> = vec![own.clone()];
            modulo.extend(modulo_de_archivo(rel_src));
            // Ligas crudas del archivo y su resolución: primero sin
            // cadena local (`use shapes::…` tras `use facade::shapes`),
            // después con la cadena ya resuelta del mismo archivo.
            let mut crudas: Vec<(u8, String, Vec<String>, bool)> = Vec::new();
            for (vis, body) in usos_declaracion(&txt) {
                for (bound, written, glob) in parse_use_items(&body) {
                    crudas.push((vis, bound, written, glob));
                }
            }
            let resueltos1: Vec<Option<Vec<String>>> = crudas
                .iter()
                .map(|(_, _, w, _)| resolver_escrito(w, &modulo, &own, nombre_a_dir, &BTreeMap::new()))
                .collect();
            let mut locales: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for ((_, bound, _, glob), res) in crudas.iter().zip(resueltos1.iter()) {
                if !glob && !bound.is_empty() {
                    if let Some(r) = res {
                        locales.insert(bound.clone(), r.clone());
                    }
                }
            }
            for ((vis, bound, written, glob), res1) in crudas.iter().zip(resueltos1.iter()) {
                let res = resolver_escrito(written, &modulo, &own, nombre_a_dir, &locales)
                    .or_else(|| res1.clone());
                let Some(res) = res else { continue };
                let Some(destino) = res.first().cloned() else {
                    continue;
                };
                if nombre_a_dir.values().any(|v| *v == destino) && destino != own {
                    any_edges
                        .entry(own.clone())
                        .or_default()
                        .insert(destino.clone());
                    if *vis == 1 {
                        pub_edges.entry(own.clone()).or_default().insert(destino);
                    }
                }
                if !*glob && !bound.is_empty() {
                    let mut clave = modulo.clone();
                    clave.push(bound.clone());
                    if clave != res {
                        aliases
                            .entry(clave.join("::"))
                            .or_insert_with(|| (res.join("::"), *vis == 1));
                    }
                }
            }
        }
    }
    (
        clausura_crates(&pub_edges),
        clausura_crates(&any_edges),
        aliases,
    )
}

/// La ruta real que nombra `path` tras seguir el alias/reexport ligado
/// por un `use` (exacto o por prefijo de módulo), si el llamante puede
/// ver ese alias: `pub use` desde cualquier crate, el resto solo desde
/// el crate raíz del alias.
pub(crate) fn alias_de(
    aliases: &BTreeMap<String, (String, bool)>,
    path: &str,
    caller: &str,
) -> Option<String> {
    if let Some((real, es_pub)) = aliases.get(path) {
        if *es_pub || path.split("::").next() == Some(caller) {
            return Some(real.clone());
        }
    }
    let segs: Vec<&str> = path.split("::").collect();
    for n in (1..segs.len()).rev() {
        let clave = segs[..n].join("::");
        if let Some((real, es_pub)) = aliases.get(&clave) {
            if *es_pub || segs[0] == caller {
                let mut r = real.clone();
                for s in &segs[n..] {
                    r.push_str("::");
                    r.push_str(s);
                }
                return Some(r);
            }
        }
    }
    None
}

// ---------------------------------------------------------------------
// T-RUST-19EU: módulos reales tras `#[path]`.
//
// El extractor deduce el módulo de un símbolo de la ruta del archivo
// (`src/cmd/a.rs` → `cmd::a`), pero un `#[path = "cmd/a.rs"] mod a;` en la
// raíz declara el módulo `a`, no `cmd::a`: toda ruta escrita contra `a`
// (`crate::a::…`) erraba el módulo definidor. Acá se recorre el árbol de
// módulos desde cada raíz de crate siguiendo las declaraciones `mod`
// (convencionales y con `#[path]`, también dentro de `mod x { … }` en
// línea) y se asigna a cada archivo alcanzado su módulo real, para que la
// resolución acepte tanto el módulo de archivo como el real. La lectura es
// textual, como el resto de este módulo; sin fuente legible no hay mapa y
// la resolución cae a la de siempre (fail-open).
//
// Reglas de ruta relativa de Rust, verificadas contra `rustc`:
// - `#[path]` pende de la base del módulo que declara: la raíz y el
//   `mod.rs` usan el directorio de su archivo; un archivo `foo.rs`
//   convencional usa el directorio de su padre; un módulo en línea suma
//   su nombre al directorio del módulo que lo envuelve.
// - Un módulo convencional cuelga del directorio de su módulo padre;
//   cargado por `#[path]`, su propio directorio pasa a ser el que contiene
//   su archivo (sus hijos convencionales penden de ahí, no de `<stem>/`).
// - Un `#[path]` que sale de la raíz del proyecto o apunta a un archivo
//   fuera del conjunto analizado no se sigue ni provoca error.

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Punct(char),
    Otro,
}

/// Tokeniza lo mínimo para buscar `mod`: saltea comentarios (de línea y
/// de bloque anidados), strings normales y crudos (con su valor) y
/// literales de carácter; los lifetimes quedan como `'` + identificador.
fn tokenizar(src: &str) -> Vec<Tok> {
    let b: Vec<char> = src.chars().collect();
    let mut out: Vec<Tok> = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && b.get(i + 1) == Some(&'*') {
            let mut profundidad = 1i32;
            i += 2;
            while i < b.len() && profundidad > 0 {
                if b[i] == '/' && b.get(i + 1) == Some(&'*') {
                    profundidad += 1;
                    i += 2;
                } else if b[i] == '*' && b.get(i + 1) == Some(&'/') {
                    profundidad -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if c == '"' {
            i += 1;
            let mut valor = String::new();
            while i < b.len() {
                match b[i] {
                    '\\' if i + 1 < b.len() => {
                        match b[i + 1] {
                            '"' => valor.push('"'),
                            '\\' => valor.push('\\'),
                            otro => {
                                valor.push('\\');
                                valor.push(otro);
                            }
                        }
                        i += 2;
                    }
                    '"' => {
                        i += 1;
                        break;
                    }
                    otro => {
                        valor.push(otro);
                        i += 1;
                    }
                }
            }
            out.push(Tok::Str(valor));
            continue;
        }
        if c == 'r' || c == 'b' {
            // String crudo (`r#"…"#`, `br#"…"#`) o byte string (`b"…"`):
            // solo se reconoce la forma cruda; la de bytes la sigue el
            // brazo de `"` en la próxima vuelta.
            let mut j = i + 1;
            if c == 'b' && b.get(j) == Some(&'r') {
                j += 1;
            }
            let hashes = b[j..]
                .iter()
                .take_while(|&&x| x == '#')
                .count();
            if (c == 'r' || (c == 'b' && j > i + 1)) && b.get(j + hashes) == Some(&'"') {
                let inicio = j + hashes + 1;
                let mut k = inicio;
                while k < b.len() {
                    if b[k] == '"'
                        && b[k + 1..]
                            .iter()
                            .take(hashes)
                            .all(|&x| x == '#')
                    {
                        let valor: String = b[inicio..k].iter().collect();
                        out.push(Tok::Str(valor));
                        i = k + 1 + hashes;
                        break;
                    }
                    k += 1;
                }
                if k >= b.len() {
                    i = b.len();
                }
                continue;
            }
            if c == 'b' && b.get(i + 1) == Some(&'"') {
                i += 1;
                continue;
            }
        }
        if c == '\'' {
            // Literal de carácter (`'x'`, `'\''`, `'\n'`): token opaco.
            // Lifetime (`'a` sin cierre): solo la comilla es puntuación.
            let mut j = i + 1;
            if b.get(j) == Some(&'\\') {
                j += 1;
                while j < b.len() && b[j] != '\'' {
                    j += 1;
                }
                if j < b.len() {
                    out.push(Tok::Otro);
                    i = j + 1;
                    continue;
                }
            } else if j < b.len() && b[j] != '\'' && b.get(j + 1) == Some(&'\'') {
                out.push(Tok::Otro);
                i = j + 2;
                continue;
            }
            out.push(Tok::Punct('\''));
            i += 1;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let inicio = i;
            while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(b[inicio..i].iter().collect()));
            continue;
        }
        out.push(Tok::Punct(c));
        i += 1;
    }
    out
}

/// Los valores `path = "…"` de los grupos de atributos pendientes
/// (incluido `cfg_attr(…, path = "…")`).
fn rutas_en_atributos(grupos: &[Vec<Tok>]) -> Vec<String> {
    let mut out = Vec::new();
    for grupo in grupos {
        for w in grupo.windows(3) {
            if w[0] == Tok::Ident("path".to_owned())
                && w[1] == Tok::Punct('=')
            {
                if let Tok::Str(valor) = &w[2] {
                    out.push(valor.clone());
                }
            }
        }
    }
    out
}

/// Una declaración `mod` hallada en un archivo.
struct DeclMod {
    nombre: String,
    /// Valores de `#[path]`: vacío = convencional o en línea.
    rutas: Vec<String>,
    /// Módulos en línea que la envuelven, de afuera hacia adentro.
    inline: Vec<String>,
    en_linea: bool,
}

/// Escanea las declaraciones `mod` de un archivo (cualquier `pub`, con
/// sus atributos y su cadena de módulos en línea).
fn decls_mod(src: &str) -> Vec<DeclMod> {
    let toks = tokenizar(src);
    let mut out: Vec<DeclMod> = Vec::new();
    let mut pila: Vec<Option<String>> = Vec::new();
    let mut pendientes: Vec<Vec<Tok>> = Vec::new();
    let mut i = 0usize;
    while i < toks.len() {
        if toks[i] == Tok::Punct('#') && toks.get(i + 1) == Some(&Tok::Punct('[')) {
            let mut grupo: Vec<Tok> = Vec::new();
            let mut profundidad = 0i32;
            let mut j = i + 1;
            while j < toks.len() {
                grupo.push(toks[j].clone());
                match toks[j] {
                    Tok::Punct('[') => profundidad += 1,
                    Tok::Punct(']') => {
                        profundidad -= 1;
                        if profundidad == 0 {
                            j += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            pendientes.push(grupo);
            i = j;
            continue;
        }
        if let Tok::Ident(id) = &toks[i] {
            if id == "mod" {
                if let Some(Tok::Ident(nombre)) = toks.get(i + 1) {
                    let inline: Vec<String> =
                        pila.iter().filter_map(|o| o.clone()).collect();
                    match toks.get(i + 2) {
                        Some(Tok::Punct(';')) => {
                            out.push(DeclMod {
                                nombre: nombre.clone(),
                                rutas: rutas_en_atributos(&pendientes),
                                inline,
                                en_linea: false,
                            });
                            pendientes.clear();
                            i += 3;
                            continue;
                        }
                        Some(Tok::Punct('{')) => {
                            out.push(DeclMod {
                                nombre: nombre.clone(),
                                rutas: Vec::new(),
                                inline,
                                en_linea: true,
                            });
                            pendientes.clear();
                            pila.push(Some(nombre.clone()));
                            i += 3;
                            continue;
                        }
                        _ => {}
                    }
                }
            }
            i += 1;
            continue;
        }
        match toks[i] {
            Tok::Punct('{') => {
                pila.push(None);
                pendientes.clear();
            }
            Tok::Punct('}') => {
                pila.pop();
            }
            Tok::Punct(';') => {
                pendientes.clear();
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Dir de crate de un `rel` (espejo de `crate_dir_of_rel` del extractor):
/// `crates/<dir>/…`, o `<dir>/…` cuando la raíz es el árbol `crates/`.
fn crate_dir_de_rel(rel: &str) -> Option<&str> {
    let partes: Vec<&str> = rel.split('/').collect();
    if partes.len() >= 4
        && partes[0] == "crates"
        && matches!(partes[2], "src" | "tests" | "benches" | "examples")
    {
        return Some(partes[1]);
    }
    if partes.len() >= 3 && matches!(partes[1], "src" | "tests" | "benches" | "examples") {
        return Some(partes[0]);
    }
    None
}

/// El módulo que el extractor deduce de la ruta de `rel`: crate (si lo
/// hay) + segmentos de archivo, sobre `modulo_de_archivo` para el resto
/// de la ruta (espejo de `file_base`/`file_mods` del extractor, con su
/// raíz extra de `tests/`/`benches/`/`examples/`).
pub(crate) fn modulo_de_rel(rel: &str) -> Vec<String> {
    let mut out: Vec<String> = crate_dir_de_rel(rel)
        .map(|d| d.replace('-', "_"))
        .into_iter()
        .collect();
    let mut rest = rel;
    if let Some(dir) = crate_dir_de_rel(rel) {
        let bajo_crates = format!("crates/{dir}/");
        let pelado = format!("{dir}/");
        if let Some(s) = rest.strip_prefix(bajo_crates.as_str()) {
            rest = s;
        } else if let Some(s) = rest.strip_prefix(pelado.as_str()) {
            rest = s;
        }
    }
    let Some((top, tail)) = rest.split_once('/') else {
        return out;
    };
    match top {
        "src" => out.extend(modulo_de_archivo(std::path::Path::new(tail))),
        "tests" | "benches" | "examples" => {
            out.push(top.to_owned());
            out.extend(modulo_de_archivo(std::path::Path::new(tail)));
        }
        _ => {}
    }
    out
}

/// Los segmentos del directorio que contiene `rel`.
fn segmentos_padre(rel: &str) -> Vec<String> {
    let mut segs: Vec<&str> = rel.split('/').collect();
    segs.pop();
    segs.retain(|s| !s.is_empty());
    segs.iter().map(|s| s.to_string()).collect()
}

/// Si `rel` es raíz de crate: `lib.rs`/`main.rs` bajo `src/(bin/)` o un
/// archivo de primer nivel de `tests/`/`benches/`/`examples/` (o su
/// `main.rs` a un nivel). Un `mod.rs` de ayuda bajo `tests/` no siembra:
/// llega por el árbol desde su test.
fn es_raiz_crate(rel: &str) -> bool {
    let mut rest = rel;
    if let Some(dir) = crate_dir_de_rel(rel) {
        let bajo_crates = format!("crates/{dir}/");
        let pelado = format!("{dir}/");
        if let Some(s) = rest.strip_prefix(bajo_crates.as_str()) {
            rest = s;
        } else if let Some(s) = rest.strip_prefix(pelado.as_str()) {
            rest = s;
        }
    }
    let Some((top, tail)) = rest.split_once('/') else {
        return false;
    };
    let segs: Vec<&str> = tail.split('/').filter(|s| !s.is_empty()).collect();
    let Some(archivo) = segs.last().copied() else {
        return false;
    };
    match top {
        "src" => {
            (matches!(archivo, "lib.rs" | "main.rs") && segs.len() == 1)
                || (segs.first() == Some(&"bin")
                    && (segs.len() == 2
                        || (segs.len() == 3 && archivo == "main.rs")))
        }
        "tests" | "benches" | "examples" => {
            segs.len() == 1 || (segs.len() == 2 && archivo == "main.rs")
        }
        _ => false,
    }
}

/// Une `base` con una ruta de `#[path]` y la normaliza (`.`/`..`). `None`
/// si es absoluta o sale de la raíz del proyecto.
fn normalizar_ruta_path(base: &[String], ruta: &str) -> Option<Vec<String>> {
    if ruta.starts_with('/') || ruta.starts_with('\\') {
        return None;
    }
    let mut out: Vec<String> = base.to_vec();
    for seg in ruta.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                if out.pop().is_none() {
                    return None;
                }
            }
            otro => out.push(otro.to_string()),
        }
    }
    Some(out)
}

/// Asigna a cada archivo alcanzado desde una raíz de crate su módulo
/// real, siguiendo `mod` convencionales y con `#[path]` (varios `#[path]`
/// por `mod`: cada archivo destino recibe el mismo módulo). Devuelve
/// `(rel -> módulo real, rel -> módulo de archivo)`; solo entran los
/// archivos alcanzados.
pub(crate) fn modulos_reales(
    root: &std::path::Path,
    rels: &BTreeSet<String>,
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    let mut decls: BTreeMap<String, Vec<DeclMod>> = BTreeMap::new();
    for rel in rels {
        if let Ok(src) = std::fs::read_to_string(root.join(rel)) {
            decls.insert(rel.clone(), decls_mod(&src));
        }
    }
    // rel -> (módulo real, directorio para hijos, base de `#[path]`)
    let mut reales: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut dirs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut bases: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut cola: VecDeque<String> = VecDeque::new();
    for rel in rels {
        if es_raiz_crate(rel) && !reales.contains_key(rel) {
            let padre = segmentos_padre(rel);
            reales.insert(rel.clone(), modulo_de_rel(rel));
            dirs.insert(rel.clone(), padre.clone());
            bases.insert(rel.clone(), padre);
            cola.push_back(rel.clone());
        }
    }
    while let Some(rel) = cola.pop_front() {
        let Some(modulo_archivo) = reales.get(&rel).cloned() else {
            continue;
        };
        let dir_archivo = dirs.get(&rel).cloned().unwrap_or_default();
        let base_archivo = bases.get(&rel).cloned().unwrap_or_default();
        let Some(declaraciones) = decls.get(&rel) else {
            continue;
        };
        for decl in declaraciones {
            if decl.en_linea {
                continue;
            }
            let mut modulo_decl = modulo_archivo.clone();
            modulo_decl.extend(decl.inline.iter().cloned());
            let mut dir_decl = dir_archivo.clone();
            dir_decl.extend(decl.inline.iter().cloned());
            if decl.rutas.is_empty() {
                // Convencional: `<dir>/<nombre>.rs` o `<dir>/<nombre>/mod.rs`.
                let mut con_rs = dir_decl.clone();
                con_rs.push(format!("{}.rs", decl.nombre));
                let mut con_mod = dir_decl.clone();
                con_mod.push(decl.nombre.clone());
                con_mod.push("mod.rs".to_owned());
                let (destino, es_mod_rs) = if rels.contains(&con_rs.join("/")) {
                    (con_rs, false)
                } else if rels.contains(&con_mod.join("/")) {
                    (con_mod, true)
                } else {
                    continue;
                };
                let clave = destino.join("/");
                if reales.contains_key(&clave) {
                    continue;
                }
                let mut modulo_destino = modulo_decl.clone();
                modulo_destino.push(decl.nombre.clone());
                let mut dir_destino = dir_decl.clone();
                dir_destino.push(decl.nombre.clone());
                reales.insert(clave.clone(), modulo_destino);
                dirs.insert(clave.clone(), dir_destino.clone());
                bases.insert(
                    clave.clone(),
                    if es_mod_rs { dir_destino } else { dir_decl.clone() },
                );
                cola.push_back(clave);
            } else {
                // `#[path]`: desde la base del módulo que declara (el
                // archivo si está pelado; su directorio si es en línea).
                let base_decl = if decl.inline.is_empty() {
                    base_archivo.clone()
                } else {
                    dir_decl.clone()
                };
                for ruta in &decl.rutas {
                    let Some(destino) = normalizar_ruta_path(&base_decl, ruta)
                    else {
                        continue;
                    };
                    let clave = destino.join("/");
                    if !rels.contains(&clave) || reales.contains_key(&clave) {
                        continue;
                    }
                    let mut modulo_destino = modulo_decl.clone();
                    modulo_destino.push(decl.nombre.clone());
                    let padre = segmentos_padre(&clave);
                    reales.insert(clave.clone(), modulo_destino);
                    dirs.insert(clave.clone(), padre.clone());
                    bases.insert(clave.clone(), padre);
                    cola.push_back(clave);
                }
            }
        }
    }
    let mut archivo: BTreeMap<String, String> = BTreeMap::new();
    let mut reales_out: BTreeMap<String, String> = BTreeMap::new();
    for (rel, segs) in reales {
        archivo.insert(rel.clone(), modulo_de_rel(&rel).join("::"));
        reales_out.insert(rel, segs.join("::"));
    }
    (reales_out, archivo)
}
