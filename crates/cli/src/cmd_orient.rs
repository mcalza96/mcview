use super::Ctx;
use super::cmd_common::{json_for_display, ORDEN, config_dir_abs, print_orient_error};
use mcview_views::display::display;
use std::collections::BTreeSet;

/// T-RUST-19GJ: la conclusión sobre usuarios directos, en palabras,
/// armada una sola vez para la terminal y para MCP (`name_mentions.note`).
/// `full_hint` dice cómo pedir el resto en cada salida («full list in
/// --json» en la terminal, «repeat with `full: true`» en MCP). Sin otras
/// menciones, sin archivos sin revisar, sin ambiguos y sin recorte, el
/// texto es el de siempre, palabra por palabra; con recorte nunca dice
/// «listed above», y con menciones o sin revisar nunca dice «complete».
/// T-RUST-19GK: cuando el grafo explica archivos por otra función del
/// mismo nombre, la nota los separa — todos («none left to check»,
/// conservando lo de ambiguos y recorte, nunca «complete») o en mezcla
/// («K … not confirmed as users; another N use a different function»);
/// sin ninguno de otra función, el texto de hoy palabra por palabra.
/// T-RUST-19GT: con funciones que solo importan el símbolo, la nota
/// las nombra al final y no dice «complete» ocultándolas.
pub(crate) fn name_mentions_note(
    m: &mcview_views::orient::NameMentions,
    firm_total: usize,
    firm_shown: usize,
    ambiguous_total: usize,
    ambiguous_shown: usize,
    full_hint: &str,
    import_only: usize,
) -> String {
    let suffix_pruebas = if m.test_total == 0 {
        String::new()
    } else if m.test_total == 1 {
        " (+ 1 test file)".to_owned()
    } else {
        format!(" (+ {} test files)", m.test_total)
    };
    let nombre = display(&m.name);
    let otra = m.other_symbol_total.min(m.product_total);
    let por_revisar = m.product_total - otra;
    // T-RUST-19GT: con import-only la nota los nombra y nunca dice
    // que la lista está completa ocultándolos.
    let con_import = |nota: String| -> String {
        if import_only == 0 {
            return nota;
        }
        let cola = if import_only == 1 {
            format!(
                "; 1 function imports {nombre} inside a function without using it \
                 (import only, not counted)"
            )
        } else {
            format!(
                "; {import_only} functions import {nombre} inside a function without \
                 using it (import only, not counted)"
            )
        };
        if let Some(sin_punto) = nota.strip_suffix('.') {
            format!("{sin_punto}{cola}.")
        } else {
            format!("{nota}{cola}")
        }
    };
    if m.product_total > 0 && otra > 0 && por_revisar == 0 {
        // T-RUST-19GK: todos son de otra función. Nunca «complete»;
        // ambiguos y recorte conservan lo que hoy se dice de ellos.
        let cuantos = if m.unread_files > 0 {
            format!(" ({} file(s) were not checked)", m.unread_files)
        } else {
            String::new()
        };
        let (uno, usa) = if otra == 1 {
            ("file", "uses")
        } else {
            ("files", "use")
        };
        let mut nota = format!(
            "{otra} remaining production {uno} {usa} a different function \
             named {nombre}{cuantos}; none left to check{suffix_pruebas}"
        );
        if ambiguous_total > 0 {
            let (uso, necesitan) = if ambiguous_total == 1 {
                ("use", "needs")
            } else {
                ("uses", "need")
            };
            let firmes = if firm_total > 0 {
                "the firm uses are confirmed"
            } else {
                "there are no firm uses"
            };
            nota.push_str(&format!(
                ": {firmes}, but the {ambiguous_total} ambiguous {uso} \
                 still {necesitan} checking"
            ));
        }
        let mut partes: Vec<String> = Vec::new();
        if firm_shown < firm_total {
            partes.push(format!("{firm_shown} of {firm_total} firm uses"));
        }
        if ambiguous_shown < ambiguous_total {
            partes.push(format!(
                "{ambiguous_shown} of {ambiguous_total} ambiguous uses"
            ));
        }
        if !partes.is_empty() {
            nota.push_str(&format!(
                " Showing {} here; {full_hint}.",
                partes.join(" and ")
            ));
        }
        return con_import(nota);
    }
    if m.product_total > 0 {
        let cuantos = if m.unread_files > 0 {
            format!(" ({} file(s) were not checked)", m.unread_files)
        } else {
            String::new()
        };
        let (uno, escribe) = if por_revisar == 1 {
            ("file", "writes")
        } else {
            ("files", "write")
        };
        if otra > 0 {
            // T-RUST-19GK: mezcla — primero los que hay que revisar.
            let usa = if otra == 1 { "uses" } else { "use" };
            return con_import(format!(
                "{por_revisar} more production {uno} {escribe} {nombre}, not confirmed \
                 as users{cuantos}; another {otra} {usa} a different function with \
                 that name{suffix_pruebas}"
            ));
        }
        return con_import(format!(
            "{total} more production {uno} {escribe} {nombre}, not confirmed \
             as users{cuantos}{suffix_pruebas}",
            total = m.product_total
        ));
    }
    if m.unread_files > 0 {
        return con_import(format!(
            "could not check whether any other production file writes \
             {nombre}: {} file(s) were not checked{suffix_pruebas}",
            m.unread_files
        ));
    }
    if ambiguous_total > 0 {
        let (uso, necesitan) = if ambiguous_total == 1 {
            ("use", "needs")
        } else {
            ("uses", "need")
        };
        let firmes = if firm_total > 0 {
            "the firm uses are confirmed"
        } else {
            "there are no firm uses"
        };
        let mut nota = format!(
            "no other production file writes {nombre}: {firmes}, but the \
             {ambiguous_total} ambiguous {uso} still {necesitan} \
             checking{suffix_pruebas}."
        );
        let mut partes: Vec<String> = Vec::new();
        if firm_shown < firm_total {
            partes.push(format!("{firm_shown} of {firm_total} firm uses"));
        }
        if ambiguous_shown < ambiguous_total {
            partes.push(format!(
                "{ambiguous_shown} of {ambiguous_total} ambiguous uses"
            ));
        }
        if !partes.is_empty() {
            nota.push_str(&format!(
                " Showing {} here; {full_hint}.",
                partes.join(" and ")
            ));
        }
        return con_import(nota);
    }
    if firm_shown < firm_total {
        let base = if import_only == 0 {
            format!(
                "no other production file writes {nombre}: the direct-user list \
                 is complete apart from calls under another name or dynamic \
                 calls{suffix_pruebas}; showing {firm_shown} of {firm_total} \
                 firm uses here — {full_hint}"
            )
        } else {
            format!(
                "no other production file writes {nombre}: the direct-user list \
                 covers every firm use found apart from calls under another name \
                 or dynamic calls{suffix_pruebas}; showing {firm_shown} of \
                 {firm_total} firm uses here — {full_hint}"
            )
        };
        return con_import(base);
    }
    let base = if import_only == 0 {
        format!(
            "no other production file writes {nombre}: the direct users \
             listed above are complete apart from calls under another name \
             or dynamic calls{suffix_pruebas}"
        )
    } else {
        format!(
            "no other production file writes {nombre}: the direct users \
             listed above are every firm use found apart from calls under \
             another name or dynamic calls{suffix_pruebas}"
        )
    };
    con_import(base)
}

