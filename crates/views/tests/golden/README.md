# Goldens de Vistas

Instantáneas de mcview (la salida de Rust), no del oráculo Python retirado.
Se regeneran con `MCVIEW_BLESS=1 cargo test -p mcview-views --test <prueba>`;
todo cambio se revisa en el diff del PR.

Cada `<prueba>_parity.rs` (y `diff_parity.rs`, que usa `golden/diff/`)
consume su archivo de este directorio; `composed/fixture.json` lo usa
`composed_parity`. Los fixtures de entrada (`walkthrough_*.toml`,
`seams/synthetic/`) no se regeneran: son entradas escritas a mano.
