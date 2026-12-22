//! Go extraction (T-RUST-19AL): the ticket's synthetic locks.

use mcview_extract::{extract_file, extract_go, extract_go_for_path, language_for_path};
use std::path::Path;

const METODOS: &str = r#"package server

func Serve(addr string) error {
	return nil
}

func (s *Server) Start() error {
	return nil
}

func (s Server) Addr() string {
	return ""
}
"#;

const TIPOS: &str = r#"package server

type Server struct {
	Name string
}

type Handler interface {
	Serve()
}

type ID = string

const DefaultPort = 8080

var Count int
"#;

const IMPORTS: &str = r#"package server

import (
	f "fmt"
	. "strings"
	_ "embed"
	"os"
)

func Show() string {
	f.Println(ToUpper(os.Getenv("X")))
	return ""
}
"#;

#[test]
fn go_funcion_y_metodos_con_dueno() {
    // Candado (a): función, método con receptor puntero y método con
    // receptor por valor ⇒ los tres símbolos salen con su tipo dueño.
    let facts = extract_go(METODOS).expect("go extrae");
    let nombres: Vec<&str> = facts.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(nombres, vec!["Serve", "Start", "Addr"], "símbolos: {nombres:?}");
    assert!(
        facts.symbols.iter().all(|s| s.kind == "function"),
        "todo es function"
    );
    let duenos: Vec<(&str, &str)> = facts
        .method_owners
        .iter()
        .map(|m| (m.name.as_str(), m.owner.as_str()))
        .collect();
    assert_eq!(
        duenos,
        vec![("Start", "Server"), ("Addr", "Server")],
        "dueños: {duenos:?}"
    );
    // Exportado en Go: empieza con mayúscula.
    assert!(facts.named_exports.contains(&"Serve".to_string()));
    assert!(facts.named_exports.contains(&"Start".to_string()));
    assert!(!facts.named_exports.contains(&"go".to_string()));
}

#[test]
fn go_tipos_constantes_y_variables() {
    let facts = extract_go(TIPOS).expect("go extrae");
    let tipos: Vec<(&str, &str)> = facts
        .symbols
        .iter()
        .map(|s| (s.name.as_str(), s.kind.as_str()))
        .collect();
    assert_eq!(
        tipos,
        vec![
            ("Server", "type"),
            ("Handler", "type"),
            ("ID", "type"),
            ("DefaultPort", "type"),
            ("Count", "type"),
        ],
        "tipos: {tipos:?}"
    );
    for n in ["Server", "Handler", "ID", "DefaultPort", "Count"] {
        assert!(facts.named_exports.contains(&n.to_string()), "exporta {n}");
    }
}

#[test]
fn go_imports_con_alias_punto_y_guion() {
    // Candado (b): alias, punto y guion bajo bien registrados.
    let facts = extract_go(IMPORTS).expect("go extrae");
    assert_eq!(facts.alias.get("f"), Some(&"fmt".to_string()), "alias: {:?}", facts.alias);
    assert!(!facts.alias.contains_key("."), "el punto no es rename");
    assert!(!facts.alias.contains_key("_"), "el guion no es rename");
    let enlace = |l: &str| facts.imports.get(l).map(|e| (e.imported.as_str(), e.spec.as_str()));
    assert_eq!(enlace("f"), Some(("fmt", "fmt")), "alias f");
    assert_eq!(enlace("."), Some((".", "strings")), "punto");
    assert_eq!(enlace("_"), Some(("_", "embed")), "guion");
    assert_eq!(enlace("os"), Some(("os", "os")), "directo");
    // Llamadas: `f.Println` y `os.Args` son selector con ruta escrita;
    // `ToUpper` (punto-import) es léxica.
    let sitios: Vec<(&str, &str)> = facts
        .ref_sites
        .iter()
        .map(|r| (r.name.as_str(), r.path.as_str()))
        .collect();
    assert!(
        sitios.contains(&("Println", "f.Println")),
        "pkg.F: {sitios:?}"
    );
    assert!(sitios.contains(&("Getenv", "os.Getenv")), "x.M: {sitios:?}");
    assert!(
        sitios.iter().any(|(n, p)| *n == "ToUpper" && p.is_empty()),
        "punto-import léxico: {sitios:?}"
    );
    // Esqueleto del cuerpo para duplicados/homónimos, como los otros.
    let show = facts.skeletons.iter().find(|s| s.name == "Show").expect("skeleton Show");
    assert!(show.skeleton.as_ref().is_some_and(|s| !s.is_empty()), "skeleton con cuerpo");
}

