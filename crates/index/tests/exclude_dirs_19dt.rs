//! T-RUST-19DT: `[exclude].dirs` con barra final o con ruta excluye de verdad
//! en el recorrido del índice. Un nombre simple sigue excluyendo por nombre,
//! en cualquier profundidad.

use mcview_facts::{Config, DEFAULT_IGNORED};
use mcview_index::Index;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(tag: &str) -> TempRoot {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "mcview-exclude-dirs-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp root");
        TempRoot(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(&path, body).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
}

fn cfg_con_dirs(root: &Path, dirs: &[&str]) -> Config {
    let mut ignored_dirs: BTreeSet<String> =
        DEFAULT_IGNORED.iter().map(|s| s.to_string()).collect();
    ignored_dirs.extend(dirs.iter().map(|d| d.to_string()));
    Config {
        root: root.to_path_buf(),
        language: "python".to_owned(),
        ignored_dirs,
        ..Config::default()
    }
}

fn indexed(root: &Path, dirs: &[&str]) -> Vec<String> {
    Index::from_config(cfg_con_dirs(root, dirs))
        .expect("index opens")
        .facts()
        .keys()
        .cloned()
        .collect()
}

/// Un proyecto con la misma carpeta en la raíz y anidada, una ruta exacta y
/// una copia de esa ruta en otro lugar que NO debe salir.
fn proyecto_formas(root: &Path) {
    write(root, "src/a.py", "x = 1\n");
    write(root, "target/debug/gen.py", "y = 2\n");
    write(root, "sub/target/gen.py", "z = 3\n");
    write(root, "crates/views/tests/golden/g.py", "g = 1\n");
    write(root, "otro/crates/views/tests/golden/h.py", "h = 2\n");
    write(root, "modulo/basura/b.py", "b = 3\n");
}

#[test]
fn nombre_simple_excluye_en_la_raiz_y_anidado() {
    let root = TempRoot::new("simple");
    proyecto_formas(root.path());
    let got = indexed(root.path(), &["basura"]);
    assert_eq!(
        got,
        vec![
            "crates/views/tests/golden/g.py",
            "otro/crates/views/tests/golden/h.py",
            "src/a.py",
            "sub/target/gen.py",
            "target/debug/gen.py",
        ],
        "modulo/basura sale; el resto queda"
    );
}

#[test]
fn nombre_con_barra_final_excluye_en_la_raiz_y_anidado() {
    let root = TempRoot::new("barra");
    proyecto_formas(root.path());
    let got = indexed(root.path(), &["target/"]);
    assert_eq!(
        got,
        vec![
            "crates/views/tests/golden/g.py",
            "modulo/basura/b.py",
            "otro/crates/views/tests/golden/h.py",
            "src/a.py",
        ],
        "target/ excluye target y sub/target"
    );
}

#[test]
fn ruta_excluye_solo_esa_carpeta() {
    let root = TempRoot::new("ruta");
    proyecto_formas(root.path());
    let got = indexed(root.path(), &["crates/views/tests/golden/"]);
    assert_eq!(
        got,
        vec![
            "modulo/basura/b.py",
            "otro/crates/views/tests/golden/h.py",
            "src/a.py",
            "sub/target/gen.py",
            "target/debug/gen.py",
        ],
        "la ruta exacta sale; la copia en otro/ queda"
    );
}

#[test]
fn ruta_con_punto_y_barra_invertida_se_normaliza() {
    let root = TempRoot::new("normaliza");
    proyecto_formas(root.path());
    let got = indexed(root.path(), &[".\\crates/views/tests/golden\\"]);
    assert_eq!(
        got,
        vec![
            "modulo/basura/b.py",
            "otro/crates/views/tests/golden/h.py",
            "src/a.py",
            "sub/target/gen.py",
            "target/debug/gen.py",
        ],
        "`./` y `\\` se normalizan antes de comparar"
    );
}

/// `[exclude].patterns` saca los archivos cuya ruta calza (búsqueda, como
/// `re.search`).
#[test]
fn patterns_saca_los_archivos_que_calzan() {
    let root = TempRoot::new("patterns");
    proyecto_formas(root.path());
    let cfg = Config {
        excluded_patterns: vec!["rc/a".to_owned()],
        ..cfg_con_dirs(root.path(), &["target/", "crates/"])
    };
    let idx = Index::from_config(cfg).expect("index opens");
    assert_eq!(
        idx.facts().keys().collect::<Vec<_>>(),
        vec!["modulo/basura/b.py"],
        "src/a.py sale por el patrón; el resto queda"
    );
}

/// `--reindex` también obedece `[exclude].dirs`.
#[test]
fn reindex_obedece_las_mismas_reglas() {
    let root = TempRoot::new("reindex");
    write(root.path(), "src/a.py", "def alfa():\n    return 1\n");
    write(
        root.path(),
        "target/gen.py",
        "def basura():\n    return 0\n",
    );
    let toml = root.path().join("mcview.toml");
    std::fs::write(
        &toml,
        "[project]\nname = \"r\"\n\n[exclude]\ndirs = [\"target/\"]\n",
    )
    .expect("toml");
    let report = Index::reindex(&toml).expect("reindex");
    assert_eq!(
        report.symbols, 1,
        "solo alfa: {report:?} (basura vive en target/)"
    );
}

/// `--reindex` cuenta lo mismo que el resumen, en cualquier lenguaje, y
/// `reparsed` baja a cero cuando nada cambió.
#[test]
fn reindex_cuenta_los_archivos_de_todos_los_lenguajes() {
    for (language, file, body) in [
        ("python", "src/a.py", "class C:\n    def m(self):\n        return 1\n"),
        ("rust", "src/lib.rs", "pub struct S;\npub fn f() -> S {\n    S\n}\n"),
        ("go", "a.go", "package a\n\nfunc A() int { return 1 }\n"),
        ("typescript", "src/a.ts", "export function a() { return 1 }\n"),
    ] {
        let root = TempRoot::new(&format!("reindex-{language}"));
        write(root.path(), file, body);
        write(root.path(), "notas.txt", "nada\n");
        let toml = root.path().join("mcview.toml");
        std::fs::write(
            &toml,
            format!("[project]\nname = \"r\"\nlanguage = \"{language}\"\n"),
        )
        .expect("toml");
        let report = Index::reindex(&toml).expect("reindex");
        let census = Index::open(&toml).expect("index opens").census();
        assert!(report.symbols > 0, "{language}: {report:?}");
        assert_eq!(
            (report.symbols, report.files, report.reparsed),
            (census.symbols, 1, 1),
            "{language}"
        );
        let again = Index::reindex(&toml).expect("reindex");
        assert_eq!((again.symbols, again.files, again.reparsed), (census.symbols, 1, 0), "{language}");
    }
}
