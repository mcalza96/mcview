//! `x.m()`: de qué tipo es `x` y qué método es ese `m`, en un solo lugar.
//!
//! Los extractores escriben la misma cadena de pasos en todos los lenguajes
//! (`DeferredReceiver`). Aquí se recorre una vez, con todos los archivos a la
//! vista. Un lenguaje aporta solo [`Nombres`]: a qué símbolo lleva un nombre
//! escrito en un archivo. Un paso sin respuesta única deja el sitio como
//! estaba: no se afirma por el nombre solo.

use crate::{Graph, TsCtx};
use mcview_facts::{FileFacts, ReceiverStep as Paso};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Contenedor en un tipo escrito; ver `mcview-extract::receptor`.
const ELEMENTO: &str = "[]";
const BASE: &str = "<base>";
const ABIERTO: &str = "<abierto>";
const LLAMADA: &str = "()";
const TOPE_PASOS: usize = 8;
const TOPE_BASES: u8 = 6;

/// Lo único propio de cada lenguaje.
pub(crate) trait Nombres {
    /// El símbolo de nivel de módulo que `nombre` nombra visto desde `rel`;
    /// `modulo` es la ruta escrita, o `""`. `None` si no hay uno solo. Una
    /// variable de módulo que no es símbolo tiene un id propio, que solo
    /// sirve de clave.
    fn buscar(&self, g: &Graph, rel: &str, modulo: &str, nombre: &str) -> Option<String>;

    /// `true` si `modulo::nombre` es con certeza de fuera del proyecto.
    fn es_externo(&self, g: &Graph, rel: &str, modulo: &str, nombre: &str) -> bool;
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
                .then_some(Tipo { id: None, marcas: 0 });
        };
        match self.valores.get(&id) {
            Some(escrito) => self.encontrar_hasta(g, nombres, escrito, tope),
            // `Caja(…)` construye, `Caja.guardar` nombra el tipo.
            None => (g.symbols.get(&id)?.kind != "function")
                .then_some(Tipo { id: Some(id), marcas: 0 }),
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
        let ruta = t.ruta.trim_start_matches(ELEMENTO);
        let marcas = (t.ruta.len() - ruta.len()) / ELEMENTO.len();
        let (modulo, nombre) = ruta.rsplit_once("::").unwrap_or(("", ruta));
        if let Some(nombre) = nombre.strip_suffix(LLAMADA) {
            // Lo que vale o devuelve otro nombre.
            let mut tipo = self.valor(g, nombres, &t.rel, modulo, nombre, tope.checked_sub(1)?)?;
            tipo.marcas += marcas;
            return Some(tipo);
        }
        let id = nombres.buscar(g, &t.rel, modulo, nombre);
        if id.as_ref().is_some_and(|id| !g.symbols.contains_key(id)) {
            return None;
        }
        (id.is_some() || nombres.es_externo(g, &t.rel, modulo, nombre)).then_some(Tipo { id, marcas })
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
                let id = t.propio()?;
                if let Some(sid) = self.metodo(g, nombres, id, method) {
                    return self.encontrar(g, nombres, self.valores.get(sid.first()?)?);
                }
                // El método de una interfaz: su firma dice qué devuelve.
                let clave = format!("{method}{LLAMADA}");
                let ver = |id: &str| self.campos.get(id)?.get(&clave).cloned();
                let escrito = self.subiendo(g, nombres, id, &ver, TOPE_BASES)?;
                self.encontrar(g, nombres, &escrito)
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
                self.valor(g, nombres, rel, module, name, TOPE_BASES)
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
        // Sin el texto del receptor no se distinguen dos sitios de la misma
        // línea: si uno queda sin respuesta, no se afirma que el nombre sea
        // ajeno. Un método encontrado sí vale: esa línea lo usa.
        let mut mudos: Vec<(i64, String)> = Vec::new();
        for d in &hechos.deferred_receivers {
            if d.receiver.is_empty() {
                mudos.push((d.line as i64, d.method.clone()));
            }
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
            if d.receiver.is_empty() {
                mudos.pop();
            }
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
        for clave in mudos {
            if out.get(&clave).is_some_and(|ds| ds.iter().all(|d| d.metodos.is_empty())) {
                out.remove(&clave);
            }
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