#[test]
fn go_irrompible_no_aborta() {
    // Candado (c): un archivo que no parsea no aborta la corrida.
    let facts = extract_go("package broken\nfunc (\n").expect("siempre Some");
    assert!(facts.symbols.is_empty(), "sin símbolos, sin pánico");
    let via_path = extract_file(Path::new("roto.go"), "package broken\nfunc (\n")
        .expect("la fila go despacha");
    assert!(via_path.symbols.is_empty());
}

#[test]
fn go_fila_registrada() {
    let lang = language_for_path(Path::new("srv/main.go")).expect("go registrado");
    assert_eq!(lang.id, "go");
    assert_eq!(lang.extensions, &[".go"]);
    assert_eq!(
        mcview_extract::GO_EXTENSIONS,
        &[".go"],
        "const de extensiones"
    );
}

#[test]
fn go_paquete_viaja_en_module() {
    // T-RUST-19AM: el paquete del archivo viaja en `module` para que el
    // grafo resuelva por paquete sin releer la fuente.
    let facts = extract_go(METODOS).expect("go extrae");
    assert!(
        facts.symbols.iter().all(|s| s.module == "server"),
        "todo símbolo con su paquete: {:?}",
        facts.symbols.iter().map(|s| &s.module).collect::<Vec<_>>()
    );
    let facts = extract_go("package main\n\nfunc main() {}\n").expect("go extrae");
    assert_eq!(facts.symbols[0].module, "main");
}

#[test]
fn go_funcion_como_valor_es_sitio() {
    // T-RUST-19AM: `h` y `less` pasadas como valor cuentan como uso.
    let src = "package server\n\nimport \"net/http\"\n\nfunc h(w http.ResponseWriter, r *http.Request) {}\n\nfunc less(a, b int) bool { return a < b }\n\nfunc Setup(mux *http.ServeMux, xs []int) {\n\thttp.HandleFunc(\"/\", h)\n\t_ = xs\n}\npackage red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";
    let facts = extract_go(src).expect("go extrae");
    let nombres: Vec<&str> = facts
        .ref_sites
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert!(nombres.contains(&"h"), "h como valor: {nombres:?}");
    assert!(
        facts
            .ref_sites
            .iter()
            .any(|r| r.name == "h" && r.lexico && r.path.is_empty()),
        "h viaja léxica: {nombres:?}"
    );
}

// Candados T-RUST-19AN: condiciones de plataforma Go. Cada caso afirma
// sobre las `cfg_conds` extraídas (transporte `cfg` compartido con
// Rust), sin nombres de repos.

const GO_DIAL: &str = "package red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";

fn cfgs_de(facts: &mcview_facts::FileFacts, nombre: &str) -> Vec<String> {
    let mut out: Vec<String> = facts
        .cfg_conds
        .iter()
        .filter(|c| c.name == nombre)
        .map(|c| c.cfg.clone())
        .collect();
    out.sort();
    out
}

#[test]
fn go_sufijo_goos_da_target_os() {
    // (a) `f_linux.go` condiciona `target_os = "linux"`.
    let facts = extract_go_for_path("pkg/f_linux.go", GO_DIAL).expect("go extrae");
    assert_eq!(
        cfgs_de(&facts, "dial"),
        vec!["target_os = \"linux\"".to_owned()],
        "sufijo linux: {:?}",
        facts.cfg_conds
    );
}

