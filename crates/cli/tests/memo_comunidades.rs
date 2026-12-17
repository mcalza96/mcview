//! Candado de la caché de comunidades: `--hierarchy`, `--islands`, `--k` y
//! los grupos de `--modules` se guardan en el pack con el hash de los hechos.
//! Con la caché la respuesta es la misma que sin ella, y un cambio de código
//! la invalida (la respuesta nueva vuelve a coincidir con la de sin caché).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn run(dir: &Path, args: &[&str], no_cache: bool) -> String {
    let mut cmd = Command::new(bin());
    cmd.args(args).current_dir(dir);
    if no_cache {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    } else {
        cmd.env_remove("MCVIEW_EXTRACT_NO_CACHE");
    }
    let out = cmd.output().expect("mcview runs");
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.contains("\"seconds\""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn modulo(nombre: &str, n: usize, otro: &str) -> String {
    let mut s = format!("from {otro} import {otro}_0\n\n");
    for i in 0..n {
        let sig = if i + 1 < n { format!("{nombre}_{}()", i + 1) } else { format!("{otro}_0()") };
        s.push_str(&format!("def {nombre}_{i}():\n    return {sig}\n\n"));
    }
    s
}

#[test]
fn communities_memo_answers_as_without_cache_and_invalidates() {
    let dir = std::env::temp_dir().join(format!("mcview-memo-com-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(dir.join("mcview.toml"), "language = \"python\"\n").unwrap();
    fs::write(dir.join("app/alfa.py"), modulo("alfa", 6, "beta")).unwrap();
    fs::write(dir.join("app/beta.py"), modulo("beta", 6, "alfa")).unwrap();

    let comandos: [&[&str]; 4] = [
        &["--hierarchy", "--json"],
        &["--islands", "--json"],
        &["--k", "--json"],
        &["--modules", "--json"],
    ];
    let antes: Vec<String> = comandos.iter().map(|a| run(&dir, a, true)).collect();
    for args in comandos {
        let fresca = run(&dir, args, true);
        let primera = run(&dir, args, false);
        let guardada = run(&dir, args, false);
        assert_eq!(primera, fresca, "{args:?}: la caché no cambia la respuesta");
        assert_eq!(guardada, fresca, "{args:?}: leer lo guardado responde igual");
    }

    // A code change must invalidate every saved result.
    fs::write(dir.join("app/gamma.py"), modulo("gamma", 8, "alfa")).unwrap();
    let mut cambiaron = 0;
    for (i, args) in comandos.iter().enumerate() {
        let fresca = run(&dir, args, true);
        let cacheada = run(&dir, args, false);
        assert_eq!(cacheada, fresca, "{args:?}: tras un cambio no se lee el resultado viejo");
        cambiaron += usize::from(fresca != antes[i]);
    }
    assert!(cambiaron > 0, "el cambio de código mueve al menos una respuesta (candado no vacío)");
    let _ = fs::remove_dir_all(&dir);
}
