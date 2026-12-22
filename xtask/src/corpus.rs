//! Medición del corpus externo de DEAD (T-RUST-18Q, P-18 mejora 6):
//! subcomando `corpus` de xtask.
//!
//! Uso:
//! ```text
//! cargo run -p xtask -- corpus <manifiesto.toml> [--mcview-bin <bin>]
//! cargo run -p xtask -- corpus --manifiesto <manifiesto.toml> [--mcview-bin <bin>]
//! ```
//!
//! El manifiesto (TOML, fuera del repo; ver `scripts/corpus_ejemplo.toml`)
//! lista repos con su commit, sus raíces/exclusiones y las listas esperadas
//! (`dead_reales`, `dead_falsos`, `dup_utiles`). Por cada repo el subcomando
//! trae el árbol a un dir temporal —`fetch --depth 1` de un solo commit para
//! URLs git, copia para árboles locales—, NO compila ni ejecuta el código
//! traído (solo git y el parser estático de mcview lo tocan), corre mcview
//! y reporta: precisión de DEAD (reales hallados / candidatos), recall sobre
//! `dead_reales` y grupos útiles hallados. Sale 0 aunque la precisión sea 0:
//! es medición, no gate. Repo inaccesible ⇒ error claro por stderr y salida
//! distinta de 0, sin métricas.
//!
//! Sin red en los tests: el ejemplo usa `origen_local` y el caso roto una
//! URL `file://` inexistente (falla local inmediata).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

const AYUDA: &str = "\
uso: cargo run -p xtask -- corpus <manifiesto.toml> [--mcview-bin <bin>]\n\
\n\
Mide la precisión de DEAD contra un corpus externo con verdad conocida.\n\
Sale 0 aunque la precisión sea 0 (es medición, no gate); repo inaccesible\n\
da error claro por stderr y salida distinta de 0, sin métricas.\n\
\n\
  <manifiesto.toml> | --manifiesto <ruta>  manifiesto TOML con [[repos]]\n\
  --mcview-bin <bin>  binario mcview (default: $MCVIEW_BIN o `mcview` en PATH)";

/// `num/den` con dos decimales, o `n/a` si no hay denominador.
fn fmt(num: usize, den: usize) -> String {
    if den == 0 {
        return "n/a".to_owned();
    }
    format!("{:.2}", num as f64 / den as f64)
}

fn lista_toml(v: &toml::Value, repo: &str, clave: &str) -> Result<Vec<String>, String> {
    let arr = match v.get(clave) {
        None => return Ok(Vec::new()),
        Some(a) => a.as_array().ok_or_else(|| {
            format!("repo '{repo}': '{clave}' debe ser lista de textos")
        })?,
    };
    let mut out = Vec::with_capacity(arr.len());
    for x in arr {
        match x.as_str() {
            Some(s) => out.push(s.to_owned()),
            None => {
                return Err(format!("repo '{repo}': '{clave}' debe ser lista de textos"));
            }
        }
    }
    Ok(out)
}

fn texto_toml(v: &toml::Value, clave: &str, defecto: &str) -> String {
    v.get(clave)
        .and_then(toml::Value::as_str)
        .unwrap_or(defecto)
        .to_owned()
}

fn arr(xs: &[String]) -> String {
    let partes: Vec<String> = xs.iter().map(|x| format!("\"{x}\"")).collect();
    format!("[{}]", partes.join(", "))
}

/// El `mcview.toml` generado por repo medido: mismas claves que el flujo
/// anterior (`[project]`, `[roots]`, `[modules]`, `[exclude]` opcional).
fn config_toml(nombre: &str, r: &toml::Value) -> Result<String, String> {
    let roots = lista_toml(r, nombre, "roots")?;
    if roots.is_empty() {
        return Err(format!("repo '{nombre}': falta 'roots'"));
    }
    let prod = match r.get("product_roots") {
        None => roots.clone(),
        Some(_) => lista_toml(r, nombre, "product_roots")?,
    };
    let excl = lista_toml(r, nombre, "exclude_dirs")?;
    let lang = texto_toml(r, "language", "rust");
    let mut texto = format!(
        "[project]\nname = \"{nombre}\"\nroot = \".\"\nlanguage = \"{lang}\"\n\n\
         [roots]\ndirs = {dirs}\nproduct_dirs = {prod}\n\n\
         [modules]\nMedicion = {dirs}\n",
        dirs = arr(&roots),
        prod = arr(&prod),
    );
    if !excl.is_empty() {
        texto.push_str(&format!("\n[exclude]\ndirs = {}\n", arr(&excl)));
    }
    Ok(texto)
}

