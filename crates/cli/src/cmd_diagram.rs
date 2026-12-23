//! `mcview --diagram`: the common diagram model
//! (`mcview_views::diagram`) drawn three ways on the same model —
//! `--archify` exports archify JSON on stdout (T-DIA-01), `--svg`
//! prints only the native SVG (T-DIA-02), and otherwise a standalone
//! HTML page with the drawing embedded.

use super::Ctx;
use super::cmd_common::{json_for_display, status_map_from};
use mcview_views::diagram::{Diagram, EdgeKind, OmitReason};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Longest path an archify citation accepts (`sourceReferences.path`).
const CITATION_PATH_MAX: usize = 240;

pub(crate) fn run(ctx: &mut Ctx) -> i32 {
    let pcfg = ctx.pcfg.clone();
    let rank = ctx.rank.clone();
    let status_map = status_map_from(&ctx.census.levels);
    let min_refs = ctx.args.min_refs;
    let index = &mut ctx.index;

    // The test predicate is settled before the graph is borrowed again:
    // `test_scope` borrows the index immutably and `views_graph` mutably.
    // A symbol is test code by scope (`#[cfg(test)]`/`#[test]`), by its
    // file, or by a `test` area — the rules `--status`/`--debt` carve out.
    let sitios: Vec<(String, u32, String)> = {
        let vgraph = index.views_graph();
        vgraph
            .symbols
            .iter()
            .map(|s| (s.file.clone(), s.line, s.name.clone()))
            .collect()
    };
    let en_test: BTreeSet<(String, u32, String)> = {
        let scope = index.test_scope();
        sitios
            .into_iter()
            .filter(|(file, line, name)| {
                scope.is_test(file, *line, name)
                    || pcfg.area_of(file) == "test"
                    || mcview_views::signals::es_test(name, file)
            })
            .collect()
    };

    // Candidate source per node: its symbols strongest first (rank, then
    // file/line/name), so the archify `sources` can take the heaviest
    // symbol whose file the pinned commit can actually cite.
    // The native drawing cites nothing against a pinned commit, so
    // the archify candidates (and, below, the git evidence) are only
    // built on the `--archify` path.
    let candidatos: BTreeMap<String, Vec<(String, u32)>> = if ctx.args.archify {
        {
            let vgraph = index.views_graph();
            let mut por_nodo: BTreeMap<String, Vec<(f64, String, u32, String)>> = BTreeMap::new();
            for s in &vgraph.symbols {
                por_nodo
                    .entry(pcfg.module_of(&s.file))
                    .or_default()
                    .push((
                        rank.get(&s.id).copied().unwrap_or(0.0),
                        s.file.clone(),
                        s.line,
                        s.name.clone(),
                    ));
            }
            por_nodo
                .into_iter()
                .map(|(nodo, mut v)| {
                    v.sort_by(|a, b| {
                        b.0.partial_cmp(&a.0)
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then_with(|| a.1.cmp(&b.1))
                            .then_with(|| a.2.cmp(&b.2))
                            .then_with(|| a.3.cmp(&b.3))
                    });
                    let mut locs: Vec<(String, u32)> = Vec::new();
                    for (_, f, l, _) in v {
                        if !locs.contains(&(f.clone(), l)) {
                            locs.push((f, l));
                        }
                    }
                    (nodo, locs)
                })
                .collect()
        }
    } else {
        BTreeMap::new()
    };

    let (diagram, title) = {
        let vgraph = index.views_graph();
        let sym_idx = vgraph.index();
        let roots: BTreeSet<String> = vgraph
            .product_roots
            .iter()
            .filter(|r| {
                sym_idx
                    .get(r)
                    .map(|s| pcfg.is_product(&s.file))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        let es_test = |file: &str, line: u32, name: &str| {
            en_test.contains(&(file.to_owned(), line, name.to_owned()))
        };
        let d = mcview_views::diagram::build(
            vgraph,
            &pcfg,
            &rank,
            &status_map,
            &roots,
            es_test,
            min_refs,
        );
        let title = if pcfg.name.is_empty() {
            "mcview diagram".to_owned()
        } else {
            pcfg.name.clone()
        };
        (d, title)
    };
    if ctx.args.archify {
        let raiz = if pcfg.index_root.as_os_str().is_empty() {
            pcfg.project_root.clone()
        } else {
            pcfg.index_root.clone()
        };
        let evidencia = evidencia_repo(&raiz, &diagram, &candidatos);
        println!(
            "{}",
            serde_json::to_string_pretty(&json_for_display(archify(
                &diagram,
                &title,
                &evidencia
            )))
            .unwrap()
        );
        return 0;
    }
    if ctx.args.svg {
        println!("{}", mcview_views::diagram_svg(&diagram, &title));
        return 0;
    }
    println!("{}", mcview_views::diagram_page(&diagram, &title));
    0
}

/// One valid, collision-free archify id per node name.
fn ids_arquify(diagram: &Diagram) -> BTreeMap<String, String> {
    let mut nombres: Vec<&str> = diagram.nodes.iter().map(|n| n.id.as_str()).collect();
    nombres.sort();
    nombres.dedup();
    let mut used: BTreeSet<String> = BTreeSet::new();
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    for name in nombres {
        let base = sanitizar(name);
        let mut cand = base.clone();
        let mut n = 2usize;
        while used.contains(&cand) {
            cand = format!("{base}-{n}");
            n += 1;
        }
        used.insert(cand.clone());
        ids.insert(name.to_owned(), cand);
    }
    ids
}

/// `^[a-zA-Z][a-zA-Z0-9_-]*$`: anything else becomes `-`, and a leading
/// non-letter gets an `m` in front.
fn sanitizar(nombre: &str) -> String {
    let mut s: String = nombre
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if s.is_empty() || !s.chars().next().unwrap().is_ascii_alphabetic() {
        s.insert(0, 'm');
    }
    s
}

/// `"archivo:línea"` → `(archivo, línea)`; `None` when it does not parse.
fn partir_evidencia(evidencia: &str) -> Option<(&str, u64)> {
    let (p, l) = evidencia.rsplit_once(':')?;
    let n: u64 = l.parse().ok()?;
    if p.is_empty() || n < 1 {
        return None;
    }
    Some((p, n))
}

/// One archify citation for `evidencia` when its file is citable at the
/// pinned commit (`limpias`: index-relative file → repo-relative path).
/// A cut path would name a file that does not exist: no citation then.
fn cita(evidencia: &str, limpias: &BTreeMap<String, String>) -> Option<Value> {
    let (file, line) = partir_evidencia(evidencia)?;
    let path = limpias.get(file)?;
    if path.chars().count() > CITATION_PATH_MAX {
        return None;
    }
    Some(json!({ "path": path, "line": line }))
}

/// Repository evidence for archify 3.4.0: citations (`connections[]`) are
/// only accepted together with `meta.repository` and at least one
/// `components[].sources`, all verified against the pinned commit.
/// Without a usable pin nothing evidence-shaped is emitted at all.
enum EvidenciaRepo {
    ConPin {
        repository: Value,
        /// Index-relative file → repo-relative path, committed and clean.
        limpias: BTreeMap<String, String>,
        /// Node id → (repo-relative path, line) of its heaviest citable symbol.
        fuente: BTreeMap<String, (String, u32)>,
    },
    SinPin {
        motivo: String,
    },
}

fn sin_pin(motivo: &str) -> EvidenciaRepo {
    EvidenciaRepo::SinPin {
        motivo: motivo.to_owned(),
    }
}

/// The host of an authority (`host[:port]`, `[v6][:port]`), lowercased
/// only by the comparisons that call [`es_forja_publica`].
fn host_de(authority: &str) -> String {
    if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or(rest).to_owned()
    } else {
        authority.split(':').next().unwrap_or(authority).to_owned()
    }
}

fn es_forja_publica(host: &str) -> bool {
    matches!(
        host.to_ascii_lowercase().as_str(),
        "github.com" | "gitlab.com" | "gitee.com"
    )
}

/// A repository path archify accepts: no empty, `.` or `..` segments
/// (one trailing slash tolerated, as archify tolerates it).
fn ruta_remoto_valida(path: &str) -> bool {
    let p = path.strip_suffix('/').unwrap_or(path);
    !p.is_empty() && p.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

/// Cleans an `origin` address for `meta.repository`: no userinfo other
/// than the `git@` SSH identity archify requires, no query, no fragment.
/// Anything that cannot be cleaned safely is treated as "no remote".
/// Returns the address and whether it needs `link_mode: "local-only"`
/// (every host that is not github.com, gitlab.com or gitee.com).
fn limpia_remoto(raw: &str) -> Option<(String, bool)> {
    let raw = raw.trim();
    if raw.is_empty()
        || raw
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return None;
    }
    let end = raw.find(['?', '#']).unwrap_or(raw.len());
    let raw = &raw[..end];
    if raw.is_empty() {
        return None;
    }
    // SCP-like SSH (`git@host:path`): the `git` user is the identity
    // archify demands, so it stays; any other shape is not cleanable.
    if let Some(rest) = raw.strip_prefix("git@") {
        let (host, path) = rest.split_once(':')?;
        if host.is_empty() || host.contains('/') || !ruta_remoto_valida(path) {
            return None;
        }
        return Some((raw.to_owned(), !es_forja_publica(host)));
    }
    let (scheme, rest) = raw.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https" | "ssh") {
        return None;
    }
    let (authority, path) = rest.split_once('/')?;
    // An `@` after the first `/` means a password with an unescaped slash:
    // the "host" would be the user and part of the password.
    if authority.is_empty() || path.contains('@') || !ruta_remoto_valida(path) {
        return None;
    }
    let (authority_out, host) = match authority.rsplit_once('@') {
        Some((userinfo, hostport)) => {
            if hostport.is_empty() {
                return None;
            }
            match scheme.as_str() {
                // Credentials come off; the host (and any port) stays.
                "http" | "https" => (hostport.to_owned(), host_de(hostport)),
                "ssh" => {
                    if userinfo != "git" {
                        return None;
                    }
                    (authority.to_owned(), host_de(hostport))
                }
                _ => return None,
            }
        }
        None => {
            // `ssh://host/...` has no `git` user: archify rejects it.
            if scheme == "ssh" {
                return None;
            }
            (authority.to_owned(), host_de(authority))
        }
    };
    Some((
        format!("{scheme}://{authority_out}/{path}"),
        !es_forja_publica(&host),
    ))
}

