pub fn cercana(entrada: i32, tope: i32) -> i32 {
    let base = entrada + tope;
    let doble = base * 2;
    let suma = base + doble;
    let resto = suma - tope;
    let marca = resto * 2;
    marca + doble
}

pub trait SinCuerpo {
    fn declara(&self) -> i32;
}
