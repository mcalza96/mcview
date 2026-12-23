//! Candado T-SEG-02: las acciones externas de los workflows van
//! fijadas por commit de 40 caracteres con la versión en un
//! comentario (`actions/checkout@<sha> # v4.x.y`), `actions/checkout`
//! no persiste credenciales donde ningún paso posterior hace push, y
//! `dtolnay/rust-toolchain` declara `toolchain: stable` explícito
//! (al ir por commit ya no puede tomar la versión del nombre de la
//! rama). `.github/dependabot.yml` revisa solo `github-actions`, una
//! vez al mes y agrupado en un PR.

mod common;

use common::repo_root;
use std::fs;
use std::path::PathBuf;

/// `(ruta con /, contenido)` de cada workflow del repo, ordenados.
fn workflows_del_repo() -> Vec<(String, String)> {
    let dir = repo_root().join(".github").join("workflows");
    let mut rutas: Vec<PathBuf> = fs::read_dir(&dir)
        .expect(".github/workflows existe")
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|x| x == "yml" || x == "yaml")
        })
        .collect();
    rutas.sort();
    rutas
        .iter()
        .map(|p| {
            let rel = p
                .strip_prefix(repo_root())
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/");
            let texto = fs::read_to_string(p).unwrap_or_default();
            (rel, texto)
        })
        .collect()
}

fn es_commit40(ref_: &str) -> bool {
    ref_.len() == 40
        && ref_
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// El comentario abre con una versión (`v4.4.0`, `2.9.3`) o, solo para
/// `dtolnay/rust-toolchain`, con `stable`: esa acción se fija en la
/// cabeza de su rama `stable`, que no publica tags por versión.
fn es_comentario_version(accion: &str, comentario: &str) -> bool {
    let Some(token) = comentario.split_whitespace().next() else {
        return false;
    };
    if token == "stable" {
        return accion == "dtolnay/rust-toolchain";
    }
    let cuerpo = token.strip_prefix('v').unwrap_or(token);
    cuerpo.chars().next().is_some_and(|c| c.is_ascii_digit())
        && cuerpo.contains('.')
        && cuerpo
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == '+')
}

/// Valor tras `uses:` si la línea abre un paso con esa clave; el guion
/// del paso es opcional porque un paso puede abrir con `- name:`.
fn valor_uses(linea: &str) -> Option<&str> {
    let resto = linea.trim_start();
    let resto = resto.strip_prefix("- ").unwrap_or(resto);
    resto.strip_prefix("uses:").map(str::trim)
}

fn indentacion(linea: &str) -> usize {
    linea.len() - linea.trim_start().len()
}

/// La línea sin su guion de lista inicial (`- `), si lo trae.
fn sin_guion_inicial(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix("- ").unwrap_or(s)
}

fn sin_comillas(s: &str) -> &str {
    s.trim().trim_matches('"').trim_matches('\'')
}

/// `marca` aparece entre las líneas del paso que abre en `inicio` y
/// el siguiente paso o dedent.
fn paso_contiene(lineas: &[&str], inicio: usize, marca: &str) -> bool {
    let indent_paso = indentacion(lineas[inicio]);
    for l in &lineas[inicio + 1..] {
        if l.trim().is_empty() {
            continue;
        }
        if indentacion(l) <= indent_paso {
            break;
        }
        if l.trim() == marca {
            return true;
        }
    }
    false
}

#[test]
fn workflows_fijan_acciones_externas_por_commit_con_version() {
    let workflows = workflows_del_repo();
    assert!(
        workflows.iter().any(|(r, _)| r.ends_with(".github/workflows/ci.yml")),
        "debe estar .github/workflows/ci.yml: {:?}",
        workflows.iter().map(|(r, _)| r).collect::<Vec<_>>()
    );
    assert!(
        workflows
            .iter()
            .any(|(r, _)| r.ends_with(".github/workflows/release.yml")),
        "debe estar .github/workflows/release.yml"
    );
    let mut errores = Vec::new();
    let mut total = 0_usize;
    for (rel, texto) in &workflows {
        for (n, linea) in texto.lines().enumerate() {
            if linea.trim_start().starts_with('#') {
                continue;
            }
            let Some(valor) = valor_uses(linea) else {
                continue;
            };
            // Acción local del repo: no es externa, no se fija por commit.
            if valor.starts_with("./") || valor.starts_with("../") {
                continue;
            }
            total += 1;
            let (antes, comentario) = match valor.split_once('#') {
                Some((a, c)) => (a.trim(), Some(c.trim())),
                None => (valor, None),
            };
            let Some((accion, ref_)) = antes.rsplit_once('@') else {
                errores.push(format!("{rel}:{}: `{valor}` sin `@<ref>`", n + 1));
                continue;
            };
            if !es_commit40(ref_) {
                errores.push(format!(
                    "{rel}:{}: `{valor}` no va fijado por un commit de 40 caracteres",
                    n + 1
                ));
            }
            match comentario {
                Some(c) if es_comentario_version(accion, c) => {}
                _ => errores.push(format!(
                    "{rel}:{}: `{valor}` sin comentario de versión (`# vX.Y.Z`)",
                    n + 1
                )),
            }
        }
    }
    assert!(total > 0, "ningún `uses:` externo encontrado en los workflows");
    assert!(errores.is_empty(), "\n{}", errores.join("\n"));
}

