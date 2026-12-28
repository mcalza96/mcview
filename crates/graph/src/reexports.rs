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

use mcview_extract::rust_extract::{package_dir_of_rel, rel_in_package};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

/// T-RUST-19FZ (F3): qué sección de dependencias mira un archivo,
/// según dónde vive en su paquete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ClaseDep {
    /// `src/`: `[dependencies]`, y `[dev-dependencies]` solo si el
    /// nombre no está en la normal (las pruebas dentro de `src`).
    #[default]
    Src,
    /// `tests/`/`benches/`/`examples/`: además `[dev-dependencies]`,
    /// que manda si el nombre está en las dos.
    Dev,
    /// `build.rs`: solo `[build-dependencies]`.
    Build,
}

/// La clase de `rel` (ver [`ClaseDep`]).
pub(crate) fn clase_dep_de_rel(rel: &str) -> ClaseDep {
    match rel_in_package(rel).split('/').next() {
        Some("tests" | "benches" | "examples") => return ClaseDep::Dev,
        Some("src") => return ClaseDep::Src,
        _ => {}
    }
    // `build.rs` en la raiz del paquete (`rel_in_package` no lo
    // recorta: no es un directorio destino de `package_dir_of_rel`).
    if rel.rsplit('/').next() == Some("build.rs") {
        ClaseDep::Build
    } else {
        ClaseDep::Src
    }
}

/// T-RUST-19FZ (F3): sección de un `Cargo.toml` que declara deps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SeccionDep {
    Normal,
    Dev,
    Build,
}

/// T-RUST-19FZ (F3): renombrados de un paquete por sección: nombre
/// escrito → directorio del paquete real, o `None` si ese nombre
/// apunta a paquetes distintos en esa sección (p. ej. según
/// `[target.…]`): ante el conflicto no se traduce.
#[derive(Debug, Clone, Default)]
pub(crate) struct Renombrados {
    normal: BTreeMap<String, Option<String>>,
    dev: BTreeMap<String, Option<String>>,
    build: BTreeMap<String, Option<String>>,
}

impl Renombrados {
    pub(crate) fn anotar(&mut self, seccion: SeccionDep, escrito: String, dir: String) {
        use std::collections::btree_map::Entry;
        let mapa = match seccion {
            SeccionDep::Normal => &mut self.normal,
            SeccionDep::Dev => &mut self.dev,
            SeccionDep::Build => &mut self.build,
        };
        match mapa.entry(escrito) {
            Entry::Vacant(e) => {
                e.insert(Some(dir));
            }
            Entry::Occupied(mut e) => {
                if e.get().as_deref() != Some(dir.as_str()) {
                    e.insert(None);
                }
            }
        }
    }

