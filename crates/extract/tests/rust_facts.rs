//! T-RUST-04R acceptance (a): the Rust fixture against the table written
//! by hand in the ticket, transcribed literally below — never generated
//! by running the extractor. Acceptance (b) runs over the
//! repo's own `crates/`.

mod common;
use common::*;

use mcview_extract::{extract_for_path, extract_rust, FileFacts, LocaleScope};
use mcview_facts::{BlockEntry, DecoratorEntry, FnReturn, MethodOwner, RefSite, SkeletonEntry, SymbolFact, TypeFacts};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn fixture(rel: &str) -> String {
    let path = repo_root()
        .join("crates/extract/tests/rust_fixture")
        .join(rel);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("missing fixture {}: {e}", path.display()))
}

fn sym(name: &str, kind: &str, line: u32, end: u32) -> SymbolFact {
    sym_in("", name, kind, line, end)
}

/// T-RUST-04Q: the qualified defining module travels with the symbol.
fn sym_in(module: &str, name: &str, kind: &str, line: u32, end: u32) -> SymbolFact {
    SymbolFact {
        name: name.to_owned(),
        kind: kind.to_owned(),
        line,
        end,
        module: module.to_owned(),
    }
}

fn refsite(line: u32, name: &str) -> RefSite {
    refsite_to(line, name, "")
}

/// Una invocación real (`f()`): el extractor la marca `is_call`.
fn refsite_call_to(line: u32, name: &str, path: &str) -> RefSite {
    let mut s = refsite_to(line, name, path);
    s.is_call = true;
    s
}

/// T-RUST-04Q: the resolved qualified path travels with the site.
fn refsite_to(line: u32, name: &str, path: &str) -> RefSite {
    RefSite { is_call: false,
        line,
        name: name.to_owned(),
        fuerza: 1.0,
        lexico: true,
        path: path.to_owned(),
        origin: String::new(),
    }
}

fn locale(line: u32, name: &str, names: &[&str]) -> LocaleScope {
    LocaleScope {
        line,
        name: name.to_owned(),
        names: names.iter().map(|s| s.to_string()).collect(),
    }
}

/// T-RUST-04S: one skeleton per function symbol, hand-derived from the
/// shape rules (`ts.py:_shape`: nested node kinds to depth 3, text erased).
fn skel(line: u32, name: &str, skeleton: Option<&str>) -> SkeletonEntry {
    SkeletonEntry {
        line,
        name: name.to_owned(),
        skeleton: skeleton.map(|s| s.to_owned()),
    }
}

fn bloque(line: u32, name: &str, label: &str, start: u32, skeleton: &str) -> BlockEntry {
    BlockEntry {
        line,
        name: name.to_owned(),
        label: label.to_owned(),
        start,
        skeleton: skeleton.to_owned(),
    }
}

/// The fixture's `pub` surface, computed from the source: a symbol is a
/// root when `pub` appears on its declaration line before its name.
fn pub_roots(rel: &str, facts: &FileFacts) -> BTreeSet<String> {
    let src = fixture(rel);
    let lines: Vec<&str> = src.lines().collect();
    let mut roots = BTreeSet::new();
    for s in &facts.symbols {
        let line_text = lines.get((s.line - 1) as usize).copied().unwrap_or("");
        let before = match line_text.find(&s.name) {
            Some(idx) => &line_text[..idx],
            None => line_text,
        };
        if before
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|w| w == "pub")
        {
            roots.insert(s.name.clone());
        }
    }
    roots
}

