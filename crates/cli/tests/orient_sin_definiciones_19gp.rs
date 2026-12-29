//! T-RUST-19GP: `--orient` sobre un archivo analizado sin definiciones
//! (A), un archivo existente que no se analiza (B), uno que no existe
//! (C), y los usos de tipo `NS.Tipo` en TypeScript (D) sin volverse
//! arista de ejecución (E). Nombres inventados, sin rutas de proyectos
//! reales.

mod common;
use common::*;
use std::path::Path;

fn proyecto_ts(dir: &Path) {
    write(
        dir,
        "mcview.toml",
        "[project]\nname = \"ns19gp\"\nroot = \"src\"\nlanguage = \"typescript\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(dir, "package.json", "{\"name\":\"x\"}\n");
    write(
        dir,
        "src/formas.ts",
        "export type Pieza = { a: number }\nexport interface Marco { b: number }\nexport enum Tono { X }\nexport class Caja { c = 1 }\n",
    );
    write(
        dir,
        "src/index.ts",
        "import * as F from './formas'\nexport { F }\nexport * as G from './formas'\n",
    );
    write(
        dir,
        "src/solo.ts",
        "export const LIMITE = 3\nexport const NOMBRE = 'x'\n",
    );
    write(
        dir,
        "src/usa.ts",
        "import { LIMITE } from './solo'\nexport function g() { return LIMITE }\n",
    );
    write(
        dir,
        "src/u1.ts",
        "import * as F from './formas'\nexport function f1(p: F.Pieza): F.Marco | null { return null }\n",
    );
    write(
        dir,
        "src/u2.ts",
        "import type * as F from './formas'\nexport function f2(p: F.Pieza): F.Marco | null { return null }\n",
    );
    write(
        dir,
        "src/u3.ts",
        "import { F } from './index'\nexport function f3(p: F.Pieza): F.Marco | null { return null }\n",
    );
    write(
        dir,
        "src/u4.ts",
        "import { G } from './index'\nexport function f4(p: G.Pieza): G.Marco | null { return null }\n",
    );
    write(
        dir,
        "src/u5.ts",
        "import type { F } from './index'\nexport type Otro = F.Pieza | F.Marco\n",
    );
    write(
        dir,
        "src/u6.ts",
        "import * as F from './formas'\nexport function f6(p: unknown) { return [p as F.Pieza, new Map<F.Marco, F.Pieza[]>(), new F.Caja(), F.Tono.X] }\n",
    );
    // Contraejemplos de D: paquete externo y nombre tapado por un parámetro.
    write(
        dir,
        "src/u8.ts",
        "import * as E from 'paquete-externo'\nexport function f8(p: E.Pieza) { return p }\n",
    );
    write(
        dir,
        "src/u9.ts",
        "export function f9(F: unknown) { let x: F.Pieza; return x }\n",
    );
}

#[test]
fn a_ts_archivo_solo_constantes_responde_la_ficha() {
    let dir = fixture("gp-a-ts");
    proyecto_ts(&dir.0);
    for target in ["solo.ts", "src/solo.ts"] {
        let (code, out, err) = run(&dir.0, &["--orient", target, "--no-twins"]);
        assert_eq!(code, 0, "{target}: {out} {err}");
        assert!(out.contains("0 symbols"), "{target}: {out}");
        assert!(
            out.contains("defines no functions or classes"),
            "{target} dice que no define nada: {out}"
        );
        assert!(out.contains("usa.ts"), "{target} nombra a quien lo usa: {out}");
    }
    // Con caché (segunda corrida sin apagarla): lo mismo.
    let (code, out, err) = run(&dir.0, &["--orient", "solo.ts", "--no-twins"]);
    assert_eq!(code, 0, "con caché: {out} {err}");
    assert!(out.contains("defines no functions or classes"), "con caché: {out}");

    let v = json(&dir.0, &["--orient", "solo.ts", "--no-twins"]);
    assert_eq!(v["symbols"], 0, "{v}");
    assert_eq!(v["no_definitions"], true, "{v}");
    assert_eq!(v["files"], serde_json::json!(["solo.ts"]), "{v}");
    let entrantes: Vec<&str> = v["incoming"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["file"].as_str().unwrap())
        .collect();
    assert!(entrantes.contains(&"usa.ts"), "importador en incoming: {v}");
    assert!(v["incoming_total"].as_u64().unwrap_or(0) >= 1, "{v}");

    let v = mcp(
        &dir.0,
        "mcview_orient",
        serde_json::json!({"target": "solo.ts"}),
    );
    assert_eq!(v["symbols"], 0, "MCP: {v}");
    assert_eq!(v["no_definitions"], true, "MCP: {v}");
}

#[test]
fn a_python_constantes_y_a_rust_lib_sin_definiciones() {
    // Python: solo constantes; quien lo usa lo importa por nombre.
    let dir = fixture("gp-a-py");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp-py\"\nroot = \".\"\nlanguage = \"python\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(&dir.0, "consts.py", "LIMITE = 3\n");
    write(
        &dir.0,
        "usa.py",
        "from consts import LIMITE\n\ndef g():\n    return LIMITE\n",
    );
    let (code, out, err) = run(&dir.0, &["--orient", "consts.py", "--no-twins"]);
    assert_eq!(code, 0, "python: {out} {err}");
    assert!(out.contains("0 symbols"), "python: {out}");
    assert!(out.contains("defines no functions or classes"), "python: {out}");
    assert!(out.contains("usa.py"), "python nombra al importador: {out}");
    let v = json(&dir.0, &["--orient", "consts.py", "--no-twins"]);
    assert_eq!(v["no_definitions"], true, "{v}");

    // Rust: lib.rs solo declara y reexporta el módulo.
    let dir = fixture("gp-a-rs");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp-rs\"\nroot = \".\"\nlanguage = \"rust\"\n\n[roots]\ndirs = [\"src/main.rs\"]\nproduct_dirs = [\"src/main.rs\"]\n",
    );
    write(
        &dir.0,
        "Cargo.toml",
        "[package]\nname = \"caso\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write(&dir.0, "src/lib.rs", "pub mod uno;\npub use uno::ir;\n");
    write(&dir.0, "src/uno.rs", "pub fn ir() {}\n");
    write(&dir.0, "src/main.rs", "fn main() { caso::ir() }\n");
    let (code, out, err) = run(&dir.0, &["--orient", "src/lib.rs", "--no-twins"]);
    assert_eq!(code, 0, "rust: {out} {err}");
    assert!(out.contains("0 symbols"), "rust: {out}");
    assert!(out.contains("defines no functions or classes"), "rust: {out}");
    assert!(out.contains("uno.rs"), "rust nombra de qué depende: {out}");
    let v = json(&dir.0, &["--orient", "src/lib.rs", "--no-twins"]);
    assert_eq!(v["no_definitions"], true, "{v}");
    assert_eq!(v["symbols"], 0, "{v}");
}

#[test]
fn a_go_archivo_sin_definiciones() {
    let dir = fixture("gp-a-go");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp-go\"\nroot = \".\"\nlanguage = \"go\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(
        &dir.0,
        "go.mod",
        "module ejemplo.com/sind\n\ngo 1.21\n",
    );
    write(
        &dir.0,
        "doc.go",
        "package sind\n\n// Solo documenta el paquete: no define nada.\n",
    );
    write(&dir.0, "usa.go", "package sind\n\nfunc G() int { return 1 }\n");
    let (code, out, err) = run(&dir.0, &["--orient", "doc.go", "--no-twins"]);
    assert_eq!(code, 0, "go: {out} {err}");
    assert!(out.contains("0 symbols"), "go: {out}");
    assert!(out.contains("defines no functions or classes"), "go: {out}");
}

