use std::collections::BTreeMap;
use std::path::Path;

use mcview_views::signals::DIRS_TEST;

use super::common::{cabecera_generada, Findings, AUX_DIRS, EXAMPLE_DIRS};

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

/// Encabezado de un fuente Go: el nombre del paquete (`""` sin cláusula
/// `package`) y si una restricción lo marca `ignore`, la convención de los
/// generadores que se corren a mano: ninguna compilación normal lo incluye.
/// Salta el BOM, los blancos y los comentarios de línea y de bloque.
fn encabezado_go(texto: &str) -> (&str, bool) {
    let mut ignorado = false;
    let mut resto = texto.trim_start_matches('\u{feff}').trim_start();
    loop {
        if let Some(r) = resto.strip_prefix("//") {
            let (linea, sigue) = r.split_once('\n').unwrap_or((r, ""));
            ignorado |= restriccion_ignore(linea);
            resto = sigue.trim_start();
        } else if let Some(r) = resto.strip_prefix("/*") {
            resto = r.split_once("*/").map_or("", |(_, sigue)| sigue).trim_start();
        } else {
            break;
        }
    }
    let nombre = resto
        .strip_prefix("package")
        .filter(|r| r.starts_with(char::is_whitespace))
        .map_or("", str::trim_start);
    let fin = nombre
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(nombre.len());
    (&nombre[..fin], ignorado)
}

/// `true` si el comentario (sin su `//`) exige la etiqueta `ignore`:
/// `go:build ignore`, `go:build ignore && x` o `+build ignore`. Con una
/// alternativa (`ignore || linux`, `+build ignore linux`) no la exige.
fn restriccion_ignore(comentario: &str) -> bool {
    if let Some(expr) = comentario.strip_prefix("go:build ") {
        return !expr.contains("||") && expr.split("&&").any(|t| t.trim() == "ignore");
    }
    comentario.trim().strip_prefix("+build ").is_some_and(|grupos| {
        grupos
            .split_whitespace()
            .all(|g| g.split(',').any(|t| t == "ignore"))
    })
}

/// Carpetas que no declaran producto, ni como programa ni como paquete:
/// las que `go build ./...` salta (`testdata`, `_x`, `.x`), ejemplos,
/// tests, `scratch*` y auxiliares. Bajo `cmd/` una carpeta auxiliar sí es
/// un programa (`cmd/bench/main.go`).
fn fuera_de_producto(rel: &str) -> bool {
    let mut carpetas: Vec<&str> = rel.split('/').collect();
    carpetas.pop();
    let en_cmd = carpetas.contains(&"cmd");
    carpetas.iter().any(|s| {
        *s == "testdata"
            || s.starts_with(['_', '.'])
            || s.starts_with("scratch")
            || EXAMPLE_DIRS.contains(s)
            || DIRS_TEST.contains(s)
            || (AUX_DIRS.contains(s) && !en_cmd)
    })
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
/// los de [`fuera_de_producto`] no. Un módulo sin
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
        if rel.ends_with("_test.go") || fuera_de_producto(rel) {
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
        if paquete == "main" {
            if tiene_func(&texto, "main") {
                bins.push((rel.clone(), "package main with func main()".to_string()));
            }
            continue;
        }
        if rel.split('/').any(|s| s == "internal") {
            continue;
        }
        let dir = rel
            .rsplit_once('/')
            .map(|(d, _)| d.to_string())
            .unwrap_or_else(|| ".".to_string());
        paquetes.entry(dir).or_insert_with(|| paquete.to_owned());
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
