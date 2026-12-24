//! Limpieza JSONC compartida (T-RUST-19FE): un solo criterio para quitar
//! comentarios (`//` y `/* */`), comas finales y BOM antes de parsear con
//! `serde_json`. Lo usan la lectura de `tsconfig.json`/`jsconfig.json` del
//! grafo y la config JSONC de opencode del CLI: nadie guarda su copia.
//!
//! El criterio es el de TypeScript: un `//` o un `/*` dentro de un string
//! no es comentario (las rutas `"@/*"` o `"https://…"` quedan intactas) y
//! una coma dentro de un string nunca es coma final. Un comentario sin
//! cerrar se come el resto del archivo y el parseo posterior falla: quien
//! llama decide qué hacer con eso, acá no hay panic.

/// Quita el BOM inicial, los comentarios fuera de strings y las comas
/// finales de un texto JSONC, listo para `serde_json::from_str`.
pub fn sin_comentarios_jsonc(texto: &str) -> String {
    let chars: Vec<char> = texto.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(chars.len());
    let mut i = 0;
    // BOM inicial: `serde_json` no lo acepta y TypeScript sí.
    if chars.first() == Some(&'\u{FEFF}') {
        i = 1;
    }
    let mut en_str = false;
    while i < chars.len() {
        let c = chars[i];
        if en_str {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                en_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            en_str = true;
            out.push(c);
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            // Un espacio alcanza: el comentario hacía de separador.
            out.push(' ');
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
        } else {
            out.push(c);
            i += 1;
        }
    }
    // Comas finales: una coma fuera de un string cuyo siguiente carácter
    // que no es blanco (los comentarios ya salieron) es `}` o `]`.
    let mut limpia: Vec<char> = Vec::with_capacity(out.len());
    let mut en_str = false;
    let mut i = 0;
    while i < out.len() {
        let c = out[i];
        if en_str {
            limpia.push(c);
            if c == '\\' && i + 1 < out.len() {
                limpia.push(out[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                en_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            en_str = true;
            limpia.push(c);
            i += 1;
        } else if c == ',' {
            let mut j = i + 1;
            while j < out.len() && out[j].is_whitespace() {
                j += 1;
            }
            if !(j < out.len() && (out[j] == '}' || out[j] == ']')) {
                limpia.push(c);
            }
            i += 1;
        } else {
            limpia.push(c);
            i += 1;
        }
    }
    limpia.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jsonc_valor(texto: &str) -> serde_json::Value {
        serde_json::from_str(&sin_comentarios_jsonc(texto)).expect("JSONC válido tras limpiar")
    }

    #[test]
    fn slashes_dentro_de_un_string_no_son_comentario() {
        let v = jsonc_valor("{\"url\": \"https://ejemplo.test/ruta//doble\"}");
        assert_eq!(v["url"], "https://ejemplo.test/ruta//doble");
    }

    #[test]
    fn patrones_con_asterisco_no_son_comentario() {
        let v = jsonc_valor("{\"paths\": {\"@/*\": [\"src/**/*\"]}}");
        assert_eq!(v["paths"]["@/*"][0], "src/**/*");
    }

    #[test]
    fn quita_comentarios_de_linea_y_de_bloque() {
        let v = jsonc_valor("{\n// de línea\n\"a\": /* de bloque */ 1, /* otro */ \"b\": 2\n}");
        assert_eq!(v["a"], 1);
        assert_eq!(v["b"], 2);
    }

    #[test]
    fn coma_final_tras_comentario() {
        let v = jsonc_valor("{\"a\": [1, 2, // el último\n], \"b\": {\"c\": 3, /* cierre */}}");
        assert_eq!(v["a"][1], 2);
        assert_eq!(v["b"]["c"], 3);
    }

    #[test]
    fn coma_dentro_de_un_string_no_es_final() {
        let v = jsonc_valor("{\"a\": \",}\", \"b\": \", ]\"}");
        assert_eq!(v["a"], ",}");
        assert_eq!(v["b"], ", ]");
    }

    #[test]
    fn bom_inicial_se_acepta() {
        let v = jsonc_valor("\u{FEFF}{\"a\": 1}");
        assert_eq!(v["a"], 1);
    }

    #[test]
    fn comilla_escapada_no_cierra_el_string() {
        let v = jsonc_valor("{\"a\": \"x\\\" // no es comentario\", \"b\": 2}");
        assert_eq!(v["a"], "x\" // no es comentario");
        assert_eq!(v["b"], 2);
    }

    #[test]
    fn comentario_sin_cerrar_no_entra_en_panico() {
        let limpia = sin_comentarios_jsonc("{\"a\": 1 /* abierto");
        assert!(!limpia.contains("abierto"), "el resto es comentario: {limpia}");
        // Y el parseo falla: ese es el caso que el lector avisa una vez.
        assert!(serde_json::from_str::<serde_json::Value>(&limpia).is_err());
    }
}
