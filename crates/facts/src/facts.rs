//! Per-file facts contract: the serializable mirror of Python's
//! `extraction/core.py:FileFacts`.
//!
//! The boundary is the same one Python draws on purpose: nothing here depends
//! on the config or on another file, because that is what makes an entry
//! reusable across builds. `src` and the AST tree do not cross — they are not
//! fields at all in Rust, so they cannot leak.
//!
//! Determinism: maps are `BTreeMap`, and the entry lists Python keeps as dicts
//! (`locales`, `branches`, `decorators`) are vectors sorted by their key
//! (`(line, name)` / `line`). `symbols` and `ref_sites` keep walk order — that
//! order is information (it is the order the extractor met them), not noise.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One inventory entry: `(name, kind, line, end)` in walk order, plus the
/// qualified defining module (`T-RUST-04Q`): the crate-rooted path of the
/// module that defines the symbol (`relay_engine::lanzador::real` for
/// `crates/relay-engine/src/lanzador/real.rs`, `relay_avisos` for a
/// `src/lib.rs`, `util` for a crates-less `src/util.rs`). `""` when the
/// extractor did not know the file's place (unregistered entry points).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolFact {
    pub name: String,
    /// `function` | `class` on the Python side; TS adds `type`.
    pub kind: String,
    pub line: u32,
    pub end: u32,
    #[serde(default)]
    pub module: String,
}

/// Names bound in one function's scope (its own plus inherited closures).
/// Sorted by `(line, name)` in the vector; `names` sorted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocaleScope {
    pub line: u32,
    pub name: String,
    pub names: Vec<String>,
}

/// One branch mark: line → `"cond#branch"`, file-relative. Sorted by line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BranchMark {
    pub line: u32,
    pub mark: String,
}

/// Marca en `RefSite::path` de un sitio Python `globals()["nombre"]` /
/// `globals().get("nombre")` (T-RUST-19DB): el grafo lo resuelve solo contra
/// el símbolo de nivel de módulo `nombre` del mismo archivo, nunca contra
/// homónimos de otros archivos.
pub const PY_GLOBALS_REF_PATH: &str = "<module-globals>";

/// Prefijo en `RefSite::path` de un sitio TypeScript cuyo nombre llega de
/// un módulo ajeno por una vía que el grafo no resuelve por módulo
/// (miembro de un namespace o de un `require`, nombre ligado por un
/// `require` desestructurado, cláusula de reexportación) (T-RUST-19FA):
/// lo que sigue al prefijo es el especificador crudo. El prefijo solo
/// marca el origen —sin él, un `path` pelado dispara la resolución por
/// módulo de 19B/19C— y el grafo decide: si el especificador es con
/// certeza un paquete externo, el sitio no llega a símbolos de otros
/// archivos; si no, el sitio se resuelve exactamente como hoy.
pub const TS_SPEC_PATH_PREFIX: &str = "<ts-spec>:";

/// Sitio `NS.Tipo`: sigue `spec|importado|clase|ns`; uso firme indirecto, nunca arista.
pub const NS_TYPE_PATH_PREFIX: &str = "<ns-type>:";

/// Prefix in `RefSite::origin` of a TypeScript member site `X.m` whose `X`
/// is a named import; the exported name of `X` follows. The module itself
/// travels in `path` ([`TS_SPEC_PATH_PREFIX`]).
pub const MEMBER_OF_ORIGIN_PREFIX: &str = "member-of:";

/// Prefijo en `RefSite::path` de un sitio `valor.nombre` cuyo receptor
/// tiene origen conocido sin especificador de módulo que decidir
/// (T-RUST-19FG): una tabla constante local (`API.f` con
/// `const API = { f }`), un módulo propio relativo en TS, o un módulo
/// importado por vía relativa en Python. Lo que sigue al prefijo es el
/// nombre del receptor o la vía escrita, solo como marca: el grafo
/// trata el receptor como conocido (el acceso calificado sí puede ser
/// un uso firme de una función libre) y no resuelve por módulo.
pub const KNOWN_RECEIVER_PATH_PREFIX: &str = "<known-receiver>:";

/// Prefijo en `RefSite::path` de un sitio Python `valor.nombre` cuyo
/// receptor raíz viene ligado por un import absoluto de este archivo
/// (T-RUST-19FG): lo que sigue es la ruta de módulo punteada de la que
/// cuelga el acceso (el módulo ligado más los atributos intermedios).
/// El grafo decide: si algún prefijo de esa ruta es un módulo del
/// proyecto, el receptor es propio y conocido; si ninguno lo es, el
/// miembro viene con certeza de un paquete externo y no es uso de
/// ningún símbolo propio.
pub const PY_MODULE_PATH_PREFIX: &str = "<py-module>:";

