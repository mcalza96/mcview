//! Candado T-RUST-19F: `facts_json` cubre todo lo que el caché tibio
//! relee y lo que leen homónimos, grafo y primitivas (`default_exports`,
//! `named_exports`, `strings`, `impl_methods`, `method_owners`,
//! `cfg_conds`). En main la proyección los omitía y el HIT los leía
//! como `[]`: falla por aserción, no por compilación.

use mcview_extract::facts_json;
use mcview_facts::{
    CfgCond, FileFacts, ImplMethod, MethodOwner, StringLit,
};

#[test]
fn proyeccion_conserva_las_seis_filas_que_el_hhit_perdia() {
    let f = FileFacts {
        default_exports: vec!["Widget".to_owned()],
        named_exports: vec!["ayuda".to_owned()],
        strings: vec![StringLit {
            line: 1,
            name: "ayuda".to_owned(),
            value: "/ruta".to_owned(),
        }],
        impl_methods: vec![ImplMethod {
            line: 2,
            name: "next".to_owned(),
            trait_name: "Iterator".to_owned(),
            trait_path: "std::iter::Iterator".to_owned(),
        }],
        method_owners: vec![MethodOwner {
            line: 2,
            name: "next".to_owned(),
            owner: "Lexer".to_owned(),
        }],
        cfg_conds: vec![CfgCond {
            line: 2,
            name: "next".to_owned(),
            cfg: "unix".to_owned(),
        }],
        ..Default::default()
    };
    let v = facts_json(&f);
    for clave in [
        "default_exports",
        "named_exports",
        "strings",
        "impl_methods",
        "method_owners",
        "cfg_conds",
    ] {
        assert!(
            v.get(clave).is_some(),
            "facts_json trae {clave}, fue: {v}"
        );
    }
    let de_vuelta: FileFacts =
        serde_json::from_value(v).expect("la proyección relee como FileFacts");
    assert_eq!(de_vuelta, f, "el HIT tibio ve lo mismo que el MISS frío");
}

#[test]
fn proyeccion_vacia_sigue_sin_inventar_claves() {
    // Sin contenido los bytes son los de antes y los cachés viejos leen
    // con el defecto: ninguna de las seis claves se inventa.
    let v = facts_json(&FileFacts::default());
    for clave in [
        "default_exports",
        "named_exports",
        "strings",
        "impl_methods",
        "method_owners",
        "cfg_conds",
    ] {
        assert!(
            v.get(clave).is_none(),
            "sin contenido no se inventa {clave}, fue: {v}"
        );
    }
}
