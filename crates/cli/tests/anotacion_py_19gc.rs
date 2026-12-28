//! T-RUST-19GC: Python — la anotación escrita manda sobre las
//! reasignaciones sin anotación, y los contenedores anidados se siguen
//! por acceso, `.get()`, `.values()`, `.items()` y al recorrerlos.
//! Nombres inventados; cada caso en positivo y en negativo.

mod common;
use common::*;
use std::path::Path;

fn proyecto(nombre: &str, files: &[(&str, &str)]) -> Dir {
    let dir = fixture(&format!("anotacion19gc-{nombre}"));
    write(&dir, "src/tipos.py", TIPOS);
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

const TIPOS: &str = r#"class TizaVerde:
    def accion_tiza(self):
        return 1


class TizaRoja:
    def accion_tiza(self):
        return 2


class TizaHija(TizaVerde):
    pass


def fabrica_sin_retorno(cfg=None):
    pass
"#;

/// `(strong, targets, weak_targets)` de la llamada a `metodo` en `llamador`.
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

fn objetivo_n(ruta: &str, contenido: &str, aguja: &str, n: usize) -> String {
    let linea = contenido
        .lines()
        .enumerate()
        .filter(|(_, l)| l.contains(aguja))
        .nth(n - 1)
        .unwrap_or_else(|| panic!("{aguja} (#{n}) no está en {ruta}"))
        .0
        + 1;
    format!("{ruta}:{linea}:accion_tiza")
}

fn verde() -> String {
    objetivo_n("src/tipos.py", TIPOS, "def accion_tiza", 1)
}

fn roja() -> String {
    objetivo_n("src/tipos.py", TIPOS, "def accion_tiza", 2)
}

fn fuerte_a(dir: &Path, llamador: &str, objetivo: &str) {
    let (strong, targets, _weak) = llamada(dir, llamador, "accion_tiza");
    assert!(strong, "{llamador}: no es fuerte: {targets:?}");
    assert!(targets.contains(&objetivo.to_owned()), "{llamador}: {targets:?} != {objetivo}");
}

fn no_fuerte_a(dir: &Path, llamador: &str, objetivo: &str) {
    // Un enlace por nombre solo también lista candidatos en `targets`;
    // lo que se niega es el enlace firme a ese destino.
    let (strong, targets, _weak) = llamada(dir, llamador, "accion_tiza");
    assert!(
        !(strong && targets.contains(&objetivo.to_owned())),
        "{llamador}: no debía afirmar fuerte {objetivo}: {targets:?}"
    );
}

const IMPORTA: &str = "from tipos import TizaVerde, TizaRoja, TizaHija, fabrica_sin_retorno\n\n";

// ── A: campos ──────────────────────────────────────────────────────────

#[test]
fn campo_declarado_reasignado_llamada_sin_retorno() {
    let caso = format!(
        "{IMPORTA}class CajaUno:\n    def __init__(self):\n        self._p: TizaVerde | None = None\n    def pon(self, cfg):\n        self._p = fabrica_sin_retorno(cfg)\n    def usa_campo_llamada(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-llamada", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "usa_campo_llamada", &verde());
}

#[test]
fn campo_declarado_reasignado_constructor_igual() {
    let caso = format!(
        "{IMPORTA}class CajaDos:\n    def __init__(self):\n        self._p: TizaVerde | None = None\n    def pon(self):\n        self._p = TizaVerde()\n    def usa_campo_ctor(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-ctor", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "usa_campo_ctor", &verde());
}

#[test]
fn campo_declarado_reasignado_parametro_sin_tipo() {
    let caso = format!(
        "{IMPORTA}class CajaTres:\n    def __init__(self, v):\n        self._p: TizaVerde | None = None\n        self._p = v\n    def usa_campo_param(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-param", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "usa_campo_param", &verde());
}

#[test]
fn campo_declarado_despues_de_la_asignacion_en_el_archivo() {
    // El método que asigna va antes que `__init__` en el archivo.
    let caso = format!(
        "{IMPORTA}class CajaTarde:\n    def pon(self, v):\n        self._p = v\n    def __init__(self):\n        self._p: TizaVerde | None = None\n    def usa_campo_tarde(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-tarde", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "usa_campo_tarde", &verde());
}

#[test]
fn campo_de_clase_declarado_reasignado_sin_anotar() {
    let caso = format!(
        "{IMPORTA}class CajaClase:\n    _p: TizaVerde | None = None\n    def pon(self, v):\n        self._p = v\n    def usa_campo_clase(self):\n        return self._p.accion_tiza()\n\nclass CajaClaseDos:\n    _p: TizaVerde\n    def __init__(self, v):\n        self._p = v\n    def usa_campo_clase_dos(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-clase", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "usa_campo_clase", &verde());
    fuerte_a(&dir, "usa_campo_clase_dos", &verde());
}

#[test]
fn campo_sin_anotacion_con_dos_tipos_no_afirma() {
    let caso = format!(
        "{IMPORTA}class CajaSinAnot:\n    def __init__(self):\n        self._p = TizaVerde()\n    def pon(self):\n        self._p = TizaRoja()\n    def usa_campo_sin_anot(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-sin-anot", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "usa_campo_sin_anot", &verde());
    no_fuerte_a(&dir, "usa_campo_sin_anot", &roja());
}

#[test]
fn campo_con_dos_anotaciones_distintas_no_afirma() {
    let caso = format!(
        "{IMPORTA}class CajaDosAnot:\n    def __init__(self):\n        self._p: TizaVerde = TizaVerde()\n        self._p: TizaRoja = TizaRoja()\n    def usa_campo_dos_anot(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-dos-anot", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "usa_campo_dos_anot", &verde());
    no_fuerte_a(&dir, "usa_campo_dos_anot", &roja());
}

#[test]
fn campo_union_de_dos_tipos_no_afirma_mas_que_hoy() {
    let caso = format!(
        "{IMPORTA}class CajaUnion:\n    def __init__(self):\n        self._p: TizaVerde | TizaRoja = TizaVerde()\n    def pon(self, v):\n        self._p = v\n    def usa_campo_union(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-union", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "usa_campo_union", &verde());
    no_fuerte_a(&dir, "usa_campo_union", &roja());
}

#[test]
fn campo_any_y_object_no_afirman() {
    let caso = format!(
        "from typing import Any\n\n{IMPORTA}class CajaAny:\n    def __init__(self):\n        self._p: Any = None\n    def pon(self, v):\n        self._p = v\n    def usa_campo_any(self):\n        return self._p.accion_tiza()\n\nclass CajaObjeto:\n    def __init__(self):\n        self._p: object = None\n    def pon(self, v):\n        self._p = v\n    def usa_campo_objeto(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-any", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "usa_campo_any", &verde());
    no_fuerte_a(&dir, "usa_campo_any", &roja());
    no_fuerte_a(&dir, "usa_campo_objeto", &verde());
    no_fuerte_a(&dir, "usa_campo_objeto", &roja());
}

#[test]
fn campo_tipo_no_entendido_no_afirma() {
    let caso = format!(
        "{IMPORTA}class CajaRara:\n    def __init__(self):\n        self._p: MagiaInventada[TizaVerde] = None\n    def pon(self, v):\n        self._p = v\n    def usa_campo_rara(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-rara", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "usa_campo_rara", &verde());
}

#[test]
fn campo_declarado_reasignado_constructor_distinto_no_afirma() {
    // Decisión documentada: en un campo, un tipo conocido distinto
    // deja el campo sin afirmar, como hoy.
    let caso = format!(
        "{IMPORTA}class CajaDistinta:\n    def __init__(self):\n        self._p: TizaVerde | None = None\n    def pon(self):\n        self._p = TizaRoja()\n    def usa_campo_distinta(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-distinta", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "usa_campo_distinta", &verde());
    no_fuerte_a(&dir, "usa_campo_distinta", &roja());
}

#[test]
fn campo_declarado_reasignado_subclase_sigue_como_hoy() {
    let caso = format!(
        "{IMPORTA}class CajaSub:\n    def __init__(self):\n        self._p: TizaVerde | None = None\n    def pon(self):\n        self._p = TizaHija()\n    def usa_campo_sub(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-sub", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "usa_campo_sub", &verde());
}

#[test]
fn campo_declarado_en_la_base_reasignado_en_la_hija() {
    let caso = format!(
        "{IMPORTA}class BaseTiza:\n    def __init__(self):\n        self._p: TizaVerde | None = None\n    def pon_en_base(self, v):\n        self._p = v\n\nclass HijaTiza(BaseTiza):\n    def pon_en_hija(self, v):\n        self._p = v\n    def usa_campo_hija(self):\n        return self._p.accion_tiza()\n"
    );
    let dir = proyecto("campo-herencia", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "usa_campo_hija", &verde());
}

// ── A: locales y parámetros ────────────────────────────────────────────

#[test]
fn local_declarado_reasignado_sin_tipo_conocido() {
    let caso = format!(
        "{IMPORTA}def local_llamada():\n    m: TizaVerde | None = None\n    m = fabrica_sin_retorno()\n    return m.accion_tiza()\n\ndef local_param(v):\n    m: TizaVerde | None = None\n    m = v\n    return m.accion_tiza()\n\ndef local_ctor_igual():\n    m: TizaVerde | None = None\n    m = TizaVerde()\n    return m.accion_tiza()\n"
    );
    let dir = proyecto("local-sin-tipo", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "local_llamada", &verde());
    fuerte_a(&dir, "local_param", &verde());
    fuerte_a(&dir, "local_ctor_igual", &verde());
}

#[test]
fn local_declarado_reasignado_conocido_distinto_manda_el_valor() {
    let caso = format!(
        "{IMPORTA}def local_roja():\n    m: TizaVerde | None = None\n    m = TizaRoja()\n    return m.accion_tiza()\n\ndef local_sin_anot_dos():\n    m = TizaVerde()\n    m = TizaRoja()\n    return m.accion_tiza()\n"
    );
    let dir = proyecto("local-distinto", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "local_roja", &roja());
    // Sin anotación nada cambia: manda la última asignación, como hoy.
    fuerte_a(&dir, "local_sin_anot_dos", &roja());
}

#[test]
fn local_con_dos_anotaciones_distintas_no_afirma() {
    let caso = format!(
        "{IMPORTA}def local_dos_anot():\n    m: TizaVerde = TizaVerde()\n    m: TizaRoja = TizaRoja()\n    return m.accion_tiza()\n"
    );
    let dir = proyecto("local-dos-anot", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "local_dos_anot", &verde());
    no_fuerte_a(&dir, "local_dos_anot", &roja());
}

#[test]
fn local_isinstance_manda_en_su_rama_y_no_se_fuga() {
    let caso = format!(
        "{IMPORTA}def local_estrecha_roja():\n    m: TizaVerde | None = None\n    m = fabrica_sin_retorno()\n    if isinstance(m, TizaRoja):\n        return m.accion_tiza()\n    return 0\n\ndef local_estrecha_fuera():\n    m: TizaVerde | None = None\n    m = fabrica_sin_retorno()\n    if isinstance(m, TizaRoja):\n        pass\n    return m.accion_tiza()\n"
    );
    let dir = proyecto("local-estrecha", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "local_estrecha_roja", &roja());
    fuerte_a(&dir, "local_estrecha_fuera", &verde());
}

#[test]
fn local_union_y_any_no_afirman_mas_que_hoy() {
    let caso = format!(
        "from typing import Any\n\n{IMPORTA}def local_union():\n    m: TizaVerde | TizaRoja = TizaVerde()\n    m = fabrica_sin_retorno()\n    return m.accion_tiza()\n\ndef local_any():\n    m: Any = None\n    m = fabrica_sin_retorno()\n    return m.accion_tiza()\n\ndef local_objeto():\n    m: object = None\n    m = fabrica_sin_retorno()\n    return m.accion_tiza()\n"
    );
    let dir = proyecto("local-no-afirma", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "local_union", &verde());
    no_fuerte_a(&dir, "local_union", &roja());
    no_fuerte_a(&dir, "local_any", &verde());
    no_fuerte_a(&dir, "local_objeto", &verde());
}

#[test]
fn parametro_declarado_reasignado() {
    let caso = format!(
        "{IMPORTA}def param_sin_tipo(x: TizaVerde, v):\n    x = v\n    return x.accion_tiza()\n\ndef param_none(x: TizaVerde):\n    x = None\n    return x.accion_tiza()\n\ndef param_distinto(x: TizaVerde):\n    x = TizaRoja()\n    return x.accion_tiza()\n"
    );
    let dir = proyecto("param-reasigna", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "param_sin_tipo", &verde());
    fuerte_a(&dir, "param_none", &verde());
    // Tipo conocido y distinto tras declarar: manda el valor, como hoy.
    fuerte_a(&dir, "param_distinto", &roja());
}

#[test]
fn local_conocido_distinto_en_el_mismo_archivo_manda_el_valor() {
    // El campo de una clase de este archivo y el retorno anotado de
    // una función de este archivo sí se conocen sin salir del archivo.
    let caso = format!(
        "{IMPORTA}class CajaVarias:\n    def __init__(self):\n        self.otra = TizaRoja()\n\ndef fabrica_roja() -> TizaRoja:\n    return TizaRoja()\n\ndef local_campo_roja(c: CajaVarias):\n    m: TizaVerde | None = None\n    m = c.otra\n    return m.accion_tiza()\n\ndef local_funcion_roja():\n    m: TizaVerde | None = None\n    m = fabrica_roja()\n    return m.accion_tiza()\n"
    );
    let dir = proyecto("local-conocido", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "local_campo_roja", &roja());
    fuerte_a(&dir, "local_funcion_roja", &roja());
}

// ── A: variables de módulo ─────────────────────────────────────────────

#[test]
fn modulo_declarado_reasignado_sin_tipo_conocido() {
    let caso = format!(
        "{IMPORTA}mod_p: TizaVerde | None = None\nmod_p = fabrica_sin_retorno()\n\ndef usa_mod():\n    return mod_p.accion_tiza()\n"
    );
    let dir = proyecto("mod-declarado", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "usa_mod", &verde());
}

#[test]
fn modulo_declarado_despues_de_la_asignacion() {
    let caso = format!(
        "{IMPORTA}mod_tarde = fabrica_sin_retorno()\nmod_tarde: TizaVerde | None = None\n\ndef usa_mod_tarde():\n    return mod_tarde.accion_tiza()\n"
    );
    let dir = proyecto("mod-tarde", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "usa_mod_tarde", &verde());
}

#[test]
fn modulo_sin_anotacion_con_dos_tipos_no_afirma() {
    let caso = format!(
        "{IMPORTA}mod_q = TizaVerde()\nmod_q = TizaRoja()\n\ndef usa_mod_sin():\n    return mod_q.accion_tiza()\n"
    );
    let dir = proyecto("mod-sin-anot", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "usa_mod_sin", &verde());
    no_fuerte_a(&dir, "usa_mod_sin", &roja());
}

// ── B: contenedores anidados ───────────────────────────────────────────

#[test]
fn dict_de_dict_por_subscript() {
    let caso = format!(
        "{IMPORTA}def dd_sub(g: dict[str, dict[str, TizaVerde]]):\n    return g[\"a\"][\"b\"].accion_tiza()\n\ndef dd_sub_uno(g: dict[str, dict[str, TizaVerde]]):\n    return g[\"a\"].accion_tiza()\n"
    );
    let dir = proyecto("dd-sub", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "dd_sub", &verde());
    no_fuerte_a(&dir, "dd_sub_uno", &verde());
}

#[test]
fn dict_de_dict_por_get() {
    let caso = format!(
        "{IMPORTA}def dd_get(g: dict[str, dict[str, TizaVerde]]):\n    return g.get(\"a\").get(\"b\").accion_tiza()\n\ndef dd_get_uno(g: dict[str, dict[str, TizaVerde]]):\n    return g.get(\"a\").accion_tiza()\n"
    );
    let dir = proyecto("dd-get", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "dd_get", &verde());
    no_fuerte_a(&dir, "dd_get_uno", &verde());
}

#[test]
fn lista_de_dict_y_dict_de_lista_no_se_confunden() {
    let caso = format!(
        "{IMPORTA}def ld_sub(g: list[dict[str, TizaVerde]]):\n    return g[0][\"b\"].accion_tiza()\n\ndef ld_sub_uno(g: list[dict[str, TizaVerde]]):\n    return g[0].accion_tiza()\n\ndef dl_sub(g: dict[str, list[TizaVerde]]):\n    return g[\"a\"][0].accion_tiza()\n\ndef dl_sub_uno(g: dict[str, list[TizaVerde]]):\n    return g[\"a\"].accion_tiza()\n"
    );
    let dir = proyecto("ld-dl", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "ld_sub", &verde());
    no_fuerte_a(&dir, "ld_sub_uno", &verde());
    fuerte_a(&dir, "dl_sub", &verde());
    no_fuerte_a(&dir, "dl_sub_uno", &verde());
}

#[test]
fn contenedores_anidados_al_recorrerlos() {
    let caso = format!(
        "{IMPORTA}def dd_values(g: dict[str, dict[str, TizaVerde]]):\n    for vals in g.values():\n        for v in vals.values():\n            v.accion_tiza()\n    return 0\n\ndef dd_items(g: dict[str, dict[str, TizaVerde]]):\n    for k, vals in g.items():\n        for kk, v in vals.items():\n            v.accion_tiza()\n    return 0\n\ndef ld_for(g: list[dict[str, TizaVerde]]):\n    for d in g:\n        for v in d.values():\n            v.accion_tiza()\n    return 0\n\ndef dl_for(g: dict[str, list[TizaVerde]]):\n    for xs in g.values():\n        for v in xs:\n            v.accion_tiza()\n    return 0\n"
    );
    let dir = proyecto("cont-recorrer", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "dd_values", &verde());
    fuerte_a(&dir, "dd_items", &verde());
    fuerte_a(&dir, "ld_for", &verde());
    fuerte_a(&dir, "dl_for", &verde());
}

#[test]
fn campo_contenedor_anidado() {
    let caso = format!(
        "{IMPORTA}class CajaCont:\n    def __init__(self):\n        self.g: dict[str, dict[str, TizaVerde]] = {{}}\n    def usa_cont_doble(self):\n        return self.g[\"a\"][\"b\"].accion_tiza()\n    def usa_cont_uno(self):\n        return self.g[\"a\"].accion_tiza()\n    def usa_cont_get(self):\n        return self.g[\"a\"].get(\"b\").accion_tiza()\n"
    );
    let dir = proyecto("cont-campo", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "usa_cont_doble", &verde());
    no_fuerte_a(&dir, "usa_cont_uno", &verde());
    fuerte_a(&dir, "usa_cont_get", &verde());
}

#[test]
fn contenedor_simple_sigue_como_hoy_y_la_clave_no_afirma() {
    let caso = format!(
        "{IMPORTA}def d_simple(g: dict[str, TizaVerde]):\n    return g[\"k\"].accion_tiza()\n\ndef d_clave(g: dict[str, TizaVerde]):\n    for k in g:\n        k.accion_tiza()\n    return 0\n\ndef d_values_simple(g: dict[str, TizaVerde]):\n    for v in g.values():\n        v.accion_tiza()\n    return 0\n"
    );
    let dir = proyecto("cont-simple", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "d_simple", &verde());
    no_fuerte_a(&dir, "d_clave", &verde());
    fuerte_a(&dir, "d_values_simple", &verde());
}

#[test]
fn contenedor_mas_alla_del_tope_no_afirma() {
    // Cinco niveles de dict superan el tope fijo de marcas.
    let caso = format!(
        "{IMPORTA}def muy_hondo(g: dict[str, dict[str, dict[str, dict[str, dict[str, TizaVerde]]]]]):\n    return g[\"a\"][\"b\"][\"c\"][\"d\"][\"e\"].accion_tiza()\n"
    );
    let dir = proyecto("cont-tope", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "muy_hondo", &verde());
}

// ── Devolución 1: guarda `if not isinstance(x, T)` que sale ────────────

#[test]
fn guarda_con_return_estrecha_al_tipo() {
    let caso = format!(
        "{IMPORTA}def guarda_retorno(x: TizaVerde):\n    if not isinstance(x, TizaRoja):\n        return 0\n    return x.accion_tiza()\n"
    );
    let dir = proyecto("guarda-return", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "guarda_retorno", &roja());
    no_fuerte_a(&dir, "guarda_retorno", &verde());
}

#[test]
fn guarda_con_raise_estrecha_al_tipo() {
    let caso = format!(
        "{IMPORTA}def guarda_raise(x: TizaVerde):\n    if not isinstance(x, TizaRoja):\n        raise ValueError('x')\n    return x.accion_tiza()\n"
    );
    let dir = proyecto("guarda-raise", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "guarda_raise", &roja());
}

#[test]
fn guarda_con_continue_y_break_estrecha_al_tipo() {
    let caso = format!(
        "{IMPORTA}def guarda_continue(x: TizaVerde, cfg):\n    while cfg:\n        if not isinstance(x, TizaRoja):\n            continue\n        x.accion_tiza()\n    return 0\n\ndef guarda_break(x: TizaVerde, cfg):\n    while cfg:\n        if not isinstance(x, TizaRoja):\n            break\n        x.accion_tiza()\n    return 0\n"
    );
    let dir = proyecto("guarda-continue-break", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "guarda_continue", &roja());
    fuerte_a(&dir, "guarda_break", &roja());
}

#[test]
fn guarda_estrecha_termina_al_cerrar_el_bloque() {
    let caso = format!(
        "{IMPORTA}def guarda_dentro_bloque(x: TizaVerde, cfg):\n    if cfg:\n        if not isinstance(x, TizaRoja):\n            return 0\n        x.accion_tiza()\n    return 0\n\ndef guarda_fuera_bloque(x: TizaVerde, cfg):\n    if cfg:\n        if not isinstance(x, TizaRoja):\n            return 0\n    return x.accion_tiza()\n"
    );
    let dir = proyecto("guarda-bloque", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "guarda_dentro_bloque", &roja());
    fuerte_a(&dir, "guarda_fuera_bloque", &verde());
}

#[test]
fn guarda_reasignada_vuelve_a_lo_declarado() {
    let caso = format!(
        "{IMPORTA}def guarda_reasigna(x: TizaVerde):\n    if not isinstance(x, TizaRoja):\n        return 0\n    x = fabrica_sin_retorno()\n    return x.accion_tiza()\n"
    );
    let dir = proyecto("guarda-reasigna", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "guarda_reasigna", &verde());
    no_fuerte_a(&dir, "guarda_reasigna", &roja());
}

#[test]
fn rama_positiva_reasignada_suelta_el_tipo_y_la_negativa_no_cambia() {
    let caso = format!(
        "{IMPORTA}def positiva_reasigna(x: TizaVerde):\n    if isinstance(x, TizaRoja):\n        x = fabrica_sin_retorno()\n        return x.accion_tiza()\n    return 0\n\ndef negativa_else(x: TizaVerde):\n    if isinstance(x, TizaRoja):\n        return 0\n    else:\n        return x.accion_tiza()\n"
    );
    let dir = proyecto("rama-reasigna", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "positiva_reasigna", &verde());
    no_fuerte_a(&dir, "positiva_reasigna", &roja());
    fuerte_a(&dir, "negativa_else", &verde());
}

#[test]
fn guarda_tupla_deja_sin_tipo() {
    let caso = format!(
        "{IMPORTA}def guarda_tupla(x: TizaVerde):\n    if not isinstance(x, (TizaRoja, TizaHija)):\n        return 0\n    return x.accion_tiza()\n"
    );
    let dir = proyecto("guarda-tupla", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "guarda_tupla", &verde());
    no_fuerte_a(&dir, "guarda_tupla", &roja());
}

#[test]
fn guarda_tipo_no_resoluble_deja_sin_tipo() {
    let caso = format!(
        "{IMPORTA}def guarda_tipo_raro(x: TizaVerde):\n    if not isinstance(x, fantasma.TizaRoja):\n        return 0\n    return x.accion_tiza()\n"
    );
    let dir = proyecto("guarda-tipo-raro", &[("src/caso.py", &caso)]);
    no_fuerte_a(&dir, "guarda_tipo_raro", &verde());
    no_fuerte_a(&dir, "guarda_tipo_raro", &roja());
}

#[test]
fn guarda_que_no_sale_no_estrecha() {
    let caso = format!(
        "{IMPORTA}def guarda_no_sale_pasa(x: TizaVerde):\n    if not isinstance(x, TizaRoja):\n        pass\n    return x.accion_tiza()\n\ndef guarda_no_sale_llama(x: TizaVerde, cfg):\n    if not isinstance(x, TizaRoja):\n        cfg()\n    return x.accion_tiza()\n\ndef guarda_con_elif_no_estrecha(x: TizaVerde, cfg):\n    if not isinstance(x, TizaRoja):\n        return 0\n    elif cfg:\n        pass\n    return x.accion_tiza()\n"
    );
    let dir = proyecto("guarda-no-sale", &[("src/caso.py", &caso)]);
    fuerte_a(&dir, "guarda_no_sale_pasa", &verde());
    fuerte_a(&dir, "guarda_no_sale_llama", &verde());
    fuerte_a(&dir, "guarda_con_elif_no_estrecha", &verde());
}
