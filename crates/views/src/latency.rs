//! Latencia de navegación Next.js (T-RUST-19J, parte 3 de 3 de la vista
//! `--latency`): qué esperas bloquean una navegación y dónde.
//!
//! Entrada: la cadena que Next ejecuta en una navegación (proxy o
//! middleware, los `layout.tsx` de la raíz a la hoja y la `page.tsx` u
//! hoja `route.ts`), los hechos de esperas (T-RUST-19H), las costuras de
//! red declaradas en `[latency]` (T-RUST-19I) y el grafo resuelto. Desde
//! cada eslabón baja por aristas INEQUÍVOCAS (`strong_edges`) hasta las
//! costuras, con tope de profundidad.
//!
//! Tres secciones (el peso en el cliente es fase 2 y NO va):
//!
//! * (1) **esperas en serie**: pares de `await` consecutivos de un mismo
//!   cuerpo de una función que la cadena alcanza, donde el segundo no usa
//!   (ni directa ni transitivamente por awaits previos; lo indecidible no
//!   se lista) lo definido por el primero y ambos alcanzan alguna costura
//!   ⇒ candidatos a paralelizar, cada uno con el eslabón que lo trae
//!   (`desde`).
//! * (2) **costuras repetidas**: la misma costura (patrón + mismos
//!   argumentos literales si los hay) alcanzada más de una vez en la
//!   cadena.
//! * (3) **antes del primer límite**: esperas que alcanzan costuras y
//!   bloquean la navegación porque su segmento no tiene `loading.tsx` ni
//!   están dentro de un `<Suspense>`.
//!
//! Además lista aparte las **esperas de cliente** (módulos `"use client"`:
//! corren en el navegador tras pintar, no bloquean ni se cuentan en (2)
//! o (3).
//! Caveat (va en cada salida): estructura, no ejecución. No hay tiempos:
//! una costura es un patrón declarado en `[latency]` (glob con `*`), no
//! una llamada observada; una espera dentro de un `if` sale igual aunque
//! nunca corra; una costura construida dinámicamente no se ve.
//!
//! Determinismo: todo mapa que cruza a salidas es `BTreeMap`/`BTreeSet` o
//! vectores ordenados; dos corridas sobre los mismos hechos dan la misma
//! salida.

use crate::display::display;
use crate::graph::{Graph, SymbolIndex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Caveat estructural de la vista (en cada salida, texto y JSON).
pub const CAVEAT: &str = "Estructura, no ejecución: no hay tiempos. Una costura es un patrón \
declarado en `[latency]` (glob con `*`), no una llamada observada. Un `await` dentro de un \
`if` sale igual aunque nunca corra; una costura construida dinámicamente no se ve. Las \
aristas son INEQUÍVOCAS (`strong_edges`) hasta el tope de profundidad: lo ambiguo no baja.";

/// Una costura de red declarada en `[latency] sinks` (`patron`, `clase`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LatencySink {
    #[serde(default)]
    pub patron: String,
    #[serde(default)]
    pub clase: String,
}

/// Qué eslabón de la cadena aporta un archivo.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    Proxy,
    Middleware,
    #[default]
    Layout,
    Page,
    Route,
}

/// Un eslabón de la cadena de navegación (la construye el CLI desde el
/// sistema de archivos; aquí solo viaja).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChainLink {
    /// Ruta relativa al root (`app/portal/page.tsx`).
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub kind: LinkKind,
    /// Segmento de la ruta que aporta (`portal/planta/[id]`; `""` la raíz;
    /// `(proxy)`/`(middleware)` no son segmentos de ruta).
    #[serde(default)]
    pub segment: String,
    /// Si el directorio del eslabón trae `loading.tsx` (falso siempre en
    /// proxy/middleware: corren antes que los segmentos).
    #[serde(default)]
    pub has_loading: bool,
    /// Patrones del `matcher` del proxy/middleware (`None` cuando no se
    /// pudo decidir: se incluye con aviso).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<Vec<String>>,
    /// Aviso sobre el eslabón (`matcher` ilegible, proxy preferido, …).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nota: Option<String>,
}

impl ChainLink {
    pub fn kind_str(&self) -> &'static str {
        match self.kind {
            LinkKind::Proxy => "proxy",
            LinkKind::Middleware => "middleware",
            LinkKind::Layout => "layout",
            LinkKind::Page => "page",
            LinkKind::Route => "route",
        }
    }

    /// Constructor: el CLI arma los eslabones desde el sistema de archivos.
    pub fn with_kind(file: &str, kind: LinkKind, segment: &str, has_loading: bool) -> ChainLink {
        ChainLink {
            file: file.to_owned(),
            kind,
            segment: segment.to_owned(),
            has_loading,
            matcher: None,
            nota: None,
        }
    }
}

/// Un paso de `await` con su función (lo que el índice arma desde
/// `waits` de los hechos): la unidad que se iguala contra `[latency]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AwaitRef {
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub func: String,
    #[serde(default)]
    pub func_line: u32,
    #[serde(default)]
    pub line: u32,
    #[serde(default)]
    pub callee: String,
    #[serde(default)]
    pub defines: Vec<String>,
    #[serde(default)]
    pub uses: Vec<String>,
    #[serde(default)]
    pub literals: Vec<String>,
    #[serde(default)]
    pub parallel: Vec<String>,
}

impl AwaitRef {
    /// `"archivo:línea"` del paso.
    pub fn loc(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }
}

/// Una espera que alcanza una costura, con el eslabón que la trae.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SeamHit {
    #[serde(default)]
    pub loc: String,
    #[serde(default)]
    pub eslabon: String,
    #[serde(default)]
    pub segmento: String,
    #[serde(default)]
    pub patron: String,
    #[serde(default)]
    pub clase: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub literales: Vec<String>,
    #[serde(default)]
    pub func: String,
}

