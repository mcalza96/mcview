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
pub(crate) fn receiver_owner(recv: Node, src: &str) -> String {
    let param = children_of(recv)
        .into_iter()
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
/// `a, b int` parameter, one `x, y := …` left-hand side), in one
/// cursor pass over the children.
fn direct_idents(node: Node, src: &str) -> Vec<(u32, String)> {
    children_of(node)
        .into_iter()
        .filter(|c| c.kind() == "identifier")
        .map(|c| (line_of(c), text(c, src).to_owned()))
        .collect()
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

pub(crate) fn es_predeclarado_go(name: &str) -> bool {
    PREDECLARADOS_GO.binary_search(&name).is_ok()
}

/// Nombres de los parámetros de tipo declarados en un nodo (`List[T]`,
/// `func F[T any](…)`): el campo `type_parameters`, con cada
/// `type_parameter_declaration` aportando su nombre. Se recorre una
/// sola vez por declaración declarante, sobre su subárbol acotado.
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

/// Nombres del lado izquierdo de un `:=` o de un `range` (los que la
/// declaración liga), para saber si un uso está en su lado derecho.
/// Se calcula una vez por declaración, no por identificador.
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

/// Un marco de la pila del recorrido único de arriba abajo: el nodo
/// abierto, el campo en que entra respecto de su padre (`name`,
/// `left`, `body`, …; lo da el cursor al bajar, sin buscar entre
/// hermanos ni subir padres) y dos marcas heredadas de la ligadura:
/// estar en el lado izquierdo de un `range` o en el alias de un
/// `switch` de tipo con `:=`, que es donde el pase liga nombres. El
/// marco de un `type_switch_statement` además recuerda si su alias
/// declara (`:=` hasta el fin del alias), para la exclusión de la
/// declaración al resolver el candidato ya con el árbol cerrado.
struct Marco<'a> {
    id: usize,
    padre: Option<usize>,
    tipo: &'a str,
    rol: Option<&'static str>,
    en_left_range: bool,
    en_alias_switch: bool,
    alias_switch_declara: bool,
}

/// Lo ligado dentro de un ámbito de función/método/literal, acumulado
/// al pasar por él en el único recorrido: nombres de valor ligados
/// (parámetros, receptor y resultados incluidos, `var`/`const`,
/// `:=`, `range` y alias de `switch` de tipo; los literales de
/// función anidados abren el suyo y no aportan hacia afuera, como en
/// el antiguo `bound_names`), tipos declarados dentro y parámetros
/// de tipo de la propia declaración.
#[derive(Default)]
struct AmbitoGo {
    ligados: BTreeSet<String>,
    tipos_locales: BTreeSet<String>,
    params_tipo: BTreeSet<String>,
}

/// Un sitio candidato anotado al pasar por su nodo, con el índice de
/// su marco padre: la pila de ancestros se rehace desde ahí, sin una
/// copia por nombre (en una suma de miles de términos la copia era
/// memoria cuadrática). La decisión de si es uso necesita
/// los ámbitos completos (un local declarado más abajo tapa igual),
/// así que se resuelve tras el recorrido desde la pila anotada, sin
/// volver al árbol: ni subir al padre ni búsqueda entre hermanos,
/// que en una tabla grande hacían el tiempo cuadrático (T-ONB-02,
/// devolución 1).
enum Candidato {
    Nombre {
        es_tipo: bool,
        linea: u32,
        nombre: String,
        rol: Option<&'static str>,
        padre: Option<usize>,
    },
    Selector {
        linea: u32,
        campo: String,
        camino: String,
        rol: Option<&'static str>,
        padre: Option<usize>,
        operando: Option<(String, usize)>,
    },
    Calificado {
        linea: u32,
        nombre: String,
        camino: String,
    },
}

/// Estado del único recorrido de arriba abajo de un archivo Go, con
/// un `TreeCursor`: la pila de marcos abiertos decide en el momento
/// el nivel de paquete de un `var_spec`, el ámbito que liga cada
/// nombre y la pila que viaja con cada candidato.
struct PaseGo<'a> {
    src: &'a str,
    paquete: String,
    /// Todos los marcos del archivo, y los índices de los abiertos.
    marcos: Vec<Marco<'a>>,
    abiertos: Vec<usize>,
    pila_ambitos: Vec<usize>,
    ambitos: BTreeMap<usize, AmbitoGo>,
    tipos: BTreeMap<usize, BTreeSet<String>>,
    lado_izq: BTreeMap<usize, BTreeSet<String>>,
    symbols: Vec<SymbolFact>,
    method_owners: Vec<MethodOwner>,
    named_exports: Vec<String>,
    exportaciones: BTreeSet<String>,
    bodies: BTreeMap<(u32, String), Node<'a>>,
    alias: BTreeMap<String, String>,
    imports: BTreeMap<String, ImportBinding>,
    candidatos: Vec<Candidato>,
    ifs: Vec<Node<'a>>,
}

