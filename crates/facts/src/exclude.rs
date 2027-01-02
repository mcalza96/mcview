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
//!
//! T-RUST-19FP: las carpetas fijas `build`, `out` y `coverage` son
//! condicionales. Si git sigue al menos un archivo fuente bajo una de
//! ellas (a cualquier profundidad), esa carpeta no se poda y dentro
//! solo entran los archivos seguidos; lo no seguido que conviva ahí
//! sigue fuera. Una entrada declarada en `[exclude].dirs` poda siempre,
//! aunque esté en git, y el resto de las fijas (`dist`, `node_modules`,
//! …) no cambia. Sin git, sin repositorio o si git falla, todo queda
//! como antes. Git se consulta como mucho una vez por construcción y
//! solo cuando aparece una carpeta con uno de esos nombres.
//!
//! In a hidden folder (`.output`, `.storybook`) a source file that git
//! ignores is left out: it is the output of a tool, not code of the project.
//! It stays in without git, if git fails, and in a folder that the config
//! names. Git is asked once, and only if a hidden folder holds source files.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Carpetas fijas que ceden ante git (T-RUST-19FP): con al menos un
/// archivo fuente seguido bajo ellas no se podan. El resto de
/// `DEFAULT_IGNORED` poda siempre, como hasta hoy.
pub const CONDITIONAL_IGNORED: &[&str] = &["build", "out", "coverage"];

/// Extensiones de archivo fuente de los lenguajes del ticket (Python,
/// TypeScript/JavaScript, Go y Rust) que rescatan una carpeta
/// condicional cuando git las sigue.
const FUENTE_EXTS: &[&str] = &[
    ".py", ".pyi", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts", ".astro",
    ".go", ".rs",
];

fn es_fuente(rel: &str) -> bool {
    FUENTE_EXTS.iter().any(|e| rel.ends_with(e))
}

fn es_condicional(name: &str) -> bool {
    CONDITIONAL_IGNORED.contains(&name)
}

/// The folders that hold `rel`, outermost first: `a/` and `a/b/` for `a/b/c`.
fn folders(rel: &str) -> impl Iterator<Item = &str> {
    rel.match_indices('/').map(|(i, _)| &rel[..=i])
}

/// Whether a folder of `rel` is hidden.
fn in_hidden_folder(rel: &str) -> bool {
    folders(rel).any(|f| f.starts_with('.') || f.contains("/."))
}

/// Carpetas condicionales que el índice rescata: cada archivo fuente
/// seguido rescata a sus ancestros con nombre condicional.
fn rescatadas(tracked: &BTreeSet<String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for f in tracked {
        if !es_fuente(f) {
            continue;
        }
        let partes: Vec<&str> = f.split('/').collect();
        let mut prefijo = String::new();
        for seg in partes[..partes.len().saturating_sub(1)].iter() {
            if !prefijo.is_empty() {
                prefijo.push('/');
            }
            prefijo.push_str(seg);
            if es_condicional(seg) {
                out.insert(prefijo.clone());
            }
        }
    }
    out
}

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
    /// Raíz del proyecto para consultar git (T-RUST-19FP); `None` en las
    /// construcciones sin raíz (tests): ahí nada se rescata, como antes.
    root: Option<PathBuf>,
    /// Archivos seguidos por git bajo `root`; `None` mientras git no se
    /// consultó. Se carga una sola vez y solo si aparece una carpeta
    /// condicional.
    tracked: Option<BTreeSet<String>>,
    /// Carpetas condicionales (relativas, con `/`) que git rescata
    /// porque sigue al menos un archivo fuente bajo ellas.
    rescued: BTreeSet<String>,
    /// What git ignores under `root`: files, and folders ending in `/`.
    /// `None` until a source file in a hidden folder asks for it.
    ignored: Option<BTreeSet<String>>,
    /// Folders the config names, ending in `/`: what they hold stays in.
    named: Vec<String>,
}

