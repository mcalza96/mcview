use mi_caja::ayuda::doblar;

pub use mi_caja::ayuda::doblar as doblar_reexportado;

pub fn llama() -> i32 {
    doblar(20)
}

pub fn via_alias() -> i32 {
    doblar_reexportado(1)
}
