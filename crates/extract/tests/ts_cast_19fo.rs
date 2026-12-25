//! Candados T-RUST-19FO (nivel extractor): un `.ts` se lee con la gramática
//! de TypeScript, no con la de TSX. Con TSX, `<Tipo>valor` se toma por una
//! etiqueta JSX sin cerrar y la clase entera desaparece de los símbolos; con
//! la gramática de TypeScript es una conversión y vale como `valor as Tipo`.
//! `.tsx`/`.jsx`/`.js`/`.mjs`/`.cjs` y la entrada sin ruta siguen con TSX,
//! como hoy. Solo API previa al fix (`extract_for_path`, `ref_sites`): en
//! main los casos TS caen por aserción sobre el resultado, no por compilación.

mod common;
use common::*;

use mcview_extract::seams::scan_typescript;
use mcview_extract::typescript::extract_typescript_for_path;
use mcview_extract::{extract_for_path, extract_typescript};

/// `(línea, nombre, es_llamada)` de los sitios pedidos, sin los de ligadura
/// (`decl-name`): la lista comparable entre la forma con `<Tipo>valor` y la
/// forma con `valor as Tipo`, orden da igual porque el orden de recorrido
/// entre tipo y valor difiere entre las dos gramáticas.
fn sitios_clave(
    facts: &mcview_facts::FileFacts,
    nombres: &[&str],
) -> Vec<(u32, String, bool)> {
    let mut out: Vec<(u32, String, bool)> = nombres
        .iter()
        .flat_map(|n| {
            sites_named(facts, n)
                .into_iter()
                .filter(|s| s.origin != "decl-name")
                .map(|s| (s.line, s.name.clone(), s.is_call))
        })
        .collect();
    out.sort();
    out
}

const BASE_CON_CONVERSIONES: &str = "export abstract class Base {\n\
     \tconstructor({ a }: Opciones = {}) { this.a = a }\n\
     \tstatic politica(req: Base) { if (bn(tip).gt(0)) { return 1 } }\n\
     \tbusca(d: Dir) {\n\
     \t\tconst r = this.items.find((i) => { return hexlify((<Mensaje>i).destino) === d.txt() });\n\
     \t\treturn (<Moneda>r)?.indice;\n\
     \t}\n\
     }\n";

#[test]
fn la_clase_no_desaparece_con_conversiones_en_ts() {
    // El caso del ticket: en main la clase sale con cero símbolos en el
    // archivo (la etiqueta sin cerrar se traga todo lo que sigue).
    let f = extract_for_path("base.ts", BASE_CON_CONVERSIONES).expect("hechos");
    assert!(
        f.symbols.iter().any(|s| s.name == "Base" && s.line == 1),
        "Base se declara, símbolos: {:?}",
        f.symbols
    );
    // Lo de adentro vale: la llamada `hexlify(...)`, el uso de `i` y el uso
    // de los tipos de la conversión quedan como sitios de la línea 5 y 6.
    let hexlify = sites_named(&f, "hexlify");
    assert!(
        hexlify.iter().any(|s| s.line == 5 && s.is_call),
        "hexlify es llamada en la 5, hubo {:?}",
        f.ref_sites
    );
    assert!(
        sites_named(&f, "i").iter().any(|s| s.line == 5),
        "el valor convertido `i` se usa en la 5, hubo {:?}",
        f.ref_sites
    );
    assert!(
        sites_named(&f, "Mensaje").iter().any(|s| s.line == 5),
        "el tipo `Mensaje` de la conversión se usa en la 5, hubo {:?}",
        f.ref_sites
    );
    assert!(
        sites_named(&f, "Moneda").iter().any(|s| s.line == 6),
        "el tipo `Moneda` de la conversión se usa en la 6, hubo {:?}",
        f.ref_sites
    );
    assert!(
        sites_named(&f, "r").iter().any(|s| s.line == 6),
        "el valor convertido `r` se usa en la 6, hubo {:?}",
        f.ref_sites
    );
    // La entrada sin ruta sigue como hoy (TSX): la misma clase no aparece.
    let sin_ruta = extract_typescript(BASE_CON_CONVERSIONES).expect("hechos sin ruta");
    assert!(
        sin_ruta.symbols.iter().all(|s| s.name != "Base"),
        "sin ruta, Base sigue sin salir (gramática TSX de siempre), símbolos: {:?}",
        sin_ruta.symbols
    );
}

