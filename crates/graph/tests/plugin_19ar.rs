//! Candados T-RUST-19AR (nivel grafo, Python): métodos que llama un host
//! externo y puntos de entrada de plugin.
//!
//! Reglas generales, sin nombres de proyectos:
//! 1. Un método que sobrescribe uno de una base externa queda vivo si su
//!    clase está viva (contención: la arista al llamante + la clase viva
//!    alcanzan al método; el que lo llama está fuera del repo).
//! 2. Una clase con base externa vive si se instancia o se devuelve desde
//!    algo vivo (`def PLUGIN_ENTRY(): return P()`).
//! 3. `--init` no adivina nombres: el proyecto declara sus puntos de carga
//!    en `[roots] plugin_entrypoints`, que siembran raíces de módulo.
//!
//! Sin fuente de la base externa no se distingue un override de un método
//! nuevo: la regla es uniforme (toda la clase vive o muere junta) y
//! CONDICIONAL a la clase — (b) y (e) fijan que sin instanciación todo
//! sigue DEAD (nunca raíces implícitas incondicionales).

use std::collections::{BTreeMap, BTreeSet};

use mcview_facts::Config;
use mcview_graph::build;

fn config() -> Config {
    Config {
        name: "fixture".to_owned(),
        root: std::path::PathBuf::from("."),
        language: "python".to_owned(),
        ..Default::default()
    }
}

fn con_puntos(puntos: &[&str]) -> Config {
    let mut c = config();
    c.plugin_entrypoints = puntos.iter().map(|s| s.to_string()).collect();
    c
}

fn con_superficies(puntos: &[&str]) -> Config {
    let mut c = config();
    c.surfaces = [(
        "puerta".to_owned(),
        puntos.iter().map(|s| s.to_string()).collect(),
    )]
    .into_iter()
    .collect();
    c
}

fn hechos(ficheros: Vec<(&str, &str)>) -> BTreeMap<String, mcview_facts::FileFacts> {
    ficheros
        .into_iter()
        .map(|(rel, src)| (rel.to_owned(), mcview_extract::extract_python(src)))
        .collect()
}

fn niveles(g: &mcview_graph::Graph) -> BTreeMap<String, BTreeSet<String>> {
    g.levels()
}

fn muertas(g: &mcview_graph::Graph) -> BTreeSet<String> {
    niveles(g)
        .get("DEAD_CANDIDATE")
        .cloned()
        .unwrap_or_default()
}

fn vivas(g: &mcview_graph::Graph) -> BTreeSet<String> {
    let n = niveles(g);
    let mut todas = BTreeSet::new();
    for (nivel, ids) in &n {
        if nivel != "DEAD_CANDIDATE" {
            todas.extend(ids.iter().cloned());
        }
    }
    todas
}

// (a) `P(ext.Base)` instanciada desde una raíz: `P.init` no es DEAD.
#[test]
fn externa_instanciada_desde_raiz_metodo_vivo() {
    let g = build(
        &hechos(vec![
            (
                "paq/enchufe.py",
                "import host\nclass P(host.Base):\n    def init(self):\n        return 1\n",
            ),
            (
                "paq/app.py",
                "def main():\n    from paq.enchufe import P\n    P()\n",
            ),
        ]),
        &con_superficies(&["paq/app.py:main"]),
    );
    let mu = muertas(&g);
    assert!(
        !mu.contains("paq/enchufe.py:2:P"),
        "P vive instanciada desde la raíz, DEAD trae {mu:?}"
    );
    assert!(
        !mu.contains("paq/enchufe.py:3:init"),
        "P.init vive con su clase viva, DEAD trae {mu:?}"
    );
}

// (b) La misma clase sin instanciar: `P` y `P.init` siguen DEAD.
#[test]
fn externa_sin_instanciar_sigue_dead() {
    let g = build(
        &hechos(vec![(
            "paq/enchufe.py",
            "import host\nclass P(host.Base):\n    def init(self):\n        return 1\n",
        )]),
        &config(),
    );
    let mu = muertas(&g);
    assert!(
        mu.contains("paq/enchufe.py:2:P"),
        "P sin instanciar sigue DEAD, DEAD trae {mu:?}"
    );
    assert!(
        mu.contains("paq/enchufe.py:3:init"),
        "P.init sin clase viva sigue DEAD, DEAD trae {mu:?}"
    );
}

