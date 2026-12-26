//! T0: the language registry is data plus one dispatch hook.

use mcview_extract::{extract_for_path, language_for_path, unread_line, LANGUAGES};
use std::path::Path;

#[test]
fn registered_python_extension_dispatches() {
    assert_eq!(LANGUAGES.len(), 5);
    let lang = language_for_path(Path::new("src/module.py")).expect("python registered");
    assert_eq!(lang.id, "python");
    assert_eq!(lang.extensions, &[".py"]);

    let facts = extract_for_path("src/module.py", "def f():\n    pass\n")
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

    let facts = extract_for_path("src/main.rs", "pub fn main() {}\n")
        .expect("registered .rs dispatches");
    assert_eq!(facts.symbols.len(), 1);
    assert_eq!(facts.symbols[0].name, "main");
    assert_eq!(facts.symbols[0].kind, "function");
    assert_eq!((facts.symbols[0].line, facts.symbols[0].end), (1, 1));
}

#[test]
fn unregistered_extension_is_none_without_panic() {
    assert!(extract_for_path("src/main.c", "int main(void) { return 0; }\n").is_none());
    assert!(extract_for_path("README", "no extension\n").is_none());
}

#[test]
fn a_syntax_error_loses_only_what_surrounds_it() {
    let broken = "def whole():\n    pass\n\n\ndef broken():\n    x = = 1\n";
    let facts = extract_for_path("broken.py", broken).expect("registered extension dispatches");
    assert!(facts.symbols.iter().any(|s| s.name == "whole"), "{:?}", facts.symbols);
    assert_eq!(unread_line("broken.py", broken), Some(6));
    assert_eq!(unread_line("whole.py", "def whole():\n    pass\n"), None);
    // Nothing in the file parses: no facts, and it is said.
    let nothing = "def broken(:\n    pass\n";
    assert!(extract_for_path("broken.py", nothing).is_some());
    assert_eq!(unread_line("broken.py", nothing), Some(1));
}
