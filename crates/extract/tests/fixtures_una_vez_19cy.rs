//! Candado (c) de T-RUST-19CY: el helper de fixtures compartidas analiza
//! una fixture una sola vez por corrida. Dos llamadas sobre la misma
//! fixture: la segunda sale del resultado ya guardado y no reescribe el
//! pack.

mod common;
use common::*;

#[test]
fn dos_llamadas_sobre_la_misma_fixture_analizan_una_sola_vez() {
    // Fixture propia (nadie más la toca): el pack empieza frío y la
    // medición del candado no depende de otros tests ni de corridas viejas.
    let rel = "src/candado_19cy.rs";
    let src = "pub fn alfa() -> i32 { 1 }\n";
    let pack = fixture_pack(rel, src);
    let _ = std::fs::remove_file(&pack);

    let misses_antes = fixture_misses();
    let primera = hechos_una_vez(rel, src);
    let misses_tras_primera = fixture_misses();
    assert_eq!(
        misses_tras_primera,
        misses_antes + 1,
        "la primera llamada extrae la fixture"
    );
    let mtime_antes = std::fs::metadata(&pack)
        .expect("el pack existe tras la primera")
        .modified()
        .expect("mtime del pack");

    let segunda = hechos_una_vez(rel, src);
    assert_eq!(fixture_misses(), misses_tras_primera, "la segunda no extrae");
    assert_eq!(
        std::fs::metadata(&pack).expect("el pack sigue").modified().expect("mtime"),
        mtime_antes,
        "la segunda no reescribe el pack"
    );
    assert_eq!(primera, segunda, "las dos llamadas dan los mismos hechos");
    assert_eq!(primera.symbols.len(), 1, "los hechos son los de la fuente");
    assert_eq!(primera.symbols[0].name, "alfa");
}
