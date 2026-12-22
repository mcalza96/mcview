//! AUD-17: el censo de ejecución se lee de `.mcview/` y `.salud/`, las
//! carpetas que documenta el README.

mod common;
use common::*;

#[test]
fn el_censo_se_lee_de_las_carpetas_documentadas() {
    for carpeta in [".mcview", ".salud"] {
        let d = Dir(fixture(&format!("censo-{}", &carpeta[1..])));
        write(&d.0, "mcview.toml", "[project]\nroot = \".\"\nlanguage = \"python\"\n");
        write(&d.0, "src/a.py", "def ayuda():\n    return 1\n");
        let muertas = |d: &Dir| json(&d.0, &[])["levels"]["DEAD_CANDIDATE"].clone();
        assert_eq!(muertas(&d)["n"], 1, "{carpeta}");
        assert_eq!(muertas(&d)["runtime_proven"], 0, "{carpeta}: sin censo");

        let fila = "{\"f\":\"/app/src/a.py\",\"q\":\"ayuda\",\"l\":1,\"t\":80}\n";
        write(&d.0, &format!("{carpeta}/liveness-1.jsonl"), fila);
        assert_eq!(muertas(&d)["runtime_proven"], 1, "{carpeta}: con censo");
    }
}
