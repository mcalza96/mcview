//! Subcomando `latencia` (T-RUST-19CU): mide reloj, CPU y memoria máxima de
//! los comandos de uso diario sobre mcview y sobre el repo más grande de
//! `xtask/regresion.toml`, en copias temporales como `regresion`, e imprime
//! la tabla Markdown que va al README.
//!
//! Cada comando corre dos veces: una corrida previa (calienta) y la medición.
//! La primera corrida de todas, en una copia sin `.mcview`, es el análisis en
//! frío y se mide tal cual. El tamaño de cada repo (archivos y líneas) sale
//! del propio índice de mcview, así que la tabla nombra lo que mcview mide, no
//! lo que hay en disco.
//!
//! Uso:
//! ```text
//! cargo run -p xtask -- latencia [--manifiesto <ruta>] [--cache-dir <dir>] [--mcview-bin <bin>]
//! ```
//!
//! Necesita el corpus en la caché (`regresion --preparar`, con red). No entra
//! al gate: es la medición que regenera la tabla del README a mano.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use xtask::arnes;

use crate::regresion;
use crate::util;

const AYUDA: &str = "\
uso: cargo run -p xtask -- latencia [--manifiesto <ruta>] [--cache-dir <dir>] [--mcview-bin <bin>]\n\
\n\
Mide reloj, CPU y memoria máxima de los comandos de uso diario sobre\n\
mcview y sobre el repo más grande del manifiesto de regresión, en copias\n\
temporales, e imprime la tabla Markdown del README. Necesita el corpus en\n\
la caché (`regresion --preparar`).\n\
\n\
  --manifiesto <ruta>  TOML con [[repos]] (default: xtask/regresion.toml)\n\
  --cache-dir <dir>    caché fuera del repo (default: $MCVIEW_CORPUS_CACHE\n\
                       o ~/.cache/mcview-corpus)\n\
  --mcview-bin <bin>   binario mcview en release (default: $MCVIEW_BIN o target/release/mcview, compilado si falta)";

/// Etiquetas en el orden de la tabla del ticket (y del README). El análisis
/// en frío va último aunque sea la primera corrida: es una fila más.
const ORDEN: [&str; 16] = [
    "`--json` (summary)",
    "`--map`",
    "`--orient`",
    "`--sequence`",
    "`--sequence --all`",
    "`--status`",
    "`--duplicates`",
    "`--exists`",
    "`--diff`",
    "`--blueprint`",
    "`--atlas`",
    "`--services`",
    "`--modules`",
    "`--islands`",
    "`--hierarchy`",
    "cold analysis (first run)",
];

const ETIQUETA_FRIO: &str = "cold analysis (first run)";

/// Una fila medida: reloj de pared (s), CPU user+sys (s), RSS máximo (MiB) y
/// el código de salida del comando.
#[derive(Clone, Copy, Default)]
struct Medida {
    reloj: f64,
    cpu: f64,
    rss_mib: f64,
    codigo: i32,
}

/// Un repo medido: su copia temporal, su tamaño y sus filas.
struct Sitio {
    nombre: String,
    archivos: usize,
    lineas: usize,
    /// Archivo de `--orient`/`--sequence`/`--exists`: el más grande del repo.
    objetivo: String,
    medidas: BTreeMap<&'static str, Medida>,
}

/// Punto de entrada del subcomando: `latencia <args>`; devuelve el exit code.
pub fn run(args: &[String]) -> i32 {
    match ejecuta(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("latencia: {e}");
            1
        }
    }
}

fn valor(args: &[String], i: usize, flag: &str) -> Result<String, String> {
    args.get(i)
        .cloned()
        .ok_or_else(|| format!("{flag} necesita un valor"))
}