// (c) Base propia del repo sin instanciar: sin cambio (la regla 1 es solo
// para bases externas). La configuración con clave ajena no mueve nada.
#[test]
fn base_propia_sin_cambio() {
    let ficheros = vec![
        (
            "paq/base.py",
            "class Base:\n    def init(self):\n        return 1\n",
        ),
        (
            "paq/enchufe.py",
            "from paq.base import Base\nclass Q(Base):\n    def init(self):\n        return 2\n",
        ),
    ];
    let antes = niveles(&build(&hechos(ficheros.clone()), &config()));
    let despues = niveles(&build(
        &hechos(ficheros),
        &con_puntos(&["OTRA_COSA"]),
    ));
    assert_eq!(antes, despues, "base propia: la clave no cambia nada");
    let mu = antes
        .get("DEAD_CANDIDATE")
        .cloned()
        .unwrap_or_default();
    assert!(
        mu.contains("paq/enchufe.py:2:Q"),
        "Q sin instanciar sigue DEAD, DEAD trae {mu:?}"
    );
}

// (d) `PLUGIN_ENTRY` declarado como raíz: función, clase y override vivos.
#[test]
fn punto_de_carga_declarado_revive_cadena() {
    let g = build(
        &hechos(vec![(
            "paq/enchufe.py",
            "import host\nclass P(host.Base):\n    def init(self):\n        return 1\ndef PLUGIN_ENTRY():\n    return P()\n",
        )]),
        &con_puntos(&["PLUGIN_ENTRY"]),
    );
    let vi = vivas(&g);
    for id in [
        "paq/enchufe.py:5:PLUGIN_ENTRY",
        "paq/enchufe.py:2:P",
        "paq/enchufe.py:3:init",
    ] {
        assert!(vi.contains(id), "{id} vive por el punto de carga, vivas trae {vi:?}");
    }
}

// (d2) La clave solo siembra funciones de NIVEL DE MÓDULO: un método
// homónimo dentro de una clase muerta no revive por esto.
#[test]
fn punto_de_carga_no_siembra_metodos() {
    let g = build(
        &hechos(vec![(
            "paq/enchufe.py",
            "class Caja:\n    def PLUGIN_ENTRY(self):\n        return 1\n",
        )]),
        &con_puntos(&["PLUGIN_ENTRY"]),
    );
    let mu = muertas(&g);
    assert!(
        mu.contains("paq/enchufe.py:2:PLUGIN_ENTRY"),
        "el método no es punto de carga, DEAD trae {mu:?}"
    );
}

// (e) Método nuevo de `P` que nadie llama y sin instanciación: sigue DEAD.
#[test]
fn metodo_nuevo_sin_uso_sigue_dead() {
    let g = build(
        &hechos(vec![(
            "paq/enchufe.py",
            "import host\nclass P(host.Base):\n    def init(self):\n        return 1\n    def ayuda(self):\n        return 2\n",
        )]),
        &config(),
    );
    let mu = muertas(&g);
    assert!(
        mu.contains("paq/enchufe.py:5:ayuda"),
        "ayuda sigue DEAD, DEAD trae {mu:?}"
    );
}

// (g) Una entrada `ruta:NOMBRE` o un nombre inexistente no coincide con
// ninguna función de nivel de módulo: no siembra nada y los niveles son
// los mismos que sin la clave (el aviso lo pone `--status`, no el grafo).
#[test]
fn entrada_que_no_coincide_no_cambia_nada() {
    let ficheros = vec![(
        "paq/enchufe.py",
        "import host\nclass P(host.Base):\n    def init(self):\n        return 1\ndef PLUGIN_ENTRY():\n    return P()\n",
    )];
    let base = niveles(&build(&hechos(ficheros.clone()), &config()));
    for puntos in [&["NO_EXISTE"][..], &["paq/enchufe.py:PLUGIN_ENTRY"][..]] {
        let con = niveles(&build(&hechos(ficheros.clone()), &con_puntos(puntos)));
        assert_eq!(
            base, con,
            "la entrada {puntos:?} no siembra nada ni mueve niveles"
        );
    }
    let mu = base
        .get("DEAD_CANDIDATE")
        .cloned()
        .unwrap_or_default();
    assert!(
        mu.contains("paq/enchufe.py:5:PLUGIN_ENTRY"),
        "sin declaración válida el punto de carga sigue DEAD, DEAD trae {mu:?}"
    );
}