#[test]
fn rust_fixture_facts_match_the_hand_written_table() {
    let expected_lib = FileFacts {
        symbols: vec![
            sym("entrada", "function", 3, 5),
            sym("helper", "function", 7, 9),
            sym("Contador", "type", 11, 13),
            sym("nuevo", "function", 16, 18),
            sym("incrementar", "function", 19, 21),
        ],
        locales: vec![
            locale(3, "entrada", &["x"]),
            locale(7, "helper", &["x"]),
            locale(16, "nuevo", &[]),
            locale(19, "incrementar", &["self"]),
        ],
        alias: BTreeMap::new(),
        // El `if`/`else` de `helper` cabe en una línea: sin marca (AUD-14).
        branches: Vec::new(),
        // T-RUST-04Q: `util::doble` resolves through the `pub mod util`
        // child walk; bare same-file names resolve to the caller module
        // (the crates-less fixture root, `""`).
        // T-RUST-04Q2 T0: argument and condition reads (`x`) are sites
        // too, pathless — the bridge drops them through `locales`, the
        // same split as the Python row.
        ref_sites: vec![
            refsite_call_to(4, "doble", "util::doble"),
            refsite(4, "x"),
            refsite_call_to(4, "helper", "helper"),
            refsite(4, "x"),
            refsite(8, "x"),
            refsite(8, "x"),
            refsite(8, "x"),
            refsite_to(17, "Contador", "Contador"),
        ],
        decorators: Vec::new(),
        // T-RUST-04S: one skeleton per function; `helper`'s `if`/`else`
        // are the only nested blocks (`x` / `-x`).
        skeletons: vec![
            skel(3, "entrada", Some("binary_expression(call_expression(scoped_identifier(identifier,identifier),arguments(identifier)),call_expression(identifier,arguments(identifier)))")),
            skel(7, "helper", Some("expression_statement(if_expression(binary_expression(identifier,integer_literal),block(identifier),else_clause(block)))")),
            skel(16, "nuevo", Some("struct_expression(type_identifier,field_initializer_list(field_initializer(field_identifier,integer_literal)))")),
            skel(19, "incrementar", Some("expression_statement(compound_assignment_expr(field_expression(self,field_identifier),integer_literal))")),
        ],
        blocks: vec![
            bloque(7, "helper", "if", 8, "identifier"),
            bloque(7, "helper", "else", 8, "unary_expression(identifier)"),
        ],
        // T-RUST-18M: fila Rust, sin default-exports.
        default_exports: Vec::new(),
        named_exports: Vec::new(),
        export_aliases: BTreeMap::new(),
        strings: Vec::new(),
        // T-RUST-19C: solo la fila TypeScript distingue módulos, enlaces
        // y ambientes.
        is_module: false,
        imports: BTreeMap::new(),
        ambient: Vec::new(),
        reexports: Vec::new(),
        ns_imports: BTreeMap::new(),
        // T-RUST-19M: el fixture solo tiene `impl` inherente (sin trait).
        impl_methods: Vec::new(),
        impl_headers: Vec::new(),
        // T-RUST-19AH: `nuevo` e `incrementar` viven en `impl Contador`.
        method_owners: vec![
            MethodOwner {
                line: 16,
                name: "nuevo".to_owned(),
                owner: "Contador".to_owned(),
            },
            MethodOwner {
                line: 19,
                name: "incrementar".to_owned(),
                owner: "Contador".to_owned(),
            },
        ],
        // T-RUST-19AH: el fixture no usa `cfg`.
        cfg_conds: Vec::new(),
        // T-RUST-19AE retorno M-722: el fixture no invoca macros de otro
        // archivo.
        macro_uses: Vec::new(),
        // T-RUST-19H: fila Rust, sin esperas, Suspense ni directiva.
        waits: Vec::new(),
        suspense: Vec::new(),
        directive: String::new(),
        decl_fields: Vec::new(),
        pattern_receivers: Vec::new(),
        deferred_receivers: Vec::new(),
        // T-RUST-19BD: `nuevo` declara devolver `Self` (= `Contador`).
        fn_returns: vec![FnReturn {
            line: 16,
            name: "nuevo".to_owned(),
            owner: "Contador".to_owned(),
            owner_path: "Contador".to_owned(),
            type_name: "Contador".to_owned(),
            type_path: "Contador".to_owned(),
            wrapped: false,
        }],
        type_aliases: Vec::new(),
        const_tables: Vec::new(),
        const_uses: Vec::new(),
        predeclared_refs: Vec::new(),
        mutated_consts: Vec::new(),
        const_use_collisions: Vec::new(),
        py_imports: Vec::new(),
        file_imports: Vec::new(),
        types: TypeFacts {
            // `nuevo` is written `-> Self`: its receiver's own type.
            fn_returns: vec![FnReturn {
                line: 16,
                name: "nuevo".to_owned(),
                owner: "Contador".to_owned(),
                type_name: "<propio>".to_owned(),
                type_path: "<propio>".to_owned(),
                ..FnReturn::default()
            }],
            method_owners: [(16, "nuevo"), (19, "incrementar")]
                .map(|(line, name)| MethodOwner {
                    line,
                    name: name.to_owned(),
                    owner: "Contador".to_owned(),
                })
                .to_vec(),
            ..TypeFacts::default()
        },
    };
    let expected_util = FileFacts {
        // T-RUST-04Q: `src/util.rs` defines the `util` module.
        symbols: vec![sym_in("util", "doble", "function", 2, 4)],
        locales: vec![locale(2, "doble", &["x"])],
        alias: BTreeMap::new(),
        branches: Vec::new(),
        // T-RUST-04Q2 T0: the two `x` reads are pathless sites for the
        // bridge to drop through `locales`.
        ref_sites: vec![refsite(3, "x"), refsite(3, "x")],
        decorators: vec![DecoratorEntry {
            line: 2,
            name: "doble".to_owned(),
            decorators: vec!["inline".to_owned()],
        }],
        skeletons: vec![skel(2, "doble", Some("binary_expression(identifier,identifier)"))],
        blocks: Vec::new(),
        // T-RUST-18M: fila Rust, sin default-exports.
        default_exports: Vec::new(),
        named_exports: Vec::new(),
        export_aliases: BTreeMap::new(),
        strings: Vec::new(),
        // T-RUST-19C: solo la fila TypeScript distingue módulos, enlaces
        // y ambientes.
        is_module: false,
        imports: BTreeMap::new(),
        ambient: Vec::new(),
        reexports: Vec::new(),
        ns_imports: BTreeMap::new(),
        // T-RUST-19M: sin `impl Trait` en el fixture.
        impl_methods: Vec::new(),
        impl_headers: Vec::new(),
        // T-RUST-19AH: `doble` es función libre; sin `cfg`.
        method_owners: Vec::new(),
        cfg_conds: Vec::new(),
        // T-RUST-19AE retorno M-722: el fixture no invoca macros de otro
        // archivo.
        macro_uses: Vec::new(),
        // T-RUST-19H: fila Rust, sin esperas, Suspense ni directiva.
        waits: Vec::new(),
        suspense: Vec::new(),
        directive: String::new(),
        decl_fields: Vec::new(),
        pattern_receivers: Vec::new(),
        deferred_receivers: Vec::new(),
        fn_returns: Vec::new(),
        type_aliases: Vec::new(),
        const_tables: Vec::new(),
        const_uses: Vec::new(),
        predeclared_refs: Vec::new(),
        mutated_consts: Vec::new(),
        const_use_collisions: Vec::new(),
        py_imports: Vec::new(),
        file_imports: Vec::new(),
        types: TypeFacts::default(),
    };

    let mut total_symbols = 0usize;
    let mut total_ref_sites = 0usize;
    let mut roots: BTreeSet<String> = BTreeSet::new();
    for (rel, expected) in [
        ("src/lib.rs", &expected_lib),
        ("src/util.rs", &expected_util),
    ] {
        let src = fixture(rel);
        let got = extract_for_path(rel, &src)
            .unwrap_or_else(|| panic!("{rel}: registry produced no facts"));
        assert_eq!(got.symbols, expected.symbols, "{rel}: symbols");
        assert_eq!(got.locales, expected.locales, "{rel}: locales");
        assert_eq!(got.alias, expected.alias, "{rel}: alias");
        assert_eq!(got.branches, expected.branches, "{rel}: branches");
        assert_eq!(got.ref_sites, expected.ref_sites, "{rel}: ref_sites");
        assert_eq!(got.decorators, expected.decorators, "{rel}: decorators");
        total_symbols += got.symbols.len();
        total_ref_sites += got.ref_sites.len();
        roots.extend(pub_roots(rel, &got));
        assert_eq!(got, *expected, "{rel}: whole facts");
    }
    assert_eq!(total_symbols, 5 + 1, "5 in lib.rs + 1 in util.rs");
    assert_eq!(total_ref_sites, 8 + 2, "8 in lib.rs + 2 in util.rs");
    assert_eq!(
        roots,
        ["Contador", "doble", "entrada", "incrementar", "nuevo"]
            .iter()
            .map(|s| s.to_string())
            .collect::<BTreeSet<_>>(),
        "roots are the fixture's pub surface"
    );
}

