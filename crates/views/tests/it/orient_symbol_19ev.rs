//! T-RUST-19EV: `--orient` of a symbol answers for the symbol.
//!
//! Two functions in one file with different users: each symbol's brief
//! lists only its own uses (firm first, ambiguous apart, same-file apart
//! in text), says its state, and counts exactly `firm_users` /
//! `firm_users_production`.

use std::collections::{BTreeMap, BTreeSet};

use mcview_views::graph::{Graph, Symbol, ViaUse, Weight};
use mcview_views::orient::{orient, DEFAULT_TOP};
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

fn arista(origin: &str, target: &str) -> Weight {
    Weight {
        origin: origin.to_owned(),
        target: target.to_owned(),
        weight: 1.0,
    }
}

fn niveles(pares: &[(&str, &str)]) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (estado, id) in pares {
        out.entry((*estado).to_owned()).or_default().push((*id).to_owned());
    }
    out
}

fn cfg_tests() -> ProjectConfig {
    ProjectConfig {
        areas: [("test".to_owned(), vec!["tests/".to_owned()])]
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

fn brief(g: &Graph, levels: &BTreeMap<String, Vec<String>>, target: &str) -> serde_json::Value {
    let rank: BTreeMap<String, f64> = g.symbols.iter().map(|s| (s.id.clone(), 1.0)).collect();
    let b = orient(
        g,
        &cfg_tests(),
        &rank,
        levels,
        None,
        &BTreeSet::new(),
        &|_: &str, _: u32, _: &str| false,
        target,
        DEFAULT_TOP,
    )
    .unwrap_or_else(|e| panic!("orient({target}) resolves: {e:?}"));
    serde_json::to_value(&b).expect("brief serializes")
}

fn archivos(v: &serde_json::Value, clave: &str) -> Vec<String> {
    v[clave]
        .as_array()
        .expect("array")
        .iter()
        .map(|u| u["file"].as_str().expect("file").to_owned())
        .collect()
}

/// `alfa` and `beta` share `a.rs`; `uno` (product) and a same-file helper
/// call `alfa`, `dos` (product) calls `beta`, and `debil` reaches `alfa`
/// only through a weak edge.
fn grafo_dos_funciones() -> (Graph, BTreeMap<String, Vec<String>>) {
    let alfa = "a.rs:1:alfa";
    let beta = "a.rs:10:beta";
    let ayuda = "a.rs:20:ayuda";
    let uno = "u1.rs:1:uno";
    let dos = "u2.rs:1:dos";
    let debil = "u3.rs:1:debil";
    let symbols = vec![
        simbolo(alfa, "a.rs", "alfa", 1, 3),
        simbolo(beta, "a.rs", "beta", 10, 12),
        simbolo(ayuda, "a.rs", "ayuda", 20, 22),
        simbolo(uno, "u1.rs", "uno", 1, 5),
        simbolo(dos, "u2.rs", "dos", 1, 5),
        simbolo(debil, "u3.rs", "debil", 1, 5),
    ];
    let strong = |pares: &[(&str, &str)]| -> BTreeMap<String, Vec<String>> {
        pares
            .iter()
            .map(|(o, d)| ((*o).to_owned(), vec![(*d).to_owned()]))
            .collect()
    };
    let graph = Graph {
        symbols,
        strong_edges: strong(&[(uno, alfa), (ayuda, alfa), (dos, beta)]),
        edges: strong(&[(uno, alfa), (ayuda, alfa), (dos, beta), (debil, alfa)]),
        call_order: BTreeMap::from([
            (uno.to_owned(), vec![(3, alfa.to_owned())]),
            (ayuda.to_owned(), vec![(21, alfa.to_owned())]),
            (dos.to_owned(), vec![(4, beta.to_owned())]),
            (debil.to_owned(), vec![(2, alfa.to_owned())]),
        ]),
        weights: vec![
            arista(uno, alfa),
            arista(ayuda, alfa),
            arista(dos, beta),
            arista(debil, alfa),
        ],
        ..Default::default()
    };
    let levels = niveles(&[
        ("ALIVE_PRODUCT", alfa),
        ("DEAD_CANDIDATE", beta),
        ("ALIVE_PRODUCT", ayuda),
    ]);
    (graph, levels)
}

#[test]
fn una_funcion_no_lista_los_usos_de_la_otra_del_mismo_archivo() {
    let (g, levels) = grafo_dos_funciones();
    let v = brief(&g, &levels, "alfa");
    let targets = v["symbol_targets"].as_array().expect("symbol_targets");
    assert_eq!(targets.len(), 1, "{v}");
    let t = &targets[0];
    assert_eq!(t["symbol"], "alfa");
    assert_eq!(t["file"], "a.rs");
    assert_eq!(t["line"], 1);
    assert_eq!(t["state"], "ALIVE_PRODUCT");
    // Firm uses: the external product caller and the same-file helper;
    // `dos` (beta's user) is nowhere in alfa's list.
    assert_eq!(archivos(t, "uses"), ["u1.rs", "a.rs"], "{t}");
    let usos = t["uses"].as_array().unwrap();
    assert_eq!(usos[0]["symbol"], "uno");
    assert_eq!(usos[0]["line"], 3, "the call site, not the definition");
    assert_eq!(usos[0]["product"], true);
    assert_eq!(usos[0]["same_file"], false);
    assert_eq!(usos[1]["symbol"], "ayuda");
    assert_eq!(usos[1]["same_file"], true, "same-file use rides flagged");
    // The weak caller stays apart, counted, and out of the firm list.
    assert_eq!(archivos(t, "ambiguous_uses"), ["u3.rs"], "{t}");
    // And beta answers with only its own.
    let vb = brief(&g, &levels, "beta");
    let tb = &vb["symbol_targets"].as_array().unwrap()[0];
    assert_eq!(tb["symbol"], "beta");
    assert_eq!(tb["state"], "DEAD_CANDIDATE");
    assert_eq!(archivos(tb, "uses"), ["u2.rs"], "{tb}");
    assert!(tb["ambiguous_uses"].as_array().unwrap().is_empty(), "{tb}");
}

#[test]
fn una_funcion_sin_usos_en_un_archivo_muy_usado_dice_que_no_tiene() {
    let (mut g, levels) = grafo_dos_funciones();
    // Heavily used file, unused symbol: `huerfana` sits in a.rs and
    // nobody references it.
    let huerfana = "a.rs:30:huerfana";
    g.symbols.push(simbolo(huerfana, "a.rs", "huerfana", 30, 32));
    let mut levels = levels;
    levels
        .entry("DEAD_CANDIDATE".to_owned())
        .or_default()
        .push(huerfana.to_owned());
    let v = brief(&g, &levels, "huerfana");
    let t = &v["symbol_targets"].as_array().unwrap()[0];
    assert_eq!(t["symbol"], "huerfana");
    assert_eq!(t["state"], "DEAD_CANDIDATE", "{t}");
    assert!(t["uses"].as_array().unwrap().is_empty(), "{t}");
    assert!(t["ambiguous_uses"].as_array().unwrap().is_empty(), "{t}");
    assert_eq!(t["firm_users"], 0);
    assert_eq!(v["firm_users"], 0);
}

#[test]
fn un_nombre_repetido_da_una_entrada_por_simbolo_sin_mezclar() {
    let x = "x.rs:1:compartida";
    let y = "y.rs:1:compartida";
    let ux = "ux.rs:1:usa_x";
    let uy = "uy.rs:1:usa_y";
    let g = Graph {
        symbols: vec![
            simbolo(x, "x.rs", "compartida", 1, 3),
            simbolo(y, "y.rs", "compartida", 1, 3),
            simbolo(ux, "ux.rs", "usa_x", 1, 4),
            simbolo(uy, "uy.rs", "usa_y", 1, 4),
        ],
        strong_edges: BTreeMap::from([
            (ux.to_owned(), vec![x.to_owned()]),
            (uy.to_owned(), vec![y.to_owned()]),
        ]),
        edges: BTreeMap::from([
            (ux.to_owned(), vec![x.to_owned()]),
            (uy.to_owned(), vec![y.to_owned()]),
        ]),
        weights: vec![arista(ux, x), arista(uy, y)],
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", x), ("ALIVE_PRODUCT", y)]);
    let v = brief(&g, &levels, "compartida");
    let targets = v["symbol_targets"].as_array().expect("symbol_targets");
    assert_eq!(targets.len(), 2, "{v}");
    let por_archivo: BTreeMap<&str, Vec<String>> = targets
        .iter()
        .map(|t| (t["file"].as_str().unwrap(), archivos(t, "uses")))
        .collect();
    assert_eq!(por_archivo["x.rs"], ["ux.rs"], "{v}");
    assert_eq!(por_archivo["y.rs"], ["uy.rs"], "{v}");
}

#[test]
fn la_lista_firme_cuadra_con_firm_users_y_su_corte_de_produccion() {
    // Product symbol caller, test caller, same-file product caller, a
    // module-level product reference and a self-recursion: the new list's
    // distinct files must equal `firm_users`, product files likewise.
    let usada = "objetivo.rs:1:usada";
    let ayuda = "objetivo.rs:5:ayuda";
    let prod = "prod.rs:1:uno";
    let test = "tests/t.rs:1:t";
    let g = Graph {
        symbols: vec![
            simbolo(usada, "objetivo.rs", "usada", 1, 3),
            simbolo(ayuda, "objetivo.rs", "ayuda", 5, 7),
            simbolo(prod, "prod.rs", "uno", 1, 4),
            simbolo(test, "tests/t.rs", "t", 1, 4),
        ],
        strong_edges: BTreeMap::from([
            (prod.to_owned(), vec![usada.to_owned()]),
            (test.to_owned(), vec![usada.to_owned()]),
            (ayuda.to_owned(), vec![usada.to_owned()]),
            (usada.to_owned(), vec![usada.to_owned()]),
        ]),
        strong_module_refs: BTreeMap::from([("modulo.rs".to_owned(), vec![usada.to_owned()])]),
        weights: vec![
            arista(prod, usada),
            arista(test, usada),
            arista(ayuda, usada),
            arista(usada, usada),
            arista("modulo.rs", usada),
        ],
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", usada)]);
    let v = brief(&g, &levels, "usada");
    let t = &v["symbol_targets"].as_array().unwrap()[0];
    let firm_files: BTreeSet<&str> = t["uses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["file"].as_str().unwrap())
        .collect();
    let prod_files: BTreeSet<&str> = t["uses"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|u| u["product"].as_bool().unwrap())
        .map(|u| u["file"].as_str().unwrap())
        .collect();
    assert_eq!(firm_files.len() as u64, v["firm_users"], "{v}");
    assert_eq!(prod_files.len() as u64, v["firm_users_production"], "{v}");
    assert_eq!(v["firm_users"], 4, "prod, test, same file, module: {v}");
    assert_eq!(v["firm_users_production"], 3, "all but the test file: {v}");
    assert_eq!(t["firm_users"], 4);
    assert_eq!(t["firm_users_production"], 3);
    // The recursion is not a use of itself.
    assert!(
        !t["uses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|u| u["symbol"] == "usada" && u["same_file"].as_bool().unwrap()),
        "{t}"
    );
    // An unqualified file or module target carries no symbol section.
    let vf = brief(&g, &levels, "objetivo.rs");
    assert!(vf.get("symbol_targets").is_none(), "file target: {vf}");
}

/// An importing file that also calls the symbol is one use, not two: its
/// module-level reference stays only when no symbol of the file is listed.
#[test]
fn an_import_is_not_listed_next_to_the_call_it_serves() {
    let usada = "lib.rs:1:usada";
    let g = Graph {
        symbols: vec![
            simbolo(usada, "lib.rs", "usada", 1, 5),
            simbolo("calls.rs:1:uno", "calls.rs", "uno", 1, 5),
        ],
        weights: vec![arista("calls.rs:1:uno", usada)],
        strong_edges: BTreeMap::from([("calls.rs:1:uno".to_owned(), vec![usada.to_owned()])]),
        strong_module_refs: BTreeMap::from([
            ("calls.rs".to_owned(), vec![usada.to_owned()]),
            ("only_imports.rs".to_owned(), vec![usada.to_owned()]),
        ]),
        ..Default::default()
    };
    let v = brief(&g, &BTreeMap::new(), "lib.rs::usada");
    let st = &v["symbol_targets"][0];
    assert_eq!(archivos(st, "uses"), ["calls.rs", "only_imports.rs"]);
    assert_eq!(st["firm_users"], 2);
    assert_eq!(v["firm_users"], 2);
}

/// T-RUST-19EY: indirect uses through a module-level constant ride in
/// `uses` with their `via`, the module reference carries the real
/// naming line, and neither moves `firm_users` (direct evidence only).
#[test]
fn los_usos_via_numeran_en_la_lista_pero_no_en_firm_users() {
    let usada = "objetivo.rs:1:usada";
    let prod = "prod.rs:1:uno";
    let va = "via.rs:1:va";
    let g = Graph {
        symbols: vec![
            simbolo(usada, "objetivo.rs", "usada", 1, 3),
            simbolo(prod, "prod.rs", "uno", 1, 4),
            simbolo(va, "via.rs", "va", 1, 4),
        ],
        strong_edges: BTreeMap::from([(prod.to_owned(), vec![usada.to_owned()])]),
        strong_module_refs: BTreeMap::from([("modulo.rs".to_owned(), vec![usada.to_owned()])]),
        call_order: BTreeMap::from([(prod.to_owned(), vec![(3, usada.to_owned())])]),
        weights: vec![arista(prod, usada), arista("modulo.rs", usada)],
        via_uses: BTreeMap::from([(
            usada.to_owned(),
            vec![ViaUse {
                origin: va.to_owned(),
                symbol: "va".to_owned(),
                file: "via.rs".to_owned(),
                line: 3,
                via: "TABLE".to_owned(),
            }],
        )]),
        const_member_lines: BTreeMap::from([(
            "modulo.rs".to_owned(),
            BTreeMap::from([(usada.to_owned(), 7u32)]),
        )]),
        ..Default::default()
    };
    let v = brief(&g, &BTreeMap::new(), "usada");
    let t = &v["symbol_targets"][0];
    let usos = t["uses"].as_array().unwrap();
    let via = usos
        .iter()
        .find(|u| u["via"] == "TABLE")
        .unwrap_or_else(|| panic!("fila via en {t}"));
    assert_eq!(via["symbol"], "va");
    assert_eq!(via["file"], "via.rs");
    assert_eq!(via["line"], 3);
    assert!(via.get("module_ref").is_none(), "uso directo: sin clave module_ref: {via}");
    let modulo = usos
        .iter()
        .find(|u| u["module_ref"] == true)
        .unwrap_or_else(|| panic!("fila de módulo en {t}"));
    assert_eq!(modulo["file"], "modulo.rs");
    assert_eq!(modulo["line"], 7, "la línea real donde la tabla la nombra");
    // Direct evidence only: prod.rs y modulo.rs; via.rs no suma.
    assert_eq!(t["firm_users"], 2, "{t}");
    assert_eq!(v["firm_users"], 2, "{v}");
    assert_eq!(t["firm_users_production"], 2, "{t}");
}

/// T-RUST-19EY trap: whoever already uses the symbol directly on the
/// same line is not repeated through the constant.
#[test]
fn via_en_la_misma_linea_que_el_directo_no_se_repite() {
    let usada = "objetivo.rs:1:usada";
    let uno = "uno.rs:1:uno";
    let g = Graph {
        symbols: vec![
            simbolo(usada, "objetivo.rs", "usada", 1, 3),
            simbolo(uno, "uno.rs", "uno", 1, 4),
        ],
        strong_edges: BTreeMap::from([(uno.to_owned(), vec![usada.to_owned()])]),
        call_order: BTreeMap::from([(uno.to_owned(), vec![(3, usada.to_owned())])]),
        weights: vec![arista(uno, usada)],
        via_uses: BTreeMap::from([(
            usada.to_owned(),
            vec![ViaUse {
                origin: uno.to_owned(),
                symbol: "uno".to_owned(),
                file: "uno.rs".to_owned(),
                line: 3,
                via: "TABLE".to_owned(),
            }],
        )]),
        ..Default::default()
    };
    let v = brief(&g, &BTreeMap::new(), "usada");
    let t = &v["symbol_targets"][0];
    let usos = t["uses"].as_array().unwrap();
    assert_eq!(usos.len(), 1, "{t}");
    assert_eq!(usos[0].get("via"), None, "sin fila via repetida: {t}");
    assert_eq!(t["firm_users"], 1);
}

/// T-RUST-19EY: a module-level use through a constant is a module
/// reference carrying its `via`.
#[test]
fn via_de_modulo_sale_como_ref_con_su_via() {
    let usada = "objetivo.rs:1:usada";
    let g = Graph {
        symbols: vec![simbolo(usada, "objetivo.rs", "usada", 1, 3)],
        via_uses: BTreeMap::from([(
            usada.to_owned(),
            vec![ViaUse {
                origin: String::new(),
                symbol: String::new(),
                file: "solo.ts".to_owned(),
                line: 9,
                via: "TABLA".to_owned(),
            }],
        )]),
        ..Default::default()
    };
    let v = brief(&g, &BTreeMap::new(), "usada");
    let t = &v["symbol_targets"][0];
    let usos = t["uses"].as_array().unwrap();
    assert_eq!(usos.len(), 1, "{t}");
    assert_eq!(usos[0]["via"], "TABLA");
    assert_eq!(usos[0]["module_ref"], true);
    assert_eq!(usos[0]["line"], 9);
    assert_eq!(t["firm_users"], 0, "la fila via no suma: {t}");
}