impl<'a> PaseGo<'a> {
    fn nuevo(src: &'a str, paquete: String) -> Self {
        PaseGo {
            src,
            paquete,
            marcos: Vec::new(),
            abiertos: Vec::new(),
            pila_ambitos: Vec::new(),
            ambitos: BTreeMap::new(),
            tipos: BTreeMap::new(),
            lado_izq: BTreeMap::new(),
            symbols: Vec::new(),
            method_owners: Vec::new(),
            named_exports: Vec::new(),
            exportaciones: BTreeSet::new(),
            bodies: BTreeMap::new(),
            alias: BTreeMap::new(),
            imports: BTreeMap::new(),
            candidatos: Vec::new(),
            ifs: Vec::new(),
        }
    }

    /// El marco abierto `n` niveles arriba (0 = el padre).
    fn arriba(&self, n: usize) -> Option<&Marco<'a>> {
        let i = self.abiertos.len().checked_sub(n + 1)?;
        Some(&self.marcos[self.abiertos[i]])
    }

    fn ligar(&mut self, nombres: Vec<String>) {
        if let Some(&id) = self.pila_ambitos.last() {
            if let Some(ambito) = self.ambitos.get_mut(&id) {
                ambito.ligados.extend(nombres);
            }
        }
    }

    fn exportar(&mut self, nombre: &str) {
        if is_exported(nombre) && self.exportaciones.insert(nombre.to_owned()) {
            self.named_exports.push(nombre.to_owned());
        }
    }

    /// Entrada a un nodo (el cursor ya está en él y `rol` es su campo
    /// en el padre): abre ámbito si declara, liga lo que el nodo
    /// liga, anota símbolos, imports y candidatos, y apila su marco.
    fn entrar(&mut self, node: Node<'a>, rol: Option<&'static str>) {
        let tipo = node.kind();
        let src = self.src;
        let es_ambito = matches!(
            tipo,
            "function_declaration" | "method_declaration" | "func_literal"
        );
        let (en_left_range, en_alias_switch) = if es_ambito {
            (false, false)
        } else if let Some(padre) = self.arriba(0) {
            (
                padre.en_left_range
                    || (padre.tipo == "range_clause" && rol == Some("left")),
                padre.en_alias_switch
                    || (padre.tipo == "type_switch_statement"
                        && rol == Some("alias")
                        && padre.alias_switch_declara),
            )
        } else {
            (false, false)
        };
        let alias_switch_declara = tipo == "type_switch_statement"
            && node.child_by_field_name("alias").is_some_and(|alias| {
                src[node.start_byte()..alias.end_byte()].contains(":=")
            });

        if es_ambito || matches!(tipo, "type_spec" | "type_alias") {
            let params = type_param_names(node, src);
            self.tipos.insert(node.id(), params.clone());
            if es_ambito {
                self.ambitos.insert(
                    node.id(),
                    AmbitoGo {
                        params_tipo: params,
                        ..AmbitoGo::default()
                    },
                );
                self.pila_ambitos.push(node.id());
            }
        }

        match tipo {
            "function_declaration" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    let name = text(name_node, src).to_owned();
                    self.symbols.push(SymbolFact {
                        name: name.clone(),
                        kind: "function".to_owned(),
                        line: line_of(node),
                        end: end_of(node),
                        module: self.paquete.clone(),
                    });
                    self.bodies.insert((line_of(node), name.clone()), node);
                    self.exportar(&name);
                }
            }
            "method_declaration" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    let name = text(name_node, src).to_owned();
                    let owner = node
                        .child_by_field_name("receiver")
                        .map(|r| receiver_owner(r, src))
                        .unwrap_or_default();
                    self.symbols.push(SymbolFact {
                        name: name.clone(),
                        kind: "function".to_owned(),
                        line: line_of(node),
                        end: end_of(node),
                        module: self.paquete.clone(),
                    });
                    if !owner.is_empty() {
                        self.method_owners.push(MethodOwner {
                            line: line_of(node),
                            name: name.clone(),
                            owner,
                        });
                    }
                    self.bodies.insert((line_of(node), name.clone()), node);
                    self.exportar(&name);
                }
            }
            "type_spec" | "type_alias" => {
                if let Some(name_node) = node.child_by_field_name("name") {
                    let name = text(name_node, src).to_owned();
                    self.symbols.push(SymbolFact {
                        name: name.clone(),
                        kind: "type".to_owned(),
                        line: line_of(name_node),
                        end: end_of(name_node),
                        module: self.paquete.clone(),
                    });
                    self.exportar(&name);
                    if let Some(&id) = self.pila_ambitos.last() {
                        if let Some(ambito) = self.ambitos.get_mut(&id) {
                            ambito.tipos_locales.insert(name);
                        }
                    }
                }
            }
            "var_spec" | "const_spec" => {
                let directos = direct_idents(node, src);
                self.ligar(
                    directos.iter().map(|(_, nombre)| nombre.clone()).collect(),
                );
                // Nivel de paquete: el padre es `var`/`const` directo
                // o a través de `var_spec_list`, y ese `var`/`const`
                // cuelga del archivo. La pila lo dice sin subir.
                let en_lista = self.arriba(0).is_some_and(|m| m.tipo == "var_spec_list");
                let decl = usize::from(en_lista);
                let top = self.arriba(decl).is_some_and(|m| {
                    matches!(m.tipo, "var_declaration" | "const_declaration")
                }) && self.arriba(decl + 1).is_some_and(|m| m.tipo == "source_file");
                if top {
                    // What is written inside a value belongs to it (a table
                    // of functions, a function literal). `var a, b = …`
                    // does not say which of the two.
                    let unico = directos.len() == 1;
                    for (line, name) in directos {
                        self.symbols.push(SymbolFact {
                            name: name.clone(),
                            kind: "type".to_owned(),
                            line,
                            end: if unico { end_of(node) } else { line },
                            module: self.paquete.clone(),
                        });
                        self.exportar(&name);
                    }
                }
            }
            "parameter_list" => {
                let mut nombres = Vec::new();
                for c in children_of(node) {
                    if c.kind() == "parameter_declaration" {
                        nombres.extend(
                            direct_idents(c, src)
                                .into_iter()
                                .map(|(_, nombre)| nombre),
                        );
                    }
                }
                self.ligar(nombres);
            }
            "short_var_declaration" => {
                self.lado_izq.insert(node.id(), lhs_names(node, src));
                let nombres = children_of(node)
                    .into_iter()
                    .find(|c| c.is_named())
                    .map(|lhs| {
                        direct_idents(lhs, src)
                            .into_iter()
                            .map(|(_, nombre)| nombre)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                self.ligar(nombres);
            }
            "range_clause" => {
                self.lado_izq.insert(node.id(), lhs_names(node, src));
            }
            "import_spec" => {
                if let Some(path_node) = node.child_by_field_name("path") {
                    let path = unquote(text(path_node, src));
                    if !path.is_empty() {
                        let default = default_name(&path);
                        let local = match node.child_by_field_name("name") {
                            None => default.clone(),
                            Some(name_node) => match name_node.kind() {
                                "package_identifier" => text(name_node, src).to_owned(),
                                "dot" => ".".to_owned(),
                                "blank_identifier" => "_".to_owned(),
                                _ => text(name_node, src).to_owned(),
                            },
                        };
                        if !local.is_empty() {
                            if local != default && local != "." && local != "_" {
                                self.alias.insert(local.clone(), default.clone());
                            }
                            let imported = if local == "." || local == "_" {
                                local.clone()
                            } else {
                                default
                            };
                            self.imports.insert(
                                local,
                                ImportBinding {
                                    imported,
                                    spec: path,
                                },
                            );
                        }
                    }
                }
            }
            "if_statement" => self.ifs.push(node),
            _ => {}
        }

        let padre = self.abiertos.last().copied();
        match tipo {
            "identifier" => {
                let nombre = text(node, src).to_owned();
                if en_left_range || en_alias_switch {
                    self.ligar(vec![nombre.clone()]);
                }
                self.candidatos.push(Candidato::Nombre {
                    es_tipo: false,
                    linea: line_of(node),
                    nombre,
                    rol,
                    padre,
                });
            }
            "type_identifier" => {
                self.candidatos.push(Candidato::Nombre {
                    es_tipo: true,
                    linea: line_of(node),
                    nombre: text(node, src).to_owned(),
                    rol,
                    padre,
                });
            }
            "selector_expression" => {
                if let (Some(operando), Some(campo)) = (
                    node.child_by_field_name("operand"),
                    node.child_by_field_name("field"),
                ) {
                    // El padre del operando es este selector: su marco
                    // se apila al final de esta entrada.
                    let operando_info = (operando.kind() == "identifier")
                        .then(|| (text(operando, src).to_owned(), self.marcos.len()));
                    self.candidatos.push(Candidato::Selector {
                        linea: line_of(node),
                        campo: text(campo, src).to_owned(),
                        camino: format!(
                            "{}.{}",
                            text(operando, src),
                            text(campo, src)
                        ),
                        rol,
                        padre,
                        operando: operando_info,
                    });
                }
            }
            "qualified_type" => {
                if let (Some(pkg), Some(nombre)) = (
                    node.child_by_field_name("package"),
                    node.child_by_field_name("name"),
                ) {
                    let nombre = text(nombre, src);
                    if !nombre.is_empty() && nombre != "_" {
                        self.candidatos.push(Candidato::Calificado {
                            linea: line_of(node),
                            nombre: nombre.to_owned(),
                            camino: format!("{}.{}", text(pkg, src), nombre),
                        });
                    }
                }
            }
            _ => {}
        }

        self.abiertos.push(self.marcos.len());
        self.marcos.push(Marco {
            id: node.id(),
            padre,
            tipo,
            rol,
            en_left_range,
            en_alias_switch,
            alias_switch_declara,
        });
    }

    /// Salida de un nodo: se cierra su marco y, si abría ámbito, el
    /// ámbito que ligaba.
    fn salir(&mut self, node: Node<'a>) {
        self.abiertos.pop();
        if matches!(
            node.kind(),
            "function_declaration" | "method_declaration" | "func_literal"
        ) {
            self.pila_ambitos.pop();
        }
    }
}

