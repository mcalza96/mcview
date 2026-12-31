//! `x.m()`: de qué tipo es `x` y qué método es ese `m`, en un solo lugar.
//!
//! Los extractores escriben la misma cadena de pasos en todos los lenguajes
//! (`DeferredReceiver`). Aquí se recorre una vez, con todos los archivos a la
//! vista. Un lenguaje aporta solo [`Nombres`]: a qué símbolo lleva un nombre
//! escrito en un archivo. Un paso sin respuesta única deja el sitio como
//! estaba: no se afirma por el nombre solo.

use crate::{Graph, RsCtx, TsCtx};
use mcview_facts::{DeclField, DeferredReceiver, FileFacts, FnReturn, MethodOwner, ReceiverStep as Paso};
use std::cell::RefCell;
use std::sync::Mutex;
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Contenedor en un tipo escrito; ver `mcview-extract::receptor`.
const ELEMENTO: &str = "[]";
/// Marca de diccionario de Python (T-RUST-19GC), dos por diccionario.
const DICCIONARIO: &str = "{}";

/// La ruta sin marcas de contenedor del principio (`[]` o `{}`).
fn sin_contenedores(ruta: &str) -> &str {
    let mut resto = ruta;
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

/// Pone `n` contenedores de lista por fuera de la secuencia.
fn anteponer(contenedores: &mut Vec<u8>, n: usize) {
    if n == 0 {
        return;
    }
    let mut nuevos = vec![0u8; n];
    nuevos.extend(contenedores.drain(..));
    *contenedores = nuevos;
}

/// La secuencia de contenedores de una ruta escrita, de fuera adentro:
/// 0 lista (`[]`), 1 marca de diccionario (`{}`).
fn contenedores_de(ruta: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut resto = ruta;
    loop {
        if let Some(r) = resto.strip_prefix(ELEMENTO) {
            out.push(0);
            resto = r;
        } else if let Some(r) = resto.strip_prefix(DICCIONARIO) {
            out.push(1);
            resto = r;
        } else {
            return out;
        }
    }
}
const BASE: &str = "<base>";
const ABIERTO: &str = "<abierto>";
const RASGO: &str = "<rasgo>";
const LLAMADA: &str = "()";

/// Argumentos que no se saben: el alias al que llegue la ruta no se
/// sustituye por su definicion.
const SIN_SEGUIR: &str = "<?>";
const PROPIO: &str = "<propio>";
const TOPE_PASOS: usize = 8;
const TOPE_BASES: u8 = 6;
/// T-RUST-19GA: tope al linealizar una jerarquía para el orden C3.
const TOPE_ORDEN: usize = 64;
/// T-RUST-19GA devolución: marcador de una base que mcview no pudo
/// resolver (externa o desconocida) dentro del orden C3. Viaja en su
/// posición para que una búsqueda por `super()` se detenga ahí; las
/// demás búsquedas lo saltean sin encontrar nada (ningún método ni
/// campo cuelga de un id así). El \u{1} inicial no puede salir en un id.
const EXTERNA: &str = "\u{1}externa:";

fn es_externa_marcada(id: &str) -> bool {
    id.starts_with(EXTERNA)
}

/// La ruta de una base marcada, sin marcas ni parámetros.
fn cabeza_de_base(ruta: &str) -> &str {
    let sin = sin_contenedores(ruta);
    let hasta = sin.find(|c| c == '<' || c == '[').unwrap_or(sin.len());
    &sin[..hasta]
}

/// `true` si la ruta de la base es una de las que no aportan métodos
/// propios del usuario (`object`, `abc.ABC`, `typing.Generic`,
/// `typing.Protocol`), reconocida por su importación —la ruta ya
/// traducida al módulo—, no por el nombre suelto.
fn base_sin_metodos(ruta: &str) -> bool {
    matches!(
        cabeza_de_base(ruta),
        "builtins::object" | "abc::ABC" | "typing::Generic" | "typing::Protocol"
    )
}

fn marcador_externa(ruta: &str) -> String {
    format!("{EXTERNA}{}", cabeza_de_base(ruta))
}

/// T-RUST-19GA tercera vuelta: ruta de una base que no es un nombre
/// (`class M(make())`), tal como la escribe el extractor de Python.
/// En el orden C3 ocupa su posición como una base desconocida más,
/// con una marca propia por clase y posición.
const DESCONOCIDA: &str = "<desconocida>";

/// T-RUST-19GA tercera vuelta: el id de una clase que no es de nivel
/// de módulo, escrita por el extractor como `nombre@línea`. La
/// identidad es archivo + línea + nombre (el símbolo mismo), nunca
/// el nombre pelado, que varios ámbitos pueden repetir.
fn dueno_anidado(g: &Graph, rel: &str, dueno: &str) -> Option<String> {
    let (nombre, linea) = dueno.rsplit_once('@')?;
    if nombre.is_empty() || !linea.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let nombre = nombre.rsplit("::").next().unwrap_or(nombre);
    let sid = format!("{rel}:{linea}:{nombre}");
    let simbolo = g.symbols.get(&sid)?;
    (simbolo.kind == "class").then_some(sid)
}

/// Lo único propio de cada lenguaje.
pub(crate) trait Nombres {
    /// El símbolo de nivel de módulo que `nombre` nombra visto desde `rel`;
    /// `modulo` es la ruta escrita, o `""`. `None` si no hay uno solo. Una
    /// variable de módulo que no es símbolo tiene un id propio, que solo
    /// sirve de clave.
    fn buscar(&self, g: &Graph, rel: &str, modulo: &str, nombre: &str) -> Option<String>;

    /// `true` si `modulo::nombre` es con certeza de fuera del proyecto.
    fn es_externo(&self, g: &Graph, rel: &str, modulo: &str, nombre: &str) -> bool;

    /// T-RUST-19FZ: `true` si el simbolo es un alias de tipo
    /// (`type X = …`): su `<base>` es su definicion y se sigue.
    fn es_alias_de_tipo(&self, _g: &Graph, _id: &str) -> bool {
        false
    }

    /// T-RUST-19FZ: la misma `ruta` escrita sin depender de `rel` (con los
    /// renombrados de su paquete ya traducidos), para poder leerla desde
    /// otro archivo; `None` si solo significa algo en `rel`.
    fn sin_contexto(&self, _rel: &str, ruta: &str) -> Option<String> {
        Some(ruta.to_owned())
    }

    /// Qué hace un método de la biblioteca del lenguaje que el proyecto no
    /// declara: cuántos contenedores abre (`unwrap` uno, `clone` ninguno).
    /// `None`: no se sabe qué devuelve.
    fn de_biblioteca(&self, _metodo: &str, _marcas: usize) -> Option<usize> {
        None
    }

    /// T-RUST-19GC: cuántos contenedores abre `metodo` según la
    /// secuencia conocida (`0` lista, `1` marca de diccionario), cuando
    /// el total de marcas no basta para saberlo. `None`: vale
    /// `de_biblioteca` con el total, como hasta hoy.
    fn abre_contenedor(&self, _metodo: &str, _contenedores: &[u8]) -> Option<usize> {
        None
    }

    /// `true` si un tipo cumple una interfaz por tener sus métodos, sin
    /// decirlo, y nunca recibe los de quien lo contiene. Entonces lo que un
    /// tipo conocido no declara no es de ningún otro tipo del proyecto.
    fn cumple_por_forma(&self) -> bool {
        false
    }

    /// `false` si lo que declara `archivo` no se compila junto a `rel`.
    fn a_la_vista(&self, _rel: &str, _archivo: &str) -> bool {
        true
    }

    /// El archivo donde buscar los miembros de `id`, si es un módulo usado
    /// como objeto.
    fn modulo_de<'b>(&self, _id: &'b str) -> Option<&'b str> {
        None
    }

    /// T-RUST-19GA: los miembros heredados se buscan en el orden C3
    /// del lenguaje (Python) y no en profundidad por la primera base.
    fn orden_c3(&self) -> bool {
        false
    }
}

/// Lo que un archivo cuenta de sus tipos: en los hechos de siempre, o en los
/// comunes si el lenguaje ya usaba aquellos para otra cosa.
struct Hechos<'a> {
    campos: &'a [DeclField],
    retornos: &'a [FnReturn],
    /// T-RUST-19HC vuelta 3: copia de las filas concretas de
    /// `retornos` (solo las trae `types`), lista aparte.
    concretos: &'a [FnReturn],
    metodos: &'a [MethodOwner],
    receptores: &'a [DeferredReceiver],
}

fn hechos_de(f: &FileFacts) -> Hechos<'_> {
    if f.types.is_empty() {
        return Hechos {
            campos: &f.decl_fields,
            retornos: &f.fn_returns,
            concretos: &[],
            metodos: &f.method_owners,
            receptores: &f.deferred_receivers,
        };
    }
    Hechos {
        campos: &f.types.decl_fields,
        retornos: &f.types.fn_returns,
        concretos: &f.types.fn_returns_concretos,
        metodos: &f.types.method_owners,
        receptores: &f.types.deferred_receivers,
    }
}

/// Un tipo tal como se escribió, y dónde.
#[derive(Clone, PartialEq)]
struct Escrito {
    rel: String,
    ruta: String,
}

/// Un tipo ya encontrado: su símbolo y en cuántos contenedores va.
#[derive(Clone)]
struct Tipo {
    /// `None`: un tipo de fuera del proyecto.
    id: Option<String>,
    marcas: usize,
    /// T-RUST-19GC: la secuencia de contenedores (0 lista, 1 dict), de
    /// fuera adentro, en paralelo a `marcas` cuando se conoce. Los
    /// demás lenguajes no la miran: su regla sigue siendo el total.
    contenedores: Vec<u8>,
    /// T-RUST-19FZ devolución 2: si este tipo se obtuvo siguiendo la
    /// definición de un alias, el tipo tal como se escribió (el alias
    /// mismo, con las marcas de fuera). Lo nuevo solo agrega: si el
    /// seguido no encuentra el método, manda lo que daba main con el
    /// nombre escrito, y un método o `impl` propio del alias gana a
    /// lo que hay detrás de él.
    escrito: Option<Box<Tipo>>,
    /// T-RUST-19GA: «después de esta clase» de un `super()`: el método
    /// no se busca en `id` mismo, sino tras ese dueño en el orden de
    /// la clase que corre (o en el de sus herederas, si es mezcla).
    tras_super: Option<String>,
    /// T-RUST-19GG: los elementos escritos de una tupla (`(A, B)` de una
    /// firma o de un campo), cada uno con el archivo que lo escribió.
    /// `Some` solo en ese tipo sin `id`: el paso de campo numérico elige
    /// el elemento, como el campo `i` de un tipo tupla.
    elementos: Option<Vec<Escrito>>,
}

impl Tipo {
    /// El símbolo, si es un tipo propio fuera de todo contenedor.
    fn propio(&self) -> Option<&str> {
        self.id.as_deref().filter(|_| self.marcas == 0)
    }

    /// ¿Es algo de fuera, sin contenedor?
    fn ajeno(&self) -> bool {
        self.id.is_none() && self.marcas == 0
    }

    /// Un tipo de fuera sin contenedor: lo que sale de un `super()`
    /// que esta vía no resuelve, para que ningún otro pase lo afirme.
    fn de_fuera() -> Tipo {
        Tipo {
            id: None,
            marcas: 0,
            contenedores: Vec::new(),
            escrito: None,
            tras_super: None,
            elementos: None,
        }
    }

    /// El archivo, si es un módulo usado como objeto.
    fn en_modulo(&self, nombres: &dyn Nombres) -> Option<&str> {
        nombres.modulo_de(self.propio()?)
    }

    /// Suma marcas a este tipo y, en paralelo, a lo escrito del que
    /// viene: un contenedor de fuera envuelve a los dos por igual.
    fn sumar_marcas(&mut self, n: usize) {
        self.marcas += n;
        anteponer(&mut self.contenedores, n);
        let mut actual = self.escrito.as_deref_mut();
        while let Some(e) = actual {
            e.marcas += n;
            anteponer(&mut e.contenedores, n);
            actual = e.escrito.as_deref_mut();
        }
    }
}

/// T-RUST-19FZ: parte un tipo escrito con argumentos
/// (`cabeza<arg1,arg2>`; los argumentos pueden anidar) en su cabeza
/// y sus argumentos tal como se escribieron. Sin `<`, la cabeza es
/// todo y no hay argumentos. Los argumentos son cortes del texto
/// (sin asignar por argumento); partirlos solo hace falta cuando
/// lo encontrado es un alias con parámetros.
fn partir_generico<'a>(ruta: &'a str) -> (&'a str, Vec<&'a str>) {
    let Some(inicio) = ruta.find('<') else {
        return (ruta, Vec::new());
    };
    if !ruta.ends_with('>') {
        return (ruta, Vec::new());
    }
    let dentro = &ruta[inicio + 1..ruta.len() - 1];
    let mut args: Vec<&'a str> = Vec::new();
    let mut profundidad = 0i32;
    let mut desde = 0usize;
    for (i, c) in dentro.char_indices() {
        match c {
            '<' => profundidad += 1,
            '>' => profundidad -= 1,
            ',' if profundidad == 0 => {
                args.push(&dentro[desde..i]);
                desde = i + 1;
            }
            _ => {}
        }
    }
    if desde < dentro.len() || !dentro.is_empty() {
        args.push(&dentro[desde..]);
    }
    (&ruta[..inicio], args)
}

/// T-RUST-19GG: parte una tupla escrita (`(elem1,elem2)`, como la
/// codifica el extractor en `tipo`) en sus elementos tal como se
/// escribieron. Las comas dentro de `()`, `[]` o `<>` no separan.
/// `None` si no es una tupla con al menos un elemento.
fn partir_tupla(ruta: &str) -> Option<Vec<&str>> {
    let dentro = ruta.strip_prefix('(')?.strip_suffix(')')?;
    if dentro.trim().is_empty() {
        return None;
    }
    let mut elems = Vec::new();
    let mut profundidad = 0i32;
    let mut desde = 0usize;
    for (i, c) in dentro.char_indices() {
        match c {
            '(' | '[' | '<' => profundidad += 1,
            ')' | ']' | '>' => profundidad -= 1,
            ',' if profundidad == 0 => {
                elems.push(dentro[desde..i].trim());
                desde = i + 1;
            }
            _ => {}
        }
    }
    if profundidad != 0 {
        return None;
    }
    elems.push(dentro[desde..].trim());
    elems.iter().all(|e| !e.is_empty()).then_some(elems)
}

/// Solo la cabeza de un tipo con argumentos, sin partir nada más:
/// es lo único que se necesita cuando lo encontrado no es un alias.
fn cabeza_de(ruta: &str) -> &str {
    match ruta.find('<') {
        Some(inicio) if ruta.ends_with('>') => &ruta[..inicio],
        _ => ruta,
    }
}

/// T-RUST-19FZ: `ruta` (con sus argumentos) lista para leerse desde otro
/// archivo. Lo que solo vale en `rel` (un comodin) queda como `?`, que no
/// nombra nada.
fn fijar_ruta(nombres: &dyn Nombres, rel: &str, ruta: &str) -> String {
    let sin = ruta.trim_start_matches(ELEMENTO);
    let prefijo = &ruta[..ruta.len() - sin.len()];
    let (cabeza, args) = partir_generico(sin);
    let Some(cabeza) = nombres.sin_contexto(rel, cabeza) else { return "?".to_owned() };
    if args.is_empty() {
        return format!("{prefijo}{cabeza}");
    }
    let args: Vec<String> = args.iter().map(|a| fijar_ruta(nombres, rel, a)).collect();
    format!("{prefijo}{cabeza}<{}>", args.join(","))
}

/// T-RUST-19FZ (F2): los parametros de una `<base>` de alias, en
/// orden de primera aparicion. El extractor los marca con `$`
/// (`$T`), que no puede salir en un identificador de Rust: un tipo
/// concreto pelado (en el paquete raiz viaja sin calificar) nunca se
/// confunde con un parametro por comparar nombres.
fn parametros_en_base(ruta: &str) -> Vec<String> {
    // Sin `$` no hay parámetro marcado (y un identificador de Rust
    // no lleva `$`): no se recorre ni se asigna nada.
    if !ruta.contains('$') {
        return Vec::new();
    }
    fn recolectar(ruta: &str, out: &mut Vec<String>) {
        let sin = ruta.trim_start_matches(ELEMENTO);
        let (cabeza, args) = partir_generico(sin);
        if cabeza.starts_with('$') {
            if !out.iter().any(|p| p == cabeza) {
                out.push(cabeza.to_owned());
            }
        }
        for a in &args {
            recolectar(a, out);
        }
    }
    let mut out = Vec::new();
    recolectar(ruta, &mut out);
    out
}

