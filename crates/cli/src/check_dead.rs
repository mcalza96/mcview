//! `--check-dead` (T-RUST-14A): port of the `check_dead.py` skill helper.
//!
//! One pass over the tree classifies every match of every candidate
//! (`code` / `string` / `comentario` / `definition` / `declaracion` /
//! `doc`), so the verdict rests on what each match IS, not on how many a
//! grep found. Text and `--json` outputs reproduce the Python script
//! literal for literal, quirks included (the text mode's evidence branch
//! checks for `VIVO`/`REVISAR` prefixes its English verdicts never carry,
//! so it never prints evidence — kept for parity).

use std::collections::{BTreeMap, HashMap};
use std::io::Read as _;
use std::path::{Path, PathBuf};

const EXT: &[&str] = &[
    ".py", ".pyi", ".md", ".yml", ".yaml", ".json", ".toml", ".sql", ".sh",
    ".ts", ".tsx", ".js", ".env", ".cfg", ".ini", ".txt",
];
const IGNORED: &[&str] = &[
    "__pycache__", ".venv", "venv", "node_modules", ".git", ".mcview",
    ".codegraph", "build", "dist", ".mypy_cache", ".pytest_cache",
    // JS/TS build output holds the compiled code: every symbol appears
    // there and the verdict would be ALIVE for everything.
    ".next", ".turbo", ".vercel", "out", "coverage", ".svelte-kit",
];
const CODE_EXT: &[&str] = &[".py", ".pyi", ".ts", ".tsx", ".js", ".sql", ".sh"];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn splitext(filename: &str) -> &str {
    match filename.rfind('.') {
        Some(0) | None => "",
        Some(i) => &filename[i..],
    }
}

/// What this match IS — the distinction decides the verdict.
fn clasificar(line: &str, col: usize, name: &str, ext: &str) -> &'static str {
    if !CODE_EXT.contains(&ext) {
        return "doc";
    }
    let before = &line[..col];
    // `\s+name\s*:\s*\S` at line start: a homonymous class-level declaration.
    {
        let mut rest = line;
        let mut ws = 0;
        while let Some(c) = rest.chars().next() {
            if c.is_whitespace() {
                ws += 1;
                rest = &rest[c.len_utf8()..];
            } else {
                break;
            }
        }
        if ws > 0 {
            if let Some(after) = rest.strip_prefix(name) {
                let after = after.trim_start();
                if let Some(after) = after.strip_prefix(':') {
                    if after
                        .trim_start()
                        .chars()
                        .next()
                        .is_some_and(|c| !c.is_whitespace())
                    {
                        return "declaracion";
                    }
                }
            }
        }
    }
    let trimmed = line.trim_start();
    if trimmed.starts_with('#')
        || trimmed.starts_with("//")
        || trimmed.starts_with('*')
        || before.split('"').next().unwrap_or("").split('\'').next().unwrap_or("").contains('#')
    {
        return "comentario";
    }
    // `\s*(async\s+)?(def|class)\s+name\b`
    {
        let mut candidates = vec![trimmed];
        if let Some(after) = trimmed.strip_prefix("async") {
            if after.chars().next().is_some_and(|c| c.is_whitespace()) {
                candidates.push(after.trim_start());
            }
        }
        for cand in candidates {
            for kw in ["def ", "class "] {
                if let Some(after) = cand.strip_prefix(kw) {
                    let after = after.trim_start();
                    if let Some(tail) = after.strip_prefix(name) {
                        if tail.chars().next().is_none_or(|c| !is_word(c)) {
                            return "definition";
                        }
                    }
                }
            }
            // keyword followed by a tab/other whitespace run, not just ' '.
            for kw in ["def", "class"] {
                if let Some(after) = cand.strip_prefix(kw) {
                    if after.chars().next().is_some_and(|c| c.is_whitespace()) {
                        let after = after.trim_start();
                        if let Some(tail) = after.strip_prefix(name) {
                            if tail.chars().next().is_none_or(|c| !is_word(c)) {
                                return "definition";
                            }
                        }
                    }
                }
            }
        }
    }
    let dq = before.matches('"').count() - before.matches("\\\"").count();
    let sq = before.matches('\'').count() - before.matches("\\'").count();
    if dq % 2 != 0 || sq % 2 != 0 {
        return "string";
    }
    "code"
}

