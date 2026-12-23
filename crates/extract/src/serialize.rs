//! Canonical `FileFacts` JSON shape shared by the bridge binary and
//! the index crate (T-RUST-10B): the on-disk facts cache stores this
//! exact text, so driver output stays byte-identical whether an entry
//! was written by `mcview-extract` or by `mcview-index`.

/// One file's facts in the contract's JSON shape, keys inserted in sorted
/// order so the output does not depend on the map's backing type.
pub fn facts_json(f: &mcview_facts::FileFacts) -> serde_json::Value {
    let mut o = serde_json::Map::new();
    o.insert(
        "alias".to_owned(),
        serde_json::Value::Object(
            f.alias
                .iter()
                .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
                .collect(),
        ),
    );
    o.insert(
        "ambient".to_owned(),
        serde_json::Value::Array(
            f.ambient
                .iter()
                .map(|s| serde_json::Value::String(s.clone()))
                .collect(),
        ),
    );
    o.insert(
        "blocks".to_owned(),        serde_json::Value::Array(
            f.blocks
                .iter()
                .map(|b| {
                    let mut e = serde_json::Map::new();
                    e.insert(
                        "label".to_owned(),
                        serde_json::Value::String(b.label.clone()),
                    );
                    e.insert("line".to_owned(), serde_json::json!(b.line));
                    e.insert("name".to_owned(), serde_json::Value::String(b.name.clone()));
                    e.insert(
                        "skeleton".to_owned(),
                        serde_json::Value::String(b.skeleton.clone()),
                    );
                    e.insert("start".to_owned(), serde_json::json!(b.start));
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "branches".to_owned(),
        serde_json::Value::Array(
            f.branches
                .iter()
                .map(|b| {
                    let mut e = serde_json::Map::new();
                    e.insert("line".to_owned(), serde_json::json!(b.line));
                    e.insert("mark".to_owned(), serde_json::Value::String(b.mark.clone()));
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "decorators".to_owned(),
        serde_json::Value::Array(
            f.decorators
                .iter()
                .map(|d| {
                    let mut e = serde_json::Map::new();
                    e.insert(
                        "decorators".to_owned(),
                        serde_json::Value::Array(
                            d.decorators
                                .iter()
                                .map(|s| serde_json::Value::String(s.clone()))
                                .collect(),
                        ),
                    );
                    e.insert("line".to_owned(), serde_json::json!(d.line));
                    e.insert("name".to_owned(), serde_json::Value::String(d.name.clone()));
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "imports".to_owned(),
        serde_json::Value::Object(
            f.imports
                .iter()
                .map(|(k, b)| {
                    let mut e = serde_json::Map::new();
                    e.insert(
                        "imported".to_owned(),
                        serde_json::Value::String(b.imported.clone()),
                    );
                    e.insert("spec".to_owned(), serde_json::Value::String(b.spec.clone()));
                    (k.clone(), serde_json::Value::Object(e))
                })
                .collect(),
        ),
    );
    o.insert(
        "is_module".to_owned(),
        serde_json::Value::Bool(f.is_module),
    );
    o.insert(
        "locales".to_owned(),
        serde_json::Value::Array(
            f.locales
                .iter()
                .map(|l| {
                    let mut e = serde_json::Map::new();
                    e.insert("line".to_owned(), serde_json::json!(l.line));
                    e.insert("name".to_owned(), serde_json::Value::String(l.name.clone()));
                    e.insert(
                        "names".to_owned(),
                        serde_json::Value::Array(
                            l.names
                                .iter()
                                .map(|s| serde_json::Value::String(s.clone()))
                                .collect(),
                        ),
                    );
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "reexports".to_owned(),
        serde_json::Value::Array(
            f.reexports
                .iter()
                .map(|r| {
                    let mut e = serde_json::Map::new();
                    e.insert(
                        "exported".to_owned(),
                        serde_json::Value::String(r.exported.clone()),
                    );
                    e.insert(
                        "imported".to_owned(),
                        serde_json::Value::String(r.imported.clone()),
                    );
                    e.insert("spec".to_owned(), serde_json::Value::String(r.spec.clone()));
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "ref_sites".to_owned(),
        serde_json::Value::Array(
            f.ref_sites
                .iter()
                .map(|r| {
                    let mut e = serde_json::Map::new();
                    e.insert("fuerza".to_owned(), serde_json::json!(r.fuerza));
                    e.insert("lexico".to_owned(), serde_json::json!(r.lexico));
                    e.insert("line".to_owned(), serde_json::json!(r.line));
                    e.insert("name".to_owned(), serde_json::Value::String(r.name.clone()));
                    e.insert("path".to_owned(), serde_json::Value::String(r.path.clone()));
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "skeletons".to_owned(),
        serde_json::Value::Array(
            f.skeletons
                .iter()
                .map(|s| {
                    let mut e = serde_json::Map::new();
                    e.insert("line".to_owned(), serde_json::json!(s.line));
                    e.insert("name".to_owned(), serde_json::Value::String(s.name.clone()));
                    e.insert(
                        "skeleton".to_owned(),
                        match &s.skeleton {
                            Some(x) => serde_json::Value::String(x.clone()),
                            None => serde_json::Value::Null,
                        },
                    );
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    o.insert(
        "symbols".to_owned(),
        serde_json::Value::Array(
            f.symbols
                .iter()
                .map(|s| {
                    let mut e = serde_json::Map::new();
                    e.insert("end".to_owned(), serde_json::json!(s.end));
                    e.insert("kind".to_owned(), serde_json::Value::String(s.kind.clone()));
                    e.insert("line".to_owned(), serde_json::json!(s.line));
                    e.insert(
                        "module".to_owned(),
                        serde_json::Value::String(s.module.clone()),
                    );
                    e.insert("name".to_owned(), serde_json::Value::String(s.name.clone()));
                    serde_json::Value::Object(e)
                })
                .collect(),
        ),
    );
    // T-RUST-19H: hechos de esperas TS. Solo se emiten con contenido (como
    // el serde `skip_serializing_if`): los archivos sin esperas, sin
    // Suspense y sin directiva producen bytes idénticos a los de antes y
    // los cachés viejos (sin estas claves) leen con los defectos.
    if !f.waits.is_empty() {
        o.insert(
            "waits".to_owned(),
            serde_json::Value::Array(
                f.waits
                    .iter()
                    .map(|w| {
                        let mut e = serde_json::Map::new();
                        e.insert("line".to_owned(), serde_json::json!(w.line));
                        e.insert(
                            "name".to_owned(),
                            serde_json::Value::String(w.name.clone()),
                        );
                        e.insert(
                            "steps".to_owned(),
                            serde_json::Value::Array(
                                w.steps
                                    .iter()
                                    .map(|s| {
                                        let mut p = serde_json::Map::new();
                                        p.insert(
                                            "callee".to_owned(),
                                            serde_json::Value::String(s.callee.clone()),
                                        );
                                        p.insert(
                                            "defines".to_owned(),
                                            serde_json::Value::Array(
                                                s.defines
                                                    .iter()
                                                    .map(|d| serde_json::Value::String(d.clone()))
                                                    .collect(),
                                            ),
                                        );
                                        p.insert("line".to_owned(), serde_json::json!(s.line));
                                        // T-RUST-19J: literales del operando del `await`
                                        // (los argumentos de la costura). Solo se emite
                                        // con contenido: sin literales los bytes son los
                                        // de antes y los cachés viejos leen con el defecto.
                                        if !s.literals.is_empty() {
                                            p.insert(
                                                "literals".to_owned(),
                                                serde_json::Value::Array(
                                                    s.literals
                                                        .iter()
                                                        .map(|d| serde_json::Value::String(d.clone()))
                                                        .collect(),
                                                ),
                                            );
                                        }
                                        p.insert(
                                            "parallel".to_owned(),
                                            serde_json::Value::Array(
                                                s.parallel
                                                    .iter()
                                                    .map(|d| serde_json::Value::String(d.clone()))
                                                    .collect(),
                                            ),
                                        );
                                        p.insert(
                                            "uses".to_owned(),
                                            serde_json::Value::Array(
                                                s.uses
                                                    .iter()
                                                    .map(|d| serde_json::Value::String(d.clone()))
                                                    .collect(),
                                            ),
                                        );
                                        serde_json::Value::Object(p)
                                    })
                                    .collect(),
                            ),
                        );
                        serde_json::Value::Object(e)
                    })
                    .collect(),
            ),
        );
    }
    if !f.suspense.is_empty() {
        o.insert(
            "suspense".to_owned(),
            serde_json::Value::Array(
                f.suspense
                    .iter()
                    .map(|b| {
                        let mut e = serde_json::Map::new();
                        e.insert(
                            "children".to_owned(),
                            serde_json::Value::Array(
                                b.children
                                    .iter()
                                    .map(|c| serde_json::Value::String(c.clone()))
                                    .collect(),
                            ),
                        );
                        e.insert("line".to_owned(), serde_json::json!(b.line));
                        serde_json::Value::Object(e)
                    })
                    .collect(),
            ),
        );
    }
    if !f.directive.is_empty() {
        o.insert(
            "directive".to_owned(),
            serde_json::Value::String(f.directive.clone()),
        );
    }
    // T-RUST-19AE retorno M-722: usos de macro de otro archivo. Solo se
    // emiten con contenido (como `waits`): sin ellos los bytes son los de
    // antes y los cachés viejos leen con el defecto. Sin esta clave el
    // caché tibio perdería la arista invocación→macro y el DEAD volvería.
    if !f.macro_uses.is_empty() {
        o.insert(
            "macro_uses".to_owned(),
            serde_json::Value::Array(
                f.macro_uses
                    .iter()
                    .map(|u| {
                        let mut e = serde_json::Map::new();
                        e.insert("line".to_owned(), serde_json::json!(u.line));
                        e.insert(
                            "name".to_owned(),
                            serde_json::Value::String(u.name.clone()),
                        );
                        serde_json::Value::Object(e)
                    })
                    .collect(),
            ),
        );
    }
    // T-RUST-19F: filas que el caché tibio perdía (caían a `[]` al
    // parsear la proyección) y que leen el puente de homónimos, el
    // grafo y las primitivas (`default_exports`/`named_exports`,
    // `strings`, `impl_methods`, `method_owners`, `cfg_conds`). Solo
    // se emiten con contenido (como `waits`): sin ellos los bytes son
    // los de antes y los cachés viejos leen con el defecto; cualquier
    // cambio aquí mueve `EXTRACTOR_CODE_HASH` y los viejos fallan.
    if !f.default_exports.is_empty() {
        o.insert(
            "default_exports".to_owned(),
            serde_json::Value::Array(
                f.default_exports
                    .iter()
                    .map(|s| serde_json::Value::String(s.clone()))
                    .collect(),
            ),
        );
    }
    if !f.named_exports.is_empty() {
        o.insert(
            "named_exports".to_owned(),
            serde_json::Value::Array(
                f.named_exports
                    .iter()
                    .map(|s| serde_json::Value::String(s.clone()))
                    .collect(),
            ),
        );
    }
    if !f.strings.is_empty() {
        o.insert(
            "strings".to_owned(),
            serde_json::Value::Array(
                f.strings
                    .iter()
                    .map(|s| {
                        let mut e = serde_json::Map::new();
                        e.insert("line".to_owned(), serde_json::json!(s.line));
                        e.insert("name".to_owned(), serde_json::Value::String(s.name.clone()));
                        e.insert(
                            "value".to_owned(),
                            serde_json::Value::String(s.value.clone()),
                        );
                        serde_json::Value::Object(e)
                    })
                    .collect(),
            ),
        );
    }
    if !f.impl_methods.is_empty() {
        o.insert(
            "impl_methods".to_owned(),
            serde_json::Value::Array(
                f.impl_methods
                    .iter()
                    .map(|m| {
                        let mut e = serde_json::Map::new();
                        e.insert("line".to_owned(), serde_json::json!(m.line));
                        e.insert("name".to_owned(), serde_json::Value::String(m.name.clone()));
                        e.insert(
                            "trait_name".to_owned(),
                            serde_json::Value::String(m.trait_name.clone()),
                        );
                        e.insert(
                            "trait_path".to_owned(),
                            serde_json::Value::String(m.trait_path.clone()),
                        );
                        serde_json::Value::Object(e)
                    })
                    .collect(),
            ),
        );
    }
    if !f.method_owners.is_empty() {
        o.insert(
            "method_owners".to_owned(),
            serde_json::Value::Array(
                f.method_owners
                    .iter()
                    .map(|m| {
                        let mut e = serde_json::Map::new();
                        e.insert("line".to_owned(), serde_json::json!(m.line));
                        e.insert("name".to_owned(), serde_json::Value::String(m.name.clone()));
                        e.insert(
                            "owner".to_owned(),
                            serde_json::Value::String(m.owner.clone()),
                        );
                        serde_json::Value::Object(e)
                    })
                    .collect(),
            ),
        );
    }
    if !f.cfg_conds.is_empty() {
        o.insert(
            "cfg_conds".to_owned(),
            serde_json::Value::Array(
                f.cfg_conds
                    .iter()
                    .map(|c| {
                        let mut e = serde_json::Map::new();
                        e.insert("line".to_owned(), serde_json::json!(c.line));
                        e.insert("name".to_owned(), serde_json::Value::String(c.name.clone()));
                        e.insert("cfg".to_owned(), serde_json::Value::String(c.cfg.clone()));
                        serde_json::Value::Object(e)
                    })
                    .collect(),
            ),
        );
    }
    // T-RUST-19EB: solo cuando hay datos, para que las filas sin la
    // clave sigan byte-idénticas (la caché lee esta misma forma).
    if !f.decl_fields.is_empty() {
        o.insert(
            "decl_fields".to_owned(),
            serde_json::Value::Array(
                f.decl_fields
                    .iter()
                    .map(|d| {
                        let mut e = serde_json::Map::new();
                        e.insert("owner".to_owned(), serde_json::Value::String(d.owner.clone()));
                        e.insert("module".to_owned(), serde_json::Value::String(d.module.clone()));
                        e.insert("variant".to_owned(), serde_json::Value::String(d.variant.clone()));
                        e.insert("field".to_owned(), serde_json::Value::String(d.field.clone()));
                        if let Some(i) = d.index {
                            e.insert("index".to_owned(), serde_json::json!(i));
                        }
                        e.insert("type_name".to_owned(), serde_json::Value::String(d.type_name.clone()));
                        e.insert("type_path".to_owned(), serde_json::Value::String(d.type_path.clone()));
                        serde_json::Value::Object(e)
                    })
                    .collect(),
            ),
        );
    }
    if !f.pattern_receivers.is_empty() {
        o.insert(
            "pattern_receivers".to_owned(),
            serde_json::Value::Array(
                f.pattern_receivers
                    .iter()
                    .map(|p| {
                        let mut e = serde_json::Map::new();
                        e.insert("line".to_owned(), serde_json::json!(p.line));
                        e.insert("method".to_owned(), serde_json::Value::String(p.method.clone()));
                        e.insert("receiver".to_owned(), serde_json::Value::String(p.receiver.clone()));
                        e.insert("owner".to_owned(), serde_json::Value::String(p.owner.clone()));
                        e.insert("owner_path".to_owned(), serde_json::Value::String(p.owner_path.clone()));
                        e.insert("variant".to_owned(), serde_json::Value::String(p.variant.clone()));
                        e.insert("field".to_owned(), serde_json::Value::String(p.field.clone()));
                        if let Some(i) = p.index {
                            e.insert("index".to_owned(), serde_json::json!(i));
                        }
                        serde_json::Value::Object(e)
                    })
                    .collect(),
            ),
        );
    }
    serde_json::Value::Object(o)
}
