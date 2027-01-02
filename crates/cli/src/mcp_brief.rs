//! Long MCP answers of `mcview_orient`, abbreviated without hiding
//! anything: short answers stay as they are; a long one keeps its nearest
//! evidence, says how much is left out and how to get it (`full: true`).
//! T-RUST-19GX: una respuesta de símbolo sin `full` enumera solo el
//! símbolo y resume su archivo en `file_summary` (ver `acortar_a_simbolo`).

use std::collections::{BTreeMap, BTreeSet};

use mcview_views::graph::Graph;
use mcview_views::orient::{repeats_symbol, NameMentions, SymbolSpan};
use mcview_views::sequence::{ReachByFile, ReachOutcome};
use serde::Deserialize;
use serde_json::{json, Map, Value};

/// Above this many characters an answer is abbreviated.
const ORIENT_LIMIT: usize = 8_000;
const IMPACT_LIMIT: usize = 12_000;
/// The file list of an impact answer is given whole up to this size.
const IMPACT_MAX: usize = 24_000;

fn pretty_len(v: &Value) -> usize {
    serde_json::to_string_pretty(v).map_or(0, |s| s.len())
}

fn compact_len(v: &Value) -> usize {
    serde_json::to_string(v).map_or(0, |s| s.len())
}

/// Shortens every list longer than `cap`, at any depth, leaving the number
/// of missing items next to it as `<key>_omitted`.
fn cap_lists(v: &mut Value, cap: usize) {
    match v {
        Value::Object(o) => {
            let mut omitted: Vec<(String, usize)> = Vec::new();
            for (k, x) in o.iter_mut() {
                if let Value::Array(a) = x {
                    if a.len() > cap {
                        omitted.push((format!("{k}_omitted"), a.len() - cap));
                        a.truncate(cap);
                    }
                }
                cap_lists(x, cap);
            }
            for (k, n) in omitted {
                let before = o.get(&k).and_then(Value::as_u64).unwrap_or(0);
                o.insert(k, Value::from(before + n as u64));
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| cap_lists(x, cap)),
        _ => {}
    }
}

// T-RUST-19GX: claves de un uso cuyo valor por defecto se omite al
// acortar un símbolo (`product` ausente = producto; ver el `caveat`).
fn recorta_uso(fila: &mut Value) {
    let Some(o) = fila.as_object_mut() else {
        return;
    };
    if o.get("product") == Some(&Value::Bool(true)) {
        o.remove("product");
    }
    if o.get("same_file") == Some(&Value::Bool(false)) {
        o.remove("same_file");
    }
    o.retain(|_, x| !x.is_null());
    // El texto de la línea va sin la sangría del archivo.
    if let Some(t) = o.get("text").and_then(Value::as_str) {
        let t = t.trim_start().to_owned();
        o.insert("text".to_owned(), Value::String(t));
    }
}

/// T-RUST-19GX: ¿`file`:`line` de esta fila es uno de los símbolos pedidos?
fn loc_pedida(fila: &Value, locs: &BTreeSet<String>) -> bool {
    let (Some(file), Some(line)) = (
        fila.get("file").and_then(Value::as_str),
        fila.get("line").and_then(Value::as_u64),
    ) else {
        return false;
    };
    locs.contains(&format!("{file}:{line}"))
}

/// T-RUST-19GX: el grupo homónimo incluye a un símbolo pedido (por su
/// sitio en `variants`; sin variantes, por nombre y archivo).
fn homonimo_incluye(
    h: &Value,
    locs: &BTreeSet<String>,
    nombres: &BTreeSet<String>,
    archivos: &BTreeSet<String>,
) -> bool {
    if let Some(variantes) = h.get("variants").and_then(Value::as_array) {
        return variantes.iter().any(|var| {
            var.get("symbols")
                .and_then(Value::as_array)
                .is_some_and(|sims| sims.iter().any(|s| loc_pedida(s, locs)))
        });
    }
    let nombre_ok = h
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|n| nombres.contains(n));
    let archivo_ok = h
        .get("files")
        .and_then(Value::as_array)
        .is_some_and(|fs| fs.iter().any(|f| f.as_str().is_some_and(|f| archivos.contains(f))));
    nombre_ok && archivo_ok
}

