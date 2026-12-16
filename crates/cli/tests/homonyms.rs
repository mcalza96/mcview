//! Candados T-RUST-18N a nivel CLI (fallan en main por ASERCIÓN):
//!
//! Tres archivos con `isRecord` (dos iguales, una distinta) rinden un
//! grupo con dos variantes en `orient --json` bajo la clave nueva
//! `homonyms`, sin tocar las claves existentes; tres copias idénticas
//! de una sentencia (`tiny`) no aparecen. En main la clave no existe,
//! así que cada `assert` sobre el JSON cae como aserción sobre el
//! resultado — nunca como excepción ni error de import (patrón
//! T-RUST-18L `ts_dup.rs`: todo se lee como `serde_json::Value`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-cli-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_toml(dir: &Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
}

const IGUAL: &str = "def isRecord(x):\n    if x is None:\n        return False\n    return isinstance(x, dict)\n\ndef tiny_cache():\n    return 1\n";
const DISTINTA: &str =
    "def isRecord(x):\n    return type(x) is dict\n\ndef tiny_cache():\n    return 1\n";

fn write_app(dir: &Path) {
    write_toml(dir);
    fs::write(dir.join("app").join("a.py"), IGUAL).unwrap();
    fs::write(dir.join("app").join("b.py"), IGUAL).unwrap();
    fs::write(dir.join("app").join("c.py"), DISTINTA).unwrap();
    fs::write(
        dir.join("app").join("main.py"),
        "from a import isRecord\nfrom b import isRecord as r2\nfrom c import isRecord as r3\nprint(isRecord(1), r2(1), r3(1))\n",
    )
    .unwrap();
}

fn orient_json(dir: &Path) -> serde_json::Value {
    let out = Command::new(bin())
        .args(["--orient", "App", "--json"])
        .current_dir(dir)
        .output()
        .expect("mcview binary runs");
    assert!(
        out.status.success(),
        "orient sale 0, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout es JSON")
}

#[test]
fn isrecord_rinde_un_grupo_con_dos_variantes_divergentes() {
    let dir = fixture("homonyms");
    write_app(&dir);
    let v = orient_json(&dir);
    let grupos = v
        .get("homonyms")
        .unwrap_or_else(|| panic!("orient --json trae la clave nueva homonyms, fue: {v}"));
    let grupos = grupos.as_array().expect("homonyms es lista");
    let g = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("isRecord"));
    let g = g.unwrap_or_else(|| panic!("isRecord homonima, fue: {grupos:?}"));
    assert_eq!(
        g.get("variants").and_then(|x| x.as_array()).map(Vec::len),
        Some(2),
        "dos variantes de cuerpo, fue: {g}"
    );
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(true),
        "más de una variante se marca, fue: {g}"
    );
}

#[test]
fn tres_copias_identicas_de_una_linea_no_homoniman() {
    let dir = fixture("homonyms-trivial");
    write_app(&dir);
    let v = orient_json(&dir);
    let grupos = v
        .get("homonyms")
        .unwrap_or_else(|| panic!("orient --json trae la clave nueva homonyms, fue: {v}"));
    let nombres: Vec<&str> = grupos
        .as_array()
        .expect("homonyms es lista")
        .iter()
        .filter_map(|g| g.get("name").and_then(|n| n.as_str()))
        .collect();
    assert!(
        !nombres.contains(&"tiny_cache"),
        "trivial idéntico no aparece, fue: {nombres:?}"
    );
}

