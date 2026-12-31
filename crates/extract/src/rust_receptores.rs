//! Tipos de receptor en Rust: qué tipo tiene `x` en `x.m()`.
//!
//! Recorre el árbol una vez, con los ámbitos de bloque de Rust, y deja los
//! mismos hechos que Go y TypeScript: los campos de cada tipo, de quién toma
//! métodos (`impl Trait for T`, `Deref`), lo que devuelve cada función y la
//! cadena de cada receptor. Un nombre viaja con la ruta de su módulo, porque
//! el `impl` de un tipo puede estar en otro archivo.
//!
//! Lo que se mira a través de `&`, `Box`, `Rc` o `Arc` es el tipo de dentro;
//! `Option`, `Result`, `Vec` y los demás que hay que abrir cuentan como un
//! contenedor.

use crate::children_of;
use crate::receptor::{self, linea, nombrados, Ambitos, Cadena, Ligadura, Tipos, BASE, ELEMENTO, RASGO};
use mcview_facts::{DeferredReceiver, MethodOwner, ReceiverStep, TypeFacts};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use tree_sitter::Node;

const HONDO: u8 = 16;
const TEXTO_CORTO: usize = 48;

/// Se ven a través: `x.m()` llega al tipo de dentro.
const TRANSPARENTES: &[&str] = &[
    "Box", "Rc", "Arc", "Cow", "Pin", "Ref", "RefMut", "MutexGuard", "RwLockReadGuard",
    "RwLockWriteGuard", "LazyLock", "LazyCell", "Lazy", "ManuallyDrop",
];
/// Hay que abrirlos para llegar a lo de dentro.
const CONTENEDORES: &[&str] = &[
    "Option", "Result", "Vec", "VecDeque", "HashSet", "BTreeSet", "BinaryHeap", "LinkedList",
    "Mutex", "RwLock", "RefCell", "Cell", "Weak", "OnceCell", "OnceLock",
];
const MAPAS: &[&str] = &["HashMap", "BTreeMap"];
/// `impl Iterator<Item = T>` es un contenedor de `T`.
const ITERADORES: &[&str] =
    &["Iterator", "IntoIterator", "DoubleEndedIterator", "ExactSizeIterator", "Stream"];
/// Métodos de la biblioteca que pasan cada elemento a su función.
const CON_ELEMENTO: &[&str] = &[
    "all", "and_then", "any", "filter", "filter_map", "find", "find_map", "flat_map", "for_each",
    "inspect", "is_none_or", "is_ok_and", "is_some_and", "map", "map_or", "map_while",
    "max_by_key", "min_by_key", "partition", "position", "retain", "skip_while", "sort_by_key",
    "take_while",
];
/// Los que le pasan dos.
const CON_DOS: &[&str] = &["sort_by", "sort_unstable_by", "max_by", "min_by", "reduce"];

/// Lo que ve un archivo al nombrar algo.
pub(crate) struct Vista<'a> {
    pub base: &'a [String],
    pub own_crate: Option<&'a str>,
    pub use_map: &'a BTreeMap<String, Vec<String>>,
    pub mod_decls: &'a BTreeSet<String>,
    pub same_file: &'a BTreeSet<String>,
    pub con_glob: bool,
}

type Ligaduras<'a> = Vec<(&'a str, Option<Cadena>)>;

/// T-RUST-19FZ: un alias de tipo de nivel de modulo de este archivo
/// (`type Res<T> = …`), con sus parametros y el nodo de la derecha.
/// `None` en el mapa: dos definiciones del mismo nombre (p. ej. bajo
/// `cfg` opuestos) con derechas distintas; no se expande ninguna.
#[derive(Clone)]
struct DefAlias<'a> {
    params: Vec<String>,
    rhs: Node<'a>,
}

struct Pase<'a> {
    src: &'a str,
    v: Vista<'a>,
    de_macro: BTreeSet<String>,
    /// T-RUST-19FZ: alias de tipo del archivo por ruta calificada.
    defs_alias: BTreeMap<String, Option<DefAlias<'a>>>,
    /// T-RUST-19FZ (F4): nombres pelados de esos alias, una vez por
    /// archivo; `alias_dudoso` pregunta aquí sin recorrer el mapa.
    nombres_alias: BTreeSet<String>,
    /// Tipos propios (`struct`, `enum`, `union`, `trait`) por ruta
    /// calificada: en su modulo ganan al alias homonimo de otro.
    tipos_modulo: BTreeSet<String>,
    /// T-RUST-19FZ: sustituciones de parametros abiertas al evaluar
    /// una derecha (la de un alias ajeno al expandir, o la del propio
    /// alias al anotar su `<base>`: el parametro vale su nombre).
    sust: Vec<BTreeMap<String, String>>,
    /// T-RUST-19FZ: alias en expansion (tope contra ciclos).
    expandiendo: Vec<String>,
    /// T-RUST-19FZ devolución 2 (costo): lo que `alias_def` ya
    /// resolvió por (módulo en curso, segmentos) en este archivo;
    /// `expandir_alias` y `alias_dudoso` preguntan lo mismo seguido.
    alias_memo: HashMap<String, Option<String>>,
    ambitos: Ambitos,
    /// Módulo de lo que se está leyendo: el del archivo más los `mod` abiertos.
    modulo: Vec<String>,
    /// Tipo que nombra `Self` en cada `impl` o `trait` abierto.
    propios: Vec<Option<String>>,
    /// Parámetros de tipo abiertos y el trait que los acota.
    genericos: Vec<Vec<(&'a str, Option<String>)>>,
    /// Lo que se liga al entrar a un nodo que aún no se visita.
    al_entrar: HashMap<usize, Ligaduras<'a>>,
    metodos: Vec<MethodOwner>,
    out: Tipos,
}

/// T-RUST-19FZ: junta los alias de tipo de nivel de modulo del
/// archivo (los de dentro de un `fn`/`impl` no: no son el tipo de
/// ningun receptor ajeno). Dos definiciones de la misma ruta con
/// derechas distintas quedan ambiguas (`None`).
fn recoger_alias<'a>(
    n: Node<'a>,
    src: &'a str,
    prefijo: &mut String,
    en_modulo: bool,
    out: &mut BTreeMap<String, Option<DefAlias<'a>>>,
    tipos: &mut BTreeSet<String>,
) {
    let kind = n.kind();
    if matches!(kind, "struct_item" | "enum_item" | "union_item" | "trait_item") && en_modulo {
        if let Some(nombre) = n.child_by_field_name("name") {
            tipos.insert(format!(
                "{prefijo}{}",
                &src[nombre.start_byte()..nombre.end_byte()]
            ));
        }
        return;
    }
    if kind == "mod_item" && en_modulo {
        if let Some(nombre) = n.child_by_field_name("name") {
            // El prefijo es una sola cadena con `::` final: entrar y
            // salir de un `mod` no clona el vector de segmentos.
            let antes = prefijo.len();
            prefijo.push_str(&src[nombre.start_byte()..nombre.end_byte()]);
            prefijo.push_str("::");
            for c in children_of(n) {
                recoger_alias(c, src, prefijo, true, out, tipos);
            }
            prefijo.truncate(antes);
        }
        return;
    }
    if kind == "type_item" && en_modulo {
        if let (Some(nombre), Some(rhs)) =
            (n.child_by_field_name("name"), n.child_by_field_name("type"))
        {
            let params: Vec<String> = n
                .child_by_field_name("type_parameters")
                .map(nombrados)
                .unwrap_or_default()
                .iter()
                .filter_map(|p| p.child_by_field_name("name"))
                .map(|p| src[p.start_byte()..p.end_byte()].to_owned())
                .collect();
            let clave =
                format!("{prefijo}{}", &src[nombre.start_byte()..nombre.end_byte()]);
            let def = DefAlias { params, rhs };
            match out.get(&clave) {
                Some(Some(prev))
                    if prev.params == def.params
                        && src[prev.rhs.start_byte()..prev.rhs.end_byte()]
                            == src[def.rhs.start_byte()..def.rhs.end_byte()] => {}
                Some(_) => {
                    out.insert(clave, None);
                }
                None => {
                    out.insert(clave, Some(def));
                }
            }
        }
        return;
    }
    // El `declaration_list` de un `mod … { … }` no corta el nivel de
    // modulo (sus hijos son los items del modulo); el de un `impl`/
    // `trait` ya llega con `en_modulo` en falso. Bajo cualquier otro nodo
    // no hay nada de nivel de modulo: no se baja.
    if en_modulo && matches!(kind, "source_file" | "declaration_list") {
        for c in children_of(n) {
            recoger_alias(c, src, prefijo, true, out, tipos);
        }
    }
}

