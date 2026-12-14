//! Candados T-RUST-19Q a nivel CLI (fallan en main por ASERCIÓN):
//!
//! Repos git sintéticos (creados aquí, sin red salvo `file://` local):
//! (a) una función que pierde su último llamador rinde `quedó huérfana`
//! con ese commit; (b) una que nace sin uso rinde `nació sin uso`;
//! (c) dos copias donde un commit corrige una rinde `copia atrasada` en
//! la otra; (d) una mudanza NO se marca; (e) una línea común (>3) NO se
//! marca; (f) un repo shallow explica sin fallar. En main `--procedencia`
//! no existe, así que cada `assert` sobre el JSON cae como aserción sobre
//! el resultado — nunca como excepción (patrón T-RUST-18N `homonyms.rs`:
//! todo se lee como `serde_json::Value`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn repo_fresco(prefijo: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mcview-19q-{prefijo}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q"], &[]);
    git(&dir, &["config", "user.email", "t@t"], &[]);
    git(&dir, &["config", "user.name", "t"], &[]);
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

fn git_salida(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().expect("git corre");
    assert!(out.status.success(), "git {args:?} fallo");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn commit(dir: &Path, mensaje: &str) {
    git(dir, &["add", "-A"], &[]);
    git(dir, &["commit", "-qm", mensaje], &[]);
}

fn toml_rust(dir: &Path) {
    // La entrada (`main.rs`) va en `dirs` y el código bajo análisis fuera:
    // todo lo bajo `dirs` es módulo raíz y siempre vive (razón
    // `root_module`), así que nada moriría con `dirs = ["app/"]`.
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"app/main.rs\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
}

fn toml_py(dir: &Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
}

/// Corre el binario sin exigir éxito (en main el flag no existe y sale 2):
/// el veredicto lo dan los asserts sobre el JSON, no el código de salida.
fn corre(dir: &Path, args: &[&str]) -> (bool, serde_json::Value, String) {
    let out = Command::new(bin()).args(args).current_dir(dir).output().expect("mcview corre");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null);
    (out.status.success(), v, stderr)
}

fn estado_json(dir: &Path) -> serde_json::Value {
    let (ok, v, stderr) = corre(dir, &["--status", "DEAD_CANDIDATE", "--json", "--procedencia"]);
    assert!(ok, "--status sale 0, stderr: {stderr}");
    v
}

fn fila<'v>(v: &'v serde_json::Value, nombre: &str) -> &'v serde_json::Value {
    v.as_array()
        .unwrap_or_else(|| panic!("--status --json trae lista, fue: {v}"))
        .iter()
        .find(|r| r.get("name").and_then(|n| n.as_str()) == Some(nombre))
        .unwrap_or_else(|| panic!("{nombre} en DEAD, fue: {v}"))
}

fn procedencia_de(f: &serde_json::Value) -> &serde_json::Value {
    f.get("procedencia")
        .unwrap_or_else(|| panic!("la fila trae la clave nueva procedencia, fue: {f}"))
}

fn orient_json(dir: &Path) -> serde_json::Value {
    let (ok, v, stderr) = corre(dir, &["--orient", "App", "--json", "--procedencia", "--no-twins"]);
    assert!(ok, "--orient sale 0, stderr: {stderr}");
    v
}

fn grupo<'v>(v: &'v serde_json::Value, nombre: &str) -> &'v serde_json::Value {
    v.get("homonyms")
        .and_then(|g| g.as_array())
        .unwrap_or_else(|| panic!("--orient --json trae homonyms, fue: {v}"))
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some(nombre))
        .unwrap_or_else(|| panic!("{nombre} homonimo, fue: {v}"))
}

