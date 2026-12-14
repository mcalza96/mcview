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
//! - La doc se lee del fuente en el CLI (los hechos no llevan docs y
//!   tocar el extract cambiaría goldens): ventana de 10 líneas sobre el
//!   `def`/`fn` más las 5 primeras del cuerpo (docstring de Python,
//!   `///` de Rust).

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

/// Ventana de doc de un símbolo: hasta 10 líneas sobre `line` (1-based)
/// más las 5 primeras del cuerpo (`line..end`). Pura y testeable; el CLI
/// le pasa el fuente ya leído.
pub fn ventana_doc(fuente: &str, line: u32, end: u32) -> String {
    let lineas: Vec<&str> = fuente.lines().collect();
    if lineas.is_empty() || line == 0 {
        return String::new();
    }
    let ini = line.saturating_sub(1) as usize;
    let arriba = ini.saturating_sub(10);
    let cuerpo_fin = (end.max(line)).min(line + 4) as usize;
    let mut out = String::new();
    for l in lineas.iter().skip(arriba).take(ini.saturating_sub(arriba)) {
        out.push_str(&l.to_lowercase());
        out.push('\n');
    }
    for l in lineas
        .iter()
        .skip(ini)
        .take(cuerpo_fin.saturating_sub(line as usize) + 1)
    {
        out.push_str(&l.to_lowercase());
        out.push('\n');
    }
    out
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

/// Statements de un esqueleto transportado: la misma lectura que
/// `duplicates::statement_count` (fila Python `Module([...])` o fila
/// Rust/TS con `|`). Duplicada aquí para no exponerla allá: el conteo es
/// la regla del mínimo, no un detalle de duplicados.
pub fn statement_count(esqueleto: &str) -> usize {
    super::duplicates::statement_count(esqueleto)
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
    fn ventana_doc_cubre_arriba_y_cuerpo() {
        let src = "// c1\n// must validate\nfn f() {\n    todo()\n}\n";
        let v = ventana_doc(src, 3, 5);
        assert!(doc_chequeo(&v), "el /// de arriba entra: {v:?}");
        let src2 = "fn g():\n    \"\"\"refuse bad\"\"\"\n    pass\n";
        let v2 = ventana_doc(src2, 1, 3);
        assert!(doc_chequeo(&v2), "el docstring del cuerpo entra: {v2:?}");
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
