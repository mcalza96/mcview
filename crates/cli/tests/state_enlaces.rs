//! T-SEG-04: un enlace simbólico dentro de `.mcview/` no lleva a mcview
//! fuera del repositorio. La víctima vive fuera del repo, con archivos
//! viejos; tras el hook, `--orient`, `--exists`, `--diff` y `--reindex`
//! queda byte a byte igual y no aparece nada nuevo. En Windows, si el
//! sistema no permite crear enlaces, el test se salta y lo dice.

mod common;
use common::*;

use std::path::{Path, PathBuf};
use std::process::Command;

fn proyecto(name: &str) -> Dir {
    let d = fixture(name);
    write(&d, "app/a.py", "def alfa():\n    return 1\n");
    write(&d, "app/b.py", "from app.a import alfa\n\ndef beta():\n    return alfa()\n");
    for args in [&["--init"][..], &["--reindex"][..]] {
        let (code, out, err) = run(&d, args);
        assert_eq!(code, 0, "{args:?}\nstdout: {out}\nstderr: {err}");
    }
    d
}

fn victima(base: &Path, archivos: &[(&str, &str)]) -> PathBuf {
    let v = base.join("victima");
    std::fs::create_dir_all(&v).unwrap();
    for (rel, contenido) in archivos {
        let p = v.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, contenido).unwrap();
        envejecer(&p);
    }
    v
}

fn enlace_o_salto(target: &Path, link: &Path) -> bool {
    match enlace(target, link) {
        Ok(()) => true,
        Err(e) => {
            eprintln!("skipped: cannot create a symbolic link on this system ({e})");
            false
        }
    }
}

fn sesion_start() -> serde_json::Value {
    serde_json::json!({
        "hook_event_name": "SessionStart",
        "source": "startup",
        "session_id": "s1",
    })
}

/// `.mcview/hooks/orient` → carpeta: la poda borraba todo lo de más de
/// 7 días de la carpeta destino.
#[test]
fn hooks_orient_enlace_no_borra_la_victima() {
    let base = fixture("seg04-orient");
    let repo = proyecto("seg04-orient");
    let victima = victima(
        &base,
        &[("viejo.json", "no tocar"), ("nota.txt", "tampoco")],
    );
    let antes = contenido(&victima);
    let orient = repo.join(".mcview/hooks/orient");
    std::fs::create_dir_all(orient.parent().unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&orient);
    if !enlace_o_salto(&victima, &orient) {
        return;
    }
    let (out, err) = hook_con_stderr(&repo, sesion_start());
    assert!(out.contains("mcview is set up"), "el hook responde igual: {out}");
    assert!(!err.contains("symbolic link"), "el hook no avisa en su contexto: {err}");
    assert_eq!(contenido(&victima), antes, "la víctima quedó byte a byte igual");
}

/// `.mcview/hooks/refresh.stamp` → archivo: se sobrescribía con la marca.
#[test]
fn refresh_stamp_enlace_no_sobrescribe_la_victima() {
    let base = fixture("seg04-stamp");
    let repo = proyecto("seg04-stamp");
    let victima = victima(&base, &[("stamp.txt", "original")]);
    let antes = contenido(&victima);
    let stamp = repo.join(".mcview/hooks/refresh.stamp");
    std::fs::create_dir_all(stamp.parent().unwrap()).unwrap();
    let _ = std::fs::remove_file(&stamp);
    if !enlace_o_salto(&victima.join("stamp.txt"), &stamp) {
        return;
    }
    let (out, _) = hook_con_stderr(&repo, sesion_start());
    assert!(out.contains("mcview is set up"), "el hook responde igual: {out}");
    assert_eq!(contenido(&victima), antes, "la víctima quedó byte a byte igual");
}