/// T-RUST-19FZ: sustituye los parametros de una `<base>` por los
/// argumentos escritos, conservando las marcas `[]` de cada nivel.
fn sustituir_en_base(ruta: &str, mapa: &[(String, String)]) -> String {
    let marcas = (ruta.len() - ruta.trim_start_matches(ELEMENTO).len()) / ELEMENTO.len();
    let prefijo = ELEMENTO.repeat(marcas);
    let sin = ruta.trim_start_matches(ELEMENTO);
    let (cabeza, args) = partir_generico(sin);
    // Los parámetros son uno o dos: buscar en la lista es más barato
    // que armar un mapa por cada alias seguido.
    let valor_de = |nombre: &str| mapa.iter().find(|(k, _)| k == nombre).map(|(_, v)| v);
    if !args.is_empty() {
        if cabeza.starts_with('$') {
            if let Some(arg) = valor_de(cabeza) {
                return format!("{prefijo}{arg}");
            }
        }
        let dentro: Vec<String> = args.iter().map(|a| sustituir_en_base(a, mapa)).collect();
        return format!("{prefijo}{cabeza}<{}>", dentro.join(","));
    }
    if sin.starts_with('$') {
        if let Some(arg) = valor_de(sin) {
            return format!("{prefijo}{arg}");
        }
    }
    ruta.to_owned()
}

/// Lo que declara el proyecto, por símbolo.
#[derive(Default)]
pub(crate) struct Declarado {
    campos: HashMap<String, HashMap<String, Escrito>>,
    bases: HashMap<String, Vec<Escrito>>,
    metodos: HashMap<String, HashMap<String, Vec<String>>>,
    /// T-RUST-19GB enmienda 1: índice inverso de `metodos`
    /// (método → dueño) solo para nombrar al dueño en la prueba
    /// del enlace. No lo lee ninguna decisión: en Python los
    /// dueños viajan en `types.method_owners` y no llegan a
    /// `Graph::dueno`, así que sin este índice la herencia
    /// Python no se podría afirmar (y poblar `dueno` sí podría
    /// mover reglas que miran ese mapa).
    dueno_de_metodo: HashMap<String, String>,
    /// Tipos cuyos métodos pone otro (una interfaz): que no tengan uno no
    /// dice nada.
    abiertos: BTreeSet<String>,
    rasgos: BTreeSet<String>,
    /// Lo que devuelve una función o el tipo de una variable de módulo.
    valores: HashMap<String, Escrito>,
    /// T-RUST-19HC: por `sid` de símbolo (archivo:línea:nombre, con
    /// dueño si es método — nunca por nombre pelado), los tipos que
    /// devuelve una fábrica de varias clases de Python, en orden de
    /// fila y sin repetir. Dos homónimos en módulos distintos tienen
    /// `sid` distintos y jamás se mezclan aquí. Los demás lenguajes
    /// no llenan este mapa: su lectura sigue siendo la de `valores`.
    valores_varios: HashMap<String, Vec<Escrito>>,
    /// T-RUST-19HC vuelta 2: por `sid`, las filas de la lista
    /// aparte de concretas: las clases que el cuerpo de una
    /// función anotada con un solo tipo devuelve de verdad. La fila
    /// del declarado sigue en `valores` (la última) como siempre.
    concretos: HashMap<String, Vec<Escrito>>,
    /// Los tipos que heredan directamente de cada uno.
    hijos: HashMap<String, Vec<String>>,
    /// T-RUST-19GY devolución 1: id de tipo → ids de sus bases
    /// directas del proyecto, ya resueltas con `encontrar` al juntar
    /// (las declaradas con la marca `<base>`: clases de Python,
    /// `extends`/interfaces de TypeScript, el trait de cada
    /// `impl Trait for Tipo` y los supertraits de Rust, los tipos
    /// incrustados de Go). Solo ids encontrados: nada externo ni
    /// marcado entra. Es la herencia real, nunca una mención.
    bases_directas: BTreeMap<String, BTreeSet<String>>,
    /// T-RUST-19GA: orden C3 de cada clase, calculado una vez al
    /// juntar. `None`: el orden no existe (jerarquía inválida o ciclo).
    orden: HashMap<String, Option<Vec<String>>>,
    /// T-RUST-19GA: distancia mínima en bases de cada clase a los
    /// ancestros de su orden, con el mismo tope de la subida de hoy.
    distancia: HashMap<String, HashMap<String, u8>>,
    /// Los tipos que tienen todos los métodos de cada interfaz.
    cumplen: HashMap<String, Vec<String>>,
    /// T-RUST-19FZ devolución 2 (costo): alias de tipo sin parámetros
    /// → lo que da seguir su definición, resuelto una sola vez al
    /// juntar en vez de en cada consulta que lo nombra. `None`: sin
    /// un único seguido (manda lo escrito, como siempre).
    alias_concreto: HashMap<String, Option<Tipo>>,
}

/// El destino de un sitio: los métodos y el tipo que los decidió.
pub(crate) struct Destino {
    /// Texto del receptor, para distinguir dos llamadas en la misma línea.
    pub receptor: String,
    /// Vacío: el tipo se conoce y ese nombre no es un método del proyecto
    /// (es un campo, o el tipo es de fuera).
    pub metodos: Vec<String>,
    pub tipo: String,
    pub origen: &'static str,
    /// T-RUST-19GB enmienda 1: prueba del enlace que la decisión ya vio
    /// (formato en `CallSite::proof`); `None` si la etiqueta y el tipo
    /// bastan o no hay nada mejor que afirmar sin inventar.
    pub prueba: Option<String>,
    /// T-RUST-19GY devolución 2: el receptor salió solo de
    /// construcciones escritas de esta misma clase; no despacha a
    /// ninguna subclase. Solo `--orient` lo lee, vía `CallSite`.
    pub exact_construction: bool,
    /// T-RUST-19HC: `sid` de la fábrica de varias clases de la que
    /// sale el receptor (solo Python); `None` en todo lo demás. Con
    /// él la arista nunca es firme y la prueba es `fab|<sid>`.
    pub fabrica: Option<String>,
}

/// Destinos de un archivo por `(línea, método)`.
pub(crate) type Destinos = HashMap<(i64, String), Vec<Destino>>;

/// T-RUST-19GA devolución: qué pasa al recorrer un orden tras un
/// `super()`: hay un acierto, una base externa o desconocida se cruza
/// antes del acierto (duda: no se afirma nada), o no hay nada.
enum Escaneo<T> {
    Hallado(T),
    Bloqueado,
    Nada,
}

/// T-RUST-19GA: resultado de linealizar una clase.
enum Lin {
    Bien(Vec<String>),
    /// El orden no existe: jerarquía inválida o ciclo.
    Mala,
    /// Se superó el tope de profundidad (no se memoriza el corte).
    Tope,
}

/// T-RUST-19GA: fusión C3 de `seqs` (sin la clase misma).
fn fusionar(mut seqs: Vec<Vec<String>>) -> Option<Vec<String>> {
    let mut out = Vec::new();
    loop {
        let mut cand: Option<String> = None;
        'busca: for seq in seqs.iter() {
            let Some(cabeza) = seq.first() else { continue };
            // Buena cabeza: no está en el tail de ninguna secuencia.
            let bloqueado =
                seqs.iter().any(|s| s.iter().skip(1).any(|x| x == cabeza));
            if !bloqueado {
                cand = Some(cabeza.clone());
                break 'busca;
            }
        }
        let Some(c) = cand else {
            return seqs.iter().all(|s| s.is_empty()).then_some(out);
        };
        for seq in seqs.iter_mut() {
            if seq.first() == Some(&c) {
                seq.remove(0);
            }
        }
        out.push(c);
    }
}

/// T-RUST-19GA: orden C3 de `id` sobre las bases ya resueltas.
fn linealizar(
    id: &str,
    bases_id: &HashMap<String, Vec<String>>,
    memo: &mut HashMap<String, Option<Vec<String>>>,
    pila: &mut Vec<String>,
) -> Lin {
    if let Some(o) = memo.get(id) {
        return match o {
            Some(v) => Lin::Bien(v.clone()),
            None => Lin::Mala,
        };
    }
    if pila.iter().any(|p| p == id) {
        return Lin::Mala;
    }
    if pila.len() >= TOPE_ORDEN {
        return Lin::Tope;
    }
    pila.push(id.to_owned());
    let bases = bases_id.get(id).cloned().unwrap_or_default();
    let mut seqs = Vec::new();
    let mut falla: Option<Lin> = None;
    for b in &bases {
        match linealizar(b, bases_id, memo, pila) {
            Lin::Bien(m) => seqs.push(m),
            f => {
                falla = Some(f);
                break;
            }
        }
    }
    pila.pop();
    if let Some(f) = falla {
        if matches!(f, Lin::Mala) {
            memo.insert(id.to_owned(), None);
        }
        return f;
    }
    seqs.push(bases);
    match fusionar(seqs) {
        Some(resto) => {
            let mut full = vec![id.to_owned()];
            full.extend(resto);
            memo.insert(id.to_owned(), Some(full.clone()));
            Lin::Bien(full)
        }
        None => {
            memo.insert(id.to_owned(), None);
            Lin::Mala
        }
    }
}

/// T-RUST-19GA: el orden de cada clase se calcula una vez, al juntar.
fn calcular_ordenes(
    bases_id: &HashMap<String, Vec<String>>,
) -> HashMap<String, Option<Vec<String>>> {
    let mut ids: Vec<&String> = bases_id.keys().collect();
    for v in bases_id.values() {
        ids.extend(v.iter());
    }
    ids.sort();
    ids.dedup();
    let mut memo: HashMap<String, Option<Vec<String>>> = HashMap::new();
    for id in &ids {
        if memo.contains_key(id.as_str()) {
            continue;
        }
        let mut pila = Vec::new();
        if let Lin::Tope = linealizar(id, bases_id, &mut memo, &mut pila) {
            memo.insert((*id).clone(), None);
        }
        memo.entry((*id).clone()).or_insert(None);
    }
    memo
}

/// T-RUST-19GA: distancia mínima en bases dentro del tope de la
/// subida de hoy, por clase y solo para los ancestros de su orden.
fn calcular_distancias(
    bases_id: &HashMap<String, Vec<String>>,
    orden: &HashMap<String, Option<Vec<String>>>,
) -> HashMap<String, HashMap<String, u8>> {
    let mut out: HashMap<String, HashMap<String, u8>> = HashMap::new();
    for (id, o) in orden.iter().filter_map(|(k, v)| v.as_ref().map(|x| (k, x))) {
        let mut dist: HashMap<String, u8> = HashMap::from([(id.clone(), 0)]);
        let mut frontera = vec![id.clone()];
        for nivel in 1..=TOPE_BASES {
            let mut siguiente = Vec::new();
            for actual in &frontera {
                for b in bases_id.get(actual).into_iter().flatten() {
                    if dist.insert(b.clone(), nivel).is_none() {
                        siguiente.push(b.clone());
                    }
                }
            }
            if siguiente.is_empty() {
                break;
            }
            frontera = siguiente;
        }
        dist.retain(|k, _| o.contains(k));
        out.insert(id.clone(), dist);
    }
    out
}

/// T-RUST-19HC: qué hay con los retornos repetidos de un `sid`.
enum EstadoVarios {
    /// Sin filas repetidas (o una sola que no es alias): manda
    /// `valores`, como siempre.
    No,
    /// Clases candidatas ya resueltas y el tipo declarado si el
    /// cuerpo devolvió concretas en su lista aparte junto a él:
    /// `Some` deja que el camino de un solo tipo siga leyendo
    /// `valores`; `None` es fábrica pura/anotada/alias, sin único.
    Si(Vec<Tipo>, Option<Tipo>),
    /// Varias filas sin concretas no forman una fábrica legible
    /// (tipo que no resuelve, que no es clase, contenedor o
    /// repetido): sin destino, como hasta hoy cuando el extractor
    /// no emitía nada. Una sola fila nunca llega aquí (vuelta 3).
    Mal,
}

impl Declarado {
    /// T-RUST-19HC: las clases de la fábrica del `sid`, si la hay y
    /// es legible entera, con su declarado si lo tiene. La clave es
    /// el `sid` exacto: dos funciones con el mismo nombre en módulos
    /// distintos nunca comparten entrada. Una fila puede ser un
    /// alias de unión (`Alguno`) o una fábrica (`f()`): se expande
    /// una capa, con el tope que baja.
    fn varios_de(
        &self,
        g: &Graph,
        nombres: &dyn Nombres,
        id: &str,
        tope: u8,
    ) -> EstadoVarios {
        let marcados = self.concretos.get(id).filter(|v| !v.is_empty());
        let filas = self.valores_varios.get(id).filter(|v| !v.is_empty());
        let Some(filas) = filas.or(marcados) else {
            return EstadoVarios::No;
        };
        // Con concretas, una candidata ilegible deja el declarado
        // como hoy (`No`); sin ellas, una fábrica de varias filas
        // ilegible no tiene destino (`Mal`), como hoy.
        let mal =
            || if marcados.is_some() { EstadoVarios::No } else { EstadoVarios::Mal };
        // Cada entrada gasta un nivel: un alias que se nombra a sí mismo
        // (`Alguno = Alguno | Rojo`) termina aquí.
        let Some(tope) = tope.checked_sub(1) else {
            return if filas.len() == 1 { EstadoVarios::No } else { mal() };
        };
        // `Some(tipos)`: la fila nombra un alias/fábrica y se expande.
        // `Err(())`: lo nombra pero no se lee. `None`: fila ordinaria.
        let expande = |escrito: &Escrito, tope: u8| -> Result<Option<Vec<Tipo>>, ()> {
            let cabeza = cabeza_de(sin_contenedores(&escrito.ruta));
            let (modulo, nombre) = cabeza.rsplit_once("::").unwrap_or(("", cabeza));
            let (nombre, llamada) = match nombre.strip_suffix(LLAMADA) {
                Some(n) => (n, true),
                None => (nombre, false),
            };
            let Some(sid) = nombres
                .buscar(g, &escrito.rel, modulo, nombre)
                .filter(|sid| llamada || !g.symbols.contains_key(sid))
            else {
                return Ok(None);
            };
            match self.varios_de(g, nombres, &sid, tope) {
                EstadoVarios::Si(tipos, None) => Ok(Some(tipos)),
                EstadoVarios::Si(_, Some(_)) | EstadoVarios::Mal => Err(()),
                EstadoVarios::No => Ok(None),
            }
        };
        // Una clase del proyecto sin marcas ni repetida entra;
        // si no, `Err`. `repetida_ok`: al sumar el declarado, una
        // clase ya entre las concretas no es duda, solo no suma.
        let clase_ok = |g: &Graph, tipo: &Tipo| -> Option<String> {
            let cid = tipo.id.as_deref()?;
            (tipo.marcas == 0
                && tipo.elementos.is_none()
                && tipo.tras_super.is_none()
                && g.symbols.get(cid).is_some_and(|s| s.kind == "class"))
            .then(|| cid.to_owned())
        };
        // Vuelta 3: una sola fila sin concretas es una fila
        // ordinaria de hoy (una clase, un contenedor
        // `->{}{}Base`, el `<propio>` de un `-> Self`, una tupla,
        // un externo): nunca es fábrica por no caber en
        // `clase_ok`. Solo si nombra un alias o una fábrica que
        // se expande a 2+ clases legibles es fábrica sin único.
        if marcados.is_none() && filas.len() == 1 {
            return match expande(&filas[0], tope) {
                Ok(Some(tipos)) if tipos.len() >= 2 => EstadoVarios::Si(tipos, None),
                _ => EstadoVarios::No,
            };
        }
        if marcados.is_some_and(|m| m.len() > 8) {
            return EstadoVarios::No;
        }
        if marcados.is_none() && filas.len() > 8 {
            return mal();
        }
        let mut candidatos: Vec<Tipo> = Vec::new();
        let mut vistos: BTreeSet<String> = BTreeSet::new();
        for escrito in marcados.unwrap_or(filas) {
            let tipos = match expande(escrito, tope) {
                Ok(Some(tipos)) => tipos,
                Ok(None) => match self.encontrar_hasta(g, nombres, escrito, tope) {
                    Some(t) => vec![t],
                    None => return mal(),
                },
                Err(()) => return mal(),
            };
            for tipo in tipos {
                let Some(cid) = clase_ok(g, &tipo) else {
                    return mal();
                };
                if !vistos.insert(cid) {
                    return mal();
                }
                candidatos.push(tipo);
            }
            if candidatos.len() > 8 {
                return mal();
            }
        }
        // El declarado (vuelta 2): su fila es la de `valores` salvo
        // que el posproceso de `juntar` la haya borrado (fábrica sin
        // tipo único tras expandir el alias); entonces es la fila
        // que no es concreta entre las de este `sid`. Si es un alias, sus
        // clases se suman a las candidatas y no hay tipo único; si
        // es una clase, viaja aparte.
        let mut declarado = None;
        if let Some(marcados) = marcados {
            let escrito = self
                .valores
                .get(id)
                .cloned()
                .or_else(|| {
                    filas
                        .iter()
                        .find(|e| {
                            !marcados
                                .iter()
                                .any(|m| m.rel == e.rel && m.ruta == e.ruta)
                        })
                        .cloned()
                })
                .or_else(|| marcados.first().cloned());
            let Some(escrito) = escrito else {
                return mal();
            };
            match expande(&escrito, tope) {
                Ok(Some(tipos)) => {
                    for tipo in tipos {
                        let Some(cid) = clase_ok(g, &tipo) else {
                            return mal();
                        };
                        if vistos.insert(cid) {
                            candidatos.push(tipo);
                        }
                    }
                    if candidatos.len() > 8 {
                        return mal();
                    }
                }
                Ok(None) => {
                    // Sin clase declarada legible no hay declarado
                    // que guardar: como hoy, manda `valores`.
                    let Some(tipo) = self.encontrar_hasta(g, nombres, &escrito, tope) else {
                        return mal();
                    };
                    if clase_ok(g, &tipo).is_none() {
                        return mal();
                    }
                    declarado = Some(tipo);
                }
                Err(()) => return mal(),
            }
        }
        if marcados.is_none() && candidatos.len() < 2 {
            return EstadoVarios::No;
        }
        EstadoVarios::Si(candidatos, declarado)
    }

