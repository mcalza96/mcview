//! Candados de T-RUST-19BV: `mcview --debt` junta las señales que ya
//! calcula cada comando, sin puntaje compuesto; `--since REF` compara
//! contra un worktree temporal que no deja restos ni cuando falla.

mod common;
use common::*;

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const TOML_MINI: &str = "[project]\nname = \"mini\"\nroot = \".\"\n\n\
     [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
     [modules]\n\"App\" = [\"app/\"]\n";

/// Dos funciones con el mismo esqueleto (≥4 sentencias): un grupo
/// idéntico con una copia sobrante, en dos archivos.
const COPIA_A: &str = "def copia_uno():\n    x = compute(1)\n    y = compute(2)\n    total = x + y\n    return total\n";
const COPIA_B: &str = "def copia_dos():\n    x = compute(1)\n    y = compute(2)\n    total = x + y\n    return total\n";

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

fn proyecto_rust(name: &str, main_rs: &str) -> PathBuf {
    let dir = fixture(name);
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"mini\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    write(&dir, "src/main.rs", main_rs);
    dir
}

fn proyecto_con_copias(name: &str) -> PathBuf {
    let dir = fixture(name);
    write(&dir, "mcview.toml", TOML_MINI);
    write(&dir, "app/a.py", COPIA_A);
    write(&dir, "app/b.py", COPIA_B);
    dir
}

fn claves_prohibidas(v: &Value, ruta: &str) -> Vec<String> {
    const PROHIBIDAS: &[&str] = &["score", "total_debt", "debt_score", "puntaje"];
    let mut out = Vec::new();
    match v {
        Value::Object(m) => {
            for (k, sub) in m {
                if PROHIBIDAS.contains(&k.as_str()) {
                    out.push(format!("{ruta}/{k}"));
                }
                out.extend(claves_prohibidas(sub, &format!("{ruta}/{k}")));
            }
        }
        Value::Array(xs) => {
            for (i, sub) in xs.iter().enumerate() {
                out.extend(claves_prohibidas(sub, &format!("{ruta}[{i}]")));
            }
        }
        _ => {}
    }
    out
}

#[test]
fn debt_informa_el_grupo_y_la_copia_sobrante_sin_puntaje() {
    let dir = proyecto_con_copias("debt-grupo");
    let v = json(&dir, &["--debt"]);
    // Candado (a), primera mitad: 1 grupo, 1 copia sobrante.
    assert_eq!(v["signals"]["duplicates"]["groups"], 1, "{v}");
    assert_eq!(v["signals"]["duplicates"]["redundant_copies"], 1, "{v}");
    let ejemplos = v["signals"]["duplicates"]["examples"].as_array().unwrap();
    assert_eq!(ejemplos.len(), 1, "{v}");
    assert!(ejemplos[0]["symbols"].as_array().unwrap().len() <= 3, "{v}");
    // Candado (b): ningún puntaje compuesto, en ningún nivel.
    assert!(claves_prohibidas(&v, "").is_empty(), "claves prohibidas: {v}");
    // El caveat propio del panel viaja en el JSON.
    let caveat = v["caveat"].as_str().unwrap();
    assert!(
        caveat.contains("moving code from one file to another can improve one signal without paying down debt"),
        "{caveat}"
    );

    // La salida humana nombra el comando que lista el resto.
    let (code, out, err) = run(&dir, &["--debt"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("DEBT — mini"), "{out}");
    assert!(out.contains("1 groups · 1 redundant copies"), "{out}");
    assert!(out.contains("mcview --duplicates"), "{out}");
    assert!(out.contains("read the signals together"), "{out}");
}

#[test]
fn debt_since_tras_borrar_una_copia_muestra_1_a_0() {
    let dir = proyecto_con_copias("debt-since");
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);

    // Candado (a), segunda mitad: tras borrar una copia, 1 → 0.
    fs::remove_file(dir.join("app/b.py")).unwrap();
    let v = json(&dir, &["--debt", "--since", &base]);
    assert_eq!(v["since"], base, "{v}");
    assert_eq!(v["before"]["signals"]["duplicates"]["groups"], 1, "{v}");
    assert_eq!(v["after"]["signals"]["duplicates"]["groups"], 0, "{v}");
    assert_eq!(v["delta"]["duplicates"]["groups"], -1, "{v}");
    assert_eq!(v["delta"]["duplicates"]["redundant_copies"], -1, "{v}");
    assert!(claves_prohibidas(&v, "").is_empty(), "claves prohibidas: {v}");

    let (code, out, err) = run(&dir, &["--debt", "--since", &base]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("1 → 0"), "{out}");

    // El worktree temporal ya no está: queda solo el principal.
    let lista = git(&dir, &["worktree", "list", "--porcelain"]);
    assert_eq!(lista.matches("worktree ").count(), 1, "{lista}");
    assert!(!lista.contains("mcview-wt"), "{lista}");
}

