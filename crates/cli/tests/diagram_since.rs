//! T-DIA-05: `mcview --diagram --since REF` dibuja lo que cambió
//! entre REF y el árbol de trabajo: agregada verde con `+`, quitada
//! roja punteada con `−`, cambiada con `antes → después`. El árbol
//! de REF sale del worktree temporal de `Index::with_ref_index`
//! (el de `--diff`/`--debt --since`), sin dejar restos.

mod common;
use common::*;

use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

const TOML: &str = "[project]\nname = \"dia\"\nlanguage = \"rust\"\nroot = \".\"\n\n\
[modules]\nA = [\"src/a\"]\nB = [\"src/b\"]\nC = [\"src/c\"]\nD = [\"src/d\"]\nE = [\"src/e\"]\n";

const LIB: &str = "pub mod a;\npub mod b;\npub mod c;\npub mod d;\npub mod e;\n";

/// Base commiteada: A usa B, B usa C (su único uso) y D usa E
/// (sin tocar en los cambios que siguen).
fn proyecto(name: &str) -> Dir {
    let dir = Dir(fixture(name));
    write(&dir.0, "mcview.toml", TOML);
    write(&dir.0, "src/lib.rs", LIB);
    write(
        &dir.0,
        "src/a.rs",
        "use crate::b::la_b;\npub fn f1() -> i32 { la_b() }\n",
    );
    write(
        &dir.0,
        "src/b.rs",
        "use crate::c::la_c;\npub fn la_b() -> i32 { la_c() }\n",
    );
    write(&dir.0, "src/c.rs", "pub fn la_c() -> i32 { 1 }\n");
    write(
        &dir.0,
        "src/d.rs",
        "use crate::e::la_e;\npub fn f_d() -> i32 { la_e() }\n",
    );
    write(&dir.0, "src/e.rs", "pub fn la_e() -> i32 { 2 }\n");
    git(&dir.0, &["init", "-q"]);
    git(&dir.0, &["config", "user.email", "dev@example.com"]);
    git(&dir.0, &["config", "user.name", "dev"]);
    git(&dir.0, &["add", "."]);
    git(&dir.0, &["commit", "-q", "-m", "base"]);
    dir
}

/// El cambio sin commitear: A empieza a usar C y B deja de usarla.
fn cambia_a_y_b(dir: &Path) {
    write(
        dir,
        "src/a.rs",
        "use crate::b::la_b;\nuse crate::c::la_c;\npub fn f1() -> i32 { la_b() }\npub fn f9() -> i32 { la_c() }\n",
    );
    write(&dir, "src/b.rs", "pub fn la_b() -> i32 { 1 }\n");
}

fn worktrees(dir: &Path) -> String {
    git(dir, &["worktree", "list", "--porcelain"])
}