/// T-RUST-19GX: ¿(`file`, `line`) es uno de los símbolos del objetivo?
fn es_simbolo_pedido(r: &mcview_views::orient::OrientBrief, file: &str, line: u32) -> bool {
    r.symbol_targets
        .iter()
        .any(|st| st.file == file && st.line == line)
}

/// T-RUST-19GX: la fila de duplicados incluye a un símbolo pedido.
fn duplicado_del_simbolo(
    r: &mcview_views::orient::OrientBrief,
    d: &mcview_views::orient::DuplicateRow,
) -> bool {
    d.where_.iter().any(|w| {
        r.symbol_targets
            .iter()
            .any(|st| *w == format!("{}:{}", st.file, st.line))
    })
}

/// T-RUST-19GX: el grupo homónimo incluye a un símbolo pedido.
fn homonimo_del_simbolo(
    r: &mcview_views::orient::OrientBrief,
    g: &mcview_views::homonyms::HomonymGroup,
) -> bool {
    g.variants
        .iter()
        .flat_map(|v| &v.symbols)
        .any(|s| es_simbolo_pedido(r, &s.file, s.line))
}

/// T-RUST-19GX: la copia entre tipos incluye a un símbolo pedido.
fn cross_del_simbolo(
    r: &mcview_views::orient::OrientBrief,
    c: &mcview_views::homonyms::CrossTypeCopy,
) -> bool {
    es_simbolo_pedido(r, &c.a.file, c.a.line) || es_simbolo_pedido(r, &c.b.file, c.b.line)
}

