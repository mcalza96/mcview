//! Go extraction (T-RUST-19AL): the ticket's synthetic locks.

mod common;
use common::sites_named;
use mcview_extract::{extract_for_path, extract_go, extract_go_for_path, language_for_path};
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
    let via_path = extract_for_path("roto.go", "package broken\nfunc (\n")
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
fn go_plus_build_dos_lineas_exigen_ambas() {
    // #325: dos líneas `// +build` se cumplen a la vez, igual que su
    // `//go:build` con `&&`; una línea sin plataforma no anula a la otra.
    let conds = |tag: String| {
        let src = format!("{tag}\n\npackage red\n\nfunc dial() string {{\n\treturn \"tcp\"\n}}\n");
        cfgs_de(&extract_go(&src).expect("go extrae"), "dial")
    };
    let esperado = vec!["all(target_os = \"linux\", target_arch = \"amd64\")".to_owned()];
    assert_eq!(
        conds("// +build linux\n// +build amd64".to_owned()),
        esperado,
        "dos líneas +build"
    );
    assert_eq!(
        conds("//go:build linux && amd64".to_owned()),
        esperado,
        "equivalente go:build"
    );
    assert_eq!(
        conds("// +build cgo\n// +build linux".to_owned()),
        vec!["target_os = \"linux\"".to_owned()],
        "línea cgo no anula a linux"
    );
    assert_eq!(
        conds("// +build linux,\n// +build amd64".to_owned()),
        vec!["target_arch = \"amd64\"".to_owned()],
        "línea mal escrita no anula a amd64"
    );
}

