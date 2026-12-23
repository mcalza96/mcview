//! Text scanning of `macro_rules!` bodies (T-RUST-19EG): the single
//! reader of bare calls (`f(`) in a macro expansion text, shared by the
//! extractor (invoked macro in the same file) and the graph (macro
//! defined in another file, expanded at the invocation site). It lives
//! here, the crate both consumers already depend on, so neither keeps
//! its own copy in sync by hand.

/// Rust keywords and boolean literals: never value uses inside macro token
/// trees (T-RUST-04Q2 T1). `self`/`Self`/`super`/`crate` travel with them:
/// the receiver, not the reference.
pub fn is_macro_noise(word: &str) -> bool {
    matches!(
        word,
        "_"
            | "as" | "break"
            | "const" | "continue"
            | "crate" | "else"
            | "enum" | "extern"
            | "false" | "fn"
            | "for" | "if"
            | "impl" | "in"
            | "let" | "loop"
            | "match" | "mod"
            | "move" | "mut"
            | "pub" | "ref"
            | "return" | "self"
            | "Self" | "static"
            | "struct" | "super"
            | "trait" | "true"
            | "type" | "unsafe"
            | "use" | "where"
            | "while" | "async"
            | "await" | "dyn"
            | "abstract" | "become"
            | "box" | "do"
            | "final" | "macro"
            | "override" | "priv"
            | "typeof" | "unsized"
            | "virtual" | "yield"
            | "try" | "union"
    )
}

/// Blank strings and comments out of macro token text, length-preserving
/// (every dropped char becomes a space, newlines stay): match offsets on
/// the cleaned text are offsets in the original. Lifetimes (`'a`) have no
/// closing quote, so the char-literal rule never eats them.
pub fn blank_strings_and_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let n = bytes.len();
    let push_spaces = |out: &mut String, k: usize| {
        for _ in 0..k {
            out.push(' ');
        }
    };
    while i < n {
        let b = bytes[i];
        // Line comment.
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            let mut j = i + 2;
            while j < n && bytes[j] != b'\n' {
                j += 1;
            }
            push_spaces(&mut out, j - i);
            i = j;
            continue;
        }
        // Block comment, nestable.
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            let mut j = i + 2;
            let mut depth = 1;
            while j < n && depth > 0 {
                if bytes[j] == b'/' && j + 1 < n && bytes[j + 1] == b'*' {
                    depth += 1;
                    j += 2;
                } else if bytes[j] == b'*' && j + 1 < n && bytes[j + 1] == b'/' {
                    depth -= 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            for k in i..j.min(n) {
                out.push(if bytes[k] == b'\n' { '\n' } else { ' ' });
            }
            i = j;
            continue;
        }
        // Raw string r#"..."#, or plain/byte/char literal.
        let is_raw = b == b'r' && {
            let mut j = i + 1;
            while j < n && bytes[j] == b'#' {
                j += 1;
            }
            j < n && bytes[j] == b'"'
        };
        if is_raw {
            let mut hashes = 0;
            let mut j = i + 1;
            while j < n && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            j += 1; // the opening quote
            let closer: Vec<u8> =
                std::iter::once(b'"').chain(std::iter::repeat(b'#').take(hashes)).collect();
            let mut k = j;
            let mut end = n;
            while k + closer.len() <= n {
                if &bytes[k..k + closer.len()] == closer.as_slice() {
                    end = k + closer.len();
                    break;
                }
                k += 1;
            }
            for kk in i..end.min(n) {
                out.push(if bytes[kk] == b'\n' { '\n' } else { ' ' });
            }
            i = end;
            continue;
        }
        if b == b'"'
            || (b == b'\'' && {
                // A char literal `'x'`/`'\n'`: quote, body, quote within
                // three bytes. Anything else (a lifetime) is not a literal.
                let mut j = i + 1;
                if j < n && bytes[j] == b'\\' {
                    j += 2;
                } else {
                    j += 1;
                }
                j < n && bytes[j] == b'\''
            })
        {
            let quote = b;
            let mut j = i + 1;
            while j < n {
                if bytes[j] == b'\\' {
                    j += 2;
                    continue;
                }
                if bytes[j] == quote {
                    j += 1;
                    break;
                }
                if bytes[j] == b'\n' {
                    break;
                }
                j += 1;
            }
            for k in i..j.min(n) {
                out.push(if bytes[k] == b'\n' { '\n' } else { ' ' });
            }
            i = j;
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    out
}

/// Bare `f(` calls inside one macro_rules expansion text (T-RUST-19EG):
/// plain names, deduplicated in source order, turbofish allowed
/// (`f::<T>(`). Only call shape counts — a mention is not a call — and
/// path/method/macro shapes are left to their own scanners (prev char
/// `:`/`.`/`$`/`#`/`'` or a following `!` never emits). The caller is
/// the expansion of an invoked macro, never raw invocation text, so a
/// defined-never-invoked macro revives nothing through here either.
pub fn macro_bare_calls(token_text: &str) -> Vec<String> {
    let clean = blank_strings_and_comments(token_text);
    let bytes = clean.as_bytes();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_')
            || (i > 0
                && (bytes[i - 1].is_ascii_alphanumeric()
                    || matches!(bytes[i - 1], b':' | b'.' | b'$' | b'#' | b'\'')
                    || bytes[i - 1] == b'_'))
        {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
            j += 1;
        }
        let word = &clean[i..j];
        // Una definición `fn f(` en el cuerpo define, no llama.
        let mut p = i;
        while p > 0 && bytes[p - 1].is_ascii_whitespace() {
            p -= 1;
        }
        let mut q = p;
        while q > 0 && (bytes[q - 1].is_ascii_alphanumeric() || bytes[q - 1] == b'_') {
            q -= 1;
        }
        if is_macro_noise(word) || &clean[q..p] == "fn" {
            i = j.max(i + 1);
            continue;
        }
        let mut k = j;
        while k < bytes.len() && bytes[k].is_ascii_whitespace() {
            k += 1;
        }
        // Optional turbofish: `f::<T>(`.
        if k + 2 < bytes.len() && bytes[k] == b':' && bytes[k + 1] == b':' && bytes[k + 2] == b'<' {
            let mut depth = 0usize;
            let mut u = k + 2;
            while u < bytes.len() {
                if bytes[u] == b'<' {
                    depth += 1;
                } else if bytes[u] == b'>' {
                    depth -= 1;
                    if depth == 0 {
                        u += 1;
                        break;
                    }
                } else if bytes[u] == b'(' || bytes[u] == b';' {
                    break;
                }
                u += 1;
            }
            if depth == 0 {
                k = u;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
            }
        }
        if k < bytes.len() && bytes[k] == b'(' && !out.iter().any(|n| n == word) {
            out.push(word.to_owned());
        }
        i = j.max(i + 1);
    }
    out
}

