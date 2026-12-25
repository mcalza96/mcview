//! T-RUST-19FN (cli): un paquete propio con salida compilada no
//! versionada se enlaza a su fuente. `--impact` de la función
//! exportada lista exactamente los archivos que la alcanzan por la
//! constante importada desde el paquete, por el import directo de
//! la función, y ningún homónimo de un tercer archivo. Nombres
//! inventados, rutas con `/`.

mod common;
use common::*;

use std::path::Path;

fn archivos_producto(dir: &Path, target: &str) -> Vec<String> {
    let v = json(dir, &["--orient", target, "--impact"]);
    v["impact"][0]["product_files"]
        .as_array()
        .unwrap_or_else(|| panic!("product_files: {v}"))
        .iter()
        .map(|f| f.as_str().expect("route").to_owned())
        .collect()
}

#[test]
fn impacto_exacto_constante_funcion_y_homonimo() {
    let dir = fixture("impacto-paquete-compilado-19fn");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini19fn\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"packages/\", \"src/\"]\nproduct_dirs = [\"packages/\", \"src/\"]\n",
    );
    write(
        &dir,
        "packages/lib/package.json",
        "{\"name\":\"@fn/lib\",\"exports\":{\"./core\":\"./dist/core.js\"}}\n",
    );
    write(
        &dir,
        "packages/lib/src/core.ts",
        "export const selloFn19 = () => { return 1; };\n\
         export const carpetaFn19 = { con: selloFn19 };\n",
    );
    // Tercer archivo con los mismos nombres, sin importar a nadie.
    write(
        &dir,
        "src/homo19.ts",
        "export const selloFn19 = () => { return 2; };\n\
         export const carpetaFn19 = { con: selloFn19 };\n",
    );
    // La constante del paquete: quien la importa alcanza a la
    // función a través de ella.
    write(
        &dir,
        "src/usaConst19.ts",
        "import { carpetaFn19 } from \"@fn/lib/core\";\n\
         export const viaCarpeta19 = carpetaFn19;\n",
    );
    // La función: import directo desde el mismo paquete.
    write(
        &dir,
        "src/usaFunc19.ts",
        "import { selloFn19 } from \"@fn/lib/core\";\n\
         export function viaFuncion19() { return selloFn19(); }\n",
    );

    // Constante (vía `carpetaFn19`), función (import directo) y el
    // propio archivo que define la constante: lista exacta, sin el
    // homónimo del tercer archivo.
    assert_eq!(
        archivos_producto(&dir.0, "packages/lib/src/core.ts::selloFn19"),
        vec![
            "packages/lib/src/core.ts",
            "src/usaConst19.ts",
            "src/usaFunc19.ts"
        ],
        "impacto exacto de la funcion por constante, directa y con homonimo"
    );
    // El homónimo del tercer archivo solo se nombra a sí mismo (su
    // constante local); nada de los imports llega a él.
    assert_eq!(
        archivos_producto(&dir.0, "src/homo19.ts::selloFn19"),
        vec!["src/homo19.ts"],
        "el homonimo no hereda el impacto de los imports"
    );
}