/// Candado (a): agregar A→C y borrar el único B→C da una flecha
/// `added` y una `removed`, con sus líneas de evidencia.
#[test]
fn since_agregada_y_quitada_con_lineas() {
    let dir = proyecto("dia-since-ab");
    cambia_a_y_b(&dir.0);
    let (code, out, err) = run(&dir.0, &["--diagram", "--since", "HEAD"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("class=\"edge added\""), "falta la agregada: {out}");
    assert!(out.contains("class=\"edge removed\""), "falta la quitada: {out}");
    assert!(out.contains(">+1<"), "falta la etiqueta +1: {out}");
    assert!(out.contains(">−1<"), "falta la etiqueta −1: {out}");
    assert!(out.contains("src/a.rs:4"), "falta la línea de la agregada: {out}");
    assert!(out.contains("src/b.rs:2"), "falta la línea de la quitada: {out}");
    assert!(out.contains("since HEAD"), "falta el desde en la página: {out}");
    // El worktree temporal no queda.
    let lista = worktrees(&dir.0);
    assert_eq!(lista.matches("worktree ").count(), 1, "{lista}");
}

/// `--archify` escribe el cambio en el campo `change` (punto 8).
#[test]
fn since_archify_escribe_change() {
    let dir = proyecto("dia-since-archify");
    cambia_a_y_b(&dir.0);
    let (code, out, err) = run(&dir.0, &["--diagram", "--archify", "--since", "HEAD"]);
    assert_eq!(code, 0, "{err}");
    let doc: serde_json::Value = serde_json::from_str(&out).unwrap();
    let con = doc["connections"].as_array().unwrap();
    let buscar = |from: &str, to: &str| {
        con.iter()
            .find(|c| c["from"] == from && c["to"] == to)
            .unwrap_or_else(|| panic!("falta {from}->{to}: {con:?}"))
            .clone()
    };
    let ac = buscar("A", "C");
    assert_eq!(ac["change"], "added", "{ac}");
    assert_eq!(ac["label"], "+1", "{ac}");
    let bc = buscar("B", "C");
    assert_eq!(bc["change"], "removed", "{bc}");
    assert_eq!(bc["label"], "−1", "{bc}");
}

/// Por omisión se ven los módulos tocados y sus vecinos; `--all`
/// muestra todo y la página dice cuántos quedaron fuera (punto 6).
#[test]
fn since_por_defecto_esconde_lo_no_tocado_y_all_muestra_todo() {
    let dir = proyecto("dia-since-vista");
    cambia_a_y_b(&dir.0);
    let (code, out, err) = run(&dir.0, &["--diagram", "--svg", "--since", "HEAD"]);
    assert_eq!(code, 0, "{err}");
    assert!(!out.contains(">D<"), "D no se tocó y no es vecino: {out}");
    assert!(out.contains("Not shown: 2 module(s)"), "falta el conteo: {out}");

    let (code, out, err) = run(&dir.0, &["--diagram", "--svg", "--since", "HEAD", "--all"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(">D<"), "con --all D aparece: {out}");
    assert!(out.contains(">E<"), "con --all E aparece: {out}");
}

/// Candado (b): pasar de 7 a 8 usos con umbral 8 da `modified`
/// (`7 → 8`), no `added`.
#[test]
fn since_modificada_no_agregada_con_umbral() {
    let dir = Dir(fixture("dia-since-umbral"));
    write(&dir.0, "mcview.toml", TOML);
    write(&dir.0, "src/lib.rs", LIB);
    let mut a_base = String::from("use crate::b::la_b;\n");
    for i in 1..=7 {
        a_base.push_str(&format!("pub fn f{i}() -> i32 {{ la_b() }}\n"));
    }
    write(&dir.0, "src/a.rs", &a_base);
    write(&dir.0, "src/b.rs", "pub fn la_b() -> i32 { 1 }\n");
    write(&dir.0, "src/c.rs", "pub fn la_c() -> i32 { 1 }\n");
    write(&dir.0, "src/d.rs", "pub fn f_d() -> i32 { 3 }\n");
    write(&dir.0, "src/e.rs", "pub fn la_e() -> i32 { 2 }\n");
    git(&dir.0, &["init", "-q"]);
    git(&dir.0, &["config", "user.email", "dev@example.com"]);
    git(&dir.0, &["config", "user.name", "dev"]);
    git(&dir.0, &["add", "."]);
    git(&dir.0, &["commit", "-q", "-m", "base"]);

    // Un octavo uso, sin commitear.
    write(&dir.0, "src/a.rs", &format!("{a_base}pub fn f8() -> i32 {{ la_b() }}\n"));
    let (code, out, err) = run(
        &dir.0,
        &["--diagram", "--svg", "--since", "HEAD", "--min-refs", "8"],
    );
    assert_eq!(code, 0, "{err}");
    assert!(out.contains(">7 → 8<"), "falta la modificada 7 → 8: {out}");
    assert!(!out.contains(">+8<"), "no es una agregada: {out}");
}

/// Candado (d): `--since HEAD` con el árbol limpio no muestra
/// cambios: una línea y salida 0.
#[test]
fn since_sin_cambios_una_linea_y_cero() {
    let dir = proyecto("dia-since-limpio");
    let (code, out, err) = run(&dir.0, &["--diagram", "--since", "HEAD"]);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.lines().count(), 1, "no es una sola línea: {out}");
    assert!(
        out.contains("no dependency changes since HEAD"),
        "falta el aviso: {out}"
    );
    assert!(!out.contains("<svg"), "no dibuja nada: {out}");
}

/// Candado (c): un REF inexistente sale con 1, mensaje claro y
/// ningún worktree restante.
#[test]
fn since_ref_inexistente_falla_sin_worktrees() {
    let dir = proyecto("dia-since-ref-malo");
    let (code, out, err) = run(&dir.0, &["--diagram", "--since", "ref-que-no-existe"]);
    assert_eq!(code, 1, "salió {code} con:\n{out}");
    assert!(err.contains("ref-que-no-existe"), "el mensaje no nombra el ref: {err}");
    let lista = worktrees(&dir.0);
    assert_eq!(lista.matches("worktree ").count(), 1, "{lista}");
    assert!(!lista.contains("mcview-wt"), "{lista}");
}

/// Punto 4: un módulo renombrado en `mcview.toml` no se ve como
/// borrar uno y crear otro: los dos lados usan la config actual,
/// así que la flecha entre los paths renombrados sigue siendo la
/// misma (aquí, quitada por el cambio de código, no por el nombre).
#[test]
fn since_modulo_renombrado_no_se_ve_borrado_y_creado() {
    let dir = proyecto("dia-since-renombre");
    // Renombra B a Z en la config actual (sin commitear el toml) y
    // aplica el mismo cambio de código de siempre.
    let toml = TOML.replace("B = [\"src/b\"]", "Z = [\"src/b\"]");
    write(&dir.0, "mcview.toml", &toml);
    cambia_a_y_b(&dir.0);
    let (code, out, err) = run(&dir.0, &["--diagram", "--svg", "--since", "HEAD", "--all"]);
    assert_eq!(code, 0, "{err}");
    // La caja es Z en el dibujo (config actual en ambos lados)…
    assert!(out.contains(">Z<"), "falta la caja renombrada: {out}");
    assert!(!out.contains(">B<"), "no debe aparecer el nombre viejo: {out}");
    // …y la flecha Z→C es la quitada de siempre, no un par de nodos.
    assert!(out.contains("class=\"edge removed\""), "falta la quitada: {out}");
    assert!(
        out.contains("Z → C"),
        "la quitada es Z → C, sin nodo borrado: {out}"
    );
}

/// Un REF que empieza con `-` nunca llega a git como opción: se
/// rechaza antes, con mensaje y sin worktrees.
#[test]
fn since_ref_con_guion_se_rechaza_antes_de_git() {
    let dir = proyecto("dia-since-guion");
    let (code, out, err) = run(&dir.0, &["--diagram", "--since", "-force"]);
    assert_eq!(code, 1, "salió {code} con:\n{out}");
    assert!(
        err.contains("a ref must not start with '-'"),
        "el mensaje no lo explica: {err}"
    );
    let lista = worktrees(&dir.0);
    assert_eq!(lista.matches("worktree ").count(), 1, "{lista}");
}