/// Nombres de símbolos en la salida JSON de
/// `mcview --status DEAD_CANDIDATE --json`: un arreglo de filas con `name`.
fn nombres_estado(salida: &serde_json::Value) -> BTreeSet<String> {
    let mut nombres = BTreeSet::new();
    if let Some(filas) = salida.as_array() {
        for f in filas {
            if let Some(n) = f.get("name").and_then(serde_json::Value::as_str) {
                nombres.insert(n.to_owned());
            }
        }
    }
    nombres
}

/// Nombres en grupos de duplicados (`--duplicates --json`): `type12` trae
/// grupos con `symbols`, `type3` trae pares `a`/`b`.
fn nombres_dups(salida: &serde_json::Value) -> BTreeSet<String> {
    let mut nombres = BTreeSet::new();
    if let Some(grupos) = salida.get("type12").and_then(serde_json::Value::as_array) {
        for g in grupos {
            if let Some(sims) = g.get("symbols").and_then(serde_json::Value::as_array) {
                for s in sims {
                    if let Some(n) = s.get("name").and_then(serde_json::Value::as_str) {
                        nombres.insert(n.to_owned());
                    }
                }
            }
        }
    }
    if let Some(pares) = salida.get("type3").and_then(serde_json::Value::as_array) {
        for p in pares {
            for lado in ["a", "b"] {
                if let Some(n) = p
                    .get(lado)
                    .and_then(|v| v.get("name"))
                    .and_then(serde_json::Value::as_str)
                {
                    nombres.insert(n.to_owned());
                }
            }
        }
    }
    nombres
}

fn git_en(tmp: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    Command::new("git")
        .arg("-C")
        .arg(tmp)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("no se pudo lanzar git: {e}"))
}

/// Trae el árbol del repo a `tmp`: copia recursiva para `origen_local`,
/// `init + fetch --depth 1 + checkout` de un solo commit para `repo`
/// (mismo observable que un clon superficial en dir temporal). Nunca
/// compila ni ejecuta el código traído.
fn obtener(nombre: &str, r: &toml::Value, base: &Path, tmp: &Path) -> Result<(), String> {
    let tiene_repo = r.get("repo").is_some();
    let tiene_local = r.get("origen_local").is_some();
    if tiene_repo == tiene_local {
        return Err(format!(
            "repo '{nombre}': da exactamente uno de 'repo' u 'origen_local'"
        ));
    }
    if tiene_local {
        let rel = texto_toml(r, "origen_local", "");
        let src = base.join(&rel);
        if !src.is_dir() {
            return Err(format!("repo '{nombre}': origen_local no existe: {}", src.display()));
        }
        return copiar_arbol(&src, tmp)
            .map_err(|e| format!("repo '{nombre}': no se pudo copiar {rel}: {e}"));
    }
    let repo = texto_toml(r, "repo", "");
    let commit = texto_toml(r, "commit", "HEAD");
    if !git_en(tmp, &["init", "-q"])
        .map(|s| s.status.success())
        .unwrap_or(false)
    {
        return Err(format!("repo '{nombre}': no se pudo iniciar el dir temporal"));
    }
    if !git_en(tmp, &["remote", "add", "origin", &repo])
        .map(|s| s.status.success())
        .unwrap_or(false)
    {
        return Err(format!("no se pudo clonar '{repo}': remote inválido"));
    }
    let traida = git_en(tmp, &["fetch", "--depth", "1", "origin", &commit])?;
    if !traida.status.success() {
        let detalle = String::from_utf8_lossy(&traida.stderr);
        let primera = detalle.lines().next().unwrap_or("").trim();
        let detalle = if primera.is_empty() { "fetch falló" } else { primera };
        return Err(format!("no se pudo clonar '{repo}': {detalle}"));
    }
    if !git_en(tmp, &["checkout", "-q", "--detach", "FETCH_HEAD"])
        .map(|s| s.status.success())
        .unwrap_or(false)
    {
        return Err(format!("no se pudo clonar '{repo}': checkout falló"));
    }
    Ok(())
}

