//! Candados T-RUST-19DP: `mcview update` y `mcview skill` contra una
//! release falsa servida en local (`file://`), sin red y sin tocar el HOME
//! real: cada caso usa `HOME`, prefijo y proyecto temporales.

use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod common;
use common::write;

fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn exe_nombre() -> &'static str {
    if cfg!(windows) { "mcview.exe" } else { "mcview" }
}

fn triple() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        _ => "desconocido",
    }
}

fn sha256(path: &Path) -> String {
    let bytes = fs::read(path).unwrap();
    let mut h = Sha256::new();
    h.update(&bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Carpeta propia de la prueba dentro de `target/`. El binario de depuración
/// pesa cientos de MB: ahí se enlaza sin copiarlo, y no llena un `/tmp` en RAM.
fn carpeta(nombre: &str) -> common::Dir {
    let raiz = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("19dp-{nombre}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    fs::create_dir_all(&raiz).unwrap();
    common::Dir(raiz)
}

/// Enlaza el binario real bajo `<raiz>/prefijo/bin` con el estado que deja el
/// instalador desde una release (versión, sha256 del asset, origen y lista
/// de archivos, igual que `scripts/install.sh`), y devuelve esa ruta.
/// Con `propio=false` no anota estado.
fn instalar_copia(raiz: &Path, propio: bool) -> PathBuf {
    let bin_dir = raiz.join("prefijo").join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let exe = bin_dir.join(exe_nombre());
    fs::hard_link(common::bin(), &exe).unwrap();
    if propio {
        let estado = raiz.join("prefijo").join("share").join("mcview-rust");
        fs::create_dir_all(&estado).unwrap();
        fs::write(
            estado.join("installed-version.txt"),
            format!("mcview {}\n", version()),
        )
        .unwrap();
        fs::write(estado.join("installed-sha.txt"), format!("{}\n", sha256(&exe))).unwrap();
        fs::write(
            estado.join("installed-origin.txt"),
            format!("file://{}\n", raiz.join("sin-origen.tar.gz").display()),
        )
        .unwrap();
        fs::write(estado.join("installed-files.txt"), "mcview\n").unwrap();
    }
    exe
}

fn estado_de(raiz: &Path) -> PathBuf {
    raiz.join("prefijo").join("share").join("mcview-rust")
}

/// Publica en `<raiz>/releases` una release falsa de `etiqueta` (con un
/// `LATEST` y el asset de esta plataforma, con sha256 bueno o malo).
/// El asset trae un texto en vez del binario: sirve donde `update` se detiene
/// antes de ejecutarlo.
fn release_falsa(raiz: &Path, etiqueta: &str, sha_malo: bool) -> PathBuf {
    publicar(raiz, etiqueta, sha_malo, false)
}

/// Como [`release_falsa`], pero con el binario real dentro del asset.
fn release_instalable(raiz: &Path, etiqueta: &str) -> PathBuf {
    publicar(raiz, etiqueta, false, true)
}

fn publicar(raiz: &Path, etiqueta: &str, sha_malo: bool, instalable: bool) -> PathBuf {
    let base = raiz.join("releases");
    let dir = base.join(format!("v{etiqueta}"));
    let stage_padre = raiz.join("stage");
    let dist = format!("mcview-{etiqueta}-{}", triple());
    let stage = stage_padre.join(&dist);
    fs::create_dir_all(&dir).unwrap();
    fs::create_dir_all(&stage).unwrap();
    if instalable {
        fs::hard_link(common::bin(), stage.join(exe_nombre())).unwrap();
    } else {
        fs::write(stage.join(exe_nombre()), "no es un binario\n").unwrap();
    }
    let asset = if cfg!(windows) {
        format!("{dist}.zip")
    } else {
        format!("{dist}.tar.gz")
    };
    let asset_path = dir.join(&asset);
    // En Windows, el tar de System32: el de Git Bash (GNU) no abre `.zip`.
    let tar_prog = if cfg!(windows) {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
        let p = Path::new(&root).join("System32").join("tar.exe");
        if p.exists() {
            p
        } else {
            PathBuf::from("tar")
        }
    } else {
        PathBuf::from("tar")
    };
    let mut tar = Command::new(&tar_prog);
    if cfg!(windows) {
        tar.args(["--format", "zip", "-cf"]);
    } else {
        tar.args(["-czf"]);
    }
    let salida = tar
        .arg(&asset_path)
        .arg("-C")
        .arg(&stage_padre)
        .arg(&dist)
        .output()
        .expect("tar del sistema");
    assert!(salida.status.success(), "tar: {}", String::from_utf8_lossy(&salida.stderr));
    let mut bueno = sha256(&asset_path);
    if sha_malo {
        bueno.replace_range(..1, "0");
        if bueno == sha256(&asset_path) {
            bueno.replace_range(..1, "f");
        }
    }
    fs::write(dir.join(format!("{asset}.sha256")), format!("{bueno}  {asset}\n")).unwrap();
    fs::write(base.join("LATEST"), format!("{etiqueta}\n")).unwrap();
    base
}

fn correr(exe: &Path, home: &Path, cwd: &Path, base: Option<&Path>, args: &[&str]) -> (i32, String, String) {
    let tmp = home.join("tmp");
    fs::create_dir_all(&tmp).unwrap();
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env("TMPDIR", &tmp)
        .env("TMP", &tmp)
        .env("TEMP", &tmp)
        .env_remove("MCVIEW_TARGET")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CODEX_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("GROK_HOME")
        .env("MCVIEW_EXTRACT_NO_CACHE", "1");
    match base {
        Some(b) => {
            cmd.env("MCVIEW_RELEASE_BASE", format!("file://{}", b.display()));
        }
        None => {
            cmd.env_remove("MCVIEW_RELEASE_BASE");
        }
    }
    let out = cmd.output().expect("mcview corre");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn json_de(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|_| panic!("no es JSON: {s}"))
}

#[test]
fn update_al_dia_sale_cero_y_lo_dice() {
    let guarda = carpeta("update-aldia"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    fs::create_dir_all(&home).unwrap();
    let base = release_falsa(&raiz, version(), false);
    let exe = instalar_copia(&raiz, true);
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("up to date"), "{out}");
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update", "--check", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["status"], "up-to-date");
    assert_eq!(v["update_available"], false);
    assert_eq!(v["latest_version"], version());
}

#[test]
fn update_mas_nuevo_que_la_release_no_degrada() {
    let guarda = carpeta("update-nuevo"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    fs::create_dir_all(&home).unwrap();
    let base = release_falsa(&raiz, "0.0.1", false);
    let exe = instalar_copia(&raiz, true);
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["status"], "newer-than-release");
    assert_eq!(v["update_available"], false);
}

#[test]
fn update_sin_conexion_falla_y_no_toca_nada() {
    let guarda = carpeta("update-sinred"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    fs::create_dir_all(&home).unwrap();
    let exe = instalar_copia(&raiz, true);
    let antes = fs::read(&exe).unwrap();
    let (code, out, err) = correr(&exe, &home, &home, Some(&raiz.join("no-existe")), &["update", "--json"]);
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!(json_de(&out)["status"], "error");
    assert_eq!(fs::read(&exe).unwrap(), antes);
}

#[test]
fn update_sha_malo_deja_el_binario_anterior_intacto() {
    let guarda = carpeta("update-shamalo"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    fs::create_dir_all(&home).unwrap();
    let base = release_falsa(&raiz, "9.9.9", true);
    let exe = instalar_copia(&raiz, true);
    let antes = fs::read(&exe).unwrap();
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update"]);
    assert_eq!(code, 1, "{out} {err}");
    assert!(err.contains("sha256 mismatch"), "{err}");
    assert!(err.contains("previous mcview is intact"), "{err}");
    assert_eq!(fs::read(&exe).unwrap(), antes);
    // Y el anterior sigue funcionando.
    let (code, out, _) = correr(&exe, &home, &home, None, &["--version"]);
    assert_eq!(code, 0);
    assert_eq!(out.trim(), version());
}

#[test]
fn update_check_solo_informa_y_no_propio_no_reemplaza() {
    let guarda = carpeta("update-nopropio"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    fs::create_dir_all(&home).unwrap();
    let base = release_falsa(&raiz, "9.9.9", false);
    // Sin estado del instalador: vino de otra vía (cargo, un paquete...).
    let exe = instalar_copia(&raiz, false);
    let antes = fs::read(&exe).unwrap();
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update", "--check", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["status"], "update-available");
    assert_eq!(v["installer_owned"], false);
    assert_eq!(fs::read(&exe).unwrap(), antes, "--check no debe tocar el binario");
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update", "--json"]);
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!(json_de(&out)["status"], "not-owned");
    assert!(json_de(&out)["error"].as_str().unwrap().contains("will not be replaced"));
    assert_eq!(fs::read(&exe).unwrap(), antes);
}

#[test]
fn update_desde_el_codigo_no_reemplaza_aunque_quede_un_origen_viejo() {
    let guarda = carpeta("update-desde-codigo"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    fs::create_dir_all(&home).unwrap();
    let base = release_falsa(&raiz, "9.9.9", false);
    let exe = instalar_copia(&raiz, true);
    // Como `install.sh --from-source`: versión anotada, pero installed-sha.txt
    // con el SHA de git; y un installed-origin.txt viejo de una release.
    let estado = estado_de(&raiz);
    fs::write(
        estado.join("installed-sha.txt"),
        "0123456789abcdef0123456789abcdef01234567\n",
    )
    .unwrap();
    let antes = fs::read(&exe).unwrap();
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update", "--check", "--json"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(json_de(&out)["installer_owned"], false);
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update", "--json"]);
    assert_eq!(code, 1, "{out} {err}");
    let v = json_de(&out);
    assert_eq!(v["status"], "not-owned");
    let msg = v["error"].as_str().unwrap();
    assert!(msg.contains("source build"), "{msg}");
    assert!(msg.contains("will not be replaced") || msg.contains("not be replaced"), "{msg}");
    assert_eq!(fs::read(&exe).unwrap(), antes);
}

#[test]
fn update_el_consejo_para_la_skill_funciona_al_copiarlo() {
    let guarda = carpeta("update-consejo"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    let cwd = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    let base = release_instalable(&raiz, "9.9.9");
    let exe = instalar_copia(&raiz, true);

    // Copia personal sin manifiesto y con contenido de otra versión (codex):
    // sin --force, `skill --setup codex` respondería «looks modified».
    let codex = home.join(".agents").join("skills").join("mcview");
    fs::create_dir_all(&codex).unwrap();
    fs::write(codex.join("SKILL.md"), "skill vieja sin manifiesto\n").unwrap();
    // Copia de proyecto con manifiesto, tocada a mano (claude --project).
    let (code, _, err) = correr(&exe, &home, &cwd, None, &["skill", "--setup", "claude", "--project"]);
    assert_eq!(code, 0, "{err}");
    let claude_proy = cwd.join(".claude").join("skills").join("mcview").join("SKILL.md");
    let mut c = fs::read_to_string(&claude_proy).unwrap();
    c.push_str("\nnota a mano\n");
    fs::write(&claude_proy, &c).unwrap();

    let (code, out, err) = correr(&exe, &home, &cwd, Some(&base), &["update", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    let pendientes = v["skills_pending"].as_array().unwrap().clone();
    let consejo = |marcador: &str| -> String {
        let linea = pendientes
            .iter()
            .filter_map(|p| p.as_str())
            .find(|p| p.contains(marcador))
            .unwrap_or_else(|| panic!("sin pendiente para {marcador}: {pendientes:?}"))
            .to_owned();
        linea
            .split('`')
            .nth(1)
            .unwrap_or_else(|| panic!("el pendiente no trae comando: {linea}"))
            .to_owned()
    };
    let cmd_codex = consejo(".agents");
    assert!(cmd_codex.contains("--force"), "{cmd_codex}");
    let cmd_claude = consejo(".claude");
    assert!(cmd_claude.contains("--project"), "{cmd_claude}");
    assert!(cmd_claude.contains("--force"), "{cmd_claude}");

    // El comando aconsejado, tal cual, deja la copia instalada e intacta.
    for cmd in [&cmd_codex, &cmd_claude] {
        let args: Vec<&str> = cmd.split_whitespace().skip(1).collect();
        assert_eq!(args[0], "skill", "{cmd}");
        let (code, out, err) = correr(&exe, &home, &cwd, None, &args);
        assert_eq!(code, 0, "{cmd}: {out} {err}");
    }
    assert!(codex.join(".mcview-manifest.txt").is_file());
    assert!(!fs::read_to_string(&claude_proy).unwrap().contains("nota a mano"));
}

#[cfg(unix)]
#[test]
fn update_si_el_reemplazo_falla_no_retira_el_extract() {
    use std::os::unix::fs::PermissionsExt;
    let guarda = carpeta("update-falla-extract"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    fs::create_dir_all(&home).unwrap();
    let base = release_falsa(&raiz, "9.9.9", false);
    let exe = instalar_copia(&raiz, true);
    let bin_dir = exe.parent().unwrap().to_path_buf();
    let extract = bin_dir.join("mcview-extract");
    fs::write(&extract, "extract de la version actual\n").unwrap();
    let antes = fs::read(&exe).unwrap();
    // Sin permiso de escritura en bin/: la copia de prueba/reemplazo falla.
    fs::set_permissions(&bin_dir, fs::Permissions::from_mode(0o500)).unwrap();
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update"]);
    fs::set_permissions(&bin_dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(code, 1, "{out} {err}");
    assert_eq!(fs::read(&exe).unwrap(), antes);
    assert_eq!(
        fs::read_to_string(&extract).unwrap(),
        "extract de la version actual\n"
    );
}

#[test]
fn update_reemplaza_refresca_la_skill_intacta_y_nombra_la_tocada() {
    let guarda = carpeta("update-completo"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    let cwd = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    let base = release_instalable(&raiz, "9.9.9");
    let exe = instalar_copia(&raiz, true);

    // Una copia intacta (claude) y una tocada a mano (codex).
    let (code, _, err) = correr(&exe, &home, &cwd, None, &["skill", "--setup", "claude"]);
    assert_eq!(code, 0, "{err}");
    let (code, _, err) = correr(&exe, &home, &cwd, None, &["skill", "--setup", "codex"]);
    assert_eq!(code, 0, "{err}");
    let tocada = home.join(".agents").join("skills").join("mcview").join("SKILL.md");
    let mut contenido = fs::read_to_string(&tocada).unwrap();
    contenido.push_str("\nnota a mano\n");
    fs::write(&tocada, &contenido).unwrap();

    let estado = raiz.join("prefijo").join("share").join("mcview-rust");
    let (code, out, err) = correr(&exe, &home, &cwd, Some(&base), &["update", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["status"], "updated");
    assert_eq!(v["latest_version"], "9.9.9");
    let refrescadas = v["skills_refreshed"].as_array().unwrap();
    assert!(
        refrescadas.iter().any(|r| r.as_str().unwrap().contains(".claude")),
        "refrescó claude: {v}"
    );
    let pendientes = v["skills_pending"].as_array().unwrap();
    assert!(
        pendientes.iter().any(|r| r.as_str().unwrap().contains(".agents")),
        "nombró la tocada sin pisarla: {v}"
    );
    assert_eq!(v["mcp_restart_required"], true);
    assert!(fs::read_to_string(&tocada).unwrap().contains("nota a mano"));
    // El estado quedó anotado como hace el instalador, y el binario corre.
    assert!(fs::read_to_string(estado.join("installed-origin.txt"))
        .unwrap()
        .contains("9.9.9"));
    let (code, out, _) = correr(&exe, &home, &cwd, None, &["--version"]);
    assert_eq!(code, 0);
    assert_eq!(out.trim(), version());
}

#[test]
fn skill_intacta_se_reinstala_y_tocada_exige_force() {
    let guarda = carpeta("skill-copia"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    let cwd = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    let exe = instalar_copia(&raiz, false);

    let (code, out, err) = correr(&exe, &home, &cwd, None, &["skill", "--setup", "claude", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["status"], "installed");
    let dest = home.join(".claude").join("skills").join("mcview");
    assert!(dest.join("SKILL.md").is_file());
    assert_eq!(fs::read_to_string(dest.join(".mcview-version")).unwrap().trim(), version());
    assert!(dest.join(".mcview-manifest.txt").is_file());
    assert!(dest.join("references").join("instalar.md").is_file());

    // Intacta: se puede reinstalar sin --force.
    let (code, _, err) = correr(&exe, &home, &cwd, None, &["skill", "--setup", "claude"]);
    assert_eq!(code, 0, "{err}");

    // Tocada a mano: no se pisa sin --force, y con --force sí.
    let md = dest.join("SKILL.md");
    let mut c = fs::read_to_string(&md).unwrap();
    c.push_str("\nnota a mano\n");
    fs::write(&md, &c).unwrap();
    let (code, out, _) = correr(&exe, &home, &cwd, None, &["skill", "--setup", "claude", "--json"]);
    assert_eq!(code, 1);
    assert_eq!(json_de(&out)["status"], "skipped-modified");
    assert!(fs::read_to_string(&md).unwrap().contains("nota a mano"));
    let (code, _, err) = correr(&exe, &home, &cwd, None, &["skill", "--setup", "claude", "--force"]);
    assert_eq!(code, 0, "{err}");
    assert!(!fs::read_to_string(&md).unwrap().contains("nota a mano"));

    // --project escribe bajo el proyecto, no bajo HOME.
    let (code, _, err) = correr(&exe, &home, &cwd, None, &["skill", "--setup", "opencode", "--project"]);
    assert_eq!(code, 0, "{err}");
    assert!(cwd.join(".opencode").join("skills").join("mcview").join("SKILL.md").is_file());
}

#[test]
fn la_ayuda_nombra_update_y_skill() {
    let g1 = carpeta("ayuda");
    let g2 = carpeta("ayuda2");
    let (code, out, _) = correr(&common::bin(), &g1.0, &g2.0, None, &["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("mcview update"), "{out}");
    assert!(out.contains("mcview skill --setup"), "{out}");
    assert!(out.contains("--check"), "{out}");
}

#[test]
fn json_map_hook_y_mcp_no_nombran_versiones_nuevas() {
    // Una release falsa con versión nueva publicada en local: nada de lo
    // que no es `update` debe nombrarla (la red es solo de `update`).
    let guarda = carpeta("sin-red"); let raiz = guarda.0.clone();
    let home = raiz.join("home");
    let proyecto = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&proyecto).unwrap();
    let base = release_falsa(&raiz, "9.9.9", false);
    write(&proyecto, "mcview.toml", "language = \"python\"\n");
    write(&proyecto, "a.py", "def a():\n    return 1\n\ndef b():\n    return a()\n\nb()\n");
    let exe = common::bin();

    for args in [&["--json"][..], &["--map"][..], &["--map", "--json"][..]] {
        let (code, out, err) = correr(&exe, &home, &proyecto, Some(&base), args);
        assert_eq!(code, 0, "{args:?}: {err}");
        assert!(!out.contains("9.9.9"), "{args:?} nombra la versión nueva: {out}");
        assert!(!out.contains("update available"), "{args:?}: {out}");
    }

    // El hook, con un evento SessionStart y sin configuración: calla y sale 0.
    let mut hijo = Command::new(&exe)
        .arg("hook")
        .current_dir(&proyecto)
        .env("HOME", &home)
        .env("MCVIEW_RELEASE_BASE", format!("file://{}", base.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        hijo.stdin.take().unwrap(),
        "{{\"hook_event_name\":\"SessionStart\",\"cwd\":\"{}\"}}",
        proyecto.display()
    )
    .unwrap();
    let salida = hijo.wait_with_output().unwrap();
    assert_eq!(salida.status.code(), Some(0));
    let texto = String::from_utf8_lossy(&salida.stdout).into_owned()
        + &String::from_utf8_lossy(&salida.stderr);
    assert!(!texto.contains("9.9.9"), "el hook nombra la versión nueva: {texto}");

    // El MCP responde tools/list sin nombrar versiones nuevas.
    let mut hijo = Command::new(&exe)
        .arg("--mcp")
        .current_dir(&proyecto)
        .env("HOME", &home)
        .env("MCVIEW_RELEASE_BASE", format!("file://{}", base.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    {
        let mut stdin = hijo.stdin.take().unwrap();
        writeln!(stdin, "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{{}}}}").unwrap();
        writeln!(stdin, "{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{{}}}}").unwrap();
    }
    let salida = hijo.wait_with_output().unwrap();
    assert!(salida.status.success());
    let texto = String::from_utf8_lossy(&salida.stdout).into_owned();
    assert!(texto.contains("tools/list") || texto.contains("mcview_"), "{texto}");
    assert!(!texto.contains("9.9.9"), "el MCP nombra la versión nueva: {texto}");
}

#[test]
fn update_avisa_si_no_puede_anotar_la_instalacion() {
    let guarda = carpeta("update-sin-registro");
    let raiz = guarda.0.clone();
    let home = raiz.join("home");
    fs::create_dir_all(&home).unwrap();
    let base = release_instalable(&raiz, "9.9.9");
    let exe = instalar_copia(&raiz, true);
    // Un directorio donde va un archivo del registro: escribirlo falla.
    let origen = estado_de(&raiz).join("installed-origin.txt");
    fs::remove_file(&origen).unwrap();
    fs::create_dir(&origen).unwrap();
    let (code, out, err) = correr(&exe, &home, &home, Some(&base), &["update", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["status"], "updated");
    let notas = v["notes"].to_string();
    assert!(notas.contains("install record could not be written"), "{notas}");
}
