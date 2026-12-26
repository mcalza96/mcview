//! T-RUST-19FC (views): the impact chain shows why it can be
//! trusted — each product row carries the proof of its step (the
//! real use line and its text, cut to 120 chars) and an `evidence`
//! block counts the steps followed by the classes the graph itself
//! distinguishes, plus the ambiguous uses of EVERY symbol on the
//! chain split by whether their file is already listed.
//!
//! The graph is synthetic (invented names, `/` paths). A language
//! with files on disk is covered in the CLI tests of this ticket.

use std::collections::{BTreeMap, BTreeSet};

use mcview_views::graph::{Graph, Symbol, ViaUse};
use mcview_views::orient::{
    impact_with_lines, SymbolImpact, MAX_USES_TEXT,
};
use mcview_views::ProjectConfig;

fn simbolo(id: &str, file: &str, name: &str, line: u32, end: u32) -> Symbol {
    Symbol {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: "function".to_owned(),
        file: file.to_owned(),
        line,
        end,
    }
}

fn aristas(pares: &[(&str, &str)]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (o, d) in pares {
        out.entry((*o).to_owned()).or_default().push((*d).to_owned());
    }
    out
}

fn niveles(pares: &[(&str, &str)]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (estado, id) in pares {
        out.entry((*estado).to_owned()).or_default().push((*id).to_owned());
    }
    out
}

fn cfg19() -> ProjectConfig {
    ProjectConfig {
        areas: [("test".to_owned(), vec!["tests/".to_owned()])]
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

/// Textos de línea por `(archivo, línea)`; lo que no está, no se pudo leer.
fn lector(
    textos: &BTreeMap<(String, u32), String>,
) -> impl Fn(&str, u32) -> String + '_ {
    move |file: &str, line: u32| {
        textos
            .get(&(file.to_owned(), line))
            .cloned()
            .unwrap_or_default()
    }
}

fn cadena19fc<F>(
    g: &Graph,
    levels: &BTreeMap<String, Vec<String>>,
    test_sym: &F,
    target: &str,
    textos: &BTreeMap<(String, u32), String>,
) -> Vec<SymbolImpact>
where
    F: Fn(&str, u32, &str) -> bool,
{
    impact_with_lines(g, &cfg19(), levels, test_sym, &lector(textos), target)
        .unwrap_or_else(|e| panic!("impact({target}) resolves: {e:?}"))
}

fn fila<'a>(imp: &'a SymbolImpact, file: &str) -> &'a mcview_views::orient::ImpactRow {
    imp.product
        .iter()
        .chain(imp.other.iter())
        .find(|r| r.file == file)
        .unwrap_or_else(|| panic!("row for {file}: {imp:?}"))
}

/// objetivo <- directo <- cima (direct calls), objetivo <- via
/// por_constante <- fuera (module-level constant), and a
/// module-level use in src/modulo19fc.rs naming objetivo in a table.
fn grafo_clases() -> (Graph, BTreeMap<String, Vec<String>>) {
    let objetivo = "src/objetivo19fc.rs:1:objetivo19fc";
    let directo = "src/directo19fc.rs:10:directo19fc";
    let cima = "src/cima19fc.rs:40:cima19fc";
    let por_constante = "src/tabla19fc.rs:30:por_constante19fc";
    let fuera = "src/fuera19fc.rs:50:fuera19fc";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo19fc.rs", "objetivo19fc", 1, 5),
            simbolo(directo, "src/directo19fc.rs", "directo19fc", 10, 14),
            simbolo(cima, "src/cima19fc.rs", "cima19fc", 40, 44),
            simbolo(por_constante, "src/tabla19fc.rs", "por_constante19fc", 30, 34),
            simbolo(fuera, "src/fuera19fc.rs", "fuera19fc", 50, 54),
        ],
        strong_edges: aristas(&[
            (directo, objetivo),
            (cima, directo),
            (fuera, por_constante),
        ]),
        edges: aristas(&[
            (directo, objetivo),
            (cima, directo),
            (fuera, por_constante),
        ]),
        call_order: BTreeMap::from([
            (directo.to_owned(), vec![(13, objetivo.to_owned())]),
            (cima.to_owned(), vec![(42, directo.to_owned())]),
            (fuera.to_owned(), vec![(52, por_constante.to_owned())]),
        ]),
        strong_module_refs: aristas(&[("src/modulo19fc.rs", objetivo)]),
        module_refs: aristas(&[("src/modulo19fc.rs", objetivo)]),
        const_member_lines: BTreeMap::from([(
            "src/modulo19fc.rs".to_owned(),
            BTreeMap::from([(objetivo.to_owned(), 7)]),
        )]),
        via_uses: BTreeMap::from([(
            objetivo.to_owned(),
            vec![ViaUse {
                origin: por_constante.to_owned(),
                symbol: "por_constante19fc".to_owned(),
                file: "src/tabla19fc.rs".to_owned(),
                // The constant is used at line 33; the origin is defined at 30.
                line: 33,
                via: "TABLA19FC".to_owned(),
            }],
        )]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    (g, levels)
}

