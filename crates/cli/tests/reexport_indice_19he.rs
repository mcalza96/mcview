//! T-RUST-19HE (cli): un índice que importa un nombre y lo exporta sin
//! `from` (`import { X } from "./base"; export { X };`) ya no corta la
//! cadena: `--orient` del símbolo de la base muestra como uso firme a
//! quien lo usa a través del índice, igual que con
//! `export { X } from "./base"`.
//!
//! Cada caso corre en frío (`MCVIEW_EXTRACT_NO_CACHE=1`) y en caliente
//! (sin la variable, dos veces) y las tres corridas deben proyectar lo
//! mismo. Nombres y proyectos inventados; las rutas se arman con `join`
//! por componentes.

mod common;
use common::*;

use serde_json::{json, Value};
use std::fs;
use std::process::Command;

fn escribe19he(dir: &Dir, partes: &[&str], contenido: &str) {
    let mut ruta = dir.0.clone();
    for parte in partes {
        ruta.push(parte);
    }
    if let Some(padre) = ruta.parent() {
        fs::create_dir_all(padre).unwrap();
    }
    fs::write(&ruta, contenido).unwrap();
}

fn toml19he(dir: &Dir) {
    escribe19he(
        dir,
        &["mcview.toml"],
        "[project]\nname = \"mini\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\n\n[modules]\n\"App\" = [\"src/\"]\n",
    );
}

fn orient19he(dir: &Dir, target: &str, frio: bool) -> Value {
    let mut cmd = Command::new(bin());
    cmd.args(["--orient", target, "--no-twins", "--json"]).current_dir(&dir.0);
    if frio {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    } else {
        cmd.env_remove("MCVIEW_EXTRACT_NO_CACHE");
    }
    let out = cmd.output().unwrap();
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{target}: {}", String::from_utf8_lossy(&out.stdout)))
}

fn proyeccion19he(v: &Value) -> Value {
    let mut filas = Vec::new();
    for t in v["symbol_targets"].as_array().cloned().unwrap_or_default() {
        let usos: Vec<Value> = t["uses"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|u| {
                json!([u["symbol"], u["file"], u["line"], u["via"].as_str().unwrap_or(""), u["module_ref"]])
            })
            .collect();
        filas.push(json!({
            "symbol": t["symbol"], "file": t["file"], "line": t["line"],
            "firm_users": t["firm_users"], "uses": usos,
            "linked": t["linked"].as_array().map(|a| a.len()).unwrap_or(0),
        }));
    }
    json!(filas)
}

fn frio_caliente19he(dir: &Dir, target: &str) -> Value {
    let fria = orient19he(dir, target, true);
    let caliente = orient19he(dir, target, false);
    let otra = orient19he(dir, target, false);
    assert_eq!(proyeccion19he(&fria), proyeccion19he(&caliente), "frío vs caliente {target}");
    assert_eq!(proyeccion19he(&caliente), proyeccion19he(&otra), "caliente vs caliente {target}");
    fria
}

fn objetivo19he<'a>(v: &'a Value, file: &str) -> &'a Value {
    v["symbol_targets"]
        .as_array()
        .expect("symbol_targets")
        .iter()
        .find(|t| t["file"] == file)
        .unwrap_or_else(|| panic!("objetivo en {file}: {v}"))
}

fn usos19he(t: &Value) -> &Vec<Value> {
    t["uses"].as_array().expect("uses")
}

fn tiene19he(t: &Value, simbolo: &str, archivo: &str) -> bool {
    usos19he(t).iter().any(|u| u["symbol"] == simbolo && u["file"] == archivo)
}

fn sin19he(t: &Value, simbolo: &str) -> bool {
    !usos19he(t).iter().any(|u| u["symbol"] == simbolo)
}

