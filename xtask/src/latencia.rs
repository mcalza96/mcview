//! Subcomando `latencia` (T-RUST-19CU, T-RUST-19AZ): mide reloj, CPU y
//! memoria máxima de los comandos de uso diario sobre mcview, sobre ripgrep
//! (repo mediano, fijado por commit en la caché `rust/ripgrep`) y sobre el
//! repo más grande de `xtask/regresion.toml`, en copias temporales como
//! `regresion`, e imprime el encabezado de la máquina y la tabla Markdown
//! que va a `docs/measurements.md`.
//!
//! Cada fila se mide tres veces y se publica la mediana por columna; una
//! corrida previa sin medir calienta cachés y páginas. El análisis en frío
//! (la primera corrida, en una copia sin `.mcview`) se repite tres veces
//! borrando `.mcview` entre corridas. Las filas tras editar agregan una función
//! al archivo mayor de la copia antes de cada corrida medida. El tamaño de
//! `.mcview/cache/` se suma al final, con todo ya medido. El tamaño de cada
//! repo (archivos y líneas) sale del propio índice de mcview, así que la
//! tabla nombra lo que mcview mide, no lo que hay en disco.
//!
//! Uso:
//! ```text
//! cargo run -p xtask -- latencia [--manifiesto <ruta>] [--cache-dir <dir>] [--mcview-bin <bin>]
//! ```
//!
//! Necesita el corpus en la caché (`regresion --preparar`, con red) y el
//! clon de ripgrep en `<caché>/rust/ripgrep` en el commit fijado. No entra
//! al gate: es la medición que regenera la tabla de `docs/measurements.md`.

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
mcview, sobre ripgrep (fijado por commit en <caché>/rust/ripgrep) y sobre\n\
el repo más grande del manifiesto de regresión, en copias temporales.\n\
Tres corridas medidas por fila; se imprime la mediana. Necesita el corpus\n\
en la caché (`regresion --preparar`) y el clon de ripgrep en su commit.\n\
\n\
  --manifiesto <ruta>  TOML con [[repos]] (default: xtask/regresion.toml)\n\
  --cache-dir <dir>    caché fuera del repo (default: $MCVIEW_CORPUS_CACHE\n\
                       o ~/.cache/mcview-corpus)\n\
  --mcview-bin <bin>   binario mcview en release (default: $MCVIEW_BIN o target/release/mcview, compilado si falta)";

/// Etiquetas en el orden de la tabla del ticket (y del README). El análisis
/// en frío va último aunque sea la primera corrida: es una fila más.
const ORDEN: [&str; 20] = [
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
    "`--k`",
    "`--json` (after adding a function)",
    "`--k` (after adding a function)",
    "`--hierarchy` (after adding a function)",
    "cold analysis (first run)",
];

const ETIQUETA_FRIO: &str = "cold analysis (first run)";
/// Las filas que editan un archivo antes de cada corrida. `--k` y
/// `--hierarchy` guardan su resultado y cualquier edición lo invalida: sus
/// filas tibias miden la lectura de lo guardado, y estas, el cálculo.
const FILAS_EDICION: [(&str, &str); 3] = [
    ("`--json` (after adding a function)", "--json"),
    ("`--k` (after adding a function)", "--k"),
    ("`--hierarchy` (after adding a function)", "--hierarchy"),
];
const ETIQUETA_CACHE: &str = "`.mcview/cache/` size";

/// ripgrep: el repo mediano de la tabla (T-RUST-19AZ), fijado por commit
/// como los del manifiesto de regresión, en `<caché>/rust/ripgrep`.
const RIPGREP_NOMBRE: &str = "ripgrep";
const RIPGREP_REPO: &str = "https://github.com/BurntSushi/ripgrep";
const RIPGREP_COMMIT: &str = "3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f";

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
    /// Bytes de `.mcview/cache/` al terminar de medir el sitio.
    cache_bytes: u64,
}

/// La máquina tal cual se lee al empezar a medir: es el encabezado de la
/// tabla publicada, así que nada sale de memoria ni de otra corrida.
struct Maquina {
    fecha: String,
    procesador: String,
    nucleos: usize,
    ram_gb: f64,
    sistema: String,
    commit: String,
    hilos: String,
    carga: Option<f64>,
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

