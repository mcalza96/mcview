//! T-RUST-19GA: Python herencia múltiple en orden C3 y `super()` en
//! mezclas. Cada prueba afirma contra el destino que Python elegiría
//! según `__mro__` (nombres inventados, proyectos mínimos).

mod common;
use common::*;
use std::collections::BTreeSet;
use std::path::Path;

fn proyecto(nombre: &str, files: &[(&str, &str)]) -> Dir {
    let dir = fixture(&format!("herencia19ga-{nombre}"));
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

/// Los símbolos que usan con certeza a `target` (su nombre), sin el
/// archivo: sirve cuando uso y definición comparten archivo.
fn quien(dir: &Path, target: &str) -> BTreeSet<String> {
    let answer = json(dir, &["--orient", target, "--no-twins"]);
    answer["symbol_targets"][0]["uses"]
        .as_array()
        .expect("uses of the symbol")
        .iter()
        .map(|u| u["symbol"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// Los archivos que usan con certeza a `target`.
fn archivos(dir: &Path, target: &str) -> BTreeSet<String> {
    let answer = json(dir, &["--orient", target, "--no-twins"]);
    answer["symbol_targets"][0]["uses"]
        .as_array()
        .expect("uses of the symbol")
        .iter()
        .map(|u| u["file"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// La fila `--calls` de `metodo` en el llamador: `(strong, targets,
/// weak_targets)`. Un autoenlace firme no sale en los usos de
/// `--orient`, así que la Falla 1 se mira acá.
fn llamada(dir: &Path, llamador: &str, metodo: &str) -> (bool, Vec<String>, Vec<String>) {
    let answer = json(dir, &["--calls", llamador]);
    let fila = answer["calls"]
        .as_array()
        .expect("calls")
        .iter()
        .find(|c| c["name"].as_str() == Some(metodo))
        .unwrap_or_else(|| panic!("sin fila {metodo} en {llamador}: {answer}"));
    let textos = |v: &serde_json::Value| -> Vec<String> {
        v.as_array()
            .map(|a| a.iter().filter_map(|t| t.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    };
    (
        fila["strong"].as_bool().unwrap_or(false),
        textos(&fila["targets"]),
        textos(&fila["weak_targets"]),
    )
}

/// `ruta:N` con N la línea `n`-ésima (1-based) que contiene `aguja`.
fn objetivo(ruta: &str, contenido: &str, aguja: &str) -> String {
    objetivo_n(ruta, contenido, aguja, 1)
}

fn objetivo_n(ruta: &str, contenido: &str, aguja: &str, n: usize) -> String {
    let linea = contenido
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(aguja))
        .nth(n - 1)
        .unwrap_or_else(|| panic!("{aguja} (#{n}) no está en {ruta}"))
        .0
        + 1;
    format!("{ruta}:{linea}")
}

const CEDRO: &str = r#"class Cedro:
    def ajuste_tejo(self):
        return 1
    def arma_tejo(self):
        return 2
"#;

#[test]
fn rombo_por_self_y_por_clase() {
    let lados = r#"from cedro import Cedro

class CedroSur(Cedro):
    pass

class CedroNorte(Cedro):
    def ajuste_tejo(self):
        return 3

class CedroDoble(CedroSur, CedroNorte):
    def probar_auto(self):
        return self.ajuste_tejo()
    def probar_clase(self):
        return CedroDoble.ajuste_tejo()
"#;
    let dir = proyecto("rombo", &[("src/cedro.py", CEDRO), ("src/lados.py", lados)]);
    let base = quien(&dir, &objetivo("src/cedro.py", CEDRO, "def ajuste_tejo"));
    assert!(!base.contains("probar_auto"), "base: {base:?}");
    assert!(!base.contains("probar_clase"), "base: {base:?}");
    let norte = quien(&dir, &objetivo("src/lados.py", lados, "def ajuste_tejo"));
    assert!(norte.contains("probar_auto"), "norte: {norte:?}");
    assert!(norte.contains("probar_clase"), "norte: {norte:?}");
}

#[test]
fn rombo_tres_niveles_por_anotacion() {
    let lados = r#"from cedro import Cedro

class CedroSur(Cedro):
    pass

class CedroSurSur(CedroSur):
    pass

class CedroNorte(Cedro):
    def ajuste_tejo(self):
        return 3

class CedroDoble(CedroSurSur, CedroNorte):
    pass
"#;
    let uso = r#"from lados import CedroDoble

def probar_tres(x: CedroDoble):
    return x.ajuste_tejo()
"#;
    let dir = proyecto(
        "tres-niveles",
        &[("src/cedro.py", CEDRO), ("src/lados.py", lados), ("src/uso.py", uso)],
    );
    let base = archivos(&dir, &objetivo("src/cedro.py", CEDRO, "def ajuste_tejo"));
    assert!(!base.contains("src/uso.py"), "base: {base:?}");
    let norte = archivos(&dir, &objetivo("src/lados.py", lados, "def ajuste_tejo"));
    assert!(norte.contains("src/uso.py"), "norte: {norte:?}");
}

#[test]
fn rombo_repartido_con_reexportacion() {
    let norte = r#"from cedro import Cedro

class CedroNorte(Cedro):
    def ajuste_tejo(self):
        return 3
"#;
    let sur = r#"from cedro import Cedro

class CedroSur(Cedro):
    pass
"#;
    let paquete = "from norte import CedroNorte\n";
    let doble = r#"from sur import CedroSur
from paquete import CedroNorte

class CedroDoble(CedroSur, CedroNorte):
    def probar_reexport(self):
        return self.ajuste_tejo()
"#;
    let dir = proyecto(
        "reexport",
        &[
            ("src/cedro.py", CEDRO),
            ("src/norte.py", norte),
            ("src/sur.py", sur),
            ("src/paquete/__init__.py", paquete),
            ("src/doble.py", doble),
        ],
    );
    let base = quien(&dir, &objetivo("src/cedro.py", CEDRO, "def ajuste_tejo"));
    assert!(!base.contains("probar_reexport"), "base: {base:?}");
    let nortes = quien(&dir, &objetivo("src/norte.py", norte, "def ajuste_tejo"));
    assert!(nortes.contains("probar_reexport"), "norte: {nortes:?}");
}

#[test]
fn base_externa_en_medio() {
    let lados = r#"from cedro import Cedro
from fuera_inventada import BaseExterna

class CedroSur(BaseExterna, Cedro):
    pass

class CedroNorte(Cedro):
    def ajuste_tejo(self):
        return 3

class CedroDoble(CedroSur, CedroNorte):
    def probar_externa(self):
        return self.ajuste_tejo()
"#;
    let dir = proyecto("externa", &[("src/cedro.py", CEDRO), ("src/lados.py", lados)]);
    let base = quien(&dir, &objetivo("src/cedro.py", CEDRO, "def ajuste_tejo"));
    assert!(!base.contains("probar_externa"), "base: {base:?}");
    let norte = quien(&dir, &objetivo("src/lados.py", lados, "def ajuste_tejo"));
    assert!(norte.contains("probar_externa"), "norte: {norte:?}");
}

#[test]
fn jerarquia_invalida_no_afirma() {
    let lados = r#"from cedro import Cedro

class CedroSur(Cedro):
    pass

class CedroNorte(Cedro):
    pass

class CedroAlfa(CedroSur, CedroNorte):
    pass

class CedroBeta(CedroNorte, CedroSur):
    pass

class CedroDobleMal(CedroAlfa, CedroBeta):
    def probar_mala(self):
        return self.ajuste_tejo()
"#;
    let dir = proyecto("invalida", &[("src/cedro.py", CEDRO), ("src/lados.py", lados)]);
    let base = quien(&dir, &objetivo("src/cedro.py", CEDRO, "def ajuste_tejo"));
    assert!(!base.contains("probar_mala"), "base: {base:?}");
}

#[test]
fn ciclo_no_afirma() {
    let lados = r#"from cedro import Cedro

class CedroCicloA(Cedro, CedroCicloB):
    def probar_ciclo(self):
        return self.ajuste_tejo()

class CedroCicloB(CedroCicloA):
    pass
"#;
    let dir = proyecto("ciclo", &[("src/cedro.py", CEDRO), ("src/lados.py", lados)]);
    let base = quien(&dir, &objetivo("src/cedro.py", CEDRO, "def ajuste_tejo"));
    assert!(!base.contains("probar_ciclo"), "base: {base:?}");
}

#[test]
fn campo_heredado_en_rombo() {
    let destino = r#"class DestinoCedro:
    def accion_campo(self):
        return 1

class DestinoNorte:
    def accion_campo(self):
        return 2
"#;
    let cedro = r#"from destinos import DestinoCedro

class Cedro:
    cota = DestinoCedro()
"#;
    let norte = r#"from cedro import Cedro
from destinos import DestinoNorte

class CedroNorte(Cedro):
    cota = DestinoNorte()
"#;
    let doble = r#"from cedro import Cedro
from norte import CedroNorte

class CedroSur(Cedro):
    pass

class CedroDoble(CedroSur, CedroNorte):
    def probar_campo(self):
        return self.cota.accion_campo()
"#;
    let dir = proyecto(
        "campo",
        &[
            ("src/destinos.py", destino),
            ("src/cedro.py", cedro),
            ("src/norte.py", norte),
            ("src/doble.py", doble),
        ],
    );
    let cedro_files = archivos(
        &dir,
        &objetivo_n("src/destinos.py", destino, "def accion_campo", 1),
    );
    assert!(!cedro_files.contains("src/doble.py"), "cedro: {cedro_files:?}");
    let norte_files = archivos(
        &dir,
        &objetivo_n("src/destinos.py", destino, "def accion_campo", 2),
    );
    assert!(norte_files.contains("src/doble.py"), "norte: {norte_files:?}");
}

const MEZCLA: &str = r#"class MedialTejo:
    def arma_tejo(self):
        return super().arma_tejo()
"#;

#[test]
fn mezcla_con_un_heredero() {
    let final_ = r#"from cedro import Cedro
from mezcla import MedialTejo

class CedroFinal(MedialTejo, Cedro):
    pass
"#;
    let dir = proyecto(
        "mezcla-uno",
        &[("src/cedro.py", CEDRO), ("src/mezcla.py", MEZCLA), ("src/final.py", final_)],
    );
    let base = archivos(&dir, &objetivo("src/cedro.py", CEDRO, "def arma_tejo"));
    assert!(base.contains("src/mezcla.py"), "base: {base:?}");
}

#[test]
fn mezcla_con_dos_que_coinciden() {
    let otro = r#"from cedro import Cedro

class CedroOtro(Cedro):
    pass
"#;
    let final_ = r#"from cedro import Cedro
from mezcla import MedialTejo
from otro import CedroOtro

class CedroFinalA(MedialTejo, Cedro):
    pass

class CedroFinalB(MedialTejo, CedroOtro):
    pass
"#;
    let dir = proyecto(
        "mezcla-coinciden",
        &[
            ("src/cedro.py", CEDRO),
            ("src/mezcla.py", MEZCLA),
            ("src/otro.py", otro),
            ("src/final.py", final_),
        ],
    );
    let base = archivos(&dir, &objetivo("src/cedro.py", CEDRO, "def arma_tejo"));
    assert!(base.contains("src/mezcla.py"), "base: {base:?}");
}

#[test]
fn mezcla_con_dos_que_difieren() {
    let segundo = r#"class CedroSegundo:
    def arma_tejo(self):
        return 9
"#;
    let final_ = r#"from cedro import Cedro
from mezcla import MedialTejo
from segundo import CedroSegundo

class CedroFinalA(MedialTejo, Cedro):
    pass

class CedroFinalB(MedialTejo, CedroSegundo):
    pass
"#;
    let dir = proyecto(
        "mezcla-difieren",
        &[
            ("src/cedro.py", CEDRO),
            ("src/mezcla.py", MEZCLA),
            ("src/segundo.py", segundo),
            ("src/final.py", final_),
        ],
    );
    let base = archivos(&dir, &objetivo("src/cedro.py", CEDRO, "def arma_tejo"));
    assert!(!base.contains("src/mezcla.py"), "base: {base:?}");
    let segundo_q = archivos(&dir, &objetivo("src/segundo.py", segundo, "def arma_tejo"));
    assert!(!segundo_q.contains("src/mezcla.py"), "segundo: {segundo_q:?}");
}

#[test]
fn mezcla_con_base_que_no_tiene_el_metodo() {
    // La mezcla tiene una única base, pero sin `arma_tejo`: manda el
    // heredero, como en la mezcla sin bases.
    let sin_arma = r#"class CedroSinArma:
    def ajuste_tejo(self):
        return 1
"#;
    let mezcla = r#"from sin_arma import CedroSinArma

class MedialConSin(CedroSinArma):
    def arma_tejo(self):
        return super().arma_tejo()
"#;
    let final_ = r#"from cedro import Cedro
from mezcla import MedialConSin

class CedroFinal(MedialConSin, Cedro):
    pass
"#;
    let dir = proyecto(
        "mezcla-con-base-sin",
        &[
            ("src/cedro.py", CEDRO),
            ("src/sin_arma.py", sin_arma),
            ("src/mezcla.py", mezcla),
            ("src/final.py", final_),
        ],
    );
    let base = archivos(&dir, &objetivo("src/cedro.py", CEDRO, "def arma_tejo"));
    assert!(base.contains("src/mezcla.py"), "base: {base:?}");
}

#[test]
fn mezcla_sin_herederos() {
    let dir = proyecto(
        "mezcla-solo",
        &[("src/cedro.py", CEDRO), ("src/mezcla.py", MEZCLA)],
    );
    let base = archivos(&dir, &objetivo("src/cedro.py", CEDRO, "def arma_tejo"));
    assert!(!base.contains("src/mezcla.py"), "base: {base:?}");
}

#[test]
fn super_con_varias_bases() {
    let lados = r#"from cedro import Cedro

class CedroSur(Cedro):
    pass

class CedroNorte(Cedro):
    def arma_tejo(self):
        return 3

class CedroDoble(CedroSur, CedroNorte):
    def arma_tejo(self):
        return super().arma_tejo()
"#;
    let dir = proyecto("super-varias", &[("src/cedro.py", CEDRO), ("src/lados.py", lados)]);
    let base = archivos(&dir, &objetivo("src/cedro.py", CEDRO, "def arma_tejo"));
    assert!(!base.contains("src/lados.py"), "base: {base:?}");
    let norte = archivos(&dir, &objetivo("src/lados.py", lados, "def arma_tejo"));
    assert!(norte.contains("src/lados.py"), "norte: {norte:?}");
}

#[test]
fn super_clase_propia_y_otra_clase() {
    let lados = r#"from cedro import Cedro

class CedroSur(Cedro):
    pass

class CedroNorte(Cedro):
    def arma_tejo(self):
        return 3

class CedroDoble(CedroSur, CedroNorte):
    def arma_tejo(self):
        return super(CedroDoble, self).arma_tejo()
    def arma_desde_otra(self):
        return super(Cedro, self).arma_tejo()
"#;
    let dir = proyecto("super-clase", &[("src/cedro.py", CEDRO), ("src/lados.py", lados)]);
    let nortes = quien(&dir, &objetivo("src/lados.py", lados, "def arma_tejo"));
    assert!(nortes.contains("arma_tejo"), "norte: {nortes:?}");
    assert!(!nortes.contains("arma_desde_otra"), "norte: {nortes:?}");
    let base = quien(&dir, &objetivo("src/cedro.py", CEDRO, "def arma_tejo"));
    assert!(!base.contains("arma_desde_otra"), "base: {base:?}");
}

#[test]
fn herencia_simple_igual_que_hoy() {
    let cadena = r#"from cedro import Cedro

class CedroSur(Cedro):
    pass

class CedroNieto(CedroSur):
    def probar_simple(self):
        return self.ajuste_tejo()
    def arma_tejo(self):
        return super().arma_tejo()
"#;
    let dir = proyecto("simple", &[("src/cedro.py", CEDRO), ("src/lados.py", cadena)]);
    let base = quien(&dir, &objetivo("src/cedro.py", CEDRO, "def ajuste_tejo"));
    assert!(base.contains("probar_simple"), "base ajuste: {base:?}");
    let base_arma = quien(&dir, &objetivo("src/cedro.py", CEDRO, "def arma_tejo"));
    assert!(base_arma.contains("arma_tejo"), "base arma: {base_arma:?}");
}

#[test]
fn super_simple_ya_resuelto_no_cambia() {
    // La mezcla ya tiene base con el método: manda su propia base,
    // aunque un heredero ponga otra clase con el método delante.
    let mezcla = r#"from cedro import Cedro

class MedialConBase(Cedro):
    def arma_tejo(self):
        return super().arma_tejo()
"#;
    let otro = r#"class CedroSegundo:
    def arma_tejo(self):
        return 9
"#;
    let final_ = r#"from mezcla import MedialConBase
from otro import CedroSegundo

class CedroFinal(MedialConBase, CedroSegundo):
    pass
"#;
    let dir = proyecto(
        "super-propia",
        &[
            ("src/cedro.py", CEDRO),
            ("src/mezcla.py", mezcla),
            ("src/otro.py", otro),
            ("src/final.py", final_),
        ],
    );
    let base = archivos(&dir, &objetivo("src/cedro.py", CEDRO, "def arma_tejo"));
    assert!(base.contains("src/mezcla.py"), "base: {base:?}");
    let segundo = archivos(&dir, &objetivo("src/otro.py", otro, "def arma_tejo"));
    assert!(!segundo.contains("src/mezcla.py"), "segundo: {segundo:?}");
}

// ── Devolución T-RUST-19GA: un `super()` sin destino no se apunta a sí
// mismo ni se afirma por otra vía, y una base externa o desconocida
// delante de la local en una búsqueda por `super()` anula la afirmación.

#[test]
fn super_sin_destino_no_se_apunta_a_si_mismo() {
    let boveda = r#"class BovedaTejo(dict):
    def __borra_tejo__(self, clave):
        return super().__borra_tejo__(clave)
"#;
    let dir = proyecto("super-sin-destino", &[("src/boveda.py", boveda)]);
    let propio = objetivo("src/boveda.py", boveda, "def __borra_tejo__");
    let (strong, targets, weak) = llamada(&dir, "__borra_tejo__", "__borra_tejo__");
    assert!(!strong, "propio {propio}: {targets:?}");
    assert!(!targets.iter().chain(&weak).any(|t| t.contains("__borra_tejo__")), "{targets:?}");
}

#[test]
fn super_clase_propia_sin_destino_no_se_apunta_a_si_mismo() {
    let boveda = r#"class BovedaTejo(dict):
    def __borra_tejo__(self, clave):
        return super(BovedaTejo, self).__borra_tejo__(clave)
"#;
    let dir = proyecto("super-clase-sin-destino", &[("src/boveda.py", boveda)]);
    let propio = objetivo("src/boveda.py", boveda, "def __borra_tejo__");
    let (strong, targets, weak) = llamada(&dir, "__borra_tejo__", "__borra_tejo__");
    assert!(!strong, "propio {propio}: {targets:?}");
    assert!(!targets.iter().chain(&weak).any(|t| t.contains("__borra_tejo__")), "{targets:?}");
}

#[test]
fn super_campo_sin_destino_no_toca_al_contenedor() {
    let cofre = r#"class CofreTejo:
    def accion_tejo(self):
        return super().cajoncito_tejo.accion_tejo()
"#;
    let dir = proyecto("super-campo-sin-destino", &[("src/cofre.py", cofre)]);
    let propio = objetivo("src/cofre.py", cofre, "def accion_tejo");
    let (strong, targets, weak) = llamada(&dir, "accion_tejo", "accion_tejo");
    assert!(!strong, "propio {propio}: {targets:?}");
    assert!(!targets.iter().chain(&weak).any(|t| t.contains("accion_tejo")), "{targets:?}");
}

#[test]
fn super_retorno_sin_destino_no_toca_al_contenedor() {
    let cofre = r#"class CofreTejo:
    def accion_tejo(self):
        return super().crea_tejo().accion_tejo()
"#;
    let dir = proyecto("super-retorno-sin-destino", &[("src/cofre.py", cofre)]);
    let propio = objetivo("src/cofre.py", cofre, "def accion_tejo");
    let (strong, targets, weak) = llamada(&dir, "accion_tejo", "accion_tejo");
    assert!(!strong, "propio {propio}: {targets:?}");
    assert!(!targets.iter().chain(&weak).any(|t| t.contains("accion_tejo")), "{targets:?}");
}

const LOCAL_MOLDE: &str = r#"class LocalTejo:
    def molde_tejo(self):
        return 1
"#;

#[test]
fn base_externa_delante_de_local_en_super_no_afirma() {
    let lados = r#"from registro_fuera import FormatoExterno

class LocalTejo:
    def molde_tejo(self):
        return 1

class JuntaTejo(FormatoExterno, LocalTejo):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let dir = proyecto("externa-delante-super", &[("src/lados.py", lados)]);
    let quien = quien(&dir, &objetivo("src/lados.py", lados, "def molde_tejo"));
    assert!(!quien.contains("molde_tejo"), "quien: {quien:?}");
}

#[test]
fn mezcla_con_externa_y_heredera_no_afirma_a_local() {
    let mezcla = r#"from registro_fuera import FormatoExterno

class MezclaTejo(FormatoExterno):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let final_ = r#"from lados import LocalTejo
from mezcla import MezclaTejo

class FinalTejo(MezclaTejo, LocalTejo):
    pass
"#;
    let dir = proyecto(
        "mezcla-externa-heredera",
        &[("src/lados.py", LOCAL_MOLDE), ("src/mezcla.py", mezcla), ("src/final.py", final_)],
    );
    let local_q = archivos(&dir, &objetivo("src/lados.py", LOCAL_MOLDE, "def molde_tejo"));
    assert!(!local_q.contains("src/mezcla.py"), "local: {local_q:?}");
}

#[test]
fn externa_indirecta_por_base_local_bloquea_en_super() {
    let lados = r#"from registro_fuera import FormatoExterno

class PuertaTejo(FormatoExterno):
    pass

class LocalTejo:
    def molde_tejo(self):
        return 1

class JuntaTejo(PuertaTejo, LocalTejo):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let dir = proyecto("externa-indirecta-super", &[("src/lados.py", lados)]);
    let quien = quien(&dir, &objetivo("src/lados.py", lados, "def molde_tejo"));
    assert!(!quien.contains("molde_tejo"), "quien: {quien:?}");
}

#[test]
fn heredera_con_duda_anula_el_acuerdo_en_super() {
    let mezcla = r#"class MezclaTejo:
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let lados = r#"from mezcla import MezclaTejo
from registro_fuera import FormatoExterno

class PuertaTejo(FormatoExterno):
    pass

class LocalTejo:
    def molde_tejo(self):
        return 1

class FinalLimpioTejo(MezclaTejo, LocalTejo):
    pass

class FinalDudosoTejo(MezclaTejo, PuertaTejo, LocalTejo):
    pass
"#;
    let dir = proyecto(
        "heredera-con-duda",
        &[("src/mezcla.py", mezcla), ("src/lados.py", lados)],
    );
    let local_q = archivos(&dir, &objetivo("src/lados.py", lados, "def molde_tejo"));
    assert!(!local_q.contains("src/mezcla.py"), "local: {local_q:?}");
}

#[test]
fn metodo_en_local_antes_de_externa_sigue_firme_en_super() {
    // Una sola base local, que hereda de una externa y define el
    // método: en el orden va antes que la externa, así que sigue firme.
    let lados = r#"from registro_fuera import FormatoExterno

class LocalTejo(FormatoExterno):
    def molde_tejo(self):
        return 1

class UnaTejo(LocalTejo):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let dir = proyecto("local-antes-externa", &[("src/lados.py", lados)]);
    let quien = quien(&dir, &objetivo("src/lados.py", lados, "def molde_tejo"));
    assert!(quien.contains("molde_tejo"), "quien: {quien:?}");
}

#[test]
fn metodo_en_local_antes_de_externa_en_heredera_sigue_firme() {
    let mezcla = r#"class MezclaTejo:
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let lados = r#"from mezcla import MezclaTejo
from registro_fuera import FormatoExterno

class LocalTejo(FormatoExterno):
    def molde_tejo(self):
        return 1

class FinalTejo(MezclaTejo, LocalTejo):
    pass
"#;
    let dir = proyecto(
        "local-antes-externa-heredera",
        &[("src/mezcla.py", mezcla), ("src/lados.py", lados)],
    );
    let local_q = archivos(&dir, &objetivo("src/lados.py", lados, "def molde_tejo"));
    assert!(local_q.contains("src/mezcla.py"), "local: {local_q:?}");
}

#[test]
fn excepciones_importadas_no_bloquean_en_super() {
    let local = r#"class LocalTejo:
    def molde_objeto_tejo(self):
        return 1
    def molde_abc_tejo(self):
        return 2
    def molde_generico_tejo(self):
        return 3
    def molde_protocolo_tejo(self):
        return 4
"#;
    let juntas = r#"import abc
import typing
from local import LocalTejo
from typing import Protocol

class JuntaObjetoTejo(object, LocalTejo):
    def molde_objeto_tejo(self):
        return super().molde_objeto_tejo()

class JuntaAbcTejo(abc.ABC, LocalTejo):
    def molde_abc_tejo(self):
        return super().molde_abc_tejo()

class JuntaGenericaTejo(typing.Generic[T], LocalTejo):
    def molde_generico_tejo(self):
        return super().molde_generico_tejo()

class JuntaProtocoloTejo(Protocol, LocalTejo):
    def molde_protocolo_tejo(self):
        return super().molde_protocolo_tejo()
"#;
    let dir = proyecto(
        "excepciones-importadas",
        &[("src/local.py", local), ("src/juntas.py", juntas)],
    );
    for (metodo, llamador) in [
        ("molde_objeto_tejo", "molde_objeto_tejo"),
        ("molde_abc_tejo", "molde_abc_tejo"),
        ("molde_generico_tejo", "molde_generico_tejo"),
        ("molde_protocolo_tejo", "molde_protocolo_tejo"),
    ] {
        let quien = quien(&dir, &objetivo("src/local.py", local, &format!("def {metodo}")));
        assert!(quien.contains(llamador), "{metodo}: {quien:?}");
    }
}

#[test]
fn generico_suelto_sin_importar_no_es_excepcion_en_super() {
    // Generic[T] sin import: el nombre suelto no es la excepción.
    let lados = r#"class LocalTejo:
    def molde_tejo(self):
        return 1

class JuntaTejo(Generic[T], LocalTejo):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let dir = proyecto("generico-suelto", &[("src/lados.py", lados)]);
    let quien = quien(&dir, &objetivo("src/lados.py", lados, "def molde_tejo"));
    assert!(!quien.contains("molde_tejo"), "quien: {quien:?}");
}

#[test]
fn abc_suelto_sin_importar_no_es_excepcion_en_super() {
    let lados = r#"class LocalTejo:
    def molde_tejo(self):
        return 1

class JuntaTejo(ABC, LocalTejo):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let dir = proyecto("abc-suelto", &[("src/lados.py", lados)]);
    let quien = quien(&dir, &objetivo("src/lados.py", lados, "def molde_tejo"));
    assert!(!quien.contains("molde_tejo"), "quien: {quien:?}");
}

#[test]
fn generico_de_otro_modulo_no_es_excepcion_en_super() {
    // Importado, pero no de typing: tampoco es la excepción.
    let lados = r#"from registro_fuera import Generic

class LocalTejo:
    def molde_tejo(self):
        return 1

class JuntaTejo(Generic, LocalTejo):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let dir = proyecto("generico-de-otro", &[("src/lados.py", lados)]);
    let quien = quien(&dir, &objetivo("src/lados.py", lados, "def molde_tejo"));
    assert!(!quien.contains("molde_tejo"), "quien: {quien:?}");
}

#[test]
fn super_init_con_excepcion_importada_sigue_firme() {
    let local = r#"class LocalTejo:
    def __init__(self):
        pass
"#;
    let junta = r#"from local import LocalTejo
from typing import Generic

class JuntaTejo(Generic[T], LocalTejo):
    def __init__(self):
        super().__init__()
"#;
    let dir = proyecto(
        "super-init-excepcion",
        &[("src/local.py", local), ("src/junta.py", junta)],
    );
    let quien = quien(&dir, &objetivo("src/local.py", local, "def __init__"));
    assert!(quien.contains("__init__"), "quien: {quien:?}");
}

#[test]
fn super_init_con_externa_delante_no_afirma() {
    let lados = r#"from registro_fuera import FormatoExterno

class LocalTejo:
    def __init__(self):
        pass

class JuntaTejo(FormatoExterno, LocalTejo):
    def __init__(self):
        super().__init__()
"#;
    let dir = proyecto("super-init-externa", &[("src/lados.py", lados)]);
    let quien = quien(&dir, &objetivo("src/lados.py", lados, "def __init__"));
    assert!(!quien.contains("__init__"), "quien: {quien:?}");
}

#[test]
fn no_super_con_externa_delante_sigue_igual() {
    // `self.m()`, `Clase.m()` y una anotación no son búsquedas por
    // `super()`: con la externa delante siguen afirmando a la local.
    let lados = r#"from registro_fuera import FormatoExterno

class LocalTejo:
    def molde_tejo(self):
        return 1

class JuntaTejo(FormatoExterno, LocalTejo):
    def probar_auto(self):
        return self.molde_tejo()
    def probar_clase(self):
        return JuntaTejo.molde_tejo()

def probar_anotacion(x: JuntaTejo):
    return x.molde_tejo()
"#;
    let dir = proyecto("no-super-externa", &[("src/lados.py", lados)]);
    let quien = quien(&dir, &objetivo("src/lados.py", lados, "def molde_tejo"));
    assert!(quien.contains("probar_auto"), "auto: {quien:?}");
    assert!(quien.contains("probar_clase"), "clase: {quien:?}");
    assert!(quien.contains("probar_anotacion"), "anotacion: {quien:?}");
}

// ── Tercera vuelta (reporte del revisor): mismo nombre en dos archivos,
// base que no es un nombre, y heredera de la mezcla dentro de una función.

#[test]
fn dos_bases_mismo_nombre_en_dos_archivos() {
    // Cada archivo define su RaizTejo. En el MRO de DobleTejo va
    // primero la RaizTejo de tejo_sur (vía SurTejo), antes que
    // NorteTejo: el método es el de esa RaizTejo, no el de NorteTejo.
    let sur = r#"class RaizTejo:
    def molde_tejo(self):
        return 1

class SurTejo(RaizTejo):
    pass
"#;
    let norte = r#"from tejo_sur import RaizTejo

class RaizTejo:
    def molde_tejo(self):
        return 2

class NorteTejo(RaizTejo):
    def molde_tejo(self):
        return 3
"#;
    let doble = r#"from tejo_norte import NorteTejo
from tejo_sur import SurTejo

class DobleTejo(SurTejo, NorteTejo):
    def probar_tejo(self):
        return self.molde_tejo()
"#;
    let dir = proyecto(
        "mismo-nombre-dos-archivos",
        &[("src/tejo_sur.py", sur), ("src/tejo_norte.py", norte), ("src/tejo_doble.py", doble)],
    );
    let raiz_sur = quien(&dir, &objetivo("src/tejo_sur.py", sur, "def molde_tejo"));
    assert!(raiz_sur.contains("probar_tejo"), "raiz sur: {raiz_sur:?}");
    let raiz_norte = quien(&dir, &objetivo_n("src/tejo_norte.py", norte, "def molde_tejo", 1));
    assert!(!raiz_norte.contains("probar_tejo"), "raiz norte: {raiz_norte:?}");
    let norte_q = quien(&dir, &objetivo_n("src/tejo_norte.py", norte, "def molde_tejo", 2));
    assert!(!norte_q.contains("probar_tejo"), "norte: {norte_q:?}");
}

#[test]
fn base_calculada_en_mezcla_no_afirma_a_la_segunda() {
    // La base de la mezcla sale de una llamada: cuenta como base
    // desconocida en su posición, delante de SegundoTejo en la
    // heredera. El super() de la mezcla no afirma a SegundoTejo.
    let fabrica = r#"class RaizFabricaTejo:
    def molde_tejo(self):
        return 1
"#;
    let mezcla = r#"from fabrica_tejo import RaizFabricaTejo

def crear_tejo():
    return RaizFabricaTejo

class MezclaTejo(crear_tejo()):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let segundo = r#"class SegundoTejo:
    def molde_tejo(self):
        return 2
"#;
    let final_ = r#"from mezcla_tejo import MezclaTejo
from segundo_tejo import SegundoTejo

class FinalTejo(MezclaTejo, SegundoTejo):
    pass
"#;
    let dir = proyecto(
        "base-calculada-mezcla",
        &[
            ("src/fabrica_tejo.py", fabrica),
            ("src/mezcla_tejo.py", mezcla),
            ("src/segundo_tejo.py", segundo),
            ("src/final_tejo.py", final_),
        ],
    );
    let segundo_q = archivos(&dir, &objetivo("src/segundo_tejo.py", segundo, "def molde_tejo"));
    assert!(!segundo_q.contains("src/mezcla_tejo.py"), "segundo: {segundo_q:?}");
}

#[test]
fn base_namedtuple_delante_no_afirma_en_super() {
    let segundo = r#"class SegundoTejo:
    def molde_tejo(self):
        return 2
"#;
    let mezcla = r#"from collections import namedtuple
from segundo_tejo import SegundoTejo

class MezclaTejo(namedtuple("MezclaTejo", []), SegundoTejo):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let dir = proyecto(
        "base-namedtuple-super",
        &[("src/segundo_tejo.py", segundo), ("src/mezcla_tejo.py", mezcla)],
    );
    let segundo_q = archivos(&dir, &objetivo("src/segundo_tejo.py", segundo, "def molde_tejo"));
    assert!(!segundo_q.contains("src/mezcla_tejo.py"), "segundo: {segundo_q:?}");
}

#[test]
fn metaclass_no_es_base_en_super() {
    // metaclass= no es una base: no bloquea ni entra en el orden. La
    // mezcla llega a LocalTejo por su heredera, como sin metaclase.
    let local = r#"class LocalTejo:
    def molde_tejo(self):
        return 1
"#;
    let mezcla = r#"class MetaTejo(type):
    pass

class MezclaTejo(metaclass=MetaTejo):
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let final_ = r#"from local_tejo import LocalTejo
from mezcla_tejo import MezclaTejo

class FinalTejo(MezclaTejo, LocalTejo):
    pass
"#;
    let dir = proyecto(
        "metaclass-no-es-base",
        &[("src/local_tejo.py", local), ("src/mezcla_tejo.py", mezcla), ("src/final_tejo.py", final_)],
    );
    let local_q = archivos(&dir, &objetivo("src/local_tejo.py", local, "def molde_tejo"));
    assert!(local_q.contains("src/mezcla_tejo.py"), "local: {local_q:?}");
}

#[test]
fn heredera_en_funcion_que_difiere_anula_la_mezcla() {
    // FinalBTejo nace dentro de una función y heredaría a
    // SegundoTejo tras la mezcla: las herederas no coinciden y el
    // super() de la mezcla no afirma a RaizTejo.
    let raiz = r#"class RaizTejo:
    def molde_tejo(self):
        return 1
"#;
    let mezcla = r#"class MezclaTejo:
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let segundo = r#"class SegundoTejo:
    def molde_tejo(self):
        return 2
"#;
    let finala = r#"from mezcla_tejo import MezclaTejo
from raiz_tejo import RaizTejo

class FinalATejo(MezclaTejo, RaizTejo):
    pass
"#;
    let finalb = r#"from mezcla_tejo import MezclaTejo
from segundo_tejo import SegundoTejo

def crear_finalb_tejo():
    class FinalBTejo(MezclaTejo, SegundoTejo):
        pass
    return FinalBTejo
"#;
    let dir = proyecto(
        "heredera-en-funcion-difiere",
        &[
            ("src/raiz_tejo.py", raiz),
            ("src/mezcla_tejo.py", mezcla),
            ("src/segundo_tejo.py", segundo),
            ("src/finala_tejo.py", finala),
            ("src/finalb_tejo.py", finalb),
        ],
    );
    let raiz_q = archivos(&dir, &objetivo("src/raiz_tejo.py", raiz, "def molde_tejo"));
    assert!(!raiz_q.contains("src/mezcla_tejo.py"), "raiz: {raiz_q:?}");
    let segundo_q = archivos(&dir, &objetivo("src/segundo_tejo.py", segundo, "def molde_tejo"));
    assert!(!segundo_q.contains("src/mezcla_tejo.py"), "segundo: {segundo_q:?}");
}

#[test]
fn heredera_en_funcion_que_coincide_participa() {
    // Si el orden de la heredera de la función se puede seguir y
    // coincide con la otra heredera, participa como cualquier otra.
    let raiz = r#"class RaizTejo:
    def molde_tejo(self):
        return 1
"#;
    let mezcla = r#"class MezclaTejo:
    def molde_tejo(self):
        return super().molde_tejo()
"#;
    let finala = r#"from mezcla_tejo import MezclaTejo
from raiz_tejo import RaizTejo

class FinalATejo(MezclaTejo, RaizTejo):
    pass
"#;
    let finalb = r#"from mezcla_tejo import MezclaTejo
from raiz_tejo import RaizTejo

def crear_finalb_tejo():
    class FinalBTejo(MezclaTejo, RaizTejo):
        pass
    return FinalBTejo
"#;
    let dir = proyecto(
        "heredera-en-funcion-coincide",
        &[
            ("src/raiz_tejo.py", raiz),
            ("src/mezcla_tejo.py", mezcla),
            ("src/finala_tejo.py", finala),
            ("src/finalb_tejo.py", finalb),
        ],
    );
    let raiz_q = archivos(&dir, &objetivo("src/raiz_tejo.py", raiz, "def molde_tejo"));
    assert!(raiz_q.contains("src/mezcla_tejo.py"), "raiz: {raiz_q:?}");
}
