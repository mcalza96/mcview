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

use std::collections::{BTreeMap, BTreeSet};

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