#[test]
fn cada_fila_de_producto_trae_la_prueba_de_su_paso_y_el_conteo_por_clase() {
    let (g, levels) = grafo_clases();
    let textos: BTreeMap<(String, u32), String> = [
        ("src/directo19fc.rs", 13, "    objetivo19fc(n) + 1"),
        ("src/cima19fc.rs", 42, "    directo19fc(n)"),
        ("src/tabla19fc.rs", 33, "    TABLA19FC.apply(n)"),
        ("src/fuera19fc.rs", 52, "    por_constante19fc(n)"),
        ("src/modulo19fc.rs", 7, "  apply: objetivo19fc,"),
    ]
    .into_iter()
    .map(|(f, l, t)| ((f.to_owned(), l), t.to_owned()))
    .collect();
    let imp = &cadena19fc(
        &g,
        &levels,
        &|_: &str, _: u32, _: &str| false,
        "src/objetivo19fc.rs::objetivo19fc",
        &textos,
    )[0];
    // Point 1: the proof is the line of the use, not the definition.
    let directo = fila(imp, "src/directo19fc.rs");
    assert_eq!((directo.line, directo.uses_line), (13, 13), "{directo:?}");
    assert_eq!(directo.uses_text, "    objetivo19fc(n) + 1", "{directo:?}");
    let cima = fila(imp, "src/cima19fc.rs");
    assert_eq!((cima.uses_line, cima.uses_text.as_str()), (42, "    directo19fc(n)"), "{cima:?}");
    // Trap (via step): the line where the constant is USED (33),
    // not the using symbol's definition line (30).
    let tabla = fila(imp, "src/tabla19fc.rs");
    assert_eq!(tabla.via, "TABLA19FC", "{tabla:?}");
    assert_eq!((tabla.uses_line, tabla.uses_text.as_str()), (33, "    TABLA19FC.apply(n)"), "{tabla:?}");
    // Trap (module step): the line where a table of that file names
    // the target (7), not any symbol definition.
    let modulo = fila(imp, "src/modulo19fc.rs");
    assert!(modulo.module_ref && modulo.symbol.is_empty(), "{modulo:?}");
    assert_eq!((modulo.uses_line, modulo.uses_text.as_str()), (7, "  apply: objetivo19fc,"), "{modulo:?}");
    // Point 2: steps followed, by the classes the graph distinguishes.
    // Hand count over the walk: objetivo's bucket gives directo
    // (direct), por_constante (via) and modulo (module-level);
    // directo's bucket gives cima and por_constante's gives fuera,
    // both direct. 3 direct + 1 via + 1 module-level; no ambiguity.
    assert_eq!(
        imp.evidence,
        mcview_views::orient::ImpactEvidence {
            direct_steps: 3,
            via_steps: 1,
            module_steps: 1,
            ambiguous_uses: 0,
            ambiguous_in_listed_files: 0,
        },
        "{imp:?}"
    );
    let v = serde_json::to_value(imp).expect("serializes");
    assert_eq!(v["evidence"]["direct_steps"], 3, "{v}");
    assert_eq!(v["evidence"]["via_steps"], 1, "{v}");
    assert_eq!(v["evidence"]["module_steps"], 1, "{v}");
    assert_eq!(v["evidence"]["ambiguous_uses"], 0, "{v}");
    assert_eq!(v["evidence"]["ambiguous_in_listed_files"], 0, "{v}");
    assert!(v.get("ambiguous").is_none(), "no unlisted doubts: {v}");
}

