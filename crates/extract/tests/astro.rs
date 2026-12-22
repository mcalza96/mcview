//! `.astro` for the graph (T-RUST-18A): frontmatter + `<script>` blocks
//! read as TypeScript, with file line numbers.
//!
//! Red without the fix: on main no row claims `.astro`, so every
//! `extract_for_path(.., ".astro", ..)` here is `None` and the first
//! `assert!(…is_some())` of each test fails as an assertion — never as a
//! panic or an import error.

use mcview_extract::{entry_for_path, extract_astro, extract_for_path};
use std::path::Path;

const LAYOUT: &str = "---\n\
                      import { initSounds } from \"../scripts/sounds\";\n\
                      initSounds();\n\
                      ---\n\
                      <html>\n\
                      <body>\n\
                      <h1>Hola {titulo}</h1>\n\
                      <script>\n\
                      import { helper } from \"./helper\";\n\
                      helper();\n\
                      </script>\n\
                      </body>\n\
                      </html>\n";

fn sites(rel: &str, src: &str) -> mcview_extract::FileFacts {
    let got = extract_for_path(rel, src);
    assert!(got.is_some(), "{rel}: the astro row claims .astro");
    got.unwrap_or_default()
}

#[test]
fn astro_frontmatter_import_and_call_are_ref_sites_with_file_lines() {
    let facts = sites("src/layouts/Layout.astro", LAYOUT);
    assert!(facts.symbols.is_empty(), "this layout declares nothing");
    let at = |line: u32, name: &str| {
        facts
            .ref_sites
            .iter()
            .any(|r| r.line == line && r.name == name)
    };
    assert!(at(2, "initSounds"), "import specifier, file line 2");
    assert!(at(3, "initSounds"), "call, file line 3");
    assert!(
        !facts.ref_sites.iter().any(|r| r.name == "titulo"),
        "markup expressions are not code: {:?}",
        facts.ref_sites
    );
    assert!(
        !facts.ref_sites.iter().any(|r| r.name == "Hola"),
        "markup text is not code: {:?}",
        facts.ref_sites
    );
}

#[test]
fn astro_script_block_lines_map_to_file_lines() {
    let facts = sites("src/components/Widget.astro", LAYOUT);
    let at = |line: u32, name: &str| {
        facts
            .ref_sites
            .iter()
            .any(|r| r.line == line && r.name == name)
    };
    assert!(at(9, "helper"), "script import, file line 9");
    assert!(at(10, "helper"), "script call, file line 10");
}

#[test]
fn astro_function_nothing_uses_stays_unreferenced() {
    // The DEAD lock at extract level: `formatCode` appears nowhere in the
    // islands, so the graph can never link it from this file.
    let facts = sites("src/layouts/Layout.astro", LAYOUT);
    assert!(
        !facts.ref_sites.iter().any(|r| r.name == "formatCode"),
        "unused stays unreferenced: {:?}",
        facts.ref_sites
    );
}

#[test]
fn astro_frontmatter_definitions_keep_file_lines() {
    let src = "---\nexport function setup() {\n  return 1;\n}\nsetup();\n---\n<p>ya</p>\n";
    let facts = sites("src/lib/setup.astro", src);
    assert_eq!(facts.symbols.len(), 1, "{:?}", facts.symbols);
    assert_eq!(facts.symbols[0].name, "setup");
    assert_eq!((facts.symbols[0].line, facts.symbols[0].end), (2, 4));
    assert!(
        facts.ref_sites.iter().any(|r| r.line == 5 && r.name == "setup"),
        "call maps to file line 5: {:?}",
        facts.ref_sites
    );
}

#[test]
fn astro_dispatches_as_its_own_row_reusing_typescript() {
    let entry = entry_for_path("src/layouts/Layout.astro");
    assert!(entry.is_some(), "astro dispatches");
    assert_eq!(entry.map(|e| e.id), Some("astro"));
    assert_eq!(
        mcview_extract::language_for_path(Path::new("x.astro")).map(|e| e.id),
        Some("astro"),
        "Path dispatch also finds the row"
    );
    // A markup-only file is empty facts, never None: it counts for the
    // graph like any other registered file.
    let facts = extract_astro("<h1>solo markup</h1>\n").expect("astro always extracts");
    assert!(facts.symbols.is_empty());
    assert!(facts.ref_sites.is_empty());
}

#[test]
fn astro_unclosed_frontmatter_is_not_code() {
    // `---` with no closing fence is markup, not a frontmatter island.
    let src = "---\nimport { x } from \"./y\";\nx();\n";
    let facts = sites("src/pages/Rota.astro", src);
    assert!(
        facts.ref_sites.is_empty(),
        "no islands, no sites: {:?}",
        facts.ref_sites
    );
}

#[test]
fn astro_external_or_self_closing_script_has_no_inline_code() {
    let src = "---\nimport { a } from \"./a\";\n---\n<script src=\"https://cdn/x.js\" />\n<script src=\"./otro.js\"></script>\n";
    let facts = sites("src/pages/Cdn.astro", src);
    assert!(
        facts.ref_sites.iter().any(|r| r.name == "a"),
        "frontmatter still counts: {:?}",
        facts.ref_sites
    );
    assert!(
        !facts.ref_sites.iter().any(|r| r.name == "otro" || r.name == "https"),
        "tag attributes are not code: {:?}",
        facts.ref_sites
    );
}

#[test]
fn astro_renamed_import_keeps_its_alias_like_ts() {
    // AUD-14: el grafo busca `original` en `@/lib` a través de `alias`; sin
    // él, lo importado con otro nombre desde un `.astro` salía muerto.
    let code = "import { original as local } from \"@/lib\";\nlocal();\n";
    let want = sites("src/a.ts", code).alias;
    assert_eq!(want.get("local").map(String::as_str), Some("original"));
    let frontmatter = sites("src/a.astro", &format!("---\n{code}---\n<p/>\n"));
    assert_eq!(frontmatter.alias, want, "frontmatter");
    let script = sites("src/b.astro", &format!("<script>\n{code}</script>\n"));
    assert_eq!(script.alias, want, "script");
}
