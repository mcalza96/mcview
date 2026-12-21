//! Comando de regresión en repos reales (T-RUST-19G): verdad fijada en el
//! manifiesto versionado `xtask/regresion.toml`.
//!
//! Uso:
//! ```text
//! cargo run -p xtask -- regresion [--manifiesto <ruta>] [--cache-dir <dir>] [--mcview-bin <bin>]
//! cargo run -p xtask -- regresion --preparar [--manifiesto <ruta>] [--cache-dir <dir>]
//! ```
//!
//! `--preparar` trae cada repo fijado a la caché fuera del repo (por defecto
//! `~/.cache/mcview-corpus`, o `$MCVIEW_CORPUS_CACHE`); lo corre el PO o el
//! dueño. `regresion` sin `--preparar` mide sobre la caché: si falta un repo
//! lo informa (qué falta y cómo prepararlo) en vez de fallar raro. Ningún
//! archivo externo entra al repo de mcview: la caché vive fuera y la medición
//! corre sobre una copia en un dir temporal. La medición usa mcview compilado
//! en release (M-464): por defecto `target/release/mcview` (lo compila con
//! `cargo build --release -p mcview-cli` si falta) e informa el tiempo total.
//!
//! Por repo: corre el binario (`--init` si el manifiesto no trae `toml`,
//! si no el `toml` del manifiesto como `mcview.toml`), comprueba las
//! aserciones del manifiesto y la determinación (el `--status
//! DEAD_CANDIDATE --json` idéntico en frío, en caliente y con
//! `MCVIEW_EXTRACT_NO_CACHE=1`). Imprime una tabla por repo y aserción;
//! sale 1 si alguna falla. Es medición aparte: NO entra al gate.
//!
//! Reutiliza de `corpus` (T-RUST-18Q) el patrón de traída (`init +
//! `fetch --depth 1 + checkout` de un solo commit, sin compilar ni ejecutar
//! el árbol) y la resolución del binario (flag > `$MCVIEW_BIN` >
//! `target/release/mcview`, compilándolo si falta).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use mcview_views::signals::es_test;

use crate::util;

const AYUDA: &str = "\
uso: cargo run -p xtask -- regresion [--manifiesto <ruta>] [--cache-dir <dir>] [--mcview-bin <bin>]\n\
     cargo run -p xtask -- regresion --preparar [--manifiesto <ruta>] [--cache-dir <dir>]\n\
\n\
Mide la regresión sobre repos reales con verdad fijada en el manifiesto.\n\
`--preparar` trae lo que falte a la caché (default ~/.cache/mcview-corpus);\n\
sin `--preparar` mide sobre la caché e informa qué repo falta en vez de\n\
fallar raro. Sale 1 si alguna aserción falla (es medición aparte, no gate).\n\
\n\
  --manifiesto <ruta>  TOML con [[repos]] (default: xtask/regresion.toml)\n\
  --cache-dir <dir>    caché fuera del repo (default: $MCVIEW_CORPUS_CACHE\n\
                       o ~/.cache/mcview-corpus)\n\
  --mcview-bin <bin>   binario mcview en release (default: $MCVIEW_BIN o target/release/mcview, compilado si falta)\n\
  --preparar           solo trae los repos que falten a la caché";

const LIMITE: &str = "1000000";

pub(crate) fn texto_toml(v: &toml::Value, clave: &str, defecto: &str) -> String {
    v.get(clave)
        .and_then(toml::Value::as_str)
        .unwrap_or(defecto)
        .to_owned()
}

fn lista_toml(v: &toml::Value, repo: &str, clave: &str) -> Result<Vec<String>, String> {
    match v.get(clave) {
        None => Ok(Vec::new()),
        Some(a) => a
            .as_array()
            .ok_or_else(|| format!("repo '{repo}': '{clave}' debe ser lista de textos"))?
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("repo '{repo}': '{clave}' debe ser lista de textos"))
            })
            .collect(),
    }
}

pub(crate) fn cache_default() -> PathBuf {
    if let Some(d) = std::env::var_os("MCVIEW_CORPUS_CACHE").filter(|s| !s.is_empty()) {
        return PathBuf::from(d);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".cache").join("mcview-corpus")
}

