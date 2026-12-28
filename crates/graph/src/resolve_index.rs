//! Vistas internadas para resolución (T-RUST-19BW retorno): `by_file`, `by_name` y
//! `owner` sobre `SymId` sin clonar ids en el bucle caliente.
//!
//! T-OPT-03: las propiedades que el filtro TypeScript consulta (ambiental, en
//! módulo ES, exportado, de nivel superior) se calculan una vez por símbolo y
//! los candidatos externos se memoizan por (nombre, banderas); el filtro deja
//! de clonar `(archivo, nombre)` y de buscar cadenas por cada referencia.

use crate::intern::{InternTable, SymId};
use crate::Graph;
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// Banderas del filtro TS (T-OPT-03) que cambian el predicado sobre un
/// candidato externo: nombre de una letra, llamante módulo ES y lectura
/// léxica simple. `importado` no llega aquí: corta antes del filtro.
const UNA_LETRA: u8 = 1;
const ES_MODULO: u8 = 2;
const LEXICO: u8 = 4;

/// Propiedades de un símbolo que el filtro TS consulta (T-OPT-03), resueltas
/// una vez contra los conjuntos del `Graph`.
#[derive(Debug, Clone, Copy, Default)]
struct Props {
    ambient: bool,
    es_module: bool,
    exportado: bool,
    top_level: bool,
    /// T-RUST-19EC: símbolo definido por `macro_rules!` según su línea de
    /// declaración en la fuente (`Graph::macros`); el kind público sigue
    /// siendo `function`.
    es_macro: bool,
    /// T-RUST-19EC retorno: el estado macro se conoce (fuente legible al
    /// construir); sin esto «no macro» no recorta (fail-open).
    macro_conocido: bool,
    /// T-RUST-19EC: símbolo que en su fuente no lleva `pub` (solo cuando
    /// la fuente era legible al construir el grafo; ver `Graph::privados`).
    privado: bool,
    /// T-RUST-19BE rework: el símbolo es un tipo (`kind == "type"`); un
    /// constructor de tupla `Tipo(x)` no es una llamada en Rust.
    es_tipo: bool,
    /// T-RUST-19FG: el símbolo es una función (`kind == "function"`).
    es_funcion: bool,
    /// T-RUST-19FK: el símbolo es una clase (`kind == "class"`).
    es_clase: bool,
}

#[derive(Debug)]
pub(crate) struct ResolveIndex {
    pub intern: InternTable,
    // Solo se consultan por clave (nunca se iteran): el hash no cambia
    // ninguna salida y saca la comparación de Strings del bucle caliente.
    by_file: HashMap<String, Vec<SymId>>,
    /// nombre → (ordinal estable del nombre, ids). El ordinal identifica el
    /// nombre en la memo del filtro sin volver a hashear la cadena.
    by_name: HashMap<String, (u32, Vec<SymId>)>,
    /// T-RUST-19FR: por familia de lenguaje → nombre → candidatos de esa
    /// familia más los de familia desconocida (fail-open), en el orden del
    /// pase global. El pase por nombre ofrece solo estos al sitio de una
    /// familia conocida: un homónimo de otro lenguaje nunca es destino.
    by_name_fam: HashMap<&'static str, HashMap<String, (u32, Vec<SymId>)>>,
    sym_line: Vec<i64>,
    sym_end: Vec<i64>,
    sym_file: Vec<String>,
    /// Archivo de cada símbolo como id internado (T-OPT-03): compararlo con
    /// el del llamante es comparar enteros.
    sym_file_id: Vec<SymId>,
    sym_name: Vec<String>,
    symmod: Vec<Option<String>>,
    /// T-RUST-19EC retorno: rutas `$crate::…` del cuerpo de cada macro
    /// (vacío fuera de macros), ya arraigadas en el crate definidor.
    macro_calls: Vec<Vec<String>>,
    /// T-RUST-19EG: llamadas peladas del cuerpo de cada macro (vacío
    /// fuera de macros), resueltas en el sitio de invocación.
    macro_bare: Vec<Vec<String>>,
    // `contains` sobre el nombre ligado en cada sitio: hash O(1) en vez de
    // comparar Strings en un árbol.
    locales: HashMap<SymId, HashSet<String>>,
    /// Propiedades por símbolo (T-OPT-03) indexadas por `SymId`, incluido
    /// `top_level` (antes un conjunto consultado por id).
    props: Vec<Props>,
    file_id: HashMap<String, SymId>,
    // Dueño y traits por símbolo con nombres internados (T-RUST-19BW): el
    // despacho calificado los consulta por target y comparaba Strings.
    dueno: HashMap<SymId, SymId>,
    /// Python: innermost symbol whose body holds each nested symbol (the
    /// class of a method, the function of an inner function).
    dentro_de: HashMap<SymId, SymId>,
    impl_traits: HashMap<SymId, HashSet<SymId>>,
    /// Build conditions by symbol (`Graph::build_conds`).
    build_conds: HashMap<SymId, BTreeSet<String>>,
    /// archivo → nombres exportados (por nombre o default) como conjunto
    /// (T-OPT-03): `exportada` deja de recorrer listas.
    exportados: HashMap<String, HashSet<String>>,
    /// Candidatos externos ya filtrados por (ordinal del nombre, banderas)
    /// (T-OPT-03): el filtro por símbolo no depende del llamante, así que se
    /// calcula una vez y el archivo propio se separa después.
    filtrados: RefCell<HashMap<(u32, u8), Rc<[SymId]>>>,
}

