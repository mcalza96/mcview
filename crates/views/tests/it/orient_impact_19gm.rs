//! T-RUST-19GM (views): `--impact` names a doubtful use at the line
//! where the use was recorded (`call_sites`, chosen or weak targets),
//! never guessing one: without a recorded site the caller's
//! definition line stays and `line_is_definition` says so. The full
//! doubtful list is only what `impact_full` returns; the default
//! keeps the cap of [`MAX_IMPACT_AMBIGUOUS`] and counts the rest in
//! `files_omitted`. `--orient` (no `--impact`) keeps its lines.
//!
//! The graph is synthetic (invented names, `/` paths): the caller
//! reaches the target only through a weak edge, which is exactly
//! why `call_order` (firm sites only) carries nothing for it.

use std::collections::{BTreeMap, BTreeSet};

use mcview_views::graph::{CallSite, Graph, Symbol};
use mcview_views::orient::{
    impact, impact_full, orient, SymbolImpact, DEFAULT_TOP, MAX_IMPACT_AMBIGUOUS,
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

fn cfg19gm() -> ProjectConfig {
    ProjectConfig {
        areas: [("test".to_owned(), vec!["tests/".to_owned()])]
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

fn cadena(
    g: &Graph,
    levels: &BTreeMap<String, Vec<String>>,
    target: &str,
) -> Vec<SymbolImpact> {
    impact(g, &cfg19gm(), levels, &|_: &str, _: u32, _: &str| false, target)
        .unwrap_or_else(|e| panic!("impact({target}) resolves: {e:?}"))
}

fn sitio(linea: u32, nombre: &str, destino: &str, debil: bool) -> CallSite {
    let mut s = CallSite {
        line: linea,
        name: nombre.to_owned(),
        resolution: "by-name-only".to_owned(),
        ..Default::default()
    };
    if debil {
        s.weak_targets = vec![destino.to_owned()];
    } else {
        s.targets = vec![destino.to_owned()];
    }
    s
}

/// objetivo19gm <- debil19gm (site recorded under `targets`, line 13)
/// and <- otro19gm (site recorded under `weak_targets`, line 23).
/// Neither weak edge has a `call_order` entry (firm sites only).
fn grafo_sitios() -> (Graph, BTreeMap<String, Vec<String>>) {
    let objetivo = "src/objetivo19gm.rs:1:objetivo19gm";
    let debil = "src/debil19gm.rs:10:debil19gm";
    let otro = "src/otro19gm.rs:20:otro19gm";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo19gm.rs", "objetivo19gm", 1, 5),
            simbolo(debil, "src/debil19gm.rs", "debil19gm", 10, 14),
            simbolo(otro, "src/otro19gm.rs", "otro19gm", 20, 24),
        ],
        edges: aristas(&[(debil, objetivo), (otro, objetivo)]),
        call_sites: BTreeMap::from([
            (debil.to_owned(), vec![sitio(13, "objetivo19gm", objetivo, false)]),
            (otro.to_owned(), vec![sitio(23, "objetivo19gm", objetivo, true)]),
        ]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    (g, levels)
}

#[test]
fn la_linea_dudosa_es_la_del_sitio_registrado() {
    let (g, levels) = grafo_sitios();
    let imp = &cadena(&g, &levels, "src/objetivo19gm.rs::objetivo19gm")[0];
    let dudas = imp.ambiguous.as_ref().expect("doubts named");
    assert_eq!((dudas.uses_total, dudas.files_total), (2, 2), "{dudas:?}");
    assert_eq!(dudas.files_omitted, 0, "{dudas:?}");
    let por_archivo: BTreeMap<&str, &mcview_views::orient::ImpactDoubt> = dudas
        .files
        .iter()
        .map(|d| (d.file.as_str(), d))
        .collect();
    let debil = por_archivo["src/debil19gm.rs"];
    assert_eq!(
        (debil.line, debil.symbol.as_str(), debil.line_is_definition),
        (13, "debil19gm", false),
        "{debil:?}"
    );
    let otro = por_archivo["src/otro19gm.rs"];
    assert_eq!(
        (otro.line, otro.symbol.as_str(), otro.line_is_definition),
        (23, "otro19gm", false),
        "{otro:?}"
    );
    // A real use line carries no definition flag in JSON.
    let v = serde_json::to_value(dudas).expect("serializes");
    for fila in v["files"].as_array().expect("files") {
        assert!(fila.get("line_is_definition").is_none(), "{fila}");
    }
    assert!(v.get("files_omitted").is_none(), "{v}");
}

#[test]
fn sin_sitio_registrado_la_linea_es_la_definicion_y_se_dice() {
    let objetivo = "src/objetivo19gm.rs:1:objetivo19gm";
    let sin_sitio = "src/sin19gm.rs:30:sin_sitio19gm";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo19gm.rs", "objetivo19gm", 1, 5),
            simbolo(sin_sitio, "src/sin19gm.rs", "sin_sitio19gm", 30, 34),
        ],
        // Weak edge with no recorded site anywhere.
        edges: aristas(&[(sin_sitio, objetivo)]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &cadena(&g, &levels, "src/objetivo19gm.rs::objetivo19gm")[0];
    let duda = &imp.ambiguous.as_ref().expect("doubt named").files[0];
    assert_eq!(
        (duda.line, duda.symbol.as_str(), duda.line_is_definition),
        (30, "sin_sitio19gm", true),
        "{duda:?}"
    );
    let v = serde_json::to_value(duda).expect("serializes");
    assert_eq!(v["line_is_definition"], true, "{v}");
}

#[test]
fn orient_sin_impacto_conserva_su_linea_de_definicion() {
    // `--orient` without `--impact` does not change (ticket rule):
    // its ambiguous uses keep the definition line even when the
    // graph recorded the real site for `--impact`.
    let (g, levels) = grafo_sitios();
    let rank: BTreeMap<String, f64> =
        g.symbols.iter().map(|s| (s.id.clone(), 1.0)).collect();
    let brief = orient(
        &g,
        &cfg19gm(),
        &rank,
        &levels,
        None,
        &BTreeSet::new(),
        &|_: &str, _: u32, _: &str| false,
        "src/objetivo19gm.rs::objetivo19gm",
        DEFAULT_TOP,
    )
    .unwrap_or_else(|e| panic!("orient resolves: {e:?}"));
    let debil = brief.symbol_targets[0]
        .ambiguous_uses
        .iter()
        .find(|u| u.symbol == "debil19gm")
        .expect("debil ambiguous use");
    assert_eq!(debil.line, 10, "{debil:?}");
}

#[test]
fn por_defecto_corta_a_diez_y_full_lista_todas() {
    let objetivo = "src/objetivo19gm.rs:1:objetivo19gm";
    let mut symbols = vec![simbolo(objetivo, "src/objetivo19gm.rs", "objetivo19gm", 1, 5)];
    let mut pares: Vec<(String, String)> = Vec::new();
    let mut sitios: BTreeMap<String, Vec<CallSite>> = BTreeMap::new();
    for i in 0..13 {
        let file = format!("src/duda{i:02}19gm.rs");
        let name = format!("duda{i:02}19gm");
        let id = format!("{file}:10:{name}");
        symbols.push(simbolo(&id, &file, &name, 10, 14));
        pares.push((id.clone(), objetivo.to_owned()));
        sitios.insert(id, vec![sitio(12, "objetivo19gm", objetivo, false)]);
    }
    let refs: Vec<(&str, &str)> =
        pares.iter().map(|(o, d)| (o.as_str(), d.as_str())).collect();
    let g = Graph {
        symbols,
        edges: aristas(&refs),
        call_sites: sitios,
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let target = "src/objetivo19gm.rs::objetivo19gm";

    let por_defecto = &cadena(&g, &levels, target)[0];
    let dudas = por_defecto.ambiguous.as_ref().expect("doubts named");
    assert_eq!(dudas.files.len(), MAX_IMPACT_AMBIGUOUS, "{dudas:?}");
    assert_eq!(dudas.files_total, 13, "{dudas:?}");
    assert_eq!(dudas.files_omitted, 3, "{dudas:?}");
    assert_eq!(dudas.files[0].line, 12, "first doubt at its use line: {dudas:?}");
    assert!(!dudas.files[0].line_is_definition, "{dudas:?}");
    let v = serde_json::to_value(dudas).expect("serializes");
    assert_eq!(v["files_omitted"], 3, "{v}");

    let completas = impact_full(
        &g,
        &cfg19gm(),
        &levels,
        &|_: &str, _: u32, _: &str| false,
        target,
    )
    .unwrap_or_else(|e| panic!("impact_full resolves: {e:?}"));
    let dudas_full = completas[0].ambiguous.as_ref().expect("doubts named");
    assert_eq!(dudas_full.files.len(), 13, "{dudas_full:?}");
    assert_eq!(dudas_full.files_total, 13, "{dudas_full:?}");
    assert_eq!(dudas_full.files_omitted, 0, "{dudas_full:?}");
    let v_full = serde_json::to_value(dudas_full).expect("serializes");
    assert!(v_full.get("files_omitted").is_none(), "{v_full}");
}

/// Second round (a): one caller, two doubtful uses toward two
/// destinations with the same name (`media19g2` in two files,
/// both on the chain as firm users of the target), at recorded
/// lines 13 and 27. The counts are the ones the base line (the
/// caller's definition, line 10) always produced: the two uses
/// are one, however different their real lines are.
#[test]
fn dos_dudosos_al_mismo_nombre_cuentan_como_antes() {
    let objetivo = "src/objetivo19g2.rs:1:objetivo19g2";
    let media_uno = "src/uno19g2.rs:1:media19g2";
    let media_dos = "src/dos19g2.rs:1:media19g2";
    let usa = "src/usa19g2.rs:10:usa19g2";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo19g2.rs", "objetivo19g2", 1, 5),
            simbolo(media_uno, "src/uno19g2.rs", "media19g2", 1, 5),
            simbolo(media_dos, "src/dos19g2.rs", "media19g2", 1, 5),
            simbolo(usa, "src/usa19g2.rs", "usa19g2", 10, 30),
        ],
        edges: aristas(&[
            (media_uno, objetivo),
            (media_dos, objetivo),
            (usa, media_uno),
            (usa, media_dos),
        ]),
        strong_edges: aristas(&[(media_uno, objetivo), (media_dos, objetivo)]),
        call_sites: BTreeMap::from([(
            usa.to_owned(),
            vec![
                sitio(13, "media19g2", media_uno, false),
                sitio(27, "media19g2", media_dos, true),
            ],
        )]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &cadena(&g, &levels, "src/objetivo19g2.rs::objetivo19g2")[0];
    assert_eq!(imp.evidence.ambiguous_uses, 1, "{imp:?}");
    assert_eq!(imp.evidence.ambiguous_in_listed_files, 0, "{imp:?}");
    let dudas = imp.ambiguous.as_ref().expect("doubts named");
    assert_eq!((dudas.uses_total, dudas.files_total), (1, 1), "{dudas:?}");
    let duda = &dudas.files[0];
    assert_eq!(
        (duda.symbol.as_str(), duda.uses, duda.line, duda.may_use.as_str()),
        ("usa19g2", 1, 13, "media19g2"),
        "{duda:?}"
    );
    assert!(!duda.line_is_definition, "{duda:?}");
    let v = serde_json::to_value(duda).expect("serializes");
    assert_eq!(v["may_use"], "media19g2", "{v}");
}

/// Second round (b): the chain reaches the target through the
/// intermediate `media19g2` (firm), and the doubtful caller aims
/// at the intermediate, not at the target: `may_use` names it.
#[test]
fn may_use_nombra_a_la_funcion_intermedia() {
    let objetivo = "src/objetivo19g2.rs:1:objetivo19g2";
    let media = "src/media19g2.rs:1:media19g2";
    let borde = "src/borde19g2.rs:10:borde19g2";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo19g2.rs", "objetivo19g2", 1, 5),
            simbolo(media, "src/media19g2.rs", "media19g2", 1, 5),
            simbolo(borde, "src/borde19g2.rs", "borde19g2", 10, 20),
        ],
        edges: aristas(&[(media, objetivo), (borde, media)]),
        strong_edges: aristas(&[(media, objetivo)]),
        call_sites: BTreeMap::from([(
            borde.to_owned(),
            vec![sitio(14, "media19g2", media, true)],
        )]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &cadena(&g, &levels, "src/objetivo19g2.rs::objetivo19g2")[0];
    let duda = &imp.ambiguous.as_ref().expect("doubt named").files[0];
    assert_eq!(
        (duda.symbol.as_str(), duda.line, duda.may_use.as_str()),
        ("borde19g2", 14, "media19g2"),
        "{duda:?}"
    );
    assert!(!duda.line_is_definition, "{duda:?}");
    let v = serde_json::to_value(duda).expect("serializes");
    assert_eq!(v["may_use"], "media19g2", "{v}");
}

/// Several destinations at the chosen line: `may_use` is the
/// alphabetical first name among them.
#[test]
fn empate_en_la_linea_elige_el_destino_alfabetico() {
    let objetivo = "src/objetivo19g2.rs:1:objetivo19g2";
    let zeta = "src/zeta19g2.rs:1:zeta19g2";
    let alfa = "src/alfa19g2.rs:1:alfa19g2";
    let usa = "src/usa19g2.rs:10:usa19g2";
    let mut sitio_doble = sitio(20, "zeta19g2", zeta, false);
    sitio_doble.targets.push(alfa.to_owned());
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo19g2.rs", "objetivo19g2", 1, 5),
            simbolo(zeta, "src/zeta19g2.rs", "zeta19g2", 1, 5),
            simbolo(alfa, "src/alfa19g2.rs", "alfa19g2", 1, 5),
            simbolo(usa, "src/usa19g2.rs", "usa19g2", 10, 30),
        ],
        edges: aristas(&[
            (zeta, objetivo),
            (alfa, objetivo),
            (usa, zeta),
            (usa, alfa),
        ]),
        strong_edges: aristas(&[(zeta, objetivo), (alfa, objetivo)]),
        call_sites: BTreeMap::from([(usa.to_owned(), vec![sitio_doble])]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &cadena(&g, &levels, "src/objetivo19g2.rs::objetivo19g2")[0];
    let duda = &imp.ambiguous.as_ref().expect("doubt named").files[0];
    assert_eq!((duda.line, duda.may_use.as_str()), (20, "alfa19g2"), "{duda:?}");
    assert_eq!(duda.uses, 1, "{duda:?}");
}
