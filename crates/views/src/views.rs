//! Numeric similarity views — mirror of `views/views.py` (T1 of T-RUST-05G).
//!
//! Matrices are the crate's own minimal CSR (`CsrMatrix`, below). Python
//! builds the adjacency / lexical / evolutionary matrices with
//! `dtype=np.float32` and `combine` then upcasts through scipy scalar ops;
//! here entries are stored as `f64`, the construction points that Python
//! casts to `float32` round through `f32` (`from_triplets_f32`, the lexical
//! TF-IDF entries, the evolution Jaccard), and the arithmetic afterwards is
//! `f64`. Measured on the versioned fixture that keeps the lexical support
//! exact with max relative deviation < 4e-7 (see the parity test).
//!
//! Parallelism (M-8, rayon): sparse multiplication is parallel over rows,
//! row pruning over rows, column pruning / column sums over columns and
//! inflation / column scaling over entries. Every unit is independent and
//! computed in a fixed order (per row: ascending k; per column: ascending
//! row), so a 1-thread pool and a multi-thread pool produce bit-identical
//! results — parallelism changes only the schedule, never a sum's order
//! within a unit.

use crate::graph::Symbol;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Python's `round(x, ndigits)`: round-half-even on the EXACT binary
/// value, decimal-correct (CPython rounds via dtoa, not via a scaled
/// multiply). The scaled-multiply approximation flips exact-half
/// cases whose binary value sits just off the tie (`0.325` is stored
/// above the tie: Python rounds to `0.33`, `(x*100).round_ties_even()`
/// lands on `32.5` and rounds to `0.32` — measured on `--modules`
/// contrast, T-RUST-07C). Decompose `x = m·2^e` exactly and do the
/// scaling in `u128` integer arithmetic, so the tie comparison is
/// exact. Callers pass `digits` in `0..=4` and magnitudes far below
/// the overflow guards; anything outside falls back to the scaled
/// approximation.
pub(crate) fn round_ndigits(x: f64, digits: i32) -> f64 {
    if !x.is_finite() || x == 0.0 || !(0..=6).contains(&digits) {
        let scale = 10f64.powi(digits);
        return (x * scale).round_ties_even() / scale;
    }
    let bits = x.to_bits();
    let sign = if bits >> 63 == 1 { -1.0 } else { 1.0 };
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let (m, e): (u128, i32) = if exp == 0 {
        (frac as u128, -1074)
    } else {
        ((frac | (1u64 << 52)) as u128, exp - 1023 - 52)
    };
    let scale10 = 10u128.pow(digits as u32);
    let num = m * scale10;
    // scaled = num * 2^e, rounded half-even to an integer.
    let q: u128 = if e >= 0 {
        if e > 60 || num > (u128::MAX >> (e as u32)) {
            let scale = 10f64.powi(digits);
            return (x * scale).round_ties_even() / scale;
        }
        num << (e as u32)
    } else {
        let shift = (-e) as u32;
        if shift >= 128 {
            0
        } else {
            let mut q = num >> shift;
            let rem = num & ((1u128 << shift) - 1);
            let half = 1u128 << (shift - 1);
            if rem > half || (rem == half && q % 2 == 1) {
                q += 1;
            }
            q
        }
    };
    sign * (q as f64) / (scale10 as f64)
}

/// CPython >= 3.12 `sum()` for floats: Neumaier compensated summation
/// (mirrors the helper in `heatmap.rs`).
pub(crate) fn py_sum(items: impl Iterator<Item = f64>) -> f64 {
    let mut sum = 0.0f64;
    let mut compensated = 0.0f64;
    for x in items {
        let t = sum + x;
        if sum.abs() >= x.abs() {
            compensated += (sum - t) + x;
        } else {
            compensated += (x - t) + sum;
        }
        sum = t;
    }
    sum + compensated
}

// --------------------------------------------------------------------- CSR

/// One column of a matrix in CSC form: `(row, value)`, rows ascending.
pub(crate) type Column = Vec<(u32, f64)>;

/// Minimal CSR matrix with sorted, duplicate-free column indices per row
/// and no explicit zeros. Values are `f64` (see module note on the
/// `float32` construction points); column indices are `u32` (T-OPT-06:
/// 4 bytes per entry instead of 8, and the dimensions are asserted to fit).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CsrMatrix {
    pub nrows: usize,
    pub ncols: usize,
    pub indptr: Vec<usize>,
    pub indices: Vec<u32>,
    pub data: Vec<f64>,
}

/// Turns a worker's dense accumulator into a sorted, zero-free column in
/// `out` and clears the touched slots. A dense touched set is scanned
/// (O(n)) instead of sorted (O(t log t)); both give the same ascending
/// order. `out` is the worker's scratch buffer, cleared and reused: its
/// capacity is the worker's high-water mark, not one column's.
fn take_touched(acc: &mut [f64], seen: &mut [bool], touched: &mut Vec<u32>, out: &mut Column) {
    out.clear();
    if touched.len() * 4 >= acc.len() {
        for i in 0..acc.len() {
            if seen[i] {
                if acc[i] != 0.0 {
                    out.push((i as u32, acc[i]));
                }
                acc[i] = 0.0;
                seen[i] = false;
            }
        }
    } else {
        touched.sort_unstable();
        for &i in touched.iter() {
            let iu = i as usize;
            if acc[iu] != 0.0 {
                out.push((i, acc[iu]));
            }
            acc[iu] = 0.0;
            seen[iu] = false;
        }
    }
    touched.clear();
}