/// Prefijo en `RefSite::path` de un sitio Python cuyo nombre llega ligado
/// por un `from <módulo> import <nombre>` de este archivo (T-RUST-19FJ):
/// lo que sigue es una lista separada por `;` de entradas
/// `especificador|importado`, donde el especificador es la ruta de módulo
/// punteada tal como se escribió (absoluta, o relativa con los puntos
/// iniciales: `.impl`, `..x`, `.`) y `importado` es el nombre original en
/// ese módulo (`"*"` en un import estrella, donde el buscado es el propio
/// nombre del sitio). El extractor ya decidió ámbito y sombreado: solo
/// marca el sitio cuando el enlace del ámbito más cercano que liga el
/// nombre es ese import. El grafo decide: si el módulo resuelve a un
/// archivo propio, el destino es el símbolo que ese módulo declara o
/// reexporta, y ninguno otro; si no resuelve, el sitio sigue por el pase
/// por nombre como hasta hoy.
pub const PY_IMPORT_PATH_PREFIX: &str = "<py-import>:";

/// Valor de `RefSite::origin` (T-RUST-19GT) que marca, en la fila
/// Python, la propia sentencia `import`/`from … import …` cuando vive
/// dentro de una función (no a nivel de archivo ni de clase); el
/// extractor de Rust reutiliza la misma marca para el `use` dentro
/// de una función desde T-RUST-19GU (no a nivel de archivo ni de
/// `mod`). El grafo la enlaza igual que hoy (la arista no cambia),
/// pero la anota
/// como sitio de import, no como uso real del nombre, para que
/// `--orient`/`--impact` no la cuenten como uso firme cuando la
/// función nunca usa lo importado.
/// T-RUST-19GT (devolución): el extractor decide además si el nombre
/// que liga el import se lee en el cuerpo propio de la función y lo
/// lleva en esta misma marca: `import+<línea>` es la primera lectura
/// propia (o la propia sentencia si el caso es dudoso: `import a.b`
/// sin alias o `import *`, firmes como hoy) e `import~<líneas>`
/// lista las lecturas en funciones/clases anidadas separadas por
/// comas. Sin sufijo no hay lectura alguna. Solo el grafo lee el
/// sufijo; ningún otro consumidor lo interpreta.
pub const PY_IMPORT_STMT_ORIGIN: &str = "import";

/// Prefijo en `RefSite::path` de un sitio `valor.nombre` cuyo
/// receptor es un valor de origen desconocido (T-RUST-19FG): un
/// parámetro o local, el resultado de una llamada, un global no
/// declarado en el archivo. Lo que sigue al prefijo es el nombre del
/// receptor cuando lo hay, solo como marca: el grafo deja ambiguo el
/// sitio si su único destino en firme sería una función libre. Sin
/// la marca, el sitio se resuelve como hasta hoy (hechos anteriores
/// a la marca conservan su lectura).
/// T-RUST-19FK (since 0.7.0): la misma ambigüedad cubre una clase,
/// un tipo o una constante de nivel superior como destino único, y
/// en Python todo acceso por atributo que no resolvió directo
/// contra un módulo propio (el receptor no lleva por sí solo al
/// destino).
/// T-RUST-19GE: en Python el sufijo puede ser `ext:<ruta>` cuando el
/// extractor vio, antes del sitio y en el mismo ámbito, que el
/// receptor viene de fuera con certeza (ligadura a una llamada o a
/// un atributo de un import absoluto, o a un builtin); la ruta viaja
/// tal como se escribió y el grafo confirma que ningún prefijo es
/// módulo del proyecto. Sin ese sufijo —un parámetro sin tipo— el
/// sitio se lee como hasta hoy.
pub const UNKNOWN_RECEIVER_PATH_PREFIX: &str = "<unknown-receiver>:";

/// One reference site `(line, name, fuerza, lexico)` in walk order, plus
/// the resolved qualified path (`T-RUST-04Q`): what the written path names
/// once `super::`/`self::`/`crate::`, the file's `use` map and child
/// modules are resolved against the caller's own module
/// (`super::real::cita` in `lanzador::encolar_reglas` →
/// `relay_engine::lanzador::real::cita`). `""` when the written path names
/// nothing resolvable per-file (bare unknown, `Self::`, `super::` past the
/// root): the consumer falls back to the bare name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RefSite {
    pub line: u32,
    pub name: String,
    /// Evidence weight: `1.0` lexical, `0.25` attribute (Python's
    /// `ATTRIBUTE_WEIGHT`).
    pub fuerza: f64,
    pub lexico: bool,
    #[serde(default)]
    pub path: String,
    /// T-RUST-19BE: procedencia del receptor que el extractor ya usó al
    /// sintetizar `path` para una llamada por receptor: `annotation`
    /// (tipo escrito en parámetro o `let`), `constructor` (`T::f(..)` que
    /// devuelve `Self`/`T`, o literal de struct), `return` (función libre
    /// o método con retorno declarado), `self`, `trait` (borde `dyn`,
    /// genérico acotado o `impl Trait`) o `field` (campo de patrón
    /// tipado en este archivo). `""` en todo lo demás (ruta escrita,
    /// nombre pelado, otros lenguajes): el grafo decide ahí. En Python
    /// y en Rust, [`PY_IMPORT_STMT_ORIGIN`] marca la sentencia de
    /// import dentro de una función (T-RUST-19GT/T-RUST-19GU).
    /// Excepción
    /// T-RUST-19FG: en la fila TypeScript, `"object-key"` marca la clave
    /// de un par de objeto literal (`{ ok: true }`), que no es uso de
    /// ningún símbolo; el grafo omite ese sitio entero. Se omite si
    /// está vacío para que los hechos existentes lean igual.
    /// T-RUST-19FK (since 0.7.0): en la misma fila, `"decl-name"`
    /// marca el nombre de una declaración —miembro de enum,
    /// propiedad o método de clase/interfaz/tipo, ligadura de
    /// parámetro, `catch` o desestructuración— que nombra lo que se
    /// está creando y no al homónimo de otro archivo; el grafo omite
    /// ese sitio entero, igual que la clave.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub origin: String,
    /// T-RUST-19BE (rework ronda 1): the extractor marked this site as an
    /// actual invocation (`f()`, `x.m()`, `T::f()`, a macro invocation),
    /// as opposed to a type, field, import or bare-name read. Only call
    /// sites are listed by `--calls`; every site still resolves into
    /// graph edges either way. Omitted when false so non-call facts keep
    /// their previous shape.
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_call: bool,
}