#[test]
fn indice_exporta_importado_simple_19he() {
    let dir = fixture("19he-simple");
    toml19he(&dir);
    escribe19he(
        &dir,
        &["src", "base19.ts"],
        "export class CajaSimple19 { static abreSimple19(x: number) { return x; } }\n\
         export function sueltaSimple19() { return 1; }\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { CajaSimple19, sueltaSimple19 } from \"./base19\";\n\
         export { CajaSimple19, sueltaSimple19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { CajaSimple19, sueltaSimple19 } from \"./indice19\";\n\
         export function usaSimple19() { return CajaSimple19.abreSimple19(1) + sueltaSimple19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::abreSimple19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaSimple19", "src/uso19.ts"), "{v}");
    let v = frio_caliente19he(&dir, "src/base19.ts::sueltaSimple19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaSimple19", "src/uso19.ts"), "{v}");
}

#[test]
fn indice_exporta_importado_con_alias_export_19he() {
    let dir = fixture("19he-alias-export");
    toml19he(&dir);
    escribe19he(&dir, &["src", "base19.ts"], "export function baseAlias19() { return 1; }\n");
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { baseAlias19 } from \"./base19\";\nexport { baseAlias19 as publicaAlias19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { publicaAlias19 } from \"./indice19\";\n\
         export function usaAlias19() { return publicaAlias19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::baseAlias19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaAlias19", "src/uso19.ts"), "{v}");
}

#[test]
fn indice_alias_en_import_y_export_19he() {
    let dir = fixture("19he-alias-import");
    toml19he(&dir);
    escribe19he(&dir, &["src", "base19.ts"], "export function baseAliasImp19() { return 1; }\n");
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { baseAliasImp19 as ligadoAlias19 } from \"./base19\";\nexport { ligadoAlias19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { ligadoAlias19 } from \"./indice19\";\n\
         export function usaAliasImp19() { return ligadoAlias19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::baseAliasImp19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaAliasImp19", "src/uso19.ts"), "{v}");
}

#[test]
fn indice_import_defecto_reexportado_19he() {
    let dir = fixture("19he-import-defecto");
    toml19he(&dir);
    escribe19he(
        &dir,
        &["src", "base19.ts"],
        "export default function baseDefecto19() { return 1; }\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import defecto19 from \"./base19\";\nexport { defecto19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { defecto19 } from \"./indice19\";\n\
         export function usaDefecto19() { return defecto19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::baseDefecto19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaDefecto19", "src/uso19.ts"), "{v}");
}

/// Un módulo entero reexportado (`import * as X …; export { X }`) no se
/// enlaza: una constante hecha con `X.crea()` no es usuaria del resto.
#[test]
fn indice_namespace_reexportado_no_reparte_usos_19he() {
    for (n, sale, entra) in [
        ("nombre", "export { espacio19 };", "import { espacio19 } from \"./indice19\";"),
        ("default", "export default espacio19;", "import espacio19 from \"./indice19\";"),
    ] {
        let dir = fixture(&format!("19he-namespace-{n}"));
        toml19he(&dir);
        escribe19he(
            &dir,
            &["src", "base19.ts"],
            "export function crea19() { return 1; }\nexport function ajena19() { return 2; }\n",
        );
        escribe19he(
            &dir,
            &["src", "indice19.ts"],
            &format!("import * as espacio19 from \"./base19\";\n{sale}\n"),
        );
        escribe19he(
            &dir,
            &["src", "uso19.ts"],
            &format!("{entra}\nexport const hecha19 = espacio19.crea19();\n"),
        );
        let v = frio_caliente19he(&dir, "src/base19.ts:2");
        assert!(
            usos19he(objetivo19he(&v, "src/base19.ts"))
                .iter()
                .all(|u| u["file"] != "src/uso19.ts"),
            "{n}: {v}"
        );
    }
}