pub(crate) fn manifiesto_default() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("regresion.toml")
}

/// Raíz del workspace (el dir padre de `xtask/`).
pub(crate) fn raiz_workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Arma el `cargo build` de release: fija `CARGO_BUILD_JOBS` al valor
/// del entorno o al defecto (2). Un valor explícito siempre manda.
fn comando_cargo(raiz: &Path) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.args(["build", "--release", "-p", "mcview-cli"])
        .current_dir(raiz);
    util::aplica_hilos(&mut cmd, "CARGO_BUILD_JOBS");
    cmd
}

/// Compila mcview en release si falta el binario por defecto (M-464).
fn asegura_release(destino: &Path) -> Result<(), String> {
    if destino.is_file() {
        return Ok(());
    }
    let raiz = raiz_workspace();
    eprintln!("compilando mcview en release (cargo build --release -p mcview-cli)...");
    let estado = comando_cargo(&raiz)
        .status()
        .map_err(|e| format!("no se pudo lanzar cargo: {e}"))?;
    if !estado.success() {
        return Err("error: `cargo build --release -p mcview-cli` falló".to_owned());
    }
    if destino.is_file() {
        return Ok(());
    }
    Err(format!("error: tras compilar falta {}", destino.display()))
}

/// Resuelve el binario de mcview en release (M-464): flag > `$MCVIEW_BIN` >
/// `target/release/mcview`, compilándolo si falta.
pub(crate) fn resuelve_bin(flag: Option<&str>) -> Result<String, String> {
    if let Some(ruta) = flag
        .map(str::to_owned)
        .or_else(|| std::env::var("MCVIEW_BIN").ok().filter(|s| !s.is_empty()))
    {
        if Path::new(&ruta).is_file() {
            return Ok(ruta);
        }
        return Err(format!("error: binario mcview no ejecutable: {ruta}"));
    }
    let destino = raiz_workspace().join("target").join("release").join("mcview");
    asegura_release(&destino)?;
    Ok(destino.to_string_lossy().into_owned())
}

fn git_en(dir: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("no se pudo lanzar git: {e}"))
}

/// Trae el commit fijado a `destino` (`init + fetch --depth 1 + checkout`,
/// como `corpus`: solo lectura estática, jamás se compila ni ejecuta).
fn traer(repo_url: &str, commit: &str, destino: &Path) -> Result<(), String> {
    if !git_en(destino, &["init", "-q"]).map(|s| s.status.success()).unwrap_or(false) {
        return Err(format!("no se pudo iniciar {}", destino.display()));
    }
    if !git_en(destino, &["remote", "add", "origin", repo_url])
        .map(|s| s.status.success())
        .unwrap_or(false)
    {
        return Err(format!("no se pudo clonar '{repo_url}': remote inválido"));
    }
    let traida = git_en(destino, &["fetch", "--depth", "1", "origin", commit])?;
    if !traida.status.success() {
        let detalle = String::from_utf8_lossy(&traida.stderr);
        let primera = detalle.lines().next().unwrap_or("").trim();
        let detalle = if primera.is_empty() { "fetch falló" } else { primera };
        return Err(format!("no se pudo clonar '{repo_url}': {detalle}"));
    }
    if !git_en(destino, &["checkout", "-q", "--detach", "FETCH_HEAD"])
        .map(|s| s.status.success())
        .unwrap_or(false)
    {
        return Err(format!("no se pudo clonar '{repo_url}': checkout falló"));
    }
    Ok(())
}

fn copiar_arbol(src: &Path, dst: &Path) -> std::io::Result<()> {
    for entrada in std::fs::read_dir(src)? {
        let entrada = entrada?;
        let destino = dst.join(entrada.file_name());
        let tipo = entrada.file_type()?;
        if tipo.is_dir() {
            // La copia de medición no necesita el historial git de la caché.
            if entrada.file_name() == ".git" {
                continue;
            }
            std::fs::create_dir_all(&destino)?;
            copiar_arbol(&entrada.path(), &destino)?;
        } else if tipo.is_file() {
            std::fs::copy(entrada.path(), destino)?;
        }
    }
    Ok(())
}

