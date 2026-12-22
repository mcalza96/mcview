//! Los extremos `proyecto▸objetivo` significan lo mismo en `--sequence --to`,
//! con y sin `--decisions`, y en `--route` (AUD-16): cada uno resolvía con su
//! propio resolutor y tres de estas cuatro formas fallaban en uno de los dos.

mod common;
use common::*;

fn workspace(name: &str) -> Dir {
    let d = fixture(name);
    write(
        &d,
        "mcview.one.toml",
        "[project]\nname = \"one\"\nroot = \"one\"\nlanguage = \"python\"\n\
         [roots]\ndirs = [\"a.py\"]\nproduct_dirs = [\"a.py\"]\n\
         [modules]\nA = [\"a.py\"]\n[surfaces]\np1 = [\"a.py:entrada\"]\n",
    );
    write(
        &d,
        "mcview.two.toml",
        "[project]\nname = \"two\"\nroot = \"two\"\nlanguage = \"python\"\n\
         [roots]\ndirs = [\"s.py\"]\nproduct_dirs = [\"s.py\"]\n",
    );
    write(
        &d,
        "mcview.workspace.toml",
        "[[routes]]\nname = \"r1\"\nsrc = \"one▸a.py::entrada\"\ndst = \"one▸a.py:11\"\n",
    );
    write(
        &d,
        "one/a.py",
        "def entrada(x):\n    medio(x)\n    return aparte(x)\n\n\n\
         def medio(x):\n    return salida(x)\n\n\n\
         def salida(x):\n    return x\n\n\n\
         def aparte(x):\n    return x\n",
    );
    write(&d, "two/s.py", "def servir(x):\n    return x\n");
    Dir(d)
}

#[test]
fn los_mismos_extremos_resuelven_con_y_sin_decisions() {
    let w = workspace("extremos-weave");
    // Un nombre suelto abarca su archivo; las formas con ruta, solo el símbolo.
    for (src, dst, en_camino) in [
        ("one▸entrada", "one▸salida", 4),
        ("one▸p1", "one▸salida", 4),
        ("one▸a.py::entrada", "one▸a.py::salida", 3),
        ("one▸a.py:entrada", "one▸a.py:salida", 3),
    ] {
        let base = ["--config", "mcview.one.toml", "--sequence", src, "--to", dst];
        let sin = json(&w.0, &base);
        assert_eq!(sin["en_algun_camino"], en_camino, "{src} → {dst}: {sin}");
        let con = json(&w.0, &[&base[..], &["--decisions"]].concat());
        assert_eq!(con["symbols"], en_camino, "{src} → {dst} --decisions: {con}");
    }
}

#[test]
fn una_ruta_declarada_acepta_las_mismas_formas() {
    let w = workspace("ruta-weave");
    let r = json(&w.0, &["--config", "mcview.one.toml", "--route", "r1"]);
    assert_eq!(r["symbols"], 3, "{r}");
}

#[test]
fn un_extremo_sin_proyecto_nombra_los_que_hay() {
    let w = workspace("sin-proyecto");
    for extra in [&[][..], &["--decisions"][..]] {
        let base = ["--config", "mcview.one.toml", "--sequence", "one▸p1", "--to", "salida"];
        let r = json(&w.0, &[&base[..], extra].concat());
        assert_eq!(
            r["error"],
            "«salida» must be «project▸target». Projects: one, two",
            "{extra:?}: {r}"
        );
    }
}