    pub(crate) fn juntar(
        g: &Graph,
        hechos: &BTreeMap<String, FileFacts>,
        nombres: &dyn Nombres,
        es_del_lenguaje: &dyn Fn(&str) -> bool,
    ) -> Self {
        let mut out = Declarado::default();
        for (rel, f) in hechos.iter().filter(|(rel, _)| es_del_lenguaje(rel)) {
            // Muchas filas seguidas comparten dueño.
            let mut memo: HashMap<&str, Option<String>> = HashMap::new();
            let de = |dueno: &str| {
                // Un dueño con argumentos (`Tipo<Marca>`) es el tipo
                // de su cabeza, como en main: partir por el último
                // `::` dejaba el nombre en el argumento.
                let dueno = dueno.split('<').next().unwrap_or(dueno);
                // T-RUST-19GA tercera vuelta: una clase definida
                // dentro de una función u otro ámbito sin símbolo de
                // nivel de módulo llega como `nombre@línea`: es ese
                // símbolo del archivo, y participa como cualquier
                // otra clase al calcular órdenes e hijos.
                if nombres.orden_c3() {
                    if let Some(id) = dueno_anidado(g, rel, dueno) {
                        return Some(id);
                    }
                }
                let (modulo, nombre) = dueno.rsplit_once("::").unwrap_or(("", dueno));
                nombres.buscar(g, rel, modulo, nombre)
            };
            let f = hechos_de(f);
            let mut dueno_de = |dueno| memo.entry(dueno).or_insert_with(|| de(dueno)).clone();
            for d in f.campos {
                let Some(id) = dueno_de(d.owner.as_str()) else { continue };
                let tipo = Escrito { rel: rel.clone(), ruta: d.type_path.clone() };
                if d.variant == ABIERTO {
                    out.abiertos.insert(id);
                } else if d.variant == RASGO {
                    out.rasgos.insert(id);
                } else if d.variant == BASE {
                    out.bases.entry(id).or_default().push(tipo);
                } else {
                    out.campos.entry(id).or_default().insert(d.field.clone(), tipo);
                }
            }
            for m in f.metodos {
                let Some(id) = dueno_de(m.owner.as_str()) else { continue };
                let sid = format!("{rel}:{}:{}", m.line, m.name);
                if g.symbols.contains_key(&sid) {
                    out.dueno_de_metodo.insert(sid.clone(), id.clone());
                    out.metodos
                        .entry(id)
                        .or_default()
                        .entry(m.name.clone())
                        .or_default()
                        .push(sid);
                }
            }
            let mut lineas: HashMap<String, u32> = HashMap::new();
            for r in f.retornos {
                let sid = format!("{rel}:{}:{}", r.line, r.name);
                let id = if r.owner.is_empty() && !g.symbols.contains_key(&sid) {
                    dueno_de(r.name.as_str())
                } else {
                    Some(sid)
                };
                if let Some(id) = id {
                    // T-RUST-19HC: en Python las filas repetidas del
                    // mismo `sid` son los retornos de una fábrica; se
                    // conservan todas (sin repetir ruta) para que
                    // `varios_de` decida. `valores` sigue pisando como
                    // siempre; los guardas en `valor`, `miembro` y
                    // `encontrar_hasta` no lo leen para una fábrica
                    // sin tipo único (con declarado, vuelta 2, sí).
                    if rel.ends_with(".py") {
                        let lista = out.valores_varios.entry(id.clone()).or_default();
                        // Otra línea es otra definición (`@overload`,
                        // redefinida): manda la última, como `valores`.
                        if lineas.insert(id.clone(), r.line).is_some_and(|l| l != r.line) {
                            lista.clear();
                        }
                        if !lista.iter().any(|e| e.ruta == r.type_path) {
                            lista.push(Escrito {
                                rel: rel.clone(),
                                ruta: r.type_path.clone(),
                            });
                        }
                    }
                    out.valores.insert(
                        id,
                        Escrito { rel: rel.clone(), ruta: r.type_path.clone() },
                    );
                }
            }
            // Vuelta 3: las concretas viajan en su lista aparte
            // (`fn_returns_concretos`), nunca marcadas en la fila.
            for r in f.concretos {
                let sid = format!("{rel}:{}:{}", r.line, r.name);
                let id = if r.owner.is_empty() && !g.symbols.contains_key(&sid) {
                    dueno_de(r.name.as_str())
                } else {
                    Some(sid)
                };
                if let Some(id) = id {
                    let lista = out.concretos.entry(id).or_default();
                    if !lista.iter().any(|e| e.ruta == r.type_path) {
                        lista.push(Escrito {
                            rel: rel.clone(),
                            ruta: r.type_path.clone(),
                        });
                    }
                }
            }
        }
        // T-RUST-19HC vuelta 2: una fábrica sin tipo único no deja
        // fila en `valores` (pisaría su última clase cada vez que
        // `paso` la lee tal cual en `main`); con declarado sí, y es
        // la del declarado porque el extractor la reemite la última.
        let sids_fabrica: Vec<String> = out.valores_varios.keys().cloned().collect();
        for sid in &sids_fabrica {
            if matches!(
                out.varios_de(g, nombres, sid, TOPE_BASES),
                EstadoVarios::Mal | EstadoVarios::Si(_, None)
            ) {
                out.valores.remove(sid);
            }
        }
        // Alias concretos: se siguen una vez, no por consulta.
        let mut concretos: Vec<String> = out
            .bases
            .keys()
            .filter(|id| {
                nombres.es_alias_de_tipo(g, id)
                    && out.bases[*id].iter().all(|b| parametros_en_base(&b.ruta).is_empty())
            })
            .cloned()
            .collect();
        concretos.sort();
        let mut alias_concreto: HashMap<String, Option<Tipo>> = HashMap::new();
        for id in &concretos {
            let mut vistos: Vec<Tipo> = Vec::new();
            for base in &out.bases[id] {
                if let Some(t2) = out.encontrar(g, nombres, base) {
                    if !vistos.iter().any(|v| v.id == t2.id && v.marcas == t2.marcas) {
                        vistos.push(t2);
                    }
                }
            }
            let seguido = if vistos.len() == 1 {
                Some(vistos.into_iter().next().unwrap())
            } else {
                None
            };
            alias_concreto.insert(id.clone(), seguido);
        }
        out.alias_concreto = alias_concreto;
        let mut hijos: HashMap<String, Vec<String>> = HashMap::new();
        let mut bases_directas: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut bases_id: HashMap<String, Vec<String>> = HashMap::new();
        for (hijo, bases) in &out.bases {
            let mut ids: Vec<String> = Vec::new();
            for (pos, base) in bases.iter().enumerate() {
                let encontrada = out.encontrar(g, nombres, base).and_then(|t| t.id);
                if let Some(id) = &encontrada {
                    hijos.entry(id.clone()).or_default().push(hijo.clone());
                    // T-RUST-19GY devolución 1: solo el id encontrado
                    // entra en las bases publicables; las marcas
                    // externas del orden C3 quedan fuera.
                    bases_directas.entry(hijo.clone()).or_default().insert(id.clone());
                }
                if nombres.orden_c3() {
                    // Una base no resuelta entra marcada en su posición
                    // del orden (salvo las excepciones sin métodos): la
                    // marca no se pierde al heredarla por una base
                    // local, y solo la lee la búsqueda por `super()`.
                    // Una base que no era un nombre entra con marca
                    // propia de esta clase y esta posición: dos bases
                    // calculadas distintas no se funden en una después
                    // de linealizar.
                    let entrada = match encontrada {
                        Some(id) => Some(id),
                        None if base.ruta == DESCONOCIDA => {
                            Some(format!("{EXTERNA}{hijo}#{pos}"))
                        }
                        None => (!base_sin_metodos(&base.ruta))
                            .then(|| marcador_externa(&base.ruta)),
                    };
                    if let Some(e) = entrada {
                        if !(es_externa_marcada(&e) && ids.contains(&e)) {
                            ids.push(e);
                        }
                    }
                }
            }
            if nombres.orden_c3() {
                bases_id.insert(hijo.clone(), ids);
            }
        }
        out.hijos = hijos;
        out.bases_directas = bases_directas;
        if nombres.orden_c3() {
            out.orden = calcular_ordenes(&bases_id);
            out.distancia = calcular_distancias(&bases_id, &out.orden);
        }
        if nombres.cumple_por_forma() {
            out.cumplen = out.quienes_cumplen(g, nombres);
        }
        out
    }

    /// T-RUST-19GY devolución 1: las bases directas ya resueltas a ids
    /// del proyecto, para publicarlas en el grafo (ver el campo).
    pub(crate) fn bases_directas(&self) -> &BTreeMap<String, BTreeSet<String>> {
        &self.bases_directas
    }

    /// Las firmas de una interfaz y de las que embebe.
    fn firmas(&self, g: &Graph, nombres: &dyn Nombres, id: &str, tope: u8) -> BTreeSet<&str> {
        let propias = self.campos.get(id).into_iter().flat_map(|cs| cs.keys());
        let mut out: BTreeSet<&str> =
            propias.filter_map(|c| c.strip_suffix(LLAMADA)).collect();
        if tope > 0 {
            for base in self.bases.get(id).into_iter().flatten() {
                if let Some(id) = self.encontrar(g, nombres, base).and_then(|t| t.id) {
                    out.extend(self.firmas(g, nombres, &id, tope - 1));
                }
            }
        }
        out
    }

    fn quienes_cumplen(&self, g: &Graph, nombres: &dyn Nombres) -> HashMap<String, Vec<String>> {
        // Quién tiene cada método, propio o de un tipo que embebe.
        let mut tienen: HashMap<&str, BTreeSet<&str>> = HashMap::new();
        for (id, metodos) in &self.metodos {
            let mut vistos = BTreeSet::from([id.as_str()]);
            let mut pila = vec![id.as_str()];
            while let Some(id) = pila.pop() {
                for hijo in self.hijos.get(id).into_iter().flatten() {
                    if vistos.insert(hijo) {
                        pila.push(hijo);
                    }
                }
            }
            for m in metodos.keys() {
                tienen.entry(m).or_default().extend(&vistos);
            }
        }
        let mut out = HashMap::new();
        for id in &self.abiertos {
            let firmas = self.firmas(g, nombres, id, TOPE_BASES);
            let grupos: Option<Vec<_>> = firmas.iter().map(|m| tienen.get(m)).collect();
            let Some(grupos) = grupos else { continue };
            let Some(menor) = grupos.iter().min_by_key(|s| s.len()) else { continue };
            let todos = menor
                .iter()
                .filter(|t| !self.abiertos.contains(**t) && grupos.iter().all(|s| s.contains(*t)))
                .map(|t| (*t).to_owned())
                .collect();
            out.insert(id.clone(), todos);
        }
        out
    }

    /// Los métodos `m` a los que puede llegar una llamada sobre `id`, que no
    /// lo declara: los de quienes cumplen la interfaz que sí. Vacío si `m` es
    /// un campo o viene de fuera.
    fn por_forma(&self, g: &Graph, nombres: &dyn Nombres, id: &str, m: &str) -> Vec<String> {
        let firma = format!("{m}{LLAMADA}");
        let ver = |id: &str| self.campos.get(id)?.get(&firma).map(|_| id.to_owned());
        let Some(interfaz) = self.subiendo(g, nombres, id, &ver, TOPE_BASES) else {
            return Vec::new();
        };
        // Quien embebe la interfaz también la cumple, aunque cambie solo `m`.
        let mut out: Vec<String> =
            self.bajando(&interfaz, m).into_iter().map(str::to_owned).collect();
        // `id` puede embeber otra más chica que la suya: manda la que se nombra.
        let cumplen = self.cumplen.get(id).or_else(|| self.cumplen.get(&interfaz));
        for tipo in cumplen.into_iter().flatten() {
            out.extend(self.metodo(g, nombres, tipo, m).into_iter().flatten());
        }
        out
    }

    /// El tipo de un nombre del módulo: lo que devuelve si es función, el
    /// suyo si es variable, él mismo si es un tipo.
    fn valor(
        &self,
        g: &Graph,
        nombres: &dyn Nombres,
        rel: &str,
        modulo: &str,
        nombre: &str,
        tope: u8,
    ) -> Option<Tipo> {
        let Some(id) = nombres.buscar(g, rel, modulo, nombre) else {
            // Una función de fuera devuelve algo de fuera.
            return (!modulo.is_empty() && nombres.es_externo(g, rel, modulo, nombre))
                .then_some(Tipo {
                    id: None,
                    marcas: 0,
                    contenedores: Vec::new(),
                    escrito: None,
                    tras_super: None,
                    elementos: None,
                });
        };
        // T-RUST-19HC: una fábrica sin tipo único no se lee por
        // `valores` (pisaría la última clase); con declarado
        // (vuelta 2) sí, exactamente como antes.
        if matches!(
            self.varios_de(g, nombres, &id, tope),
            EstadoVarios::Mal | EstadoVarios::Si(_, None)
        ) {
            return None;
        }
        match self.valores.get(&id) {
            Some(escrito) => self.encontrar_hasta(g, nombres, escrito, tope),
            None if nombres.modulo_de(&id).is_some() => Some(Tipo {
                id: Some(id),
                marcas: 0,
                contenedores: Vec::new(),
                escrito: None,
                tras_super: None,
                elementos: None,
            }),
            // `Caja(…)` construye, `Caja.guardar` nombra el tipo.
            None => (g.symbols.get(&id)?.kind != "function").then_some(Tipo {
                id: Some(id),
                marcas: 0,
                contenedores: Vec::new(),
                escrito: None,
                tras_super: None,
                elementos: None,
            }),
        }
    }

    fn encontrar(&self, g: &Graph, nombres: &dyn Nombres, t: &Escrito) -> Option<Tipo> {
        self.encontrar_hasta(g, nombres, t, TOPE_BASES)
    }

