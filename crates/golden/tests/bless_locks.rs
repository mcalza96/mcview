//! Candado (a) del ticket: con `MCVIEW_BLESS=1` un golden alterado a mano se
//! reescribe y la prueba vuelve a pasar; sin la variable el mismo golden
//! alterado hace fallar la prueba (rojo → verde).
//!
//! `MCVIEW_BLESS` es una variable de entorno del proceso y los tests corren en
//! hilos: todo lo que la lee o la escribe en este binario pasa por `ENV`.

use mcview_golden::{assert_bytes, bless, write_if_changed, Golden};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static ENV: Mutex<()> = Mutex::new(());

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-golden-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn seed(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("mkdir");
    }
    std::fs::write(path, bytes).expect("seed golden");
}

/// Corre `f` con `MCVIEW_BLESS` fijada (o ausente) y restaura el entorno.
fn with_bless<R>(value: Option<&str>, f: impl FnOnce() -> R) -> R {
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    match value {
        Some(v) => std::env::set_var("MCVIEW_BLESS", v),
        None => std::env::remove_var("MCVIEW_BLESS"),
    }
    let out = f();
    std::env::remove_var("MCVIEW_BLESS");
    out
}

#[test]
fn sin_bless_un_golden_alterado_falla() {
    let dir = temp_dir("lock-a-rojo");
    let path = dir.join("sample.json");
    seed(&path, b"{\"want\":true}");
    let err = with_bless(None, || {
        std::panic::catch_unwind(|| assert_bytes(&path, b"{\"want\":false}", "lock-a"))
    })
    .expect_err("an altered golden must fail without bless");
    assert!(
        err.downcast_ref::<String>().is_some() || err.downcast_ref::<&str>().is_some(),
        "expected an assert panic, got {err:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn con_bless_reescribe_y_la_prueba_pasa() {
    let dir = temp_dir("lock-a-verde");
    let path = dir.join("sample.json");
    seed(&path, b"stale bytes");
    let fresh = b"{\"fresh\":true}";
    with_bless(Some("1"), || {
        assert_bytes(&path, fresh, "lock-a-bless");
    });
    assert_eq!(std::fs::read(&path).expect("read back"), fresh);
    // Sin bless, el golden ya coincide.
    with_bless(None, || assert_bytes(&path, fresh, "lock-a-green"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Model {
    name: String,
    n: u32,
}

#[test]
fn con_bless_un_campo_alterado_se_reescribe_y_sin_bless_falla() {
    let dir = temp_dir("lock-a-campo");
    let path = dir.join("model.json");
    seed(&path, b"{\"name\":\"viejo\",\"n\":1}\n");
    let actual = Model { name: "nuevo".to_owned(), n: 7 };

    // Rojo: sin bless el campo alterado no coincide.
    let err = with_bless(None, || {
        std::panic::catch_unwind(|| {
            let mut g = Golden::<Model>::open(&path);
            g.check(|m| &mut m.name, actual.name.clone(), "name");
        })
    })
    .expect_err("stale field must fail without bless");

    // Verde: con bless el campo se reescribe y la prueba pasa.
    with_bless(Some("1"), || {
        let mut g = Golden::<Model>::open(&path);
        g.check(|m| &mut m.name, actual.name.clone(), "name");
        g.check(|m| &mut m.n, actual.n, "n");
        g.finish();
    });
    let after: Model =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("parse");
    assert_eq!(after, actual);
    // Y sin bless el golden regenerado ya pasa.
    with_bless(None, || {
        let mut g = Golden::<Model>::open(&path);
        g.check(|m| &mut m.name, actual.name.clone(), "name");
        g.check(|m| &mut m.n, actual.n, "n");
    });
    let _ = std::fs::remove_dir_all(&dir);
    drop(err);
}

#[test]
fn write_if_changed_no_toca_un_archivo_identico() {
    let dir = temp_dir("lock-idem");
    let path = dir.join("x.txt");
    let body = b"same";
    seed(&path, body);
    let before = std::fs::metadata(&path)
        .expect("meta")
        .modified()
        .expect("mtime");
    write_if_changed(&path, body);
    let after = std::fs::metadata(&path)
        .expect("meta")
        .modified()
        .expect("mtime");
    assert_eq!(before, after, "identical content must not be rewritten");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bless_solo_con_el_valor_uno() {
    with_bless(Some("1"), || assert!(bless()));
    with_bless(Some("0"), || assert!(!bless()));
    with_bless(Some("true"), || assert!(!bless()));
    with_bless(None, || assert!(!bless()));
}
