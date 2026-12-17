//! Parity tests for the render port (`tokens`, `figure`, `canvas`,
//! `journey`) against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test render_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! Byte parity is exact for tokens, figure and journey. Canvas compares
//! in two parts: the page around `<script id="datos">` is byte-exact
//! (template, title escape, token block, colour/tones literals), while
//! the embedded `datos` JSON compares parse-equal — Rust serializes
//! the struct field order, Python its dict build order, and both parse
//! to the same model (the acceptance only asks that the script
//! deserializes to the input model). The structural canvas checks over
//! the REAL atlas model (`golden/atlas.json`, T-RUST-05H) pin the
//! acceptance directly: same-model datos, token values, one `<canvas>`,
//! no network reference.

use mcview_golden::{bless, Golden};
use mcview_views::{
    canvas_page, colores_js, css_vars, journey_draw, journey_flatten, journey_project, node_title,
    open_svg, tonos_js, AtlasModel, JourneyTree, DARK, LIGHT, STATUS, TONES,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[derive(Deserialize, Serialize)]
struct RenderOracle {
    tokens: TokensOracle,
    figure: FigureOracle,
    journey: JourneyOracle,
    canvas: CanvasOracle,
}

#[derive(Deserialize, Serialize)]
struct TokensOracle {
    default: String,
    renamed: String,
    light: BTreeMap<String, String>,
    dark: BTreeMap<String, String>,
    status: BTreeMap<String, String>,
    tones: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct FigureOracle {
    basic: String,
    escape: String,
    long_title: String,
    extra: String,
    node_basic: String,
    node_escape: String,
}

#[derive(Deserialize, Serialize)]
struct JourneyOracle {
    tree: JourneyTree,
    lanes: BTreeMap<String, String>,
    svg: String,
    empty: String,
}

#[derive(Deserialize, Serialize)]
struct CanvasOracle {
    model: AtlasModel,
    page: String,
}

fn oracle() -> Golden<RenderOracle> {
    let path = manifest_dir().join("tests/golden/render.json");
    Golden::open(path)
}

fn real_atlas_model() -> AtlasModel {
    #[derive(Deserialize)]
    struct AtlasFile {
        default: AtlasModel,
    }
    let path = manifest_dir().join("tests/golden/atlas.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing atlas golden {}: {e}", path.display()));
    let file: AtlasFile =
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("atlas.json deserialize: {e}"));
    file.default
}

// --- tokens ---------------------------------------------------------

#[test]
fn palettes_carry_the_oracle_values_in_order() {
    let mut o = oracle();
    o.check(
        |o| &mut o.tokens.light,
        LIGHT
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<BTreeMap<_, _>>(),
        "LIGHT roles and values",
    );
    o.check(
        |o| &mut o.tokens.dark,
        DARK.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<BTreeMap<_, _>>(),
        "DARK roles and values",
    );
    o.check(
        |o| &mut o.tokens.status,
        STATUS
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<BTreeMap<_, _>>(),
        "STATUS roles and values",
    );
    o.check(
        |o| &mut o.tokens.tones,
        TONES.iter().map(|s| (*s).to_owned()).collect(),
        "TONES hues",
    );
}

#[test]
fn css_vars_matches_oracle_byte_for_byte() {
    let mut o = oracle();
    o.check(|o| &mut o.tokens.default, css_vars(None, "data-theme"), "default blocks");
    let nombres = BTreeMap::from([
        ("ground".to_owned(), "bg".to_owned()),
        ("ink".to_owned(), "fg".to_owned()),
        ("muted".to_owned(), "sub".to_owned()),
        ("rule".to_owned(), "borde".to_owned()),
    ]);
    o.check(
        |o| &mut o.tokens.renamed,
        css_vars(Some(&nombres), "data-tema"),
        "canvas renaming under data-tema",
    );
    // Every LIGHT value survives into the block it generates.
    for (_, v) in LIGHT {
        assert!(o.value().tokens.default.contains(v), "default block lacks {v}");
        assert!(o.value().tokens.renamed.contains(v), "renamed block lacks {v}");
    }
}

