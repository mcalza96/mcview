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
//!
//! T-ONB-06 extiende la comprobación a toda la documentación entregada
//! (README, `docs/*.md`, `skills/mcview/**`), reutilizando la extracción
//! de arriba: cada invocación `mcview …` en bloques de código o en texto
//! (código entre acentos graves) se valida contra el binario compilado
//! (subcomando y opciones de ese subcomando, medidos de su `--help`).
//! (h) un subcomando o una opción inventados en la documentación ⇒ falla;
//! (i) la documentación entregada ⇒ pasa, sin casos en vacío;
//! (j) lo que el CHANGELOG trae en `[Unreleased]` y la documentación de
//! instalación cita sin la marca `(since X.Y.Z)` ⇒ falla.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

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

/// Lo que genera `--init`: el `mcview.toml` recién escrito en un dir con un
/// archivo Python (sin código no escribe nada, T-ONB-03).
fn texto_init_generado() -> String {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_mcview"));
    let cuna = std::env::temp_dir().join(format!("mcview-skill19aj-init-{}", std::process::id()));
    let _ = fs::remove_dir_all(&cuna);
    fs::create_dir_all(&cuna).expect("cuna temporal");
    fs::write(cuna.join("app.py"), "def main():\n    return 1\n").expect("código de la cuna");
    let salida = Command::new(&bin)
        .arg("--init")
        .current_dir(&cuna)
        .output()
        .expect("mcview --init corre");
    assert!(
        salida.status.success(),
        "mcview --init sale 0 en un dir con código"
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

// ── T-ONB-06: la documentación solo cita comandos que existen ──────────
//
// La misma extracción de flags de arriba, ahora por invocación: se mide
// el `--help` de cada subcomando del binario y se contrasta cada
// `mcview …` citado en README, `docs/*.md` y `skills/mcview/**`.

/// Una invocación `mcview …`: subcomando ("" = el comando principal),
/// opciones largas y opciones cortas que la siguen en la misma frase.
#[derive(Debug, Clone, PartialEq)]
struct Invocacion {
    subcomando: String,
    flags: Vec<String>,
    cortas: Vec<String>,
}

fn es_palabra_cmd(tok: &str) -> bool {
    let mut cs = tok.chars();
    match cs.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return false,
    }
    cs.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn es_corta(tok: &str) -> bool {
    let cs: Vec<char> = tok.chars().collect();
    cs.len() >= 2 && cs[0] == '-' && cs[1] != '-' && cs[1].is_ascii_alphabetic()
}

/// Tokens de una invocación hasta el fin de la frase (`` ` ``, `;`, `|`,
/// `)`, `,`, `#` de comentario o `:`), con el carácter de fin. Comillas,
/// `<>`, `[]`, `{}` y la barra de escape de las tablas separan tokens sin
/// cortar la invocación: basta un `--flag` a un lado u otro.
fn tokens_invocacion(resto: &str) -> (Vec<String>, Option<char>) {
    let cs: Vec<char> = resto.chars().collect();
    let es_fin = |c: char| matches!(c, '`' | ';' | '|' | ')' | ',' | '#' | ':');
    let es_sep = |c: char| {
        matches!(
            c,
            ' ' | '\t' | '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}'
        )
    };
    let mut toks = Vec::new();
    let mut fin = None;
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if es_fin(c) {
            fin = Some(c);
            break;
        }
        if es_sep(c) {
            i += 1;
            continue;
        }
        if c == '\\' {
            // `\|` de las tablas o una ruta Windows: la barra separa, no corta.
            i += if i + 1 < cs.len() && cs[i + 1] == '|' {
                2
            } else {
                1
            };
            continue;
        }
        let mut tok = String::new();
        while i < cs.len() && !es_fin(cs[i]) && !es_sep(cs[i]) && cs[i] != '\\' {
            tok.push(cs[i]);
            i += 1;
        }
        let limpia = tok.trim_end_matches('.').to_string();
        if !limpia.is_empty() && limpia != "-" {
            toks.push(limpia);
        }
    }
    (toks, fin)
}

fn analizar_tokens(toks: &[String]) -> (String, Vec<String>, Vec<String>) {
    let mut subcomando = String::new();
    let mut desde = 0;
    if let Some(p) = toks.first() {
        if es_palabra_cmd(p) {
            subcomando = p.clone();
            desde = 1;
        }
    }
    let mut flags = Vec::new();
    let mut cortas = Vec::new();
    for t in &toks[desde..] {
        if let Some(nombre) = t.strip_prefix("--") {
            let nombre = nombre.split('=').next().unwrap_or("");
            if !nombre.is_empty() {
                flags.push(nombre.to_string());
            }
        } else if es_corta(t) {
            cortas.push(t.split('=').next().unwrap_or(t).to_string());
        }
    }
    (subcomando, flags, cortas)
}

/// Invocaciones `mcview …` de una línea lógica. Cuenta como invocación lo
/// que está entre acentos graves (el texto cita los comandos así), lo que
/// está en un bloque de shell, y en el resto de la prosa lo que tiene
/// forma de comando (`mcview --flag …`, `mcview <sub> --flag`, o el
/// subcomando solo al fin de la frase): `mcview` como sustantivo
/// («mcview computes, from …», un título «mcview evidence») no es un
/// comando y no se juzga.
fn invocaciones_en_linea(
    linea: &str,
    en_bloque: bool,
    bloque_shell: bool,
    inline_arrastre: &mut bool,
    out: &mut Vec<Invocacion>,
) {
    let posiciones: Vec<usize> = linea.match_indices("mcview").map(|(i, _)| i).collect();
    for idx in posiciones {
        let prev = linea[..idx].chars().last();
        if prev.map(|c| c.is_alphanumeric() || c == '_' || c == '-').unwrap_or(false) {
            continue;
        }
        let prev2 = if idx >= 2 {
            linea[..idx].chars().rev().nth(1)
        } else {
            None
        };
        let tras = &linea[idx + "mcview".len()..];
        let despues = tras.chars().next();
        // `mcview_x` es una herramienta MCP (la juzga `verificar` arriba);
        // `mcview-…`, `mcview/…` y `mcview.…` son nombres y rutas, salvo el
        // ejecutable Windows `mcview.exe`, que sí se invoca.
        let mut ini = idx + "mcview".len();
        match despues {
            Some(c) if c.is_alphanumeric() || c == '_' || c == '-' || c == '/' => continue,
            Some('.') => {
                if tras.to_lowercase().starts_with(".exe") {
                    ini += ".exe".len();
                } else {
                    continue;
                }
            }
            _ => {}
        }
        let locales = linea[..idx].matches('`').count() % 2 == 1;
        let en_linea = if en_bloque {
            locales
        } else {
            *inline_arrastre ^ locales
        };
        let ruta_con_directorio =
            matches!(prev, Some('/') | Some('\\')) && prev2.map(|c| c.is_alphanumeric()).unwrap_or(false);
        let (toks, fin) = tokens_invocacion(&linea[ini..]);
        let (subcomando, flags, cortas) = analizar_tokens(&toks);
        let es_flag_de = |t: &str| t.starts_with("--") || es_corta(t);
        let primero_flag = toks.first().map(|t| es_flag_de(t)).unwrap_or(false);
        let segundo_flag = toks.get(1).map(|t| es_flag_de(t)).unwrap_or(false);
        // En prosa, un `;` o un `)` tras la palabra es una cláusula
        // («mcview detects; it does not interpret»), no un comando: el
        // fin de frase cuenta solo al final de la línea o ante un `#`.
        // En código entre acentos graves o en bloque de shell estas
        // formas ya quedaron cubiertas por el contexto, más arriba.
        let fin_de_comando = matches!(fin, None | Some('`') | Some('#'));
        let mut comando = en_linea
            || (bloque_shell && !ruta_con_directorio)
            || primero_flag
            || toks.is_empty()
            || (!subcomando.is_empty() && (segundo_flag || (toks.len() == 1 && fin_de_comando)));
        let es_titulo = !bloque_shell && linea.trim_start().starts_with('#');
        if es_titulo && !en_linea && !primero_flag {
            comando = false;
        }
        if comando {
            out.push(Invocacion {
                subcomando,
                flags,
                cortas,
            });
        }
    }
    if !en_bloque && linea.matches('`').count() % 2 == 1 {
        *inline_arrastre = !*inline_arrastre;
    }
}

/// Todas las invocaciones `mcview …` del texto, siguiendo los bloques
/// cercados (` ```lang `) y uniendo las continuaciones `\` de shell.
fn extraer_invocaciones(texto: &str) -> Vec<Invocacion> {
    const SHELL: [&str; 8] = [
        "bash", "sh", "shell", "zsh", "console", "powershell", "ps1", "pwsh",
    ];
    let fisicas: Vec<&str> = texto.lines().collect();
    let mut out = Vec::new();
    let mut en_bloque = false;
    let mut lang = String::new();
    let mut inline_arrastre = false;
    let mut i = 0;
    while i < fisicas.len() {
        let linea = fisicas[i];
        i += 1;
        let recortada = linea.trim_start();
        if let Some(resto) = recortada.strip_prefix("```") {
            if en_bloque {
                en_bloque = false;
                lang.clear();
            } else {
                en_bloque = true;
                lang = resto
                    .trim()
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_lowercase();
            }
            inline_arrastre = false;
            continue;
        }
        let mut logica = linea.to_string();
        if en_bloque {
            loop {
                let base = logica.trim_end();
                let barras = base.chars().rev().take_while(|c| *c == '\\').count();
                if barras % 2 == 0 || i >= fisicas.len() {
                    break;
                }
                let siguiente = fisicas[i];
                i += 1;
                logica = format!("{} {}", &base[..base.len() - 1], siguiente.trim_start());
            }
        }
        let bloque_shell = en_bloque && SHELL.contains(&lang.as_str());
        invocaciones_en_linea(&logica, en_bloque, bloque_shell, &mut inline_arrastre, &mut out);
    }
    out
}

/// Opciones reales por comando, medidas del binario compilado: la primera
/// línea de `mcview --help` nombra los comandos separados con ` | `, y cada
/// línea `mcview …` de los grupos trae las opciones del suyo; el `--help`
/// propio de cada subcomando las confirma. Nada de listas a mano.
fn flags_por_comando() -> BTreeMap<String, BTreeSet<String>> {
    static POR: OnceLock<BTreeMap<String, BTreeSet<String>>> = OnceLock::new();
    POR.get_or_init(|| {
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_mcview"));
        let out = Command::new(&bin)
            .arg("--help")
            .output()
            .expect("mcview --help corre");
        assert!(out.status.success(), "mcview --help sale 0");
        let texto = String::from_utf8_lossy(&out.stdout).into_owned();
        let linea_uso = texto.lines().next().expect("el --help trae usage:");
        let mut mapa: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let por_comando = texto.lines().skip(1).map(str::trim).filter(|l| l.starts_with("mcview"));
        for seg_crudo in linea_uso.split(" | ").chain(por_comando) {
            // Tres espacios separan la sintaxis de su descripción.
            let seg = seg_crudo.split("   ").next().unwrap_or("").trim();
            let desde = seg
                .find("mcview")
                .unwrap_or_else(|| panic!("segmento de uso sin mcview: {seg}"));
            let resto = seg[desde + "mcview".len()..].trim();
            let primera = resto.split_whitespace().next().unwrap_or("");
            let (sub, resto_seg) = if es_palabra_cmd(primera) {
                (primera.to_string(), resto[primera.len()..].to_string())
            } else {
                (String::new(), resto.to_string())
            };
            mapa.entry(sub).or_default().extend(extraer_flags(&resto_seg));
        }
        let subs: Vec<String> = mapa.keys().filter(|k| !k.is_empty()).cloned().collect();
        assert!(!subs.is_empty(), "el --help declara subcomandos");
        for sub in &subs {
            let out = Command::new(&bin)
                .arg(sub)
                .arg("--help")
                .output()
                .unwrap_or_else(|_| panic!("mcview {sub} --help corre"));
            assert!(out.status.success(), "mcview {sub} --help sale 0");
            let propio = extraer_flags(&String::from_utf8_lossy(&out.stdout));
            mapa.get_mut(sub).expect("subcomando medido").extend(propio);
        }
        mapa
    })
    .clone()
}

/// Una opción corta citada existe si el binario la acepta: se corre con
/// ella (y su subcomando) en un directorio temporal y manda el código de
/// salida, como se midió `-h` al escribir esto. Una inventada sale 2.
fn corta_es_real(sub: &str, corta: &str) -> bool {
    static CACHE: OnceLock<Mutex<BTreeMap<(String, String), bool>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(BTreeMap::new()));
    let clave = (sub.to_string(), corta.to_string());
    // El lock cubre también la sonda: dos pruebas en paralelo no pueden
    // compartir la cuna temporal ni declararla inválida por la carrera.
    let mut guard = cache.lock().unwrap();
    if let Some(v) = guard.get(&clave) {
        return *v;
    }
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_mcview"));
    let cuna = std::env::temp_dir().join(format!(
        "mcview-onb06-probe-{}-{}-{}",
        std::process::id(),
        if sub.is_empty() { "main" } else { sub },
        corta.trim_start_matches('-')
    ));
    let _ = fs::remove_dir_all(&cuna);
    fs::create_dir_all(&cuna).expect("cuna temporal para sondear opciones cortas");
    let mut cmd = Command::new(&bin);
    if !sub.is_empty() {
        cmd.arg(sub);
    }
    let valida = cmd
        .arg(corta)
        .current_dir(&cuna)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    let _ = fs::remove_dir_all(&cuna);
    guard.insert(clave, valida);
    valida
}

