//! `mcview update` con el binario ya en la última release: lo que instaló
//! puede haber quedado atrasado, y se refresca igual. Todo contra una release
//! falsa en local (`file://`), con `HOME`, prefijo y proyecto temporales.

use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;

const PLUGIN_VIEJO: &str = include_str!("fixtures/plugin_opencode_v0.7.0.js");

struct Caso {
    _guarda: common::Dir,
    exe: PathBuf,
    home: PathBuf,
    cwd: PathBuf,
    base: PathBuf,
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Un binario con el estado que anota el instalador (o el de un build desde
/// el código, con `propio=false`) y una release publicada de `ultima`.
fn caso(nombre: &str, propio: bool, ultima: &str) -> Caso {
    let raiz = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("aldia-{nombre}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    let estado = raiz.join("prefijo").join("share").join("mcview-rust");
    let bin = raiz.join("prefijo").join("bin");
    let (home, cwd, base) = (raiz.join("home"), raiz.join("proyecto"), raiz.join("releases"));
    for d in [&estado, &bin, &home.join("tmp"), &cwd, &base] {
        fs::create_dir_all(d).unwrap();
    }
    let exe = bin.join(if cfg!(windows) { "mcview.exe" } else { "mcview" });
    fs::hard_link(common::bin(), &exe).unwrap();
    let version = env!("CARGO_PKG_VERSION");
    fs::write(estado.join("installed-version.txt"), format!("mcview {version}\n")).unwrap();
    let sha = if propio { "a".repeat(64) } else { "a".repeat(40) };
    fs::write(estado.join("installed-sha.txt"), format!("{sha}\n")).unwrap();
    fs::write(base.join("LATEST"), format!("{ultima}\n")).unwrap();
    Caso { _guarda: common::Dir(raiz), exe, home, cwd, base }
}

impl Caso {
    fn correr(&self, args: &[&str]) -> String {
        let tmp = self.home.join("tmp");
        let mut cmd = Command::new(&self.exe);
        cmd.args(args)
            .current_dir(&self.cwd)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("TMPDIR", &tmp)
            .env("TMP", &tmp)
            .env("TEMP", &tmp)
            .env("MCVIEW_RELEASE_BASE", format!("file://{}", self.base.display()));
        for v in ["MCVIEW_TARGET", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "XDG_CONFIG_HOME", "GROK_HOME"] {
            cmd.env_remove(v);
        }
        let out = cmd.output().expect("mcview corre");
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn json(&self, args: &[&str]) -> serde_json::Value {
        serde_json::from_str(&self.correr(args)).expect("un objeto JSON")
    }

    fn copia(&self, carpeta: &str) -> PathBuf {
        self.home.join(carpeta).join("skills").join("mcview")
    }

    fn plugin(&self) -> PathBuf {
        self.home.join(".config").join("opencode").join("plugin").join("mcview.js")
    }

    /// Deja la copia como la habría escrito otra versión: intacta según su
    /// manifiesto, con otro contenido y otra versión anotada.
    fn fechar(&self, dest: &Path, version: &str) {
        let viejo = format!("skill de la {version}\n");
        let nota = format!("{version}\n");
        let mut manifiesto = fs::read_to_string(dest.join(".mcview-manifest.txt")).unwrap();
        for (rel, texto) in [("SKILL.md", &viejo), (".mcview-version", &nota)] {
            let antes = sha256(&fs::read(dest.join(rel)).unwrap());
            fs::write(dest.join(rel), texto).unwrap();
            manifiesto = manifiesto.replace(
                &format!("{antes}  {rel}\n"),
                &format!("{}  {rel}\n", sha256(texto.as_bytes())),
            );
        }
        fs::write(dest.join(".mcview-manifest.txt"), manifiesto).unwrap();
    }

    fn plugin_viejo(&self) {
        fs::create_dir_all(self.plugin().parent().unwrap()).unwrap();
        fs::write(self.plugin(), PLUGIN_VIEJO).unwrap();
    }
}

fn skill(dest: &Path) -> String {
    fs::read_to_string(dest.join("SKILL.md")).unwrap()
}

fn rutas(v: &serde_json::Value) -> Vec<String> {
    v.as_array().expect("una lista").iter().map(|r| r.as_str().unwrap().to_owned()).collect()
}

#[test]
fn al_dia_refresca_solo_lo_atrasado_y_no_pisa_lo_tocado() {
    let c = caso("refresca", true, env!("CARGO_PKG_VERSION"));
    for agente in ["claude", "codex", "grok"] {
        c.correr(&["skill", "--setup", agente]);
    }
    let (vieja, tocada, vigente) = (c.copia(".claude"), c.copia(".agents"), c.copia(".grok"));
    let actual = skill(&vigente);
    c.fechar(&vieja, "0.0.1");
    fs::write(tocada.join("SKILL.md"), "nota a mano\n").unwrap();
    c.plugin_viejo();

    // `--check` informa y no escribe.
    let v = c.json(&["update", "--check", "--json"]);
    assert!(v.get("skills_refreshed").is_none(), "{v}");
    assert_eq!(skill(&vieja), "skill de la 0.0.1\n");
    assert_eq!(fs::read_to_string(c.plugin()).unwrap(), PLUGIN_VIEJO);

    let v = c.json(&["update", "--json"]);
    assert_eq!(v["status"], "up-to-date");
    assert_eq!(
        rutas(&v["skills_refreshed"]),
        [vieja.display().to_string(), c.plugin().display().to_string()],
        "la vigente no se nombra: no cambió"
    );
    let pendientes = rutas(&v["skills_pending"]);
    assert_eq!(pendientes.len(), 1, "{v}");
    assert!(pendientes[0].starts_with(&tocada.display().to_string()), "{v}");
    assert_eq!(skill(&vieja), actual);
    assert_eq!(skill(&tocada), "nota a mano\n");
    assert_ne!(fs::read_to_string(c.plugin()).unwrap(), PLUGIN_VIEJO);
    let respaldo = c.plugin().with_file_name("mcview.js.mcview-bak");
    assert_eq!(fs::read_to_string(respaldo).unwrap(), PLUGIN_VIEJO);

    // La segunda vez no queda nada atrasado, y lo tocado se sigue nombrando.
    let out = c.correr(&["update"]);
    assert!(out.contains("is up to date"), "{out}");
    assert!(!out.contains("refreshed"), "{out}");
    assert!(out.contains("not touched: "), "{out}");
}

#[test]
fn al_dia_dice_en_texto_lo_que_refresco() {
    let c = caso("texto", true, env!("CARGO_PKG_VERSION"));
    c.correr(&["skill", "--setup", "claude"]);
    c.fechar(&c.copia(".claude"), "0.0.1");
    let out = c.correr(&["update"]);
    let ruta = c.copia(".claude").display().to_string();
    assert!(out.contains("is up to date"), "{out}");
    assert!(out.contains(&format!("refreshed:\n  {ruta}")), "{out}");
}

#[test]
fn una_copia_mas_nueva_no_se_degrada() {
    let c = caso("nueva", true, env!("CARGO_PKG_VERSION"));
    c.correr(&["skill", "--setup", "claude"]);
    c.fechar(&c.copia(".claude"), "999.0.0");
    let v = c.json(&["update", "--json"]);
    assert_eq!(rutas(&v["skills_refreshed"]), Vec::<String>::new());
    assert_eq!(skill(&c.copia(".claude")), "skill de la 999.0.0\n");
}

/// El contenido de un build local no es el publicado: no se reparte solo.
#[test]
fn un_build_local_o_mas_nuevo_que_la_release_no_refresca() {
    for (nombre, propio, ultima) in [
        ("codigo", false, env!("CARGO_PKG_VERSION")),
        ("adelantado", true, "0.0.1"),
    ] {
        let c = caso(nombre, propio, ultima);
        c.correr(&["skill", "--setup", "claude"]);
        c.fechar(&c.copia(".claude"), "0.0.1");
        c.plugin_viejo();
        let v = c.json(&["update", "--json"]);
        assert!(v.get("skills_refreshed").is_none(), "{nombre}: {v}");
        assert_eq!(skill(&c.copia(".claude")), "skill de la 0.0.1\n", "{nombre}");
        assert_eq!(fs::read_to_string(c.plugin()).unwrap(), PLUGIN_VIEJO, "{nombre}");
    }
}

/// Copiar la carpeta de la skill a mano está documentado: si ya es la de
/// este binario no hay nada que decir; si es otra, se nombra y no se toca.
#[test]
fn una_copia_sin_manifiesto_se_nombra_solo_si_difiere() {
    let c = caso("sin-manifiesto", true, env!("CARGO_PKG_VERSION"));
    c.correr(&["skill", "--setup", "claude"]);
    let dest = c.copia(".claude");
    fs::remove_file(dest.join(".mcview-manifest.txt")).unwrap();
    fs::remove_file(dest.join(".mcview-version")).unwrap();
    let v = c.json(&["update", "--json"]);
    assert_eq!(rutas(&v["skills_pending"]), Vec::<String>::new());
    fs::write(dest.join("SKILL.md"), "otra\n").unwrap();
    let v = c.json(&["update", "--json"]);
    assert_eq!(rutas(&v["skills_refreshed"]), Vec::<String>::new());
    assert_eq!(rutas(&v["skills_pending"]).len(), 1, "{v}");
    assert_eq!(skill(&dest), "otra\n");
}
