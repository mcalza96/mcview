//! Candados T-RUST-19J (vista `--latency`, parte 3 de 3): cadena de
//! navegación Next (proxy/middleware, layouts, page) y tres secciones
//! sobre las costuras de `[latency]` — esperas en serie, costuras
//! repetidas y antes del primer límite.
//!
//! Solo Superficie estable: el binario compilado sobre una app sintética,
//! con aserciones sobre el RESULTADO (secciones, sitios, exclusiones).
//! En main estos tests fallan "no existe el flag" (el modo `--latency` y
//! la herramienta `mcview_latency` no existen), nunca por compilación.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcview"))
}

fn toml() -> String {
    "[project]\nname = \"tienda\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
     [roots]\ndirs = [\"app/\"]\nproduct_dirs = [\"app/\"]\n\n\
     [modules]\n\"App\" = [\"app/\"]\n\n\
     [latency]\nsinks = [\n\
     \u{20} { patron = \"fetch\", clase = \"http\" },\n\
     \u{20} { patron = \"*.from\", clase = \"db\" },\n\
     \u{20} { patron = \"*.auth.getUser\", clase = \"auth\" },\n\
     ]\n"
        .to_owned()
}

/// App sintética: proxy con matcher + layouts + dos hojas (una con
/// `loading.tsx`, otra sin) + ayudante que también alcanza costuras.
fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-lat-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let app = dir.join("app");
    let hoja = app.join("portal").join("planta").join("[id]");
    let panel = app.join("panel");
    fs::create_dir_all(&hoja).unwrap();
    fs::create_dir_all(&panel).unwrap();
    fs::write(dir.join("mcview.toml"), toml()).unwrap();
    // Borde: cubre /portal/* y llama auth.getUser.
    fs::write(
        dir.join("proxy.ts"),
        "export const config = { matcher: [\"/portal/:path*\"] };\n\
         import { supabase } from \"./app/lib\";\n\
         export default async function proxy(): Promise<void> {\n\
         \u{20} await supabase.auth.getUser();\n\
         }\n",
    )
    .unwrap();
    // Ayudante alcanzado por arista inequívoca desde la hoja.
    fs::write(
        app.join("lib.ts"),
        "export const supabase = { auth: { getUser: async () => ({}) }, from: async (_t: string) => ({}) };\n\
         export async function carga(): Promise<void> {\n\
         \u{20} await fetch(\"/api/extra\");\n\
         }\n",
    )
    .unwrap();
    fs::write(
        app.join("layout.tsx"),
        "export default function RootLayout({ children }: { children: unknown }): unknown {\n\
         \u{20} return children;\n\
         }\n",
    )
    .unwrap();
    // Hoja SIN loading: dos await independientes a .from (serie), uno
    // dependiente (no serie), getUser (repetida con el proxy), fetch
    // directo (bloquea) y ayudante carga() (bloquea por arista).
    fs::write(
        hoja.join("page.tsx"),
        "import { supabase, carga } from \"../../../lib\";\n\
         import { Lento } from \"./lento\";\n\
         import { Suspense } from \"react\";\n\
         export default async function Page(): Promise<unknown> {\n\
         \u{20} await supabase.from(\"a\");\n\
         \u{20} await supabase.from(\"b\");\n\
         \u{20} const t = await supabase.from(\"c\");\n\
         \u{20} await supabase.from(t);\n\
         \u{20} await supabase.auth.getUser();\n\
         \u{20} await fetch(\"/api/directo\");\n\
         \u{20} await carga();\n\
         \u{20} return (<Suspense fallback=\"x\"><Lento /></Suspense>);\n\
         }\n",
    )
    .unwrap();
    // Componente envuelto en Suspense: su espera NO bloquea.
    fs::write(
        hoja.join("lento.tsx"),
        "export async function Lento(): Promise<unknown> {\n\
         \u{20} await fetch(\"/api/lento\");\n\
         \u{20} return \"lento\";\n\
         }\n",
    )
    .unwrap();
    // Hoja CON loading: su fetch no bloquea.
    fs::write(
        panel.join("page.tsx"),
        "export default async function Panel(): Promise<unknown> {\n\
         \u{20} await fetch(\"/api/panel\");\n\
         \u{20} return \"panel\";\n\
         }\n",
    )
    .unwrap();
    fs::write(panel.join("loading.tsx"), "export default function Carga(): string {\n\u{20} return \"…\";\n}\n")
        .unwrap();
    dir
}