/// All `(byte_col, name)` matches in a line, left to right, non-overlapping.
fn find_matches(
    line: &str,
    names: &[String],
    wanted: Option<&std::collections::HashSet<String>>,
) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    if let Some(wanted) = wanted {
        // Every name is a bare word: matches are exactly the maximal word
        // runs that equal a name (the `\b(...)\b` of the Python pattern).
        let mut start: Option<usize> = None;
        for (i, c) in line.char_indices() {
            if is_word(c) {
                if start.is_none() {
                    start = Some(i);
                }
            } else if let Some(s) = start.take() {
                let word = &line[s..i];
                if wanted.contains(word) {
                    out.push((s, word.to_owned()));
                }
            }
        }
        if let Some(s) = start {
            let word = &line[s..];
            if wanted.contains(word) {
                out.push((s, word.to_owned()));
            }
        }
        return out;
    }
    let boundary = |i: usize, backward: bool| -> bool {
        let c = if backward {
            line[..i].chars().next_back()
        } else {
            line[i..].chars().next()
        };
        c.is_none_or(|c| !is_word(c))
    };
    let mut i = 0;
    while i < line.len() {
        if boundary(i, true) {
            let mut hit: Option<&String> = None;
            for name in names {
                if line[i..].starts_with(name.as_str()) && boundary(i + name.len(), false) {
                    hit = Some(name);
                    break;
                }
            }
            if let Some(name) = hit {
                out.push((i, name.clone()));
                i += name.len();
                continue;
            }
        }
        i += line[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    out
}

type Findings = BTreeMap<String, BTreeMap<&'static str, Vec<String>>>;

#[allow(clippy::too_many_arguments)]
fn scan_dir(
    dir: &Path,
    names: &[String],
    wanted: Option<&std::collections::HashSet<String>>,
    findings: &mut Findings,
    dinamicos: &mut Vec<String>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            dirs.push(p);
        } else {
            files.push(p);
        }
    }
    for path in &files {
        let Some(fname) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        let ext = splitext(&fname);
        if !EXT.contains(&ext) {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let display = path.to_string_lossy().into_owned();
        for (idx, line) in text.split('\n').enumerate() {
            let matches = find_matches(line, names, wanted);
            if matches.is_empty() {
                continue;
            }
            let lineno = idx + 1;
            if line.contains("importlib")
                || line.contains("__import__")
                || line.contains("getattr(")
            {
                dinamicos.push(format!("{display}:{lineno}"));
            }
            for (col, name) in matches {
                let cat = clasificar(line, col, &name, ext);
                findings
                    .entry(name)
                    .or_default()
                    .entry(cat)
                    .or_default()
                    .push(format!("{display}:{lineno}"));
            }
        }
    }
    for sub in &dirs {
        let name = sub
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if IGNORED.contains(&name.as_str()) {
            continue;
        }
        scan_dir(sub, names, wanted, findings, dinamicos);
    }
}

struct Row {
    name: String,
    loc: String,
    codigo_externo: usize,
    string: usize,
    doc: usize,
    homonimo: usize,
    comentario: usize,
    verdict: &'static str,
    evidencia: Vec<String>,
    nacio_en: Option<String>,
}

fn git_birth(name: &str) -> String {
    match std::process::Command::new("git")
        .args(["log", "--oneline", "-1", "--reverse", "-S", name])
        .output()
    {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            let trimmed = text.trim();
            trimmed
                .split('\n')
                .next()
                .unwrap_or("")
                .chars()
                .take(60)
                .collect()
        }
        Err(_) => String::new(),
    }
}

