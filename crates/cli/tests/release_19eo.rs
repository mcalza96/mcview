//! Candado T-RUST-19EO + T-ONB-15: los dos instaladores de Mac se
//! compilan en un solo trabajo (`macos-latest` una sola vez en la
//! matriz de `build`), porque en arm64 el target de Intel ya era
//! compilación cruzada y GitHub tarda en entregar una segunda máquina
//! `macos-latest`. Los seis targets de `SUPPORTED_TARGETS`
//! (`scripts/install.sh`) siguen cubiertos —musl x86_64 en la máquina
//! Linux común y musl ARM64 en una máquina ARM64 de verdad—, el humo
//! corre sobre todo binario que su máquina puede ejecutar (en Mac,
//! solo arm64) y ningún paso tolera el fallo de un target: `publish`
//! no puede salir con un instalador menos. La elección Linux de
//! `install.sh` y de `mcview update` es la misma tabla en los dos
//! archivos, y este candado falla si se separan.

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

/// Valores tras `clave:` en la primera línea del bloque que empieza
/// con esa clave (la línea `targets:` o `smoke:` de una entrada).
fn valores_de(clave: &str, bloque: &str) -> Vec<String> {
    let prefijo = format!("{clave}:");
    bloque
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with(prefijo.as_str()))
        .unwrap_or_else(|| panic!("sin línea {clave}: en el bloque:\n{bloque}"))
        .strip_prefix(prefijo.as_str())
        .unwrap()
        .split_whitespace()
        .map(str::to_owned)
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
        4,
        "una entrada de matriz por máquina (Linux x86_64, Linux ARM64, Mac, Windows):\n{texto}"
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
fn los_seis_targets_publicados_estan_en_la_matriz() {
    let texto = leer(".github/workflows/release.yml");
    let bloques = bloques_matriz(&texto);
    let soportados = supported_targets();
    assert_eq!(soportados.len(), 6, "SUPPORTED_TARGETS: {soportados:?}");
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
fn el_humo_corre_sobre_los_binarios_que_cada_maquina_ejecuta() {
    let texto = leer(".github/workflows/release.yml");
    let humo: Vec<&str> = texto
        .lines()
        .filter(|l| l.contains("scripts/humo.sh"))
        .collect();
    assert_eq!(humo.len(), 1, "una sola invocación de humo.sh: {humo:?}");
    let bucle: Vec<&str> = texto
        .lines()
        .filter(|l| l.contains("for target in ${{ matrix.smoke }}"))
        .collect();
    assert_eq!(
        bucle.len(),
        1,
        "el humo recorre la lista smoke de cada máquina: {bucle:?}"
    );
    let bloques = bloques_matriz(&texto);
    // Cada target del humo es uno de los que esa máquina compila.
    for bloque in &bloques {
        let targets = valores_de("targets", bloque);
        for target in valores_de("smoke", bloque) {
            assert!(
                targets.contains(&target),
                "el humo ejecuta {target}, que la máquina no compila:\n{bloque}"
            );
        }
    }
    let mac = bloques
        .iter()
        .find(|b| b.contains("macos-latest"))
        .expect("bloque de Mac");
    assert_eq!(
        valores_de("smoke", mac),
        ["aarch64-apple-darwin"],
        "en Mac solo se ejecuta arm64; el de Intel no se ejecuta:\n{mac}"
    );
    let linux = bloques
        .iter()
        .find(|b| b.contains("os: ubuntu-latest"))
        .expect("bloque de Linux x86_64");
    assert_eq!(
        valores_de("smoke", linux),
        ["x86_64-unknown-linux-gnu", "x86_64-unknown-linux-musl"],
        "en Linux x86_64 se ejecutan el gnu y el musl:\n{linux}"
    );
    let arm = bloques
        .iter()
        .find(|b| b.contains("ubuntu-24.04-arm"))
        .expect("bloque de Linux ARM64");
    assert_eq!(
        valores_de("smoke", arm),
        ["aarch64-unknown-linux-musl"],
        "la máquina ARM64 ejecuta de verdad el binario que publica:\n{arm}"
    );
}

/// `SOPORTADOS` es la misma lista que `SUPPORTED_TARGETS`, y la tabla
/// Linux de `objetivo_para` (cmd_update.rs) nombra los mismos triples
/// que `detect_target` (install.sh) para las mismas entradas: si una
/// se mueve sin la otra, este candado falla (T-ONB-15).
#[test]
fn install_y_update_eligen_lo_mismo_en_linux() {
    let install = leer("scripts/install.sh");
    let update = leer("crates/cli/src/cmd_update.rs");

    let desde = update.find("const SOPORTADOS").expect("SOPORTADOS");
    let resto = &update[desde..];
    let ini = resto.find('"').expect("comillas de SOPORTADOS");
    let fin = resto[ini + 1..].find('"').expect("cierre de SOPORTADOS");
    let mut de_update: Vec<&str> = resto[ini + 1..ini + 1 + fin].split_whitespace().collect();
    de_update.sort_unstable();
    let mut del_install = supported_targets();
    del_install.sort();
    assert_eq!(
        de_update,
        del_install.iter().map(String::as_str).collect::<Vec<_>>(),
        "SOPORTADOS (cmd_update.rs) y SUPPORTED_TARGETS (install.sh) nombran lo mismo"
    );

    // La detección de musl es el mismo criterio en los dos archivos.
    let region_musl = update
        .split("fn sistema_es_musl()")
        .nth(1)
        .and_then(|resto| resto.split("fn objetivo_para").next())
        .expect("sistema_es_musl en cmd_update.rs");
    for trozo in ["libc.musl-", "\"/lib\"", "\"/usr/lib\""] {
        assert!(region_musl.contains(trozo), "sistema_es_musl busca {trozo}");
        assert!(install.contains(trozo.trim_matches('"')), "install.sh busca {trozo}");
    }

    // Las dos tablas Linux: x86_64 según libc, ARM64 a musl.
    let region_update = update
        .split("fn objetivo_para")
        .nth(1)
        .and_then(|resto| resto.split("fn objetivo()").next())
        .expect("objetivo_para en cmd_update.rs");
    let region_install = install
        .split("detect_target()")
        .nth(1)
        .and_then(|resto| resto.split("sin_binario()").next())
        .expect("detect_target en install.sh");
    for (region, quien) in [(region_update, "cmd_update"), (region_install, "install.sh")] {
        for triple in [
            "x86_64-unknown-linux-musl",
            "x86_64-unknown-linux-gnu",
            "aarch64-unknown-linux-musl",
        ] {
            assert!(region.contains(triple), "{quien} elige {triple}:\n{region}");
        }
    }
    assert!(
        region_install.contains("Linux/x86_64|Linux/amd64)"),
        "install.sh distingue x86_64 según la libc:\n{region_install}"
    );
    assert!(
        region_install.contains("Linux/arm64|Linux/aarch64)"),
        "install.sh cubre Linux ARM64:\n{region_install}"
    );
    assert!(
        region_update.contains("(\"linux\", \"x86_64\") if musl"),
        "update distingue x86_64 musl:\n{region_update}"
    );
    assert!(
        region_update.contains("(\"linux\", \"aarch64\" | \"arm64\")"),
        "update cubre Linux ARM64:\n{region_update}"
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
