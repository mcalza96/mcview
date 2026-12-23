//! T-OPT-14: una copia de trabajo nueva parte con los hechos del checkout
//! principal.
//!
//! Candados del ticket:
//! - worktree con un archivo cambiado, uno nuevo y uno borrado → misma
//!   salida con semilla que sin ella (aquí «sin ella» es el oráculo sin
//!   caché, el mismo que usa el resto de la suite);
//! - dos worktrees con `mcview.toml` distinto al del principal → cada uno
//!   responde según el suyo;
//! - semilla dañada → misma respuesta, sin fallar, y el paquete del
//!   principal queda byte a byte igual.

mod common;
use common::*;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const NO_CACHE: (&str, &str) = ("MCVIEW_EXTRACT_NO_CACHE", "1");
const CONFIG: &str = "[project]\nname = \"semilla\"\nlanguage = \"rust\"\n";
const LIB: &str = "pub fn base() -> u32 {\n    1\n}\n";

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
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
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("git");
    assert!(st.success(), "git {args:?}");
}

/// `mcview` in `dir` with extra env, as `(code, stdout, stderr)`.
fn mc(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let mut cmd = Command::new(bin());
    cmd.args(args).current_dir(dir);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("mcview runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn ok(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let (code, out, err) = mc(dir, args, env);
    assert_eq!(code, 0, "mcview {args:?} en {}: {err}", dir.display());
    out
}

/// `--json` imprime su propio tiempo: no es parte de la respuesta.
fn norm(out: &str) -> serde_json::Value {
    let mut v: serde_json::Value = serde_json::from_str(out).expect("json output");
    if let Some(o) = v.as_object_mut() {
        o.remove("seconds");
    }
    v
}

/// Adds a symbol the real extraction of `rel` never produces to the main
/// checkout's pack: if a worktree answers with it, the worktree served the
/// main pack; if it re-extracted, the marker is gone.
fn plant_marker(main: &Path, rel: &str, content: &str, marker: &str) {
    use mcview_extract::cache::{cache_key, DiskCache};
    let mut facts = mcview_extract::extract_for_path(rel, content).expect("extracts");
    facts.symbols.push(mcview_facts::SymbolFact {
        name: marker.to_owned(),
        kind: "function".to_owned(),
        line: 1,
        end: 1,
        module: String::new(),
    });
    let text = serde_json::to_string(&mcview_extract::facts_json(&facts)).expect("facts serialize");
    let cache = DiskCache::new(main);
    cache.put(&cache_key(content.as_bytes(), rel), &text);
    cache.save();
}

/// Main checkout warmed by this binary, with linked worktrees on demand.
struct Repo {
    base: PathBuf,
    main: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let base = temp_base().join(format!("mcview-semilla-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let main = base.join("main");
        std::fs::create_dir_all(&main).unwrap();
        std::fs::write(main.join("mcview.toml"), CONFIG).unwrap();
        write(&main, "src/lib.rs", LIB);
        write(
            &main,
            "a/one.rs",
            "pub fn one() -> u32 {\n    crate::base()\n}\n",
        );
        write(&main, "b/two.rs", "pub fn two() -> u32 {\n    2\n}\n");
        std::fs::write(main.join(".gitignore"), ".mcview/\n").unwrap();
        git(&main, &["init", "-q", "."]);
        // Sin CRLF al crear worktrees en Windows (config global con
        // autocrlf=true): el contenido debe ser el mismo que el principal.
        git(&main, &["config", "core.autocrlf", "false"]);
        git(&main, &["add", "-A"]);
        git(&main, &["commit", "-q", "-m", "base"]);
        // Calienta el principal con este binario: paquete de hechos + blob
        // derivado, que es lo que un worktree nuevo puede leer como semilla.
        ok(&main, &["--reindex"], &[]);
        assert!(
            main.join(".mcview/cache/pack.frm").is_file(),
            "el principal tiene paquete"
        );
        Repo { base, main }
    }

    fn worktree(&self, name: &str) -> PathBuf {
        let wt = self.base.join(name);
        git(
            &self.main,
            &[
                "worktree",
                "add",
                "-q",
                wt.to_str().expect("utf8"),
                "-b",
                name,
            ],
        );
        assert!(
            !wt.join(".mcview").exists(),
            "el worktree nuevo no trae paquete"
        );
        wt
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn a_changed_new_and_deleted_file_answer_the_same_with_the_seed() {
    let r = Repo::new("cambios");
    let wt = r.worktree("wt");
    // Las tres diferencias respecto del principal.
    std::fs::write(wt.join("a/one.rs"), "pub fn one() -> u32 {\n    10\n}\n").unwrap();
    write(&wt, "b/new.rs", "pub fn fresh() -> u32 {\n    3\n}\n");
    std::fs::remove_file(wt.join("b/two.rs")).unwrap();

    let seeded = ok(&wt, &["--json"], &[]);
    let oracle = ok(&wt, &["--json"], &[NO_CACHE]);
    assert_eq!(
        norm(&seeded),
        norm(&oracle),
        "la semilla no cambia la respuesta"
    );

    // Y la semilla se usa: el marcador plantado en el paquete del principal
    // solo puede aparecer si el worktree no re-extrajo el archivo.
    let _ = std::fs::remove_dir_all(wt.join(".mcview"));
    plant_marker(&r.main, "src/lib.rs", LIB, "marcador_de_semilla");
    let served = ok(&wt, &["--status", "DEAD_CANDIDATE", "--json"], &[]);
    assert!(
        served.contains("marcador_de_semilla"),
        "el worktree parte del paquete del principal: {served}"
    );
}

#[test]
fn each_worktree_answers_with_its_own_config() {
    let r = Repo::new("config");
    let wt1 = r.worktree("uno");
    let wt2 = r.worktree("dos");
    // Cada worktree declara algo distinto de lo del principal (y del otro).
    std::fs::write(
        wt1.join("mcview.toml"),
        format!("{CONFIG}[exclude]\ndirs = [\"a\"]\n"),
    )
    .unwrap();
    std::fs::write(
        wt2.join("mcview.toml"),
        format!("{CONFIG}[exclude]\ndirs = [\"b\"]\n"),
    )
    .unwrap();

    let s1 = ok(&wt1, &["--map", "--json"], &[]);
    let s2 = ok(&wt2, &["--map", "--json"], &[]);
    assert_eq!(
        s1,
        ok(&wt1, &["--map", "--json"], &[NO_CACHE]),
        "uno usa su config"
    );
    assert_eq!(
        s2,
        ok(&wt2, &["--map", "--json"], &[NO_CACHE]),
        "dos usa su config"
    );
    assert_ne!(s1, s2, "cada worktree responde según el suyo");
}

#[test]
fn a_damaged_seed_answers_the_same_and_the_main_pack_stays_byte_identical() {
    let r = Repo::new("dañada");
    let wt = r.worktree("wt");
    let pack = r.main.join(".mcview/cache/pack.frm");
    let damaged = b"MCVPACK1 a medio escribir".to_vec();
    std::fs::write(&pack, &damaged).unwrap();

    let seeded = ok(&wt, &["--json"], &[]);
    let oracle = ok(&wt, &["--json"], &[NO_CACHE]);
    assert_eq!(
        norm(&seeded),
        norm(&oracle),
        "una semilla dañada es como no tenerla"
    );
    assert_eq!(
        std::fs::read(&pack).unwrap(),
        damaged,
        "el paquete del principal no se escribe"
    );
}

#[test]
fn reindex_does_not_seed_from_the_main_checkout() {
    // Do 6: `--reindex` es la mantención del paquete propio; no parte del
    // principal aunque el worktree no tenga paquete.
    use mcview_extract::cache::{cache_key, DiskCache};
    let r = Repo::new("reindex");
    let wt = r.worktree("wt");
    plant_marker(&r.main, "src/lib.rs", LIB, "marcador_de_reindex");
    ok(&wt, &["--reindex"], &[]);
    let cache = DiskCache::new(&wt);
    let text = cache
        .get(&cache_key(LIB.as_bytes(), "src/lib.rs"))
        .expect("el worktree guardó sus hechos");
    assert!(
        !text.contains("marcador_de_reindex"),
        "--reindex no usa la semilla: {text}"
    );
}
