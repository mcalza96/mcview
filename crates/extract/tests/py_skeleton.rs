//! T-RUST-02B: Python fingerprints with byte parity against the oracle
//! (`extraction/core.py`: `_Anonymizer`, `_fingerprint`, `_nested_bodies`).
//!
//! The contract under test is the BINARY's JSON (`skeletons` per function,
//! `blocks` per nested block), read here as plain `serde_json::Value`: on
//! main the Python row carries no fingerprints, so every case below falls
//! as an assertion on the result (`assert!`/`assert_eq!`), never as an
//! exception nor as an import error. The hardcoded strings are the oracle's
//! own output for the same sources (`Project._fingerprint(None, body, 1)`
//! and the `_nested_bodies` walk), frozen here so a drift in either side
//! breaks the suite.
//!
//! `exact_a.py` carries a docstring and `exact_b.py` does not: sharing
//! their skeleton proves docstring filtering, not just renaming.

use mcview_extract::extract_for_path;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/py_dup_fixture")
}

fn facts_json(rel: &str) -> serde_json::Value {
    // T-RUST-14C (D-18): el fixture en disco va como `.py.txt`; `rel`
    // (`.py`) sigue declarando el lenguaje al extractor.
    let src = std::fs::read_to_string(root().join(format!("{rel}.txt")))
        .unwrap_or_else(|e| panic!("missing {rel}: {e}"));
    let facts =
        extract_for_path(rel, &src).unwrap_or_else(|| panic!("{rel}: registry gives no facts"));
    serde_json::to_value(&facts).expect("facts serialize to JSON")
}

/// `(skeleton entry present, its value)` for `name`: `None` = no entry at
/// all (main, where the Python row carries no fingerprints); `Some(None)`
/// = an entry with a null skeleton (a docstring-only body, like the
/// oracle's `None`).
fn skeleton_of(v: &serde_json::Value, name: &str) -> Option<Option<String>> {
    v.get("skeletons")?.as_array()?.iter().find_map(|e| {
        if e.get("name")?.as_str()? == name {
            Some(match e.get("skeleton")? {
                serde_json::Value::String(s) => Some(s.clone()),
                _ => None,
            })
        } else {
            None
        }
    })
}

/// Unwrap helpers that fail as RESULT assertions: on main the Python row
/// carries no fingerprints, so the `assert!`s below (not the `unwrap`s)
/// are what break — an empty entry is a wrong result, never an error.
fn must_entry(v: &serde_json::Value, name: &str) -> Option<String> {
    let entry = skeleton_of(v, name);
    assert!(entry.is_some(), "{name} has a skeleton entry, got {v}");
    entry.unwrap()
}

fn must_body(v: &serde_json::Value, name: &str) -> String {
    let skel = must_entry(v, name);
    assert!(skel.is_some(), "{name} has a body, got null");
    skel.unwrap()
}

fn blocks_of(v: &serde_json::Value, name: &str) -> Vec<(u32, String, String)> {
    v.get("blocks")
        .and_then(|b| b.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.get("name").and_then(|n| n.as_str()) == Some(name))
        .filter_map(|e| {
            Some((
                e.get("start")?.as_u64()? as u32,
                e.get("label")?.as_str()?.to_owned(),
                e.get("skeleton")?.as_str()?.to_owned(),
            ))
        })
        .collect()
}

fn facts_of_src(rel: &str, src: &str) -> serde_json::Value {
    let facts = extract_for_path(rel, src).unwrap_or_else(|| panic!("{rel}: no facts"));
    serde_json::to_value(&facts).expect("facts serialize to JSON")
}

#[test]
fn renombradas_con_docstring_comparten_skeleton() {
    let a = facts_json("exact_a.py");
    let b = facts_json("exact_b.py");
    assert!(a.get("skeletons").is_some(), "the binary carries skeletons, got {a}");
    assert!(b.get("skeletons").is_some(), "the binary carries skeletons, got {b}");
    let sa = must_entry(&a, "gemela_uno");
    let sb = must_entry(&b, "gemela_dos");
    assert!(sa.is_some(), "gemela_uno has a body, got null");
    assert_eq!(sa, sb, "renamed copies share their skeleton (docstring filtered)");
}

