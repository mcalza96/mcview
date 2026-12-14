//! Candados T-RUST-18N: homónimos divergentes.
//!
//! Mismo nombre en 2+ archivos, agrupado por forma de cuerpo, con la
//! marca de divergencia. Cada caso afirma sobre el RESULTADO (grupos,
//! variantes, divergencia), no sobre «corrió sin romper».

use mcview_views::homonyms::{analyze, homonyms_of_target, HomonymEntry};
use std::collections::BTreeSet;

fn entry(name: &str, file: &str, line: u32, skeleton: &str) -> HomonymEntry {
    HomonymEntry {
        name: name.to_owned(),
        file: file.to_owned(),
        line,
        top_level: true,
        exported: true,
        default_export: false,
        skeleton: skeleton.to_owned(),
    }
}

// Rust rows: una forma por sentencia unida con `|` (statement_count).
const CUERPO_A: &str = "Call|Assign|Return|If";
const CUERPO_B: &str = "Call|Assign|Return|While";

#[test]
fn tres_archivos_dos_iguales_una_distinta_da_dos_variantes() {
    let grupos = analyze(&[
        entry("isRecord", "src/a.ts", 10, CUERPO_A),
        entry("isRecord", "src/b.ts", 10, CUERPO_A),
        entry("isRecord", "src/c.ts", 22, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    let g = &grupos[0];
    assert_eq!(g.name, "isRecord");
    assert_eq!(g.variants.len(), 2, "dos variantes, fue: {g:?}");
    assert!(g.divergent, "más de una variante se marca, fue: {g:?}");
    assert_eq!(g.copies(), 3);
    assert_eq!(
        g.files,
        vec![
            "src/a.ts".to_owned(),
            "src/b.ts".to_owned(),
            "src/c.ts".to_owned()
        ]
    );
    assert_eq!(
        g.variants[0].symbols.len(),
        2,
        "la primera vista agrupa a+{g:?}"
    );
    assert_eq!(g.variants[1].symbols.len(), 1);
}

#[test]
fn tres_copias_identicas_de_una_linea_no_aparecen() {
    let grupos = analyze(&[
        entry("tiny", "src/a.ts", 1, "Return"),
        entry("tiny", "src/b.ts", 1, "Return"),
        entry("tiny", "src/c.ts", 1, "Return"),
    ]);
    assert!(
        grupos.is_empty(),
        "trivial idéntico se excluye, fue: {grupos:?}"
    );
}

#[test]
fn divergente_de_una_linea_si_aparece() {
    let grupos = analyze(&[
        entry("tiny", "src/a.ts", 1, "Return"),
        entry("tiny", "src/b.ts", 1, "Raise"),
    ]);
    assert_eq!(
        grupos.len(),
        1,
        "divergente se muestra igual, fue: {grupos:?}"
    );
    assert!(grupos[0].divergent);
    assert_eq!(grupos[0].variants.len(), 2);
}

#[test]
fn un_solo_archivo_no_es_homonimo() {
    let grupos = analyze(&[
        entry("solo", "src/a.ts", 1, CUERPO_A),
        entry("solo", "src/a.ts", 40, CUERPO_B),
    ]);
    assert!(grupos.is_empty(), "un archivo no homonima, fue: {grupos:?}");
}

#[test]
fn sin_cuerpo_no_es_comparable() {
    let grupos = analyze(&[
        entry("decl", "src/a.ts", 1, ""),
        entry("decl", "src/b.ts", 1, ""),
    ]);
    assert!(
        grupos.is_empty(),
        "sin esqueleto no se agrupa, fue: {grupos:?}"
    );
}

#[test]
fn homonyms_of_target_deja_solo_los_que_tocan_con_todos_sus_lugares() {
    let grupos = analyze(&[
        entry("isRecord", "src/a.ts", 10, CUERPO_A),
        entry("isRecord", "src/b.ts", 10, CUERPO_B),
        entry("otro", "src/b.ts", 50, CUERPO_A),
        entry("otro", "src/c.ts", 50, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 2);
    let files: BTreeSet<String> = ["src/a.ts".to_owned()].into_iter().collect();
    let filtrado = homonyms_of_target(&grupos, &files);
    assert_eq!(filtrado.len(), 1, "solo el grupo que toca a.ts");
    assert_eq!(filtrado[0].name, "isRecord");
    assert_eq!(filtrado[0].copies(), 2, "los lugares no se recortan");
}

// Candados T-RUST-18T (M-450): cada regla afirma sobre el RESULTADO.

/// Regla 1: los archivos de test por nombre no entran, aunque la
/// config no los excluya (`*.test.*`, `*.spec.*`, `__tests__/`).
#[test]
fn copias_solo_en_tests_no_hominiman() {
    let grupos = analyze(&[
        entry("formatBytes", "src/a.test.ts", 1, CUERPO_A),
        entry("formatBytes", "src/b.test.ts", 1, CUERPO_B),
        entry("formatBytes", "src/__tests__/c.ts", 1, CUERPO_A),
        entry("formatBytes", "src/d.spec.tsx", 1, CUERPO_B),
    ]);
    assert!(
        grupos.is_empty(),
        "todo en tests se excluye, fue: {grupos:?}"
    );
}

/// Regla 1: una copia en test se recorta y el grupo puede sobrevivir
/// con las copias de verdad.
#[test]
fn copia_en_test_se_recorta_y_el_grupo_sobrevive() {
    let grupos = analyze(&[
        entry("formatBytes", "src/a.ts", 1, CUERPO_A),
        entry("formatBytes", "src/b.ts", 1, CUERPO_B),
        entry("formatBytes", "src/a.test.ts", 1, CUERPO_A),
    ]);
    assert_eq!(grupos.len(), 1, "sobrevive con a.ts y b.ts, fue: {grupos:?}");
    assert!(grupos[0].divergent);
    assert_eq!(grupos[0].copies(), 2, "la copia de test no cuenta");
}

/// Regla 2: lo definido dentro de otra función o componente no es
/// nivel de módulo (`handleSubmit` en componentes → fuera).
#[test]
fn handlesubmit_dentro_de_componentes_no_hominima() {
    let anidada = |file: &str| HomonymEntry {
        top_level: false,
        ..entry("handleSubmit", file, 3, CUERPO_A)
    };
    let grupos = analyze(&[anidada("src/a.tsx"), anidada("src/b.tsx")]);
    assert!(
        grupos.is_empty(),
        "closures/handlers fuera, fue: {grupos:?}"
    );
}

/// Regla 2: las copias de nivel de módulo sí cuentan aunque el
/// mismo nombre viva anidado en otro archivo.
#[test]
fn anidadas_se_recortan_y_el_modulo_sobrevive() {
    let anidada = HomonymEntry {
        top_level: false,
        ..entry("handleSubmit", "src/b.tsx", 3, CUERPO_A)
    };
    let grupos = analyze(&[
        entry("handleSubmit", "src/a.tsx", 1, CUERPO_A),
        entry("handleSubmit", "src/c.tsx", 1, CUERPO_B),
        anidada,
    ]);
    assert_eq!(grupos.len(), 1, "sobrevive con a.tsx y c.tsx, fue: {grupos:?}");
    assert!(grupos[0].divergent);
}

/// Regla 3: el default-export de `page`/`layout` es convención
/// (Next lo llama por lugar), esté o no exportado lo demás.
#[test]
fn default_de_page_y_layout_no_hominima() {
    let pagina = |file: &str| HomonymEntry {
        default_export: true,
        ..entry("Page", file, 1, CUERPO_A)
    };
    let grupos = analyze(&[
        pagina("app/a/page.tsx"),
        HomonymEntry {
            default_export: true,
            ..entry("Page", "app/b/page.tsx", 1, CUERPO_B)
        },
        HomonymEntry {
            default_export: true,
            ..entry("Layout", "app/a/layout.tsx", 1, CUERPO_A)
        },
        HomonymEntry {
            default_export: true,
            ..entry("Layout", "app/b/layout.tsx", 1, CUERPO_B)
        },
    ]);
    assert!(
        grupos.is_empty(),
        "default de page/layout fuera, fue: {grupos:?}"
    );
}

/// Regla 3: el mismo nombre cuenta cuando NO es el default-export
/// del archivo de convención, o cuando el archivo no es page/layout.
#[test]
fn page_no_default_o_fuera_de_page_si_cuenta() {
    let grupos = analyze(&[
        entry("Page", "app/a/page.tsx", 1, CUERPO_A),
        entry("Page", "app/b/page.tsx", 1, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "Page no default homonima, fue: {grupos:?}");
    let diseno = |file: &str| HomonymEntry {
        default_export: true,
        ..entry("Card", file, 1, CUERPO_A)
    };
    let grupos = analyze(&[
        diseno("src/a/Card.tsx"),
        HomonymEntry {
            default_export: true,
            ..entry("Card", "src/b/Card.tsx", 1, CUERPO_B)
        },
    ]);
    assert_eq!(grupos.len(), 1, "default fuera de page/layout cuenta, fue: {grupos:?}");
}

/// Regla 3: verbos en route, nombres de convención y `default`
/// literal de page/layout no entran.
#[test]
fn convenciones_de_framework_no_hominiman() {
    let grupos = analyze(&[
        entry("GET", "app/api/route.ts", 1, CUERPO_A),
        entry("GET", "app/otra/route.ts", 1, CUERPO_B),
        entry("generateMetadata", "app/a/page.tsx", 1, CUERPO_A),
        entry("generateMetadata", "app/b/page.tsx", 1, CUERPO_B),
        entry("action", "app/a/form.tsx", 1, CUERPO_A),
        entry("action", "app/b/form.tsx", 1, CUERPO_B),
        entry("default", "app/a/page.tsx", 1, CUERPO_A),
        entry("default", "app/b/layout.tsx", 1, CUERPO_B),
    ]);
    assert!(
        grupos.is_empty(),
        "nombres de framework fuera, fue: {grupos:?}"
    );
}

/// Regla 3: el mismo nombre fuera de la convención sí cuenta.
#[test]
fn get_fuera_de_route_si_cuenta() {
    let grupos = analyze(&[
        entry("GET", "src/cliente.ts", 1, CUERPO_A),
        entry("GET", "src/otro.ts", 1, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "GET fuera de route.ts homonima, fue: {grupos:?}");
}

/// Regla 4: `function f(x){return e}` y `const f = (x) => e` con el
/// mismo cuerpo son UNA variante (con una sola sentencia, la regla
/// trivial 18N la retira: cero ruido, nada divergente). Las formas
/// son las que emite el extractor TS (verificadas a mano):
/// la flecha fragmenta el cuerpo en sus partes.
#[test]
fn escapehtml_funcion_y_flecha_con_mismo_cuerpo_no_diverge() {
    let grupos = analyze(&[
        entry(
            "escapeHtml",
            "src/a.ts",
            1,
            "return_statement(call_expression(member_expression(identifier,property_identifier),arguments(regex,string)))",
        ),
        entry(
            "escapeHtml",
            "src/b.ts",
            1,
            "member_expression(identifier,property_identifier)|arguments(regex(regex_pattern,regex_flags),string(string_fragment))",
        ),
    ]);
    assert!(
        grupos.iter().all(|g| !g.divergent),
        "nada divergente, fue: {grupos:?}"
    );
    assert!(
        grupos.len() <= 1,
        "a lo sumo una variante no divergente, fue: {grupos:?}"
    );
    if let Some(g) = grupos.first() {
        assert_eq!(g.variants.len(), 1, "una sola variante, fue: {g:?}");
        assert_eq!(g.copies(), 2, "las dos copias agrupan, fue: {g:?}");
    }
}

/// Regla 4 con cuerpo de 2 sentencias: la fusión sobrevive visible
/// como 1 variante no divergente.
#[test]
fn formas_distintas_con_dos_sentencias_dan_una_variante() {
    let grupos = analyze(&[
        entry("formatCache", "src/a.ts", 1, "lexical_declaration(identifier)|Return"),
        entry("formatCache", "src/b.ts", 1, "lexical_declaration(identifier)|Return"),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(!grupos[0].divergent, "no diverge, fue: {:?}", grupos[0]);
    assert_eq!(grupos[0].variants.len(), 1);
}

/// Regla 5: una sola palabra en minúscula idéntica (no divergente)
/// se va aunque tenga varias sentencias.
#[test]
fn verbo_generico_identico_no_aparece() {
    let cuerpo = "lexical_declaration(identifier)|return_statement(identifier)";
    let grupos = analyze(&[
        entry("save", "src/a.ts", 1, cuerpo),
        entry("save", "src/b.ts", 1, cuerpo),
    ]);
    assert!(
        grupos.is_empty(),
        "verbo genérico sin variantes fuera, fue: {grupos:?}"
    );
}

/// Regla 5: el verbo genérico divergente con todo exportado de
/// nivel de módulo SÍ se conserva.
#[test]
fn verbo_generico_divergente_y_exportado_se_conserva() {
    let grupos = analyze(&[
        entry("save", "src/a.ts", 1, CUERPO_A),
        entry("save", "src/b.ts", 1, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "divergente y exportado queda, fue: {grupos:?}");
    assert!(grupos[0].divergent);
}

/// Regla 5: basta una copia sin exportar para que el verbo se vaya.
#[test]
fn verbo_generico_con_copia_privada_no_aparece() {
    let privada = HomonymEntry {
        exported: false,
        ..entry("save", "src/b.ts", 1, CUERPO_B)
    };
    let grupos = analyze(&[
        entry("save", "src/a.ts", 1, CUERPO_A),
        privada,
    ]);
    assert!(
        grupos.is_empty(),
        "una copia privada lo saca, fue: {grupos:?}"
    );
}