fn write_ts18t(dir: &Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
    fs::write(
        dir.join("app").join("a.ts"),
        "export function escapeHtml(s: string): string {\n\
         \u{20} return s.replace(/&/g, \"&amp;\");\n\
         }\n\
         export function isRecord(x: unknown): boolean {\n\
         \u{20} if (x === null || typeof x !== \"object\") return false;\n\
         \u{20} return !Array.isArray(x);\n\
         }\n\
         export function Panel() {\n\
         \u{20} const handleSubmit = () => {\n\
         \u{20}\u{20}\u{20} console.log(\"go\");\n\
         \u{20} };\n\
         \u{20} return handleSubmit;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("b.ts"),
        "export const escapeHtml = (s: string): string => s.replace(/&/g, \"&amp;\");\n\
         export function isRecord(x: unknown): boolean {\n\
         \u{20} return typeof x === \"object\" && x !== null;\n\
         }\n\
         export function Widget() {\n\
         \u{20} const handleSubmit = () => {\n\
         \u{20}\u{20}\u{20} console.log(\"go\");\n\
         \u{20} };\n\
         \u{20} return handleSubmit;\n\
         }\n",
    )
    .unwrap();
    // Regla 1: la copia definida en test se recorta (isRecord queda
    // con a.ts y b.ts).
    fs::write(
        dir.join("app").join("c.test.ts"),
        "export function isRecord(x: unknown): boolean {\n  return !!x;\n}\n",
    )
    .unwrap();
    // Regla 3: el default-export de page.tsx es convención (Next lo
    // llama por lugar), aunque los cuerpos difieran.
    fs::create_dir_all(dir.join("app").join("docs")).unwrap();
    fs::create_dir_all(dir.join("app").join("blog")).unwrap();
    fs::write(
        dir.join("app").join("docs").join("page.tsx"),
        "export default function Page() {\n  return \"docs\";\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("blog").join("page.tsx"),
        "export default function Page({ x }: { x: number }) {\n  if (x > 0) return \"yes\";\n  return \"no\";\n}\n",
    )
    .unwrap();
    // Retorno M-474: componente local NO exportado (`Field` del PO) en
    // dos archivos con cuerpos distintos, y archivos de convención
    // (`loading`, `not-found`) con default-export: nada homonima.
    fs::write(
        dir.join("app").join("f1.ts"),
        "function Field(x: string): string {\n  return x;\n}\nexport const f1ok = 1;\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("f2.ts"),
        "function Field(x: string): string {\n  if (x === \"\") return \"-\";\n  return x;\n}\nexport const f2ok = 1;\n",
    )
    .unwrap();
    // Retorno M-482 (caso openship del PO): `formatBytes` LOCAL no
    // exportado en dos archivos con cuerpos distintos SÍ homonima
    // (exportado o local, manda el nivel de módulo).
    fs::write(
        dir.join("app").join("g1.ts"),
        "function formatBytes(n: number): string {\n  return n + \" b\";\n}\nexport const g1ok = 1;\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("g2.ts"),
        "function formatBytes(n: number): string {\n  if (n < 0) return \"-\";\n  return n + \" b\";\n}\nexport const g2ok = 1;\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app").join("alta")).unwrap();
    fs::write(
        dir.join("app").join("alta").join("loading.tsx"),
        "export default function Loading() {\n  return \"cargando\";\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("alta").join("not-found.tsx"),
        "export default function NotFound() {\n  return \"nada\";\n}\n",
    )
    .unwrap();
}

fn homonym_names(v: &serde_json::Value) -> Vec<String> {
    v.get("homonyms")
        .and_then(|g| g.as_array())
        .expect("orient --json trae homonyms")
        .iter()
        .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(str::to_owned))
        .collect()
}

