//! T-RUST-19CV: subcomandos del propio proyecto que perdieron su invocación
//! de producción, para `--diff` y `mcview_diff`.
//!
//! Se parte por los archivos que cambian entre la base y HEAD: una invocación
//! que perdió a quien la lanzaba vive necesariamente en un archivo que cambió
//! (si el archivo no cambió, la llamada sigue igual en HEAD). El resto de HEAD
//! se recorre solo si queda alguna candidata: ahí están la respuesta de «¿la
//! movieron a otro archivo?» y el conjunto completo de literales que decide si
//! el subcomando todavía existe.
//!
//! Lo que no se ve no tiene fila: scripts de shell, comandos armados en texto
//! y lenguajes distintos de Python y Rust (`mcview_extract::lanzamientos_for_path`
//! solo sabe leer esos dos). La ayuda de `--diff` lo dice.

use crate::cmd_common::{git_bytes, nul_names, RepoPaths};
use mcview_extract::{lanzamientos_for_path, Lanzamiento, Lanzamientos};
use mcview_facts::{Config, DirExcludes};
use mcview_views::diff::InvocacionPerdida;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Una invocación de producción y el archivo que la contiene.
struct Visto {
    file: String,
    l: Lanzamiento,
}

/// Lo que un lado del diff aporta: sus invocaciones de producción y sus
/// literales de cadena de producción.
#[derive(Default)]
struct Lado {
    invocaciones: Vec<Visto>,
    literales: BTreeSet<String>,
}

impl Lado {
    /// Suma un archivo leído. `area_test` viene de la configuración; `l.test`
    /// ya cubre la función contenedora.
    fn add(&mut self, file: &str, l: Lanzamientos, area_test: bool) {
        for i in l.invocaciones {
            if area_test || i.test {
                continue;
            }
            self.invocaciones.push(Visto {
                file: file.to_owned(),
                l: i,
            });
        }
        for x in l.literales {
            if area_test || x.test {
                continue;
            }
            self.literales.insert(x.value);
        }
    }

    fn palabras(&self) -> BTreeSet<Vec<String>> {
        self.invocaciones
            .iter()
            .map(|v| v.l.palabras.clone())
            .collect()
    }
}

/// Las filas de `invocaciones_perdidas` para `--diff REF` contra el árbol de
/// trabajo. `repo` es el toplevel de git y `cfg_path` el toml del proyecto.
pub(crate) fn perdidas(
    repo: &Path,
    cfg_path: &str,
    reference: &str,
) -> Result<Vec<InvocacionPerdida>, String> {
    let cfg = Config::load(Path::new(cfg_path))?;
    let root = cfg.root.clone();
    let rutas = RepoPaths::new(&root, repo);
    let area_test = |file: &str| cfg.area_of(file) == "test";

    let mut cambiados: BTreeSet<String> = nul_names(git_bytes(
        repo,
        &[
            "diff",
            "-z",
            "--no-renames",
            "--name-only",
            reference,
            "--",
            &rutas.scope,
        ],
    )?)
    .into_iter()
    .collect();
    cambiados.extend(nul_names(git_bytes(
        repo,
        &[
            "ls-files",
            "-z",
            "--others",
            "--exclude-standard",
            "--",
            &rutas.scope,
        ],
    )?));
    // `--no-renames`: un rename es un borrado más un alta, y la base del
    // borrado es justo donde puede vivir la invocación perdida.
    let mut excludes = cfg.dir_excludes();
    cambiados.retain(|repo_path| {
        rutas
            .rel(repo_path)
            .map(|file| !podado(&mut excludes, &file))
            .unwrap_or(false)
    });

    // La base: el contenido del commit de cada archivo cambiado, exista o no
    // en HEAD. Una invocación perdida vive ahí y en ningún otro lado: si el
    // archivo no cambió, la llamada sigue igual.
    let mut base = Lado::default();
    for repo_path in &cambiados {
        let Some(file) = rutas.rel(repo_path) else {
            continue;
        };
        if let Ok(raw) = git_bytes(repo, &["show", &format!("{reference}:{repo_path}")]) {
            let src = String::from_utf8_lossy(&raw);
            if let Some(l) = lanzamientos_for_path(&file, &src) {
                base.add(&file, l, area_test(&file));
            }
        }
    }
    // Sin ninguna invocación en la base no hay nada que perder: no se lee
    // HEAD ni un archivo más.
    if base.invocaciones.is_empty() {
        return Ok(Vec::new());
    }

    // HEAD: primero los archivos cambiados; el resto solo si queda alguna
    // candidata sin resolver.
    let mut head = Lado::default();
    for repo_path in &cambiados {
        let Some(file) = rutas.rel(repo_path) else {
            continue;
        };
        if let Ok(src) = std::fs::read_to_string(root.join(&file)) {
            if let Some(l) = lanzamientos_for_path(&file, &src) {
                head.add(&file, l, area_test(&file));
            }
        }
    }
    let mut head_words = head.palabras();
    let falta = |words: &BTreeSet<Vec<String>>| {
        base.invocaciones
            .iter()
            .any(|v| !words.contains(&v.l.palabras))
    };
    if falta(&head_words) {
        for repo_path in nul_names(git_bytes(
            repo,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
                "--",
                &rutas.scope,
            ],
        )?) {
            if cambiados.contains(&repo_path) {
                continue;
            }
            let Some(file) = rutas.rel(&repo_path) else {
                continue;
            };
            if podado(&mut excludes, &file) {
                continue;
            }
            let Ok(src) = std::fs::read_to_string(root.join(&file)) else {
                continue;
            };
            if let Some(l) = lanzamientos_for_path(&file, &src) {
                head.add(&file, l, area_test(&file));
            }
        }
        head_words = head.palabras();
    }

    let declarados = declarados(&root);
    let mut filas: BTreeMap<Vec<String>, BTreeSet<String>> = BTreeMap::new();
    for v in &base.invocaciones {
        let i = &v.l;
        let propio = match &i.binario {
            // Un binario literal solo cuenta si el proyecto lo declara: el
            // `git diff` no es el `diff` propio aunque exista ese subcomando.
            Some(b) => declarados.contains(&bin_name(b)),
            // Una variable no dice qué binario es: todas las palabras deben
            // vivir como literales en código de producción de HEAD.
            None => i.palabras.iter().all(|w| head.literales.contains(w)),
        };
        if !propio || head_words.contains(&i.palabras) {
            continue;
        }
        // Si el subcomando también se borró no queda su literal en HEAD: el
        // retiro fue completo y no hay aviso.
        if !i.palabras.iter().all(|w| head.literales.contains(w)) {
            continue;
        }
        filas
            .entry(i.palabras.clone())
            .or_default()
            .insert(format!("{}:{}", v.file, i.line));
    }
    Ok(filas
        .into_iter()
        .map(|(palabras, evidencia)| InvocacionPerdida {
            palabras,
            evidencia: evidencia.into_iter().collect(),
        })
        .collect())
}

