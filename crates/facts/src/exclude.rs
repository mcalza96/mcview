//! `[exclude].dirs`: una sola regla decide qué carpeta se poda de un recorrido.
//!
//! Formas de una entrada (T-RUST-19DT), relativas a la raíz del proyecto:
//!
//! - nombre simple (`node_modules`): cualquier carpeta con ese nombre, a
//!   cualquier profundidad. Es lo que hacía antes;
//! - nombre con barra final (`target/`): lo mismo que sin la barra. La barra
//!   solo marca que es un directorio (como en `.gitignore`), así que
//!   `target/` también poda un `target/` anidado;
//! - ruta (`crates/views/tests/golden/`): esa ruta exacta desde la raíz. Una
//!   copia de la misma cola en otro lugar no calza, y el subárbol entero queda
//!   fuera porque el recorrido se poda en esa carpeta.
//!
//! Las rutas se comparan siempre con `/`, también en Windows: quien llama
//! pasa la ruta relativa ya normalizada (ver [`relative_dir`]).
//!
//! `mcview.toml` del repo: `target/` poda el `target/` de la raíz y cualquier
//! otro; `crates/views/tests/golden/` poda ese fixture exacto. Las entradas
//! viejas `views/`, `graph/`, `render/` y `extraction/` eran carpetas del
//! Python retirado: como nombre habrían podado `crates/views` y
//! `crates/graph` completos, así que se quitaron del toml.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

/// Una entrada de `[exclude].dirs`, ya interpretada.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DirRule {
    /// Nombre de carpeta, en cualquier profundidad.
    Name(String),
    /// Ruta exacta desde la raíz del proyecto, con `/`.
    Path(String),
}

impl DirRule {
    /// Interpreta una entrada tal como se escribe en el toml.
    pub fn parse(entry: &str) -> DirRule {
        let mut s = entry.replace('\\', "/");
        while let Some(rest) = s.strip_prefix("./") {
            s = rest.to_owned();
        }
        let s = s.trim_end_matches('/');
        if s.contains('/') {
            DirRule::Path(s.to_owned())
        } else {
            DirRule::Name(s.to_owned())
        }
    }

    /// `rel` es la carpeta respecto de la raíz, con `/` y sin barra final.
    pub fn matches(&self, rel: &str) -> bool {
        match self {
            DirRule::Name(name) => rel.rsplit('/').next() == Some(name.as_str()),
            DirRule::Path(path) => rel == path,
        }
    }
}

/// La ruta de `dir` respecto de `root`, con `/` en todo sistema.
pub fn relative_dir(root: &Path, dir: &Path) -> String {
    dir.strip_prefix(root)
        .unwrap_or(dir)
        .to_string_lossy()
        .replace('\\', "/")
}

struct Entry {
    raw: String,
    rule: DirRule,
    /// Viene de `[exclude].dirs`: avisa si no calza con ninguna carpeta.
    declared: bool,
    matched: bool,
}

/// Las entradas de `[exclude].dirs` (más las fijas del proyecto) y cuáles
/// calzaron en un recorrido. Se usa con `&mut` porque recuerda lo calzado.
pub struct DirExcludes {
    entries: Vec<Entry>,
    /// Si `warn_unmatched` habla. Apagado en las copias que mcview arma por
    /// su cuenta (la base de `--diff`): el aviso habla del árbol del usuario.
    announce: bool,
}

impl Default for DirExcludes {
    fn default() -> DirExcludes {
        DirExcludes {
            entries: Vec::new(),
            announce: true,
        }
    }
}

impl DirExcludes {
    pub fn new() -> DirExcludes {
        DirExcludes::default()
    }

    /// Las mismas reglas sin aviso: para una copia que mcview hizo (la base
    /// de `--diff`), no para el árbol del usuario.
    pub fn quiet(mut self) -> DirExcludes {
        self.announce = false;
        self
    }

    /// Suma una entrada declarada por el usuario: si no calza, avisa.
    pub fn declare(&mut self, entry: &str) {
        self.entries.push(Entry {
            raw: entry.to_owned(),
            rule: DirRule::parse(entry),
            declared: true,
            matched: false,
        });
    }

    /// Suma una carpeta fija del proyecto: poda, pero no avisa si no aparece.
    pub fn builtin(&mut self, entry: &str) {
        self.entries.push(Entry {
            raw: entry.to_owned(),
            rule: DirRule::parse(entry),
            declared: false,
            matched: false,
        });
    }

