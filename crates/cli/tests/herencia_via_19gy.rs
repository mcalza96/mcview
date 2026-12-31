//! T-RUST-19GY: `--orient` de un método que redefine a otro de su base
//! no dice «nobody uses» cuando hay llamadas firmes al método base
//! que pueden despachar a la redefinición (`reached_via`), sin contar
//! esas llamadas como usos firmes del hijo. Nombres inventados,
//! proyectos mínimos por lenguaje.

mod common;
use common::*;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn objetivo(ruta: &str, contenido: &str, aguja: &str) -> String {
    objetivo_n(ruta, contenido, aguja, 1)
}

fn objetivo_n(ruta: &str, contenido: &str, aguja: &str, n: usize) -> String {
    let linea = contenido
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(aguja))
        .nth(n - 1)
        .map(|(i, _)| i)
        .unwrap_or_else(|| panic!("{aguja} (#{n}) no está en {ruta}"))
        + 1;
    format!("{ruta}:{linea}")
}

fn proyecto_py(nombre: &str, files: &[(&str, &str)]) -> Dir {
    let dir = fixture(&format!("herencia-via-19gy-{nombre}"));
    for (path, body) in files {
        write(&dir, path, body);
    }
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"python\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    dir
}

/// El (único) `symbol_targets[0]` de `target` en JSON.
fn destino(dir: &Path, target: &str) -> serde_json::Value {
    let answer = json(dir, &["--orient", target, "--no-twins"]);
    answer["symbol_targets"][0].clone()
}

fn linea_de(contenido: &str, aguja: &str, n: usize) -> usize {
    contenido
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(aguja))
        .nth(n - 1)
        .map(|(i, _)| i + 1)
        .unwrap_or_else(|| panic!("{aguja} (#{n}) no está"))
}

/// `--json` con la caché derivada activada (devolución 4): a
/// diferencia de `common::json` (`MCVIEW_EXTRACT_NO_CACHE=1`, siempre
/// frío), la primera corrida escribe `.mcview` y la segunda lee el
/// grafo del disco. Patrón de `orient_impact_19gm.rs`.
fn json_con_cache(dir: &Path, args: &[&str]) -> serde_json::Value {
    let out = Command::new(bin())
        .args(args)
        .arg("--json")
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{args:?}: {}", String::from_utf8_lossy(&out.stdout)))
}

/// Texto con la caché activada.
fn run_con_cache(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .current_dir(dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// El `symbol_targets[0]` con la caché activada.
fn destino_con_cache(dir: &Path, target: &str) -> serde_json::Value {
    let answer = json_con_cache(dir, &["--orient", target, "--no-twins"]);
    answer["symbol_targets"][0].clone()
}

/// `reached_via` normalizado (`Null` si no aparece).
fn via_de(st: &serde_json::Value) -> serde_json::Value {
    st.get("reached_via").cloned().unwrap_or(serde_json::Value::Null)
}

/// Varias consultas `mcview_orient` en UN proceso MCP, con la caché
/// activada: devuelve el `reached_via` de cada una, en orden.
fn mcp_sesion_con_cache(
    dir: &Path,
    targets: &[&str],
) -> Vec<serde_json::Value> {
    let mut child = Command::new(bin())
        .arg("--mcp")
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut out = Vec::new();
    for (i, target) in targets.iter().enumerate() {
        let id = (i + 1) as u64;
        writeln!(
            stdin,
            "{}",
            serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                "params": {"name": "mcview_orient",
                           "arguments": {"target": target, "twins": false}}})
        )
        .unwrap();
        loop {
            let mut line = String::new();
            assert!(stdout.read_line(&mut line).unwrap() > 0, "respuesta MCP para {target}");
            let r: serde_json::Value =
                serde_json::from_str(&line).unwrap_or_else(|_| panic!("MCP line: {line}"));
            if r["id"] == id {
                let v: serde_json::Value = serde_json::from_str(
                    r["result"]["content"][0]["text"].as_str().unwrap(),
                )
                .unwrap();
                out.push(via_de(&v["symbol_targets"][0]));
                break;
            }
        }
    }
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    out
}

/// Los nombres de quien llama en `uses` de una entrada de `reached_via`.
fn llamadores(entrada: &serde_json::Value) -> Vec<String> {
    entrada["uses"]
        .as_array()
        .expect("uses de reached_via")
        .iter()
        .map(|u| u["symbol"].as_str().unwrap_or("").to_owned())
        .collect()
}

const BASE_PY: &str = r#"class KabalBase:
    def run_kabal(self):
        return 1
"#;

#[test]
fn python_llamada_por_la_base_llega_al_hijo() {
    let hijo = r#"from base import KabalBase

class KabalHijo(KabalBase):
    def run_kabal(self):
        return 2
    def extra_kabal(self):
        return super().run_kabal()
"#;
    let app = r#"from base import KabalBase

def lanza_kabal(b: KabalBase):
    return b.run_kabal()

def lanza_explicita_kabal(b: KabalBase):
    return KabalBase.run_kabal(b)
"#;
    let dir = proyecto_py(
        "py-base",
        &[("src/base.py", BASE_PY), ("src/hijo.py", hijo), ("src/app.py", app)],
    );
    let target = objetivo("src/hijo.py", hijo, "def run_kabal");
    let st = destino(&dir, &target);
    assert_eq!(st["firm_users"], 0, "{st}");
    assert!(st["uses"].as_array().unwrap().is_empty(), "{st}");
    let via = st["reached_via"].as_array().expect("reached_via presente");
    assert_eq!(via.len(), 1, "{st}");
    assert_eq!(via[0]["symbol"], "run_kabal", "{via:?}");
    assert_eq!(via[0]["owner"], "KabalBase", "{via:?}");
    assert_eq!(via[0]["file"], "src/base.py", "{via:?}");
    assert_eq!(via[0]["total"], 1, "{via:?}");
    // La llamada por la base sí; el `super().run_kabal()` y la
    // llamada explícita `KabalBase.run_kabal(b)` no entran.
    assert_eq!(llamadores(&via[0]), ["lanza_kabal"], "{via:?}");
    assert_eq!(via[0]["uses"][0]["file"], "src/app.py", "{via:?}");
    assert_eq!(via[0]["uses"][0]["product"], true, "{via:?}");

    let (_, texto, _) = run(&dir, &["--orient", &target, "--no-twins"]);
    assert!(!texto.contains("nobody uses this symbol"), "{texto}");
    assert!(texto.contains("firm uses: none written on this class."), "{texto}");
    assert!(
        texto.contains("reached through KabalBase.run_kabal (src/base.py:2): 1 call can run this override:"),
        "{texto}"
    );
    assert!(texto.contains("← lanza_kabal"), "{texto}");
    // La línea de la llamada no vuelve como mención por revisar ni
    // como «different function».
    let menciones = &st["name_mentions"];
    let archivos: Vec<&str> = menciones["files"]
        .as_array()
        .map(|fs| fs.iter().filter_map(|f| f["file"].as_str()).collect())
        .unwrap_or_default();
    assert!(!archivos.contains(&"src/app.py"), "{menciones}");
}

#[test]
fn python_super_solo_no_cuenta() {
    let hijo = r#"from base import KabalBase

class KabalHijo(KabalBase):
    def run_kabal(self):
        return 2
    def extra_kabal(self):
        return super().run_kabal()
"#;
    let dir = proyecto_py("py-super-solo", &[("src/base.py", BASE_PY), ("src/hijo.py", hijo)]);
    let target = objetivo("src/hijo.py", hijo, "def run_kabal");
    let st = destino(&dir, &target);
    assert!(st.get("reached_via").is_none(), "{st}");
    let (_, texto, _) = run(&dir, &["--orient", &target, "--no-twins"]);
    assert!(texto.contains("nobody uses this symbol"), "{texto}");
}

#[test]
fn python_cadena_a_b_c() {
    let a = r#"class KabalA:
    def run_kabal(self):
        return 1
"#;
    let b = r#"from a_kabal import KabalA

class KabalB(KabalA):
    def run_kabal(self):
        return 2
"#;
    let c = r#"from b_kabal import KabalB

class KabalC(KabalB):
    def run_kabal(self):
        return 3
"#;
    let app = r#"from a_kabal import KabalA
from b_kabal import KabalB

def lanza_a_kabal(x: KabalA):
    return x.run_kabal()

def lanza_b_kabal(x: KabalB):
    return x.run_kabal()
"#;
    let dir = proyecto_py(
        "py-abc",
        &[
            ("src/a_kabal.py", a),
            ("src/b_kabal.py", b),
            ("src/c_kabal.py", c),
            ("src/app.py", app),
        ],
    );
    // C: la llamada a B llega a C (entrada B); la de A llega por A.
    // Ninguna se duplica en la entrada equivocada.
    let st_c = destino(&dir, &objetivo("src/c_kabal.py", c, "def run_kabal"));
    let via_c = st_c["reached_via"].as_array().expect("reached_via de C");
    assert_eq!(via_c.len(), 2, "{via_c:?}");
    let por_dueno: std::collections::BTreeMap<&str, Vec<String>> = via_c
        .iter()
        .map(|e| (e["owner"].as_str().unwrap(), llamadores(e)))
        .collect();
    assert_eq!(por_dueno["KabalB"], ["lanza_b_kabal"], "{por_dueno:?}");
    assert_eq!(por_dueno["KabalA"], ["lanza_a_kabal"], "{por_dueno:?}");
    // B: la llamada anotada B es uso firme suyo; por A llega lanza_a.
    let st_b = destino(&dir, &objetivo("src/b_kabal.py", b, "def run_kabal"));
    assert_eq!(st_b["firm_users"], 1, "{st_b}");
    let via_b = st_b["reached_via"].as_array().expect("reached_via de B");
    assert_eq!(via_b.len(), 1, "{via_b:?}");
    assert_eq!(via_b[0]["owner"], "KabalA", "{via_b:?}");
    assert_eq!(llamadores(&via_b[0]), ["lanza_a_kabal"], "{via_b:?}");
}