    fn encontrar_hasta(
        &self,
        g: &Graph,
        nombres: &dyn Nombres,
        t: &Escrito,
        tope: u8,
    ) -> Option<Tipo> {
        let contenedores = contenedores_de(&t.ruta);
        let ruta = &t.ruta[contenedores.len() * ELEMENTO.len()..];
        let marcas = contenedores.len();
        // T-RUST-19GG: una tupla escrita es un tipo sin símbolo cuyos
        // elementos quedan guardados con el archivo que los escribió;
        // el paso de campo numérico los recoge en `paso`. Las marcas de
        // contenedor de fuera quedan puestas, como en cualquier tipo.
        if let Some(elems) = partir_tupla(ruta) {
            return Some(Tipo {
                id: None,
                marcas,
                contenedores: contenedores.clone(),
                escrito: None,
                tras_super: None,
                elementos: Some(
                    elems
                        .into_iter()
                        .map(|e| Escrito { rel: t.rel.clone(), ruta: e.to_owned() })
                        .collect(),
                ),
            });
        }
        // T-RUST-19FZ: los argumentos de un alias ajeno viajan entre
        // `<…>`; la cabeza es lo que se busca, los argumentos se
        // sustituyen en la definicion mas abajo (solo si lo
        // encontrado es un alias con parametros: partirlos en cada
        // consulta era trabajo nuevo por llamada).
        let cabeza = cabeza_de(ruta);
        let (modulo, nombre) = cabeza.rsplit_once("::").unwrap_or(("", cabeza));
        if let Some(nombre) = nombre.strip_suffix(LLAMADA) {
            // Lo que vale o devuelve otro nombre; si es una fábrica
            // sin tipo único, `valor` ya no respondió (19HC).
            let mut tipo =
                self.valor(g, nombres, &t.rel, modulo, nombre, tope.checked_sub(1)?)?;
            tipo.sumar_marcas(marcas);
            return Some(tipo);
        }
        let id = nombres.buscar(g, &t.rel, modulo, nombre);
        if let Some(id) = id.as_ref().filter(|id| !g.symbols.contains_key(*id)) {
            // T-RUST-19HC: un `sid` de fábrica sin tipo único (o
            // ilegible) no se lee por `valores` (pisaría la última);
            // con declarado (vuelta 2) sí, como siempre.
            if matches!(
                self.varios_de(g, nombres, id, tope),
                EstadoVarios::Mal | EstadoVarios::Si(_, None)
            ) {
                return None;
            }
            let Some(valor) = self.valores.get(id) else {
                // Un tipo que no es un símbolo, pero tiene métodos.
                return self.metodos.contains_key(id).then(|| Tipo {
                    id: Some(id.clone()),
                    marcas,
                    contenedores: contenedores.clone(),
                    escrito: None,
                    tras_super: None,
                    elementos: None,
                });
            };
            // `Alias = Caja`: el nombre es una variable y vale ese tipo.
            let mut tipo = self.encontrar_hasta(g, nombres, valor, tope.checked_sub(1)?)?;
            tipo.sumar_marcas(marcas);
            return Some(tipo);
        }
        // T-RUST-19FZ: si lo encontrado es un alias de tipo, manda
        // su definicion (`<base>`): con parametros, sustituidos por
        // los argumentos escritos; sin ellos, tal cual. Dos
        // definiciones que dan tipos distintos no afirman nada y
        // queda el alias mismo, como siempre. El tope corta ciclos
        // (`type A = B; type B = A;`).
        let seguir = !ruta.ends_with(SIN_SEGUIR);
        if let Some(id_alias) = id.as_ref().filter(|id| seguir && nombres.es_alias_de_tipo(g, id)) {
            if tope > 0 {
                // Alias concreto ya seguido al juntar: no se rehacen
                // las bases ni la ruta final por consulta.
                if let Some(seguido) = self.alias_concreto.get(id_alias) {
                    if let Some(tipo) = seguido {
                        let mut fuera = tipo.clone();
                        fuera.sumar_marcas(marcas);
                        let previo = fuera.escrito.take();
                        fuera.escrito = Some(Box::new(Tipo {
                            id: Some(id_alias.clone()),
                            marcas,
                            contenedores: contenedores.clone(),
                            escrito: previo,
                            tras_super: None,
                            elementos: None,
                        }));
                        return Some(fuera);
                    }
                    // Sin un único seguido: lo escrito, como siempre.
                } else if let Some(bases) = self.bases.get(id_alias) {
                    let mut vistos: Vec<Tipo> = Vec::new();
                    let mut args: Option<Vec<&str>> = None;
                    for base in bases {
                        let params = parametros_en_base(&base.ruta);
                        let (rel_final, ruta_final) = if params.is_empty() {
                            (
                                base.rel.clone(),
                                if marcas == 0 {
                                    base.ruta.clone()
                                } else {
                                    format!("{}{}", ELEMENTO.repeat(marcas), base.ruta)
                                },
                            )
                        } else {
                            let args = args.get_or_insert_with(|| partir_generico(ruta).1);
                            if params.len() != args.len() {
                                continue;
                            }
                            // El argumento lo escribio quien usa el
                            // alias; lo demas, quien lo define. Cada
                            // uno se lee con las dependencias del suyo.
                            let es_argumento =
                                base.ruta.trim_start_matches(ELEMENTO).starts_with('$');
                            let mapa: Vec<(String, String)> = params
                                .iter()
                                .cloned()
                                .zip(args.iter().map(|a| {
                                    if es_argumento {
                                        (*a).to_owned()
                                    } else {
                                        fijar_ruta(nombres, &t.rel, a)
                                    }
                                }))
                                .collect();
                            let rel = if es_argumento { &t.rel } else { &base.rel };
                            (
                                rel.clone(),
                                format!(
                                    "{}{}",
                                    ELEMENTO.repeat(marcas),
                                    sustituir_en_base(&base.ruta, &mapa)
                                ),
                            )
                        };
                        if let Some(tipo2) = self.encontrar_hasta(
                            g,
                            nombres,
                            &Escrito { rel: rel_final, ruta: ruta_final },
                            tope - 1,
                        ) {
                            if !vistos
                                .iter()
                                .any(|v| v.id == tipo2.id && v.marcas == tipo2.marcas)
                            {
                                vistos.push(tipo2);
                            }
                        }
                    }
                    if vistos.len() == 1 {
                        let mut uno = vistos.into_iter().next().unwrap();
                        // Lo nuevo solo agrega: el seguido viaja con
                        // lo escrito (este alias, y el de dentro si
                        // lo hubo) para poder volver a main si el
                        // método no está detrás de él.
                        let previo = uno.escrito.take();
                        uno.escrito = Some(Box::new(Tipo {
                            id: Some(id_alias.clone()),
                            marcas,
                            contenedores: contenedores.clone(),
                            escrito: previo,
                            tras_super: None,
                            elementos: None,
                        }));
                        return Some(uno);
                    }
                }
            } else {
                return None;
            }
        }
        (id.is_some() || nombres.es_externo(g, &t.rel, modulo, nombre)).then_some(Tipo {
            id,
            marcas,
            contenedores,
            escrito: None,
            tras_super: None,
            elementos: None,
        })
    }

    /// El tipo de un miembro de `de`: el escrito, o `de` mismo si el miembro
    /// se declaró como «este mismo tipo» en una clase de la que hereda.
    fn miembro(&self, g: &Graph, nombres: &dyn Nombres, de: &Tipo, t: &Escrito) -> Option<Tipo> {
        let contenedores = contenedores_de(&t.ruta);
        let ruta = &t.ruta[contenedores.len() * ELEMENTO.len()..];
        if ruta != PROPIO {
            return self.encontrar(g, nombres, t);
        }
        Some(Tipo {
            id: de.id.clone(),
            marcas: contenedores.len(),
            contenedores,
            escrito: de.escrito.clone(),
            tras_super: None,
            elementos: None,
        })
    }

    /// Busca en el tipo y, si no está, en los tipos de los que hereda.
    fn subiendo<T>(
        &self,
        g: &Graph,
        nombres: &dyn Nombres,
        id: &str,
        ver: &dyn Fn(&str) -> Option<T>,
        tope: u8,
    ) -> Option<T> {
        if let Some(hit) = ver(id) {
            return Some(hit);
        }
        if tope == 0 {
            return None;
        }
        // T-RUST-19GA: en Python manda el orden C3 de la clase, con
        // el mismo tope de distancia que tenía la subida anterior.
        // Sin orden (inválida o ciclo) no se afirma nada por esta vía.
        if nombres.orden_c3() {
            let orden = self.orden.get(id)?.as_ref()?;
            for entrada in orden.iter().skip(1) {
                if let Some(dist) = self.distancia.get(id) {
                    match dist.get(entrada) {
                        Some(d) if *d <= tope => {}
                        _ => continue,
                    }
                }
                if let Some(hit) = ver(entrada) {
                    return Some(hit);
                }
            }
            return None;
        }
        self.bases.get(id)?.iter().find_map(|b| {
            let base = self.encontrar(g, nombres, b)?;
            self.subiendo(g, nombres, base.id.as_deref()?, ver, tope - 1)
        })
    }

    /// T-RUST-19GA devolución: recorre `entradas` (ya después del
    /// dueño) como lo haría un `super()`. Una base externa o
    /// desconocida marcada antes del acierto bloquea: Python podría
    /// llamar a la de esa base, que mcview no ve.
    fn escanear_super<T: Clone>(
        &self,
        origen: &str,
        entradas: &[String],
        ver: &dyn Fn(&str) -> Option<T>,
    ) -> Escaneo<T> {
        for entrada in entradas {
            if es_externa_marcada(entrada) {
                return Escaneo::Bloqueado;
            }
            if let Some(dist) = self.distancia.get(origen) {
                match dist.get(entrada) {
                    Some(d) if *d <= TOPE_BASES => {}
                    _ => continue,
                }
            }
            if let Some(hit) = ver(entrada) {
                return Escaneo::Hallado(hit);
            }
        }
        Escaneo::Nada
    }

    /// T-RUST-19GA: lo primero que `ver` encuentra después de `dueno`
    /// en el orden de `dueno`; si no hay nada, el primero después de
    /// `dueno` en el orden de cada clase que hereda de él (directa o
    /// indirectamente). Solo se afirma si todas las que llegan a
    /// algo llegan al mismo valor; ante la duda, nada.
    /// Devolución: una base no resuelta antes del acierto es duda en
    /// el orden del dueño y en el de cada heredera (anula el acuerdo).
    fn super_buscar<T: PartialEq + Clone>(
        &self,
        nombres: &dyn Nombres,
        dueno: &str,
        ver: &dyn Fn(&str) -> Option<T>,
    ) -> Option<T> {
        if !nombres.orden_c3() {
            return None;
        }
        if let Some(orden) = self.orden.get(dueno).and_then(|o| o.as_ref()) {
            match self.escanear_super(dueno, &orden[1..], ver) {
                Escaneo::Hallado(hit) => return Some(hit),
                Escaneo::Bloqueado => return None,
                Escaneo::Nada => {}
            }
        }
        let mut vistos = BTreeSet::from([dueno]);
        let mut pila = vec![dueno.to_owned()];
        let mut descendientes: Vec<String> = Vec::new();
        while let Some(actual) = pila.pop() {
            for hijo in self.hijos.get(actual.as_str()).into_iter().flatten() {
                if vistos.insert(hijo.as_str()) {
                    descendientes.push(hijo.clone());
                    pila.push(hijo.clone());
                }
            }
        }
        descendientes.sort();
        let mut acuerdo: Option<T> = None;
        for d in &descendientes {
            let orden_d = self.orden.get(d).and_then(|o| o.as_ref())?;
            let pos = orden_d.iter().position(|x| x == dueno)?;
            let hallado = match self.escanear_super(d, &orden_d[pos + 1..], ver) {
                Escaneo::Hallado(v) => Some(v),
                // Una heredera con la duda anula el acuerdo entero.
                Escaneo::Bloqueado => return None,
                Escaneo::Nada => None,
            };
            if let Some(v) = hallado {
                match &acuerdo {
                    None => acuerdo = Some(v),
                    Some(a) if *a == v => {}
                    Some(_) => return None,
                }
            }
        }
        acuerdo
    }

    fn metodo(&self, g: &Graph, nombres: &dyn Nombres, id: &str, m: &str) -> Option<Vec<String>> {
        let ver = |id: &str| self.metodos.get(id)?.get(m).cloned();
        self.subiendo(g, nombres, id, &ver, TOPE_BASES)
    }

    /// Los métodos `m` que declaran los tipos que heredan de `id`. Si `id`
    /// no lo tiene, la llamada solo vale para uno de ellos.
    fn bajando(&self, id: &str, m: &str) -> BTreeSet<&str> {
        let mut out = BTreeSet::new();
        let mut vistos = BTreeSet::from([id]);
        let mut pila = vec![id];
        while let Some(id) = pila.pop() {
            for hijo in self.hijos.get(id).into_iter().flatten() {
                if vistos.insert(hijo) {
                    pila.push(hijo);
                    let suyos = self.metodos.get(hijo.as_str()).and_then(|ms| ms.get(m));
                    out.extend(suyos.into_iter().flatten().map(String::as_str));
                }
            }
        }
        out
    }

    /// ¿Se sabe todo lo que el tipo declara, sin una interfaz de por medio?
    fn cerrado(&self, g: &Graph, nombres: &dyn Nombres, id: &str, tope: u8) -> bool {
        !self.abiertos.contains(id)
            && tope > 0
            && self.bases.get(id).is_none_or(|bs| {
                bs.iter().all(|b| {
                    self.encontrar(g, nombres, b)
                        .and_then(|t| t.id)
                        .is_some_and(|id| self.cerrado(g, nombres, &id, tope - 1))
                })
            })
    }