#[test]
fn indice_exporta_como_default_19he() {
    let dir = fixture("19he-como-default");
    toml19he(&dir);
    escribe19he(
        &dir,
        &["src", "base19.ts"],
        "export function baseComoDefecto19() { return 1; }\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { baseComoDefecto19 } from \"./base19\";\nexport { baseComoDefecto19 as default };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import defectoComo19 from \"./indice19\";\n\
         export function usaComoDefecto19() { return defectoComo19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::baseComoDefecto19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaComoDefecto19", "src/uso19.ts"), "{v}");
}

#[test]
fn indice_export_default_importado_19he() {
    // `export default X` con X importado nombrado.
    let dir = fixture("19he-export-default");
    toml19he(&dir);
    escribe19he(
        &dir,
        &["src", "base19.ts"],
        "export function baseDefectoPropio19() { return 1; }\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { baseDefectoPropio19 } from \"./base19\";\nexport default baseDefectoPropio19;\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import defectoPropio19 from \"./indice19\";\n\
         export function usaDefectoPropio19() { return defectoPropio19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::baseDefectoPropio19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaDefectoPropio19", "src/uso19.ts"), "{v}");

    // `export default D` con D importado por defecto.
    let dir = fixture("19he-export-default-defecto");
    toml19he(&dir);
    escribe19he(
        &dir,
        &["src", "base19.ts"],
        "export default function baseDefectoRe19() { return 1; }\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import defectoRe19 from \"./base19\";\nexport default defectoRe19;\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import otroDefectoRe19 from \"./indice19\";\n\
         export function usaDefectoRe19() { return otroDefectoRe19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::baseDefectoRe19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaDefectoRe19", "src/uso19.ts"), "{v}");
}

#[test]
fn indice_tipo_importado_reexportado_19he() {
    // `import type` + `export type`.
    let dir = fixture("19he-tipo-sentencia");
    toml19he(&dir);
    escribe19he(
        &dir,
        &["src", "base19.ts"],
        "export type MoldeTipo19 = { valorTipo19: number };\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import type { MoldeTipo19 } from \"./base19\";\nexport type { MoldeTipo19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import type { MoldeTipo19 } from \"./indice19\";\n\
         export function usaTipo19(m: MoldeTipo19) { return m.valorTipo19; }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::MoldeTipo19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaTipo19", "src/uso19.ts"), "{v}");

    // `import { type … }` + `export { … }`.
    let dir = fixture("19he-tipo-especificador");
    toml19he(&dir);
    escribe19he(
        &dir,
        &["src", "base19.ts"],
        "export type MoldeTipoB19 = { valorTipoB19: number };\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { type MoldeTipoB19 } from \"./base19\";\nexport { MoldeTipoB19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import type { MoldeTipoB19 } from \"./indice19\";\n\
         export function usaTipoB19(m: MoldeTipoB19) { return m.valorTipoB19; }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::MoldeTipoB19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaTipoB19", "src/uso19.ts"), "{v}");

    // Import de valor de una interfaz + `export { type … }`.
    let dir = fixture("19he-tipo-export-espec");
    toml19he(&dir);
    escribe19he(
        &dir,
        &["src", "base19.ts"],
        "export interface MarcoTipo19 { valorTipoC19: number }\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { MarcoTipo19 } from \"./base19\";\nexport { type MarcoTipo19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import type { MarcoTipo19 } from \"./indice19\";\n\
         export function usaTipoC19(m: MarcoTipo19) { return m.valorTipoC19; }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::MarcoTipo19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaTipoC19", "src/uso19.ts"), "{v}");
}

#[test]
fn cadena_dos_indices_19he() {
    let dir = fixture("19he-cadena");
    toml19he(&dir);
    escribe19he(&dir, &["src", "base19.ts"], "export function baseCadena19() { return 1; }\n");
    escribe19he(
        &dir,
        &["src", "medio19.ts"],
        "import { baseCadena19 } from \"./base19\";\nexport { baseCadena19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { baseCadena19 } from \"./medio19\";\nexport { baseCadena19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { baseCadena19 } from \"./indice19\";\n\
         export function usaCadena19() { return baseCadena19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::baseCadena19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaCadena19", "src/uso19.ts"), "{v}");
}

