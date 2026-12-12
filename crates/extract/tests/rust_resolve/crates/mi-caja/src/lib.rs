pub mod ayuda;

pub fn raiz() -> i32 {
    1
}

pub use ayuda::doblar;

pub fn usa_ayuda() -> i32 {
    ayuda::doblar(21)
}

#[test]
fn raiz_vale_uno() {
    assert_eq!(raiz(), 1);
}

#[cfg(test)]
mod pruebas {
    use super::{raiz, usa_ayuda};

    #[test]
    fn ayuda_heredada() {
        assert_eq!(raiz() + usa_ayuda(), 23);
    }

    fn auxiliar_sin_test() -> i32 {
        7
    }
}
