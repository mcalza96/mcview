//! Cara de biblioteca de `xtask` (T-RUST-19CY): la medición del corpus
//! vive aquí para que los tests la llamen en proceso en vez de lanzar
//! `cargo run` anidado (compila un segundo binario y toma otro cargo lock
//! mientras nextest ya compila).
//!
//! El binario (`src/main.rs`) sigue siendo el gate estricto y los
//! subcomandos; consume estos módulos igual que los tests.

pub mod arnes;
pub mod corpus;
pub mod util;