    fn paso(
        &self,
        g: &Graph,
        nombres: &dyn Nombres,
        rel: &str,
        actual: Option<Tipo>,
        paso: &Paso,
    ) -> Option<Tipo> {
        match paso {
            Paso::Root { path, .. } => self.encontrar(
                g,
                nombres,
                &Escrito { rel: rel.to_owned(), ruta: path.clone() },
            ),
            // T-RUST-19GA: `super()` de la clase que contiene la
            // llamada; el método se busca tras ella (ver `super_buscar`).
            Paso::Super { owner_path, .. } => {
                // Sin dueño encontrado, el `super()` queda de fuera:
                // no resuelto, nunca afirmado por nombre en otro pase.
                let mut tipo = match self.encontrar(
                    g,
                    nombres,
                    &Escrito { rel: rel.to_owned(), ruta: owner_path.clone() },
                ) {
                    Some(t) => t,
                    None if nombres.orden_c3() => return Some(Tipo::de_fuera()),
                    None => return None,
                };
                if nombres.orden_c3() {
                    tipo.tras_super = tipo.id.clone();
                }
                Some(tipo)
            }
            // T-RUST-19HC: construir lo que devuelve una fábrica solo
            // lo lee el camino de varios tipos (`cadena_varias`); en
            // el de un solo tipo no hay respuesta, como antes de que
            // el paso existiera.
            Paso::Construct => None,
            Paso::Field { field, .. } if field == ELEMENTO => {
                let mut t = actual?;
                t.marcas = t.marcas.checked_sub(1)?;
                if !t.contenedores.is_empty() {
                    t.contenedores.remove(0);
                }
                // Lo escrito se abre en paralelo, marca a marca.
                let mut act = t.escrito.as_deref_mut();
                while let Some(e) = act {
                    e.marcas = e.marcas.saturating_sub(1);
                    if !e.contenedores.is_empty() {
                        e.contenedores.remove(0);
                    }
                    act = e.escrito.as_deref_mut();
                }
                Some(t)
            }
            // T-RUST-19GG: el elemento `i` de una tupla escrita. Solo
            // sin contenedores pendientes (el `?`/`[]` ya abrió el suyo)
            // y solo si el índice escrito y el campo numérico coinciden;
            // fuera de rango no hay respuesta, nunca un nombre suelto.
            Paso::Field { field, index }
                if actual.as_ref().is_some_and(|t| t.elementos.is_some()) =>
            {
                let t = actual?;
                if t.marcas != 0 {
                    return None;
                }
                let por_campo: Option<usize> = field.parse().ok();
                let i = match (index, por_campo) {
                    (Some(i), Some(j)) if *i as usize == j => j,
                    (Some(i), None) => *i as usize,
                    (None, Some(j)) => j,
                    _ => return None,
                };
                let elem = t.elementos.as_ref()?.get(i).filter(|e| e.ruta != "_")?;
                self.encontrar(g, nombres, elem)
            }
            Paso::Field { field: miembro, .. } | Paso::MethodReturn { method: miembro, .. }
                if actual.as_ref().is_some_and(|t| t.en_modulo(nombres).is_some()) =>
            {
                let t = actual?;
                let archivo = t.en_modulo(nombres)?;
                if let Some((funcion, _)) = miembro.split_once('<') {
                    // `modulo.f(|x| …)`: lo que `f` entrega a su argumento.
                    let id = nombres.buscar(g, archivo, "", funcion)?;
                    let escrito = self.campos.get(&id)?.get(&miembro[funcion.len()..])?;
                    return self.encontrar(g, nombres, escrito);
                }
                self.valor(g, nombres, archivo, "", miembro, TOPE_BASES)
            }
            // Lo que sale de algo de fuera también es de fuera.
            Paso::Field { .. } if actual.as_ref().is_some_and(Tipo::ajeno) => actual,
            Paso::Field { field, .. } => {
                let t = actual?;
                // T-RUST-19GA: tras un `super()`, el campo se busca
                // después del dueño, no en el dueño mismo.
                if nombres.orden_c3() {
                    if let Some(dueno) = t.tras_super.clone() {
                        let ver = |id: &str| {
                            self.campos
                                .get(id)?
                                .get(field)
                                .map(|e| (id.to_owned(), e.clone()))
                        };
                        // Sin campo tras el dueño: de fuera, no del
                        // dueño (el método que contiene este paso
                        // podría llamarse igual que el campo).
                        let Some((clase, escrito)) = self.super_buscar(nombres, &dueno, &ver)
                        else {
                            return Some(Tipo::de_fuera());
                        };
                        let de = Tipo {
                            id: Some(clase),
                            marcas: 0,
                            contenedores: Vec::new(),
                            escrito: None,
                            tras_super: None,
                            elementos: None,
                        };
                        return self.miembro(g, nombres, &de, &escrito);
                    }
                }
                let ver = |id: &str| self.campos.get(id)?.get(field).cloned();
                // Lo propio del alias escrito antes que lo seguido:
                // si el campo no está detrás de él, vale lo de main.
                let seguido = t
                    .propio()
                    .and_then(|id| self.subiendo(g, nombres, id, &ver, TOPE_BASES));
                match seguido {
                    Some(escrito) => self.miembro(g, nombres, &t, &escrito),
                    None => {
                        let mut hallado = None;
                        let mut act = t.escrito.as_deref();
                        while let Some(w) = act {
                            if let Some(wid) = w.propio() {
                                if let Some(e) =
                                    self.subiendo(g, nombres, wid, &ver, TOPE_BASES)
                                {
                                    hallado = Some((w.clone(), e));
                                    break;
                                }
                            }
                            act = w.escrito.as_deref();
                        }
                        match hallado {
                            Some((de, escrito)) => self.miembro(g, nombres, &de, &escrito),
                            None => None,
                        }
                    }
                }
            }
            Paso::MethodReturn { method, .. } => {
                let t = actual?;
                // T-RUST-19GA: `super().m().…`: el retorno es el del
                // método que está después del dueño.
                if nombres.orden_c3() {
                    if let Some(dueno) = t.tras_super.clone() {
                        let ver = |id: &str| {
                            self.metodos
                                .get(id)?
                                .get(method)
                                .map(|ms| (id.to_owned(), ms.clone()))
                        };
                        // Sin método tras el dueño: su retorno es de
                        // fuera, no el del método que contiene el paso.
                        let Some((clase, metodos)) = self.super_buscar(nombres, &dueno, &ver)
                        else {
                            return Some(Tipo::de_fuera());
                        };
                        let sid = metodos.first()?;
                        let de = Tipo {
                            id: Some(clase),
                            marcas: 0,
                            contenedores: Vec::new(),
                            escrito: None,
                            tras_super: None,
                            elementos: None,
                        };
                        return self.miembro(g, nombres, &de, self.valores.get(sid)?);
                    }
                }
                // T-RUST-19GC: si el lenguaje sabe abrir según la
                // secuencia (Python), manda eso; si no, el total de hoy.
                let abre = |mut t: Tipo| {
                    let n = nombres
                        .abre_contenedor(method, &t.contenedores)
                        .or_else(|| nombres.de_biblioteca(method, t.marcas))?;
                    t.marcas = t.marcas.checked_sub(n)?;
                    if t.contenedores.len() >= n {
                        t.contenedores.drain(..n);
                    }
                    Some(t)
                };
                if t.ajeno() {
                    return Some(t);
                }
                // Un método propio directo del alias escrito gana a
                // lo que hay detrás de él (consulta barata al mapa);
                // si no lo tiene, sigue el seguido, y lo escrito
                // completo rescata cuando el seguido no encuentra.
                let mut act = t.escrito.as_deref();
                while let Some(w) = act {
                    if let Some(wid) = w.propio() {
                        if let Some(sid) =
                            self.metodos.get(wid).and_then(|ms| ms.get(method))
                        {
                            return self
                                .miembro(g, nombres, w, self.valores.get(sid.first()?)?);
                        }
                    }
                    act = w.escrito.as_deref();
                }
                let Some(id) = t.propio() else {
                    let mut act = t.escrito.as_deref();
                    while let Some(w) = act {
                        if let Some(wid) = w.propio() {
                            if let Some(sid) = self.metodo(g, nombres, wid, method) {
                                return self
                                    .miembro(g, nombres, w, self.valores.get(sid.first()?)?);
                            }
                        }
                        act = w.escrito.as_deref();
                    }
                    return abre(t);
                };
                if let Some(sid) = self.metodo(g, nombres, id, method) {
                    return self.miembro(g, nombres, &t, self.valores.get(sid.first()?)?);
                }
                let mut act = t.escrito.as_deref();
                while let Some(w) = act {
                    if let Some(wid) = w.propio() {
                        if let Some(sid) = self.metodo(g, nombres, wid, method) {
                            return self
                                .miembro(g, nombres, w, self.valores.get(sid.first()?)?);
                        }
                    }
                    act = w.escrito.as_deref();
                }
                // El método de una interfaz: su firma dice qué devuelve.
                let clave = format!("{method}{LLAMADA}");
                let ver = |id: &str| self.campos.get(id)?.get(&clave).cloned();
                match self.subiendo(g, nombres, id, &ver, TOPE_BASES) {
                    Some(escrito) => self.miembro(g, nombres, &t, &escrito),
                    None => abre(t),
                }
            }
            Paso::AssocReturn { owner, owner_path, method, .. } => {
                let ruta = if owner_path.is_empty() { owner } else { owner_path };
                let t = self.encontrar(
                    g,
                    nombres,
                    &Escrito { rel: rel.to_owned(), ruta: ruta.clone() },
                )?;
                // Lo propio directo del alias escrito gana; si no
                // tiene el método, vale lo seguido detrás de él y,
                // en última instancia, lo escrito completo.
                let mut act = t.escrito.as_deref();
                while let Some(w) = act {
                    if let Some(wid) = w.propio() {
                        if let Some(sid) =
                            self.metodos.get(wid).and_then(|ms| ms.get(method))
                        {
                            return self
                                .miembro(g, nombres, w, self.valores.get(sid.first()?)?);
                        }
                    }
                    act = w.escrito.as_deref();
                }
                match t.propio().and_then(|id| self.metodo(g, nombres, id, method)) {
                    Some(sid) => self.miembro(g, nombres, &t, self.valores.get(sid.first()?)?),
                    None => {
                        let mut hallado = None;
                        let mut act = t.escrito.as_deref();
                        while let Some(w) = act {
                            if let Some(wid) = w.propio() {
                                if let Some(sid) = self.metodo(g, nombres, wid, method) {
                                    hallado = Some((w.clone(), sid));
                                    break;
                                }
                            }
                            act = w.escrito.as_deref();
                        }
                        match hallado {
                            Some((w, sid)) => {
                                self.miembro(g, nombres, &w, self.valores.get(sid.first()?)?)
                            }
                            None if t.propio().is_some() => {
                                nombres.de_biblioteca(method, 0).map(|_| t)
                            }
                            None => None,
                        }
                    }
                }
            }
            Paso::FreeReturn { name, module, .. } => {
                self.valor(g, nombres, rel, module, name, TOPE_BASES)
            }
        }
    }

    /// T-RUST-19HC: las clases de la fábrica `sid`, si las hay y son
    /// legibles enteras, con su declarado; `Err`: hay fábrica pero
    /// no se lee (duda: no se afirma nada en toda la cadena).
    fn fabrica_de_sid(
        &self,
        g: &Graph,
        nombres: &dyn Nombres,
        sid: &str,
    ) -> Result<Option<(Vec<Tipo>, Option<Tipo>, String)>, ()> {
        match self.varios_de(g, nombres, sid, TOPE_BASES) {
            EstadoVarios::Si(tipos, declarado) => {
                Ok(Some((tipos, declarado, sid.to_owned())))
            }
            EstadoVarios::Mal => Err(()),
            EstadoVarios::No => Ok(None),
        }
    }

    /// T-RUST-19HC: si el método `method` sobre `t` es una fábrica,
    /// sus clases. Busca el `sid` por las mismas rutas que el brazo
    /// `MethodReturn` de `paso`, en el mismo orden (módulo, tras
    /// `super()`, alias escrito, el propio, lo seguido); si ninguna
    /// da una fábrica, `Ok(None)` y manda el camino de siempre.
    fn fabrica_en_metodo(
        &self,
        g: &Graph,
        nombres: &dyn Nombres,
        t: &Tipo,
        method: &str,
    ) -> Result<Option<(Vec<Tipo>, Option<Tipo>, String)>, ()> {
        if let Some(archivo) = t.en_modulo(nombres) {
            return match nombres.buscar(g, archivo, "", method) {
                Some(sid) => self.fabrica_de_sid(g, nombres, &sid),
                None => Ok(None),
            };
        }
        if nombres.orden_c3() {
            if let Some(dueno) = &t.tras_super {
                let ver = |id: &str| {
                    self.metodos
                        .get(id)?
                        .get(method)
                        .map(|ms| (id.to_owned(), ms.clone()))
                };
                if let Some((_, metodos)) = self.super_buscar(nombres, dueno, &ver) {
                    if let Some(sid) = metodos.first() {
                        return self.fabrica_de_sid(g, nombres, sid);
                    }
                }
                return Ok(None);
            }
        }
        let mut sid: Option<String> = None;
        let mut act = t.escrito.as_deref();
        while let Some(w) = act {
            if let Some(wid) = w.propio() {
                if let Some(ms) = self.metodos.get(wid).and_then(|ms| ms.get(method)) {
                    sid = ms.first().cloned();
                    break;
                }
            }
            act = w.escrito.as_deref();
        }
        if sid.is_none() {
            if let Some(id) = t.propio() {
                if let Some(ms) = self.metodo(g, nombres, id, method) {
                    sid = ms.first().cloned();
                }
            }
        }
        if sid.is_none() {
            let mut act = t.escrito.as_deref();
            while let Some(w) = act {
                if let Some(wid) = w.propio() {
                    if let Some(ms) = self.metodo(g, nombres, wid, method) {
                        sid = ms.first().cloned();
                        break;
                    }
                }
                act = w.escrito.as_deref();
            }
        }
        match sid {
            Some(sid) => self.fabrica_de_sid(g, nombres, &sid),
            None => Ok(None),
        }
    }

    /// T-RUST-19HC vuelta 2: la cadena de varios tipos. Pliega los
    /// pasos como [`paso`](Self::paso) —el camino de un solo tipo,
    /// intacto— pero al primer paso que nombra una fábrica la
    /// expande a sus clases y sigue llamando a `paso` una vez por
    /// clase. Sale `(tipos, sid de la fábrica, declarado si lo hay)`;
    /// sin fábrica en ningún paso, `None`.
    fn cadena_varias(
        &self,
        g: &Graph,
        nombres: &dyn Nombres,
        rel: &str,
        pasos: &[Paso],
    ) -> Option<(Vec<Tipo>, String, Option<Tipo>)> {
        let mut actual: Vec<Tipo> = Vec::new();
        let mut fabrica: Option<(String, Option<Tipo>)> = None;
        for paso in pasos {
            if fabrica.is_none() {
                let expansion = match paso {
                    Paso::FreeReturn { name, module, .. } if actual.is_empty() => {
                        match nombres.buscar(g, rel, module, name) {
                            Some(sid) => self.fabrica_de_sid(g, nombres, &sid),
                            None => Ok(None),
                        }
                    }
                    Paso::Root { path, .. }
                        if actual.is_empty() && sin_contenedores(path) == path =>
                    {
                        let cabeza = cabeza_de(path);
                        let (modulo, nombre) =
                            cabeza.rsplit_once("::").unwrap_or(("", cabeza));
                        let nombre = nombre.strip_suffix(LLAMADA).unwrap_or(nombre);
                        match nombres.buscar(g, rel, modulo, nombre) {
                            Some(sid) => self.fabrica_de_sid(g, nombres, &sid),
                            None => Ok(None),
                        }
                    }
                    Paso::MethodReturn { method, .. } if actual.len() == 1 => {
                        self.fabrica_en_metodo(g, nombres, &actual[0], method)
                    }
                    _ => Ok(None),
                };
                match expansion {
                    Ok(Some((tipos, declarado, sid))) => {
                        actual = tipos;
                        fabrica = Some((sid, declarado));
                        continue;
                    }
                    Ok(None) => {}
                    Err(()) => return None,
                }
            }
            if matches!(paso, Paso::Construct) {
                if fabrica.is_none() {
                    return None;
                }
                for t in &mut actual {
                    let cid = t.id.as_deref()?;
                    if t.marcas != 0
                        || t.elementos.is_some()
                        || g.symbols.get(cid).is_none_or(|s| s.kind != "class")
                        // La fila no dice si la fábrica devuelve la clase
                        // o una instancia: con `__call__`, `f()()` puede
                        // dar cualquier otra cosa.
                        || self.metodo(g, nombres, cid, "__call__").is_some()
                    {
                        return None;
                    }
                    t.escrito = None;
                    t.tras_super = None;
                }
                continue;
            }
            let entradas: Vec<Option<Tipo>> = if actual.is_empty() {
                vec![None]
            } else {
                actual.drain(..).map(Some).collect()
            };
            let mut out = Vec::with_capacity(entradas.len());
            for entrada in entradas {
                out.push(self.paso(g, nombres, rel, entrada, paso)?);
            }
            actual = out;
        }
        let (sid, declarado) = fabrica?;
        Some((actual, sid, declarado))
    }

