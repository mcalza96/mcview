//! Candados T-RUST-19FN: un paquete propio cuya entrada declarada
//! apunta a la salida compilada (`dist/…`, no versionada) se enlaza a
//! su fuente dentro del mismo paquete. Un test por punto y por
//! trampa del ticket, con un homónimo presente donde el destino debe
//! ser firme. Nombres sintéticos, rutas con `/`.

mod common;
use common::*;

use std::collections::BTreeSet;
use std::path::Path;

use mcview_graph::{build, Graph};

fn firmes(g: &Graph, dueno: &str) -> BTreeSet<String> {
    g.strong_edges.get(dueno).cloned().unwrap_or_default()
}

fn id_de(g: &Graph, archivo: &str, nombre: &str) -> String {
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

fn firme_a(g: &Graph, dueno: &str, destino: &str) {
    assert!(
        firmes(g, dueno).contains(destino),
        "debería ser firme {dueno} -> {destino}, firmes: {:?}",
        firmes(g, dueno)
    );
}

fn sin_firme_a(g: &Graph, dueno: &str, destino: &str) {
    assert!(
        !firmes(g, dueno).contains(destino),
        "no debería ser firme {dueno} -> {destino}, firmes: {:?}",
        firmes(g, dueno)
    );
}

fn grafo(dir: &Path, ficheros: Vec<(&str, &str)>) -> Graph {
    build(
        &hechos(ficheros.clone()),
        &config_en(dir, vec![("bin", vec!["src/usa.ts:2:usa".to_owned()])]),
    )
}

const IMPL: &str = "export function sello(x: any) { return x; }\n";
const HOMO: &str = "export function sello(x: any) { return x; }\n";
const USA: &str = "import { sello } from \"@m/dom/core\";\n\
                   export function usa(x: any) { return sello(x); }\n";

fn caso_fn(
    nom: &str,
    subrutas: Vec<(&str, &str)>,
    extra: Vec<(&str, &str)>,
    usa: &str,
) -> Graph {
    let dir = fixture(nom);
    let mut disco: Vec<(&str, &str)> = subrutas;
    disco.extend(extra.iter().copied());
    disco.push(("src/usa.ts", usa));
    for (rel, contenido) in &disco {
        let p = dir.0.join(rel);
        std::fs::create_dir_all(p.parent().expect("rel con padre")).expect("mkdir");
        std::fs::write(&p, contenido).expect("write");
    }
    let mut todos: Vec<(&str, &str)> = extra;
    todos.push(("src/usa.ts", usa));
    let g = grafo(&dir.0, todos);
    // El árbol en disco queda para la construcción; el Dir se suelta
    // al salir (tmp_test limpia con retardo, como en 19FJ).
    g
}

// Punto 1: `dist/core.js` → `src/core.*` (export principal).
#[test]
fn punto1_principal_dist_cae_a_src() {
    let g = caso_fn(
        "fn-p1-principal",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\".\":\"./dist/core.js\"}}\n",
        )],
        vec![
            ("packages/lib/src/core.ts", IMPL),
            ("otro/homo.ts", HOMO),
        ],
        "import { sello } from \"@m/dom\";\n\
         export function usa(x: any) { return sello(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/lib/src/core.ts", "sello"));
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
}

// Punto 1: subruta `exports` con salida `dist/` → `src/`.
#[test]
fn punto1_subruta_dist_cae_a_src() {
    let g = caso_fn(
        "fn-p1-subruta",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\".\":\"./src/index.ts\",\"./core\":\"./dist/core.js\"}}\n",
        )],
        vec![
            ("packages/lib/src/index.ts", "export const nada = 1;\n"),
            ("packages/lib/src/core.ts", IMPL),
            ("otro/homo.ts", HOMO),
        ],
        USA,
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/lib/src/core.ts", "sello"));
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
}