fn copiar_arbol(src: &Path, dst: &Path) -> std::io::Result<()> {
    for entrada in std::fs::read_dir(src)? {
        let entrada = entrada?;
        let destino = dst.join(entrada.file_name());
        let tipo = entrada.file_type()?;
        if tipo.is_dir() {
            std::fs::create_dir_all(&destino)?;
            copiar_arbol(&entrada.path(), &destino)?;
        } else if tipo.is_file() {
            std::fs::copy(entrada.path(), destino)?;
        }
    }
    Ok(())
}

static CONTADOR_TMP: AtomicU64 = AtomicU64::new(0);

/// Dir temporal exclusivo bajo el dir temporal del sistema; se borra con
/// `borrar_tmp`.
fn dir_temporal() -> Result<PathBuf, String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    for _ in 0..100 {
        let n = CONTADOR_TMP.fetch_add(1, Ordering::Relaxed);
        let ruta = std::env::temp_dir().join(format!(
            "corpus-dead-{}-{nanos}-{n}",
            std::process::id()
        ));
        match std::fs::create_dir(&ruta) {
            Ok(()) => return Ok(ruta),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("no se pudo crear {}: {e}", ruta.display())),
        }
    }
    Err("no se pudo crear un dir temporal exclusivo".to_owned())
}

/// Arma el `Command` para el binario de mcview en `tmp`: fija
/// `RAYON_NUM_THREADS` al valor del entorno o al defecto (2) para no
/// saturar la máquina compartida. Un valor explícito siempre manda.
fn comando_mcview(bin: &str, tmp: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(bin);
    cmd.args(args).current_dir(tmp);
    util::aplica_hilos(&mut cmd, "RAYON_NUM_THREADS");
    cmd
}

/// Corre el binario de mcview en `tmp` y devuelve su stdout como JSON.
fn corre_mcview(bin: &str, tmp: &Path, args: &[&str]) -> Result<serde_json::Value, String> {
    let salida = comando_mcview(bin, tmp, args)
        .output()
        .map_err(|e| format!("mcview falló: no se pudo lanzar {bin}: {e}"))?;
    if !salida.status.success() {
        let detalle = String::from_utf8_lossy(&salida.stderr);
        let ultima = detalle.lines().last().unwrap_or("").trim();
        let detalle = if ultima.is_empty() {
            format!("exit {}", salida.status.code().unwrap_or(-1))
        } else {
            ultima.to_owned()
        };
        return Err(format!("mcview falló: {detalle}"));
    }
    let texto = String::from_utf8_lossy(&salida.stdout).into_owned();
    serde_json::from_str(&texto).map_err(|e| format!("mcview devolvió JSON ilegible: {e}"))
}

struct Totales {
    hall: usize,
    cand: usize,
    reales: usize,
}

/// Escribe una línea en `w` sin propagar el error: un lector que se cierra
/// no cambia el resultado de la medición.
fn linea(w: &mut dyn Write, args: std::fmt::Arguments<'_>) {
    let _ = w.write_fmt(args);
    let _ = w.write_all(b"\n");
}

/// Mide un repo: trae el árbol, corre mcview, imprime el bloque del repo
/// y su línea `RESULTADO`. Devuelve lo sumado al `TOTAL`.
fn medir_uno(
    nombre: &str,
    r: &toml::Value,
    base: &Path,
    bin: &str,
    out: &mut dyn Write,
) -> Result<Totales, String> {
    let tmp = dir_temporal()?;
    let res = medir_uno_en(nombre, r, base, bin, &tmp, out);
    let _ = std::fs::remove_dir_all(&tmp);
    res
}