    /// Los métodos que nombra cada `x.m` del archivo cuyo tipo se conoce.
    pub(crate) fn destinos(
        &self,
        g: &Graph,
        nombres: &dyn Nombres,
        rel: &str,
        hechos: &FileFacts,
    ) -> Destinos {
        let mut out = Destinos::new();
        // Sin el texto del receptor no se distinguen dos sitios de la misma
        // línea: si uno queda sin respuesta, no se afirma que el nombre sea
        // ajeno. Un método encontrado sí vale: esa línea lo usa.
        let mut mudos: Vec<(i64, String)> = Vec::new();
        for d in hechos_de(hechos).receptores {
            // El `super` de TS/JS se escribe solo para la marca: aquí
            // sigue contando como sitio sin texto, igual que antes.
            let sin_texto = d.receiver.is_empty() || es_super_ts(rel, &d.receiver);
            if sin_texto {
                mudos.push((d.line as i64, d.method.clone()));
            }
            if d.steps.is_empty() || d.steps.len() > TOPE_PASOS {
                continue;
            }
            // T-RUST-19HC vuelta 2: el camino de un solo tipo pliega
            // como siempre; el de varios tipos busca una fábrica en
            // la cadena y la expande llamando a `paso` por clase. Uno
            // u otro puede faltar (con declarado, pueden estar los
            // dos: el firme de la base y el débil de las concretas).
            let principal = d
                .steps
                .iter()
                .try_fold(None, |t, p| self.paso(g, nombres, rel, t, p).map(Some))
                .flatten();
            let multi = nombres
                .orden_c3()
                .then(|| self.cadena_varias(g, nombres, rel, &d.steps))
                .flatten();
            if principal.is_none() && multi.is_none() {
                continue;
            }
            // Los métodos de un tipo candidato; `None`: sin respuesta.
            let metodos_de = |tipo: &Tipo| -> Option<Vec<String>> {
                // T-RUST-19GA: tras un `super()`, el método es el
                // primero después del dueño (ver `super_buscar`).
                if nombres.orden_c3() {
                    if let Some(dueno) = tipo.tras_super.as_deref() {
                        let ver = |id: &str| self.metodos.get(id)?.get(&d.method).cloned();
                        // Sin acierto tras el dueño: vacío (el tipo se
                        // conoce y no es del proyecto), no `None`. Con
                        // `None` el sitio caía al reparto por nombre y
                        // el único homónimo —a menudo el método que
                        // contiene la llamada— salía firme.
                        return Some(self.super_buscar(nombres, dueno, &ver).unwrap_or_default());
                    }
                }
                match tipo.id.as_deref() {
                    // Una tupla en el lugar de un receptor es un patrón que
                    // no se desarmó: no se sabe, y no «es de fuera».
                    None if tipo.elementos.is_some() => None,
                    None => Some(Vec::new()),
                    Some(id) if nombres.modulo_de(id).is_some() => {
                        // `modulo.f`: lo que declara ese archivo.
                        let archivo = nombres.modulo_de(id).unwrap_or_default();
                        match nombres.buscar(g, archivo, "", &d.method) {
                            Some(sid) if g.symbols.contains_key(&sid) => Some(vec![sid]),
                            _ => None,
                        }
                    }
                    Some(id) => match self.metodo(g, nombres, id, &d.method) {
                        Some(metodos) => Some(metodos),
                        None if nombres.cumple_por_forma() => {
                            let mut metodos = self.por_forma(g, nombres, id, &d.method);
                            metodos.retain(|m| nombres.a_la_vista(rel, archivo_de(g, m)));
                            Some(metodos)
                        }
                        None => {
                            let campo =
                                |id: &str| self.campos.get(id)?.get(&d.method).map(|_| ());
                            let es_campo =
                                self.subiendo(g, nombres, id, &campo, TOPE_BASES).is_some();
                            // T-RUST-19GA: con el orden inválido o en
                            // ciclo no se afirma nada por esta vía.
                            let sin_orden = nombres.orden_c3()
                                && matches!(self.orden.get(id), Some(None));
                            let abajo = if es_campo || sin_orden {
                                BTreeSet::new()
                            } else {
                                self.bajando(id, &d.method)
                            };
                            match abajo.len() {
                                1 => Some(abajo.into_iter().map(str::to_owned).collect()),
                                0 if sin_orden
                                    || self.cerrado(g, nombres, id, TOPE_BASES) =>
                                {
                                    Some(Vec::new())
                                }
                                _ => None,
                            }
                        }
                    },
                }
            };
            // Lo que el destino firme decidió, para no repetirlo en
            // el de la fábrica (abajo). Sin `principal`, el bloque de
            // un solo tipo corre con un tipo vacío y no emite nada:
            // `metodos_de` le da vacío, nunca `None`.
            let mut base_metodos: Vec<String> = Vec::new();
            let mut base_id: Option<String> = None;
            let mut base_emitida = false;
            let mut emitido = false;
            let hay_principal = principal.is_some();
            let tipo = principal.unwrap_or_else(Tipo::de_fuera);
            // T-RUST-19FZ devolución 2: lo nuevo solo agrega. Un
            // método propio del alias escrito (o el que main encontraba
            // con el nombre escrito) gana a lo seguido detrás de él;
            // si lo escrito no tiene el método, vale lo seguido.
            let mut escritos: Vec<&Tipo> = Vec::new();
            let mut act = tipo.escrito.as_deref();
            while let Some(w) = act {
                escritos.push(w);
                act = w.escrito.as_deref();
            }
            let mut elegido: Option<(Tipo, Vec<String>)> = None;
            // Lo propio directo del alias (su mapa de métodos) gana
            // sin recorrer bases todavía: es la consulta barata.
            for w in &escritos {
                if w.marcas == 0 {
                    if let Some(wid) = w.propio() {
                        if let Some(metodos) =
                            self.metodos.get(wid).and_then(|ms| ms.get(&d.method)).cloned()
                        {
                            if !metodos.is_empty() {
                                elegido = Some(((*w).clone(), metodos));
                                break;
                            }
                        }
                    }
                }
            }
            if elegido.is_none() && tipo.marcas == 0 {
                if let Some(metodos) = metodos_de(&tipo) {
                    elegido = Some((tipo.clone(), metodos));
                }
            }
            if elegido.is_none() {
                for w in &escritos {
                    if w.marcas == 0 {
                        if let Some(metodos) = metodos_de(w) {
                            elegido = Some(((*w).clone(), metodos));
                            break;
                        }
                    }
                }
            }
            let Some((tipo, metodos)) = elegido else { continue };
            let unicos: BTreeSet<String> = metodos.into_iter().collect();
            let rasgo = tipo.id.as_ref().is_some_and(|id| self.rasgos.contains(id));
            let nombre = tipo
                .id
                .as_deref()
                .and_then(|id| g.symbols.get(id))
                .map(|s| s.name.clone());
            let metodos: Vec<String> = unicos.into_iter().collect();
            if hay_principal {
                // T-RUST-19GB enmienda 1: la prueba nace acá, con la
                // cadena de pasos y los métodos ya elegidos a la vista.
                let prueba = prueba_del_destino(
                    g,
                    nombres,
                    rel,
                    &d.steps,
                    &tipo,
                    &metodos,
                    &self.dueno_de_metodo,
                    &d.receiver,
                    &d.method,
                    nombre.as_deref(),
                );
                base_metodos = metodos.clone();
                base_id = tipo.id.clone();
                base_emitida = true;
                emitido = true;
                out.entry((d.line as i64, d.method.clone()))
                    .or_default()
                    .push(Destino {
                        receptor: d.receiver.clone(),
                        metodos,
                        origen: if rasgo {
                            "trait"
                        } else {
                            origen(&d.steps, nombre.as_deref())
                        },
                        tipo: nombre.unwrap_or_default(),
                        prueba,
                        exact_construction: d.exact_construction,
                        fabrica: None,
                    });
            }
            // T-RUST-19HC: el destino débil de la fábrica, junto al
            // firme si lo hubo. La clase declarada misma no se
            // repite (su llamada ya sale por la base), ni la que ya
            // sale por ella: mismo método, o heredando del declarado
            // con la llamada ya contada por la base (vuelta 2: una
            // llamada, una entrada). Si una clase no define ni
            // hereda el método y se sabe que no lo tiene, aporta
            // vacío; si de alguna no se sabe, sin fábrica, como hoy.
            if let Some((tipos, sidfab, declarado)) = multi {
                let declarado_id = declarado
                    .as_ref()
                    .and_then(|dd| dd.id.clone())
                    .or_else(|| base_id.clone());
                let mut todos: BTreeSet<String> = BTreeSet::new();
                let mut veneno = false;
                for tipo in &tipos {
                    if base_emitida
                        && tipo.id.as_deref() == declarado_id.as_deref()
                    {
                        continue;
                    }
                    let Some(ms) = metodos_de(tipo) else {
                        veneno = true;
                        break;
                    };
                    if ms.is_empty() {
                        continue;
                    }
                    if !base_metodos.is_empty()
                        && ms.iter().all(|m| base_metodos.contains(m))
                    {
                        continue;
                    }
                    let hereda = tipo.id.as_deref().is_some_and(|cid| {
                        self.orden
                            .get(cid)
                            .and_then(|o| o.as_ref())
                            .is_some_and(|l| {
                                l.iter()
                                    .skip(1)
                                    .any(|b| Some(b.as_str()) == declarado_id.as_deref())
                            })
                    });
                    if base_emitida && !base_metodos.is_empty() && hereda {
                        continue;
                    }
                    todos.extend(ms);
                }
                if !veneno && !todos.is_empty() {
                    let prueba = campo_prueba(&sidfab).then(|| format!("fab|{sidfab}"));
                    out.entry((d.line as i64, d.method.clone()))
                        .or_default()
                        .push(Destino {
                            receptor: d.receiver.clone(),
                            metodos: todos.into_iter().collect(),
                            origen: "return",
                            tipo: String::new(),
                            prueba,
                            exact_construction: d.exact_construction,
                            fabrica: Some(sidfab),
                        });
                    emitido = true;
                }
            }
            if emitido && sin_texto {
                mudos.pop();
            }
        }
        // `super.m()` y `b.m()` en la misma línea comparten entrada: con
        // una llamada sin `super` no se marca ninguna, para no ocultar
        // la que sí puede llegar al hijo.
        for (clave, ds) in out.iter_mut() {
            let supers = ds.iter().filter(|d| es_super_ts(rel, &d.receptor)).count();
            if supers == 0 || (supers == ds.len() && !mudos.contains(clave)) {
                continue;
            }
            for d in ds.iter_mut() {
                let sin_marca =
                    d.prueba.as_deref().and_then(|p| p.strip_suffix("|#super")).map(str::to_owned);
                if sin_marca.is_some() || d.prueba.as_deref() == Some("#super|") {
                    d.prueba = sin_marca;
                }
            }
        }
        for clave in mudos {
            if out.get(&clave).is_some_and(|ds| ds.iter().all(|d| d.metodos.is_empty())) {
                out.remove(&clave);
            }
        }
        out
    }
}

/// Python: el `__init__` que corre cada clase, propio o heredado.
pub(crate) fn inicios(
    g: &Graph,
    hechos: &BTreeMap<String, FileFacts>,
    nombres: &impl Nombres,
    es_del_lenguaje: &dyn Fn(&str) -> bool,
) -> BTreeMap<String, Vec<String>> {
    let declarado = Declarado::juntar(g, hechos, nombres, es_del_lenguaje);
    g.symbols
        .iter()
        .filter(|(_, s)| s.kind == "class" && es_del_lenguaje(&s.file))
        .filter_map(|(id, _)| Some((id.clone(), declarado.metodo(g, nombres, id, "__init__")?)))
        .collect()
}

/// Los destinos de cada archivo de un lenguaje, junto con las bases
/// directas ya resueltas a ids (T-RUST-19GY devolución 1). Cada archivo
/// se resuelve por su cuenta: se reparten entre los hilos.
pub(crate) fn de_todos<'a>(
    g: &Graph,
    hechos: &'a BTreeMap<String, FileFacts>,
    nombres: &(impl Nombres + Sync),
    es_del_lenguaje: &(dyn Fn(&str) -> bool + Sync),
) -> (Vec<(&'a str, Destinos)>, BTreeMap<String, BTreeSet<String>>) {
    let declarado = Declarado::juntar(g, hechos, nombres, es_del_lenguaje);
    let archivos: Vec<_> = hechos.iter().filter(|(rel, _)| es_del_lenguaje(rel)).collect();
    let destinos = archivos
        .into_par_iter()
        .map(|(rel, f)| (rel.as_str(), declarado.destinos(g, nombres, rel, f)))
        .collect();
    (destinos, declarado.bases_directas().clone())
}

/// T-RUST-19GB enmienda 1: el dueño único según el índice inverso de
/// `Declarado::metodos` (cubre también a Python, cuyos dueños no
/// llegan a `Graph::dueno`); `None` si falta alguno o difieren.
fn dueno_unico_declarado(
    g: &Graph,
    duenos: &HashMap<String, String>,
    metodos: &[String],
) -> Option<String> {
    let mut dueno: Option<String> = None;
    for m in metodos {
        let oid = duenos.get(m)?;
        let o = g.symbols.get(oid)?.name.trim().to_owned();
        if o.is_empty() || o.contains('|') {
            return None;
        }
        match &dueno {
            None => dueno = Some(o),
            Some(d) if d == &o => {}
            Some(_) => return None,
        }
    }
    dueno
}

/// T-RUST-19GB enmienda 1: el dueño de los métodos elegidos si todos
/// comparten uno solo (nombre pelado del tipo definidor). Sin dueño
/// registrado en alguno, o con dueños distintos (una interfaz y sus
/// implementadores), no se afirma ninguno.
fn dueno_unico(g: &Graph, metodos: &[String]) -> Option<String> {
    let mut dueno: Option<String> = None;
    for m in metodos {
        let Some(o) = g.dueno.get(m) else { return None };
        let o = o
            .trim()
            .trim_start_matches('*')
            .rsplit("::")
            .next()
            .unwrap_or(o)
            .trim();
        if o.is_empty() || o.contains('|') {
            return None;
        }
        match &dueno {
            None => dueno = Some(o.to_owned()),
            Some(d) if d == o => {}
            Some(_) => return None,
        }
    }
    dueno
}

/// Un campo de la prueba no puede llevar el separador del formato.
fn campo_prueba(v: &str) -> bool {
    !v.is_empty() && !v.contains('|')
}

/// T-RUST-19GB enmienda 1: la prueba de un acceso por módulo usado
/// como receptor. El módulo sale de los pasos tal como el extractor
/// lo ligó (en Python, paquete y subpaquetes escritos; en TS/Go, el
/// especificador crudo del import); con el texto del receptor a la
/// vista (Python) lleva también receptor y miembro escritos.
fn prueba_modulo(rel: &str, pasos: &[Paso], receptor: &str, metodo: &str) -> Option<String> {
    let es_go = rel.ends_with(".go");
    let es_ts = [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts"]
        .iter()
        .any(|e| rel.ends_with(e));
    let mut spec = String::new();
    for (i, paso) in pasos.iter().enumerate() {
        match paso {
            Paso::FreeReturn { name, module, .. } if i == 0 => {
                spec = if es_go || es_ts {
                    module.clone()
                } else if name.is_empty() {
                    module.clone()
                } else if module.is_empty() {
                    name.clone()
                } else if module.ends_with('.') {
                    // `from . import x`: el punto ya separa.
                    format!("{module}{name}")
                } else {
                    format!("{module}.{name}")
                };
            }
            Paso::Field { field, .. } if i > 0 && !es_go && !es_ts => {
                if !spec.is_empty() && field != ELEMENTO {
                    spec.push('.');
                    spec.push_str(field);
                }
            }
            _ => break,
        }
    }
    if !campo_prueba(&spec) {
        return None;
    }
    if es_go {
        return Some(format!("pkg|{spec}"));
    }
    if rel.ends_with(".py") && campo_prueba(receptor) && campo_prueba(metodo) {
        Some(format!("mod|{spec}|{receptor}|{metodo}"))
    } else {
        Some(format!("imp|{spec}||"))
    }
}

/// ¿El receptor escrito es la palabra clave `super` de TS/JS (y no una
/// variable llamada así en otro lenguaje)?
fn es_super_ts(rel: &str, receptor: &str) -> bool {
    receptor == "super"
        && [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts"]
            .iter()
            .any(|e| rel.ends_with(e))
}

/// T-RUST-19GB enmienda 1: la prueba de este destino, anotada en el
/// punto que ya decidió (`destinos`). La etiqueta `origen` no alcanza
/// para tres casos que este punto sí distingue: un nombre suelto
/// (`FreeReturn`) que es la clase misma y no el retorno de una
/// llamada (`Wan.m()` sale `return` en `--calls` y no lo es), un
/// `super()` (paso propio), y un módulo como receptor. El resto solo
/// suma el dueño cuando difiere del tipo del receptor.
#[allow(clippy::too_many_arguments)]
fn prueba_del_destino(
    g: &Graph,
    nombres: &dyn Nombres,
    rel: &str,
    pasos: &[Paso],
    tipo: &Tipo,
    metodos: &[String],
    duenos: &HashMap<String, String>,
    receptor: &str,
    metodo: &str,
    nombre_tipo: Option<&str>,
) -> Option<String> {
    let dueno = dueno_unico_declarado(g, duenos, metodos).or_else(|| dueno_unico(g, metodos));
    let propia = |dueno: &Option<String>| -> Option<String> {
        match (dueno, nombre_tipo) {
            (Some(o), Some(t)) if o != t && campo_prueba(o) => Some(format!("own|{o}")),
            _ => None,
        }
    };
    let con_dueno = |kind: &str, dueno: &Option<String>| -> String {
        format!("{kind}|{}", dueno.as_deref().filter(|o| campo_prueba(o)).unwrap_or(""))
    };
    if tipo.en_modulo(nombres).is_some() {
        return prueba_modulo(rel, pasos, receptor, metodo);
    }
    // T-RUST-19GB enmienda 1 (Rust): una llamada asociada escrita
    // (`Tipo::m()`, `Self::m()`) llega diferida como `[Root]` con el
    // tipo escrito como texto del receptor; no hay objeto receptor,
    // así que la prueba es la ruta escrita, no "receiver is". Un
    // parámetro tipado (`s.m()`) trae su nombre de variable, que no
    // es el tipo.
    if rel.ends_with(".rs") {
        if let [Paso::Root { .. }] = pasos {
            let ultimo = receptor.rsplit("::").next().unwrap_or(receptor);
            let tipo_ok = nombre_tipo == Some(ultimo) || receptor == "Self";
            if tipo_ok
                && ultimo.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                && campo_prueba(receptor)
                && campo_prueba(metodo)
            {
                return Some(format!("path|{receptor}::{metodo}"));
            }
        }
    }
    let prueba = match pasos {
        [Paso::Super { .. }] => Some(con_dueno("sup", &dueno)),
        [Paso::FreeReturn { name, module, .. }] => {
            let id = nombres.buscar(g, rel, module, name);
            match id {
                Some(id) if g.symbols.get(&id).is_some_and(|s| s.kind == "function") => {
                    propia(&dueno)
                }
                // `W.m()` nombra la clase; `w = W(); w.m()` llega con los
                // mismos pasos, y ahí el receptor es un objeto.
                Some(id)
                    if tipo.id.as_deref() == Some(id.as_str())
                        && (receptor.is_empty()
                            || receptor.rsplit('.').next() == Some(name.as_str())) =>
                {
                    Some(con_dueno("cls", &dueno))
                }
                _ => Some(con_dueno("var", &dueno)),
            }
        }
        // T-RUST-19GY devolución 2: `modulo.Base.m(...)` y
        // `paquete.modulo.Base.m(...)` nombran la clase igual que
        // `Base.m(...)`: la cadena sale de un nombre libre del módulo
        // y baja solo por campos hasta el tipo ya resuelto, cuyo
        // nombre es el último campo escrito. Misma prueba `cls|`.
        [Paso::FreeReturn { .. }, Paso::Field { .. }, ..]
            if (rel.ends_with(".py")
                || [".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".mts", ".cts"]
                    .iter()
                    .any(|e| rel.ends_with(e)))
                && tipo.id.is_some()
                && nombre_tipo.is_some_and(|t| {
                    matches!(pasos.last(), Some(Paso::Field { field, index: None }) if field == t)
                        && (receptor.is_empty() || receptor.rsplit('.').next() == Some(t))
                })
                && pasos[1..]
                    .iter()
                    .all(|p| matches!(p, Paso::Field { index: None, .. })) =>
        {
            Some(con_dueno("cls", &dueno))
        }
        _ => propia(&dueno),
    };
    // T-RUST-19GY devolución 3: el receptor escrito es el propio
    // objeto (`self`/`cls` en Python, `this` en TypeScript, `self`
    // en Rust). La etiqueta y el tipo de receptor no lo distinguen
    // de un parámetro anotado con la misma clase, así que la marca
    // viaja como segmento extra de la prueba (`propio`, o tras
    // `own|dueño`): `--orient` la lee para no contar la llamada
    // como llegada a una redefición cuando el método que la
    // contiene está redefinido en la cadena del destino. Las
    // pruebas `sup|`/`cls|`/`path|` ya dicen a dónde va la llamada
    // y no llevan la marca; la frase de `own|`/`var|` ignora el
    // segmento extra y las demás caen a la etiqueta como hoy.
    let es_propio = matches!(receptor, "self" | "cls" | "this");
    // T-RUST-19GZ paso 3: el lector TS/JS guarda el receptor escrito
    // `super` (la palabra clave, no una variable llamada así en otro
    // lenguaje). La marca viaja como segmento extra de la prueba,
    // como `propio` arriba: tras `own|`/`var|` la frase de la vista
    // lo ignora y sola cae a la etiqueta, así que el `why` no cambia;
    // `--orient` la lee para excluir la llamada de `reached_via` y
    // para reconocer la llamada a la versión superior aunque el
    // texto escrito parta `super` y `.m()` en líneas distintas (o
    // meta un comentario entre medio). No toca los `steps`: el
    // destino sigue siendo el que la cadena de la base directa da.
    // El `#` evita que un tipo con ese nombre (`own|<dueño>`) se
    // confunda con la marca: ningún nombre de tipo lo lleva.
    let es_super_kw = es_super_ts(rel, receptor);
    match prueba {
        Some(p) if es_propio && !p.starts_with("sup|") && !p.starts_with("cls|") && !p.starts_with("path|") => {
            Some(format!("{p}|propio"))
        }
        Some(p) if es_super_kw && !p.starts_with("sup|") && !p.starts_with("cls|") && !p.starts_with("path|") => {
            Some(format!("{p}|#super"))
        }
        None if es_propio => Some("propio|".to_owned()),
        None if es_super_kw => Some("#super|".to_owned()),
        otra => otra,
    }
}

fn origen(pasos: &[Paso], tipo: Option<&str>) -> &'static str {
    match pasos {
        // `Caja::nueva()` que devuelve una `Caja` la construye.
        [.., Paso::AssocReturn { owner, .. }] if Some(owner.as_str()) == tipo => "constructor",
        [Paso::Root { name, .. }] if name == "self" => "self",
        [Paso::Root { .. }] => "annotation",
        [Paso::FreeReturn { .. }] | [.., Paso::MethodReturn { .. } | Paso::AssocReturn { .. }] => {
            "return"
        }
        // Lo ligó un patrón; un campo leído por su nombre lleva su anotación.
        [.., Paso::Field { index: Some(_), .. }] => "field",
        _ => "annotation",
    }
}

/// El destino del sitio `(línea, método)` con ese receptor. Dos llamadas en
/// la misma línea se separan por su texto; si aun así discrepan, ninguna.
pub(crate) fn elegir<'a>(
    destinos: &'a Destinos,
    linea: i64,
    metodo: &str,
    receptor: &str,
) -> Option<&'a Destino> {
    let filas = destinos.get(&(linea, metodo.to_owned()))?;
    let mut iguales = filas
        .iter()
        .filter(|d| d.receptor.is_empty() || d.receptor == receptor);
    let primero = iguales.next()?;
    iguales.all(|d| d.metodos == primero.metodos).then_some(primero)
}

/// Los destinos distintos de `(línea, método)` cuando no se guarda el texto
/// del receptor: la línea los usa todos. `None`: no se sabe.
pub(crate) fn en_linea<'a>(
    destinos: &'a Destinos,
    linea: i64,
    metodo: &str,
) -> Option<Vec<&'a Destino>> {
    let filas = destinos.get(&(linea, metodo.to_owned()))?;
    let mut distintos: Vec<&Destino> = Vec::new();
    for d in filas.iter().filter(|d| !d.metodos.is_empty()) {
        if distintos.iter().all(|v| v.metodos != d.metodos) {
            distintos.push(d);
        }
    }
    Some(distintos)
}