// Punto 1 con `*`: la subruta comodín también busca en `src/`.
#[test]
fn punto1_subruta_comodin_dist_cae_a_src() {
    let g = caso_fn(
        "fn-p1-comodin",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./*\":\"./dist/*.js\"}}\n",
        )],
        vec![
            ("packages/lib/src/core.ts", IMPL),
            ("otro/homo.ts", HOMO),
        ],
        USA,
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/lib/src/core.ts", "sello"));
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
}

// Punto 1, carpeta de salida/index: `src/core/index.*`.
#[test]
fn punto1_src_carpeta_index() {
    let g = caso_fn(
        "fn-p1-index",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./core\":\"./dist/core.js\"}}\n",
        )],
        vec![
            ("packages/lib/src/core/index.ts", IMPL),
            ("otro/homo.ts", HOMO),
        ],
        USA,
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/core/index.ts", "sello"),
    );
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
}

// Punto 1: más carpetas de salida — primero se conserva el resto
// (`src/esm/core.*` manda sobre `src/core.*`).
#[test]
fn punto1_conserva_resto_antes_de_quitar() {
    let g = caso_fn(
        "fn-p1-esm",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./core\":\"./dist/esm/core.js\"}}\n",
        )],
        vec![
            ("packages/lib/src/esm/core.ts", IMPL),
            ("packages/lib/src/core.ts", HOMO),
            ("otro/homo.ts", HOMO),
        ],
        USA,
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/esm/core.ts", "sello"),
    );
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/core.ts", "sello"),
    );
}

// Punto 1: sin `src/esm/core.*`, se quita la carpeta del frente
// (`dist/esm/core.js` → `src/core.*`).
#[test]
fn punto1_quita_carpeta_del_frente() {
    let g = caso_fn(
        "fn-p1-quita",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./core\":\"./dist/esm/core.js\"}}\n",
        )],
        vec![
            ("packages/lib/src/core.ts", IMPL),
            ("otro/homo.ts", HOMO),
        ],
        USA,
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/lib/src/core.ts", "sello"));
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
}

// Punto 1: las extensiones de salida del ticket se quitan igual.
#[test]
fn punto1_extensiones_de_salida() {
    for (salida, fuente) in [
        ("./dist/core.js", "core.ts"),
        ("./dist/core.mjs", "core.mts"),
        ("./dist/core.cjs", "core.cts"),
        ("./dist/core.d.ts", "core.ts"),
        ("./dist/core.d.mts", "core.ts"),
        ("./dist/core.d.cts", "core.ts"),
    ] {
        let nom = format!(
            "fn-p1-ext-{}",
            salida.replace(['/', '.'], "-")
        );
        let pkg = format!(
            "{{\"name\":\"@m/dom\",\"exports\":{{\".\":\"./src/index.ts\",\"./core\":\"{salida}\"}}}}\n"
        );
        let ruta_fuente = format!("packages/lib/src/{fuente}");
        let g = caso_fn(
            &nom,
            vec![
                ("packages/lib/package.json", pkg.as_str()),
                ("packages/lib/src/index.ts", "export const nada = 1;\n"),
            ],
            vec![(ruta_fuente.as_str(), IMPL), ("otro/homo.ts", HOMO)],
            USA,
        );
        let dueno = id_de(&g, "src/usa.ts", "usa");
        firme_a(&g, &dueno, &id_de(&g, &ruta_fuente, "sello"));
        sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
    }
}

// Punto 2: sin candidato directo, el único archivo bajo `src/` del
// paquete que termina en la misma cola.
#[test]
fn punto2_unico_bajo_src_con_misma_cola() {
    let g = caso_fn(
        "fn-p2-unico",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./control\":\"./dist/control.mjs\"}}\n",
        )],
        vec![
            ("packages/lib/src/exports/control.ts", IMPL),
            ("otro/homo.ts", HOMO),
        ],
        "import { sello } from \"@m/dom/control\";\n\
         export function usa(x: any) { return sello(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/exports/control.ts", "sello"),
    );
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
}

// Punto 2 con cola de dos componentes (`esm/control`).
#[test]
fn punto2_cola_con_carpeta() {
    let g = caso_fn(
        "fn-p2-cola",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./control\":\"./dist/esm/control.js\"}}\n",
        )],
        vec![
            ("packages/lib/src/exports/esm/control.ts", IMPL),
            ("otro/homo.ts", HOMO),
        ],
        "import { sello } from \"@m/dom/control\";\n\
         export function usa(x: any) { return sello(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/exports/esm/control.ts", "sello"),
    );
}

// Trampa: dos candidatos en el punto 2 → ninguno es destino firme.
#[test]
fn trampa_punto2_dos_candidatos_ninguno() {
    let g = caso_fn(
        "fn-p2-ambiguo",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./control\":\"./dist/control.mjs\"}}\n",
        )],
        vec![
            ("packages/lib/src/a/control.ts", IMPL),
            ("packages/lib/src/b/control.ts", HOMO),
        ],
        "import { sello } from \"@m/dom/control\";\n\
         export function usa(x: any) { return sello(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/a/control.ts", "sello"),
    );
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/b/control.ts", "sello"),
    );
}

// Trampa: los archivos de prueba no son candidatos del punto 2.
#[test]
fn trampa_punto2_archivos_de_prueba_no_cuentan() {
    let g = caso_fn(
        "fn-p2-pruebas",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./control\":\"./dist/control.mjs\"}}\n",
        )],
        vec![
            ("packages/lib/src/a/control.ts", IMPL),
            ("packages/lib/src/control.test.ts", HOMO),
        ],
        "import { sello } from \"@m/dom/control\";\n\
         export function usa(x: any) { return sello(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/a/control.ts", "sello"),
    );
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/control.test.ts", "sello"),
    );
}

// Trampa: la cola casa por componente completo
// (`dist/control.mjs` no casa con `src/mycontrol.ts`).
#[test]
fn trampa_punto2_cola_componente_completo() {
    let g = caso_fn(
        "fn-p2-componente",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./control\":\"./dist/control.mjs\"}}\n",
        )],
        vec![
            ("packages/lib/src/mycontrol.ts", IMPL),
            ("otro/homo.ts", HOMO),
        ],
        "import { sello } from \"@m/dom/control\";\n\
         export function usa(x: any) { return sello(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/mycontrol.ts", "sello"),
    );
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "sello"));
}

// Trampa: una entrada declarada que existe manda siempre.
#[test]
fn trampa_entrada_existente_manda() {
    let g = caso_fn(
        "fn-existente",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./core\":\"./dist/core.js\"}}\n",
        )],
        vec![
            ("packages/lib/dist/core.js", IMPL),
            ("packages/lib/src/core.ts", HOMO),
        ],
        USA,
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/dist/core.js", "sello"),
    );
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/core.ts", "sello"),
    );
}

// Trampa: dos paquetes con el mismo `name` → sin destino firme.
#[test]
fn trampa_dos_paquetes_mismo_nombre() {
    let g = caso_fn(
        "fn-duplicado",
        vec![
            (
                "packages/lib/package.json",
                "{\"name\":\"@m/dom\",\"exports\":{\"./core\":\"./dist/core.js\"}}\n",
            ),
            (
                "packages/otro/package.json",
                "{\"name\":\"@m/dom\",\"exports\":{\"./core\":\"./dist/core.js\"}}\n",
            ),
        ],
        vec![
            ("packages/lib/src/core.ts", IMPL),
            ("packages/otro/src/core.ts", HOMO),
        ],
        USA,
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/core.ts", "sello"),
    );
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/otro/src/core.ts", "sello"),
    );
}

// Trampa: un alias de tsconfig conserva el orden actual (manda
// sobre la búsqueda de la fuente de la salida compilada).
#[test]
fn trampa_alias_tsconfig_conserva_orden() {
    let tsconfig = "{\"compilerOptions\":{\"baseUrl\":\".\",\
                    \"paths\":{\"@m/dom/core\":[\"packages/lib/src/alias.ts\"]}}}\n";
    let g = caso_fn(
        "fn-alias",
        vec![
            ("package.json", "{\"name\":\"raiz\"}\n"),
            ("tsconfig.json", tsconfig),
            (
                "packages/lib/package.json",
                "{\"name\":\"@m/dom\",\"exports\":{\"./core\":\"./dist/core.js\"}}\n",
            ),
        ],
        vec![
            ("packages/lib/src/alias.ts", IMPL),
            ("packages/lib/src/core.ts", HOMO),
        ],
        USA,
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/alias.ts", "sello"),
    );
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/core.ts", "sello"),
    );
}
