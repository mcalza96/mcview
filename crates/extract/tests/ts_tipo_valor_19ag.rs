//! Candados T-RUST-19AG (nivel extractor): el espacio de tipos y el de
//! valores son símbolos distintos, y la augmentación `declare module`
//! pertenece al módulo citado. Solo API previa al fix
//! (`extract_typescript`, `ref_sites`): en main caen por aserción sobre el
//! resultado, no por compilación.

use mcview_extract::extract_typescript;

fn rutas_de(src: &str, nombre: &str) -> Vec<String> {
    extract_typescript(src)
        .unwrap_or_else(|| panic!("no hubo hechos para el fixture"))
        .ref_sites
        .iter()
        .filter(|r| r.name == nombre)
        .map(|r| r.path.clone())
        .collect()
}

#[test]
fn tipo_importado_y_valor_local_no_se_reavivan() {
    // (a) `import type { X }` + `function X` local: el uso de valor
    // (`<X/>`) no lleva enlace al tipo importado y el uso en posición de
    // tipo (`let y: X`) sí; el mapa de valor no conoce X. En main el
    // `import type` enlaza como valor y ningún sitio lleva spec: rojo por
    // aserción.
    let src = "import type { X } from \"./x\";\n\
               function X(): number {\n\
               \treturn 1;\n\
               }\n\
               const el = <X item={1} />;\n\
               let y: X;\n";
    let f = extract_typescript(src).expect("hechos");
    assert!(
        f.symbols
            .iter()
            .any(|s| s.name == "X" && s.kind == "function"),
        "X local es función, símbolos: {:?}",
        f.symbols
    );
    assert!(
        !f.imports.contains_key("X"),
        "`import type` no enlaza valor, imports: {:?}",
        f.imports.keys().collect::<Vec<_>>()
    );
    assert_eq!(
        rutas_de(src, "X"),
        vec![
            "".to_owned(),
            "".to_owned(),
            "".to_owned(),
            "./x".to_owned()
        ],
        "enlace, usos de valor (el JSX nombra dos veces, como hoy) y uso de tipo, hubo {:?}",
        extract_typescript(src).unwrap().ref_sites
    );
    // La forma mixta (`import { type X, Y }`) obedece la misma regla del
    // lenguaje: X es tipo, Y es valor.
    let mixto = "import { type X, Y } from \"./x\";\n\
                 type X = string;\n\
                 let y: X;\n\
                 Y();\n";
    let fm = extract_typescript(mixto).expect("hechos mixto");
    assert!(
        !fm.imports.contains_key("X"),
        "el especificador `type X` no enlaza valor, imports: {:?}",
        fm.imports.keys().collect::<Vec<_>>()
    );
    assert!(
        fm.imports.contains_key("Y"),
        "Y sí enlaza valor, imports: {:?}",
        fm.imports.keys().collect::<Vec<_>>()
    );
    assert!(
        rutas_de(mixto, "X").iter().any(|p| p == "./x"),
        "el uso de tipo lleva el spec, hubo {:?}",
        extract_typescript(mixto).unwrap().ref_sites
    );
}

#[test]
fn augmentacion_declare_module_no_es_simbolo_local() {
    // (b) `declare module "pkg" { interface Register }` aumenta el tipo
    // ajeno: la interfaz la declara el módulo citado, no el archivo —
    // ni símbolo, ni ambiente, ni nada que el archivo pueda marcar DEAD.
    // En main Register sale como símbolo tipo + ambiente: rojo por
    // aserción.
    let src = "declare module \"pkg\" {\n\
               \tinterface Register {\n\
               \t\tkey: string;\n\
               \t}\n\
               }\n";
    let f = extract_typescript(src).expect("hechos");
    assert!(
        f.symbols.iter().all(|s| s.name != "Register"),
        "Register no es símbolo del archivo, símbolos: {:?}",
        f.symbols
    );
    assert!(
        !f.ambient.iter().any(|a| a == "Register"),
        "Register no es ambiente global, ambiente: {:?}",
        f.ambient
    );
    // Guarda de la distinción: `declare module Foo` (sin comillas) sí es
    // espacio local y sigue como hoy (vale en main y con el fix).
    let ns = "declare module Foo {\n\tinterface Bar {}\n}\n";
    let fn_ = extract_typescript(ns).expect("hechos espacio");
    assert!(
        fn_.symbols
            .iter()
            .any(|s| s.name == "Bar" && s.kind == "type"),
        "Bar sigue símbolo tipo, símbolos: {:?}",
        fn_.symbols
    );
    assert!(
        fn_.ambient.iter().any(|a| a == "Bar"),
        "Bar sigue ambiente, ambiente: {:?}",
        fn_.ambient
    );
}

#[test]
fn augmentacion_anidada_y_borde_igual_que_hoy() {
    // T-OPT-01: la augmentación se decide una vez por archivo, por rango de
    // bytes. Lo de adentro no se declara (tampoco lo anidado en otro
    // `declare module`), y lo de afuera o del espacio local del borde sí,
    // igual que con la búsqueda de ancestros de antes.
    let src = "interface FueraAntes {\n\
               \ta: string;\n\
               }\n\
               declare module \"paquete\" {\n\
               \tinterface Dentro {\n\
               \t\tb: string;\n\
               \t}\n\
               \texport interface Exportada {\n\
               \t\tc: string;\n\
               \t}\n\
               \tfunction dentro(): void {}\n\
               \tdeclare module \"anidado\" {\n\
               \t\tinterface MuyDentro {\n\
               \t\t\td: string;\n\
               \t\t}\n\
               \t}\n\
               }\n\
               interface FueraDespues {\n\
               \te: string;\n\
               }\n\
               declare module EspacioLocal {\n\
               \tinterface LocalDentro {}\n\
               }\n";
    let f = extract_typescript(src).expect("hechos");
    let nombres: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    for afuera in ["FueraAntes", "FueraDespues", "LocalDentro"] {
        assert!(
            nombres.contains(&afuera),
            "{afuera} se declara (afuera o borde local), símbolos: {:?}",
            f.symbols
        );
    }
    for adentro in ["Dentro", "Exportada", "dentro", "MuyDentro"] {
        assert!(
            !nombres.contains(&adentro),
            "{adentro} es del módulo aumentado, no del archivo, símbolos: {:?}",
            f.symbols
        );
    }
    assert!(
        !f.ambient
            .iter()
            .any(|a| a == "Dentro" || a == "Exportada" || a == "MuyDentro"),
        "el módulo aumentado no aporta ambientes, ambiente: {:?}",
        f.ambient
    );
    assert!(
        f.ambient.iter().any(|a| a == "LocalDentro"),
        "el espacio local del borde sí es ambiente, ambiente: {:?}",
        f.ambient
    );
    assert!(
        !f.named_exports.contains(&"Exportada".to_owned()),
        "el export del módulo aumentado no es superficie del archivo, exports: {:?}",
        f.named_exports
    );
}
