use super::cmd_common::{glosa, json_for_display, CONSULTA};
use mcview_views::display::display;
use super::Ctx;
use mcview_index::Index;
use mcview_views::signals::Senal;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

/// Facts `--status` reads (T-OPT-08): only the function skeletons that
/// classify DEAD_CANDIDATE. The rest of each file is skipped on decode.
#[derive(serde::Deserialize)]
struct StatusFacts {
    #[serde(default)]
    skeletons: Vec<mcview_facts::SkeletonEntry>,
}

impl mcview_index::FactsSubset for StatusFacts {
    type Out = mcview_facts::FileFacts;
    const FIELDS: &'static [&'static str] = &["skeletons"];

    fn from_facts(f: &mcview_facts::FileFacts) -> Self::Out {
        mcview_facts::FileFacts {
            skeletons: f.skeletons.clone(),
            ..Default::default()
        }
    }

    fn from_json(text: &str) -> Option<Self::Out> {
        serde_json::from_str::<StatusFacts>(text)
            .ok()
            .map(|s| mcview_facts::FileFacts {
                skeletons: s.skeletons,
                ..Default::default()
            })
    }
}

/// Una fila de `--status` y de `mcview_status`.
pub(crate) struct Fila {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) file: String,
    pub(crate) line: u32,
    pub(crate) end: u32,
    pub(crate) probado: bool,
    pub(crate) senal: Option<Senal>,
    /// Grupo de la consulta `NO_DIRECT_USE` (T-RUST-19FI, since 0.7.0):
    /// `"unused"` o `"check"`; `None` en los niveles (su salida no
    /// cambia ni un byte).
    pub(crate) group: Option<&'static str>,
    /// Razón de la consulta, tal como se imprime (`nobody`,
    /// `tests only (N)`, `ambiguous uses (N)`, `name also appears in …`).
    pub(crate) reason: Option<String>,
}

impl Fila {
    pub(crate) fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }

    pub(crate) fn json(&self, status: &str) -> serde_json::Map<String, serde_json::Value> {
        let status = if self.probado { "ALIVE_PROVEN" } else { status };
        let mut obj = serde_json::Map::new();
        obj.insert("name".to_owned(), serde_json::json!(self.name));
        obj.insert("kind".to_owned(), serde_json::json!(self.kind));
        obj.insert("loc".to_owned(), serde_json::json!(self.loc()));
        obj.insert("status".to_owned(), serde_json::json!(status));
        obj.insert(
            "señal".to_owned(),
            serde_json::json!(self.senal.map(|x| x.as_str())),
        );
        if let Some(group) = self.group {
            obj.insert("group".to_owned(), serde_json::json!(group));
            obj.insert(
                "reason".to_owned(),
                serde_json::json!(self.reason.as_deref().unwrap_or("")),
            );
        }
        obj
    }
}

pub(crate) struct Listado {
    pub(crate) filas: Vec<Fila>,
    pub(crate) omitidos_generado: usize,
}

/// Las filas de un nivel, ya ordenadas: la única lista que muestran
/// `--status` y `mcview_status`.
pub(crate) fn listado(index: &mut Index, status: &str) -> Listado {
    // T-RUST-19FI (since 0.7.0): `NO_DIRECT_USE` no es un nivel del
    // grafo — vive fuera de `levels` y se calcula aparte.
    if status == CONSULTA {
        return listado_no_direct_use(index);
    }
    let cfg = index.config().clone();
    let proven: BTreeSet<String> = index.runtime().keys().cloned().collect();
    let vgraph = index.views_graph();
    let ids: BTreeSet<&String> = vgraph
        .levels
        .get(status)
        .map(|ids| ids.iter().collect())
        .unwrap_or_default();
    let mut filas: Vec<Fila> = vgraph
        .symbols
        .iter()
        .filter(|s| ids.contains(&s.id))
        .map(|s| Fila {
            id: s.id.clone(),
            name: s.name.clone(),
            kind: s.kind.clone(),
            file: s.file.clone(),
            line: s.line,
            end: s.end,
            probado: proven.contains(&s.id),
            senal: None,
            group: None,
            reason: None,
        })
        .collect();
    let mut omitidos_generado = 0usize;
    // Señales solo sobre DEAD_CANDIDATE: la candidatura la decide el
    // grafo y aquí no se toca.
    if status == "DEAD_CANDIDATE" {
        let funciones: Vec<(String, String, String, u32)> = vgraph
            .symbols
            .iter()
            // T-RUST-19FS (punto 4): JavaScript se lee para seguir usos y
            // no forma duplicados: sus esqueletos no anotan filas muertas.
            .filter(|s| {
                s.kind == "function" && !mcview_extract::is_javascript_path(&s.file)
            })
            .map(|s| (s.id.clone(), s.name.clone(), s.file.clone(), s.line))
            .collect();
        // T-RUST-18K (área `generated`, M-417): los DEAD_CANDIDATE de código
        // generado no se listan; se cuentan aparte. El grafo los conserva,
        // así que lo que solo el generado usa sigue vivo.
        let generated = index.generated_files();
        let antes = filas.len();
        filas.retain(|f| !generated.contains(&f.file));
        omitidos_generado = antes - filas.len();
        marcar_senales(index, &cfg, &funciones, &proven, &mut filas);
    }
    filas.sort_by(|a, b| {
        let rango = |f: &Fila| f.senal.map(|s| s.rango()).unwrap_or(u8::MAX);
        rango(a)
            .cmp(&rango(b))
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.id.cmp(&b.id))
    });
    Listado {
        filas,
        omitidos_generado,
    }
}