#[test]
fn conversion_equivale_a_as_en_llamadas_usos_y_tipo() {
    // Punto 2 del ticket, forma por forma: llamada adentro, callee entre
    // paréntesis, acceso opcional sobre lo convertido y miembro como
    // argumento. En main la forma con `<Tipo>` no produce estos sitios.
    let casos: [(&str, &str); 4] = [
        (
            "function valor(): number {\n\treturn 1;\n}\ntype Mensaje = number;\nexport function f() {\n\tconst g = <Mensaje>valor();\n\treturn g;\n}\n",
            "function valor(): number {\n\treturn 1;\n}\ntype Mensaje = number;\nexport function f() {\n\tconst g = valor() as Mensaje;\n\treturn g;\n}\n",
        ),
        (
            "function valor(): number {\n\treturn 1;\n}\ntype Mensaje = number;\nexport function f() {\n\tconst g = (<Mensaje>valor)();\n\treturn g;\n}\n",
            "function valor(): number {\n\treturn 1;\n}\ntype Mensaje = number;\nexport function f() {\n\tconst g = (valor as Mensaje)();\n\treturn g;\n}\n",
        ),
        (
            "type Mensaje = number;\nexport function f(r: unknown) {\n\treturn (<Mensaje>r)?.indice;\n}\n",
            "type Mensaje = number;\nexport function f(r: unknown) {\n\treturn (r as Mensaje)?.indice;\n}\n",
        ),
        (
            "function hexlify(x: unknown) {\n\treturn x;\n}\ntype Mensaje = object;\nexport function f(items: unknown[]) {\n\treturn items.find((i) => hexlify((<Mensaje>i).destino));\n}\n",
            "function hexlify(x: unknown) {\n\treturn x;\n}\ntype Mensaje = object;\nexport function f(items: unknown[]) {\n\treturn items.find((i) => hexlify((i as Mensaje).destino));\n}\n",
        ),
    ];
    for (con_cast, con_as) in casos {
        let f_cast = extract_for_path("a.ts", con_cast).expect("hechos cast");
        let f_as = extract_for_path("a.ts", con_as).expect("hechos as");
        let nombres = ["valor", "Mensaje", "r", "indice", "hexlify", "find", "destino", "i"];
        assert_eq!(
            sitios_clave(&f_cast, &nombres),
            sitios_clave(&f_as, &nombres),
            "cast y as dan los mismos sitios\ncast:\n{con_cast}"
        );
    }
}

#[test]
fn tsx_y_js_con_jsx_siguen_como_hoy() {
    // Trampa: un `.tsx` (y un `.js` con JSX) da exactamente lo mismo que
    // antes: el componente se declara y el elemento JSX nombra su etiqueta.
    let jsx = "export function Panel() {\n\treturn <div className=\"caja\"/>;\n}\n";
    for rel in ["panel.tsx", "panel.jsx", "panel.js", "panel.mjs", "panel.cjs"] {
        let f = extract_typescript_for_path(rel, jsx).expect("hechos");
        assert!(
            f.symbols.iter().any(|s| s.name == "Panel"),
            "{rel}: Panel se declara, símbolos: {:?}",
            f.symbols
        );
        assert!(
            sites_named(&f, "div").len() == 2,
            "{rel}: la etiqueta div aparece (apertura y cierre), hubo {:?}",
            f.ref_sites
        );
    }
}

