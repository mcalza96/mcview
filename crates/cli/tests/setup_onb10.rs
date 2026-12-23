//! Candados de T-ONB-10 (`mcview setup`, parte 3): agregar el directorio
//! del ejecutable al `PATH` en el perfil de la terminal en uso (Linux y
//! macOS), una línea entre marcas y con copia previa; `--no-path` lo
//! salta, si ya está no se agrega nada y el `--dry-run` no escribe. La
//! lógica por terminal (`bash`, `zsh`, `fish`) se prueba como funciones
//! puras en `cmd_setup_path`; acá va el recorrido completo contra un HOME
//! aislado. En Windows no se edita ningún perfil (solo corre el caso
//! `--no-path`, que tampoco toca nada): rutas con `join`, sin comandos
//! de Unix en el test.

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Corre el binario con HOME aislado bajo `raiz`, `SHELL` fijo (la
/// terminal en uso sale de ahí), stdin cerrado y el `PATH` reducido a
/// `path_dirs`. `XDG_CONFIG_HOME` apunta a `home/.config`, el defecto.
fn ejecutar(
    raiz: &Path,
    cwd: &Path,
    args: &[&str],
    path_dirs: &[PathBuf],
    shell_env: &str,
) -> (i32, String, String) {
    let home = raiz.join("home");
    let mut cmd = Command::new(bin());
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("SHELL", shell_env)
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("GROK_HOME")
        .env("PATH", std::env::join_paths(path_dirs).unwrap_or_default());
    #[cfg(windows)]
    cmd.env("PATHEXT", ".COM;.EXE;.BAT;.CMD");
    let out = cmd.output().expect("mcview corre");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// El directorio del binario real: es el que `setup` agrega al `PATH`.
fn bin_real() -> PathBuf {
    bin().parent().unwrap().to_path_buf()
}

/// Raíz temporal con HOME y proyecto git mínimo con una entrada Python
/// real (para que al aplicar el proyecto haya raíces de dónde derivar).
fn escenario(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let guarda = fixture(&format!("setup-onb10-{nombre}"));
    let raiz = guarda.path().to_path_buf();
    let home = raiz.join("home");
    let proyecto = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(proyecto.join(".git")).unwrap();
    write(&proyecto, "pyproject.toml", "[project]\nname = \"shop\"\n");
    write(
        &proyecto,
        "app/main.py",
        "def create_app():\n    return 1\n\nif __name__ == \"__main__\":\n    create_app()\n",
    );
    (guarda, raiz, proyecto)
}

fn json_de(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|_| panic!("no es JSON: {s}"))
}

#[cfg(unix)]
#[test]
fn bash_agrega_una_linea_entre_marcas_con_copia_y_la_segunda_vez_no_toca_nada() {
    let (_guarda, raiz, proyecto) = escenario("bash");
    let perfil = raiz.join("home").join(".bashrc");
    let original = "# mi bashrc\nexport EDITOR=vim\n";
    fs::write(&perfil, original).unwrap();
    let exe_dir = bin_real();

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &[], "/bin/bash");
    assert_eq!(code, 0, "{out} {err}");
    let esperado = format!(
        "# mi bashrc\nexport EDITOR=vim\n# >>> mcview PATH >>>\nexport PATH=\"{}:$PATH\"\n# <<< mcview PATH <<<\n",
        exe_dir.display()
    );
    assert_eq!(fs::read_to_string(&perfil).unwrap(), esperado, "{out}");
    assert_eq!(
        fs::read_to_string(raiz.join("home/.bashrc.mcview-bak")).unwrap(),
        original,
        "la copia previa guarda el perfil como estaba"
    );
    assert!(out.contains("added"), "{out}");
    assert!(out.contains(".bashrc.mcview-bak"), "nombra la copia: {out}");

    // Segunda vez: el bloque ya está y no queda nada por hacer; el perfil
    // y la copia quedan como quedaron la primera.
    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &[], "/bin/bash");
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        out.contains("Everything is already set up. Nothing to do."),
        "{out}"
    );
    assert!(
        out.contains("not on PATH in this terminal yet"),
        "avisa que vale desde la próxima terminal: {out}"
    );
    assert_eq!(fs::read_to_string(&perfil).unwrap(), esperado);
    assert_eq!(
        fs::read_to_string(raiz.join("home/.bashrc.mcview-bak")).unwrap(),
        original
    );
    assert_eq!(fs::read_to_string(&perfil).unwrap().matches("mcview PATH").count(), 2);
}

#[cfg(unix)]
#[test]
fn zsh_crea_su_perfil_sin_copia_cuando_no_existe() {
    let (_guarda, raiz, proyecto) = escenario("zsh");
    let perfil = raiz.join("home").join(".zshrc");
    assert!(!perfil.exists());

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["setup", "--yes"], &[], "/usr/bin/zsh");
    assert_eq!(code, 0, "{out} {err}");
    let esperado = format!(
        "# >>> mcview PATH >>>\nexport PATH=\"{}:$PATH\"\n# <<< mcview PATH <<<\n",
        bin_real().display()
    );
    assert_eq!(fs::read_to_string(&perfil).unwrap(), esperado, "{out}");
    assert!(
        !raiz.join("home/.zshrc.mcview-bak").exists(),
        "sin perfil previo no hay copia: {out}"
    );
    assert!(out.contains(".zshrc"), "{out}");
}

