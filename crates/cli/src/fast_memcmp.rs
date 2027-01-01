//! `memcmp` for the musl binaries: musl compares one byte at a time, and the
//! graph sorts and looks up millions of paths that share a long prefix.
//! The linker takes this one instead of musl's.

use std::ffi::c_int;
#[cfg(target_env = "musl")]
use std::ffi::c_void;
use std::ptr::read_unaligned;

/// Same contract as C's `memcmp`: negative, zero or positive, by the first
/// byte that differs.
///
/// # Safety
/// `a` and `b` are readable for `n` bytes.
unsafe fn compare(a: *const u8, b: *const u8, n: usize) -> c_int {
    let order = |x: u64, y: u64| x.cmp(&y) as c_int;
    // Big-endian reads order like the bytes do. Short and last reads overlap
    // instead of looping, so nothing here turns back into a call to `memcmp`.
    let eight = |p: *const u8| u64::from_be(unsafe { read_unaligned(p.cast()) });
    let four = |p: *const u8| u64::from(u32::from_be(unsafe { read_unaligned(p.cast()) }));
    unsafe {
        if n >= 8 {
            let mut at = 0;
            while at < n - 8 {
                let (x, y) = (eight(a.add(at)), eight(b.add(at)));
                if x != y {
                    return order(x, y);
                }
                at += 8;
            }
            return order(eight(a.add(n - 8)), eight(b.add(n - 8)));
        }
        if n >= 4 {
            let word = |p: *const u8| four(p) << 32 | four(p.add(n - 4));
            return order(word(a), word(b));
        }
        if n > 0 {
            let word = |p: *const u8| u64::from(*p) << 16 | u64::from(*p.add(n / 2)) << 8 | u64::from(*p.add(n - 1));
            return order(word(a), word(b));
        }
    }
    0
}

/// # Safety
/// Same as C's `memcmp`.
#[cfg(target_env = "musl")]
#[unsafe(no_mangle)]
unsafe extern "C" fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> c_int {
    unsafe { compare(a.cast(), b.cast(), n) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slow(a: &[u8], b: &[u8]) -> c_int {
        a.iter().zip(b).find(|(x, y)| x != y).map_or(0, |(x, y)| x.cmp(y) as c_int)
    }

    /// Every length and alignment, with the difference at every position.
    #[test]
    fn orders_like_byte_by_byte() {
        let base: Vec<u8> = (0..96u32).map(|i| (i * 37 % 251) as u8).collect();
        for start in 0..9 {
            for n in 0..70 {
                let a = &base[start..start + n];
                // The other side has its own alignment, and garbage after the end.
                let mut other = vec![0x5A; 3];
                other.extend_from_slice(a);
                other.push(!base[start + n]);
                let equal = unsafe { compare(a.as_ptr(), other[3..].as_ptr(), n) };
                assert_eq!(equal, 0, "{start} {n}");
                for at in 0..n {
                    for byte in [0, 1, 0x7F, 0x80, 0xFF] {
                        let mut b = other.clone();
                        b[3 + at] = byte;
                        // A later difference must not decide.
                        if at + 1 < n {
                            b[3 + n - 1] = !b[3 + n - 1];
                        }
                        let b = &b[3..3 + n];
                        let (x, y) = unsafe { (compare(a.as_ptr(), b.as_ptr(), n), compare(b.as_ptr(), a.as_ptr(), n)) };
                        assert_eq!((x, y), (slow(a, b), slow(b, a)), "start {start} len {n} at {at} byte {byte}");
                    }
                }
            }
        }
    }
}