/// Una mención textual del nombre de un candidato fuera de su
/// declaración (T-RUST-19FI, since 0.7.0): la salvaguarda de la consulta.
struct Mencion {
    /// Ruta respecto de la raíz escaneada, con `/` (la que se imprime).
    display: String,
    /// Ruta respecto de la raíz medida del índice, si el archivo vive
    /// dentro de ella (`None` fuera: configuración, scripts).
    graph_rel: Option<String>,
    line: u32,
    /// La línea re-exporta el nombre (`pub use …`, `export … from …`,
    /// un import en un `__init__.py`).
    reexport: bool,
    /// La línea es una sentencia `export …` (TypeScript).
    export: bool,
}

/// `--status NO_DIRECT_USE` (T-RUST-19FI, since 0.7.0): una consulta,
/// no un nivel. Lista las funciones y métodos de producto sin ningún
/// uso directo firme desde código de producto, en dos grupos: `unused`
/// (sin usos ambiguos y con un nombre que no aparece en ninguna otra
/// parte) y `check` (el resto, con la razón). Los usos salen de la
/// misma fuente que `--orient` ([`mcview_views::orient::use_tally`]);
/// la salvaguarda textual se calcula en una pasada sobre los archivos
/// de texto versionados que no son prueba.
fn listado_no_direct_use(index: &mut Index) -> Listado {
    let cfg = index.config().clone();
    let pcfg = index.project_config().clone();
    let proven: BTreeSet<String> = index.runtime().keys().cloned().collect();
    // El grafo clonado libera el préstamo mutable del índice para poder
    // abrir el alcance de prueba y leer el conjunto de generados.
    let t_previo = mcview_index::timings::Stage::new("ndi_previo");
    let vgraph = index.views_graph().clone();
    let generated = index.generated_files().clone();
    let test_scope = index.test_scope();
    let es_test_simbolo = |file: &str, line: u32, name: &str| {
        test_scope.is_test(file, line, name)
            || mcview_views::signals::es_test(name, file)
    };
    // Candidatos preliminares: funciones/métodos de producto, fuera de
    // lo declarado en archivos de prueba aunque el toml los cuente como
    // producto, fuera de lo generado y fuera de lo que el lenguaje
    // llama por contrato por nombre (`main`, `init`, dunders).
    let mut preliminares: Vec<&mcview_views::graph::Symbol> = Vec::new();
    let mut ids: BTreeSet<String> = BTreeSet::new();
    for s in &vgraph.symbols {
        if !mcview_views::signals::es_funcion(&s.kind)
            || !pcfg.is_product(&s.file)
            || pcfg.area_of(&s.file) == "test"
            || es_test_simbolo(&s.file, s.line, &s.name)
            || generated.contains(&s.file)
            || es_nombre_contrato(&s.name)
        {
            continue;
        }
        preliminares.push(s);
        ids.insert(s.id.clone());
    }
    t_previo.end();
    let t_tally = mcview_index::timings::Stage::new("ndi_tally");
    let tally = mcview_views::orient::use_tally(&vgraph, &pcfg, &es_test_simbolo, &ids);
    t_tally.end();
    let pendientes: Vec<(&mcview_views::graph::Symbol, &mcview_views::orient::UseTally)> =
        preliminares
            .iter()
            .filter_map(|s| {
                let t = tally.get(&s.id)?;
                (t.direct_product == 0).then_some((*s, t))
            })
            .collect();
    if pendientes.is_empty() {
        return Listado {
            filas: Vec::new(),
            omitidos_generado: 0,
        };
    }
    // Una pasada sobre los textos, solo para los nombres que quedan.
    let nombres: BTreeSet<String> = pendientes.iter().map(|(s, _)| s.name.clone()).collect();
    let t_textos = mcview_index::timings::Stage::new("ndi_textos");
    let menciones = escanear_menciones(&cfg, &pcfg, &nombres);
    t_textos.end();
    let t_clasifica = mcview_index::timings::Stage::new("ndi_clasifica");
    // Rangos de símbolos de prueba por archivo: una mención ahí dentro
    // es uso de prueba (el `#[cfg(test)]` de Rust vive en el mismo
    // archivo de producto), no una aparición salvadora.
    let mut rangos_test: BTreeMap<String, Vec<(u32, u32)>> = BTreeMap::new();
    for s in &vgraph.symbols {
        if es_test_simbolo(&s.file, s.line, &s.name) || pcfg.area_of(&s.file) == "test" {
            rangos_test
                .entry(s.file.clone())
                .or_default()
                .push((s.line, s.end.max(s.line)));
        }
    }
    let mut raices: BTreeSet<String> = vgraph.roots.iter().cloned().collect();
    raices.extend(vgraph.product_roots.iter().cloned());
    let mut razones: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (razon, lista) in &vgraph.roots_by_reason {
        for id in lista {
            razones.entry(id.clone()).or_default().insert(razon.clone());
            raices.insert(id.clone());
        }
    }
    let indexados: BTreeSet<String> = index.collected_files().into_iter().collect();
    let mut lineas_decl: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut filas: Vec<Fila> = Vec::new();
    for (s, t) in &pendientes {
        let propias = menciones.get(&s.name).map(|v| v.as_slice()).unwrap_or(&[]);
        let exporta = propias.iter().any(|m| {
            m.export && m.graph_rel.as_deref() == Some(s.file.as_str())
        });
        // Archivos de entrada del framework (TypeScript): lo que el
        // framework invoca por convención no sale en ningún grupo.
        if cfg.language == "typescript" && es_entrada_framework(&s.file) && exporta {
            continue;
        }
        let linea_decl = linea_declaracion(&cfg, s, &mut lineas_decl);
        let api_publica = es_api_publica(s, &razones, &cfg, &indexados, &linea_decl, exporta);
        if raices.contains(&s.id) && !api_publica {
            continue;
        }
        let (group, reason): (&'static str, String) = if t.ambiguous > 0 {
            ("check", format!("ambiguous uses ({})", t.ambiguous))
        } else if api_publica {
            ("check", "public API".to_owned())
        } else if let Some(m) = primera_mencion(propias, s, &rangos_test, true) {
            let _ = m;
            ("check", "re-exported only".to_owned())
        } else if let Some(m) = primera_mencion(propias, s, &rangos_test, false) {
            (
                "check",
                format!("name also appears in {}:{}", display(&m.display), m.line),
            )
        } else if let Some((f, l)) = &t.via_first {
            ("check", format!("name also appears in {}:{l}", display(f)))
        } else if t.direct_test > 0 {
            ("unused", format!("tests only ({})", t.direct_test))
        } else {
            ("unused", "nobody".to_owned())
        };
        filas.push(Fila {
            id: s.id.clone(),
            name: s.name.clone(),
            kind: s.kind.clone(),
            file: s.file.clone(),
            line: s.line,
            end: s.end,
            probado: proven.contains(&s.id),
            senal: None,
            group: Some(group),
            reason: Some(reason),
        });
    }
    filas.sort_by(|a, b| {
        grupo_rango(a.group)
            .cmp(&grupo_rango(b.group))
            .then_with(|| carpeta_de(&a.file).cmp(&carpeta_de(&b.file)))
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    t_clasifica.end();
    Listado {
        filas,
        omitidos_generado: 0,
    }
}

fn grupo_rango(group: Option<&'static str>) -> u8 {
    match group {
        Some("unused") => 0,
        _ => 1,
    }
}

fn carpeta_de(archivo: &str) -> &str {
    match archivo.rsplit_once('/') {
        Some((carpeta, _)) => carpeta,
        None => ".",
    }
}

/// Nombres que el lenguaje o el framework llaman por contrato sin que
/// nadie los nombre: `main`, `init` y los dunders de Python.
fn es_nombre_contrato(nombre: &str) -> bool {
    nombre == "main"
        || nombre == "init"
        || (nombre.starts_with("__") && nombre.ends_with("__") && nombre.len() > 4)
}

/// Archivos de entrada por convención de los frameworks TypeScript
/// (Next.js y sucedáneos): sus exportaciones las invoca el framework.
fn es_entrada_framework(archivo: &str) -> bool {
    const TALLOS: &[&str] = &[
        "page", "layout", "route", "loading", "error", "global-error", "not-found",
        "template", "default", "middleware", "sitemap", "robots", "manifest",
        "opengraph-image", "twitter-image", "icon", "apple-icon",
    ];
    let base = archivo.rsplit('/').next().unwrap_or(archivo);
    let tallo = base.split('.').next().unwrap_or(base);
    TALLOS.contains(&tallo)
}

/// API pública sin usos internos (T-RUST-19FI): lo exportado de paquetes
/// Go, lo que exporta el punto de entrada de un paquete TypeScript, lo
/// definido en un `__init__.py` y el `pub` de una crate biblioteca Rust
/// (hay `src/lib.rs` sin `src/main.rs` en su carpeta).
fn es_api_publica(
    s: &mcview_views::graph::Symbol,
    razones: &BTreeMap<String, BTreeSet<String>>,
    cfg: &mcview_facts::Config,
    indexados: &BTreeSet<String>,
    linea_decl: &Option<String>,
    exporta: bool,
) -> bool {
    let base = s.file.rsplit('/').next().unwrap_or(&s.file);
    if razones
        .get(&s.id)
        .is_some_and(|rs| rs.contains("go_api"))
            || (cfg.language == "go"
                && cfg.is_go_package_dir(&s.file)
                && s.name.chars().next().is_some_and(|c| c.is_uppercase()))
            || (base == "__init__.py" && !s.name.starts_with('_'))
            || (cfg.language == "typescript" && base.starts_with("index.") && exporta)
    {
        return true;
    }
    if cfg.language == "rust" {
        let es_pub = linea_decl.as_deref().is_some_and(|l| {
            let t = l.trim_start();
            t.starts_with("pub ") || t.starts_with("pub(")
        });
        if es_pub {
            let segmentos: Vec<&str> = s.file.split('/').collect();
            if let Some(pos) = segmentos.iter().position(|seg| *seg == "src") {
                let prefijo = segmentos[..pos].join("/");
                let con_prefijo = |rel: &str| {
                    if prefijo.is_empty() {
                        rel.to_owned()
                    } else {
                        format!("{prefijo}/{rel}")
                    }
                };
                return indexados.contains(&con_prefijo("src/lib.rs"))
                    && !indexados.contains(&con_prefijo("src/main.rs"));
            }
        }
    }
    false
}

fn linea_declaracion(
    cfg: &mcview_facts::Config,
    s: &mcview_views::graph::Symbol,
    cache: &mut BTreeMap<String, Option<String>>,
) -> Option<String> {
    let texto = cache
        .entry(s.file.clone())
        .or_insert_with(|| std::fs::read_to_string(cfg.root.join(&s.file)).ok());
    let texto = texto.as_ref()?;
    if s.line == 0 {
        return None;
    }
    texto.lines().nth((s.line - 1) as usize).map(str::to_owned)
}

/// La primera mención aprovechable de la lista: fuera de la declaración
/// del propio símbolo, fuera de su cuerpo (la recursión no salva) y
/// fuera de todo rango de prueba. Con `solo_reexport`, solo las líneas
/// que re-exportan el nombre.
fn primera_mencion<'a>(
    menciones: &'a [Mencion],
    s: &mcview_views::graph::Symbol,
    rangos_test: &BTreeMap<String, Vec<(u32, u32)>>,
    solo_reexport: bool,
) -> Option<&'a Mencion> {
    menciones.iter().find(|m| {
        if solo_reexport && !m.reexport {
            return false;
        }
        if let Some(rel) = &m.graph_rel {
            if rel == &s.file
                && (m.line == s.line || (s.line..=s.end.max(s.line)).contains(&m.line))
            {
                return false;
            }
            // Un rango de prueba en cualquier archivo: un `#[cfg(test)]`
            // ajeno que nombra al candidato es un uso de prueba, que ya
            // cuenta como tal, no una aparición que salve a `check`.
            if let Some(rangos) = rangos_test.get(rel) {
                if rangos.iter().any(|(a, b)| *a <= m.line && m.line <= *b) {
                    return false;
                }
            }
        }
        true
    })
}