#[test]
fn copia_cercana_con_sentencia_extra_difiere() {
    let a = facts_json("exact_a.py");
    let c = facts_json("cerca.py");
    assert!(a.get("skeletons").is_some(), "the binary carries skeletons, got {a}");
    assert!(c.get("skeletons").is_some(), "the binary carries skeletons, got {c}");
    let sa = must_entry(&a, "gemela_uno");
    let sc = must_entry(&c, "cercana");
    assert!(sa.is_some() && sc.is_some(), "both have bodies");
    assert_ne!(sa, sc, "one more statement changes the skeleton");
}

#[test]
fn skeleton_byte_a_byte_contra_el_oraculo() {
    let a = facts_json("exact_a.py");
    let sa = must_body(&a, "gemela_uno");
    assert_eq!(
        sa,
        "Module([Assign([Name('_', Store())], BinOp(Name('_', Load()), Add(), Name('_', Load()))), \
         If(Compare(Name('_', Load()), [Gt()], [Constant('_')]), [Return(Name('_', Load()))], [Return(Constant('_'))])])",
    );
}

#[test]
fn bloques_en_orden_del_oraculo_try_with_for_while() {
    let v = facts_json("bloques.py");
    assert!(v.get("blocks").is_some(), "the binary carries blocks, got {v}");
    assert_eq!(
        blocks_of(&v, "procesa"),
        vec![
            (
                14u32,
                "with".to_owned(),
                "Module([Assign([Name('_', Store())], Call(Attribute(Name('_', Load()), '_', Load())))])"
                    .to_owned(),
            ),
            (
                10u32,
                "try".to_owned(),
                "Module([Assign([Name('_', Store())], Call(Name('_', Load()), [Name('_', Load())]))])"
                    .to_owned(),
            ),
            (
                12u32,
                "except".to_owned(),
                "Module([Assign([Name('_', Store())], Constant('_'))])".to_owned(),
            ),
            (
                8u32,
                "while".to_owned(),
                "Module([AugAssign(Name('_', Store()), Sub(), Constant('_'))])".to_owned(),
            ),
            (
                3u32,
                "for".to_owned(),
                "Module([If(Compare(Name('_', Load()), [Gt()], [Constant('_')]), [AugAssign(Name('_', Store()), Add(), Name('_', Load()))])])"
                    .to_owned(),
            ),
            (
                3u32,
                "for-else".to_owned(),
                "Module([Assign([Name('_', Store())], Constant('_'))])".to_owned(),
            ),
            (
                4u32,
                "if".to_owned(),
                "Module([AugAssign(Name('_', Store()), Add(), Name('_', Load()))])".to_owned(),
            ),
        ]
    );
}

#[test]
fn bloque_else_de_if_lleva_tipo_linea_y_contenido() {
    let v = facts_of_src(
        "else_if.py",
        "def f(x):\n    if x:\n        y = 1\n    else:\n        y += x\n",
    );
    let bloques = blocks_of(&v, "f");
    assert_eq!(
        bloques.iter().filter(|b| b.1 == "else").count(),
        1,
        "un solo bloque else: {bloques:?}"
    );
    assert!(
        bloques.contains(&(
            2u32,
            "else".to_owned(),
            "Module([AugAssign(Name('_', Store()), Add(), Name('_', Load()))])".to_owned(),
        )),
        "el else de la línea 2 con su contenido: {bloques:?}"
    );
}

#[test]
fn bloque_while_else_lleva_tipo_linea_y_contenido() {
    let v = facts_of_src(
        "while_else.py",
        "def f(n):\n    while n > 0:\n        n -= 1\n    else:\n        n = 0\n",
    );
    let bloques = blocks_of(&v, "f");
    assert_eq!(
        bloques.iter().filter(|b| b.1 == "while-else").count(),
        1,
        "un solo bloque while-else: {bloques:?}"
    );
    assert!(
        bloques.contains(&(
            2u32,
            "while-else".to_owned(),
            "Module([Assign([Name('_', Store())], Constant('_'))])".to_owned(),
        )),
        "el while-else de la línea 2 con su contenido: {bloques:?}"
    );
}