/// `csc @ csc` where `csc` is the transpose of the MCL matrix (`csc.row(j)`
/// is column `j` of the matrix, rows ascending), parallel over columns.
/// Bit-identical to `matmat`: element `(i, j)` accumulates
/// `self[i, k] * self[k, j]` with `k` ascending, into a dense accumulator.
/// `post` sees each finished column and may only drop or rewrite values,
/// never reorder them.
pub(crate) fn matmat_post_csc(
    csc: &CsrMatrix,
    post: impl Fn(&mut Column) + Sync,
) -> Vec<Column> {
    assert_eq!(csc.nrows, csc.ncols, "matmat_post needs a square matrix");
    let n = csc.nrows;
    (0..n)
        .into_par_iter()
        .map_init(
            || (vec![0.0f64; n], vec![false; n], Vec::<u32>::new(), Column::new()),
            |(acc, seen, touched, scratch), j| {
                let (ks, kvals) = csc.row(j);
                for (&k, &b) in ks.iter().zip(kvals) {
                    // Column k, not row k: the term is self[i, k] * self[k, j].
                    let (is, ivals) = csc.row(k as usize);
                    for (&i, &v) in is.iter().zip(ivals) {
                        let iu = i as usize;
                        if !seen[iu] {
                            seen[iu] = true;
                            touched.push(i);
                        }
                        acc[iu] += b * v;
                    }
                }
                take_touched(acc, seen, touched, scratch);
                post(scratch);
                // The worker's scratch keeps the high-water capacity for
                // the next column; the finished column is copied exact so
                // it does not retain memory of entries `post` dropped.
                scratch.as_slice().to_vec()
            },
        )
        .collect()
}

/// Normalise the rows of `csc` as if they were columns of the matrix it
/// transposes: each row sums in ascending column order and is scaled by
/// `1/sum` (zero rows keep scale 1). Same arithmetic, in the same order,
/// as `normalize_columns` over the transpose.
pub(crate) fn normalize_csc(csc: &mut CsrMatrix) {
    let sums: Vec<f64> = (0..csc.nrows)
        .into_par_iter()
        .map(|r| csc.data[csc.indptr[r]..csc.indptr[r + 1]].iter().sum())
        .collect();
    let mut offset = 0usize;
    for r in 0..csc.nrows {
        let len = csc.indptr[r + 1] - csc.indptr[r];
        let inv = if sums[r] == 0.0 { 1.0 } else { 1.0 / sums[r] };
        for v in &mut csc.data[offset..offset + len] {
            *v *= inv;
        }
        offset += len;
    }
}

/// Bit-for-bit equality: shape, structure and value bits.
pub(crate) fn matrix_bit_eq(a: &CsrMatrix, b: &CsrMatrix) -> bool {
    a.nrows == b.nrows
        && a.ncols == b.ncols
        && a.indptr == b.indptr
        && a.indices == b.indices
        && a.data.len() == b.data.len()
        && a.data
            .iter()
            .zip(&b.data)
            .all(|(x, y)| x.to_bits() == y.to_bits())
}

impl CsrMatrix {
    pub fn new(nrows: usize, ncols: usize) -> Self {
        CsrMatrix {
            nrows,
            ncols,
            indptr: vec![0; nrows + 1],
            indices: Vec::new(),
            data: Vec::new(),
        }
    }

    pub fn nnz(&self) -> usize {
        self.data.len()
    }

    /// Row segment `(column indices, values)`, columns ascending.
    pub fn row(&self, r: usize) -> (&[u32], &[f64]) {
        (
            &self.indices[self.indptr[r]..self.indptr[r + 1]],
            &self.data[self.indptr[r]..self.indptr[r + 1]],
        )
    }

    pub fn get(&self, r: usize, c: usize) -> f64 {
        let Ok(c) = u32::try_from(c) else {
            return 0.0;
        };
        let (cols, vals) = self.row(r);
        match cols.binary_search(&c) {
            Ok(pos) => vals[pos],
            Err(_) => 0.0,
        }
    }

    /// Largest stored value, or 0.0 when nothing is stored.
    pub fn max(&self) -> f64 {
        self.data.iter().copied().reduce(f64::max).unwrap_or(0.0)
    }

    /// Builds from triplets, summing duplicates in input order (`f64`).
    pub fn from_triplets(nrows: usize, ncols: usize, triplets: &[(usize, usize, f64)]) -> Self {
        let mut acc: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        for &(r, c, v) in triplets {
            *acc.entry((r, c)).or_insert(0.0) += v;
        }
        Self::from_sorted(
            acc.into_iter()
                .filter(|(_, v)| *v != 0.0)
                .map(|((r, c), v)| (r, c, v)),
            nrows,
            ncols,
        )
    }

    /// Builds like `from_triplets` but each value and each duplicate sum is
    /// rounded through `f32` first — Python's `csr_matrix(..., dtype=
    /// np.float32)` construction points. Stored widened to `f64`.
    pub fn from_triplets_f32(nrows: usize, ncols: usize, triplets: &[(usize, usize, f64)]) -> Self {
        let mut acc: BTreeMap<(usize, usize), f32> = BTreeMap::new();
        for &(r, c, v) in triplets {
            *acc.entry((r, c)).or_insert(0.0f32) += v as f32;
        }
        Self::from_sorted(
            acc.into_iter()
                .filter(|(_, v)| *v != 0.0)
                .map(|((r, c), v)| (r, c, v as f64)),
            nrows,
            ncols,
        )
    }

    fn from_sorted(
        entries: impl Iterator<Item = (usize, usize, f64)>,
        nrows: usize,
        ncols: usize,
    ) -> Self {
        assert!(
            nrows <= u32::MAX as usize && ncols <= u32::MAX as usize,
            "CsrMatrix dimensions must fit u32"
        );
        // Callers pass entries sorted by (row, col) — BTreeMap iteration.
        let entries: Vec<(usize, usize, f64)> = entries.collect();
        let mut indptr = vec![0usize; nrows + 1];
        for &(r, _, _) in &entries {
            debug_assert!(r < nrows);
            indptr[r + 1] += 1;
        }
        for i in 1..indptr.len() {
            indptr[i] += indptr[i - 1];
        }
        let mut indices = Vec::with_capacity(entries.len());
        let mut data = Vec::with_capacity(entries.len());
        for &(_, c, v) in &entries {
            indices.push(c as u32);
            data.push(v);
        }
        CsrMatrix {
            nrows,
            ncols,
            indptr,
            indices,
            data,
        }
    }

