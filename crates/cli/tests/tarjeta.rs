//! Candado T-RUST-19DE: la tarjeta de 5 líneas «pregunta → comando» tiene UNA
//! fuente (la skill, `references/card.md`) y los tres textos que la muestran al
//! agente la llevan idéntica: la guía del hook de SessionStart, las
//! instrucciones MCP y la sección de skill que genera `--init` (resumen y
//! comentario del mcview.toml). Sin copias a mano: los textos se comparan
//! contra esa única fuente y ningún archivo versionado guarda otra.

mod common;
use common::*;

use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// La única copia versionada de la tarjeta: la sección de la skill.
const CARD: &str = include_str!("../../../skills/mcview/references/card.md");

fn veces(texto: &str, aguja: &str) -> usize {
    texto.matches(aguja).count()
}

/// Un proyecto mínimo con config e índice para que `hook` llegue a la guía.
fn proyecto(nombre: &str) -> PathBuf {
    let d = temp_base().join(format!("mcview-tarjeta-{nombre}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join(".mcview/cache")).unwrap();
    fs::create_dir_all(d.join(".mcview/hooks")).unwrap();
    // El sello reciente evita que el hook lance un `--reindex` de fondo.
    let ahora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    fs::write(d.join(".mcview/hooks/refresh.stamp"), ahora.to_string()).unwrap();
    fs::write(
        d.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n",
    )
    .unwrap();
    d
}

fn correr_hook(dir: &Path, evento: &str) -> String {
    let ev = serde_json::json!({
        "hook_event_name": evento,
        "session_id": "s1",
        "source": "startup",
        "cwd": dir.to_str().unwrap(),
    })
    .to_string();
    let mut child = Command::new(bin())
        .arg("hook")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("mcview hook runs");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(ev.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "hook sale 0");
    let texto = String::from_utf8(out.stdout).unwrap();
    let v: Value = serde_json::from_str(&texto).expect("el hook responde JSON");
    v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn instrucciones_mcp(dir: &Path) -> String {
    let mut child = Command::new(bin())
        .arg("--mcp")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("mcview --mcp runs");
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let pedido =
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}});
    writeln!(stdin, "{pedido}").unwrap();
    stdin.flush().unwrap();
    let mut linea = String::new();
    BufReader::new(stdout).read_line(&mut linea).unwrap();
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    let v: Value = serde_json::from_str(&linea).expect("initialize responde JSON");
    v["result"]["instructions"]
        .as_str()
        .expect("initialize trae instructions")
        .to_owned()
}

