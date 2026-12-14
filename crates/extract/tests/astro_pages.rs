//! Candado de T-RUST-18B: los endpoints de Astro (`src/pages/**/*.ts`
/// exportando un verbo HTTP) son raíces de producto por convención — Astro
/// los llama por nombre y ubicación, igual que a las páginas. El extractor
/// los emite como decoradores `astro_route` y el init declara ese
/// decorador, así el grafo los enraíza sin código nuevo fuera de
/// init/extract.

use mcview_extract::typescript::{
    is_astro_endpoint_path, ASTRO_ROUTE_DECORATOR, ASTRO_VERBS,
};
use mcview_extract::extract_for_path;
use mcview_facts::DecoratorEntry;

const BATTLES_INDEX: &str = "import type { APIRoute } from \"astro\";\n\
import { env } from \"cloudflare:workers\";\n\
import { createSharedBattle } from \"../../../server/shared-battles\";\n\
\n\
export const prerender = false;\n\
\n\
export const POST: APIRoute = ({ request }) =>\n\
  createSharedBattle(request, env.BATTLES_DB, env.RATE_LIMIT_KV, env.AI);\n";

const BATTLES_ID: &str = "import type { APIRoute } from \"astro\";\n\
import { env } from \"cloudflare:workers\";\n\
import { getSharedBattle } from \"../../../server/shared-battles\";\n\
\n\
export const prerender = false;\n\
\n\
export const GET: APIRoute = ({ params }) =>\n\
  getSharedBattle(params.id || \"\", env.BATTLES_DB);\n";

const PREVIEW_FRAME: &str = "const BOOTSTRAP = \"<html></html>\";\n\
\n\
export const GET = () =>\n\
  new Response(BOOTSTRAP, {\n\
    headers: {\n\
      \"Content-Type\": \"text/html; charset=utf-8\",\n\
    },\n\
  });\n";

fn verbs_of(rel: &str, src: &str) -> Vec<DecoratorEntry> {
    extract_for_path(rel, src)
        .unwrap_or_else(|| panic!("{rel}: el registro produce hechos"))
        .decorators
}

#[test]
fn astro_verbs_known() {
    assert_eq!(ASTRO_VERBS, &["GET", "POST", "PUT", "PATCH", "DELETE", "ALL"]);
}

#[test]
fn astro_endpoint_paths_match_pages_anywhere() {
    assert!(is_astro_endpoint_path("pages/api/battles/index.ts"));
    assert!(is_astro_endpoint_path("src/pages/api/battles/[id].ts"));
    assert!(is_astro_endpoint_path("src/pages/preview-frame.ts"));
    assert!(!is_astro_endpoint_path("src/main.ts"));
    assert!(!is_astro_endpoint_path("src/pages/types.d.ts"));
    assert!(!is_astro_endpoint_path("src/scripts/pages.ts"));
}

#[test]
fn astro_post_index_is_astro_route() {
    assert_eq!(
        verbs_of("pages/api/battles/index.ts", BATTLES_INDEX),
        vec![DecoratorEntry {
            line: 7,
            name: "POST".to_owned(),
            decorators: vec![ASTRO_ROUTE_DECORATOR.to_owned()],
        }],
        "el POST del endpoint es astro_route"
    );
}

#[test]
fn astro_get_id_is_astro_route() {
    assert_eq!(
        verbs_of("src/pages/api/battles/[id].ts", BATTLES_ID),
        vec![DecoratorEntry {
            line: 7,
            name: "GET".to_owned(),
            decorators: vec![ASTRO_ROUTE_DECORATOR.to_owned()],
        }],
        "el GET del endpoint es astro_route"
    );
}

#[test]
fn astro_get_preview_frame_is_astro_route() {
    let decs = verbs_of("src/pages/preview-frame.ts", PREVIEW_FRAME);
    assert_eq!(
        decs,
        vec![DecoratorEntry {
            line: 3,
            name: "GET".to_owned(),
            decorators: vec![ASTRO_ROUTE_DECORATOR.to_owned()],
        }],
        "el GET de preview-frame es astro_route"
    );
}

#[test]
fn astro_rule_needs_export_pages_and_verb() {
    // Sin export: hay símbolo GET pero no es endpoint (Astro no lo llama).
    let local = "const GET = () => new Response(\"x\");\n";
    assert!(
        verbs_of("src/pages/api/x.ts", local).is_empty(),
        "sin export no hay decorador"
    );
    // Fuera de pages/: mismo export no es convención Astro.
    assert!(
        verbs_of("src/main.ts", BATTLES_ID).is_empty(),
        "fuera de pages/ no hay decorador"
    );
    // Otro export funcional en pages/ que no es verbo: símbolo sin decorador.
    let helper = "export const helper = () => 1;\n";
    let facts =
        extract_for_path("src/pages/api/y.ts", helper).expect("hechos");
    assert_eq!(facts.symbols.len(), 1, "helper sí es símbolo");
    assert!(
        facts.decorators.is_empty(),
        "pero no es verbo: sin decorador"
    );
    // GETTER no es GET.
    let getter = "export const GETTER = () => 1;\n";
    assert!(
        verbs_of("src/pages/api/z.ts", getter).is_empty(),
        "GETTER no es verbo"
    );
}