#[test]
fn checkout_no_persiste_credenciales() {
    let mut errores = Vec::new();
    let mut total = 0_usize;
    for (rel, texto) in workflows_del_repo() {
        let lineas: Vec<&str> = texto.lines().collect();
        for (i, linea) in lineas.iter().enumerate() {
            let Some(valor) = valor_uses(linea) else {
                continue;
            };
            let accion = valor.split('@').next().unwrap_or("");
            if accion != "actions/checkout" {
                continue;
            }
            total += 1;
            if !paso_contiene(&lineas, i, "persist-credentials: false") {
                errores.push(format!(
                    "{rel}:{}: el paso de actions/checkout no lleva `persist-credentials: false`",
                    i + 1
                ));
            }
        }
    }
    assert!(total > 0, "ningún paso de actions/checkout encontrado");
    assert!(errores.is_empty(), "\n{}", errores.join("\n"));
}

#[test]
fn rust_toolchain_declara_estable_explicito() {
    let mut errores = Vec::new();
    let mut total = 0_usize;
    for (rel, texto) in workflows_del_repo() {
        let lineas: Vec<&str> = texto.lines().collect();
        for (i, linea) in lineas.iter().enumerate() {
            let Some(valor) = valor_uses(linea) else {
                continue;
            };
            let accion = valor.split('@').next().unwrap_or("");
            if accion != "dtolnay/rust-toolchain" {
                continue;
            }
            total += 1;
            if !paso_contiene(&lineas, i, "toolchain: stable") {
                errores.push(format!(
                    "{rel}:{}: dtolnay/rust-toolchain sin `toolchain: stable` explícito",
                    i + 1
                ));
            }
        }
    }
    assert!(total > 0, "ningún paso de dtolnay/rust-toolchain encontrado");
    assert!(errores.is_empty(), "\n{}", errores.join("\n"));
}

/// Nombres de paquete del workspace: los `members` del `Cargo.toml`
/// raíz y el `name` bajo `[package]` de cada manifiesto.
fn paquetes_del_workspace_lista() -> Vec<String> {
    let raiz = fs::read_to_string(repo_root().join("Cargo.toml")).unwrap_or_default();
    let mut miembros: Vec<String> = Vec::new();
    let mut dentro = false;
    for linea in raiz.lines() {
        if linea.contains("members") && linea.contains('[') {
            dentro = true;
        }
        if dentro {
            for trozo in linea.split('"') {
                // Los trozos entre comillas son los miembros; el resto de
                // la línea (`members = [`, `]`) trae espacios o signos.
                if !trozo.is_empty()
                    && !trozo.contains(' ')
                    && !trozo.contains('=')
                    && !trozo.contains('[')
                    && !trozo.contains(']')
                {
                    miembros.push(trozo.to_owned());
                }
            }
            if linea.contains(']') {
                break;
            }
        }
    }
    let mut paquetes = Vec::new();
    for miembro in miembros {
        let texto = fs::read_to_string(repo_root().join(miembro).join("Cargo.toml"))
            .unwrap_or_default();
        let mut en_package = false;
        for linea in texto.lines() {
            let limpia = linea.trim();
            if limpia.starts_with('[') {
                en_package = limpia == "[package]";
            } else if en_package {
                if let Some(nombre) = limpia
                    .strip_prefix("name")
                    .and_then(|r| r.trim_start().strip_prefix('='))
                    .map(|r| sin_comillas(r.trim()).to_owned())
                    .filter(|r| !r.is_empty())
                {
                    paquetes.push(nombre);
                    break;
                }
            }
        }
    }
    paquetes.sort();
    paquetes.dedup();
    paquetes
}

