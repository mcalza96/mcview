use std::collections::BTreeMap;
use std::path::Path;

use mcview_views::signals::DIRS_TEST;

use super::common::{cabecera_generada, Findings, EXAMPLE_DIRS};

/// Ruta del módulo del `go.mod` de `root` (`module example.com/m`):
/// `""` sin manifiesto o sin línea `module`. Solo la primera línea que
/// manda vale, como `go list -m`.
pub(crate) fn go_module_of(root: &Path) -> String {
    let text = match std::fs::read_to_string(root.join("go.mod")) {
        Ok(t) => t,
        Err(_) => return String::new(),
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("module") {
            let path = rest.trim();
            if !path.is_empty() && path.chars().all(|c| !c.is_whitespace()) {
                return path.to_owned();
            }
            return String::new();
        }
    }
    String::new()
}

/// Valor de una expresión de etiquetas con tres estados: la etiqueta
/// `ignore` (la convención de los generadores que corren a mano con
/// `-tags ignore`) no la pone ninguna compilación normal, así que vale
/// falsa; cualquier otra etiqueta de plataforma se ignora como
/// desconocida. Solo interesa si la expresión es falsa siempre.
#[derive(Clone, Copy, PartialEq)]
enum Tri {
    Si,
    No,
    Ignora,
}

fn tri_tag(tag: &str) -> Tri {
    if tag == "ignore" {
        Tri::No
    } else {
        Tri::Ignora
    }
}

fn tri_not(v: Tri) -> Tri {
    match v {
        Tri::Si => Tri::No,
        Tri::No => Tri::Si,
        Tri::Ignora => Tri::Ignora,
    }
}

fn tri_and(a: Tri, b: Tri) -> Tri {
    if a == Tri::No || b == Tri::No {
        Tri::No
    } else if a == Tri::Si && b == Tri::Si {
        Tri::Si
    } else {
        Tri::Ignora
    }
}

fn tri_or(a: Tri, b: Tri) -> Tri {
    if a == Tri::Si || b == Tri::Si {
        Tri::Si
    } else if a == Tri::No && b == Tri::No {
        Tri::No
    } else {
        Tri::Ignora
    }
}

/// Una expresión `//go:build` evaluada con `ignore` = falsa y el resto
/// desconocido. `None` si no parsea (no demuestra nada).
fn go_build_falsa(expr: &str) -> Option<bool> {
    let toks: Vec<char> = expr.chars().collect();
    let mut p = TriParser { toks: &toks, i: 0 };
    let v = p.or()?;
    if p.i != toks.len() {
        return None;
    }
    Some(v == Tri::No)
}

struct TriParser<'a> {
    toks: &'a [char],
    i: usize,
}

impl TriParser<'_> {
    fn blanks(&mut self) {
        while self.i < self.toks.len() && self.toks[self.i].is_whitespace() {
            self.i += 1;
        }
    }

    fn eat(&mut self, s: &str) -> Option<()> {
        self.blanks();
        let want: Vec<char> = s.chars().collect();
        if self.toks.len() - self.i >= want.len()
            && self.toks[self.i..self.i + want.len()] == want[..]
        {
            self.i += want.len();
            Some(())
        } else {
            None
        }
    }

    fn or(&mut self) -> Option<Tri> {
        let mut v = self.and()?;
        while self.eat("||").is_some() {
            v = tri_or(v, self.and()?);
        }
        Some(v)
    }

    fn and(&mut self) -> Option<Tri> {
        let mut v = self.unary()?;
        while self.eat("&&").is_some() {
            v = tri_and(v, self.unary()?);
        }
        Some(v)
    }

    fn unary(&mut self) -> Option<Tri> {
        self.blanks();
        if self.toks.get(self.i) == Some(&'!') {
            self.i += 1;
            return Some(tri_not(self.unary()?));
        }
        if self.eat("(").is_some() {
            let v = self.or()?;
            self.eat(")")?;
            return Some(v);
        }
        let start = self.i;
        while self.i < self.toks.len()
            && (self.toks[self.i].is_ascii_alphanumeric() || self.toks[self.i] == '_')
        {
            self.i += 1;
        }
        if self.i == start {
            return None;
        }
        let tag: String = self.toks[start..self.i].iter().collect();
        Some(tri_tag(&tag))
    }
}

