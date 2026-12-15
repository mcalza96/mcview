//! Candado T-RUST-19AJ: la skill `skills/mcview/` solo nombra comandos,
//! flags y herramientas que existen de verdad en el binario `mcview`
//! (paquete `mcview-cli`) y en su MCP (`mcview --mcp`).
//!
//! La verificación es general: extrae los `--flags` y las `mcview_*`
//! nombradas en `SKILL.md` + `references/*.md` y las compara contra el
//! `mcview --help` real y el `tools/list` real. Nada de listas a mano de
//! comandos conocidos: la base de comparación se mide, no se escribe.
//!
//! Candados:
//! (a) skill con un flag inventado ⇒ el gate falla;
//! (b) skill con una herramienta MCP inventada ⇒ el gate falla;
//! (c) la skill entregada con nombres reales ⇒ el gate pasa;
//! (d) dos corridas dan la misma salida byte a byte.
//! (e) el README nombra la skill y su conteo MCP coincide con tools/list.

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Raíz de la skill entregada, relativa al crate (`crates/cli`).
fn raiz_skill() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../skills/mcview")
}

/// Texto completo de la skill: `SKILL.md` + `references/*.md`, ordenado.
fn leer_skill(dir: &Path) -> String {
    let mut textos = Vec::new();
    textos.push(
        fs::read_to_string(dir.join("SKILL.md"))
            .unwrap_or_else(|_| panic!("falta SKILL.md en {}", dir.display())),
    );
    let refs = dir.join("references");
    let mut archivos: Vec<PathBuf> = fs::read_dir(&refs)
        .unwrap_or_else(|_| panic!("falta references/ en {}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "md").unwrap_or(false))
        .collect();
    archivos.sort();
    assert!(!archivos.is_empty(), "references/ sin .md en {}", dir.display());
    for a in &archivos {
        textos.push(fs::read_to_string(a).expect("se lee el .md"));
    }
    textos.join("\n")
}

fn es_flag_char(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'
}

/// Todo `--[a-z][a-z0-9-]*` nombrado en el texto (extracción general:
/// vale para cualquier flag, conocido o inventado).
fn extraer_flags(texto: &str) -> BTreeSet<String> {
    let cs: Vec<char> = texto.chars().collect();
    let mut set = BTreeSet::new();
    let mut i = 0;
    while i + 2 < cs.len() {
        if cs[i] == '-' && cs[i + 1] == '-' && cs[i + 2].is_ascii_lowercase() {
            let mut j = i + 2;
            while j < cs.len() && es_flag_char(cs[j]) {
                j += 1;
            }
            set.insert(cs[i + 2..j].iter().collect());
            i = j;
        } else {
            i += 1;
        }
    }
    set
}

/// Toda `mcview_[a-z][a-z0-9_]*` nombrada en el texto (vale para cualquier
/// herramienta, conocida o inventada; `mcview.toml` o `mcview-cli` no
/// matchean porque piden guion bajo justo tras `mcview`).
fn extraer_herramientas(texto: &str) -> BTreeSet<String> {
    let marca = "mcview_";
    let cs: Vec<char> = texto.chars().collect();
    let mut set = BTreeSet::new();
    let mut i = 0;
    while i + marca.len() < cs.len() {
        if cs[i..].starts_with(&marca.chars().collect::<Vec<char>>()[..])
            && cs[i + marca.len()].is_ascii_lowercase()
        {
            let mut j = i + marca.len();
            while j < cs.len() && (cs[j].is_ascii_lowercase() || cs[j].is_ascii_digit() || cs[j] == '_')
            {
                j += 1;
            }
            set.insert(cs[i..j].iter().collect());
            i = j;
        } else {
            i += 1;
        }
    }
    set
}

/// Flags reales: los que trae la salida del `--help` real del binario.
fn flags_reales() -> BTreeSet<String> {
    static FLAGS: OnceLock<BTreeSet<String>> = OnceLock::new();
    FLAGS
        .get_or_init(|| {
            let bin = PathBuf::from(env!("CARGO_BIN_EXE_mcview"));
            let out = Command::new(&bin)
                .arg("--help")
                .output()
                .expect("mcview --help corre");
            assert!(out.status.success(), "mcview --help sale 0");
            extraer_flags(&String::from_utf8_lossy(&out.stdout))
        })
        .clone()
}

/// Herramientas reales: las que trae el `tools/list` real del MCP por stdio.
fn herramientas_reales() -> BTreeSet<String> {
    static NOMBRES: OnceLock<BTreeSet<String>> = OnceLock::new();
    NOMBRES
        .get_or_init(|| {
            let bin = PathBuf::from(env!("CARGO_BIN_EXE_mcview"));
            let cuna = std::env::temp_dir()
                .join(format!("mcview-skill19aj-mcp-{}", std::process::id()));
            let _ = fs::remove_dir_all(&cuna);
            fs::create_dir_all(&cuna).expect("cuna temporal");
            let mut hijo = Command::new(&bin)
                .arg("--mcp")
                .current_dir(&cuna)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("mcview --mcp arranca");
            let mut entrada = hijo.stdin.take().expect("stdin con pipe");
            let salida = hijo.stdout.take().expect("stdout con pipe");
            let mut lector = BufReader::new(salida);
            writeln!(entrada, "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}}")
                .expect("se pide tools/list");
            entrada.flush().expect("flush al servidor");
            let mut linea = String::new();
            lector.read_line(&mut linea).expect("se lee tools/list");
            let _ = hijo.kill();
            let _ = hijo.wait();
            let _ = fs::remove_dir_all(&cuna);
            let json: serde_json::Value =
                serde_json::from_str(&linea).expect("el MCP habla JSON por líneas");
            json["result"]["tools"]
                .as_array()
                .expect("tools es un arreglo")
                .iter()
                .map(|t| {
                    t["name"]
                        .as_str()
                        .expect("toda herramienta trae nombre")
                        .to_owned()
                })
                .collect()
        })
        .clone()
}

/// Nombres de la skill sin respaldo en el CLI/MCP reales, ordenados.
/// Vacío = el gate pasa; no vacío = el gate falla.
fn verificar(texto: &str, flags: &BTreeSet<String>, herramientas: &BTreeSet<String>) -> Vec<String> {
    let mut errores = Vec::new();
    for f in extraer_flags(texto) {
        if !flags.contains(&f) {
            errores.push(format!("flag sin respaldo en `mcview --help`: --{f}"));
        }
    }
    for t in extraer_herramientas(texto) {
        if !herramientas.contains(&t) {
            errores.push(format!("herramienta sin respaldo en `tools/list`: {t}"));
        }
    }
    errores.sort();
    errores
}

/// El gate falla si y solo si hay nombres sin respaldo.
fn falla_gate(errores: &[String]) -> bool {
    !errores.is_empty()
}

/// Salida determinista del chequeo sobre un directorio de skill.
fn informe(dir: &Path) -> String {
    let texto = leer_skill(dir);
    let flags = flags_reales();
    let herramientas = herramientas_reales();
    let errores = verificar(&texto, &flags, &herramientas);
    let mut s = String::new();
    s.push_str("mcview-skill-check 19AJ\n");
    s.push_str(&format!("flags en skill: {}\n", extraer_flags(&texto).len()));
    s.push_str(&format!(
        "herramientas en skill: {}\n",
        extraer_herramientas(&texto).len()
    ));
    s.push_str(&format!("errores: {}\n", errores.len()));
    for e in &errores {
        s.push_str(e);
        s.push('\n');
    }
    s
}

// (c) la skill entregada con nombres reales ⇒ el gate pasa.
#[test]
fn skill_entregada_pasa_con_nombres_reales() {
    let dir = raiz_skill();
    let texto = leer_skill(&dir);
    // La prueba no es vacua: la extracción sí ve contenido real.
    assert!(extraer_flags(&texto).contains("orient"), "la skill nombra --orient");
    assert!(
        extraer_herramientas(&texto).contains("mcview_orient"),
        "la skill nombra mcview_orient"
    );
    let errores = verificar(&texto, &flags_reales(), &herramientas_reales());
    assert!(
        !falla_gate(&errores),
        "nombres sin respaldo en skills/mcview/: {errores:?}"
    );
}

// (a) skill con un flag inventado ⇒ el gate falla.
#[test]
fn skill_con_flag_inventado_falla() {
    let texto = format!(
        "{}\n--flag-inventado-xyz\n",
        leer_skill(&raiz_skill())
    );
    let errores = verificar(&texto, &flags_reales(), &herramientas_reales());
    assert!(falla_gate(&errores), "un flag inventado tiene que fallar el gate");
    assert!(
        errores.iter().any(|e| e.contains("--flag-inventado-xyz")),
        "el error nombra el flag inventado: {errores:?}"
    );
}

// (b) skill con una herramienta MCP inventada ⇒ el gate falla.
#[test]
fn skill_con_herramienta_inventada_falla() {
    let texto = format!(
        "{}\nmcview_herramienta_inventada_xyz\n",
        leer_skill(&raiz_skill())
    );
    let errores = verificar(&texto, &flags_reales(), &herramientas_reales());
    assert!(
        falla_gate(&errores),
        "una herramienta inventada tiene que fallar el gate"
    );
    assert!(
        errores.iter().any(|e| e.contains("mcview_herramienta_inventada_xyz")),
        "el error nombra la herramienta inventada: {errores:?}"
    );
}

// (d) dos corridas dan la misma salida byte a byte.
#[test]
fn chequeo_determinista_byte_a_byte() {
    let dir = raiz_skill();
    let a = informe(&dir);
    let b = informe(&dir);
    assert_eq!(a.as_bytes(), b.as_bytes(), "el informe es byte a byte igual");
    assert!(a.contains("errores: 0"), "y además pasa: {a}");
}

// (e) el README nombra la skill y su conteo MCP coincide con tools/list:
// si el conteo real deriva, el README miente y el gate falla.
#[test]
fn readme_nombra_skill_y_conteo_mcp() {
    let readme = fs::read_to_string(raiz_skill().join("../../README.md"))
        .expect("el README existe en la raíz");
    assert!(
        readme.contains("skills/mcview"),
        "el README nombra la skill entregada"
    );
    let marca = "MCP (";
    let mut conteo_readme: Option<usize> = None;
    let mut resto = readme.as_str();
    while let Some(i) = resto.find(marca) {
        let tras = &resto[i + marca.len()..];
        let digitos: String = tras.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digitos.is_empty() && tras[digitos.len()..].starts_with(" tools)") {
            conteo_readme = Some(digitos.parse().expect("conteo numérico"));
            break;
        }
        resto = tras;
    }
    let conteo = conteo_readme.expect("el README declara `MCP (N tools)`");
    assert_eq!(
        conteo,
        herramientas_reales().len(),
        "el conteo MCP del README sigue al tools/list real"
    );
}

/// Raíz del repo (el crate vive en `crates/cli`).
fn raiz_repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Skills mencionadas en un texto: `mcview` o `mcview-algo` entre acentos
/// graves, más rutas `skills/<nombre>`. `mcview --init`, `mcview --modules`
/// o `mcview.toml` no son skills: llevan espacios o puntos.
fn skills_mencionadas(texto: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    let mut resto = texto;
    while let Some(i) = resto.find('`') {
        let tras = &resto[i + 1..];
        match tras.find('`') {
            Some(j) => {
                let dentro = &tras[..j];
                let es_skill = dentro == "mcview"
                    || (dentro.starts_with("mcview-")
                        && !dentro["mcview-".len()..].is_empty()
                        && dentro["mcview-".len()..]
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
                if es_skill {
                    set.insert(dentro.to_string());
                }
                resto = &tras[j + 1..];
            }
            None => break,
        }
    }
    let marca = "skills/";
    let mut r = texto;
    while let Some(i) = r.find(marca) {
        let tras = &r[i + marca.len()..];
        let nombre: String = tras
            .chars()
            .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
            .collect();
        if !nombre.is_empty() {
            set.insert(nombre);
        }
        r = tras;
    }
    set
}

/// Skills mencionadas sin directorio propio en `skills/`, ordenadas.
fn skills_inexistentes(texto: &str) -> Vec<String> {
    let raiz = raiz_repo().join("skills");
    skills_mencionadas(texto)
        .into_iter()
        .filter(|n| !raiz.join(n).is_dir())
        .collect()
}

/// Lo que genera `--init`: el `mcview.toml` recién escrito en un dir vacío.
fn texto_init_generado() -> String {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_mcview"));
    let cuna = std::env::temp_dir().join(format!("mcview-skill19aj-init-{}", std::process::id()));
    let _ = fs::remove_dir_all(&cuna);
    fs::create_dir_all(&cuna).expect("cuna temporal");
    let salida = Command::new(&bin)
        .arg("--init")
        .current_dir(&cuna)
        .output()
        .expect("mcview --init corre");
    assert!(
        salida.status.success(),
        "mcview --init sale 0 en un dir vacío"
    );
    let texto =
        fs::read_to_string(cuna.join("mcview.toml")).expect("mcview --init escribe mcview.toml");
    let _ = fs::remove_dir_all(&cuna);
    texto
}

// (f) M-698: lo que genera `--init` solo nombra skills que existen. Si el
// `mcview.toml` generado remite a una skill borrada, el gate falla.
#[test]
fn init_generado_solo_nombra_skills_existentes() {
    let texto = texto_init_generado();
    // La prueba no es vacua: la extracción sí ve la skill en lo generado.
    assert!(
        skills_mencionadas(&texto).contains("mcview"),
        "lo generado por --init menciona la skill mcview"
    );
    assert_eq!(
        skills_inexistentes(&texto),
        Vec::<String>::new(),
        "el mcview.toml de --init nombra una skill que no existe"
    );
}

// (g) candado del candado: una skill inventada en ese mismo texto sí se detecta.
#[test]
fn detector_de_skills_ve_una_inventada() {
    let falsas =
        skills_inexistentes("See the `mcview-skill-que-no-existe-xyz` skill (skills/mcview-falta).");
    assert_eq!(
        falsas,
        vec![
            "mcview-falta".to_string(),
            "mcview-skill-que-no-existe-xyz".to_string()
        ],
        "toda skill sin directorio se reporta"
    );
}
