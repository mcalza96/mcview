//! Candados T-RUST-18P: atenuar pares espejo en duplicados.
//!
//! Un grupo o par es espejo cuando sus copias viven en el mismo archivo o
//! tipo y sus nombres son opuestos (next/previous, get/set, ...) o
//! versiones sync/async (`fetch`/`fetch_async`, `foo`/`afoo`). Los espejos
//! se marcan (`espejo: true`) y van al final del reporte, sin esconderse:
//! el total no cambia.

use mcview_views::duplicates::{
    analyze, es_espejo, grupo_es_espejo, DupSymbol, SkeletonEntry,
};

fn sym(name: &str, file: &str) -> DupSymbol {
    DupSymbol {
        name: name.to_owned(),
        file: file.to_owned(),
        line: 1,
        kind: "function".to_owned(),
    }
}

fn entry(name: &str, file: &str, skeleton: &str) -> SkeletonEntry {
    SkeletonEntry {
        name: name.to_owned(),
        file: file.to_owned(),
        line: 1,
        kind: "function".to_owned(),
        skeleton: Some(skeleton.to_owned()),
        blocks: vec![],
    }
}

#[test]
fn next_previous_mismo_archivo_es_espejo() {
    assert!(es_espejo(&sym("next_x", "a.rs"), &sym("previous_x", "a.rs")));
    assert!(es_espejo(&sym("prev_x", "a.rs"), &sym("next_x", "a.rs")));
    assert!(grupo_es_espejo(&[sym("next_x", "a.rs"), sym("previous_x", "a.rs")]));
}

#[test]
fn fetch_async_es_espejo_y_afoo_tambien() {
    assert!(es_espejo(&sym("fetch", "a.rs"), &sym("fetch_async", "a.rs")));
    assert!(es_espejo(&sym("foo", "a.rs"), &sym("afoo", "a.rs")));
    assert!(es_espejo(&sym("load", "a.rs"), &sym("load_async", "a.rs")));
}

#[test]
fn mismo_tipo_en_otro_archivo_es_espejo() {
    assert!(es_espejo(
        &sym("Link::open_it", "a.rs"),
        &sym("Link::close_it", "b.rs")
    ));
}

#[test]
fn copias_distintas_sin_opuestos_no_es_espejo() {
    assert!(!es_espejo(&sym("foo", "a.rs"), &sym("foo", "b.rs")));
    assert!(!es_espejo(&sym("alpha", "m.rs"), &sym("beta", "n.rs")));
    assert!(!grupo_es_espejo(&[sym("foo", "a.rs"), sym("foo", "b.rs")]));
    // Mismo nombre en el mismo archivo: copia lisa, no espejo.
    assert!(!es_espejo(&sym("foo", "a.rs"), &sym("foo", "a.rs")));
    // Bloques de la misma funcion (`/if` vs `/else`): mismo nombre base.
    assert!(!es_espejo(&sym("main/if", "m.py"), &sym("main/else", "m.py")));
    assert!(!grupo_es_espejo(&[
        sym("main/if", "m.py"),
        sym("main/if", "m.py"),
        sym("main/else", "m.py")
    ]));
}

#[test]
fn analyze_marca_y_manda_espejos_al_final_sin_esconder() {
    let esqueleto = "Uno|Dos|Tres|Cuatro";
    let grande = "Cinco|Seis|Siete|Ocho";
    let rep = analyze(
        &[
            entry("copia_uno", "a.rs", esqueleto),
            entry("copia_uno", "b.rs", esqueleto),
            entry("otro_uno", "m.rs", grande),
            entry("otro_dos", "n.rs", grande),
            // Grupo espejo mas grande: sin atenuar iria primero por tamano.
            entry("next_x", "c.rs", "Alfa|Beta|Gamma|Delta"),
            entry("previous_x", "c.rs", "Alfa|Beta|Gamma|Delta"),
            entry("next_x_async", "c.rs", "Alfa|Beta|Gamma|Delta"),
        ],
        0.80,
        false,
    );
    assert_eq!(rep.type12.len(), 3, "nada se esconde: {:?}", rep.type12);
    assert_eq!(rep.total(), 3);
    assert!(!rep.type12[0].espejo && !rep.type12[1].espejo);
    assert!(rep.type12[2].espejo, "el espejo va al final: {:?}", rep.type12);
    let nombres: Vec<&str> = rep.type12[2].symbols.iter().map(|s| s.name.as_str()).collect();
    assert!(nombres.contains(&"next_x") && nombres.contains(&"previous_x"));
}

