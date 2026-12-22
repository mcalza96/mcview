//! Dos señales que ordenan `DEAD_CANDIDATE` (T-RUST-18O, P-18 §5).
//!
//! No cambian qué es candidato: solo ordenan primero lo ya listado.
//! La detección de candidatos vive en el grafo; aquí solo se clasifica
//! para presentar (`--status DEAD_CANDIDATE`).
//!
//! - [`Senal::Resto`]: el cuerpo normalizado del candidato (esqueleto con
//!   nombres y literales borrados) coincide con el de un símbolo vivo:
//!   probable resto de una refactorización (FreeHand:
//!   `strip_reasoning_items` junto a `Provider.strip_reasoning`).
//! - [`Senal::Chequeo`]: nombre de validación o doc de guarda que nadie
//!   llama: chequeo sin conectar (kiri: `check_user_db`).
//!
//! Reglas de alcance (lo que el ticket no pide se documenta aquí):
//! - El esqueleto es el que ya transportan los hechos; el mínimo de
//!   statements es el mismo de duplicados (`cfg.min_statements`, 4 por
//!   defecto): cuerpos triviales (`return x`) coinciden por azar y no
//!   señalan nada.
//! - Con ambas señales gana [`Senal::Resto`] (la de mayor confianza).
//! - T-RUST-18S afina 'chequeo' con 4 reglas: solo funciones y métodos
//!   ([`es_funcion`], fuera `const`/`static`/tipos); nada de tests
//!   ([`es_test`], nombre `test_*` o archivo de test); el doc solo cuenta
//!   en su primera línea ([`primera_doc`]); el código generado no señala
//!   (18K ya lo aparta de `--status`, el CLI lo salta por cinturón).
//! - La doc se lee del fuente en el CLI (los hechos no llevan docs y
//!   tocar el extract cambiaría goldens).

use crate::duplicates::statement_count;
use std::collections::{BTreeMap, BTreeSet};

/// Una señal de ordenamiento para un candidato ya listado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Senal {
    /// Cuerpo igual al de un símbolo vivo: resto de refactorización.
    Resto,
    /// Nombre o doc de validación: chequeo sin conectar.
    Chequeo,
}

impl Senal {
    /// Valor del campo `señal` en `--status --json`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Senal::Resto => "resto",
            Senal::Chequeo => "chequeo",
        }
    }

    /// Orden: resto (0) antes que chequeo (1) antes que nada (2).
    pub fn rango(&self) -> u8 {
        match self {
            Senal::Resto => 0,
            Senal::Chequeo => 1,
        }
    }
}

/// Prefijos de nombre que marcan un chequeo (P-18 §5, ticket T-RUST-18O).
const PREFIJOS_CHEQUEO: &[&str] = &["check_", "validate_", "verify_", "ensure_", "assert_"];

/// `true` si el nombre huele a validación (`check_algo`, `is_valid_tone`).
/// Minúsculas y con `_`: `checkout` no es `check_` y no señala.
pub fn nombre_chequeo(nombre: &str) -> bool {
    let bajo = nombre.to_lowercase();
    if bajo.contains("is_valid") {
        return true;
    }
    PREFIJOS_CHEQUEO.iter().any(|p| bajo.starts_with(p))
}

/// `true` si el texto trae una palabra de guarda: `must` exacta, o raíz
/// `refus…` / `reject…` (`refuse`, `refuses`, `rejected` valen).
pub fn doc_chequeo(texto: &str) -> bool {
    texto.split(|c: char| !c.is_alphanumeric()).any(|t| {
        let t = t.to_lowercase();
        t == "must" || t.starts_with("refus") || t.starts_with("reject")
    })
}

/// T-RUST-18S regla 1: la señal 'chequeo' es solo para funciones y
/// métodos. El extract de Rust mapea `const_item`/`static_item` a
/// `kind == "type"`, así que quedan fuera por construcción.
pub fn es_funcion(kind: &str) -> bool {
    kind == "function" || kind == "method"
}

/// Directorios de test, para la señal 'chequeo' y para `--init`.
pub const DIRS_TEST: &[&str] = &["tests", "test", "__tests__", "spec", "specs", "e2e"];

