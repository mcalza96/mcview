use super::cmd_common::{glosa, json_for_display};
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
        })
        .collect();
    let mut omitidos_generado = 0usize;
    // Señales solo sobre DEAD_CANDIDATE: la candidatura la decide el
    // grafo y aquí no se toca.
    if status == "DEAD_CANDIDATE" {
        let funciones: Vec<(String, String, String, u32)> = vgraph
            .symbols
            .iter()
            .filter(|s| s.kind == "function")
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