    /// Rows of `(column, value)` pairs, columns ascending and unique per
    /// row; explicit zeros are dropped.
    pub(crate) fn from_rows(rows: Vec<Vec<(u32, f64)>>, ncols: usize) -> Self {
        assert!(ncols <= u32::MAX as usize, "CsrMatrix dimensions must fit u32");
        let nrows = rows.len();
        // Reserve the exact size up front: growing `indices`/`data` by
        // doubling would hold up to twice the final matrix at the peak,
        // next to the columns it is built from (T-OPT-13). Row lengths are
        // an upper bound (only explicit zeros are dropped), so the vectors
        // are trimmed at the end if any zero was filtered.
        let cap: usize = rows.iter().map(Vec::len).sum();
        let mut indptr = Vec::with_capacity(nrows + 1);
        indptr.push(0);
        let mut indices = Vec::with_capacity(cap);
        let mut data = Vec::with_capacity(cap);
        // Rows are consumed, not borrowed: each column's buffer is freed
        // as soon as its entries are copied, so they are not all alive at
        // the peak.
        for row in rows {
            for (c, v) in row {
                if v != 0.0 {
                    indices.push(c);
                    data.push(v);
                }
            }
            indptr.push(indices.len());
        }
        indices.shrink_to_fit();
        data.shrink_to_fit();
        CsrMatrix {
            nrows,
            ncols,
            indptr,
            indices,
            data,
        }
    }

    /// Columns as `(row, value)` pairs, rows ascending per column.
    #[cfg(test)]
    pub(crate) fn to_columns(&self) -> Vec<Column> {
        let mut counts = vec![0usize; self.ncols];
        for &c in &self.indices {
            counts[c as usize] += 1;
        }
        let mut cols: Vec<Column> = counts.iter().map(|&n| Vec::with_capacity(n)).collect();
        for r in 0..self.nrows {
            let (cs, vs) = self.row(r);
            for (&c, &v) in cs.iter().zip(vs) {
                cols[c as usize].push((r as u32, v));
            }
        }
        cols
    }

    /// CSR from columns, in one pass: exactly `from_rows(cols, ncols)
    /// .transpose()`, without materialising the intermediate transpose.
    #[cfg(test)]
    pub(crate) fn from_columns(cols: Vec<Column>, nrows: usize, ncols: usize) -> Self {
        assert_eq!(cols.len(), ncols, "from_columns needs one vec per column");
        assert!(
            nrows <= u32::MAX as usize && ncols <= u32::MAX as usize,
            "CsrMatrix dimensions must fit u32"
        );
        let mut indptr = vec![0usize; nrows + 1];
        for col in &cols {
            for &(r, v) in col {
                if v != 0.0 {
                    indptr[r as usize + 1] += 1;
                }
            }
        }
        for i in 1..indptr.len() {
            indptr[i] += indptr[i - 1];
        }
        let mut indices = vec![0u32; indptr[nrows]];
        let mut data = vec![0.0f64; indptr[nrows]];
        let mut cursor = indptr.clone();
        for (j, col) in cols.iter().enumerate() {
            for &(r, v) in col {
                if v == 0.0 {
                    continue;
                }
                let at = cursor[r as usize];
                indices[at] = j as u32;
                data[at] = v;
                cursor[r as usize] += 1;
            }
        }
        CsrMatrix {
            nrows,
            ncols,
            indptr,
            indices,
            data,
        }
    }

    /// Transpose (also the CSC storage of the same matrix).
    pub fn transpose(&self) -> CsrMatrix {
        let mut indptr = vec![0usize; self.ncols + 1];
        for &c in &self.indices {
            indptr[c as usize + 1] += 1;
        }
        for i in 1..indptr.len() {
            indptr[i] += indptr[i - 1];
        }
        let mut indices = vec![0u32; self.nnz()];
        let mut data = vec![0.0f64; self.nnz()];
        let mut cursor = indptr.clone();
        for r in 0..self.nrows {
            let (cols, vals) = self.row(r);
            for (&c, &v) in cols.iter().zip(vals) {
                let at = cursor[c as usize];
                indices[at] = r as u32;
                data[at] = v;
                cursor[c as usize] += 1;
            }
        }
        CsrMatrix {
            nrows: self.ncols,
            ncols: self.nrows,
            indptr,
            indices,
            data,
        }
    }

    /// `self @ other`, parallel over rows. Each output row accumulates in
    /// ascending `k` order into a dense accumulator, so the result is
    /// bit-identical for any pool size.
    pub fn matmat(&self, other: &CsrMatrix) -> CsrMatrix {
        self.matmat_post_rows(other, |_, _| {})
    }

    /// `matmat` with `post(row_index, row)` applied to each finished row
    /// before it is kept: the full product never exists at once, so a
    /// caller that prunes can skip its allocation (T-OPT-06).
    pub(crate) fn matmat_post_rows(
        &self,
        other: &CsrMatrix,
        post: impl Fn(usize, &mut Column) + Sync,
    ) -> CsrMatrix {
        assert_eq!(self.ncols, other.nrows, "matmat shape mismatch");
        // One dense accumulator per worker, reused across its rows and
        // reset only where touched (allocating two `ncols`-wide vectors per
        // row was ~21% of `--k`, most of it returning pages to the OS). A
        // reset slot holds `0.0` exactly as a fresh one did, so every sum
        // still starts from the same value: results are unchanged.
        let rows: Vec<Column> = (0..self.nrows)
            .into_par_iter()
            .map_init(
                || {
                    (
                        vec![0.0f64; other.ncols],
                        vec![false; other.ncols],
                        Vec::<u32>::new(),
                        Column::new(),
                    )
                },
                |(acc, seen, touched, scratch), i| {
                    let (ks, kvals) = self.row(i);
                    for (&k, &a) in ks.iter().zip(kvals) {
                        let (js, jvals) = other.row(k as usize);
                        for (&j, &v) in js.iter().zip(jvals) {
                            let ju = j as usize;
                            if !seen[ju] {
                                seen[ju] = true;
                                touched.push(j);
                            }
                            acc[ju] += a * v;
                        }
                    }
                    take_touched(acc, seen, touched, scratch);
                    post(i, scratch);
                    scratch.as_slice().to_vec()
                },
            )
            .collect();
        CsrMatrix::from_rows(rows, other.ncols)
    }