/// `true` si la ruta es de un archivo de test por su nombre, según la
/// convención de cada lenguaje. Es la única definición: la usan `--init`,
/// los homónimos y [`es_test`].
/// - Cualquiera: `*.test.*`, `*.spec.*` o bajo `__tests__/`, y `*_test.*`.
/// - Python y Rust, además: `test_*`, `*_tests` y las tres con guion;
///   `conftest.py`.
///
/// Fuera de esos dos lenguajes el prefijo y el guion no dicen nada:
/// `test_x.go` se compila como producto y `speed-test.tsx` es una página.
pub fn es_archivo_de_test(archivo: &str) -> bool {
    if archivo.split('/').any(|s| s == "__tests__") {
        return true;
    }
    let base = archivo.rsplit('/').next().unwrap_or(archivo).to_lowercase();
    if base.contains(".test.") || base.contains(".spec.") {
        return true;
    }
    let (stem, ext) = base.rsplit_once('.').unwrap_or((&base, ""));
    if !matches!(ext, "py" | "pyi" | "rs") {
        return stem.ends_with("_test");
    }
    let stem = stem.replace('-', "_");
    stem.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || base == "conftest.py"
}

/// T-RUST-18S regla 2: `true` si el símbolo es de test, por nombre
/// (`test_*`, como `test_rejects_x`), por directorio o por archivo
/// ([`es_archivo_de_test`]).
pub fn es_test(nombre: &str, archivo: &str) -> bool {
    nombre.to_lowercase().starts_with("test_")
        || archivo.split('/').any(|s| DIRS_TEST.contains(&s))
        || es_archivo_de_test(archivo)
}

/// T-RUST-18S regla 3: primera línea del doc de un símbolo, pura y
/// testeable; el CLI le pasa el fuente ya leído. Solo esa línea cuenta
/// para [`doc_chequeo`]: una guarda en la segunda línea del doc ya no
/// señala. El doc es el bloque de comentarios pegado arriba (`///` de
/// Rust, `#` de Python, hasta 10 líneas, saltando `#[…]`/`@…` pero
/// cortando en código o línea vacía) o, sin bloque arriba, el docstring
/// como primera sentencia del cuerpo (Python `"""…`).
pub fn primera_doc(fuente: &str, line: u32, end: u32) -> String {
    let lineas: Vec<&str> = fuente.lines().collect();
    if lineas.is_empty() || line == 0 {
        return String::new();
    }
    let ini = line.saturating_sub(1) as usize;
    if ini >= lineas.len() {
        return String::new();
    }
    // Bloque pegado arriba: se sube hasta 10 líneas; la primera del doc
    // es la más alta del bloque.
    let mut arriba: Option<&str> = None;
    let mut i = ini;
    let mut vistas = 0usize;
    while i > 0 && vistas < 10 {
        i -= 1;
        vistas += 1;
        let t = lineas[i].trim();
        if es_linea_doc(t) {
            arriba = Some(lineas[i]);
        } else if t.starts_with("#[") || t.starts_with('@') {
            continue;
        } else {
            break;
        }
    }
    // Docstring como primera sentencia del cuerpo (solo si abre string).
    let fin = (end.max(line)).min(line + 4) as usize;
    let mut cuerpo: Option<&str> = None;
    for l in lineas
        .iter()
        .skip(ini + 1)
        .take(fin.saturating_sub(line as usize))
    {
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("\"\"\"")
            || t.starts_with("'''")
            || t.starts_with('"')
            || t.starts_with('\'')
        {
            cuerpo = Some(l);
        }
        break;
    }
    cuerpo.or(arriba).unwrap_or_default().to_owned()
}

/// Una línea de comentario-doc (`///`, `//`, `#`, docstring entre
/// comillas, continuación `*` de bloque).
fn es_linea_doc(t: &str) -> bool {
    t.starts_with("///")
        || t.starts_with("//")
        || t.starts_with('#')
        || t.starts_with("\"\"\"")
        || t.starts_with("'''")
        || t.starts_with('*')
}

