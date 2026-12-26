//! Qué tipo tiene cada variable, escrito igual para todos los lenguajes.
//!
//! Un extractor sabe leer su sintaxis; lo que hace falta para `x.m()` es lo
//! mismo en todas: dónde se declaró `x` y de qué tipo quedó. Aquí vive ese
//! registro de ámbitos y el vocabulario de tipos escritos. El extractor abre
//! y cierra ámbitos, liga nombres y pide la cadena de una variable; el grafo
//! (`mcview-graph::receptor`) la resuelve donde se ven todos los archivos.
//!
//! Un tipo escrito viaja como `Nombre` (visible desde el archivo que lo
//! escribe) o `modulo::Nombre`, precedido de un [`ELEMENTO`] por cada
//! contenedor que lo envuelve: `[]Caja` es una lista, un mapa o un canal de
//! `Caja`.

use mcview_facts::{DeclField, DeferredReceiver, FnReturn, ReceiverStep};
use std::collections::HashMap;
use tree_sitter::Node;

/// Marca de contenedor en un tipo escrito, y nombre del paso que entra a él.
pub(crate) const ELEMENTO: &str = "[]";
/// `DeclField::variant` de un tipo del que otro toma sus métodos (el campo
/// embebido de Go, la clase base).
pub(crate) const BASE: &str = "<base>";
/// `DeclField::variant` de un tipo cuyos métodos pone otro: una interfaz.
pub(crate) const ABIERTO: &str = "<abierto>";
/// Final de un nombre que se llama: `crear()` es lo que devuelve `crear`, y
/// el campo `m()` de una interfaz, lo que devuelve su método `m`.
pub(crate) const LLAMADA: &str = "()";
/// Tope de pasos: el mismo que aplica el grafo.
const TOPE: usize = 8;

pub(crate) type Cadena = Vec<ReceiverStep>;

/// Lo que un extractor cuenta de los tipos de un archivo.
#[derive(Default)]
pub(crate) struct Tipos {
    pub decl_fields: Vec<DeclField>,
    pub fn_returns: Vec<FnReturn>,
    pub deferred_receivers: Vec<DeferredReceiver>,
}

impl Tipos {
    /// Un campo de `owner`, o con `variant` su base o que es abierto.
    pub(crate) fn campo(&mut self, owner: &str, variant: &str, field: &str, tipo: String) {
        if owner.is_empty() {
            return;
        }
        self.decl_fields.push(DeclField {
            owner: owner.to_owned(),
            variant: variant.to_owned(),
            field: field.to_owned(),
            type_name: nombre_de(&tipo).to_owned(),
            type_path: tipo,
            ..DeclField::default()
        });
    }

    /// Lo que devuelve una función, o lo que vale una variable de módulo.
    pub(crate) fn retorno(&mut self, line: u32, name: &str, owner: &str, tipo: String) {
        self.fn_returns.push(FnReturn {
            line,
            name: name.to_owned(),
            owner: owner.to_owned(),
            type_name: nombre_de(&tipo).to_owned(),
            type_path: tipo,
            ..FnReturn::default()
        });
    }
}

/// Lo que cada lenguaje hace al abrir y al cerrar un nodo.
pub(crate) trait Visita<'a> {
    fn entrar(&mut self, n: Node<'a>);
    fn salir(&mut self, n: Node<'a>);
}

/// Recorre el árbol entero, de arriba abajo y en orden. Una hoja no abre
/// nada ni es un receptor: se pasa de largo, que son la mayoría de los nodos.
pub(crate) fn recorrer<'a>(raiz: Node<'a>, v: &mut impl Visita<'a>) {
    let mut cursor = raiz.walk();
    loop {
        let n = cursor.node();
        if n.child_count() > 0 {
            v.entrar(n);
            cursor.goto_first_child();
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
            v.salir(cursor.node());
        }
    }
}

pub(crate) fn linea(n: Node) -> u32 {
    n.start_position().row as u32 + 1
}

/// Ámbitos abiertos, del más externo al más interno.
#[derive(Default)]
pub(crate) struct Ambitos {
    /// Las ligaduras vivas de cada nombre, la más interna al final. Una sola
    /// tabla: buscar no depende de cuántos ámbitos haya abiertos.
    vivas: HashMap<String, Vec<(usize, Option<Cadena>)>>,
    /// Los nombres que ligó cada ámbito abierto.
    pila: Vec<Vec<String>>,
}