#[test]
fn python_receptor_en_otra_clase_concreta_no_entra() {
    let hijo = r#"from base import KabalBase

class KabalHijo(KabalBase):
    def run_kabal(self):
        return 2
"#;
    let rama = r#"from base import KabalBase

class KabalRama(KabalBase):
    pass

class KabalAjena:
    def run_kabal(self):
        return 9
"#;
    let app = r#"from base import KabalBase
from rama import KabalRama, KabalAjena
from hijo import KabalHijo

def lanza_base_kabal(b: KabalBase):
    return b.run_kabal()

def lanza_rama_kabal(r: KabalRama):
    return r.run_kabal()

def lanza_ajena_kabal(x: KabalAjena):
    return x.run_kabal()
"#;
    let dir = proyecto_py(
        "py-receptor",
        &[
            ("src/base.py", BASE_PY),
            ("src/hijo.py", hijo),
            ("src/rama.py", rama),
            ("src/app.py", app),
        ],
    );
    let st = destino(&dir, &objetivo("src/hijo.py", hijo, "def run_kabal"));
    let via = st["reached_via"].as_array().expect("reached_via");
    assert_eq!(via.len(), 1, "{via:?}");
    // Solo la llamada anotada a la base: la de la rama hermana (que
    // hereda el método sin redefinirlo) nunca llega al hijo, y la de
    // la clase sin parentesco tampoco.
    assert_eq!(llamadores(&via[0]), ["lanza_base_kabal"], "{via:?}");
}

#[test]
fn python_base_sin_usos_el_hijo_sigue_diciendo_nadie() {
    let hijo = r#"from base import KabalBase

class KabalHijo(KabalBase):
    def run_kabal(self):
        return 2

def suelta_kabal():
    return 5
"#;
    let dir = proyecto_py("py-sin-usos", &[("src/base.py", BASE_PY), ("src/hijo.py", hijo)]);
    let st = destino(&dir, &objetivo("src/hijo.py", hijo, "def run_kabal"));
    assert!(st.get("reached_via").is_none(), "{st}");
    let (_, texto, _) = run(
        &dir,
        &["--orient", &objetivo("src/hijo.py", hijo, "def run_kabal"), "--no-twins"],
    );
    assert!(texto.contains("nobody uses this symbol"), "{texto}");
    // Una función suelta tampoco gana la sección.
    let st2 = destino(&dir, &objetivo("src/hijo.py", hijo, "def suelta_kabal"));
    assert!(st2.get("reached_via").is_none(), "{st2}");
}

#[test]
fn python_doce_usos_tope_terminal_y_json_completo() {
    let hijo = r#"from base import KabalBase

class KabalHijo(KabalBase):
    def run_kabal(self):
        return 2
"#;
    let mut app = String::from("from base import KabalBase\n\n");
    for i in 1..=12 {
        app.push_str(&format!(
            "def lanza_{i:02}_kabal(b: KabalBase):\n    return b.run_kabal()\n\n"
        ));
    }
    let dir = proyecto_py(
        "py-doce",
        &[("src/base.py", BASE_PY), ("src/hijo.py", hijo), ("src/app.py", &app)],
    );
    let target = objetivo("src/hijo.py", hijo, "def run_kabal");
    let st = destino(&dir, &target);
    let via = &st["reached_via"][0];
    assert_eq!(via["total"], 12, "{via:?}");
    assert_eq!(via["uses"].as_array().unwrap().len(), 12, "{via:?}");

    let (_, texto, _) = run(&dir, &["--orient", &target, "--no-twins"]);
    assert!(texto.contains("12 calls can run this override:"), "{texto}");
    assert_eq!(texto.matches("← lanza_").count(), 8, "{texto}");
    assert!(texto.contains("… and 4 more"), "{texto}");
}

#[test]
fn python_frio_y_caliente_salen_igual() {
    let hijo = r#"from base import KabalBase

class KabalHijo(KabalBase):
    def run_kabal(self):
        return 2
"#;
    let app = r#"from base import KabalBase

def lanza_kabal(b: KabalBase):
    return b.run_kabal()
"#;
    let dir = proyecto_py(
        "py-cache",
        &[("src/base.py", BASE_PY), ("src/hijo.py", hijo), ("src/app.py", app)],
    );
    let target = objetivo("src/hijo.py", hijo, "def run_kabal");
    // Devolución 4: caché de verdad — primera sin `.mcview`, segunda
    // y tercera leídas del disco (antes `common::json` forzaba frío
    // siempre y la comparación no veía la diferencia).
    let fria = via_de(&destino_con_cache(&dir, &target));
    let caliente = via_de(&destino_con_cache(&dir, &target));
    let tercera = via_de(&destino_con_cache(&dir, &target));
    assert_eq!(fria, caliente);
    assert_eq!(fria, tercera);
    assert_eq!(fria.as_array().unwrap().len(), 1, "{fria:?}");
}

#[test]
fn typescript_llamada_por_la_base_y_super_fuera() {
    let base = "export class KabalBaseTs {\n  runKabalTs(): number { return 1; }\n}\n";
    let hijo = "import { KabalBaseTs } from \"./base\";\n\n\
                export class KabalHijoTs extends KabalBaseTs {\n\
                \x20 runKabalTs(): number { return 2; }\n\
                \x20 extraKabalTs(): number { return super.runKabalTs(); }\n}\n";
    let app = "import { KabalBaseTs } from \"./base\";\n\
               import { KabalHijoTs } from \"./hijo\";\n\n\
               export function lanzaKabalTs(b: KabalBaseTs): number {\n\
               \x20 return b.runKabalTs();\n}\n\
               export function lanzaConcretoKabalTs(h: KabalHijoTs): number {\n\
               \x20 return h.runKabalTs();\n}\n";
    let dir = fixture("herencia-via-19gy-ts");
    write(&dir, "src/base.ts", base);
    write(&dir, "src/hijo.ts", hijo);
    write(&dir, "src/app.ts", app);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo("src/hijo.ts", hijo, "runKabalTs()");
    let st = destino(&dir, &target);
    // El uso concreto sigue firme; el de la base va aparte. (La clase
    // misma no cuenta como usuaria de su propio método.)
    assert_eq!(st["firm_users"], 1, "{st}");
    let via = st["reached_via"].as_array().expect("reached_via TS");
    assert_eq!(via.len(), 1, "{via:?}");
    assert_eq!(via[0]["owner"], "KabalBaseTs", "{via:?}");
    assert_eq!(llamadores(&via[0]), ["lanzaKabalTs"], "{via:?}");

    let (_, texto, _) = run(&dir, &["--orient", &target, "--no-twins"]);
    assert!(texto.contains("reached through KabalBaseTs.runKabalTs"), "{texto}");
    assert!(!texto.contains("nobody uses this symbol"), "{texto}");
}

#[test]
fn go_embebido_no_despacha_al_hijo() {
    // Devolución 3: una estructura incrustada no despacha a quien la
    // contiene. `Base.Todo` con `b.Run()` siempre ejecuta `Base.Run`,
    // y la interfaz tampoco afirma nada en este grafo: en Go no hay
    // `reached_via` y la respuesta es la de antes de este ticket.
    let app = "package demo\n\n\
               type KabalBaseGo3 struct{}\n\n\
               func (b *KabalBaseGo3) RunKabalGo3() int { return 0 }\n\
               func (b *KabalBaseGo3) TodoKabalGo3() int { return b.RunKabalGo3() }\n\n\
               type KabalHijoGo3 struct{ KabalBaseGo3 }\n\n\
               func (h *KabalHijoGo3) RunKabalGo3() int { return 1 }\n\n\
               func UsaKabalGo3(b *KabalBaseGo3) int { return b.RunKabalGo3() }\n\n\
               type CorreKabalGo3 interface{ RunKabalGo3() int }\n\n\
               func PorKabalGo3(c CorreKabalGo3) int { return c.RunKabalGo3() }\n";
    let dir = fixture("herencia-via-19gy-go3");
    write(&dir, "src/app.go", app);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"go\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo("src/app.go", app, "func (h *KabalHijoGo3) RunKabalGo3");
    let st = destino(&dir, &target);
    assert!(st.get("reached_via").is_none(), "{st}");
    let (_, texto, _) = run(&dir, &["--orient", &target, "--no-twins"]);
    assert!(!texto.contains("reached through"), "{texto}");
    assert!(!texto.contains("can run this override"), "{texto}");
}

