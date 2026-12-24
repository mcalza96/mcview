//! Candados T-RUST-19EX (fila TypeScript, nivel hechos): en
//! `import("<literal>").then((m) => …)`, `m.X` nombra el export `X` del
//! módulo importado y viaja con el literal en `path`, aunque una constante
//! local se llame igual que `X`. El sitio genérico por nombre de ese mismo
//! `m.X` no se emite: competería con la constante homónima y la arista
//! saldría ambigua en vez de firme.

mod common;
use common::*;

#[test]
fn miembro_homonimo_emite_sitio_con_ruta() {
    let src = "import dynamic from \"next/dynamic\";\n\
               const Badge = dynamic(() => import(\"./Badge\").then((m) => m.Badge), { ssr: false });\n\
               export function Same() {\n\
               \treturn <Badge />;\n\
               }\n";
    let f = hechos(src);
    assert!(
        sites_named(&f, "Badge")
            .iter()
            .any(|r| r.path == "./Badge" && !r.lexico && r.fuerza == 1.0),
        "m.Badge deja un sitio no lexico con la ruta del import(), hubo {:?}",
        f.ref_sites
    );
    // El sitio generico por propiedad (peso de atributo, sin ruta) de ese
    // mismo m.Badge no compite: la constante local homonima lo volvia ambiguo.
    assert!(
        !sites_named(&f, "Badge").iter().any(|r| r.path.is_empty() && r.fuerza != 1.0),
        "sin sitio generico de atributo para el m.Badge cubierto, hubo {:?}",
        f.ref_sites
    );
    // La constante local homonima no se confunde: el `<Badge />` de la linea 4
    // sigue yendo por nombre pelado (sin la ruta del modulo importado).
    assert!(
        sites_named(&f, "Badge").iter().any(|r| r.line == 4 && r.path.is_empty()),
        "el JSX sigue sin ruta de modulo, hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn forma_objeto_default_emite_sitio_con_ruta() {
    let src = "import dynamic from \"next/dynamic\";\n\
               const Badge = dynamic(() => import(\"./Badge\").then((m) => ({ default: m.Badge }))); \n";
    let f = hechos(src);
    assert!(
        sites_named(&f, "Badge").iter().any(|r| r.path == "./Badge" && !r.lexico),
        "({{ default: m.Badge }}) deja el sitio con ruta, hubo {:?}",
        f.ref_sites
    );
    assert!(
        !sites_named(&f, "Badge").iter().any(|r| r.path.is_empty() && r.fuerza != 1.0),
        "sin sitio generico de atributo para ese m.Badge, hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn forma_desestructurada_emite_sitio_con_ruta() {
    let src = "import dynamic from \"next/dynamic\";\n\
               const Badge = dynamic(() => import(\"./Badge\").then(({ Badge }) => Badge));\n";
    let f = hechos(src);
    assert!(
        sites_named(&f, "Badge").iter().any(|r| r.path == "./Badge" && !r.lexico),
        "({{ Badge }}) deja el sitio con ruta del modulo, hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn forma_flecha_con_cuerpo_y_return_emite_sitio_con_ruta() {
    let src = "import dynamic from \"next/dynamic\";\n\
               const Badge = dynamic(() => import(\"./Badge\").then((m) => {\n\
               \treturn m.Badge;\n\
               }));\n";
    let f = hechos(src);
    assert!(
        sites_named(&f, "Badge").iter().any(|r| r.path == "./Badge" && !r.lexico),
        "el cuerpo con return deja el sitio con ruta, hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn forma_funcion_con_cuerpo_y_return_emite_sitio_con_ruta() {
    let src = "import lazy from \"react\";\n\
               const Badge = lazy(() => import(\"./Badge\").then(function (m) {\n\
               \treturn m.Badge;\n\
               }));\n";
    let f = hechos(src);
    assert!(
        sites_named(&f, "Badge").iter().any(|r| r.path == "./Badge" && !r.lexico),
        "function (m) {{ return m.Badge }} deja el sitio con ruta, hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn forma_sola_sin_dynamic_ni_lazy_emite_sitio_con_ruta() {
    // El patron solo, sin envoltorio: el nombre del parametro no importa y
    // la flecha sin parentesis tambien vale.
    for src in [
        "export function carga() {\n\treturn import(\"./Badge\").then((modulo) => modulo.Badge);\n}\n",
        "export function carga() {\n\treturn import(\"./Badge\").then(m => m.Badge);\n}\n",
    ] {
        let f = hechos(src);
        assert!(
            sites_named(&f, "Badge").iter().any(|r| r.path == "./Badge" && !r.lexico),
            "import().then solo deja el sitio con ruta en {src:?}, hubo {:?}",
            f.ref_sites
        );
    }
}

#[test]
fn alias_no_relativo_viaja_en_path() {
    let src = "import dynamic from \"next/dynamic\";\n\
               const Badge = dynamic(() => import(\"@/Badge\").then((m) => m.Badge));\n";
    let f = hechos(src);
    assert!(
        sites_named(&f, "Badge").iter().any(|r| r.path == "@/Badge" && !r.lexico),
        "el alias viaja crudo en path (lo resuelve el grafo), hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn import_no_literal_no_inventa_sitio() {
    for src in [
        "import dynamic from \"next/dynamic\";\n\
         const Badge = dynamic(() => import(cualquiera).then((m) => m.Badge));\n",
        "import dynamic from \"next/dynamic\";\n\
         const Badge = dynamic(() => import(`./${cualquiera}`).then((m) => m.Badge));\n",
    ] {
        let f = hechos(src);
        assert!(
            sites_named(&f, "Badge").iter().all(|r| r.path.is_empty()),
            "sin literal no hay enlace al modulo en {src:?}, hubo {:?}",
            f.ref_sites
        );
    }
}

#[test]
fn then_sobre_algo_que_no_es_import_no_cambia() {
    let src = "import dynamic from \"next/dynamic\";\n\
               const Badge = dynamic(() => promesa.then((m) => m.Badge));\n";
    let f = hechos(src);
    assert!(
        sites_named(&f, "Badge").iter().all(|r| r.path.is_empty()),
        "algo.then((m) => m.X) sigue como hoy, hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn m_tapado_no_es_del_modulo() {
    // `m` sombreado por el parametro de una flecha interna: ese m.Badge no
    // nombra al modulo del import() externo.
    let src = "import dynamic from \"next/dynamic\";\n\
               const Badge = dynamic(() => import(\"./Badge\").then((m) => {\n\
               \tconst elegir = (m) => m.Badge;\n\
               \treturn elegir;\n\
               }));\n";
    let f = hechos(src);
    assert!(
        sites_named(&f, "Badge").iter().all(|r| r.path.is_empty()),
        "con m tapado no hay sitio con ruta, hubo {:?}",
        f.ref_sites
    );
    // Y el sitio generico de siempre permanece (no se suprime lo que no cubre).
    assert!(
        sites_named(&f, "Badge").iter().any(|r| r.fuerza != 1.0),
        "el m.Badge tapado conserva su sitio generico, hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn variable_con_await_import_sigue_como_hoy() {
    // `const m = await import(…); m.X()`: sin cambio (fuera del patron).
    let src = "export async function carga() {\n\
               \tconst m = await import(\"./Badge\");\n\
               \treturn m.Badge();\n\
               }\n";
    let f = hechos(src);
    assert!(
        sites_named(&f, "Badge").iter().all(|r| r.path.is_empty()),
        "m.X() sobre la variable await no gana ruta nueva, hubo {:?}",
        f.ref_sites
    );
    assert!(
        f.ref_sites.iter().any(|r| r.path == "./Badge" && r.name.is_empty()),
        "el import() await conserva su sitio de modulo, hubo {:?}",
        f.ref_sites
    );
}
