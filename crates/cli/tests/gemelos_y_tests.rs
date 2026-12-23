//! AUD-18: las reglas de gemelo de `--exists` valen igual en Python y en
//! Rust, `[duplicates] exclude` también rige allí, y lo que es test no
//! forma homónimos lo diga el área, el decorador o el nombre del archivo.
//! Todo se pregunta por la terminal y por el MCP.

mod common;
use common::*;
use serde_json::{json, Value};
use std::path::Path;

const PASOS: [&str; 9] = [
    "cargar_grafo", "podar_ramas", "ordenar_nodos", "emitir_reporte", "sellar_lote",
    "abrir_canal", "cerrar_canal", "medir_carga", "rotar_clave",
];

fn declara(dir: &Path, language: &str, resto: &str) {
    let toml = format!("[project]\nname = \"g\"\nroot = \".\"\nlanguage = \"{language}\"\n{resto}");
    write(dir, "mcview.toml", &toml);
}

/// Dónde dice `--exists` que ya está el candidato; el MCP dice lo mismo.
fn ya_en(dir: &Path, rel: &str, texto: &str) -> Vec<String> {
    write(dir, rel, texto);
    let (rc, out, err) = run(dir, &["--exists", rel, "--json"]);
    std::fs::remove_file(dir.join(rel)).unwrap();
    assert_eq!(rc, 0, "{err}");
    let cli: Value = serde_json::from_str(&out).unwrap();
    let mcp = mcp(dir, "mcview_exists", json!({"content": texto, "path": rel}));
    for campo in ["new", "by_name", "by_shape"] {
        assert_eq!(cli[campo], mcp[campo], "{campo}");
    }
    let mut lugares: Vec<String> = ["by_name", "by_shape"]
        .iter()
        .flat_map(|c| cli[*c].as_array().unwrap())
        .map(|m| m["already_in"].as_str().unwrap().to_owned())
        .collect();
    lugares.sort();
    lugares
}

/// Los nombres homónimos que `--orient` da para un archivo; el MCP, igual.
fn homonimos(dir: &Path, archivo: &str) -> Vec<String> {
    let cli = json(dir, &["--orient", archivo]);
    let mcp = mcp(dir, "mcview_orient", json!({"target": archivo, "twins": true}));
    assert_eq!(cli["homonyms"], mcp["homonyms"]);
    let grupos = cli["homonyms"].as_array().cloned().unwrap_or_default();
    grupos.iter().map(|g| g["name"].as_str().unwrap().to_owned()).collect()
}

/// Dos versiones de una función en Python, `v2` con `cola` al final, y
/// relleno para que los nombres compartidos sean raros.
fn versiones_python(nombre: &str, cuerpo_v2: &str) -> Dir {
    let d = Dir(fixture(nombre));
    declara(&d.0, "python", "");
    let cuerpo: String = PASOS.iter().map(|p| format!("    {p}(g)\n")).collect();
    write(&d.0, "src/v1.py", &format!("def v1(g):\n{cuerpo}"));
    write(&d.0, "src/v2.py", &format!("def v2(g):\n{cuerpo_v2}"));
    for i in 0..12 {
        write(&d.0, &format!("src/r{i}.py"), &format!("def r{i}(z):\n    k{i} = ajeno_{i}(z)\n    return k{i}\n"));
    }
    d
}

fn candidato_python() -> String {
    let filas: Vec<String> =
        PASOS.iter().enumerate().map(|(i, p)| format!("{i}: [{p}(1, 2)]")).collect();
    format!("def cand(g):\n    return {{{}}}\n", filas.join(", "))
}

const COLA: &str =
    "    if g:\n        while g:\n            g = [1, {2: 3}, (4, 5), -g, not g, g + 1, g * 2, g > 3]\n";

#[test]
fn una_copia_python_con_una_sentencia_mas_nombra_las_dos() {
    let cuerpo: String = PASOS.iter().map(|p| format!("    {p}(g)\n")).collect();
    let d = versiones_python("copia-py", &format!("{cuerpo}{COLA}"));
    assert_eq!(ya_en(&d.0, "src/cand.py", &candidato_python()), ["src/v1.py:1", "src/v2.py:1"]);
}