/// T-RUST-19GX: la respuesta de un símbolo sin `full` deja solo el
/// símbolo (y lo pedido aparte). El resto del archivo se resume en
/// `file_summary`; los repetidos quedan solo si incluyen al símbolo.
/// Sin `symbol_targets` no toca nada (archivo, módulo, carpeta, costura).
fn acortar_a_simbolo(v: &mut Value) {
    let Some(objetivos) = v
        .get("symbol_targets")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())
        .cloned()
    else {
        return;
    };
    let mut locs: BTreeSet<String> = BTreeSet::new();
    let mut nombres: BTreeSet<String> = BTreeSet::new();
    let mut archivos: BTreeSet<String> = BTreeSet::new();
    for st in &objetivos {
        if let Some(s) = st.get("symbol").and_then(Value::as_str) {
            nombres.insert(s.to_owned());
            // Nombre pelado tras el último `::`, por si el grupo trae el corto.
            if let Some(corto) = s.rsplit("::").next() {
                nombres.insert(corto.to_owned());
            }
        }
        if let Some(f) = st.get("file").and_then(Value::as_str) {
            archivos.insert(f.to_owned());
            if let Some(l) = st.get("line").and_then(Value::as_u64) {
                if l > 0 {
                    locs.insert(format!("{f}:{l}"));
                }
            }
        }
    }
    // Resumen del archivo antes de quitar sus secciones.
    let resumen = json!({
        "symbols": v.get("symbols").cloned().unwrap_or_else(|| json!(0)),
        "incoming_total": v.get("incoming_total").cloned().unwrap_or_else(|| json!(0)),
        "outgoing_total": v.get("outgoing_total").cloned().unwrap_or_else(|| json!(0)),
        "hint": "File detail omitted: repeat with `full: true` or ask for the file."
    });
    // Repetidos: solo los que incluyen a un símbolo pedido. Los
    // homónimos quedan además reducidos a `name` y `files`.
    if let Some(arr) = v.get_mut("homonyms").and_then(Value::as_array_mut) {
        arr.retain(|h| homonimo_incluye(h, &locs, &nombres, &archivos));
        for h in arr.iter_mut() {
            let mut reducido: Map<String, Value> = Map::new();
            for k in ["name", "files"] {
                if let Some(x) = h.get(k).cloned() {
                    reducido.insert(k.to_owned(), x);
                }
            }
            *h = Value::Object(reducido);
        }
    }
    if let Some(arr) = v.get_mut("duplicates").and_then(Value::as_array_mut) {
        let asked: Vec<SymbolSpan> = objetivos
            .iter()
            .filter_map(|st| SymbolSpan::deserialize(st).ok())
            .collect();
        arr.retain(|d| {
            let donde = d.get("where").and_then(Value::as_array);
            if let Some(donde) = donde.filter(|a| !a.is_empty()) {
                return repeats_symbol(donde.iter().filter_map(Value::as_str), &asked);
            }
            d.get("what")
                .and_then(Value::as_str)
                .and_then(|w| w.split('/').next())
                .is_some_and(|w| nombres.contains(w))
        });
    }
    if let Some(arr) = v.get_mut("cross_type").and_then(Value::as_array_mut) {
        arr.retain(|c| loc_pedida(&c["a"], &locs) || loc_pedida(&c["b"], &locs));
    }
    // Usos: fuera los valores por defecto y los nulos, `text` sin sangría.
    for st in v
        .get_mut("symbol_targets")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        for lista in ["uses", "ambiguous_uses", "linked", "import_only"] {
            if let Some(filas) = st.get_mut(lista).and_then(Value::as_array_mut) {
                filas.iter_mut().for_each(recorta_uso);
            }
        }
    }
    // Quedan el objetivo, lo pedido aparte y los avisos de resolución.
    let Some(obj) = v.as_object_mut() else {
        return;
    };
    let mut nuevo: Map<String, Value> = Map::new();
    for k in [
        "target",
        "kind",
        "files",
        "firm_users",
        "firm_users_production",
        "symbol_targets",
        "homonyms",
        "duplicates",
        "cross_type",
        "excluded",
        "candidates",
        "coincidencias",
        "flow",
        "twins_caveat",
        "abbreviated",
    ] {
        // `homonyms`/`cross_type` se omitían vacíos en la ficha entera.
        let vacio = (k == "homonyms" || k == "cross_type")
            && obj
                .get(k)
                .and_then(Value::as_array)
                .is_some_and(|a| a.is_empty());
        if !vacio {
            if let Some(x) = obj.remove(k) {
                nuevo.insert(k.to_owned(), x);
            }
        }
    }
    nuevo.insert("file_summary".to_owned(), resumen);
    // Una sola frase sobre lo omitido; masa y cohesión ya no van.
    nuevo.insert(
        "caveat".to_owned(),
        Value::from(
            "Omitting the file's own brief: an absent `product` means product, an absent `same_file` means another file.",
        ),
    );
    *obj = nuevo;
}

