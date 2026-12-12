pub mod red;

use red::ayuda as auxilio;

pub trait Dibujable {
    fn dibujar(&self) -> String;
}

pub struct Contador {
    pub n: i32,
}

impl Dibujable for Contador {
    fn dibujar(&self) -> String {
        auxilio(self.n).to_string()
    }
}

impl Contador {
    pub fn nuevo() -> Contador {
        Contador { n: 0 }
    }

    pub fn incrementar(&mut self) {
        self.n += 1;
    }
}

pub fn entrada(x: i32) -> i32 {
    auxilio(x) + 1
}

fn solo_interna() -> i32 {
    41 + 1
}
