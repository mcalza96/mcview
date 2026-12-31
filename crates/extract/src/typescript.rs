//! TypeScript extraction: the port of `extraction/ts.py`'s per-file half.
//!
//! `TSProject` folds references straight into the graph; the facts contract
//! (`mcview-facts::FileFacts`) needs the same walk exported per file, which is
//! exactly what `selfcheck/oracle_dump.py:_ts_ref_sites` and its TS facts
//! export already do on the Python side. This module mirrors those rules
//! rule by rule:
//!
//! * inventory from `_DECLARES` plus functional `variable_declarator`s
//!   (`const Panel = () => …`, `memo(…)` wraps), via `_is_functional`;
//! * lexical scope from `_map_reach_ts` / `_ts_bound` / `_reach_of`, with the
//!   same line-containment inheritance;
//! * reference sites for `identifier`, `type_identifier`,
//!   `nested_type_identifier`, `property_identifier` (weight
//!   `ATTRIBUTE_WEIGHT`, non-lexical), `shorthand_property_identifier` and
//!   JSX element names, in walk order — plus, since T-RUST-19EX, one firm
//!   site per export named by an `import("<literal>").then(cb)` callback,
//!   with the literal in `path` and the generic by-name site of that same
//!   `m.X` suppressed;
//! * one skeleton per function symbol (`ts.py:skeleton` over the body's
//!   top-level statements via `ts.py:_shape`), so `duplicates::analyze`
//!   has shapes to queue (T-RUST-18L).
//!
//! `branches` is empty by construction, exactly as in the oracle export
//! (`TSProject` computes none). `blocks` is likewise empty: the oracle's
//! `TSProject` overrides `skeleton` but not `blocks`, so `core.blocks`
//! finds no Python def and yields `[]` for every TS file.

use crate::children_of;
use crate::ts_receptores;
use mcview_facts::{
    AwaitStep, ConstMember, ConstTable, ConstUse, DecoratorEntry, FileFacts, FunctionWaits,
    ImportBinding, LocaleScope, MethodOwner, Reexport, RefSite, SkeletonEntry, SuspenseBoundary, SymbolFact,
};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

/// Astro endpoint verbs (T-RUST-18B): a `src/pages/**/*.ts` file exporting
/// one of these is an HTTP endpoint — Astro calls it by name and location,
/// exactly like a page.
pub const ASTRO_VERBS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "ALL"];

/// Decorator name the extractor emits for an Astro endpoint verb. Declared
/// by `mcview --init` in `[roots] decorators`, so the graph roots it as
/// product through the existing decorator machinery (no new reason kind).
pub const ASTRO_ROUTE_DECORATOR: &str = "astro_route";

/// Whether `rel` can hold an Astro endpoint: anywhere under a `pages/`
/// directory (relative to the project root this is `pages/…`, relative to
/// the repo it is `src/pages/…`), with a TypeScript extension.
pub fn is_astro_endpoint_path(rel: &str) -> bool {
    let is_ts = rel.ends_with(".ts")
        || rel.ends_with(".tsx")
        || rel.ends_with(".mts")
        || rel.ends_with(".cts");
    is_ts && !rel.ends_with(".d.ts") && rel.split('/').any(|seg| seg == "pages")
}

/// Framework exports de React Router v7 en `app/root.tsx` (T-RUST-18Z):
/// `Layout`, `ErrorBoundary`, `meta`, `links`, `loader`,
/// `HydrateFallback` más el `default`. React Router los llama por nombre y
/// ubicación — la entrada por convención — así que el extractor los marca
/// con `REACT_ROUTER_ROOT_DECORATOR` y el init declara ese decorador en
/// `[roots]`, igual que `astro_route` (T-RUST-18B). Un helper `export const`
/// sin uso no lleva decorador y sigue DEAD.
pub const REACT_ROUTER_ROOT_EXPORTS: &[&str] = &[
    "Layout",
    "ErrorBoundary",
    "meta",
    "links",
    "loader",
    "HydrateFallback",
];

/// Decorador que el extractor emite sobre los exports de framework de
/// `app/root.tsx`. Declarado por `mcview --init` en `[roots] decorators`,
/// así el grafo los enraíza como producto sin tocar grafo ni vistas.
pub const REACT_ROUTER_ROOT_DECORATOR: &str = "react_router_root";

/// Si `rel` es el `root.tsx` de React Router (`app/root.tsx` a cualquier
/// profundidad: `apps/email/client/app/root.tsx` también): el basename
/// decide y el padre debe ser `app` — `app/routes/root.tsx` no califica.
pub fn is_react_router_root_path(rel: &str) -> bool {
    let mut segs = rel.split('/');
    if segs.next_back() != Some("root.tsx") {
        return false;
    }
    segs.next_back() == Some("app")
}

/// `(línea, nombre)` de cada export de framework directo del `root.tsx`:
/// los nombrados en `REACT_ROUTER_ROOT_EXPORTS` más el default (su nombre
/// local — el framework lo llama por lugar). Solo declaraciones directas,
/// igual que `astro_exported_verbs`; `export … from "…"` re-exporta nombres
/// ajenos y no cuenta.
fn root_framework_exports(nodes: &[Node], src: &str) -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> = Vec::new();
    for n in nodes {
        if n.kind() != "export_statement" {
            continue;
        }
        if n.child_by_field_name("source").is_some() {
            continue;
        }
        let line = (n.start_position().row + 1) as u32;
        for nm in named_exported_names(*n, src) {
            if REACT_ROUTER_ROOT_EXPORTS.contains(&nm.as_str()) {
                out.push((line, nm));
            }
        }
        if let Some(nm) = default_exported_name(*n, src) {
            out.push((line, nm));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// `(line, name)` of every Astro verb exported straight from the file:
/// `export const GET …` / `export [async] function GET …` directly under
/// an `export_statement`. A verb-named helper nested inside something else
/// is not the endpoint, so only direct declarations count.
fn astro_exported_verbs(nodes: &[Node], src: &str) -> Vec<(u32, String)> {
    let mut out: Vec<(u32, String)> = Vec::new();
    for n in nodes {
        if n.kind() != "export_statement" {
            continue;
        }
        for child in children_of(*n) {
            if declares_kind(child.kind()).is_some() {
                if let Some(name) = declared_name(child, src) {
                    if ASTRO_VERBS.contains(&name.as_str()) {
                        out.push(((child.start_position().row + 1) as u32, name));
                    }
                }
            } else if child.kind() == "lexical_declaration" {
                for decl in children_of(child) {
                    if decl.kind() != "variable_declarator" || !is_functional(decl, src) {
                        continue;
                    }
                    if let Some(name) = declared_name(decl, src) {
                        if ASTRO_VERBS.contains(&name.as_str()) {
                            out.push(((decl.start_position().row + 1) as u32, name));
                        }
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// `ts.py:_DECLARES`: node kind → symbol kind.
fn declares_kind(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "function_declaration" | "generator_function_declaration" => "function",
        // T-RUST-19C: la firma ambiental (`declare global { function h… }`)
        // declara como una función: sin ella `h` salía como uso global en
        // vez de símbolo ambiental.
        "function_signature" => "function",
        "class_declaration" | "abstract_class_declaration" => "class",
        "interface_declaration" | "type_alias_declaration" | "enum_declaration" => "type",
        _ => return None,
    })
}

/// `ts.py:_OTRO_ALCANCE`: nodes that open a scope of their own.
fn opens_other_scope(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function"
            | "function"
            | "method_definition"
            | "class_declaration"
            | "abstract_class_declaration"
            | "class_body"
    )
}

/// `ts.py:_LIGAN`: where the name a node binds lives.
fn ligan_field(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "variable_declarator" => "name",
        "required_parameter" | "optional_parameter" => "pattern",
        "catch_clause" => "parameter",
        "for_in_statement" => "left",
        _ => return None,
    })
}

/// `ts.py:_WRAP_FUNCTION`: calls that wrap a function and return a function.
/// T-RUST-19J retorno 2: entra `unstable_cache` (el `cache` de datos de
/// Next). T-RUST-19FF: la lista fija ya no es la única vía — ver
/// [`is_functional`]: una llamada a un nombre simple con una función
/// escrita ahí mismo como argumento directo también cuenta, sea cual
/// sea el nombre de la envoltura, pero solo en una constante de módulo
/// con identificador simple (retorno T-RUST-19FF).
const WRAP_FUNCTION: &[&str] = &[
    "memo",
    "forwardRef",
    "lazy",
    "dynamic",
    "cache",
    "unstable_cache",
    "useCallback",
    "styled",
    "observer",
    "connect",
    "withRouter",
    "withStyles",
];

const ATTRIBUTE_WEIGHT: f64 = 0.25;

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

fn declared_name(node: Node, src: &str) -> Option<String> {
    node.child_by_field_name("name")
        .map(|n| text(n, src).to_owned())
}

/// T-RUST-19FF (retorno, punto 2): ¿el declarador es una constante de
/// **módulo**? Su declaración directa cuelga del `program`, sola o bajo
/// un `export_statement` de nivel superior. Dentro de una función (o de
/// cualquier otro bloque) no lo es.
fn es_constante_de_modulo(node: Node) -> bool {
    let Some(decl) = node.parent() else {
        return false;
    };
    if !matches!(decl.kind(), "lexical_declaration" | "variable_declaration") {
        return false;
    }
    match decl.parent() {
        Some(p) if p.kind() == "program" => true,
        Some(p) if p.kind() == "export_statement" => {
            p.parent().map(|g| g.kind() == "program").unwrap_or(false)
        }
        _ => false,
    }
}

/// `ts.py:_is_functional`.
///
/// T-RUST-19FF (punto 2): además de la lista fija [`WRAP_FUNCTION`], una
/// llamada a un **nombre simple** (el callee es un `identifier` pelado,
/// sin punto) que recibe una función **escrita ahí mismo** como primer
/// argumento vuelve función a la constante, sea cual sea el nombre de la
/// envoltura (`export const camel = memoizar((s) => …)`). La regla de
/// forma descarta las dos trampas corrientes:
/// - un método de un valor (`const n = lista.map((x) => …)`): el callee
///   es un `member_expression`, no un nombre simple — no cuenta (salvo
///   que el último segmento esté en la lista fija, como `React.memo`);
/// - una función dentro de un objeto argumento
///   (`const srv = crear({ alIniciar: () => … })`): no es argumento
///   directo de la llamada, así que tampoco cuenta;
/// - una función después de otro argumento
///   (`const r = relations(tabla, (h) => …)`): configura un valor, no
///   es lo envuelto — tampoco cuenta.
///
/// Retorno T-RUST-19FF: la vía genérica vale **solo** para una constante
/// de módulo (exportada o no) cuyo nombre es un identificador simple, no
/// un patrón. Una constante local conserva la conducta de `main`: dentro
/// de una función, `const total = useMemo(() => …, [x])` es un valor, y
/// `const { result } = renderHook(() => …)` nunca crea un símbolo con el
/// texto del patrón. La vía de [`WRAP_FUNCTION`] no cambia, tampoco
/// dentro de funciones.
fn is_functional(node: Node, src: &str) -> bool {
    let Some(v) = node.child_by_field_name("value") else {
        return false;
    };
    if es_funcion_escrita(v.kind()) {
        return true;
    }
    if v.kind() == "call_expression" {
        // Fixed list: any argument that is a function or a name (`memo(G)`),
        // also inside functions.
        let last = v
            .child_by_field_name("function")
            .map_or("", |f| text(f, src).rsplit('.').next().unwrap_or(""));
        if WRAP_FUNCTION.contains(&last)
            && v.child_by_field_name("arguments").is_some_and(|args| {
                children_of(args)
                    .iter()
                    .any(|h| es_funcion_escrita(h.kind()) || h.kind() == "identifier")
            })
        {
            return true;
        }
    }
    node.child_by_field_name("name")
        .is_some_and(|n| n.kind() == "identifier")
        && es_constante_de_modulo(node)
        && funcion_envuelta(v, src).is_some()
}

fn es_funcion_escrita(kind: &str) -> bool {
    matches!(kind, "arrow_function" | "function_expression" | "function")
}

/// The function a call wraps: its first argument, written right there or
/// itself a wrapping call (`memo(forwardRef(() => …))`). The callee may be a
/// name, a call (`create()(fn)`) or a method of a chain that starts with a call
/// (`create().handler(fn)`, [`parte_de_una_llamada`]), except the language's
/// own methods that take a function and return data ([`METODOS_DE_DATOS`]).
fn funcion_envuelta<'a>(valor: Node<'a>, src: &str) -> Option<Node<'a>> {
    let mut v = valor;
    loop {
        while matches!(
            v.kind(),
            "parenthesized_expression"
                | "as_expression"
                | "satisfies_expression"
                | "non_null_expression"
        ) {
            v = v.named_child(0)?;
        }
        if es_funcion_escrita(v.kind()) {
            return Some(v);
        }
        if v.kind() != "call_expression" {
            return None;
        }
        let f = v.child_by_field_name("function")?;
        if f.kind() == "member_expression" {
            let m = text(f.child_by_field_name("property")?, src);
            if !WRAP_FUNCTION.contains(&m)
                && (METODOS_DE_DATOS.contains(&m) || !parte_de_una_llamada(f))
            {
                return None;
            }
        } else if !matches!(f.kind(), "identifier" | "call_expression") {
            return None;
        }
        v = children_of(v.child_by_field_name("arguments")?)
            .into_iter()
            .find(|h| h.is_named() && h.kind() != "comment")?;
    }
}

/// Whether a method chain starts by calling a function by its name
/// (`create().use(x).handler`), as opposed to hanging from a name
/// (`z.object({}).refine`, `vi.fn`), where the result is that library's data.
fn parte_de_una_llamada(metodo: Node) -> bool {
    let mut n = metodo;
    loop {
        let hijo = match n.kind() {
            "member_expression" => n.child_by_field_name("object"),
            "call_expression" => n.child_by_field_name("function"),
            _ => return false,
        };
        let Some(hijo) = hijo else {
            return false;
        };
        if n.kind() == "call_expression" && hijo.kind() == "identifier" {
            return true;
        }
        n = hijo;
    }
}

/// Methods of the JavaScript standard library whose first argument is a
/// function and whose result is data (Array, Promise, String, Iterator).
const METODOS_DE_DATOS: &[&str] = &[
    "catch",
    "every",
    "filter",
    "finally",
    "find",
    "findIndex",
    "findLast",
    "findLastIndex",
    "flatMap",
    "forEach",
    "map",
    "reduce",
    "reduceRight",
    "some",
    "sort",
    "then",
    "toSorted",
];

/// T-RUST-19FF (punto 1): ids de nodo de las **firmas** de sobrecarga que
/// no son símbolo propio. En cada contenedor de sentencias (`program`,
/// `statement_block`), una racha de declaraciones de función **seguidas**
/// (hermanas directas, tras desenvolver `export`/`declare`), con el mismo
/// nombre y **al menos una firma sin cuerpo** (`function_signature`), es
/// una sola función: si la racha trae cuerpo, quedan los cuerpos (la
/// implementación) y se suprimen las firmas; si solo hay firmas (`.d.ts`,
/// `declare`, bloque ambiental), queda la primera. Dos funciones del
/// mismo nombre en contenedores distintos (otro ámbito, otra clase, ramas
/// de un `if`) nunca se juntan, y dos cuerpos seguidos sin firmas tampoco
/// (redeclaración corriente, no sobrecarga). T-RUST-19FM: los comentarios
/// entre hermanas no cortan la racha; otra sentencia entre medio sí.
fn firmas_sobrecarga_suprimidas(root: Node, src: &str) -> BTreeSet<usize> {
    fn desenvolver(mut n: Node) -> Node {
        loop {
            if !matches!(n.kind(), "export_statement" | "ambient_declaration") {
                return n;
            }
            match n
                .child_by_field_name("declaration")
                // `declare function …`: el `ambient_declaration` no siempre
                // expone el campo `declaration`; su único hijo nombrado es
                // la firma.
                .or_else(|| children_of(n).into_iter().find(|h| h.is_named()))
            {
                Some(d) => n = d,
                None => return n,
            }
        }
    }
    let mut suprimidas = BTreeSet::new();
    for cont in crate::walk_nodes(root) {
        if !matches!(cont.kind(), "program" | "statement_block" | "class_body") {
            continue;
        }
        // Rachas de hermanas con nombre: (nodo, ¿sin cuerpo?) por sentencia.
        let mut racha: Vec<(usize, bool)> = Vec::new();
        let mut nombre_racha: Option<String> = None;
        let cerrar = |racha: &mut Vec<(usize, bool)>, suprimidas: &mut BTreeSet<usize>| {
            if racha.is_empty() {
                return;
            }
            let hay_cuerpo = racha.iter().any(|(_, sin_cuerpo)| !sin_cuerpo);
            let hay_firma = racha.iter().any(|(_, sin_cuerpo)| *sin_cuerpo);
            if !hay_firma {
                racha.clear();
                return;
            }
            if hay_cuerpo {
                for (id, sin_cuerpo) in racha.iter() {
                    if *sin_cuerpo {
                        suprimidas.insert(*id);
                    }
                }
            } else {
                for (id, _) in racha.iter().skip(1) {
                    suprimidas.insert(*id);
                }
            }
            racha.clear();
        };
        for hija in children_of(cont) {
            if !hija.is_named() {
                continue;
            }
            // T-RUST-19FM: un comentario (línea, bloque o JSDoc) entre
            // firmas, o entre la última firma y el cuerpo, no corta la
            // racha; cualquier otra sentencia entre medio sí.
            if hija.kind() == "comment" {
                continue;
            }
            let decl = desenvolver(hija);
            let es_funcion = declares_kind(decl.kind()) == Some("function");
            let nombre = if es_funcion {
                declared_name(decl, src).filter(|s| !s.is_empty())
            } else {
                None
            };
            match nombre {
                Some(nm) if nombre_racha.as_deref() == Some(nm.as_str()) => {
                    racha.push((
                        decl.id(),
                        decl.child_by_field_name("body").is_none(),
                    ));
                }
                Some(nm) => {
                    cerrar(&mut racha, &mut suprimidas);
                    nombre_racha = Some(nm);
                    racha.push((
                        decl.id(),
                        decl.child_by_field_name("body").is_none(),
                    ));
                }
                None => {
                    cerrar(&mut racha, &mut suprimidas);
                    nombre_racha = None;
                }
            }
        }
        cerrar(&mut racha, &mut suprimidas);
    }
    suprimidas
}

/// T-RUST-18V: inner text of a plain `string` node (`"x"`, `'x'`), quotes
/// stripped. Anything else (template strings, numbers, identifiers) is
/// not a text literal and yields nothing.
fn string_value(node: Node, src: &str) -> Option<String> {
    if node.kind() != "string" {
        return None;
    }
    let t = text(node, src);
    let lit = t
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| t.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))?;
    Some(lit.to_owned())
}

/// T-RUST-18V: `true` when `n` is a module path, never a text use: the
/// `source` of an `import_statement` or the argument of an `import()`
/// call. Those strings name files, not exports.
fn es_ruta_import(n: Node) -> bool {
    let Some(p) = n.parent() else {
        return false;
    };
    if p.kind() == "import_statement" {
        return p.child_by_field_name("source").is_some_and(|s| s == n);
    }
    if p.kind() == "arguments" {
        if let Some(call) = p.parent() {
            if call.kind() == "call_expression" {
                return call
                    .child_by_field_name("function")
                    .is_some_and(|f| f.kind() == "import");
            }
        }
    }
    false
}

/// Las rutas de `import` que `imports` no trae (solo de tipo, sin nombres,
/// dinámicas): dicen de qué archivo depende este, no qué nombre toma.
fn imports_de_archivo(
    nodes: &[Node],
    src: &str,
    importes: &BTreeMap<String, ImportBinding>,
) -> Vec<mcview_facts::PyImport> {
    let conocidas: BTreeSet<&str> = importes.values().map(|b| b.spec.as_str()).collect();
    let rutas: BTreeSet<String> = nodes
        .iter()
        .filter(|n| n.kind() == "string" && es_ruta_import(**n))
        .filter_map(|n| string_value(*n, src))
        .filter(|s| !s.is_empty() && !conocidas.contains(s.as_str()))
        .collect();
    rutas
        .into_iter()
        .map(|spec| mcview_facts::PyImport {
            local: String::new(),
            imported: String::new(),
            spec,
        })
        .collect()
}