/// Decorator names for one def/class. Sorted by `(line, name)`; the inner
/// list keeps decorator order as written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DecoratorEntry {
    pub line: u32,
    pub name: String,
    pub decorators: Vec<String>,
}

/// One function symbol's skeleton: the shape of its body with names and
/// literals erased (`T-RUST-04S`), `None` when the symbol has no body (a
/// trait declaration, an `extern` signature). Sorted by `(line, name)` in
/// the vector; the consumer applies its own minimum-statements rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkeletonEntry {
    pub line: u32,
    pub name: String,
    pub skeleton: Option<String>,
}

/// One nested block inside a function. `line`/`name` key the enclosing
/// symbol (the decorators precedent); `start` is the block's own line
/// (the `Fragment` loc); `label` names the unit (`if`, `else`, `caso0`,
/// `for`, `while`, `loop`, `closure`). The skeleton shares the function
/// shape language. Sorted by walk order in the vector.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlockEntry {
    pub line: u32,
    pub name: String,
    pub label: String,
    pub start: u32,
    pub skeleton: String,
}

/// One static value import binding (T-RUST-19C): the LOCAL name the file
/// binds and what it names — the ORIGINAL exported name plus the raw
/// specifier (`import {a as b} from "./x"` → local `b`, imported `a`,
/// spec `"./x"`; `import D from "react"` → local `D`, imported
/// `"default"`). Covers every static spec (relative and bare); the graph
/// resolves the spec to a file instead of falling back to the global
/// by-name pass. Namespace imports (`* as m`) never land here (a module
/// object, not a value — T-RUST-19B).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportBinding {
    pub imported: String,
    pub spec: String,
}

/// One name a module-level `const` table's value names (T-RUST-19EY):
/// `name` as written in the defining file, at `line`. `spec` is the raw
/// specifier when the name was written through a namespace import
/// (`ns.compute` / `ns["compute"]` in the defining file), empty for a bare
/// or shorthand name. The graph resolves the name (local, imported or
/// through the namespace spec) to the symbol it actually names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstMember {
    pub name: String,
    pub line: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spec: String,
    /// T-RUST-19HD (vuelta 4): clave escrita en el objeto, siempre en
    /// las piezas de la superficie (`{ Boton: CajaBoton }`,
    /// `"uno": hazUno`, `uno() { … }`, `{ dos }`); una pieza sin
    /// símbolo del proyecto lleva `name` vacío y su clave aquí.
    /// Vacía en los miembros que no son pieza de superficie (tipos
    /// del objeto entero, la raíz de un `Object.assign`): esos no se
    /// acotan a ninguna pieza. Omitido si vacío.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
}

/// A module-level `const` that is not a function (T-RUST-19EY): a registry
/// object/array/Map/call whose value names other functions. The constant
/// is NOT a symbol; this row only lets the symbol brief say who reaches a
/// named function through it. `exports` lists the names this same
/// declaration is exported under locally (`export const TABLE`,
/// `export { TABLE }`, `export { TABLE as T }`): the graph follows an
/// import of any of them back to this declaration. Empty on every other
/// row; skipped when empty so goldens without tables read as before.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstTable {
    pub name: String,
    pub line: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<ConstMember>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exports: Vec<String>,
    /// T-RUST-19HD (vuelta 2): la tabla no se puede acotar a una pieza
    /// leída por su nombre porque su objeto trae un spread o una clave
    /// calculada en la superficie (o una fuente así en un
    /// `Object.assign`): una lectura `tabla.pieza` conserva el alcance
    /// entero, como antes de acotar. Omitido cuando es falso.
    #[serde(default, skip_serializing_if = "is_false")]
    pub opaque: bool,
    /// T-RUST-19HD (vuelta 3): nombre escrito en el archivo que define
    /// esta tabla de la raíz de su `Object.assign` (el primer argumento,
    /// pelado de envoltorios como `forwardRef`/`memo`, o el propio
    /// destino en la forma como instrucción): ejecutar la tabla pelada
    /// (`<Caja/>`, `Caja()`) alcanza solo a ese nombre. Vacío cuando el
    /// primer argumento no es una función, clase o constante con nombre
    /// declarada aquí (o importada): la ejecución queda entera, como
    /// antes. Omitido cuando está vacío.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root: String,
}

