//! Un solo programa de pruebas para `views` (T-RUST-19ET): cada archivo
//! de `tests/it/` es un modulo del binario `it`, con una sola copia de
//! `common`. Los golden quedan en `tests/golden/`, sin moverse.

// mod comun primero: los modulos lo traen con `use crate::common::*;`.
mod common;
mod build_script_mass_073;

mod atlas_dia03;
mod atlas_parity;
mod blueprint_parity;
mod composed_parity;
mod convencion;
mod diagram_svg;
mod diff_confidence_19dg;
mod diff_lost_product_use;
mod diff_lost_production;
mod diff_parity;
mod diff_zona_19gq;
mod duplicates_espejo;
mod duplicates_list;
mod duplicates_tamano;
mod duplicates_umbral;
mod exclude_dirs_19dt;
mod firm_users_19df;
mod flow_page_dia04;
mod flow_parity;
mod generated_18k;
mod heatmap_parity;
mod homonyms;
mod mcl_poda;
mod new_edges;
mod numeric_parity;
mod orient_callers_19di;
mod orient_consumption_parity;
mod orient_impact_19ez;
mod orient_impact_19fc;
mod orient_impact_19gm;
mod orient_impact_type_only_073;
mod orient_sin_definiciones_19gp;
mod orient_symbol_19ev;
mod page_parity;
mod pagina_dom;
mod puertas_resolutor;
mod render_parity;
mod rust_19bo;
mod seams_parity;
mod sequence_parity;
mod sequence_steps_072;
mod services_route_locks_parity;
mod walkthrough_parity;