#[test]
fn el_conteo_cuadra_con_un_calculo_ingenuo_sobre_el_grafo() {
    let (g, levels) = grafo_clases();
    let textos = BTreeMap::new();
    let imp = &cadena19fc(
        &g,
        &levels,
        &|_: &str, _: u32, _: &str| false,
        "src/objetivo19fc.rs::objetivo19fc",
        &textos,
    )[0];
    // Naive recount straight over the graph maps, over the symbols
    // the chain expands (target + directo + por_constante + cima +
    // fuera): strong edges inside that set, `via` rows into it,
    // strong module references into it.
    let expandidos: BTreeSet<&str> = [
        "src/objetivo19fc.rs:1:objetivo19fc",
        "src/directo19fc.rs:10:directo19fc",
        "src/tabla19fc.rs:30:por_constante19fc",
        "src/cima19fc.rs:40:cima19fc",
        "src/fuera19fc.rs:50:fuera19fc",
    ]
    .into_iter()
    .collect();
    let directos_ingenuos: usize = g
        .strong_edges
        .iter()
        .filter(|(o, ds)| {
            expandidos.contains(o.as_str())
                && ds.iter().any(|d| expandidos.contains(d.as_str()))
        })
        .map(|(o, ds)| {
            ds.iter()
                .filter(|d| expandidos.contains(d.as_str()) && *d != o)
                .count()
        })
        .sum();
    let via_ingenuos: usize = g
        .via_uses
        .iter()
        .filter(|(d, _)| expandidos.contains(d.as_str()))
        .map(|(_, filas)| filas.len())
        .sum();
    let modulo_ingenuos: usize = g
        .strong_module_refs
        .iter()
        .filter(|(_, ds)| ds.iter().any(|d| expandidos.contains(d.as_str())))
        .map(|(_, ds)| {
            ds.iter()
                .filter(|d| expandidos.contains(d.as_str()))
                .count()
        })
        .sum();
    assert_eq!(directos_ingenuos, 3, "naive direct count over the fixture");
    assert_eq!((via_ingenuos, modulo_ingenuos), (1, 1), "naive via/module counts");
    assert_eq!(imp.evidence.direct_steps, directos_ingenuos, "{imp:?}");
    assert_eq!(imp.evidence.via_steps, via_ingenuos, "{imp:?}");
    assert_eq!(imp.evidence.module_steps, modulo_ingenuos, "{imp:?}");
}

#[test]
fn sin_sitio_real_el_paso_no_inventa_prueba() {
    let objetivo = "src/objetivo19fc.rs:1:objetivo19fc";
    let fantasma = "src/fantasma19fc.rs:10:fantasma19fc";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo19fc.rs", "objetivo19fc", 1, 5),
            simbolo(fantasma, "src/fantasma19fc.rs", "fantasma19fc", 10, 14),
        ],
        // A strong edge with no call site inside the caller: `line`
        // falls back to the caller's definition (preserved), but
        // there is no real use line to quote.
        strong_edges: aristas(&[(fantasma, objetivo)]),
        edges: aristas(&[(fantasma, objetivo)]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let textos: BTreeMap<(String, u32), String> = [(
        ("src/fantasma19fc.rs".to_owned(), 10),
        "pub fn fantasma19fc() {}".to_owned(),
    )]
    .into_iter()
    .collect();
    let imp = &cadena19fc(
        &g,
        &levels,
        &|_: &str, _: u32, _: &str| false,
        "src/objetivo19fc.rs::objetivo19fc",
        &textos,
    )[0];
    let fila = fila(imp, "src/fantasma19fc.rs");
    assert_eq!(fila.line, 10, "the previous line is preserved: {fila:?}");
    assert_eq!(fila.uses_line, 0, "{fila:?}");
    assert_eq!(fila.uses_text, "", "no proof is quoted: {fila:?}");
    let v = serde_json::to_value(imp).expect("serializes");
    let row = &v["product"][0];
    assert!(row.get("uses_line").is_none(), "{row}");
    assert!(row.get("uses_text").is_none(), "{row}");
    assert_eq!(imp.evidence.direct_steps, 1, "{imp:?}");
}