impl Default for DirExcludes {
    fn default() -> DirExcludes {
        DirExcludes {
            entries: Vec::new(),
            announce: true,
            root: None,
            tracked: None,
            rescued: BTreeSet::new(),
            ignored: None,
            named: Vec::new(),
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

    /// Fija la raíz del proyecto (T-RUST-19FP): de ahí sale, perezoso y
    /// una sola vez, el índice de git que rescata las carpetas
    /// condicionales. Quien arma las reglas desde la config la pasa
    /// siempre; sin raíz no hay rescate. Es `&mut` y no un encadenado
    /// porque el grafo deja de ver firmes las llamadas sobre un
    /// receptor nacido de otro método (`x.with_root(..).declare(..)`
    /// sale ambiguo; sobre `DirExcludes::new()` no).
    pub fn set_root(&mut self, root: &Path) {
        self.root = Some(root.to_path_buf());
    }

    /// A folder that the config names: the user wants what it holds, even if
    /// it is hidden and git ignores it.
    pub fn keep(&mut self, folder: &str) {
        let folder = folder.trim_start_matches("./").trim_end_matches('/');
        self.named.push(format!("{folder}/"));
    }

    /// Carga el índice de git una sola vez (T-RUST-19FP) y calcula qué
    /// carpetas condicionales rescata. Sin raíz, sin repositorio o si
    /// git falla: conjunto vacío, es decir, como antes.
    fn ensure_tracked(&mut self) {
        if self.tracked.is_some() {
            return;
        }
        let tracked = match &self.root {
            Some(root) if !root.as_os_str().is_empty() => {
                crate::worktree::tracked_files(root)
            }
            _ => BTreeSet::new(),
        };
        self.rescued = rescatadas(&tracked);
        self.tracked = Some(tracked);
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
    /// Una entrada fija condicional (`build`, `out`, `coverage`) no poda
    /// si git sigue un archivo fuente bajo esa carpeta; una declarada
    /// poda siempre (T-RUST-19FP).
    pub fn is_excluded(&mut self, rel: &str) -> bool {
        if rel.rsplit('/').next().is_some_and(es_condicional) {
            self.ensure_tracked();
        }
        let mut hit = false;
        for entry in &mut self.entries {
            if entry.rule.matches(rel) {
                entry.matched = true;
                let rescatada = !entry.declared
                    && matches!(&entry.rule, DirRule::Name(n) if es_condicional(n))
                    && self.rescued.contains(rel);
                if !rescatada {
                    hit = true;
                }
            }
        }
        hit
    }

    /// ¿Entra el archivo `rel` (con `/`, desde la raíz) en un recorrido
    /// que ya decidió no podar sus carpetas (T-RUST-19FP, punto 2)?
    /// Dentro de una carpeta condicional rescatada solo entran los
    /// archivos seguidos por git; fuera de ellas, todo entra como antes.
    /// Quien recorre consulta esto por archivo, además de
    /// [`Self::is_excluded`] por carpeta.
    pub fn allows_file(&mut self, rel: &str) -> bool {
        if self.ignored_in_hidden_folder(rel) {
            return false;
        }
        let partes: Vec<&str> = rel.split('/').collect();
        if partes.len() < 2 || !partes[..partes.len() - 1].iter().any(|s| es_condicional(s)) {
            return true;
        }
        self.ensure_tracked();
        let mut prefijo = String::new();
        for seg in &partes[..partes.len() - 1] {
            if !prefijo.is_empty() {
                prefijo.push('/');
            }
            prefijo.push_str(seg);
            if self.rescued.contains(&prefijo) {
                return self
                    .tracked
                    .as_ref()
                    .is_some_and(|t| t.contains(rel));
            }
        }
        true
    }

    /// Whether `rel` is a source file that git ignores inside a hidden folder.
    fn ignored_in_hidden_folder(&mut self, rel: &str) -> bool {
        let named = || folders(rel).any(|f| self.named.iter().any(|n| n == f));
        if !in_hidden_folder(rel) || !es_fuente(rel) || named() {
            return false;
        }
        let root = self.root.as_deref().filter(|r| !r.as_os_str().is_empty());
        let ignored = self
            .ignored
            .get_or_insert_with(|| root.map(crate::worktree::ignored_paths).unwrap_or_default());
        ignored.contains(rel) || folders(rel).any(|f| ignored.contains(f))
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
                    "warning: [exclude].dirs: \"{}\" matches no folder",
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

    fn con_seguidos(files: &[&str]) -> DirExcludes {
        let tracked: BTreeSet<String> = files.iter().map(|f| f.to_string()).collect();
        DirExcludes {
            tracked: Some(tracked.clone()),
            rescued: rescatadas(&tracked),
            ..DirExcludes::default()
        }
    }

    #[test]
    fn condicional_rescatada_si_git_sigue_fuente() {
        let mut e = con_seguidos(&[
            "src/build/a.py",
            "src/out/b.ts",
            "src/coverage/c.go",
            "src/dist/d.py",
            "x/y/build/z.rs",
        ]);
        e.builtin("build");
        e.builtin("out");
        e.builtin("coverage");
        e.builtin("dist");
        assert!(!e.is_excluded("src/build"));
        assert!(!e.is_excluded("src/out"));
        assert!(!e.is_excluded("src/coverage"));
        assert!(!e.is_excluded("x/y/build"), "a cualquier profundidad");
        assert!(e.is_excluded("src/dist"), "`dist` no cambia");
    }

    #[test]
    fn condicional_sin_fuente_seguida_poda() {
        let mut e = con_seguidos(&["src/build/nota.md", "src/build/gen.txt"]);
        e.builtin("build");
        assert!(e.is_excluded("src/build"));
        let mut e = con_seguidos(&[]);
        e.builtin("build");
        assert!(e.is_excluded("build"));
    }

    #[test]
    fn declarada_poda_aunque_git_siga() {
        let mut e = con_seguidos(&["src/build/a.py"]);
        e.declare("build");
        e.builtin("build");
        assert!(e.is_excluded("src/build"));
        let mut e = con_seguidos(&["src/build/a.py"]);
        e.declare("src/build");
        assert!(e.is_excluded("src/build"));
    }

    #[test]
    fn dentro_de_rescatada_solo_seguidos() {
        let mut e = con_seguidos(&["src/build/a.py", "src/build/package.json"]);
        e.builtin("build");
        e.builtin("out");
        assert!(e.allows_file("src/build/a.py"));
        assert!(e.allows_file("src/build/package.json"));
        assert!(!e.allows_file("src/build/gen.py"), "lo generado no seguido sigue fuera");
        assert!(!e.allows_file("src/build/sub/gen.py"));
        assert!(e.allows_file("src/out/gen.py"), "sin rescate manda la poda de carpeta");
        assert!(e.allows_file("otro/gen.py"));
        assert!(e.allows_file("raiz.py"));
    }

    #[test]
    fn condicionales_anidadas_rescatan_juntas() {
        let mut e = con_seguidos(&["src/build/out/a.py"]);
        e.builtin("build");
        e.builtin("out");
        assert!(!e.is_excluded("src/build"));
        assert!(!e.is_excluded("src/build/out"));
        assert!(e.allows_file("src/build/out/a.py"));
        assert!(!e.allows_file("src/build/out/gen.py"));
    }

    #[test]
    fn sin_carpeta_condicional_no_se_consulta_git() {
        let mut e = DirExcludes::new();
        e.set_root(Path::new("/no/existe"));
        e.builtin("build");
        assert!(!e.is_excluded("src"));
        assert!(e.tracked.is_none(), "git solo se consulta si aparece una condicional");
        assert!(e.is_excluded("src/build"), "sin repositorio, como antes");
    }

    fn git_excluye(dir: &Path, args: &[&str]) {
        let st = std::process::Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("git");
        assert!(st.success(), "git {args:?}");
    }

    #[test]
    fn git_real_rescata_y_deja_de_rescatar() {
        let base = crate::tmp_test::fixture("facts-exclude-cond");
        let repo = base.join("repo");
        std::fs::create_dir_all(repo.join("src/build")).expect("carpetas");
        std::fs::write(repo.join("src/build/a.py"), "def a():\n    pass\n").expect("a.py");
        git_excluye(&repo, &["init", "-q", "."]);
        git_excluye(&repo, &["add", "src/build/a.py"]);

        let mut viva = DirExcludes::new();
        viva.set_root(&repo);
        viva.builtin("build");
        assert!(!viva.is_excluded("src/build"), "git sigue la fuente: no poda");
        assert!(viva.allows_file("src/build/a.py"));
        assert!(!viva.allows_file("src/build/gen.py"));

        // La raíz en una subcarpeta: el índice llega relativo a ella.
        let mut e = DirExcludes::new();
        e.set_root(&repo.join("src"));
        e.builtin("build");
        assert!(!e.is_excluded("build"));

        git_excluye(&repo, &["rm", "-q", "--cached", "src/build/a.py"]);
        // La misma construcción no vuelve a consultar git (a lo sumo
        // una vez): su índice ya cargado sigue rescatando la carpeta.
        assert!(
            !viva.is_excluded("src/build"),
            "una sola consulta por construcción"
        );
        let mut e = DirExcludes::new();
        e.set_root(&repo);
        e.builtin("build");
        assert!(e.is_excluded("src/build"), "deja de estar seguida: poda otra vez");
        let _ = std::fs::remove_dir_all(&base);
    }
}