fn ejecuta(args: &[String]) -> Result<(), String> {
    let mut manifiesto: Option<String> = None;
    let mut cache_dir: Option<String> = None;
    let mut bin_flag: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!("{AYUDA}");
                return Ok(());
            }
            "--manifiesto" => {
                i += 1;
                manifiesto = Some(valor(args, i, "--manifiesto")?);
            }
            "--cache-dir" => {
                i += 1;
                cache_dir = Some(valor(args, i, "--cache-dir")?);
            }
            "--mcview-bin" => {
                i += 1;
                bin_flag = Some(valor(args, i, "--mcview-bin")?);
            }
            otro => return Err(format!("argumento no reconocido: {otro}")),
        }
        i += 1;
    }

    let ruta_manifiesto = manifiesto
        .map(PathBuf::from)
        .unwrap_or_else(regresion::manifiesto_default);
    let repos = lee_repos(&ruta_manifiesto)?;
    let cache = cache_dir.map(PathBuf::from).unwrap_or_else(regresion::cache_default);
    let bin = arnes::resuelve_bin(bin_flag.as_deref())?.ruta;

    // El repo más grande de la caché, por líneas de código soportado: la
    // misma vara para todos, antes de tener su mcview.toml.
    let mut elegido: Option<(u64, String, PathBuf)> = None;
    for r in &repos {
        let nombre = arnes::texto_toml(r, "nombre", "?");
        let dir = cache.join(&nombre);
        if !dir.is_dir() {
            continue;
        }
        let lineas = tamano_aproximado(&dir);
        if elegido.as_ref().is_none_or(|(n, _, _)| lineas > *n) {
            elegido = Some((lineas, nombre, dir));
        }
    }
    let (lineas_aprox, nombre_repo, dir_cache) = elegido.ok_or_else(|| {
        format!(
            "no hay repos en la caché ({}); corre `regresion --preparar` con red",
            cache.display()
        )
    })?;
    eprintln!("repo más grande de la caché: {nombre_repo} (~{lineas_aprox} líneas soportadas)");

    // Una copia temporal por repo, como `regresion`: nada se mide sobre el
    // árbol real ni sobre la caché.
    let tmp_mcview = util::TempDir::new("latencia-mcview")?;
    copia_medible(&arnes::raiz_workspace(), tmp_mcview.path())?;
    prepara_git(tmp_mcview.path())?;

    let repo = repos
        .iter()
        .find(|r| arnes::texto_toml(r, "nombre", "?") == nombre_repo)
        .expect("elegido entre los repos del manifiesto");
    let tmp_repo = util::TempDir::new("latencia-repo")?;
    copia_medible(&dir_cache, tmp_repo.path())?;
    prepara_config(tmp_repo.path(), repo, &bin)?;
    prepara_git(tmp_repo.path())?;

    let sitios = vec![
        mide_sitio("mcview", tmp_mcview.path(), &bin)?,
        mide_sitio(&nombre_repo, tmp_repo.path(), &bin)?,
    ];
    imprime_tabla(&sitios);
    Ok(())
}

/// Los `[[repos]]` del manifiesto de regresión.
fn lee_repos(ruta: &Path) -> Result<Vec<toml::Value>, String> {
    let texto = std::fs::read_to_string(ruta)
        .map_err(|e| format!("manifiesto ilegible: {}: {e}", ruta.display()))?;
    let datos: toml::Value =
        toml::from_str(&texto).map_err(|e| format!("manifiesto ilegible: {}: {e}", ruta.display()))?;
    match datos.get("repos").and_then(toml::Value::as_array) {
        Some(rs) if !rs.is_empty() => Ok(rs.clone()),
        _ => Err(format!("manifiesto sin [[repos]]: {}", ruta.display())),
    }
}

/// Líneas de los archivos que mcview soporta, sin abrir el índice: alcanza
/// para elegir el repo más grande entre los de la caché.
fn tamano_aproximado(dir: &Path) -> u64 {
    fn rec(dir: &Path, total: &mut u64) {
        let Ok(entradas) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entradas.flatten() {
            let Ok(tipo) = e.file_type() else { continue };
            let nombre = e.file_name();
            let nombre = nombre.to_string_lossy();
            if tipo.is_dir() {
                if mcview_facts::DEFAULT_IGNORED.contains(&nombre.as_ref()) || nombre == "target" {
                    continue;
                }
                rec(&e.path(), total);
            } else if tipo.is_file()
                && mcview_extract::entry_for_path(&e.path().to_string_lossy()).is_some()
            {
                if let Ok(bytes) = std::fs::read(e.path()) {
                    *total += bytes.iter().filter(|&&c| c == b'\n').count() as u64;
                }
            }
        }
    }
    let mut total = 0;
    rec(dir, &mut total);
    total
}