impl ResolveIndex {
    pub(crate) fn build(g: &Graph) -> Self {
        let mut intern = InternTable::default();
        for id in g.symbols.keys() {
            intern.intern(id);
        }
        let mut file_id = HashMap::new();
        for rel in g.by_file.keys() {
            file_id.insert(rel.clone(), intern.intern(rel));
        }
        let n = intern.len();
        let mut sym_line = vec![0; n];
        let mut sym_end = vec![0; n];
        let mut sym_file = vec![String::new(); n];
        let mut sym_file_id = vec![0; n];
        let mut sym_name = vec![String::new(); n];
        let mut symmod = vec![None; n];
        let mut macro_calls: Vec<Vec<String>> = vec![Vec::new(); n];
        let mut macro_bare: Vec<Vec<String>> = vec![Vec::new(); n];
        // Conjuntos prestados del grafo: las propiedades por símbolo se
        // resuelven con hash y sin clonar las claves.
        let ambient: HashSet<(&str, &str)> = g
            .ambient
            .iter()
            .map(|(f, n)| (f.as_str(), n.as_str()))
            .collect();
        let es_modules: HashSet<&str> = g.es_modules.iter().map(|s| s.as_str()).collect();
        let mut exportados: HashMap<String, HashSet<String>> = HashMap::new();
        for (arch, nombres) in g.named_exports.iter().chain(g.default_exports.iter()) {
            exportados
                .entry(arch.clone())
                .or_default()
                .extend(nombres.iter().cloned());
        }
        let mut top = vec![false; n];
        for sid in &g.top_level {
            if let Some(id) = intern.try_get(sid) {
                top[id as usize] = true;
            }
        }
        let mut props = vec![Props::default(); n];
        for (sid, s) in &g.symbols {
            let i = intern.get(sid) as usize;
            sym_line[i] = s.line;
            sym_end[i] = s.end;
            sym_file[i] = s.file.clone();
            sym_file_id[i] = if let Some(&fid) = file_id.get(&s.file) {
                fid
            } else {
                let fid = intern.intern(&s.file);
                file_id.insert(s.file.clone(), fid);
                fid
            };
            sym_name[i] = s.name.clone();
            if let Some(m) = g.symmod.get(sid) {
                symmod[i] = Some(m.clone());
            }
            if let Some(calls) = g.macro_crate_paths.get(sid) {
                macro_calls[i] = calls.clone();
            }
            if let Some(calls) = g.macro_bare_calls.get(sid) {
                macro_bare[i] = calls.clone();
            }
            props[i] = Props {
                ambient: ambient.contains(&(s.file.as_str(), s.name.as_str())),
                es_module: es_modules.contains(s.file.as_str()),
                exportado: exportados
                    .get(&s.file)
                    .is_some_and(|set| set.contains(&s.name)),
                top_level: top[i],
                es_macro: s.kind == "macro" || g.macros.contains(sid),
                macro_conocido: s.kind == "macro" || g.fuente_legible.contains(sid),
                privado: g.privados.contains(sid),
                es_tipo: s.kind == "type",
                es_funcion: s.kind == "function",
                es_clase: s.kind == "class",
            };
        }
        let by_file: HashMap<String, Vec<SymId>> = g
            .by_file
            .iter()
            .map(|(rel, lst)| (rel.clone(), lst.iter().map(|s| intern.get(s)).collect()))
            .collect();
        let mut dentro_de = HashMap::new();
        for (rel, ids) in &by_file {
            if mcview_extract::language_family_for_path(rel) != Some("python") {
                continue;
            }
            let rango = |id: SymId| (sym_line[id as usize], sym_end[id as usize]);
            let mut orden = ids.clone();
            orden.sort_by_key(|&id| (rango(id).0, -rango(id).1));
            let mut abiertos: Vec<SymId> = Vec::new();
            for id in orden {
                while abiertos.last().is_some_and(|&a| rango(a).1 < rango(id).1) {
                    abiertos.pop();
                }
                if let Some(&fuera) = abiertos.last() {
                    dentro_de.insert(id, fuera);
                }
                abiertos.push(id);
            }
        }
        // T-RUST-19FR: la familia de cada símbolo sale del registro del
        // extractor por su archivo; sin familia registrada (`None`) el
        // candidato queda en todas las listas (fail-open histórico).
        let sym_fam: Vec<Option<&'static str>> = (0..n)
            .map(|i| mcview_extract::language_family_for_path(&sym_file[i]))
            .collect();
        let mut familias: Vec<&'static str> = Vec::new();
        for entry in mcview_extract::LANGUAGES {
            let fam = if entry.id == "astro" {
                "typescript"
            } else {
                entry.id
            };
            if !familias.contains(&fam) {
                familias.push(fam);
            }
        }
        let mut by_name = HashMap::new();
        let mut by_name_fam: HashMap<&'static str, HashMap<String, (u32, Vec<SymId>)>> =
            HashMap::new();
        let mut ordinal = 0u32;
        for (name, lst) in g.by_name.iter() {
            let ids: Vec<SymId> = lst.iter().map(|s| intern.get(s)).collect();
            by_name.insert(name.clone(), (ordinal, ids.clone()));
            ordinal += 1;
            for fam in &familias {
                let filtrados: Vec<SymId> = ids
                    .iter()
                    .copied()
                    .filter(|&id| match sym_fam[id as usize] {
                        None => true,
                        Some(f) => f == *fam,
                    })
                    .collect();
                if !filtrados.is_empty() {
                    by_name_fam
                        .entry(fam)
                        .or_default()
                        .insert(name.clone(), (ordinal, filtrados));
                    ordinal += 1;
                }
            }
        }
        let mut locales = HashMap::new();
        for (k, bound) in &g.locales {
            if let Some(id) = intern.try_get(k) {
                locales.insert(id, bound.iter().cloned().collect());
            }
        }
        // Nombres de dueño/trait: se internan después de fijar los ids de
        // símbolo (los de arriba ya no cambian) y se guardan como u32.
        let dueno: HashMap<SymId, SymId> = g
            .dueno
            .iter()
            .map(|(k, v)| (intern.get(k), intern.intern(v)))
            .collect();
        let impl_traits: HashMap<SymId, HashSet<SymId>> = g
            .impl_traits
            .iter()
            .map(|(k, ts)| (intern.get(k), ts.iter().map(|t| intern.intern(t)).collect()))
            .collect();
        let build_conds = g
            .build_conds
            .iter()
            .map(|(k, conds)| (intern.get(k), conds.clone()))
            .collect();
        Self {
            intern,
            by_file,
            by_name,
            by_name_fam,
            sym_line,
            sym_end,
            sym_file,
            sym_file_id,
            sym_name,
            symmod,
            macro_calls,
            macro_bare,
            locales,
            props,
            file_id,
            dueno,
            dentro_de,
            impl_traits,
            build_conds,
            exportados,
            filtrados: RefCell::new(HashMap::new()),
        }
    }

