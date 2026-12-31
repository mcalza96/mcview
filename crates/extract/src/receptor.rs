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
use std::collections::{BTreeMap, HashMap};
use tree_sitter::Node;

/// Marca de contenedor en un tipo escrito, y nombre del paso que entra a él.
pub(crate) const ELEMENTO: &str = "[]";
/// Marca de diccionario en un tipo escrito de Python (T-RUST-19GC):
/// un dict lleva dos, para que recorrerlo no dé sus valores.
pub(crate) const DICCIONARIO: &str = "{}";

/// El tipo sin sus marcas de contenedor del principio.
pub(crate) fn sin_marcas(tipo: &str) -> &str {
    let mut resto = tipo;
    loop {
        if let Some(r) = resto.strip_prefix(ELEMENTO) {
            resto = r;
        } else if let Some(r) = resto.strip_prefix(DICCIONARIO) {
            resto = r;
        } else {
            return resto;
        }
    }
}

/// Cuántas marcas de contenedor trae `tipo` al principio.
pub(crate) fn contar_marcas(tipo: &str) -> usize {
    (tipo.len() - sin_marcas(tipo).len()) / ELEMENTO.len()
}
/// `DeclField::variant` de un tipo del que otro toma sus métodos (el campo
/// embebido de Go, la clase base).
pub(crate) const BASE: &str = "<base>";
/// `DeclField::variant` de un tipo cuyos métodos pone otro: una interfaz.
pub(crate) const ABIERTO: &str = "<abierto>";
/// Ruta de una base que no es un nombre (`class M(make())`): viaja como
/// `<base>` con esta ruta para ocupar su posición; el grafo la marca
/// como desconocida ahí, igual que una base externa.
pub(crate) const DESCONOCIDA: &str = "<desconocida>";
/// `DeclField::variant` de un trait: se conoce entero, pero llamar a uno de
/// sus métodos despacha a quien lo implemente.
pub(crate) const RASGO: &str = "<rasgo>";
/// El tipo de quien recibe la llamada: lo que devuelve un método `-> Self`
/// o `return self`, también cuando se hereda.
pub(crate) const PROPIO: &str = "<propio>";
/// Final de un nombre que se llama: `crear()` es lo que devuelve `crear`, y
/// el campo `m()` de una interfaz, lo que devuelve su método `m`.
pub(crate) const LLAMADA: &str = "()";

/// Argumentos que no se saben: el alias al que llegue la ruta no se
/// sustituye por su definicion.
pub(crate) const SIN_SEGUIR: &str = "<?>";
/// Tope de pasos: el mismo que aplica el grafo.
const TOPE: usize = 8;

pub(crate) type Cadena = Vec<ReceiverStep>;

/// `tipo` con [`PROPIO`] donde nombra a `dueno`, si el retorno se escribió
/// como «este mismo tipo».
pub(crate) fn de_si_mismo(tipo: String, dueno: &str, mismo: bool) -> String {
    let marcas = tipo.len() - sin_marcas(&tipo).len();
    if mismo && &tipo[marcas..] == dueno {
        format!("{}{PROPIO}", &tipo[..marcas])
    } else {
        tipo
    }
}

/// ¿Está `palabra` en `texto`, entera?
pub(crate) fn nombra(texto: &str, palabra: &str) -> bool {
    texto.split(|c: char| !c.is_alphanumeric() && c != '_').any(|p| p == palabra)
}

/// Lo que un extractor cuenta de los tipos de un archivo.
#[derive(Default)]
pub(crate) struct Tipos {
    pub decl_fields: Vec<DeclField>,
    pub fn_returns: Vec<FnReturn>,
    /// T-RUST-19HC vuelta 3: copia de las filas concretas de
    /// `fn_returns` (solo Python), en lista aparte; ver
    /// `TypeFacts::fn_returns_concretos`.
    pub fn_returns_concretos: Vec<FnReturn>,
    pub deferred_receivers: Vec<DeferredReceiver>,
}