#[test]
fn mezcla_export_from_e_import_export_19he() {
    let dir = fixture("19he-mezcla");
    toml19he(&dir);
    escribe19he(&dir, &["src", "baseA19.ts"], "export function baseMezcla19() { return 1; }\n");
    escribe19he(
        &dir,
        &["src", "baseB19.ts"],
        "export function baseMezclaDesde19() { return 2; }\n",
    );
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { baseMezcla19 } from \"./baseA19\";\n\
         export { baseMezcla19 };\n\
         export { baseMezclaDesde19 } from \"./baseB19\";\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { baseMezcla19, baseMezclaDesde19 } from \"./indice19\";\n\
         export function usaMezcla19() { return baseMezcla19() + baseMezclaDesde19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/baseA19.ts::baseMezcla19");
    let t = objetivo19he(&v, "src/baseA19.ts");
    assert!(tiene19he(t, "usaMezcla19", "src/uso19.ts"), "{v}");
    let v = frio_caliente19he(&dir, "src/baseB19.ts::baseMezclaDesde19");
    let t = objetivo19he(&v, "src/baseB19.ts");
    assert!(tiene19he(t, "usaMezcla19", "src/uso19.ts"), "{v}");
}

#[test]
fn export_local_no_cambia_19he() {
    let dir = fixture("19he-local");
    toml19he(&dir);
    escribe19he(&dir, &["src", "otra19.ts"], "export function localDeclarada19() { return 9; }\n");
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "function localDeclarada19() { return 1; }\nexport { localDeclarada19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { localDeclarada19 } from \"./indice19\";\n\
         export function usaLocal19() { return localDeclarada19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/indice19.ts::localDeclarada19");
    let t = objetivo19he(&v, "src/indice19.ts");
    assert!(tiene19he(t, "usaLocal19", "src/uso19.ts"), "{v}");
    let v = frio_caliente19he(&dir, "src/otra19.ts::localDeclarada19");
    let t = objetivo19he(&v, "src/otra19.ts");
    assert!(sin19he(t, "usaLocal19"), "{v}");
}

#[test]
fn export_no_importado_no_cambia_19he() {
    let dir = fixture("19he-no-importado");
    toml19he(&dir);
    escribe19he(&dir, &["src", "otra19.ts"], "export function fantasma19() { return 9; }\n");
    escribe19he(&dir, &["src", "indice19.ts"], "export { fantasma19 };\n");
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { fantasma19 } from \"./indice19\";\n\
         export function usaFantasma19() { return fantasma19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/otra19.ts::fantasma19");
    let t = objetivo19he(&v, "src/otra19.ts");
    assert!(sin19he(t, "usaFantasma19"), "{v}");
}

#[test]
fn import_externo_reexportado_no_enlaza_local_19he() {
    let dir = fixture("19he-externo");
    toml19he(&dir);
    escribe19he(&dir, &["src", "otra19.ts"], "export function ajenaExterna19() { return 9; }\n");
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { ajenaExterna19 } from \"paqueteajeno19he\";\nexport { ajenaExterna19 };\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { ajenaExterna19 } from \"./indice19\";\n\
         export function usaExterna19() { return ajenaExterna19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/otra19.ts::ajenaExterna19");
    let t = objetivo19he(&v, "src/otra19.ts");
    assert!(sin19he(t, "usaExterna19"), "{v}");
}

