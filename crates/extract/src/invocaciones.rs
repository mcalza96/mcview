//! Invocaciones de proceso (T-RUST-19CV): lo que el AST dice de una llamada
//! que lanza un binario — el binario, si es literal, y las palabras de su
//! subcomando — más los literales de cadena del archivo.
//!
//! Vive fuera de [`mcview_facts::FileFacts`] a propósito: solo `--diff` la
//! pide, y guardarla en el contrato de hechos (y en su caché) costaría bytes
//! en cada corrida por una señal que se lee de a dos lados. La lectura es del
//! AST, como el resto de la extracción: nada de regex sobre el texto.
//!
//! Lo que no se ve no tiene fila: scripts de shell, comandos armados en texto
//! y lenguajes distintos de Python y Rust (`LANGUAGES` solo declara el
//! hook en las filas que lo saben leer). El llamador lo dice en su salida.

use tree_sitter::Node;

/// Una llamada del AST que lanza un proceso.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Lanzamiento {
    /// Línea (1-based) donde parte la llamada.
    pub line: u32,
    /// El binario cuando el primer elemento es un literal (`"relay"`);
    /// `None` cuando es una variable o expresión (`relay`, `sys.executable`).
    pub binario: Option<String>,
    /// Palabras del subcomando: los literales que siguen al binario hasta el
    /// primero que no es literal o empieza con `-`. Nunca vacía: sin
    /// palabras no hay invocación que comparar.
    pub palabras: Vec<String>,
    /// La llamada cae en un test por su función contenedora (`#[test]`,
    /// `#[cfg(test)]`, `@test`, `test_*` o un `mod` de test). El área del
    /// archivo la decide el llamador, que sí conoce la configuración.
    pub test: bool,
}

/// Un literal de cadena del archivo, fuera de toda invocación.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Literal {
    pub line: u32,
    pub value: String,
    pub test: bool,
}

/// Lo que un archivo aporta a la comparación de `--diff`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lanzamientos {
    pub invocaciones: Vec<Lanzamiento>,
    /// Palabras de un arreglo literal que sigue vivo como argumento de una
    /// llamada (un lanzamiento movido a un auxiliar). Solo da holgura: el
    /// llamador las usa para descartar avisos, nunca para crearlos.
    pub indirectas: Vec<Lanzamiento>,
    pub literales: Vec<Literal>,
}

impl Lanzamientos {
    pub fn extend(&mut self, other: Lanzamientos) {
        self.invocaciones.extend(other.invocaciones);
        self.indirectas.extend(other.indirectas);
        self.literales.extend(other.literales);
    }
}

/// Hijos con nombre, en orden.
pub(crate) fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// Invocaciones y literales de `src`, según la fila de `LANGUAGES` que
/// reclama `path`. `None` cuando ninguna fila sabe leer invocaciones ahí
/// (extensión desconocida, o lenguaje que no es Python ni Rust).
pub fn lanzamientos_for_path(path: &str, src: &str) -> Option<Lanzamientos> {
    let scan = crate::entry_for_path(path)?.invocations?;
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scan(src))) {
        Ok(l) => Some(l),
        Err(_) => {
            // La misma barrera que `isolated`: un archivo raro se omite con
            // aviso, nunca tumba la comparación entera.
            eprintln!(
                "mcview-extract: aviso: no se pudieron leer las invocaciones de {}, se omite",
                mcview_facts::display(&path)
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_por_extension() {
        assert!(lanzamientos_for_path("a.py", "subprocess.run(['x', 'y'])").is_some());
        assert!(lanzamientos_for_path("a.rs", "fn f() {}").is_some());
        // Lenguaje sin hook o extensión desconocida: nadie lo sabe leer.
        assert!(lanzamientos_for_path("a.ts", "const x = 1;").is_none());
        assert!(lanzamientos_for_path("a.txt", "x").is_none());
    }
}