/// (1) Un par en serie candidato a paralelizar, con el eslabón de la
/// cadena que lo trae (`desde`): la función dueña solo cuenta cuando
/// la cadena la alcanza (mismo alcance que (2) y (3)).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SerialPair {
    #[serde(default)]
    pub func: String,
    #[serde(default)]
    pub primero: String,
    #[serde(default)]
    pub primero_patron: String,
    #[serde(default)]
    pub primero_clase: String,
    #[serde(default)]
    pub segundo: String,
    #[serde(default)]
    pub segundo_patron: String,
    #[serde(default)]
    pub segundo_clase: String,
    /// Eslabones de la cadena que alcanzan a la función dueña (archivos,
    /// ordenados): por cuál eslabón entra este par a la navegación.
    #[serde(default)]
    pub desde: Vec<String>,
}

/// (2) Una costura alcanzada más de una vez en la cadena.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RepeatedSeam {
    #[serde(default)]
    pub patron: String,
    #[serde(default)]
    pub clase: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub literales: Vec<String>,
    #[serde(default)]
    pub hits: Vec<HitRef>,
}

/// Un sitio donde la costura repetida se alcanza.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HitRef {
    #[serde(default)]
    pub loc: String,
    #[serde(default)]
    pub eslabon: String,
}

/// (3) Una espera que bloquea la navegación.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BlockingWait {
    #[serde(default)]
    pub loc: String,
    #[serde(default)]
    pub eslabon: String,
    #[serde(default)]
    pub segmento: String,
    #[serde(default)]
    pub patron: String,
    #[serde(default)]
    pub clase: String,
}

/// Una espera en un módulo `"use client"` que alcanza una costura: corre
/// en el navegador tras pintar, así que no bloquea la navegación ni se
/// cuenta en (2) o (3); se lista aparte para no perderla de vista.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClientWait {
    #[serde(default)]
    pub loc: String,
    #[serde(default)]
    pub eslabon: String,
    #[serde(default)]
    pub patron: String,
    #[serde(default)]
    pub clase: String,
}

/// El informe completo de la vista.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LatencyReport {
    #[serde(default)]
    pub route: String,
    #[serde(default)]
    pub chain: Vec<ChainLink>,
    #[serde(default)]
    pub serial: Vec<SerialPair>,
    #[serde(default)]
    pub repeated: Vec<RepeatedSeam>,
    #[serde(default)]
    pub blocking: Vec<BlockingWait>,
    #[serde(default)]
    pub segments_without_loading: Vec<String>,
    /// Esperas en módulos `"use client"` que alcanzan costuras (navegador,
    /// no bloquean; fuera de (2) y (3)).
    #[serde(default)]
    pub client_waits: Vec<ClientWait>,
    /// Avisos de la resolución (matcher que no cubre, bordes extra, …).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub avisos: Vec<String>,
    #[serde(default)]
    pub caveat: String,
}

/// Cabeza del callee contra la que se iguala el patrón: el texto antes del
/// primer `(` (`supabase.from("t").select("*")` → `supabase.from`) y sin
/// genéricos (`foo<Bar>` → `foo`). `""` (espera no-llamada) nunca iguala.
pub fn callee_head(callee: &str) -> &str {
    let sin_args = callee.split('(').next().unwrap_or("");
    sin_args.split('<').next().unwrap_or("")
}

/// ¿Iguala el patrón `[latency]` (glob donde `*` es cualquier runa,
/// incluido `.`) a la cabeza del callee? Anclado completo.
pub fn patron_match(patron: &str, cabeza: &str) -> bool {
    if cabeza.is_empty() || patron.is_empty() {
        return false;
    }
    if !patron.contains('*') {
        return patron == cabeza;
    }
    let mut rx = String::from("^");
    for parte in patron.split('*') {
        rx.push_str(&regex::escape(parte));
        rx.push_str(".*");
    }
    // El último `.*` sobra: el split deja una cola vacía tras el `*` final.
    rx.truncate(rx.len() - 2);
    rx.push('$');
    regex::Regex::new(&rx).is_ok_and(|r| r.is_match(cabeza))
}

/// Versión tri-estado de `matcher_covers`: `None` cuando el patrón no se
/// puede decidir (sintaxis fuera del mini-motor). La vista incluye con
/// aviso en ese caso, nunca excluye.
pub fn matcher_covers_opt(patron: &str, ruta: &str) -> Option<bool> {
    if patron.contains("(?") {
        matcher_regex_cubre(patron, ruta)
    } else {
        Some(matcher_next_cubre(patron, ruta))
    }
}

/// El modo Next de siempre, ahora con nombre propio: `:param*`, `:param`,
/// `*` sobre literales escapados.
fn matcher_next_cubre(patron: &str, ruta: &str) -> bool {
    let bytes = patron.as_bytes();
    let mut rx = String::from("^");
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c == ':' {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j == i + 1 {
                // `:` suelto: literal.
                rx.push_str(&regex::escape(":"));
                i += 1;
                continue;
            }
            let estrella = j < bytes.len() && bytes[j] == b'*';
            // El `/` previo lo aporta la rama cuando traga segmentos.
            let con_barra = rx.ends_with('/');
            if estrella {
                if con_barra {
                    rx.truncate(rx.len() - 1);
                }
                rx.push_str("(/.*)?");
            } else {
                rx.push_str("[^/]+");
            }
            i = if estrella { j + 1 } else { j };
            continue;
        }
        if c == '*' {
            rx.push_str(".*");
        } else {
            rx.push_str(&regex::escape(&c.to_string()));
        }
        i += 1;
    }
    rx.push('$');
    regex::Regex::new(&rx).is_ok_and(|r| r.is_match(ruta))
}

/// Mini-motor de regex con lookahead para matchers Next con forma de
/// regex (la receta "todo menos" de la doc de Next:
/// `/((?!api|_next\/static|…).*)`). El crate `regex` no soporta lookahead,
/// así que va a mano: solo lo que los matchers usan (literales, `.`,
/// clases `[...]`, grupos `(…)` / `(?:…)`, `|`, `*+?`, escapes `\x` y
/// `\d\s\w` con mayúsculas, lookahead `(?!…)` / `(?=…)`). Lo demás
/// (lookbehind, `{n,m}`, `\b`, backrefs) devuelve `None`: indecidible.
/// El calce es total (como el modo Next): el patrón debe cubrir la ruta
/// entera. Sin memo sería exponencial; con memo en (nodo, posición) es
/// polinomial (patrones y rutas de un puñado de caracteres).
#[derive(Clone, Debug)]
enum Rx {
    Vacio,
    Lit(char),
    Punto,
    Clase { letras: Vec<char>, negada: bool },
    Sec(Vec<Rx>),
    Alt(Vec<Rx>),
    Rep(Box<Rx>),
    UnoMas(Box<Rx>),
    Opcional(Box<Rx>),
    Mira { negativo: bool, dentro: Box<Rx> },
    Inicio,
    Fin,
}

