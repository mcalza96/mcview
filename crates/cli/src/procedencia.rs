//! Procedencia histórica de los hallazgos (T-RUST-19Q, M-656).
//!
//! Puerto a Rust del prototipo del PO (`mcview-gestion/insumos/historia.py`,
//! que NO es código de producto): con el flag `--procedencia`, `--status
//! DEAD_CANDIDATE --json` agrega por fila `procedencia` (el commit que la
//! dejó así: `quedó huérfana` o `nació sin uso`, con hash corto, fecha,
//! asunto y confianza alta solo si tras ese commit quedan ≤ 2 menciones) y
//! `--orient --json` agrega por grupo homónimo divergente su `procedencia`
//! (último commit por variante y `copia atrasada` cuando ese commit quitó
//! en la variante nueva una línea que otra variante aún conserva).
//!
//! Filtros ya aprendidos (de `insumos/historia.md`): se descartan mudanzas
//! (la línea quitada se agrega en otro lado del mismo commit) y líneas
//! comunes (más de 3 apariciones en el repo). Repo shallow o sin git: el
//! campo dice por qué falta, sin fallar (como el aislamiento del 19L).
//! El historial nunca tumba la corrida: todo fallo de git degrada al campo
//! `no disponible`, nunca a un exit distinto de cero.
//!
//! Acceso a git: subproceso aislado (`git -C root …`, solo lectura:
//! `rev-parse`, `log`, `grep`, `blame`, `show`), sin ejecutar nada del repo.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Aviso visible cuando la procedencia está activa: el historial explica
/// el cómo, no juzga.
pub(crate) const AVISO: &str =
    "nota: la procedencia explica cómo se llegó aquí, no si está mal (historia, no veredicto)";