#[test]
fn go_sufijo_goos_goarch_da_os_y_arch() {
    // `f_windows_amd64.go` condiciona SO y arquitectura.
    let facts = extract_go_for_path("pkg/f_windows_amd64.go", GO_DIAL).expect("go extrae");
    assert_eq!(
        cfgs_de(&facts, "dial"),
        vec![
            "target_arch = \"amd64\"".to_owned(),
            "target_os = \"windows\"".to_owned()
        ],
        "sufijo doble: {:?}",
        facts.cfg_conds
    );
}

#[test]
fn go_sin_sufijo_ni_tags_no_condiciona() {
    // Sin plataforma, vacío como antes (la copia libre sigue divergente).
    let facts = extract_go_for_path("pkg/f.go", GO_DIAL).expect("go extrae");
    assert!(facts.cfg_conds.is_empty(), "sin condición: {:?}", facts.cfg_conds);
    let facts = extract_go(GO_DIAL).expect("go extrae");
    assert!(facts.cfg_conds.is_empty(), "sin ruta tampoco: {:?}", facts.cfg_conds);
}

#[test]
fn go_sufijo_test_no_es_plataforma() {
    // `_test.go` solo marca tests, no plataforma.
    let facts = extract_go_for_path("pkg/f_test.go", GO_DIAL).expect("go extrae");
    assert!(facts.cfg_conds.is_empty(), "test no condiciona: {:?}", facts.cfg_conds);
    // …pero antes de `_test` el sufijo sí cuenta.
    let facts = extract_go_for_path("pkg/f_linux_test.go", GO_DIAL).expect("go extrae");
    assert_eq!(
        cfgs_de(&facts, "dial"),
        vec!["target_os = \"linux\"".to_owned()],
        "linux_test: {:?}",
        facts.cfg_conds
    );
}

#[test]
fn go_build_tag_da_target_os() {
    // (b) `//go:build linux` condiciona `target_os = "linux"`.
    let src = "//go:build linux\n\npackage red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";
    let facts = extract_go(src).expect("go extrae");
    assert_eq!(
        cfgs_de(&facts, "dial"),
        vec!["target_os = \"linux\"".to_owned()],
        "go:build: {:?}",
        facts.cfg_conds
    );
}

#[test]
fn go_build_tag_vieja_da_target_os() {
    // `// +build windows` (sintaxis vieja) también condiciona.
    let src = "// +build windows\n\npackage red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";
    let facts = extract_go(src).expect("go extrae");
    assert_eq!(
        cfgs_de(&facts, "dial"),
        vec!["target_os = \"windows\"".to_owned()],
        "+build: {:?}",
        facts.cfg_conds
    );
}

#[test]
fn go_build_expr_and_or_not() {
    // `&&`/`||`/`!` traducen a `all`/`any`/`not` del esquema cfg.
    let src = "//go:build linux && amd64\n\npackage red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";
    let facts = extract_go(src).expect("go extrae");
    assert_eq!(
        cfgs_de(&facts, "dial"),
        vec!["all(target_os = \"linux\", target_arch = \"amd64\")".to_owned()],
        "and: {:?}",
        facts.cfg_conds
    );
    let src = "//go:build linux || darwin\n\npackage red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";
    let facts = extract_go(src).expect("go extrae");
    assert_eq!(
        cfgs_de(&facts, "dial"),
        vec!["any(target_os = \"linux\", target_os = \"darwin\")".to_owned()],
        "or: {:?}",
        facts.cfg_conds
    );
    let src = "//go:build !windows\n\npackage red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";
    let facts = extract_go(src).expect("go extrae");
    assert_eq!(
        cfgs_de(&facts, "dial"),
        vec!["not(target_os = \"windows\")".to_owned()],
        "not: {:?}",
        facts.cfg_conds
    );
}

#[test]
fn go_build_sin_plataforma_no_condiciona() {
    // `go1.21` no es plataforma: no demuestra nada (jamás un clon oculto).
    let src = "//go:build go1.21\n\npackage red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";
    let facts = extract_go(src).expect("go extrae");
    assert!(facts.cfg_conds.is_empty(), "go1.21: {:?}", facts.cfg_conds);
    // En OR, lo desconocido anula la línea (podría cubrirlo todo).
    let src = "//go:build linux || go1.21\n\npackage red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";
    let facts = extract_go(src).expect("go extrae");
    assert!(facts.cfg_conds.is_empty(), "or con desconocido: {:?}", facts.cfg_conds);
}