#[test]
fn perder_el_ultimo_llamador_deja_huerfana_con_ese_commit() {
    let dir = repo_fresco("huerfana");
    toml_rust(&dir);
    fs::write(dir.join("app").join("main.rs"), "fn main() {\n    llama();\n}\n").unwrap();
    fs::write(
        dir.join("app").join("lib.rs"),
        "fn victima() -> i32 {\n    40 + 2\n}\n\nfn usada() -> i32 {\n    1\n}\n\nfn llama() -> i32 {\n    victima() + usada()\n}\n",
    )
    .unwrap();
    commit(&dir, "nace el par con su llamador");
    fs::write(
        dir.join("app").join("lib.rs"),
        "fn victima() -> i32 {\n    40 + 2\n}\n\nfn usada() -> i32 {\n    1\n}\n\nfn llama() -> i32 {\n    usada()\n}\n",
    )
    .unwrap();
    commit(&dir, "retira el ultimo llamador de victima");
    let esperado = git_salida(&dir, &["rev-parse", "HEAD"]);
    let esperado = &esperado[..7];

    let v = estado_json(&dir);
    let p = procedencia_de(fila(&v, "victima"));
    assert_eq!(
        p.get("clase").and_then(|c| c.as_str()),
        Some("quedó huérfana"),
        "pierde su llamador, fue: {p}"
    );
    assert_eq!(
        p.get("commit").and_then(|c| c.as_str()),
        Some(esperado),
        "el commit que la deja asi, fue: {p}"
    );
    assert_eq!(
        p.get("confianza").and_then(|c| c.as_str()),
        Some("alta"),
        "una mencion tras el corte, fue: {p}"
    );
    assert!(
        p.get("fecha").and_then(|f| f.as_str()).is_some_and(|f| !f.is_empty()),
        "fecha presente, fue: {p}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nacer_sin_uso_se_marca_en_el_primer_commit() {
    let dir = repo_fresco("nacio");
    toml_rust(&dir);
    fs::write(dir.join("app").join("main.rs"), "fn main() {\n    viva();\n}\n").unwrap();
    fs::write(
        dir.join("app").join("lib.rs"),
        "fn huerfana_nueva() -> i32 {\n    7\n}\n\nfn viva() -> i32 {\n    2\n}\n",
    )
    .unwrap();
    commit(&dir, "nace una usada y una sin uso");

    let v = estado_json(&dir);
    let p = procedencia_de(fila(&v, "huerfana_nueva"));
    assert_eq!(
        p.get("clase").and_then(|c| c.as_str()),
        Some("nació sin uso"),
        "nace muerta, fue: {p}"
    );
    assert_eq!(
        p.get("confianza").and_then(|c| c.as_str()),
        Some("alta"),
        "cero menciones tras el corte, fue: {p}"
    );
    let _ = fs::remove_dir_all(&dir);
}

const CALC_VIEJO: &str = "def calcula_total(x):\n    total = suma_aproximada(x) + ajuste\n    return total\n";
const CALC_NUEVO: &str = "def calcula_total(x):\n    total = suma_exacta(x)\n    return total\n";

#[test]
fn commit_que_corrige_una_copia_marca_atrasada_la_otra() {
    let dir = repo_fresco("atrasada");
    toml_py(&dir);
    fs::write(dir.join("app").join("a.py"), CALC_VIEJO).unwrap();
    fs::write(dir.join("app").join("b.py"), CALC_VIEJO).unwrap();
    commit(&dir, "dos copias iguales");
    fs::write(dir.join("app").join("a.py"), CALC_NUEVO).unwrap();
    commit(&dir, "corrige la copia nueva");

    let v = orient_json(&dir);
    let g = grupo(&v, "calcula_total");
    assert_eq!(
        g.get("divergent").and_then(|d| d.as_bool()),
        Some(true),
        "las copias divergen, fue: {g}"
    );
    let p = g
        .get("procedencia")
        .unwrap_or_else(|| panic!("el grupo trae la clave nueva procedencia, fue: {g}"));
    let atras = p
        .get("copia_atrasada")
        .and_then(|a| a.as_array())
        .unwrap_or_else(|| panic!("copia_atrasada es lista, fue: {p}"));
    assert_eq!(atras.len(), 1, "una linea atrasada, fue: {p}");
    assert!(
        atras[0]
            .get("conserva")
            .and_then(|c| c.as_str())
            .is_some_and(|c| c.starts_with("app/b.py:")),
        "la conserva b.py, fue: {p}"
    );
    assert!(
        atras[0].get("linea").and_then(|l| l.as_str()).is_some_and(|l| l.contains("suma_aproximada")),
        "la linea vieja, fue: {p}"
    );
    let ultimo = p.get("ultimo").unwrap_or(&serde_json::Value::Null);
    assert_eq!(
        ultimo.get("archivo").and_then(|a| a.as_str()),
        Some("app/a.py"),
        "el ultimo toque es la copia nueva, fue: {p}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mudanza_no_se_marca_como_atrasada() {
    let dir = repo_fresco("mudanza");
    toml_py(&dir);
    // Copias divergentes desde el inicio (otra linea distinta) para que el
    // grupo exista; el commit MUEVE la linea compartida de a.py a b.py
    // (b.py no la trae: la recibe en ese commit).
    fs::write(
        dir.join("app").join("a.py"),
        "def mueve_dato(x):\n    paso = calcula_paso_previo(x)\n    return paso + 1\n",
    )
    .unwrap();
    fs::write(dir.join("app").join("b.py"), "def mueve_dato(x):\n    return x + 2\n").unwrap();
    commit(&dir, "copias divergentes, linea solo en a.py");
    fs::write(dir.join("app").join("a.py"), "def mueve_dato(x):\n    return x + 1\n").unwrap();
    fs::write(
        dir.join("app").join("b.py"),
        "def mueve_dato(x):\n    paso = calcula_paso_previo(x)\n    guarda(paso)\n    return paso + 2\n",
    )
    .unwrap();
    commit(&dir, "mueve la linea compartida de a.py a b.py");

    let v = orient_json(&dir);
    let g = grupo(&v, "mueve_dato");
    let p = g
        .get("procedencia")
        .unwrap_or_else(|| panic!("el grupo trae la clave nueva procedencia, fue: {g}"));
    let atras = p
        .get("copia_atrasada")
        .and_then(|a| a.as_array())
        .unwrap_or_else(|| panic!("copia_atrasada es lista, fue: {p}"));
    assert!(
        atras.is_empty(),
        "la mudanza no es atraso, fue: {p}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn linea_comun_no_se_marca_como_atrasada() {
    let dir = repo_fresco("comun");
    toml_py(&dir);
    // La linea vieja vive en 5 copias; el commit corrige solo a.py: en HEAD
    // sigue 4 veces (>3) y no es atraso.
    for f in ["a.py", "b.py", "c.py", "d.py", "e.py"] {
        fs::write(
            dir.join("app").join(f),
            "def formatea_salida(v):\n    marca = etiqueta_normalizada(v)\n    return marca\n",
        )
        .unwrap();
    }
    commit(&dir, "cinco copias iguales");
    // La copia nueva cambia de forma (sentencia extra): sin eso los
    // esqueletos normalizados la igualarían y no habría divergencia.
    fs::write(
        dir.join("app").join("a.py"),
        "def formatea_salida(v):\n    marca = etiqueta_nueva(v)\n    marca = marca.strip()\n    return marca\n",
    )
    .unwrap();
    commit(&dir, "corrige solo la copia nueva");

    let v = orient_json(&dir);
    let g = grupo(&v, "formatea_salida");
    let p = g
        .get("procedencia")
        .unwrap_or_else(|| panic!("el grupo trae la clave nueva procedencia, fue: {g}"));
    let atras = p
        .get("copia_atrasada")
        .and_then(|a| a.as_array())
        .unwrap_or_else(|| panic!("copia_atrasada es lista, fue: {p}"));
    assert!(
        atras.is_empty(),
        "la linea comun no es atraso, fue: {p}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn shallow_explica_sin_fallar() {
    let base = repo_fresco("shallow-base");
    toml_rust(&base);
    fs::write(base.join("app").join("main.rs"), "fn main() {\n    viva();\n}\n").unwrap();
    fs::write(
        base.join("app").join("lib.rs"),
        "fn huerfana_nueva() -> i32 {\n    7\n}\n\nfn viva() -> i32 {\n    2\n}\n",
    )
    .unwrap();
    commit(&base, "una sin uso");
    let src = format!("file://{}", base.display());
    let dir = std::env::temp_dir().join(format!(
        "mcview-19q-shallow-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    let out = Command::new("git")
        .args(["clone", "--depth", "1", "-q", &src, &dir.to_string_lossy()])
        .output()
        .expect("git clone corre");
    assert!(out.status.success(), "clone shallow: {}", String::from_utf8_lossy(&out.stderr));

    let (ok, v, stderr) = corre(&dir, &["--status", "DEAD_CANDIDATE", "--json", "--procedencia"]);
    assert!(ok, "shallow sale 0, stderr: {stderr}");
    let f = fila(&v, "huerfana_nueva");
    let p = procedencia_de(f);
    assert_eq!(
        p.get("clase").and_then(|c| c.as_str()),
        Some("no disponible"),
        "shallow lo dice, fue: {p}"
    );
    assert!(
        p.get("motivo").and_then(|m| m.as_str()).is_some_and(|m| m.contains("shallow")),
        "motivo shallow, fue: {p}"
    );
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&base);
}
