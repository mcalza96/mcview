//! Candado de T-RUST-18Z: `app/root.tsx` es entrada por convención en
//! React Router v7 — el framework llama sus exports (`Layout`,
//! `ErrorBoundary`, `default`, `meta`, `links`, `loader`,
//! `HydrateFallback`) por nombre y ubicación. El extractor los emite como
//! decoradores `react_router_root` y el init declara ese decorador, así el
//! grafo los enraíza sin tocar grafo ni vistas. Un helper `export const`
//! sin uso no lleva decorador y sigue DEAD.

use mcview_extract::extract_for_path;
use mcview_extract::typescript::{
    REACT_ROUTER_ROOT_DECORATOR, REACT_ROUTER_ROOT_EXPORTS,
    is_react_router_root_path,
};
use mcview_facts::DecoratorEntry;

const ROOT: &str = "import { Links, Meta, Scripts } from \"react-router\";\n\
export function Layout({ children }: { children: React.ReactNode }) {\n\
  return <html><body>{children}</body></html>;\n\
}\n\
\nexport function ErrorBoundary() {\n\
  return <p>algo falló</p>;\n\
}\n\
\nexport default function App() {\n\
  return <Scripts />;\n\
}\n\
\nexport const meta = () => [{ title: \"x\" }];\n\
export const links = () => [];\n\
export const loader = async () => null;\n\
export const HydrateFallback = () => <p>cargando</p>;\n\
export const helper = () => 1;\n";

fn decs_of(rel: &str, src: &str) -> Vec<DecoratorEntry> {
    extract_for_path(rel, src)
        .unwrap_or_else(|| panic!("{rel}: el registro produce hechos"))
        .decorators
}

#[test]
fn root_exports_known() {
    assert_eq!(
        REACT_ROUTER_ROOT_EXPORTS,
        &[
            "Layout",
            "ErrorBoundary",
            "meta",
            "links",
            "loader",
            "HydrateFallback"
        ]
    );
}

#[test]
fn root_paths_match_app_root_tsx_anywhere() {
    assert!(is_react_router_root_path("app/root.tsx"));
    assert!(is_react_router_root_path(
        "apps/email/client/app/root.tsx"
    ));
    assert!(!is_react_router_root_path("app/routes/root.tsx"));
    assert!(!is_react_router_root_path("app/root.ts"));
    assert!(!is_react_router_root_path("root.tsx"));
    assert!(!is_react_router_root_path("app/layout.tsx"));
}

#[test]
fn root_framework_exports_are_react_router_root() {
    let decs = decs_of("apps/email/client/app/root.tsx", ROOT);
    let names: Vec<&str> = decs.iter().map(|d| d.name.as_str()).collect();
    for vivo in [
        "Layout",
        "ErrorBoundary",
        "App",
        "meta",
        "links",
        "loader",
        "HydrateFallback",
    ] {
        assert!(
            names.contains(&vivo),
            "{vivo} lleva decorador: {names:?}"
        );
    }
    assert!(
        decs
            .iter()
            .all(|d| d.decorators == [REACT_ROUTER_ROOT_DECORATOR.to_owned()]),
        "todos con react_router_root: {decs:?}"
    );
    assert!(
        !names.contains(&"helper"),
        "el helper sin uso no lleva decorador: {names:?}"
    );
}

#[test]
fn root_rule_needs_export_app_and_framework_name() {
    // Sin export: hay símbolo pero el framework no lo llama.
    let local = "const Layout = () => 1;\nexport const helper = () => 2;\n";
    assert!(
        decs_of("app/root.tsx", local).is_empty(),
        "sin export no hay decorador"
    );
    // Fuera de app/root.tsx: mismo export no es convención.
    assert!(
        decs_of("app/layout.tsx", ROOT).is_empty(),
        "fuera de root.tsx no hay decorador"
    );
    // Re-export de otro archivo: los nombres viven afuera.
    let re = "export { Layout } from \"./layout\";\n";
    assert!(
        decs_of("app/root.tsx", re).is_empty(),
        "re-export no decora"
    );
    // `export { Layout }` local sí cuenta; `X as default` es el default.
    let clause = "function Layout() { return 1; }\n\
        function Shell() { return 2; }\n\
        export { Layout, Shell as default };\n";
    let decs = decs_of("app/root.tsx", clause);
    let names: Vec<&str> = decs.iter().map(|d| d.name.as_str()).collect();
    assert!(names.contains(&"Layout"), "export {{ }} cuenta: {names:?}");
    assert!(
        names.contains(&"Shell"),
        "`as default` es el default: {names:?}"
    );
}