fn dir_temporal(prefijo: &str) -> Result<PathBuf, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    for _ in 0..100 {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let ruta = std::env::temp_dir().join(format!("regresion-{prefijo}-{}-{nanos}-{n}", std::process::id()));
        match std::fs::create_dir(&ruta) {
            Ok(()) => return Ok(ruta),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("no se pudo crear {}: {e}", ruta.display())),
        }
    }
    Err("no se pudo crear un dir temporal exclusivo".to_owned())
}

/// Arma el `Command` para el binario en `dir`: fija
/// `RAYON_NUM_THREADS` al valor del entorno o al defecto (2). Un valor
/// explícito siempre manda.
fn comando_mcview(bin: &str, dir: &Path, args: &[&str], sin_cache: bool) -> Command {
    let mut cmd = Command::new(bin);
    cmd.args(args).current_dir(dir);
    util::aplica_hilos(&mut cmd, "RAYON_NUM_THREADS");
    if sin_cache {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    }
    cmd
}

/// Corre el binario en `dir` y devuelve su stdout.
fn corre(bin: &str, dir: &Path, args: &[&str], sin_cache: bool) -> Result<String, String> {
    let salida = comando_mcview(bin, dir, args, sin_cache)
        .output()
        .map_err(|e| format!("mcview falló: no se pudo lanzar {bin}: {e}"))?;
    if !salida.status.success() {
        let detalle = String::from_utf8_lossy(&salida.stderr);
        let ultima = detalle.lines().last().unwrap_or("").trim();
        let detalle = if ultima.is_empty() {
            format!("exit {}", salida.status.code().unwrap_or(-1))
        } else {
            ultima.to_owned()
        };
        return Err(format!("mcview falló ({}): {detalle}", args.join(" ")));
    }
    Ok(String::from_utf8_lossy(&salida.stdout).into_owned())
}

struct Fila {
    nombre: String,
    archivo: String,
    senal: Option<String>,
}

fn filas_estado(valor: &serde_json::Value) -> Vec<Fila> {
    let mut filas = Vec::new();
    if let Some(arr) = valor.as_array() {
        for f in arr {
            let nombre = f.get("name").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
            let loc = f.get("loc").and_then(serde_json::Value::as_str).unwrap_or("");
            let archivo = loc.rsplit_once(':').map(|(a, _)| a.to_owned()).unwrap_or_else(|| loc.to_owned());
            let senal = f.get("señal").and_then(serde_json::Value::as_str).map(str::to_owned);
            filas.push(Fila { nombre, archivo, senal });
        }
    }
    filas
}

struct Homonimo {
    archivos: usize,
    divergente: bool,
}

fn homonimo_de(valor: &serde_json::Value, nombre: &str) -> Option<Homonimo> {
    let grupos = valor.get("homonyms")?.as_array()?;
    for g in grupos {
        if g.get("name").and_then(serde_json::Value::as_str) == Some(nombre) {
            let archivos = g.get("files").and_then(serde_json::Value::as_array).map(|a| a.len()).unwrap_or(0);
            let divergente = g.get("divergent").and_then(serde_json::Value::as_bool).unwrap_or(false);
            return Some(Homonimo { archivos, divergente });
        }
    }
    None
}

struct Asercion {
    etiqueta: String,
    ok: bool,
    detalle: String,
}

fn revisa(cond: bool, etiqueta: &str, detalle: String, out: &mut Vec<Asercion>) {
    out.push(Asercion { etiqueta: etiqueta.to_owned(), ok: cond, detalle });
}