/// One execution-position use of a plausible constant name (T-RUST-19EY):
/// a bare/shorthand identifier naming a local module-level `const` table
/// or an imported binding, or a namespace access (`t.TABLE`). `name` is
/// as written by the user (the property name for a namespace access);
/// `spec` carries the namespace import's raw specifier then, empty
/// otherwise. Type-only uses, imports and shadowed locals never land
/// here. Walk order; empty on every other row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstUse {
    pub line: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub spec: String,
    /// T-RUST-19HD: miembro leído por su nombre (`api.uno`, o `uno` en
    /// una desestructuración simple de `api`); vacío cuando el objeto
    /// entero se lee o no se puede saber cuál pieza es.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub member: String,
}

/// One module-level `from <módulo> import <nombre>` binding of a Python
/// file (T-RUST-19FJ, since 0.7.0): the LOCAL name bound, the ORIGINAL
/// name in the source module (`"*"` for a star import, where `local` is
/// also `"*"`), and the module specifier as written (dotted absolute, or
/// relative with its leading dots, `.` when the module part is empty).
/// Only imports that bind at module level land here (not inside a
/// function or class): they are what makes a `from paquete import f`
/// through this file — typically a package `__init__.py` — re-export `f`.
/// Walk order; duplicates kept (a `try`/`except ImportError` pair binds
/// the same local twice and both stay). Empty on every non-Python row;
/// skipped when empty so goldens without them read as before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PyImport {
    pub local: String,
    pub imported: String,
    pub spec: String,
}

/// One static re-export (T-RUST-19C retorno 1): lo que este archivo
/// reexporta de otro — `export { orig as exp } from "spec"` →
/// (`exp`, `orig`, `spec`); `export * from "spec"` → (`*`, `*`, `spec`);
/// `export * as ns from "spec"` → (`ns`, `*`, `spec`). `exported == "*"`
/// es estrella (todos los nombrados, nunca default); `imported == "*"`
/// con `exported != "*"` es espacio de nombres. El grafo sigue la cadena
/// hasta la declaración (con alias y default), con tope y sin ciclos.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reexport {
    pub exported: String,
    pub imported: String,
    pub spec: String,
}

/// Un método y el tipo dueño de su `impl` (T-RUST-19AH): `line`/`name`
/// localizan el símbolo función; `owner` es el primer identificador de
/// tipo del `type` del `impl` que lo contiene (`Lexer` en
/// `impl Lexer { … }`, `Parser` en `impl Parser { … }`), vacío cuando la
/// función es libre. Solo filas con dueño viajan (las libres no dejan
/// registro); se omite cuando está vacío para que los dorados sin la
/// clave lean como antes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MethodOwner {
    pub line: u32,
    pub name: String,
    pub owner: String,
}

/// Un campo declarado de un `struct` o de una variante de `enum`
/// (T-RUST-19EB): `owner` es el tipo definidor (`Verdict`, `Punto`),
/// `module` su módulo definidor calificado (el de su símbolo, `""` si el
/// extractor no conocía el archivo), `variant` la variante (`"Red"`) o
/// `""` en un struct, `field` el campo nombrado o `""` en una variante de
/// tupla con `index` en su posición. `type_name`/`type_path` son el tipo
/// declarado simple del campo (el último segmento y la ruta resuelta en
/// el contexto del definidor, o el nombre pelado si no resolvió). Solo
/// viajan los campos cuyo tipo simple es del proyecto y no genérico; se
/// omite cuando está vacío para que los dorados sin la clave lean como
/// antes y el round-trip sea byte-idéntico.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeclField {
    pub owner: String,
    pub module: String,
    pub variant: String,
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    pub type_name: String,
    pub type_path: String,
}

/// Un método llamado sobre una variable salida de un patrón cuyo tipo
/// declarado no se ve en este archivo (T-RUST-19EB): `line`/`method`/
/// `receiver` localizan la llamada; `owner`/`owner_path` nombran el tipo
/// del patrón (el último segmento y su ruta calificada si resolvió por
/// `use`/módulo, o el nombre pelado), `variant` la variante o `""`, y
/// `field`/`index` el campo nombrado o la posición en una tupla. El
/// grafo resuelve el tipo del campo contra `DeclField` de todo el crate;
/// sin declaración única no hay arista firme. Vacío en las demás filas;
/// se omite cuando está vacío.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PatternReceiver {
    pub line: u32,
    pub method: String,
    pub receiver: String,
    pub owner: String,
    pub owner_path: String,
    pub variant: String,
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
}
/// Un paso para derivar el tipo de un receptor en el grafo
/// (T-RUST-19BD), extensión del mecanismo diferido de T-RUST-19EB: el
/// extractor registra lo que falta por resolver y el grafo lo completa
/// donde se ven todos los archivos, con tope de 8 pasos. `Root` es un
/// tipo ya escrito (parámetro, anotación, `self`, literal); `Field` baja
/// por un campo declarado en otro archivo; los tres `*Return` piden el
/// tipo de retorno declarado de una función libre, de un asociado
/// (`Pila::new`) o de un método sobre el tipo corriente. `unwrapped`
/// marca el `?` sobre `Result`/`Option`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReceiverStep {
    Root {
        name: String,
        path: String,
    },
    Field {
        field: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<u32>,
    },
    MethodReturn {
        method: String,
        #[serde(default)]
        unwrapped: bool,
    },
    AssocReturn {
        owner: String,
        owner_path: String,
        method: String,
        #[serde(default)]
        unwrapped: bool,
    },
    FreeReturn {
        name: String,
        module: String,
        #[serde(default)]
        unwrapped: bool,
    },
    /// T-RUST-19GA: `super()` de Python en la clase que contiene la
    /// llamada: el método se busca después de `owner` en el orden de
    /// la clase que corre (o, si es una mezcla, en el de quien hereda
    /// de ella). `owner_path` es la ruta escrita del dueño.
    Super {
        owner: String,
        owner_path: String,
    },
    /// T-RUST-19HC (solo Python): llamar el valor que sale de la cadena
    /// anterior (`elige(k)(…)`): construir una de las clases que esa
    /// cadena devuelve. Sin datos: el grafo lo lee solo cuando la
    /// cadena trae varias clases de una fábrica (ver `paso` allí); en
    /// cualquier otro caso el sitio queda como hasta hoy, sin destino.
    Construct,
}

