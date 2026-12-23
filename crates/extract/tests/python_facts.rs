//! Snippet-level facts, with expected values taken from the Python oracle
//! (`extraction/core.py::_extract` over `ast.parse`) for the same sources:
//! BFS walk order, scope inheritance rules from `selfcheck/check_reach.py`,
//! and the branch-mark quirks the golden freezes.

use mcview_extract::extract_python;
use mcview_facts::{BranchMark, DecoratorEntry, FileFacts, LocaleScope, RefSite, SymbolFact};
use std::collections::BTreeMap;

fn sym(name: &str, kind: &str, line: u32, end: u32) -> SymbolFact {
    SymbolFact {
        name: name.to_owned(),
        kind: kind.to_owned(),
        line,
        end,
        // T-RUST-04Q: only the Rust row resolves modules.
        module: String::new(),
    }
}

fn refsite(line: u32, name: &str, fuerza: f64, lexico: bool) -> RefSite {
    refsite_to(line, name, fuerza, lexico, false)
}

/// Una invocación real (`f()`, `obj.m()`): el extractor la marca.
fn refsite_call(line: u32, name: &str, fuerza: f64, lexico: bool) -> RefSite {
    refsite_to(line, name, fuerza, lexico, true)
}

fn refsite_to(
    line: u32,
    name: &str,
    fuerza: f64,
    lexico: bool,
    is_call: bool,
) -> RefSite {
    RefSite { is_call,
        line,
        name: name.to_owned(),
        fuerza,
        lexico,
        // T-RUST-04Q: only the Rust row resolves paths.
        path: String::new(),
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

#[test]
fn symbols_and_refs_follow_ast_walk_bfs_order() {
    let facts = extract_python(
        "def a():\n    def n():\n        deep()\n    shallow()\ndef b():\n    pass\n",
    );
    // ast.walk is breadth-first: b (depth 1) precedes n (depth 2), and the
    // shallow call's name precedes the nested one.
    assert_eq!(
        facts.symbols,
        vec![
            sym("a", "function", 1, 4),
            sym("b", "function", 5, 6),
            sym("n", "function", 2, 3),
        ]
    );
    assert_eq!(
        facts.ref_sites,
        vec![
            refsite_call(4, "shallow", 1.0, true),
            refsite_call(3, "deep", 1.0, true)
        ]
    );
    assert_eq!(
        facts.locales,
        vec![
            locale(1, "a", &[]),
            locale(2, "n", &[]),
            locale(5, "b", &[])
        ]
    );
    assert_eq!(
        facts.decorators,
        vec![
            DecoratorEntry {
                line: 1,
                name: "a".to_owned(),
                decorators: vec![]
            },
            DecoratorEntry {
                line: 2,
                name: "n".to_owned(),
                decorators: vec![]
            },
            DecoratorEntry {
                line: 5,
                name: "b".to_owned(),
                decorators: vec![]
            },
        ]
    );
}

#[test]
fn locales_match_check_reach_scope_semantics() {
    // Mirrors the Python fixture of selfcheck/check_reach.py: a local shadow
    // binds, `global` unbinds, a comprehension variable does not bind in the
    // enclosing function when read outside it.
    let src = "\ndef docs_read(document_id):\n    return {\"id\": document_id}\n\n\ndef helper_called(x):\n    return x + 1\n\n\ndef local_shadow(audit):\n    docs_read = audit.get(\"x\") or 0\n    other = docs_read + 1\n    return other\n\n\ndef declares_global(v):\n    global helper_called\n    helper_called = v\n    return helper_called\n\n\ndef uses_comprehension(xs):\n    _ = [helper_called for helper_called in xs]\n    return helper_called(1)\n";
    let facts = extract_python(src);
    assert_eq!(
        facts.locales,
        vec![
            locale(2, "docs_read", &["document_id"]),
            locale(6, "helper_called", &["x"]),
            locale(10, "local_shadow", &["audit", "docs_read", "other"]),
            locale(16, "declares_global", &["v"]),
            locale(22, "uses_comprehension", &["_", "xs"]),
        ]
    );
}

#[test]
fn nested_function_locales_inherit_enclosing_bindings() {
    let facts = extract_python(
        "def outer():\n    bound = 1\n    def inner():\n        return bound\n    return inner\n",
    );
    assert_eq!(
        facts.locales,
        vec![
            locale(1, "outer", &["bound"]),
            locale(3, "inner", &["bound"]),
        ]
    );
}

#[test]
fn try_branches_reproduce_oracle_marks() {
    // The oracle builds `exc{k}` marks keyed on handler-body statements,
    // which are never direct children of Try: they never land. Only `try`
    // and `else` lines are marked. Parity means reproducing that.
    let facts =
        extract_python("try:\n    x()\nexcept E:\n    y()\nelse:\n    z()\nfinally:\n    w()\n");
    assert_eq!(
        facts.branches,
        vec![
            BranchMark {
                line: 2,
                mark: "1#try".to_owned()
            },
            BranchMark {
                line: 6,
                mark: "1#else".to_owned()
            },
        ]
    );
    assert_eq!(
        facts.ref_sites,
        vec![
            refsite(3, "E", 1.0, true),
            refsite_call(2, "x", 1.0, true),
            refsite_call(6, "z", 1.0, true),
            refsite_call(8, "w", 1.0, true),
            refsite_call(4, "y", 1.0, true),
        ]
    );
}

#[test]
fn decorated_def_line_is_the_def_line_and_branch_marks_decorator() {
    let facts = extract_python("if c:\n    @dec\n    def f():\n        a()\nelse:\n    b()\n");
    assert_eq!(facts.symbols, vec![sym("f", "function", 3, 4)]);
    assert_eq!(
        facts.decorators,
        vec![DecoratorEntry {
            line: 3,
            name: "f".to_owned(),
            decorators: vec!["dec".to_owned()]
        }]
    );
    assert_eq!(
        facts.branches,
        vec![
            BranchMark {
                line: 2,
                mark: "1#si".to_owned()
            },
            BranchMark {
                line: 3,
                mark: "1#si".to_owned()
            },
            BranchMark {
                line: 4,
                mark: "1#si".to_owned()
            },
            BranchMark {
                line: 6,
                mark: "1#no".to_owned()
            },
        ]
    );
    assert_eq!(
        facts.ref_sites,
        vec![
            refsite(1, "c", 1.0, true),
            refsite(2, "dec", 1.0, true),
            refsite_call(6, "b", 1.0, true),
            refsite_call(4, "a", 1.0, true),
        ]
    );
}

#[test]
fn dict_keys_precede_values_and_attributes_unwind_out_in() {
    let facts = extract_python("def f():\n    x = {a: b, c: d}\n    return a.b.c\n");
    assert_eq!(
        facts.ref_sites,
        vec![
            refsite(3, "c", 0.25, false),
            refsite(2, "a", 1.0, true),
            refsite(2, "c", 1.0, true),
            refsite(2, "b", 1.0, true),
            refsite(2, "d", 1.0, true),
            refsite(3, "b", 0.25, false),
            refsite(3, "a", 1.0, true),
        ]
    );
    assert_eq!(facts.locales, vec![locale(1, "f", &["x"])]);
}

#[test]
fn aliased_imports_map_alias_to_last_component_and_reference_original() {
    let facts =
        extract_python("import a.b as ab, c.d\nfrom x import y as yy, z\nfrom . import rel\n");
    let mut alias = BTreeMap::new();
    alias.insert("ab".to_owned(), "b".to_owned());
    alias.insert("yy".to_owned(), "y".to_owned());
    assert_eq!(facts.alias, alias);
    assert_eq!(
        facts.ref_sites,
        vec![
            refsite(1, "b", 1.0, true),
            refsite(1, "d", 1.0, true),
            refsite(2, "y", 1.0, true),
            refsite(2, "z", 1.0, true),
            refsite(3, "rel", 1.0, true),
        ]
    );
}

#[test]
fn lambda_params_bind_only_when_every_read_is_inside() {
    let facts = extract_python("def f(a, /, b, *args, c=1, **kw):\n    g(lambda p, q=qq: p)\n");
    assert_eq!(
        facts.locales,
        vec![locale(1, "f", &["a", "args", "b", "c", "kw", "p", "q"])]
    );
    assert_eq!(
        facts.ref_sites,
        vec![
            refsite_call(2, "g", 1.0, true),
            refsite(2, "p", 1.0, true),
            refsite(2, "qq", 1.0, true),
        ]
    );
}

#[test]
fn builtin_names_are_not_ref_sites_but_attributes_can_be() {
    let facts = extract_python("def f():\n    return len([print])\n");
    assert_eq!(facts.ref_sites, Vec::<RefSite>::new());
    let facts = extract_python("def f():\n    return obj.append(1)\n");
    assert_eq!(
        facts.ref_sites,
        vec![
            refsite_call(2, "append", 0.25, false),
            refsite(2, "obj", 1.0, true)
        ]
    );
    let _ = FileFacts::default();
}
