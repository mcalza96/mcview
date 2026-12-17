# Goldens de Hechos

Instantáneas de mcview (la salida de Rust), no del oráculo Python retirado.
Se regeneran con `MCVIEW_BLESS=1 cargo test -p mcview-facts --test facts_golden`
(o el `--test` que consuma el archivo); todo cambio se revisa en el diff del PR.
