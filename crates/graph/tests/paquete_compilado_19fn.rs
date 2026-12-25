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

// Punto 4 (función): el candidato del punto 1 existe pero no exporta
// el nombre importado; vale el único archivo del punto 2 que sí lo
// exporta (por su reexporte), nunca el del punto 1.
#[test]
fn punto4_funcion_punto1_sin_exportar_cae_a_punto2() {
    let g = caso_fn(
        "fn-p4-funcion",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./builder\":\"./dist/builder.mjs\"}}\n",
        )],
        vec![
            (
                "packages/lib/src/nucleo.ts",
                "export function construye(x: any) { return x; }\n",
            ),
            (
                "packages/lib/src/builder.ts",
                "import { construye } from './nucleo';\n\
                 export const propio = construye;\n",
            ),
            (
                "packages/lib/src/exports/builder.ts",
                "export { construye } from '../nucleo';\n",
            ),
            (
                "otro/homo.ts",
                "export function construye(x: any) { return x; }\n",
            ),
        ],
        "import { construye } from \"@m/dom/builder\";\n\
         export function usa(x: any) { return construye(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/nucleo.ts", "construye"),
    );
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "construye"));
}

// Punto 4 (constante): el punto 1 importa la tabla sin exportarla; el
// único del punto 2 que la reexporta es el destino, y el uso indirecto
// deja su fila `via` en la función alcanzada a través de la constante.
#[test]
fn punto4_constante_punto1_sin_exportar_cae_a_punto2() {
    let g = caso_fn(
        "fn-p4-constante",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./builder\":\"./dist/builder.mjs\"}}\n",
        )],
        vec![
            (
                "packages/lib/src/nucleo.ts",
                "export function corre(x: any) { return x; }\n\
                 export const tabla = { run: corre };\n",
            ),
            (
                "packages/lib/src/builder.ts",
                "import { tabla } from './nucleo';\n\
                 export const propioTabla = tabla;\n",
            ),
            (
                "packages/lib/src/exports/builder.ts",
                "export { tabla } from '../nucleo';\n",
            ),
            (
                "otro/homo.ts",
                "export function corre(x: any) { return x; }\n\
                 export const tabla = { run: corre };\n",
            ),
        ],
        "import { tabla } from \"@m/dom/builder\";\n\
         export function usa(x: any) { return tabla.run(x); }\n",
    );
    let destino = id_de(&g, "packages/lib/src/nucleo.ts", "corre");
    let filas = g.via_uses.get(&destino).cloned().unwrap_or_default();
    assert!(
        filas
            .iter()
            .any(|f| f.file == "src/usa.ts" && f.via == "tabla" && f.symbol == "usa"),
        "deberia haber fila via de usa por tabla hacia corre, filas: {:?} (via_uses: {:?})",
        filas,
        g.via_uses
    );
}

// Punto 4 (tipo): el punto 1 solo importa el tipo; el único del
// punto 2 que lo reexporta es el destino del uso en posición de tipo.
#[test]
fn punto4_tipo_punto1_sin_exportar_cae_a_punto2() {
    let g = caso_fn(
        "fn-p4-tipo",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./builder\":\"./dist/builder.mjs\"}}\n",
        )],
        vec![
            (
                "packages/lib/src/nucleo.ts",
                "export class Forma { x = 0; }\n",
            ),
            (
                "packages/lib/src/builder.ts",
                "import type { Forma } from './nucleo';\n\
                 export const propioForma = 1;\n",
            ),
            (
                "packages/lib/src/exports/builder.ts",
                "export { Forma } from '../nucleo';\n",
            ),
            ("otro/homo.ts", "export class Forma { y = 0; }\n"),
        ],
        "import type { Forma } from \"@m/dom/builder\";\n\
         export type Pelado = typeof Forma;\n\
         export function dentro() { const r: typeof Forma = null as any; return r; }\n",
    );
    let destino = id_de(&g, "packages/lib/src/nucleo.ts", "Forma");
    let homo = id_de(&g, "otro/homo.ts", "Forma");
    for nombre in ["Pelado", "dentro"] {
        let origen = id_de(&g, "src/usa.ts", nombre);
        firme_a(&g, &origen, &destino);
        sin_firme_a(&g, &origen, &homo);
    }
}

