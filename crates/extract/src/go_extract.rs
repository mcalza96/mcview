//! Go extraction (T-RUST-19AL): per-file facts from tree-sitter-go,
//! behind the same `FileFacts` contract as Python, TypeScript and Rust.
//! The kind map lives here, as extractor data:
//!
//! * `function_declaration` without a receiver and `method_declaration`
//!   (a `func` with a receiver list, pointer or value) → `function`,
//!   plain name, unqualified by the receiver type;
//! * `type_spec` and `type_alias` (`struct`, `interface` and alias
//!   declarations alike) → `type`;
//! * package-level `var_spec`/`const_spec` (inside a top-level
//!   `var`/`const` declaration, alone or in a group) → `type` (the
//!   Rust row's precedent: `const`/`static` items are `type` too).
//!
//! A `method_declaration` additionally leaves a `MethodOwner` row
//! (`line`/`name` locate the symbol, `owner` is the receiver's base
//! type with `*` and qualification stripped: `*Server` → `Server`).
//! Platform conditions (T-RUST-19AN) travel as `CfgCond` rows, one
//! per function of the file, in the same `cfg` transport as the Rust
//! row: the `_goos`/`_goarch` filename suffix (`f_linux.go`,
//! `f_windows_amd64.go`, before `_test` when present) and the
//! `//go:build` / `// +build` header constraints, translated to
//! `target_os` / `target_arch` / `unix` predicates. The homonym
//! platform rule reads them with no per-language code.
//! Exported in Go means the name starts with an uppercase letter: every
//! exported top-level name travels in `named_exports` (the TypeScript
//! row's signal, reused so the homonym view counts exported Go functions
//! the same way).
//!
//! Imports are the file's static bindings by LOCAL name: the default
//! name is the path's last segment (`"fmt"` → `fmt`,
//! `"example.com/m"` → `m`). An explicit name overrides it
//! (`import f "fmt"` → local `f`); `.` and `_` keep their spelling as
//! the local key with the same marker as the imported name. Only a real
//! rename lands in `alias` (`f` → `"fmt"`), like the Rust row's `as`.
//!
//! Reference sites are uses of a name: a bare identifier or type name
//! is lexical (weight `1.0`, like Python's), a selector (`pkg.F(…)`,
//! `x.M(…)`, a package member in any expression) or a qualified type
//! (`srv.Widget` in a signature) carries the member name at attribute
//! weight (`0.25`, `lexico` false) with the written `operand.field` /
//! `package.Name` as its path. Calls are only one of the forms: type
//! names in signatures, fields, composite literals, conversions, type
//! assertions and type switches, type arguments and embedded fields,
//! and package-level consts/vars in any expression (also as the
//! receiver of a call, `patron.Find(…)`) count as uses too
//! (T-ONB-02). A selector that is neither a call, a direct call
//! argument nor a package-qualified member — a method value such as
//! `return p.apagar` — is not a site here. Declarations, field
//! keys of a literal, names shadowed by a local, parameter or type
//! parameter, and predeclared identifiers are not uses. A grammar
//! `ERROR` node never discards
//! the file: extraction proceeds over the recovered tree exactly like
//! the Rust row (T-RUST-04Q3), and an unparseable text yields empty
//! facts — never a panic, never `None` (the panic barrier in
//! `lib.rs` covers the rest).
//!
//! Every function symbol carries its `skeleton` (the body's top-level
//! statement shapes with names and literals erased, `None` without a
//! body), the same transport the TypeScript and Rust rows share
//! (T-RUST-04S); the consumer applies its own minimum-statements rule.
//! Branches mark the arms of every `if` with `<if line>#si|no`, the Rust
//! row's shape.

use crate::children_of;
use mcview_facts::{
    CfgCond, FileFacts, ImportBinding, LocaleScope, MethodOwner, RefSite,
    SkeletonEntry, SymbolFact,
};
use std::collections::{BTreeMap, BTreeSet};
use tree_sitter::Node;

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    node.utf8_text(src.as_bytes()).unwrap_or("")
}

fn line_of(node: Node) -> u32 {
    (node.start_position().row + 1) as u32
}

fn end_of(node: Node) -> u32 {
    (node.end_position().row + 1) as u32
}

/// Exported in Go: the name starts with an uppercase letter.
fn is_exported(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_uppercase())
}

/// The import path with its quotes stripped (`"fmt"` → `fmt`).
fn unquote(path: &str) -> String {
    let t = path.trim();
    let t = t.strip_prefix('"').unwrap_or(t);
    let t = t.strip_suffix('"').unwrap_or(t);
    let t = t.strip_prefix('`').unwrap_or(t);
    let t = t.strip_suffix('`').unwrap_or(t);
    t.to_owned()
}

/// The default local name of an import: the path's last segment.
fn default_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