#[test]
fn una_funcion_python_que_cambia_una_sentencia_no_es_copia() {
    let cuerpo: String = PASOS
        .iter()
        .map(|p| format!("    {}{p}(g)\n", if *p == "sellar_lote" { "g = " } else { "" }))
        .collect();
    let d = versiones_python("no-copia-py", &format!("{cuerpo}{COLA}"));
    assert!(ya_en(&d.0, "src/cand.py", &candidato_python()).is_empty());
}

#[test]
fn exists_respeta_la_exclusion_de_duplicados() {
    let d = Dir(fixture("exists-exclude"));
    let f = |n: &str| format!("def {n}(a, b):\n    c = a + b\n    d = c * a\n    e = d - b\n    return e\n");
    write(&d.0, "src/vivo.py", &f("vivo"));
    write(&d.0, "aparte/copia.py", &f("copia"));
    let ask = || ya_en(&d.0, "src/nuevo.py", &f("copia"));
    // Con el memo ya escrito, la exclusión tiene que valer igual.
    declara(&d.0, "python", "");
    let todos = ask();
    assert!(todos.contains(&"aparte/copia.py:1".to_owned()), "{todos:?}");
    declara(&d.0, "python", "[duplicates]\nexclude = [\"aparte/\"]\n");
    assert_eq!(ask(), ["src/vivo.py:1"]);
}

#[test]
fn el_umbral_de_parecido_de_exists_es_fijo() {
    let d = Dir(fixture("exists-umbral"));
    let f = |n: &str, extra: &str| {
        let filas: String = (0..14).map(|i| format!("    v{i} = a[{i}] + b.c{i}(a, b)\n")).collect();
        format!("def {n}(a, b):\n{filas}{extra}    return a\n")
    };
    write(&d.0, "src/uno.py", &f("uno", ""));
    let cand = f("dos", "    if a:\n        b = not a\n");
    let mut vistos = Vec::new();
    for t in ["0.5", "0.99"] {
        declara(&d.0, "python", &format!("[duplicates]\njaccard_threshold = {t}\n"));
        vistos.push(ya_en(&d.0, "src/dos.py", &cand));
    }
    assert_eq!(vistos[0], ["src/uno.py:1"]);
    assert_eq!(vistos[0], vistos[1]);
}

#[test]
fn el_area_test_no_forma_homonimos_se_llame_como_se_llame_el_archivo() {
    let d = Dir(fixture("homonimos-area"));
    write(&d.0, "pruebas/a.ts", "export function prepara_lote(x) { const a = x + 1; return a; }\n");
    write(&d.0, "pruebas/b.ts", "export function prepara_lote(x) { if (x) { return 2; } return x * 3; }\n");
    declara(&d.0, "typescript", "");
    assert_eq!(homonimos(&d.0, "pruebas/a.ts"), ["prepara_lote"]);
    declara(&d.0, "typescript", "[areas]\ntest = [\"pruebas/\"]\n");
    assert!(homonimos(&d.0, "pruebas/a.ts").is_empty());
}

#[test]
fn lo_que_esta_bajo_cfg_test_no_forma_homonimos() {
    let d = Dir(fixture("homonimos-cfg"));
    write(&d.0, "Cargo.toml", "[package]\nname = \"g\"\nversion = \"0.1.0\"\n");
    write(&d.0, "src/lib.rs", "mod a;\nmod b;\n");
    let ayuda = |cuerpo: &str| format!("fn prepara_lote(x: u32) -> u32 {{ {cuerpo} }}\nfn cierra_lote(x: u32) -> u32 {{ {cuerpo} }}\n");
    let con = |cuerpo: &str| {
        let solo_test = ayuda(cuerpo).replace("cierra_lote", "arma_caso").replace("prepara_lote", "arma_dato");
        format!("{}#[cfg(test)]\nfn aisla_lote(x: u32) -> u32 {{ {cuerpo} }}\n#[cfg(test)]\nmod tests {{\n{solo_test}}}\n", ayuda(cuerpo))
    };
    write(&d.0, "src/a.rs", &con("let a = x + 1; a"));
    write(&d.0, "src/b.rs", &con("if x > 2 { return 7; } x * 3"));
    declara(&d.0, "rust", "");
    assert_eq!(homonimos(&d.0, "src/a.rs"), ["cierra_lote", "prepara_lote"]);
}