/// ¿La ruta (archivo) cae bajo una carpeta podada? `DirExcludes` decide por
/// carpeta, así que se prueban sus ancestros, de la más cercana a la raíz.
fn podado(excludes: &mut DirExcludes, file: &str) -> bool {
    let mut dir = file;
    while let Some((parent, _)) = dir.rsplit_once('/') {
        if excludes.is_excluded(parent) {
            return true;
        }
        dir = parent;
    }
    false
}

/// Nombre del binario que un literal nombra: último componente, sin `.exe`
/// (`/usr/bin/relay` → `relay`, `relay.exe` → `relay`).
fn bin_name(b: &str) -> String {
    Path::new(b)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| b.to_owned())
}

/// Los binarios que el proyecto declara: `[package].name` y `[[bin]].name` de
/// cada crate del workspace, y las claves de `[project.scripts]` del
/// `pyproject.toml`.
fn declarados(root: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if root.join("Cargo.toml").is_file() {
        for krate in crate::init::rust::rust_crates(root, &[]) {
            let manifest = if krate.is_empty() {
                root.join("Cargo.toml")
            } else {
                root.join(&krate).join("Cargo.toml")
            };
            let Ok(t) = std::fs::read_to_string(&manifest)
                .map_err(|_| ())
                .and_then(|s| toml::from_str::<toml::Value>(&s).map_err(|_| ()))
            else {
                continue;
            };
            if let Some(n) = t
                .get("package")
                .and_then(|p| p.get("name"))
                .and_then(|n| n.as_str())
            {
                out.insert(n.to_owned());
            }
            for b in t.get("bin").and_then(|b| b.as_array()).into_iter().flatten() {
                if let Some(n) = b.get("name").and_then(|n| n.as_str()) {
                    out.insert(n.to_owned());
                }
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(root.join("pyproject.toml")) {
        out.extend(pyproject_script_names(&text));
    }
    out
}

/// Claves de `[project.scripts]`: el comando que el paquete instala.
fn pyproject_script_names(src: &str) -> Vec<String> {
    let Some(pos) = src.find("[project.scripts]") else {
        return Vec::new();
    };
    let rest = &src[pos + "[project.scripts]".len()..];
    let block = match rest.find("\n[") {
        Some(e) => &rest[..e],
        None => rest,
    };
    let mut out = Vec::new();
    for line in block.lines() {
        let Some((k, _)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim().trim_matches('"').trim_matches('\'');
        if !k.is_empty() && !k.starts_with('#') {
            out.push(k.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_binario_es_el_ultimo_componente_sin_exe() {
        assert_eq!(bin_name("relay"), "relay");
        assert_eq!(bin_name("/usr/local/bin/relay"), "relay");
        assert_eq!(bin_name("relay.exe"), "relay");
    }

    #[test]
    fn pyproject_toma_las_claves_de_scripts() {
        let src = "[project]\nname = \"x\"\n\n[project.scripts]\nrelay = \"relay.main:main\"\n\"otro\" = \"o:m\"\n\n[tool.otro]\nx = 1\n";
        assert_eq!(pyproject_script_names(src), ["relay", "otro"]);
    }

    #[test]
    fn poda_por_carpeta_ancestra() {
        let mut e = DirExcludes::new();
        e.builtin("target");
        assert!(podado(&mut e, "target/debug/x.rs"));
        assert!(!podado(&mut e, "crates/target.rs"));
    }
}