/// Bytes de identificador para partir palabras enteras sobre el texto
/// crudo (incluye `$`, que TypeScript admite en nombres, y los bytes no
/// ASCII, que solo pueden venir dentro de una palabra en UTF-8).
#[inline(always)]
fn es_byte_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$' || b >= 128
}

fn contiene_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|w| w == needle)
}

/// Archivos de texto a escane: los versionados (`git ls-files`, con los
/// no seguidos que git no ignora) y, sin git o sin lista, un recorrido
/// que salta lo que nunca es fuente versionada (`.git`, `target`, …).
/// Rutas relativas a `scan_root`, con `/`, en orden estable.
fn archivos_para_escanear(scan_root: &std::path::Path) -> Vec<String> {
    let git = std::process::Command::new("git")
        .arg("-C")
        .arg(scan_root)
        .args(["ls-files", "--cached", "--others", "--exclude-standard"])
        .output();
    if let Ok(salida) = git {
        if salida.status.success() {
            let texto = String::from_utf8_lossy(&salida.stdout);
            let mut lista: Vec<String> = texto
                .lines()
                .filter(|l| !l.is_empty())
                .map(|l| l.trim_end_matches('\r').replace('\\', "/"))
                .collect();
            if !lista.is_empty() {
                lista.sort();
                lista.dedup();
                return lista;
            }
        }
    }
    const SALTAR: &[&str] = &[".git", "target", ".mcview", "node_modules", "__pycache__", ".venv", "venv"];
    let mut lista = Vec::new();
    let mut pila = vec![scan_root.to_path_buf()];
    while let Some(dir) = pila.pop() {
        let Ok(entradas) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entradas: Vec<_> = entradas.flatten().collect();
        entradas.sort_by_key(|e| e.file_name());
        for entrada in entradas {
            let Ok(tipo) = entrada.file_type() else {
                continue;
            };
            if tipo.is_symlink() {
                continue;
            }
            let nombre = entrada.file_name().to_string_lossy().into_owned();
            if tipo.is_dir() {
                if !SALTAR.contains(&nombre.as_str()) {
                    pila.push(entrada.path());
                }
            } else if tipo.is_file() && nombre != ".git" {
                if let Ok(rel) = entrada.path().strip_prefix(scan_root) {
                    lista.push(rel_con_slashes(rel));
                }
            }
        }
    }
    lista.sort();
    lista
}

