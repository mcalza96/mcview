//! Candado de entorno para tests: `std::env` es del proceso entero y los
//! tests de un mismo binario corren en paralelo, así que todo test que lea o
//! escriba una variable de entorno lo hace mientras sostiene este candado.
//!
//! Antes cada módulo traía el suyo (o ninguno) y dos tests que tocaban la
//! misma variable se pisaban: `timings` fallaba de forma intermitente en el
//! gate.

use std::sync::{Mutex, MutexGuard};

static ENV_LOCK: Mutex<()> = Mutex::new(());

/// Toma el candado mientras dure el guard. Se recupera de un panic de otro
/// test (`into_inner`) para no propagarlo como candado envenenado.
pub(crate) fn lock() -> MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}