/// `.mcview/hooks` → carpeta: la poda borraba `*.seen`/`*.since`/
/// `*.caveat`/`*.created` viejos y escribía los suyos ahí.
#[test]
fn hooks_enlace_no_toca_la_victima() {
    let base = fixture("seg04-hooks");
    let repo = proyecto("seg04-hooks");
    let victima = victima(
        &base,
        &[
            ("sesion.seen", "app/a.py\n"),
            ("sesion.since", "123"),
            ("sesion.caveat", ""),
            ("sesion.created", "app/b.py\n"),
        ],
    );
    let antes = contenido(&victima);
    let hooks = repo.join(".mcview/hooks");
    let _ = std::fs::remove_dir_all(&hooks);
    if !enlace_o_salto(&victima, &hooks) {
        return;
    }
    let (out, _) = hook_con_stderr(&repo, sesion_start());
    assert!(out.contains("mcview is set up"), "el hook responde igual: {out}");
    assert_eq!(contenido(&victima), antes, "la víctima quedó byte a byte igual");
}

/// El caso del hook con un `git clone` real del repositorio hostil: el
/// enlace relativo `../../victima` viene en el clon, y basta abrir la
/// sesión (`SessionStart`) para que la poda lo alcance.
#[test]
fn hook_en_repo_clonado_con_enlace_no_toca_la_victima() {
    let base = fixture("seg04-clon");
    let hostil = proyecto("seg04-clon-hostil");
    let victima = victima(
        &base,
        &[("sesion.seen", "app/a.py\n"), ("sesion.since", "123")],
    );
    let antes = contenido(&victima);
    let hooks = hostil.join(".mcview/hooks");
    std::fs::create_dir_all(hooks.parent().unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&hooks);
    if !enlace_o_salto(Path::new("../../victima"), &hooks) {
        return;
    }
    let git = |dir: &Path, args: &[&str]| {
        let st = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            st.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&st.stderr)
        );
    };
    git(&hostil, &["init", "-q"]);
    git(&hostil, &["add", "-A"]);
    git(&hostil, &["add", "-f", ".mcview"]);
    git(
        &hostil,
        &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "hostil"],
    );
    let clon = base.join("clon");
    git(&base, &["clone", "-q", hostil.to_string_lossy().as_ref(), clon.to_string_lossy().as_ref()]);
    if !clon.join(".mcview/hooks").is_symlink() {
        eprintln!("skipped: the clone did not preserve the symbolic link");
        return;
    }
    let (out, _) = hook_con_stderr(&clon, sesion_start());
    assert!(out.contains("mcview is set up"), "el hook responde igual: {out}");
    assert_eq!(contenido(&victima), antes, "la víctima quedó byte a byte igual");
}

/// `.mcview/exists` → carpeta: el `gc` de `--reindex` borraba los `*.ent`.
#[test]
fn exists_enlace_no_borra_memos_de_la_victima() {
    let base = fixture("seg04-exists");
    let repo = proyecto("seg04-exists");
    let victima = victima(
        &base,
        &[("viejo.ent", "memo"), ("otro.ent", "memo2"), ("nota.txt", "queda")],
    );
    let antes = contenido(&victima);
    let exists = repo.join(".mcview/exists");
    let _ = std::fs::remove_dir_all(&exists);
    if !enlace_o_salto(&victima, &exists) {
        return;
    }
    let (code, out, err) = run(&repo, &["--reindex"]);
    assert_eq!(code, 0, "stdout: {out}\nstderr: {err}");
    assert!(out.contains("index:"), "{out}");
    assert_eq!(contenido(&victima), antes, "la víctima quedó byte a byte igual");
}