/// `views/orient.py:print_rows` en el CLI (presentación, T-RUST-07). La
/// composición (`orient`) vive en `mcview-views`; aquí solo el formato.
/// T-RUST-19GX: con símbolo, tras su sección van solo los repetidos que
/// lo incluyen y una línea con los números del archivo; las secciones
/// del archivo se saltan. Lo pedido aparte (`--flow`, `--procedencia`)
/// se imprime fuera de aquí, como siempre.
fn print_orient(r: &mcview_views::orient::OrientBrief) {
    let es_simbolo = !r.symbol_targets.is_empty();
    // T-RUST-19DF: la pregunta más repetida de las lentes, contestada
    // arriba: cuántos archivos usan el objetivo con evidencia firme y
    // cuántos de ellos no son tests.
    if r.users_note.is_empty() {
        println!(
            "firm users: {} ({} in production)",
            r.firm_users, r.firm_users_production
        );
    } else if r.users_note.starts_with("mcview does not follow") {
        // Rust/Go sin definiciones: usuarios no medidos.
        println!("firm users: not measured — {}", r.users_note);
    } else {
        println!(
            "firm users: {} direct ({} in production) — {}",
            r.firm_users, r.firm_users_production, r.users_note
        );
    }
    println!("\n  ORIENTATION — {}   ({})", display(&r.target), r.kind);
    if let Some(seam) = &r.seam {
        if !seam.is_empty() {
            println!("  not a symbol: a RESOURCE. Who touches it:");
            for c in seam {
                println!("    {}/{}  ×{}", display(&c.side), display(&c.kind), c.where_.len());
                for d in c.where_.iter().take(6) {
                    println!("        {}", display(d));
                }
                if c.where_.len() > 6 {
                    println!("        … and {} more", c.where_.len() - 6);
                }
            }
        }
    }
    // T-RUST-19EV: a symbol target starts with the symbol itself — its
    // file and line, its state and who uses it — firm uses first, the
    // same-file ones apart, ambiguous ones counted apart. The sections
    // after this block still describe the file (point 3), and say so.
    if !r.symbol_targets.is_empty() {
        const TOPE_USOS: usize = 8;
        fn uso_linea(u: &mcview_views::orient::SymbolUse) -> String {
            let quien = if u.module_ref {
                "(module-level)".to_owned()
            } else {
                display(&u.symbol)
            };
            let marca = if u.product { "[product]" } else { "[test]" };
            // T-RUST-19EY: uso indirecto por constante, en la misma fila.
            let via = if u.via.is_empty() {
                String::new()
            } else {
                format!(" (via {})", display(&u.via))
            };
            // T-RUST-19GB: el motivo al final, entre paréntesis; el
            // código (`text`) no se muestra en texto.
            let por_que = if u.why.is_empty() {
                String::new()
            } else {
                format!(" ({})", display(&u.why))
            };
            if u.line > 0 {
                format!("← {quien}  {}:{} {marca}{via}{por_que}", display(&u.file), u.line)
            } else {
                format!("← {quien}  {} {marca}{via}{por_que}", display(&u.file))
            }
        }
        for st in &r.symbol_targets {
            println!("\n  ── THE SYMBOL ─────────────────────────────────────────────────");
            println!(
                "    {}  {}  {}",
                display(&st.symbol),
                display(&format!("{}:{}", st.file, st.line)),
                st.state
            );
            let same: Vec<&mcview_views::orient::SymbolUse> =
                st.uses.iter().filter(|u| u.same_file).collect();
            let external: Vec<&mcview_views::orient::SymbolUse> =
                st.uses.iter().filter(|u| !u.same_file).collect();
            // T-RUST-19GY: llamadas firmes al método de una base
            // que pueden despachar a esta redefinición o
            // implementación. No son usos firmes de este símbolo: van
            // después de ellos, y con ellas nunca se dice
            // «nobody uses».
            let imprimir_via = |st: &mcview_views::orient::SymbolTarget| {
                for v in &st.reached_via {
                    let uno = if v.total == 1 { "call" } else { "calls" };
                    let dueno = if v.owner.is_empty() {
                        display(&v.symbol)
                    } else {
                        format!("{}.{}", display(&v.owner), display(&v.symbol))
                    };
                    // T-RUST-19HC: una fábrica no es una base: la
                    // llamada llega solo si devuelve esta clase.
                    if v.factory_return {
                        println!(
                            "    reached through {}() ({}:{}) when it returns this class: {} {uno} can reach it here:",
                            display(&dueno),
                            display(&v.file),
                            v.line,
                            v.total
                        );
                    } else {
                        println!(
                            "    reached through {} ({}:{}): {} {uno} can run this override:",
                            display(&dueno),
                            display(&v.file),
                            v.line,
                            v.total
                        );
                    }
                    for u in v.uses.iter().take(TOPE_USOS) {
                        println!("      {}", uso_linea(u));
                    }
                    if v.uses.len() > TOPE_USOS {
                        println!("      … and {} more", v.uses.len() - TOPE_USOS);
                    }
                }
            };
            if st.uses.is_empty() && st.ambiguous_uses.is_empty() && st.reached_via.is_empty() {
                println!("    firm uses: none — nobody uses this symbol.");
            } else if st.uses.is_empty() && !st.reached_via.is_empty() {
                println!("    firm uses: none written on this class.");
                imprimir_via(st);
            } else if st.uses.is_empty() {
                println!("    firm uses: none — only the ambiguous ones below.");
            } else {
                let extra = if same.is_empty() {
                    String::new()
                } else {
                    format!("; {} of them in the same file, shown apart below", same.len())
                };
                println!(
                    "    firm uses: {} files ({} in production){extra}",
                    st.firm_users, st.firm_users_production
                );
                for u in external.iter().take(TOPE_USOS) {
                    println!("      {}", uso_linea(u));
                }
                if external.len() > TOPE_USOS {
                    println!(
                        "      … and {} more firm uses (full list in --json)",
                        external.len() - TOPE_USOS
                    );
                }
                if !same.is_empty() {
                    println!("    same file:");
                    for u in same.iter().take(TOPE_USOS) {
                        println!("      {}", uso_linea(u));
                    }
                    if same.len() > TOPE_USOS {
                        println!(
                            "      … and {} more same-file uses (full list in --json)",
                            same.len() - TOPE_USOS
                        );
                    }
                }
                // T-RUST-19GY: con usos firmes propios, la sección
                // por la base sale igual, después de ellos.
                if !st.reached_via.is_empty() {
                    imprimir_via(st);
                }
            }
            if !st.ambiguous_uses.is_empty() {
                println!(
                    "    ambiguous ({}): weak evidence only, not counted as firm:",
                    st.ambiguous_uses.len()
                );
                for u in st.ambiguous_uses.iter().take(TOPE_USOS) {
                    println!("      {}", uso_linea(u));
                }
                if st.ambiguous_uses.len() > TOPE_USOS {
                    println!(
                        "      … and {} more ambiguous (full list in --json)",
                        st.ambiguous_uses.len() - TOPE_USOS
                    );
                }
            }
            if !st.linked.is_empty() {
                println!(
                    "    kept alive by its type or trait: {} link(s), not uses (in --json)",
                    st.linked.len()
                );
            }
            // T-RUST-19GT: una línea corta, hasta 3 lugares.
            if !st.import_only.is_empty() {
                let lugares: Vec<String> = st
                    .import_only
                    .iter()
                    .take(3)
                    .map(|u| {
                        format!(
                            "{} {}:{}",
                            display(&u.symbol),
                            display(&u.file),
                            u.line
                        )
                    })
                    .collect();
                let mas = if st.import_only.len() > 3 {
                    format!(" (+{} more)", st.import_only.len() - 3)
                } else {
                    String::new()
                };
                println!("    import only: {}{mas}", lugares.join(", "));
            }
            // T-RUST-19GI: tras los usos, si puede haber usuarios
            // directos que la lista no muestra. Sin archivos sin
            // revisar se afirma la lista completa salvo otro nombre o
            // llamadas dinámicas; con ellos, nunca. T-RUST-19GJ: la
            // frase la arma `name_mentions_note`, la misma de MCP,
            // con lo que de verdad se muestra aquí (tope por grupo).
            if let Some(m) = &st.name_mentions {
                let nota = name_mentions_note(
                    m,
                    st.uses.len(),
                    external.len().min(TOPE_USOS) + same.len().min(TOPE_USOS),
                    st.ambiguous_uses.len(),
                    st.ambiguous_uses.len().min(TOPE_USOS),
                    "full list in --json",
                    st.import_only.len(),
                );
                if m.product_total > 0 {
                    println!("    {nota}:");
                    for f in m.files.iter().take(TOPE_USOS) {
                        // T-RUST-19GK: revisar primero (así viene
                        // ordenada la lista) y marca los de otra función.
                        let otra = if f.other_symbol.is_empty() {
                            String::new()
                        } else {
                            format!(" (different function: {})", display(&f.other_symbol))
                        };
                        println!("      {}:{}{otra}", display(&f.file), f.line);
                    }
                    if m.product_total > TOPE_USOS {
                        println!("      … and {} more", m.product_total - TOPE_USOS);
                    }
                } else {
                    println!("    {nota}");
                }
            }
        }
    }
    if es_simbolo {
        // T-RUST-19GX: los números del archivo en una línea, con cómo
        // verlo entero preguntando por el archivo.
        let comandos: Vec<String> = r
            .files
            .iter()
            .map(|f| format!("mcview --orient {}", display(f)))
            .collect();
        println!(
            "\n  file: {} files · {} symbols · {:.2}% of the project's mass · used by {} files · depends on {} files — {}",
            r.files.len(),
            r.symbols,
            r.mass_pct,
            r.incoming_total,
            r.outgoing_total,
            comandos.join(" · ")
        );
    } else {
        println!(
            "  {} files · {} symbols · {:.2}% of the project's mass\n",
            r.files.len(),
            r.symbols,
            r.mass_pct
        );
        if r.sin_definiciones {
            println!("  this file defines no functions or classes\n");
        }
    }
    if !r.excluded.is_empty() {
        println!(
            "  ⚠ «{}» also names {} definition(s) in external code (external = [...]); left out:",
            display(&r.target),
            r.excluded.len()
        );
        for c in r.excluded.iter().take(8) {
            println!("      {}", display(c));
        }
        if r.excluded.len() > 8 {
            println!("      and {} more", r.excluded.len() - 8);
        }
        println!();
    }
    if r.candidates.len() > 1 {
        println!(
            "  «{}» names {} symbols; each one is chosen by:",
            display(&r.target),
            r.candidates.len()
        );
        for c in r.candidates.iter().take(8) {
            println!("      {}", display(c));
        }
        if r.candidates.len() > 8 {
            println!("      and {} more", r.candidates.len() - 8);
        }
        println!();
    }
    // T-RUST-19GX: con símbolo, las secciones del archivo de abajo no van.
    if !es_simbolo && r.symbols > 0 {
        let mut note = String::new();
        if r.cohesion < mcview_views::orient::COHESION_MINIMA {
            note = if r.transversal_declarado {
                "  ← crosscutting, already declared as such".to_owned()
            } else {
                "  ← below 0.15: not a unit, this is crosscutting infrastructure".to_owned()
            };
        }
        println!("  cohesion {:.2}{note}", r.cohesion);
        println!("  (complete graph; --hierarchy measures it without hubs — not interchangeable)\n");
        println!("  ── TEMPERATURE ────────────────────────────────────────────");
        let mut temp: Vec<(&str, usize)> = Vec::new();
        for k in ORDEN {
            if let Some(n) = r.temperatura.get(k) {
                temp.push((k, *n));
            }
        }
        // Estable sobre ORDEN, igual que Python sobre el orden de `levels`.
        temp.sort_by(|a, b| b.1.cmp(&a.1));
        for (status, n) in temp {
            if n > 0 {
                println!("    {status:22} {n:4}");
            }
        }
        println!(
            "    {:22} {:4}   referenced, but the system does not go through them",
            "cold (mass ~0)",
            r.frios
        );
    }
    if !es_simbolo && !r.calientes.is_empty() {
        println!("\n  ── WHERE IT GOES, INSIDE ──────────────────────────────────");
        for c in &r.calientes {
            println!("    {:6.2}%  {:32} {}", c.mass_pct, display(&c.symbol), display(&c.loc));
        }
    }
    for (etq, key) in [("WHO USES IT", &r.incoming), ("WHAT IT DEPENDS ON", &r.outgoing)] {
        if es_simbolo || key.is_empty() {
            continue;
        }
        let (total, ambiguous) = if etq == "WHO USES IT" {
            (r.incoming_total, r.incoming_ambiguous)
        } else {
            (r.outgoing_total, r.outgoing_ambiguous)
        };
        println!("\n  ── {etq} ── ordered by the mass of the other side ({} of {total}) ──", key.len());
        for f in key {
            println!("    {:6.2}%  {:52} {:6.1} refs", f.mass_pct, display(&f.file), f.refs);
        }
        // T-RUST-19GO (4): los demás usuarios firmes van debajo, solo
        // la ruta (hasta 40 en el campo), y el resto como +N more.
        if etq == "WHO USES IT" && !r.incoming_rest.is_empty() {
            for f in &r.incoming_rest {
                println!("    {}", display(f));
            }
            let omitidos = total.saturating_sub(key.len() + r.incoming_rest.len());
            if omitidos > 0 {
                println!("    +{omitidos} more");
            }
        }
        if ambiguous > 0 {
            println!(
                "    (+{ambiguous} files linked ONLY by an ambiguous name — weak evidence, not listed)"
            );
        }
    }
    if !es_simbolo && !r.public_functions.is_empty() {
        const TOPE: usize = 15;
        let shown = r.public_functions.len().min(TOPE);
        println!(
            "\n  ── PUBLIC FUNCTIONS ── firm callers from outside, by function ({shown} of {}) ──",
            r.public_functions.len()
        );
        for f in r.public_functions.iter().take(TOPE) {
            println!("    {:4}  {:32} {}", f.callers, display(&f.symbol), display(&f.loc));
            for w in &f.first {
                println!("            ← {}", display(w));
            }
        }
    }
    // T-RUST-19GX: con símbolo, solo los repetidos que lo incluyen.
    let duplicados: Vec<&mcview_views::orient::DuplicateRow> = if es_simbolo {
        r.duplicates.iter().filter(|d| duplicado_del_simbolo(r, d)).collect()
    } else {
        r.duplicates.iter().collect()
    };
    if !duplicados.is_empty() {
        println!("\n  ── ALREADY EXISTS ─────────────────────────────────────────");
        for d in duplicados {
            // T-RUST-18K: las filas generadas van al final (las ordena la
            // vista) y se marcan `generado`, sin esconderse.
            let marca = if d.generado { "  [generado]" } else { "" };
            println!(
                "    {:9} ({:.2})  ×{}  {}{}",
                d.kind,
                d.jaccard,
                d.where_.len(),
                display(&d.what),
                marca
            );
            for w in &d.where_ {
                println!("                          {}", display(w));
            }
        }
    }
    let homonimos: Vec<&mcview_views::homonyms::HomonymGroup> = if es_simbolo {
        r.homonyms.iter().filter(|g| homonimo_del_simbolo(r, g)).collect()
    } else {
        r.homonyms.iter().collect()
    };
    if !homonimos.is_empty() {
        println!("\n  ── HOMONYMS — same name in 2+ files, grouped by body ──");
        println!("    (caveat: la similitud mide FORMA del esqueleto, no equivalencia: dos copias con similitud baja pueden hacer lo mismo con otro código, y «copias que difieren en…» describe forma, nunca dictamina)");
        for g in homonimos {
            // T-RUST-19P: adapters of one shared third function read
            // as `adaptadores de X`, never as divergentes. T-RUST-19AH:
            // platform variants read as `por plataforma`.
            let marca = if g.divergent {
                "DIVERGED ".to_owned()
            } else if let Some(x) = &g.adapter_of {
                format!("adaptadores de {} ", display(x))
            } else if g.platform.is_some() {
                "por plataforma ".to_owned()
            } else if g.variants.len() > 1 {
                // Issue #163: distinct bodies where one copy calls
                // another (rule 7) are layers, never copies; `identical`
                // is reserved for a single shared body.
                "delegación".to_owned()
            } else {
                "identical".to_owned()
            };
            println!(
                "    {marca}  {}  ×{} copies · {} variant{} · {} files",
                display(&g.name),
                g.copies(),
                g.variants.len(),
                if g.variants.len() == 1 { "" } else { "s" },
                g.files.len(),
            );
            for (i, v) in g.variants.iter().enumerate() {
                if g.variants.len() > 1 {
                    println!("      variant {}:", i + 1);
                }
                for s in &v.symbols {
                    println!("        {}", display(&s.loc()));
                }
            }
            // T-RUST-19AI: el par más cercano y en qué difieren sus
            // copias (forma, nunca un dictamen).
            if let Some(c) = &g.closest {
                println!(
                    "      par más cercano: {} ↔ {} (similitud {:.2})",
                    display(&c.a),
                    display(&c.b),
                    c.similarity
                );
                if c.diffs.is_empty() {
                    println!(
                        "      copias que difieren en (iguales salvo: nada — misma forma)"
                    );
                } else {
                    println!(
                        "      copias que difieren en (iguales salvo: {})",
                        c.diffs.iter().map(|d| display(d)).collect::<Vec<_>>().join("; ")
                    );
                }
            }
        }
    }
    let cross: Vec<&mcview_views::homonyms::CrossTypeCopy> = if es_simbolo {
        r.cross_type.iter().filter(|c| cross_del_simbolo(r, c)).collect()
    } else {
        r.cross_type.iter().collect()
    };
    if !cross.is_empty() {
        println!("\n  ── COPIAS ENTRE TIPOS — mismo nombre en tipos distintos, casi idénticas ──");
        println!("    (caveat: misma medida de forma que los homónimos — describe copias, nunca dictamina; las `impl Trait` y las variantes por plataforma no entran)");
        for c in cross {
            println!(
                "    {}  {} ↔ {}  {} ↔ {} (similitud {:.2})",
                display(&c.name),
                display(&c.owner_a),
                display(&c.owner_b),
                display(&c.a.loc()),
                display(&c.b.loc()),
                c.similarity
            );
            if c.diffs.is_empty() {
                println!("      copias que difieren en (iguales salvo: nada — misma forma)");
            } else {
                println!(
                    "      copias que difieren en (iguales salvo: {})",
                    c.diffs.iter().map(|d| display(d)).collect::<Vec<_>>().join("; ")
                );
            }
        }
    }
    println!();
}