#[test]
fn b_existe_pero_no_se_analiza_y_c_no_existe() {
    let dir = fixture("gp-bc");
    proyecto_ts(&dir.0);
    write(&dir.0, "src/notas.md", "# notas\n");
    let (code, _out, err) = run(&dir.0, &["--orient", "src/notas.md", "--no-twins"]);
    assert_eq!(code, 2, "B sigue siendo error: {err}");
    assert!(err.contains("did not resolve: src/notas.md"), "B: {err}");
    assert!(err.contains("exists"), "B dice que existe: {err}");
    assert!(err.contains("not analyzed"), "B dice por qué no se mide: {err}");
    assert!(err.contains("was not measured"), "B: {err}");
    assert!(!err.contains("did you mean"), "B no sugiere otro archivo: {err}");

    let v = json(&dir.0, &["--orient", "src/no_existe.ts", "--no-twins"]);
    let error = v["error"].as_str().unwrap().to_owned();
    assert!(error.starts_with("did not resolve: src/no_existe.ts"), "C: {error}");
    assert!(!error.contains("exists under"), "C no inventa el aviso: {error}");
    assert!(!error.contains("not analyzed"), "C: {error}");
}

#[test]
fn d_tipos_ns_firmes_y_e_sin_arista_de_ejecucion() {
    let dir = fixture("gp-d-ts");
    proyecto_ts(&dir.0);

    let v = json(&dir.0, &["--orient", "Pieza", "--no-twins"]);
    let uses = v["symbol_targets"][0]["uses"].as_array().unwrap();
    let files: Vec<&str> = uses.iter().map(|u| u["file"].as_str().unwrap()).collect();
    for esperado in ["u1.ts", "u2.ts", "u3.ts", "u4.ts", "u5.ts"] {
        assert!(files.contains(&esperado), "uso firme en {esperado}: {v}");
    }
    assert!(!files.contains(&"u8.ts"), "paquete externo no inventa uso: {v}");
    assert!(!files.contains(&"u9.ts"), "nombre tapado no inventa uso: {v}");
    // f1 sigue siendo el contenedor con su línea real.
    let fila_f1 = uses.iter().find(|u| u["file"] == "u1.ts").unwrap();
    assert_eq!(fila_f1["symbol"], "f1", "{v}");

    // El archivo que escribe `F.Pieza` depende del que la define.
    let v = json(&dir.0, &["--orient", "src/u1.ts", "--no-twins"]);
    let deps = v["outgoing"].to_string();
    assert!(deps.contains("formas.ts"), "u1 depende de formas: {v}");

    // E: `--calls` y `--sequence` no cambian por el uso de tipo.
    let (code, out, err) = run(&dir.0, &["--calls", "f1"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("(0 calls"), "sin llamada de ejecución: {out}");

    let (code, out, err) = run(&dir.0, &["--sequence", "f1", "--all"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(!out.contains("Pieza"), "sequence no llega por el tipo: {out}");

    // E: `--impact` sí lo trata como el tipo importado por nombre (f7).
    let (code, out, err) = run(&dir.0, &["--orient", "Pieza", "--impact", "--no-twins"]);
    assert_eq!(code, 0, "impact: {out} {err}");
    assert!(out.contains("u1.ts"), "impact alcanza u1 por el tipo: {out}");
    assert!(out.contains("u3.ts"), "impact alcanza u3 por el tipo: {out}");
}