/// The receiver's owner type: the first parameter's type with `*`,
/// qualification and generic arguments stripped (`*Server` → `Server`,
/// `pkg.T[X]` → `T`).
fn receiver_owner(recv: Node, src: &str) -> String {
    let param = (0..recv.child_count())
        .filter_map(|i| recv.child(i))
        .find(|c| c.kind() == "parameter_declaration");
    let Some(param) = param else {
        return String::new();
    };
    let Some(ty) = param.child_by_field_name("type") else {
        return String::new();
    };
    let mut t = text(ty, src).trim().to_owned();
    t = t.trim_start_matches('*').trim_start().to_owned();
    if let Some(idx) = t.find('[') {
        t.truncate(idx);
    }
    t.rsplit('.').next().unwrap_or("").trim().to_owned()
}

/// Direct `identifier` children of a node (one `var a, b int`, one
/// `a, b int` parameter, one `x, y := …` left-hand side).
fn direct_idents(node: Node, src: &str) -> Vec<(u32, String)> {
    (0..node.child_count())
        .filter_map(|i| node.child(i))
        .filter(|c| c.kind() == "identifier")
        .map(|c| (line_of(c), text(c, src).to_owned()))
        .collect()
}

/// Bound names inside one function/method body, in walk order:
/// parameters, named results, and declared names (`var` specs, `:=`
/// left-hand sides, `range` left-hand sides). Nested function literals
/// open their own scope and are skipped, like the other rows' scope
/// rules.
fn bound_names(func: Node, src: &str) -> BTreeSet<(u32, String)> {
    let mut out: BTreeSet<(u32, String)> = BTreeSet::new();
    let mut stack = vec![func];
    let mut first = true;
    while let Some(n) = stack.pop() {
        if !first && n.kind() == "func_literal" {
            continue;
        }
        first = false;
        match n.kind() {
            "parameter_list" => {
                for c in children_of(n) {
                    if c.kind() == "parameter_declaration" {
                        out.extend(direct_idents(c, src));
                    }
                }
            }
            "var_spec" | "const_spec" => {
                out.extend(direct_idents(n, src));
            }
            "short_var_declaration" => {
                if let Some(lhs) = children_of(n).into_iter().find(|c| c.is_named()) {
                    out.extend(direct_idents(lhs, src));
                }
            }
            "range_clause" => {
                if let Some(left) = n.child_by_field_name("left") {
                    for w in crate::walk_nodes(left) {
                        if w.kind() == "identifier" {
                            out.insert((line_of(w), text(w, src).to_owned()));
                        }
                    }
                }
            }
            "type_switch_statement" => {
                // `switch v := x.(type)`: el alias liga `v` como un
                // `:=`; con `=` es asignación a un nombre ya ligado y
                // no declara nada nuevo.
                if let Some(alias) = n.child_by_field_name("alias") {
                    let hasta_alias = &src[n.start_byte()..alias.end_byte()];
                    if hasta_alias.contains(":=") {
                        for w in crate::walk_nodes(alias) {
                            if w.kind() == "identifier" {
                                out.insert((line_of(w), text(w, src).to_owned()));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        stack.extend(children_of(n));
    }
    out
}

/// Identificadores predeclarados de Go (tipos, constantes, valor cero
/// y funciones del lenguaje): nombrarlos no es usar un símbolo del
/// proyecto (T-ONB-02, punto 2).
const PREDECLARADOS_GO: &[&str] = &[
    "any", "append", "bool", "byte", "cap", "clear", "close", "comparable", "complex",
    "complex128", "complex64", "copy", "delete", "error", "false", "float32", "float64",
    "imag", "int", "int16", "int32", "int64", "int8", "iota", "len", "make", "max", "min",
    "new", "nil", "panic", "print", "println", "real", "recover", "rune", "string", "true",
    "uint", "uint16", "uint32", "uint64", "uint8", "uintptr",
];

fn es_predeclarado_go(name: &str) -> bool {
    PREDECLARADOS_GO.binary_search(&name).is_ok()
}

/// El campo del padre para el que este nodo es hijo (`name`, `type`,
/// `operand`, `function`, …), o `None` si no tiene padre o el campo no
/// tiene nombre. tree-sitter no guarda el índice del hijo en el nodo:
/// se busca por id entre los hijos.
fn field_role(node: Node) -> Option<&'static str> {
    let parent = node.parent()?;
    let idx = (0..parent.child_count())
        .find(|&i| parent.child(i).is_some_and(|c| c.id() == node.id()))?;
    parent.field_name_for_child(u32::try_from(idx).ok()?)
}

/// Nombres de los parámetros de tipo declarados en un nodo (`List[T]`,
/// `func F[T any](…)`): el campo `type_parameters`, con cada
/// `type_parameter_declaration` aportando su nombre.
fn type_param_names(decl: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let Some(tp) = decl.child_by_field_name("type_parameters") else {
        return out;
    };
    for n in crate::walk_nodes(tp) {
        if n.kind() == "type_parameter_declaration" {
            if let Some(name) = n.child_by_field_name("name") {
                out.insert(text(name, src).to_owned());
            }
        }
    }
    out
}

/// Nombres de los tipos declarados dentro de un ámbito, sin bajar a
/// los literales de función anidados (abren su propio ámbito).
fn local_type_names(scope: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    let mut stack: Vec<Node> = children_of(scope);
    while let Some(n) = stack.pop() {
        if n.kind() == "func_literal" {
            continue;
        }
        if n.kind() == "type_spec" || n.kind() == "type_alias" {
            if let Some(name) = n.child_by_field_name("name") {
                out.insert(text(name, src).to_owned());
            }
        }
        stack.extend(children_of(n));
    }
    out
}

/// Nombres ligados en un ámbito (función, método o literal de función)
/// en el espacio de valores: parámetros (receptor incluido),
/// resultados, locales y parámetros de tipo, más los tipos declarados
/// dentro del ámbito. Los literales de función anidados abren su
/// propio ámbito y no aportan hacia afuera, como en `bound_names`.
fn scope_bound_names(scope: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = bound_names(scope, src)
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    out.extend(type_param_names(scope, src));
    out.extend(local_type_names(scope, src));
    out
}

/// Nombres del lado izquierdo de un `:=` o de un `range` (los que la
/// declaración liga), para saber si un uso está en su lado derecho.
fn lhs_names(decl: Node, src: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = BTreeSet::new();
    if let Some(left) = decl.child_by_field_name("left") {
        for w in crate::walk_nodes(left) {
            if w.kind() == "identifier" {
                out.insert(text(w, src).to_owned());
            }
        }
    }
    out
}

/// ¿El nombre de este nodo está tapado por un local, parámetro,
/// parámetro de tipo o tipo local de algún ámbito que lo encierra?
/// `scopes` trae, por id de función/método/literal, sus nombres
/// ligados de valor, que solo tapan dentro del `body` (un parámetro
/// no tapa el tipo de otro parámetro); `tipos` trae los parámetros
/// de tipo de cada declaración genérica, que tapan en toda su firma;
/// `tipos_locales` trae los tipos declarados en cada cuerpo. Tipos y
/// valores son espacios de nombres distintos en Go: un
/// `type_identifier` solo lo tapan un parámetro de tipo o un tipo
/// local, nunca una variable. El lado derecho de un `:=` (o de un
/// `range`) se evalúa antes de ligar sus nombres: un uso ahí no lo
/// tapa la ligadura de esa misma declaración (`sh, err := sh()`).
fn sombreado(
    node: Node,
    src: &str,
    scopes: &BTreeMap<usize, BTreeSet<String>>,
    tipos: &BTreeMap<usize, BTreeSet<String>>,
    tipos_locales: &BTreeMap<usize, BTreeSet<String>>,
) -> bool {
    let name = text(node, src);
    let es_tipo = node.kind() == "type_identifier";
    let mut cur = node;
    let mut en_rhs_propio = false;
    while let Some(p) = cur.parent() {
        let rol = field_role(cur);
        if rol == Some("right")
            && matches!(p.kind(), "short_var_declaration" | "range_clause")
            && lhs_names(p, src).contains(name)
        {
            en_rhs_propio = true;
        }
        if let Some(params) = tipos.get(&p.id()) {
            if params.contains(name) {
                return true;
            }
        }
        if rol == Some("body") {
            if es_tipo {
                if let Some(locales) = tipos_locales.get(&p.id()) {
                    if locales.contains(name) {
                        return true;
                    }
                }
            } else if !en_rhs_propio {
                if let Some(bound) = scopes.get(&p.id()) {
                    if bound.contains(name) {
                        return true;
                    }
                }
            }
            if scopes.contains_key(&p.id()) {
                en_rhs_propio = false;
            }
        }
        cur = p;
    }
    false
}

/// ¿Este `identifier`/`type_identifier` es la propia declaración y no
/// un uso? Cubre el campo `name` (función, método, tipo, variable o
/// constante de paquete, parámetro, parámetro de tipo), el lado
/// izquierdo de `:=` y de `range`, el alias de un `switch` de tipo y
/// la clave de campo de un literal compuesto (`T{campo: v}`).
fn es_declaracion(node: Node, src: &str) -> bool {
    if field_role(node) == Some("name") {
        return true;
    }
    // La clave de un literal: identifier directo bajo literal_element
    // que es el campo `key` de un keyed_element.
    if let Some(parent) = node.parent() {
        if parent.kind() == "literal_element" {
            if let Some(gp) = parent.parent() {
                if gp.kind() == "keyed_element" && field_role(parent) == Some("key") {
                    return true;
                }
            }
        }
        if matches!(parent.kind(), "import_spec" | "package_clause") {
            return true;
        }
    }
    let mut cur = node;
    while let Some(p) = cur.parent() {
        let role = field_role(cur);
        match (p.kind(), role) {
            ("short_var_declaration", Some("left")) => return true,
            ("range_clause", Some("left")) => return true,
            ("type_switch_statement", Some("alias")) => {
                // Solo declara con `:=`; con `=` el alias es uso.
                let upto = &src[p.start_byte()..cur.end_byte()];
                if upto.contains(":=") {
                    return true;
                }
            }
            _ => {}
        }
        cur = p;
    }
    false
}

/// ¿Un `identifier`/`type_identifier` cuenta como uso de un nombre
/// (T-ONB-02)? No: predeclarados, declaraciones, la clave de un
/// literal, el nombre de un tipo ya cubierto por su `qualified_type`,
/// el calificador de paquete de un selector (`srv` en `srv.F()` no es
/// el símbolo `srv`, manda el sitio del selector) ni un nombre tapado
/// por un ámbito que lo encierra.
fn es_uso_de_nombre(
    node: Node,
    src: &str,
    imports: &BTreeMap<String, ImportBinding>,
    scopes: &BTreeMap<usize, BTreeSet<String>>,
    tipos: &BTreeMap<usize, BTreeSet<String>>,
    tipos_locales: &BTreeMap<usize, BTreeSet<String>>,
) -> bool {
    let name = text(node, src);
    if name.is_empty() || name == "_" || es_predeclarado_go(name) {
        return false;
    }
    if es_declaracion(node, src) {
        return false;
    }
    if let Some(parent) = node.parent() {
        if parent.kind() == "qualified_type" {
            return false;
        }
        if node.kind() == "identifier"
            && parent.kind() == "selector_expression"
            && field_role(node) == Some("operand")
            && imports.contains_key(name)
            && !sombreado(node, src, scopes, tipos, tipos_locales)
        {
            return false;
        }
    }
    !sombreado(node, src, scopes, tipos, tipos_locales)
}

/// ¿Un `selector_expression` lleva sitio de referencia? Como hasta
/// T-ONB-02: la función de una llamada y el argumento directo de una
/// llamada (función usada como valor). Nuevo: un miembro de paquete
/// calificado en cualquier expresión (`pkg.Constante`), con el
/// operando importado y no tapado. Un valor de método a secas
/// (`p.apagar` devuelto) no entra: es la causa ajena investigada
/// en T-ONB-02, punto 4.
fn es_sitio_selector(
    node: Node,
    src: &str,
    imports: &BTreeMap<String, ImportBinding>,
    scopes: &BTreeMap<usize, BTreeSet<String>>,
    tipos: &BTreeMap<usize, BTreeSet<String>>,
    tipos_locales: &BTreeMap<usize, BTreeSet<String>>,
) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    if parent.kind() == "call_expression" && field_role(node) == Some("function") {
        return true;
    }
    if parent.kind() == "argument_list" {
        return true;
    }
    if let Some(op) = node.child_by_field_name("operand") {
        if op.kind() == "identifier" {
            let name = text(op, src);
            if imports.contains_key(name) && !sombreado(op, src, scopes, tipos, tipos_locales) {
                return true;
            }
        }
    }
    false
}

/// Kind-only shape of a node down to a fixed depth — never text, so
/// identifiers, literals and types are erased and two functions with
/// the same shape share their skeleton. Same transport as the
/// TypeScript row.
fn go_shape(node: Node, depth: u8) -> String {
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
                .map(|c| go_shape(*c, depth + 1))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

/// The `|`-joined shapes of a function body's top-level statements.
/// `None` without a body; `Some("")` for an empty body (falsy
/// downstream, like the other rows).
fn go_skeleton(func: Node) -> Option<String> {
    let body = func.child_by_field_name("body")?;
    Some(
        children_of(body)
            .into_iter()
            .filter(|c| c.is_named())
            .map(|s| go_shape(s, 0))
            .collect::<Vec<_>>()
            .join("|"),
    )
}

/// The file's package name (`package server` → `server`): the
/// `package_clause` straight under the `source_file`. Empty when the
/// text declares none (unparseable). It travels in every symbol's
/// `module` so the graph knows the package without rereading the
/// source (T-RUST-19AM: package = directory, same-package visibility).
fn package_of(root: Node, src: &str) -> String {
    children_of(root)
        .into_iter()
        .find(|c| c.kind() == "package_clause")
        .and_then(|clause| {
            children_of(clause)
                .into_iter()
                .find(|c| c.is_named())
                .map(|c| text(c, src).to_owned())
        })
        .unwrap_or_default()
}

/// Valores GOOS (carril de sistema operativo del `go tool dist list`):
/// el lenguaje, no un repo — el sufijo `_linux.go` y la restricción
/// `//go:build linux` nombran estos.
const GO_OS: &[&str] = &[
    "aix", "android", "darwin", "dragonfly", "freebsd", "hurd", "illumos", "ios", "js",
    "linux", "netbsd", "openbsd", "plan9", "solaris", "wasip1", "windows", "zos",
];

/// Valores GOARCH (carril de arquitectura): el sufijo
/// `_linux_amd64.go` y la restricción `//go:build amd64` nombran estos.
const GO_ARCH: &[&str] = &[
    "386", "amd64", "arm", "arm64", "loong64", "mips", "mips64", "mips64le", "mipsle",
    "ppc64", "ppc64le", "riscv64", "s390x", "sparc64", "wasm",
];

/// Un GOOS como predicado `cfg` (`linux` → `target_os = "linux"`, el
/// mismo transporte que la fila Rust para que la regla de plataforma
/// los compare sin código por lenguaje). `android` implica `linux` e
/// `ios` implica `darwin` (el toolchain satisface ambas): viajan las
/// dos para que un `_android` nunca se declare excluyente de un
/// `_linux` con el que convive.
fn go_os_pred(os: &str) -> Vec<String> {
    let mut out = vec![format!("target_os = \"{os}\"")];
    match os {
        "android" => out.push("target_os = \"linux\"".to_owned()),
        "ios" => out.push("target_os = \"darwin\"".to_owned()),
        _ => {}
    }
    out
}

/// Un término de restricción (`linux`, `amd64`, `unix`) como
/// predicado `cfg`. Lo que no es plataforma (`go1.21`, `cgo`, …)
/// da `None`: se ignora en una conjunción y anula una disyunción.
fn go_build_term(term: &str) -> Option<String> {
    if term == "unix" {
        return Some("unix".to_owned());
    }
    if GO_OS.contains(&term) {
        let ps = go_os_pred(term);
        if ps.len() == 1 {
            return Some(ps.into_iter().next().expect("uno"));
        }
        return Some(format!("all({})", ps.join(", ")));
    }
    if GO_ARCH.contains(&term) {
        return Some(format!("target_arch = \"{term}\""));
    }
    None
}

/// Las condiciones de plataforma del sufijo del archivo (T-RUST-19AN):
/// `f_linux.go`, `f_windows_amd64.go` (antes de `_test` cuando lo
/// hay: `f_linux_test.go` también condiciona). Cada una viaja como
/// predicado `cfg` (`target_os` / `target_arch`).
fn go_file_conds(rel: &str) -> Vec<String> {
    let base = rel.rsplit('/').next().unwrap_or(rel);
    let stem = base.strip_suffix(".go").unwrap_or(base);
    let stem = stem.strip_suffix("_test").unwrap_or(stem);
    let parts: Vec<&str> = stem.split('_').collect();
    let mut oss: Vec<&str> = Vec::new();
    let mut archs: Vec<&str> = Vec::new();
    if parts.len() >= 2 {
        let (a, b) = (parts[parts.len() - 2], parts[parts.len() - 1]);
        if GO_OS.contains(&a) && GO_ARCH.contains(&b) {
            oss.push(a);
            archs.push(b);
        }
    }
    if oss.is_empty() && archs.is_empty() {
        if let Some(last) = parts.last() {
            if GO_OS.contains(last) {
                oss.push(last);
            } else if GO_ARCH.contains(last) {
                archs.push(last);
            }
        }
    }
    let mut out = Vec::new();
    for o in oss {
        out.extend(go_os_pred(o));
    }
    for a in archs {
        out.push(format!("target_arch = \"{a}\""));
    }
    out
}

/// Tokens de una expresión `//go:build` (`&&`, `||`, `!`, paréntesis,
/// identificadores con `.` como `go1.21`). Basura ⇒ sin tokens (la
/// expresión no demuestra nada). Recorre caracteres completos
/// (T-RUST-19DU): cortar por byte en medio de uno de varios bytes
/// paniquea.
fn go_build_tokens(src: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let rest = &src[i..];
        if rest.starts_with("&&") {
            toks.push("&&".to_owned());
            i += 2;
            continue;
        }
        if rest.starts_with("||") {
            toks.push("||".to_owned());
            i += 2;
            continue;
        }
        let c = rest.chars().next().expect("rest no vacío");
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        if c == '!' || c == '(' || c == ')' {
            toks.push(c.to_string());
            i += c.len_utf8();
            continue;
        }
        let fin = rest
            .char_indices()
            .find(|(_, c)| !(c.is_alphanumeric() || *c == '_' || *c == '.'))
            .map(|(off, _)| off)
            .unwrap_or(rest.len());
        if fin == 0 {
            return Vec::new();
        }
        toks.push(rest[..fin].to_owned());
        i += fin;
    }
    toks
}

/// Traductor `//go:build` → predicado `cfg` (`any`/`all`/`not` sobre
/// `target_os` / `target_arch` / `unix`). `None` no demuestra
/// plataforma: un término desconocido en OR anula la rama (podría
/// cubrirlo todo), en AND se ignora (lo que queda sigue necesario),
/// y una expresión rota o vacía no condiciona.
struct GoBuildParser<'a> {
    toks: &'a [String],
    i: usize,
}

impl GoBuildParser<'_> {
    fn peek(&self) -> Option<&str> {
        self.toks.get(self.i).map(String::as_str)
    }

    fn next(&mut self) -> Option<String> {
        let t = self.toks.get(self.i).cloned()?;
        self.i += 1;
        Some(t)
    }

    fn parse_or(&mut self) -> Option<String> {
        let first = self.parse_and()?;
        let mut parts = vec![first];
        while self.peek() == Some("||") {
            self.i += 1;
            parts.push(self.parse_and()?);
        }
        if parts.len() == 1 {
            return Some(parts.into_iter().next().expect("uno"));
        }
        Some(format!("any({})", parts.join(", ")))
    }

    fn parse_and(&mut self) -> Option<String> {
        let mut parts = Vec::new();
        match self.parse_unary() {
            Some(p) => parts.push(p),
            None => {}
        }
        while self.peek() == Some("&&") {
            self.i += 1;
            if let Some(p) = self.parse_unary() {
                parts.push(p);
            }
        }
        if parts.is_empty() {
            return None;
        }
        if parts.len() == 1 {
            return Some(parts.into_iter().next().expect("uno"));
        }
        Some(format!("all({})", parts.join(", ")))
    }

    fn parse_unary(&mut self) -> Option<String> {
        if self.peek() == Some("!") {
            self.i += 1;
            return Some(format!("not({})", self.parse_unary()?));
        }
        if self.peek() == Some("(") {
            self.i += 1;
            let e = self.parse_or()?;
            if self.peek() != Some(")") {
                return None;
            }
            self.i += 1;
            return Some(e);
        }
        go_build_term(&self.next()?)
    }
}

/// Una expresión `//go:build` como predicado `cfg`, o `None` cuando
/// no demuestra plataforma.
fn go_build_expr(src: &str) -> Option<String> {
    let toks = go_build_tokens(src);
    let mut p = GoBuildParser { toks: &toks, i: 0 };
    let out = p.parse_or()?;
    if p.i != toks.len() {
        return None;
    }
    Some(out)
}

/// Una línea `// +build` como predicado `cfg`: el espacio es OR y la
/// coma es AND, así que se lee como su `//go:build` equivalente. Un
/// término vacío (`linux,`) está mal escrito y no demuestra nada.
fn go_plus_line(line: &str) -> Option<String> {
    let groups: Vec<&str> = line.split_whitespace().collect();
    if groups.iter().any(|g| g.split(',').any(str::is_empty)) {
        return None;
    }
    go_build_expr(&groups.join(" || ").replace(',', " && "))
}

/// Las condiciones de plataforma del encabezado del archivo
/// (T-RUST-19AN): expresiones `//go:build` y líneas `// +build`
/// antes de la primera línea de código. Varias líneas `+build`
/// van en OR; una línea anulada anula solo su aporte cuando hay
/// una `//go:build` que sí demuestra, pero dos líneas `+build`
/// con una anulada no demuestran nada juntas.
fn go_build_conds(src: &str) -> Vec<String> {
    let mut build_exprs: Vec<String> = Vec::new();
    let mut plus_lines: Vec<String> = Vec::new();
    for line in src.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(rest) = t.strip_prefix("//go:build") {
            build_exprs.push(rest.trim().to_owned());
            continue;
        }
        if let Some(rest) = t.strip_prefix("//") {
            let rest = rest.trim();
            if let Some(body) = rest.strip_prefix("+build") {
                plus_lines.push(body.trim().to_owned());
            }
            continue;
        }
        break;
    }
    let mut out = Vec::new();
    for e in &build_exprs {
        if let Some(p) = go_build_expr(e) {
            out.push(p);
        }
    }
    if !plus_lines.is_empty() {
        let mut lines: Vec<String> = Vec::new();
        let mut ok = true;
        for l in &plus_lines {
            match go_plus_line(l) {
                Some(p) => lines.push(p),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            if lines.len() == 1 {
                out.push(lines.into_iter().next().expect("una"));
            } else if !lines.is_empty() {
                out.push(format!("any({})", lines.join(", ")));
            }
        }
    }
    out
}

/// Extract one Go source text into [`FileFacts`]. A text the grammar
/// does not parse yields empty facts, never a panic.
pub fn extract_go(src: &str) -> Option<FileFacts> {
    extract_go_inner(src, &[])
}

/// Extract one Go source with its path (T-RUST-19AN): suma a las
/// restricciones del encabezado las del sufijo `_goos`/`_goarch`
/// del archivo. Cada condición viaja como `cfg_conds` por función,
/// el mismo transporte que la fila Rust.
pub fn extract_go_for_path(rel: &str, src: &str) -> Option<FileFacts> {
    let file_conds = go_file_conds(rel);
    extract_go_inner(src, &file_conds)
}

/// Núcleo compartido: hechos del árbol más las condiciones de
/// plataforma del archivo (sufijo + encabezado) por función.
fn extract_go_inner(src: &str, file_conds: &[String]) -> Option<FileFacts> {
    let language: tree_sitter::Language = tree_sitter_go::LANGUAGE.into();
    let mut parser = tree_sitter::Parser::new();
    if parser.set_language(&language).is_err() {
        return Some(FileFacts::default());
    }
    let Some(tree) = parser.parse(src, None) else {
        return Some(FileFacts::default());
    };
    let root = tree.root_node();
    let nodes = crate::walk_nodes(root);
    let package = package_of(root, src);

    // Symbols: functions, methods (+owner), types, package-level
    // vars/consts. A `var_spec` is a symbol only at the top level
    // (parent `var`/`const` declaration straight under the file):
    // locals travel in `locales` instead.
    let mut symbols: Vec<SymbolFact> = Vec::new();
    let mut method_owners: Vec<MethodOwner> = Vec::new();
    let mut named_exports: Vec<String> = Vec::new();
    let mut bodies: BTreeMap<(u32, String), Node> = BTreeMap::new();
    for &n in &nodes {
        match n.kind() {
            "function_declaration" => {
                let Some(name_node) = n.child_by_field_name("name") else {
                    continue;
                };
                let name = text(name_node, src).to_owned();
                symbols.push(SymbolFact {
                    name: name.clone(),
                    kind: "function".to_owned(),
                    line: line_of(n),
                    end: end_of(n),
                    module: package.clone(),
                });
                bodies.insert((line_of(n), name.clone()), n);
                if is_exported(&name) && !named_exports.contains(&name) {
                    named_exports.push(name);
                }
            }
            "method_declaration" => {
                let Some(name_node) = n.child_by_field_name("name") else {
                    continue;
                };
                let name = text(name_node, src).to_owned();
                let owner = n
                    .child_by_field_name("receiver")
                    .map(|r| receiver_owner(r, src))
                    .unwrap_or_default();
                symbols.push(SymbolFact {
                    name: name.clone(),
                    kind: "function".to_owned(),
                    line: line_of(n),
                    end: end_of(n),
                    module: package.clone(),
                });
                if !owner.is_empty() {
                    method_owners.push(MethodOwner {
                        line: line_of(n),
                        name: name.clone(),
                        owner,
                    });
                }
                bodies.insert((line_of(n), name.clone()), n);
                if is_exported(&name) && !named_exports.contains(&name) {
                    named_exports.push(name);
                }
            }
            "type_spec" | "type_alias" => {
                let Some(name_node) = n.child_by_field_name("name") else {
                    continue;
                };
                let name = text(name_node, src).to_owned();
                symbols.push(SymbolFact {
                    name: name.clone(),
                    kind: "type".to_owned(),
                    line: line_of(name_node),
                    end: end_of(name_node),
                    module: package.clone(),
                });
                if is_exported(&name) && !named_exports.contains(&name) {
                    named_exports.push(name);
                }
            }
            "var_spec" | "const_spec" => {
                // Nivel de paquete: el padre es `var`/`const` directo o
                // a través de `var_spec_list` (`var ( … )` en grupo).
                let mut top = false;
                let mut up = n.parent();
                if up.is_some_and(|p| p.kind() == "var_spec_list") {
                    up = up.and_then(|p| p.parent());
                }
                if up.is_some_and(|p| {
                    matches!(p.kind(), "var_declaration" | "const_declaration")
                        && p.parent().is_some_and(|g| g.kind() == "source_file")
                }) {
                    top = true;
                }
                if !top {
                    continue;
                }
                for (line, name) in direct_idents(n, src) {
                    symbols.push(SymbolFact {
                        name: name.clone(),
                        kind: "type".to_owned(),
                        line,
                        end: line,
                        module: package.clone(),
                    });
                    if is_exported(&name) && !named_exports.contains(&name) {
                        named_exports.push(name);
                    }
                }
            }
            _ => {}
        }
    }
    // Tightest-first (stable), like the other rows.
    symbols.sort_by_key(|s| s.end - s.line);

    // Locales: bound names per function/method, by `(line, name)`.
    let mut locales: Vec<LocaleScope> = Vec::new();
    for s in symbols.iter().filter(|s| s.kind == "function") {
        if let Some(&node) = bodies.get(&(s.line, s.name.clone())) {
            let names: BTreeSet<String> = bound_names(node, src)
                .into_iter()
                .map(|(_, name)| name)
                .collect();
            locales.push(LocaleScope {
                line: s.line,
                name: s.name.clone(),
                names: names.into_iter().collect(),
            });
        }
    }
    locales.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));

    // Imports: static bindings by local name; renames in `alias`.
    let mut alias: BTreeMap<String, String> = BTreeMap::new();
    let mut imports: BTreeMap<String, ImportBinding> = BTreeMap::new();
    for &n in &nodes {
        if n.kind() != "import_spec" {
            continue;
        }
        let Some(path_node) = n.child_by_field_name("path") else {
            continue;
        };
        let path = unquote(text(path_node, src));
        if path.is_empty() {
            continue;
        }
        let default = default_name(&path);
        let local = match n.child_by_field_name("name") {
            None => default.clone(),
            Some(name_node) => match name_node.kind() {
                "package_identifier" => text(name_node, src).to_owned(),
                "dot" => ".".to_owned(),
                "blank_identifier" => "_".to_owned(),
                _ => text(name_node, src).to_owned(),
            },
        };
        if local.is_empty() {
            continue;
        }
        if local != default && local != "." && local != "_" {
            alias.insert(local.clone(), default.clone());
        }
        let imported = if local == "." || local == "_" {
            local.clone()
        } else {
            default
        };
        imports.insert(
            local,
            ImportBinding {
                imported,
                spec: path,
            },
        );
    }

    // Reference sites (T-ONB-02): every use of a name in walk order,
    // not only calls. Bare identifiers and type names travel lexical
    // (`1.0`); selectors and qualified types travel with their written
    // path at attribute weight (`0.25`, `lexico` false), like calls
    // always did. Functions used as values keep counting (T-RUST-19AM):
    // a bare identifier or selector that is a direct call argument
    // (`http.HandleFunc("/", h)`) is visited here like any other use.
    // Declaration names, literal field keys, shadowed names and
    // predeclared identifiers never become sites (`es_uso_de_nombre`);
    // locals still shadow downstream through `locales` as well.
    let mut scopes: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut tipos: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut tipos_locales: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for &n in &nodes {
        match n.kind() {
            "function_declaration" | "method_declaration" | "func_literal" => {
                scopes.insert(n.id(), scope_bound_names(n, src));
                tipos.insert(n.id(), type_param_names(n, src));
                tipos_locales.insert(n.id(), local_type_names(n, src));
            }
            "type_spec" | "type_alias" => {
                tipos.insert(n.id(), type_param_names(n, src));
            }
            _ => {}
        }
    }
    let mut ref_sites: Vec<RefSite> = Vec::new();
    for &n in &nodes {
        match n.kind() {
            "identifier" | "type_identifier" => {
                if es_uso_de_nombre(n, src, &imports, &scopes, &tipos, &tipos_locales) {
                    ref_sites.push(RefSite {
                        line: line_of(n),
                        name: text(n, src).to_owned(),
                        fuerza: 1.0,
                        lexico: true,
                        path: String::new(),
                    });
                }
            }
            "selector_expression" => {
                if es_sitio_selector(n, src, &imports, &scopes, &tipos, &tipos_locales) {
                    let (Some(operand), Some(field)) = (
                        n.child_by_field_name("operand"),
                        n.child_by_field_name("field"),
                    ) else {
                        continue;
                    };
                    ref_sites.push(RefSite {
                        line: line_of(n),
                        name: text(field, src).to_owned(),
                        fuerza: 0.25,
                        lexico: false,
                        path: format!("{}.{}", text(operand, src), text(field, src)),
                    });
                }
            }
            "qualified_type" => {
                let (Some(pkg), Some(name)) = (
                    n.child_by_field_name("package"),
                    n.child_by_field_name("name"),
                ) else {
                    continue;
                };
                let name = text(name, src);
                if !name.is_empty() && name != "_" {
                    ref_sites.push(RefSite {
                        line: line_of(n),
                        name: name.to_owned(),
                        fuerza: 0.25,
                        lexico: false,
                        path: format!("{}.{}", text(pkg, src), name),
                    });
                }
            }
            _ => {}
        }
    }

    let branches = crate::if_branches(&nodes, "if_statement");

    // Skeletons, one per function symbol in walk order.
    let skeletons: Vec<SkeletonEntry> = symbols
        .iter()
        .filter(|s| s.kind == "function")
        .map(|s| {
            let skeleton = bodies
                .get(&(s.line, s.name.clone()))
                .and_then(|n| go_skeleton(*n));
            SkeletonEntry {
                line: s.line,
                name: s.name.clone(),
                skeleton,
            }
        })
        .collect();

    // T-RUST-19AN: condiciones de plataforma del archivo (sufijo
    // `_goos`/`_goarch` + `//go:build` / `// +build` del encabezado):
    // viajan como `cfg_conds` por función, el mismo transporte que la
    // fila Rust, para que la regla de plataforma las lea sin código
    // por lenguaje. Sin condición, vacío como antes.
    let mut conds: Vec<String> = file_conds.to_vec();
    conds.extend(go_build_conds(src));
    conds.sort();
    conds.dedup();
    let mut cfg_conds: Vec<CfgCond> = Vec::new();
    for s in symbols.iter().filter(|s| s.kind == "function") {
        for c in &conds {
            cfg_conds.push(CfgCond {
                line: s.line,
                name: s.name.clone(),
                cfg: c.clone(),
            });
        }
    }

    Some(FileFacts {
        symbols,
        locales,
        alias,
        branches,
        ref_sites,
        decorators: Vec::new(),
        skeletons,
        blocks: Vec::new(),
        default_exports: Vec::new(),
        named_exports,
        strings: Vec::new(),
        is_module: false,
        imports,
        ambient: Vec::new(),
        reexports: Vec::new(),
        impl_methods: Vec::new(),
        method_owners,
        cfg_conds,
        macro_uses: Vec::new(),
        waits: Vec::new(),
        suspense: Vec::new(),
        directive: String::new(),
        decl_fields: Vec::new(),
        pattern_receivers: Vec::new(),
        deferred_receivers: Vec::new(),
        fn_returns: Vec::new(),
    })
}