impl Tipos {
    /// Quita los sitios sin tipo que no cambian nada. Uno sin tipo solo dice
    /// algo si no se distingue de otro de su línea que sí lo tiene.
    pub(crate) fn quitar_mudos(&mut self) {
        let mut conocidos: HashMap<u32, Vec<String>> = HashMap::new();
        for d in self.deferred_receivers.iter().filter(|d| !d.steps.is_empty()) {
            conocidos.entry(d.line).or_default().push(d.method.clone());
        }
        self.deferred_receivers.retain(|d| {
            !d.steps.is_empty()
                || d.receiver.is_empty()
                    && conocidos.get(&d.line).is_some_and(|ms| ms.contains(&d.method))
        });
    }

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

/// Lo que cada lenguaje hace al abrir y al cerrar un nodo. El padre viene
/// dado: `Node::parent` baja cada vez desde la raíz.
pub(crate) trait Visita<'a> {
    fn entrar(&mut self, n: Node<'a>, padre: Option<Node<'a>>);
    fn salir(&mut self, n: Node<'a>, padre: Option<Node<'a>>);
}

/// Recorre el árbol entero, de arriba abajo y en orden. Una hoja no abre
/// nada ni es un receptor: se pasa de largo, que son la mayoría de los nodos.
pub(crate) fn recorrer<'a>(raiz: Node<'a>, v: &mut impl Visita<'a>) {
    let mut cursor = raiz.walk();
    let mut abiertos: Vec<Node<'a>> = Vec::new();
    loop {
        let n = cursor.node();
        if n.child_count() > 0 {
            v.entrar(n, abiertos.last().copied());
            abiertos.push(n);
            cursor.goto_first_child();
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
            if let Some(n) = abiertos.pop() {
                v.salir(n, abiertos.last().copied());
            }
        }
    }
}

