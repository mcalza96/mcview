//! Figure — the root of an SVG figure with readable-without-eyes metadata.
//!
//! Rust mirror of `render/figure.py`. Three rules travel with the code:
//! `<title>` first child and short, `<desc>` stating what the figure
//! shows (not what it looks like), ids prefixed by `uid`. The escape
//! matches Python's `html.escape(s, quote=True)`.

/// The longest accessible name; anything longer moves its full text
/// into `<desc>` instead of being silently truncated.
pub const TITLE_MAX: usize = 60;

/// Python `html.escape(s, quote=True)`: `&`, `<`, `>`, `"` and `'`, más la
/// parte de T-SEG-01 que el HTML no escapa solo: un control (salvo los
/// blancos que la estructura del documento sí usa: `\t`, `\n`, `\r`), un
/// C1, un separador o un invisible/de dirección de
/// [`crate::display::is_forbidden`] se escribe visible (`\u{200b}`), para
/// que un nombre del repositorio no pueda hacerse pasar por otra cosa ni
/// siquiera dentro de una etiqueta. Un texto normal sale byte a byte como
/// salía.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            c if crate::display::is_forbidden(c) && !matches!(c, '\t' | '\n' | '\r') => {
                out.push_str(&format!("\\u{{{:x}}}", c as u32))
            }
            _ => out.push(c),
        }
    }
    out
}

fn fmt0(v: f64) -> String {
    format!("{v:.0}")
}

/// The opening tag plus `<title>`/`<desc>`. `uid` prefixes every id in
/// the figure. Mirrors `figure.open_svg`, including the long-title
/// rule (first 59 chars, rstripped, plus `…`, full text kept in desc).
#[allow(clippy::too_many_arguments)]
pub fn open_svg(
    uid: &str,
    width: f64,
    height: f64,
    title: &str,
    desc: &str,
    view_box: Option<&str>,
    extra: &str,
) -> String {
    let vb = view_box
        .map(str::to_owned)
        .unwrap_or_else(|| format!("0 0 {} {}", fmt0(width), fmt0(height)));
    let chars: Vec<char> = title.chars().collect();
    let corto = if chars.len() <= TITLE_MAX {
        title.to_owned()
    } else {
        let head: String = chars[..TITLE_MAX - 1].iter().collect();
        format!("{}…", head.trim_end())
    };
    let completo = if corto == title {
        desc.to_owned()
    } else {
        format!("{title}. {desc}")
    };
    let extra_attr = if extra.is_empty() {
        String::new()
    } else {
        format!(" {extra}")
    };
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{vb}\" width=\"{}\" height=\"{}\" role=\"img\" aria-labelledby=\"{uid}-t {uid}-d\"{extra_attr}><title id=\"{uid}-t\">{}</title><desc id=\"{uid}-d\">{}</desc>",
        fmt0(width),
        fmt0(height),
        escape(&corto),
        escape(&completo),
    )
}

/// A per-element tooltip, which only works wrapped around its element
/// (inside its `<g>`). Mirrors `figure.node_title`.
pub fn node_title(text: &str) -> String {
    format!("<title>{}</title>", escape(text))
}
