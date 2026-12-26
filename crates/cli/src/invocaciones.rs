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
//! solo sabe leer esos dos). Un subcomando que el CLI declara sin literal
//! (una variante de clap derive, una función decorada) no deja palabra en
//! HEAD, así que su retiro no se distingue de uno que ya no existe; y
//! `from subprocess import run` no se sigue. La ayuda de `--diff` lo dice.

use crate::cmd_common::{git_bytes, nul_names, RepoPaths};
use mcview_extract::{entry_for_path, lanzamientos_for_path, Lanzamiento, Lanzamientos};
use mcview_facts::{Config, DirExcludes};
use mcview_views::diff::InvocacionPerdida;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Una invocación de producción y el archivo que la contiene.
struct Visto {
    file: String,
    l: Lanzamiento,
}

/// Lo que un lado del diff aporta: sus invocaciones de producción, las
/// palabras que sobreviven como argumento de una llamada y sus literales de
/// cadena de producción.
#[derive(Default)]
struct Lado {
    invocaciones: Vec<Visto>,
    indirectas: BTreeSet<Vec<String>>,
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
        for i in l.indirectas {
            if area_test || i.test {
                continue;
            }
            self.indirectas.insert(i.palabras);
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
            .chain(self.indirectas.iter().cloned())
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
        rutas.rel(repo_path).is_some_and(|file| {
            // Solo los archivos que un hook de invocaciones sabe leer: el
            // resto no aporta invocaciones ni literales y no se lee.
            !podado(&mut excludes, &file)
                && entry_for_path(&file).is_some_and(|e| e.invocations.is_some())
        })
    });

    // La base: el contenido del commit de cada archivo cambiado, exista o no
    // en HEAD. Una invocación perdida vive ahí y en ningún otro lado: si el
    // archivo no cambió, la llamada sigue igual. Un solo proceso de git lee
    // todos los blobs.
    let blobs = blobs_de_base(repo, reference, cambiados.iter().cloned().collect::<Vec<_>>())?;
    let mut base = Lado::default();
    for repo_path in &cambiados {
        let Some(raw) = blobs.get(repo_path) else {
            continue;
        };
        let Some(file) = rutas.rel(repo_path) else {
            continue;
        };
        let src = String::from_utf8_lossy(raw);
        if let Some(l) = lanzamientos_for_path(&file, &src) {
            base.add(&file, l, area_test(&file));
        }
    }
    // Sin ninguna invocación en la base no hay nada que perder: no se lee
    // HEAD ni un archivo más.
    if base.invocaciones.is_empty() {
        return Ok(Vec::new());
    }

    let declarados = declarados(&root);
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
    if falta_candidata(&base, &head_words, &declarados) {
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
            if !entry_for_path(&file).is_some_and(|e| e.invocations.is_some()) {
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

/// ¿Queda alguna invocación de la base que, sin recorrer el resto de HEAD,
/// aún podría ser del proyecto? Si no, el resto no cambia ninguna fila.
fn falta_candidata(
    base: &Lado,
    head_words: &BTreeSet<Vec<String>>,
    declarados: &BTreeSet<String>,
) -> bool {
    base.invocaciones.iter().any(|v| {
        !head_words.contains(&v.l.palabras)
            && match &v.l.binario {
                Some(b) => declarados.contains(&bin_name(b)),
                // Una variable puede ser un binario propio: sus palabras como
                // literales de HEAD deciden, y eso puede estar en el resto.
                None => true,
            }
    })
}

/// Contenido de `reference:path` para cada ruta, en un solo `git cat-file
/// --batch`. Una ruta con salto de línea no cabe en el protocolo y se lee
/// aparte con `git show`.
fn blobs_de_base(
    repo: &Path,
    reference: &str,
    paths: Vec<String>,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    use std::io::{BufRead, BufReader, Read, Write};
    let mut out = BTreeMap::new();
    let (raros, normales): (Vec<String>, Vec<String>) =
        paths.into_iter().partition(|p| p.contains('\n'));
    if !normales.is_empty() {
        let mut child = std::process::Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["cat-file", "--batch"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("git cat-file: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("git cat-file: sin stdin")?;
        // La escritura va en su hilo: con muchos archivos, git no puede
        // escribir su salida mientras espera más entrada.
        let pedidos: Vec<String> = normales
            .iter()
            .map(|p| format!("{reference}:{p}"))
            .collect();
        let escritor = std::thread::spawn(move || {
            for p in pedidos {
                if writeln!(stdin, "{p}").is_err() {
                    break;
                }
            }
        });
        let salida = child
            .wait_with_output()
            .map_err(|e| format!("git cat-file: {e}"))?;
        escritor.join().map_err(|_| "git cat-file: el escritor falló")?;
        if !salida.status.success() {
            return Err(format!(
                "git cat-file: {}",
                String::from_utf8_lossy(&salida.stderr).trim()
            ));
        }
        let mut lector = BufReader::new(&salida.stdout[..]);
        for p in &normales {
            let mut cabecera = String::new();
            lector
                .read_line(&mut cabecera)
                .map_err(|e| format!("git cat-file: {e}"))?;
            let cabecera = cabecera.trim_end_matches('\n');
            // `<objeto> missing`: la ruta no existe en la base. Se reconoce
            // antes de partir: el objeto es `ref:ruta` y la ruta puede traer
            // espacios.
            if cabecera.ends_with(" missing") {
                continue;
            }
            // Tipo y tamaño se leen desde la derecha; del lado izquierdo
            // queda el objeto, que puede tener espacios.
            let mut partes = cabecera.rsplitn(3, ' ');
            let (Some(tam), Some(tipo)) = (partes.next(), partes.next()) else {
                continue;
            };
            let tam: usize = tam
                .parse()
                .map_err(|_| format!("git cat-file: tamaño inválido en {cabecera:?}"))?;
            let mut contenido = vec![0u8; tam];
            lector
                .read_exact(&mut contenido)
                .map_err(|e| format!("git cat-file: {e}"))?;
            let mut fin = [0u8; 1];
            lector
                .read_exact(&mut fin)
                .map_err(|e| format!("git cat-file: {e}"))?;
            if tipo == "blob" {
                out.insert(p.clone(), contenido);
            }
        }
    }
    for p in raros {
        if let Ok(raw) = git_bytes(repo, &["show", &format!("{reference}:{p}")]) {
            out.insert(p, raw);
        }
    }
    Ok(out)
}

/// ¿La ruta (archivo) cae bajo una carpeta podada? `DirExcludes` decide por
/// carpeta, así que se prueban sus ancestros, de la más cercana a la raíz.
pub(crate) fn podado(excludes: &mut DirExcludes, file: &str) -> bool {
    let mut dir = file;
    while let Some((parent, _)) = dir.rsplit_once('/') {
        if excludes.is_excluded(parent) {
            return true;
        }
        dir = parent;
    }
    // T-RUST-19FP: con la carpeta rescatada, el archivo manda: solo lo
    // seguido por git entra (esta lista trae justo archivos cambiados
    // y sin seguir; los de `build` sin seguir quedan fuera).
    !excludes.allows_file(file)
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

    /// T-RUST-19FP: en una carpeta rescatada, `podado` deja pasar solo
    /// lo seguido por git; `dist` poda igual aunque esté en git.
    #[test]
    fn podado_respeta_build_seguida_19fp() {
        fn git_inv(dir: &Path, args: &[&str]) {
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
        let root = crate::tmp_test::fixture("invocaciones-build-19fp");
        std::fs::create_dir_all(root.join("src/build")).expect("carpetas");
        std::fs::create_dir_all(root.join("src/dist")).expect("carpetas");
        std::fs::write(root.join("src/build/a.py"), "x = 1\n").expect("a.py");
        std::fs::write(root.join("src/build/gen.py"), "y = 2\n").expect("gen.py");
        std::fs::write(root.join("src/dist/a.py"), "z = 3\n").expect("dist/a.py");
        git_inv(&root, &["init", "-q", "."]);
        git_inv(&root, &["add", "src/build/a.py", "src/dist/a.py"]);

        let mut e = DirExcludes::new();
        e.set_root(&root);
        e.builtin("build");
        e.builtin("dist");
        assert!(!podado(&mut e, "src/build/a.py"), "seguido en build rescatada entra");
        assert!(podado(&mut e, "src/build/gen.py"), "no seguido en build rescatada queda fuera");
        assert!(podado(&mut e, "src/dist/a.py"), "`dist` poda igual");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sin_candidatas_del_proyecto_no_se_recorre_el_resto_de_head() {
        let lanzamiento = |line, binario: Option<&str>, palabras: &[&str]| Visto {
            file: "a.py".to_owned(),
            l: Lanzamiento {
                line,
                binario: binario.map(str::to_owned),
                palabras: palabras.iter().map(|w| (*w).to_owned()).collect(),
                test: false,
            },
        };
        let declarados: BTreeSet<String> = ["mini".to_owned()].into_iter().collect();
        let vacio = BTreeSet::new();
        // Un binario que el proyecto no declara no puede ser propio.
        let base = Lado {
            invocaciones: vec![lanzamiento(1, Some("git"), &["diff"])],
            ..Lado::default()
        };
        assert!(!falta_candidata(&base, &vacio, &declarados));
        // Una variable sí: sus palabras podrían ser literales del resto.
        let base = Lado {
            invocaciones: vec![lanzamiento(2, None, &["limpiar"])],
            ..Lado::default()
        };
        assert!(falta_candidata(&base, &vacio, &declarados));
        // Si HEAD ya tiene esas palabras, no falta nada.
        let head: BTreeSet<Vec<String>> = [vec!["limpiar".to_owned()]].into_iter().collect();
        assert!(!falta_candidata(&base, &head, &declarados));
    }
}
