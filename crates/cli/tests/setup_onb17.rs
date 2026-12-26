//! Candados de T-ONB-17 (`mcview setup --agents-md`): el bloque corto
//! entre marcas en el `AGENTS.md` de la raíz —crear, agregar, actualizar
//! sin duplicar y quitar— conservando byte a byte lo de fuera de las
//! marcas (CRLF incluido), sin tocar nada con las marcas rotas y
//! siguiendo un enlace solo si su destino queda dentro del proyecto.
//! Todo contra carpetas temporales y un HOME aislado, con rutas por
//! `join`: ningún caso toca la configuración real.

mod common;
use common::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Corre `mcview` con HOME aislado bajo `raíz`, sin agentes en el PATH
/// (una carpeta vacía), `SHELL` fijo y stdin cerrado.
fn ejecutar_en(
    raíz: &Path,
    cwd: &Path,
    args: &[&str],
) -> (i32, String, String) {
    let home = raíz.join("home");
    let mut cmd = Command::new(bin());
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("SHELL", "/bin/bash")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("GROK_HOME")
        .env_remove("ZDOTDIR")
        .env("PATH", raíz.join("binpath"));
    #[cfg(windows)]
    cmd.env("PATHEXT", ".COM;.EXE;.BAT;.CMD");
    let out = cmd.output().expect("mcview corre");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Raíz temporal con HOME y proyecto git mínimo ya configurado.
fn proyecto_base(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let guarda = fixture(&format!("setup-onb17-{nombre}"));
    let raíz = guarda.path().to_path_buf();
    fs::create_dir_all(raíz.join("home")).unwrap();
    fs::create_dir_all(raíz.join("binpath")).unwrap();
    let proyecto = raíz.join("proyecto");
    fs::create_dir_all(proyecto.join(".git")).unwrap();
    write(&proyecto, "pyproject.toml", "[project]\nname = \"shop\"\n");
    write(
        &proyecto,
        "app/main.py",
        "def create_app():\n    return 1\n\nif __name__ == \"__main__\":\n    create_app()\n",
    );
    write(
        &proyecto,
        "mcview.toml",
        "[project]\nname = \"shop\"\nroot = \".\"\n\n[roots]\ndirs = [\"app/\"]\n",
    );
    (guarda, raíz, proyecto)
}

fn agentes_md(proyecto: &Path) -> PathBuf {
    proyecto.join("AGENTS.md")
}

#[test]
fn sin_agents_md_no_toca_el_archivo_y_el_plan_nombra_la_opcion() {
    let (_g, raíz, proyecto) = proyecto_base("sin-opcion");
    let ruta = agentes_md(&proyecto);
    fs::write(&ruta, "hola\n").unwrap();

    // T-RUST-19FU: el bloque entra por defecto; con --no-agents-md el
    // plan lo dice y el archivo no se toca.
    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--dry-run", "--no-agents-md"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        out.contains("not included (--no-agents-md)"),
        "el plan nombra la opción: {out}"
    );
    assert_eq!(fs::read_to_string(&ruta).unwrap(), "hola\n");

    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--dry-run", "--json", "--no-agents-md"]);
    assert_eq!(code, 0, "{out} {err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["agents_md"]["requested"], false, "{v}");
    assert_eq!(v["agents_md"]["state"], "no-block", "{v}");
    assert_eq!(v["agents_md"]["block"], Value::Null, "{v}");
    assert_eq!(fs::read_to_string(&ruta).unwrap(), "hola\n");
}

#[test]
fn agents_md_crea_el_archivo_muestra_el_texto_y_no_duplica() {
    let (_g, raíz, proyecto) = proyecto_base("crea");
    let ruta = agentes_md(&proyecto);

    // El plan (también --dry-run y --json) muestra archivo y texto
    // completo sin escribir nada.
    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--dry-run"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("AGENTS.md"), "{out}");
    assert!(out.contains("<!-- mcview:start -->"), "{out}");
    assert!(
        out.contains("## mcview: structure of this repository"),
        "{out}"
    );
    assert!(
        out.contains("`mcview --orient <file or symbol>`"),
        "{out}"
    );
    assert!(!ruta.exists(), "el dry-run no crea el archivo");

    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--dry-run", "--json"]);
    assert_eq!(code, 0, "{out} {err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["agents_md"]["requested"], true, "{v}");
    assert_eq!(v["agents_md"]["state"], "absent", "{v}");
    assert!(
        v["agents_md"]["path"].as_str().unwrap().ends_with("AGENTS.md"),
        "{v}"
    );
    assert!(
        v["agents_md"]["block"]
            .as_str()
            .unwrap()
            .contains("## mcview: structure of this repository"),
        "{v}"
    );
    assert!(!ruta.exists());

    // Aplicar crea el archivo solo con el bloque.
    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--yes"]);
    assert_eq!(code, 0, "{out} {err}");
    let creado = fs::read_to_string(&ruta).unwrap();
    assert!(creado.starts_with("<!-- mcview:start -->\n"), "{creado}");
    assert!(creado.ends_with("<!-- mcview:end -->\n"), "{creado}");
    assert_eq!(creado.matches("<!-- mcview:start -->").count(), 1, "{creado}");
    assert_eq!(creado.matches("<!-- mcview:end -->").count(), 1, "{creado}");

    // Repetirlo no duplica ni cambia una sola línea.
    let (code, _out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--yes"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read_to_string(&ruta).unwrap(), creado);
}

#[test]
fn agents_md_actualiza_un_bloque_viejo_y_quitar_restaura_lo_demas() {
    let (_g, raíz, proyecto) = proyecto_base("actualiza");
    let ruta = agentes_md(&proyecto);
    fs::write(
        &ruta,
        "antes\n<!-- mcview:start -->\ntexto viejo\n<!-- mcview:end -->\ndespues\n",
    )
    .unwrap();

    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--yes"]);
    assert_eq!(code, 0, "{out} {err}");
    let puesto = fs::read_to_string(&ruta).unwrap();
    assert!(puesto.starts_with("antes\n<!-- mcview:start -->\n"), "{puesto}");
    assert!(puesto.ends_with("<!-- mcview:end -->\ndespues\n"), "{puesto}");
    assert!(!puesto.contains("texto viejo"), "{puesto}");
    assert_eq!(puesto.matches("<!-- mcview:start -->").count(), 1, "{puesto}");

    let (code, out, err) = ejecutar_en(&raíz, &proyecto, &["setup", "--remove", "--yes"]);
    assert_eq!(code, 0, "{out} {err}");
    assert_eq!(fs::read_to_string(&ruta).unwrap(), "antes\ndespues\n");
}

#[test]
fn poner_y_quitar_con_crlf_y_sin_salto_final_restaura_el_original() {
    let (_g, raíz, proyecto) = proyecto_base("crlf");
    let ruta = agentes_md(&proyecto);
    let original = b"uno\r\ndos\r\n".to_vec();
    fs::write(&ruta, &original).unwrap();

    let (code, _out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--yes"]);
    assert_eq!(code, 0, "{err}");
    let puesto = fs::read(&ruta).unwrap();
    assert!(
        puesto.starts_with(b"uno\r\ndos\r\n\r\n<!-- mcview:start -->\r\n"),
        "{puesto:?}"
    );
    assert!(puesto.ends_with(b"<!-- mcview:end -->\r\n"), "{puesto:?}");

    let (code, _out, err) = ejecutar_en(&raíz, &proyecto, &["setup", "--remove", "--yes"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read(&ruta).unwrap(), original, "byte a byte, CRLF incluido");

    // Sin salto de línea final: poner y quitar también restaura.
    let (_g, raíz, proyecto) = proyecto_base("sin-salto");
    let ruta = agentes_md(&proyecto);
    fs::write(&ruta, b"hola").unwrap();
    let (code, _out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--yes"]);
    assert_eq!(code, 0, "{err}");
    let (code, _out, err) = ejecutar_en(&raíz, &proyecto, &["setup", "--remove", "--yes"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(fs::read(&ruta).unwrap(), b"hola".to_vec());
}

#[test]
fn las_marcas_rotas_no_escriben_nada_al_poner_ni_al_quitar() {
    let (_g, raíz, proyecto) = proyecto_base("rotas");
    let ruta = agentes_md(&proyecto);
    let roto = "hola\n<!-- mcview:start -->\nsin cerrar\n";
    fs::write(&ruta, roto).unwrap();

    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--dry-run"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("markers"), "{out}");
    assert!(out.contains("will not be touched"), "{out}");

    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--yes"]);
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!(fs::read_to_string(&ruta).unwrap(), roto);

    let (code, out, err) = ejecutar_en(&raíz, &proyecto, &["setup", "--remove", "--yes"]);
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!(fs::read_to_string(&ruta).unwrap(), roto);
}

#[test]
fn remove_borra_el_archivo_si_solo_tenia_el_bloque() {
    let (_g, raíz, proyecto) = proyecto_base("borra");
    let ruta = agentes_md(&proyecto);
    let (code, _out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--yes"]);
    assert_eq!(code, 0, "{err}");
    assert!(ruta.is_file());

    let (code, out, err) = ejecutar_en(&raíz, &proyecto, &["setup", "--remove", "--yes"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(!ruta.exists(), "el archivo que solo tenía el bloque se borra");
}

#[test]
fn el_enlace_adentro_edita_el_destino_y_el_de_afuera_no_se_toca() {
    let (_g, raíz, proyecto) = proyecto_base("enlaces");
    let ruta = agentes_md(&proyecto);
    let destino = proyecto.join("CLAUDE.md");
    fs::write(&destino, "hola\n").unwrap();
    if let Err(e) = enlace(&destino, &ruta) {
        eprintln!("skipped: cannot create a symbolic link on this system ({e})");
        return;
    }

    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--yes"]);
    assert_eq!(code, 0, "{out} {err}");
    let meta = fs::symlink_metadata(&ruta).unwrap();
    assert!(meta.file_type().is_symlink(), "el enlace se conserva");
    assert!(
        fs::read_to_string(&destino).unwrap().contains("## mcview"),
        "el bloque quedó en el destino de adentro"
    );

    let (code, out, err) = ejecutar_en(&raíz, &proyecto, &["setup", "--remove", "--yes"]);
    assert_eq!(code, 0, "{out} {err}");
    let meta = fs::symlink_metadata(&ruta).unwrap();
    assert!(meta.file_type().is_symlink(), "el enlace se conserva al quitar");
    assert_eq!(fs::read_to_string(&destino).unwrap(), "hola\n");

    // Enlace hacia fuera del proyecto: no se toca ni al poner ni al quitar.
    let (_g, raíz, proyecto) = proyecto_base("enlace-fuera");
    let fuera_dir = raíz.join("fuera");
    fs::create_dir_all(&fuera_dir).unwrap();
    let destino_fuera = fuera_dir.join("CLAUDE.md");
    fs::write(&destino_fuera, "hola\n").unwrap();
    let ruta = agentes_md(&proyecto);
    if let Err(e) = enlace(&destino_fuera, &ruta) {
        eprintln!("skipped: cannot create a symbolic link on this system ({e})");
        return;
    }

    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--dry-run"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("outside the project"), "{out}");
    assert!(out.contains("will not be touched"), "{out}");

    let (code, out, err) =
        ejecutar_en(&raíz, &proyecto, &["setup", "--agents-md", "--yes"]);
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!(fs::read_to_string(&destino_fuera).unwrap(), "hola\n");

    let (code, out, err) = ejecutar_en(&raíz, &proyecto, &["setup", "--remove", "--yes"]);
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!(fs::read_to_string(&destino_fuera).unwrap(), "hola\n");
}

#[test]
fn remove_no_se_combina_con_agents_md_y_la_ayuda_lo_nombra() {
    let (_g, raíz, proyecto) = proyecto_base("combo");
    let (code, out, err) = ejecutar_en(
        &raíz,
        &proyecto,
        &["setup", "--remove", "--agents-md", "--yes"],
    );
    assert_eq!(code, 2, "{out} {err}");
    assert!(
        err.contains("--remove cannot be combined with --hooks or --no-path"),
        "{err}"
    );
    assert!(err.contains("--agents-md"), "{err}");

    let (code, out, err) = ejecutar_en(&raíz, &proyecto, &["setup", "--help"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("[--agents-md]"), "{out}");
    assert!(out.contains("--agents-md also adds"), "{out}");
    assert!(out.contains("combined with --hooks or --no-path, nor with"), "{out}");
    assert!(out.contains("--agents-md."), "{out}");

    let (code, out, err) = ejecutar_en(&raíz, &proyecto, &["--help"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("[--agents-md]"), "{out}");
}
