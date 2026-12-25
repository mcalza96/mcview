//! T-RUST-19FM (cli): un comentario JSDoc entre una firma de
//! sobrecarga y su cuerpo no parte la función: `--impact` del
//! ejemplo lista exactamente el archivo definidor y el segundo
//! archivo que importa a quien la usa. Nombres inventados, rutas
//! con `/`.

mod common;
use common::*;

use std::path::Path;

fn archivos_producto_19fm(dir: &Path, target: &str) -> Vec<String> {
    let v = json(dir, &["--orient", target, "--impact"]);
    v["impact"][0]["product_files"]
        .as_array()
        .unwrap_or_else(|| panic!("product_files: {v}"))
        .iter()
        .map(|f| f.as_str().expect("route").to_owned())
        .collect()
}

// El ejemplo del ticket con nombres inventados: firma, JSDoc, cuerpo;
// `publicaFm` usa la sobrecargada en el mismo archivo y un segundo
// archivo importa a `publicaFm`.
#[test]
fn impacto_lista_exacta_con_comentario_entre_firma_y_cuerpo() {
    let dir = fixture("impacto-sobrecarga-19fm");
    write(
        &dir,
        "mcview.toml",
        "[project]\nname = \"mini19fm\"\nroot = \".\"\nlanguage = \"typescript\"\n\n\
         [roots]\ndirs = [\"src/\"]\nproduct_dirs = [\"src/\"]\n",
    );
    write(
        &dir,
        "src/a19fm.ts",
        "export function transforma19fm(v: number): number;\n\
         /** nota */\n\
         export function transforma19fm(v: any) { return v; }\n\
         export function publica19fm(n: number) { return transforma19fm(n); }\n",
    );
    write(
        &dir,
        "src/b19fm.ts",
        "import { publica19fm } from \"./a19fm\";\n\
         export function usa19fm() { return publica19fm(1); }\n",
    );
    assert_eq!(
        archivos_producto_19fm(&dir.0, "src/a19fm.ts::transforma19fm"),
        vec!["src/a19fm.ts", "src/b19fm.ts"],
        "lista exacta de archivos de --impact de transforma19fm"
    );
    // `publica19fm` no se usa dentro de su propio archivo: solo llega
    // el segundo archivo que la importa.
    assert_eq!(
        archivos_producto_19fm(&dir.0, "src/a19fm.ts::publica19fm"),
        vec!["src/b19fm.ts"],
        "lista exacta de archivos de --impact de publica19fm"
    );
}
