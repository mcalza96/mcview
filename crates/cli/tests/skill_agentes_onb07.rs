//! Candados T-ONB-07: `mcview skill` pone, repite y quita la skill por
//! agente (claude, codex, opencode, grok) respetando las variables que
//! mueven su carpeta personal, y `--remove` borra solo los archivos
//! intactos según el manifiesto, nombrando los que deja. Todo contra
//! carpetas temporales: ningún caso toca la carpeta real del usuario.

mod common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Corre el binario con HOME y las variables de cada agente bajo `raiz`.
fn ejecutar(raiz: &Path, cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let home = raiz.join("home");
    let out = Command::new(bin())
        .args(args)
        .current_dir(cwd)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("CLAUDE_CONFIG_DIR", raiz.join("claude-config"))
        .env("CODEX_HOME", raiz.join("codex-home"))
        .env("XDG_CONFIG_HOME", raiz.join("xdg-config"))
        .env("GROK_HOME", raiz.join("grok-home"))
        .env_remove("MCVIEW_RELEASE_BASE")
        .output()
        .expect("mcview corre");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// La carpeta personal que toca con las variables puestas por `ejecutar`,
/// con el separador de la plataforma (en Windows, `join("a/b")` conserva `/`).
fn destino_esperado(raiz: &Path, agente: &str) -> PathBuf {
    let ruta = match agente {
        "claude" => raiz.join("claude-config/skills/mcview"),
        "codex" => raiz.join("home/.agents/skills/mcview"),
        "opencode" => raiz.join("xdg-config/opencode/skills/mcview"),
        "grok" => raiz.join("grok-home/skills/mcview"),
        otro => panic!("agente {otro} no está en este candado"),
    };
    ruta.components().collect()
}

fn json_de(s: &str) -> serde_json::Value {
    serde_json::from_str(s).unwrap_or_else(|_| panic!("no es JSON: {s}"))
}

fn copiar_arbol(origen: &Path, destino: &Path) {
    fn rec(dir: &Path, base: &Path, destino: &Path) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            let rel = p.strip_prefix(base).unwrap();
            if p.is_dir() {
                rec(&p, base, destino);
            } else {
                let salida = destino.join(rel);
                fs::create_dir_all(salida.parent().unwrap()).unwrap();
                fs::copy(&p, &salida).unwrap();
            }
        }
    }
    rec(origen, origen, destino);
}

fn raiz_y_proyecto(nombre: &str) -> (Dir, PathBuf, PathBuf) {
    let guarda = fixture(&format!("skill-onb07-{nombre}"));
    let raiz = guarda.0.clone();
    let home = raiz.join("home");
    let proyecto = raiz.join("proyecto");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&proyecto).unwrap();
    (guarda, raiz, proyecto)
}