/// Mide un repo sobre una copia temporal de la caché y devuelve sus aserciones.
fn medir_uno(nombre: &str, r: &toml::Value, cache: &Path, bin: &str) -> Result<Vec<Asercion>, String> {
    let mut aserciones: Vec<Asercion> = Vec::new();
    let commit = texto_toml(r, "commit", "HEAD");
    let dir_cache = cache.join(nombre);
    // La medición lee la caché; si falta, se informa (qué falta y cómo
    // prepararlo) en vez de fallar raro.
    if !dir_cache.is_dir() {
        return Err(format!(
            "repo '{nombre}' no está en la caché ({}); corre `regresion --preparar` con red",
            dir_cache.display()
        ));
    }
    let cabeza = git_en(&dir_cache, &["rev-parse", "HEAD"])
        .map(|s| String::from_utf8_lossy(&s.stdout).trim().to_owned())
        .unwrap_or_default();
    if !cabeza.is_empty() && !commit.is_empty() && cabeza != commit && !commit.starts_with(&cabeza) && !cabeza.starts_with(&commit) {
        return Err(format!(
            "repo '{nombre}' en caché trae {cabeza}, el manifiesto fija {commit}; re-prepara con `regresion --preparar`"
        ));
    }
    let tmp = dir_temporal(nombre)?;
    let res = medir_uno_en(nombre, r, &dir_cache, bin, &tmp, &mut aserciones);
    let _ = std::fs::remove_dir_all(&tmp);
    res?;
    Ok(aserciones)
}

