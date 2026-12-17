# Goldens de Grafo

Instantáneas de mcview (la salida de Rust), no del oráculo Python retirado.
Se regeneran con `MCVIEW_BLESS=1 cargo test -p mcview-graph --test <prueba>`
(`weave_parity` para `weave.json`; `golden_parity`/`parity`/`helpers_parity`
leen los goldens compartidos de `crates/facts/tests/golden/`); todo cambio se
revisa en el diff del PR.