#[test]
fn indice_sigue_figurar_sin_duplicar_19he() {
    let dir = fixture("19he-figura");
    toml19he(&dir);
    escribe19he(&dir, &["src", "base19.ts"], "export function baseFigura19() { return 1; }\n");
    escribe19he(
        &dir,
        &["src", "indice19.ts"],
        "import { baseFigura19 } from \"./base19\";\n\
         export { baseFigura19 };\n\
         export function usaPropiaFigura19() { return baseFigura19(); }\n",
    );
    escribe19he(
        &dir,
        &["src", "uso19.ts"],
        "import { baseFigura19 } from \"./indice19\";\n\
         export function usaFigura19() { return baseFigura19(); }\n",
    );
    let v = frio_caliente19he(&dir, "src/base19.ts::baseFigura19");
    let t = objetivo19he(&v, "src/base19.ts");
    assert!(tiene19he(t, "usaFigura19", "src/uso19.ts"), "{v}");
    assert!(tiene19he(t, "usaPropiaFigura19", "src/indice19.ts"), "{v}");
    let del_indice = usos19he(t).iter().filter(|u| u["file"] == "src/indice19.ts").count();
    assert_eq!(del_indice, 1, "{v}");
}

/// Los usos firmes de la pieza de la línea `linea`: archivo y línea.
fn usos_pieza19he(dir: &Dir, linea: usize) -> Vec<(String, u64)> {
    let v = orient19he(dir, &format!("src/piezas.ts:{linea}"), true);
    let mut usos: Vec<(String, u64)> = v["symbol_targets"][0]["uses"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|u| {
            (
                u["file"].as_str().unwrap_or("").to_owned(),
                u["line"].as_u64().unwrap_or(0),
            )
        })
        .collect();
    usos.sort();
    usos.dedup();
    usos
}

/// Dos objetos distintos con la misma clave no se pisan: la primera pieza
/// conserva la línea donde se nombra y a quien usa la constante.
#[test]
fn la_clave_repetida_en_objetos_distintos_no_borra_usos() {
    let formas = [
        ("lista", "[\n  { c: uno },\n  { c: dos },\n]"),
        ("condicional", "Math.random() > 1\n  ? { c: uno }\n  : { c: dos }"),
        ("llamada", "Array.of(\n  { c: uno },\n  { c: dos },\n)"),
        ("envuelta", "([\n  { c: uno },\n  { c: dos },\n] as const)"),
    ];
    for (nombre, valor) in formas {
        let dir = fixture(&format!("19he-claves-{nombre}"));
        toml19he(&dir);
        escribe19he(
            &dir,
            &["src", "piezas.ts"],
            "export function uno() { return 1; }\nexport function dos() { return 2; }\n",
        );
        escribe19he(
            &dir,
            &["src", "tabla.ts"],
            &format!("import {{ uno, dos }} from \"./piezas\";\nexport const tabla = {valor};\n"),
        );
        escribe19he(
            &dir,
            &["src", "uso.ts"],
            "import { tabla } from \"./tabla\";\nexport function corre() { return tabla; }\n",
        );
        for (linea, en_tabla) in [(1, 3), (2, 4)] {
            assert_eq!(
                usos_pieza19he(&dir, linea),
                vec![("src/tabla.ts".to_owned(), en_tabla), ("src/uso.ts".to_owned(), 2)],
                "{nombre}, pieza {linea}"
            );
        }
    }
}

/// Dentro de un mismo objeto la última clave escrita sigue ganando.
#[test]
fn la_clave_repetida_en_el_mismo_objeto_la_gana_la_ultima() {
    let dir = fixture("19he-clave-mismo-objeto");
    toml19he(&dir);
    escribe19he(
        &dir,
        &["src", "piezas.ts"],
        "export function uno() { return 1; }\nexport function dos() { return 2; }\n",
    );
    escribe19he(
        &dir,
        &["src", "tabla.ts"],
        "import { uno, dos } from \"./piezas\";\nexport const tabla = {\n  c: uno,\n  c: dos,\n};\n",
    );
    escribe19he(
        &dir,
        &["src", "uso.ts"],
        "import { tabla } from \"./tabla\";\nexport function corre() { return tabla.c(); }\n",
    );
    let en_uso = |linea| usos_pieza19he(&dir, linea).iter().any(|(f, _)| f == "src/uso.ts");
    assert!(!en_uso(1));
    assert!(en_uso(2));
}