#[test]
fn go_build_negacion_solo_si_completa() {
    // #326: una negación vale solo si lo negado se entendió completo.
    // Si dentro se descartó un término (`cgo`), la negación no
    // demuestra nada; fuera de la negación el descarte sigue como hoy.
    let conds = |expr: &str| {
        let src = format!("//go:build {expr}\n\npackage red\n\nfunc dial() string {{\n\treturn \"tcp\"\n}}\n");
        cfgs_de(&extract_go(&src).expect("go extrae"), "dial")
    };
    for (expr, esperado) in [
        ("!(linux && cgo)", vec![]),
        ("!(linux || cgo)", vec![]),
        ("!(!(linux && cgo))", vec![]),
        ("!cgo", vec![]),
        ("!linux", vec!["not(target_os = \"linux\")".to_owned()]),
        (
            "!(linux && amd64)",
            vec!["not(all(target_os = \"linux\", target_arch = \"amd64\"))".to_owned()],
        ),
        (
            "!!linux",
            vec!["not(not(target_os = \"linux\"))".to_owned()],
        ),
        ("linux && cgo", vec!["target_os = \"linux\"".to_owned()]),
        (
            "!(linux && cgo) && amd64",
            vec!["target_arch = \"amd64\"".to_owned()],
        ),
    ] {
        assert_eq!(conds(expr), esperado, "go:build {expr}");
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

// Candados T-ONB-02: un tipo, una constante o una variable usados de
// cualquier forma cuentan como uso, no solo las llamadas. Cada forma
// usa su propio nombre para que la aserción diga cuál faltó.

const FORMAS_DE_TIPO: &str = r#"package demo

import srv "example.com/m/srv"

type EnFirma struct{}
type EnCampo struct{}
type EnLiteral struct{}
type EnConversion struct{}
type EnAsercion struct{}
type EnSwitch struct{}
type EnSwitchPuntero struct{}
type EnArgumento struct{}
type EnRestriccion interface{ Marcado() }
type EmbebidaDesnuda struct{}
type EmbebidaPuntero struct{}

type Caja[T any] struct{ valor T }

type Contenedora struct {
	campo EnCampo
	EmbebidaDesnuda
	*EmbebidaPuntero
	srv.Remota
}

func devuelveFirma(e EnFirma) EnFirma { return e }

func convierte(x int) {
	_ = EnConversion(x)
}

func afirma(x any) {
	_ = x.(EnAsercion)
}

func interruptor(x any) {
	switch v := x.(type) {
	case EnSwitch:
		_ = v
	case *EnSwitchPuntero:
		_ = v
	default:
	}
}

func conArgumento(c Caja[EnArgumento]) {}

func restringida[T EnRestriccion](v T) EnRestriccion { return v }

var completo = EnLiteral{}
var listaCompleta = []EnLiteral{{}}
"#;

#[test]
fn go_tipo_en_firma_campo_y_literal_es_uso() {
    let facts = extract_go(FORMAS_DE_TIPO).expect("go extrae");
    // Firma: parámetro y resultado.
    let en_firma = sites_named(&facts, "EnFirma");
    assert_eq!(en_firma.len(), 2, "EnFirma en firma: {:?}", facts.ref_sites);
    assert!(en_firma.iter().all(|s| s.lexico && s.path.is_empty()));
    // Campo de struct.
    assert_eq!(sites_named(&facts, "EnCampo").len(), 1, "EnCampo en campo");
    // Literales compuestos: directo y como elemento de slice.
    assert_eq!(
        sites_named(&facts, "EnLiteral").len(),
        2,
        "EnLiteral en literales"
    );
}

#[test]
fn go_tipo_en_conversion_asercion_y_switch_es_uso() {
    let facts = extract_go(FORMAS_DE_TIPO).expect("go extrae");
    assert_eq!(
        sites_named(&facts, "EnConversion").len(),
        1,
        "EnConversion en conversión"
    );
    assert_eq!(
        sites_named(&facts, "EnAsercion").len(),
        1,
        "EnAsercion en aserción"
    );
    assert_eq!(
        sites_named(&facts, "EnSwitch").len(),
        1,
        "EnSwitch en switch de tipo"
    );
    assert_eq!(
        sites_named(&facts, "EnSwitchPuntero").len(),
        1,
        "EnSwitchPuntero en switch de tipo"
    );
}

#[test]
fn go_tipo_en_parametros_de_tipo_es_uso() {
    let facts = extract_go(FORMAS_DE_TIPO).expect("go extrae");
    // Argumento de tipo: Caja[EnArgumento].
    assert_eq!(
        sites_named(&facts, "EnArgumento").len(),
        1,
        "EnArgumento como argumento de tipo"
    );
    // Restricción de un parámetro de tipo.
    assert_eq!(
        sites_named(&facts, "EnRestriccion").len(),
        2,
        "EnRestriccion como restricción y resultado"
    );
    // El parámetro de tipo T no es un símbolo del paquete: su nombre
    // como tipo de parámetro o resultado está tapado por él mismo.
    assert!(sites_named(&facts, "T").is_empty(), "T es parámetro de tipo");
}

#[test]
fn go_tipo_embebido_es_uso() {
    let facts = extract_go(FORMAS_DE_TIPO).expect("go extrae");
    assert_eq!(
        sites_named(&facts, "EmbebidaDesnuda").len(),
        1,
        "embebida directa"
    );
    assert_eq!(
        sites_named(&facts, "EmbebidaPuntero").len(),
        1,
        "embebida puntero"
    );
    // Embebida calificada: viaja como miembro del paquete importado.
    let remota = sites_named(&facts, "Remota");
    assert_eq!(remota.len(), 1, "embebida calificada: {:?}", facts.ref_sites);
    assert!(!remota[0].lexico && remota[0].path == "srv.Remota");
    assert!(sites_named(&facts, "srv").is_empty(), "srv es calificador");
}

#[test]
fn go_constante_y_variable_en_expresion_es_uso() {
    let src = r#"package demo

import srv "example.com/m/srv"

const LimiteO = 3
const OtroLimite = LimiteO + 1

type PatronO struct{}

var patronO = PatronO{}
var destinoO = "x"

func uso() int {
	_ = LimiteO * 2
	var arreglo [LimiteO]int
	_ = arreglo
	destinoO = "y"
	_ = destinoO
	_ = srv.ConstanteO
	_ = srv.VariableO
	patronO.Buscar()
	return OtroLimite
}
"#;
    let facts = extract_go(src).expect("go extrae");
    // Constante del paquete en expresiones: inicializador de otra
    // constante, multiplicación, longitud de arreglo y retorno.
    let limite = sites_named(&facts, "LimiteO");
    assert!(limite.len() >= 3, "LimiteO usada: {:?}", facts.ref_sites);
    assert!(limite.iter().all(|s| s.lexico));
    assert_eq!(sites_named(&facts, "OtroLimite").len(), 1, "OtroLimite");
    // Variable del paquete asignada y leída.
    assert_eq!(sites_named(&facts, "destinoO").len(), 2, "destinoO");
    // Receptor de una llamada: la variable es el sitio léxico y el
    // método el selector, como siempre.
    assert_eq!(sites_named(&facts, "patronO").len(), 1, "patronO receptor");
    let buscar = sites_named(&facts, "Buscar");
    assert_eq!(buscar.len(), 1, "Buscar selector");
    assert!(!buscar[0].lexico && buscar[0].path == "patronO.Buscar");
    // Calificadas en cualquier expresión, no solo llamadas.
    for (nombre, camino) in [("ConstanteO", "srv.ConstanteO"), ("VariableO", "srv.VariableO")] {
        let sitios = sites_named(&facts, nombre);
        assert_eq!(sitios.len(), 1, "{nombre} calificada");
        assert!(!sitios[0].lexico && sitios[0].path == camino, "{nombre}");
    }
}

#[test]
fn go_declaracion_propia_no_es_uso() {
    let src = "package demo\n\ntype SoloDeclarada struct{}\n\nconst NuncaUsada = 1\n\nvar NuncaDeclarada = 2\n\nfunc nuncaLlamada() {}\n";
    let facts = extract_go(src).expect("go extrae");
    for nombre in ["SoloDeclarada", "NuncaUsada", "NuncaDeclarada", "nuncaLlamada"] {
        assert!(
            sites_named(&facts, nombre).is_empty(),
            "{nombre} solo se declara: {:?}",
            facts.ref_sites
        );
    }
}

#[test]
fn go_clave_de_campo_en_literal_no_es_uso() {
    let src = "package demo\n\ntype ConClave struct { ValorClave int }\n\nfunc arma() ConClave {\n\treturn ConClave{ValorClave: 3}\n}\n";
    let facts = extract_go(src).expect("go extrae");
    assert!(sites_named(&facts, "ValorClave").is_empty(), "la clave no usa");
    assert_eq!(sites_named(&facts, "ConClave").len(), 2, "el tipo sí: firma y literal");
}

#[test]
fn go_tapado_por_parametro_local_y_tipo_no_es_uso() {
    let src = r#"package demo

type TapadoO struct{}

var valorTapado = 1

func conParametro(TapadoO TapadoO, valorTapado int) int {
	_ = TapadoO
	return valorTapado
}

func conLocal() int {
	TapadoO := TapadoO{}
	_ = TapadoO
	valorTapado := 2
	return valorTapado
}

func conTipoLocal() TapadoO {
	type TapadoO struct{ x int }
	_ = TapadoO{}
	return TapadoO{}
}

func libre() int {
	return valorTapado
}

func parDevuelto() (int, error) { return 1, nil }

func conRhsPropio() int {
	parDevuelto, err := parDevuelto()
	_ = err
	return parDevuelto
}
"#;
    let facts = extract_go(src).expect("go extrae");
    // TapadoO: el tipo del parámetro, el tipo de resultado libre y el
    // lado derecho del `:=` sí son uso (3): tipos y valores tienen
    // ámbitos separados, y el lado derecho se evalúa antes de ligar
    // el nombre nuevo. El cuerpo tapado por el parámetro, por el
    // local y por el tipo local de conTipoLocal no suma.
    let tapado = sites_named(&facts, "TapadoO");
    assert_eq!(tapado.len(), 3, "solo usos libres: {:?}", facts.ref_sites);
    // valorTapado: tapado por parámetro y por local; libre sí usa.
    let valor = sites_named(&facts, "valorTapado");
    assert_eq!(valor.len(), 1, "solo el uso libre: {:?}", facts.ref_sites);
    // El lado derecho de su propio `:=` no está tapado por él:
    // `parDevuelto, err := parDevuelto()` sí usa la función, y el
    // retorno posterior ya es la variable local.
    assert_eq!(
        sites_named(&facts, "parDevuelto").len(),
        1,
        "solo el lado derecho: {:?}",
        facts.ref_sites
    );
}

#[test]
fn go_predeclarado_no_es_uso() {
    let src = "package demo\n\nfunc f(x any) int {\n\ts := string(rune(65))\n\t_ = x.(string)\n\tif s == \"\" || len(s) == len(nil) {\n\t\treturn 0\n\t}\n\treturn int(len(s))\n}\n";
    let facts = extract_go(src).expect("go extrae");
    for nombre in ["string", "rune", "any", "int", "len", "nil"] {
        assert!(
            sites_named(&facts, nombre).is_empty(),
            "{nombre} es predeclarado: {:?}",
            facts.ref_sites
        );
    }
}

#[test]
fn go_valor_de_metodo_sin_llamar_no_es_sitio() {
    // T-ONB-02, punto 4: el valor de método devuelto (la función de
    // limpieza que retorna un constructor) no es llamada ni argumento
    // de llamada: queda fuera aquí y se reporta aparte.
    let src = "package demo\n\ntype limpiador struct{}\n\nfunc (p *limpiador) apagar() {}\n\nfunc abre() (*limpiador, func()) {\n\tp := &limpiador{}\n\treturn p, p.apagar\n}\n\nfunc cierra(p *limpiador) {\n\tp.apagar()\n}\n";
    let facts = extract_go(src).expect("go extrae");
    let apagar = sites_named(&facts, "apagar");
    assert_eq!(apagar.len(), 1, "solo la llamada: {:?}", facts.ref_sites);
    assert!(!apagar[0].lexico && apagar[0].path == "p.apagar");
}

#[test]
fn go_tabla_grande_sitios_completos() {
    // Devolución 1 de T-ONB-02: una tabla de 20.000 filas debe salir
    // completa (el tiempo se mide en el reporte, sin cota aquí).
    const FILAS: usize = 20_000;
    let mut src =
        String::from("package grande\n\ntype P struct{ a int }\n\nconst K = 1\n\nvar T = []P{\n");
    for _ in 0..FILAS {
        src.push_str("P{K},\n");
    }
    src.push_str("}\n");
    let facts = extract_go(&src).expect("go extrae");
    // El `P` de `[]P` más el de cada fila; el `K` de cada fila.
    assert_eq!(sites_named(&facts, "P").len(), FILAS + 1, "P completo");
    assert_eq!(sites_named(&facts, "K").len(), FILAS, "K completo");
    assert_eq!(facts.ref_sites.len(), 2 * FILAS + 1, "sitios totales");
}

#[test]
fn go_suma_larga_sitios_completos() {
    // Cada término anida la expresión un nivel más: la pila de
    // ancestros no puede copiarse por nombre (5.000 usaban 600 MB).
    const TERMINOS: usize = 5_000;
    let src = format!(
        "package grande\n\nconst K = 1\n\nvar T = K{}\n",
        " + K".repeat(TERMINOS)
    );
    let facts = extract_go(&src).expect("go extrae");
    assert_eq!(sites_named(&facts, "K").len(), TERMINOS + 1);
}

#[test]
fn go_range_sobre_un_miembro_del_paquete_homonimo() {
    // El lado derecho del `range` se evalúa antes de ligar `srv`: ahí
    // `srv` es todavía el paquete importado.
    let src = "package demo\n\nimport \"x/srv\"\n\nfunc f() {\n\tfor srv := range srv.Todos {\n\t\t_ = srv\n\t}\n}\n";
    let facts = extract_go(src).expect("go extrae");
    assert_eq!(sites_named(&facts, "Todos").len(), 1, "{:?}", facts.ref_sites);
}