/// Una línea `// +build` (el espacio es OR, la coma AND, las líneas
/// entre sí AND) falsa siempre con `ignore` = falsa.
fn plus_build_falsa(lineas: &[String]) -> bool {
    !lineas.is_empty()
        && lineas.iter().any(|linea| {
            let grupos: Vec<&str> = linea.split_whitespace().collect();
            !grupos.is_empty()
                && grupos.iter().all(|g| {
                    !g.is_empty()
                        && g.split(',').any(|t| {
                            let (neg, tag) = match t.strip_prefix('!') {
                                Some(sin) => (true, sin),
                                None => (false, t),
                            };
                            let v = tri_tag(tag);
                            (if neg { tri_not(v) } else { v }) == Tri::No
                        })
                })
        })
}

/// Encabezado de un fuente Go: el nombre del paquete y si las
/// restricciones de compilación de la cabecera lo excluyen siempre
/// (un `//go:build ignore` de generador, o su `// +build ignore`).
/// La cláusula `package` se busca tras blancos y comentarios de línea
/// y de bloque, como la lee el extractor; un `//go:build` dentro de un
/// comentario de bloque no cuenta. `("", _)` sin cláusula `package`.
fn encabezado_go(texto: &str) -> (String, bool) {
    let mut chars = texto.chars().peekable();
    let mut build: Option<String> = None;
    let mut plus: Vec<String> = Vec::new();
    // Comentarios y blancos hasta la cláusula `package`.
    loop {
        match chars.peek() {
            Some(c) if c.is_whitespace() => {
                chars.next();
            }
            Some('/') => {
                let mut resto = chars.clone();
                resto.next();
                match resto.peek() {
                    Some('/') => {
                        chars.next();
                        chars.next();
                        let mut comentario = String::new();
                        for c in chars.by_ref() {
                            if c == '\n' {
                                break;
                            }
                            comentario.push(c);
                        }
                        if let Some(expr) = comentario.strip_prefix("go:build") {
                            if expr.is_empty()
                                || expr.starts_with(|c: char| c == ' ' || c == '\t')
                            {
                                build = Some(expr.trim().to_owned());
                            }
                        } else if let Some(body) = comentario.trim().strip_prefix("+build") {
                            if body.is_empty()
                                || body.starts_with(|c: char| c == ' ' || c == '\t')
                            {
                                plus.push(body.trim().to_owned());
                            }
                        }
                    }
                    Some('*') => {
                        chars.next();
                        chars.next();
                        let mut cerrado = false;
                        let mut prev = '\0';
                        for c in chars.by_ref() {
                            if prev == '*' && c == '/' {
                                cerrado = true;
                                break;
                            }
                            prev = c;
                        }
                        if !cerrado {
                            return (String::new(), false);
                        }
                    }
                    _ => break,
                }
            }
            _ => break,
        }
    }
    let mut paquete = String::new();
    for esperado in "package".chars() {
        if chars.next() != Some(esperado) {
            return (String::new(), false);
        }
    }
    match chars.peek() {
        Some(c) if c.is_whitespace() => {
            chars.next();
        }
        _ => return (String::new(), false),
    }
    // Blanco y comentarios entre `package` y el nombre también separan.
    loop {
        match chars.peek() {
            Some(c) if c.is_whitespace() => {
                chars.next();
            }
            Some('/') => {
                let mut resto = chars.clone();
                resto.next();
                match resto.peek() {
                    Some('/') => {
                        for c in chars.by_ref() {
                            if c == '\n' {
                                break;
                            }
                        }
                    }
                    Some('*') => {
                        chars.next();
                        chars.next();
                        let mut cerrado = false;
                        let mut prev = '\0';
                        for c in chars.by_ref() {
                            if prev == '*' && c == '/' {
                                cerrado = true;
                                break;
                            }
                            prev = c;
                        }
                        if !cerrado {
                            return (String::new(), false);
                        }
                    }
                    _ => break,
                }
            }
            _ => break,
        }
    }
    for c in chars.by_ref() {
        if c.is_ascii_alphanumeric() || c == '_' {
            paquete.push(c);
        } else {
            break;
        }
    }
    if paquete.is_empty() {
        return (String::new(), false);
    }
    let excluido = match &build {
        Some(expr) => go_build_falsa(expr).unwrap_or(false),
        None => plus_build_falsa(&plus),
    };
    (paquete, excluido)
}

