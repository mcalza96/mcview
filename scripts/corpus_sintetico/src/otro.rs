pub fn viva() -> i32 {
    1
}

pub fn muerta() -> i32 {
    2
}

pub fn api_publica() -> i32 {
    3
}

pub fn gemela_a(x: i32) -> i32 {
    let y = x + 1;
    let z = y * 2;
    let w = z - 3;
    let v = w + 4;
    v * 2
}

pub fn gemela_b(x: i32) -> i32 {
    let y = x + 1;
    let z = y * 2;
    let w = z - 3;
    let v = w + 4;
    v * 2
}
