//! Aviso de caracteres invisibles en los archivos de texto versionados
//! (T-SEG-03): un PR externo se revisa a ojo, y un control de direccion,
//! un ancho cero, una etiqueta Unicode o un control C0 no se ven en el
//! diff. Este control recorre el indice de git y dice archivo, linea y
//! codigo de cada hallazgo. Un binario (con un byte NUL y sin decodificar
//! como UTF-8) no se escanea; un texto con un byte roto, si. Un test que necesite uno de estos caracteres lo escribe con
//! escape (`\u{202e}`), nunca literal: el literal haria fallar este
//! mismo control sobre el archivo de test.
//!
//! Usos legitimos hoy: ninguno. La lista `PERMITIDOS` va por archivo y
//! caracter, con su motivo; si el escaneo del repo encuentra uno
//! legitimo, entra ahi en vez de apagar el control.

use crate::util;
use std::path::Path;

/// `(archivo, codigo, motivo)` permitidos. Vacia a proposito: el
/// escaneo del repo al crear este control no encontro ningun uso
/// legitimo que eximir.
const PERMITIDOS: &[(&str, u32, &str)] = &[];

/// La familia de un caracter invisible, o `None` si es visible o es un
/// control permitido (tabulador, LF, CR). U+FEFF solo cuenta como
/// hallazgo fuera del inicio del archivo: en la posicion 0 es la marca
/// de orden de bytes, no un caracter escondido.
fn familia(c: char, al_inicio: bool) -> Option<&'static str> {
    let codigo = c as u32;
    if (0x202a..=0x202e).contains(&codigo) || (0x2066..=0x2069).contains(&codigo) {
        return Some("control de direccion");
    }
    if matches!(codigo, 0x200b | 0x200c | 0x200d | 0x2060) {
        return Some("ancho cero");
    }
    if codigo == 0xfeff && !al_inicio {
        return Some("ancho cero (marca de orden fuera del inicio)");
    }
    if (0xe0000..=0xe007f).contains(&codigo) {
        return Some("etiqueta Unicode");
    }
    if codigo < 0x20 && !matches!(c, '\t' | '\n' | '\r') {
        return Some("control C0");
    }
    None
}

fn es_permitido(rel: &str, codigo: u32, permitidos: &[(&str, u32, &str)]) -> bool {
    permitidos.iter().any(|(archivo, code, _)| *archivo == rel && *code == codigo)
}

