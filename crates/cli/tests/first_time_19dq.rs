//! T-RUST-19DQ: la primera vez de cero a una respuesta confiable.
//!
//! Candados: el mensaje sin configuración en CLI y MCP nombra el paso que
//! sí crea el archivo que falta (con `--project`/`--config`, `--init` solo
//! escribe `./mcview.toml`: hay que derivar y copiar); el cierre de
//! `--init` trae los pasos siguientes en orden; y los bloques de registro
//! por agente son los mismos en README.md y en `references/instalar.md`.
//!
//! Nota sobre el comando de Claude: `skill_nombres.rs` exige que todo
//! `--flag` nombrado en la skill exista en `mcview --help`, así que el
//! flag ajeno de alcance de usuario no puede escribirse literal en la
//! skill. El README sí lo lleva; aquí se compara el comando quitando ese
//! token y se exige que la skill diga «user scope» en prosa.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn linea_con(texto: &str, marca: &str) -> String {
    texto
        .lines()
        .find(|l| l.contains(marca))
        .unwrap_or_else(|| panic!("sin línea con {marca:?}"))
        .trim()
        .to_owned()
}

fn bloque_tras(texto: &str, marca: &str, n: usize) -> Vec<String> {
    let mut it = texto.lines();
    let mut out = Vec::new();
    for l in it.by_ref() {
        if l.contains(marca) {
            out.push(l.trim().to_owned());
            break;
        }
    }
    assert!(!out.is_empty(), "sin bloque tras {marca:?}");
    for l in it {
        if l.trim().is_empty() {
            continue;
        }
        out.push(l.trim().to_owned());
        if out.len() > n {
            break;
        }
    }
    out
}

#[test]
fn registro_por_agente_igual_en_readme_e_instalar() {
    let readme = fs::read_to_string(repo_root().join("README.md")).expect("README.md");
    let instalar =
        fs::read_to_string(repo_root().join("skills/mcview/references/instalar.md"))
            .expect("references/instalar.md");

    // Claude: el comando (sin el token de alcance ajeno, ver la nota arriba).
    // La línea del comando empieza con él (la prosa también lo nombra).
    let comando_claude = |texto: &str| {
        texto
            .lines()
            .find(|l| l.trim_start().starts_with("claude mcp add"))
            .expect("línea del comando de claude")
            .trim()
            .to_owned()
    };
    let cmd_readme = comando_claude(&readme)
        .replace("--scope user ", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let cmd_instalar = comando_claude(&instalar)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(cmd_readme, cmd_instalar, "comando de claude divergente");
    assert!(
        comando_claude(&readme).contains("--scope user"),
        "el README registra Claude con alcance de usuario"
    );
    assert!(
        instalar.contains("user scope"),
        "instalar.md dice el alcance de usuario en prosa"
    );

    // Claude (.mcp.json), opencode y Codex: bloque idéntico, temperado.
    assert_eq!(
        linea_con(&readme, "\"mcpServers\""),
        linea_con(&instalar, "\"mcpServers\""),
        "bloque .mcp.json divergente"
    );
    assert_eq!(
        linea_con(&readme, "\"mcp\": {\"servers\""),
        linea_con(&instalar, "\"mcp\": {\"servers\""),
        "bloque de opencode divergente"
    );
    assert_eq!(
        bloque_tras(&readme, "[mcp_servers.mcview]", 2),
        bloque_tras(&instalar, "[mcp_servers.mcview]", 2),
        "bloque de codex divergente"
    );
}

// Con `--project`, `--init` no crea la variante: el consejo manda derivar
// y copiar, no promete que `--init` cree `mcview.<proyecto>.toml`.
#[test]
fn falta_variante_de_proyecto_manda_derivar_y_copiar() {
    let dir = fixture("19dq-proyecto");
    let (code, _out, err) = run(&dir, &["--project", "nose"]);
    assert_eq!(code, 1, "sin config sale 1: {err:?}");
    assert!(
        err.starts_with("could not find mcview.nose.toml walking up from "),
        "nombra la variante: {err:?}"
    );
    assert!(
        err.contains("it derives mcview.toml, not mcview.nose.toml"),
        "dice que --init no crea la variante: {err:?}"
    );
    assert!(
        err.contains("copy it to mcview.nose.toml"),
        "manda copiar el derivado a la variante: {err:?}"
    );
    assert!(
        err.contains("drop --project"),
        "ofrece soltar --project: {err:?}"
    );
}

// Con `--config`, `--init` tampoco escribe esa ruta.
#[test]
fn falta_la_ruta_de_config_manda_derivar_y_copiar() {
    let dir = fixture("19dq-config");
    let (code, _out, err) = run(&dir, &["--config", "noexiste.toml"]);
    assert_eq!(code, 1, "sin config sale 1: {err:?}");
    assert!(
        err.starts_with("could not find the config at noexiste.toml."),
        "nombra la ruta pedida: {err:?}"
    );
    assert!(
        err.contains("not noexiste.toml"),
        "dice que --init no escribe esa ruta: {err:?}"
    );
    assert!(
        err.contains("copy it to noexiste.toml"),
        "manda copiar el derivado a esa ruta: {err:?}"
    );
    assert!(
        !err.contains("walking up"),
        "una ruta explícita no se busca caminando: {err:?}"
    );
}

// El MCP dice lo mismo para la variante (y su `next` lo refleja).
#[test]
fn mcp_sin_variante_manda_derivar_y_copiar() {
    let dir = fixture("19dq-mcp-proyecto");
    let p = mcp(
        &dir,
        "mcview_map",
        serde_json::json!({
            "project": "nose",
            "projectPath": dir.to_string_lossy(),
        }),
    );
    let err = p["error"].as_str().unwrap_or("");
    assert!(
        err.contains("No mcview.nose.toml found walking up from "),
        "nombra la variante: {p}"
    );
    assert!(
        err.contains("it derives mcview.toml, not mcview.nose.toml"),
        "dice que --init no crea la variante: {err}"
    );
    assert!(
        err.contains("copy it to mcview.nose.toml"),
        "manda copiar el derivado a la variante: {err}"
    );
    let next = p["next"].as_str().unwrap_or("");
    assert!(
        next.contains("copy mcview.toml to mcview.nose.toml"),
        "el next refleja la copia: {next}"
    );
}

// El cierre de `--init` trae los pasos siguientes en orden: leer el
// archivo y juzgar candidatas, censo (raíces vs archivos,
// DEAD_CANDIDATE), mapa, pregunta de control.
#[test]
fn init_cierra_con_los_pasos_en_orden() {
    let dir = fixture("19dq-init");
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("pyproject.toml"),
        "[project]\nname = \"demo\"\nscripts = {demo = \"app.main:main\"}\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("main.py"),
        "def main():\n    helper()\n\ndef helper():\n    return 1\n",
    )
    .unwrap();
    let (code, out, err) = run(&dir, &["--init"]);
    assert_eq!(code, 0, "--init sale 0: {err:?}\n{out}");
    let orden = [
        "Next, in order",
        "commented candidates",
        "the census",
        "DEAD_CANDIDATE",
        "mcview --map",
        "ask it something whose answer you already know",
        "believe a number",
    ];
    let mut prev = 0usize;
    for paso in orden {
        let i = out
            .find(paso)
            .unwrap_or_else(|| panic!("el cierre no trae {paso:?}:\n{out}"));
        assert!(i >= prev, "{paso:?} fuera de orden:\n{out}");
        prev = i;
    }
}