/// Servicios adjuntos al flow (`mcview.py`): (por servicio, compartidos,
/// files_total) — solo cuando hay `[services]` declarado con alcance.
type FlowServices = mcview_index::FlowServices;

/// `views/flow.py:print_rows` en el CLI (presentación, T-RUST-07B). La
/// composición (`flow::trace`) vive en `mcview-views`; aquí solo el formato.
fn print_flow_rows(
    outcome: &mcview_views::flow::FlowOutcome,
    target: &str,
    usan: &[mcview_views::flow::NeighborModule],
    depende: &[mcview_views::flow::NeighborModule],
    serv: Option<&FlowServices>,
) {
    use mcview_views::flow::FlowOutcome;
    let r = match outcome {
        FlowOutcome::Error(e) => {
            println!("\n  ── FLOW ── {}", mcview_views::display_message(e));
            println!();
            return;
        }
        FlowOutcome::Traced(r) => r,
    };
    if let Some((list, compartidos, files_total)) = serv {
        if !list.is_empty() {
            let tot = if *files_total > 0 {
                *files_total
            } else {
                list.iter().map(|(_, n)| *n).max().unwrap_or(0)
            };
            println!("\n  ── WHICH PROCESSES IT RUNS IN ── of the target's {tot} files ──");
            let mut rows: Vec<&(String, usize)> = list.iter().collect();
            rows.sort_by(|a, b| b.1.cmp(&a.1));
            for (s, n) in rows {
                println!("    {:12} {n:4}/{tot}", display(s));
            }
            if list.len() > 1 {
                println!(
                    "    ⚠ {compartidos}/{tot} run in MORE THAN ONE: touching them \
                     forces restarting every process that reaches them"
                );
            }
        }
    }
    if !usan.is_empty() || !depende.is_empty() {
        println!("\n  ── ON THE MAP ── lines of work around it (no tests, no scripts) ──");
        for m in usan.iter().take(5) {
            println!("    {:28} ──{:6.0} refs──▶  ({})", display(&m.module), m.refs, display(target));
        }
        for m in depende.iter().take(5) {
            println!(
                "    {:28} ──{:6.0} refs──▶  {}",
                format!("({})", display(target)),
                m.refs,
                display(&m.module)
            );
        }
    }
    println!(
        "\n  ── HOW YOU GET IN ── {} declared entries of {} symbols on the boundary \
         · {} roots ──",
        r.puertas_declaradas, r.gates_total, r.raices_que_llegan
    );
    for p in &r.gates {
        let mark = if p.declarada { "▶" } else { " " };
        println!("   {mark} {:5.2}%  {:32} {}", p.mass_pct, display(&p.name), display(&p.loc));
    }
    println!("     ▶ = a declared entry point (tool, route, handler). The rest is boundary:");
    println!("       they are called from outside, but that is not how you get in.");
    if !r.steps.is_empty() {
        println!("\n  ── WHERE IT GOES ── nodes ON the path ──");
        for p in &r.steps {
            println!("    {:5.0}%  {:34} {}", 100.0 * p.fraccion, display(&p.name), display(&p.loc));
        }
    }
    if !r.guards.is_empty() {
        println!("\n  ── WHAT IT CROSSES FIRST ── what the path CALLS without being on it ──");
        for p in &r.guards {
            println!("    {:5.0}%  {:34} {}", 100.0 * p.fraccion, display(&p.name), display(&p.loc));
        }
    }
    if !r.ramifica.is_empty() {
        println!("\n  ── WHERE IT DECIDES ── reading these first explains the subsystem ──");
        for p in &r.ramifica {
            println!("    {:3} outputs  {:32} {}", p.outputs, display(&p.name), display(&p.loc));
        }
    }
    if !r.targets.is_empty() {
        println!("\n  ── WHERE IT REACHES ── {} symbols reached ──", r.alcanzados);
        for d in &r.targets {
            let end = if d.terminales > 0 {
                format!(" · {} end there", d.terminales)
            } else {
                String::new()
            };
            println!("    {:6.2}%  {:48} {:3} sym{end}", d.mass_pct, display(&d.file), d.n);
        }
    }
    if !r.camino_ejemplo.is_empty() {
        println!("\n  ── ONE CONCRETE PATH ── the longest, to verify by reading ──");
        println!("    {}", r.camino_ejemplo.iter().map(|c| display(c)).collect::<Vec<_>>().join(" → "));
    }
    println!();
}