#[test]
fn poner_repetir_y_quitar_por_agente_con_sus_variables() {
    let (_guarda, raiz, proyecto) = raiz_y_proyecto("por-agente");
    let home = raiz.join("home");
    // Sin las variables, claude/opencode/grok caerían bajo HOME: con ellas,
    // esas rutas no deben aparecer.
    let por_defecto: Vec<(&str, PathBuf)> = vec![
        ("claude", home.join(".claude/skills/mcview")),
        ("opencode", home.join(".config/opencode/skills/mcview")),
        ("grok", home.join(".grok/skills/mcview")),
        ("codex", raiz.join("codex-home/skills/mcview")),
    ];
    for agente in ["claude", "codex", "opencode", "grok"] {
        let dest = destino_esperado(&raiz, agente);

        let (code, out, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", agente, "--json"]);
        assert_eq!(code, 0, "{agente}: {err}");
        let v = json_de(&out);
        assert_eq!(v["status"], "installed", "{agente}: {v}");
        assert_eq!(v["dest"], dest.display().to_string(), "{agente}: {v}");
        assert!(dest.join("SKILL.md").is_file(), "{agente} instaló");
        assert!(dest.join(".mcview-manifest.txt").is_file(), "{agente}");
        assert!(
            !por_defecto
                .iter()
                .find(|(a, _)| *a == agente)
                .unwrap()
                .1
                .exists(),
            "{agente}: respetó su variable, no la ruta por defecto"
        );

        // Repetir sobre una copia intacta no exige --force.
        let (code, _out, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", agente]);
        assert_eq!(code, 0, "{agente} repetido: {err}");

        // Quitar una copia intacta borra todo, manifiesto incluido.
        let (code, out, err) =
            ejecutar(&raiz, &proyecto, &["skill", "--remove", agente, "--json"]);
        assert_eq!(code, 0, "{agente} quitar: {err}");
        let v = json_de(&out);
        assert_eq!(v["status"], "removed", "{agente}: {v}");
        assert_eq!(v["kept"], serde_json::json!([]), "{agente}: {v}");
        let skill = dest.join("SKILL.md").display().to_string();
        assert!(
            v["removed"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r.as_str().unwrap() == skill),
            "{agente}: removed nombra SKILL.md: {v}"
        );
        assert!(!dest.exists(), "{agente}: la carpeta se borró");

        // Quitar dos veces: la segunda dice que no hay copia.
        let (code, out, _) =
            ejecutar(&raiz, &proyecto, &["skill", "--remove", agente, "--json"]);
        assert_eq!(code, 1, "{agente} quitar dos veces");
        assert_eq!(json_de(&out)["status"], "not-found", "{agente}");
    }
}

#[test]
fn quitar_deja_lo_tocado_y_lo_sin_manifiesto_nombrados() {
    let (_guarda, raiz, proyecto) = raiz_y_proyecto("residuos");
    let dest = destino_esperado(&raiz, "claude");
    let (code, _, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", "claude"]);
    assert_eq!(code, 0, "{err}");
    let md = dest.join("SKILL.md");
    let mut c = fs::read_to_string(&md).unwrap();
    c.push_str("\nnota a mano\n");
    fs::write(&md, &c).unwrap();
    write(&dest, "references/nota.md", "nota propia\n");

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["skill", "--remove", "claude", "--json"]);
    assert_eq!(code, 1, "{err}");
    let v = json_de(&out);
    assert_eq!(v["status"], "partial", "{v}");
    let kept: Vec<&str> = v["kept"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap())
        .collect();
    assert!(
        kept.iter().any(|k| k.contains("SKILL.md") && k.contains("modified by hand")),
        "{v}"
    );
    assert!(
        kept.iter()
            .any(|k| k.contains("nota.md") && k.contains("not in the mcview manifest")),
        "{v}"
    );
    assert!(fs::read_to_string(&md).unwrap().contains("nota a mano"));
    assert!(dest.join("references/nota.md").is_file());
    assert!(!dest.join("references/card.md").exists(), "lo intacto se borró");
    assert!(dest.join(".mcview-manifest.txt").is_file(), "con restos queda");

    // Sin manifiesto no hay prueba de intacto: no se borra nada.
    let dest = destino_esperado(&raiz, "opencode");
    let (code, _, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", "opencode"]);
    assert_eq!(code, 0, "{err}");
    fs::remove_file(dest.join(".mcview-manifest.txt")).unwrap();
    let (code, out, _) =
        ejecutar(&raiz, &proyecto, &["skill", "--remove", "opencode", "--json"]);
    assert_eq!(code, 1);
    let v = json_de(&out);
    assert_eq!(v["status"], "partial", "{v}");
    assert_eq!(v["removed"], serde_json::json!([]), "{v}");
    assert!(
        v["kept"]
            .as_array()
            .unwrap()
            .iter()
            .all(|k| k.as_str().unwrap().contains("no mcview manifest")),
        "{v}"
    );
    assert!(dest.join("SKILL.md").is_file());
    assert!(dest.join(".mcview-version").is_file());
}

#[test]
fn quitar_codex_tambien_quita_la_copia_de_la_ruta_vieja() {
    let (_guarda, raiz, proyecto) = raiz_y_proyecto("legado");
    let (code, _, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", "codex"]);
    assert_eq!(code, 0, "{err}");
    let vigente = destino_esperado(&raiz, "codex");
    // Una copia instalada por una versión anterior, en $CODEX_HOME/skills:
    // Codex todavía la lee, así que quitar codex tiene que quitarla también.
    let legada = raiz.join("codex-home/skills/mcview");
    copiar_arbol(&vigente, &legada);
    assert!(legada.join("SKILL.md").is_file());

    let (code, out, err) = ejecutar(&raiz, &proyecto, &["skill", "--remove", "codex", "--json"]);
    assert_eq!(code, 0, "{err}");
    let v = json_de(&out);
    assert_eq!(v["status"], "removed", "{v}");
    assert!(!vigente.exists(), "la vigente se quitó");
    assert!(!legada.exists(), "la vieja también: {v}");
}

#[test]
fn proyecto_usa_su_carpeta_y_la_ayuda_nombra_grok_y_quitar() {
    let (_guarda, raiz, proyecto) = raiz_y_proyecto("proyecto");
    let (code, _, err) =
        ejecutar(&raiz, &proyecto, &["skill", "--setup", "grok", "--project"]);
    assert_eq!(code, 0, "{err}");
    let dest = proyecto.join(".grok/skills/mcview");
    assert!(dest.join("SKILL.md").is_file(), "proyecto bajo .grok/skills");
    let (code, out, err) =
        ejecutar(&raiz, &proyecto, &["skill", "--remove", "grok", "--project"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("removed"), "{out}");
    assert!(!dest.exists());

    // La ruta de proyecto de codex no se mueve: sigue bajo .codex/skills.
    let (code, _, err) =
        ejecutar(&raiz, &proyecto, &["skill", "--setup", "codex", "--project"]);
    assert_eq!(code, 0, "{err}");
    assert!(proyecto
        .join(".codex/skills/mcview/SKILL.md")
        .is_file());

    let (code, out, _) = ejecutar(&raiz, &proyecto, &["skill", "--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("--remove"), "{out}");
    assert!(out.contains("grok"), "{out}");
    assert!(out.contains("CLAUDE_CONFIG_DIR"), "{out}");
    assert!(out.contains("CODEX_HOME"), "{out}");
    assert!(out.contains("XDG_CONFIG_HOME"), "{out}");

    let (code, _out, err) = ejecutar(&raiz, &proyecto, &["skill", "--setup", "inexistente"]);
    assert_eq!(code, 2, "{err}");
    assert!(
        err.contains("valid agents: claude, codex, opencode, grok"),
        "{err}"
    );
}
