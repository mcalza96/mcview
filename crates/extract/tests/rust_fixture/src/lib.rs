pub mod util;

pub fn entrada(x: i32) -> i32 {
    util::doble(x) + helper(x)
}

fn helper(x: i32) -> i32 {
    if x > 0 { x } else { -x }
}

pub struct Contador {
    pub n: i32,
}

impl Contador {
    pub fn nuevo() -> Self {
        Contador { n: 0 }
    }
    pub fn incrementar(&mut self) {
        self.n += 1;
    }
}
