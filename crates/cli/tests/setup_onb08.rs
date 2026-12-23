//! Candados de T-ONB-08 (`mcview setup`, parte 1): detecta el proyecto, los
//! agentes instalados (agentes falsos en el `PATH`; en Windows, uno `.exe` y
//! otro `.cmd`), si `mcview` está en el `PATH` y qué está ya hecho, y
//! muestra el plan sin escribir nada. Sin terminal y sin `--yes` muestra el
//! plan y sale con 2. (La aplicación del plan es T-ONB-09, en
//! `setup_onb09.rs`; acá solo cambia el caso `--yes`.) Todo contra carpetas
//! temporales y un HOME aislado: ningún caso toca la configuración real.

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Corre el binario con HOME aislado bajo `raiz`, sin las variables de cada
/// agente (los destinos salen de HOME), stdin en `/dev/null` y el `PATH`
/// reducido a `path_dirs`: así ningún agente real de esta máquina aparece.
fn ejecutar(
    raiz: &Path,
    cwd: &Path,
    args: &[&str],
    path_dirs: &[PathBuf],
) -> (i32, String, String) {
    let home = raiz.join("home");
    let mut cmd = Command::new(bin());
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("XDG_CONFIG_HOME")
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

/// Un agente falso en `dir`: ejecutable de verdad en Unix; en Windows, el
/// archivo con la extensión que npm dejaría (`codex` va como `.cmd` y el
/// resto como `.exe`, el par que pide el ticket).
fn agente_falso(dir: &Path, nombre: &str) {
    fs::create_dir_all(dir).unwrap();
    #[cfg(unix)]
    {
        let ruta = dir.join(nombre);
        fs::write(&ruta, "#!/bin/sh\nexit 0\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&ruta, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(windows)]
    {
        let ext = if nombre == "codex" { ".cmd" } else { ".exe" };
        fs::write(dir.join(format!("{nombre}{ext}")), b"") .unwrap();
    }
    #[cfg(not(any(unix, windows)))]
    {
        fs::write(dir.join(nombre), b"").unwrap();
    }
}

fn json_de(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|_| panic!("no es JSON: {s}"))
}

/// Raíz temporal con HOME y proyecto; el proyecto es una raíz git mínima
/// (carpeta `.git`), sin `mcview.toml` salvo que el caso lo escriba.
fn escenario(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let raiz = fixture(&format!("setup-onb08-{nombre}"));
    let home = raiz.join("home");
    let proyecto = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(proyecto.join(".git")).unwrap();
    (Dir(raiz.clone()), raiz, proyecto)
}

fn area(plan: &serde_json::Value, nombre: &str) -> Option<serde_json::Value> {
    plan["plan"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["area"] == nombre)
        .cloned()
}

#[test]
fn proyecto_nuevo_el_dry_run_muestra_el_plan_y_no_escribe() {
    let (_guarda, raiz, proyecto) = escenario("nuevo");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude");

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--dry-run"], &[binfake.clone()]);
    assert_eq!(code, 0, "{err}");
    for esperado in [
        "Found",
        "Plan",
        "Python",
        "Claude Code",
        "not found",
        "write",
        "mcview.toml",
        "install the skill",
        "Dry run: nothing was written.",
    ] {
        assert!(out.contains(esperado), "falta {esperado:?}: {out}");
    }
    assert!(
        out.contains(&proyecto.display().to_string()),
        "nombra la raíz del proyecto: {out}"
    );
    assert!(
        out.contains(&binfake.display().to_string()),
        "nombra el PATH del agente falso: {out}"
    );
    // Nada de lo que el plan anuncia se escribió.
    assert!(!proyecto.join("mcview.toml").exists(), "sin mcview.toml");
    assert!(!proyecto.join(".mcview").exists(), "sin índice");
    assert!(
        !raiz.join("home/.claude/skills/mcview").exists(),
        "sin skill instalada"
    );
}

#[test]
fn sin_terminal_y_sin_yes_muestra_el_plan_y_sale_2() {
    let (_guarda, raiz, proyecto) = escenario("sin-terminal");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup"], &[]);
    assert_eq!(code, 2, "sin terminal sale 2: {out} {err}");
    assert!(out.contains("Plan"), "muestra el plan: {out}");
    assert!(
        out.contains("no terminal to confirm"),
        "dice por qué no espera: {out}"
    );
    assert!(!proyecto.join("mcview.toml").exists(), "no escribió nada");
}

#[test]
fn proyecto_configurado_y_skill_instalada_salen_como_hechos() {
    let (_guarda, raiz, proyecto) = escenario("configurado");
    write(&proyecto, "mcview.toml", "[project]\nroot = \".\"\n");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");

    // La skill ya instalada se detecta intacta, sin tocarla.
    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", "claude"], &[]);
    assert_eq!(code, 0, "{err}");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude");

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["setup", "--json", "--dry-run"], &[binfake]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["nothing_written"], true, "{v}");
    assert_eq!(v["project"]["configured"], true, "{v}");
    assert_eq!(
        v["project"]["root"],
        proyecto.display().to_string(),
        "{v}"
    );
    let claude = v["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "claude")
        .expect("claude en la lista");
    assert_eq!(claude["found"], true, "{claude}");
    assert_eq!(claude["skill"], "intact", "{claude}");
    let paso = area(&v, "project").expect("paso de proyecto");
    assert_eq!(paso["done"], true, "{paso}");
    assert!(
        paso["action"].as_str().unwrap().contains("already present"),
        "{paso}"
    );
    let paso_claude = area(&v, "Claude Code").expect("paso de claude");
    assert!(
        paso_claude["action"]
            .as_str()
            .unwrap()
            .contains("already installed"),
        "{paso_claude}"
    );
}

#[test]
fn en_un_monorepo_manda_el_mcview_toml_mas_cercano() {
    let (_guarda, raiz, repo) = escenario("monorepo");
    write(&repo, "apps/web/mcview.toml", "[project]\nroot = \".\"\n");
    let web = repo.join("apps").join("web");
    fs::create_dir_all(web.join("src")).unwrap();

    let (code, out, err) = ejecutar(
        &raiz,
        &web.join("src"),
        &["setup", "--json", "--dry-run"],
        &[],
    );
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["project"]["root"], web.display().to_string(), "{v}");
    assert_eq!(v["project"]["configured"], true, "{v}");
}

#[test]
fn fuera_de_proyecto_no_hay_paso_de_proyecto() {
    let raiz = fixture("setup-onb08-fuera");
    fs::create_dir_all(raiz.join("home")).unwrap();
    let cwd = raiz.join("suelto");
    fs::create_dir_all(&cwd).unwrap();
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude");
    let _guarda = Dir(raiz.clone());

    let (code, out, err) =
        ejecutar(&raiz, &cwd, &["setup", "--json", "--dry-run"], &[binfake.clone()]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert!(v["project"].is_null(), "sin proyecto: {v}");
    assert!(area(&v, "project").is_none(), "sin paso de proyecto: {v}");
    assert!(area(&v, "PATH").is_some(), "{v}");
    assert!(area(&v, "Claude Code").is_some(), "{v}");

    let (code, out, err) = ejecutar(&raiz, &cwd, &["setup", "--dry-run"], &[binfake]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("not in a project"), "{out}");
}

#[test]
fn mcview_en_el_path_sale_hecho_y_fuera_sale_pendiente() {
    let (_guarda, raiz, proyecto) = escenario("en-path");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "mcview");

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["setup", "--json", "--dry-run"], &[binfake]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["path"]["mcview_on_path"], true, "{v}");
    let paso = area(&v, "PATH").expect("paso PATH");
    assert_eq!(paso["done"], true, "{paso}");
    assert!(
        paso["action"].as_str().unwrap().contains("already on PATH"),
        "{paso}"
    );

    let (code, out, err) = ejecutar(
        &raiz,
        &proyecto,
        &["setup", "--json", "--dry-run"],
        &[raiz.join("vacio")],
    );
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["path"]["mcview_on_path"], false, "{v}");
    assert!(
        !v["path"]["exe_dir"].as_str().unwrap().is_empty(),
        "el plan nombra dónde agregarlo: {v}"
    );
}