    /// Banderas del filtro TS para la memo de candidatos (T-OPT-03).
    pub(crate) fn banderas(una_letra: bool, es_modulo: bool, lexico: bool) -> u8 {
        (una_letra as u8) * UNA_LETRA | (es_modulo as u8) * ES_MODULO | (lexico as u8) * LEXICO
    }

    pub(crate) fn file_sym(&self, rel: &str) -> SymId {
        *self.file_id.get(rel).expect("archivo conocido en resolve")
    }

    /// Archivo del símbolo como id internado (T-OPT-03).
    pub(crate) fn file_of(&self, id: SymId) -> SymId {
        self.sym_file_id[id as usize]
    }

    pub(crate) fn owner(&self, rel: &str, line: i64) -> Option<SymId> {
        let lst = self.by_file.get(rel)?;
        for &id in lst {
            let i = id as usize;
            if self.sym_line[i] <= line && line <= self.sym_end[i] {
                return Some(id);
            }
        }
        None
    }

    /// De `candidatos`, la función interna que un nombre suelto alcanza en
    /// `line`: declarada en el cuerpo de una función que contiene al sitio;
    /// entre varias gana la del cuerpo más cercano.
    pub(crate) fn interna(&self, rel: &str, line: i64, candidatos: &[SymId]) -> Option<SymId> {
        let abarca = |f: SymId, l: i64| {
            let i = f as usize;
            self.sym_line[i] <= l && l <= self.sym_end[i]
        };
        let largo = |f: SymId| self.sym_end[f as usize] - self.sym_line[f as usize];
        let vecinos = self.by_file.get(rel)?;
        let contiene = |t: SymId| {
            let externas = vecinos.iter().copied().filter(|&f| {
                f != t && abarca(f, self.sym_line[t as usize]) && largo(f) >= largo(t)
            });
            // Lo declarado directamente en una clase es un miembro suyo.
            let f = externas.min_by_key(|&f| largo(f));
            f.filter(|&f| !self.props[f as usize].es_clase)
        };
        candidatos
            .iter()
            .copied()
            .filter(|&t| self.file(t) == rel && !self.top_level(t))
            .filter_map(|t| contiene(t).filter(|&f| abarca(f, line)).map(|f| (largo(f), t)))
            .min()
            .map(|(_, t)| t)
    }