    /// La única decisión: ¿se poda la carpeta `rel` (con `/`, desde la raíz)?
    pub fn is_excluded(&mut self, rel: &str) -> bool {
        let mut hit = false;
        for entry in &mut self.entries {
            if entry.rule.matches(rel) {
                entry.matched = true;
                hit = true;
            }
        }
        hit
    }

    /// Las entradas declaradas que no calzaron con ninguna carpeta.
    /// Una ruta que ya cayó dentro de otra regla calzada no sobra.
    pub fn unmatched(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for (i, entry) in self.entries.iter().enumerate() {
            if !entry.declared || entry.matched {
                continue;
            }
            let DirRule::Path(path) = &entry.rule else {
                out.push(&entry.raw);
                continue;
            };
            // Sombreada si otra regla calzada excluye la ruta o un ancestro
            // suyo (el recorrido se podó antes de llegar).
            let mut prefix = path.as_str();
            let mut sombreada = false;
            loop {
                if self
                    .entries
                    .iter()
                    .enumerate()
                    .any(|(j, other)| j != i && other.matched && other.rule.matches(prefix))
                {
                    sombreada = true;
                    break;
                }
                match prefix.rsplit_once('/') {
                    Some((head, _)) => prefix = head,
                    None => break,
                }
            }
            if !sombreada {
                out.push(&entry.raw);
            }
        }
        out
    }

    /// Avisa por stderr de cada entrada que no calzó, una vez por entrada y
    /// proceso. stdout y el código de salida no cambian.
    pub fn warn_unmatched(&self) {
        if !self.announce {
            return;
        }
        for entry in self.unmatched() {
            if announce_once(entry) {
                eprintln!(
                    "aviso: [exclude].dirs: \"{}\" no calza con ninguna carpeta",
                    crate::display::display(entry)
                );
            }
        }
    }
}

/// `true` la primera vez que se anuncia `entry` en este proceso.
fn announce_once(entry: &str) -> bool {
    static ANNOUNCED: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
    let announced = ANNOUNCED.get_or_init(|| Mutex::new(BTreeSet::new()));
    match announced.lock() {
        Ok(mut set) => set.insert(entry.to_owned()),
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calzan(entries: &[&str], dirs: &[&str]) -> Vec<String> {
        let mut excludes = DirExcludes::new();
        for entry in entries {
            excludes.declare(entry);
        }
        dirs.iter()
            .filter(|d| excludes.is_excluded(d))
            .map(|d| (*d).to_owned())
            .collect()
    }

    #[test]
    fn nombre_simple_calza_en_cualquier_profundidad() {
        assert_eq!(
            calzan(
                &["node_modules"],
                &["node_modules", "a/node_modules", "modules"]
            ),
            ["node_modules", "a/node_modules"]
        );
    }

    #[test]
    fn barra_final_es_el_mismo_nombre() {
        assert_eq!(
            calzan(&["target/"], &["target", "a/target", "targets"]),
            ["target", "a/target"]
        );
        assert_eq!(
            DirRule::parse("target/"),
            DirRule::Name("target".to_owned())
        );
    }

    #[test]
    fn ruta_calza_solo_la_ruta_exacta_desde_la_raiz() {
        assert_eq!(
            calzan(
                &["crates/views/tests/golden/"],
                &[
                    "crates/views/tests/golden",
                    "otro/crates/views/tests/golden",
                    "crates/views/tests/golden/sub",
                ]
            ),
            ["crates/views/tests/golden"]
        );
    }

    #[test]
    fn normaliza_punto_y_barra_invertida() {
        assert_eq!(
            DirRule::parse(".\\crates/views\\"),
            DirRule::Path("crates/views".to_owned())
        );
        assert_eq!(
            DirRule::parse("././target//"),
            DirRule::Name("target".to_owned())
        );
    }

    #[test]
    fn sobrantes_son_solo_las_declaradas_que_no_calzaron() {
        let mut excludes = DirExcludes::new();
        excludes.declare("target/");
        excludes.declare("no-existe/");
        excludes.builtin("node_modules");
        assert!(excludes.is_excluded("target"));
        assert_eq!(excludes.unmatched(), vec!["no-existe/"]);
    }

    #[test]
    fn ruta_sombreada_por_otra_regla_calzada_no_avisa() {
        let mut excludes = DirExcludes::new();
        excludes.declare("target/");
        excludes.declare("target/debug/");
        assert!(excludes.is_excluded("target"));
        assert_eq!(excludes.unmatched(), Vec::<&str>::new());
    }

    #[test]
    fn relative_dir_usa_barras_en_todo_sistema() {
        #[cfg(unix)]
        assert_eq!(
            relative_dir(Path::new("/r"), Path::new("/r/a/b")),
            "a/b".to_owned()
        );
    }
}