/// Los ancestros desde la raíz hasta el marco `desde`, incluido.
fn pila_hasta<'m, 'a>(marcos: &'m [Marco<'a>], desde: Option<usize>) -> Vec<&'m Marco<'a>> {
    let mut out: Vec<&Marco> =
        std::iter::successors(desde, |&i| marcos[i].padre).map(|i| &marcos[i]).collect();
    out.reverse();
    out
}

/// El campo del hijo que sigue bajo el ancestro `i` en la pila: el
/// rol guardado en el marco de ese hijo, o el rol del propio nodo
/// cuando el ancestro es su padre.
fn rol_en(
    ancestros: &[&Marco],
    i: usize,
    rol_nodo: Option<&'static str>,
) -> Option<&'static str> {
    if i + 1 < ancestros.len() {
        ancestros[i + 1].rol
    } else {
        rol_nodo
    }
}

/// ¿El nombre está tapado por un local, parámetro, parámetro de tipo
/// o tipo local de algún ámbito que lo encierra? Misma semántica que
/// el antiguo recorrido hacia arriba, ahora sobre la pila anotada en
/// el recorrido único: `scopes` trae, por id de
/// función/método/literal, sus nombres ligados de valor, que solo
/// tapan dentro del `body` (un parámetro no tapa el tipo de otro
/// parámetro); `tipos` trae los parámetros de tipo de cada
/// declaración genérica, que tapan en toda su firma; `tipos_locales`
/// trae los tipos declarados en cada cuerpo. Tipos y valores son
/// espacios de nombres distintos en Go: un `type_identifier` solo lo
/// tapan un parámetro de tipo o un tipo local, nunca una variable.
/// El lado derecho de un `:=` (o de un `range`) se evalúa antes de
/// ligar sus nombres: un uso ahí no lo tapa la ligadura de esa misma
/// declaración (`sh, err := sh()`), y el conjunto de la izquierda
/// viaja calculado una vez por declaración en `lado_izq`.
fn sombreado(
    ancestros: &[&Marco],
    rol_nodo: Option<&'static str>,
    nombre: &str,
    es_tipo: bool,
    scopes: &BTreeMap<usize, BTreeSet<String>>,
    tipos: &BTreeMap<usize, BTreeSet<String>>,
    tipos_locales: &BTreeMap<usize, BTreeSet<String>>,
    lado_izq: &BTreeMap<usize, BTreeSet<String>>,
) -> bool {
    let mut en_rhs_propio = false;
    for i in (0..ancestros.len()).rev() {
        let p = ancestros[i];
        let rol = rol_en(ancestros, i, rol_nodo);
        if rol == Some("right")
            && matches!(p.tipo, "short_var_declaration" | "range_clause")
            && lado_izq.get(&p.id).is_some_and(|s| s.contains(nombre))
        {
            en_rhs_propio = true;
        }
        if tipos.get(&p.id).is_some_and(|s| s.contains(nombre)) {
            return true;
        }
        if rol == Some("body") {
            if es_tipo {
                if tipos_locales
                    .get(&p.id)
                    .is_some_and(|s| s.contains(nombre))
                {
                    return true;
                }
            } else if !en_rhs_propio {
                if scopes.get(&p.id).is_some_and(|s| s.contains(nombre)) {
                    return true;
                }
            }
            if scopes.contains_key(&p.id) {
                en_rhs_propio = false;
            }
        }
    }
    false
}

