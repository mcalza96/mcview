//! Tipos de receptor en TypeScript y JavaScript: qué tipo tiene `x` en
//! `x.m()`.
//!
//! Un recorrido, de arriba abajo, con los ámbitos de bloque del lenguaje.
//! Deja los campos y bases de cada clase o interfaz, lo que devuelve cada
//! función y la cadena de tipos de cada receptor que se puede leer. No
//! resuelve nada: eso es de `mcview-graph::receptor`.

use crate::children_of;
use crate::receptor::{self, linea, Tipos, Ambitos, Cadena, Ligadura, ABIERTO, BASE, ELEMENTO, LLAMADA};
use mcview_facts::{DeferredReceiver, ReceiverStep};
use std::collections::BTreeMap;
use tree_sitter::Node;

/// Lo que importa el archivo: nombre local → (nombre en origen, módulo).
pub(crate) type Importados<'a> = BTreeMap<&'a str, (&'a str, &'a str)>;

const HONDO: u8 = 16;

/// Envoltorios del lenguaje que no cambian los miembros del argumento.
const TRANSPARENTES: &[&str] = &[
    "Awaited", "NonNullable", "Omit", "Partial", "Pick", "Promise", "PromiseLike", "Readonly",
    "Required",
];
/// Contenedores del lenguaje cuyo elemento es el primer argumento.
const DE_UNO: &[&str] = &[
    "Array", "AsyncIterable", "Iterable", "IterableIterator", "ReadonlyArray", "ReadonlySet",
    "Set",
];
/// Y los que guardan valores por clave: el elemento es el segundo.
const DE_DOS: &[&str] = &["Map", "ReadonlyMap", "Record", "WeakMap"];
/// Métodos de un contenedor que pasan el elemento al primer parámetro.
const RECORREN: &[&str] = &[
    "every", "filter", "find", "findIndex", "findLast", "flatMap", "forEach", "map", "some",
];

/// Una clase o interfaz abierta.
struct Clase {
    nombre: String,
    /// Campo → tipo. La primera declaración manda.
    campos: BTreeMap<String, String>,
}

/// Una función abierta: los tipos que devuelve cada `return`.
#[derive(Default)]
struct Funcion {
    retornos: Vec<Option<String>>,
    /// Algún `return` devuelve algo que no es `this`.
    otro: bool,
}

struct Pase<'a> {
    src: &'a str,
    importados: &'a Importados<'a>,
    espacios: &'a BTreeMap<String, String>,
    ambitos: Ambitos,
    /// Parámetros de tipo a la vista, con la cota escrita (`T extends Caja`).
    params_tipo: Vec<Vec<(&'a str, Option<String>)>>,
    clases: Vec<Clase>,
    funciones: Vec<Funcion>,
    /// T-RUST-19GY devolución 2: por función abierta, nombre local →
    /// clase construida si TODAS sus asignaciones la construyen con
    /// `new` (`Some`) o mezcla en cualquier otro caso (`None`).
    construcciones: Vec<BTreeMap<String, Option<String>>>,
    /// El objeto del último miembro visitado.
    objeto: Option<usize>,
    out: Tipos,
}

pub(crate) fn tipos_ts<'a>(
    raiz: Node<'a>,
    src: &'a str,
    importados: &'a Importados<'a>,
    espacios: &'a BTreeMap<String, String>,
) -> Tipos {
    let mut p = Pase {
        src,
        importados,
        espacios,
        ambitos: Ambitos::default(),
        params_tipo: Vec::new(),
        clases: Vec::new(),
        funciones: Vec::new(),
        construcciones: Vec::new(),
        objeto: None,
        out: Tipos::default(),
    };
    receptor::recorrer(raiz, &mut p);
    p.out.quitar_mudos();
    p.out
}

/// La línea donde se lee el nombre de un miembro: sus decoradores pueden ir
/// en líneas anteriores.
pub(crate) fn linea_de_miembro(n: Node) -> u32 {
    linea(n.child_by_field_name("name").or_else(|| n.child_by_field_name("property")).unwrap_or(n))
}

fn es_clase(kind: &str) -> bool {
    matches!(kind, "class_declaration" | "abstract_class_declaration" | "class")
}

/// Método o campo con función de una clase con nombre: un símbolo propio.
/// El constructor y los accesores son parte de la clase.
pub(crate) fn es_metodo(n: Node, src: &str) -> bool {
    let con_cuerpo = match n.kind() {
        "method_definition" => {
            n.child_by_field_name("body").is_some()
                && !children_of(n).iter().any(|c| matches!(c.kind(), "get" | "set"))
        }
        "public_field_definition" | "field_definition" => n
            .child_by_field_name("value")
            .is_some_and(|v| matches!(v.kind(), "arrow_function" | "function_expression")),
        _ => return false,
    };
    con_cuerpo
        && nombre_miembro(n, src).is_some_and(|m| m != "constructor")
        && clase_de(n, src).is_some()
}

/// El nombre escrito de un miembro; `None` si es calculado.
pub(crate) fn nombre_miembro<'a>(n: Node, src: &'a str) -> Option<&'a str> {
    let nombre = n
        .child_by_field_name("name")
        .or_else(|| n.child_by_field_name("property"))?;
    matches!(nombre.kind(), "property_identifier" | "private_property_identifier")
        .then(|| &src[nombre.start_byte()..nombre.end_byte()])
}

/// El nombre de la clase declarada que contiene directamente al miembro.
pub(crate) fn clase_de<'a>(n: Node, src: &'a str) -> Option<&'a str> {
    let clase = n.parent()?.parent()?;
    if !es_clase(clase.kind()) || clase.kind() == "class" {
        return None;
    }
    let nombre = clase.child_by_field_name("name")?;
    Some(&src[nombre.start_byte()..nombre.end_byte()])
}