    /// `self @ self`, one column at a time: column `j` of the product is
    /// assembled, handed to `post`, and kept before column `j + 1`
    /// starts, so the complete product never exists at once (MCL's peak
    /// memory). `post` sees the column as `(row, value)` pairs in
    /// ascending row order and may only drop or rewrite values, never
    /// reorder them.
    ///
    /// Bit-identical to `self.matmat(self)`: element `(i, j)` is
    /// `sum_k self[i, k] * self[k, j]`, and here `k` runs over column `j`
    /// in ascending order, so each element accumulates its terms in the
    /// same ascending-`k` order `matmat` uses row-wise; the two factors
    /// are the same values and IEEE multiplication is commutative, so
    /// every rounding is the same.
    #[cfg(test)]
    pub(crate) fn matmat_post(
        &self,
        post: impl Fn(&mut Column) + Sync,
    ) -> CsrMatrix {
        assert_eq!(
            self.nrows, self.ncols,
            "matmat_post is self @ self, which needs a square matrix"
        );
        let cols = matmat_post_csc(&self.transpose(), post);
        CsrMatrix::from_columns(cols, self.nrows, self.ncols)
    }

    /// Elementwise `value **=r` over stored entries, parallel per entry.
    /// MCL streams this per column (`matmat_post`); it stays as the
    /// whole-matrix half of the T-RUST-19AX lock test.
    #[cfg(test)]
    pub(crate) fn inflate(&mut self, r: f64) {
        self.data.par_iter_mut().for_each(|v| *v = v.powf(r));
    }

    /// Column sums, parallel over columns. Each column sums its entries in
    /// ascending row order via the CSC (transpose) storage.
    pub(crate) fn column_sums(&self) -> Vec<f64> {
        let csc = self.transpose();
        (0..csc.nrows)
            .into_par_iter()
            .map(|c| csc.data[csc.indptr[c]..csc.indptr[c + 1]].iter().sum())
            .collect()
    }

    /// Scales each column `j` by `inv[j]`, parallel per entry.
    pub(crate) fn scale_columns(&mut self, inv: &[f64]) {
        self.data
            .par_iter_mut()
            .zip(self.indices.par_iter())
            .for_each(|(v, &c)| *v *= inv[c as usize]);
    }

    /// Column-normalise (`X @ diags(1/s)`, zero columns keep scale 1).
    pub(crate) fn normalize_columns(&mut self) {
        let inv: Vec<f64> = self
            .column_sums()
            .into_iter()
            .map(|s| if s == 0.0 { 1.0 } else { 1.0 / s })
            .collect();
        self.scale_columns(&inv);
    }

    /// Submatrix over `rows` (in the given order), columns remapped by
    /// `col_index` (original column -> new column) and sorted ascending.
    pub(crate) fn submatrix(
        &self,
        rows: &[usize],
        col_index: &BTreeMap<usize, usize>,
    ) -> CsrMatrix {
        let out_rows: Vec<Column> = rows
            .iter()
            .map(|&r| {
                let (cols, vals) = self.row(r);
                let mut mapped: Column = cols
                    .iter()
                    .zip(vals)
                    .filter_map(|(&c, &v)| {
                        col_index.get(&(c as usize)).map(|&nc| (nc as u32, v))
                    })
                    .collect();
                mapped.sort_by_key(|&(c, _)| c);
                mapped
            })
            .collect();
        CsrMatrix::from_rows(out_rows, col_index.len())
    }

    /// Sets each diagonal to its row maximum (sparse `setdiag(row max)`):
    /// replaces an existing diagonal entry, inserts one when the row is
    /// non-empty and the maximum is non-zero.
    pub(crate) fn setdiag_row_max(&self) -> CsrMatrix {
        let rows: Vec<Column> = (0..self.nrows)
            .map(|r| {
                let (cols, vals) = self.row(r);
                let row_max = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let mut out: Column = Vec::with_capacity(cols.len() + 1);
                let mut has_diag = false;
                for (&c, &v) in cols.iter().zip(vals) {
                    if c as usize == r {
                        has_diag = true;
                        if row_max != 0.0 {
                            out.push((c, row_max));
                        }
                    } else {
                        out.push((c, v));
                    }
                }
                if !has_diag && !vals.is_empty() && row_max != 0.0 {
                    let at = out.partition_point(|&(c, _)| (c as usize) < r);
                    out.insert(at, (r as u32, row_max));
                }
                out
            })
            .collect();
        CsrMatrix::from_rows(rows, self.ncols)
    }

    /// Every entry through `f32` (Python `csr_matrix(A, dtype=np.float32)`).
    pub(crate) fn as_f32(&self) -> CsrMatrix {
        let rows: Vec<Column> = (0..self.nrows)
            .map(|r| {
                let (cols, vals) = self.row(r);
                cols.iter()
                    .zip(vals)
                    .map(|(&c, &v)| (c, v as f32 as f64))
                    .filter(|&(_, v)| v != 0.0)
                    .collect()
            })
            .collect();
        CsrMatrix::from_rows(rows, self.ncols)
    }
}

// ------------------------------------------------------------- subtokens