/// Candados T-RUST-18T de punta a punta con TypeScript real:
/// `escapeHtml` función vs flecha con el mismo cuerpo no diverge,
/// `handleSubmit` dentro de componentes no aparece, `isRecord` con
/// dos cuerpos distintos sigue divergente sin la copia de test,
/// `formatBytes` LOCAL no exportado diverge (M-482: local cuenta).
#[test]
fn ts18t_escapehtml_no_diverge_handlesubmit_fuera_isrecord_diverge() {
    let dir = fixture("homonyms-ts18t");
    write_ts18t(&dir);
    let v = orient_json(&dir);
    let nombres = homonym_names(&v);
    assert!(
        !nombres.contains(&"handleSubmit".to_owned()),
        "handleSubmit anidado fuera, fue: {nombres:?}"
    );
    assert!(
        !nombres.contains(&"Page".to_owned()),
        "default de page fuera, fue: {nombres:?}"
    );
    for ausente in ["Field", "Loading", "NotFound"] {
        assert!(
            !nombres.contains(&ausente.to_owned()),
            "{ausente} no homonima (local o convención), fue: {nombres:?}"
        );
    }
    let grupos = v.get("homonyms").and_then(|g| g.as_array()).unwrap();
    let escape = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("escapeHtml"));
    if let Some(g) = escape {
        assert_eq!(
            g.get("divergent").and_then(|x| x.as_bool()),
            Some(false),
            "escapeHtml no diverge, fue: {g}"
        );
        assert_eq!(
            g.get("variants").and_then(|x| x.as_array()).map(Vec::len),
            Some(1),
            "una sola variante, fue: {g}"
        );
    }
    let g = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("isRecord"))
        .unwrap_or_else(|| panic!("isRecord divergente queda, fue: {nombres:?}"));
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(true),
        "isRecord diverge, fue: {g}"
    );
    assert_eq!(
        g.get("variants").and_then(|x| x.as_array()).map(Vec::len),
        Some(2),
        "dos variantes de cuerpo, fue: {g}"
    );
    let copias: usize = g
        .get("variants")
        .and_then(|x| x.as_array())
        .map(|vs| vs.iter().filter_map(|w| w.get("symbols")).filter_map(|s| s.as_array()).map(Vec::len).sum())
        .unwrap_or(0);
    assert_eq!(copias, 2, "la copia de test se recorta, fue: {g}");
    let g = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("formatBytes"))
        .unwrap_or_else(|| panic!("formatBytes local diverge, fue: {nombres:?}"));
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(true),
        "formatBytes local diverge, fue: {g}"
    );
}

fn write_py18t(dir: &Path) {
    write_toml(dir);
    fs::write(
        dir.join("app").join("a.py"),
        "def save_record(x):\n    y = x + 1\n    return y\n\ndef load_cache(x):\n    y = x + 1\n    return y\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("b.py"),
        "def save_record(x):\n    return x\n\ndef load_cache(x):\n    y = x + 1\n    return y\n",
    )
    .unwrap();
}

/// Candado T-RUST-18T retorno M-482 de punta a punta: `save_record`
/// divergente de nivel de módulo se conserva; `load_cache` idéntico
/// queda como una variante no divergente (`save`/`load` de una sola
/// palabra en minúscula ya no entran, por eso los nombres largos).
#[test]
fn py18t_divergente_queda_identico_no_diverge() {
    let dir = fixture("homonyms-py18t");
    write_py18t(&dir);
    let v = orient_json(&dir);
    let nombres = homonym_names(&v);
    assert!(
        nombres.contains(&"save_record".to_owned()),
        "save_record divergente queda, fue: {nombres:?}"
    );
    assert!(
        nombres.contains(&"load_cache".to_owned()),
        "load_cache idéntico queda, fue: {nombres:?}"
    );
    let g = v
        .get("homonyms")
        .and_then(|g| g.as_array())
        .unwrap()
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("load_cache"))
        .cloned()
        .unwrap();
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(false),
        "load_cache no diverge, fue: {g}"
    );
    let g = v
        .get("homonyms")
        .and_then(|g| g.as_array())
        .unwrap()
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("save_record"))
        .cloned()
        .unwrap();
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(true),
        "save_record diverge, fue: {g}"
    );
}

#[test]
fn claves_existentes_de_orient_siguen_intactas() {
    let dir = fixture("homonyms-keys");
    write_app(&dir);
    let v = orient_json(&dir);
    for clave in [
        "target",
        "kind",
        "files",
        "symbols",
        "mass_pct",
        "cohesion",
        "temperatura",
        "calientes",
        "incoming",
        "outgoing",
        "duplicates",
    ] {
        assert!(
            v.get(clave).is_some(),
            "la clave existente {clave} sigue, fue: {v}"
        );
    }
}