struct Lector<'a> {
    cs: &'a [char],
    pos: usize,
}

impl Lector<'_> {
    fn ver(&self, c: char) -> bool {
        self.cs.get(self.pos).is_some_and(|&d| d == c)
    }

    fn alt(&mut self) -> Result<Rx, ()> {
        let mut ramas = vec![self.sec()?];
        while self.ver('|') {
            self.pos += 1;
            ramas.push(self.sec()?);
        }
        if ramas.len() == 1 {
            Ok(ramas.pop().unwrap_or(Rx::Vacio))
        } else {
            Ok(Rx::Alt(ramas))
        }
    }

    fn sec(&mut self) -> Result<Rx, ()> {
        let mut nodos = Vec::new();
        while self.pos < self.cs.len() && self.cs[self.pos] != ')' && self.cs[self.pos] != '|' {
            nodos.push(self.atomo()?);
        }
        if nodos.len() == 1 {
            Ok(nodos.pop().unwrap_or(Rx::Vacio))
        } else {
            Ok(Rx::Sec(nodos))
        }
    }

    fn atomo(&mut self) -> Result<Rx, ()> {
        let base = match self.cs.get(self.pos).copied().ok_or(())? {
            '^' => {
                self.pos += 1;
                Rx::Inicio
            }
            '$' => {
                self.pos += 1;
                Rx::Fin
            }
            '.' => {
                self.pos += 1;
                Rx::Punto
            }
            '[' => self.clase()?,
            '(' => self.grupo()?,
            '\\' => self.escape_fuera()?,
            c => {
                self.pos += 1;
                Rx::Lit(c)
            }
        };
        match self.cs.get(self.pos).copied() {
            // `*?` perezoso iguala avaro: la existencia del calce no cambia.
            Some('*') => {
                self.pos += 1;
                if self.ver('?') {
                    self.pos += 1;
                }
                Ok(Rx::Rep(Box::new(base)))
            }
            Some('+') => {
                self.pos += 1;
                if self.ver('?') {
                    self.pos += 1;
                }
                Ok(Rx::UnoMas(Box::new(base)))
            }
            Some('?') => {
                self.pos += 1;
                if self.ver('?') {
                    self.pos += 1;
                }
                Ok(Rx::Opcional(Box::new(base)))
            }
            // `{n,m}` no va: indecidible antes que inventar un calce.
            Some('{') => Err(()),
            _ => Ok(base),
        }
    }

    fn grupo(&mut self) -> Result<Rx, ()> {
        self.pos += 1; // `(`
        if self.ver('?') {
            self.pos += 1;
            match self.cs.get(self.pos).copied().ok_or(())? {
                '!' => {
                    self.pos += 1;
                    let dentro = self.alt()?;
                    self.cierra()?;
                    Ok(Rx::Mira {
                        negativo: true,
                        dentro: Box::new(dentro),
                    })
                }
                '=' => {
                    self.pos += 1;
                    let dentro = self.alt()?;
                    self.cierra()?;
                    Ok(Rx::Mira {
                        negativo: false,
                        dentro: Box::new(dentro),
                    })
                }
                // `(?:…)`: grupo transparente para el calce.
                ':' => {
                    self.pos += 1;
                    let dentro = self.alt()?;
                    self.cierra()?;
                    Ok(dentro)
                }
                // Lookbehind, grupos nombrados, flags: no van.
                _ => Err(()),
            }
        } else {
            let dentro = self.alt()?;
            self.cierra()?;
            Ok(dentro)
        }
    }

    fn cierra(&mut self) -> Result<(), ()> {
        if self.ver(')') {
            self.pos += 1;
            Ok(())
        } else {
            Err(())
        }
    }

    fn clase(&mut self) -> Result<Rx, ()> {
        self.pos += 1; // `[`
        let negada = self.ver('^');
        if negada {
            self.pos += 1;
        }
        let mut letras: Vec<char> = Vec::new();
        // `]` inicial es literal, como en los motores de verdad.
        if self.ver(']') {
            self.pos += 1;
            letras.push(']');
        }
        let mut anterior: Option<char> = None;
        loop {
            let c = self.cs.get(self.pos).copied().ok_or(())?;
            if c == ']' {
                // `]` cierra; lo pendiente (`[a-]`: el `-`) es literal.
                if let Some(a) = anterior.take() {
                    letras.push(a);
                }
                self.pos += 1;
                break;
            }
            if c == '\\' {
                self.pos += 1;
                let e = self.cs.get(self.pos).copied().ok_or(())?;
                self.pos += 1;
                if let Some(a) = anterior.take() {
                    letras.push(a);
                }
                // Atajos dentro de clase se expanden a sus letras.
                match e {
                    'd' => letras.extend('0'..='9'),
                    'w' => {
                        letras.extend('a'..='z');
                        letras.extend('A'..='Z');
                        letras.extend('0'..='9');
                        letras.push('_');
                    }
                    's' => letras.extend([' ', '\t', '\n', '\r']),
                    _ => letras.push(e),
                }
                continue;
            }
            if c == '-' && anterior.is_some() {
                // Rango `a-z`: mira el cierre sin consumirlo.
                let fin = self.cs.get(self.pos + 1).copied().ok_or(())?;
                if fin != ']' {
                    self.pos += 2;
                    let a = anterior.take().unwrap_or('?');
                    if a > fin {
                        return Err(());
                    }
                    letras.extend(a..=fin);
                    continue;
                }
            }
            if let Some(a) = anterior.take() {
                letras.push(a);
            }
            self.pos += 1;
            anterior = Some(c);
        }
        Ok(Rx::Clase { letras, negada })
    }

    fn escape_fuera(&mut self) -> Result<Rx, ()> {
        self.pos += 1; // `\`
        let e = self.cs.get(self.pos).copied().ok_or(())?;
        let digitos: Vec<char> = ('0'..='9').collect();
        let palabra: Vec<char> = ('a'..='z')
            .chain('A'..='Z')
            .chain('0'..='9')
            .chain(['_'])
            .collect();
        let espacio = vec![' ', '\t', '\n', '\r'];
        let mut clase = |letras: Vec<char>, negada: bool| {
            self.pos += 1;
            Ok(Rx::Clase { letras, negada })
        };
        match e {
            'd' => clase(digitos, false),
            'D' => clase(digitos, true),
            'w' => clase(palabra, false),
            'W' => clase(palabra, true),
            's' => clase(espacio, false),
            'S' => clase(espacio, true),
            // `\b`, backrefs y demás: indecidible.
            'b' | 'B' => Err(()),
            '1'..='9' => Err(()),
            c => {
                self.pos += 1;
                Ok(Rx::Lit(c))
            }
        }
    }
}