/// `views/views.py:_subtokens`: `get_tenant_id` / `getTenantId` ->
/// `[get, tenant]` (`id` is dropped: only subtokens longer than 2 survive).
/// Scanner matching the regex
/// `[A-Z]+(?![a-z])|[A-Z][a-z]*|[a-z]+|\d+` applied per `_`-separated part,
/// left to right, non-overlapping.
pub fn subtokens(name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in name.split('_') {
        let chars: Vec<char> = part.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            let c = chars[i];
            let (start, end) = if c.is_ascii_uppercase() {
                // Alternative 1: [A-Z]+ not followed by [a-z] (backtracks).
                let mut run_end = i;
                while run_end < chars.len() && chars[run_end].is_ascii_uppercase() {
                    run_end += 1;
                }
                let mut found = None;
                let mut end = run_end;
                while end > i {
                    if end == chars.len() || !chars[end].is_ascii_lowercase() {
                        found = Some(end);
                        break;
                    }
                    end -= 1;
                }
                match found {
                    Some(end) => (i, end),
                    None => {
                        // Alternative 2: [A-Z][a-z]*
                        let mut end = i + 1;
                        while end < chars.len() && chars[end].is_ascii_lowercase() {
                            end += 1;
                        }
                        (i, end)
                    }
                }
            } else if c.is_ascii_lowercase() {
                let mut end = i;
                while end < chars.len() && chars[end].is_ascii_lowercase() {
                    end += 1;
                }
                (i, end)
            } else if c.is_ascii_digit() {
                let mut end = i;
                while end < chars.len() && chars[end].is_ascii_digit() {
                    end += 1;
                }
                (i, end)
            } else {
                i += 1;
                continue;
            };
            if end - start > 2 {
                out.push(
                    chars[start..end]
                        .iter()
                        .collect::<String>()
                        .to_ascii_lowercase(),
                );
            }
            i = end;
        }
    }
    out
}

/// `views/views.py:_PALABRA.findall`: `[A-Za-z_][A-Za-z0-9_]*` in order.
pub fn source_words(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else {
            i += 1;
        }
    }
    out
}

/// The per-symbol token lists `lexical_view` builds from sources: name
/// subtokens + file-name subtokens (file basename minus its last 3 chars,
/// Python `[:-3]`) + subtokens of the first 200 `_PALABRA` words in the
/// window `lines[line-1 .. min(end, line+60)]`. Missing symbols or sources
/// yield the name/file tokens (or an empty list), preserving row alignment
/// with `nodes`.
pub fn docs_tokens(
    symbols: &[Symbol],
    nodes: &[String],
    sources: &BTreeMap<String, String>,
) -> Vec<Vec<String>> {
    let by_id: BTreeMap<&str, &Symbol> = symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut docs = Vec::with_capacity(nodes.len());
    for sid in nodes {
        let Some(sym) = by_id.get(sid.as_str()) else {
            docs.push(Vec::new());
            continue;
        };
        let mut toks = subtokens(&sym.name);
        let base = sym.file.rsplit('/').next().unwrap_or("");
        let stem: String = {
            let chars: Vec<char> = base.chars().collect();
            if chars.len() > 3 {
                chars[..chars.len() - 3].iter().collect()
            } else {
                String::new()
            }
        };
        toks.extend(subtokens(&stem));
        if let Some(src) = sources.get(&sym.file) {
            if !src.is_empty() {
                let lines: Vec<&str> = src.split('\n').collect();
                let start = (sym.line as usize).saturating_sub(1);
                let end = (sym.end as usize).min(sym.line as usize + 60);
                if start < lines.len() && start < end {
                    let window = lines[start..end.min(lines.len())].join("\n");
                    for w in source_words(&window).into_iter().take(200) {
                        toks.extend(subtokens(&w));
                    }
                }
            }
        }
        docs.push(toks);
    }
    docs
}

// ---------------------------------------------------------- lexical view

/// TF-IDF cosine over final per-symbol subtoken lists (the core of
/// `views.lexical_view` once its docs are built; see `docs_tokens`).
/// Vocabulary: tokens present in more than 1 doc and fewer than 40% of
/// docs, in first-seen order. Row-pruned to `top_k`.
pub fn lexical_view_docs(docs: &[Vec<String>], top_k: usize) -> CsrMatrix {
    let n = docs.len();
    // Per-doc counter in first-seen token order + document frequency.
    let mut doc_counts: Vec<Vec<(String, usize)>> = Vec::with_capacity(n);
    let mut df_seen: Vec<String> = Vec::new();
    let mut df: BTreeMap<String, usize> = BTreeMap::new();
    for doc in docs {
        let mut seen: Vec<String> = Vec::new();
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for t in doc {
            let e = counts.entry(t.clone()).or_insert_with(|| {
                seen.push(t.clone());
                0
            });
            *e += 1;
        }
        for t in &seen {
            if !df.contains_key(t) {
                df_seen.push(t.clone());
            }
            *df.entry(t.clone()).or_insert(0) += 1;
        }
        doc_counts.push(
            seen.into_iter()
                .map(|t| {
                    let c = counts[&t];
                    (t, c)
                })
                .collect(),
        );
    }
    let limit = n as f64 * 0.4;
    let mut vocab: BTreeMap<String, usize> = BTreeMap::new();
    for t in &df_seen {
        let c = df[t];
        if c > 1 && (c as f64) < limit {
            let idx = vocab.len();
            vocab.insert(t.clone(), idx);
        }
    }
    if vocab.is_empty() {
        return CsrMatrix::new(n, n);
    }
    let mut triplets: Vec<(usize, usize, f64)> = Vec::new();
    for (i, doc) in doc_counts.iter().enumerate() {
        for (t, c) in doc {
            if let Some(&j) = vocab.get(t) {
                let v = (1.0 + (*c as f64).ln()) * (n as f64 / df[t] as f64).ln();
                triplets.push((i, j, v));
            }
        }
    }
    let x = CsrMatrix::from_triplets_f32(n, vocab.len(), &triplets);
    // Row-normalise X (norm 0 -> 1).
    let x_scaled = {
        let rows: Vec<Column> = (0..x.nrows)
            .map(|r| {
                let (cols, vals) = x.row(r);
                let norma = vals.iter().map(|v| v * v).sum::<f64>().sqrt();
                let norma = if norma == 0.0 { 1.0 } else { norma };
                cols.iter()
                    .zip(vals)
                    .map(|(&c, &v)| (c, v / norma))
                    .collect()
            })
            .collect();
        CsrMatrix::from_rows(rows, x.ncols)
    };
    // setdiag(0) and row prune fused into the product's rows: the full
    // n x n similarity is never materialised (T-OPT-06).
    x_scaled.matmat_post_rows(&x_scaled.transpose(), |r, row| {
        row.retain(|&(c, _)| c as usize != r);
        prune_row(row, top_k);
    })
}

