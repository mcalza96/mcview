pub fn gemela_uno(entrada: i32, tope: i32) -> i32 {
    let base = entrada + tope;
    let doble = base * 2;
    let suma = base + doble;
    let resto = suma - tope;
    let marca = resto * entrada;
    marca + doble
}

pub fn procesa_a(valor: i32, tope: i32) -> i32 {
    let base = valor + tope;
    let salida = if base > tope {
        let recorte = base - tope;
        let marca = recorte * 2;
        marca + base
    } else {
        base
    };
    salida * 2
}
