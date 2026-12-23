//! Candado T-RUST-19ES: la guarda de `common::fixture` borra su carpeta
//! al caer y la conserva con `MCVIEW_TEST_KEEP=1`. El caso con la
//! variable corre en un proceso hijo (el entorno es del proceso: fijarla
//! acá interferiría con las pruebas hermanas del mismo binario).

mod common;
use common::*;
use std::process::Command;

#[test]
fn guarda_hijo() {
    // Hijo del padre de abajo (y, sin variables pedidas, prueba suelta):
    // al soltar la guarda la carpeta ya no está; con MCVIEW_TEST_KEEP=1
    // queda y se imprime su ruta para que el padre la borre.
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
    let ruta = std::path::PathBuf::from(linea.trim());
    assert!(ruta.is_dir(), "con MCVIEW_TEST_KEEP=1 queda: {}", ruta.display());
    std::fs::remove_dir_all(&ruta).expect("el padre limpia lo conservado");
}