/// Candidatos con señal resto: su esqueleto (no vacío, con al menos
/// `min_statements` statements) está en el conjunto de esqueletos vivos.
/// `esqueletos` mapea id → esqueleto crudo; `vivos` son los esqueletos de
/// símbolos fuera de `DEAD_CANDIDATE` (más los probados en runtime).
pub fn resto_ids(
    esqueletos: &BTreeMap<String, String>,
    muertos: &BTreeSet<String>,
    vivos: &BTreeSet<String>,
    min_statements: usize,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for id in muertos {
        let esq = match esqueletos.get(id) {
            Some(e) if !e.is_empty() && statement_count(e) >= min_statements => e,
            _ => continue,
        };
        if vivos.contains(esq) {
            out.insert(id.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombres_de_validacion_senalan() {
        for n in [
            "check_algo",
            "check_user_db",
            "validate_entrada",
            "verify_firma",
            "ensure_dir",
            "assert_invariante",
            "is_valid_tone",
            "is_valid",
        ] {
            assert!(nombre_chequeo(n), "{n} debe señalar");
        }
    }

    #[test]
    fn nombres_comunes_no_senalan() {
        for n in [
            "checkout",
            "checker",
            "verificar",
            "validar",
            "helper",
            "main",
        ] {
            assert!(!nombre_chequeo(n), "{n} no debe señalar");
        }
    }

    #[test]
    fn doc_de_guarda_senala() {
        assert!(doc_chequeo("must be called before start"));
        assert!(doc_chequeo("refuses oversized input"));
        assert!(doc_chequeo("rejected by the guest"));
        assert!(!doc_chequeo("returns the total"));
        assert!(!doc_chequeo("mustache template"));
    }

    #[test]
    fn doc_solo_primera_linea() {
        // Guarda en la primera línea del bloque: señala.
        let src = "// must validate\n// details here\nfn f() {\n    todo()\n}\n";
        assert!(doc_chequeo(&primera_doc(src, 3, 5)), "primera línea cuenta");
        // Guarda solo en la segunda línea: ya no señala (18S regla 3).
        let src2 = "// details here\n// must validate\nfn f() {\n    todo()\n}\n";
        assert!(
            !doc_chequeo(&primera_doc(src2, 3, 5)),
            "segunda línea no cuenta"
        );
        // Docstring de Python en el cuerpo: solo su primera línea.
        let src3 = "def g():\n    \"\"\"refuse bad\"\"\"\n    pass\n";
        assert!(doc_chequeo(&primera_doc(src3, 1, 3)), "docstring cuenta");
        let src4 = "def g():\n    x = 1\n    # must fix\n    return x\n";
        assert!(
            !doc_chequeo(&primera_doc(src4, 1, 4)),
            "código del cuerpo no es doc"
        );
    }

    #[test]
    fn solo_funciones_senalan() {
        assert!(es_funcion("function"));
        assert!(es_funcion("method"));
        for k in ["type", "class", "const", "static", "module"] {
            assert!(!es_funcion(k), "{k} no es función");
        }
    }

    #[test]
    fn tests_no_senalan() {
        assert!(es_test("test_rejects_x", "sub/val.py"));
        assert!(es_test("check_x", "tests/val.py"));
        assert!(es_test("check_x", "sub/val_test.rs"));
        assert!(es_test("check_x", "sub/test_val.py"));
        assert!(es_test("check_x", "sub/val.test.ts"));
        assert!(!es_test("check_x", "sub/val.py"));
        assert!(!es_test("checkout", "sub/val.py"));
    }

    #[test]
    fn archivos_de_test_por_la_convencion_de_cada_lenguaje() {
        for f in [
            "a/test_x.py", "a/x_test.py", "a/x_tests.py", "a/test-x.py", "conftest.py",
            "a/x_test.rs", "a/x_tests.rs", "a/test_x.rs", "a/x_test.go", "a/x_test.ts",
            "a/x.test.ts", "a/x.test.tsx", "a/x.spec.js", "a/X.Test.mjs", "a/__tests__/x.ts",
        ] {
            assert!(es_archivo_de_test(f), "{f}");
        }
        for f in [
            "a/latest.py", "a/contest.py", "a/conftest.ts", "a/spec.ts", "a/testing.rs",
            "a/test_x.go", "a/speed-test.tsx", "a/install-test.js", "a/test-tube.js",
            // El directorio lo juzgan el área y `DIRS_TEST`, no el nombre.
            "tests/a.ts",
        ] {
            assert!(!es_archivo_de_test(f), "{f}");
        }
    }

    #[test]
    fn resto_exige_cuerpo_grande_e_igual() {
        let grande = "Module([Assign(), Assign(), If(), Return()])".to_owned();
        let chico = "Module([Return()])".to_owned();
        let esq: BTreeMap<String, String> = BTreeMap::from([
            ("muerto".into(), grande.clone()),
            ("vivo".into(), grande.clone()),
            ("enano".into(), chico.clone()),
            ("gigante".into(), chico.clone()),
        ]);
        let muertos: BTreeSet<String> = BTreeSet::from(["muerto".into(), "enano".into()]);
        let vivos: BTreeSet<String> = BTreeSet::from([grande, chico]);
        let r = resto_ids(&esq, &muertos, &vivos, 4);
        assert!(r.contains("muerto"), "copia grande de viva: {r:?}");
        assert!(!r.contains("enano"), "cuerpo trivial no señala: {r:?}");
    }
}