fn run(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(dir)
        .env("MCVIEW_EXTRACT_NO_CACHE", "1")
        .output()
        .expect("mcview binary runs");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn json_of(dir: &std::path::Path, target: &str) -> serde_json::Value {
    let (code, out, err) = run(dir, &["--latency", target, "--json"]);
    assert_eq!(code, 0, "exit 0 con --latency --json; stderr: {err}");
    serde_json::from_str(&out).expect("salida JSON")
}

#[test]
fn cadena_proxy_layouts_y_hoja() {
    let dir = fixture("cadena");
    let v = json_of(&dir, "/portal/planta/[id]");
    assert_eq!(v["route"], "/portal/planta/[id]", "ruta: {v}");
    let chain = v["chain"].as_array().expect("chain");
    let archivos: Vec<&str> = chain
        .iter()
        .map(|l| l["file"].as_str().unwrap_or(""))
        .collect();
    assert!(
        archivos.contains(&"proxy.ts"),
        "proxy en la cadena (matcher cubre): {archivos:?}"
    );
    assert!(
        archivos.contains(&"app/layout.tsx"),
        "layout raíz: {archivos:?}"
    );
    assert!(
        archivos.iter().any(|f| f.ends_with("portal/planta/[id]/page.tsx")),
        "hoja page: {archivos:?}"
    );
    let kinds: Vec<&str> = chain
        .iter()
        .map(|l| l["kind"].as_str().unwrap_or(""))
        .collect();
    assert!(kinds.contains(&"proxy"), "kinds: {kinds:?}");
    assert!(kinds.contains(&"page"), "kinds: {kinds:?}");
}

#[test]
fn dos_from_independientes_salen_en_serie() {
    // Candado 1: dos await independientes a `.from` ⇒ par en (1).
    let dir = fixture("serie");
    let v = json_of(&dir, "/portal/planta/[id]");
    let serial = v["serial"].as_array().expect("serial");
    let hoja = "app/portal/planta/[id]/page.tsx";
    let par = serial.iter().find(|s| {
        s["primero"] == format!("{hoja}:5") && s["segundo"] == format!("{hoja}:6")
    });
    assert!(
        par.is_some(),
        "el par 5+6 sale en (1) con ambos sitios: {serial:?}"
    );
    let par = par.unwrap();
    assert_eq!(par["primero_patron"], "*.from", "patrón: {par}");
    assert_eq!(par["primero_clase"], "db", "clase: {par}");
}

#[test]
fn await_dependiente_no_sale_en_serie() {
    // El par 7+8 usa lo definido (t) ⇒ no sale en (1).
    let dir = fixture("depende");
    let v = json_of(&dir, "/portal/planta/[id]");
    let serial = v["serial"].as_array().expect("serial");
    let hoja = "app/portal/planta/[id]/page.tsx";
    assert!(
        !serial.iter().any(|s| {
            s["primero"] == format!("{hoja}:7") && s["segundo"] == format!("{hoja}:8")
        }),
        "el par dependiente 7+8 no sale en (1): {serial:?}"
    );
}

#[test]
fn getuser_de_proxy_y_page_sale_repetida() {
    // Candado 2: proxy y page llaman auth.getUser ⇒ (2) con ambos sitios.
    let dir = fixture("repetida");
    let v = json_of(&dir, "/portal/planta/[id]");
    let repeated = v["repeated"].as_array().expect("repeated");
    let grupo = repeated.iter().find(|g| {
        g["patron"] == "*.auth.getUser"
            && g["clase"] == "auth"
            && g.get("literales").and_then(|l| l.as_array()).map(|a| a.is_empty()).unwrap_or(true)
    });
    assert!(grupo.is_some(), "getUser repetida: {repeated:?}");
    let hits = grupo.unwrap()["hits"].as_array().unwrap().clone();
    let locs: Vec<&str> = hits.iter().map(|h| h["loc"].as_str().unwrap_or("")).collect();
    assert!(locs.contains(&"proxy.ts:4"), "sitio del proxy: {locs:?}");
    assert!(
        locs.contains(&"app/portal/planta/[id]/page.tsx:9"),
        "sitio de la page: {locs:?}"
    );
    let eslabones: Vec<&str> = hits
        .iter()
        .map(|h| h["eslabon"].as_str().unwrap_or(""))
        .collect();
    assert!(
        eslabones.contains(&"proxy.ts")
            && eslabones.contains(&"app/portal/planta/[id]/page.tsx"),
        "cada sitio con su eslabón: {hits:?}"
    );
}

#[test]
fn sin_loading_bloquea_y_con_loading_no() {
    // Candados 3: segmento sin loading + fetch ⇒ (3); con loading ⇒ no.
    let dir = fixture("limite");
    let v = json_of(&dir, "/portal/planta/[id]");
    let blocking = v["blocking"].as_array().expect("blocking");
    let hoja = "app/portal/planta/[id]/page.tsx";
    assert!(
        blocking
            .iter()
            .any(|b| b["loc"] == format!("{hoja}:10")),
        "el fetch directo de la hoja sin loading bloquea: {blocking:?}"
    );
    assert!(
        !blocking.iter().any(|b| b["loc"] == "app/panel/page.tsx:2"),
        "el fetch del segmento con loading no bloquea: {blocking:?}"
    );
    let segs = v["segments_without_loading"].as_array().expect("segs");
    let nombres: Vec<&str> = segs.iter().map(|s| s.as_str().unwrap_or("")).collect();
    assert!(
        nombres.contains(&"portal/planta/[id]"),
        "segmento sin loading listado: {nombres:?}"
    );
    assert!(
        !nombres.contains(&"panel"),
        "panel tiene loading: {nombres:?}"
    );
}

#[test]
fn hoja_con_loading_no_bloquea_nada() {
    // Cadena /panel: el proxy no cubre (matcher) y el segmento tiene
    // loading ⇒ (3) vacía y aviso del borde excluido.
    let dir = fixture("panel");
    let v = json_of(&dir, "/panel");
    let blocking = v["blocking"].as_array().expect("blocking");
    assert!(
        blocking.is_empty(),
        "con loading nada bloquea: {blocking:?}"
    );
    assert!(
        v["serial"].as_array().map(|a| a.is_empty()).unwrap_or(false),
        "sin pares en esta cadena (los de otra hoja son ruido): {v}"
    );
    let chain = v["chain"].as_array().expect("chain");
    let archivos: Vec<&str> = chain
        .iter()
        .map(|l| l["file"].as_str().unwrap_or(""))
        .collect();
    assert!(
        !archivos.contains(&"proxy.ts"),
        "el proxy que no cubre se excluye: {archivos:?}"
    );
    let avisos = v["avisos"].as_array().expect("avisos");
    assert!(
        avisos.iter().any(|a| a.as_str().unwrap_or("").contains("matcher")),
        "el aviso dice que el matcher no cubre: {avisos:?}"
    );
}

#[test]
fn entrada_archivo_resuelve_la_misma_cadena() {
    let dir = fixture("archivo");
    let v = json_of(&dir, "app/portal/planta/[id]/page.tsx");
    assert_eq!(v["route"], "/portal/planta/[id]", "ruta derivada: {v}");
    assert!(
        v["blocking"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        "la misma cadena bloquea igual: {v}"
    );
}
#[test]
fn espera_en_suspense_no_bloquea() {
    // Lento está envuelto en <Suspense> ⇒ su fetch no sale en (3).
    let dir = fixture("suspense");
    let v = json_of(&dir, "/portal/planta/[id]");
    let blocking = v["blocking"].as_array().expect("blocking");
    assert!(
        !blocking
            .iter()
            .any(|b| b["loc"] == "app/portal/planta/[id]/lento.tsx:2"),
        "Lento envuelto no bloquea: {blocking:?}"
    );
}

#[test]
fn ayudante_por_arista_inequivoca_bloquea() {
    // carga() se llama desde la hoja y su fetch baja por strong_edges.
    let dir = fixture("arista");
    let v = json_of(&dir, "/portal/planta/[id]");
    let blocking = v["blocking"].as_array().expect("blocking");
    let hit = blocking.iter().find(|b| b["loc"] == "app/lib.ts:3");
    assert!(
        hit.is_some(),
        "el fetch del ayudante bloquea por arista: {blocking:?}"
    );
    assert_eq!(
        hit.unwrap()["eslabon"],
        "app/portal/planta/[id]/page.tsx",
        "el eslabón es la hoja: {hit:?}"
    );
}

#[test]
fn texto_trae_las_tres_secciones_y_caveat() {
    let dir = fixture("texto");
    let (code, out, err) = run(&dir, &["--latency", "/portal/planta/[id]"]);
    assert_eq!(code, 0, "exit 0; stderr: {err}");
    for marca in [
        "LATENCY",
        "(1) ESPERAS EN SERIE",
        "(2) COSTURAS REPETIDAS",
        "(3) ANTES DEL PRIMER LÍMITE",
        "caveat:",
        "no hay tiempos",
    ] {
        assert!(out.contains(marca), "el texto trae {marca:?}: {out}");
    }
}

#[test]
fn ruta_que_no_existe_da_error() {
    let dir = fixture("mala");
    let (code, _, err) = run(&dir, &["--latency", "/no/existe"]);
    assert_ne!(code, 0, "ruta mala sale distinto de 0");
    assert!(err.contains("no resuelve"), "el error dice qué pasó: {err}");
}

// --- Herramienta MCP `mcview_latency` (misma tubería que el CLI) ---

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command as CmdProc, Stdio};

struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
}