/// `mcview_orient`: same-name lists go first, they are the least specific
/// to the target; then every list, a little shorter each time.
/// T-RUST-19GX: con símbolo, primero se acorta al símbolo y DESPUÉS
/// corre el recorte por tamaño (así se omiten menos usos que hoy).
pub(crate) fn orient(v: &mut Value) {
    // The note counts what is shown: it is written again at the end, and the
    // one of the whole answer must not weigh in the measure.
    for st in v.get_mut("symbol_targets").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(m) = st.get_mut("name_mentions").and_then(Value::as_object_mut) {
            m.remove("note");
        }
    }
    acortar_a_simbolo(v);
    if pretty_len(v) > ORIENT_LIMIT {
        if let Some(h) = v.get_mut("homonyms") {
            cap_lists(h, 5);
        }
        for cap in [40, 20, 10, 5, 3] {
            if pretty_len(v) <= ORIENT_LIMIT {
                break;
            }
            cap_lists(v, cap);
        }
        v["abbreviated"] = Value::from(
            "Long answer: each `*_omitted` counts the items left out of the list it names. Repeat the call with `full: true` to get them all.",
        );
    }
    // T-RUST-19GJ: la nota se calcula después de recortar, con lo que
    // queda visible en `uses`/`ambiguous_uses` (lo mostrado más lo
    // contado en `*_omitted`).
    add_name_mentions_notes(v);
}

/// T-RUST-19GJ: `name_mentions.note` en cada `symbol_targets` que trae
/// menciones — la misma frase de la terminal
/// (`cmd_orient::name_mentions_note`), con los totales y lo mostrado
/// tal como quedan en esta respuesta. Toda respuesta de `orient` la trae
/// completa; si después se recorta, se llama otra vez y la reemplaza.
pub(crate) fn add_name_mentions_notes(v: &mut Value) {
    let Some(targets) = v.get_mut("symbol_targets").and_then(Value::as_array_mut) else {
        return;
    };
    for st in targets {
        let Some(o) = st.as_object_mut() else {
            continue;
        };
        let Some(m) = o.get("name_mentions") else {
            continue;
        };
        let cuenta = |lista: &str, omitidos: &str| -> (usize, usize) {
            let mostrados = o
                .get(lista)
                .and_then(Value::as_array)
                .map_or(0, |a| a.len());
            let fuera = o.get(omitidos).and_then(Value::as_u64).unwrap_or(0) as usize;
            (mostrados + fuera, mostrados)
        };
        let (firm_total, firm_shown) = cuenta("uses", "uses_omitted");
        let (amb_total, amb_shown) =
            cuenta("ambiguous_uses", "ambiguous_uses_omitted");
        let (import_only, _) = cuenta("import_only", "import_only_omitted");
        let numero = |clave: &str| {
            m.get(clave).and_then(Value::as_u64).unwrap_or(0) as usize
        };
        let mentions = NameMentions {
            name: m
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            product_total: numero("product_total"),
            test_total: numero("test_total"),
            other_symbol_total: numero("other_symbol_total"),
            // La frase no usa la lista de archivos: solo totales.
            files: Vec::new(),
            unread_files: numero("unread_files"),
        };
        if mentions.name.is_empty() {
            continue;
        }
        let nota = crate::cmd_orient::name_mentions_note(
            &mentions,
            firm_total,
            firm_shown,
            amb_total,
            amb_shown,
            "repeat with `full: true`",
            import_only,
        );
        if let Some(mm) = o.get_mut("name_mentions").and_then(Value::as_object_mut) {
            mm.insert("note".to_owned(), Value::String(nota));
        }
    }
}

