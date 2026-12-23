//! Candado T-RUST-19DU (nivel grafo): texto no ASCII en Go da las mismas
//! vistas que su versión ASCII y un archivo cortado no bota el proceso.
//! Fixture sintético con nombres inventados, armado con el extractor real.

mod common;
use common::*;

use std::collections::BTreeMap;
use std::path::Path;

use mcview_graph::build;

fn config_go(root: &Path) -> mcview_facts::Config {
    let mut cfg = config(vec![]);
    cfg.language = "go".to_owned();
    cfg.root = root.to_path_buf();
    cfg.product_dirs = vec!["".to_owned()];
    cfg
}

fn escribir(dir: &Path, ficheros: &[(&str, &str)]) {
    for (rel, src) in ficheros {
        let ruta = dir.join(rel);
        std::fs::create_dir_all(ruta.parent().expect("padre")).expect("dirs");
        std::fs::write(&ruta, src).expect("fixture");
    }
}

fn armar(dir: &Path, ficheros: &[(&str, &str)]) -> mcview_graph::Graph {
    let mut hechos: BTreeMap<String, mcview_facts::FileFacts> = BTreeMap::new();
    for (rel, src) in ficheros {
        let f = mcview_extract::extract_go(src)
            .unwrap_or_else(|| panic!("{rel}: el extractor no dio hechos"));
        hechos.insert((*rel).to_owned(), f);
    }
    build(&hechos, &config_go(dir))
}

const A_ASCII: &str = r#"package a

// comentario normal
type T struct {
	X int `json:"tag"`
}

type I interface {
	Hola() string // comentario
	Chao() int
}

func F() string { return "texto" }
"#;

const A_UNICODE: &str = r#"package a

// comentario año – «comillas» 😀
type T struct {
	X int `json:"tag-año"`
}

type I interface {
	Hola() string // comentario ñandú
	Chao() int
}

func F() string { return "texto año 😀" }
"#;

const B_ASCII: &str = r#"package a

// comentario
type B struct{ Y }

type J interface {
	Metodo() string // comentario
}

type K struct{}

func (k K) Metodo() string { return "" }
"#;

const B_UNICODE: &str = r#"package a

// ñ pegada a las palabras: ñstruct structñ ñinterface interfaceñ
type B struct{ Y }

type J interface {
	Metodo() string // método con tilde: ñ
}

type K struct{}

func (k K) Metodo() string { return "año" }
"#;

/// Archivo cortado a la mitad: `struct` sin llave de cierre.
const CORTADO_ASCII: &str = r#"package a

// normal
type Cortado struct {
	Z int `json:"tag"`
"#;

/// Archivo cortado a la mitad: `struct` e `interface` sin llave de cierre.
const CORTADO: &str = r#"package a

// año 😀
type Cortado struct {
	Z int `json:"ñ"`
"#;

fn dir_de(nombre: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-go-19du-{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("tempdir");
    dir
}

#[test]
fn go_no_ascii_mismas_vistas_y_cortado_sin_panico_19du() {
    let ascii = [
        ("a.go", A_ASCII),
        ("b.go", B_ASCII),
        ("c.go", CORTADO_ASCII),
    ];
    let unicode = [("a.go", A_UNICODE), ("b.go", B_UNICODE), ("c.go", CORTADO)];

    let dir_a = dir_de("ascii");
    let dir_u = dir_de("unicode");
    escribir(&dir_a, &ascii);
    escribir(&dir_u, &unicode);
    let g = armar(&dir_a, &ascii);
    // No bota con el archivo cortado ni con los caracteres de 2, 3 y 4 bytes.
    let gu = armar(&dir_u, &unicode);

    // Mismas vistas salvo el texto: los ids, aristas, pesos y niveles no
    // dependen del contenido de comentarios, cadenas ni tags.
    assert_eq!(g.symbols, gu.symbols, "símbolos");
    assert_eq!(g.by_name, gu.by_name, "por nombre");
    assert_eq!(g.edges, gu.edges, "aristas");
    assert_eq!(g.strong_edges, gu.strong_edges, "aristas fuertes");
    assert_eq!(g.weights, gu.weights, "pesos");
    assert_eq!(g.levels(), gu.levels(), "niveles");
    assert_eq!(g.roots_by_reason, gu.roots_by_reason, "raíces por razón");
    assert_eq!(g.roots, gu.roots, "raíces");
    assert_eq!(g.product_roots, gu.product_roots, "raíces de producto");

    // El interface del archivo cortado no aporta cuerpo, pero el que sí
    // cierra sigue declarando su método: K.Metodo vive por interfaz.
    let por_interfaz = gu
        .roots_by_reason
        .get("go_interface")
        .cloned()
        .unwrap_or_default();
    assert!(
        por_interfaz.iter().any(|id| id.ends_with(":Metodo")),
        "el interface cerrado conserva su método: {por_interfaz:?}"
    );

    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_u);
}