/// `views/views.py:lexical_view` over `nodes`, reading the source window
/// from `sources` (file -> text). See `docs_tokens` for the window rule.
pub fn lexical_view(
    symbols: &[Symbol],
    nodes: &[String],
    sources: &BTreeMap<String, String>,
    top_k: usize,
) -> CsrMatrix {
    lexical_view_docs(&docs_tokens(symbols, nodes, sources), top_k)
}

// -------------------------------------------------------- evolution view

/// `views/views.py:evolution_view` over an already-recorded `git log`
/// text (this crate never invokes git). `root_rel` is what Python computes
/// as `cfg.root.replace(repo + "/", "")`; each log line has that prefix
/// pattern (`root_rel + "/"`, first occurrence) removed, exactly as
/// Python's `line.replace(root_rel + "/", "", 1)`.
pub fn evolution_view(
    symbols: &[Symbol],
    nodes: &[String],
    log_text: &str,
    root_rel: &str,
    top_k: usize,
) -> CsrMatrix {
    let by_id: BTreeMap<&str, &Symbol> = symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut files_of: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, sid) in nodes.iter().enumerate() {
        if let Some(sym) = by_id.get(sid.as_str()) {
            files_of.entry(sym.file.clone()).or_default().push(i);
        }
    }
    let strip_prefix = format!("{root_rel}/");
    let mut pairs: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut veces: BTreeMap<String, usize> = BTreeMap::new();
    let mut current: Vec<String> = Vec::new();
    let flush = |current: &Vec<String>,
                 pairs: &mut BTreeMap<(String, String), usize>,
                 veces: &mut BTreeMap<String, usize>| {
        let touched: Vec<&String> = current
            .iter()
            .filter(|f| files_of.contains_key(f.as_str()))
            .collect();
        if touched.len() > 1 && touched.len() <= 25 {
            for a in &touched {
                *veces.entry((*a).clone()).or_insert(0) += 1;
            }
            for x in 0..touched.len() {
                for y in (x + 1)..touched.len() {
                    let (a, b) = (touched[x].clone(), touched[y].clone());
                    let key = if a <= b { (a, b) } else { (b, a) };
                    *pairs.entry(key).or_insert(0) += 1;
                }
            }
        }
    };
    // Python iterates output.split("\n") + [""]: the sentinel flushes last.
    let mut lines: Vec<&str> = log_text.split('\n').collect();
    lines.push("");
    for raw in lines {
        let line = raw.trim();
        if line.is_empty() || (line.chars().count() == 40 && !line.contains(' ')) {
            flush(&current, &mut pairs, &mut veces);
            current.clear();
            continue;
        }
        let rel = line.replacen(&strip_prefix, "", 1);
        if rel.ends_with(".py") {
            current.push(rel);
        }
    }
    let mut triplets: Vec<(usize, usize, f64)> = Vec::new();
    for ((a, b), &cnt) in &pairs {
        let denom = veces[a] + veces[b] - cnt;
        if denom == 0 {
            continue;
        }
        let j = cnt as f64 / denom as f64;
        if j < 0.15 {
            continue;
        }
        for &i in &files_of[a] {
            for &k in &files_of[b] {
                triplets.push((i, k, j));
                triplets.push((k, i, j));
            }
        }
    }
    let s = CsrMatrix::from_triplets_f32(nodes.len(), nodes.len(), &triplets);
    prune_rows(&s, top_k)
}

// ---------------------------------------------------------------- pruning

/// `views/views.py:_prune_rows`: per row, drop the values below the
/// `top_k`-th largest (ties at the cut survive, so a row may keep more
/// than `top_k`). Parallel over rows.
pub fn prune_rows(mat: &CsrMatrix, top_k: usize) -> CsrMatrix {
    let rows: Vec<Column> = (0..mat.nrows)
        .into_par_iter()
        .map(|r| {
            let (cols, vals) = mat.row(r);
            let mut row: Column = cols.iter().zip(vals).map(|(&c, &v)| (c, v)).collect();
            prune_row(&mut row, top_k);
            row
        })
        .collect();
    CsrMatrix::from_rows(rows, mat.ncols)
}

/// Per row/column prune: keep the values at or above the `top_k`-th
/// largest (ties at the cut survive). `select_nth_unstable_by` finds the
/// same cut value a full sort would, in O(n) instead of O(n log n); the
/// order and the values of the kept entries are untouched.
pub(crate) fn prune_row(kept: &mut Column, top_k: usize) {
    if top_k == 0 || kept.len() <= top_k {
        return;
    }
    // Selection on a copy of the values: `select_nth_unstable_by` reorders
    // in place, and the row's column order must survive.
    let mut vals: Vec<f64> = kept.iter().map(|&(_, v)| v).collect();
    let corte = *vals
        .select_nth_unstable_by(top_k - 1, |a, b| {
            b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal)
        })
        .1;
    kept.retain(|&(_, v)| v >= corte);
}

/// Column-wise prune used by MCL (`communities.py: prune`): drop values
/// `< poda`, then per column the values below the `top_k`-th largest.
/// Parallel over columns (CSC rows), each column in ascending row order.
/// Whole-matrix half of the T-RUST-19AX lock test: MCL streams the same
/// prune per column (`prune_column`), so this reference stays test-only.
#[cfg(test)]
pub(crate) fn prune_columns(mat: &CsrMatrix, poda: f64, top_k: usize) -> CsrMatrix {
    let csc = mat.transpose();
    let cols: Vec<Column> = (0..csc.nrows)
        .into_par_iter()
        .map(|c| {
            let (rows_idx, vals) = csc.row(c);
            let mut kept: Column = rows_idx.iter().zip(vals).map(|(&r, &v)| (r, v)).collect();
            prune_column(&mut kept, poda, top_k);
            kept
        })
        .collect();
    let pruned_csc = CsrMatrix::from_rows(cols, csc.ncols);
    pruned_csc.transpose()
}