/// `mcview_process` with `all` and `full`: every reached symbol under its
/// file, the files with no code apart. The weighted list is left out: it repeats
/// symbols that are already here, and the call without `full` gives it.
pub(crate) fn reach(v: &mut Value, graph: &Graph, outcome: &ReachOutcome) {
    let (Value::Object(m), ReachOutcome::Reached(r)) = (v, outcome) else {
        return;
    };
    for k in ["symbols", "floor", "not_listed"] {
        m.remove(k);
    }
    let by_file = ReachByFile::new(graph, r);
    for (key, part) in [
        ("files", &by_file.code),
        ("files_to_check", &by_file.to_check),
        ("files_only_types", &by_file.only_types),
    ] {
        if key == "files" || !part.is_empty() {
            m.insert(key.to_owned(), json!(part));
        }
    }
    let mut note = "Every reached symbol, as `line:name` under its file. `files`: code reached by calls. `files_to_check`: only a type leads there; a call may still. `files_only_types`: mcview found no function or class in the file. A final `~` marks a symbol only a type leads to.".to_owned();
    if r.weak_only.is_some() {
        note.push_str(" All of it stands on firm links; `weak_only` counts what doubtful ones would add, NOT listed here.");
    }
    m.insert("list".to_owned(), Value::from(note));
}

/// That answer as text: one line per file instead of one per symbol.
pub(crate) fn reach_text(payload: &Value) -> Option<String> {
    let shown = crate::cmd_common::json_for_display(payload.clone());
    let m = shown.as_object()?;
    if !(m.contains_key("list") && m.contains_key("files")) {
        return None;
    }
    let text = |v: &Value| serde_json::to_string(v).unwrap_or_default();
    let entries: Vec<String> = m
        .iter()
        .map(|(k, v)| match v.as_object() {
            Some(files) if k.starts_with("files") && !files.is_empty() => {
                let rows: Vec<String> = files
                    .iter()
                    .map(|(f, s)| format!("{}:{}", text(&Value::from(f.as_str())), text(s)))
                    .collect();
                format!("\"{k}\": {{\n{}\n}}", rows.join(",\n"))
            }
            _ => format!("\"{k}\": {}", text(v)),
        })
        .collect();
    Some(format!("{{\n{}\n}}", entries.join(",\n")))
}

/// A folder: its own files, its subfolders and how many files are below.
#[derive(Default)]
struct Folder {
    files: Vec<String>,
    folders: BTreeMap<String, Folder>,
    total: usize,
    open: bool,
}

impl Folder {
    fn new(paths: &[String]) -> Self {
        let mut root = Self::default();
        for p in paths {
            root.add(p);
        }
        root.join_single();
        root
    }

    fn add(&mut self, path: &str) {
        self.total += 1;
        match path.split_once('/') {
            Some((dir, rest)) => self
                .folders
                .entry(format!("{dir}/"))
                .or_default()
                .add(rest),
            None => self.files.push(path.to_owned()),
        }
    }

    /// `a/` that only holds `b/` is one entry, `a/b/`.
    fn join_single(&mut self) {
        self.folders = std::mem::take(&mut self.folders)
            .into_iter()
            .map(|(mut name, mut f)| {
                while f.files.is_empty() && f.folders.len() == 1 {
                    if let Some((n, inner)) = f.folders.pop_first() {
                        name.push_str(&n);
                        f = inner;
                    }
                }
                f.join_single();
                (name, f)
            })
            .collect();
    }

    /// Characters that listing the direct content of this folder adds.
    fn cost(&self) -> usize {
        let files: usize = self.files.iter().map(|f| f.len() + 3).sum();
        let folders: usize = self.folders.keys().map(|d| d.len() + 9).sum();
        files + folders + 8
    }

    fn cost_all(&self) -> usize {
        self.cost() + self.folders.values().map(Self::cost_all).sum::<usize>()
    }