/// El dict `flow` de `mcview.py` como JSON: claves del trace, luego
/// `usan`/`depende`/`target` y, si hay servicios, `services`/
/// `compartidos`/`files_total` (en ese orden de inserción, como Python).
/// `crossings` solo está con `--cross`, y completo: los de `outcome` son los
/// del diagrama, sin archivos.
pub(crate) fn flow_json(
    outcome: &mcview_views::flow::FlowOutcome,
    target: &str,
    usan: &[mcview_views::flow::NeighborModule],
    depende: &[mcview_views::flow::NeighborModule],
    serv: Option<&FlowServices>,
    crossings: Option<&mcview_views::seams::Crossings>,
) -> serde_json::Value {
    use mcview_views::flow::FlowOutcome;
    let mut obj = serde_json::Map::new();
    match outcome {
        FlowOutcome::Error(e) => {
            obj.insert("error".to_owned(), serde_json::json!(e));
        }
        FlowOutcome::Traced(r) => {
            let v = serde_json::to_value(r.as_ref()).unwrap();
            if let serde_json::Value::Object(m) = v {
                for (k, val) in m {
                    if k != "crossings" {
                        obj.insert(k, val);
                    }
                }
            }
        }
    }
    obj.insert("usan".to_owned(), serde_json::to_value(usan).unwrap());
    obj.insert("depende".to_owned(), serde_json::to_value(depende).unwrap());
    obj.insert("target".to_owned(), serde_json::json!(target));
    if let Some((list, compartidos, files_total)) = serv {
        let mut services = serde_json::Map::new();
        for (s, n) in list {
            services.insert(s.clone(), serde_json::json!(n));
        }
        obj.insert("services".to_owned(), serde_json::Value::Object(services));
        obj.insert("compartidos".to_owned(), serde_json::json!(compartidos));
        obj.insert("files_total".to_owned(), serde_json::json!(files_total));
    }
    if let Some(cr) = crossings {
        obj.insert(
            "crossings".to_owned(),
            serde_json::to_value(cr).unwrap_or(serde_json::Value::Null),
        );
    }
    serde_json::Value::Object(obj)
}

