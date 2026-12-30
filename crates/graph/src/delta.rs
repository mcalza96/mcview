//! Mutaciones de resolución hacia `EdgeStore` internado (T-RUST-19BW).

use crate::edge_store::{CallSiteRow, EdgeStore};
use crate::intern::SymId;
use crate::resolve_index::ResolveIndex;
use crate::Graph;
use std::collections::{BTreeMap, BTreeSet};

/// Contexto del sitio que la resolución está decidiendo (T-RUST-19BE):
/// lo pone quien decide (`refer_rust` y pares) justo antes de emitir, y
/// `emit_symbol_edges` lo consume al registrar el sitio. Así la
/// procedencia nace en el punto de decisión, no se reconstruye después.
pub(crate) struct SiteCtx {
    pub name: String,
    pub resolution: String,
    pub receiver_type: Option<String>,
    /// T-RUST-19GB enmienda 1: prueba del enlace que el punto de
    /// decisión ya vio (ver `CallSite::proof`); no decide nada.
    pub proof: Option<String>,
    /// T-RUST-19BE (rework ronda 1): only actual invocation sites are
    /// recorded as call rows; type/field/import reads still emit their
    /// graph edges but leave no row here.
    pub record: bool,
    /// T-RUST-19GB enmienda 2: the site is the import statement itself
    /// (not a use of the name): it leaves no marked row, so a module
    /// row never cites the import line as a real use.
    pub import_site: bool,
    /// T-RUST-19GT (devolución): the site carries the extractor's
    /// import-statement mark (`PY_IMPORT_STMT_ORIGIN` with its reading
    /// suffix; Python `import` and Rust `use` share it since
    /// T-RUST-19GU), as opposed to the legacy module-level condition
    /// above. Only these sites fill `import_sites`; the other
    /// condition keeps exactly its previous effect on marked rows.
    pub import_stmt: bool,
    /// T-RUST-19GT (devolución): first own-body reading line the
    /// extractor recorded in that mark (0 when none).
    pub import_own_read: u32,
    /// T-RUST-19GT (devolución): nested reading lines recorded in
    /// that mark, in the extractor's order.
    pub import_nested_reads: Vec<u32>,
    /// Enmienda 2, punto 4: site from inside a Rust macro body
    /// (weak lexical channel): no marked row, hence no `why`.
    pub macro_site: bool,
    /// T-RUST-19GY devolución 2: el receptor salió solo de
    /// construcciones escritas de esta misma clase; ver
    /// `CallSite::exact_construction`.
    pub exact_construction: bool,
}

/// Foto del sitio al entrar a resolverlo: si al salir no hay fila nueva
/// para `(owner, line, name)`, el sitio no llevó arista y se registra
/// igual, marcado sin destino (nada se omite en silencio).
pub(crate) struct SiteSnap {
    owner: Option<SymId>,
    line: i64,
    name: String,
    before: usize,
    /// Lectura léxica de un local ligado del dueño (`x` en `x.m()`): no
    /// es una llamada a un símbolo, así que no deja fila sin destino.
    local: bool,
    /// El extractor marcó el sitio como invocación real (19BE rework):
    /// solo esos sitios dejan fila, emitida o sin destino.
    call: bool,
}

#[derive(Debug, Default)]
pub(crate) struct RootAccum {
    pub roots: BTreeSet<String>,
    pub product_roots: BTreeSet<String>,
    pub reasons: BTreeMap<String, i64>,
    pub roots_by_reason: BTreeMap<String, BTreeSet<String>>,
}

impl RootAccum {
    pub(crate) fn merge_into(&self, g: &mut Graph) {
        g.roots.extend(self.roots.iter().cloned());
        g.product_roots.extend(self.product_roots.iter().cloned());
        for (r, n) in &self.reasons {
            *g.reasons.entry(r.clone()).or_insert(0) += n;
        }
        for (r, ids) in &self.roots_by_reason {
            g.roots_by_reason
                .entry(r.clone())
                .or_default()
                .extend(ids.iter().cloned());
        }
    }
}

