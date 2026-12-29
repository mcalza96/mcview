use super::cmd_common::{json_for_display, py_float};
use mcview_views::display::display;
use mcview_index::Index;
use std::collections::BTreeSet;

/// Una definición que el punto A de T-RUST-19GR nombra: lo que el índice
/// ya conoce de un símbolo, con su área declarada y si es de pruebas.
struct NameHit {
    name: String,
    kind: String,
    file: String,
    line: u32,
    area: String,
    test: bool,
}

fn hit(
    s: &mcview_views::graph::Symbol,
    pcfg: &mcview_views::config::ProjectConfig,
    test_scope: &mcview_index::TestScope<'_>,
) -> NameHit {
    let area = pcfg.area_of(&s.file).to_owned();
    NameHit {
        name: s.name.clone(),
        kind: s.kind.clone(),
        file: s.file.clone(),
        line: s.line,
        test: area == "test" || test_scope.is_test(&s.file, s.line, &s.name),
        area,
    }
}

/// `nombre(a, b)` se lee como `nombre`: se quita la lista de parámetros.
fn limpia_nombre(s: &str) -> String {
    s.trim()
        .split('(')
        .next()
        .unwrap_or("")
        .trim()
        .to_owned()
}

/// Sufijo `.` más 1 a 5 letras al final (`Cosa.run`, `notas.md`): forma
/// de ruta salvo que el índice conozca ese nombre calificado (punto A/B).
fn sufijo_punto_corto(s: &str) -> bool {
    match s.rfind('.') {
        Some(i) if i > 0 => {
            let suf = &s[i + 1..];
            (1..=5).contains(&suf.chars().count()) && suf.chars().all(|c| c.is_alphabetic())
        }
        _ => false,
    }
}

/// Las definiciones de `consulta` según la resolución de `--orient`
/// (`resolve`), nada más: un nombre pelado, `Tipo::metodo`,
/// `modulo::funcion` o la forma con punto equivalente. Sin destino de
/// símbolo no hay definiciones, y nunca se responde sobre otro nombre.
fn definiciones_en(
    graph: &mcview_views::graph::Graph,
    pcfg: &mcview_views::config::ProjectConfig,
    test_scope: &mcview_index::TestScope<'_>,
    consulta: &str,
) -> Vec<NameHit> {
    use mcview_views::orient::{resolve, ResolveOutcome};
    let target = match resolve(graph, pcfg, consulta) {
        ResolveOutcome::Target(t) if t.kind == "symbol" => t,
        _ => return Vec::new(),
    };
    let mut syms: Vec<&mcview_views::graph::Symbol> = Vec::new();
    let mut vistos: BTreeSet<&str> = BTreeSet::new();
    if let Some(ids) = &target.symbol_ids {
        for id in ids {
            if let Some(s) = graph.symbol(id) {
                if vistos.insert(s.id.as_str()) {
                    syms.push(s);
                }
            }
        }
    } else {
        // Nombre pelado o calificado sin ids: las choices que la
        // resolución conservó (producto primero); las externas separadas
        // solo cuentan si no quedó ninguna de producto.
        let choices = if !target.choices.is_empty() {
            &target.choices
        } else {
            &target.excluded
        };
        for c in choices {
            if let Some(s) = graph
                .symbols
                .iter()
                .find(|s| s.file == c.file && s.name == c.name && s.line == c.line)
            {
                if vistos.insert(s.id.as_str()) {
                    syms.push(s);
                }
            }
        }
    }
    syms.into_iter()
        .map(|s| hit(s, pcfg, test_scope))
        .collect()
}