    /// Candidatos del nombre `name` para un sitio de la familia `fam`
    /// (T-RUST-19FR): solo los de esa familia (más los de familia
    /// desconocida). `fam = None` es el pase global histórico, sin
    /// filtrar. Nombre que solo existe en otras familias ⇒ `None`.
    pub(crate) fn by_name_targets(
        &self,
        name: &str,
        fam: Option<&'static str>,
    ) -> Option<(u32, &[SymId])> {
        match fam {
            None => self.by_name.get(name).map(|(ord, v)| (*ord, v.as_slice())),
            Some(f) => self
                .by_name_fam
                .get(f)
                .and_then(|m| m.get(name))
                .map(|(ord, v)| (*ord, v.as_slice())),
        }
    }

    pub(crate) fn file(&self, id: SymId) -> &str {
        &self.sym_file[id as usize]
    }

    pub(crate) fn name(&self, id: SymId) -> &str {
        &self.sym_name[id as usize]
    }

    pub(crate) fn symmod(&self, id: SymId) -> Option<&str> {
        self.symmod[id as usize].as_deref()
    }

    /// Python: whether a bare name at `line` of `rel` can mean `id`. What is
    /// declared inside a class is only named there in the class body itself
    /// (`@value.setter`, `alias = method`); elsewhere it takes `x.`. An inner
    /// function is reached through [`Self::interna`].
    pub(crate) fn nombrable_suelto(&self, id: SymId, rel: &str, line: i64) -> bool {
        let Some(&fuera) = self.dentro_de.get(&id) else {
            return true;
        };
        self.props[fuera as usize].es_clase
            && self.file(id) == rel
            && self.owner(rel, line).is_some_and(|s| {
                s == fuera
                    || self.dentro_de.get(&s) == Some(&fuera) && self.sym_line[s as usize] >= line
            })
    }

    pub(crate) fn dueno(&self, id: SymId) -> Option<SymId> {
        self.dueno.get(&id).copied()
    }

    pub(crate) fn impl_traits(&self, id: SymId) -> Option<&HashSet<SymId>> {
        self.impl_traits.get(&id)
    }