#[test]
fn alias_only_for_as_renames() {
    let src = "use a::b::Y as Z;\nuse a::b::W;\npub use c::Q as R;\nuse x::{P as S, T};\n";
    let facts = extract_rust(src).expect("rust facts");
    assert_eq!(
        facts.alias,
        BTreeMap::from([
            ("R".to_owned(), "Q".to_owned()),
            ("S".to_owned(), "P".to_owned()),
            ("Z".to_owned(), "Y".to_owned()),
        ])
    );
}

#[test]
fn unparseable_rust_yields_empty_facts_without_panic() {
    let facts = extract_rust("pub fn broken(:\n    x\n").expect("registered still dispatches");
    assert_eq!(facts, FileFacts::default());
    assert_eq!(
        extract_for_path("broken.rs", "pub fn broken(:\n").expect(".rs dispatches"),
        FileFacts::default()
    );
    assert_eq!(
        extract_rust("").expect("empty source parses"),
        FileFacts::default()
    );
}

/// Acceptance (b), determinism half: extraction over a versioned multi-file
/// fixture twice in one process gives byte-identical facts per file. The
/// fixture is the crate's own `tests/` tree (test sources, not the live
/// product code), so a change in `crates/*/src` never moves this test.
#[test]
fn workspace_extraction_is_deterministic() {
    let root = repo_root();
    let mut files: Vec<PathBuf> = Vec::new();
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                if name != "target" && name != "vendor" {
                    collect(&p, out);
                }
            } else if p.extension().map(|x| x == "rs").unwrap_or(false) {
                out.push(p);
            }
        }
    }
    collect(&root.join("crates/extract/tests"), &mut files);
    files.sort();
    assert!(files.len() > 3, "multi-file fixture found: {files:?}");

    // One file's facts. The first run is sequential and the second one
    // parallel (rayon's global pool, so RAYON_NUM_THREADS caps it): besides
    // being faster, the second run also proves that extraction does not
    // depend on the order or the thread files are read in.
    let one = |p: &PathBuf| -> (String, FileFacts) {
        let rel = p
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let src = std::fs::read_to_string(p).unwrap();
        let facts =
            extract_for_path(&rel, &src).unwrap_or_else(|| panic!("{rel}: no facts"));
        (rel, facts)
    };
    let first: Vec<(String, FileFacts)> = files.iter().map(one).collect();
    let second: Vec<(String, FileFacts)> = {
        use rayon::prelude::*;
        files.par_iter().map(one).collect()
    };
    assert_eq!(first, second, "two runs over crates/ must agree");

    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_refs = 0usize;
    let mut total_symbols = 0usize;
    for (_, f) in &first {
        total_symbols += f.symbols.len();
        total_refs += f.ref_sites.len();
        for s in &f.symbols {
            *by_kind.entry(s.kind.clone()).or_default() += 1;
        }
    }
    assert!(total_symbols > 0, "workspace yields symbols");
    assert!(total_refs > 0, "workspace yields ref_sites");
    eprintln!(
        "workspace files={} symbols={} by_kind={:?} ref_sites={}",
        first.len(),
        total_symbols,
        by_kind,
        total_refs
    );
}