/// Respaldo estrecho para una consulta calificada que la resolución de
/// `--orient` no alcanzó: valida el segmento dueño contra el dueño real
/// del grafo, su módulo definidor o el tipo que encierra la definición.
fn definiciones_por_segmentos(
    graph: &mcview_views::graph::Graph,
    pcfg: &mcview_views::config::ProjectConfig,
    test_scope: &mcview_index::TestScope<'_>,
    consulta: &str,
) -> Vec<NameHit> {
    let normalizada = consulta.replace('.', "::");
    let segs: Vec<&str> = normalizada.split("::").filter(|s| !s.is_empty()).collect();
    if segs.len() < 2 {
        return Vec::new();
    }
    let (owner, last) = (segs[segs.len() - 2], segs[segs.len() - 1]);
    let mut hits = Vec::new();
    for s in graph.symbols.iter().filter(|s| s.name == last) {
        let dueno_calza = graph.dueno.get(&s.id).is_some_and(|d| {
            d == owner
                || d.ends_with(&format!("::{owner}"))
                || d.ends_with(&format!(".{owner}"))
        });
        let modulo_calza = graph
            .symmod
            .get(&s.id)
            .is_some_and(|m| m.split([':', '.']).any(|seg| seg == owner));
        let archivo = s.file.rsplit('/').next().unwrap_or(&s.file);
        let stem_calza = archivo
            .rsplit_once('.')
            .map(|(stem, _)| stem == owner)
            .unwrap_or(false);
        let encierra = graph.symbols.iter().any(|t| {
            t.file == s.file
                && t.name == owner
                && t.id != s.id
                && t.line <= s.line
                && s.end <= t.end
        });
        if dueno_calza || modulo_calza || stem_calza || encierra {
            hits.push(hit(s, pcfg, test_scope));
        }
    }
    hits
}

/// Todas las definiciones exactas de un nombre, en el orden estable del
/// punto A (producto antes que pruebas, luego archivo y línea), y el
/// total de símbolos que el índice conoce. Un nombre pelado se compara
/// directo: `resolve` prefiere un módulo o una ruta que se llame igual, y
/// aquí eso ocultaría la definición. Uno calificado valida su dueño, y
/// si no calza queda la resolución de `--orient` (`archivo::nombre`).
fn definiciones_de_nombre(idx: &mut Index, consulta: &str) -> (Vec<NameHit>, usize) {
    let graph = idx.views_graph().clone();
    let pcfg = idx.project_config().clone();
    let total = graph.symbols.len();
    let test_scope = idx.test_scope();
    let mut hits: Vec<NameHit> = if consulta.contains('.') || consulta.contains("::") {
        let h = definiciones_por_segmentos(&graph, &pcfg, &test_scope, consulta);
        if h.is_empty() { definiciones_en(&graph, &pcfg, &test_scope, consulta) } else { h }
    } else {
        graph
            .symbols
            .iter()
            .filter(|s| s.name == consulta)
            .map(|s| hit(s, &pcfg, &test_scope))
            .collect()
    };
    hits.sort_by(|a, b| {
        a.test
            .cmp(&b.test)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.kind.cmp(&b.kind))
    });
    (hits, total)
}

/// El objeto JSON del punto A, compartido por la CLI y por MCP.
fn valor_nombre(idx: &Index, consulta: &str, hits: &[NameHit], symbols: usize) -> serde_json::Value {
    let mut v = serde_json::json!({
        "query": consulta,
        "kind": "name",
        "defined": hits
            .iter()
            .map(|h| serde_json::json!({
                "name": h.name,
                "kind": h.kind,
                "file": h.file,
                "line": h.line,
                "area": h.area,
            }))
            .collect::<Vec<_>>(),
        "symbols": symbols,
    });
    // Sin definición: dónde está escrita la palabra, si lo está. Python y
    // TypeScript tienen constantes de módulo que el índice no guarda.
    if hits.is_empty() {
        let escrita: Vec<_> = idx
            .files_writing_name(consulta)
            .iter()
            .map(|(f, l, _)| serde_json::json!({"file": f, "line": l}))
            .collect();
        if !escrita.is_empty() {
            v["written_in"] = escrita.into();
        }
    }
    v
}