/// Copia el árbol saltando lo que no es el repo medido: historial git,
/// salidas de build y cachés (`.mcview`, `.gate`). Se re-inicializa git en la
/// copia, así que `--diff HEAD` tiene contra qué comparar sin tocar el
/// original.
fn copia_medible(src: &Path, dst: &Path) -> Result<(), String> {
    let entradas = std::fs::read_dir(src)
        .map_err(|e| format!("no se pudo leer {}: {e}", src.display()))?;
    for e in entradas.flatten() {
        let nombre = e.file_name();
        let nombre_txt = nombre.to_string_lossy();
        if matches!(nombre_txt.as_ref(), ".git" | "target" | ".mcview" | ".gate") {
            continue;
        }
        let destino = dst.join(&nombre);
        let tipo = e
            .file_type()
            .map_err(|err| format!("no se pudo leer {}: {err}", e.path().display()))?;
        if tipo.is_dir() {
            std::fs::create_dir_all(&destino)
                .map_err(|err| format!("no se pudo crear {}: {err}", destino.display()))?;
            copia_medible(&e.path(), &destino)?;
        } else if tipo.is_file() {
            std::fs::copy(e.path(), &destino)
                .map_err(|err| format!("no se pudo copiar {}: {err}", e.path().display()))?;
        }
    }
    Ok(())
}

/// El `mcview.toml` de la copia: el del manifiesto o `--init` (como
/// `regresion`). Después se borra la caché que `--init` haya dejado: el
/// análisis en frío se mide desde cero.
fn prepara_config(dir: &Path, repo: &toml::Value, bin: &str) -> Result<(), String> {
    if let Some(texto) = repo.get("toml").and_then(toml::Value::as_str) {
        std::fs::write(dir.join("mcview.toml"), texto)
            .map_err(|e| format!("no se pudo escribir mcview.toml: {e}"))?;
    } else {
        let salida = Command::new(bin)
            .arg("--init")
            .current_dir(dir)
            .output()
            .map_err(|e| format!("no se pudo lanzar --init: {e}"))?;
        if !dir.join("mcview.toml").is_file() {
            let err = String::from_utf8_lossy(&salida.stderr);
            return Err(format!(
                "--init no dejó mcview.toml: {}",
                err.lines().last().unwrap_or("")
            ));
        }
    }
    let _ = std::fs::remove_dir_all(dir.join(".mcview"));
    Ok(())
}

/// Repo git limpio en la copia (HEAD = su árbol), para que `--diff HEAD`
/// mida lo mismo que en un checkout: dos instantáneas y su comparación.
fn prepara_git(dir: &Path) -> Result<(), String> {
    let pasos: [&[&str]; 3] = [
        &["init", "-q"],
        &["add", "-A"],
        &[
            "-c",
            "user.name=mcview",
            "-c",
            "user.email=mcview@example.invalid",
            "commit",
            "-q",
            "-m",
            "base",
        ],
    ];
    for args in pasos {
        let salida = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .map_err(|e| format!("no se pudo lanzar git {}: {e}", args.join(" ")))?;
        if !salida.status.success() {
            return Err(format!(
                "git {} falló: {}",
                args.join(" "),
                String::from_utf8_lossy(&salida.stderr).trim()
            ));
        }
    }
    Ok(())
}

fn filas_fijas() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("`--json` (summary)", vec!["--json"]),
        ("`--map`", vec!["--map"]),
        ("`--status`", vec!["--status", "DEAD_CANDIDATE"]),
        ("`--duplicates`", vec!["--duplicates"]),
        ("`--diff`", vec!["--diff", "HEAD"]),
        ("`--blueprint`", vec!["--blueprint"]),
        ("`--atlas`", vec!["--atlas"]),
        ("`--services`", vec!["--services"]),
        ("`--modules`", vec!["--modules"]),
        ("`--islands`", vec!["--islands"]),
        ("`--hierarchy`", vec!["--hierarchy"]),
    ]
}

fn filas_objetivo(objetivo: &str) -> Vec<(&'static str, Vec<&str>)> {
    vec![
        ("`--orient`", vec!["--orient", objetivo]),
        ("`--sequence`", vec!["--sequence", objetivo]),
        ("`--sequence --all`", vec!["--sequence", objetivo, "--all"]),
        ("`--exists`", vec!["--exists", objetivo]),
    ]
}

