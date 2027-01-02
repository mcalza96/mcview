//! Resolución cross-file y grafo — espejo Rust de `Project` en
//! `extraction/core.py` (pasos 1-2 de `_build`, `_resolve`, `_refer`,
//! `_seed_from_surfaces`, `levels`).
//!
//! Opera solo sobre el contrato de hechos por archivo (`FileFacts`, espejo
//! serializable del de Python: sin `src` ni árbol) más la config. Sin
//! `HashMap` en ningún camino que afecte salidas: todo `BTreeMap`/`BTreeSet`
//! o vectores en el orden de los hechos.

pub mod blocks;
pub mod contracts;
pub mod markov;
pub mod paths;
pub mod weave;
mod builtin_methods;
mod std_methods;
mod delta;
mod edge_store;
mod intern;
mod receptor;
/// Lectura de `use`/reexportaciones y paquetes del workspace
/// (T-RUST-19GO rework: las vistas reutilizan de aquí el directorio de
/// cada paquete y el módulo de cada archivo; el resto sigue crate-only).
pub mod reexports;
mod resolve_index;
mod valores;

#[cfg(test)]
mod tmp_test;

use delta::{BuildOut, RootAccum};
use edge_store::{materialize_edges, EdgeStore};
use intern::SymId;
use reexports::use_statements;
use resolve_index::ResolveIndex;

pub use builtin_methods::{is_builtin_method, BUILTIN_METHODS};
use std_methods::es_metodo_std_rust;
// El contrato (hechos por archivo) y la config son los de `mcview-facts`:
// una sola fuente de verdad. Este crate solo resuelve y construye el grafo.
pub use mcview_facts::{split_surface_target, Config, FileFacts};

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
pub struct Symbol {
    pub name: String,
    pub kind: String,
    pub file: String,
    pub line: i64,
    pub end: i64,
}

impl Symbol {
    pub fn id(&self) -> String {
        format!("{}:{}:{}", self.file, self.line, self.name)
    }
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// Vista interna de los hechos de un archivo, en la forma en que la
/// resolución los consume. Es el adaptador acotado de la entrada: `build`
/// recibe el `FileFacts` del contrato (`mcview-facts`) y lo convierte aquí,
/// una sola vez; de ahí en adelante el interior trabaja como siempre.
#[derive(Debug, Clone, Default)]
struct Facts {
    /// `(name, kind, line, end, module)` en orden de walk (`module`: la ruta
    /// calificada del módulo definidor, T-RUST-04Q; `""` si no se conoce).
    symbols: Vec<(String, String, i64, i64, String)>,
    /// `(line, name, fuerza, lexico, path, origin, es_llamada)` en orden
    /// de walk (`origin`: procedencia del receptor del extractor,
    /// T-RUST-19BE; `es_llamada`: invocación real según el extractor).
    ref_sites: Vec<SitioTupla>,
    /// T-RUST-19HD (vuelta 5): sitios predeclarados de Go, misma tupla;
    /// solo entran si el paquete del llamante define el nombre
    /// ([`paquete_define_predeclarado_go`]).
    predeclared_refs: Vec<SitioTupla>,
    /// `((line, name), [decorator names])` para cada def/class.
    decorators: Vec<((i64, String), Vec<String>)>,
    /// Si el archivo es un módulo ES (fila TypeScript, T-RUST-19C).
    is_module: bool,
    /// Enlaces de valor importados por nombre local (fila TypeScript,
    /// T-RUST-19C): `local` → (`importado`, `especificador`).
    imports: BTreeMap<String, (String, String)>,
    /// Re-exports a otro archivo (fila TypeScript, T-RUST-19C retorno 1):
    /// (`exportado`, `importado`, `spec`).
    reexports: Vec<(String, String, String)>,
    /// Invocaciones `nombre!` de macros que define otro archivo
    /// (T-RUST-19AE retorno M-722): (`line`, `name`) en orden de walk.
    macro_uses: Vec<(i64, String)>,
    /// Métodos sobre variables de patrón tipadas en otro archivo
    /// (T-RUST-19EB), en orden de walk.
    pattern_receivers: Vec<mcview_facts::PatternReceiver>,
    /// Métodos cuyo receptor se deriva en el grafo (T-RUST-19BD), en
    /// orden de walk.
    deferred_receivers: Vec<mcview_facts::DeferredReceiver>,
}

/// T-RUST-19HD (vuelta 6): forma interna única de un sitio; la usan
/// `ref_sites` y `predeclared_refs`, que antes se convertían dos veces
/// con la misma lista de campos.
type SitioTupla = (i64, String, f64, bool, String, String, bool);

fn tupla_sitio(r: &mcview_facts::RefSite) -> SitioTupla {
    (
        r.line as i64,
        r.name.clone(),
        r.fuerza,
        r.lexico,
        r.path.clone(),
        r.origin.clone(),
        r.is_call,
    )
}

impl From<&mcview_facts::FileFacts> for Facts {
    fn from(f: &mcview_facts::FileFacts) -> Self {
        Facts {
            symbols: f
                .symbols
                .iter()
                .map(|s| {
                    (
                        s.name.clone(),
                        s.kind.clone(),
                        s.line as i64,
                        s.end as i64,
                        s.module.clone(),
                    )
                })
                .collect(),
            ref_sites: f.ref_sites.iter().map(tupla_sitio).collect(),
            predeclared_refs: f.predeclared_refs.iter().map(tupla_sitio).collect(),
            decorators: f
                .decorators
                .iter()
                .map(|d| ((d.line as i64, d.name.clone()), d.decorators.clone()))
                .collect(),
            is_module: f.is_module,
            imports: f
                .imports
                .iter()
                .map(|(k, b)| (k.clone(), (b.imported.clone(), b.spec.clone())))
                .collect(),
            reexports: f
                .reexports
                .iter()
                .map(|r| (r.exported.clone(), r.imported.clone(), r.spec.clone()))
                .collect(),
            macro_uses: f
                .macro_uses
                .iter()
                .map(|u| (u.line as i64, u.name.clone()))
                .collect(),
            pattern_receivers: f.pattern_receivers.clone(),
            deferred_receivers: f.deferred_receivers.clone(),
        }
    }
}

/// T-RUST-19EB: campos declarados de todo el crate para resolver un
/// receptor de patrón diferido. La clave exacta es
/// `(module, owner, variant, field, index)`; la pelada omite el módulo
/// y guarda `(module, type_path)` para exigir declaración única.
#[derive(Debug, Clone, Default)]
struct DeclIndex {
    exact: BTreeMap<(String, String, String, String, Option<u32>), BTreeSet<String>>,
    bare: BTreeMap<(String, String, String, Option<u32>), BTreeSet<(String, String)>>,
}

/// T-RUST-19BD: retornos declarados de todo el crate. `by_symbol` va
/// del símbolo definidor (`archivo:línea:nombre`) a su retorno;
/// `by_owner_method` del tipo dueño resuelto a un método concreto a
/// los símbolos que lo definen con retorno declarado.
#[derive(Debug, Clone, Default)]
struct ReturnIndex {
    by_symbol: BTreeMap<String, (String, bool)>,
    by_owner_method: BTreeMap<(String, String), Vec<String>>,
}

/// T-RUST-19EP retorno: alias de tipo de todo el crate (`type Saco =
/// Bolsa;`, hechos `type_aliases` del extractor). `por_nombre` liga el
/// nombre pelado del alias a los nombres de tipo de su lado derecho;
/// `por_ruta` hace lo mismo con la clave calificada
/// (`modulo::alias`) para el sitio que nombra al alias con su módulo.
#[derive(Debug, Clone, Default)]
struct TypeAliasIndex {
    por_nombre: BTreeMap<String, BTreeSet<String>>,
    por_ruta: BTreeMap<String, BTreeSet<String>>,
}

/// El sufijo de `sym` tras el prefijo `prefijo` (con su `::`), si `sym`
/// empieza con ese módulo. Con prefijo vacío el sufijo es `sym` entero.
fn sufijo_tras_modulo<'a>(sym: &'a str, prefijo: &str) -> Option<&'a str> {
    if prefijo.is_empty() {
        return Some(sym);
    }
    if sym == prefijo {
        return Some("");
    }
    match sym.strip_prefix(prefijo) {
        Some(r) if r.starts_with("::") => Some(r),
        _ => None,
    }
}

/// Une un módulo base con un sufijo de módulo (con su `::` inicial o pelado).
fn unir_modulo(base: &str, sufijo: &str) -> String {
    if base.is_empty() {
        return sufijo.trim_start_matches("::").to_string();
    }
    if sufijo.is_empty() {
        return base.to_string();
    }
    if sufijo.starts_with("::") {
        format!("{base}{sufijo}")
    } else {
        format!("{base}::{sufijo}")
    }
}

/// El módulo escrito ante el dueño en una ruta `modulo::X::m`, si lo hay.
fn modulo_de_ruta(path: &str) -> Option<String> {
    let segs: Vec<&str> = path.split("::").collect();
    (segs.len() >= 3).then(|| segs[..segs.len() - 2].join("::"))
}

/// T-RUST-19EP retorno: los nombres de dueño que puede nombrar lo
/// escrito, siguiendo la cadena de alias de tipo del crate
/// (`Saco -> Bolsa`, y `A -> B -> Bolsa` si así se declara). El nombre
/// escrito va incluido (sin alias declarado, el conjunto es él solo).
/// Con módulo escrito manda la entrada calificada; sin ella, todas las
/// entradas peladas (dos alias homónimos en módulos distintos dan dos
/// destinos y el despacho no puede ser firme).
fn nombres_con_alias(
    alias_tipos: &TypeAliasIndex,
    escrito: &str,
    modulo: Option<&str>,
) -> BTreeSet<String> {
    let mut vistos: BTreeSet<String> = BTreeSet::new();
    let mut pila: Vec<String> = vec![escrito.to_owned()];
    let mut primero = true;
    while let Some(nombre) = pila.pop() {
        if !vistos.insert(nombre.clone()) {
            continue;
        }
        let destinos: Option<&BTreeSet<String>> = if primero {
            primero = false;
            modulo
                .and_then(|m| alias_tipos.por_ruta.get(&format!("{m}::{nombre}")))
                .or_else(|| alias_tipos.por_nombre.get(&nombre))
        } else {
            alias_tipos.por_nombre.get(&nombre)
        };
        if let Some(destinos) = destinos {
            for destino in destinos {
                if !vistos.contains(destino) {
                    pila.push(destino.clone());
                }
            }
        }
    }
    vistos
}

/// Como [`nombres_con_alias`], pero partiendo del nombre que deja el
/// alias de importación del archivo (`use …::Saco as MiSaco`), si lo hay.
fn duenos_de_ruta(
    alias_tipos: &TypeAliasIndex,
    escrito: &str,
    alias: Option<&BTreeMap<String, String>>,
    modulo: Option<&str>,
) -> BTreeSet<String> {
    let base = alias
        .and_then(|a| a.get(escrito))
        .cloned()
        .unwrap_or_else(|| escrito.to_owned());
    nombres_con_alias(alias_tipos, &base, modulo)
}

/// Un sitio de llamada con su resolución (T-RUST-19BE): lo que la vista
/// `--calls` lista por función. `resolution` es la etiqueta en inglés
/// del punto de decisión (`qualified-path`, `trait`, `self`,
/// `annotation`, `constructor`, `return`, `field`, `same-file`,
/// `unique-name`, `by-name-only`, `unresolved`); `same-file` es un destino
/// único firme en el archivo del llamante (varios homónimos en el repo),
/// `unique-name` un destino único firme porque el nombre tiene una sola
/// definición, y `by-name-only` el reparto débil entre
/// homónimos (nunca firme); `targets` son los destinos elegidos y
/// `weak_targets`
/// la evidencia débil extra del mismo sitio. Las aristas sintéticas de
/// vivacidad no dejan sitios.
/// `proof` (T-RUST-19GB enmienda 1): la prueba del enlace tal como el
/// punto de decisión la vio, en un solo campo opcional con campos
/// separados por `|` (ningún identificador, módulo, spec ni ruta de
/// este formato lleva `|`): `imp|spec|importado|local` (import de
/// Python/TS tal como está escrito en el llamante), `mod|spec|
/// receptor|miembro` (acceso por módulo con el receptor escrito),
/// `pkg|spec` y `samepkg` (paquete Go), `path|ruta` (ruta escrita o
/// de un `use` en Rust), `own|dueño` (método definido en otro tipo
/// que el receptor), `sup|dueño` (`super()`; dueño vacío si no se
/// supo), `sinrecv` (`x.m()` decidido por el nombre, tipo de `x`
/// desconocido), `cls|dueño` (acceso por la clase misma, no por un retorno)
/// y `var|dueño` (receptor que es una variable de módulo); desde la
/// devolución 3 de T-RUST-19GY, un segmento extra `propio` (solo, o
/// tras `own|`/`var|`) marca que el receptor escrito es el propio
/// objeto (`self`/`cls`/`this`); desde el paso 3 de T-RUST-19GZ, un
/// segmento extra `#super` (solo, o tras `own|`/`var|`) marca que el
/// receptor escrito es la palabra clave `super` en TS/JS. Vacío:
/// la etiqueta y el tipo de receptor bastan para la frase, o no hay
/// prueba mejor que afirmar. No cambia ninguna decisión ni etiqueta,
/// y `--calls` no lo muestra: viaja solo en la entrada aparte de
/// `call_sites` del índice.
/// `not_call` (T-RUST-19GB enmienda 2): la fila no es una llamada
/// invocada (referencia que no es llamada, sitio de nivel de módulo
/// bajo la clave del archivo, o enlace sintético de construcción a
/// `__init__` con prueba `ctor|Clase[|prueba]`); anota el motivo del
/// enlace firme para `--orient` sin que `--calls` la liste ni la
/// cuente.
/// `exact_construction` (T-RUST-19GY devolución 2): el receptor salió
/// solo de construcciones escritas de esta misma clase (`x = Base()`);
/// ese objeto no puede ser una subclase. Solo `--orient` lo lee, para
/// no contar la llamada como llegada a la redefinición de un hijo.
#[derive(Debug, Clone, PartialEq)]
pub struct CallSite {
    pub line: i64,
    pub name: String,
    pub resolution: String,
    pub receiver_type: Option<String>,
    pub proof: Option<String>,
    pub strong: bool,
    pub not_call: bool,
    pub exact_construction: bool,
    pub targets: Vec<String>,
    pub weak_targets: Vec<String>,
}

/// T-RUST-19GT (devolución): una sentencia de import dentro de una
/// función (Python `import`, Rust `use` desde T-RUST-19GU) que el
/// grafo enlazó en firme a `target`, con lo que el extractor decidió
/// sobre el nombre que liga: `line` es la sentencia; `own_read` la
/// primera lectura en el cuerpo propio de la función (0 si no hay;
/// la propia sentencia en los casos dudosos `import a.b` sin alias
/// e `import *` en Python, el método de un trait sin nombrarlo en
/// Rust); `nested_reads` las lecturas en funciones o clases
/// anidadas. No es arista ni fila de sitio: solo
/// `--orient`/`--impact` la leen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSite {
    pub target: String,
    pub line: u32,
    pub own_read: u32,
    pub nested_reads: Vec<u32>,
}

/// One indirect use through a module-level constant (T-RUST-19EY): who
/// uses the constant (a symbol, or module level when `origin` is empty),
/// at `line` in `file`, through the constant named `via` as written
/// there. The target symbol is the `via_uses` key, never stored again.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ViaUse {
    pub origin: String,
    pub symbol: String,
    pub file: String,
    pub line: u32,
    pub via: String,
}

#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub symbols: BTreeMap<String, Symbol>,
    /// ids por archivo, ordenados por span ascendente (el más ajustado primero).
    pub by_file: BTreeMap<String, Vec<String>>,
    pub by_name: BTreeMap<String, Vec<String>>,
    pub edges: BTreeMap<String, BTreeSet<String>>,
    pub strong_edges: BTreeMap<String, BTreeSet<String>>,
    pub weights: BTreeMap<(String, String), f64>,
    pub call_order: BTreeMap<String, Vec<(i64, String)>>,
    /// Sitios de enlace que el grafo agrega para la vivacidad y que NO son
    /// llamadas (despacho trait→impl, dueño→item, estrella del impl,
    /// promoción de embebidos): el mismo par `(línea, destino)` que su
    /// entrada de `call_order`. Quien cuenta llamadores los descarta
    /// (T-RUST-19DI); las demás vistas los siguen leyendo de `call_order`.
    pub synthetic_call_order: BTreeMap<String, Vec<(i64, String)>>,
    /// T-RUST-19BE: sitios de llamada por símbolo dueño, en orden de
    /// aparición en el archivo. Incluye los sitios sin destino
    /// (`resolution: "unresolved"`, `targets` vacío).
    pub call_sites: BTreeMap<String, Vec<CallSite>>,
    /// T-RUST-19GB enmienda 2: sitios marcados que no son llamada
    /// (referencias enlazadas en firme, usos a nivel de módulo bajo
    /// la clave del archivo y el enlace de construcción a `__init__`),
    /// en el mismo orden de aparición. Campo aparte a propósito:
    /// `call_sites` sigue siendo solo llamadas reales; la vista del
    /// índice los fusiona en su entrada `call_sites` al convertir.
    pub marked_sites: BTreeMap<String, Vec<CallSite>>,
    /// T-RUST-19GT: sentencias de import dentro de una función
    /// (Python/Rust), por símbolo dueño → filas en orden de
    /// aparición. No suma aristas, masa ni filas de `--calls`: solo
    /// alimenta `import_only` y la elección del primer uso real en
    /// `--orient`/`--impact`.
    pub import_sites: BTreeMap<String, Vec<ImportSite>>,
    pub branches: BTreeMap<String, String>,
    pub roots: BTreeSet<String>,
    pub product_roots: BTreeSet<String>,
    pub reasons: BTreeMap<String, i64>,
    pub roots_by_reason: BTreeMap<String, BTreeSet<String>>,
    pub module_refs: BTreeMap<String, BTreeSet<String>>,
    pub strong_module_refs: BTreeMap<String, BTreeSet<String>>,
    /// T-RUST-19EY: usos indirectos por constante de nivel de módulo,
    /// por símbolo destino. Es información de la ficha (`--orient`), NO
    /// una arista: no entra a `edges`/`strong_edges`/`weights`/
    /// `call_order` ni a `module_refs`, así que estados, masa y calor
    /// no se mueven. `origin` es el símbolo que usa la constante
    /// (`""` = uso a nivel de módulo en `file`); `via` es el nombre de
    /// la constante tal como lo escribió el usuario.
    pub via_uses: BTreeMap<String, Vec<ViaUse>>,
    /// T-RUST-19EY: archivo → símbolo destino → línea real donde una
    /// tabla de ese archivo nombra al símbolo. Solo alimenta la línea
    /// del uso de módulo en la ficha (antes siempre 0); el par ya
    /// existía en `module_refs` para otra mención.
    pub const_member_lines: BTreeMap<String, BTreeMap<String, u32>>,
    /// Pares `(i, j)` que un literal emparejó entre repos (los seams del
    /// weave): `markov::transitions` los deja fuera por defecto. En un
    /// proyecto simple está vacío, igual que `applied_seams` en Python.
    pub seams: BTreeSet<(String, String)>,
    /// symbol id → nombres ligados en su scope (propios + heredados).
    pub locales: BTreeMap<String, BTreeSet<String>>,
    /// symbol id → ruta calificada del módulo definidor (solo entradas no
    /// vacías; espejo de `_rs_symmod` en `extraction/rs.py`, T-RUST-04Q/07F).
    pub symmod: BTreeMap<String, String>,
    /// archivo → nombres que default-exporta (fila TypeScript, T-RUST-18M).
    pub default_exports: BTreeMap<String, Vec<String>>,
    /// Archivos que son módulos ES (fila TypeScript, T-RUST-19C): tienen
    /// `import` o `export`. Sus identificadores no importados solo
    /// resuelven contra el mismo archivo o globales ambientales.
    pub es_modules: BTreeSet<String>,
    /// archivo → nombres que exporta por nombre (fila TypeScript,
    /// T-RUST-19C): con `default_exports`, lo exportado del módulo.
    pub named_exports: BTreeMap<String, Vec<String>>,
    /// T-RUST-19FF (punto 3): archivo → (nombre exportado → nombre
    /// local) de `export { a as b }` en el archivo que define `a`
    /// (since 0.7.0). Un import de `b` resuelve así a `a`, también a
    /// través de archivos que reexportan.
    pub export_aliases: BTreeMap<String, BTreeMap<String, String>>,
    /// Nombre escrito de un crate del workspace ya normalizado
    /// (`-`→`_`): el del paquete, el de su directorio y el de su
    /// biblioteca `[lib]`, todos → directorio del paquete normalizado
    /// (`""` = paquete raíz). Sale del `nombre_a_dir` que `RsCtx::load`
    /// arma desde los `Cargo.toml` (vía `reexports`); lo consume la
    /// vista de `--orient` para validar el primer segmento de una
    /// consulta calificada. Vacío sin contexto Rust cargado.
    pub crate_names: BTreeMap<String, String>,
    /// (archivo, nombre) ambientales (T-RUST-19C): `declare global` /
    /// `declare module`, visibles desde cualquier módulo.
    pub ambient: BTreeSet<(String, String)>,
    /// Ids de símbolos de tope de archivo (T-RUST-19C): ningún otro
    /// símbolo del archivo los contiene. Solo un tope (o un exportado)
    /// puede ser destino cross-file por nombre.
    pub top_level: BTreeSet<String>,
    /// T-RUST-19EC: ids de símbolos Rust que en su fuente no llevan
    /// `pub` (ni `pub(crate)` cuenta como público cross-crate). Solo se
    /// llena cuando la fuente era legible al construir el grafo: sin
    /// entrada el símbolo es de visibilidad desconocida y la resolución
    /// no lo recorta (fixtures en memoria).
    pub privados: BTreeSet<String>,
    /// Build conditions of each function that has any (`#[cfg(…)]` in Rust,
    /// file suffix and `//go:build` in Go), by symbol id. Two definitions of
    /// one name in one module only compile when their conditions exclude
    /// each other, so they are one destination with variants.
    pub build_conds: BTreeMap<String, BTreeSet<String>>,
    /// T-RUST-19EC retorno: ids de símbolos definidos con `macro_rules!`
    /// según su línea de declaración en la fuente (el kind público sigue
    /// siendo `function`). Sin fuente legible no hay dato y la invocación
    /// de macro no recorta nada (fail-open).
    pub macros: BTreeSet<String>,
    /// T-RUST-19EC retorno: ids cuyo archivo era legible al construir el
    /// grafo. Para ellos «no es macro» es un dato (la línea no dice
    /// `macro_rules!`); sin fuente legible el estado macro es desconocido
    /// y la invocación no recorta nada (fail-open).
    pub fuente_legible: BTreeSet<String>,
    /// T-RUST-19EC retorno: id de macro → rutas `$crate::…` de su cuerpo
    /// tal como están escritas tras `$crate::` (p. ej. `apoyo::revisa`);
    /// el arraigo en el crate definidor se resuelve al expandirlas en el
    /// sitio de invocación. Solo con fuente legible.
    pub macro_crate_paths: BTreeMap<String, Vec<String>>,
    /// T-RUST-19EG: id de macro → nombres de llamadas peladas (`f()`) de
    /// su cuerpo, tal como están escritas; al invocar la macro cruzan al
    /// sitio de invocación y ahí resuelven como cualquier nombre pelado
    /// escrito ahí (mismo archivo, `use`, evidencia débil), igual que las
    /// rutas `$crate::…` de arriba arraigan en el crate definidor. Solo
    /// con fuente legible.
    pub macro_bare_calls: BTreeMap<String, Vec<String>>,
    /// Dueño del método por id de símbolo (T-RUST-19AM Go, T-RUST-19BF
    /// Rust vía `method_owners`): el receptor base (`Server` en
    /// `func (s *Server) Start()`) o el tipo del `impl` que envuelve
    /// (`Pila` en `impl Pila { fn new() }`). Solo métodos.
    pub dueno: BTreeMap<String, String>,
    /// Id de símbolo → traits declarados por los `impl Trait for Tipo` que lo
    /// envuelven (T-RUST-19BF, `impl_methods` del extractor). Una ruta
    /// `Trait::m` despacha a los métodos de ese trait aunque su dueño sea
    /// otro tipo; vacío fuera de esos impls.
    pub impl_traits: BTreeMap<String, BTreeSet<String>>,
    /// T-RUST-19GY devolución 1: id de tipo → ids de sus bases directas
    /// del proyecto, resueltas al juntar lo declarado (`receptor`:
    /// la cabecera de la declaración, nunca una mención). Es la herencia
    /// real que `--orient` recorre para `reached_via`; no entra al JSON
    /// exportado del grafo (la vista lo lleva con `#[serde(skip)]`, como
    /// `impl_traits`) y el blob derivado lo guarda desde su v13.
    pub bases_directas: BTreeMap<String, BTreeSet<String>>,
    /// archivo → re-exports (`exportado`, `importado`, `spec`) (fila
    /// TypeScript, T-RUST-19C retorno 1): la cadena que un import que
    /// llega al archivo debe seguir hasta la declaración.
    pub reexports: BTreeMap<String, Vec<(String, String, String)>>,
    /// Archivos de código externo (T-RUST-19AS, `external = [...]` en el
    /// toml): se leen para resolver llamadas, pero no producen el hallazgo
    /// `DEAD_CANDIDATE`. Sin entrada (o con la entrada borrada a mano) el
    /// conjunto queda vacío y todo cuenta como propio.
    pub external_files: BTreeSet<String>,
    /// Todos los archivos analizados, con símbolos o no.
    pub analyzed_files: BTreeSet<String>,
    /// Import destino por archivo; solo para la ficha sin definiciones.
    pub file_refs: BTreeMap<String, BTreeSet<String>>,
    /// Destino reexportado por archivo; solo para la nota de esa ficha.
    pub file_reexports: BTreeMap<String, BTreeSet<String>>,
    /// `import * as local` → spec, por archivo.
    pub ns_imports: BTreeMap<String, BTreeMap<String, String>>,
}

/// T-RUST-19EC: ¿la declaración que empieza en `linea` (1-based) lleva
/// `pub` pelado? `pub(crate)`/`pub(super)`/`pub(in …)` no cuentan como
/// públicos para otro crate. Línea fuera de rango ⇒ `true` (sin dato:
/// no se marca privado). Atributos en la misma línea se saltean.
fn linea_es_pub(lineas: &[String], linea: i64) -> bool {
    let Some(ln) = linea
        .checked_sub(1)
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| lineas.get(i))
    else {
        return true;
    };
    let mut t = ln.trim();
    while let Some(resto) = t.strip_prefix("#[") {
        match resto.find(']') {
            Some(fin) => t = resto[fin + 1..].trim_start(),
            None => break,
        }
    }
    t == "pub" || t.starts_with("pub ") || t.starts_with("pub\t")
}

/// T-RUST-19FW: la visibilidad del prefijo de la declaración que
/// empieza en `linea` (1-based), en lo que un comodín puede afirmar:
/// `pub`, `pub(crate)`, `pub(super)`, otra cosa (privada) o sin dato.
/// Atributos en la misma línea se saltean, como en [`linea_es_pub`];
/// `pub(in …)` no se clasifica (sin afirmación desde fuera).
fn vis_declaracion(lineas: &[&str], linea: i64) -> reexports::VisMod {
    use reexports::VisMod;
    let Some(ln) = linea
        .checked_sub(1)
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| lineas.get(i))
    else {
        return VisMod::Desconocida;
    };
    let mut t = ln.trim();
    while let Some(resto) = t.strip_prefix("#[") {
        match resto.find(']') {
            Some(fin) => t = resto[fin + 1..].trim_start(),
            None => break,
        }
    }
    if t.starts_with("pub(crate)") {
        VisMod::PubCrate
    } else if t.starts_with("pub(super)") {
        VisMod::PubSuper
    } else if t.starts_with("pub(self)") {
        VisMod::Privada
    } else if t.starts_with("pub(in") {
        VisMod::Desconocida
    } else if t == "pub" || t.starts_with("pub ") || t.starts_with("pub\t") {
        VisMod::Pub
    } else {
        VisMod::Privada
    }
}

/// T-RUST-19EC retorno: ¿la declaración que empieza en `linea` (1-based) es
/// un `macro_rules!`? Va sobre la misma línea leída para `pub`: atributos
/// en la misma línea se saltean y un `pub`/`pub(crate)` previo se acepta.
/// Línea fuera de rango ⇒ `false` (sin dato: no se recorta nada).
fn linea_es_macro(lineas: &[String], linea: i64) -> bool {
    let Some(ln) = linea
        .checked_sub(1)
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| lineas.get(i))
    else {
        return false;
    };
    let mut t = ln.trim();
    while let Some(resto) = t.strip_prefix("#[") {
        match resto.find(']') {
            Some(fin) => t = resto[fin + 1..].trim_start(),
            None => break,
        }
    }
    for pref in ["pub(crate)", "pub(super)", "pub(self)", "pub"] {
        if let Some(resto) = t.strip_prefix(pref) {
            t = resto.trim_start();
            break;
        }
    }
    t.starts_with("macro_rules!")
}

/// T-RUST-19EC retorno: rutas `$crate::a::b::nombre` escritas en `texto`,
/// devueltas tal como están tras `$crate::`, sin arraigar: el prefijo de
/// crate que el extractor pone delante del módulo existe en el layout
/// `crates/<dir>/src/…` pero no en un proyecto de un solo crate
/// (`src/…`), así que anteponer el primer segmento del archivo duplicaba
/// un nivel ahí. El arraigo se resuelve en el sitio de invocación
/// (`refer_rust`), que sí conoce el crate definidor por `RsCtx`. La
/// búsqueda va por `match_indices`, que solo devuelve límites de
/// carácter: ningún corte cae dentro de un carácter multibyte.
fn rutas_dollar_crate(texto: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let bytes = texto.as_bytes();
    for (i, _) in texto.match_indices("$crate::") {
        let mut segs: Vec<String> = Vec::new();
        let mut j = i + 8;
        loop {
            let start = j;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j == start {
                break;
            }
            segs.push(texto[start..j].to_string());
            if j + 1 < bytes.len() && bytes[j] == b':' && bytes[j + 1] == b':' {
                j += 2;
            } else {
                break;
            }
        }
        if !segs.is_empty() {
            let full = segs.join("::");
            if !out.contains(&full) {
                out.push(full);
            }
        }
    }
    out
}

/// Id del símbolo de `rel` en la línea `ln` con nombre `nm` (el inventario
/// del archivo ya está en `by_file`): los dueños y traits de `method_owners`
/// / `impl_methods` se resuelven así contra sus símbolos (T-RUST-19AM/19BF).
fn id_por_sitio(g: &Graph, rel: &str, ln: i64, nm: &str) -> Option<String> {
    g.by_file.get(rel).and_then(|lst| {
        lst.iter().find_map(|sid| {
            g.symbols
                .get(sid)
                .and_then(|s| (s.line == ln && s.name == nm).then(|| sid.clone()))
        })
    })
}

impl Graph {
    pub fn file_of(&self, extremo: &str) -> String {
        match self.symbols.get(extremo) {
            Some(s) => s.file.clone(),
            None => extremo.to_string(),
        }
    }

    fn close(&self, seed: &BTreeSet<String>, edges: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
        let mut seen: BTreeSet<String> = seed.clone();
        let mut queue: VecDeque<String> = seed.iter().cloned().collect();
        while let Some(cur) = queue.pop_front() {
            if let Some(targets) = edges.get(&cur) {
                for t in targets {
                    if seen.insert(t.clone()) {
                        queue.push_back(t.clone());
                    }
                }
            }
        }
        seen.retain(|s| self.symbols.contains_key(s));
        seen
    }

    fn by_containment(&self, alive: &BTreeSet<String>) -> BTreeSet<String> {
        let mut alive = alive.clone();
        loop {
            let mut changed = false;
            for (rel, lst) in &self.by_file {
                let _ = rel;
                let spans: Vec<(i64, i64)> = lst
                    .iter()
                    .filter(|sid| alive.contains(*sid))
                    .map(|sid| {
                        let s = &self.symbols[sid];
                        (s.line, s.end)
                    })
                    .collect();
                for sid in lst {
                    if alive.contains(sid) {
                        continue;
                    }
                    let s = &self.symbols[sid];
                    if spans.iter().any(|&(a, b)| a < s.line && s.end <= b) {
                        alive.insert(sid.clone());
                        changed = true;
                    }
                }
            }
            if !changed {
                return alive;
            }
        }
    }

    fn alive_fixpoint(&self, seed: &BTreeSet<String>) -> BTreeSet<String> {
        let mut alive = self.close(seed, &self.edges);
        loop {
            let grown = self.close(&self.by_containment(&alive), &self.edges);
            if grown == alive {
                return grown;
            }
            alive = grown;
        }
    }

    /// Espejo de `Project.levels`.
    pub fn levels(&self) -> BTreeMap<String, BTreeSet<String>> {
        let mut seed: BTreeSet<String> = self.roots.clone();
        for targets in self.module_refs.values() {
            seed.extend(targets.iter().cloned());
        }

        let mut seed_product: BTreeSet<String> = self.product_roots.clone();
        let product_files: BTreeSet<String> = self
            .product_roots
            .iter()
            .map(|r| self.symbols[r].file.clone())
            .collect();
        for rel in &product_files {
            if let Some(targets) = self.module_refs.get(rel) {
                seed_product.extend(targets.iter().cloned());
            }
        }

        let mut seed_strong: BTreeSet<String> = self.roots.clone();
        for targets in self.strong_module_refs.values() {
            seed_strong.extend(targets.iter().cloned());
        }

        let reachable = self.alive_fixpoint(&seed);
        let no_containment = self.close(&seed, &self.edges);
        let product = self.alive_fixpoint(&seed_product);
        let strong = self.close(&seed_strong, &self.strong_edges);

        let dead: BTreeSet<String> = self
            .symbols
            .iter()
            // T-RUST-19AS: el código externo se lee para resolver (sus
            // llamadas mantienen vivo lo que las usa), pero no produce
            // hallazgos: nunca es DEAD_CANDIDATE.
            // T-RUST-19FS (punto 4): JavaScript se lee para seguir usos y
            // tampoco produce hallazgos: un símbolo `.js` nunca es
            // DEAD_CANDIDATE (sus usos sí mantienen vivo lo demás).
            .filter(|(id, s)| {
                !reachable.contains(*id)
                    && !self.external_files.contains(&s.file)
                    && !mcview_extract::is_javascript_path(&s.file)
            })
            .map(|(id, _)| id.clone())
            .collect();

        let inter = |a: &BTreeSet<String>, b: &BTreeSet<String>| -> BTreeSet<String> {
            a.intersection(b).cloned().collect()
        };
        let diff = |a: &BTreeSet<String>, b: &BTreeSet<String>| -> BTreeSet<String> {
            a.difference(b).cloned().collect()
        };

        let mut out = BTreeMap::new();
        out.insert("ALIVE_PRODUCT".to_string(), inter(&product, &strong));
        out.insert("ALIVE_PRODUCT_WEAK".to_string(), diff(&product, &strong));
        out.insert("ALIVE_NOT_PRODUCT".to_string(), diff(&reachable, &product));
        out.insert(
            "ALIVE_BY_NESTING".to_string(),
            diff(&reachable, &no_containment),
        );
        out.insert("DEAD_CANDIDATE".to_string(), dead);
        out
    }
}

/// Is `ident` how a path writes the package `nombre` (`my-pkg` → `my_pkg`)?
fn como_ruta(nombre: &str, ident: &str) -> bool {
    nombre.len() == ident.len()
        && nombre.bytes().zip(ident.bytes()).all(|(a, b)| (if a == b'-' { b'_' } else { a }) == b)
}

/// Contexto de resolución Rust (T-RUST-07F): espejo de `_package_maps` +
/// `_rs_crate_ok_memo` en `extraction/rs.py`. Los mapas salen de los
/// `Cargo.toml` declarados bajo `<root>/crates/` (o de `<root>` mismo si la
/// raíz ES el directorio `crates`); sin árbol `crates/` no limits nada
/// (fixture) y todo pasa (fail-open), igual que en Python.
#[derive(Debug, Clone, Default)]
struct RsCtx {
    /// crate_dir → nombre de paquete (`[package] name` o el directorio).
    pkgs: BTreeMap<String, String>,
    /// crate_dir → nombres de paquete declarados en `[dependencies]`.
    deps: BTreeMap<String, BTreeSet<String>>,
    /// paquete normalizado → crate_dir normalizado, solo cuando difieren
    /// (T-RUST-19CI): lo que `normalizar_ruta` reescribe, precalculado una
    /// vez para no recorrer todos los paquetes por cada sitio.
    ruta_alias: BTreeMap<String, String>,
    /// T-RUST-19FZ (F3): crate que declara → renombrados por sección
    /// (`[dependencies]`/`[dev-dependencies]`/`[build-dependencies]`,
    /// con `[target.…]` plegado en la suya; ver
    /// [`reexports::Renombrados`]). Solo paquetes del repositorio:
    /// un renombrado a fuera sigue externo. La clave `""` es el
    /// paquete de la raiz.
    renombrados: BTreeMap<String, reexports::Renombrados>,
    /// T-RUST-19EC retorno: clausura transitiva de los crates que cada
    /// crate trae a la vista con un `use`: `pub_reach` solo vía `pub use`
    /// (visible desde otro crate) y `any_reach` vía cualquier `use`
    /// (visible para quien escribe dentro del mismo crate). Una ruta
    /// arraigada en O puede aterrizar en D si D ∈ alcance(O).
    pub_reach: BTreeMap<String, BTreeSet<String>>,
    any_reach: BTreeMap<String, BTreeSet<String>>,
    /// Nombre normalizado (directorio o paquete) → crate normalizado.
    nombre_a_dir: BTreeMap<String, String>,
    /// Ruta ligada por un `use` de nivel superior (`facade::shapes`,
    /// `crate::raiz`) → (ruta real arraigada, es `pub use`): ata una ruta
    /// escrita vía alias/reexport con el módulo definidor.
    aliases: BTreeMap<String, (String, bool)>,
    /// T-RUST-19FX: la misma ruta ligada con todos sus destinos, para
    /// que el receptor no afirme un solo tipo cuando dos `pub use` del
    /// mismo nombre (p. ej. bajo `cfg` opuestos) llegan a tipos
    /// distintos; si llegan al mismo, el conjunto colapsa a uno.
    aliases_todos: BTreeMap<String, Vec<(String, bool)>>,
    /// T-RUST-19EU: archivo -> módulo real que la cadena de `mod` desde la
    /// raíz del crate le asigna (con `#[path]` puede diferir del módulo de
    /// archivo); solo archivos alcanzados desde una raíz.
    modulos_reales: BTreeMap<String, String>,
    /// T-RUST-19EU: archivo -> módulo que el extractor dedujo de su ruta
    /// (el espejo contra el que se calcula el sufijo en línea de un símbolo).
    modulos_archivo: BTreeMap<String, String>,
    /// Modules of the project called `std`, `core` or `alloc`, and the ones
    /// right inside them (`core::parse`).
    modulos_homonimos: BTreeSet<String>,
    /// File -> its crate directory, and that name with `_` for `-`. It is
    /// asked once per candidate of every use, so it is worked out only once.
    crate_de_archivo: HashMap<String, Option<(String, String)>>,
    /// Crate -> the ones it declares and the ones those re-export, with `_`
    /// for `-`.
    a_la_vista: HashMap<String, HashSet<String>>,
    has_crates_dir: bool,
    root_is_crates: bool,
    /// The package at the repository root (`[package]` in `<root>/Cargo.toml`
    /// next to `src/`), when there is one.
    raiz: Option<PaqueteRaiz>,
    /// T-RUST-19FW: qué nombra cada comodín (`use T::*`); la consultan la
    /// resolución de nombres, el despacho `Tipo::fn` y el receptor. Compartida
    /// porque el contexto se clona.
    globs: std::sync::Arc<reexports::TablaGlobs>,
    /// T-RUST-19FW: archivo → contextos de módulo que sus `use` ligan
    /// (el del archivo y los de sus módulos en línea).
    glob_contextos: BTreeMap<String, Vec<String>>,
}

/// Whether `txt` (a root `Cargo.toml`) gives the dependency `dep` a `path`,
/// in the package or in `[workspace.dependencies]`: its code is in the
/// repository, not outside.
fn es_dep_local(txt: &str, dep: &str) -> bool {
    let limpio = limpiar_ml(txt);
    let mut en_tabla = false;
    limpio.lines().map(str::trim).any(|ln| {
        if ln.starts_with('[') {
            en_tabla = ln
                .trim_matches(['[', ']'])
                .rsplit_once("dependencies.")
                .is_some_and(|(_, n)| n.trim_matches('"') == dep);
            return false;
        }
        let Some((clave, valor)) = ln.split_once('=') else {
            return false;
        };
        let clave = clave.trim().trim_matches('"');
        if en_tabla {
            return clave == "path";
        }
        clave == dep
            && valor
                .split([',', '{'])
                .any(|p| p.trim_start().strip_prefix("path").is_some_and(|r| r.trim_start().starts_with('=')))
    })
}

/// The package a repository keeps at its root, outside `crates/`.
#[derive(Debug, Clone)]
struct PaqueteRaiz {
    /// Name its library is written with in a path, or `None` without a
    /// `src/lib.rs` (a binary cannot be named from anywhere).
    biblioteca: Option<String>,
    deps: BTreeSet<String>,
}

impl PaqueteRaiz {
    /// T-RUST-19FZ: sobre un texto ya leido (el `Cargo.toml` raiz
    /// se lee una sola vez por construccion).
    fn desde_txt(root: &std::path::Path, txt: &str) -> Option<Self> {
        let paquete = cargo_section_value(txt, "package", "name")?;
        let biblioteca = root.join("src/lib.rs").is_file().then(|| {
            cargo_section_value(txt, "lib", "name")
                .unwrap_or(paquete)
                .replace('-', "_")
        });
        Some(PaqueteRaiz {
            biblioteca,
            deps: cargo_dep_names(txt)
                .into_iter()
                .filter(|d| !es_dep_local(txt, d))
                .collect(),
        })
    }

    /// Whether `rel` belongs to this package, not to a nested one.
    fn contiene(rel: &str) -> bool {
        let mut partes = rel.split('/');
        match (partes.next(), partes.next()) {
            (Some("src" | "tests" | "benches" | "examples"), Some(_)) => true,
            (Some("build.rs"), None) => true,
            _ => false,
        }
    }

    /// Whether `rel` is part of the library: `src/` without the binaries.
    fn es_de_biblioteca(rel: &str) -> bool {
        rel.strip_prefix("src/")
            .is_some_and(|r| r != "main.rs" && !r.starts_with("bin/"))
    }
}

impl RsCtx {
    /// `rels` are the files read: each says which package it is in, so a
    /// workspace counts wherever it is in the repository.
    fn load<'a>(root: &std::path::Path, rels: impl Iterator<Item = &'a String>) -> Self {
        let crates_dir = root.join("crates");
        let root_is_crates = root
            .file_name()
            .map(|n| n == "crates")
            .unwrap_or(false);
        let has_crates_dir = crates_dir.is_dir();
        let base = if has_crates_dir {
            Some(crates_dir)
        } else if root_is_crates {
            Some(root.to_path_buf())
        } else {
            None
        };
        // T-RUST-19FZ: el `Cargo.toml` raiz se lee una sola vez; de
        // el salen el paquete raiz y los renombrados del workspace
        // que los miembros heredan.
        let root_txt = std::fs::read_to_string(root.join("Cargo.toml")).ok();
        let ws_renames: BTreeMap<String, String> =
            root_txt.as_deref().map(cargo_renombres_ws).unwrap_or_default();
        let root_toml = root.join("Cargo.toml");
        let mut txt_cache: BTreeMap<std::path::PathBuf, String> = BTreeMap::new();
        if let Some(t) = &root_txt {
            txt_cache.insert(root_toml.clone(), t.clone());
        }
        let mut ctx = RsCtx {
            has_crates_dir,
            root_is_crates,
            raiz: root_txt
                .as_deref()
                .and_then(|t| PaqueteRaiz::desde_txt(root, t)),
            ..Default::default()
        };
        let rels: Vec<&String> = rels.filter(|rel| rel.ends_with(".rs")).collect();
        let mut dirs: BTreeSet<std::path::PathBuf> = rels
            .iter()
            .filter_map(|rel| mcview_extract::rust_extract::package_dir_of_rel(rel))
            .collect::<BTreeSet<&str>>()
            .into_iter()
            .map(|dir| root.join(dir))
            .collect();
        if let Some(rd) = base.and_then(|b| std::fs::read_dir(b).ok()) {
            dirs.extend(rd.flatten().map(|e| e.path()));
        }
        let mut crate_dirs: Vec<(String, std::path::PathBuf)> = Vec::new();
        // T-RUST-19FZ: renombrados por declarar y `[lib] name`
        // candidatos, resueltos tras el bucle (cuando todos los
        // paquetes estan en `nombre_a_dir`).
        let mut renombres_pendientes: Vec<(String, reexports::SeccionDep, String, String)> =
            Vec::new();
        let mut lib_candidatos: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for d in dirs {
            let Some(dir_name) = d.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let toml = d.join("Cargo.toml");
            if !toml.is_file() {
                continue;
            }
            let txt = match txt_cache.get(&toml) {
                Some(t) => t.clone(),
                None => match std::fs::read_to_string(&toml) {
                    Ok(t) => {
                        txt_cache.insert(toml.clone(), t.clone());
                        t
                    }
                    Err(_) => continue,
                },
            };
            let pkg = cargo_section_value(&txt, "package", "name")
                .unwrap_or_else(|| dir_name.to_string());
            let dir_id = dir_name.replace('-', "_");
            let pkg_id = pkg.replace('-', "_");
            if pkg_id != dir_id {
                ctx.ruta_alias.entry(pkg_id.clone()).or_insert_with(|| dir_id.clone());
            }
            ctx.nombre_a_dir.insert(dir_id.clone(), dir_id.clone());
            ctx.nombre_a_dir.insert(pkg_id, dir_id.clone());
            // Two packages in directories of the same name are one name for
            // the extractor: what either declares is declared.
            ctx.pkgs.entry(dir_name.to_string()).or_insert(pkg);
            ctx.deps
                .entry(dir_name.to_string())
                .or_default()
                .extend(cargo_dep_names(&txt));
            renombres_pendientes.extend(
                cargo_renombres(&txt, &ws_renames)
                    .into_iter()
                    .map(|(seccion, escrito, real)| {
                        (dir_name.to_string(), seccion, escrito, real)
                    }),
            );
            if let Some(lib) = cargo_section_value(&txt, "lib", "name") {
                lib_candidatos
                    .entry(lib.replace('-', "_"))
                    .or_default()
                    .insert(dir_id.clone());
            }
            crate_dirs.push((dir_name.to_string(), d));
        }
        // T-RUST-19FX: el paquete de la raíz también reexporta; su
        // escaneo va con el nombre vacío (módulo sin segmento de
        // crate) y su nombre de biblioteca equivale a su raíz.
        if let Some(lib) = ctx.raiz.as_ref().and_then(|r| r.biblioteca.clone()) {
            ctx.nombre_a_dir.insert(lib, String::new());
        }
        if ctx.raiz.is_some() {
            crate_dirs.push((String::new(), root.to_path_buf()));
        }
        // T-RUST-19FZ: el nombre de `[lib]` de un paquete miembro
        // (`otro-pkg` con `[lib] name = "otro"` se escribe
        // `otro::Cosa`) solo traduce si un unico paquete lo declara
        // y no choca con la carpeta ni el paquete de otro (aqui:
        // con lo ya registrado en `nombre_a_dir` hacia otro lado).
        for (lib_id, dirs_lib) in &lib_candidatos {
            if dirs_lib.len() != 1 {
                continue;
            }
            let dir_lib = dirs_lib.iter().next().unwrap();
            if ctx
                .nombre_a_dir
                .get(lib_id)
                .is_some_and(|ya| ya != dir_lib)
            {
                continue;
            }
            ctx.nombre_a_dir
                .entry(lib_id.clone())
                .or_insert_with(|| dir_lib.clone());
            ctx.ruta_alias
                .entry(lib_id.clone())
                .or_insert_with(|| dir_lib.clone());
        }
        // T-RUST-19FZ: el paquete de la raiz tambien renombra.
        if let Some(t) = &root_txt {
            renombres_pendientes.extend(
                cargo_renombres(t, &ws_renames)
                    .into_iter()
                    .map(|(seccion, escrito, real)| (String::new(), seccion, escrito, real)),
            );
        }
        // T-RUST-19FZ: cada renombrado solo vale para el paquete
        // que lo declara, y solo si el paquete real esta en el
        // repositorio. El nombre real entra en `deps` del declarante
        // (paridad con la forma inline en `cargo_dep_names`, para
        // testigos y `crate_ok` de la tabla y la herencia).
        for (crate_dir, seccion, escrito, real) in renombres_pendientes {
            ctx.deps
                .entry(crate_dir.clone())
                .or_default()
                .insert(real.clone());
            let escrito_id = escrito.replace('-', "_");
            let real_id = real.replace('-', "_");
            if escrito_id == real_id {
                continue;
            }
            if let Some(dir_id) = ctx.nombre_a_dir.get(&real_id).cloned() {
                if !dir_id.is_empty() {
                    // F3: por sección; si en la misma sección el
                    // nombre apunta a dos paquetes (p. ej. según
                    // `[target.…]`), `anotar` lo deja en conflicto y
                    // no se traduce.
                    ctx.renombrados
                        .entry(crate_dir)
                        .or_default()
                        .anotar(seccion, escrito_id, dir_id);
                }
            }
        }
        ctx.cargar_reexports(&crate_dirs);
        ctx.a_la_vista = ctx
            .deps
            .iter()
            .map(|(dir, ds)| {
                let mut vistos: HashSet<String> = HashSet::new();
                for d in ds {
                    let d = d.replace('-', "_");
                    let reexporta = ctx.nombre_a_dir.get(&d).and_then(|o| ctx.pub_reach.get(o));
                    vistos.extend(reexporta.into_iter().flatten().cloned());
                    vistos.insert(d);
                }
                (dir.clone(), vistos)
            })
            .collect();
        ctx.crate_de_archivo = rels
            .into_iter()
            .map(|rel| {
                let dir = ctx.crate_dir_de_ruta(rel);
                (rel.clone(), dir.map(|d| (d.to_owned(), d.replace('-', "_"))))
            })
            .collect();
        ctx
    }

    /// T-RUST-19EC retorno: escanea el `src/` de cada crate buscando los
    /// `use` de nivel superior que reexportan nombres de otro crate y los
    /// alias que ligan (la lectura vive en `reexports`).
    fn cargar_reexports(&mut self, dirs: &[(String, std::path::PathBuf)]) {
        // T-RUST-19FZ: los reexportes se leen con el renombrado del
        // crate que los escribe, por nombre de directorio (`_`).
        let renombrados: BTreeMap<String, reexports::Renombrados> = self
            .renombrados
            .iter()
            .map(|(k, m)| (k.replace('-', "_"), m.clone()))
            .collect();
        let (pub_reach, any_reach, aliases, aliases_todos) =
            reexports::cargar(dirs, &self.nombre_a_dir, &renombrados);
        self.pub_reach = pub_reach;
        self.any_reach = any_reach;
        self.aliases = aliases;
        self.aliases_todos = aliases_todos;
    }

    /// T-RUST-19EU: recorre el árbol de módulos de los archivos analizados
    /// (lectura textual en `reexports`) y guarda el módulo real de cada
    /// archivo alcanzado, para aceptar rutas escritas contra módulos
    /// declarados con `#[path]`. Sin fuente legible el mapa queda vacío.
    fn cargar_modulos_ruta(
        &mut self,
        root: &std::path::Path,
        rels: &BTreeSet<String>,
    ) {
        let (reales, archivo) = reexports::modulos_reales(root, rels);
        self.modulos_reales = reales;
        self.modulos_archivo = archivo;
    }

    /// T-RUST-19FW: arma una vez por construcción la tabla de qué
    /// nombra cada comodín (ver `reexports::cargar_globs`): lee las
    /// fuentes `.rs` de `rels`, clasifica la visibilidad de cada
    /// declaración de nivel de módulo por su línea y deja el mapa en
    /// el contexto. Sin fuente legible no hay tabla para ese módulo y
    /// la resolución sigue como siempre.
    fn cargar_globs(
        &mut self,
        root: &std::path::Path,
        g: &Graph,
        rels: &BTreeSet<String>,
    ) {
        use rayon::prelude::*;
        let fuentes: BTreeMap<String, String> = rels
            .par_iter()
            .filter(|rel| rel.ends_with(".rs"))
            .filter_map(|rel| Some((rel.clone(), std::fs::read_to_string(root.join(rel)).ok()?)))
            .collect();
        let mut declarados: BTreeMap<String, BTreeMap<String, reexports::VisMod>> =
            BTreeMap::new();
        let mut cache_lineas: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (sid, s) in &g.symbols {
            if !g.top_level.contains(sid) || g.dueno.contains_key(sid) {
                continue;
            }
            let modulo = g.symmod.get(sid).cloned().unwrap_or_default();
            let vis = match fuentes.get(&s.file) {
                Some(src) => {
                    let lineas = cache_lineas
                        .entry(s.file.as_str())
                        .or_insert_with(|| src.lines().collect());
                    vis_declaracion(lineas, s.line)
                }
                None => reexports::VisMod::Desconocida,
            };
            let entrada = declarados.entry(modulo).or_default();
            entrada
                .entry(s.name.clone())
                .and_modify(|v| {
                    if *v == reexports::VisMod::Desconocida {
                        *v = vis.clone();
                    }
                })
                .or_insert(vis);
        }
        // T-RUST-19FX: los `mod x;` declarados, con su visibilidad; un
        // comodín también trae los módulos del destino.
        let mut mods: BTreeMap<String, reexports::VisMod> = BTreeMap::new();
        for (rel, src) in &fuentes {
            if !src.contains("mod") {
                continue;
            }
            let filemod = reexports::modulo_de_rel(rel);
            for (padre, nombre, vis) in reexports::mods_declarados(src, &filemod) {
                let full =
                    if padre.is_empty() { nombre } else { format!("{padre}::{nombre}") };
                mods.entry(full).or_insert(vis);
            }
        }
        // T-RUST-19FZ: idem para los comodines, por directorio.
        let renombrados: BTreeMap<String, reexports::Renombrados> = self
            .renombrados
            .iter()
            .map(|(k, m)| (k.replace('-', "_"), m.clone()))
            .collect();
        let (globs, contextos) = reexports::cargar_globs(
            &fuentes,
            declarados,
            &mods,
            &self.nombre_a_dir,
            &renombrados,
        );
        self.globs = std::sync::Arc::new(globs);
        self.glob_contextos = contextos;
    }

    /// T-RUST-19FW: la ruta real que el nombre `nombre` tiene en el
    /// módulo `modulo` cuando entra por un comodín de ese módulo, o
    /// nada si ningún comodín lo trae a un único destino visible.
    fn glob_que_nombra(&self, modulo: &str, nombre: &str) -> Option<String> {
        self.globs.item(modulo, nombre)
    }

    /// T-RUST-19FW: como [`Self::glob_que_nombra`] para el módulo del
    /// archivo `rel` (sin entrar a sus módulos en línea).
    fn glob_nombre_en_archivo(&self, rel: &str, nombre: &str) -> Option<String> {
        let modulo = reexports::modulo_de_rel(rel).join("::");
        self.glob_que_nombra(&modulo, nombre)
    }

    /// T-RUST-19FW: la ruta real que un nombre marcado por el
    /// extractor como venido de un comodín (`*::nombre`) tiene en el
    /// archivo `rel`, mirando el módulo del archivo y sus módulos en
    /// línea: solo vale si un único destino decide entre todos ellos.
    fn glob_en_archivo(&self, rel: &str, nombre: &str) -> Option<String> {
        self.unico_en_contextos(rel, |contexto| self.glob_que_nombra(contexto, nombre))
    }

    /// T-RUST-19FX: como [`Self::glob_en_archivo`] para el primer tramo de
    /// una ruta (`util` en `util::Tipo`): ahí manda el módulo, y una
    /// función del mismo nombre no cuenta.
    fn glob_cabeza_en_archivo(&self, rel: &str, primero: &str) -> Option<String> {
        self.unico_en_contextos(rel, |contexto| {
            self.globs.modulo_hijo(contexto, primero)
        })
        .or_else(|| self.glob_en_archivo(rel, primero))
    }

    /// La ruta que `ruta_en` da en los contextos de módulo de `rel`, si
    /// entre todos dan una sola.
    fn unico_en_contextos(
        &self,
        rel: &str,
        ruta_en: impl Fn(&str) -> Option<String>,
    ) -> Option<String> {
        let mut contextos = self.glob_contextos.get(rel).cloned().unwrap_or_default();
        if contextos.is_empty() {
            contextos.push(reexports::modulo_de_rel(rel).join("::"));
        }
        let mut rutas: BTreeSet<String> = BTreeSet::new();
        for contexto in &contextos {
            if let Some(r) = ruta_en(contexto) {
                rutas.insert(r);
            }
        }
        if rutas.len() == 1 {
            rutas.into_iter().next()
        } else {
            None
        }
    }

    /// T-RUST-19EU: el módulo real del símbolo `t` (el de su archivo tras
    /// seguir la cadena de `mod`, más su sufijo en línea), si su archivo
    /// fue alcanzado desde una raíz de crate.
    fn modulo_real_de_simbolo(&self, idx: &ResolveIndex, t: SymId) -> Option<String> {
        let real = self.modulos_reales.get(idx.file(t))?;
        let archivo = self
            .modulos_archivo
            .get(idx.file(t))
            .map(|s| s.as_str())
            .unwrap_or("");
        let sym = idx.symmod(t).unwrap_or("");
        let sufijo = sufijo_tras_modulo(sym, archivo)?;
        Some(unir_modulo(real, sufijo))
    }

    /// T-RUST-19EU: si el módulo real de `t` es `qmods` (el módulo de una
    /// ruta escrita).
    fn modulo_real_cuadra(&self, idx: &ResolveIndex, t: SymId, qmods: &str) -> bool {
        self.modulo_real_de_simbolo(idx, t)
            .is_some_and(|m| m == qmods)
    }

    /// T-RUST-19EU: los módulos que una ruta relativa ya resuelta por el
    /// extractor contra el módulo de archivo del llamante (`super::`,
    /// hijo, `self::`) nombra en módulos reales: se prueba cada cantidad
    /// de `super::` que la ruta pudo haber consumido y se reescribe el
    /// prefijo del llamante de archivo al real. Vacío si el llamante no
    /// está en el mapa o su módulo real coincide con el de archivo.
    fn modulos_candidato_relativo(
        &self,
        idx: &ResolveIndex,
        rel: &str,
        line: i64,
        qmods: &str,
    ) -> Vec<String> {
        let Some(real_caller) = self.modulos_reales.get(rel) else {
            return Vec::new();
        };
        let archivo_caller = self
            .modulos_archivo
            .get(rel)
            .cloned()
            .unwrap_or_else(|| reexports::modulo_de_rel(rel).join("::"));
        if *real_caller == archivo_caller {
            return Vec::new();
        }
        if qmods.is_empty() {
            return Vec::new();
        }
        let caller_orig = idx
            .owner(rel, line)
            .and_then(|s| idx.symmod(s))
            .map(|s| s.to_owned())
            .unwrap_or_else(|| archivo_caller.clone());
        let Some(sufijo) = sufijo_tras_modulo(&caller_orig, &archivo_caller) else {
            return Vec::new();
        };
        let caller_true = unir_modulo(real_caller, sufijo);
        let orig: Vec<&str> = if caller_orig.is_empty() {
            Vec::new()
        } else {
            caller_orig.split("::").collect()
        };
        let verdadero: Vec<&str> = if caller_true.is_empty() {
            Vec::new()
        } else {
            caller_true.split("::").collect()
        };
        let q: Vec<&str> = qmods.split("::").collect();
        let mut out: Vec<String> = Vec::new();
        let max_k = orig.len().min(verdadero.len());
        for k in 0..=max_k {
            let pref = &orig[..orig.len() - k];
            if q.len() >= pref.len() && &q[..pref.len()] == pref {
                let mut cand: Vec<&str> =
                    verdadero[..verdadero.len() - k].to_vec();
                cand.extend(q[pref.len()..].iter().copied());
                let cand_s = cand.join("::");
                if !out.contains(&cand_s) {
                    out.push(cand_s);
                }
            }
        }
        out
    }

    /// T-RUST-19EC retorno: la ruta real que nombra `path` tras seguir el
    /// alias/reexport ligado por un `use`, si el llamante puede verlo.
    fn alias_de(&self, path: &str, caller: &str) -> Option<String> {
        reexports::alias_de(&self.aliases, path, caller)
    }

    /// T-RUST-19FX: la ruta real única que `path` nombra tras seguir la
    /// cadena de alias/reexportes (`pub use` incluidos) visibles desde
    /// `rel`, o `None` si ningún alias visible aplica, si la cadena
    /// cicla o si dos destinos distintos quedan en pie. La visibilidad
    /// es la de [`Self::alias_de`] (`pub use` desde cualquier crate, el
    /// resto solo desde el propio), con el paquete de la raíz como su
    /// propio crate: sus alias pelados solo valen dentro de él y los
    /// de un crate del workspace solo desde ese crate o vía `pub`.
    /// El llamante (el receptor) pone el tope de consultas con su
    /// memo por archivo; acá el tope de vueltas es contra ciclos.
    fn alias_real_unico(&self, rel: &str, path: &str) -> Option<String> {
        let caller = self.crate_norm(rel).map(|c| c.into_owned()).unwrap_or_default();
        let es_raiz_rel = self.raiz.is_some() && PaqueteRaiz::contiene(rel);
        let es_de_raiz = |first: &str| {
            self.raiz.is_some()
                && !self.nombre_a_dir.values().any(|v| !v.is_empty() && v == first)
        };
        let visible = |first: &str, es_pub: bool| {
            if es_de_raiz(first) && !es_raiz_rel {
                return false;
            }
            es_pub || first == caller.as_str() || (es_raiz_rel && es_de_raiz(first))
        };
        let mut actual: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::from([path.to_string()]);
        let mut vistos: std::collections::BTreeSet<std::collections::BTreeSet<String>> =
            std::collections::BTreeSet::new();
        for _ in 0..16 {
            let mut siguiente: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
            let mut cambio = false;
            for p in &actual {
                let expansiones = reexports::expansiones_alias(&self.aliases_todos, p, &visible);
                if expansiones.len() == 1 && expansiones[0] == *p {
                    siguiente.insert(p.clone());
                } else {
                    cambio = true;
                    siguiente.extend(expansiones);
                }
            }
            if siguiente.len() > 16 {
                return None;
            }
            actual = siguiente;
            if !cambio {
                break;
            }
            if !vistos.insert(actual.clone()) {
                return None;
            }
        }
        (actual.len() == 1).then(|| actual.into_iter().next().expect("uno solo"))
    }

    /// T-RUST-19FX: si el archivo tiene contextos de comodín conocidos
    /// (su módulo y los de sus módulos en línea), para no pagar la
    /// búsqueda de comodín en archivos sin ningún `use …::*`.
    fn glob_tiene_contextos(&self, rel: &str) -> bool {
        self.glob_contextos.contains_key(rel)
    }

    /// T-RUST-19CI: a path written with a workspace package's name
    /// (`mcview_views::diff::compare`) in the extractor's naming, which
    /// roots every symbol's module at the crate DIRECTORY (`views::diff`):
    /// the extractor reads one file and cannot know the package name, so
    /// the qualified path of every cross-crate call never matched. Only the
    /// first segment changes, and only when it names a workspace package
    /// whose directory differs from it.
    /// T-RUST-19FZ: la clave de crate del archivo que escribe
    /// (`crate_dir`, o `""` para el paquete de la raiz).
    fn clave_crate<'a>(&'a self, rel: &'a str) -> &'a str {
        self.crate_dir(rel).unwrap_or("")
    }

    fn normalizar_ruta<'a>(&self, path: &'a str) -> Cow<'a, str> {
        self.normalizar_ruta_en(None, path)
    }

    /// [`Self::normalizar_ruta`] con el archivo que escribe la ruta:
    /// su renombrado de dependencia (solo el suyo) manda sobre el
    /// nombre global de paquete o de `[lib]`.
    fn normalizar_ruta_en<'a>(&self, rel: Option<&str>, path: &'a str) -> Cow<'a, str> {
        self.normalizar_con(rel, path, false)
    }

    /// T-RUST-19GF: como [`Self::normalizar_ruta_en`], pero la entrada es
    /// un módulo (una ruta completa sin su último segmento), no un tipo:
    /// `raiz::peer` se lee `peer`, igual que `raiz::Tipo` se lee pelada.
    /// Sin esta variante, la guarda de dos segmentos de la vía léxica
    /// dejaba el prefijo de la biblioteca raíz en el módulo y ningún
    /// símbolo de la lib se encontraba desde `examples/`/`tests/`/bins
    /// ni desde otro crate que nombra la lib raíz por su nombre.
    fn normalizar_modulo_en<'a>(&self, rel: Option<&str>, path: &'a str) -> Cow<'a, str> {
        self.normalizar_con(rel, path, true)
    }

    fn normalizar_con<'a>(
        &self,
        rel: Option<&str>,
        path: &'a str,
        es_modulo: bool,
    ) -> Cow<'a, str> {
        let (first, rest) = match path.split_once("::") {
            Some((f, r)) => (f, Some(r)),
            None => (path, None),
        };
        if let Some(rel) = rel {
            // Sin renombrados para este paquete no se calcula ni la
            // sección: es la consulta de camino en cada ruta escrita.
            let clave = self.clave_crate(rel);
            let renombrados = self.renombrados.get(clave);
            // F3: manda la sección que mira este archivo (normal en
            // `src/`, dev en `tests/`…, build en `build.rs`).
            let dir = renombrados
                .and_then(|m| m.dir_para(reexports::clase_dep_de_rel(rel), first));
            if let Some(dir) = dir {
                return Cow::Owned(match rest {
                    Some(r) => format!("{dir}::{r}"),
                    None => dir.to_owned(),
                });
            }
        }
        match self.ruta_alias.get(first) {
            Some(dir) => Cow::Owned(match rest {
                Some(r) => format!("{dir}::{r}"),
                None => dir.clone(),
            }),
            None => {
                // T-RUST-19FX: el nombre de la biblioteca del paquete de
                // la raíz (el de `[lib] name` si está escrito, si no el
                // del paquete con `-` → `_`) equivale a su raíz, que no
                // lleva segmento de crate: `raiz::nucleo::Tipo` se lee
                // `nucleo::Tipo`, igual que un paquete de subcarpeta se
                // lee por su directorio.
                let es_raiz = self
                    .raiz
                    .as_ref()
                    .and_then(|r| r.biblioteca.as_deref())
                    .is_some_and(|lib| lib == first);
                if es_raiz {
                    match rest {
                        // Solo el nombre: la raíz pelada.
                        None => Cow::Borrowed(""),
                        // Un módulo `raiz::peer` (19GF): equivale a `peer`.
                        Some(r) if es_modulo => Cow::Owned(r.to_string()),
                        // `raiz::mod::Tipo`: la raíz equivale a pelada.
                        // `raiz::Tipo` (dos segmentos) se deja tal cual:
                        // la vía léxica reconoce ese prefijo para
                        // quedarse con la biblioteca y no con el
                        // binario o la prueba que escribe (19EG).
                        Some(r) if r.contains("::") => Cow::Owned(r.to_string()),
                        Some(_) => Cow::Borrowed(path),
                    }
                } else {
                    Cow::Borrowed(path)
                }
            }
        }
    }

    /// Espejo de `_rs_crate_dir_memo`: `crates/<dir>` de un archivo, o `None`
    /// fuera del layout. Devuelve prestado (T-RUST-19BW): sin clonar por sitio.
    fn crate_dir<'a>(&'a self, rel: &'a str) -> Option<&'a str> {
        match self.crate_de_archivo.get(rel) {
            Some(leido) => leido.as_ref().map(|(dir, _)| dir.as_str()),
            None => self.crate_dir_de_ruta(rel),
        }
    }

    /// [`Self::crate_dir`] with `_` for `-`, as paths write it.
    fn crate_norm(&self, rel: &str) -> Option<Cow<'_, str>> {
        match self.crate_de_archivo.get(rel) {
            Some(leido) => leido.as_ref().map(|(_, norm)| Cow::Borrowed(norm.as_str())),
            None => self.crate_dir_de_ruta(rel).map(|d| Cow::Owned(d.replace('-', "_"))),
        }
    }

    fn crate_dir_de_ruta<'a>(&self, rel: &'a str) -> Option<&'a str> {
        // The package with a `Cargo.toml` of its own, wherever it is.
        let propio = reexports::crate_dir_de_rel(rel).filter(|d| self.pkgs.contains_key(*d));
        if propio.is_some() {
            return propio;
        }
        if let Some(rest) = rel.strip_prefix("crates/") {
            if !self.has_crates_dir {
                return None;
            }
            return Some(rest.split('/').next().unwrap_or(""));
        }
        if self.root_is_crates {
            return Some(rel.split('/').next().unwrap_or(""));
        }
        None
    }

    /// T-RUST-19BY: a written path rooted at a crate outside the
    /// workspace (`std::time::Instant::now`, `serde_json::from_str`) names
    /// that crate's item, never a project symbol that shares its last
    /// segment. External means std/core/alloc, or a dependency the calling
    /// crate declares that is not a workspace package. A module of the
    /// caller's own package wins: `crate::b::f` in `crates/core` arrives as
    /// `core::b::f`, and so does `crate::core::f` in the root package. So
    /// does one of a package it depends on: `my_core::b::f` is read as
    /// `core::b::f` when the directory of `my-core` is `core`.
    fn ruta_externa(&self, rel: &str, path: &str) -> bool {
        let first = match path.split_once("::") {
            Some((f, _)) => f.trim_start_matches("::"),
            None => return false,
        };
        // T-RUST-19FZ: el nombre escrito de un renombrado del propio
        // llamante a un paquete del repositorio no es externo, aunque
        // este entre sus dependencias.
        let clave = self.clave_crate(rel);
        let clase = reexports::clase_dep_de_rel(rel);
        if self
            .renombrados
            .get(clave)
            .is_some_and(|m| m.dir_para(clase, first).is_some())
        {
            return false;
        }
        if matches!(first, "std" | "core" | "alloc") {
            let a_la_vista = self.crate_dir(rel).is_none_or(|d| {
                d == first
                    || self.pkgs.get(first).is_some_and(|pkg| {
                        self.deps.get(d).is_some_and(|ds| ds.contains(pkg))
                    })
            });
            return !(a_la_vista && self.en_modulo_homonimo(path));
        }
        let es_del_workspace = self.pkgs.iter().any(|(dir, pkg)| {
            como_ruta(dir, first) || como_ruta(pkg, first)
        }) || self.nombre_a_dir.contains_key(first);
        if es_del_workspace {
            return false;
        }
        let deps = match self.crate_dir(rel) {
            Some(d) => self.deps.get(d),
            None => self
                .raiz
                .as_ref()
                .filter(|_| PaqueteRaiz::contiene(rel))
                .map(|p| &p.deps),
        };
        deps.is_some_and(|ds| ds.iter().any(|d| como_ruta(d, first)))
    }

    /// Whether `path`, which starts like a crate of the language, goes into
    /// a module of the project of the same name: to an item of it
    /// (`core::run`), to a type of it (`core::Engine::new`; the real ones
    /// have none at their root) or to a module it has (`core::parse::run`,
    /// not `core::mem::swap`).
    fn en_modulo_homonimo(&self, path: &str) -> bool {
        let mut partes = path.split("::");
        let (Some(first), Some(second)) = (partes.next(), partes.next()) else {
            return false;
        };
        if partes.next().is_none() || second.starts_with(|c: char| c.is_uppercase()) {
            return self.modulos_homonimos.contains(first);
        }
        self.modulos_homonimos.contains(&format!("{first}::{second}"))
    }

    /// Reads which modules of the project are called `std`, `core` or
    /// `alloc`, and which ones they have right inside.
    fn cargar_modulos_homonimos(&mut self, g: &Graph) {
        let mut out = BTreeSet::new();
        for m in g.symmod.values().chain(self.modulos_archivo.values()) {
            let mut partes = m.split("::");
            let first = partes.next().unwrap_or("");
            if matches!(first, "std" | "core" | "alloc") {
                out.insert(first.to_owned());
                out.extend(partes.next().map(|second| format!("{first}::{second}")));
            }
        }
        self.modulos_homonimos = out;
    }

    /// `crate::cache::Store` in the root package arrives as `cache::Store`,
    /// so a dependency with the name of one of its own top-level modules
    /// cannot be told apart from it: the module wins. So does a nested
    /// package, whose modules start with its directory.
    fn apartar_modulos_raiz(&mut self, g: &Graph) {
        let Some(raiz) = self.raiz.as_mut() else {
            return;
        };
        if raiz.deps.is_empty() {
            return;
        }
        let propios: BTreeSet<&str> = g
            .symbols
            .keys()
            .filter_map(|id| g.symmod.get(id))
            .filter_map(|m| m.split("::").next())
            .collect();
        raiz.deps
            .retain(|d| !propios.contains(d.replace('-', "_").as_str()));
    }

    /// The rest of a path written with the root package's library name
    /// (`mylib::a::f` → `a::f`): the extractor names the modules of a root
    /// package without a crate prefix, so the written path never matched.
    fn ruta_en_biblioteca_raiz<'a>(&self, path: &'a str) -> Option<&'a str> {
        let biblioteca = self.raiz.as_ref()?.biblioteca.as_deref()?;
        let (first, rest) = path.split_once("::")?;
        (first == biblioteca).then_some(rest)
    }

    /// T-RUST-19EC: dir (con `-` como `_`) del crate del workspace al que
    /// apunta el primer segmento de `path` ya normalizado, o `None` si el
    /// primer segmento no nombra un crate del workspace (o no hay ruta
    /// calificada). Un nombre traído por `use crate::…`/`super::…` sin
    /// resolver tampoco es origen de crate.
    fn crate_origen(&self, path: &str) -> Option<String> {
        if !path.contains("::") {
            return None;
        }
        let first = path.split("::").next()?;
        if first.is_empty() || matches!(first, "crate" | "self" | "super" | "Self") {
            return None;
        }
        self.pkgs
            .keys()
            .find(|dir| dir.replace('-', "_") == first)
            .map(|dir| dir.replace('-', "_"))
            .or_else(|| {
                // T-RUST-19FZ: nombre de paquete o `[lib] name` ya
                // traducido en `nombre_a_dir`.
                self.nombre_a_dir
                    .get(first)
                    .filter(|d| !d.is_empty())
                    .cloned()
            })
    }

    /// Espejo de `_rs_crate_ok_memo`: verdadero salvo que el destino viva en
    /// un crate que el llamante nunca declaró. Mismo crate siempre pasa; sin
    /// info de crates (fixture) pasa todo. T-RUST-19EC retorno: también pasa
    /// si el destino llega reexportado (`pub use`) por un crate que el
    /// llamante sí declaró — el llamante nombra al facade, el símbolo vive
    /// en el crate reexportado y declarar al facade es declararlo a él.
    fn crate_ok(&self, rel: &str, target_rel: &str) -> bool {
        let (Some(a), Some(b)) = (self.crate_dir(rel), self.crate_dir(target_rel)) else {
            return true;
        };
        if a == b {
            return true;
        }
        let pkg_b = self.pkgs.get(b).map(String::as_str).unwrap_or(b);
        self.deps.get(a).is_some_and(|ds| ds.contains(pkg_b))
            || self.a_la_vista.get(a).is_some_and(|vistos| {
                self.crate_norm(target_rel).is_some_and(|b| vistos.contains(b.as_ref()))
            })
    }
}

/// T-RUST-19FZ (F5): `txt` con el contenido de los textos multilinea
/// (`"""…"""` y `'''…'''`) borrado (espacios, salvo los saltos de
/// linea): lo que hay dentro, p. ej. un `[dependencies]` fingido en un
/// `description`, no es una seccion ni una entrada. Las comillas de una
/// linea y los comentarios se respetan, para no tomar por apertura un
/// `'''` que vive dentro de ellos.
fn limpiar_ml(txt: &str) -> Cow<'_, str> {
    // Sin comillas triples no hay nada que borrar: el texto pasa
    // prestado en vez de copiarse por cada lectura de un `Cargo.toml`.
    if !txt.contains("\"\"\"") && !txt.contains("'''") {
        return Cow::Borrowed(txt);
    }
    #[derive(PartialEq, Clone, Copy)]
    enum St {
        Normal,
        Basico,
        Literal,
        MlBasico,
        MlLiteral,
        Comentario,
    }
    let b = txt.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut st = St::Normal;
    let mut i = 0;
    while i < b.len() {
        match st {
            St::Normal => {
                if b[i..].starts_with(b"\"\"\"") {
                    out.extend(b"   ");
                    i += 3;
                    st = St::MlBasico;
                } else if b[i..].starts_with(b"'''") {
                    out.extend(b"   ");
                    i += 3;
                    st = St::MlLiteral;
                } else if b[i] == b'"' {
                    out.push(b[i]);
                    i += 1;
                    st = St::Basico;
                } else if b[i] == b'\'' {
                    out.push(b[i]);
                    i += 1;
                    st = St::Literal;
                } else if b[i] == b'#' {
                    out.push(b[i]);
                    i += 1;
                    st = St::Comentario;
                } else {
                    out.push(b[i]);
                    i += 1;
                }
            }
            St::Basico => {
                out.push(b[i]);
                if b[i] == b'\\' && i + 1 < b.len() {
                    out.push(b[i + 1]);
                    i += 2;
                    continue;
                }
                if b[i] == b'"' || b[i] == b'\n' {
                    st = St::Normal;
                }
                i += 1;
            }
            St::Literal => {
                out.push(b[i]);
                if b[i] == b'\'' || b[i] == b'\n' {
                    st = St::Normal;
                }
                i += 1;
            }
            St::Comentario => {
                out.push(b[i]);
                if b[i] == b'\n' {
                    st = St::Normal;
                }
                i += 1;
            }
            St::MlBasico | St::MlLiteral => {
                let cierre: &[u8] = if st == St::MlBasico { b"\"\"\"" } else { b"'''" };
                let escapado = st == St::MlBasico && i > 0 && b[i - 1] == b'\\';
                if b[i..].starts_with(cierre) && !escapado {
                    out.extend(b"   ");
                    i += 3;
                    st = St::Normal;
                } else {
                    out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
            }
        }
    }
    Cow::Owned(
        String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()),
    )
}

/// `name = "..."` bajo una cabecera exacta `[section]` (línea a línea, sin
/// parser TOML). Espejo de `_cargo_section_value`.
fn cargo_section_value(txt: &str, section: &str, key: &str) -> Option<String> {
    let limpio = limpiar_ml(txt);
    let header = format!("[{section}]");
    let mut in_sec = false;
    for ln in limpio.lines() {
        let s = ln.trim();
        if s.starts_with('[') {
            in_sec = s == header;
            continue;
        }
        if !in_sec {
            continue;
        }
        let Some(rest) = s.strip_prefix(key) else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim();
        let Some(q) = rest.strip_prefix('"') else { continue };
        let Some(end) = q.find('"') else { continue };
        if !q[end + 1..].trim().is_empty() || end == 0 {
            continue;
        }
        return Some(q[..end].to_string());
    }
    None
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Nombres que un archivo Rust trae a scope con `use` + si tiene glob.
/// Espejo sin regex de `_parse_use_names` (`extraction/rs.py`): sentencias
/// `use` al inicio de línea (`pub use` incluido, cuerpo hasta `;`, puede
/// abarcar líneas); por sentencia cuentan el alias y el nombre original de
/// cada `as`, y el último segmento de cada parte separada por comas fuera
/// de las cláusulas `as` (salvo `self`/`super`/`crate`); un `*` solo levanta
/// el flag de glob.
fn parse_use_names(src: &str) -> (BTreeSet<String>, bool) {
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut glob = false;
    for stmt in use_statements(src) {
        if stmt.contains('*') && glob_trae_del_proyecto(&stmt) {
            glob = true;
        }
        // Palabras con rango: para hallar cláusulas `orig as alias`.
        let bytes = stmt.as_bytes();
        let mut words: Vec<(usize, usize)> = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if is_word_byte(bytes[i]) {
                let start = i;
                while i < bytes.len() && is_word_byte(bytes[i]) {
                    i += 1;
                }
                words.push((start, i));
            } else {
                i += 1;
            }
        }
        let mut cleaned: Vec<u8> = stmt.bytes().collect();
        for w in words.windows(3) {
            let (mid_s, mid_e) = w[1];
            if &stmt[mid_s..mid_e] == "as" {
                names.insert(stmt[w[0].0..w[0].1].to_string());
                names.insert(stmt[w[2].0..w[2].1].to_string());
                for b in &mut cleaned[w[0].0..w[2].1] {
                    *b = b' ';
                }
            }
        }
        let cleaned = String::from_utf8_lossy(&cleaned).replace(['{', '}'], " ");
        for part in cleaned.split(',') {
            let segs: Vec<&str> = part.split("::").map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
            if let Some(last) = segs.last() {
                if is_ident(last) && !matches!(*last, "self" | "super" | "crate") {
                    names.insert(last.to_string());
                }
            }
        }
    }
    (names, glob)
}

/// T-RUST-19CF: whether a glob `use` can bring project names into the
/// file's scope. `use super::*;` is the test-module idiom: it re-imports
/// the names of the file that holds the module, which are in scope there
/// already, and raising the file-wide flag with it made every call in the
/// file (`.collect()` on an iterator included) bind firmly to any project
/// function of that name. A glob over `std`, `core` or `alloc` names no
/// project symbol either.
fn glob_trae_del_proyecto(stmt: &str) -> bool {
    // `stmt` is the body after `use`, as `use_statements` gives it.
    let root = stmt
        .trim()
        .trim_start_matches("::")
        .split("::")
        .next()
        .unwrap_or("")
        .trim();
    !matches!(root, "super" | "std" | "core" | "alloc")
}

/// Nombres de las dependencias que un paquete declara, tal como se
/// declaran: las de siempre, las de pruebas (`[dev-dependencies]`), las de
/// `build.rs` (`[build-dependencies]`) y las de una plataforma
/// (`[target.….dependencies]`), y el paquete real de una renombrada
/// (`foo = { package = "bar" }`). No las de `[workspace.dependencies]`, que
/// solo fijan la versión. Con las formas habituales de declararlas:
/// `nombre.workspace = true` (la dependencia vive en
/// `[workspace.dependencies]`) y la tabla propia `[dependencies.nombre]`
/// (lo que sigue ya no son entradas sueltas: `version = …` no es un crate).
fn cargo_dep_names(txt: &str) -> BTreeSet<String> {
    let limpio = limpiar_ml(txt);
    let mut out = BTreeSet::new();
    let mut in_dep = false;
    for ln in limpio.lines() {
        let s = ln.trim();
        if s.starts_with('[') {
            let seccion = s.split(']').next().unwrap_or("").trim_start_matches('[').trim();
            let de_deps = |t: &str| {
                t.ends_with("dependencies") && !t.starts_with("workspace") && !t.starts_with("patch")
            };
            in_dep = de_deps(seccion);
            if !in_dep {
                if let Some((_, nombre)) = seccion.rsplit_once('.').filter(|(t, _)| de_deps(t)) {
                    let nombre = nombre.trim().trim_matches('"');
                    if !nombre.is_empty()
                        && nombre
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    {
                        out.insert(nombre.to_string());
                    }
                }
            }
            continue;
        }
        if !in_dep {
            continue;
        }
        // Clave entrecomillada (`"foo-bar" = …`) o pelada.
        let (name, name_len) = if let Some(resto) = s.strip_prefix('"') {
            match resto.find('"') {
                Some(fin) => (&s[1..1 + fin], 1 + fin + 1),
                None => continue,
            }
        } else {
            let len = s
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .map(|c| c.len_utf8())
                .sum::<usize>();
            if len == 0 {
                continue;
            }
            (&s[..len], len)
        };
        let mut rest = s[name_len..].trim_start();
        // `nombre.workspace = true`: tras el nombre viene `.workspace`.
        if let Some(r) = rest.strip_prefix(".workspace") {
            rest = r.trim_start();
        }
        if rest.starts_with('=') {
            out.insert(name.to_string());
            let real = rest.split([',', '{']).find_map(|campo| {
                let valor = campo.trim_start().strip_prefix("package")?.trim_start();
                valor.strip_prefix('=')?.trim_start().strip_prefix('"')?.split('"').next()
            });
            out.extend(real.map(str::to_owned));
        }
    }
    out
}

/// T-RUST-19FZ: `(clave, resto)` de una entrada `clave = …` o
/// `clave.workspace = …` (clave entrecomillada o pelada, como en
/// [`cargo_dep_names`]).
fn clave_y_resto(s: &str) -> Option<(String, &str)> {
    let (name, len) = if let Some(resto) = s.strip_prefix('"') {
        let fin = resto.find('"')?;
        (&s[1..1 + fin], 1 + fin + 1)
    } else {
        let len = s
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .map(|c| c.len_utf8())
            .sum::<usize>();
        if len == 0 {
            return None;
        }
        (&s[..len], len)
    };
    Some((name.to_owned(), s[len..].trim_start()))
}

/// T-RUST-19FZ: el valor entrecomillado tras el primer `=` de `rest`.
fn cadena_tras_igual(rest: &str) -> Option<String> {
    let valor = rest.split_once('=')?.1.trim();
    let q = valor.strip_prefix('"')?;
    Some(q[..q.find('"')?].to_owned())
}

/// T-RUST-19FZ: si el campo `campo` de una tabla inline vale `true`.
fn campo_es_verdadero(valor: &str, campo: &str) -> bool {
    valor.split([',', '{']).any(|p| {
        p.trim_start()
            .strip_prefix(campo)
            .is_some_and(|r| r.trim_start().strip_prefix('=').is_some_and(|v| v.trim_start().starts_with("true")))
    })
}

/// T-RUST-19FZ: el `package = "…"` de una tabla inline, si lo hay.
fn campo_package(valor: &str) -> Option<String> {
    valor.split([',', '{']).find_map(|campo| {
        let v = campo.trim_start().strip_prefix("package")?.trim_start();
        let v = v.strip_prefix('=')?.trim_start().strip_prefix('"')?;
        Some(v[..v.find('"')?].to_owned())
    })
}

/// T-RUST-19FZ: una dependencia declarada, con su nombre escrito,
/// el paquete real si lo renombra y si se hereda del workspace.
struct DepDecl {
    seccion: reexports::SeccionDep,
    nombre: String,
    package: Option<String>,
    heredada: bool,
}

/// T-RUST-19FZ (F3): clasifica la cabecera `c` (sin corchetes): la
/// sección de dependencias que abre (normal/dev/build, pelada o
/// `[target.…]`, hueco incluido) y, si es la tabla propia de una
/// dependencia (`[….dependencies.nombre]`), su nombre escrito.
/// `(None, None)`: ni sección ni tabla de dependencias.
fn clasificar_deps(
    c: &str,
    solo_workspace: bool,
) -> (Option<reexports::SeccionDep>, Option<String>) {
    use reexports::SeccionDep;
    let seccion_de = |t: &str| -> Option<SeccionDep> {
        if t.starts_with("workspace") || t.starts_with("patch") {
            return None;
        }
        if t == "dev-dependencies" || t.ends_with(".dev-dependencies") {
            Some(SeccionDep::Dev)
        } else if t == "build-dependencies" || t.ends_with(".build-dependencies") {
            Some(SeccionDep::Build)
        } else if t == "dependencies" || t.ends_with(".dependencies") {
            Some(SeccionDep::Normal)
        } else {
            None
        }
    };
    let nombre_tabla = |n: &str| {
        let n = n.trim().trim_matches('"').trim_matches('\'');
        (!n.is_empty()
            && n.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
        .then(|| n.to_owned())
    };
    if solo_workspace {
        if c == "workspace.dependencies" {
            return (Some(SeccionDep::Normal), None);
        }
        if let Some(n) = c.strip_prefix("workspace.dependencies.") {
            return match nombre_tabla(n) {
                Some(n) => (Some(SeccionDep::Normal), Some(n)),
                None => (None, None),
            };
        }
        return (None, None);
    }
    if let Some(sec) = seccion_de(c) {
        return (Some(sec), None);
    }
    match c.rsplit_once('.') {
        Some((pre, nombre)) if seccion_de(pre).is_some() => match nombre_tabla(nombre) {
            Some(n) => (seccion_de(pre), Some(n)),
            None => (None, None),
        },
        _ => (None, None),
    }
}

/// T-RUST-19FZ: las dependencias declaradas en `txt` (las mismas
/// secciones que [`cargo_dep_names`], o solo
/// `[workspace.dependencies]` si `solo_workspace`), en las formas
/// inline (`base = { … }`), punteada (`base.workspace = true`) y de
/// tabla (`[dependencies.base]` con `package = …` dentro).
fn cargo_deps_declaradas(txt: &str, solo_workspace: bool) -> Vec<DepDecl> {
    let limpio = limpiar_ml(txt);
    let mut out: Vec<DepDecl> = Vec::new();
    let mut en_deps: Option<reexports::SeccionDep> = None;
    let mut tabla: Option<DepDecl> = None;
    for ln in limpio.lines() {
        let s = ln.trim();
        if s.starts_with('[') {
            if let Some(t) = tabla.take() {
                out.push(t);
            }
            let contenido = match (s.find('['), s.rfind(']')) {
                (Some(a), Some(b)) if b > a => s[a + 1..b].trim(),
                _ => "",
            };
            let (seccion, nombre_tabla) = clasificar_deps(contenido, solo_workspace);
            en_deps = seccion;
            tabla = nombre_tabla.map(|n| DepDecl {
                seccion: seccion.unwrap_or(reexports::SeccionDep::Normal),
                nombre: n,
                package: None,
                heredada: false,
            });
            if tabla.is_some() {
                en_deps = None;
            }
            continue;
        }
        if let Some(t) = tabla.as_mut() {
            if let Some((clave, rest)) = clave_y_resto(s) {
                if clave == "package" {
                    t.package = cadena_tras_igual(rest);
                } else if clave == "workspace"
                    && rest.split_once('=').is_some_and(|(_, v)| v.trim_start().starts_with("true"))
                {
                    t.heredada = true;
                }
            }
            continue;
        }
        let Some(seccion) = en_deps else { continue };
        let Some((nombre, mut rest)) = clave_y_resto(s) else { continue };
        let mut heredada = false;
        if let Some(r) = rest.strip_prefix(".workspace") {
            heredada = true;
            rest = r.trim_start();
        }
        if !rest.starts_with('=') {
            continue;
        }
        let valor = &rest[1..];
        out.push(DepDecl {
            seccion,
            nombre,
            heredada: heredada || campo_es_verdadero(valor, "workspace"),
            package: campo_package(valor),
        });
    }
    if let Some(t) = tabla.take() {
        out.push(t);
    }
    out
}

/// T-RUST-19FZ: renombrados declarados en `[workspace.dependencies]`
/// del `Cargo.toml` raiz: nombre escrito → paquete real.
fn cargo_renombres_ws(txt: &str) -> BTreeMap<String, String> {
    cargo_deps_declaradas(txt, true)
        .into_iter()
        .filter_map(|d| d.package.map(|p| (d.nombre, p)))
        .collect()
}

/// T-RUST-19FZ (F3): renombrados de un paquete: (sección, nombre
/// escrito, paquete real), solo donde hay renombre explicito o
/// herencia resuelta contra `ws` (`[workspace.dependencies]` del
/// raiz). Vale para `[dependencies]`, `[dev-dependencies]`,
/// `[build-dependencies]`, sus variantes `[target.…]` (hueco: también
/// las de dev/build) y la tabla propia de cada una.
fn cargo_renombres(
    txt: &str,
    ws: &BTreeMap<String, String>,
) -> Vec<(reexports::SeccionDep, String, String)> {
    cargo_deps_declaradas(txt, false)
        .into_iter()
        .filter_map(|d| {
            let real = d.package.or_else(|| d.heredada.then(|| ws.get(&d.nombre).cloned()).flatten());
            real.map(|r| (d.seccion, d.nombre, r))
        })
        .collect()
}

/// T-RUST-19FR: con `go` o `rust` declarado el repositorio puede mezclar
/// lenguajes y cada archivo se resuelve con las reglas del suyo; con
/// `python` o `typescript` declarado no cambia nada (ya leen un solo
/// lenguaje).
fn es_multilenguaje(cfg: &Config) -> bool {
    matches!(cfg.language.as_str(), "go" | "rust")
}

/// T-RUST-19FR: ¿`rel` se resuelve con las reglas de `lang`? En modo
/// multilenguaje manda la familia del archivo (registro del extractor);
/// fuera de él, el lenguaje declarado, como siempre.
fn archivo_es_de(cfg: &Config, rel: &str, lang: &str) -> bool {
    if es_multilenguaje(cfg) {
        mcview_extract::language_family_for_path(rel) == Some(lang)
    } else {
        cfg.language == lang
    }
}

/// T-RUST-19FR: ¿hay archivos de la familia `lang` entre los hechos? Un
/// contexto (Rust/TS/Go) solo se carga si hay archivos de su lenguaje.
fn hay_familia(facts_by_file: &BTreeMap<String, FileFacts>, lang: &str) -> bool {
    facts_by_file
        .keys()
        .any(|rel| mcview_extract::language_family_for_path(rel) == Some(lang))
}

/// T-RUST-19FR: filtro fail-open para consultas directas a `g.by_name`:
/// el candidato vale si su familia es `fam` o no se conoce.
fn misma_familia(archivo: &str, fam: &str) -> bool {
    match mcview_extract::language_family_for_path(archivo) {
        None => true,
        Some(f) => f == fam,
    }
}

/// Construye el grafo desde hechos por archivo + config. Espejo de
/// `Project._build` (sin la parte de lectura de archivos: eso es extracción)
/// seguido de `_seed_from_surfaces`, igual que `__init__` en Python.
pub fn build(facts_by_file: &BTreeMap<String, FileFacts>, cfg: &Config) -> Graph {
    let mut g = Graph::default();
    // Hechos por archivo ya resueltos en el inventario global de Python se
    // guardan aparte para la pasada de resolución.
    let mut alias_by_file: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    // Métodos de `impl Trait for Tipo` por archivo (T-RUST-19M): se juntan en
    // el paso 1 para no releer los hechos durante la resolución.
    let mut impl_por_archivo: BTreeMap<String, Vec<(i64, String, String, String)>> =
        BTreeMap::new();
    // T-RUST-19EB: campos declarados de todo el crate, por ruta
    // calificada del dueño y por nombre pelado.
    let mut decl_index = DeclIndex::default();
    // T-RUST-19BD: retornos declarados de todo el crate, crudos por
    // archivo; el índice por símbolo se arma tras el paso 1.
    let mut ret_rows: Vec<(String, mcview_facts::FnReturn)> = Vec::new();
    // T-RUST-19EP retorno: alias de tipo de todo el crate.
    let mut alias_tipos = TypeAliasIndex::default();

    // Paso 1 — composición del inventario.
    for (rel, facts) in facts_by_file {
        // T-RUST-19EC: líneas de la fuente (solo Rust) para saber qué
        // símbolos son privados; sin lectura no hay dato (fail-open).
        let lineas_fuente: Option<Vec<String>> = if archivo_es_de(cfg, rel, "rust") {
            std::fs::read_to_string(cfg.root.join(rel))
                .ok()
                .map(|t| t.lines().map(|l| l.to_owned()).collect())
        } else {
            None
        };
        for sym in &facts.symbols {
            let s = Symbol {
                name: sym.name.clone(),
                kind: sym.kind.clone(),
                file: rel.clone(),
                line: sym.line as i64,
                end: sym.end as i64,
            };
            let module = &sym.module;
            let id = s.id();
            if !module.is_empty() {
                g.symmod.insert(id.clone(), module.clone());
            }
            g.symbols.insert(id.clone(), s);
            g.by_file.entry(rel.clone()).or_default().push(id.clone());
            g.by_name.entry(sym.name.clone()).or_default().push(id.clone());
            if let Some(lineas) = &lineas_fuente {
                g.fuente_legible.insert(id.clone());
                if !linea_es_pub(lineas, sym.line as i64) {
                    g.privados.insert(id.clone());
                }
                if linea_es_macro(lineas, sym.line as i64) {
                    g.macros.insert(id.clone());
                    let desde = (sym.line as usize).saturating_sub(1);
                    let hasta = (sym.end as usize).min(lineas.len());
                    if desde < hasta {
                        let texto = lineas[desde..hasta].join("\n");
                        let rutas = rutas_dollar_crate(&texto);
                        if !rutas.is_empty() {
                            g.macro_crate_paths.insert(id.clone(), rutas);
                        }
                        let llamadas = mcview_facts::macro_bare_calls(&texto);
                        if !llamadas.is_empty() {
                            g.macro_bare_calls.insert(id.clone(), llamadas);
                        }
                    }
                }
            }
        }
        for scope in &facts.locales {
            g.locales.insert(
                format!("{rel}:{}:{}", scope.line, scope.name),
                scope.names.iter().cloned().collect(),
            );
        }
        if !facts.default_exports.is_empty() {
            g.default_exports
                .insert(rel.clone(), facts.default_exports.clone());
        }
        if facts.is_module {
            g.es_modules.insert(rel.clone());
        }
        if !facts.named_exports.is_empty() {
            g.named_exports
                .insert(rel.clone(), facts.named_exports.clone());
        }
        if !facts.export_aliases.is_empty() {
            g.export_aliases
                .insert(rel.clone(), facts.export_aliases.clone());
        }
        if !facts.reexports.is_empty() {
            g.reexports.insert(
                rel.clone(),
                facts
                    .reexports
                    .iter()
                    .map(|r| (r.exported.clone(), r.imported.clone(), r.spec.clone()))
                    .collect(),
            );
        }
        if !facts.ns_imports.is_empty() {
            g.ns_imports.insert(rel.clone(), facts.ns_imports.clone());
        }
        g.analyzed_files.insert(rel.clone());
        for nm in &facts.ambient {
            if !nm.is_empty() {
                g.ambient.insert((rel.clone(), nm.clone()));
            }
        }
        if !facts.alias.is_empty() {
            alias_by_file.insert(rel.clone(), facts.alias.clone());
        }
        for b in &facts.branches {
            g.branches.insert(format!("{rel}:{}", b.line), b.mark.clone());
        }
        // T-RUST-19AM: dueños de métodos Go por id de símbolo (el
        // receptor base). Se resuelve por (línea, nombre) contra el
        // inventario ya compuesto del archivo.
        for m in &facts.method_owners {
            if m.owner.is_empty() {
                continue;
            }
            if let Some(sid) = id_por_sitio(&g, rel, m.line as i64, &m.name) {
                g.dueno.insert(sid, m.owner.clone());
            }
        }
        for c in &facts.cfg_conds {
            if let Some(sid) = id_por_sitio(&g, rel, c.line as i64, &c.name) {
                g.build_conds.entry(sid).or_default().insert(c.cfg.clone());
            }
        }
        // T-RUST-19BF: trait de cada `impl Trait for Tipo` por id de
        // símbolo (misma resolución por (línea, nombre)): la ruta
        // `Trait::m` despacha a estos métodos aunque su dueño sea otro.
        for m in &facts.impl_methods {
            if m.trait_name.is_empty() {
                continue;
            }
            if let Some(sid) = id_por_sitio(&g, rel, m.line as i64, &m.name) {
                g.impl_traits
                    .entry(sid)
                    .or_default()
                    .insert(m.trait_name.clone());
            }
        }
        // T-RUST-19C retorno 1: el barrel solo reexporta (sin símbolos);
        // igual cuenta como archivo conocido para que el spec resuelva a
        // él y la cadena siga hasta la declaración.
        g.by_file.entry(rel.clone()).or_default();
        // T-RUST-19M: se guarda para la pasada post-materialización.
        if archivo_es_de(cfg, rel, "rust") && !facts.impl_methods.is_empty() {
            impl_por_archivo.insert(
                rel.clone(),
                facts
                    .impl_methods
                    .iter()
                    .map(|m| {
                        (
                            m.line as i64,
                            m.name.clone(),
                            m.trait_name.clone(),
                            m.trait_path.clone(),
                        )
                    })
                    .collect(),
            );
        }
        // T-RUST-19EB: campos declarados para los receptores diferidos.
        // Los demás lenguajes los leen en `receptor`.
        for d in &facts.decl_fields {
            if !archivo_es_de(cfg, rel, "rust") {
                break;
            }
            if d.owner.is_empty() || d.type_path.is_empty() {
                continue;
            }
            decl_index
                .exact
                .entry((
                    d.module.clone(),
                    d.owner.clone(),
                    d.variant.clone(),
                    d.field.clone(),
                    d.index,
                ))
                .or_default()
                .insert(d.type_path.clone());
            decl_index
                .bare
                .entry((d.owner.clone(), d.variant.clone(), d.field.clone(), d.index))
                .or_default()
                .insert((d.module.clone(), d.type_path.clone()));
        }
        // T-RUST-19BD: retornos declarados de este archivo.
        if archivo_es_de(cfg, rel, "rust") {
            for r in &facts.fn_returns {
                ret_rows.push((rel.clone(), r.clone()));
            }
        }
        // T-RUST-19EP retorno: alias de tipo de este archivo.
        for a in &facts.type_aliases {
            if a.name.is_empty() || a.target_name.is_empty() {
                continue;
            }
            alias_tipos
                .por_nombre
                .entry(a.name.clone())
                .or_default()
                .insert(a.target_name.clone());
            if !a.module.is_empty() {
                alias_tipos
                    .por_ruta
                    .entry(format!("{}::{}", a.module, a.name))
                    .or_default()
                    .insert(a.target_name.clone());
            }
        }
    }
    // T-RUST-19AS: archivos bajo `external = [...]` del toml. Se indexan
    // igual que el resto (sus llamadas resuelven y mantienen vivo lo que
    // las usa); `levels` los aparta del hallazgo DEAD_CANDIDATE.
    g.external_files = facts_by_file
        .keys()
        .filter(|rel| cfg.is_external(rel))
        .cloned()
        .collect();
    // sort estable por span ascendente: el más ajustado primero.
    let symbols = &g.symbols;
    for lst in g.by_file.values_mut() {
        lst.sort_by_key(|sid| symbols[sid].end - symbols[sid].line);
    }
    // T-RUST-19C: topes de archivo — sin otro símbolo del archivo que los
    // contenga (mismo predicado que `by_containment`: inicio estricto).
    // Solo ellos (o un exportado) reciben aristas cross-file por nombre.
    for lst in g.by_file.values() {
        for sid in lst {
            let s = &g.symbols[sid];
            let anidado = lst.iter().any(|otro| {
                otro != sid && {
                    let o = &g.symbols[otro];
                    o.line < s.line && s.end <= o.end
                }
            });
            if !anidado {
                g.top_level.insert(sid.clone());
            }
        }
    }

    // Paso 2 — resolución cross-file y razones de raíz. En proyectos Rust
    // la resolución lleva el contexto de crates (T-RUST-07F, espejo de
    // `rs.py`); en los demás, `None` y la resolución genérica de siempre.
    // T-RUST-19FR: en multilenguaje el contexto se carga solo si hay
    // archivos de su lenguaje; declarado, como siempre.
    let multi = es_multilenguaje(cfg);
    let mut rs_ctx = if cfg.language == "rust"
        || (multi && hay_familia(facts_by_file, "rust"))
    {
        Some(RsCtx::load(&cfg.root, facts_by_file.keys()))
    } else {
        None
    };
    // T-RUST-19GO rework: el mapa nombre-de-crate → directorio que el
    // contexto ya conoce viaja en el grafo para la vista.
    if let Some(ctx) = &rs_ctx {
        g.crate_names = ctx.nombre_a_dir.clone();
    }
    // T-RUST-19EU: el mapa de módulos reales (`#[path]`) se carga aparte
    // de los crates del workspace: vale también sin árbol `crates/`.
    if let Some(ctx) = rs_ctx.as_mut() {
        let rels: BTreeSet<String> = facts_by_file.keys().cloned().collect();
        ctx.cargar_modulos_ruta(&cfg.root, &rels);
        ctx.apartar_modulos_raiz(&g);
        ctx.cargar_modulos_homonimos(&g);
        ctx.cargar_globs(&cfg.root, &g, &rels);
    }
    // T-RUST-19B: en TypeScript la resolución de estáticos no relativos lee
    // los tsconfig/jsconfig bajo `cfg.root` (perezoso con memo, como `RsCtx`
    // pero por llamante); en los demás lenguajes, `None`.
    let mut ts_ctx = if cfg.language == "typescript"
        || (multi && hay_familia(facts_by_file, "typescript"))
    {
        Some(TsCtx::nuevo(&cfg.root, cfg.config_dir.as_deref()))
    } else {
        None
    };
    if let Some(ts) = ts_ctx.as_mut() {
        for (rel, f) in facts_by_file.iter() {
            for t in &f.const_tables {
                // Devolución 2: una constante exportada solo como
                // `default` no lleva nombre en `exports` (el alias
                // `default` no entra ahí ni en `export_aliases`); su
                // marca es `default` en este conjunto, sembrada cuando
                // `default_exports` nombra a la tabla.
                let es_default = f.default_exports.iter().any(|d| d == &t.name);
                if !t.exports.is_empty() || es_default {
                    let set = ts
                        .const_exports_19fn
                        .entry(rel.clone())
                        .or_default();
                    set.extend(t.exports.iter().cloned());
                    if es_default {
                        set.insert("default".to_owned());
                    }
                }
            }
        }
    }
    // T-RUST-19AM: en Go la resolución lee el `go.mod` bajo `cfg.root`
    // (perezoso con memo, como `RsCtx`/`TsCtx`); en los demás, `None`.
    let mut go_ctx = if cfg.language == "go" || (multi && hay_familia(facts_by_file, "go")) {
        Some(GoCtx::load(&cfg.root))
    } else {
        None
    };
    let idx = ResolveIndex::build(&g);
    // T-RUST-19FG: módulos Python del proyecto por ruta punteada (todos
    // los sufijos de cada archivo), para decidir si el receptor de un
    // `valor.nombre` ligado por un import absoluto es un módulo propio
    // o un paquete externo con certeza.
    let modulos_py: BTreeMap<String, Vec<String>> = if cfg.language == "python"
        || (multi && hay_familia(facts_by_file, "python"))
    {
        // T-RUST-19FJ: sufijo punteado → archivos (antes solo el
        // conjunto): un import absoluto manda sobre un homónimo solo
        // cuando la ruta apunta a un único archivo; con dos `util` en
        // el proyecto, `from util import f` sigue ambiguo entre ellos.
        let mut mapa: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for rel in facts_by_file.keys() {
            // T-RUST-19FR: en multilenguaje solo los `.py` son módulos.
            if multi && mcview_extract::language_family_for_path(rel) != Some("python") {
                continue;
            }
            let mut comps: Vec<&str> = rel.split('/').collect();
            if let Some(last) = comps.last_mut() {
                *last = last.strip_suffix(".py").unwrap_or(last);
                if *last == "__init__" {
                    comps.pop();
                }
            }
            for n in 1..=comps.len() {
                mapa.entry(comps[comps.len() - n..].join("."))
                    .or_default()
                    .push(rel.clone());
            }
        }
        mapa
    } else {
        BTreeMap::new()
    };
    // T-RUST-19FJ: ligaduras `from … import …` de nivel de módulo por
    // archivo, para seguir la cadena de reexportes (típicamente un
    // `__init__.py`) hasta la declaración. Salen de los hechos de esta
    // construcción.
    let py_enlaces: BTreeMap<String, Vec<mcview_facts::PyImport>> = if cfg.language
        == "python"
        || (multi && hay_familia(facts_by_file, "python"))
    {
        facts_by_file
            .iter()
            .filter_map(|(rel, f)| {
                // T-RUST-19FR: en multilenguaje solo los `.py` enlazan.
                let es_py = !multi
                    || mcview_extract::language_family_for_path(rel) == Some("python");
                (es_py && !f.py_imports.is_empty())
                    .then(|| (rel.clone(), f.py_imports.clone()))
            })
            .collect()
    } else {
        BTreeMap::new()
    };
    // T-RUST-19BD: el índice de retornos declarados, ya con símbolos.
    let ret_index = build_return_index(&g, &idx, rs_ctx.as_ref(), &ret_rows);
    let mut edge_build = EdgeStore::default();
    // T-OPT-03: un solo `TsCtx` para toda la construcción (antes se clonaba
    // vacío por archivo): sus memos de resolución valen entre archivos.
    // Go igual: lo que recuerda depende solo del disco.
    let mut go = go_ctx.as_ref().map(|_| GoCtx::load(&cfg.root));
    let mut root_acc = RootAccum::default();
    // Receptores con tipo: la regla es una sola (`receptor`); cada lenguaje
    // aporta cómo se busca un nombre.
    let es_ts = |rel: &str| archivo_es_de(cfg, rel, "typescript");
    let mut tipado: BTreeMap<&str, receptor::Destinos> = BTreeMap::new();
    // T-RUST-19GY devolución 1: las bases directas resueltas de cada
    // lenguaje se publican en el grafo tal como salen de juntar lo
    // declarado (sin recalcular nada).
    if let Some(go) = go_ctx.as_ref() {
        let es_go = |rel: &str| archivo_es_de(cfg, rel, "go");
        let nombres = receptor::NombresGo::nuevo(&g, go.modulo.clone(), &es_go);
        let (destinos, bases) = receptor::de_todos(&g, facts_by_file, &nombres, &es_go);
        tipado.extend(destinos);
        for (tipo, sus_bases) in bases {
            g.bases_directas.entry(tipo).or_default().extend(sus_bases);
        }
    }
    if let Some(ts) = ts_ctx.as_mut() {
        let nombres = receptor::NombresTs::nuevo(&g, ts, facts_by_file, &es_ts);
        let declarado = receptor::Declarado::juntar(&g, facts_by_file, &nombres, &es_ts);
        let bases_ts = declarado.bases_directas().clone();
        for (rel, f) in facts_by_file.iter().filter(|(rel, _)| es_ts(rel)) {
            tipado.insert(rel, declarado.destinos(&g, &nombres, rel, f));
        }
        for (tipo, sus_bases) in bases_ts {
            g.bases_directas.entry(tipo).or_default().extend(sus_bases);
        }
    }
    if let Some(rs) = rs_ctx.as_ref() {
        let es_rs = |rel: &str| archivo_es_de(cfg, rel, "rust");
        let nombres = receptor::NombresRs::nuevo(&g, rs, facts_by_file, &es_rs);
        let (destinos, bases) = receptor::de_todos(&g, facts_by_file, &nombres, &es_rs);
        tipado.extend(destinos);
        for (tipo, sus_bases) in bases {
            g.bases_directas.entry(tipo).or_default().extend(sus_bases);
        }
    }
    let mut inits_py: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if !modulos_py.is_empty() {
        let es_py = |rel: &str| archivo_es_de(cfg, rel, "python");
        let nombres =
            receptor::NombresPy::nuevo(&g, facts_by_file, &py_enlaces, &modulos_py, &es_py);
        inits_py = receptor::inicios(&g, facts_by_file, &nombres, &es_py);
        let (destinos, bases) = receptor::de_todos(&g, facts_by_file, &nombres, &es_py);
        tipado.extend(destinos);
        for (tipo, sus_bases) in bases {
            g.bases_directas.entry(tipo).or_default().extend(sus_bases);
        }
    }
    for (rel, file_facts) in facts_by_file {
        // Vista interna de un solo archivo: se suelta al final de la vuelta,
        // así el pico no suma una copia completa de los hechos de todo el repo.
        let facts = Facts::from(file_facts);
        let mut out = BuildOut {
            es: &mut edge_build,
            roots: &mut root_acc,
            idx: &idx,
            site: None,
            site_call: false,
            es_rust: archivo_es_de(cfg, rel, "rust"),
            es_ts: archivo_es_de(cfg, rel, "typescript"),
            site_suppressed: false,
            site_es_import: false,
            site_import_stmt: false,
            site_import_own_read: 0,
            site_import_nested_reads: Vec::new(),
            site_en_macro: false,
        };
        let receptores = tipado.remove(rel.as_str()).unwrap_or_default();
        resolve(
            &g,
            &idx,
            &mut out,
            rel,
            &facts,
            cfg,
            &alias_by_file,
            rs_ctx.as_ref(),
            ts_ctx.as_mut(),
            go.as_mut(),
            &decl_index,
            &ret_index,
            &alias_tipos,
            &modulos_py,
            &py_enlaces,
            &receptores,
        );
    }
    drop(alias_by_file);
    root_acc.merge_into(&mut g);
    // T-RUST-19EY: what is reached through a module-level value, with the
    // index still alive (owners, locals, re-exports) and before building
    // the edges: it adds none.
    if ts_ctx.is_some() {
        valores_ts(&g, &idx, facts_by_file, &mut ts_ctx.as_mut()).enlazar(&mut g, &idx);
        // T-RUST-19GP (D): tipos `NS.Tipo` como uso firme indirecto.
        enlazar_tipos_ns_19gp(&mut g, &idx, facts_by_file, cfg, &mut ts_ctx.as_mut());
    }
    if !modulos_py.is_empty() {
        valores::valores_py(&g, &idx, facts_by_file, &py_enlaces, &modulos_py)
            .enlazar(&mut g, &idx);
    }
    let intern = idx.into_intern();
    // T-RUST-19GE (A): llamadas reales de nivel de módulo, solo para
    // enlazarlas al `__init__` de la clase llamada (abajo).
    let mut module_call_sites: BTreeMap<String, Vec<CallSite>> = BTreeMap::new();
    materialize_edges(
        edge_build,
        &intern,
        &mut g.edges,
        &mut g.strong_edges,
        &mut g.weights,
        &mut g.call_order,
        &mut g.module_refs,
        &mut g.strong_module_refs,
        &mut g.call_sites,
        &mut g.marked_sites,
        &mut g.import_sites,
        &mut module_call_sites,
    );
    // T-RUST-19AM (solo Go): los campos y métodos promovidos por
    // embedding viven mientras el tipo exterior viva (arista del
    // exterior al embebido y a sus métodos, como 18E). Después de la
    // resolución, antes de sembrar: solo agrega aristas.
    if go_ctx.is_some() {
        if let Some(go) = go_ctx.as_mut() {
            enlazar_embebidos_go(&mut g, go);
        }
    }
    // T-RUST-18E (solo Rust): los métodos de `impl <TraitExterno> for T`
    // viven mientras su tipo viva. Después de la resolución, antes de
    // sembrar: solo agrega aristas, nada ya vivo se mueve.
    // T-RUST-19M: superset con hechos del extractor (`impl_methods`): todo
    // método de trait externo es raíz implícita; el de trait propio vive
    // solo si el trait tiene uso vivo (arista trait → método).
    if ts_ctx.is_some() {
        enlazar_metodos_ts(&mut g, &es_ts);
    }
    enlazar_init_py(&mut g, &inits_py, &module_call_sites);
    // T-RUST-19GP (A): importadores de archivos sin definiciones.
    enlazar_file_refs_19gp(&mut g, facts_by_file, cfg, &mut ts_ctx.as_mut(), &modulos_py);
    if rs_ctx.is_some() {
        enlazar_impl_externa(&mut g);
        if !impl_por_archivo.is_empty() {
            enlazar_impl_trait_19m(&mut g, &impl_por_archivo, cfg);
        }
        enlazar_impl_usos_19go(&mut g, facts_by_file, cfg);
    }
    // T-RUST-19C (1): las aristas de producto a símbolos del área `test`
    // no cuentan en alcance ni peso: se podan al construir, en todos los
    // canales (edges, strong, call_order, module_refs y weights). La
    // dirección test→producto y test→test queda intacta. Solo fila
    // TypeScript: el corpus Python del oráculo (facts/graph.json) sigue
    // byte-idéntico y la paridad contra `oracle_dump.py` no se mueve; la
    // regla vive donde el ticket la pide (alcance openship/TS) sin
    // reescribir el oráculo Python.
    if ts_ctx.is_some() {
        recortar_test(&mut g, cfg, multi);
    }
    seed_from_surfaces(&mut g, cfg);
    g
}

/// T-RUST-19C (1): poda de alcance producto→test. Un origen de producto
/// (`Config::is_product`) nunca lleva a un símbolo del área `test`: la
/// arista no cuenta para el alcance (ni débil ni firme, ni a nivel de
/// archivo) ni para el peso. La dirección test→producto y test→test queda
/// intacta.
fn recortar_test(g: &mut Graph, cfg: &Config, multi: bool) {
    // El área y el producto son del archivo: se preguntan una vez por uno.
    let mut de_test: HashMap<&str, bool> = HashMap::new();
    let test: BTreeSet<String> = g
        .symbols
        .values()
        .filter(|s| *de_test.entry(&s.file).or_insert_with(|| cfg.area_of(&s.file) == "test"))
        .map(|s| s.id())
        .collect();
    if test.is_empty() {
        return;
    }
    // T-RUST-19FR: en multilenguaje la poda TS solo toca orígenes de
    // archivos TypeScript; el resto del grafo conserva sus aristas.
    let origen_ts = |archivo: &str| !multi || misma_familia(archivo, "typescript");
    let de_producto: HashMap<&str, bool> = de_test
        .keys()
        .map(|f| (*f, origen_ts(f) && cfg.is_product(f)))
        .collect();
    let producto = |o: &str| match g.symbols.get(o) {
        Some(s) => de_producto[s.file.as_str()],
        None => origen_ts(o) && cfg.is_product(o),
    };
    for (o, ds) in g.edges.iter_mut() {
        if producto(o) {
            ds.retain(|t| !test.contains(t));
        }
    }
    for (o, ds) in g.strong_edges.iter_mut() {
        if producto(o) {
            ds.retain(|t| !test.contains(t));
        }
    }
    for (o, llamadas) in g.call_order.iter_mut() {
        if producto(o) {
            llamadas.retain(|(_, t)| !test.contains(t));
        }
    }
    // T-RUST-19BE: los sitios siguen a las aristas podadas.
    for (o, sitios) in g.call_sites.iter_mut() {
        if producto(o) {
            for s in sitios.iter_mut() {
                s.targets.retain(|t| !test.contains(t));
                s.weak_targets.retain(|t| !test.contains(t));
            }
        }
    }
    // T-RUST-19GB enmienda 2: los sitios marcados siguen la misma poda.
    for (o, sitios) in g.marked_sites.iter_mut() {
        if producto(o) {
            for s in sitios.iter_mut() {
                s.targets.retain(|t| !test.contains(t));
                s.weak_targets.retain(|t| !test.contains(t));
            }
        }
    }
    // T-RUST-19GT: los sitios de import siguen la misma poda.
    for (o, filas) in g.import_sites.iter_mut() {
        if producto(o) {
            filas.retain(|f| !test.contains(&f.target));
        }
    }
    for (arch, ds) in g.module_refs.iter_mut() {
        if origen_ts(arch) && cfg.is_product(arch) {
            ds.retain(|t| !test.contains(t));
        }
    }
    for (arch, ds) in g.strong_module_refs.iter_mut() {
        if origen_ts(arch) && cfg.is_product(arch) {
            ds.retain(|t| !test.contains(t));
        }
    }
    // T-RUST-19EY: los usos indirectos siguen la misma poda (no son
    // aristas, pero la ficha no debe listar lo que el grafo podó).
    g.via_uses.retain(|target, filas| {
        if test.contains(target) {
            filas.retain(|f| !(origen_ts(&f.file) && cfg.is_product(&f.file)));
        }
        !filas.is_empty()
    });
    g.const_member_lines.retain(|arch, ds| {
        if origen_ts(arch) && cfg.is_product(arch) {
            ds.retain(|t, _| !test.contains(t));
        }
        !ds.is_empty()
    });
    g.weights
        .retain(|(o, t), _| !(test.contains(t) && producto(o)));
}

/// T-RUST-19GT (devolución): `origin` es la marca de la propia
/// sentencia de import dentro de una función (con o sin el sufijo
/// de lecturas que el extractor decidió por ámbito). La comparten
/// Python (`import`) y Rust (`use`, T-RUST-19GU).
fn es_stmt_import(origin: &str) -> bool {
    origin == mcview_facts::PY_IMPORT_STMT_ORIGIN
        || origin.starts_with("import+")
        || origin.starts_with("import~")
}

/// T-RUST-19GT (devolución): `(primera lectura propia, lecturas
/// anidadas)` que el extractor llevó en la marca de la sentencia de
/// import; `(0, [])` si la marca o el sufijo no traen ninguna.
fn lecturas_stmt_import(origin: &str) -> (u32, Vec<u32>) {
    if let Some(sufijo) = origin.strip_prefix("import+") {
        return (sufijo.parse().unwrap_or(0), Vec::new());
    }
    if let Some(sufijo) = origin.strip_prefix("import~") {
        let anidadas: Vec<u32> = sufijo
            .split(',')
            .filter_map(|p| p.parse().ok())
            .filter(|l| *l > 0)
            .collect();
        return (0, anidadas);
    }
    (0, Vec::new())
}

fn resolve(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    facts: &Facts,
    cfg: &Config,
    alias_by_file: &BTreeMap<String, BTreeMap<String, String>>,
    rs_ctx: Option<&RsCtx>,
    ts_ctx: Option<&mut TsCtx>,
    go_ctx: Option<&mut GoCtx>,
    decl_index: &DeclIndex,
    ret_index: &ReturnIndex,
    alias_tipos: &TypeAliasIndex,
    modulos_py: &BTreeMap<String, Vec<String>>,
    py_enlaces: &BTreeMap<String, Vec<mcview_facts::PyImport>>,
    receptores: &receptor::Destinos,
) {
    // T-RUST-19FR: en multilenguaje las reglas y los contextos son los
    // del lenguaje de este archivo; fuera de él, los del declarado. La
    // familia se decide una vez por archivo, no por sitio.
    let multi = es_multilenguaje(cfg);
    let fam_archivo = if multi {
        mcview_extract::language_family_for_path(rel)
    } else {
        None
    };
    let lang_es = |lang: &str| {
        if multi {
            fam_archivo == Some(lang)
        } else {
            cfg.language == lang
        }
    };
    let rs_ctx = if lang_es("rust") { rs_ctx } else { None };
    let mut ts_ctx = if lang_es("typescript") { ts_ctx } else { None };
    let mut go_ctx = if lang_es("go") { go_ctx } else { None };
    let is_root_module = cfg.is_root_dir(rel);
    // {name: id} sobre by_file ya ordenado: el último gana (el de mayor span).
    let mut index: BTreeMap<&str, SymId> = BTreeMap::new();
    if let Some(lst) = idx.file_syms(rel) {
        for &sid in lst {
            index.insert(idx.name(sid), sid);
        }
    }
    // T-RUST-19EQ (C): índice por (línea, nombre) para sembrar cada
    // `#[test]` en su sitio: el índice por nombre guarda solo el último
    // homónimo, así que con dos `#[test]` del mismo nombre en un `mod
    // tests` (p. ej. `#[cfg(windows)]` y `#[cfg(not(windows))]`) la
    // primera quedaba sin raíz y salía DEAD.
    let mut por_linea: BTreeMap<(i64, String), SymId> = BTreeMap::new();
    if let Some(lst) = idx.file_syms(rel) {
        for &sid in lst {
            if let Some(s) = g.symbols.get(idx.sym_key(sid)) {
                por_linea.insert((s.line, s.name.clone()), sid);
            }
        }
    }

    // T-RUST-19EG: en un proyecto Rust, un archivo declarado exacto en
    // `dirs` (`is_exact_root_file`) que define una `fn main` de nivel
    // superior siembra solo esa `main` como `root_module`; el resto de
    // símbolos del archivo vive si algo los alcanza. «Nivel superior»:
    // tope de archivo por contención, función libre (sin dueño de
    // `impl` ni trait) y módulo definidor sin segmentos extra sobre el
    // mínimo del archivo (fuera de un `mod` inline). `lib.rs` y
    // `build.rs` quedan fuera a propósito: declarados, no cambian.
    let base_archivo = rel.rsplit('/').next().unwrap_or(rel);
    let linea_main_tope: Option<i64> = if lang_es("rust")
        && cfg.is_exact_root_file(rel)
        && !matches!(base_archivo, "lib.rs" | "build.rs")
    {
        let min_segs = facts
            .symbols
            .iter()
            .map(|(_, _, _, _, m)| {
                if m.is_empty() {
                    0
                } else {
                    m.split("::").count()
                }
            })
            .min()
            .unwrap_or(0);
        idx.file_syms(rel).and_then(|lst| {
            lst.iter().copied().find_map(|sid| {
                let key = idx.sym_key(sid);
                let s = g.symbols.get(key)?;
                (idx.name(sid) == "main"
                    && s.kind == "function"
                    && idx.top_level(sid)
                    && !g.dueno.contains_key(key)
                    && !g.impl_traits.contains_key(key)
                    && idx.symmod(sid).map_or(0, |m| m.split("::").count()) == min_segs)
                .then_some(s.line)
            })
        })
    } else {
        None
    };
    // T-ONB-01 (espejo para Go): un archivo Go declarado exacto en `dirs`
    // (`is_exact_root_file`) que define un `func main()` de nivel superior
    // en `package main` siembra solo esa `main` como `root_module`; el
    // resto vive si algo lo alcanza. `sembrar_go` sigue sembrando
    // `go_main`/`go_init` como antes. Las carpetas declaradas no cambian.
    let paquete_go = facts
        .symbols
        .iter()
        .find_map(|(_, _, _, _, m)| (!m.is_empty()).then(|| m.clone()))
        .unwrap_or_default();
    let linea_main_go: Option<i64> = if lang_es("go")
        && cfg.is_exact_root_file(rel)
        && paquete_go == "main"
    {
        idx.file_syms(rel).and_then(|lst| {
            lst.iter().copied().find_map(|sid| {
                let key = idx.sym_key(sid);
                let s = g.symbols.get(key)?;
                (idx.name(sid) == "main"
                    && s.kind == "function"
                    && idx.top_level(sid)
                    && !g.dueno.contains_key(key))
                .then_some(s.line)
            })
        })
    } else {
        None
    };
    let linea_main_tope = linea_main_tope.or(linea_main_go);

    // Entradas efectivas: las del extractor más una vacía por símbolo sin
    // entrada. Espejo del padding de `extraction/rs.py` (el extractor Rust
    // solo emite entradas no vacías) y de `_extract` en Python (una por
    // def): sin esto, un archivo raíz cuyos símbolos no llevan atributos
    // —p. ej. `main.rs` declarado en `dirs`/`product_dirs`— no siembra
    // ninguna raíz y el producto queda invisible.
    let mut conocidas: BTreeSet<(i64, String)> = facts
        .decorators
        .iter()
        .map(|((line, name), _)| (*line, name.clone()))
        .collect();
    let mut efectivas: Vec<((i64, String), Vec<String>)> = facts.decorators.clone();
    for (name, _kind, line, _end, _module) in &facts.symbols {
        if conocidas.insert((*line, name.clone())) {
            efectivas.push(((*line, name.clone()), Vec::new()));
        }
    }
    for ((line, name), decs) in &efectivas {
        let mut reason: Option<String> = None;
        for d in decs {
            reason = cfg.root_reason(d);
            if reason.is_some() {
                break;
            }
        }
        // T-RUST-19EG: con `main` de nivel superior en un archivo exacto,
        // la siembra por archivo se angosta a esa única `main`; las demás
        // razones de abajo (decoradores, test, intrínsecos) no cambian.
        if reason.is_none()
            && is_root_module
            && linea_main_tope.is_none_or(|top| name == "main" && *line == top)
        {
            reason = Some("root_module".to_string());
        }
        // `extraction/rs.py:_resolve` (T-RUST-04Q): en proyectos Rust el
        // código bajo `#[test]`/`#[cfg(test)]` es puerta de entrada aunque
        // el archivo no esté en `dirs` — la misma razón `root_module`.
        if reason.is_none() && lang_es("rust") && decs.iter().any(|d| d == "test") {
            reason = Some("root_module".to_string());
        }
        // T-RUST-19EG: lo que el compilador o el enlazador usan sin que
        // nadie lo llame es raíz en cualquier archivo Rust — el
        // asignador global, el manejador de pánico y lo exportado al
        // enlace (`#[no_mangle]`/`#[export_name]`, también envueltos en
        // `#[unsafe(...)]`, que el extractor ya desenvolve). La razón es
        // el propio atributo, como la de un decorador raíz declarado.
        if reason.is_none() && lang_es("rust") {
            if let Some(d) = decs.iter().find(|d| {
                matches!(
                    d.as_str(),
                    "global_allocator" | "panic_handler" | "no_mangle" | "export_name"
                )
            }) {
                reason = Some(d.clone());
            }
        }
        // T-RUST-19S: el `main` de `build.rs` es raíz implícita — Cargo lo
        // ejecuta aunque ningún `dirs` lo declare — pero SOLO `main`: una
        // suelta sin uso en el mismo archivo sigue DEAD. Las rutas propias
        // (`[package] build = "otro.rs"`) llegan por `[surfaces]` desde
        // `--init`, que las declara calificadas (`otro.rs:main`).
        if reason.is_none()
            && lang_es("rust")
            && name == "main"
            && rel.rsplit('/').next() == Some("build.rs")
        {
            reason = Some("build_script".to_string());
        }
        // T-RUST-19EQ (C): un `#[test]` siembra el símbolo de su propia
        // línea, aunque otro símbolo del archivo se llame igual; el resto
        // sigue resolviendo por nombre como hasta ahora.
        let sid_semilla = if decs.iter().any(|d| d == "test") {
            por_linea
                .get(&(*line, name.clone()))
                .or_else(|| index.get(name.as_str()))
        } else {
            index.get(name.as_str())
        };
        if let (Some(reason), Some(&sid)) = (reason, sid_semilla) {
            let es_test =
                lang_es("rust") && decs.iter().any(|d| d == "test");
            let productize = (reason != "root_module" && reason != "test")
                || (cfg.is_product_dir(rel) && !es_test);
            out.add_root(reason, sid, productize);
        }
    }

    // T-RUST-19AM: raíces de vivacidad Go (main/init/tests/API
    // exportada/interfaces implícitas/generado), con su etiqueta.
    if let Some(go) = go_ctx.as_mut() {
        sembrar_go(g, idx, out, rel, facts, cfg, &index, go);
    }
    // T-RUST-19AR: puntos de carga de plugin. El anfitrión invoca por
    // nombre una función de NIVEL DE MÓDULO que el proyecto declara en
    // `[roots] plugin_entrypoints`: sin esa raíz, la clase que devuelve
    // y sus métodos salen DEAD aunque el anfitrión los use. Solo Python
    // y solo tope de archivo (un método homónimo dentro de una clase no
    // es punto de carga). Sin nombres fijos: la lista la declara el proyecto.
    if lang_es("python") && !cfg.plugin_entrypoints.is_empty() {
        let mut cargas: Vec<SymId> = Vec::new();
        if let Some(lst) = idx.file_syms(rel) {
            for &sid in lst {
                if g.symbols[idx.sym_key(sid)].kind == "function"
                    && cfg.plugin_entrypoints.contains(idx.name(sid))
                    && idx.top_level(sid)
                {
                    cargas.push(sid);
                }
            }
        }
        for sid in cargas {
            out.add_root("plugin_entrypoint".to_owned(), sid, true);
        }
    }

    let alias = alias_by_file.get(rel);
    // Nombres que el archivo trae a scope (T-RUST-07F): espejo de
    // `_parse_use_names` en `rs.py`. La fuente primaria es el archivo en
    // disco bajo `cfg.root` (el mismo que lee el puente Python), porque el
    // contrato no trae ni los `use` ni el flag de glob; sin archivo legible
    // (fixtures en memoria) se degrada a lo derivable de los hechos: alias
    // del archivo más, de cada sitio con ruta resuelta, su nombre y el
    // último segmento de la ruta (fail-open, sin glob).
    let (rs_uses, rs_glob, rs_origenes): (BTreeSet<String>, bool, BTreeMap<String, String>) =
        if rs_ctx.is_some() {
            match std::fs::read_to_string(cfg.root.join(rel)) {
                Ok(src) => {
                    let (uses, glob) = parse_use_names(&src);
                    (uses, glob, reexports::origenes(&src))
                }
                Err(_) => {
                    let mut uses: BTreeSet<String> = BTreeSet::new();
                    if let Some(a) = alias {
                        for (k, v) in a {
                            uses.insert(k.clone());
                            uses.insert(v.clone());
                        }
                    }
                    for (_line, name, _fuerza, _lexico, path, _origin, _es_llamada) in
                        &facts.ref_sites
                    {
                        if !path.is_empty() {
                            uses.insert(name.clone());
                            if let Some(last) = path.rsplit("::").next() {
                                if !last.is_empty() {
                                    uses.insert(last.to_string());
                                }
                            }
                        }
                    }
                    (uses, false, BTreeMap::new())
                }
            }
        } else {
            (BTreeSet::new(), false, BTreeMap::new())
        };
    // T-RUST-19AE retorno (M-722): las invocaciones `nombre!` de macros
    // que define otro archivo viajan en `macro_uses`, nunca en
    // `ref_sites` (el candado `macro_noise_is_never_a_site` del 04Q2 lo
    // exige: `format!`/`json_bloque!` sin definición en el crate no son
    // sitios). Aquí se resuelven con el mismo despacho que cualquier
    // sitio: mismo archivo, ruta calificada, `use`/glob, o evidencia
    // débil —que alcanza para vivir—. Un nombre sin `macro_rules!`
    // en el crate no enlaza a nada, como antes.
    let uno = 1.0f64;
    let cierto = true;
    let falso = false;
    // T-RUST-19EC: la invocación de macro viaja con el crate que el
    // `use` del archivo nombra para ese nombre (`serde_json::json`),
    // cuando la fuente lo dice; sin ese dato, el nombre pelado como
    // siempre. El filtro «solo macros» vive en `refer_rust`.
    let macro_sitios: Vec<(i64, String, String)> = facts
        .macro_uses
        .iter()
        .map(|(line, name)| {
            let path = match rs_origenes.get(name) {
                Some(seg) => format!("{seg}::{name}"),
                None => name.clone(),
            };
            (*line, name.clone(), path)
        })
        .collect();
    // T-RUST-19HD (vuelta 5): los predeclarados de Go solo son sitios si
    // el paquete del llamante (carpeta + nombre en los hechos) define ese
    // nombre de verdad; la extracción ya aplicó el tapado por locales.
    let predefs_paquete: BTreeSet<String> = if go_ctx.is_some() {
        let dir = dir_de(rel).to_owned();
        let paquete = facts
            .symbols
            .iter()
            .find_map(|(_, _, _, _, m)| (!m.is_empty()).then(|| m.clone()))
            .unwrap_or_default();
        let llamante_es_test = rel.ends_with("_test.go");
        facts
            .predeclared_refs
            .iter()
            .map(|s| s.1.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|n| {
                paquete_define_predeclarado_go(g, &dir, &paquete, llamante_es_test, n)
            })
            .collect()
    } else {
        BTreeSet::new()
    };
    // Vuelta 6: una sola conversión de tupla a sitio para `ref_sites`
    // y `predeclared_refs` (antes duplicada en ambas cadenas).
    fn como_sitio<'a>(
        s: &'a SitioTupla,
        falso: &'a bool,
    ) -> (&'a i64, &'a str, &'a f64, &'a bool, &'a str, &'a bool, &'a str, bool) {
        let (line, name, fuerza, lexico, path, origin, es_llamada) = s;
        (
            line,
            name.as_str(),
            fuerza,
            lexico,
            path.as_str(),
            falso,
            origin.as_str(),
            *es_llamada,
        )
    }
    let sitios = facts
        .ref_sites
        .iter()
        .map(|s| como_sitio(s, &falso))
        .chain(
            facts
                .predeclared_refs
                .iter()
                .filter(|s| predefs_paquete.contains(&s.1))
                .map(|s| como_sitio(s, &falso)),
        )
        .chain(macro_sitios.iter().map(|(line, name, path)| {
            (
                line,
                name.as_str(),
                &uno,
                &cierto,
                path.as_str(),
                &cierto,
                "",
                true, // una invocación de macro es una llamada (19BE rework)
            )
        }));
    // T-RUST-19FS (punto 2): un `.js` módulo (ES o CommonJS, `is_module`)
    // no une sus nombres libres pelados a otros archivos: un nombre simple
    // sin enlace ni marca solo puede ser un global o un símbolo propio.
    let js_modulo = mcview_extract::is_javascript_path(rel) && facts.is_module;
    // Líneas donde un `.js` nombra el objeto global: ahí `window.nombre`
    // sí lleva a la declaración suelta de otro script.
    let lineas_objeto_global: BTreeSet<_> = if mcview_extract::is_javascript_path(rel) {
        facts
            .ref_sites
            .iter()
            .filter(|s| matches!(s.1.as_str(), "window" | "globalThis" | "self" | "global"))
            .map(|s| s.0)
            .collect()
    } else {
        BTreeSet::new()
    };
    let mut turnos = receptor::Turnos::default();
    for (line, name, fuerza, lexico, path, es_macro_sitio, origin, es_llamada) in sitios {
        // T-RUST-19GB enmienda 2: en Python el sitio de la propia
        // sentencia de import llega pelado (sin la marca de enlace que
        // llevan los usos del nombre importado): no es un uso real y
        // no debe dejar fila marcada. T-RUST-19GT: dentro de una
        // función el extractor lo marca en `origin` (los enlaces de
        // módulo de `py_enlaces` no alcanzan ahí); la arista se emite
        // igual y su línea queda en `import_sites`. En Rust los sitios sin dueño no
        // se anotan (ver `emit_symbol_edges`); en TS el grafo ya salta
        // los nombres de declaración del import.
        // T-RUST-19GT (devolución, punto 0): la marca del extractor
        // es lo único que llena `import_sites`; la condición de los
        // enlaces de módulo conserva exactamente su efecto anterior
        // sobre las filas marcadas (`site_es_import`).
        // T-RUST-19GU: en Rust la misma marca (el `use` ya trae su
        // ruta resuelta, por eso no se exige `path` vacío) llena
        // `import_sites` igual, pero `site_es_import` queda solo en
        // Python: la fila marcada del `use` en Rust se conserva
        // como hoy (es el respaldo del motivo en la línea del
        // import cuando la lectura no enlaza).
        let es_stmt_import = (lang_es("python") && path.is_empty() || lang_es("rust"))
            && *lexico
            && !es_llamada
            && es_stmt_import(origin);
        out.site_import_stmt = es_stmt_import;
        let (propia_imp, anidadas_imp) = lecturas_stmt_import(origin);
        out.site_import_own_read = propia_imp;
        out.site_import_nested_reads = anidadas_imp;
        out.site_es_import = lang_es("python")
            && path.is_empty()
            && *lexico
            && !es_llamada
            && (es_stmt_import
                || py_enlaces.get(rel).is_some_and(|enlaces| {
                    enlaces
                        .iter()
                        .any(|i| i.local == name || i.imported == name)
                }));
        // Enmienda 2, punto 4: el interior de una macro de Rust viaja
        // en el canal débil léxico (`fuerza` < 1, `lexico`): sin fila
        // marcada y por tanto sin `why`.
        out.site_en_macro = lang_es("rust") && *lexico && *fuerza < 1.0;
        // `x.m()` con el tipo de `x` conocido, o `Tipo::m`: su método.
        if lang_es("rust") {
            if let Some(ds) = receptor::en_linea(receptores, *line, name) {
                // Dentro de una macro todo llega como nombre suelto y débil.
                let en_macro = *lexico && *fuerza < 1.0;
                let peso = if en_macro { 1.0 } else { *fuerza };
                let llamada = es_llamada || en_macro;
                for d in turnos.toca(facts, *line, name, &ds) {
                    emitir_receptor(idx, out, rel, *line, name, peso, llamada, d);
                }
                // El tipo no lo tiene: solo puede ponerlo un trait que lo
                // implemente para tipos ajenos. Una ruta escrita dice más.
                let de_trait = |(_, ts): (_, &[SymId])| {
                    ts.iter().any(|&t| idx.impl_traits(t).is_some())
                };
                let ajeno = es_llamada
                    && !*lexico
                    && !idx.by_name_targets(name, Some("rust")).is_some_and(de_trait);
                if ds.is_empty() && ajeno {
                    // La llamada existe; no lleva a nada del proyecto.
                    let snap = out.snap_site(idx.owner(rel, *line), *line, name, false, true);
                    out.finish_site(snap, "unresolved", None);
                }
                if !ds.is_empty() || ajeno {
                    continue;
                }
            }
        }
        // T-RUST-19EB: un método sobre una variable de patrón cuyo campo
        // se declara en otro archivo sintetiza la ruta del tipo del
        // campo (`Attribution::name`), igual que un receptor tipado de
        // 19CO; sin declaración única el sitio queda como estaba.
        // T-RUST-19BE: la ruta sintética viaja con su resolución y el
        // tipo del receptor, para que el sitio quede registrado con
        // ambas sin reconstruirlas después.
        let mut path_sintetico: Option<(String, String, String)> = None;
        if lang_es("rust") && path.is_empty() {
            if let Some(ctx) = rs_ctx {
                if let Some(tipo) = tipo_de_campo_patron(facts, decl_index, ctx, rel, *line, name) {
                    path_sintetico =
                        Some((format!("{tipo}::{name}"), "field".to_owned(), tipo));
                } else if let Some((tipo, res)) = tipo_de_receptor_diferido(
                    facts, decl_index, ret_index, idx, g, ctx, rel, *line, name,
                ) {
                    path_sintetico =
                        Some((format!("{tipo}::{name}"), res.to_owned(), tipo));
                }
            }
        }
        let sintetica: Option<(String, String)> = path_sintetico
            .as_ref()
            .map(|(_, res, tipo)| (res.clone(), tipo.clone()));
        let path: &str = path_sintetico
            .as_ref()
            .map(|(p, _, _)| p.as_str())
            .unwrap_or(path);
        // T-RUST-18M/18V: fuera de Rust solo la fila TypeScript llena `path`:
        // con nombre vacío es el literal de un `import()` dinámico (18M); con
        // nombre es un literal de texto en un archivo que indexa
        // dinámicamente ese módulo (18V). Ambos resuelven por módulo, nunca
        // por el pase global por nombre.
        // T-RUST-19B: el sitio de un import estático no relativo (`@/…`,
        // `react`) también trae `path` — el especificador crudo — y su
        // archivo resuelto por tsconfig va ANTES que esas caídas. Sin
        // tsconfig aplicable cae al pase por nombre, como hoy.
        // T-RUST-19C: el sitio de un importado con `path` vacío (estático
        // relativo, o cualquier import sin anotación) resuelve por enlace
        // (`imports`: local → importado, spec) antes que el pase global;
        // el nombre no importado de un módulo solo va al mismo archivo o
        // a ambientales (regla 0), y el pase global filtra locales y
        // letras sueltas (regla 2). Todo vive en `filtrar_ts`; fuera de
        // TypeScript el `None` deja el pase intacto.
        let solo_ts = lang_es("typescript");
        let filtro = |importado: bool, lexico: bool, externo: bool| TsFiltro {
            // Un script JavaScript tampoco ve lo que exporta un módulo sin
            // importarlo: solo ambientales y topes de otros scripts.
            es_modulo: facts.is_module || mcview_extract::is_javascript_path(rel),
            importado,
            lexico,
            externo,
            miembro_js: false,
        };
        // T-RUST-19FG (punto 3): la clave de un objeto literal no es
        // uso de nada: su sitio marcado se omite entero, sin arista
        // ni fila de sitio. T-RUST-19FK (punto 4): lo mismo para el
        // nombre de una declaración (miembro de enum, propiedad de
        // clase/interfaz/tipo, ligadura de parámetro, `catch` o
        // desestructuración), que nombra lo que se está creando.
        if solo_ts && (origin == "object-key" || origin == "decl-name") {
            continue;
        }
        // `x.m` con el tipo de `x` conocido: su método, o ninguno.
        let mut miembro_ajeno = false;
        if solo_ts && !*lexico {
            if let Some(ds) = receptor::en_linea(receptores, *line, name) {
                for d in &ds {
                    emitir_receptor(idx, out, rel, *line, name, *fuerza, es_llamada, d);
                }
                if !ds.is_empty() {
                    continue;
                }
                miembro_ajeno = true;
            }
        }
        // Tipo `NS.Tipo`: nunca arista; lo enlaza su pasada.
        if solo_ts && path.starts_with(mcview_facts::NS_TYPE_PATH_PREFIX) {
            continue;
        }
        // T-RUST-19FA: un sitio marcado (`TS_SPEC_PATH_PREFIX` + spec)
        // no resuelve por módulo: entra por la rama de `path` vacío de
        // abajo, con `spec_marcado` para el filtro de externo.
        // T-RUST-19FG: la marca de receptor conocido (`KNOWN_RECEIVER_
        // PATH_PREFIX`) y, en Python, la de módulo ligado
        // (`PY_MODULE_PATH_PREFIX` + ruta) también entran por esa rama,
        // con la ruta vacía. La de receptor desconocido
        // (`UNKNOWN_RECEIVER_PATH_PREFIX`) marca el acceso sobre un
        // valor cualquiera (`valor.f`): solo con esa marca explícita
        // se deja ambiguo el destino libre; sin marca, como hoy.
        let (
            path,
            spec_marcado,
            receptor_conocido,
            receptor_desconocido,
            mod_py_marcado,
            py_importado,
            mod_py_relativo,
            py_receptor_externo,
        ): (
            &str,
            Option<&str>,
            bool,
            bool,
            Option<&str>,
            Option<&str>,
            Option<&str>,
            Option<&str>,
        ) =
            if solo_ts {
                match path.strip_prefix(mcview_facts::TS_SPEC_PATH_PREFIX) {
                    Some(spec) => ("", Some(spec), true, false, None, None, None, None),
                    None => match path.strip_prefix(mcview_facts::KNOWN_RECEIVER_PATH_PREFIX) {
                        Some(_) => ("", None, true, false, None, None, None, None),
                        None => match path
                            .strip_prefix(mcview_facts::UNKNOWN_RECEIVER_PATH_PREFIX)
                        {
                            Some(_) => ("", None, false, true, None, None, None, None),
                            None => (path, None, false, false, None, None, None, None),
                        },
                    },
                }
            } else if lang_es("python") {
                // T-RUST-19FJ: la ruta relativa completa de un receptor
                // ligado por import relativo viaja en `mod_py_relativo`
                // (antes su contenido se descartaba) y el enlace de un
                // nombre importado en `py_importado`.
                match path.strip_prefix(mcview_facts::PY_IMPORT_PATH_PREFIX) {
                    Some(c) => ("", None, true, false, None, Some(c), None, None),
                    None => match path.strip_prefix(mcview_facts::PY_MODULE_PATH_PREFIX) {
                        Some(m) => ("", None, true, false, Some(m), None, None, None),
                        None => match path
                            .strip_prefix(mcview_facts::KNOWN_RECEIVER_PATH_PREFIX)
                        {
                            Some(r) => ("", None, true, false, None, None, Some(r), None),
                            None => match path
                                .strip_prefix(mcview_facts::UNKNOWN_RECEIVER_PATH_PREFIX)
                            {
                                // T-RUST-19GE (B2): el sufijo `ext:<ruta>`
                                // dice que `x` viene de fuera con certeza;
                                // sin él (parámetro sin tipo) no hay ruta.
                                Some(sufijo) => (
                                    "",
                                    None,
                                    false,
                                    true,
                                    None,
                                    None,
                                    None,
                                    sufijo.strip_prefix("ext:"),
                                ),
                                None => (path, None, false, false, None, None, None, None),
                            },
                        },
                    },
                }
            } else {
                (path, None, false, false, None, None, None, None)
            };
        // T-RUST-19GE (B2): la ruta del extractor manda hasta el último
        // segmento; es externa cuando ningún prefijo nombra un archivo
        // del proyecto. Se prueban los prefijos con la raíz entera y
        // quitando el primer segmento: la raíz del proyecto puede ser
        // ella misma un paquete (`raiz_propia.modulo.f`), y esa ruta
        // no es externa aunque el primer segmento no sea un archivo.
        let receptor_externo = py_receptor_externo.is_some_and(|spec| {
            if spec.is_empty() {
                return false;
            }
            let existe = |a: &str| g.by_file.contains_key(a);
            let segs: Vec<&str> = spec.split('.').collect();
            let desde_max = usize::min(1, segs.len().saturating_sub(1));
            let propio = (0..=desde_max).any(|desde| {
                (1..=segs.len() - desde).any(|n| {
                    let prefijo = segs[desde..desde + n].join(".");
                    !archivos_modulo_py(&prefijo, rel, modulos_py, &existe).is_empty()
                })
            });
            !propio
        });
        if solo_ts && !path.is_empty() {
            if !(path.starts_with("./") || path.starts_with("../")) {
                // T-RUST-19FA: si el especificador no resolvió a un
                // archivo (el alias de tsconfig/`imports` gana cuando
                // resuelve) y es con certeza un paquete externo, el
                // pase por nombre no debe atribuirlo a homónimos.
                let mut externo = es_modulo_node(path);
                if let Some(ts) = ts_ctx.as_deref_mut() {
                    if refer_ts_estatico(
                        g, idx, out, rel, name, *line, *fuerza, *lexico, path, alias, ts,
                        es_llamada,
                    ) {
                        continue;
                    }
                    externo = ts.es_externo_cierto(rel, path);
                }
                refer(
                    g,
                    idx,
                    out,
                    rel,
                    *line,
                    name,
                    *fuerza,
                    *lexico,
                    path,
                    alias,
                    rs_ctx,
                    &rs_uses,
                    rs_glob,
                    Some(&filtro(true, *lexico, externo)),
                    true,
                    false,
                    *es_macro_sitio,
                    origin,
                    sintetica.clone(),
                    es_llamada,
                    alias_tipos,
                );
                continue;
            }
            refer_ts_dinamico(
                g,
                idx,
                out,
                rel,
                name,
                *line,
                *fuerza,
                path,
                &mut ts_ctx.as_deref_mut(),
                es_llamada,
            );
            continue;
        }
        if solo_ts {
            // T-RUST-19FK: el enlace de import (`imports`: nombre local
            // → importado) solo gobierna lecturas simples (`lexico`).
            // Un nombre tras un punto (`stores.auth`, `ns["f"]`) no es
            // el importado homónimo del archivo: su receptor manda, y
            // entra por la rama de receptor marcado de abajo.
            let enlace_import = if *lexico {
                facts.imports.get(name)
            } else {
                None
            };
            if let Some((importado, spec)) = enlace_import {
                if refer_ts_importado(
                    g,
                    idx,
                    out,
                    rel,
                    *line,
                    name,
                    *fuerza,
                    *lexico,
                    importado,
                    spec,
                    ts_ctx.as_deref_mut(),
                    es_llamada,
                ) {
                    continue;
                }
                // T-RUST-19FA: el enlace no resolvió a un archivo; si el
                // especificador (el del enlace o el marcado del sitio)
                // es con certeza externo, fuera homónimos de otros
                // archivos.
                let mut externo = match spec_marcado {
                    Some(m) => es_modulo_node(m),
                    None => es_modulo_node(spec),
                };
                if let Some(ts) = ts_ctx.as_deref_mut() {
                    externo = ts.es_externo_cierto(rel, spec)
                        || spec_marcado.is_some_and(|m| ts.es_externo_cierto(rel, m));
                }
                refer(
                    g,
                    idx,
                    out,
                    rel,
                    *line,
                    name,
                    *fuerza,
                    *lexico,
                    path,
                    alias,
                    rs_ctx,
                    &rs_uses,
                    rs_glob,
                    Some(&filtro(true, *lexico, externo)),
                    true,
                    false,
                    *es_macro_sitio,
                    origin,
                    sintetica.clone(),
                    es_llamada,
                    alias_tipos,
                );
                continue;
            }
            // T-RUST-19FA: sitio marcado sin enlace (namespace, require,
            // reexportación): externo cierto solo con su especificador.
            // T-RUST-19FG (punto 4): si el especificador resuelve a un
            // archivo propio que no define el nombre y este solo puede
            // venir de un `export *` (o reexportación) a un paquete
            // externo con certeza, también es externo; si algún archivo
            // propio de la cadena lo define, gana el propio.
            //
            // `X.m` where `X` is `export * as X from "./x"`: `m` belongs to
            // that module and to nothing else, so a homonym elsewhere in the
            // project never gets the link.
            let espacio = match (
                spec_marcado,
                origin.strip_prefix(mcview_facts::MEMBER_OF_ORIGIN_PREFIX),
            ) {
                (Some(m), Some(x)) => {
                    resolver_spec_ts(rel, m, g, &mut ts_ctx.as_deref_mut(), Some(x)).and_then(
                        |a| espacio_por_cadena(g, &mut ts_ctx.as_deref_mut(), &a, x, false),
                    )
                }
                _ => None,
            };
            if let Some(archivo) = &espacio {
                let destinos = sym_ids(
                    idx,
                    destinos_por_cadena(g, idx, &mut ts_ctx.as_deref_mut(), archivo, name),
                );
                if !destinos.is_empty() {
                    emitir_ts_resuelto(
                        out,
                        rel,
                        *line,
                        *fuerza,
                        name,
                        &destinos,
                        es_llamada,
                        spec_marcado.and_then(|m| prueba_import(m, "", "")),
                    );
                    continue;
                }
            }
            let mut externo = match spec_marcado {
                Some(m) => {
                    if let Some(ts) = ts_ctx.as_deref_mut() {
                        ts.es_externo_cierto(rel, m)
                    } else {
                        es_modulo_node(m)
                    }
                }
                None => false,
            };
            externo |= espacio.is_some();
            let origin = match spec_marcado {
                Some(_) => "",
                None => origin,
            };
            if !externo {
                if let Some(m) = spec_marcado {
                    if let Some(archivo) =
                        resolver_spec_ts(rel, m, g, &mut ts_ctx.as_deref_mut(), Some(name))
                    {
                        externo = barrel_solo_externo(g, &mut ts_ctx, &archivo, name);
                    }
                }
            }
            // T-RUST-19FS (punto 2): nombre libre pelado en un `.js` módulo
            // (lectura simple, sin marca de especificador): no se une a
            // ningún símbolo de otro archivo; el filtro conserva solo los
            // propios, como un paquete externo cierto (19FA).
            if js_modulo && *lexico && spec_marcado.is_none() {
                externo = true;
            }
            // T-RUST-19FJ: un acceso por namespace a un paquete propio
            // (`import * as ns from "@m/dom"`; `ns.f()`) resuelve contra
            // el archivo del paquete y su cadena de reexportes, como un
            // import nombrado; sin destino en la cadena sigue como hoy.
            // T-RUST-19FK retorno (caso 2): lo mismo para todo
            // especificador marcado que resuelve a un archivo propio
            // (`import * as b from "./barril"; b.efe()` con reexporte
            // `f as efe`): el destino sale de la cadena del archivo del
            // especificador, nunca del pase global por nombre, así un
            // homónimo en un tercer archivo no se lleva la arista.
            if !externo {
                if let Some(m) = spec_marcado {
                    let es_propio = ts_ctx
                        .as_deref_mut()
                        .is_some_and(|ts| ts.es_paquete_propio(m));
                    let archivo_resuelto =
                        resolver_spec_ts(rel, m, g, &mut ts_ctx.as_deref_mut(), Some(name));
                    if es_propio || archivo_resuelto.is_some() {
                        if let Some(archivo) = archivo_resuelto {
                            let destinos = sym_ids(
                                idx,
                                destinos_por_cadena(
                                    g,
                                    idx,
                                    &mut ts_ctx.as_deref_mut(),
                                    &archivo,
                                    name,
                                ),
                            );
                            if !destinos.is_empty() {
                                emitir_ts_resuelto(
                                    out,
                                    rel,
                                    *line,
                                    *fuerza,
                                    name,
                                    &destinos,
                                    es_llamada,
                                    prueba_import(m, "", ""),
                                );
                                continue;
                            }
                        }
                    }
                }
            }
            // T-RUST-19FK (punto 3): un receptor marcado cuyo
            // especificador resuelve a un archivo propio que no
            // define el nombre (ni su cadena de reexportes) no lleva
            // a él: es un valor importado (objeto, enum, instancia),
            // no el módulo. El sitio queda ambiguo para los destinos
            // de nivel superior.
            // T-RUST-19FQ: lo mismo cuando el especificador no
            // resuelve a ningún archivo del proyecto (un módulo
            // generado no versionado, un paquete no encontrado): el
            // receptor es un valor importado de origen desconocido,
            // no un módulo conocido, y no da firmeza por sí solo. La
            // excepción es el paquete propio sin entrada encontrada
            // (19FJ): nombra al proyecto y conserva su lectura.
            let mut debil_si_libre = !receptor_conocido || miembro_ajeno;
            if !externo && !debil_si_libre {
                if let Some(m) = spec_marcado {
                    match resolver_spec_ts(rel, m, g, &mut ts_ctx.as_deref_mut(), Some(name)) {
                        Some(archivo) => {
                            if !nombre_definido_en_cadena(g, &mut ts_ctx, &archivo, name) {
                                debil_si_libre = true;
                            }
                        }
                        None => {
                            let es_propio = ts_ctx
                                .as_deref_mut()
                                .is_some_and(|ts| ts.es_paquete_propio(m));
                            if !es_propio {
                                debil_si_libre = true;
                            }
                        }
                    }
                }
            }
            refer(
                g,
                idx,
                out,
                rel,
                *line,
                name,
                *fuerza,
                *lexico,
                path,
                alias,
                rs_ctx,
                &rs_uses,
                rs_glob,
                Some(&TsFiltro {
                    miembro_js: !*lexico
                        && !receptor_conocido
                        && mcview_extract::is_javascript_path(rel)
                        && !lineas_objeto_global.contains(line),
                    ..filtro(false, *lexico, externo)
                }),
                debil_si_libre,
                false,
                *es_macro_sitio,
                origin,
                sintetica.clone(),
                es_llamada,
                alias_tipos,
            );
            continue;
        }
        // T-RUST-19DB: un sitio Python `globals()["nombre"]` /
        // `globals().get("nombre")` marca `PY_GLOBALS_REF_PATH` en `path`:
        // resuelve solo contra el símbolo de nivel de módulo de ese nombre
        // en el mismo archivo. El pase global por nombre repartiría la
        // arista a homónimos de otros archivos, que `globals()` jamás toca.
        if lang_es("python") && path == mcview_facts::PY_GLOBALS_REF_PATH {
            refer_globals_mismo_archivo(idx, out, rel, *line, name, *fuerza, es_llamada);
            continue;
        }
        // T-RUST-19FJ (Python): un nombre ligado por `from <módulo
        // propio> import f [as g]` va firme a la `f` de ese módulo, y a
        // ninguna otra; el pase por nombre solo se usa si el import no
        // resuelve. La definición local que tapa al import sigue
        // ganando (recorte por locales, como en el pase global).
        let mut importado_de_fuera = false;
        if lang_es("python") {
            if let Some(contenido) = py_importado {
                if *lexico {
                    if let Some(src) = idx.owner(rel, *line) {
                        if idx.locales(src).is_some_and(|bound| bound.contains(name)) {
                            continue;
                        }
                    }
                }
                let ligaduras_sitio: Vec<(String, String)> = contenido
                    .split(';')
                    .filter_map(|e| {
                        e.split_once('|')
                            .map(|(spec, imp)| (spec.to_owned(), imp.to_owned()))
                    })
                    .collect();
                let solo_estralla =
                    !ligaduras_sitio.is_empty() && ligaduras_sitio.iter().all(|(_, i)| i == "*");
                let (destinos, resuelto, aportan) = resolver_ligaduras_py(
                    g, py_enlaces, modulos_py, rel, name, &ligaduras_sitio,
                );
                if !destinos.is_empty() {
                    let destinos = sym_ids(idx, destinos);
                    // T-RUST-19GB enmienda 1: con un solo enlace que
                    // aportó, la prueba es ese import tal como está
                    // escrito; con varios, no se adivina cuál.
                    let mut unicos: Vec<&(String, String)> = aportan.iter().collect();
                    unicos.sort();
                    unicos.dedup();
                    let prueba = match unicos.as_slice() {
                        [(spec, importado)] => prueba_import(spec, importado, name),
                        _ => None,
                    };
                    emitir_ts_resuelto(
                        out,
                        rel,
                        *line,
                        *fuerza,
                        name,
                        &destinos,
                        es_llamada,
                        prueba,
                    );
                    continue;
                }
                // El módulo resuelve pero no declara ni reexporta el
                // nombre: no se inventa ninguna arista. Un import
                // estrella sin el nombre sí cae al pase por nombre (el
                // nombre puede venir de otra vía, como hasta hoy).
                if resuelto && !solo_estralla {
                    continue;
                }
                // Ningún prefijo del módulo es del proyecto: es un paquete
                // de fuera, y un homónimo propio no pasa de duda.
                importado_de_fuera = !ligaduras_sitio.is_empty()
                    && ligaduras_sitio.iter().all(|(spec, imp)| {
                        let raiz = spec.split('.').next().unwrap_or_default();
                        imp != "*" && !raiz.is_empty() && !modulos_py.contains_key(raiz)
                    });
            }
        }
        // `x.m` con el tipo de `x` conocido: su método. Si es un campo o el
        // tipo es de fuera, ningún método homónimo es ese; una función
        // homónima queda como duda.
        let mut sin_metodo = false;
        if lang_es("python") && !*lexico {
            if let Some(ds) = receptor::en_linea(receptores, *line, name) {
                for d in turnos.toca(facts, *line, name, &ds) {
                    emitir_receptor(idx, out, rel, *line, name, 1.0, es_llamada, d);
                }
                let libres = |(_, ts): (_, &[SymId])| {
                    ts.iter().all(|&t| idx.es_objetivo_tras_punto(t))
                };
                sin_metodo = ds.is_empty()
                    && idx.by_name_targets(name, Some("python")).is_some_and(libres);
                if !sin_metodo {
                    if ds.is_empty() {
                        let dueno = idx.owner(rel, *line);
                        let snap = out.snap_site(dueno, *line, name, false, es_llamada);
                        out.finish_site(snap, "unresolved", None);
                    }
                    continue;
                }
            }
        }
        // T-RUST-19FG (punto 1, Python): un miembro de un módulo ligado
        // por un import absoluto cuyo ningún prefijo es un módulo del
        // proyecto viene con certeza de un paquete externo: no es uso
        // de ningún símbolo propio, ni firme ni ambiguo. Si algún
        // prefijo sí es módulo propio, el receptor es conocido y el
        // 19FJ lo resuelve contra ese módulo (abajo); el acceso
        // compuesto sigue por el pase de abajo como acceso calificado.
        if lang_es("python") {
            if let Some(modulo) = mod_py_marcado {
                let mut prefijo = String::new();
                let mut propio = false;
                for (i, seg) in modulo.split('.').enumerate() {
                    if i > 0 {
                        prefijo.push('.');
                    }
                    prefijo.push_str(seg);
                    if modulos_py.contains_key(&prefijo) {
                        propio = true;
                        break;
                    }
                }
                if !propio {
                    continue;
                }
                if resolver_atributo_py(
                    g,
                    idx,
                    out,
                    py_enlaces,
                    modulos_py,
                    rel,
                    name,
                    *line,
                    *fuerza,
                    es_llamada,
                    modulo,
                ) {
                    continue;
                }
            }
            if let Some(ruta) = mod_py_relativo {
                if resolver_atributo_py_rel(
                    g, idx, out, py_enlaces, modulos_py, rel, name, *line, *fuerza, es_llamada,
                    ruta,
                ) {
                    continue;
                }
            }
        }
        // T-RUST-19AM: la fila Go no usa el pase global genérico;
        // resuelve por paquete (directorio) e imports del `go.mod`.
        if let Some(go) = go_ctx.as_mut() {
            // El tipo se conoce y no tiene ese método: el homónimo de
            // otro tipo queda como duda, nunca firme.
            let mut ajeno = false;
            let receptor = path.strip_suffix(name).and_then(|p| p.strip_suffix('.'));
            if let Some(op) = receptor {
                if let Some(d) = receptor::elegir(receptores, *line, name, op) {
                    if !d.metodos.is_empty() {
                        emitir_receptor(idx, out, rel, *line, name, *fuerza, es_llamada, d);
                        continue;
                    }
                    ajeno = true;
                }
            }
            refer_go(
                g, idx, out, rel, facts, go, *line, name, *fuerza, *lexico, path, es_llamada,
                ajeno,
            );
        } else {
            refer(
                g,
                idx,
                out,
                rel,
                *line,
                name,
                *fuerza,
                *lexico,
                path,
                alias,
                rs_ctx,
                &rs_uses,
                rs_glob,
                None,
                // T-RUST-19FK: un acceso por atributo marcado que
                // llega aquí no resolvió directo contra un módulo
                // propio (la ruta lleva atributos intermedios, no
                // resolvió, o el receptor es de origen desconocido):
                // el receptor no lleva por sí solo a un destino de
                // nivel superior de otro archivo. Los métodos
                // conservan la firmeza por el predicado de
                // `refer_sin_rust`, salvo T-RUST-19GE (B2): con el
                // receptor externo confirmado (`receptor_externo`, la
                // bandera siguiente) el método único no va firme.
                // Sin marca (hechos anteriores a 19FG/19FK) el sitio
                // se lee como hasta hoy.
                receptor_desconocido
                    || importado_de_fuera
                    || sin_metodo
                    || mod_py_marcado.is_some()
                    || mod_py_relativo.is_some(),
                receptor_externo,
                *es_macro_sitio,
                origin,
                sintetica.clone(),
                es_llamada,
                alias_tipos,
            );
        }
    }
    // Python: el extractor no deja sitio para un nombre igual a uno nativo
    // (`open`, `filter`). En `self.open()` con el tipo conocido, es su método.
    out.site_es_import = false;
    out.site_import_stmt = false;
    out.site_import_own_read = 0;
    out.site_import_nested_reads.clear();
    out.site_en_macro = false;
    if lang_es("python") && !receptores.is_empty() {
        let vistos: std::collections::HashSet<(i64, &str)> =
            facts.ref_sites.iter().map(|s| (s.0, s.1.as_str())).collect();
        let mut callados: Vec<(i64, &str)> = receptores
            .keys()
            .map(|(line, name)| (*line, name.as_str()))
            .filter(|k| !vistos.contains(k))
            .collect();
        callados.sort_unstable();
        for (line, name) in callados {
            for d in receptor::en_linea(receptores, line, name).unwrap_or_default() {
                emitir_receptor(idx, out, rel, line, name, 1.0, true, d);
            }
        }
    }
    // T-RUST-19C retorno 2: el archivo de convención (`loading`, `page`,
    // `layout`, `route`, `error`, ...) que reexporta con alias a `default`
    // (`export { Sk as default } from '...'`) usa a `Sk` desde la raíz: la
    // convención carga ese default por lugar sin que nadie importe el
    // archivo. Resuelve `@/...` con tsconfig (19B) y sigue la cadena del
    // retorno 1 hasta la declaración. El destino entra a `module_refs`
    // (línea 0: el archivo de convención no tiene dueño propio) y a raíces
    // de producto con razón `convention` (la convención es raíz y es
    // producto). Sin destinos no hay nada (fail-closed, como el import
    // conocido).
    if lang_es("typescript") && es_archivo_convenio(rel) {
        for (exp, orig, spec) in &facts.reexports {
            if exp != "default" {
                continue;
            }
            let archivo =
                resolver_spec_ts(rel, spec, g, &mut ts_ctx.as_deref_mut(), Some(orig.as_str()));
            let Some(archivo) = archivo else {
                continue;
            };
            let destinos = sym_ids(
                idx,
                destinos_por_cadena(g, idx, &mut ts_ctx.as_deref_mut(), &archivo, orig),
            );
            if destinos.is_empty() {
                continue;
            }
            for &d in &destinos {
                out.add_root("convention".to_owned(), d, true);
            }
            emitir_ts_resuelto(out, rel, 0, 1.0, orig, &destinos, false, None);
        }
    }
    // T-RUST-19N: la API pública de una librería (`export { X } from
    // './y.js'` en el `index.ts` que declara su `package.json`) la consume
    // quien importa la librería por nombre: invisible para el grafo, como
    // la convención de arriba (19C retorno 2, mismo `module_refs` de nivel
    // archivo y línea 0). Sin esta arista, declarar `src/index.ts` como
    // raíz de producto no alcanza a nada de lo que reexporta (en
    // sandbox-runtime quedaban 15 DEAD en vez de 1). Solo archivos de
    // producto (`product_dirs` del toml): el reexport de un barrel que no
    // es producto no revive a nadie. Fuera quedan `export *` (ambiente
    // entero, no un uso nombrado) y `export * as ns` (el espacio, no sus
    // miembros): el alcance mínimo que cierra el ticket.
    if lang_es("typescript") && cfg.is_product_dir(rel) {
        for (_exp, orig, spec) in &facts.reexports {
            if orig == "*" {
                continue;
            }
            let Some(archivo) =
                resolver_spec_ts(rel, spec, g, &mut ts_ctx.as_deref_mut(), Some(orig.as_str()))
            else {
                continue;
            };
            let destinos = sym_ids(
                idx,
                destinos_por_cadena(g, idx, &mut ts_ctx.as_deref_mut(), &archivo, orig),
            );
            if destinos.is_empty() {
                continue;
            }
            emitir_ts_resuelto(out, rel, 0, 1.0, orig, &destinos, false, None);
        }
    }
}

/// Métodos de traits externos sin sitio de llamada en el repo (T-RUST-18E):
/// a `fmt` lo llama el formateo, a `deref`/`deref_mut` el compilador, a
/// `partial_cmp` los operadores y a `log` el despacho del logger. El 16C solo
/// cubre traits con sitio dentro del repo; estos salían DEAD aunque su tipo
/// viva. Lista mínima a propósito: cada nombre nuevo puede revivir un muerto
/// real (`eq` es uno de los 36 `sin_mencion` del 04Q3 y no entra).
const METODOS_TRAIT_EXTERNO: &[&str] = &["deref", "deref_mut", "fmt", "log", "partial_cmp"];

fn es_metodo_trait_externo(name: &str) -> bool {
    METODOS_TRAIT_EXTERNO.binary_search(&name).is_ok()
}

/// Arista de enlace del grafo (no una llamada): el destino vive mientras el
/// origen viva. Entra a `edges`/`strong_edges`/`weights`/`call_order` como
/// siempre y además a `synthetic_call_order`, la marca que usan las vistas
/// de llamadores para no tomar un enlace por un sitio de llamada
/// (T-RUST-19DI).
fn enlazar_sintetica(g: &mut Graph, src: &str, linea: i64, dst: &str) {
    let (o, d) = (src.to_owned(), dst.to_owned());
    g.edges.entry(o.clone()).or_default().insert(d.clone());
    g.strong_edges.entry(o.clone()).or_default().insert(d.clone());
    *g.weights.entry((o.clone(), d.clone())).or_insert(0.0) += 1.0;
    g.call_order.entry(o.clone()).or_default().push((linea, d.clone()));
    g.synthetic_call_order.entry(o).or_default().push((linea, d));
}

/// Un método de clase vive mientras viva su clase: lo puede llamar un
/// framework, o alguien cuyo receptor no se pudo leer.
fn enlazar_metodos_ts(g: &mut Graph, es_ts: &dyn Fn(&str) -> bool) {
    let mut enlaces: Vec<(String, i64, String)> = Vec::new();
    for (sid, dueno) in &g.dueno {
        let Some(m) = g.symbols.get(sid).filter(|m| es_ts(&m.file)) else {
            continue;
        };
        let clase = g.by_file.get(&m.file).into_iter().flatten().find(|c| {
            g.symbols
                .get(*c)
                .is_some_and(|c| c.kind == "class" && c.name == *dueno && c.line <= m.line && m.end <= c.end)
        });
        if let Some(clase) = clase {
            enlaces.push((clase.clone(), m.line, sid.clone()));
        }
    }
    for (src, linea, dst) in enlaces {
        enlazar_sintetica(g, &src, linea, &dst);
    }
}

/// `Clase(...)` corre el `__init__` de la clase o el que hereda: quien la
/// construye depende de él. Usar la clase sin llamarla no cuenta.
/// T-RUST-19GE (A): también cuenta la llamada a nivel de módulo (sin
/// símbolo dueño), enlazada por el canal de módulo y atribuida al
/// archivo y la línea del sitio; el cuerpo de una clase ya llegaba con
/// dueño (la clase misma) por la primera vuelta.
fn enlazar_init_py(
    g: &mut Graph,
    inits: &BTreeMap<String, Vec<String>>,
    module_calls: &BTreeMap<String, Vec<CallSite>>,
) {
    // `(origen, línea, destino, clase, prueba, es_nivel_de_modulo)`
    let mut enlaces: Vec<(String, i64, String, String, Option<String>, bool)> = Vec::new();
    for (quien, sitios) in &g.call_sites {
        // T-RUST-19GB enmienda 2: solo las llamadas reales a la clase
        // construyen (las filas marcadas viven en `marked_sites`, y
        // usar la clase sin llamarla no cuenta, como hasta hoy).
        if !g.symbols.contains_key(quien) {
            continue;
        }
        for s in sitios.iter().filter(|s| s.strong) {
            for t in &s.targets {
                for d in inits.get(t).into_iter().flatten() {
                    enlaces.push((
                        quien.clone(),
                        s.line,
                        d.clone(),
                        t.clone(),
                        s.proof.clone(),
                        false,
                    ));
                }
            }
        }
    }
    // Nivel de módulo: solo invocaciones reales firmes (capturadas al
    // emitir); una referencia a la clase sin llamada no entra acá.
    for (archivo, sitios) in module_calls {
        if g.symbols.contains_key(archivo) {
            continue;
        }
        for s in sitios.iter().filter(|s| s.strong) {
            for t in &s.targets {
                for d in inits.get(t).into_iter().flatten() {
                    enlaces.push((
                        archivo.clone(),
                        s.line,
                        d.clone(),
                        t.clone(),
                        s.proof.clone(),
                        true,
                    ));
                }
            }
        }
    }
    for (src, linea, dst, clase_id, prueba_clase, de_modulo) in enlaces {
        let (o, d) = (src, dst);
        if de_modulo {
            // Mismo canal que cualquier sitio sin dueño: referencias
            // de módulo firmes, sin aristas de símbolo ni orden de
            // llamada; la fila marcada de abajo guarda línea y motivo.
            g.module_refs.entry(o.clone()).or_default().insert(d.clone());
            g.strong_module_refs
                .entry(o.clone())
                .or_default()
                .insert(d.clone());
        } else {
            g.edges.entry(o.clone()).or_default().insert(d.clone());
            g.strong_edges.entry(o.clone()).or_default().insert(d.clone());
            g.call_order.entry(o.clone()).or_default().push((linea, d.clone()));
        }
        *g.weights.entry((o.clone(), d.clone())).or_insert(0.0) += 1.0;
        // T-RUST-19GB enmienda 2: el motivo de este uso de `__init__`
        // es la construcción de la clase de ese mismo sitio; la fila
        // viaja marcada (`ctor|Clase[|prueba del sitio a la clase]`)
        // y `--calls` no la lista.
        let clase = g
            .symbols
            .get(&clase_id)
            .map(|s| s.name.clone())
            .filter(|n| !n.is_empty() && !n.contains('|'));
        if let Some(clase) = clase {
            let proof = Some(match prueba_clase {
                Some(p) if !p.is_empty() => format!("ctor|{clase}|{p}"),
                _ => format!("ctor|{clase}"),
            });
            g.marked_sites.entry(o).or_default().push(CallSite {
                line: linea,
                name: clase_id
                    .rsplit(':')
                    .next()
                    .unwrap_or(&clase_id)
                    .to_owned(),
                resolution: "constructor".to_owned(),
                receiver_type: None,
                proof,
                strong: true,
                not_call: true,
                exact_construction: false,
                targets: vec![d],
                weak_targets: Vec::new(),
            });
        }
    }
}

/// Arista tipo → método de `impl <TraitExterno> for T` (T-RUST-18E): el
/// método vive mientras su tipo viva. Sin campo de contrato que diga de qué
/// trait es cada método (agregarlo es STOP: lo arbitra el PO), el dueño se
/// aproxima por posición: el símbolo `type` más cercano que precede al
/// método en el mismo archivo. Un método sin tipo previo no recibe arista y
/// sigue como estaba.
fn enlazar_impl_externa(g: &mut Graph) {
    let mut enlaces: Vec<(String, i64, String)> = Vec::new();
    for (rel, lst) in g.by_file.iter() {
        // T-RUST-19FR: solo archivos Rust (familia desconocida pasa).
        if mcview_extract::language_family_for_path(rel).is_some_and(|f| f != "rust") {
            continue;
        }
        let mut tipos: Vec<&Symbol> = lst
            .iter()
            .filter_map(|sid| g.symbols.get(sid))
            .filter(|s| s.kind == "type")
            .collect();
        tipos.sort_by_key(|s| s.line);
        for sid in lst {
            let Some(m) = g.symbols.get(sid) else {
                continue;
            };
            if m.kind != "function" || !es_metodo_trait_externo(&m.name) {
                continue;
            }
            if let Some(dueno) = tipos.iter().filter(|t| t.line < m.line).max_by_key(|t| t.line)
            {
                enlaces.push((dueno.id(), m.line, m.id()));
            }
        }
    }
    for (src, linea, dst) in enlaces {
        enlazar_sintetica(g, &src, linea, &dst);
    }
}

/// Traits del workspace a los que se enlaza un `impl trait_path for T` del
/// archivo `rel`: con un solo `type` de ese nombre, ese; entre homónimos, los
/// que calzan con la ruta escrita y, si no, los del mismo archivo.
fn trait_defs_vinculados(
    g: &Graph,
    rel: &str,
    trait_nombre: &str,
    trait_path: &str,
) -> Vec<String> {
    let Some(defs) = g.by_name.get(trait_nombre) else {
        return Vec::new();
    };
    let tipos: Vec<String> = defs
        .iter()
        .filter(|did| {
            g.symbols
                .get(*did)
                .is_some_and(|s| s.kind == "type" && misma_familia(&s.file, "rust"))
        })
        .cloned()
        .collect();
    if tipos.len() <= 1 {
        return tipos;
    }
    // T-RUST-19BO: dos traits homónimos (`Mundo` en módulos distintos) no
    // deben enlazarse todos al mismo `impl`: eso fabricaba aristas firmes
    // cruzadas y `--orient` listaba usuarios que no nombran el objetivo.
    if trait_path.contains("::") {
        let prefijo = trait_path
            .rsplit_once("::")
            .map(|(p, _)| p.replace("::", "/"))
            .unwrap_or_default();
        let por_ruta: Vec<String> = tipos
            .iter()
            .filter(|did| {
                g.symmod.get(*did).is_some_and(|m| {
                    m == trait_path
                        || m.ends_with(&format!("::{trait_path}"))
                        || trait_path.ends_with(m.as_str())
                }) || g.symbols.get(*did).is_some_and(|s| {
                    !prefijo.is_empty() && s.file.contains(&prefijo)
                })
            })
            .cloned()
            .collect();
        if !por_ruta.is_empty() {
            return por_ruta;
        }
    }
    // Nombre pelado con homónimos: solo el trait del mismo archivo que el método.
    tipos
        .into_iter()
        .filter(|did| g.symbols.get(did).is_some_and(|s| s.file == rel))
        .collect()
}

/// Regla T-RUST-19M (superset de 18E): todo método de un `impl Trait for T`
/// cuyo trait NO se define en el workspace es raíz implícita (lo invoca la
/// crate dueña del trait: `Visit`/`VisitMut`/`Fold` de syn, serde, clap…),
/// igual que `Drop`/`Display`. Sus callees dejan de morir en cascada por el
/// fixpoint normal.
///
/// Para traits del propio workspace el método vive solo si el trait tiene
/// algún uso vivo: arista trait → método (el trait se vuelve vivo por sus
/// usos `dyn`/`impl Trait`/cotas, T-RUST-18F (b), y arrastra a sus impls).
/// Un trait propio nunca usado deja a sus métodos en DEAD (candado 2 del
/// 19M: ahí no hay tipo vivo que los salve).
/// T-RUST-19AE (d): todo item asociado del `impl` (fns y tipos: `next`,
/// `type Item`) vive si el impl lo está —arista del tipo implementado a
/// cada item más destino compartido entre los items del mismo bloque—,
/// valga para trait propio o externo.
///
/// El trait se considera propio cuando su último segmento coincide con un
/// símbolo `type` del workspace (los `trait_item` se extraen como `type`);
/// si no, es externo. La decisión es por nombre, documentada como
/// aproximación: un homónimo tipo/trait externo colisiona a favor de
/// propio (fail-closed hacia DEAD, nunca revive de más por defecto).
/// El tipo dueño también es aproximación por posición (T-RUST-18E): el
/// `type` más cercano que precede a cada item en el mismo archivo.
fn enlazar_impl_trait_19m(
    g: &mut Graph,
    impl_por_archivo: &BTreeMap<String, Vec<(i64, String, String, String)>>,
    cfg: &Config,
) {
    // Nombres de tipos definidos en el workspace (traits incluidos, que la
    // extracción mapea a `type`).
    let mut tipos_definidos: BTreeSet<String> = BTreeSet::new();
    for s in g.symbols.values() {
        if s.kind == "type" {
            tipos_definidos.insert(s.name.clone());
        }
    }
    // id de item por (archivo, línea, nombre) para resolver cada entrada:
    // fns y tipos asociados (T-RUST-19AE (d) registra ambos).
    let mut por_sitio: BTreeMap<(String, i64, String), String> = BTreeMap::new();
    for (rel, lst) in &g.by_file {
        for sid in lst {
            if let Some(s) = g.symbols.get(sid) {
                por_sitio.insert((rel.clone(), s.line, s.name.clone()), sid.clone());
            }
        }
    }
    let mut raices: Vec<(String, String)> = Vec::new();
    let mut aristas_trait: Vec<(String, i64, String)> = Vec::new();
    // T-RUST-19AE (d): entradas resueltas por (archivo, trait, línea) para
    // los grupos de destino compartido de cada bloque `impl`.
    let mut resueltos: Vec<(String, String, i64, String)> = Vec::new();
    for (rel, metodos) in impl_por_archivo {
        for (linea, nombre, trait_nombre, trait_path) in metodos {
            let Some(mid) = por_sitio
                .get(&(rel.clone(), *linea, nombre.clone()))
                .cloned()
            else {
                continue;
            };
            resueltos.push((rel.clone(), trait_path.clone(), *linea, mid.clone()));
            if tipos_definidos.contains(trait_nombre) {
                // Trait propio: el trait del `impl` (mismo archivo o ruta).
                for did in trait_defs_vinculados(g, rel, trait_nombre, trait_path) {
                    aristas_trait.push((did, *linea, mid.clone()));
                }
            } else {
                // Trait externo: raíz implícita (producto solo en producto).
                raices.push((rel.clone(), mid));
            }
        }
    }
    for (rel, mid) in raices {
        if g.roots.insert(mid.clone()) {
            *g.reasons.entry("external_trait_impl".to_owned()).or_insert(0) += 1;
            g.roots_by_reason
                .entry("external_trait_impl".to_owned())
                .or_default()
                .insert(mid.clone());
        }
        if cfg.is_product_dir(&rel) {
            g.product_roots.insert(mid);
        }
    }
    for (src, linea, dst) in aristas_trait {
        enlazar_sintetica(g, &src, linea, &dst);
    }
    // T-RUST-19AE (d): destino compartido por bloque `impl Trait for T`.
    // El dueño se calcula por item (el `type` más cercano que lo precede,
    // aproximación 18E) y el grupo es (archivo, trait, dueño): dos bloques
    // `impl Rasgo for A` / `impl Rasgo for B` del mismo archivo comparten
    // (archivo, trait) pero no dueño —agrupar solo por (archivo, trait)
    // cruzaría sus estrellas y reviviría al impl muerto—. Dentro del mismo
    // bloque el dueño no cambia, así que el grupo sigue siendo el bloque:
    // el dueño apunta a cada item, y los items comparten estrella (el
    // primero es el centro): si el impl está vivo por donde sea —tipo
    // usado, trait usado, item invocado—, todos sus asociados viven.
    resueltos.sort();
    let dueno_de_item = |rel: &str, linea: i64| -> Option<String> {
        g.by_file
            .get(rel)
            .and_then(|lst| {
                lst.iter()
                    .filter_map(|sid| g.symbols.get(sid))
                    .filter(|s| s.kind == "type" && s.line < linea)
                    .max_by_key(|s| s.line)
            })
            .map(|s| s.id())
    };
    let mut grupo: Vec<(i64, String)> = Vec::new();
    let mut dueno_de: Vec<(Option<String>, Vec<(i64, String)>)> = Vec::new();
    let mut clave_prev: Option<(String, String, Option<String>)> = None;
    for (rel, trait_path, linea, mid) in &resueltos {
        let clave = (rel.clone(), trait_path.clone(), dueno_de_item(rel, *linea));
        if clave_prev.as_ref() != Some(&clave) {
            if let Some((_, _, dueno_prev)) = clave_prev.take() {
                dueno_de.push((dueno_prev, std::mem::take(&mut grupo)));
            }
            clave_prev = Some(clave);
        }
        grupo.push((*linea, mid.clone()));
    }
    if let Some((_, _, dueno_prev)) = clave_prev.take() {
        dueno_de.push((dueno_prev, grupo));
    }
    let mut enlaces_impl: Vec<(String, i64, String)> = Vec::new();
    for (dueno, items) in &dueno_de {
        if let Some(did) = dueno {
            for (linea, mid) in items {
                enlaces_impl.push((did.clone(), *linea, mid.clone()));
            }
        }
        // Estrella: el primer item es el centro.
        if items.len() > 1 {
            let centro = &items[0].1;
            for (linea, mid) in items.iter().skip(1) {
                enlaces_impl.push((centro.clone(), *linea, mid.clone()));
                enlaces_impl.push((mid.clone(), items[0].0, centro.clone()));
            }
        }
    }
    for (src, linea, dst) in enlaces_impl {
        enlazar_sintetica(g, &src, linea, &dst);
    }
}

/// T-RUST-19GO (2): implementar un trait cuenta en `--orient` como uso
/// firme del trait por el archivo del `impl`, sin ser una arista: viaja
/// en `via_uses` marcado `impl:<tipo>` (la vista lo separa de los usos
/// por constante y no entra a viveza, masa ni `use_tally`). Solo si el
/// trait se identifica sin ambigüedad (la misma regla de
/// [`trait_defs_vinculados`], exigiendo un único destino); la cabecera
/// llega en `impl_headers` del extractor (su campo propio, nunca un
/// `ref_site`), también con el impl vacío. Los traits externos no
/// tienen definición que nombrar.
fn enlazar_impl_usos_19go(
    g: &mut Graph,
    facts_by_file: &BTreeMap<String, FileFacts>,
    cfg: &Config,
) {
    let mut filas: Vec<(String, ViaUse)> = Vec::new();
    for (rel, facts) in facts_by_file {
        if !archivo_es_de(cfg, rel, "rust") {
            continue;
        }
        for s in &facts.impl_headers {
            if s.trait_name.is_empty() {
                continue;
            }
            let defs = trait_defs_vinculados(g, rel, &s.trait_name, &s.trait_path);
            if defs.len() != 1 {
                continue;
            }
            filas.push((
                defs[0].clone(),
                ViaUse {
                    origin: String::new(),
                    symbol: String::new(),
                    file: rel.clone(),
                    line: s.line,
                    via: format!("impl:{}", s.for_type),
                },
            ));
        }
    }
    for (target, fila) in filas {
        g.via_uses.entry(target).or_default().push(fila);
    }
    for rows in g.via_uses.values_mut() {
        rows.sort();
        rows.dedup();
    }
}

/// Sitios `<ns-type>` → `via_uses` (`ns:<NS>`), solo destino único; sin arista.
fn enlazar_tipos_ns_19gp(
    g: &mut Graph,
    idx: &ResolveIndex,
    facts_by_file: &BTreeMap<String, FileFacts>,
    cfg: &Config,
    ts_ctx: &mut Option<&mut TsCtx>,
) {
    let mut filas: Vec<(String, ViaUse)> = Vec::new();
    for (rel, facts) in facts_by_file {
        if !archivo_es_de(cfg, rel, "typescript") {
            continue;
        }
        for sitio in &facts.ref_sites {
            let Some(resto) = sitio.path.strip_prefix(mcview_facts::NS_TYPE_PATH_PREFIX)
            else {
                continue;
            };
            let partes: Vec<&str> = resto.split('|').collect();
            if partes.len() != 4 {
                continue;
            }
            let (spec, importado, clase, ns) = (partes[0], partes[1], partes[2], partes[3]);
            let tipo = sitio.name.as_str();
            let espacio = if clase == "direct" {
                resolver_spec_ts(rel, spec, g, &mut ts_ctx.as_deref_mut(), Some("*"))
            } else if clase == "named" {
                let barril =
                    resolver_spec_ts(rel, spec, g, &mut ts_ctx.as_deref_mut(), Some(importado));
                barril.and_then(|b| espacio_por_cadena(g, ts_ctx, &b, importado, true))
            } else {
                None
            };
            let Some(espacio) = espacio else {
                continue;
            };
            let destinos =
                destinos_por_cadena(g, idx, &mut ts_ctx.as_deref_mut(), &espacio, tipo);
            if destinos.len() != 1 {
                continue;
            }
            let dueno = idx.owner(rel, sitio.line as i64);
            if let Some(o) = dueno {
                if idx.locales(o).is_some_and(|b| b.contains(ns)) {
                    continue;
                }
            }
            let (origin, symbol) = match dueno {
                Some(o) => {
                    let id = idx.intern.resolve(o).to_owned();
                    let nombre = g
                        .symbols
                        .get(&id)
                        .map(|s| s.name.clone())
                        .unwrap_or_default();
                    (id, nombre)
                }
                None => (String::new(), String::new()),
            };
            filas.push((
                destinos[0].clone(),
                ViaUse {
                    origin,
                    symbol,
                    file: rel.clone(),
                    line: sitio.line,
                    via: format!("ns:{ns}"),
                },
            ));
        }
    }
    for (target, fila) in filas {
        g.via_uses.entry(target).or_default().push(fila);
    }
    for rows in g.via_uses.values_mut() {
        rows.sort();
        rows.dedup();
    }
}

/// Destino de cada import resuelto a un archivo analizado; no es arista.
fn enlazar_file_refs_19gp(
    g: &mut Graph,
    facts_by_file: &BTreeMap<String, FileFacts>,
    cfg: &Config,
    ts_ctx: &mut Option<&mut TsCtx>,
    modulos_py: &BTreeMap<String, Vec<String>>,
) {
    let archivos_todos: BTreeMap<String, Vec<String>> = g
        .analyzed_files
        .iter()
        .map(|f| (f.clone(), Vec::new()))
        .collect();
    for (rel, facts) in facts_by_file {
        let mut destinos: BTreeSet<String> = BTreeSet::new();
        let mut re_destinos: BTreeSet<String> = BTreeSet::new();
        if archivo_es_de(cfg, rel, "typescript") {
            let mut specs: BTreeSet<String> = BTreeSet::new();
            for b in facts.imports.values() {
                specs.insert(b.spec.clone());
            }
            for r in &facts.reexports {
                specs.insert(r.spec.clone());
            }
            for s in facts.ns_imports.values() {
                specs.insert(s.clone());
            }
            specs.extend(facts.file_imports.iter().map(|i| i.spec.clone()));
            for spec in &specs {
                if let Some(dest) =
                    resolver_espec(rel, spec, &archivos_todos, ts_ctx.as_deref_mut())
                {
                    destinos.insert(dest);
                }
            }
            // Reexporta: `export … from` o un import que luego se exporta.
            let mut specs_re: BTreeSet<String> = facts
                .reexports
                .iter()
                .map(|r| r.spec.clone())
                .collect();
            let mut exportados: BTreeSet<&str> = facts
                .named_exports
                .iter()
                .map(String::as_str)
                .collect();
            exportados.extend(facts.export_aliases.values().map(String::as_str));
            exportados.extend(facts.default_exports.iter().map(String::as_str));
            for (local, b) in &facts.imports {
                if exportados.contains(local.as_str()) {
                    specs_re.insert(b.spec.clone());
                }
            }
            for local in &exportados {
                if let Some(spec) = facts.ns_imports.get(*local) {
                    specs_re.insert(spec.clone());
                }
            }
            for spec in &specs_re {
                if let Some(dest) =
                    resolver_espec(rel, spec, &archivos_todos, ts_ctx.as_deref_mut())
                {
                    re_destinos.insert(dest);
                }
            }
        } else if archivo_es_de(cfg, rel, "python") {
            let analizados = &g.analyzed_files;
            let destino_py = |pi: &mcview_facts::PyImport| -> Option<String> {
                // `from pk import ajustes`: el submódulo manda si existe.
                let mut candidatos: Vec<String> = Vec::new();
                if !pi.imported.is_empty() && pi.imported != "*" {
                    let sub = if pi.spec.is_empty() {
                        pi.imported.clone()
                    } else if pi.spec.ends_with('.') {
                        format!("{}{}", pi.spec, pi.imported)
                    } else {
                        format!("{}.{}", pi.spec, pi.imported)
                    };
                    candidatos.push(sub);
                }
                candidatos.push(pi.spec.clone());
                for (i, spec) in candidatos.iter().enumerate() {
                    let mut ds =
                        archivos_modulo_py(spec, rel, modulos_py, &|a: &str| {
                            analizados.contains(a)
                        });
                    ds.sort();
                    ds.dedup();
                    if ds.len() == 1 {
                        return ds.pop();
                    }
                    if i == 0 && candidatos.len() > 1 && !ds.is_empty() {
                        return None;
                    }
                }
                None
            };
            for pi in facts.py_imports.iter().chain(&facts.file_imports) {
                if let Some(dest) = destino_py(pi) {
                    destinos.insert(dest);
                }
            }
            // Reexporta solo un `__init__.py` con from-import de módulo.
            if rel == "__init__.py" || rel.ends_with("/__init__.py") {
                for pi in &facts.py_imports {
                    if let Some(dest) = destino_py(pi) {
                        re_destinos.insert(dest);
                    }
                }
            }
        }
        destinos.remove(rel);
        re_destinos.remove(rel);
        if !destinos.is_empty() {
            g.file_refs.insert(rel.clone(), destinos);
        }
        if !re_destinos.is_empty() {
            g.file_reexports.insert(rel.clone(), re_destinos);
        }
    }
}

/// Ruta calificada por trait o por tipo (`Ejecutor::titular`,
/// `relay_avisos::compromiso::Ejecutor::titular`, `Efectos::fabrica`): el
/// penúltimo segmento es el nombre del trait/tipo —en mayúscula— y el último
/// el método. Es evidencia de despacho: un local homónimo ligado por el
/// llamante (`let titular = ejecutor.titular(..)`) no la sombrea, porque lo
/// escrito no es una lectura del local sino una llamada a través del trait
/// (T-RUST-04Q4). Las rutas resueltas por módulo (penúltimo en minúscula) y
/// las peladas no califican: a esas sí las recorta el local, como siempre.
fn despacho_calificado(path: &str, name: &str) -> bool {
    if path.is_empty() || path == name {
        return false;
    }
    let mut segs = path.rsplit("::");
    match (segs.next(), segs.next()) {
        (Some(last), Some(prev)) => {
            last == name
                && prev
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_uppercase())
        }
        _ => false,
    }
}

/// T-RUST-19CO: ¿la ruta `X::m` nombra un dueño concreto del grafo (un
/// tipo del proyecto con `impl` conocido)? Es la ruta que el extractor
/// sintetiza desde el tipo declarado de un local o parámetro
/// (`ix.snapshot()` con `ix: &Store` → `Store::snapshot`): angosta por
/// dueño como una escrita, sin volver léxico el sitio (04Q4).
fn ruta_de_tipo_concreto(
    g: &Graph,
    path: &str,
    alias: Option<&BTreeMap<String, String>>,
    alias_tipos: &TypeAliasIndex,
) -> bool {
    let mut segs = path.rsplit("::");
    if segs.next().is_none() {
        return false;
    }
    let Some(escrito) = segs.next() else {
        return false;
    };
    if escrito.is_empty() {
        return false;
    }
    // T-RUST-19EP retorno: `Saco` es concreto si su alias de tipo llega
    // a un tipo que sí es dueño de algún método conocido (`Bolsa`).
    let nombres = duenos_de_ruta(alias_tipos, escrito, alias, modulo_de_ruta(path).as_deref());
    g.dueno.values().any(|d| nombres.contains(d))
}

/// Función de nivel superior sin dueño de `impl` ni `trait`: `f()` la llama,
/// `x.f()` no.
fn es_funcion_libre(g: &Graph, idx: &ResolveIndex, id: SymId) -> bool {
    idx.top_level(id)
        && idx.dueno(id).is_none()
        && idx.impl_traits(id).is_none()
        && g.symbols.get(idx.sym_key(id)).is_some_and(|s| s.kind == "function")
}

/// T-RUST-19EP: ¿el segmento dueño de una ruta `X::m` nombra un tipo del
/// proyecto (símbolo `type` del grafo, tras el alias del archivo)?
/// `Self` lo es por definición (el `impl` envolvente es del proyecto).
fn tipo_de_ruta_es_del_proyecto(
    idx: &ResolveIndex,
    path: &str,
    alias: Option<&BTreeMap<String, String>>,
    alias_tipos: &TypeAliasIndex,
) -> bool {
    let mut segs = path.rsplit("::");
    segs.next();
    let Some(escrito) = segs.next() else {
        return false;
    };
    if escrito.is_empty() {
        return false;
    }
    if escrito == "Self" {
        return true;
    }
    // T-RUST-19EP retorno: el alias de tipo cuenta como su destino
    // (`Saco` lo es si `Bolsa` es tipo del proyecto; `Texto` no, si
    // `String` no consta como tipo propio).
    let nombres = duenos_de_ruta(alias_tipos, escrito, alias, modulo_de_ruta(path).as_deref());
    nombres.iter().any(|x| {
        idx.by_name_targets(x, Some("rust"))
            .is_some_and(|(_, ids)| ids.iter().any(|&id| idx.es_tipo(id)))
    })
}

/// T-RUST-19DK: ¿la ruta `T::m` la sintetizó el extractor desde `self`? El
/// dueño del llamante es `T`, así que la ruta solo puede despachar dentro de
/// ese tipo (o de lo que su `Deref` alcance), nunca a un homónimo de otro
/// módulo.
fn ruta_de_self(idx: &ResolveIndex, source: Option<SymId>, path: &str) -> bool {
    let Some(source) = source else { return false };
    let Some(owner) = idx.dueno(source) else {
        return false;
    };
    let mut segs = path.rsplit("::");
    segs.next();
    segs.next()
        .is_some_and(|escrito| escrito == idx.sym_key(owner))
}

/// T-RUST-19DK: ¿`a` y `b` viven en el mismo módulo definidor? Rust no admite
/// dos tipos homónimos en un módulo, así que el módulo identifica al tipo
/// cuando se conoce. Sin módulo no se afirma nada: dos homónimos quedan
/// ambiguos (evidencia débil), nunca firmes.
fn mismo_modulo(idx: &ResolveIndex, a: SymId, b: SymId) -> bool {
    match (idx.symmod(a), idx.symmod(b)) {
        (Some(ma), Some(mb)) => ma == mb,
        _ => false,
    }
}

/// T-RUST-19EB: el tipo declarado del campo de un receptor de patrón
/// diferido, o `None` si no hay una única declaración que lo decida.
/// Con ruta calificada del dueño manda el módulo exacto (el `use`); con
/// el nombre pelado se exige un solo módulo definidor y un solo tipo.
fn resolver_campo_patron(
    p: &mcview_facts::PatternReceiver,
    decls: &DeclIndex,
    ctx: &RsCtx,
    rel: &str,
) -> Option<String> {
    let owner_limpio = p.owner_path.split('<').next().unwrap_or(&p.owner_path);
    let owner_path = ctx.normalizar_ruta_en(Some(rel), owner_limpio).into_owned();
    if let Some((module, owner)) = owner_path.rsplit_once("::") {
        let key = (
            module.to_owned(),
            owner.to_owned(),
            p.variant.clone(),
            p.field.clone(),
            p.index,
        );
        let tipos = decls.exact.get(&key)?;
        (tipos.len() == 1).then(|| tipos.iter().next().cloned()).flatten()
    } else {
        let key = (p.owner.clone(), p.variant.clone(), p.field.clone(), p.index);
        let entries = decls.bare.get(&key)?;
        let modules: BTreeSet<&String> = entries.iter().map(|(m, _)| m).collect();
        let tipos: BTreeSet<&String> = entries.iter().map(|(_, t)| t).collect();
        if modules.len() == 1 && tipos.len() == 1 {
            tipos.iter().next().map(|s| (*s).clone())
        } else {
            None
        }
    }
}

/// T-RUST-19EB: si el sitio `(line, method)` es un método sobre una
/// variable de patrón, el tipo de su campo resuelto contra el crate.
/// Dos receptores distintos en la misma línea con tipos distintos no
/// deciden nada.
fn tipo_de_campo_patron(
    facts: &Facts,
    decls: &DeclIndex,
    ctx: &RsCtx,
    rel: &str,
    line: i64,
    method: &str,
) -> Option<String> {
    let mut tipos: BTreeSet<String> = BTreeSet::new();
    for p in &facts.pattern_receivers {
        if p.line as i64 == line && p.method == method {
            if let Some(t) = resolver_campo_patron(p, decls, ctx, rel) {
                tipos.insert(t);
            }
        }
    }
    (tipos.len() == 1).then(|| tipos.iter().next().cloned()).flatten()
}

/// T-RUST-19BD: el único símbolo `type` llamado `name` en el módulo de
/// `path` (normalizada), o el único en todo el grafo si la ruta no
/// califica o ningún candidato trae módulo conocido. Dos homónimos sin
/// `use` que decida ⇒ `None`: nunca se afirma por el nombre solo.
fn resolver_tipo(
    g: &Graph,
    idx: &ResolveIndex,
    ctx: &RsCtx,
    name: &str,
    path: &str,
    rel: Option<&str>,
) -> Option<SymId> {
    // T-RUST-19FZ: los argumentos entre `<…>` no cambian que tipo
    // nombra la ruta; el contexto es el archivo que la escribio.
    let path = path.split('<').next().unwrap_or(path);
    let (_, ids) = idx.by_name_targets(name, Some("rust"))?;
    let cands: Vec<SymId> = ids
        .iter()
        .copied()
        .filter(|&id| g.symbols[idx.sym_key(id)].kind == "type")
        .collect();
    if cands.len() == 1 && path.split("::").count() < 2 {
        return Some(cands[0]);
    }
    if path.contains("::") {
        let norm = ctx.normalizar_ruta_en(rel, path);
        let module = norm.rsplit_once("::")?.0;
        let hits: Vec<SymId> = cands
            .iter()
            .copied()
            .filter(|&id| idx.symmod(id) == Some(module))
            .collect();
        if hits.len() == 1 {
            return Some(hits[0]);
        }
        if hits.is_empty() && cands.iter().all(|&id| idx.symmod(id).is_none()) && cands.len() == 1 {
            return Some(cands[0]);
        }
        return None;
    }
    cands.first().copied().filter(|_| cands.len() == 1)
}

/// T-RUST-19BD: resuelve una ruta de tipo de retorno (`modulo::Tipo` o
/// nombre pelado) a su única definición.
fn resolver_tipo_ruta(
    g: &Graph,
    idx: &ResolveIndex,
    ctx: &RsCtx,
    type_path: &str,
    rel: Option<&str>,
) -> Option<SymId> {
    let limpio = type_path.split('<').next().unwrap_or(type_path);
    let name = limpio.rsplit("::").next()?;
    if name.is_empty() {
        return None;
    }
    resolver_tipo(g, idx, ctx, name, limpio, rel)
}

/// T-RUST-19BD: arma el índice de retornos: por símbolo definidor y por
/// (tipo dueño resuelto, método). Un dueño homónimo sin ruta que decida
/// no entra: su método quedaría ambiguo.
fn build_return_index(
    g: &Graph,
    idx: &ResolveIndex,
    ctx: Option<&RsCtx>,
    rows: &[(String, mcview_facts::FnReturn)],
) -> ReturnIndex {
    let mut out = ReturnIndex::default();
    for (rel, r) in rows {
        if r.type_path.is_empty() {
            continue;
        }
        let sym = format!("{rel}:{}:{}", r.line, r.name);
        if !g.symbols.contains_key(&sym) {
            continue;
        }
        out.by_symbol
            .insert(sym.clone(), (r.type_path.clone(), r.wrapped));
        if r.owner.is_empty() {
            continue;
        }
        let Some(ctx) = ctx else { continue };
        let Some(owner_id) = resolver_tipo(g, idx, ctx, &r.owner, &r.owner_path, Some(rel)) else {
            continue;
        };
        let key = (idx.sym_key(owner_id).to_owned(), r.name.clone());
        let v = out.by_owner_method.entry(key).or_default();
        if !v.contains(&sym) {
            v.push(sym);
        }
    }
    out
}

/// T-RUST-19BD: el tipo que un método devuelve según su única firma
/// declarada sobre el tipo `type_id`. Homónimos, envuelto sin `?` o
/// tipo de retorno no único ⇒ `None`.
fn retorno_de_metodo(
    g: &Graph,
    idx: &ResolveIndex,
    ctx: &RsCtx,
    rets: &ReturnIndex,
    type_id: SymId,
    method: &str,
    unwrapped: bool,
    _rel: Option<&str>,
) -> Option<SymId> {
    let key = (idx.sym_key(type_id).to_owned(), method.to_owned());
    let syms = rets.by_owner_method.get(&key)?;
    if syms.len() != 1 {
        return None;
    }
    let (type_path, wrapped) = rets.by_symbol.get(&syms[0])?;
    if *wrapped && !unwrapped {
        return None;
    }
    let archivo_def = &g.symbols[&syms[0]].file;
    resolver_tipo_ruta(g, idx, ctx, type_path, Some(archivo_def.as_str()))
}

/// T-RUST-19BD: el tipo que una función libre devuelve: un solo
/// candidato sin dueño (en el módulo escrito, si lo hay) con retorno
/// declarado. Homónimos sin resolver ⇒ `None`.
fn retorno_libre(
    g: &Graph,
    idx: &ResolveIndex,
    ctx: &RsCtx,
    rets: &ReturnIndex,
    name: &str,
    module: &str,
    unwrapped: bool,
    rel: Option<&str>,
) -> Option<SymId> {
    let (_, ids) = idx.by_name_targets(name, Some("rust"))?;
    let mut cands: Vec<SymId> = ids
        .iter()
        .copied()
        .filter(|&id| {
            g.symbols[idx.sym_key(id)].kind == "function" && idx.dueno(id).is_none()
        })
        .collect();
    if !module.is_empty() {
        let norm = ctx.normalizar_modulo_en(rel, module.split('<').next().unwrap_or(module));
        let hits: Vec<SymId> = cands
            .iter()
            .copied()
            .filter(|&id| idx.symmod(id) == Some(norm.as_ref()))
            .collect();
        if !hits.is_empty() {
            cands = hits;
        } else if !cands.iter().all(|&id| idx.symmod(id).is_none()) {
            return None;
        }
    }
    if cands.len() != 1 {
        return None;
    }
    let (type_path, wrapped) = rets.by_symbol.get(idx.sym_key(cands[0]))?;
    if *wrapped && !unwrapped {
        return None;
    }
    resolver_tipo_ruta(g, idx, ctx, type_path, Some(idx.file(cands[0])))
}

/// T-RUST-19BD: recorre una cadena diferida (tope 8, orden estable) y
/// devuelve el símbolo del tipo del receptor, o `None` ante cualquier
/// paso que no resuelva a una única definición.
fn evaluar_cadena(
    steps: &[mcview_facts::ReceiverStep],
    decls: &DeclIndex,
    rets: &ReturnIndex,
    idx: &ResolveIndex,
    g: &Graph,
    ctx: &RsCtx,
    rel: &str,
) -> Option<SymId> {
    use mcview_facts::ReceiverStep as Step;
    if steps.is_empty() || steps.len() > 8 {
        return None;
    }
    let mut cur: Option<SymId> = None;
    for step in steps {
        cur = Some(match step {
            Step::Root { name, path } => resolver_tipo(g, idx, ctx, name, path, Some(rel))?,
            Step::Field { field, index } => {
                let t = cur?;
                let owner = idx.name(t).to_owned();
                let tipo_path = match idx.symmod(t) {
                    Some(module) => {
                        let key =
                            (module.to_owned(), owner, String::new(), field.clone(), *index);
                        let tipos = decls.exact.get(&key)?;
                        (tipos.len() == 1).then(|| tipos.iter().next().cloned()).flatten()?
                    }
                    None => {
                        let key = (owner, String::new(), field.clone(), *index);
                        let entries = decls.bare.get(&key)?;
                        let tipos: BTreeSet<&String> = entries.iter().map(|(_, tp)| tp).collect();
                        (tipos.len() == 1)
                            .then(|| tipos.iter().next().map(|s| (*s).clone()))
                            .flatten()?
                    }
                };
                resolver_tipo_ruta(g, idx, ctx, &tipo_path, Some(idx.file(t)))?
            }
            Step::MethodReturn { method, unwrapped } => {
                let t = cur?;
                retorno_de_metodo(g, idx, ctx, rets, t, method, *unwrapped, Some(rel))?
            }
            Step::AssocReturn { owner, owner_path, method, unwrapped } => {
                let t = resolver_tipo(g, idx, ctx, owner, owner_path, Some(rel))?;
                retorno_de_metodo(g, idx, ctx, rets, t, method, *unwrapped, Some(rel))?
            }
            Step::FreeReturn { name, module, unwrapped } => {
                retorno_libre(g, idx, ctx, rets, name, module, *unwrapped, Some(rel))?
            }
            // T-RUST-19GA: solo Python emite este paso, y esta
            // cadena es la de Rust. T-RUST-19HC: `Construct` también
            // es solo de Python; aquí no resuelve nada.
            Step::Super { .. } | Step::Construct => return None,
        });
    }
    cur
}

/// T-RUST-19BD: si el sitio `(line, method)` lleva un receptor diferido,
/// el tipo de su cadena resuelto contra el crate (ruta calificada del
/// tipo). Dos cadenas distintas en el mismo sitio no deciden nada: con
/// dos llamadas al mismo método en una línea y receptores de tipos
/// distintos el conjunto tiene dos tipos y esto se abstiene (ambas
/// quedan por nombre, como decide la resolución de siempre).
/// T-RUST-19BE: devuelve también la resolución del primer paso de la
/// cadena única (`annotation`/`constructor`/`return`/`field`), leída en
/// este punto de decisión.
fn tipo_de_receptor_diferido(
    facts: &Facts,
    decls: &DeclIndex,
    rets: &ReturnIndex,
    idx: &ResolveIndex,
    g: &Graph,
    ctx: &RsCtx,
    rel: &str,
    line: i64,
    method: &str,
) -> Option<(String, &'static str)> {
    use mcview_facts::ReceiverStep as Step;
    let mut tipos: BTreeSet<String> = BTreeSet::new();
    let mut resoluciones: BTreeSet<&'static str> = BTreeSet::new();
    for d in &facts.deferred_receivers {
        if d.line as i64 == line && d.method == method {
            if let Some(id) = evaluar_cadena(&d.steps, decls, rets, idx, g, ctx, rel)
                .filter(|&id| tipo_tiene_metodo(g, idx, id, method))
            {
                let tipo = match idx.symmod(id) {
                    Some(m) if !m.is_empty() => format!("{m}::{}", idx.name(id)),
                    _ => idx.name(id).to_owned(),
                };
                tipos.insert(tipo);
                resoluciones.insert(match d.steps.first() {
                    Some(Step::Root { .. } | Step::Super { .. }) => "annotation",
                    Some(Step::Field { .. }) => "field",
                    Some(
                        Step::FreeReturn { .. }
                        | Step::MethodReturn { .. }
                        | Step::Construct,
                    ) => "return",
                    Some(Step::AssocReturn {
                        owner,
                        owner_path,
                        ..
                    }) => {
                        if resolver_tipo(g, idx, ctx, owner, owner_path, Some(rel)) == Some(id) {
                            "constructor"
                        } else {
                            "return"
                        }
                    }
                    None => "annotation",
                });
            }
        }
    }
    if tipos.len() == 1 {
        // Dos cadenas con el mismo tipo por orígenes distintos en el
        // mismo sitio no se distinguen por (línea, método): manda la
        // primera etiqueta en orden estable.
        let res = if resoluciones.len() == 1 {
            *resoluciones.iter().next().unwrap()
        } else {
            "annotation"
        };
        Some((tipos.iter().next().cloned().unwrap(), res))
    } else {
        None
    }
}

/// T-RUST-19BD (Do 3): el tipo resuelto tiene al menos un método con
/// ese nombre (dueño por nombre o trait del `impl`). Sin método propio
/// —un `Clone` derivado, un método de std— no hay ruta sintética: el
/// reparto de siempre no debe firmar al único homónimo lejano. El dueño
/// se guarda por nombre, así que con dos tipos homónimos el método solo
/// cuenta si vive en el módulo del tipo resuelto.
fn tipo_tiene_metodo(g: &Graph, idx: &ResolveIndex, type_id: SymId, method: &str) -> bool {
    let Some((_, ids)) = idx.by_name_targets(method, Some("rust")) else {
        return false;
    };
    let tname = idx.name(type_id);
    let homonimos = idx.by_name_targets(tname, Some("rust")).map_or(0, |(_, ts)| {
        ts.iter()
            .filter(|&&t| g.symbols[idx.sym_key(t)].kind == "type")
            .count()
    });
    ids.iter().any(|&id| {
        (homonimos < 2 || idx.symmod(id) == idx.symmod(type_id))
            && (idx.dueno(id).is_some_and(|d| idx.sym_key(d) == tname)
                || idx
                    .impl_traits(id)
                    .is_some_and(|ts| ts.iter().any(|&t| idx.sym_key(t) == tname)))
    })
}

fn sym_ids(idx: &ResolveIndex, ids: Vec<String>) -> Vec<SymId> {
    ids.into_iter()
        .map(|s| idx.intern.get(&s))
        .collect()
}

/// T-RUST-19BF: angosta los homónimos de `m` cuando la ruta calificada
/// `X::m` nombra un tipo o un trait escrito. Devuelve `(candidatos, débil)`,
/// o `None` si `X` no se puede leer (sin penúltimo segmento, o `Self` sin
/// dueño conocido): la regla de despacho queda como estaba.
///
/// - El dueño exacto sale del AST (`dueno`): un candidato con dueño conocido
///   distinto de `X` no es el método llamado, salvo que esté en un
///   `impl X for _` (entonces `X` es el trait y sí despacha a sus impls).
/// - Dueño desconocido (método de macro, `impl` invisible): se mantiene.
/// - `Self::m` se lee como `Dueño::m`; un alias del archivo
///   (`use …::Pila as Stack`) se lee como el nombre real, y un alias de
///   tipo del crate (`type Saco = Bolsa;`, T-RUST-19EP retorno) se lee
///   como el tipo de su lado derecho.
/// - Sin candidatos no hay arista (tipo externo: `Vec`, `String`, …).
/// - Firme solo si queda uno, su dueño es `X` y `X` es un tipo único del
///   repo; en otro caso, débil.
fn angostar_despacho_calificado(
    g: &Graph,
    idx: &ResolveIndex,
    source: Option<SymId>,
    path: &str,
    alias: Option<&BTreeMap<String, String>>,
    alias_tipos: &TypeAliasIndex,
    targets: &[SymId],
) -> Option<(Vec<SymId>, bool)> {
    let mut segs = path.rsplit("::");
    segs.next()?;
    let escrito = segs.next()?;
    if escrito.is_empty() {
        return None;
    }
    let modulo_x = modulo_de_ruta(path);
    // T-RUST-19EP retorno: los nombres que lo escrito puede nombrar —
    // el alias de importación del archivo y la cadena de alias de tipo
    // del crate (`Saco -> Bolsa`); sin alias, solo lo escrito.
    let nombres: BTreeSet<String> = if escrito == "Self" {
        BTreeSet::from([g.dueno.get(idx.sym_key(source?))?.clone()])
    } else {
        duenos_de_ruta(alias_tipos, escrito, alias, modulo_x.as_deref())
    };
    // Nombres internados una vez: el filtro de abajo compara u32 por target en
    // vez de recorrer mapas BTreeMap<String, …> con memcmp de ids largos.
    let x_ids: BTreeSet<SymId> = nombres.iter().filter_map(|n| idx.name_id(n)).collect();
    // Sin ninguna información de dueño ni trait no hay evidencia para
    // angostar: la regla 04Q4 (destino único ⇒ firme) queda intacta.
    if !targets
        .iter()
        .any(|&t| idx.dueno(t).is_some() || idx.impl_traits(t).is_some())
    {
        return None;
    }
    let mut quedan: Vec<SymId> = targets
        .iter()
        .copied()
        .filter(|&t| {
            let por_dueno = match idx.dueno(t) {
                None => true,
                Some(d) => x_ids.contains(&d),
            };
            let por_trait = idx
                .impl_traits(t)
                .is_some_and(|ts| ts.iter().any(|ti| x_ids.contains(ti)));
            por_dueno || por_trait
        })
        .collect();
    // T-RUST-19CI: `modulo::X::m` (the extractor writes the module a `use`
    // brought `X` from) names which `X`: a homonym type in another module
    // (`struct Index` in the caller's crate) is not that `X`, and neither
    // are its methods. Without a module in the path, as before.
    let en_modulo = |id: SymId| -> bool {
        match &modulo_x {
            Some(m) => idx.symmod(id) == Some(m.as_str()),
            None => true,
        }
    };
    if modulo_x.is_some() {
        let del_modulo: Vec<SymId> = quedan.iter().copied().filter(|&t| en_modulo(t)).collect();
        if !del_modulo.is_empty() {
            quedan = del_modulo;
        }
    }
    // Solo cuentan los tipos terminales de la cadena: el propio alias
    // (`Saco`, también símbolo `type`) no es un segundo tipo homónimo.
    let tipos_x: usize = nombres
        .iter()
        .filter(|n| !alias_tipos.por_nombre.contains_key(*n))
        .map(|x| {
            idx.by_name_targets(x, Some("rust"))
                .map(|(_, ids)| {
                    ids.iter()
                        .filter(|&&id| {
                            g.symbols
                                .get(idx.sym_key(id))
                                .is_some_and(|s| s.kind == "type")
                        })
                        .filter(|&&id| en_modulo(id))
                        .count()
                })
                .unwrap_or(0)
        })
        .sum();
    let firme = quedan.len() == 1
        && tipos_x == 1
        && idx.dueno(quedan[0]).is_some_and(|d| x_ids.contains(&d));
    Some((quedan, !firme))
}

/// T-RUST-19EC (4): en un despacho escrito `Tipo::Variante`, el último
/// segmento con forma de variante (PascalCase con minúsculas; las
/// constantes `UNA_CONSTANTE` quedan fuera) y ningún candidato
/// asociado a `Tipo` (dueño exacto o `impl` del trait `Tipo`) no es un
/// método ni un asociado: es la variante, que no es símbolo. El sitio
/// se resuelve por el calificador (`Tipo`), que el extractor emite
/// aparte; este sitio no enlaza a ningún homónimo suelto.
fn variante_sin_asociado(
    idx: &ResolveIndex,
    path: &str,
    name: &str,
    alias: Option<&BTreeMap<String, String>>,
    alias_tipos: &TypeAliasIndex,
    candidatos: &[SymId],
) -> bool {
    if !name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
        return false;
    }
    if !name.chars().any(|c| c.is_ascii_lowercase()) {
        return false;
    }
    let mut segs = path.rsplit("::");
    segs.next();
    let Some(escrito) = segs.next() else {
        return false;
    };
    if escrito.is_empty() || escrito == "Self" {
        return false;
    }
    let nombres =
        duenos_de_ruta(alias_tipos, escrito, alias, modulo_de_ruta(path).as_deref());
    let x_ids: BTreeSet<SymId> = nombres.iter().filter_map(|n| idx.name_id(n)).collect();
    if x_ids.is_empty() {
        return true;
    }
    !candidatos.iter().any(|&t| {
        idx.dueno(t).is_some_and(|d| x_ids.contains(&d))
            || idx
                .impl_traits(t)
                .is_some_and(|ts| ts.iter().any(|ti| x_ids.contains(ti)))
    })
}

/// Resolución Rust acotada por crate (T-RUST-07F): espejo de
/// `extraction/rs.py:_refer_rust`. Un nombre sin calificar resuelve primero
/// al mismo archivo, luego a lo que la ruta calificada o los `use`s del
/// archivo nombran; nunca a un crate que el `Cargo.toml` del llamante no
/// declara (ni como evidencia débil); lo que queda ambiguo cuenta como
/// evidencia débil, nunca arista firme. Una llamada por receptor a un método
/// nativo sin evidencia que angoste el destino no cuenta ni como débil
/// (T-RUST-19AV). La única divergencia deliberada,
/// heredada del 04Q4, es el recorte por local: el despacho por trait/tipo
/// (`despacho_calificado`) tampoco lo sufre.
/// T-RUST-19BE: el segmento dueño en una ruta `…::Tipo::m` (el receptor
/// declarado cuando la ruta la sintetizó el extractor o el grafo).
fn receptor_de_path(path: &str, name: &str) -> Option<String> {
    let mut segs = path.rsplit("::");
    segs.next()?;
    let prev = segs.next()?;
    if prev.is_empty() || prev == name {
        None
    } else {
        Some(prev.to_owned())
    }
}

/// T-RUST-19BE: envuelve la resolución de un sitio para registrarlo
/// también cuando no lleva arista (foto de entrada/salida).
#[allow(clippy::too_many_arguments)]
fn refer_rust(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    line: i64,
    name: &str,
    fuerza: f64,
    lexico: bool,
    path: &str,
    alias: Option<&BTreeMap<String, String>>,
    ctx: &RsCtx,
    uses: &BTreeSet<String>,
    has_glob: bool,
    es_macro: bool,
    origin: &str,
    sintetica: Option<(String, String)>,
    es_llamada: bool,
    alias_tipos: &TypeAliasIndex,
    ruta_escrita: Option<&str>,
) {
    let snap = out.snap_site(idx.owner(rel, line), line, name, lexico, es_llamada);
    refer_rust_inner(
        g,
        idx,
        out,
        rel,
        line,
        name,
        fuerza,
        lexico,
        path,
        alias,
        ctx,
        uses,
        has_glob,
        es_macro,
        origin,
        sintetica.as_ref(),
        alias_tipos,
        ruta_escrita,
    );
    let (res, recv) = if !origin.is_empty() {
        (origin.to_owned(), receptor_de_path(path, name))
    } else if let Some((r, t)) = &sintetica {
        (r.clone(), Some(t.clone()))
    } else {
        ("unresolved".to_owned(), None)
    };
    out.finish_site(snap, &res, recv);
}

#[allow(clippy::too_many_arguments)]
fn refer_rust_inner(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    line: i64,
    name: &str,
    fuerza: f64,
    lexico: bool,
    path: &str,
    alias: Option<&BTreeMap<String, String>>,
    ctx: &RsCtx,
    uses: &BTreeSet<String>,
    has_glob: bool,
    es_macro: bool,
    origin: &str,
    sintetica: Option<&(String, String)>,
    alias_tipos: &TypeAliasIndex,
    ruta_escrita: Option<&str>,
) {
    let mut targets = idx.by_name_targets(name, Some("rust"));
    let mut key: &str = name;
    if targets.is_none() {
        if let Some(real) = alias.and_then(|a| a.get(name)) {
            key = real;
            targets = idx.by_name_targets(real, Some("rust"));
        }
    }
    if targets.is_none() && lexico {
        // T-RUST-19FW: un alias que solo entra por un comodín
        // (`pub use marco::lubrica as engrasa` en el módulo del
        // comodín) no tiene declaraciones con ese nombre: los
        // candidatos son los de la ruta real que el comodín decide.
        let contexto_glob = idx
            .owner(rel, line)
            .and_then(|s| idx.symmod(s))
            .map(str::to_owned)
            .unwrap_or_else(|| reexports::modulo_de_rel(rel).join("::"));
        if let Some(real) = ctx.glob_que_nombra(&contexto_glob, name) {
            let rname = real.rsplit("::").next().unwrap_or(real.as_str());
            if rname != name {
                targets = idx.by_name_targets(rname, Some("rust"));
            }
        }
    }
    let targets = match targets {
        Some((_, t)) if !t.is_empty() => t,
        _ => return,
    };
    // T-RUST-19BY: only a written path (`lexico`): a receiver call's path
    // is synthesized by the extractor and never says where the method is.
    if lexico && ctx.ruta_externa(rel, path) {
        return;
    }
    // T-RUST-19EC (1): una invocación de macro solo se resuelve a una
    // macro; una `fn` homónima nunca es el destino de `nombre!`.
    // T-RUST-19EC (2): una ruta arraigada en un crate del workspace se
    // resuelve en ese crate o en uno que ese crate reexporta: si el símbolo
    // no está ahí en lo analizado, no hay arista al homónimo de otro crate
    // (la regla «destino único ⇒ firme» no rescata al homónimo equivocado).
    // La reexportación vale por `pub use` cuando el llamante está en otro
    // crate, y por cualquier `use` del crate origen cuando el llamante está
    // en él; un crate que no reexporta nada de D no enlaza a D.
    let caller_crate_norm = ctx
        .crate_norm(rel)
        .unwrap_or_default();
    let mut pool: Vec<SymId> = targets.to_vec();
    if es_macro {
        // Solo recorta al candidato que consta no-macro (su fuente era
        // legible): sin fuente legible no hay dato y no se recorta nada.
        pool.retain(|&t| idx.es_macro(t) || !idx.macro_conocido(t));
    }
    // A path written with the root package's library name is looked up in
    // that library, never in the binary or test that wrote it.
    let en_biblioteca = ctx.ruta_en_biblioteca_raiz(path);
    if en_biblioteca.is_some() {
        let en_src = |t: SymId| PaqueteRaiz::es_de_biblioteca(idx.file(t));
        if pool.iter().any(|&t| en_src(t)) {
            pool.retain(|&t| en_src(t));
        } else {
            // Not in the library: it can only re-export another package's.
            pool.retain(|&t| !PaqueteRaiz::contiene(idx.file(t)));
        }
    }
    let path = en_biblioteca.unwrap_or(path);
    if let Some(origen) = ctx.crate_origen(path) {
        pool.retain(|&t| match ctx.crate_norm(idx.file(t)) {
            None => true,
            Some(dn) => {
                dn == origen
                    || if caller_crate_norm == origen {
                        ctx.any_reach.get(&origen).is_some_and(|s| s.contains(dn.as_ref()))
                    } else {
                        ctx.pub_reach.get(&origen).is_some_and(|s| s.contains(dn.as_ref()))
                    }
            }
        });
    }
    if pool.is_empty() {
        return;
    }
    let targets: &[SymId] = &pool;

    // Ruta calificada: los candidatos se angostan a los símbolos que la
    // ruta nombra (módulo + nombre); un solo acierto es el referente.
    let mut qhits: Vec<SymId> = Vec::new();
    let mut qname: &str = name;
    if !path.is_empty() {
        let (qmods, last) = match path.rsplit_once("::") {
            Some((m, l)) => (m, l),
            None => ("", path),
        };
        qname = last;
        for &t in targets {
            let mod_of = idx.symmod(t).unwrap_or("");
            // T-RUST-19EU: vale el módulo de archivo del extractor y el
            // módulo real tras seguir la cadena de `mod`/`#[path]`: una
            // ruta `crate::a::f` acierta contra un módulo `a` cargado por
            // `#[path]` aunque su archivo viva en otra carpeta.
            if (mod_of == qmods || ctx.modulo_real_cuadra(idx, t, qmods))
                && idx.name(t) == qname
            {
                qhits.push(t);
            }
        }
        // T-RUST-19EC retorno: sin acierto exacto, la ruta puede llegar vía
        // un alias/reexport (`facade::shapes::DrawThing`,
        // `crate::raiz::funcion` con `pub(crate) use base::raiz` en la
        // raíz): si ese alias resuelve a un módulo definidor, el acierto
        // contra la ruta real vale como exacto por ruta.
        if qhits.is_empty() {
            if let Some(real) = ctx.alias_de(path, &caller_crate_norm) {
                if let Some((rmods, rname)) = real.rsplit_once("::") {
                    if rname == qname {
                        for &t in targets {
                            if idx.symmod(t) == Some(rmods) && idx.name(t) == rname {
                                qhits.push(t);
                            }
                        }
                    }
                }
            }
        }
        // T-RUST-19EU: sin acierto, una ruta relativa resuelta contra el
        // módulo de archivo del llamante (`super::`/`self::`/hijo) puede
        // nombrar el módulo real de un destino bajo un `#[path]`: se
        // reescribe el prefijo del llamante y se acepta el acierto contra
        // el módulo real del candidato.
        if qhits.is_empty() {
            let candidatos = ctx.modulos_candidato_relativo(idx, rel, line, qmods);
            if !candidatos.is_empty() {
                for &t in targets {
                    if idx.name(t) == qname
                        && ctx
                            .modulo_real_de_simbolo(idx, t)
                            .is_some_and(|m| candidatos.contains(&m))
                    {
                        qhits.push(t);
                    }
                }
            }
        }
    }
    // T-RUST-19EC (5): un símbolo privado no recibe aristas desde otro
    // crate. Exentos: el acierto exacto por ruta (el uso nombra al
    // propio símbolo), las macros (ámbito textual/importado) y los
    // asociados a un dueño o trait (su visibilidad la gobierna el
    // `impl`, no la línea del ítem). Sin crate conocido en algún lado,
    // o sin dato de visibilidad, no se recorta nada.
    let caller_crate = ctx.crate_norm(rel);
    let pool: Vec<SymId> = pool
        .into_iter()
        .filter(|&t| {
            if qhits.contains(&t) || idx.es_macro(t) || !idx.es_privado(t) {
                return true;
            }
            if idx.dueno(t).is_some() || idx.impl_traits(t).is_some() {
                return true;
            }
            match (&caller_crate, ctx.crate_norm(idx.file(t))) {
                (Some(a), Some(b)) => *a == b,
                _ => true,
            }
        })
        .collect();
    // `f()` y `modulo::f()` llaman a una función; un método se llama por su
    // tipo o su receptor. Habiendo una función `f`, los métodos sobran. Dentro
    // de una macro (`fuerza < 1`) solo se ve la palabra, y puede ser `x.f()`.
    let mut pool = pool;
    if lexico
        && fuerza >= 1.0
        && !es_macro
        && !despacho_calificado(path, name)
        && pool.iter().any(|&t| es_funcion_libre(g, idx, t))
    {
        // Una función escrita dentro de un método lleva su dueño, y no es uno.
        let interna = idx.interna(rel, line, &pool);
        let es_metodo = |t: SymId| {
            Some(t) != interna && (idx.dueno(t).is_some() || idx.impl_traits(t).is_some())
        };
        pool.retain(|&t| !es_metodo(t));
        qhits.retain(|&t| !es_metodo(t));
    }
    if pool.is_empty() {
        return;
    }
    let targets: &[SymId] = &pool;

    let source = idx.owner(rel, line);
    // Una ruta por módulo absoluta (`super::`/`self::`/`crate::`, ya
    // resuelta) no la sombrea ningún local; el despacho por trait/tipo
    // tampoco (04Q4). El nombre pelado o vía `use` sí paga el chequeo.
    let module_absolute = !qhits.is_empty()
        && qname == name
        && (path.contains("::") || en_biblioteca.is_some());
    // T-RUST-19EU (2): el recorte por locales solo descarta nombres
    // sueltos. Una ruta escrita de dos o más segmentos (`crate::a::f`,
    // `a::f`, `Tipo::f`) nombra un símbolo, no la variable, aunque no se
    // haya podido resolver a un acierto por ruta: sin acierto ya no lo
    // tapaba el local homónimo del llamante. La única ruta calificada que
    // sigue pagando el recorte es la que el extractor sintetiza para un
    // nombre pelado del mismo archivo (`<módulo del llamante>::<nombre>`
    // sin acierto): el extractor además deja pelados los pelados que la
    // función liga, así que ni esa ni la vía `use` resucitan por acá.
    let modulo_llamante = source.and_then(|s| idx.symmod(s)).unwrap_or("");
    // La ruta que el extractor sintetiza para un pelado del mismo archivo
    // es `<módulo del llamante>::<nombre>`; sin módulo conocido en los
    // hechos, el último segmento de esa ruta es el nombre del archivo
    // llamante (el candado de `trait_dispatch` arma los hechos a mano así).
    let pelada_sintetizada = path.contains("::")
        && ((!modulo_llamante.is_empty() && path == format!("{modulo_llamante}::{name}"))
            || (modulo_llamante.is_empty()
                && path.rsplit_once("::").is_some_and(|(m, _)| {
                    let archivo = rel.rsplit('/').next().unwrap_or(rel);
                    let tallo = archivo.strip_suffix(".rs").unwrap_or(archivo);
                    !tallo.is_empty() && m == tallo
                })));
    let ruta_escrita_calificada =
        path.contains("::") && qname == name && !pelada_sintetizada;
    if !module_absolute
        && !ruta_escrita_calificada
        && !despacho_calificado(path, name)
    {
        if lexico {
            if let Some(src) = source {
                if idx.locales(src).is_some_and(|bound| bound.contains(name)) {
                    return;
                }
            }
        }
    }

    // T-RUST-19FW: lo que un comodín del módulo llamante trae se
    // resuelve aquí, una sola vez por sitio y con la misma tabla que
    // consulta el receptor: para un nombre pelado, los candidatos de
    // su ruta real; para `Tipo::fn` escrito con el tipo pelado, los
    // métodos de ese único tipo. El nombre de un método por receptor
    // (`x.m()`, no léxico) nunca entra por comodín: solo el tipo de
    // `x`, que resuelve el receptor. Sin aciertos manda la regla de
    // siempre.
    let mut qhits_glob: Vec<SymId> = Vec::new();
    if qhits.is_empty() && lexico {
        let contexto_glob = source
            .and_then(|s| idx.symmod(s))
            .map(str::to_owned)
            .unwrap_or_else(|| reexports::modulo_de_rel(rel).join("::"));
        let partes_ruta: Vec<&str> = path.split("::").collect();
        let es_tipo_fn = partes_ruta.len() == 2
            && partes_ruta[1] == name
            && is_ident(partes_ruta[0])
            && !matches!(partes_ruta[0], "Self" | "self" | "super" | "crate");
        if es_tipo_fn {
            if let Some(real) = ctx.glob_que_nombra(&contexto_glob, partes_ruta[0]) {
                let (tmod, tname) = match real.rsplit_once("::") {
                    Some((m, l)) => (m, l),
                    None => ("", real.as_str()),
                };
                let tipos: Vec<SymId> = idx
                    .by_name_targets(tname, Some("rust"))
                    .map(|(_, ids)| {
                        ids.iter()
                            .copied()
                            .filter(|&t| {
                                g.symbols[idx.sym_key(t)].kind == "type"
                                    && idx.symmod(t).unwrap_or("") == tmod
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if tipos.len() == 1 {
                    if let Some(tipo_id) = idx.name_id(tname) {
                        let mut metodos: Vec<SymId> = targets
                            .iter()
                            .copied()
                            .filter(|&t| idx.dueno(t) == Some(tipo_id))
                            .collect();
                        let en_mod: Vec<SymId> = metodos
                            .iter()
                            .copied()
                            .filter(|&t| idx.symmod(t).unwrap_or("") == tmod)
                            .collect();
                        if !en_mod.is_empty() {
                            metodos = en_mod;
                        }
                        qhits_glob = metodos;
                    }
                }
            }
        } else if !despacho_calificado(path, name)
            && (path.is_empty() || path == name || pelada_sintetizada)
            && !uses.contains(name)
        {
            if let Some(real) = ctx.glob_que_nombra(&contexto_glob, name) {
                let (rmods, rname) = match real.rsplit_once("::") {
                    Some((m, l)) => (m, l),
                    None => ("", real.as_str()),
                };
                let mut hits: Vec<SymId> = Vec::new();
                for buscado in [name, rname] {
                    if let Some((_, ids)) = idx.by_name_targets(buscado, Some("rust")) {
                        hits.extend(ids.iter().copied().filter(|&t| {
                            idx.symmod(t).unwrap_or("") == rmods && idx.name(t) == rname
                        }));
                    }
                }
                hits.sort_unstable();
                hits.dedup();
                hits.retain(|&t| {
                    targets.contains(&t)
                        || (rname != name && ctx.crate_ok(rel, idx.file(t)))
                });
                if es_macro {
                    hits.retain(|&t| idx.es_macro(t) || !idx.macro_conocido(t));
                }
                qhits_glob = hits;
            }
        }
    }
    let qhits_vigentes: &[SymId] =
        if qhits.is_empty() && !qhits_glob.is_empty() { &qhits_glob } else { &qhits };

    // Despacho por trait sin destino resuelto por módulo (T-RUST-16C): el
    // sitio `Trait::método` (o `Tipo::método`) llega de un receptor `dyn`,
    // un genérico acotado o una llamada calificada, y el receptor concreto
    // no se conoce. Todo candidato con ese nombre es un `impl` posible del
    // método: ni la declaración del trait en el archivo del llamante (el
    // homónimo del mismo archivo) ni el filtro de crate (el despacho `dyn`
    // invierte la dirección de dependencia: el trait vive donde se llama y
    // el impl en el crate que depende de él) pueden quedarse con el sitio.
    // Sin destino único la evidencia es débil, nunca firme; un método que
    // nadie despacha no recibe sitio y sigue como estaba.
    // T-RUST-19CO: el reparto de siempre del sitio, aparte, para que el
    // angostado por tipo declarado no pierda lo que esa rama ya decidía
    // (`None` = el sitio no lleva arista).
    let base: Option<(Vec<SymId>, bool, Vec<SymId>)> =
        reparto_base(idx, rel, name, targets, qhits_vigentes, ctx, uses, key, has_glob, lexico);
    // T-RUST-19BE: etiqueta del punto de decisión. Nace acá, con la rama
    // que decide; el respaldo es el reparto por nombre.
    let mut resolution = "by-name-only".to_owned();
    let receiver_type: Option<String> = sintetica
        .as_ref()
        .map(|(_, t)| t.clone())
        .or_else(|| {
            if lexico {
                None
            } else {
                receptor_de_path(path, name)
            }
        });
    let res_por_tipo = |origin: &str| -> String {
        if !origin.is_empty() {
            origin.to_owned()
        } else if let Some((r, _)) = sintetica {
            r.clone()
        } else {
            "qualified-path".to_owned()
        }
    };
    let (chosen, weak_only, extra): (Vec<SymId>, bool, Vec<SymId>) =
        if despacho_calificado(path, name) && qhits_vigentes.is_empty() {
            // T-RUST-19BF: `X::m` escrito despacha por el dueño exacto del
            // `impl` (o por el trait `X`), no entre todos los homónimos de
            // `m`. Una llamada por receptor (`obj.m()`, `lexico=false`) no
            // califica: su `path` lo sintetiza el extractor desde el trait
            // del receptor y no es un tipo escrito, así que conserva la
            // regla del 16C (todos los homónimos, débil). Sin candidatos
            // (tipo externo) no hay arista; sin dueño conocido se mantiene
            // la evidencia débil de antes.
            //
            // T-RUST-19CO: la excepción es la ruta que el extractor
            // sintetiza desde el TIPO DECLARADO de un local o parámetro
            // (`ix.snapshot()` con `ix: &Store` → `Store::snapshot`): ahí
            // sí hay un dueño concreto y angosta igual que una ruta
            // escrita. El sitio sigue sin ser léxico (04Q4): no paga el
            // recorte por locales.
            let angostado = if lexico {
                angostar_despacho_calificado(
                    g, idx, source, path, alias, alias_tipos, targets,
                )
            } else {
                None
            };
            match angostado {
                Some((quedan, debil)) => {
                    if quedan.is_empty() {
                        return;
                    }
                    if variante_sin_asociado(
                        idx, path, name, alias, alias_tipos, &quedan,
                    ) {
                        return;
                    }
                    resolution = "qualified-path".to_owned();
                    (quedan, debil, Vec::new())
                }
                None if !lexico && ruta_de_tipo_concreto(g, path, alias, alias_tipos) => {
                    // 19CO: el tipo sale del receptor declarado, no de una ruta
                    // escrita. Un solo candidato es firme aunque el nombre del
                    // tipo se repita (solo ese dueño tiene `m`). Si no, manda el
                    // reparto de siempre: no se pierde una arista que ya era
                    // firme, y si no había firme el conjunto angostado (más
                    // chico) baja el débil; vacío = ningún `m` es del tipo.
                    // 19DK: si la ruta viene de `self` y ningún `impl` de su
                    // tipo define `m`, se conserva el reparto de siempre.
                    match angostar_despacho_calificado(
                        g, idx, source, path, alias, alias_tipos, targets,
                    ) {
                        // 19DK: `self.m()` dentro de `impl T`. Si `T` es único
                        // (`!debil`) el impl de `m` puede estar en otro archivo
                        // y sigue firme. Si hay homónimos, solo el candidato
                        // del mismo módulo que la llamada es ese `T`; cuando no
                        // se puede distinguir se conserva el reparto de la
                        // base como evidencia débil, nunca una arista firme al
                        // homónimo.
                        Some((quedan, debil))
                            if !quedan.is_empty() && ruta_de_self(idx, source, path) =>
                        {
                            let propios: Vec<SymId> = if debil {
                                let src = source.expect("ruta_de_self exige source");
                                quedan
                                    .iter()
                                    .copied()
                                    .filter(|&c| mismo_modulo(idx, src, c))
                                    .collect()
                            } else {
                                quedan
                            };
                            if propios.len() == 1 {
                                resolution = "self".to_owned();
                                (propios, false, Vec::new())
                            } else {
                                match base {
                                    Some((elegidos, _, resto)) => {
                                        let mut todos = elegidos;
                                        todos.extend(resto);
                                        todos.sort_unstable();
                                        todos.dedup();
                                        (todos, true, Vec::new())
                                    }
                                    None => return,
                                }
                            }
                        }
                        Some((quedan, _)) if quedan.len() == 1 => {
                            resolution = res_por_tipo(origin);
                            (quedan, false, Vec::new())
                        }
                        Some((quedan, _)) => match base {
                            Some((elegidos, false, resto)) => (elegidos, false, resto),
                            Some(reparto) if quedan.is_empty() && ruta_de_self(idx, source, path) => {
                                reparto
                            }
                            Some(_) if quedan.is_empty() => return,
                            Some((elegidos, _, _)) if quedan.len() < elegidos.len() => {
                                resolution = res_por_tipo(origin);
                                (quedan, true, Vec::new())
                            }
                            Some(reparto) => reparto,
                            None => return,
                        },
                        None => match base {
                            Some(reparto) => reparto,
                            None => return,
                        },
                    }
                }
                None => {
                    if lexico
                        && variante_sin_asociado(idx, path, name, alias, alias_tipos, targets)
                    {
                        return;
                    }
                    resolution = if !origin.is_empty() {
                        origin.to_owned()
                    } else if let Some((r, _)) = sintetica {
                        r.clone()
                    } else if lexico {
                        "qualified-path".to_owned()
                    } else {
                        "by-name-only".to_owned()
                    };
                    // T-RUST-19EP: una llamada por receptor cuya ruta la
                    // sintetizó el extractor desde el tipo del receptor
                    // (`String::as_bytes`, `HashSet::contains`) nunca pasa
                    // por `reparto_base` —ni su filtro de crate ni su
                    // descarte de método nativo sin evidencia— y el
                    // reparto pelado de abajo la dejaba firme al único
                    // homónimo propio cuando el tipo del receptor no es
                    // dueño de ningún método conocido (`ruta_de_tipo_concreto`
                    // falso). El angostado por dueño sí sabe juzgarla:
                    // si ningún candidato es del tipo `X` ni implementa
                    // el trait `X`, el receptor no llama a ningún método
                    // propio y el sitio no lleva arista; si quedan los
                    // del tipo/trait, el reparto se angosta a ellos.
                    // Sin dueño ni trait en ningún candidato no hay
                    // evidencia para angostar (despacho por trait propio
                    // sin `impl` visible, 19AV): queda el reparto, pero
                    // un nombre nativo sobre un tipo que no es del
                    // proyecto nunca es firme. El dueño escrito puede ser
                    // un alias de tipo del crate (`Saco` por `Bolsa`): el
                    // angostado sigue la cadena de alias (retorno 19EP).
                    if !lexico {
                        match angostar_despacho_calificado(
                            g, idx, source, path, alias, alias_tipos, targets,
                        ) {
                            Some((quedan, _)) if quedan.is_empty() => return,
                            Some((quedan, _)) => {
                                resolution = res_por_tipo(origin);
                                let debil = !(quedan.len() == 1 && targets.len() == 1);
                                (quedan, debil, Vec::new())
                            }
                            None => {
                                let nativo_sin_tipo_propio = (is_builtin_method(name)
                                    || es_metodo_std_rust(name))
                                    && !tipo_de_ruta_es_del_proyecto(idx, path, alias, alias_tipos);
                                (
                                    targets.to_vec(),
                                    targets.len() > 1 || nativo_sin_tipo_propio,
                                    Vec::new(),
                                )
                            }
                        }
                    } else {
                        (targets.to_vec(), targets.len() > 1, Vec::new())
                    }
                }
            }
        } else {
            match base {
                Some(reparto) => {
                    if !qhits_vigentes.is_empty() {
                        resolution = "qualified-path".to_owned();
                    }
                    reparto
                }
                None => return,
            }
        };
    // Una llamada por receptor (`x.m()`, la única con `lexico=false`) nunca
    // invoca a una función libre: que `m` sea el único homónimo del proyecto
    // no la prueba, el método es de un tipo que no se ve (`conn.execute()`
    // sobre un tipo de otro crate). Queda la evidencia débil, porque un
    // método generado por macro tampoco trae dueño. La función de un `trait`
    // tampoco lo trae, pero está dentro de él y conserva su arista firme.
    let libre_por_receptor =
        !lexico && !es_macro && matches!(chosen[..], [c] if es_funcion_libre(g, idx, c));
    if libre_por_receptor {
        resolution = "by-name-only".to_owned();
    }
    let weak_only = weak_only || libre_por_receptor;
    let unambiguous = idx.one_destination(&chosen) && !weak_only;
    let cuota = fuerza / chosen.len() as f64;
    let cuota_extra = fuerza / (chosen.len() + extra.len().max(1)) as f64;
    let metodo_nativo = !lexico && is_builtin_method(name);
    // T-RUST-19BE (rework ronda 1): `by-name-only` labels the weak
    // distribution among homonyms; a single firm destination cannot
    // carry it (it contradicted `strong`). The honest label is
    // `unique-name` when the name has a single definition (the PO's
    // round-1 rule), `same-file` when the same-file homonym won among
    // several definitions, and `unique-name` for the remaining single
    // firm destination (the one candidate in scope).
    if resolution == "by-name-only" && unambiguous && !metodo_nativo {
        let mismo_archivo = matches!(chosen.first(), Some(&t) if idx.file(t) == rel);
        resolution = if mismo_archivo && targets.len() > 1 {
            "same-file".to_owned()
        } else {
            "unique-name".to_owned()
        };
    }
    // T-RUST-19GB enmienda 1: la ruta escrita (o la del `use` que el
    // extractor guardó) es la prueba cuando la decisión fue por la
    // ruta calificada o por el despacho asociado `Tipo::m` — este
    // último sale `annotation` con tipo `Tipo` penúltimo y no tiene
    // receptor: decir "receiver is" ahí sería falso. La ruta que el
    // extractor sintetiza para un nombre pelado del mismo archivo
    // (`pelada_sintetizada`) no está escrita en ningún lado: sin
    // prueba, y la frase cae a su respaldo.
    let prueba = if lexico
        && !pelada_sintetizada
        && matches!(resolution.as_str(), "qualified-path" | "annotation")
    {
        ruta_escrita
            .filter(|r| r.contains("::") && !r.contains('|'))
            .map(|r| format!("path|{r}"))
    } else {
        prueba_sin_receptor(lexico)
    };
    out.begin_site(name, &resolution, receiver_type.clone(), prueba, false);
    out.emit_symbol_edges(
        source,
        rel,
        line,
        &chosen,
        &extra,
        cuota,
        cuota_extra,
        unambiguous,
        metodo_nativo,
    );
    // T-RUST-19EC retorno: una ruta `$crate::…::nombre` escrita en el cuerpo
    // de la macro invocada es un uso de ese símbolo en este sitio (la
    // expansión corre acá). El extractor ya lo emite cuando macro e
    // invocación comparten archivo; este sitio llega por `macro_uses`
    // (otro archivo, mismo u otro crate). La ruta guardada va tal como
    // está tras `$crate::`; acá se arraiga contra el crate definidor de
    // la macro: con crate conocido (`crates/<dir>/…`) el módulo del
    // candidato lleva ese prefijo y se le quita antes de comparar; en un
    // proyecto de un solo crate (`src/…`) no hay prefijo y la comparación
    // es directa — anteponer el primer segmento del módulo de la macro
    // duplicaba un nivel y la ruta nunca acertaba. Acierto exacto por
    // módulo ⇒ firme; solo nombre en el mismo crate ⇒ débil.
    if es_macro {
        for &m in &chosen {
            let macro_crate = ctx.crate_norm(idx.file(m));
            for ruta in idx.macro_crate_paths(m).to_vec() {
                // Sin `::` la ruta es un nombre de la raíz del crate definidor.
                let (rmods, rname) = match ruta.rsplit_once("::") {
                    Some((m, l)) => (m, l),
                    None => ("", ruta.as_str()),
                };
                // T-RUST-19EQ (B): además del método (último segmento), si
                // el penúltimo nombra un tipo o trait en mayúscula
                // (`$crate::error::Limpia::limpia(…)` dentro de una
                // repetición `$(…)`) su calificador también es uso de esa
                // ruta en este sitio — el mismo criterio `qualifier_of` del
                // extractor para el caso mismo-archivo —; sin esto el
                // método vivía y el trait salía DEAD_CANDIDATE. Un
                // penúltimo en minúscula es un módulo: no suma nada.
                let mut buscados: Vec<(&str, &str)> = vec![(rmods, rname)];
                if let Some((qmods, qname)) = rmods.rsplit_once("::") {
                    if qname.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                        buscados.push((qmods, qname));
                    }
                }
                for (mods_buscados, nombre_buscado) in buscados {
                    let Some((_, candidatos)) =
                        idx.by_name_targets(nombre_buscado, Some("rust"))
                    else {
                        continue;
                    };
                    let exactos: Vec<SymId> = candidatos
                        .iter()
                        .copied()
                        .filter(|&t| {
                            let modu = idx.symmod(t).unwrap_or("");
                            let base = match &macro_crate {
                                Some(c) if modu == c.as_ref() => "",
                                Some(c) => modu
                                    .strip_prefix(c.as_ref())
                                    .and_then(|r| r.strip_prefix("::"))
                                    .unwrap_or(modu),
                                None => modu,
                            };
                            base == mods_buscados
                        })
                        .collect();
                    if !exactos.is_empty() {
                        let cuota2 = fuerza / exactos.len() as f64;
                        let uni2 = exactos.len() == 1;
                        out.begin_site(name, "qualified-path", None, None, false);
                        out.emit_symbol_edges(
                            source, rel, line, &exactos, &[], cuota2, cuota2, uni2, false,
                        );
                        continue;
                    }
                    let mismos: Vec<SymId> = candidatos
                        .iter()
                        .copied()
                        .filter(|&t| {
                            // Sin crate conocido en ambos lados es el mismo
                            // crate (proyecto de un solo crate): vale débil.
                            let tc = ctx.crate_norm(idx.file(t));
                            match (&macro_crate, &tc) {
                                (Some(mc), Some(tc)) => mc == tc,
                                (None, None) => true,
                                _ => false,
                            }
                        })
                        .collect();
                    if !mismos.is_empty() {
                        let cuota2 = fuerza / mismos.len() as f64;
                        out.begin_site(name, "by-name-only", None, None, false);
                        out.emit_symbol_edges(
                            source, rel, line, &mismos, &[], cuota2, cuota2, false, false,
                        );
                    }
                }
            }
            // T-RUST-19EG: las llamadas peladas del cuerpo invocado
            // cruzan a este sitio y resuelven acá como cualquier nombre
            // pelado escrito en el archivo que invoca (la cascada de
            // siempre, con su recorte por locales): la expansión corre
            // en la invocación, no en la definición. Sin invocación no
            // hay expansión — este bloque solo corre para sitios de
            // invocación de macro ya resueltos.
            for llamada in idx.macro_bare_calls(m).to_vec() {
                refer_rust(
                    g, idx, out, rel, line, &llamada, fuerza, true, "", alias, ctx, uses,
                    has_glob, false, "", None, true, alias_tipos, None,
                );
            }
        }
    }
}

/// T-RUST-19CO: el reparto de siempre para un sitio: filtra por crate,
/// prefiere el homónimo del mismo archivo (firme) y suma el resto como
/// débil, o reparte todo como débil. `None` = el sitio no lleva arista
/// (crate no declarado, o método nativo sin evidencia, T-RUST-19AV).
#[allow(clippy::too_many_arguments)]
fn reparto_base(
    idx: &ResolveIndex,
    rel: &str,
    name: &str,
    targets: &[SymId],
    qhits: &[SymId],
    ctx: &RsCtx,
    uses: &BTreeSet<String>,
    key: &str,
    has_glob: bool,
    lexico: bool,
) -> Option<(Vec<SymId>, bool, Vec<SymId>)> {
    let pool: &[SymId] = if qhits.is_empty() { targets } else { qhits };
    let allowed: Vec<SymId> = pool
        .iter()
        .copied()
        .filter(|&t| ctx.crate_ok(rel, idx.file(t)))
        .collect();
    if allowed.is_empty() {
        return None; // un crate que el llamante nunca declaró
    }
    let same: Vec<SymId> = allowed
        .iter()
        .copied()
        .filter(|&t| idx.file(t) == rel)
        .collect();
    // T-RUST-19AV: una llamada por receptor a un método nativo
    // (`v.push(..)`, `p.is_dir()`) sin tipo conocido no prueba que
    // los homónimos del repo sean ese método. Sin ruta calificada
    // con acierto, sin `use` del nombre, sin glob y sin homónimo en
    // el mismo archivo no se reparte ni una arista: antes se creaba
    // la débil y cualquier `Vec::push` mantenía vivo a un `fn push`
    // que nadie llama. `is_builtin_method` cubre la fila Python y
    // `es_metodo_std_rust` los métodos de std/core/alloc de Rust.
    // A project glob (`use crate::m::*`, `use super::*`) keeps
    // the call, as WEAK evidence only (the branch below): `x.m()`
    // goes by the receiver's type, so the glob never makes it
    // firm (T-RUST-19CF), but dropping it left a project type's
    // own `insert`/`keys`/`pop` with no edge at all, read as dead.
    let nativo_sin_evidencia = !lexico
        && (is_builtin_method(name) || es_metodo_std_rust(name))
        && qhits.is_empty()
        && same.is_empty()
        && !uses.contains(key)
        && !has_glob;
    if nativo_sin_evidencia {
        return None;
    }
    if !same.is_empty() && !lexico && allowed.len() > 1 {
        // `x.m()` va por el tipo de `x`. Si no se conoce y hay varios `m`,
        // estar en este archivo no lo decide: quedan todos, en duda.
        Some((allowed, true, Vec::new()))
    } else if !same.is_empty() {
        Some((same, false, Vec::new()))
    } else if idx.one_destination(qhits) {
        Some((qhits.to_vec(), false, Vec::new()))
    } else if uses.contains(key) || has_glob {
        // T-RUST-19CF: a `use` or glob proves a name is in scope,
        // which settles a plain call `f()`; a receiver call
        // (`x.f()`, `lexico=false`) goes by the receiver's type,
        // so the name in scope is weak evidence there.
        Some((allowed, !lexico, Vec::new()))
    } else {
        Some((allowed, true, Vec::new()))
    }
}

/// Extensiones que el sondeo de `import()` prueba, en orden: las de la fila
/// TypeScript (`TYPESCRIPT_EXTENSIONS` en `mcview-extract`), más el `index.*`
/// de directorio. T-RUST-19FS (punto 1): las de JavaScript van después de
/// las de TypeScript, así un `./x` sin extensión prefiere `x.ts` a `x.js`.
const TS_SONDEO_EXTS: &[&str] = &[".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];

/// Sufijos compilados → extensiones fuente (T-RUST-19N): la convención ESM
/// de TS importa al vecino con su extensión de salida (`./x.js` vive en
/// `./x.ts`, `./x.mjs` en `./x.mts`). T-RUST-19FS (trampa): `./x.js`
/// escrito en TypeScript sigue yendo a `./x.ts` cuando existe, así que
/// estas candidatas mandan sobre el nombre exacto; sin ellas en el árbol,
/// el `x.js` real sigue siendo el destino.
fn candidatos_compilados(unido: &str) -> Vec<String> {
    const MAPEO: &[(&str, &[&str])] = &[
        (".js", &[".ts", ".tsx"]),
        (".jsx", &[".tsx", ".ts"]),
        (".mjs", &[".mts", ".ts"]),
        (".cjs", &[".cts", ".ts"]),
    ];
    for (suf, exts) in MAPEO {
        if let Some(base) = unido.strip_suffix(suf) {
            return exts.iter().map(|e| format!("{base}{e}")).collect();
        }
    }
    Vec::new()
}

/// Resuelve un literal relativo de `import()` contra el directorio del
/// llamante (`csv/index.ts` + `./View` → `csv/View.tsx`): normalización
/// léxica de `.`/`..` y sondeo de extensiones e `index.*` sobre los archivos
/// conocidos. Sin acierto no hay arista (fail-closed).
fn resolver_ts_relativo(
    llamante: &str,
    literal: &str,
    archivos: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    sondear_ts(&unir_rel(dir_de(llamante), literal), archivos)
}

/// Arma un [`TsConf`] desde el JSON ya parseado de un tsconfig/jsconfig
/// (T-RUST-19FE): `extends` vale como string o como lista (TS 5), y los
/// elementos que no son strings no cuentan.
fn ts_conf_de(v: &serde_json::Value) -> TsConf {
    let co = v.get("compilerOptions");
    let base_url = co
        .and_then(|c| c.get("baseUrl"))
        .and_then(|b| b.as_str())
        .map(|s| s.to_owned());
    let paths = co
        .and_then(|c| c.get("paths"))
        .and_then(|p| p.as_object())
        .map(|o| {
            o.iter()
                .map(|(k, val)| {
                    let substs = val
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_owned()))
                                .collect()
                        })
                        .unwrap_or_default();
                    (k.clone(), substs)
                })
                .collect::<Vec<_>>()
        });
    let extends = match v.get("extends") {
        Some(serde_json::Value::String(s)) => vec![s.clone()],
        Some(serde_json::Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.to_owned()))
            .collect(),
        _ => Vec::new(),
    };
    TsConf {
        base_url,
        paths,
        extends,
    }
}

/// El aviso de un tsconfig/jsconfig que existe pero no se puede leer
/// (T-RUST-19FE): una vez por archivo y proceso (la clave es la ruta
/// completa: un servidor largo puede servir más de un proyecto), por la
/// vía habitual de avisos (`mcview: warning: …` a stderr, como `[seams]`).
fn avisar_tsconfig_ilegible(rel_conf: &str, ruta: &std::path::Path) {
    use std::sync::{Mutex, OnceLock};
    static AVISADOS: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
    let avisados = AVISADOS.get_or_init(|| Mutex::new(BTreeSet::new()));
    let clave = ruta.to_string_lossy().into_owned();
    let primero = match avisados.lock() {
        Ok(mut set) => set.insert(clave),
        Err(_) => true,
    };
    if primero {
        eprintln!(
            "mcview: warning: {} could not be read, so its aliases were not applied",
            mcview_facts::display(rel_conf)
        );
    }
}

/// Un `tsconfig.json`/`jsconfig.json` ya parseado (T-RUST-19B): solo lo que
/// la resolución necesita. Todo opcional: un tsconfig sin
/// `compilerOptions` igual aporta su `extends`.
type TsPathsRaw = Vec<(String, Vec<String>)>;

#[derive(Debug, Clone, Default)]
struct TsConf {
    base_url: Option<String>,
    paths: Option<TsPathsRaw>,
    /// `extends` tal como lo escribe TypeScript: un string o una lista
    /// (TS 5). En la lista manda el último que define cada campo.
    extends: Vec<String>,
}

/// Configuración efectiva de ts/jsconfig para un llamante (T-RUST-19B):
/// el dir (relativo a root, `""` = root) contra el que resuelven los
/// substitutos y los patrones `paths` en orden, ya partidos en
/// (prefijo, sufijo, tiene `*`, substituciones).
#[derive(Debug, Clone, Default)]
struct TsEfectiva {
    base: String,
    patrones: Vec<(String, String, bool, Vec<String>)>,
}

/// Contexto de resolución TS con tsconfig/jsconfig (T-RUST-19B): espejo de
/// `RsCtx`, pero perezoso con memo — el tsconfig aplicable al llamante es
/// el más cercano subiendo desde su archivo, cortando en la raíz del
/// paquete (`package.json`); la cadena `extends` se sigue con tope y sin
/// ciclos. Sin tsconfig aplicable no hay nada que resolver (fail-open,
/// igual que hoy).
///
/// T-RUST-19FH: la búsqueda sube desde la raíz medida hasta la carpeta
/// del `mcview.toml` (`tope`), nunca más allá; sin toml el tope es la
/// propia raíz. Por dentro todo se maneja en coordenadas relativas al
/// tope («espacio») y solo al sondar contra los archivos conocidos se
/// traduce de vuelta a la raíz medida: nada de fuera de ella entra al
/// grafo.
#[derive(Debug, Clone, Default)]
struct TsCtx {
    /// Techo físico de la búsqueda: la carpeta del `mcview.toml` cuando
    /// la raíz medida vive dentro de ella; si no, la raíz misma.
    tope: std::path::PathBuf,
    /// Prefijo de la raíz medida dentro del espacio del tope (`""` = la
    /// raíz ES el tope; `"src"` si `root = "src"` bajo el toml).
    prefijo: String,
    aplicable: BTreeMap<String, Option<String>>,
    archivos: BTreeMap<String, Option<TsConf>>,
    /// T-RUST-19AP: memo del `package.json` de ámbito (el ancestro más
    /// cercano con `package.json`) y de sus `imports` ya parseados.
    paquete: BTreeMap<String, Option<String>>,
    importaciones: BTreeMap<String, Option<PaqueteImports>>,
    /// dir → configuración efectiva ya armada (T-OPT-03): depende solo del
    /// dir del llamante, no del archivo.
    efectivas: BTreeMap<String, Option<Rc<TsEfectiva>>>,
    /// dir → especificador → archivo resuelto (T-OPT-03): el mismo import
    /// repetido en miles de archivos se resuelve una vez.
    resoluciones: BTreeMap<String, BTreeMap<String, Option<String>>>,
    /// T-RUST-19FN (devolución 1): memo por (dir del llamante,
    /// especificador, nombre importado) de la resolución consciente
    /// del nombre: el mismo especificador puede valer un archivo u
    /// otro según el nombre, así que la clave suma el nombre a la de
    /// `resoluciones`.
    resoluciones_nombre: BTreeMap<(String, String, String), Option<String>>,
    /// T-RUST-19FN (devolución 1): (especificador, nombre) cuya
    /// elección de candidata compilada está en curso en esta
    /// pila; una reentrada por una cadena de reexportes cíclica cae
    /// a la elección sin nombre en vez de repetirse.
    filtrando_19fn: BTreeSet<(String, String)>,
    /// T-RUST-19FN (devolución 1): archivo → nombres de constantes de
    /// módulo exportados en él (las `exports` de sus tablas de hechos:
    /// una constante que no es función no es símbolo ni entra en
    /// `named_exports`, pero sí puede ser el nombre importado).
    /// Devolución 2: una constante exportada solo como `default`
    /// siembra además la marca `default`.
    const_exports_19fn: BTreeMap<String, BTreeSet<String>>,
    /// T-RUST-19FA: memo por `package.json` (rel al tope) de los nombres
    /// de dependencia declarados con versión no local (sin
    /// `workspace:`/`file:`/`link:`/`portal:`) en alguno de los cuatro
    /// campos de dependencias. `None`: manifiesto ausente, ilegible o
    /// inválido (como hoy: sin certeza, sin fallar).
    declaradas: BTreeMap<String, Option<BTreeSet<String>>>,
    /// T-RUST-19FA: nombres de todos los `package.json` del proyecto
    /// (escaneo del disco bajo el tope la primera vez que hace falta):
    /// un paquete con nombre propio nunca es externo.
    nombres_paquetes: Option<std::rc::Rc<BTreeSet<String>>>,
    /// T-RUST-19FA: memo (dir del llamante, paquete) → externo cierto.
    externos: BTreeMap<(String, String, bool), bool>,
    /// T-RUST-19FJ: paquetes propios del proyecto por `name` (escaneo
    /// del disco bajo el tope, una vez por construcción), con las
    /// entradas declaradas listas para sondar. Dos `package.json` con
    /// el mismo `name` conviven en la lista y la resolución queda
    /// ambigua (sin destino).
    paquetes: Option<std::rc::Rc<BTreeMap<String, Vec<PaquetePropio>>>>,
    /// T-RUST-19FN: índice de colas de fuente por carpeta `src/` del
    /// paquete (coordenadas de raíz): cola sin extensión → archivos
    /// cuyo `src/`-relativo termina en esa cola, una vez por
    /// construcción y por paquete (los de prueba fuera).
    colas_src: BTreeMap<String, Rc<BTreeMap<String, Vec<String>>>>,
    /// T-RUST-19FJ: archivo → importado → destinos ya seguidos por la
    /// cadena de reexportes ([`destinos_por_cadena`]). Los símbolos y los
    /// reexportes no cambian mientras se resuelve, y un barril grande se
    /// consulta una vez por sitio que lo usa.
    cadenas: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// T-RUST-19FK: (archivo, nombre) → el nombre lo define un símbolo
    /// de nivel superior en ese archivo o en algún archivo alcanzado
    /// siguiendo sus reexportaciones ([`nombre_definido_en_cadena`]).
    definidos: BTreeMap<(String, String), bool>,
}

/// T-RUST-19FJ: un `package.json` propio del proyecto, ya destilado a lo
/// que la resolución sondaría: su carpeta (en el espacio del tope) y las
/// entradas crudas (relativas a esa carpeta, tal como las declara).
#[derive(Debug, Clone)]
struct PaquetePropio {
    dir: String,
    principal: Vec<String>,
    subrutas: Vec<(String, Vec<String>)>,
}

/// T-RUST-19AP: los `imports` (`#…`) de un `package.json` ya parseados —
/// el dir del paquete más los patrones en (prefijo, sufijo, con `*`,
/// destinos en orden de condición). Solo lo que la resolución necesita.
#[derive(Debug, Clone, Default)]
struct PaqueteImports {
    base: String,
    patrones: Vec<(String, String, bool, Vec<String>)>,
}

/// Prioridad de condiciones de un destino `imports` (T-RUST-19AP): la que
/// apunta a fuente primero (`source`, luego tipos y las de Node), `default`
/// al final; el resto en orden alfabético. Fija el caso del ticket
/// `{ "source": "./server/*.ts", "default": "./dist/*.js" }` → `src`.
fn aplanar_destino(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) => {
            if !s.is_empty() && !out.contains(s) {
                out.push(s.clone());
            }
        }
        serde_json::Value::Array(items) => {
            for it in items {
                aplanar_destino(it, out);
            }
        }
        serde_json::Value::Object(mapa) => {
            const ORDEN: &[&str] = &["source", "types", "import", "node", "default"];
            for clave in ORDEN {
                if let Some(sub) = mapa.get(*clave) {
                    aplanar_destino(sub, out);
                }
            }
            let mut resto: Vec<&String> = mapa
                .keys()
                .filter(|k| !ORDEN.contains(&k.as_str()))
                .collect();
            resto.sort();
            for clave in resto {
                if let Some(sub) = mapa.get(clave) {
                    aplanar_destino(sub, out);
                }
            }
        }
        _ => {}
    }
}

/// Une `base` (dir relativo a root) con `rel` y normaliza `.`/`..`
/// léxicamente.
fn unir_rel(base: &str, rel: &str) -> String {
    let crudo = if base.is_empty() {
        rel.to_owned()
    } else {
        format!("{base}/{rel}")
    };
    let mut partes: Vec<&str> = Vec::new();
    for seg in crudo.split('/') {
        match seg {
            "" | "." => {}
            // T-RUST-19FH: un `..` sin segmento que consumir se conserva
            // (la ruta escapa del espacio): quien sondea o traduce fuera
            // no debe caer en un homónimo de dentro por accidente.
            ".." if partes.last().is_some_and(|p| *p != "..") => {
                partes.pop();
            }
            otro => partes.push(otro),
        }
    }
    partes.join("/")
}

fn dir_de(rel: &str) -> &str {
    rel.rfind('/').map(|i| &rel[..i]).unwrap_or("")
}

fn padre_de(dir: &str) -> &str {
    dir.rfind('/').map(|i| &dir[..i]).unwrap_or("")
}

/// T-RUST-19FA: el nombre de paquete de un especificador pelado:
/// `lodash/fp` → `lodash`, `@scope/pkg/sub` → `@scope/pkg`. Relativos
/// (`./`, `../`, `.`), absolutos (`/`), de `imports` (`#…`) y los de
/// scope vacío (`@/lib/x`, alias de tsconfig) no nombran un paquete:
/// `None`, y con ello ninguna certeza de externo.
fn paquete_de_spec(spec: &str) -> Option<String> {
    if spec.is_empty()
        || spec.starts_with('.')
        || spec.starts_with('/')
        || spec.starts_with('#')
    {
        return None;
    }
    if let Some(resto) = spec.strip_prefix('@') {
        let (scope, pkg) = resto.split_once('/')?;
        let pkg = pkg.split('/').next()?;
        if scope.is_empty() || pkg.is_empty() {
            return None;
        }
        return Some(format!("@{scope}/{pkg}"));
    }
    let primero = spec.split('/').next()?;
    if primero.is_empty() {
        None
    } else {
        Some(primero.to_owned())
    }
}

/// T-RUST-19FA: `true` cuando el especificador nombra un módulo builtin
/// de Node, con prefijo (`node:fs`, `node:fs/promises`) o pelado (`fs`,
/// `fs/promises`, `path`…): certeza de externo sin mirar manifiestos.
fn es_modulo_node(spec: &str) -> bool {
    if let Some(resto) = spec.strip_prefix("node:") {
        return !resto.is_empty();
    }
    match paquete_de_spec(spec) {
        Some(p) => matches!(
            p.as_str(),
            "assert"
                | "async_hooks"
                | "buffer"
                | "child_process"
                | "cluster"
                | "console"
                | "constants"
                | "crypto"
                | "dgram"
                | "diagnostics_channel"
                | "dns"
                | "domain"
                | "events"
                | "fs"
                | "http"
                | "http2"
                | "https"
                | "inspector"
                | "module"
                | "net"
                | "os"
                | "path"
                | "perf_hooks"
                | "process"
                | "punycode"
                | "querystring"
                | "readline"
                | "repl"
                | "stream"
                | "string_decoder"
                | "sys"
                | "timers"
                | "tls"
                | "trace_events"
                | "tty"
                | "url"
                | "util"
                | "v8"
                | "vm"
                | "wasi"
                | "worker_threads"
                | "zlib"
        ),
        None => false,
    }
}

impl TsCtx {
    fn nuevo(root: &std::path::Path, config_dir: Option<&std::path::Path>) -> Self {
        // T-RUST-19FH: el techo es la carpeta del toml solo si la raíz
        // medida vive dentro de ella (léxico: ambas vienen absolutas y
        // normalizadas de `Config::load`); en cualquier otro caso el
        // techo es la raíz y no se sube nada.
        let (tope, prefijo) = match config_dir
            .and_then(|cd| root.strip_prefix(cd).ok().map(|rel| (cd, rel)))
        {
            Some((cd, rel)) => (
                cd.to_path_buf(),
                rel.components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/"),
            ),
            None => (root.to_path_buf(), String::new()),
        };
        TsCtx {
            tope,
            prefijo,
            aplicable: BTreeMap::new(),
            archivos: BTreeMap::new(),
            paquete: BTreeMap::new(),
            importaciones: BTreeMap::new(),
            efectivas: BTreeMap::new(),
            resoluciones: BTreeMap::new(),
            resoluciones_nombre: BTreeMap::new(),
            filtrando_19fn: BTreeSet::new(),
            const_exports_19fn: BTreeMap::new(),
            declaradas: BTreeMap::new(),
            nombres_paquetes: None,
            cadenas: BTreeMap::new(),
            definidos: BTreeMap::new(),
            externos: BTreeMap::new(),
            paquetes: None,
            colas_src: BTreeMap::new(),
        }
    }

    /// T-RUST-19FH: una ruta relativa a la raíz medida, en coordenadas
    /// del espacio del tope (con el prefijo de la raíz delante).
    fn en_espacio(&self, rel_raiz: &str) -> String {
        if self.prefijo.is_empty() {
            rel_raiz.to_owned()
        } else if rel_raiz.is_empty() {
            self.prefijo.clone()
        } else {
            format!("{}/{rel_raiz}", self.prefijo)
        }
    }

    /// T-RUST-19FH: inversa de [`TsCtx::en_espacio`]. `None` cuando el
    /// candidato cae fuera de la raíz medida (sobre ella o escapando
    /// del tope con `..`): fuera de la raíz nada entra al grafo.
    fn a_raiz(&self, rel_espacio: &str) -> Option<String> {
        if rel_espacio == ".." || rel_espacio.starts_with("../") {
            return None;
        }
        if self.prefijo.is_empty() {
            return Some(rel_espacio.to_owned());
        }
        if rel_espacio == self.prefijo {
            return Some(String::new());
        }
        rel_espacio
            .strip_prefix(&format!("{}/", self.prefijo))
            .map(str::to_owned)
    }

    /// Ruta física de una ruta del espacio del tope.
    fn ruta_espacio(&self, rel_espacio: &str) -> std::path::PathBuf {
        self.tope.join(rel_espacio)
    }

    /// T-RUST-19AP: el `package.json` de ámbito del llamante (el ancestro
    /// más cercano con `package.json`, rel al tope). Sin él no hay `imports`
    /// que valgan (`None`: el llamante sigue por tsconfig, como hoy).
    fn paquete_de(&mut self, llamante: &str) -> Option<String> {
        let dir = self.en_espacio(dir_de(llamante));
        if let Some(hit) = self.paquete.get(&dir) {
            return hit.clone();
        }
        let mut d = dir.as_str();
        let hallado: Option<String> = loop {
            let pj = if d.is_empty() {
                "package.json".to_owned()
            } else {
                format!("{d}/package.json")
            };
            if self.ruta_espacio(&pj).is_file() {
                break Some(pj);
            }
            if d.is_empty() {
                break None;
            }
            d = padre_de(d);
        };
        self.paquete.insert(dir, hallado.clone());
        hallado
    }

    /// T-RUST-19AP: los `imports` (`#…`) del `package.json` de ámbito, ya
    /// parseados. Claves sin `#` inicial no cuentan (Node las exige); cada
    /// destino se aplana con `aplanar_destino` (condiciones con prioridad a
    /// fuente). Sin `imports` objeto o sin entradas útiles: `None`.
    fn importaciones_de(&mut self, pkg_rel: &str) -> Option<PaqueteImports> {
        if let Some(hit) = self.importaciones.get(pkg_rel) {
            return hit.clone();
        }
        let base = dir_de(pkg_rel).to_owned();
        let parsed: Option<PaqueteImports> = std::fs::read_to_string(self.ruta_espacio(pkg_rel))
            .ok()
            .and_then(|txt| serde_json::from_str::<serde_json::Value>(&txt).ok())
            .and_then(|v| v.get("imports").cloned())
            .and_then(|imps| imps.as_object().cloned())
            .map(|mapa| {
                let mut patrones = Vec::new();
                for (clave, destino) in &mapa {
                    if !clave.starts_with('#') || clave.is_empty() {
                        continue;
                    }
                    let mut metas: Vec<String> = Vec::new();
                    aplanar_destino(destino, &mut metas);
                    if metas.is_empty() {
                        continue;
                    }
                    match clave.split_once('*') {
                        Some((pre, suf)) => patrones.push((
                            pre.to_owned(),
                            suf.to_owned(),
                            true,
                            metas,
                        )),
                        None => patrones.push((
                            clave.clone(),
                            String::new(),
                            false,
                            metas,
                        )),
                    }
                }
                PaqueteImports { base, patrones }
            })
            .filter(|p| !p.patrones.is_empty());
        self.importaciones
            .insert(pkg_rel.to_owned(), parsed.clone());
        parsed
    }

    /// T-RUST-19FA: los nombres que el `package.json` dado declara en
    /// `dependencies`/`devDependencies`/`peerDependencies`/
    /// `optionalDependencies` con una versión que no es local
    /// (`workspace:`/`file:`/`link:`/`portal:`), memoizado por manifiesto
    /// como los `imports` de 19AP. Ausente, ilegible o inválido: `None`
    /// (sin certeza, como hoy).
    fn dependencias_declaradas(&mut self, pkg_rel: &str) -> Option<BTreeSet<String>> {
        if let Some(hit) = self.declaradas.get(pkg_rel) {
            return hit.clone();
        }
        let parsed: Option<BTreeSet<String>> = std::fs::read_to_string(self.ruta_espacio(pkg_rel))
            .ok()
            .and_then(|txt| serde_json::from_str::<serde_json::Value>(&txt).ok())
            .map(|v| {
                let mut nombres = BTreeSet::new();
                for campo in [
                    "dependencies",
                    "devDependencies",
                    "peerDependencies",
                    "optionalDependencies",
                ] {
                    if let Some(obj) = v.get(campo).and_then(|d| d.as_object()) {
                        for (nombre, version) in obj {
                            if let Some(ver) = version.as_str().map(str::trim) {
                                if !ver.is_empty()
                                    && !["workspace:", "file:", "link:", "portal:"]
                                        .iter()
                                        .any(|p| ver.starts_with(p))
                                {
                                    nombres.insert(nombre.clone());
                                }
                            }
                        }
                    }
                }
                nombres
            });
        self.declaradas.insert(pkg_rel.to_owned(), parsed.clone());
        parsed
    }

    /// T-RUST-19FA: los `name` de todos los `package.json` bajo el tope
    /// (T-RUST-19FH: la carpeta del toml, no solo la raíz medida; sin
    /// toml el tope es la raíz, como antes). Disco, una sola vez por
    /// construcción; fuera `node_modules`, `target` y carpetas ocultas.
    /// Sale del disco —no de los hechos de esta construcción— para que
    /// el grafo por partes dé lo mismo que el completo.
    fn nombres_de_paquetes(&mut self) -> std::rc::Rc<BTreeSet<String>> {
        if let Some(nombres) = &self.nombres_paquetes {
            return std::rc::Rc::clone(nombres);
        }
        let mut nombres: BTreeSet<String> = BTreeSet::new();
        let mut pila: Vec<std::path::PathBuf> = vec![self.tope.clone()];
        while let Some(dir) = pila.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let nombre = entry.file_name().to_string_lossy().into_owned();
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    if nombre == "node_modules" || nombre == "target" || nombre.starts_with('.')
                    {
                        continue;
                    }
                    pila.push(entry.path());
                } else if nombre == "package.json" {
                    if let Ok(txt) = std::fs::read_to_string(entry.path()) {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                            if let Some(n) = v.get("name").and_then(|n| n.as_str()) {
                                nombres.insert(n.to_owned());
                            }
                        }
                    }
                }
            }
        }
        let nombres = std::rc::Rc::new(nombres);
        self.nombres_paquetes = Some(std::rc::Rc::clone(&nombres));
        nombres
    }

    /// T-RUST-19FJ: los `package.json` propios del proyecto por `name`
    /// (escaneo del disco bajo el tope, una sola vez por construcción,
    /// como [`Self::nombres_de_paquetes`]: fuera `node_modules`,
    /// `target` y carpetas ocultas). De cada uno se guardan su carpeta
    /// (espacio del tope) y las entradas crudas a sondar: las del
    /// `exports` principal (o el objeto de condiciones) seguidas de
    /// `main`/`module`/`types`, y las de cada subruta `./…` declarada.
    ///
    /// Se comparte con `Rc`: se consulta una vez por especificador y
    /// copiar el mapa entero duplicaba el tiempo de construcción.
    fn paquetes_propios(&mut self) -> std::rc::Rc<BTreeMap<String, Vec<PaquetePropio>>> {
        if let Some(p) = &self.paquetes {
            return std::rc::Rc::clone(p);
        }
        let mut mapa: BTreeMap<String, Vec<PaquetePropio>> = BTreeMap::new();
        let mut pila: Vec<std::path::PathBuf> = vec![self.tope.clone()];
        while let Some(dir) = pila.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let nombre = entry.file_name().to_string_lossy().into_owned();
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    if nombre == "node_modules" || nombre == "target" || nombre.starts_with('.')
                    {
                        continue;
                    }
                    pila.push(entry.path());
                } else if nombre == "package.json" {
                    let Ok(txt) = std::fs::read_to_string(entry.path()) else {
                        continue;
                    };
                    let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else {
                        continue;
                    };
                    let Some(name) = v.get("name").and_then(|n| n.as_str()) else {
                        continue;
                    };
                    if name.is_empty() {
                        continue;
                    }
                    let dir_espacio = entry
                        .path()
                        .parent()
                        .and_then(|p| p.strip_prefix(&self.tope).ok())
                        .map(|rel| {
                            rel.components()
                                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                                .collect::<Vec<_>>()
                                .join("/")
                        })
                        .unwrap_or_default();
                    let mut principal: Vec<String> = Vec::new();
                    let mut subrutas: Vec<(String, Vec<String>)> = Vec::new();
                    if let Some(exp) = v.get("exports") {
                        match exp {
                            serde_json::Value::Object(m) if m.contains_key(".") => {
                                aplanar_destino(m.get(".").unwrap(), &mut principal);
                            }
                            serde_json::Value::Object(_) => {
                                let es_mapa_subrutas = exp
                                    .as_object()
                                    .map(|m| m.keys().any(|k| k.starts_with("./")))
                                    .unwrap_or(false);
                                if !es_mapa_subrutas {
                                    aplanar_destino(exp, &mut principal);
                                }
                            }
                            _ => aplanar_destino(exp, &mut principal),
                        }
                        if let Some(m) = exp.as_object() {
                            for (clave, destino) in m {
                                if clave.starts_with("./") {
                                    let mut metas: Vec<String> = Vec::new();
                                    aplanar_destino(destino, &mut metas);
                                    if !metas.is_empty() {
                                        subrutas.push((clave.clone(), metas));
                                    }
                                }
                            }
                        }
                    }
                    for campo in ["main", "module", "types"] {
                        if let Some(s) = v.get(campo).and_then(|c| c.as_str()) {
                            if !s.is_empty() && !principal.iter().any(|e| e == s) {
                                principal.push(s.to_owned());
                            }
                        }
                    }
                    mapa.entry(name.to_owned()).or_default().push(PaquetePropio {
                        dir: dir_espacio,
                        principal,
                        subrutas,
                    });
                }
            }
        }
        let mapa = std::rc::Rc::new(mapa);
        self.paquetes = Some(std::rc::Rc::clone(&mapa));
        mapa
    }

    /// T-RUST-19FJ: el paquete propio único que nombra `spec` (sin
    /// subruta si el especificador es el nombre pelado). `None` si no
    /// nombra un paquete, si no es propio, o si dos `package.json`
    /// comparten el `name` (ambiguo: sin destino).
    fn paquete_propio_de(&mut self, spec: &str) -> Option<(PaquetePropio, String)> {
        let nombre = paquete_de_spec(spec)?;
        let subruta = spec[nombre.len()..].to_owned();
        let mapa = self.paquetes_propios();
        let mut pkgs = mapa.get(&nombre)?.iter();
        let primero = pkgs.next()?.clone();
        if pkgs.next().is_some() {
            return None;
        }
        Some((primero, subruta))
    }

    /// T-RUST-19FJ: `true` cuando `spec` nombra un paquete propio (con
    /// cualquier `name` repetido o no: nombrar un paquete propio nunca
    /// es nombrar un externo, como en 19FA).
    fn es_paquete_propio(&mut self, spec: &str) -> bool {
        let Some(nombre) = paquete_de_spec(spec) else {
            return false;
        };
        self.nombres_de_paquetes().contains(&nombre)
    }

    /// T-RUST-19FJ: sonda una entrada declarada (relativa a la carpeta
    /// del paquete, espacio del tope) contra los archivos conocidos.
    fn sondear_entrada_propia(
        &self,
        dir: &str,
        entrada: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        if entrada.starts_with('/') {
            return None;
        }
        let cand = unir_rel(dir, entrada);
        let cand = self.a_raiz(&cand)?;
        sondear_ts(&cand, archivos)
    }

    /// T-RUST-19FJ: las entradas declaradas que corresponden a `spec`
    /// (el `exports` principal con `main`/`module`/`types`, o la
    /// subruta exacta, o las metas de los patrones `*` que la cubren,
    /// ya sustituidas), en el orden en que se sondarían.
    fn entradas_declaradas(
        &mut self,
        spec: &str,
    ) -> Option<(PaquetePropio, Vec<String>)> {
        let (pkg, subruta) = self.paquete_propio_de(spec)?;
        if subruta.is_empty() {
            return Some((pkg.clone(), pkg.principal.clone()));
        }
        let clave = format!(".{subruta}");
        for (k, metas) in &pkg.subrutas {
            if k == &clave {
                return Some((pkg.clone(), metas.clone()));
            }
        }
        let mut metas: Vec<String> = Vec::new();
        for (k, m) in &pkg.subrutas {
            if let Some((pre, suf)) = k.split_once('*') {
                if clave.len() >= pre.len() + suf.len()
                    && clave.starts_with(pre)
                    && clave.ends_with(suf)
                {
                    let medio = &clave[pre.len()..clave.len() - suf.len()];
                    for e in m {
                        let sust = e.replace('*', medio);
                        if !metas.contains(&sust) {
                            metas.push(sust);
                        }
                    }
                }
            }
        }
        Some((pkg, metas))
    }

    /// T-RUST-19FJ (paso 1 del orden del ticket): las entradas
    /// declaradas (`exports`/`main`/`module`/`types`, o la subruta
    /// declarada) que apuntan a un archivo que existe en el proyecto.
    fn resolver_paquete_entradas(
        &mut self,
        spec: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        let (pkg, metas) = self.entradas_declaradas(spec)?;
        for e in &metas {
            if let Some(hit) = self.sondear_entrada_propia(&pkg.dir, e, archivos) {
                return Some(hit);
            }
        }
        None
    }

    /// T-RUST-19FJ (último paso del orden): sin entrada versionada ni
    /// alias, `src/index.*` o `index.*` del paquete; con subruta, la
    /// sonda directa de esa ruta dentro del paquete.
    fn resolver_paquete_respaldo(
        &mut self,
        spec: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        let (pkg, subruta) = self.paquete_propio_de(spec)?;
        if subruta.is_empty() {
            for base in ["src/index", "index"] {
                if let Some(hit) = self.sondear_entrada_propia(&pkg.dir, base, archivos) {
                    return Some(hit);
                }
            }
            None
        } else {
            let rel = subruta.trim_start_matches('/');
            self.sondear_entrada_propia(&pkg.dir, rel, archivos)
        }
    }

    /// T-RUST-19FN: sonda una candidata a fuente (relativa a la
    /// carpeta del paquete) con las extensiones de fuente, también
    /// como `index` de directorio — el `src/core.*` y el
    /// `src/core/index.*` del ticket.
    fn sondear_fuente_propia(
        &self,
        dir: &str,
        entrada: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        if entrada.starts_with('/') {
            return None;
        }
        let cand = unir_rel(dir, entrada);
        let cand = self.a_raiz(&cand)?;
        let mut cands = vec![cand.clone()];
        for ext in TS_SONDEO_EXTS.iter().copied().chain([
            ".json", ".d.ts", ".d.mts", ".d.cts",
        ]) {
            cands.push(format!("{cand}{ext}"));
            cands.push(format!("{cand}/index{ext}"));
        }
        cands.extend(candidatos_compilados(&cand));
        cands.into_iter().find(|c| archivos.contains_key(c))
    }

    /// T-RUST-19FN: el índice de colas de `src/` de un paquete,
    /// armado una sola vez por construcción: cada archivo fuente
    /// bajo ese `src/` (los de prueba no) aporta todas sus colas por
    /// componente completo, sin la extensión de fuente.
    fn indice_colas_src(
        &mut self,
        src_dir: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Rc<BTreeMap<String, Vec<String>>> {
        if let Some(hit) = self.colas_src.get(src_dir) {
            return Rc::clone(hit);
        }
        let prefijo = format!("{src_dir}/");
        let mut indice: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for archivo in archivos.keys() {
            let Some(rel) = archivo.strip_prefix(&prefijo) else {
                continue;
            };
            if es_archivo_prueba_cola(rel) {
                continue;
            }
            let pelado = ruta_sin_extension_fuente(rel);
            let comps: Vec<&str> = pelado.split('/').collect();
            for i in 0..comps.len() {
                let cola = comps[i..].join("/");
                let v = indice.entry(cola).or_default();
                if !v.contains(archivo) {
                    v.push(archivo.clone());
                }
            }
        }
        let indice = Rc::new(indice);
        self.colas_src
            .insert(src_dir.to_owned(), Rc::clone(&indice));
        indice
    }

    /// T-RUST-19FN: ninguna entrada declarada apunta a un archivo
    /// conocido (la salida compilada no está versionada): las
    /// candidatas a fuente de esa salida dentro del mismo paquete,
    /// todavía sin elegir. Devuelve los archivos del punto 1 en
    /// orden de sonda (la carpeta de salida cambiada por `src/`, y
    /// las carpetas del frente quitadas una a una) y, por cada
    /// salida declarada, los archivos del punto 2 bajo `src/` cuya
    /// ruta termina en la misma cola.
    fn candidatas_compilada_19fn(
        &mut self,
        spec: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<(Vec<String>, Vec<Vec<String>>)> {
        let (pkg, metas) = self.entradas_declaradas(spec)?;
        let mut salidas: Vec<Vec<String>> = Vec::new();
        for e in &metas {
            if let Some(c) = componentes_salida_19fn(e) {
                if !salidas.contains(&c) {
                    salidas.push(c);
                }
            }
        }
        if salidas.is_empty() {
            return None;
        }
        let mut punto1: Vec<String> = Vec::new();
        for comps in &salidas {
            let mut colas: Vec<Vec<String>> = Vec::new();
            if comps.len() >= 2 {
                for desde in 1..comps.len() {
                    colas.push(comps[desde..].to_vec());
                }
            } else {
                colas.push(comps.clone());
            }
            for cola in colas {
                let rel = format!("src/{}", cola.join("/"));
                if let Some(hit) = self.sondear_fuente_propia(&pkg.dir, &rel, archivos) {
                    if !punto1.contains(&hit) {
                        punto1.push(hit);
                    }
                }
            }
        }
        let src_raiz = self.a_raiz(&unir_rel(&pkg.dir, "src"))?;
        let indice = self.indice_colas_src(&src_raiz, archivos);
        let mut punto2: Vec<Vec<String>> = Vec::new();
        for comps in &salidas {
            let cola: Vec<String> = if comps.len() >= 2 {
                comps[1..].to_vec()
            } else {
                comps.clone()
            };
            let mut grupo: Vec<String> = Vec::new();
            if let Some(cands) = indice.get(&cola.join("/")) {
                for c in cands {
                    if !grupo.contains(c) {
                        grupo.push(c.clone());
                    }
                }
            }
            punto2.push(grupo);
        }
        Some((punto1, punto2))
    }

    /// T-RUST-19FN: la elección sin nombre importado (la que hace
    /// `resolver_tsconfig`): el primer candidato del punto 1 o, si
    /// no hay, el único del punto 2 de alguna salida declarada.
    fn resolver_paquete_compilada(
        &mut self,
        spec: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        let (punto1, punto2) = self.candidatas_compilada_19fn(spec, archivos)?;
        if let Some(hit) = punto1.first() {
            return Some(hit.clone());
        }
        for grupo in &punto2 {
            if grupo.len() == 1 {
                return Some(grupo[0].clone());
            }
        }
        None
    }

    /// T-RUST-19FA: `true` cuando algún patrón `paths` del tsconfig
    /// aplicable cubre el especificador: es un alias (resuelto o no por
    /// falta de archivo), nunca un paquete externo con certeza.
    fn alias_cubre_spec(&mut self, llamante: &str, spec: &str) -> bool {
        let Some(ef) = self.efectiva(llamante) else {
            return false;
        };
        ef.patrones.iter().any(|(pre, suf, estrella, _)| {
            if *estrella {
                spec.len() >= pre.len() + suf.len()
                    && spec.starts_with(pre.as_str())
                    && spec.ends_with(suf.as_str())
            } else {
                spec == pre
            }
        })
    }

    /// T-RUST-19FA: `true` cuando `spec`, tal como lo escribe
    /// `llamante`, es con certeza un paquete externo: un builtin de
    /// Node, o un paquete que el `package.json` más cercano al archivo
    /// (o un ancestro dentro del proyecto) declara con versión no local
    /// y que ningún `package.json` del proyecto tiene por `name`. Todo
    /// lo demás devuelve `false` y el llamante queda como hoy. El
    /// resultado se memoiza por (dir del llamante, paquete) durante la
    /// construcción; entre construcciones se relee el disco, igual que
    /// los `imports` de 19AP.
    fn es_externo_cierto(&mut self, llamante: &str, spec: &str) -> bool {
        if es_modulo_node(spec) {
            return !self.alias_cubre_spec(llamante, spec);
        }
        let Some(paquete) = paquete_de_spec(spec) else {
            return false;
        };
        // T-RUST-19FH: los ancestros se recorren en el espacio del tope,
        // así que un `package.json` sobre la raíz medida (hasta la
        // carpeta del toml) también puede declarar el paquete.
        let dir = self.en_espacio(dir_de(llamante));
        // En un `.js`, un paquete que no es del proyecto es externo aunque
        // ningún `package.json` lo declare: nada más puede nombrarlo.
        let js = mcview_extract::is_javascript_path(llamante);
        let clave = (dir.clone(), paquete.clone(), js);
        if let Some(hit) = self.externos.get(&clave) {
            return *hit;
        }
        let resultado = if self.alias_cubre_spec(llamante, spec) {
            false
        } else {
            // Cualquiera de los ancestros dentro del proyecto (el más
            // cercano al archivo incluido) puede declarar el paquete.
            let mut declarado = false;
            let mut d: &str = &dir;
            loop {
                let pj = if d.is_empty() {
                    "package.json".to_owned()
                } else {
                    format!("{d}/package.json")
                };
                if let Some(deps) = self.dependencias_declaradas(&pj) {
                    if deps.contains(&paquete) {
                        declarado = true;
                        break;
                    }
                }
                if d.is_empty() {
                    break;
                }
                d = padre_de(d);
            }
            (declarado || js) && !self.nombres_de_paquetes().contains(&paquete)
        };
        self.externos.insert(clave, resultado);
        resultado
    }

    /// T-RUST-19AP: resuelve un especificador `#…` contra los `imports` del
    /// `package.json` de ámbito al archivo conocido (rel a root). Coincidencia
    /// exacta primero, luego patrones `*` por prefijo más largo (Node); por
    /// patrón, los destinos van en orden de condición (`source` primero) y
    /// solo valen los relativos (`./…`: un bare es paquete externo, nunca un
    /// archivo del árbol). Sondeo con extensiones e `index.*`, igual que el
    /// relativo. Sin paquete, sin calce o sin archivo: `None` (el llamante
    /// sigue por tsconfig/pase por nombre, como hoy).
    fn resolver_imports(
        &mut self,
        llamante: &str,
        spec: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        if !spec.starts_with('#') {
            return None;
        }
        let pkg = self.paquete_de(llamante)?;
        let pats = self.importaciones_de(&pkg)?;
        let mut exactos: Vec<(String, Vec<String>)> = Vec::new();
        let mut estrellas: Vec<(String, String, Vec<String>)> = Vec::new();
        for (pre, suf, estrella, metas) in &pats.patrones {
            if *estrella {
                if spec.len() >= pre.len() + suf.len()
                    && spec.starts_with(pre.as_str())
                    && spec.ends_with(suf.as_str())
                {
                    estrellas.push((pre.clone(), suf.clone(), metas.clone()));
                }
            } else if spec == pre {
                exactos.push((pre.clone(), metas.clone()));
            }
        }
        // El `*` más específico (prefijo+sufijo más largos) gana, como Node.
        estrellas.sort_by(|a, b| {
            (b.0.len() + b.1.len()).cmp(&(a.0.len() + a.1.len()))
        });
        for (pre, suf, metas) in exactos
            .into_iter()
            .map(|(_, m)| (String::new(), String::new(), m))
            .chain(estrellas.into_iter().map(|(pre, suf, m)| (pre, suf, m)))
        {
            let medio = if pre.is_empty() && suf.is_empty() {
                String::new()
            } else {
                spec[pre.len()..spec.len() - suf.len()].to_owned()
            };
            for meta in &metas {
                if !meta.starts_with("./") {
                    continue;
                }
                // T-RUST-19FH: el destino se calcula en el espacio del
                // tope y solo vale si cae bajo la raíz medida.
                let cand = unir_rel(&pats.base, &meta.replace('*', &medio));
                let Some(cand) = self.a_raiz(&cand) else {
                    continue;
                };
                if let Some(hit) = sondear_ts(&cand, archivos) {
                    return Some(hit);
                }
            }
        }
        None
    }

    /// El tsconfig/jsconfig aplicable a un dir (rel al tope): el más
    /// cercano subiendo desde él, sin pasar la raíz del paquete (el
    /// ancestro más cercano con `package.json`; sin él, el tope —
    /// T-RUST-19FH: la carpeta del toml, o la raíz si no hay toml).
    fn tsconfig_para(&mut self, dir: &str) -> Option<String> {
        if let Some(hit) = self.aplicable.get(dir) {
            return hit.clone();
        }
        let mut raiz = "";
        {
            let mut d = dir;
            loop {
                let pj = if d.is_empty() {
                    "package.json".to_owned()
                } else {
                    format!("{d}/package.json")
                };
                if self.ruta_espacio(&pj).is_file() {
                    raiz = d;
                    break;
                }
                if d.is_empty() {
                    break;
                }
                d = padre_de(d);
            }
        }
        let mut hallado: Option<String> = None;
        {
            let mut d = dir;
            loop {
                for nombre in ["tsconfig.json", "jsconfig.json"] {
                    let cand = if d.is_empty() {
                        nombre.to_owned()
                    } else {
                        format!("{d}/{nombre}")
                    };
                    if self.ruta_espacio(&cand).is_file() {
                        hallado = Some(cand);
                        break;
                    }
                }
                if hallado.is_some() || d == raiz {
                    break;
                }
                if d.is_empty() {
                    break;
                }
                d = padre_de(d);
            }
        }
        self.aplicable.insert(dir.to_owned(), hallado.clone());
        hallado
    }

    fn leer_conf(&mut self, rel_conf: &str) -> Option<TsConf> {
        // T-RUST-19FH: nada sale del espacio del tope (un `extends` que
        // escapa con `..` no se lee, como uno colgante).
        if rel_conf == ".." || rel_conf.starts_with("../") {
            return None;
        }
        if let Some(hit) = self.archivos.get(rel_conf) {
            return hit.clone();
        }
        // JSONC como TypeScript (T-RUST-19FE): comentarios, comas finales
        // y BOM se aceptan limpiando con el criterio único de
        // `mcview_facts::sin_comentarios_jsonc`. Si el archivo existe y aun
        // así no se puede leer, se avisa una vez y sus alias no aplican;
        // uno que no existe (un `extends` colgante) calla, como siempre.
        let ruta = self.ruta_espacio(rel_conf);
        let conf = match std::fs::read_to_string(&ruta) {
            Ok(txt) => {
                let parsed = serde_json::from_str::<serde_json::Value>(&txt)
                    .or_else(|_| {
                        serde_json::from_str::<serde_json::Value>(
                            &mcview_facts::sin_comentarios_jsonc(&txt),
                        )
                    })
                    .map(|v| ts_conf_de(&v))
                    .ok();
                if parsed.is_none() {
                    avisar_tsconfig_ilegible(rel_conf, &ruta);
                }
                parsed
            }
            Err(_) => {
                if ruta.is_file() {
                    avisar_tsconfig_ilegible(rel_conf, &ruta);
                }
                None
            }
        };
        self.archivos.insert(rel_conf.to_owned(), conf.clone());
        conf
    }

    /// Configuración efectiva por dir, memoizada (T-OPT-03): depende solo
    /// del dir del llamante, así que se arma una vez y se comparte.
    fn efectiva(&mut self, llamante: &str) -> Option<Rc<TsEfectiva>> {
        // T-RUST-19FH: la configuración se arma en coordenadas del tope.
        let dir = self.en_espacio(dir_de(llamante));
        if let Some(hit) = self.efectivas.get(&dir) {
            return hit.clone();
        }
        let out = self.efectiva_sin_memo(&dir).map(Rc::new);
        self.efectivas.insert(dir, out.clone());
        out
    }

    /// Configuración efectiva: los `paths` del tsconfig más cercano que los
    /// defina (la hija hereda los de la base) y el `baseUrl` más cercano;
    /// los substitutos resuelven contra el `baseUrl` (o el dir del tsconfig
    /// que aporta los `paths`). Con `extends` como lista (TS 5) manda el
    /// propio archivo y, tras él, el último de la lista que defina cada
    /// campo (T-RUST-19FE). Ciclos y `extends` de paquete cortan la cadena
    /// sin loop (fail-open).
    fn efectiva_sin_memo(&mut self, dir: &str) -> Option<TsEfectiva> {
        let inicial = self.tsconfig_para(dir)?;
        let mut visitados: BTreeSet<String> = BTreeSet::new();
        let mut paths: Option<(String, TsPathsRaw)> = None;
        let mut base: Option<(String, String)> = None;
        // Pila en orden de prioridad: se apilan los `extends` en el orden
        // escrito y sale primero el último (el que manda tras el propio).
        let mut pila: Vec<String> = vec![inicial];
        let mut procesados = 0usize;
        while let Some(conf_rel) = pila.pop() {
            if !visitados.insert(conf_rel.clone()) {
                continue;
            }
            procesados += 1;
            if procesados > 10 {
                break;
            }
            let Some(conf) = self.leer_conf(&conf_rel) else {
                continue;
            };
            let conf_dir = dir_de(&conf_rel).to_owned();
            if paths.is_none() {
                if let Some(p) = conf.paths.clone() {
                    paths = Some((conf_dir.clone(), p));
                }
            }
            if base.is_none() {
                if let Some(b) = conf.base_url.clone() {
                    base = Some((conf_dir.clone(), b));
                }
            }
            if paths.is_some() && base.is_some() {
                break;
            }
            for ext in &conf.extends {
                if !(ext.starts_with("./") || ext.starts_with("../")) {
                    continue;
                }
                let mut sig = unir_rel(&conf_dir, ext);
                if !sig.ends_with(".json") {
                    let con_ext = format!("{sig}.json");
                    if self.ruta_espacio(&con_ext).is_file() {
                        sig = con_ext;
                    }
                }
                pila.push(sig);
            }
        }
        let (dir_p, pats) = match paths {
            Some((d, p)) => (d, p),
            None => {
                // Sin `paths` solo queda el `baseUrl` pelado.
                let (d, b) = base?;
                return Some(TsEfectiva {
                    base: unir_rel(&d, &b),
                    patrones: Vec::new(),
                });
            }
        };
        let base_dir = match base {
            Some((d, b)) => unir_rel(&d, &b),
            None => dir_p,
        };
        let mut patrones = Vec::new();
        for (pat, substs) in pats {
            match pat.split_once('*') {
                Some((pre, suf)) => {
                    patrones.push((pre.to_owned(), suf.to_owned(), true, substs))
                }
                None => patrones.push((pat, String::new(), false, substs)),
            }
        }
        Some(TsEfectiva {
            base: base_dir,
            patrones,
        })
    }

    /// Resuelve un especificador (relativo léxico o no relativo por
    /// tsconfig) al archivo conocido, con memo por (dir del llamante,
    /// especificador) durante la construcción (T-OPT-03): el mismo import
    /// repetido en miles de archivos del mismo dir se resuelve una vez.
    fn resolver(
        &mut self,
        llamante: &str,
        spec: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        let dir = dir_de(llamante).to_owned();
        if let Some(hit) = self.resoluciones.get(&dir).and_then(|m| m.get(spec)) {
            return hit.clone();
        }
        let out = if spec.starts_with("./") || spec.starts_with("../") {
            resolver_ts_relativo(llamante, spec, archivos)
        } else {
            self.resolver_tsconfig(llamante, spec, archivos)
        };
        self.resoluciones
            .entry(dir)
            .or_default()
            .insert(spec.to_owned(), out.clone());
        out
    }

    /// Resuelve un especificador no relativo contra `paths`/`baseUrl` al
    /// archivo conocido (rel a root). Sin tsconfig aplicable, sin calce o
    /// sin archivo conocido no hay nada (`None`: el llamante cae al pase
    /// por nombre, como hoy).
    fn resolver_tsconfig(
        &mut self,
        llamante: &str,
        spec: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        // T-RUST-19AP: el alias `#` resuelve por los `imports` del
        // `package.json` de ámbito ANTES que por tsconfig (Node lo define
        // así; un `paths` que también mapee `#` solo vale si `imports` no
        // acierta).
        if spec.starts_with('#') {
            if let Some(hit) = self.resolver_imports(llamante, spec, archivos) {
                return Some(hit);
            }
        }
        // T-RUST-19FJ: un especificador que nombra un paquete propio
        // resuelve a un archivo de ese paquete, en este orden: las
        // entradas declaradas que existen en el repositorio; el alias
        // de tsconfig (cuando la entrada apunta a algo compilado no
        // versionado); la fuente de la salida compilada dentro del
        // paquete (T-RUST-19FN); y `src/index.*`/`index.*` (o la
        // subruta sonda). El alias conserva su orden sobre los dos
        // últimos pasos.
        if let Some(hit) = self.resolver_paquete_entradas(spec, archivos) {
            return Some(hit);
        }
        if let Some(hit) = self.resolver_alias_ts(llamante, spec, archivos) {
            return Some(hit);
        }
        if let Some(hit) = self.resolver_paquete_compilada(spec, archivos) {
            return Some(hit);
        }
        self.resolver_paquete_respaldo(spec, archivos)
    }

    /// El alias de tsconfig pelado (`paths`/`baseUrl`), como hasta el
    /// 19FJ: sin calce o sin archivo, `None`.
    fn resolver_alias_ts(
        &mut self,
        llamante: &str,
        spec: &str,
        archivos: &BTreeMap<String, Vec<String>>,
    ) -> Option<String> {
        let ef = self.efectiva(llamante)?;
        for (pre, suf, estrella, substs) in &ef.patrones {
            let (ok, medio) = if *estrella {
                if spec.len() >= pre.len() + suf.len()
                    && spec.starts_with(pre.as_str())
                    && spec.ends_with(suf.as_str())
                {
                    (true, &spec[pre.len()..spec.len() - suf.len()])
                } else {
                    (false, "")
                }
            } else if spec == pre {
                (true, "")
            } else {
                (false, "")
            };
            if !ok {
                continue;
            }
            for s in substs {
                // T-RUST-19FH: el substituto se calcula desde el dir de
                // su tsconfig (espacio del tope) y solo vale bajo la
                // raíz medida; un alias que apunta fuera no resuelve a
                // un homónimo de dentro.
                let cand = unir_rel(&ef.base, &s.replace('*', medio));
                let Some(cand) = self.a_raiz(&cand) else {
                    continue;
                };
                if let Some(hit) = sondear_ts(&cand, archivos) {
                    return Some(hit);
                }
            }
        }
        // `baseUrl` pelado: `import "lib/a"` con `baseUrl: "src"`.
        let cand = unir_rel(&ef.base, spec);
        let cand = self.a_raiz(&cand)?;
        sondear_ts(&cand, archivos)
    }
}

/// Sondea un candidato contra los archivos conocidos: exacto, con cada
/// extensión TS o como `index` de directorio.
fn sondear_ts(cand: &str, archivos: &BTreeMap<String, Vec<String>>) -> Option<String> {
    // T-RUST-19FS (trampa): la fuente de un sufijo compilado (`./x.js` →
    // `./x.ts`) manda sobre el nombre exacto; el resto del sondeo sigue en
    // el orden de `TS_SONDEO_EXTS` (TypeScript antes que JavaScript).
    let mut cands = candidatos_compilados(cand);
    cands.push(cand.to_owned());
    for ext in TS_SONDEO_EXTS {
        cands.push(format!("{cand}{ext}"));
        cands.push(format!("{cand}/index{ext}"));
    }
    cands.into_iter().find(|c| archivos.contains_key(c))
}

/// T-RUST-19FN: extensiones de salida compilada que se quitan al
/// buscar la fuente de una entrada declarada, y de fuente al indexar
/// las colas de `src/` (las largas primero: `.d.ts` antes que `.ts`).
const EXT_SALIDA_19FN: &[&str] = &[".d.ts", ".d.mts", ".d.cts", ".js", ".mjs", ".cjs"];
const EXT_FUENTE_19FN: &[&str] = &[
    ".d.ts", ".d.mts", ".d.cts", ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs",
    ".json",
];

fn quitar_extension<'a>(nombre: &'a str, exts: &[&str]) -> &'a str {
    for e in exts {
        if let Some(base) = nombre.strip_suffix(e) {
            if !base.is_empty() {
                return base;
            }
        }
    }
    nombre
}

/// T-RUST-19FN: los componentes de una entrada declarada sin la
/// extensión de salida (`dist/core.js` → `[dist, core]`); `None`
/// si escapa del paquete o no nombra ningún archivo.
fn componentes_salida_19fn(entrada: &str) -> Option<Vec<String>> {
    if entrada.starts_with('/') {
        return None;
    }
    let unido = unir_rel("", entrada);
    if unido.is_empty() || unido == ".." || unido.starts_with("../") {
        return None;
    }
    let mut comps: Vec<String> = unido
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .map(str::to_owned)
        .collect();
    if comps.is_empty() || comps.iter().any(|c| c == "..") {
        return None;
    }
    let ultimo = comps.last_mut()?;
    let pelado = quitar_extension(ultimo, EXT_SALIDA_19FN).to_owned();
    if pelado.is_empty() {
        return None;
    }
    *ultimo = pelado;
    Some(comps)
}

/// T-RUST-19FN: `true` si la ruta (relativa al `src/` del paquete)
/// es de un archivo de prueba y por tanto no es candidata del
/// punto 2: carpetas de test habituales o `*.test.*`/`*.spec.*`.
fn es_archivo_prueba_cola(rel_src: &str) -> bool {
    if rel_src.split('/').any(|s| {
        matches!(s, "test" | "tests" | "__tests__" | "spec" | "specs" | "e2e")
    }) {
        return true;
    }
    let base = rel_src.rsplit('/').next().unwrap_or(rel_src).to_lowercase();
    if base.contains(".test.") || base.contains(".spec.") {
        return true;
    }
    let stem = base.rsplit_once('.').map(|(s, _)| s).unwrap_or(&base);
    stem.ends_with("_test")
}

/// T-RUST-19FN: la ruta sin la extensión de fuente del último
/// componente (`exports/control.ts` → `exports/control`).
fn ruta_sin_extension_fuente(rel: &str) -> String {
    let mut comps: Vec<String> = rel.split('/').map(str::to_owned).collect();
    if let Some(ultimo) = comps.last_mut() {
        *ultimo = quitar_extension(ultimo, EXT_FUENTE_19FN).to_owned();
    }
    comps.join("/")
}

/// Tope de la cadena de reexports (T-RUST-19C retorno 1): un import que
/// llega a un archivo que reexporta sigue hasta la declaración, sin
/// pasarse de aquí y sin revisitar (ciclos).
const TOPE_REEXPORT: usize = 10;

/// Resuelve un `spec` de reexport/import al archivo conocido: relativo
/// léxico o por tsconfig, con el memo de `TsCtx` cuando está. `ts` solo se
/// re-presta (no se consume). Con `nombre` (el importado que se busca en
/// el destino) la elección aplica el filtro por nombre de T-RUST-19FN
/// (devolución 1); sin él, la elección de siempre.
fn resolver_spec_ts(
    rel: &str,
    spec: &str,
    g: &Graph,
    ts: &mut Option<&mut TsCtx>,
    nombre: Option<&str>,
) -> Option<String> {
    match nombre {
        Some(n) => resolver_con_nombre_19fn(rel, spec, g, ts, n),
        None => resolver_espec(rel, spec, &g.by_file, ts.as_deref_mut()),
    }
}

/// T-RUST-19FN (devolución 1): resuelve `spec` para el nombre importado
/// `nombre`, con el mismo orden que `resolver_tsconfig` (entradas
/// declaradas existentes, alias de tsconfig, fuente de la salida
/// compilada dentro del paquete, respaldo), pero exigiendo al paso
/// compilado que el archivo elegido exporte el nombre: el primer
/// candidato del punto 1 que lo exporta; si ninguno, el único archivo
/// del punto 2 que lo exporta; si no hay ninguno o hay más de uno, ese
/// nombre queda como sin entrada resuelta (sigue el respaldo y, sin
/// archivo, el llamante cae al pase por nombre, como en `main`). Los
/// especificadores relativos y el nombre `*` (el módulo entero)
/// conservan la elección sin nombre de siempre.
fn resolver_con_nombre_19fn(
    rel: &str,
    spec: &str,
    g: &Graph,
    ts: &mut Option<&mut TsCtx>,
    nombre: &str,
) -> Option<String> {
    if spec.starts_with("./") || spec.starts_with("../") {
        return resolver_espec(rel, spec, &g.by_file, ts.as_deref_mut());
    }
    let clave = (dir_de(rel).to_owned(), spec.to_owned(), nombre.to_owned());
    {
        let t = ts.as_deref_mut()?;
        if let Some(hit) = t.resoluciones_nombre.get(&clave) {
            return hit.clone();
        }
    }
    enum Paso19fn {
        Directo(Option<String>),
        Compilada(Vec<String>, Vec<String>),
    }
    let paso = {
        let t = ts.as_deref_mut()?;
        let por_imports = if spec.starts_with('#') {
            t.resolver_imports(rel, spec, &g.by_file)
        } else {
            None
        };
        if let Some(hit) = por_imports {
            Paso19fn::Directo(Some(hit))
        } else if let Some(hit) = t.resolver_paquete_entradas(spec, &g.by_file) {
            Paso19fn::Directo(Some(hit))
        } else if let Some(hit) = t.resolver_alias_ts(rel, spec, &g.by_file) {
            Paso19fn::Directo(Some(hit))
        } else {
            match t.candidatas_compilada_19fn(spec, &g.by_file) {
                None => Paso19fn::Directo(t.resolver_paquete_respaldo(spec, &g.by_file)),
                Some((punto1, grupos)) => {
                    let mut punto2: Vec<String> = Vec::new();
                    for grupo in grupos {
                        for f in grupo {
                            if !punto2.contains(&f) {
                                punto2.push(f);
                            }
                        }
                    }
                    Paso19fn::Compilada(punto1, punto2)
                }
            }
        }
    };
    let respaldo = |ts: &mut Option<&mut TsCtx>| -> Option<String> {
        ts.as_deref_mut()
            .and_then(|t| t.resolver_paquete_respaldo(spec, &g.by_file))
    };
    let out = match paso {
        Paso19fn::Directo(o) => o,
        Paso19fn::Compilada(punto1, punto2) => {
            if nombre == "*" {
                if let Some(hit) = punto1.first() {
                    Some(hit.clone())
                } else if punto2.len() == 1 {
                    Some(punto2[0].clone())
                } else {
                    respaldo(ts)
                }
            } else {
                let en_curso = ts.as_deref_mut().is_some_and(|t| {
                    t.filtrando_19fn
                        .contains(&(clave.1.clone(), clave.2.clone()))
                });
                if en_curso {
                    if let Some(hit) = punto1.first() {
                        Some(hit.clone())
                    } else if punto2.len() == 1 {
                        Some(punto2[0].clone())
                    } else {
                        respaldo(ts)
                    }
                } else {
                    if let Some(t) = ts.as_deref_mut() {
                        t.filtrando_19fn.insert((clave.1.clone(), clave.2.clone()));
                    }
                    let elegido = punto1
                        .iter()
                        .find(|f| {
                            exporta_el_nombre_19fn(g, ts, f, nombre, 0, &mut BTreeSet::new())
                        })
                        .cloned()
                        .or_else(|| {
                            let exportan: Vec<String> = punto2
                                .iter()
                                .filter(|f| {
                                    exporta_el_nombre_19fn(
                                        g,
                                        ts,
                                        f,
                                        nombre,
                                        0,
                                        &mut BTreeSet::new(),
                                    )
                                })
                                .cloned()
                                .collect();
                            if exportan.len() == 1 {
                                exportan.into_iter().next()
                            } else {
                                None
                            }
                        });
                    if let Some(t) = ts.as_deref_mut() {
                        t.filtrando_19fn.remove(&(clave.1.clone(), clave.2.clone()));
                    }
                    match elegido {
                        Some(hit) => Some(hit),
                        None => respaldo(ts),
                    }
                }
            }
        }
    };
    if let Some(t) = ts.as_deref_mut() {
        t.resoluciones_nombre.insert(clave, out.clone());
    }
    out
}

/// T-RUST-19FN (devolución 1): `true` cuando `archivo` exporta
/// `nombre` —él mismo o por sus reexportes—, siguiendo la cadena con
/// el tope de 19C y sin revisitar pares. `default` vale por el export
/// default (directo o reexportado); `*` (el módulo entero) vale
/// cuando el archivo exporta algo o reexporta. Sin listas de export
/// en el archivo (fuera de los módulos ES) vale el símbolo directo,
/// como en la cadena de 19C.
fn exporta_el_nombre_19fn(
    g: &Graph,
    ts: &mut Option<&mut TsCtx>,
    archivo: &str,
    nombre: &str,
    prof: usize,
    vistos: &mut BTreeSet<(String, String)>,
) -> bool {
    if prof > TOPE_REEXPORT || !vistos.insert((archivo.to_owned(), nombre.to_owned())) {
        return false;
    }
    if nombre == "*" {
        if g.named_exports
            .get(archivo)
            .is_some_and(|v| !v.is_empty())
            || g.default_exports.get(archivo).is_some_and(|v| !v.is_empty())
            || ts.as_deref().is_some_and(|t| {
                t.const_exports_19fn
                    .get(archivo)
                    .is_some_and(|set| !set.is_empty())
            })
        {
            return true;
        }
        return g
            .reexports
            .get(archivo)
            .cloned()
            .unwrap_or_default()
            .iter()
            .any(|(exp, orig, spec)| {
                let sig_nombre = if exp == "*" || orig == "*" {
                    "*"
                } else {
                    orig.as_str()
                };
                resolver_spec_ts(archivo, spec, g, ts, Some(sig_nombre))
                    .is_some_and(|sig| {
                        exporta_el_nombre_19fn(g, ts, &sig, sig_nombre, prof + 1, vistos)
                    })
            });
    }
    if nombre == "default" {
        if !directos_por_default(g, archivo).is_empty() {
            return true;
        }
        if ts.as_deref().is_some_and(|t| {
            let (Some(defs), Some(cs)) = (
                g.default_exports.get(archivo),
                t.const_exports_19fn.get(archivo),
            ) else {
                return false;
            };
            !defs.is_empty()
                && (cs.contains("default") || defs.iter().any(|d| cs.contains(d)))
        }) {
            return true;
        }
        if let Some(local) = g.export_aliases.get(archivo).and_then(|m| m.get("default")) {
            if !directos_por_nombre(g, archivo, local).is_empty() {
                return true;
            }
        }
        return g
            .reexports
            .get(archivo)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|(exp, _, _)| exp == "default" || exp == "*")
            .any(|(exp, orig, spec)| {
                let sig_nombre = if exp == "*" {
                    "default"
                } else if orig == "*" {
                    "*"
                } else {
                    orig.as_str()
                };
                resolver_spec_ts(archivo, spec, g, ts, Some(sig_nombre))
                    .is_some_and(|sig| {
                        exporta_el_nombre_19fn(g, ts, &sig, sig_nombre, prof + 1, vistos)
                    })
            });
    }
    if let Some(local) = g.export_aliases.get(archivo).and_then(|m| m.get(nombre)) {
        if g.named_exports
            .get(archivo)
            .is_some_and(|v| v.iter().any(|e| e == local))
            || !directos_por_nombre(g, archivo, local).is_empty()
        {
            return true;
        }
    }
    if g.named_exports
        .get(archivo)
        .is_some_and(|v| v.iter().any(|e| e == nombre))
    {
        return true;
    }
    if ts.as_deref().is_some_and(|t| {
        t.const_exports_19fn
            .get(archivo)
            .is_some_and(|set| set.contains(nombre))
    }) {
        return true;
    }
    let sin_listas = !g.named_exports.contains_key(archivo)
        && !g.default_exports.contains_key(archivo)
        && !g.es_modules.contains(archivo);
    if sin_listas && !directos_por_nombre(g, archivo, nombre).is_empty() {
        return true;
    }
    for (exp, orig, spec) in g.reexports.get(archivo).cloned().unwrap_or_default() {
        let siguiente = if exp == "*" {
            nombre.to_owned()
        } else if exp == nombre {
            if orig == "*" {
                "*".to_owned()
            } else {
                orig.clone()
            }
        } else {
            continue;
        };
        if let Some(sig) = resolver_spec_ts(archivo, &spec, g, ts, Some(&siguiente)) {
            if exporta_el_nombre_19fn(g, ts, &sig, &siguiente, prof + 1, vistos) {
                return true;
            }
        }
    }
    false
}

/// Resuelve `spec` con el memo de `TsCtx` (T-OPT-03); sin contexto, el
/// relativo cae al sondeo léxico y el no relativo no resuelve, como antes.
fn resolver_espec(
    rel: &str,
    spec: &str,
    archivos: &BTreeMap<String, Vec<String>>,
    ts: Option<&mut TsCtx>,
) -> Option<String> {
    match ts {
        Some(t) => t.resolver(rel, spec, archivos),
        None if spec.starts_with("./") || spec.starts_with("../") => {
            resolver_ts_relativo(rel, spec, archivos)
        }
        None => None,
    }
}

/// Ids directos de un símbolo nombrado en un archivo (sin cadena).
fn directos_por_nombre(g: &Graph, archivo: &str, nombre: &str) -> Vec<String> {
    g.by_file
        .get(archivo)
        .into_iter()
        .flatten()
        .filter(|sid| g.symbols.get(*sid).is_some_and(|s| s.name == nombre))
        // Un método no se nombra suelto ni se importa.
        .filter(|sid| !g.dueno.contains_key(*sid))
        .cloned()
        .collect()
}

/// Ids directos del default de un archivo (vía `default_exports`).
fn directos_por_default(g: &Graph, archivo: &str) -> Vec<String> {
    g.default_exports
        .get(archivo)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|nombre| {
            g.by_file.get(archivo)?.iter().find_map(|sid| {
                g.symbols
                    .get(sid)
                    .is_some_and(|s| s.name == nombre && !g.dueno.contains_key(sid))
                    .then(|| sid.clone())
            })
        })
        .collect()
}

/// `true` cuando el archivo lo carga el framework por lugar (T-RUST-19C
/// retorno 2): el stem (base sin extensión) decide, igual que
/// `is_convention_file` (M-474) en `views/homonyms.rs` — `page`, `layout`,
/// `loading`, `not-found`, `error`, `route`, `opengraph-image`,
/// `twitter-image`, cualquier extensión.
fn es_archivo_convenio(rel: &str) -> bool {
    let base = rel.rsplit('/').next().unwrap_or(rel);
    let stem = base.split('.').next().unwrap_or(base);
    matches!(
        stem,
        "page"
            | "layout"
            | "loading"
            | "not-found"
            | "error"
            | "route"
            | "opengraph-image"
            | "twitter-image"
    )
}

/// T-RUST-19EY: a qué declaración de constante llega un nombre
/// exportado, siguiendo la cadena de reexports (alias, `default`,
/// `export *`) hasta el archivo que la declara. El buscado puede ser el
/// nombre local de la tabla o cualquiera de sus nombres exportados.
/// Con tope y sin revisitar pares (un ciclo termina en `None`).
#[allow(clippy::too_many_arguments)]
fn const_destino_19ey(
    g: &Graph,
    tablas: &BTreeMap<String, BTreeMap<String, &mcview_facts::ConstTable>>,
    ts: &mut Option<&mut TsCtx>,
    archivo: &str,
    buscado: &str,
    prof: usize,
    vistos: &mut BTreeSet<(String, String)>,
) -> Option<(String, String)> {
    if prof > TOPE_REEXPORT {
        return None;
    }
    if !vistos.insert((archivo.to_owned(), buscado.to_owned())) {
        return None;
    }
    if let Some(mapa) = tablas.get(archivo) {
        if let Some(t) = mapa.get(buscado) {
            return Some((archivo.to_owned(), t.name.clone()));
        }
        for t in mapa.values() {
            if t.exports.iter().any(|e| e == buscado) {
                return Some((archivo.to_owned(), t.name.clone()));
            }
        }
    }
    if buscado == "default" {
        if let Some(nombres) = g.default_exports.get(archivo) {
            if let Some(mapa) = tablas.get(archivo) {
                for nm in nombres {
                    if let Some(t) = mapa.get(nm) {
                        return Some((archivo.to_owned(), t.name.clone()));
                    }
                }
            }
        }
    }
    if buscado == "*" {
        return None;
    }
    let reexps = g.reexports.get(archivo).cloned().unwrap_or_default();
    for (exp, orig, spec) in reexps {
        let nuevo = if exp == "*" {
            buscado.to_owned()
        } else if exp == buscado {
            orig.clone()
        } else {
            continue;
        };
        if nuevo == "*" {
            continue;
        }
        let Some(sig) = resolver_spec_ts(archivo, &spec, g, ts, Some(nuevo.as_str())) else {
            continue;
        };
        if let Some(hit) = const_destino_19ey(g, tablas, ts, &sig, &nuevo, prof + 1, vistos) {
            return Some(hit);
        }
    }
    None
}

/// T-RUST-19EY: resuelve un miembro tal como está escrito en `archivo`
/// (definidor de la tabla): namespace por especificador, nombre pelado
/// contra tabla local o importada (un import que no resuelve a un
/// archivo del proyecto —un paquete— no nombra a ningún homónimo
/// propio), y por último símbolo del mismo
/// archivo (con caída global solo fuera de módulos ES, como `refer`).
#[allow(clippy::too_many_arguments)]
fn resolver_miembro_19ey(
    g: &Graph,
    idx: &ResolveIndex,
    tablas: &BTreeMap<String, BTreeMap<String, &mcview_facts::ConstTable>>,
    imports: &BTreeMap<String, BTreeMap<String, (String, String)>>,
    ts: &mut Option<&mut TsCtx>,
    archivo: &str,
    miembro: &mcview_facts::ConstMember,
) -> valores::Nombrado {
    let por_nombre_global = |nombre: &str| -> Vec<String> {
        g.by_name
            .get(nombre)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|sid| {
                g.top_level.contains(sid)
                    && g.symbols
                        .get(sid)
                        .is_some_and(|s| misma_familia(&s.file, "typescript"))
            })
            .collect()
    };
    if !miembro.spec.is_empty() {
        let Some(sig) = resolver_spec_ts(archivo, &miembro.spec, g, ts, Some(miembro.name.as_str()))
        else {
            return valores::Nombrado::Simbolos([].into());
        };
        if let Some(dest) =
            const_destino_19ey(g, tablas, ts, &sig, &miembro.name, 0, &mut BTreeSet::new())
        {
            return valores::Nombrado::Valor(dest);
        }
        return valores::Nombrado::Simbolos(destinos_por_cadena(
            g, idx, ts, &sig, &miembro.name,
        ).into());
    }
    if tablas
        .get(archivo)
        .is_some_and(|m| m.contains_key(&miembro.name))
    {
        return valores::Nombrado::Valor((archivo.to_owned(), miembro.name.clone()));
    }
    if let Some((importado, spec)) = imports
        .get(archivo)
        .and_then(|m| m.get(&miembro.name))
        .cloned()
    {
        if let Some(sig) = resolver_spec_ts(archivo, &spec, g, ts, Some(importado.as_str())) {
            if let Some(dest) =
                const_destino_19ey(g, tablas, ts, &sig, &importado, 0, &mut BTreeSet::new())
            {
                return valores::Nombrado::Valor(dest);
            }
            return valores::Nombrado::Simbolos(destinos_por_cadena(
                g, idx, ts, &sig, &importado,
            ).into());
        }
        return valores::Nombrado::Simbolos([].into());
    }
    let directos = directos_por_nombre(g, archivo, &miembro.name);
    if !directos.is_empty() || g.es_modules.contains(archivo) {
        return valores::Nombrado::Simbolos(directos.into());
    }
    let mut globales = por_nombre_global(&miembro.name);
    if mcview_extract::is_javascript_path(archivo) {
        // Un script `.js` solo ve ambientales y topes de otros scripts.
        globales.retain(|sid| {
            g.symbols.get(sid).is_some_and(|s| {
                !g.es_modules.contains(&s.file)
                    || g.ambient.contains(&(s.file.clone(), s.name.clone()))
            })
        });
    }
    valores::Nombrado::Simbolos(globales.into())
}

/// The values of the TypeScript and JavaScript files (T-RUST-19EY): what
/// each `const` names and who uses it in execution (`const_uses`), own,
/// imported or through a namespace.
fn valores_ts(
    g: &Graph,
    idx: &ResolveIndex,
    facts_by_file: &BTreeMap<String, FileFacts>,
    ts: &mut Option<&mut TsCtx>,
) -> valores::Valores {
    let mut tablas: BTreeMap<String, BTreeMap<String, &mcview_facts::ConstTable>> =
        BTreeMap::new();
    let mut imports: BTreeMap<String, BTreeMap<String, (String, String)>> = BTreeMap::new();
    for (rel, facts) in facts_by_file {
        let es_ts = mcview_extract::language_family_for_path(rel) != Some("python");
        if es_ts && !facts.const_tables.is_empty() {
            let mapa = tablas.entry(rel.clone()).or_default();
            for t in &facts.const_tables {
                mapa.entry(t.name.clone()).or_insert(t);
            }
        }
        if !facts.imports.is_empty() {
            imports.insert(
                rel.clone(),
                facts
                    .imports
                    .iter()
                    .map(|(k, b)| (k.clone(), (b.imported.clone(), b.spec.clone())))
                    .collect(),
            );
        }
    }
    let mut out = valores::Valores::default();
    if tablas.is_empty() {
        return out;
    }
    for (rel, mapa) in &tablas {
        for (nombre, tabla) in mapa {
            let miembros = tabla
                .members
                .iter()
                .map(|m| valores::Miembro {
                    line: m.line,
                    name: m.name.as_str().into(),
                    // Vuelta 4: la clave escrita de la pieza, tal cual
                    // (vacía en un miembro sin pieza).
                    clave: m.key.as_str().into(),
                    es: resolver_miembro_19ey(g, idx, &tablas, &imports, ts, rel, m),
                })
                .collect();
            out.miembros.insert((rel.clone(), nombre.clone()), miembros);
            if tabla.opaque {
                out.opacas.insert((rel.clone(), nombre.clone()));
            }
            // T-RUST-19HD (vuelta 3): la raíz anotada por el extractor
            // se resuelve una vez por tabla. Un símbolo directo con ese
            // nombre en el archivo definidor manda (la raíz ejecutada
            // es ese símbolo, aunque el destino tenga además su tabla
            // de piezas); sin directo, el mismo resolver de miembros
            // (importado, otra tabla, global) — salvo que la raíz sea
            // la propia tabla, que no se resuelve a sí misma.
            if !tabla.root.is_empty() {
                let directos = directos_por_nombre(g, rel, &tabla.root);
                let es = if !directos.is_empty() {
                    valores::Nombrado::Simbolos(directos.into())
                } else if tabla.root == *nombre {
                    valores::Nombrado::Simbolos([].into())
                } else {
                    resolver_miembro_19ey(
                        g,
                        idx,
                        &tablas,
                        &imports,
                        ts,
                        rel,
                        &mcview_facts::ConstMember {
                            name: tabla.root.clone(),
                            line: tabla.line,
                            ..Default::default()
                        },
                    )
                };
                out.raices.insert((rel.clone(), nombre.clone()), es);
            }
        }
    }
    // T-RUST-19FJ: una constante exportada por un paquete propio se usa
    // en cientos de sitios; su definición se busca una vez por (archivo,
    // nombre).
    let mut definidas: BTreeMap<valores::Clave, Option<valores::Clave>> = BTreeMap::new();
    let mut definir = |ts: &mut Option<&mut TsCtx>, sig: String, nombre: &str| {
        definidas
            .entry((sig, nombre.to_owned()))
            .or_insert_with_key(|(sig, nombre)| {
                const_destino_19ey(g, &tablas, ts, sig, nombre, 0, &mut BTreeSet::new())
            })
            .clone()
    };
    // T-RUST-19HD (vuelta 5, P1): una pieza escrita en cualquier archivo
    // (`api.uno = …`, `[api.uno] = …`, `delete api.uno`,
    // `Object.assign(api, …)` desde otro archivo) deja la tabla sin
    // acotar en ninguna parte: opaca como el spread de la vuelta 2.
    for (rel, facts) in facts_by_file {
        for nombre in &facts.mutated_consts {
            let valor = if tablas.get(rel).is_some_and(|m| m.contains_key(nombre)) {
                Some((rel.clone(), nombre.clone()))
            } else if let Some((importado, spec)) =
                imports.get(rel).and_then(|m| m.get(nombre))
            {
                resolver_spec_ts(rel, spec, g, ts, Some(importado.as_str()))
                    .and_then(|sig| definir(ts, sig, importado))
            } else {
                None
            };
            if let Some(clave) = valor {
                out.opacas.insert(clave);
            }
        }
    }
    for (rel, facts) in facts_by_file {
        // T-RUST-19HD (vuelta 3): una ejecución pelada (`<Caja/>`,
        // `Caja()`, `new Caja()`, `</Caja>`) ya viaja marcada como
        // llamada en los `ref_sites` del archivo; cruzarla aquí por
        // (línea, nombre) acota el uso a la raíz del `Object.assign`
        // de la tabla sin tocar los hechos de extracción. Leer el
        // valor entero en la misma línea colisiona como siempre por
        // línea, igual que las piezas de la vuelta 1. Vuelta 5: la
        // extracción marca esa colisión (`const_use_collisions`: ejecución
        // pelada y lectura entera del mismo nombre en la misma línea) y
        // aquí queda entero, como hoy.
        let llamadas: BTreeSet<(u32, &str)> = facts
            .ref_sites
            .iter()
            .filter(|s| s.is_call)
            .map(|s| (s.line, s.name.as_str()))
            .collect();
        let colisiones: BTreeSet<(u32, &str)> = facts
            .const_use_collisions
            .iter()
            .map(|c| (c.line, c.name.as_str()))
            .collect();
        for uso in &facts.const_uses {
            if uso.spec.is_empty()
                && idx
                    .owner(rel, uso.line as i64)
                    .and_then(|o| idx.locales(o))
                    .is_some_and(|ligados| ligados.contains(&uso.name))
            {
                continue;
            }
            let valor = if !uso.spec.is_empty() {
                resolver_spec_ts(rel, &uso.spec, g, ts, Some(uso.name.as_str()))
                    .and_then(|sig| definir(ts, sig, &uso.name))
            } else if tablas.get(rel).is_some_and(|m| m.contains_key(&uso.name)) {
                Some((rel.clone(), uso.name.clone()))
            } else if let Some((importado, spec)) =
                imports.get(rel).and_then(|m| m.get(&uso.name))
            {
                resolver_spec_ts(rel, spec, g, ts, Some(importado.as_str()))
                    .and_then(|sig| definir(ts, sig, importado))
            } else {
                None
            };
            if let Some(valor) = valor {
                out.usos.push(valores::Uso {
                    rel: rel.clone(),
                    line: uso.line,
                    name: uso.name.clone(),
                    valor,
                    member: uso.member.clone(),
                    root_only: uso.member.is_empty()
                        && llamadas.contains(&(uso.line, uso.name.as_str()))
                        && !colisiones.contains(&(uso.line, uso.name.as_str())),
                });
            }
        }
    }
    out
}

/// Sigue la cadena de reexports desde `primero` buscando `importado`
/// (T-RUST-19C retorno 1): explícitos con alias y `default`, `export *`
/// (todos los nombrados, nunca default) y `export * as ns`. Con tope de
/// profundidad y sin ciclos. Vacío cuando el barrel no lo reexporta: el
/// llamante no debe caer al pase global (fail-closed).
///
/// Con contexto, el resultado se recuerda por (archivo, importado).
fn destinos_por_cadena(
    g: &Graph,
    idx: &ResolveIndex,
    ts: &mut Option<&mut TsCtx>,
    primero: &str,
    importado: &str,
) -> Vec<String> {
    if let Some(hit) = ts
        .as_deref()
        .and_then(|c| c.cadenas.get(primero))
        .and_then(|m| m.get(importado))
    {
        return hit.clone();
    }
    let destinos = seguir_cadena(g, idx, ts, primero, importado);
    if let Some(c) = ts.as_deref_mut() {
        c.cadenas
            .entry(primero.to_owned())
            .or_default()
            .insert(importado.to_owned(), destinos.clone());
    }
    destinos
}

/// El recorrido de [`destinos_por_cadena`], sin memoria.
fn seguir_cadena(
    g: &Graph,
    idx: &ResolveIndex,
    ts: &mut Option<&mut TsCtx>,
    primero: &str,
    importado: &str,
) -> Vec<String> {
    use std::collections::VecDeque;
    let mut vistos: BTreeSet<(String, String)> = BTreeSet::new();
    let mut cola: VecDeque<(String, String, usize)> = VecDeque::new();
    cola.push_back((primero.to_owned(), importado.to_owned(), 0));
    let mut destinos: BTreeSet<String> = BTreeSet::new();
    while let Some((arch, buscado, prof)) = cola.pop_front() {
        if prof > TOPE_REEXPORT {
            continue;
        }
        if !vistos.insert((arch.clone(), buscado.clone())) {
            continue;
        }
        // `*` como buscado = recolectar todo lo exportado del módulo
        // (viene de `export * as ns`): suma lo exportado y sigue las
        // estrellas y los explícitos del blanco.
        if buscado == "*" {
            if let Some(lst) = g.by_file.get(&arch) {
                for sid in lst {
                    if let Some(s) = g.symbols.get(sid) {
                        if idx.es_exportado(&arch, &s.name) && !g.dueno.contains_key(sid) {
                            destinos.insert(sid.clone());
                        }
                    }
                }
            }
            let reexps = g.reexports.get(&arch).cloned().unwrap_or_default();
            for (exp, orig, spec) in reexps {
                let siguiente = if exp == "*" || orig == "*" {
                    "*"
                } else {
                    orig.as_str()
                };
                let Some(sig) = resolver_spec_ts(&arch, &spec, g, ts, Some(siguiente)) else {
                    continue;
                };
                cola.push_back((sig, siguiente.to_owned(), prof + 1));
            }
            continue;
        }
        if buscado == "default" {
            let directos = directos_por_default(g, &arch);
            if !directos.is_empty() {
                destinos.extend(directos);
                continue;
            }
            let reexps = g.reexports.get(&arch).cloned().unwrap_or_default();
            for (exp, orig, spec) in reexps {
                if exp != "default" {
                    continue;
                }
                if orig == "*" {
                    // `export * as default from`: el espacio vale como módulo.
                    let Some(sig) = resolver_spec_ts(&arch, &spec, g, ts, Some("*")) else {
                        continue;
                    };
                    cola.push_back((sig, "*".to_owned(), prof + 1));
                    continue;
                }
                let Some(sig) = resolver_spec_ts(&arch, &spec, g, ts, Some(orig.as_str())) else {
                    continue;
                };
                cola.push_back((sig, orig, prof + 1));
            }
            // `export * from` nunca reexporta default: no se sigue.
            continue;
        }
        // Nombrado. T-RUST-19FF (punto 3): `export { a as b }` en el
        // propio archivo — el importado `b` nombra al símbolo local `a`.
        if let Some(local) = g
            .export_aliases
            .get(&arch)
            .and_then(|m| m.get(&buscado))
            .cloned()
        {
            let directos = directos_por_nombre(g, &arch, &local);
            if !directos.is_empty() {
                destinos.extend(directos);
                continue;
            }
        }
        let directos = directos_por_nombre(g, &arch, &buscado);
        if !directos.is_empty() {
            destinos.extend(directos);
            continue;
        }
        let reexps = g.reexports.get(&arch).cloned().unwrap_or_default();
        for (exp, orig, spec) in reexps {
            if exp == "*" {
                // `export * from`: mismo nombre en el blanco.
                let Some(sig) =
                    resolver_spec_ts(&arch, &spec, g, ts, Some(buscado.as_str())) else {
                    continue;
                };
                cola.push_back((sig, buscado.clone(), prof + 1));
            } else if exp == buscado {
                let siguiente = if orig == "*" { "*" } else { orig.as_str() };
                let Some(sig) = resolver_spec_ts(&arch, &spec, g, ts, Some(siguiente)) else {
                    continue;
                };
                if orig == "*" {
                    // `export * as ns` donde `ns == buscado`: el espacio
                    // vale como uso de todo el módulo blanco.
                    cola.push_back((sig, "*".to_owned(), prof + 1));
                } else {
                    cola.push_back((sig, orig, prof + 1));
                }
            }
        }
    }
    destinos.into_iter().collect()
}

/// The file `buscado` stands for when the chain from `primero` exports it as
/// a whole module (`export * as buscado from "./x"`). `None` when it is
/// anything else, or defined on the way. `importados` also follows
/// `import * as x` that the file exports later.
fn espacio_por_cadena(
    g: &Graph,
    ts: &mut Option<&mut TsCtx>,
    primero: &str,
    buscado: &str,
    importados: bool,
) -> Option<String> {
    let mut vistos: BTreeSet<(String, String)> = BTreeSet::new();
    let mut pila = vec![(primero.to_owned(), buscado.to_owned(), 0)];
    while let Some((arch, nombre, prof)) = pila.pop() {
        if prof > TOPE_REEXPORT || !vistos.insert((arch.clone(), nombre.clone())) {
            continue;
        }
        if !directos_por_nombre(g, &arch, &nombre).is_empty() {
            return None;
        }
        if importados {
            let local = g.export_aliases.get(&arch).and_then(|m| m.get(&nombre));
            let local = local.unwrap_or(&nombre);
            if let Some(spec) = g.ns_imports.get(&arch).and_then(|m| m.get(local)) {
                if let Some(sig) = resolver_spec_ts(&arch, spec, g, ts, Some("*")) {
                    return Some(sig);
                }
            }
        }
        for (exp, orig, spec) in g.reexports.get(&arch).cloned().unwrap_or_default() {
            let espacio = exp == nombre && orig == "*";
            if !espacio && exp != nombre && (exp != "*" || nombre == "default") {
                continue;
            }
            let sigue = if exp == "*" { nombre.clone() } else { orig };
            if let Some(sig) = resolver_spec_ts(&arch, &spec, g, ts, Some(&sigue)) {
                if espacio {
                    return Some(sig);
                }
                pila.push((sig, sigue, prof + 1));
            }
        }
    }
    None
}

/// T-RUST-19FG (punto 4): `true` cuando el nombre `nombre` no lo define
/// ningún archivo propio de la cadena que sale de `primero` (un barril
/// con `export *` a otros archivos propios, siguiendo estrellas y
/// reexportaciones explícitas del nombre hasta el tope de 19C) y la
/// única fuente que queda es un paquete externo con certeza (19FA):
/// un `export * from` o una reexportación explícita a ese paquete. Si
/// un archivo propio define el nombre, gana el propio (`false`). Ante
/// la duda —una fuente que no resuelve y no es externa con certeza,
/// un `export * as ns`, el tope de cadena— `false`: como hoy.
fn barrel_solo_externo(
    g: &Graph,
    ts: &mut Option<&mut TsCtx>,
    primero: &str,
    nombre: &str,
) -> bool {
    use std::collections::VecDeque;
    let mut vistos: BTreeSet<(String, String)> = BTreeSet::new();
    let mut cola: VecDeque<(String, String, usize)> = VecDeque::new();
    cola.push_back((primero.to_owned(), nombre.to_owned(), 0));
    let mut hay_externo = false;
    while let Some((arch, buscado, prof)) = cola.pop_front() {
        if prof > TOPE_REEXPORT {
            return false;
        }
        if !vistos.insert((arch.clone(), buscado.clone())) {
            continue;
        }
        if !directos_por_nombre(g, &arch, &buscado).is_empty() {
            return false;
        }
        for (exp, orig, spec) in g.reexports.get(&arch).cloned().unwrap_or_default() {
            let es_fuente = exp == "*" || exp == buscado;
            if !es_fuente {
                continue;
            }
            if exp == buscado && orig == "*" {
                return false;
            }
            let siguiente = if exp == "*" {
                buscado.clone()
            } else {
                orig.clone()
            };
            match resolver_spec_ts(&arch, &spec, g, ts, Some(siguiente.as_str())) {
                Some(sig) => {
                    cola.push_back((sig, siguiente, prof + 1));
                }
                None => {
                    let ext = ts
                        .as_deref_mut()
                        .is_some_and(|t| t.es_externo_cierto(&arch, &spec));
                    if ext {
                        hay_externo = true;
                    } else {
                        return false;
                    }
                }
            }
        }
    }
    hay_externo
}

/// T-RUST-19FK (punto 3): `true` cuando `nombre` lo define un símbolo
/// de nivel superior del archivo `primero` o de algún archivo que la
/// cadena de reexportaciones de ese archivo alcanza (estrella,
/// explícita o por namespace: `export * as ns`), siguiendo las
/// reexportaciones con tope y sin ciclos. Es la prueba de que un
/// receptor marcado con ese especificador sí lleva al destino
/// (`ns.f()`, también por una cadena de namespace); si ningún
/// archivo de la cadena define el nombre, el receptor es un valor
/// importado (objeto, enum, instancia) y el acceso no es firme para
/// el homónimo de otro archivo. Ante la duda —la cadena supera el
/// tope— `true`: como hasta hoy. Memoizado en el contexto.
fn nombre_definido_en_cadena(
    g: &Graph,
    ts: &mut Option<&mut TsCtx>,
    primero: &str,
    nombre: &str,
) -> bool {
    let clave = (primero.to_owned(), nombre.to_owned());
    if let Some(hit) = ts.as_deref().and_then(|c| c.definidos.get(&clave)) {
        return *hit;
    }
    let definido = {
        use std::collections::VecDeque;
        // T-RUST-19FK retorno (caso 2): el nombre buscado viaja por la
        // cadena y un reexporte con alias (`export { f as efe } from
        // "…"`) lo traduce al nombre original en el archivo destino.
        // El resto de los reexportes se sigue como hasta hoy (estrella
        // y namespace conservan el nombre buscado).
        let mut vistos: BTreeSet<(String, String)> = BTreeSet::new();
        let mut cola: VecDeque<(String, String, usize)> = VecDeque::new();
        cola.push_back((primero.to_owned(), nombre.to_owned(), 0));
        let mut hallado = false;
        while let Some((arch, buscado, prof)) = cola.pop_front() {
            if prof > TOPE_REEXPORT {
                hallado = true;
                break;
            }
            if !vistos.insert((arch.clone(), buscado.clone())) {
                continue;
            }
            let por_alias = g
                .export_aliases
                .get(&arch)
                .and_then(|m| m.get(&buscado))
                .is_some_and(|local| {
                    directos_por_nombre(g, &arch, local)
                        .iter()
                        .any(|sid| g.top_level.contains(sid))
                });
            if por_alias
                || directos_por_nombre(g, &arch, &buscado)
                    .iter()
                    .any(|sid| g.top_level.contains(sid))
            {
                hallado = true;
                break;
            }
            for (exp, orig, spec) in g.reexports.get(&arch).cloned().unwrap_or_default() {
                let siguiente = if exp == buscado && orig != "*" {
                    orig.clone()
                } else {
                    buscado.clone()
                };
                let Some(sig) =
                    resolver_spec_ts(&arch, &spec, g, ts, Some(siguiente.as_str())) else {
                    continue;
                };
                cola.push_back((sig, siguiente, prof + 1));
            }
        }
        hallado
    };
    if let Some(c) = ts.as_deref_mut() {
        c.definidos.insert(clave, definido);
    }
    definido
}

/// Arista de import estático no relativo (T-RUST-19B): el especificador ya
/// viaja resuelto en `path` por la fila TS y aquí se mapea al archivo vía
/// tsconfig. Devuelve verdadero cuando el spec resolvió a un archivo
/// conocido (arista o fail-closed si el nombre no está en él: el import
/// nombra ESE archivo, nunca el pase global); falso sin tsconfig aplicable
/// o sin calce (el llamante cae al pase por nombre, como hoy).
/// T-RUST-19C retorno 1: el nombre se busca por la cadena de reexports
/// (alias, `default`, `export *`, `export * as ns`).
#[allow(clippy::too_many_arguments)]
fn refer_ts_estatico(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    name: &str,
    line: i64,
    fuerza: f64,
    lexico: bool,
    spec: &str,
    alias: Option<&BTreeMap<String, String>>,
    ts: &mut TsCtx,
    es_llamada: bool,
) -> bool {
    let importado = alias
        .and_then(|a| a.get(name))
        .map(|s| s.as_str())
        .unwrap_or(name);
    if importado == "*" {
        return false;
    }
    let mut ts_opt: Option<&mut TsCtx> = Some(&mut *ts);
    let Some(archivo) = resolver_spec_ts(rel, spec, g, &mut ts_opt, Some(importado)) else {
        return false;
    };
    if lexico {
        if let Some(src) = idx.owner(rel, line) {
            if idx.locales(src).is_some_and(|bound| bound.contains(name)) {
                return true;
            }
        }
    }
    // `ts_opt` sigue vivo en el llamante vía reborrow del `&mut`.
    let destinos = sym_ids(
        idx,
        destinos_por_cadena(g, idx, &mut ts_opt, &archivo, importado),
    );
    emitir_ts_resuelto(
        out,
        rel,
        line,
        fuerza,
        name,
        &destinos,
        es_llamada,
        prueba_import(spec, importado, name),
    );
    true
}

/// T-RUST-19GB enmienda 1: la prueba `imp|...` de un import, con el
/// módulo tal como está escrito en el llamante, el nombre importado y
/// el local si difieren. Sin especificador útil no hay prueba.
fn prueba_import(spec: &str, importado: &str, local: &str) -> Option<String> {
    if spec.is_empty()
        || spec.contains('|')
        || importado.contains('|')
        || local.contains('|')
    {
        None
    } else {
        Some(format!("imp|{spec}|{importado}|{local}"))
    }
}

/// T-RUST-19GB: el sitio va detrás de un punto (`x.m()`) y se decidió
/// por el nombre, sin saber qué es `x`. No prueba el enlace: hace que
/// la frase diga lo que falta comprobar.
fn prueba_sin_receptor(lexico: bool) -> Option<String> {
    (!lexico).then(|| "sinrecv".to_owned())
}

/// Emite la arista hacia símbolos ya resueltos de un módulo (dueño o
/// `module_refs` a nivel de archivo), con la misma cola que `refer`:
/// destino único ⇒ firme y orden de llamada. `prueba` es el import
/// que esta rama ya resolvió (T-RUST-19GB enmienda 1), si lo hay.
fn emitir_ts_resuelto(
    out: &mut BuildOut<'_>,
    rel: &str,
    line: i64,
    fuerza: f64,
    name: &str,
    destinos: &[SymId],
    es_llamada: bool,
    prueba: Option<String>,
) {
    // T-RUST-19BE: el destino salió de resolver el módulo/spec — ruta
    // calificada por el módulo que el import nombra.
    out.set_site_call(es_llamada);
    out.begin_site(name, "qualified-path", None, prueba, false);
    out.emit_ts_resuelto(rel, line, fuerza, destinos);
}

/// Arista de `import()` dinámico (T-RUST-18M): `import("<literal>")` cuenta
/// como uso del módulo y de su export default. Sin literal, sin archivo
/// destino o sin default con nombre no hay arista: `import(nombre)` no
/// revive nada. El destino único da evidencia firme, con la misma cola
/// que `refer` (arista del dueño o `module_refs` a nivel de archivo).
///
/// T-RUST-18V: con `name` no vacío el sitio es un literal de texto en un
/// archivo que indexa dinámicamente el módulo (`controller[name]` +
/// `"listDomainsHandler"`): cuenta como uso del símbolo de ese nombre
/// definido en el módulo resuelto, y de nada más. Sin símbolo homónimo en
/// el módulo no hay arista (el texto no cae al pase global por nombre).
/// Como el contrato no marca qué es export y qué es ayuda interna, casa
/// con cualquier símbolo del módulo; el alcance al módulo importado es lo
/// que acota el ruido.
/// T-RUST-19C retorno 1: el nombre (o el default con `name` vacío) se
/// busca por la cadena de reexports del módulo.
/// Solo recibe `literal` relativo: `resolve` manda los no relativos (`@/…`,
/// pelado) a `refer_ts_estatico`.
fn refer_ts_dinamico(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    name: &str,
    line: i64,
    fuerza: f64,
    literal: &str,
    ts: &mut Option<&mut TsCtx>,
    es_llamada: bool,
) {
    if literal.is_empty() {
        return;
    }
    let buscado = if name.is_empty() { "default" } else { name };
    let Some(archivo) = resolver_spec_ts(rel, literal, g, ts, Some(buscado)) else {
        return;
    };
    let destinos = sym_ids(idx, destinos_por_cadena(g, idx, ts, &archivo, buscado));
    emitir_ts_resuelto(
        out,
        rel,
        line,
        fuerza,
        name,
        &destinos,
        es_llamada,
        prueba_import(literal, "", ""),
    );
}

/// Filtro por nombre de la fila TypeScript (T-RUST-19C): si el llamante es
/// módulo ES y si el nombre está importado en él. `None` fuera de
/// TypeScript (Rust/Python: idéntico a hoy). `lexico` distingue la lectura
/// simple (`m`, `f()`) del acceso calificado (`m.x`, `m["x"]`): el acceso
/// calificado ya viene acotado por el objeto (el receptor nombra el módulo)
/// y resuelve por nombre como hoy — la regla 0 recorta solo la lectura
/// simple no importada del módulo.
struct TsFiltro {
    es_modulo: bool,
    importado: bool,
    lexico: bool,
    /// T-RUST-19FA: el nombre viene de un paquete externo con certeza
    /// (`TsCtx::es_externo_cierto`): solo sobreviven los destinos del
    /// mismo archivo (una función local homónima sigue recibiendo sus
    /// usos); ningún símbolo de otro archivo recibe el sitio.
    externo: bool,
    /// Miembro de un valor cualquiera en un `.js` (`valor.nombre`): un
    /// valor no lleva a la variable suelta de otro script. La excepción,
    /// el objeto global (`window.nombre`), la descarta el llamante.
    miembro_js: bool,
}

/// T-RUST-19C: el pase global por nombre de la fila TypeScript (reglas 0
/// y 2). El mismo archivo siempre vale; fuera de él: sin nombres de una
/// letra no importados, sin locales (no topes, o topes no exportados de
/// un módulo y no ambientales) y —si la lectura es simple y el llamante
/// es módulo— solo ambientales o topes de scripts. El acceso calificado
/// (`m.x`, `m["x"]`: `lexico == false`) abraza topes exportados del
/// módulo destino como hoy (18V): ya viene acotado por el receptor.
/// Un nombre importado abraza como hoy (el módulo ya acotó o falló su
/// resolución).
///
/// T-OPT-03: el predicado sobre un candidato externo ya no consulta el
/// `Graph` por cadena; `ResolveIndex` trae las propiedades por símbolo y
/// memoiza el resultado por (nombre, banderas), y aquí solo se separa el
/// archivo propio (que siempre vale) y se conserva el orden de `targets`.
fn filtrar_ts(
    idx: &ResolveIndex,
    rel: &str,
    name: &str,
    clave: u32,
    targets: &[SymId],
    f: &TsFiltro,
) -> Vec<SymId> {
    let rel_id = idx.file_sym(rel);
    let mut mismos: Vec<SymId> = Vec::new();
    // Un nombre suelto nunca es un método.
    let libres: Vec<SymId>;
    let targets = if f.lexico && targets.iter().any(|&t| idx.es_metodo(t)) {
        libres = targets.iter().copied().filter(|&t| !idx.es_metodo(t)).collect();
        &libres[..]
    } else {
        targets
    };
    // T-RUST-19FA: paquete externo con certeza — el sitio no llega a
    // ningún símbolo de otro archivo, ni firme ni ambiguo; los del
    // propio archivo quedan como hoy.
    if f.externo {
        mismos.extend(
            targets
                .iter()
                .copied()
                .filter(|&t| idx.file_of(t) == rel_id),
        );
        return mismos;
    }
    if f.importado {
        let mut fuera: Vec<SymId> = Vec::new();
        for &t in targets {
            if idx.file_of(t) == rel_id {
                mismos.push(t);
            } else {
                fuera.push(t);
            }
        }
        // El módulo no se conoce: el nombre no lleva a lo que otro archivo
        // no exporta. Descartar a los demás no vuelve cierto al que queda.
        let exportados = fuera.iter().filter(|&&t| idx.importable(t)).count();
        if exportados != 1 {
            fuera.retain(|&t| idx.importable(t));
        }
        mismos.extend(fuera);
        return mismos;
    }
    mismos.extend(
        targets
            .iter()
            .copied()
            .filter(|&t| idx.file_of(t) == rel_id),
    );
    // En JavaScript, un nombre suelto declarado en el nivel superior del
    // propio archivo es ese: ningún homónimo de otro archivo compite.
    if f.lexico
        && mcview_extract::is_javascript_path(rel)
        && mismos.iter().any(|&t| idx.top_level(t))
    {
        return mismos;
    }
    let banderas = ResolveIndex::banderas(name.chars().count() == 1, f.es_modulo, f.lexico);
    let externos = idx.candidatos_externos(clave, targets, banderas);
    mismos.extend(
        externos
            .iter()
            .copied()
            .filter(|&t| idx.file_of(t) != rel_id)
            .filter(|&t| !(f.miembro_js && idx.es_suelto_de_script(t))),
    );
    mismos
}

/// Arista de import estático por enlace (T-RUST-19C): el nombre está
/// importado en el llamante (`imports`: local → importado, spec) y el
/// sitio no trae `path` (los no relativos ya viajan anotados por 19B).
/// Resuelve spec→archivo (relativo léxico, resto por tsconfig) y busca el
/// nombre IMPORTADO por la cadena de reexports (retorno 1: alias,
/// `default`, `export *`, `export * as ns`, con tope y sin ciclos).
/// Sin tsconfig aplicable o sin archivo: `false` y el llamante cae al
/// pase global, como hoy. Con archivo conocido: `true` siempre
/// (fail-closed; un `export *` que no reexporta el nombre no revive
/// nada). El nombre sombreado en scope consume sin arista (`true`).
fn refer_ts_importado(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    line: i64,
    name: &str,
    fuerza: f64,
    lexico: bool,
    importado: &str,
    spec: &str,
    mut ts: Option<&mut TsCtx>,
    es_llamada: bool,
) -> bool {
    if lexico {
        if let Some(src) = idx.owner(rel, line) {
            if idx.locales(src).is_some_and(|bound| bound.contains(name)) {
                return true;
            }
        }
    }
    let Some(archivo) = resolver_spec_ts(rel, spec, g, &mut ts, Some(importado)) else {
        return false;
    };
    let destinos = sym_ids(
        idx,
        destinos_por_cadena(g, idx, &mut ts, &archivo, importado),
    );
    emitir_ts_resuelto(
        out,
        rel,
        line,
        fuerza,
        name,
        &destinos,
        es_llamada,
        prueba_import(spec, importado, name),
    );
    true
}

/// T-RUST-19FJ: archivos (rel a root) de un módulo Python escrito como
/// especificador punteado. Relativo (con puntos iniciales): la ruta
/// exacta desde el paquete del llamante, con o sin `__init__.py` — el
/// paquete de un archivo es su carpeta, y el de un `__init__.py`, su
/// propia carpeta. Absoluto: los archivos cuyo sufijo de ruta es ese
/// módulo (raíz de imports en una subcarpeta incluida: `src/pk/impl.py`
/// casa con `pk.impl`).
fn archivos_modulo_py(
    spec: &str,
    desde: &str,
    sufijo: &BTreeMap<String, Vec<String>>,
    existe: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let puntos = spec.chars().take_while(|c| *c == '.').count();
    if puntos == 0 {
        return sufijo.get(spec).cloned().unwrap_or_default();
    }
    let dir = dir_de(desde);
    let mut segs: Vec<&str> = if dir.is_empty() {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    let cortar = puntos - 1;
    if cortar > segs.len() {
        return Vec::new();
    }
    segs.truncate(segs.len() - cortar);
    let resto = &spec[puntos..];
    if !resto.is_empty() {
        segs.extend(resto.split('.'));
    }
    let ruta = segs.join("/");
    let mut out: Vec<String> = Vec::new();
    for cand in [
        if ruta.is_empty() {
            "__init__.py".to_owned()
        } else {
            format!("{ruta}.py")
        },
        if ruta.is_empty() {
            "__init__.py".to_owned()
        } else {
            format!("{ruta}/__init__.py")
        },
    ] {
        if existe(&cand) && !out.contains(&cand) {
            out.push(cand);
        }
    }
    out
}

/// T-RUST-19FJ: a qué declaración de nivel de módulo llega `nombre`
/// buscado en `archivo`, siguiendo la cadena de reexportes de nivel de
/// módulo (`from … import … as nombre`, `from … import *`) hasta quien
/// lo declara. Con visited (un ciclo de reexportes termina en vacío, sin
/// pánico) y sin inventar: un archivo que no declara ni reexporta el
/// nombre no aporta destino.
fn destino_py(
    g: &Graph,
    enlaces: &BTreeMap<String, Vec<mcview_facts::PyImport>>,
    sufijo: &BTreeMap<String, Vec<String>>,
    archivo: &str,
    nombre: &str,
    vistos: &mut BTreeSet<(String, String)>,
) -> Vec<String> {
    let declara = |archivo: &str, nombre: &str| -> Vec<String> {
        g.by_file
            .get(archivo)
            .into_iter()
            .flatten()
            .filter(|sid| {
                g.top_level.contains(*sid)
                    && g.symbols.get(*sid).is_some_and(|s| s.name == nombre)
            })
            .cloned()
            .collect()
    };
    let existe = |a: &str| g.by_file.contains_key(a);
    buscar_py(enlaces, sufijo, &existe, &declara, archivo, nombre, vistos)
}

/// [`destino_py`] for whatever `declara` says a file declares under a name:
/// its symbols or its values.
fn buscar_py<T: Ord>(
    enlaces: &BTreeMap<String, Vec<mcview_facts::PyImport>>,
    sufijo: &BTreeMap<String, Vec<String>>,
    existe: &dyn Fn(&str) -> bool,
    declara: &dyn Fn(&str, &str) -> Vec<T>,
    archivo: &str,
    nombre: &str,
    vistos: &mut BTreeSet<(String, String)>,
) -> Vec<T> {
    if !vistos.insert((archivo.to_owned(), nombre.to_owned())) {
        return Vec::new();
    }
    let directos = declara(archivo, nombre);
    if !directos.is_empty() {
        return directos;
    }
    let mut out: BTreeSet<T> = BTreeSet::new();
    let ligs = || enlaces.get(archivo).into_iter().flatten();
    let nombrados = ligs().filter(|l| l.local == nombre && l.imported != "*");
    let estrella = ligs().filter(|l| l.imported == "*");
    for (l, buscado) in nombrados
        .map(|l| (l, l.imported.as_str()))
        .chain(estrella.map(|l| (l, nombre)))
    {
        for f in archivos_modulo_py(&l.spec, archivo, sufijo, existe) {
            out.extend(buscar_py(enlaces, sufijo, existe, declara, &f, buscado, vistos));
        }
    }
    out.into_iter().collect()
}

/// T-RUST-19FJ: destinos de los enlaces de un sitio marcado
/// (`(especificador, importado)`; importado `"*"` busca el propio nombre
/// del sitio) y si algún módulo resolvió a un archivo del proyecto. Sin
/// destino con módulo resuelto, el llamante no inventa arista.
/// Devuelve además los enlaces que aportaron algún destino, para que
/// la prueba del sitio (T-RUST-19GB) nombre el que de verdad resolvió
/// y no el primero de la lista.
fn resolver_ligaduras_py(
    g: &Graph,
    enlaces: &BTreeMap<String, Vec<mcview_facts::PyImport>>,
    sufijo: &BTreeMap<String, Vec<String>>,
    desde: &str,
    buscado: &str,
    ligaduras: &[(String, String)],
) -> (Vec<String>, bool, Vec<(String, String)>) {
    let mut destinos: BTreeSet<String> = BTreeSet::new();
    let mut resuelto = false;
    let mut aportan: Vec<(String, String)> = Vec::new();
    for (spec, importado) in ligaduras {
        let archivos = archivos_modulo_py(spec, desde, sufijo, &|a| g.by_file.contains_key(a));
        if archivos.is_empty() {
            continue;
        }
        resuelto = true;
        let nombre = if importado == "*" {
            buscado
        } else {
            importado.as_str()
        };
        let mut estos: BTreeSet<String> = BTreeSet::new();
        for f in &archivos {
            let mut vistos = BTreeSet::new();
            estos.extend(destino_py(g, enlaces, sufijo, f, nombre, &mut vistos));
        }
        if !estos.is_empty() {
            aportan.push((spec.clone(), importado.clone()));
            destinos.extend(estos);
        }
    }
    (destinos.into_iter().collect(), resuelto, aportan)
}

/// T-RUST-19FJ: un acceso `modulo.miembro` sobre un módulo absoluto
/// propio (`m.f()`, `impl.f()`, `pk.dom.impl.f()`): la ruta del sitio
/// lleva el módulo ligado más los atributos intermedios, y el miembro
/// es el nombre del sitio. El prefijo de módulo más largo que resuelve
/// a un archivo manda cuando no hay intermedios — con destino (firme si
/// es único) o sin él (el módulo existe pero no declara el miembro: sin
/// arista). Un miembro compuesto (`modulo.Clase.metodo`) no se toca:
/// devuelve `false` y sigue el pase de siempre. `true` = sitio consumido.
#[allow(clippy::too_many_arguments)]
fn resolver_atributo_py(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    enlaces: &BTreeMap<String, Vec<mcview_facts::PyImport>>,
    sufijo: &BTreeMap<String, Vec<String>>,
    rel: &str,
    name: &str,
    line: i64,
    fuerza: f64,
    es_llamada: bool,
    route: &str,
) -> bool {
    let segs: Vec<&str> = route.split('.').collect();
    for k in (1..=segs.len()).rev() {
        let pref = segs[..k].join(".");
        let Some(archivos) = sufijo.get(&pref) else {
            continue;
        };
        if k < segs.len() {
            return false;
        }
        let mut destinos: BTreeSet<String> = BTreeSet::new();
        for f in archivos {
            let mut vistos = BTreeSet::new();
            destinos.extend(destino_py(g, enlaces, sufijo, f, name, &mut vistos));
        }
        if !destinos.is_empty() {
            let destinos = sym_ids(idx, destinos.into_iter().collect());
            emitir_ts_resuelto(
                out,
                rel,
                line,
                fuerza,
                name,
                &destinos,
                es_llamada,
                prueba_import(route, "", ""),
            );
        }
        return true;
    }
    false
}

/// T-RUST-19FJ: la misma resolución para un acceso sobre un módulo
/// ligado por import relativo, cuya ruta completa viaja en el sitio
/// (`.impl.f`, `..x.Clase`): el prefijo relativo más largo que resuelve
/// a un archivo manda, como en [`resolver_atributo_py`].
#[allow(clippy::too_many_arguments)]
fn resolver_atributo_py_rel(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    enlaces: &BTreeMap<String, Vec<mcview_facts::PyImport>>,
    sufijo: &BTreeMap<String, Vec<String>>,
    rel: &str,
    name: &str,
    line: i64,
    fuerza: f64,
    es_llamada: bool,
    route: &str,
) -> bool {
    let puntos = route.chars().take_while(|c| *c == '.').count();
    if puntos == 0 {
        return false;
    }
    let segs: Vec<&str> = route[puntos..].split('.').collect();
    for k in (1..=segs.len()).rev() {
        let spec = format!("{}{}", ".".repeat(puntos), segs[..k].join("."));
        let archivos = archivos_modulo_py(&spec, rel, sufijo, &|a| g.by_file.contains_key(a));
        if archivos.is_empty() {
            continue;
        }
        if k < segs.len() {
            return false;
        }
        let mut destinos: BTreeSet<String> = BTreeSet::new();
        for f in &archivos {
            let mut vistos = BTreeSet::new();
            destinos.extend(destino_py(g, enlaces, sufijo, f, name, &mut vistos));
        }
        if !destinos.is_empty() {
            let destinos = sym_ids(idx, destinos.into_iter().collect());
            emitir_ts_resuelto(
                out,
                rel,
                line,
                fuerza,
                name,
                &destinos,
                es_llamada,
                prueba_import(&spec, "", ""),
            );
        }
        return true;
    }
    false
}

/// T-RUST-19DB: arista de un sitio `globals()["nombre"]` de Python. Solo el
/// símbolo de nivel de módulo `nombre` del mismo archivo puede recibirla, y
/// el recorte por locales no aplica: `globals()` se salta los locales y lee
/// el espacio del módulo.
fn refer_globals_mismo_archivo(
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    line: i64,
    name: &str,
    fuerza: f64,
    es_llamada: bool,
) {
    let snap = out.snap_site(idx.owner(rel, line), line, name, false, es_llamada);
    let Some(lst) = idx.file_syms(rel) else {
        out.finish_site(snap, "unresolved", None);
        return;
    };
    let targets: Vec<SymId> = lst
        .iter()
        .copied()
        .filter(|&sid| idx.top_level(sid) && idx.name(sid) == name)
        .collect();
    if targets.is_empty() {
        out.finish_site(snap, "unresolved", None);
        return;
    }
    let source = idx.owner(rel, line);
    let cuota = fuerza / targets.len() as f64;
    let unambiguous = targets.len() == 1;
    // 19BE rework: a single same-file target is firm, so it is not
    // `by-name-only` (the weak/split label).
    out.begin_site(
        name,
        if unambiguous {
            "same-file"
        } else {
            "by-name-only"
        },
        None,
        None,
        false,
    );
    out.emit_symbol_edges(
        source,
        rel,
        line,
        &targets,
        &[],
        cuota,
        cuota,
        unambiguous,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn refer(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    line: i64,
    name: &str,
    fuerza: f64,
    lexico: bool,
    path: &str,
    alias: Option<&BTreeMap<String, String>>,
    rs_ctx: Option<&RsCtx>,
    rs_uses: &BTreeSet<String>,
    rs_glob: bool,
    ts: Option<&TsFiltro>,
    debil_si_libre: bool,
    receptor_externo: bool,
    es_macro: bool,
    origin: &str,
    sintetica: Option<(String, String)>,
    es_llamada: bool,
    alias_tipos: &TypeAliasIndex,
) {
    if let Some(ctx) = rs_ctx {
        // T-RUST-19FZ: lo escrito se traduce con el renombrado del
        // archivo que lo escribe; lo sintetizado no. La prueba del
        // sitio (T-RUST-19GB) guarda la ruta tal como llegó, antes de
        // traducirla: es la que se lee en el archivo del llamante.
        let ruta_escrita = if lexico && path.contains("::") {
            Some(path)
        } else {
            None
        };
        let path = if lexico {
            ctx.normalizar_ruta_en(Some(rel), path)
        } else {
            ctx.normalizar_ruta(path)
        };
        refer_rust(
            g, idx, out, rel, line, name, fuerza, lexico, &path, alias, ctx, rs_uses, rs_glob,
            es_macro, origin, sintetica, es_llamada, alias_tipos, ruta_escrita,
        );
        return;
    }
    // T-RUST-19BE: foto de entrada/salida para los lenguajes sin
    // receptor tipado; la etiqueta sale de la misma decisión de abajo.
    let snap = out.snap_site(idx.owner(rel, line), line, name, lexico, es_llamada);
    refer_sin_rust(
        g,
        idx,
        out,
        rel,
        line,
        name,
        fuerza,
        lexico,
        path,
        alias,
        ts,
        debil_si_libre,
        receptor_externo,
        es_llamada,
    );
    out.finish_site(snap, "unresolved", None);
}

#[allow(clippy::too_many_arguments)]
fn refer_sin_rust(
    _g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    line: i64,
    name: &str,
    fuerza: f64,
    lexico: bool,
    path: &str,
    alias: Option<&BTreeMap<String, String>>,
    ts: Option<&TsFiltro>,
    debil_si_libre: bool,
    receptor_externo: bool,
    es_llamada: bool,
) {
    // El alias es fallback, nunca override: solo si el nombre directo no resolvió.
    // T-RUST-19FR: el pase ofrece solo candidatos de la familia del sitio.
    let fam_sitio = mcview_extract::language_family_for_path(rel);
    let (clave, targets) = match idx.by_name_targets(name, fam_sitio) {
        Some(hit) => hit,
        None => match alias
            .and_then(|a| a.get(name))
            .and_then(|real| idx.by_name_targets(real, fam_sitio))
        {
            Some(hit) => hit,
            None => return,
        },
    };
    if targets.is_empty() {
        return;
    }

    let source = idx.owner(rel, line);
    // Python: una función interna es un local, pero es también un símbolo.
    let interna = (lexico && fam_sitio == Some("python"))
        .then(|| idx.interna(rel, line, targets))
        .flatten();
    let targets = interna.as_ref().map_or(targets, std::slice::from_ref);
    if let Some(src) = source.filter(|_| interna.is_none()) {
        // El recorte por local es para lecturas simples: una ruta calificada
        // por trait/tipo es despacho, no la lectura del local (arriba).
        if lexico && !despacho_calificado(path, name) {
            if idx.locales(src).is_some_and(|bound| bound.contains(name)) {
                return;
            }
        }
    }

    // La función interna de más arriba ya es la que el sitio alcanza.
    let nombrable = |t: SymId| interna.is_some() || idx.nombrable_suelto(t, rel, line);
    // T-RUST-19C: la fila TypeScript filtra el pase global (reglas 0 y 2).
    // En Python, un nombre suelto declarado en el nivel superior del propio
    // archivo es ese: ningún homónimo de otro archivo compite.
    let filtrados: Option<Vec<SymId>> = match ts {
        Some(f) => Some(filtrar_ts(idx, rel, name, clave, targets, f)),
        None if lexico && fam_sitio == Some("python") => {
            let propio = |t: &SymId| idx.file(*t) == rel && idx.top_level(*t);
            let propios: Vec<SymId> = targets.iter().copied().filter(propio).collect();
            (!propios.is_empty()).then_some(propios)
        }
        None => None,
    };
    let targets: &[SymId] = match &filtrados {
        Some(v) => {
            if v.is_empty() {
                return;
            }
            v
        }
        None => targets,
    };
    // T-RUST-19FG (punto 2): `valor.nombre` sobre un valor de origen
    // desconocido no es uso firme de una función libre: una función de
    // módulo no se alcanza por un valor cualquiera. Queda ambiguo
    // (`by-name-only`, sin arista firme), igual que los casos sin
    // certeza. Los métodos conservan su resolución (no son libres) y
    // un receptor conocido (módulo, tabla) conserva la firmeza.
    // `debil_si_libre` lo calcula el llamante por lenguaje: en TS, la
    // ausencia de receptor de módulo conocido; en Python, la marca
    // explícita de valor desconocido del extractor.
    // T-RUST-19FK: la misma regla cubre clase, tipo y constante de
    // nivel superior como destino, y el llamante la pide también
    // cuando el receptor marcado no lleva al destino (punto 3:
    // receptor importado que no es módulo). Sigue sin tocar a los
    // métodos: un miembro sí se alcanza por su receptor.
    // En TypeScript un método solo se afirma por el tipo de su receptor.
    let debil_libre = !lexico
        && targets.len() == 1
        && (debil_si_libre && idx.es_objetivo_tras_punto(targets[0])
            || ts.is_some() && idx.es_metodo(targets[0]));
    // Python: el nombre viene de un paquete de fuera, o solo hay un método
    // que este sitio no puede nombrar. Queda como duda.
    let ajeno_py = lexico
        && fam_sitio == Some("python")
        && (debil_si_libre || targets.iter().any(|&t| !nombrable(t)));
    // `x.dato` sin llamar y sin saber qué es `x`: puede ser cualquier campo.
    let dato_py = !lexico
        && !es_llamada
        && targets.len() == 1
        && idx.file(targets[0]).ends_with(".py")
        && !idx.es_objetivo_tras_punto(targets[0])
        && idx.file(targets[0]) != rel;
    // T-RUST-19GE (B1): una función anidada en otra nunca es destino
    // firme de `x.m()`, sea cual sea `x` (con un punto no se la
    // alcanza); queda como duda por nombre, no desaparece.
    let anidada_py = !lexico
        && fam_sitio == Some("python")
        && targets.len() == 1
        && idx.es_anidada_en_funcion(targets[0]);
    // T-RUST-19GE (B2): con `x` de fuera con certeza (importado de un
    // paquete que no es del proyecto, o resultado de llamar a algo de
    // ese paquete: lo marca el extractor y lo confirma `modulos_py`
    // en el llamante), un método de clase del proyecto no es destino
    // firme por ser el único con ese nombre. Con `x` sin ningún dato
    // (parámetro sin tipo) `receptor_externo` llega en falso y nada
    // cambia (B3); `self`/`cls`/tipo conocido no pasan por aquí (B5).
    let metodo_externo_py = !lexico
        && fam_sitio == Some("python")
        && receptor_externo
        && targets.len() == 1
        && idx.es_metodo_de_clase(targets[0]);
    let unambiguous = targets.len() == 1
        && !debil_libre
        && !ajeno_py
        && !dato_py
        && !anidada_py
        && !metodo_externo_py;
    let cuota = fuerza / targets.len() as f64;
    let metodo_nativo = !lexico && is_builtin_method(name);
    out.begin_site(
        name,
        if despacho_calificado(path, name) {
            "qualified-path"
        } else if unambiguous && !metodo_nativo {
            // 19BE rework: a single firm destination is not the weak
            // `by-name-only` split; the name has one definition here.
            "unique-name"
        } else {
            "by-name-only"
        },
        None,
        prueba_sin_receptor(lexico),
        false,
    );
    out.emit_symbol_edges(
        source,
        rel,
        line,
        targets,
        &[],
        cuota,
        cuota,
        unambiguous,
        metodo_nativo,
    );
}

// ---------------------------------------------------------------- Go
// T-RUST-19AM: resolución y vivacidad Go. Un paquete es un directorio;
// los imports se resuelven por la ruta del módulo del `go.mod` más el
// directorio. Todo general para el lenguaje, sin nombres de repos.

/// Métodos de la biblioteca estándar que cuentan como vivos cuando un
/// método los implementa (interfaces implícitas, T-RUST-19AM): la misma
/// forma de lista mínima que `METODOS_TRAIT_EXTERNO` en Rust — nombres,
/// sin firmas ni repos—; la coincidencia con interfaces del propio
/// módulo sale del escaneo de `interface` del paquete.
const METODOS_GO_IMPLICITOS: &[&str] = &[
    "Close",
    "Error",
    "Len",
    "Less",
    "MarshalJSON",
    "Read",
    "ServeHTTP",
    "String",
    "Swap",
    "UnmarshalJSON",
    "Write",
];

/// Prefijos de test Go (`_test.go`): `TestXxx`, `BenchmarkXxx`,
/// `ExampleXxx` y `FuzzXxx` son raíces, como el `#[test]` de Rust.
const PREFIJOS_GO_TEST: &[&str] = &["Test", "Benchmark", "Example", "Fuzz"];

/// Exportado en Go: el nombre empieza con mayúscula (misma regla que
/// el extractor, T-RUST-19AL).
fn es_exportado_go(nombre: &str) -> bool {
    nombre.chars().next().is_some_and(|c| c.is_uppercase())
}

/// `TestFoo` sí, `Test` pelado o `Testing` no: prefijo + algo más.
fn es_raiz_test_go(nombre: &str) -> bool {
    PREFIJOS_GO_TEST
        .iter()
        .any(|p| nombre.len() > p.len() && nombre.starts_with(p))
}

/// Cuerpos `{ … }` tras una palabra clave (`struct`, `interface`) con
/// su previo de línea: `(previo, cuerpo)`. La llave abre en la misma
/// línea; el cierre se aparea por profundidad. Aproximación léxica sin
/// árbol: basta para bloques de tipo en código con formato estándar.
fn cuerpos_tras(src: &str, palabra: &str) -> Vec<(String, String)> {
    let bytes = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + palabra.len() <= bytes.len() {
        // `starts_with` compara sin cortar: el fin `i + palabra.len()`
        // puede caer dentro de un carácter aunque `i` sea límite y no
        // debe paniquear (T-RUST-19DU).
        if src[i..].starts_with(palabra)
            && (i == 0 || !is_word_byte(bytes[i - 1]))
            && (i + palabra.len() == bytes.len() || !is_word_byte(bytes[i + palabra.len()]))
        {
            let mut j = i + palabra.len();
            while j < bytes.len() && bytes[j] != b'{' {
                if bytes[j] == b'\n' {
                    break;
                }
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'{' {
                let mut prof = 0usize;
                let mut k = j;
                while k < bytes.len() {
                    match bytes[k] {
                        b'{' => prof += 1,
                        b'}' => {
                            prof -= 1;
                            if prof == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    k += 1;
                }
                if prof == 0 {
                    let ini = src[..i].rfind('\n').map(|p| p + 1).unwrap_or(0);
                    out.push((src[ini..i].to_owned(), src[j + 1..k].to_owned()));
                    i = k + 1;
                    continue;
                }
            }
        }
        // Avanza un carácter completo (T-RUST-19DU): `i` siempre cae en
        // límite de carácter y el corte de la condición nunca parte uno
        // de varios bytes.
        i += src[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

fn sin_comentario_linea(ln: &str) -> &str {
    match ln.find("//") {
        Some(p) => &ln[..p],
        None => ln,
    }
}

/// Nombres de métodos declarados en los bloques `interface` de una
/// fuente. Una entrada con `(` es método (`Serve()` → `Serve`); las
/// embebidas (`io.Closer`) y restricciones (`~int`, `a | b`) no nombran
/// métodos y se ignoran: lo que implementa un tipo es el conjunto
/// declarado, resuelto por nombre en el mismo paquete (T-RUST-19AM).
fn metodos_de_interfaces(src: &str) -> BTreeSet<String> {
    let mut metodos = BTreeSet::new();
    for (_previo, cuerpo) in cuerpos_tras(src, "interface") {
        for ln in cuerpo.lines() {
            let ln = sin_comentario_linea(ln).trim();
            if ln.is_empty() {
                continue;
            }
            if !ln.contains('(') {
                continue;
            }
            let paren = ln.find('(').unwrap_or(ln.len());
            let nombre = ln[..paren].trim();
            if is_ident(nombre) {
                metodos.insert(nombre.to_owned());
            }
        }
    }
    metodos
}

/// `(exterior, embebido)` de los bloques `struct` de una fuente:
/// `type Outer struct { Inner }` → `("Outer", "Inner")`. Solo campos
/// anónimos a profundidad 1 (una línea, un token, sin tag): lo nombrado
/// (`X Inner`) no promueve. El nombre exterior sale del `type` previo.
fn embeds_de_structs(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (previo, cuerpo) in cuerpos_tras(src, "struct") {
        let previo = previo.trim();
        let resto = previo.strip_prefix("type").unwrap_or("");
        if !resto.starts_with(|c: char| c == ' ' || c == '\t') {
            continue;
        }
        let exterior = resto.split_whitespace().next().unwrap_or("");
        if !is_ident(exterior) {
            continue;
        }
        // Solo profundidad 1: lo anidado (`X struct { … }`) no es campo.
        let mut prof = 0usize;
        for ln in cuerpo.split_inclusive('\n') {
            let mut linea = String::new();
            for c in ln.chars() {
                match c {
                    '{' => prof += 1,
                    '}' => prof = prof.saturating_sub(1),
                    _ => {
                        if prof <= 1 {
                            linea.push(c);
                        }
                    }
                }
            }
            if prof > 1 {
                continue;
            }
            let ln = sin_comentario_linea(&linea).trim();
            if ln.is_empty() {
                continue;
            }
            let sin_tag = match ln.find('`') {
                Some(p) => ln[..p].trim(),
                None => ln,
            };
            // Un campo anónimo es un solo token (`Inner`, `*Inner`,
            // `pkg.Inner`); con tag sigue valiendo (`Inner \`json:…\``).
            let toks: Vec<&str> = sin_tag.split_whitespace().collect();
            if toks.len() != 1 {
                continue;
            }
            let mut base = toks[0].trim_start_matches('*').trim();
            if let Some(idx) = base.find('[') {
                base = base[..idx].trim();
            }
            base = base.rsplit('.').next().unwrap_or("").trim();
            if is_ident(base) {
                out.push((exterior.to_owned(), base.to_owned()));
            }
        }
    }
    out
}

/// Contexto de resolución Go (T-RUST-19AM): espejo de `RsCtx`/`TsCtx`.
/// El `go.mod` de la raíz da la ruta del módulo; los escaneos por
/// directorio (interfaces, embeddings, generado) son perezosos con memo.
#[derive(Debug, Clone, Default)]
struct GoCtx {
    root: std::path::PathBuf,
    /// Ruta del módulo (`module example.com/m`), `None` sin `go.mod`.
    modulo: Option<String>,
    /// dir → métodos declarados en sus `interface` (nombres).
    specs: BTreeMap<String, BTreeSet<String>>,
    /// dir → `(exterior, embebido)` de sus `struct`.
    embeds: BTreeMap<String, Vec<(String, String)>>,
    /// rel → generado por marca de cabecera (memo).
    generado: BTreeMap<String, bool>,
}

impl GoCtx {
    fn load(root: &std::path::Path) -> Self {
        let modulo = std::fs::read_to_string(root.join("go.mod"))
            .ok()
            .and_then(|txt| {
                txt.lines().find_map(|ln| {
                    let ln = ln.trim();
                    let resto = ln.strip_prefix("module")?;
                    if !resto.starts_with(|c: char| c == ' ' || c == '\t') {
                        return None;
                    }
                    match resto.split_whitespace().next()? {
                        "(" => None,
                        ruta => Some(ruta.to_owned()),
                    }
                })
            });
        GoCtx {
            root: root.to_path_buf(),
            modulo,
            ..Default::default()
        }
    }

    /// Directorio del paquete que un import nombra (`example.com/m/pkg`
    /// → `pkg`; la raíz del módulo → `""`). `None` fuera del módulo
    /// (estándar o terceros: sin símbolos en el árbol).
    fn dir_de_spec(&self, spec: &str) -> Option<String> {
        let modulo = self.modulo.as_deref()?;
        if spec == modulo {
            return Some(String::new());
        }
        spec
            .strip_prefix(&format!("{modulo}/"))
            .map(|s| s.to_owned())
    }

    /// Escanea los `.go` de un dir (una vez): interfaces, embebidas y
    /// embeddings de structs. Sin disco legible queda vacío (fail-open).
    fn escanear_dir(&mut self, dir: &str) {
        if self.specs.contains_key(dir) {
            return;
        }
        let mut metodos = BTreeSet::new();
        let mut embeds = Vec::new();
        if let Ok(rd) = std::fs::read_dir(self.root.join(dir)) {
            let mut rutas: Vec<std::path::PathBuf> = rd.flatten().map(|e| e.path()).collect();
            rutas.sort();
            for ruta in rutas {
                if ruta.extension().and_then(|e| e.to_str()) != Some("go") {
                    continue;
                }
                if let Ok(src) = std::fs::read_to_string(&ruta) {
                    metodos.extend(metodos_de_interfaces(&src));
                    embeds.extend(embeds_de_structs(&src));
                }
            }
        }
        self.specs.insert(dir.to_owned(), metodos);
        self.embeds.insert(dir.to_owned(), embeds);
    }

    fn embeds_de(&mut self, dir: &str) -> Vec<(String, String)> {
        self.escanear_dir(dir);
        self.embeds.get(dir).cloned().unwrap_or_default()
    }

    /// Nombres vivos por interfaz en un dir: los declarados en sus
    /// bloques `interface` (misma regla general para el módulo y para
    /// la estándar: el método que coincide por nombre cuenta como vivo).
    fn vivos_de_interfaces(&mut self, dir: &str) -> BTreeSet<String> {
        self.escanear_dir(dir);
        self.specs.get(dir).cloned().unwrap_or_default()
    }

    /// Marca de generado en la cabecera (reusa la regla general de
    /// `mcview-facts`: `// Code generated … DO NOT EDIT.` la trae).
    fn es_generado(&mut self, rel: &str) -> bool {
        if let Some(hit) = self.generado.get(rel) {
            return *hit;
        }
        let marca = std::fs::read_to_string(self.root.join(rel))
            .ok()
            .map(|txt| {
                let head: String = txt
                    .lines()
                    .take(mcview_facts::generated::HEAD_LINES)
                    .collect::<Vec<_>>()
                    .join("\n");
                mcview_facts::generated::head_is_generated(&head)
            })
            .unwrap_or(false);
        self.generado.insert(rel.to_owned(), marca);
        marca
    }
}

/// T-RUST-19HD (vuelta 5): ¿el paquete `(dir, paquete)` define de verdad
/// el predeclarado `nombre` (función, tipo o var de paquete, nunca un
/// método ni un tipo local)? Un definidor en `_test.go` solo vale para un
/// llamante test, como en [`destinos_en_dir`].
fn paquete_define_predeclarado_go(
    g: &Graph,
    dir: &str,
    paquete: &str,
    llamante_es_test: bool,
    nombre: &str,
) -> bool {
    if paquete.is_empty() {
        return false;
    }
    g.by_name.get(nombre).is_some_and(|ids| {
        ids.iter().any(|sid| {
            let Some(s) = g.symbols.get(sid) else {
                return false;
            };
            dir_de(&s.file) == dir
                && misma_familia(&s.file, "go")
                && g.symmod.get(sid).is_some_and(|m| m == paquete)
                && !g.dueno.contains_key(sid)
                && (s.kind != "type" || g.top_level.contains(sid))
                && (llamante_es_test || !s.file.ends_with("_test.go"))
        })
    })
}

/// Símbolos de un nombre en los archivos de un dir (T-RUST-19AM): el
/// paquete del llamante. `solo_exportado` para imports y punto-imports
/// (fuera del paquete solo lo exportado es visible); el llamante test
/// (`_test.go`) también ve los archivos test del dir.
fn destinos_en_dir(
    g: &Graph,
    dir: &str,
    nombre: &str,
    solo_exportado: bool,
    llamante_es_test: bool,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(nombres) = g.by_name.get(nombre) {
        for sid in nombres {
            let Some(s) = g.symbols.get(sid) else {
                continue;
            };
            if dir_de(&s.file) != dir {
                continue;
            }
            // T-RUST-19FR: un homónimo de otro lenguaje en el mismo
            // directorio no es un destino Go.
            if !misma_familia(&s.file, "go") {
                continue;
            }
            if !llamante_es_test && s.file.ends_with("_test.go") {
                continue;
            }
            if solo_exportado && !es_exportado_go(&s.name) {
                continue;
            }
            out.push(sid.clone());
        }
    }
    out.sort();
    out
}

/// Emite el uso de un método cuyo receptor tiene tipo conocido, igual en
/// todos los lenguajes.
#[allow(clippy::too_many_arguments)]
fn emitir_receptor(
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    linea: i64,
    nombre: &str,
    fuerza: f64,
    es_llamada: bool,
    d: &receptor::Destino,
) {
    let dueno = idx.owner(rel, linea);
    let snap = out.snap_site(dueno, linea, nombre, false, es_llamada);
    let destinos = sym_ids(idx, d.metodos.clone());
    if !destinos.is_empty() {
        let cuota = fuerza / destinos.len() as f64;
        // T-RUST-19HC: una llamada a través de una fábrica de varias
        // clases nunca es firme, aunque una sola define el método.
        let firme = idx.one_destination(&destinos) && d.fabrica.is_none();
        out.begin_site(
            nombre,
            d.origen,
            if d.fabrica.is_some() { None } else { Some(d.tipo.clone()) },
            d.prueba.clone(),
            d.exact_construction,
        );
        out.emit_symbol_edges(
            dueno, rel, linea, &destinos, &[], cuota, cuota, firme, false,
        );
    }
    out.finish_site(snap, "unresolved", None);
}

/// Emite la arista Go ya resuelta (dueño u `module_refs` a nivel de
/// archivo), con la misma cola que `refer`: destino único ⇒ firme y
/// orden de llamada, salvo método nativo.
fn emitir_go(
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    linea: i64,
    fuerza: f64,
    destinos: Vec<String>,
    nativo: bool,
    por_paquete: bool,
    debil: bool,
    nombre_sitio: &str,
    prueba: Option<String>,
    sin_receptor: Option<String>,
) {
    if destinos.is_empty() {
        return;
    }
    let destinos = sym_ids(idx, destinos);
    let cuota = fuerza / destinos.len() as f64;
    let uni = idx.one_destination(&destinos);
    // T-RUST-19FG: un destino único que es función libre alcanzada por
    // un receptor desconocido no es firme, aunque haya uno solo.
    let firme = uni && !nativo && !debil;
    // T-RUST-19BE: resuelto dentro de un paquete/import concreto frente
    // al pase global por nombre.
    // T-RUST-19GB enmienda 1: la prueba de paquete solo vale junto a
    // la etiqueta que la decisión le dio; si quedó débil, no se afirma.
    let prueba = if por_paquete && !debil { prueba } else { sin_receptor };
    out.begin_site(
        nombre_sitio,
        if por_paquete && !debil {
            "qualified-path"
        } else if firme {
            // 19BE rework: a single firm destination is not the weak
            // `by-name-only` split; the name has one definition here.
            "unique-name"
        } else {
            "by-name-only"
        },
        None,
        prueba,
        false,
    );
    out.emit_symbol_edges(
        idx.owner(rel, linea),
        rel,
        linea,
        &destinos,
        &[],
        cuota,
        cuota,
        firme,
        false,
    );
}

/// Resolución Go acotada por paquete (T-RUST-19AM):
/// * `pkg.F` con `pkg` importado resuelve al paquete del import
///   (ruta del módulo + directorio) y solo a lo exportado; un paquete
///   fuera del módulo con `go.mod` presente es externo con certeza
///   (T-RUST-19FG) y no atribuye nada; sin dir conocido cae al pase
///   por nombre (fail-open, como hoy).
/// * `x.M` con receptor no importado resuelve por tipo obvio cuando el
///   mismo paquete lo desambigua y si no por nombre, como los otros
///   lenguajes (aproximación documentada: sin hechos de tipos de
///   variables, el paquete propio manda y el resto es global).
/// * `F` pelada resuelve al mismo paquete, luego a los punto-imports;
///   con `go.mod` no cae al pase global (un import que falta no existe
///   en Go); sin `go.mod`, fail-open como hoy.
/// Lo ligado en scope siempre sombrea la lectura simple.
#[allow(clippy::too_many_arguments)]
fn refer_go(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    facts: &Facts,
    go: &mut GoCtx,
    linea: i64,
    nombre: &str,
    fuerza: f64,
    lexico: bool,
    camino: &str,
    es_llamada: bool,
    ajeno: bool,
) {
    // T-RUST-19BE: foto de entrada/salida del sitio.
    let snap = out.snap_site(idx.owner(rel, linea), linea, nombre, lexico, es_llamada);
    refer_go_inner(
        g, idx, out, rel, facts, go, linea, nombre, fuerza, lexico, camino, ajeno,
    );
    out.finish_site(snap, "unresolved", None);
}

#[allow(clippy::too_many_arguments)]
fn refer_go_inner(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    facts: &Facts,
    go: &mut GoCtx,
    linea: i64,
    nombre: &str,
    fuerza: f64,
    lexico: bool,
    camino: &str,
    ajeno: bool,
) {
    if lexico {
        if let Some(src) = idx.owner(rel, linea) {
            if idx.locales(src).is_some_and(|ligado| ligado.contains(nombre)) {
                return;
            }
        }
    }
    let dir = dir_de(rel).to_owned();
    let llamante_es_test = rel.ends_with("_test.go");
    let mut import_dir: BTreeMap<&str, (String, String)> = BTreeMap::new();
    let mut punto: Vec<(String, String)> = Vec::new();
    // T-RUST-19FG (punto 1, Go): un import cuyo paquete no cae bajo la
    // ruta del módulo del `go.mod` es un paquete externo con certeza
    // (estándar o de terceros: sin símbolos en el árbol). Sin `go.mod`
    // no hay certeza y se mantiene el fail-open de hoy.
    let mut import_externo: BTreeSet<&str> = BTreeSet::new();
    for (local, (_importado, spec)) in &facts.imports {
        if local == "_" {
            continue;
        }
        match go.dir_de_spec(spec) {
            Some(d) => {
                if local == "." {
                    punto.push((d, spec.clone()));
                } else {
                    import_dir.insert(local.as_str(), (d, spec.clone()));
                }
            }
            None => {
                if go.modulo.is_some() && local != "." {
                    import_externo.insert(local.as_str());
                }
            }
        }
    }
    // T-RUST-19FG trampa: un local con el mismo nombre que el paquete
    // importado tapa al paquete en su ámbito (`json := …` hace que
    // `json.Marshal` sea un acceso sobre un valor, no el paquete).
    let tapado_op = |op: &str| {
        idx.owner(rel, linea)
            .and_then(|src| idx.locales(src))
            .is_some_and(|ligado| ligado.contains(op))
    };
    // T-RUST-19FR: el pase global Go solo ofrece candidatos Go.
    let por_nombre_go = |nombre: &str| -> Vec<String> {
        g.by_name
            .get(nombre)
            .map(|ids| {
                ids.iter()
                    .filter(|sid| {
                        g.symbols
                            .get(*sid)
                            .is_some_and(|s| misma_familia(&s.file, "go"))
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    };
    // T-RUST-19BE: `por_paquete` marca si un paquete/import concreto
    // acotó el destino (qualified-path) o mandó el pase global.
    // T-RUST-19FG: `desconocido` marca el acceso sobre un receptor de
    // origen desconocido (no un paquete importado): si todos sus
    // destinos son funciones libres, la arista queda ambigua.
    let (destinos, por_paquete, desconocido, prueba_go): (Vec<String>, bool, bool, Option<String>) =
        if camino.is_empty() {
            let mismos = destinos_en_dir(g, &dir, nombre, false, llamante_es_test);
            if !mismos.is_empty() {
                // T-RUST-19GB enmienda 1: nombre pelado en el mismo
                // paquete; si además es el mismo archivo, la frase
                // `defined in this file` es más precisa y manda.
                let mismo_archivo = mismos
                    .iter()
                    .all(|sid| g.symbols.get(sid).is_some_and(|s| s.file == rel));
                let prueba = if mismo_archivo {
                    None
                } else {
                    Some("samepkg".to_owned())
                };
                (mismos, true, false, prueba)
            } else {
                let mut pts = Vec::new();
                let mut specs_que_aportan: Vec<&str> = Vec::new();
                for (d, spec) in &punto {
                    let estos = destinos_en_dir(g, d, nombre, true, llamante_es_test);
                    if !estos.is_empty() && !specs_que_aportan.contains(&spec.as_str()) {
                        specs_que_aportan.push(spec.as_str());
                    }
                    pts.extend(estos);
                }
                if !pts.is_empty() {
                    pts.sort();
                    let prueba = match specs_que_aportan.as_slice() {
                        [spec] if !spec.contains('|') => Some(format!("pkg|{spec}")),
                        _ => None,
                    };
                    (pts, true, false, prueba)
                } else if go.modulo.is_none() {
                    (por_nombre_go(nombre), false, false, None)
                } else {
                    (Vec::new(), false, false, None)
                }
            }
        } else {
        let operando = camino
            .strip_suffix(nombre)
            .and_then(|p| p.strip_suffix('.'));
        match operando {
            Some(op) if !op.is_empty() && !op.contains('.') => {
                if !tapado_op(op) && import_externo.contains(op) {
                    // Paquete externo con certeza: el miembro no es
                    // uso de ningún símbolo propio.
                    (Vec::new(), true, false, None)
                } else if !tapado_op(op) && import_dir.get(op).is_some() {
                    let (d, spec) = import_dir.get(op).expect("recién mirado").clone();
                    let prueba = (!spec.is_empty() && !spec.contains('|'))
                        .then(|| format!("pkg|{spec}"));
                    (destinos_en_dir(g, &d, nombre, true, llamante_es_test), true, false, prueba)
                } else {
                    // Receptor con tipo no obvio: por nombre con el
                    // paquete propio primero (como los otros lenguajes).
                    let mismos = destinos_en_dir(g, &dir, nombre, false, llamante_es_test);
                    if !mismos.is_empty() {
                        (mismos, true, true, None)
                    } else {
                        (por_nombre_go(nombre), false, true, None)
                    }
                }
            }
            _ => {
                let mismos = destinos_en_dir(g, &dir, nombre, false, llamante_es_test);
                if !mismos.is_empty() {
                    (mismos, true, true, None)
                } else {
                    (por_nombre_go(nombre), false, true, None)
                }
            }
        }
    };
    // `F()` y `pkg.F()` nunca nombran un método, y `x.F` nunca una función
    // suelta: si hay de los dos, sobran los que la forma no puede nombrar.
    let quiere_metodo = desconocido;
    let calzan: Vec<String> = destinos
        .iter()
        .filter(|sid| g.dueno.contains_key(*sid) == quiere_metodo)
        .cloned()
        .collect();
    let destinos = if calzan.is_empty() { destinos } else { calzan };
    // T-RUST-19FG (punto 2, Go): `valor.nombre` con receptor
    // desconocido y destinos que son todos funciones libres queda
    // ambiguo; un método entre los destinos conserva lo de hoy.
    let debil = ajeno
        || desconocido
            && !destinos.is_empty()
            && destinos.iter().all(|sid| {
                g.symbols.get(sid).is_some_and(|s| {
                    s.kind == "function"
                        && g.top_level.contains(sid)
                        && !g.dueno.contains_key(sid)
                })
            });
    emitir_go(
        idx,
        out,
        rel,
        linea,
        fuerza,
        destinos,
        !lexico && is_builtin_method(nombre),
        por_paquete,
        debil,
        nombre,
        prueba_go,
        prueba_sin_receptor(lexico),
    );
}

/// Raíces de vivacidad Go (T-RUST-19AM), cada una con su etiqueta:
/// `func main` en `package main`, `func init` en cualquier paquete,
/// `Test/Benchmark/Example/Fuzz` en `_test.go`, lo exportado de un
/// paquete que no es `main` ni `internal` (la API pública, misma lógica
/// de raíces de API que T-RUST-19O sin inventar otra), métodos que
/// satisfacen interfaces del módulo o de la lista estándar (implícitas)
/// y archivos generados (fuera de DEAD). El test nunca productiza
/// (espejo de la regla Rust `es_test`).
fn sembrar_go(
    g: &Graph,
    idx: &ResolveIndex,
    out: &mut BuildOut<'_>,
    rel: &str,
    facts: &Facts,
    cfg: &Config,
    indice: &BTreeMap<&str, SymId>,
    go: &mut GoCtx,
) {
    let paquete = facts
        .symbols
        .iter()
        .find_map(|(_, _, _, _, m)| (!m.is_empty()).then(|| m.clone()))
        .unwrap_or_default();
    let dir = dir_de(rel).to_owned();
    let es_test = rel.ends_with("_test.go");
    let interno = dir.split('/').any(|seg| seg == "internal");
    let mut por_sitio: BTreeMap<(i64, String), SymId> = BTreeMap::new();
    if let Some(lst) = idx.file_syms(rel) {
        for &sid in lst {
            let s = &g.symbols[idx.sym_key(sid)];
            por_sitio.insert((s.line, s.name.clone()), sid);
        }
    }
    let generado = go.es_generado(rel);
    let vivos_iface = if generado {
        BTreeSet::new()
    } else {
        go.vivos_de_interfaces(&dir)
    };
    let en_producto = cfg.is_product_dir(rel);
    // T-ONB-01: `func init()` lo ejecuta Go sin que nadie lo llame: en un
    // archivo que no es de test (ni de ejemplo, ni externo) cuenta como
    // raíz de producto aunque el archivo no esté en `product_dirs`.
    let init_es_producto = !es_test
        && !matches!(cfg.area_of(rel), "test" | "examples")
        && !cfg.is_external(rel);
    // T-ONB-01: la API exportada de un paquete declarado en
    // `[roots] go_packages` (biblioteca sin `main`) es producto sin
    // recursión; el resto mantiene la regla de `product_dirs`.
    let en_pkg_go = cfg.is_go_package_dir(rel);
    let mut sembrar = |razon: &str, sid: SymId, producto: bool| {
        out.add_root(razon.to_owned(), sid, producto);
    };
    for (nombre, clase, linea, _fin, _modulo) in &facts.symbols {
        let sid = por_sitio
            .get(&(*linea, nombre.clone()))
            .or_else(|| indice.get(nombre.as_str()))
            .copied();
        let Some(sid) = sid else {
            continue;
        };
        let sid_key = idx.sym_key(sid);
        if generado {
            sembrar("generated", sid, en_producto);
            continue;
        }
        if *clase == "function" && nombre == "main" && paquete == "main" {
            sembrar("go_main", sid, en_producto);
        }
        if *clase == "function" && nombre == "init" {
            sembrar("go_init", sid, init_es_producto);
        }
        if es_test && *clase == "function" && es_raiz_test_go(nombre) {
            sembrar("go_test", sid, false);
        }
        // La API vive en archivos de build: el `_test.go` no se
        // compila al paquete (sus exportados son solo raíz de test).
        if !es_test && paquete != "main" && !interno && es_exportado_go(nombre) {
            sembrar("go_api", sid, en_producto || en_pkg_go);
        }
        if *clase == "function"
            && g.dueno.contains_key(sid_key)
            && (METODOS_GO_IMPLICITOS.binary_search(&nombre.as_str()).is_ok()
                || vivos_iface.contains(nombre))
        {
            sembrar("go_interface", sid, en_producto);
        }
    }
}

/// Campos y métodos promovidos por embedding (T-RUST-19AM): el tipo
/// exterior apunta al embebido y a sus métodos del mismo paquete —el
/// exterior vivo mantiene vivo lo promovido—. Como 18E: arista firme
/// con orden de llamada. Solo mismo directorio (aproximación
/// documentada: el embebido importado ya vive por su propio paquete).
fn enlazar_embebidos_go(g: &mut Graph, go: &mut GoCtx) {
    let mut dirs: BTreeSet<String> = BTreeSet::new();
    for rel in g.by_file.keys() {
        dirs.insert(dir_de(rel).to_owned());
    }
    // (dir, nombre de tipo) → sid; (dir, dueño) → métodos.
    let mut tipos: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut metodos: BTreeMap<(String, String), Vec<(i64, String)>> = BTreeMap::new();
    for (sid, s) in &g.symbols {
        // T-RUST-19FR: solo tipos Go (familia desconocida pasa).
        if !misma_familia(&s.file, "go") {
            continue;
        }
        let dir = dir_de(&s.file).to_owned();
        if s.kind == "type" {
            tipos.insert((dir, s.name.clone()), sid.clone());
        }
    }
    for (sid, dueno) in &g.dueno {
        if let Some(s) = g.symbols.get(sid) {
            if !misma_familia(&s.file, "go") {
                continue;
            }
            metodos
                .entry((dir_de(&s.file).to_owned(), dueno.clone()))
                .or_default()
                .push((s.line, sid.clone()));
        }
    }
    let mut enlaces: Vec<(String, i64, String)> = Vec::new();
    for dir in &dirs {
        for (exterior, embebido) in go.embeds_de(dir) {
            let Some(fuera) = tipos.get(&(dir.clone(), exterior.clone())).cloned() else {
                continue;
            };
            let linea_fuera = g.symbols.get(&fuera).map(|s| s.line).unwrap_or(0);
            if let Some(dentro) = tipos.get(&(dir.clone(), embebido.clone())).cloned() {
                enlaces.push((fuera.clone(), linea_fuera, dentro));
            }
            if let Some(mets) = metodos.get(&(dir.clone(), embebido.clone())).cloned() {
                for (linea, mid) in mets {
                    enlaces.push((fuera.clone(), linea, mid));
                }
            }
        }
    }
    for (src, linea, dst) in enlaces {
        enlazar_sintetica(g, &src, linea, &dst);
    }
}

fn seed_from_surfaces(g: &mut Graph, cfg: &Config) {
    for (_name, objetivos) in &cfg.surfaces {
        for t in objetivos {
            let (file_of, symbol) = split_surface_target(t);
            let mut ids: BTreeSet<String> = g
                .symbols
                .values()
                .filter(|s| s.name == symbol && (file_of.is_empty() || s.file == file_of))
                .map(|s| s.id())
                .collect();
            if ids.is_empty() {
                ids = g
                    .symbols
                    .values()
                    .filter(|s| s.file == *t)
                    .map(|s| s.id())
                    .collect();
            }
            if ids.is_empty() {
                continue;
            }
            g.roots.extend(ids.iter().cloned());
            g.product_roots.extend(ids.iter().cloned());
            *g.reasons.entry("surface".to_string()).or_insert(0) += ids.len() as i64;
            g.roots_by_reason
                .entry("surface".to_string())
                .or_default()
                .extend(ids);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> Config {
        Config {
            name: String::new(),
            root: std::path::PathBuf::from("."),
            language: "python".to_owned(),
            root_decorators: BTreeSet::new(),
            route_methods: BTreeSet::new(),
            route_objects: BTreeSet::new(),
            route_object_prefixes: Vec::new(),
            plugin_entrypoints: Default::default(),
            root_dirs: Vec::new(),
            product_dirs: Vec::new(),
            external_dirs: Vec::new(),
            excluded_patterns: Vec::new(),
            ignored_dirs: mcview_facts::DEFAULT_IGNORED
                .iter()
                .map(|s| s.to_string())
                .collect(),
            areas: BTreeMap::new(),
            modules: BTreeMap::new(),
            crosscutting_modules: Vec::new(),
            exclude_duplicates: Vec::new(),
            seams: toml::Value::Table(Default::default()),
            services: toml::Value::Table(Default::default()),
            observability: Vec::new(),
            transport: Vec::new(),
            locks: Vec::new(),
            surfaces: BTreeMap::new(),
            dispatch: toml::Value::Table(Default::default()),
            min_statements: 4,
            min_statements_block: 3,
            jaccard_threshold: 0.80,
            primitives: Default::default(),
            // T-RUST-18U: la config real siempre trae los defectos (load
            // los suma); el helper de tests los replica a mano.
            generated_dirs: mcview_facts::generated::DEFAULT_GENERATED_DIRS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            generated_files: mcview_facts::generated::DEFAULT_GENERATED_FILES
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        }
    }

    fn facts(symbols: &[(&str, &str, i64, i64)], refs: &[(i64, &str, f64, bool)]) -> FileFacts {
        use mcview_facts::{RefSite, SymbolFact};
        FileFacts {
            symbols: symbols
                .iter()
                .map(|(n, k, l, e)| SymbolFact {
                    name: n.to_string(),
                    kind: k.to_string(),
                    line: *l as u32,
                    end: *e as u32,
                    // T-RUST-04Q: only the Rust row resolves modules.
                    module: String::new(),
                })
                .collect(),
            ref_sites: refs
                .iter()
                .map(|(l, n, f, x)| RefSite {
                    is_call: false,
                    line: *l as u32,
                    name: n.to_string(),
                    fuerza: *f,
                    lexico: *x,
                    // T-RUST-04Q: only the Rust row resolves paths.
                    path: String::new(),
                    origin: String::new(),
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn local_sombreado_no_referencia_al_homonimo() {
        let mut f = facts(&[("foo", "function", 1, 10)], &[(3, "foo", 1.0, true)]);
        f.locales = vec![mcview_facts::LocaleScope {
            line: 1,
            name: "foo".to_string(),
            names: vec!["foo".to_string()],
        }];
        let mut map = BTreeMap::new();
        map.insert("a.py".to_string(), f);
        let g = build(&map, &test_config());
        assert!(g.edges.is_empty(), "un nombre ligado local no crea arista");
        assert!(g.weights.is_empty());
    }

    #[test]
    fn alias_es_fallback_y_metodo_builtin_se_debilita() {
        // `real` existe; el sitio usa el alias `aka` (fallback) y un atributo
        // `.replace` único que no debe entrar a strong_edges ni a call_order.
        let mut fa = facts(
            &[("caller", "function", 1, 20)],
            &[
                (2, "aka", 1.0, true),
                (3, "replace", 0.25, false),
                (4, "real", 1.0, true),
            ],
        );
        fa.alias = [("aka".to_string(), "real".to_string())].into_iter().collect();
        let fb = facts(
            &[
                ("real", "function", 1, 5),
                ("replace", "function", 6, 9),
            ],
            &[],
        );
        let mut map = BTreeMap::new();
        map.insert("a.py".to_string(), fa);
        map.insert("b.py".to_string(), fb);
        let g = build(&map, &test_config());
        let caller = "a.py:1:caller";
        let strong = g.strong_edges.get(caller).cloned().unwrap_or_default();
        assert!(strong.contains("b.py:1:real"), "alias resuelve a real: {strong:?}");
        assert!(
            !strong.contains("b.py:6:replace"),
            "método builtin no es evidencia fuerte: {strong:?}"
        );
        assert!(
            g.edges[caller].contains("b.py:6:replace"),
            "pero la arista débil queda"
        );
        assert_eq!(
            g.call_order.get(caller).cloned().unwrap_or_default(),
            vec![(2, "b.py:1:real".to_string()), (4, "b.py:1:real".to_string())]
        );
    }

    #[test]
    fn referencia_ambigua_reparte_la_cuota() {
        let fa = facts(&[("caller", "function", 1, 9)], &[(2, "dup", 1.0, true)]);
        let fb = facts(&[("dup", "function", 1, 3)], &[]);
        let fc = facts(&[("dup", "function", 1, 3)], &[]);
        let mut map = BTreeMap::new();
        map.insert("a.py".to_string(), fa);
        map.insert("b.py".to_string(), fb);
        map.insert("c.py".to_string(), fc);
        let g = build(&map, &test_config());
        assert_eq!(g.weights[&("a.py:1:caller".to_string(), "b.py:1:dup".to_string())], 0.5);
        assert_eq!(g.weights[&("a.py:1:caller".to_string(), "c.py:1:dup".to_string())], 0.5);
        assert!(!g.strong_edges.contains_key("a.py:1:caller"));
    }

    #[test]
    fn superficie_por_archivo_y_simbolo_siembra_raiz() {
        let fa = facts(
            &[("main", "function", 1, 3), ("otra", "function", 5, 7)],
            &[],
        );
        let fb = facts(&[("main", "function", 1, 3)], &[]);
        let mut map = BTreeMap::new();
        map.insert("cli.py".to_string(), fa);
        map.insert("api.py".to_string(), fb);
        let mut cfg = test_config();
        cfg.surfaces = [(
            "puerta".to_string(),
            vec!["cli.py:main".to_string()],
        )]
        .into_iter()
        .collect();
        let g = build(&map, &cfg);
        assert_eq!(
            g.roots.iter().cloned().collect::<Vec<_>>(),
            vec!["cli.py:1:main".to_string()]
        );
        assert!(g.product_roots.contains("cli.py:1:main"));
        assert_eq!(g.reasons.get("surface"), Some(&1));
    }

    #[test]
    fn archivo_raiz_sin_atributos_siembra_y_marca_producto() {
        // T-RUST-07E: el extractor Rust solo emite entradas de decoradores
        // no vacías; un `main.rs` declarado como ARCHIVO en `dirs` y en
        // `product_dirs` no siembra nada si la resolución no rellena las
        // entradas vacías por símbolo (espejo de `extraction/rs.py`).
        let fmain = facts(
            &[
                ("main", "function", 1, 5),
                ("local_helper", "function", 7, 9),
            ],
            &[],
        );
        let flib = facts(&[("helper", "function", 1, 3)], &[]);
        let mut map = BTreeMap::new();
        map.insert("crates/binapp/src/main.rs".to_string(), fmain);
        map.insert("crates/libx/src/lib.rs".to_string(), flib);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        cfg.root_dirs = vec!["crates/binapp/src/main.rs".to_string()];
        cfg.product_dirs = vec!["crates/binapp/src/main.rs".to_string()];
        let g = build(&map, &cfg);
        // T-RUST-19EG (autorizado por el dueño): el archivo exacto con
        // `fn main` de nivel superior ya no siembra todo el archivo —
        // solo `main` es raíz `root_module`, y `local_helper`, que
        // nadie llama, no lo es y sale DEAD_CANDIDATE.
        assert_eq!(
            g.roots.iter().cloned().collect::<Vec<_>>(),
            vec!["crates/binapp/src/main.rs:1:main".to_string()],
            "solo main siembra en el archivo exacto con fn main"
        );
        assert!(
            !g.roots.contains("crates/binapp/src/main.rs:7:local_helper"),
            "local_helper no es raíz: {:?}",
            g.roots
        );
        assert_eq!(
            g.product_roots, g.roots,
            "el archivo también es product_dirs"
        );
        assert_eq!(g.reasons.get("root_module"), Some(&1));
        assert!(
            g.levels()["ALIVE_PRODUCT"].contains("crates/binapp/src/main.rs:1:main"),
            "el producto se ve en los niveles"
        );
        assert!(
            g.levels()["DEAD_CANDIDATE"]
                .contains("crates/binapp/src/main.rs:7:local_helper"),
            "local_helper sin uso es DEAD_CANDIDATE: {:?}",
            g.levels()
        );
    }

    #[test]
    fn archivo_exacto_sin_main_sigue_sembrando_todo() {
        // T-RUST-19EG punto 1: la condición exige una `fn main` de
        // nivel superior; un archivo exacto sin ella siembra como antes.
        let f = facts(
            &[("ayuda", "function", 1, 3), ("otra", "function", 5, 7)],
            &[],
        );
        let mut map = BTreeMap::new();
        map.insert("src/bin/extra.rs".to_string(), f);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        cfg.root_dirs = vec!["src/bin/extra.rs".to_string()];
        let g = build(&map, &cfg);
        assert_eq!(g.reasons.get("root_module"), Some(&2), "{:?}", g.reasons);
        assert!(g.roots.contains("src/bin/extra.rs:1:ayuda"));
        assert!(g.roots.contains("src/bin/extra.rs:5:otra"));
    }

    #[test]
    fn carpeta_declarada_sigue_sembrando_todo() {
        // T-RUST-19EG punto 2: una carpeta en `dirs` no se angosta,
        // aunque un archivo de adentro defina `main`.
        let f = facts(
            &[("main", "function", 1, 3), ("suelta", "function", 5, 7)],
            &[],
        );
        let mut map = BTreeMap::new();
        map.insert("crates/app/tests/main.rs".to_string(), f);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        cfg.root_dirs = vec!["crates/app/tests/".to_string()];
        let g = build(&map, &cfg);
        assert_eq!(g.reasons.get("root_module"), Some(&2), "{:?}", g.reasons);
        assert!(g.roots.contains("crates/app/tests/main.rs:5:suelta"));
    }

    #[test]
    fn lib_declarado_sigue_sembrando_todo_su_archivo() {
        // T-RUST-19EG punto 2: un `lib.rs` declarado es API pública y
        // no cambia, tampoco si define una `main` suelta.
        let f = facts(
            &[
                ("main", "function", 1, 3),
                ("publica", "function", 5, 7),
                ("interna", "function", 9, 11),
            ],
            &[],
        );
        let mut map = BTreeMap::new();
        map.insert("crates/libx/src/lib.rs".to_string(), f);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        cfg.root_dirs = vec!["crates/libx/src/lib.rs".to_string()];
        let g = build(&map, &cfg);
        assert_eq!(g.reasons.get("root_module"), Some(&3), "{:?}", g.reasons);
        assert!(g.roots.contains("crates/libx/src/lib.rs:9:interna"));
    }

    #[test]
    fn main_anidada_o_metodo_no_angosta_el_archivo_exacto() {
        // T-RUST-19EG punto 1: «de nivel superior» es literal. Una
        // `main` anidada dentro de otra función no cuenta, y un método
        // `main` de un `impl` tampoco (consta en `method_owners`).
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        cfg.root_dirs = vec!["src/main.rs".to_string()];

        let f = facts(
            &[
                ("envoltura", "function", 1, 10),
                ("main", "function", 3, 5),
                ("suelta", "function", 12, 14),
            ],
            &[],
        );
        let mut map = BTreeMap::new();
        map.insert("src/main.rs".to_string(), f);
        let g = build(&map, &cfg);
        assert_eq!(
            g.reasons.get("root_module"),
            Some(&3),
            "main anidada no angosta: {:?}",
            g.reasons
        );

        let mut f = facts(
            &[("main", "function", 1, 3), ("suelta", "function", 5, 7)],
            &[],
        );
        f.method_owners = vec![mcview_facts::MethodOwner {
            line: 1,
            name: "main".to_string(),
            owner: "Tipo".to_string(),
        }];
        let mut map = BTreeMap::new();
        map.insert("src/main.rs".to_string(), f);
        let g = build(&map, &cfg);
        assert_eq!(
            g.reasons.get("root_module"),
            Some(&2),
            "un método main no angosta: {:?}",
            g.reasons
        );
    }

    #[test]
    fn atributos_intrinsecos_son_raiz_en_cualquier_archivo_rust() {
        // T-RUST-19EG punto 3: sin `dirs`, lo que el compilador o el
        // enlazador entran solos siembra con su propio atributo como
        // razón, y una suelta sin uso en el mismo archivo sigue DEAD.
        let mut f = facts(
            &[
                ("ALLOC", "type", 1, 2),
                ("panica", "function", 4, 6),
                ("expuesta", "function", 8, 10),
                ("exportada", "function", 12, 14),
                ("suelta", "function", 16, 18),
            ],
            &[],
        );
        let dec = |line: u32, name: &str, attr: &str| mcview_facts::DecoratorEntry {
            line,
            name: name.to_string(),
            decorators: vec![attr.to_string()],
        };
        f.decorators = vec![
            dec(1, "ALLOC", "global_allocator"),
            dec(4, "panica", "panic_handler"),
            dec(8, "expuesta", "no_mangle"),
            dec(12, "exportada", "export_name"),
        ];
        let mut map = BTreeMap::new();
        map.insert("crates/libx/src/lib.rs".to_string(), f);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        let g = build(&map, &cfg);
        for (id, attr) in [
            ("crates/libx/src/lib.rs:1:ALLOC", "global_allocator"),
            ("crates/libx/src/lib.rs:4:panica", "panic_handler"),
            ("crates/libx/src/lib.rs:8:expuesta", "no_mangle"),
            ("crates/libx/src/lib.rs:12:exportada", "export_name"),
        ] {
            assert!(g.roots.contains(id), "{id} es raíz: {:?}", g.roots);
            assert_eq!(g.reasons.get(attr), Some(&1), "{attr}: {:?}", g.reasons);
        }
        assert!(
            g.levels()["DEAD_CANDIDATE"].contains("crates/libx/src/lib.rs:16:suelta"),
            "la suelta sigue DEAD: {:?}",
            g.levels()
        );
    }

    #[test]
    fn test_en_archivo_exacto_sigue_siendo_raiz() {
        // T-RUST-19EG puntos 1+2: dentro del `main.rs` exacto, el
        // código `#[test]` siembra como antes (no producto) y lo que
        // la prueba llama vive por arista; la suelta muere.
        let mut f = facts(
            &[
                ("main", "function", 1, 5),
                ("prueba", "function", 7, 10),
                ("ayuda_prueba", "function", 12, 14),
                ("muerta", "function", 16, 18),
            ],
            &[(8, "ayuda_prueba", 1.0, true)],
        );
        f.decorators = vec![mcview_facts::DecoratorEntry {
            line: 7,
            name: "prueba".to_string(),
            decorators: vec!["test".to_string()],
        }];
        let mut map = BTreeMap::new();
        map.insert("src/main.rs".to_string(), f);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        cfg.root_dirs = vec!["src/main.rs".to_string()];
        cfg.product_dirs = vec!["src/main.rs".to_string()];
        let g = build(&map, &cfg);
        assert!(g.roots.contains("src/main.rs:1:main"), "{:?}", g.roots);
        assert!(
            g.roots.contains("src/main.rs:7:prueba"),
            "la prueba siembra aunque el archivo se angostó: {:?}",
            g.roots
        );
        assert!(
            !g.product_roots.contains("src/main.rs:7:prueba"),
            "pero no es producto: {:?}",
            g.product_roots
        );
        assert!(
            !g.levels()["DEAD_CANDIDATE"].contains("src/main.rs:12:ayuda_prueba"),
            "la ayuda de la prueba vive por arista: {:?}",
            g.levels()
        );
        assert!(
            g.levels()["DEAD_CANDIDATE"].contains("src/main.rs:16:muerta"),
            "la suelta muere: {:?}",
            g.levels()
        );
    }

    #[test]
    fn codigo_test_solo_es_raiz_en_proyectos_rust() {
        // T-RUST-04Q/T-RUST-07E: `#[test]`/`#[cfg(test)]` siembra
        // `root_module` fuera de `dirs` SOLO en la fila Rust
        // (`extraction/rs.py:_resolve`); en Python un decorador `test`
        // no es raíz (`extraction/core.py:_resolve` no tiene esa regla).
        let mut f = facts(&[("proves", "function", 1, 3)], &[]);
        f.decorators = vec![mcview_facts::DecoratorEntry {
            line: 1,
            name: "proves".to_string(),
            decorators: vec!["test".to_string()],
        }];
        let mut map = BTreeMap::new();
        map.insert("crates/libx/src/lib.rs".to_string(), f);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        let g = build(&map, &cfg);
        assert!(
            g.roots.contains("crates/libx/src/lib.rs:1:proves"),
            "en Rust, el código test es puerta de entrada"
        );
        assert!(
            !g.product_roots.contains("crates/libx/src/lib.rs:1:proves"),
            "pero no producto: está fuera de product_dirs"
        );
        cfg.language = "python".to_string();
        let g = build(&map, &cfg);
        assert!(g.roots.is_empty(), "en Python la regla test no existe");
    }

    #[test]
    fn crate_no_declarado_no_crea_arista_rust() {
        // Candado T-RUST-07F: una referencia a un símbolo de un crate NO
        // declarado en el `[dependencies]` del llamante no crea arista —
        // ni débil (`_rs_crate_ok` en `rs.py`). Al declararlo, la arista
        // aparece y es débil (nombre pelado sin `use` ni ruta: ambiguo).
        let root = crate::tmp_test::fixture("graph-07f");
        for (dir, name) in [("aa", "aa"), ("bb", "bb")] {
            let d = root.join("crates").join(dir);
            std::fs::create_dir_all(&d).expect("tempdir crates");
            std::fs::write(
                d.join("Cargo.toml"),
                format!("[package]\nname = \"{name}\"\n"),
            )
            .expect("Cargo.toml fixture");
        }
        let fa = facts(
            &[("caller", "function", 1, 10)],
            &[(2, "target_bb", 1.0, true)],
        );
        let fb = facts(&[("target_bb", "function", 1, 5)], &[]);
        let mut map = BTreeMap::new();
        map.insert("crates/aa/src/lib.rs".to_string(), fa);
        map.insert("crates/bb/src/lib.rs".to_string(), fb);
        let mut cfg = test_config();
        cfg.language = "rust".to_string();
        cfg.root = root.to_path_buf();
        let caller = "crates/aa/src/lib.rs:1:caller";
        let target = "crates/bb/src/lib.rs:1:target_bb";

        let g = build(&map, &cfg);
        assert!(
            !g.edges
                .get(caller)
                .map(|e| e.contains(target))
                .unwrap_or(false),
            "crate no declarado: sin arista ni débil"
        );
        assert!(!g.weights.contains_key(&(caller.to_string(), target.to_string())));

        std::fs::write(
            root.join("crates/aa/Cargo.toml"),
            "[package]\nname = \"aa\"\n\n[dependencies]\nbb = \"1\"\n",
        )
        .expect("re-declarar dependencia");
        let g = build(&map, &cfg);
        assert!(
            g.edges.get(caller).map(|e| e.contains(target)).unwrap_or(false),
            "crate declarado: la arista existe"
        );
        assert!(
            !g.strong_edges
                .get(caller)
                .map(|e| e.contains(target))
                .unwrap_or(false),
            "pero débil: nombre pelado sin ruta ni use que lo desambigüe"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    // T-RUST-19DU: el escaneo léxico Go no puede cortar `&str` por una
    // posición en bytes que caiga dentro de un carácter de más de un byte.
    // Cada relleno mide distinto (ñ 2 bytes, → 3, 😀 4) y se prueba en
    // comentario, cadena, tag de struct, dentro de un interface y pegado a
    // las palabras `struct` / `interface`.
    #[test]
    fn go_texto_no_ascii_no_panica_19du() {
        for relleno in ["ñ", "→", "😀"] {
            let r = relleno;
            let src = format!(
                "package a\n\n// {r} comentario, pegado a struct{r} y a {r}interface\ntype T struct {{\n\tX int `json:\"{r}\"`\n}}\n\ntype O struct {{\n\tY\n}}\n\ntype I interface {{\n\tHola() string // {r}\n\tM{r}() string\n}}\n\nfunc F() string {{ return \"{r}\" }}\n"
            );
            assert_eq!(
                embeds_de_structs(&src),
                vec![("O".to_owned(), "Y".to_owned())],
                "{relleno}: el embed anónimo se lee igual"
            );
            assert_eq!(
                metodos_de_interfaces(&src),
                ["Hola".to_owned()].into_iter().collect(),
                "{relleno}: los métodos ASCII se leen igual"
            );
        }
    }

    // T-RUST-19DU (parte 3): un archivo Go cortado o con llaves sin cerrar
    // tampoco bota el escaneo; no inventa cuerpo y sigue con el siguiente.
    #[test]
    fn go_archivo_cortado_no_panica_19du() {
        let cortado = "package a\n\n// ñ\ntype T struct {\n\tX int `json:\"→\"`\n";
        assert!(
            embeds_de_structs(cortado).is_empty(),
            "sin cierre no hay cuerpo"
        );
        let interfaz = "package a\n\ntype I interface {\n\tHola() string // 😀\n";
        assert!(
            metodos_de_interfaces(interfaz).is_empty(),
            "interface sin cierre no hay cuerpo"
        );
        let despues = format!("{cortado}\ntype O struct {{\n\tY\n}}\n");
        assert_eq!(
            embeds_de_structs(&despues),
            vec![("O".to_owned(), "Y".to_owned())],
            "el bloque cerrado que sigue sí se lee"
        );
    }
}
