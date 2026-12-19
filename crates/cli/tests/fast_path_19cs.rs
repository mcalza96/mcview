//! Candados T-RUST-19CS (huella rápida del árbol y hechos bajo demanda),
//! sobre un fixture git y el binario: cada escenario se compara contra
//! `MCVIEW_EXTRACT_NO_CACHE=1` (el oráculo), que nunca usa la huella.
//!
//! (a) editar un archivo del mismo tamaño y forzar el mtime: la respuesta
//!     cambia igual que sin caché (la huella incluye ctime/inodo en unix);
//! (b) `touch` sin cambiar contenido: misma respuesta;
//! (c) borrar un archivo y agregar otro: respuesta igual a sin caché;
//! (d) cambiar `mcview.toml`: no se usa la huella vieja.
//!
//! Además: una corrida completa deja `.mcview/tree.meta` (en main no
//! existe) y la corrida tibia responde lo mismo que el oráculo. En Windows
//! no hay metadato que delate una edición con el mtime repuesto, así que no
//! se deja huella y cada corrida es el camino completo (T-RUST-19CZ).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git corre");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Fixture git con un par de archivos Rust que se llaman entre sí.
fn fixture(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-19cs-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("src/");
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini-19cs\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src\"]\nproduct_dirs = [\"src\"]\n",
    )
    .expect("mcview.toml");
    fs::write(
        dir.join("src/a.rs"),
        "pub fn alfa() -> i64 {\n    beta()\n}\n",
    )
    .expect("a.rs");
    fs::write(
        dir.join("src/b.rs"),
        "pub fn beta() -> i64 {\n    2\n}\n\npub fn gamma() -> i64 {\n    alfa() + beta()\n}\n",
    )
    .expect("b.rs");
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "-A"]);
    git(
        &dir,
        &[
            "-c",
            "user.email=dev@example.com",
            "-c",
            "user.name=dev",
            "commit",
            "-qm",
            "inicio",
        ],
    );
    dir
}