/// The per-column half of `prune_columns`, shared with the streaming MCL
/// step (`matmat_post`): drop values `< poda` (and exact zeros), then keep
/// the values at or above the `top_k`-th largest (ties at the cut
/// survive). Input is in ascending row order and stays that way.
pub(crate) fn prune_column(kept: &mut Column, poda: f64, top_k: usize) {
    kept.retain(|&(_, v)| v >= poda && v != 0.0);
    prune_row(kept, top_k);
}

// ----------------------------------------------------------------- combine

/// `views/views.py:_normalize`: scale by the reciprocal of the max. The
/// inputs are Python's float32 views: scipy computes the reciprocal in
/// float32 (`np.float32(1) / max`) and then multiplies in float64, which
/// is the arithmetic reproduced here value for value.
pub fn normalize_max(mat: &CsrMatrix) -> CsrMatrix {
    let m = mat.max();
    if m == 0.0 {
        return mat.clone();
    }
    let inv = (1.0f32 / m as f32) as f64;
    let rows: Vec<Column> = (0..mat.nrows)
        .map(|r| {
            let (cols, vals) = mat.row(r);
            cols.iter()
                .zip(vals)
                .map(|(&c, &v)| (c, v * inv))
                .collect()
        })
        .collect();
    CsrMatrix::from_rows(rows, mat.ncols)
}

/// `views/views.py:combine`: weighted sum of the views, each normalised
/// to [0, 1] by its max. A view contributes only when its weight is
/// non-zero and it stores entries. Per entry the sum runs structural,
/// then lexical, then evolutionary (Python's sparse addition order).
/// Parallel over rows.
pub fn combine(
    estructural: &CsrMatrix,
    lexica: &CsrMatrix,
    evolutiva: &CsrMatrix,
    weights: (f64, f64, f64),
) -> CsrMatrix {
    let (we, wl, wv) = weights;
    fn scaled(mat: &CsrMatrix, w: f64) -> Option<CsrMatrix> {
        let norm = normalize_max(mat);
        let rows: Vec<Column> = (0..norm.nrows)
            .map(|r| {
                let (cols, vals) = norm.row(r);
                cols.iter()
                    .zip(vals)
                    .map(|(&c, &v)| (c, w * v))
                    .collect()
            })
            .collect();
        Some(CsrMatrix::from_rows(rows, norm.ncols))
    }
    let term_e = scaled(estructural, we);
    let term_l = if wl != 0.0 && lexica.nnz() > 0 {
        scaled(lexica, wl)
    } else {
        None
    };
    let term_v = if wv != 0.0 && evolutiva.nnz() > 0 {
        scaled(evolutiva, wv)
    } else {
        None
    };
    let terms = [&term_e, &term_l, &term_v];
    let nrows = estructural.nrows;
    let rows: Vec<Column> = (0..nrows)
        .into_par_iter()
        .map(|r| {
            let mut pos = [0usize; 3];
            let mut lens = [0usize; 3];
            let mut slices: [(&[u32], &[f64]); 3] = [(&[], &[]), (&[], &[]), (&[], &[])];
            for (t, term) in terms.iter().enumerate() {
                if let Some(m) = term {
                    if r < m.nrows {
                        slices[t] = m.row(r);
                        lens[t] = slices[t].0.len();
                    }
                }
            }
            let mut out: Column = Vec::new();
            loop {
                let mut next: Option<u32> = None;
                for t in 0..3 {
                    if pos[t] < lens[t] {
                        let c = slices[t].0[pos[t]];
                        next = Some(match next {
                            None => c,
                            Some(cur) => cur.min(c),
                        });
                    }
                }
                let Some(col) = next else { break };
                let mut sum = 0.0f64;
                for t in 0..3 {
                    if pos[t] < lens[t] && slices[t].0[pos[t]] == col {
                        sum += slices[t].1[pos[t]];
                        pos[t] += 1;
                    }
                }
                if sum != 0.0 {
                    out.push((col, sum));
                }
            }
            out
        })
        .collect();
    CsrMatrix::from_rows(rows, estructural.ncols)
}

// ------------------------------------------------------- purity and NMI

/// `views/views.py:purity`: size-weighted fraction of each group that
/// falls into its dominant declared module (groups below `min_grupo`
/// ignored). `symbols` only has to resolve ids to files.
pub fn purity(
    grupos: &[Vec<String>],
    symbols: &[Symbol],
    cfg: &crate::config::ProjectConfig,
    min_grupo: usize,
) -> f64 {
    let by_id: BTreeMap<&str, &Symbol> = symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let (mut total, mut acum) = (0usize, 0usize);
    for g in grupos {
        if g.len() < min_grupo {
            continue;
        }
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for sid in g {
            if let Some(sym) = by_id.get(sid.as_str()) {
                *counts.entry(cfg.module_of(&sym.file)).or_insert(0) += 1;
            }
        }
        acum += counts.values().copied().max().unwrap_or(0);
        total += g.len();
    }
    if total == 0 {
        0.0
    } else {
        acum as f64 / total as f64
    }
}