    /// Whether `targets` is a single destination: one symbol, or the build
    /// variants of one function (`#[cfg(unix)] fn f` next to
    /// `#[cfg(windows)] fn f`). The language only accepts the same name twice
    /// in one module with one owner when the conditions exclude each other;
    /// equal conditions (two `//go:build ignore` scripts) are not variants,
    /// and neither are the methods of a trait impl.
    pub(crate) fn one_destination(&self, targets: &[SymId]) -> bool {
        let Some((&first, rest)) = targets.split_first() else {
            return false;
        };
        if rest.is_empty() {
            return true;
        }
        let place = |id: SymId| {
            let dir = self.file(id).rsplit_once('/').map_or("", |(d, _)| d);
            (self.symmod(id).unwrap_or(dir), self.dueno(id))
        };
        let mut seen: Vec<&BTreeSet<String>> = Vec::with_capacity(targets.len());
        targets.iter().all(|&id| {
            let Some(conds) = self.build_conds.get(&id) else {
                return false;
            };
            let distinct = !seen.contains(&conds);
            seen.push(conds);
            distinct && place(id) == place(first) && self.impl_traits(id).is_none()
        })
    }

    pub(crate) fn name_id(&self, s: &str) -> Option<SymId> {
        self.intern.try_get(s)
    }

    pub(crate) fn locales(&self, id: SymId) -> Option<&HashSet<String>> {
        self.locales.get(&id)
    }

    pub(crate) fn top_level(&self, id: SymId) -> bool {
        self.props[id as usize].top_level
    }

    /// T-RUST-19EC: el símbolo es una macro (`macro_rules!`).
    pub(crate) fn es_macro(&self, id: SymId) -> bool {
        self.props[id as usize].es_macro
    }

    /// T-RUST-19EC retorno: `true` si la fuente del símbolo era legible y
    /// por tanto «no es macro» es un dato firme.
    pub(crate) fn macro_conocido(&self, id: SymId) -> bool {
        self.props[id as usize].macro_conocido
    }

    /// T-RUST-19EC retorno: rutas `$crate::…` escritas en el cuerpo de la
    /// macro `id`, arraigadas en su crate definidor (vacío si no es macro
    /// o la fuente no era legible).
    pub(crate) fn macro_crate_paths(&self, id: SymId) -> &[String] {
        &self.macro_calls[id as usize]
    }

    /// T-RUST-19EG: llamadas peladas del cuerpo de la macro `id`
    /// (vacío si no es macro o la fuente no era legible).
    pub(crate) fn macro_bare_calls(&self, id: SymId) -> &[String] {
        &self.macro_bare[id as usize]
    }

    /// T-RUST-19EC: el símbolo consta privado en su fuente (sin `pub`).
    pub(crate) fn es_privado(&self, id: SymId) -> bool {
        self.props[id as usize].privado
    }

    /// T-RUST-19BE rework: el símbolo es un tipo (`kind == "type"`).
    pub(crate) fn es_tipo(&self, id: SymId) -> bool {
        self.props[id as usize].es_tipo
    }

    /// T-RUST-19FG: función libre de módulo — función de nivel superior
    /// sin dueño (no un método). Una función así no se alcanza por un
    /// valor cualquiera (`valor.nombre` con origen desconocido): ese
    /// acceso no es evidencia firme de ella.
    ///
    /// T-RUST-19FK: el mismo predicado cubre también una clase o un
    /// tipo de nivel superior (y con ellos una constante exportada,
    /// que viaja como función flecha): en TS y Python son las
    /// declaraciones de módulo que un acceso tras un punto solo
    /// alcanza si el receptor lleva a ellas. Un método o miembro
    /// (no de nivel superior) conserva su resolución de hoy.
    pub(crate) fn es_objetivo_tras_punto(&self, id: SymId) -> bool {
        let p = &self.props[id as usize];
        p.top_level
            && (p.es_funcion || p.es_tipo || p.es_clase)
            && !self.dueno.contains_key(&id)
    }

    /// Declaración suelta de un script (ni módulo ni ambiental): solo se
    /// nombra pelada o a través del objeto global.
    pub(crate) fn es_suelto_de_script(&self, id: SymId) -> bool {
        let p = &self.props[id as usize];
        !p.es_module && !p.ambient && self.es_objetivo_tras_punto(id)
    }