pub(crate) fn tipos_rust<'a>(raiz: Node<'a>, src: &'a str, v: Vista<'a>) -> TypeFacts {
    let modulo = v.base.to_vec();
    let mut defs_alias: BTreeMap<String, Option<DefAlias<'a>>> = BTreeMap::new();
    let mut tipos_modulo: BTreeSet<String> = BTreeSet::new();
    // Costo (F6): sin `type ` en el texto no hay alias que recoger;
    // ni siquiera se arma el mapa ni se recorre el árbol para eso.
    if src.contains("type ") || src.contains("type\t") || src.contains("type\n") {
        let mut prefijo = if v.base.is_empty() {
            String::new()
        } else {
            format!("{}::", v.base.join("::"))
        };
        recoger_alias(raiz, src, &mut prefijo, true, &mut defs_alias, &mut tipos_modulo);
    }
    let nombres_alias: BTreeSet<String> = defs_alias
        .keys()
        .filter_map(|k| k.rsplit("::").next().map(str::to_owned))
        .collect();
    let mut p = Pase {
        src,
        v,
        de_macro: BTreeSet::new(),
        defs_alias,
        nombres_alias,
        tipos_modulo,
        sust: Vec::new(),
        expandiendo: Vec::new(),
        alias_memo: HashMap::new(),
        ambitos: Ambitos::default(),
        modulo,
        propios: Vec::new(),
        genericos: Vec::new(),
        al_entrar: HashMap::new(),
        metodos: Vec::new(),
        out: Tipos::default(),
    };
    p.de_macro = p.tipos_de_macro(raiz);
    receptor::recorrer(raiz, &mut p);
    TypeFacts {
        decl_fields: p.out.decl_fields,
        fn_returns: p.out.fn_returns,
        fn_returns_concretos: Vec::new(),
        deferred_receivers: p.out.deferred_receivers,
        method_owners: p.metodos,
    }
}

fn abre_ambito(kind: &str) -> bool {
    matches!(
        kind,
        "function_item"
            | "block"
            | "closure_expression"
            | "match_arm"
            | "if_expression"
            | "while_expression"
            | "for_expression"
    )
}

fn con_genericos(kind: &str) -> bool {
    matches!(
        kind,
        "function_item"
            | "function_signature_item"
            | "impl_item"
            | "trait_item"
            | "struct_item"
            | "enum_item"
            | "union_item"
            | "type_item"
    )
}

/// `(F, cotas)` de cada parámetro de tipo de `n`, también los del `where`.
fn cotas_de(n: Node) -> Vec<(Node, Node)> {
    let genericos = n.child_by_field_name("type_parameters").map(nombrados).unwrap_or_default();
    let donde = children_of(n).into_iter().filter(|c| c.kind() == "where_clause");
    genericos
        .into_iter()
        .map(|p| (p, "name"))
        .chain(donde.flat_map(nombrados).map(|p| (p, "left")))
        .filter_map(|(p, campo)| Some((p.child_by_field_name(campo)?, p.child_by_field_name("bounds")?)))
        .collect()
}

/// Las partes de un patrón de tupla, cada una con su lugar. Se cuentan las
/// comas porque `_` no es un nodo con nombre: en `(_, b)`, `b` es la segunda.
/// Tras un `..` el lugar no se sabe.
fn con_lugar(n: Node<'_>) -> Vec<(Option<usize>, Node<'_>)> {
    let mut lugar = Some(0);
    let mut out = Vec::new();
    for c in crate::children_of(n) {
        match c.kind() {
            "," => lugar = lugar.map(|l| l + 1),
            "remaining_field_pattern" => lugar = None,
            _ if c.is_named() && !c.is_extra() => out.push((lugar, c)),
            _ => {}
        }
    }
    out
}

fn es_tipo(nombre: &str) -> bool {
    nombre.starts_with(|c: char| c.is_ascii_uppercase())
}

impl<'a> receptor::Visita<'a> for Pase<'a> {
    fn entrar(&mut self, n: Node<'a>, _: Option<Node<'a>>) {
        let kind = n.kind();
        if abre_ambito(kind) {
            self.ambitos.abrir();
        }
        if con_genericos(kind) {
            let nombres = self.leer_genericos(n);
            self.genericos.push(nombres);
        }
        match kind {
            "mod_item" => {
                if let Some(nombre) = n.child_by_field_name("name") {
                    self.modulo.push(self.texto(nombre).to_owned());
                }
            }
            "impl_item" => self.entrar_impl(n),
            "trait_item" => {
                let propio = self.declarado(n);
                self.out.campo(propio.as_deref().unwrap_or(""), RASGO, "", String::new());
                // T-RUST-19GY devolución 1: los supertraits de la
                // cabecera (`trait Sub: Super`) son bases declaradas
                // del trait, como el trait de un `impl` lo es del tipo:
                // salen de la declaración, nunca de una mención en una
                // firma. Lo que no se lee como tipo (vidas, cotas
                // raras) no entra.
                if let Some(owner) = propio.clone() {
                    if let Some(supers) = n.child_by_field_name("supertraits") {
                        for hijo in nombrados(supers) {
                            if let Some(t) = self.tipo(hijo) {
                                self.out.campo(&owner, BASE, "", t);
                            }
                        }
                    }
                }
                self.propios.push(propio);
            }
            "function_item" | "function_signature_item" => self.anotar_funcion(n),
            "struct_item" | "union_item" | "enum_item" => self.anotar_tipo(n),
            "type_item" => {
                // T-RUST-19FZ: los parametros del alias valen su
                // nombre marcado (`$T`) al leer la derecha, para que
                // la `<base>` guardada conserve donde va cada
                // argumento (`type R<T> = Result<Vec<T>, E>` →
                // `[][]$T`) sin que un tipo concreto pelado pueda
                // coincidir con un parametro (F2: `$` no sale en un
                // identificador de Rust); el grafo sustituye solo
                // los marcados al encontrar el alias en otro archivo.
                // Sin esto, un parametro sin cota no tenia `<base>`.
                let params: BTreeMap<String, String> = self
                    .genericos
                    .last()
                    .map(|g| {
                        g.iter()
                            .filter(|(nombre, _)| {
                                n.child_by_field_name("type_parameters")
                                    .map(nombrados)
                                    .unwrap_or_default()
                                    .iter()
                                    .any(|p| {
                                        p.child_by_field_name("name")
                                            .is_some_and(|x| self.texto(x) == *nombre)
                                    })
                            })
                            .map(|(nombre, _)| (nombre.to_string(), format!("${nombre}")))
                            .collect()
                    })
                    .unwrap_or_default();
                self.sust.push(params);
                let destino = n.child_by_field_name("type").and_then(|t| self.tipo(t));
                self.sust.pop();
                if let (Some(owner), Some(t)) = (self.declarado(n), destino) {
                    self.out.campo(&owner, BASE, "", t);
                }
            }
            "const_item" | "static_item" => {
                let tipo = n.child_by_field_name("type").and_then(|t| self.tipo(t));
                if let (Some(nombre), Some(t)) = (n.child_by_field_name("name"), tipo) {
                    self.out.retorno(linea(n), self.texto(nombre), "", t);
                }
            }
            "for_expression" => self.preparar_for(n),
            "match_expression" => self.preparar_match(n),
            "call_expression" => self.entrar_llamada(n),
            "closure_expression" => self.ligar_clausura(n),
            "token_tree" => self.leer_tokens(n),
            "scoped_identifier" => {
                if let Some(segs) = self.segmentos(n) {
                    self.anotar_asociada(linea(n), &segs);
                }
            }
            _ => {}
        }
        if let Some(ligaduras) = self.al_entrar.remove(&n.id()) {
            self.ligar_todas(ligaduras);
        }
    }

    fn salir(&mut self, n: Node<'a>, _: Option<Node<'a>>) {
        let kind = n.kind();
        match kind {
            "mod_item" => {
                self.modulo.pop();
            }
            "impl_item" | "trait_item" => {
                self.propios.pop();
            }
            "let_declaration" | "let_condition" => self.ligar_let(n),
            _ => {}
        }
        if con_genericos(kind) {
            self.genericos.pop();
        }
        if abre_ambito(kind) {
            self.ambitos.cerrar();
        }
    }
}

