//! Candados de T-ONB-13 (`mcview doctor`): solo lee, una línea por
//! revisión con el comando que la arregla, `--json`, y sale con 1 si hay
//! problemas. Reusa la detección de `setup`: proyecto, agentes en el
//! `PATH` (agentes falsos; en Windows, `.exe`/`.cmd`), copia de la skill y
//! `mcview` en el `PATH`. Todo contra carpetas temporales y un HOME
//! aislado: ningún caso toca la configuración real ni escribe archivos.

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

/// Un ejecutable falso en `dir`: ejecutable de verdad en Unix; en Windows,
/// el archivo con la extensión que npm dejaría (`codex` va como `.cmd` y el
/// resto como `.exe`).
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
        fs::write(dir.join(format!("{nombre}{ext}")), b"").unwrap();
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
    let raiz = fixture(&format!("doctor-onb13-{nombre}"));
    let home = raiz.join("home");
    let proyecto = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(proyecto.join(".git")).unwrap();
    (Dir(raiz.clone()), raiz, proyecto)
}

fn revision(v: &serde_json::Value, area: &str) -> Option<serde_json::Value> {
    v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["area"] == area)
        .cloned()
}

/// Las rutas relativas (con `/`) de todo archivo bajo `dir`, ordenadas: la
/// foto del antes/después que prueba que `doctor` no escribió nada.
fn lista_archivos(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut pila: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        let Ok(entradas) = fs::read_dir(&d) else {
            continue;
        };
        for e in entradas.flatten() {
            let p = e.path();
            if p.is_dir() {
                pila.push(p);
            } else {
                let rel = p.strip_prefix(dir).unwrap_or(&p);
                out.push(
                    rel.to_string_lossy().replace('\\', "/"),
                );
            }
        }
    }
    out.sort();
    out
}

/// Un equipo sano: proyecto configurado con un `mcview.toml` legible,
/// `mcview` y `claude` falsos en el `PATH` y la skill de claude instalada
/// e intacta. Devuelve la raíz, el proyecto y el `bin/` falso.
fn equipo_sano(nombre: &str) -> (PathBuf, PathBuf, PathBuf, Dir) {
    let (guarda, raiz, proyecto) = escenario(nombre);
    write(&proyecto, "mcview.toml", "[project]\nroot = \".\"\n");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");
    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", "claude"], &[]);
    assert_eq!(code, 0, "la skill se instala: {err}");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude");
    agente_falso(&binfake, "mcview");
    (raiz, proyecto, binfake, guarda)
}

#[test]
fn equipo_sano_sale_0_una_linea_por_revision_y_no_escribe() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("sano");
    let home = raiz.join("home");
    let antes_proy = lista_archivos(&proyecto);
    let antes_home = lista_archivos(&home);

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor"], &[binfake.clone()]);
    assert_eq!(code, 0, "sin problemas sale 0: {out} {err}");
    for esperado in [
        "ok",
        "project",
        "mcview.toml at",
        "PATH",
        "mcview found at",
        "Claude Code",
        "skill installed at",
        "doctor: no problems found",
    ] {
        assert!(out.contains(esperado), "falta {esperado:?}: {out}");
    }
    // Una línea por revisión: tres revisiones y ninguna línea `problem`.
    let lineas: Vec<&str> = out.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lineas.len(), 5, "encabezado, tres revisiones y cierre: {out:?}");
    assert!(lineas.iter().all(|l| !l.starts_with("problem")), "{out}");

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["ok"], true, "{v}");
    assert_eq!(v["problems"], 0, "{v}");
    assert_eq!(v["nothing_written"], true, "{v}");
    assert_eq!(v["checks"].as_array().unwrap().len(), 3, "{v}");
    for area in ["project", "PATH", "Claude Code"] {
        let c = revision(&v, area).expect("revisión presente");
        assert_eq!(c["status"], "ok", "{c}");
        assert!(c["fix"].is_null(), "{c}");
    }

    // Doctor solo lee: ni el proyecto ni el HOME cambiaron.
    assert_eq!(lista_archivos(&proyecto), antes_proy);
    assert_eq!(lista_archivos(&home), antes_home);
    assert!(!proyecto.join(".mcview").exists(), "sin índice creado");
}