/// Mide un sitio: primero el análisis en frío (la copia aún sin `.mcview`),
/// después los comandos fijos, y al final los que necesitan el archivo
/// objetivo, que sale del índice ya tibio.
fn mide_sitio(nombre: &str, dir: &Path, bin: &str) -> Result<Sitio, String> {
    eprintln!("midiendo {nombre}...");
    let mut medidas: BTreeMap<&'static str, Medida> = BTreeMap::new();

    let frio = mide(dir, bin, &["--json".to_owned()])?;
    informa(ETIQUETA_FRIO, &frio);
    medidas.insert(ETIQUETA_FRIO, frio);

    for (etiqueta, args) in filas_fijas() {
        medidas.insert(etiqueta, mide_fila(dir, bin, etiqueta, &args));
    }

    let (archivos, lineas, objetivo) = mide_tamano(dir)?;
    for (etiqueta, args) in filas_objetivo(&objetivo) {
        medidas.insert(etiqueta, mide_fila(dir, bin, etiqueta, &args));
    }

    Ok(Sitio {
        nombre: nombre.to_owned(),
        archivos,
        lineas,
        objetivo,
        medidas,
    })
}

/// Una corrida previa (calienta) y la medición, como pide el ticket.
fn mide_fila(dir: &Path, bin: &str, etiqueta: &str, args: &[&str]) -> Medida {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    corre(dir, bin, &args);
    match mide(dir, bin, &args) {
        Ok(m) => {
            informa(etiqueta, &m);
            m
        }
        Err(e) => {
            eprintln!("  {etiqueta}: {e}");
            Medida {
                codigo: -1,
                ..Medida::default()
            }
        }
    }
}

/// Corrida sin medir: solo calienta cachés y páginas.
fn corre(dir: &Path, bin: &str, args: &[String]) {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    util::aplica_hilos(&mut cmd, "RAYON_NUM_THREADS");
    let _ = cmd.status();
}

/// Una corrida medida con `/usr/bin/time`: reloj por `Instant`, CPU y RSS
/// máximo del proceso hijo desde el reporte de `time` (`-l` en macOS/BSD,
/// `-v` en GNU). La salida del comando se descarta; el código de salida es el
/// suyo.
fn mide(dir: &Path, bin: &str, args: &[String]) -> Result<Medida, String> {
    let reporte = dir.join(".latencia-time");
    let mut cmd = Command::new("/usr/bin/time");
    cmd.arg("-o")
        .arg(&reporte)
        .arg(if cfg!(target_os = "macos") { "-l" } else { "-v" })
        .arg(bin)
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null());
    util::aplica_hilos(&mut cmd, "RAYON_NUM_THREADS");
    let t = Instant::now();
    let salida = cmd
        .output()
        .map_err(|e| format!("no se pudo lanzar /usr/bin/time: {e}"))?;
    let reloj = t.elapsed().as_secs_f64();
    let texto = std::fs::read_to_string(&reporte).unwrap_or_default();
    let _ = std::fs::remove_file(&reporte);
    let (cpu, rss_mib) = parsea_tiempo(&texto);
    let codigo = util::exit_code(salida.status);
    if codigo != 0 {
        let err = String::from_utf8_lossy(&salida.stderr);
        eprintln!("  {}: exit {codigo}: {}", args.join(" "), err.lines().last().unwrap_or(""));
    }
    Ok(Medida {
        reloj,
        cpu,
        rss_mib,
        codigo,
    })
}

/// CPU (user+sys, s) y RSS máximo (MiB) del reporte de `time`, en su forma
/// BSD (`-l`) o GNU (`-v`).
fn parsea_tiempo(texto: &str) -> (f64, f64) {
    let mut cpu = 0.0;
    let mut rss_mib = 0.0;
    for linea in texto.lines() {
        let l = linea.trim();
        if l.ends_with("maximum resident set size") {
            // BSD: bytes.
            if let Some(v) = l.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()) {
                rss_mib = v / 1_048_576.0;
            }
        } else if let Some(v) = l.strip_prefix("Maximum resident set size (kbytes):") {
            // GNU: kibibytes.
            if let Ok(kb) = v.trim().parse::<f64>() {
                rss_mib = kb / 1024.0;
            }
        } else if l.ends_with(" sys") && l.contains(" user ") && l.contains(" real ") {
            // BSD: "<real> real <user> user <sys> sys".
            let t: Vec<&str> = l.split_whitespace().collect();
            if let Some(p) = t.iter().position(|x| *x == "real") {
                let user = t.get(p + 1).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                let sys = t.get(p + 3).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                cpu = user + sys;
            }
        } else if let Some(v) = l.strip_prefix("User time (seconds):") {
            cpu += v.trim().parse::<f64>().unwrap_or(0.0);
        } else if let Some(v) = l.strip_prefix("System time (seconds):") {
            cpu += v.trim().parse::<f64>().unwrap_or(0.0);
        }
    }
    (cpu, rss_mib)
}

