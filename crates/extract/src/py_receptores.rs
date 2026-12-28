//! Python: de qué tipo es cada `x` en `x.m`, con las anotaciones, los
//! constructores, los imports y lo que asigna cada método a `self`.
//!
//! Un nombre importado viaja como `modulo::Nombre`, con el módulo tal como se
//! escribió (`pk.dom` o `.dom`); los demás, pelados. Una lista es un
//! contenedor y un diccionario dos, para que recorrerlo no dé sus valores.

use crate::children_of;
use crate::receptor::{self, linea, nombrados, Ambitos, Cadena, Ligadura, Tipos, BASE, ELEMENTO};
use mcview_facts::{DeferredReceiver, MethodOwner, TypeFacts};
use std::collections::{BTreeMap, HashMap};
use tree_sitter::Node;

const HONDO: u8 = 16;
const TEXTO_CORTO: usize = 48;
/// Módulo de los nombres que trae el lenguaje.
const PROPIOS: &str = "builtins";
/// El paso `x[…]`: cuánto abre depende de si es lista o diccionario.
const INDICE: &str = "[]";
/// `x = None`: todavía no dice de qué tipo es.
const NADA: &str = "None";

const LISTAS: &[&str] = &[
    "list", "List", "set", "Set", "frozenset", "FrozenSet", "deque", "Deque", "Sequence",
    "MutableSequence", "Iterable", "Iterator", "Collection", "AbstractSet", "MutableSet",
    "AsyncIterable", "AsyncIterator", "Generator", "AsyncGenerator",
];
const DICCIONARIOS: &[&str] = &[
    "dict", "Dict", "Mapping", "MutableMapping", "defaultdict", "DefaultDict", "OrderedDict",
];
/// Dicen algo de lo de dentro, no otro tipo.
const ENVOLTORIOS: &[&str] = &[
    "Optional", "Annotated", "Final", "ClassVar", "Required", "NotRequired", "ReadOnly", "type",
    "Type", "Awaitable", "ContextManager", "AbstractContextManager", "AsyncContextManager",
];
/// Bases que no traen métodos con nombre propio, reconocidas por el
/// módulo de su importación (la ruta ya traducida), no por el nombre
/// suelto: un `Generic` pelado o de otro módulo es una base más.
fn base_sin_metodos(ruta: &str) -> bool {
    matches!(ruta, "builtins::object" | "abc::ABC" | "typing::Generic" | "typing::Protocol")
}
/// Funciones del lenguaje que devuelven lo mismo que reciben.
const MISMA_LISTA: &[&str] = &["list", "sorted", "reversed", "set", "tuple", "iter", "frozenset"];
const UN_ELEMENTO: &[&str] = &["next", "min", "max"];
const TIPOS_PROPIOS: &[&str] = &[
    "str", "int", "float", "bool", "bytes", "bytearray", "complex", "dict", "list", "set",
    "tuple", "frozenset", "object", "range", "memoryview", "slice",
];

pub(crate) fn tipos_python(raiz: Node, src: &str) -> TypeFacts {
    let mut p = Pase { src, ..Pase::default() };
    p.leer_imports(raiz);
    receptor::recorrer(raiz, &mut p);
    for (nombre, (line, valor)) in std::mem::take(&mut p.variables) {
        if let Some(tipo) = valor {
            p.out.retorno(line, &nombre, "", tipo);
        }
    }
    for ((dueno, campo), valor) in std::mem::take(&mut p.campos) {
        if let Some(tipo) = valor {
            p.out.campo(&dueno, "", &campo, tipo);
        }
    }
    p.out.quitar_mudos();
    TypeFacts {
        decl_fields: p.out.decl_fields,
        fn_returns: p.out.fn_returns,
        deferred_receivers: p.out.deferred_receivers,
        method_owners: p.metodos,
    }
}

#[derive(Default)]
struct Importado {
    modulo: String,
    /// Vacío: el nombre es el módulo mismo.
    nombre: String,
}

/// Un cuerpo abierto: manda el más interno.
enum Cuerpo {
    /// El nombre de la clase, si es de nivel de módulo.
    Clase(Option<String>),
    Funcion(Funcion),
}

#[derive(Default)]
struct Funcion {
    /// Tiene su tipo de retorno escrito, o es un generador.
    escrita: bool,
    retorno: Visto,
    /// Algún `return` devuelve algo que no es `self`.
    otro: bool,
}

/// Lo que se ha visto de un valor: nada, un tipo, o dos que no coinciden.
#[derive(Default)]
enum Visto {
    #[default]
    Nada,
    Tipo(String),
    Varios,
}

impl Visto {
    fn sumar(&mut self, tipo: Option<String>) {
        *self = match (std::mem::take(self), tipo) {
            (Visto::Nada, Some(t)) => Visto::Tipo(t),
            (Visto::Tipo(a), Some(b)) if a == b => Visto::Tipo(a),
            _ => Visto::Varios,
        };
    }
}

type Ligaduras = Vec<(String, Option<Cadena>)>;

#[derive(Default)]
struct Pase<'a> {
    src: &'a str,
    importados: HashMap<&'a str, Importado>,
    ambitos: Ambitos,
    cuerpos: Vec<Cuerpo>,
    /// Lo que hay que ligar al entrar a un bloque.
    al_entrar: HashMap<usize, Ligaduras>,
    /// Lo que un `isinstance` afirma dentro de cada rama abierta.
    estrechos: Vec<Ligaduras>,
    /// Variables de módulo: `None` si se les asignan tipos distintos.
    variables: BTreeMap<String, (u32, Option<String>)>,
    campos: BTreeMap<(String, String), Option<String>>,
    /// El primer argumento de `super()` en cada clase abierta.
    bases: HashMap<String, Option<String>>,
    metodos: Vec<MethodOwner>,
    out: Tipos,
}