#[test]
fn rust_trait_llega_a_las_impls_y_lo_calificado_no() {
    let lib = r#"pub trait KabalRunRs {
    fn run_kabal_rs(&self) -> i32;
}
pub struct KabalStructRs;
impl KabalRunRs for KabalStructRs {
    fn run_kabal_rs(&self) -> i32 { 2 }
}
pub struct KabalOtraRs;
impl KabalRunRs for KabalOtraRs {
    fn run_kabal_rs(&self) -> i32 { 3 }
}
pub fn lanza_dyn_kabal(b: &dyn KabalRunRs) -> i32 {
    b.run_kabal_rs()
}
pub fn lanza_gen_kabal<T: KabalRunRs>(b: &T) -> i32 {
    b.run_kabal_rs()
}
pub fn lanza_ufcs_kabal(b: &dyn KabalRunRs) -> i32 {
    KabalRunRs::run_kabal_rs(b)
}
pub fn lanza_calificada_kabal(b: &KabalStructRs) -> i32 {
    KabalStructRs::run_kabal_rs(b)
}
"#;
    let dir = fixture("herencia-via-19gy-rs");
    write(&dir, "src/lib.rs", lib);
    write(&dir, "Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    // La impl de KabalStructRs: las tres llamadas por el trait llegan;
    // la calificada a KabalStructRs es uso firme suyo, no va aquí.
    let target_struct = objetivo("src/lib.rs", lib, "fn run_kabal_rs(&self) -> i32 { 2 }");
    let st = destino(&dir, &target_struct);
    let via = st["reached_via"].as_array().expect("reached_via Rust (struct)");
    assert_eq!(via.len(), 1, "{via:?}");
    assert_eq!(via[0]["owner"], "KabalRunRs", "{via:?}");
    let mut quienes = llamadores(&via[0]);
    quienes.sort();
    assert_eq!(
        quienes,
        ["lanza_dyn_kabal", "lanza_gen_kabal", "lanza_ufcs_kabal"],
        "{via:?}"
    );
    // La otra impl recibe las mismas tres; la calificada no aparece.
    let target_otra = objetivo("src/lib.rs", lib, "fn run_kabal_rs(&self) -> i32 { 3 }");
    let st2 = destino(&dir, &target_otra);
    let via2 = st2["reached_via"].as_array().expect("reached_via Rust (otra)");
    assert_eq!(via2.len(), 1, "{via2:?}");
    let mut quienes2 = llamadores(&via2[0]);
    quienes2.sort();
    assert_eq!(
        quienes2,
        ["lanza_dyn_kabal", "lanza_gen_kabal", "lanza_ufcs_kabal"],
        "{via2:?}"
    );
    // El método del trait no redefine nada: sin la sección.
    let target_trait = objetivo_n("src/lib.rs", lib, "fn run_kabal_rs", 1);
    let st3 = destino(&dir, &target_trait);
    assert!(st3.get("reached_via").is_none(), "{st3}");

    let (_, texto, _) = run(&dir, &["--orient", &target_struct, "--no-twins"]);
    assert!(texto.contains("reached through KabalRunRs.run_kabal_rs"), "{texto}");
}

#[test]
fn mcp_trae_reached_via() {
    let hijo = r#"from base import KabalBase

class KabalHijo(KabalBase):
    def run_kabal(self):
        return 2
"#;
    let app = r#"from base import KabalBase

def lanza_kabal(b: KabalBase):
    return b.run_kabal()
"#;
    let dir = proyecto_py(
        "py-mcp",
        &[("src/base.py", BASE_PY), ("src/hijo.py", hijo), ("src/app.py", app)],
    );
    let target = objetivo("src/hijo.py", hijo, "def run_kabal");
    let answer = mcp(
        &dir,
        "mcview_orient",
        serde_json::json!({"target": target, "twins": false}),
    );
    let st = &answer["symbol_targets"][0];
    let via = st["reached_via"].as_array().expect("reached_via en MCP");
    assert_eq!(llamadores(&via[0]), ["lanza_kabal"], "{via:?}");
    // Con `full: true` sigue completo.
    let answer_full = mcp(
        &dir,
        "mcview_orient",
        serde_json::json!({"target": target, "twins": false, "full": true}),
    );
    let via_full =
        answer_full["symbol_targets"][0]["reached_via"].as_array().expect("reached_via full");
    assert_eq!(via_full, via);
}

// T-RUST-19GY devolución 1: mencionar un tipo no es heredarlo. Si una
// clase solo nombra a otra (un campo anotado, un parámetro), el método
// homónimo de la nombrada no es su base y sus llamadas no llegan aquí.

#[test]
fn python_solo_mencion_no_es_herencia() {
    let cara = r#"class KabalCara:
    def to_dict_kabal(self):
        return {"cara": 1}
"#;
    let resultado = r#"from cara_kabal import KabalCara

class KabalResultado:
    caras: list[KabalCara]

    def to_dict_kabal(self):
        return {"resultados": 2}
"#;
    let app = r#"from cara_kabal import KabalCara

def lanza_kabal(c: KabalCara):
    return c.to_dict_kabal()
"#;
    let dir = proyecto_py(
        "py-mencion",
        &[
            ("src/cara_kabal.py", cara),
            ("src/resultado_kabal.py", resultado),
            ("src/app.py", app),
        ],
    );
    let target = objetivo("src/resultado_kabal.py", resultado, "def to_dict_kabal");
    let st = destino(&dir, &target);
    assert!(st.get("reached_via").is_none(), "{st}");
    let (_, texto, _) = run(&dir, &["--orient", &target, "--no-twins"]);
    assert!(texto.contains("nobody uses this symbol"), "{texto}");
    // Frío (blob recién escrito) y caliente (leído del blob) dan lo
    // mismo: ninguno de los dos inventa la entrada. La segunda y la
    // tercera consulta van con la caché activada (devolución 4).
    let fria = destino_con_cache(&dir, &target);
    let caliente = destino_con_cache(&dir, &target);
    assert!(fria.get("reached_via").is_none(), "{fria}");
    assert!(caliente.get("reached_via").is_none(), "{caliente}");
}

#[test]
fn typescript_solo_mencion_no_es_herencia() {
    let cara = "export class KabalCaraTs {\n  toDictKabalTs(): number { return 1; }\n}\n";
    let resultado = "import { KabalCaraTs } from \"./cara\";\n\n\
                     export class KabalResultadoTs {\n\
                     \x20 caras: KabalCaraTs[];\n\
                     \x20 toDictKabalTs(): number { return 2; }\n}\n";
    let app = "import { KabalCaraTs } from \"./cara\";\n\n\
               export function lanzaKabalTs(c: KabalCaraTs): number {\n\
               \x20 return c.toDictKabalTs();\n}\n";
    let dir = fixture("herencia-via-19gy-ts-mencion");
    write(&dir, "src/cara.ts", cara);
    write(&dir, "src/resultado.ts", resultado);
    write(&dir, "src/app.ts", app);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo("src/resultado.ts", resultado, "toDictKabalTs()");
    let st = destino(&dir, &target);
    assert!(st.get("reached_via").is_none(), "{st}");
    let (_, texto, _) = run(&dir, &["--orient", &target, "--no-twins"]);
    assert!(!texto.contains("reached through KabalCaraTs"), "{texto}");
}