fn run(dir: &Path, args: &[&str], no_cache: bool) -> Vec<u8> {
    let mut cmd = Command::new(bin());
    cmd.args(args).current_dir(dir);
    if no_cache {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    }
    let out = cmd.output().expect("mcview corre");
    assert_eq!(
        out.status.code(),
        Some(0),
        "mcview {args:?} falla: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// El resumen `--json` trae los segundos de la corrida: fuera antes de
/// comparar (todo lo demás es determinista).
fn sin_segundos(bytes: &[u8]) -> Vec<u8> {
    let mut v: serde_json::Value = serde_json::from_slice(bytes).expect("--json es JSON");
    if let Some(obj) = v.as_object_mut() {
        obj.remove("seconds");
    }
    serde_json::to_vec(&v).expect("JSON")
}

/// Todo lo que un candado compara: los comandos de la aceptación.
fn respuestas(dir: &Path, no_cache: bool) -> Vec<(String, Vec<u8>)> {
    let comandos: Vec<Vec<&str>> = vec![
        vec!["--json"],
        vec!["--map", "--json"],
        vec!["--orient", "alfa", "--json"],
        vec!["--status", "ALIVE_PRODUCT", "--json"],
        // DEAD_CANDIDATE lee los hechos (señales): el camino perezoso.
        vec!["--status", "DEAD_CANDIDATE", "--json"],
        vec!["--sequence", "alfa", "--json"],
    ];
    comandos
        .into_iter()
        .map(|c| {
            let out = run(dir, &c, no_cache);
            let out = if c == ["--json"] {
                sin_segundos(&out)
            } else {
                out
            };
            (c.join(" "), out)
        })
        .collect()
}

fn calienta(dir: &Path) {
    // Primera corrida: llena el pack y deja la huella. La segunda ya
    // puede entrar por el camino rápido.
    let _ = respuestas(dir, false);
}

#[test]
fn corrida_completa_deja_la_huella_y_la_tibia_responde_igual() {
    let dir = fixture("meta");
    calienta(&dir);
    #[cfg(unix)]
    assert!(
        dir.join(".mcview/tree.meta").is_file(),
        "una corrida completa deja .mcview/tree.meta (en main no existe)"
    );
    #[cfg(windows)]
    assert!(
        !dir.join(".mcview/tree.meta").exists(),
        "Windows: sin metadato fiable no se deja huella (T-RUST-19CZ)"
    );
    assert_eq!(
        respuestas(&dir, false),
        respuestas(&dir, true),
        "tibio (huella) != MCVIEW_EXTRACT_NO_CACHE=1"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// (a) mismo tamaño, mismo mtime, contenido distinto.
#[test]
fn candado_a_edicion_mismo_tamano_y_mtime_forzado() {
    let dir = fixture("a");
    calienta(&dir);
    let antes = respuestas(&dir, false);
    let path = dir.join("src/b.rs");
    let mtime = fs::metadata(&path)
        .and_then(|m| m.modified())
        .expect("mtime");
    // `beta` → `zeta`: mismo largo, otro símbolo.
    let src = fs::read_to_string(&path).expect("lee b.rs");
    assert!(src.contains("beta"));
    fs::write(&path, src.replace("beta", "zeta")).expect("edita");
    let f = fs::File::options().write(true).open(&path).expect("abre");
    f.set_times(fs::FileTimes::new().set_modified(mtime))
        .expect("repone mtime");
    drop(f);

    let despues = respuestas(&dir, false);
    let sin_cache = respuestas(&dir, true);
    assert_eq!(
        despues, sin_cache,
        "con mtime repuesto, la huella sirvió contenido viejo (candado a)"
    );
    assert_ne!(
        antes, sin_cache,
        "el candado sería vacío: la edición no cambia ninguna respuesta"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// (T-RUST-19CZ) Windows: sin ctime ni inodo fiables, la huella no se
/// escribe ni se sirve; tras la misma edición del candado (a) la respuesta
/// tibia es siempre la del oráculo.
#[cfg(windows)]
#[test]
fn candado_windows_sin_huella_rapida() {
    let dir = fixture("win");
    calienta(&dir);
    assert!(
        !dir.join(".mcview/tree.meta").exists(),
        "Windows no deja huella rápida (T-RUST-19CZ)"
    );
    let path = dir.join("src/b.rs");
    let mtime = fs::metadata(&path)
        .and_then(|m| m.modified())
        .expect("mtime");
    let src = fs::read_to_string(&path).expect("lee b.rs");
    fs::write(&path, src.replace("beta", "zeta")).expect("edita");
    let f = fs::File::options().write(true).open(&path).expect("abre");
    f.set_times(fs::FileTimes::new().set_modified(mtime))
        .expect("repone mtime");
    drop(f);
    assert_eq!(
        respuestas(&dir, false),
        respuestas(&dir, true),
        "sin camino rápido en Windows: tibio == MCVIEW_EXTRACT_NO_CACHE=1"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// (b) touch sin cambiar contenido.
#[test]
fn candado_b_touch_sin_contenido() {
    let dir = fixture("b");
    calienta(&dir);
    let antes = respuestas(&dir, false);
    let f = fs::File::options()
        .write(true)
        .open(dir.join("src/a.rs"))
        .expect("abre");
    f.set_times(
        fs::FileTimes::new()
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)),
    )
    .expect("touch");
    drop(f);
    assert_eq!(
        respuestas(&dir, false),
        antes,
        "touch sin contenido no cambia la respuesta"
    );
    assert_eq!(
        respuestas(&dir, false),
        respuestas(&dir, true),
        "touch: caché != MCVIEW_EXTRACT_NO_CACHE=1"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// (c) borrar un archivo y agregar otro.
#[test]
fn candado_c_borrar_y_agregar() {
    let dir = fixture("c");
    calienta(&dir);
    let antes = respuestas(&dir, false);
    fs::remove_file(dir.join("src/b.rs")).expect("borra b.rs");
    fs::write(
        dir.join("src/c.rs"),
        "pub fn delta() -> i64 {\n    alfa()\n}\n",
    )
    .expect("c.rs");
    let despues = respuestas(&dir, false);
    let sin_cache = respuestas(&dir, true);
    assert_eq!(despues, sin_cache, "borrar+agregar: caché != sin caché");
    assert_ne!(antes, sin_cache, "el candado sería vacío");
    let _ = fs::remove_dir_all(&dir);
}

/// (d) cambiar `mcview.toml`.
#[test]
fn candado_d_config_cambiada() {
    let dir = fixture("d");
    calienta(&dir);
    let antes = respuestas(&dir, false);
    let toml = fs::read_to_string(dir.join("mcview.toml")).expect("lee toml");
    fs::write(
        dir.join("mcview.toml"),
        toml.replace("mini-19cs", "mini-19cs-otro"),
    )
    .expect("edita toml");
    let despues = respuestas(&dir, false);
    let sin_cache = respuestas(&dir, true);
    assert_eq!(despues, sin_cache, "config cambiada: caché != sin caché");
    assert_ne!(antes, sin_cache, "el candado sería vacío");
    let _ = fs::remove_dir_all(&dir);
}