/// Reparte los destinos de una línea entre sus sitios `x.m`: uno a cada uno,
/// y al último los que queden, para que cada llamada cuente una vez.
#[derive(Default)]
pub(crate) struct Turnos(HashMap<(i64, String), usize>);

impl Turnos {
    pub(crate) fn toca<'d, 'a>(
        &mut self,
        hechos: &crate::Facts,
        linea: i64,
        metodo: &str,
        ds: &'d [&'a Destino],
    ) -> &'d [&'a Destino] {
        if ds.len() < 2 {
            return ds;
        }
        let sitios = hechos.ref_sites.iter().filter(|s| s.0 == linea && s.1 == metodo).count();
        let vez = self.0.entry((linea, metodo.to_owned())).or_default();
        *vez += 1;
        let desde = (*vez - 1).min(ds.len() - 1);
        if *vez >= sitios { &ds[desde..] } else { &ds[desde..=desde] }
    }
}

/// Go: un nombre vive en su paquete, y un paquete es un directorio. Dos
/// declaraciones del mismo nombre en un paquete son variantes de compilación
/// del mismo símbolo: manda la primera.
pub(crate) struct NombresGo {
    modulo: Option<String>,
    por_dir: HashMap<String, HashMap<String, String>>,
}

impl NombresGo {
    pub(crate) fn nuevo(g: &Graph, modulo: Option<String>, es_go: &dyn Fn(&str) -> bool) -> Self {
        let mut por_dir: HashMap<String, HashMap<String, String>> = HashMap::new();
        for (sid, s) in &g.symbols {
            if !es_go(&s.file) || !g.top_level.contains(sid) || g.dueno.contains_key(sid) {
                continue;
            }
            let dir = crate::dir_de(&s.file).to_owned();
            let nombres = por_dir.entry(dir).or_default();
            // Lo del paquete manda sobre un homónimo de sus pruebas.
            let de_prueba = |sid: &str| g.symbols[sid].file.ends_with("_test.go");
            match nombres.get(&s.name) {
                Some(ya) if !de_prueba(ya) || de_prueba(sid) => {}
                _ => {
                    nombres.insert(s.name.clone(), sid.clone());
                }
            }
        }
        NombresGo { modulo, por_dir }
    }
}

impl NombresGo {
    /// El directorio de un paquete importado, si es de este módulo.
    fn dir_de<'a>(&self, modulo: &'a str) -> Option<&'a str> {
        let resto = modulo.strip_prefix(self.modulo.as_deref()?)?;
        resto
            .strip_prefix('/')
            .or_else(|| resto.is_empty().then_some(""))
    }
}

impl Nombres for NombresGo {
    fn buscar(&self, _g: &Graph, rel: &str, modulo: &str, nombre: &str) -> Option<String> {
        let dir = if modulo.is_empty() { crate::dir_de(rel) } else { self.dir_de(modulo)? };
        self.por_dir.get(dir)?.get(nombre).cloned()
    }

    fn es_externo(&self, _g: &Graph, _rel: &str, modulo: &str, _nombre: &str) -> bool {
        !modulo.is_empty() && self.modulo.is_some() && self.dir_de(modulo).is_none()
    }

    fn cumple_por_forma(&self) -> bool {
        true
    }

    fn a_la_vista(&self, rel: &str, archivo: &str) -> bool {
        !archivo.ends_with("_test.go") || rel.ends_with("_test.go")
    }
}

/// TypeScript y JavaScript: un nombre vive en su archivo, y un import lo trae
/// de otro, quizá a través de varios reexportes.
pub(crate) struct NombresTs<'a> {
    ctx: RefCell<&'a mut TsCtx>,
    /// Lo que cada archivo declara a nivel de módulo; un método no se nombra
    /// suelto. `None`: el nombre está dos veces.
    por_archivo: HashMap<String, HashMap<String, Option<String>>>,
    /// Variables de módulo con tipo conocido que no son símbolos.
    variables: HashMap<&'a str, BTreeSet<&'a str>>,
    vistos: RefCell<HashMap<(String, String, String), Option<String>>>,
}

impl<'a> NombresTs<'a> {
    pub(crate) fn nuevo(
        g: &Graph,
        ctx: &'a mut TsCtx,
        hechos: &'a BTreeMap<String, FileFacts>,
        es_ts: &dyn Fn(&str) -> bool,
    ) -> Self {
        let mut por_archivo: HashMap<String, HashMap<String, Option<String>>> = HashMap::new();
        for (rel, ids) in g.by_file.iter().filter(|(rel, _)| es_ts(rel)) {
            let nombres = por_archivo.entry(rel.clone()).or_default();
            for sid in ids.iter().filter(|s| g.top_level.contains(*s) && !g.dueno.contains_key(*s)) {
                let Some(s) = g.symbols.get(sid) else { continue };
                nombres
                    .entry(s.name.clone())
                    .and_modify(|v| *v = None)
                    .or_insert_with(|| Some(sid.clone()));
            }
        }
        let variables = hechos
            .iter()
            .map(|(rel, f)| {
                let sueltas = f.fn_returns.iter().filter(|r| r.owner.is_empty());
                (rel.as_str(), sueltas.map(|r| r.name.as_str()).collect())
            })
            .collect();
        NombresTs { ctx: RefCell::new(ctx), por_archivo, variables, vistos: RefCell::default() }
    }

    /// Lo que declara el archivo mismo con ese nombre.
    fn propio(&self, rel: &str, nombre: &str) -> Option<String> {
        if let Some(hay) = self.por_archivo.get(rel).and_then(|m| m.get(nombre)) {
            return hay.clone();
        }
        let suelta = self.variables.get(rel)?.contains(nombre);
        suelta.then(|| format!("{rel}#{nombre}"))
    }

    fn importado(&self, g: &Graph, rel: &str, modulo: &str, nombre: &str) -> Option<String> {
        let mut ctx = self.ctx.borrow_mut();
        let mut resolver = |rel: &str, spec: &str, nombre: &str| {
            crate::resolver_spec_ts(rel, spec, g, &mut Some(&mut **ctx), Some(nombre))
        };
        let mut pila = vec![(resolver(rel, modulo, nombre)?, nombre.to_owned())];
        let mut vistos: BTreeSet<(String, String)> = BTreeSet::new();
        while let Some((archivo, buscado)) = pila.pop() {
            if vistos.len() > crate::TOPE_REEXPORT * TOPE_PASOS
                || !vistos.insert((archivo.clone(), buscado.clone()))
            {
                continue;
            }
            let local = match buscado.as_str() {
                "default" => g.default_exports.get(&archivo).and_then(|n| n.first()).or(Some(&buscado)),
                b => g.export_aliases.get(&archivo).and_then(|m| m.get(b)).or(Some(&buscado)),
            };
            if let Some(id) = local.and_then(|n| self.propio(&archivo, n)) {
                return Some(id);
            }
            for (exp, orig, spec) in g.reexports.get(&archivo).into_iter().flatten() {
                let sigue = match (exp.as_str(), orig.as_str()) {
                    ("*", _) if buscado != "default" => &buscado,
                    (e, o) if e == buscado && o != "*" => orig,
                    _ => continue,
                };
                if let Some(sig) = resolver(&archivo, spec, sigue) {
                    pila.push((sig, sigue.clone()));
                }
            }
        }
        None
    }
}

impl Nombres for NombresTs<'_> {
    fn buscar(&self, g: &Graph, rel: &str, modulo: &str, nombre: &str) -> Option<String> {
        if modulo.is_empty() {
            return self.propio(rel, nombre);
        }
        let clave = (rel.to_owned(), modulo.to_owned(), nombre.to_owned());
        if let Some(hit) = self.vistos.borrow().get(&clave) {
            return hit.clone();
        }
        let id = self.importado(g, rel, modulo, nombre);
        self.vistos.borrow_mut().insert(clave, id.clone());
        id
    }

    fn es_externo(&self, g: &Graph, rel: &str, modulo: &str, nombre: &str) -> bool {
        if modulo.is_empty() {
            // Un nombre que nadie declara aquí es del lenguaje (`Date`).
            return !nombre.is_empty() && !g.by_name.contains_key(nombre);
        }
        self.ctx.borrow_mut().es_externo_cierto(rel, modulo)
    }
}

/// Rust: un nombre vive en su módulo, y la ruta escrita lo dice. Un reexporte
/// o un `use m::*` lo trae de otro: vale si en el proyecto hay uno solo.
pub(crate) struct NombresRs<'a> {
    ctx: &'a RsCtx,
    /// Lo que no es método, por nombre: su módulo y su símbolo.
    por_nombre: HashMap<&'a str, Vec<(&'a str, String)>>,
    /// Primeros segmentos de los módulos del proyecto.
    cabezas: BTreeSet<String>,
    /// T-RUST-19FX: lo que la cadena de alias/reexportes decidió por
    /// `(archivo, módulo escrito, nombre)`, memoizado una vez por
    /// archivo: hay proyectos con millones de consultas y la cadena
    /// no depende del sitio, solo del archivo que escribe la ruta.
    por_alias: Mutex<HashMap<(String, String, String), Option<String>>>,
    /// T-RUST-19FZ: ids de los alias de tipo declarados en el
    /// proyecto (hechos `type_aliases`), para seguir su `<base>`.
    alias_ids: std::collections::HashSet<String>,
}

impl<'a> NombresRs<'a> {
    pub(crate) fn nuevo(
        g: &Graph,
        ctx: &'a RsCtx,
        hechos: &'a BTreeMap<String, FileFacts>,
        es_rs: &dyn Fn(&str) -> bool,
    ) -> Self {
        let mut por_nombre: HashMap<&str, Vec<(&str, String)>> = HashMap::new();
        let mut cabezas = BTreeSet::new();
        let mut sin_simbolo = Vec::new();
        for (rel, f) in hechos.iter().filter(|(rel, _)| es_rs(rel)) {
            let metodos: BTreeSet<(u32, &str)> =
                f.types.method_owners.iter().map(|m| (m.line, m.name.as_str())).collect();
            for s in &f.symbols {
                cabezas.extend(s.module.split("::").next().map(str::to_owned));
                let sid = format!("{rel}:{}:{}", s.line, s.name);
                if !metodos.contains(&(s.line, s.name.as_str())) && g.symbols.contains_key(&sid) {
                    por_nombre.entry(&s.name).or_default().push((&s.module, sid));
                }
            }
            // Un tipo que escribió una macro no es un símbolo, pero su `impl`
            // está en su módulo.
            let modulos: BTreeSet<&str> = f.symbols.iter().map(|s| s.module.as_str()).collect();
            let duenos: BTreeSet<&str> =
                f.types.method_owners.iter().map(|m| m.owner.as_str()).collect();
            for dueno in duenos {
                let dueno = dueno.split('<').next().unwrap_or(dueno);
                let (modulo, nombre) = dueno.rsplit_once("::").unwrap_or(("", dueno));
                if modulos.contains(modulo)
                    && !f.symbols.iter().any(|s| s.name == nombre && s.module == modulo)
                {
                    sin_simbolo.push((modulo, nombre, format!("{rel}#{nombre}")));
                }
            }
        }
        for (modulo, nombre, id) in sin_simbolo {
            let ya = por_nombre.entry(nombre).or_default();
            if ya.iter().all(|(m, _)| *m != modulo) {
                ya.push((modulo, id));
            }
        }
        let mut alias_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        for (rel, f) in hechos.iter().filter(|(rel, _)| es_rs(rel)) {
            for a in &f.type_aliases {
                let sid = format!("{rel}:{}:{}", a.line, a.name);
                if g.symbols.contains_key(&sid) {
                    alias_ids.insert(sid);
                }
            }
        }
        NombresRs {
            ctx,
            por_nombre,
            cabezas,
            por_alias: Mutex::new(HashMap::new()),
            alias_ids,
        }
    }
}