#[test]
fn rust_mencion_en_un_campo_no_es_herencia() {
    let lib = r#"pub struct KabalCaraRs;
impl KabalCaraRs {
    pub fn to_dict_kabal_rs(&self) -> i32 { 1 }
}
pub struct KabalResultadoRs {
    pub caras: Vec<KabalCaraRs>,
}
impl KabalResultadoRs {
    pub fn to_dict_kabal_rs(&self) -> i32 { 2 }
}
pub fn lanza_kabal_rs(c: &KabalCaraRs) -> i32 {
    c.to_dict_kabal_rs()
}
"#;
    let dir = fixture("herencia-via-19gy-rs-mencion");
    write(&dir, "src/lib.rs", lib);
    write(&dir, "Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo("src/lib.rs", lib, "fn to_dict_kabal_rs(&self) -> i32 { 2 }");
    let st = destino(&dir, &target);
    assert!(st.get("reached_via").is_none(), "{st}");
}

#[test]
fn rust_trait_que_nombra_un_tipo_no_lo_toma_por_base() {
    // El trait nombra a KabalCaraRs en una firma; eso no hace a Cara
    // base de Resultado: la única entrada legítima es por el trait.
    let lib = r#"pub trait KabalRunRs {
    fn run_kabal_rs(&self, c: KabalCaraRs) -> i32;
}
pub struct KabalCaraRs;
impl KabalRunRs for KabalCaraRs {
    fn run_kabal_rs(&self, _c: KabalCaraRs) -> i32 { 1 }
}
pub struct KabalResultadoRs;
impl KabalRunRs for KabalResultadoRs {
    fn run_kabal_rs(&self, _c: KabalCaraRs) -> i32 { 2 }
}
pub fn lanza_kabal_rs(b: &dyn KabalRunRs, c: &KabalCaraRs) -> i32 {
    b.run_kabal_rs(c.clone())
}
"#;
    let dir = fixture("herencia-via-19gy-rs-trait-mencion");
    write(&dir, "src/lib.rs", lib);
    write(&dir, "Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo("src/lib.rs", lib, "fn run_kabal_rs(&self, _c: KabalCaraRs) -> i32 { 2 }");
    let st = destino(&dir, &target);
    let via = st["reached_via"].as_array().expect("reached_via por el trait");
    assert_eq!(via.len(), 1, "{st}");
    assert_eq!(via[0]["owner"], "KabalRunRs", "{via:?}");
    assert_eq!(llamadores(&via[0]), ["lanza_kabal_rs"], "{via:?}");
}

#[test]
fn rust_trait_que_nombra_a_otro_trait_no_es_su_hijo() {
    // Dos traits con el mismo método; la firma de uno nombra al otro.
    // Nombrarlo no es heredarlo: el método del primer trait no llega
    // por el segundo.
    let lib = r#"pub trait KabalCaraRs {
    fn run_kabal_rs(&self) -> i32;
}
pub trait KabalRunRs {
    fn run_kabal_rs(&self, c: &dyn KabalCaraRs) -> i32;
}
pub struct KabalResultadoRs;
impl KabalRunRs for KabalResultadoRs {
    fn run_kabal_rs(&self, _c: &dyn KabalCaraRs) -> i32 { 2 }
}
pub fn lanza_kabal_rs(c: &dyn KabalCaraRs) -> i32 {
    c.run_kabal_rs()
}
"#;
    let dir = fixture("herencia-via-19gy-rs-trait-nombra-trait");
    write(&dir, "src/lib.rs", lib);
    write(&dir, "Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo_n("src/lib.rs", lib, "fn run_kabal_rs", 2);
    let st = destino(&dir, &target);
    assert!(st.get("reached_via").is_none(), "{st}");
}

#[test]
fn python_bases_homonimas_en_modulos_distintos_no_se_mezclan() {
    let base_a = r#"class KabalBaseHom:
    def run_kabal(self):
        return 1
"#;
    let base_b = r#"class KabalBaseHom:
    def run_kabal(self):
        return 9
"#;
    let hijo = r#"from pa_kabal import KabalBaseHom

class KabalHijoHom(KabalBaseHom):
    def run_kabal(self):
        return 2
"#;
    let app = r#"from pa_kabal import KabalBaseHom as KabalBaseA
from pb_kabal import KabalBaseHom as KabalBaseB

def lanza_a_kabal(b: KabalBaseA):
    return b.run_kabal()

def lanza_b_kabal(b: KabalBaseB):
    return b.run_kabal()
"#;
    let dir = proyecto_py(
        "py-homonimas",
        &[
            ("src/pa_kabal.py", base_a),
            ("src/pb_kabal.py", base_b),
            ("src/hijo_kabal.py", hijo),
            ("src/app.py", app),
        ],
    );
    let target = objetivo("src/hijo_kabal.py", hijo, "def run_kabal");
    let st = destino(&dir, &target);
    let via = st["reached_via"].as_array().expect("reached_via por la base A");
    assert_eq!(via.len(), 1, "{st}");
    assert_eq!(via[0]["owner"], "KabalBaseHom", "{via:?}");
    assert_eq!(via[0]["file"], "src/pa_kabal.py", "{via:?}");
    assert_eq!(llamadores(&via[0]), ["lanza_a_kabal"], "{via:?}");
}

// T-RUST-19GY devolución 2: un objeto construido justo con la clase
// base (`x = Base()`) nunca corre la redefinición del hijo, y una
// llamada escrita por la clase a través de su módulo
// (`modulo.Base.m(self)`) va justo a la base, igual que `Base.m(self)`.

#[test]
fn python_objeto_construido_y_clase_por_modulo_no_llegan_al_hijo() {
    let base = r#"class KabalBase:
    def run_kabal(self):
        return 1
"#;
    let hijo = r#"from paq_kabal.base_kabal import KabalBase

class KabalHijo(KabalBase):
    def run_kabal(self):
        return 2
"#;
    let app = r#"import paq_kabal.base_kabal
from paq_kabal import base_kabal
from paq_kabal.base_kabal import KabalBase

def crea_kabal():
    x = KabalBase()
    return x.run_kabal()

def directo_kabal(b):
    return base_kabal.KabalBase.run_kabal(b)

def directo_paq_kabal(b):
    return paq_kabal.base_kabal.KabalBase.run_kabal(b)

def anotada_kabal(b: KabalBase):
    return b.run_kabal()

def ambas_kabal(b: KabalBase = None):
    y = b or KabalBase()
    return y.run_kabal()

class DuenoKabal:
    def __init__(self):
        self.b_kabal = KabalBase()
    def va_kabal(self):
        return self.b_kabal.run_kabal()
"#;
    let dir = proyecto_py(
        "py-dev2",
        &[
            ("src/paq_kabal/__init__.py", ""),
            ("src/paq_kabal/base_kabal.py", base),
            ("src/hijo_kabal.py", hijo),
            ("src/app_kabal.py", app),
        ],
    );
    // Las llamadas de crea/directo sí son usos firmes del método de
    // la base (no es que no se resuelvan): solo quedan fuera de
    // `reached_via` del hijo.
    let st_base = destino(&dir, &objetivo("src/paq_kabal/base_kabal.py", base, "def run_kabal"));
    let firmes_base: Vec<&str> = st_base["uses"]
        .as_array()
        .expect("uses de la base")
        .iter()
        .filter_map(|u| u["symbol"].as_str())
        .collect();
    assert!(firmes_base.contains(&"crea_kabal"), "{st_base}");
    assert!(firmes_base.contains(&"directo_kabal"), "{st_base}");
    assert!(firmes_base.contains(&"directo_paq_kabal"), "{st_base}");
    assert!(firmes_base.contains(&"anotada_kabal"), "{st_base}");
    assert!(firmes_base.contains(&"va_kabal"), "{st_base}");

    let target = objetivo("src/hijo_kabal.py", hijo, "def run_kabal");
    let st = destino(&dir, &target);
    assert_eq!(st["firm_users"], 0, "{st}");
    let via = st["reached_via"].as_array().expect("reached_via presente");
    assert_eq!(via.len(), 1, "{via:?}");
    let mut quienes = llamadores(&via[0]);
    quienes.sort();
    // `ambas` solo entra si hoy se resuelve a la base (ver la lista
    // de firmes de arriba); lo seguro es anotada y va, nunca las
    // construidas exactas ni las directas por la clase/módulo.
    quienes.retain(|q| q != "ambas_kabal");
    assert_eq!(quienes, ["anotada_kabal", "va_kabal"], "{via:?}");
    // Frío (recién construido) y caliente (leído del caché) dan lo
    // mismo, con las exactas ya fuera en el blob. Devolución 4: con
    // la caché activada, segunda y tercera consulta.
    let fria = destino_con_cache(&dir, &target);
    let caliente = destino_con_cache(&dir, &target);
    assert_eq!(fria["reached_via"], st["reached_via"], "{fria}");
    assert_eq!(caliente["reached_via"], st["reached_via"], "{caliente}");
}

#[test]
fn python_reasignacion_mixta_sigue_llegando_al_hijo() {
    let hijo = r#"from base import KabalBase

class KabalHijo(KabalBase):
    def run_kabal(self):
        return 2
"#;
    let app = r#"from base import KabalBase

def otra_kabal() -> KabalBase:
    return KabalBase()

def mixta_kabal():
    x = KabalBase()
    x = otra_kabal()
    return x.run_kabal()

def de_lista_kabal():
    for x in [KabalBase(), KabalBase()]:
        return x.run_kabal()
"#;
    let dir = proyecto_py(
        "py-dev2-mixta",
        &[("src/base.py", BASE_PY), ("src/hijo.py", hijo), ("src/app.py", app)],
    );
    let target = objetivo("src/hijo.py", hijo, "def run_kabal");
    let st = destino(&dir, &target);
    let via = st["reached_via"].as_array().expect("reached_via presente");
    assert_eq!(via.len(), 1, "{via:?}");
    let mut quienes = llamadores(&via[0]);
    quienes.sort();
    // La reasignación mixta entra (no todas construyen); el recorrido
    // de una lista construida solo con la base no entra.
    assert_eq!(quienes, ["mixta_kabal"], "{via:?}");
}

#[test]
fn typescript_objeto_construido_y_clase_por_modulo_no_llegan_al_hijo() {
    let base = "export class KabalBaseTs {\n  runKabalTs(): number { return 1; }\n}\n";
    let hijo = "import { KabalBaseTs } from \"./base\";\n\n\
                export class KabalHijoTs extends KabalBaseTs {\n\
                \x20 runKabalTs(): number { return 2; }\n}\n";
    let app = "import { KabalBaseTs } from \"./base\";\n\
               import * as baseNsKabal from \"./base\";\n\n\
               export function creaKabalTs(): number {\n\
               \x20 const x = new KabalBaseTs();\n\x20 return x.runKabalTs();\n}\n\
               export function directoKabalTs(b: KabalBaseTs): number {\n\
               \x20 return baseNsKabal.KabalBaseTs.runKabalTs(b);\n}\n\
               export function anotadaKabalTs(b: KabalBaseTs): number {\n\
               \x20 return b.runKabalTs();\n}\n\
               export function ambasKabalTs(b: KabalBaseTs | null = null): number {\n\
               \x20 const y = b ?? new KabalBaseTs();\n\x20 return y.runKabalTs();\n}\n\
               export function otraKabalTs(): KabalBaseTs { return new KabalBaseTs(); }\n\
               export function mixtaKabalTs(): number {\n\
               \x20 let x = new KabalBaseTs();\n\x20 x = otraKabalTs();\n\
               \x20 return x.runKabalTs();\n}\n\
               export class DuenoKabalTs {\n\
               \x20 bKabalTs = new KabalBaseTs();\n\
               \x20 vaKabalTs(): number { return this.bKabalTs.runKabalTs(); }\n}\n";
    let dir = fixture("herencia-via-19gy-ts-dev2");
    write(&dir, "src/base.ts", base);
    write(&dir, "src/hijo.ts", hijo);
    write(&dir, "src/app.ts", app);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo("src/hijo.ts", hijo, "runKabalTs()");
    let st = destino(&dir, &target);
    let via = st["reached_via"].as_array().expect("reached_via TS");
    assert_eq!(via.len(), 1, "{via:?}");
    assert_eq!(via[0]["owner"], "KabalBaseTs", "{via:?}");
    let mut quienes = llamadores(&via[0]);
    quienes.sort();
    assert_eq!(
        quienes,
        ["ambasKabalTs", "anotadaKabalTs", "mixtaKabalTs", "vaKabalTs"],
        "{via:?}"
    );
    // Frío = caliente: la segunda y la tercera lectura van por el
    // caché (devolución 4: `common::json` forzaba siempre el frío).
    let fria = destino_con_cache(&dir, &target);
    let caliente = destino_con_cache(&dir, &target);
    assert_eq!(fria["reached_via"], st["reached_via"], "{fria}");
    assert_eq!(caliente["reached_via"], st["reached_via"], "{caliente}");
}

// T-RUST-19GY devolución 3: si el método que contiene la llamada
// sobre el propio objeto está redefinido en la clase destino (o en
// una clase de su cadena anterior a la dueña), la llamada no llega,
// salvo que la redefición llame a la versión de la base
// (`super().m()`, `super.m()`, `Base.m(self)`). Sobre otro objeto
// la llamada no cambia.

#[test]
fn python_contenedor_redefinido_no_llega_y_super_si() {
    let app = r#"class KabalBase3:
    def todo_kabal3(self):
        return self.run_kabal3()
    def otro_kabal3(self):
        return self.run_kabal3()
    def con_super_kabal3(self):
        return self.run_kabal3()
    def run_kabal3(self):
        return 0

class KabalHijo3(KabalBase3):
    def todo_kabal3(self):
        return 5
    def con_super_kabal3(self):
        return super().con_super_kabal3()
    def run_kabal3(self):
        return 1
"#;
    let dir = proyecto_py("py-dev3", &[("src/app.py", app)]);
    let target = objetivo_n("src/app.py", app, "def run_kabal3", 2);
    let st = destino(&dir, &target);
    assert_eq!(st["firm_users"], 0, "{st}");
    let via = st["reached_via"].as_array().expect("reached_via presente");
    assert_eq!(via.len(), 1, "{via:?}");
    let mut quienes = llamadores(&via[0]);
    quienes.sort();
    // `todo` no llega (Hijo lo redefine sin llamar a la base);
    // `otro` y `con_super` (con su `super().con_super()`) sí.
    assert_eq!(quienes, ["con_super_kabal3", "otro_kabal3"], "{via:?}");
    assert_eq!(via[0]["total"], 2, "{via:?}");
    // Frío = caliente, con la caché activada (devolución 4).
    let fria = destino_con_cache(&dir, &target);
    let caliente = destino_con_cache(&dir, &target);
    assert_eq!(fria["reached_via"], st["reached_via"], "{fria}");
    assert_eq!(caliente["reached_via"], st["reached_via"], "{caliente}");
}

#[test]
fn python_llamada_sobre_otro_objeto_no_cambia() {
    let app = r#"class KabalBase3:
    def todo_kabal3(self, otra_kabal3: "KabalBase3"):
        return otra_kabal3.run_kabal3()
    def run_kabal3(self):
        return 0

class KabalHijo3(KabalBase3):
    def todo_kabal3(self, otra_kabal3=None):
        return 5
    def run_kabal3(self):
        return 1
"#;
    let dir = proyecto_py("py-dev3-otro", &[("src/app.py", app)]);
    let target = objetivo_n("src/app.py", app, "def run_kabal3", 2);
    let st = destino(&dir, &target);
    let via = st["reached_via"].as_array().expect("reached_via presente");
    assert_eq!(via.len(), 1, "{via:?}");
    // Aunque `todo` está redefinido en el hijo, la llamada va sobre
    // otro objeto anotado con la base: puede ser un hijo pasado ahí.
    assert_eq!(llamadores(&via[0]), ["todo_kabal3"], "{via:?}");
}

#[test]
fn python_tres_niveles_el_intermedio_redefine_todo() {
    let a = r#"class KabalA3:
    def todo_kabal3(self):
        return self.run_kabal3()
    def run_kabal3(self):
        return 0
"#;
    let b = r#"from a_kabal3 import KabalA3

class KabalB3(KabalA3):
    def todo_kabal3(self):
        return self.run_kabal3()
"#;
    let c = r#"from b_kabal3 import KabalB3

class KabalC3(KabalB3):
    def run_kabal3(self):
        return 3
"#;
    let dir = proyecto_py(
        "py-dev3-abc",
        &[("src/a_kabal3.py", a), ("src/b_kabal3.py", b), ("src/c_kabal3.py", c)],
    );
    let st = destino(&dir, &objetivo("src/c_kabal3.py", c, "def run_kabal3"));
    let via = st["reached_via"].as_array().expect("reached_via de C");
    assert_eq!(via.len(), 1, "{via:?}");
    // Solo llega la `self.run()` de `B.todo`: con un `C` nunca corre
    // `A.todo` porque `B` lo redefine.
    assert_eq!(llamadores(&via[0]), ["todo_kabal3"], "{via:?}");
    assert_eq!(via[0]["uses"][0]["file"], "src/b_kabal3.py", "{via:?}");
    assert_eq!(via[0]["total"], 1, "{via:?}");
}

#[test]
fn typescript_contenedor_redefinido_no_llega_y_super_si() {
    let base = "export class KabalBase3Ts {\n\
                \x20 todoKabal3Ts(): number { return this.runKabal3Ts(); }\n\
                \x20 otroKabal3Ts(): number { return this.runKabal3Ts(); }\n\
                \x20 conSuperKabal3Ts(): number { return this.runKabal3Ts(); }\n\
                \x20 runKabal3Ts(): number { return 0; }\n}\n";
    let hijo = "import { KabalBase3Ts } from \"./base\";\n\n\
                export class KabalHijo3Ts extends KabalBase3Ts {\n\
                \x20 todoKabal3Ts(): number { return 5; }\n\
                \x20 conSuperKabal3Ts(): number { return super.conSuperKabal3Ts(); }\n\
                \x20 runKabal3Ts(): number { return 1; }\n}\n";
    let app = "import { KabalBase3Ts } from \"./base\";\n\n\
               export function sueltaKabal3Ts(b: KabalBase3Ts): number {\n\
               \x20 return b.runKabal3Ts();\n}\n";
    let dir = fixture("herencia-via-19gy-ts-dev3");
    write(&dir, "src/base.ts", base);
    write(&dir, "src/hijo.ts", hijo);
    write(&dir, "src/app.ts", app);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo_n("src/hijo.ts", hijo, "runKabal3Ts()", 1);
    let st = destino(&dir, &target);
    let via = st["reached_via"].as_array().expect("reached_via TS");
    assert_eq!(via.len(), 1, "{via:?}");
    let mut quienes = llamadores(&via[0]);
    quienes.sort();
    assert_eq!(
        quienes,
        ["conSuperKabal3Ts", "otroKabal3Ts", "sueltaKabal3Ts"],
        "{via:?}"
    );
    // Frío = caliente, con la caché activada (devolución 4).
    let fria = destino_con_cache(&dir, &target);
    let caliente = destino_con_cache(&dir, &target);
    assert_eq!(fria["reached_via"], st["reached_via"], "{fria}");
    assert_eq!(caliente["reached_via"], st["reached_via"], "{caliente}");
}

#[test]
fn rust_trait_por_defecto_redefinido_no_llega() {
    let lib = r#"pub trait KabalRun3Rs {
    fn run_kabal3_rs(&self) -> i32 { 0 }
    fn todo_kabal3_rs(&self) -> i32 { self.run_kabal3_rs() }
}
pub struct KabalStruct3Rs;
impl KabalRun3Rs for KabalStruct3Rs {
    fn run_kabal3_rs(&self) -> i32 { 2 }
    fn todo_kabal3_rs(&self) -> i32 { 5 }
}
pub struct KabalOtra3Rs;
impl KabalRun3Rs for KabalOtra3Rs {
    fn run_kabal3_rs(&self) -> i32 { 3 }
}
pub fn suelta_kabal3_rs(b: &dyn KabalRun3Rs) -> i32 {
    b.run_kabal3_rs()
}
"#;
    let dir = fixture("herencia-via-19gy-rs-dev3");
    write(&dir, "src/lib.rs", lib);
    write(&dir, "Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    // La impl que redefine `todo`: el método por defecto del trait
    // nunca corre sobre ella, así que su `self.run()` no llega.
    let target_struct = objetivo("src/lib.rs", lib, "fn run_kabal3_rs(&self) -> i32 { 2 }");
    let st = destino(&dir, &target_struct);
    let via = st["reached_via"].as_array().expect("reached_via Rust (struct)");
    assert_eq!(llamadores(&via[0]), ["suelta_kabal3_rs"], "{via:?}");
    // La otra impl no redefine `todo`: el por defecto sí corre sobre
    // ella y su llamada llega.
    let target_otra = objetivo("src/lib.rs", lib, "fn run_kabal3_rs(&self) -> i32 { 3 }");
    let st2 = destino(&dir, &target_otra);
    let via2 = st2["reached_via"].as_array().expect("reached_via Rust (otra)");
    let mut quienes2 = llamadores(&via2[0]);
    quienes2.sort();
    assert_eq!(quienes2, ["suelta_kabal3_rs", "todo_kabal3_rs"], "{via2:?}");
    // Frío = caliente con la caché activada (devolución 4).
    let fria = destino_con_cache(&dir, &target_struct);
    let caliente = destino_con_cache(&dir, &target_struct);
    assert_eq!(fria["reached_via"], st["reached_via"], "{fria}");
    assert_eq!(caliente["reached_via"], st["reached_via"], "{caliente}");
}

// T-RUST-19GY devolución 4: con el grafo leído del caché, las filas
// de `super().m()` (destino: la versión superior del método
// contenedor) no entraban en el subconjunto cargado y la llamada se
// cortaba por falta de dato. Ejemplo del ticket, con nombres
// inventados: `super().__init__()` de tres niveles, `super()` en
// varias líneas, `y = super().m(x)`, `Base.m(self, x)` y
// `super(F, self).__init__()`, en frío y en caliente. `G` redefine
// `adelante` sin llamar a la base y `H` redefine `__init__` sin
// llamar a la base: esas sí se cortan, también en caliente.

const DEV4_PY: &str = r#"class KabalA4:
    def __init__(self):
        self.carga_k4()
    def adelante_k4(self, x):
        return self.antes_k4(x)
    def carga_k4(self):
        return 0
    def antes_k4(self, x):
        return x
class KabalB4(KabalA4):
    def __init__(self, z):
        super().__init__()
class KabalC4(KabalB4):
    def __init__(self, *args, **kw):
        super().__init__(*args)
    def carga_k4(self):
        return 1
    def antes_k4(self, x):
        return 2
    def adelante_k4(self, x):
        return super().adelante_k4(
            x,
        )
class KabalD4(KabalA4):
    def adelante_k4(self, x):
        y = super().adelante_k4(x)
        return y
    def antes_k4(self, x):
        return 3
class KabalE4(KabalA4):
    def adelante_k4(self, x):
        KabalA4.adelante_k4(self, x)
    def antes_k4(self, x):
        return 4
class KabalF4(KabalA4):
    def __init__(self):
        super(KabalF4, self).__init__()
    def carga_k4(self):
        return 5
class KabalG4(KabalA4):
    def adelante_k4(self, x):
        return 9
    def antes_k4(self, x):
        return 6
class KabalH4(KabalA4):
    def __init__(self):
        pass
    def carga_k4(self):
        return 7
"#;

#[test]
fn python_super_tres_niveles_y_variantes_frio_y_caliente() {
    let dir = proyecto_py("py-dev4", &[("src/m_k4.py", DEV4_PY)]);
    let archivo = "src/m_k4.py";
    let c_antes = objetivo_n(archivo, DEV4_PY, "def antes_k4", 2);
    let d_antes = objetivo_n(archivo, DEV4_PY, "def antes_k4", 3);
    let e_antes = objetivo_n(archivo, DEV4_PY, "def antes_k4", 4);
    let g_antes = objetivo_n(archivo, DEV4_PY, "def antes_k4", 5);
    let c_carga = objetivo_n(archivo, DEV4_PY, "def carga_k4", 2);
    let f_carga = objetivo_n(archivo, DEV4_PY, "def carga_k4", 3);
    let h_carga = objetivo_n(archivo, DEV4_PY, "def carga_k4", 4);
    let linea_antes = linea_de(DEV4_PY, "return self.antes_k4(x)", 1);
    let linea_carga = linea_de(DEV4_PY, "self.carga_k4()", 1);

    // Primera consulta: sin `.mcview` (fría). `super()` de tres
    // niveles escrito en varias líneas: la llamada llega.
    let fria_c = destino_con_cache(&dir, &c_antes);
    let via_c = fria_c["reached_via"].as_array().expect("reached_via C fría");
    assert_eq!(via_c.len(), 1, "{via_c:?}");
    assert_eq!(via_c[0]["owner"], "KabalA4", "{via_c:?}");
    assert_eq!(via_c[0]["total"], 1, "{via_c:?}");
    assert_eq!(llamadores(&via_c[0]), ["adelante_k4"], "{via_c:?}");
    assert_eq!(via_c[0]["uses"][0]["file"], archivo, "{via_c:?}");
    assert_eq!(via_c[0]["uses"][0]["line"], linea_antes, "{via_c:?}");

    // Cruzada en caliente: otro símbolo en un proceso nuevo, con el
    // grafo ya leído del disco. `y = super().adelante_k4(x)` (D) y
    // `KabalA4.adelante_k4(self, x)` (E) llegan igual.
    for (target, quien) in [(&d_antes, "D"), (&e_antes, "E")] {
        let caliente = destino_con_cache(&dir, target);
        let via = caliente["reached_via"]
            .as_array()
            .unwrap_or_else(|| panic!("reached_via {quien} caliente: {caliente}"));
        assert_eq!(llamadores(&via[0]), ["adelante_k4"], "{quien}: {via:?}");
        assert_eq!(via[0]["uses"][0]["line"], linea_antes, "{quien}: {via:?}");
    }

    // Tercera consulta, de nuevo C: igual que la fría.
    let caliente_c = destino_con_cache(&dir, &c_antes);
    assert_eq!(via_de(&caliente_c), via_de(&fria_c), "C caliente = C fría");

    // `carga`: llega por `A.__init__` (`self.carga_k4()`). En C pasan
    // dos `super().__init__()` (C→B→A); en F, `super(F, self)`.
    for (target, quien) in [(&c_carga, "C"), (&f_carga, "F")] {
        for vez in 1..=2 {
            let st = destino_con_cache(&dir, target);
            let via = st["reached_via"]
                .as_array()
                .unwrap_or_else(|| panic!("reached_via carga {quien} vez {vez}: {st}"));
            assert_eq!(via.len(), 1, "{quien} vez {vez}: {via:?}");
            assert_eq!(via[0]["owner"], "KabalA4", "{quien} vez {vez}: {via:?}");
            assert_eq!(llamadores(&via[0]), ["__init__"], "{quien} vez {vez}: {via:?}");
            assert_eq!(
                via[0]["uses"][0]["line"], linea_carga,
                "{quien} vez {vez}: {via:?}"
            );
        }
    }

    // Controles: redefinir sin llamar a la versión superior sí
    // corta, en frío y en caliente (nunca aparece `reached_via`).
    for target in [&g_antes, &h_carga] {
        for vez in 1..=2 {
            let st = destino_con_cache(&dir, target);
            assert!(st.get("reached_via").is_none(), "vez {vez}: {st}");
        }
    }

    // El texto en caliente dice lo mismo que en frío.
    let (_, texto, _) = run_con_cache(&dir, &["--orient", &c_antes, "--no-twins"]);
    assert!(texto.contains("reached through KabalA4.antes_k4"), "{texto}");
    assert!(!texto.contains("nobody uses this symbol"), "{texto}");
}

#[test]
fn typescript_super_y_constructor_frio_y_caliente() {
    let app = "export class KabalA4Ts {\n\
               \x20 constructor() { this.cargaK4Ts(); }\n\
               \x20 adelanteK4Ts(x: number): number { return this.antesK4Ts(x); }\n\
               \x20 cargaK4Ts(): number { return 0; }\n\
               \x20 antesK4Ts(x: number): number { return x; }\n}\n\
               export class KabalB4Ts extends KabalA4Ts {\n\
               \x20 constructor() { super(); }\n}\n\
               export class KabalC4Ts extends KabalB4Ts {\n\
               \x20 constructor() { super(); }\n\
               \x20 cargaK4Ts(): number { return 1; }\n\
               \x20 antesK4Ts(x: number): number { return 2; }\n\
               \x20 adelanteK4Ts(x: number): number { return super.adelanteK4Ts(x); }\n}\n\
               export class KabalD4Ts extends KabalA4Ts {\n\
               \x20 constructor() { super(); }\n\
               \x20 adelanteK4Ts(x: number): number { const y = super.adelanteK4Ts(x); return y; }\n\
               \x20 antesK4Ts(x: number): number { return 3; }\n}\n\
               export class KabalG4Ts extends KabalA4Ts {\n\
               \x20 adelanteK4Ts(x: number): number { return 9; }\n\
               \x20 antesK4Ts(x: number): number { return 6; }\n}\n";
    let dir = fixture("herencia-via-19gy-ts-dev4");
    write(&dir, "src/app_k4.ts", app);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let archivo = "src/app_k4.ts";
    let c_antes = objetivo_n(archivo, app, "antesK4Ts(x: number)", 2);
    let d_antes = objetivo_n(archivo, app, "antesK4Ts(x: number)", 3);
    let g_antes = objetivo_n(archivo, app, "antesK4Ts(x: number)", 4);
    let c_carga = objetivo_n(archivo, app, "cargaK4Ts(): number", 2);
    let linea_antes = linea_de(app, "return this.antesK4Ts(x);", 1);
    let linea_carga = linea_de(app, "this.cargaK4Ts();", 1);

    // Fría: C llega por `super.adelanteK4Ts(x)`.
    let fria_c = destino_con_cache(&dir, &c_antes);
    let via_c = fria_c["reached_via"].as_array().expect("reached_via TS C fría");
    assert_eq!(via_c.len(), 1, "{via_c:?}");
    assert_eq!(via_c[0]["owner"], "KabalA4Ts", "{via_c:?}");
    assert_eq!(llamadores(&via_c[0]), ["adelanteK4Ts"], "{via_c:?}");
    assert_eq!(via_c[0]["uses"][0]["line"], linea_antes, "{via_c:?}");

    // Caliente y cruzada: D (`const y = super.…`) y de nuevo C.
    let caliente_d = destino_con_cache(&dir, &d_antes);
    let via_d = caliente_d["reached_via"]
        .as_array()
        .unwrap_or_else(|| panic!("reached_via TS D caliente: {caliente_d}"));
    assert_eq!(llamadores(&via_d[0]), ["adelanteK4Ts"], "{via_d:?}");
    assert_eq!(via_d[0]["uses"][0]["line"], linea_antes, "{via_d:?}");
    let caliente_c = destino_con_cache(&dir, &c_antes);
    assert_eq!(via_de(&caliente_c), via_de(&fria_c), "TS C caliente = fría");

    // `carga` llega desde el constructor de A: B y C llaman a la
    // versión superior con `super()` del constructor.
    for vez in 1..=2 {
        let st = destino_con_cache(&dir, &c_carga);
        let via = st["reached_via"]
            .as_array()
            .unwrap_or_else(|| panic!("reached_via TS carga vez {vez}: {st}"));
        assert_eq!(via.len(), 1, "vez {vez}: {via:?}");
        assert_eq!(via[0]["owner"], "KabalA4Ts", "vez {vez}: {via:?}");
        assert_eq!(via[0]["total"], 1, "vez {vez}: {via:?}");
        assert_eq!(via[0]["uses"][0]["line"], linea_carga, "vez {vez}: {via:?}");
    }

    // Control TS: G redefine `adelante` sin `super` y se corta.
    for vez in 1..=2 {
        let st = destino_con_cache(&dir, &g_antes);
        assert!(st.get("reached_via").is_none(), "vez {vez}: {st}");
    }

    let (_, texto, _) = run_con_cache(&dir, &["--orient", &c_antes, "--no-twins"]);
    assert!(texto.contains("reached through KabalA4Ts.antesK4Ts"), "{texto}");
    assert!(!texto.contains("nobody uses this symbol"), "{texto}");
}

#[test]
fn mcp_sesion_consultas_cruzadas_con_cache() {
    let dir = proyecto_py("py-dev4-mcp", &[("src/m_k4.py", DEV4_PY)]);
    let archivo = "src/m_k4.py";
    let c_antes = objetivo_n(archivo, DEV4_PY, "def antes_k4", 2);
    let d_antes = objetivo_n(archivo, DEV4_PY, "def antes_k4", 3);
    let e_antes = objetivo_n(archivo, DEV4_PY, "def antes_k4", 4);
    let c_carga = objetivo_n(archivo, DEV4_PY, "def carga_k4", 2);
    let f_carga = objetivo_n(archivo, DEV4_PY, "def carga_k4", 3);

    // La caché nace con la primera consulta y la segunda ya va
    // caliente, en procesos CLI separados.
    let fria = destino_con_cache(&dir, &c_antes);
    assert!(via_de(&fria).as_array().is_some_and(|v| !v.is_empty()), "{fria}");
    let mut cli: Vec<serde_json::Value> = Vec::new();
    for target in [&c_antes, &d_antes, &e_antes, &f_carga, &c_carga] {
        cli.push(via_de(&destino_con_cache(&dir, target)));
        assert!(
            cli.last().unwrap().as_array().is_some_and(|v| !v.is_empty()),
            "CLI caliente {target}: {}",
            cli.last().unwrap()
        );
    }
    assert_eq!(cli[0], via_de(&fria), "la fría y la caliente de C coinciden");

    // Un solo proceso MCP, símbolos distintos y en otro orden que
    // las consultas CLI: cada respuesta es la de su símbolo.
    let targets = [d_antes.as_str(), e_antes.as_str(), f_carga.as_str(), c_carga.as_str(), c_antes.as_str()];
    let sesion = mcp_sesion_con_cache(&dir, &targets);
    assert_eq!(sesion[0], cli[1], "MCP D");
    assert_eq!(sesion[1], cli[2], "MCP E");
    assert_eq!(sesion[2], cli[3], "MCP F.carga");
    assert_eq!(sesion[3], cli[4], "MCP C.carga");
    assert_eq!(sesion[4], cli[0], "MCP C.antes al final");
}

// T-RUST-19GY devolución 6: si hay duda, no cortar. El corte por
// contenedor redefinido (`llama_version_superior`) ocultaba llamadas
// que sí llegan cuando el cuerpo del definidor usa `super` de forma
// indirecta o con clase (`super(X, self).m`), cuando `super` y `.m`
// quedan separados (alias, `getattr`, líneas distintas), o cuando el
// definidor llama a otro método propio cuyo cuerpo sí llama a la
// versión superior (un nivel). Y `es_super_en_via` no puede mirar el
// texto entero de la línea: un comentario final con `super().m()` no
// vuelve super a una llamada normal. Nombres inventados; cada caso en
// frío (`destino_con_cache` sin `.mcview`) y en caliente (con él).

const DEV6_PY: &str = r#"class KabalLado6:
    def __init__(self, a):
        self.a_k6 = a
class KabalRaiz6:
    def __init__(self, f):
        self.prepara_k6(f)
    def prepara_k6(self, f):
        ...
class KabalMedia6(KabalRaiz6):
    def __init__(self, f):
        super().__init__(f)
class KabalJunta6(KabalLado6, KabalMedia6):
    def __init__(self, a, f):
        super().__init__(a)
        super(KabalLado6, self).__init__(f)
class KabalFinal6(KabalJunta6):
    def prepara_k6(self, f):
        ...
"#;

#[test]
fn python_doble_herencia_super_con_clase_no_corta() {
    let dir = proyecto_py("py-dev6", &[("src/m_k6.py", DEV6_PY)]);
    let archivo = "src/m_k6.py";
    let target = objetivo_n(archivo, DEV6_PY, "def prepara_k6", 2);
    let fria = destino_con_cache(&dir, &target);
    assert_eq!(fria["firm_users"], 0, "{fria}");
    let via = fria["reached_via"].as_array().expect("reached_via fría");
    assert_eq!(via.len(), 1, "{via:?}");
    assert_eq!(via[0]["owner"], "KabalRaiz6", "{via:?}");
    assert_eq!(via[0]["total"], 1, "{via:?}");
    assert_eq!(llamadores(&via[0]), ["__init__"], "{via:?}");
    assert_eq!(
        via[0]["uses"][0]["line"],
        linea_de(DEV6_PY, "self.prepara_k6(f)", 1),
        "{via:?}"
    );
    // Cruzada y caliente: otra consulta primero, después la misma.
    let _ = destino_con_cache(&dir, &objetivo_n(archivo, DEV6_PY, "def prepara_k6", 1));
    let caliente = destino_con_cache(&dir, &target);
    assert_eq!(via_de(&caliente), via_de(&fria), "caliente = fría");
    let (_, texto, _) = run_con_cache(&dir, &["--orient", &target, "--no-twins"]);
    assert!(texto.contains("reached through KabalRaiz6.prepara_k6"), "{texto}");
    assert!(!texto.contains("nobody uses this symbol"), "{texto}");
}

#[test]
fn python_super_con_clase_self_y_cls_es_duda() {
    let app = r#"class KabalBaseS6:
    def todo_s6(self):
        return self.run_s6()
    def run_s6(self):
        return 0
class KabalHijaS6(KabalBaseS6):
    def todo_s6(self):
        return super(KabalBaseS6, self).todo_s6()
    def run_s6(self):
        return 1
class KabalBaseC6:
    @classmethod
    def todo_c6(cls):
        return cls.run_c6()
    @classmethod
    def run_c6(cls):
        return 0
class KabalHijaC6(KabalBaseC6):
    @classmethod
    def todo_c6(cls):
        return super(KabalBaseC6, cls).todo_c6()
    @classmethod
    def run_c6(cls):
        return 1
"#;
    let dir = proyecto_py("py-dev6-forma1", &[("src/app_k6.py", app)]);
    for (aguja, dueno, quien) in [
        ("def run_s6", "KabalBaseS6", "todo_s6"),
        ("def run_c6", "KabalBaseC6", "todo_c6"),
    ] {
        let target = objetivo_n("src/app_k6.py", app, aguja, 2);
        let fria = destino_con_cache(&dir, &target);
        let via = fria["reached_via"]
            .as_array()
            .unwrap_or_else(|| panic!("reached_via {aguja} fría: {fria}"));
        assert_eq!(via.len(), 1, "{aguja}: {via:?}");
        assert_eq!(via[0]["owner"], dueno, "{aguja}: {via:?}");
        assert_eq!(llamadores(&via[0]), [quien], "{aguja}: {via:?}");
        let caliente = destino_con_cache(&dir, &target);
        assert_eq!(via_de(&caliente), via_de(&fria), "{aguja} caliente = fría");
    }
}

#[test]
fn python_super_indirecto_getattr_alias_y_multilinea() {
    let app = r#"class KabalBaseG6:
    def todo_g6(self):
        return self.run_g6()
    def run_g6(self):
        return 0
class KabalHijaG6(KabalBaseG6):
    def todo_g6(self):
        return getattr(super(), "todo_g6")()
    def run_g6(self):
        return 1
class KabalBaseA6:
    def todo_a6(self):
        return self.run_a6()
    def run_a6(self):
        return 0
class KabalHijaA6(KabalBaseA6):
    def todo_a6(self):
        s = super()
        return s.todo_a6()
    def run_a6(self):
        return 1
class KabalBaseM6:
    def todo_m6(self):
        return self.run_m6()
    def run_m6(self):
        return 0
class KabalHijaM6(KabalBaseM6):
    def todo_m6(self):
        return (super()
                .todo_m6())
    def run_m6(self):
        return 1
"#;
    let dir = proyecto_py("py-dev6-forma2", &[("src/app_k6.py", app)]);
    for (aguja, dueno, quien) in [
        ("def run_g6", "KabalBaseG6", "todo_g6"),
        ("def run_a6", "KabalBaseA6", "todo_a6"),
        ("def run_m6", "KabalBaseM6", "todo_m6"),
    ] {
        let target = objetivo_n("src/app_k6.py", app, aguja, 2);
        let fria = destino_con_cache(&dir, &target);
        let via = fria["reached_via"]
            .as_array()
            .unwrap_or_else(|| panic!("reached_via {aguja} fría: {fria}"));
        assert_eq!(via.len(), 1, "{aguja}: {via:?}");
        assert_eq!(via[0]["owner"], dueno, "{aguja}: {via:?}");
        assert_eq!(llamadores(&via[0]), [quien], "{aguja}: {via:?}");
        let caliente = destino_con_cache(&dir, &target);
        assert_eq!(via_de(&caliente), via_de(&fria), "{aguja} caliente = fría");
    }
}

#[test]
fn typescript_super_en_lineas_distintas_y_alias_es_duda() {
    let app = "export class KabalBaseML6Ts {\n\
               \x20 todoMl6Ts(): number { return this.runMl6Ts(); }\n\
               \x20 runMl6Ts(): number { return 0; }\n}\n\
               export class KabalHijaML6Ts extends KabalBaseML6Ts {\n\
               \x20 todoMl6Ts(): number {\n\
               \x20   return super\n\
               \x20     .todoMl6Ts();\n\x20 }\n\
               \x20 runMl6Ts(): number { return 1; }\n}\n\
               export class KabalBaseAL6Ts {\n\
               \x20 todoAl6Ts(): number { return this.runAl6Ts(); }\n\
               \x20 runAl6Ts(): number { return 0; }\n}\n\
               export class KabalHijaAL6Ts extends KabalBaseAL6Ts {\n\
               \x20 todoAl6Ts(): number { const s: any = super; return s.todoAl6Ts(); }\n\
               \x20 runAl6Ts(): number { return 1; }\n}\n";
    let dir = fixture("herencia-via-19gy-ts-dev6-forma2");
    write(&dir, "src/app_k6.ts", app);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    for (aguja, dueno, quien) in [
        ("runMl6Ts(): number { return 1; }", "KabalBaseML6Ts", "todoMl6Ts"),
        ("runAl6Ts(): number { return 1; }", "KabalBaseAL6Ts", "todoAl6Ts"),
    ] {
        let target = objetivo("src/app_k6.ts", app, aguja);
        let fria = destino_con_cache(&dir, &target);
        let via = fria["reached_via"]
            .as_array()
            .unwrap_or_else(|| panic!("reached_via {aguja} fría: {fria}"));
        assert_eq!(via.len(), 1, "{aguja}: {via:?}");
        assert_eq!(via[0]["owner"], dueno, "{aguja}: {via:?}");
        assert!(llamadores(&via[0]).contains(&quien.to_owned()), "{aguja}: {via:?}");
        let caliente = destino_con_cache(&dir, &target);
        assert_eq!(via_de(&caliente), via_de(&fria), "{aguja} caliente = fría");
    }
}

#[test]
fn python_forma3_ayuda_propia_llama_a_la_superior() {
    let app = r#"class KabalBaseF3P:
    def todo_f3p(self):
        return self.run_f3p()
    def run_f3p(self):
        return 0
class KabalHijaF3P(KabalBaseF3P):
    def todo_f3p(self):
        return self.ayuda_f3p()
    def ayuda_f3p(self):
        return super().todo_f3p()
    def run_f3p(self):
        return 1
"#;
    let dir = proyecto_py("py-dev6-forma3", &[("src/app_k6.py", app)]);
    let target = objetivo_n("src/app_k6.py", app, "def run_f3p", 2);
    let fria = destino_con_cache(&dir, &target);
    let via = fria["reached_via"].as_array().expect("reached_via fría");
    assert_eq!(via.len(), 1, "{via:?}");
    assert_eq!(via[0]["owner"], "KabalBaseF3P", "{via:?}");
    assert_eq!(llamadores(&via[0]), ["todo_f3p"], "{via:?}");
    let caliente = destino_con_cache(&dir, &target);
    assert_eq!(via_de(&caliente), via_de(&fria), "caliente = fría");
}

#[test]
fn typescript_forma3_ayuda_propia_llama_a_la_superior() {
    let app = "export class KabalBaseF3Ts {\n\
               \x20 todoF3Ts(): number { return this.runF3Ts(); }\n\
               \x20 runF3Ts(): number { return 0; }\n}\n\
               export class KabalHijaF3Ts extends KabalBaseF3Ts {\n\
               \x20 todoF3Ts(): number { return this.ayudaF3Ts(); }\n\
               \x20 ayudaF3Ts(): number { return super.todoF3Ts(); }\n\
               \x20 runF3Ts(): number { return 1; }\n}\n";
    let dir = fixture("herencia-via-19gy-ts-dev6-forma3");
    write(&dir, "src/app_k6.ts", app);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo("src/app_k6.ts", app, "runF3Ts(): number { return 1; }");
    let fria = destino_con_cache(&dir, &target);
    let via = fria["reached_via"].as_array().expect("reached_via fría");
    assert_eq!(via.len(), 1, "{via:?}");
    assert_eq!(via[0]["owner"], "KabalBaseF3Ts", "{via:?}");
    assert!(llamadores(&via[0]).contains(&"todoF3Ts".to_owned()), "{via:?}");
    let caliente = destino_con_cache(&dir, &target);
    assert_eq!(via_de(&caliente), via_de(&fria), "caliente = fría");
}

#[test]
fn rust_forma3_ayuda_propia_llama_a_la_superior() {
    let lib = r#"pub trait KabalRunF36Rs {
    fn run_f36_rs(&self) -> i32 { 0 }
    fn todo_f36_rs(&self) -> i32 { self.run_f36_rs() }
    fn ayuda_f36_rs(&self) -> i32 { 0 }
}
pub struct KabalStructAF36Rs;
impl KabalRunF36Rs for KabalStructAF36Rs {
    fn run_f36_rs(&self) -> i32 { 2 }
    fn todo_f36_rs(&self) -> i32 { self.ayuda_f36_rs() }
    fn ayuda_f36_rs(&self) -> i32 { KabalRunF36Rs::todo_f36_rs(self) }
}
pub struct KabalStructBF36Rs;
impl KabalRunF36Rs for KabalStructBF36Rs {
    fn run_f36_rs(&self) -> i32 { 3 }
    fn todo_f36_rs(&self) -> i32 { self.ayuda_f36_rs() }
    fn ayuda_f36_rs(&self) -> i32 { <dyn KabalRunF36Rs>::todo_f36_rs(self) }
}
pub struct KabalStructCF36Rs;
impl KabalRunF36Rs for KabalStructCF36Rs {
    fn run_f36_rs(&self) -> i32 { 4 }
    fn todo_f36_rs(&self) -> i32 { KabalRunF36Rs::ayuda_f36_rs(self) }
    fn ayuda_f36_rs(&self) -> i32 { KabalRunF36Rs::todo_f36_rs(self) }
}
"#;
    let dir = fixture("herencia-via-19gy-rs-dev6-forma3");
    write(&dir, "src/lib.rs", lib);
    write(&dir, "Cargo.toml", "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"rust\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    for cuerpo in ["{ 2 }", "{ 3 }", "{ 4 }"] {
        let target = objetivo("src/lib.rs", lib, &format!("fn run_f36_rs(&self) -> i32 {cuerpo}"));
        let fria = destino_con_cache(&dir, &target);
        let via = fria["reached_via"]
            .as_array()
            .unwrap_or_else(|| panic!("reached_via {cuerpo} fría: {fria}"));
        assert_eq!(via.len(), 1, "{cuerpo}: {via:?}");
        assert_eq!(via[0]["owner"], "KabalRunF36Rs", "{cuerpo}: {via:?}");
        assert!(
            llamadores(&via[0]).contains(&"todo_f36_rs".to_owned()),
            "{cuerpo}: {via:?}"
        );
        let caliente = destino_con_cache(&dir, &target);
        assert_eq!(via_de(&caliente), via_de(&fria), "{cuerpo} caliente = fría");
    }
}

#[test]
fn python_comentario_super_no_excluye_la_llamada() {
    let base = r#"class KabalBaseCm6:
    def corre_kcm6(self):
        return 1
"#;
    let hijo = r#"from base_kcm6 import KabalBaseCm6

class KabalHijaCm6(KabalBaseCm6):
    def corre_kcm6(self):
        return 2
"#;
    let app = r#"from base_kcm6 import KabalBaseCm6

def lanza_kcm6(b: KabalBaseCm6):
    return b.corre_kcm6()  # super().corre_kcm6()
"#;
    let dir = proyecto_py(
        "py-dev6-comentario",
        &[("src/base_kcm6.py", base), ("src/hijo_kcm6.py", hijo), ("src/app_kcm6.py", app)],
    );
    let target = objetivo("src/hijo_kcm6.py", hijo, "def corre_kcm6");
    let fria = destino_con_cache(&dir, &target);
    assert_eq!(fria["firm_users"], 0, "{fria}");
    let via = fria["reached_via"].as_array().expect("reached_via fría");
    assert_eq!(via.len(), 1, "{via:?}");
    assert_eq!(llamadores(&via[0]), ["lanza_kcm6"], "{via:?}");
    let caliente = destino_con_cache(&dir, &target);
    assert_eq!(via_de(&caliente), via_de(&fria), "caliente = fría");
    let (_, texto, _) = run_con_cache(&dir, &["--orient", &target, "--no-twins"]);
    assert!(texto.contains("reached through KabalBaseCm6.corre_kcm6"), "{texto}");
    assert!(!texto.contains("nobody uses this symbol"), "{texto}");
}

#[test]
fn typescript_comentario_super_no_excluye_la_llamada() {
    let base = "export class KabalBaseCm6Ts {\n  correKcm6Ts(): number { return 1; }\n}\n";
    let hijo = "import { KabalBaseCm6Ts } from \"./base\";\n\n\
                export class KabalHijaCm6Ts extends KabalBaseCm6Ts {\n\
                \x20 correKcm6Ts(): number { return 2; }\n}\n";
    let app = "import { KabalBaseCm6Ts } from \"./base\";\n\n\
               export function lanzaKcm6Ts(b: KabalBaseCm6Ts): number {\n\
               \x20 return b.correKcm6Ts(); // super.correKcm6Ts()\n}\n";
    let dir = fixture("herencia-via-19gy-ts-dev6-comentario");
    write(&dir, "src/base.ts", base);
    write(&dir, "src/hijo.ts", hijo);
    write(&dir, "src/app.ts", app);
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"demo\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    let target = objetivo("src/hijo.ts", hijo, "correKcm6Ts()");
    let fria = destino_con_cache(&dir, &target);
    let via = fria["reached_via"].as_array().expect("reached_via fría");
    assert_eq!(via.len(), 1, "{via:?}");
    assert_eq!(via[0]["owner"], "KabalBaseCm6Ts", "{via:?}");
    assert_eq!(llamadores(&via[0]), ["lanzaKcm6Ts"], "{via:?}");
    let caliente = destino_con_cache(&dir, &target);
    assert_eq!(via_de(&caliente), via_de(&fria), "caliente = fría");
}