/// T-RUST-18V: local name → relative module specifier for every module
/// object the file can index: `import * as m` / `import D` (static) and
/// `const c = [await] import("<relativa>")` (dynamic, the openship
/// `controller` pattern). Named imports (`import { A }`) bind values, not
/// module objects, so they map nothing. Only relative specifiers count:
/// bare and absolute ones never resolve (`resolver_ts_relativo` fails
/// closed on them too).
fn modulos_importados(nodes: &[Node], src: &str) -> BTreeMap<String, String> {
    let mut mapa: BTreeMap<String, String> = BTreeMap::new();
    let mut anota = |local: &str, spec: &str| {
        if (spec.starts_with("./") || spec.starts_with("../")) && !local.is_empty() {
            mapa.entry(local.to_owned()).or_insert_with(|| spec.to_owned());
        }
    };
    for &n in nodes {
        if n.kind() == "import_statement" {
            // T-RUST-19AG: el `import type` tampoco trae objetos módulo de
            // valor (`import type * as m` es espacio de tipos).
            if es_import_tipo(n) {
                continue;
            }
            let Some(spec) = n
                .child_by_field_name("source")
                .and_then(|s| string_value(s, src))
            else {
                continue;
            };
            let Some(clause) = n.child_by_field_name("clause").or_else(|| {
                children_of(n)
                    .into_iter()
                    .find(|c| c.kind() == "import_clause")
            }) else {
                continue;
            };
            for h in children_of(clause) {
                match h.kind() {
                    // `import D from …`: the default binding IS the module object.
                    "identifier" => anota(text(h, src), &spec),
                    "namespace_import" => {
                        for h2 in children_of(h) {
                            if h2.kind() == "identifier" {
                                anota(text(h2, src), &spec);
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else if n.kind() == "variable_declarator" {
            let Some(nombre) = n
                .child_by_field_name("name")
                .filter(|nm| nm.kind() == "identifier")
                .map(|nm| text(nm, src).to_owned())
            else {
                continue;
            };
            let mut valor = n.child_by_field_name("value");
            if valor.is_some_and(|v| v.kind() == "await_expression") {
                valor = valor.and_then(|v| {
                    children_of(v).into_iter().find(|h| h.is_named())
                });
            }
            if let Some(v) = valor {
                if v.kind() == "call_expression" {
                    if let Some(lit) = dynamic_import_literal(v, src) {
                        anota(&nombre, &lit);
                    }
                }
            }
        }
    }
    mapa
}

/// T-RUST-19C: `true` cuando el archivo es un módulo ES — alguna sentencia
/// `import` o `export`. Un `import()` dinámico es una llamada, nunca una
/// sentencia, así que no cuenta (el archivo sigue siendo script global).
fn es_modulo(nodes: &[Node]) -> bool {
    nodes
        .iter()
        .any(|n| matches!(n.kind(), "import_statement" | "export_statement"))
}

/// T-RUST-19FS (punto 2): `true` cuando el texto es un módulo CommonJS —
/// una llamada pelada `require(…)`, un `module.exports` o un `exports.…`.
/// Se mira el árbol, no el texto: la forma con espacios o entre comentarios
/// no cuenta, y la estructura sí.
fn es_js_commonjs(nodes: &[Node], src: &str) -> bool {
    for &n in nodes {
        match n.kind() {
            "call_expression" => {
                if let Some(f) = n.child_by_field_name("function") {
                    if f.kind() == "identifier" && text(f, src) == "require" {
                        return true;
                    }
                }
            }
            "member_expression" => {
                let (Some(obj), Some(prop)) = (
                    n.child_by_field_name("object"),
                    n.child_by_field_name("property"),
                ) else {
                    continue;
                };
                if obj.kind() != "identifier"
                    || !matches!(prop.kind(), "identifier" | "property_identifier")
                {
                    continue;
                }
                let obj = text(obj, src);
                if obj == "exports"
                    || (obj == "module" && text(prop, src) == "exports")
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// T-RUST-19C: la cláusula de un `import` estático en el árbol.
fn clausula_import(n: Node) -> Option<Node> {
    n.child_by_field_name("clause").or_else(|| {
        children_of(n)
            .into_iter()
            .find(|c| c.kind() == "import_clause")
    })
}

/// T-RUST-19AG: `true` cuando el `import_statement` es solo-tipo (`import
/// type …`, con o sin cláusula con nombre): el hijo anónimo `type` entre
/// `import` y la cláusula lo marca. Decide el modificador `type`, nunca el
/// especificador: vale para relativos, bares y `@/…` por igual.
fn es_import_tipo(n: Node) -> bool {
    if n.kind() != "import_statement" {
        return false;
    }
    children_of(n)
        .iter()
        .any(|h| !h.is_named() && h.kind() == "type")
}

/// T-RUST-19AG: `true` cuando el `import_specifier` trae su propio `type`
/// (`import { type X, Y }`): el hijo anónimo `type` junto al nombre. La
/// misma idea que `es_import_tipo` pero por especificador, para la forma
/// mixta donde el resto de la cláusula sí enlaza valores.
fn es_spec_tipo(n: Node) -> bool {
    if n.kind() != "import_specifier" {
        return false;
    }
    children_of(n)
        .iter()
        .any(|h| !h.is_named() && h.kind() == "type")
}

/// T-RUST-19AG: `true` cuando el nodo `module` nombra un módulo ajeno por
/// literal (`declare module "pkg"`): su hijo nombre es un `string`, no un
/// `identifier`. La forma con identificador (`declare module Foo`) declara
/// un espacio local; la citada aumenta el módulo citado y sus miembros
/// pertenecen a él, nunca al archivo.
fn es_modulo_ajeno(n: Node) -> bool {
    if n.kind() != "module" {
        return false;
    }
    children_of(n).iter().any(|h| h.kind() == "string")
}

/// T-RUST-19AG: `true` cuando `n` vive bajo un `declare module "spec"`
/// (augmentación de un tipo ajeno): algún ancestro es un `module` citado
/// colgado de un `ambient_declaration`. Sus símbolos, ambientes y exports
/// no son del archivo: los declara el módulo aumentado.
///
/// T-OPT-01: los `module` que aumentan se buscan una vez por archivo
/// (`rangos_augmentacion`) y aquí solo se compara el rango de bytes. En
/// tree-sitter cada `parent()` vuelve a bajar desde la raíz, así que la
/// versión anterior costaba nodos × profundidad × descenso para un
/// `declare module` que casi ningún archivo tiene.
fn bajo_augmentacion(n: Node, rangos: &[(usize, usize)]) -> bool {
    let (ini, fin) = (n.start_byte(), n.end_byte());
    // Estrictamente dentro: el propio `module` no cuenta como bajo sí mismo
    // (la búsqueda de ancestros partía en su padre).
    rangos
        .iter()
        .any(|&(a, b)| a <= ini && fin <= b && (a, b) != (ini, fin))
}

/// T-OPT-01: rangos de bytes de los `declare module "spec"` del archivo, en
/// orden de walk. Un único recorrido de la lista de nodos ya construida;
/// con la lista vacía, `bajo_augmentacion` responde sin tocar el árbol.
fn rangos_augmentacion(nodes: &[Node]) -> Vec<(usize, usize)> {
    nodes
        .iter()
        .filter(|n| {
            n.kind() == "module"
                && es_modulo_ajeno(**n)
                && n.parent()
                    .is_some_and(|g| g.kind() == "ambient_declaration")
        })
        .map(|n| (n.start_byte(), n.end_byte()))
        .collect()
}

/// T-RUST-19C: los enlaces de valor de una cláusula de import (`import D`,
/// `import {a, b as c}`): `local` → (`importado`, `especificador`). El
/// namespace (`* as m`) enlaza el objeto módulo, no valores, y `import "x"`
/// no trae cláusula: ninguno anota.
fn enlaces_de_import(
    clause: Node,
    src: &str,
    spec: &str,
    mapa: &mut BTreeMap<String, (String, String)>,
) {
    for h in children_of(clause) {
        match h.kind() {
            // `import D from …`: el default viaja como `default`, igual
            // que en la fila de `import()` dinámico (18M).
            "identifier" => {
                mapa.entry(text(h, src).to_owned())
                    .or_insert((String::from("default"), spec.to_owned()));
            }
            "named_imports" => {
                for esp in children_of(h) {
                    if esp.kind() != "import_specifier" {
                        continue;
                    }
                    // T-RUST-19AG: el especificador solo-tipo
                    // (`import { type X }`) no enlaza valor: vive en
                    // `importes_tipo`, nunca aquí.
                    if es_spec_tipo(esp) {
                        continue;
                    }
                    let (Some(orig), local) = (
                        esp.child_by_field_name("name"),
                        esp.child_by_field_name("alias"),
                    ) else {
                        continue;
                    };
                    let importado = text(orig, src).to_owned();
                    let local = local
                        .map(|a| text(a, src).to_owned())
                        .unwrap_or_else(|| importado.clone());
                    if local.is_empty() || importado.is_empty() {
                        continue;
                    }
                    mapa.entry(local).or_insert((importado, spec.to_owned()));
                }
            }
            // `namespace_import` (`* as m`): objeto módulo, no un valor;
            // sus usos son `m.x` (atributo) y siguen como hoy.
            _ => {}
        }
    }
}

/// `local` → (`importado`, `especificador`) para los imports estáticos de
/// valor. Con `relativos` van todos (T-RUST-19C: `import {p} from "./x"`
/// enlaza `p` con la `p` de `./x`, y el grafo resuelve el spec contra el
/// archivo en vez de ensanchar al pase global por nombre); sin ellos, solo
/// los no relativos (T-RUST-19B: `@/…`, `react`), los que llevan `path` y
/// `alias`. La resolución contra `paths`/`baseUrl` vive en el grafo, que sí
/// ve la config y los demás archivos.
fn importes_valor(
    nodes: &[Node],
    src: &str,
    relativos: bool,
) -> BTreeMap<String, (String, String)> {
    let mut mapa: BTreeMap<String, (String, String)> = BTreeMap::new();
    for &n in nodes {
        if n.kind() != "import_statement" {
            continue;
        }
        // T-RUST-19AG: el `import type` no enlaza valores (el espacio de
        // tipos vive en `importes_tipo`); aquí no anota nada.
        if es_import_tipo(n) {
            continue;
        }
        let Some(spec) = n
            .child_by_field_name("source")
            .and_then(|s| string_value(s, src))
        else {
            continue;
        };
        if spec.is_empty() || (!relativos && (spec.starts_with("./") || spec.starts_with("../"))) {
            continue;
        }
        let Some(clause) = clausula_import(n) else {
            continue;
        };
        enlaces_de_import(clause, src, &spec, &mut mapa);
    }
    mapa
}

/// T-RUST-19AG: `local` → (`importado`, `especificador`) para los imports
/// solo-tipo (`import type …` por sentencia o `import { type X }` por
/// especificador). El espacio de tipos: un uso de valor nunca resuelve por
/// estos enlaces (un `import type` no trae valores) y un uso en posición de
/// tipo sí (lleva el spec en `path`, relativo o bare como el de valor). El
/// namespace (`* as m`) no anota: el objeto módulo solo-tipo no se usa por
/// nombre pelado en posición de tipo.
fn importes_tipo(nodes: &[Node], src: &str) -> BTreeMap<String, (String, String)> {
    let mut mapa: BTreeMap<String, (String, String)> = BTreeMap::new();
    for &n in nodes {
        if n.kind() != "import_statement" {
            continue;
        }
        let Some(spec) = n
            .child_by_field_name("source")
            .and_then(|s| string_value(s, src))
        else {
            continue;
        };
        if spec.is_empty() {
            continue;
        }
        let sentencia_tipo = es_import_tipo(n);
        let Some(clause) = clausula_import(n) else {
            continue;
        };
        for h in children_of(clause) {
            match h.kind() {
                // `import type D …`: el default viaja como `default`, igual
                // que en la fila de valor.
                "identifier" => {
                    if sentencia_tipo {
                        mapa.entry(text(h, src).to_owned())
                            .or_insert((String::from("default"), spec.clone()));
                    }
                }
                "named_imports" => {
                    for esp in children_of(h) {
                        if esp.kind() != "import_specifier" {
                            continue;
                        }
                        // Con `import type` toda la cláusula es tipo; sin
                        // él, solo el especificador marcado (`type X`).
                        if !sentencia_tipo && !es_spec_tipo(esp) {
                            continue;
                        }
                        let (Some(orig), local) = (
                            esp.child_by_field_name("name"),
                            esp.child_by_field_name("alias"),
                        ) else {
                            continue;
                        };
                        let importado = text(orig, src).to_owned();
                        let local = local
                            .map(|a| text(a, src).to_owned())
                            .unwrap_or_else(|| importado.clone());
                        if local.is_empty() || importado.is_empty() {
                            continue;
                        }
                        mapa.entry(local).or_insert((importado, spec.clone()));
                    }
                }
                _ => {}
            }
        }
    }
    mapa
}

/// T-RUST-19C: nombres declarados dentro de bloques ambientales (`declare
/// global { … }` / `declare module "…" { … }`), un nivel bajo el cuerpo
/// (más `export` intermedio): globales ambientales, visibles hasta desde
/// módulos que nunca los importan. Un `global.d.ts` sin imports no
/// necesita la lista (sus topes ya son ambientales por ser script); el
/// caso que la necesita es el bloque ambiental dentro de un módulo.
fn ambientales(nodes: &[Node], src: &str) -> Vec<String> {
    fn nombre_declarado(n: Node, src: &str) -> Option<String> {
        let (kind, node) = match n.kind() {
            "export_statement" => match n.child_by_field_name("declaration") {
                Some(d) => (d.kind(), d),
                // `export … from "…"`: re-exporta otro archivo, no declara.
                None => return None,
            },
            k => (k, n),
        };
        if declares_kind(kind).is_some() {
            return declared_name(node, src);
        }
        if kind == "variable_declarator" && is_functional(node, src) {
            return declared_name(node, src);
        }
        None
    }
    let mut vistos: BTreeSet<String> = BTreeSet::new();
    for &n in nodes {
        if n.kind() != "ambient_declaration" {
            continue;
        }
        for h in children_of(n) {
            match h.kind() {
                "statement_block" => {
                    for s in children_of(h) {
                        if let Some(nm) = nombre_declarado(s, src) {
                            if !nm.is_empty() {
                                vistos.insert(nm);
                            }
                        }
                    }
                }
                "module" => {
                    // T-RUST-19AG: `declare module "pkg"` aumenta el módulo
                    // citado: sus miembros los declara él, nunca el archivo
                    // (ni símbolo ni ambiente ni export). La forma con
                    // identificador (`declare module Foo`) sí es espacio
                    // local y sigue como hoy.
                    if es_modulo_ajeno(h) {
                        continue;
                    }
                    for b in children_of(h) {
                        if b.kind() != "statement_block" {
                            continue;
                        }
                        for s in children_of(b) {
                            if let Some(nm) = nombre_declarado(s, src) {
                                if !nm.is_empty() {
                                    vistos.insert(nm);
                                }
                            }
                        }
                    }
                }
                _ => {
                    if let Some(nm) = nombre_declarado(h, src) {
                        if !nm.is_empty() {
                            vistos.insert(nm);
                        }
                    }
                }
            }
        }
    }
    vistos.into_iter().collect()
}

/// T-RUST-19C retorno 1: cada `export … from "spec"` del archivo, en orden
/// de walk: `export { orig as exp } from "spec"` → (`exp`, `orig`, `spec`);
/// `export * from "spec"` → (`*`, `*`, `spec`); `export * as ns from
/// "spec"` → (`ns`, `*`, `spec`). `export { default as Y }` y
/// `export { default }` viajan con `imported == "default"`, igual que la
/// fila de imports.
///
/// T-RUST-19HE: sin `source`, un nombre exportado que liga un `import` del
/// archivo emite la misma fila; declarado o no importado no está en el
/// mapa y sigue siendo local. Un namespace (`import * as ns`) queda fuera:
/// su fila haría de `const c = ns.crea()` un uso de todo el módulo.
fn reexportaciones(
    nodes: &[Node],
    src: &str,
    enlazados: &BTreeMap<String, (String, String)>,
) -> Vec<Reexport> {
    // Fila (`exported`, importado, spec) si `local` lo liga un import de
    // `enlazados` (valor, default o solo-tipo).
    let fila_de =
        |out: &mut Vec<Reexport>, exported: String, local: &str| {
            if let Some((imported, spec)) = enlazados.get(local) {
                let fila =
                    Reexport { exported, imported: imported.clone(), spec: spec.clone() };
                if !out.contains(&fila) {
                    out.push(fila);
                }
            }
        };
    let mut out: Vec<Reexport> = Vec::new();
    for &n in nodes {
        if n.kind() != "export_statement" {
            continue;
        }
        let Some(fuente) = n.child_by_field_name("source") else {
            // Sin `source`: `export default X` (token `default`, el local
            // de `default_exported_name`) o `export { local as exp }`.
            if children_of(n).iter().any(|h| !h.is_named() && h.kind() == "default") {
                if let Some(local) = default_exported_name(n, src) {
                    fila_de(&mut out, "default".to_owned(), &local);
                }
                continue;
            }
            for h in children_of(n) {
                if h.kind() != "export_clause" {
                    continue;
                }
                for esp in children_of(h) {
                    if esp.kind() != "export_specifier" {
                        continue;
                    }
                    let Some(local) = esp
                        .child_by_field_name("name")
                        .map(|x| text(x, src).to_owned())
                        .filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    let exp = esp
                        .child_by_field_name("alias")
                        .map(|a| text(a, src).to_owned())
                        .unwrap_or_else(|| local.clone());
                    if !exp.is_empty() {
                        fila_de(&mut out, exp, &local);
                    }
                }
            }
            continue;
        };
        let Some(spec) = string_value(fuente, src) else {
            continue;
        };
        if spec.is_empty() {
            continue;
        }
        let hijos = children_of(n);
        // `export * as ns from "…"`: el hijo `namespace_export` trae el `ns`.
        let mut espacio: Option<String> = None;
        for h in &hijos {
            if h.kind() == "namespace_export" {
                for h2 in children_of(*h) {
                    if h2.kind() == "identifier" {
                        let ns = text(h2, src).to_owned();
                        if !ns.is_empty() {
                            espacio = Some(ns);
                        }
                    }
                }
            }
        }
        if let Some(ns) = espacio {
            out.push(Reexport {
                exported: ns,
                imported: "*".to_owned(),
                spec: spec.clone(),
            });
            continue;
        }
        // `export { a, b as c } from "…"`: cada specifier aporta
        // (exportado, original).
        let mut explicitos: Vec<Reexport> = Vec::new();
        for h in &hijos {
            if h.kind() != "export_clause" {
                continue;
            }
            for esp in children_of(*h) {
                if esp.kind() != "export_specifier" {
                    continue;
                }
                let Some(orig) = esp
                    .child_by_field_name("name")
                    .map(|x| text(x, src).to_owned())
                else {
                    continue;
                };
                if orig.is_empty() {
                    continue;
                }
                let exp = esp
                    .child_by_field_name("alias")
                    .map(|a| text(a, src).to_owned())
                    .unwrap_or_else(|| orig.clone());
                if exp.is_empty() {
                    continue;
                }
                explicitos.push(Reexport {
                    exported: exp,
                    imported: orig,
                    spec: spec.clone(),
                });
            }
        }
        if !explicitos.is_empty() {
            out.extend(explicitos);
            continue;
        }
        // `export * from "…"`: estrella pelada (todos los nombrados, nunca
        // default).
        if hijos.iter().any(|h| h.kind() == "*") {
            out.push(Reexport {
                exported: "*".to_owned(),
                imported: "*".to_owned(),
                spec: spec.clone(),
            });
        }
    }
    out
}

/// T-RUST-18M: `import("<literal>")` call? Returns the literal when the call
/// has exactly one argument and it is a plain string literal.
/// T-RUST-19J retorno 3, punto D: también valen los no relativos (`@/…`,
/// pelados): el grafo los resuelve por tsconfig y sin calce no hay arista
/// (fail-closed, como el estático no relativo de 19B). Un identificador,
/// una plantilla o la concatenación no son un uso resoluble de módulo:
/// sin literal no hay sitio (un `import()` no literal no revive nada).
fn dynamic_import_literal(node: Node, src: &str) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let f = node.child_by_field_name("function")?;
    if f.kind() != "import" {
        return None;
    }
    let args = node.child_by_field_name("arguments")?;
    let mut paseo = args.walk();
    let mut named = args.named_children(&mut paseo);
    let unico = match (named.next(), named.next()) {
        (Some(solo), None) => solo,
        _ => return None,
    };
    if unico.kind() != "string" {
        return None;
    }
    let t = text(unico, src);
    let lit = t
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| t.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))?;
    if lit.is_empty() {
        None
    } else {
        Some(lit.to_owned())
    }
}

/// T-RUST-18M: the name this `export_statement` default-exports, if any.
/// Covered forms: `export default function F` / `class C` / `interface I`
/// (the anonymous `default` token plus a named declaration); `export default
/// F;` (the token plus an identifier value); `export { F as default };` (no
/// token, the alias spells `default`). Anonymous defaults (`export default
/// () => …`), plain exports and re-exports from another file (`export … from
/// "…"`: the name lives elsewhere) yield nothing.
fn default_exported_name(node: Node, src: &str) -> Option<String> {
    if node.kind() != "export_statement" {
        return None;
    }
    // `export … from "…"` re-exports another file's names, never this one's.
    if node.child_by_field_name("source").is_some() {
        return None;
    }
    let mut without_token: Option<String> = None;
    for k in children_of(node) {
        if !k.is_named() {
            if k.kind() == "default" {
                if let Some(d) = node.child_by_field_name("declaration") {
                    return d
                        .child_by_field_name("name")
                        .map(|n| text(n, src).to_owned())
                        .filter(|s| !s.is_empty());
                }
                if let Some(v) = node.child_by_field_name("value") {
                    if v.kind() == "identifier" {
                        let t = text(v, src).to_owned();
                        return Some(t).filter(|s| !s.is_empty());
                    }
                    return None;
                }
                return None;
            }
            continue;
        }
        if k.kind() == "export_clause" {
            for h in children_of(k) {
                if h.kind() == "export_specifier"
                    && h.child_by_field_name("alias")
                        .is_some_and(|a| text(a, src) == "default")
                    && without_token.is_none()
                {
                    without_token = h
                        .child_by_field_name("name")
                        .map(|n| text(n, src).to_owned())
                        .filter(|s| !s.is_empty());
                }
            }
        }
    }
    without_token
}

/// T-RUST-19FF (punto 3): pares (exportado, local) de esta
/// `export_statement` sin `source`: `export { a as b }` → (`b`, `a`).
/// El alias `default` no entra (vive en `default_exports`, igual que en
/// [`named_exported_names`]); sin alias no hay par (el nombre exportado
/// ya es el local). Guardas espejo de `named_exported_names`.
fn export_aliases_de(node: Node, src: &str) -> Vec<(String, String)> {
    if node.kind() != "export_statement" {
        return Vec::new();
    }
    if node.child_by_field_name("source").is_some() {
        return Vec::new();
    }
    if children_of(node)
        .iter()
        .any(|k| !k.is_named() && k.kind() == "default")
    {
        return Vec::new();
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for h in children_of(node) {
        if !h.is_named() || h.kind() != "export_clause" {
            continue;
        }
        for spec in children_of(h) {
            if spec.kind() != "export_specifier" {
                continue;
            }
            let Some(local) = spec
                .child_by_field_name("name")
                .map(|nm| text(nm, src).to_owned())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(alias) = spec
                .child_by_field_name("alias")
                .map(|a| text(a, src).to_owned())
                .filter(|s| !s.is_empty() && s != "default" && *s != local)
            else {
                continue;
            };
            if !out.iter().any(|(exp, _)| exp == &alias) {
                out.push((alias, local));
            }
        }
    }
    out
}

/// T-RUST-18T (retorno M-474): the names this `export_statement` exports BY
/// NAME — never the default: `export function F`, `export const F = …`,
/// `export { F }`, `export { F as G }` (the LOCAL name `F`, the one declared
/// — or not — in this file). `export default …` keeps living in
/// `default_exports` (T-RUST-18M) and re-exports from another file
/// (`export … from "…"`: the name lives elsewhere) yield nothing. Only
/// DIRECT declarations count: a nested function inside an exported body is
/// not exported by its container.
fn named_exported_names(node: Node, src: &str) -> Vec<String> {
    if node.kind() != "export_statement" {
        return Vec::new();
    }
    // `export … from "…"` re-exports another file's names, never this one's.
    if node.child_by_field_name("source").is_some() {
        return Vec::new();
    }
    // Con token `default` manda la fila default (`default_exports`):
    // aquí no se registra nada.
    if children_of(node)
        .iter()
        .any(|k| !k.is_named() && k.kind() == "default")
    {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let push = |nm: String, out: &mut Vec<String>| {
        if !nm.is_empty() && !out.contains(&nm) {
            out.push(nm);
        }
    };
    for h in children_of(node) {
        if !h.is_named() {
            continue;
        }
        if h.kind() == "export_clause" {
            for spec in children_of(h) {
                if spec.kind() == "export_specifier" {
                    // `export { F as default }` es default (vive en
                    // `default_exports`): aquí no se registra.
                    let is_default_alias = spec
                        .child_by_field_name("alias")
                        .is_some_and(|a| text(a, src) == "default");
                    if !is_default_alias {
                        if let Some(nm) = spec.child_by_field_name("name") {
                            push(text(nm, src).to_owned(), &mut out);
                        }
                    }
                }
            }
        } else if declares_kind(h.kind()).is_some() {
            if let Some(nm) = declared_name(h, src) {
                push(nm, &mut out);
            }
        } else if h.kind() == "lexical_declaration" {
            for decl in children_of(h) {
                if decl.kind() == "variable_declarator" && is_functional(decl, src) {
                    if let Some(nm) = declared_name(decl, src) {
                        push(nm, &mut out);
                    }
                }
            }
        }
    }
    out
}

/// T-RUST-18M: the object pattern receiving this `import()` call's result, if
/// it is the simple one (`const { A } = await import("./x")` → the pattern).
/// Only one transparent wrapper is unwrapped (`await`); anything else — no
/// declarator, a non-pattern name, a nested pattern — is not the simple
/// pattern and yields nothing.
fn import_result_pattern(call: Node) -> Option<Node> {
    let via_await = call
        .parent()
        .filter(|p| p.kind() == "await_expression")
        .unwrap_or(call);
    let decl = via_await.parent()?;
    if decl.kind() != "variable_declarator" {
        return None;
    }
    let value = decl.child_by_field_name("value")?;
    if value != via_await {
        return None;
    }
    let name = decl.child_by_field_name("name")?;
    (name.kind() == "object_pattern").then_some(name)
}

/// T-RUST-19EX: el patrón del objeto que recibe el primer parámetro de una
/// función (`arrow_function` con o sin paréntesis, `function_expression`):
/// el identificador pelado, el `object_pattern` de la desestructuración o
/// nada (sin parámetro, o un `...rest`, que no es el módulo).
fn patron_de_parametros(cb: Node) -> Option<Node> {
    let params = cb
        .child_by_field_name("parameter")
        .or_else(|| cb.child_by_field_name("parameters"))?;
    match params.kind() {
        "identifier" | "object_pattern" => Some(params),
        "formal_parameters" => {
            for h in children_of(params) {
                match h.kind() {
                    "required_parameter" | "optional_parameter" => {
                        return h.child_by_field_name("pattern");
                    }
                    "identifier" | "object_pattern" => return Some(h),
                    // Un `...rest` como primer parámetro no es el módulo.
                    "rest_pattern" => return None,
                    _ => {}
                }
            }
            None
        }
        _ => None,
    }
}

/// T-RUST-19EX: nombres que ligan los parámetros de una función (el mismo
/// recorrido de patrones de `names_of_pattern`, para la sombra de `m`).
fn nombres_ligados_de_funcion(f: Node, src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Some(params) = f
        .child_by_field_name("parameter")
        .or_else(|| f.child_by_field_name("parameters"))
    else {
        return out;
    };
    if params.kind() == "formal_parameters" {
        for h in children_of(params) {
            match h.kind() {
                "required_parameter" | "optional_parameter" => {
                    if let Some(pat) = h.child_by_field_name("pattern") {
                        out.extend(names_of_pattern(pat, src));
                    }
                }
                "rest_pattern" => {
                    for c in children_of(h) {
                        out.extend(names_of_pattern(c, src));
                    }
                }
                _ => out.extend(names_of_pattern(h, src)),
            }
        }
    } else {
        out.extend(names_of_pattern(params, src));
    }
    out
}

/// T-RUST-19EX: `true` cuando el cuerpo de `raiz` (sin entrar a funciones
/// anidadas: abren su propio ámbito) declara `nombre` (declarador de
/// variable o declaración con nombre): ese `nombre` sombreado ya no es el
/// parámetro del callback. Es conservador a propósito: un `const m` en un
/// bloque interno tapa también los usos fuera del bloque, nunca al revés.
fn declara_nombre_en_cuerpo(raiz: Node, nombre: &str, src: &str) -> bool {
    let mut pila: Vec<Node> = children_of(raiz);
    while let Some(n) = pila.pop() {
        if n.kind() == "variable_declarator" {
            if let Some(pat) = n.child_by_field_name("name") {
                if names_of_pattern(pat, src).contains(nombre) {
                    return true;
                }
            }
        }
        if declares_kind(n.kind()).is_some()
            && declared_name(n, src).as_deref() == Some(nombre)
        {
            return true;
        }
        if opens_other_scope(n.kind()) {
            continue;
        }
        pila.extend(children_of(n));
    }
    false
}

/// T-RUST-19EX: recoge los `param.X` dentro del callback `cb` que sí nombran
/// al módulo (sin sombra intermedia: parámetro de una función anidada,
/// declaración en el cuerpo, `catch` o `for-in/of` que liguen `param`). Cada
/// uso deja el nombre del export, el nodo del miembro, si es llamada, y los
/// ids del objeto y la propiedad cuyo sitio genérico queda suprimido.
fn recoge_miembros_del_modulo<'a>(
    cb: Node<'a>,
    param: &str,
    src: &str,
    usos: &mut Vec<(String, Node<'a>, bool)>,
    suprimir: &mut Vec<usize>,
) {
    let tapado_inicial = declara_nombre_en_cuerpo(cb, param, src);
    // (nodo, tapado, es_la_raiz): la raíz es el propio callback, cuyo
    // parámetro es el módulo buscado, no una sombra.
    let mut pila: Vec<(Node, bool, bool)> = vec![(cb, tapado_inicial, true)];
    while let Some((n, tapado, es_raiz)) = pila.pop() {
        let mut tapado = tapado;
        if !es_raiz {
            if opens_other_scope(n.kind())
                && (nombres_ligados_de_funcion(n, src).contains(param)
                    || declara_nombre_en_cuerpo(n, param, src))
            {
                tapado = true;
            } else if n.kind() == "catch_clause" {
                if let Some(pat) = n.child_by_field_name("parameter") {
                    if names_of_pattern(pat, src).contains(param) {
                        tapado = true;
                    }
                }
            } else if n.kind() == "for_in_statement" {
                if let Some(pat) = n.child_by_field_name("left") {
                    if names_of_pattern(pat, src).contains(param) {
                        tapado = true;
                    }
                }
            }
        }
        if !tapado && n.kind() == "member_expression" {
            if let Some(obj) = n.child_by_field_name("object") {
                if obj.kind() == "identifier" && text(obj, src) == param {
                    if let Some(prop) = n.child_by_field_name("property") {
                        if prop.kind() == "property_identifier" {
                            let nombre = text(prop, src).to_owned();
                            if !nombre.is_empty() {
                                let es_llamada = n.parent().is_some_and(|p| {
                                    matches!(p.kind(), "call_expression" | "new_expression")
                                        && p.child_by_field_name("function")
                                            .is_some_and(|f| f.id() == n.id())
                                });
                                usos.push((nombre, n, es_llamada));
                                suprimir.push(obj.id());
                                suprimir.push(prop.id());
                            }
                        }
                    }
                }
            }
        }
        for h in children_of(n).into_iter().rev() {
            pila.push((h, tapado, false));
        }
    }
}

/// T-RUST-19EX: entradas de un patrón de objeto de parámetro: el nombre
/// exportado y el nodo de la entrada (`{ X }`, `{ X: Y }`, `{ X = … }`). Un
/// `...rest` no nombra ningún export.
fn entradas_patron_objeto<'a>(
    patron: Node<'a>,
    src: &str,
    out: &mut Vec<(String, Node<'a>)>,
) {
    match patron.kind() {
        "shorthand_property_identifier_pattern" => {
            let nombre = text(patron, src).to_owned();
            if !nombre.is_empty() {
                out.push((nombre, patron));
            }
        }
        "pair_pattern" => {
            if let Some(k) = patron.child_by_field_name("key") {
                let nombre = if k.kind() == "string" {
                    string_value(k, src).unwrap_or_default()
                } else {
                    text(k, src).to_owned()
                };
                if !nombre.is_empty() {
                    out.push((nombre, k));
                }
            }
        }
        "assignment_pattern" | "object_assignment_pattern" => {
            if let Some(izq) = patron.child_by_field_name("left") {
                entradas_patron_objeto(izq, src, out);
            }
        }
        "object_pattern" => {
            for h in children_of(patron) {
                entradas_patron_objeto(h, src, out);
            }
        }
        _ => {}
    }
}

/// T-RUST-19EX: usos firmes de `import("<literal>").then(cb)` — el patrón de
/// `dynamic()`/`lazy()` de Next y React, también pelado. Con `m` como primer
/// parámetro, cada `m.X` del callback nombra el export `X` del módulo del
/// literal (formas `m.X`, `({ default: m.X })` y el cuerpo con `return`);
/// con `({ X }) => …`, la propia entrada del patrón lo nombra. Devuelve el
/// literal, los usos (nombre, nodo, es_llamada) y los ids de los nodos cuyo
/// sitio genérico por nombre queda suprimido. Sin literal, sin `.then`
/// directo sobre el `import()`, o con otro primer argumento del callback:
/// nada (como hoy).
fn usos_import_then<'a>(
    call: Node<'a>,
    src: &str,
) -> Option<(String, Vec<(String, Node<'a>, bool)>, Vec<usize>)> {
    if call.kind() != "call_expression" {
        return None;
    }
    let f = call.child_by_field_name("function")?;
    if f.kind() != "member_expression" {
        return None;
    }
    let prop = f.child_by_field_name("property")?;
    if text(prop, src) != "then" {
        return None;
    }
    let objeto = f.child_by_field_name("object")?;
    let lit = dynamic_import_literal(objeto, src)?;
    let args = call.child_by_field_name("arguments")?;
    let cb = args.named_child(0)?;
    if !matches!(
        cb.kind(),
        "arrow_function" | "function_expression" | "function"
    ) {
        return None;
    }
    let patron = patron_de_parametros(cb)?;
    let mut usos: Vec<(String, Node, bool)> = Vec::new();
    let mut suprimir: Vec<usize> = Vec::new();
    if patron.kind() == "identifier" {
        let param = text(patron, src).to_owned();
        if param.is_empty() {
            return None;
        }
        recoge_miembros_del_modulo(cb, &param, src, &mut usos, &mut suprimir);
    } else if patron.kind() == "object_pattern" {
        let mut entradas: Vec<(String, Node)> = Vec::new();
        entradas_patron_objeto(patron, src, &mut entradas);
        for (nombre, nodo) in entradas {
            usos.push((nombre, nodo, false));
        }
    }
    Some((lit, usos, suprimir))
}

/// `ts.py:_reach_of`.
fn reach_of<'a>(node: Node<'a>) -> Node<'a> {
    if node.kind() == "variable_declarator" {
        if let Some(v) = node.child_by_field_name("value") {
            if opens_other_scope(v.kind()) {
                return v;
            }
        }
    }
    node
}

/// `ts.py:_names_of_pattern`, sin los valores por defecto: un
/// identificador en la parte derecha de un valor por defecto (`{ g = h }`,
/// `[p = q]`, `(x = y)`, `mk({ a })`) es un USO, no un nombre ligado.
/// El árbol lo marca con `assignment_pattern` / `object_assignment_pattern`
/// (`left` ligado, `right` valor): aquí solo se desciende al `left` y la
/// `right` nunca aporta ligados. T-RUST-19AP: antes la `right` entraba al
/// `walk` y `h`/`mk` salían como locales, así que el recorte por alcance
/// del grafo tragaba la arista y el símbolo moría en falso.
fn names_of_pattern(node: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    nombres_patron(node, src, &mut out);
    out
}

/// Recolector de `names_of_pattern`: como el `walk` plano pero podando la
/// `right` de los patrones de asignación.
fn nombres_patron(node: Node, src: &str, out: &mut BTreeSet<String>) {
    match node.kind() {
        "assignment_pattern" | "object_assignment_pattern" => {
            if let Some(izq) = node.child_by_field_name("left") {
                nombres_patron(izq, src, out);
            }
            return;
        }
        "identifier" | "shorthand_property_identifier_pattern" => {
            out.insert(text(node, src).to_owned());
            return;
        }
        _ => {}
    }
    for h in children_of(node) {
        nombres_patron(h, src, out);
    }
}

/// `ts.py:_ts_bound`.
fn ts_bound(root: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let mut stack: Vec<Node> = children_of(root);
    while let Some(n) = stack.pop() {
        if opens_other_scope(n.kind()) {
            continue;
        }
        if n.kind() == "variable_declarator" && is_functional(n, src) {
            stack.extend(children_of(n));
            continue;
        }
        if let Some(field) = ligan_field(n.kind()) {
            if let Some(target) = n.child_by_field_name(field) {
                out.extend(names_of_pattern(target, src));
            }
        }
        stack.extend(children_of(n));
    }
    out
}

/// `ts.py:_shape`: nested node types down to a fixed depth. Only kinds —
/// never text — so identifiers, literals and types are erased and two
/// functions with the same shape produce the same string. Without the cap
/// two long different functions share a prefix and the hash stops
/// discriminating. Every named child counts (comments included): the
/// oracle walks `n.children` with the same `is_named` filter, so a file
/// that only adds a comment has a different skeleton on both sides.
fn ts_shape(node: Node, depth: u8) -> String {
    if depth >= 3 || !node.is_named() {
        return node.kind().to_owned();
    }
    let kids: Vec<Node> = children_of(node)
        .into_iter()
        .filter(|c| c.is_named())
        .collect();
    if kids.is_empty() {
        node.kind().to_owned()
    } else {
        format!(
            "{}({})",
            node.kind(),
            kids.iter()
                .map(|c| ts_shape(*c, depth + 1))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

/// The body holding a function symbol's statements: the `body` field
/// itself, or — for `const f = () => …` — the arrow's body behind `value`
/// (`ts.py:skeleton`'s `_VARIABLE_DECL` hop, the same one `_reach_of`
/// takes for the scope). T-RUST-19J retorno 2: para
/// `const f = envoltorio(async () => …)` (React `cache`, `unstable_cache`
/// u otro envoltorio de `_WRAP_FUNCTION`) el cuerpo que cuenta es el de
/// la función pasada como primer argumento: el `call_expression` no trae
/// `body` y sin este salto la vista no entra a la función.
fn ts_body(node: Node) -> Option<Node> {
    if let Some(body) = node.child_by_field_name("body") {
        return Some(body);
    }
    if node.kind() == "variable_declarator" {
        if let Some(value) = node.child_by_field_name("value") {
            if let Some(body) = value.child_by_field_name("body") {
                return Some(body);
            }
            if value.kind() == "call_expression" {
                if let Some(args) = value.child_by_field_name("arguments") {
                    if let Some(primero) = args.named_child(0) {
                        if matches!(
                            primero.kind(),
                            "arrow_function" | "function_expression" | "function"
                        ) {
                            return primero.child_by_field_name("body");
                        }
                    }
                }
            }
        }
    }
    None
}

/// `ts.py:skeleton` (transport half): the `|`-joined shapes of the body's
/// top-level statements. `None` without a body; `Some("")` for an empty
/// body (falsy downstream, like the join of no pieces). The
/// minimum-statements rule is the consumer's (`duplicate_entries`
/// counts the same `|`-separated rows), so the transport carries no
/// minimum — exactly like the Rust row (T-RUST-04S).
fn ts_skeleton(node: Node) -> Option<String> {
    let body = ts_body(node)?;
    Some(
        children_of(body)
            .into_iter()
            .filter(|c| c.is_named())
            .map(|s| ts_shape(s, 0))
            .collect::<Vec<_>>()
            .join("|"),
    )
}

/// T-RUST-19H (parte 1 de 3 de la vista `--latency`): esperas por
/// función, límites `<Suspense>` y directiva del archivo. Solo estructura,
/// sin ejecutar nada: cada `await` del cuerpo con su línea, la llamada
/// esperada (el texto de la función, como hoy se resuelve), las variables
/// que define (`const x = await …`) y las que lee en sus argumentos.
/// `Promise.all` / `Promise.allSettled` es un solo paso con sus hijas.
///
/// Límites conocidos: métodos de clase y flechas sin declarador no son
/// símbolos (precedente de `skeletons`, que filtra `kind == "function"`),
/// así que sus esperas no salen; un `await` no-llamada (`await x`) lleva
/// `callee` vacío y lee todo su operando; ligaduras dentro de patrones
/// anidados en los argumentos cuentan como uso (solo se excluye la
/// posición directa de ligado).
fn desnuda_parens(mut n: Node) -> Node {
    loop {
        if n.kind() != "parenthesized_expression" {
            return n;
        }
        match n.named_child(0) {
            Some(h) => n = h,
            None => return n,
        }
    }
}

/// T-RUST-19H: operando del `await` sin paréntesis (`await (f())` → `f()`).
fn operando_await(n: Node) -> Option<Node> {
    if n.kind() != "await_expression" {
        return None;
    }
    n.named_child(0).map(desnuda_parens)
}

/// T-RUST-19H: callee como hoy se resuelve — el texto de la función
/// llamada (`fetch`, `api.get`, `Promise.all`); `None` si lo esperado no
/// es una llamada.
fn callee_de(n: Node, src: &str) -> Option<String> {
    if n.kind() != "call_expression" {
        return None;
    }
    n.child_by_field_name("function")
        .map(|f| text(f, src).to_owned())
        .filter(|s| !s.is_empty())
}

/// T-RUST-19H: ¿llamada de agrupación en paralelo?
fn es_paralelo(callee: &str) -> bool {
    matches!(callee, "Promise.all" | "Promise.allSettled")
}

/// T-RUST-19H: hijas del paso paralelo — el callee de cada elemento del
/// arreglo literal (el texto del elemento si no es llamada); `[]` cuando
/// el argumento no es un arreglo literal (`Promise.all(xs)`).
fn hijas_paralelo(llamada: Node, src: &str) -> Vec<String> {
    let Some(args) = llamada.child_by_field_name("arguments") else {
        return Vec::new();
    };
    let mut paseo = args.walk();
    let elems: Vec<Node> = args.named_children(&mut paseo).collect();
    if elems.len() != 1 {
        return Vec::new();
    }
    let cuerpo = desnuda_parens(elems[0]);
    if cuerpo.kind() != "array" {
        return Vec::new();
    }
    let mut paseo2 = cuerpo.walk();
    cuerpo
        .named_children(&mut paseo2)
        .map(|e| {
            let e = desnuda_parens(e);
            callee_de(e, src).unwrap_or_else(|| text(e, src).to_owned())
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// T-RUST-19J: literales de cadena bajo el operando del `await` (los
/// argumentos con los que la costura se alcanza), en orden de aparición
/// y sin duplicados. Solo `string` planas (`"x"`, `'x'`); plantillas
/// aportan su prefijo estático (el texto antes del primer `${}`, como
/// `/api/a?f=` en `` `/api/a?f=${f}` ``) para que dos URLs distintas no se
/// junten en la misma costura (retorno 1, punto D). Números e
/// identificadores no cuentan. Las rutas de `import` tampoco
/// (`await import("./x")` nombra un archivo, no una costura).
fn literales_de(operando: Node, src: &str) -> Vec<String> {
    let mut vistos = BTreeSet::new();
    let mut out = Vec::new();
    for n in crate::walk_nodes(operando) {
        // La plantilla se lee una vez (su prefijo); sus fragmentos no
        // cuentan por separado y la fuente de `import()` tampoco.
        if n.kind() == "template_string" {
            if es_ruta_import(n) {
                continue;
            }
            if let Some(pref) = prefijo_plantilla(n, src) {
                if !pref.is_empty() && vistos.insert(pref.clone()) {
                    out.push(pref);
                }
            }
            continue;
        }
        if n.kind() == "string_fragment" {
            continue;
        }
        if n.kind() != "string" || es_ruta_import(n) {
            continue;
        }
        if let Some(v) = string_value(n, src) {
            if !v.is_empty() && vistos.insert(v.clone()) {
                out.push(v);
            }
        }
    }
    out
}

/// Prefijo estático de una plantilla: el texto antes del primer `${}`
/// (el primer `string_fragment` hijo). `None` si empieza interpolando.
fn prefijo_plantilla(nodo: Node, src: &str) -> Option<String> {
    let mut paseo = nodo.walk();
    for h in nodo.named_children(&mut paseo) {
        if h.kind() == "string_fragment" {
            let t: String = src[h.byte_range()].to_owned();
            return Some(t);
        }
        // Solo el primer fragmento cuenta: lo que sigue al primer
        // `${…}` ya no distingue la URL.
        if h.kind() == "template_substitution" {
            return None;
        }
    }
    None
}

/// T-RUST-19H: `true` cuando el identificador está en posición de ligado
/// directa (nombre declarado, `name` de un declarador, patrón de un
/// parámetro): declara, no lee.
fn es_ligado(n: Node) -> bool {
    let Some(p) = n.parent() else {
        return false;
    };
    if declares_kind(p.kind()).is_some() {
        return true;
    }
    if p.kind() == "variable_declarator" {
        return p.child_by_field_name("name").is_some_and(|nm| nm == n);
    }
    if p.kind() == "required_parameter" || p.kind() == "optional_parameter" {
        return p.child_by_field_name("pattern").is_some_and(|pat| pat == n);
    }
    false
}

/// T-RUST-19H: identificadores leídos bajo `raiz` (orden de walk, sin
/// duplicados): `identifier` no ligados más los
/// `shorthand_property_identifier` (siempre lectura).
fn usos_de(raiz: Node, src: &str) -> Vec<String> {
    let mut vistos = BTreeSet::new();
    let mut out = Vec::new();
    for n in crate::walk_nodes(raiz) {
        let lee = n.kind() == "shorthand_property_identifier"
            || (n.kind() == "identifier" && !es_ligado(n));
        if lee {
            let t = text(n, src).to_owned();
            if !t.is_empty() && vistos.insert(t.clone()) {
                out.push(t);
            }
        }
    }
    out
}

/// T-RUST-19H: variables que el `await` define — el patrón del
/// `variable_declarator` cuyo valor lo contiene (`const x = await …`,
/// `const [a, b] = await Promise.all(…)`); `[]` sin declarador
/// (`x = await …`, `return await …`).
fn defines_de(await_n: Node, src: &str) -> Vec<String> {
    let mut cur = await_n;
    while let Some(p) = cur.parent() {
        if p.kind() == "variable_declarator" {
            let dentro_valor = p.child_by_field_name("value").is_some_and(|v| {
                v.start_byte() <= await_n.start_byte() && await_n.end_byte() <= v.end_byte()
            });
            if !dentro_valor {
                return Vec::new();
            }
            return p
                .child_by_field_name("name")
                .map(|nm| names_of_pattern(nm, src).into_iter().collect())
                .unwrap_or_default();
        }
        if opens_other_scope(p.kind())
            || p.kind() == "program"
            || p.kind() == "statement_block"
            || p.kind().ends_with("_statement")
        {
            return Vec::new();
        }
        cur = p;
    }
    Vec::new()
}

/// T-RUST-19H: pasos de `await` del cuerpo, en orden de aparición, sin
/// entrar a funciones anidadas (sus esperas son de su propio símbolo o
/// de ninguno). El `await` anidado en el operando de otro
/// (`await f(await g())`) sí es del mismo cuerpo: el orden por posición
/// lo deja donde aparece.
fn pasos_await(cuerpo: Node, src: &str) -> Vec<AwaitStep> {
    let mut espera: Vec<Node> = Vec::new();
    let mut pila: Vec<Node> = children_of(cuerpo).into_iter().rev().collect();
    while let Some(n) = pila.pop() {
        if n.kind() == "await_expression" {
            espera.push(n);
        }
        // Las funciones anidadas abren ámbito propio: no se desciende.
        // El `await` no abre, así que su operando sí se recorre.
        if opens_other_scope(n.kind()) {
            continue;
        }
        pila.extend(children_of(n).into_iter().rev());
    }
    espera.sort_by_key(|n| (n.start_position().row, n.start_position().column));
    espera
        .iter()
        .map(|&a| {
            let linea = (a.start_position().row + 1) as u32;
            let operando = operando_await(a);
            let llamada = operando.filter(|o| o.kind() == "call_expression");
            let (callee, usos, hijas) = match llamada {
                Some(l) => {
                    let nombre = callee_de(l, src).unwrap_or_default();
                    let leidos = l
                        .child_by_field_name("arguments")
                        .map(|args| usos_de(args, src))
                        .unwrap_or_default();
                    let hijas = if es_paralelo(&nombre) {
                        hijas_paralelo(l, src)
                    } else {
                        Vec::new()
                    };
                    (nombre, leidos, hijas)
                }
                None => (
                    String::new(),
                    operando.map(|o| usos_de(o, src)).unwrap_or_default(),
                    Vec::new(),
                ),
            };
            // T-RUST-19J: literales del operando completo (incluye la
            // cadena intermedia `supabase.from("t").select(…)`).
            let literales = operando.map(|o| literales_de(o, src)).unwrap_or_default();
            AwaitStep {
                line: linea,
                callee,
                defines: defines_de(a, src),
                uses: usos,
                parallel: hijas,
                literals: literales,
            }
        })
        .collect()
}

/// T-RUST-19H: esperas por función (`kind == "function"` con al menos un
/// `await`), ordenadas por `(línea, nombre)` como `locales`.
fn esperas_por_funcion(
    symbols: &[SymbolFact],
    por_nodo: &BTreeMap<(u32, String), Node>,
    src: &str,
) -> Vec<FunctionWaits> {
    let mut out: Vec<FunctionWaits> = Vec::new();
    for s in symbols {
        if s.kind != "function" {
            continue;
        }
        let pasos = por_nodo
            .get(&(s.line, s.name.clone()))
            .and_then(|&n| ts_body(n))
            .map(|c| pasos_await(c, src))
            .unwrap_or_default();
        if !pasos.is_empty() {
            out.push(FunctionWaits {
                line: s.line,
                name: s.name.clone(),
                steps: pasos,
            });
        }
    }
    out.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));
    out
}

/// T-RUST-19H: último segmento del nombre (`React.Suspense` → `Suspense`).
fn ultimo_segmento(nombre: &str) -> &str {
    nombre.rsplit('.').next().unwrap_or(nombre)
}

/// T-RUST-19H: ¿nombra un componente (etiqueta capitalizada)? Las
/// minúsculas (`div`) son intrínsecos, no componentes.
fn es_componente(etiqueta: &str) -> bool {
    ultimo_segmento(etiqueta)
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_uppercase())
}

/// T-RUST-19H: límites `<Suspense>` en orden de walk, con los componentes
/// que envuelven (descendientes, sin duplicados; un `<Suspense>` anidado
/// sale como hijo más y su contenido vive en su propia fila). Recibe los
/// candidatos ya recogidos en el walk principal: solo los bordes reales
/// caminan su subárbol.
fn limites_suspense(candidatos: &[Node], src: &str) -> Vec<SuspenseBoundary> {
    let mut out: Vec<SuspenseBoundary> = Vec::new();
    for &n in candidatos {
        let (apertura, auto) = match n.kind() {
            "jsx_element" => match children_of(n)
                .into_iter()
                .find(|h| h.kind() == "jsx_opening_element")
            {
                Some(a) => (a, false),
                None => continue,
            },
            "jsx_self_closing_element" => (n, true),
            _ => continue,
        };
        let es_borde = apertura
            .child_by_field_name("name")
            .is_some_and(|nm| ultimo_segmento(text(nm, src)) == "Suspense");
        if !es_borde {
            continue;
        }
        let mut hijos: Vec<String> = Vec::new();
        if !auto {
            for d in crate::walk_nodes(n) {
                if d == n || d == apertura {
                    continue;
                }
                if d.kind() == "jsx_opening_element" || d.kind() == "jsx_self_closing_element" {
                    if let Some(nm) = d.child_by_field_name("name") {
                        let t = text(nm, src).to_owned();
                        if !t.is_empty() && es_componente(&t) && !hijos.contains(&t) {
                            hijos.push(t);
                        }
                    }
                }
            }
        }
        out.push(SuspenseBoundary {
            line: (n.start_position().row + 1) as u32,
            children: hijos,
        });
    }
    out
}

/// T-RUST-19H: directiva del archivo — `"use client"` / `"use server"`
/// cuando el prólogo la trae (tras otras cadenas también vale, tras un
/// comentario inicial también); `""` ausente, no inventada.
fn directiva(raiz: Node, src: &str) -> String {
    let mut out = String::new();
    for h in children_of(raiz) {
        if h.kind() == "comment" {
            continue;
        }
        if h.kind() != "expression_statement" {
            break;
        }
        let nombrados: Vec<Node> = children_of(h)
            .into_iter()
            .filter(|c| c.is_named())
            .collect();
        if nombrados.len() != 1 || nombrados[0].kind() != "string" {
            break;
        }
        if let Some(v) = string_value(nombrados[0], src) {
            if out.is_empty() && (v == "use client" || v == "use server") {
                out = v;
            }
            continue;
        }
        break;
    }
    out
}

/// T-RUST-19EY: nodos que solo viven en posición de tipo. Un nombre ahí
/// dentro (un `typeof TABLE` de tipo, una anotación) nunca es un uso en
/// ejecución ni un miembro nombrado por el valor de una tabla.
fn es_solo_tipo(kind: &str) -> bool {
    matches!(
        kind,
        "type_annotation"
            | "type_query"
            | "type_arguments"
            | "generic_type"
            | "nested_type_identifier"
            | "type_identifier"
            | "predefined_type"
            | "union_type"
            | "intersection_type"
            | "parenthesized_type"
            | "tuple_type"
            | "object_type"
            | "function_type"
            | "literal_type"
            | "template_literal_type"
            | "import_type"
            | "conditional_type"
            | "mapped_type"
            | "keyof_expression"
            | "infer_type"
            | "indexed_access_type"
    )
}

/// T-RUST-19EY: nodos que ligan nombres para el resto de su cuerpo (el
/// mismo criterio que `opens_other_scope`, más las firmas y métodos).
fn es_funcion_paseo(kind: &str) -> bool {
    matches!(
        kind,
        "arrow_function"
            | "function_expression"
            | "generator_function"
            | "function_declaration"
            | "generator_function_declaration"
            | "function_signature"
            | "method_definition"
            | "function"
    )
}

/// Tope del paseo recursivo de 19EY: pasado de aquí no se baja (sin
/// miembros ni usos en ese rincón), nunca se desborda la pila.
const PROFUNDIDAD_MAX_PASEO: u32 = 400;

fn linea_de(n: Node) -> u32 {
    (n.start_position().row + 1) as u32
}

/// Contexto del paseo de 19EY: en modo miembros recoge los nombres que
/// el valor de una tabla nombra; en modo usos, los usos en ejecución de
/// nombres plausibles de constante (`candidatos`).
#[derive(Clone, Copy)]
struct PaseoCtx<'a> {
    /// Local de namespace importado → especificador crudo.
    ns: &'a BTreeMap<String, String>,
    /// T-RUST-19FL: nombre local ligado por desestructuración de un
    /// `import("<literal>")` (`const { trabajo } = await import(…)`) →
    /// especificador crudo. Solo los nombres que en todo el archivo
    /// ligan un único literal: ante dos literales distintos manda la
    /// duda y no entra.
    dinamicos: &'a BTreeMap<String, String>,
    /// T-RUST-19FL: enlace solo-tipo (`import type { Edi } from …`),
    /// local → (importado, especificador crudo), como `importes_tipo`.
    tipos: &'a BTreeMap<String, (String, String)>,
    /// T-RUST-19FL (retorno 1): namespace solo-tipo
    /// (`import type * as b from …`), local → especificador crudo. Solo
    /// vale en posición de tipo (`typeof b.X`, `b.Tipo`); el paseo de
    /// valores nunca lo sigue (no trae valores).
    tipos_ns: &'a BTreeMap<String, String>,
    candidatos: &'a BTreeSet<String>,
    /// T-RUST-19HD (vuelta 2): nombres pelados reasignados en alguna
    /// parte del archivo (`api = otra`): leer `api.uno` ya no acota a
    /// la pieza, porque el valor pudo cambiar de tabla; queda el
    /// alcance entero de hoy.
    reasignados: &'a BTreeSet<String>,
    /// Ids de los valores de las tablas de nivel de módulo: en modo usos
    /// no se bajan (esos nombres ya son miembros de su tabla, no usos).
    saltar: &'a BTreeSet<usize>,
    augmentacion: &'a [(usize, usize)],
    miembros: bool,
    /// T-RUST-19HD (vuelta 4): en modo miembros, el primer objeto que
    /// el paseo encuentra anota las claves de su superficie; por
    /// debajo de una pieza se apaga (los anidados quedan como hoy).
    claves: bool,
    /// T-RUST-19HD (vuelta 5, P3): una clave repetida en el mismo objeto
    /// o en las fuentes de un mismo `Object.assign` gana la última
    /// pieza escrita; en una tabla opaca no se deduplica (entero).
    dedup: bool,
}

/// T-RUST-19FL: el valor de un declarador desenvuelto de `await`:
/// `import("<literal>")` pelado o con awaits encima, si no `None`.
fn valor_import_dinamico(mut n: Node, src: &str) -> Option<String> {
    loop {
        n = desnuda_parens(n);
        if n.kind() != "await_expression" {
            break;
        }
        n = n.named_child(0)?;
    }
    dynamic_import_literal(desnuda_parens(n), src)
}

/// T-RUST-19FL: el objeto de un acceso pelado de `await`/paréntesis:
/// `(await import("…")).X` y `await import("…")` sin paréntesis.
fn pelado_de_await(n: Node) -> Node {
    let mut cur = desnuda_parens(n);
    while cur.kind() == "await_expression" {
        match cur.named_child(0) {
            Some(h) => cur = desnuda_parens(h),
            None => break,
        }
    }
    cur
}

/// T-RUST-19FL: nombres que un ámbito (función o programa) liga con un
/// `import("<literal>")` propio — desestructurado (`const { x } = …`,
/// nombre `x`) o entero (`const m = …`, nombre `m`, su espacio de
/// nombres) — sin bajar a ámbitos anidados (cada uno suma los suyos al
/// entrar). Un nombre ligado dos veces en el ámbito con literales
/// distintos sale con el último: el ámbito manda sobre el de fuera.
/// El `bool` dice si es el entero: en `m.x` el módulo exporta `x`, pero
/// en `const { auth } = …; auth.x` exporta `auth`.
fn dinamicos_declarados_en(ambito: Node, src: &str) -> BTreeMap<String, (String, bool)> {
    let mut out: BTreeMap<String, (String, bool)> = BTreeMap::new();
    let mut pila: Vec<Node> = children_of(ambito);
    while let Some(n) = pila.pop() {
        if opens_other_scope(n.kind()) {
            continue;
        }
        if n.kind() == "variable_declarator" {
            if let Some(v) = n.child_by_field_name("value") {
                if let Some(lit) = valor_import_dinamico(v, src) {
                    if let Some(nombre) = n.child_by_field_name("name") {
                        match nombre.kind() {
                            "identifier" => {
                                out.insert(text(nombre, src).to_owned(), (lit, true));
                            }
                            "object_pattern" => {
                                for h in children_of(nombre) {
                                    if h.kind() == "shorthand_property_identifier_pattern" {
                                        out.insert(text(h, src).to_owned(), (lit.clone(), false));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        pila.extend(children_of(n));
    }
    out
}

/// T-RUST-19FL: enlaces dinámicos de todo el archivo para el paseo de
/// constantes: (desestructurados → literal, variables de namespace →
/// literal). Un nombre ligado con dos literales distintos en el archivo
/// no entra en ninguno: sin un único origen no hay a qué resolver.
fn enlaces_dinamicos_archivo(
    nodes: &[Node],
    src: &str,
) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
    fn empuja(
        mapa: &mut BTreeMap<String, String>,
        conflictos: &mut BTreeSet<String>,
        nombre: String,
        lit: String,
    ) {
        if nombre.is_empty() || conflictos.contains(&nombre) {
            return;
        }
        match mapa.get(&nombre) {
            Some(previo) if *previo != lit => {
                mapa.remove(&nombre);
                conflictos.insert(nombre);
            }
            Some(_) => {}
            None => {
                mapa.insert(nombre, lit);
            }
        }
    }
    let mut desestructurados: BTreeMap<String, String> = BTreeMap::new();
    let mut espacios: BTreeMap<String, String> = BTreeMap::new();
    let mut conf_des: BTreeSet<String> = BTreeSet::new();
    let mut conf_esp: BTreeSet<String> = BTreeSet::new();
    for &n in nodes {
        if n.kind() != "variable_declarator" {
            continue;
        }
        let Some(v) = n.child_by_field_name("value") else {
            continue;
        };
        let Some(lit) = valor_import_dinamico(v, src) else {
            continue;
        };
        let Some(nombre) = n.child_by_field_name("name") else {
            continue;
        };
        match nombre.kind() {
            "identifier" => empuja(
                &mut espacios,
                &mut conf_esp,
                text(nombre, src).to_owned(),
                lit,
            ),
            "object_pattern" => {
                for h in children_of(nombre) {
                    if h.kind() == "shorthand_property_identifier_pattern" {
                        empuja(
                            &mut desestructurados,
                            &mut conf_des,
                            text(h, src).to_owned(),
                            lit.clone(),
                        );
                    }
                }
            }
            _ => {}
        }
    }
    (desestructurados, espacios)
}

/// T-RUST-19FL: `true` cuando el identificador es el blanco de un
/// `typeof` en posición de tipo (`typeof X`, o `typeof X<…>`, que parsea
/// como `instantiation_expression` con `X` en el campo `function`). Con
/// `import type { X }` solo el espacio de tipos trae su especificador.
fn es_blanco_de_typeof(n: Node) -> bool {
    let Some(p) = n.parent() else {
        return false;
    };
    p.kind() == "type_query"
        || (p.kind() == "instantiation_expression"
            && p.parent().is_some_and(|q| q.kind() == "type_query")
            && p.child_by_field_name("function").is_some_and(|f| f.id() == n.id()))
}

/// T-RUST-19FL: paseo de una posición de tipo dentro del valor o la
/// anotación de una constante de módulo (modo miembros): cada nombre de
/// tipo —`type_identifier`, el blanco de un `typeof`, los argumentos de
/// tipo anidados— cuenta como miembro nombrado por la constante, con el
/// especificador de su enlace solo-tipo cuando lo trae (`import type`),
/// para que el grafo lo resuelva por módulo y nunca por coincidencia.
/// Un local ligado tapa al import, como en el paseo de valores.
/// T-RUST-19FL (retorno 1): en modo usos el mismo paseo emite
/// `ConstUse` solo para un nombre que puede ser constante (candidato,
/// enlace solo-tipo o namespace solo-tipo), así un alias o una firma
/// que dicen `typeof const` quedan enlazados por `via` — nunca por
/// arista: la mención de tipo no mueve niveles.
#[allow(clippy::too_many_arguments)]
fn paseo_tipo(
    n: Node,
    src: &str,
    bound: &BTreeSet<String>,
    dyn_bound: &BTreeMap<String, (String, bool)>,
    prof: u32,
    ctx: &PaseoCtx,
    members: &mut Vec<ConstMember>,
    uses: &mut Vec<ConstUse>,
) {
    if prof > PROFUNDIDAD_MAX_PASEO {
        return;
    }
    if !ctx.augmentacion.is_empty() && bajo_augmentacion(n, ctx.augmentacion) {
        return;
    }
    let emite = |name: &str, spec: &str, members: &mut Vec<ConstMember>| {
        if name.is_empty() {
            return;
        }
        let m = ConstMember {
            name: name.to_owned(),
            line: linea_de(n),
            spec: spec.to_owned(),
            key: String::new(),
        };
        if !members.contains(&m) {
            members.push(m);
        }
    };
    let emite_uso = |name: &str, spec: &str, uses: &mut Vec<ConstUse>| {
        if name.is_empty() {
            return;
        }
        let u = ConstUse {
            line: linea_de(n),
            name: name.to_owned(),
            spec: spec.to_owned(),
            member: String::new(),
        };
        if !uses.contains(&u) {
            uses.push(u);
        }
    };
    match n.kind() {
        "type_identifier" => {
            let nombre = text(n, src);
            if bound.contains(nombre) {
                return;
            }
            if let Some((importado, spec)) = ctx.tipos.get(nombre) {
                if ctx.miembros {
                    emite(importado, spec, members);
                } else {
                    emite_uso(importado, spec, uses);
                }
            } else {
                let spec = dyn_bound
                    .get(nombre)
                    .map(|(spec, _)| spec)
                    .or_else(|| ctx.dinamicos.get(nombre))
                    .cloned()
                    .unwrap_or_default();
                if ctx.miembros {
                    emite(nombre, &spec, members);
                } else if !spec.is_empty() || ctx.candidatos.contains(nombre) {
                    emite_uso(nombre, &spec, uses);
                }
            }
        }
        "nested_type_identifier" => {
            let completo = text(n, src);
            let partes: Vec<&str> = completo.split('.').collect();
            if partes.len() > 1 && !bound.contains(partes[0]) {
                let ultimo = partes[partes.len() - 1];
                if let Some(spec) = ctx.ns.get(partes[0]) {
                    if ctx.miembros {
                        emite(ultimo, spec, members);
                    } else if ctx.candidatos.contains(ultimo) {
                        emite_uso(ultimo, spec, uses);
                    }
                    return;
                }
                if let Some(spec) = ctx.tipos_ns.get(partes[0]) {
                    if ctx.miembros {
                        emite(ultimo, spec, members);
                    } else {
                        emite_uso(ultimo, spec, uses);
                    }
                    return;
                }
            }
            for h in children_of(n) {
                if h.is_named() {
                    paseo_tipo(h, src, bound, dyn_bound, prof + 1, ctx, members, uses);
                }
            }
        }
        "identifier" => {
            let nombre = text(n, src);
            let spec = dyn_bound.get(nombre).map(|(spec, _)| spec).or_else(|| {
                if bound.contains(nombre) {
                    None
                } else {
                    ctx.dinamicos.get(nombre)
                }
            });
            if bound.contains(nombre) && spec.is_none() {
                return;
            }
            if ctx.miembros {
                // T-RUST-19FL (retorno 1): `typeof X` con `import type`
                // sigue el enlace solo-tipo (nombre importado y spec),
                // como el `type_identifier`; sin eso el miembro pelado
                // no resolvía fuera del archivo.
                if spec.is_none() {
                    if let Some((importado, tspec)) = ctx.tipos.get(nombre) {
                        emite(importado, tspec, members);
                        return;
                    }
                }
                emite(nombre, spec.cloned().unwrap_or_default().as_str(), members);
            } else if let Some(spec) = spec {
                emite_uso(nombre, spec, uses);
            } else if let Some((importado, tspec)) = ctx.tipos.get(nombre) {
                emite_uso(importado, tspec, uses);
            } else if ctx.candidatos.contains(nombre) {
                emite_uso(nombre, "", uses);
            }
        }
        "member_expression" => {
            if let Some(o) = n.child_by_field_name("object") {
                if o.kind() == "identifier" {
                    let base = text(o, src);
                    if !bound.contains(base) {
                        if let Some(p) = n.child_by_field_name("property") {
                            let prop = text(p, src);
                            if let Some(spec) = ctx.ns.get(base) {
                                if ctx.miembros {
                                    emite(prop, spec, members);
                                } else if ctx.candidatos.contains(prop) {
                                    emite_uso(prop, spec, uses);
                                }
                                return;
                            }
                            // T-RUST-19FL (retorno 1): `typeof b.X` con
                            // namespace solo-tipo sigue su especificador.
                            if let Some(spec) = ctx.tipos_ns.get(base) {
                                if ctx.miembros {
                                    emite(prop, spec, members);
                                } else {
                                    emite_uso(prop, spec, uses);
                                }
                                return;
                            }
                        }
                    }
                }
                paseo_tipo(o, src, bound, dyn_bound, prof + 1, ctx, members, uses);
            }
        }
        "import_type" => {
            let lit = n
                .child_by_field_name("source")
                .and_then(|s| string_value(s, src));
            if let (Some(lit), Some(nm)) = (lit, n.child_by_field_name("name")) {
                let completo = text(nm, src);
                let ultimo = completo.rsplit('.').next().unwrap_or("");
                if ctx.miembros {
                    emite(ultimo, &lit, members);
                } else if ctx.candidatos.contains(ultimo) {
                    emite_uso(ultimo, &lit, uses);
                }
            }
        }
        _ => {
            for h in children_of(n) {
                if h.is_named() && h.kind() != "comment" {
                    paseo_tipo(h, src, bound, dyn_bound, prof + 1, ctx, members, uses);
                }
            }
        }
    }
}

/// T-RUST-19HD: una expresión pelada de paréntesis y envolturas
/// `as`/`satisfies`/no-nula por fuera.
fn sin_envoltura<'a>(valor: Node<'a>) -> Option<Node<'a>> {
    let mut n = desnuda_parens(valor);
    while matches!(n.kind(), "as_expression" | "satisfies_expression" | "non_null_expression") {
        n = desnuda_parens(n.named_child(0)?);
    }
    Some(n)
}

/// T-RUST-19HD (vuelta 2): un objeto literal deja de ser acotable por
/// pieza si en su superficie trae un spread (puede tapar a lo escrito,
/// antes o después) o una clave calculada —pieza o método—: la pieza
/// no está escrita tal cual. Solo manda la superficie.
fn objeto_opaco(valor: Node) -> bool {
    let Some(n) = sin_envoltura(valor).filter(|n| n.kind() == "object") else {
        return false;
    };
    children_of(n).into_iter().filter(|h| h.is_named()).any(|h| {
        h.kind() == "spread_element"
            || (h.kind() == "pair"
                && h.child_by_field_name("key").is_some_and(|k| {
                    k.kind() == "computed_property_name"
                }))
            || (h.kind() == "method_definition"
                && h.child_by_field_name("name").is_some_and(|k| {
                    k.kind() == "computed_property_name"
                }))
    })
}

/// T-RUST-19HE: si el valor es un solo objeto (escrito tal cual o armado
/// con `Object.assign`), donde una clave repetida pisa a la anterior. En
/// una lista, una condicional o los argumentos de una llamada cada objeto
/// tiene sus propias claves y ninguna pisa a la de otro.
fn un_solo_objeto(valor: Node, src: &str) -> bool {
    sin_envoltura(valor).is_some_and(|n| n.kind() == "object")
        || argumentos_assign(valor, src).is_some()
}

/// T-RUST-19HD (vuelta 3): los argumentos de una llamada pelada
/// `Object.assign(…)` (sin paréntesis ni `as`/`satisfies` por fuera),
/// en orden. `None` para cualquier otra expresión.
fn argumentos_assign<'a>(valor: Node<'a>, src: &str) -> Option<Vec<Node<'a>>> {
    let n = sin_envoltura(valor)?;
    if n.kind() != "call_expression" {
        return None;
    }
    let f = n.child_by_field_name("function")?;
    if f.kind() != "member_expression" {
        return None;
    }
    let (obj, prop) = (
        f.child_by_field_name("object")?,
        f.child_by_field_name("property")?,
    );
    if obj.kind() != "identifier" || text(obj, src) != "Object" || text(prop, src) != "assign" {
        return None;
    }
    Some(
        children_of(n.child_by_field_name("arguments")?)
            .into_iter()
            .filter(|h| h.is_named() && h.kind() != "comment")
            .collect(),
    )
}

/// T-RUST-19HD (vuelta 3): una fuente de `Object.assign` deja acotar
/// por pieza y por raíz solo si es un objeto llano escrito ahí mismo
/// (la misma raya de la vuelta 2: sin spread ni clave calculada en la
/// superficie; un método escrito sí es una clave escrita, vuelta 4).
fn fuente_assign_llana(fuente: Node) -> bool {
    fuente.kind() == "object" && !objeto_opaco(fuente)
}

/// T-RUST-19HD (vuelta 4): la clave escrita de una pieza de objeto —
/// identificador o literal de texto (`"uno": …`, `"uno"() { … }`)—.
/// Una clave calculada no está escrita tal cual: `None`.
fn clave_escrita(n: Node, src: &str) -> Option<String> {
    match n.kind() {
        "string" => string_value(n, src).filter(|s| !s.is_empty()),
        "property_identifier" | "identifier" | "number" => {
            let t = text(n, src);
            (!t.is_empty()).then(|| t.to_owned())
        }
        _ => None,
    }
}

/// T-RUST-19HD (vuelta 4): el paseo en modo miembros de un objeto
/// anota la clave escrita de cada pieza de su superficie
/// (`{ Boton: CajaBoton }`); el valor se pasea entero como hoy (un
/// anidado queda como hoy). Una pieza que no
/// nombra a nadie (`{ n: 3 }`, `{ Fuera: Base.Popup }`, un método
/// vacío) se anota con nombre vacío y su clave: acota a nada.
fn paseo_objeto_con_claves(
    objeto: Node,
    src: &str,
    bound: &BTreeSet<String>,
    dyn_bound: &BTreeMap<String, (String, bool)>,
    ctx: &PaseoCtx,
    members: &mut Vec<ConstMember>,
) {
    // Bajo una pieza las claves se apagan: un objeto anidado no se
    // vuelve a anotar (queda como hoy, con la clave de fuera).
    let mut sin_claves = *ctx;
    sin_claves.claves = false;
    let ctx = &sin_claves;
    for hijo in children_of(objeto) {
        if !hijo.is_named() || hijo.kind() == "comment" {
            continue;
        }
        let (clave, valor) = match hijo.kind() {
            "pair" => (
                hijo.child_by_field_name("key").and_then(|k| clave_escrita(k, src)),
                hijo.child_by_field_name("value"),
            ),
            "method_definition" => (
                hijo.child_by_field_name("name").and_then(|k| clave_escrita(k, src)),
                Some(hijo),
            ),
            "shorthand_property_identifier" => (Some(text(hijo, src).to_owned()), Some(hijo)),
            _ => (None, Some(hijo)),
        };
        let Some(valor) = valor else { continue };
        let mut tmp: Vec<ConstMember> = Vec::new();
        let mut vacios: Vec<ConstUse> = Vec::new();
        paseo_valor(valor, src, bound, dyn_bound, 0, ctx, &mut tmp, &mut vacios);
        let clave = clave.unwrap_or_default();
        // Vuelta 5 (P3): dentro del mismo objeto o del mismo
        // `Object.assign` (el destino lleva solo lo de este grupo),
        // una clave repetida gana la última pieza escrita.
        if ctx.dedup && !clave.is_empty() {
            members.retain(|m| m.key != clave);
        }
        if tmp.is_empty() {
            if !clave.is_empty() {
                let m = ConstMember {
                    name: String::new(),
                    line: linea_de(hijo),
                    spec: String::new(),
                    key: clave,
                };
                if !members.contains(&m) {
                    members.push(m);
                }
            }
            continue;
        }
        for mut m in tmp {
            // Siempre, también si la clave coincide con el valor: así
            // una pieza se distingue de un miembro sin pieza (un tipo
            // del objeto entero), que no se acota a ninguna pieza.
            if !clave.is_empty() {
                m.key.clone_from(&clave);
            }
            if !members.contains(&m) {
                members.push(m);
            }
        }
    }
}

/// T-RUST-19HD (vuelta 3): el nombre que el primer argumento de un
/// `Object.assign` nombra, si es seguro acotar a él: un identificador
/// pelado de `calificadas` (función, clase, constante funcional o
/// nombre importado del archivo), o ese mismo nombre dentro de un
/// envoltorio de la lista fija (`forwardRef(Raiz)`, `memo(Raiz)`,
/// `React.memo(Raiz)`). Cualquier otra forma (anónima, miembro,
/// llamada desconocida) no nombra nada seguro: `None`, entero como hoy.
fn nombre_raiz_assign(
    arg: Node,
    src: &str,
    calificadas: &BTreeSet<String>,
) -> Option<String> {
    let mut n = arg;
    loop {
        n = sin_envoltura(n)?;
        match n.kind() {
            "identifier" => {
                let nombre = text(n, src);
                return calificadas.contains(nombre).then(|| nombre.to_owned());
            }
            "call_expression" => {
                let f = n.child_by_field_name("function")?;
                let ultimo = text(f, src).rsplit('.').next().unwrap_or("");
                if !WRAP_FUNCTION.contains(&ultimo) {
                    return None;
                }
                let args = n.child_by_field_name("arguments")?;
                n = children_of(args)
                    .into_iter()
                    .find(|h| h.is_named() && h.kind() != "comment")?;
            }
            _ => return None,
        }
    }
}

/// T-RUST-19HD (vuelta 2): nombres pelados que alguna asignación del
/// archivo reasigna (`api = otra`, en cualquier ámbito): tras eso,
/// `api.uno` ya no se sabe de qué tabla lee, así que no acota.
/// Un `let api = …` inicial no es reasignación; un `api.uno = …`
/// es de la pieza (lo cubre `bases_escritas_pieza`, único lugar que
/// decide qué cuenta como escritura de una pieza), no del nombre.
fn nombres_reasignados(nodes: &[Node], src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    for &n in nodes {
        if n.kind() != "assignment_expression" {
            continue;
        }
        if let Some(izq) = n.child_by_field_name("left") {
            if izq.kind() == "identifier" {
                out.insert(text(izq, src).to_owned());
            }
        }
    }
    out
}

/// T-RUST-19HD (vuelta 5, P1): bases peladas a las que este archivo les
/// escribe una pieza (`api.uno = …`, `[api.uno] = …`, `api.uno++`,
/// `delete api.uno`, un `for` sobre la pieza o `Object.assign(api, …)`
/// fuera de la construcción de su propia tabla en este archivo): tras
/// eso, leer cualquier pieza ya no acota en ninguna parte. La
/// construcción propia (el valor de un declarador o la instrucción de
/// nivel de módulo sobre una tabla de este archivo) no cuenta.
/// Vuelta 6: único lugar que decide qué es escritura de pieza; entran
/// también las asignaciones compuestas (`+=`, `||=`, `&&=`, `??=`), la
/// base entre paréntesis o con `as` (`(api).uno = …`) y el destino de un
/// `Object.assign` pelado de paréntesis/`as`. Un declarador solo es
/// construcción si el destino es tabla local (mismo criterio que la
/// instrucción de módulo): `const x = Object.assign(apiAjena, …)`
/// escribe la pieza de `apiAjena`.
fn bases_escritas_pieza(
    nodes: &[Node],
    src: &str,
    tablas_locales: &BTreeSet<String>,
) -> BTreeSet<String> {
    fn base_de(n: Node, src: &str) -> Option<String> {
        if !matches!(n.kind(), "member_expression" | "subscript_expression") {
            return None;
        }
        let o = sin_envoltura(n.child_by_field_name("object")?)?;
        (o.kind() == "identifier").then(|| text(o, src).to_owned())
    }
    fn en_destino(n: Node, src: &str, out: &mut BTreeSet<String>, prof: u32) {
        if let Some(base) = base_de(n, src) {
            out.insert(base);
            return;
        }
        if prof > 100 {
            // Vuelta 6 (F3): pasado el tope no se recursa más; una pila
            // explícita sigue buscando la base en el resto del patrón,
            // así el objeto queda entero como hoy, sin desbordar la
            // pila ni perder la escritura (un patrón `[[[…]]]` de miles
            // de niveles entraba en recursión sin límite). El tope es
            // menor que el del paseo de valores: aquí solo se buscan
            // bases y la pila explícita no cambia el resultado.
            let mut pila = vec![n];
            while let Some(cur) = pila.pop() {
                if let Some(base) = base_de(cur, src) {
                    out.insert(base);
                } else {
                    pila.extend(children_of(cur));
                }
            }
            return;
        }
        for h in children_of(n) {
            en_destino(h, src, out, prof + 1);
        }
    }
    let mut out: BTreeSet<String> = BTreeSet::new();
    for &n in nodes {
        match n.kind() {
            "assignment_expression" | "augmented_assignment_expression" => {
                if let Some(izq) = n.child_by_field_name("left") {
                    en_destino(izq, src, &mut out, 0);
                }
            }
            "update_expression" => {
                if let Some(arg) = n.child_by_field_name("argument") {
                    en_destino(arg, src, &mut out, 0);
                }
            }
            "delete_expression" => {
                if let Some(arg) = n.child_by_field_name("argument") {
                    en_destino(arg, src, &mut out, 0);
                }
            }
            "unary_expression" => {
                let es_delete = n
                    .child_by_field_name("operator")
                    .is_some_and(|op| text(op, src) == "delete");
                if es_delete {
                    if let Some(arg) = n.child_by_field_name("argument") {
                        en_destino(arg, src, &mut out, 0);
                    }
                }
            }
            "for_in_statement" => {
                if let Some(izq) = n.child_by_field_name("left") {
                    en_destino(izq, src, &mut out, 0);
                }
            }
            "call_expression" => {
                let Some(args) = argumentos_assign(n, src) else {
                    continue;
                };
                let Some(destino_nodo) = args
                    .first()
                    .and_then(|a| sin_envoltura(*a))
                    .filter(|d| args.len() >= 2 && d.kind() == "identifier")
                else {
                    continue;
                };
                let destino = text(destino_nodo, src).to_owned();
                let mut cur = n;
                let mut construccion = false;
                while let Some(p) = cur.parent() {
                    match p.kind() {
                        "parenthesized_expression"
                        | "as_expression"
                        | "satisfies_expression"
                        | "non_null_expression" => {
                            cur = p;
                        }
                        "variable_declarator" => {
                            construccion = tablas_locales.contains(&destino);
                            break;
                        }
                        "expression_statement" => {
                            if p.parent().is_some_and(|pp| pp.kind() == "program")
                                && tablas_locales.contains(&destino)
                            {
                                construccion = true;
                            }
                            break;
                        }
                        _ => break,
                    }
                }
                if !construccion {
                    out.insert(destino);
                }
            }
            _ => {}
        }
    }
    out
}

/// T-RUST-19HD (vuelta 5, P2): `(línea, nombre)` donde el mismo nombre
/// candidato se ejecuta pelado (`<Caja/>`, `Caja()`, `new Caja()`) y se
/// lee entero como valor en la misma línea: ahí el uso queda entero,
/// como hoy. La base de un miembro (`<Caja.Titulo/>`) no es lectura
/// entera, y una ligadura tampoco.
fn colisiones_entera_linea(
    nodes: &[Node],
    src: &str,
    candidatos: &BTreeSet<String>,
) -> Vec<ConstUse> {
    let mut ejecutadas: BTreeSet<(u32, String)> = BTreeSet::new();
    let mut enteras: BTreeSet<(u32, String)> = BTreeSet::new();
    let mut memo: BTreeMap<(usize, String), bool> = BTreeMap::new();
    for &n in nodes {
        let es_shorthand = n.kind() == "shorthand_property_identifier";
        if n.kind() != "identifier" && !es_shorthand {
            continue;
        }
        let nombre = text(n, src);
        if !candidatos.contains(nombre) || tapado_por_un_local(n, src, &mut memo) {
            continue;
        }
        let Some(p) = n.parent() else {
            continue;
        };
        let ejecutada = match p.kind() {
            "call_expression" => p
                .child_by_field_name("function")
                .is_some_and(|f| f.id() == n.id()),
            "new_expression" => p
                .child_by_field_name("constructor")
                .is_some_and(|f| f.id() == n.id()),
            "jsx_opening_element"
            | "jsx_self_closing_element"
            | "jsx_closing_element" => {
                p.child_by_field_name("name").is_some_and(|f| f.id() == n.id())
                    && !nombre.starts_with(|c: char| c.is_lowercase())
            }
            _ => false,
        };
        if ejecutada {
            ejecutadas.insert((linea_de(n), nombre.to_owned()));
            continue;
        }
        if es_shorthand {
            if p.kind() == "object" {
                enteras.insert((linea_de(n), nombre.to_owned()));
            }
            continue;
        }
        if declares_kind(p.kind()).is_some() {
            continue;
        }
        let ligadura = match p.kind() {
            "catch_clause" | "pair_pattern" | "array_pattern" | "rest_pattern" => true,
            "for_in_statement" => p
                .child_by_field_name("left")
                .is_some_and(|l| l.id() == n.id()),
            "required_parameter" | "optional_parameter" | "assignment_pattern" => {
                p.named_child(0).is_some_and(|f| f.id() == n.id())
            }
            "variable_declarator" => p
                .child_by_field_name("name")
                .is_some_and(|f| f.id() == n.id()),
            "member_expression" => p
                .child_by_field_name("object")
                .is_some_and(|f| f.id() == n.id()),
            "import_clause"
            | "import_specifier"
            | "export_clause"
            | "export_specifier" => true,
            _ => false,
        };
        if !ligadura {
            enteras.insert((linea_de(n), nombre.to_owned()));
        }
    }
    ejecutadas
        .intersection(&enteras)
        .map(|(line, name)| ConstUse {
            line: *line,
            name: name.clone(),
            spec: String::new(),
            member: String::new(),
        })
        .collect()
}

/// Paseo léxico de valores (19EY) con ligadura por función: al entrar a
/// una función se suman sus ligados (`ts_bound`, el mismo criterio plano
/// de `locales`) y su propio nombre, así un parámetro o local homónimo
/// tapa al nombre exterior. Las posiciones de tipo se podan por campo
/// `type` y por clase de nodo; sin campo no se baja a la derecha de un
/// par ni a la propiedad de un miembro (salvo el acceso por namespace,
/// que se anota con su especificador).
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn paseo_valor(
    n: Node,
    src: &str,
    bound: &BTreeSet<String>,
    dyn_bound: &BTreeMap<String, (String, bool)>,
    prof: u32,
    ctx: &PaseoCtx,
    members: &mut Vec<ConstMember>,
    uses: &mut Vec<ConstUse>,
) {
    if prof > PROFUNDIDAD_MAX_PASEO {
        return;
    }
    let kind = n.kind();
    if es_solo_tipo(kind) || kind == "import_statement" {
        // T-RUST-19FL: una posición de tipo cuenta como miembro en
        // modo miembros; en modo usos solo emite si nombra a una
        // constante candidata (ver `paseo_tipo`, retorno 1).
        if kind != "import_statement" {
            paseo_tipo(n, src, bound, dyn_bound, prof, ctx, members, uses);
        }
        return;
    }
    if !ctx.augmentacion.is_empty() && bajo_augmentacion(n, ctx.augmentacion) {
        return;
    }
    if !ctx.miembros && ctx.saltar.contains(&n.id()) {
        return;
    }
    let propios: Option<BTreeSet<String>> =
        if es_funcion_paseo(kind) || matches!(kind, "class_declaration" | "abstract_class_declaration") {
            let mut ligan: BTreeSet<String> = bound.iter().cloned().collect();
            ligan.extend(ts_bound(n, src));
            if let Some(nm) = declared_name(n, src) {
                if !nm.is_empty() {
                    ligan.insert(nm);
                }
            }
            Some(ligan)
        } else {
            None
        };
    let eff: &BTreeSet<String> = propios.as_ref().unwrap_or(bound);
    // T-RUST-19FL: al entrar a una función, los nombres que ella liga
    // con su propio `import()` dinámico (desestructurado o entero) son
    // dinámicos en su interior aunque `ts_bound` los tape como locales.
    let dyn_propios: Option<BTreeMap<String, (String, bool)>> = if es_funcion_paseo(kind) {
        let mut ligan: BTreeMap<String, (String, bool)> = dyn_bound.clone();
        // Un parámetro homónimo tapa al enlace dinámico exterior; un
        // desestructurado propio de esta función vuelve a ligarlo.
        for nm in nombres_ligados_de_funcion(n, src) {
            ligan.remove(&nm);
        }
        ligan.extend(dinamicos_declarados_en(n, src));
        Some(ligan)
    } else if kind == "catch_clause" {
        let mut ligan: BTreeMap<String, (String, bool)> = dyn_bound.clone();
        if let Some(p) = n.child_by_field_name("parameter") {
            for nm in names_of_pattern(p, src) {
                ligan.remove(&nm);
            }
        }
        Some(ligan)
    } else {
        None
    };
    let eff_dyn: &BTreeMap<String, (String, bool)> = dyn_propios.as_ref().unwrap_or(dyn_bound);
    // Base pelada a la que se puede acotar una lectura (vueltas 1-2):
    // candidata no tapada, sin enlace dinámico ni reasignación.
    let libre = |base: &str| {
        !eff.contains(base)
            && !eff_dyn.contains_key(base)
            && ctx.dinamicos.get(base).is_none()
            && ctx.candidatos.contains(base)
            && !ctx.reasignados.contains(base)
    };
    let anota_ns = |nombre: String, linea: u32, spec: &str,
                    members: &mut Vec<ConstMember>,
                    uses: &mut Vec<ConstUse>| {
        if ctx.miembros {
            let m = ConstMember {
                name: nombre,
                line: linea,
                spec: spec.to_owned(),
                key: String::new(),
            };
            if !members.contains(&m) {
                members.push(m);
            }
        } else {
            let u = ConstUse {
                line: linea,
                name: nombre,
                spec: spec.to_owned(),
                member: String::new(),
                };
            if !uses.contains(&u) {
                uses.push(u);
            }
        }
    };
    match kind {
        "identifier" | "shorthand_property_identifier" => {
            let nombre = text(n, src);
            // T-RUST-19FL: un nombre ligado por un `import()` dinámico
            // (desestructurado o entero) vale con su especificador aunque
            // el ámbito lo tenga ligado como local; cualquier otro local
            // lo tapa como siempre.
            let dyn_spec: Option<String> = eff_dyn.get(nombre).map(|(spec, _)| spec.clone()).or_else(|| {
                if eff.contains(nombre) {
                    None
                } else {
                    ctx.dinamicos.get(nombre).cloned()
                }
            });
            if eff.contains(nombre) && dyn_spec.is_none() {
                return;
            }
            if ctx.miembros {
                let m = ConstMember {
                    name: nombre.to_owned(),
                    line: linea_de(n),
                    spec: dyn_spec.unwrap_or_default(),
                    key: String::new(),
                };
                if !members.contains(&m) {
                    members.push(m);
                }
            } else if dyn_spec.is_some() || ctx.candidatos.contains(nombre) {
                let u = ConstUse {
                    line: linea_de(n),
                    name: nombre.to_owned(),
                    spec: dyn_spec.unwrap_or_default(),
                    member: String::new(),
                };
                if !uses.contains(&u) {
                    uses.push(u);
                }
            }
        }
        "member_expression" => {
            if let Some(o) = n.child_by_field_name("object") {
                // T-RUST-19FL: `(await import("…")).X` pelado nombra el
                // export `X` del literal, como el namespace estático.
                let pelado = pelado_de_await(o);
                if let Some(spec) = dynamic_import_literal(pelado, src) {
                    if let Some(p) = n.child_by_field_name("property") {
                        anota_ns(text(p, src).to_owned(), linea_de(p), &spec, members, uses);
                    }
                    return;
                }
                if o.kind() == "identifier" {
                    let base = text(o, src);
                    let spec_base: Option<String> = if eff.contains(base) {
                        // Solo el módulo entero (`m.X`): un desestructurado
                        // (`auth.x`) es él mismo el export y sigue abajo.
                        eff_dyn.get(base).filter(|(_, entero)| *entero).map(|(spec, _)| spec.clone())
                    } else {
                        ctx.ns.get(base).cloned()
                    };
                    if let Some(spec) = spec_base {
                        if let Some(p) = n.child_by_field_name("property") {
                            anota_ns(
                                text(p, src).to_owned(),
                                linea_de(p),
                                &spec,
                                members,
                                uses,
                            );
                        }
                        return;
                    }
                }
                // T-RUST-19HD: `api.uno` con la base candidata y sin
                // tapar nombra solo la pieza `uno`; el grafo acota el
                // uso a ella si la tabla la conoce. Namespace y
                // dinámicos ya salieron arriba; cadena, subíndice y
                // objeto entero siguen el paseo de hoy. Si la base se
                // reasigna o se le escribe una pieza en el archivo, no
                // acota (`libre` mira `reasignados`, que alimenta el
                // único lugar que decide la escritura de pieza,
                // `bases_escritas_pieza`): entra el paseo entero de
                // hoy y no se pierde ningún uso.
                if !ctx.miembros && o.kind() == "identifier" && libre(text(o, src)) {
                    if let Some(p) = n.child_by_field_name("property") {
                        if p.kind() == "property_identifier" {
                            let u = ConstUse {
                                line: linea_de(o),
                                name: text(o, src).to_owned(),
                                spec: String::new(),
                                member: text(p, src).to_owned(),
                                                };
                            if !uses.contains(&u) {
                                uses.push(u);
                            }
                            return;
                        }
                    }
                }
                paseo_valor(o, src, eff, eff_dyn, prof + 1, ctx, members, uses);
            }
        }
        "subscript_expression" => {
            let obj = n.child_by_field_name("object");
            let indice = n.child_by_field_name("index");
            if let (Some(o), Some(i)) = (obj, indice) {
                // T-RUST-19FL: `(await import("…"))["X"]`, como `m.X`.
                let pelado = pelado_de_await(o);
                if let Some(spec) = dynamic_import_literal(pelado, src) {
                    if let Some(v) = string_value(i, src) {
                        if !v.is_empty() {
                            anota_ns(v, linea_de(i), &spec, members, uses);
                            return;
                        }
                    }
                }
                if o.kind() == "identifier" {
                    let base = text(o, src);
                    let spec_base: Option<String> = if eff.contains(base) {
                        // Solo el módulo entero (`m.X`): un desestructurado
                        // (`auth.x`) es él mismo el export y sigue abajo.
                        eff_dyn.get(base).filter(|(_, entero)| *entero).map(|(spec, _)| spec.clone())
                    } else {
                        ctx.ns.get(base).cloned()
                    };
                    if let Some(spec) = spec_base {
                        if let Some(v) = string_value(i, src) {
                            if !v.is_empty() {
                                anota_ns(v, linea_de(i), &spec, members, uses);
                                return;
                            }
                        }
                    }
                }
                paseo_valor(o, src, eff, eff_dyn, prof + 1, ctx, members, uses);
                paseo_valor(i, src, eff, eff_dyn, prof + 1, ctx, members, uses);
            }
        }
        "variable_declarator" => {
            // T-RUST-19FL: la anotación de tipo del declarador cuenta en
            // modo miembros (la constante que la contiene).
            if let Some(t) = n.child_by_field_name("type") {
                paseo_tipo(t, src, eff, eff_dyn, prof + 1, ctx, members, uses);
            }
            if let Some(v) = n.child_by_field_name("value") {
                // T-RUST-19HD: `const { uno } = api` sencilla (solo
                // abreviados, sin resto ni alias ni defecto) cuenta
                // solo para `uno`. Cualquier otra forma, o una base que
                // no es el identificador candidato pelado, sigue como
                // hoy (el paseo del valor emite el uso entero).
                let sencilla: Option<Vec<String>> = if !ctx.miembros
                    && v.kind() == "identifier"
                    && libre(text(v, src))
                {
                    n.child_by_field_name("name")
                        .filter(|pat| pat.kind() == "object_pattern")
                        .map(|pat| {
                            children_of(pat)
                                .into_iter()
                                .filter(|h| h.is_named() && h.kind() != "comment")
                                .collect::<Vec<_>>()
                        })
                        .and_then(|hijos| {
                            (!hijos.is_empty()
                                && hijos
                                    .iter()
                                    .all(|h| h.kind() == "shorthand_property_identifier_pattern"))
                            .then(|| {
                                hijos.iter().map(|h| text(*h, src).to_owned()).collect()
                            })
                        })
                } else {
                    None
                };
                if let Some(piezas) = sencilla {
                    for pieza in piezas {
                        let u = ConstUse {
                            line: linea_de(v),
                            name: text(v, src).to_owned(),
                            spec: String::new(),
                            member: pieza,
                                        };
                        if !uses.contains(&u) {
                            uses.push(u);
                        }
                    }
                } else {
                    paseo_valor(v, src, eff, eff_dyn, prof + 1, ctx, members, uses);
                }
            }
        }
        "export_statement" => {
            // La declaración exportada sí se pasea; la cláusula y el
            // nombre pelado de un `export default X` no son usos.
            for h in children_of(n) {
                if !h.is_named() || h.kind() == "export_clause" || h.kind() == "identifier" {
                    continue;
                }
                paseo_valor(h, src, eff, eff_dyn, prof + 1, ctx, members, uses);
            }
        }
        "pair" => {
            if let Some(v) = n.child_by_field_name("value") {
                paseo_valor(v, src, eff, eff_dyn, prof + 1, ctx, members, uses);
            }
        }
        // Vuelta 4: en modo miembros, el primer objeto anotado pone la
        // clave escrita de cada pieza; el resto baja como hoy.
        "object" if ctx.miembros && ctx.claves => {
            paseo_objeto_con_claves(n, src, eff, eff_dyn, ctx, members);
        }
        "call_expression" => {
            // T-RUST-19FL: `import("…").then((m) => m.X)` — los usos del
            // callback que ya recoge 19EX nombran exportaciones del
            // literal también como miembros/usos de constante, con la
            // sombra que 19EX ya aplicó. Sin patrón reconocido se baja
            // como cualquier llamada.
            if let Some((lit, usos, _suprimir)) = usos_import_then(n, src) {
                for (nombre, nodo, _es_llamada) in usos {
                    if ctx.miembros {
                        let m = ConstMember {
                            name: nombre,
                            line: linea_de(nodo),
                            spec: lit.clone(),
                            key: String::new(),
                        };
                        if !members.contains(&m) {
                            members.push(m);
                        }
                    } else {
                        let u = ConstUse {
                            line: linea_de(nodo),
                            name: nombre,
                            spec: lit.clone(),
                            member: String::new(),
                                        };
                        if !uses.contains(&u) {
                            uses.push(u);
                        }
                    }
                }
            } else {
                let total = n.child_count();
                for i in 0..total {
                    let Some(h) = n.child(i) else { continue };
                    if !h.is_named() || h.kind() == "comment" {
                        continue;
                    }
                    let campo = n.field_name_for_child(i as u32);
                    if campo == Some("type_arguments") {
                        paseo_tipo(h, src, eff, eff_dyn, prof + 1, ctx, members, uses);
                        continue;
                    }
                    if campo == Some("type") {
                        continue;
                    }
                    paseo_valor(h, src, eff, eff_dyn, prof + 1, ctx, members, uses);
                }
            }
        }
        _ => {
            let total = n.child_count();
            for i in 0..total {
                let Some(h) = n.child(i) else { continue };
                if !h.is_named() || h.kind() == "comment" {
                    continue;
                }
                let campo = n.field_name_for_child(i as u32);
                // T-RUST-19FL: las posiciones de tipo y los argumentos
                // de tipo se pasean como tipos en ambos modos (en usos,
                // `paseo_tipo` solo emite para constantes candidatas).
                if campo == Some("type") || campo == Some("type_arguments") {
                    paseo_tipo(h, src, eff, eff_dyn, prof + 1, ctx, members, uses);
                    continue;
                }
                if campo == Some("name")
                    && matches!(
                        kind,
                        "function_declaration"
                            | "generator_function_declaration"
                            | "function_expression"
                            | "generator_function"
                            | "function_signature"
                            | "method_definition"
                            | "class_declaration"
                            | "abstract_class_declaration"
                    )
                {
                    continue;
                }
                paseo_valor(h, src, eff, eff_dyn, prof + 1, ctx, members, uses);
            }
        }
    }
}

/// T-RUST-19EY: locales de namespace importado (`* as ns from "…"`) →
/// especificador crudo. El `import type` de namespace no trae valores.
fn espacios_de_import(
    nodes: &[Node],
    src: &str,
    solo_tipo: bool,
) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for &n in nodes {
        if n.kind() != "import_statement" || es_import_tipo(n) != solo_tipo {
            continue;
        }
        let Some(spec) = n
            .child_by_field_name("source")
            .and_then(|s| string_value(s, src))
        else {
            continue;
        };
        let Some(clause) = clausula_import(n) else {
            continue;
        };
        for h in children_of(clause) {
            if h.kind() != "namespace_import" {
                continue;
            }
            for h2 in children_of(h) {
                if h2.kind() == "identifier" {
                    out.entry(text(h2, src).to_owned())
                        .or_insert_with(|| spec.clone());
                }
            }
        }
    }
    out
}

/// T-RUST-19FA: el especificador de una llamada pelada `require("spec")`
/// (función `require`, un solo argumento literal). Sin literal no hay
/// especificador que valga.
fn spec_de_require_llamada(node: Node, src: &str) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let f = node.child_by_field_name("function")?;
    if f.kind() != "identifier" || text(f, src) != "require" {
        return None;
    }
    let args = node.child_by_field_name("arguments")?;
    let mut paseo = args.walk();
    let mut named = args.named_children(&mut paseo);
    let unico = match (named.next(), named.next()) {
        (Some(solo), None) => solo,
        _ => return None,
    };
    if unico.kind() != "string" {
        return None;
    }
    let lit = string_value(unico, src)?;
    if lit.is_empty() {
        None
    } else {
        Some(lit)
    }
}

/// T-RUST-19FA: `true` cuando el especificador puede nombrar un paquete
/// (pelado o con scope, `node:` incluido): los relativos, los `#…` de
/// `package.json`, los absolutos y los alias de scope vacío (`@/…`)
/// nunca son paquetes externos con certeza, así que sus sitios ni
/// siquiera llevan la marca (quedan byte a byte como hoy).
fn spec_marcable(spec: &str) -> bool {
    if spec.is_empty()
        || spec.starts_with('.')
        || spec.starts_with('/')
        || spec.starts_with('#')
    {
        return false;
    }
    if let Some(resto) = spec.strip_prefix('@') {
        return match resto.split_once('/') {
            Some((scope, pkg)) => {
                !scope.is_empty() && !pkg.split('/').next().unwrap_or("").is_empty()
            }
            None => false,
        };
    }
    true
}

/// T-RUST-19FA: nombres que este archivo liga con un `require("spec")` →
/// especificador crudo. Vale el objeto entero (`const R = require(…)`) y
/// el desestructurado (`const { a, b: c } = require(…)` → `a`, `c`). Solo
/// `variable_declarator`: una asignación pelada o un patrón anidado no
/// ligan nombres que el grafo pueda seguir sin inventar.
fn enlaces_require(nodes: &[Node], src: &str) -> BTreeMap<String, String> {
    let mut mapa: BTreeMap<String, String> = BTreeMap::new();
    for &n in nodes {
        if n.kind() != "variable_declarator" {
            continue;
        }
        let Some(valor) = n.child_by_field_name("value") else {
            continue;
        };
        let Some(spec) = spec_de_require_llamada(valor, src) else {
            continue;
        };
        let Some(nombre) = n.child_by_field_name("name") else {
            continue;
        };
        match nombre.kind() {
            "identifier" => {
                let local = text(nombre, src);
                if !local.is_empty() {
                    mapa.entry(local.to_owned()).or_insert_with(|| spec.clone());
                }
            }
            "object_pattern" => {
                for h in children_of(nombre) {
                    let local = match h.kind() {
                        "shorthand_property_identifier_pattern" => text(h, src).to_owned(),
                        "pair_pattern" => h
                            .child_by_field_name("value")
                            .filter(|v| v.kind() == "identifier")
                            .map(|v| text(v, src).to_owned())
                            .unwrap_or_default(),
                        _ => String::new(),
                    };
                    if !local.is_empty() {
                        mapa.entry(local).or_insert_with(|| spec.clone());
                    }
                }
            }
            _ => {}
        }
    }
    mapa
}

/// T-RUST-19FS (punto 2): los nombres que un `.js` liga desestructurando
/// un `require("spec")` (`const { a, b: c } = require(…)` → `(a, a, spec)`,
/// `(c, b, spec)`), para que el grafo los resuelva por módulo igual que un
/// import. Solo desestructurados: el objeto entero (`const R = require(…)`)
/// ya viaja en [`enlaces_require`] como receptor de sus miembros.
fn enlaces_require_destructurado(
    nodes: &[Node],
    src: &str,
) -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for &n in nodes {
        if n.kind() != "variable_declarator" {
            continue;
        }
        let Some(valor) = n.child_by_field_name("value") else {
            continue;
        };
        let Some(spec) = spec_de_require_llamada(valor, src) else {
            continue;
        };
        let Some(nombre) = n.child_by_field_name("name") else {
            continue;
        };
        if nombre.kind() != "object_pattern" {
            continue;
        }
        for h in children_of(nombre) {
            match h.kind() {
                "shorthand_property_identifier_pattern" => {
                    let local = text(h, src).to_owned();
                    if !local.is_empty() {
                        out.push((local.clone(), local, spec.clone()));
                    }
                }
                "pair_pattern" => {
                    let importado = h
                        .child_by_field_name("key")
                        .map(|k| text(k, src).to_owned())
                        .unwrap_or_default();
                    let local = h
                        .child_by_field_name("value")
                        .filter(|v| v.kind() == "identifier")
                        .map(|v| text(v, src).to_owned())
                        .unwrap_or_default();
                    if !local.is_empty() && !importado.is_empty() {
                        out.push((local, importado, spec.clone()));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// T-RUST-19FA: la raíz de la cadena receptora de un acceso (`a.b.c`,
/// `a["b"].c` → el nodo `a`): sube por `object` mientras haya cadena.
fn raiz_de_cadena(mut nodo: Node) -> Node {
    loop {
        match nodo.kind() {
            "member_expression" | "subscript_expression" => {
                match nodo.child_by_field_name("object") {
                    Some(obj) => nodo = obj,
                    None => return nodo,
                }
            }
            _ => return nodo,
        }
    }
}

/// T-RUST-19FA: `true` cuando un ámbito que envuelve a `raiz` liga su
/// mismo nombre (parámetro, declaración del cuerpo, `catch` o `for-in/of`):
/// ese `path` es un valor local, no el paquete importado. Ante la duda
/// tapa, y el sitio se resuelve como sin la marca. `memo` guarda la
/// respuesta por ámbito y nombre: un cuerpo grande se recorre una vez.
fn tapado_por_un_local(
    raiz: Node,
    src: &str,
    memo: &mut BTreeMap<(usize, String), bool>,
) -> bool {
    let nombre = text(raiz, src);
    let mut cur = raiz;
    while let Some(p) = cur.parent() {
        let liga = |campo: &str| {
            p.child_by_field_name(campo)
                .is_some_and(|pat| names_of_pattern(pat, src).contains(nombre))
        };
        let tapa = match p.kind() {
            "catch_clause" => liga("parameter"),
            "for_in_statement" => liga("left"),
            k if opens_other_scope(k) => *memo
                .entry((p.id(), nombre.to_owned()))
                .or_insert_with(|| {
                    nombres_ligados_de_funcion(p, src).contains(nombre)
                        || declara_nombre_en_cuerpo(p, nombre, src)
                }),
            _ => false,
        };
        if tapa {
            return true;
        }
        cur = p;
    }
    false
}

/// T-RUST-19FA: el especificador del módulo que nombra la raíz de una
/// cadena: un nombre ligado a un import o a un `require` del archivo (sin
/// un local que lo tape), o la propia llamada `require("spec")`.
fn spec_de_raiz(
    raiz: Node,
    src: &str,
    receptores: &BTreeMap<String, String>,
    memo: &mut BTreeMap<(usize, String), bool>,
) -> Option<String> {
    if raiz.kind() != "identifier" {
        return spec_de_require_llamada(raiz, src);
    }
    // T-RUST-19FG: la marca del receptor ligado vale para todo
    // especificador, también el relativo: sin ella, `ns.f()` con un
    // módulo propio y `valor.f()` con un valor desconocido viajaban
    // indistinguibles y el grafo no podía dejar firme solo el primero.
    // La certeza de externo sigue decidiéndola el grafo (19FA).
    let spec = receptores.get(text(raiz, src))?;
    (!tapado_por_un_local(raiz, src, memo)).then(|| spec.clone())
}

/// T-RUST-19FA: el especificador del que cuelga el acceso cuyo miembro es
/// `propiedad` (un hijo de su `member_expression`): la raíz de la cadena
/// es un nombre ligado a un import (valor, default, namespace o
/// `require`) del archivo, o la propia llamada `require("spec")`. Sin
/// raíz ligada no hay especificador: el sitio queda como hoy.
fn spec_receptor_de_propiedad(
    propiedad: Node,
    src: &str,
    receptores: &BTreeMap<String, String>,
    memo: &mut BTreeMap<(usize, String), bool>,
) -> Option<String> {
    let padre = propiedad.parent()?;
    if padre.kind() != "member_expression" {
        return None;
    }
    let obj = padre.child_by_field_name("object")?;
    spec_de_raiz(raiz_de_cadena(obj), src, receptores, memo)
}

/// The exported name behind `X` in `X.m`, when `X` is a named import and the
/// member hangs directly from it.
fn importado_receptor<'a>(
    propiedad: Node,
    src: &str,
    importados: &'a BTreeMap<String, (String, String)>,
) -> Option<&'a str> {
    let obj = propiedad.parent()?.child_by_field_name("object")?;
    if obj.kind() != "identifier" {
        return None;
    }
    importados.get(text(obj, src)).map(|(x, _)| x.as_str())
}

/// T-RUST-19FG: el nombre de la tabla constante local de la que cuelga
/// el acceso cuyo miembro es `propiedad`, cuando la raíz de la cadena
/// es esa tabla (sin un local que la tape) y el miembro está entre los
/// nombres que su valor nombra (`API.f` con `const API = { f }`). Sin
/// tabla o sin miembro, `None`: el origen del receptor no se conoce.
fn receptor_tabla_conocida(
    propiedad: Node,
    src: &str,
    tablas: &[ConstTable],
    memo: &mut BTreeMap<(usize, String), bool>,
) -> Option<String> {
    let padre = propiedad.parent()?;
    if padre.kind() != "member_expression" {
        return None;
    }
    let obj = padre.child_by_field_name("object")?;
    let raiz = raiz_de_cadena(obj);
    if raiz.kind() != "identifier" {
        return None;
    }
    let nombre_raiz = text(raiz, src);
    let miembro = text(propiedad, src);
    let tabla = tablas.iter().find(|t| t.name == nombre_raiz)?;
    // Vuelta 4: manda la clave escrita cuando difiere del valor.
    let tiene = tabla
        .members
        .iter()
        .any(|m| m.key == miembro || (m.key.is_empty() && m.name == miembro));
    if !tiene {
        return None;
    }
    (!tapado_por_un_local(raiz, src, memo)).then(|| nombre_raiz.to_owned())
}

/// T-RUST-19FK (punto 4): `true` cuando el `property_identifier` es
/// el nombre que una declaración está creando —miembro de enum
/// (con o sin valor), propiedad o método de una clase, propiedad o
/// método de una interfaz o de un tipo, o la clave de una
/// desestructuración— y no un acceso a una propiedad existente.
fn es_declaracion_de_propiedad(padre: Option<Node>) -> bool {
    padre.is_some_and(|p| {
        matches!(
            p.kind(),
            "enum_assignment"
                | "enum_body"
                | "public_field_definition"
                | "method_definition"
                | "accessor_definition"
                | "abstract_property_definition"
                | "property_signature"
                | "method_signature"
                | "abstract_method_signature"
                | "pair_pattern"
        )
    })
}

/// T-RUST-19FK retorno (casos 3 y 4): el especificador literal de un
/// `import("spec")` pelado tras desenvolver paréntesis y `await`
/// (`(await import("…")).K`, `const { K: Otra } = await import("…")`).
/// Solo la llamada misma: un receptor ligado por variable no cuenta
/// (eso lo fija el candado de `ts_dynamic_then_19ex.rs`).
fn spec_import_pelado_de(nodo: Node, src: &str) -> Option<String> {
    let mut cur = nodo;
    loop {
        match cur.kind() {
            "parenthesized_expression" | "await_expression" => {
                cur = cur.named_child(0)?;
            }
            _ => break,
        }
    }
    dynamic_import_literal(cur, src)
}

/// T-RUST-19FK retorno (caso 3): si `clave` es la clave de un par del
/// patrón de un `const { clave: local } = [await] import("spec")`, el
/// literal del especificador: la clave nombra un miembro del módulo
/// importado, como la de un `require` desestructurado.
fn spec_clave_import_dinamico(clave: Node, src: &str) -> Option<String> {
    let par = clave.parent()?;
    if par.kind() != "pair_pattern" {
        return None;
    }
    let patron = par.parent()?;
    if patron.kind() != "object_pattern" {
        return None;
    }
    let declarador = patron.parent()?;
    if declarador.kind() != "variable_declarator" {
        return None;
    }
    let valor = declarador.child_by_field_name("value")?;
    spec_import_pelado_de(valor, src)
}

/// T-RUST-19FK retorno (caso 5): si `propiedad` cuelga de un
/// `import("spec").T`, el literal del especificador del `import_type`.
fn spec_tipo_import(propiedad: Node, src: &str) -> Option<String> {
    let padre = propiedad.parent()?;
    if padre.kind() != "import_type" {
        return None;
    }
    let args = padre
        .child_by_field_name("arguments")
        .or_else(|| children_of(padre).into_iter().find(|h| h.kind() == "arguments"))?;
    let arg = args.named_child(0)?;
    string_value(arg, src).filter(|s| !s.is_empty())
}

/// T-RUST-19FA: si `clave` es la clave de un par del patrón de un
/// `const { clave: local } = require("spec")`, su especificador. La
/// clave no es un uso del homónimo: es el nombre de la propiedad pedida
/// al módulo requerido.
fn spec_clave_require(clave: Node, src: &str) -> Option<String> {
    let par = clave.parent()?;
    if par.kind() != "pair_pattern" {
        return None;
    }
    let patron = par.parent()?;
    if patron.kind() != "object_pattern" {
        return None;
    }
    let declarador = patron.parent()?;
    if declarador.kind() != "variable_declarator" {
        return None;
    }
    let valor = declarador.child_by_field_name("value")?;
    spec_de_require_llamada(valor, src)
}

/// T-RUST-19FA: el especificador de la reexportación de la que cuelga el
/// identificador (`export { z } from "spec"`, `export * as ns from
/// "spec"`). Solo se sube por la cláusula misma: un identificador del
/// cuerpo exportado no hereda ningún especificador.
fn spec_reexport_de(id: Node, src: &str) -> Option<String> {
    let mut nodo = id.parent()?;
    for _ in 0..4 {
        match nodo.kind() {
            "export_statement" => {
                let fuente = nodo.child_by_field_name("source")?;
                return string_value(fuente, src);
            }
            "export_specifier" | "export_clause" | "namespace_export" => {
                nodo = nodo.parent()?;
            }
            _ => return None,
        }
    }
    None
}

fn empuja_export(tablas: &mut [ConstTable], local: &str, exportado: &str) {
    for t in tablas.iter_mut() {
        if t.name == local && !t.exports.iter().any(|e| e == exportado) {
            t.exports.push(exportado.to_owned());
        }
    }
}

/// T-RUST-19EY: las constantes de nivel de módulo que no son funciones
/// (hijas directas del programa o de un `export`), con los nombres que
/// su valor nombra. Devuelve también los ids de esos valores para que
/// el paseo de usos no los cuente como usos de otra constante. Un
/// `let`/`var` o una constante dentro de una función quedan fuera.
fn tablas_constantes(
    raiz: Node,
    src: &str,
    ns: &BTreeMap<String, String>,
    dinamicos: &BTreeMap<String, String>,
    tipos: &BTreeMap<String, (String, String)>,
    tipos_ns: &BTreeMap<String, String>,
    augmentacion: &[(usize, usize)],
) -> (Vec<ConstTable>, BTreeSet<usize>) {
    let mut tablas: Vec<ConstTable> = Vec::new();
    let mut saltar: BTreeSet<usize> = BTreeSet::new();
    // T-RUST-19HD (vueltas 2-3, juntas): a la ejecución pelada de un
    // `Object.assign` solo se acota a un nombre calificado (función,
    // clase, constante funcional o importado) y solo una función o
    // constante funcional (`apta`, con su línea) recibe piezas como
    // instrucción. El resto, entero como hoy.
    let mut calificadas: BTreeSet<String> = BTreeSet::new();
    let mut apta: BTreeMap<String, u32> = BTreeMap::new();
    {
        let imports_top: Vec<Node> = children_of(raiz)
            .into_iter()
            .filter(|h| h.kind() == "import_statement")
            .collect();
        calificadas.extend(importes_valor(&imports_top, src, true).into_keys());
        for hijo in children_of(raiz) {
            let mut decls: Vec<Node> = Vec::new();
            if hijo.kind() == "export_statement" {
                decls.extend(children_of(hijo).into_iter().filter(|h| h.is_named()));
            } else {
                decls.push(hijo);
            }
            for decl in decls {
                match decl.kind() {
                    "function_declaration" | "generator_function_declaration" => {
                        if let Some(nm) = declared_name(decl, src) {
                            apta.entry(nm.clone()).or_insert_with(|| linea_de(decl));
                            calificadas.insert(nm);
                        }
                    }
                    "class_declaration" | "abstract_class_declaration" => {
                        if let Some(nm) = declared_name(decl, src) {
                            calificadas.insert(nm);
                        }
                    }
                    "lexical_declaration" => {
                        for d in children_of(decl) {
                            if d.kind() == "variable_declarator" && is_functional(d, src) {
                                if let Some(nm) = declared_name(d, src) {
                                    apta.entry(nm.clone()).or_insert_with(|| linea_de(d));
                                    calificadas.insert(nm);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    for hijo in children_of(raiz) {
        let decl = if hijo.kind() == "export_statement" {
            children_of(hijo)
                .into_iter()
                .find(|h| h.is_named() && h.kind() == "lexical_declaration")
        } else if hijo.kind() == "lexical_declaration" {
            Some(hijo)
        } else {
            None
        };
        let Some(lex) = decl else { continue };
        let es_const = children_of(lex)
            .iter()
            .any(|c| !c.is_named() && c.kind() == "const");
        if !es_const {
            continue;
        }
        for d in children_of(lex) {
            if d.kind() != "variable_declarator" {
                continue;
            }
            if !augmentacion.is_empty() && bajo_augmentacion(d, augmentacion) {
                continue;
            }
            let Some(nombre_nodo) = d.child_by_field_name("name") else {
                continue;
            };
            if nombre_nodo.kind() != "identifier" {
                continue;
            }
            let nombre = text(nombre_nodo, src).to_owned();
            if nombre.is_empty() || tablas.iter().any(|t| t.name == nombre) {
                continue;
            }
            let Some(valor) = d.child_by_field_name("value") else {
                continue;
            };
            if is_functional(d, src) {
                continue;
            }
            let mut members: Vec<ConstMember> = Vec::new();
            let mut usos_vacios: Vec<ConstUse> = Vec::new();
            // Vuelta 2: un objeto con spread o clave calculada en la
            // superficie no se acota por pieza (como hoy, entero).
            // Vuelta 3: la forma declarada `const Caja =
            // Object.assign(Raiz, { … })`: se anota la raíz calificada
            // del primer argumento y, si alguna fuente no es llana, la
            // tabla queda opaca como en la vuelta 2 (entero, como hoy).
            // Vuelta 5 (P3): con la tabla opaca no se deduplica por clave.
            let mut opaca = objeto_opaco(valor);
            let mut raiz_tabla = String::new();
            if let Some(args) = argumentos_assign(valor, src).filter(|a| a.len() >= 2) {
                if args[1..].iter().any(|f| !fuente_assign_llana(*f)) {
                    opaca = true;
                }
                raiz_tabla =
                    nombre_raiz_assign(args[0], src, &calificadas).unwrap_or_default();
            }
            let ctx = PaseoCtx {
                ns,
                dinamicos,
                tipos,
                tipos_ns,
                candidatos: &BTreeSet::new(),
                reasignados: &BTreeSet::new(),
                saltar: &BTreeSet::new(),
                augmentacion,
                miembros: true,
                claves: true,
                dedup: !opaca && un_solo_objeto(valor, src),
            };
            let dyn_vacio: BTreeMap<String, (String, bool)> = BTreeMap::new();
            paseo_valor(
                valor,
                src,
                &BTreeSet::new(),
                &dyn_vacio,
                0,
                &ctx,
                &mut members,
                &mut usos_vacios,
            );
            // T-RUST-19FL: la anotación de tipo del declarador también
            // nombra miembros de la constante (`const t: Record<…,
            // typeof Base> = …`).
            if let Some(tipo) = d.child_by_field_name("type") {
                paseo_tipo(
                    tipo,
                    src,
                    &BTreeSet::new(),
                    &dyn_vacio,
                    0,
                    &ctx,
                    &mut members,
                    &mut usos_vacios,
                );
            }
            saltar.insert(valor.id());
            tablas.push(ConstTable {
                name: nombre,
                line: linea_de(d),
                members,
                exports: Vec::new(),
                opaque: opaca,
                root: raiz_tabla,
            });
        }
    }
    // T-RUST-19HD (vuelta 2): `Object.assign(destino, { … })` a nivel
    // de módulo suma piezas a la tabla del destino declarado en este
    // archivo (una `const` ya tabla, una `const` funcional o una
    // función: el componente con subcomponentes). Así
    // `<Caja.Titulo/>`, `<Caja.Titulo>…</Caja.Titulo>` y
    // `Caja.Titulo` acotan a `Titulo` en el mismo archivo y en otro,
    // como si las piezas vinieran del literal. Una fuente que no es
    // un objeto llano (spread, clave calculada o no-objeto) no aporta
    // piezas y deja la tabla opaca: entero, como hoy.
    // Destino no declarado aquí o asignación dentro de una función:
    // como hoy. Vuelta 3: si el destino mismo califica (función o
    // constante funcional declarada aquí), se anota como raíz —su
    // ejecución pelada queda acotada a él—; un destino objeto llano o
    // pasar la tabla entera como valor siguen el alcance de hoy.
    {
        let sin_candidatos: BTreeSet<String> = BTreeSet::new();
        let sin_saltar: BTreeSet<usize> = BTreeSet::new();
        let dyn_vacio: BTreeMap<String, (String, bool)> = BTreeMap::new();
        let ctx = PaseoCtx {
            ns,
            dinamicos,
            tipos,
            tipos_ns,
            candidatos: &sin_candidatos,
            reasignados: &sin_candidatos,
            saltar: &sin_saltar,
            augmentacion,
            miembros: true,
            claves: true,
            dedup: true,
        };
        // Vuelta 5 (P3): claves por grupo (la declaración es el grupo 0 y
        // cada instrucción `Object.assign` el suyo). Dentro de un grupo
        // manda la última pieza; si la misma clave sale en dos grupos no
        // se inventa un uso firme nuevo: no acota a nadie en esa clave.
        let mut grupos: BTreeMap<usize, Vec<BTreeSet<String>>> = BTreeMap::new();
        for (i, t) in tablas.iter().enumerate() {
            grupos.insert(
                i,
                vec![t
                    .members
                    .iter()
                    .filter(|m| !m.key.is_empty())
                    .map(|m| m.key.clone())
                    .collect()],
            );
        }
        for hijo in children_of(raiz) {
            if hijo.kind() != "expression_statement" {
                continue;
            }
            let Some(call) = children_of(hijo)
                .into_iter()
                .find(|h| h.is_named() && h.kind() != "comment")
            else {
                continue;
            };
            if !augmentacion.is_empty() && bajo_augmentacion(call, augmentacion) {
                continue;
            }
            let Some(args) = argumentos_assign(call, src) else { continue };
            let Some(destino_nodo) = args
                .first()
                .and_then(|a| sin_envoltura(*a))
                .filter(|d| args.len() >= 2 && d.kind() == "identifier")
            else {
                continue;
            };
            let destino = text(destino_nodo, src).to_owned();
            let idx = match tablas.iter().position(|t| t.name == destino) {
                Some(i) => i,
                None => match apta.get(&destino) {
                    Some(&linea) => {
                        tablas.push(ConstTable {
                            name: destino.clone(),
                            line: linea,
                            members: Vec::new(),
                            exports: Vec::new(),
                            opaque: false,
                            root: String::new(),
                        });
                        tablas.len() - 1
                    }
                    None => continue,
                },
            };
            grupos.entry(idx).or_insert_with(|| vec![BTreeSet::new()]);
            let mut tmp_members: Vec<ConstMember> = Vec::new();
            for fuente in &args[1..] {
                if !fuente_assign_llana(*fuente) {
                    tablas[idx].opaque = true;
                    continue;
                }
                paseo_objeto_con_claves(
                    *fuente,
                    src,
                    &sin_candidatos,
                    &dyn_vacio,
                    &ctx,
                    &mut tmp_members,
                );
            }
            let claves_grupo: BTreeSet<String> = tmp_members
                .iter()
                .filter(|m| !m.key.is_empty())
                .map(|m| m.key.clone())
                .collect();
            tablas[idx].members.extend(tmp_members);
            grupos
                .entry(idx)
                .or_insert_with(|| vec![BTreeSet::new()])
                .push(claves_grupo);
            // Vuelta 3: el primer argumento de esta llamada es el
            // propio destino; si califica y la tabla aún no tiene raíz
            // (una forma declarada anterior ya fijó la suya), queda
            // anotado para la ejecución pelada de la vuelta 3.
            if tablas[idx].root.is_empty() && calificadas.contains(&destino) {
                tablas[idx].root = destino.clone();
            }
        }
        for (idx, gs) in &grupos {
            let Some(tabla) = tablas.get_mut(*idx) else {
                continue;
            };
            if tabla.opaque {
                continue;
            }
            let mut vistas: BTreeSet<&str> = BTreeSet::new();
            let mut ambiguas: BTreeSet<String> = BTreeSet::new();
            for g in gs {
                for k in g {
                    if !vistas.insert(k.as_str()) {
                        ambiguas.insert(k.clone());
                    }
                }
            }
            if !ambiguas.is_empty() {
                tabla
                    .members
                    .retain(|m| m.key.is_empty() || !ambiguas.contains(m.key.as_str()));
            }
        }
    }
    // Nombres exportados locales de cada tabla (`export const T`,
    // `export { T }`, `export { T as X }`): el grafo vuelve de ahí a la
    // declaración. El alias `default` vive en `default_exports`.
    for hijo in children_of(raiz) {
        if hijo.kind() != "export_statement" || hijo.child_by_field_name("source").is_some() {
            continue;
        }
        for h in children_of(hijo) {
            if h.is_named() && h.kind() == "lexical_declaration" {
                for d in children_of(h) {
                    if d.kind() == "variable_declarator" {
                        if let Some(nm) = declared_name(d, src) {
                            empuja_export(&mut tablas, &nm, &nm);
                        }
                    }
                }
            } else if h.kind() == "export_clause" {
                for esp in children_of(h) {
                    if esp.kind() != "export_specifier" {
                        continue;
                    }
                    let Some(local) = esp
                        .child_by_field_name("name")
                        .map(|x| text(x, src).to_owned())
                    else {
                        continue;
                    };
                    let exp = esp
                        .child_by_field_name("alias")
                        .map(|x| text(x, src).to_owned())
                        .unwrap_or_else(|| local.clone());
                    if exp != "default" {
                        empuja_export(&mut tablas, &local, &exp);
                    }
                }
            }
        }
    }
    (tablas, saltar)
}

/// T-RUST-19EY: usos en ejecución de nombres plausibles de constante en
/// el archivo (tablas propias e importados por nombre), con el alcance
/// del paseo léxico. El grafo descarta los que no resuelven a una tabla.
fn usos_constantes(
    raiz: Node,
    src: &str,
    ns: &BTreeMap<String, String>,
    dinamicos: &BTreeMap<String, String>,
    tipos: &BTreeMap<String, (String, String)>,
    tipos_ns: &BTreeMap<String, String>,
    candidatos: &BTreeSet<String>,
    reasignados: &BTreeSet<String>,
    saltar: &BTreeSet<usize>,
    augmentacion: &[(usize, usize)],
) -> Vec<ConstUse> {
    let mut uses: Vec<ConstUse> = Vec::new();
    let mut members: Vec<ConstMember> = Vec::new();
    let ctx = PaseoCtx {
        ns,
        dinamicos,
        tipos,
        tipos_ns,
        candidatos,
        reasignados,
        saltar,
        augmentacion,
        miembros: false,
        claves: false,
        dedup: false,
    };
    // T-RUST-19FL: los enlaces dinámicos del nivel de programa valen
    // como ámbito inicial del paseo.
    let dyn_inicial = dinamicos_declarados_en(raiz, src);
    paseo_valor(
        raiz,
        src,
        &BTreeSet::new(),
        &dyn_inicial,
        0,
        &ctx,
        &mut members,
        &mut uses,
    );
    uses
}

/// Extract one TypeScript/TSX source text into [`FileFacts`].
///
/// The pathless entry keeps the TSX grammar, as before (T-RUST-19FO keeps
/// it unchanged): callers without a path get exactly today's facts. The
/// path-aware entry ([`extract_typescript_for_path`]) chooses the grammar
/// by extension instead.
pub fn extract_typescript(src: &str) -> Option<FileFacts> {
    extract_with_rel(src, None)
}

/// Path-aware TypeScript entry (T-RUST-18B): `extract_typescript` plus the
/// Astro endpoint decorators when `rel` is one. Path-agnostic callers
/// (`extract_typescript`, `extract_for_language`) are unchanged. Since
/// T-RUST-19FO the grammar is chosen by extension ([`parse_para_rel`]):
/// `.ts`/`.mts`/`.cts` parse as TypeScript, everything else as TSX.
pub fn extract_typescript_for_path(rel: &str, src: &str) -> Option<FileFacts> {
    extract_with_rel(src, Some(rel))
}

/// Whether `rel` is a plain-TypeScript extension (T-RUST-19FO): `.ts`,
/// `.mts` or `.cts` (a `.d.ts` ends in `.ts` and counts too). Everything
/// else — `.tsx`, `.jsx`, `.js`, `.mjs`, `.cjs`, `.astro`, the rest —
/// keeps the TSX grammar it had.
fn es_extension_ts(rel: &str) -> bool {
    rel.ends_with(".ts") || rel.ends_with(".mts") || rel.ends_with(".cts")
}

/// The TS grammar for `rel` (T-RUST-19FO, the one place both TypeScript
/// readers pick it: [`extract_with_rel`] here and `seams::scan_typescript`).
/// `.ts`/`.mts`/`.cts` read with `LANGUAGE_TYPESCRIPT`, where `<Tipo>valor`
/// is a type assertion; every other path reads with `LANGUAGE_TSX`, where
/// it would be a JSX tag. `None` (no path) is TSX, as the pathless entry
/// always was.
pub(crate) fn gramatica_para(rel: Option<&str>) -> tree_sitter::Language {
    if rel.is_some_and(es_extension_ts) {
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
    } else {
        tree_sitter_typescript::LANGUAGE_TSX.into()
    }
}

fn parse_con(language: tree_sitter::Language, src: &str) -> Option<tree_sitter::Tree> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&language).ok()?;
    parser.parse(src, None)
}

/// Parse `src` with the grammar for `rel` (T-RUST-19FO). Trap: a `.ts`
/// carrying JSX by mistake does not compile under the TypeScript grammar
/// but does under TSX — when the chosen grammar leaves syntax errors and
/// TSX leaves none, the TSX tree wins, exactly as today, so the file is
/// never lost over the switch. The normal case parses once; the second
/// parse happens only in that trap.
pub(crate) fn parse_para_rel(rel: &str, src: &str) -> Option<tree_sitter::Tree> {
    let tree = parse_con(gramatica_para(Some(rel)), src)?;
    if es_extension_ts(rel) && tree.root_node().has_error() {
        if let Some(tsx) = parse_con(tree_sitter_typescript::LANGUAGE_TSX.into(), src) {
            if !tsx.root_node().has_error() {
                return Some(tsx);
            }
        }
    }
    Some(tree)
}

fn extract_with_rel(src: &str, rel: Option<&str>) -> Option<FileFacts> {
    let tree = match rel {
        Some(rel) => parse_para_rel(rel, src)?,
        None => parse_con(gramatica_para(None), src)?,
    };
    let root = tree.root_node();
    let nodes = crate::walk_nodes(root);
    // T-OPT-01: una búsqueda de augmentación por archivo, no por nodo.
    let augmentacion = rangos_augmentacion(&nodes);
    let mut decorators: Vec<DecoratorEntry> = Vec::new();
    if let Some(rel) = rel {
        if is_astro_endpoint_path(rel) {
            decorators.extend(astro_exported_verbs(&nodes, src).into_iter().map(
                |(line, name)| DecoratorEntry {
                    line,
                    name,
                    decorators: vec![ASTRO_ROUTE_DECORATOR.to_owned()],
                },
            ));
        }
        if is_react_router_root_path(rel) {
            decorators.extend(root_framework_exports(&nodes, src).into_iter().map(
                |(line, name)| DecoratorEntry {
                    line,
                    name,
                    decorators: vec![REACT_ROUTER_ROOT_DECORATOR.to_owned()],
                },
            ));
        }
    }

    // T-RUST-19FF (punto 1): firmas de sobrecarga suprimidas antes del
    // inventario (quedan el cuerpo, o la primera firma si no hay cuerpo).
    let firmas_suprimidas = firmas_sobrecarga_suprimidas(root, src);
    // Inventory, walk order first (`ts.py:_build` step 1).
    let mut symbols_walk: Vec<SymbolFact> = Vec::new();
    let mut por_nodo: BTreeMap<(u32, String), Node> = BTreeMap::new();
    let mut method_owners: Vec<MethodOwner> = Vec::new();
    for &n in &nodes {
        let kind = if let Some(k) = declares_kind(n.kind()) {
            k
        } else if n.kind() == "variable_declarator" && is_functional(n, src) {
            "function"
        } else if ts_receptores::es_metodo(n, src) {
            "function"
        } else {
            continue;
        };
        // T-RUST-19AG: la augmentación (`declare module "pkg"`) no declara
        // nada del archivo: el módulo citado es el dueño. T-OPT-01: la
        // condición barata de arriba descarta casi todos los nodos antes de
        // mirar la augmentación.
        if bajo_augmentacion(n, &augmentacion) {
            continue;
        }
        let miembro = ts_receptores::nombre_miembro(n, src).map(str::to_owned);
        let Some(name) = miembro.clone().or_else(|| declared_name(n, src)).filter(|s| !s.is_empty())
        else {
            continue;
        };
        if firmas_suprimidas.contains(&n.id()) {
            continue;
        }
        let line = match miembro {
            Some(_) => ts_receptores::linea_de_miembro(n),
            None => (n.start_position().row + 1) as u32,
        };
        let end = (n.end_position().row + 1) as u32;
        if miembro.is_some() {
            method_owners.push(MethodOwner {
                line,
                name: name.clone(),
                owner: ts_receptores::clase_de(n, src).unwrap_or_default().to_owned(),
            });
        }
        por_nodo.insert((line, name.clone()), n);
        symbols_walk.push(SymbolFact {
            name,
            kind: kind.to_owned(),
            line,
            end,
            module: String::new(),
        });
    }
    // `TSProject` sorts each file's symbols tightest-first (stable) before
    // anything consumes them; the golden export comes from that list, so the
    // facts keep that order rather than raw walk order.
    let mut symbols = symbols_walk;
    symbols.sort_by_key(|s| s.end - s.line);

    // Lexical scope (`_map_reach_ts`): own bound names first, then the
    // line-containment inheritance from enclosing symbols.
    let own: Vec<BTreeSet<String>> = symbols
        .iter()
        .map(|s| match por_nodo.get(&(s.line, s.name.clone())) {
            Some(n) => ts_bound(reach_of(*n), src),
            None => BTreeSet::new(),
        })
        .collect();
    let mut locales: Vec<LocaleScope> = Vec::new();
    for (i, s) in symbols.iter().enumerate() {
        let mut inherited = own[i].clone();
        for (j, other) in symbols.iter().enumerate() {
            if i != j && other.line < s.line && s.end <= other.end {
                inherited.extend(own[j].iter().cloned());
            }
        }
        if !inherited.is_empty() {
            locales.push(LocaleScope {
                line: s.line,
                name: s.name.clone(),
                names: inherited.into_iter().collect(),
            });
        }
    }
    locales.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));

    // Reference sites (`oracle_dump._ts_ref_sites`, mirroring `_analyze_ts`).
    let mut ref_sites: Vec<RefSite> = Vec::new();
    // T-RUST-18M: what this file default-exports, in walk order.
    let mut default_exports: Vec<String> = Vec::new();
    // T-RUST-18T (retorno M-474): what this file exports by name, in walk
    // order (the homonym view only counts exported, non-default functions).
    let mut named_exports: Vec<String> = Vec::new();
    // T-RUST-19FF (punto 3): exportado → local (`export { a as b }`).
    let mut export_aliases: BTreeMap<String, String> = BTreeMap::new();
    // T-RUST-18V: relative specs this file indexes with a non-literal key
    // (`controller[name]` where `controller` is an imported module). Only
    // then do same-file text literals count as uses of that module's
    // exports; without dynamic indexing no text revives anything.
    let importados = modulos_importados(&nodes, src);
    // T-RUST-19AG espejo (`import { X }` + `type X` local): la sombra local
    // de tipo gana el nombre en posición de tipo. El enlace de valor no
    // existe (fuera del mapa: ningún sitio de tipo lo sigue) y los sitios
    // de valor llevan el spec en `path` (el grafo resuelve por módulo,
    // nunca por el enlace). Regla estructural: decide la coincidencia
    // valor-importado + tipo-local, nunca el nombre.
    let tipos_locales: BTreeSet<String> = symbols
        .iter()
        .filter(|s| s.kind == "type")
        .map(|s| s.name.clone())
        .collect();
    let mut valor_importado = importes_valor(&nodes, src, true);
    let mut especs_sombra: BTreeMap<String, String> = BTreeMap::new();
    valor_importado.retain(|local, (_, spec)| {
        if tipos_locales.contains(local) {
            especs_sombra.insert(local.clone(), spec.clone());
            false
        } else {
            true
        }
    });
    // T-RUST-19B: imports estáticos no relativos (`@/…`, `react`): el
    // especificador crudo viaja en `path` (lo resuelve el grafo contra el
    // tsconfig) y el renombre/default en `alias` (el nombre importado, no
    // el local, es el que se busca en el archivo destino).
    let estaticos = importes_valor(&nodes, src, false);
    // T-RUST-19AG: enlaces solo-tipo (`import type …`): el espacio de
    // tipos del archivo. Los sitios en posición de tipo llevan su spec en
    // `path` (relativo o bare, como el de valor); los de valor nunca.
    let tipos = importes_tipo(&nodes, src);
    let mut alias: BTreeMap<String, String> = BTreeMap::new();
    for (local, (importado, _)) in &estaticos {
        if local != importado {
            alias.insert(local.clone(), importado.clone());
        }
    }
    // T-RUST-19AG: el rename solo-tipo no relativo también viaja en
    // `alias` (el grafo lo usa para buscar el importado en el destino);
    // el relativo no (fiel a la fila de valor: la verdad etiquetada solo
    // cubre relativos y no se toca).
    for (local, (importado, spec)) in &tipos {
        if local != importado
            && !spec.starts_with("./")
            && !spec.starts_with("../")
            && !alias.contains_key(local)
        {
            alias.insert(local.clone(), importado.clone());
        }
    }
    // T-RUST-19FA: receptores de módulo ligables en este archivo (nombre
    // local → especificador crudo): todo import de valor (nombrado,
    // default), los namespace (`* as ns`) y los ligados por `require`.
    // Solo alimentan la marca de especificador de los sitios de miembro
    // (`ns.x`, `R["x"]`): el grafo decide si el spec es con certeza un
    // paquete externo; si no, esos sitios se resuelven como hoy.
    let espacios_ns = espacios_de_import(&nodes, src, false);
    // T-RUST-19FL (retorno 1): namespaces solo-tipo, para `typeof b.X`
    // y `b.Tipo` en posición de tipo (nunca para valores).
    let espacios_tipo_ns = espacios_de_import(&nodes, src, true);
    let require_ligados = enlaces_require(&nodes, src);
    let mut receptores: BTreeMap<String, String> = BTreeMap::new();
    let mut tapados: BTreeMap<(usize, String), bool> = BTreeMap::new();
    for (local, (_, spec)) in &valor_importado {
        receptores.entry(local.clone()).or_insert_with(|| spec.clone());
    }
    for (local, spec) in &espacios_ns {
        receptores.entry(local.clone()).or_insert_with(|| spec.clone());
    }
    for (local, spec) in &require_ligados {
        receptores.entry(local.clone()).or_insert_with(|| spec.clone());
    }
    let mut idx_dinamicos: BTreeSet<String> = BTreeSet::new();
    // T-RUST-19H: candidatos a borde `<Suspense>`, en orden de walk.
    let mut candidatos_suspense: Vec<Node> = Vec::new();
    for &n in &nodes {
        if n.kind() != "subscript_expression" {
            continue;
        }
        let (Some(obj), Some(indice)) = (
            n.child_by_field_name("object"),
            n.child_by_field_name("index"),
        ) else {
            continue;
        };
        if obj.kind() == "identifier" && indice.kind() != "string" {
            if let Some(spec) = importados.get(text(obj, src)) {
                idx_dinamicos.insert(spec.clone());
            }
        }
    }
    // T-RUST-19EX: usos firmes de `import("<literal>").then(cb)` por nodo de
    // la llamada `.then`, y los ids de objeto/propiedad cuyos sitios
    // genéricos por nombre se suprimen (competerían con la constante
    // homónima que recibe el componente y volverían la arista ambigua).
    let mut then_usos: BTreeMap<usize, (String, Vec<(String, Node, bool)>)> = BTreeMap::new();
    let mut genericos_suprimidos: BTreeSet<usize> = BTreeSet::new();
    for &n in &nodes {
        if n.kind() != "call_expression" {
            continue;
        }
        if let Some((lit, usos, suprimir)) = usos_import_then(n, src) {
            genericos_suprimidos.extend(suprimir);
            if !usos.is_empty() {
                then_usos.insert(n.id(), (lit, usos));
            }
        }
    }
    // T-RUST-19FG: las tablas constantes se calculan antes del paseo de
    // sitios: un miembro de una tabla conocida (`API.f`) lleva la marca
    // de receptor conocido y no se confunde con un acceso sobre un
    // valor de origen desconocido.
    // T-RUST-19FL: espacios de nombres y desestructurados de un
    // `import("<literal>")` del propio archivo, para el paseo de
    // constantes (los sitios firmes de 18M/19EX no alcanzan a una
    // constante exportada). El namespace dinámico se suma al estático.
    let (dinamicos_bare, dinamicos_esp) = enlaces_dinamicos_archivo(&nodes, src);
    let mut ns_const = espacios_ns.clone();
    for (k, v) in &dinamicos_esp {
        ns_const.entry(k.clone()).or_insert_with(|| v.clone());
    }
    let (const_tables, valores_tabla) =
        tablas_constantes(
            root,
            src,
            &ns_const,
            &dinamicos_bare,
            &tipos,
            &espacios_tipo_ns,
            &augmentacion,
        );
    // T-RUST-19BE (rework): a site is a call only when the node is the
    // callee of a call/new expression (bare identifier or the member
    // expression carrying a property); type and field reads are not.
    // `<Comp/>` calls the component too; `<div>` names no function.
    let en_funcion = |node: Node| -> bool {
        node.parent().is_some_and(|p| {
            let campo = match p.kind() {
                "call_expression" => "function",
                "new_expression" => "constructor",
                // T-RUST-19HD (vuelta 3): la etiqueta de cierre nombra
                // al mismo componente ejecutado por la de apertura; sin
                // marcarla, un uso pelado multilínea no se distingue de
                // leer el valor entero en el grafo.
                "jsx_opening_element" | "jsx_self_closing_element" | "jsx_closing_element" => {
                    "name"
                }
                _ => return false,
            };
            p.child_by_field_name(campo).is_some_and(|f| f.id() == node.id())
                && (campo != "name" || !text(node, src).starts_with(|c: char| c.is_lowercase()))
        })
    };
    let propiedad_llamada = |node: Node| -> bool {
        node.parent()
            .is_some_and(|m| m.kind() == "member_expression" && en_funcion(m))
    };
    let add =
        |node: Node, fuerza: f64, lexico: bool, es_llamada: bool, sites: &mut Vec<RefSite>| {
            sites.push(RefSite {
                is_call: es_llamada,
                line: (node.start_position().row + 1) as u32,
                name: text(node, src).to_owned(),
                fuerza,
                lexico,
                path: String::new(),
                origin: String::new(),
            });
        };
    // T-RUST-19B: como `add`, pero el sitio de un nombre importado por un
    // estático no relativo lleva el especificador en `path` (el grafo lo
    // resuelve contra el tsconfig). Vale también para el enlace
    // (`import {f}` declara la dependencia de ese archivo); los usos de
    // atributo (`m.x`) no se anotan: nombran al receptor, no al import.
    let add_estatico =
        |node: Node, fuerza: f64, lexico: bool, es_llamada: bool, sites: &mut Vec<RefSite>| {
            let nombre = text(node, src).to_owned();
            // T-RUST-19AG espejo: bajo sombra el valor también lleva spec
            // (relativo incluido): el enlace no existe y el grafo resuelve el
            // uso de valor por módulo.
            let path = estaticos
                .get(&nombre)
                .map(|(_, spec)| spec.clone())
                // T-RUST-19FA: un nombre ligado por `require` no viaja
                // por el enlace de imports; su sitio lleva el
                // especificador marcado (el grafo no lo resuelve por
                // módulo: solo suprime homónimos si el paquete es con
                // certeza externo).
                .or_else(|| {
                    require_ligados.get(&nombre).filter(|spec| spec_marcable(spec)).map(|spec| {
                        format!("{}{spec}", mcview_facts::TS_SPEC_PATH_PREFIX)
                    })
                })
                .or_else(|| especs_sombra.get(&nombre).cloned())
                .unwrap_or_default();
            sites.push(RefSite {
                is_call: es_llamada,
                line: (node.start_position().row + 1) as u32,
                name: nombre,
                fuerza,
                lexico,
                path,
                origin: String::new(),
            });
        };
    // T-RUST-19FA: como `add`, pero el sitio lleva el especificador
    // marcado (`TS_SPEC_PATH_PREFIX` + spec): nombra algo que cuelga de
    // un módulo ajeno (miembro de namespace/`require`, subíndice o
    // cláusula de reexportación) sin que el grafo lo resuelva por
    // módulo. Solo afirma el origen; la certeza de externo la decide el
    // grafo contra los `package.json`.
    let add_marcado = |node: Node,
                       fuerza: f64,
                       lexico: bool,
                       es_llamada: bool,
                       spec: &str,
                       sites: &mut Vec<RefSite>| {
        sites.push(RefSite {
            is_call: es_llamada,
            line: (node.start_position().row + 1) as u32,
            name: text(node, src).to_owned(),
            fuerza,
            lexico,
            path: format!("{}{spec}", mcview_facts::TS_SPEC_PATH_PREFIX),
            origin: String::new(),
        });
    };
    // T-RUST-19AG: como `add_estatico`, pero por el espacio de tipos: el
    // sitio en posición de tipo lleva el spec del enlace solo-tipo y, si
    // no lo hay, el del estático de valor (un `import { X }` también trae
    // el significado tipo). Un uso de valor nunca lleva el spec de un
    // `import type`: el tipo importado no revive por el valor, ni el valor
    // local por el tipo.
    let add_tipo = |node: Node, fuerza: f64, lexico: bool, sites: &mut Vec<RefSite>| {
        let nombre = text(node, src).to_owned();
        // T-RUST-19AG espejo: bajo sombra local de tipo el sitio no lleva
        // spec (ni el de valor: el enlace tampoco existe) y el grafo lo
        // resuelve local por el pase global.
        let path = if especs_sombra.contains_key(&nombre) {
            String::new()
        } else {
            tipos
                .get(&nombre)
                .map(|(_, spec)| spec.clone())
                .or_else(|| estaticos.get(&nombre).map(|(_, spec)| spec.clone()))
                .unwrap_or_default()
        };
        sites.push(RefSite {
            is_call: false,
            line: (node.start_position().row + 1) as u32,
            name: nombre,
            fuerza,
            lexico,
            path,
            origin: String::new(),
        });
    };
    for &n in &nodes {
        match n.kind() {
            "identifier" => {
                // T-RUST-19EX: el `m` de un `m.X` ya cubierto por el sitio
                // firme con ruta no deja además el sitio genérico por nombre.
                if genericos_suprimidos.contains(&n.id()) {
                    continue;
                }
                let own_declaration = n
                    .parent()
                    .is_some_and(|p| declares_kind(p.kind()).is_some());
                if !own_declaration {
                    // T-RUST-19FK (punto 4): un identificador que liga
                    // (parámetro, `catch`, valor de una
                    // desestructuración, nombre de un declarador, lado
                    // izquierdo de un `for-in/of`) no es un uso del
                    // homónimo: viaja con la marca de declaración y el
                    // grafo omite el sitio entero. Los usos posteriores
                    // del nombre ligado siguen su sitio normal (y el
                    // recorte por locales del grafo).
                    let es_ligadura = match n.parent().map(|p| p.kind()) {
                        Some("catch_clause" | "pair_pattern" | "array_pattern" | "rest_pattern") => {
                            true
                        }
                        // T-RUST-19FK retorno (caso 1): en un
                        // `for_in_statement` solo liga el lado izquierdo
                        // (`left`); el del lado derecho (`for (const x
                        // of lista)`) es un uso del nombre que itera.
                        Some("for_in_statement") => n
                            .parent()
                            .and_then(|p| p.child_by_field_name("left"))
                            .is_some_and(|l| l.id() == n.id()),
                        // En un parámetro o patrón con defecto
                        // (`w = z`) solo el primer hijo nombrado
                        // liga; el valor por defecto es un uso.
                        Some(
                            "required_parameter"
                            | "optional_parameter"
                            | "assignment_pattern",
                        ) => n
                            .parent()
                            .and_then(|p| p.named_child(0))
                            .is_some_and(|l| l.id() == n.id()),
                        Some("variable_declarator") => n
                            .parent()
                            .and_then(|p| p.child_by_field_name("name"))
                            .is_some_and(|nm| nm.id() == n.id()),
                        _ => false,
                    };
                    if es_ligadura {
                        ref_sites.push(RefSite {
                            is_call: false,
                            line: (n.start_position().row + 1) as u32,
                            name: text(n, src).to_owned(),
                            fuerza: 1.0,
                            lexico: true,
                            path: String::new(),
                            origin: "decl-name".to_owned(),
                        });
                    } else if let Some(spec) =
                        spec_reexport_de(n, src).filter(|s| spec_marcable(s))
                    {
                        // T-RUST-19FA: un identificador de cláusula de
                        // reexportación (`export { z } from "…"`) lleva el
                        // especificador marcado; el grafo suprime el
                        // homónimo solo si el paquete es con certeza externo.
                        add_marcado(n, 1.0, true, en_funcion(n), &spec, &mut ref_sites);
                    } else if es_blanco_de_typeof(n) && !tapado_por_un_local(n, src, &mut tapados) {
                        add_tipo(n, 1.0, true, &mut ref_sites);
                    } else {
                        add_estatico(n, 1.0, true, en_funcion(n), &mut ref_sites);
                    }
                }
            }
            "type_identifier" => {
                let in_declaration = n
                    .parent()
                    .is_some_and(|p| declares_kind(p.kind()).is_some());
                if !in_declaration {
                    add_tipo(n, 1.0, true, &mut ref_sites); // tipo: nunca llamada (19BE rework)
                }
            }
            "nested_type_identifier" => {
                // `NS.Tipo` de módulo del proyecto: sitio `<ns-type>`, sin arista.
                let es_nombre_declarado = n
                    .parent()
                    .and_then(|p| p.child_by_field_name("name"))
                    .is_some_and(|nm| nm.id() == n.id());
                let mut emitido_ns = false;
                if !es_nombre_declarado {
                    let completo = text(n, src).to_owned();
                    let partes: Vec<&str> = completo.split('.').collect();
                    if partes.len() == 2 && !partes[0].is_empty() && !partes[1].is_empty() {
                        let (ns, tipo) = (partes[0], partes[1]);
                        let tapado = children_of(n)
                            .into_iter()
                            .find(|h| h.is_named())
                            .is_some_and(|h| tapado_por_un_local(h, src, &mut tapados));
                        if !tapado {
                            let destino: Option<(String, String, &str)> =
                                if let Some(spec) = espacios_ns.get(ns) {
                                    Some((spec.clone(), ns.to_owned(), "direct"))
                                } else if let Some(spec) = espacios_tipo_ns.get(ns) {
                                    Some((spec.clone(), ns.to_owned(), "direct"))
                                } else if let Some((importado, spec)) = tipos.get(ns) {
                                    Some((spec.clone(), importado.clone(), "named"))
                                } else if let Some((importado, spec)) =
                                    valor_importado.get(ns)
                                {
                                    Some((spec.clone(), importado.clone(), "named"))
                                } else {
                                    None
                                };
                            if let Some((spec, importado, clase)) = destino {
                                ref_sites.push(RefSite {
                                    is_call: false,
                                    line: (n.start_position().row + 1) as u32,
                                    name: tipo.to_owned(),
                                    fuerza: 1.0,
                                    lexico: true,
                                    path: format!(
                                        "{}{spec}|{importado}|{clase}|{ns}",
                                        mcview_facts::NS_TYPE_PATH_PREFIX
                                    ),
                                    origin: String::new(),
                                });
                                emitido_ns = true;
                            }
                        }
                    }
                }
                if !emitido_ns {
                    let in_declaration = n
                        .parent()
                        .is_some_and(|p| declares_kind(p.kind()).is_some());
                    if !in_declaration {
                        add_tipo(n, 1.0, true, &mut ref_sites); // tipo: nunca llamada (19BE rework)
                    }
                }
            }
            "property_identifier" => {
                // T-RUST-19EX: la propiedad de un `m.X` cubierto por el sitio
                // firme con ruta no deja el sitio de atributo genérico.
                if genericos_suprimidos.contains(&n.id()) {
                    continue;
                }
                // T-RUST-19FG: la clave de un par de un objeto literal
                // (`{ ok: true }`) no es un uso de nada: nombra la
                // propiedad que se está creando. El sitio viaja con la
                // marca de clave y el grafo lo omite entero. La forma
                // abreviada (`{ ok }`) sí lo es y viaja como
                // `shorthand_property_identifier`, no por aquí.
                // Asked once: `parent()` walks down from the root every time.
                let padre = n.parent();
                let de = |tipo: &str| padre.is_some_and(|p| p.kind() == tipo);
                if de("pair") {
                    ref_sites.push(RefSite {
                        is_call: false,
                        line: (n.start_position().row + 1) as u32,
                        name: text(n, src).to_owned(),
                        fuerza: ATTRIBUTE_WEIGHT,
                        lexico: false,
                        path: String::new(),
                        origin: "object-key".to_owned(),
                    });
                    continue;
                }
                // T-RUST-19FK (punto 4): la clave pedida a un
                // `require` desestructurado sí nombra un miembro del
                // módulo requerido y conserva su marca de 19FA; el
                // nombre de una declaración (miembro de enum,
                // propiedad de clase/interfaz/tipo, clave de otra
                // desestructuración) no es uso de ningún homónimo:
                // viaja con la marca de declaración y el grafo omite
                // el sitio entero.
                let en_patron = de("pair_pattern");
                if let Some(spec) = en_patron
                    .then(|| spec_clave_require(n, src))
                    .flatten()
                    .filter(|s| spec_marcable(s))
                {
                    add_marcado(
                        n,
                        ATTRIBUTE_WEIGHT,
                        false,
                        propiedad_llamada(n),
                        &spec,
                        &mut ref_sites,
                    );
                    continue;
                }
                // T-RUST-19FK retorno (caso 3): la clave de un
                // desestructurado de `[await] import(…)` nombra un
                // miembro del módulo, no una declaración: sitio con la
                // ruta pelada, como el desestructurado abreviado de
                // 18M, antes del corte de declaración de abajo.
                if let Some(spec) =
                    en_patron.then(|| spec_clave_import_dinamico(n, src)).flatten()
                {
                    ref_sites.push(RefSite {
                        is_call: false,
                        line: (n.start_position().row + 1) as u32,
                        name: text(n, src).to_owned(),
                        fuerza: 1.0,
                        lexico: false,
                        path: spec,
                        origin: String::new(),
                    });
                    continue;
                }
                if es_declaracion_de_propiedad(padre) {
                    ref_sites.push(RefSite {
                        is_call: false,
                        line: (n.start_position().row + 1) as u32,
                        name: text(n, src).to_owned(),
                        fuerza: ATTRIBUTE_WEIGHT,
                        lexico: false,
                        path: String::new(),
                        origin: "decl-name".to_owned(),
                    });
                    continue;
                }
                // T-RUST-19FA: el miembro de un receptor ligado a un
                // módulo (`ns.x`, `R.x` de un import o un `require`) y la
                // clave de un desestructurado de `require` llevan el
                // especificador marcado.
                // T-RUST-19FG: el receptor de módulo lleva la marca para
                // todo especificador (también el relativo), y el miembro
                // de una tabla constante local lleva la de receptor
                // conocido: en ambos casos el origen se conoce.
                let es_miembro = de("member_expression");
                let spec_marcado = es_miembro
                    .then(|| spec_receptor_de_propiedad(n, src, &receptores, &mut tapados))
                    .flatten();
                // T-RUST-19FK retorno (casos 4 y 5): el miembro de
                // un `await import` pelado y el tipo de un
                // `import("…").T` nombran miembros del módulo del
                // especificador: sitio con la ruta pelada, como el
                // desestructurado abreviado de 18M, para que el grafo
                // resuelva por módulo y nunca por nombre único.
                let spec_pelado = if es_miembro {
                    padre
                        .and_then(|p| p.child_by_field_name("object"))
                        .and_then(|obj| spec_import_pelado_de(obj, src))
                } else {
                    spec_tipo_import(n, src)
                };
                if let Some(spec) = spec_pelado {
                    ref_sites.push(RefSite {
                        is_call: propiedad_llamada(n),
                        line: (n.start_position().row + 1) as u32,
                        name: text(n, src).to_owned(),
                        fuerza: 1.0,
                        lexico: false,
                        path: spec,
                        origin: String::new(),
                    });
                } else if let Some(spec) = spec_marcado {
                    add_marcado(
                        n,
                        ATTRIBUTE_WEIGHT,
                        false,
                        propiedad_llamada(n),
                        &spec,
                        &mut ref_sites,
                    );
                    // `X.m` with a named `X`: the graph needs to know which
                    // export `X` is, since it may be `export * as X`.
                    if let (Some(x), Some(sitio)) = (
                        importado_receptor(n, src, &valor_importado),
                        ref_sites.last_mut(),
                    ) {
                        sitio.origin = format!("{}{x}", mcview_facts::MEMBER_OF_ORIGIN_PREFIX);
                    }
                } else if let Some(raiz_tabla) = es_miembro
                    .then(|| receptor_tabla_conocida(n, src, &const_tables, &mut tapados))
                    .flatten()
                {
                    ref_sites.push(RefSite {
                        is_call: propiedad_llamada(n),
                        line: (n.start_position().row + 1) as u32,
                        name: text(n, src).to_owned(),
                        fuerza: ATTRIBUTE_WEIGHT,
                        lexico: false,
                        path: format!("{}{raiz_tabla}", mcview_facts::KNOWN_RECEIVER_PATH_PREFIX),
                        origin: String::new(),
                    });
                } else {
                    add(
                        n,
                        ATTRIBUTE_WEIGHT,
                        false,
                        propiedad_llamada(n),
                        &mut ref_sites,
                    )
                }
            }
            // T-RUST-18V: `m["x"]` is `m.x` spelled with a literal: the same
            // attribute-weight, non-lexical site, resolved by the same
            // by-name pass. Only plain `string` indexes count; anything
            // else is the dynamic case handled through `idx_dinamicos`.
            "subscript_expression" => {
                if let Some(indice) = n.child_by_field_name("index") {
                    if let Some(v) = string_value(indice, src) {
                        if !v.is_empty() {
                            // T-RUST-19FA: `R["x"]` con la raíz ligada a
                            // un módulo lleva el especificador marcado,
                            // igual que `R.x`.
                            let path = n
                                .child_by_field_name("object")
                                .map(raiz_de_cadena)
                                .and_then(|raiz| {
                                    spec_de_raiz(raiz, src, &receptores, &mut tapados)
                                })
                                .filter(|spec| spec_marcable(spec))
                                .map(|spec| {
                                    format!("{}{spec}", mcview_facts::TS_SPEC_PATH_PREFIX)
                                })
                                .unwrap_or_default();
                            ref_sites.push(RefSite {
                                is_call: false,
                                line: (indice.start_position().row + 1) as u32,
                                name: v,
                                fuerza: ATTRIBUTE_WEIGHT,
                                lexico: false,
                                path,
                                origin: String::new(),
                            });
                        }
                    }
                }
            }
            // T-RUST-18V: a text literal in a file that dynamically indexes
            // an imported module is a candidate use of that module's exports
            // (`account(…, "listDomainsHandler")` + `controller[name]`). One
            // site per indexed spec; the graph keeps only the ones naming an
            // actual symbol of the resolved module, so nothing global revives.
            // Import paths and the literal-subscript indexes above (parity
            // sites already) contribute nothing here.
            "string" => {
                if idx_dinamicos.is_empty() || es_ruta_import(n) {
                    continue;
                }
                let en_indice_literal = n.parent().is_some_and(|p| {
                    p.kind() == "subscript_expression"
                        && p.child_by_field_name("index").is_some_and(|i| i == n)
                });
                if en_indice_literal {
                    continue;
                }
                if let Some(v) = string_value(n, src) {
                    if !v.is_empty() {
                        for spec in &idx_dinamicos {
                            ref_sites.push(RefSite {
                                is_call: false,
                                line: (n.start_position().row + 1) as u32,
                                name: v.clone(),
                                fuerza: 1.0,
                                lexico: false,
                                path: spec.clone(),
                                origin: String::new(),
                            });
                        }
                    }
                }
            }
            // `this.#x`: solo se nombra dentro de su clase.
            "private_property_identifier" if !es_declaracion_de_propiedad(n.parent()) => add(
                n,
                ATTRIBUTE_WEIGHT,
                false,
                propiedad_llamada(n),
                &mut ref_sites,
            ),
            "shorthand_property_identifier" => {
                add_estatico(n, 1.0, true, false, &mut ref_sites)
            }
            "jsx_opening_element" | "jsx_self_closing_element" => {
                if let Some(nm) = n.child_by_field_name("name") {
                    add_estatico(nm, 1.0, true, false, &mut ref_sites);
                }
                // T-RUST-19X: un autocerrado también es candidato a borde
                // `<Suspense/>` (lo filtra `limites_suspense`); antes este
                // caso caía solo en esta rama y la segunda era inalcanzable.
                if n.kind() == "jsx_self_closing_element" {
                    candidatos_suspense.push(n);
                }
            }
            // T-RUST-18M: `import("<relativa>")` counts as a use of the module
            // and of its default export. The literal travels in `path` (the
            // only row that fills it besides Rust); the graph resolves it
            // against the caller. The name stays empty: no bare name is read
            // here, so the generic by-name pass finds nothing for this site.
            // T-RUST-19H: candidatos a borde `<Suspense>` (el filtro
            // va abajo, en `limites_suspense`); se recoge aquí para no
            // sumar otro walk completo por archivo. El autocerrado ya
            // se recoge arriba (T-RUST-19X): aquí solo queda `jsx_element`.
            "jsx_element" => {
                candidatos_suspense.push(n);
            }
            "call_expression" => {
                if let Some(lit) = dynamic_import_literal(n, src) {
                    ref_sites.push(RefSite {
                        is_call: false,
                        line: (n.start_position().row + 1) as u32,
                        name: String::new(),
                        fuerza: 1.0,
                        lexico: true,
                        path: lit.clone(),
                        origin: String::new(),
                    });
                    // …and the simply-destructured names count as uses of the
                    // module's named exports. Non-lexical: the names ARE bound
                    // in the caller's scope, and a lexical site would die to
                    // the scope trim (imports bind through, like statics).
                    // T-RUST-19J retorno 3, punto D: con el `path` del módulo
                    // resuelto (no el pase global por nombre): `const { f } =
                    // await import("spec")` es arista a `f` del módulo que
                    // `spec` nombra (relativo léxico o por tsconfig, como el
                    // estático). El `import()` con plantilla o sin literal
                    // sigue sin sitio. El `.then(m => m.f())` directo sobre
                    // el `import()` lo cubre T-RUST-19EX (abajo).
                    if let Some(pat) = import_result_pattern(n) {
                        for h in children_of(pat) {
                            if h.kind() == "shorthand_property_identifier_pattern" {
                                ref_sites.push(RefSite {
                                    is_call: false,
                                    line: (h.start_position().row + 1) as u32,
                                    name: text(h, src).to_owned(),
                                    fuerza: 1.0,
                                    lexico: false,
                                    path: lit.clone(),
                                    origin: String::new(),
                                });
                            }
                        }
                    }
                }
                // T-RUST-19EX: `import("<literal>").then(cb)` — cada uso del
                // callback deja un sitio no léxico con el export nombrado y
                // el literal en `path` (relativo o alias: el grafo resuelve
                // el módulo y busca solo ese export, fail-closed si no
                // existe). Es un uso firme de la constante que contiene el
                // patrón, se llame como se llame.
                if let Some((lit, usos)) = then_usos.get(&n.id()) {
                    for (nombre, nodo, es_llamada) in usos {
                        ref_sites.push(RefSite {
                            is_call: *es_llamada,
                            line: (nodo.start_position().row + 1) as u32,
                            name: nombre.clone(),
                            fuerza: 1.0,
                            lexico: false,
                            path: lit.clone(),
                            origin: String::new(),
                        });
                    }
                }
            }
            "export_statement" => {
                // T-RUST-19AG: el `export` bajo `declare module "pkg"` es
                // del módulo citado, no superficie del archivo.
                if bajo_augmentacion(n, &augmentacion) {
                    continue;
                }
                if let Some(nm) = default_exported_name(n, src) {
                    default_exports.push(nm);
                }
                for nm in named_exported_names(n, src) {
                    if !named_exports.contains(&nm) {
                        named_exports.push(nm);
                    }
                }
                for (exp, local) in export_aliases_de(n, src) {
                    export_aliases.entry(exp).or_insert(local);
                }
            }
            _ => {}
        }
    }

    // Skeletons, one per function symbol: the oracle's `TSProject`
    // computes `skeleton` on demand from the same tree, so the transport
    // carries it per symbol the way the Rust row does (T-RUST-04S) and
    // `duplicate_entries` matches it back by `(line, name)`.
    let skeletons: Vec<SkeletonEntry> = symbols
        .iter()
        .filter(|s| s.kind == "function")
        .map(|s| {
            let skeleton = por_nodo
                .get(&(s.line, s.name.clone()))
                .and_then(|n| ts_skeleton(*n));
            SkeletonEntry {
                line: s.line,
                name: s.name.clone(),
                skeleton,
            }
        })
        .collect();

    // T-RUST-19C: módulo ES, enlaces de valor y nombres ambientales.
    // T-RUST-19FS (punto 2): un `.js` CommonJS (`require(…`, `module.exports`
    // o `exports.…`) también es un módulo a efectos del grafo.
    let modulo = es_modulo(&nodes)
        || (rel.is_some_and(|r| crate::is_javascript_path(r))
            && es_js_commonjs(&nodes, src));
    let mut importes: BTreeMap<String, ImportBinding> = BTreeMap::new();
    for (local, (importado, spec)) in &valor_importado {
        importes.insert(
            local.clone(),
            ImportBinding {
                imported: importado.clone(),
                spec: spec.clone(),
            },
        );
    }
    // T-RUST-19FS (punto 2): en un `.js`, lo desestructurado de un
    // `require("spec")` enlaza como un import (local → importado, spec),
    // para que el grafo lo siga por módulo hasta el archivo destino.
    if rel.is_some_and(|r| crate::is_javascript_path(r)) {
        for (local, importado, spec) in enlaces_require_destructurado(&nodes, src) {
            importes.entry(local).or_insert(ImportBinding {
                imported: importado,
                spec,
            });
        }
    }
    let ambiente = ambientales(&nodes, src);
    // T-RUST-19HE: mapas del export sin `source` — valor (con los `require`
    // JS de `importes`) primero, solo-tipo detrás.
    let mut enlazados_reexport: BTreeMap<String, (String, String)> = importes
        .iter()
        .map(|(local, enlace)| (local.clone(), (enlace.imported.clone(), enlace.spec.clone())))
        .collect();
    for (local, (importado, spec)) in &tipos {
        enlazados_reexport.entry(local.clone()).or_insert_with(|| (importado.clone(), spec.clone()));
    }
    let reexps = reexportaciones(&nodes, src, &enlazados_reexport);
    // T-RUST-19H: esperas por función, límites Suspense y directiva.
    let esperas = esperas_por_funcion(&symbols, &por_nodo, src);
    let bordes = limites_suspense(&candidatos_suspense, src);
    let directriz = directiva(root, src);
    // T-RUST-19EY: tablas de constantes de nivel de módulo y sus usos en
    // ejecución. Los candidatos a uso son las tablas propias y los
    // nombres importados (el grafo confirma cuál resuelve a una tabla).
    // (`espacios_ns` ya se calculó arriba para los sitios de miembro.)
    let candidatos: BTreeSet<String> = const_tables
        .iter()
        .map(|t| t.name.clone())
        .chain(valor_importado.keys().cloned())
        .chain(dinamicos_bare.keys().cloned())
        .collect();
    // Vuelta 5 (P1-P2): bases con piezas escritas en este archivo (no
    // acotan ni aquí ni, vía el grafo, en ninguna parte) y líneas donde
    // ejecución pelada y lectura entera comparten nombre.
    let tablas_locales: BTreeSet<String> =
        const_tables.iter().map(|t| t.name.clone()).collect();
    let mutadas = bases_escritas_pieza(&nodes, src, &tablas_locales);
    let mut no_acotan = nombres_reasignados(&nodes, src);
    no_acotan.extend(mutadas.iter().cloned());
    let const_use_collisions = colisiones_entera_linea(&nodes, src, &candidatos);
    let const_uses = usos_constantes(
        root,
        src,
        &ns_const,
        &dinamicos_bare,
        &tipos,
        &espacios_tipo_ns,
        &candidatos,
        &no_acotan,
        &valores_tabla,
        &augmentacion,
    );
    // Qué tipo tiene cada receptor (`x` en `x.m()`).
    let mut nombres: ts_receptores::Importados = BTreeMap::new();
    for (local, (importado, spec)) in valor_importado.iter().chain(&tipos) {
        nombres.entry(local).or_insert((importado, spec));
    }
    let mut espacios = espacios_ns.clone();
    espacios.extend(espacios_tipo_ns.clone());
    let tipado = ts_receptores::tipos_ts(root, src, &nombres, &espacios);
    let file_imports = imports_de_archivo(&nodes, src, &importes);
    Some(FileFacts {
        symbols,
        locales,
        alias,
        branches: Vec::new(),
        ref_sites,
        decorators,
        skeletons,
        blocks: Vec::new(),
        default_exports,
        named_exports,
        export_aliases,
        strings: Vec::new(),
        is_module: modulo,
        imports: importes,
        ambient: ambiente,
        reexports: reexps,
        ns_imports: {
            let mut m = espacios_ns.clone();
            for (k, v) in &espacios_tipo_ns {
                m.entry(k.clone()).or_insert_with(|| v.clone());
            }
            m
        },
        impl_methods: Vec::new(),
        impl_headers: Vec::new(),
        method_owners,
        cfg_conds: Vec::new(),
        // T-RUST-19AE retorno M-722: solo la fila Rust registra usos de
        // macro de otro archivo.
        macro_uses: Vec::new(),
        waits: esperas,
        suspense: bordes,
        directive: directriz,
        decl_fields: tipado.decl_fields,
        pattern_receivers: Vec::new(),
        deferred_receivers: tipado.deferred_receivers,
        fn_returns: tipado.fn_returns,
        type_aliases: Vec::new(),
        const_tables,
        const_uses,
        predeclared_refs: Vec::new(),
        mutated_consts: mutadas.into_iter().collect(),
        const_use_collisions,
        py_imports: Vec::new(),
        file_imports,
        types: Default::default(),
    })
}

/// `.astro`: frontmatter + `<script>` blocks read as TypeScript (T-RUST-18A).
///
/// An Astro file is markup with TypeScript islands: the frontmatter fence
/// (`---` … `---` at the top) and every `<script>` block. Each island goes
/// through [`extract_typescript`] and the facts merge with their lines
/// shifted back to file coordinates, so an import + call in `Layout.astro`
/// reaches the graph exactly like the same code in a `.ts`.
///
/// What is NOT read: the markup itself (`<h1>{titulo}</h1>` binds nothing)
/// and the `<script>` tag attributes. An `.astro` with no islands (or with
/// islands that do not parse) yields empty facts, never `None`: the file
/// counts for the graph like any other registered file.
pub fn extract_astro(src: &str) -> Option<FileFacts> {
    let mut symbols = Vec::new();
    let mut locales = Vec::new();
    let mut ref_sites = Vec::new();
    let mut alias: BTreeMap<String, String> = BTreeMap::new();
    let mut modulo = false;
    let mut importes: BTreeMap<String, ImportBinding> = BTreeMap::new();
    let mut ns_importes: BTreeMap<String, String> = BTreeMap::new();
    let mut file_imports: Vec<mcview_facts::PyImport> = Vec::new();
    let mut ambiente: BTreeSet<String> = BTreeSet::new();
    let mut reexps: Vec<Reexport> = Vec::new();
    // T-RUST-19FF (punto 3): los alias de export de las islas, como el resto.
    let mut export_aliases: BTreeMap<String, String> = BTreeMap::new();
    let mut esperas: Vec<FunctionWaits> = Vec::new();
    let mut bordes: Vec<SuspenseBoundary> = Vec::new();
    let mut const_tables: Vec<ConstTable> = Vec::new();
    let mut const_uses: Vec<ConstUse> = Vec::new();
    let mut mutated_consts: BTreeSet<String> = BTreeSet::new();
    let mut const_use_collisions: Vec<ConstUse> = Vec::new();
    let mut predeclared_refs: Vec<RefSite> = Vec::new();
    // Dueños de métodos y tipos de receptor de las islas.
    let mut tipado: (Vec<MethodOwner>, Vec<_>, Vec<_>, Vec<_>) = Default::default();
    for (code, base) in astro_chunks(src) {
        if code.trim().is_empty() {
            continue;
        }
        let Some(mut facts) = extract_typescript(&code) else {
            continue;
        };
        modulo = modulo || facts.is_module;
        tipado.0.extend(facts.method_owners.drain(..).map(|mut m| {
            m.line += base;
            m
        }));
        tipado.1.append(&mut facts.decl_fields);
        tipado.2.extend(facts.deferred_receivers.drain(..).map(|mut d| {
            d.line += base;
            d
        }));
        tipado.3.extend(facts.fn_returns.drain(..).map(|mut r| {
            r.line += base;
            r
        }));
        for (local, importado) in std::mem::take(&mut facts.alias) {
            alias.entry(local).or_insert(importado);
        }
        for (local, enlace) in std::mem::take(&mut facts.imports) {
            importes.entry(local).or_insert(enlace);
        }
        for (local, enlace) in std::mem::take(&mut facts.ns_imports) {
            ns_importes.entry(local).or_insert(enlace);
        }
        ambiente.extend(std::mem::take(&mut facts.ambient));
        reexps.extend(std::mem::take(&mut facts.reexports));
        file_imports.extend(std::mem::take(&mut facts.file_imports));
        for (exp, local) in std::mem::take(&mut facts.export_aliases) {
            export_aliases.entry(exp).or_insert(local);
        }
        // T-RUST-19H: las esperas y los bordes se heredan de las islas con
        // sus líneas corridas a coordenadas del archivo (los pasos van
        // adentro). Sin directiva: las islas no traen prólogo de archivo.
        esperas.extend(std::mem::take(&mut facts.waits).into_iter().map(|mut w| {
            w.line += base;
            for s in &mut w.steps {
                s.line += base;
            }
            w
        }));
        bordes.extend(
            std::mem::take(&mut facts.suspense)
                .into_iter()
                .map(|mut b| {
                    b.line += base;
                    b
                }),
        );
        symbols.extend(facts.symbols.into_iter().map(|mut s| {
            s.line += base;
            s.end += base;
            s
        }));
        locales.extend(facts.locales.into_iter().map(|mut l| {
            l.line += base;
            l
        }));
        ref_sites.extend(facts.ref_sites.into_iter().map(|mut r| {
            r.line += base;
            r
        }));
        // T-RUST-19EY: las tablas y usos de las islas, con sus líneas
        // corridas a coordenadas del archivo, como el resto de hechos.
        const_tables.extend(std::mem::take(&mut facts.const_tables).into_iter().map(
            |mut t| {
                t.line += base;
                for m in &mut t.members {
                    m.line += base;
                }
                t
            },
        ));
        const_uses.extend(std::mem::take(&mut facts.const_uses).into_iter().map(|mut u| {
            u.line += base;
            u
        }));
        mutated_consts.extend(std::mem::take(&mut facts.mutated_consts));
        const_use_collisions.extend(
            std::mem::take(&mut facts.const_use_collisions)
                .into_iter()
                .map(|mut u| {
                    u.line += base;
                    u
                }),
        );
        predeclared_refs.extend(
            std::mem::take(&mut facts.predeclared_refs).into_iter().map(|mut r| {
                r.line += base;
                r
            }),
        );
    }
    // Same invariants as one TypeScript extraction: symbols tightest-first
    // (stable), locales by `(line, name)`, ref sites in file order (chunks
    // never overlap and come out in file order). T-RUST-19C: el módulo, los
    // enlaces y los ambientes se heredan de las islas (primera que enlaza
    // gana, como `or_insert`).
    symbols.sort_by_key(|s: &SymbolFact| s.end - s.line);
    locales.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));
    // T-RUST-19H: esperas por `(línea, nombre)` como `locales`; los bordes
    // en orden de archivo (las islas no se solapan y salen en orden).
    esperas.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));
    Some(FileFacts {
        symbols,
        locales,
        alias,
        branches: Vec::new(),
        ref_sites,
        decorators: Vec::new(),
        skeletons: Vec::new(),
        blocks: Vec::new(),
        default_exports: Vec::new(),
        named_exports: Vec::new(),
        export_aliases,
        strings: Vec::new(),
        is_module: modulo,
        imports: importes,
        ambient: ambiente.into_iter().collect(),
        reexports: reexps,
        ns_imports: ns_importes,
        impl_methods: Vec::new(),
        impl_headers: Vec::new(),
        method_owners: tipado.0,
        cfg_conds: Vec::new(),
        // T-RUST-19AE retorno M-722: solo la fila Rust registra usos de
        // macro de otro archivo.
        macro_uses: Vec::new(),
        waits: esperas,
        suspense: bordes,
        directive: String::new(),
        decl_fields: tipado.1,
        pattern_receivers: Vec::new(),
        deferred_receivers: tipado.2,
        fn_returns: tipado.3,
        type_aliases: Vec::new(),
        const_tables,
        const_uses,
        predeclared_refs,
        mutated_consts: mutated_consts.into_iter().collect(),
        const_use_collisions,
        py_imports: Vec::new(),
        file_imports,
        types: Default::default(),
    })
}

/// TypeScript islands of an `.astro` source: `(code, base)` where
/// `file_line = chunk_line + base` (chunk lines are 1-based).
pub(crate) fn astro_chunks(src: &str) -> Vec<(String, u32)> {
    // Byte offset where each 1-based line starts.
    let mut starts: Vec<usize> = vec![0];
    for (i, b) in src.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    let line_count = starts.len();
    let end_of = |k: usize| -> usize {
        if k < line_count {
            starts[k]
        } else {
            src.len()
        }
    };

    let mut out = Vec::new();
    // Frontmatter: a `---` fence on line 1, closed by a later `---` line.
    // Without a closing fence there is no frontmatter at all.
    let mut markup_first_line = 1usize;
    if src[starts[0]..end_of(1)].trim() == "---" {
        let mut close = None;
        for k in 2..=line_count {
            if src[starts[k - 1]..end_of(k)].trim() == "---" {
                close = Some(k);
                break;
            }
        }
        if let Some(k) = close {
            // Chunk line 1 is file line 2.
            out.push((src[starts[1]..starts[k - 1]].to_owned(), 1));
            markup_first_line = k + 1;
        }
    }

    // `<script>` blocks in the markup region (after the frontmatter).
    let region_from = if markup_first_line <= line_count {
        starts[markup_first_line - 1]
    } else {
        src.len()
    };
    let region = &src[region_from..];
    let b = region.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<'
            && tag_at(b, i + 1, b"script")
            && is_tag_end(b, i + 1 + 6)
        {
            // End of the opening tag, respecting quoted attributes.
            let mut k = i + 1 + 6;
            let mut quote = 0u8;
            while k < b.len() && (quote != 0 || b[k] != b'>') {
                if quote != 0 {
                    if b[k] == quote {
                        quote = 0;
                    }
                } else if b[k] == b'"' || b[k] == b'\'' {
                    quote = b[k];
                }
                k += 1;
            }
            if k >= b.len() {
                break;
            }
            if b[k - 1] == b'/' {
                // Self-closing (`<script src="…"/>`): no inline code.
                i = k + 1;
                continue;
            }
            let content_from = region_from + k + 1;
            // Matching `</script>`, case-insensitive like HTML.
            let mut m = k + 1;
            let mut after: Option<usize> = None;
            while m < b.len() {
                if b[m] == b'<'
                    && m + 1 < b.len()
                    && b[m + 1] == b'/'
                    && tag_at(b, m + 2, b"script")
                {
                    let mut p = m + 2 + 6;
                    while p < b.len() && b[p].is_ascii_whitespace() {
                        p += 1;
                    }
                    if p < b.len() && b[p] == b'>' {
                        after = Some(p + 1);
                        break;
                    }
                }
                m += 1;
            }
            let (content_end, next) = match after {
                Some(nx) => (region_from + m, nx),
                // Unterminated: the rest of the file is the script.
                None => (src.len(), b.len()),
            };
            let base = src[..content_from].matches('\n').count() as u32;
            out.push((src[content_from..content_end].to_owned(), base));
            i = next;
        } else {
            i += 1;
        }
    }
    out
}

/// ASCII case-insensitive match of `tag` at `b[i..]`.
fn tag_at(b: &[u8], i: usize, tag: &[u8]) -> bool {
    b.len() >= i + tag.len() && b[i..i + tag.len()].eq_ignore_ascii_case(tag)
}

/// True if `i` can end a `<script…` tag name: whitespace, `>` or `/`
/// (rules out `<scripts>` and `<scriptx>`).
fn is_tag_end(b: &[u8], i: usize) -> bool {
    i >= b.len() || b[i].is_ascii_whitespace() || b[i] == b'>' || b[i] == b'/'
}