#[test]
fn tres_problemas_distintos_salen_1_con_su_arreglo() {
    let (_guarda, raiz, proyecto) = escenario("tres");
    write(&proyecto, "pyproject.toml", "[project]\nname = \"x\"\n");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "claude");
    // Sin `mcview.toml`, sin skill de claude y sin `mcview` en el PATH.
    let home = raiz.join("home");
    let antes_proy = lista_archivos(&proyecto);
    let antes_home = lista_archivos(&home);

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor"], &[binfake.clone()]);
    assert_eq!(code, 1, "con problemas sale 1: {out} {err}");
    let de_problema: Vec<&str> = out
        .lines()
        .filter(|l| l.starts_with("problem"))
        .collect();
    assert_eq!(de_problema.len(), 3, "una línea por problema: {out}");
    for esperado in [
        "no mcview.toml at",
        "fix: cd ",
        "mcview --init",
        "mcview not on PATH",
        "fix: add ",
        "to PATH",
        "no skill copy at",
        "fix: mcview skill --setup claude",
        "doctor: 3 problems found",
    ] {
        assert!(out.contains(esperado), "falta {esperado:?}: {out}");
    }

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 1, "{err}");
    let v = json_de(&out);
    assert_eq!(v["ok"], false, "{v}");
    assert_eq!(v["problems"], 3, "{v}");
    let proyecto_rev = revision(&v, "project").expect("revisión de proyecto");
    assert_eq!(proyecto_rev["status"], "problem", "{proyecto_rev}");
    assert!(
        proyecto_rev["fix"].as_str().unwrap().contains("mcview --init"),
        "{proyecto_rev}"
    );
    let path_rev = revision(&v, "PATH").expect("revisión de PATH");
    assert_eq!(path_rev["status"], "problem", "{path_rev}");
    assert!(
        path_rev["fix"].as_str().unwrap().contains("to PATH"),
        "{path_rev}"
    );
    let claude = revision(&v, "Claude Code").expect("revisión de Claude");
    assert_eq!(claude["status"], "problem", "{claude}");
    assert_eq!(
        claude["fix"].as_str().unwrap(),
        "mcview skill --setup claude",
        "{claude}"
    );

    // Nada de lo que falta se creó al diagnosticar.
    assert_eq!(lista_archivos(&proyecto), antes_proy);
    assert_eq!(lista_archivos(&home), antes_home);
    assert!(!proyecto.join("mcview.toml").exists(), "sin mcview.toml");
    assert!(
        !home.join(".claude/skills/mcview").exists(),
        "sin skill instalada"
    );
}

#[test]
fn toml_que_no_se_lee_es_problema_con_su_arreglo() {
    let (_guarda, raiz, proyecto) = escenario("toml-roto");
    write(&proyecto, "mcview.toml", "esto no es = [\n");
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "mcview");

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 1, "{err}");
    let v = json_de(&out);
    assert_eq!(v["problems"], 1, "{v}");
    let c = revision(&v, "project").expect("revisión de proyecto");
    assert_eq!(c["status"], "problem", "{c}");
    assert!(
        c["detail"].as_str().unwrap().contains("does not parse"),
        "{c}"
    );
    assert!(
        c["fix"].as_str().unwrap().contains("mcview --init --force"),
        "{c}"
    );

    // En texto sigue siendo una sola línea por revisión.
    let binfake = raiz.join("bin");
    let (code, out, err) = ejecutar(&raiz, &proyecto, &["doctor"], &[binfake]);
    assert_eq!(code, 1, "{err}");
    let de_problema: Vec<&str> = out
        .lines()
        .filter(|l| l.starts_with("problem"))
        .collect();
    assert_eq!(de_problema.len(), 1, "una sola línea de problema: {out}");
}

#[test]
fn skill_no_intacta_sugiere_force_en_el_arreglo() {
    let (raiz, proyecto, binfake, _guarda) = equipo_sano("no-intacta");
    let copia = raiz.join("home/.claude/skills/mcview/SKILL.md");
    fs::write(&copia, "editada a mano\n").unwrap();

    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 1, "{err}");
    let v = json_de(&out);
    assert_eq!(v["problems"], 1, "{v}");
    let claude = revision(&v, "Claude Code").expect("revisión de Claude");
    assert_eq!(claude["status"], "problem", "{claude}");
    assert!(
        claude["detail"].as_str().unwrap().contains("not intact"),
        "{claude}"
    );
    assert_eq!(
        claude["fix"].as_str().unwrap(),
        "mcview skill --setup claude --force",
        "{claude}"
    );
}

#[test]
fn fuera_de_proyecto_omite_el_proyecto_y_revisa_la_maquina() {
    let raiz = fixture("doctor-onb13-fuera");
    fs::create_dir_all(raiz.join("home")).unwrap();
    let cwd = raiz.join("suelto");
    fs::create_dir_all(&cwd).unwrap();
    let binfake = raiz.join("bin");
    agente_falso(&binfake, "mcview");
    let _guarda = Dir(raiz.clone());

    let (code, out, err) =
        ejecutar(&raiz, &cwd, &["doctor", "--json"], &[binfake]);
    assert_eq!(code, 0, "fuera de proyecto no es un problema: {err}");
    let v = json_de(&out);
    let c = revision(&v, "project").expect("revisión de proyecto");
    assert_eq!(c["status"], "skip", "{c}");
    // Sin agentes en el PATH, no hay líneas de agentes: no usarlos no falla.
    assert!(revision(&v, "Claude Code").is_none(), "{v}");
    assert_eq!(revision(&v, "PATH").unwrap()["status"], "ok", "{v}");
}

#[test]
fn flag_desconocido_sale_2_con_el_uso() {
    let (_guarda, raiz, proyecto) = escenario("flag");
    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["doctor", "--nope"], &[]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("unrecognized arguments: --nope"), "{err}");
    assert!(err.contains("usage: mcview doctor"), "{err}");

    let (code, out, _err) =
        ejecutar(&raiz, &proyecto, &["doctor", "--json", "--nope"], &[]);
    assert_eq!(code, 1, "con --json el error sale 1: {out}");
    let v = json_de(&out);
    assert!(
        v["error"].as_str().unwrap().contains("unrecognized arguments"),
        "{v}"
    );
}

#[test]
fn la_ayuda_nombra_doctor() {
    let dir = fixture("doctor-onb13-ayuda");
    let (code, out, err) = run(&dir, &["--help"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("mcview doctor"), "la ayuda nombra el comando: {out}");
    let _guarda = Dir(dir);
}