/// Cuelga los cruces de `--cross` de la ruta: es de donde los lee el diagrama.
fn draw_crossings(
    outcome: &mut mcview_views::flow::FlowOutcome,
    c: &mcview_views::seams::Crossings,
) {
    use mcview_views::flow::{FlowCrossing, FlowCrossings, FlowOutcome};
    let FlowOutcome::Traced(r) = outcome else {
        return;
    };
    let brief = |xs: &[mcview_views::seams::Crossing]| {
        xs.iter()
            .map(|x| FlowCrossing { project: x.project.clone(), literal: x.literal.clone() })
            .collect()
    };
    r.crossings = FlowCrossings { entra: brief(&c.entra), sale: brief(&c.sale) };
}

/// Espejo de `views/seams.py:print_crossings`.
fn print_crossings_rows(c: &mcview_views::seams::Crossings) {
    if c.sale.is_empty() && c.entra.is_empty() {
        return;
    }
    let top = 8usize;
    println!("\n  ── CROSSES INTO ANOTHER PROJECT ── the path does not end at the repo edge ──");
    for x in c.entra.iter().take(top) {
        let lit: String = display(&x.literal.chars().take(44).collect::<String>());
        println!("    ◀ ENTRA  {:5} {lit}", display(&x.kind));
        println!(
            "             {} {}  →  {}",
            display(&x.project),
            display(x.src.first().map(String::as_str).unwrap_or("")),
            display(x.hacia.first().map(String::as_str).unwrap_or(""))
        );
    }
    for x in c.sale.iter().take(top) {
        let lit: String = display(&x.literal.chars().take(44).collect::<String>());
        println!("    ▶ SALE   {:5} {lit}", display(&x.kind));
        println!(
            "             {}  →  {} {}",
            display(x.src.first().map(String::as_str).unwrap_or("")),
            display(&x.project),
            display(x.hacia.first().map(String::as_str).unwrap_or(""))
        );
    }
    let rest = (c.entra.len().saturating_sub(top)) + (c.sale.len().saturating_sub(top));
    if rest > 0 {
        println!("    … and {rest} more crossings");
    }
}

/// Procedencia de los grupos homónimos divergentes en la salida texto
/// (T-RUST-19Q): último commit por grupo y copias atrasadas que conserva
/// cada variante vieja.
fn print_procedencia(
    grupos: &[mcview_views::homonyms::HomonymGroup],
    procs: &[serde_json::Value],
) {
    let n = grupos.iter().filter(|g| g.divergent).count();
    if n == 0 {
        return;
    }
    println!("\n  ── PROCEDENCIA ── el historial explica el cómo, no juzga ──");
    for (g, p) in grupos.iter().zip(procs.iter()) {
        if !g.divergent || p.is_null() {
            continue;
        }
        if let Some(motivo) = p.get("motivo").and_then(|m| m.as_str()) {
            println!("    {}: no disponible: {}", display(&g.name), display(motivo));
            continue;
        }
        if let Some(u) = p.get("ultimo") {
            let archivo = display(u.get("archivo").and_then(|a| a.as_str()).unwrap_or("?"));
            let linea = u.get("linea").and_then(|l| l.as_u64()).unwrap_or(0);
            let commit = display(u.get("commit").and_then(|c| c.as_str()).unwrap_or("?"));
            let fecha = display(u.get("fecha").and_then(|f| f.as_str()).unwrap_or("?"));
            let asunto = display(u.get("asunto").and_then(|a| a.as_str()).unwrap_or(""));
            println!("    {}: último {archivo}:{linea} {commit} ({fecha}) «{asunto}»", display(&g.name));
        }
        if let Some(atras) = p.get("copia_atrasada").and_then(|a| a.as_array()) {
            for a in atras {
                let linea = display(a.get("linea").and_then(|l| l.as_str()).unwrap_or("?"));
                let conserva = display(a.get("conserva").and_then(|c| c.as_str()).unwrap_or("?"));
                println!("      copia atrasada: {conserva} conserva «{linea}»");
            }
        }
    }
}

/// One impact row in text (T-RUST-19EZ, since 0.7.0): who arrives,
/// where, and the next step toward the target, with its distance.
fn impacto_linea(r: &mcview_views::orient::ImpactRow) -> String {
    let quien = if r.module_ref {
        "(module-level)".to_owned()
    } else {
        display(&r.symbol)
    };
    let via = if r.via.is_empty() {
        String::new()
    } else {
        format!(" (via {})", display(&r.via))
    };
    let mismo = if r.same_file { " (same file)" } else { "" };
    let donde = if r.line > 0 {
        format!("{}:{}", display(&r.file), r.line)
    } else {
        display(&r.file)
    };
    // T-RUST-19FC (since 0.7.0): the proof of this step — the real
    // use line and its text, when the row carries one.
    let prueba = if r.uses_text.is_empty() {
        String::new()
    } else if r.uses_line > 0 {
        format!(
            " — {}:{}: \"{}\"",
            display(&r.file),
            r.uses_line,
            display(&r.uses_text)
        )
    } else {
        format!(" — \"{}\"", display(&r.uses_text))
    };
    format!(
        "← {quien}  {donde}{via}{mismo} → uses {} (distance {}){prueba}",
        display(&r.uses),
        r.distance
    )
}

/// The `evidence` block in text (T-RUST-19FC, since 0.7.0): steps
/// followed by class, and the ambiguous uses of the whole chain
/// with the ones already in listed files. Where the doubts that
/// fall outside the list can be looked at stays in `not assured`
/// right below; this line does not repeat it.
fn impacto_evidence_linea(imp: &mcview_views::orient::SymbolImpact) -> String {
    let ev = &imp.evidence;
    let mut partes = format!("{} direct steps", ev.direct_steps);
    if ev.via_steps > 0 {
        partes.push_str(&format!(", {} via module-level constants", ev.via_steps));
    }
    if ev.module_steps > 0 {
        partes.push_str(&format!(", {} module-level", ev.module_steps));
    }
    format!(
        "  evidence: {partes}; {} ambiguous uses ({} in listed files)",
        ev.ambiguous_uses, ev.ambiguous_in_listed_files
    )
}

