//! Python: de qué tipo es cada `x` en `x.m`, con las anotaciones, los
//! constructores, los imports y lo que asigna cada método a `self`.
//!
//! Un nombre importado viaja como `modulo::Nombre`, con el módulo tal como se
//! escribió (`pk.dom` o `.dom`); los demás, pelados. Una lista es un
//! contenedor y un diccionario dos, para que recorrerlo no dé sus valores.

use crate::children_of;
use crate::receptor::{
    self, contar_marcas, linea, nombrados, Ambitos, Cadena, Ligadura, Tipos, BASE, DICCIONARIO,
    ELEMENTO,
};
use mcview_facts::{DeferredReceiver, MethodOwner, ReceiverStep, TypeFacts};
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
/// T-RUST-19GC: tope de marcas de contenedor en un tipo escrito y de
/// niveles de corchetes al leer una anotación. Pasado el tope no se
/// afirma nada con esa anotación.
const TOPE_MARCAS: usize = 8;
const TOPE_PROFUNDIDAD: usize = 8;
/// T-RUST-19HC: una fábrica conserva sus retornos si son de 2 a 8 clases.
const TOPE_VARIOS: usize = 8;

/// ¿Trae `t` una marca de contenedor al principio (`[]` o `{}`)?
fn empieza_contenedor(t: &str) -> bool {
    t.starts_with(ELEMENTO) || t.starts_with(DICCIONARIO)
}

/// Las marcas de `*xs: T` (1) o `**xs: T` (2, diccionario).
fn prefijo_marcas(n: usize) -> String {
    match n {
        0 => String::new(),
        1 => ELEMENTO.to_owned(),
        _ => DICCIONARIO.repeat(n),
    }
}

/// T-RUST-19GC: una anotación da un solo tipo defendible si trae un
/// tipo y no es `Any`, `object` ni `None` solo. Lo que no lo da
/// (`Motor | Otro`, `Callable[...]`) ya sale `None` de `anotacion`.
fn declarable(t: &str) -> bool {
    let core = receptor::sin_marcas(t);
    if core.is_empty() || core == NADA || core == "..." {
        return false;
    }
    let nombre = core.rsplit("::").next().unwrap_or(core);
    nombre != "Any" && nombre != "object" && nombre != "..."
}

/// T-RUST-19HC: un tipo de retorno que puede ser una de varias clases del
/// proyecto: declarable, sin contenedor, sin `[]`/`()`, con cabeza en
/// mayúscula (la convención de clase de `ctor_de`); `Self` no entra
/// (el `return self` inferido ya llega con el nombre de su clase).
fn tipo_varios_elegible(t: &str) -> bool {
    if !declarable(t) || empieza_contenedor(t) {
        return false;
    }
    let sin_llamada = t.strip_suffix("()").unwrap_or(t);
    let cabeza = sin_llamada.rsplit("::").next().unwrap_or(sin_llamada);
    // Vuelta 3: `_Azul` cuenta como clase: se saltan los `_` iniciales.
    cabeza != "Self"
        && cabeza
            .trim_start_matches('_')
            .chars()
            .next()
            .is_some_and(char::is_uppercase)
}

/// T-RUST-19HC: decoradores que no cambian el retorno (solo el acceso
/// al método); cualquier otro deja la función como hasta hoy.
fn decoradores_que_conservan(decoradores: &[&str]) -> bool {
    decoradores
        .iter()
        .all(|d| matches!(d.rsplit('.').next(), Some("staticmethod" | "classmethod")))
}

/// Un tipo ya escrito tal cual (`escribir`), normalizado: el
/// constructor `T()` vale `T`; una llamada en minúscula no da tipo.
fn normalizar_escrito(t: &str) -> Option<String> {
    let sin_llamada = t.strip_suffix("()").unwrap_or(t);
    if t != sin_llamada {
        let cabeza = sin_llamada.rsplit("::").next().unwrap_or(sin_llamada);
        if !cabeza.chars().next().is_some_and(char::is_uppercase) {
            return None;
        }
    }
    Some(sin_llamada.to_owned())
}

/// De dónde viene el tipo de una asignación: escrita por el autor,
/// escrita pero sin un solo tipo defendible, o inferida del valor.
#[derive(Clone, PartialEq)]
enum Origen {
    SinAnotacion,
    Declarada(String),
    Invalida,
}