/// Los conjuntos de `-p` que siguen a cada `--entrega` en el texto dado,
/// en orden de aparición (las dos partes de Windows de T-RUST-19EK).
fn partes_entrega(texto: &str) -> Vec<Vec<String>> {
    let mut partes = Vec::new();
    for linea in texto.lines() {
        let tokens: Vec<&str> = linea.split_whitespace().collect();
        let Some(at) = tokens.iter().position(|t| *t == "--entrega") else {
            continue;
        };
        let mut paquete = Vec::new();
        let mut i = at + 1;
        while i + 1 < tokens.len() {
            if tokens[i] == "-p" {
                paquete.push(tokens[i + 1].to_owned());
            }
            i += 1;
        }
        if !paquete.is_empty() {
            partes.push(paquete);
        }
    }
    partes
}

#[test]
fn windows_repartido_cubre_todo_el_workspace_sin_repetir() {
    // T-RUST-19EK: ninguna prueba deja de correr en Windows; la unión de
    // las dos partes es el workspace entero, sin solapes ni huecos.
    let ci = fs::read_to_string(repo_root().join(".github/workflows/ci.yml"))
        .unwrap_or_default();
    let partes = partes_entrega(&ci);
    assert_eq!(partes.len(), 2, "dos partes de Windows: {partes:?}");
    let total: usize = partes.iter().map(Vec::len).sum();
    let mut union: Vec<String> = partes.into_iter().flatten().collect();
    union.sort();
    union.dedup();
    assert_eq!(total, union.len(), "sin paquetes repetidos entre partes");
    assert_eq!(
        union,
        paquetes_del_workspace_lista(),
        "la unión de las partes es el workspace completo"
    );
}

#[test]
fn gate_windows_final_exige_ambas_partes_en_verde() {
    // T-RUST-19EK Do 3: el trabajo que se sigue llamando
    // `gate (windows-latest)` corre aunque una parte falle o se omita y
    // sale rojo si alguna parte no terminó en `success`.
    let ci = fs::read_to_string(repo_root().join(".github/workflows/ci.yml"))
        .unwrap_or_default();
    for marca in [
        "name: gate (windows-latest)",
        "needs: [gate-windows-a, gate-windows-b]",
        "if: always()",
        "PARTE_A: ${{ needs.gate-windows-a.result }}",
        "PARTE_B: ${{ needs.gate-windows-b.result }}",
        "[ \"$PARTE_A\" != \"success\" ] || [ \"$PARTE_B\" != \"success\" ]",
    ] {
        assert!(ci.contains(marca), "falta `{marca}` en ci.yml");
    }
}

#[test]
fn dependabot_solo_github_actions_mensual_y_agrupado() {
    let ruta = repo_root().join(".github").join("dependabot.yml");
    let texto = fs::read_to_string(&ruta).unwrap_or_default();
    assert!(!texto.is_empty(), "falta .github/dependabot.yml");
    let ecosistemas: Vec<String> = texto
        .lines()
        .map(sin_guion_inicial)
        .filter_map(|l| l.strip_prefix("package-ecosystem:"))
        .map(|v| sin_comillas(v).to_owned())
        .collect();
    assert_eq!(
        ecosistemas,
        ["github-actions"],
        ".github/dependabot.yml solo cubre github-actions: {ecosistemas:?}"
    );
    let intervalos: Vec<String> = texto
        .lines()
        .map(sin_guion_inicial)
        .filter_map(|l| l.strip_prefix("interval:"))
        .map(|v| sin_comillas(v).to_owned())
        .collect();
    assert_eq!(
        intervalos,
        ["monthly"],
        ".github/dependabot.yml revisa una vez al mes: {intervalos:?}"
    );
    let lineas: Vec<&str> = texto.lines().map(str::trim).collect();
    assert!(
        lineas.iter().any(|l| *l == "groups:"),
        "sin `groups:` las actualizaciones no van agrupadas en un PR:\n{texto}"
    );
    assert!(
        lineas
            .iter()
            .any(|l| sin_comillas(sin_guion_inicial(l)) == "*"),
        "el grupo no cubre todas las acciones (`patterns: [\"*\"]`):\n{texto}"
    );
}