#[test]
fn yes_sin_terminal_aplica_el_plan() {
    // T-ONB-09 (Do 1 y caso «la nota de --yes»): --yes salta la pregunta y
    // aplica; la nota de T-ONB-08 («en esta parte nada se escribe») ya no
    // vale porque esta parte aplica. Este test exigía lo contrario en
    // T-ONB-08 y se reescribe con la misma fuerza sobre el comportamiento
    // nuevo.
    let (_guarda, raiz, proyecto) = escenario("con-yes");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");
    write(
        &proyecto,
        "app/main.py",
        "def create_app():\n    return 1\n\nif __name__ == \"__main__\":\n    create_app()\n",
    );

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["setup", "--yes"], &[]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("mcview.toml written"), "{out}");
    assert!(
        proyecto.join("mcview.toml").is_file(),
        "con --yes el proyecto quedó escrito"
    );
}

#[test]
fn flag_desconocido_sale_2_con_el_uso() {
    let (_guarda, raiz, proyecto) = escenario("flag");
    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["setup", "--nope"], &[]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("unrecognized arguments: --nope"), "{err}");
    assert!(err.contains("usage: mcview setup"), "{err}");
}

#[cfg(windows)]
#[test]
fn en_windows_un_exe_y_un_cmd_se_detectan() {
    let (_guarda, raiz, proyecto) = escenario("windows");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude"); // .exe
    agente_falso(&binfake, "codex"); // .cmd

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["setup", "--json", "--dry-run"], &[binfake]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    for (id, ext) in [("claude", "claude.exe"), ("codex", "codex.cmd")] {
        let a = v["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .expect("agente en la lista");
        assert_eq!(a["found"], true, "{a}");
        assert!(
            a["path"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains(ext),
            "{a}"
        );
    }
}