fn medir_uno_en(
    nombre: &str,
    r: &toml::Value,
    base: &Path,
    bin: &str,
    tmp: &Path,
    out: &mut dyn Write,
) -> Result<Totales, String> {
    obtener(nombre, r, base, tmp)?;
    let config = config_toml(nombre, r)?;
    std::fs::write(tmp.join("mcview.toml"), config)
        .map_err(|e| format!("repo '{nombre}': no se pudo escribir mcview.toml: {e}"))?;
    // Solo lectura estática: el árbol traído jamás se compila ni ejecuta.
    let filas = corre_mcview(
        bin,
        tmp,
        &["--config", "mcview.toml", "--status", "DEAD_CANDIDATE", "--json", "--limit", "1000000"],
    )?;
    let candidatos = nombres_estado(&filas);
    let dups = corre_mcview(bin, tmp, &["--config", "mcview.toml", "--duplicates", "--json"])?;
    let en_dup = nombres_dups(&dups);
    let reales = lista_toml(r, nombre, "dead_reales")?;
    let falsos = lista_toml(r, nombre, "dead_falsos")?;
    let utiles = lista_toml(r, nombre, "dup_utiles")?;
    let hall: Vec<&String> = reales.iter().filter(|n| candidatos.contains(*n)).collect();
    let fh: Vec<&String> = falsos.iter().filter(|n| candidatos.contains(*n)).collect();
    let uh: Vec<&String> = utiles.iter().filter(|n| en_dup.contains(*n)).collect();
    let (n, m, g, y) = (candidatos.len(), reales.len(), falsos.len(), utiles.len());
    linea(out, format_args!("repo: {nombre}"));
    linea(out, format_args!("  candidatos: {n}"));
    linea(out, format_args!("  reales: {}/{m}", hall.len()));
    linea(out, format_args!("  precision: {}", fmt(hall.len(), n)));
    linea(out, format_args!("  recall: {}", fmt(hall.len(), m)));
    let extra = if fh.is_empty() {
        String::new()
    } else {
        let xs: Vec<&str> = fh.iter().map(|s| s.as_str()).collect();
        format!(" ({})", xs.join(", "))
    };
    linea(out, format_args!("  falsos_conocidos: {}/{g}{extra}", fh.len()));
    let extra = if uh.is_empty() {
        String::new()
    } else {
        let xs: Vec<&str> = uh.iter().map(|s| s.as_str()).collect();
        format!(" ({})", xs.join(", "))
    };
    linea(out, format_args!("  dup_utiles: {}/{y}{extra}", uh.len()));
    linea(
        out,
        format_args!(
            "RESULTADO {nombre} candidatos={n} reales={}/{m} precision={} recall={} falsos={}/{g} dups={}/{y}",
            hall.len(),
            fmt(hall.len(), n),
            fmt(hall.len(), m),
            fh.len(),
            uh.len(),
        ),
    );
    Ok(Totales { hall: hall.len(), cand: n, reales: m })
}

fn bin_en_path(nombre: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(nombre);
        if es_ejecutable(&cand) {
            return Some(cand.to_string_lossy().into_owned());
        }
    }
    None
}

