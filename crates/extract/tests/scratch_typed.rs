// Scratch: counts synthesized `T::m` receiver paths (deleted after use).
use mcview_extract::extract_rust;

#[test]
fn scratch_typed_receivers() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for rel in [
        "crates/cli/src/cmd_orient.rs",
        "crates/views/src/orient.rs",
        "crates/cli/src/mcp.rs",
        "crates/cli/src/cmd_diff.rs",
        "crates/extract/src/rust_extract.rs",
    ] {
        let src = std::fs::read_to_string(root.join(rel)).unwrap();
        let facts = extract_rust(&src).unwrap();
        let typed: Vec<String> = facts
            .ref_sites
            .iter()
            .filter(|r| r.lexico && r.path.contains("::"))
            .filter(|r| {
                let mut it = r.path.rsplit("::");
                let last = it.next().unwrap_or("");
                let prev = it.next().unwrap_or("");
                last == r.name && prev.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            })
            .map(|r| format!("{}: {} -> {}", r.line, r.name, r.path))
            .collect();
        println!("== {rel}: {} typed", typed.len());
        for t in typed.iter().take(40) {
            println!("  {t}");
        }
    }
}
