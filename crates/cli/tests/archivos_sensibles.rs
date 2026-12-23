//! Candado de T-SEG-03, punto 3: el workflow que marca los archivos
//! sensibles en rojo no puede ser modificado por el PR que revisa.
//! `pull_request_target` toma el workflow de `main`; este test lee el
//! archivo y comprueba cada condicion de ese diseno: sin descarga del
//! PR, sin acciones externas, sin ejecutar nada del PR, permisos solo
//! de lectura, y el autor y el numero del PR entrando por variables
//! de entorno, nunca interpolados dentro del `run:`.

mod common;

use common::repo_root;
use std::fs;
use std::path::PathBuf;

/// El contenido del workflow de archivos sensibles.
fn leer_workflow_sensibles() -> String {
    let ruta: PathBuf = repo_root()
        .join(".github")
        .join("workflows")
        .join("sensibles.yml");
    fs::read_to_string(&ruta)
        .unwrap_or_else(|e| panic!("debe existir {}: {e}", ruta.display()))
}

/// Lo que sigue a la clave `run:` del step: el script de shell.
fn bloque_run(texto: &str) -> &str {
    let pos = texto.find("run: |").expect("el workflow tiene un `run: |`");
    &texto[pos + "run: |".len()..]
}

#[test]
fn usa_pull_request_target_y_no_pull_request_comun() {
    let texto = leer_workflow_sensibles();
    assert!(
        texto
            .lines()
            .any(|l| l.trim() == "pull_request_target:"),
        "debe dispararse con pull_request_target:\n{texto}"
    );
    assert!(
        !texto.lines().any(|l| l.trim() == "pull_request:"),
        "un disparo comun tomaria el workflow del PR:\n{texto}"
    );
}

#[test]
fn no_descarga_el_pr_ni_usa_acciones_externas() {
    let texto = leer_workflow_sensibles();
    assert!(
        !texto.contains("actions/checkout"),
        "no hace checkout del PR:\n{texto}"
    );
    assert!(
        !texto.contains("uses:"),
        "no usa acciones externas (ni ninguna accion):\n{texto}"
    );
    assert!(
        bloque_run(&texto).contains("gh api"),
        "el paso solo pregunta a la API que archivos cambiaron"
    );
}

#[test]
fn permisos_solo_de_lectura() {
    let texto = leer_workflow_sensibles();
    assert!(texto.contains("contents: read"), "contents de lectura:\n{texto}");
    assert!(
        texto.contains("pull-requests: read"),
        "pull-requests de lectura:\n{texto}"
    );
    assert!(
        !texto.contains(": write"),
        "ningun permiso de escritura:\n{texto}"
    );
}

#[test]
fn autor_y_pr_entran_por_entorno_y_nunca_en_el_run() {
    let texto = leer_workflow_sensibles();
    for (clave, fuente) in [
        ("PR_AUTHOR:", "github.event.pull_request.user.login"),
        ("PR_NUMBER:", "github.event.pull_request.number"),
        ("REPO_OWNER:", "github.repository_owner"),
    ] {
        assert!(
            texto
                .lines()
                .any(|l| l.trim().starts_with(clave) && l.contains(fuente)),
            "`{clave}` debe entrar por env desde {fuente}:\n{texto}"
        );
    }
    let run = bloque_run(&texto);
    assert!(
        !run.contains("${{"),
        "ninguna expresion interpolada dentro del run:\n{run}"
    );
    for variable in ["PR_AUTHOR", "PR_NUMBER", "REPO_FULL", "REPO_OWNER"] {
        assert!(
            run.contains(variable),
            "el run usa ${variable} desde el entorno:\n{run}"
        );
    }
}

