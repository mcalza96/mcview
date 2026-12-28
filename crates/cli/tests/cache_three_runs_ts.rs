//! T-RUST-19E-retorno candado (a): tres corridas seguidas sobre el MISMO
//! árbol TS con imports/exports entre archivos ⇒ salida idéntica byte a
//! byte entre las tres Y contra `MCVIEW_EXTRACT_NO_CACHE=1`; además el
//! pack no se reescribe en caliente (mtime estable) y no pierde entradas
//! (claves de archivo + blob derivado).
//!
//! Solo binario + sistema de archivos (`CARGO_BIN_EXE_mcview`, `python3`
//! para leer el pack): en main falla "no hay pack" (formato por archivo);
//! en 19E-actual falla el mtime estable — cada corrida caliente reescribe
//! (el flush pisa y el derivado nunca hace hit) — y la derivada no
//! sobrevive a una corrida que no deriva; con el fix, verde.

mod common;
use common::*;

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn fixture() -> Dir {
    let dir = common::fixture("19e-retorno");
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    // a → b → c (imports/exports entre archivos) + una muerta.
    fs::write(
        dir.join("app").join("a.ts"),
        "import { helper } from \"./b\";\n\
         export function alpha(x: string): string {\n\
         \u{20} return helper(x);\n\
         }\n\
         export const DEAD_A = 1;\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("b.ts"),
        "import { gamma } from \"./c\";\n\
         export function helper(s: string): string {\n\
         \u{20} return gamma(s);\n\
         }\n\
         export function beta(): number {\n\
         \u{20} return 42;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("c.ts"),
        "export function gamma(s: string): string {\n\
         \u{20} return s.toUpperCase();\n\
         }\n\
         export function unused_c(): void {}\n",
    )
    .unwrap();
    dir
}

fn run(dir: &std::path::Path, args: &[&str], no_cache: bool) -> Vec<u8> {
    let mut cmd = Command::new(bin());
    cmd.args(args).current_dir(dir);
    if no_cache {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    }
    let out = cmd.output().expect("mcview binary runs");
    assert_eq!(
        out.status.code(),
        Some(0),
        "mcview {:?} fails: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn pack_path(dir: &std::path::Path) -> PathBuf {
    dir.join(".mcview").join("cache").join("pack.frm")
}

fn pack_mtime(dir: &std::path::Path) -> std::time::SystemTime {
    fs::metadata(pack_path(dir))
        .expect("pack exists")
        .modified()
        .expect("mtime readable")
}

/// Claves dentro del pack, vía `python3` (el contrato en disco, no un helper).
fn pack_keys(dir: &std::path::Path) -> Vec<String> {
    let out = Command::new("python3")
        .arg("-c")
        .arg("import struct,sys\nraw=open(sys.argv[1],'rb').read()\nks=[]\nif raw[:8]==b'MCVPACK1':\n n=struct.unpack('<I',raw[8:12])[0]\n p=12\n for _ in range(n):\n  kl=struct.unpack('<I',raw[p:p+4])[0]\n  p+=4\n  ks.append(raw[p:p+kl].decode())\n  p+=kl\n  vl=struct.unpack('<I',raw[p:p+4])[0]\n  p+=4\n  p+=vl\nelse:\n sys.exit('not a pack frame')\nprint('\\n'.join(sorted(ks)))")
        .arg(pack_path(dir))
        .output()
        .expect("run python3");
    assert!(
        out.status.success(),
        "el pack debe leerse como marco: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    if text.trim().is_empty() {
        Vec::new()
    } else {
        text.lines().map(|l| l.to_owned()).collect()
    }
}

fn ts_file_count(dir: &std::path::Path) -> usize {
    let mut n = 0;
    let mut stack = vec![dir.join("app")];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(d).expect("read app").flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "ts") {
                n += 1;
            }
        }
    }
    n
}

/// Tres corridas calientes del mismo comando: misma salida, pack intacto.
fn three_runs_stable(dir: &std::path::Path, args: &[&str], tag: &str) {
    let o1 = run(dir, args, false);
    let o2 = run(dir, args, false);
    assert!(pack_path(dir).is_file(), "{tag}: la corrida deja un pack");
    let m1 = pack_mtime(dir);
    let o3 = run(dir, args, false);
    let m2 = pack_mtime(dir);
    assert_eq!(o1, o2, "{tag}: corrida 1 != 2");
    assert_eq!(o2, o3, "{tag}: corrida 2 != 3");
    let oracle = run(dir, args, true);
    assert_eq!(o1, oracle, "{tag}: caché != MCVIEW_EXTRACT_NO_CACHE=1");
    assert_eq!(
        m1, m2,
        "{tag}: la corrida caliente reescribió el pack sin que nada cambiara"
    );
}

#[test]
fn three_runs_byte_identical_and_pack_stable_on_ts_tree() {
    let dir = fixture();
    let status = ["--status", "DEAD_CANDIDATE", "--json"];
    let orient = ["--orient", "alpha"];
    let sequence = ["--sequence", "alpha", "--all"];

    three_runs_stable(&dir, &status, "status");
    three_runs_stable(&dir, &orient, "orient");
    three_runs_stable(&dir, &sequence, "sequence");

    // El pack final trae las claves vivas de archivo + el blob derivado
    // + la tabla de llamadas que `--orient` de un símbolo cita
    // (T-RUST-19GB); nada de otro build, nada huérfano, nada perdido.
    let keys = pack_keys(&dir);
    let n_files = ts_file_count(&dir);
    let derived: Vec<&String> = keys.iter().filter(|k| k.starts_with("index-v")).collect();
    let calls = keys.iter().filter(|k| k.starts_with("index-calls")).count();
    assert!(calls <= 1, "a lo más una tabla de llamadas: {keys:?}");
    let files: Vec<&String> = keys
        .iter()
        .filter(|k| !k.starts_with("index-v") && !k.starts_with("index-calls"))
        .collect();
    assert_eq!(
        files.len(),
        n_files,
        "el pack trae exactamente las claves vivas de archivo: {keys:?}"
    );
    assert_eq!(
        derived.len(),
        1,
        "el blob derivado sobrevive a las corridas que no lo re-derivan: {keys:?}"
    );
    assert!(
        keys.iter().all(|k| k.split('-').count() == 3),
        "cero claves de otro formato/build: {keys:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}