/// Lo que se sabe de un nombre en un punto del archivo.
pub(crate) enum Ligadura<'a> {
    /// Nadie lo liga aquí: es un nombre del módulo.
    Libre,
    /// Es una variable, pero su tipo no se ve.
    Desconocida,
    Conocida(&'a Cadena),
}

impl Ambitos {
    pub(crate) fn abrir(&mut self) {
        self.pila.push(Vec::new());
    }

    pub(crate) fn cerrar(&mut self) {
        for nombre in self.pila.pop().unwrap_or_default() {
            if let Some(ligaduras) = self.vivas.get_mut(&nombre) {
                ligaduras.pop();
            }
        }
    }

    /// Liga en el ámbito más interno. Sin ámbito abierto no liga: un nombre
    /// de nivel de módulo es un símbolo, no una variable local.
    pub(crate) fn ligar(&mut self, nombre: &str, cadena: Option<Cadena>) {
        if nombre.is_empty() || nombre == "_" {
            return;
        }
        let nivel = self.pila.len();
        let Some(ambito) = self.pila.last_mut() else {
            return;
        };
        if !self.vivas.contains_key(nombre) {
            self.vivas.insert(nombre.to_owned(), Vec::new());
        }
        let ligaduras = self.vivas.get_mut(nombre).expect("recién puesto");
        match ligaduras.last_mut() {
            Some((n, ya)) if *n == nivel => *ya = cadena,
            _ => {
                ligaduras.push((nivel, cadena));
                ambito.push(nombre.to_owned());
            }
        }
    }

    pub(crate) fn de(&self, nombre: &str) -> Ligadura<'_> {
        match self.vivas.get(nombre).and_then(|l| l.last()) {
            None => Ligadura::Libre,
            Some((_, None)) => Ligadura::Desconocida,
            Some((_, Some(cadena))) => Ligadura::Conocida(cadena),
        }
    }
}

/// El nombre pelado de un tipo escrito.
pub(crate) fn nombre_de(tipo: &str) -> &str {
    let sin_marca = tipo.trim_start_matches(ELEMENTO);
    sin_marca.rsplit("::").next().unwrap_or(sin_marca)
}

/// La cadena de un tipo ya escrito.
pub(crate) fn raiz(tipo: &str) -> Cadena {
    vec![ReceiverStep::Root {
        name: nombre_de(tipo).to_owned(),
        path: tipo.to_owned(),
    }]
}

/// La cadena de un nombre del módulo: lo que devuelve si es función, su tipo
/// si es variable, él mismo si es un tipo.
pub(crate) fn libre(nombre: &str, modulo: &str) -> Cadena {
    vec![ReceiverStep::FreeReturn {
        name: nombre.to_owned(),
        module: modulo.to_owned(),
        unwrapped: true,
    }]
}

/// La cadena como un solo tipo escrito, si cabe en uno.
pub(crate) fn escribir(cadena: &[ReceiverStep]) -> Option<String> {
    match cadena {
        [ReceiverStep::Root { path, .. }] => Some(path.clone()),
        [ReceiverStep::FreeReturn { name, module, .. }] if module.is_empty() => {
            Some(format!("{name}{LLAMADA}"))
        }
        [ReceiverStep::FreeReturn { name, module, .. }] => {
            Some(format!("{module}::{name}{LLAMADA}"))
        }
        _ => None,
    }
}

fn con(mut cadena: Cadena, paso: ReceiverStep) -> Option<Cadena> {
    cadena.push(paso);
    (cadena.len() <= TOPE).then_some(cadena)
}

pub(crate) fn campo(cadena: Cadena, nombre: &str) -> Option<Cadena> {
    con(
        cadena,
        ReceiverStep::Field {
            field: nombre.to_owned(),
            index: None,
        },
    )
}

pub(crate) fn elemento(cadena: Cadena) -> Option<Cadena> {
    campo(cadena, ELEMENTO)
}

pub(crate) fn retorno(cadena: Cadena, metodo: &str) -> Option<Cadena> {
    con(
        cadena,
        ReceiverStep::MethodReturn {
            method: metodo.to_owned(),
            unwrapped: true,
        },
    )
}
