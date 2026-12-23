//! Métodos de los tipos builtin de Python 3.14.9: `dir` de
//! str/bytes/dict/list/set/frozenset/tuple/int/float/bool sin dunder.
//! `tests/parity.rs` compara esta lista con la congelada en
//! `crates/facts/tests/golden/ast.json`.

pub const BUILTIN_METHODS: &[&str] = &[
    "add", "append", "as_integer_ratio", "bit_count", "bit_length", "capitalize",
    "casefold", "center", "clear", "conjugate", "copy", "count", "decode",
    "denominator", "difference", "difference_update", "discard", "encode",
    "endswith", "expandtabs", "extend", "find", "format", "format_map",
    "from_bytes", "from_number", "fromhex", "fromkeys", "get", "hex", "imag",
    "index", "insert", "intersection", "intersection_update", "is_integer",
    "isalnum", "isalpha", "isascii", "isdecimal", "isdigit", "isdisjoint",
    "isidentifier", "islower", "isnumeric", "isprintable", "isspace",
    "issubset", "issuperset", "istitle", "isupper", "items", "join", "keys",
    "ljust", "lower", "lstrip", "maketrans", "numerator", "partition", "pop",
    "popitem", "real", "remove", "removeprefix", "removesuffix", "replace",
    "reverse", "rfind", "rindex", "rjust", "rpartition", "rsplit", "rstrip",
    "setdefault", "sort", "split", "splitlines", "startswith", "strip",
    "swapcase", "symmetric_difference", "symmetric_difference_update", "title",
    "to_bytes", "translate", "union", "update", "upper", "values", "zfill",
];

pub fn is_builtin_method(name: &str) -> bool {
    BUILTIN_METHODS.binary_search(&name).is_ok()
}