/// Posiciones finales alcanzables calzando `nodo` desde `pos` (con memo en
/// (nodo, posición): cada par se expande una sola vez).
fn calces(nodo: &Rx, s: &[char], pos: usize, memo: &mut BTreeMap<(usize, usize), Vec<usize>>) -> Vec<usize> {
    let clave = (std::ptr::from_ref(nodo) as usize, pos);
    if let Some(hecho) = memo.get(&clave) {
        return hecho.clone();
    }
    let mut out: Vec<usize> = Vec::new();
    match nodo {
        Rx::Vacio => out.push(pos),
        Rx::Lit(c) => {
            if s.get(pos).is_some_and(|d| d == c) {
                out.push(pos + 1);
            }
        }
        Rx::Punto => {
            if pos < s.len() {
                out.push(pos + 1);
            }
        }
        Rx::Clase { letras, negada } => {
            if let Some(&c) = s.get(pos) {
                if letras.contains(&c) != *negada {
                    out.push(pos + 1);
                }
            }
        }
        Rx::Inicio => {
            if pos == 0 {
                out.push(pos);
            }
        }
        Rx::Fin => {
            if pos == s.len() {
                out.push(pos);
            }
        }
        Rx::Sec(nodos) => {
            let mut actuales = vec![pos];
            for m in nodos {
                let mut siguientes = Vec::new();
                for q in actuales {
                    siguientes.extend(calces(m, s, q, memo));
                }
                siguientes.sort();
                siguientes.dedup();
                actuales = siguientes;
                if actuales.is_empty() {
                    break;
                }
            }
            out = actuales;
        }
        Rx::Alt(ramas) => {
            for r in ramas {
                out.extend(calces(r, s, pos, memo));
            }
        }
        Rx::Rep(m) => out = repetir(m, s, pos, memo, 0),
        Rx::UnoMas(m) => out = repetir(m, s, pos, memo, 1),
        Rx::Opcional(m) => {
            out.push(pos);
            out.extend(calces(m, s, pos, memo));
        }
        Rx::Mira { negativo, dentro } => {
            let pasa = !calces(dentro, s, pos, memo).is_empty();
            if pasa != *negativo {
                out.push(pos);
            }
        }
    }
    out.sort();
    out.dedup();
    memo.insert(clave, out.clone());
    out
}

/// Clausura de `m` desde `pos` con al menos `minimo` vueltas. Cada vuelta
/// debe avanzar (una vuelta vacía no suma nada): con eso la cuenta cabe en
/// el largo de la ruta y el bucle termina.
fn repetir(
    m: &Rx,
    s: &[char],
    pos: usize,
    memo: &mut BTreeMap<(usize, usize), Vec<usize>>,
    minimo: usize,
) -> Vec<usize> {
    let mut finales: BTreeSet<usize> = BTreeSet::new();
    let mut vistos: BTreeSet<(usize, usize)> = BTreeSet::from([(pos, 0)]);
    let mut pila = vec![(pos, 0)];
    while let Some((q, n)) = pila.pop() {
        if n >= minimo {
            finales.insert(q);
        }
        for r in calces(m, s, q, memo) {
            if r != q && vistos.insert((r, n + 1)) {
                pila.push((r, n + 1));
            }
        }
    }
    finales.into_iter().collect()
}

/// Evalúa un matcher con lookahead contra la ruta: `Some(true)` cubre,
/// `Some(false)` excluye, `None` no se pudo decidir (sintaxis fuera del
/// motor: la vista incluye con aviso, nunca excluye).
fn matcher_regex_cubre(patron: &str, ruta: &str) -> Option<bool> {
    let cs: Vec<char> = patron.chars().collect();
    let mut lector = Lector { cs: &cs, pos: 0 };
    let raiz = lector.alt().ok()?;
    if lector.pos != cs.len() {
        return None;
    }
    let s: Vec<char> = ruta.chars().collect();
    let mut memo: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
    Some(calces(&raiz, &s, 0, &mut memo).contains(&s.len()))
}

/// Pasos de una función (`archivo`, línea de la función, nombre).
fn steps_of<'a>(awaits: &'a [AwaitRef], file: &str, line: u32, name: &str) -> Vec<&'a AwaitRef> {
    let mut pasos: Vec<&AwaitRef> = awaits
        .iter()
        .filter(|a| a.file == file && a.func_line == line && a.func == name)
        .collect();
    pasos.sort_by_key(|a| a.line);
    pasos
}

