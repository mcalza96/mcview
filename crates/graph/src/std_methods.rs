//! Métodos nativos de Rust (T-RUST-19AV): métodos inherentes y de trait de
//! tipos de `std`/`core`/`alloc` que un programa Rust llama sobre un valor
//! sin importar nada. Complementa a `BUILTIN_METHODS`
//! ([`crate::builtin_methods`], los métodos de los tipos builtin de Python):
//! `is_builtin_method` sola no reconoce `push`, `path` ni `is_dir`, que son
//! justamente los que una llamada por receptor a un `Vec`/`PathBuf`/`Path`
//! escribe.
//!
//! Criterio de la lista: solo nombres de métodos de la biblioteca estándar
//! (inherentes de contenedores, textos, rutas, E/S y punteros, y los de los
//! traits estándar `Iterator`, `Option`/`Result`, `Read`/`Write`, `Clone`,
//! `Into`, `Borrow`, `FromIterator`), sin firmas ni tipos: el nombre es toda
//! la evidencia que el grafo necesita para no repartir una llamada por
//! receptor sin tipo entre los homónimos del repo. No hay nombres de
//! proyectos ni listas atadas a un repositorio; si un método falta, se
//! agrega aquí solo si es de `std`/`core`/`alloc`.
//!
//! Ordenada: `es_metodo_std_rust` la busca con `binary_search`.

/// Métodos de `std`/`core`/`alloc` (orden lexicográfico).
pub const METODOS_STD_RUST: &[&str] = &[
    "abs", "all", "ancestors", "and", "and_then", "any", "append", "arg",
    "args", "as_bytes", "as_deref", "as_deref_mut", "as_millis", "as_mut", "as_mut_ptr", "as_mut_slice",
    "as_nanos", "as_os_str", "as_path", "as_ptr", "as_ref", "as_secs", "as_secs_f64", "as_slice",
    "as_str", "back", "back_mut", "binary_search", "borrow", "borrow_mut", "by_ref", "bytes",
    "canonicalize", "capacity", "ceil", "chain", "char_indices", "chars", "checked_add", "checked_div",
    "checked_sub", "chunks", "chunks_exact", "clamp", "clear", "clone", "clone_from", "cloned",
    "collect", "components", "concat", "contains", "contains_key", "copied", "copy_from_slice", "copy_within",
    "count", "create", "create_dir", "create_dir_all", "current_dir", "cycle", "dedup", "dedup_by",
    "difference", "display", "downgrade", "drain", "duration_since", "elapsed", "ends_with", "entry",
    "enumerate", "env", "err", "escape_default", "exists", "expect", "extend", "extend_from_slice",
    "extension", "file_name", "file_stem", "fill", "filter", "filter_map", "find", "find_map",
    "first", "first_mut", "flat_map", "flatten", "floor", "flush", "fold", "for_each",
    "from_iter", "from_utf8", "from_utf8_lossy", "front", "front_mut", "fuse", "get", "get_key_value",
    "get_mut", "insert", "insert_str", "inspect", "intersection", "into", "into_bytes", "into_inner",
    "into_iter", "into_os_string", "is_absolute", "is_dir", "is_disjoint", "is_empty", "is_err", "is_file",
    "is_none", "is_ok", "is_relative", "is_some", "is_subset", "is_superset", "iter", "iter_mut",
    "join", "keys", "last", "last_mut", "len", "lines", "lock", "make_contiguous",
    "map", "map_err", "map_or", "map_or_else", "map_while", "matches", "max", "max_by",
    "max_by_key", "metadata", "min", "min_by", "min_by_key", "next", "next_back", "now",
    "nth", "ok", "ok_or", "ok_or_else", "open", "or", "or_default", "or_else",
    "or_insert", "or_insert_with", "output", "parent", "parse", "partition", "path", "peekable",
    "pop", "pop_back", "pop_front", "position", "pow", "product", "ptr_eq", "push",
    "push_back", "push_front", "push_str", "read", "read_dir", "read_exact", "read_line", "read_link",
    "read_to_end", "read_to_string", "remove", "remove_dir", "remove_dir_all", "remove_entry", "remove_file", "repeat",
    "replace", "replacen", "reserve", "retain", "rev", "reverse", "rotate_left", "rotate_right",
    "round", "rposition", "rsplit", "rsplit_once", "rsplitn", "saturating_add", "saturating_mul", "saturating_sub",
    "scan", "set_extension", "signum", "size_hint", "skip", "skip_while", "sort", "sort_by",
    "sort_by_key", "sort_unstable", "spawn", "split", "split_at", "split_off", "split_once", "split_whitespace",
    "splitn", "sqrt", "starts_with", "status", "stderr", "stdin", "stdout", "step_by",
    "strip_prefix", "strip_suffix", "strong_count", "sum", "swap", "swap_remove", "symlink_metadata", "symmetric_difference",
    "take", "take_while", "to_lowercase", "to_owned", "to_str", "to_string", "to_string_lossy", "to_uppercase",
    "to_vec", "transpose", "trim", "trim_end", "trim_end_matches", "trim_matches", "trim_start", "trim_start_matches",
    "truncate", "try_exists", "try_fold", "try_lock", "try_unwrap", "union", "unwrap", "unwrap_or",
    "unwrap_or_default", "unwrap_or_else", "unzip", "upgrade", "values", "values_mut", "weak_count", "windows",
    "with_extension", "wrapping_add", "write", "write_all", "zip",
];

/// ¿`name` es un método de `std`/`core`/`alloc`? Misma forma que
/// [`crate::is_builtin_method`]: nombre pelado, búsqueda binaria, sin firmas.
pub fn es_metodo_std_rust(name: &str) -> bool {
    METODOS_STD_RUST.binary_search(&name).is_ok()
}

#[cfg(test)]
mod tests {
    use super::METODOS_STD_RUST;

    /// `binary_search` exige el orden byte a byte de Rust: la lista se
    /// escribe a mano, así que un método nuevo fuera de lugar se detecta acá.
    #[test]
    fn la_lista_esta_ordenada_y_sin_repetidos() {
        assert!(
            METODOS_STD_RUST.windows(2).all(|w| w[0] < w[1]),
            "METODOS_STD_RUST debe estar ordenada (orden de bytes) y sin repetidos"
        );
    }
}