/// `.mcview/diff-base` → carpeta: guardar el snapshot dejaba solo los
/// `*.snap` más nuevos de la carpeta destino.
#[test]
fn diff_base_enlace_no_deja_solo_los_snap_de_la_victima() {
    let base = fixture("seg04-diff");
    let repo = proyecto("seg04-diff");
    // Un commit real para que `--diff HEAD` guarde su snapshot.
    let git = |args: &[&str]| {
        let st = Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap();
        assert!(st.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&st.stderr));
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "base"]);
    let mut snaps: Vec<(String, String)> = Vec::new();
    for i in 0..10 {
        snaps.push((format!("snap{i}.snap"), format!("snap-{i}")));
    }
    let refs: Vec<(&str, &str)> = snaps.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let victima = victima(&base, &refs);
    let antes = contenido(&victima);
    let diff_base = repo.join(".mcview/diff-base");
    let _ = std::fs::remove_dir_all(&diff_base);
    if !enlace_o_salto(&victima, &diff_base) {
        return;
    }
    let (code, out, err) = run(&repo, &["--diff", "HEAD"]);
    assert_eq!(code, 0, "stdout: {out}\nstderr: {err}");
    assert_eq!(contenido(&victima), antes, "la víctima quedó byte a byte igual");
}

/// `.mcview` → carpeta: cualquier comando escribía la caché ahí.
#[test]
fn mcview_enlace_no_escribe_en_la_victima_y_avisa_una_vez() {
    let base = fixture("seg04-raiz");
    let d = fixture("seg04-raiz-repo");
    write(&d, "app/a.py", "def alfa():\n    return 1\n");
    let (code, _, err) = run(&d, &["--init"]);
    assert_eq!(code, 0, "{err}");
    let (code, sin_enlace, err) = run(&d, &["--orient", "app/a.py", "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    let victima = base.join("victima");
    std::fs::create_dir_all(&victima).unwrap();
    std::fs::remove_dir_all(d.join(".mcview")).unwrap();
    if !enlace_o_salto(&victima, &d.join(".mcview")) {
        return;
    }
    let (code, out, err) = run(&d, &["--orient", "app/a.py", "--no-twins"]);
    assert_eq!(code, 0, "stdout: {out}\nstderr: {err}");
    assert_eq!(out, sin_enlace, "responde lo mismo con y sin el enlace");
    assert_eq!(
        err.matches("symbolic link").count(),
        1,
        "avisa una vez en stderr, en inglés: {err}"
    );
    assert!(contenido(&victima).is_empty(), "no escribió nada en la víctima");
    let (code, out, err) = run(&d, &["--reindex"]);
    assert_eq!(code, 0, "stdout: {out}\nstderr: {err}");
    assert!(contenido(&victima).is_empty(), "reindex tampoco escribió ahí");
}

/// La poda de `hooks/orient` borra solo lo que mcview escribe ahí
/// (`<16 hex>.json`), no «todo» lo viejo de la carpeta.
#[test]
fn la_poda_de_orientaciones_solo_borra_sus_json() {
    let repo = proyecto("seg04-poda");
    let orient = repo.join(".mcview/hooks/orient");
    std::fs::create_dir_all(&orient).unwrap();
    write(&orient, "0123456789abcdef.json", "{}");
    write(&orient, "otra.json", "{}");
    write(&orient, "0123456789abcdef.txt", "x");
    for n in ["0123456789abcdef.json", "otra.json", "0123456789abcdef.txt"] {
        envejecer(&orient.join(n));
    }
    let (out, _) = hook_con_stderr(&repo, sesion_start());
    assert!(out.contains("mcview is set up"), "{out}");
    assert!(!orient.join("0123456789abcdef.json").exists(), "su JSON viejo sí se poda");
    assert!(orient.join("otra.json").is_file(), "lo demás queda");
    assert!(orient.join("0123456789abcdef.txt").is_file(), "lo demás queda");
}

/// Un proyecto alcanzado por un enlace (`~/proyecto` → `/datos/proyecto`)
/// sigue funcionando igual: la regla mira de `.mcview` hacia adentro.
#[test]
fn proyecto_por_enlace_sigue_igual() {
    let base = fixture("seg04-via");
    let repo = proyecto("seg04-via");
    let via = base.join("via");
    if !enlace_o_salto(&repo, &via) {
        return;
    }
    let (code, directo, err) = run(&repo, &["--orient", "app/a.py", "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    let (code, por_enlace, err) = run(&via, &["--orient", "app/a.py", "--no-twins"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(por_enlace, directo);
    assert!(repo.join(".mcview/cache").is_dir(), "la caché vive en el repo real");
}

/// Candado estático: en los archivos que escriben bajo `.mcview`, toda
/// función que muta el sistema de archivos pasa por la regla en su
/// cuerpo (`state_path_ok` o `create_state_dir`). Un sitio nuevo que
/// escriba o borre sin eso rompe acá.
#[test]
fn ninguna_escritura_bajo_mcview_sin_la_regla() {
    let root = repo_root();
    let archivos = [
        "crates/facts/src/config.rs",
        "crates/cli/src/cmd_hook.rs",
        "crates/cli/src/cmd_setup_remove.rs",
        "crates/extract/src/cache.rs",
        "crates/index/src/lib.rs",
        "crates/index/src/collect.rs",
        "crates/index/src/derived.rs",
    ];
    let mut encontrados = 0;
    let mut violaciones = Vec::new();
    for rel in archivos {
        let src = std::fs::read_to_string(root.join(rel)).unwrap();
        // Solo producción: se corta donde empieza `mod tests`.
        let corte = src.find("mod tests").map(|p| {
            src[..p]
                .rfind("#[cfg(test)]")
                .filter(|c| p - c < 40)
                .unwrap_or(p)
        });
        let src = corte.map_or(src.as_str(), |c| &src[..c]);
        let limpio = sin_strings_ni_comentarios(src);
        for (nombre, cuerpo) in funciones(&limpio) {
            let muta = [
                "fs::write",
                "fs::remove_file",
                "fs::remove_dir_all",
                "fs::remove_dir",
                "fs::rename",
                "create_dir_all",
                "OpenOptions",
                "fs::copy",
            ]
            .iter()
            .any(|t| cuerpo.contains(t));
            if !muta {
                continue;
            }
            encontrados += 1;
            if !cuerpo.contains("state_path_ok") && !cuerpo.contains("create_state_dir") {
                violaciones.push(format!("{rel}::{nombre}"));
            }
        }
    }
    assert!(encontrados >= 10, "el escáner ve los sitios de escritura: {encontrados}");
    assert!(
        violaciones.is_empty(),
        "escriben/borran sin pasar por la regla: {}",
        violaciones.join(", ")
    );
}

/// Vacía strings, chars y comentarios para contar llaves sin que un
/// literal las descuadre.
fn sin_strings_ni_comentarios(src: &str) -> String {
    let bytes: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == '/' && bytes.get(i + 1) == Some(&'/') {
            while i < bytes.len() && bytes[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && bytes.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == '*' && bytes[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
        } else if c == '"' {
            i += 1;
            while i < bytes.len() && bytes[i] != '"' {
                if bytes[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
        } else if c == '\''
            && (bytes.get(i + 1) == Some(&'\\')
                || matches!(bytes.get(i + 2), Some('\''))
                || matches!((bytes.get(i + 1), bytes.get(i + 2)), (Some(_), Some('\''))))
        {
            // Literal de char; un `'` de lifetime no cumple el patrón.
            i += 1;
            while i < bytes.len() && bytes[i] != '\'' {
                if bytes[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// `(nombre, cuerpo)` de cada función, por conteo de llaves.
fn funciones(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut desde = 0;
    while let Some(pos) = src[desde..].find("fn ") {
        let inicio = desde + pos + 3;
        let nombre: String = src[inicio..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let Some(apertura) = src[inicio..].find('{') else {
            break;
        };
        let apertura = inicio + apertura;
        let mut profundidad = 0i32;
        let mut j = apertura;
        for (off, c) in src[apertura..].char_indices() {
            match c {
                '{' => profundidad += 1,
                '}' => {
                    profundidad -= 1;
                    if profundidad == 0 {
                        j = apertura + off + c.len_utf8();
                        break;
                    }
                }
                _ => {}
            }
        }
        if profundidad == 0 && !nombre.is_empty() {
            out.push((nombre, src[inicio..j].to_owned()));
        }
        desde = (j).max(inicio + 1);
    }
    out
}