#[test]
fn el_dueno_sale_en_verde_y_silencioso_antes_de_preguntar() {
    let texto = leer_workflow_sensibles();
    let run = bloque_run(&texto);
    let compara = run
        .find("REPO_OWNER")
        .expect("el run compara contra el dueno del repo");
    let primera_api = run.find("gh api").expect("el run pregunta a la API");
    assert!(
        compara < primera_api,
        "la salida por dueno va antes de cualquier llamada a la API:\n{run}"
    );
    assert!(
        run.contains("exit 0"),
        "en verde el paso termina sin decir nada:\n{run}"
    );
}

#[test]
fn la_lista_de_sensibles_cubre_lo_del_ticket_y_xtask() {
    let texto = leer_workflow_sensibles();
    for patron in [
        "AGENTS.md",
        "CLAUDE.md",
        ".claude/",
        ".opencode/",
        ".agent-relay/",
        ".github/",
        "build.rs",
        "Cargo.toml",
        "Cargo.lock",
        ".cargo/",
        "scripts/",
        // El punto 4: el workflow vigila tambien al control del punto 1.
        "xtask/",
        // Las plantillas que mcview instala: la skill y el hook.
        "skills/",
        "crates/cli/src/hook_opencode.js",
        // Las instrucciones y la configuracion de agentes valen tambien
        // en una subcarpeta, no solo en la raiz.
        "*/AGENTS.md",
        "*/CLAUDE.md",
        "*/.claude/*",
        ".mcp.json",
        "opencode.json",
        ".codex/*",
        ".grok/*",
    ] {
        assert!(texto.contains(patron), "falta el patron {patron}:\n{texto}");
    }
}

#[test]
fn compara_sin_mayusculas_y_no_calla_si_la_lista_queda_corta() {
    let texto = leer_workflow_sensibles();
    let run = bloque_run(&texto);
    assert!(run.contains("shopt -s nocasematch"), "`claude.md` cuenta:\n{run}");
    assert!(
        texto.contains("PR_FILES: ${{ github.event.pull_request.changed_files }}")
            && run.contains("\"$PR_FILES\" -gt 3000"),
        "la API lista 3000 archivos como maximo; pasado eso no sale verde:\n{run}"
    );
}

/// GitHub obedece una linea de la salida que empiece con `::`. El nombre
/// de un archivo del PR nunca puede quedar al comienzo de una linea.
#[test]
fn el_nombre_del_archivo_nunca_abre_una_linea() {
    let texto = leer_workflow_sensibles();
    for linea in bloque_run(&texto).lines().filter(|l| l.contains("printf") || l.contains("echo")) {
        assert!(
            !linea.contains("printf '%s") || !(linea.contains("$archivo") || linea.contains("$sensibles")),
            "imprime un nombre a comienzo de linea: {linea}"
        );
    }
}

#[test]
fn contribucion_explica_la_marca_roja_en_tres_lineas() {
    let ruta: PathBuf = repo_root().join("CONTRIBUTING.md");
    let texto = fs::read_to_string(&ruta)
        .unwrap_or_else(|e| panic!("debe existir {}: {e}", ruta.display()));
    let lineas: Vec<&str> = texto.lines().collect();
    let inicio = lineas
        .iter()
        .position(|l| l.contains("please comment on the pull request"))
        .expect("la seccion Review de CONTRIBUTING.md");
    let parrafo: Vec<&str> = lineas[inicio + 1..]
        .iter()
        .take_while(|l| !l.trim().is_empty())
        .copied()
        .collect();
    assert_eq!(parrafo.len(), 3, "tres lineas tras Review: {parrafo:?}");
    let junto = parrafo.join(" ");
    assert!(
        junto.contains("red check listing them"),
        "explica la marca roja sin tono de sospecha: {junto}"
    );
}

#[test]
fn no_es_un_job_gate() {
    let texto = leer_workflow_sensibles();
    assert!(
        !texto.contains("name: gate"),
        "es un workflow aparte; el motor no lo bloquea:\n{texto}"
    );
    assert!(
        texto.contains("name: archivos sensibles"),
        "el job se llama por lo que marca:\n{texto}"
    );
}
