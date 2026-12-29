//! T-RUST-19GP retorno 2 (punto 2): un archivo sin definiciones al que
//! un importador reexporta avisa en `users_note` (texto, JSON y MCP)
//! que quienes importan el índice no están contados; sin reexporte no
//! hay nota. Nombres inventados.

mod common;
use common::*;
use std::path::Path;

fn proyecto_ts(dir: &Path) {
    write(
        dir,
        "mcview.toml",
        "[project]\nname = \"gp3-ts\"\nroot = \".\"\nlanguage = \"typescript\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(dir, "package.json", "{\"name\":\"x\"}\n");
    write(
        dir,
        "src/estado/valores.ts",
        "export const LIMITE_ESTADO = 3\nexport const OTRO_VALOR = 4\n",
    );
    write(
        dir,
        "src/estado/index.ts",
        "export * from './valores'\n",
    );
    write(
        dir,
        "src/puerta.ts",
        "import { LIMITE_ESTADO } from './estado/valores'\nexport { LIMITE_ESTADO }\n",
    );
    write(
        dir,
        "src/usa1.ts",
        "import { LIMITE_ESTADO } from './estado'\nexport function marca1() { return LIMITE_ESTADO }\n",
    );
    write(
        dir,
        "src/usa2.ts",
        "import { LIMITE_ESTADO } from './estado'\nexport function marca2() { return LIMITE_ESTADO }\n",
    );
    write(
        dir,
        "src/usa3.ts",
        "import { LIMITE_ESTADO } from './puerta'\nexport function marca3() { return LIMITE_ESTADO }\n",
    );
}

#[test]
fn ts_reexporte_por_indice_avisa_en_texto_json_y_mcp() {
    let dir = fixture("gp3-ts");
    proyecto_ts(&dir.0);

    let nota = "src/estado/index.ts re-exports this file; \
        the 2 files that import src/estado/index.ts are not counted here; \
        src/puerta.ts re-exports this file; \
        the 1 file that imports src/puerta.ts is not counted here";
    let (code, out, err) = run(&dir.0, &["--orient", "src/estado/valores.ts", "--no-twins"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        out.contains(&format!("firm users: 2 direct (2 in production) — {nota}")),
        "primera línea con directos y nota: {out}"
    );

    let v = json(&dir.0, &["--orient", "src/estado/valores.ts", "--no-twins"]);
    assert_eq!(v["symbols"], 0, "{v}");
    assert_eq!(v["no_definitions"], true, "{v}");
    assert_eq!(v["users_note"].as_str().unwrap_or(""), nota, "{v}");

    let vm = mcp(
        &dir.0,
        "mcview_orient",
        serde_json::json!({"target": "src/estado/valores.ts"}),
    );
    assert_eq!(vm["users_note"].as_str().unwrap_or(""), nota, "MCP: {vm}");
}

#[test]
fn py_import_local_muestra_el_motivo_real() {
    let dir = fixture("gp3-py-limpia");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp3-limpia\"\nroot = \".\"\nlanguage = \"python\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(&dir.0, "pk/__init__.py", "# paquete\n");
    write(&dir.0, "pk/util.py", "def limpia():\n    return 1\n");
    write(
        &dir.0,
        "pk/usa_local.py",
        "def envoltura():\n    from pk.util import limpia\n    return limpia()\n",
    );
    write(
        &dir.0,
        "pk/usa_plano.py",
        "import pk.util\n\ndef marca_plana():\n    return pk.util.limpia()\n",
    );
    write(
        &dir.0,
        "pk/usa_suelta.py",
        "def suelta():\n    return limpia()\n",
    );

    let v = json(&dir.0, &["--orient", "limpia", "--no-twins"]);
    let t = &v["symbol_targets"][0];
    assert_eq!(t["firm_users"], 3, "{v}");
    let uso = |simbolo: &str| {
        t["uses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["symbol"] == simbolo)
            .unwrap_or_else(|| panic!("uso de {simbolo}: {v}"))
    };
    // T-RUST-19GT: la fila es la llamada real tras el import local,
    // con su motivo, no la línea del import.
    assert_eq!(
        uso("envoltura")["why"], "imported from pk.util",
        "el import local muestra el motivo del uso real: {v}"
    );
    assert_eq!(
        uso("marca_plana")["why"],
        "pk.util.limpia, pk.util imported from pk.util",
        "{v}"
    );
    assert_eq!(uso("suelta")["why"], "only definition with this name", "{v}");
}

#[test]
fn ts_muchos_indices_nombra_tres_y_cuenta_el_resto() {
    let dir = fixture("gp3-ts-muchos");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp3-tsm\"\nroot = \".\"\nlanguage = \"typescript\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(&dir.0, "package.json", "{\"name\":\"x\"}\n");
    write(
        &dir.0,
        "src/valores.ts",
        "export const LIMITE_COMUN = 3\n",
    );
    for n in 1..=4 {
        write(
            &dir.0,
            &format!("src/b{n}.ts"),
            "export * from './valores'\n",
        );
        write(
            &dir.0,
            &format!("src/u_b{n}.ts"),
            &format!(
                "import {{ LIMITE_COMUN }} from './b{n}'\nexport function marca_b{n}() {{ return LIMITE_COMUN }}\n"
            ),
        );
    }

    let v = json(&dir.0, &["--orient", "src/valores.ts", "--no-twins"]);
    let nota = v["users_note"].as_str().unwrap_or("");
    assert!(nota.contains("src/b1.ts re-exports this file"), "{nota}");
    assert!(nota.contains("src/b2.ts re-exports this file"), "{nota}");
    assert!(nota.contains("src/b3.ts re-exports this file"), "{nota}");
    assert!(!nota.contains("src/b4.ts re-exports"), "el cuarto no se nombra: {nota}");
    assert!(nota.contains("and 1 more"), "dice cuántos quedan: {nota}");

    let (code, out, err) = run(&dir.0, &["--orient", "src/valores.ts", "--no-twins"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        out.contains("firm users: 4 direct (4 in production) — "),
        "cuenta solo directos: {out}"
    );
}

#[test]
fn py_init_reexporta_y_avisa() {
    let dir = fixture("gp3-py");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp3-py\"\nroot = \".\"\nlanguage = \"python\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(
        &dir.0,
        "pk/__init__.py",
        "from .ajustes import LIMITE\nfrom .ajustes import *\n",
    );
    write(&dir.0, "pk/ajustes.py", "LIMITE = 3\n");
    write(
        &dir.0,
        "pk/usa_a.py",
        "from pk import LIMITE\n\ndef marca_a():\n    return LIMITE\n",
    );
    write(
        &dir.0,
        "pk/usa_b.py",
        "from pk import LIMITE as LIMITE_B\n\ndef marca_b():\n    return LIMITE_B\n",
    );

    let nota = "pk/__init__.py re-exports this file; \
        the 2 files that import pk/__init__.py are not counted here";
    let (code, out, err) = run(&dir.0, &["--orient", "pk/ajustes.py", "--no-twins"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        out.contains(&format!("firm users: 1 direct (1 in production) — {nota}")),
        "primera línea con directos y nota: {out}"
    );

    let v = json(&dir.0, &["--orient", "pk/ajustes.py", "--no-twins"]);
    assert_eq!(v["symbols"], 0, "{v}");
    assert_eq!(v["users_note"].as_str().unwrap_or(""), nota, "{v}");

    let vm = mcp(
        &dir.0,
        "mcview_orient",
        serde_json::json!({"target": "pk/ajustes.py"}),
    );
    assert_eq!(vm["users_note"].as_str().unwrap_or(""), nota, "MCP: {vm}");
}

#[test]
fn sin_reexporte_no_hay_nota() {
    let dir = fixture("gp3-ts-sin");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp3-sin\"\nroot = \".\"\nlanguage = \"typescript\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(&dir.0, "package.json", "{\"name\":\"x\"}\n");
    write(
        &dir.0,
        "src/valores.ts",
        "export const LIMITE_SIN = 3\n",
    );
    write(
        &dir.0,
        "src/directo.ts",
        "import { LIMITE_SIN } from './valores'\nexport function marca_sin() { return LIMITE_SIN }\n",
    );

    let (code, out, err) = run(&dir.0, &["--orient", "src/valores.ts", "--no-twins"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(
        out.contains("firm users: 1 (1 in production)"),
        "sin nota la línea queda como hoy: {out}"
    );
    assert!(!out.contains("re-exports"), "sin reexporte no se dice: {out}");

    let v = json(&dir.0, &["--orient", "src/valores.ts", "--no-twins"]);
    assert_eq!(v["symbols"], 0, "{v}");
    assert!(v.get("users_note").is_none(), "JSON sin nota: {v}");

    let vm = mcp(
        &dir.0,
        "mcview_orient",
        serde_json::json!({"target": "src/valores.ts"}),
    );
    assert!(vm.get("users_note").is_none(), "MCP sin nota: {vm}");
}

/// `import type`, el import sin nombres y el dinámico también importan el
/// archivo; `export type … from` también lo reexporta.
#[test]
fn ts_import_de_tipo_sin_nombres_y_dinamico_cuentan() {
    let dir = fixture("gp3-ts-formas");
    write(
        &dir.0,
        "mcview.toml",
        "[project]\nname = \"gp3-tf\"\nroot = \".\"\nlanguage = \"typescript\"\n\n[roots]\ndirs = [\"./\"]\n",
    );
    write(&dir.0, "package.json", "{\"name\":\"x\"}\n");
    write(&dir.0, "src/base.ts", "export type Molde = { a: number }\n");
    write(&dir.0, "src/moldes.ts", "export * from './base'\n");
    write(&dir.0, "src/index.ts", "export type { Molde } from './moldes'\n");
    write(&dir.0, "src/tipo.ts", "import type { Molde } from './moldes'\nexport function f1(m: Molde) { return m.a }\n");
    write(&dir.0, "src/pelado.ts", "import './moldes'\nexport function f2() { return 1 }\n");
    write(&dir.0, "src/dinamico.ts", "export async function f3() { return import('./moldes') }\n");
    write(&dir.0, "src/pagina.astro", "---\nimport './moldes'\nconst x = 1\n---\n<p>{x}</p>\n");
    write(&dir.0, "src/ajeno.ts", "export function f4() { return './moldes' }\n");

    let v = json(&dir.0, &["--orient", "src/moldes.ts", "--no-twins"]);
    let texto = v["incoming"].to_string();
    for f in ["src/index.ts", "src/tipo.ts", "src/pelado.ts", "src/dinamico.ts", "src/pagina.astro"] {
        assert!(texto.contains(f), "falta {f}: {v}");
    }
    assert!(!texto.contains("src/ajeno.ts"), "un texto suelto no importa: {v}");
    assert!(
        v["users_note"].as_str().unwrap_or("").contains("src/index.ts re-exports this file"),
        "{v}"
    );
}
