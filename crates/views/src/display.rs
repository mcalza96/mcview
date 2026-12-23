//! Mostrar texto que viene del repositorio analizado (T-SEG-01).
//!
//! La función única vive en `mcview_facts::display` — el crate raíz del
//! que dependen todos los demás — para que también la usen los avisos a
//! stderr de facts/extract/index, no solo las vistas y la CLI. Este
//! módulo la re-exporta: `crate::display::display` sigue siendo el camino
//! dentro de views. Ver allí la regla completa.

pub use mcview_facts::display::{display, display_json_value, display_message, is_forbidden, DISPLAY_MAX};
