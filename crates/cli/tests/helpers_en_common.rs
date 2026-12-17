//! Candado T-RUST-19CM: los helpers de test compartidos viven UNA sola vez,
//! en `tests/common/mod.rs` de su crate. La lista de pendientes solo se achica.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Helpers que solo pueden definirse en `tests/common/mod.rs` (T-RUST-19CM, Do 1).
const HELPERS: &[&str] = &[
    "bin",
    "repo_root",
    "Dir",
    "config",
    "sym",
    "fixture",
    "run",
    "exact_floats",
    "hechos",
    "sites_named",
    "dead",
];

/// Archivos que todavía definen un helper de la lista fuera de `common/`.
/// Solo puede achicarse: si un archivo ya no viola la regla, se borra de aquí.
const PENDIENTES: &[&str] = &[
    "crates/cli/tests/aviso_convencion.rs",
    "crates/cli/tests/cache_three_runs_homonyms_19f.rs",
    "crates/cli/tests/cache_three_runs_ts.rs",
    "crates/cli/tests/diff_new_edges.rs",
    "crates/cli/tests/generated.rs",
    "crates/cli/tests/hook_grok.rs",
    "crates/cli/tests/hook_shell.rs",
    "crates/cli/tests/init.rs",
    "crates/cli/tests/latency.rs",
    "crates/cli/tests/mcp.rs",
    "crates/cli/tests/parity.rs",
    "crates/cli/tests/plugin_19ar_retorno.rs",
    "crates/cli/tests/primitives.rs",
    "crates/cli/tests/signals.rs",
    "crates/extract/tests/cache_compact.rs",
    "crates/extract/tests/cache_parity.rs",
    "crates/extract/tests/extract_bin.rs",
    "crates/extract/tests/python_facts.rs",
    "crates/extract/tests/rust_19w.rs",
    "crates/extract/tests/rust_facts.rs",
    "crates/extract/tests/rust_resolve.rs",
    "crates/extract/tests/ts_parity.rs",
    "crates/facts/tests/config_parity.rs",
    "crates/graph/tests/build_script.rs",
    "crates/graph/tests/external_trait.rs",
    "crates/graph/tests/go_19am.rs",
    "crates/graph/tests/impl_externo_19m.rs",
    "crates/graph/tests/macro_uso_19ae.rs",
    "crates/graph/tests/metodos_nativos_19av.rs",
    "crates/graph/tests/parity.rs",
    "crates/graph/tests/plugin_19ar.rs",
    "crates/graph/tests/py_pep562.rs",
    "crates/graph/tests/receiver_cross_file.rs",
    "crates/graph/tests/rust_19bf.rs",
    "crates/graph/tests/rust_19bo.rs",
    "crates/graph/tests/test_area_impl_19ae.rs",
    "crates/graph/tests/trait_dispatch.rs",
    "crates/graph/tests/ts_alcance_19c.rs",
    "crates/graph/tests/ts_barrel_19n.rs",
    "crates/graph/tests/ts_package_imports_19ap.rs",
    "crates/graph/tests/ts_tipo_valor_19ag.rs",
    "crates/graph/tests/ts_tsconfig_paths.rs",
    "crates/graph/tests/ts_wildcard_19ac.rs",
    "crates/index/tests/nested_git.rs",
    "crates/views/tests/diff_parity.rs",
    "crates/views/tests/generated_18k.rs",
    "crates/views/tests/heatmap_parity.rs",
    "crates/views/tests/orient_consumption_parity.rs",
    "crates/views/tests/page_parity.rs",
    "crates/views/tests/rust_19bo.rs",
    "crates/views/tests/seams_parity.rs",
    "crates/views/tests/services_route_locks_parity.rs",
];

/// Los `tests/*.rs` de cada crate (los de `tests/common/` no entran).
fn test_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut crates: Vec<PathBuf> = fs::read_dir(root.join("crates"))
        .expect("crates/")
        .flatten()
        .map(|e| e.path())
        .collect();
    crates.sort();
    for crate_dir in crates {
        let Ok(entries) = fs::read_dir(crate_dir.join("tests")) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "rs"))
            .collect();
        files.sort();
        out.extend(files);
    }
    out
}

/// Helpers de la lista definidos en el nivel superior del archivo. Rustfmt deja
/// los ítems de nivel superior en la columna 0; lo anidado va sangrado.
fn definidos(src: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    for line in src.lines() {
        let line = line.strip_prefix("pub ").unwrap_or(line);
        let Some(rest) = line
            .strip_prefix("fn ")
            .or_else(|| line.strip_prefix("struct "))
        else {
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if let Some(h) = HELPERS.iter().find(|h| **h == name) {
            out.push(*h);
        }
    }
    out
}

fn violaciones(files: &[(String, Vec<&'static str>)], pendientes: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let actual: BTreeSet<(&str, &str)> = files
        .iter()
        .flat_map(|(f, hs)| hs.iter().map(move |h| (f.as_str(), *h)))
        .collect();
    for (f, h) in &actual {
        if !pendientes.contains(f) {
            out.push(format!(
                "{f}: define `{h}` fuera de tests/common/; usa `common::{h}` (mod common; use common::*;)"
            ));
        }
    }
    for f in pendientes {
        if !actual.iter().any(|(af, _)| af == f) {
            out.push(format!("{f}: ya no viola la regla; bórralo de PENDIENTES"));
        }
    }
    out
}

#[test]
fn helpers_de_test_solo_en_common() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let files: Vec<(String, Vec<&'static str>)> = test_files(&root)
        .iter()
        .map(|p| {
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            (rel, definidos(&fs::read_to_string(p).unwrap()))
        })
        .collect();
    let errores = violaciones(&files, PENDIENTES);
    assert!(errores.is_empty(), "\n{}", errores.join("\n"));
}

#[test]
fn candado_detecta_violacion_nueva_y_entrada_vieja() {
    let nueva = vec![("crates/x/tests/nuevo.rs".to_owned(), vec!["bin"])];
    let errores = violaciones(&nueva, &[]);
    assert!(
        errores.iter().any(|e| e.contains("`bin`") && e.contains("common::bin")),
        "una copia nueva de bin debe fallar con qué usar: {errores:?}"
    );

    let sin_violar = vec![("crates/x/tests/viejo.rs".to_owned(), vec![])];
    let errores = violaciones(&sin_violar, &["crates/x/tests/viejo.rs"]);
    assert!(
        errores.iter().any(|e| e.contains("bórralo de PENDIENTES")),
        "una entrada que ya no viola debe fallar: {errores:?}"
    );

    let migrado = vec![("crates/x/tests/viejo.rs".to_owned(), vec!["bin"])];
    assert!(
        violaciones(&migrado, &["crates/x/tests/viejo.rs"]).is_empty(),
        "lista y árbol de acuerdo: verde"
    );
}
