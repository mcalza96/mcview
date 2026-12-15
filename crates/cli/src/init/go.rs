use std::path::Path;
use super::common::{Findings, WalkDir};

/// Ruta del módulo del `go.mod` de `root` (`module example.com/m`):
/// `""` sin manifiesto o sin línea `module`. Solo la primera línea que
/// manda vale, como `go list -m`.
pub(crate) fn go_module_of(root: &Path) -> String {
    let text = match std::fs::read_to_string(root.join("go.mod")) {
        Ok(t) => t,
        Err(_) => return String::new(),
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("module") {
            let path = rest.trim();
            if !path.is_empty() && path.chars().all(|c| !c.is_whitespace()) {
                return path.to_owned();
            }
            return String::new();
        }
    }
    String::new()
}

/// Detección Go (T-RUST-19AL): lee la ruta del módulo del `go.mod` raíz.
/// Un repo multilenguaje completo queda fuera del ticket: sin bins ni
/// libs, solo el módulo como nota de auditoría.
pub(crate) fn detect_go(root: &Path, _walked: &[WalkDir], out: &mut Findings) {
    let module = go_module_of(root);
    if !module.is_empty() {
        out.notes.push(format!("go.mod module {module}"));
    }
    out.go_module = module;
}