/// `func <nombre>(` de nivel superior en el texto: la línea (tras el
/// sangrado) empieza `func <nombre>` seguido de `(` o blanco. Un método
/// (`func (t T) <nombre>(`) no cuenta: arranca con el receptor.
fn tiene_func(texto: &str, nombre: &str) -> bool {
    texto.lines().any(|linea| {
        let linea = linea.trim_start();
        let Some(rest) = linea.strip_prefix("func") else {
            return false;
        };
        if !rest.starts_with(|c: char| c == ' ' || c == '\t') {
            return false;
        }
        let rest = rest.trim_start();
        let Some(tail) = rest.strip_prefix(nombre) else {
            return false;
        };
        matches!(tail.chars().next(), Some('(' | ' ' | '\t'))
    })
}

/// Detección Go (T-ONB-01): lee la ruta del módulo del `go.mod` raíz y
/// declara el producto. Cada archivo no generado, no de test, con
/// `package main` y `func main()` —incluidos los `cmd/*/main.go`— va a
/// `dirs` y a `product_dirs` con su procedencia, como los bins de Rust;
/// los de carpetas de ejemplo siguen siendo ejemplos. Un módulo sin
/// ningún `main` es una biblioteca: los paquetes que no estén bajo
/// `internal/` se declaran en la clave nueva `[roots] go_packages`
/// (carpetas de paquete, sin recursión), nunca en `dirs`.
pub(crate) fn detect_go(root: &Path, go_files: &[String], out: &mut Findings) {
    let module = go_module_of(root);
    if !module.is_empty() {
        out.notes.push(format!("go.mod module {module}"));
    }
    out.go_module = module;

    let mut rels: Vec<String> = go_files.to_vec();
    rels.sort();
    rels.dedup();
    let mut bins: Vec<(String, String)> = Vec::new();
    let mut paquetes: BTreeMap<String, String> = BTreeMap::new();
    for rel in &rels {
        if rel.ends_with("_test.go") {
            continue;
        }
        let texto = match std::fs::read_to_string(root.join(rel)) {
            Ok(t) => t,
            Err(_) => continue,
        };
        if cabecera_generada(&texto) {
            continue;
        }
        let (paquete, excluido) = encabezado_go(&texto);
        if paquete.is_empty() || excluido {
            continue;
        }
        let en_ejemplo = rel.split('/').any(|s| EXAMPLE_DIRS.contains(&s));
        // `testdata/` no lo compila nunca `go build`: es material de
        // tests, no producto, ni como bin ni como paquete.
        let en_testdata = rel.split('/').any(|s| s == "testdata");
        if paquete == "main" {
            if !en_ejemplo && !en_testdata && tiene_func(&texto, "main") {
                bins.push((rel.clone(), "package main with func main()".to_string()));
            }
            continue;
        }
        // Paquete candidato a API de biblioteca: fuera de ejemplos,
        // `internal/`, tests y carpetas auxiliares.
        let fuera = en_testdata
            || rel.split('/').any(|s| {
                s == "internal"
                    || EXAMPLE_DIRS.contains(&s)
                    || DIRS_TEST.contains(&s)
                    || super::common::AUX_DIRS.contains(&s)
                    || s.starts_with("scratch")
            });
        if en_ejemplo || fuera {
            continue;
        }
        let dir = rel
            .rsplit_once('/')
            .map(|(d, _)| d.to_string())
            .unwrap_or_else(|| ".".to_string());
        paquetes.entry(dir).or_insert(paquete);
    }
    if bins.is_empty() {
        out.go_packages = paquetes
            .into_iter()
            .map(|(dir, paquete)| {
                (
                    dir,
                    format!(
                        "package {paquete} (library: the module has no main, its exported names are the API)"
                    ),
                )
            })
            .collect();
    }
    out.go_bins = bins;
}