#[test]
fn los_ambiguos_son_de_toda_la_cadena_y_se_explica_el_reparto() {
    let objetivo = "src/objetivo19fc.rs:1:objetivo19fc";
    let medio = "src/medio19fc.rs:20:medio19fc";
    let vecina = "src/medio19fc.rs:30:vecina19fc";
    let cima = "src/cima19fc.rs:40:cima19fc";
    let prueba = "tests/t19fc.rs:4:prueba19fc";
    let debil_obj = "src/debil_obj19fc.rs:3:debil_obj19fc";
    let debil_med1 = "src/debil_med1_19fc.rs:3:debil_med1_19fc";
    let debil_med2 = "src/debil_med2_19fc.rs:3:debil_med2_19fc";
    let debil_pru = "src/debil_pru19fc.rs:3:debil_pru19fc";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo19fc.rs", "objetivo19fc", 1, 5),
            simbolo(medio, "src/medio19fc.rs", "medio19fc", 20, 24),
            simbolo(vecina, "src/medio19fc.rs", "vecina19fc", 30, 33),
            simbolo(cima, "src/cima19fc.rs", "cima19fc", 40, 44),
            simbolo(prueba, "tests/t19fc.rs", "prueba19fc", 4, 7),
            simbolo(debil_obj, "src/debil_obj19fc.rs", "debil_obj19fc", 3, 6),
            simbolo(debil_med1, "src/debil_med1_19fc.rs", "debil_med1_19fc", 3, 6),
            simbolo(debil_med2, "src/debil_med2_19fc.rs", "debil_med2_19fc", 3, 6),
            simbolo(debil_pru, "src/debil_pru19fc.rs", "debil_pru19fc", 3, 6),
        ],
        strong_edges: aristas(&[
            (medio, objetivo),
            (cima, medio),
            (prueba, medio),
        ]),
        // Weak-only reaches: objetivo's own (1), medio's (2 — counting
        // only the target would miss them), the test leaf's (1), and
        // vecina's from a file that IS listed through medio (1).
        edges: aristas(&[
            (medio, objetivo),
            (cima, medio),
            (prueba, medio),
            (debil_obj, objetivo),
            (debil_med1, medio),
            (debil_med2, medio),
            (debil_pru, prueba),
            (vecina, objetivo),
        ]),
        call_order: BTreeMap::from([
            (medio.to_owned(), vec![(22, objetivo.to_owned())]),
            (cima.to_owned(), vec![(42, medio.to_owned())]),
            (prueba.to_owned(), vec![(5, medio.to_owned())]),
        ]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &cadena19fc(
        &g,
        &levels,
        &|_: &str, _: u32, _: &str| false,
        "src/objetivo19fc.rs::objetivo19fc",
        &BTreeMap::new(),
    )[0];
    assert_eq!(imp.evidence.ambiguous_uses, 5, "every chain symbol: {imp:?}");
    assert_eq!(
        imp.evidence.ambiguous_in_listed_files, 1,
        "only vecina's falls in listed src/medio19fc.rs: {imp:?}"
    );
    // Trap: the block must not contradict `ambiguous`, which names
    // only unlisted files — the remainder IS its total.
    let dudas = imp.ambiguous.as_ref().expect("unlisted doubts named");
    assert_eq!(dudas.uses_total, 4, "{dudas:?}");
    assert_eq!(
        imp.evidence.ambiguous_uses - imp.evidence.ambiguous_in_listed_files,
        dudas.uses_total,
        "evidence split reconciles with ambiguous: {imp:?}"
    );
    assert_eq!(
        imp.evidence.direct_steps, 3,
        "medio, cima and the test leaf are followed steps: {imp:?}"
    );
}

#[test]
fn el_texto_de_prueba_se_recorta_a_120_y_la_linea_ausente_se_omite() {
    let (g, levels) = grafo_clases();
    // Trap: a very long line (changed/shrunk files read as empty).
    let larga = "ñ".repeat(300);
    let textos: BTreeMap<(String, u32), String> = [(
        ("src/directo19fc.rs".to_owned(), 13),
        larga,
    )]
    .into_iter()
    .collect();
    let imp = &cadena19fc(
        &g,
        &levels,
        &|_: &str, _: u32, _: &str| false,
        "src/objetivo19fc.rs::objetivo19fc",
        &textos,
    )[0];
    let directo = fila(imp, "src/directo19fc.rs");
    assert_eq!(directo.uses_text.chars().count(), MAX_USES_TEXT, "{directo:?}");
    assert!(directo.uses_text.ends_with('…'), "{directo:?}");
    // A line the reader cannot give (file changed after indexing:
    // missing or past its end) leaves the step without text, and
    // does not fail the answer.
    let imp = &cadena19fc(
        &g,
        &levels,
        &|_: &str, _: u32, _: &str| false,
        "src/objetivo19fc.rs::objetivo19fc",
        &BTreeMap::new(),
    )[0];
    let directo = fila(imp, "src/directo19fc.rs");
    assert_eq!(directo.uses_line, 13, "{directo:?}");
    assert_eq!(directo.uses_text, "", "{directo:?}");
}

#[test]
fn una_cadena_vacia_dice_cero_porque_lo_conto() {
    let solitaria = "src/sola19fc.rs:1:solitaria19fc";
    let g = Graph {
        symbols: vec![simbolo(solitaria, "src/sola19fc.rs", "solitaria19fc", 1, 3)],
        ..Default::default()
    };
    let levels = niveles(&[("DEAD_CANDIDATE", solitaria)]);
    let imp = &cadena19fc(
        &g,
        &levels,
        &|_: &str, _: u32, _: &str| false,
        "src/sola19fc.rs::solitaria19fc",
        &BTreeMap::new(),
    )[0];
    let v = serde_json::to_value(imp).expect("serializes");
    assert_eq!(v["evidence"]["direct_steps"], 0, "{v}");
    assert_eq!(v["evidence"]["ambiguous_uses"], 0, "{v}");
    assert_eq!(v["evidence"]["ambiguous_in_listed_files"], 0, "{v}");
    assert!(v["evidence"].get("via_steps").is_none(), "omitted, not zero: {v}");
    assert!(v["evidence"].get("module_steps").is_none(), "omitted, not zero: {v}");
}
