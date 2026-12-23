//! Candado T-RUST-19ES: nadie crea carpetas con la llamada directa al
//! temporal del sistema fuera de los ayudantes designados. La lista de
//! excepciones solo puede achicarse: si una excepción se arregla y deja
//! de aparecer, la lista se recorta en el mismo cambio y esta prueba
//! vuelve a pasar; si aparece un uso nuevo, falla acá.
//!
//! La guarda de `common::fixture` además se prueba en proceso hijo
//! (borra al caer; conserva con `MCVIEW_TEST_KEEP=1`), porque el entorno
//! es del proceso entero y fijar la variable acá interferiría con las
//! pruebas hermanas del mismo binario.

mod common;
use common::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn guarda_hijo() {
    // Hijo del padre de abajo (y, sin variables pedidas, prueba suelta).
    let dir = fixture("guarda-hijo");
    let ruta = dir.0.clone();
    drop(dir);
    if conservar_temporales() {
        assert!(ruta.is_dir(), "con keep la carpeta queda: {}", ruta.display());
        println!("GUARDA-QUEDO {}", ruta.display());
    } else {
        assert!(!ruta.exists(), "la guarda borra al caer: {}", ruta.display());
        println!("GUARDA-BORRADA");
    }
}

fn corre_hijo(keep: bool) -> String {
    let exe = std::env::current_exe().expect("test exe");
    let mut cmd = Command::new(exe);
    cmd.args(["--exact", "guarda_hijo", "--nocapture"])
        .env_remove("MCVIEW_TEST_KEEP");
    if keep {
        cmd.env("MCVIEW_TEST_KEEP", "1");
    }
    let out = cmd.output().expect("hijo corre");
    assert!(
        out.status.success(),
        "hijo: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn guarda_borra_y_respeta_keep() {
    let sin = corre_hijo(false);
    assert!(sin.contains("GUARDA-BORRADA"), "{sin}");
    let con = corre_hijo(true);
    let linea = con
        .lines()
        .find_map(|l| l.strip_prefix("GUARDA-QUEDO "))
        .expect("el hijo con keep imprime la ruta");
    let ruta = PathBuf::from(linea.trim());
    assert!(ruta.is_dir(), "con MCVIEW_TEST_KEEP=1 queda: {}", ruta.display());
    std::fs::remove_dir_all(&ruta).expect("el padre limpia lo conservado");
}

/// Archivos que sí pueden nombrar la llamada directa: los ayudantes
/// designados (uno por crate en `tests/common`, uno por crate en `src`
/// para sus tests unitarios, y el de `xtask`) con su conteo exacto.
const AYUDANTES: &[(&str, usize)] = &[
    ("crates/cli/tests/common/mod.rs", 1),
    ("crates/views/tests/common/mod.rs", 1),
    ("crates/extract/tests/common/mod.rs", 1),
    ("crates/facts/tests/common/mod.rs", 1),
    ("crates/graph/tests/common/mod.rs", 1),
    ("crates/index/tests/common/mod.rs", 1),
    ("crates/golden/tests/common/mod.rs", 1),
    ("crates/cli/src/tmp_test.rs", 1),
    ("crates/extract/src/tmp_test.rs", 1),
    ("crates/facts/src/tmp_test.rs", 1),
    ("crates/graph/src/tmp_test.rs", 1),
    ("crates/index/src/tmp_test.rs", 1),
    ("xtask/src/util.rs", 1),
];

/// Usos de producción que no son carpetas de test: no pasan por la
/// guarda. Achicar esta lista es bienvenido; agrandarla, no.
const EXCEPCIONES: &[(&str, usize)] = &[
    // `with_ref_index`: worktree efímero de git, con su limpieza propia.
    ("crates/index/src/lib.rs", 1),
    // `TmpDir::crear` del instalador: temporal propio con guarda y Drop.
    ("crates/cli/src/cmd_update.rs", 1),
];

const PROPIO: &str = "crates/cli/tests/temp_dir_convencion_19es.rs";

fn recorrer(dir: &Path, prefijo: &str, out: &mut BTreeMap<String, usize>) {
    let mut subdirs = Vec::new();
    for entrada in std::fs::read_dir(dir).expect("read_dir") {
        let entrada = entrada.expect("entrada");
        let ruta = entrada.path();
        if ruta.is_dir() {
            subdirs.push((ruta, entrada.file_name().to_string_lossy().into_owned()));
            continue;
        }
        if ruta.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let rel = format!("{prefijo}{}", entrada.file_name().to_string_lossy());
        if rel == PROPIO {
            continue;
        }
        let texto = std::fs::read_to_string(&ruta).expect("leer fuenta");
        let n = texto
            .lines()
            .filter(|l| {
                let codigo = l.split("//").next().unwrap_or("");
                codigo.contains("temp_dir()")
            })
            .count();
        if n > 0 {
            out.insert(rel, n);
        }
    }
    for (sub, nombre) in subdirs {
        recorrer(&sub, &format!("{prefijo}{nombre}/"), out);
    }
}

#[test]
fn nadie_usa_el_temporal_directo_fuera_de_los_ayudantes() {
    let raiz = repo_root();
    let mut hallazgos: BTreeMap<String, usize> = BTreeMap::new();
    let crates_dir = raiz.join("crates");
    let mut nombres: Vec<String> = std::fs::read_dir(&crates_dir)
        .expect("crates")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    nombres.sort();
    for nombre in &nombres {
        for sub in ["src", "tests"] {
            let dir = crates_dir.join(nombre).join(sub);
            if dir.is_dir() {
                let prefijo = format!("crates/{nombre}/{sub}/");
                recorrer(&dir, &prefijo, &mut hallazgos);
            }
        }
    }
    let xt = raiz.join("xtask/src");
    recorrer(&xt, "xtask/src/", &mut hallazgos);

    let permitidos: BTreeMap<&str, usize> =
        AYUDANTES.iter().chain(EXCEPCIONES.iter()).copied().collect();
    let fuera: Vec<&String> = hallazgos
        .keys()
        .filter(|r| !permitidos.contains_key(r.as_str()))
        .collect();
    assert!(
        fuera.is_empty(),
        "llamada directa al temporal fuera de los ayudantes: {fuera:?}"
    );
    for (ruta, esperado) in &permitidos {
        assert_eq!(
            hallazgos.get(*ruta),
            Some(esperado),
            "la lista solo se achica: {ruta} ya no aparece o cambió su              conteo; recorta o justifica su entrada"
        );
    }
}