/// Files reached only through a type that the text output names.
const MAX_TYPE_ONLY: usize = 10;

/// `--orient <file>::<symbol> --impact` in text (T-RUST-19EZ, since
/// 0.7.0): only the symbol header and the chain — product first, the
/// rest apart with its own total, every row (no cap, except for what is
/// reached only through a type), and a
/// `not assured` section only when there is something to warn about.
fn print_impact(
    impacts: &[mcview_views::orient::SymbolImpact],
    scope: Option<&mcview_views::orient::ImpactScope>,
) {
    // T-RUST-19FB (since 0.7.0): the measured scope, once per
    // answer, before any per-symbol chain.
    if let Some(scope) = scope {
        println!("\n  scope: root {}", display(&scope.root));
        if scope.files_by_language.is_empty() {
            println!("    files by language: none");
        } else {
            let por_lenguaje: Vec<String> = scope
                .files_by_language
                .iter()
                .map(|(lang, n)| format!("{lang} {n}"))
                .collect();
            println!("    files by language: {}", por_lenguaje.join(", "));
        }
        // T-RUST-19FS (punto 3): the JavaScript files left unread for
        // exceeding 256 KB are counted next to the per-language files.
        if scope.js_omitted > 0 {
            println!(
                "    JavaScript files not read (> 256 KB): {}",
                scope.js_omitted
            );
        }
        if scope.tests_declared {
            println!("    tests: declared in [areas]");
        } else {
            println!("    tests: {}", display(&scope.note));
        }
    }
    for imp in impacts {
        println!(
            "\n  IMPACT — {}   {}:{}   {}",
            display(&imp.symbol),
            display(&imp.file),
            imp.line,
            imp.state
        );
        // T-RUST-19FB (since 0.7.0): every reached product file,
        // paths only, right after the symbol header.
        if imp.product_files.is_empty() {
            println!("  product files: (none)");
        } else {
            println!("  product files:");
            for f in &imp.product_files {
                println!("    {}", display(f));
            }
        }
        if imp.product.is_empty() && imp.other.is_empty() && imp.type_only.is_none() {
            println!(
                "  no firm uses — nothing reaches this symbol with firm evidence; \
                 that alone does not prove it is safe to delete."
            );
        } else {
            println!("  product: {} files", imp.product_total);
            for r in &imp.product {
                println!("    {}", impacto_linea(r));
            }
            println!("  other: {} files", imp.other_total);
            for r in &imp.other {
                println!("    {}", impacto_linea(r));
            }
        }
        if let Some(t) = &imp.type_only {
            println!(
                "  only through a type: {} product files, {} other — they use the type or \
                 trait, but no use of this function was seen there; check before counting them:",
                t.product_total, t.other_total
            );
            // A widely used type would bury the files that do use the
            // function: the nearest ones here, all of them in `--json`.
            for r in t.product.iter().chain(&t.other).take(MAX_TYPE_ONLY) {
                println!("    {}", impacto_linea(r));
            }
            let resto = (t.product_total + t.other_total).saturating_sub(MAX_TYPE_ONLY);
            if resto > 0 {
                println!("    … and {resto} more files (`--json` lists them)");
            }
        }
        println!("{}", impacto_evidence_linea(imp));
        if imp.ambiguous.is_some() || !imp.module_terminated.is_empty() {
            println!("  not assured:");
            if let Some(dudas) = &imp.ambiguous {
                println!(
                    "    {} ambiguous uses, not followed, in {} files not listed above:",
                    dudas.uses_total, dudas.files_total
                );
                for d in &dudas.files {
                    let quien = if d.symbol.is_empty() {
                        "(module-level)".to_owned()
                    } else {
                        display(&d.symbol)
                    };
                    let donde = if d.line > 0 {
                        format!("{}:{}", display(&d.file), d.line)
                    } else {
                        display(&d.file)
                    };
                    let cuantos =
                        if d.uses > 1 { format!(" ({} uses)", d.uses) } else { String::new() };
                    // T-RUST-19GM: without a recorded site the line
                    // is still the caller's definition; say so, and
                    // never dress it as the use line. `may_use`
                    // names the destination (possibly intermediate)
                    // the doubt may be a use of.
                    let definicion = if d.line_is_definition {
                        " (line is the definition of the caller, not the use)"
                    } else {
                        ""
                    };
                    let may_use = if d.may_use.is_empty() {
                        String::new()
                    } else {
                        format!(" may use {}", display(&d.may_use))
                    };
                    println!("      ? {quien}  {donde}{cuantos}{may_use}{definicion}");
                }
                if dudas.files_total > dudas.files.len() {
                    println!(
                        "      … and {} more files (`--full` lists them)",
                        dudas.files_total - dudas.files.len()
                    );
                }
            }
            for end in &imp.module_terminated {
                let donde = if end.line > 0 {
                    format!("{}:{}", display(&end.file), end.line)
                } else {
                    display(&end.file)
                };
                let importers: Vec<String> =
                    end.importers.iter().map(|f| display(f)).collect();
                let resto = end.importers_total - end.importers.len();
                let mas = if resto > 0 { format!(" … and {resto} more") } else { String::new() };
                println!(
                    "    branch ends at a module-level use in {donde} (uses {}); \
                     {} files not listed above import it: {}{mas}",
                    display(&end.uses),
                    end.importers_total,
                    importers.join(", ")
                );
            }
        }
    }
}

/// `--orient <file>::<symbol> --impact` (T-RUST-19EZ, since 0.7.0):
/// the impact chain alone, in text or JSON, with the same error
/// shapes `--orient` gives (unresolved target exits 2).
fn run_impact(ctx: &mut Ctx) {
    let target = ctx.args.orient.clone().expect("orient target present");
    let as_json = ctx.args.json;
    // T-RUST-19GM: `--full` (the flag `--sequence --all` already
    // reads) lifts the doubtful-files cap here too.
    let resultado = if ctx.args.full {
        ctx.index.impact_full(&target)
    } else {
        ctx.index.impact(&target)
    };
    match resultado {
        Err(mcview_views::orient::OrientError::Resolve {
            error,
            modules,
            coincidencias,
        }) => {
            if as_json {
                let out = serde_json::json!({
                    "error": error,
                    "modules": modules,
                    "coincidencias": coincidencias,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(out)).unwrap()
                );
            } else {
                print_orient_error(&mut std::io::stderr(), &error, &modules, &coincidencias);
            }
            std::process::exit(2);
        }
        Err(mcview_views::orient::OrientError::Message { error }) => {
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(
                        serde_json::json!({"error": error})
                    ))
                    .unwrap()
                );
            } else {
                eprintln!("mcview: {}", mcview_views::display_message(&error));
            }
            std::process::exit(2);
        }
        Ok(impacts) => {
            let scope = ctx.index.impact_scope();
            if as_json {
                let out = serde_json::json!({
                    "target": target,
                    "kind": "symbol",
                    "impact": impacts,
                    "scope": scope,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(out)).unwrap()
                );
            } else {
                print_impact(&impacts, Some(&scope));
            }
        }
    }
}