fn es_comprension(kind: &str) -> bool {
    matches!(
        kind,
        "list_comprehension" | "set_comprehension" | "dictionary_comprehension"
            | "generator_expression"
    )
}

/// ¿Es el cuerpo de una rama: puede no ejecutarse?
fn es_rama(n: Node, padre: Option<Node>) -> bool {
    n.kind() == "block"
        && padre.is_some_and(|p| {
            !matches!(p.kind(), "function_definition" | "class_definition" | "with_statement")
        })
}

impl<'a> receptor::Visita<'a> for Pase<'a> {
    fn entrar(&mut self, n: Node<'a>, padre: Option<Node<'a>>) {
        match n.kind() {
            "function_definition" => self.entrar_funcion(n),
            "class_definition" => self.entrar_clase(n),
            "lambda" => {
                self.ambitos.abrir();
                let recibe = self.recibe(n, padre);
                let params = n.child_by_field_name("parameters").map(nombrados);
                for (j, p) in params.unwrap_or_default().into_iter().enumerate() {
                    self.parametro(p);
                    if let (Some((dueno, metodo, i)), "identifier") = (&recibe, p.kind()) {
                        let tipo = receptor::entregado(dueno, metodo, i, j);
                        self.ambitos.ligar(self.texto(p), tipo);
                    }
                }
            }
            "for_statement" => {
                if let (Some(de), Some(a), Some(cuerpo)) = (
                    n.child_by_field_name("right"),
                    n.child_by_field_name("left"),
                    n.child_by_field_name("body"),
                ) {
                    let mut out = Vec::new();
                    self.recorrido(a, de, &mut out);
                    self.al_entrar.insert(cuerpo.id(), out);
                }
            }
            "if_statement" | "elif_clause" => {
                if let (Some(si), Some(cuerpo)) =
                    (n.child_by_field_name("condition"), n.child_by_field_name("consequence"))
                {
                    let mut out = Vec::new();
                    self.estrechar(si, &mut out);
                    self.al_entrar.insert(cuerpo.id(), out);
                }
            }
            "except_clause" => self.preparar_except(n),
            "attribute" => self.anotar_receptor(n, padre),
            "import_statement" | "import_from_statement" if self.ambitos.hondura() > 0 => {
                for (local, i) in self.leer_import(n) {
                    self.ambitos.ligar(local, Some(receptor::libre(&i.nombre, &i.modulo)));
                }
            }
            k if es_comprension(k) => {
                self.ambitos.abrir();
                for c in nombrados(n).into_iter().filter(|c| c.kind() == "for_in_clause") {
                    if let (Some(a), Some(de)) =
                        (c.child_by_field_name("left"), c.child_by_field_name("right"))
                    {
                        let mut out = Vec::new();
                        self.recorrido(a, de, &mut out);
                        self.ligar_todas(out);
                    }
                }
            }
            "block" => {
                let rama = es_rama(n, padre);
                if rama {
                    self.ambitos.abrir();
                }
                let ligaduras = self.al_entrar.remove(&n.id()).unwrap_or_default();
                if rama {
                    let estrecho = padre.is_some_and(|p| {
                        matches!(p.kind(), "if_statement" | "elif_clause")
                    });
                    self.estrechos.push(if estrecho { ligaduras.clone() } else { Vec::new() });
                }
                self.ligar_todas(ligaduras);
            }
            _ => {}
        }
    }

    fn salir(&mut self, n: Node<'a>, padre: Option<Node<'a>>) {
        match n.kind() {
            "function_definition" => self.salir_funcion(n),
            "class_definition" => {
                let cuerpo = self.cuerpos.pop();
                // T-RUST-19GA tercera vuelta: una clase de nivel de
                // módulo liga su nombre en el módulo al terminar, y
                // sombrea un import de ese mismo nombre: lo que se
                // escriba después en este archivo nombra a la clase
                // de aquí (archivo + ruta), no a la importada.
                if matches!(cuerpo, Some(Cuerpo::Clase(Some(_)))) && self.cuerpos.is_empty() {
                    if let Some(nombre) =
                        n.child_by_field_name("name").map(|x| self.texto(x))
                    {
                        self.importados.remove(nombre);
                    }
                }
            }
            "lambda" => self.ambitos.cerrar(),
            "assignment" => self.asignar(n),
            "named_expression" => {
                if let (Some(a), Some(v)) =
                    (n.child_by_field_name("name"), n.child_by_field_name("value"))
                {
                    let valor = self.expresion(v, HONDO);
                    self.ambitos.ligar(self.texto(a), valor);
                }
            }
            "as_pattern" if padre.is_some_and(|p| p.kind() == "with_item") => self.ligar_with(n),
            "assert_statement" => {
                let mut out = Vec::new();
                if let Some(si) = nombrados(n).first() {
                    self.estrechar(*si, &mut out);
                }
                self.ligar_todas(out);
            }
            "yield" => {
                if let Some(f) = self.funcion_abierta() {
                    f.escrita = true;
                }
            }
            "return_statement" => {
                let Some(v) = nombrados(n).into_iter().next().filter(|v| v.kind() != "none") else {
                    return;
                };
                let tipo = self.expresion(v, HONDO).and_then(|c| receptor::escribir(&c));
                let yo = self.texto(v) == "self";
                if let Some(f) = self.funcion_abierta() {
                    f.retorno.sumar(tipo);
                    f.otro |= !yo;
                }
            }
            k if es_comprension(k) => self.ambitos.cerrar(),
            "block" if es_rama(n, padre) => {
                let estrechos = self.estrechos.pop().unwrap_or_default();
                self.ambitos.cerrar_rama(&estrechos, &receptor::raiz(NADA));
            }
            _ => {}
        }
    }
}

