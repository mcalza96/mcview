//! T-RUST-19DE: la tarjeta de 5 líneas «pregunta → comando», UNA sola fuente.
//!
//! Vive en la skill (`skills/mcview/references/card.md`) porque la skill es el
//! manual; el hook de SessionStart, las instrucciones MCP y `--init` la
//! incrustan desde acá, así ninguno guarda su propia copia.

pub(crate) const CARD: &str = include_str!("../../../skills/mcview/references/card.md");