/// Hallazgos de un texto: uno por (linea, codigo), con archivo, linea
/// y codigo en U+XXXX. Sin acentos a proposito en los nombres: el
/// mensaje va a un log.
fn hallazgos_en_texto(rel: &str, texto: &str, permitidos: &[(&str, u32, &str)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut vistos: Vec<(usize, u32)> = Vec::new();
    let mut linea = 1usize;
    for (i, c) in texto.chars().enumerate() {
        if let Some(fam) = familia(c, i == 0) {
            let codigo = c as u32;
            if !es_permitido(rel, codigo, permitidos) && !vistos.contains(&(linea, codigo)) {
                vistos.push((linea, codigo));
                out.push(format!(
                    "{rel}:{linea}: U+{codigo:04X} ({fam}) — caracter invisible; \
                     si un test lo necesita, escribelo con escape (\\u{{…}})"
                ));
            }
        }
        if c == '\n' {
            linea += 1;
        }
    }
    out
}

/// Hallazgos de los bytes de un archivo. Solo se omite un binario: no
/// decodifica como UTF-8 y trae un byte NUL, la misma senal con que git
/// lo muestra como binario en el diff. Un texto con un byte roto se
/// escanea igual: si no, ese byte bastaria para apagar el control.
fn hallazgos_en_bytes(rel: &str, datos: &[u8]) -> Vec<String> {
    match std::str::from_utf8(datos) {
        Ok(texto) => hallazgos_en_texto(rel, texto, PERMITIDOS),
        Err(_) if datos.contains(&0) => Vec::new(),
        Err(_) => hallazgos_en_texto(rel, &String::from_utf8_lossy(datos), PERMITIDOS),
    }
}

fn hallazgos_de_archivo(root: &Path, rel: &str) -> Vec<String> {
    match std::fs::read(root.join(rel)) {
        Ok(datos) => hallazgos_en_bytes(rel, &datos),
        Err(_) => Vec::new(),
    }
}

/// `(exit_code, stdout_lines)` — el gate imprime las lineas cuando falla.
pub fn check(root: &Path) -> (i32, Vec<String>) {
    if !root.join(".git").exists() {
        return (
            2,
            vec![format!(
                "  ✗ {} no es un repo git (sin `.git` no hay indice versionado que escanear); este check corre solo en el repo.",
                root.display()
            )],
        );
    }
    let archivos = match util::ls_files(root, None) {
        Ok(a) => a,
        Err(e) => return (2, vec![format!("  ✗ {e}")]),
    };
    let mut lines: Vec<String> = Vec::new();
    for rel in &archivos {
        let rel_normal = rel.replace('\\', "/");
        for hallazgo in hallazgos_de_archivo(root, &rel_normal) {
            lines.push(format!("  ✗ {hallazgo}"));
        }
    }
    if lines.is_empty() {
        (
            0,
            vec![format!(
                "  ✓ sin caracteres invisibles en los {} archivos versionados",
                archivos.len()
            )],
        )
    } else {
        (1, lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    /// Escribe `contenido` como `rel` bajo `dir` y lo escanea como archivo.
    fn escanea(dir: &Path, rel: &str, contenido: &str) -> Vec<String> {
        let ruta = dir.join(rel);
        std::fs::create_dir_all(ruta.parent().expect("padre")).expect("dirs");
        std::fs::write(&ruta, contenido).expect("escribe");
        hallazgos_de_archivo(dir, rel)
    }

    #[test]
    fn bidi_detectado_en_archivo_con_linea_y_codigo() {
        let td = TempDir::new("mcview-invisibles-bidi").expect("tempdir");
        let hallazgos = escanea(
            td.path(),
            "bidi.txt",
            "hola\u{202e} mundo\nsegunda\u{2066}linea\n",
        );
        assert_eq!(hallazgos.len(), 2, "{hallazgos:?}");
        assert!(hallazgos[0].starts_with("bidi.txt:1: U+202E"), "{hallazgos:?}");
        assert!(hallazgos[1].starts_with("bidi.txt:2: U+2066"), "{hallazgos:?}");
    }

    #[test]
    fn ancho_cero_detectado_en_archivo() {
        let td = TempDir::new("mcview-invisibles-ancho").expect("tempdir");
        let hallazgos = escanea(
            td.path(),
            "ancho.txt",
            "a\u{200b}b\u{200c}c\u{200d}d\u{2060}e\n",
        );
        assert_eq!(hallazgos.len(), 4, "{hallazgos:?}");
        for codigo in ["U+200B", "U+200C", "U+200D", "U+2060"] {
            assert!(
                hallazgos.iter().any(|h| h.contains(codigo)),
                "falta {codigo}: {hallazgos:?}"
            );
        }
    }

    #[test]
    fn etiquetas_unicode_detectadas_en_archivo() {
        let td = TempDir::new("mcview-invisibles-tags").expect("tempdir");
        let hallazgos = escanea(td.path(), "tags.txt", "texto\u{e0067}\u{e007f}fin\n");
        assert_eq!(hallazgos.len(), 2, "{hallazgos:?}");
        assert!(hallazgos[0].contains("U+E0067"), "{hallazgos:?}");
        assert!(hallazgos[1].contains("U+E007F"), "{hallazgos:?}");
    }

    #[test]
    fn controles_c0_detectados_en_archivo() {
        let td = TempDir::new("mcview-invisibles-c0").expect("tempdir");
        let hallazgos = escanea(td.path(), "c0.txt", "a\u{0007}b\u{000b}c\u{001b}d\u{0000}e\n");
        assert_eq!(hallazgos.len(), 4, "{hallazgos:?}");
        for codigo in ["U+0007", "U+000B", "U+001B", "U+0000"] {
            assert!(
                hallazgos.iter().any(|h| h.contains(codigo)),
                "falta {codigo}: {hallazgos:?}"
            );
        }
    }

    #[test]
    fn tabulador_lf_y_cr_pasan() {
        let td = TempDir::new("mcview-invisibles-ws").expect("tempdir");
        let hallazgos = escanea(td.path(), "ws.txt", "a\tb\r\nc\nd\r");
        assert!(hallazgos.is_empty(), "{hallazgos:?}");
    }

    #[test]
    fn feff_al_inicio_pasa_y_en_el_medio_falla() {
        let td = TempDir::new("mcview-invisibles-feff").expect("tempdir");
        assert!(
            escanea(td.path(), "bom.txt", "\u{feff}hola\n").is_empty(),
            "la marca al inicio es orden de bytes"
        );
        let hallazgos = escanea(td.path(), "medio.txt", "hola\u{feff}mundo\n");
        assert_eq!(hallazgos.len(), 1, "{hallazgos:?}");
        assert!(hallazgos[0].contains("U+FEFF"), "{hallazgos:?}");
    }

    #[test]
    fn limpio_con_acentos_enie_emojis_y_otros_alfabetos_pasa() {
        let td = TempDir::new("mcview-invisibles-limpio").expect("tempdir");
        let hallazgos = escanea(
            td.path(),
            "limpio.txt",
            "café, niño, 👍🎉, こんにちは, αβγ, привет, naïve façade — árbol.\n",
        );
        assert!(hallazgos.is_empty(), "{hallazgos:?}");
    }

    #[test]
    fn binario_no_utf8_se_omite() {
        let td = TempDir::new("mcview-invisibles-bin").expect("tempdir");
        let ruta = td.path().join("demo.gz");
        std::fs::write(&ruta, [0x1f, 0x8b, 0x00, 0xff, 0x07]).expect("escribe");
        let hallazgos = hallazgos_de_archivo(td.path(), "demo.gz");
        assert!(hallazgos.is_empty(), "{hallazgos:?}");
    }

    #[test]
    fn un_byte_roto_no_apaga_el_control() {
        let mut datos = b"hola\xff\n".to_vec();
        datos.extend_from_slice("mundo\u{202e}\n".as_bytes());
        let hallazgos = hallazgos_en_bytes("roto.md", &datos);
        assert_eq!(hallazgos.len(), 1, "{hallazgos:?}");
        assert!(hallazgos[0].starts_with("roto.md:2: U+202E"), "{hallazgos:?}");
    }

    #[test]
    fn la_lista_permite_solo_el_archivo_y_el_caracter_nombrados() {
        let permitidos: &[(&str, u32, &str)] =
            &[("fixture.txt", 0x200d, "secuencia de emoji de un fixture")];
        let texto = "a\u{200d}b\u{200b}c\n";
        assert!(
            hallazgos_en_texto("fixture.txt", texto, permitidos)
                .iter()
                .all(|h| !h.contains("U+200D")),
            "el caracter eximido en ese archivo no debe salir"
        );
        assert!(
            hallazgos_en_texto("fixture.txt", texto, permitidos)
                .iter()
                .any(|h| h.contains("U+200B")),
            "otro caracter del mismo archivo sigue saliendo"
        );
        assert!(
            hallazgos_en_texto("otro.txt", texto, permitidos)
                .iter()
                .any(|h| h.contains("U+200D")),
            "el mismo caracter en otro archivo sigue saliendo"
        );
    }

    #[test]
    fn check_marca_un_versionado_sucio_y_acepta_el_limpio() {
        let td = TempDir::new("mcview-invisibles-check").expect("tempdir");
        let root = td.path();
        util::git_run(root, &["init", "-q"]).expect("git init");
        std::fs::write(root.join("sucio.txt"), "hola\u{202e}\n").expect("escribe");
        util::git_run(root, &["add", "sucio.txt"]).expect("git add");
        let (codigo, lines) = check(root);
        assert_eq!(codigo, 1, "{lines:?}");
        assert!(
            lines.iter().any(|l| l.contains("sucio.txt:1: U+202E")),
            "{lines:?}"
        );
        std::fs::write(root.join("sucio.txt"), "hola limpio\n").expect("escribe");
        let (codigo, lines) = check(root);
        assert_eq!(codigo, 0, "{lines:?}");
    }

    #[test]
    fn el_repo_no_trae_caracteres_invisibles() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("xtask cuelga de la raiz")
            .to_path_buf();
        let (codigo, lines) = check(&root);
        assert_eq!(codigo, 0, "{lines:?}");
    }
}