impl Server {
    fn start(cwd: &std::path::Path) -> Server {
        let mut child = CmdProc::new(bin())
            .arg("--mcp")
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("mcview --mcp runs");
        let stdin = child.stdin.take().expect("stdin piped");
        let stdout = BufReader::new(child.stdout.take().expect("stdout piped"));
        Server {
            child,
            stdin,
            stdout,
        }
    }

    fn send(&mut self, line: &str) -> serde_json::Value {
        writeln!(self.stdin, "{line}").expect("write to server");
        self.stdin.flush().expect("flush to server");
        let mut buf = String::new();
        let n = self.stdout.read_line(&mut buf).expect("read from server");
        assert!(n > 0, "server closed stdout");
        serde_json::from_str(&buf).expect("server speaks JSON lines")
    }

    fn call(&mut self, id: u32, name: &str, arguments: serde_json::Value) -> serde_json::Value {
        let req = serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        });
        let resp = self.send(&req.to_string());
        let text = resp["result"]["content"][0]["text"]
            .as_str()
            .expect("result text");
        serde_json::from_str(text).expect("payload is JSON")
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn mcp_latency_devuelve_las_tres_secciones() {
    let dir = fixture("mcp");
    let mut srv = Server::start(&dir);
    let p = srv.call(
        1,
        "mcview_latency",
        serde_json::json!({"target": "/portal/planta/[id]"}),
    );
    assert_eq!(p["project"], "tienda", "proyecto: {p}");
    assert_eq!(p["route"], "/portal/planta/[id]", "ruta: {p}");
    assert!(
        p["serial"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        "serie: {p}"
    );
    assert!(
        p["repeated"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        "repetidas: {p}"
    );
    assert!(
        p["blocking"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        "bloqueo: {p}"
    );
    assert!(
        p["caveat"].as_str().unwrap_or("").contains("no timings")
            || p["caveat"].as_str().unwrap_or("").contains("timings"),
        "caveat estructural: {p}"
    );
    assert!(
        p.get("_seconds").is_some(),
        "timing como Python: {p}"
    );
}

#[test]
fn mcp_latency_sin_target_da_keyerror() {
    let dir = fixture("mcp-key");
    let mut srv = Server::start(&dir);
    let req = serde_json::json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "mcview_latency", "arguments": {}},
    });
    let resp = srv.send(&req.to_string());
    assert_eq!(resp["result"]["isError"], true);
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with("KeyError: 'target'"),
        "primera línea el KeyError de Python, fue: {text:?}"
    );
}

#[test]
fn mcp_latency_ruta_mala_da_error_con_caveat() {
    let dir = fixture("mcp-mala");
    let mut srv = Server::start(&dir);
    let p = srv.call(
        1,
        "mcview_latency",
        serde_json::json!({"target": "/no/existe"}),
    );
    assert!(
        p["error"].as_str().is_some_and(|e| e.contains("no resuelve")),
        "el error dice qué pasó: {p}"
    );
    assert!(p["caveat"].as_str().is_some(), "caveat igual: {p}");
}