fn medir_uno_en(
    nombre: &str,
    r: &toml::Value,
    dir_cache: &Path,
    bin: &str,
    tmp: &Path,
    aserciones: &mut Vec<Asercion>,
) -> Result<(), String> {
    copiar_arbol(dir_cache, tmp)
        .map_err(|e| format!("repo '{nombre}': no se pudo copiar la caché: {e}"))?;
    if let Some(toml_texto) = r.get("toml").and_then(toml::Value::as_str) {
        std::fs::write(tmp.join("mcview.toml"), toml_texto)
            .map_err(|e| format!("repo '{nombre}': no se pudo escribir mcview.toml: {e}"))?;
    } else {
        // El manifiesto no trae toml: se deriva con `mcview --init`.
        let ini = corre(bin, tmp, &["--init"], false)?;
        if !tmp.join("mcview.toml").is_file() {
            return Err(format!("repo '{nombre}': --init no dejó mcview.toml: {ini}"));
        }
    }
    let estado_args = ["--status", "DEAD_CANDIDATE", "--json", "--limit", LIMITE];
    // Determinismo: frío, caliente y sin caché deben dar el mismo stdout.
    // Sin caché no lee ni escribe `.mcview` (`save_derived` sale antes), así
    // que corre a la par de la pasada en frío sobre el mismo árbol: las dos
    // extraen todo y juntas cuestan lo que una.
    let (frio, sin_cache) = std::thread::scope(|s| {
        let otro = s.spawn(|| corre(bin, tmp, &estado_args, true));
        let frio = corre(bin, tmp, &estado_args, false);
        (frio, otro.join().unwrap_or_else(|_| Err("mcview sin caché: el hilo cayó".into())))
    });
    let (frio, sin_cache) = (frio?, sin_cache?);
    let caliente = corre(bin, tmp, &estado_args, false)?;
    revisa(
        frio == caliente && frio == sin_cache,
        "determinismo frío=caliente=MCVIEW_EXTRACT_NO_CACHE=1",
        format!("{} bytes", frio.len()),
        aserciones,
    );
    let valor: serde_json::Value =
        serde_json::from_str(&frio).map_err(|e| format!("repo '{nombre}': JSON ilegible: {e}"))?;
    let filas = filas_estado(&valor);
    let muertos: BTreeSet<&str> = filas.iter().map(|f| f.nombre.as_str()).collect();

    for esperado in lista_toml(r, nombre, "homonimo_divergente")? {
        let sal = corre(bin, tmp, &["--orient", &esperado, "--json"], false)?;
        let v: serde_json::Value =
            serde_json::from_str(&sal).map_err(|e| format!("repo '{nombre}': orient ilegible: {e}"))?;
        match homonimo_de(&v, &esperado) {
            Some(h) => revisa(
                h.divergente,
                &format!("homónimo divergente {esperado}"),
                format!("{} archivos, divergente={}", h.archivos, h.divergente),
                aserciones,
            ),
            None => revisa(false, &format!("homónimo divergente {esperado}"), "sin grupo homónimo".to_owned(), aserciones),
        }
    }
    for esperado in lista_toml(r, nombre, "homonimo_identico")? {
        let sal = corre(bin, tmp, &["--orient", &esperado, "--json"], false)?;
        let v: serde_json::Value =
            serde_json::from_str(&sal).map_err(|e| format!("repo '{nombre}': orient ilegible: {e}"))?;
        match homonimo_de(&v, &esperado) {
            Some(h) => revisa(
                !h.divergente,
                &format!("homónimo no divergente {esperado}"),
                format!("{} archivos, divergente={}", h.archivos, h.divergente),
                aserciones,
            ),
            None => revisa(false, &format!("homónimo no divergente {esperado}"), "sin grupo homónimo".to_owned(), aserciones),
        }
    }
    if let Some(arr) = r.get("homonimo_archivos").and_then(toml::Value::as_array) {
        for e in arr {
            let n = texto_toml(e, "nombre", "");
            let want = e.get("archivos").and_then(toml::Value::as_integer).unwrap_or(-1);
            let div = e.get("divergente").and_then(toml::Value::as_bool).unwrap_or(true);
            if n.is_empty() || want < 0 {
                return Err(format!("repo '{nombre}': homonimo_archivos necesita nombre y archivos"));
            }
            let sal = corre(bin, tmp, &["--orient", &n, "--json"], false)?;
            let v: serde_json::Value =
                serde_json::from_str(&sal).map_err(|e| format!("repo '{nombre}': orient ilegible: {e}"))?;
            match homonimo_de(&v, &n) {
                Some(h) => revisa(
                    h.archivos as i64 == want && h.divergente == div,
                    &format!("homónimo {n} en {want} archivos"),
                    format!("{} archivos, divergente={}", h.archivos, h.divergente),
                    aserciones,
                ),
                None => revisa(false, &format!("homónimo {n} en {want} archivos"), "sin grupo homónimo".to_owned(), aserciones),
            }
        }
    }
    for v in lista_toml(r, nombre, "vivos")? {
        revisa(
            !muertos.contains(v.as_str()),
            &format!("vivo {v}"),
            if muertos.contains(v.as_str()) { "sale DEAD_CANDIDATE".to_owned() } else { "fuera de DEAD".to_owned() },
            aserciones,
        );
    }
    for m in lista_toml(r, nombre, "muertos")? {
        revisa(
            muertos.contains(m.as_str()),
            &format!("DEAD {m}"),
            if muertos.contains(m.as_str()) { "sale DEAD_CANDIDATE".to_owned() } else { "no sale DEAD".to_owned() },
            aserciones,
        );
    }
    let exactos = lista_toml(r, nombre, "muertos_exactos_fuera_tests")?;
    if !exactos.is_empty() {
        let fuera: BTreeSet<&str> = filas
            .iter()
            .filter(|f| !es_test(&f.nombre, &f.archivo))
            .map(|f| f.nombre.as_str())
            .collect();
        let quieren: BTreeSet<&str> = exactos.iter().map(String::as_str).collect();
        let faltan: Vec<&&str> = quieren.difference(&fuera).collect();
        let sobran: Vec<&&str> = fuera.difference(&quieren).collect();
        revisa(
            faltan.is_empty() && sobran.is_empty(),
            "DEAD fuera de tests exactos",
            format!("{} candidatos; faltan={:?} sobran={:?}", fuera.len(), faltan, sobran),
            aserciones,
        );
    }
    if let Some(arr) = r.get("senal").and_then(toml::Value::as_array) {
        for e in arr {
            let n = texto_toml(e, "nombre", "");
            let want = texto_toml(e, "valor", "");
            if n.is_empty() || want.is_empty() {
                return Err(format!("repo '{nombre}': senal necesita nombre y valor"));
            }
            let tiene = filas.iter().find(|f| f.nombre == n).and_then(|f| f.senal.clone()).unwrap_or_default();
            revisa(
                tiene == want,
                &format!("señal {n}={want}"),
                if tiene.is_empty() { "sin señal".to_owned() } else { format!("señal={tiene}") },
                aserciones,
            );
        }
    }
    Ok(())
}

