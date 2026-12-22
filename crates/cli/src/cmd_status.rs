use super::cmd_common::glosa;
use super::Ctx;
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
                    "  plugin_entrypoints: {entrada} no coincide con ninguna función de nivel de módulo"
                );
            }
        }
    }
    let census = ctx.census.clone();
    let proven = ctx.proven.clone();
    let generated = ctx.generated.clone();
    // Ficha propia (sin pedir prestado el grafo) para poder leer los
    // hechos del índice después sin pelear con el borrow.
    struct Ficha {
        name: String,
        kind: String,
        file: String,
        line: u32,
        end: u32,
    }
    impl Ficha {
        fn loc(&self) -> String {
            format!("{}:{}", self.file, self.line)
        }
    }
    let fichas: BTreeMap<String, Ficha> = vgraph
        .symbols
        .iter()
        .map(|s| {
            (
                s.id.clone(),
                Ficha {
                    name: s.name.clone(),
                    kind: s.kind.clone(),
                    file: s.file.clone(),
                    line: s.line,
                    end: s.end,
                },
            )
        })
        .collect();
    let mut chosen: Vec<&String> = census
        .levels
        .get(status)
        .map(|ids| ids.iter().collect())
        .unwrap_or_default();
    // T-RUST-18K (área `generated`, M-417): los DEAD_CANDIDATE de código
    // generado no se listan; se cuentan aparte con su línea. El grafo
    // los conserva, así que lo que solo el generado usa sigue vivo.
    let mut omitidos_generado = 0usize;
    if status == "DEAD_CANDIDATE" {
        let mut fuera = Vec::new();
        let mut dentro = Vec::new();
        for sid in chosen {
            let es_generado = fichas
                .get(sid.as_str())
                .map(|s| generated.contains(s.file.as_str()))
                .unwrap_or(false);
            if es_generado {
                fuera.push(sid);
            } else {
                dentro.push(sid);
            }
        }
        omitidos_generado = fuera.len();
        chosen = dentro;
    }
    // Señales solo sobre DEAD_CANDIDATE: la candidatura la decide el
    // grafo y aquí no se toca.
    let mut senal: BTreeMap<String, mcview_views::signals::Senal> = BTreeMap::new();
    if status == "DEAD_CANDIDATE" {
        use mcview_views::signals::Senal;
        let facts = index.facts_subset::<StatusFacts>();
        let muertos: BTreeSet<String> = chosen.iter().map(|s| (*s).clone()).collect();
        let mut esqueletos: BTreeMap<String, String> = BTreeMap::new();
        for (id, f) in &fichas {
            if f.kind != "function" {
                continue;
            }
            if let Some(esq) = facts.get(&f.file).and_then(|ff| {
                ff.skeletons
                    .iter()
                    .find(|e| e.line == f.line && e.name == f.name)
                    .and_then(|e| e.skeleton.clone())
            }) {
                esqueletos.insert(id.clone(), esq);
            }
        }
        let min = facts_cfg.min_statements.max(0) as usize;
        let vivos: BTreeSet<String> = esqueletos
            .iter()
            .filter(|(id, _)| !muertos.contains(*id) || proven.contains(*id))
            .map(|(_, esq)| esq.clone())
            .collect();
        for id in mcview_views::signals::resto_ids(&esqueletos, &muertos, &vivos, min) {
            senal.insert(id, Senal::Resto);
        }
        let mut fuentes: BTreeMap<&str, String> = BTreeMap::new();
        for sid in &muertos {
            if senal.contains_key(sid.as_str()) {
                continue;
            }
            let Some(f) = fichas.get(sid.as_str()) else {
                continue;
            };
            // T-RUST-18S: 'chequeo' solo para funciones y métodos en
            // archivos a mano: fuera const/static/tipos (regla 1),
            // fuera tests por nombre o archivo (regla 2) y fuera
            // código generado — 18K ya lo aparta de `muertos`, este
            // guarda es cinturón (regla 4).
            if !mcview_views::signals::es_funcion(&f.kind) {
                continue;
            }
            if mcview_views::signals::es_test(&f.name, &f.file) {
                continue;
            }
            if generated.contains(f.file.as_str()) {
                continue;
            }
            if mcview_views::signals::nombre_chequeo(&f.name) {
                senal.insert((*sid).clone(), Senal::Chequeo);
                continue;
            }
            let src = fuentes.entry(f.file.as_str()).or_insert_with(|| {
                std::fs::read_to_string(facts_cfg.root.join(&f.file)).unwrap_or_default()
            });
            // T-RUST-18S regla 3: el doc solo cuenta en su primera línea.
            let primera = mcview_views::signals::primera_doc(src, f.line, f.end);
            if mcview_views::signals::doc_chequeo(&primera) {
                senal.insert((*sid).clone(), Senal::Chequeo);
            }
        }
    }
    chosen.sort_by(|a, b| {
        let (ra, rb) = (
            senal.get(*a).map(|s| s.rango()).unwrap_or(u8::MAX),
            senal.get(*b).map(|s| s.rango()).unwrap_or(u8::MAX),
        );
        let (fa, fb) = (
            fichas.get(*a).map(|s| s.file.as_str()).unwrap_or(""),
            fichas.get(*b).map(|s| s.file.as_str()).unwrap_or(""),
        );
        ra.cmp(&rb).then_with(|| fa.cmp(fb)).then_with(|| a.cmp(b))
    });
    let limit = usize::try_from(args.limit.max(0)).unwrap_or(usize::MAX);
    // T-RUST-19Q (M-656): procedencia histórica opt-in. Solo sobre las
    // filas que se muestran (tras el límite): cada símbolo cuesta hasta
    // ~24 pases de `git grep` y el camino por defecto queda intacto.
    let t_proc = std::time::Instant::now();
    let procedencia: BTreeMap<String, serde_json::Value> = if args.procedencia {
        chosen
            .iter()
            .take(limit)
            .filter_map(|sid| {
                fichas.get(*sid).map(|s| {
                    let p = crate::procedencia::dead_procedencia(&facts_cfg.root, &s.name);
                    ((*sid).clone(), p)
                })
            })
            .collect()
    } else {
        BTreeMap::new()
    };
    let costo_proc = t_proc.elapsed();
    if args.json {
        let rows: Vec<serde_json::Value> = chosen
            .iter()
            .take(limit)
            .filter_map(|sid| {
                fichas.get(*sid).map(|s| {
                    let mut obj = serde_json::Map::new();
                    obj.insert("name".to_owned(), serde_json::json!(s.name));
                    obj.insert("kind".to_owned(), serde_json::json!(s.kind));
                    obj.insert("loc".to_owned(), serde_json::json!(s.loc()));
                    obj.insert(
                        "status".to_owned(),
                        serde_json::json!(if proven.contains(*sid) {
                            "ALIVE_PROVEN"
                        } else {
                            status.as_str()
                        }),
                    );
                    obj.insert(
                        "señal".to_owned(),
                        serde_json::json!(senal.get(*sid).map(|x| x.as_str())),
                    );
                    if args.procedencia {
                        obj.insert(
                            "procedencia".to_owned(),
                            procedencia.get(*sid).cloned().unwrap_or(serde_json::Value::Null),
                        );
                    }
                    serde_json::Value::Object(obj)
                })
            })
            .collect();
        if status == "DEAD_CANDIDATE" && omitidos_generado > 0 {
            // El stdout sigue siendo el array de siempre (contrato
            // intacto); el conteo aparte va a stderr.
            eprintln!("  {omitidos_generado} en código generado (omitidos)");
        }
        println!("{}", serde_json::to_string_pretty(&rows).unwrap());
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
        println!("  {} symbols\n", chosen.len());
        for sid in chosen.iter().take(limit) {
            if let Some(s) = fichas.get(*sid) {
                let mark = if proven.contains(*sid) {
                    "  [EXECUTED]"
                } else {
                    ""
                };
                let tag = match senal.get(*sid) {
                    Some(mcview_views::signals::Senal::Resto) => "  [resto]",
                    Some(mcview_views::signals::Senal::Chequeo) => "  [chequeo]",
                    None => "",
                };
                println!("  {:8} {:34} {}{}{}", s.kind, s.name, s.loc(), mark, tag);
                if let Some(p) = procedencia.get(*sid) {
                    println!("    procedencia: {}", resume_dead(p));
                }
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
            let commit = p.get("commit").and_then(|c| c.as_str()).unwrap_or("?");
            let fecha = p.get("fecha").and_then(|c| c.as_str()).unwrap_or("?");
            let asunto = p.get("asunto").and_then(|c| c.as_str()).unwrap_or("");
            let confianza = p.get("confianza").and_then(|c| c.as_str()).unwrap_or("?");
            format!("{clase} en {commit} ({fecha}) «{asunto}» [confianza {confianza}]")
        }
        _ => {
            let detalle = p
                .get("detalle")
                .or_else(|| p.get("motivo"))
                .and_then(|c| c.as_str())
                .unwrap_or("?");
            format!("{clase}: {detalle}")
        }
    }
}
