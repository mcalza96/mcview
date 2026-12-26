//! `x.m()`: de qué tipo es `x` y qué método es ese `m`, en un solo lugar.
//!
//! Los extractores escriben la misma cadena de pasos en todos los lenguajes
//! (`DeferredReceiver`). Aquí se recorre una vez, con todos los archivos a la
//! vista. Un lenguaje aporta solo [`Nombres`]: a qué símbolo lleva un nombre
//! escrito en un archivo. Un paso sin respuesta única deja el sitio como
//! estaba: no se afirma por el nombre solo.

use crate::Graph;
use mcview_facts::{FileFacts, ReceiverStep as Paso};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Contenedor en un tipo escrito; ver `mcview-extract::receptor`.
const ELEMENTO: &str = "[]";
const BASE: &str = "<base>";
const ABIERTO: &str = "<abierto>";
const TOPE_PASOS: usize = 8;
const TOPE_BASES: u8 = 6;

/// Lo único propio de cada lenguaje.
pub(crate) trait Nombres {
    /// El símbolo de nivel de módulo que `nombre` nombra visto desde `rel`;
    /// `modulo` es la ruta escrita, o `""`. `None` si no hay uno solo.
    fn buscar(&self, g: &Graph, rel: &str, modulo: &str, nombre: &str) -> Option<String>;

    /// `true` si `modulo::nombre` es con certeza de fuera del proyecto.
    fn es_externo(&self, rel: &str, modulo: &str, nombre: &str) -> bool;
}

/// Un tipo tal como se escribió, y dónde.
#[derive(Clone)]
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
}

impl Tipo {
    /// El símbolo, si es un tipo propio fuera de todo contenedor.
    fn propio(&self) -> Option<&str> {
        self.id.as_deref().filter(|_| self.marcas == 0)
    }
}

/// Lo que declara el proyecto, por símbolo.
#[derive(Default)]
pub(crate) struct Declarado {
    campos: HashMap<String, HashMap<String, Escrito>>,
    bases: HashMap<String, Vec<Escrito>>,
    metodos: HashMap<String, HashMap<String, Vec<String>>>,
    /// Tipos cuyos métodos pone otro (una interfaz): que no tengan uno no
    /// dice nada.
    abiertos: BTreeSet<String>,
    /// Lo que devuelve una función o el tipo de una variable de módulo.
    valores: HashMap<String, Escrito>,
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
}

/// Destinos de un archivo por `(línea, método)`.
pub(crate) type Destinos = HashMap<(i64, String), Vec<Destino>>;

