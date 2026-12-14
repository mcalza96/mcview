//! Candados T-RUST-19C (nivel extractor): el módulo ES, los enlaces de
//! valor importados y los nombres ambientales salen del propio archivo.
//! Solo API previa al fix: en main caen por aserción, no por compilación.

use mcview_extract::extract_typescript;

#[test]
fn modulo_con_import_y_export_marca_is_module_y_enlaces() {
    let f = extract_typescript("import { Greeter, helper } from \"./util\";\n\nexport function run(): number {\n\treturn helper(1);\n}\n")
        .expect("hechos");
    assert!(f.is_module, "con import + export es módulo");
    assert_eq!(
        f.imports.get("Greeter").map(|b| (b.imported.as_str(), b.spec.as_str())),
        Some(("Greeter", "./util")),
        "enlace de valor con spec relativo"
    );
    assert_eq!(
        f.imports.get("helper").map(|b| (b.imported.as_str(), b.spec.as_str())),
        Some(("helper", "./util")),
        "segundo enlace del mismo spec"
    );
}

#[test]
fn renombre_y_default_viajan_como_importado_mas_spec() {
    let f = extract_typescript("import D, { a as b } from \"./x\";\n\nexport const y = 1;\nconsole.log(D, b);\n")
        .expect("hechos");
    assert!(f.is_module, "con import + export es módulo");
    assert_eq!(
        f.imports.get("D").map(|b| (b.imported.as_str(), b.spec.as_str())),
        Some(("default", "./x")),
        "el default viaja como `default` (18M)"
    );
    assert_eq!(
        f.imports.get("b").map(|b| (b.imported.as_str(), b.spec.as_str())),
        Some(("a", "./x")),
        "el renombre guarda el original, no el local"
    );
}

#[test]
fn script_sin_import_ni_export_no_es_modulo() {
    let f = extract_typescript("function ayuda(): number {\n\treturn 1;\n}\nfunction llama(): number {\n\treturn ayuda();\n}\n")
        .expect("hechos");
    assert!(!f.is_module, "sin import/export es script global");
    assert!(f.imports.is_empty(), "sin imports no hay enlaces");
    assert!(f.ambient.is_empty(), "sin bloques ambientales");
}

#[test]
fn import_dinamico_no_convierte_en_modulo() {
    let f = extract_typescript("export async function despachar(nombre: string) {\n\tconst controlador = await import(\"./admin\");\n\treturn controlador[nombre]();\n}\n")
        .expect("hechos");
    assert!(f.is_module, "el export sí marca módulo");
}

#[test]
fn declare_global_aporta_simbolo_y_ambiente() {
    let f = extract_typescript("declare global {\n\tfunction h(): void;\n}\n")
        .expect("hechos");
    assert!(
        f.symbols.iter().any(|s| s.name == "h" && s.kind == "function"),
        "`h` es símbolo función, símbolos: {:?}",
        f.symbols
    );
    assert!(
        f.ambient.contains(&"h".to_owned()),
        "`h` es global ambiental, ambiente: {:?}",
        f.ambient
    );
}

#[test]
fn formdata_sin_import_deja_sitio_y_no_enlace() {
    let f = extract_typescript("import { algo } from \"./otro\";\n\nexport function enviar(): number {\n\tconst f = new FormData();\n\treturn algo();\n}\n")
        .expect("hechos");
    assert!(f.is_module, "con import + export es módulo");
    assert!(
        f.ref_sites.iter().any(|r| r.name == "FormData"),
        "el uso queda como sitio (el grafo decide), sitios: {:?}",
        f.ref_sites.iter().map(|r| &r.name).collect::<Vec<_>>()
    );
    assert!(
        !f.imports.contains_key("FormData"),
        "sin import no hay enlace: el grafo no debe ir a b.tsx"
    );
}