/// Resuelve un campo o una variable de módulo (mismo de este pase):
/// `actual` es su tipo efectivo hoy, `declarado` su anotación
/// (`Some(None)`: ya no hay declaración defendible). Sin declaración
/// vale la regla de hoy, tal cual.
fn resolver_declarado(
    actual: &mut Option<String>,
    existia: bool,
    declarado: &mut Option<String>,
    hay_declaracion: bool,
    origen: &Origen,
    cadena: &Option<Cadena>,
    conocido: Option<String>,
) {
    let tipo_hoy = cadena.as_deref().and_then(receptor::escribir);
    match origen {
        Origen::Declarada(t) => {
            if hay_declaracion && declarado.as_deref() != Some(t.as_str()) {
                *actual = None;
                return;
            }
            *declarado = Some(t.clone());
            *actual = Some(t.clone());
        }
        Origen::Invalida => {
            if !existia {
                *actual = tipo_hoy;
            } else if *actual != tipo_hoy {
                *actual = None;
            }
            *declarado = None;
        }
        Origen::SinAnotacion => {
            if let (true, Some(d)) = (hay_declaracion, declarado.clone()) {
                if let Some(k) = conocido {
                    if k != NADA && k != d {
                        *actual = None;
                        *declarado = None;
                    }
                }
            } else if !existia {
                *actual = tipo_hoy;
            } else if *actual != tipo_hoy {
                *actual = None;
            }
        }
    }
}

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
    p.leer_retornos(raiz);
    receptor::recorrer(raiz, &mut p);
    for (nombre, (line, valor)) in std::mem::take(&mut p.variables) {
        if let Some(tipo) = valor {
            p.out.retorno(line, &nombre, "", tipo);
        }
    }
    // T-RUST-19HC vuelta 2: una fila por clase de cada alias de
    // unión de módulo que siga en pie.
    for (nombre, (line, tipos)) in std::mem::take(&mut p.alias_varios) {
        for tipo in tipos {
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
        fn_returns_concretos: p.out.fn_returns_concretos,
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
    /// T-RUST-19HC: tipos distintos que devuelven los `return` con
    /// valor legibles como clase del proyecto, en orden de aparición.
    devueltos: Vec<String>,
    /// T-RUST-19HC: algún `return` con valor no se leyó así (o hubo
    /// más de `TOPE_VARIOS`): la lista no vale y manda la regla de hoy.
    confuso: bool,
    /// T-RUST-19HC vuelta 2: el tipo único declarado (`-> Pintor`),
    /// si lo hay y no es `Self`; con él, las clases concretas de
    /// `devueltos` viajan en la lista aparte de concretas.
    declarada: Option<String>,
    /// Algún `yield`: lo que sale no es el retorno de la función.
    genera: bool,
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
    /// T-RUST-19GC: anotación defendible de cada variable de módulo
    /// (`None`: anotación invalidada); estar en el mapa es haberla visto.
    variables_declaradas: BTreeMap<String, Option<String>>,
    campos: BTreeMap<(String, String), Option<String>>,
    /// T-RUST-19GC: lo mismo, por campo.
    campos_declarados: BTreeMap<(String, String), Option<String>>,
    /// T-RUST-19GC: lo mismo, por nombre local; una pila por función
    /// (o lambda/comprensión) abierta, como los ámbitos.
    locales_declarados: Vec<HashMap<String, Option<String>>>,
    /// T-RUST-19GY devolución 2: por función abierta, nombre local →
    /// clase construida si TODAS sus asignaciones la construyen
    /// (`Some`) o mezcla en cualquier otro caso (`None` presente).
    construcciones: Vec<BTreeMap<String, Option<String>>>,
    /// T-RUST-19GC: retorno escrito de las funciones de módulo de este
    /// archivo, para reconocer `m = fabrica()` como tipo conocido.
    retornos_escritos: HashMap<String, String>,
    /// El primer argumento de `super()` en cada clase abierta.
    bases: HashMap<String, Option<String>>,
    /// T-RUST-19HC vuelta 2: alias de unión de nivel de módulo
    /// (`Alguno = Rojo | Verde`): nombre → (línea, clases ya
    /// resueltas en este archivo). Se emiten al final como filas
    /// del nombre, igual que las variables de módulo.
    alias_varios: BTreeMap<String, (u32, Vec<String>)>,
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
                // Marco vacío con sus parámetros como mezcla: dentro
                // de una lambda no se afirma la construcción de fuera.
                self.construcciones.push(BTreeMap::new());
                self.registrar_parametros_ctor(n);
                self.locales_declarados.push(HashMap::new());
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
                self.locales_declarados.push(HashMap::new());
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
            "lambda" => {
                self.construcciones.pop();
                self.locales_declarados.pop();
                self.ambitos.cerrar();
            }
            "assignment" => self.asignar(n),
            "named_expression" => {
                if let (Some(a), Some(v)) =
                    (n.child_by_field_name("name"), n.child_by_field_name("value"))
                {
                    let valor = self.expresion(v, HONDO);
                    self.ligar_local(self.texto(a), valor, &Origen::SinAnotacion);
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
            "if_statement" => self.estrechar_tras_guarda(n),
            "yield" => {
                if let Some(f) = self.funcion_abierta() {
                    f.escrita = true;
                    f.genera = true;
                }
            }
            "return_statement" => {
                if let Some(v) = nombrados(n).into_iter().next() {
                    self.registrar_retorno(v);
                }
            }
            k if es_comprension(k) => {
                self.locales_declarados.pop();
                self.ambitos.cerrar();
            }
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

    /// T-RUST-19GC: el retorno escrito de cada función de módulo de
    /// este archivo, se lea antes o después de su uso.
    fn leer_retornos(&mut self, raiz: Node<'a>) {
        let mut pila = vec![raiz];
        while let Some(n) = pila.pop() {
            if n.kind() == "function_definition"
                && n.parent().is_some_and(|p| p.kind() == "module")
            {
                if let (Some(nombre), Some(tipo)) = (
                    n.child_by_field_name("name").map(|x| self.texto(x)),
                    n.child_by_field_name("return_type").and_then(|t| self.anotacion(t)),
                ) {
                    if declarable(&tipo) {
                        self.retornos_escritos.insert(nombre.to_owned(), tipo);
                    }
                }
            }
            pila.extend(crate::children_of(n));
        }
    }

    /// El tipo escrito y comparable de una asignación, si se conoce
    /// sin mirar otros archivos: la raíz de una variable con tipo, el
    /// constructor `T()`, el retorno anotado de una función de este
    /// archivo, o un campo de una clase de este archivo ya visto.
    /// Lo demás (una llamada sin retorno conocido, una cadena de un
    /// objeto de fuera) es "no conocido" y no pisa lo declarado.
    fn tipo_conocido(&self, cadena: &Option<Cadena>) -> Option<String> {
        match cadena.as_deref() {
            Some([ReceiverStep::Root { path, .. }]) => Some(path.clone()),
            Some([ReceiverStep::FreeReturn { name, module, .. }]) => {
                let cabeza = name.rsplit("::").next().unwrap_or(name);
                if cabeza.chars().next().is_some_and(char::is_uppercase) {
                    Some(if module.is_empty() {
                        name.clone()
                    } else {
                        format!("{module}::{name}")
                    })
                } else if module.is_empty() {
                    self.retornos_escritos.get(name).cloned()
                } else {
                    None
                }
            }
            Some([ReceiverStep::Root { path, .. }, ReceiverStep::Field { field, .. }]) => {
                let dueno = receptor::sin_marcas(path);
                let dueno = dueno.rsplit("::").next().unwrap_or(dueno);
                self.campos
                    .get(&(dueno.to_owned(), field.clone()))
                    .and_then(|t| t.as_deref())
                    .and_then(normalizar_escrito)
            }
            _ => None,
        }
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
        let tipo = self.union(&mut lector, 0)?;
        lector.pieza().is_none().then_some(tipo)
    }

    /// T-RUST-19HC: una unión de 2 a 8 clases del proyecto escrita como
    /// retorno (`A | B`, `A | B | None` o `Union[A, B]`). Cada parte
    /// debe leerse con [`tipo_varios_elegible`]; si no, `None` y la
    /// función queda como hasta hoy (sin `FnReturn`).
    fn anotacion_varios(&self, n: Node) -> Option<Vec<String>> {
        let texto = self.texto(n).trim().trim_matches(|c| c == '"' || c == '\'');
        let mut partes: Vec<String> = Vec::new();
        let suma = |t: String, partes: &mut Vec<String>| {
            if t != NADA && !partes.contains(&t) {
                partes.push(t);
            }
        };
        let es_union = texto
            .find('[')
            .filter(|_| texto.ends_with(']'))
            .is_some_and(|i| texto[..i].trim().rsplit('.').next() == Some("Union"));
        if es_union {
            let inicio = texto.find('[').unwrap();
            let dentro = &texto[inicio + 1..texto.len() - 1];
            let mut prof = 0i32;
            let mut desde = 0usize;
            let mut cortes: Vec<&str> = Vec::new();
            for (i, c) in dentro.char_indices() {
                match c {
                    '[' | '(' | '<' => prof += 1,
                    ']' | ')' | '>' => prof -= 1,
                    ',' if prof == 0 => {
                        cortes.push(&dentro[desde..i]);
                        desde = i + 1;
                    }
                    _ => {}
                }
            }
            cortes.push(&dentro[desde..]);
            for corte in cortes {
                let mut lector = Lector { resto: corte };
                let t = self.atomo(&mut lector, 0)?;
                if lector.pieza().is_some() {
                    return None;
                }
                suma(t, &mut partes);
            }
        } else {
            let mut lector = Lector { resto: texto };
            loop {
                suma(self.atomo(&mut lector, 0)?, &mut partes);
                if !lector.toma('|') {
                    break;
                }
            }
            if lector.pieza().is_some() {
                return None;
            }
        }
        ((2..=TOPE_VARIOS).contains(&partes.len())
            && partes.iter().all(|t| tipo_varios_elegible(t)))
        .then_some(partes)
    }

    /// `A | None` es `A`; dos tipos distintos no son uno.
    fn union(&self, l: &mut Lector<'a>, prof: usize) -> Option<String> {
        let mut visto = Visto::Nada;
        loop {
            match self.atomo(l, prof) {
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

    fn atomo(&self, l: &mut Lector<'a>, prof: usize) -> Option<String> {
        if prof > TOPE_PROFUNDIDAD {
            return None;
        }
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
                args.push(self.union(l, prof + 1));
                if !l.toma(',') && !l.ve(']') {
                    l.saltar();
                    return None;
                }
            }
        }
        let corto = nombre.rsplit('.').next().unwrap_or(nombre);
        // El elemento puede ser a su vez un contenedor (T-RUST-19GC),
        // con el tope fijo de marcas del tipo entero.
        let en = |i: usize, marcas: &str| {
            let t = args.get(i)?.as_ref().filter(|t| *t != NADA)?;
            (contar_marcas(t) + marcas.len() / ELEMENTO.len() <= TOPE_MARCAS)
                .then(|| format!("{marcas}{t}"))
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
                return en(1, &DICCIONARIO.repeat(2));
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
                    Visto::Tipo(t) if !empieza_contenedor(&t) => {
                        Some(receptor::raiz(&format!("{ELEMENTO}{t}")))
                    }
                    _ => None,
                }
            }
            "list_comprehension" | "set_comprehension" | "generator_expression" => {
                let cuerpo = n.child_by_field_name("body").filter(|b| b.kind() == "call")?;
                let t = receptor::escribir(&self.expresion(cuerpo, hondo)?)?;
                (!empieza_contenedor(&t)).then(|| receptor::raiz(&format!("{ELEMENTO}{t}")))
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
        // T-RUST-19HC: `elige(k)(…)` llama lo que devuelve `elige(k)`;
        // el grafo solo lo lee si eso es una fábrica de varias clases.
        if funcion.kind() == "call" {
            return receptor::construccion(self.expresion(funcion, hondo)?);
        }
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

    /// Devolución 1: `if not isinstance(x, T): <sale>` sin `elif` ni
    /// `else` y con el cuerpo terminado en `return`, `raise`,
    /// `continue` o `break` afirma `T` en el resto del bloque que
    /// contiene el `if`. Va a la misma pila que la rama positiva: al
    /// cerrar ese bloque `cerrar_rama` lo suelta, y una reasignación
    /// lo pisa (ver `ligar_local`). Tupla o tipo irresoluble:
    /// `estrechar` ya deja `None`, es decir, sin tipo en ese tramo.
    fn estrechar_tras_guarda(&mut self, n: Node<'a>) {
        if n.child_by_field_name("alternative").is_some() {
            return;
        }
        let (Some(si), Some(cuerpo)) =
            (n.child_by_field_name("condition"), n.child_by_field_name("consequence"))
        else {
            return;
        };
        let sale = nombrados(cuerpo).last().is_some_and(|u| {
            matches!(
                u.kind(),
                "return_statement"
                    | "raise_statement"
                    | "continue_statement"
                    | "break_statement"
            )
        });
        if !sale {
            return;
        }
        let mut cond = si;
        while cond.kind() == "parenthesized_expression" {
            let Some(siguiente) = nombrados(cond).into_iter().next() else { return };
            cond = siguiente;
        }
        if cond.kind() != "not_operator" {
            return;
        }
        let Some(mut operando) = nombrados(cond).into_iter().next() else { return };
        while operando.kind() == "parenthesized_expression" {
            let Some(siguiente) = nombrados(operando).into_iter().next() else { return };
            operando = siguiente;
        }
        let es_isinstance = operando.kind() == "call"
            && operando.child_by_field_name("function").map(|f| self.texto(f))
                == Some("isinstance");
        if !es_isinstance {
            return;
        }
        let mut out = Vec::new();
        self.estrechar(operando, &mut out);
        if out.is_empty() {
            return;
        }
        if let Some(rama) = self.estrechos.last_mut() {
            rama.extend(out.iter().cloned());
        }
        self.ligar_todas(out);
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
        let (cadena, origen) = match n.child_by_field_name("type") {
            Some(t) => match self.anotacion(t) {
                Some(tt) if declarable(&tt) => {
                    (Some(receptor::raiz(&tt)), Origen::Declarada(tt))
                }
                Some(tt) => (Some(receptor::raiz(&tt)), Origen::Invalida),
                None => (None, Origen::Invalida),
            },
            None => (
                valor.and_then(|v| {
                    // `a = b = Caja()`
                    let mut v = v;
                    while v.kind() == "assignment" {
                        v = v.child_by_field_name("right")?;
                    }
                    self.expresion(v, HONDO)
                }),
                Origen::SinAnotacion,
            ),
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
                self.anotar_campo(self.texto(campo), cadena, &origen);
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
            Some(Cuerpo::Clase(_)) => self.anotar_campo(nombre, cadena, &origen),
            Some(Cuerpo::Funcion(_)) => self.ligar_local(nombre, cadena, &origen),
            None => {
                // T-RUST-19HC vuelta 2: alias de unión de módulo
                // (`Alguno = Rojo | Verde`, `Union[...]`): se guarda
                // entero y se emite al final como las variables; una
                // reasignación de otro tipo lo borra (abajo).
                if n.child_by_field_name("type").is_none() {
                    if let Some(tipos) =
                        valor.and_then(|v| self.anotacion_varios(v))
                    {
                        let clave = nombre.to_owned();
                        self.alias_varios
                            .insert(clave.clone(), (linea(n), tipos));
                        self.variables.insert(clave.clone(), (linea(n), None));
                        self.variables_declaradas.remove(&clave);
                        return;
                    }
                }
                self.alias_varios.remove(nombre);
                if cadena.as_deref() == Some(&receptor::raiz(NADA)[..]) {
                    return;
                }
                let clave = nombre.to_owned();
                let line = linea(n);
                let conocido = self.tipo_conocido(&cadena);
                let existia = self.variables.contains_key(&clave);
                let hay_declaracion = self.variables_declaradas.contains_key(&clave);
                let entrada = self.variables.entry(clave.clone()).or_insert((line, None));
                // Solo se deja constancia de la declaración si la
                // asignación la trae (o ya había una).
                if hay_declaracion || origen != Origen::SinAnotacion {
                    let slot = self.variables_declaradas.entry(clave).or_insert(None);
                    resolver_declarado(
                        &mut entrada.1,
                        existia,
                        slot,
                        hay_declaracion,
                        &origen,
                        &cadena,
                        conocido,
                    );
                } else {
                    let mut dummy = None;
                    resolver_declarado(
                        &mut entrada.1,
                        existia,
                        &mut dummy,
                        false,
                        &origen,
                        &cadena,
                        conocido,
                    );
                }
            }
        }
    }

    /// Liga un nombre local respetando su anotación (T-RUST-19GC):
    /// una asignación sin anotación y sin tipo conocido no pisa lo
    /// declarado; una de tipo conocido distinto manda, como hoy.
    fn ligar_local(&mut self, nombre: &str, cadena: Option<Cadena>, origen: &Origen) {
        let conocido = self.tipo_conocido(&cadena);
        let Some(mapa) = self.locales_declarados.last_mut() else {
            self.ambitos.ligar(nombre, cadena);
            return;
        };
        match origen {
            Origen::Declarada(t) => {
                let invalido = match mapa.get(nombre) {
                    Some(Some(d)) => d != t,
                    Some(None) => true,
                    None => false,
                };
                if invalido {
                    mapa.insert(nombre.to_owned(), None);
                    self.ambitos.ligar(nombre, None);
                } else {
                    mapa.insert(nombre.to_owned(), Some(t.clone()));
                    self.ambitos.ligar(nombre, cadena);
                }
            }
            Origen::Invalida => {
                mapa.insert(nombre.to_owned(), None);
                self.ambitos.ligar(nombre, cadena);
            }
            Origen::SinAnotacion => {
                let declarado = mapa.get(nombre).cloned().flatten();
                match (declarado, conocido) {
                    (Some(d), Some(k)) if k == d => self.ambitos.ligar(nombre, cadena),
                    (Some(_), Some(k)) if k != NADA => {
                        mapa.insert(nombre.to_owned(), None);
                        self.ambitos.ligar(nombre, cadena);
                    }
                    // Sin tipo conocido vale lo declarado. Si lo que
                    // hay ligado ahora es un estrechamiento de
                    // `isinstance` (la rama positiva o la guarda de
                    // la devolución 1), hay que soltarlo: la
                    // reasignación ya no es ese `T`.
                    (Some(d), _) => {
                        let declarada = receptor::raiz(&d);
                        let ya = matches!(
                            self.ambitos.de(nombre),
                            Ligadura::Conocida(c) if *c == declarada
                        );
                        if !ya {
                            self.ambitos.ligar(nombre, Some(declarada));
                        }
                    }
                    _ => self.ambitos.ligar(nombre, cadena),
                }
            }
        }
    }

    fn anotar_campo(&mut self, campo: &str, cadena: Option<Cadena>, origen: &Origen) {
        let Some(dueno) = self.propia().map(str::to_owned) else { return };
        if cadena.as_deref() == Some(&receptor::raiz(NADA)[..]) {
            return;
        }
        let clave = (dueno, campo.to_owned());
        let conocido = self.tipo_conocido(&cadena);
        let existia = self.campos.contains_key(&clave);
        let hay_declaracion = self.campos_declarados.contains_key(&clave);
        let actual = self.campos.entry(clave.clone()).or_insert(None);
        if hay_declaracion || *origen != Origen::SinAnotacion {
            let slot = self.campos_declarados.entry(clave).or_insert(None);
            resolver_declarado(actual, existia, slot, hay_declaracion, origen, &cadena, conocido);
        } else {
            let mut dummy = None;
            resolver_declarado(actual, existia, &mut dummy, false, origen, &cadena, conocido);
        }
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
        // T-RUST-19GY devolución 2: marco propio de esta función; el
        // barrido ve también las asignaciones que vienen después.
        self.construcciones.push(BTreeMap::new());
        self.registrar_parametros_ctor(n);
        if let Some(cuerpo) = n.child_by_field_name("body") {
            self.escanear_construcciones(cuerpo);
        }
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
        // T-RUST-19HC: unión anotada de varias clases. Como en lo
        // inferido, solo sin decoradores que cambien el retorno y sin
        // `async` (el receptor sería la corrutina, no su resultado).
        let varios = (decoradores_que_conservan(&decoradores)
            && !self.texto(n).trim_start().starts_with("async"))
            .then(|| escrito.and_then(|t| self.anotacion_varios(t)))
            .flatten();
        if let Some(tipo) = &tipo {
            let mismo = escrito.is_some_and(|t| receptor::nombra(self.texto(t), "Self"));
            self.anotar_retorno(n, nombre, &clase, &decoradores, tipo.clone(), mismo);
        } else if let Some(tipos) = &varios {
            self.anotar_retornos_varios(n, nombre, &clase, tipos, false);
        } else if clase.is_none() && !self.cuerpos.is_empty() {
            self.ambitos.ligar(nombre, None);
        }
        // T-RUST-19HC vuelta 2: con un tipo único declarado (no
        // `Self`), las clases concretas que devuelva el cuerpo
        // viajarán con él al salir (ver `salir_funcion`).
        let mismo_self =
            escrito.is_some_and(|t| receptor::nombra(self.texto(t), "Self"));
        self.cuerpos.push(Cuerpo::Funcion(Funcion {
            escrita: escrito.is_some(),
            declarada: tipo.clone().filter(|_| !mismo_self),
            ..Funcion::default()
        }));
        self.locales_declarados.push(HashMap::new());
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
                out.push(self.union(&mut l, 0));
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

    /// Un `return` de la función abierta. T-RUST-19HC vuelta 2:
    /// `return Rojo() if c else Verde()` cuenta como dos `return`
    /// (cada rama por su lado); un paréntesis se abre. `return None`
    /// no cuenta ni envenena, como hasta hoy; cualquier otro valor
    /// que no se lea como clase del proyecto invalida la lista
    /// entera de devueltos (como hoy).
    fn registrar_retorno(&mut self, v: Node<'a>) {
        match v.kind() {
            "none" => return,
            "conditional_expression" => {
                let partes = nombrados(v);
                for rama in [partes.first(), partes.get(2)] {
                    if let Some(rama) = rama {
                        self.registrar_retorno(*rama);
                    }
                }
                return;
            }
            "parenthesized_expression" => {
                if let Some(dentro) = nombrados(v).into_iter().next() {
                    self.registrar_retorno(dentro);
                }
                return;
            }
            _ => {}
        }
        let tipo = self.expresion(v, HONDO).and_then(|c| receptor::escribir(&c));
        let yo = self.texto(v) == "self";
        if let Some(f) = self.funcion_abierta() {
            match &tipo {
                Some(t) if t == NADA => {}
                Some(t) if tipo_varios_elegible(t) => {
                    if !f.devueltos.contains(t) {
                        f.devueltos.push(t.clone());
                        if f.devueltos.len() > TOPE_VARIOS {
                            f.confuso = true;
                        }
                    }
                }
                _ => f.confuso = true,
            }
            f.retorno.sumar(tipo);
            f.otro |= !yo;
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

    /// T-RUST-19HC: una fila `FnReturn` por clase devuelta, con el
    /// mismo dueño que [`anotar_retorno`] para un solo tipo. Una
    /// función anidada (sin símbolo de módulo) no emite nada, como hoy.
    /// Con `concretos` cada fila además se copia a la lista aparte
    /// de concretas (vuelta 3): son las clases que devuelve el
    /// cuerpo junto al tipo declarado, sin tocar `wrapped`.
    fn anotar_retornos_varios(
        &mut self,
        n: Node<'a>,
        nombre: &str,
        clase: &Option<Option<String>>,
        tipos: &[String],
        concretos: bool,
    ) {
        let emite = |yo: &mut Self, dueno: &str, tipo: &String| {
            yo.out.retorno(linea(n), nombre, dueno, tipo.clone());
            if concretos {
                if let Some(r) = yo.out.fn_returns.last() {
                    let r = r.clone();
                    yo.out.fn_returns_concretos.push(r);
                }
            }
        };
        match clase {
            Some(Some(dueno)) => {
                for tipo in tipos {
                    emite(self, dueno, tipo);
                }
            }
            Some(None) => {}
            None if self.cuerpos.is_empty() => {
                for tipo in tipos {
                    emite(self, "", tipo);
                }
            }
            None => {}
        }
    }

    fn anotar_campo_de(&mut self, dueno: &str, campo: &str, tipo: String) {
        let clave = (dueno.to_owned(), campo.to_owned());
        let declarada = declarable(&tipo).then(|| tipo.clone());
        self.campos_declarados.insert(clave.clone(), declarada);
        self.campos.insert(clave, Some(tipo));
    }

    /// Sin tipo escrito, vale lo que devuelven todos sus `return`.
    fn salir_funcion(&mut self, n: Node<'a>) {
        self.construcciones.pop();
        self.locales_declarados.pop();
        self.ambitos.cerrar();
        let Some(Cuerpo::Funcion(f)) = self.cuerpos.pop() else { return };
        let nombre = n.child_by_field_name("name").map(|x| self.texto(x)).unwrap_or("");
        let clase = match self.cuerpos.last() {
            Some(Cuerpo::Clase(c)) => Some(c.clone()),
            _ => None,
        };
        let decoradores = self.decoradores(n);
        // T-RUST-19HC vuelta 2: anotada con un solo tipo (`-> Pintor`)
        // pero el cuerpo devuelve de 1 a 8 clases concretas legibles:
        // esas filas viajan en la lista de concretas y la del declarado se reemite la
        // última, para que el grafo la siga leyendo como hasta hoy
        // (`valores` pisa con la última) y además sepa las concretas.
        // Solo donde `anotar_retorno` emite fila (método o módulo);
        // una anidada queda como hoy.
        let emite_filas = matches!(clase, Some(Some(_)))
            || (clase.is_none() && self.cuerpos.is_empty());
        if emite_filas
            && !f.genera
            && !f.confuso
            && !f.devueltos.is_empty()
            && f.devueltos.len() <= TOPE_VARIOS
            && decoradores_que_conservan(&decoradores)
            && !self.texto(n).trim_start().starts_with("async")
        {
            if let Some(declarada) = &f.declarada {
                self.anotar_retornos_varios(n, nombre, &clase, &f.devueltos, true);
                let mismo = n
                    .child_by_field_name("return_type")
                    .is_some_and(|t| receptor::nombra(self.texto(t), "Self"));
                self.anotar_retorno(
                    n,
                    nombre,
                    &clase,
                    &decoradores,
                    declarada.clone(),
                    mismo,
                );
                return;
            }
        }
        // T-RUST-19HC: todos los `return` con valor leídos como clase
        // del proyecto (2 a 8, sin decorador que cambie el retorno ni
        // `async`): una fila por clase. Si no, la regla de siempre.
        if !f.escrita
            && !f.confuso
            && (2..=TOPE_VARIOS).contains(&f.devueltos.len())
            && decoradores_que_conservan(&decoradores)
            && !self.texto(n).trim_start().starts_with("async")
        {
            self.anotar_retornos_varios(n, nombre, &clase, &f.devueltos, false);
            return;
        }
        let Visto::Tipo(tipo) = f.retorno else { return };
        if f.escrita || tipo == NADA {
            return;
        }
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
                .filter(|t| t != NADA && (marca == 0 || !empieza_contenedor(t)))
                .map(|t| format!("{}{t}", prefijo_marcas(marca)));
            // Una anotación de parámetro declara el local (T-RUST-19GC);
            // si no da un tipo defendible, queda invalidada.
            if p.child_by_field_name("type").is_some() {
                let texto = self.texto(nombre).to_owned();
                if let Some(mapa) = self.locales_declarados.last_mut() {
                    let declarada = tipo.clone().filter(|t| declarable(t));
                    mapa.insert(texto, declarada);
                }
            }
            self.ambitos
                .ligar(self.texto(nombre), tipo.map(|t| receptor::raiz(&t)));
        }
    }

    // ── Construcciones exactas (T-RUST-19GY devolución 2) ─────────────
    //
    // Un barrido previo por función clasifica cada ligadura local: solo
    // si TODAS construyen la misma clase escrita (`Base()`) la variable
    // queda como construcción exacta de esa clase; un parámetro, un
    // campo, un retorno ajeno o una mezcla la dejan como «puede
    // llegar», sin afirmar nada. Es el mismo criterio que liga
    // `expresion` al leer el receptor, contado de antemano para que una
    // reasignación posterior invalide también las llamadas de antes.

    /// La clase construida que `n` escribe (`Base()`, `modulo.Base()`),
    /// por su nombre pelado; `None` si no es una construcción escrita.
    fn ctor_de(&self, n: Node<'a>) -> Option<String> {
        let mut n = n;
        while n.kind() == "parenthesized_expression" {
            n = nombrados(n).into_iter().next()?;
        }
        if n.kind() == "assignment" {
            return n.child_by_field_name("right").and_then(|r| self.ctor_de(r));
        }
        if n.kind() != "call" {
            return None;
        }
        let funcion = n.child_by_field_name("function")?;
        let nombre = match funcion.kind() {
            "identifier" => self.texto(funcion),
            "attribute" => self.texto(funcion.child_by_field_name("attribute")?),
            _ => return None,
        };
        nombre.chars().next().is_some_and(char::is_uppercase).then(|| nombre.to_owned())
    }

    /// La clase construida de un iterable recorrido si el extractor ya
    /// puede leer su elemento: una lista/tupla de construcciones de la
    /// misma clase, o una comprensión cuyo cuerpo la construye.
    fn ctor_de_recorrido(&self, n: Node<'a>) -> Option<String> {
        let mut n = n;
        while n.kind() == "parenthesized_expression" {
            n = nombrados(n).into_iter().next()?;
        }
        match n.kind() {
            "list" | "set" | "tuple" => receptor::ctor_comun(nombrados(n), |x| self.ctor_de(x)),
            "list_comprehension" | "set_comprehension" | "generator_expression" => {
                n.child_by_field_name("body").and_then(|b| self.ctor_de(b))
            }
            _ => None,
        }
    }

    /// Barre el cuerpo de una función (sin entrar en funciones, clases
    /// ni lambdas anidadas) y clasifica cada ligadura local.
    fn escanear_construcciones(&mut self, ambito: Node<'a>) {
        let mut pila = vec![ambito];
        while let Some(n) = pila.pop() {
            match n.kind() {
                "function_definition" | "class_definition" => {
                    if let Some(nombre) = n.child_by_field_name("name") {
                        let nombre = self.texto(nombre).to_owned();
                        receptor::registrar_ctor(&mut self.construcciones, &nombre, None);
                    }
                    continue;
                }
                "lambda" => continue,
                "assignment" => {
                    let clase =
                        n.child_by_field_name("right").and_then(|r| self.ctor_de(r));
                    if let Some(izq) = n.child_by_field_name("left") {
                        if izq.kind() == "identifier" {
                            let nombre = self.texto(izq).to_owned();
                            receptor::registrar_ctor(&mut self.construcciones, &nombre, clase);
                        } else if !matches!(izq.kind(), "attribute" | "subscript") {
                            for nombre in receptor::nombres_patron(self.src, izq, &["identifier"]) {
                                receptor::registrar_ctor(&mut self.construcciones, &nombre, None);
                            }
                        }
                    }
                }
                "augmented_assignment" => {
                    if let Some(izq) = n.child_by_field_name("left") {
                        if izq.kind() == "identifier" {
                            let nombre = self.texto(izq).to_owned();
                            receptor::registrar_ctor(&mut self.construcciones, &nombre, None);
                        } else if !matches!(izq.kind(), "attribute" | "subscript") {
                            for nombre in receptor::nombres_patron(self.src, izq, &["identifier"]) {
                                receptor::registrar_ctor(&mut self.construcciones, &nombre, None);
                            }
                        }
                    }
                }
                "named_expression" => {
                    if let (Some(a), Some(v)) = (
                        n.child_by_field_name("name"),
                        n.child_by_field_name("value"),
                    ) {
                        let clase = self.ctor_de(v);
                        let nombre = self.texto(a).to_owned();
                        receptor::registrar_ctor(&mut self.construcciones, &nombre, clase);
                    }
                }
                "for_statement" | "for_in_clause" => {
                    if let (Some(a), Some(de)) = (
                        n.child_by_field_name("left"),
                        n.child_by_field_name("right"),
                    ) {
                        let clase = self.ctor_de_recorrido(de);
                        for nombre in receptor::nombres_patron(self.src, a, &["identifier"]) {
                            receptor::registrar_ctor(
                                &mut self.construcciones,
                                &nombre,
                                clase.clone(),
                            );
                        }
                    }
                }
                "import_statement" | "import_from_statement" => {
                    for (local, _) in self.leer_import(n) {
                        let local = local.to_owned();
                        receptor::registrar_ctor(&mut self.construcciones, &local, None);
                    }
                }
                "as_pattern" => {
                    if let Some(alias) = n.child_by_field_name("alias") {
                        for nombre in receptor::nombres_patron(self.src, alias, &["identifier"]) {
                            receptor::registrar_ctor(&mut self.construcciones, &nombre, None);
                        }
                    }
                }
                _ => {}
            }
            pila.extend(children_of(n));
        }
    }

    /// Siembra los parámetros de una definición como mezcla: un
    /// parámetro nunca es una construcción exacta.
    fn registrar_parametros_ctor(&mut self, n: Node<'a>) {
        let Some(params) = n.child_by_field_name("parameters") else { return };
        for p in nombrados(params) {
            let objetivo = if p.kind() == "identifier" {
                Some(p)
            } else {
                p.child_by_field_name("name")
                    .or_else(|| nombrados(p).into_iter().next())
            };
            if let Some(objetivo) = objetivo {
                for nombre in receptor::nombres_patron(self.src, objetivo, &["identifier"]) {
                    receptor::registrar_ctor(&mut self.construcciones, &nombre, None);
                }
            }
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
        let exact_construction = valor.kind() == "identifier"
            && receptor::construida_exacta(self.construcciones.last(), texto, &steps, true);
        self.out.deferred_receivers.push(DeferredReceiver {
            line: linea(n),
            method: self.texto(metodo).to_owned(),
            receiver: if texto.len() <= TEXTO_CORTO { texto.to_owned() } else { String::new() },
            steps,
            exact_construction,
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
