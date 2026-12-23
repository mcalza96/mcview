//! Qué símbolo es «de producto», en una sola definición.
//!
//! La regla nació en `--diff` (T-RUST-19DM, `product_uses`) y `--orient`
//! la necesita para el mismo corte (T-RUST-19DF): un archivo cuenta como
//! usuario de producción solo si alguna referencia firme al objetivo sale
//! de un símbolo de producto. Tenerla dos veces ya produjo dos respuestas
//! distintas a la misma pregunta.
//!
//! Un símbolo es de producto cuando:
//! - su archivo lo es ([`ProjectConfig::is_product`]);
//! - no está bajo `#[test]`/`#[cfg(test)]` (el decorador `test` de los
//!   hechos), que es lo que un archivo `src/` sí puede esconder.

use crate::config::ProjectConfig;
use crate::graph::Symbol;
use std::collections::{BTreeMap, BTreeSet};

/// Símbolos que el extractor marcó con el decorador `test`, por archivo y
/// línea: el conjunto que consulta [`es_producto`] sin asignar en cada
/// búsqueda.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestSymbols {
    por_archivo: BTreeMap<String, BTreeMap<u32, BTreeSet<String>>>,
}

impl TestSymbols {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, file: impl Into<String>, line: u32, name: impl Into<String>) {
        self.por_archivo
            .entry(file.into())
            .or_default()
            .entry(line)
            .or_default()
            .insert(name.into());
    }

    pub fn contains(&self, file: &str, line: u32, name: &str) -> bool {
        self.por_archivo
            .get(file)
            .and_then(|lineas| lineas.get(&line))
            .is_some_and(|nombres| nombres.contains(name))
    }

    pub fn is_empty(&self) -> bool {
        self.por_archivo.is_empty()
    }
}

/// `true` si `s` es un símbolo de producto (ver la nota del módulo).
/// `es_test` responde por el alcance `#[test]`/`#[cfg(test)]` del símbolo;
/// quien no tenga hechos a mano pasa `|_, _, _| false`.
pub fn es_producto(
    cfg: &ProjectConfig,
    s: &Symbol,
    es_test: impl Fn(&str, u32, &str) -> bool,
) -> bool {
    cfg.is_product(&s.file) && !es_test(&s.file, s.line, &s.name)
}