/// `mcview_exists` con `name` (punto D): el mismo objeto que la CLI con
/// `--json`. Sin config válida devuelve el mismo error que abrir el
/// índice, como la vía de archivo.
pub(crate) fn exists_by_name_value(cfg_path: &str, raw: &str) -> Result<serde_json::Value, String> {
    let mut idx = Index::open(std::path::Path::new(cfg_path))?;
    let consulta = limpia_nombre(raw);
    let (hits, total) = definiciones_de_nombre(&mut idx, &consulta);
    Ok(valor_nombre(&idx, &consulta, &hits, total))
}

/// La salida del punto A ya resuelta: texto o el JSON de arriba.
fn imprime_nombre(idx: &mut Index, consulta: &str, json: bool) {
    let (hits, total) = definiciones_de_nombre(idx, consulta);
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(valor_nombre(idx, consulta, &hits, total)))
                .unwrap()
        );
        return;
    }
    let escrita = if hits.is_empty() { idx.files_writing_name(consulta) } else { Vec::new() };
    if !escrita.is_empty() {
        println!(
            "  no indexed symbol is named {}, but {} file(s) write that word:",
            display(consulta),
            escrita.len()
        );
        for (f, l, t) in escrita.iter().take(3) {
            let corto: String = t.chars().take(100).collect();
            println!("  · {}:{l}  {}", display(f), display(&corto));
        }
        if escrita.len() > 3 {
            println!("  (+{} more)", escrita.len() - 3);
        }
        return;
    }
    if hits.is_empty() {
        println!(
            "  nothing is named {} among the {} symbols mcview indexes in this project",
            display(consulta),
            total
        );
        println!(
            "  this does not rule out the same function under another name; \
             check a draft with `mcview --exists - --lang ID`"
        );
        return;
    }
    for h in hits.iter().take(10) {
        println!(
            "  · {} {} in {}:{}",
            display(&h.kind),
            display(&h.name),
            display(&h.file),
            h.line
        );
    }
    if hits.len() > 10 {
        println!("  (+{} more)", hits.len() - 10);
    }
    let h = &hits[0];
    println!(
        "  mcview --orient {}::{}",
        display(&h.file),
        display(&h.name)
    );
}

/// Archivos analizados con el mismo nombre de archivo que `ruta`
/// (hasta 5, en orden), para el punto B.
fn homonimos(idx: &mut Index, ruta: &str) -> Vec<String> {
    let base = ruta.rsplit(['/', '\\']).next().unwrap_or(ruta);
    if base.is_empty() {
        return Vec::new();
    }
    // Solo las claves recolectadas: nombrar homónimos no debe derivar
    // el grafo entero.
    let files: BTreeSet<String> = idx.collected_files().into_iter().collect();
    files
        .into_iter()
        .filter(|f| f.rsplit('/').next() == Some(base))
        .take(5)
        .collect()
}

/// El punto B: la ruta todavía no está escrita. Sale 1, sin el error
/// crudo del sistema.
fn sale_ruta_no_escrita(ruta: &str, homonimos: &[String]) -> ! {
    eprintln!(
        "mcview: {} is not written yet, nothing was compared (os error 2).",
        display(ruta)
    );
    eprintln!("  Ask by name instead: `mcview --exists NAME`");
    eprintln!("  Or with a draft: `mcview --exists - --lang ID`");
    if !homonimos.is_empty() {
        eprintln!(
            "  Analyzed files with the same file name: {}",
            homonimos.iter().map(|f| display(f)).collect::<Vec<_>>().join(", ")
        );
    }
    super::cmd_common::warn_state_link();
    std::process::exit(1);
}

/// T-RUST-19GN: the compared/not-compared split, as additive JSON fields
/// (`compared` / `not_compared`) — present only when some candidate
/// functions were too small to compare by shape, so an answer where
/// everything was compared keeps its exact shape. Shared by the CLI
/// `--json` and the MCP tool, which carry the same datum.
pub(crate) fn add_compared_counts(v: &mut serde_json::Value, new: usize, too_small: usize) {
    if too_small == 0 {
        return;
    }
    if let serde_json::Value::Object(m) = v {
        m.insert(
            "compared".to_owned(),
            serde_json::json!(new.saturating_sub(too_small)),
        );
        m.insert("not_compared".to_owned(), serde_json::json!(too_small));
    }
}

