//! T-RUST-19EG: the one reader of bare calls in a macro body, shared by the
//! extractor and the graph. Each case is a shape that is, or is not, a call.

use mcview_facts::macro_bare_calls;

#[test]
fn only_bare_calls_are_read() {
    let casos: &[(&str, &[&str])] = &[
        ("ayuda(1); otra ( 2 ); ayuda(3)", &["ayuda", "otra"]),
        ("ayuda::<Vec<u8>>(1)", &["ayuda"]),
        // Text, not code.
        (r#"print("ayuda(1)")"#, &["print"]),
        (r###"print(r#"dice "ayuda(1)" y sigue"#)"###, &["print"]),
        ("// ayuda(1)\n/* otra(2) /* mas(3) */ */ real(4)", &["real"]),
        ("usa('(', '\\'', ayuda(1))", &["usa", "ayuda"]),
        // A lifetime has no closing quote and hides nothing after it.
        ("let x: &'a str = ayuda(1);", &["ayuda"]),
        // A definition, a method, a path, a macro and a keyword are not bare calls.
        ("fn ayuda(x: u8) {}", &[]),
        ("x.ayuda(1); $crate::m::otra(2); m::otra(3)", &[]),
        ("vec!(1); if (x) {} match (y) {}", &[]),
        // A mention is not a call.
        ("let f = ayuda;", &[]),
    ];
    for (cuerpo, esperado) in casos {
        assert_eq!(macro_bare_calls(cuerpo), *esperado, "en: {cuerpo}");
    }
}