/// Corre git en `root`, solo lectura. `None` si git no existe o falla.
fn git_en(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(root).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Raíz del repositorio que contiene a `root`; `None` si no hay git.
fn toplevel(root: &Path) -> Option<PathBuf> {
    let rel = git_en(root, &["rev-parse", "--show-toplevel"])?;
    if rel.is_empty() {
        return None;
    }
    // Con `-C` git ya devuelve la ruta absoluta del toplevel.
    let p = PathBuf::from(&rel);
    if p.is_absolute() {
        Some(p)
    } else {
        Some(root.join(p))
    }
}

/// `true` si el repo es shallow (historia truncada: `-S`/blame no concluyen).
fn es_shallow(root: &Path) -> bool {
    git_en(root, &["rev-parse", "--is-shallow-repository"])
        .map(|s| s == "true")
        .unwrap_or(false)
}

/// Nombre corto para `-S`/`grep -w`: tras el último `::` y el último `.`,
/// como el prototipo.
pub(crate) fn nombre_corto(nombre: &str) -> &str {
    let tras_doble = nombre.rsplit("::").next().unwrap_or(nombre);
    tras_doble.rsplit('.').next().unwrap_or(tras_doble)
}

/// Menciones de la palabra exacta en una revisión (`rev:path:count` por
/// línea; se suma la última columna). `None` si git falla.
fn menciones(root: &Path, rev: &str, nombre: &str) -> Option<usize> {
    let out = git_en(
        root,
        &[
            "grep",
            "-c",
            "-w",
            "-F",
            nombre,
            rev,
            "--",
            ".",
            ":(exclude)*.lock",
            ":(exclude)*.json",
        ],
    )?;
    let mut total = 0usize;
    for linea in out.lines() {
        if let Some(n) = linea.rsplit(':').next().and_then(|n| n.parse::<usize>().ok()) {
            total += n;
        }
    }
    Some(total)
}

/// `true` si `h` es commit raíz (sin padres): su `h^` no existe y cuenta
/// como 0 menciones antes, no como fallo.
fn es_raiz(root: &Path, h: &str) -> bool {
    git_en(root, &["rev-list", "--parents", "-n", "1", h])
        .map(|s| s.split_whitespace().count() <= 1)
        .unwrap_or(false)
}

/// Un commit con lo que la salida muestra de él: hash corto, fecha, asunto.
fn ficha_commit(hash_completo: &str, fecha: &str, asunto: &str) -> serde_json::Value {
    serde_json::json!({
        "commit": hash_completo.get(..7).unwrap_or(hash_completo),
        "fecha": fecha,
        "asunto": asunto.chars().take(70).collect::<String>(),
    })
}

/// Procedencia de un símbolo muerto: el commit más reciente cuyo cambio de
/// conteo lo dejó así. `root` es la raíz de hechos (dentro del repo git).
pub(crate) fn dead_procedencia(root: &Path, nombre: &str) -> serde_json::Value {
    let Some(_top) = toplevel(root) else {
        return serde_json::json!({
            "clase": "no disponible",
            "motivo": "sin repositorio git: el historial no está disponible",
        });
    };
    if es_shallow(root) {
        return serde_json::json!({
            "clase": "no disponible",
            "motivo": "repo shallow: la historia está truncada y -S no concluye",
        });
    }
    let corto = nombre_corto(nombre);
    if corto.len() < 4 {
        return serde_json::json!({
            "clase": "indeterminada",
            "detalle": "nombre de menos de 4 caracteres: -S no discrimina",
        });
    }
    let Some(log) = git_en(
        root,
        &["log", "-n", "12", "--format=%H|%cs|%s", "-S", corto, "--", "."],
    ) else {
        return serde_json::json!({
            "clase": "no disponible",
            "motivo": "git log -S falló: el historial no está disponible",
        });
    };
    for linea in log.lines() {
        let mut partes = linea.splitn(3, '|');
        let (Some(h), Some(fecha), Some(asunto)) = (partes.next(), partes.next(), partes.next())
        else {
            continue;
        };
        let ahora = menciones(root, h, corto);
        // El padre de un commit raíz no existe: cuenta como 0 menciones
        // (nació sin uso), no como fallo; cualquier otro fallo salta el
        // commit sin inventar.
        let antes = match menciones(root, &format!("{h}^"), corto) {
            Some(n) => Some(n),
            None => es_raiz(root, h).then_some(0),
        };
        let (Some(ahora), Some(antes)) = (ahora, antes) else {
            continue;
        };
        let clase = if antes == 0 {
            "nació sin uso"
        } else if ahora < antes {
            "quedó huérfana"
        } else {
            continue;
        };
        let mut ficha = ficha_commit(h, fecha, asunto);
        ficha["clase"] = serde_json::Value::String(clase.to_owned());
        ficha["confianza"] = serde_json::Value::String(
            if ahora <= 2 { "alta" } else { "media" }.to_owned(),
        );
        return ficha;
    }
    serde_json::json!({
        "clase": "indeterminada",
        "detalle": "más de 12 cambios sin caída de menciones",
    })
}

/// Fin del rango de un símbolo (línea 1-based, inclusiva), puerto de
/// `fin()` del prototipo: en `.py` manda la indentación, en el resto el
/// balance de llaves (tope 400 líneas).
fn fin_rango(contenido: &str, es_py: bool, inicio: u32) -> u32 {
    let lineas: Vec<&str> = contenido.split('\n').collect();
    if es_py {
        let base = lineas
            .get(inicio.saturating_sub(1) as usize)
            .map(|l| l.len() - l.trim_start().len())
            .unwrap_or(0);
        let mut fin = inicio;
        for (i, l) in lineas.iter().enumerate().skip(inicio as usize) {
            if l.trim().is_empty() {
                continue;
            }
            let ind = l.len() - l.trim_start().len();
            if ind <= base && !l.trim_start().starts_with([')', ']', '}']) {
                break;
            }
            fin = (i + 1) as u32;
        }
        return fin.max(inicio);
    }
    let mut prof = 0i32;
    let mut visto = false;
    for (i, l) in lineas
        .iter()
        .enumerate()
        .skip(inicio.saturating_sub(1) as usize)
        .take(400)
    {
        for c in l.chars() {
            if c == '{' {
                prof += 1;
                visto = true;
            } else if c == '}' {
                prof -= 1;
            }
        }
        if visto && prof <= 0 {
            return ((i + 1) as u32).max(inicio);
        }
    }
    inicio
}

/// Último commit que tocó el rango (líneas 1-based, inclusivas) de un
/// archivo relativo a `root`, por `blame --line-porcelain`: gana el máximo
/// `committer-time`, como el prototipo. Devuelve `(epoch, ficha)` para
/// ordenar por instante y no por día.
fn ultimo_commit_rango(
    root: &Path,
    relativo: &str,
    inicio: u32,
    fin: u32,
) -> Option<(i64, serde_json::Value)> {
    let rango = format!("{inicio},{fin}");
    let out = git_en(
        root,
        &["blame", "--line-porcelain", "-L", &rango, "HEAD", "--", relativo],
    )?;
    let mut mejor: Option<(i64, String, String)> = None;
    let mut h = String::new();
    let mut t = 0i64;
    // Candidatos con el máximo tiempo (puede haber empate al segundo):
    // el desempate es topológico, no de orden de blame.
    let mut candidatos: Vec<(i64, String, String)> = Vec::new();
    for linea in out.lines() {
        // Cada bloque abre con `<sha40> <orig> <final> <n>`.
        if linea.len() > 41
            && linea.as_bytes()[40] == b' '
            && linea[..40].chars().all(|c| c.is_ascii_hexdigit())
        {
            h = linea[..40].to_owned();
        } else if let Some(resto) = linea.strip_prefix("committer-time ") {
            t = resto.trim().parse().unwrap_or(0);
        } else if let Some(resto) = linea.strip_prefix("summary ") {
            if h.len() == 40 {
                match mejor.as_ref().map(|(bt, _, _)| *bt) {
                    Some(bt) if t < bt => {}
                    Some(bt) if t == bt => candidatos.push((t, h.clone(), resto.to_owned())),
                    _ => {
                        mejor = Some((t, h.clone(), resto.to_owned()));
                        candidatos.clear();
                        candidatos.push((t, h.clone(), resto.to_owned()));
                    }
                }
            }
        }
    }
    let (t, h, s) = if candidatos.len() > 1 {
        // `rev-list` sale newest-first: entre tiempos iguales gana el
        // primero en la historia del archivo.
        let orden: Vec<String> = git_en(root, &["rev-list", "HEAD", "--", relativo])
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        let pos = |x: &str| orden.iter().position(|o| o == x).unwrap_or(usize::MAX);
        candidatos
            .into_iter()
            .min_by_key(|(_, hh, _)| pos(hh))
            .expect("hay candidatos")
    } else {
        mejor?
    };
    let fecha = git_en(root, &["show", "-s", "--format=%cs", &h]).unwrap_or_default();
    Some((t, ficha_commit(&h, &fecha, &s)))
}

/// Normaliza una línea de diff para comparar (colapsa blancos, recorta),
/// como el prototipo.
fn normaliza(l: &str) -> String {
    l.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Veces que la línea exacta aparece en HEAD (filtro de líneas comunes).
fn rarezas(root: &Path, linea: &str) -> Option<usize> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args(["grep", "-c", "-F", "-e", linea, "HEAD", "--", "."]);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let mut total = 0usize;
    for l in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(n) = l.rsplit(':').next().and_then(|n| n.parse::<usize>().ok()) {
            total += n;
        }
    }
    Some(total)
}

