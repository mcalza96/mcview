//! Lo que la terminal promete en cada modo: que no calle lo que calculó, que
//! mire el repositorio de la configuración y que rechace lo que no lee.

mod common;
use common::*;

/// `n` cadenas de cinco funciones que no se llaman entre sí.
fn cadenas(n: usize) -> String {
    let mut s = String::new();
    for c in 0..n {
        for i in 0..4 {
            s.push_str(&format!("def c{c}_{i}():\n    return c{c}_{}()\n\n", i + 1));
        }
        s.push_str(&format!("def c{c}_4():\n    return {c}\n\n"));
    }
    s
}

#[test]
fn islands_dice_donde_cortar() {
    let dir = Dir(fixture("islas"));
    write(&dir.0, "mcview.toml", "language = \"python\"\n");
    write(&dir.0, "app/varias.py", &cadenas(4));
    let (code, out, err) = run(&dir.0, &["--islands"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("SPLIT along the islands (4)"), "{out}");
    let corte = out.split("Where to cut app/varias.py").nth(1).unwrap_or_else(|| panic!("{out}"));
    assert!(corte.contains("[ 5] c0_0, c0_1, c0_2, c0_3, c0_4"), "{out}");
}