/// Invocaciones del texto sin respaldo en el binario compilado, ordenadas
/// por aparición. Vacío = la documentación solo cita comandos que existen.
fn verificar_invocaciones(
    texto: &str,
    por_comando: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<String> {
    let mut errores = Vec::new();
    for inv in extraer_invocaciones(texto) {
        let sujeto = if inv.subcomando.is_empty() {
            "mcview".to_string()
        } else {
            format!("mcview {}", inv.subcomando)
        };
        if !inv.subcomando.is_empty() && !por_comando.contains_key(&inv.subcomando) {
            errores.push(format!(
                "subcomando sin respaldo en `mcview --help`: mcview {}",
                inv.subcomando
            ));
            continue;
        }
        let permitidos = por_comando
            .get(&inv.subcomando)
            .unwrap_or_else(|| panic!("comando medido: {sujeto}"));
        for f in &inv.flags {
            if !permitidos.contains(f) {
                errores.push(format!("flag sin respaldo en `{sujeto} --help`: --{f}"));
            }
        }
        for c in &inv.cortas {
            if !corta_es_real(&inv.subcomando, c) {
                errores.push(format!("opción corta sin respaldo en el binario: {sujeto} {c}"));
            }
        }
    }
    errores
}

/// `.md` bajo un directorio, recursivo y ordenado.
fn recolectar_md(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entradas: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|_| panic!("falta el directorio {}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .collect();
    entradas.sort();
    for p in entradas {
        if p.is_dir() {
            recolectar_md(&p, out);
        } else if p.extension().map(|x| x == "md").unwrap_or(false) {
            out.push(p);
        }
    }
}

/// La documentación entregada a la que aplica el candado: el README, los
/// `docs/*.md` y toda la skill `skills/mcview/**`.
fn archivos_documentacion() -> Vec<PathBuf> {
    let raiz = raiz_repo();
    let mut v = vec![raiz.join("README.md")];
    let mut docs = Vec::new();
    recolectar_md(&raiz.join("docs"), &mut docs);
    v.extend(docs);
    let mut skill = Vec::new();
    recolectar_md(&raiz.join("skills/mcview"), &mut skill);
    v.extend(skill);
    v
}

// (i) la documentación entregada solo cita subcomandos y opciones que el
// binario compilado trae.
#[test]
fn documentacion_solo_cita_comandos_que_existen() {
    let por = flags_por_comando();
    assert!(por.contains_key(""), "el --help medido trae el comando principal");
    assert!(
        por.values().any(|fs| fs.contains("orient")),
        "el --help medido trae opciones reales: {por:?}"
    );
    let mut total = 0usize;
    let mut errores = Vec::new();
    for archivo in archivos_documentacion() {
        let texto = fs::read_to_string(&archivo)
            .unwrap_or_else(|_| panic!("se lee {}", archivo.display()));
        let rel = archivo
            .strip_prefix(raiz_repo())
            .map(|p| p.display().to_string().replace('\\', "/"))
            .unwrap_or_else(|_| archivo.display().to_string());
        total += extraer_invocaciones(&texto).len();
        for e in verificar_invocaciones(&texto, &por) {
            errores.push(format!("{rel}: {e}"));
        }
    }
    // La prueba no es vacua: la extracción ve las invocaciones reales.
    assert!(total >= 100, "la documentación cita más de 100 invocaciones: {total}");
    assert!(
        errores.is_empty(),
        "comandos de la documentación sin respaldo en el binario compilado:\n{}",
        errores.join("\n")
    );
}

// (h) un subcomando inventado, en texto o en un bloque, y una opción
// inventada (larga o corta) hacen fallar el chequeo; los reales pasan.
#[test]
fn invocacion_inventada_falla_y_la_real_pasa() {
    let por = flags_por_comando();
    let malo = "corre `mcview comando-inventado-xyz` hoy\n\n```bash\nmcview opcion-inventada-xyz --check\n```\n";
    let errores = verificar_invocaciones(malo, &por);
    assert!(
        errores.iter().any(|e| e.contains("comando-inventado-xyz")),
        "el error nombra el subcomando inventado del texto: {errores:?}"
    );
    assert!(
        errores.iter().any(|e| e.contains("opcion-inventada-xyz")),
        "el error nombra el subcomando inventado del bloque: {errores:?}"
    );
    let malo_opcion = "`mcview update --flag-inventado-xyz` y `mcview -x`\n";
    let errores = verificar_invocaciones(malo_opcion, &por);
    assert!(
        errores.iter().any(|e| e.contains("--flag-inventado-xyz")),
        "el error nombra la opción larga inventada: {errores:?}"
    );
    assert!(
        errores.iter().any(|e| e.contains("mcview -x")),
        "el error nombra la opción corta inventada: {errores:?}"
    );
    let bueno = "`mcview update --check` `mcview -h` `mcview --orient X`\n\n```bash\nmcview hook --setup claude\n```\n";
    let errores = verificar_invocaciones(bueno, &por);
    assert!(errores.is_empty(), "las invocaciones reales pasan: {errores:?}");
}

/// El texto de `[Unreleased]` del CHANGELOG (hasta la sección siguiente).
fn seccion_unreleased(changelog: &str) -> &str {
    let Some(inicio) = changelog.find("## [Unreleased]") else {
        return "";
    };
    let tras = &changelog[inicio + "## [Unreleased]".len()..];
    match tras.find("\n## [") {
        Some(fin) => &tras[..fin],
        None => tras,
    }
}

/// Claves `mcview …` que `[Unreleased]` anuncia como nuevas: el
/// subcomando (`mcview update`), cada opción que cuelga de él
/// (`mcview update --check`) y cada opción nueva del comando principal
/// (`mcview --debt`). Sin red: se lee del CHANGELOG del árbol.
fn comandos_sin_publicar(changelog: &str) -> BTreeSet<String> {
    let mut claves = BTreeSet::new();
    for inv in extraer_invocaciones(seccion_unreleased(changelog)) {
        if inv.subcomando.is_empty() {
            for f in &inv.flags {
                claves.insert(format!("mcview --{f}"));
            }
        } else {
            claves.insert(format!("mcview {}", inv.subcomando));
            for f in &inv.flags {
                claves.insert(format!("mcview {} --{f}", inv.subcomando));
            }
        }
    }
    claves
}

/// ¿Hay una marca `(since X.Y.Z)` en `ventana`? El formato se juzga acá:
/// tres números separados por puntos entre paréntesis tras `since `.
fn hay_marca_since(ventana: &str) -> bool {
    let mut resto = ventana;
    while let Some(i) = resto.find("(since ") {
        let tras = &resto[i + "(since ".len()..];
        let version: String = tras
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let partes: Vec<&str> = version.split('.').collect();
        if partes.len() == 3
            && partes.iter().all(|p| !p.is_empty())
            && tras[version.len()..].starts_with(')')
        {
            return true;
        }
        resto = &tras[version.len()..];
    }
    false
}

/// Cada mención de una clave sin publicar en el texto debe traer su marca
/// `(since X.Y.Z)` cerca, antes del próximo párrafo (la marca va junto al
/// comando). Devuelve un error por mención sin marca.
fn menciones_sin_marca(texto: &str, claves: &BTreeSet<String>) -> Vec<String> {
    let mut errores = Vec::new();
    for clave in claves {
        let mut desde = 0usize;
        while desde < texto.len() {
            let Some(rel) = texto[desde..].find(clave.as_str()) else {
                break;
            };
            let fin_clave = desde + rel + clave.len();
            let hasta_parrafo = texto[fin_clave..]
                .find("\n\n")
                .map(|i| fin_clave + i)
                .unwrap_or(texto.len());
            let hasta = hasta_parrafo.min(fin_clave + 240);
            if !hay_marca_since(&texto[fin_clave..hasta]) {
                errores.push(format!(
                    "`{clave}` está en [Unreleased] y se cita sin la marca `(since X.Y.Z)`"
                ));
            }
            desde = fin_clave;
        }
    }
    errores
}

// (j) lo no publicado que se lea de `[Unreleased]` exige la marca en la
// documentación de instalación; con la marca, pasa. El CHANGELOG real
// oscila: tras cortar una versión, `[Unreleased]` queda vacío y el gate
// de abajo pasa sin claves; el mecanismo lo prueba este candado sintético.
#[test]
fn comando_sin_publicar_sin_marca_falla() {
    let changelog = "# Changelog\n\n## [Unreleased]\n\n- `mcview update [--check]` se anuncia.\n\n## [0.4.0] - 2026-01-01\n";
    let claves = comandos_sin_publicar(changelog);
    assert!(
        claves.contains("mcview update") && claves.contains("mcview update --check"),
        "las claves salen de [Unreleased]: {claves:?}"
    );
    let sin = "con `mcview update` se actualiza y `mcview update --check` mira.\n";
    let errores = menciones_sin_marca(sin, &claves);
    assert!(
        errores.iter().any(|e| e.contains("mcview update")),
        "sin marca falla y nombra el comando: {errores:?}"
    );
    let con = "con `mcview update` (since 1.2.3) se actualiza y `mcview update --check` (since 1.2.3) mira.\n";
    let errores = menciones_sin_marca(con, &claves);
    assert!(errores.is_empty(), "con la marca pasa: {errores:?}");
}

// (j) en el árbol real: lo que `[Unreleased]` anuncie y `docs/install.md`
// cite trae su `(since X.Y.Z)`.
#[test]
fn instalacion_marca_since_lo_no_publicado() {
    let changelog = fs::read_to_string(raiz_repo().join("CHANGELOG.md"))
        .expect("el CHANGELOG existe en la raíz");
    let instalacion = fs::read_to_string(raiz_repo().join("docs/install.md"))
        .expect("docs/install.md existe");
    let claves = comandos_sin_publicar(&changelog);
    let errores = menciones_sin_marca(&instalacion, &claves);
    assert!(
        errores.is_empty(),
        "docs/install.md cita lo no publicado sin `(since X.Y.Z)`: {errores:?} (claves: {claves:?})"
    );
}