pub(crate) fn run(ctx: &mut Ctx) {
    let args = &ctx.args;
    let Some(target) = &args.orient else { return };
    if args.impact {
        run_impact(ctx);
        return;
    }
    let index = &mut ctx.index;
    let cfg_path = ctx.cfg_path.clone();
    match index.orient_with(target, !args.no_twins) {
        Err(mcview_views::orient::OrientError::Resolve {
            error,
            modules,
            coincidencias,
        }) => {
            if args.json {
                let out = serde_json::json!({
                    "error": error,
                    "modules": modules,
                    "coincidencias": coincidencias,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(out)).unwrap()
                );
            } else {
                print_orient_error(&mut std::io::stderr(), &error, &modules, &coincidencias);
            }
            // T-RUST-19DD: un target que no resuelve es un error de uso, no
            // un orient vacío: el rc distingue el fallo para quien encadena.
            std::process::exit(2);
        }
        Err(mcview_views::orient::OrientError::Message { error }) => {
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(
                        serde_json::json!({"error": error})
                    ))
                    .unwrap()
                );
            } else {
                println!("\n  {}\n", mcview_views::display_message(&error));
            }
            return;
        }
        Ok(brief) => {
            // T-RUST-19Q (M-656): procedencia histórica opt-in sobre los
            // grupos homónimos divergentes; fuera del camino por defecto
            // por costo (blame/show/grep por variante).
            let t_proc = std::time::Instant::now();
            let proc_por_grupo: Vec<serde_json::Value> = if args.procedencia {
                brief
                    .homonyms
                    .iter()
                    .map(|g| {
                        if g.divergent {
                            let variantes: Vec<(String, u32)> = g
                                .variants
                                .iter()
                                .flat_map(|v| {
                                    v.symbols
                                        .iter()
                                        .map(|s| (s.file.clone(), s.line))
                                })
                                .collect();
                            crate::procedencia::homonimo_procedencia(
                                &ctx.facts_cfg.root,
                                &variantes,
                            )
                        } else {
                            serde_json::Value::Null
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let costo_proc = t_proc.elapsed();
            // --flow: la ruta del target (T-RUST-05C) con vecinos por
            // línea de trabajo y servicios, derivada por el índice;
            // aquí solo se presenta.
            let mut flow_data: Option<mcview_index::FlowData> = if args.flow {
                Some(index.flow_for(&brief))
            } else {
                None
            };
            // --cross: las costuras del target hacia los otros
            // proyectos del workspace (solo con --flow).
            let crossings: Option<mcview_views::seams::Crossings> =
                if args.cross && flow_data.is_some() {
                    let files_set: BTreeSet<String> =
                        brief.files.iter().cloned().collect();
                    Some(index.crossings_for(
                        &files_set,
                        &config_dir_abs(&cfg_path),
                    ))
                } else {
                    None
                };
            if let (Some(cr), Some(fd)) = (&crossings, &mut flow_data) {
                draw_crossings(&mut fd.outcome, cr);
            }
            if args.html {
                if let Some(fd) = &flow_data {
                    // The page names the tool, never the binary's path.
                    let mut comando = "mcview".to_owned();
                    for arg in std::env::args().skip(1) {
                        comando.push(' ');
                        comando.push_str(&arg);
                    }
                    let bf = mcview_views::page::BriefFlow {
                        flow: &fd.outcome,
                        usan: &fd.usan,
                        depende: &fd.depende,
                        crossings: crossings.as_ref(),
                    };
                    println!(
                        "{}",
                        mcview_views::page::render(&brief, Some(bf), &comando)
                    );
                    return;
                }
            }
            if let Some(kind) = &args.mermaid {
                if let Some(fd) = &flow_data {
                    let files_set: BTreeSet<String> =
                        brief.files.iter().cloned().collect();
                    if kind == "map" {
                        println!(
                            "{}",
                            mcview_views::flow::mermaid(
                                &fd.outcome,
                                &brief.target,
                                &fd.usan,
                                &fd.depende,
                                &mcview_views::flow::internal_parts(&files_set, 5),
                            )
                        );
                    } else {
                        println!(
                            "{}",
                            mcview_views::flow::mermaid_sequence(
                                &fd.outcome,
                                &brief.target,
                                9,
                            )
                        );
                    }
                    return;
                }
            }
            if args.json {
                let mut v = serde_json::to_value(&brief).unwrap();
                // The same words MCP gives: `--json` is never trimmed.
                crate::mcp_brief::add_name_mentions_notes(&mut v);
                if let Some(fd) = &flow_data {
                    if let serde_json::Value::Object(obj) = &mut v {
                        obj.insert(
                            "flow".to_owned(),
                            flow_json(
                                &fd.outcome,
                                &brief.target,
                                &fd.usan,
                                &fd.depende,
                                fd.services.as_ref(),
                                crossings.as_ref(),
                            ),
                        );
                    }
                }
                if args.procedencia {
                    if let serde_json::Value::Object(obj) = &mut v {
                        if let Some(serde_json::Value::Array(grupos)) =
                            obj.get_mut("homonyms")
                        {
                            for (g, p) in grupos.iter_mut().zip(proc_por_grupo.iter()) {
                                if !p.is_null() {
                                    if let serde_json::Value::Object(gobj) = g {
                                        gobj.insert("procedencia".to_owned(), p.clone());
                                    }
                                }
                            }
                        }
                    }
                    eprintln!(
                        "  procedencia: {:.1}s sobre {} grupos divergentes",
                        costo_proc.as_secs_f64(),
                        proc_por_grupo.iter().filter(|p| !p.is_null()).count()
                    );
                    eprintln!("  {}", crate::procedencia::AVISO);
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json_for_display(v)).unwrap()
                );
            } else {
                print_orient(&brief);
                if let Some(fd) = &flow_data {
                    print_flow_rows(
                        &fd.outcome,
                        &brief.target,
                        &fd.usan,
                        &fd.depende,
                        fd.services.as_ref(),
                    );
                    if let Some(cr) = &crossings {
                        print_crossings_rows(cr);
                    }
                }
                if args.procedencia {
                    print_procedencia(&brief.homonyms, &proc_por_grupo);
                    println!(
                        "  procedencia: {:.1}s sobre {} grupos divergentes",
                        costo_proc.as_secs_f64(),
                        proc_por_grupo.iter().filter(|p| !p.is_null()).count()
                    );
                    println!("  {}", crate::procedencia::AVISO);
                }
            }
            return;
        }
    }
}