fn es_ejecutable(ruta: &Path) -> bool {
    if !ruta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(ruta)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Resuelve el binario de mcview: flag > `$MCVIEW_BIN` > `mcview` en PATH.
fn resuelve_bin(flag: Option<&str>) -> Result<String, String> {
    let elegido = flag
        .map(str::to_owned)
        .or_else(|| std::env::var("MCVIEW_BIN").ok().filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "mcview".to_owned());
    if elegido.contains('/') {
        if es_ejecutable(Path::new(&elegido)) {
            return Ok(elegido);
        }
        return Err(format!("error: binario mcview no ejecutable: {elegido}"));
    }
    if let Some(ruta) = bin_en_path(&elegido) {
        return Ok(ruta);
    }
    Err(format!(
        "error: binario mcview no encontrado: {elegido} (MCVIEW_BIN o --mcview-bin)"
    ))
}

/// Punto de entrada del subcomando: `corpus <args>`; devuelve el exit code.
pub fn run(args: &[String]) -> i32 {
    let mut out = std::io::stdout();
    let mut err = std::io::stderr();
    run_io(args, &mut out, &mut err)
}

/// Igual que [`run`] pero sobre writers explícitos: los tests lo llaman en
/// proceso y leen la salida sin lanzar `cargo`.
pub fn run_io(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let mut manifiesto: Option<String> = None;
    let mut bin_flag: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                linea(out, format_args!("{AYUDA}"));
                return 0;
            }
            "--manifiesto" => {
                i += 1;
                if i >= args.len() {
                    linea(err, format_args!("corpus: --manifiesto necesita un valor"));
                    return 2;
                }
                manifiesto = Some(args[i].clone());
            }
            "--mcview-bin" => {
                i += 1;
                if i >= args.len() {
                    linea(err, format_args!("corpus: --mcview-bin necesita un valor"));
                    return 2;
                }
                bin_flag = Some(args[i].clone());
            }
            otro if otro.starts_with("--") => {
                linea(err, format_args!("corpus: argumento no reconocido: {otro}"));
                return 2;
            }
            pos => {
                if manifiesto.is_some() {
                    linea(err, format_args!("corpus: argumento no reconocido: {pos}"));
                    return 2;
                }
                manifiesto = Some(pos.to_owned());
            }
        }
        i += 1;
    }
    let manifiesto = match manifiesto {
        Some(m) => m,
        None => {
            linea(err, format_args!("error: falta --manifiesto <ruta.toml>"));
            return 2;
        }
    };
    if !Path::new(&manifiesto).is_file() {
        linea(err, format_args!("error: manifiesto no encontrado: {manifiesto}"));
        return 2;
    }
    if Command::new("git")
        .arg("--version")
        .output()
        .map(|s| s.status.success())
        .unwrap_or(false)
        == false
    {
        linea(err, format_args!("error: se necesita git"));
        return 2;
    }
    let bin = match resuelve_bin(bin_flag.as_deref()) {
        Ok(b) => b,
        Err(e) => {
            linea(err, format_args!("{e}"));
            return 2;
        }
    };
    let texto = match std::fs::read_to_string(&manifiesto) {
        Ok(t) => t,
        Err(e) => {
            linea(err, format_args!("error: manifiesto ilegible: {manifiesto}: {e}"));
            return 1;
        }
    };
    let datos: toml::Value = match toml::from_str(&texto) {
        Ok(v) => v,
        Err(e) => {
            linea(err, format_args!("error: manifiesto ilegible: {manifiesto}: {e}"));
            return 1;
        }
    };
    let repos = match datos.get("repos").and_then(toml::Value::as_array) {
        Some(rs) if !rs.is_empty() => rs,
        _ => {
            linea(err, format_args!("error: manifiesto sin [[repos]]: nada que medir"));
            return 1;
        }
    };
    let base = Path::new(&manifiesto)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let (mut tot_h, mut tot_n, mut tot_m) = (0, 0, 0);
    for r in repos {
        let nombre = texto_toml(r, "nombre", "?");
        match medir_uno(&nombre, r, &base, &bin, out) {
            Ok(t) => {
                tot_h += t.hall;
                tot_n += t.cand;
                tot_m += t.reales;
            }
            Err(e) => {
                linea(err, format_args!("error: {e}"));
                return 1;
            }
        }
    }
    linea(
        out,
        format_args!("TOTAL precision={} recall={}", fmt(tot_h, tot_n), fmt(tot_h, tot_m)),
    );
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formato_exactos() {
        assert_eq!(fmt(1, 2), "0.50");
        assert_eq!(fmt(1, 1), "1.00");
        assert_eq!(fmt(0, 3), "0.00");
        assert_eq!(fmt(0, 0), "n/a");
        assert_eq!(fmt(2, 3), "0.67");
    }

    #[test]
    fn config_minima_lleva_raices_y_medicion() {
        let r: toml::Value = toml::from_str(
            "nombre = \"x\"\nroots = [\"src/main.rs\"]\n",
        )
        .unwrap();
        let cfg = config_toml("x", &r).unwrap();
        assert!(cfg.contains("[roots]"), "{cfg}");
        assert!(cfg.contains("product_dirs = [\"src/main.rs\"]"), "{cfg}");
        assert!(cfg.contains("Medicion = [\"src/main.rs\"]"), "{cfg}");
        assert!(!cfg.contains("[exclude]"), "{cfg}");
    }

    #[test]
    fn config_sin_roots_falla_claro() {
        let r: toml::Value = toml::from_str("nombre = \"x\"\n").unwrap();
        let err = config_toml("x", &r).unwrap_err();
        assert!(err.contains("falta 'roots'"), "{err}");
    }

    #[test]
    fn nombres_de_estado_y_dups() {
        let estado: serde_json::Value = serde_json::from_str(
            r#"[{"name": "muerta", "kind": "fn"}, {"name": "api_publica", "kind": "fn"}]"#,
        )
        .unwrap();
        let n = nombres_estado(&estado);
        assert_eq!(n, BTreeSet::from(["muerta".to_owned(), "api_publica".to_owned()]));
        let dups: serde_json::Value = serde_json::from_str(
            r#"{"type12": [{"symbols": [{"name": "gemela_a"}, {"name": "gemela_b"}]}], "type3": [{"a": {"name": "casi_a"}, "b": {"name": "casi_b"}}]}"#,
        )
        .unwrap();
        let d = nombres_dups(&dups);
        assert_eq!(
            d,
            BTreeSet::from([
                "gemela_a".to_owned(),
                "gemela_b".to_owned(),
                "casi_a".to_owned(),
                "casi_b".to_owned(),
            ])
        );
    }

    #[test]
    fn manifiesto_ejemplo_tiene_la_verdad_conocida() {
        let ruta = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("scripts")
            .join("corpus_ejemplo.toml");
        let texto = std::fs::read_to_string(&ruta).expect("manifiesto de ejemplo");
        let datos: toml::Value = toml::from_str(&texto).expect("TOML válido");
        let repos = datos.get("repos").and_then(toml::Value::as_array).expect("[[repos]]");
        assert_eq!(repos.len(), 1);
        let r = &repos[0];
        assert_eq!(texto_toml(r, "nombre", "?"), "sintetico");
        assert_eq!(lista_toml(r, "sintetico", "dead_reales").unwrap(), ["muerta"]);
        assert_eq!(lista_toml(r, "sintetico", "dead_falsos").unwrap(), ["api_publica"]);
        assert_eq!(
            lista_toml(r, "sintetico", "dup_utiles").unwrap(),
            ["gemela_a", "gemela_b"]
        );
    }

    #[test]
    fn sin_manifiesto_sale_2() {
        assert_eq!(run(&[]), 2);
    }

    #[test]
    fn manifiesto_inexistente_sale_2() {
        assert_eq!(run(&["--manifiesto".to_owned(), "/no/existe.toml".to_owned()]), 2);
    }

    #[test]
    fn manifiesto_sin_repos_falla_claro() {
        let dir = std::env::temp_dir().join(format!("corpus-vacio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("vacio.toml"), "# sin repos\n").unwrap();
        // Binario falso solo para pasar la resolución (el manifiesto falla antes de usarlo).
        let falso = dir.join("falso-mcview");
        std::fs::write(&falso, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&falso, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let codigo = run(&[
            "--manifiesto".to_owned(),
            dir.join("vacio.toml").to_string_lossy().into_owned(),
            "--mcview-bin".to_owned(),
            falso.to_string_lossy().into_owned(),
        ]);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(codigo, 1);
    }

    fn valor_env(cmd: &Command, nombre: &str) -> Option<String> {
        cmd.get_envs()
            .find(|(k, _)| *k == nombre)
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned())
    }

    #[test]
    fn hijo_sin_rayon_en_entorno_recibe_dos() {
        let _candado = util::candado_env();
        let guardado = std::env::var("RAYON_NUM_THREADS").ok();
        std::env::remove_var("RAYON_NUM_THREADS");
        let cmd = comando_mcview("mcview", Path::new("/tmp"), &["--version"]);
        let (hilos, origen) = util::hilos_hijo("RAYON_NUM_THREADS");
        assert_eq!(valor_env(&cmd, "RAYON_NUM_THREADS").as_deref(), Some("2"));
        assert_eq!((hilos.as_str(), origen), ("2", "por defecto"));
        match guardado {
            Some(v) => std::env::set_var("RAYON_NUM_THREADS", v),
            None => std::env::remove_var("RAYON_NUM_THREADS"),
        }
    }

    #[test]
    fn hijo_con_rayon_en_entorno_respeta_valor() {
        let _candado = util::candado_env();
        let guardado = std::env::var("RAYON_NUM_THREADS").ok();
        std::env::set_var("RAYON_NUM_THREADS", "6");
        let cmd = comando_mcview("mcview", Path::new("/tmp"), &["--version"]);
        let (hilos, origen) = util::hilos_hijo("RAYON_NUM_THREADS");
        assert_eq!(valor_env(&cmd, "RAYON_NUM_THREADS").as_deref(), Some("6"));
        assert_eq!((hilos.as_str(), origen), ("6", "del entorno"));
        match guardado {
            Some(v) => std::env::set_var("RAYON_NUM_THREADS", v),
            None => std::env::remove_var("RAYON_NUM_THREADS"),
        }
    }
}