#[test]
fn bloque_try_else_lleva_tipo_linea_y_contenido() {
    let v = facts_of_src(
        "try_else.py",
        "def f():\n    try:\n        v = carga()\n    except ValueError:\n        v = 0\n    else:\n        v += 1\n",
    );
    let bloques = blocks_of(&v, "f");
    assert_eq!(
        bloques.iter().filter(|b| b.1 == "try-else").count(),
        1,
        "un solo bloque try-else: {bloques:?}"
    );
    assert!(
        bloques.contains(&(
            2u32,
            "try-else".to_owned(),
            "Module([AugAssign(Name('_', Store()), Add(), Constant('_'))])".to_owned(),
        )),
        "el try-else de la línea 2 con su contenido: {bloques:?}"
    );
}

#[test]
fn bloque_finally_lleva_tipo_linea_y_contenido() {
    let v = facts_of_src(
        "finally.py",
        "def f():\n    try:\n        v = carga()\n    except ValueError:\n        v = 0\n    finally:\n        v += 1\n",
    );
    let bloques = blocks_of(&v, "f");
    assert_eq!(
        bloques.iter().filter(|b| b.1 == "finally").count(),
        1,
        "un solo bloque finally: {bloques:?}"
    );
    assert!(
        bloques.contains(&(
            2u32,
            "finally".to_owned(),
            "Module([AugAssign(Name('_', Store()), Add(), Constant('_'))])".to_owned(),
        )),
        "el finally de la línea 2 con su contenido: {bloques:?}"
    );
}

#[test]
fn cuerpo_solo_docstring_da_skeleton_nulo() {
    let v = facts_json("bloques.py");
    assert_eq!(
        skeleton_of(&v, "solo_doc"),
        Some(None),
        "a docstring-only body fingerprints to null, like the oracle's None"
    );
}

#[test]
fn salida_determinista_doble_corrida() {
    // Aceptación 4: dos corridas sobre el mismo fixture, salida idéntica.
    let src = std::fs::read_to_string(root().join("bloques.py.txt"))
        .unwrap_or_else(|e| panic!("missing bloques.py: {e}"));
    let a = serde_json::to_value(
        &extract_for_path("bloques.py", &src).expect("bloques.py: no facts"),
    )
    .expect("facts serialize to JSON");
    let b = serde_json::to_value(
        &extract_for_path("bloques.py", &src).expect("bloques.py: no facts"),
    )
    .expect("facts serialize to JSON");
    assert_eq!(a, b, "two runs over the same source are identical");
}

#[test]
fn def_anidada_no_duplica_bloques() {
    let v = facts_of_src(
        "anidada.py",
        "def externa(items):\n    total = 0\n    def interna(x):\n        return x * 2\n    for y in items:\n        total += interna(y)\n    return total\n",
    );
    let skel = must_body(&v, "externa");
    assert_eq!(
        skel,
        "Module([Assign([Name('_', Store())], Constant('_')), \
         FunctionDef('interna', arguments([], [arg('_')]), [Return(BinOp(Name('_', Load()), Mult(), Constant('_')))]), \
         For(Name('_', Store()), Name('_', Load()), [AugAssign(Name('_', Store()), Add(), Call(Name('_', Load()), [Name('_', Load())]))]), \
         Return(Name('_', Load()))])",
    );
    // The nested `def` prunes the walk: only the `for` block, nothing from
    // `interna`.
    assert_eq!(
        blocks_of(&v, "externa"),
        vec![(
            5u32,
            "for".to_owned(),
            "Module([AugAssign(Name('_', Store()), Add(), Call(Name('_', Load()), [Name('_', Load())]))])"
                .to_owned(),
        )]
    );
}

#[test]
fn async_with_y_await_conservan_su_forma() {
    let v = facts_of_src(
        "async_fn.py",
        "async def baja(url):\n    async with sesion(url) as s:\n        return await s.leer()\n",
    );
    let skel = must_body(&v, "baja");
    assert_eq!(
        skel,
        "Module([AsyncWith([withitem(Call(Name('_', Load()), [Name('_', Load())]), Name('_', Store()))], [Return(Await(Call(Attribute(Name('_', Load()), '_', Load()))))])])",
    );
    assert_eq!(
        blocks_of(&v, "baja"),
        vec![(
            2u32,
            "with".to_owned(),
            "Module([Return(Await(Call(Attribute(Name('_', Load()), '_', Load()))))])".to_owned(),
        )]
    );
}

