//! T-RUST-19GP retorno 2 (punto 1): los imports Python planos o dentro
//! de una función sirven solo para `file_refs`; con ellos o sin ellos
//! el resto del grafo (aristas, pesos, motivos, usos) es idéntico. Un
//! import local en `pk/__init__.py` no reexporta `marca` del módulo.

mod common;
use common::*;

use mcview_graph::build;
use std::collections::BTreeSet;

fn ficheros() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "pk/__init__.py",
            "def ayuda():\n    from .ajustes import marca\n    return marca()\n",
        ),
        ("pk/ajustes.py", "def marca():\n    return 1\n"),
        ("pk/util.py", "def limpia():\n    return 1\n"),
        (
            "pk/usa_local.py",
            "def envoltura():\n    from pk.util import limpia\n    return limpia()\n",
        ),
        ("otro/homo.py", "def marca():\n    return 2\n"),
        (
            "usa_pk.py",
            "from pk import marca\n\ndef usa():\n    return marca()\n",
        ),
        (
            "usa_plano.py",
            "def usa_plano():\n    import pk.ajustes\n    return pk.ajustes.marca()\n",
        ),
    ]
}

fn id_de(g: &mcview_graph::Graph, archivo: &str, nombre: &str) -> String {
    let mut v: Vec<&mcview_graph::Symbol> = g
        .symbols
        .values()
        .filter(|s| s.file == archivo && s.name == nombre)
        .collect();
    v.sort_by_key(|s| s.line);
    v.first()
        .map(|s| s.id())
        .unwrap_or_else(|| panic!("{archivo} no define {nombre}"))
}

#[test]
fn los_imports_de_fichero_no_tocan_el_grafo() {
    let hechos = hechos_python(ficheros());
    let cfg = config_python();
    let con = build(&hechos, &cfg);

    // Sirven para la ficha sin definiciones: destino por archivo.
    let ajustes = "pk/ajustes.py".to_owned();
    assert!(
        con.file_refs
            .get("pk/__init__.py")
            .is_some_and(|d| d.contains(&ajustes)),
        "el import local lleva a ajustes en file_refs: {:?}",
        con.file_refs
    );
    assert!(
        con.file_refs
            .get("usa_plano.py")
            .is_some_and(|d| d.contains(&ajustes)),
        "el import plano lleva a ajustes en file_refs: {:?}",
        con.file_refs
    );

    // Sin las entradas nuevas el grafo sale igual (hoy).
    let mut sin_hechos = hechos.clone();
    for f in sin_hechos.values_mut() {
        f.py_imports.retain(|p| !p.local.is_empty());
        f.file_imports.clear();
    }
    let sin = build(&sin_hechos, &cfg);
    assert_eq!(con.edges, sin.edges, "aristas");
    assert_eq!(con.strong_edges, sin.strong_edges, "aristas firmes");
    assert_eq!(con.weights, sin.weights, "pesos");
    assert_eq!(con.call_order, sin.call_order, "orden de llamada");
    assert_eq!(con.call_sites, sin.call_sites, "motivos de llamada");
    assert_eq!(con.marked_sites, sin.marked_sites, "usos marcados");
    assert_eq!(con.via_uses, sin.via_uses, "usos indirectos");
    assert_eq!(con.reasons, sin.reasons, "motivos de raíz");
    assert_eq!(con.levels(), sin.levels(), "niveles");

    // El import local de `ayuda` sí resuelve su propio sitio, pero no
    // vuelve firme el `marca()` de quien importa desde `pk`.
    let marca = id_de(&con, "pk/ajustes.py", "marca");
    let ayuda = id_de(&con, "pk/__init__.py", "ayuda");
    let usa = id_de(&con, "usa_pk.py", "usa");
    let firmes_ayuda: BTreeSet<String> = con
        .strong_edges
        .get(&ayuda)
        .cloned()
        .unwrap_or_default();
    assert!(
        firmes_ayuda.contains(&marca),
        "ayuda -> marca firme: {firmes_ayuda:?}"
    );
    let firmes_usa: BTreeSet<String> = con.strong_edges.get(&usa).cloned().unwrap_or_default();
    assert!(
        !firmes_usa.contains(&marca),
        "usa no enlaza firme por un import local ajeno: {firmes_usa:?}"
    );

    // El sitio del import local llega como hoy: único nombre, sin la
    // prueba de import que le daría la entrada nueva como reexporte.
    let limpia = id_de(&con, "pk/util.py", "limpia");
    let envoltura = id_de(&con, "pk/usa_local.py", "envoltura");
    let sitios = &con.call_sites[&envoltura];
    assert!(
        sitios.iter().any(|s| s.targets.contains(&limpia)),
        "envoltura llega a limpia: {sitios:?}"
    );
    assert!(
        sitios
            .iter()
            .any(|s| s.proof.as_deref() == Some("imp|pk.util|limpia|limpia")),
        "con la prueba de su import, sin inventar otra: {sitios:?}"
    );
}