fn write_ts18y(dir: &Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app").join("service")).unwrap();
    fs::create_dir_all(dir.join("app").join("controller")).unwrap();
    // Servicio real: dos sentencias (variante distinta del controlador).
    fs::write(
        dir.join("app").join("service").join("deleteServer.ts"),
        "export function deleteServer(id: string): string {\n\
         \u{20} const tag = \"srv\";\n\
         \u{20} return tag + \":\" + id;\n\
         }\n",
    )
    .unwrap();
    // Controlador que llama por namespace: pata de llamada (el cuerpo
    // referencia `deleteServer` como propiedad de `svc`).
    fs::write(
        dir.join("app").join("controller").join("deleteServer.ts"),
        "import * as svc from \"../service/deleteServer\";\n\
         export function deleteServer(id: string): string {\n\
         \u{20} return svc.deleteServer(id);\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("service").join("updateResources.ts"),
        "export function updateResources(id: string): string {\n\
         \u{20} const tag = \"api\";\n\
         \u{20} return tag + \":\" + id;\n\
         }\n",
    )
    .unwrap();
    // Controlador con import aliado: pata de importación (el nombre
    // importado vive fuera de toda función aunque la llamada use el
    // alias `runUpdate`).
    fs::write(
        dir.join("app").join("controller").join("updateResources.ts"),
        "import { updateResources as runUpdate } from \"../service/updateResources\";\n\
         export function updateResources(id: string): string {\n\
         \u{20} return runUpdate(id);\n\
         }\n",
    )
    .unwrap();
    // Control sin llamada entre copias: sigue divergente.
    fs::write(
        dir.join("app").join("a.ts"),
        "export function isRecord(x: unknown): boolean {\n\
         \u{20} if (x === null || typeof x !== \"object\") return false;\n\
         \u{20} return !Array.isArray(x);\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("b.ts"),
        "export function isRecord(x: unknown): boolean {\n\
         \u{20} return typeof x === \"object\" && x !== null;\n\
         }\n",
    )
    .unwrap();
}

/// Candados T-RUST-18Y de punta a punta con TypeScript real:
/// controlador → servicio con el mismo nombre (llamada por
/// namespace y import aliado) rinden grupos PRESENTES pero no
/// divergentes (dos variantes cada uno: la delegación no borra);
/// `isRecord` sin llamada entre copias sigue divergente.
#[test]
fn ts18y_delegacion_no_diverge_isrecord_si() {
    let dir = fixture("homonyms-18y");
    write_ts18y(&dir);
    let v = orient_json(&dir);
    let grupos = v.get("homonyms").and_then(|g| g.as_array()).unwrap();
    for nombre in ["deleteServer", "updateResources"] {
        let g = grupos
            .iter()
            .find(|g| g.get("name").and_then(|n| n.as_str()) == Some(nombre))
            .unwrap_or_else(|| panic!("{nombre} delegada queda, fue: {grupos:?}"));
        assert_eq!(
            g.get("divergent").and_then(|x| x.as_bool()),
            Some(false),
            "{nombre} no diverge, fue: {g}"
        );
        assert_eq!(
            g.get("variants").and_then(|x| x.as_array()).map(Vec::len),
            Some(2),
            "{nombre} dos variantes, fue: {g}"
        );
    }
    let g = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("isRecord"))
        .unwrap_or_else(|| panic!("isRecord sin llamada diverge, fue: {grupos:?}"));
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(true),
        "isRecord diverge, fue: {g}"
    );
}

fn write_ts18yr1(dir: &Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app")).unwrap();
    // Retorno 1, candado del PO: `r1.ts` con `isRecord` local que
    // importa `{ otraCosa }` de `r2.ts`; `r2.ts` exporta `otraCosa`
    // e `isRecord` con otro cuerpo → divergente (el import por otro
    // nombre no exime).
    fs::write(
        dir.join("app").join("r1.ts"),
        "import { otraCosa } from \"./r2\";\n\
         function isRecord(x: unknown): boolean {\n\
         \u{20} if (x === null || typeof x !== \"object\") return false;\n\
         \u{20} return !Array.isArray(x);\n\
         }\n\
         export const usa = otraCosa;\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("r2.ts"),
        "export function otraCosa(): number {\n  return 1;\n}\n\
         export function isRecord(x: unknown): boolean {\n\
         \u{20} return !!x && typeof x === \"object\";\n\
         }\n",
    )
    .unwrap();
    // Retorno 1, caso thinkrail: `s1.ts` con `isRecord` recursivo
    // (`every(isRecord)`) y `s2.ts` con otro cuerpo limpio →
    // divergente (la autorreferencia pelada no es arista).
    fs::write(
        dir.join("app").join("s1.ts"),
        "export function isRecord(x: unknown): boolean {\n\
         \u{20} if (x === null) return false;\n\
         \u{20} if (Array.isArray(x)) return x.every(isRecord);\n\
         \u{20} return typeof x === \"object\";\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("s2.ts"),
        "export function isRecord(x: unknown): boolean {\n\
         \u{20} const esObjeto = typeof x === \"object\";\n\
         \u{20} if (!esObjeto || x === null) return false;\n\
         \u{20} return !Array.isArray(x);\n\
         }\n",
    )
    .unwrap();
}