impl<'a> receptor::Visita<'a> for Pase<'a> {
    fn entrar(&mut self, n: Node<'a>, padre: Option<Node<'a>>) {
        match n.kind() {
            "program" | "statement_block" | "switch_case" | "switch_default" => {
                self.ambitos.abrir();
                self.ligar_bloque(n);
            }
            "for_statement" => {
                self.ambitos.abrir();
                if let Some(d) = n.child_by_field_name("initializer") {
                    self.ligar_declaracion(d, false);
                }
            }
            "for_in_statement" => {
                self.ambitos.abrir();
                self.ligar_recorrido(n);
            }
            "catch_clause" => {
                self.ambitos.abrir();
                if let Some(p) = n.child_by_field_name("parameter") {
                    self.ligar_patron(p, None);
                }
            }
            "class_declaration" | "abstract_class_declaration" | "class" => self.abrir_clase(n),
            "interface_declaration" | "type_alias_declaration" => self.anotar_tipo(n),
            "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function"
            | "method_definition" => self.abrir_funcion(n, padre),
            "public_field_definition" | "field_definition" => self.anotar_campo(n),
            "return_statement" => {
                let tipo = n.named_child(0).map(|v| self.retorno_de(v));
                let yo = n.named_child(0).is_some_and(|v| v.kind() == "this");
                if let (Some(tipo), Some(f)) = (tipo.flatten(), self.funciones.last_mut()) {
                    f.otro |= !yo;
                    f.retornos.push(tipo);
                }
            }
            "assignment_expression" => self.anotar_asignacion(n),
            "member_expression" => self.anotar_receptor(n),
            _ => {}
        }
    }

    fn salir(&mut self, n: Node<'a>, _: Option<Node<'a>>) {
        match n.kind() {
            "program" | "statement_block" | "switch_case" | "switch_default" | "for_statement"
            | "for_in_statement" | "catch_clause" => self.ambitos.cerrar(),
            "class_declaration" | "abstract_class_declaration" | "class" => {
                self.ambitos.cerrar();
                self.params_tipo.pop();
                if let Some(c) = self.clases.pop() {
                    for (campo, tipo) in c.campos {
                        self.out.campo(&c.nombre, "", &campo, tipo);
                    }
                }
            }
            "function_declaration"
            | "generator_function_declaration"
            | "function_expression"
            | "generator_function"
            | "arrow_function"
            | "method_definition" => self.cerrar_funcion(n),
            _ => {}
        }
    }
}