#[test]
fn la_guia_del_hook_de_session_start_lleva_la_tarjeta() {
    let d = proyecto("hook");
    let texto = correr_hook(&d, "SessionStart");
    assert_eq!(veces(&texto, CARD), 1, "{texto}");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn las_instrucciones_mcp_llevan_la_tarjeta_sin_copia_en_el_txt() {
    let d = proyecto("mcp");
    let texto = instrucciones_mcp(&d);
    assert_eq!(veces(&texto, CARD), 1, "{texto}");
    // El archivo versionado trae el marcador, no la tarjeta: la inserta mcp.rs.
    let crudo = include_str!("../src/mcp_instructions.txt");
    assert_eq!(
        veces(crudo, CARD),
        0,
        "mcp_instructions.txt no guarda la tarjeta"
    );
    assert!(
        crudo.contains("{{card}}"),
        "mcp_instructions.txt inserta la tarjeta en {{{{card}}}}"
    );
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn init_imprime_la_tarjeta() {
    let d = proyecto("init");
    // `--init` no pisa una config existente sin `--force`; aquí parte limpio.
    fs::remove_file(d.join("mcview.toml")).unwrap();
    fs::write(
        d.join("a.py"),
        "def main():\n    pass\n\nif __name__ == \"__main__\":\n    main()\n",
    )
    .unwrap();
    let (code, out, err) = run(&d, &["--init"]);
    assert_eq!(code, 0, "--init sale 0: {err}");
    assert_eq!(veces(&out, CARD), 1, "{out}");
    // La sección de skill del mcview.toml generado lleva la misma tarjeta,
    // comentada línea por línea para que el toml siga siendo toml.
    let toml = fs::read_to_string(d.join("mcview.toml")).unwrap();
    for linea in CARD.lines() {
        assert!(
            toml.contains(&format!("# {linea}")),
            "la sección de skill del toml pierde: {linea}"
        );
    }
    let _ = fs::remove_dir_all(&d);
}

/// Los cinco comandos de la tarjeta tal como se copian: el texto entre
/// backticks de cada línea.
fn comandos_de_la_tarjeta() -> Vec<String> {
    CARD.lines()
        .map(|linea| {
            let abre = linea
                .find('`')
                .unwrap_or_else(|| panic!("la línea no trae comando: {linea}"));
            let resto = &linea[abre + 1..];
            let cierra = resto
                .find('`')
                .unwrap_or_else(|| panic!("el comando no cierra: {linea}"));
            resto[..cierra].to_owned()
        })
        .collect()
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=dev",
            "-c",
            "user.email=dev@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// El proyecto donde se corren los comandos: un símbolo con un llamador, un
/// archivo que existe y git con un commit en `main` (lo pide `--diff main`).
fn proyecto_comandos() -> PathBuf {
    let d = temp_base().join(format!("mcview-tarjeta-comandos-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(d.join("app")).unwrap();
    fs::write(
        d.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::write(
        d.join("app/core.py"),
        "def shared():\n    return 1\n\ndef caller():\n    return shared()\n",
    )
    .unwrap();
    git(&d, &["init", "-q"]);
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "base"]);
    git(&d, &["branch", "-M", "main"]);
    d
}

#[test]
fn los_cinco_comandos_de_la_tarjeta_salen_con_codigo_cero() {
    let d = proyecto_comandos();
    let comandos = comandos_de_la_tarjeta();
    assert_eq!(comandos.len(), 5, "{comandos:?}");
    let mut fallas = Vec::new();
    for comando in &comandos {
        let argv: Vec<&str> = comando.split_whitespace().collect();
        // Se corre con el binario del test: si la tarjeta ya lo nombra, no se
        // pasa dos veces.
        let argv = argv.strip_prefix(&["mcview"]).unwrap_or(&argv);
        let argv: Vec<String> = argv
            .iter()
            .map(|a| match *a {
                "X" => "shared".to_owned(),
                "FILE" => "app/core.py".to_owned(),
                otro => otro.to_owned(),
            })
            .collect();
        let refs: Vec<&str> = argv.iter().map(String::as_str).collect();
        let (code, out, err) = run(&d, &refs);
        if code != 0 {
            fallas.push(format!("`{comando}` → {code}\n{out}{err}"));
        }
    }
    assert!(
        fallas.is_empty(),
        "comandos que no salen 0:\n{}",
        fallas.join("\n")
    );
    assert!(
        comandos.iter().all(|c| c.starts_with("mcview ")),
        "los comandos se copian con el binario delante: {comandos:?}"
    );
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn la_tarjeta_es_de_cinco_lineas_y_tiene_una_sola_fuente_versionada() {
    let lineas: Vec<&str> = CARD.lines().collect();
    assert_eq!(lineas.len(), 5, "{CARD}");
    assert!(lineas.iter().all(|l| l.starts_with("- ")), "{CARD}");

    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut copias = Vec::new();
    recorrer(&raiz, &raiz, lineas[0], &mut copias);
    assert_eq!(
        copias,
        vec!["skills/mcview/references/card.md".to_owned()],
        "una fuente, sin copias a mano"
    );
}

/// Archivos versionados (texto) bajo `dir` que contienen `aguja`, relativos a
/// `raiz`; los directorios generados se saltan.
fn recorrer(raiz: &Path, dir: &Path, aguja: &str, hallazgos: &mut Vec<String>) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for e in entradas.flatten() {
        let p = e.path();
        let nombre = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if matches!(
                nombre.as_str(),
                "target"
                    | ".git"
                    | ".mcview"
                    | ".codegraph"
                    | ".gate"
                    | "vendor"
                    | ".agent-relay"
                    | ".opencode"
            ) {
                continue;
            }
            recorrer(raiz, &p, aguja, hallazgos);
        } else if let Some(ext) = p.extension().and_then(|x| x.to_str()) {
            if matches!(
                ext,
                "rs" | "md" | "txt" | "toml" | "json" | "js" | "ts" | "py"
            ) {
                if let Ok(texto) = fs::read_to_string(&p) {
                    if texto.contains(aguja) {
                        hallazgos.push(
                            p.strip_prefix(raiz)
                                .unwrap()
                                .to_string_lossy()
                                .replace('\\', "/"),
                        );
                    }
                }
            }
        }
    }
    hallazgos.sort();
}
