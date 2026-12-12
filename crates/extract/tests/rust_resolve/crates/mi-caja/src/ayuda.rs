pub fn doblar(x: i32) -> i32 {
    self::duplicar(x) + super::raiz()
}

fn duplicar(x: i32) -> i32 {
    x * 2
}

pub fn via_crate() -> i32 {
    crate::raiz()
}

pub fn cita_formateada() -> String {
    format!("{}:{}", super::raiz(), crate::raiz())
}
