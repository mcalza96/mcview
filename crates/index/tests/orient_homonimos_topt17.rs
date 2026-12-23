//! T-OPT-17: `--orient` builds the homonym entries once, per file and in
//! parallel. The answer must be the one the full facts give, in the same
//! order, on a fast-path open.

use mcview_index::Index;

#[test]
fn orient_reads_the_same_homonyms_from_the_cache_as_from_all_facts() {
    let dir = std::env::temp_dir().join(format!("mcview-topt17-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let toml = dir.join("mcview.toml");
    std::fs::write(&toml, "[project]\nname = \"r\"\nlanguage = \"rust\"\n").unwrap();
    // The same function in eight files, one of them diverged, and the same
    // method on eight types (only the closest pair, m0/m1, is reported).
    for i in 0..8 {
        let extra = if i == 5 { "    let b = b + 1;\n" } else { "" };
        std::fs::write(
            dir.join(format!("src/m{i}.rs")),
            format!(
                "pub struct T{i};\nimpl T{i} {{\n    pub fn arma_total(&self, a: u32) -> u32 {{\n        let x = a * 2;\n        let y = x + 7;\n        let z = y - a;\n        let w = z ^ y;\n        w + x\n    }}\n}}\npub fn suma_total(a: u32, b: u32) -> u32 {{\n{extra}    let c = a + b;\n    let d = c * 2;\n    let e = d - a;\n    e + c\n}}\n"
            ),
        )
        .unwrap();
    }
    let full = {
        let mut idx = Index::open(&toml).unwrap();
        idx.facts();
        idx.orient("src/m1.rs").unwrap()
    };
    Index::open(&toml).unwrap().orient("src/m1.rs").unwrap();
    let mut idx = Index::open(&toml).unwrap();
    let fast = idx.orient("src/m1.rs").unwrap();
    let files = fast.files.iter().cloned().collect();
    assert!(!full.homonyms.is_empty() && !full.cross_type.is_empty());
    assert_eq!(fast, full);
    assert_eq!(fast.homonyms, idx.homonyms_for(&files));
    assert_eq!(fast.cross_type, idx.cross_type_for(&files));
    let _ = std::fs::remove_dir_all(&dir);
}