/// Candados T-RUST-18Y retorno 1 de punta a punta con TypeScript
/// real: importar el módulo por otro nombre no exime ni la
/// recursión pelada tampoco — `isRecord` en 4 archivos con
/// cuerpos distintos sigue divergente.
#[test]
fn ts18yr1_import_otra_cosa_y_recursion_divergen() {    let dir = fixture("homonyms-18yr1");
    write_ts18yr1(&dir);
    let v = orient_json(&dir);
    let grupos = v.get("homonyms").and_then(|g| g.as_array()).unwrap();
    let g = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("isRecord"))
        .unwrap_or_else(|| panic!("isRecord diverge, fue: {grupos:?}"));
    let archivos: Vec<&str> = g
        .get("variants")
        .and_then(|x| x.as_array())
        .map(|vs| {
            vs.iter()
                .filter_map(|w| w.get("symbols"))
                .filter_map(|s| s.as_array())
                .flatten()
                .filter_map(|s| s.get("file").and_then(|f| f.as_str()))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(archivos.len(), 4, "las cuatro copias cuentan, fue: {g}");
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(true),
        "isRecord diverge, fue: {g}"
    );
}

fn write_ts19p(dir: &Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    for sub in ["express", "fastify", "hono"] {
        fs::create_dir_all(dir.join("app").join(sub)).unwrap();
    }
    fs::write(
        dir.join("app").join("shared.ts"),
        "export function validateOriginHeader(req: unknown): boolean {\n  return req !== null;\n}\n",
    )
    .unwrap();
    // Pegamento express: una sola cadena con un argumento.
    fs::write(
        dir.join("app").join("express").join("mw.ts"),
        "import { validateOriginHeader } from \"../shared\";\n\
         export function originValidation(req: any, res: any, next: any) {\n\
         \u{20} const ok = validateOriginHeader(req);\n\
         \u{20} if (!ok) {\n\
         \u{20}\u{20}\u{20} res.status(403).json({ error: \"forbidden\" });\n\
         \u{20}\u{20}\u{20} return;\n\
         \u{20} }\n\
         \u{20} next();\n\
         }\n",
    )
    .unwrap();
    // Pegamento fastify: misma forma de árbol, otros nombres.
    fs::write(
        dir.join("app").join("fastify").join("mw.ts"),
        "import { validateOriginHeader } from \"../shared\";\n\
         export function originValidation(req: any, reply: any, done: any) {\n\
         \u{20} const ok = validateOriginHeader(req);\n\
         \u{20} if (!ok) {\n\
         \u{20}\u{20}\u{20} reply.code(403).send({ error: \"forbidden\" });\n\
         \u{20}\u{20}\u{20} return;\n\
         \u{20} }\n\
         \u{20} done();\n\
         }\n",
    )
    .unwrap();
    // Pegamento hono: dos argumentos y `await next()` (misma forma de
    // control: un `if` con un `return`).
    fs::write(
        dir.join("app").join("hono").join("mw.ts"),
        "import { validateOriginHeader } from \"../shared\";\n\
         export async function originValidation(c: any, next: any) {\n\
         \u{20} const ok = validateOriginHeader(c.req);\n\
         \u{20} if (!ok) {\n\
         \u{20}\u{20}\u{20} return c.json({ error: \"forbidden\" }, 403);\n\
         \u{20} }\n\
         \u{20} await next();\n\
         }\n",
    )
    .unwrap();
}