// --- figure ---------------------------------------------------------

#[test]
fn open_svg_matches_oracle_in_all_four_shapes() {
    let mut o = oracle();
    o.check(
        |o| &mut o.figure.basic,
        open_svg("j", 100.0, 50.0, "t", "d", None, ""),
        "basic",
    );
    o.check(
        |o| &mut o.figure.escape,
        open_svg("x", 200.5, 40.0, "a<b>&\"'c", "d<e>", None, ""),
        "escaping (200.5 rounds the same way)",
    );
    o.check(
        |o| &mut o.figure.long_title,
        open_svg("y", 10.0, 10.0, &"L".repeat(70), "la descripción", None, ""),
        "70-char title truncates to 59 + … with the full text kept in desc",
    );
    o.check(
        |o| &mut o.figure.extra,
        open_svg(
            "z",
            300.0,
            120.0,
            "corto",
            "completa",
            Some("0 0 99 88"),
            "class=\"j\"",
        ),
        "explicit viewBox plus extra attributes",
    );
    assert_eq!(
        mcview_views::TITLE_MAX,
        60,
        "the name budget the lock (check_figures.py) enforces"
    );
}

#[test]
fn node_title_matches_oracle() {
    let mut o = oracle();
    o.check(
        |o| &mut o.figure.node_basic,
        node_title("m — render/canvas.py:321"),
        "tooltip shape",
    );
    o.check(
        |o| &mut o.figure.node_escape,
        node_title("a<b>&\"'c"),
        "tooltip escaping matches html.escape(quote=True)",
    );
}

// --- journey --------------------------------------------------------

fn lane_of(lanes: &BTreeMap<String, String>) -> impl Fn(&str) -> String + '_ {
    move |sid: &str| {
        lanes
            .get(sid)
            .unwrap_or_else(|| panic!("fixture has no lane for {sid}"))
            .clone()
    }
}

/// Minimal well-formedness check over the tag skeleton (the acceptance
/// asks for a parsed SVG; `quick-xml` is not a dependency, so the test
/// parses the skeleton itself: balanced tags, first child `<title>`).
fn check_svg_skeleton(svg: &str, label: &str) -> (String, String) {
    assert!(svg.starts_with("<svg "), "{label}: root is not <svg");
    assert!(svg.ends_with("</svg>"), "{label}: root does not close");
    let mut stack: Vec<String> = Vec::new();
    let mut first_child: Option<String> = None;
    let bytes = svg.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let end = svg[i..]
            .find('>')
            .unwrap_or_else(|| panic!("{label}: unterminated tag"))
            + i;
        let tag = &svg[i + 1..end];
        if tag.starts_with("!--") {
            i = end + 1;
            continue;
        }
        if let Some(closing) = tag.strip_prefix('/') {
            let name = closing.split_whitespace().next().unwrap_or("");
            assert_eq!(
                stack.pop().as_deref(),
                Some(name),
                "{label}: unbalanced </{name}>"
            );
        } else if tag.ends_with('/') {
            if stack.len() == 1 && first_child.is_none() {
                let name = tag.split([' ', '/']).next().unwrap_or("");
                first_child = Some(name.to_owned());
            }
        } else {
            let name = tag.split([' ', '/']).next().unwrap_or("");
            if stack.len() == 1 && first_child.is_none() {
                first_child = Some(name.to_owned());
            }
            let void = matches!(name, "circle" | "line" | "rect" | "path");
            if !void {
                stack.push(name.to_owned());
            }
        }
        i = end + 1;
    }
    assert!(stack.is_empty(), "{label}: unclosed tags: {stack:?}");
    assert_eq!(
        first_child.as_deref(),
        Some("title"),
        "{label}: <title> is not the first child"
    );
    let title = text_of(svg, "title", label);
    assert!(!title.is_empty(), "{label}: empty <title>");
    assert!(
        title.chars().count() <= mcview_views::TITLE_MAX,
        "{label}: title over the 60-char budget"
    );
    assert!(svg.contains("role=\"img\""), "{label}: missing role=img");
    (title, text_of(svg, "desc", label))
}