    // La máquina y la carga se anotan antes de medir (T-RUST-19AZ): si la
    // carga supera la mitad de los núcleos, se espera o se dice; acá se dice
    // y la cifra queda en el encabezado de la tabla.
    let maquina = maquina(&arnes::raiz_workspace());
    if let Some(carga) = maquina.carga {
        if maquina.nucleos > 0 && carga > maquina.nucleos as f64 / 2.0 {
            eprintln!(
                "carga alta al empezar ({carga:.2} en {} núcleos): se mide igual y queda anotada",
                maquina.nucleos
            );
        }
    }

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

    // El sitio mediano: ripgrep fijado por commit en `<caché>/rust/ripgrep`.
    // Como los demás, se mide sobre una copia; el clon de la caché no se toca.
    let dir_ripgrep = cache.join("rust").join(RIPGREP_NOMBRE);
    if !dir_ripgrep.is_dir() {
        return Err(format!(
            "ripgrep no está en la caché ({}); clona {RIPGREP_REPO} ahí y deja el commit {RIPGREP_COMMIT} fijado",
            dir_ripgrep.display()
        ));
    }
    if let Some(cabeza) = cabeza_git(&dir_ripgrep) {
        if cabeza != RIPGREP_COMMIT {
            return Err(format!(
                "ripgrep en caché trae {cabeza}, latencia fija {RIPGREP_COMMIT}; revisa el clon en {}",
                dir_ripgrep.display()
            ));
        }
    }
    let tmp_ripgrep = util::TempDir::new("latencia-ripgrep")?;
    copia_medible(&dir_ripgrep, tmp_ripgrep.path())?;
    let mut tabla_ripgrep = toml::Table::new();
    tabla_ripgrep.insert(
        "nombre".to_owned(),
        toml::Value::String(RIPGREP_NOMBRE.to_owned()),
    );
    prepara_config(
        tmp_ripgrep.path(),
        &toml::Value::Table(tabla_ripgrep),
        &bin,
    )?;
    prepara_git(tmp_ripgrep.path())?;

