//! Candados T-RUST-18N: homónimos divergentes.
//!
//! Mismo nombre en 2+ archivos, agrupado por forma de cuerpo, con la
//! marca de divergencia. Cada caso afirma sobre el RESULTADO (grupos,
//! variantes, divergencia), no sobre «corrió sin romper».

use mcview_views::homonyms::{
    analyze, cross_type_copies, homonyms_of_target, HomonymEntry, HIGH_SIMILARITY,
};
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
        calls: Vec::new(),
        member_calls: Vec::new(),
        qualified_calls: Vec::new(),
        file_refs: Vec::new(),
        file_defs: Vec::new(),
        subtree_calls: Vec::new(),
        subtree_member_calls: Vec::new(),
        import_specs: std::collections::BTreeMap::new(),
        // T-RUST-19AH: libres por defecto (dueño vacío, sin trait, sin cfg).
        owner: String::new(),
        trait_impl: false,
        cfgs: Vec::new(),
    }
}

/// Una copia que llama a la otra capa por namespace (T-RUST-18Y):
/// su cuerpo alcanza el nombre compartido como miembro de otro
/// módulo (`svc.f()`).
fn llama(name: &str, file: &str, line: u32, skeleton: &str) -> HomonymEntry {
    HomonymEntry {
        member_calls: vec![name.to_owned()],
        ..entry(name, file, line, skeleton)
    }
}

/// Una copia que se referencia a sí misma por nombre pelado
/// (T-RUST-18Y retorno 1): recursión o `every(isRecord)` — la copia
/// llamándose a sí misma, nunca a otra capa.
fn pelada(name: &str, file: &str, line: u32, skeleton: &str) -> HomonymEntry {
    HomonymEntry {
        calls: vec![name.to_owned()],
        ..entry(name, file, line, skeleton)
    }
}

/// Un archivo que importa el módulo de la otra copia (T-RUST-18Y):
/// el nombre se referencia fuera de toda función (`import { f }`).
fn importa(name: &str, file: &str, line: u32, skeleton: &str) -> HomonymEntry {
    HomonymEntry {
        file_refs: vec![name.to_owned()],
        ..entry(name, file, line, skeleton)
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
        entry("tinyCache", "src/a.ts", 1, "Return"),
        entry("tinyCache", "src/b.ts", 1, "Return"),
        entry("tinyCache", "src/c.ts", 1, "Return"),
    ]);
    assert!(
        grupos.is_empty(),
        "trivial idéntico se excluye, fue: {grupos:?}"
    );
}

#[test]
fn divergente_de_una_linea_si_aparece() {
    let grupos = analyze(&[
        entry("tinyCache", "src/a.ts", 1, "Return"),
        entry("tinyCache", "src/b.ts", 1, "Raise"),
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
        entry("soloRecord", "src/a.ts", 1, CUERPO_A),
        entry("soloRecord", "src/a.ts", 40, CUERPO_B),
    ]);
    assert!(grupos.is_empty(), "un archivo no homonima, fue: {grupos:?}");
}