/// Procedencia de un grupo homónimo divergente: el último commit que tocó
/// cada variante y `copia atrasada` cuando ese commit quitó en la variante
/// nueva una línea que otra variante aún conserva (descartando mudanzas y
/// líneas comunes). `variantes` son `(archivo relativo, línea 1-based)` de
/// cada copia, en el orden del grupo.
pub(crate) fn homonimo_procedencia(
    root: &Path,
    variantes: &[(String, u32)],
) -> serde_json::Value {
    let Some(_top) = toplevel(root) else {
        return serde_json::json!({
            "ultimo": null,
            "copia_atrasada": [],
            "motivo": "sin repositorio git: el historial no está disponible",
        });
    };
    if es_shallow(root) {
        return serde_json::json!({
            "ultimo": null,
            "copia_atrasada": [],
            "motivo": "repo shallow: la historia está truncada y blame no concluye",
        });
    }
    // Último commit por copia (rango leído del árbol de trabajo, como el
    // prototipo).
    let mut toques: Vec<(i64, String, u32, serde_json::Value)> = Vec::new();
    for (archivo, linea) in variantes {
        let contenido = std::fs::read_to_string(root.join(archivo)).unwrap_or_default();
        let fin = fin_rango(&contenido, archivo.ends_with(".py"), *linea);
        if let Some((t, b)) = ultimo_commit_rango(root, archivo, *linea, fin) {
            toques.push((t, archivo.clone(), *linea, b));
        }
    }
    if toques.len() < 2 {
        return serde_json::json!({"ultimo": null, "copia_atrasada": []});
    }
    // La copia más nueva primero (el prototipo ordena por committer-time
    // descendente).
    toques.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    let (_, archivo_nuevo, linea_nueva, commit_nuevo) = &toques[0];
    let h = commit_nuevo.get("commit").and_then(|c| c.as_str()).unwrap_or("");
    let diff = git_en(root, &["show", "--format=", "-U0", h, "--", archivo_nuevo]).unwrap_or_default();
    let quitadas: std::collections::BTreeSet<String> = diff
        .lines()
        .filter(|l| l.starts_with('-') && !l.starts_with("---"))
        .map(|l| normaliza(&l[1..]))
        .filter(|l| l.len() >= 18)
        .collect();
    let agregadas: std::collections::BTreeSet<String> = git_en(root, &["show", "--format=", "-U0", h])
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with('+') && !l.starts_with("+++"))
        .map(|l| normaliza(&l[1..]))
        .collect();
    // Mudanzas fuera: la línea quitada que el mismo commit agrega en otro
    // lado no es atraso; líneas comunes fuera: más de 3 apariciones.
    let candidatas: Vec<String> = quitadas
        .difference(&agregadas)
        .filter(|q| rarezas(root, q).is_some_and(|n| n <= 3))
        .cloned()
        .collect();
    let mut atrasada: Vec<serde_json::Value> = Vec::new();
    for q in &candidatas {
        for (_, archivo_viejo, linea_vieja, _) in toques.iter().skip(1) {
            let contenido = std::fs::read_to_string(root.join(archivo_viejo)).unwrap_or_default();
            let fin = fin_rango(&contenido, archivo_viejo.ends_with(".py"), *linea_vieja);
            let cuerpo: std::collections::BTreeSet<String> = contenido
                .lines()
                .skip(linea_vieja.saturating_sub(1) as usize)
                .take(fin.saturating_sub(*linea_vieja).saturating_add(1) as usize)
                .map(normaliza)
                .collect();
            if cuerpo.contains(q) {
                atrasada.push(serde_json::json!({
                    "linea": q.chars().take(60).collect::<String>(),
                    "conserva": format!("{archivo_viejo}:{linea_vieja}"),
                }));
                break;
            }
        }
    }
    let mut ultimo = commit_nuevo.clone();
    ultimo["archivo"] = serde_json::Value::String(archivo_nuevo.clone());
    ultimo["linea"] = serde_json::Value::from(*linea_nueva);
    serde_json::json!({"ultimo": ultimo, "copia_atrasada": atrasada})
}