/// ¿Este `identifier`/`type_identifier` es la propia declaración y no
/// un uso? Cubre el campo `name` (función, método, tipo, variable o
/// constante de paquete, parámetro, parámetro de tipo), el lado
/// izquierdo de `:=` y de `range`, el alias de un `switch` de tipo y
/// la clave de campo de un literal compuesto (`T{campo: v}`).
fn es_declaracion(
    ancestros: &[&Marco],
    rol_nodo: Option<&'static str>,
) -> bool {
    if rol_nodo == Some("name") {
        return true;
    }
    if let Some(padre) = ancestros.last() {
        if padre.tipo == "literal_element" {
            if ancestros.len() >= 2 {
                let abuelo = ancestros[ancestros.len() - 2];
                if abuelo.tipo == "keyed_element" && padre.rol == Some("key") {
                    return true;
                }
            }
        }
        if matches!(padre.tipo, "import_spec" | "package_clause") {
            return true;
        }
    }
    for i in 0..ancestros.len() {
        match (ancestros[i].tipo, rol_en(ancestros, i, rol_nodo)) {
            ("short_var_declaration", Some("left")) => return true,
            ("range_clause", Some("left")) => return true,
            ("type_switch_statement", Some("alias"))
                if ancestros[i].alias_switch_declara =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// ¿Un `identifier`/`type_identifier` cuenta como uso de un nombre
/// (T-ONB-02)? No: predeclarados, declaraciones, la clave de un
/// literal, el nombre de un tipo ya cubierto por su `qualified_type`,
/// el calificador de paquete de un selector (`srv` en `srv.F()` no es
/// el símbolo `srv`, manda el sitio del selector) ni un nombre tapado
/// por un ámbito que lo encierra.
#[allow(clippy::too_many_arguments)]
fn es_uso_de_nombre(
    ancestros: &[&Marco],
    rol_nodo: Option<&'static str>,
    nombre: &str,
    es_tipo: bool,
    imports: &BTreeMap<String, ImportBinding>,
    scopes: &BTreeMap<usize, BTreeSet<String>>,
    tipos: &BTreeMap<usize, BTreeSet<String>>,
    tipos_locales: &BTreeMap<usize, BTreeSet<String>>,
    lado_izq: &BTreeMap<usize, BTreeSet<String>>,
) -> bool {
    // T-RUST-19HD (vuelta 5): un predeclarado no se descarta aquí: el
    // llamante lo guarda aparte y el grafo decide si el paquete lo
    // define. Declaración, calificador y tapado por local mandan igual.
    if nombre.is_empty() || nombre == "_" {
        return false;
    }
    if es_declaracion(ancestros, rol_nodo) {
        return false;
    }
    if let Some(padre) = ancestros.last() {
        if padre.tipo == "qualified_type" {
            return false;
        }
        if !es_tipo
            && padre.tipo == "selector_expression"
            && rol_nodo == Some("operand")
            && imports.contains_key(nombre)
            && !sombreado(
                ancestros,
                rol_nodo,
                nombre,
                es_tipo,
                scopes,
                tipos,
                tipos_locales,
                lado_izq,
            )
        {
            return false;
        }
    }
    !sombreado(
        ancestros,
        rol_nodo,
        nombre,
        es_tipo,
        scopes,
        tipos,
        tipos_locales,
        lado_izq,
    )
}

/// ¿Un `selector_expression` lleva sitio de referencia? Como hasta
/// T-ONB-02: la función de una llamada y el argumento directo de una
/// llamada (función usada como valor). Nuevo: un miembro de paquete
/// calificado en cualquier expresión (`pkg.Constante`), con el
/// operando importado y no tapado. Un valor de método a secas
/// (`p.apagar` devuelto) no entra: es la causa ajena investigada
/// en T-ONB-02, punto 4.
#[allow(clippy::too_many_arguments)]
fn es_sitio_selector(
    ancestros: &[&Marco],
    rol_nodo: Option<&'static str>,
    operando: Option<(&str, &[&Marco])>,
    imports: &BTreeMap<String, ImportBinding>,
    scopes: &BTreeMap<usize, BTreeSet<String>>,
    tipos: &BTreeMap<usize, BTreeSet<String>>,
    tipos_locales: &BTreeMap<usize, BTreeSet<String>>,
    lado_izq: &BTreeMap<usize, BTreeSet<String>>,
) -> bool {
    let Some(padre) = ancestros.last() else {
        return false;
    };
    if padre.tipo == "call_expression" && rol_nodo == Some("function") {
        return true;
    }
    if padre.tipo == "argument_list" {
        return true;
    }
    if let Some((nombre_op, ancestros_op)) = operando {
        if imports.contains_key(nombre_op)
            && !sombreado(
                ancestros_op,
                Some("operand"),
                nombre_op,
                false,
                scopes,
                tipos,
                tipos_locales,
                lado_izq,
            )
        {
            return true;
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
/// y una expresión rota o vacía no condiciona. Cada paso devuelve
/// además si la expresión se entendió completa: es `false` cuando
/// dentro se descartó algún término. Un valor incompleto aún vale
/// como condición necesaria fuera de una negación, pero negarlo
/// inventaría algo no demostrado (`!(linux && cgo)` no es «no
/// Linux»: puede ser Linux sin cgo), así que `!` solo vale cuando
/// lo negado es completo (#326).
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

    fn parse_or(&mut self) -> (Option<String>, bool) {
        let mut operands = vec![self.parse_and()];
        while self.peek() == Some("||") {
            self.i += 1;
            operands.push(self.parse_and());
        }
        if operands.iter().any(|(v, _)| v.is_none()) {
            return (None, false);
        }
        let completo = operands.iter().all(|(_, c)| *c);
        let parts: Vec<String> = operands
            .into_iter()
            .map(|(v, _)| v.expect("con valor"))
            .collect();
        if parts.len() == 1 {
            return (Some(parts.into_iter().next().expect("uno")), completo);
        }
        (Some(format!("any({})", parts.join(", "))), completo)
    }

    fn parse_and(&mut self) -> (Option<String>, bool) {
        let mut operands = vec![self.parse_unary()];
        while self.peek() == Some("&&") {
            self.i += 1;
            operands.push(self.parse_unary());
        }
        let completo = operands.iter().all(|(_, c)| *c);
        let parts: Vec<String> = operands.into_iter().filter_map(|(v, _)| v).collect();
        if parts.is_empty() {
            return (None, false);
        }
        if parts.len() == 1 {
            return (Some(parts.into_iter().next().expect("uno")), completo);
        }
        (Some(format!("all({})", parts.join(", "))), completo)
    }

    fn parse_unary(&mut self) -> (Option<String>, bool) {
        if self.peek() == Some("!") {
            self.i += 1;
            return match self.parse_unary() {
                (Some(e), true) => (Some(format!("not({e})")), true),
                _ => (None, false),
            };
        }
        if self.peek() == Some("(") {
            self.i += 1;
            let (e, completo) = self.parse_or();
            if self.peek() != Some(")") {
                return (None, false);
            }
            self.i += 1;
            return (e, completo);
        }
        match self.next() {
            Some(t) => match go_build_term(&t) {
                Some(p) => (Some(p), true),
                None => (None, false),
            },
            None => (None, false),
        }
    }
}

/// Una expresión `//go:build` como predicado `cfg`, o `None` cuando
/// no demuestra plataforma.
fn go_build_expr(src: &str) -> Option<String> {
    let toks = go_build_tokens(src);
    let mut p = GoBuildParser { toks: &toks, i: 0 };
    let (out, _completo) = p.parse_or();
    let out = out?;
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
/// se exigen todas (`all(…)`, como su `//go:build` equivalente);
/// una línea que no demuestra plataforma no aporta, pero las
/// demás siguen valiendo.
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
        let lines: Vec<String> = plus_lines
            .iter()
            .filter_map(|l| go_plus_line(l))
            .collect();
        if lines.len() == 1 {
            out.push(lines.into_iter().next().expect("una"));
        } else if !lines.is_empty() {
            out.push(format!("all({})", lines.join(", ")));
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
    let package = package_of(root, src);

    // El único recorrido del árbol, de arriba abajo con un
    // `TreeCursor`: al entrar a cada nodo el pase anota símbolos,
    // imports, ligaduras y candidatos con su marco padre; al
    // salir cierra marcos y ámbitos. Sin subir al padre ni
    // búsqueda entre hermanos por identificador (devolución 1 de
    // T-ONB-02: con tablas grandes eso era cuadrático).
    let mut pase = PaseGo::nuevo(src, package);
    let mut cursor = root.walk();
    let mut rol = cursor.field_name();
    'pase: loop {
        pase.entrar(cursor.node(), rol);
        if cursor.goto_first_child() {
            rol = cursor.field_name();
            continue;
        }
        loop {
            pase.salir(cursor.node());
            if cursor.goto_next_sibling() {
                rol = cursor.field_name();
                break;
            }
            if !cursor.goto_parent() {
                break 'pase;
            }
        }
    }
    let PaseGo {
        mut symbols,
        method_owners,
        named_exports,
        bodies,
        alias,
        imports,
        candidatos,
        ifs,
        ambitos,
        tipos,
        lado_izq,
        marcos,
        ..
    } = pase;

    // Tightest-first (stable), like the other rows.
    symbols.sort_by_key(|s| s.end - s.line);

    // Locales: bound names per function/method, by `(line, name)`.
    let mut locales: Vec<LocaleScope> = Vec::new();
    for s in symbols.iter().filter(|s| s.kind == "function") {
        if let Some(&node) = bodies.get(&(s.line, s.name.clone())) {
            if let Some(ambito) = ambitos.get(&node.id()) {
                locales.push(LocaleScope {
                    line: s.line,
                    name: s.name.clone(),
                    names: ambito.ligados.iter().cloned().collect(),
                });
            }
        }
    }
    locales.sort_by(|a, b| (a.line, &a.name).cmp(&(b.line, &b.name)));

    // Ámbitos de tapado ya cerrados: los nombres de valor de cada
    // función/método/literal son sus ligados más sus parámetros de
    // tipo y sus tipos locales, como en el antiguo
    // `scope_bound_names`.
    let mut scopes: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut tipos_locales: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    for (id, ambito) in &ambitos {
        let mut nombres = ambito.ligados.clone();
        nombres.extend(ambito.tipos_locales.iter().cloned());
        nombres.extend(ambito.params_tipo.iter().cloned());
        scopes.insert(*id, nombres);
        tipos_locales.insert(*id, ambito.tipos_locales.clone());
    }

    // Reference sites (T-ONB-02): every use of a name in walk order,
    // not only calls. Bare identifiers and type names travel lexical
    // (`1.0`); selectors and qualified types travel with their written
    // path at attribute weight (`0.25`, `lexico` false), like calls
    // always did. Functions used as values keep counting (T-RUST-19AM):
    // a bare identifier or selector that is a direct call argument
    // (`http.HandleFunc("/", h)`) is visited here like any other use.
    // Declaration names, literal field keys and shadowed names never
    // become sites (`es_uso_de_nombre`); a predeclared name that passes
    // those checks travels apart in `predeclared_refs` (vuelta 5: the
    // graph decides whether the package defines it); locals still shadow
    // downstream through `locales` as well.
    // T-RUST-19BE (rework): a candidate is a call only when it sits in
    // the `function` role of a `call_expression` parent frame.
    let en_llamada = |padre: &Option<usize>, rol: &Option<&str>| -> bool {
        *rol == Some("function")
            && padre
                .and_then(|i| marcos.get(i))
                .is_some_and(|m| m.tipo == "call_expression")
    };
    let mut ref_sites: Vec<RefSite> = Vec::new();
    let mut predeclared_refs: Vec<RefSite> = Vec::new();
    for candidato in &candidatos {
        match candidato {
            Candidato::Nombre {
                es_tipo,
                linea,
                nombre,
                rol,
                padre,
            } => {
                if es_uso_de_nombre(
                    &pila_hasta(&marcos, *padre),
                    *rol,
                    nombre,
                    *es_tipo,
                    &imports,
                    &scopes,
                    &tipos,
                    &tipos_locales,
                    &lado_izq,
                ) {
                    let sitio = RefSite {
                        is_call: !*es_tipo && en_llamada(padre, rol),
                        line: *linea,
                        name: nombre.clone(),
                        fuerza: 1.0,
                        lexico: true,
                        path: String::new(),
                        origin: String::new(),
                    };
                    if es_predeclarado_go(nombre) {
                        predeclared_refs.push(sitio);
                    } else {
                        ref_sites.push(sitio);
                    }
                }
            }
            Candidato::Selector {
                linea,
                campo,
                camino,
                rol,
                padre,
                operando,
            } => {
                let del_operando = operando
                    .as_ref()
                    .map(|(nombre, i)| (nombre.as_str(), pila_hasta(&marcos, Some(*i))));
                if es_sitio_selector(
                    &pila_hasta(&marcos, *padre),
                    *rol,
                    del_operando.as_ref().map(|(n, c)| (*n, c.as_slice())),
                    &imports,
                    &scopes,
                    &tipos,
                    &tipos_locales,
                    &lado_izq,
                ) {
                    ref_sites.push(RefSite {
                        is_call: en_llamada(padre, rol),
                        line: *linea,
                        name: campo.clone(),
                        fuerza: 0.25,
                        lexico: false,
                        path: camino.clone(),
                        origin: String::new(),
                    });
                }
            }
            Candidato::Calificado {
                linea,
                nombre,
                camino,
            } => {
                ref_sites.push(RefSite {
                    is_call: false,
                    line: *linea,
                    name: nombre.clone(),
                    fuerza: 0.25,
                    lexico: false,
                    path: camino.clone(),
                    origin: String::new(),
                });
            }
        }
    }

    let branches = crate::if_branches(&ifs, "if_statement");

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

    let tipos = crate::go_receptores::tipos_go(root, src, &imports);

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
        export_aliases: BTreeMap::new(),
        strings: Vec::new(),
        is_module: false,
        imports,
        ambient: Vec::new(),
        reexports: Vec::new(),
        ns_imports: BTreeMap::new(),
        impl_methods: Vec::new(),
        impl_headers: Vec::new(),
        method_owners,
        cfg_conds,
        macro_uses: Vec::new(),
        waits: Vec::new(),
        suspense: Vec::new(),
        directive: String::new(),
        decl_fields: tipos.decl_fields,
        pattern_receivers: Vec::new(),
        deferred_receivers: tipos.deferred_receivers,
        fn_returns: tipos.fn_returns,
        type_aliases: Vec::new(),
        const_tables: Vec::new(),
        const_uses: Vec::new(),
        predeclared_refs,
        mutated_consts: Vec::new(),
        const_use_collisions: Vec::new(),
        py_imports: Vec::new(),
        file_imports: Vec::new(),
        types: Default::default(),
    })
}