/// Destino de las mutaciones de resolución durante `build`.
pub(crate) struct BuildOut<'a> {
    pub es: &'a mut EdgeStore,
    pub roots: &'a mut RootAccum,
    pub idx: &'a ResolveIndex,
    pub site: Option<SiteCtx>,
    /// Whether the site currently being decided is an actual invocation
    /// (set by `snap_site` or `set_site_call`); `begin_site` captures it.
    pub site_call: bool,
    /// Rust build: a tuple constructor whose every chosen target is a
    /// type symbol (`Tipo(x)`) is not listed as a call (19BE rework);
    /// in Python/TS `Clase()` does count as a call.
    pub es_rust: bool,
    /// Archivo TypeScript de este `resolve` (enmienda 2): en TS el
    /// sitio del import y el de un uso que no es llamada llegan con
    /// los mismos campos, así que a nivel de módulo solo se anota la
    /// llamada real; el resto conserva su línea de tabla, sin motivo.
    pub es_ts: bool,
    /// The current site's row was emitted but suppressed as a Rust
    /// tuple constructor; `finish_site` must not re-add it unresolved.
    pub site_suppressed: bool,
    /// T-RUST-19GB enmienda 2: the site being decided is an import
    /// statement (set by `resolve` per site, cleared by `finish_site`);
    /// `begin_site` captures it into the context.
    pub site_es_import: bool,
    /// T-RUST-19GT (devolución): per-site extractor import-statement
    /// mark and the readings it carries (see `SiteCtx`).
    pub site_import_stmt: bool,
    pub site_import_own_read: u32,
    pub site_import_nested_reads: Vec<u32>,
    /// Enmienda 2: the current site comes from inside a Rust macro.
    pub site_en_macro: bool,
}