/// Tamaño del repo tal como lo mide mcview (archivos y líneas que su índice
/// parsea) y su archivo más grande, que es el objetivo de las filas con
/// argumento.
fn mide_tamano(dir: &Path) -> Result<(usize, usize, String), String> {
    let cfg = dir.join("mcview.toml");
    let index = mcview_index::Index::open(&cfg)
        .map_err(|e| format!("no se pudo abrir el índice de la copia: {e}"))?;
    let facts = index.facts();
    let mut lineas = 0usize;
    let mut mayor: Option<(usize, String)> = None;
    for rel in facts.keys() {
        let n = std::fs::read(dir.join(rel))
            .map(|b| b.iter().filter(|&&c| c == b'\n').count())
            .unwrap_or(0);
        lineas += n;
        if mayor.as_ref().is_none_or(|(m, _)| n > *m) {
            mayor = Some((n, rel.clone()));
        }
    }
    let objetivo = mayor
        .map(|(_, rel)| rel)
        .ok_or_else(|| "la copia no tiene archivos medibles".to_owned())?;
    Ok((facts.len(), lineas, objetivo))
}

fn informa(etiqueta: &str, m: &Medida) {
    if m.codigo == 0 {
        eprintln!(
            "  {etiqueta}: {:.2} s · {:.2} s CPU · {:.0} MiB",
            m.reloj, m.cpu, m.rss_mib
        );
    } else {
        eprintln!("  {etiqueta}: falla (exit {})", m.codigo);
    }
}

fn miles(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn celda(m: &Medida) -> String {
    if m.codigo != 0 {
        format!("falla (exit {})", m.codigo)
    } else {
        format!("{:.2} s · {:.2} s CPU · {:.0} MB", m.reloj, m.cpu, m.rss_mib)
    }
}

/// La tabla Markdown, en el orden del ticket: filas = comandos, columnas =
/// repos nombrados por lo que mcview mide en cada uno.
fn imprime_tabla(sitios: &[Sitio]) {
    println!();
    let mut cabecera = String::from("| command |");
    let mut separador = String::from("|---|");
    for s in sitios {
        cabecera.push_str(&format!(
            " {} ({} files · {} lines) |",
            s.nombre,
            miles(s.archivos),
            miles(s.lineas)
        ));
        separador.push_str("---|");
    }
    println!("{cabecera}");
    println!("{separador}");
    for etiqueta in ORDEN {
        let mut fila = format!("| {etiqueta} |");
        for s in sitios {
            match s.medidas.get(etiqueta) {
                Some(m) => fila.push_str(&format!(" {} |", celda(m))),
                None => fila.push_str(" — |"),
            }
        }
        println!("{fila}");
    }
    println!();
    for s in sitios {
        println!(
            "`--orient`, `--sequence`, `--sequence --all` and `--exists` run on the largest file of {}: `{}`.",
            s.nombre, s.objetivo
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsea_bsd_y_gnu() {
        let bsd = "        1.08 real         0.41 user         0.10 sys\n\
                   69763072  maximum resident set size\n";
        let (cpu, rss) = parsea_tiempo(bsd);
        assert!((cpu - 0.51).abs() < 1e-9, "cpu {cpu}");
        assert!((rss - 66.53).abs() < 0.01, "rss {rss}");

        let gnu = "\tUser time (seconds): 0.41\n\
                   \tSystem time (seconds): 0.10\n\
                   \tMaximum resident set size (kbytes): 68128\n";
        let (cpu, rss) = parsea_tiempo(gnu);
        assert!((cpu - 0.51).abs() < 1e-9, "cpu {cpu}");
        assert!((rss - 66.53).abs() < 0.01, "rss {rss}");
    }

    #[test]
    fn miles_agrupa_de_a_tres() {
        assert_eq!(miles(0), "0");
        assert_eq!(miles(999), "999");
        assert_eq!(miles(1000), "1,000");
        assert_eq!(miles(1387354), "1,387,354");
    }
}