pub fn run(
    root: String,
    symbols: Option<String>,
    json_stdin: bool,
    git: bool,
    json: bool,
) -> i32 {
    // target: insertion-ordered name -> loc (a plain dict in Python).
    let mut target: Vec<(String, String)> = Vec::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut put = |name: String, loc: String, target: &mut Vec<(String, String)>| {
        if let Some(&i) = positions.get(&name) {
            target[i].1 = loc;
        } else {
            positions.insert(name.clone(), target.len());
            target.push((name, loc));
        }
    };
    if json_stdin {
        let mut input = String::new();
        if std::io::stdin().read_to_string(&mut input).is_err() {
            eprintln!("no se pudo leer stdin");
            return 1;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&input) else {
            eprintln!("stdin no es JSON válido");
            return 1;
        };
        let Some(rows) = value.as_array() else {
            eprintln!("stdin no es JSON válido");
            return 1;
        };
        for d in rows {
            let Some(obj) = d.as_object() else { continue };
            let name = obj
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let loc = obj
                .get("loc")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            put(name, loc, &mut target);
        }
    } else if let Some(list) = &symbols {
        for s in list.split(',') {
            let s = s.trim();
            if !s.is_empty() {
                put(s.to_owned(), String::new(), &mut target);
            }
        }
    } else {
        eprintln!("faltan --symbols o --json-stdin");
        return 1;
    }
    if target.is_empty() {
        eprintln!("nothing to verify");
        return 1;
    }

    let names: Vec<String> = target.iter().map(|(n, _)| n.clone()).collect();
    let wanted: Option<std::collections::HashSet<String>> = if names
        .iter()
        .all(|n| !n.is_empty() && n.chars().all(is_word))
    {
        Some(names.iter().cloned().collect())
    } else {
        None
    };
    let mut findings: Findings = BTreeMap::new();
    let mut dinamicos: Vec<String> = Vec::new();
    scan_dir(
        Path::new(&root),
        &names,
        wanted.as_ref(),
        &mut findings,
        &mut dinamicos,
    );

    let mut rows: Vec<Row> = Vec::new();
    for (name, loc) in &target {
        let empty = BTreeMap::new();
        let h = findings.get(name).unwrap_or(&empty);
        let get = |cat: &str| -> Vec<String> {
            h.get(cat).cloned().unwrap_or_default()
        };
        let propio: Option<String> = if loc.is_empty() {
            None
        } else {
            let head = loc.split(':').next().unwrap_or("");
            if head.is_empty() {
                None
            } else {
                Some(head.to_owned())
            }
        };
        let code_elsewhere: Vec<String> = get("code")
            .into_iter()
            .filter(|x| match &propio {
                None => true,
                Some(p) => !x.contains(p.as_str()),
            })
            .collect();
        let string_hits = get("string");
        let doc_hits = get("doc");
        let decl_hits = get("declaracion");
        let verdict: &'static str = if !code_elsewhere.is_empty() {
            "ALIVE — real reference"
        } else if !string_hits.is_empty() {
            "REVIEW — only in strings"
        } else if !doc_hits.is_empty() || !decl_hits.is_empty() {
            "no references (mentions in docs/homonyms)"
        } else {
            "no references"
        };
        let mut evidencia: Vec<String> = Vec::new();
        for src in [&code_elsewhere, &string_hits, &doc_hits, &decl_hits] {
            if !src.is_empty() {
                evidencia = src.iter().take(3).cloned().collect();
                break;
            }
        }
        rows.push(Row {
            name: name.clone(),
            loc: loc.clone(),
            codigo_externo: code_elsewhere.len(),
            string: string_hits.len(),
            doc: doc_hits.len(),
            homonimo: decl_hits.len(),
            comentario: get("comentario").len(),
            verdict,
            evidencia,
            nacio_en: if git { Some(git_birth(name)) } else { None },
        });
    }

    let order = |v: &str| match v {
        "ALIVE — real reference" => 0,
        "REVIEW — only in strings" => 1,
        "no references (mentions in docs/homonyms)" => 2,
        _ => 3,
    };
    rows.sort_by(|a, b| (order(a.verdict), &a.name).cmp(&(order(b.verdict), &b.name)));

    if json {
        let mut out_rows = Vec::new();
        for r in &rows {
            let mut m = serde_json::Map::new();
            m.insert("name".into(), serde_json::json!(r.name));
            m.insert("loc".into(), serde_json::json!(r.loc));
            m.insert("codigo_externo".into(), serde_json::json!(r.codigo_externo));
            m.insert("string".into(), serde_json::json!(r.string));
            m.insert("doc".into(), serde_json::json!(r.doc));
            m.insert("homonimo".into(), serde_json::json!(r.homonimo));
            m.insert("comentario".into(), serde_json::json!(r.comentario));
            m.insert("verdict".into(), serde_json::json!(r.verdict));
            m.insert("evidencia".into(), serde_json::json!(r.evidencia));
            if let Some(n) = &r.nacio_en {
                m.insert("nacio_en".into(), serde_json::json!(n));
            }
            out_rows.push(serde_json::Value::Object(m));
        }
        let mut top = serde_json::Map::new();
        top.insert("symbols".into(), serde_json::Value::Array(out_rows));
        top.insert(
            "importacion_dinamica".into(),
            serde_json::json!(dinamicos),
        );
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::Value::Object(top)).unwrap()
        );
        return 0;
    }

    println!("\n  {} candidates verified in ONE pass\n", rows.len());
    println!(
        "  {:32} {:>4} {:>4} {:>4} {:>4}  verdict",
        "symbol", "code", "str", "doc", "hom"
    );
    println!("  {}", "-".repeat(78));
    for r in &rows {
        let short: String = r.name.chars().take(32).collect();
        println!(
            "  {:32} {:4} {:4} {:4} {:4}  {}",
            short, r.codigo_externo, r.string, r.doc, r.homonimo, r.verdict
        );
        // Literal port of the Python evidence branch: its prefixes never
        // match the English verdicts, so this stays unreachable — parity.
        if r.verdict.starts_with("VIVO") || r.verdict.starts_with("REVISAR") {
            for e in &r.evidencia {
                println!("       ↳ {e}");
            }
        }
    }
    if !dinamicos.is_empty() {
        println!("\n  ⚠ dynamic import near these names:");
        for d in dinamicos.iter().take(8) {
            println!("       {d}");
        }
    }
    let n = rows
        .iter()
        .filter(|r| r.verdict.starts_with("no references"))
        .count();
    println!("\n  {n}/{} with no real reference at all.", rows.len());
    println!("  The rest are NOT deletable: review the evidence above.\n");
    0
}

#[cfg(test)]
mod tests {
    use super::clasificar;

    #[test]
    fn clasifica_cada_forma() {
        assert_eq!(clasificar("x = muerto()", 4, "muerto", ".py"), "code");
        assert_eq!(clasificar("    muerto: int = 3", 4, "muerto", ".py"), "declaracion");
        assert_eq!(clasificar("# muerto aqui", 2, "muerto", ".py"), "comentario");
        assert_eq!(clasificar("def muerto():", 4, "muerto", ".py"), "definition");
        assert_eq!(clasificar("async def muerto():", 10, "muerto", ".py"), "definition");
        assert_eq!(clasificar("class muerto:", 6, "muerto", ".py"), "definition");
        assert_eq!(clasificar("s = \"muerto\"", 5, "muerto", ".py"), "string");
        assert_eq!(clasificar("muerto en prosa", 0, "muerto", ".md"), "doc");
        assert_eq!(clasificar("x = 1 # muerto", 8, "muerto", ".py"), "comentario");
    }
}
