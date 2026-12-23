//! Parity tests for the walkthrough port (`load`, `verify`, `draw`,
//! `to_png`) against the versioned goldens.
//!
//! Provenance: instantáneas de mcview; se regeneran con
//! `MCVIEW_BLESS=1 cargo test -p mcview-views --test walkthrough_parity`; todo cambio se
//! revisa en el diff del PR.
//!
//! Byte parity is exact for `draw` (same fields, same wrap, same
//! floats, caveats in the caller's order) and for the `verify`
//! failure lists. `to_png` keeps the optional contract: the suite
//! measures both branches — file through the real converter, and
//! nothing without one.

use mcview_golden::Golden;
use mcview_views::{
    walkthrough_converter, walkthrough_draw, walkthrough_load, walkthrough_to_png,
    walkthrough_to_png_with, walkthrough_verify, BlueprintCut, WalkthroughCut, WalkthroughLane,
    WalkthroughSpec, WalkthroughStage,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

mod common;
use common::fixture;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[derive(Deserialize, Serialize)]
struct WalkthroughOracle {
    cuts: Vec<BlueprintCut>,
    caveats: Vec<(String, String)>,
    svg: String,
    failures_valid: Vec<String>,
    failures_bad: Vec<String>,
}

fn oracle() -> Golden<WalkthroughOracle> {
    let path = manifest_dir().join("tests/golden/walkthrough.json");
    Golden::open(path)
}

fn valid_spec() -> WalkthroughSpec {
    let path = manifest_dir().join("tests/golden/walkthrough_valid.toml");
    walkthrough_load(path.to_str().unwrap())
        .unwrap_or_else(|e| panic!("valid fixture does not load: {e}"))
}

fn bad_spec() -> WalkthroughSpec {
    let path = manifest_dir().join("tests/golden/walkthrough_bad_cut.toml");
    walkthrough_load(path.to_str().unwrap())
        .unwrap_or_else(|e| panic!("bad-cut fixture does not load: {e}"))
}

/// A resolver that settles everything, like the real one does for the
/// fixture targets (proven by the oracle run and by `mcview
/// --walkthrough` exiting 0 over the same file).
fn todo_resuelve(target: &str) -> (Vec<String>, Option<String>) {
    (vec![target.to_owned()], None)
}

// --- load ---------------------------------------------------------

#[test]
fn load_reads_the_valid_fixture_with_the_same_fields() {
    let spec = valid_spec();
    assert_eq!(spec.title.as_deref(), Some("recorrido mínimo"));
    assert_eq!(
        spec.subtitle.as_deref(),
        Some("cuatro cajas en dos carriles")
    );
    assert_eq!(spec.lane.len(), 2, "two lanes");
    assert_eq!(spec.lane[0].id, "entrada");
    assert_eq!(spec.lane[1].alternatives, true, "vistas has no order");
    assert_eq!(spec.stage.len(), 4, "four stages");
    assert_eq!(spec.stage[0].verify.as_deref(), Some("mcview.py"));
    assert!(spec.stage[1].measured.is_some(), "one measured stage");
    assert_eq!(spec.cut.len(), 1, "one cut");
    assert_eq!(spec.cut[0].after.as_deref(), Some("entrada"));
}

#[test]
fn load_rejects_a_missing_file_and_a_broken_toml() {
    let falta = manifest_dir().join("tests/golden/no_existe.toml");
    let err = walkthrough_load(falta.to_str().unwrap()).unwrap_err();
    assert!(
        err.contains("no_existe.toml"),
        "the error names the path: {err}"
    );
    let guarda = fixture("walkthrough-roto");
    let roto = guarda.path().join("mcview-walkthrough-roto.toml");
    std::fs::write(&roto, "title = [esto no es toml\n").unwrap();
    let err = walkthrough_load(roto.to_str().unwrap()).unwrap_err();
    assert!(err.contains("cannot parse"), "a TOML failure: {err}");
    let _ = std::fs::remove_file(&roto);
}

// --- verify -------------------------------------------------------

#[test]
fn verify_accepts_the_valid_spec_and_refuses_the_bad_cut() {
    let mut o = oracle();
    let validas = walkthrough_verify(&valid_spec(), &todo_resuelve);
    o.check(|o| &mut o.failures_valid, validas.clone(), "valid SPEC: no failures");
    assert!(validas.is_empty(), "valid SPEC checks out: {validas:?}");
    let malas = walkthrough_verify(&bad_spec(), &todo_resuelve);
    o.check(
        |o| &mut o.failures_bad,
        malas.clone(),
        "bad cut: same list as Python",
    );
    assert_eq!(
        malas,
        vec!["cut after «carril_fantasma»: that lane is not declared".to_owned()],
        "the exact Python message"
    );
}

fn spec_de_un_solo(stage: WalkthroughStage, lanes: Vec<WalkthroughLane>) -> WalkthroughSpec {
    WalkthroughSpec {
        title: Some("t".to_owned()),
        subtitle: None,
        lane: lanes,
        stage: vec![stage],
        cut: vec![],
    }
}

fn carril(id: &str) -> WalkthroughLane {
    WalkthroughLane {
        id: id.to_owned(),
        title: None,
        color: None,
        alternatives: false,
    }
}

fn caja(lane: &str, title: &str, verify: Option<&str>) -> WalkthroughStage {
    WalkthroughStage {
        lane: lane.to_owned(),
        title: Some(title.to_owned()),
        note: None,
        measured: None,
        verify: verify.map(str::to_owned),
        color: None,
    }
}

#[test]
fn verify_reports_each_failure_shape_with_the_python_texts() {
    // A stage with no `verify` cannot be checked.
    let fallas = walkthrough_verify(
        &spec_de_un_solo(caja("a", "s", None), vec![carril("a")]),
        &todo_resuelve,
    );
    assert_eq!(
        fallas,
        vec!["stage «s»: no `verify` — it cannot be checked".to_owned()]
    );
    // A target that resolves to nothing fails, even with no error.
    let nada = |_: &str| (Vec::new(), None);
    let fallas = walkthrough_verify(
        &spec_de_un_solo(caja("a", "s", Some("zz_no_existe")), vec![carril("a")]),
        &nada,
    );
    assert_eq!(
        fallas,
        vec!["stage «s»: «zz_no_existe» does not resolve".to_owned()]
    );
    // …and the resolver error travels after the em dash.
    let con_error = |_: &str| (Vec::new(), Some("huele a homónimo".to_owned()));
    let fallas = walkthrough_verify(
        &spec_de_un_solo(caja("a", "s", Some("zz_no_existe")), vec![carril("a")]),
        &con_error,
    );
    assert_eq!(
        fallas,
        vec!["stage «s»: «zz_no_existe» does not resolve — huele a homónimo".to_owned()]
    );
    // A stage in a lane nobody declared.
    let fallas = walkthrough_verify(
        &spec_de_un_solo(caja("fantasma", "s", Some("mcview.py")), vec![carril("a")]),
        &todo_resuelve,
    );
    assert_eq!(
        fallas,
        vec!["stage «s»: lane «fantasma» not declared".to_owned()]
    );
    // A cut after a lane nobody declared.
    let mut spec = spec_de_un_solo(caja("a", "s", Some("mcview.py")), vec![carril("a")]);
    spec.cut.push(WalkthroughCut {
        after: Some("fantasma".to_owned()),
        text: None,
        kind: None,
        at: None,
        id: None,
    });
    let fallas = walkthrough_verify(&spec, &todo_resuelve);
    assert_eq!(
        fallas,
        vec!["cut after «fantasma»: that lane is not declared".to_owned()]
    );
}

// --- draw ---------------------------------------------------------

/// Minimal well-formedness over the tag skeleton (the acceptance asks
/// for a parsed SVG): balanced tags, `<title>` first child, the
/// accessible name within budget.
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
            stack.push(name.to_owned());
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
fn draw_is_byte_identical_to_the_oracle() {
    let mut o = oracle();
    let mine = walkthrough_draw(&valid_spec(), &o.value().cuts, &o.value().caveats);
    o.check(
        |o| &mut o.svg,
        mine,
        "walkthrough draw over the valid fixture",
    );
}

#[test]
fn draw_parses_with_viewbox_and_one_lane_block_each() {
    let o = oracle();
    let spec = valid_spec();
    let svg = walkthrough_draw(&spec, &o.value().cuts, &o.value().caveats);
    let (title, desc) = check_svg_skeleton(&svg, "walkthrough");
    assert_eq!(title, "recorrido mínimo");
    // Python emits no <g>: each lane is a rounded-rect block (rx=14)
    // with its uppercase title; count those as the lane groups.
    let bloques = svg.matches("rx=\"14\"").count();
    println!("lanes in the SPEC: {}", spec.lane.len());
    println!("lane blocks (rx=14) in the SVG: {bloques}");
    assert_eq!(bloques, spec.lane.len(), "one block per lane");
    for lane in &spec.lane {
        let arriba = lane.title.as_deref().unwrap_or(&lane.id).to_uppercase();
        assert!(
            svg.contains(&arriba),
            "lane {arriba:?} titles the block"
        );
    }
    assert!(
        svg.contains("viewBox=\"0 0 1360 "),
        "viewBox covers the full width"
    );
    let viewbox = svg
        .split("viewBox=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap_or("");
    println!("viewBox: {viewbox}");
    let fondo = svg
        .split("<rect width=\"1360\" height=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap_or("");
    println!("background height: {fondo}");
    assert_eq!(
        viewbox,
        format!("0 0 1360 {fondo}"),
        "viewBox matches the measured canvas"
    );
    let esperado = format!(
        "cuatro cajas en dos carriles {} stages grouped into {} lanes, with 1 cut(s) where the flow is dispatched by name. {} caveat(s) stated at the foot.",
        spec.stage.len(),
        spec.lane.len(),
        o.value().caveats.len(),
    );
    println!("desc: {desc}");
    assert_eq!(desc, esperado, "<desc> declares the measured counts");
    // One arrow inside the ordered lane, none across ALTERNATIVAS;
    // one cut band under the lane it follows.
    let flechas = svg.matches("marker-end").count();
    let bandas = svg.matches("stroke-dasharray=\"9 6\"").count();
    println!("arrows: {flechas}, cut bands: {bandas}");
    assert_eq!((flechas, bandas), (1, 1));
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
fn draw_is_deterministic() {
    let o = oracle();
    let spec = valid_spec();
    let a = walkthrough_draw(&spec, &o.value().cuts, &o.value().caveats);
    let b = walkthrough_draw(&spec, &o.value().cuts, &o.value().caveats);
    assert_eq!(a, b, "two runs differ");
}

// --- to_png -------------------------------------------------------

#[test]
fn to_png_without_a_converter_writes_nothing() {
    let o = oracle();
    let svg = walkthrough_draw(&valid_spec(), &o.value().cuts, &o.value().caveats);
    let guarda = fixture("walkthrough");
    let destino = guarda.path().join("mcview-walkthrough-sin-conversor.png");
    let _ = std::fs::remove_file(&destino);
    let _ = std::fs::remove_file(destino.with_extension("png.svg"));
    // The None branch, forced: this machine HAS rsvg-convert, so the
    // branch is measured by passing no converter explicitly.
    let hecho = walkthrough_to_png_with(&svg, destino.to_str().unwrap(), None);
    assert_eq!(hecho, None, "no converter means no file");
    assert!(!destino.exists(), "no PNG was created");
    assert!(
        !destino.with_extension("png.svg").exists(),
        "no sidecar left behind"
    );
}

#[test]
fn to_png_writes_a_file_through_the_real_converter() {
    let conv = walkthrough_converter();
    println!("converter on PATH: {conv:?}");
    let conv = conv.expect("this machine must bring rsvg-convert to measure the positive branch");
    assert!(
        conv.trim_end_matches(".exe").ends_with("rsvg-convert"),
        "the measured converter is {conv}"
    );
    let o = oracle();
    let svg = walkthrough_draw(&valid_spec(), &o.value().cuts, &o.value().caveats);
    let guarda = fixture("walkthrough");
    let destino = guarda.path().join("mcview-walkthrough.png");
    let _ = std::fs::remove_file(&destino);
    let hecho = walkthrough_to_png(&svg, destino.to_str().unwrap());
    assert_eq!(hecho, Some(destino.to_str().unwrap().to_owned()));
    let bytes = std::fs::read(&destino).expect("the PNG exists");
    println!("PNG: {} bytes", bytes.len());
    assert!(
        bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
        "the file is a real PNG"
    );
    assert!(
        !destino.with_extension("png.svg").exists(),
        "the sidecar is removed afterwards"
    );
    let _ = std::fs::remove_file(&destino);
}