#[test]
fn debt_since_ref_inexistente_falla_sin_dejar_worktrees() {
    // Candado (c): mensaje claro, salida ≠ 0 y ningún worktree resto.
    let dir = proyecto_con_copias("debt-ref-malo");
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);

    let (code, out, err) = run(&dir, &["--debt", "--since", "ref-que-no-existe", "--json"]);
    assert_ne!(code, 0, "{out}{err}");
    assert!(err.contains("ref-que-no-existe"), "{err}");
    let lista = git(&dir, &["worktree", "list", "--porcelain"]);
    assert_eq!(lista.matches("worktree ").count(), 1, "{lista}");
    assert!(!lista.contains("mcview-wt"), "{lista}");
}

#[test]
fn debt_lista_archivos_largos_y_reusa_los_niveles_de_status() {
    let dir = fixture("debt-largos");
    write(&dir, "mcview.toml", TOML_MINI);
    let mut grande = String::from("def entrada():\n    return 1\n");
    for i in 0..1600 {
        grande.push_str(&format!("# relleno {i}\n"));
    }
    write(&dir, "app/grande.py", &grande);
    let esperadas = grande.lines().count();
    assert!(esperadas > 1500, "{esperadas}");

    let v = json(&dir, &["--debt"]);
    let largos = &v["signals"]["long_files"];
    assert_eq!(largos["threshold_lines"], 1500, "{v}");
    assert_eq!(largos["files"], 1, "{v}");
    assert_eq!(largos["examples"][0]["file"], "app/grande.py", "{v}");
    assert_eq!(largos["examples"][0]["lines"], esperadas, "{v}");

    // Los niveles de liveness son los de `--status`: el conteo de
    // DEAD_CANDIDATE coincide con el listado independiente.
    let filas = json(&dir, &["--status", "DEAD_CANDIDATE"]);
    // `--status --json` trae como máximo --limit (25) filas.
    let en_status = filas.as_array().unwrap().len();
    let en_debt = v["signals"]["liveness"]["DEAD_CANDIDATE"].as_u64().unwrap() as usize;
    assert_eq!(en_debt.min(25), en_status, "debt={en_debt} status={en_status}: {v}");
}

/// Escribir un test no puede subir la deuda: el código bajo
/// `#[cfg(test)]` dentro de un archivo de producto queda aparte, contado.
#[test]
fn debt_no_cuenta_los_tests_como_deuda() {
    let dir = fixture("debt-tests");
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname = \"mini\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let sin_tests = "pub fn suma(a: i32) -> i32 {\n    a + 1\n}\n\nfn main() {\n    suma(1);\n}\n";
    write(&dir, "src/main.rs", sin_tests);
    let antes = json(&dir, &["--debt"]);
    write(
        &dir,
        "src/main.rs",
        &format!(
            "{sin_tests}\n#[cfg(test)]\nmod tests {{\n    use super::*;\n\n    \
             fn apoyo() -> i32 {{\n        2\n    }}\n\n    #[test]\n    \
             fn suma_uno() {{\n        assert_eq!(suma(1), apoyo());\n    }}\n}}\n"
        ),
    );
    let despues = json(&dir, &["--debt"]);
    let vivos = |v: &Value| v["signals"]["liveness"].clone();
    assert_eq!(
        vivos(&antes)["ALIVE_NOT_PRODUCT_in_product_dirs"],
        vivos(&despues)["ALIVE_NOT_PRODUCT_in_product_dirs"],
        "{despues}"
    );
    assert_eq!(vivos(&antes)["alive_not_product_tests_omitted"], 0, "{antes}");
    assert!(
        vivos(&despues)["alive_not_product_tests_omitted"].as_u64().unwrap() >= 1,
        "{despues}"
    );
}

// T-RUST-19EI: los duplicados formados solo por tests también quedan
// aparte en `--debt` (con la misma regla que liveness); un grupo que
// mezcla producto y test se queda, y `--duplicates` no cambia.

const RUST_CON_MIXTO_Y_TESTS: &str = r#"fn apoyo(n: i32) -> i32 {
    n + 1
}

fn registra(n: i32) {}

fn copia_producto() {
    let a = apoyo(1);
    let b = apoyo(2);
    let c = apoyo(3);
    let total = a + b + c;
    registra(total);
}