/// Un método cuyo tipo de receptor se deriva en el grafo (T-RUST-19BD):
/// `line`/`method`/`receiver` localizan la llamada (`receiver` es el
/// local, o `""` para una cadena sin nombre) y `steps` la cadena de
/// tipos hasta el receptor. Vacío en las demás filas; se omite cuando
/// está vacío.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeferredReceiver {
    pub line: u32,
    pub method: String,
    pub receiver: String,
    pub steps: Vec<ReceiverStep>,
    /// T-RUST-19GY devolución 2: el receptor es una variable local y
    /// TODAS sus asignaciones en su función construyen exactamente la
    /// clase que la cadena nombra (`x = Base()`, nunca un parámetro ni
    /// una mezcla); ese objeto no puede ser una subclase. Falsa en los
    /// demás casos; se omite cuando es falsa para que los dorados sin
    /// la clave lean como antes.
    #[serde(default, skip_serializing_if = "is_false")]
    pub exact_construction: bool,
}

/// El retorno declarado de una función de este archivo (T-RUST-19BD):
/// `line`/`name` localizan el símbolo; `owner`/`owner_path` el tipo del
/// `impl` (`""` en una libre); `type_name`/`type_path` el tipo simple
/// declarado devolver (`Self` ya traducido al dueño), `wrapped` si iba
/// en `Result<…>`/`Option<…>`. Solo viaja cuando el tipo es del proyecto
/// según el propio archivo; el grafo exige además definición única.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FnReturn {
    pub line: u32,
    pub name: String,
    pub owner: String,
    pub owner_path: String,
    pub type_name: String,
    pub type_path: String,
    /// En Rust, si iba en `Result<…>`/`Option<…>`. Solo Rust lo
    /// emite y lo lee: en Python las clases concretas de una
    /// fábrica con declarado viajan en una lista aparte
    /// (`TypeFacts::fn_returns_concretos`), nunca aquí.
    #[serde(default)]
    pub wrapped: bool,
}

/// Un alias de tipo de este archivo (T-RUST-19EP retorno): `line`/`name`
/// localizan el símbolo `type`; `module` es su módulo definidor
/// calificado; `target_name`/`target_path` son el tipo del lado
/// derecho, ya sin genéricos ni referencias (`Bolsa` en
/// `type Saco = Bolsa<i32>;`, `String` en `type Texto = String;`), con
/// la ruta resuelta en el contexto del definidor o el nombre pelado si
/// no resolvió. Solo viajan los alias de nivel de módulo (los asociados
/// de un `impl`/`trait` no). Vacío en las demás filas; se omite cuando
/// está vacío para que los dorados sin la clave lean como antes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TypeAlias {
    pub line: u32,
    pub name: String,
    pub module: String,
    pub target_name: String,
    pub target_path: String,
}

/// Una condición `#[cfg(…)]` sobre una función (T-RUST-19AH):
/// `line`/`name` localizan el símbolo; `cfg` es el texto interior crudo
/// del predicado (`unix`, `windows`, `target_os = "linux"`,
/// `not(windows)`, `any(unix, target_os = "macos")`), propia o heredada
/// del `impl`/`mod` que la contiene. El extractor guarda datos, la
/// regla de plataforma vive en `views::homonyms`. Solo filas con
/// condición viajan; se omite cuando está vacío.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CfgCond {
    pub line: u32,
    pub name: String,
    pub cfg: String,
}
/// `skip_serializing_if` for `is_module`: the oracle goldens predate the
/// key, so an absent key reads as "not a module", like before.
fn is_false(v: &bool) -> bool {
    !v
}
/// Un método dentro de `impl Trait for Tipo` (T-RUST-19M): `line`/`name`
/// localizan el símbolo función; `trait_name` es el último segmento del
/// trait (`Visit` en `impl syn::visit::Visit for T`); `trait_path` la ruta
/// escrita completa (`syn::visit::Visit`). Vacío en las demás filas; se
/// omite cuando está vacío para que los dorados sin la clave lean como
/// antes y el round-trip sea byte-idéntico.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImplMethod {
    pub line: u32,
    pub name: String,
    pub trait_name: String,
    #[serde(default)]
    pub trait_path: String,
}