// Punto 4 (default): el punto 1 importa el default sin exportarlo; el
// único del punto 2 que lo reexporta como default es el destino.
#[test]
fn punto4_default_punto1_sin_exportar_cae_a_punto2() {
    let g = caso_fn(
        "fn-p4-default",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./builder\":\"./dist/builder.mjs\"}}\n",
        )],
        vec![
            (
                "packages/lib/src/nucleo.ts",
                "export default function corre(x: any) { return x; }\n",
            ),
            (
                "packages/lib/src/builder.ts",
                "import corre from './nucleo';\n\
                 export const propio = corre;\n",
            ),
            (
                "packages/lib/src/exports/builder.ts",
                "export { default } from '../nucleo';\n",
            ),
            (
                "otro/homo.ts",
                "export default function corre(x: any) { return x; }\n",
            ),
        ],
        "import corre from \"@m/dom/builder\";\n\
         export function usa(x: any) { return corre(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(&g, &dueno, &id_de(&g, "packages/lib/src/nucleo.ts", "corre"));
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "corre"));
}

// Punto 4 (`import * as ns`): el acceso por namespace sigue el mismo
// filtro por nombre del miembro: el punto 1 no lo exporta, el único
// del punto 2 sí, y el homónimo de un tercer archivo no se lleva la
// arista.
#[test]
fn punto4_namespace_punto1_sin_exportar_cae_a_punto2() {
    let g = caso_fn(
        "fn-p4-namespace",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./builder\":\"./dist/builder.mjs\"}}\n",
        )],
        vec![
            (
                "packages/lib/src/nucleo.ts",
                "export function construye(x: any) { return x; }\n",
            ),
            (
                "packages/lib/src/builder.ts",
                "import { construye } from './nucleo';\n\
                 export const propio = construye;\n",
            ),
            (
                "packages/lib/src/exports/builder.ts",
                "export { construye } from '../nucleo';\n",
            ),
            (
                "otro/homo.ts",
                "export function construye(x: any) { return x; }\n",
            ),
        ],
        "import * as nsB from \"@m/dom/builder\";\n\
         export function usa(x: any) { return nsB.construye(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/nucleo.ts", "construye"),
    );
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "construye"));
}

// Punto 4: ningún candidato exporta el nombre y este es único en el
// proyecto: debe salir igual que en `main` (el pase por nombre lo
// alcanza firme), sin perder el uso en el candidato del punto 1.
#[test]
fn punto4_ninguno_exporta_y_nombre_unico_sale_como_en_main() {
    let g = caso_fn(
        "fn-p4-ninguno-unico",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./builder\":\"./dist/builder.mjs\"}}\n",
        )],
        vec![
            (
                "packages/lib/src/nucleo.ts",
                "export function construye(x: any) { return x; }\n",
            ),
            (
                "packages/lib/src/builder.ts",
                "import { construye } from './nucleo';\n\
                 export const propio = construye;\n",
            ),
        ],
        "import { construye } from \"@m/dom/builder\";\n\
         export function usa(x: any) { return construye(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/nucleo.ts", "construye"),
    );
}

// Punto 4: dos archivos del punto 2 exportan el nombre: ninguno vale
// y el nombre queda igual que en `main` (con un homónimo presente, el
// pase por nombre lo deja ambiguo: sin arista firme a ninguno).
#[test]
fn punto4_dos_punto2_exportan_queda_como_en_main() {
    let g = caso_fn(
        "fn-p4-dos-exportan",
        vec![(
            "packages/lib/package.json",
            "{\"name\":\"@m/dom\",\"exports\":{\"./builder\":\"./dist/builder.mjs\"}}\n",
        )],
        vec![
            (
                "packages/lib/src/nucleo.ts",
                "export function construye(x: any) { return x; }\n",
            ),
            (
                "packages/lib/src/builder.ts",
                "import { construye } from './nucleo';\n\
                 export const propio = construye;\n",
            ),
            (
                "packages/lib/src/a/builder.ts",
                "export { construye } from '../nucleo';\n",
            ),
            (
                "packages/lib/src/b/builder.ts",
                "export { construye } from '../nucleo';\n",
            ),
            (
                "otro/homo.ts",
                "export function construye(x: any) { return x; }\n",
            ),
        ],
        "import { construye } from \"@m/dom/builder\";\n\
         export function usa(x: any) { return construye(x); }\n",
    );
    let dueno = id_de(&g, "src/usa.ts", "usa");
    sin_firme_a(
        &g,
        &dueno,
        &id_de(&g, "packages/lib/src/nucleo.ts", "construye"),
    );
    sin_firme_a(&g, &dueno, &id_de(&g, "otro/homo.ts", "construye"));
}

