pub fn gemela_dos(origen: i32, limite: i32) -> i32 {
    let inicio = origen + limite;
    let duplicado = inicio * 2;
    let total = inicio + duplicado;
    let resto = total - limite;
    let sello = resto * origen;
    sello + duplicado
}

pub fn procesa_b(otro: i32, corte: i32) -> i32 {
    let inicio = otro * corte;
    let resto = inicio - otro;
    let final_ = if inicio > corte {
        let recorte = inicio - corte;
        let marca = recorte * 2;
        marca + inicio
    } else {
        inicio
    };
    resto + final_
}
