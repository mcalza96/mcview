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

use mcview_facts::ReceiverStep;
use std::collections::HashMap;

/// Marca de contenedor en un tipo escrito, y nombre del paso que entra a él.
pub(crate) const ELEMENTO: &str = "[]";
/// `DeclField::variant` de un tipo del que otro toma sus métodos (el campo
/// embebido de Go, la clase base).
pub(crate) const BASE: &str = "<base>";
/// `DeclField::variant` de un tipo cuyos métodos pone otro: una interfaz.
pub(crate) const ABIERTO: &str = "<abierto>";
/// Tope de pasos: el mismo que aplica el grafo.
const TOPE: usize = 8;

pub(crate) type Cadena = Vec<ReceiverStep>;

/// Ámbitos abiertos, del más externo al más interno.
#[derive(Default)]
pub(crate) struct Ambitos {
    pila: Vec<HashMap<String, Option<Cadena>>>,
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
        self.pila.push(HashMap::new());
    }

    pub(crate) fn cerrar(&mut self) {
        self.pila.pop();
    }

    /// Liga en el ámbito más interno. Sin ámbito abierto no liga: un nombre
    /// de nivel de módulo es un símbolo, no una variable local.
    pub(crate) fn ligar(&mut self, nombre: &str, cadena: Option<Cadena>) {
        if nombre.is_empty() || nombre == "_" {
            return;
        }
        if let Some(ambito) = self.pila.last_mut() {
            ambito.insert(nombre.to_owned(), cadena);
        }
    }

    pub(crate) fn de(&self, nombre: &str) -> Ligadura<'_> {
        match self.pila.iter().rev().find_map(|a| a.get(nombre)) {
            None => Ligadura::Libre,
            Some(None) => Ligadura::Desconocida,
            Some(Some(cadena)) => Ligadura::Conocida(cadena),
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