/// El archivo de un id, también el de un tipo sin símbolo (`archivo#Tipo`).
fn archivo_de<'g>(g: &'g Graph, id: &'g str) -> &'g str {
    match g.symbols.get(id) {
        Some(s) => &s.file,
        None => id.split_once('#').map_or(id, |(archivo, _)| archivo),
    }
}

impl<'a> NombresRs<'a> {
    /// T-RUST-19FW: el símbolo de la ruta real que un comodín decidió
    /// (`modulo::nombre`): el de este archivo si hay varios en el
    /// módulo, o el único en ese módulo.
    fn en_ruta_real(&self, g: &Graph, rel: &str, real: &str) -> Option<String> {
        let (rmod, rname) = match real.rsplit_once("::") {
            Some((m, n)) => (m, n),
            None => ("", real),
        };
        let hits: Vec<_> = self
            .por_nombre
            .get(rname)?
            .iter()
            .filter(|(m, _)| *m == rmod)
            .collect();
        let mio = hits.iter().find(|(_, id)| archivo_de(g, id) == rel);
        mio.map(|(_, id)| id.clone()).or_else(|| match hits.as_slice() {
            [uno] => Some(uno.1.clone()),
            _ => None,
        })
    }

    /// T-RUST-19FX (fila 6): el primer segmento de `modulo` entra por
    /// un comodín del módulo del archivo (`use super::*` trae el
    /// módulo `util`): la ruta real es la de ese módulo más el resto
    /// de la escrita. Lo declarado o importado por nombre en el
    /// archivo tapa al comodín en la propia tabla, y acá solo se
    /// afirma si el símbolo existe en la ruta real.
    fn por_globo_cabeza(
        &self,
        g: &Graph,
        rel: &str,
        modulo: &str,
        nombre: &str,
    ) -> Option<String> {
        if !self.ctx.glob_tiene_contextos(rel) {
            return None;
        }
        let (primero, resto) = match modulo.split_once("::") {
            Some((p, r)) => (p, Some(r)),
            None => (modulo, None),
        };
        let real_mod = self.ctx.glob_cabeza_en_archivo(rel, primero)?;
        let mut ruta = real_mod;
        if let Some(r) = resto {
            ruta.push_str("::");
            ruta.push_str(r);
        }
        ruta.push_str("::");
        ruta.push_str(nombre);
        self.en_ruta_real(g, rel, &ruta)
    }

    /// T-RUST-19FX (filas 1 a 4 y 7): la ruta escrita llega por una
    /// cadena de `pub use`/alias hasta el módulo que declara el tipo.
    /// Se sigue con el único mapa que ya existía, una vez por
    /// `(archivo, módulo, nombre)`; dos destinos distintos no afirman
    /// nada y lo que no resuelve cae a las vías de siempre.
    fn por_alias(
        &self,
        g: &Graph,
        rel: &str,
        modulo: &str,
        nombre: &str,
    ) -> Option<String> {
        let clave = (rel.to_owned(), modulo.to_owned(), nombre.to_owned());
        {
            let cache = match self.por_alias.lock() {
                Ok(c) => c,
                Err(p) => p.into_inner(),
            };
            if let Some(hit) = cache.get(&clave) {
                return hit.clone();
            }
        }
        let ruta = if modulo.is_empty() {
            nombre.to_owned()
        } else {
            format!("{modulo}::{nombre}")
        };
        let parada = self.ctx.alias_real_unico(rel, &ruta).and_then(|real| {
            if real == ruta {
                None
            } else {
                let norm = self.ctx.normalizar_ruta(&real);
                self.en_ruta_real(g, rel, &norm)
            }
        });
        let mut cache = match self.por_alias.lock() {
            Ok(c) => c,
            Err(p) => p.into_inner(),
        };
        cache.insert(clave, parada.clone());
        parada
    }
}

impl Nombres for NombresRs<'_> {
    fn buscar(&self, g: &Graph, rel: &str, modulo: &str, nombre: &str) -> Option<String> {
        // T-RUST-19FW: `*` es la marca del extractor de que el nombre
        // viene de un comodín en este archivo; lo que ese comodín
        // nombra (una sola respuesta) manda sobre el homónimo suelto.
        if modulo == "*" {
            if let Some(real) = self.ctx.glob_en_archivo(rel, nombre) {
                if let Some(id) = self.en_ruta_real(g, rel, &real) {
                    return Some(id);
                }
            }
            let todos = self.por_nombre.get(nombre)?;
            return match todos.as_slice() {
                [uno] => Some(uno.1.clone()),
                _ => None,
            };
        }
        let todos = self.por_nombre.get(nombre)?;
        let unico = |ids: Vec<&(&str, String)>| match ids.as_slice() {
            [uno] => Some(uno.1.clone()),
            _ => None,
        };
        let en = |m: &str| -> Vec<&(&str, String)> {
            todos.iter().filter(|(modulo, _)| *modulo == m).collect()
        };
        // Sin módulo no hay primer segmento que traducir: normalizar
        // era una búsqueda de más en cada nombre pelado.
        let modulo = if modulo.is_empty() {
            std::borrow::Cow::Borrowed(modulo)
        } else {
            self.ctx.normalizar_modulo_en(Some(rel), modulo)
        };
        let aqui = en(&modulo);
        if !aqui.is_empty() {
            // Dos declaraciones en un módulo son variantes de compilación o
            // archivos cuya ruta no dice el módulo: manda la de este archivo.
            let mio = aqui.iter().find(|(_, id)| archivo_de(g, id) == rel);
            return mio.map(|(_, id)| id.clone()).or_else(|| unico(aqui));
        }
        // T-RUST-19FW: un nombre pelado que el comodín del módulo del
        // archivo trae a un único destino se resuelve como si estuviera
        // escrito; lo demás sigue por las vías de siempre.
        if modulo.is_empty() {
            if let Some(real) = self.ctx.glob_nombre_en_archivo(rel, nombre) {
                if let Some(id) = self.en_ruta_real(g, rel, &real) {
                    return Some(id);
                }
            }
        }
        // T-RUST-19FX: el primer segmento puede llegar por un comodín
        // del módulo del archivo (un módulo traído por `use super::*`),
        // con la misma regla de lo escrito gana de la tabla.
        if !modulo.is_empty() {
            if let Some(id) = self.por_globo_cabeza(g, rel, &modulo, nombre) {
                return Some(id);
            }
        }
        let ruta = if modulo.is_empty() { nombre.to_owned() } else { format!("{modulo}::{nombre}") };
        if self.ctx.ruta_externa(rel, &ruta) {
            return None;
        }
        // T-RUST-19FX: una cadena de `pub use`/alias lleva la ruta
        // escrita al módulo que declara el tipo; visible como en
        // `alias_de`, con tope contra ciclos y dos destinos dudosos.
        if let Some(id) = self.por_alias(g, rel, &modulo, nombre) {
            return Some(id);
        }
        // `mod tests { use super::*; }`: el tipo es del módulo de fuera.
        let mut fuera = modulo.as_ref();
        while let Some((padre, _)) = fuera.rsplit_once("::") {
            fuera = padre;
            if let Some(id) = unico(en(padre)) {
                return Some(id);
            }
        }
        // Un reexporte: el tipo vive más adentro del módulo escrito, o en
        // otro sitio del proyecto si no hay más que uno.
        let cabeza = modulo.split("::").next().unwrap_or("");
        if !modulo.is_empty() && !self.cabezas.contains(cabeza) {
            return None;
        }
        let dentro = format!("{modulo}::");
        unico(todos.iter().filter(|(m, _)| m.starts_with(&dentro)).collect())
            .or_else(|| unico(todos.iter().collect()))
    }

    fn es_externo(&self, _g: &Graph, rel: &str, modulo: &str, nombre: &str) -> bool {
        self.ctx.ruta_externa(rel, &format!("{modulo}::{nombre}"))
    }

    fn sin_contexto(&self, rel: &str, ruta: &str) -> Option<String> {
        (!ruta.starts_with("*::"))
            .then(|| self.ctx.normalizar_ruta_en(Some(rel), ruta).into_owned())
    }

    fn es_alias_de_tipo(&self, _g: &Graph, id: &str) -> bool {
        self.alias_ids.contains(id)
    }

    fn de_biblioteca(&self, metodo: &str, marcas: usize) -> Option<usize> {
        let en_contenedor = marcas > 0;
        match metodo {
            "clone" | "as_ref" | "as_mut" | "by_ref" | "to_owned" | "borrow" | "borrow_mut"
                if !en_contenedor =>
            {
                Some(0)
            }
            "default" | "from" | "into_inner" if !en_contenedor => Some(0),
            _ if !en_contenedor => None,
            "clone" | "as_ref" | "as_mut" | "as_deref" | "as_deref_mut" | "cloned" | "copied"
            | "to_owned" | "to_vec" | "iter" | "iter_mut" | "into_iter" | "values" | "values_mut"
            | "into_values" | "drain" | "rev" | "skip" | "take" | "step_by" | "chain" | "peekable"
            | "enumerate" | "filter" | "inspect" | "skip_while" | "take_while" | "fuse" | "by_ref"
            | "first" | "first_mut" | "last" | "last_mut" | "get" | "get_mut" | "next"
            | "next_back" | "nth" | "peek" | "pop" | "pop_front" | "pop_back" | "front"
            | "front_mut" | "back" | "back_mut" | "remove" | "find" | "max_by_key" | "min_by_key"
            | "max_by" | "min_by" | "ok" | "ok_or" | "ok_or_else" | "or" | "or_else" | "map_err"
            | "context" | "with_context" | "lock" | "read" | "write" | "try_lock" | "upgrade"
            | "entry" | "as_slice" | "replace" | "insert" => Some(0),
            "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else" | "unwrap_or_default"
            | "borrow" | "borrow_mut" | "or_default" | "or_insert" | "or_insert_with"
            | "get_or_insert_with" | "get_or_init" => Some(1),
            _ => None,
        }
    }
}

/// Python: un nombre vive en su archivo, propio o traído por un import, y un
/// módulo también es un objeto (`import pk.dom as d; d.f()`).
pub(crate) struct NombresPy<'a> {
    /// Lo que cada archivo declara en su nivel de módulo.
    por_archivo: HashMap<&'a str, HashMap<&'a str, String>>,
    enlaces: &'a BTreeMap<String, Vec<mcview_facts::PyImport>>,
    /// Ruta punteada → archivos.
    modulos: &'a BTreeMap<String, Vec<String>>,
    archivos: &'a BTreeMap<String, FileFacts>,
}

/// Delante del archivo, en el id de un módulo usado como objeto.
const MODULO: &str = "modulo:";

impl<'a> NombresPy<'a> {
    pub(crate) fn nuevo(
        g: &Graph,
        archivos: &'a BTreeMap<String, FileFacts>,
        enlaces: &'a BTreeMap<String, Vec<mcview_facts::PyImport>>,
        modulos: &'a BTreeMap<String, Vec<String>>,
        es_py: &dyn Fn(&str) -> bool,
    ) -> Self {
        let mut por_archivo: HashMap<&str, HashMap<&str, String>> = HashMap::new();
        for (rel, f) in archivos.iter().filter(|(rel, _)| es_py(rel)) {
            let tabla = por_archivo.entry(rel).or_default();
            for r in f.types.fn_returns.iter().filter(|r| r.owner.is_empty()) {
                tabla.insert(&r.name, format!("{rel}:{}:{}", r.line, r.name));
            }
            // Dos declaraciones del mismo nombre: vale la última, como al
            // ejecutar el archivo.
            for s in &f.symbols {
                let sid = format!("{rel}:{}:{}", s.line, s.name);
                if g.top_level.contains(&sid) {
                    tabla.insert(&s.name, sid);
                }
            }
        }
        NombresPy { por_archivo, enlaces, modulos, archivos }
    }

    /// El archivo de un módulo, si es uno solo.
    fn archivo(&self, modulo: &str, desde: &str) -> Option<String> {
        let existe = |a: &str| self.archivos.contains_key(a);
        match crate::archivos_modulo_py(modulo, desde, self.modulos, &existe).as_slice() {
            [uno] => Some(uno.clone()),
            _ => None,
        }
    }

    /// Lo que `nombre` es en `archivo`, siguiendo sus imports.
    fn en_archivo(&self, archivo: &str, nombre: &str, tope: u8) -> Option<String> {
        if nombre.is_empty() {
            return Some(format!("{MODULO}{archivo}"));
        }
        if let Some(id) = self.por_archivo.get(archivo).and_then(|t| t.get(nombre)) {
            return Some(id.clone());
        }
        let tope = tope.checked_sub(1)?;
        let enlaces = self.enlaces.get(archivo).map(Vec::as_slice).unwrap_or_default();
        let nombrado = enlaces.iter().filter(|l| l.local == nombre && l.imported != "*");
        let estrella = enlaces.iter().filter(|l| l.imported == "*");
        nombrado
            .map(|l| (l.spec.as_str(), l.imported.as_str()))
            .chain(estrella.map(|l| (l.spec.as_str(), nombre)))
            .find_map(|(modulo, nombre)| self.en_modulo(archivo, modulo, nombre, tope))
            // Un paquete da sus submódulos.
            .or_else(|| {
                archivo.ends_with("__init__.py").then(|| {
                    Some(format!("{MODULO}{}", self.archivo(&format!(".{nombre}"), archivo)?))
                })?
            })
    }

    fn en_modulo(&self, desde: &str, modulo: &str, nombre: &str, tope: u8) -> Option<String> {
        if let Some(archivo) = self.archivo(modulo, desde) {
            if let Some(id) = self.en_archivo(&archivo, nombre, tope) {
                return Some(id);
            }
        }
        // `from pk import dom`: el nombre es un módulo.
        let punto = if modulo.ends_with('.') { "" } else { "." };
        (!nombre.is_empty())
            .then(|| self.archivo(&format!("{modulo}{punto}{nombre}"), desde))?
            .map(|a| format!("{MODULO}{a}"))
    }
}

impl Nombres for NombresPy<'_> {
    fn buscar(&self, _g: &Graph, rel: &str, modulo: &str, nombre: &str) -> Option<String> {
        if modulo.is_empty() {
            self.en_archivo(rel, nombre, TOPE_BASES)
        } else {
            self.en_modulo(rel, modulo, nombre, TOPE_BASES)
        }
    }

    fn es_externo(&self, _g: &Graph, _rel: &str, modulo: &str, nombre: &str) -> bool {
        // Una clase de fuera construye algo de fuera; una función puede
        // devolver lo que se le pasó.
        let propio = || {
            let mut hasta = modulo;
            loop {
                if self.modulos.contains_key(hasta) {
                    return true;
                }
                match hasta.rsplit_once('.') {
                    Some((antes, _)) => hasta = antes,
                    None => return false,
                }
            }
        };
        modulo == "builtins"
            || (!modulo.is_empty()
                && !modulo.starts_with('.')
                && nombre.starts_with(char::is_uppercase)
                && !propio())
    }

    fn de_biblioteca(&self, metodo: &str, marcas: usize) -> Option<usize> {
        match (metodo, marcas) {
            // Una lista lleva una marca y un diccionario dos. Esto
            // queda para cuando no se conoce la secuencia (T-RUST-19GC).
            ("[]" | "pop", 1 | 2) => Some(marcas),
            ("get" | "setdefault", 2) => Some(2),
            ("values", 2) => Some(1),
            ("copy", _) => Some(0),
            ("__enter__" | "__aenter__", 0 | 1) => Some(marcas),
            ("popleft", 1) => Some(1),
            _ => None,
        }
    }

    /// T-RUST-19GC: por el primer contenedor: una lista abre 1 marca
    /// y un diccionario (dos marcas `{}`), 2; `values` de un dict abre
    /// solo la primera, y recorrerla abre la que queda.
    fn abre_contenedor(&self, metodo: &str, contenedores: &[u8]) -> Option<usize> {
        let primero = *contenedores.first()?;
        let es_dict = primero == 1 && contenedores.get(1) == Some(&1);
        match metodo {
            "[]" | "pop" => {
                if es_dict {
                    Some(2)
                } else if primero == 0 {
                    Some(1)
                } else {
                    None
                }
            }
            "get" | "setdefault" if es_dict => Some(2),
            "values" if es_dict => Some(1),
            _ => None,
        }
    }

    fn modulo_de<'b>(&self, id: &'b str) -> Option<&'b str> {
        id.strip_prefix(MODULO)
    }

    fn orden_c3(&self) -> bool {
        true
    }
}