impl<'a> Pase<'a> {
    fn texto(&self, n: Node) -> &'a str {
        &self.src[n.start_byte()..n.end_byte()]
    }

    fn leer_imports(&mut self, raiz: Node<'a>) {
        let mut pila = vec![raiz];
        while let Some(n) = pila.pop() {
            if matches!(n.kind(), "import_statement" | "import_from_statement") {
                for (local, i) in self.leer_import(n) {
                    self.importados.entry(local).or_insert(i);
                }
            } else if n.kind().ends_with("_statement")
                || n.kind().ends_with("_clause")
                || matches!(n.kind(), "module" | "block")
            {
                pila.extend(children_of(n).into_iter().rev());
            }
        }
    }

    fn leer_import(&self, n: Node<'a>) -> Vec<(&'a str, Importado)> {
        let de = n.child_by_field_name("module_name").map(|m| self.texto(m));
        let mut cursor = n.walk();
        let mut out = Vec::new();
        for c in n.children_by_field_name("name", &mut cursor) {
            let alias = c.child_by_field_name("alias").map(|a| self.texto(a));
            let nombre = self.texto(c.child_by_field_name("name").unwrap_or(c));
            out.push(match (de, alias) {
                (Some(modulo), _) => (
                    alias.unwrap_or(nombre),
                    Importado { modulo: modulo.to_owned(), nombre: nombre.to_owned() },
                ),
                (None, Some(alias)) => {
                    (alias, Importado { modulo: nombre.to_owned(), nombre: String::new() })
                }
                (None, None) => {
                    let cabeza = nombre.split('.').next().unwrap_or(nombre);
                    (cabeza, Importado { modulo: cabeza.to_owned(), nombre: String::new() })
                }
            });
        }
        out
    }

    fn propia(&self) -> Option<&str> {
        self.cuerpos.iter().rev().find_map(|c| match c {
            Cuerpo::Clase(nombre) => Some(nombre.as_deref()),
            Cuerpo::Funcion(_) => None,
        })?
    }

    fn funcion_abierta(&mut self) -> Option<&mut Funcion> {
        match self.cuerpos.last_mut() {
            Some(Cuerpo::Funcion(f)) => Some(f),
            _ => None,
        }
    }

    /// Un nombre del módulo, con el módulo del que viene si es importado.
    fn global(&self, nombre: &str) -> Cadena {
        match self.importados.get(nombre) {
            Some(i) => receptor::libre(&i.nombre, &i.modulo),
            None if TIPOS_PROPIOS.contains(&nombre) || nombre == "open" => {
                receptor::libre(nombre, PROPIOS)
            }
            None => receptor::libre(nombre, ""),
        }
    }

    // ── Tipos escritos ──────────────────────────────────────────────────

    fn anotacion(&self, n: Node) -> Option<String> {
        let mut lector = Lector { resto: self.texto(n) };
        let tipo = self.union(&mut lector)?;
        lector.pieza().is_none().then_some(tipo)
    }

    /// `A | None` es `A`; dos tipos distintos no son uno.
    fn union(&self, l: &mut Lector<'a>) -> Option<String> {
        let mut visto = Visto::Nada;
        loop {
            match self.atomo(l) {
                Some(t) if t == NADA => {}
                t => visto.sumar(t),
            }
            if !l.toma('|') {
                break;
            }
        }
        match visto {
            Visto::Tipo(t) => Some(t),
            Visto::Nada => Some(NADA.to_owned()),
            Visto::Varios => None,
        }
    }

    fn atomo(&self, l: &mut Lector<'a>) -> Option<String> {
        let nombre = match l.pieza()? {
            Pieza::Nombre(n) => n,
            Pieza::Signo('[') => {
                // Los parámetros de un `Callable`.
                l.saltar();
                return None;
            }
            Pieza::Signo(_) => return None,
        };
        let mut args = Vec::new();
        if l.toma('[') {
            while !l.toma(']') {
                args.push(self.union(l));
                if !l.toma(',') && !l.ve(']') {
                    l.saltar();
                    return None;
                }
            }
        }
        let corto = nombre.rsplit('.').next().unwrap_or(nombre);
        let en = |i: usize, marcas: &str| {
            let t = args.get(i)?.as_ref().filter(|t| *t != NADA && !t.starts_with(ELEMENTO))?;
            Some(format!("{marcas}{t}"))
        };
        if nombre == NADA {
            return Some(NADA.to_owned());
        }
        if !args.is_empty() {
            if ENVOLTORIOS.contains(&corto) {
                return args.into_iter().next()?;
            }
            if LISTAS.contains(&corto) {
                return en(0, ELEMENTO);
            }
            if DICCIONARIOS.contains(&corto) {
                return en(1, &ELEMENTO.repeat(2));
            }
            match corto {
                "Union" => {
                    let mut visto = Visto::Nada;
                    for t in args.into_iter().filter(|t| t.as_deref() != Some(NADA)) {
                        visto.sumar(t);
                    }
                    return match visto {
                        Visto::Tipo(t) => Some(t),
                        _ => None,
                    };
                }
                "Coroutine" => return args.into_iter().nth(2)?,
                // `tuple[T, ...]`; con piezas distintas no hay un tipo.
                "tuple" | "Tuple" => {
                    return (args.len() == 2 && args[1].as_deref() == Some("..."))
                        .then(|| en(0, ELEMENTO))?
                }
                "Literal" | "Callable" => return None,
                _ => {}
            }
        }
        if nombre == "..." {
            return Some(nombre.to_owned());
        }
        if corto == "Self" {
            return self.propia().map(str::to_owned);
        }
        self.ruta(nombre)
    }

    /// Un tipo nombrado, con su módulo.
    fn ruta(&self, nombre: &str) -> Option<String> {
        let (cabeza, resto) = nombre.split_once('.').unwrap_or((nombre, ""));
        match self.importados.get(cabeza) {
            None if resto.is_empty() && TIPOS_PROPIOS.contains(&nombre) => {
                Some(format!("{PROPIOS}::{nombre}"))
            }
            None => resto.is_empty().then(|| nombre.to_owned()),
            Some(i) if resto.is_empty() => {
                (!i.nombre.is_empty()).then(|| format!("{}::{}", i.modulo, i.nombre))
            }
            Some(i) => {
                let mut modulo = i.modulo.clone();
                if !i.nombre.is_empty() {
                    if !modulo.ends_with('.') {
                        modulo.push('.');
                    }
                    modulo.push_str(&i.nombre);
                }
                let tipo = match resto.rsplit_once('.') {
                    Some((medio, tipo)) => {
                        modulo.push('.');
                        modulo.push_str(medio);
                        tipo
                    }
                    None => resto,
                };
                Some(format!("{modulo}::{tipo}"))
            }
        }
    }

    // ── Expresiones ─────────────────────────────────────────────────────

    fn expresion(&self, n: Node<'a>, hondo: u8) -> Option<Cadena> {
        let hondo = hondo.checked_sub(1)?;
        match n.kind() {
            "identifier" => match self.ambitos.de(self.texto(n)) {
                Ligadura::Libre => Some(self.global(self.texto(n))),
                Ligadura::Conocida(c) if *c != receptor::raiz(NADA) => Some(c.clone()),
                _ => None,
            },
            "attribute" => receptor::campo(
                self.expresion(n.child_by_field_name("object")?, hondo)?,
                self.texto(n.child_by_field_name("attribute")?),
            ),
            "call" => self.llamada(n, hondo),
            "subscript" => {
                receptor::retorno(self.expresion(n.child_by_field_name("value")?, hondo)?, INDICE)
            }
            "await" | "parenthesized_expression" => {
                self.expresion(nombrados(n).into_iter().next()?, hondo)
            }
            "named_expression" => self.expresion(n.child_by_field_name("value")?, hondo),
            "conditional_expression" => {
                let partes = nombrados(n);
                self.cualquiera(*partes.first()?, *partes.get(2)?, hondo)
            }
            "boolean_operator" => self.cualquiera(
                n.child_by_field_name("left")?,
                n.child_by_field_name("right")?,
                hondo,
            ),
            "list" | "set" => {
                let mut visto = Visto::Nada;
                for x in nombrados(n) {
                    visto.sumar(self.expresion(x, hondo).and_then(|c| receptor::escribir(&c)));
                }
                match visto {
                    Visto::Nada => Some(receptor::raiz(&format!("{PROPIOS}::{}", n.kind()))),
                    Visto::Tipo(t) if !t.starts_with(ELEMENTO) => {
                        Some(receptor::raiz(&format!("{ELEMENTO}{t}")))
                    }
                    _ => None,
                }
            }
            "list_comprehension" | "set_comprehension" | "generator_expression" => {
                let cuerpo = n.child_by_field_name("body").filter(|b| b.kind() == "call")?;
                let t = receptor::escribir(&self.expresion(cuerpo, hondo)?)?;
                (!t.starts_with(ELEMENTO)).then(|| receptor::raiz(&format!("{ELEMENTO}{t}")))
            }
            "string" | "concatenated_string" => Some(receptor::raiz("builtins::str")),
            "integer" => Some(receptor::raiz("builtins::int")),
            "dictionary" => Some(receptor::raiz("builtins::dict")),
            "none" => Some(receptor::raiz(NADA)),
            _ => None,
        }
    }

    /// `a or b`, `a if c else b`: el tipo, si es el mismo o uno es `None`.
    fn cualquiera(&self, a: Node<'a>, b: Node<'a>, hondo: u8) -> Option<Cadena> {
        let (a, b) = (self.expresion(a, hondo)?, self.expresion(b, hondo)?);
        let nada = receptor::raiz(NADA);
        if a == b || b == nada {
            return Some(a);
        }
        (a == nada).then_some(b)
    }

    fn llamada(&self, n: Node<'a>, hondo: u8) -> Option<Cadena> {
        let funcion = n.child_by_field_name("function")?;
        if funcion.kind() == "attribute" {
            return receptor::retorno(
                self.expresion(funcion.child_by_field_name("object")?, hondo)?,
                self.texto(funcion.child_by_field_name("attribute")?),
            );
        }
        if funcion.kind() != "identifier" {
            return None;
        }
        let nombre = self.texto(funcion);
        if !matches!(self.ambitos.de(nombre), Ligadura::Libre) {
            return self.expresion(funcion, hondo);
        }
        let args = n.child_by_field_name("arguments").map(nombrados).unwrap_or_default();
        if nombre == "cast" {
            return Some(receptor::raiz(&self.anotacion(*args.first()?)?));
        }
        if !self.importados.contains_key(nombre) {
            if nombre == "super" {
                return self.cadena_super(&args);
            }
            if MISMA_LISTA.contains(&nombre) && !args.is_empty() {
                return self.expresion(args[0], hondo);
            }
            if UN_ELEMENTO.contains(&nombre) && !args.is_empty() {
                return receptor::elemento(self.expresion(args[0], hondo)?);
            }
        }
        Some(self.global(nombre))
    }

    /// T-RUST-19GA: `super()` en la clase abierta. Viaja el dueño,
    /// para que el grafo busque después de él: primero en su propio
    /// orden (lo que hoy resuelve no cambia) y, si sus bases no
    /// tienen el método, en el de quien hereda de él.
    /// `super(Otra, self)` queda como hoy.
    fn cadena_super(&self, args: &[Node<'a>]) -> Option<Cadena> {
        let propia = self.propia()?.to_owned();
        let otra = !args.is_empty()
            && match args.first() {
                Some(a) if a.kind() == "identifier" => {
                    let t = self.texto(*a);
                    t != propia && t != "__class__"
                }
                Some(a) if a.kind() == "attribute" => {
                    self.ruta(self.texto(*a)).as_deref() != Some(propia.as_str())
                }
                Some(_) => true,
                None => false,
            };
        let unica = self.bases.get(&propia).and_then(|b| b.as_ref());
        if otra {
            return unica.map(|u| receptor::raiz(u));
        }
        Some(receptor::tras_super(&propia))
    }

    // ── Ligar nombres ───────────────────────────────────────────────────

    fn ligar_todas(&mut self, ligaduras: Ligaduras) {
        for (nombre, cadena) in ligaduras {
            self.ambitos.ligar(&nombre, cadena);
        }
    }

    fn patron(&self, n: Node<'a>, valor: Option<Cadena>, out: &mut Ligaduras) {
        match n.kind() {
            "identifier" => out.push((self.texto(n).to_owned(), valor)),
            "attribute" | "subscript" => {}
            _ => {
                for c in nombrados(n) {
                    self.patron(c, None, out);
                }
            }
        }
    }

    /// Lo que liga `for a in de`.
    fn recorrido(&self, a: Node<'a>, de: Node<'a>, out: &mut Ligaduras) {
        let partes = if a.kind() == "identifier" { Vec::new() } else { nombrados(a) };
        let llamada = (de.kind() == "call").then(|| de.child_by_field_name("function")).flatten();
        let args = || de.child_by_field_name("arguments").map(nombrados).unwrap_or_default();
        let de_lista = |x: Node<'a>| self.expresion(x, HONDO).and_then(receptor::elemento);
        match (partes.as_slice(), llamada) {
            ([], _) => self.patron(a, de_lista(de), out),
            ([clave, valor], Some(f))
                if f.kind() == "attribute"
                    && f.child_by_field_name("attribute").map(|x| self.texto(x))
                        == Some("items") =>
            {
                let valores = f
                    .child_by_field_name("object")
                    .and_then(|o| self.expresion(o, HONDO))
                    .and_then(|c| receptor::retorno(c, "values"))
                    .and_then(receptor::elemento);
                self.patron(*clave, None, out);
                self.patron(*valor, valores, out);
            }
            ([i, x], Some(f)) if self.texto(f) == "enumerate" => {
                self.patron(*i, None, out);
                self.patron(*x, args().first().and_then(|l| de_lista(*l)), out);
            }
            (_, Some(f)) if self.texto(f) == "zip" => {
                let args = args();
                for (i, p) in partes.iter().enumerate() {
                    self.patron(*p, args.get(i).and_then(|l| de_lista(*l)), out);
                }
            }
            _ => self.patron(a, None, out),
        }
    }

    /// `isinstance(x, T)` y sus conjunciones.
    fn estrechar(&self, si: Node<'a>, out: &mut Ligaduras) {
        match si.kind() {
            "parenthesized_expression" => {
                nombrados(si).into_iter().for_each(|c| self.estrechar(c, out))
            }
            "boolean_operator"
                if si.child_by_field_name("operator").map(|o| o.kind()) == Some("and") =>
            {
                nombrados(si).into_iter().for_each(|c| self.estrechar(c, out))
            }
            "call" if si.child_by_field_name("function").map(|f| self.texto(f))
                == Some("isinstance") =>
            {
                let args = si.child_by_field_name("arguments").map(nombrados).unwrap_or_default();
                if let [x, tipo] = args.as_slice() {
                    if x.kind() == "identifier" {
                        let tipo = matches!(tipo.kind(), "identifier" | "attribute")
                            .then(|| self.anotacion(*tipo))
                            .flatten();
                        out.push((
                            self.texto(*x).to_owned(),
                            tipo.map(|t| receptor::raiz(&t)),
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    fn preparar_except(&mut self, n: Node<'a>) {
        let Some(como) = nombrados(n).into_iter().find(|c| c.kind() == "as_pattern") else {
            return;
        };
        let partes = nombrados(como);
        let (Some(tipo), Some(alias)) = (partes.first(), partes.last()) else { return };
        let tipo = matches!(tipo.kind(), "identifier" | "attribute")
            .then(|| self.anotacion(*tipo))
            .flatten();
        if let Some(cuerpo) = nombrados(n).into_iter().find(|c| c.kind() == "block") {
            let nombre = self.texto(*alias).to_owned();
            self.al_entrar
                .insert(cuerpo.id(), vec![(nombre, tipo.map(|t| receptor::raiz(&t)))]);
        }
    }

    /// `with valor as x`: lo que devuelve su `__enter__`.
    fn ligar_with(&mut self, n: Node<'a>) {
        let partes = nombrados(n);
        let (Some(valor), Some(alias)) = (partes.first(), n.child_by_field_name("alias")) else {
            return;
        };
        let asincrono = n
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
            .is_some_and(|w| self.texto(w).starts_with("async"));
        let entra = if asincrono { "__aenter__" } else { "__enter__" };
        let valor = self.expresion(*valor, HONDO).and_then(|c| receptor::retorno(c, entra));
        let mut out = Vec::new();
        match nombrados(alias).first() {
            Some(a) if alias.kind() == "as_pattern_target" => self.patron(*a, valor, &mut out),
            _ => self.patron(alias, valor, &mut out),
        }
        self.ligar_todas(out);
    }

    fn asignar(&mut self, n: Node<'a>) {
        let Some(a) = n.child_by_field_name("left") else { return };
        let valor = n.child_by_field_name("right");
        let cadena = match n.child_by_field_name("type") {
            Some(t) => self.anotacion(t).map(|t| receptor::raiz(&t)),
            None => valor.and_then(|v| {
                // `a = b = Caja()`
                let mut v = v;
                while v.kind() == "assignment" {
                    v = v.child_by_field_name("right")?;
                }
                self.expresion(v, HONDO)
            }),
        };
        if a.kind() == "attribute" {
            let de_self = a.child_by_field_name("object").is_some_and(|o| {
                o.kind() == "identifier" && {
                    let propia = self.propia().map(receptor::raiz);
                    matches!(self.ambitos.de(self.texto(o)),
                        Ligadura::Conocida(c) if Some(c) == propia.as_ref())
                }
            });
            if let (true, Some(campo)) = (de_self, a.child_by_field_name("attribute")) {
                self.anotar_campo(self.texto(campo), cadena);
            }
            return;
        }
        if a.kind() != "identifier" {
            let mut out = Vec::new();
            self.patron(a, None, &mut out);
            self.ligar_todas(out);
            return;
        }
        let nombre = self.texto(a);
        match self.cuerpos.last() {
            // Un atributo de clase no es una variable de sus métodos.
            Some(Cuerpo::Clase(_)) => self.anotar_campo(nombre, cadena),
            Some(Cuerpo::Funcion(_)) => self.ambitos.ligar(nombre, cadena),
            None => {
                let nada = cadena.as_deref() == Some(&receptor::raiz(NADA)[..]);
                let tipo = cadena.and_then(|c| receptor::escribir(&c));
                let line = linea(n);
                if nada {
                    return;
                }
                self.variables
                    .entry(nombre.to_owned())
                    .and_modify(|(_, t)| {
                        if *t != tipo {
                            *t = None;
                        }
                    })
                    .or_insert((line, tipo));
            }
        }
    }

    fn anotar_campo(&mut self, campo: &str, cadena: Option<Cadena>) {
        let Some(dueno) = self.propia().map(str::to_owned) else { return };
        if cadena.as_deref() == Some(&receptor::raiz(NADA)[..]) {
            return;
        }
        let tipo = cadena.and_then(|c| receptor::escribir(&c));
        self.campos
            .entry((dueno, campo.to_owned()))
            .and_modify(|t| {
                if *t != tipo {
                    *t = None;
                }
            })
            .or_insert(tipo);
    }

    // ── Declaraciones ───────────────────────────────────────────────────

    fn entrar_clase(&mut self, n: Node<'a>) {
        let nombre = n.child_by_field_name("name").map(|x| self.texto(x)).unwrap_or("");
        let de_modulo = self.cuerpos.is_empty();
        if !de_modulo {
            self.ambitos.ligar(nombre, None);
        }
        let propia = de_modulo.then(|| nombre.to_owned());
        // T-RUST-19GA tercera vuelta: las bases también cuentan para
        // una clase que no es de nivel de módulo (p. ej. una heredera
        // definida dentro de una función). Su dueño viaja como
        // `nombre@línea`: archivo + línea + nombre la identifican en
        // el grafo sin depender de que sea un símbolo de nivel de
        // módulo. Sus métodos y campos siguen sin emitirse, como hoy.
        let dueno_bases = if de_modulo {
            propia.clone()
        } else if nombre.is_empty() {
            None
        } else {
            Some(format!("{nombre}@{}", linea(n)))
        };
        if let Some(dueno) = &dueno_bases {
            let mut unica = None;
            let mut cuantas = 0;
            for b in n.child_by_field_name("superclasses").map(nombrados).unwrap_or_default() {
                if b.kind() == "keyword_argument" {
                    continue;
                }
                let tipo = matches!(b.kind(), "identifier" | "attribute" | "subscript")
                    .then(|| self.texto(b.child_by_field_name("value").unwrap_or(b)));
                let Some(escrito) = tipo else {
                    // Una base que no es un nombre cuenta como
                    // desconocida en su posición, igual que una
                    // externa: además de `<abierto>`, una fila `<base>`
                    // marcada que el grafo pone ahí en el orden.
                    // `metaclass=` y demás argumentos con nombre ya
                    // quedaron fuera arriba: no son bases.
                    self.out.campo(dueno, receptor::ABIERTO, "", String::new());
                    self.out.campo(dueno, BASE, "", receptor::DESCONOCIDA.to_owned());
                    cuantas += 2;
                    continue;
                };
                let ruta = self.ruta(escrito).unwrap_or_else(|| escrito.to_owned());
                if base_sin_metodos(&ruta) {
                    continue;
                }
                cuantas += 1;
                self.out.campo(dueno, BASE, "", ruta.clone());
                unica = Some(ruta);
            }
            if let Some(propia) = &propia {
                self.bases.insert(propia.clone(), unica.filter(|_| cuantas == 1));
            }
        }
        self.cuerpos.push(Cuerpo::Clase(propia));
    }

    fn decoradores(&self, n: Node<'a>) -> Vec<&'a str> {
        n.parent()
            .filter(|p| p.kind() == "decorated_definition")
            .map(nombrados)
            .unwrap_or_default()
            .into_iter()
            .filter(|c| c.kind() == "decorator")
            .map(|c| self.texto(c).trim_start_matches('@').trim())
            .collect()
    }

    fn entrar_funcion(&mut self, n: Node<'a>) {
        let nombre = n.child_by_field_name("name").map(|x| self.texto(x)).unwrap_or("");
        let decoradores = self.decoradores(n);
        let es = |d: &str| decoradores.iter().any(|x| x.rsplit('.').next() == Some(d));
        let clase = match self.cuerpos.last() {
            Some(Cuerpo::Clase(c)) => Some(c.clone()),
            _ => None,
        };
        let escrito = n.child_by_field_name("return_type");
        let tipo = escrito.and_then(|t| self.anotacion(t)).filter(|t| t != NADA);
        if let Some(Some(dueno)) = &clase {
            if !es("setter") && !es("deleter") {
                self.metodos.push(MethodOwner {
                    line: linea(n),
                    name: nombre.to_owned(),
                    owner: dueno.clone(),
                    ..MethodOwner::default()
                });
            }
        }
        if let Some(tipo) = &tipo {
            let mismo = escrito.is_some_and(|t| receptor::nombra(self.texto(t), "Self"));
            self.anotar_retorno(n, nombre, &clase, &decoradores, tipo.clone(), mismo);
        } else if clase.is_none() && !self.cuerpos.is_empty() {
            self.ambitos.ligar(nombre, None);
        }
        self.cuerpos.push(Cuerpo::Funcion(Funcion {
            escrita: escrito.is_some(),
            ..Funcion::default()
        }));
        self.ambitos.abrir();
        let mut params = n.child_by_field_name("parameters").map(nombrados).unwrap_or_default();
        let duena = clase.clone();
        if let Some(dueno) = clase.filter(|_| !es("staticmethod")) {
            if params.first().is_some_and(|p| p.kind() == "identifier") {
                let yo = params.remove(0);
                self.ambitos.ligar(self.texto(yo), dueno.map(|d| receptor::raiz(&d)));
            }
        }
        for p in &params {
            self.parametro(*p);
        }
        let (dueno, metodo) = match &duena {
            Some(Some(clase)) => (clase.as_str(), nombre),
            None if self.cuerpos.len() == 1 => (nombre, ""),
            _ => return,
        };
        for (i, p) in params.into_iter().enumerate() {
            let tipos = p.child_by_field_name("type").map(|t| self.entrega(t)).unwrap_or_default();
            let nombre = p.child_by_field_name("name").or_else(|| nombrados(p).into_iter().next());
            let lugares = [Some(i.to_string()), nombre.map(|x| self.texto(x).to_owned())];
            for (j, t) in tipos.into_iter().enumerate() {
                let Some(t) = t.filter(|t| t != NADA) else { continue };
                for lugar in lugares.iter().flatten() {
                    self.out.campo(dueno, "", &receptor::clave_entregado(metodo, lugar, j), t.clone());
                }
            }
        }
    }

    /// Los tipos que recibe la función anotada `Callable[[A, B], R]`.
    fn entrega(&self, t: Node<'a>) -> Vec<Option<String>> {
        let mut out = Vec::new();
        let Some((_, resto)) = self.texto(t).split_once("Callable") else { return out };
        let mut l = Lector { resto };
        if l.toma('[') && l.toma('[') {
            while !l.toma(']') {
                out.push(self.union(&mut l));
                if !l.toma(',') && !l.ve(']') {
                    return Vec::new();
                }
            }
        }
        out
    }

    /// A qué función se le pasa esta `lambda`: su dueño, su nombre si es un
    /// método, y el lugar o el nombre del argumento.
    fn recibe(&self, n: Node<'a>, padre: Option<Node<'a>>) -> Option<(Cadena, &'a str, String)> {
        let padre = padre?;
        let (args, lugar) = if padre.kind() == "keyword_argument" {
            let nombre = padre.child_by_field_name("name")?;
            (padre.parent()?, self.texto(nombre).to_owned())
        } else {
            let i = nombrados(padre).iter().position(|a| a.id() == n.id())?;
            (padre, i.to_string())
        };
        let llamada = Some(args).filter(|a| a.kind() == "argument_list")?.parent()?;
        let f = llamada.child_by_field_name("function")?;
        match f.kind() {
            "identifier" if matches!(self.ambitos.de(self.texto(f)), Ligadura::Libre) => {
                Some((receptor::raiz(&self.ruta(self.texto(f))?), "", lugar))
            }
            "attribute" => Some((
                self.expresion(f.child_by_field_name("object")?, HONDO)?,
                self.texto(f.child_by_field_name("attribute")?),
                lugar,
            )),
            _ => None,
        }
    }

    fn anotar_retorno(
        &mut self,
        n: Node<'a>,
        nombre: &str,
        clase: &Option<Option<String>>,
        decoradores: &[&str],
        tipo: String,
        mismo: bool,
    ) {
        match clase {
            Some(Some(dueno)) => {
                let tipo = receptor::de_si_mismo(tipo, dueno, mismo);
                self.out.retorno(linea(n), nombre, dueno, tipo.clone());
                if decoradores.iter().any(|d| d.ends_with("property")) {
                    self.anotar_campo_de(dueno, nombre, tipo);
                }
            }
            Some(None) => {}
            None if self.cuerpos.is_empty() => self.out.retorno(linea(n), nombre, "", tipo),
            None => self.ambitos.ligar(nombre, Some(receptor::raiz(&tipo))),
        }
    }

    fn anotar_campo_de(&mut self, dueno: &str, campo: &str, tipo: String) {
        self.campos.insert((dueno.to_owned(), campo.to_owned()), Some(tipo));
    }

    /// Sin tipo escrito, vale lo que devuelven todos sus `return`.
    fn salir_funcion(&mut self, n: Node<'a>) {
        self.ambitos.cerrar();
        let Some(Cuerpo::Funcion(f)) = self.cuerpos.pop() else { return };
        let Visto::Tipo(tipo) = f.retorno else { return };
        if f.escrita || tipo == NADA {
            return;
        }
        let nombre = n.child_by_field_name("name").map(|x| self.texto(x)).unwrap_or("");
        let clase = match self.cuerpos.last() {
            Some(Cuerpo::Clase(c)) => Some(c.clone()),
            _ => None,
        };
        let decoradores = self.decoradores(n);
        self.anotar_retorno(n, nombre, &clase, &decoradores, tipo, !f.otro);
    }

    fn parametro(&mut self, p: Node<'a>) {
        let nombre = match p.kind() {
            "identifier" => Some(p),
            "typed_parameter" => nombrados(p).into_iter().next(),
            _ => p.child_by_field_name("name").or_else(|| nombrados(p).into_iter().next()),
        };
        let Some(nombre) = nombre else { return };
        let tipo = p.child_by_field_name("type").and_then(|t| self.anotacion(t));
        let (marca, nombre) = match nombre.kind() {
            // `*xs: T` es una lista de `T`; `**xs: T`, un diccionario.
            "list_splat_pattern" => (1, nombrados(nombre).into_iter().next()),
            "dictionary_splat_pattern" => (2, nombrados(nombre).into_iter().next()),
            _ => (0, Some(nombre)),
        };
        if let Some(nombre) = nombre.filter(|x| x.kind() == "identifier") {
            let tipo = tipo
                .filter(|t| t != NADA && (marca == 0 || !t.starts_with(ELEMENTO)))
                .map(|t| receptor::raiz(&format!("{}{t}", ELEMENTO.repeat(marca))));
            self.ambitos.ligar(self.texto(nombre), tipo);
        }
    }

    fn anotar_receptor(&mut self, n: Node<'a>, padre: Option<Node<'a>>) {
        // `x.m = v` escribe un campo.
        if padre.is_some_and(|p| {
            p.kind() == "assignment" && p.child_by_field_name("left").is_some_and(|l| l == n)
        }) {
            return;
        }
        let (Some(valor), Some(metodo)) =
            (n.child_by_field_name("object"), n.child_by_field_name("attribute"))
        else {
            return;
        };
        let texto = self.texto(valor);
        let steps = self.expresion(valor, HONDO).unwrap_or_default();
        self.out.deferred_receivers.push(DeferredReceiver {
            line: linea(n),
            method: self.texto(metodo).to_owned(),
            receiver: if texto.len() <= TEXTO_CORTO { texto.to_owned() } else { String::new() },
            steps,
        });
    }
}

// ── Lector de anotaciones ───────────────────────────────────────────────
//
// Se lee el texto y no el árbol: `"Caja"` entre comillas es la misma
// anotación que sin ellas.

enum Pieza<'a> {
    Nombre(&'a str),
    Signo(char),
}

struct Lector<'a> {
    resto: &'a str,
}

impl<'a> Lector<'a> {
    fn limpiar(&mut self) {
        self.resto = self
            .resto
            .trim_start_matches(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '\\');
    }

    fn pieza(&mut self) -> Option<Pieza<'a>> {
        self.limpiar();
        let largo = self
            .resto
            .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
            .unwrap_or(self.resto.len());
        if largo > 0 {
            let (nombre, resto) = self.resto.split_at(largo);
            self.resto = resto;
            return Some(Pieza::Nombre(nombre));
        }
        let signo = self.resto.chars().next()?;
        self.resto = &self.resto[signo.len_utf8()..];
        Some(Pieza::Signo(signo))
    }

    fn ve(&mut self, signo: char) -> bool {
        self.limpiar();
        self.resto.starts_with(signo)
    }

    fn toma(&mut self, signo: char) -> bool {
        let esta = self.ve(signo);
        if esta {
            self.resto = &self.resto[signo.len_utf8()..];
        }
        esta
    }

    /// Hasta cerrar el corchete abierto.
    fn saltar(&mut self) {
        let mut hondo = 1;
        while hondo > 0 {
            match self.pieza() {
                Some(Pieza::Signo('[')) => hondo += 1,
                Some(Pieza::Signo(']')) => hondo -= 1,
                Some(_) => {}
                None => return,
            }
        }
    }
}