fn marcas(src: &str) -> Vec<(u32, String)> {
    extract_rust(src)
        .expect("rust extrae")
        .branches
        .into_iter()
        .map(|b| (b.line, b.mark))
        .collect()
}

#[test]
fn branches_nombran_el_if_y_su_brazo() {
    // AUD-14: `<línea del if>#si|no` sobre las líneas de cada brazo, como la
    // fila Python; el `else if` cae en el `no` del `if` de arriba.
    let src = "fn f() {\n    if a() {\n        b();\n    } else if c() {\n        d();\n    } else {\n        // nota\n        e(\n            1,\n        );\n    }\n}\n";
    let want: Vec<(u32, String)> = [
        (3, "2#si"),
        (4, "2#no"),
        (5, "4#si"),
        (6, "2#no"),
        (7, "4#no"),
        (8, "4#no"),
        (9, "4#no"),
        (10, "4#no"),
        (11, "2#no"),
    ]
    .map(|(l, m)| (l, m.to_owned()))
    .to_vec();
    assert_eq!(marcas(src), want);
}

#[test]
fn branches_solo_marcan_lo_que_un_brazo_demuestra() {
    // Dos `if` independientes nunca comparten condicional, y un bucle no es
    // una bifurcación.
    let src = "fn f() {\n    if a() {\n        b();\n    }\n    if c() {\n        d();\n    }\n    while e() {\n        g();\n    }\n}\n";
    assert_eq!(marcas(src), vec![(3, "2#si".to_owned()), (6, "5#si".to_owned())]);
    // En una sola línea la marca no separa la condición de los brazos.
    assert_eq!(marcas("fn f() {\n    if a() { b() } else { c() }\n}\n"), vec![]);
}