#[test]
fn match_viaja_en_skeleton_sin_bloques() {
    let v = facts_of_src(
        "con_match.py",
        "def elige(x):\n    match x:\n        case 1:\n            return 'uno'\n        case _:\n            return 'otro'\n",
    );
    let skel = must_body(&v, "elige");
    assert_eq!(
        skel,
        "Module([Match(Name('_', Load()), [match_case(MatchValue(Constant('_')), body=[Return(Constant('_'))]), match_case(MatchAs(), body=[Return(Constant('_'))])])])",
    );
    // `_COMPUESTOS` has no `match`: the oracle never descends into cases.
    assert!(blocks_of(&v, "elige").is_empty(), "match yields no blocks");
}

#[test]
fn match_class_keyword_only_no_entra_en_panico() {
    // T-RUST-19L (M-636, mínimo del PO): `case Accepted(data=name)` tumbaba
    // la corrida (`Kind::MatchClass`: `n.children[1..1 + npos]` con `npos`
    // incluyendo o desplazado por los `kwd_patterns`).
    let src = "def f(r):\n    match r:\n        case Accepted(data=name):\n            return name\n";
    let facts = std::panic::catch_unwind(|| {
        mcview_extract::extract_for_path("m.py", src)
    });
    assert!(facts.is_ok(), "extraer un MatchClass no entra en pánico");
    let v = serde_json::to_value(&facts.unwrap().expect("m.py: no facts"))
        .expect("facts serialize to JSON");
    assert_eq!(
        must_body(&v, "f"),
        "Module([Match(Name('_', Load()), [match_case(MatchClass(Name('_', Load()), [], ['data'], [MatchAs(name='name')]), body=[Return(Name('_', Load()))])])])",
    );
}

#[test]
fn match_class_con_kwargs_separa_posicionales() {
    // T-RUST-19L: con patrones keyword el corte `patterns | kwd_patterns`
    // debe caer entre posicionales y keywords, como el oráculo.
    let src = "def elige(x):\n    match x:\n        case Punto(a, b=c):\n            return a\n";
    let facts = std::panic::catch_unwind(|| {
        mcview_extract::extract_for_path("kconfig_kw_min.py", src)
    });
    assert!(facts.is_ok(), "extraer un MatchClass con kwargs no entra en pánico");
    let v = serde_json::to_value(&facts.unwrap().expect("kconfig_kw_min.py: no facts"))
        .expect("facts serialize to JSON");
    assert_eq!(
        must_body(&v, "elige"),
        "Module([Match(Name('_', Load()), [match_case(MatchClass(Name('_', Load()), [MatchAs(name='a')], ['b'], [MatchAs(name='c')]), body=[Return(Name('_', Load()))])])])",
    );
}

#[test]
fn un_archivo_fallido_no_bloquea_al_resto() {
    // T-RUST-19L: el lote trae el archivo que tumbaba la corrida junto a
    // archivos sanos; la corrida termina y el resto sale intacto.
    let lote: &[(&str, &str)] = &[
        (
            "kconfig_min.py",
            "def elige(x):\n    match x:\n        case Ref(name):\n            return name\n",
        ),
        ("sano_a.py", "def uno():\n    return 1\n"),
        ("sano_b.py", "def dos():\n    return 2\n"),
    ];
    let mut salidas = 0usize;
    for (rel, src) in lote {
        let facts = std::panic::catch_unwind(|| {
            mcview_extract::extract_for_path(rel, src)
        });
        assert!(facts.is_ok(), "{rel} no interrumpe el lote");
        let facts = facts.unwrap();
        assert!(facts.is_some(), "{rel} sale del extractor");
        salidas += 1;
    }
    assert_eq!(salidas, lote.len(), "todo el lote sale, incluido el que fallaba");
}
