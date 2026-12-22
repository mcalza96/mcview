//! Subcomando `oraculo-rust` (T-RUST-19DA): mide cuánto de las llamadas de
//! Rust resuelve mcview contra el compilador como verdad independiente.
//!
//! Uso:
//! ```text
//! cargo run -p xtask -- oraculo-rust [--manifiesto <ruta>] [--crate <nombre>]
//!                                    [--json <ruta>] [--dir-trabajo <dir>] [--conservar]
//! ```
//!
//! Para cada crate del manifiesto congelado (`xtask/oraculo-rust.toml`: crate,
//! commit y features, decididos ANTES de la primera corrida) se hace:
//!
//! 1. se trae el árbol (las entradas `git` a una carpeta temporal fijada al
//!    commit; la entrada `local` es este checkout);
//! 2. se compilan sus paquetes con `cargo rustc -- -Zdump-mir=nll`, que imprime
//!    el MIR con spans de origen: es el oráculo. Se usa `-Zdump-mir` y no
//!    `--emit=mir` porque en estable solo el volcado NLL imprime el span de cada
//!    sentencia, y `RUSTC_BOOTSTRAP=1` porque no hay toolchain nightly instalada
//!    (no se instala ninguna);
//! 3. se leen del MIR los pares (sitio de llamada → definición) y se comparan
//!    con los hechos de mcview del mismo árbol (índice + grafo resuelto), que
//!    dan (sitio → símbolo resuelto);
//! 4. cada llamada del compilador se cuenta una vez: `correcta` (mcview la
//!    resolvió al mismo símbolo), `incorrecta` (la resolvió a otro),
//!    `faltante` (no la resolvió), `ambigua` (la enlazó solo por nombre
//!    compartido, con el destino correcto entre los candidatos débiles) o
//!    `desconocida` (el destino no es una
//!    definición del crate: std, dependencia, despacho dinámico, closure o
//!    desugaring: no hay nada que comparar en el proyecto).
//!
//! Esto SOLO MIDE: no cambia la resolución de llamadas. El oráculo no entra al
//! gate (necesita toolchain y red). El JSON (`--json`) lleva cada discrepancia
//! (incorrecta y faltante) con archivo:línea, lo que dice el compilador y lo
//! que dice mcview; las desconocidas se resumen por causa.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::regresion::raiz_workspace;
use crate::util;

const AYUDA: &str = "\
uso: cargo run -p xtask -- oraculo-rust [--manifiesto <ruta>] [--crate <nombre>]\n\
                                   [--json <ruta>] [--dir-trabajo <dir>] [--conservar]\n\
\n\
Mide las llamadas de Rust que mcview resuelve contra el compilador (MIR),\n\
sobre el manifiesto congelado xtask/oraculo-rust.toml. Solo mide: no entra\n\
al gate (necesita toolchain y red).\n\
\n\
  --manifiesto <ruta>  TOML con [[crates]] (default: xtask/oraculo-rust.toml)\n\
  --crate <nombre>     mide solo esa entrada del manifiesto\n\
  --json <ruta>        escribe el JSON de discrepancias en <ruta>\n\
  --dir-trabajo <dir>  dónde dejar copias y volcados MIR (default: temp del sistema)\n\
  --conservar          no borra el directorio de trabajo al terminar";

const CORRECTA: usize = 0;
const INCORRECTA: usize = 1;
const FALTANTE: usize = 2;
const AMBIGUA: usize = 3;
const DESCONOCIDA: usize = 4;
const ETIQUETAS: [&str; 5] = [
    "correcta",
    "incorrecta",
    "faltante",
    "ambigua",
    "desconocida",
];

// ─────────────────────────── manifiesto ───────────────────────────

/// Una entrada congelada del manifiesto: qué crate se mide, en qué commit y
/// con qué features.
#[derive(Debug, Clone)]
struct Entrada {
    nombre: String,
    /// `local` (este checkout) o `git` (se trae a una carpeta temporal).
    tipo: String,
    commit: String,
    url: Option<String>,
    paquetes: Vec<String>,
    features: Vec<String>,
}

fn textos(v: Option<&toml::Value>, clave: &str) -> Vec<String> {
    match v.and_then(|x| x.get(clave)) {
        Some(toml::Value::Array(items)) => items
            .iter()
            .filter_map(|i| i.as_str().map(str::to_owned))
            .collect(),
        Some(toml::Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

fn leer_manifiesto(ruta: &Path) -> Result<Vec<Entrada>, String> {
    let texto = std::fs::read_to_string(ruta)
        .map_err(|e| format!("no se pudo leer {}: {e}", ruta.display()))?;
    let doc: toml::Value = toml::from_str(&texto)
        .map_err(|e| format!("{}: TOML inválido: {e}", ruta.display()))?;
    let lista = doc
        .get("crates")
        .and_then(|v| v.as_array())
        .ok_or_else(|| format!("{}: falta la lista [[crates]]", ruta.display()))?;
    let mut salida = Vec::new();
    for item in lista {
        let nombre = item
            .get("nombre")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("{}: una entrada [[crates]] no tiene 'nombre'", ruta.display()))?
            .to_owned();
        let tipo = item
            .get("tipo")
            .and_then(|v| v.as_str())
            .unwrap_or("local")
            .to_owned();
        let commit = item
            .get("commit")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("{}: '{nombre}' no declara 'commit'", ruta.display()))?
            .to_owned();
        let mut paquetes = textos(Some(item), "paquetes");
        paquetes.extend(textos(Some(item), "paquete"));
        if paquetes.is_empty() {
            return Err(format!("{}: '{nombre}' no declara 'paquetes'", ruta.display()));
        }
        salida.push(Entrada {
            nombre,
            tipo,
            commit,
            url: item.get("url").and_then(|v| v.as_str()).map(str::to_owned),
            paquetes,
            features: textos(Some(item), "features"),
        });
    }
    Ok(salida)
}

fn manifiesto_default() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("oraculo-rust.toml")
}

// ─────────────────────────── opciones ───────────────────────────

#[derive(Debug)]
struct Opciones {
    manifiesto: PathBuf,
    solo: Option<String>,
    json: Option<PathBuf>,
    dir_trabajo: Option<PathBuf>,
    conservar: bool,
}

fn opciones(args: &[String]) -> Result<Opciones, String> {
    let mut op = Opciones {
        manifiesto: manifiesto_default(),
        solo: None,
        json: None,
        dir_trabajo: None,
        conservar: false,
    };
    let mut i = 0;
    while i < args.len() {
        let valor = |i: usize| {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("{} necesita un valor", args[i]))
        };
        match args[i].as_str() {
            "--manifiesto" => {
                op.manifiesto = PathBuf::from(valor(i)?);
                i += 1;
            }
            "--crate" => {
                op.solo = Some(valor(i)?);
                i += 1;
            }
            "--json" => {
                op.json = Some(PathBuf::from(valor(i)?));
                i += 1;
            }
            "--dir-trabajo" => {
                op.dir_trabajo = Some(PathBuf::from(valor(i)?));
                i += 1;
            }
            "--conservar" => op.conservar = true,
            otro => return Err(format!("argumento desconocido: {otro}\n\n{AYUDA}")),
        }
        i += 1;
    }
    Ok(op)
}

// ─────────────────────────── entrada ───────────────────────────

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--ayuda" || a == "-h") {
        println!("{AYUDA}");
        return 0;
    }
    match correr(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("oraculo-rust: {e}");
            1
        }
    }
}

/// Directorio de trabajo con borrado al salir (salvo `--conservar`): ahí viven
/// el clon externo, sus volcados MIR y los de mcview.
struct Temporal {
    dir: PathBuf,
    conservar: bool,
}