    /// El directorio al que `head` se traduce desde un archivo de
    /// `clase`, si se traduce (sin conflicto en la sección que manda).
    pub(crate) fn dir_para<'a>(&'a self, clase: ClaseDep, head: &str) -> Option<&'a str> {
        fn directo<'a>(
            m: &'a BTreeMap<String, Option<String>>,
            head: &str,
        ) -> Option<&'a str> {
            m.get(head).and_then(|o| o.as_deref())
        }
        match clase {
            ClaseDep::Build => directo(&self.build, head),
            ClaseDep::Dev => {
                if self.dev.contains_key(head) {
                    directo(&self.dev, head)
                } else {
                    directo(&self.normal, head)
                }
            }
            ClaseDep::Src => {
                if self.normal.contains_key(head) {
                    directo(&self.normal, head)
                } else {
                    directo(&self.dev, head)
                }
            }
        }
    }

    /// Los nombres traducibles desde `clase`, ya resueltos.
    pub(crate) fn mapa_para(&self, clase: ClaseDep) -> BTreeMap<String, String> {
        let mut claves: BTreeSet<&String> = BTreeSet::new();
        claves.extend(self.normal.keys());
        claves.extend(self.dev.keys());
        claves.extend(self.build.keys());
        claves
            .into_iter()
            .filter_map(|k| self.dir_para(clase, k).map(|d| (k.clone(), d.to_owned())))
            .collect()
    }
}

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
    renombrados: &BTreeMap<String, String>,
    propios: &BTreeSet<String>,
) -> Option<Vec<String>> {
    let head = w.first()?;
    if head == "crate" {
        // T-RUST-19FX: el paquete de la raíz no tiene segmento de crate
        // (`own` vacío): su raíz es la ruta pelada.
        let mut r: Vec<String> = if own.is_empty() { Vec::new() } else { vec![own.to_string()] };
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
    // T-RUST-19FZ: el renombrado de este crate manda sobre el
    // nombre global, salvo que `modulo::head` sea un modulo propio
    // del crate (lo escrito manda, como en Rust).
    if let Some(dir) = renombrados.get(head) {
        let mut propio_rel = modulo.to_vec();
        propio_rel.push(head.clone());
        if !propios.contains(&propio_rel.join("::")) {
            let mut r: Vec<String> = if dir.is_empty() {
                Vec::new()
            } else {
                vec![dir.clone()]
            };
            r.extend(w[1..].iter().cloned());
            return Some(r);
        }
    }
    if let Some(d) = nombre_a_dir.get(head) {
        // Ídem: un directorio vacío nombra la raíz del paquete raíz.
        let mut r: Vec<String> = if d.is_empty() { Vec::new() } else { vec![d.clone()] };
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
/// ligan en cada archivo. Devuelve `(pub_reach, any_reach, aliases,
/// aliases_todos)`: la clausura de crates que cada crate trae a la
/// vista vía `pub use` / cualquier `use`, cada ruta ligada
/// (`facade::shapes`, `crate::raiz`) → (ruta real arraigada, es
/// `pub use`), y la misma ruta con *todos* sus destinos (T-RUST-19FX:
/// dos `pub use` del mismo nombre bajo `cfg` opuestos pueden llegar a
/// tipos distintos; el mapa simple conserva el primero, como siempre,
/// y el múltiple es el que el receptor sigue para no afirmar uno solo
/// cuando hay dos). Un `dirs` con nombre vacío escanea el paquete de
/// la raíz, cuyo módulo no lleva segmento de crate.
pub(crate) fn cargar(
    dirs: &[(String, std::path::PathBuf)],
    nombre_a_dir: &BTreeMap<String, String>,
    renombrados: &BTreeMap<String, Renombrados>,
) -> (
    BTreeMap<String, BTreeSet<String>>,
    BTreeMap<String, BTreeSet<String>>,
    BTreeMap<String, (String, bool)>,
    BTreeMap<String, Vec<(String, bool)>>,
) {
    let mut pub_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut any_edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut aliases: BTreeMap<String, (String, bool)> = BTreeMap::new();
    let mut aliases_todos: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    for (dir_name, dir_path) in dirs {
        let own = dir_name.replace('-', "_");
        let sin_renombrar = Renombrados::default();
        // Esto escanea `src/`: manda `[dependencies]` (con el
        // repliegue a dev de la clase `Src`, ver `Renombrados`).
        let del_crate = renombrados
            .get(&own)
            .unwrap_or(&sin_renombrar)
            .mapa_para(ClaseDep::Src);
        let src_dir = dir_path.join("src");
        let mut archivos: Vec<std::path::PathBuf> = Vec::new();
        recoger_rs(&src_dir, &mut archivos);
        archivos.sort();
        // T-RUST-19FZ: modulos propios del crate (los del arbol de
        // archivos y los `mod` declarados), para que un modulo
        // propio con el nombre de un renombrado gane al traducir.
        // Solo se consultan tras un renombrado: sin ninguno en este
        // crate no se arma el conjunto ni se rescanean los archivos.
        let hay_renombrados = !del_crate.is_empty();
        let mut propios: BTreeSet<String> = BTreeSet::new();
        if hay_renombrados {
            for f in &archivos {
                if let Ok(rel_src) = f.strip_prefix(&src_dir) {
                    let mut m: Vec<String> =
                        if own.is_empty() { Vec::new() } else { vec![own.clone()] };
                    m.extend(modulo_de_archivo(rel_src));
                    for i in 1..=m.len() {
                        propios.insert(m[..i].join("::"));
                    }
                }
            }
        }
        for f in &archivos {
            let Ok(txt) = std::fs::read_to_string(f) else {
                continue;
            };
            let Ok(rel_src) = f.strip_prefix(&src_dir) else {
                continue;
            };
            let mut modulo: Vec<String> =
                if own.is_empty() { Vec::new() } else { vec![own.clone()] };
            modulo.extend(modulo_de_archivo(rel_src));
            // T-RUST-19FZ: los `mod` que este archivo declara (en
            // linea o hacia un archivo ya cubierto arriba) tambien
            // son propios; se recogen de la pasada que ya lo leyo.
            let declarados: Vec<(String, String, VisMod)> =
                if hay_renombrados { mods_declarados(&txt, &modulo) } else { Vec::new() };
            for (padre, nombre, _) in declarados {
                if padre.is_empty() {
                    propios.insert(nombre);
                } else {
                    propios.insert(format!("{padre}::{nombre}"));
                }
            }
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
                .map(|(_, _, w, _)| {
                    resolver_escrito(
                        w,
                        &modulo,
                        &own,
                        nombre_a_dir,
                        &BTreeMap::new(),
                        &del_crate,
                        &propios,
                    )
                })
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
                let res = resolver_escrito(
                    written,
                    &modulo,
                    &own,
                    nombre_a_dir,
                    &locales,
                    &del_crate,
                    &propios,
                )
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
                        let clave_s = clave.join("::");
                        let par = (res.join("::"), *vis == 1);
                        aliases.entry(clave_s.clone()).or_insert_with(|| par.clone());
                        let todos = aliases_todos.entry(clave_s).or_default();
                        if !todos.contains(&par) {
                            todos.push(par);
                        }
                    }
                }
            }
        }
    }
    (
        clausura_crates(&pub_edges),
        clausura_crates(&any_edges),
        aliases,
        aliases_todos,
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

/// Todas las rutas reales visibles que `path` nombra por el mapa
/// múltiple de alias (T-RUST-19FX): el nivel más largo (exacto o por
/// prefijo de módulo) que tenga entradas visibles manda, como en
/// [`alias_de`], pero sin quedarse con la primera cuando un mismo
/// nombre llega a destinos distintos. `visible` recibe el primer
/// segmento de la clave y si el `use` fue `pub`. Sin entradas visibles
/// devuelve el propio `path`.
pub(crate) fn expansiones_alias(
    aliases_todos: &BTreeMap<String, Vec<(String, bool)>>,
    path: &str,
    visible: &dyn Fn(&str, bool) -> bool,
) -> Vec<String> {
    let segs: Vec<&str> = path.split("::").collect();
    for n in (1..=segs.len()).rev() {
        let clave = segs[..n].join("::");
        let Some(entradas) = aliases_todos.get(&clave) else { continue };
        let mut out: BTreeSet<String> = BTreeSet::new();
        for (real, es_pub) in entradas {
            if !visible(segs[0], *es_pub) {
                continue;
            }
            let mut r = real.clone();
            for s in &segs[n..] {
                r.push_str("::");
                r.push_str(s);
            }
            out.insert(r);
        }
        if !out.is_empty() {
            return out.into_iter().collect();
        }
    }
    vec![path.to_string()]
}

// ---------------------------------------------------------------------
// T-RUST-19FW: qué nombra un comodín (`use T::*`), resuelto una vez por
// módulo llamante.
//
// Una sola tabla por corrida: módulo llamante → nombre traído por sus
// comodines → ruta real (`modulo::nombre`, en las coordenadas del
// extractor). La construye [`cargar_globs`] desde las fuentes leídas y
// las declaraciones de nivel de módulo (con su visibilidad, que el
// llamante clasifica); la resolución de un nombre importado por nombre
// (`que_nombra`, con su alias) es la misma que sigue cualquier comodín
// que desciende a ese módulo, con tope contra ciclos. Lo que no se
// resuelve a un único destino no entra en la tabla y la resolución de
// siempre decide (fail-open, como el resto de este módulo).

/// Visibilidad de una declaración de módulo o de un `use`, en lo que un
/// comodín en otro módulo puede afirmar sobre ella.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum VisMod {
    /// `pub`: visible desde cualquier módulo del proyecto.
    Pub,
    /// `pub(crate)`: visible desde el mismo crate.
    PubCrate,
    /// `pub(super)`: visible en el módulo padre y sus descendientes.
    PubSuper,
    /// Sin `pub`: solo desde el propio módulo y sus descendientes.
    Privada,
    /// Sin fuente legible o forma no clasificada (`pub(in …)`): no se
    /// afirma desde fuera; dentro del módulo dueño manda la regla de
    /// lo privado, que es visible haga lo que haga el prefijo.
    Desconocida,
}

/// Un `use` de nivel de módulo: el nombre que liga (`None` en un
/// comodín), la ruta escrita en segmentos y su visibilidad.
#[derive(Clone, Debug)]
struct UsoMod {
    ligado: Option<String>,
    escrito: Vec<String>,
    vis: VisMod,
    glob: bool,
}

/// Un `use` crudo con el módulo que lo envuelve (solo módulos en línea
/// o el tope del archivo: un `use` dentro de una función o un `impl`
/// no es de nivel de módulo) y su visibilidad.
struct UsoCrudo {
    contexto: Vec<String>,
    vis: VisMod,
    cuerpo: String,
}

/// Los `use` de nivel de módulo de `src`, con visibilidad y contexto.
/// Recorre los tokens de [`tokenizar`] llevando la pila de llaves:
/// cada llave es un módulo en línea (`mod x {`) o cualquier otro
/// bloque; solo cuentan los `use` sin ningún bloque ajeno alrededor,
/// así un `use` dentro de `mod tests { … }` queda ligado a ese módulo
/// y no al del archivo. El cuerpo de cada sentencia se reconstruye
/// para el único analizador [`parse_use_items`].
fn usos_en_modulos(src: &str, filemod: &[String]) -> Vec<UsoCrudo> {
    let toks = tokenizar(src);
    let ident = |s: &str| Tok::Ident(s.to_owned());
    let mut out: Vec<UsoCrudo> = Vec::new();
    let mut pila: Vec<Option<String>> = Vec::new();
    let mut i = 0usize;
    while i < toks.len() {
        // `mod nombre {`: abre un módulo en línea.
        if toks[i] == ident("mod") {
            if let (Some(Tok::Ident(nombre)), Some(Tok::Punct('{'))) =
                (toks.get(i + 1), toks.get(i + 2))
            {
                pila.push(Some(nombre.clone()));
                i += 3;
                continue;
            }
        }
        // El inicio de un `use`: `use` pelado, `pub use` o `pub(…) use`
        // (nunca tras un `.`, que sería un campo llamado así).
        let tras_punto = i > 0 && toks[i - 1] == Tok::Punct('.');
        let mut inicio: Option<(VisMod, usize)> = None;
        if !tras_punto {
            if toks[i] == ident("use") {
                inicio = Some((VisMod::Privada, i));
            } else if toks[i] == ident("pub") {
                if toks.get(i + 1) == Some(&ident("use")) {
                    inicio = Some((VisMod::Pub, i + 1));
                } else if toks.get(i + 1) == Some(&Tok::Punct('(')) {
                    let mut profundidad = 0i32;
                    let mut j = i + 1;
                    let mut interno: Vec<Tok> = Vec::new();
                    while j < toks.len() {
                        match &toks[j] {
                            Tok::Punct('(') => {
                                profundidad += 1;
                                if profundidad > 1 {
                                    interno.push(toks[j].clone());
                                }
                            }
                            Tok::Punct(')') => {
                                profundidad -= 1;
                                if profundidad == 0 {
                                    break;
                                }
                                interno.push(toks[j].clone());
                            }
                            t => {
                                if profundidad >= 1 {
                                    interno.push(t.clone());
                                }
                            }
                        }
                        j += 1;
                    }
                    if toks.get(j + 1) == Some(&ident("use")) {
                        let vis = if interno.contains(&ident("in")) {
                            VisMod::Desconocida
                        } else if interno.contains(&ident("crate")) {
                            VisMod::PubCrate
                        } else if interno.contains(&ident("super")) {
                            VisMod::PubSuper
                        } else if interno.contains(&ident("self")) {
                            VisMod::Privada
                        } else {
                            VisMod::Desconocida
                        };
                        inicio = Some((vis, j + 1));
                    }
                }
            }
        }
        if let Some((vis, idx_use)) = inicio {
            if pila.iter().all(|f| f.is_some()) {
                let mut cuerpo = String::new();
                let mut j = idx_use + 1;
                let mut cerrado = false;
                while j < toks.len() {
                    match &toks[j] {
                        Tok::Punct(';') => {
                            cerrado = true;
                            break;
                        }
                        Tok::Ident(s) => {
                            cuerpo.push_str(s);
                            cuerpo.push(' ');
                        }
                        Tok::Punct(c) => cuerpo.push(*c),
                        Tok::Str(s) => cuerpo.push_str(s),
                        Tok::Otro => cuerpo.push(' '),
                    }
                    j += 1;
                }
                if cerrado {
                    let mut contexto = filemod.to_vec();
                    contexto.extend(pila.iter().filter_map(|o| o.clone()));
                    out.push(UsoCrudo { contexto, vis, cuerpo });
                }
                i = if cerrado { j + 1 } else { toks.len() };
            } else {
                // `use` dentro de un cuerpo: no es de nivel de módulo;
                // se salta entera para que sus llaves no muevan la pila.
                let mut j = idx_use + 1;
                while j < toks.len() && toks[j] != Tok::Punct(';') {
                    j += 1;
                }
                i = (j + 1).min(toks.len());
            }
            continue;
        }
        match toks[i] {
            Tok::Punct('{') => pila.push(None),
            Tok::Punct('}') => {
                pila.pop();
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// Los prefijos de módulo de `modulo` (él mismo incluido), para el
/// conjunto de módulos del proyecto.
fn prefijos_modulo(modulo: &str, out: &mut BTreeSet<String>) {
    if modulo.is_empty() {
        out.insert(String::new());
        return;
    }
    let mut actual = String::new();
    for seg in modulo.split("::") {
        if !actual.is_empty() {
            actual.push_str("::");
        }
        actual.push_str(seg);
        out.insert(actual.clone());
    }
}

/// The `use` items of one module, looked up by the name they bind. A module
/// can hold thousands of them and is asked once per name, so scanning the
/// list each time grows with the square of its size.
#[derive(Debug, Clone, Default)]
struct UsosDeModulo {
    lista: Vec<UsoMod>,
    /// Name bound -> its first item in `lista`.
    por_nombre: HashMap<String, usize>,
    /// Glob items that point at a module of the project, with that module.
    globs: Vec<(usize, String)>,
}

/// Which globs of a module can give a name, for modules with many of them: a
/// facade with `pub use a::*; pub use b::*; …` is asked for every name by every
/// module below it. Leaves out only globs that cannot give it.
#[derive(Debug, Clone, Default)]
struct IndiceGlobs {
    /// Name -> positions in `globs` whose destination declares or binds it.
    por_nombre: HashMap<String, Vec<usize>>,
    /// Positions whose destination has globs of its own that are visible here:
    /// they may give any name.
    siempre: Vec<usize>,
}

/// Below this many globs, trying them all is cheaper than the index.
const GLOBS_PARA_INDICE: usize = 8;

impl UsosDeModulo {
    fn agregar(&mut self, uso: UsoMod) {
        if let (false, Some(nombre)) = (uso.glob, &uso.ligado) {
            self.por_nombre.entry(nombre.clone()).or_insert(self.lista.len());
        }
        self.lista.push(uso);
    }

    fn ligadura(&self, nombre: &str) -> Option<&UsoMod> {
        self.por_nombre.get(nombre).map(|&i| &self.lista[i])
    }

    fn comodines(&self) -> impl Iterator<Item = (&UsoMod, &str)> {
        self.globs.iter().map(|(i, destino)| (&self.lista[*i], destino.as_str()))
    }
}

/// What the modules declare, seen through the globs: the items, or the child
/// modules. Rust tells them apart by where they are written, so each has its
/// own layer and neither hides the other.
#[derive(Debug, Clone, Default)]
struct Capa {
    declarados: BTreeMap<String, BTreeMap<String, VisMod>>,
    /// Only for the modules with more than [`GLOBS_PARA_INDICE`] globs.
    indices: HashMap<String, IndiceGlobs>,
}

/// La tabla de comodines de un proyecto (ver el encabezado de la
/// sección): los `use` por módulo, las declaraciones con su
/// visibilidad y el conjunto de módulos, contra lo que se valida cada
/// ruta escrita.
#[derive(Debug, Clone, Default)]
pub(crate) struct TablaGlobs {
    usos: BTreeMap<String, UsosDeModulo>,
    items: Capa,
    hijos: Capa,
    modulos: BTreeSet<String>,
    nombre_a_dir: BTreeMap<String, String>,
    crate_dirs: BTreeSet<String>,
    /// T-RUST-19FZ: crate (directorio con `_`) → renombrados por
    /// sección (F3); la clase de cada contexto sale de su archivo.
    renombrados: BTreeMap<String, Renombrados>,
    /// Contexto de módulo → clase de dependencias de su archivo (F3).
    clase_contexto: BTreeMap<String, ClaseDep>,
}

impl TablaGlobs {
    fn segs(modulo: &str) -> Vec<String> {
        if modulo.is_empty() {
            Vec::new()
        } else {
            modulo.split("::").map(str::to_owned).collect()
        }
    }

    fn unir(segs: &[String]) -> String {
        segs.join("::")
    }

    /// El crate de un módulo: su primer segmento cuando nombra el
    /// directorio de un paquete del workspace; `""` en el paquete raíz.
    fn crate_de(&self, modulo: &str) -> String {
        match Self::segs(modulo).into_iter().next() {
            Some(first) if self.crate_dirs.contains(&first) => first,
            _ => String::new(),
        }
    }

    /// Cuántos segmentos iniciales de un contexto son su raíz de crate.
    fn raiz_len(&self, contexto: &[String]) -> usize {
        match contexto.first() {
            Some(first) if self.crate_dirs.contains(first) => 1,
            _ => 0,
        }
    }

    /// `M` está dentro de `T` (es `T` o un descendiente suyo); la raíz
    /// de un crate solo contiene a su propio crate.
    fn dentro(&self, t: &str, m: &str) -> bool {
        let ts = Self::segs(t);
        if ts.is_empty() {
            return self.crate_de(m) == self.crate_de(t);
        }
        let ms = Self::segs(m);
        ms.len() >= ts.len() && ms[..ts.len()] == ts[..]
    }

    /// Si lo que vive en `dueno` con visibilidad `vis` alcanza a
    /// `querier` (el módulo desde el que se lo nombra).
    fn visible(&self, vis: &VisMod, dueno: &str, querier: &str) -> bool {
        match vis {
            VisMod::Pub => true,
            VisMod::PubCrate => self.crate_de(dueno) == self.crate_de(querier),
            VisMod::PubSuper => {
                let ts = Self::segs(dueno);
                if ts.len() <= self.raiz_len(&ts) {
                    self.dentro(dueno, querier)
                } else {
                    self.dentro(&Self::unir(&ts[..ts.len() - 1]), querier)
                }
            }
            VisMod::Privada | VisMod::Desconocida => self.dentro(dueno, querier),
        }
    }

    /// Las rutas absolutas candidatas de la ruta escrita `w` vista
    /// desde `contexto`, en orden de ámbito: la ligadura por nombre
    /// del propio módulo manda; siguen `crate::`/`self::`/`super::`/
    /// otro crate del workspace, y por último lo relativo al módulo,
    /// a la raíz del crate y tal cual. El llamante valida cada
    /// candidata contra el proyecto (módulo conocido, ítem de un
    /// módulo conocido) y un comodín de fuera no valida ninguna.
    fn candidatos(
        &self,
        w: &[String],
        contexto: &[String],
        vistos: &mut BTreeSet<(String, String)>,
    ) -> Vec<Vec<String>> {
        let mut out: Vec<Vec<String>> = Vec::new();
        let Some(head) = w.first() else { return out };
        if let Some(usos) = self.usos.get(&Self::unir(contexto)) {
            if let Some(u) = usos.ligadura(head) {
                // La ligadura del módulo decide el primer segmento:
                // sus candidatas (sin reentrar en la misma ligadura)
                // son las únicas que se ofrecen.
                let clave = (Self::unir(contexto), head.clone());
                if vistos.insert(clave) {
                    for mut base in self.candidatos(&u.escrito, contexto, vistos) {
                        base.extend(w[1..].iter().cloned());
                        if !out.contains(&base) {
                            out.push(base);
                        }
                    }
                }
                return out;
            }
        }
        let raiz = self.raiz_len(contexto);
        let push = |c: Vec<String>, out: &mut Vec<Vec<String>>| {
            if !out.contains(&c) {
                out.push(c);
            }
        };
        if head == "crate" {
            let mut c = contexto[..raiz].to_vec();
            c.extend(w[1..].iter().cloned());
            push(c, &mut out);
            return out;
        }
        if head == "self" {
            let mut c = contexto.to_vec();
            c.extend(w[1..].iter().cloned());
            push(c, &mut out);
            return out;
        }
        if head == "super" {
            let mut ns = 0;
            while ns < w.len() && w[ns] == "super" {
                ns += 1;
            }
            if ns <= contexto.len().saturating_sub(raiz) {
                let mut c = contexto[..contexto.len() - ns].to_vec();
                c.extend(w[ns..].iter().cloned());
                push(c, &mut out);
            }
            return out;
        }
        // T-RUST-19FZ (F3): el renombrado de la sección que mira el
        // contexto manda sobre el nombre global, salvo que
        // `contexto::head` sea un modulo propio conocido (entonces
        // siguen las candidatas relativas de abajo, que lo encuentran
        // primero).
        // Sin renombrados para este crate no se arma la clave del
        // contexto (una cadena por candidata, en cada búsqueda).
        let clave_crate = contexto
            .first()
            .filter(|f| self.crate_dirs.contains(*f))
            .map(String::as_str)
            .unwrap_or_default();
        let renombrados = self.renombrados.get(clave_crate);
        let clase = renombrados.and_then(|_| {
            self.clase_contexto.get(&Self::unir(contexto)).copied()
        });
        if let Some(dir) = renombrados.and_then(|m| {
            m.dir_para(clase.unwrap_or_default(), head)
        }) {
            let mut relativo = contexto.to_vec();
            relativo.push(head.clone());
            if !self.modulos.contains(&Self::unir(&relativo)) {
                let mut c: Vec<String> =
                    if dir.is_empty() { Vec::new() } else { vec![dir.to_owned()] };
                c.extend(w[1..].iter().cloned());
                push(c, &mut out);
                return out;
            }
        }
        if let Some(dir) = self.nombre_a_dir.get(head) {
            // T-RUST-19FX: el directorio vacío es la raíz del paquete
            // raíz; su candidato no lleva prefijo.
            let mut c: Vec<String> = if dir.is_empty() { Vec::new() } else { vec![dir.clone()] };
            c.extend(w[1..].iter().cloned());
            push(c, &mut out);
            return out;
        }
        let mut relativo = contexto.to_vec();
        relativo.extend(w.iter().cloned());
        push(relativo, &mut out);
        let mut en_raiz = contexto[..raiz].to_vec();
        en_raiz.extend(w.iter().cloned());
        push(en_raiz, &mut out);
        push(w.to_vec(), &mut out);
        out
    }

    /// El módulo al que apunta la ruta escrita `w` desde `contexto`,
    /// si es un módulo del proyecto.
    fn modulo_resuelto(&self, w: &[String], contexto: &[String]) -> Option<String> {
        let mut vistos = BTreeSet::new();
        for c in self.candidatos(w, contexto, &mut vistos) {
            let s = Self::unir(&c);
            if self.modulos.contains(&s) {
                return Some(s);
            }
        }
        None
    }

    fn capa(&self, declarados: BTreeMap<String, BTreeMap<String, VisMod>>) -> Capa {
        use rayon::prelude::*;
        let grandes = self.usos.par_iter().filter(|(_, u)| u.globs.len() > GLOBS_PARA_INDICE);
        let indices = grandes
            .map(|(modulo, usos)| (modulo.clone(), self.indice_de(&declarados, modulo, usos)))
            .collect();
        Capa { declarados, indices }
    }

    /// The globs of `modulo` worth following for `nombre`.
    fn comodines_para<'a>(
        &'a self,
        capa: &Capa,
        modulo: &str,
        usos: &'a UsosDeModulo,
        nombre: &str,
    ) -> Vec<(&'a UsoMod, &'a str)> {
        let Some(indice) = capa.indices.get(modulo) else {
            return usos.comodines().collect();
        };
        let directos = indice.por_nombre.get(nombre).into_iter().flatten();
        directos
            .chain(&indice.siempre)
            .map(|&p| (&usos.lista[usos.globs[p].0], usos.globs[p].1.as_str()))
            .collect()
    }

    fn indice_de(
        &self,
        declarados: &BTreeMap<String, BTreeMap<String, VisMod>>,
        modulo: &str,
        usos: &UsosDeModulo,
    ) -> IndiceGlobs {
        let mut indice = IndiceGlobs::default();
        for (posicion, (_, destino)) in usos.globs.iter().enumerate() {
            let alla = self.usos.get(destino);
            if alla.is_some_and(|a| a.comodines().any(|(u, _)| self.visible(&u.vis, destino, modulo))) {
                indice.siempre.push(posicion);
                continue;
            }
            let propios = declarados.get(destino).into_iter().flat_map(|d| d.keys());
            let ligados = alla.into_iter().flat_map(|a| a.por_nombre.keys());
            let nombres: BTreeSet<&String> = propios.chain(ligados).collect();
            for nombre in nombres {
                indice.por_nombre.entry(nombre.clone()).or_default().push(posicion);
            }
        }
        indice
    }

    /// Every real path that `nombre` can have, asked for from each
    /// (module, who asks) of `inicio`: what a module declares wins, then what
    /// it imports by name (with its alias, following the chain), and last its
    /// own globs that reach who asks. Each pair is visited once: modules that
    /// import each other have too many paths between them to try them all.
    /// `ligaduras` holds the imports by name being followed, to cut cycles.
    fn origenes<'a>(
        &'a self,
        capa: &Capa,
        inicio: Vec<(&'a str, &'a str)>,
        nombre: &str,
        ligaduras: &mut Vec<(String, String)>,
    ) -> BTreeSet<Vec<String>> {
        let mut origenes: BTreeSet<Vec<String>> = BTreeSet::new();
        let mut vistos: HashSet<(&str, &str)> = inicio.iter().copied().collect();
        let mut cola = inicio;
        while let Some((modulo, querier)) = cola.pop() {
            if let Some(vis) = capa.declarados.get(modulo).and_then(|d| d.get(nombre)) {
                if self.visible(vis, modulo, querier) {
                    let mut ruta = Self::segs(modulo);
                    ruta.push(nombre.to_owned());
                    origenes.insert(ruta);
                }
                continue;
            }
            let Some(usos) = self.usos.get(modulo) else {
                continue;
            };
            if let Some(u) = usos.ligadura(nombre) {
                if self.visible(&u.vis, modulo, querier) {
                    origenes.extend(self.tras_ligadura(capa, u, modulo, querier, ligaduras));
                }
                continue;
            }
            for (u, destino) in self.comodines_para(capa, modulo, usos, nombre) {
                if self.visible(&u.vis, modulo, querier) && vistos.insert((destino, modulo)) {
                    cola.push((destino, modulo));
                }
            }
        }
        origenes
    }

    /// The real path behind an import by name of `modulo`: the first candidate
    /// that leads to a single one.
    fn tras_ligadura(
        &self,
        capa: &Capa,
        uso: &UsoMod,
        modulo: &str,
        querier: &str,
        ligaduras: &mut Vec<(String, String)>,
    ) -> Option<Vec<String>> {
        let clave = (modulo.to_owned(), uso.ligado.clone()?);
        if ligaduras.contains(&clave) {
            return None;
        }
        ligaduras.push(clave);
        let candidatos = self.candidatos(&uso.escrito, &Self::segs(modulo), &mut BTreeSet::new());
        let ruta = candidatos.iter().find_map(|candidato| {
            let (ultimo, padre) = candidato.split_last()?;
            let padre = Self::unir(padre);
            unico(self.origenes(capa, vec![(&padre, querier)], ultimo, ligaduras))
        });
        ligaduras.pop();
        ruta
    }

    /// The real path that `nombre` gets in `modulo` from the globs of that
    /// module, or nothing when none brings it, it is not visible, or two bring
    /// different things. What the module declares or imports by name is not
    /// answered here: what is written wins. Worked out when asked: with
    /// thousands of modules under a facade, all the answers are millions and
    /// very few are used.
    fn traido<'a>(&'a self, capa: &Capa, modulo: &'a str, nombre: &str) -> Option<String> {
        let usos = self.usos.get(modulo)?;
        let escrito = capa.declarados.get(modulo).is_some_and(|d| d.contains_key(nombre))
            || usos.por_nombre.contains_key(nombre);
        if escrito {
            return None;
        }
        let globs = self.comodines_para(capa, modulo, usos, nombre);
        let inicio: BTreeSet<(&str, &str)> = globs.iter().map(|(_, d)| (*d, modulo)).collect();
        let origenes = self.origenes(capa, inicio.into_iter().collect(), nombre, &mut Vec::new());
        unico(origenes).map(|ruta| ruta.join("::"))
    }

    /// The real path of the item `nombre` that a glob of `modulo` brings.
    pub(crate) fn item(&self, modulo: &str, nombre: &str) -> Option<String> {
        self.traido(&self.items, modulo, nombre)
    }

    /// The same for the modules those globs bring.
    pub(crate) fn modulo_hijo(&self, modulo: &str, nombre: &str) -> Option<String> {
        self.traido(&self.hijos, modulo, nombre)
    }
}

fn unico(mut origenes: BTreeSet<Vec<String>>) -> Option<Vec<String>> {
    if origenes.len() == 1 {
        origenes.pop_first()
    } else {
        None
    }
}

/// Arma la tabla de comodines, a la que se le pregunta por nombre (ver
/// [`TablaGlobs::item`] y [`TablaGlobs::modulo_hijo`]). Devuelve además, por
/// archivo, los contextos de módulo que sus `use` ligan (el del archivo y los
/// de sus módulos en línea), para quien solo sabe el archivo del sitio.
pub(crate) fn cargar_globs(
    fuentes: &BTreeMap<String, String>,
    declarados: BTreeMap<String, BTreeMap<String, VisMod>>,
    mods: &BTreeMap<String, VisMod>,
    nombre_a_dir: &BTreeMap<String, String>,
    renombrados: &BTreeMap<String, Renombrados>,
) -> (TablaGlobs, BTreeMap<String, Vec<String>>) {
    use rayon::prelude::*;
    let mut usos: BTreeMap<String, UsosDeModulo> = BTreeMap::new();
    let mut contextos: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut modulos: BTreeSet<String> = BTreeSet::new();
    modulos.insert(String::new());
    for v in nombre_a_dir.values() {
        modulos.insert(v.clone());
    }
    for m in declarados.keys() {
        prefijos_modulo(m, &mut modulos);
    }
    // Desarmar cada archivo es lo caro y no depende de los demás.
    let crudos: Vec<(&String, Vec<String>, Vec<UsoCrudo>)> = fuentes
        .par_iter()
        .map(|(rel, src)| {
            let filemod = modulo_de_rel(rel);
            let usos = if src.contains("use") { usos_en_modulos(src, &filemod) } else { Vec::new() };
            (rel, filemod, usos)
        })
        .collect();
    let mut clase_contexto: BTreeMap<String, ClaseDep> = BTreeMap::new();
    // Sin renombrado alguno en el proyecto, la clase por contexto
    // no se consulta nunca: no se arma el mapa.
    let con_clases = !renombrados.is_empty();
    for (rel, filemod, crudos_archivo) in crudos {
        prefijos_modulo(&filemod.join("::"), &mut modulos);
        // F3: la clase sale del archivo (src/tests/build.rs), no del
        // nombre del modulo. Si dos archivos comparten contexto (la
        // raiz de `src` y su `build.rs`), manda `Src`: es el contexto
        // que mas rutas trae, y el de `build.rs` ya no se distingue.
        let clase = clase_dep_de_rel(rel);
        let meter = |m: &mut BTreeMap<String, ClaseDep>, k: String, c: ClaseDep| {
            match m.get(&k) {
                Some(ClaseDep::Build) if c == ClaseDep::Src => {
                    m.insert(k, c);
                }
                Some(_) => {}
                None => {
                    m.insert(k, c);
                }
            }
        };
        if con_clases {
            meter(&mut clase_contexto, filemod.join("::"), clase);
        }
        let contextos_archivo = contextos.entry(rel.clone()).or_default();
        contextos_archivo.insert(filemod.join("::"));
        for crudo in crudos_archivo {
            let ctx = crudo.contexto.join("::");
            prefijos_modulo(&ctx, &mut modulos);
            if con_clases {
                meter(&mut clase_contexto, ctx.clone(), clase);
            }
            contextos_archivo.insert(ctx.clone());
            for (ligado, escrito, glob) in parse_use_items(&crudo.cuerpo) {
                usos.entry(ctx.clone()).or_default().agregar(UsoMod {
                    ligado: if glob { None } else { Some(ligado) },
                    escrito,
                    vis: crudo.vis.clone(),
                    glob,
                });
            }
        }
    }
    // T-RUST-19FX: los `mod x;` declarados son módulos del proyecto, y
    // un comodín también los trae, con su visibilidad.
    let mut hijos_mod: BTreeMap<String, BTreeMap<String, VisMod>> = BTreeMap::new();
    for (full, vis) in mods {
        modulos.insert(full.clone());
        let (padre, nombre) = match full.rsplit_once("::") {
            Some((p, n)) => (p.to_string(), n.to_string()),
            None => (String::new(), full.clone()),
        };
        hijos_mod.entry(padre).or_default().insert(nombre, vis.clone());
    }
    let mut tabla = TablaGlobs {
        usos,
        items: Capa::default(),
        hijos: Capa::default(),
        modulos,
        nombre_a_dir: nombre_a_dir.clone(),
        crate_dirs: nombre_a_dir.values().cloned().collect(),
        renombrados: renombrados.clone(),
        clase_contexto,
    };
    // Where each glob points depends on the module that writes it, not on the
    // name asked for: worked out once.
    let destinos: Vec<Vec<(usize, String)>> = tabla
        .usos
        .par_iter()
        .map(|(modulo, usos)| {
            let contexto = TablaGlobs::segs(modulo);
            let globs = usos.lista.iter().enumerate().filter(|(_, u)| u.glob);
            globs
                .filter_map(|(i, u)| Some((i, tabla.modulo_resuelto(&u.escrito, &contexto)?)))
                .collect()
        })
        .collect();
    for (usos, globs) in tabla.usos.values_mut().zip(destinos) {
        usos.globs = globs;
    }
    tabla.items = tabla.capa(declarados);
    tabla.hijos = tabla.capa(hijos_mod);
    let contextos = contextos.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect();
    (tabla, contextos)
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
    /// Visibilidad escrita ante `mod` (T-RUST-19FX).
    vis: VisMod,
}

/// La visibilidad que precede al `mod` en `toks[i]`: `pub`, `pub(…)`
/// o ninguna (privada), con la misma lectura que los `use`.
fn vis_antes_mod(toks: &[Tok], i: usize) -> VisMod {
    if i == 0 {
        return VisMod::Privada;
    }
    if toks[i - 1] == Tok::Ident("pub".to_owned()) {
        return VisMod::Pub;
    }
    if toks[i - 1] == Tok::Punct(')') {
        for start in i.saturating_sub(16)..i {
            if toks[start] == Tok::Ident("pub".to_owned())
                && toks.get(start + 1) == Some(&Tok::Punct('('))
            {
                let inner = &toks[start + 2..i - 1];
                let tiene = |n: &str| inner.contains(&Tok::Ident(n.to_owned()));
                if tiene("in") {
                    return VisMod::Desconocida;
                }
                if tiene("crate") {
                    return VisMod::PubCrate;
                }
                if tiene("super") {
                    return VisMod::PubSuper;
                }
                if tiene("self") {
                    return VisMod::Privada;
                }
                return VisMod::Desconocida;
            }
        }
    }
    VisMod::Privada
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
                                vis: vis_antes_mod(&toks, i),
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
                                vis: vis_antes_mod(&toks, i),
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

/// Los `mod` que un archivo declara: (módulo padre, nombre, visibilidad)
/// con el módulo del archivo ya antepuesto (T-RUST-19FX). Es la misma
/// lectura [`decls_mod`] que sigue la cadena de módulos reales.
pub(crate) fn mods_declarados(
    src: &str,
    filemod: &[String],
) -> Vec<(String, String, VisMod)> {
    decls_mod(src)
        .into_iter()
        .map(|d| {
            let mut padre = filemod.to_vec();
            padre.extend(d.inline);
            (padre.join("::"), d.nombre, d.vis)
        })
        .collect()
}

/// The directory name of the package `rel` belongs to, with the extractor's
/// own rule.
pub(crate) fn crate_dir_de_rel(rel: &str) -> Option<&str> {
    package_dir_of_rel(rel).and_then(|dir| dir.rsplit('/').next())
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
    let Some((top, tail)) = rel_in_package(rel).split_once('/') else {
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
    let Some((top, tail)) = rel_in_package(rel).split_once('/') else {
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