/// Candado T-RUST-19P de punta a punta con TypeScript real: tres
/// `originValidation` que delegan en `validateOriginHeader` con
/// distinto pegamento de framework no divergen y se etiquetan como
/// `adaptadores de validateOriginHeader`. En main (sin la regla 8)
/// el grupo sale divergente, así que cada `assert` cae como
/// aserción sobre el resultado — nunca como excepción ni error de
/// import (patrón T-RUST-18L).
#[test]
fn ts19p_adaptadores_de_validate_no_divergen_y_se_etiquetan() {
    let dir = fixture("homonyms-19p");
    write_ts19p(&dir);
    let v = orient_json(&dir);
    let g = v
        .get("homonyms")
        .and_then(|g| g.as_array())
        .unwrap()
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("originValidation"))
        .unwrap_or_else(|| panic!("originValidation agrupa, fue: {v}"))
        .clone();
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(false),
        "adaptadores no divergen, fue: {g}"
    );
    assert_eq!(
        g.get("adapter_of").and_then(|x| x.as_str()),
        Some("validateOriginHeader"),
        "el adaptado viaja en adapter_of, fue: {g}"
    );
    let copias: usize = g
        .get("variants")
        .and_then(|x| x.as_array())
        .map(|vs| vs.iter().filter_map(|w| w.get("symbols")).filter_map(|s| s.as_array()).map(Vec::len).sum())
        .unwrap_or(0);
    assert_eq!(copias, 3, "las tres copias cuentan, fue: {g}");
}

/// Fixture Rust mínimo para T-RUST-19T: `motor_real::sesion_viva`
/// delega por ruta completa (`crate::efectos_motor::sesion_viva`)
/// en `efectos_motor::sesion_viva` con otro cuerpo; `es_valido` vive
/// en dos archivos sin llamarse (control divergente).
fn write_rs19t(dir: &Path) {
    fs::write(
        dir.join("mcview.toml"),
        "[project]\nname = \"motor\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
         [modules]\n\"App\" = [\"app/\"]\n",
    )
    .unwrap();
    fs::create_dir_all(dir.join("app").join("src")).unwrap();
    fs::write(
        dir.join("app").join("Cargo.toml"),
        "[package]\nname = \"motor\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("src").join("main.rs"),
        "mod efectos_motor;\nmod motor_real;\nmod limpia_a;\nmod limpia_b;\nfn main() {}\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("src").join("efectos_motor.rs"),
        "pub fn sesion_viva(inbox: &str, datos: &str) -> bool {\n\
        \u{20}   let viva = !inbox.is_empty();\n\
        \u{20}   if !viva {\n\
        \u{20}       return false;\n\
        \u{20}   }\n\
        \u{20}   !datos.is_empty()\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("src").join("motor_real.rs"),
        "pub fn sesion_viva(inbox: &str, datos: &str) -> bool {\n\
        \u{20}   let lista = String::from(inbox);\n\
        \u{20}   if lista.is_empty() {\n\
        \u{20}       return false;\n\
        \u{20}   }\n\
        \u{20}   crate::efectos_motor::sesion_viva(&lista, datos)\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("src").join("limpia_a.rs"),
        "pub fn es_valido(x: i32) -> bool {\n\
        \u{20}   let doble = x * 2;\n\
        \u{20}   if doble > 10 {\n\
        \u{20}       return true;\n\
        \u{20}   }\n\
        \u{20}   false\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("src").join("limpia_b.rs"),
        "pub fn es_valido(x: i32) -> bool {\n\
        \u{20}   let triple = x * 3;\n\
        \u{20}   while triple > 100 {\n\
        \u{20}       return false;\n\
        \u{20}   }\n\
        \u{20}   triple > 0\n\
         }\n",
    )
    .unwrap();
}

