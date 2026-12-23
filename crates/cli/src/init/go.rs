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

/// Nombre del paquete de un fuente Go (`package server` → `server`):
/// la primera cláusula `package` tras blancos y comentarios, como la
/// lee el extractor. `""` si no hay.
fn paquete_de(texto: &str) -> String {
    for linea in texto.lines() {
        let linea = linea.trim_start();
        if linea.is_empty() || linea.starts_with("//") {
            continue;
        }
        if let Some(rest) = linea.strip_prefix("package") {
            if rest.starts_with(|c: char| c == ' ' || c == '\t') {
                return rest
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_owned();
            }
        }
        return String::new();
    }
    String::new()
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
        let paquete = paquete_de(&texto);
        if paquete.is_empty() {
            continue;
        }
        let en_ejemplo = rel.split('/').any(|s| EXAMPLE_DIRS.contains(&s));
        if paquete == "main" {
            if !en_ejemplo && tiene_func(&texto, "main") {
                bins.push((rel.clone(), "package main with func main()".to_string()));
            }
            continue;
        }
        // Paquete candidato a API de biblioteca: fuera de ejemplos,
        // `internal/`, tests y carpetas auxiliares.
        let fuera = rel.split('/').any(|s| {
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
