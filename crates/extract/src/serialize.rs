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
    serde_json::Value::Object(o)
}
