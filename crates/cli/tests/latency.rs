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

// --- Retorno 1 (T-RUST-19J): 4 candados sobre el repo de referencia ---

/// App con el matcher "todo menos" de la doc de Next (lookahead) y una
/// hoja en /dashboard más una ruta excluida en /api/mcp/y.
fn fixture_todo_menos(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-lat-r1a-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let app = dir.join("app");
    fs::create_dir_all(app.join("dashboard")).unwrap();
    fs::create_dir_all(app.join("api").join("mcp").join("y")).unwrap();
    fs::write(dir.join("mcview.toml"), toml()).unwrap();
    fs::write(
        dir.join("proxy.ts"),
        "export const config = { matcher: [\"/((?!api/mcp|api/ingest|_next/static|_next/image|favicon.ico|.*\\\\.(?:svg|png)$).*)\" ] };\n\
         export default async function proxy(): Promise<void> {\n\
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
    fs::write(
        app.join("dashboard").join("page.tsx"),
        "export default async function Dash(): Promise<unknown> {\n\
         \u{20} await fetch(\"/api/dash\");\n\
         \u{20} return \"dash\";\n\
         }\n",
    )
    .unwrap();
    fs::write(
        app.join("api").join("mcp").join("y").join("route.ts"),
        "export async function GET(): Promise<unknown> {\n\
         \u{20} await fetch(\"/api/mcp/y\");\n\
         \u{20} return \"y\";\n\
         }\n",
    )
    .unwrap();
    dir
}

#[test]
fn matcher_todo_menos_cubre_dashboard_y_excluye_api_mcp() {
    // Candado A: ese matcher SÍ cubre /dashboard (el proxy queda en la
    // cadena) y no cubre /api/mcp/y (se excluye con aviso).
    let dir = fixture_todo_menos("a");
    let v = json_of(&dir, "/dashboard");
    let chain = v["chain"].as_array().expect("chain");
    let archivos: Vec<&str> = chain
        .iter()
        .map(|l| l["file"].as_str().unwrap_or(""))
        .collect();
    assert!(
        archivos.contains(&"proxy.ts"),
        "el proxy que cubre queda en la cadena: {archivos:?}"
    );
    let avisos = v["avisos"].as_array().cloned().unwrap_or_default();
    assert!(
        !avisos.iter().any(|a| a.as_str().unwrap_or("").contains("no cubre")),
        "ningún aviso de exclusión para /dashboard: {avisos:?}"
    );
    let w = json_of(&dir, "/api/mcp/y");
    let chain = w["chain"].as_array().expect("chain");
    let archivos: Vec<&str> = chain
        .iter()
        .map(|l| l["file"].as_str().unwrap_or(""))
        .collect();
    assert!(
        !archivos.contains(&"proxy.ts"),
        "el proxy excluido sale de la cadena: {archivos:?}"
    );
}

/// App del punto B: la page trae `getMecUser` por alias `@/` (con un
/// homónimo que vuelve la arista ambigua para el grafo) y `resolverRango`
/// también por alias; ambas terminan en costura antes del primer
/// `<Suspense>`, sin `loading.tsx` en el segmento.
fn fixture_alias(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-lat-r1b-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let app = dir.join("app");
    let libx = dir.join("lib").join("x");
    fs::create_dir_all(app.join("panel")).unwrap();
    fs::create_dir_all(&libx).unwrap();
    fs::create_dir_all(dir.join("lib").join("otro")).unwrap();
    fs::write(dir.join("mcview.toml"), toml()).unwrap();
    // Homónimo: mismo nombre exportado desde otro archivo (el pase por
    // nombre del grafo no puede decidir y suelta la arista).
    fs::write(
        dir.join("lib").join("otro").join("dup.ts"),
        "export async function getMecUser(): Promise<unknown> {\n\
         \u{20} return null;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        libx.join("auth.ts"),
        "import { nucleo } from \"./auth-core\";\n\
         export async function getMecUser(): Promise<unknown> {\n\
         \u{20} return nucleo();\n\
         }\n",
    )
    .unwrap();
    fs::write(
        libx.join("auth-core.ts"),
        "export async function nucleo(): Promise<unknown> {\n\
         \u{20} const r = await fetch(\"/api/mec\");\n\
         \u{20} return r;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("lib").join("rango.ts"),
        "export async function resolverRango(db: any, _p: any): Promise<unknown> {\n\
         \u{20} const r = await db.from(\"rango\");\n\
         \u{20} return r;\n\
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
    fs::write(
        app.join("panel").join("page.tsx"),
        "import { getMecUser } from \"@/lib/x/auth\";\n\
         import { resolverRango } from \"@/lib/rango\";\n\
         import { Suspense } from \"react\";\n\
         import { Lento } from \"./lento\";\n\
         export default async function Page(_p: any): Promise<unknown> {\n\
         \u{20} const claims = await getMecUser();\n\
         \u{20} const r = await resolverRango(null, null);\n\
         \u{20} void claims; void r;\n\
         \u{20} return (<Suspense fallback=\"x\"><Lento /></Suspense>);\n\
         }\n",
    )
    .unwrap();
    fs::write(
        app.join("panel").join("lento.tsx"),
        "export async function Lento(): Promise<unknown> {\n\
         \u{20} return \"lento\";\n\
         }\n",
    )
    .unwrap();
    dir
}

#[test]
fn alias_con_homonimo_alcanza_fetch_en_bloqueo() {
    // Candado B: el fetch transitivo por `@/` sale en (3) con su
    // archivo:línea y con la page como eslabón.
    let dir = fixture_alias("b");
    let v = json_of(&dir, "/panel");
    let blocking = v["blocking"].as_array().expect("blocking");
    let hit = blocking.iter().find(|b| b["loc"] == "lib/x/auth-core.ts:2");
    assert!(
        hit.is_some(),
        "el fetch tras el alias bloquea desde la page: {blocking:?}"
    );
    assert_eq!(
        hit.unwrap()["eslabon"],
        "app/panel/page.tsx",
        "el eslabón es la page: {hit:?}"
    );
    assert!(
        blocking.iter().any(|b| b["loc"] == "lib/rango.ts:2"
            && b["eslabon"] == "app/panel/page.tsx"),
        "el .from por alias también bloquea: {blocking:?}"
    );
}

/// App del punto C: dos componentes `"use client"` con fetch (uno en
/// `onClick`, otro en `useEffect`) importados por la page, más un fetch
/// de servidor en la propia page.
fn fixture_cliente(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-lat-r1c-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let panel = dir.join("app").join("panel");
    fs::create_dir_all(&panel).unwrap();
    fs::write(dir.join("mcview.toml"), toml()).unwrap();
    fs::write(
        dir.join("app").join("layout.tsx"),
        "export default function RootLayout({ children }: { children: unknown }): unknown {\n\
         \u{20} return children;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        panel.join("boton.tsx"),
        "\"use client\";\n\
         export function Boton(): unknown {\n\
         \u{20} async function clic(): Promise<void> {\n\
         \u{20} \u{20} await fetch(\"/api/clic\");\n\
         \u{20} }\n\
         \u{20} return clic;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        panel.join("efecto.tsx"),
        "\"use client\";\n\
         import { useEffect } from \"react\";\n\
         async function carga(): Promise<void> {\n\
         \u{20} await fetch(\"/api/clic\");\n\
         }\n\
         export function Efecto(): unknown {\n\
         \u{20} useEffect((): void => {\n\
         \u{20} \u{20} void carga();\n\
         \u{20} }, []);\n\
         \u{20} return \"efecto\";\n\
         }\n",
    )
    .unwrap();
    fs::write(
        panel.join("page.tsx"),
        "import { Boton } from \"./boton\";\n\
         import { Efecto } from \"./efecto\";\n\
         export default async function Page(): Promise<unknown> {\n\
         \u{20} const b = Boton();\n\
         \u{20} const e = Efecto();\n\
         \u{20} const r = await fetch(\"/api/server\");\n\
         \u{20} void b; void e;\n\
         \u{20} return r;\n\
         }\n",
    )
    .unwrap();
    dir
}

#[test]
fn fetch_de_cliente_no_bloquea_ni_se_repite() {
    // Candado C: el fetch en `onClick` del componente cliente,
    // importado por la page, no sale en (3); y dos clientes con la misma
    // URL tampoco se juntan en (2). Se listan aparte.
    let dir = fixture_cliente("c");
    let v = json_of(&dir, "/panel");
    let blocking = v["blocking"].as_array().expect("blocking");
    assert!(
        !blocking.iter().any(|b| b["loc"] == "app/panel/boton.tsx:4"),
        "el fetch del cliente no bloquea: {blocking:?}"
    );
    assert!(
        blocking.iter().any(|b| b["loc"] == "app/panel/page.tsx:6"),
        "el fetch del servidor sí bloquea: {blocking:?}"
    );
    let repeated = v["repeated"].as_array().expect("repeated");
    assert!(
        repeated.is_empty(),
        "los dos clientes con la misma URL no se juntan en (2): {repeated:?}"
    );
    let cliente = v["client_waits"].as_array().expect("client_waits");
    let locs: Vec<&str> = cliente
        .iter()
        .map(|c| c["loc"].as_str().unwrap_or(""))
        .collect();
    assert!(
        locs.contains(&"app/panel/boton.tsx:4"),
        "el onClick se lista aparte: {locs:?}"
    );
    assert!(
        locs.contains(&"app/panel/efecto.tsx:4"),
        "el useEffect se lista aparte: {locs:?}"
    );
}

/// App del punto D: dos fetch con plantilla a URLs distintas y un
/// `getUser` repetido de verdad entre proxy y page.
fn fixture_plantilla(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-lat-r1d-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let panel = dir.join("app").join("panel");
    fs::create_dir_all(&panel).unwrap();
    fs::write(dir.join("mcview.toml"), toml()).unwrap();
    fs::write(
        dir.join("proxy.ts"),
        "export const config = { matcher: [\"/panel\"] };\n\
         import { supabase } from \"./app/lib\";\n\
         export default async function proxy(): Promise<void> {\n\
         \u{20} await supabase.auth.getUser();\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("lib.ts"),
        "export const supabase = { auth: { getUser: async () => ({}) } };\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("layout.tsx"),
        "export default function RootLayout({ children }: { children: unknown }): unknown {\n\
         \u{20} return children;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        panel.join("page.tsx"),
        "import { supabase } from \"../lib\";\n\
         export default async function Page({ f }: any): Promise<unknown> {\n\
         \u{20} const a = await fetch(`/api/dashboard/client-filter?f=${f}`);\n\
         \u{20} const b = await fetch(`/api/dashboard/ot-bitacora?f=${f}`);\n\
         \u{20} const g = await supabase.auth.getUser();\n\
         \u{20} void a; void b; void g;\n\
         \u{20} return \"panel\";\n\
         }\n",
    )
    .unwrap();
    dir
}

#[test]
fn plantilla_distinta_no_se_repite_y_getuser_si() {
    // Candado D: dos fetch a URLs distintas no se repiten; dos
    // `getUser` (proxy y page) sí.
    let dir = fixture_plantilla("d");
    let v = json_of(&dir, "/panel");
    let repeated = v["repeated"].as_array().expect("repeated");
    assert!(
        !repeated.iter().any(|g| g["patron"] == "fetch"),
        "las plantillas distintas no se juntan: {repeated:?}"
    );
    let grupo = repeated.iter().find(|g| {
        g["patron"] == "*.auth.getUser" && g["clase"] == "auth"
    });
    assert!(grupo.is_some(), "getUser sí se repite: {repeated:?}");
    assert_eq!(
        grupo.unwrap()["hits"].as_array().map(|h| h.len()),
        Some(2),
        "proxy + page: {repeated:?}"
    );
}

// --- Retorno 2 (T-RUST-19J): la vista entra a funciones envueltas ---

/// App del retorno 2: `leerCuenta`/`motores`/`permiso` son
/// `cache(async () => …)` que alcanzan `.from`; `traeCliente` y
/// `directa` son ayudantes planos. `leerCuenta` se llama desde el proxy
/// y desde la page; la page encadena `motores`/`permiso` sobre `c`.
fn fixture_envuelta(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-lat-r2-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let panel = dir.join("app").join("panel");
    fs::create_dir_all(&panel).unwrap();
    fs::write(dir.join("mcview.toml"), toml()).unwrap();
    fs::write(
        dir.join("proxy.ts"),
        "export const config = { matcher: [\"/panel\"] };\n\
         import { leerCuenta } from \"./app/lib\";\n\
         export default async function proxy(): Promise<void> {\n\
         \u{20} await leerCuenta(\"u1\");\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("layout.tsx"),
        "export default function RootLayout({ children }: { children: unknown }): unknown {\n\
         \u{20} return children;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("lib.ts"),
        "import { cache } from \"react\";\n\
         export const supabase = { from: async (_t: string) => ({}) };\n\
         export const leerCuenta = cache(async (userId: string): Promise<unknown> => {\n\
         \u{20} await supabase.from(\"portal_usuario\");\n\
         });\n\
         export async function traeCliente(): Promise<any> {\n\
         \u{20} return { id: \"1\", x: \"2\" };\n\
         }\n\
         export const motores = cache(async (id: string): Promise<unknown> => {\n\
         \u{20} await supabase.from(\"motores\");\n\
         });\n\
         export const permiso = cache(async (x: string): Promise<unknown> => {\n\
         \u{20} await supabase.from(\"permisos\");\n\
         });\n\
         export async function directa(): Promise<unknown> {\n\
         \u{20} await supabase.from(\"directa\");\n\
         \u{20} return \"d\";\n\
         }\n",
    )
    .unwrap();
    fs::write(
        panel.join("page.tsx"),
        "import { leerCuenta, traeCliente, motores, permiso, directa } from \"../lib\";\n\
         export default async function Page(): Promise<unknown> {\n\
         \u{20} await leerCuenta(\"u1\");\n\
         \u{20} const c = await traeCliente();\n\
         \u{20} const a = await motores(c.id);\n\
         \u{20} const b = await permiso(c.x);\n\
         \u{20} const d = await directa();\n\
         \u{20} void a; void b; void d;\n\
         \u{20} return c;\n\
         }\n",
    )
    .unwrap();
    dir
}

#[test]
fn envuelta_llamada_desde_proxy_y_page_sale_repetida() {
    // Candado 1: `leerCuenta = cache(… .from("portal_usuario") …)`
    // llamada desde proxy y page ⇒ (2) con ambos sitios.
    let dir = fixture_envuelta("repetida");
    let v = json_of(&dir, "/panel");
    let repeated = v["repeated"].as_array().expect("repeated");
    let grupo = repeated.iter().find(|g| {
        g["patron"] == "*.from"
            && g["clase"] == "db"
            && g["literales"] == serde_json::json!(["portal_usuario"])
    });
    assert!(grupo.is_some(), "el .from envuelto se repite: {repeated:?}");
    let hits = grupo.unwrap()["hits"].as_array().unwrap().clone();
    assert_eq!(hits.len(), 2, "proxy + page: {hits:?}");
    let locs: Vec<&str> = hits.iter().map(|h| h["loc"].as_str().unwrap_or("")).collect();
    assert!(
        locs.iter().all(|l| *l == "app/lib.ts:4"),
        "el sitio es el await dentro del cuerpo envuelto: {locs:?}"
    );
    let eslabones: Vec<&str> = hits
        .iter()
        .map(|h| h["eslabon"].as_str().unwrap_or(""))
        .collect();
    assert!(
        eslabones.contains(&"proxy.ts") && eslabones.contains(&"app/panel/page.tsx"),
        "cada sitio con su eslabón: {eslabones:?}"
    );
}

#[test]
fn par_de_envueltas_sobre_cliente_sale_en_serie() {
    // Candado 2: `motores(c.id)` y `permiso(c.x)` (ambas `cache(…)`
    // que alcanzan `.from`, solo dependen de `c`) ⇒ el par sale en (1).
    let dir = fixture_envuelta("serie");
    let v = json_of(&dir, "/panel");
    let serial = v["serial"].as_array().expect("serial");
    let hoja = "app/panel/page.tsx";
    let par = serial.iter().find(|s| {
        s["primero"] == format!("{hoja}:5") && s["segundo"] == format!("{hoja}:6")
    });
    assert!(
        par.is_some(),
        "el par motores+permiso sale en (1): {serial:?}"
    );
    let par = par.unwrap();
    assert_eq!(par["func"], "Page", "el par es de la page: {par}");
    assert_eq!(par["primero_patron"], "*.from", "patrón por el cuerpo: {par}");
    assert_eq!(par["primero_clase"], "db", "clase por el cuerpo: {par}");
    assert_eq!(par["segundo_patron"], "*.from", "patrón por el cuerpo: {par}");
}

#[test]
fn sin_envoltorio_sigue_igual_y_sin_sitios_llamantes() {
    // Candado 3: el ayudante plano (`directa`) sigue marcando su propio
    // sitio en (3); y la propagación es solo de (1): ningún sitio
    // llamante (`page.tsx:5`) aparece en (2) ni en (3).
    let dir = fixture_envuelta("plana");
    let v = json_of(&dir, "/panel");
    let blocking = v["blocking"].as_array().expect("blocking");
    assert!(
        blocking.iter().any(|b| b["loc"] == "app/lib.ts:16"
            && b["eslabon"] == "app/panel/page.tsx"),
        "el .from del ayudante plano sigue bloqueando: {blocking:?}"
    );
    let repeated = v["repeated"].as_array().expect("repeated");
    assert!(
        !repeated.iter().flat_map(|g| g["hits"].as_array().unwrap().clone()).any(|h| {
            h["loc"] == "app/panel/page.tsx:5" || h["loc"] == "app/panel/page.tsx:6"
        }),
        "sin sitios llamantes en (2): {repeated:?}"
    );
    assert!(
        !blocking.iter().any(|b| {
            b["loc"] == "app/panel/page.tsx:5" || b["loc"] == "app/panel/page.tsx:6"
        }),
        "sin sitios llamantes en (3): {blocking:?}"
    );
}

// --- Retorno 3 (T-RUST-19J): alcance de (1), dependencia transitiva e
// import dinámico ---

/// App del punto B: `servicio` vive en un módulo que solo importa la hoja
/// de otra ruta (`/otra`); la ruta `/panel` nunca lo alcanza, aunque sus
/// dos `await carga()` sí propagan costura (carga sí la alcanza `/panel`).
fn fixture_fuera_de_cadena(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-lat-r3b-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let app = dir.join("app");
    fs::create_dir_all(app.join("panel")).unwrap();
    fs::create_dir_all(app.join("otra")).unwrap();
    fs::write(dir.join("mcview.toml"), toml()).unwrap();
    fs::write(
        dir.join("proxy.ts"),
        "export const config = { matcher: [\"/panel\"] };\n\
         import { supabase } from \"./app/lib\";\n\
         export default async function proxy(): Promise<void> {\n\
         \u{20} await supabase.auth.getUser();\n\
         }\n",
    )
    .unwrap();
    fs::write(
        app.join("lib.ts"),
        "export const supabase = { auth: { getUser: async () => ({}) } };\n\
         export async function carga(): Promise<unknown> {\n\
         \u{20} await fetch(\"/api/x\");\n\
         \u{20} return \"c\";\n\
         }\n",
    )
    .unwrap();
    fs::write(
        app.join("servicio.ts"),
        "import { carga } from \"./lib\";\n\
         export async function servicio(): Promise<unknown> {\n\
         \u{20} await carga();\n\
         \u{20} await carga();\n\
         \u{20} return \"s\";\n\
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
    fs::write(
        app.join("panel").join("page.tsx"),
        "import { carga } from \"../lib\";\n\
         export default async function Page(): Promise<unknown> {\n\
         \u{20} await carga();\n\
         \u{20} const r = await fetch(\"/api/panel\");\n\
         \u{20} void r;\n\
         \u{20} return \"panel\";\n\
         }\n",
    )
    .unwrap();
    fs::write(
        app.join("otra").join("page.tsx"),
        "import { servicio } from \"../servicio\";\n\
         export default async function Otra(): Promise<unknown> {\n\
         \u{20} await servicio();\n\
         \u{20} return \"otra\";\n\
         }\n",
    )
    .unwrap();
    dir
}

#[test]
fn serie_fuera_de_la_cadena_no_sale_y_par_lleva_desde() {
    // Candado B: `servicio` (dos `await carga()` en serie) solo lo importa
    // `/otra`: en (1) de `/panel` no sale, aunque sus llamados sí los
    // alcance esta ruta. Y cada par listado lleva `desde`.
    let dir = fixture_fuera_de_cadena("b");
    let v = json_of(&dir, "/panel");
    let serial = v["serial"].as_array().expect("serial");
    assert!(
        !serial.iter().any(|s| s["func"] == "servicio"),
        "el par del servicio de otra ruta no sale en (1): {serial:?}"
    );
    let hoja = "app/panel/page.tsx";
    let par = serial.iter().find(|s| {
        s["primero"] == format!("{hoja}:3") && s["segundo"] == format!("{hoja}:4")
    });
    assert!(par.is_some(), "el par propio de la hoja sí sale: {serial:?}");
    for s in serial {
        let desde = s.get("desde").and_then(|d| d.as_array()).cloned().unwrap_or_default();
        assert!(
            !desde.is_empty(),
            "cada par lleva `desde`: {s:?}"
        );
    }
    assert_eq!(
        par.unwrap()["desde"],
        serde_json::json!([hoja]),
        "el par entra por la hoja: {par:?}"
    );
}

/// App del punto C: `payload` deriva de `base` por un `const` intermedio
/// (dependencia transitiva, no directa); `ok1`/`ok2` son independientes.
fn fixture_transitiva(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-lat-r3c-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let panel = dir.join("app").join("panel");
    fs::create_dir_all(&panel).unwrap();
    fs::write(dir.join("mcview.toml"), toml()).unwrap();
    fs::write(
        dir.join("app").join("layout.tsx"),
        "export default function RootLayout({ children }: { children: unknown }): unknown {\n\
         \u{20} return children;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        panel.join("page.tsx"),
        "export function build(base: unknown, _m: string): unknown {\n\
         \u{20} return { base, _m };\n\
         }\n\
         export default async function Page(): Promise<unknown> {\n\
         \u{20} const base = await fetch(\"/api/a\");\n\
         \u{20} const payload = build(base, \"y\");\n\
         \u{20} const r = await fetch(\"/api/b\", payload);\n\
         \u{20} void r;\n\
         \u{20} const ok1 = await fetch(\"/api/1\");\n\
         \u{20} const ok2 = await fetch(\"/api/2\");\n\
         \u{20} void ok1; void ok2;\n\
         \u{20} return \"panel\";\n\
         }\n",
    )
    .unwrap();
    dir
}

#[test]
fn par_con_dato_derivado_no_sale_e_independiente_si() {
    // Candado C: el segundo `await` usa `payload`, derivado de `base` por
    // un `const` intermedio ⇒ el par 5+7 no sale en (1). El par 9+10
    // (`const ok1 = await …; const ok2 = await …`, sin uso) sí sale.
    let dir = fixture_transitiva("c");
    let v = json_of(&dir, "/panel");
    let serial = v["serial"].as_array().expect("serial");
    let hoja = "app/panel/page.tsx";
    assert!(
        !serial.iter().any(|s| {
            s["primero"] == format!("{hoja}:5") && s["segundo"] == format!("{hoja}:7")
        }),
        "el par con dato derivado no sale en (1): {serial:?}"
    );
    assert!(
        serial.iter().any(|s| {
            s["primero"] == format!("{hoja}:9") && s["segundo"] == format!("{hoja}:10")
        }),
        "el par independiente sí sale en (1): {serial:?}"
    );
}

/// App del punto D: la page envuelve en `cache` una función que trae `h`
/// por `await import("spec")` y la espera; `h` hace `auth.getUser`. El
/// proxy también llama `auth.getUser`.
fn fixture_dinamico(name: &str, spec: &str, con_tsconfig: bool) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcview-lat-r3d-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let panel = dir.join("app").join("panel");
    fs::create_dir_all(&panel).unwrap();
    fs::write(dir.join("mcview.toml"), toml()).unwrap();
    if con_tsconfig {
        fs::write(
            dir.join("tsconfig.json"),
            "{\"compilerOptions\": {\"baseUrl\": \".\", \"paths\": {\"@/*\": [\"./*\"]}}}\n",
        )
        .unwrap();
    }
    fs::write(
        dir.join("proxy.ts"),
        "export const config = { matcher: [\"/panel\"] };\n\
         const sb = { auth: { getUser: async (): Promise<unknown> => ({}) } };\n\
         export default async function proxy(): Promise<void> {\n\
         \u{20} await sb.auth.getUser();\n\
         }\n",
    )
    .unwrap();
    fs::write(
        dir.join("app").join("layout.tsx"),
        "export default function RootLayout({ children }: { children: unknown }): unknown {\n\
         \u{20} return children;\n\
         }\n",
    )
    .unwrap();
    fs::write(
        panel.join("m.ts"),
        "const sb = { auth: { getUser: async (): Promise<unknown> => ({}) }, from: async (_t: string): Promise<unknown> => ({}) };\n\
         export async function h(): Promise<unknown> {\n\
         \u{20} await sb.auth.getUser();\n\
         \u{20} await sb.from(\"sesion\");\n\
         \u{20} return \"h\";\n\
         }\n",
    )
    .unwrap();
    fs::write(
        panel.join("page.tsx"),
        format!(
            "import {{ cache }} from \"react\";\n\
             export const g = cache(async (): Promise<unknown> => {{\n\
             \u{20} const {{ h }} = await import(\"{spec}\");\n\
             \u{20} await h();\n\
             }});\n\
             export default async function Page(): Promise<unknown> {{\n\
             \u{20} await g();\n\
             \u{20} return \"panel\";\n\
             }}\n"
        ),
    )
    .unwrap();
    dir
}

#[test]
fn import_dinamico_alcanza_costuras_de_la_page() {
    // Candado D: `g = cache(… const { h } = await import("./m") …)` con `h`
    // haciendo `auth.getUser`, y el proxy también ⇒ (2) lista ambos
    // sitios y (3) trae las costuras de `h` desde la page.
    let dir = fixture_dinamico("relativo", "./m", false);
    let v = json_of(&dir, "/panel");
    let repeated = v["repeated"].as_array().expect("repeated");
    let grupo = repeated.iter().find(|g| {
        g["patron"] == "*.auth.getUser" && g["clase"] == "auth"
    });
    assert!(grupo.is_some(), "getUser proxy+page por import dinámico: {repeated:?}");
    let hits = grupo.unwrap()["hits"].as_array().unwrap().clone();
    assert_eq!(hits.len(), 2, "proxy + page: {hits:?}");
    let locs: Vec<&str> = hits.iter().map(|h| h["loc"].as_str().unwrap_or("")).collect();
    assert!(locs.contains(&"app/panel/m.ts:3"), "sitio de h: {locs:?}");
    assert!(locs.contains(&"proxy.ts:4"), "sitio del proxy: {locs:?}");
    let eslabones: Vec<&str> = hits
        .iter()
        .map(|h| h["eslabon"].as_str().unwrap_or(""))
        .collect();
    assert!(
        eslabones.contains(&"app/panel/page.tsx") && eslabones.contains(&"proxy.ts"),
        "cada sitio con su eslabón: {eslabones:?}"
    );
    let blocking = v["blocking"].as_array().expect("blocking");
    assert!(
        blocking.iter().any(|b| b["loc"] == "app/panel/m.ts:3"
            && b["eslabon"] == "app/panel/page.tsx"),
        "las costuras de h bloquean desde la page: {blocking:?}"
    );
}

#[test]
fn import_dinamico_con_alias_alcanza_costuras_de_la_page() {
    // Misma costura con spec `@/…` (la forma del repo de referencia):
    // resuelve por tsconfig.
    let dir = fixture_dinamico("alias", "@/app/panel/m", true);
    let v = json_of(&dir, "/panel");
    let repeated = v["repeated"].as_array().expect("repeated");
    let grupo = repeated.iter().find(|g| {
        g["patron"] == "*.auth.getUser" && g["clase"] == "auth"
    });
    assert!(grupo.is_some(), "getUser proxy+page por import dinámico @/: {repeated:?}");
    assert_eq!(
        grupo.unwrap()["hits"].as_array().map(|h| h.len()),
        Some(2),
        "proxy + page: {repeated:?}"
    );
    let blocking = v["blocking"].as_array().expect("blocking");
    assert!(
        blocking.iter().any(|b| b["loc"] == "app/panel/m.ts:3"
            && b["eslabon"] == "app/panel/page.tsx"),
        "las costuras de h bloquean desde la page: {blocking:?}"
    );
}