    let sitios = vec![
        mide_sitio("mcview", tmp_mcview.path(), &bin)?,
        mide_sitio(RIPGREP_NOMBRE, tmp_ripgrep.path(), &bin)?,
        mide_sitio(&nombre_repo, tmp_repo.path(), &bin)?,
    ];
    imprime_tabla(&sitios, &maquina);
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
        ("`--k`", vec!["--k"]),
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

/// Mide un sitio: primero el análisis en frío (tres veces sin `.mcview`),
/// después los comandos fijos, los que necesitan el archivo objetivo y la
/// corridas tras editar ese archivo. Cada fila publica la mediana de tres
/// corridas medidas. Al final se suma `.mcview/cache/`.
fn mide_sitio(nombre: &str, dir: &Path, bin: &str) -> Result<Sitio, String> {
    eprintln!("midiendo {nombre}...");
    let mut medidas: BTreeMap<&'static str, Medida> = BTreeMap::new();

    let json: Vec<String> = ["--json".to_owned()].to_vec();
    let frio = mide_tres(dir, bin, ETIQUETA_FRIO, &json, || {
        let _ = std::fs::remove_dir_all(dir.join(".mcview"));
        Ok(())
    });
    medidas.insert(ETIQUETA_FRIO, frio);

    for (etiqueta, args) in filas_fijas() {
        medidas.insert(etiqueta, mide_fila(dir, bin, etiqueta, &args));
    }

    let (archivos, lineas, objetivo) = mide_tamano(dir)?;
    for (etiqueta, args) in filas_objetivo(&objetivo) {
        medidas.insert(etiqueta, mide_fila(dir, bin, etiqueta, &args));
    }

    let ruta_objetivo = dir.join(&objetivo);
    let mut ediciones = 0;
    for (etiqueta, modo) in FILAS_EDICION {
        let args = [modo.to_owned()];
        let tras_editar =
            mide_tres(dir, bin, etiqueta, &args, || {
                ediciones += 1;
                agrega_funcion(&ruta_objetivo, ediciones)
            });
        medidas.insert(etiqueta, tras_editar);
    }

    let cache_bytes = tamano_cache(&dir.join(".mcview").join("cache"));

    Ok(Sitio {
        nombre: nombre.to_owned(),
        archivos,
        lineas,
        objetivo,
        medidas,
        cache_bytes,
    })
}

/// Una corrida previa (calienta) y tres corridas medidas; se publica la
/// mediana, como pide el ticket.
fn mide_fila(dir: &Path, bin: &str, etiqueta: &str, args: &[&str]) -> Medida {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    corre(dir, bin, &args);
    mide_tres(dir, bin, etiqueta, &args, || Ok(()))
}

/// Tres corridas medidas de `args`, preparando el sitio antes de cada una
/// (`prepara` borra la caché en frío o edita el archivo objetivo). Muestra
/// el avance corrida por corrida y devuelve la mediana por columna.
fn mide_tres(
    dir: &Path,
    bin: &str,
    etiqueta: &str,
    args: &[String],
    mut prepara: impl FnMut() -> Result<(), String>,
) -> Medida {
    let mut recogidas = Vec::new();
    for n in 1..=3 {
        if let Err(e) = prepara() {
            eprintln!("    {etiqueta} corrida {n}: {e}");
            continue;
        }
        match mide(dir, bin, args) {
            Ok(m) => {
                eprintln!(
                    "    {etiqueta} corrida {n}: {:.2} s · {:.2} s CPU · {:.0} MiB",
                    m.reloj, m.cpu, m.rss_mib
                );
                recogidas.push(m);
            }
            Err(e) => eprintln!("    {etiqueta} corrida {n}: {e}"),
        }
    }
    let mediana = mediana_medidas(recogidas);
    if mediana.codigo == 0 {
        informa(etiqueta, &mediana);
    } else {
        eprintln!("  {etiqueta}: falla en las 3 corridas");
    }
    mediana
}

/// Mediana por columna (reloj, CPU, RSS) de las corridas que salieron bien.
/// Sin ninguna buena, la fila es un fallo (`codigo -1`), como antes.
fn mediana_medidas(recogidas: Vec<Medida>) -> Medida {
    let buenas: Vec<Medida> = recogidas
        .into_iter()
        .filter(|m| m.codigo == 0)
        .collect();
    if buenas.is_empty() {
        return Medida {
            codigo: -1,
            ..Medida::default()
        };
    }
    let campo = |extraer: fn(&Medida) -> f64| {
        let mut valores: Vec<f64> = buenas.iter().map(extraer).collect();
        valores.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        valores[valores.len() / 2]
    };
    Medida {
        reloj: campo(|m| m.reloj),
        cpu: campo(|m| m.cpu),
        rss_mib: campo(|m| m.rss_mib),
        codigo: 0,
    }
}

/// La edición de las filas tras editar: una función nueva, con nombre
/// distinto en cada corrida, al final del archivo mayor de la copia. Una
/// línea en blanco no sirve: los símbolos quedan iguales, mcview reusa el
/// grafo guardado y la fila mediría varias veces menos que una edición real.
fn agrega_funcion(ruta: &Path, n: u32) -> Result<(), String> {
    use std::io::Write;
    let ext = ruta.extension().and_then(|e| e.to_str()).unwrap_or("");
    let codigo = funcion_nueva(ext, n)
        .ok_or_else(|| format!("no sé agregar una función a un archivo .{ext}"))?;
    std::fs::OpenOptions::new()
        .append(true)
        .open(ruta)
        .and_then(|mut archivo| archivo.write_all(codigo.as_bytes()))
        .map_err(|e| format!("no se pudo editar {}: {e}", ruta.display()))
}

/// Una función mínima en el lenguaje de la extensión.
fn funcion_nueva(ext: &str, n: u32) -> Option<String> {
    Some(match ext {
        "rs" => format!("\npub fn latencia_edicion_{n}() -> u32 {{\n    {n}\n}}\n"),
        "ts" | "tsx" | "js" | "jsx" => {
            format!("\nexport function latenciaEdicion{n}() {{\n  return {n};\n}}\n")
        }
        "py" => format!("\n\ndef latencia_edicion_{n}():\n    return {n}\n"),
        "go" => format!("\nfunc latenciaEdicion{n}() int {{\n\treturn {n}\n}}\n"),
        _ => return None,
    })
}

/// Bytes totales de los archivos bajo `dir` (la caché `.mcview/cache/` de la
/// copia). Un directorio ausente suma 0.
fn tamano_cache(dir: &Path) -> u64 {
    fn rec(dir: &Path, total: &mut u64) {
        let Ok(entradas) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entradas.flatten() {
            let Ok(tipo) = e.file_type() else { continue };
            if tipo.is_dir() {
                rec(&e.path(), total);
            } else if tipo.is_file() {
                *total += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    let mut total = 0;
    rec(dir, &mut total);
    total
}

fn formatea_tamano(bytes: u64) -> String {
    format!("{:.0} MB", bytes as f64 / 1_048_576.0)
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

/// La máquina tal cual se lee en el momento de medir: fecha, procesador,
/// núcleos disponibles, RAM, sistema, commit del árbol medido, hilos de
/// Rayon efectivos y la carga al empezar. Lo que no se puede leer acá
/// (p. ej. `/proc` en Windows) queda `unknown`/ausente, nunca inventado.
fn maquina(raiz: &Path) -> Maquina {
    let procesador = lee_campo("/proc/cpuinfo", "model name")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| std::env::consts::ARCH.to_owned());
    let nucleos = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    let ram_gb = lee_campo("/proc/meminfo", "MemTotal:")
        .and_then(|v| v.split_whitespace().next()?.parse::<f64>().ok())
        .map(|kb| kb / 1_000_000.0)
        .unwrap_or(0.0);
    let mut sistema_partes: Vec<String> = Vec::new();
    if let Some(nombre) = lee_campo("/etc/os-release", "PRETTY_NAME=") {
        let nombre = nombre.trim_matches('"').to_owned();
        if !nombre.is_empty() {
            sistema_partes.push(nombre);
        }
    }
    if let Ok(kernel) = std::fs::read_to_string("/proc/sys/kernel/osrelease") {
        let kernel = kernel.trim().to_owned();
        if !kernel.is_empty() {
            sistema_partes.push(format!("kernel {kernel}"));
        }
    }
    if sistema_partes.is_empty() {
        sistema_partes.push(format!(
            "{} ({})",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
    }
    let (hilos, _) = util::hilos_hijo("RAYON_NUM_THREADS");
    Maquina {
        fecha: fecha_hoy(),
        procesador,
        nucleos,
        ram_gb,
        sistema: sistema_partes.join(", "),
        commit: cabeza_git(raiz).unwrap_or_else(|| "unknown".to_owned()),
        hilos,
        carga: std::fs::read_to_string("/proc/loadavg")
            .ok()
            .as_deref()
            .and_then(parsea_carga),
    }
}

/// El valor de la primera línea de `ruta` que empieza con `prefijo`, sin el
/// prefijo y recortado (un `:` final del prefijo se come en el recorte).
fn lee_campo(ruta: &str, prefijo: &str) -> Option<String> {
    let texto = std::fs::read_to_string(ruta).ok()?;
    texto.lines().find_map(|l| {
        l.strip_prefix(prefijo)
            .map(|v| v.trim().trim_start_matches(':').trim().to_owned())
    })
}

/// La carga de 1 minuto desde el primer campo de `/proc/loadavg`.
fn parsea_carga(texto: &str) -> Option<f64> {
    texto.split_whitespace().next()?.parse::<f64>().ok()
}

/// HEAD de `dir` vía git; `None` si no hay repo o git no responde.
fn cabeza_git(dir: &Path) -> Option<String> {
    let salida = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()?;
    if !salida.status.success() {
        return None;
    }
    let texto = String::from_utf8_lossy(&salida.stdout).trim().to_owned();
    if texto.is_empty() {
        None
    } else {
        Some(texto)
    }
}

fn fecha_hoy() -> String {
    let segs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (anio, mes, dia) = civil_desde_dias((segs / 86_400) as i64);
    format!("{anio:04}-{mes:02}-{dia:02}")
}

/// Días desde 1970-01-01 a fecha civil (algoritmo de Howard Hinnant), para
/// no depender de una crate de fechas solo por el encabezado.
fn civil_desde_dias(dias: i64) -> (i64, u32, u32) {
    let z = dias + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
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

fn imprime_encabezado(m: &Maquina) {
    let carga = m
        .carga
        .map(|c| format!("; load average {c:.2} when measurement started"))
        .unwrap_or_default();
    println!(
        "Measured {} on {}, {} cores, {:.1} GB of RAM, {}, commit {}, {} Rayon threads{}; median of 3 runs per row.",
        m.fecha, m.procesador, m.nucleos, m.ram_gb, m.sistema, m.commit, m.hilos, carga
    );
    println!();
}

/// La tabla Markdown, en el orden del ticket: filas = comandos, columnas =
/// repos nombrados por lo que mcview mide en cada uno.
fn imprime_tabla(sitios: &[Sitio], maquina: &Maquina) {
    imprime_encabezado(maquina);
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
    let mut fila_cache = format!("| {ETIQUETA_CACHE} |");
    for s in sitios {
        fila_cache.push_str(&format!(" {} |", formatea_tamano(s.cache_bytes)));
    }
    println!("{fila_cache}");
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

    #[test]
    fn mediana_medidas_toma_el_valor_del_medio() {
        let ok = |reloj: f64| Medida {
            reloj,
            cpu: reloj / 2.0,
            rss_mib: reloj * 10.0,
            codigo: 0,
        };
        let mala = Medida {
            codigo: -1,
            ..Medida::default()
        };
        let m = mediana_medidas(vec![ok(3.0), mala, ok(1.0), ok(2.0)]);
        assert_eq!(m.codigo, 0);
        assert_eq!(m.reloj, 2.0);
        assert_eq!(m.cpu, 1.0);
        assert_eq!(m.rss_mib, 20.0);
        // Sin corridas buenas, la fila queda como fallo.
        assert_eq!(mediana_medidas(vec![mala]).codigo, -1);
        assert_eq!(mediana_medidas(vec![]).codigo, -1);
    }

    #[test]
    fn civil_desde_dias_fechas_conocidas() {
        assert_eq!(civil_desde_dias(0), (1970, 1, 1));
        assert_eq!(civil_desde_dias(10_957), (2000, 1, 1));
        assert_eq!(civil_desde_dias(20_810), (2026, 12, 23));
    }

    #[test]
    fn parsea_la_carga_de_loadavg() {
        assert_eq!(parsea_carga("91.70 54.84 32.79 31/2714 1131344"), Some(91.70));
        assert_eq!(parsea_carga(""), None);
        assert_eq!(parsea_carga("basura"), None);
    }

    #[test]
    fn tamano_cache_suma_los_archivos() {
        let td = util::TempDir::new("latencia-cache").unwrap();
        let sub = td.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(td.path().join("a.bin"), vec![0u8; 100]).unwrap();
        std::fs::write(sub.join("b.bin"), vec![0u8; 250]).unwrap();
        assert_eq!(tamano_cache(td.path()), 350);
        assert_eq!(tamano_cache(&td.path().join("no-existe")), 0);
    }

    /// Cada edición deja un símbolo nuevo en los lenguajes que se miden.
    #[test]
    fn la_edicion_agrega_un_simbolo_nuevo() {
        let td = util::TempDir::new("latencia-edicion").unwrap();
        for ext in ["rs", "ts", "py", "go"] {
            let ruta = td.path().join(format!("a.{ext}"));
            std::fs::write(&ruta, "").unwrap();
            agrega_funcion(&ruta, 1).unwrap();
            agrega_funcion(&ruta, 2).unwrap();
            let texto = std::fs::read_to_string(&ruta).unwrap().to_lowercase();
            assert!(texto.contains("edicion1") || texto.contains("edicion_1"), "{ext}: {texto}");
            assert!(texto.contains("edicion2") || texto.contains("edicion_2"), "{ext}: {texto}");
        }
        assert!(funcion_nueva("md", 1).is_none());
    }

    #[test]
    fn formatea_tamano_en_mb() {
        assert_eq!(formatea_tamano(0), "0 MB");
        assert_eq!(formatea_tamano(1_048_576), "1 MB");
        assert_eq!(formatea_tamano(3 * 1_048_576), "3 MB");
    }
}
