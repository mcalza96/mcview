//! `check_portability` in Rust (T-RUST-14A): the gate guard that does
//! not import `mcview` — no user-absolute paths anywhere versioned, and
//! `mcview --map` over the fixture gives the same output from a copy of
//! the repo in another directory.
//!
//! The path patterns are built by parts so this very file does not trip
//! its own scan once it is versioned.

use crate::util;
use std::path::{Path, PathBuf};

const FIXTURE_REL: &str = "selfcheck/rust_fixture";

fn patrones() -> [String; 2] {
    [
        "/".to_owned() + "Users" + "/",
        "/".to_owned() + "home" + "/",
    ]
}

fn es_reporte_md(rel: &str) -> bool {
    if !rel.to_lowercase().ends_with(".md") {
        return false;
    }
    rel.replace('\\', "/")
        .split('/')
        .any(|p| p.to_lowercase().contains("report"))
}

fn hallazgos(root: &Path, archivos: &[String]) -> Vec<String> {
    let pats = patrones();
    let pats_b: Vec<Vec<u8>> = pats.iter().map(|p| p.as_bytes().to_vec()).collect();
    let mut out: Vec<String> = Vec::new();
    for rel in archivos {
        if es_reporte_md(rel) {
            continue;
        }
        let ruta = root.join(rel);
        if !ruta.is_file() {
            continue;
        }
        let Ok(datos) = std::fs::read(&ruta) else {
            continue;
        };
        for (patron_b, patron) in pats_b.iter().zip(pats.iter()) {
            let mut desde = 0usize;
            while let Some(idx) = find_subslice(&datos[desde.min(datos.len())..], patron_b)
                .map(|i| i + desde)
            {
                let linea = datos[..idx].iter().filter(|&&b| b == b'\n').count() + 1;
                out.push(format!(
                    "{rel}:{linea}: ruta absoluta de usuario '{patron}' — \
                     un repo público no puede traer rutas de una máquina"
                ));
                desde = idx + 1;
                if desde > datos.len() {
                    break;
                }
            }
        }
    }
    out
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|w| w == needle)
}

fn copia_versionada(root: &Path, destino: &Path) -> Result<Vec<String>, String> {
    let archivos = util::ls_files(root, None)?;
    for rel in &archivos {
        let origen = root.join(rel);
        let copia = destino.join(rel);
        if let Some(parent) = copia.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("no se pudo crear {}: {e}", parent.display()))?;
        }
        let meta = std::fs::symlink_metadata(&origen);
        match meta {
            Ok(m) if m.file_type().is_symlink() => {
                if let Ok(target) = std::fs::read_link(&origen) {
                    #[cfg(unix)]
                    {
                        let _ = std::os::unix::fs::symlink(&target, &copia);
                    }
                    #[cfg(not(unix))]
                    {
                        let _ = target;
                    }
                }
            }
            Ok(_) => {
                if origen.is_file() {
                    std::fs::copy(&origen, &copia)
                        .map_err(|e| format!("no se pudo copiar {rel}: {e}"))?;
                }
            }
            Err(_) => {}
        }
    }
    Ok(archivos)
}