impl<'a> Pase<'a> {
    fn texto(&self, n: Node) -> &'a str {
        &self.src[n.start_byte()..n.end_byte()]
    }

    fn segmentos(&self, n: Node) -> Option<Vec<String>> {
        match n.kind() {
            // `<Caja>::nueva`, `Caja::<T>::nueva`: la ruta es `Caja`.
            "bracketed_type" => self.segmentos(n.named_child(0)?),
            "generic_type" => self.segmentos(n.child_by_field_name("type")?),
            "scoped_identifier" | "scoped_type_identifier" => {
                let mut segs = match n.child_by_field_name("path") {
                    Some(p) => self.segmentos(p)?,
                    None => Vec::new(),
                };
                segs.push(self.texto(n.child_by_field_name("name")?).to_owned());
                Some(segs)
            }
            _ => crate::rust_extract::path_segments(n, self.src),
        }
    }

    /// Los tipos con `impl` propio que el archivo no declara ni importa: los
    /// escribió una macro (`bitflags! { struct Modo … }`), y viven aquí.
    fn tipos_de_macro(&self, raiz: Node) -> BTreeSet<String> {
        if self.v.con_glob {
            return BTreeSet::new();
        }
        nombrados(raiz)
            .into_iter()
            .filter(|n| n.kind() == "impl_item" && n.child_by_field_name("trait").is_none())
            .filter_map(|n| n.child_by_field_name("type"))
            .filter(|t| t.kind() == "type_identifier")
            .map(|t| self.texto(t).to_owned())
            .filter(|t| !self.v.same_file.contains(t) && !self.v.use_map.contains_key(t))
            .collect()
    }

    /// La ruta con módulo de un nombre escrito. Con un `use m::*` a la vista,
    /// un nombre que nadie liga queda como `*::Nombre`: lo busca el grafo.
    fn ruta(&self, segs: &[String]) -> Option<String> {
        if let [nombre] = segs {
            if !self.v.use_map.contains_key(nombre) {
                if self.v.same_file.contains(nombre) || self.de_macro.contains(nombre) {
                    return Some(self.en_modulo(nombre));
                }
                return (self.v.con_glob
                    && es_tipo(nombre)
                    && !crate::rust_extract::PRELUDE_TYPES.contains(&nombre.as_str()))
                .then(|| format!("*::{nombre}"));
            }
        }
        let segs = match segs {
            [nombre] => self.v.use_map.get(nombre)?.as_slice(),
            _ => segs,
        };
        crate::rust_extract::resolve_path(
            &self.modulo,
            self.v.own_crate,
            self.v.use_map,
            self.v.mod_decls,
            segs,
        )
        .map(|p| p.join("::"))
    }

    fn en_modulo(&self, nombre: &str) -> String {
        let mut p = self.modulo.clone();
        p.push(nombre.to_owned());
        p.join("::")
    }

    /// T-RUST-19FZ: lo que vale un parametro de alias en la lectura
    /// en curso (el innermost manda), si lo hay.
    fn sustitucion_de(&self, nombre: &str) -> Option<String> {
        self.sust.iter().rev().find_map(|m| m.get(nombre).cloned())
    }

    /// T-RUST-19FZ: la definicion del alias que `segs` nombra en este
    /// archivo, si la hay y es unica. Como en Rust (F4): manda la ruta
    /// ya resuelta (`use`/`crate::`/`super::`/`self::` incluidos) o el
    /// mismo modulo en curso. Sin alias en el archivo no se arma ruta
    /// alguna (Costo). Ni la raiz del archivo ni «el unico alias con
    /// ese nombre» son atajos: desde un modulo hijo, un alias de la
    /// raiz no gana a un `use …::*` (F1) y un hermano no lo trae (e01).
    /// Un nombre traido por `use` de otro archivo nunca cae al alias
    /// homonimo de este.
    fn alias_def(&mut self, segs: &[String]) -> Option<(String, DefAlias<'a>)> {
        if self.defs_alias.is_empty() {
            return None;
        }
        let mut clave_memo = String::new();
        for m in &self.modulo {
            clave_memo.push_str(m);
            clave_memo.push_str("::");
        }
        clave_memo.push('|');
        for (i, s) in segs.iter().enumerate() {
            if i > 0 {
                clave_memo.push_str("::");
            }
            clave_memo.push_str(s);
        }
        if let Some(hit) = self.alias_memo.get(&clave_memo) {
            return hit.as_ref().and_then(|c| {
                self.defs_alias
                    .get(c)
                    .cloned()
                    .flatten()
                    .map(|d| (c.clone(), d))
            });
        }
        let defs = &self.defs_alias;
        let buscar = |clave: &str| defs.get(clave).cloned().flatten().map(|d| (clave.to_owned(), d));
        let resultado = match self.ruta(segs) {
            Some(r) => match buscar(&r) {
                Some(hit) => Some(hit),
                None => {
                    let mut cand = String::new();
                    for m in &self.modulo {
                        cand.push_str(m);
                        cand.push_str("::");
                    }
                    for (i, s) in segs.iter().enumerate() {
                        if i > 0 {
                            cand.push_str("::");
                        }
                        cand.push_str(s);
                    }
                    buscar(&cand)
                }
            },
            None => {
                let mut cand = String::new();
                for m in &self.modulo {
                    cand.push_str(m);
                    cand.push_str("::");
                }
                for (i, s) in segs.iter().enumerate() {
                    if i > 0 {
                        cand.push_str("::");
                    }
                    cand.push_str(s);
                }
                buscar(&cand)
            }
        };
        self.alias_memo
            .insert(clave_memo, resultado.as_ref().map(|(c, _)| c.clone()));
        resultado
    }

    /// T-RUST-19FZ: `true` si `segs` nombra un alias de este archivo al
    /// que la ruta escrita no llega como en Rust (lo de `alias_def` ya
    /// fallo): vive en otro modulo, y aqui puede haber un comodin o un
    /// tipo homonimo. No se adivina: ver [`Self::ruta_sin_seguir`].
    fn alias_dudoso(&mut self, segs: &[String]) -> bool {
        let Some(nombre) = segs.last() else { return false };
        if !self.nombres_alias.contains(nombre.as_str()) {
            return false;
        }
        // Si la ruta escrita si llega a la definicion de este archivo,
        // el fallo de `expandir_alias` vino de los argumentos (p. ej.
        // un `String` sin ruta), no de la ruta: que siga la via del
        // grafo con lo escrito, no se bloquea.
        if self.alias_def(segs).is_some() {
            return false;
        }
        if segs.len() == 1 {
            return !self.v.use_map.contains_key(nombre.as_str())
                && !self.tipos_modulo.contains(&self.en_modulo(nombre));
        }
        // Una ruta calificada solo compite con el alias si la definicion
        // vive justo ahi: en `type Base = base::Base;` el nombre coincide,
        // pero `base::Base` es otra cosa y sigue su via.
        let escrita: Vec<&str> = segs
            .iter()
            .map(String::as_str)
            .skip_while(|s| {
                matches!(*s, "crate" | "self" | "super") || self.v.own_crate.is_some_and(|c| c == *s)
            })
            .collect();
        let escrita = escrita.join("::");
        self.defs_alias
            .keys()
            .any(|k| k.strip_suffix(&escrita).is_some_and(|p| p.is_empty() || p.ends_with("::")))
    }

    /// T-RUST-19FZ: lee el tipo escrito siguiendo la definicion del
    /// alias de este archivo que `segs` nombra, sustituyendo sus
    /// parametros por los argumentos escritos (`args`, ya leidos).
    /// `None` si no hay alias, si la cadena cicla (tope fijo de
    /// saltos) o si algun argumento no se pudo leer: el llamante
    /// sigue como siempre. Un `struct Result` propio no esta en
    /// `defs_alias` y nunca expande.
    /// La ruta escrita, marcada para que el grafo la busque por su nombre
    /// sin sustituir la definicion del alias al que llegue.
    fn ruta_sin_seguir(&self, segs: &[String]) -> Option<String> {
        self.ruta(segs).map(|r| r + receptor::SIN_SEGUIR)
    }

    fn expandir_alias(&mut self, segs: &[String], args: &[Option<String>]) -> Option<String> {
        let (clave, def) = self.alias_def(segs)?;
        if self.expandiendo.len() >= 8 || self.expandiendo.contains(&clave) {
            return None;
        }
        if !def.params.is_empty() && def.params.len() != args.len() {
            return None;
        }
        let mut mapa: BTreeMap<String, String> = BTreeMap::new();
        for (param, arg) in def.params.iter().zip(args.iter()) {
            mapa.insert(param.clone(), arg.clone()?);
        }
        self.expandiendo.push(clave);
        self.sust.push(mapa);
        let r = self.tipo(def.rhs);
        self.sust.pop();
        self.expandiendo.pop();
        r
    }

    fn declarado(&self, n: Node) -> Option<String> {
        Some(self.en_modulo(self.texto(n.child_by_field_name("name")?)))
    }

    fn propio(&self) -> Option<String> {
        self.propios.last()?.clone()
    }

    /// Los parámetros de tipo de `n` con el único trait propio que los acota.
    fn leer_genericos(&mut self, n: Node<'a>) -> Vec<(&'a str, Option<String>)> {
        let mut out: Vec<(&'a str, Option<String>)> = Vec::new();
        for p in n.child_by_field_name("type_parameters").map(nombrados).unwrap_or_default() {
            if let Some(nombre) = p.child_by_field_name("name") {
                if p.kind() == "type_parameter" {
                    let cota = p.child_by_field_name("bounds").and_then(|b| self.cota(b));
                    out.push((self.texto(nombre), cota));
                }
            }
        }
        for donde in children_of(n).into_iter().filter(|c| c.kind() == "where_clause") {
            for p in nombrados(donde) {
                let (Some(izq), Some(cotas)) =
                    (p.child_by_field_name("left"), p.child_by_field_name("bounds"))
                else {
                    continue;
                };
                let nombre = self.texto(izq);
                if let Some(hueco) = out.iter_mut().find(|(g, c)| *g == nombre && c.is_none()) {
                    hueco.1 = self.cota(cotas);
                }
            }
        }
        out
    }

    fn cota(&mut self, cotas: Node<'a>) -> Option<String> {
        let mut vistas = nombrados(cotas).into_iter().filter_map(|c| self.tipo(c));
        let unica = vistas.next()?;
        vistas.next().is_none().then_some(unica)
    }

    fn argumentos(&self, n: Node<'a>) -> Vec<Node<'a>> {
        n.child_by_field_name("type_arguments").map(nombrados).unwrap_or_default()
    }

    /// Un elemento de una tupla, si nombra un tipo concreto.
    fn elemento_escrito(&mut self, e: Node<'a>) -> Option<String> {
        let texto = self.texto(e);
        let abierto = self.genericos.iter().flatten().any(|(g, _)| receptor::nombra(texto, g));
        if abierto || ["dyn", "impl"].iter().any(|p| receptor::nombra(texto, p)) {
            return None;
        }
        self.tipo(e).filter(|t| !t.contains('$') && !t.contains(receptor::SIN_SEGUIR))
    }

    /// El tipo escrito, o `None` si no nombra uno que se pueda seguir.
    fn tipo(&mut self, n: Node<'a>) -> Option<String> {
        match n.kind() {
            "reference_type" | "pointer_type" => self.tipo(n.child_by_field_name("type")?),
            "parenthesized_type" => self.tipo(n.named_child(0)?),
            // T-RUST-19GG: una tupla viaja como `(A,B)` y el grafo elige
            // el elemento. Uno que no se sigue (primitivo, parámetro
            // abierto, `dyn`, `impl`) va como `_` y no anula a los demás.
            "tuple_type" => {
                let partes: Vec<Option<String>> =
                    nombrados(n).into_iter().map(|e| self.elemento_escrito(e)).collect();
                partes.iter().any(Option::is_some).then(|| {
                    let partes: Vec<&str> =
                        partes.iter().map(|p| p.as_deref().unwrap_or("_")).collect();
                    format!("({})", partes.join(","))
                })
            }
            "array_type" => Some(ELEMENTO.to_owned() + &self.tipo(n.child_by_field_name("element")?)?),
            "dynamic_type" | "abstract_type" => self.tipo(n.child_by_field_name("trait")?),
            "bounded_type" => self.cota(n),
            "generic_type" | "generic_type_with_turbofish" => {
                let cabeza = n.child_by_field_name("type")?;
                let segs = self.segmentos(cabeza)?;
                let nombre = segs.last()?.as_str();
                let tipos: Vec<Node> = self
                    .argumentos(n)
                    .into_iter()
                    .filter(|a| !matches!(a.kind(), "lifetime" | "type_binding"))
                    .collect();
                let arg_strs: Vec<Option<String>> =
                    tipos.iter().map(|a| self.tipo(*a)).collect();
                let dentro = |i: usize| arg_strs.get(i).cloned().flatten();
                // T-RUST-19FZ: si la cabeza es un alias de tipo de
                // este archivo, manda su definicion (con los
                // argumentos en su posicion), no el nombre: un
                // `struct Result` propio no expande y sigue abajo.
                if let Some(exp) = self.expandir_alias(&segs, &arg_strs) {
                    return Some(exp);
                }
                if self.alias_dudoso(&segs) {
                    return self.ruta_sin_seguir(&segs);
                }
                if self.v.same_file.contains(nombre) && segs.len() == 1 {
                    return self.ruta(&segs);
                }
                if TRANSPARENTES.contains(&nombre) {
                    dentro(0)
                } else if CONTENEDORES.contains(&nombre) {
                    Some(ELEMENTO.to_owned() + &dentro(0)?)
                } else if MAPAS.contains(&nombre) {
                    Some(ELEMENTO.to_owned() + &dentro(1)?)
                } else if ITERADORES.contains(&nombre) {
                    Some(ELEMENTO.to_owned() + &self.asociado(n)?)
                } else if nombre == "Future" {
                    self.asociado(n)
                } else {
                    // T-RUST-19FZ: la cabeza puede ser un alias de
                    // otro archivo: viajan sus argumentos entre
                    // `<…>` para que el grafo sustituya en la
                    // definicion (ver `receptor::encontrar_hasta`).
                    // Sin argumentos legibles, como siempre.
                    self.ruta(&segs).map(|mut r| {
                        if !arg_strs.is_empty() && arg_strs.iter().all(|a| a.is_some()) {
                            r.push('<');
                            r.push_str(
                                &arg_strs
                                    .iter()
                                    .map(|a| a.clone().unwrap())
                                    .collect::<Vec<_>>()
                                    .join(","),
                            );
                            r.push('>');
                        }
                        r
                    })
                }
            }
            "type_identifier" | "scoped_type_identifier" | "identifier" | "scoped_identifier" => {
                let segs = self.segmentos(n)?;
                let nombre = segs.first()?.as_str();
                // T-RUST-19FZ: un parametro de alias en la lectura
                // de una derecha vale lo sustituido (o su nombre al
                // anotar la definicion).
                if segs.len() == 1 {
                    if let Some(sust) = self.sustitucion_de(nombre) {
                        return Some(sust);
                    }
                }
                let abierto = self
                    .genericos
                    .iter()
                    .rev()
                    .flatten()
                    .find(|(g, _)| *g == nombre);
                match (nombre, segs.len()) {
                    ("Self", 1) => self.propio(),
                    ("Self", _) => None,
                    (_, 1) if abierto.is_some() => abierto?.1.clone(),
                    _ if abierto.is_some() => None,
                    _ if self.alias_dudoso(&segs) => self.ruta_sin_seguir(&segs),
                    _ => self
                        .expandir_alias(&segs, &[])
                        .or_else(|| self.ruta(&segs)),
                }
            }
            _ => None,
        }
    }

    /// El `T` de `Item = T`.
    fn asociado(&mut self, n: Node<'a>) -> Option<String> {
        let args = self.argumentos(n);
        let par = args.into_iter().find(|a| a.kind() == "type_binding")?;
        self.tipo(par.child_by_field_name("type")?)
    }

    /// `Tipo::Variante` y `Tipo` escritos en un patrón o un literal: el tipo y
    /// el prefijo de sus campos.
    fn tipo_y_variante(&self, segs: &[String]) -> Option<(String, String)> {
        let importado = match segs {
            [nombre] => self.v.use_map.get(nombre).map(Vec::as_slice),
            _ => None,
        };
        let segs = importado.unwrap_or(segs);
        if let [antes @ .., dueno, variante] = segs {
            if es_tipo(dueno) && es_tipo(variante) {
                let mut ruta = antes.to_vec();
                ruta.push(dueno.clone());
                let owner = if dueno == "Self" { self.propio()? } else { self.ruta(&ruta)? };
                return Some((owner, format!("{variante}.")));
            }
        }
        match segs {
            [uno] if uno == "Self" => Some((self.propio()?, String::new())),
            _ => Some((self.ruta(segs)?, String::new())),
        }
    }

    fn expresion(&mut self, n: Node<'a>, hondo: u8) -> Option<Cadena> {
        if hondo == 0 {
            return None;
        }
        let mut de = |campo: &str| self.expresion(n.child_by_field_name(campo)?, hondo - 1);
        match n.kind() {
            "parenthesized_expression" | "await_expression" | "unsafe_block" => {
                self.expresion(*nombrados(n).first()?, hondo - 1)
            }
            "reference_expression" => de("value"),
            "unary_expression" => (self.texto(n).starts_with('*'))
                .then(|| self.expresion(n.named_child(0)?, hondo - 1))?,
            "try_expression" => {
                receptor::elemento(self.expresion(*nombrados(n).first()?, hondo - 1)?)
            }
            "type_cast_expression" => {
                Some(receptor::raiz(&self.tipo(n.child_by_field_name("type")?)?))
            }
            "index_expression" => {
                let partes = nombrados(n);
                let dentro = self.expresion(*partes.first()?, hondo - 1)?;
                match partes.get(1)?.kind() {
                    "range_expression" => Some(dentro),
                    _ => receptor::elemento(dentro),
                }
            }
            "struct_expression" => {
                let mut nombre = n.child_by_field_name("name")?;
                if nombre.kind() == "generic_type_with_turbofish" {
                    nombre = nombre.child_by_field_name("type")?;
                }
                Some(receptor::raiz(&self.tipo_y_variante(&self.segmentos(nombre)?)?.0))
            }
            "self" => Some(receptor::yo(&self.propio()?)),
            "identifier" => match self.ambitos.de(self.texto(n)) {
                Ligadura::Conocida(c) => Some(c.clone()),
                Ligadura::Desconocida => None,
                Ligadura::Libre => self.nombre_suelto(&self.segmentos(n)?),
            },
            "scoped_identifier" => self.nombre_suelto(&self.segmentos(n)?),
            "field_expression" => {
                receptor::campo(de("value")?, self.texto(n.child_by_field_name("field")?))
            }
            "call_expression" => self.llamada(n, hondo),
            "block" => match nombrados(n).as_slice() {
                [uno] => self.expresion(*uno, hondo - 1),
                [.., ultimo] if Self::raiz_sin_variable(*ultimo) => {
                    self.expresion(*ultimo, hondo - 1)
                }
                _ => None,
            },
            "else_clause" => self.expresion(*nombrados(n).first()?, hondo - 1),
            "if_expression" => self.valor_if(n, hondo),
            "match_expression" => self.valor_match(n, hondo),
            _ => None,
        }
    }

    /// Un valor nombrado sin ligadura local: una constante o un tipo unidad.
    fn nombre_suelto(&self, segs: &[String]) -> Option<Cadena> {
        if !es_tipo(segs.last()?) {
            return None;
        }
        let (owner, variante) = self.tipo_y_variante(segs)?;
        if variante.is_empty() {
            Some(libre(&owner))
        } else {
            Some(receptor::raiz(&owner))
        }
    }

    /// La raíz de una cadena (`a` en `a.b().c?`): `true` si no es una
    /// variable, que el propio bloque pudo volver a ligar.
    fn raiz_sin_variable(n: Node<'a>) -> bool {
        let dentro = match n.kind() {
            "scoped_identifier" | "struct_expression" | "self" => return true,
            "call_expression" | "generic_function" => n.child_by_field_name("function"),
            "field_expression" => n.child_by_field_name("value"),
            "try_expression" | "await_expression" | "parenthesized_expression" => n.named_child(0),
            _ => None,
        };
        dentro.is_some_and(Self::raiz_sin_variable)
    }

    /// Lo que vale una rama, con las variables que ligó su patrón.
    fn valor_rama(&mut self, v: Node<'a>, ligadas: Ligaduras<'a>, hondo: u8) -> Option<Cadena> {
        let v = match (v.kind(), nombrados(v).as_slice()) {
            ("block", [uno]) => *uno,
            _ => v,
        };
        if v.kind() == "identifier" {
            let nombre = self.texto(v);
            if let Some((_, cadena)) = ligadas.iter().find(|(l, _)| *l == nombre) {
                return cadena.clone();
            }
        } else if ligadas.iter().any(|(l, _)| receptor::nombra(self.texto(v), l)) {
            // Usa la variable del patrón en algo más que ella misma, y
            // `expresion` la buscaría en el ámbito de fuera.
            return None;
        }
        self.expresion(v, hondo)
    }

    /// Todas las ramas de un `match` valen lo mismo: basta una que se lea.
    fn valor_match(&mut self, n: Node<'a>, hondo: u8) -> Option<Cadena> {
        let valor = n
            .child_by_field_name("value")
            .and_then(|v| self.expresion(v, hondo - 1));
        nombrados(n.child_by_field_name("body")?).into_iter().find_map(|rama| {
            let v = rama.child_by_field_name("value")?;
            let mut ligadas = Vec::new();
            // `_` no tiene hijo: no liga nada y su valor vale igual.
            if let Some(p) = rama.child_by_field_name("pattern").and_then(|p| p.named_child(0)) {
                self.patron(p, valor.clone(), &mut ligadas);
            }
            self.valor_rama(v, ligadas, hondo - 1)
        })
    }

    /// Lo mismo entre las dos ramas de un `if`. Lo que liga un `if let`
    /// vale solo en la primera; una cadena de `let` no se lee.
    fn valor_if(&mut self, n: Node<'a>, hondo: u8) -> Option<Cadena> {
        let condicion = n.child_by_field_name("condition")?;
        let mut ligadas = Vec::new();
        if condicion.kind() == "let_condition" {
            let valor = condicion
                .child_by_field_name("value")
                .and_then(|v| self.expresion(v, hondo - 1));
            self.patron(condicion.child_by_field_name("pattern")?, valor, &mut ligadas);
        }
        let primera = (condicion.kind() != "let_chain")
            .then(|| self.valor_rama(n.child_by_field_name("consequence")?, ligadas, hondo - 1))
            .flatten();
        primera.or_else(|| self.expresion(n.child_by_field_name("alternative")?, hondo - 1))
    }

    fn llamada(&mut self, n: Node<'a>, hondo: u8) -> Option<Cadena> {
        let mut funcion = n.child_by_field_name("function")?;
        if funcion.kind() == "generic_function" {
            funcion = funcion.child_by_field_name("function")?;
        }
        match funcion.kind() {
            "field_expression" => receptor::retorno(
                self.expresion(funcion.child_by_field_name("value")?, hondo - 1)?,
                self.texto(funcion.child_by_field_name("field")?),
            ),
            "identifier" | "scoped_identifier" => {
                let segs = self.segmentos(funcion)?;
                if let [.., dueno, metodo] = segs.as_slice() {
                    if TRANSPARENTES.contains(&dueno.as_str())
                        && matches!(metodo.as_str(), "new" | "clone" | "from" | "pin")
                    {
                        let args = nombrados(n.child_by_field_name("arguments")?);
                        return self.expresion(*args.first()?, hondo - 1);
                    }
                }
                self.funcion(&segs)
            }
            _ => None,
        }
    }

    /// Lo que devuelve la función nombrada por `segs`.
    fn funcion(&self, segs: &[String]) -> Option<Cadena> {
        match segs {
            [nombre] => matches!(self.ambitos.de(nombre), Ligadura::Libre)
                .then(|| Some(libre(&self.ruta(segs)?)))?,
            [.., dueno, metodo] if es_tipo(dueno) => {
                let (owner, variante) = self.tipo_y_variante(segs)
                    .filter(|_| es_tipo(metodo))
                    .or_else(|| Some((self.tipo_escrito(&segs[..segs.len() - 1])?, String::new())))?;
                if !variante.is_empty() {
                    return Some(receptor::raiz(&owner));
                }
                Some(vec![ReceiverStep::AssocReturn {
                    owner: receptor::nombre_de(&owner).to_owned(),
                    owner_path: owner,
                    method: metodo.clone(),
                    unwrapped: true,
                }])
            }
            _ => Some(libre(&self.ruta(segs)?)),
        }
    }

    fn tipo_escrito(&self, segs: &[String]) -> Option<String> {
        match segs {
            [uno] if uno == "Self" => self.propio(),
            [uno] => match self.genericos.iter().rev().flatten().find(|(g, _)| g == uno) {
                Some((_, cota)) => cota.clone(),
                None => self.ruta(segs),
            },
            _ => self.ruta(segs),
        }
    }

    /// Qué liga un patrón contra un valor de ese tipo.
    fn patron(&self, n: Node<'a>, valor: Option<Cadena>, out: &mut Ligaduras<'a>) {
        match n.kind() {
            "identifier" | "shorthand_field_identifier" => {
                let nombre = self.texto(n);
                if !es_tipo(nombre) {
                    out.push((nombre, valor));
                }
            }
            "mut_pattern" | "ref_pattern" | "reference_pattern" => {
                if let Some(dentro) = nombrados(n).last() {
                    self.patron(*dentro, valor, out);
                }
            }
            "captured_pattern" => {
                for c in nombrados(n) {
                    self.patron(c, valor.clone(), out);
                }
            }
            "or_pattern" => {
                for c in nombrados(n) {
                    self.patron(c, valor.clone(), out);
                }
            }
            "slice_pattern" => {
                let uno = valor.and_then(receptor::elemento);
                for c in nombrados(n) {
                    self.patron(c, uno.clone(), out);
                }
            }
            "tuple_struct_pattern" => {
                let tipo = n.child_by_field_name("type");
                let segs = tipo.and_then(|t| self.segmentos(t)).unwrap_or_default();
                let resto = con_lugar(n).into_iter().filter(|(_, c)| Some(*c) != tipo);
                match segs.last().map(String::as_str) {
                    Some("Some" | "Ok") => {
                        let uno = valor.and_then(receptor::elemento);
                        resto.for_each(|(_, c)| self.patron(c, uno.clone(), out));
                    }
                    _ => {
                        let dueno = self.tipo_y_variante(&segs);
                        for (i, c) in resto {
                            let campo = dueno.as_ref().zip(i).and_then(|((t, variante), i)| {
                                let campo = format!("{variante}{i}");
                                receptor::campo_de_patron(receptor::raiz(t), &campo, i)
                            });
                            self.patron(c, campo, out);
                        }
                    }
                }
            }
            "struct_pattern" => {
                let dueno = n
                    .child_by_field_name("type")
                    .and_then(|t| self.tipo_y_variante(&self.segmentos(t)?));
                let campos = nombrados(n).into_iter().filter(|c| c.kind() == "field_pattern");
                for (i, c) in campos.enumerate() {
                    let Some(nombre) = c.child_by_field_name("name") else { continue };
                    let campo = dueno.as_ref().and_then(|(t, variante)| {
                        let campo = format!("{variante}{}", self.texto(nombre));
                        receptor::campo_de_patron(receptor::raiz(t), &campo, i)
                    });
                    self.patron(c.child_by_field_name("pattern").unwrap_or(nombre), campo, out);
                }
            }
            "tuple_pattern" => {
                // T-RUST-19GG: cada parte toma el elemento de su lugar.
                // Tras un `..` ya no se sabe el lugar.
                for (i, c) in con_lugar(n) {
                    let campo = valor.clone().zip(i).and_then(|(v, i)| {
                        receptor::campo_de_patron(v, &i.to_string(), i)
                    });
                    self.patron(c, campo, out);
                }
            }
            _ => {}
        }
    }

    /// `(i, x)` sobre un mapa o un `enumerate`: el segundo es el elemento.
    fn patron_de_par(&self, n: Node<'a>, uno: Option<Cadena>, out: &mut Ligaduras<'a>) {
        let comas = crate::children_of(n).iter().filter(|c| c.kind() == ",").count();
        if n.kind() != "tuple_pattern" || comas != 1 {
            return self.patron(n, uno, out);
        }
        for (i, c) in con_lugar(n) {
            self.patron(c, uno.clone().filter(|_| i == Some(1)), out);
        }
    }

    fn ligar_todas(&mut self, ligaduras: Ligaduras<'a>) {
        for (nombre, cadena) in ligaduras {
            self.ambitos.ligar(nombre, cadena);
        }
    }

    fn ligar_let(&mut self, n: Node<'a>) {
        let Some(patron) = n.child_by_field_name("pattern") else {
            return;
        };
        let valor = n.child_by_field_name("value");
        let mut out = Vec::new();
        if let (Some(v), None) = (valor, n.child_by_field_name("type")) {
            if (patron.kind(), v.kind()) == ("tuple_pattern", "tuple_expression") {
                let valores = nombrados(v);
                for (i, p) in con_lugar(patron) {
                    let v = i.and_then(|i| valores.get(i));
                    let cadena_v = v.and_then(|v| self.expresion(*v, HONDO));
                    self.patron(p, cadena_v, &mut out);
                }
                return self.ligar_todas(out);
            }
        }
        let cadena = match n.child_by_field_name("type") {
            Some(t) => self.tipo(t).map(|t| receptor::raiz(&t)),
            None => valor.and_then(|v| self.expresion(v, HONDO)),
        };
        self.patron(patron, cadena, &mut out);
        self.ligar_todas(out);
    }

    fn preparar_for(&mut self, n: Node<'a>) {
        let (Some(patron), Some(valor), Some(cuerpo)) = (
            n.child_by_field_name("pattern"),
            n.child_by_field_name("value"),
            n.child_by_field_name("body"),
        ) else {
            return;
        };
        let mut out = Vec::new();
        let uno = self.expresion(valor, HONDO).and_then(receptor::elemento);
        self.patron_de_par(patron, uno, &mut out);
        self.al_entrar.insert(cuerpo.id(), out);
    }

    fn preparar_match(&mut self, n: Node<'a>) {
        let valor = n.child_by_field_name("value").and_then(|v| self.expresion(v, HONDO));
        for rama in n.child_by_field_name("body").map(nombrados).unwrap_or_default() {
            let mut out = Vec::new();
            if let Some(p) = rama.child_by_field_name("pattern").and_then(|p| p.named_child(0)) {
                self.patron(p, valor.clone(), &mut out);
            }
            self.al_entrar.insert(rama.id(), out);
        }
    }

    fn entrar_llamada(&mut self, n: Node<'a>) {
        let Some(mut funcion) = n.child_by_field_name("function") else {
            return;
        };
        if funcion.kind() == "generic_function" {
            funcion = funcion.child_by_field_name("function").unwrap_or(funcion);
        }
        if funcion.kind() != "field_expression" {
            let segs = self.segmentos(funcion).unwrap_or_default();
            let dueno = match segs.as_slice() {
                [antes @ .., tipo, metodo] if es_tipo(tipo) => self
                    .tipo_escrito(&segs[..antes.len() + 1])
                    .map(|t| (receptor::raiz(&t), metodo.as_str())),
                [nombre] if !matches!(self.ambitos.de(nombre), Ligadura::Libre) => None,
                _ => self.ruta(&segs).map(|f| (receptor::raiz(&f), "")),
            };
            if let Some((dueno, metodo)) = dueno {
                self.preparar_clausuras(n, &dueno, metodo);
            }
            return;
        }
        let (Some(valor), Some(metodo)) =
            (funcion.child_by_field_name("value"), funcion.child_by_field_name("field"))
        else {
            return;
        };
        let cadena = self.expresion(valor, HONDO);
        let nombre = self.texto(metodo);
        let dos = CON_DOS.contains(&nombre);
        if let Some(c) = cadena.clone().filter(|_| dos || CON_ELEMENTO.contains(&nombre)) {
            let args = n.child_by_field_name("arguments").map(nombrados).unwrap_or_default();
            for f in args.into_iter().filter(|a| a.kind() == "closure_expression") {
                let params = f.child_by_field_name("parameters").map(nombrados).unwrap_or_default();
                let mut out = Vec::new();
                for p in params.into_iter().take(1 + usize::from(dos)) {
                    self.patron_de_par(p, receptor::elemento(c.clone()), &mut out);
                }
                self.al_entrar.insert(f.id(), out);
            }
        } else if let Some(c) = &cadena {
            self.preparar_clausuras(n, c, nombre);
        }
        self.anotar_receptor(linea(n), nombre, self.texto(valor), cadena);
    }

    /// `f(|x| …)`: `x` es del tipo que `f` escribió para ese argumento.
    fn preparar_clausuras(&mut self, llamada: Node<'a>, dueno: &Cadena, metodo: &str) {
        let args = llamada.child_by_field_name("arguments").map(nombrados).unwrap_or_default();
        for (i, f) in args.into_iter().enumerate().filter(|(_, a)| a.kind() == "closure_expression") {
            let params = f.child_by_field_name("parameters").map(nombrados).unwrap_or_default();
            let mut out = Vec::new();
            for (j, p) in params.into_iter().enumerate() {
                self.patron(p, receptor::entregado(dueno, metodo, i, j), &mut out);
            }
            self.al_entrar.insert(f.id(), out);
        }
    }

    /// Los tipos que `n` entrega a la función que recibe en cada parámetro.
    fn anotar_entregados(&mut self, n: Node<'a>, dueno: &str, metodo: &str) {
        let params = n.child_by_field_name("parameters").map(nombrados).unwrap_or_default();
        let params = params.into_iter().filter(|p| p.kind() == "parameter");
        for (i, p) in params.enumerate() {
            let firma = p.child_by_field_name("type").and_then(|t| self.firma(t, n, HONDO));
            for (j, t) in firma.map(nombrados).unwrap_or_default().into_iter().enumerate() {
                if let Some(t) = self.tipo(t) {
                    self.out.campo(dueno, "", &receptor::clave_entregado(metodo, i, j), t);
                }
            }
        }
    }

    /// Los parámetros de `Fn(A, B)`, escrito en el sitio o como cota de `F`.
    fn firma(&self, t: Node<'a>, funcion: Node<'a>, hondo: u8) -> Option<Node<'a>> {
        let hondo = hondo.checked_sub(1)?;
        match t.kind() {
            "function_type" => t.child_by_field_name("parameters"),
            "abstract_type" | "dynamic_type" => {
                self.firma(t.child_by_field_name("trait")?, funcion, hondo)
            }
            "type_identifier" => {
                let nombre = self.texto(t);
                cotas_de(funcion)
                    .into_iter()
                    .filter(|(g, _)| self.texto(*g) == nombre)
                    .find_map(|(_, cotas)| self.firma(cotas, funcion, hondo))
            }
            "generic_type" => self
                .argumentos(t)
                .into_iter()
                .find_map(|a| self.firma(a, funcion, hondo)),
            "reference_type" | "parenthesized_type" | "bounded_type" | "trait_bounds"
            | "higher_ranked_trait_bound" => {
                nombrados(t).into_iter().find_map(|c| self.firma(c, funcion, hondo))
            }
            _ => None,
        }
    }

    fn anotar_receptor(&mut self, line: u32, metodo: &str, texto: &str, cadena: Option<Cadena>) {
        let Some(steps) = cadena else { return };
        self.out.deferred_receivers.push(DeferredReceiver {
            line,
            method: metodo.to_owned(),
            receiver: if texto.len() <= TEXTO_CORTO { texto.to_owned() } else { String::new() },
            steps,
            exact_construction: false,
        });
    }

    /// `Tipo::metodo`: el receptor es el tipo escrito.
    fn anotar_asociada(&mut self, line: u32, segs: &[String]) {
        let [antes @ .., metodo] = segs else { return };
        if es_tipo(metodo) || !antes.last().is_some_and(|t| es_tipo(t)) {
            return;
        }
        let tipo = self.tipo_escrito(antes).map(|t| receptor::raiz(&t));
        self.anotar_receptor(line, metodo, &antes.join("::"), tipo);
    }

    fn ligar_clausura(&mut self, n: Node<'a>) {
        let mut out = Vec::new();
        for p in n.child_by_field_name("parameters").map(nombrados).unwrap_or_default() {
            if p.kind() == "parameter" {
                self.parametro(p, &mut out);
            } else {
                self.patron(p, None, &mut out);
            }
        }
        self.ligar_todas(out);
    }

    fn parametro(&mut self, p: Node<'a>, out: &mut Ligaduras<'a>) {
        let tipo = p.child_by_field_name("type").and_then(|t| self.tipo(t));
        if let Some(patron) = p.child_by_field_name("pattern") {
            self.patron(patron, tipo.map(|t| receptor::raiz(&t)), out);
        }
    }

    fn entrar_impl(&mut self, n: Node<'a>) {
        let propio = n.child_by_field_name("type").and_then(|t| {
            // T-RUST-19FZ devolución 2: el dueño es el nombre escrito,
            // pelado. Llevar los argumentos que `tipo` ahora adjunta
            // (`Coleccion<Marca>`, `Caja<*::N>`) rompía la búsqueda del
            // dueño en el grafo, y seguir un alias de este archivo
            // (`impl X for Fila`) le cambiaba el dueño: el alias también
            // es dueño de lo que se implementa sobre él. Como en main:
            // la ruta escrita de la cabeza, sin `<…>`. El `impl` de un
            // contenedor o mapa escrito (`impl X for Vec<T>`) no es de
            // `T`, salvo un tipo homónimo propio de este archivo.
            let mut cabeza = t;
            loop {
                match cabeza.kind() {
                    "reference_type" | "pointer_type" => {
                        cabeza = cabeza.child_by_field_name("type")?;
                    }
                    "parenthesized_type" => {
                        cabeza = cabeza.named_child(0)?;
                    }
                    "generic_type" | "generic_type_with_turbofish" => {
                        cabeza = cabeza.child_by_field_name("type")?;
                        break;
                    }
                    _ => break,
                }
            }
            if !matches!(
                cabeza.kind(),
                "type_identifier" | "scoped_type_identifier" | "identifier" | "scoped_identifier"
            ) {
                return None;
            }
            let segs = self.segmentos(cabeza)?;
            let nombre = segs.last()?;
            if (CONTENEDORES.contains(&nombre.as_str()) || MAPAS.contains(&nombre.as_str()))
                && !self.v.same_file.contains(nombre.as_str())
            {
                return None;
            }
            self.ruta(&segs).filter(|_| self.es_su_nombre(t))
        });
        self.propios.push(propio.clone());
        let (Some(owner), Some(rasgo)) = (propio, n.child_by_field_name("trait")) else {
            return;
        };
        let nombre = self.texto(rasgo);
        if nombre == "Deref" || nombre.ends_with("::Deref") {
            let items = n.child_by_field_name("body").map(nombrados).unwrap_or_default();
            let destino = items
                .into_iter()
                .find(|c| c.kind() == "type_item")
                .and_then(|c| self.tipo(c.child_by_field_name("type")?));
            if let Some(t) = destino {
                self.out.campo(&owner, BASE, "", t);
            }
        } else if let Some(t) = self.tipo(rasgo) {
            self.out.campo(&owner, BASE, "", t);
        }
    }

    /// `false` si `t` es un parámetro (`impl<T: A> B for T`) o un envoltorio.
    fn es_su_nombre(&self, t: Node<'a>) -> bool {
        let cabeza = t.child_by_field_name("type").filter(|_| t.kind() == "generic_type").unwrap_or(t);
        let texto = self.texto(cabeza);
        let ultimo = texto.rsplit("::").next().unwrap_or(texto);
        matches!(cabeza.kind(), "type_identifier" | "scoped_type_identifier")
            && !self.genericos.iter().flatten().any(|(g, _)| *g == texto)
            && (self.v.same_file.contains(ultimo) || !TRANSPARENTES.contains(&ultimo))
    }

    fn anotar_funcion(&mut self, n: Node<'a>) {
        let Some(nombre) = n.child_by_field_name("name").map(|x| self.texto(x)) else {
            return;
        };
        let propio = self.propio().filter(|_| self.ambitos_de_funcion() <= 1).unwrap_or_default();
        if !propio.is_empty() {
            self.metodos.push(MethodOwner {
                line: linea(n),
                name: nombre.to_owned(),
                owner: propio.clone(),
            });
        }
        let escrito = n.child_by_field_name("return_type");
        if let Some(t) = escrito.and_then(|t| self.tipo(t)) {
            let mismo = escrito.is_some_and(|t| receptor::nombra(self.texto(t), "Self"));
            let t = receptor::de_si_mismo(t, &propio, mismo);
            self.out.retorno(linea(n), nombre, &propio, t);
        }
        if propio.is_empty() {
            let ruta = self.en_modulo(nombre);
            self.anotar_entregados(n, &ruta, "");
        } else {
            self.anotar_entregados(n, &propio, nombre);
        }
        if n.kind() == "function_item" {
            let mut out = Vec::new();
            for p in n.child_by_field_name("parameters").map(nombrados).unwrap_or_default() {
                if p.kind() == "parameter" {
                    self.parametro(p, &mut out);
                }
            }
            self.ligar_todas(out);
        }
    }

    /// Cuántos ámbitos hay: en una función de un `impl`, solo el suyo.
    fn ambitos_de_funcion(&self) -> usize {
        self.ambitos.hondura()
    }

    fn anotar_tipo(&mut self, n: Node<'a>) {
        let (Some(owner), Some(cuerpo)) = (self.declarado(n), n.child_by_field_name("body")) else {
            return;
        };
        if n.kind() != "enum_item" {
            return self.anotar_campos(&owner, "", cuerpo);
        }
        for v in nombrados(cuerpo).into_iter().filter(|c| c.kind() == "enum_variant") {
            if let (Some(nombre), Some(c)) =
                (v.child_by_field_name("name"), v.child_by_field_name("body"))
            {
                self.anotar_campos(&owner, &format!("{}.", self.texto(nombre)), c);
            }
        }
    }

    fn anotar_campos(&mut self, owner: &str, variante: &str, lista: Node<'a>) {
        if lista.kind() == "ordered_field_declaration_list" {
            let mut cursor = lista.walk();
            let tipos: Vec<Node> = lista.children_by_field_name("type", &mut cursor).collect();
            for (i, t) in tipos.into_iter().enumerate() {
                if let Some(t) = self.tipo(t) {
                    self.out.campo(owner, "", &format!("{variante}{i}"), t);
                }
            }
            return;
        }
        for c in nombrados(lista).into_iter().filter(|c| c.kind() == "field_declaration") {
            let tipo = c.child_by_field_name("type").and_then(|t| self.tipo(t));
            if let (Some(nombre), Some(t)) = (c.child_by_field_name("name"), tipo) {
                self.out.campo(owner, "", &format!("{variante}{}", self.texto(nombre)), t);
            }
        }
    }

    /// Dentro de una macro no hay expresiones, solo piezas: `assert!(x.m())`
    /// es `x`, `.`, `m`, `(…)`.
    fn leer_tokens(&mut self, n: Node<'a>) {
        let piezas = children_of(n);
        let kind = |i: usize| piezas.get(i).map(|p| p.kind()).unwrap_or("");
        let llama = |i: usize| {
            kind(i) == "token_tree" && self.src.as_bytes()[piezas[i].start_byte()] == b'('
        };
        let mut filas: Vec<(u32, &'a str, &'a str, Cadena)> = Vec::new();
        let mut i = 0;
        while i < piezas.len() {
            let inicio = i;
            let suelto = inicio == 0 || !matches!(kind(inicio - 1), "." | "::");
            if !suelto || !matches!(kind(i), "identifier" | "self") {
                i += 1;
                continue;
            }
            let mut segs = vec![self.texto(piezas[i]).to_owned()];
            i += 1;
            while kind(i) == "::" && kind(i + 1) == "identifier" {
                segs.push(self.texto(piezas[i + 1]).to_owned());
                i += 2;
            }
            let mut cadena = if llama(i) {
                self.anotar_asociada(linea(piezas[i - 1]), &segs);
                i += 1;
                self.funcion(&segs)
            } else if segs.len() == 1 {
                self.expresion(piezas[inicio], HONDO)
            } else {
                self.nombre_suelto(&segs)
            };
            while kind(i) == "." && matches!(kind(i + 1), "identifier" | "integer_literal") {
                let nombre = self.texto(piezas[i + 1]);
                if llama(i + 2) {
                    if let Some(c) = &cadena {
                        let texto = &self.src[piezas[inicio].start_byte()..piezas[i].start_byte()];
                        filas.push((linea(piezas[i + 1]), nombre, texto, c.clone()));
                    }
                    cadena = cadena.and_then(|c| receptor::retorno(c, nombre));
                    i += 3;
                } else {
                    cadena = cadena.and_then(|c| receptor::campo(c, nombre));
                    i += 2;
                }
            }
        }
        for (line, metodo, texto, cadena) in filas {
            self.anotar_receptor(line, metodo, texto, Some(cadena));
        }
    }
}

fn libre(ruta: &str) -> Cadena {
    let (modulo, nombre) = ruta.rsplit_once("::").unwrap_or(("", ruta));
    receptor::libre(nombre, modulo)
}