impl BuildOut<'_> {
    /// Abre el sitio `(line, name)` para la foto de entrada/salida.
    pub(crate) fn snap_site(
        &mut self,
        owner: Option<SymId>,
        line: i64,
        name: &str,
        lexico: bool,
        es_llamada: bool,
    ) -> SiteSnap {
        self.site_call = es_llamada;
        self.site_suppressed = false;
        let before = owner
            .and_then(|o| self.es.call_sites.get(&o))
            .map_or(0, Vec::len);
        let local = lexico
            && owner
                .and_then(|o| self.idx.locales(o))
                .is_some_and(|ligados| ligados.contains(name));
        SiteSnap {
            owner,
            line,
            name: name.to_owned(),
            before,
            local,
            call: es_llamada,
        }
    }

    /// Cierra el sitio: si ninguna emisión registró fila para él, deja
    /// una marcada sin destino con la procedencia de respaldo dada.
    pub(crate) fn finish_site(
        &mut self,
        snap: SiteSnap,
        resolution: &str,
        receiver_type: Option<String>,
    ) {
        self.site = None;
        self.site_es_import = false;
        self.site_import_stmt = false;
        self.site_import_own_read = 0;
        self.site_import_nested_reads.clear();
        self.site_en_macro = false;
        if !snap.call {
            return;
        }
        if self.site_suppressed {
            return;
        }
        let Some(owner) = snap.owner else { return };
        // Solo las filas nuevas: recorrer todas las del dueño en cada sitio
        // sería cuadrático en funciones con miles de llamadas.
        let registrado = self.es.call_sites.get(&owner).is_some_and(|rows| {
            rows[snap.before..]
                .iter()
                .any(|r| r.line == snap.line && r.name == snap.name)
        });
        // 19BE rework: en Rust un sitio sin destino cuyo nombre parte
        // con mayúscula es un constructor de tupla sin símbolo destino
        // (una variante de otro archivo), no una llamada omitida. Una
        // llamada real sin destino (nombre en minúscula) sí se lista.
        let ctor_sin_destino = self.es_rust
            && snap
                .name
                .chars()
                .next()
                .is_some_and(|c| c.is_uppercase());
        if !registrado && !snap.local && !ctor_sin_destino {
            self.es
                .call_sites
                .entry(owner)
                .or_default()
                .push(CallSiteRow {
                    line: snap.line,
                    name: snap.name,
                    resolution: resolution.to_owned(),
                    receiver_type,
                    proof: None,
                    strong: false,
                    not_call: false,
                    exact_construction: false,
                    chosen: Vec::new(),
                    extra: Vec::new(),
                });
        }
    }

    /// Marks whether the decision now starting is an actual invocation;
    /// for emission paths that record without a `snap_site` photo first
    /// (the TS module-resolved helper).
    pub(crate) fn set_site_call(&mut self, es_llamada: bool) {
        self.site_call = es_llamada;
    }

    /// Pone la procedencia que la decisión en curso va a emitir.
    pub(crate) fn begin_site(
        &mut self,
        name: &str,
        resolution: &str,
        receiver_type: Option<String>,
        proof: Option<String>,
        exact_construction: bool,
    ) {
        self.site_suppressed = false;
        self.site = Some(SiteCtx {
            name: name.to_owned(),
            resolution: resolution.to_owned(),
            receiver_type,
            proof,
            record: self.site_call,
            import_site: self.site_es_import,
            import_stmt: self.site_import_stmt,
            import_own_read: self.site_import_own_read,
            import_nested_reads: std::mem::take(&mut self.site_import_nested_reads),
            macro_site: self.site_en_macro,
            exact_construction,
        });
    }

    fn sid_str(&self, id: SymId) -> String {
        self.idx.intern.resolve(id).to_owned()
    }

    pub(crate) fn add_root(&mut self, reason: String, sid: SymId, productize: bool) {
        let s = self.sid_str(sid);
        self.roots.roots.insert(s.clone());
        *self.roots.reasons.entry(reason.clone()).or_insert(0) += 1;
        self.roots
            .roots_by_reason
            .entry(reason)
            .or_default()
            .insert(s.clone());
        if productize {
            self.roots.product_roots.insert(s);
        }
    }

    pub(crate) fn emit_symbol_edges(
        &mut self,
        src: Option<SymId>,
        rel: &str,
        line: i64,
        chosen: &[SymId],
        extra: &[SymId],
        cuota: f64,
        cuota_extra: f64,
        unambiguous: bool,
        metodo_nativo: bool,
    ) {
        match src {
            Some(src) => {
                self.es
                    .edges
                    .entry(src)
                    .or_default()
                    .extend(chosen.iter().copied());
                for &t in chosen {
                    *self.es.weights.entry((src, t)).or_insert(0.0) += cuota;
                }
                if !extra.is_empty() {
                    self.es
                        .edges
                        .entry(src)
                        .or_default()
                        .extend(extra.iter().copied());
                    for &t in extra {
                        *self.es.weights.entry((src, t)).or_insert(0.0) += cuota_extra;
                    }
                }
                if unambiguous && !metodo_nativo {
                    self.es
                        .strong_edges
                        .entry(src)
                        .or_default()
                        .extend(chosen.iter().copied());
                    self.es
                        .call_order
                        .entry(src)
                        .or_default()
                        .push((line, chosen[0]));
                }
                // T-RUST-19BE: el sitio queda registrado con la
                // procedencia que la decisión puso en `site`. Sin
                // contexto (emisiones internas sin sitio) no hay fila.
                if let Some(ctx) = self.site.take() {
                    // T-RUST-19GT (devolución, punto 0): solo los
                    // sitios con la marca del extractor llenan
                    // `import_sites`; la otra condición de
                    // `import_site` conserva su efecto sobre las filas
                    // marcadas de abajo, sin anotar aquí. La arista y
                    // el orden ya se emitieron arriba igual que hoy.
                    if ctx.import_stmt && unambiguous && !metodo_nativo {
                        for &t in chosen {
                            self.es.import_sites.entry(src).or_default().push((
                                t,
                                line,
                                ctx.import_own_read as i64,
                                ctx.import_nested_reads
                                    .iter()
                                    .map(|l| *l as i64)
                                    .collect(),
                            ));
                        }
                    }
                    // 19BE rework: en Rust un constructor de tupla no es
                    // llamada; si todo destino elegido es un tipo, la
                    // arista queda pero la fila no.
                    let es_ctor_tupla = self.es_rust
                        && !chosen.is_empty()
                        && chosen.iter().all(|&t| self.idx.es_tipo(t));
                    if ctx.record && es_ctor_tupla {
                        self.site_suppressed = true;
                    }
                    // T-RUST-19GB enmienda 2: una referencia que no es
                    // llamada y enlazó en firme deja fila marcada
                    // (`not_call`), con la misma prueba que dejaría una
                    // llamada; `--calls` no la lista. Solo firmes sin
                    // destino nativo: son las que `--orient` lista con
                    // línea real.
                    let marcada = !ctx.record
                        && !ctx.import_site
                        && !ctx.macro_site
                        && unambiguous
                        && !metodo_nativo
                        && !chosen.is_empty();
                    if (ctx.record && !es_ctor_tupla) || marcada {
                        // La fila marcada viaja aparte en el grafo
                        // (`marked_sites`): `Graph::call_sites` sigue
                        // conteniendo solo llamadas reales.
                        let filas = if marcada {
                            &mut self.es.marked_sites
                        } else {
                            &mut self.es.call_sites
                        };
                        filas.entry(src).or_default().push(CallSiteRow {
                                line,
                                name: ctx.name.clone(),
                                resolution: ctx.resolution.clone(),
                                receiver_type: ctx.receiver_type.clone(),
                                proof: ctx.proof.clone(),
                                // Invariant (19BE rework): a `by-name-only`
                                // row is a weak/distributed resolution, never
                                // a strong one.
                                strong: unambiguous
                                    && !metodo_nativo
                                    && ctx.resolution != "by-name-only",
                                not_call: marcada,
                                exact_construction: ctx.exact_construction,
                                chosen: chosen.to_vec(),
                                extra: extra.to_vec(),
                            });
                    }
                }
            }
            None => {
                let ctx = self.site.take();
                let rel_id = self.idx.file_sym(rel);
                self.es
                    .module_refs
                    .entry(rel_id)
                    .or_default()
                    .extend(chosen.iter().copied());
                for &t in chosen {
                    *self.es.weights.entry((rel_id, t)).or_insert(0.0) += cuota;
                }
                if !extra.is_empty() {
                    self.es
                        .module_refs
                        .entry(rel_id)
                        .or_default()
                        .extend(extra.iter().copied());
                    for &t in extra {
                        *self.es.weights.entry((rel_id, t)).or_insert(0.0) += cuota_extra;
                    }
                }
                if unambiguous {
                    self.es
                        .strong_module_refs
                        .entry(rel_id)
                        .or_default()
                        .extend(chosen.iter().copied());
                }
                // T-RUST-19GB enmienda 2: un sitio sin dueño (nivel de
                // módulo) enlazado en firme deja su fila marcada bajo
                // la clave del archivo, con la línea real del sitio;
                // `--calls` busca por símbolo dueño y nunca la lista.
                // En Rust un sitio sin dueño es el propio `use` (los
                // usos reales de nivel superior viven en `static`/
                // `const`, con dueño): ahí no se anota nada y la fila
                // de módulo conserva su línea 0 como hoy. El sitio de
                // la propia sentencia de import (Python) tampoco se
                // anota: la primera línea de uso real no es la del
                // import. En TS, además, solo la llamada real: su
                // sitio de import no se distingue en los hechos de un
                // uso que no es llamada (mismos campos), y citar la
                // línea del import como uso sería falso.
                if let Some(ctx) = ctx {
                    // T-RUST-19GE (A): una invocación real sin dueño
                    // (nivel de módulo) enlazada en firme se guarda
                    // aparte para enlazarla al `__init__` de la clase
                    // llamada; una referencia sin llamada no entra.
                    if ctx.record
                        && !ctx.import_site
                        && !self.es_rust
                        && line > 0
                        && unambiguous
                        && !chosen.is_empty()
                        && ctx.resolution != "by-name-only"
                    {
                        self.es
                            .module_call_sites
                            .entry(rel_id)
                            .or_default()
                            .push(CallSiteRow {
                                line,
                                name: ctx.name.clone(),
                                resolution: ctx.resolution.clone(),
                                receiver_type: ctx.receiver_type.clone(),
                                proof: ctx.proof.clone(),
                                strong: true,
                                not_call: false,
                                exact_construction: ctx.exact_construction,
                                chosen: chosen.to_vec(),
                                extra: extra.to_vec(),
                            });
                    }
                    if !self.es_rust
                        && !ctx.import_site
                        && line > 0
                        && unambiguous
                        && !chosen.is_empty()
                        && (ctx.record || !self.es_ts)
                    {
                        self.es.marked_sites.entry(rel_id).or_default().push(CallSiteRow {
                            line,
                            name: ctx.name.clone(),
                            resolution: ctx.resolution.clone(),
                            receiver_type: ctx.receiver_type.clone(),
                            proof: ctx.proof.clone(),
                            strong: unambiguous && ctx.resolution != "by-name-only",
                            not_call: true,
                            exact_construction: ctx.exact_construction,
                            chosen: chosen.to_vec(),
                            extra: extra.to_vec(),
                        });
                    }
                }
            }
        }
    }

    pub(crate) fn emit_ts_resuelto(
        &mut self,
        rel: &str,
        line: i64,
        fuerza: f64,
        destinos: &[SymId],
    ) {
        if destinos.is_empty() {
            // Sin destinos no hay fila ni contexto que heredar (19BE).
            self.site = None;
            return;
        }
        let cuota = fuerza / destinos.len() as f64;
        let src = self.idx.owner(rel, line);
        let uni = destinos.len() == 1;
        self.emit_symbol_edges(
            src,
            rel,
            line,
            destinos,
            &[],
            cuota,
            cuota,
            uni,
            false,
        );
    }
}