/// Repo-relative POSIX path for an index-relative `file`, under the
/// project root's prefix inside the repository.
fn ruta_repo(prefix: &str, file: &str) -> String {
    let f = file.replace('\\', "/");
    if prefix.is_empty() {
        f
    } else {
        format!("{prefix}/{f}")
    }
}

/// The file's repo-relative path when the pinned commit can cite it:
/// tracked at that revision and untouched since (`diff HEAD` and the
/// untracked listing both clear). Memoized per index-relative file.
fn ruta_limpia(
    repo_top: &Path,
    revision: &str,
    prefix: &str,
    sucias: &BTreeSet<String>,
    memo: &mut BTreeMap<String, Option<String>>,
    file: &str,
) -> Option<String> {
    if let Some(r) = memo.get(file) {
        return r.clone();
    }
    let rel = ruta_repo(prefix, file);
    let ok = if sucias.contains(&rel) {
        None
    } else {
        super::cmd_common::git_capture(
            repo_top,
            &["cat-file", "-t", &format!("{revision}:{rel}")],
        )
        .filter(|t| t == "blob")
        .map(|_| rel.clone())
    };
    memo.insert(file.to_owned(), ok.clone());
    ok
}

/// The repository pin for the project at `raiz`: top-level, `HEAD` and a
/// cleanable `origin`, reusing `cmd_common`'s git helpers (no network).
/// `SinPin` carries the reason the card states when nothing is pinned.
fn evidencia_repo(
    raiz: &Path,
    diagram: &Diagram,
    candidatos: &BTreeMap<String, Vec<(String, u32)>>,
) -> EvidenciaRepo {
    use super::cmd_common::{git_capture, repo_of};
    let raiz = if raiz.as_os_str().is_empty() {
        Path::new(".")
    } else {
        raiz
    };
    let Ok(repo_top) = repo_of(raiz) else {
        return sin_pin("no git repository found for the project root");
    };
    // git answers the prefix itself: comparing paths fails on Windows, where
    // a canonical path (`\\?\C:\…`) and git's (`C:/…`) never share a prefix.
    let Some(prefijo) = git_capture(raiz, &["rev-parse", "--show-prefix"]) else {
        return sin_pin("the project root is not inside the git repository");
    };
    let prefijo = prefijo.trim_end_matches('/').to_owned();
    let revision = match git_capture(&repo_top, &["rev-parse", "HEAD"]) {
        Some(r)
            if r.len() == 40 && r.chars().all(|c| c.is_ascii_hexdigit()) =>
        {
            r
        }
        _ => return sin_pin("no current commit (HEAD)"),
    };
    let (url, local_only) =
        match git_capture(&repo_top, &["remote", "get-url", "origin"])
            .and_then(|r| limpia_remoto(&r))
        {
            Some(v) => v,
            None => return sin_pin("no usable origin remote"),
        };
    let (Some(diff), Some(otros)) = (
        git_capture(&repo_top, &["diff", "--name-only", "-z", "HEAD"]),
        git_capture(
            &repo_top,
            &["ls-files", "--others", "--exclude-standard", "-z"],
        ),
    ) else {
        return sin_pin("git working-tree status could not be verified");
    };
    let sucias: BTreeSet<String> = diff
        .split('\0')
        .chain(otros.split('\0'))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();

    let mut memo: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut fuente: BTreeMap<String, (String, u32)> = BTreeMap::new();
    for node in &diagram.nodes {
        if let Some(lista) = candidatos.get(&node.id) {
            for (file, line) in lista {
                if let Some(rel) = ruta_limpia(&repo_top, &revision, &prefijo, &sucias, &mut memo, file) {
                    fuente.insert(node.id.clone(), (rel, *line));
                    break;
                }
            }
        }
    }
    // archify requires at least one component source under the pin.
    if fuente.is_empty() {
        return sin_pin("no committed file available to cite");
    }
    let mut limpias: BTreeMap<String, String> = BTreeMap::new();
    for e in &diagram.edges {
        for ev in &e.evidence {
            if let Some((file, _)) = partir_evidencia(ev) {
                if let Some(rel) =
                    ruta_limpia(&repo_top, &revision, &prefijo, &sucias, &mut memo, file)
                {
                    limpias.insert(file.to_owned(), rel);
                }
            }
        }
    }
    let mut repository = json!({ "url": url, "revision": revision });
    if local_only {
        repository["link_mode"] = json!("local-only");
    }
    EvidenciaRepo::ConPin {
        repository,
        limpias,
        fuente,
    }
}

