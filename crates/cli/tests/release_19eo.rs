//! Candado T-RUST-19EO: los dos instaladores de Mac se compilan en un
//! solo trabajo (`macos-latest` una sola vez en la matriz de `build`),
//! porque en arm64 el target de Intel ya era compilación cruzada y
//! GitHub tarda en entregar una segunda máquina `macos-latest`. Los
//! cuatro targets de `SUPPORTED_TARGETS` (`scripts/install.sh`) siguen
//! cubiertos, la prueba rápida corre solo sobre el binario nativo de
//! cada máquina (en Mac, arm64) y ningún paso tolera el fallo de un
//! target: `publish` no puede salir con un instalador menos.

mod common;

use common::repo_root;
use std::fs;

fn leer(rel: &str) -> String {
    fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// Bloques de la matriz `include:` de `build`: texto entre cada
/// `- os:` y el siguiente `- os:` (o la clave `steps:` que lo cierra).
fn bloques_matriz(texto: &str) -> Vec<String> {
    let lineas: Vec<&str> = texto.lines().collect();
    let mut inicios: Vec<usize> = lineas
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_start().starts_with("- os:"))
        .map(|(i, _)| i)
        .collect();
    if inicios.is_empty() {
        return Vec::new();
    }
    let fin_matriz = lineas
        .iter()
        .enumerate()
        .skip(inicios[0])
        .find(|(_, l)| l.trim() == "steps:")
        .map(|(i, _)| i)
        .unwrap_or(lineas.len());
    inicios.push(fin_matriz);
    inicios
        .windows(2)
        .map(|par| lineas[par[0]..par[1]].join("\n"))
        .collect()
}

fn supported_targets() -> Vec<String> {
    let install = leer("scripts/install.sh");
    let linea = install
        .lines()
        .find(|l| l.starts_with("SUPPORTED_TARGETS="))
        .expect("SUPPORTED_TARGETS en scripts/install.sh");
    linea
        .strip_prefix("SUPPORTED_TARGETS=")
        .unwrap()
        .trim()
        .trim_matches('"')
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[test]
fn un_solo_trabajo_macos_cubre_los_dos_targets_de_mac() {
    let texto = leer(".github/workflows/release.yml");
    let bloques = bloques_matriz(&texto);
    assert_eq!(
        bloques.len(),
        3,
        "una entrada de matriz por máquina (Linux, Mac, Windows):\n{texto}"
    );
    assert_eq!(
        texto.matches("os: macos-latest").count(),
        1,
        "`macos-latest` aparece una sola vez en la matriz:\n{texto}"
    );
    let mac: Vec<&String> = bloques
        .iter()
        .filter(|b| b.contains("macos-latest"))
        .collect();
    assert_eq!(mac.len(), 1, "un solo bloque de Mac:\n{texto}");
    for target in ["aarch64-apple-darwin", "x86_64-apple-darwin"] {
        assert!(
            mac[0].contains(target),
            "el bloque de Mac compila {target}:\n{}",
            mac[0]
        );
    }
}

#[test]
fn los_cuatro_targets_publicados_estan_en_la_matriz() {
    let texto = leer(".github/workflows/release.yml");
    let bloques = bloques_matriz(&texto);
    let soportados = supported_targets();
    assert_eq!(soportados.len(), 4, "SUPPORTED_TARGETS: {soportados:?}");
    for target in &soportados {
        let cuantos = bloques.iter().filter(|b| b.contains(target.as_str())).count();
        assert_eq!(
            cuantos, 1,
            "{target} está en exactamente un bloque de la matriz (hay {cuantos}):\n{texto}"
        );
    }
    // Nombres publicados sin cambio: el empaquetado arma
    // `mcview-<versión>-<target>` con su `.sha256` por cada target.
    assert!(
        texto.contains("DIST=\"mcview-${VERSION}-${target}\""),
        "el nombre publicado sigue siendo mcview-<versión>-<target>:\n{texto}"
    );
    assert!(
        texto.contains("${DIST}.tar.gz.sha256") && texto.contains("${DIST}.zip.sha256"),
        "cada archivo sigue llevando su `.sha256`:\n{texto}"
    );
}

#[test]
fn el_humo_corre_solo_sobre_el_binario_nativo() {
    let texto = leer(".github/workflows/release.yml");
    let humo: Vec<&str> = texto
        .lines()
        .filter(|l| l.contains("scripts/humo.sh"))
        .collect();
    assert_eq!(humo.len(), 1, "una sola invocación de humo.sh: {humo:?}");
    assert!(
        humo[0].contains("${{ matrix.native }}"),
        "el humo corre sobre el target nativo de la máquina: {}",
        humo[0]
    );
    let bloques = bloques_matriz(&texto);
    let mac = bloques
        .iter()
        .find(|b| b.contains("macos-latest"))
        .expect("bloque de Mac");
    assert!(
        mac.contains("native: aarch64-apple-darwin"),
        "en Mac el nativo es arm64 y el de Intel no se ejecuta:\n{mac}"
    );
}

#[test]
fn si_falla_un_target_el_trabajo_falla_y_publish_no_sale() {
    let texto = leer(".github/workflows/release.yml");
    assert!(
        !texto.contains("continue-on-error"),
        "ningún paso puede tolerar el fallo de un target:\n{texto}"
    );
    assert!(
        texto.contains("for target in ${{ matrix.targets }}"),
        "la misma lista de pasos recorre los targets de cada máquina:\n{texto}"
    );
    assert!(
        texto.contains("needs: [build]"),
        "`publish` depende de `build`: si un target falla, no sale:\n{texto}"
    );
    assert!(
        texto.contains("if: startsWith(github.ref, 'refs/tags/v')"),
        "`publish` sigue corriendo solo con una etiqueta `v*`:\n{texto}"
    );
}
