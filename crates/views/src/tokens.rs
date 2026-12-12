//! Tokens — the tool's single palette, in semantic roles.
//!
//! Rust mirror of `render/tokens.py`. One palette, two chrome themes
//! (`LIGHT`/`DARK`) plus the two scales that deliberately keep their own
//! hues (`STATUS` liveness levels, `TONES` one hue per repository).
//! `css_vars` generates the four themed blocks instead of hand-keeping
//! them, with the same role order Python's dicts carry so the output is
//! byte-identical to the oracle.

use std::collections::BTreeMap;

/// Chrome roles in Python's `LIGHT` insertion order.
pub const LIGHT: [(&str, &str); 14] = [
    ("ground", "#F7F8F7"),
    ("panel", "#FFFFFF"),
    ("ink", "#151B19"),
    ("ink_soft", "#3D4744"),
    ("muted", "#68736E"),
    ("soft", "#95A09B"),
    ("rule", "#DDE3E0"),
    ("edge", "#95A09B"),
    ("accent", "#0F6E5C"),
    ("accent_soft", "#E4EFEB"),
    ("warn", "#9A6B1F"),
    ("warn_soft", "#F6EEDF"),
    ("warn_ink", "#7A5316"),
    ("dead", "#8C3B36"),
];

/// Chrome roles in Python's `DARK` insertion order.
pub const DARK: [(&str, &str); 14] = [
    ("ground", "#101513"),
    ("panel", "#161D1A"),
    ("ink", "#E4EAE7"),
    ("ink_soft", "#B9C4BF"),
    ("muted", "#8A9791"),
    ("soft", "#6E7A75"),
    ("rule", "#242C29"),
    ("edge", "#6E7A75"),
    ("accent", "#5FBFA6"),
    ("accent_soft", "#172B26"),
    ("warn", "#D2A354"),
    ("warn_soft", "#2A2318"),
    ("warn_ink", "#E8C88A"),
    ("dead", "#D98882"),
];

/// Census liveness levels in Python's `STATUS` insertion order.
pub const STATUS: [(&str, &str); 7] = [
    ("ALIVE_PROVEN", "#22c55e"),
    ("ALIVE_PRODUCT", "#38bdf8"),
    ("ALIVE_PRODUCT_WEAK", "#a78bfa"),
    ("ALIVE_NOT_PRODUCT", "#facc15"),
    ("ALIVE_BY_NESTING", "#fb923c"),
    ("DEAD_CANDIDATE", "#f43f5e"),
    ("", "#64748b"),
];

/// One hue per repository in the weave.
pub const TONES: [&str; 5] = ["#0F6E5C", "#B26A00", "#5B4BC4", "#B03A5B", "#20707F"];

fn block(pal: &[(&str, &str)], names: Option<&BTreeMap<String, String>>) -> String {
    pal.iter()
        .map(|(k, v)| {
            let name = names
                .and_then(|n| n.get(*k))
                .map(String::as_str)
                .unwrap_or(*k)
                .replace('_', "-");
            format!("--{name}:{v};")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The four themed blocks, generated instead of hand-kept.
///
/// `names` renames a role for a surface that already speaks another
/// vocabulary (the canvas says `--bg`/`--fg`/`--sub`). Mirrors
/// `tokens.css_vars`, including the `data-theme` attribute default.
pub fn css_vars(names: Option<&BTreeMap<String, String>>, attr: &str) -> String {
    format!(
        ":root{{ {} }}\n@media (prefers-color-scheme: dark){{ :root{{ {} }} }}\n:root[{attr}=\"dark\"]{{ {} }}\n:root[{attr}=\"light\"]{{ {} }}\n",
        block(&LIGHT, names),
        block(&DARK, names),
        block(&DARK, names),
        block(&LIGHT, names),
    )
}