fn text_of(svg: &str, tag: &str, label: &str) -> String {
    let open = svg
        .find(&format!("<{tag} "))
        .unwrap_or_else(|| panic!("{label}: no <{tag}>"));
    let start = svg[open..]
        .find('>')
        .unwrap_or_else(|| panic!("{label}: bad <{tag}>"))
        + open
        + 1;
    let end = svg[start..]
        .find(&format!("</{tag}>"))
        .unwrap_or_else(|| panic!("{label}: <{tag}> does not close"))
        + start;
    svg[start..end].to_string()
}

#[test]
fn journey_svg_is_byte_identical_to_the_oracle() {
    let mut o = oracle();
    let mine = journey_draw(&o.value().journey.tree, &lane_of(&o.value().journey.lanes));
    o.check(|o| &mut o.journey.svg, mine, "journey draw over the fixture tree");
    let empty = journey_draw(
        &serde_json::from_value(serde_json::json!({"steps": []})).unwrap(),
        &lane_of(&o.value().journey.lanes),
    );
    o.check(
        |o| &mut o.journey.empty,
        empty,
        "empty tree stays the <p>no steps</p> paragraph",
    );
}

#[test]
fn journey_svg_parses_with_viewbox_and_declared_counts() {
    let o = oracle();
    let svg = journey_draw(&o.value().journey.tree, &lane_of(&o.value().journey.lanes));
    let (_title, desc) = check_svg_skeleton(&svg, "journey");
    assert!(
        svg.contains("viewBox=\"0 0 816 282\""),
        "viewBox covers the full figure"
    );
    let steps = journey_flatten(&o.value().journey.tree, &lane_of(&o.value().journey.lanes));
    let lanes: BTreeSet<&str> = steps.iter().map(|s| s.lane.as_str()).collect();
    let cruces = steps
        .windows(2)
        .filter(|w| journey_project(&w[0].lane) != journey_project(&w[1].lane))
        .count();
    let vistos = steps.iter().filter(|s| s.ejecutado == Some(true)).count();
    let esperado = format!(
        "{} steps in order across {} lanes, {cruces} of them crossing between repositories; {vistos} were seen executing.",
        steps.len(),
        lanes.len()
    );
    println!("journey desc: {desc}");
    assert_eq!(desc, esperado, "<desc> declares the measured counts");
    assert_eq!((steps.len(), lanes.len(), cruces, vistos), (4, 3, 1, 1));
    assert_eq!(svg.matches("<circle").count(), 5, "4 steps + 1 seen ring");
    assert_eq!(svg.matches("<path").count(), 3, "one elbow per gap");
    assert_eq!(
        svg.matches("<g>").count(),
        4,
        "each tooltip wrapped in its own <g>"
    );
    // The xmlns namespace URI is not a fetch: strip it before looking
    // for network markers.
    let sin_ns = svg.replacen("http://www.w3.org/2000/svg", "", 1);
    for mark in ["http://", "https://", "src=", "href="] {
        assert!(
            !sin_ns.contains(mark),
            "network reference {mark:?} in the figure"
        );
    }
}

#[test]
fn journey_is_deterministic() {
    let o = oracle();
    let a = journey_draw(&o.value().journey.tree, &lane_of(&o.value().journey.lanes));
    let b = journey_draw(&o.value().journey.tree, &lane_of(&o.value().journey.lanes));
    assert_eq!(a, b, "two runs differ");
}

// --- canvas ---------------------------------------------------------