/// Trae a la caché los repos que falten (o con otro commit).
fn preparar(repos: &[toml::Value], cache: &Path) -> i32 {
    let mut pendientes = 0;
    for r in repos {
        let nombre = texto_toml(r, "nombre", "?");
        let url = texto_toml(r, "repo", "");
        let commit = texto_toml(r, "commit", "HEAD");
        if url.is_empty() {
            eprintln!("repo '{nombre}': sin 'repo', nada que preparar");
            pendientes += 1;
            continue;
        }
        let destino = cache.join(&nombre);
        if destino.is_dir() {
            let cabeza = git_en(&destino, &["rev-parse", "HEAD"])
                .map(|s| String::from_utf8_lossy(&s.stdout).trim().to_owned())
                .unwrap_or_default();
            if !cabeza.is_empty() && (cabeza == commit || commit.starts_with(&cabeza) || cabeza.starts_with(&commit)) {
                println!("repo: {nombre} ya está ({cabeza})");
                continue;
            }
            println!("repo: {nombre} trae otro commit ({cabeza}); re-trayendo {commit}");
            let _ = std::fs::remove_dir_all(&destino);
        }
        if std::fs::create_dir_all(&destino).is_err() {
            eprintln!("repo '{nombre}': no se pudo crear {}", destino.display());
            pendientes += 1;
            continue;
        }
        match traer(&url, &commit, &destino) {
            Ok(()) => println!("repo: {nombre} preparado ({commit})"),
            Err(e) => {
                let _ = std::fs::remove_dir_all(&destino);
                eprintln!("repo '{nombre}': {e}");
                pendientes += 1;
            }
        }
    }
    if pendientes > 0 {
        eprintln!("{pendientes} repo(s) sin preparar (falta red o el commit no existe)");
        1
    } else {
        0
    }
}