fn rel_con_slashes(rel: &std::path::Path) -> String {
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// La pasada única sobre los textos (T-RUST-19FI): por cada nombre
/// buscado, sus menciones como palabra completa en archivos de texto
/// que no son prueba, también fuera de la raíz medida. Los comentarios
/// cuentan como aparición: el error va hacia `check`, nunca a `unused`.
fn escanear_menciones(
    cfg: &mcview_facts::Config,
    pcfg: &mcview_views::config::ProjectConfig,
    nombres: &BTreeSet<String>,
) -> BTreeMap<String, Vec<Mencion>> {
    let scan_root = cfg.config_dir.clone().unwrap_or_else(|| cfg.root.clone());
    let largos: BTreeSet<usize> = nombres.iter().map(|n| n.len()).collect();
    let nombres_bytes: BTreeSet<Vec<u8>> =
        nombres.iter().map(|n| n.as_bytes().to_vec()).collect();
    // La lista de archivos se arma en el hilo principal (rutas y el
    // corte de prueba); el escaneo se reparte en lotes si hay núcleos.
    let mut archivos: Vec<(String, Option<String>)> = Vec::new();
    for rel in archivos_para_escanear(&scan_root) {
        let absoluta = scan_root.join(&rel);
        let graph_rel = absoluta
            .strip_prefix(&cfg.root)
            .ok()
            .map(rel_con_slashes);
        let para_test = graph_rel.as_deref().unwrap_or(&rel);
        if pcfg.area_of(para_test) == "test" || mcview_views::signals::es_test("", para_test) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&absoluta) else {
            continue;
        };
        if !meta.is_file() || meta.len() > 5_000_000 {
            continue;
        }
        archivos.push((rel, graph_rel));
    }
    let n_hilos = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(4);
    let mut out: BTreeMap<String, Vec<Mencion>> = BTreeMap::new();
    if n_hilos <= 1 || archivos.len() < 8 {
        out = escanear_lote(&scan_root, &archivos, &nombres_bytes, &largos);
    } else {
        let tamano = archivos.len().div_ceil(n_hilos);
        let lotes: Vec<BTreeMap<String, Vec<Mencion>>> = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for lote in archivos.chunks(tamano) {
                handles.push(scope.spawn(|| {
                    escanear_lote(&scan_root, lote, &nombres_bytes, &largos)
                }));
            }
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_default())
                .collect()
        });
        for lote in lotes {
            for (nombre, lista) in lote {
                out.entry(nombre).or_default().extend(lista);
            }
        }
    }
    for lista in out.values_mut() {
        lista.sort_by(|a, b| a.display.cmp(&b.display).then_with(|| a.line.cmp(&b.line)));
        lista.dedup_by(|a, b| a.display == b.display && a.line == b.line);
    }
    out
}