    /// Opens folders level by level, the cheapest first, while they fit; the
    /// ones left closed are shown as their number of files.
    fn open(&mut self, mut room: usize) {
        let mut level = vec![self];
        while !level.is_empty() {
            level.sort_by_key(|f| f.cost());
            let mut next = Vec::new();
            for f in level {
                let cost = f.cost();
                if cost <= room {
                    room -= cost;
                    f.open = true;
                    next.extend(f.folders.values_mut());
                }
            }
            level = next;
        }
    }

    fn json(&self) -> Value {
        if !self.open {
            return Value::from(self.total);
        }
        let files = Value::from(self.files.clone());
        if self.folders.is_empty() {
            return files;
        }
        let mut o: Map<String, Value> = self
            .folders
            .iter()
            .map(|(d, f)| (d.clone(), f.json()))
            .collect();
        if !self.files.is_empty() {
            o.insert("./".to_owned(), files);
        }
        Value::Object(o)
    }
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_owned))
        .collect()
}

/// The `type_only` block of every symbol that has one.
fn type_only(v: &mut Value) -> impl Iterator<Item = &mut Map<String, Value>> {
    v.get_mut("impact")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(|s| s.get_mut("type_only")?.as_object_mut())
}

/// `mcview_orient` with `impact: true`. The rows arrive nearest first: the
/// ones that fit keep their evidence, every other file goes by folder.
pub(crate) fn impact(v: &mut Value) {
    // Files reached only through a type: their names; the path of each
    // one comes with `full: true`.
    for t in type_only(v) {
        t.remove("product");
        t.retain(|_, x| *x != 0 && x.as_array().is_none_or(|a| !a.is_empty()));
    }
    if compact_len(v) <= IMPACT_LIMIT {
        return;
    }
    for t in type_only(v) {
        for (list, tree) in [("product_files", "product_tree"), ("other_files", "other_tree")] {
            if let Some(l) = t.remove(list) {
                let mut files = Folder::new(&strings(Some(&l)));
                files.open(IMPACT_LIMIT / 8);
                t.insert(tree.to_owned(), files.json());
            }
        }
    }
    let total = compact_len(v);
    let Some(symbols) = v.get_mut("impact").and_then(Value::as_array_mut) else {
        return;
    };
    let share = symbols.len().max(1);
    let listed: usize = symbols
        .iter()
        .flat_map(|s| ["product", "product_files", "other_files"].map(|k| &s[k]))
        .map(compact_len)
        .sum();
    // What no abbreviation touches: caveat, scope, ambiguous uses…
    let limit = IMPACT_LIMIT.saturating_sub(total.saturating_sub(listed)) / share;
    for s in symbols {
        let Some(o) = s.as_object_mut() else { continue };
        let mut files = Folder::new(&strings(o.get("product_files")));
        let mut other = Folder::new(&strings(o.get("other_files")));
        // The list is what was asked for: it goes whole when it can.
        let whole = files.cost_all();
        let room = if whole <= IMPACT_MAX / share { whole } else { limit / 2 };
        files.open(room);
        other.open(limit / 8);
        // Evidence gets what the names leave free, and never less than a
        // sixth: without it the list cannot be checked.
        let room = limit.saturating_sub(room + limit / 8).max(limit / 6);
        let mut used = 0;
        let mut omitted = 0;
        if let Some(rows) = o.get_mut("product").and_then(Value::as_array_mut) {
            let keep = rows
                .iter()
                .take_while(|r| {
                    used += compact_len(r) + 10;
                    used <= room
                })
                .count();
            omitted = rows.len() - keep;
            rows.truncate(keep);
        }
        o.remove("product_files");
        o.remove("other_files");
        o.insert("product_omitted".to_owned(), Value::from(omitted));
        o.insert("product_tree".to_owned(), files.json());
        o.insert("other_tree".to_owned(), other.json());
    }
    v["abbreviated"] = Value::from(
        "Long answer: `product` has the nearest files with their evidence and `product_tree` has all of them by folder; a number instead of names is how many files that folder has. For every row and name, repeat the call with `full: true`, or run `mcview --orient TARGET --impact --json`.",
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn files_in(v: &Value, prefix: &str, out: &mut Vec<String>) -> usize {
        match v {
            Value::Array(a) => {
                out.extend(a.iter().filter_map(Value::as_str).map(|f| format!("{prefix}{f}")));
                a.len()
            }
            Value::Object(o) => o
                .iter()
                .map(|(k, x)| {
                    let below = if k == "./" { prefix.to_owned() } else { format!("{prefix}{k}") };
                    files_in(x, &below, out)
                })
                .sum(),
            n => n.as_u64().map_or(0, |n| n as usize),
        }
    }

    fn impact_of(n: usize) -> (Value, Vec<String>) {
        let files: Vec<String> = (0..n)
            .map(|i| format!("packages/part{}/src/widgets/widget_{i}.ts", i % 90))
            .collect();
        let rows: Vec<Value> = files
            .iter()
            .map(|f| json!({"file": f, "line": 3, "uses_text": "render(value)", "distance": 1}))
            .collect();
        let v = json!({"caveat": "c", "impact": [{
            "symbol": "draw", "product_total": n, "product": rows,
            "product_files": files, "other_total": 0, "other_files": []
        }]});
        (v, files)
    }

    #[test]
    fn a_short_answer_is_untouched() {
        let (mut v, _) = impact_of(5);
        let before = v.clone();
        impact(&mut v);
        assert_eq!(v, before);
        let mut o = json!({"target": "a.ts", "homonyms": [{"name": "x", "files": ["b.ts"]}]});
        let before = o.clone();
        orient(&mut o);
        assert_eq!(o, before);
    }

    #[test]
    fn a_medium_impact_names_every_file() {
        let (mut v, mut files) = impact_of(300);
        impact(&mut v);
        let s = &v["impact"][0];
        let mut named = Vec::new();
        assert_eq!(files_in(&s["product_tree"], "", &mut named), 300);
        named.sort();
        files.sort();
        assert_eq!(named, files);
    }

    #[test]
    fn a_huge_impact_is_bounded_and_its_counts_add_up() {
        let (mut v, files) = impact_of(5000);
        impact(&mut v);
        assert!(compact_len(&v) < 32_000, "{}", compact_len(&v));
        let s = &v["impact"][0];
        let shown = s["product"].as_array().unwrap().len();
        assert!(shown > 0);
        assert_eq!(shown as u64 + s["product_omitted"].as_u64().unwrap(), 5000);
        let mut named = Vec::new();
        assert_eq!(files_in(&s["product_tree"], "", &mut named), 5000);
        assert!(named.iter().all(|f| files.contains(f)));
        assert!(v["abbreviated"].as_str().unwrap().contains("full: true"));
    }

    #[test]
    fn a_long_orientation_caps_reached_via_like_other_uses() {
        // T-RUST-19GY: `reached_via` y sus `uses` se recortan con el
        // mismo tope genérico y dejan su `*_omitted` cuadrando.
        let usos: Vec<Value> = (0..300)
            .map(|i| {
                json!({"symbol": format!("lanza_{i}"), "file": "app.py", "line": i,
                       "product": true, "same_file": false,
                       "text": "x".repeat(60)})
            })
            .collect();
        let mut v = json!({"target": "hijo.py::run", "symbol_targets": [{
            "symbol": "run", "file": "hijo.py", "line": 4,
            "reached_via": [{"symbol": "run", "owner": "Base", "file": "base.py",
                             "line": 2, "uses": usos, "total": 300}]
        }]});
        orient(&mut v);
        assert!(pretty_len(&v) <= ORIENT_LIMIT, "{}", pretty_len(&v));
        let entrada = &v["symbol_targets"][0]["reached_via"][0];
        let mostrados = entrada["uses"].as_array().unwrap().len() as u64;
        assert_eq!(mostrados + entrada["uses_omitted"].as_u64().unwrap(), 300);
        assert_eq!(entrada["total"], 300);
    }

    #[test]
    fn a_long_orientation_counts_what_it_leaves_out() {
        let files: Vec<String> = (0..900).map(|i| format!("src/story_{i}.tsx")).collect();
        let mut v = json!({"target": "a.tsx", "homonyms": [{"name": "Usage", "files": files}]});
        orient(&mut v);
        assert!(pretty_len(&v) <= ORIENT_LIMIT);
        let h = &v["homonyms"][0];
        let shown = h["files"].as_array().unwrap().len() as u64;
        assert_eq!(shown + h["files_omitted"].as_u64().unwrap(), 900);
    }
}
