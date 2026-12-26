//! T-RUST-19EZ (views): the impact chain of a symbol — every file
//! that reaches it through firm uses, directly or indirectly.
//!
//! The graph is synthetic (invented names, `/` paths): a chain
//! objetivo <- medio <- cima, a `via` reach through a module-level
//! constant, a module-level use that ends its branch, an ambiguous
//! caller that is named and never followed, a test the chain does
//! not continue through, cycles, and homonyms with separate chains.

use std::collections::{BTreeMap, BTreeSet};

use mcview_views::graph::{Graph, Symbol, ViaUse};
use mcview_views::orient::{
    impact, orient, SymbolImpact, DEFAULT_TOP, MAX_IMPACT_AMBIGUOUS, MAX_IMPACT_IMPORTERS,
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

fn cadena<F>(
    g: &Graph,
    cfg: &ProjectConfig,
    levels: &BTreeMap<String, Vec<String>>,
    test_sym: &F,
    target: &str,
) -> Vec<SymbolImpact>
where
    F: Fn(&str, u32, &str) -> bool,
{
    impact(g, cfg, levels, test_sym, target)
        .unwrap_or_else(|e| panic!("impact({target}) resolves: {e:?}"))
}

fn sin_tests(
    g: &Graph,
    levels: &BTreeMap<String, Vec<String>>,
    target: &str,
) -> Vec<SymbolImpact> {
    cadena(g, &cfg19(), levels, &|_: &str, _: u32, _: &str| false, target)
}

/// `(file, symbol, distance)` over product then other rows, in order.
fn filas(imp: &SymbolImpact) -> Vec<(&str, &str, usize)> {
    imp.product
        .iter()
        .chain(imp.other.iter())
        .map(|r| (r.file.as_str(), r.symbol.as_str(), r.distance))
        .collect()
}

/// objetivo <- medio <- cima <- raiz, all product.
fn grafo_cadena() -> (Graph, BTreeMap<String, Vec<String>>) {
    let objetivo = "src/objetivo.rs:1:objetivo";
    let medio = "src/medio.rs:10:medio";
    let cima = "src/cima.rs:20:cima";
    let raiz = "src/raiz.rs:30:raiz";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo.rs", "objetivo", 1, 5),
            simbolo(medio, "src/medio.rs", "medio", 10, 14),
            simbolo(cima, "src/cima.rs", "cima", 20, 24),
            simbolo(raiz, "src/raiz.rs", "raiz", 30, 34),
        ],
        strong_edges: aristas(&[(medio, objetivo), (cima, medio), (raiz, cima)]),
        edges: aristas(&[(medio, objetivo), (cima, medio), (raiz, cima)]),
        call_order: BTreeMap::from([
            (medio.to_owned(), vec![(12, objetivo.to_owned())]),
            (cima.to_owned(), vec![(22, medio.to_owned())]),
            (raiz.to_owned(), vec![(32, cima.to_owned())]),
        ]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    (g, levels)
}

#[test]
fn la_cadena_directa_e_indirecta_trae_distancia_y_paso_siguiente() {
    let (g, levels) = grafo_cadena();
    let out = sin_tests(&g, &levels, "src/objetivo.rs::objetivo");
    assert_eq!(out.len(), 1, "{out:?}");
    let imp = &out[0];
    assert_eq!(imp.symbol, "objetivo");
    assert_eq!(imp.file, "src/objetivo.rs");
    assert_eq!(imp.line, 1);
    assert_eq!(imp.product_total, 3, "{imp:?}");
    assert_eq!(imp.other_total, 0, "{imp:?}");
    // Shortest path per file, ordered by distance then file.
    let medio = &imp.product[0];
    assert_eq!(
        (medio.file.as_str(), medio.symbol.as_str(), medio.line, medio.distance),
        ("src/medio.rs", "medio", 12, 1),
        "{medio:?}"
    );
    assert_eq!(medio.uses, "objetivo", "{medio:?}");
    assert_eq!(medio.uses_file, "src/objetivo.rs", "{medio:?}");
    assert!(!medio.same_file && !medio.module_ref, "{medio:?}");
    let cima = &imp.product[1];
    assert_eq!((cima.file.as_str(), cima.uses.as_str(), cima.distance), ("src/cima.rs", "medio", 2), "{cima:?}");
    let raiz = &imp.product[2];
    assert_eq!((raiz.file.as_str(), raiz.uses.as_str(), raiz.distance), ("src/raiz.rs", "cima", 3), "{raiz:?}");
    // The target itself is never an affected file.
    assert!(!filas(imp).iter().any(|(f, _, _)| *f == "src/objetivo.rs"), "{imp:?}");
    // Nothing to warn about: both warning lists are omitted from JSON.
    let v = serde_json::to_value(imp).expect("serializes");
    assert!(v.get("ambiguous").is_none(), "{v}");
    assert!(v.get("module_terminated").is_none(), "{v}");
    assert!(v["product"].as_array().unwrap()[0].get("via").is_none(), "{v}");
}

#[test]
fn via_y_modulo_se_siguen_y_lo_ambiguo_se_nombra_sin_seguirlo() {
    let objetivo = "src/objetivo.rs:1:objetivo";
    let por_constante = "src/tabla.rs:10:por_constante";
    let fuera = "src/fuera.rs:3:fuera";
    let en_mente = "src/mente.rs:7:en_mente";
    let debil = "src/debil.rs:5:debil";
    let encima = "src/encima.rs:5:encima";
    let importa = "src/importa.rs:2:importa";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo.rs", "objetivo", 1, 5),
            simbolo(por_constante, "src/tabla.rs", "por_constante", 10, 14),
            simbolo(fuera, "src/fuera.rs", "fuera", 3, 6),
            simbolo(en_mente, "src/mente.rs", "en_mente", 7, 9),
            simbolo(debil, "src/debil.rs", "debil", 5, 8),
            simbolo(encima, "src/encima.rs", "encima", 5, 8),
            simbolo(importa, "src/importa.rs", "importa", 2, 4),
        ],
        strong_edges: aristas(&[(fuera, por_constante), (encima, debil)]),
        // `debil` reaches objetivo only through a weak edge.
        edges: aristas(&[(fuera, por_constante), (encima, debil), (debil, objetivo)]),
        strong_module_refs: aristas(&[
            ("src/mente.rs", objetivo),
            ("src/importa.rs", en_mente),
        ]),
        module_refs: aristas(&[
            ("src/mente.rs", objetivo),
            ("src/importa.rs", en_mente),
        ]),
        call_order: BTreeMap::from([
            (fuera.to_owned(), vec![(4, por_constante.to_owned())]),
            (debil.to_owned(), vec![(6, objetivo.to_owned())]),
        ]),
        via_uses: BTreeMap::from([(
            objetivo.to_owned(),
            vec![ViaUse {
                origin: por_constante.to_owned(),
                symbol: "por_constante".to_owned(),
                file: "src/tabla.rs".to_owned(),
                line: 12,
                via: "REGISTRO".to_owned(),
            }],
        )]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let out = sin_tests(&g, &levels, "src/objetivo.rs::objetivo");
    let imp = &out[0];
    let got = filas(imp);
    assert!(
        got.contains(&("src/tabla.rs", "por_constante", 1)),
        "la fila via llega a distancia 1: {got:?}"
    );
    let via_row = imp
        .product
        .iter()
        .find(|r| r.file == "src/tabla.rs")
        .expect("tabla row");
    assert_eq!(via_row.via, "REGISTRO", "{via_row:?}");
    assert_eq!(via_row.uses, "objetivo", "{via_row:?}");
    // The chain continues through the via symbol to its own user.
    assert!(
        got.contains(&("src/fuera.rs", "fuera", 2)),
        "fuera usa a por_constante: {got:?}"
    );
    // The module-level use adds its file and ends there.
    let mod_row = imp
        .product
        .iter()
        .find(|r| r.file == "src/mente.rs")
        .expect("module row");
    assert!(mod_row.module_ref && mod_row.symbol.is_empty(), "{mod_row:?}");
    assert_eq!(mod_row.distance, 1, "{mod_row:?}");
    // Ambiguous is named, never followed: neither debil nor encima rows.
    assert!(!got.iter().any(|(f, _, _)| *f == "src/debil.rs"), "{got:?}");
    assert!(!got.iter().any(|(f, _, _)| *f == "src/encima.rs"), "{got:?}");
    let dudas = imp.ambiguous.as_ref().expect("the doubt is named");
    assert_eq!((dudas.uses_total, dudas.files_total), (1, 1), "{imp:?}");
    let amb = &dudas.files[0];
    assert_eq!(
        (amb.symbol.as_str(), amb.file.as_str(), amb.line),
        ("debil", "src/debil.rs", 6),
        "{amb:?}"
    );
    // The module branch ended while src/importa.rs imports that file.
    assert_eq!(imp.module_terminated.len(), 1, "{imp:?}");
    let end = &imp.module_terminated[0];
    assert_eq!(end.file, "src/mente.rs", "{end:?}");
    assert_eq!(end.uses, "objetivo", "{end:?}");
    assert_eq!(end.importers, ["src/importa.rs"], "{end:?}");
    // Distance-1 files are exactly symbol_targets' firm-use files.
    let rank: BTreeMap<String, f64> =
        g.symbols.iter().map(|s| (s.id.clone(), 1.0)).collect();
    let brief = orient(
        &g,
        &cfg19(),
        &rank,
        &levels,
        None,
        &BTreeSet::new(),
        &|_: &str, _: u32, _: &str| false,
        "src/objetivo.rs::objetivo",
        DEFAULT_TOP,
    )
    .unwrap_or_else(|e| panic!("orient resolves: {e:?}"));
    let mut direct_brief: Vec<&str> = brief.symbol_targets[0]
        .uses
        .iter()
        .map(|u| u.file.as_str())
        .collect();
    direct_brief.dedup();
    // Files of the brief's uses arrive sorted same-file last; compare sets.
    let set_brief: BTreeSet<&str> = direct_brief.iter().copied().collect();
    let set_impact: BTreeSet<&str> = imp
        .product
        .iter()
        .chain(imp.other.iter())
        .filter(|r| r.distance == 1)
        .map(|r| r.file.as_str())
        .collect();
    assert_eq!(set_impact, set_brief, "distance 1 == symbol_targets files");
}

#[test]
fn una_fila_por_archivo_al_camino_mas_corto_y_el_orden_es_estable() {
    let objetivo = "src/objetivo.rs:1:objetivo";
    let medio = "src/medio.rs:10:medio";
    // Two direct users in one file (earlier call line wins the row)
    // plus a slower symbol of the same file the chain still crosses.
    let zeta = "src/doble.rs:5:zeta";
    let alfa = "src/doble.rs:50:alfa";
    let indirecto = "src/doble.rs:80:indirecto";
    let cima = "src/cima.rs:3:cima";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo.rs", "objetivo", 1, 5),
            simbolo(medio, "src/medio.rs", "medio", 10, 14),
            simbolo(zeta, "src/doble.rs", "zeta", 5, 8),
            simbolo(alfa, "src/doble.rs", "alfa", 50, 53),
            simbolo(indirecto, "src/doble.rs", "indirecto", 80, 83),
            simbolo(cima, "src/cima.rs", "cima", 3, 6),
        ],
        strong_edges: aristas(&[
            (medio, objetivo),
            (zeta, objetivo),
            (alfa, objetivo),
            (indirecto, medio),
            (cima, indirecto),
        ]),
        edges: aristas(&[
            (medio, objetivo),
            (zeta, objetivo),
            (alfa, objetivo),
            (indirecto, medio),
            (cima, indirecto),
        ]),
        call_order: BTreeMap::from([
            (zeta.to_owned(), vec![(6, objetivo.to_owned())]),
            (alfa.to_owned(), vec![(51, objetivo.to_owned())]),
            (indirecto.to_owned(), vec![(81, medio.to_owned())]),
            (cima.to_owned(), vec![(4, indirecto.to_owned())]),
        ]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &sin_tests(&g, &levels, "src/objetivo.rs::objetivo")[0];
    let doble: Vec<_> = imp
        .product
        .iter()
        .filter(|r| r.file == "src/doble.rs")
        .collect();
    assert_eq!(doble.len(), 1, "one row per file: {:?}", imp.product);
    assert_eq!(doble[0].symbol, "zeta", "earlier line wins at equal distance");
    assert_eq!(doble[0].distance, 1);
    // The slower symbol of doble.rs still carries cima at distance 3.
    let cima_row = imp
        .product
        .iter()
        .find(|r| r.file == "src/cima.rs")
        .expect("cima row");
    assert_eq!((cima_row.uses.as_str(), cima_row.distance), ("indirecto", 3), "{cima_row:?}");
    // Stable order: distance, then file.
    let orden: Vec<(&str, usize)> = imp
        .product
        .iter()
        .map(|r| (r.file.as_str(), r.distance))
        .collect();
    assert_eq!(
        orden,
        [
            ("src/doble.rs", 1),
            ("src/medio.rs", 1),
            ("src/cima.rs", 3),
        ],
        "{orden:?}"
    );
}

#[test]
fn producto_primero_y_la_cadena_no_continua_por_una_prueba() {
    let objetivo = "src/objetivo.rs:1:objetivo";
    let prod = "src/prod.rs:3:prod";
    // A #[cfg(test)] symbol inside a product file (test_sym says so)
    // and a symbol in a declared test area: both listed apart, and
    // nobody above them is reached through them.
    let prueba_fn = "src/huella.rs:20:prueba_fn";
    let sobre_prueba = "src/sobre_prueba.rs:3:sobre_prueba";
    let en_tests = "tests/t.rs:4:en_tests";
    let sobre_tests = "src/sobre_tests.rs:3:sobre_tests";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo.rs", "objetivo", 1, 5),
            simbolo(prod, "src/prod.rs", "prod", 3, 6),
            simbolo(prueba_fn, "src/huella.rs", "prueba_fn", 20, 24),
            simbolo(sobre_prueba, "src/sobre_prueba.rs", "sobre_prueba", 3, 6),
            simbolo(en_tests, "tests/t.rs", "en_tests", 4, 7),
            simbolo(sobre_tests, "src/sobre_tests.rs", "sobre_tests", 3, 6),
        ],
        strong_edges: aristas(&[
            (prod, objetivo),
            (prueba_fn, objetivo),
            (sobre_prueba, prueba_fn),
            (en_tests, objetivo),
            (sobre_tests, en_tests),
        ]),
        edges: aristas(&[
            (prod, objetivo),
            (prueba_fn, objetivo),
            (sobre_prueba, prueba_fn),
            (en_tests, objetivo),
            (sobre_tests, en_tests),
        ]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let es_test = |_: &str, _: u32, name: &str| name == "prueba_fn";
    let imp = &cadena(&g, &cfg19(), &levels, &es_test, "src/objetivo.rs::objetivo")[0];
    assert_eq!(imp.product_total, 1, "{imp:?}");
    assert_eq!(imp.product[0].file, "src/prod.rs", "{imp:?}");
    assert_eq!(imp.other_total, 2, "{imp:?}");
    let otros: Vec<&str> = imp.other.iter().map(|r| r.file.as_str()).collect();
    assert_eq!(otros, ["src/huella.rs", "tests/t.rs"], "{otros:?}");
    assert!(
        imp.product.iter().chain(imp.other.iter()).all(|r| r.file != "src/sobre_prueba.rs" && r.file != "src/sobre_tests.rs"),
        "the chain must not continue through a test: {imp:?}"
    );
}

#[test]
fn los_ciclos_terminan_y_el_objetivo_no_sale_como_afectado() {
    let objetivo = "src/objetivo.rs:1:objetivo";
    let a = "src/a.rs:3:a";
    let b = "src/b.rs:3:b";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo.rs", "objetivo", 1, 5),
            simbolo(a, "src/a.rs", "a", 3, 8),
            simbolo(b, "src/b.rs", "b", 3, 8),
        ],
        // a <-> b, b back into objetivo's file, objetivo calls b, a
        // recurses into itself: the walk ends, objetivo never rows.
        strong_edges: aristas(&[(a, objetivo), (a, b), (b, a), (objetivo, b), (a, a)]),
        edges: aristas(&[(a, objetivo), (a, b), (b, a), (objetivo, b), (a, a)]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &sin_tests(&g, &levels, "src/objetivo.rs::objetivo")[0];
    assert_eq!(
        filas(imp),
        [("src/a.rs", "a", 1), ("src/b.rs", "b", 2)],
        "{imp:?}"
    );
}

#[test]
fn homonimos_en_archivos_distintos_tienen_cadenas_separadas() {
    let uno_same = "src/uno.rs:1:misma";
    let dos_same = "src/dos.rs:1:misma";
    let user_a = "src/user_a.rs:3:user_a";
    let user_b = "src/user_b.rs:3:user_b";
    let super_a = "src/super_a.rs:3:super_a";
    let g = Graph {
        symbols: vec![
            simbolo(uno_same, "src/uno.rs", "misma", 1, 4),
            simbolo(dos_same, "src/dos.rs", "misma", 1, 4),
            simbolo(user_a, "src/user_a.rs", "user_a", 3, 6),
            simbolo(user_b, "src/user_b.rs", "user_b", 3, 6),
            simbolo(super_a, "src/super_a.rs", "super_a", 3, 6),
        ],
        strong_edges: aristas(&[
            (user_a, uno_same),
            (user_b, dos_same),
            (super_a, user_a),
        ]),
        edges: aristas(&[
            (user_a, uno_same),
            (user_b, dos_same),
            (super_a, user_a),
        ]),
        ..Default::default()
    };
    let levels = niveles(&[]);
    // Qualified: only that symbol's chain.
    let one = sin_tests(&g, &levels, "src/uno.rs::misma");
    assert_eq!(one.len(), 1, "{one:?}");
    assert_eq!(
        filas(&one[0]),
        [("src/user_a.rs", "user_a", 1), ("src/super_a.rs", "super_a", 2)],
        "{one:?}"
    );
    // By bare name: one entry per definition, never mixed.
    let both = sin_tests(&g, &levels, "misma");
    assert_eq!(both.len(), 2, "{both:?}");
    for imp in &both {
        assert_eq!(imp.symbol, "misma");
        let files: Vec<&str> = imp
            .product
            .iter()
            .map(|r| r.file.as_str())
            .collect();
        if imp.file == "src/uno.rs" {
            assert_eq!(files, ["src/user_a.rs", "src/super_a.rs"], "{imp:?}");
        } else {
            assert_eq!(imp.file, "src/dos.rs", "{imp:?}");
            assert_eq!(files, ["src/user_b.rs"], "{imp:?}");
        }
    }
}

#[test]
fn un_archivo_o_modulo_como_objetivo_es_un_error_que_dice_como_pedirlo() {
    let (g, levels) = grafo_cadena();
    let cfg = ProjectConfig {
        modules: [("Todo".to_owned(), vec!["src/".to_owned()])]
            .into_iter()
            .collect(),
        ..cfg19()
    };
    for target in ["src/objetivo.rs", "Todo"] {
        let err = impact(
            &g,
            &cfg,
            &levels,
            &|_: &str, _: u32, _: &str| false,
            target,
        )
        .expect_err("a file or module target is rejected");
        let msg = format!("{err:?}");
        assert!(
            msg.contains("--impact needs a symbol target") && msg.contains("<file>::<symbol>"),
            "{target}: {msg}"
        );
    }
}

#[test]
fn un_simbolo_sin_usuarios_trae_la_cadena_vacia() {
    let solitaria = "src/sola.rs:1:solitaria";
    let g = Graph {
        symbols: vec![simbolo(solitaria, "src/sola.rs", "solitaria", 1, 3)],
        ..Default::default()
    };
    let levels = niveles(&[("DEAD_CANDIDATE", solitaria)]);
    let imp = &sin_tests(&g, &levels, "src/sola.rs::solitaria")[0];
    assert_eq!(imp.symbol, "solitaria");
    assert_eq!(imp.state, "DEAD_CANDIDATE");
    assert_eq!(imp.product_total, 0, "{imp:?}");
    assert_eq!(imp.other_total, 0, "{imp:?}");
    assert!(imp.product.is_empty() && imp.other.is_empty(), "{imp:?}");
    assert!(imp.ambiguous.is_none() && imp.module_terminated.is_empty(), "{imp:?}");
}

#[test]
fn la_lista_es_completa_sin_tope() {
    let objetivo = "src/objetivo.rs:1:objetivo";
    let mut symbols = vec![simbolo(objetivo, "src/objetivo.rs", "objetivo", 1, 5)];
    let mut pares: Vec<(String, String)> = Vec::new();
    for i in 0..30 {
        let id = format!("src/user{i:02}.rs:1:user{i:02}");
        let file = format!("src/user{i:02}.rs");
        let name = format!("user{i:02}");
        symbols.push(simbolo(&id, &file, &name, 1, 4));
        pares.push((id, objetivo.to_owned()));
    }
    let refs: Vec<(&str, &str)> = pares.iter().map(|(o, d)| (o.as_str(), d.as_str())).collect();
    let g = Graph {
        symbols,
        strong_edges: aristas(&refs),
        edges: aristas(&refs),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &sin_tests(&g, &levels, "src/objetivo.rs::objetivo")[0];
    assert_eq!(imp.product_total, 30, "no cap: {:?}", imp.product_total);
    assert_eq!(imp.product.len(), 30);
}

#[test]
fn el_archivo_del_objetivo_tambien_sale_marcado() {
    let objetivo = "src/objetivo.rs:1:objetivo";
    let ayuda = "src/objetivo.rs:20:ayuda";
    let fuera = "src/fuera.rs:3:fuera";
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo.rs", "objetivo", 1, 5),
            simbolo(ayuda, "src/objetivo.rs", "ayuda", 20, 24),
            simbolo(fuera, "src/fuera.rs", "fuera", 3, 6),
        ],
        strong_edges: aristas(&[(ayuda, objetivo), (fuera, ayuda)]),
        edges: aristas(&[(ayuda, objetivo), (fuera, ayuda)]),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &sin_tests(&g, &levels, "src/objetivo.rs::objetivo")[0];
    let same = imp
        .product
        .iter()
        .find(|r| r.file == "src/objetivo.rs")
        .expect("same-file row is shown, not hidden");
    assert!(same.same_file, "{same:?}");
    assert_eq!(same.distance, 1, "{same:?}");
    let fuera_row = imp
        .product
        .iter()
        .find(|r| r.file == "src/fuera.rs")
        .expect("fuera row");
    assert!(!fuera_row.same_file, "{fuera_row:?}");
    assert_eq!(fuera_row.distance, 2, "{fuera_row:?}");
}

#[test]
fn una_prueba_en_linea_no_esconde_el_codigo_de_producto_de_su_archivo() {
    // src/ambos.rs reaches the target at distance 1 through its inline
    // test and at distance 2 through its product code: it is a product
    // file, and the row says so.
    let objetivo = "src/objetivo.rs:1:objetivo";
    let medio = "src/medio.rs:3:medio";
    let real = "src/ambos.rs:3:real";
    let prueba = "src/ambos.rs:20:prueba";
    let pares = [(medio, objetivo), (real, medio), (prueba, objetivo)];
    let g = Graph {
        symbols: vec![
            simbolo(objetivo, "src/objetivo.rs", "objetivo", 1, 5),
            simbolo(medio, "src/medio.rs", "medio", 3, 6),
            simbolo(real, "src/ambos.rs", "real", 3, 6),
            simbolo(prueba, "src/ambos.rs", "prueba", 20, 24),
        ],
        strong_edges: aristas(&pares),
        edges: aristas(&pares),
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let es_test = |_: &str, _: u32, name: &str| name == "prueba";
    let imp = &cadena(&g, &cfg19(), &levels, &es_test, "src/objetivo.rs::objetivo")[0];
    assert_eq!((imp.product_total, imp.other_total), (2, 0), "{imp:?}");
    let ambos = &imp.product[1];
    assert_eq!(
        (ambos.file.as_str(), ambos.symbol.as_str(), ambos.distance),
        ("src/ambos.rs", "real", 2),
        "{ambos:?}"
    );
}

#[test]
fn las_advertencias_solo_nombran_archivos_no_listados_con_tope_y_total() {
    // `usa` reaches the target firmly and also holds a doubt; 13 more
    // files hold only doubts (2 uses each), and 8 files import the one
    // where a branch ends at module level, `usa` among them.
    let objetivo = "src/objetivo.rs:1:objetivo";
    let usa = "src/usa.rs:3:usa";
    let en_mente = "src/mente.rs:9:en_mente";
    let mut symbols = vec![
        simbolo(objetivo, "src/objetivo.rs", "objetivo", 1, 5),
        simbolo(usa, "src/usa.rs", "usa", 3, 6),
        simbolo("src/usa.rs:9:duda", "src/usa.rs", "duda", 9, 12),
        simbolo(en_mente, "src/mente.rs", "en_mente", 9, 12),
    ];
    let firmes = vec![(usa.to_owned(), objetivo.to_owned())];
    let mut todas = firmes.clone();
    todas.push(("src/usa.rs:9:duda".to_owned(), objetivo.to_owned()));
    let mut modulos: BTreeMap<String, Vec<String>> = BTreeMap::new();
    modulos.insert("src/mente.rs".to_owned(), vec![objetivo.to_owned()]);
    modulos.insert("src/usa.rs".to_owned(), vec![en_mente.to_owned()]);
    for i in 10..23 {
        let file = format!("src/duda{i}.rs");
        for (n, line) in [("uno", 3), ("dos", 9)] {
            let id = format!("{file}:{line}:{n}");
            symbols.push(simbolo(&id, &file, n, line, line + 3));
            todas.push((id, objetivo.to_owned()));
        }
        if i < 17 {
            modulos.insert(file, vec![en_mente.to_owned()]);
        }
    }
    let par = |v: &[(String, String)]| {
        aristas(&v.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>())
    };
    let g = Graph {
        symbols,
        strong_edges: par(&firmes),
        edges: par(&todas),
        module_refs: modulos.clone(),
        strong_module_refs: modulos,
        ..Default::default()
    };
    let levels = niveles(&[("ALIVE_PRODUCT", objetivo)]);
    let imp = &sin_tests(&g, &levels, "src/objetivo.rs::objetivo")[0];
    let dudas = imp.ambiguous.as_ref().expect("doubts outside the list");
    assert_eq!((dudas.uses_total, dudas.files_total), (26, 13), "{dudas:?}");
    assert_eq!(dudas.files.len(), MAX_IMPACT_AMBIGUOUS, "{dudas:?}");
    let primera = &dudas.files[0];
    assert_eq!(
        (primera.file.as_str(), primera.line, primera.symbol.as_str(), primera.uses),
        ("src/duda10.rs", 3, "uno", 2),
        "{primera:?}"
    );
    assert!(dudas.files.iter().all(|d| d.file != "src/usa.rs"), "already listed: {dudas:?}");
    assert_eq!(imp.module_terminated.len(), 1, "{imp:?}");
    let end = &imp.module_terminated[0];
    assert_eq!(end.importers_total, 7, "src/usa.rs is already listed: {end:?}");
    assert_eq!(end.importers.len(), MAX_IMPACT_IMPORTERS, "{end:?}");
}

/// T-RUST-19FB (since 0.7.0): `product_files`/`other_files` are the
/// rows' files, sorted with no repeats — alphabetical, unlike the
/// rows (by distance); empty when nothing reaches the symbol.
#[test]
fn las_lists_de_archivos_van_ordenadas_sin_repetir() {
    let (g, levels) = grafo_cadena();
    let imp = &sin_tests(&g, &levels, "src/objetivo.rs::objetivo")[0];
    let orden_filas: Vec<&str> = imp.product.iter().map(|r| r.file.as_str()).collect();
    assert_eq!(orden_filas, ["src/medio.rs", "src/cima.rs", "src/raiz.rs"], "rows by distance");
    assert_eq!(imp.product_files, ["src/cima.rs", "src/medio.rs", "src/raiz.rs"], "{imp:?}");
    assert!(imp.other_files.is_empty(), "{imp:?}");
    // And they travel in JSON.
    let v = serde_json::to_value(imp).expect("serializes");
    assert_eq!(v["product_files"], serde_json::json!(["src/cima.rs", "src/medio.rs", "src/raiz.rs"]), "{v}");
    assert_eq!(v["other_files"], serde_json::json!([]), "{v}");
}