/// `mcview.py --exists`: lee el candidato (o stdin con `-`), consulta el
/// índice de `mcview-index` y reporta. Un archivo que no se puede leer
/// sale con código 1 y el errno visible; el traceback de CPython es el
/// delta declarado.
/// The candidate's language comes from its extension, or `--lang` (T-RUST-19CJ);
/// an extension no language reads exits 2 instead of answering «nothing
/// similar», which would read as «it does not exist».
///
/// T-RUST-19GR: el argumento se lee en este orden — `-` (stdin), un
/// archivo que existe (como siempre, salvo el punto C al imprimir), una
/// ruta que todavía no está escrita (punto B) y, por último, un nombre
/// (punto A). La vía de archivo no abre el índice completo, como hoy.
pub(crate) fn run_exists(cfg_path: &str, file_arg: &str, lang: Option<&str>, json: bool) {
    use std::io::Read;
    let ruta = std::path::Path::new(file_arg);
    let con_separador =
        (file_arg.contains('/') || file_arg.contains('\\')) && !file_arg.contains("::");
    // Una carpeta que se llama como una función definida: se pregunta por
    // la función. Sin definición, la carpeta da su error de siempre.
    let carpeta_homonima = ruta.is_dir()
        && !con_separador
        && Index::open(std::path::Path::new(cfg_path))
            .is_ok_and(|mut i| i.views_graph().symbols.iter().any(|s| s.name == file_arg));
    if file_arg != "-" && (!ruta.exists() || carpeta_homonima) {
        let consulta = limpia_nombre(file_arg);
        let forma_de_ruta = con_separador
            || mcview_extract::entry_for_path(&consulta).is_some()
            || sufijo_punto_corto(&consulta);
        if con_separador {
            let homonimos = match Index::open(std::path::Path::new(cfg_path)) {
                Ok(mut idx) => homonimos(&mut idx, file_arg),
                Err(_) => Vec::new(),
            };
            sale_ruta_no_escrita(file_arg, &homonimos);
        }
        if forma_de_ruta {
            // Extensión conocida o sufijo corto: ruta, salvo que el
            // índice conozca ese nombre calificado.
            match Index::open(std::path::Path::new(cfg_path)) {
                Ok(mut idx) => {
                    let (hits, _) = definiciones_de_nombre(&mut idx, &consulta);
                    if hits.is_empty() {
                        let homonimos = homonimos(&mut idx, file_arg);
                        sale_ruta_no_escrita(file_arg, &homonimos);
                    }
                    imprime_nombre(&mut idx, &consulta, json);
                    return;
                }
                Err(_) => sale_ruta_no_escrita(file_arg, &[]),
            }
        }
        // Un nombre: la misma vía del punto A en frío. Sin config válida,
        // el mismo error de hoy al abrir el índice.
        match Index::open(std::path::Path::new(cfg_path)) {
            Ok(mut idx) => {
                imprime_nombre(&mut idx, &consulta, json);
                return;
            }
            Err(e) => {
                eprintln!("{e}");
                super::cmd_common::warn_state_link();
                std::process::exit(1);
            }
        }
    }
    let (src, rel) = if file_arg == "-" {
        let mut s = String::new();
        match std::io::stdin().lock().read_to_string(&mut s) {
            Ok(_) => (s, "<stdin>".to_owned()),
            Err(e) => {
                eprintln!("{e}");
                super::cmd_common::warn_state_link();
                std::process::exit(1);
            }
        }
    } else {
        match std::fs::read_to_string(file_arg) {
            Ok(s) => (s, file_arg.to_owned()),
            Err(e) => {
                eprintln!("{e}");
                super::cmd_common::warn_state_link();
                std::process::exit(1);
            }
        }
    };
    let lang = match Index::exists_language(&rel, lang) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("mcview: {e}");
            super::cmd_common::warn_state_link();
            std::process::exit(2);
        }
    };
    let r = match Index::exists_from_config(std::path::Path::new(cfg_path), &src, &rel, lang) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            super::cmd_common::warn_state_link();
            std::process::exit(1);
        }
    };
    if json {
        let mut v = json_for_display(serde_json::to_value(&r).unwrap());
        add_compared_counts(&mut v, r.new, r.too_small.len());
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return;
    }
    if r.new == 0 {
        println!("  no {lang} functions or classes found in {}: nothing to compare", display(&rel));
        return;
    }
    // On stderr: the answer on stdout keeps its form for whoever parses it.
    if let Some(note) = mcview_views::duplicates::too_small_note(&r.too_small) {
        eprintln!("  {note}");
    }
    if r.other_names > 0 {
        eprintln!(
            "  {} function(s) with the shape of an existing one but other names inside, not listed",
            r.other_names
        );
    }
    if r.by_shape.is_empty() && r.by_name.is_empty() {
        if r.too_small.is_empty() {
            // Everything was compared: the sentence stays identical.
            println!("  nothing similar among the {} symbols analyzed", r.new);
        } else {
            // T-RUST-19GN: do not claim the un-compared ones were
            // checked. `r.new` counts every candidate symbol, but the
            // too-small ones were never compared by shape (the stderr
            // note above names them); say both counts on stdout, where
            // the claim itself lives.
            let compared = r.new.saturating_sub(r.too_small.len());
            println!(
                "  nothing similar among the {compared} symbols compared by shape ({} too small to compare by shape, not checked for near copies)",
                r.too_small.len()
            );
        }
        return;
    }
    for c in &r.by_shape {
        // T-RUST-19DH: say which signal found it. `shape` keeps the
        // original line verbatim; `calls`/`both` name the second one.
        match c.signal.as_str() {
            "calls" => println!(
                "  ⚠ {}: shares calls/fields with {} (overlap {})",
                display(&c.name),
                display(&c.already_in),
                py_float(c.overlap)
            ),
            "both" => println!(
                "  ⚠ {}: {} shape (jaccard {}) and shares calls/fields with {}",
                display(&c.name),
                display(&c.kind),
                py_float(c.jaccard),
                display(&c.already_in)
            ),
            _ => println!(
                "  ⚠ {}: {} shape (jaccard {}) to {}",
                display(&c.name),
                display(&c.kind),
                py_float(c.jaccard),
                display(&c.already_in)
            ),
        }
    }
    // T-RUST-19GR punto C: tras los avisos con cuerpo, una sola línea
    // por nombre con dos o más coincidencias; con una sola, su línea de
    // siempre, idéntica. El JSON no cambia.
    let mut grupos: Vec<(&str, Vec<&mcview_views::exists::NameMatch>)> = Vec::new();
    for c in &r.by_name {
        match grupos.iter_mut().find(|(n, _)| *n == c.name.as_str()) {
            Some((_, lugares)) => lugares.push(c),
            None => grupos.push((c.name.as_str(), vec![c])),
        }
    }
    for (nombre, lugares) in &grupos {
        // `by_name` trae los tres primeros lugares de hoy; el total real
        // de definiciones viaja aparte en el resultado (sin tocar el JSON).
        let total = r
            .name_totals
            .get(*nombre)
            .copied()
            .unwrap_or_else(|| lugares.len());
        if total == 1 {
            let c = lugares[0];
            println!(
                "  · {}: there is already a {} with that name in {}",
                display(&c.name),
                display(&c.kind),
                display(&c.already_in)
            );
        } else {
            let mut primeros: Vec<String> = Vec::new();
            for c in lugares.iter().take(3) {
                if !primeros.contains(&display(&c.already_in)) {
                    primeros.push(display(&c.already_in));
                }
            }
            let mut linea = format!(
                "  · {}: {} definitions already have that name: {}",
                display(nombre),
                total,
                primeros.join(", ")
            );
            if total > 3 {
                linea.push_str(&format!(" (+{} more)", total - 3));
            }
            println!("{linea}");
        }
    }
}
