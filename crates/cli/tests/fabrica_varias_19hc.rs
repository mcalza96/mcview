//! T-RUST-19HC: una llamada sobre lo que devuelve una fábrica de
//! varias clases (`elige(k).m()`, por variable y al crear el objeto)
//! llega a cada clase devuelta como `reached_via` de fábrica
//! (`factory_return`), nunca como uso firme ni ambiguo. Solo Python.
//! Nombres inventados; cada caso en frío (`MCVIEW_EXTRACT_NO_CACHE=1`)
//! y en caliente (sin esa variable), por terminal, `--json` y MCP.

mod common;
use common::*;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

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

fn linea_de(contenido: &str, aguja: &str) -> usize {
    contenido
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(aguja))
        .next()
        .map(|(i, _)| i + 1)
        .unwrap_or_else(|| panic!("{aguja} no está"))
}

fn proyecto_py(nombre: &str, files: &[(&str, &str)]) -> Dir {
    let dir = fixture(&format!("fabrica-varias-19hc-{nombre}"));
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

/// `--json`/terminal en frío: `MCVIEW_EXTRACT_NO_CACHE=1` explícito.
fn json_frio(dir: &Path, args: &[&str]) -> serde_json::Value {
    json(dir, args)
}

fn run_frio(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .env("MCVIEW_EXTRACT_NO_CACHE", "1")
        .current_dir(dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// `--json` en caliente (sin `MCVIEW_EXTRACT_NO_CACHE`): la primera
/// corrida puebla la caché y la segunda la lee.
fn json_caliente(dir: &Path, args: &[&str]) -> serde_json::Value {
    let out = Command::new(bin())
        .args(args)
        .arg("--json")
        .env_remove("MCVIEW_EXTRACT_NO_CACHE")
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|_| panic!("{args:?}: {}", String::from_utf8_lossy(&out.stdout)))
}

fn run_caliente(dir: &Path, args: &[&str]) -> (i32, String, String) {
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

/// El `symbol_targets[0]` de `target` en `--json` frío.
fn destino(dir: &Path, target: &str) -> serde_json::Value {
    json_frio(dir, &["--orient", target, "--no-twins"])["symbol_targets"][0].clone()
}

fn destino_caliente(dir: &Path, target: &str) -> serde_json::Value {
    json_caliente(dir, &["--orient", target, "--no-twins"])["symbol_targets"][0].clone()
}

/// Entradas de `reached_via` que son de fábrica (no de herencia).
fn vias_fabrica(st: &serde_json::Value) -> Vec<serde_json::Value> {
    st["reached_via"]
        .as_array()
        .map(|v| {
            v.iter()
                .filter(|e| e["factory_return"] == serde_json::Value::Bool(true))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

fn llamadores(entrada: &serde_json::Value) -> Vec<String> {
    entrada["uses"]
        .as_array()
        .expect("uses de reached_via")
        .iter()
        .map(|u| u["symbol"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// Afirma la única entrada de fábrica de `st`: no firma, no ambigua,
/// y llega de los llamadores dados (en el orden listado).
fn assert_fabrica(
    st: &serde_json::Value,
    fabrica: &str,
    dueno: &str,
    archivo: &str,
    linea_fabrica: usize,
    llamadores_esperados: &[&str],
) {
    assert_eq!(st["firm_users"], 0, "{st}");
    assert!(st["uses"].as_array().unwrap().is_empty(), "{st}");
    assert!(st["ambiguous_uses"].as_array().is_none_or(|a| a.is_empty()), "{st}");
    let vias = vias_fabrica(st);
    assert_eq!(vias.len(), 1, "{st}");
    let e = &vias[0];
    assert_eq!(e["symbol"], fabrica, "{e:?}");
    assert_eq!(e["owner"], dueno, "{e:?}");
    assert_eq!(e["file"], archivo, "{e:?}");
    assert_eq!(e["line"], linea_fabrica, "{e:?}");
    assert_eq!(e["total"], llamadores_esperados.len(), "{e:?}");
    assert_eq!(llamadores(&e), llamadores_esperados, "{e:?}");
}

/// Afirma que ninguna entrada de `reached_via` es de fábrica.
fn assert_sin_fabrica(st: &serde_json::Value) {
    assert!(vias_fabrica(st).is_empty(), "{st}");
    assert_eq!(st["firm_users"], 0, "{st}");
}

/// Una sesión MCP `mcview_orient` por objetivo, en frío o en caliente.
fn mcp_vias(dir: &Path, targets: &[&str], frio: bool) -> Vec<serde_json::Value> {
    let mut cmd = Command::new(bin());
    cmd.arg("--mcp").current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    if frio {
        cmd.env("MCVIEW_EXTRACT_NO_CACHE", "1");
    } else {
        cmd.env_remove("MCVIEW_EXTRACT_NO_CACHE");
    }
    let mut child = cmd.spawn().unwrap();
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
                out.push(v["symbol_targets"][0]["reached_via"].clone());
                break;
            }
        }
    }
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    out
}

const TIPOS_ZOR: &str = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


def elige_zor(k):
    if k:
        return AlfaZor()
    return BetaZor()
"#;

#[test]
fn fabrica_directa_frio_caliente_terminal_json_y_mcp() {
    let uso = r#"from tipos_zor import elige_zor


def lanza_zor(k):
    return elige_zor(k).accion_zor()
"#;
    let dir = proyecto_py("directa", &[("src/tipos_zor.py", TIPOS_ZOR), ("src/uso_zor.py", uso)]);
    let linea_fab = linea_de(TIPOS_ZOR, "def elige_zor");
    // El método de cada clase, por su línea de definición.
    let t_alfa = objetivo_n("src/tipos_zor.py", TIPOS_ZOR, "def accion_zor", 1);
    let t_beta = objetivo_n("src/tipos_zor.py", TIPOS_ZOR, "def accion_zor", 2);
    for t in [&t_alfa, &t_beta] {
        // Frío --json.
        let st = destino(&dir, t);
        assert_fabrica(&st, "elige_zor", "", "src/tipos_zor.py", linea_fab, &["lanza_zor"]);
        assert_eq!(st["firm_users"], 0, "{st}");
        // Caliente --json (dos corridas: puebla y lee) == frío en reached_via.
        let _ = destino_caliente(&dir, t);
        let st_hot = destino_caliente(&dir, t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío: {t}");
        // Terminal frío y caliente dicen la verdad de la fábrica.
        for (_, texto, _) in [run_frio(&dir, &["--orient", t, "--no-twins"]), run_caliente(&dir, &["--orient", t, "--no-twins"])] {
            assert!(
                texto.contains(&format!(
                    "reached through elige_zor() (src/tipos_zor.py:{linea_fab}) when it returns this class: 1 call can reach it here:"
                )),
                "{texto}"
            );
            assert!(!texto.contains("can run this override"), "{texto}");
            assert!(!texto.contains("nobody uses this symbol"), "{texto}");
        }
    }
    // MCP frío y caliente: el mismo reached_via de fábrica (la
    // primera sesión caliente puebla la caché; la segunda la lee).
    let frio = mcp_vias(&dir, &[&t_alfa, &t_beta], true);
    let _ = mcp_vias(&dir, &[&t_alfa, &t_beta], false);
    let caliente = mcp_vias(&dir, &[&t_alfa, &t_beta], false);
    assert_eq!(frio, caliente, "MCP caliente != frío");
    assert_eq!(frio.len(), 2);
    for via in &frio {
        assert_eq!(via.as_array().unwrap().len(), 1, "{via}");
        assert_eq!(via[0]["factory_return"], true, "{via}");
        assert_eq!(via[0]["symbol"], "elige_zor", "{via}");
    }
}

#[test]
fn fabrica_via_variable() {
    let uso = r#"from tipos_zor import elige_zor


def lanza_var_zor(k):
    objeto = elige_zor(k)
    return objeto.accion_zor()
"#;
    let dir = proyecto_py("variable", &[("src/tipos_zor.py", TIPOS_ZOR), ("src/uso_zor.py", uso)]);
    let linea_fab = linea_de(TIPOS_ZOR, "def elige_zor");
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_zor.py", TIPOS_ZOR, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_fabrica(&st, "elige_zor", "", "src/tipos_zor.py", linea_fab, &["lanza_var_zor"]);
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
}

const TIPOS_CLASE_ZOR: &str = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


def elige_clase_zor(k):
    if k:
        return AlfaZor
    return BetaZor
"#;

#[test]
fn fabrica_al_crear_el_objeto_directa_y_por_variable() {
    let uso = r#"from tipos_clase_zor import elige_clase_zor


def lanza_directa_zor(k):
    return elige_clase_zor(k)(7).accion_zor()


def lanza_por_variable_zor(k):
    objeto = elige_clase_zor(k)(7)
    return objeto.accion_zor()
"#;
    let dir = proyecto_py(
        "crear",
        &[("src/tipos_clase_zor.py", TIPOS_CLASE_ZOR), ("src/uso_zor.py", uso)],
    );
    let linea_fab = linea_de(TIPOS_CLASE_ZOR, "def elige_clase_zor");
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_clase_zor.py", TIPOS_CLASE_ZOR, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_fabrica(
            &st,
            "elige_clase_zor",
            "",
            "src/tipos_clase_zor.py",
            linea_fab,
            &["lanza_directa_zor", "lanza_por_variable_zor"],
        );
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
        let (_, texto, _) = run_frio(&dir, &["--orient", &t, "--no-twins"]);
        assert!(texto.contains("when it returns this class: 2 calls can reach it here:"), "{texto}");
    }
}

#[test]
fn fabrica_anotada_union_none_y_union_de_typing() {
    let tipos = r#"from typing import Union


class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


def elige_pipe_zor(k) -> AlfaZor | BetaZor | None:
    return AlfaZor()


def elige_union_zor(k) -> Union[AlfaZor, BetaZor]:
    return BetaZor()
"#;
    let uso = r#"from tipos_zor import elige_pipe_zor, elige_union_zor


def lanza_pipe_zor(k):
    return elige_pipe_zor(k).accion_zor()


def lanza_union_zor(k):
    objeto = elige_union_zor(k)
    return objeto.accion_zor()
"#;
    let dir = proyecto_py("anotada", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_eq!(st["firm_users"], 0, "{st}");
        assert!(st["uses"].as_array().unwrap().is_empty(), "{st}");
        let vias = vias_fabrica(&st);
        assert_eq!(vias.len(), 2, "{st}");
        let mut nombres: Vec<&str> =
            vias.iter().map(|e| e["symbol"].as_str().unwrap()).collect();
        nombres.sort_unstable();
        assert_eq!(nombres, ["elige_pipe_zor", "elige_union_zor"], "{vias:?}");
        let por_nombre = |nombre: &str| {
            vias.iter().find(|e| e["symbol"] == nombre).expect("entrada de fábrica")
        };
        assert_eq!(llamadores(por_nombre("elige_pipe_zor")), ["lanza_pipe_zor"]);
        assert_eq!(llamadores(por_nombre("elige_union_zor")), ["lanza_union_zor"]);
        assert_eq!(
            por_nombre("elige_pipe_zor")["line"],
            linea_de(tipos, "def elige_pipe_zor")
        );
        assert_eq!(
            por_nombre("elige_union_zor")["line"],
            linea_de(tipos, "def elige_union_zor")
        );
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
}

#[test]
fn fabrica_es_metodo_de_instancia_y_estatico() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


class FabricaZor:
    def elige_zor(self, k):
        if k:
            return AlfaZor()
        return BetaZor()

    @staticmethod
    def elige_estatico_zor(k):
        if k:
            return AlfaZor()
        return BetaZor()
"#;
    let uso = r#"from tipos_zor import FabricaZor


def lanza_metodo_zor(fabrica: FabricaZor, k):
    return fabrica.elige_zor(k).accion_zor()


def lanza_estatico_zor(k):
    return FabricaZor.elige_estatico_zor(k).accion_zor()
"#;
    let dir = proyecto_py("metodo", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        let st = destino(&dir, &t);
        let vias = vias_fabrica(&st);
        assert_eq!(vias.len(), 2, "{st}");
        let de_metodo = vias.iter().find(|e| e["symbol"] == "elige_zor").expect("método");
        assert_eq!(de_metodo["owner"], "FabricaZor", "{de_metodo:?}");
        assert_eq!(llamadores(de_metodo), ["lanza_metodo_zor"]);
        let de_estatico =
            vias.iter().find(|e| e["symbol"] == "elige_estatico_zor").expect("estático");
        assert_eq!(de_estatico["owner"], "FabricaZor", "{de_estatico:?}");
        assert_eq!(llamadores(de_estatico), ["lanza_estatico_zor"]);
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
}

#[test]
fn retorno_none_y_raise_no_cuentan_queda_uno_firme() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


def elige_sola_zor(k):
    if k == 0:
        return None
    if k == 1:
        raise ValueError()
    return AlfaZor()
"#;
    let uso = r#"from tipos_zor import elige_sola_zor


def lanza_sola_zor(k):
    return elige_sola_zor(k).accion_zor()
"#;
    let dir = proyecto_py("none-raise", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let t_alfa = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", 1);
    let st = destino(&dir, &t_alfa);
    // Uno solo tras quitar None/raise: el camino firme de siempre.
    assert_eq!(st["firm_users"], 1, "{st}");
    assert!(vias_fabrica(&st).is_empty(), "{st}");
    assert_eq!(st["uses"][0]["symbol"], "lanza_sola_zor", "{st}");
    let st_hot = destino_caliente(&dir, &t_alfa);
    assert_eq!(st_hot["uses"], st["uses"], "caliente != frío");
    assert_eq!(st_hot["firm_users"], 1);
    // Beta no recibe nada de esta fábrica.
    let t_beta = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", 2);
    assert_sin_fabrica(&destino(&dir, &t_beta));
}

#[test]
fn un_retorno_ilegible_apaga_la_fabrica() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


def elige_rota_zor(k):
    if k == 0:
        return AlfaZor()
    if k == 1:
        return BetaZor()
    return 42
"#;
    let uso = r#"from tipos_zor import elige_rota_zor


def lanza_rota_zor(k):
    return elige_rota_zor(k).accion_zor()
"#;
    let dir = proyecto_py("ilegible", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_sin_fabrica(&st);
        // Como hoy: la llamada queda ambigua por nombre.
        assert!(st["ambiguous_uses"].as_array().is_some_and(|a| !a.is_empty()), "{st}");
        let st_hot = destino_caliente(&dir, &t);
        assert_sin_fabrica(&st_hot);
    }
}

#[test]
fn clase_sin_el_metodo_no_recibe_destino_inventado() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


class GammaZor:
    pass


def elige_mixta_zor(k):
    if k:
        return AlfaZor()
    return GammaZor()
"#;
    let uso = r#"from tipos_zor import elige_mixta_zor


def lanza_mixta_zor(k):
    return elige_mixta_zor(k).accion_zor()
"#;
    let dir = proyecto_py("sin-metodo", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let linea_fab = linea_de(tipos, "def elige_mixta_zor");
    // Alfa sí: una sola clase aporta el método, pero sigue débil.
    let t_alfa = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", 1);
    let st = destino(&dir, &t_alfa);
    assert_fabrica(&st, "elige_mixta_zor", "", "src/tipos_zor.py", linea_fab, &["lanza_mixta_zor"]);
    // Beta no es devuelta: nada.
    let t_beta = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", 2);
    assert_sin_fabrica(&destino(&dir, &t_beta));
    // --calls: un solo destino débil (el de Alfa), sin inventar el de Gamma.
    let (_, texto, _) = run_frio(&dir, &["--calls", "lanza_mixta_zor"]);
    assert!(texto.contains("accion_zor -> src/tipos_zor.py:"), "{texto}");
    let linea_accion = texto
        .lines()
        .find(|l| l.contains("accion_zor ->"))
        .expect("fila de accion_zor en --calls");
    assert!(!linea_accion.contains("(strong)"), "{texto}");
}

#[test]
fn anidadas_y_lambda_no_ensucian_la_fabrica_de_afuera() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


class GammaZor:
    def accion_zor(self):
        return 3


class DeltaZor:
    def accion_zor(self):
        return 4


def elige_zor(k):
    def interna_zor(j):
        if j:
            return GammaZor()
        return DeltaZor()

    if k == 0:
        interna_zor(k)
        return AlfaZor()
    return BetaZor()
"#;
    let uso = r#"from tipos_zor import AlfaZor, BetaZor, elige_zor


def lanza_zor(k):
    return elige_zor(k).accion_zor()


def lanza_interna_zor(k):
    def interna_zor(j):
        if j:
            return AlfaZor()
        return BetaZor()

    return interna_zor(k).accion_zor()


def lanza_lambda_zor(k):
    fabrica_lambda = lambda j: AlfaZor()
    return fabrica_lambda(k).accion_zor()
"#;
    let dir = proyecto_py("anidadas", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let linea_fab = linea_de(tipos, "def elige_zor");
    // Los `return` de la anidada son de ella, no de `elige_zor`: la
    // de afuera sigue siendo fábrica de Alfa/Beta únicamente.
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_eq!(st["firm_users"], 0, "{st}");
        let vias = vias_fabrica(&st);
        assert_eq!(vias.len(), 1, "{st}");
        assert_eq!(vias[0]["symbol"], "elige_zor", "{st}");
        assert_eq!(vias[0]["line"], linea_fab, "{st}");
        assert_eq!(vias[0]["total"], 1, "{st}");
        assert_eq!(llamadores(&vias[0]), ["lanza_zor"], "{st}");
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
    // Gamma/Delta no son devueltas por nadie aquí: sin fábrica.
    for n in [3, 4] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        assert_sin_fabrica(&destino(&dir, &t));
    }
}

#[test]
fn generador_async_propiedad_y_decorador_quedan_como_hoy() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


def genera_zor(k):
    yield AlfaZor()
    yield BetaZor()


async def elige_async_zor(k):
    if k:
        return AlfaZor()
    return BetaZor()


def envoltura_zor(fn):
    return fn


@envoltura_zor
def elige_envuelta_zor(k):
    if k:
        return AlfaZor()
    return BetaZor()


class MoldeZor:
    @property
    def pieza_zor(self):
        if self:
            return AlfaZor()
        return BetaZor()
"#;
    let uso = r#"from tipos_zor import MoldeZor, elige_async_zor, elige_envuelta_zor, genera_zor


def lanza_generador_zor(k):
    return genera_zor(k).accion_zor()


async def lanza_async_zor(k):
    return (await elige_async_zor(k)).accion_zor()


def lanza_async_sin_esperar_zor(k):
    return elige_async_zor(k).accion_zor()


def lanza_envuelta_zor(k):
    return elige_envuelta_zor(k).accion_zor()


def lanza_propiedad_zor(molde):
    return molde.pieza_zor.accion_zor()
"#;
    let dir = proyecto_py("guardas", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_sin_fabrica(&st);
        let st_hot = destino_caliente(&dir, &t);
        assert_sin_fabrica(&st_hot);
        let (_, texto, _) = run_frio(&dir, &["--orient", &t, "--no-twins"]);
        assert!(!texto.contains("when it returns this class"), "{texto}");
    }
}

#[test]
fn recursion_no_es_fabrica() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


def elige_rec_zor(k):
    if k < 0:
        return elige_rec_zor(k - 1)
    if k:
        return AlfaZor()
    return BetaZor()
"#;
    let uso = r#"from tipos_zor import elige_rec_zor


def lanza_rec_zor(k):
    return elige_rec_zor(k).accion_zor()
"#;
    let dir = proyecto_py("recursion", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        assert_sin_fabrica(&destino(&dir, &t));
        assert_sin_fabrica(&destino_caliente(&dir, &t));
    }
}

#[test]
fn homonimos_en_otros_modulos_no_se_mezclan() {
    let mod_a = r#"class AlfaAzor:
    def accion_zor(self):
        return 1


class BetaAzor:
    def accion_zor(self):
        return 2


def elige_azor(k):
    if k:
        return AlfaAzor()
    return BetaAzor()
"#;
    let mod_b = r#"class AlfaBzor:
    def accion_zor(self):
        return 1


class BetaBzor:
    def accion_zor(self):
        return 2


def elige_bzor(k):
    if k:
        return AlfaBzor()
    return BetaBzor()
"#;
    let uso = r#"import mod_a_zor
from mod_b_zor import elige_bzor


def lanza_b_zor(k):
    return elige_bzor(k).accion_zor()


def lanza_a_zor(k):
    return mod_a_zor.elige_azor(k).accion_zor()
"#;
    let dir = proyecto_py(
        "homonimos",
        &[("src/mod_a_zor.py", mod_a), ("src/mod_b_zor.py", mod_b), ("src/uso_zor.py", uso)],
    );
    let linea_a = linea_de(mod_a, "def elige_azor");
    let linea_b = linea_de(mod_b, "def elige_bzor");
    for n in [1, 2] {
        let ta = objetivo_n("src/mod_a_zor.py", mod_a, "def accion_zor", n);
        let sta = destino(&dir, &ta);
        assert_fabrica(&sta, "elige_azor", "", "src/mod_a_zor.py", linea_a, &["lanza_a_zor"]);
        let tb = objetivo_n("src/mod_b_zor.py", mod_b, "def accion_zor", n);
        let stb = destino(&dir, &tb);
        assert_fabrica(&stb, "elige_bzor", "", "src/mod_b_zor.py", linea_b, &["lanza_b_zor"]);
    }
}

#[test]
fn dos_llamadas_en_la_misma_linea() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


class GammaZor:
    def accion_zor(self):
        return 3


class DeltaZor:
    def accion_zor(self):
        return 4


def elige_uno_zor(k):
    if k:
        return AlfaZor()
    return BetaZor()


def elige_dos_zor(k):
    if k:
        return GammaZor()
    return DeltaZor()
"#;
    let uso = r#"from tipos_zor import elige_dos_zor, elige_uno_zor


def lanza_dos_zor(k):
    return elige_uno_zor(k).accion_zor() + elige_dos_zor(k).accion_zor()
"#;
    let dir = proyecto_py("dos-en-linea", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let linea_llamada = linea_de(uso, "elige_uno_zor(k).accion_zor() +");
    let casos = [
        (1, "elige_uno_zor", linea_de(tipos, "def elige_uno_zor")),
        (2, "elige_uno_zor", linea_de(tipos, "def elige_uno_zor")),
        (3, "elige_dos_zor", linea_de(tipos, "def elige_dos_zor")),
        (4, "elige_dos_zor", linea_de(tipos, "def elige_dos_zor")),
    ];
    for (n, fab, linea_fab) in casos {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_fabrica(&st, fab, "", "src/tipos_zor.py", linea_fab, &["lanza_dos_zor"]);
        let vias = vias_fabrica(&st);
        assert_eq!(vias[0]["uses"][0]["line"], linea_llamada, "{st}");
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
}

fn proyecto_n_clases(nombre: &str, n: usize) -> (Dir, String) {
    let mut tipos = String::new();
    for i in 0..n {
        tipos.push_str(&format!(
            "class Clase{i}Zor:\n    def accion_zor(self):\n        return {i}\n\n\n"
        ));
    }
    tipos.push_str("def elige_zor(k):\n");
    for i in 0..n {
        if i == 0 {
            tipos.push_str(&format!("    if k == {i}:\n        return Clase{i}Zor()\n"));
        } else if i + 1 == n {
            tipos.push_str(&format!("    return Clase{i}Zor()\n"));
        } else {
            tipos.push_str(&format!("    if k == {i}:\n        return Clase{i}Zor()\n"));
        }
    }
    let uso = "from tipos_zor import elige_zor\n\n\ndef lanza_zor(k):\n    return elige_zor(k).accion_zor()\n";
    let dir = proyecto_py(nombre, &[("src/tipos_zor.py", &tipos), ("src/uso_zor.py", uso)]);
    (dir, tipos)
}

#[test]
fn ocho_clases_entran_y_nueve_no() {
    let (dir8, tipos8) = proyecto_n_clases("ocho", 8);
    let linea_fab8 = linea_de(&tipos8, "def elige_zor");
    for n in [1, 8] {
        let t = objetivo_n("src/tipos_zor.py", &tipos8, "def accion_zor", n);
        let st = destino(&dir8, &t);
        assert_fabrica(&st, "elige_zor", "", "src/tipos_zor.py", linea_fab8, &["lanza_zor"]);
    }
    let (dir9, tipos9) = proyecto_n_clases("nueve", 9);
    let t = objetivo_n("src/tipos_zor.py", &tipos9, "def accion_zor", 1);
    assert_sin_fabrica(&destino(&dir9, &t));
    assert_sin_fabrica(&destino_caliente(&dir9, &t));
}

#[test]
fn clase_que_hereda_el_metodo_tambien_llega() {
    let tipos = r#"class BaseZor:
    def accion_zor(self):
        return 1


class HijaZor(BaseZor):
    pass


class BetaZor:
    def accion_zor(self):
        return 2


def elige_zor(k):
    if k:
        return HijaZor()
    return BetaZor()
"#;
    let uso = r#"from tipos_zor import elige_zor


def lanza_zor(k):
    return elige_zor(k).accion_zor()
"#;
    let dir = proyecto_py("hereda", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let linea_fab = linea_de(tipos, "def elige_zor");
    // El método heredado es el de la base: ahí llega la fábrica.
    let t_base = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", 1);
    let st = destino(&dir, &t_base);
    assert_fabrica(&st, "elige_zor", "", "src/tipos_zor.py", linea_fab, &["lanza_zor"]);
    let t_beta = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", 2);
    let st = destino(&dir, &t_beta);
    assert_fabrica(&st, "elige_zor", "", "src/tipos_zor.py", linea_fab, &["lanza_zor"]);
}

// ── Vuelta 2 ──────────────────────────────────────────────────────────

#[test]
fn declarado_protocol_llega_a_las_concretas_y_la_base_queda_igual() {
    let tipos = r#"from typing import Protocol


class PintorZor(Protocol):
    def pinta_zor(self):
        ...


class RojoZor:
    def pinta_zor(self):
        return 1


class VerdeZor:
    def pinta_zor(self):
        return 2


def elige_zor(k) -> PintorZor:
    if k:
        return RojoZor()
    return VerdeZor()
"#;
    let uso = r#"from tipos_zor import elige_zor


def lanza_zor(k):
    return elige_zor(k).pinta_zor()
"#;
    let dir = proyecto_py("declarado-protocol", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let linea_fab = linea_de(tipos, "def elige_zor");
    // El método del Protocol: el uso firme de hoy, intacto, sin
    // entrada de fábrica repetida.
    let t_pintor = objetivo_n("src/tipos_zor.py", tipos, "def pinta_zor", 1);
    let st = destino(&dir, &t_pintor);
    assert_eq!(st["firm_users"], 1, "{st}");
    assert_eq!(st["uses"][0]["symbol"], "lanza_zor", "{st}");
    assert!(vias_fabrica(&st).is_empty(), "{st}");
    let st_hot = destino_caliente(&dir, &t_pintor);
    assert_eq!(st_hot["uses"], st["uses"], "caliente != frío");
    assert_eq!(st_hot["firm_users"], 1);
    // Cada clase devuelta: `reached_via` de fábrica, nunca firme.
    for n in [2, 3] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def pinta_zor", n);
        let st = destino(&dir, &t);
        assert_fabrica(&st, "elige_zor", "", "src/tipos_zor.py", linea_fab, &["lanza_zor"]);
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
        let (_, texto, _) = run_frio(&dir, &["--orient", &t, "--no-twins"]);
        assert!(
            texto.contains(&format!(
                "reached through elige_zor() (src/tipos_zor.py:{linea_fab}) when it returns this class: 1 call can reach it here:"
            )),
            "{texto}"
        );
        assert!(!texto.contains("nobody uses this symbol"), "{texto}");
    }
}

#[test]
fn declarado_heredan_de_la_base_no_se_repite_lo_que_ya_sale_por_ella() {
    let tipos = r#"class PintorZor:
    def pinta_zor(self):
        return 0


class RojoZor(PintorZor):
    pass


class VerdeZor(PintorZor):
    def pinta_zor(self):
        return 2


class AzulZor:
    def pinta_zor(self):
        return 3


def elige_zor(k) -> PintorZor:
    if k == 0:
        return RojoZor()
    if k == 1:
        return VerdeZor()
    return AzulZor()
"#;
    let uso = r#"from tipos_zor import elige_zor


def lanza_zor(k):
    return elige_zor(k).pinta_zor()
"#;
    let dir = proyecto_py("declarado-hereda", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let linea_fab = linea_de(tipos, "def elige_zor");
    // La base: firme como hoy, sin fábrica.
    let t_pintor = objetivo_n("src/tipos_zor.py", tipos, "def pinta_zor", 1);
    let st = destino(&dir, &t_pintor);
    assert_eq!(st["firm_users"], 1, "{st}");
    assert_eq!(st["uses"][0]["symbol"], "lanza_zor", "{st}");
    assert!(vias_fabrica(&st).is_empty(), "{st}");
    // Verde sobrescribe: la llamada ya le llega por la base
    // (herencia), así que no se repite como fábrica.
    let t_verde = objetivo_n("src/tipos_zor.py", tipos, "def pinta_zor", 2);
    let st = destino(&dir, &t_verde);
    assert_sin_fabrica(&st);
    let vias_no_fabrica: Vec<serde_json::Value> = st["reached_via"]
        .as_array()
        .map(|v| {
            v.iter()
                .filter(|e| e["factory_return"] != serde_json::Value::Bool(true))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(vias_no_fabrica.len(), 1, "{st}");
    assert_eq!(llamadores(&vias_no_fabrica[0]), ["lanza_zor"], "{st}");
    let st_hot = destino_caliente(&dir, &t_verde);
    assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    // Azul no hereda del declarado: llega por la fábrica.
    let t_azul = objetivo_n("src/tipos_zor.py", tipos, "def pinta_zor", 3);
    let st = destino(&dir, &t_azul);
    assert_fabrica(&st, "elige_zor", "", "src/tipos_zor.py", linea_fab, &["lanza_zor"]);
    let st_hot = destino_caliente(&dir, &t_azul);
    assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
}

#[test]
fn declarado_una_sola_concreta_distinta_y_otra_clase() {
    let tipos = r#"class MoldeZor:
    def pinta_zor(self):
        return 0


class RojoZor:
    def pinta_zor(self):
        return 1


def elige_zor(k) -> MoldeZor:
    return RojoZor()
"#;
    let uso = r#"from tipos_zor import elige_zor


def lanza_zor(k):
    objeto = elige_zor(k)
    return objeto.pinta_zor()
"#;
    let dir = proyecto_py("declarado-una", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let linea_fab = linea_de(tipos, "def elige_zor");
    let t_molde = objetivo_n("src/tipos_zor.py", tipos, "def pinta_zor", 1);
    let st_molde = destino(&dir, &t_molde);
    assert_eq!(st_molde["firm_users"], 1, "{st_molde}");
    assert_eq!(st_molde["uses"][0]["symbol"], "lanza_zor", "{st_molde}");
    assert!(vias_fabrica(&st_molde).is_empty(), "{st_molde}");
    let t_rojo = objetivo_n("src/tipos_zor.py", tipos, "def pinta_zor", 2);
    let st = destino(&dir, &t_rojo);
    assert_fabrica(&st, "elige_zor", "", "src/tipos_zor.py", linea_fab, &["lanza_zor"]);
    let st_hot = destino_caliente(&dir, &t_rojo);
    assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    let st_hot_molde = destino_caliente(&dir, &t_molde);
    assert_eq!(st_hot_molde["uses"], st_molde["uses"], "caliente != frío (molde)");
    assert_eq!(st_hot_molde["firm_users"], 1);
}

#[test]
fn declarado_con_un_retorno_ilegible_queda_como_hoy() {
    let tipos = r#"class PintorZor:
    def pinta_zor(self):
        return 0


class RojoZor:
    def pinta_zor(self):
        return 1


class VerdeZor:
    def pinta_zor(self):
        return 2


def elige_zor(k) -> PintorZor:
    if k == 0:
        return RojoZor()
    if k == 1:
        return VerdeZor()
    return 42
"#;
    let uso = r#"from tipos_zor import elige_zor


def lanza_zor(k):
    return elige_zor(k).pinta_zor()
"#;
    let dir = proyecto_py("declarado-ilegible", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    // Solo vale el declarado, como hoy: firme en su método y nada
    // de fábrica en las concretas.
    let t_pintor = objetivo_n("src/tipos_zor.py", tipos, "def pinta_zor", 1);
    let st = destino(&dir, &t_pintor);
    assert_eq!(st["firm_users"], 1, "{st}");
    assert_eq!(st["uses"][0]["symbol"], "lanza_zor", "{st}");
    assert!(vias_fabrica(&st).is_empty(), "{st}");
    for n in [2, 3] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def pinta_zor", n);
        assert_sin_fabrica(&destino(&dir, &t));
        assert_sin_fabrica(&destino_caliente(&dir, &t));
    }
}

#[test]
fn alias_union_de_modulo_en_el_mismo_archivo() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


AlgunoZor = AlfaZor | BetaZor


def elige_zor(k) -> AlgunoZor:
    return AlfaZor()


def elige_var_zor(k) -> AlgunoZor:
    return BetaZor()


def elige_none_zor(k) -> AlgunoZor | None:
    return BetaZor()
"#;
    let uso = r#"from tipos_zor import elige_none_zor, elige_var_zor, elige_zor


def lanza_directa_zor(k):
    return elige_zor(k).accion_zor()


def lanza_variable_zor(k):
    objeto = elige_var_zor(k)
    return objeto.accion_zor()


def lanza_none_zor(k):
    return elige_none_zor(k).accion_zor()
"#;
    let dir = proyecto_py("alias-local", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let esperados = [
        ("elige_none_zor", "lanza_none_zor"),
        ("elige_var_zor", "lanza_variable_zor"),
        ("elige_zor", "lanza_directa_zor"),
    ];
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_eq!(st["firm_users"], 0, "{st}");
        assert!(st["uses"].as_array().unwrap().is_empty(), "{st}");
        let vias = vias_fabrica(&st);
        assert_eq!(vias.len(), 3, "{st}");
        let mut nombres: Vec<&str> =
            vias.iter().map(|e| e["symbol"].as_str().unwrap()).collect();
        nombres.sort_unstable();
        assert_eq!(nombres, ["elige_none_zor", "elige_var_zor", "elige_zor"], "{vias:?}");
        for (fab, llamador) in esperados {
            let e = vias.iter().find(|e| e["symbol"] == fab).expect("entrada de fábrica");
            assert_eq!(llamadores(e), [llamador], "{e:?}");
            assert_eq!(e["line"], linea_de(tipos, &format!("def {fab}")), "{e:?}");
        }
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
}

#[test]
fn alias_union_importado_con_union_de_typing() {
    let mod_a = r#"from typing import Union


class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


AlgunoZor = Union[AlfaZor, BetaZor]
"#;
    let mod_b = r#"from alias_zor import AlfaZor
from alias_zor import AlgunoZor
import alias_zor


def elige_directa_zor(k) -> AlgunoZor:
    return AlfaZor()


def elige_ruta_zor(k) -> alias_zor.AlgunoZor:
    return alias_zor.BetaZor()
"#;
    let uso = r#"from fabrica_zor import elige_directa_zor, elige_ruta_zor


def lanza_directa_zor(k):
    return elige_directa_zor(k).accion_zor()


def lanza_ruta_zor(k):
    objeto = elige_ruta_zor(k)
    return objeto.accion_zor()
"#;
    let dir = proyecto_py(
        "alias-importado",
        &[("src/alias_zor.py", mod_a), ("src/fabrica_zor.py", mod_b), ("src/uso_zor.py", uso)],
    );
    for n in [1, 2] {
        let t = objetivo_n("src/alias_zor.py", mod_a, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_eq!(st["firm_users"], 0, "{st}");
        let vias = vias_fabrica(&st);
        assert_eq!(vias.len(), 2, "{st}");
        let mut nombres: Vec<&str> =
            vias.iter().map(|e| e["symbol"].as_str().unwrap()).collect();
        nombres.sort_unstable();
        assert_eq!(nombres, ["elige_directa_zor", "elige_ruta_zor"], "{vias:?}");
        for (fab, llamador) in
            [("elige_directa_zor", "lanza_directa_zor"), ("elige_ruta_zor", "lanza_ruta_zor")]
        {
            let e = vias.iter().find(|e| e["symbol"] == fab).expect("entrada de fábrica");
            assert_eq!(llamadores(e), [llamador], "{e:?}");
            assert_eq!(e["file"], "src/fabrica_zor.py", "{e:?}");
            assert_eq!(e["line"], linea_de(mod_b, &format!("def {fab}")), "{e:?}");
        }
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
}

#[test]
fn retorno_condicional_cuenta_como_dos_returns() {
    let tipos = r#"class AlfaZor:
    def accion_zor(self):
        return 1


class BetaZor:
    def accion_zor(self):
        return 2


class GammaZor:
    def accion_zor(self):
        return 3


class DeltaZor:
    def accion_zor(self):
        return 4


def elige_cond_zor(k):
    return AlfaZor() if k else BetaZor()


def elige_paren_zor(k):
    if k == 0:
        return (GammaZor() if k else DeltaZor())
    return GammaZor()
"#;
    let uso = r#"from tipos_zor import elige_cond_zor, elige_paren_zor


def lanza_cond_zor(k):
    return elige_cond_zor(k).accion_zor()


def lanza_paren_zor(k):
    objeto = elige_paren_zor(k)
    return objeto.accion_zor()
"#;
    let dir = proyecto_py("condicional", &[("src/tipos_zor.py", tipos), ("src/uso_zor.py", uso)]);
    let linea_cond = linea_de(tipos, "def elige_cond_zor");
    let linea_paren = linea_de(tipos, "def elige_paren_zor");
    for n in [1, 2] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_fabrica(&st, "elige_cond_zor", "", "src/tipos_zor.py", linea_cond, &["lanza_cond_zor"]);
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
    for n in [3, 4] {
        let t = objetivo_n("src/tipos_zor.py", tipos, "def accion_zor", n);
        let st = destino(&dir, &t);
        assert_fabrica(&st, "elige_paren_zor", "", "src/tipos_zor.py", linea_paren, &["lanza_paren_zor"]);
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
}

// ── Vuelta 3: nada firme de hoy cambia ──────────────────────────

#[test]
fn contenedor_y_declarado_siguen_firmes() {
    let tipos = r#"from __future__ import annotations

from typing import Protocol


class BaseTres:
    def corre_tres(self):
        raise NotImplementedError


class CadenaTres:
    def pon_tres(self, x) -> CadenaTres:
        return self

    def fija_tres(self, x) -> CadenaTres:
        self.x = x
        return self


class PintorTres(Protocol):
    def dibuja_tres(self):
        ...


class RojoTres:
    def dibuja_tres(self):
        return 1


class VerdeTres:
    def dibuja_tres(self):
        return 2


def arma_tres(d) -> BaseTres:
    return globals()[d]()


def mapa_tres(d) -> dict[str, BaseTres]:
    r = {}
    return r


def lee_tres(d) -> CadenaTres:
    c = CadenaTres()
    return c


def crea_tres(k) -> PintorTres:
    if k:
        return RojoTres()
    return VerdeTres()


TABLA_TRES = mapa_tres(1)


def usa_ilegible_tres(d):
    arma_tres(d).corre_tres()


def usa_mapa_tres(d):
    o = TABLA_TRES[d]
    o.corre_tres()


def usa_self_tres():
    CadenaTres().fija_tres(1).pon_tres(2)


def usa_local_tres(d):
    lee_tres(d).pon_tres(3)


def usa_crea_tres(k):
    return crea_tres(k).dibuja_tres()
"#;
    let dir = proyecto_py("vuelta3-contenedor", &[("src/tipos_tres.py", tipos)]);
    // El contenedor `dict[str, BaseTres]`: uso firme por el retorno,
    // como hoy, con su prueba; lo ilegible también sigue firme.
    let t_corre = objetivo_n("src/tipos_tres.py", tipos, "def corre_tres", 1);
    let st = destino(&dir, &t_corre);
    assert_eq!(
        llamadores(&st),
        ["usa_ilegible_tres", "usa_mapa_tres"],
        "{st}"
    );
    let mapa = st["uses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["symbol"] == "usa_mapa_tres")
        .expect("uso de mapa");
    assert_eq!(mapa["why"], "receiver is BaseTres (return)", "{st}");
    let st_hot = destino_caliente(&dir, &t_corre);
    assert_eq!(st_hot["uses"], st["uses"], "caliente != frío");
    let (_, texto, _) = run_frio(&dir, &["--orient", &t_corre, "--no-twins"]);
    assert!(
        texto.contains("(receiver is BaseTres (return))"),
        "{texto}"
    );
    let (_, texto_hot, _) = run_caliente(&dir, &["--orient", &t_corre, "--no-twins"]);
    assert!(
        texto_hot.contains("(receiver is BaseTres (return))"),
        "{texto_hot}"
    );
    // `return self` con tipo explícito, en cadena local y por variable.
    let t_pon = objetivo_n("src/tipos_tres.py", tipos, "def pon_tres", 1);
    let st = destino(&dir, &t_pon);
    assert_eq!(llamadores(&st), ["usa_self_tres", "usa_local_tres"], "{st}");
    assert_eq!(st["uses"][0]["why"], "receiver is CadenaTres (return)", "{st}");
    let st_hot = destino_caliente(&dir, &t_pon);
    assert_eq!(st_hot["uses"], st["uses"], "caliente != frío");
    // El declarado con concretas: la base firme y cada concreta
    // por la fábrica, sin repetidos (la señal nueva no pisa nada).
    let linea_crea = linea_de(tipos, "def crea_tres");
    let t_pintor = objetivo_n("src/tipos_tres.py", tipos, "def dibuja_tres", 1);
    let st = destino(&dir, &t_pintor);
    assert_eq!(st["firm_users"], 1, "{st}");
    assert!(vias_fabrica(&st).is_empty(), "{st}");
    let st_hot = destino_caliente(&dir, &t_pintor);
    assert_eq!(st_hot["uses"], st["uses"], "caliente != frío");
    for n in [2, 3] {
        let t = objetivo_n("src/tipos_tres.py", tipos, "def dibuja_tres", n);
        let st = destino(&dir, &t);
        assert_fabrica(
            &st,
            "crea_tres",
            "",
            "src/tipos_tres.py",
            linea_crea,
            &["usa_crea_tres"],
        );
        let st_hot = destino_caliente(&dir, &t);
        assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    }
}

#[test]
fn self_en_cadena_larga_modulo_y_parentesis() {
    let tipos = r#"from __future__ import annotations


class CadenaSelfTres:
    def pon_self(self, x):
        return 0

    def otro_self(self) -> Self:
        return self


def usa_largo_self():
    CadenaSelfTres(1).otro_self().pon_self(2)


def usa_paren_self():
    (CadenaSelfTres(1).otro_self().pon_self(5))


def usa_guarda_self():
    v = (CadenaSelfTres(1).otro_self())
    v.pon_self(6)
"#;
    let uso = r#"from m_self import CadenaSelfTres

CadenaSelfTres(1).otro_self().pon_self(4)
"#;
    let dir = proyecto_py(
        "vuelta3-self",
        &[("src/m_self.py", tipos), ("src/uso_self.py", uso)],
    );
    let t_pon = objetivo_n("src/m_self.py", tipos, "def pon_self", 1);
    let esperado = [
        "usa_largo_self|src/m_self.py|13|receiver is CadenaSelfTres (return)",
        "usa_paren_self|src/m_self.py|17|receiver is CadenaSelfTres (return)",
        "usa_guarda_self|src/m_self.py|22|receiver is CadenaSelfTres (return)",
        "|src/uso_self.py|3|receiver is CadenaSelfTres (return)",
    ];
    for st in [destino(&dir, &t_pon), destino_caliente(&dir, &t_pon)] {
        let mut vistos: Vec<String> = st["uses"]
            .as_array()
            .expect("uses")
            .iter()
            .map(|u| {
                format!(
                    "{}|{}|{}|{}",
                    u["symbol"].as_str().unwrap_or(""),
                    u["file"].as_str().unwrap_or(""),
                    u["line"].as_u64().unwrap_or(0),
                    u["why"].as_str().unwrap_or("")
                )
            })
            .collect();
        vistos.sort();
        let mut esperado_ord = esperado.to_vec();
        esperado_ord.sort();
        assert_eq!(vistos, esperado_ord, "{st}");
        assert!(
            st["ambiguous_uses"].as_array().is_none_or(|a| a.is_empty()),
            "{st}"
        );
    }
    let (_, texto, _) = run_frio(&dir, &["--orient", &t_pon, "--no-twins"]);
    assert!(texto.contains("(receiver is CadenaSelfTres (return))"), "{texto}");
    assert!(!texto.contains("receiver type unknown"), "{texto}");
    let (_, texto_hot, _) = run_caliente(&dir, &["--orient", &t_pon, "--no-twins"]);
    assert!(texto_hot.contains("(receiver is CadenaSelfTres (return))"), "{texto_hot}");
}

#[test]
fn clases_con_guion_bajo_cuentan_en_varias() {
    let tipos = r#"class _Azul:
    def moja_tres(self):
        return 1


class _Gris:
    def moja_tres(self):
        return 2


def solo_azul_tres():
    return _Azul()


def elige_bajo_tres(k):
    if k:
        return _Azul()
    return _Gris()


def usa_solo_tres():
    return solo_azul_tres().moja_tres()


def usa_bajo_tres(k):
    return elige_bajo_tres(k).moja_tres()
"#;
    let dir = proyecto_py("vuelta3-bajo", &[("src/tipos_bajo.py", tipos)]);
    let linea_elige = linea_de(tipos, "def elige_bajo_tres");
    // Una sola: firme de hoy. Varias: `reached_via` de la fábrica.
    let t_azul = objetivo_n("src/tipos_bajo.py", tipos, "def moja_tres", 1);
    let st = destino(&dir, &t_azul);
    assert_eq!(llamadores(&st), ["usa_solo_tres"], "{st}");
    assert_eq!(st["uses"][0]["why"], "receiver is _Azul (return)", "{st}");
    let vias = vias_fabrica(&st);
    assert_eq!(vias.len(), 1, "{st}");
    assert_eq!(vias[0]["symbol"], "elige_bajo_tres", "{st}");
    assert_eq!(vias[0]["line"], linea_elige, "{st}");
    assert_eq!(llamadores(&vias[0]), ["usa_bajo_tres"], "{st}");
    let st_hot = destino_caliente(&dir, &t_azul);
    assert_eq!(st_hot["uses"], st["uses"], "caliente != frío");
    assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
    let t_gris = objetivo_n("src/tipos_bajo.py", tipos, "def moja_tres", 2);
    let st = destino(&dir, &t_gris);
    assert_fabrica(
        &st,
        "elige_bajo_tres",
        "",
        "src/tipos_bajo.py",
        linea_elige,
        &["usa_bajo_tres"],
    );
    let st_hot = destino_caliente(&dir, &t_gris);
    assert_eq!(st_hot["reached_via"], st["reached_via"], "caliente != frío");
}

#[test]
fn firmes_iguales_con_y_sin_fabrica_en_el_proyecto() {
    let base = r#"from __future__ import annotations

from typing import Optional


class MoldeGen:
    def corre_gen(self):
        raise NotImplementedError


class SuaveGen:
    def suaviza_gen(self):
        return 1


class CadenaGen:
    def pon_gen(self, x):
        return 0

    def otro_gen(self) -> Self:
        return self


class CajaGen:
    @property
    def contenido_gen(self) -> SuaveGen:
        return SuaveGen()


class AyudaGen:
    @staticmethod
    def nueva_gen() -> SuaveGen:
        return SuaveGen()


class CosaGen:
    async def arranca_gen(self) -> SuaveGen:
        return SuaveGen()

    def genera_gen(self):
        yield SuaveGen()


def mapa_gen(d) -> dict[str, MoldeGen]:
    r = {}
    return r


TABLA_GEN = mapa_gen(1)


def maybe_gen(k) -> Optional[SuaveGen]:
    if k:
        return SuaveGen()
    return None


def usa_mapa_gen(d):
    o = TABLA_GEN[d]
    o.corre_gen()


def usa_opcional_gen(k):
    return maybe_gen(k).suaviza_gen()


def usa_self_gen():
    CadenaGen(1).otro_gen().pon_gen(2)


def usa_propiedad_gen():
    return CajaGen().contenido_gen.suaviza_gen()


def usa_estatico_gen():
    return AyudaGen.nueva_gen().suaviza_gen()


async def usa_async_gen():
    return (await CosaGen().arranca_gen()).suaviza_gen()


def usa_generador_gen(k):
    return next(CosaGen().genera_gen()).suaviza_gen()
"#;
    let fabrica = r#"class RojaGen:
    def marca_gen(self):
        return 1


class VerdeGen:
    def marca_gen(self):
        return 2


def elige_gen(k):
    if k:
        return RojaGen()
    return VerdeGen()


def usa_fabrica_gen(k):
    return elige_gen(k).marca_gen()
"#;
    let sin = proyecto_py("vuelta3-general-sin", &[("src/base_gen.py", base)]);
    let con = proyecto_py(
        "vuelta3-general-con",
        &[("src/base_gen.py", base), ("src/fabrica_gen.py", fabrica)],
    );
    // La fábrica agregada sí llega en el proyecto con ella.
    let linea_elige = linea_de(fabrica, "def elige_gen");
    let t_roja = objetivo_n("src/fabrica_gen.py", fabrica, "def marca_gen", 1);
    let st_roja = destino(&con, &t_roja);
    assert_fabrica(
        &st_roja,
        "elige_gen",
        "",
        "src/fabrica_gen.py",
        linea_elige,
        &["usa_fabrica_gen"],
    );
    let firmes = |st: &serde_json::Value| -> Vec<String> {
        st["uses"]
            .as_array()
            .expect("uses")
            .iter()
            .map(|u| {
                format!(
                    "{}|{}|{}|{}",
                    u["symbol"].as_str().unwrap_or(""),
                    u["file"].as_str().unwrap_or(""),
                    u["line"].as_u64().unwrap_or(0),
                    u["why"].as_str().unwrap_or("")
                )
            })
            .collect()
    };
    for aguja in ["def corre_gen", "def suaviza_gen", "def pon_gen"] {
        let t = objetivo_n("src/base_gen.py", base, aguja, 1);
        let sin_frio = destino(&sin, &t);
        let con_frio = destino(&con, &t);
        assert_eq!(sin_frio["firm_users"], con_frio["firm_users"], "{aguja}");
        assert_eq!(firmes(&sin_frio), firmes(&con_frio), "{aguja} frío");
        let sin_hot = destino_caliente(&sin, &t);
        let con_hot = destino_caliente(&con, &t);
        assert_eq!(firmes(&sin_hot), firmes(&con_hot), "{aguja} caliente");
        assert_eq!(firmes(&sin_hot), firmes(&sin_frio), "{aguja} caliente != frío");
    }
    // Y los firmes de cada rasgo son los de hoy, no vacíos.
    let t_corre = objetivo_n("src/base_gen.py", base, "def corre_gen", 1);
    assert_eq!(llamadores(&destino(&con, &t_corre)), ["usa_mapa_gen"]);
    let t_pon = objetivo_n("src/base_gen.py", base, "def pon_gen", 1);
    assert_eq!(llamadores(&destino(&con, &t_pon)), ["usa_self_gen"]);
    let t_suave = objetivo_n("src/base_gen.py", base, "def suaviza_gen", 1);
    let quienes = llamadores(&destino(&con, &t_suave));
    for esperado in [
        "usa_opcional_gen",
        "usa_propiedad_gen",
        "usa_estatico_gen",
        "usa_async_gen",
    ] {
        assert!(quienes.iter().any(|q| q == esperado), "{quienes:?}");
    }
}

/// Varias firmas `@overload` no son una fábrica de varias clases: manda
/// la última definición, como antes de las fábricas.
#[test]
fn firmas_overload_no_son_una_fabrica() {
    let tipos = r#"from typing import Any, TypeVar, overload

T = TypeVar("T")


class CajaSobre:
    def abre_sobre(self):
        return 1


class BolsaSobre:
    def abre_sobre(self):
        return 2


@overload
def crea_sobre(k: int) -> T: ...
@overload
def crea_sobre(k: str) -> BolsaSobre: ...
def crea_sobre(k: Any) -> CajaSobre:
    return k.arma()


def usa_sobre(k):
    return crea_sobre(k).abre_sobre()
"#;
    let dir = proyecto_py("overload", &[("src/sobre.py", tipos)]);
    let t = objetivo_n("src/sobre.py", tipos, "def abre_sobre", 1);
    let st = destino(&dir, &t);
    assert_eq!(llamadores(&st), ["usa_sobre"], "{st}");
    assert_eq!(st["uses"][0]["why"], "receiver is CajaSobre (return)", "{st}");
    assert!(vias_fabrica(&st).is_empty(), "{st}");
    let st_hot = destino_caliente(&dir, &t);
    assert_eq!(st_hot["uses"], st["uses"], "caliente != frío");
}

/// Un alias que se nombra a sí mismo, o varios en círculo, no agotan la
/// pila ni el tiempo.
#[test]
fn alias_en_circulo_termina() {
    let mut tipos = String::from(
        "class RojoCirculo:\n    def pinta_circulo(self):\n        return 1\n\n\nSolo = Solo | RojoCirculo\n",
    );
    for i in 0..8 {
        let otros: Vec<String> = (0..8).filter(|j| *j != i).map(|j| format!("Aro{j}")).collect();
        tipos.push_str(&format!("Aro{i} = {} | RojoCirculo\n", otros.join(" | ")));
    }
    tipos.push_str(
        "\n\ndef elige_circulo(k) -> Aro0:\n    return k\n\n\ndef usa_circulo(k):\n    elige_circulo(k).pinta_circulo()\n",
    );
    let dir = proyecto_py("circulo", &[("src/circulo.py", tipos.as_str())]);
    let t = objetivo_n("src/circulo.py", &tipos, "def pinta_circulo", 1);
    let st = destino(&dir, &t);
    // Firme solo por el nombre, que es único; no por el alias.
    assert_eq!(llamadores(&st), ["usa_circulo"], "{st}");
    assert!(vias_fabrica(&st).is_empty(), "{st}");
}

/// `elige(k)()` sobre clases con `__call__`: el resultado puede ser otra
/// cosa, así que no se atribuye.
#[test]
fn llamar_una_instancia_no_es_construirla() {
    let tipos = r#"class RojoLlama:
    def __call__(self):
        return OtroLlama()

    def pinta_llama(self):
        return 1


class VerdeLlama:
    def pinta_llama(self):
        return 2


class OtroLlama:
    def pinta_llama(self):
        return 3


def elige_llama(k):
    return RojoLlama() if k else VerdeLlama()


def usa_llama(k):
    elige_llama(k)().pinta_llama()
"#;
    let dir = proyecto_py("llama", &[("src/llama.py", tipos)]);
    let t = objetivo_n("src/llama.py", tipos, "def pinta_llama", 1);
    let st = destino(&dir, &t);
    assert!(vias_fabrica(&st).is_empty(), "{st}");
    assert!(llamadores(&st).is_empty(), "{st}");
}
