//! T-RUST-19DI: `changed_symbols.callers_outside_diff` counts only real
//! calls, at the real line.
//!
//! Fixture: a trait in `a.rs`, a production impl and a `#[cfg(test)]` impl in
//! `b.rs`, a real call in `c.rs`. Changing the test impl leaves no outside
//! caller; changing the production impl leaves exactly `c.rs:<line>`.

mod common;
use common::*;
use std::process::{Command, Stdio};

const B: &str = "use crate::a::Ejecutor;\n\npub struct Produccion;\n\nimpl Ejecutor for Produccion {\n    fn correr(&self) {}\n}\n\nimpl Produccion {\n    pub fn ejecutar(&self) {\n        self.correr();\n    }\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    pub struct Falso;\n\n    impl Ejecutor for Falso {\n        fn correr(&self) {}\n    }\n}\n";

fn workspace(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("mcview-19di-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let files = [
        ("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        ("src/lib.rs", "pub mod a;\npub mod b;\npub mod c;\n"),
        ("src/a.rs", "pub trait Ejecutor {\n    fn correr(&self);\n}\n"),
        ("src/b.rs", B),
        (
            "src/c.rs",
            "use crate::b::Produccion;\n\npub fn usar(p: Produccion) {\n    p.ejecutar();\n}\n",
        ),
    ];
    for (p, t) in files {
        let path = d.join(p);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, t).unwrap();
    }
    let st = Command::new(bin())
        .arg("--init")
        .current_dir(&d)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(st.success(), "--init");
    let git = |args: &[&str]| {
        let st = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&d)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(st.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "base"]);
    Dir(d)
}

fn editar(w: &Dir, viejo: &str, nuevo: &str) {
    let p = w.0.join("src/b.rs");
    let src = std::fs::read_to_string(&p).unwrap();
    assert!(src.contains(viejo), "{viejo:?} no está en b.rs");
    std::fs::write(&p, src.replacen(viejo, nuevo, 1)).unwrap();
}

fn outside(w: &Dir, loc: &str) -> Vec<String> {
    let v = json(&w.0, &["--diff", "HEAD"]);
    let cs = v["changed_symbols"].as_array().unwrap_or_else(|| panic!("{v}"));
    let f = cs
        .iter()
        .find(|f| f["loc"] == loc)
        .unwrap_or_else(|| panic!("sin símbolo {loc}: {v}"));
    f["callers_outside_diff"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn test_impl_change_has_no_outside_callers() {
    let w = workspace("test");
    // The trait impl inside `#[cfg(test)] mod tests` (b.rs:22): its only
    // entrant is the trait→impl dispatch link, which is not a call.
    editar(
        &w,
        "        fn correr(&self) {}\n    }\n}",
        "        fn correr(&self) {\n            let _ = 1;\n        }\n    }\n}",
    );
    assert_eq!(outside(&w, "src/b.rs:22"), Vec::<String>::new());
}

#[test]
fn production_impl_change_names_the_real_call() {
    let w = workspace("prod");
    editar(
        &w,
        "    pub fn ejecutar(&self) {\n        self.correr();\n    }",
        "    pub fn ejecutar(&self) {\n        let _ = 2;\n        self.correr();\n    }",
    );
    assert_eq!(outside(&w, "src/b.rs:10"), vec!["src/c.rs:4".to_owned()]);
}