/// Punto de entrada del subcomando: `regresion <args>`; devuelve el exit code.
pub fn run(args: &[String]) -> i32 {
    let mut manifiesto: Option<String> = None;
    let mut cache_dir: Option<String> = None;
    let mut bin_flag: Option<String> = None;
    let mut preparar_solo = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!("{AYUDA}");
                return 0;
            }
            "--manifiesto" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("regresion: --manifiesto necesita un valor");
                    return 2;
                }
                manifiesto = Some(args[i].clone());
            }
            "--cache-dir" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("regresion: --cache-dir necesita un valor");
                    return 2;
                }
                cache_dir = Some(args[i].clone());
            }
            "--mcview-bin" => {
                i += 1;
                if i >= args.len() {
                    eprintln!("regresion: --mcview-bin necesita un valor");
                    return 2;
                }
                bin_flag = Some(args[i].clone());
            }
            "--preparar" => preparar_solo = true,
            otro if otro.starts_with("--") => {
                eprintln!("regresion: argumento no reconocido: {otro}");
                return 2;
            }
            pos => {
                if manifiesto.is_some() {
                    eprintln!("regresion: argumento no reconocido: {pos}");
                    return 2;
                }
                manifiesto = Some(pos.to_owned());
            }
        }
        i += 1;
    }
    let ruta_manifiesto = manifiesto.unwrap_or_else(|| manifiesto_default().to_string_lossy().into_owned());
    if !Path::new(&ruta_manifiesto).is_file() {
        eprintln!("error: manifiesto no encontrado: {ruta_manifiesto}");
        return 2;
    }
    if Command::new("git")
        .arg("--version")
        .output()
        .map(|s| s.status.success())
        .unwrap_or(false)
        == false
    {
        eprintln!("error: se necesita git");
        return 2;
    }
    let texto = match std::fs::read_to_string(&ruta_manifiesto) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: manifiesto ilegible: {ruta_manifiesto}: {e}");
            return 1;
        }
    };
    let datos: toml::Value = match toml::from_str(&texto) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("error: manifiesto ilegible: {ruta_manifiesto}: {e}");
            return 1;
        }
    };
    let repos: Vec<toml::Value> = match datos.get("repos").and_then(toml::Value::as_array) {
        Some(rs) if !rs.is_empty() => rs.clone(),
        _ => {
            eprintln!("error: manifiesto sin [[repos]]: nada que medir");
            return 1;
        }
    };
    let cache = cache_dir.map(PathBuf::from).unwrap_or_else(cache_default);
    if preparar_solo {
        return preparar(&repos, &cache);
    }
    let bin = match resuelve_bin(bin_flag.as_deref()) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let mut malas = 0;
    let mut buenas = 0;
    println!("binario: {bin} (release)");
    let inicio = std::time::Instant::now();
    // Los repos se miden en paralelo (cada uno en su copia temporal) y se
    // informan en el orden del manifiesto. `MCVIEW_REGRESION_PARALELO` fija
    // cuántos a la vez (defecto 3: la máquina es compartida).
    let paralelo = std::env::var("MCVIEW_REGRESION_PARALELO")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(3);
    let siguiente = std::sync::atomic::AtomicUsize::new(0);
    let resultados: std::sync::Mutex<Vec<Option<(Result<Vec<Asercion>, String>, f64)>>> =
        std::sync::Mutex::new((0..repos.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..paralelo.min(repos.len().max(1)) {
            s.spawn(|| loop {
                let i = siguiente.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(r) = repos.get(i) else { break };
                let nombre = texto_toml(r, "nombre", "?");
                let t0 = std::time::Instant::now();
                let res = medir_uno(&nombre, r, &cache, &bin);
                if let Ok(mut v) = resultados.lock() {
                    v[i] = Some((res, t0.elapsed().as_secs_f64()));
                }
            });
        }
    });
    let resultados = resultados.into_inner().unwrap_or_default();
    for (r, hecho) in repos.iter().zip(resultados) {
        let nombre = texto_toml(r, "nombre", "?");
        println!("repo: {nombre}");
        let (res, segundos) = hecho.unwrap_or_else(|| (Err("no se midió".into()), 0.0));
        match res {
            Ok(lista) => {
                for a in &lista {
                    println!("  [{}] {} ({})", if a.ok { "ok" } else { "FALLA" }, a.etiqueta, a.detalle);
                    if a.ok {
                        buenas += 1;
                    } else {
                        malas += 1;
                    }
                }
                println!(
                    "RESULTADO {nombre} ok={} falla={} ({segundos:.1}s)",
                    lista.iter().filter(|a| a.ok).count(),
                    lista.iter().filter(|a| !a.ok).count(),
                );
            }
            Err(e) => {
                // Repo sin preparar o roto: se informa, no se falla raro.
                println!("  [FALTA] {e}");
                println!("RESULTADO {nombre} ok=0 falla=0 falta=1 ({segundos:.1}s)");
                malas += 1;
            }
        }
    }
    println!("paralelo={paralelo} (MCVIEW_REGRESION_PARALELO)");
    println!(
        "TOTAL ok={buenas} falla={malas} tiempo_total={:.1}s (release {bin})",
        inicio.elapsed().as_secs_f64()
    );
    let (hilos, origen) = util::hilos_hijo("RAYON_NUM_THREADS");
    println!("hilos={hilos} (RAYON_NUM_THREADS {origen})");
    if malas > 0 { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listas_faltantes_vacias() {
        let r: toml::Value = toml::from_str("nombre = \"x\"\n").unwrap();
        assert!(lista_toml(&r, "x", "vivos").unwrap().is_empty());
        assert!(lista_toml(&r, "x", "muertos_exactos_fuera_tests").unwrap().is_empty());
    }

    #[test]
    fn lista_no_texto_falla_claro() {
        let r: toml::Value = toml::from_str("nombre = \"x\"\nvivos = [1]\n").unwrap();
        assert!(lista_toml(&r, "x", "vivos").unwrap_err().contains("debe ser lista"));
    }

    #[test]
    fn filas_estado_parte_loc_en_archivo() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"name": "a", "kind": "function", "loc": "src/b.ts:3", "status": "DEAD_CANDIDATE", "señal": "chequeo"}]"#,
        )
        .unwrap();
        let f = filas_estado(&v);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].archivo, "src/b.ts");
        assert_eq!(f[0].senal.as_deref(), Some("chequeo"));
    }

    #[test]
    fn homonimo_inexistente_da_none() {
        let v: serde_json::Value = serde_json::from_str(r#"{"homonyms": []}"#).unwrap();
        assert!(homonimo_de(&v, "x").is_none());
    }

    #[test]
    fn sin_manifiesto_sale_2() {
        assert_eq!(run(&["--manifiesto".to_owned(), "/no/existe.toml".to_owned()]), 2);
    }

    #[test]
    fn sin_repos_falla_claro() {
        let dir = std::env::temp_dir().join(format!("regresion-vacio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("vacio.toml"), "# sin repos\n").unwrap();
        let codigo = run(&["--manifiesto".to_owned(), dir.join("vacio.toml").to_string_lossy().into_owned()]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(codigo, 1);
    }

    #[test]
    fn repo_sin_cache_se_informa_no_falla_raro() {
        let dir = std::env::temp_dir().join(format!("regresion-falta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("m.toml"),
            "[[repos]]\nnombre = \"x\"\nrepo = \"https://example.invalid/x\"\ncommit = \"abc\"\n",
        )
        .unwrap();
        let cache = dir.join("cache-vacia");
        // Binario ficticio: la medición no llega a ejecutarlo (la caché
        // está vacía) y así el test no compila release.
        let falso_bin = dir.join("mcview-falso");
        std::fs::write(&falso_bin, b"").unwrap();
        let codigo = run(&[
            "--manifiesto".to_owned(),
            dir.join("m.toml").to_string_lossy().into_owned(),
            "--cache-dir".to_owned(),
            cache.to_string_lossy().into_owned(),
            "--mcview-bin".to_owned(),
            falso_bin.to_string_lossy().into_owned(),
        ]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(codigo, 1);
    }

    fn valor_env(cmd: &Command, nombre: &str) -> Option<String> {
        cmd.get_envs()
            .find(|(k, _)| *k == nombre)
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned())
    }

    #[test]
    fn mcview_sin_rayon_en_entorno_recibe_dos() {
        let _candado = util::candado_env();
        let guardado = std::env::var("RAYON_NUM_THREADS").ok();
        std::env::remove_var("RAYON_NUM_THREADS");
        let cmd = comando_mcview("mcview", Path::new("/tmp"), &["--version"], false);
        assert_eq!(valor_env(&cmd, "RAYON_NUM_THREADS").as_deref(), Some("2"));
        match guardado {
            Some(v) => std::env::set_var("RAYON_NUM_THREADS", v),
            None => std::env::remove_var("RAYON_NUM_THREADS"),
        }
    }

    #[test]
    fn cargo_sin_jobs_en_entorno_recibe_dos() {
        let _candado = util::candado_env();
        let guardado = std::env::var("CARGO_BUILD_JOBS").ok();
        std::env::remove_var("CARGO_BUILD_JOBS");
        let cmd = comando_cargo(Path::new("/tmp"));
        let (puestos, origen) = util::hilos_hijo("CARGO_BUILD_JOBS");
        assert_eq!(valor_env(&cmd, "CARGO_BUILD_JOBS").as_deref(), Some("2"));
        assert_eq!((puestos.as_str(), origen), ("2", "por defecto"));
        match guardado {
            Some(v) => std::env::set_var("CARGO_BUILD_JOBS", v),
            None => std::env::remove_var("CARGO_BUILD_JOBS"),
        }
    }

    #[test]
    fn cargo_con_jobs_en_entorno_respeta_valor() {
        let _candado = util::candado_env();
        let guardado = std::env::var("CARGO_BUILD_JOBS").ok();
        std::env::set_var("CARGO_BUILD_JOBS", "6");
        let cmd = comando_cargo(Path::new("/tmp"));
        let (puestos, origen) = util::hilos_hijo("CARGO_BUILD_JOBS");
        assert_eq!(valor_env(&cmd, "CARGO_BUILD_JOBS").as_deref(), Some("6"));
        assert_eq!((puestos.as_str(), origen), ("6", "del entorno"));
        match guardado {
            Some(v) => std::env::set_var("CARGO_BUILD_JOBS", v),
            None => std::env::remove_var("CARGO_BUILD_JOBS"),
        }
    }
}
