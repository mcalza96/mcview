//! Candado T-RUST-17C: el filtro de co-cambio git sobre duplicados por forma.
//!
//! Con repos git sintéticos (creados aquí, sin red ni fixtures): las copias
//! que nacen o cambian en el mismo commit se conservan con ventana 0; las
//! que cambian en días distintos solo se conservan si la ventana cubre la
//! brecha; un grupo de 3 copias sin historia común se conserva por el bypass
//! de copias; y sin git la vista lo dice y conserva todo sin inventar.

use mcview_views::duplicates::{
    filter_by_cochange, CochangeOptions, DupSymbol, DuplicatesReport, Type12Group,
};
use std::path::{Path, PathBuf};
use std::process::Command;

mod common;
use common::temp_base;

static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn repo_fresco() -> PathBuf {
    let dir = temp_base().join(format!(
        "mcview-17c-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q"], &[]);
    git(&dir, &["config", "user.email", "t@t"], &[]);
    git(&dir, &["config", "user.name", "t"], &[]);
    // Sin esto el repo sintético tampoco tendría driver asignado; el filtro
    // lo fija solo para su pasada, aquí se declara igual que en real.
    std::fs::write(dir.join(".gitattributes"), "*.rs diff=rust\n").unwrap();
    dir
}

fn git(dir: &Path, args: &[&str], envs: &[(&str, &str)]) {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(args).envs(envs.iter().copied());
    let out = cmd.output().expect("git corre");
    assert!(
        out.status.success(),
        "git {args:?} fallo: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn commit(dir: &Path, mensaje: &str, fecha: Option<&str>) {
    git(dir, &["add", "-A"], &[]);
    match fecha {
        Some(f) => git(
            dir,
            &["commit", "-qm", mensaje],
            &[("GIT_AUTHOR_DATE", f), ("GIT_COMMITTER_DATE", f)],
        ),
        None => git(dir, &["commit", "-qm", mensaje], &[]),
    }
}

fn simbolo(nombre: &str, archivo: &str) -> DupSymbol {
    DupSymbol {
        name: nombre.to_owned(),
        file: archivo.to_owned(),
        line: 1,
        kind: "function".to_owned(),
    }
}

fn reporte(grupos: Vec<Vec<(&str, &str)>>) -> DuplicatesReport {
    DuplicatesReport {
        analizadas: grupos.iter().map(|g| g.len()).sum(),
        blocks: 0,
        type12: grupos
            .into_iter()
            .map(|g| Type12Group {
                fingerprint: "cafef00d".to_owned(),
                symbols: g
                    .into_iter()
                    .map(|(n, f)| simbolo(n, f))
                    .collect(),
                espejo: false,
            })
            .collect(),
        type3: vec![],
    }
}

fn opciones(ventana: i64, umbral: usize, copias: usize) -> CochangeOptions {
    CochangeOptions { window_days: ventana, min_cochanges: umbral, min_copies: copias }
}

#[test]
fn mismo_commit_conserva_sin_historia_comun_descarta() {
    let dir = repo_fresco();
    let cuerpo = "fn copia() {\n    paso_uno();\n    paso_dos();\n}\n";
    std::fs::write(dir.join("a.rs"), cuerpo).unwrap();
    std::fs::write(dir.join("b.rs"), cuerpo).unwrap();
    commit(&dir, "nace el par junto", None);
    std::fs::write(dir.join("c.rs"), "fn sola_c() {\n    otro();\n}\n").unwrap();
    commit(&dir, "c sola", None);
    std::fs::write(dir.join("d.rs"), "fn sola_d() {\n    otro();\n}\n").unwrap();
    commit(&dir, "d sola", None);

    let rep = reporte(vec![vec![("copia", "a.rs"), ("copia", "b.rs")], vec![("sola_c", "c.rs"), ("sola_d", "d.rs")]]);
    let f = filter_by_cochange(&rep, &dir, &opciones(0, 1, 3));
    assert!(f.git_available, "hay git: {}", f.notice.unwrap_or_default());
    assert!(f.notice.is_none());
    assert_eq!(f.kept.len(), 1, "solo el par del mismo commit");
    assert_eq!(f.discarded.len(), 1);
    assert_eq!(f.kept[0].kind, "type12");
    assert!(f.kept[0].reason.contains("mismo commit"), "razón: {}", f.kept[0].reason);
    assert!(f.kept[0].reason.contains("co-cambios=1"), "razón: {}", f.kept[0].reason);
    assert!(f.discarded[0].reason.contains("sin co-cambio"), "razón: {}", f.discarded[0].reason);
    assert_eq!(f.report.type12.len(), 1, "el reporte filtrado trae solo el superviviente");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ventana_cubre_la_brecha_en_dias() {
    let dir = repo_fresco();
    let cuerpo = "fn copia() {\n    paso_uno();\n    paso_dos();\n}\n";
    std::fs::write(dir.join("a.rs"), cuerpo).unwrap();
    commit(&dir, "a dia 1", Some("2024-01-01T12:00:00+00:00"));
    std::fs::write(dir.join("b.rs"), cuerpo).unwrap();
    commit(&dir, "b dia 15", Some("2024-01-15T12:00:00+00:00"));

    let rep = reporte(vec![vec![("copia", "a.rs"), ("copia", "b.rs")]]);
    let estrecha = filter_by_cochange(&rep, &dir, &opciones(7, 1, 3));
    assert_eq!(estrecha.kept.len(), 0, "14 dias no caben en ventana 7");
    assert_eq!(estrecha.discarded.len(), 1);
    assert!(estrecha.discarded[0].reason.contains("ventana 7 dias"), "razón: {}", estrecha.discarded[0].reason);
    let cero = filter_by_cochange(&rep, &dir, &opciones(0, 1, 3));
    assert_eq!(cero.kept.len(), 0, "distinto commit no es mismo commit");
    let amplia = filter_by_cochange(&rep, &dir, &opciones(30, 1, 3));
    assert_eq!(amplia.kept.len(), 1, "14 dias caben en ventana 30");
    assert!(amplia.kept[0].reason.contains("ventana 30 dias"), "razón: {}", amplia.kept[0].reason);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tres_copias_pasan_sin_historia_comun() {
    let dir = repo_fresco();
    for (i, f) in ["x.rs", "y.rs", "z.rs"].iter().enumerate() {
        std::fs::write(dir.join(f), "fn triple() {\n    igual();\n}\n").unwrap();
        commit(&dir, &format!("copia {i} sola"), None);
    }
    let rep = reporte(vec![vec![("triple", "x.rs"), ("triple", "y.rs"), ("triple", "z.rs")]]);
    let f = filter_by_cochange(&rep, &dir, &opciones(0, 1, 3));
    assert_eq!(f.kept.len(), 1, "3 copias pasan sin co-cambio");
    assert!(f.kept[0].reason.contains("min_copias"), "razón: {}", f.kept[0].reason);
    let estricto = filter_by_cochange(&rep, &dir, &opciones(0, 1, usize::MAX));
    assert_eq!(estricto.kept.len(), 0, "sin bypass no hay co-cambio que las salve");
    assert_eq!(estricto.discarded.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sin_git_conserva_todo_y_lo_dice() {
    let dir = temp_base().join(format!(
        "mcview-17c-nogit-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rep = reporte(vec![vec![("copia", "a.rs"), ("copia", "b.rs")]]);
    let f = filter_by_cochange(&rep, &dir, &opciones(0, 1, 3));
    assert!(!f.git_available);
    let aviso = f.notice.expect("sin git hay aviso");
    assert!(aviso.contains("no se puede filtrar"), "aviso: {aviso}");
    assert_eq!(f.kept.len(), 1, "sin git nada se descarta");
    assert!(f.discarded.is_empty());
    assert_eq!(f.report, rep, "el reporte vuelve intacto");
    assert!(f.kept[0].reason.contains("sin git"), "razón: {}", f.kept[0].reason);
    let _ = std::fs::remove_dir_all(&dir);
}