#[cfg(unix)]
#[test]
fn fish_agrega_fish_add_path_en_su_config() {
    let (_guarda, raiz, proyecto) = escenario("fish");
    let perfil = raiz.join("home/.config/fish/config.fish");
    fs::create_dir_all(perfil.parent().unwrap()).unwrap();
    let original = "set -gx EDITOR vim\n";
    fs::write(&perfil, original).unwrap();

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["setup", "--yes"], &[], "/usr/local/bin/fish");
    assert_eq!(code, 0, "{out} {err}");
    let esperado = format!(
        "set -gx EDITOR vim\n# >>> mcview PATH >>>\nfish_add_path '{}'\n# <<< mcview PATH <<<\n",
        bin_real().display()
    );
    assert_eq!(fs::read_to_string(&perfil).unwrap(), esperado, "{out}");
    assert_eq!(
        fs::read_to_string(raiz.join("home/.config/fish/config.fish.mcview-bak")).unwrap(),
        original
    );
}

#[cfg(unix)]
#[test]
fn el_dry_run_muestra_el_perfil_y_no_escribe() {
    let (_guarda, raiz, proyecto) = escenario("dry-run");
    let perfil = raiz.join("home").join(".bashrc");
    let original = "# mi bashrc\n";
    fs::write(&perfil, original).unwrap();

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["setup", "--dry-run"], &[], "/bin/bash");
    assert_eq!(code, 0, "{out} {err}");
    let paso = format!(
        "add {} to PATH in {}",
        bin_real().display(),
        perfil.display()
    );
    assert!(out.contains(&paso), "el plan nombra el perfil: {out}");
    assert_eq!(fs::read_to_string(&perfil).unwrap(), original, "no escribió");
    assert!(!raiz.join("home/.bashrc.mcview-bak").exists());

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["setup", "--json", "--dry-run"], &[], "/bin/bash");
    assert_eq!(code, 0, "{out} {err}");
    let v = json_de(&out);
    assert_eq!(v["path"]["shell"], "bash", "{v}");
    assert_eq!(v["path"]["profile"], perfil.display().to_string(), "{v}");
    assert_eq!(v["path"]["profile_state"], "missing", "{v}");
    assert_eq!(v["path"]["mcview_on_path"], false, "{v}");
}

#[test]
fn no_path_no_toca_el_perfil() {
    let (_guarda, raiz, proyecto) = escenario("no-path");
    let perfil = raiz.join("home").join(".bashrc");
    let original = "# mi bashrc\n";
    fs::write(&perfil, original).unwrap();

    let (code, out, err) = ejecutar(
        &raiz,
        &proyecto,
        &["setup", "--yes", "--no-path"],
        &[],
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(proyecto.join("mcview.toml").is_file(), "lo demás sí aplicó: {out}");
    assert_eq!(fs::read_to_string(&perfil).unwrap(), original);
    assert!(!raiz.join("home/.bashrc.mcview-bak").exists());
}

#[cfg(unix)]
#[test]
fn no_path_queda_dicho_en_el_plan_y_el_resultado() {
    let (_guarda, raiz, proyecto) = escenario("no-path-dicho");
    fs::write(raiz.join("home/.bashrc"), "# mi bashrc\n").unwrap();

    let (code, out, err) = ejecutar(
        &raiz,
        &proyecto,
        &["setup", "--yes", "--no-path"],
        &[],
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("skipped: --no-path"), "el plan lo salta: {out}");
    assert!(out.contains("skipped (--no-path)"), "el resultado lo salta: {out}");
}

#[cfg(unix)]
#[test]
fn una_linea_a_mano_que_ya_agrega_el_directorio_no_se_duplica() {
    let (_guarda, raiz, proyecto) = escenario("a-mano");
    let perfil = raiz.join("home").join(".bashrc");
    let original = format!("export PATH=\"{}:$PATH\"\n", bin_real().display());
    fs::write(&perfil, &original).unwrap();

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &[], "/bin/bash");
    assert_eq!(code, 0, "{out} {err}");
    assert_eq!(fs::read_to_string(&perfil).unwrap(), original, "no agregó nada");
    assert!(!raiz.join("home/.bashrc.mcview-bak").exists());
    assert!(out.contains("already adds"), "{out}");
}

#[cfg(unix)]
#[test]
fn mcview_en_el_entorno_no_toca_el_perfil() {
    let (_guarda, raiz, proyecto) = escenario("en-entorno");
    let perfil = raiz.join("home").join(".bashrc");

    let (code, out, err) = ejecutar(
        &raiz,
        &proyecto,
        &["setup", "--yes"],
        &[bin_real()],
        "/bin/bash",
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(!perfil.exists(), "ya está en el PATH: no crea el perfil: {out}");
    assert!(out.contains("mcview on PATH at"), "{out}");
}