#[test]
fn flecha_generica_en_ts_sigue_siendo_flecha() {
    // Trampa: `<T>(x: T) => x` en un `.ts` es una función flecha genérica,
    // no una conversión ni una etiqueta: `id` es función, `T` se usa como
    // tipo en el parámetro y `x` se usa en el cuerpo.
    let src = "export const id = <T>(x: T) => x;\n";
    let f = extract_for_path("generica.ts", src).expect("hechos");
    assert!(
        f.symbols.iter().any(|s| s.name == "id" && s.kind == "function"),
        "id es función flecha, símbolos: {:?}",
        f.symbols
    );
    assert_eq!(
        sites_named(&f, "T").len(),
        2,
        "T se usa dos veces como tipo, hubo {:?}",
        f.ref_sites
    );
    assert!(
        sites_named(&f, "x").iter().any(|s| s.origin != "decl-name"),
        "x se usa en el cuerpo, hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn ts_con_jsx_por_error_no_pierde_el_archivo() {
    // Trampa: un `.ts` que trae JSX por error (no compila) no pierde el
    // archivo entero respecto de hoy: manda la gramática TSX, que lo lee
    // sin errores, y lo de después de la etiqueta sigue declarado.
    let src = "export function Panel() {\n\treturn <div/>;\n}\nexport function despues() {\n\treturn 1;\n}\n";
    let f = extract_for_path("con_jsx.ts", src).expect("hechos");
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert!(
        nombres.contains(&"Panel") && nombres.contains(&"despues"),
        "Panel y lo que sigue se declaran, símbolos: {:?}",
        f.symbols
    );
    assert!(
        !sites_named(&f, "div").is_empty(),
        "la etiqueta se lee como JSX, hubo {:?}",
        f.ref_sites
    );
}

#[test]
fn mts_y_cts_usan_la_gramatica_typescript() {
    // Punto 1: `.mts` y `.cts` van con la de TypeScript, igual que `.ts`.
    let src = "export function f(v: number) {\n\treturn (<Mensaje>v) + 1;\n}\n";
    for rel in ["modulo.mts", "modulo.cts"] {
        let f = extract_typescript_for_path(rel, src).expect("hechos");
        assert!(
            f.symbols.iter().any(|s| s.name == "f"),
            "{rel}: f se declara, símbolos: {:?}",
            f.symbols
        );
        assert!(
            sites_named(&f, "Mensaje").iter().any(|s| s.line == 2)
                && sites_named(&f, "v").iter().any(|s| s.line == 2 && s.origin != "decl-name"),
            "{rel}: tipo y valor de la conversión en la 2, hubo {:?}",
            f.ref_sites
        );
    }
}

#[test]
fn seams_leen_la_conversion_en_ts_y_el_jsx_en_js() {
    // El segundo sitio que fijaba TSX (`seams::scan_typescript`) elige la
    // gramática por la misma regla: la llamada sobre lo convertido se ve
    // en `.ts` y el JSX no estorba en `.js`.
    let f = scan_typescript("a.ts", "const r = (<Tabla>db).from('users');\n", false).expect("obs");
    assert!(
        f.calls.iter().any(|c| c.prop.as_deref() == Some("from")
            && c.arg_child_strings == [vec!["users".to_owned()]]),
        "la llamada from('users') sobrevive a la conversión, hubo {:?}",
        f.calls
    );
    let g = scan_typescript("a.js", "const el = <div/>;\nconst r = db.from('users');\n", false).expect("obs");
    assert!(
        g.calls.iter().any(|c| c.prop.as_deref() == Some("from")
            && c.arg_child_strings == [vec!["users".to_owned()]]),
        "en .js el JSX no tapa la llamada, hubo {:?}",
        g.calls
    );
}

#[test]
fn astro_sigue_leyendo_sus_islas_como_hoy() {
    // Trampa: los fragmentos de `.astro` no cambian (van por
    // `extract_typescript`, la entrada sin ruta de siempre).
    let src = "---\nimport { ayuda } from \"./ayuda\";\nexport function saludar() {\n\treturn ayuda();\n}\n---\n<h1>hola</h1>\n";
    let f = extract_for_path("pagina.astro", src).expect("hechos");
    assert!(
        f.symbols.iter().any(|s| s.name == "saludar"),
        "la isla del frontmatter declara saludar, símbolos: {:?}",
        f.symbols
    );
}
