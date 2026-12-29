//! T-RUST-19GP (D/E): un tipo `NS.Tipo` en TypeScript es un uso firme
//! del tipo por el canal `via_uses` (`via` = `ns:<NS>`), nunca una arista
//! de ejecución. Sin destino único (paquete externo, nombre tapado,
//! namespace local) no se inventa ningún uso.

mod common;
use common::*;

fn grafo() -> mcview_graph::Graph {
    let hechos = hechos(vec![
        (
            "formas.ts",
            "export type Pieza = { a: number }\nexport interface Marco { b: number }\nexport enum Tono { X }\nexport class Caja { c = 1 }\n",
        ),
        (
            "index.ts",
            "import * as F from './formas'\nexport { F }\nexport * as G from './formas'\n",
        ),
        (
            "u1.ts",
            "import * as F from './formas'\nexport function f1(p: F.Pieza): F.Marco | null { return null }\n",
        ),
        (
            "u2.ts",
            "import type * as F from './formas'\nexport function f2(p: F.Pieza): F.Marco | null { return null }\n",
        ),
        (
            "u3.ts",
            "import { F } from './index'\nexport function f3(p: F.Pieza): F.Marco | null { return null }\n",
        ),
        (
            "u4.ts",
            "import { G } from './index'\nexport function f4(p: G.Pieza): G.Marco | null { return null }\n",
        ),
        (
            "u5.ts",
            "import type { F } from './index'\nexport type Otro = F.Pieza | F.Marco\n",
        ),
        (
            "u6.ts",
            "import * as F from './formas'\nexport function f6(p: unknown) { return [p as F.Pieza, new Map<F.Marco, F.Pieza[]>(), new F.Caja(), F.Tono.X] }\n",
        ),
        (
            "u8.ts",
            "import * as E from 'paquete-externo'\nexport function f8(p: E.Pieza) { return p }\n",
        ),
        (
            "u9.ts",
            "export function f9(F: unknown) { let x: F.Pieza; return x }\n",
        ),
        (
            "u10.ts",
            "namespace ZNs { export type Nucleo = number }\nexport function f10(p: ZNs.Nucleo) { return p }\n",
        ),
    ]);
    mcview_graph::build(&hechos, &config(vec![]))
}

fn filas_ns(g: &mcview_graph::Graph, destino: &str) -> Vec<(String, String, u32)> {
    g.via_uses
        .get(destino)
        .map(|filas| {
            filas
                .iter()
                .filter(|f| f.via.starts_with("ns:"))
                .map(|f| (f.file.clone(), f.symbol.clone(), f.line))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn cada_forma_de_ns_tipo_es_uso_firme_con_dueno_y_linea() {
    let g = grafo();
    let pieza = "formas.ts:1:Pieza";
    let filas = filas_ns(&g, pieza);
    for (archivo, dueno) in [
        ("u1.ts", "f1"),
        ("u2.ts", "f2"),
        ("u3.ts", "f3"),
        ("u4.ts", "f4"),
        ("u6.ts", "f6"),
    ] {
        assert!(
            filas.iter().any(|(a, s, l)| a == archivo && s == dueno && *l == 2),
            "fila {archivo}/{dueno} en {filas:?}"
        );
    }
    // El alias de `u5.ts`: el símbolo que lo contiene es el propio alias.
    assert!(
        filas.iter().any(|(a, s, l)| a == "u5.ts" && s == "Otro" && *l == 2),
        "alias en {filas:?}"
    );
    assert!(!filas.iter().any(|(a, _, _)| a == "u8.ts"), "externo: {filas:?}");
    assert!(!filas.iter().any(|(a, _, _)| a == "u9.ts"), "tapado: {filas:?}");

    // Marco también, vía genéricos y `as` en `u6.ts`.
    let marco = filas_ns(&g, "formas.ts:2:Marco");
    assert!(marco.iter().any(|(a, s, _)| a == "u1.ts" && s == "f1"), "{marco:?}");
    assert!(marco.iter().any(|(a, s, _)| a == "u6.ts" && s == "f6"), "{marco:?}");

    // El namespace local no inventa uso de su propio tipo.
    let nucleo: Vec<&String> = g
        .via_uses
        .keys()
        .filter(|k| k.contains("Nucleo"))
        .collect();
    for k in &nucleo {
        assert!(filas_ns(&g, k).is_empty(), "namespace local en {k}");
    }
}

#[test]
fn el_uso_de_tipo_no_es_arista_ni_sitio_de_llamada() {
    let g = grafo();
    let pieza = "formas.ts:1:Pieza";
    let f1 = "u1.ts:2:f1";
    let contiene = |m: &std::collections::BTreeMap<String, std::collections::BTreeSet<String>>| {
        m.get(f1).is_some_and(|ds| ds.contains(pieza))
    };
    assert!(!contiene(&g.strong_edges), "sin arista firme f1->Pieza");
    assert!(!contiene(&g.edges), "sin arista f1->Pieza");
    assert!(
        !g.call_order
            .get(f1)
            .is_some_and(|cs| cs.iter().any(|(_, d)| d == pieza)),
        "sin orden de llamada"
    );
    assert!(
        !g.weights.contains_key(&(f1.to_owned(), pieza.to_owned())),
        "sin peso de ejecución"
    );
    assert!(
        !g.call_sites
            .get(f1)
            .is_some_and(|ss| ss.iter().any(|s| s.targets.iter().any(|t| t == pieza))),
        "sin sitio de llamada"
    );
    // Los valores de `u6.ts` sí siguen siendo ejecución, como hoy.
    let f6 = "u6.ts:2:f6";
    assert!(
        g.strong_edges
            .get(f6)
            .is_some_and(|ds| ds.contains("formas.ts:4:Caja")),
        "new F.Caja() sigue enlazando: {:?}",
        g.strong_edges.get(f6)
    );
}