impl Drop for Temporal {
    fn drop(&mut self) {
        if !self.conservar {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

fn correr(args: &[String]) -> Result<(), String> {
    let op = opciones(args)?;
    let entradas = leer_manifiesto(&op.manifiesto)?;
    let seleccionadas: Vec<&Entrada> = entradas
        .iter()
        .filter(|e| op.solo.as_deref().is_none_or(|s| s == e.nombre))
        .collect();
    if seleccionadas.is_empty() {
        return Err(format!(
            "ningún crate del manifiesto {} coincide con {:?}",
            op.manifiesto.display(),
            op.solo
        ));
    }

    let base = op.dir_trabajo.clone().unwrap_or_else(std::env::temp_dir);
    std::fs::create_dir_all(&base)
        .map_err(|e| format!("no se pudo crear {}: {e}", base.display()))?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let dir = base.join(format!(
        "mcview-oraculo-rust-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("no se pudo crear {}: {e}", dir.display()))?;
    // Absoluto: el volcado MIR se pasa a rustc, que corre con el cwd del árbol
    // medido; una ruta relativa se resolvería contra ese árbol y no contra este.
    let dir = std::fs::canonicalize(&dir)
        .map_err(|e| format!("no se pudo resolver {}: {e}", dir.display()))?;
    let _temporal = Temporal {
        dir: dir.clone(),
        conservar: op.conservar,
    };

    // Sin caché en disco: la medición no escribe .mcview dentro de los árboles
    // medidos y dos corridas sobre el mismo árbol leen lo mismo.
    std::env::set_var("MCVIEW_EXTRACT_NO_CACHE", "1");

    let mut filas: Vec<Fila> = Vec::new();
    let mut resumen_json: Vec<serde_json::Value> = Vec::new();
    let mut errores: Vec<String> = Vec::new();
    for entrada in seleccionadas.iter().copied() {
        match medir_entrada(entrada, &dir) {
            Ok((fila, json)) => {
                filas.push(fila);
                resumen_json.push(json);
            }
            Err(e) => errores.push(format!("{}: {e}", entrada.nombre)),
        }
    }

    imprimir_tabla(&filas);
    imprimir_causas(&filas);

    if let Some(ruta) = &op.json {
        let doc = serde_json::json!({
            "version": 1,
            "rustc": version_rustc(),
            "manifiesto": op.manifiesto.display().to_string(),
            "crates": resumen_json,
        });
        let texto = serde_json::to_string_pretty(&doc)
            .map_err(|e| format!("no se pudo serializar el JSON: {e}"))?;
        std::fs::write(ruta, texto)
            .map_err(|e| format!("no se pudo escribir {}: {e}", ruta.display()))?;
        println!("\njson: {}", ruta.display());
    }
    if !op.conservar {
        println!("temporal borrado: {}", dir.display());
    } else {
        println!("temporal conservado: {}", dir.display());
    }

    if errores.is_empty() {
        Ok(())
    } else {
        Err(errores.join("; "))
    }
}

fn version_rustc() -> String {
    Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_else(|| "rustc desconocido".to_owned())
}

// ─────────────────────────── árboles ───────────────────────────

fn git(raiz: &Path, args: &[&str]) -> Result<(), String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(raiz)
        .output()
        .map_err(|e| format!("`git {}` no arrancó: {e}", args.join(" ")))?;
    if out.status.success() {
        return Ok(());
    }
    Err(format!(
        "`git {}` falló en {}: {}",
        args.join(" "),
        raiz.display(),
        String::from_utf8_lossy(&out.stderr).trim()
    ))
}

fn head_git(raiz: &Path) -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(raiz)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Deja el árbol de la entrada listo para medir y devuelve su raíz. Las
/// entradas `git` viven bajo `trabajo` y se borran con él.
fn preparar_arbol(entrada: &Entrada, trabajo: &Path) -> Result<PathBuf, String> {
    match entrada.tipo.as_str() {
        "local" => {
            let raiz = raiz_workspace();
            match head_git(&raiz) {
                Some(head) if !head.starts_with(&entrada.commit) => println!(
                    "aviso: {}: el árbol actual (HEAD {head}) no es el commit congelado ({}); \
                     se mide el árbol actual y MIR y hechos salen del mismo árbol",
                    entrada.nombre, entrada.commit
                ),
                _ => {}
            }
            Ok(raiz)
        }
        "git" => {
            let url = entrada
                .url
                .as_deref()
                .ok_or_else(|| format!("'{}' es tipo git y no declara 'url'", entrada.nombre))?;
            let destino = trabajo.join("repos").join(&entrada.nombre);
            std::fs::create_dir_all(&destino)
                .map_err(|e| format!("no se pudo crear {}: {e}", destino.display()))?;
            git(&destino, &["init", "--quiet"])?;
            git(&destino, &["remote", "add", "origin", url])?;
            git(
                &destino,
                &["fetch", "--quiet", "--depth", "1", "origin", &entrada.commit],
            )
            .map_err(|e| {
                format!("{e}\nno se pudo traer {url} en el commit {}", entrada.commit)
            })?;
            git(&destino, &["checkout", "--quiet", "--detach", "FETCH_HEAD"])?;
            Ok(destino)
        }
        otro => Err(format!("tipo de crate desconocido: '{otro}' (espero local o git)")),
    }
}

// ─────────────────────────── índice de mcview ───────────────────────────

struct Simbolo {
    nombre: String,
    modulo: String,
    tipo: String,
    archivo: String,
}

/// Lo que mcview dice del árbol, en la forma que la comparación consume.
struct Indice {
    /// (archivo, línea) → ids de símbolos a los que mcview resolvió una
    /// referencia en ese sitio (sin las aristas sintéticas, que no son llamadas).
    sitios: BTreeMap<(String, i64), BTreeSet<String>>,
    /// (archivo, línea) → nombre del símbolo que contiene el sitio, para poder
    /// verificar una llamada con `mcview --sequence <origen>`.
    origenes: BTreeMap<(String, i64), String>,
    /// archivos con hechos: un span fuera de este conjunto no se compara.
    archivos: BTreeSet<String>,
    simbolos: BTreeMap<String, Simbolo>,
    /// nombre → ids de símbolos que lo llevan (evita recorrer todos por llamada).
    por_nombre: BTreeMap<String, Vec<String>>,
    /// id de símbolo → dueño del método (grafo, T-RUST-19BF).
    dueno: BTreeMap<String, String>,
    /// id de símbolo → traits de los `impl Trait for Tipo` que lo envuelven.
    rasgos: BTreeMap<String, BTreeSet<String>>,
    /// id de símbolo → destinos que solo alcanza por nombre compartido (aristas
    /// débiles: `edges` menos `strong_edges`). No entran a `sitios`: el grafo
    /// no guarda la línea de las débiles, solo el par símbolo → símbolo.
    debiles: BTreeMap<String, BTreeSet<String>>,
    /// archivo → (línea inicial, línea final, id) de cada símbolo, para
    /// atribuir a un sitio las aristas débiles de su símbolo contenedor.
    rangos: BTreeMap<String, Vec<(i64, i64, String)>>,
}

impl Indice {
    /// Candidatos débiles del sitio: el grafo guarda las aristas débiles por
    /// símbolo, no por línea, así que se toman las del símbolo que la
    /// resolución usa como origen (el primero que contiene la línea en
    /// `by_file`, el más ajustado).
    fn debiles_en(&self, archivo: &str, linea: i64) -> BTreeSet<String> {
        let Some(rangos) = self.rangos.get(archivo) else {
            return BTreeSet::new();
        };
        let contenedor = rangos
            .iter()
            .find(|(ini, fin, _)| *ini <= linea && linea <= *fin);
        contenedor
            .and_then(|(_, _, id)| self.debiles.get(id))
            .cloned()
            .unwrap_or_default()
    }
}

fn construir_indice(raiz: &Path, entrada: &Entrada) -> Result<Indice, String> {
    let cfg_path = raiz.join("mcview.toml");
    if !cfg_path.is_file() {
        // Árbol externo sin config: la mínima que indexa Rust desde la raíz.
        let minimal = format!(
            "[project]\nname = \"{}\"\nroot = \".\"\nlanguage = \"rust\"\n",
            entrada.nombre
        );
        std::fs::write(&cfg_path, minimal)
            .map_err(|e| format!("no se pudo escribir {}: {e}", cfg_path.display()))?;
    }
    let index = mcview_index::Index::open(&cfg_path)?;
    let cfg = index.config().clone();
    let facts = index.facts().clone();
    let grafo = mcview_graph::build(&facts, &cfg);

    let mut sinteticas: BTreeSet<(String, i64, String)> = BTreeSet::new();
    for (origen, lista) in &grafo.synthetic_call_order {
        for (linea, destino) in lista {
            sinteticas.insert((origen.clone(), *linea, destino.clone()));
        }
    }
    let mut sitios: BTreeMap<(String, i64), BTreeSet<String>> = BTreeMap::new();
    let mut origenes: BTreeMap<(String, i64), String> = BTreeMap::new();
    for (origen, lista) in &grafo.call_order {
        // Solo sitios dentro de un símbolo: un sitio de nivel de archivo (un
        // const estático) no tiene archivo propio que comparar con el span.
        let Some(simbolo_origen) = grafo.symbols.get(origen) else {
            continue;
        };
        let archivo = simbolo_origen.file.clone();
        for (linea, destino) in lista {
            if sinteticas.contains(&(origen.clone(), *linea, destino.clone())) {
                continue;
            }
            origenes
                .entry((archivo.clone(), *linea))
                .or_insert_with(|| simbolo_origen.name.clone());
            sitios
                .entry((archivo.clone(), *linea))
                .or_default()
                .insert(destino.clone());
        }
    }
    let simbolos: BTreeMap<String, Simbolo> = grafo
        .symbols
        .iter()
        .map(|(id, s)| {
            (
                id.clone(),
                Simbolo {
                    nombre: s.name.clone(),
                    modulo: grafo.symmod.get(id).cloned().unwrap_or_default(),
                    tipo: s.kind.clone(),
                    archivo: s.file.clone(),
                },
            )
        })
        .collect();
    let mut por_nombre: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, s) in &simbolos {
        por_nombre.entry(s.nombre.clone()).or_default().push(id.clone());
    }
    // Aristas débiles por símbolo: las que no están en `strong_edges`. Es la
    // única granularidad que el grafo guarda (no hay línea para ellas).
    let mut debiles: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (origen, destinos) in &grafo.edges {
        let firmes = grafo.strong_edges.get(origen);
        let solo_debiles: BTreeSet<String> = destinos
            .iter()
            .filter(|d| !firmes.is_some_and(|f| f.contains(*d)))
            .cloned()
            .collect();
        if !solo_debiles.is_empty() {
            debiles.insert(origen.clone(), solo_debiles);
        }
    }
    let mut rangos: BTreeMap<String, Vec<(i64, i64, String)>> = BTreeMap::new();
    for (archivo, ids) in &grafo.by_file {
        for id in ids {
            if let Some(s) = grafo.symbols.get(id) {
                rangos
                    .entry(archivo.clone())
                    .or_default()
                    .push((s.line, s.end.max(s.line), id.clone()));
            }
        }
    }
    println!(
        "índice de {}: {} archivos con hechos, {} símbolos, {} sitios resueltos",
        entrada.nombre,
        facts.len(),
        grafo.symbols.len(),
        sitios.len()
    );
    Ok(Indice {
        sitios,
        origenes,
        archivos: facts.keys().cloned().collect(),
        simbolos,
        por_nombre,
        dueno: grafo.dueno.clone(),
        rasgos: grafo.impl_traits.clone(),
        debiles,
        rangos,
    })
}

// ─────────────────────────── compilación ───────────────────────────

enum Objetivo {
    Lib,
    Bin(String),
}

/// El target de cargo que se compila para `paquete` (lib si existe, si no el
/// primer bin) y su `src_path`: de ahí sale la raíz de módulo de mcview.
fn objetivo_cargo(raiz: &Path, paquete: &str) -> Result<(Objetivo, String), String> {
    let out = Command::new("cargo")
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(raiz)
        .output()
        .map_err(|e| format!("no arrancó `cargo metadata`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "`cargo metadata` falló en {}: {}",
            raiz.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let doc: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("`cargo metadata` no devolvió JSON: {e}"))?;
    let paquetes = doc
        .get("packages")
        .and_then(|p| p.as_array())
        .ok_or("`cargo metadata`: sin packages")?;
    let p = paquetes
        .iter()
        .find(|p| p.get("name").and_then(|n| n.as_str()) == Some(paquete))
        .ok_or_else(|| format!("el paquete '{paquete}' no está en {}", raiz.display()))?;
    let targets = p
        .get("targets")
        .and_then(|t| t.as_array())
        .ok_or("`cargo metadata`: paquete sin targets")?;
    let src = |t: &serde_json::Value| {
        t.get("src_path")
            .and_then(|s| s.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let es = |t: &serde_json::Value, k: &str| {
        t.get("kind")
            .and_then(|v| v.as_array())
            .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(k)))
    };
    if let Some(t) = targets
        .iter()
        .find(|t| es(t, "lib") || es(t, "rlib") || es(t, "proc-macro"))
    {
        return Ok((Objetivo::Lib, src(t)));
    }
    if let Some(t) = targets.iter().find(|t| es(t, "bin")) {
        let nombre = t
            .get("name")
            .and_then(|s| s.as_str())
            .unwrap_or(paquete)
            .to_owned();
        return Ok((Objetivo::Bin(nombre), src(t)));
    }
    Err(format!("'{paquete}' no tiene target lib ni bin"))
}

/// La raíz de módulo que mcview antepone a las rutas de un archivo:
/// `crates/cli/src/main.rs` → `cli`, `regex-syntax/src/lib.rs` →
/// `regex_syntax`, `src/lib.rs` → `` (sin crate). Es la regla
/// `crate_dir_of_rel` del extractor vista desde el `src_path` del target,
/// siempre relativo a la raíz del repo: dónde esté clonado no cambia nada.
fn prefijo_de_modulo(raiz: &Path, src: &Path) -> String {
    let Some(rel) = relativo_a(raiz, src) else {
        return String::new();
    };
    let partes: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if let Some(i) = partes.iter().position(|p| p == "src") {
        if i > 0 {
            return partes[i - 1].replace('-', "_");
        }
    }
    String::new()
}

/// `ruta` relativa a `raiz`: primero textual; si no cuelga (raíz no canónica,
/// enlaces como `/var` → `/private/var` en macOS), se reintenta canonicalizando.
fn relativo_a(raiz: &Path, ruta: &Path) -> Option<PathBuf> {
    ruta.strip_prefix(raiz)
        .ok()
        .map(Path::to_path_buf)
        .or_else(|| {
            let r = raiz.canonicalize().ok()?;
            let p = ruta.canonicalize().ok()?;
            p.strip_prefix(&r).ok().map(Path::to_path_buf)
        })
}

/// Directorio de fuentes del paquete: el `src` del `src_path` relativo a la
/// raíz del repo (`crates/facts/src/lib.rs` → `crates/facts/src`,
/// `regex-syntax/src/lib.rs` → `regex-syntax/src`). Ahí se leen los traits
/// declarados por el crate medido. Anclado a la raíz, no a la ruta absoluta:
/// un repo clonado bajo `~/src` no mete `src` ajenos.
fn raiz_de_fuentes(raiz: &Path, src: &Path) -> PathBuf {
    let Some(rel) = relativo_a(raiz, src) else {
        // Sin raíz conocida, el directorio del target es lo único seguro.
        return src.parent().map(Path::to_path_buf).unwrap_or_default();
    };
    let mut out = raiz.to_path_buf();
    for c in rel.components() {
        out.push(c.as_os_str());
        if c.as_os_str() == "src" {
            return out;
        }
    }
    src.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Compila `paquete` con volcado MIR en `dump`. Primero limpia el paquete para
/// que cargo no diga «Fresh» y no haya volcado.
fn compilar(
    raiz: &Path,
    paquete: &str,
    objetivo: &Objetivo,
    features: &[String],
    dump: &Path,
    target_dir: Option<&Path>,
) -> Result<(), String> {
    let mut limpiar = Command::new("cargo");
    limpiar.args(["clean", "-p", paquete]);
    if let Some(t) = target_dir {
        limpiar.arg("--target-dir").arg(t);
    }
    limpiar.current_dir(raiz);
    let estado = limpiar
        .status()
        .map_err(|e| format!("no arrancó `cargo clean`: {e}"))?;
    if !estado.success() {
        return Err(format!("`cargo clean -p {paquete}` falló"));
    }

    let mut cmd = Command::new("cargo");
    cmd.args(["rustc", "-p", paquete]);
    match objetivo {
        Objetivo::Lib => {
            cmd.arg("--lib");
        }
        Objetivo::Bin(nombre) => {
            cmd.args(["--bin", nombre]);
        }
    }
    if !features.is_empty() {
        cmd.arg("--features").arg(features.join(","));
    }
    if let Some(t) = target_dir {
        cmd.arg("--target-dir").arg(t);
    }
    cmd.arg("--");
    cmd.arg("-Zdump-mir=nll");
    cmd.arg(format!("-Zdump-mir-dir={}", dump.display()));
    cmd.env("RUSTC_BOOTSTRAP", "1");
    util::aplica_hilos(&mut cmd, "CARGO_BUILD_JOBS");
    cmd.current_dir(raiz);
    let out = cmd
        .output()
        .map_err(|e| format!("no arrancó `cargo rustc`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "`cargo rustc -p {paquete}` falló:\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

// ─────────────────────────── lectura del MIR ───────────────────────────

fn normaliza(ruta: &str) -> String {
    ruta.replace('\\', "/")
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Span {
    archivo: String,
    linea: i64,
    columna: i64,
}

/// `src/a.rs:2:31: 2:37` → archivo, línea y columna de inicio. Se corta desde
/// la derecha (los 4 números finales), así una ruta con `:` (unidad `C:` en
/// Windows) no se confunde con los campos del span.
fn span_de(texto: &str) -> Option<Span> {
    let partes: Vec<&str> = texto.trim().split(':').collect();
    if partes.len() < 5 {
        return None;
    }
    let n = partes.len();
    let mut nums = [0i64; 4];
    for i in 0..4 {
        nums[3 - i] = partes[n - 1 - i].trim().parse().ok()?;
    }
    Some(Span {
        archivo: normaliza(&partes[..n - 4].join(":")),
        linea: nums[0],
        columna: nums[1],
    })
}

/// Una llamada leída de una línea del volcado NLL (una entrada por sitio y
/// nombre: las instancias monomorfizadas del mismo sitio se juntan).
#[derive(Debug, Clone)]
struct Llamada {
    archivo: String,
    linea: i64,
    columna: i64,
    /// Los callees vistos en ese sitio (una misma llamada se repite por
    /// instancia con tipos concretos distintos).
    callees: BTreeSet<String>,
}

/// El paréntesis que abre la lista de argumentos: el que cierra al último `)`
/// de `expr`. Los operandos pueden traer paréntesis anidados.
fn parentesis_de_args(expr: &str) -> Option<usize> {
    if !expr.ends_with(')') {
        return None;
    }
    let mut prof = 0i32;
    for (i, b) in expr.bytes().enumerate().rev() {
        match b {
            b')' => prof += 1,
            b'(' => {
                prof -= 1;
                if prof == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Una línea del volcado que sea un terminador `Call` con span de origen.
/// Quedan fuera `assert` (terminador Assert) y `drop` (pegamento del
/// compilador, no una llamada escrita).
fn llamada_de_linea(linea: &str) -> Option<Llamada> {
    let texto = linea.trim();
    if !texto.contains("-> [return:") {
        return None;
    }
    let izquierda = texto.split("-> [return:").next()?.trim();
    if izquierda.starts_with("assert(") {
        return None;
    }
    let expr = if izquierda.starts_with('_') {
        izquierda
            .split_once(" = ")
            .map(|(_, r)| r.trim())
            .unwrap_or(izquierda)
    } else {
        izquierda
    };
    let abre = parentesis_de_args(expr)?;
    let callee = expr[..abre].trim();
    if callee.is_empty() || callee == "drop" || callee == "assert" {
        return None;
    }
    let comentario = texto.rsplit(" at ").next()?;
    let span = span_de(comentario)?;
    Some(Llamada {
        archivo: span.archivo,
        linea: span.linea,
        columna: span.columna,
        callees: [callee.to_owned()].into(),
    })
}

fn archivos_mir(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut pila = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                pila.push(p);
            } else if p.extension().and_then(|x| x.to_str()) == Some("mir")
                && p.to_string_lossy().contains(".nll.")
            {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Una definición vista en una cabecera del volcado.
#[derive(Debug)]
struct DefCrudo {
    nombre: String,
    /// Para `…<impl at archivo:línea:…>::m`: dónde está el `impl` en la fuente.
    impl_en: Option<(String, i64)>,
}

/// Definiciones locales del crate, vistas en las cabeceras del volcado: son
/// la verdad del compilador sobre qué destinos viven en este mismo crate (no
/// se deduce de lo que mcview ya sabe resolver).
#[derive(Debug, Default)]
struct Defs {
    /// Rutas completas de funciones libres (`a::uno`, `main`).
    caminos: BTreeSet<String>,
    /// Nombre → tipos que lo declaran como método (`Parser::new` → Parser).
    propietarios: BTreeMap<String, BTreeSet<String>>,
    /// Nombre → traits que lo declaran (`<P as ParserI>::error` → ParserI).
    rasgos_de: BTreeMap<String, BTreeSet<String>>,
    /// Pares (trait, tipo) con `impl` escrito en este crate: un trait
    /// implementado acá no vuelve local a un método del mismo trait sobre un
    /// tipo ajeno (`char::from` aunque `impl From<char> for Literal` exista).
    pares: BTreeSet<(String, String)>,
    /// Traits declarados en las fuentes del crate: el método de un trait
    /// propio se define acá aunque el receptor sea un parámetro genérico,
    /// `Self` o un tipo asociado (`<I as Interval>::upper`).
    rasgos_locales: BTreeSet<String>,
    crudos: Vec<DefCrudo>,
}

/// Si la cabecera es de un `impl`, dónde está el `impl` en la fuente
/// (`<impl at archivo:línea:col: línea:col>`), también con prefijo de módulo.
fn ubicacion_impl(def: &str) -> Option<(String, i64)> {
    let i = def.find("<impl at ")?;
    let resto = &def[i + "<impl at ".len()..];
    let fin = resto.find('>')?;
    let span = span_de(&resto[..fin])?;
    Some((span.archivo, span.linea))
}

/// Tipo y trait de una línea `impl<…> Trait for Tipo { …` (o `impl Tipo`).
fn parsea_impl(texto: &str) -> (Option<String>, Option<String>) {
    let Some(i) = texto.find("impl") else {
        return (None, None);
    };
    let mut resto = texto[i + 4..].trim_start();
    if let Some(interior) = resto.strip_prefix('<') {
        if let Some(fin) = cierra_angulo(interior) {
            resto = interior[fin + 1..].trim_start();
        }
    }
    let resto = resto.split('{').next().unwrap_or(resto);
    let resto = resto.split(" where ").next().unwrap_or(resto);
    match fuera_de_angulos(resto, " for ") {
        Some(j) => {
            let rasgo = tipo_simple(&resto[..j]);
            let tipo = tipo_simple(&resto[j + 5..]);
            (
                (!tipo.is_empty()).then_some(tipo),
                (!rasgo.is_empty()).then_some(rasgo),
            )
        }
        None => {
            let tipo = tipo_simple(resto);
            ((!tipo.is_empty()).then_some(tipo), None)
        }
    }
}

/// Nombre de un tipo o trait declarado en la línea (`pub struct State {` →
/// State): la ubicación de un `impl` derivado apunta al ítem que lo declara,
/// no a un `impl` escrito.
fn declara_tipo(texto: &str) -> Option<String> {
    for clave in ["struct", "enum", "union", "trait", "type"] {
        let mut desde = 0;
        while let Some(i) = texto[desde..].find(clave) {
            let i = desde + i;
            let antes_ok = texto[..i]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_');
            let resto = &texto[i + clave.len()..];
            let tras_ok = resto.chars().next().is_some_and(char::is_whitespace);
            if antes_ok && tras_ok {
                let nombre: String = resto
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if nombre.chars().next().is_some_and(char::is_uppercase) {
                    return Some(nombre);
                }
            }
            desde = i + clave.len();
        }
    }
    None
}

/// Nombre de un trait declarado en la línea (`pub trait Visitor<'v> {` →
/// Visitor). Un comentario no declara: `// trait Iterator` no cuenta.
fn declara_rasgo(texto: &str) -> Option<String> {
    let linea = texto.split("//").next().unwrap_or("");
    let mut desde = 0;
    while let Some(i) = linea[desde..].find("trait") {
        let i = desde + i;
        let antes_ok = linea[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_');
        let resto = &linea[i + "trait".len()..];
        let tras_ok = resto.chars().next().is_some_and(char::is_whitespace);
        if antes_ok && tras_ok {
            let nombre: String = resto
                .trim_start()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if nombre.chars().next().is_some_and(char::is_uppercase) {
                return Some(nombre);
            }
        }
        desde = i + "trait".len();
    }
    None
}

/// El texto con comentarios y literales de cadena/carácter en blanco (los
/// saltos de línea se conservan): un `trait` escrito ahí no es una declaración
/// del crate. Reconoce `//`, `/* */` anidados, `"…"` con escapes,
/// `r"…"`/`r#"…"#` y `'x'`/`'\n'`.
fn codigo_visible(texto: &str) -> String {
    let c: Vec<char> = texto.chars().collect();
    let mut out = String::with_capacity(texto.len());
    let mut i = 0;
    while i < c.len() {
        let actual = c[i];
        let siguiente = c.get(i + 1).copied();
        if actual == '/' && siguiente == Some('/') {
            while i < c.len() && c[i] != '\n' {
                out.push(' ');
                i += 1;
            }
        } else if actual == '/' && siguiente == Some('*') {
            let mut nivel = 0;
            while i < c.len() {
                match (c[i], c.get(i + 1).copied()) {
                    ('/', Some('*')) => {
                        nivel += 1;
                        out.push_str("  ");
                        i += 2;
                    }
                    ('*', Some('/')) => {
                        nivel -= 1;
                        out.push_str("  ");
                        i += 2;
                        if nivel == 0 {
                            break;
                        }
                    }
                    (x, _) => {
                        out.push(if x == '\n' { '\n' } else { ' ' });
                        i += 1;
                    }
                }
            }
        } else if let Some(hashes) = inicio_crudo(&c, i) {
            while c[i] != '"' {
                out.push(' ');
                i += 1;
            }
            out.push(' ');
            i += 1;
            while i < c.len() {
                let x = c[i];
                if x == '"' && (0..hashes).all(|k| c.get(i + 1 + k) == Some(&'#')) {
                    for _ in 0..=hashes {
                        out.push(' ');
                    }
                    i += 1 + hashes;
                    break;
                }
                out.push(if x == '\n' { '\n' } else { ' ' });
                i += 1;
            }
        } else if actual == '"' {
            out.push(' ');
            i += 1;
            while i < c.len() {
                let x = c[i];
                if x == '\\' {
                    out.push_str("  ");
                    i += 2;
                    continue;
                }
                out.push(if x == '\n' { '\n' } else { ' ' });
                i += 1;
                if x == '"' {
                    break;
                }
            }
        } else if actual == '\'' {
            let fin = match c.get(i + 1) {
                Some('\\') => Some(i + 3),
                Some(_) if c.get(i + 2) == Some(&'\'') => Some(i + 2),
                _ => None,
            }
            .filter(|&f| c.get(f) == Some(&'\''));
            match fin {
                Some(f) => {
                    for x in &c[i..=f] {
                        out.push(if *x == '\n' { '\n' } else { ' ' });
                    }
                    i = f + 1;
                }
                None => {
                    out.push(actual);
                    i += 1;
                }
            }
        } else {
            out.push(actual);
            i += 1;
        }
    }
    out
}

/// Si en `i` empieza una cadena cruda (`r"`, `r#"`, `br"`, …), cuántos `#`
/// lleva. `r#ident` es un identificador crudo, no una cadena.
fn inicio_crudo(c: &[char], i: usize) -> Option<usize> {
    let mut j = i;
    if c.get(j) == Some(&'b') && c.get(j + 1) == Some(&'r') {
        j += 2;
    } else if c.get(j) == Some(&'r') {
        j += 1;
    } else {
        return None;
    }
    let mut hashes = 0;
    while c.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    (c.get(j) == Some(&'"')).then_some(hashes)
}

/// Traits declarados en las fuentes del crate (los `.rs` bajo `dir`). Es la
/// declaración escrita, no una inferencia de mcview: un método de un trait
/// propio es una definición de este crate.
fn rasgos_de_fuentes(dir: &Path) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut pila = vec![dir.to_path_buf()];
    while let Some(d) = pila.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                pila.push(p);
            } else if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                let Ok(texto) = std::fs::read_to_string(&p) else {
                    continue;
                };
                for linea in codigo_visible(&texto).lines() {
                    if let Some(nombre) = declara_rasgo(linea) {
                        out.insert(nombre);
                    }
                }
            }
        }
    }
    out
}

impl Defs {
    fn agrega(&mut self, def: &str) {
        let nombre = nombre_final(def);
        if nombre.is_empty() {
            return;
        }
        let impl_en = ubicacion_impl(def);
        if impl_en.is_some() {
            self.crudos.push(DefCrudo { nombre, impl_en });
            return;
        }
        self.caminos.insert(sin_genericos(def));
        if let Some(rasgo) = penultimo_segmento(def) {
            self.rasgos_de.entry(nombre).or_default().insert(rasgo);
        }
    }

    /// Completa los `impl` leyendo su línea en la fuente: el receptor y el
    /// trait no se ven en la cabecera del MIR (`<impl at …>::m`). `fuentes_crate`
    /// es el directorio de fuentes del paquete medido, para los traits declarados.
    fn cerrar(&mut self, raiz: &Path, fuentes_crate: &Path) {
        let mut fuentes: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for crudo in std::mem::take(&mut self.crudos) {
            let mut tipos = BTreeSet::new();
            let mut rasgo = None;
            if let Some((archivo, linea)) = &crudo.impl_en {
                let lineas = fuentes.entry(archivo.clone()).or_insert_with(|| {
                    std::fs::read_to_string(raiz.join(archivo))
                        .map(|t| t.lines().map(str::to_owned).collect())
                        .unwrap_or_default()
                });
                let desde = (*linea as usize).saturating_sub(1);
                // Hasta la primera `{` (o 40 líneas): la cabecera de un impl
                // puede venir partida y el tipo es la única fuente del dueño.
                let mut texto = String::new();
                for l in lineas.iter().skip(desde).take(40) {
                    texto.push_str(l);
                    texto.push(' ');
                    if l.contains('{') {
                        break;
                    }
                }
                let (tipo, tr) = parsea_impl(&texto);
                let tipo = tipo.or_else(|| declara_tipo(&texto));
                if let (Some(t), Some(r)) = (&tipo, &tr) {
                    self.pares.insert((r.clone(), t.clone()));
                }
                tipos.extend(tipo);
                rasgo = tr;
            }
            if !tipos.is_empty() {
                self.propietarios
                    .entry(crudo.nombre.clone())
                    .or_default()
                    .extend(tipos);
            }
            if let Some(r) = rasgo {
                self.rasgos_de.entry(crudo.nombre).or_default().insert(r);
            }
        }
        self.rasgos_locales.extend(rasgos_de_fuentes(fuentes_crate));
    }

    /// ¿El par (trait, tipo) tiene un `impl` escrito en este crate? Un trait
    /// implementado acá no hace local a un método de un tipo ajeno.
    fn par_local(&self, rasgo: &str, tipo: &str) -> bool {
        self.pares.contains(&(rasgo.to_owned(), tipo.to_owned()))
    }

    /// ¿El trait está declarado en este crate? Vale con cualquier receptor
    /// (genérico, `Self`, tipo asociado): el método se define acá.
    fn rasgo_local(&self, rasgo: &str) -> bool {
        !rasgo.is_empty() && self.rasgos_locales.contains(rasgo)
    }
}

/// Lee todos los volcados NLL de `dir`: llamadas únicas por (sitio, forma) y
/// las definiciones locales del crate (`fuentes_crate`: sus fuentes).
fn leer_dumps(dir: &Path, raiz: &Path, fuentes_crate: &Path) -> Result<(Vec<Llamada>, Defs), String> {
    let mut por_sitio: BTreeMap<(String, i64, i64, String), Llamada> = BTreeMap::new();
    let mut defs = Defs::default();
    let mut leidos = 0usize;
    for ruta in archivos_mir(dir) {
        let Ok(texto) = std::fs::read_to_string(&ruta) else {
            continue;
        };
        let Some(cabecera) = texto.lines().next() else {
            continue;
        };
        let Some(resto) = cabecera.strip_prefix("// MIR for `") else {
            continue;
        };
        let Some((def, _)) = resto.split_once('`') else {
            continue;
        };
        defs.agrega(def);
        leidos += 1;
        for linea in texto.lines() {
            let Some(llamada) = llamada_de_linea(linea) else {
                continue;
            };
            let huella = llamada
                .callees
                .iter()
                .map(|c| clave_de(c).huella())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .next()
                .unwrap_or_default();
            let clave = (
                llamada.archivo.clone(),
                llamada.linea,
                llamada.columna,
                huella,
            );
            por_sitio
                .entry(clave)
                .or_insert(llamada.clone())
                .callees
                .extend(llamada.callees);
        }
    }
    println!("  {leidos} cuerpos MIR leídos");
    defs.cerrar(raiz, fuentes_crate);
    Ok((por_sitio.into_values().collect(), defs))
}

// ─────────────────────────── claves de callee ───────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Forma {
    Directa,
    Trait,
    Closure,
    Indirecta,
}

impl Forma {
    fn nombre(self) -> &'static str {
        match self {
            Forma::Directa => "directa",
            Forma::Trait => "trait",
            Forma::Closure => "closure",
            Forma::Indirecta => "indirecta",
        }
    }
}

/// El callee normalizado: sin argumentos genéricos concretos (la forma, no la
/// instancia), para que el mismo sitio no cuente dos veces por monomorfismo.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Clave {
    forma: Forma,
    nombre: String,
    /// Ruta del módulo/tipo antes del nombre (`a::uno` → [`a`], `T::m` → [`T`]).
    prefijo: Vec<String>,
    dueno: String,
    rasgo: String,
    genericos: bool,
}

impl Clave {
    fn huella(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}",
            self.forma.nombre(),
            self.nombre,
            self.prefijo.join("::"),
            self.dueno,
            self.rasgo
        )
    }
}

/// Índice del `>` que cierra al primer `<` (el `<` inicial ya no está en `s`).
fn cierra_angulo(s: &str) -> Option<usize> {
    let mut prof = 1i32;
    for (i, c) in s.char_indices() {
        match c {
            '<' => prof += 1,
            '>' => {
                prof -= 1;
                if prof == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Posición de `aguja` fuera de cualquier `<...>`.
fn fuera_de_angulos(s: &str, aguja: &str) -> Option<usize> {
    let mut prof = 0i32;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'<' => prof += 1,
            b'>' => prof -= 1,
            _ if prof == 0 && s[i..].starts_with(aguja) => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Segmentos de una ruta, cortando solo en los `::` de nivel 0 y descartando
/// los grupos genéricos (`Argument::<'_>::new` → [`Argument`, `new`]).
fn segmentos(s: &str) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut genericos = false;
    let mut actual = String::new();
    // Un segmento con argumentos genéricos pegados (`Pila<u32>`) cuenta como
    // genérico y viaja sin ellos: la forma, no la instancia.
    fn cerrar(out: &mut Vec<String>, actual: &mut String, genericos: &mut bool) {
        if actual.starts_with('<') {
            *genericos = true;
        } else if !actual.is_empty() {
            if actual.contains('<') {
                *genericos = true;
            }
            out.push(actual.split('<').next().unwrap_or("").to_owned());
        }
        actual.clear();
    }
    let mut prof = 0i32;
    let mut iter = s.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        match c {
            '<' => {
                prof += 1;
                actual.push(c);
            }
            '>' => {
                prof -= 1;
                actual.push(c);
            }
            ':' if prof == 0 && s[i..].starts_with("::") => {
                cerrar(&mut out, &mut actual, &mut genericos);
                iter.next();
            }
            _ => actual.push(c),
        }
    }
    cerrar(&mut out, &mut actual, &mut genericos);
    (out, genericos)
}

/// Toma la parte antes de los genéricos: `Vec<u32>` → `Vec`, `&mut T` → `T`.
fn tipo_simple(s: &str) -> String {
    let mut limpio = String::new();
    let mut prof = 0i32;
    for c in s.chars() {
        match c {
            '<' => prof += 1,
            '>' => prof -= 1,
            _ if prof == 0 => limpio.push(c),
            _ => {}
        }
    }
    let ultimo = limpio.split("::").last().unwrap_or("").trim();
    let mut t = ultimo.trim_start_matches('&').trim();
    for _ in 0..4 {
        let antes = t;
        t = t.strip_prefix("mut ").unwrap_or(t);
        if let Some(r) = t.strip_prefix("dyn ") {
            t = r;
        }
        // lifetime: 'a
        if let Some(r) = t.strip_prefix('\'') {
            let resto = r.split_once(' ').map(|(_, x)| x).unwrap_or("");
            if !resto.is_empty() {
                t = resto;
            }
        }
        if t == antes {
            break;
        }
    }
    t.trim().to_owned()
}

/// Normaliza un callee del MIR a su forma.
fn clave_de(texto: &str) -> Clave {
    let t = texto.trim();
    let vacia = |forma: Forma, nombre: String| Clave {
        forma,
        nombre,
        prefijo: Vec::new(),
        dueno: String::new(),
        rasgo: String::new(),
        genericos: false,
    };
    if t.starts_with("copy ") || t.starts_with("move ") || t.starts_with('(') {
        return vacia(Forma::Indirecta, t.to_owned());
    }
    if let Some(resto) = t.strip_prefix('<') {
        if let Some(fin) = cierra_angulo(resto) {
            let interior = &resto[..fin];
            let tras = resto[fin + 1..].trim_start_matches("::");
            let (segs, genericos) = segmentos(tras);
            let nombre = segs.first().cloned().unwrap_or_default();
            if interior.contains("closure@") {
                let mut c = vacia(Forma::Closure, nombre);
                c.genericos = genericos;
                return c;
            }
            let mut c = Clave {
                forma: Forma::Trait,
                nombre,
                prefijo: Vec::new(),
                dueno: String::new(),
                rasgo: String::new(),
                genericos,
            };
            if let Some(i) = fuera_de_angulos(interior, " as ") {
                c.dueno = tipo_simple(&interior[..i]);
                c.rasgo = tipo_simple(&interior[i + 4..]);
            } else {
                c.dueno = tipo_simple(interior);
            }
            return c;
        }
    }
    let (segs, genericos) = segmentos(t);
    let nombre = segs.last().cloned().unwrap_or_default();
    let prefijo = if segs.is_empty() {
        Vec::new()
    } else {
        segs[..segs.len() - 1].to_vec()
    };
    if nombre.starts_with("{closure") || nombre.contains("closure@") {
        let mut c = vacia(Forma::Closure, nombre);
        c.genericos = genericos;
        return c;
    }
    Clave {
        forma: Forma::Directa,
        nombre,
        prefijo,
        dueno: String::new(),
        rasgo: String::new(),
        genericos,
    }
}

fn nombre_final(def: &str) -> String {
    let (segs, _) = segmentos(def);
    segs.last().cloned().unwrap_or_default()
}

fn sin_genericos(def: &str) -> String {
    let (segs, _) = segmentos(def);
    segs.join("::")
}

/// El segmento anterior al nombre en una ruta de definición, si empieza con
/// mayúscula (parece un trait o un tipo): `ParserI::bump` → ParserI.
fn penultimo_segmento(def: &str) -> Option<String> {
    let (segs, _) = segmentos(def);
    let n = segs.len();
    if n >= 2 {
        let s = &segs[n - 2];
        if s.chars().next().is_some_and(char::is_uppercase) {
            return Some(s.clone());
        }
    }
    None
}

/// ¿La definición que llama el compilador vive en este mismo crate?
fn es_local(clave: &Clave, defs: &Defs) -> bool {
    match clave.forma {
        Forma::Closure | Forma::Indirecta => false,
        Forma::Trait => {
            defs.propietarios
                .get(&clave.nombre)
                .is_some_and(|s| s.contains(&clave.dueno))
                || defs.par_local(&clave.rasgo, &clave.dueno)
                || defs.rasgo_local(&clave.rasgo)
        }
        Forma::Directa => {
            let camino = clave
                .prefijo
                .iter()
                .cloned()
                .chain(std::iter::once(clave.nombre.clone()))
                .collect::<Vec<_>>()
                .join("::");
            if defs.caminos.contains(&camino) {
                return true;
            }
            clave.prefijo.last().is_some_and(|ult| {
                defs.propietarios
                    .get(&clave.nombre)
                    .is_some_and(|s| s.contains(ult))
                    || defs
                        .rasgos_de
                        .get(&clave.nombre)
                        .is_some_and(|s| s.contains(ult))
            })
        }
    }
}

// ─────────────────────────── comparación ───────────────────────────

fn modulo_esperado(prefijo_crate: &str, camino: &[String]) -> String {
    let cola = camino.join("::");
    match (prefijo_crate.is_empty(), cola.is_empty()) {
        (true, _) => cola,
        (false, true) => prefijo_crate.to_owned(),
        (false, false) => format!("{prefijo_crate}::{cola}"),
    }
}

/// Los símbolos de mcview que una llamada del compilador podría estar
/// apuntando: mismo nombre y mismo módulo/dueño/trait. Si no hay ninguno y el
/// nombre es único entre las funciones del crate, ese único.
fn esperados(
    clave: &Clave,
    idx: &Indice,
    prefijo_crate: &str,
    archivo: &str,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let vacio = Vec::new();
    let mismos: &Vec<String> = idx.por_nombre.get(&clave.nombre).unwrap_or(&vacio);
    for id in mismos {
        let Some(s) = idx.simbolos.get(id) else {
            continue;
        };
        let mut ok = false;
        if clave.forma == Forma::Trait {
            if idx.dueno.get(id).is_some_and(|d| *d == clave.dueno) {
                ok = true;
            }
            if !clave.rasgo.is_empty()
                && idx
                    .rasgos
                    .get(id)
                    .is_some_and(|r| r.contains(&clave.rasgo))
            {
                ok = true;
            }
        } else if let Some(ult) = clave.prefijo.last() {
            if idx.dueno.get(id).is_some_and(|d| d == ult) {
                ok = true;
            }
            if idx.rasgos.get(id).is_some_and(|r| r.contains(ult)) {
                ok = true;
            }
            if s.modulo == modulo_esperado(prefijo_crate, &clave.prefijo) {
                ok = true;
            }
        } else if s.modulo == prefijo_crate {
            ok = true;
        }
        if ok {
            out.insert(id.clone());
        }
    }
    if out.is_empty() {
        // Mismo archivo que el sitio: la llamada a un ítem del propio archivo.
        let del_archivo: Vec<String> = mismos
            .iter()
            .filter(|id| {
                idx.simbolos
                    .get(*id)
                    .is_some_and(|s| s.archivo == archivo && s.tipo == "function")
            })
            .cloned()
            .collect();
        if del_archivo.len() == 1 {
            out.extend(del_archivo);
        }
    }
    if out.is_empty() {
        let del_crate: Vec<String> = idx
            .simbolos
            .iter()
            .filter(|(_, s)| {
                s.nombre == clave.nombre
                    && s.tipo == "function"
                    && (prefijo_crate.is_empty() || s.modulo.starts_with(prefijo_crate))
            })
            .map(|(id, _)| id.clone())
            .collect();
        if del_crate.len() == 1 {
            out.extend(del_crate);
        }
    }
    out
}

/// Línea del archivo, cacheada: la causa de un faltante mira lo escrito.
struct Fuentes {
    raiz: PathBuf,
    cache: BTreeMap<String, Vec<String>>,
}

impl Fuentes {
    fn linea(&mut self, archivo: &str, linea: i64) -> String {
        let lineas = self.cache.entry(archivo.to_owned()).or_insert_with(|| {
            std::fs::read_to_string(self.raiz.join(archivo))
                .map(|t| t.lines().map(str::to_owned).collect())
                .unwrap_or_default()
        });
        lineas
            .get(linea.saturating_sub(1) as usize)
            .cloned()
            .unwrap_or_default()
    }
}

/// `nombre` está escrito como llamada en la línea (`nombre(`, `nombre (`,
/// `nombre::<…>(`)?
fn escrito(nombre: &str, linea: &str) -> bool {
    linea.contains(&format!("{nombre}("))
        || linea.contains(&format!("{nombre} ("))
        || linea.contains(&format!("{nombre}::<"))
}

/// La línea parece una invocación de macro (`algo!(`, `algo![`, `algo!{`)?
fn linea_de_macro(linea: &str) -> bool {
    let bytes = linea.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        if *b != b'!' {
            continue;
        }
        let siguiente = bytes[i + 1..].iter().find(|c| !c.is_ascii_whitespace());
        if matches!(siguiente.copied(), Some(b'(') | Some(b'[') | Some(b'{')) {
            return true;
        }
    }
    false
}

fn causa_faltante(clave: &Clave) -> &'static str {
    if clave.forma == Forma::Trait {
        return "metodo-de-trait";
    }
    if clave
        .prefijo
        .last()
        .is_some_and(|s| s.chars().next().is_some_and(char::is_uppercase))
    {
        return "metodo-inherente";
    }
    if clave.genericos {
        return "generico";
    }
    "funcion-directa"
}

/// Causa de una llamada del compilador que la fuente no escribe como llamada.
fn causa_no_escrita(linea: &str) -> &'static str {
    if linea.contains("#[derive") {
        "derive"
    } else if linea_de_macro(linea) {
        "macro"
    } else {
        "desugaring"
    }
}

fn causa_desconocida(clave: &Clave) -> &'static str {
    match clave.forma {
        Forma::Closure => "closure",
        Forma::Indirecta => "dinamica",
        Forma::Trait => "trait-externo",
        Forma::Directa => "externo",
    }
}

/// Una fila del oráculo: la tabla de un crate y sus discrepancias.
#[derive(Default)]
struct Fila {
    nombre: String,
    counts: [usize; 5],
    desconocidas: BTreeMap<String, usize>,
    /// causa de faltante → ejemplos `archivo:línea`.
    causas: BTreeMap<String, Vec<String>>,
    /// ejemplos de «ambigua» (mcview enlaza solo por nombre compartido).
    ambiguas: Vec<String>,
    /// Traits declarados en las fuentes de los paquetes medidos.
    rasgos_locales: BTreeSet<String>,
    /// Trait local → llamadas con ese nombre de trait (para ver homónimos).
    rasgos_usados: BTreeMap<String, usize>,
    /// Llamadas locales solo por el nombre del trait, no por dueño del impl ni
    /// por par escrito: las que la corrección puede haber movido de categoría.
    locales_por_rasgo: Vec<serde_json::Value>,
    discrepancias: Vec<serde_json::Value>,
}

fn clasificar_paquete(
    fila: &mut Fila,
    paquete: &str,
    prefijo_crate: &str,
    llamadas: Vec<Llamada>,
    defs: Defs,
    idx: &Indice,
    fuentes: &mut Fuentes,
) {
    fila.rasgos_locales
        .extend(defs.rasgos_locales.iter().cloned());
    for llamada in llamadas {
        if !idx.archivos.contains(&llamada.archivo) {
            if !llamada.archivo.starts_with('/') {
                fila.desconocidas
                    .entry("archivo-sin-hechos".to_owned())
                    .and_modify(|n| *n += 1)
                    .or_insert(1);
                fila.counts[DESCONOCIDA] += 1;
            }
            continue;
        }
        let claves: Vec<Clave> = llamada.callees.iter().map(|c| clave_de(c)).collect();
        let elegida = claves
            .iter()
            .find(|c| es_local(c, &defs))
            .or_else(|| claves.first());
        let Some(clave) = elegida else {
            continue;
        };
        let callee = llamada
            .callees
            .iter()
            .find(|c| &clave_de(c) == clave)
            .cloned()
            .unwrap_or_default();
        let destinos: Vec<String> = idx
            .sitios
            .get(&(llamada.archivo.clone(), llamada.linea))
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default();
        let origen = idx
            .origenes
            .get(&(llamada.archivo.clone(), llamada.linea))
            .cloned()
            .unwrap_or_default();
        let debiles = idx.debiles_en(&llamada.archivo, llamada.linea);
        let linea_src = fuentes.linea(&llamada.archivo, llamada.linea);
        // ¿La única razón para ser local es el nombre del trait? Es la lista
        // que la revisión mira una por una: antes eran «desconocida».
        let local_por_rasgo = clave.forma == Forma::Trait
            && defs.rasgo_local(&clave.rasgo)
            && !defs
                .propietarios
                .get(&clave.nombre)
                .is_some_and(|s| s.contains(&clave.dueno))
            && !defs.par_local(&clave.rasgo, &clave.dueno);
        let (categoria, causa) = if !es_local(clave, &defs) {
            (DESCONOCIDA, causa_desconocida(clave))
        } else if !escrito(&clave.nombre, &linea_src) {
            // El compilador llama algo que la fuente no escribe como llamada:
            // derive, desugaring (`for`, `?`, operadores) o una macro. No es
            // un faltante de mcview: no hay llamada escrita que resolver.
            (DESCONOCIDA, causa_no_escrita(&linea_src))
        } else {
            let cands = esperados(clave, idx, prefijo_crate, &llamada.archivo);
            if destinos.iter().any(|d| cands.contains(d)) {
                (CORRECTA, "")
            } else if destinos.iter().any(|d| {
                idx.simbolos
                    .get(d)
                    .is_some_and(|s| s.nombre == clave.nombre)
            }) {
                (INCORRECTA, "destino-distinto")
            } else if !debiles.is_disjoint(&cands) {
                // mcview sí enlaza la llamada, pero solo como nombre compartido
                // (`--weak`): el destino correcto está entre los candidatos
                // débiles. Se corrige distinto que un faltante sin enlace.
                (AMBIGUA, "candidato-debil")
            } else {
                (FALTANTE, causa_faltante(clave))
            }
        };
        fila.counts[categoria] += 1;
        if clave.forma == Forma::Trait && defs.rasgo_local(&clave.rasgo) {
            *fila.rasgos_usados.entry(clave.rasgo.clone()).or_insert(0) += 1;
            if local_por_rasgo {
                fila.locales_por_rasgo.push(serde_json::json!({
                    "archivo": &llamada.archivo,
                    "linea": llamada.linea,
                    "columna": llamada.columna,
                    "origen": &origen,
                    "callee": &callee,
                    "rasgo": &clave.rasgo,
                    "dueno": &clave.dueno,
                    "categoria": ETIQUETAS[categoria],
                    "causa": causa,
                }));
            }
        }
        match categoria {
            DESCONOCIDA => {
                *fila.desconocidas.entry(causa.to_owned()).or_insert(0) += 1;
            }
            FALTANTE => {
                fila.causas
                    .entry(causa.to_owned())
                    .or_default()
                    .push(format!("{}:{}", llamada.archivo, llamada.linea));
            }
            AMBIGUA => fila
                .ambiguas
                .push(format!("{}:{}", llamada.archivo, llamada.linea)),
            _ => {}
        }
        if matches!(categoria, INCORRECTA | FALTANTE | AMBIGUA) {
            fila.discrepancias.push(serde_json::json!({
                "categoria": ETIQUETAS[categoria],
                "paquete": paquete,
                "archivo": &llamada.archivo,
                "linea": llamada.linea,
                "columna": llamada.columna,
                "origen": &origen,
                "compilador": {
                    "callee": callee,
                    "forma": clave.forma.nombre(),
                },
                "mcview": {
                    "destinos": destinos,
                    "debiles": debiles.into_iter().collect::<Vec<_>>(),
                },
                "causa": causa,
            }));
        }
    }
}

fn medir_entrada(
    entrada: &Entrada,
    trabajo: &Path,
) -> Result<(Fila, serde_json::Value), String> {
    let raiz = preparar_arbol(entrada, trabajo)?;
    let head = head_git(&raiz);
    let idx = construir_indice(&raiz, entrada)?;
    let mut fuentes = Fuentes {
        raiz: raiz.clone(),
        cache: BTreeMap::new(),
    };
    let mut fila = Fila {
        nombre: entrada.nombre.clone(),
        ..Fila::default()
    };
    let target_dir = (entrada.tipo == "git").then(|| raiz.join("target"));
    for paquete in &entrada.paquetes {
        let (objetivo, src) = objetivo_cargo(&raiz, paquete)?;
        let prefijo = prefijo_de_modulo(&raiz, Path::new(&src));
        let dump = trabajo.join("mir").join(&entrada.nombre).join(paquete);
        let _ = std::fs::remove_dir_all(&dump);
        std::fs::create_dir_all(&dump)
            .map_err(|e| format!("no se pudo crear {}: {e}", dump.display()))?;
        println!("compilando {paquete} (MIR)...");
        compilar(
            &raiz,
            paquete,
            &objetivo,
            &entrada.features,
            &dump,
            target_dir.as_deref(),
        )?;
        let (llamadas, defs) = leer_dumps(
            &dump,
            &raiz,
            &raiz_de_fuentes(&raiz, Path::new(&src)),
        )?;
        println!(
            "  {} llamadas únicas del compilador en {paquete}",
            llamadas.len()
        );
        clasificar_paquete(
            &mut fila,
            paquete,
            &prefijo,
            llamadas,
            defs,
            &idx,
            &mut fuentes,
        );
    }
    let causas: Vec<serde_json::Value> = top_causas(&fila)
        .into_iter()
        .map(|(causa, n, ejemplo)| {
            serde_json::json!({"causa": causa, "n": n, "ejemplo": ejemplo})
        })
        .collect();
    let json = serde_json::json!({
        "crate": &entrada.nombre,
        "commit_manifiesto": &entrada.commit,
        "head": head,
        "paquetes": &entrada.paquetes,
        "tabla": {
            "correcta": fila.counts[CORRECTA],
            "incorrecta": fila.counts[INCORRECTA],
            "faltante": fila.counts[FALTANTE],
            "ambigua": fila.counts[AMBIGUA],
            "desconocida": fila.counts[DESCONOCIDA],
        },
        "desconocida_por_causa": &fila.desconocidas,
        "causas_faltante": causas,
        "rasgos_locales": &fila.rasgos_locales,
        "rasgos_locales_usados": &fila.rasgos_usados,
        "locales_por_rasgo": &fila.locales_por_rasgo,
        "discrepancias": &fila.discrepancias,
    });
    Ok((fila, json))
}

fn top_causas(fila: &Fila) -> Vec<(String, usize, String)> {
    let mut orden: Vec<(&String, &Vec<String>)> = fila.causas.iter().collect();
    orden.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));
    orden
        .into_iter()
        .map(|(causa, ejemplos)| {
            (
                causa.clone(),
                ejemplos.len(),
                ejemplos.first().cloned().unwrap_or_default(),
            )
        })
        .collect()
}

// ─────────────────────────── salida ───────────────────────────

fn imprimir_tabla(filas: &[Fila]) {
    println!();
    println!("{}", version_rustc());
    println!(
        "{:<16}{:>10}{:>12}{:>10}{:>10}{:>12}",
        "crate", "correcta", "incorrecta", "faltante", "ambigua", "desconocida"
    );
    let mut total = [0usize; 5];
    for f in filas {
        for (i, n) in f.counts.iter().enumerate() {
            total[i] += n;
        }
        println!(
            "{:<16}{:>10}{:>12}{:>10}{:>10}{:>12}",
            f.nombre, f.counts[0], f.counts[1], f.counts[2], f.counts[3], f.counts[4]
        );
    }
    if filas.len() > 1 {
        println!(
            "{:<16}{:>10}{:>12}{:>10}{:>10}{:>12}",
            "total", total[0], total[1], total[2], total[3], total[4]
        );
    }
}

fn imprimir_causas(filas: &[Fila]) {
    for f in filas {
        let desconocidas: Vec<String> = f
            .desconocidas
            .iter()
            .map(|(k, v)| format!("{k} {v}"))
            .collect();
        if !desconocidas.is_empty() {
            println!(
                "\ndesconocida · {}: {}",
                f.nombre,
                desconocidas.join(", ")
            );
        }
        let causas = top_causas(f);
        if f.counts[AMBIGUA] > 0 {
            println!(
                "\nambigua · {}: {} (mcview enlaza solo por nombre compartido)",
                f.nombre, f.counts[AMBIGUA]
            );
            if let Some(ejemplo) = f.ambiguas.first() {
                println!("  p.ej. {ejemplo}");
            }
        }
        if causas.is_empty() {
            continue;
        }
        println!(
            "\nfaltante · {} ({} causas, top 3):",
            f.nombre,
            causas.len()
        );
        for (causa, n, ejemplo) in causas.into_iter().take(3) {
            println!("  {:<20} {:>5}   p.ej. {}", causa, n, ejemplo);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_corta_desde_la_derecha() {
        let s = span_de("crates/extract/src/lib.rs:10:5: 10:9").unwrap();
        assert_eq!(s.archivo, "crates/extract/src/lib.rs");
        assert_eq!((s.linea, s.columna), (10, 5));
        // Ruta con `:` (unidad de Windows) no se come los campos del span.
        let w = span_de("C:/repo/src/a.rs:3:7: 3:9").unwrap();
        assert_eq!(w.archivo, "C:/repo/src/a.rs");
        assert_eq!((w.linea, w.columna), (3, 7));
        // Ruta con separador Windows: se normaliza a `/`.
        let b = span_de("src\\a.rs:1:2: 1:3").unwrap();
        assert_eq!(b.archivo, "src/a.rs");
        assert_eq!(span_de("basura sin span"), None);
    }

    #[test]
    fn linea_de_llamada_solo_toma_terminadores_call() {
        let l = llamada_de_linea(
            "        _2 = a::uno(copy _1) -> [return: bb1, unwind continue]; // scope 0 at src/lib.rs:3:30: 3:39",
        )
        .unwrap();
        assert_eq!(l.archivo, "src/lib.rs");
        assert_eq!((l.linea, l.columna), (3, 30));
        assert_eq!(l.callees.iter().next().unwrap(), "a::uno");
        // assert no es llamada
        assert!(llamada_de_linea(
            "        assert(!move _2, \"x\") -> [success: bb1, unwind continue]; // scope 0 at src/lib.rs:1:1: 1:2"
        )
        .is_none());
        // drop tampoco
        assert!(llamada_de_linea(
            "        drop(_15) -> [return: bb23, unwind continue]; // scope 7 at src/lib.rs:9:1: 9:2"
        )
        .is_none());
        // asignación que no es llamada
        assert!(llamada_de_linea(
            "        _5 = move (_1.0: u32); // scope 0 at src/lib.rs:2:9: 2:10"
        )
        .is_none());
    }

    #[test]
    fn clave_normaliza_instancias_y_formas() {
        let a = clave_de("generica::<u32>");
        let b = clave_de("generica::<u64>");
        assert_eq!(a, b);
        assert_eq!(a.nombre, "generica");
        assert!(a.genericos);

        let m = clave_de("Pila<u32>::apila");
        assert_eq!(m.forma, Forma::Directa);
        assert_eq!(m.nombre, "apila");
        assert_eq!(m.prefijo, vec!["Pila"]);

        let t = clave_de("<T as Tr>::t");
        assert_eq!(t.forma, Forma::Trait);
        assert_eq!((t.dueno.as_str(), t.rasgo.as_str(), t.nombre.as_str()), ("T", "Tr", "t"));

        let c = clave_de("<{closure@m.rs:14:14: 14:22} as Fn<(u32,)>>::call");
        assert_eq!(c.forma, Forma::Closure);

        let i = clave_de("copy _1");
        assert_eq!(i.forma, Forma::Indirecta);

        let p = clave_de("core::fmt::rt::Argument::<'_>::new_display::<u32>");
        assert_eq!(p.nombre, "new_display");
        assert_eq!(p.prefijo, vec!["core", "fmt", "rt", "Argument"]);
    }

    /// Árbol mínimo en un temporal: `m.rs` con el texto dado, para que
    /// `Defs::cerrar` lea la línea del `impl` como en el árbol medido.
    fn arbol_con(texto: &str) -> util::TempDir {
        let td = util::TempDir::new("oraculo-test").expect("tempdir");
        std::fs::write(td.path().join("m.rs"), texto).expect("escribir m.rs");
        td
    }

    #[test]
    fn local_solo_si_la_definicion_es_del_crate() {
        let td = arbol_con("impl T {\n    fn m(&self) {}\n}\n");
        let mut defs = Defs::default();
        defs.agrega("a::uno");
        defs.agrega("<impl at m.rs:1:1: 1:7>::m");
        defs.cerrar(td.path(), td.path());
        assert!(es_local(&clave_de("a::uno"), &defs));
        assert!(es_local(&clave_de("T::m"), &defs));
        assert!(!es_local(&clave_de("std::io::_print"), &defs));
        assert!(!es_local(&clave_de("Vec::<u32>::push"), &defs));
        assert!(!es_local(&clave_de("copy _1"), &defs));
    }

    #[test]
    fn un_trait_local_no_hace_local_al_metodo_de_un_tipo_ajeno() {
        let td = arbol_con(
            "impl From<MiError> for MiTipo {\n    fn from(e: MiError) -> MiTipo { MiTipo }\n}\nimpl Bound for char {\n    fn bound(self) {}\n}\n",
        );
        let mut defs = Defs::default();
        defs.agrega("<impl at m.rs:1:1: 1:7>::from");
        defs.agrega("<impl at m.rs:4:1: 4:7>::bound");
        defs.cerrar(td.path(), td.path());
        // `char` implementa `Bound` acá, pero `char::from` lo define std.
        assert!(!es_local(&clave_de("<char as From<u8>>::from"), &defs));
        // El par (trait, tipo) implementado acá sí es local.
        assert!(es_local(&clave_de("<MiTipo as From<MiError>>::from"), &defs));
        assert!(es_local(&clave_de("<char as Bound>::bound"), &defs));
    }

    #[test]
    fn un_trait_del_crate_es_local_con_receptor_generico() {
        let td = arbol_con(
            "pub trait Iterable {\n    type Item;\n    fn paso(&self) -> Self::Item;\n}\n",
        );
        let mut defs = Defs::default();
        defs.cerrar(td.path(), td.path());
        // El trait se declara en el crate: el método es una definición de acá
        // aunque el receptor sea un parámetro genérico, Self o un asociado.
        assert!(es_local(&clave_de("<I as Iterable>::paso"), &defs));
        assert!(es_local(&clave_de("<Self as Iterable>::paso"), &defs));
        // El tipo asociado del trait local no arrastra a un trait ajeno.
        assert!(!es_local(
            &clave_de("<<I as Iterable>::Item as Iterator>::next"),
            &defs
        ));
    }

    #[test]
    fn un_trait_ajeno_sigue_fuera_aunque_haya_traits_locales() {
        let td = arbol_con(
            "pub trait Iterable {\n    fn paso(&self);\n}\n// trait Iterator: un comentario no declara.\n",
        );
        let mut defs = Defs::default();
        defs.cerrar(td.path(), td.path());
        // Iterator y From son de std: ni un comentario homónimo ni el trait
        // local (que tiene otro nombre) los vuelven locales.
        assert!(!es_local(&clave_de("<Chars as Iterator>::next"), &defs));
        assert!(!es_local(&clave_de("<char as From<u8>>::from"), &defs));
        assert!(es_local(&clave_de("<I as Iterable>::paso"), &defs));
    }

    #[test]
    fn la_declaracion_del_trait_es_destino_de_la_llamada() {
        let mut idx = Indice {
            sitios: BTreeMap::new(),
            origenes: BTreeMap::new(),
            archivos: BTreeSet::new(),
            simbolos: BTreeMap::new(),
            por_nombre: BTreeMap::new(),
            dueno: BTreeMap::new(),
            rasgos: BTreeMap::new(),
            debiles: BTreeMap::new(),
            rangos: BTreeMap::new(),
        };
        let id = "hir/interval.rs:100:upper".to_owned();
        idx.simbolos.insert(
            id.clone(),
            Simbolo {
                nombre: "upper".to_owned(),
                modulo: "regex_syntax::hir::interval".to_owned(),
                tipo: "function".to_owned(),
                archivo: "hir/interval.rs".to_owned(),
            },
        );
        idx.por_nombre
            .entry("upper".to_owned())
            .or_default()
            .push(id.clone());
        // La declaración `fn upper` dentro de `trait Interval`.
        idx.rasgos
            .entry(id.clone())
            .or_default()
            .insert("Interval".to_owned());
        let cands = esperados(
            &clave_de("<I as Interval>::upper"),
            &idx,
            "regex_syntax",
            "otro.rs",
        );
        assert!(cands.contains(&id), "{cands:?}");
    }

    #[test]
    fn un_impl_derivado_es_local_por_su_declaracion() {
        let td = arbol_con("#[derive(Debug, Default)]\npub struct Estado {\n    n: u32,\n}\n");
        let mut defs = Defs::default();
        defs.agrega("<impl at m.rs:2:1: 2:6>::default");
        defs.cerrar(td.path(), td.path());
        // La ubicación del impl derivado es el ítem, no un `impl` escrito.
        assert!(es_local(&clave_de("<Estado as Default>::default"), &defs));
    }

    #[test]
    fn la_firma_no_hace_local_al_metodo() {
        let td = arbol_con(
            "impl MiTipo {\n    fn new(x: Vec<u32>) -> MiTipo { MiTipo }\n    fn desde() -> Vec<u32> { Vec::new() }\n}\n",
        );
        let mut defs = Defs::default();
        defs.agrega("<impl at m.rs:1:1: 1:7>::new");
        defs.agrega("<impl at m.rs:1:1: 1:7>::desde");
        defs.cerrar(td.path(), td.path());
        // El caso de la devolución: `fn new(x: Vec<u32>)` no hace dueño a Vec.
        assert!(!es_local(&clave_de("Vec::<u32>::new"), &defs));
        // El retorno tampoco: `fn desde() -> Vec<u32>` (el `_0` del cuerpo).
        assert!(!es_local(&clave_de("Vec::<u32>::desde"), &defs));
        // El tipo del impl sí: es lo que el compilador define en el crate.
        assert!(es_local(&clave_de("MiTipo::new"), &defs));
        assert!(es_local(&clave_de("MiTipo::desde"), &defs));
    }

    #[test]
    fn un_metodo_compartido_es_ambigua_no_faltante() {
        let td = util::TempDir::new("oraculo-ambigua").expect("tempdir");
        std::fs::write(
            td.path().join("caller.rs"),
            "fn caller() {\n    A::m();\n    B::m();\n}\n",
        )
        .expect("escribir caller.rs");
        let mut idx = Indice {
            sitios: BTreeMap::new(),
            origenes: BTreeMap::new(),
            archivos: ["caller.rs".to_owned()].into(),
            simbolos: BTreeMap::new(),
            por_nombre: BTreeMap::new(),
            dueno: BTreeMap::new(),
            rasgos: BTreeMap::new(),
            debiles: BTreeMap::new(),
            rangos: BTreeMap::new(),
        };
        for (id, dueno) in [("a.rs:1:m", "A"), ("b.rs:1:m", "B")] {
            idx.simbolos.insert(
                id.to_owned(),
                Simbolo {
                    nombre: "m".to_owned(),
                    modulo: String::new(),
                    tipo: "function".to_owned(),
                    archivo: "m.rs".to_owned(),
                },
            );
            idx.por_nombre
                .entry("m".to_owned())
                .or_default()
                .push(id.to_owned());
            idx.dueno.insert(id.to_owned(), dueno.to_owned());
        }
        let llamador = "caller.rs:1:caller";
        idx.rangos
            .insert("caller.rs".to_owned(), vec![(1, 4, llamador.to_owned())]);
        // El grafo guarda la débil por símbolo, no por línea: `m` es alcanzable
        // desde el llamador por nombre compartido, con `A::m` como candidato.
        idx.debiles
            .insert(llamador.to_owned(), ["a.rs:1:m".to_owned()].into());
        let mut defs = Defs::default();
        defs.propietarios
            .entry("m".to_owned())
            .or_default()
            .extend(["A".to_owned(), "B".to_owned()]);
        let mut fuentes = Fuentes {
            raiz: td.path().to_path_buf(),
            cache: BTreeMap::new(),
        };
        let mut fila = Fila::default();
        let llamada = |linea: i64, callee: &str| Llamada {
            archivo: "caller.rs".to_owned(),
            linea,
            columna: 5,
            callees: [callee.to_owned()].into(),
        };
        clasificar_paquete(
            &mut fila,
            "p",
            "",
            vec![llamada(2, "A::m"), llamada(3, "B::m")],
            defs,
            &idx,
            &mut fuentes,
        );
        // La 2 enlaza el destino correcto solo como nombre compartido: ambigua.
        assert_eq!(fila.counts[AMBIGUA], 1);
        // La 3 enlaza por nombre compartido pero a otro tipo: faltante.
        assert_eq!(fila.counts[FALTANTE], 1);
        assert_eq!(fila.counts[DESCONOCIDA], 0);
    }

    #[test]
    fn prefijo_de_modulo_sale_del_src_path() {
        let raiz = Path::new("r");
        let cli = raiz.join("crates").join("cli").join("src").join("main.rs");
        let regex = raiz.join("regex-syntax").join("src").join("lib.rs");
        let suelto = raiz.join("src").join("lib.rs");
        assert_eq!(prefijo_de_modulo(raiz, &cli), "cli");
        assert_eq!(prefijo_de_modulo(raiz, &regex), "regex_syntax");
        assert_eq!(prefijo_de_modulo(raiz, &suelto), "");
    }

    /// Escribe `texto` en `ruta`, creando los directorios que falten.
    fn escribir(ruta: &Path, texto: &str) {
        std::fs::create_dir_all(ruta.parent().expect("ruta con padre")).expect("crear dirs");
        std::fs::write(ruta, texto).expect("escribir fuente");
    }

    #[test]
    fn la_raiz_de_fuentes_no_depende_de_donde_este_clonado_el_repo() {
        let td = util::TempDir::new("oraculo-src").expect("tempdir");
        // El repo cuelga de una carpeta llamada `src`, como `~/src/mcview`.
        let repo = td.path().join("src").join("repo");
        let uno = repo.join("crates").join("uno");
        let dos = repo.join("crates").join("dos");
        escribir(&uno.join("src").join("lib.rs"), "pub trait Propio {}\n");
        escribir(&dos.join("src").join("lib.rs"), "pub trait Ajeno {}\n");
        escribir(&uno.join("tests").join("t.rs"), "trait DeTest {}\n");
        let raiz = raiz_de_fuentes(&repo, &uno.join("src").join("lib.rs"));
        assert_eq!(raiz, uno.join("src"));
        assert_eq!(
            rasgos_de_fuentes(&raiz),
            BTreeSet::from(["Propio".to_owned()])
        );
    }

    #[test]
    fn relativo_a_reintenta_canonicalizando() {
        let td = util::TempDir::new("oraculo-rel").expect("tempdir");
        let repo = td.path().join("repo");
        std::fs::create_dir_all(repo.join("sub")).expect("crear sub");
        let src = repo.join("crates").join("uno").join("src").join("lib.rs");
        escribir(&src, "pub trait Propio {}\n");
        // La raíz textual no es prefijo (`sub/..`), pero es el mismo directorio.
        let raiz = repo.join("sub").join("..");
        assert!(src.strip_prefix(&raiz).is_err());
        assert_eq!(
            relativo_a(&raiz, &src),
            Some(Path::new("crates").join("uno").join("src").join("lib.rs"))
        );
    }

    #[test]
    fn un_trait_en_cadena_o_comentario_de_bloque_no_cuenta() {
        let td = arbol_con(concat!(
            "pub trait Real {}\n",
            "// trait DeLinea\n",
            "/* trait DeBloque\n",
            "   trait OtroBloque */\n",
            "const A: &str = \"trait EnCadena\";\n",
            "const B: &str = r#\"trait EnCruda\"#;\n",
            "const C: &str = r\"trait OtraCruda\";\n",
        ));
        assert_eq!(
            rasgos_de_fuentes(td.path()),
            BTreeSet::from(["Real".to_owned()])
        );
    }

    #[test]
    fn impl_se_lee_de_la_linea_de_la_fuente() {
        assert_eq!(parsea_impl("impl Span {"), (Some("Span".to_owned()), None));
        assert_eq!(
            parsea_impl("impl LookSet {"),
            (Some("LookSet".to_owned()), None)
        );
        assert_eq!(
            parsea_impl("impl<'a, P: Parser<'a>> ParserI<'a, P> for &'a mut P {"),
            (Some("P".to_owned()), Some("ParserI".to_owned()))
        );
        assert_eq!(
            parsea_impl("impl<T: Iterator> FromIterator<T> for MiPila<T> where T: Copy {"),
            (Some("MiPila".to_owned()), Some("FromIterator".to_owned()))
        );
    }

    #[test]
    fn causa_faltante_prioriza_lo_que_se_ve_en_la_linea() {
        let trait_call = clave_de("<T as Tr>::t");
        assert_eq!(causa_faltante(&trait_call), "metodo-de-trait");
        let inherente = clave_de("Pila::apila");
        assert_eq!(causa_faltante(&inherente), "metodo-inherente");
        assert_eq!(causa_no_escrita("#[derive(Clone)]"), "derive");
        assert_eq!(causa_no_escrita("        for x in v {"), "desugaring");
        assert_eq!(causa_no_escrita("        algo!(x)"), "macro");
    }
}