fn main() {
    copia_producto();
    registra(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_copia_producto() {
        let a = apoyo(1);
        let b = apoyo(2);
        let c = apoyo(3);
        let total = a + b + c;
        registra(total);
    }

    #[test]
    fn test_copia_uno() {
        let a = apoyo(4);
        let b = apoyo(5);
        let total = a * b;
        let extra = total + 1;
        assert_eq!(extra, 31);
    }

    #[test]
    fn test_copia_dos() {
        let a = apoyo(4);
        let b = apoyo(5);
        let total = a * b;
        let extra = total + 1;
        assert_eq!(extra, 31);
    }

    #[test]
    fn test_cerca_uno() {
        let a = apoyo(1);
        let b = apoyo(2);
        let c = apoyo(3);
        let d = apoyo(4);
        let e = apoyo(5);
        let f = apoyo(6);
        let g = apoyo(7);
        let h = apoyo(8);
        let total = a + b + c + d + e + f + g + h;
        assert_eq!(total, 44);
    }

    #[test]
    fn test_cerca_dos() {
        let a = apoyo(1);
        let b = apoyo(2);
        let c = apoyo(3);
        let d = apoyo(4);
        let e = apoyo(5);
        let f = apoyo(6);
        let g = apoyo(7);
        let h = apoyo(8);
        let total = a + b + c + d + e + f + g + h;
        assert_eq!(total, 44);
        assert_eq!(total * 2, 88);
    }
}
"#;

#[test]
fn debt_aparta_el_grupo_y_el_par_solo_de_tests_y_deja_el_mixto() {
    let dir = proyecto_rust("debt-dup-tests", RUST_CON_MIXTO_Y_TESTS);
    let v = json(&dir, &["--debt"]);
    let dup = &v["signals"]["duplicates"];
    // Queda solo el grupo mixto (producto + test); el grupo de dos
    // tests idénticos queda aparte, contado.
    assert_eq!(dup["groups"], 1, "{v}");
    assert_eq!(dup["redundant_copies"], 1, "{v}");
    assert_eq!(dup["test_groups_omitted"], 1, "{v}");
    let nombres = dup["examples"][0]["names"].clone();
    assert_eq!(nombres, serde_json::json!(["copia_producto", "test_copia_producto"]), "{v}");
    // El par cercano de dos tests también queda aparte, contado.
    assert_eq!(v["signals"]["near_duplicates"]["pairs"], 0, "{v}");
    assert_eq!(v["signals"]["near_duplicates"]["test_pairs_omitted"], 1, "{v}");

    let (code, out, err) = run(&dir, &["--debt"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("1 groups · 1 redundant copies"), "{out}");
    assert!(
        out.contains("(1 duplicate groups are test code, set aside"),
        "{out}"
    );
    assert!(
        out.contains("(1 near pairs are test code, set aside"),
        "{out}"
    );

    // `--duplicates` no cambia: sigue listando todo, tests incluidos.
    let (code, out, err) = run(&dir, &["--duplicates"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("test_copia_uno") && out.contains("test_copia_dos"), "{out}");
    assert!(out.contains("test_cerca_uno") && out.contains("test_cerca_dos"), "{out}");
    assert!(out.contains("copia_producto"), "{out}");
}

const RUST_UN_TEST: &str = r#"fn apoyo(n: i32) -> i32 {
    n + 1
}

fn registra(n: i32) {}

fn copia_producto() {
    let a = apoyo(1);
    let b = apoyo(2);
    let c = apoyo(3);
    let total = a + b + c;
    registra(total);
}

fn main() {
    copia_producto();
    registra(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_copia_uno() {
        let a = apoyo(4);
        let b = apoyo(5);
        let total = a * b;
        let extra = total + 1;
        assert_eq!(extra, 31);
    }
}
"#;

const RUST_DOS_TESTS: &str = r#"fn apoyo(n: i32) -> i32 {
    n + 1
}

fn registra(n: i32) {}

fn copia_producto() {
    let a = apoyo(1);
    let b = apoyo(2);
    let c = apoyo(3);
    let total = a + b + c;
    registra(total);
}

fn main() {
    copia_producto();
    registra(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_copia_uno() {
        let a = apoyo(4);
        let b = apoyo(5);
        let total = a * b;
        let extra = total + 1;
        assert_eq!(extra, 31);
    }

    #[test]
    fn test_copia_dos() {
        let a = apoyo(4);
        let b = apoyo(5);
        let total = a * b;
        let extra = total + 1;
        assert_eq!(extra, 31);
    }
}
"#;

#[test]
fn debt_since_al_agregar_un_test_repetido_no_suma_deuda() {
    let dir = proyecto_rust("debt-since-test", RUST_UN_TEST);
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "dev@example.com"]);
    git(&dir, &["config", "user.name", "dev"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);

    // Agregar el segundo test idéntico: `--duplicates` ve el grupo,
    // pero `--since` compara con la misma regla en los dos lados, así
    // que la deuda no sube y el apartado pasa de 0 a 1.
    write(&dir, "src/main.rs", RUST_DOS_TESTS);
    let v = json(&dir, &["--debt", "--since", &base]);
    assert_eq!(v["before"]["signals"]["duplicates"]["groups"], 0, "{v}");
    assert_eq!(v["before"]["signals"]["duplicates"]["test_groups_omitted"], 0, "{v}");
    assert_eq!(v["after"]["signals"]["duplicates"]["groups"], 0, "{v}");
    assert_eq!(v["after"]["signals"]["duplicates"]["test_groups_omitted"], 1, "{v}");
    assert_eq!(v["delta"]["duplicates"]["groups"], 0, "{v}");
    assert_eq!(v["delta"]["duplicates"]["redundant_copies"], 0, "{v}");
    assert_eq!(v["delta"]["duplicates"]["test_groups_omitted"], 1, "{v}");

    let (code, out, err) = run(&dir, &["--duplicates"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.contains("test_copia_uno") && out.contains("test_copia_dos"), "{out}");
}
