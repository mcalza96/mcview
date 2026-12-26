//! A module constant whose value is a call that wraps a function is that
//! function: written as the first argument, or inside another wrapping call.
//! Names are invented for these cases.

mod common;
use common::*;

fn nombres(src: &str) -> Vec<String> {
    hechos(src).symbols.iter().map(|s| s.name.clone()).collect()
}

#[test]
fn cadena_que_parte_de_una_llamada() {
    let f = hechos(
        "function ayuda(v: number): number { return v * 2; }\n\
         export const guarda = creaAccion({ metodo: \"x\" }).revisa(regla).ejecuta(async (v) => ayuda(v));\n\
         export const suma = creaTabla<Fila>()((v) => ayuda(v));\n",
    );
    let n: Vec<&str> = f.symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(n, vec!["ayuda", "guarda", "suma"]);
    for linea in [2, 3] {
        assert!(
            f.ref_sites.iter().any(|r| r.name == "ayuda" && r.line == linea),
            "line {linea}: {:?}",
            f.ref_sites
        );
    }
}

#[test]
fn envolturas_anidadas() {
    assert_eq!(
        nombres(
            "export const Caja = memo(forwardRef((p, r) => null));\n\
             export const Fila = React.memo(React.forwardRef((p, r) => null));\n\
             export const Tapa = conTema(conBorde((p) => null) as Tipo);\n"
        ),
        vec!["Caja", "Fila", "Tapa"]
    );
}

#[test]
fn un_metodo_que_cuelga_de_un_nombre_da_un_dato() {
    assert!(nombres(
        "export const esquema = v.objeto({ a: v.texto() }).revisa((d) => d.a);\n\
         export const otro = base.revisa((d) => d.a);\n\
         const doble = pruebas.falsa(() => 1);\n"
    )
    .is_empty());
}

#[test]
fn los_metodos_del_lenguaje_dan_un_dato() {
    assert!(nombres(
        "export const filas = lee().map((x) => x);\n\
         export const listo = carga().then((x) => x);\n\
         export const uno = lee().filter((x) => x).find((x) => x);\n"
    )
    .is_empty());
}

#[test]
fn ni_locales_ni_objetos_ni_patrones() {
    assert_eq!(
        nombres(
            "function fuera() { const dentro = crea().ejecuta(() => 1); return dentro; }\n\
             export const conObjeto = crea().ejecuta({ alFinal: () => 1 });\n\
             export const { a } = crea().ejecuta(() => 1);\n"
        ),
        vec!["fuera"]
    );
}