impl Declarado {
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
            let de = |dueno: &str| nombres.buscar(g, rel, "", dueno);
            let mut dueno_de = |dueno| memo.entry(dueno).or_insert_with(|| de(dueno)).clone();
            for d in &f.decl_fields {
                let Some(id) = dueno_de(d.owner.as_str()) else { continue };
                let tipo = Escrito { rel: rel.clone(), ruta: d.type_path.clone() };
                if d.variant == ABIERTO {
                    out.abiertos.insert(id);
                } else if d.variant == BASE {
                    out.bases.entry(id).or_default().push(tipo);
                } else {
                    out.campos.entry(id).or_default().insert(d.field.clone(), tipo);
                }
            }
            for m in &f.method_owners {
                let Some(id) = dueno_de(m.owner.as_str()) else { continue };
                let sid = format!("{rel}:{}:{}", m.line, m.name);
                if g.symbols.contains_key(&sid) {
                    out.metodos
                        .entry(id)
                        .or_default()
                        .entry(m.name.clone())
                        .or_default()
                        .push(sid);
                }
            }
            for r in &f.fn_returns {
                let id = if r.owner.is_empty() {
                    dueno_de(r.name.as_str())
                } else {
                    Some(format!("{rel}:{}:{}", r.line, r.name))
                };
                if let Some(id) = id {
                    out.valores.insert(
                        id,
                        Escrito { rel: rel.clone(), ruta: r.type_path.clone() },
                    );
                }
            }
        }
        out
    }

    fn encontrar(&self, g: &Graph, nombres: &dyn Nombres, t: &Escrito) -> Option<Tipo> {
        let ruta = t.ruta.trim_start_matches(ELEMENTO);
        let marcas = (t.ruta.len() - ruta.len()) / ELEMENTO.len();
        let (modulo, nombre) = ruta.rsplit_once("::").unwrap_or(("", ruta));
        let id = nombres.buscar(g, &t.rel, modulo, nombre);
        (id.is_some() || nombres.es_externo(&t.rel, modulo, nombre)).then_some(Tipo { id, marcas })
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
        self.bases.get(id)?.iter().find_map(|b| {
            let base = self.encontrar(g, nombres, b)?;
            self.subiendo(g, nombres, base.id.as_deref()?, ver, tope - 1)
        })
    }

    fn metodo(&self, g: &Graph, nombres: &dyn Nombres, id: &str, m: &str) -> Option<Vec<String>> {
        let ver = |id: &str| self.metodos.get(id)?.get(m).cloned();
        self.subiendo(g, nombres, id, &ver, TOPE_BASES)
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
            Paso::Field { field, .. } if field == ELEMENTO => {
                let mut t = actual?;
                t.marcas = t.marcas.checked_sub(1)?;
                Some(t)
            }
            Paso::Field { field, .. } => {
                let t = actual?;
                let ver = |id: &str| self.campos.get(id)?.get(field).cloned();
                let escrito = self.subiendo(g, nombres, t.propio()?, &ver, TOPE_BASES)?;
                self.encontrar(g, nombres, &escrito)
            }
            Paso::MethodReturn { method, .. } => {
                let t = actual?;
                let sid = self.metodo(g, nombres, t.propio()?, method)?.into_iter().next()?;
                self.encontrar(g, nombres, self.valores.get(&sid)?)
            }
            Paso::AssocReturn { owner, owner_path, method, .. } => {
                let ruta = if owner_path.is_empty() { owner } else { owner_path };
                let t = self.encontrar(
                    g,
                    nombres,
                    &Escrito { rel: rel.to_owned(), ruta: ruta.clone() },
                )?;
                let sid = self.metodo(g, nombres, t.propio()?, method)?.into_iter().next()?;
                self.encontrar(g, nombres, self.valores.get(&sid)?)
            }
            Paso::FreeReturn { name, module, .. } => {
                let id = nombres.buscar(g, rel, module, name)?;
                match self.valores.get(&id) {
                    Some(escrito) => self.encontrar(g, nombres, escrito),
                    // `Caja(…)` construye, `Caja.guardar` nombra el tipo.
                    None => (g.symbols.get(&id)?.kind != "function")
                        .then_some(Tipo { id: Some(id), marcas: 0 }),
                }
            }
        }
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
        for d in &hechos.deferred_receivers {
            if d.steps.is_empty() || d.steps.len() > TOPE_PASOS {
                continue;
            }
            let tipo = d
                .steps
                .iter()
                .try_fold(None, |t, p| self.paso(g, nombres, rel, t, p).map(Some))
                .flatten()
                .filter(|t| t.marcas == 0);
            let Some(tipo) = tipo else { continue };
            let metodos = match tipo.id.as_deref() {
                None => Vec::new(),
                Some(id) => match self.metodo(g, nombres, id, &d.method) {
                    Some(metodos) => metodos,
                    None if self.cerrado(g, nombres, id, TOPE_BASES) => Vec::new(),
                    None => continue,
                },
            };
            let unicos: BTreeSet<String> = metodos.into_iter().collect();
            out.entry((d.line as i64, d.method.clone()))
                .or_default()
                .push(Destino {
                    receptor: d.receiver.clone(),
                    metodos: unicos.into_iter().collect(),
                    tipo: tipo.id.map(|id| g.symbols[&id].name.clone()).unwrap_or_default(),
                    origen: origen(&d.steps),
                });
        }
        out
    }
}

fn origen(pasos: &[Paso]) -> &'static str {
    match pasos {
        [Paso::Root { .. }] => "annotation",
        [Paso::FreeReturn { .. }] | [.., Paso::MethodReturn { .. } | Paso::AssocReturn { .. }] => {
            "return"
        }
        [.., Paso::Field { .. }] => "field",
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
        .filter(|d| d.receptor.is_empty() || receptor.is_empty() || d.receptor == receptor);
    let primero = iguales.next()?;
    iguales.all(|d| d.metodos == primero.metodos).then_some(primero)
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

    fn es_externo(&self, _rel: &str, modulo: &str, _nombre: &str) -> bool {
        !modulo.is_empty() && self.modulo.is_some() && self.dir_de(modulo).is_none()
    }
}