#[test]
fn sin_cuerpo_no_es_comparable() {
    let grupos = analyze(&[
        entry("declRecord", "src/a.ts", 1, ""),
        entry("declRecord", "src/b.ts", 1, ""),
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
        entry("otroRecord", "src/b.ts", 50, CUERPO_A),
        entry("otroRecord", "src/c.ts", 50, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 2);
    let files: BTreeSet<String> = ["src/a.ts".to_owned()].into_iter().collect();
    let filtrado = homonyms_of_target(&grupos, &files);
    assert_eq!(filtrado.len(), 1, "solo el grupo que toca a.ts");
    assert_eq!(filtrado[0].name, "isRecord");
    assert_eq!(filtrado[0].copies(), 2, "los lugares no se recortan");
}

// Candados T-RUST-18T (M-450, endurecidos por M-474 y corregidos
// por M-482): cada caso afirma sobre el RESULTADO (grupos,
// variantes, divergencia), no sobre «corrió sin romper».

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

/// Regla 3 (retorno M-474): el default-export es convención y los
/// archivos de convención no entran (Next los llama por lugar), esté o
/// no exportado lo demás.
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

/// Regla 4 (retorno M-474): los archivos de convención no entran ni
/// siquiera con copias no-default; fuera de ellos, el mismo nombre sí
/// cuenta cuando es exportado y no default.
#[test]
fn page_en_archivo_de_convencion_no_cuenta_fuera_si() {
    let grupos = analyze(&[
        entry("Page", "app/a/page.tsx", 1, CUERPO_A),
        entry("Page", "app/b/page.tsx", 1, CUERPO_B),
    ]);
    assert!(
        grupos.is_empty(),
        "page.tsx es convención aunque no sea default, fue: {grupos:?}"
    );
    let grupos = analyze(&[
        entry("Page", "src/a/Page.tsx", 1, CUERPO_A),
        entry("Page", "src/b/Page.tsx", 1, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "Page exportado fuera de convención homonima, fue: {grupos:?}");
    assert!(grupos[0].divergent);
}

/// Retorno M-474 (grupos del PO en openship): los default-export de
/// `page`/`layout`/`not-found`/`loading`/`opengraph-image` no homoniman
/// aunque los cuerpos diverjan (convención por nombre de archivo, no
/// por nombre de función).
#[test]
fn defaults_de_convencion_no_hominiman() {
    let def = |name: &str, file: &str, skel: &str| HomonymEntry {
        default_export: true,
        ..entry(name, file, 1, skel)
    };
    let grupos = analyze(&[
        def("Page", "app/a/page.tsx", CUERPO_A),
        def("Page", "app/b/page.tsx", CUERPO_B),
        def("Layout", "app/a/layout.tsx", CUERPO_A),
        def("Layout", "app/b/layout.tsx", CUERPO_B),
        def("NotFound", "app/a/not-found.tsx", CUERPO_A),
        def("NotFound", "app/b/not-found.tsx", CUERPO_B),
        def("Loading", "app/a/loading.tsx", CUERPO_A),
        def("Loading", "app/b/loading.tsx", CUERPO_B),
        def("OgImage", "app/a/opengraph-image.tsx", CUERPO_A),
        def("OgImage", "app/b/opengraph-image.tsx", CUERPO_B),
    ]);
    assert!(
        grupos.is_empty(),
        "defaults de convención fuera, fue: {grupos:?}"
    );
}

/// Regla 4 (M-482; el grupo del PO en openship sigue fuera):
/// componentes locales no exportados con nombre PascalCase (`Field`,
/// `SectionCard`) no son homónimos que alguien pueda confundir al
/// importar.
#[test]
fn no_exportado_no_hominima() {
    let local = |name: &str, file: &str, skel: &str| HomonymEntry {
        exported: false,
        ..entry(name, file, 1, skel)
    };
    let grupos = analyze(&[
        local("Field", "src/a/forms.tsx", CUERPO_A),
        local("Field", "src/b/forms.tsx", CUERPO_B),
        local("SectionCard", "src/a/cards.tsx", CUERPO_A),
        local("SectionCard", "src/b/cards.tsx", CUERPO_B),
    ]);
    assert!(
        grupos.is_empty(),
        "locales no exportados fuera, fue: {grupos:?}"
    );
}

/// Retorno M-474 (grupos del PO en openship): métodos de distintos
/// SDKs (`getCredential`, `listBranches`) no son funciones de módulo.
#[test]
fn metodos_no_hominiman() {
    let metodo = |name: &str, file: &str, skel: &str| HomonymEntry {
        top_level: false,
        ..entry(name, file, 3, skel)
    };
    let grupos = analyze(&[
        metodo("getCredential", "src/svc-a.ts", CUERPO_A),
        metodo("getCredential", "src/svc-b.ts", CUERPO_B),
        metodo("listBranches", "src/svc-a.ts", CUERPO_A),
        metodo("listBranches", "src/svc-b.ts", CUERPO_B),
    ]);
    assert!(grupos.is_empty(), "métodos fuera, fue: {grupos:?}");
}

/// Regla 2: archivos de convención (route por nombre) y nombres de
/// convención (`generateMetadata`, `action`, `default` literal) no
/// entran (`action` y `default` también son regla 5).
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

/// Regla 2: el mismo nombre fuera de la convención sí cuenta
/// (exportado o local, no default; `GET` en mayúsculas sobrevive la
/// regla 5).
#[test]
fn get_fuera_de_route_si_cuenta() {
    let grupos = analyze(&[
        entry("GET", "src/cliente.ts", 1, CUERPO_A),
        entry("GET", "src/otro.ts", 1, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "GET fuera de route.ts homonima, fue: {grupos:?}");
}

/// Regla 6: `function f(x){return e}` y `const f = (x) => e` con el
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

/// Regla 6 con cuerpo de 2 sentencias: la fusión sobrevive visible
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

/// Regla 1 (el filtro de verbos M-450 sigue muerto):
/// un idéntico de varias sentencias QUEDA, como una sola
/// variante no divergente (`load` murió por la regla 5, por eso
/// `loadCache`).
#[test]
fn identico_exportado_queda_no_divergente() {
    let cuerpo = "lexical_declaration(identifier)|return_statement(identifier)";
    let grupos = analyze(&[
        entry("loadCache", "src/a.ts", 1, cuerpo),
        entry("loadCache", "src/b.ts", 1, cuerpo),
    ]);
    assert_eq!(grupos.len(), 1, "exportado idéntico queda, fue: {grupos:?}");
    assert!(!grupos[0].divergent, "una variante no diverge, fue: {:?}", grupos[0]);
    assert_eq!(grupos[0].variants.len(), 1);
}

/// Regla 1: el divergente de nivel de módulo SÍ se conserva,
/// exportado o local.
#[test]
fn divergente_exportado_se_conserva() {
    let grupos = analyze(&[
        entry("saveRecord", "src/a.ts", 1, CUERPO_A),
        entry("saveRecord", "src/b.ts", 1, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "divergente y exportado queda, fue: {grupos:?}");
    assert!(grupos[0].divergent);
}

/// Regla 1 (M-482, caso thinkrail): las locales en minúscula
/// cuentan — `isRecord` como `function` no exportada en 3 archivos
/// diverge igual.
#[test]
fn isrecord_local_en_tres_archivos_diverge() {
    let local = |file: &str, skel: &str| HomonymEntry {
        exported: false,
        ..entry("isRecord", file, 10, skel)
    };
    let grupos = analyze(&[
        local("src/a.ts", CUERPO_A),
        local("src/b.ts", CUERPO_A),
        local("src/c.ts", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo local, fue: {grupos:?}");
    assert!(grupos[0].divergent, "dos cuerpos distintos, fue: {:?}", grupos[0]);
    assert_eq!(grupos[0].copies(), 3, "las tres copias cuentan");
}

/// Regla 4 (M-482): la copia local PascalCase se recorta y el grupo
/// sobrevive con las exportadas.
#[test]
fn field_local_se_recorta_y_exportado_sobrevive() {
    let grupos = analyze(&[
        entry("Field", "src/a/forms.tsx", 1, CUERPO_A),
        entry("Field", "src/b/forms.tsx", 1, CUERPO_B),
        HomonymEntry {
            exported: false,
            ..entry("Field", "src/c/forms.tsx", 1, CUERPO_A)
        },
    ]);
    assert_eq!(grupos.len(), 1, "sobrevive con a y b, fue: {grupos:?}");
    assert!(grupos[0].divergent);
    assert_eq!(grupos[0].copies(), 2, "la local no cuenta");
}

/// Regla 5 (M-482): nombres de una sola palabra en minúscula
/// (`list`, `create`, ...) no entran, exportados o no.
#[test]
fn verbo_de_una_palabra_no_hominima() {
    let grupos = analyze(&[
        entry("list", "src/a.ts", 1, CUERPO_A),
        entry("list", "src/b.ts", 1, CUERPO_B),
        entry("create", "src/a.ts", 1, CUERPO_A),
        entry("create", "src/b.ts", 1, CUERPO_B),
    ]);
    assert!(
        grupos.is_empty(),
        "verbos de una palabra fuera, fue: {grupos:?}"
    );
}

/// Regla 1 (M-482): una copia local en minúscula ya no saca al grupo
/// (el «solo exportadas» de M-474 murió aquí).
#[test]
fn copia_local_minuscula_si_cuenta() {
    let local = HomonymEntry {
        exported: false,
        ..entry("saveRecord", "src/b.ts", 1, CUERPO_B)
    };
    let grupos = analyze(&[
        entry("saveRecord", "src/a.ts", 1, CUERPO_A),
        local,
    ]);
    assert_eq!(grupos.len(), 1, "local y exportada homoniman, fue: {grupos:?}");
    assert!(grupos[0].divergent);
    assert_eq!(grupos[0].copies(), 2);
}

// Candados T-RUST-18Y (delegación entre capas, retorno 1): una
// variante alcanza a la otra a través del módulo (`svc.f()`), o el
// archivo importa ESE símbolo (`import { f }`); la autorreferencia
// pelada y el import de otro nombre no eximen. Cada caso afirma
// sobre el RESULTADO.

// Candado del pedido: controlador `f()` que alcanza al servicio
// `f()` por namespace → el grupo queda con dos variantes pero no
// divergente.
#[test]
fn controlador_que_llama_al_servicio_no_diverge() {
    let grupos = analyze(&[
        llama("deleteServer", "src/controller.ts", 10, CUERPO_A),
        entry("deleteServer", "src/service.ts", 4, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    let g = &grupos[0];
    assert_eq!(g.variants.len(), 2, "dos variantes, fue: {g:?}");
    assert_eq!(g.copies(), 2);
    assert!(
        !g.divergent,
        "delegación no diverge, fue: {g:?}"
    );
}

/// Candado del pedido: dos `isRecord` sin llamada entre sí →
/// divergente (nada referencia el nombre en ningún cuerpo).
#[test]
fn dos_isrecord_sin_llamada_siguen_divergentes() {
    let grupos = analyze(&[
        entry("isRecord", "src/a.ts", 10, CUERPO_A),
        entry("isRecord", "src/b.ts", 10, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(grupos[0].divergent, "sin llamada diverge, fue: {:?}", grupos[0]);
    assert_eq!(grupos[0].variants.len(), 2);
}

/// El archivo de una copia importa ESE símbolo (`import { f }`
/// deja el nombre fuera de toda función): delegación aunque el
/// cuerpo no alcance al módulo.
#[test]
fn archivo_que_importa_ese_simbolo_no_diverge() {
    let grupos = analyze(&[
        importa("updateResources", "src/api.ts", 8, CUERPO_A),
        entry("updateResources", "src/server.ts", 3, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        !grupos[0].divergent,
        "importar ese símbolo no diverge, fue: {:?}",
        grupos[0]
    );
}

/// La llamada debe alcanzar a la OTRA variante: una copia
/// recursiva cuya única compañía fuera de su archivo comparte su
/// mismo cuerpo no es una capa delegando en otra.
#[test]
fn llamada_solo_a_la_misma_variante_no_delega() {
    let grupos = analyze(&[
        llama("checkDns", "src/a.ts", 10, CUERPO_A),
        entry("checkDns", "src/b.ts", 10, CUERPO_A),
        entry("checkDns", "src/a.ts", 40, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "sin variante distinta fuera no delega, fue: {:?}",
        grupos[0]
    );
}

/// Delegar no resucita lo trivial: dos copias idénticas de una
/// sentencia donde una llama a la otra siguen sin aparecer.
#[test]
fn delegacion_trivial_identica_no_reaparece() {
    let grupos = analyze(&[
        llama("tinyCache", "src/a.ts", 1, "Return"),
        entry("tinyCache", "src/b.ts", 1, "Return"),
    ]);
    assert!(
        grupos.is_empty(),
        "trivial idéntico fuera aunque delegue, fue: {grupos:?}"
    );
}

/// Candado del retorno 1 (caso thinkrail del PO): la
/// autorreferencia pelada no es arista a otra variante — un
/// `isRecord` recursivo (`every(isRecord)`) con otra variante
/// limpia en otro archivo SIGUE divergente.
#[test]
fn autorreferencia_pelada_sin_importar_sigue_divergente() {
    let grupos = analyze(&[
        pelada("isRecord", "src/a.ts", 10, CUERPO_A),
        entry("isRecord", "src/b.ts", 10, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert_eq!(grupos[0].variants.len(), 2, "dos variantes, fue: {:?}", grupos[0]);
    assert!(
        grupos[0].divergent,
        "recursión sin importar diverge, fue: {:?}",
        grupos[0]
    );
}

/// La llamada pelada SÍ delega cuando el archivo importa ese
/// símbolo (`import { f }` + `f()` pelado en el cuerpo): la
/// evidencia de importación dice que el nombre mira afuera.
#[test]
fn llamada_pelada_con_import_del_simbolo_no_diverge() {
    let con_import = HomonymEntry {
        calls: vec!["updateResources".to_owned()],
        file_refs: vec!["updateResources".to_owned()],
        ..entry("updateResources", "src/api.ts", 8, CUERPO_A)
    };
    let grupos = analyze(&[
        con_import,
        entry("updateResources", "src/server.ts", 3, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        !grupos[0].divergent,
        "pelada con import no diverge, fue: {:?}",
        grupos[0]
    );
}

/// Candado del retorno 1 (pedido literal del PO): `a.ts` con
/// `function isRecord` local que importa `{ otraCosa }` de `b.ts`,
/// y `b.ts` exporta `isRecord` con otro cuerpo → DIVERGENTE.
/// Importar el módulo por otro nombre no exime.
#[test]
fn importar_otro_simbolo_del_modulo_sigue_divergente() {
    let local_con_otro_import = HomonymEntry {
        exported: false,
        file_refs: vec!["otraCosa".to_owned()],
        ..entry("isRecord", "src/a.ts", 10, CUERPO_A)
    };
    let grupos = analyze(&[
        local_con_otro_import,
        entry("isRecord", "src/b.ts", 10, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "import por otro nombre diverge, fue: {:?}",
        grupos[0]
    );
}

/// La exención es por par, no por grupo entero (retorno 1): un par
/// delegado no silencia al resto — con un tercer cuerpo limpio sin
/// aristas, el grupo SIGUE divergente.
#[test]
fn tercer_cuerpo_limpio_diverge_aunque_un_par_delegue() {
    let grupos = analyze(&[
        importa("formatBytes", "src/a.ts", 8, CUERPO_A),
        entry("formatBytes", "src/b.ts", 8, CUERPO_B),
        entry("formatBytes", "src/c.ts", 8, "Call|Return|Throw"),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert_eq!(grupos[0].variants.len(), 3, "tres variantes, fue: {:?}", grupos[0]);
    assert!(
        grupos[0].divergent,
        "par limpio sin arista diverge, fue: {:?}",
        grupos[0]
    );
}

/// Una copia que delega por ruta completa Rust (T-RUST-19T):
/// su cuerpo llama al nombre compartido con calificador
/// (`crate::m::f`, `super::f`, `Tipo::f`).
fn llama_ruta(name: &str, file: &str, line: u32, skeleton: &str) -> HomonymEntry {
    HomonymEntry {
        calls: vec![name.to_owned()],
        qualified_calls: vec![name.to_owned()],
        ..entry(name, file, line, skeleton)
    }
}

// Candados T-RUST-19T (delegación por ruta completa Rust): cada
// caso afirma sobre el RESULTADO (divergencia), no sobre «corrió
// sin romper».

// Candado del pedido (caso agent-relay M-566): un método que solo
// hace `crate::efectos_motor::sesion_viva(&self.inbox, datos)` no
// diverge frente a la otra variante en otro archivo.
#[test]
fn delegacion_por_crate_no_diverge() {
    let grupos = analyze(&[
        llama_ruta("sesion_viva", "crates/relay-engine/src/motor_real.rs", 394, CUERPO_A),
        entry("sesion_viva", "crates/relay-engine/src/efectos_motor.rs", 12, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    let g = &grupos[0];
    assert_eq!(g.variants.len(), 2, "dos variantes, fue: {g:?}");
    assert!(
        !g.divergent,
        "delegación por crate:: no diverge, fue: {g:?}"
    );
}

/// Delegación por `super::f` ⇒ no divergente.
#[test]
fn delegacion_por_super_no_diverge() {
    let grupos = analyze(&[
        llama_ruta("registrarCita", "src/svc/real.rs", 30, CUERPO_A),
        entry("registrarCita", "src/svc.rs", 8, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        !grupos[0].divergent,
        "delegación por super:: no diverge, fue: {:?}",
        grupos[0]
    );
}

/// Delegación por `Tipo::metodo` ⇒ no divergente.
#[test]
fn delegacion_por_tipo_no_diverge() {
    let grupos = analyze(&[
        llama_ruta("nuevaCita", "src/motor.rs", 50, CUERPO_A),
        entry("nuevaCita", "src/efectos.rs", 5, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        !grupos[0].divergent,
        "delegación por Tipo:: no diverge, fue: {:?}",
        grupos[0]
    );
}

/// La exención por ruta también es por par: una llamada calificada
/// cuya única compañía fuera de su archivo comparte su mismo cuerpo
/// no es una capa delegando en otra — el grupo sigue divergente.
#[test]
fn llamada_ruta_solo_a_la_misma_variante_no_delega() {
    let grupos = analyze(&[
        llama_ruta("checkDns", "src/a.rs", 10, CUERPO_A),
        entry("checkDns", "src/b.rs", 10, CUERPO_A),
        entry("checkDns", "src/a.rs", 40, CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "sin variante distinta fuera no delega, fue: {:?}",
        grupos[0]
    );
}

// Candados T-RUST-19P (adaptadores de una tercera función común):
// cada caso afirma sobre el RESULTADO (divergencia y `adapter_of`),
// no sobre «corrió sin romper».

/// Tres copias cortas que llaman a `validate` con distinto pegamento
/// de framework ⇒ no divergen y se etiquetan como adaptadores. El
/// pegamento vive en aristas miembro (como `res.status`/`reply.code`);
/// la llamada compartida va pelada e importada desde un spec relativo
/// (`../shared`: definición propia del repo — un spec bare como
/// `@modelcontextprotocol/server` nombra un paquete y nunca adapta).
fn adaptador(file: &str, esqueleto: &str) -> HomonymEntry {
    HomonymEntry {
        calls: vec!["validate".to_owned()],
        file_refs: vec!["validate".to_owned()],
        file_defs: vec!["originValidation".to_owned()],
        subtree_calls: vec!["validate".to_owned(), "next".to_owned()],
        subtree_member_calls: vec!["status".to_owned()],
        import_specs: [("validate".to_owned(), "../shared".to_owned())]
            .into_iter()
            .collect(),
        ..entry("originValidation", file, 1, esqueleto)
    }
}

const PEGAMENTO_A: &str = "call_expression(validate)|member_expression(res,status)|arguments(int)";
const PEGAMENTO_B: &str = "call_expression(validate)|member_expression(reply,code)|arguments(int,int)";
const PEGAMENTO_C: &str = "call_expression(validate)|member_expression(context,json)|arguments(int)";

#[test]
fn tres_adaptadores_de_validate_no_divergen_y_se_etiquetan() {
    let grupos = analyze(&[
        adaptador("packages/middleware/express/mw.ts", PEGAMENTO_A),
        adaptador("packages/middleware/fastify/mw.ts", PEGAMENTO_B),
        adaptador("packages/middleware/hono/mw.ts", PEGAMENTO_C),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    let g = &grupos[0];
    assert_eq!(g.variants.len(), 3, "tres pegamentos, fue: {g:?}");
    assert_eq!(g.copies(), 3);
    assert!(
        !g.divergent,
        "adaptadores de la misma función no divergen, fue: {g:?}"
    );
    assert_eq!(
        g.adapter_of,
        Some("validate".to_owned()),
        "el adaptado viaja en adapter_of, fue: {g:?}"
    );
}

/// Uno de los 3 agrega un `if` extra antes de llamar ⇒ el grupo
/// sigue divergente (la validación propia cambia la forma de
/// control).
#[test]
fn adaptador_con_if_extra_sigue_divergente() {
    let con_if = HomonymEntry {
        calls: vec!["validate".to_owned()],
        file_refs: vec!["validate".to_owned()],
        file_defs: vec!["originValidation".to_owned()],
        subtree_calls: vec!["validate".to_owned(), "next".to_owned()],
        subtree_member_calls: vec!["status".to_owned()],
        import_specs: [("validate".to_owned(), "../shared".to_owned())]
            .into_iter()
            .collect(),
        ..entry(
            "originValidation",
            "packages/middleware/hono/mw.ts",
            1,
            "call_expression(validate)|member_expression(context,json)|arguments(int)|If",
        )
    };
    let grupos = analyze(&[
        adaptador("packages/middleware/express/mw.ts", PEGAMENTO_A),
        adaptador("packages/middleware/fastify/mw.ts", PEGAMENTO_B),
        con_if,
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "el if propio diverge, fue: {:?}",
        grupos[0]
    );
    assert_eq!(
        grupos[0].adapter_of, None,
        "sin etiqueta de adaptador, fue: {:?}",
        grupos[0]
    );
}

/// Una variante que además llama a otra función del proyecto
/// (importada) ⇒ el grupo sigue divergente.
#[test]
fn adaptador_que_llama_a_otro_import_sigue_divergente() {
    let con_otro = HomonymEntry {
        calls: vec!["validate".to_owned(), "otraCosa".to_owned()],
        file_refs: vec!["validate".to_owned(), "otraCosa".to_owned()],
        file_defs: vec!["originValidation".to_owned()],
        subtree_calls: vec![
            "validate".to_owned(),
            "next".to_owned(),
            "otraCosa".to_owned(),
        ],
        subtree_member_calls: vec!["status".to_owned()],
        import_specs: [
            ("validate".to_owned(), "../shared".to_owned()),
            ("otraCosa".to_owned(), "./otra".to_owned()),
        ]
        .into_iter()
        .collect(),
        ..entry("originValidation", "packages/middleware/hono/mw.ts", 1, PEGAMENTO_C)
    };
    let grupos = analyze(&[
        adaptador("packages/middleware/express/mw.ts", PEGAMENTO_A),
        adaptador("packages/middleware/fastify/mw.ts", PEGAMENTO_B),
        con_otro,
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "otra llamada de proyecto diverge, fue: {:?}",
        grupos[0]
    );
    assert_eq!(grupos[0].adapter_of, None);
}

/// Una variante que además llama a un ayudante del mismo archivo ⇒
/// el grupo sigue divergente (el ayudante es proyecto aunque no se
/// importe).
#[test]
fn adaptador_que_llama_a_ayudante_del_archivo_sigue_divergente() {
    let con_ayudante = HomonymEntry {
        calls: vec!["validate".to_owned(), "checkOrigin".to_owned()],
        file_refs: vec!["validate".to_owned()],
        file_defs: vec!["originValidation".to_owned(), "checkOrigin".to_owned()],
        subtree_calls: vec![
            "validate".to_owned(),
            "next".to_owned(),
            "checkOrigin".to_owned(),
        ],
        subtree_member_calls: vec!["status".to_owned()],
        import_specs: [("validate".to_owned(), "../shared".to_owned())]
            .into_iter()
            .collect(),
        ..entry("originValidation", "packages/middleware/hono/mw.ts", 1, PEGAMENTO_C)
    };
    let grupos = analyze(&[
        adaptador("packages/middleware/express/mw.ts", PEGAMENTO_A),
        adaptador("packages/middleware/fastify/mw.ts", PEGAMENTO_B),
        con_ayudante,
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "el ayudante del archivo diverge, fue: {:?}",
        grupos[0]
    );
    assert_eq!(grupos[0].adapter_of, None);
}

/// Copias largas que comparten llamada ⇒ siguen divergentes (la
/// regla 8 es para pegamento corto).
#[test]
fn adaptadores_largos_siguen_divergentes() {
    let largo_a: String = (0..26).map(|i| format!("Llamada{i}")).collect::<Vec<_>>().join("|");
    let largo_b: String = (0..26).map(|i| format!("Otra{i}")).collect::<Vec<_>>().join("|");
    let grupos = analyze(&[
        adaptador("packages/middleware/express/mw.ts", &largo_a),
        adaptador("packages/middleware/fastify/mw.ts", &largo_b),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "26 sentencias no es pegamento, fue: {:?}",
        grupos[0]
    );
    assert_eq!(grupos[0].adapter_of, None);
}

/// Nativa compartida no adapta (retorno 1, candado 1): dos copias que
/// usan `Math.floor` (arista miembro sobre un global: no liga a nada
/// propio) con guardas distintas ⇒ divergen.
#[test]
fn nativa_compartida_con_guardas_distintas_sigue_divergente() {
    let a = HomonymEntry {
        file_refs: Vec::new(),
        file_defs: vec!["redondeaPrecio".to_owned()],
        subtree_calls: vec!["devuelve".to_owned()],
        subtree_member_calls: vec!["floor".to_owned(), "status".to_owned()],
        import_specs: std::collections::BTreeMap::new(),
        ..entry(
            "redondeaPrecio",
            "app/a.ts",
            1,
            "call_expression(member_expression(Math,floor))|if_statement(prefix_expression(!,identifier),block)|member_expression(res,status)",
        )
    };
    let b = HomonymEntry {
        file_refs: Vec::new(),
        file_defs: vec!["redondeaPrecio".to_owned()],
        subtree_calls: vec!["devuelve".to_owned()],
        subtree_member_calls: vec!["floor".to_owned(), "status".to_owned()],
        import_specs: std::collections::BTreeMap::new(),
        ..entry(
            "redondeaPrecio",
            "app/b.ts",
            1,
            "call_expression(member_expression(Math,floor))|if_statement(logical_expression(or,binary_expression),block)|member_expression(res,status)",
        )
    };
    let grupos = analyze(&[a, b]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "la nativa con guardas distintas diverge, fue: {:?}",
        grupos[0]
    );
    assert_eq!(grupos[0].adapter_of, None);
}

/// Ni con las mismas guardas la nativa adapta (retorno 1, candado 1):
/// mismo `if`, distinto pegamento miembro, `Math.floor` en común ⇒
/// divergen igual porque el global no es definición del repo.
#[test]
fn nativa_compartida_con_mismas_guardas_sigue_divergente() {
    let esqueleto =
        "call_expression(member_expression(Math,floor))|if_statement(prefix_expression(!,identifier),block)";
    let a = HomonymEntry {
        file_refs: Vec::new(),
        file_defs: vec!["redondeaPrecio".to_owned()],
        subtree_calls: vec!["devuelve".to_owned()],
        subtree_member_calls: vec!["floor".to_owned(), "status".to_owned()],
        import_specs: std::collections::BTreeMap::new(),
        ..entry(
            "redondeaPrecio",
            "app/a.ts",
            1,
            &format!("{esqueleto}|member_expression(res,status)"),
        )
    };
    let b = HomonymEntry {
        file_refs: Vec::new(),
        file_defs: vec!["redondeaPrecio".to_owned()],
        subtree_calls: vec!["devuelve".to_owned()],
        subtree_member_calls: vec!["floor".to_owned(), "code".to_owned()],
        import_specs: std::collections::BTreeMap::new(),
        ..entry(
            "redondeaPrecio",
            "app/b.ts",
            1,
            &format!("{esqueleto}|member_expression(reply,code)"),
        )
    };
    let grupos = analyze(&[a, b]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "la nativa nunca posa como adaptada, fue: {:?}",
        grupos[0]
    );
    assert_eq!(grupos[0].adapter_of, None);
}

/// Llamadas de plataforma no adaptan (retorno 1, candado 2): dos
/// `copyDirRecursive` que comparten `statSync`/`join` de `node:*`
/// (specs bare: runtime, no repo) con cuerpos distintos tras el
/// `statSync` ⇒ divergen.
#[test]
fn plataforma_compartida_con_cuerpos_distintos_sigue_divergente() {
    let comun = |file: &str, esqueleto: &str| HomonymEntry {
        file_refs: vec!["statSync".to_owned(), "join".to_owned()],
        file_defs: vec!["copyDirRecursive".to_owned()],
        subtree_calls: vec![
            "statSync".to_owned(),
            "join".to_owned(),
            "readdir".to_owned(),
        ],
        subtree_member_calls: vec!["stat".to_owned()],
        import_specs: [
            ("statSync".to_owned(), "node:fs".to_owned()),
            ("join".to_owned(), "node:path".to_owned()),
        ]
        .into_iter()
        .collect(),
        ..entry("copyDirRecursive", file, 1, esqueleto)
    };
    let grupos = analyze(&[
        comun(
            "packages/cli/src/heal.ts",
            "call_expression(statSync)|call_expression(join)|member_expression(fs,readdir)",
        ),
        comun(
            "packages/db/scripts/heal.ts",
            "call_expression(statSync)|call_expression(join)|member_expression(fs,mkdir)",
        ),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "la plataforma con cuerpos distintos diverge, fue: {:?}",
        grupos[0]
    );
    assert_eq!(grupos[0].adapter_of, None);
}

/// Misma llamada propia con guardas distintas no adapta (retorno 1):
/// `if (!seconds)` frente a `if (seconds === null || …)` — la
/// consecuencia (`null` vs `0s`) se emite distinta porque la guarda
/// ya es otra lógica. Caso `formatBuildTime` de openship.
#[test]
fn llamada_propia_con_guardas_distintas_sigue_divergente() {
    let comun = |file: &str, esqueleto: &str| HomonymEntry {
        file_refs: vec!["valida".to_owned()],
        file_defs: vec!["formateaTiempo".to_owned()],
        subtree_calls: vec!["valida".to_owned()],
        subtree_member_calls: Vec::new(),
        import_specs: [("valida".to_owned(), "../shared".to_owned())]
            .into_iter()
            .collect(),
        ..entry("formateaTiempo", file, 1, esqueleto)
    };
    let grupos = analyze(&[
        comun(
            "app/a.ts",
            "call_expression(valida)|if_statement(prefix_expression(!,identifier),block)|return_statement(null)",
        ),
        comun(
            "app/b.ts",
            "call_expression(valida)|if_statement(logical_expression(or,binary_expression),block)|return_statement(string)",
        ),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "la guarda propia diverge aunque X sea del repo, fue: {:?}",
        grupos[0]
    );
    assert_eq!(grupos[0].adapter_of, None);
}

// Candados T-RUST-19AH (P-19): qué pares se comparan. Cada caso afirma
// sobre el RESULTADO (grupos, divergencia, `platform`), no sobre
// «corrió sin romper».

// (a) dos `impl` de tipos distintos con `fn mismo_nombre` distinta
// ⇒ no divergen: ni siquiera forman grupo.
#[test]
fn metodos_de_tipos_distintos_no_forman_grupo() {
    let metodo = |owner: &str, file: &str, skel: &str| HomonymEntry {
        owner: owner.to_owned(),
        ..entry("next_is", file, 1, skel)
    };
    let grupos = analyze(&[
        metodo("Lexer", "src/lexer.rs", CUERPO_A),
        metodo("Parser", "src/parser.rs", CUERPO_B),
    ]);
    assert!(
        grupos.is_empty(),
        "dueños distintos no se comparan, fue: {grupos:?}"
    );
}

// (a) el mismo dueño en dos archivos sí se compara (copias de clase):
// cuerpos distintos ⇒ divergente.
#[test]
fn metodos_del_mismo_dueno_divergen() {
    let metodo = |file: &str, skel: &str| HomonymEntry {
        owner: "Lexer".to_owned(),
        ..entry("next_is", file, 1, skel)
    };
    let grupos = analyze(&[
        metodo("src/a/lexer.rs", CUERPO_A),
        metodo("src/b/lexer.rs", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "mismo dueño homonima, fue: {grupos:?}");
    assert!(grupos[0].divergent, "cuerpos distintos divergen");
    assert_eq!(grupos[0].platform, None);
}

// Libre contra método con el mismo nombre: no se comparan.
#[test]
fn libre_y_metodo_no_se_comparan() {
    let grupos = analyze(&[
        entry("next_is", "src/lib.rs", 1, CUERPO_A),
        HomonymEntry {
            owner: "Lexer".to_owned(),
            ..entry("next_is", "src/lexer.rs", 1, CUERPO_B)
        },
    ]);
    assert!(
        grupos.is_empty(),
        "libre y método no forman grupo, fue: {grupos:?}"
    );
}

// (b) `impl FromStr for A` y `impl FromStr for B` no forman grupo por
// nombre, ni siquiera con el mismo dueño.
#[test]
fn metodos_de_impl_trait_no_forman_grupo() {
    let rasgo = |file: &str, skel: &str| HomonymEntry {
        trait_impl: true,
        ..entry("from_str", file, 1, skel)
    };
    let grupos = analyze(&[rasgo("src/a.rs", CUERPO_A), rasgo("src/b.rs", CUERPO_B)]);
    assert!(
        grupos.is_empty(),
        "impl Trait nunca agrupa por nombre, fue: {grupos:?}"
    );
    let mismo_dueno = |file: &str, skel: &str| HomonymEntry {
        owner: "A".to_owned(),
        trait_impl: true,
        ..entry("from_str", file, 1, skel)
    };
    let grupos = analyze(&[
        mismo_dueno("src/a.rs", CUERPO_A),
        mismo_dueno("src/b.rs", CUERPO_B),
    ]);
    assert!(
        grupos.is_empty(),
        "impl Trait ni con el mismo dueño, fue: {grupos:?}"
    );
}

// (c) `#[cfg(unix)] fn f` y `#[cfg(windows)] fn f` distintas ⇒ no
// divergentes: salen como `por plataforma`.
#[test]
fn variantes_cfg_unix_windows_salen_por_plataforma() {
    let cond = |file: &str, cfg: &str, skel: &str| HomonymEntry {
        cfgs: vec![cfg.to_owned()],
        ..entry("f_cfg", file, 1, skel)
    };
    let grupos = analyze(&[
        cond("src/a.rs", "unix", CUERPO_A),
        cond("src/b.rs", "windows", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        !grupos[0].divergent,
        "plataformas excluyentes no divergen, fue: {grupos:?}"
    );
    assert_eq!(
        grupos[0].platform,
        Some("unix/windows".to_owned()),
        "la condición viaja en platform, fue: {grupos:?}"
    );
}

// (c) general: `target_os` con valores distintos también excluye.
#[test]
fn variantes_cfg_target_os_distinto_salen_por_plataforma() {
    let cond = |file: &str, cfg: &str, skel: &str| HomonymEntry {
        cfgs: vec![cfg.to_owned()],
        ..entry("g_cfg", file, 1, skel)
    };
    let grupos = analyze(&[
        cond("src/a.rs", "target_os = \"linux\"", CUERPO_A),
        cond("src/b.rs", "target_os = \"windows\"", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(!grupos[0].divergent, "fue: {grupos:?}");
    assert_eq!(
        grupos[0].platform,
        Some("os:linux/os:windows".to_owned()),
        "fue: {grupos:?}"
    );
}

// `not(windows)` frente a `windows`: excluyentes por polaridad.
#[test]
fn cfg_negado_frente_a_directo_sale_por_plataforma() {
    let cond = |file: &str, cfg: &str, skel: &str| HomonymEntry {
        cfgs: vec![cfg.to_owned()],
        ..entry("h_cfg", file, 1, skel)
    };
    let grupos = analyze(&[
        cond("src/a.rs", "not(windows)", CUERPO_A),
        cond("src/b.rs", "windows", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(!grupos[0].divergent, "fue: {grupos:?}");
    assert!(grupos[0].platform.is_some(), "fue: {grupos:?}");
}

// `any(unix, windows)` solapa con `windows`: no excluye ⇒ divergente.
#[test]
fn cfg_any_que_solapa_sigue_divergente() {
    let cond = |file: &str, cfg: &str, skel: &str| HomonymEntry {
        cfgs: vec![cfg.to_owned()],
        ..entry("i_cfg", file, 1, skel)
    };
    let grupos = analyze(&[
        cond("src/a.rs", "any(unix, windows)", CUERPO_A),
        cond("src/b.rs", "windows", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        grupos[0].divergent,
        "el solape no excluye, fue: {grupos:?}"
    );
    assert_eq!(grupos[0].platform, None);
}

// Una copia sin condición junto a una con `cfg(unix)`: la libre solapa
// ⇒ sigue divergente.
#[test]
fn copia_sin_cfg_junto_a_cfg_sigue_divergente() {
    let grupos = analyze(&[
        entry("j_cfg", "src/a.rs", 1, CUERPO_A),
        HomonymEntry {
            cfgs: vec!["unix".to_owned()],
            ..entry("j_cfg", "src/b.rs", 1, CUERPO_B)
        },
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(grupos[0].divergent, "la libre solapa, fue: {grupos:?}");
    assert_eq!(grupos[0].platform, None);
}

// `feature = "x"` no es dimensión de plataforma: no excluye.
#[test]
fn cfg_feature_no_excluye_y_sigue_divergente() {
    let cond = |file: &str, cfg: &str, skel: &str| HomonymEntry {
        cfgs: vec![cfg.to_owned()],
        ..entry("k_cfg", file, 1, skel)
    };
    let grupos = analyze(&[
        cond("src/a.rs", "feature = \"a\"", CUERPO_A),
        cond("src/b.rs", "feature = \"b\"", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(grupos[0].divergent, "features conviven, fue: {grupos:?}");
    assert_eq!(grupos[0].platform, None);
}

// (d) dos funciones libres con guardas distintas SIGUEN divergentes:
// las guardas ordinarias no son condición de plataforma.
#[test]
fn libres_con_guardas_distintas_siguen_divergentes() {
    let grupos = analyze(&[
        entry(
            "formateaTiempo",
            "app/a.rs",
            1,
            "Call|If|Return|Assign",
        ),
        entry(
            "formateaTiempo",
            "app/b.rs",
            1,
            "Call|While|Return|Assign",
        ),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(grupos[0].divergent, "guardas distintas divergen, fue: {grupos:?}");
    assert_eq!(grupos[0].platform, None, "sin condición no hay plataforma");
}

// Ramas de `sys.platform`: copias condicionadas con cuerpos
// distintos ⇒ `por plataforma`, no divergentes.
#[test]
fn ramas_sys_platform_salen_por_plataforma() {
    let rama = |file: &str, skel: &str| HomonymEntry {
        calls: vec!["sys".to_owned()],
        member_calls: vec!["platform".to_owned()],
        ..entry("f_impl", file, 1, skel)
    };
    let grupos = analyze(&[
        rama("pkg/a.py", "Module([If, Return])"),
        rama("pkg/b.py", "Module([While, Return])"),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(!grupos[0].divergent, "fue: {grupos:?}");
    assert_eq!(
        grupos[0].platform,
        Some("sys.platform".to_owned()),
        "fue: {grupos:?}"
    );
}

// Sin la señal de plataforma el mismo par diverge.
#[test]
fn sin_senal_de_plataforma_el_par_diverge() {
    let grupos = analyze(&[
        entry("f_impl", "pkg/a.py", 1, "Module([If, Return])"),
        entry("f_impl", "pkg/b.py", 1, "Module([While, Return])"),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(grupos[0].divergent, "fue: {grupos:?}");
    assert_eq!(grupos[0].platform, None);
}

// Esquemas mezclados (cfg contra sys.platform) no prueban exclusión.
#[test]
fn plataforma_mixta_rust_python_sigue_divergente() {
    let grupos = analyze(&[
        HomonymEntry {
            cfgs: vec!["unix".to_owned()],
            ..entry("m_mx", "src/a.rs", 1, CUERPO_A)
        },
        HomonymEntry {
            calls: vec!["sys".to_owned()],
            member_calls: vec!["platform".to_owned()],
            ..entry("m_mx", "pkg/b.py", 1, "Module([While, Return])")
        },
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(grupos[0].divergent, "fue: {grupos:?}");
    assert_eq!(grupos[0].platform, None);
}

// Candados T-RUST-19AI: cuánto difieren las variantes. Cada caso afirma
// sobre el RESULTADO (similitud, par más cercano, diferencias, orden),
// no sobre «corrió sin romper». Sintéticos: esqueletos de juguete con
// la forma justa para fijar la medida, sin nombres de repo ni de
// paquete (la medida no los mira).

/// (a) dos funciones libres iguales salvo una condición (`x_gt_0`
/// frente a `x_ge_0`) ⇒ similitud alta, y la diferencia nombra esa
/// condición con su línea.
const COND_A: &str = "expression_statement(call_expression(valida,arguments(x)))|if_statement(x_gt_0,block)|expression_statement(return_statement(x))";
const COND_B: &str = "expression_statement(call_expression(valida,arguments(x)))|if_statement(x_ge_0,block)|expression_statement(return_statement(x))";

#[test]
fn condicion_distinta_da_similitud_alta_y_nombra_la_condicion() {
    let grupos = analyze(&[
        entry("validaCond", "src/cond_a.rs", 3, COND_A),
        entry("validaCond", "src/cond_b.rs", 9, COND_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    let g = &grupos[0];
    assert!(g.divergent, "cuerpos distintos divergen, fue: {g:?}");
    let c = g.closest.as_ref().expect("divergente trae par, fue: {g:?}");
    assert!(
        c.similarity >= HIGH_SIMILARITY,
        "una condición difiere ⇒ alta, fue: {c:?}"
    );
    assert!(c.similarity <= 1.0, "cota superior, fue: {c:?}");
    assert_eq!(c.a, "src/cond_a.rs:3");
    assert_eq!(c.b, "src/cond_b.rs:9");
    assert!(
        c.diffs.iter().any(|d| d.contains("x_gt_0") && d.contains("src/cond_a.rs:3")),
        "nombra la condición con su línea, fue: {:?}",
        c.diffs
    );
    assert!(
        c.diffs.iter().any(|d| d.contains("x_ge_0") && d.contains("src/cond_b.rs:9")),
        "nombra la otra condición con su línea, fue: {:?}",
        c.diffs
    );
    assert!(c.diffs.len() <= 5, "a lo más 5, fue: {:?}", c.diffs);
}

/// (b) dos funciones libres del mismo nombre con cuerpos sin relación
/// ⇒ similitud baja.
const LIBRE_A: &str = "bucle(gira)|suma(total,acumulado)|cierra(mango)";
const LIBRE_B: &str = "abre(archivo,lectura)|lee(linea,registro)|guarda(salida)";

#[test]
fn cuerpos_sin_relacion_dan_similitud_baja() {
    let grupos = analyze(&[
        entry("mezclaLibre", "src/libre_a.rs", 1, LIBRE_A),
        entry("mezclaLibre", "src/libre_b.rs", 1, LIBRE_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    let g = &grupos[0];
    assert!(g.divergent, "fue: {g:?}");
    let c = g.closest.as_ref().expect("divergente trae par, fue: {g:?}");
    assert!(
        c.similarity < 0.5,
        "sin relación ⇒ baja, fue: {c:?}"
    );
}

/// (c) grupo de tres, dos casi iguales y una distinta ⇒ el par más
/// cercano son las dos casi iguales, y el grupo queda arriba (sobre
/// los de (a) y (b) juntos en un mismo análisis).
const TRIO_A: &str = "expression_statement(call_expression(valida,arguments(x)))|if_statement(x_gt_0,block)|expression_statement(return_statement(x))|expression_statement(cierra(mango))|expression_statement(suma(total))";
const TRIO_B: &str = "expression_statement(call_expression(valida,arguments(x)))|if_statement(x_ge_0,block)|expression_statement(return_statement(x))|expression_statement(cierra(mango))|expression_statement(suma(total))";

#[test]
fn trio_casi_igual_elige_el_par_cercano_y_queda_arriba() {
    let grupos = analyze(&[
        entry("validaCond", "src/cond_a.rs", 3, COND_A),
        entry("validaCond", "src/cond_b.rs", 9, COND_B),
        entry("mezclaLibre", "src/libre_a.rs", 1, LIBRE_A),
        entry("mezclaLibre", "src/libre_b.rs", 1, LIBRE_B),
        entry("mezclaTrio", "src/trio_a.rs", 2, TRIO_A),
        entry("mezclaTrio", "src/trio_b.rs", 4, TRIO_B),
        entry("mezclaTrio", "src/trio_c.rs", 6, LIBRE_B),
    ]);
    assert_eq!(grupos.len(), 3, "tres grupos, fue: {grupos:?}");
    assert_eq!(grupos[0].name, "mezclaTrio", "el trío queda arriba, fue: {grupos:?}");
    assert_eq!(grupos[1].name, "validaCond", "la condición va segunda, fue: {grupos:?}");
    assert_eq!(grupos[2].name, "mezclaLibre", "lo sin relación va último, fue: {grupos:?}");
    let c = grupos[0].closest.as_ref().expect("divergente trae par");
    assert_eq!(c.a, "src/trio_a.rs:2", "el par cercano, fue: {c:?}");
    assert_eq!(c.b, "src/trio_b.rs:4", "el par cercano, fue: {c:?}");
    assert!(
        c.similarity > grupos[1].closest.as_ref().expect("par").similarity,
        "el trío supera a la condición, fue: {c:?}"
    );
}

/// (d) dos corridas dan la misma salida byte a byte.
#[test]
fn dos_corridas_dan_la_misma_salida_byte_a_byte() {
    let entradas = vec![
        entry("validaCond", "src/cond_a.rs", 3, COND_A),
        entry("validaCond", "src/cond_b.rs", 9, COND_B),
        entry("mezclaLibre", "src/libre_a.rs", 1, LIBRE_A),
        entry("mezclaLibre", "src/libre_b.rs", 1, LIBRE_B),
        entry("mezclaTrio", "src/trio_a.rs", 2, TRIO_A),
        entry("mezclaTrio", "src/trio_b.rs", 4, TRIO_B),
        entry("mezclaTrio", "src/trio_c.rs", 6, LIBRE_B),
    ];
    let una = serde_json::to_string(&analyze(&entradas)).expect("serializa");
    let otra = serde_json::to_string(&analyze(&entradas)).expect("serializa");
    assert_eq!(una, otra, "determinista byte a byte");
    let metodo = |owner: &str, file: &str, line: u32, skel: &str| HomonymEntry {
        owner: owner.to_owned(),
        ..entry("cargaDatos", file, line, skel)
    };
    let metodos = vec![
        metodo(
            "TipoA",
            "src/m_a.rs",
            3,
            "expression_statement(call_expression(carga,arguments(ruta)))|if_statement(hay_datos,block)|expression_statement(return_statement(datos))|expression_statement(cierra(mango))",
        ),
        metodo(
            "TipoB",
            "src/m_b.rs",
            9,
            "expression_statement(call_expression(carga,arguments(ruta)))|if_statement(hay_datos,block)|expression_statement(return_statement(datos))|expression_statement(cierra(mango))|unless_statement(falta_permiso,block)",
        ),
    ];
    let c1 = serde_json::to_string(&cross_type_copies(&metodos)).expect("serializa");
    let c2 = serde_json::to_string(&cross_type_copies(&metodos)).expect("serializa");
    assert_eq!(c1, c2, "entre tipos también determinista");
}

/// (e) grupos no divergentes intactos: sin `closest`, y las claves
/// existentes (`divergent`, `variants`, `files`, `adapter_of`,
/// `platform`) como antes.
#[test]
fn no_divergentes_sin_closest_y_claves_intactas() {
    // Idéntico no trivial: dos copias del mismo cuerpo largo.
    let grupos = analyze(&[
        entry("validaCond", "src/cond_a.rs", 3, TRIO_A),
        entry("validaCond", "src/cond_b.rs", 9, TRIO_A),
    ]);
    assert_eq!(grupos.len(), 1, "fue: {grupos:?}");
    assert!(!grupos[0].divergent, "fue: {grupos:?}");
    assert!(grupos[0].closest.is_none(), "sin par, fue: {grupos:?}");
    let v = serde_json::to_value(&grupos[0]).expect("serializa");
    let o = v.as_object().expect("objeto");
    for k in ["name", "files", "variants", "divergent"] {
        assert!(o.contains_key(k), "clave {k} intacta, fue: {v}");
    }
    assert!(!o.contains_key("closest"), "opcional ausente, fue: {v}");
    // Por plataforma: divergencia apagada por 19AH, sin par 19AI.
    let cond = |file: &str, cfg: &str, skel: &str| HomonymEntry {
        cfgs: vec![cfg.to_owned()],
        ..entry("fundaPlata", file, 1, skel)
    };
    let grupos = analyze(&[
        cond("src/p_a.rs", "unix", TRIO_A),
        cond("src/p_b.rs", "windows", TRIO_B),
    ]);
    assert_eq!(grupos.len(), 1, "fue: {grupos:?}");
    assert!(!grupos[0].divergent, "fue: {grupos:?}");
    assert!(grupos[0].platform.is_some(), "fue: {grupos:?}");
    assert!(grupos[0].closest.is_none(), "fue: {grupos:?}");
    assert!(grupos[0].adapter_of.is_none(), "fue: {grupos:?}");
}

/// (f) dos métodos de tipos distintos casi idénticos salvo una rama
/// ⇒ `copias entre tipos`, con esa rama como diferencia. Nunca
/// vuelven a `divergent`.
#[test]
fn metodos_distintos_casi_identicos_son_copias_entre_tipos() {
    let metodo = |owner: &str, file: &str, line: u32, skel: &str| HomonymEntry {
        owner: owner.to_owned(),
        ..entry("cargaDatos", file, line, skel)
    };
    let a = "expression_statement(call_expression(carga,arguments(ruta)))|if_statement(hay_datos,block)|expression_statement(return_statement(datos))|expression_statement(cierra(mango))";
    let b = "expression_statement(call_expression(carga,arguments(ruta)))|if_statement(hay_datos,block)|expression_statement(return_statement(datos))|expression_statement(cierra(mango))|unless_statement(falta_permiso,block)";
    let entradas = vec![metodo("TipoA", "src/m_a.rs", 3, a), metodo("TipoB", "src/m_b.rs", 9, b)];
    let grupos = analyze(&entradas);
    assert!(
        grupos.is_empty(),
        "distintos dueños nunca divergen, fue: {grupos:?}"
    );
    let copias = cross_type_copies(&entradas);
    assert_eq!(copias.len(), 1, "una copia entre tipos, fue: {copias:?}");
    let c = &copias[0];
    assert_eq!(c.name, "cargaDatos");
    assert_eq!((c.owner_a.as_str(), c.owner_b.as_str()), ("TipoA", "TipoB"));
    assert!(
        c.similarity >= HIGH_SIMILARITY,
        "casi idénticas ⇒ alta, fue: {c:?}"
    );
    assert_eq!(c.a.loc(), "src/m_a.rs:3");
    assert_eq!(c.b.loc(), "src/m_b.rs:9");
    assert!(
        c.diffs.iter().any(|d| d.contains("falta_permiso") && d.contains("src/m_b.rs:9")),
        "la rama como diferencia, fue: {:?}",
        c.diffs
    );
}

/// (g) dos métodos de tipos distintos sin relación ⇒ no aparecen.
#[test]
fn metodos_distintos_sin_relacion_no_aparecen() {
    let metodo = |owner: &str, file: &str, skel: &str| HomonymEntry {
        owner: owner.to_owned(),
        ..entry("mezclaTipos", file, 1, skel)
    };
    let copias = cross_type_copies(&[
        metodo("TipoA", "src/g_a.rs", LIBRE_A),
        metodo("TipoB", "src/g_b.rs", LIBRE_B),
    ]);
    assert!(copias.is_empty(), "sin relación no hay copia, fue: {copias:?}");
}

/// (h) `impl FromStr` para A y para B con cuerpos parecidos ⇒ no
/// aparecen (rasgo fuera, aunque la forma coincida).
#[test]
fn impl_trait_parecidos_no_son_copias_entre_tipos() {
    let rasgo = |file: &str| HomonymEntry {
        trait_impl: true,
        owner: "A".to_owned(),
        ..entry("from_str", file, 1, TRIO_A)
    };
    let copias = cross_type_copies(&[rasgo("src/h_a.rs"), rasgo("src/h_b.rs")]);
    assert!(copias.is_empty(), "rasgo fuera, fue: {copias:?}");
}

// Candados T-RUST-19AN: homónimos de Go y plataforma con `not(...)`.
// Cada caso afirma sobre el RESULTADO, sin nombres de repos.

// (b2) Rust: `#[cfg(target_os = "macos")]` frente a
// `#[cfg(not(target_os = "macos"))]` con cuerpos distintos ⇒ no
// divergentes: salen como `por plataforma`.
#[test]
fn cfg_target_os_frente_a_su_negacion_sale_por_plataforma() {
    let cond = |file: &str, cfg: &str, skel: &str| HomonymEntry {
        cfgs: vec![cfg.to_owned()],
        ..entry("arrancaPlata", file, 1, skel)
    };
    let grupos = analyze(&[
        cond("src/a.rs", "target_os = \"macos\"", CUERPO_A),
        cond("src/b.rs", "not(target_os = \"macos\")", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(
        !grupos[0].divergent,
        "excluyentes no divergen, fue: {grupos:?}"
    );
    assert!(grupos[0].platform.is_some(), "fue: {grupos:?}");
}

// (a) Go: `f_linux.go` y `f_windows.go` con `func f` distintas ⇒ no
// divergente. La condición viaja en `cfgs` como `target_os` (el
// extractor la pone desde el sufijo); aquí se fija el resultado.
#[test]
fn go_sufijo_linux_windows_sale_por_plataforma() {
    let cond = |file: &str, cfg: &str, skel: &str| HomonymEntry {
        cfgs: vec![cfg.to_owned()],
        ..entry("formateaPlata", file, 1, skel)
    };
    let grupos = analyze(&[
        cond("pkg/f_linux.go", "target_os = \"linux\"", CUERPO_A),
        cond("pkg/f_windows.go", "target_os = \"windows\"", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(!grupos[0].divergent, "fue: {grupos:?}");
    assert!(grupos[0].platform.is_some(), "fue: {grupos:?}");
}

// (b) Go: `//go:build linux` frente a `//go:build windows` ⇒ no
// divergente (la condición viaja igual en `cfgs`).
#[test]
fn go_build_tags_excluyentes_salen_por_plataforma() {
    let cond = |file: &str, cfg: &str, skel: &str| HomonymEntry {
        cfgs: vec![cfg.to_owned()],
        ..entry("marcaPlata", file, 1, skel)
    };
    let grupos = analyze(&[
        cond("pkg/a.go", "target_os = \"linux\"", CUERPO_A),
        cond("pkg/b.go", "target_os = \"windows\"", CUERPO_B),
    ]);
    assert_eq!(grupos.len(), 1, "un grupo, fue: {grupos:?}");
    assert!(!grupos[0].divergent, "fue: {grupos:?}");
    assert!(grupos[0].platform.is_some(), "fue: {grupos:?}");
}

// Go: métodos de tipos distintos con el mismo nombre no forman
// grupo (regla 19AH aplicada a Go: el dueño sale del receptor).
#[test]
fn go_metodos_de_tipos_distintos_no_forman_grupo() {
    let metodo = |owner: &str, file: &str, skel: &str| HomonymEntry {
        owner: owner.to_owned(),
        ..entry("guardaDato", file, 1, skel)
    };
    let grupos = analyze(&[
        metodo("Almacen", "pkg/a.go", CUERPO_A),
        metodo("Caja", "pkg/b.go", CUERPO_B),
    ]);
    assert!(
        grupos.is_empty(),
        "dueños distintos no se comparan, fue: {grupos:?}"
    );
}

// Go: métodos de tipos distintos casi idénticos ⇒ `copias entre
// tipos` (regla 19AI), nunca divergentes.
#[test]
fn go_metodos_casi_identicos_son_copias_entre_tipos() {
    let metodo = |owner: &str, file: &str, line: u32, skel: &str| HomonymEntry {
        owner: owner.to_owned(),
        ..entry("cargaGo", file, line, skel)
    };
    let a = "expression_statement(call_expression(carga,arguments(ruta)))|if_statement(hay_datos,block)|expression_statement(return_statement(datos))|expression_statement(cierra(mango))";
    let b = "expression_statement(call_expression(carga,arguments(ruta)))|if_statement(hay_datos,block)|expression_statement(return_statement(datos))|expression_statement(cierra(mango))|unless_statement(falta_permiso,block)";
    let entradas = vec![metodo("TipoA", "pkg/m_a.go", 3, a), metodo("TipoB", "pkg/m_b.go", 9, b)];
    let grupos = analyze(&entradas);
    assert!(
        grupos.is_empty(),
        "distintos dueños nunca divergen, fue: {grupos:?}"
    );
    let copias = cross_type_copies(&entradas);
    assert_eq!(copias.len(), 1, "una copia entre tipos, fue: {copias:?}");
    let c = &copias[0];
    assert_eq!(c.name, "cargaGo");
    assert_eq!((c.owner_a.as_str(), c.owner_b.as_str()), ("TipoA", "TipoB"));
    assert!(
        c.similarity >= HIGH_SIMILARITY,
        "casi idénticas ⇒ alta, fue: {c:?}"
    );
}