/// The diagram model as an archify document (`schema_version` 1,
/// `layout.mode: "auto"`, every node `backend`). Deterministic: node and
/// connection order are the model's, citations are capped at 3.
fn archify(diagram: &Diagram, title: &str, evidencia: &EvidenciaRepo) -> Value {
    let ids = ids_arquify(diagram);
    let mut components: Vec<Value> = diagram
        .nodes
        .iter()
        .map(|n| {
            let mut c = json!({
                "id": ids[&n.id],
                "type": "backend",
                "label": if n.name.is_empty() { n.id.as_str() } else { n.name.as_str() },
                "sublabel": format!("{:.1}% mass - {} symbols", n.mass_pct, n.symbols),
            });
            if let EvidenciaRepo::ConPin { fuente, .. } = evidencia {
                if let Some((path, line)) = fuente.get(&n.id) {
                    if path.chars().count() <= CITATION_PATH_MAX && *line >= 1 {
                        c["sources"] = json!([{ "path": path, "line": line }]);
                    }
                }
            }
            c
        })
        .collect();
    if components.is_empty() {
        components.push(json!({
            "id": "empty",
            "type": "backend",
            "label": "(empty project)",
            "sublabel": "0 symbols",
        }));
    }
    let mut connections: Vec<Value> = Vec::new();
    let mut sin_citas: usize = 0;
    for e in &diagram.edges {
        let mut c = json!({
            "from": ids[&e.from],
            "to": ids[&e.to],
        });
        match e.kind {
            EdgeKind::Uses => c["label"] = json!(e.weight.to_string()),
            EdgeKind::Implements => {
                c["label"] = json!("implements");
                c["variant"] = json!("dashed");
            }
        }
        let mut citas: Vec<Value> = Vec::new();
        if let EvidenciaRepo::ConPin { limpias, .. } = evidencia {
            citas = e
                .evidence
                .iter()
                .filter_map(|ev| cita(ev, limpias))
                .take(3)
                .collect();
        }
        if citas.is_empty() && !e.evidence.is_empty() {
            if let EvidenciaRepo::ConPin { .. } = evidencia {
                sin_citas += 1;
            }
        }
        if !citas.is_empty() {
            c["citations"] = json!(citas);
        }
        connections.push(c);
    }
    let omitidos = |reason: OmitReason| diagram.omitted_count(reason);
    let mut items: Vec<String> = vec![
        format!("Omitted by threshold: {} edge(s)", omitidos(OmitReason::Threshold)),
        format!("Omitted from test code: {} edge(s)", omitidos(OmitReason::Test)),
        "Caveat: only firm (unambiguous) edges are drawn; weak edges are left out.".to_owned(),
        "Implements edges are the graph trait-to-impl-method link, drawn dashed.".to_owned(),
    ];
    if omitidos(OmitReason::Synthetic) > 0 {
        items.insert(
            2,
            format!(
                "Omitted synthetic links: {} edge(s)",
                omitidos(OmitReason::Synthetic)
            ),
        );
    }
    match evidencia {
        EvidenciaRepo::ConPin { .. } => {
            if sin_citas > 0 {
                items.push(format!(
                    "Citations omitted for uncommitted or untracked files: {sin_citas} edge(s) not cited"
                ));
            }
        }
        EvidenciaRepo::SinPin { motivo } => {
            items.push(format!(
                "Repository evidence omitted: {motivo}; components carry no sources and arrows no citations"
            ));
        }
    }
    let mut meta = json!({
        "title": title,
        "subtitle": "Modules and their firm dependencies (mcview --diagram --archify)",
        "output": "diagram.html",
    });
    if let EvidenciaRepo::ConPin { repository, .. } = evidencia {
        meta["repository"] = repository.clone();
    }
    json!({
        "diagram_type": "architecture",
        "schema_version": 1,
        "meta": meta,
        "layout": { "mode": "auto" },
        "components": components,
        "connections": connections,
        "cards": [{
            "dot": "slate",
            "title": "Omitted and caveat",
            "items": items,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodo(id: &str) -> mcview_views::diagram::DiagramNode {
        mcview_views::diagram::DiagramNode {
            id: id.to_owned(),
            name: id.to_owned(),
            mass_pct: 1.0,
            symbols: 1,
            files: vec!["a/x.rs".to_owned()],
        }
    }

    /// Candado (c): `a b` and `a-b` normalize alike but get distinct ids,
    /// and every id matches the archify pattern.
    #[test]
    fn ids_distintos_para_nombres_que_se_normalizan_igual() {
        let diagram = Diagram {
            nodes: vec![nodo("a b"), nodo("a-b"), nodo("9x")],
            ..Diagram::default()
        };
        let ids = ids_arquify(&diagram);
        let mut values: Vec<&String> = ids.values().collect();
        values.sort();
        values.dedup();
        assert_eq!(values.len(), 3, "{ids:?}");
        for v in &values {
            let mut chars = v.chars();
            assert!(chars.next().unwrap().is_ascii_alphabetic(), "{v}");
            assert!(
                v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "{v}"
            );
        }
    }

    /// Devolución 1, punto 1: la limpieza del remoto quita usuario,
    /// contraseña, token, consulta y fragmento; lo que no se puede
    /// limpiar con seguridad (rutas locales, usuarios SSH ajenos)
    /// cuenta como «sin remoto».
    #[test]
    fn remoto_limpio_sin_credenciales() {
        let limpios: Vec<(&str, &str, bool)> = vec![
            (
                "https://usuario:token@github.com/example/demo.git",
                "https://github.com/example/demo.git",
                false,
            ),
            (
                "https://github.com/example/demo.git?token=secreto#frag",
                "https://github.com/example/demo.git",
                false,
            ),
            (
                "git@github.com:example/demo.git",
                "git@github.com:example/demo.git",
                false,
            ),
            (
                "ssh://git@gitlab.com/example/demo.git",
                "ssh://git@gitlab.com/example/demo.git",
                false,
            ),
            (
                "https://git.example.com/team/demo.git",
                "https://git.example.com/team/demo.git",
                true,
            ),
        ];
        for (raw, esperado, local) in limpios {
            assert_eq!(limpia_remoto(raw), Some((esperado.to_owned(), local)), "{raw}");
        }
        for raw in [
            "/ruta/local/demo.git",
            "../demo.git",
            "ssh://otro@github.com/example/demo.git",
            "https://",
            "github.com:example/demo.git",
            "https://github.com/",
            "https://usuario:cla/ve@github.com/example/demo.git",
            "https://usuario:cla#ve@github.com/example/demo.git",
        ] {
            assert_eq!(limpia_remoto(raw), None, "{raw}");
        }
    }

    fn diagrama_con_evidencia() -> Diagram {
        Diagram {
            nodes: vec![nodo("A"), nodo("B")],
            edges: vec![mcview_views::diagram::DiagramEdge {
                from: "A".to_owned(),
                to: "B".to_owned(),
                kind: EdgeKind::Uses,
                weight: 2,
                evidence: vec!["a/x.rs:7".to_owned(), "a/x.rs:9".to_owned()],
            }],
            omitted: vec![],
        }
    }

    /// Con pin: `meta.repository`, `sources` por componente y
    /// `citations` con rutas del repo — lo que archify 3.4.0 exige.
    #[test]
    fn con_pin_trae_repository_fuentes_y_citas() {
        let d = diagrama_con_evidencia();
        let mut limpias = BTreeMap::new();
        limpias.insert("a/x.rs".to_owned(), "repo/a/x.rs".to_owned());
        let mut fuente = BTreeMap::new();
        fuente.insert("A".to_owned(), ("repo/a/x.rs".to_owned(), 7));
        let ev = EvidenciaRepo::ConPin {
            repository: serde_json::json!({
                "url": "https://github.com/example/demo.git",
                "revision": "0".repeat(40),
            }),
            limpias,
            fuente,
        };
        let doc = archify(&d, "dia", &ev);
        assert_eq!(doc["meta"]["repository"]["url"], "https://github.com/example/demo.git");
        assert_eq!(doc["meta"]["repository"]["revision"].as_str().unwrap().len(), 40);
        let comp_a = &doc["components"][0];
        assert_eq!(comp_a["sources"][0]["path"], "repo/a/x.rs");
        assert_eq!(comp_a["sources"][0]["line"], 7);
        let citas = doc["connections"][0]["citations"].as_array().unwrap();
        assert_eq!(citas.len(), 2, "{citas:?}");
        assert!(citas.iter().all(|c| c["path"] == "repo/a/x.rs"), "{citas:?}");
    }

    /// Sin pin: ninguna de las tres claves de evidencia, y la tarjeta
    /// dice el motivo (devolución 1, punto 3).
    #[test]
    fn sin_pin_no_trae_evidencia() {
        let d = diagrama_con_evidencia();
        let ev = EvidenciaRepo::SinPin {
            motivo: "no git repository found for the project root".to_owned(),
        };
        let doc = archify(&d, "dia", &ev);
        assert!(doc["meta"].get("repository").is_none(), "{doc}");
        assert!(doc["components"][0].get("sources").is_none(), "{doc}");
        assert!(doc["connections"][0].get("citations").is_none(), "{doc}");
        let items: Vec<&str> = doc["cards"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i.as_str().unwrap())
            .collect();
        assert!(
            items.iter().any(|i| i.contains("no git repository found")),
            "{items:?}"
        );
    }
}