    /// `true` cuando `(arch, name)` es exportado del archivo, con el
    /// fail-open de la cadena de reexports: sin listas de export vale todo
    /// (T-OPT-03: conjunto en vez de recorrer la lista).
    pub(crate) fn es_exportado(&self, arch: &str, name: &str) -> bool {
        match self.exportados.get(arch) {
            None => true,
            Some(set) => set.contains(name),
        }
    }

    /// Candidatos externos del nombre `clave` que pasan el filtro TS con
    /// estas banderas, memoizados (T-OPT-03). El llamante descarta después
    /// los del archivo propio: esos siempre valen y se separan antes.
    pub(crate) fn candidatos_externos(
        &self,
        clave: u32,
        targets: &[SymId],
        banderas: u8,
    ) -> Rc<[SymId]> {
        let k = (clave, banderas);
        if let Some(hit) = self.filtrados.borrow().get(&k) {
            return hit.clone();
        }
        let out: Rc<[SymId]> = targets
            .iter()
            .copied()
            .filter(|&t| self.pasa_externo(t, banderas))
            .collect();
        self.filtrados.borrow_mut().insert(k, out.clone());
        out
    }

    /// Reglas 0 y 2 del filtro TS sobre un candidato externo (T-OPT-03):
    /// los ambientales resuelven por nombre aunque sean de una letra; una
    /// letra suelta no importada no; solo un tope puede ser destino
    /// cross-file; de un módulo ES, solo lo exportado; y la lectura simple
    /// desde un módulo no abraza topes de scripts (el acceso calificado ya
    /// viene acotado por el receptor).
    fn pasa_externo(&self, t: SymId, banderas: u8) -> bool {
        let p = self.props[t as usize];
        if p.ambient {
            return true;
        }
        if banderas & UNA_LETRA != 0 {
            return false;
        }
        if !p.top_level {
            return false;
        }
        if p.es_module {
            if (banderas & (ES_MODULO | LEXICO)) == (ES_MODULO | LEXICO) {
                return false;
            }
            return p.exportado;
        }
        true
    }

    /// ¿Puede ser lo que trae un import? Un módulo ES solo entrega lo que
    /// exporta; de un script o de lo ambiental no se sabe, y vale.
    pub(crate) fn importable(&self, t: SymId) -> bool {
        let p = self.props[t as usize];
        p.ambient || !p.es_module || !p.top_level || p.exportado
    }

    /// ¿El símbolo es un método de un tipo?
    pub(crate) fn es_metodo(&self, id: SymId) -> bool {
        self.dueno.contains_key(&id)
    }

    /// T-RUST-19GE (B1): función definida dentro de otra función (su
    /// contenedor inmediato en Python es una función, no una clase).
    /// Un nombre así nunca se alcanza con un punto (`x.m()`), aunque
    /// sea el único candidato: solo vale pelado desde su propio cuerpo.
    pub(crate) fn es_anidada_en_funcion(&self, id: SymId) -> bool {
        self.props[id as usize].es_funcion
            && self
                .dentro_de
                .get(&id)
                .is_some_and(|&p| self.props[p as usize].es_funcion)
    }

    /// T-RUST-19GE (B2): método de una clase Python (su contenedor
    /// inmediato es una clase). Los dueños de Python no llegan a
    /// `Graph::dueno`, así que el método se reconoce por contención.
    pub(crate) fn es_metodo_de_clase(&self, id: SymId) -> bool {
        self.props[id as usize].es_funcion
            && self
                .dentro_de
                .get(&id)
                .is_some_and(|&p| self.props[p as usize].es_clase)
    }

    pub(crate) fn sym_key(&self, id: SymId) -> &str {
        self.intern.resolve(id)
    }

    pub(crate) fn file_syms(&self, rel: &str) -> Option<&[SymId]> {
        self.by_file.get(rel).map(|v| v.as_slice())
    }

    /// La tabla de internado, sola: el resto de las vistas de resolución se
    /// libera antes de materializar las aristas al `Graph` público.
    pub(crate) fn into_intern(self) -> InternTable {
        self.intern
    }
}
