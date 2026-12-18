//! T0: the language registry is data plus one dispatch hook.

use mcview_extract::{extract_file, language_for_path, LANGUAGES};
use mcview_facts::FileFacts;
use std::path::Path;

#[test]
fn registered_python_extension_dispatches() {
    assert_eq!(LANGUAGES.len(), 5);
    let lang = language_for_path(Path::new("src/module.py")).expect("python registered");
    assert_eq!(lang.id, "python");
    assert_eq!(lang.extensions, &[".py"]);

    let facts = extract_file(Path::new("src/module.py"), "def f():\n    pass\n")
        .expect("registered extension dispatches");
    assert_eq!(facts.symbols.len(), 1);
    assert_eq!(facts.symbols[0].name, "f");
    assert_eq!(facts.symbols[0].kind, "function");
    assert_eq!((facts.symbols[0].line, facts.symbols[0].end), (1, 2));
}

#[test]
fn registered_rust_extension_dispatches() {
    let lang = language_for_path(Path::new("src/main.rs")).expect("rust registered");
    assert_eq!(lang.id, "rust");
    assert_eq!(lang.extensions, &[".rs"]);

    let facts = extract_file(Path::new("src/main.rs"), "pub fn main() {}\n")
        .expect("registered .rs dispatches");
    assert_eq!(facts.symbols.len(), 1);
    assert_eq!(facts.symbols[0].name, "main");
    assert_eq!(facts.symbols[0].kind, "function");
    assert_eq!((facts.symbols[0].line, facts.symbols[0].end), (1, 1));
}

#[test]
fn unregistered_extension_is_none_without_panic() {
    assert!(extract_file(Path::new("src/main.c"), "int main(void) { return 0; }\n").is_none());
    assert!(extract_file(Path::new("README"), "no extension\n").is_none());
}

#[test]
fn unparseable_registered_file_yields_empty_facts() {
    let facts = extract_file(Path::new("broken.py"), "def broken(:\n    pass\n")
        .expect("registered extension still dispatches");
    assert_eq!(facts, FileFacts::default());
}