fn binario(root: &Path) -> Result<PathBuf, String> {
    for nombre in ["mcview", "mcview.exe"] {
        let candidato = root.join("target/debug").join(nombre);
        if candidato.is_file() {
            return Ok(candidato);
        }
    }
    let out = std::process::Command::new("cargo")
        .args(["build", "-p", "mcview-cli"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("`cargo build -p mcview-cli` falló: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let detalle_full = if !err.is_empty() { err } else { stdout };
        let detalle = detalle_full.trim().to_owned();
        let chars: Vec<char> = detalle.chars().collect();
        let tail: String = chars[chars.len().saturating_sub(400)..].iter().collect();
        return Err(format!("`cargo build -p mcview-cli` falló: {tail}"));
    }
    for nombre in ["mcview", "mcview.exe"] {
        let candidato = root.join("target/debug").join(nombre);
        if candidato.is_file() {
            return Ok(candidato);
        }
    }
    Err("tras compilar, no apareció target/debug/mcview".to_owned())
}

fn corre(binario: &Path, fixture: &Path) -> (i32, String, String) {
    let config = fixture.join("mcview.toml");
    let out = std::process::Command::new(binario)
        .arg("--config")
        .arg(&config)
        .arg("--map")
        .current_dir(fixture)
        .env_remove("MCVIEW_CONFIG")
        .env_remove("PYTHONPATH")
        .output();
    match out {
        Ok(o) => (
            util::exit_code(o.status),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        ),
        Err(e) => (-1, String::new(), format!("{e}")),
    }
}

fn split_lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

/// Unified diff with 3 lines of context (difflib's shape); the gate only
/// needs Some/None plus a readable detail when this check goes red.
fn unified_diff(a: &str, b: &str, fromfile: &str, tofile: &str) -> String {
    let av = split_lines(a);
    let bv = split_lines(b);
    // LCS lengths over suffixes.
    let (n, m) = (av.len(), bv.len());
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if av[i] == bv[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Op {
        Eq(usize, usize),
        Del(usize),
        Ins(usize),
    }
    let mut ops: Vec<Op> = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if av[i] == bv[j] {
            ops.push(Op::Eq(i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            ops.push(Op::Del(i));
            i += 1;
        } else {
            ops.push(Op::Ins(j));
            j += 1;
        }
    }
    while i < n {
        ops.push(Op::Del(i));
        i += 1;
    }
    while j < m {
        ops.push(Op::Ins(j));
        j += 1;
    }
    // Hunks: change groups with 3 context lines, merged when overlapping.
    let fmt_range = |begin: usize, length: usize| -> String {
        if length == 1 {
            format!("{}", begin + 1)
        } else if length == 0 {
            format!("{}", begin)
        } else {
            format!("{},{}", begin + 1, length)
        }
    };
    let mut out: Vec<String> = Vec::new();
    let mut idx = 0usize;
    let mut first = true;
    while idx < ops.len() {
        // find next change
        let mut start = idx;
        while start < ops.len() && matches!(ops[start], Op::Eq(..)) {
            start += 1;
        }
        if start >= ops.len() {
            break;
        }
        let hunk_start = start.saturating_sub(3);
        // extend while changes are within 3 of the last change
        let mut end = start;
        let mut last_change = start;
        while end < ops.len() {
            if matches!(ops[end], Op::Eq(..)) {
                if end - last_change > 6 {
                    break;
                }
            } else {
                last_change = end;
            }
            end += 1;
        }
        let hunk_end = (last_change + 4).min(ops.len()); // +3 context after
        let _ = end;
        if first {
            out.push(format!("--- {fromfile}"));
            out.push(format!("+++ {tofile}"));
            first = false;
        }
        // ranges
        let mut a_begin = 0usize;
        let mut b_begin = 0usize;
        let mut a_len = 0usize;
        let mut b_len = 0usize;
        let mut seen_a = false;
        let mut seen_b = false;
        for op in &ops[..hunk_start] {
            match op {
                Op::Eq(x, y) => {
                    a_begin = *x + 1;
                    b_begin = *y + 1;
                    seen_a = true;
                    seen_b = true;
                }
                Op::Del(x) => {
                    a_begin = *x + 1;
                    seen_a = true;
                }
                Op::Ins(y) => {
                    b_begin = *y + 1;
                    seen_b = true;
                }
            }
        }
        if !seen_a {
            a_begin = 0;
        }
        if !seen_b {
            b_begin = 0;
        }
        // difflib range begin is index of first line (0-based) fed to fmt.
        let a_start_idx = if hunk_start == 0 {
            0
        } else {
            a_begin.saturating_sub(1)
        };
        let b_start_idx = if hunk_start == 0 {
            0
        } else {
            b_begin.saturating_sub(1)
        };
        for op in &ops[hunk_start..hunk_end] {
            match op {
                Op::Eq(..) => {
                    a_len += 1;
                    b_len += 1;
                }
                Op::Del(_) => a_len += 1,
                Op::Ins(_) => b_len += 1,
            }
        }
        out.push(format!(
            "@@ -{} +{} @@",
            fmt_range(a_start_idx, a_len),
            fmt_range(b_start_idx, b_len)
        ));
        for op in &ops[hunk_start..hunk_end] {
            match op {
                Op::Eq(x, _) => out.push(format!(" {}", av[*x])),
                Op::Del(x) => out.push(format!("-{}", av[*x])),
                Op::Ins(y) => out.push(format!("+{}", bv[*y])),
            }
        }
        idx = hunk_end;
    }
    out.join("\n")
}

fn diferencia(
    original: &(i32, String, String),
    copia: &(i32, String, String),
) -> Option<String> {
    if original == copia {
        return None;
    }
    let mut partes: Vec<String> = Vec::new();
    if original.0 != copia.0 {
        partes.push(format!(
            "código de salida: original {} vs copia {}",
            original.0, copia.0
        ));
    }
    for (label, oi, ci) in [("stdout", 1usize, 1usize), ("stderr", 2usize, 2usize)] {
        let (otext, ctext) = match (oi, ci) {
            (1, 1) => (&original.1, &copia.1),
            _ => (&original.2, &copia.2),
        };
        if otext != ctext {
            let diff = unified_diff(otext, ctext, &format!("original/{label}"), &format!("copia/{label}"));
            let truncated: Vec<&str> = diff.split('\n').take(40).collect();
            partes.push(truncated.join("\n"));
        }
    }
    if partes.is_empty() {
        Some("las salidas difieren".to_owned())
    } else {
        Some(partes.join("\n"))
    }
}

fn candados_inner() -> Result<Vec<String>, String> {
    let mut fallos: Vec<String> = Vec::new();
    let td = util::TempDir::new("mcview-portability-candados")?;
    let base = td.path();
    let pats = patrones();
    std::fs::write(base.join("limpio.txt"), "sin rutas de máquina\n")
        .map_err(|e| format!("no se pudo escribir limpio.txt: {e}"))?;
    std::fs::write(
        base.join("sucio.txt"),
        format!("primera\n{}alguien/suelto.txt\n", pats[0]),
    )
    .map_err(|e| format!("no se pudo escribir sucio.txt: {e}"))?;
    std::fs::create_dir_all(base.join("reports"))
        .map_err(|e| format!("no se pudo crear reports: {e}"))?;
    std::fs::write(
        base.join("reports/nota.md"),
        format!("{}alguien/nota\n", pats[1]),
    )
    .map_err(|e| format!("no se pudo escribir reports/nota.md: {e}"))?;
    std::fs::create_dir_all(base.join("docs"))
        .map_err(|e| format!("no se pudo crear docs: {e}"))?;
    std::fs::write(
        base.join("docs/nota.md"),
        format!("{}alguien/nota\n", pats[1]),
    )
    .map_err(|e| format!("no se pudo escribir docs/nota.md: {e}"))?;

    // 1+2. Offending path red with file:line; report .md exempt; common .md not.
    let hallazgos = hallazgos(
        base,
        &[
            "limpio.txt".to_owned(),
            "sucio.txt".to_owned(),
            "reports/nota.md".to_owned(),
            "docs/nota.md".to_owned(),
        ],
    );
    if !hallazgos.iter().any(|h| h.starts_with("sucio.txt:2:")) {
        fallos.push(format!(
            "candado 1: faltó el hallazgo en la línea 2 de sucio.txt; hallazgos={hallazgos:?}"
        ));
    }
    if hallazgos.iter().any(|h| h.starts_with("reports/nota.md")) {
        fallos.push("candado 2: el .md de reporte debió estar exento".to_owned());
    }
    if !hallazgos.iter().any(|h| h.starts_with("docs/nota.md:1:")) {
        fallos.push(format!(
            "candado 2: el .md común debió dar hallazgo; hallazgos={hallazgos:?}"
        ));
    }
    if hallazgos.iter().any(|h| h.starts_with("limpio.txt")) {
        fallos.push("candado 1: el archivo limpio dio un hallazgo falso".to_owned());
    }

    // 3. The copy comes from the index: tracked travels, loose does not.
    let repo = base.join("repo");
    std::fs::create_dir_all(repo.join("fixture"))
        .map_err(|e| format!("no se pudo crear fixture: {e}"))?;
    std::fs::write(repo.join("fixture/mcview.toml"), "x = 1\n")
        .map_err(|e| format!("no se pudo escribir el fixture: {e}"))?;
    std::fs::write(repo.join("suelto.txt"), "no versionado\n")
        .map_err(|e| format!("no se pudo escribir suelto.txt: {e}"))?;
    util::git_run(&repo, &["init", "-q"])?;
    util::git_run(&repo, &["add", "fixture/mcview.toml"])?;
    let destino = base.join("copia");
    let copiados = copia_versionada(&repo, &destino)?;
    if copiados != ["fixture/mcview.toml"] {
        fallos.push(format!(
            "candado 3: la copia listó {copiados:?}, se esperaba ['fixture/mcview.toml']"
        ));
    }
    if !destino.join("fixture/mcview.toml").is_file() {
        fallos.push("candado 3: el fixture versionado no viajó a la copia".to_owned());
    }
    if destino.join("suelto.txt").exists() {
        fallos.push("candado 3: un archivo no versionado viajó a la copia".to_owned());
    }

    // 4. The comparator detects a text or a code difference, accepts equality.
    let igual = (0, "salida\n".to_owned(), String::new());
    if diferencia(&igual, &igual).is_some() {
        fallos.push("candado 4: salidas idénticas dieron diferencia".to_owned());
    }
    if diferencia(&igual, &(0, "otra salida\n".to_owned(), String::new())).is_none() {
        fallos.push("candado 4: un stdout distinto no dio diferencia".to_owned());
    }
    if diferencia(&igual, &(1, "salida\n".to_owned(), String::new())).is_none() {
        fallos.push("candado 4: un código distinto no dio diferencia".to_owned());
    }
    Ok(fallos)
}

fn candados() -> Vec<String> {
    match candados_inner() {
        Ok(f) => f,
        Err(e) => vec![format!("candados: no se pudieron correr ({e})")],
    }
}

/// `(exit_code, stdout_lines)` — the gate prints the lines when it fails.
pub fn check(root: &Path) -> (i32, Vec<String>) {
    // La raíz absoluta: el gate la pasa como `.`, y con rutas relativas
    // el binario y el `--config` se resolvían distinto según el sistema
    // (con `current_dir` en el fixture, Linux y Mac no encontraban el
    // binario en ninguna de las dos corridas y las daban por iguales;
    // Windows lo encontraba pero no el `--config`).
    let root_abs = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    let root = root_abs.as_path();
    let mut fallos: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for f in candados() {
        lines.push(format!("  ✗ candado: {f}"));
        fallos.push(f);
    }
    let n_candados = fallos.len();
    if !root.join(".git").exists() {
        lines.push(format!(
            "  ✗ {} no es un repo git (sin `.git` no hay índice versionado que escanear); este check corre solo en el repo.",
            root.display()
        ));
        return (2, lines);
    }
    let archivos = match util::ls_files(root, None) {
        Ok(a) => a,
        Err(e) => {
            lines.push(format!("  ✗ {e}"));
            return (2, lines);
        }
    };
    let hallazgos = hallazgos(root, &archivos);
    for h in &hallazgos {
        lines.push(format!("  ✗ {h}"));
    }
    let binario = match binario(root) {
        Ok(b) => b,
        Err(e) => {
            lines.push(format!("  ✗ {e}"));
            return (2, lines);
        }
    };
    let fixture_original = root.join(FIXTURE_REL);
    if !fixture_original.join("mcview.toml").is_file() {
        lines.push(format!(
            "  ✗ falta el fixture {FIXTURE_REL}/mcview.toml"
        ));
        return (2, lines);
    }
    let original = corre(&binario, &fixture_original);
    // Una corrida que ni arranca no es una salida que comparar: dos
    // fallas iguales pasaban por «misma salida» (así quedó vacío este
    // chequeo en Linux y Mac mientras la raíz llegaba relativa).
    if original.0 == -1 {
        lines.push(format!(
            "  ✗ no se pudo ejecutar {}: {}",
            binario.display(),
            original.2.trim()
        ));
        return (2, lines);
    }
    let td = match util::TempDir::new("mcview-portability") {
        Ok(t) => t,
        Err(e) => {
            lines.push(format!(
                "  ✗ la corrida de portabilidad no se pudo completar: {e}"
            ));
            return (2, lines);
        }
    };
    let copia_repo = td.path().join("repo");
    if let Err(e) = copia_versionada(root, &copia_repo) {
        lines.push(format!(
            "  ✗ la corrida de portabilidad no se pudo completar: {e}"
        ));
        return (2, lines);
    }
    let fixture_copia = copia_repo.join(FIXTURE_REL);
    if !fixture_copia.join("mcview.toml").is_file() {
        fallos.push("la copia versionada no trajo el fixture del --map".to_owned());
    } else {
        let corrida = corre(&binario, &fixture_copia);
        if let Some(diferencia) = diferencia(&original, &corrida) {
            fallos.push(format!(
                "el --map desde la copia en otro directorio no dio la misma salida que en el árbol original:\n{diferencia}"
            ));
        }
    }
    if !hallazgos.is_empty() || !fallos.is_empty() {
        // Los fallos de la corrida (copia sin fixture, --map distinto)
        // también se imprimen: antes salían con 1 sin decir por qué.
        for f in &fallos[n_candados..] {
            lines.push(format!("  ✗ {f}"));
        }
        return (1, lines);
    }
    lines.push(format!(
        "  ✓ portabilidad: sin rutas absolutas de usuario en lo versionado ({} archivos, salvo .md de reportes)",
        archivos.len()
    ));
    lines.push(
        "  ✓ portabilidad: --map sobre el fixture dio la misma salida desde una copia del repo en otro directorio"
            .to_owned(),
    );
    (0, lines)
}

#[cfg(test)]
mod tests {
    #[test]
    fn candados_de_portabilidad() {
        let f = super::candados();
        assert!(f.is_empty(), "{f:?}");
    }
}
