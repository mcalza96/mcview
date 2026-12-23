//! Candado T-RUST-19ES: nadie crea carpetas con la llamada directa al
//! temporal del sistema fuera de los ayudantes designados. La lista de
//! excepciones solo puede achicarse: si una excepción se arregla y deja
//! de aparecer, la lista se recorta en el mismo cambio y esta prueba
//! vuelve a pasar; si aparece un uso nuevo, falla acá.
//!
//! La guarda misma se prueba una sola vez, en proceso hijo, en los
//! tests unitarios de `mcview_golden::tmp_test` (borra al caer;
//! conserva con `MCVIEW_TEST_KEEP=1`): acá solo se vigila que nadie
//! cree carpetas fuera de esa guarda.

mod common;
use common::*;
use std::collections::BTreeMap;
use std::path::Path;

/// El único archivo que sí puede nombrar la llamada directa: la
/// guarda compartida de `mcview_golden::tmp_test`, con su conteo
/// exacto. Todos los demás llegan a ella por `common::fixture`,
/// `crate::tmp_test::fixture` o `TempDir` de xtask.
const AYUDANTES: &[(&str, usize)] = &[("crates/golden/src/tmp_test.rs", 1)];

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