/// La cabecera de un `impl Trait for Tipo` de este archivo (T-RUST-19GO
/// rework): `line` es la del `impl`; `trait_name` el último segmento del
/// trait y `trait_path` su ruta tal como el extractor la resolvió en el
/// sitio (la misma que antes viajaba en el `path` del sitio marcado);
/// `for_type` el tipo implementado (su último segmento escrito, o el
/// primitivo suelto, `""` si no se pudo leer). NO es un `ref_site`: la
/// cabecera declara el impl, no usa el trait. El grafo la recoge para
/// `--orient` (implementar cuenta como uso firme del trait) sin que
/// entre a aristas ni a viveza. Vacío en las demás filas; se omite
/// cuando está vacío para que los dorados sin la clave lean como antes
/// y el round-trip del caché sea byte-idéntico.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImplHeader {
    pub line: u32,
    pub trait_name: String,
    #[serde(default)]
    pub trait_path: String,
    #[serde(default)]
    pub for_type: String,
}

/// Una invocación `nombre!(...)` / `nombre!{...}` / `nombre![...]` cuya
/// macro define OTRO archivo del crate (T-RUST-19AE retorno M-722):
/// `line`/`name` localizan la invocación. La invocación cuya macro define
/// el mismo archivo nunca se registra aquí (ya viaja como sitio firme en
/// `ref_sites`). El grafo resuelve `name` por nombre en el crate —la
/// sombra de std no importa: si el crate la invoca, vive—. Orden de walk
/// en el vector. Vacío en las demás filas; se omite cuando está vacío
/// para que los dorados sin la clave lean como antes y el round-trip sea
/// byte-idéntico.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MacroUse {
    pub line: u32,
    pub name: String,
}

/// One string literal inside a function. `line`/`name` key the enclosing
/// function symbol (the T-RUST-04S precedent); `value` is the literal's
/// inner text, quotes and prefixes stripped, escapes kept raw
/// (T-RUST-17B: what `Command::new("kill")`-style raw markers match
/// against). Sorted by walk order in the vector.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StringLit {
    pub line: u32,
    pub name: String,
    pub value: String,
}

/// Un paso de espera dentro de una función TS/TSX (T-RUST-19H, parte 1
/// de 3 de la vista `--latency`): un `await` del cuerpo en orden de
/// aparición, con la llamada esperada y las variables que define y usa,
/// para que la vista sepa si la espera N depende de la N-1. `Promise.all`
/// / `Promise.allSettled` es un solo paso con sus hijas en `parallel`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AwaitStep {
    /// Línea del `await` (o de la llamada `Promise.all`).
    pub line: u32,
    /// Texto de la función llamada (`fetch`, `api.get`, `Promise.all`);
    /// `""` cuando lo esperado no es una llamada (`await x`).
    #[serde(default)]
    pub callee: String,
    /// Variables que define (`const x = await …`, `const [a, b] = …`).
    #[serde(default)]
    pub defines: Vec<String>,
    /// Identificadores leídos en sus argumentos, en orden de aparición.
    #[serde(default)]
    pub uses: Vec<String>,
    /// Hijas cuando el paso es `Promise.all` / `Promise.allSettled`: el
    /// callee de cada elemento del arreglo (`[]` si el argumento no es
    /// un arreglo literal). Vacío en los demás pasos.
    #[serde(default)]
    pub parallel: Vec<String>,
    /// Literales de cadena en el operando del `await` (T-RUST-19J, parte
    /// 3 de 3 de la vista `--latency`): los argumentos con los que la
    /// costura se alcanza (`fetch("/a")` → `["/a"]`). En orden de
    /// aparición, sin duplicados; vacío cuando no hay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub literals: Vec<String>,
}

/// Las esperas de una función/componente TS/TSX (T-RUST-19H): pasos en
/// orden de aparición. Solo funciones con al menos un `await` aparecen;
/// sin esperas no hay fila (los dorados sin la clave leen como antes).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FunctionWaits {
    pub line: u32,
    pub name: String,
    pub steps: Vec<AwaitStep>,
}

/// Un límite de carga JSX (T-RUST-19H): un elemento `<Suspense>` con su
/// línea y los componentes que envuelve (descendientes directos o no,
/// por nombre de etiqueta, sin duplicados; incluye un `<Suspense>`
/// anidado como hijo más, su contenido vive en su propia fila).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SuspenseBoundary {
    pub line: u32,
    pub children: Vec<String>,
}