/// Primera costura que el símbolo alcanza por sus propios pasos o bajando
/// por `strong_edges` (BFS acotada por `depth`, pasos por línea de cada
/// función). Solo pisa símbolos ya alcanzados desde la cadena
/// (`alcanzados`): lo demás es ruido de otra navegación.
fn seam_de_simbolo(
    graph: &Graph,
    sym_idx: &SymbolIndex<'_>,
    awaits: &[AwaitRef],
    sinks: &[LatencySink],
    alcanzados: &BTreeSet<String>,
    inicio: &str,
    depth: usize,
) -> Option<(String, String, Vec<String>)> {
    if !alcanzados.contains(inicio) {
        return None;
    }
    let mut vistos: BTreeSet<String> = BTreeSet::new();
    let mut cola: VecDeque<(String, usize)> = VecDeque::from([(inicio.to_owned(), 0)]);
    while let Some((id, d)) = cola.pop_front() {
        if !vistos.insert(id.clone()) {
            continue;
        }
        if let Some(sym) = sym_idx.get(&id) {
            for paso in steps_of(awaits, &sym.file, sym.line, &sym.name) {
                if let Some(s) = seam_of(paso, sinks) {
                    return Some(s);
                }
            }
        }
        if d >= depth {
            continue;
        }
        if let Some(dsts) = graph.strong_edges.get(&id) {
            let mut dsts = dsts.clone();
            dsts.sort();
            for t in dsts {
                if alcanzados.contains(&t) {
                    cola.push_back((t, d + 1));
                }
            }
        }
    }
    None
}

/// Costura efectiva del paso para la sección (1) (T-RUST-19J retorno 2):
/// la propia cuando el paso la alcanza desde la cadena; si no, la que
/// alcanza el símbolo al que el paso llama — una entrada de `call_order`
/// del dueño en la línea del paso (el `await h(…)` ve la costura del
/// cuerpo envuelto de `h`, que el extractor ya expone como cuerpo de
/// `h`). Sin resolución inequívoca no hay propagación: lo ambiguo o
/// externo no paraleliza nada, y (2)/(3) no cambian (siguen marcando el
/// sitio interno con su eslabón).
fn seam_efectiva(
    paso: &AwaitRef,
    propia_alcanzada: bool,
    graph: &Graph,
    sym_idx: &SymbolIndex<'_>,
    awaits: &[AwaitRef],
    sinks: &[LatencySink],
    alcanzados: &BTreeSet<String>,
    depth: usize,
) -> Option<(String, String, Vec<String>)> {
    if propia_alcanzada {
        if let Some(s) = seam_of(paso, sinks) {
            return Some(s);
        }
    }
    let dueno = format!("{}:{}:{}", paso.file, paso.func_line, paso.func);
    let mut destinos: Vec<&str> = graph
        .call_order
        .get(&dueno)
        .map(|v| {
            v.iter()
                .filter(|(linea, _)| *linea == paso.line)
                .map(|(_, dst)| dst.as_str())
                .collect()
        })
        .unwrap_or_default();
    destinos.sort();
    destinos.dedup();
    destinos.into_iter().find_map(|dst| {
        seam_de_simbolo(graph, sym_idx, awaits, sinks, alcanzados, dst, depth)
    })
}

/// Cierre de los usos del segundo `await` a través de los awaits
/// previos de la misma función (T-RUST-19J retorno 3, punto C): cada
/// nombre que define un await previo aporta los usos de ese paso
/// (`payload` definido por un await previo trae lo que ese await leyó).
/// `None` cuando un uso no lo define ningún await previo (parámetro,
/// global o `const`/`let` intermedio como `payload = build(base, …)`):
/// no se puede decidir si es independiente del primero y el par no se
/// lista (conservador: un par solo es paralelizable cuando se demuestra
/// que el segundo no toca lo del primero).
fn usos_cerrados<'a>(pasos: &[&'a AwaitRef], segundo: usize) -> Option<BTreeSet<&'a str>> {
    let mut define: BTreeMap<&str, &[String]> = BTreeMap::new();
    for p in &pasos[..segundo] {
        for d in &p.defines {
            define.entry(d.as_str()).or_insert(&p.uses);
        }
    }
    let mut vistos: BTreeSet<&'a str> = BTreeSet::new();
    let mut pila: Vec<&'a str> = pasos[segundo].uses.iter().map(|s| s.as_str()).collect();
    while let Some(n) = pila.pop() {
        if !vistos.insert(n) {
            continue;
        }
        match define.get(n) {
            Some(usos) => pila.extend(usos.iter().map(|s| s.as_str())),
            None => return None,
        }
    }
    Some(vistos)
}

/// Primer (patrón, clase) que el paso alcanza, en orden declarado.
fn seam_of(
    step: &AwaitRef,
    sinks: &[LatencySink],
) -> Option<(String, String, Vec<String>)> {
    let mut candidatos: Vec<String> = Vec::new();
    if step.callee == "Promise.all" || step.callee == "Promise.allSettled" {
        candidatos.extend(step.parallel.iter().map(|c| callee_head(c).to_owned()));
    } else if !step.callee.is_empty() {
        candidatos.push(callee_head(&step.callee).to_owned());
    }
    for sink in sinks {
        for cabeza in &candidatos {
            if patron_match(&sink.patron, cabeza) {
                return Some((sink.patron.clone(), sink.clase.clone(), step.literals.clone()));
            }
        }
    }
    None
}

