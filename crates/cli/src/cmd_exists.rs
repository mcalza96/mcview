use super::cmd_common::{json_for_display, py_float};
use mcview_views::display::display;
use mcview_index::Index;

/// T-RUST-19GN: the compared/not-compared split, as additive JSON fields
/// (`compared` / `not_compared`) — present only when some candidate
/// functions were too small to compare by shape, so an answer where
/// everything was compared keeps its exact shape. Shared by the CLI
/// `--json` and the MCP tool, which carry the same datum.
pub(crate) fn add_compared_counts(v: &mut serde_json::Value, new: usize, too_small: usize) {
    if too_small == 0 {
        return;
    }
    if let serde_json::Value::Object(m) = v {
        m.insert(
            "compared".to_owned(),
            serde_json::json!(new.saturating_sub(too_small)),
        );
        m.insert("not_compared".to_owned(), serde_json::json!(too_small));
    }
}

/// `mcview.py --exists`: lee el candidato (o stdin con `-`), consulta el
/// índice de `mcview-index` y reporta. Un archivo que no se puede leer
/// sale con código 1 y el errno visible; el traceback de CPython es el
/// delta declarado.
/// The candidate's language comes from its extension, or `--lang` (T-RUST-19CJ);
/// an extension no language reads exits 2 instead of answering «nothing
/// similar», which would read as «it does not exist».
pub(crate) fn run_exists(cfg_path: &str, file_arg: &str, lang: Option<&str>, json: bool) {
    use std::io::Read;
    let (src, rel) = if file_arg == "-" {
        let mut s = String::new();
        match std::io::stdin().lock().read_to_string(&mut s) {
            Ok(_) => (s, "<stdin>".to_owned()),
            Err(e) => {
                eprintln!("{e}");
                super::cmd_common::warn_state_link();
                std::process::exit(1);
            }
        }
    } else {
        match std::fs::read_to_string(file_arg) {
            Ok(s) => (s, file_arg.to_owned()),
            Err(e) => {
                eprintln!("{e}");
                super::cmd_common::warn_state_link();
                std::process::exit(1);
            }
        }
    };
    let lang = match Index::exists_language(&rel, lang) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("mcview: {e}");
            super::cmd_common::warn_state_link();
            std::process::exit(2);
        }
    };
    let r = match Index::exists_from_config(std::path::Path::new(cfg_path), &src, &rel, lang) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            super::cmd_common::warn_state_link();
            std::process::exit(1);
        }
    };
    if json {
        let mut v = json_for_display(serde_json::to_value(&r).unwrap());
        add_compared_counts(&mut v, r.new, r.too_small.len());
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return;
    }
    if r.new == 0 {
        println!("  no {lang} functions or classes found in {}: nothing to compare", display(&rel));
        return;
    }
    // On stderr: the answer on stdout keeps its form for whoever parses it.
    if let Some(note) = mcview_views::duplicates::too_small_note(&r.too_small) {
        eprintln!("  {note}");
    }
    if r.other_names > 0 {
        eprintln!(
            "  {} function(s) with the shape of an existing one but other names inside, not listed",
            r.other_names
        );
    }
    if r.by_shape.is_empty() && r.by_name.is_empty() {
        if r.too_small.is_empty() {
            // Everything was compared: the sentence stays identical.
            println!("  nothing similar among the {} symbols analyzed", r.new);
        } else {
            // T-RUST-19GN: do not claim the un-compared ones were
            // checked. `r.new` counts every candidate symbol, but the
            // too-small ones were never compared by shape (the stderr
            // note above names them); say both counts on stdout, where
            // the claim itself lives.
            let compared = r.new.saturating_sub(r.too_small.len());
            println!(
                "  nothing similar among the {compared} symbols compared by shape ({} too small to compare by shape, not checked for near copies)",
                r.too_small.len()
            );
        }
        return;
    }
    for c in &r.by_shape {
        // T-RUST-19DH: say which signal found it. `shape` keeps the
        // original line verbatim; `calls`/`both` name the second one.
        match c.signal.as_str() {
            "calls" => println!(
                "  ⚠ {}: shares calls/fields with {} (overlap {})",
                display(&c.name),
                display(&c.already_in),
                py_float(c.overlap)
            ),
            "both" => println!(
                "  ⚠ {}: {} shape (jaccard {}) and shares calls/fields with {}",
                display(&c.name),
                display(&c.kind),
                py_float(c.jaccard),
                display(&c.already_in)
            ),
            _ => println!(
                "  ⚠ {}: {} shape (jaccard {}) to {}",
                display(&c.name),
                display(&c.kind),
                py_float(c.jaccard),
                display(&c.already_in)
            ),
        }
    }
    for c in &r.by_name {
        println!(
            "  · {}: there is already a {} with that name in {}",
            display(&c.name),
            display(&c.kind),
            display(&c.already_in)
        );
    }
}