fn split_datos(page: &str, label: &str) -> (String, serde_json::Value, String) {
    let open = "<script id=datos type=\"application/json\">";
    let start = page
        .find(open)
        .unwrap_or_else(|| panic!("{label}: no datos script"))
        + open.len();
    let end = page[start..]
        .find("</script>")
        .unwrap_or_else(|| panic!("{label}: datos script does not close"))
        + start;
    let raw = &page[start..end];
    let value: serde_json::Value = serde_json::from_str(&raw.replace("<\\/", "</"))
        .unwrap_or_else(|e| panic!("{label}: datos does not parse: {e}"));
    (page[..start].to_owned(), value, page[end..].to_owned())
}

#[test]
fn canvas_page_matches_oracle_around_parse_equal_datos() {
    let mut o = oracle();
    let mine = canvas_page(&o.value().canvas.model);
    let (my_head, my_datos, my_tail) = split_datos(&mine, "rust");
    // La página del golden no es byte a byte igual a la de Rust (el orden de
    // claves de `datos` difiere), así que se compara por partes: si alguna
    // parte cambia, bless reescribe la página completa con la de Rust.
    if bless() {
        let (or_head, or_datos, or_tail) = split_datos(&o.value().canvas.page, "oracle");
        if my_head != or_head || my_tail != or_tail || my_datos != or_datos {
            o.check(|o| &mut o.canvas.page, mine.clone(), "canvas page");
        }
    }
    let (or_head, or_datos, or_tail) = split_datos(&o.value().canvas.page, "oracle");
    assert_eq!(my_head, or_head, "template + tokens + title + colours");
    assert_eq!(my_tail, or_tail, "script tail after datos");
    assert_eq!(
        my_datos, or_datos,
        "datos parses to the same model on both sides"
    );
    assert_eq!(
        my_datos,
        serde_json::to_value(&o.value().canvas.model).unwrap(),
        "datos deserializes to the input model"
    );
    println!(
        "canvas mini page: {} bytes rust vs {} oracle; datos delta: key order only",
        mine.len(),
        o.value().canvas.page.len()
    );
}

#[test]
fn canvas_page_over_the_real_model_meets_the_acceptance() {
    let model = real_atlas_model();
    let page = canvas_page(&model);
    let modules = model.levels.module_.nodes.len();
    let files = model.levels.file.nodes.len();
    let symbols = model.levels.symbol.nodes.len();
    println!("atlas levels: {modules} modules / {files} files / {symbols} symbols");

    let (_head, datos, _tail) = split_datos(&page, "real model");
    assert_eq!(
        datos,
        serde_json::to_value(&model).unwrap(),
        "the datos script deserializes to the input model"
    );

    // Token block: every LIGHT value present (acceptance: same values).
    for (_, v) in LIGHT {
        assert!(page.contains(v), "token value {v} missing from the page");
    }

    assert_eq!(page.matches("<canvas").count(), 1, "a single <canvas>");
    // Network markers on the page SHELL (the template + scripts), not on
    // the embedded data: the model legitimately names content (a symbol
    // can mention "mermaid"), which is not a fetch.
    let (head, _, tail) = split_datos(&page, "real model shell");
    let shell = format!("{head}{tail}");
    for mark in ["http://", "https://", "src=", "href=", "cdn"] {
        assert!(
            !shell.to_lowercase().contains(mark),
            "network reference {mark:?} in a page that must work offline"
        );
    }
    // The canvas keeps its own variable names over the shared palette.
    for var in ["--bg", "--fg", "--sub", "--borde"] {
        assert!(page.contains(var), "canvas variable {var} missing");
    }
    println!(
        "real-model page: {} bytes, one canvas, no network refs",
        page.len()
    );
}

#[test]
fn canvas_helpers_match_the_oracle_literals() {
    let o = oracle();
    assert!(
        o.value().canvas.page.contains(&colores_js()),
        "STATUS literal spacing is the oracle's"
    );
    assert!(
        o.value().canvas.page.contains(&tonos_js()),
        "TONES literal spacing is the oracle's"
    );
    for (role, var) in mcview_views::nombres_canvas() {
        assert!(
            o.value().canvas.page.contains(&format!("--{var}")),
            "canvas variable --{var} (role {role}) in the oracle page"
        );
    }
}