/// `analyze`: baja desde cada eslabón por `strong_edges` y arma las tres
/// secciones. `suspense_wrapped` es la unión de los hijos de `<Suspense>`
/// de los archivos de la cadena: una espera cuya función está envuelta no
/// bloquea (sección 3). `semillas_extra` siembra símbolos que el grafo no
/// alcanza por arista pero la cadena sí nombra (imports con alias `@/`
/// que el pase por nombre deja ambiguos): archivo eslabón → ids de
/// símbolo, con profundidad 0 como los propios del archivo.
/// `archivos_cliente` son los archivos con directiva `"use client"`: sus
/// esperas corren en el navegador, así que salen de (2) y (3) y se listan
/// aparte en `client_waits`.
pub fn analyze(
    graph: &Graph,
    awaits: &[AwaitRef],
    sinks: &[LatencySink],
    links: &[ChainLink],
    suspense_wrapped: &BTreeSet<String>,
    depth: usize,
    route: &str,
    semillas_extra: &BTreeMap<String, Vec<String>>,
    archivos_cliente: &BTreeSet<String>,
) -> LatencyReport {
    let sym_idx = graph.index();
    let mut hits: Vec<SeamHit> = Vec::new();
    let mut cliente: Vec<ClientWait> = Vec::new();
    let mut vistos: BTreeSet<(String, String, String, String, String)> = BTreeSet::new();
    let mut vistos_c: BTreeSet<(String, String)> = BTreeSet::new();
    // Pasos que alcanzan costura desde la cadena: la sección (1) solo
    // mira pares dentro de estos (un par de otra navegación es ruido).
    let mut con_costura: BTreeSet<(&str, u32)> = BTreeSet::new();
    // Símbolos alcanzados desde la cadena (unión de los BFS): la
    // propagación de (1) solo pisa estos (retorno 2).
    let mut alcanzados: BTreeSet<String> = BTreeSet::new();
    // Por qué eslabón entra cada símbolo (`desde` de (1)): el mismo
    // alcance que (2) y (3) (retorno 3, punto B).
    let mut alcanza_por: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    // Semillas por eslabón: todos los símbolos del archivo más los que la
    // cadena nombra por alias (B).
    for link in links {
        let mut semillas: Vec<String> = graph
            .symbols
            .iter()
            .filter(|s| s.file == link.file)
            .map(|s| s.id.clone())
            .collect();
        if let Some(extra) = semillas_extra.get(&link.file) {
            semillas.extend(extra.iter().cloned());
        }
        semillas.sort();
        semillas.dedup();
        // BFS por strong_edges con tope de profundidad.
        let mut visitados: BTreeSet<String> = BTreeSet::new();
        let mut cola: VecDeque<(String, usize)> =
            semillas.into_iter().map(|id| (id, 0)).collect();
        while let Some((id, d)) = cola.pop_front() {
            if !visitados.insert(id.clone()) {
                continue;
            }
            if let Some(sym) = sym_idx.get(&id) {
                for paso in steps_of(awaits, &sym.file, sym.line, &sym.name) {
                    if let Some((patron, clase, literales)) = seam_of(paso, sinks) {
                        // Módulo "use client": corre en el navegador tras
                        // pintar; no bloquea ni se repite en el servidor.
                        // Se lista aparte (C) y no entra a `hits`.
                        if archivos_cliente.contains(paso.file.as_str()) {
                            if vistos_c.insert((paso.loc(), link.file.clone())) {
                                cliente.push(ClientWait {
                                    loc: paso.loc(),
                                    eslabon: link.file.clone(),
                                    patron,
                                    clase,
                                });
                            }
                            continue;
                        }
                        let clave = (
                            paso.loc(),
                            link.file.clone(),
                            patron.clone(),
                            clase.clone(),
                            literales.join("\u{1f}"),
                        );
                        if vistos.insert(clave) {
                            con_costura.insert((paso.file.as_str(), paso.line));
                            hits.push(SeamHit {
                                loc: paso.loc(),
                                eslabon: link.file.clone(),
                                segmento: link.segment.clone(),
                                patron,
                                clase,
                                literales,
                                func: paso.func.clone(),
                            });
                        }
                    }
                }
            }
            if d >= depth {
                continue;
            }
            if let Some(dsts) = graph.strong_edges.get(&id) {
                for t in dsts {
                    if sym_idx.get(t).is_some() {
                        cola.push_back((t.clone(), d + 1));
                    }
                }
            }
        }
        alcanzados.extend(visitados.iter().cloned());
        for id in visitados {
            alcanza_por
                .entry(id)
                .or_default()
                .insert(link.file.clone());
        }
    }
    // Pasos por función para la sección (1).
    let mut por_funcion: BTreeMap<(&str, u32, &str), Vec<&AwaitRef>> = BTreeMap::new();
    for a in awaits {
        por_funcion
            .entry((a.file.as_str(), a.func_line, a.func.as_str()))
            .or_default()
            .push(a);
    }
    // (1) Pares en serie por función: consecutivos por línea, ambos con
    // costura, y el segundo NO usa lo que define el primero (ni directa
    // ni transitivamente a través de awaits previos; lo indecidible no
    // se lista). La costura del paso es la propia o, si el paso llama a
    // un símbolo alcanzado desde la cadena, la que ese símbolo alcanza
    // (retorno 2: el `await h(…)` ve el cuerpo envuelto de `h`).
    // La función dueña tiene que estar alcanzada desde la cadena
    // (retorno 3, punto B): un par de un servicio que solo importa otra
    // ruta es ruido de otra navegación, aunque sus llamados sí los
    // alcance esta ruta. Cada par lleva `desde`: por qué eslabón entra.
    let mut serial: Vec<SerialPair> = Vec::new();
    for ((_, _, _), pasos) in por_funcion.iter_mut() {
        pasos.sort_by_key(|a| a.line);
        for (i, par) in pasos.windows(2).enumerate() {
            let (primero, segundo) = (par[0], par[1]);
            // Dueña fuera de la cadena: otra navegación, no esta.
            let dueno = format!("{}:{}:{}", primero.file, primero.func_line, primero.func);
            let Some(desde) = alcanza_por.get(&dueno) else {
                continue;
            };
            // Solo pasos alcanzados desde la cadena (ver `con_costura`),
            // por costura propia o por la del llamado.
            let en_cadena =
                |a: &AwaitRef| con_costura.contains(&(a.file.as_str(), a.line));
            let (Some(h1), Some(h2)) = (
                seam_efectiva(
                    primero,
                    en_cadena(primero),
                    graph,
                    &sym_idx,
                    awaits,
                    sinks,
                    &alcanzados,
                    depth,
                ),
                seam_efectiva(
                    segundo,
                    en_cadena(segundo),
                    graph,
                    &sym_idx,
                    awaits,
                    sinks,
                    &alcanzados,
                    depth,
                ),
            ) else {
                continue;
            };
            let usa = match usos_cerrados(&pasos[..], i + 1) {
                // Un uso sin await previo que lo defina no se puede
                // decidir (parámetro, global o `const` intermedio): el
                // par no se lista.
                None => true,
                Some(cierre) => primero.defines.iter().any(|d| cierre.contains(d.as_str())),
            };
            if usa {
                continue;
            }
            serial.push(SerialPair {
                func: primero.func.clone(),
                primero: primero.loc(),
                primero_patron: h1.0,
                primero_clase: h1.1,
                segundo: segundo.loc(),
                segundo_patron: h2.0,
                segundo_clase: h2.1,
                desde: desde.iter().cloned().collect(),
            });
        }
    }
    serial.sort_by(|a, b| {
        (&a.func, &a.primero, &a.segundo).cmp(&(&b.func, &b.primero, &b.segundo))
    });

    // (2) Costuras repetidas: mismo (patrón, clase, literales), 2+ hits.
    let mut grupos: BTreeMap<(String, String, Vec<String>), Vec<HitRef>> = BTreeMap::new();
    for h in &hits {
        grupos
            .entry((h.patron.clone(), h.clase.clone(), h.literales.clone()))
            .or_default()
            .push(HitRef {
                loc: h.loc.clone(),
                eslabon: h.eslabon.clone(),
            });
    }
    let mut repeated: Vec<RepeatedSeam> = Vec::new();
    for ((patron, clase, literales), mut refs) in grupos {
        if refs.len() < 2 {
            continue;
        }
        refs.sort_by(|a, b| (&a.loc, &a.eslabon).cmp(&(&b.loc, &b.eslabon)));
        repeated.push(RepeatedSeam {
            patron,
            clase,
            literales,
            hits: refs,
        });
    }
    repeated.sort_by(|a, b| {
        (&a.patron, &a.clase, &a.literales).cmp(&(&b.patron, &b.clase, &b.literales))
    });

    // (3) Antes del primer límite: el segmento del eslabón no tiene
    // `loading.tsx` y la función no está envuelta en `<Suspense>`.
    // El proxy/middleware corre antes que los segmentos: siempre bloquea.
    let sin_loading: BTreeSet<String> = links
        .iter()
        .filter(|l| {
            matches!(
                l.kind,
                LinkKind::Layout | LinkKind::Page | LinkKind::Route
            ) && !l.has_loading
        })
        .map(|l| l.segment.clone())
        .collect();
    let mut blocking: Vec<BlockingWait> = Vec::new();
    let mut vistos_b: BTreeSet<(String, String)> = BTreeSet::new();
    for h in &hits {
        let es_borde = matches!(
            links
                .iter()
                .find(|l| l.file == h.eslabon)
                .map(|l| &l.kind),
            Some(LinkKind::Proxy) | Some(LinkKind::Middleware)
        ) || sin_loading.contains(&h.segmento);
        if !es_borde {
            continue;
        }
        if suspense_wrapped.contains(&h.func) {
            continue;
        }
        if vistos_b.insert((h.loc.clone(), h.eslabon.clone())) {
            blocking.push(BlockingWait {
                loc: h.loc.clone(),
                eslabon: h.eslabon.clone(),
                segmento: h.segmento.clone(),
                patron: h.patron.clone(),
                clase: h.clase.clone(),
            });
        }
    }
    blocking.sort_by(|a, b| (&a.loc, &a.eslabon).cmp(&(&b.loc, &b.eslabon)));

    let mut segments_without_loading: Vec<String> = sin_loading.into_iter().collect();
    segments_without_loading.sort();
    cliente.sort_by(|a, b| (&a.loc, &a.eslabon).cmp(&(&b.loc, &b.eslabon)));

    LatencyReport {
        route: route.to_owned(),
        chain: links.to_vec(),
        serial,
        repeated,
        blocking,
        segments_without_loading,
        client_waits: cliente,
        avisos: Vec::new(),
        caveat: CAVEAT.to_owned(),
    }
}