/// Una pasada de palabras enteras sobre los bytes de un lote de
/// archivos: sin asignar por línea salvo los aciertos, que son pocos.
/// Los nombres se comparan como bytes (un acierto es, por construcción,
/// un nombre válido en UTF-8).
fn escanear_lote(
    scan_root: &std::path::Path,
    lote: &[(String, Option<String>)],
    nombres_bytes: &BTreeSet<Vec<u8>>,
    largos: &BTreeSet<usize>,
) -> BTreeMap<String, Vec<Mencion>> {
    let mut out: BTreeMap<String, Vec<Mencion>> = BTreeMap::new();
    for (rel, graph_rel) in lote {
        let absoluta = scan_root.join(rel);
        let Ok(bytes) = std::fs::read(&absoluta) else {
            continue;
        };
        if bytes[..bytes.len().min(8192)].contains(&0) {
            continue;
        }
        let base = rel.rsplit('/').next().unwrap_or(rel);
        for (i, linea) in bytes.split(|b| *b == b'\n').enumerate() {
            let num = (i + 1) as u32;
            let recortada: &[u8] = {
                let mut desde = 0;
                while desde < linea.len() && matches!(linea[desde], b' ' | b'\t' | b'\r') {
                    desde += 1;
                }
                &linea[desde..]
            };
            let es_export = recortada.starts_with(b"export")
                && recortada.get(6).is_some_and(|b| !es_byte_ident(*b));
            let mut aciertos: Vec<&[u8]> = Vec::new();
            let mut trae_import = false;
            let mut pos = 0;
            while pos < linea.len() {
                if !es_byte_ident(linea[pos]) {
                    pos += 1;
                    continue;
                }
                let inicio = pos;
                while pos < linea.len() && es_byte_ident(linea[pos]) {
                    pos += 1;
                }
                let palabra = &linea[inicio..pos];
                if palabra == b"import" {
                    trae_import = true;
                }
                if largos.contains(&palabra.len()) && nombres_bytes.contains(palabra) {
                    aciertos.push(palabra);
                }
            }
            if aciertos.is_empty() {
                continue;
            }
            let reexport = recortada.starts_with(b"pub use")
                || (es_export && contiene_bytes(linea, b" from "))
                || (base == "__init__.py" && trae_import);
            for palabra in aciertos {
                out.entry(String::from_utf8_lossy(palabra).into_owned())
                    .or_default()
                    .push(Mencion {
                        display: rel.clone(),
                        graph_rel: graph_rel.clone(),
                        line: num,
                        reexport,
                        export: es_export,
                    });
            }
        }
    }
    out
}