impl<'a> Pase<'a> {
    fn texto(&self, n: Node) -> &'a str {
        &self.src[n.start_byte()..n.end_byte()]
    }

    // ------------------------------------------------------------ tipos

    fn params_de_tipo(&self, n: Node<'a>) -> Vec<(&'a str, Option<String>)> {
        n.child_by_field_name("type_parameters")
            .map(children_of)
            .unwrap_or_default()
            .into_iter()
            .filter(|c| c.kind() == "type_parameter")
            .filter_map(|c| {
                let cota = c.child_by_field_name("constraint").and_then(|k| k.named_child(0));
                Some((self.texto(c.child_by_field_name("name")?), cota.and_then(|k| self.tipo(k))))
            })
            .collect()
    }

    /// Un nombre de tipo o de clase tal como lo ve el grafo.
    fn escrito(&self, nombre: &str) -> Option<String> {
        // Un `T` vale lo que promete su cota; sin ella no se sabe.
        if let Some((_, cota)) = self.params_tipo.iter().rev().flatten().find(|p| p.0 == nombre) {
            return cota.clone();
        }
        Some(match self.importados.get(nombre) {
            Some((original, modulo)) => format!("{modulo}::{original}"),
            None => nombre.to_owned(),
        })
    }

    fn calificado(&self, espacio: &str, nombre: &str) -> Option<String> {
        Some(format!("{}::{nombre}", self.espacios.get(espacio)?))
    }

    /// El tipo escrito, o `None` si no nombra uno solo.
    fn tipo(&self, n: Node<'a>) -> Option<String> {
        match n.kind() {
            "type_annotation" | "parenthesized_type" | "readonly_type" => {
                self.tipo(n.named_child(0)?)
            }
            "array_type" => Some(ELEMENTO.to_owned() + &self.tipo(n.named_child(0)?)?),
            "type_identifier" => self.escrito(self.texto(n)),
            "this_type" => self.clases.last().map(|c| c.nombre.clone()),
            "nested_type_identifier" => self.calificado(
                self.texto(n.child_by_field_name("module")?),
                self.texto(n.child_by_field_name("name")?),
            ),
            "generic_type" => {
                let nombre = n.child_by_field_name("name")?;
                self.generico(nombre, n.child_by_field_name("type_arguments"))
            }
            "union_type" => {
                let mut partes = Vec::new();
                self.partes_de_union(n, &mut partes);
                match partes.as_slice() {
                    [una] => self.tipo(*una),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Las partes de una unión que pueden tener métodos del proyecto: ni
    /// `null`, ni un tipo básico (`string`), ni un literal. Con `any` o
    /// `unknown` no se sabe, y siguen contando.
    fn partes_de_union(&self, n: Node<'a>, out: &mut Vec<Node<'a>>) {
        for c in children_of(n).into_iter().filter(|c| c.is_named()) {
            match c.kind() {
                "union_type" => self.partes_de_union(c, out),
                "comment" => {}
                "literal_type" => {}
                "predefined_type" if !matches!(self.texto(c), "any" | "unknown" | "object") => {}
                _ if self.texto(c) == "undefined" => {}
                _ => out.push(c),
            }
        }
    }

    fn generico(&self, nombre: Node<'a>, args: Option<Node<'a>>) -> Option<String> {
        let texto = self.texto(nombre);
        let arg = |i: u32| args.and_then(|a| a.named_child(i as _)).and_then(|t| self.tipo(t));
        if self.importados.contains_key(texto) {
            return self.escrito(texto);
        }
        if TRANSPARENTES.contains(&texto) {
            return arg(0);
        }
        if DE_UNO.contains(&texto) {
            return Some(ELEMENTO.to_owned() + &arg(0)?);
        }
        if DE_DOS.contains(&texto) {
            return Some(ELEMENTO.to_owned() + &arg(1)?);
        }
        match nombre.kind() {
            "nested_type_identifier" => self.tipo(nombre),
            _ => self.escrito(texto),
        }
    }

    // ------------------------------------------------------ expresiones

    fn expresion(&self, n: Node<'a>, hondo: u8) -> Option<Cadena> {
        if hondo == 0 {
            return None;
        }
        match n.kind() {
            "parenthesized_expression" | "await_expression" | "non_null_expression" => {
                self.expresion(n.named_child(0)?, hondo - 1)
            }
            "as_expression" | "satisfies_expression" => {
                Some(receptor::raiz(&self.tipo(n.named_child(1)?)?))
            }
            "type_assertion" => {
                Some(receptor::raiz(&self.tipo(n.named_child(0)?.named_child(0)?)?))
            }
            "assignment_expression" => {
                self.expresion(n.child_by_field_name("right")?, hondo - 1)
            }
            "this" | "super" => match self.ambitos.de(self.texto(n)) {
                Ligadura::Conocida(c) => Some(c.clone()),
                _ => None,
            },
            "identifier" => match self.ambitos.de(self.texto(n)) {
                Ligadura::Conocida(c) => Some(c.clone()),
                Ligadura::Desconocida => None,
                Ligadura::Libre => self.nombre_libre(self.texto(n)),
            },
            "new_expression" => {
                let c = n.child_by_field_name("constructor")?;
                let tipo = match c.kind() {
                    "identifier" if matches!(self.ambitos.de(self.texto(c)), Ligadura::Libre) => {
                        self.generico(c, n.child_by_field_name("type_arguments"))?
                    }
                    "member_expression" => self.calificado(
                        self.espacio(c.child_by_field_name("object")?)?,
                        self.texto(c.child_by_field_name("property")?),
                    )?,
                    _ => return None,
                };
                Some(receptor::raiz(&tipo))
            }
            "member_expression" => {
                let objeto = n.child_by_field_name("object")?;
                let nombre = self.texto(n.child_by_field_name("property")?);
                match self.espacio(objeto) {
                    Some(e) => Some(receptor::libre(nombre, self.espacios.get(e)?)),
                    None => receptor::campo(self.expresion(objeto, hondo - 1)?, nombre),
                }
            }
            "subscript_expression" => {
                receptor::elemento(self.expresion(n.child_by_field_name("object")?, hondo - 1)?)
            }
            "call_expression" => {
                let f = n.child_by_field_name("function")?;
                match f.kind() {
                    "identifier" => {
                        let nombre = self.texto(f);
                        matches!(self.ambitos.de(nombre), Ligadura::Libre)
                            .then(|| self.nombre_libre(nombre))?
                    }
                    "member_expression" => {
                        let objeto = f.child_by_field_name("object")?;
                        let nombre = self.texto(f.child_by_field_name("property")?);
                        match self.espacio(objeto) {
                            Some(e) => Some(receptor::libre(nombre, self.espacios.get(e)?)),
                            None => receptor::retorno(self.expresion(objeto, hondo - 1)?, nombre),
                        }
                    }
                    _ => None,
                }
            }
            "binary_expression" => {
                let op = n.child_by_field_name("operator")?.kind();
                if !matches!(op, "??" | "||") {
                    return None;
                }
                self.expresion(n.child_by_field_name("left")?, hondo - 1)
                    .or_else(|| self.expresion(n.child_by_field_name("right")?, hondo - 1))
            }
            "ternary_expression" => {
                let lado = |campo| {
                    let v = n.child_by_field_name(campo)?;
                    Some((nulo(v), self.expresion(v, hondo - 1)))
                };
                match (lado("consequence")?, lado("alternative")?) {
                    ((true, _), (_, t)) | ((_, t), (true, _)) => t,
                    ((_, a), (_, b)) => a.filter(|a| b.as_ref() == Some(a)),
                }
            }
            _ => None,
        }
    }

    fn nombre_libre(&self, nombre: &str) -> Option<Cadena> {
        if self.espacios.contains_key(nombre) {
            return None;
        }
        Some(match self.importados.get(nombre) {
            Some((original, modulo)) => receptor::libre(original, modulo),
            None => receptor::libre(nombre, ""),
        })
    }

    /// El espacio de nombres importado que nombra un operando.
    fn espacio(&self, n: Node) -> Option<&'a str> {
        let nombre = self.texto(n);
        (n.kind() == "identifier"
            && self.espacios.contains_key(nombre)
            && matches!(self.ambitos.de(nombre), Ligadura::Libre))
        .then_some(nombre)
    }

    // ---------------------------------------------------------- ligadura

    /// Todo lo que declara un bloque se ve en todo el bloque.
    fn ligar_bloque(&mut self, n: Node<'a>) {
        let de_modulo = n.kind() == "program";
        for h in children_of(n) {
            let h = match h.kind() {
                "export_statement" => match h.child_by_field_name("declaration") {
                    Some(d) => d,
                    None => {
                        if let Some(v) = h.child_by_field_name("value") {
                            self.anotar_defecto(v);
                        }
                        continue;
                    }
                },
                _ => h,
            };
            match h.kind() {
                "lexical_declaration" | "variable_declaration" => {
                    self.ligar_declaracion(h, de_modulo)
                }
                "function_declaration" | "generator_function_declaration" | "class_declaration"
                | "abstract_class_declaration"
                    if !de_modulo =>
                {
                    if let Some(nombre) = h.child_by_field_name("name") {
                        self.ambitos.ligar(self.texto(nombre), None);
                    }
                }
                _ => {}
            }
        }
    }

    /// `export default new Caja()`: el módulo entrega un valor con tipo y sin
    /// nombre propio; lo nombra `default`.
    fn anotar_defecto(&mut self, valor: Node<'a>) {
        if valor.kind() == "identifier" {
            return;
        }
        if let Some(tipo) = self.expresion(valor, HONDO).and_then(|c| receptor::escribir(&c)) {
            self.out.retorno(linea(valor), "default", "", tipo);
        }
    }

    fn ligar_declaracion(&mut self, n: Node<'a>, de_modulo: bool) {
        for d in children_of(n) {
            if d.kind() != "variable_declarator" {
                continue;
            }
            let Some(patron) = d.child_by_field_name("name") else {
                continue;
            };
            let valor = d.child_by_field_name("value");
            if de_modulo
                && valor.is_some_and(|v| {
                    matches!(v.kind(), "arrow_function" | "function_expression" | "class")
                })
            {
                // Es una función del módulo, no una variable: la nombra el
                // grafo.
                continue;
            }
            let cadena = match d.child_by_field_name("type") {
                Some(t) => self.tipo(t).map(|t| receptor::raiz(&t)),
                None => valor.and_then(|v| self.expresion(v, HONDO)),
            };
            if de_modulo && patron.kind() == "identifier" {
                if let Some(tipo) = cadena.as_deref().and_then(receptor::escribir) {
                    self.out.retorno(linea(d), self.texto(patron), "", tipo);
                }
            }
            self.ligar_patron(patron, cadena);
        }
    }

    /// `x`, `{ a, b: c }`, `[a]`, `...x` y sus valores por defecto.
    fn ligar_patron(&mut self, n: Node<'a>, cadena: Option<Cadena>) {
        match n.kind() {
            "identifier" | "shorthand_property_identifier_pattern" => {
                self.ambitos.ligar(self.texto(n), cadena)
            }
            "assignment_pattern" | "object_assignment_pattern" => {
                if let Some(izq) = n.child_by_field_name("left") {
                    self.ligar_patron(izq, cadena);
                }
            }
            "object_pattern" => {
                for h in children_of(n).into_iter().filter(|h| h.is_named()) {
                    let (destino, clave) = match h.kind() {
                        "pair_pattern" => {
                            let (Some(v), Some(k)) =
                                (h.child_by_field_name("value"), h.child_by_field_name("key"))
                            else {
                                continue;
                            };
                            (v, Some(k))
                        }
                        "object_assignment_pattern" => (h, h.child_by_field_name("left")),
                        "shorthand_property_identifier_pattern" => (h, Some(h)),
                        _ => (h, None),
                    };
                    let tipo = clave.and_then(|k| {
                        receptor::campo(cadena.clone()?, self.texto(k))
                    });
                    self.ligar_patron(destino, tipo);
                }
            }
            "array_pattern" => {
                for h in children_of(n).into_iter().filter(|h| h.is_named()) {
                    let tipo = cadena.clone().and_then(receptor::elemento);
                    self.ligar_patron(h, tipo);
                }
            }
            "rest_pattern" => {
                if let Some(h) = n.named_child(0) {
                    self.ligar_patron(h, None);
                }
            }
            _ => {}
        }
    }

    fn ligar_recorrido(&mut self, n: Node<'a>) {
        let (Some(izq), Some(der)) =
            (n.child_by_field_name("left"), n.child_by_field_name("right"))
        else {
            return;
        };
        if n.child_by_field_name("kind").is_none() {
            return;
        }
        let de = n.child_by_field_name("operator").is_some_and(|o| o.kind() == "of");
        let elemento = if de {
            self.expresion(der, HONDO).and_then(receptor::elemento)
        } else {
            None
        };
        self.ligar_patron(izq, elemento);
    }

    fn abrir_funcion(&mut self, n: Node<'a>, padre: Option<Node<'a>>) {
        // T-RUST-19GY devolución 2: marco propio de esta función.
        self.construcciones.push(BTreeMap::new());
        self.registrar_parametros_ctor(n);
        if let Some(cuerpo) = n.child_by_field_name("body") {
            self.escanear_construcciones(cuerpo);
        }
        let nombres = self.params_de_tipo(n);
        self.params_tipo.push(nombres);
        self.funciones.push(Funcion::default());
        // El elemento que un contenedor pasa a `xs.map((x) => …)`.
        let elemento = self.elemento_recorrido(n, padre);
        let recibe = self.recibe(n, padre);
        let entregado = |j: usize| {
            let (dueno, metodo, i) = recibe.as_ref()?;
            receptor::entregado(dueno, metodo, i, j)
        };
        self.anotar_entregados(n, padre);
        self.ambitos.abrir();
        // Solo la flecha y el método de una clase conservan el `this`.
        let propio = n.kind() == "arrow_function"
            || n.kind() == "method_definition"
                && padre.is_some_and(|p| p.kind() == "class_body");
        if !propio {
            self.ambitos.ligar("this", None);
            self.ambitos.ligar("super", None);
        }
        if let Some(p) = n.child_by_field_name("parameter") {
            self.ligar_patron(p, elemento.or_else(|| entregado(0)));
            return;
        }
        let Some(lista) = n.child_by_field_name("parameters") else {
            return;
        };
        let constructor = n.kind() == "method_definition"
            && nombre_miembro(n, self.src) == Some("constructor");
        let parametros = children_of(lista).into_iter().filter(|p| p.is_named());
        for (i, p) in parametros.enumerate() {
            if !matches!(p.kind(), "required_parameter" | "optional_parameter") {
                // JavaScript: el patrón va directo en la lista.
                let recorre = elemento.clone().filter(|_| i == 0);
                self.ligar_patron(p, recorre.or_else(|| entregado(i)));
                continue;
            }
            let Some(patron) = p.child_by_field_name("pattern") else {
                continue;
            };
            let anotado = p.child_by_field_name("type");
            if let Some(objeto) = anotado
                .and_then(|t| t.named_child(0))
                .filter(|t| t.kind() == "object_type" && patron.kind() == "object_pattern")
            {
                self.ligar_objeto_escrito(patron, objeto);
                continue;
            }
            let tipo = match anotado {
                Some(t) => self.tipo(t),
                None => None,
            };
            if constructor
                && children_of(p)
                    .iter()
                    .any(|c| matches!(c.kind(), "accessibility_modifier" | "readonly"))
            {
                if let (Some(c), Some(t)) = (self.clases.last_mut(), &tipo) {
                    let nombre = &self.src[patron.start_byte()..patron.end_byte()];
                    c.campos.entry(nombre.to_owned()).or_insert_with(|| t.clone());
                }
            }
            let cadena = match (tipo, anotado) {
                (Some(t), _) => Some(receptor::raiz(&t)),
                (None, None) if i == 0 && elemento.is_some() => elemento.clone(),
                (None, None) => p
                    .child_by_field_name("value")
                    .and_then(|v| self.expresion(v, HONDO))
                    .or_else(|| entregado(i)),
                _ => None,
            };
            self.ligar_patron(patron, cadena);
        }
    }

    /// A qué función se le pasa esta: su dueño, su nombre si es un método y
    /// el lugar del argumento.
    fn recibe(&self, n: Node<'a>, padre: Option<Node<'a>>) -> Option<(Cadena, &'a str, usize)> {
        if !matches!(n.kind(), "arrow_function" | "function_expression") {
            return None;
        }
        let args = padre.filter(|p| p.kind() == "arguments")?;
        let i = receptor::nombrados(args).iter().position(|a| a.id() == n.id())?;
        let f = args.parent()?.child_by_field_name("function")?;
        match f.kind() {
            "identifier" if matches!(self.ambitos.de(self.texto(f)), Ligadura::Libre) => {
                Some((receptor::raiz(&self.escrito(self.texto(f))?), "", i))
            }
            "member_expression" => {
                let objeto = f.child_by_field_name("object")?;
                let nombre = self.texto(f.child_by_field_name("property")?);
                match self.espacio(objeto) {
                    Some(e) => Some((receptor::raiz(&self.calificado(e, nombre)?), "", i)),
                    None => Some((self.expresion(objeto, HONDO)?, nombre, i)),
                }
            }
            _ => None,
        }
    }

    /// Los tipos que `n` entrega a la función que recibe en cada parámetro.
    fn anotar_entregados(&mut self, n: Node<'a>, padre: Option<Node<'a>>) {
        let suyo = match n.kind() {
            "method_definition" => self
                .clases
                .last()
                .filter(|_| padre.is_some_and(|p| p.kind() == "class_body"))
                .map(|c| c.nombre.clone())
                .zip(nombre_miembro(n, self.src)),
            _ => n
                .child_by_field_name("name")
                .or_else(|| {
                    padre
                        .filter(|p| p.kind() == "variable_declarator")?
                        .child_by_field_name("name")
                })
                // Solo la de nivel de módulo se nombra desde fuera.
                .filter(|_| self.ambitos.hondura() <= 1)
                .map(|x| (self.texto(x).to_owned(), "")),
        };
        let (Some((dueno, metodo)), Some(lista)) = (suyo, n.child_by_field_name("parameters"))
        else {
            return;
        };
        for (i, p) in receptor::nombrados(lista).into_iter().enumerate() {
            let firma = p.child_by_field_name("type").and_then(|t| self.firma(t));
            let params = firma.and_then(|f| f.child_by_field_name("parameters"));
            for (j, q) in params.map(receptor::nombrados).unwrap_or_default().into_iter().enumerate()
            {
                if let Some(t) = q.child_by_field_name("type").and_then(|t| self.tipo(t)) {
                    self.out.campo(&dueno, "", &receptor::clave_entregado(metodo, i, j), t);
                }
            }
        }
    }

    /// El tipo de función escrito en `t`, quizá opcional.
    fn firma(&self, t: Node<'a>) -> Option<Node<'a>> {
        match t.kind() {
            "function_type" => Some(t),
            "type_annotation" | "parenthesized_type" | "union_type" => {
                receptor::nombrados(t).into_iter().find_map(|c| self.firma(c))
            }
            _ => None,
        }
    }

    /// `({ repo }: { repo: Repo })`: cada clave con el tipo escrito al lado.
    fn ligar_objeto_escrito(&mut self, patron: Node<'a>, objeto: Node<'a>) {
        self.ligar_patron(patron, None);
        for (clave, tipo) in self.miembros(objeto) {
            for h in children_of(patron) {
                let destino = match h.kind() {
                    "shorthand_property_identifier_pattern" if self.texto(h) == clave => h,
                    "pair_pattern"
                        if h.child_by_field_name("key").map(|k| self.texto(k))
                            == Some(clave.as_str()) =>
                    {
                        match h.child_by_field_name("value") {
                            Some(v) => v,
                            None => continue,
                        }
                    }
                    _ => continue,
                };
                self.ligar_patron(destino, Some(receptor::raiz(&tipo)));
            }
        }
    }

    fn elemento_recorrido(&self, n: Node<'a>, padre: Option<Node<'a>>) -> Option<Cadena> {
        if !matches!(n.kind(), "arrow_function" | "function_expression") {
            return None;
        }
        let llamada = padre.filter(|p| p.kind() == "arguments")?.parent()?;
        let f = llamada.child_by_field_name("function")?;
        if f.kind() != "member_expression"
            || !RECORREN.contains(&self.texto(f.child_by_field_name("property")?))
        {
            return None;
        }
        receptor::elemento(self.expresion(f.child_by_field_name("object")?, HONDO)?)
    }

    // ------------------------------------------------------------ hechos

    fn abrir_clase(&mut self, n: Node<'a>) {
        let nombre = n
            .child_by_field_name("name")
            .filter(|_| n.kind() != "class")
            .map(|c| self.texto(c).to_owned())
            .unwrap_or_default();
        let nombres = self.params_de_tipo(n);
        self.params_tipo.push(nombres);
        let base = children_of(n)
            .into_iter()
            .find(|c| c.kind() == "class_heritage")
            .and_then(|h| self.base_de(h));
        if let Some(b) = &base {
            // Una base que no se lee deja la clase sin cerrar.
            self.out.campo(&nombre, BASE, "", b.clone().unwrap_or_default());
        }
        if n.kind() == "abstract_class_declaration" {
            // Lo abstracto lo pone la clase que hereda.
            self.out.campo(&nombre, ABIERTO, "", String::new());
        }
        self.ambitos.abrir();
        let propio = (!nombre.is_empty()).then(|| receptor::raiz(&nombre));
        self.ambitos.ligar("this", propio);
        self.ambitos
            .ligar("super", base.flatten().map(|b| receptor::raiz(&b)));
        self.clases.push(Clase { nombre, campos: BTreeMap::new() });
    }

    /// `Some(None)`: hereda de algo que no es un nombre.
    fn base_de(&self, herencia: Node<'a>) -> Option<Option<String>> {
        let valor = match children_of(herencia).into_iter().find(|c| c.is_named())? {
            c if c.kind() == "extends_clause" => c.child_by_field_name("value")?,
            c if c.kind() == "implements_clause" => return None,
            c => c,
        };
        Some(match valor.kind() {
            "identifier" => self.escrito(self.texto(valor)),
            "member_expression" => valor
                .child_by_field_name("object")
                .and_then(|o| self.espacio(o))
                .zip(valor.child_by_field_name("property"))
                .and_then(|(e, p)| self.calificado(e, self.texto(p))),
            _ => None,
        })
    }

    /// Miembros de una interfaz o de un tipo objeto: `campo` y, para lo que
    /// se llama, `metodo()` con lo que devuelve.
    fn miembros(&self, cuerpo: Node<'a>) -> Vec<(String, String)> {
        children_of(cuerpo)
            .into_iter()
            .filter_map(|m| {
                let nombre = nombre_miembro(m, self.src)?;
                match m.kind() {
                    "property_signature" => {
                        let t = m.child_by_field_name("type")?.named_child(0)?;
                        if t.kind() == "function_type" {
                            let r = self.tipo(t.child_by_field_name("return_type")?)?;
                            return Some((format!("{nombre}{LLAMADA}"), r));
                        }
                        Some((nombre.to_owned(), self.tipo(t)?))
                    }
                    "method_signature" | "abstract_method_signature" => {
                        let r = self.tipo(m.child_by_field_name("return_type")?)?;
                        Some((format!("{nombre}{LLAMADA}"), r))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    fn anotar_tipo(&mut self, n: Node<'a>) {
        let Some(nombre) = n.child_by_field_name("name").map(|c| self.texto(c)) else {
            return;
        };
        let nombres = self.params_de_tipo(n);
        self.params_tipo.push(nombres);
        if n.kind() == "type_alias_declaration" {
            let valor = n.child_by_field_name("value");
            match valor.and_then(|v| self.tipo(v)) {
                Some(t) if !t.starts_with(ELEMENTO) => self.out.campo(nombre, BASE, "", t),
                _ => self.out.campo(nombre, ABIERTO, "", String::new()),
            }
            if let Some(v) = valor.filter(|v| v.kind() == "object_type") {
                for (campo, tipo) in self.miembros(v) {
                    self.out.campo(nombre, "", &campo, tipo);
                }
            }
        } else {
            self.out.campo(nombre, ABIERTO, "", String::new());
            for c in children_of(n) {
                if c.kind() == "extends_type_clause" {
                    for t in children_of(c).into_iter().filter(|t| t.is_named()) {
                        if let Some(t) = self.tipo(t) {
                            self.out.campo(nombre, BASE, "", t);
                        }
                    }
                }
            }
            if let Some(cuerpo) = n.child_by_field_name("body") {
                for (campo, tipo) in self.miembros(cuerpo) {
                    self.out.campo(nombre, "", &campo, tipo);
                }
            }
        }
        self.params_tipo.pop();
    }

    fn anotar_campo(&mut self, n: Node<'a>) {
        let Some(nombre) = nombre_miembro(n, self.src) else {
            return;
        };
        let tipo = match n.child_by_field_name("type") {
            Some(t) => self.tipo(t),
            None => n
                .child_by_field_name("value")
                .and_then(|v| self.expresion(v, HONDO))
                .and_then(|c| receptor::escribir(&c)),
        };
        if let (Some(t), Some(c)) = (tipo, self.clases.last_mut()) {
            c.campos.insert(nombre.to_owned(), t);
        }
    }

    /// `this.x = …`: el campo de una clase de JavaScript.
    fn anotar_asignacion(&mut self, n: Node<'a>) {
        let (Some(izq), Some(der)) =
            (n.child_by_field_name("left"), n.child_by_field_name("right"))
        else {
            return;
        };
        if izq.kind() != "member_expression"
            || izq.child_by_field_name("object").is_none_or(|o| o.kind() != "this")
            || !matches!(self.ambitos.de("this"), Ligadura::Conocida(_))
        {
            return;
        }
        let tipo = self.expresion(der, HONDO).and_then(|c| receptor::escribir(&c));
        let campo = izq.child_by_field_name("property").map(|p| self.texto(p));
        if let (Some(t), Some(campo), Some(c)) = (tipo, campo, self.clases.last_mut()) {
            c.campos.entry(campo.to_owned()).or_insert(t);
        }
    }

    /// `None`: no aporta (`null`). `Some(None)`: devuelve algo que no se lee.
    fn retorno_de(&self, valor: Node<'a>) -> Option<Option<String>> {
        if nulo(valor) {
            return None;
        }
        Some(self.expresion(valor, HONDO).and_then(|c| receptor::escribir(&c)))
    }

    fn cerrar_funcion(&mut self, n: Node<'a>) {
        self.construcciones.pop();
        let mut f = self.funciones.pop().unwrap_or_default();
        let cuerpo = n.child_by_field_name("body").filter(|b| b.kind() != "statement_block");
        if let Some(r) = cuerpo.and_then(|c| self.retorno_de(c)) {
            f.otro |= cuerpo.is_none_or(|c| c.kind() != "this");
            f.retornos.push(r);
        }
        let escrito = n.child_by_field_name("return_type");
        let mismo = escrito.map_or(!f.otro, |t| receptor::nombra(self.texto(t), "this"));
        let tipo = match escrito {
            Some(t) => self.tipo(t),
            None => self.retorno_de_firmas(n).or_else(|| match f.retornos.split_first() {
                Some((Some(t), resto)) if resto.iter().all(|r| r.as_ref() == Some(t)) => {
                    Some(t.clone())
                }
                _ => None,
            }),
        };
        self.ambitos.cerrar();
        self.params_tipo.pop();
        let Some(tipo) = tipo else { return };
        let accesor = n.kind() == "method_definition"
            && children_of(n).iter().any(|c| c.kind() == "get");
        if accesor {
            if let (Some(nombre), Some(c)) = (nombre_miembro(n, self.src), self.clases.last_mut()) {
                c.campos.insert(nombre.to_owned(), tipo);
            }
            return;
        }
        // El símbolo es la función o la variable o campo que la guarda.
        let simbolo = match n.kind() {
            "arrow_function" | "function_expression" => match n.parent() {
                Some(p)
                    if matches!(
                        p.kind(),
                        "variable_declarator" | "public_field_definition" | "field_definition"
                    ) =>
                {
                    p
                }
                _ => return,
            },
            _ => n,
        };
        let (nombre, owner) = if es_metodo(simbolo, self.src) {
            (nombre_miembro(simbolo, self.src), clase_de(simbolo, self.src))
        } else if simbolo.kind() == "method_definition" {
            return;
        } else {
            (simbolo.child_by_field_name("name").map(|c| self.texto(c)), None)
        };
        let Some(nombre) = nombre else { return };
        let line = match owner {
            Some(_) => linea_de_miembro(simbolo),
            None => linea(simbolo),
        };
        let owner = owner.unwrap_or_default();
        let tipo = receptor::de_si_mismo(tipo, owner, mismo);
        self.out.retorno(line, nombre, owner, tipo);
    }

    /// Las firmas sobrecargadas escritas justo antes de `n`, si todas
    /// devuelven lo mismo.
    fn retorno_de_firmas(&self, n: Node<'a>) -> Option<String> {
        let nombre = self.texto(n.child_by_field_name("name")?);
        let mut nodo = match n.parent() {
            Some(p) if p.kind() == "export_statement" => p,
            _ => n,
        };
        let mut comun: Option<String> = None;
        while let Some(previo) = nodo.prev_named_sibling() {
            nodo = previo;
            let firma = match previo.kind() {
                "comment" => continue,
                "export_statement" => previo.child_by_field_name("declaration"),
                _ => Some(previo),
            };
            let Some(firma) = firma.filter(|f| {
                matches!(f.kind(), "function_signature" | "method_signature")
                    && f.child_by_field_name("name").is_some_and(|c| self.texto(c) == nombre)
            }) else {
                break;
            };
            let tipo = self.tipo(firma.child_by_field_name("return_type")?)?;
            if comun.as_ref().is_some_and(|c| *c != tipo) {
                return None;
            }
            comun = Some(tipo);
        }
        comun
    }

    // ── Construcciones exactas (T-RUST-19GY devolución 2) ─────────────
    //
    // Como en Python: un barrido previo por función clasifica cada
    // ligadura local; solo si TODAS construyen la misma clase escrita
    // con `new` queda exacta. Un parámetro, un retorno ajeno o una
    // mezcla la dejan como «puede llegar».

    fn registrar_ctor(&mut self, nombre: &str, clase: Option<String>) {
        let Some(mapa) = self.construcciones.last_mut() else { return };
        match mapa.get(nombre).cloned() {
            None => {
                mapa.insert(nombre.to_owned(), clase);
            }
            Some(Some(previa)) if clase.as_deref() == Some(previa.as_str()) => {}
            Some(_) => {
                mapa.insert(nombre.to_owned(), None);
            }
        }
    }

    /// Los identificadores de un patrón de ligadura.
    fn nombres_patron(&self, n: Node<'a>) -> Vec<String> {
        let mut out = Vec::new();
        let mut pila = vec![n];
        while let Some(x) = pila.pop() {
            if matches!(x.kind(), "identifier" | "shorthand_property_identifier_pattern") {
                out.push(self.texto(x).to_owned());
            } else {
                pila.extend(children_of(x));
            }
        }
        out
    }

    /// La clase que `n` construye con `new` (`new Base()`,
    /// `new ns.Base()`), por su nombre pelado.
    fn ctor_de(&self, n: Node<'a>) -> Option<String> {
        let mut n = n;
        while n.kind() == "parenthesized_expression" {
            n = n.named_child(0)?;
        }
        if n.kind() == "assignment_expression" {
            return n.child_by_field_name("right").and_then(|r| self.ctor_de(r));
        }
        if n.kind() != "new_expression" {
            return None;
        }
        let ctor = n.child_by_field_name("constructor")?;
        let nombre = match ctor.kind() {
            "identifier" => self.texto(ctor),
            "member_expression" => self.texto(ctor.child_by_field_name("property")?),
            _ => return None,
        };
        Some(nombre.to_owned())
    }

    /// La clase construida de un arreglo recorrido si todos sus
    /// elementos construyen la misma con `new`.
    fn ctor_de_recorrido(&self, n: Node<'a>) -> Option<String> {
        if n.kind() != "array_expression" {
            return None;
        }
        let mut clase: Option<Option<String>> = None;
        for x in children_of(n).into_iter().filter(|c| c.is_named()) {
            let c = self.ctor_de(x);
            match &clase {
                None => clase = Some(c.clone()),
                Some(previa) if previa == &c => {}
                _ => return None,
            }
            if clase.as_ref().is_some_and(|c| c.is_none()) {
                return None;
            }
        }
        clase.flatten()
    }

    /// Barre un cuerpo (sin entrar en funciones ni clases anidadas) y
    /// clasifica cada ligadura local.
    fn escanear_construcciones(&mut self, ambito: Node<'a>) {
        let mut pila = vec![ambito];
        while let Some(n) = pila.pop() {
            match n.kind() {
                "function_declaration" | "generator_function_declaration"
                | "function_expression" | "arrow_function" | "method_definition"
                | "class_declaration" | "abstract_class_declaration" | "class" => {
                    if let Some(nombre) = n.child_by_field_name("name") {
                        let nombre = self.texto(nombre).to_owned();
                        self.registrar_ctor(&nombre, None);
                    }
                    continue;
                }
                "variable_declarator" => {
                    if let Some(patron) = n.child_by_field_name("name") {
                        if matches!(
                            patron.kind(),
                            "identifier" | "shorthand_property_identifier_pattern"
                        ) {
                            let clase =
                                n.child_by_field_name("value").and_then(|v| self.ctor_de(v));
                            let nombre = self.texto(patron).to_owned();
                            self.registrar_ctor(&nombre, clase);
                        } else {
                            for nombre in self.nombres_patron(patron) {
                                self.registrar_ctor(&nombre, None);
                            }
                        }
                    }
                }
                "assignment_expression" => {
                    if let (Some(izq), Some(der)) = (
                        n.child_by_field_name("left"),
                        n.child_by_field_name("right"),
                    ) {
                        if izq.kind() == "identifier" {
                            let clase = self.ctor_de(der);
                            let nombre = self.texto(izq).to_owned();
                            self.registrar_ctor(&nombre, clase);
                        } else if izq.kind() != "member_expression" {
                            for nombre in self.nombres_patron(izq) {
                                self.registrar_ctor(&nombre, None);
                            }
                        }
                    }
                }
                "augmented_assignment_expression" => {
                    if let Some(izq) = n.child_by_field_name("left") {
                        if izq.kind() == "identifier" {
                            let nombre = self.texto(izq).to_owned();
                            self.registrar_ctor(&nombre, None);
                        } else if izq.kind() != "member_expression" {
                            for nombre in self.nombres_patron(izq) {
                                self.registrar_ctor(&nombre, None);
                            }
                        }
                    }
                }
                "for_in_statement" => {
                    if let (Some(izq), Some(der)) = (
                        n.child_by_field_name("left"),
                        n.child_by_field_name("right"),
                    ) {
                        let clase = self.ctor_de_recorrido(der);
                        match izq.kind() {
                            "variable_declaration" | "lexical_declaration" => {
                                for d in children_of(izq) {
                                    if d.kind() == "variable_declarator" {
                                        for nombre in d
                                            .child_by_field_name("name")
                                            .map(|p| self.nombres_patron(p))
                                            .unwrap_or_default()
                                        {
                                            self.registrar_ctor(&nombre, clase.clone());
                                        }
                                    }
                                }
                            }
                            _ => {
                                for nombre in self.nombres_patron(izq) {
                                    self.registrar_ctor(&nombre, clase.clone());
                                }
                            }
                        }
                    }
                }
                "catch_clause" => {
                    if let Some(p) = n.child_by_field_name("parameter") {
                        for nombre in self.nombres_patron(p) {
                            self.registrar_ctor(&nombre, None);
                        }
                    }
                }
                _ => {}
            }
            pila.extend(children_of(n));
        }
    }

    /// Siembra los parámetros de una función como mezcla.
    fn registrar_parametros_ctor(&mut self, n: Node<'a>) {
        if let Some(p) = n.child_by_field_name("parameter") {
            for nombre in self.nombres_patron(p) {
                self.registrar_ctor(&nombre, None);
            }
            return;
        }
        let Some(lista) = n.child_by_field_name("parameters") else { return };
        for p in children_of(lista).into_iter().filter(|p| p.is_named()) {
            let patron = p.child_by_field_name("pattern").unwrap_or(p);
            for nombre in self.nombres_patron(patron) {
                self.registrar_ctor(&nombre, None);
            }
        }
    }

    /// ¿El receptor `nombre` salió solo de `new Clase()` de la clase
    /// que su cadena nombra? (T-RUST-19GY devolución 2.)
    fn construida_exacta(&self, nombre: &str, pasos: &[ReceiverStep]) -> bool {
        let Some(mapa) = self.construcciones.last() else { return false };
        let Some(Some(clase)) = mapa.get(nombre) else { return false };
        let mut pasos = pasos;
        while matches!(pasos.last(), Some(ReceiverStep::Field { field, .. }) if field == ELEMENTO)
        {
            pasos = &pasos[..pasos.len() - 1];
        }
        let pelado = |t: &str| {
            receptor::sin_marcas(t)
                .trim_end_matches("()")
                .rsplit("::")
                .next()
                .unwrap_or(t)
                .to_owned()
        };
        let tipo = match pasos {
            [ReceiverStep::Root { path, .. }] => pelado(path),
            [ReceiverStep::FreeReturn { name, .. }] if !name.is_empty() => pelado(name),
            _ => return false,
        };
        &tipo == clase.as_str()
    }

    fn anotar_receptor(&mut self, n: Node<'a>) {
        let (Some(objeto), Some(propiedad)) =
            (n.child_by_field_name("object"), n.child_by_field_name("property"))
        else {
            return;
        };
        // En `a.b.c()`, `a.b` es un dato: solo cuenta lo que se llama o se
        // pasa. El objeto se visita justo después de su miembro.
        let es_objeto = self.objeto == Some(n.id());
        self.objeto = Some(objeto.id());
        if es_objeto {
            return;
        }
        if self.espacio(objeto).is_some() {
            return;
        }
        // Sin tipo también se anota: en la misma línea puede haber otro.
        let steps = self.expresion(objeto, HONDO).unwrap_or_default();
        // Un global del lenguaje (`console.log`) no lleva a nada propio.
        if let [ReceiverStep::FreeReturn { name, module, .. }] = steps.as_slice() {
            if module.is_empty() && matches!(name.as_str(), "console" | "Math" | "JSON" | "Object")
            {
                return;
            }
        }
        let exact_construction = objeto.kind() == "identifier"
            && self.construida_exacta(self.texto(objeto), &steps);
        self.out.deferred_receivers.push(DeferredReceiver {
            line: linea(propiedad),
            method: self.texto(propiedad).to_owned(),
            // T-RUST-19GY devolución 3: `this.m()` guarda su receptor
            // escrito (`this`), como Python y Rust guardan el suyo;
            // el grafo lo usa para marcar la llamada sobre el propio
            // objeto. El resto sigue sin texto, como siempre.
            receiver: if objeto.kind() == "this" {
                self.texto(objeto).to_owned()
            } else {
                String::new()
            },
            steps,
            exact_construction,
        });
    }
}

fn nulo(n: Node) -> bool {
    matches!(n.kind(), "null" | "undefined")
}