/// `views/views.py:nmi`: normalised mutual information against the
/// declared partition (groups below `min_grupo` ignored).
pub fn nmi(
    grupos: &[Vec<String>],
    symbols: &[Symbol],
    cfg: &crate::config::ProjectConfig,
    min_grupo: usize,
) -> f64 {
    let by_id: BTreeMap<&str, &Symbol> = symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    // Counters in first-seen order (Python Counter insertion order).
    let mut cx_order: Vec<usize> = Vec::new();
    let mut cx: BTreeMap<usize, usize> = BTreeMap::new();
    let mut cy_order: Vec<String> = Vec::new();
    let mut cy: BTreeMap<String, usize> = BTreeMap::new();
    let mut cxy_order: Vec<(usize, String)> = Vec::new();
    let mut cxy: BTreeMap<(usize, String), usize> = BTreeMap::new();
    let mut n = 0usize;
    for (gi, g) in grupos.iter().enumerate() {
        if g.len() < min_grupo {
            continue;
        }
        for sid in g {
            let Some(sym) = by_id.get(sid.as_str()) else {
                continue;
            };
            let module = cfg.module_of(&sym.file);
            if !cx.contains_key(&gi) {
                cx_order.push(gi);
            }
            *cx.entry(gi).or_insert(0) += 1;
            if !cy.contains_key(&module) {
                cy_order.push(module.clone());
            }
            *cy.entry(module.clone()).or_insert(0) += 1;
            let key = (gi, module);
            if !cxy.contains_key(&key) {
                cxy_order.push(key.clone());
            }
            *cxy.entry(key).or_insert(0) += 1;
            n += 1;
        }
    }
    if n == 0 {
        return 0.0;
    }
    let nf = n as f64;
    let entropy = |order_counts: Vec<usize>| -> f64 {
        -py_sum(order_counts.into_iter().map(|c| {
            let p = c as f64 / nf;
            p * p.ln()
        }))
    };
    let hx = entropy(cx_order.iter().map(|g| cx[g]).collect());
    let hy = entropy(cy_order.iter().map(|m| cy[m]).collect());
    let i = py_sum(cxy_order.iter().map(|key| {
        let c = cxy[key] as f64 / nf;
        let px = cx[&key.0] as f64 / nf;
        let py = cy[&key.1] as f64 / nf;
        c * (c / (px * py)).ln()
    }));
    if hx + hy == 0.0 {
        0.0
    } else {
        2.0 * i / (hx + hy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-RUST-19AX (candado c): sobre una matriz chica con columnas de
    /// más de 40 valores, el producto por columnas con inflado y poda
    /// inmediatos da exactamente lo mismo que `matmat` + `inflate` +
    /// `prune_columns` (comparación por bits, no por tolerancia).
    #[test]
    fn matmat_post_es_identico_a_matmat_inflate_prune() {
        // 48x48 casi densa: cada columna tiene más de 40 valores y las
        // magnitudes varían lo suficiente para que el top-40 corte.
        let n = 48usize;
        let triplets: Vec<(usize, usize, f64)> = (0..n)
            .flat_map(|i| {
                (0..n).map(move |j| {
                    let v = if (i * 7 + j * 13) % 11 == 0 {
                        0.0
                    } else {
                        ((i * 31 + j * 17) % 97) as f64 * 0.01 + 0.001
                    };
                    (i, j, v)
                })
            })
            .collect();
        let a = CsrMatrix::from_triplets(n, n, &triplets);
        let (r, poda, top_k) = (1.8, 1e-5, 40);

        let mut referencia = a.matmat(&a);
        referencia.inflate(r);
        let referencia = prune_columns(&referencia, poda, top_k);

        let por_tramos = a.matmat_post(|col| {
            for (_, v) in col.iter_mut() {
                *v = v.powf(r);
            }
            prune_column(col, poda, top_k);
        });

        assert_eq!(por_tramos.nrows, referencia.nrows);
        assert_eq!(por_tramos.ncols, referencia.ncols);
        assert_eq!(por_tramos.indptr, referencia.indptr);
        assert_eq!(por_tramos.indices, referencia.indices);
        assert_eq!(
            por_tramos
                .data
                .iter()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>(),
            referencia.data.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "valores distintos a nivel de bits"
        );
        // La poda realmente corta: sin ella cada columna tendría ~44 valores.
        assert!(referencia.data.len() < n * n);
    }

    /// T-OPT-13: tras el producto con una poda fuerte, la capacidad que
    /// retiene cada columna terminada es proporcional a lo que quedó, no a
    /// lo que se tocó al acumular.
    #[test]
    fn columnas_terminadas_no_retienen_lo_podado() {
        let n = 64usize;
        // Densa y positiva: cada columna del producto toca las n filas.
        let triplets: Vec<(usize, usize, f64)> = (0..n)
            .flat_map(|i| (0..n).map(move |j| (i, j, ((i * 7 + j * 3) % 13) as f64 + 1.0)))
            .collect();
        let a = CsrMatrix::from_triplets(n, n, &triplets);
        let cols = matmat_post_csc(&a.transpose(), |col| {
            col.truncate(2);
        });
        let capacidad: usize = cols.iter().map(|c| c.capacity()).sum();
        let quedado: usize = cols.iter().map(|c| c.len()).sum();
        assert_eq!(quedado, 2 * n, "la poda deja exactamente 2 por columna");
        assert!(
            capacidad <= 2 * quedado,
            "capacidad retenida {capacidad} para {quedado} entradas: retiene lo tocado"
        );
    }

    /// T-OPT-13: `from_rows` reserva el tamaño exacto de la matriz.
    #[test]
    fn from_rows_reserva_el_tamano_exacto() {
        let rows: Vec<Column> = (0..32).map(|r| vec![(r as u32, 1.0); 8]).collect();
        let m = CsrMatrix::from_rows(rows, 32);
        assert_eq!(m.nnz(), 32 * 8);
        assert_eq!(m.indices.capacity(), m.nnz());
        assert_eq!(m.data.capacity(), m.nnz());
    }

    /// T-OPT-06: `from_columns` es exactamente `from_rows(...).transpose()`
    /// y `to_columns` es su inversa, índices y bits incluidos.
    #[test]
    fn columnas_ida_y_vuelta() {
        let cols: Vec<Column> = vec![
            vec![(0, 1.5), (2, -0.25)],
            vec![],
            vec![(1, 2.0), (3, 0.0), (3, 4.5)],
            vec![(0, 0.5)],
        ];
        let directo = CsrMatrix::from_columns(cols.clone(), 4, 4);
        let via = CsrMatrix::from_rows(cols, 4).transpose();
        assert_eq!(directo.indptr, via.indptr);
        assert_eq!(directo.indices, via.indices);
        assert_eq!(
            directo.data.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            via.data.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        );
        let vuelta = CsrMatrix::from_columns(directo.to_columns(), directo.nrows, directo.ncols);
        assert_eq!(vuelta, directo, "to_columns y from_columns son inversas");
    }
}