/// `resto` y `chequeo` (T-RUST-18O) sobre los muertos listados.
fn marcar_senales(
    index: &Index,
    cfg: &mcview_facts::Config,
    funciones: &[(String, String, String, u32)],
    proven: &BTreeSet<String>,
    filas: &mut [Fila],
) {
    let facts = index.facts_subset::<StatusFacts>();
    let muertos: BTreeSet<String> = filas.iter().map(|f| f.id.clone()).collect();
    let mut esqueletos: BTreeMap<String, String> = BTreeMap::new();
    for (id, name, file, line) in funciones {
        if let Some(esq) = facts.get(file).and_then(|ff| {
            ff.skeletons
                .iter()
                .find(|e| e.line == *line && e.name == *name)
                .and_then(|e| e.skeleton.clone())
        }) {
            esqueletos.insert(id.clone(), esq);
        }
    }
    let min = cfg.min_statements.max(0) as usize;
    let vivos: BTreeSet<String> = esqueletos
        .iter()
        .filter(|(id, _)| !muertos.contains(*id) || proven.contains(*id))
        .map(|(_, esq)| esq.clone())
        .collect();
    let restos = mcview_views::signals::resto_ids(&esqueletos, &muertos, &vivos, min);
    let mut fuentes: BTreeMap<String, String> = BTreeMap::new();
    for f in filas {
        if restos.contains(&f.id) {
            f.senal = Some(Senal::Resto);
            continue;
        }
        // T-RUST-18S: 'chequeo' solo para funciones y métodos en
        // archivos a mano: fuera const/static/tipos (regla 1) y
        // fuera tests por nombre o archivo (regla 2). El código
        // generado (regla 4) ya no está entre las filas.
        if !mcview_views::signals::es_funcion(&f.kind)
            || mcview_views::signals::es_test(&f.name, &f.file)
        {
            continue;
        }
        if mcview_views::signals::nombre_chequeo(&f.name) {
            f.senal = Some(Senal::Chequeo);
            continue;
        }
        let src = fuentes.entry(f.file.clone()).or_insert_with(|| {
            std::fs::read_to_string(cfg.root.join(&f.file)).unwrap_or_default()
        });
        // T-RUST-18S regla 3: el doc solo cuenta en su primera línea.
        let primera = mcview_views::signals::primera_doc(src, f.line, f.end);
        if mcview_views::signals::doc_chequeo(&primera) {
            f.senal = Some(Senal::Chequeo);
        }
    }
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    // T-RUST-19AA (sigue a 19V, M-544): una config desfasada degrada DEAD
    // en silencio. Si lo que `--init` detectaría hoy trae más raíces que
    // las declaradas (convención, API pública, bins/build.rs, tests y
    // ejemplos), una línea por stderr; el JSON de stdout queda intacto.
    // T-OPT-11: la etapa propia del aviso de config desfasada, para medir
    // su CPU aparte del resto de `--status` con `MCVIEW_TIMINGS=1`.
    let aviso = {
        let t = mcview_index::timings::Stage::new("aviso_desfasada");
        let aviso = super::init::aviso_desfasada(
            &ctx.facts_cfg,
            std::path::Path::new(&ctx.cfg_path),
            Some(&ctx.generated),
        );
        t.end();
        aviso
    };
    if let Some(aviso) = aviso {
        eprintln!("  {aviso}");
    }
    let Some(status) = &args.status else { return };
    let index = &mut ctx.index;
    let vgraph = index.views_graph();
    let facts_cfg = ctx.facts_cfg.clone();
    // T-RUST-19AR retorno (M-778): una entrada de `plugin_entrypoints`
    // que no coincide con ninguna función de nivel de módulo no siembra
    // nada (ni `ruta:NOMBRE` ni un nombre inexistente). Avisa por stderr
    // como el aviso de raíces del 19AA; el stdout queda intacto. La
    // coincidencia se lee de lo que el grafo ya sembró por esta razón,
    // no de un re-cálculo: no puede divergir de la siembra.
    if facts_cfg.language == "python" && !facts_cfg.plugin_entrypoints.is_empty() {
        let nombres: BTreeMap<&str, &str> = vgraph
            .symbols
            .iter()
            .map(|s| (s.id.as_str(), s.name.as_str()))
            .collect();
        let sembrados: BTreeSet<&str> = vgraph
            .roots_by_reason
            .get("plugin_entrypoint")
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| nombres.get(id.as_str()).copied())
                    .collect()
            })
            .unwrap_or_default();
        for entrada in &facts_cfg.plugin_entrypoints {
            if !sembrados.contains(entrada.as_str()) {
                eprintln!(
                    "  plugin_entrypoints: {} no coincide con ninguna función de nivel de módulo",
                    display(entrada)
                );
            }
        }
    }
    let Listado {
        filas,
        omitidos_generado,
    } = listado(index, status);
    let limit = usize::try_from(args.limit.max(0)).unwrap_or(usize::MAX);
    // T-RUST-19Q (M-656): procedencia histórica opt-in. Solo sobre las
    // filas que se muestran (tras el límite): cada símbolo cuesta hasta
    // ~24 pases de `git grep` y el camino por defecto queda intacto.
    let t_proc = std::time::Instant::now();
    let procedencia: BTreeMap<String, serde_json::Value> = if args.procedencia {
        filas
            .iter()
            .take(limit)
            .map(|f| {
                let p = crate::procedencia::dead_procedencia(&facts_cfg.root, &f.name);
                (f.id.clone(), p)
            })
            .collect()
    } else {
        BTreeMap::new()
    };
    let costo_proc = t_proc.elapsed();
    if args.json {
        let rows: Vec<serde_json::Value> = filas
            .iter()
            .take(limit)
            .map(|f| {
                let mut obj = f.json(status);
                if args.procedencia {
                    obj.insert(
                        "procedencia".to_owned(),
                        procedencia.get(&f.id).cloned().unwrap_or(serde_json::Value::Null),
                    );
                }
                serde_json::Value::Object(obj)
            })
            .collect();
        if status == "DEAD_CANDIDATE" && omitidos_generado > 0 {
            // El stdout sigue siendo el array de siempre (contrato
            // intacto); el conteo aparte va a stderr.
            eprintln!("  {omitidos_generado} en código generado (omitidos)");
        }
        if status == CONSULTA {
            for grupo in ["unused", "check"] {
                let total = filas.iter().filter(|f| f.group == Some(grupo)).count();
                let mostrados = filas
                    .iter()
                    .take(limit)
                    .filter(|f| f.group == Some(grupo))
                    .count();
                if total > mostrados {
                    eprintln!(
                        "  {grupo}: {} omitted by --limit ({total} symbols)",
                        total - mostrados
                    );
                }
            }
        } else if filas.len() > rows.len() {
            // T-RUST-19GN: the stdout array keeps its shape (a list has
            // nowhere to put the total); the cut is named on stderr,
            // like the generated count above and the CONSULTA groups.
            eprintln!(
                "  {} omitted by --limit (showing {} of {} symbols) — raise --limit to see the rest",
                filas.len() - rows.len(),
                rows.len(),
                filas.len()
            );
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(serde_json::Value::Array(rows)))
                .unwrap()
        );
        if args.procedencia {
            eprintln!(
                "  procedencia: {:.1}s sobre {} símbolos",
                costo_proc.as_secs_f64(),
                procedencia.len()
            );
            eprintln!("  {}", crate::procedencia::AVISO);
        }
    } else if status == CONSULTA {
        // T-RUST-19FI (since 0.7.0): la consulta se presenta en sus dos
        // grupos —`unused` y después `check`—, agrupada por carpeta.
        // El encabezado dice que no es un nivel (la glosa) y cuántas
        // filas dejó fuera `--limit` por grupo.
        let total = |grupo: &str| filas.iter().filter(|f| f.group == Some(grupo)).count();
        println!("{status} — {}", glosa(status));
        println!(
            "  {} symbols: {} unused, {} check\n",
            filas.len(),
            total("unused"),
            total("check")
        );
        let mut grupo_actual: Option<&str> = None;
        let mut carpeta_actual: Option<String> = None;
        for f in filas.iter().take(limit) {
            let grupo = f.group.unwrap_or("check");
            if grupo_actual != Some(grupo) {
                println!("{} ({})", display(grupo), total(grupo));
                grupo_actual = Some(grupo);
                carpeta_actual = None;
            }
            let carpeta = carpeta_de(&f.file).to_owned();
            if carpeta_actual.as_deref() != Some(carpeta.as_str()) {
                println!("  {}", display(&carpeta));
                carpeta_actual = Some(carpeta);
            }
            let mark = if f.probado { "  [EXECUTED]" } else { "" };
            println!(
                "    {:8} {:34} {}{}  [{}]",
                display(&f.kind),
                display(&f.name),
                display(&f.loc()),
                mark,
                display(f.reason.as_deref().unwrap_or(""))
            );
        }
        for grupo in ["unused", "check"] {
            let mostrados = filas
                .iter()
                .take(limit)
                .filter(|f| f.group == Some(grupo))
                .count();
            let tot = total(grupo);
            if tot > mostrados {
                println!(
                    "  {grupo}: {} omitted by --limit ({tot} symbols)",
                    tot - mostrados
                );
            }
        }
        if args.procedencia {
            println!(
                "  procedencia: {:.1}s sobre {} símbolos",
                costo_proc.as_secs_f64(),
                procedencia.len()
            );
            println!("  {}", crate::procedencia::AVISO);
        }
    } else {
        println!("{status} — {}", glosa(status));
        println!("  {} symbols\n", filas.len());
        for f in filas.iter().take(limit) {
            let mark = if f.probado { "  [EXECUTED]" } else { "" };
            let tag = match f.senal {
                Some(Senal::Resto) => "  [resto]",
                Some(Senal::Chequeo) => "  [chequeo]",
                None => "",
            };
            println!("  {:8} {:34} {}{}{}", display(&f.kind), display(&f.name), display(&f.loc()), mark, tag);
            if let Some(p) = procedencia.get(&f.id) {
                println!("    procedencia: {}", resume_dead(p));
            }
        }
        // T-RUST-19GN: name the cut (same line as the `--json` stderr
        // notice) only when `--limit` actually dropped rows.
        let mostrados = filas.iter().take(limit).count();
        if filas.len() > mostrados {
            println!(
                "  {} omitted by --limit (showing {} of {} symbols) — raise --limit to see the rest",
                filas.len() - mostrados,
                mostrados,
                filas.len()
            );
        }
        if omitidos_generado > 0 {
            println!("  {omitidos_generado} en código generado (omitidos)");
        }
        if args.procedencia {
            println!(
                "  procedencia: {:.1}s sobre {} símbolos",
                costo_proc.as_secs_f64(),
                procedencia.len()
            );
            println!("  {}", crate::procedencia::AVISO);
        }
    }
    return;
}

/// Una línea legible de la procedencia de un muerto para la salida texto.
fn resume_dead(p: &serde_json::Value) -> String {
    let clase = p.get("clase").and_then(|c| c.as_str()).unwrap_or("?");
    match clase {
        "quedó huérfana" | "nació sin uso" => {
            let commit = display(p.get("commit").and_then(|c| c.as_str()).unwrap_or("?"));
            let fecha = display(p.get("fecha").and_then(|c| c.as_str()).unwrap_or("?"));
            let asunto = display(p.get("asunto").and_then(|c| c.as_str()).unwrap_or(""));
            let confianza = display(p.get("confianza").and_then(|c| c.as_str()).unwrap_or("?"));
            format!("{clase} en {commit} ({fecha}) «{asunto}» [confianza {confianza}]")
        }
        _ => {
            let detalle = display(
                p.get("detalle")
                    .or_else(|| p.get("motivo"))
                    .and_then(|c| c.as_str())
                    .unwrap_or("?"),
            );
            format!("{}: {detalle}", display(clase))
        }
    }
}