/// Los hijos con nombre de un nodo, sin los comentarios.
pub(crate) fn nombrados(n: Node) -> Vec<Node> {
    crate::children_of(n)
        .into_iter()
        .filter(|c| c.is_named() && !matches!(c.kind(), "comment" | "line_comment" | "block_comment"))
        .collect()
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
    /// Cuántos ámbitos hay abiertos.
    pub(crate) fn hondura(&self) -> usize {
        self.pila.len()
    }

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

    /// Cierra una rama que pudo no ejecutarse: lo que asignó sigue vivo
    /// afuera, y si choca con lo que había el tipo ya no se sabe. No sale lo
    /// que la rama solo afirmaba (`estrechos`), y `nada` no choca con nadie.
    pub(crate) fn cerrar_rama(
        &mut self,
        estrechos: &[(String, Option<Cadena>)],
        nada: &[ReceiverStep],
    ) {
        for nombre in self.pila.pop().unwrap_or_default() {
            let Some((_, dentro)) = self.vivas.get_mut(&nombre).and_then(Vec::pop) else {
                continue;
            };
            if estrechos.iter().any(|(n, c)| *n == nombre && *c == dentro) {
                continue;
            }
            let es_nada = |c: &Option<Cadena>| c.as_deref() == Some(nada);
            let junto = match self.vivas.get(&nombre).and_then(|l| l.last()) {
                Some((_, fuera)) if *fuera == dentro || es_nada(&dentro) => fuera.clone(),
                Some((_, fuera)) if !es_nada(fuera) => None,
                _ => dentro,
            };
            self.ligar(&nombre, junto);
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
    let sin_marca = sin_marcas(tipo);
    // T-RUST-19FZ: un tipo de Rust puede viajar con sus argumentos
    // (`modulo::Tipo<otro::Argumento>`, ver `rust_receptores::tipo`);
    // el nombre pelado es el de la cabeza.
    let cabeza = match sin_marca.find('<') {
        Some(0) | None => sin_marca,
        Some(i) => &sin_marca[..i],
    };
    cabeza.rsplit("::").next().unwrap_or(cabeza)
}

/// La cadena de un tipo ya escrito.
pub(crate) fn raiz(tipo: &str) -> Cadena {
    vec![ReceiverStep::Root {
        name: nombre_de(tipo).to_owned(),
        path: tipo.to_owned(),
    }]
}

/// La cadena de `super()` en un método de la clase `tipo`.
pub(crate) fn tras_super(tipo: &str) -> Cadena {
    vec![ReceiverStep::Super {
        owner: nombre_de(tipo).to_owned(),
        owner_path: tipo.to_owned(),
    }]
}

/// La cadena de `self` en un método de `tipo`.
pub(crate) fn yo(tipo: &str) -> Cadena {
    vec![ReceiverStep::Root { name: "self".to_owned(), path: tipo.to_owned() }]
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

/// El campo que una variable de patrón toma en la posición `i`.
pub(crate) fn campo_de_patron(cadena: Cadena, nombre: &str, i: usize) -> Option<Cadena> {
    let index = Some(i as u32);
    con(cadena, ReceiverStep::Field { field: nombre.to_owned(), index })
}

/// El campo que guarda qué tipo entrega `metodo` (vacío si el dueño es la
/// función misma) a la función de su parámetro `i` (su lugar o su nombre), en
/// la posición `j`.
pub(crate) fn clave_entregado(metodo: &str, i: impl std::fmt::Display, j: usize) -> String {
    format!("{metodo}<{i}.{j}>")
}

/// La cadena de `x` en `dueno.metodo(|x| …)`.
pub(crate) fn entregado(
    dueno: &Cadena,
    metodo: &str,
    i: impl std::fmt::Display,
    j: usize,
) -> Option<Cadena> {
    campo(dueno.clone(), &clave_entregado(metodo, i, j))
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

/// T-RUST-19HC: llamar lo que sale de `cadena` (`elige(k)(…)`): el
/// grafo construye una de las clases que la cadena devuelve.
pub(crate) fn construccion(cadena: Cadena) -> Option<Cadena> {
    con(cadena, ReceiverStep::Construct)
}

// ── Construcciones exactas (T-RUST-19GY devolución 2), compartido ─────
//
// Un barrido previo por función clasifica cada ligadura local: solo si
// TODAS construyen la misma clase escrita la variable queda como
// construcción exacta de esa clase; un parámetro, un campo, un retorno
// ajeno o una mezcla la dejan como «puede llegar», sin afirmar nada.

/// Suma una ligadura de `nombre` al ámbito más interno: `Some(clase)` si
/// construye esa clase; cualquier otra cosa, o una clase distinta, la
/// vuelve mezcla.
pub(crate) fn registrar_ctor(
    construcciones: &mut Vec<BTreeMap<String, Option<String>>>,
    nombre: &str,
    clase: Option<String>,
) {
    let Some(mapa) = construcciones.last_mut() else { return };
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

/// Los identificadores de un patrón de ligadura: los nodos cuyo tipo está
/// en `kinds` (cada lenguaje nombra los suyos).
pub(crate) fn nombres_patron(src: &str, n: Node, kinds: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut pila = vec![n];
    while let Some(x) = pila.pop() {
        if kinds.contains(&x.kind()) {
            out.push(src[x.start_byte()..x.end_byte()].to_owned());
        } else {
            pila.extend(crate::children_of(x));
        }
    }
    out
}

/// La clase construida si todos los elementos construyen la misma
/// (`ctor_de` de cada uno); `None` si alguno no construye o difieren.
pub(crate) fn ctor_comun<'a>(
    elementos: impl IntoIterator<Item = Node<'a>>,
    ctor_de: impl Fn(Node<'a>) -> Option<String>,
) -> Option<String> {
    let mut clase: Option<Option<String>> = None;
    for x in elementos {
        let c = ctor_de(x);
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

/// ¿El receptor `nombre` salió solo de construcciones de la clase que su
/// cadena nombra? `permite_retorno` admite la cadena
/// `[libre, retorno]`: en Python `crear().m()` y en TypeScript no.
pub(crate) fn construida_exacta(
    mapa: Option<&BTreeMap<String, Option<String>>>,
    nombre: &str,
    pasos: &[ReceiverStep],
    permite_retorno: bool,
) -> bool {
    let Some(Some(clase)) = mapa.and_then(|m| m.get(nombre)) else { return false };
    // Un recorrido (`for x in [Base(), …]`) deja el elemento como marca
    // final de la cadena; se desenvuelve antes de comparar.
    let mut pasos = pasos;
    while matches!(pasos.last(), Some(ReceiverStep::Field { field, .. }) if field == ELEMENTO) {
        pasos = &pasos[..pasos.len() - 1];
    }
    let pelado = |t: &str| {
        sin_marcas(t).trim_end_matches("()").rsplit("::").next().unwrap_or(t).to_owned()
    };
    let tipo = match pasos {
        [ReceiverStep::Root { path, .. }] => pelado(path),
        [ReceiverStep::FreeReturn { name, .. }] if !name.is_empty() => pelado(name),
        [ReceiverStep::FreeReturn { .. }, ReceiverStep::MethodReturn { method, .. }]
            if permite_retorno =>
        {
            pelado(method)
        }
        _ => return false,
    };
    &tipo == clase.as_str()
}