/// Everything derivable from ONE file's text — and nothing else.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileFacts {
    pub symbols: Vec<SymbolFact>,
    pub locales: Vec<LocaleScope>,
    /// alias → real name (aliased imports).
    pub alias: BTreeMap<String, String>,
    pub branches: Vec<BranchMark>,
    pub ref_sites: Vec<RefSite>,
    pub decorators: Vec<DecoratorEntry>,
    /// Skeletons, one per function symbol in walk order (`None` without body).
    /// Skipped when empty so goldens without fingerprints round-trip
    /// byte-identical (the oracle emits no such keys).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skeletons: Vec<SkeletonEntry>,
    /// Nested-block fingerprints in walk order (likewise skipped when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<BlockEntry>,
    /// Names this TypeScript file default-exports (`export default function F`,
    /// `export default F;`, `export { F as default }`), in walk order: the
    /// dynamic-`import()` edge targets them (`T-RUST-18M`). Empty on every
    /// other row; skipped when empty so goldens without it round-trip
    /// byte-identical.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_exports: Vec<String>,
    /// Names this TypeScript file exports BY NAME (`export function F`,
    /// `export const F = …`, `export { F }`, `export { F as G }`: the LOCAL
    /// name), in walk order (T-RUST-18T retorno M-474: the homonym view only
    /// counts exported, non-default functions, and the old row carried no
    /// named-export signal). Re-exports from another file (`export … from
    /// "…"` ) never land here. Empty on every other row; skipped when empty
    /// so goldens without it round-trip byte-identical.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named_exports: Vec<String>,
    /// T-RUST-19FF: exported name → LOCAL name for `export { a as b }` in
    /// the file that defines `a` (since 0.7.0). `named_exports` keeps the
    /// local name `a`; this map lets an import of `b` resolve to `a`
    /// (also through re-exporting files). The `default` alias lives in
    /// `default_exports`. Empty on every other row; skipped when empty
    /// so goldens without it round-trip byte-identical.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub export_aliases: BTreeMap<String, String>,
    /// String literals per function in walk order (likewise skipped when
    /// empty, so goldens without literals round-trip byte-identical).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strings: Vec<StringLit>,
    /// Whether this file is an ES module (T-RUST-19C): it holds at least
    /// one `import` or `export` statement. Only the TypeScript row fills
    /// it; every other row leaves the default (`false`, script-like).
    /// A module's non-imported identifiers never resolve against other
    /// files by bare name (same file or ambient globals only).
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_module: bool,
    /// Static value-import bindings by LOCAL name (T-RUST-19C): every
    /// `import D` / `import {a, b as c}` of the file, relative and bare
    /// specs alike. The graph resolves these against the imported file;
    /// empty on every other row (skipped so goldens without it
    /// round-trip byte-identical).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub imports: BTreeMap<String, ImportBinding>,
    /// Names declared inside ambient blocks (T-RUST-19C): `declare global
    /// { … }` / `declare module "…" { … }` contents. They are visible
    /// everywhere, including from ES modules that never import them.
    /// Empty on every other row (likewise skipped when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ambient: Vec<String>,
    /// Re-exports a otro archivo (T-RUST-19C retorno 1): cada
    /// `export … from "spec"` del archivo, en orden de walk. Vacío en
    /// las demás filas; se omite cuando está vacío para que los dorados
    /// sin la clave lean como antes y el round-trip sea byte-idéntico.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reexports: Vec<Reexport>,
    /// `import * as local` → spec crudo (seguir `NS.Tipo` vía un barril).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ns_imports: BTreeMap<String, String>,
    /// Métodos dentro de `impl Trait for Tipo` (T-RUST-19M), en orden de
    /// walk. Vacío en las demás filas; se omite cuando está vacío para que
    /// los dorados sin la clave lean como antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub impl_methods: Vec<ImplMethod>,
    /// Cabeceras `impl Trait for Tipo` de este archivo (T-RUST-19GO
    /// rework), en orden de walk; también las de impls vacíos, que
    /// `impl_methods` no ve. Vacío en las demás filas; se omite cuando
    /// está vacío para que los dorados sin la clave lean como antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub impl_headers: Vec<ImplHeader>,
    /// Invocaciones de macro definidas en otro archivo (T-RUST-19AE
    /// retorno M-722), en orden de walk. Vacío en las demás filas; se
    /// omite cuando está vacío para que los dorados sin la clave lean
    /// como antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub macro_uses: Vec<MacroUse>,
    /// Esperas por función/componente TS/TSX (T-RUST-19H): pasos de
    /// `await` en orden de aparición, solo funciones con al menos uno.
    /// Vacío en las demás filas; se omite cuando está vacío para que los
    /// dorados y los cachés viejos lean como antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<FunctionWaits>,
    /// Límites de carga JSX del archivo (T-RUST-19H): un `<Suspense>`
    /// por fila. Vacío sin ellos; se omite cuando está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suspense: Vec<SuspenseBoundary>,
    /// Directiva del archivo (T-RUST-19H): `"use client"` o `"use server"`
    /// cuando el prólogo la trae, `""` si no (ausente, no inventada). Se
    /// omite cuando está vacía para que los dorados lean como antes.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub directive: String,
    /// Tipo dueño de cada método (T-RUST-19AH), en orden de walk. Vacío
    /// en las demás filas; se omite cuando está vacío para que los
    /// dorados y los cachés viejos lean como antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub method_owners: Vec<MethodOwner>,
    /// Condiciones `#[cfg(…)]` por función (T-RUST-19AH), en orden de
    /// walk. Vacío en las demás filas; se omite cuando está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cfg_conds: Vec<CfgCond>,
    /// Campos declarados de structs/variantes de este archivo
    /// (T-RUST-19EB), en orden de walk. Vacío en las demás filas; se omite
    /// cuando está vacío para que los dorados sin la clave lean como antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decl_fields: Vec<DeclField>,
    /// Métodos sobre variables de patrón tipadas en otro archivo
    /// (T-RUST-19EB), en orden de walk. Vacío en las demás filas; se omite
    /// cuando está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pattern_receivers: Vec<PatternReceiver>,
    /// Métodos cuyo receptor se deriva de un tipo declarado en otro
    /// archivo (T-RUST-19BD), en orden de walk. Vacío en las demás
    /// filas; se omite cuando está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deferred_receivers: Vec<DeferredReceiver>,
    /// Retornos declarados de este archivo (T-RUST-19BD), en orden de
    /// walk. Vacío en las demás filas; se omite cuando está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fn_returns: Vec<FnReturn>,
    /// Alias de tipo de nivel de módulo (T-RUST-19EP retorno), en orden
    /// de walk. Vacío en las demás filas; se omite cuando está vacío
    /// para que los dorados sin la clave lean como antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub type_aliases: Vec<TypeAlias>,
    /// Module-level non-function `const` tables of this TypeScript file
    /// (T-RUST-19EY), in walk order. Vacío en las demás filas; se omite
    /// cuando está vacío para que los dorados sin la clave lean como antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub const_tables: Vec<ConstTable>,
    /// Execution-position uses of plausible constant names in this
    /// TypeScript file (T-RUST-19EY), in walk order. Vacío en las demás
    /// filas; se omite cuando está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub const_uses: Vec<ConstUse>,
    /// T-RUST-19HD (vuelta 5): sitios pelados de nombres predeclarados de
    /// Go (walk order) que la extracción no descarta: el grafo solo los
    /// resuelve si el paquete del llamante define ese nombre de verdad.
    /// Vacío en las demás filas; se omite cuando está vacío para que los
    /// dorados sin la clave lean como antes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub predeclared_refs: Vec<RefSite>,
    /// T-RUST-19HD (vuelta 5): nombres pelados cuyas piezas se escriben en
    /// este archivo (`api.uno = …`, `[api.uno] = …`, `delete api.uno`,
    /// `Object.assign(api, …)` fuera de la construcción de su propia
    /// tabla): el grafo no acota esa tabla en ninguna parte. Vacío en las
    /// demás filas; se omite cuando está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mutated_consts: Vec<String>,
    /// T-RUST-19HD (vuelta 5): usos de constante (`line`, `name`) donde en
    /// la misma línea el nombre se ejecuta pelado y también se lee entero
    /// como valor: la ejecución no acota a la raíz en esa línea. Vacío en
    /// las demás filas; se omite cuando está vacío.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub const_use_collisions: Vec<ConstUse>,
    /// Module-level `from … import …` bindings of a Python file
    /// (T-RUST-19FJ, since 0.7.0): the chain of re-exports through this
    /// file's module namespace. Empty on every other row; likewise
    /// skipped when empty so goldens without them read as before.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub py_imports: Vec<PyImport>,
    /// Imports que solo alimentan `file_refs` (`local` vacío): Python, planos
    /// y fuera del módulo; TypeScript, solo de tipo, sin nombres y dinámicos.
    /// Nunca la resolución ni los reexportes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_imports: Vec<PyImport>,
    /// What this file says about types, in the vocabulary every language
    /// shares, for the rows whose older facts use another one (Rust).
    /// Skipped when empty.
    #[serde(default, skip_serializing_if = "TypeFacts::is_empty")]
    pub types: TypeFacts,
}

