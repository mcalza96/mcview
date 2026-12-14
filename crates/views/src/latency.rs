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
//!   cuerpo donde el segundo no usa lo definido por el primero y ambos
//!   alcanzan alguna costura ⇒ candidatos a paralelizar.
//! * (2) **costuras repetidas**: la misma costura (patrón + mismos
//!   argumentos literales si los hay) alcanzada más de una vez en la
//!   cadena.
//! * (3) **antes del primer límite**: esperas que alcanzan costuras y
//!   bloquean la navegación porque su segmento no tiene `loading.tsx` ni
//!   están dentro de un `<Suspense>`.
//!
//! Caveat (va en cada salida): estructura, no ejecución. No hay tiempos:
//! una costura es un patrón declarado en `[latency]` (glob con `*`), no
//! una llamada observada; una espera dentro de un `if` sale igual aunque
//! nunca corra; una costura construida dinámicamente no se ve.
//!
//! Determinismo: todo mapa que cruza a salidas es `BTreeMap`/`BTreeSet` o
//! vectores ordenados; dos corridas sobre los mismos hechos dan la misma
//! salida.

use crate::graph::Graph;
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

/// (1) Un par en serie candidato a paralelizar.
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

/// ¿Cubre el `matcher` de Next (`/portal/:path*`, `/panel/:id`, `/a/*`)
/// la ruta de navegación? Aproximación estructural: `:param*` traga cero o
/// más segmentos, `:param` un segmento, `*` cualquier runa. Lo que no
/// parsea no cubre.
pub fn matcher_covers(patron: &str, ruta: &str) -> bool {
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
            } else if con_barra {
                rx.push_str("[^/]+");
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

/// Pasos de una función (`archivo`, línea de la función, nombre).
fn steps_of<'a>(awaits: &'a [AwaitRef], file: &str, line: u32, name: &str) -> Vec<&'a AwaitRef> {
    let mut pasos: Vec<&AwaitRef> = awaits
        .iter()
        .filter(|a| a.file == file && a.func_line == line && a.func == name)
        .collect();
    pasos.sort_by_key(|a| a.line);
    pasos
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
/// bloquea (sección 3).
pub fn analyze(
    graph: &Graph,
    awaits: &[AwaitRef],
    sinks: &[LatencySink],
    links: &[ChainLink],
    suspense_wrapped: &BTreeSet<String>,
    depth: usize,
    route: &str,
) -> LatencyReport {
    let mut hits: Vec<SeamHit> = Vec::new();
    let mut vistos: BTreeSet<(String, String, String, String, String)> = BTreeSet::new();
    // Pasos que alcanzan costura desde la cadena: la sección (1) solo
    // mira pares dentro de estos (un par de otra navegación es ruido).
    let mut con_costura: BTreeSet<(&str, u32)> = BTreeSet::new();
    // Semillas por eslabón: todos los símbolos del archivo.
    for link in links {
        let mut semillas: Vec<String> = graph
            .symbols
            .iter()
            .filter(|s| s.file == link.file)
            .map(|s| s.id.clone())
            .collect();
        semillas.sort();
        // BFS por strong_edges con tope de profundidad.
        let mut visitados: BTreeSet<String> = BTreeSet::new();
        let mut cola: VecDeque<(String, usize)> =
            semillas.into_iter().map(|id| (id, 0)).collect();
        while let Some((id, d)) = cola.pop_front() {
            if !visitados.insert(id.clone()) {
                continue;
            }
            if let Some(sym) = graph.symbol(&id) {
                for paso in steps_of(awaits, &sym.file, sym.line, &sym.name) {
                    if let Some((patron, clase, literales)) = seam_of(paso, sinks) {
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
                    if graph.symbol(t).is_some() {
                        cola.push_back((t.clone(), d + 1));
                    }
                }
            }
        }
    }
    // (1) Pares en serie por función: consecutivos por línea, ambos con
    // costura, y el segundo NO usa lo que define el primero.
    let mut por_funcion: BTreeMap<(&str, u32, &str), Vec<&AwaitRef>> = BTreeMap::new();
    for a in awaits {
        por_funcion
            .entry((a.file.as_str(), a.func_line, a.func.as_str()))
            .or_default()
            .push(a);
    }
    let mut serial: Vec<SerialPair> = Vec::new();
    for ((_, _, _), pasos) in por_funcion.iter_mut() {
        pasos.sort_by_key(|a| a.line);
        for par in pasos.windows(2) {
            let (primero, segundo) = (par[0], par[1]);
            // Solo pasos alcanzados desde la cadena (ver `con_costura`).
            if !con_costura.contains(&(primero.file.as_str(), primero.line))
                || !con_costura.contains(&(segundo.file.as_str(), segundo.line))
            {
                continue;
            }
            let usa = segundo.uses.iter().any(|u| primero.defines.contains(u));
            if usa {
                continue;
            }
            let (Some(h1), Some(h2)) = (seam_of(primero, sinks), seam_of(segundo, sinks)) else {
                continue;
            };
            serial.push(SerialPair {
                func: primero.func.clone(),
                primero: primero.loc(),
                primero_patron: h1.0,
                primero_clase: h1.1,
                segundo: segundo.loc(),
                segundo_patron: h2.0,
                segundo_clase: h2.1,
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

    LatencyReport {
        route: route.to_owned(),
        chain: links.to_vec(),
        serial,
        repeated,
        blocking,
        segments_without_loading,
        avisos: Vec::new(),
        caveat: CAVEAT.to_owned(),
    }
}

/// Presentación de texto (el CLI solo imprime).
pub fn report(r: &LatencyReport) -> String {
    let mut f: Vec<String> = vec![
        format!("\n  LATENCY — {}", r.route),
        "  qué esperas bloquean la navegación y dónde\n".to_owned(),
    ];
    f.push("  ── CADENA ── lo que Next ejecuta en la navegación".to_owned());
    if r.chain.is_empty() {
        f.push("    (vacía)".to_owned());
    }
    for l in &r.chain {
        let extra = match (&l.matcher, &l.nota) {
            (Some(m), _) => format!("  [matcher: {}]", m.join(", ")),
            (None, Some(n)) => format!("  [{n}]"),
            (None, None) => String::new(),
        };
        f.push(format!("    {:10} {}{}", l.kind_str(), l.file, extra));
    }
    if !r.avisos.is_empty() {
        f.push("  ── AVISOS ──".to_owned());
        for a in &r.avisos {
            f.push(format!("    {a}"));
        }
    }
    f.push("\n  ── (1) ESPERAS EN SERIE ── pares que podrían paralelizarse".to_owned());
    if r.serial.is_empty() {
        f.push("    none. Ningún par consecutivo independiente alcanza costuras.".to_owned());
    }
    for s in &r.serial {
        f.push(format!("    {}  {} + {}", s.func, s.primero, s.segundo));
        f.push(format!(
            "      {} [{}]  →  {} [{}]",
            s.primero_patron, s.primero_clase, s.segundo_patron, s.segundo_clase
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
            format!(" ({})", g.literales.join(", "))
        };
        f.push(format!("    {} [{}]{lits}  ×{}", g.patron, g.clase, g.hits.len()));
        for h in &g.hits {
            f.push(format!("      {}  (desde {})", h.loc, h.eslabon));
        }
    }
    f.push("\n  ── (3) ANTES DEL PRIMER LÍMITE ── bloquean sin loading ni Suspense".to_owned());
    if r.blocking.is_empty() {
        f.push("    none. Todo lo que alcanza costuras está tras un límite.".to_owned());
    }
    for b in &r.blocking {
        f.push(format!(
            "    {}  {} [{}]  (desde {}, segmento «{}»)",
            b.loc, b.patron, b.clase, b.eslabon, b.segmento
        ));
    }
    if !r.segments_without_loading.is_empty() {
        f.push("    segmentos sin loading.tsx:".to_owned());
        for s in &r.segments_without_loading {
            let nombre = if s.is_empty() { "(raíz)" } else { s };
            f.push(format!("      {nombre}"));
        }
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
        assert!(matcher_covers("/portal/:path*", "/portal/planta/7"));
        assert!(matcher_covers("/portal/:path*", "/portal"));
        assert!(matcher_covers("/panel/:id", "/panel/7"));
        assert!(!matcher_covers("/panel/:id", "/panel/7/detalle"));
        assert!(!matcher_covers("/otro/:path*", "/portal/planta/7"));
        assert!(!matcher_covers("no-es-patron", "/portal"));
    }
}