#[test]
fn go_sufijo_y_tag_se_suman() {
    // Sufijo y tag son condiciones necesarias a la vez: viajan las dos.
    let src = "//go:build amd64\n\npackage red\n\nfunc dial() string {\n\treturn \"tcp\"\n}\n";
    let facts = extract_go_for_path("pkg/f_linux.go", src).expect("go extrae");
    assert_eq!(
        cfgs_de(&facts, "dial"),
        vec![
            "target_arch = \"amd64\"".to_owned(),
            "target_os = \"linux\"".to_owned()
        ],
        "sufijo + tag: {:?}",
        facts.cfg_conds
    );
}

// T-RUST-19DU: un `//go:build` con texto no ASCII no puede cortar `&str`
// por byte. Cada relleno mide distinto (ñ 2 bytes, → 3, 😀 4). Una letra
// es una palabra desconocida: en conjunción se ignora y `linux` queda.
// Un símbolo es basura: no hay tokens y la expresión no demuestra nada.
#[test]
fn go_build_no_ascii_no_panica_19du() {
    for (relleno, esperado) in [
        ("ñ", vec!["target_os = \"linux\"".to_owned()]),
        ("→", vec![]),
        ("😀", vec![]),
    ] {
        let src = format!(
            "//go:build linux && {relleno}\n\npackage red\n\nfunc dial() string {{\n\treturn \"tcp\"\n}}\n"
        );
        let facts = extract_go(&src).expect("go extrae");
        assert_eq!(cfgs_de(&facts, "dial"), esperado, "{relleno}");
    }
}

#[test]
fn go_build_vieja_equivale_a_la_nueva() {
    // AUD-14: en `// +build` el espacio es OR y la coma es AND; cada línea da
    // las mismas condiciones que su `//go:build` equivalente.
    for (vieja, nueva, esperado) in [
        ("linux,cgo", "linux && cgo", vec!["target_os = \"linux\""]),
        ("linux cgo", "linux || cgo", vec![]),
        (
            "linux,amd64 darwin,!cgo",
            "(linux && amd64) || (darwin && !cgo)",
            vec!["any(all(target_os = \"linux\", target_arch = \"amd64\"), target_os = \"darwin\")"],
        ),
        ("linux,", "", vec![]),
    ] {
        let conds = |tag: String| {
            let src = format!("{tag}\n\npackage red\n\nfunc dial() string {{\n\treturn \"tcp\"\n}}\n");
            cfgs_de(&extract_go(&src).expect("go extrae"), "dial")
        };
        assert_eq!(conds(format!("// +build {vieja}")), esperado, "+build {vieja}");
        assert_eq!(conds(format!("//go:build {nueva}")), esperado, "go:build {nueva}");
    }
}

#[test]
fn go_branches_nombran_el_if_y_su_brazo() {
    // AUD-14: `<línea del if>#si|no` sobre las líneas de cada brazo, como la
    // fila Python; dos `if` independientes no comparten condicional y el
    // `for` no es una bifurcación.
    let src = "package p\n\nfunc f() {\n\tif a() {\n\t\tb()\n\t} else if c() {\n\t\td()\n\t} else {\n\t\te()\n\t}\n\tif g() {\n\t\th()\n\t}\n\tfor i() {\n\t\tj()\n\t}\n}\n";
    let marcas: Vec<(u32, String)> = extract_go(src)
        .expect("go extrae")
        .branches
        .into_iter()
        .map(|b| (b.line, b.mark))
        .collect();
    let want: Vec<(u32, String)> = [
        (5, "4#si"),
        (6, "4#no"),
        (7, "6#si"),
        (8, "4#no"),
        (9, "6#no"),
        (10, "4#no"),
        (12, "11#si"),
    ]
    .map(|(l, m)| (l, m.to_owned()))
    .to_vec();
    assert_eq!(marcas, want);
}