/// Presentación de texto (el CLI solo imprime).
pub fn report(r: &LatencyReport) -> String {
    let mut f: Vec<String> = vec![
        format!("\n  LATENCY — {}", display(&r.route)),
        "  qué esperas bloquean la navegación y dónde\n".to_owned(),
    ];
    f.push("  ── CADENA ── lo que Next ejecuta en la navegación".to_owned());
    if r.chain.is_empty() {
        f.push("    (vacía)".to_owned());
    }
    for l in &r.chain {
        let extra = match (&l.matcher, &l.nota) {
            (Some(m), _) => format!(
                "  [matcher: {}]",
                m.iter().map(|x| display(x)).collect::<Vec<_>>().join(", ")
            ),
            (None, Some(n)) => format!("  [{}]", display(n)),
            (None, None) => String::new(),
        };
        f.push(format!(
            "    {:10} {}{}",
            display(l.kind_str()),
            display(&l.file),
            extra
        ));
    }
    if !r.avisos.is_empty() {
        f.push("  ── AVISOS ──".to_owned());
        for a in &r.avisos {
            f.push(format!("    {}", display(a)));
        }
    }
    f.push("\n  ── (1) ESPERAS EN SERIE ── pares que podrían paralelizarse".to_owned());
    if r.serial.is_empty() {
        f.push("    none. Ningún par consecutivo independiente alcanza costuras.".to_owned());
    }
    for s in &r.serial {
        let desde = if s.desde.is_empty() {
            String::new()
        } else {
            format!(
                "  (desde {})",
                s.desde.iter().map(|x| display(x)).collect::<Vec<_>>().join(", ")
            )
        };
        f.push(format!(
            "    {}  {} + {}{}",
            display(&s.func),
            display(&s.primero),
            display(&s.segundo),
            desde
        ));
        f.push(format!(
            "      {} [{}]  →  {} [{}]",
            display(&s.primero_patron),
            display(&s.primero_clase),
            display(&s.segundo_patron),
            display(&s.segundo_clase)
        ));
    }
    f.push("\n  ── (2) COSTURAS REPETIDAS ── la misma costura, más de una vez".to_owned());
    if r.repeated.is_empty() {
        f.push("    none. Ninguna costura se alcanza más de una vez.".to_owned());
    }
    for g in &r.repeated {
        let lits = if g.literales.is_empty() {
            String::new()
        } else {
            format!(
                " ({})",
                g.literales.iter().map(|x| display(x)).collect::<Vec<_>>().join(", ")
            )
        };
        f.push(format!(
            "    {} [{}]{lits}  ×{}",
            display(&g.patron),
            display(&g.clase),
            g.hits.len()
        ));
        for h in &g.hits {
            f.push(format!(
                "      {}  (desde {})",
                display(&h.loc),
                display(&h.eslabon)
            ));
        }
    }
    f.push("\n  ── (3) ANTES DEL PRIMER LÍMITE ── bloquean sin loading ni Suspense".to_owned());
    if r.blocking.is_empty() {
        f.push("    none. Todo lo que alcanza costuras está tras un límite.".to_owned());
    }
    for b in &r.blocking {
        f.push(format!(
            "    {}  {} [{}]  (desde {}, segmento «{}»)",
            display(&b.loc),
            display(&b.patron),
            display(&b.clase),
            display(&b.eslabon),
            display(&b.segmento)
        ));
    }
    if !r.segments_without_loading.is_empty() {
        f.push("    segmentos sin loading.tsx:".to_owned());
        for s in &r.segments_without_loading {
            let nombre = if s.is_empty() { "(raíz)" } else { s };
            f.push(format!("      {}", display(nombre)));
        }
    }
    f.push("\n  ── ESPERAS DE CLIENTE ── corren en el navegador, no bloquean".to_owned());
    if r.client_waits.is_empty() {
        f.push("    none. Sin esperas en módulos «use client».".to_owned());
    }
    for b in &r.client_waits {
        f.push(format!(
            "    {}  {} [{}]  (desde {})",
            display(&b.loc),
            display(&b.patron),
            display(&b.clase),
            display(&b.eslabon)
        ));
    }
    f.push(format!("\n  caveat: {CAVEAT}\n"));
    f.join("\n")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn glob_iguala_sufijos_y_prefijos() {
        assert!(patron_match("fetch", "fetch"));
        assert!(!patron_match("fetch", "fetchExtra"));
        assert!(patron_match("*.from", "supabase.from"));
        assert!(patron_match("*.from", "a.b.from"));
        assert!(!patron_match("*.from", "from"));
        assert!(!patron_match("*.from", "supabase.fromExtra"));
        assert!(patron_match("ky.*", "ky.get"));
        assert!(!patron_match("ky.*", "ky"));
        assert!(patron_match("prisma.*.find*", "prisma.user.findMany"));
        assert!(!patron_match("prisma.*.find*", "prisma.user.create"));
        assert!(patron_match("*.auth.getUser", "supabase.auth.getUser"));
        assert!(patron_match("*.$queryRaw*", "db.$queryRawUnsafe"));
        assert!(!patron_match("fetch", ""));
        assert!(!patron_match("", "fetch"));
    }

    #[test]
    fn cabeza_corta_ante_primer_paren_y_generico() {
        assert_eq!(callee_head("fetch"), "fetch");
        assert_eq!(callee_head("supabase.from"), "supabase.from");
        assert_eq!(
            callee_head("supabase.from(\"t\").select(\"*\")"),
            "supabase.from"
        );
        assert_eq!(callee_head("foo<Bar>"), "foo");
    }

    #[test]
    fn matcher_cubre_parametricos_y_estrellas() {
        assert!(matcher_covers_opt("/portal/:path*", "/portal/planta/7").unwrap_or(true));
        assert!(matcher_covers_opt("/portal/:path*", "/portal").unwrap_or(true));
        assert!(matcher_covers_opt("/panel/:id", "/panel/7").unwrap_or(true));
        assert!(!matcher_covers_opt("/panel/:id", "/panel/7/detalle").unwrap_or(true));
        assert!(!matcher_covers_opt("/otro/:path*", "/portal/planta/7").unwrap_or(true));
        assert!(!matcher_covers_opt("no-es-patron", "/portal").unwrap_or(true));
    }

    /// Retorno 1, punto A: el matcher "todo menos" de la doc de Next
    /// (lookahead negativo) cubre cualquier ruta salvo las excluidas. El
    /// bug afirmaba que no cubría `/dashboard` y sacaba el proxy.
    const TODO_MENOS: &str =
        "/((?!api/mcp|api/ingest|_next/static|_next/image|favicon.ico|.*\\.(?:svg|png)$).*)";

    #[test]
    fn matcher_lookahead_todo_menos_cubre_y_excluye() {
        assert!(matcher_covers_opt(TODO_MENOS, "/x/[id]").unwrap_or(true));
        assert!(matcher_covers_opt(TODO_MENOS, "/dashboard").unwrap_or(true));
        assert!(matcher_covers_opt(TODO_MENOS, "/portal/planta/7").unwrap_or(true));
        assert!(!matcher_covers_opt(TODO_MENOS, "/api/mcp/y").unwrap_or(true));
        assert!(!matcher_covers_opt(TODO_MENOS, "/api/ingest").unwrap_or(true));
        assert!(!matcher_covers_opt(TODO_MENOS, "/_next/static/chunk.js").unwrap_or(true));
        assert!(!matcher_covers_opt(TODO_MENOS, "/favicon.ico").unwrap_or(true));
        assert!(!matcher_covers_opt(TODO_MENOS, "/logo.svg").unwrap_or(true));
        assert!(!matcher_covers_opt(TODO_MENOS, "/foto.png").unwrap_or(true));
        assert!(matcher_covers_opt(TODO_MENOS, "/foto.jpg").unwrap_or(true));
    }

    #[test]
    fn matcher_lookahead_simple_y_positivo() {
        assert!(matcher_covers_opt("/((?!api).*)", "/dashboard").unwrap_or(true));
        assert!(!matcher_covers_opt("/((?!api).*)", "/api/x").unwrap_or(true));
        // `(?=…)`: solo cubre si el prefijo está.
        assert!(matcher_covers_opt("/(?=portal).+", "/portal/x").unwrap_or(true));
        assert!(!matcher_covers_opt("/(?=portal).+", "/otro/x").unwrap_or(true));
    }

    #[test]
    fn matcher_indecidible_no_afirma() {
        // Lookbehind fuera del motor: tri-estado dice None y el bool no
        // afirma que no cubre (fail-open documentado).
        assert!(matcher_covers_opt("/(?<=x)y", "/xy").is_none());
        assert!(matcher_covers_opt("/(?<=x)y", "/xy").unwrap_or(true));
    }
}