#[test]
fn scrapling_ocho_grupos_espejo_quedan_al_final() {
    // Replica sintetica del aporte D4Vinci/Scrapling.md: 8 grupos pares
    // intencionales (next/previous, sync/async) mas 2 grupos lisos. El
    // repo externo no se clona; las formas son las que describe el aporte.
    let lisos = [("copia", "copia"), ("alpha", "beta")];
    let espejos = [
        ("next_page", "previous_page"),
        ("get_item", "set_item"),
        ("open_conn", "close_conn"),
        ("push_job", "pop_job"),
        ("first_hit", "last_hit"),
        ("start_run", "end_run"),
        ("fetch", "fetch_async"),
        ("load", "load_async"),
    ];
    let mut entradas = Vec::new();
    for (i, (a, b)) in lisos.iter().enumerate() {
        let esq = format!("Liso{i}|A{i}|B{i}|C{i}");
        entradas.push(entry(a, &format!("liso{i}_a.rs"), &esq));
        entradas.push(entry(b, &format!("liso{i}_b.rs"), &esq));
    }
    for (i, (a, b)) in espejos.iter().enumerate() {
        let esq = format!("Espejo{i}|A{i}|B{i}|C{i}");
        entradas.push(entry(a, "scraping/links.py", &esq));
        entradas.push(entry(b, "scraping/links.py", &esq));
    }
    let rep = analyze(&entradas, 0.80, false);
    assert_eq!(rep.type12.len(), 10, "8 espejos + 2 lisos, nada se esconde");
    assert_eq!(rep.total(), 10);
    assert!(rep.type12[..2].iter().all(|g| !g.espejo), "lisos primero");
    assert!(rep.type12[2..].iter().all(|g| g.espejo), "espejos al final");
}

#[test]
fn par_casi_espejo_se_marca_y_va_al_final() {
    // Par type-3 espejo con mas volumen que el liso: igual queda al final.
    // Bases disjuntas para que solo se formen los dos pares buscados.
    let espejo_palabras: Vec<String> = (1..=20).map(|i| format!("w{i}")).collect();
    let liso_palabras: Vec<String> = (1..=20).map(|i| format!("v{i}")).collect();
    let base_e = espejo_palabras.join(" ");
    let base_l = liso_palabras.join(" ");
    let espejo_a = format!("{base_e} |a|b|c");
    let espejo_b = format!(
        "{} |a|b|c",
        {
            let mut p = espejo_palabras.clone();
            p.push("w21".to_owned());
            p.join(" ")
        }
    );
    let liso_a = format!("{base_l} |d|e|f");
    let liso_b = format!(
        "{} |d|e|f",
        {
            let mut p = liso_palabras.clone();
            p.push("v22".to_owned());
            p.join(" ")
        }
    );
    let rep = analyze(
        &[
            entry("plano_uno", "x.rs", &liso_a),
            entry("plano_dos", "y.rs", &liso_b),
            entry("next_page", "z.rs", &espejo_a),
            entry("previous_page", "z.rs", &espejo_b),
        ],
        0.80,
        false,
    );
    assert_eq!(rep.type3.len(), 2, "dos pares casi: {:?}", rep.type3);
    assert!(!rep.type3[0].espejo, "el liso primero");
    assert!(rep.type3[1].espejo, "el espejo al final: {:?}", rep.type3);
}