/// Candado T-RUST-19T de punta a punta con Rust real: `sesion_viva`
/// que delega por `crate::` rinde un grupo PRESENTE pero no
/// divergente (dos variantes: la delegación no borra); `es_valido`
/// sin llamada entre copias sigue divergente. En main (sin rutas
/// completas) el grupo sale divergente, así que cada `assert` cae
/// como aserción sobre el resultado — nunca como excepción ni
/// error de import (patrón T-RUST-18L).
#[test]
fn rs19t_ruta_crate_no_diverge_control_si() {
    let dir = fixture("homonyms-19t");
    write_rs19t(&dir);
    let v = orient_json(&dir);
    let grupos = v
        .get("homonyms")
        .and_then(|g| g.as_array())
        .unwrap_or_else(|| panic!("orient --json trae homonyms, fue: {v}"));
    let g = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("sesion_viva"))
        .unwrap_or_else(|| panic!("sesion_viva agrupa, fue: {grupos:?}"))
        .clone();
    assert_eq!(
        g.get("variants").and_then(|x| x.as_array()).map(Vec::len),
        Some(2),
        "sesion_viva dos variantes, fue: {g}"
    );
    assert_eq!(
        g.get("divergent").and_then(|x| x.as_bool()),
        Some(false),
        "delegación por crate:: no diverge, fue: {g}"
    );
    let c = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("es_valido"))
        .unwrap_or_else(|| panic!("es_valido agrupa, fue: {grupos:?}"));
    assert_eq!(
        c.get("divergent").and_then(|x| x.as_bool()),
        Some(true),
        "sin llamada diverge, fue: {c}"
    );
}

/// Issue #163, de punta a punta con Rust real.
/// (a) Un módulo de pruebas que importa su propia función
///     (`use super::es_valido`) no es delegación: `es_valido` sigue
///     divergente. En main ese `use` contaba como importar la otra
///     copia y el grupo dejaba de divergir.
/// (b) Dos cuerpos distintos donde uno delega en el otro se leen
///     `delegación`, nunca `identical`: en main la línea de texto
///     decía `identical  sesion_viva … 2 variants`.
#[test]
fn issue163_use_super_propio_no_delega_y_delegacion_no_es_identical() {
    let dir = fixture("homonyms-163");
    write_rs19t(&dir);
    let a = dir.join("app").join("src").join("limpia_a.rs");
    let mut texto = fs::read_to_string(&a).unwrap();
    texto.push_str(
        "\n#[cfg(test)]\nmod tests {\n    use super::es_valido;\n    #[test]\n    fn t() {\n        assert!(es_valido(9));\n    }\n}\n",
    );
    fs::write(&a, texto).unwrap();

    let v = orient_json(&dir);
    let grupos = v
        .get("homonyms")
        .and_then(|g| g.as_array())
        .unwrap_or_else(|| panic!("orient --json trae homonyms, fue: {v}"));
    let c = grupos
        .iter()
        .find(|g| g.get("name").and_then(|n| n.as_str()) == Some("es_valido"))
        .unwrap_or_else(|| panic!("es_valido agrupa, fue: {grupos:?}"));
    assert_eq!(
        c.get("divergent").and_then(|x| x.as_bool()),
        Some(true),
        "importar la función propia no es delegación, fue: {c}"
    );

    let out = Command::new(bin())
        .args(["--orient", "App"])
        .current_dir(&dir)
        .output()
        .expect("mcview binary runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let texto = String::from_utf8_lossy(&out.stdout);
    let linea = |nombre: &str| -> String {
        texto
            .lines()
            .find(|l| l.split_whitespace().any(|w| w == nombre) && l.contains("copies"))
            .unwrap_or_else(|| panic!("falta la fila de {nombre}:\n{texto}"))
            .to_owned()
    };
    let sesion = linea("sesion_viva");
    assert!(
        sesion.trim_start().starts_with("delegación"),
        "delegación entre dos cuerpos distintos, fue: {sesion}"
    );
    assert!(
        !texto
            .lines()
            .any(|l| l.trim_start().starts_with("identical") && l.contains("variants")),
        "identical nunca acompaña a varias variantes:\n{texto}"
    );
    assert!(linea("es_valido").trim_start().starts_with("DIVERGED"), "{texto}");
}