/// Declared types of one file and the receiver of each `x.m()` in it. A
/// name here carries its module (`shop::Crate`), so an `impl` written in
/// another file still finds its type.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TypeFacts {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decl_fields: Vec<DeclField>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fn_returns: Vec<FnReturn>,
    /// T-RUST-19HC vuelta 3: las filas de `fn_returns` que son
    /// clases concretas devueltas por el cuerpo junto a un solo
    /// tipo declarado (`-> Pintor` que devuelve `Rojo()`), en una
    /// lista aparte para no reusar `FnReturn::wrapped` (que en
    /// Rust marca `Result`/`Option`). Solo Python la llena; cada
    /// fila es copia exacta de su fila en `fn_returns`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fn_returns_concretos: Vec<FnReturn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub method_owners: Vec<MethodOwner>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "crate::compact_receivers")]
    pub deferred_receivers: Vec<DeferredReceiver>,
}

impl TypeFacts {
    pub fn is_empty(&self) -> bool {
        self.decl_fields.is_empty()
            && self.fn_returns.is_empty()
            && self.fn_returns_concretos.is_empty()
            && self.method_owners.is_empty()
            && self.deferred_receivers.is_empty()
    }
}

#[cfg(test)]
mod hechos_19c {
    use super::is_false;

    // Candado T-RUST-19C: el predicado de `skip_serializing_if` solo se
    // nombra desde el atributo serde (cadena, no arista de código); este
    // uso lo mantiene referenciado y fija su verdad.
    #[test]
    fn is_false_solo_omite_el_modulo_apagado() {
        assert!(is_false(&false));
        assert!(!is_false(&true));
    }
}
