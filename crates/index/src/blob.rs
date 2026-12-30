//! Binary on-disk form of the derived blob (`index-v3`, T-RUST-19BA).
//!
//! The derived state is a [`ViewsGraph`] (every node an id string), the
//! PageRank map and the optional duplicates report. The 19AU form was JSON
//! over interned indices; on rscode that was still 156 MB, most of it text
//! digits: one `u32` costs ~6 bytes as JSON and 1-3 as a varint, and the
//! weight vector repeated the origin/target of every weight that the edge
//! map already carries.
//!
//! This format is a flat binary stream: magic + version, then one section
//! per field in a fixed order, all integers as LEB128 varints (zigzag for
//! signed deltas), `f64` as its exact bit pattern. Sorted sequences
//! (strings, map keys, destination lists, symbol indices) are stored as
//! deltas. The string table is front-coded (sorted, so neighbours share
//! long prefixes). Weights are stored as one table index per weight and
//! the origin/target pairs are rebuilt from the edge map (plus module
//! refs) when a sorted merge reproduces them exactly; otherwise the pairs
//! are stored explicitly. Nothing is guessed: the merge mode is verified
//! at encode and re-derived at decode, and a mismatch is a plain miss.
//!
//! Decode is strict: any truncation, bad index, unknown version or
//! trailing byte yields `None` (the caller rebuilds and overwrites).

use mcview_views::duplicates::DuplicatesReport;
use mcview_views::graph::{CallSite, Graph as ViewsGraph, PageRankEntry, Symbol, Weight};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Version of the blob's meaning. A different one is a miss (the key
/// carries the index version too, so old blobs are never even looked up).
/// v6 (T-RUST-19BE rework): `call_sites` left this blob — it is stored in
/// its own entry (`encode_call_sites`) so a normal command never reads
/// or materializes it; only `--calls`/`mcview_calls` load it, on demand.
/// v7 (T-RUST-19EY): the brief's indirect constant uses (`via_uses`) and
/// the real member lines (`const_member_lines`) ride at the end of the
/// main blob, before the duplicates section.
/// v8 (T-RUST-19GO rework): after `const_member_lines`, the real method
/// owners (`dueno`), the traits of each impl method (`impl_traits`),
/// each symbol's defining module (`symmod`) and the workspace crate
/// names (`crate_names`) — `--orient` reads them for qualified queries,
/// cold and warm alike. A v7 blob decodes as a miss here.
/// v9: analyzed files and file refs for briefs without definitions.
/// v10: file re-exports for the users note of those briefs.
/// v11 (T-RUST-19GT): after `file_reexports`, the local import sites
/// (`import_sites`: owner → `(target, line)`), so `--impact` separates
/// import-only functions cold and warm without loading `call_sites`.
/// v12 (T-RUST-19GT devolución): each import-site row also carries the
/// extractor's own-body and nested reading lines.
/// v13 (T-RUST-19GY devolución 1): after `import_sites`, each type id
/// with the ids of its direct bases (`bases_directas`), the real
/// inheritance `--orient` walks for `reached_via`, cold and warm alike.
pub(crate) const VERSION: u32 = 13;

/// Version of the separate `call_sites` entry alone (T-RUST-19GB
/// enmienda 1): v8 adds each row's `proof`. The main blob keeps
/// version 7 above; an entry written at v7 decodes as a miss here
/// and `Index::call_sites` rebuilds and overwrites it, never an error.
/// v9 (enmienda 2) adds each row's `not_call` mark.
/// v10 (T-RUST-19GY devolución 2) adds each row's `exact_construction`
/// mark, so a warm `--orient` excludes exact constructions from
/// `reached_via` exactly as a cold one does.
/// v11 (T-RUST-19GY devolución 3): the `proof` strings may carry the
/// extra `propio` segment for calls on the own object; bumping the
/// version keeps a warm `--orient` from reading rows written before
/// that mark existed.
pub(crate) const CALL_SITES_VERSION: u32 = 11;

const MAGIC: &[u8; 4] = b"MCIX";

/// Interned strings: sorted and unique, so the table is deterministic.
struct Strings {
    list: Vec<String>,
    pos: HashMap<String, u32>,
}

impl Strings {
    /// The table from the set of every string the graph references.
    fn from_set(seen: HashSet<&str>) -> Self {
        let mut list: Vec<String> = seen.into_iter().map(str::to_owned).collect();
        list.sort_unstable();
        let pos = list
            .iter()
            .enumerate()
            .map(|(i, s)| (s.clone(), i as u32))
            .collect();
        Strings { list, pos }
    }

    /// Index of a string the encoder put in the table: a miss is an
    /// encoder bug, never user input.
    fn ix(&self, s: &str) -> u32 {
        self.pos[s]
    }
}

// ---------------------------------------------------------------- writer

/// Growable byte sink with the primitives of the format.
#[derive(Default)]
struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    /// LEB128: 7 bits per byte, low bits first.
    fn uvar(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.buf.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.buf.push(v as u8);
    }

    /// Zigzag: signed deltas as small unsigned numbers.
    fn svar(&mut self, v: i64) {
        self.uvar(((v << 1) ^ (v >> 63)) as u64);
    }

    fn u64le(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    fn f64(&mut self, v: f64) {
        self.u64le(v.to_bits());
    }

    fn bytes(&mut self, b: &[u8]) {
        self.uvar(b.len() as u64);
        self.buf.extend_from_slice(b);
    }

    fn list(&mut self, v: &[u32]) {
        self.uvar(v.len() as u64);
        let mut prev = 0i64;
        for &x in v {
            self.svar(x as i64 - prev);
            prev = x as i64;
        }
    }
}

// ---------------------------------------------------------------- reader

/// Bounds-checked cursor: every read is an `Option`, a short stream is a
/// miss and never a panic.
struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(b: &'a [u8]) -> Self {
        Reader { b, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.b.len() - self.pos
    }

    fn u8(&mut self) -> Option<u8> {
        let v = *self.b.get(self.pos)?;
        self.pos += 1;
        Some(v)
    }

    fn uvar(&mut self) -> Option<u64> {
        let mut out = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = self.u8()?;
            if shift >= 64 {
                return None;
            }
            out |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Some(out);
            }
            shift += 7;
        }
    }

    fn svar(&mut self) -> Option<i64> {
        let v = self.uvar()?;
        Some(((v >> 1) as i64) ^ -((v & 1) as i64))
    }

    fn u64le(&mut self) -> Option<u64> {
        let b: [u8; 8] = self.b.get(self.pos..self.pos + 8)?.try_into().ok()?;
        self.pos += 8;
        Some(u64::from_le_bytes(b))
    }

    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_bits(self.u64le()?))
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = usize::try_from(self.uvar()?).ok()?;
        let out = self.b.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(out)
    }

    fn list(&mut self) -> Option<Vec<u32>> {
        let mut out = Vec::new();
        self.list_into(&mut out)?;
        Some(out)
    }

    /// [`Self::list`] into a buffer the caller reuses.
    fn list_into(&mut self, out: &mut Vec<u32>) -> Option<()> {
        out.clear();
        let n = usize::try_from(self.uvar()?).ok()?;
        // Each element is at least one byte: a count over the remaining
        // bytes is damage, and this keeps a corrupt blob from allocating.
        if n > self.remaining() {
            return None;
        }
        out.reserve(n);
        let mut prev = 0i64;
        for _ in 0..n {
            prev = prev.checked_add(self.svar()?)?;
            out.push(u32::try_from(prev).ok()?);
        }
        Some(())
    }
}

// ------------------------------------------------------- shared helpers

fn prefix_len(a: &str, b: &str) -> usize {
    a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count()
}

/// Sorted strings, front-coded: common prefix with the previous one plus
/// the differing suffix. On rscode the table is 4.9 MB raw, ~1.6 MB here.
fn write_strings(w: &mut Writer, list: &[String]) {
    w.uvar(list.len() as u64);
    let mut prev = "";
    for s in list {
        let common = prefix_len(prev, s);
        w.uvar(common as u64);
        w.bytes(&s.as_bytes()[common..]);
        prev = s;
    }
}

fn read_strings(r: &mut Reader) -> Option<Vec<String>> {
    let n = usize::try_from(r.uvar()?).ok()?;
    if n > r.remaining() {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    let mut prev = String::new();
    for _ in 0..n {
        let common = usize::try_from(r.uvar()?).ok()?;
        if common > prev.len() || !prev.is_char_boundary(common) {
            return None;
        }
        let suffix = std::str::from_utf8(r.bytes()?).ok()?;
        let mut next = String::with_capacity(common + suffix.len());
        next.push_str(&prev[..common]);
        next.push_str(suffix);
        out.push(next.clone());
        prev = next;
    }
    Some(out)
}

/// The same table in one buffer plus each string's range: for a reader
/// that will own only a few of them.
fn read_strings_flat(r: &mut Reader) -> Option<(String, Vec<(usize, usize)>)> {
    let n = usize::try_from(r.uvar()?).ok()?;
    if n > r.remaining() {
        return None;
    }
    let mut buf = String::with_capacity(r.remaining());
    let mut spans: Vec<(usize, usize)> = Vec::with_capacity(n);
    for _ in 0..n {
        let common = usize::try_from(r.uvar()?).ok()?;
        let (a, b) = spans.last().copied().unwrap_or((0, 0));
        if common > b - a || !buf.is_char_boundary(a + common) {
            return None;
        }
        let suffix = std::str::from_utf8(r.bytes()?).ok()?;
        let start = buf.len();
        buf.extend_from_within(a..a + common);
        buf.push_str(suffix);
        spans.push((start, buf.len()));
    }
    Some((buf, spans))
}

/// Cursor over a packed map flattened in order: `(entry, target)`.
type Walk = (usize, usize);

fn peek(map: &[(u32, Vec<u32>)], p: &mut Walk) -> Option<(u32, u32)> {
    let (i, j) = *p;
    let (k, vs) = map.get(i)?;
    vs.get(j).map(|v| (*k, *v))
}

fn advance(map: &[(u32, Vec<u32>)], p: &mut Walk) {
    let (i, j) = *p;
    if j + 1 < map[i].1.len() {
        p.1 = j + 1;
    } else {
        *p = (i + 1, 0);
    }
}

/// Next pair of the sorted merge of two packed maps. Equal pairs come
/// from the first stream (the merge is a total order, so it is exact).
fn merged_next(
    a: &[(u32, Vec<u32>)],
    pa: &mut Walk,
    b: &[(u32, Vec<u32>)],
    pb: &mut Walk,
) -> Option<(u32, u32)> {
    match (peek(a, pa), peek(b, pb)) {
        (Some(x), Some(y)) if x <= y => {
            advance(a, pa);
            Some(x)
        }
        (Some(_), Some(y)) => {
            advance(b, pb);
            Some(y)
        }
        (Some(x), None) => {
            advance(a, pa);
            Some(x)
        }
        (None, Some(y)) => {
            advance(b, pb);
            Some(y)
        }
        (None, None) => None,
    }
}

fn is_sorted_map(map: &[(u32, Vec<u32>)]) -> bool {
    let mut p = (0, 0);
    let mut prev = None;
    while let Some(x) = peek(map, &mut p) {
        if prev.is_some_and(|q| q > x) {
            return false;
        }
        prev = Some(x);
        advance(map, &mut p);
    }
    true
}

/// Whether the sorted merge of `e` and `mr` is exactly `pairs` (both maps
/// must be sorted; the caller checks that first).
fn pairs_align(
    e: &[(u32, Vec<u32>)],
    mr: &[(u32, Vec<u32>)],
    pairs: impl Iterator<Item = (u32, u32)>,
) -> bool {
    let (mut pa, mut pb) = ((0, 0), (0, 0));
    let mut pairs = pairs;
    while let Some(m) = merged_next(e, &mut pa, mr, &mut pb) {
        if pairs.next() != Some(m) {
            return false;
        }
    }
    pairs.next().is_none()
}

// ---------------------------------------------------------------- encode

pub(crate) fn encode(
    views: &ViewsGraph,
    rank: &BTreeMap<String, f64>,
    duplicates: &Option<DuplicatesReport>,
) -> Vec<u8> {
    // One pass over every string the graph references, straight into a
    // set: dedup first (hash), sort only the ~tens of thousands unique.
    let mut seen: HashSet<&str> = HashSet::new();
    for s in &views.symbols {
        seen.extend([s.id.as_str(), s.name.as_str(), s.kind.as_str(), s.file.as_str()]);
    }
    for (k, vs) in views
        .edges
        .iter()
        .chain(views.strong_edges.iter())
        .chain(views.module_refs.iter())
        .chain(views.strong_module_refs.iter())
        .chain(views.roots_by_reason.iter())
        .chain(views.levels.iter())
    {
        seen.insert(k);
        seen.extend(vs.iter().map(String::as_str));
    }
    for w in &views.weights {
        seen.extend([w.origin.as_str(), w.target.as_str()]);
    }
    for (k, vs) in &views.call_order {
        seen.insert(k);
        seen.extend(vs.iter().map(|(_, s)| s.as_str()));
    }
    for (k, vs) in &views.synthetic_call_order {
        seen.insert(k);
        seen.extend(vs.iter().map(|(_, s)| s.as_str()));
    }
    // T-RUST-19BE rework (v6): `call_sites` is NOT part of this blob or
    // its string table; it lives in a separate entry read only by
    // `--calls` (see `encode_call_sites` below).
    for (k, v) in &views.branches {
        seen.extend([k.as_str(), v.as_str()]);
    }
    // T-RUST-19EY (v7): every string the via rows and member lines name.
    for (k, filas) in &views.via_uses {
        seen.insert(k.as_str());
        for f in filas {
            seen.extend([
                f.origin.as_str(),
                f.symbol.as_str(),
                f.file.as_str(),
                f.via.as_str(),
            ]);
        }
    }
    for (k, mapa) in &views.const_member_lines {
        seen.insert(k.as_str());
        seen.extend(mapa.keys().map(String::as_str));
    }
    // T-RUST-19GO rework (v8): every string the owner/module/crate maps name.
    for (k, v) in &views.dueno {
        seen.extend([k.as_str(), v.as_str()]);
    }
    for (k, vs) in &views.impl_traits {
        seen.insert(k.as_str());
        seen.extend(vs.iter().map(String::as_str));
    }
    for (k, v) in &views.symmod {
        seen.extend([k.as_str(), v.as_str()]);
    }
    for (k, v) in &views.crate_names {
        seen.extend([k.as_str(), v.as_str()]);
    }

    seen.extend(views.analyzed_files.iter().map(String::as_str));
    for (k, vs) in &views.file_refs {
        seen.insert(k.as_str());
        seen.extend(vs.iter().map(String::as_str));
    }
    for (k, vs) in &views.file_reexports {
        seen.insert(k.as_str());
        seen.extend(vs.iter().map(String::as_str));
    }
    // T-RUST-19GT (v11): every string the local import sites name.
    for (k, filas) in &views.import_sites {
        seen.insert(k.as_str());
        seen.extend(filas.iter().map(|f| f.target.as_str()));
    }
    // T-RUST-19GY devolución 1 (v13): every string the direct bases name.
    for (k, vs) in &views.bases_directas {
        seen.insert(k.as_str());
        seen.extend(vs.iter().map(String::as_str));
    }
    seen.extend(views.roots.iter().map(String::as_str));
    seen.extend(views.product_roots.iter().map(String::as_str));
    seen.extend(views.reasons.keys().map(String::as_str));
    seen.extend(views.pagerank.iter().map(|p| p.id.as_str()));
    seen.extend(rank.keys().map(String::as_str));

    let t = Strings::from_set(seen);
    let mut w = Writer::default();
    w.buf.extend_from_slice(MAGIC);
    w.uvar(VERSION as u64);

    write_strings(&mut w, &t.list);

    w.uvar(views.symbols.len() as u64);
    for s in &views.symbols {
        w.uvar(t.ix(&s.id) as u64);
        w.uvar(t.ix(&s.name) as u64);
        w.uvar(t.ix(&s.kind) as u64);
        w.uvar(t.ix(&s.file) as u64);
        w.uvar(s.line as u64);
        w.uvar(s.end as u64);
    }

    let e = pack_map(&views.edges, &t);
    let se = pack_map(&views.strong_edges, &t);
    let mr = pack_map(&views.module_refs, &t);
    let smr = pack_map(&views.strong_module_refs, &t);
    write_map_packed(&mut w, &e);
    write_map_packed(&mut w, &se);

    // Weights: one index into the value table per weight, in weight order.
    // The value table is sorted by frequency (most common first) so the
    // index varint stays short; ties by bits keep it deterministic.
    let mut freq: HashMap<u64, u64> = HashMap::new();
    for x in &views.weights {
        *freq.entry(x.weight.to_bits()).or_default() += 1;
    }
    let mut wbits: Vec<u64> = freq.keys().copied().collect();
    wbits.sort_unstable_by(|a, b| freq[b].cmp(&freq[a]).then(a.cmp(b)));
    let wpos: HashMap<u64, u32> = wbits
        .iter()
        .enumerate()
        .map(|(i, b)| (*b, i as u32))
        .collect();
    let wi: Vec<u32> = views
        .weights
        .iter()
        .map(|x| wpos[&x.weight.to_bits()])
        .collect();
    // Pair source: a sorted merge of edges and module refs reproduces the
    // weight pairs exactly (verified here, never assumed); otherwise the
    // pairs go explicit.
    let aligned = is_sorted_map(&e)
        && is_sorted_map(&mr)
        && pairs_align(
            &e,
            &mr,
            views
                .weights
                .iter()
                .map(|x| (t.ix(&x.origin), t.ix(&x.target))),
        );
    w.u8(if aligned { 1 } else { 0 });
    w.uvar(wbits.len() as u64);
    for b in &wbits {
        w.u64le(*b);
    }
    w.uvar(wi.len() as u64);
    for x in &wi {
        w.uvar(*x as u64);
    }
    if !aligned {
        w.uvar(views.weights.len() as u64);
        let (mut po, mut pt) = (0i64, 0i64);
        for x in &views.weights {
            let o = t.ix(&x.origin) as i64;
            let p = t.ix(&x.target) as i64;
            w.svar(o - po);
            if o != po {
                pt = 0;
                po = o;
            }
            w.svar(p - pt);
            pt = p;
        }
    }

    // call_order: key delta, then (line delta, symbol delta) per entry.
    write_call_order(&mut w, &views.call_order, &t);
    // synthetic_call_order: same shape (T-RUST-19DI).
    write_call_order(&mut w, &views.synthetic_call_order, &t);

    // call_sites: separate entry since v6 (see `encode_call_sites`).

    // branches: key delta + value index (map order is sorted).
    w.uvar(views.branches.len() as u64);
    let mut prev_key = 0u32;
    for (k, v) in &views.branches {
        let k = t.ix(k);
        w.uvar((k - prev_key) as u64);
        prev_key = k;
        w.uvar(t.ix(v) as u64);
    }

    write_map_packed(&mut w, &smr);
    write_map_packed(&mut w, &mr);

    w.list(&views.roots.iter().map(|s| t.ix(s)).collect::<Vec<_>>());
    w.list(&views.product_roots.iter().map(|s| t.ix(s)).collect::<Vec<_>>());

    w.uvar(views.reasons.len() as u64);
    let mut prev_key = 0u32;
    for (k, n) in &views.reasons {
        let k = t.ix(k);
        w.uvar((k - prev_key) as u64);
        prev_key = k;
        w.svar(*n);
    }

    write_map_packed(&mut w, &pack_map(&views.roots_by_reason, &t));
    write_map_packed(&mut w, &pack_map(&views.levels, &t));

    // pagerank: id delta + exact f64 bits (order is the export's).
    w.uvar(views.pagerank.len() as u64);
    let mut prev = 0i64;
    for p in &views.pagerank {
        let i = t.ix(&p.id) as i64;
        w.svar(i - prev);
        prev = i;
        w.f64(p.mass);
    }

    // rank: key delta + exact f64 bits (BTreeMap order).
    w.uvar(rank.len() as u64);
    let mut prev_key = 0u32;
    for (k, v) in rank {
        let k = t.ix(k);
        w.uvar((k - prev_key) as u64);
        prev_key = k;
        w.f64(*v);
    }

    // T-RUST-19EY (v7): via_uses (target → rows) and const_member_lines
    // (file → target → line), plain string indices in map order.
    w.uvar(views.via_uses.len() as u64);
    for (target, filas) in &views.via_uses {
        w.uvar(t.ix(target) as u64);
        w.uvar(filas.len() as u64);
        for f in filas {
            w.uvar(t.ix(&f.origin) as u64);
            w.uvar(t.ix(&f.symbol) as u64);
            w.uvar(t.ix(&f.file) as u64);
            w.uvar(f.line as u64);
            w.uvar(t.ix(&f.via) as u64);
        }
    }
    w.uvar(views.const_member_lines.len() as u64);
    for (file, mapa) in &views.const_member_lines {
        w.uvar(t.ix(file) as u64);
        w.uvar(mapa.len() as u64);
        for (target, linea) in mapa {
            w.uvar(t.ix(target) as u64);
            w.uvar(*linea as u64);
        }
    }

    // T-RUST-19GO rework (v8): dueno, impl_traits, symmod, crate_names,
    // plain string indices in map order.
    w.uvar(views.dueno.len() as u64);
    for (id, owner) in &views.dueno {
        w.uvar(t.ix(id) as u64);
        w.uvar(t.ix(owner) as u64);
    }
    w.uvar(views.impl_traits.len() as u64);
    for (id, traits) in &views.impl_traits {
        w.uvar(t.ix(id) as u64);
        w.list(&traits.iter().map(|s| t.ix(s)).collect::<Vec<_>>());
    }
    w.uvar(views.symmod.len() as u64);
    for (id, module) in &views.symmod {
        w.uvar(t.ix(id) as u64);
        w.uvar(t.ix(module) as u64);
    }
    w.uvar(views.crate_names.len() as u64);
    for (name, dir) in &views.crate_names {
        w.uvar(t.ix(name) as u64);
        w.uvar(t.ix(dir) as u64);
    }

    match duplicates {
        None => w.u8(0),
        Some(d) => {
            w.u8(1);
            let json = serde_json::to_vec(d).expect("duplicates serializes");
            w.bytes(&json);
        }
    }


    w.uvar(views.analyzed_files.len() as u64);
    for f in &views.analyzed_files {
        w.uvar(t.ix(f) as u64);
    }
    w.uvar(views.file_refs.len() as u64);
    for (file, ds) in &views.file_refs {
        w.uvar(t.ix(file) as u64);
        w.list(&ds.iter().map(|d| t.ix(d)).collect::<Vec<_>>());
    }
    w.uvar(views.file_reexports.len() as u64);
    for (file, ds) in &views.file_reexports {
        w.uvar(t.ix(file) as u64);
        w.list(&ds.iter().map(|d| t.ix(d)).collect::<Vec<_>>());
    }

    // T-RUST-19GT (v11, v12): import_sites (owner → rows of
    // (target, line, own_read, nested_reads)).
    w.uvar(views.import_sites.len() as u64);
    for (origin, filas) in &views.import_sites {
        w.uvar(t.ix(origin) as u64);
        w.uvar(filas.len() as u64);
        for f in filas {
            w.uvar(t.ix(&f.target) as u64);
            w.uvar(f.line as u64);
            w.uvar(f.own_read as u64);
            w.uvar(f.nested_reads.len() as u64);
            for l in &f.nested_reads {
                w.uvar(*l as u64);
            }
        }
    }

    // T-RUST-19GY devolución 1 (v13): bases_directas (type id → the ids
    // of its direct bases), plain string indices in map order.
    w.uvar(views.bases_directas.len() as u64);
    for (id, bases) in &views.bases_directas {
        w.uvar(t.ix(id) as u64);
        w.list(&bases.iter().map(|s| t.ix(s)).collect::<Vec<_>>());
    }
    w.buf
}

/// A symbol → symbols map, already packed (indices, not strings): key delta,
/// then the list.
fn write_map_packed(w: &mut Writer, m: &[(u32, Vec<u32>)]) {
    w.uvar(m.len() as u64);
    let mut prev_key = 0u32;
    for (k, vs) in m {
        w.uvar((*k - prev_key) as u64);
        prev_key = *k;
        w.list(vs);
    }
}

/// `call_order`-shaped map: key delta, then (line delta, symbol delta) per
/// entry. Shared by `call_order` and `synthetic_call_order` (T-RUST-19DI).
fn write_call_order(w: &mut Writer, m: &BTreeMap<String, Vec<(u32, String)>>, t: &Strings) {
    w.uvar(m.len() as u64);
    let mut prev_key = 0u32;
    for (k, vs) in m {
        let k = t.ix(k);
        w.uvar((k - prev_key) as u64);
        prev_key = k;
        w.uvar(vs.len() as u64);
        let (mut pl, mut ps) = (0i64, 0i64);
        for (line, s) in vs {
            w.svar(*line as i64 - pl);
            pl = *line as i64;
            let i = t.ix(s) as i64;
            w.svar(i - ps);
            ps = i;
        }
    }
}

fn pack_map(m: &BTreeMap<String, Vec<String>>, t: &Strings) -> Vec<(u32, Vec<u32>)> {
    m.iter()
        .map(|(k, vs)| (t.ix(k), vs.iter().map(|v| t.ix(v)).collect()))
        .collect()
}

fn read_map_packed(r: &mut Reader) -> Option<Vec<(u32, Vec<u32>)>> {
    let n = usize::try_from(r.uvar()?).ok()?;
    if n > r.remaining() {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    let mut prev_key = 0u32;
    for _ in 0..n {
        prev_key = prev_key.checked_add(u32::try_from(r.uvar()?).ok()?)?;
        out.push((prev_key, r.list()?));
    }
    Some(out)
}

/// Inverse of [`write_call_order`].
fn read_call_order(
    r: &mut Reader,
    strings: &[String],
) -> Option<BTreeMap<String, Vec<(u32, String)>>> {
    let n = usize::try_from(r.uvar()?).ok()?;
    if n > r.remaining() {
        return None;
    }
    let mut out = BTreeMap::new();
    let mut prev_key = 0u32;
    for _ in 0..n {
        prev_key = prev_key.checked_add(u32::try_from(r.uvar()?).ok()?)?;
        let key = strings.get(prev_key as usize)?.clone();
        let len = usize::try_from(r.uvar()?).ok()?;
        if len > r.remaining() {
            return None;
        }
        let mut vs = Vec::with_capacity(len);
        let (mut pl, mut ps) = (0i64, 0i64);
        for _ in 0..len {
            pl = pl.checked_add(r.svar()?)?;
            ps = ps.checked_add(r.svar()?)?;
            vs.push((u32::try_from(pl).ok()?, strings.get(usize::try_from(ps).ok()?)?.clone()));
        }
        out.insert(key, vs);
    }
    Some(out)
}

// ---------------------------------------------------------------- decode

/// Decode a stored blob. `None` on any damage or a foreign version: the
/// caller rebuilds and overwrites, a miss is never an error.
pub(crate) fn decode(
    bytes: &[u8],
) -> Option<(ViewsGraph, BTreeMap<String, f64>, Option<DuplicatesReport>)> {
    let mut r = Reader::new(bytes);
    if r.b.get(..MAGIC.len())? != MAGIC {
        return None;
    }
    r.pos = MAGIC.len();
    if r.uvar()? != VERSION as u64 {
        return None;
    }
    let strings = read_strings(&mut r)?;
    let s = |i: u32| -> Option<&str> { strings.get(i as usize).map(String::as_str) };
    let own = |i: u32| -> Option<String> { s(i).map(str::to_owned) };
    let list = |v: &[u32]| -> Option<Vec<String>> { v.iter().map(|&i| own(i)).collect() };

    let n = usize::try_from(r.uvar()?).ok()?;
    if n > r.remaining() {
        return None;
    }
    let mut symbols = Vec::with_capacity(n);
    for _ in 0..n {
        let i = u32::try_from(r.uvar()?).ok()?;
        let name = u32::try_from(r.uvar()?).ok()?;
        let kind = u32::try_from(r.uvar()?).ok()?;
        let file = u32::try_from(r.uvar()?).ok()?;
        let line = u32::try_from(r.uvar()?).ok()?;
        let end = u32::try_from(r.uvar()?).ok()?;
        symbols.push(Symbol {
            id: own(i)?,
            name: own(name)?,
            kind: own(kind)?,
            file: own(file)?,
            line,
            end,
        });
    }

    let edges = read_map_packed(&mut r)?;
    let strong_edges = read_map_packed(&mut r)?;

    let mode = r.u8()?;
    let nw = usize::try_from(r.uvar()?).ok()?;
    if nw > r.remaining() / 8 {
        return None;
    }
    let mut wv = Vec::with_capacity(nw);
    for _ in 0..nw {
        wv.push(r.u64le()?);
    }
    let nwi = usize::try_from(r.uvar()?).ok()?;
    if nwi > r.remaining() {
        return None;
    }
    let mut wi = Vec::with_capacity(nwi);
    for _ in 0..nwi {
        wi.push(u32::try_from(r.uvar()?).ok()?);
    }
    // Mode 0 carries its pairs here; mode 1 rebuilds them from the merge of
    // edges and module refs, so it waits until module refs are read below.
    let explicit = match mode {
        0 => {
            let np = usize::try_from(r.uvar()?).ok()?;
            if np != nwi {
                return None;
            }
            let (mut po, mut pt) = (0i64, 0i64);
            let mut pairs = Vec::with_capacity(np);
            for _ in 0..np {
                let o = po.checked_add(r.svar()?)?;
                if o != po {
                    pt = 0;
                    po = o;
                }
                let p = pt.checked_add(r.svar()?)?;
                pt = p;
                pairs.push((u32::try_from(o).ok()?, u32::try_from(p).ok()?));
            }
            Some(pairs)
        }
        1 => None,
        _ => return None,
    };

    let call_order = read_call_order(&mut r, &strings)?;
    let synthetic_call_order = read_call_order(&mut r, &strings)?;

    // call_sites: separate entry since v6; the decoded graph leaves it
    // empty and `--calls` loads it on demand (`Index::call_sites`).

    let mut branches = BTreeMap::new();
    let n = usize::try_from(r.uvar()?).ok()?;
    if n > r.remaining() {
        return None;
    }
    let mut prev_key = 0u32;
    for _ in 0..n {
        prev_key = prev_key.checked_add(u32::try_from(r.uvar()?).ok()?)?;
        let key = strings.get(prev_key as usize)?.clone();
        branches.insert(key, own(u32::try_from(r.uvar()?).ok()?)?);
    }

    let strong_module_refs = map_from_packed(read_map_packed(&mut r)?, &strings)?;
    let module_refs = read_map_packed(&mut r)?;
    let roots = list(&r.list()?)?;
    let product_roots = list(&r.list()?)?;

    let mut reasons = BTreeMap::new();
    let n = usize::try_from(r.uvar()?).ok()?;
    if n > r.remaining() {
        return None;
    }
    let mut prev_key = 0u32;
    for _ in 0..n {
        prev_key = prev_key.checked_add(u32::try_from(r.uvar()?).ok()?)?;
        let key = strings.get(prev_key as usize)?.clone();
        reasons.insert(key, r.svar()?);
    }

    let roots_by_reason = map_from_packed(read_map_packed(&mut r)?, &strings)?;
    let levels = map_from_packed(read_map_packed(&mut r)?, &strings)?;

    let n = usize::try_from(r.uvar()?).ok()?;
    if n > r.remaining() {
        return None;
    }
    let mut pagerank = Vec::with_capacity(n);
    let mut prev = 0i64;
    for _ in 0..n {
        prev = prev.checked_add(r.svar()?)?;
        pagerank.push(PageRankEntry {
            id: own(u32::try_from(prev).ok()?)?,
            mass: r.f64()?,
        });
    }

    let n = usize::try_from(r.uvar()?).ok()?;
    if n > r.remaining() {
        return None;
    }
    let mut rank = BTreeMap::new();
    let mut prev_key = 0u32;
    for _ in 0..n {
        prev_key = prev_key.checked_add(u32::try_from(r.uvar()?).ok()?)?;
        let key = strings.get(prev_key as usize)?.clone();
        rank.insert(key, r.f64()?);
    }

    // T-RUST-19EY (v7): via_uses and const_member_lines, written just
    // before the duplicates section in `encode`.
    let mut via_uses: BTreeMap<String, Vec<mcview_views::graph::ViaUse>> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let target = own(u32::try_from(r.uvar()?).ok()?)?;
            let nf = usize::try_from(r.uvar()?).ok()?;
            if nf > r.remaining() {
                return None;
            }
            let mut filas = Vec::with_capacity(nf);
            for _ in 0..nf {
                filas.push(mcview_views::graph::ViaUse {
                    origin: own(u32::try_from(r.uvar()?).ok()?)?,
                    symbol: own(u32::try_from(r.uvar()?).ok()?)?,
                    file: own(u32::try_from(r.uvar()?).ok()?)?,
                    line: u32::try_from(r.uvar()?).ok()?,
                    via: own(u32::try_from(r.uvar()?).ok()?)?,
                });
            }
            via_uses.insert(target, filas);
        }
    }
    let mut const_member_lines: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let file = own(u32::try_from(r.uvar()?).ok()?)?;
            let nm = usize::try_from(r.uvar()?).ok()?;
            if nm > r.remaining() {
                return None;
            }
            let mut mapa = BTreeMap::new();
            for _ in 0..nm {
                let target = own(u32::try_from(r.uvar()?).ok()?)?;
                let linea = u32::try_from(r.uvar()?).ok()?;
                mapa.insert(target, linea);
            }
            const_member_lines.insert(file, mapa);
        }
    }

    // T-RUST-19GO rework (v8): dueno, impl_traits, symmod, crate_names.
    let mut dueno: BTreeMap<String, String> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let id = own(u32::try_from(r.uvar()?).ok()?)?;
            let owner = own(u32::try_from(r.uvar()?).ok()?)?;
            dueno.insert(id, owner);
        }
    }
    let mut impl_traits: BTreeMap<String, Vec<String>> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let id = own(u32::try_from(r.uvar()?).ok()?)?;
            let traits = list(&r.list()?)?;
            impl_traits.insert(id, traits);
        }
    }
    let mut symmod: BTreeMap<String, String> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let id = own(u32::try_from(r.uvar()?).ok()?)?;
            let module = own(u32::try_from(r.uvar()?).ok()?)?;
            symmod.insert(id, module);
        }
    }
    let mut crate_names: BTreeMap<String, String> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let name = own(u32::try_from(r.uvar()?).ok()?)?;
            let dir = own(u32::try_from(r.uvar()?).ok()?)?;
            crate_names.insert(name, dir);
        }
    }

    let duplicates = match r.u8()? {
        0 => None,
        1 => Some(serde_json::from_slice(r.bytes()?).ok()?),
        _ => return None,
    };


    let mut analyzed_files: Vec<String> = Vec::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            analyzed_files.push(own(u32::try_from(r.uvar()?).ok()?)?);
        }
    }
    let mut file_refs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let file = own(u32::try_from(r.uvar()?).ok()?)?;
            let ds = list(&r.list()?)?;
            file_refs.insert(file, ds);
        }
    }
    let mut file_reexports: BTreeMap<String, Vec<String>> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let file = own(u32::try_from(r.uvar()?).ok()?)?;
            let ds = list(&r.list()?)?;
            file_reexports.insert(file, ds);
        }
    }
    // T-RUST-19GT (v11, v12): import_sites (owner → rows).
    let mut import_sites: BTreeMap<String, Vec<mcview_graph::ImportSite>> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let origin = own(u32::try_from(r.uvar()?).ok()?)?;
            let m = usize::try_from(r.uvar()?).ok()?;
            if m > r.remaining() {
                return None;
            }
            let mut filas = Vec::with_capacity(m);
            for _ in 0..m {
                let dest = own(u32::try_from(r.uvar()?).ok()?)?;
                let linea = u32::try_from(r.uvar()?).ok()?;
                let propia = u32::try_from(r.uvar()?).ok()?;
                let k = usize::try_from(r.uvar()?).ok()?;
                if k > r.remaining() {
                    return None;
                }
                let mut anidadas = Vec::with_capacity(k);
                for _ in 0..k {
                    anidadas.push(u32::try_from(r.uvar()?).ok()?);
                }
                filas.push(mcview_graph::ImportSite {
                    target: dest,
                    line: linea,
                    own_read: propia,
                    nested_reads: anidadas,
                });
            }
            import_sites.insert(origin, filas);
        }
    }
    // T-RUST-19GY devolución 1 (v13): bases_directas (type id → base ids).
    let mut bases_directas: BTreeMap<String, Vec<String>> = BTreeMap::new();
    {
        let n = usize::try_from(r.uvar()?).ok()?;
        if n > r.remaining() {
            return None;
        }
        for _ in 0..n {
            let id = own(u32::try_from(r.uvar()?).ok()?)?;
            let bases = list(&r.list()?)?;
            bases_directas.insert(id, bases);
        }
    }
    if r.remaining() != 0 {
        return None;
    }

    let weights = match explicit {
        Some(pairs) => pairs
            .iter()
            .zip(&wi)
            .map(|((o, p), x)| {
                Some(Weight {
                    origin: own(*o)?,
                    target: own(*p)?,
                    weight: f64::from_bits(*wv.get(*x as usize)?),
                })
            })
            .collect::<Option<Vec<_>>>()?,
        None => {
            let (mut pa, mut pb) = ((0, 0), (0, 0));
            let mut out = Vec::with_capacity(wi.len());
            for x in &wi {
                let (o, p) = merged_next(&edges, &mut pa, &module_refs, &mut pb)?;
                out.push(Weight {
                    origin: own(o)?,
                    target: own(p)?,
                    weight: f64::from_bits(*wv.get(*x as usize)?),
                });
            }
            if merged_next(&edges, &mut pa, &module_refs, &mut pb).is_some() {
                return None;
            }
            out
        }
    };

    let views = ViewsGraph {
        symbols,
        edges: map_from_packed(edges, &strings)?,
        strong_edges: map_from_packed(strong_edges, &strings)?,
        weights,
        call_order,
        synthetic_call_order,
        call_sites: BTreeMap::new(),
        import_sites,
        branches,
        module_refs: map_from_packed(module_refs, &strings)?,
        strong_module_refs,
        via_uses,
        const_member_lines,
        dueno,
        impl_traits,
        bases_directas,
        symmod,
        crate_names,
        analyzed_files,
        file_refs,
        file_reexports,
        roots,
        product_roots,
        reasons,
        roots_by_reason,
        levels,
        pagerank,
    };
    Some((views, rank, duplicates))
}

/// The `call_sites` entry (v6; own version v8 since T-RUST-19GB
/// enmienda 1 added `proof`, v9 since enmienda 2 adds `not_call`, v10
/// since T-RUST-19GY devolución 2 adds `exact_construction`, v11 since
/// devolución 3 may add the `propio` segment to `proof`):
/// its own little blob with its own string
/// table, stored under a sibling key next to the main derived blob.
/// Only `--calls` / `mcview_calls` decode it whole, on demand, and a symbol
/// `--orient` the rows that reach it (T-RUST-19GB); every other
/// command leaves these bytes untouched on disk. Row order is the call
/// order — preserved, like the old in-blob section.
pub(crate) fn encode_call_sites(sites: &BTreeMap<String, Vec<CallSite>>) -> Vec<u8> {
    let mut seen: HashSet<&str> = HashSet::new();
    for (k, rows) in sites {
        seen.insert(k.as_str());
        for r in rows {
            seen.extend([
                r.name.as_str(),
                r.resolution.as_str(),
                r.receiver_type.as_deref().unwrap_or(""),
                r.proof.as_deref().unwrap_or(""),
            ]);
            seen.extend(r.targets.iter().map(String::as_str));
            seen.extend(r.weak_targets.iter().map(String::as_str));
        }
    }
    let t = Strings::from_set(seen);
    let mut w = Writer::default();
    w.buf.extend_from_slice(MAGIC);
    w.uvar(CALL_SITES_VERSION as u64);
    write_strings(&mut w, &t.list);
    w.uvar(sites.len() as u64);
    for (owner, rows) in sites {
        w.uvar(t.ix(owner) as u64);
        w.uvar(rows.len() as u64);
        for r in rows {
            w.uvar(r.line as u64);
            w.uvar(t.ix(&r.name) as u64);
            w.uvar(t.ix(&r.resolution) as u64);
            match &r.receiver_type {
                Some(rt) => {
                    w.u8(1);
                    w.uvar(t.ix(rt) as u64);
                }
                None => w.u8(0),
            }
            match &r.proof {
                Some(pr) => {
                    w.u8(1);
                    w.uvar(t.ix(pr) as u64);
                }
                None => w.u8(0),
            }
            w.u8(if r.strong { 1 } else { 0 });
            w.u8(if r.not_call { 1 } else { 0 });
            w.u8(if r.exact_construction { 1 } else { 0 });
            w.list(&r.targets.iter().map(|s| t.ix(s)).collect::<Vec<_>>());
            w.list(&r.weak_targets.iter().map(|s| t.ix(s)).collect::<Vec<_>>());
        }
    }
    w.buf
}

/// Decode a `call_sites` entry. `None` on any damage or foreign version,
/// same miss contract as [`decode`].
pub(crate) fn decode_call_sites(bytes: &[u8]) -> Option<BTreeMap<String, Vec<CallSite>>> {
    decode_sites(bytes, None)
}

/// [`decode_call_sites`] keeping only the rows that name one of
/// `destinos` among their targets: what a symbol `--orient` cites
/// (T-RUST-19GB), without owning the strings of the whole project.
pub(crate) fn decode_call_sites_to(
    bytes: &[u8],
    destinos: &BTreeSet<String>,
) -> Option<BTreeMap<String, Vec<CallSite>>> {
    decode_sites(bytes, Some(destinos))
}

fn decode_sites(
    bytes: &[u8],
    destinos: Option<&BTreeSet<String>>,
) -> Option<BTreeMap<String, Vec<CallSite>>> {
    let mut r = Reader::new(bytes);
    if r.b.get(..MAGIC.len())? != MAGIC {
        return None;
    }
    r.pos = MAGIC.len();
    if r.uvar()? != CALL_SITES_VERSION as u64 {
        return None;
    }
    let (buf, spans) = read_strings_flat(&mut r)?;
    let own = |i: u32| -> Option<String> {
        spans.get(i as usize).map(|&(a, b)| buf[a..b].to_owned())
    };
    let ix = |r: &mut Reader| -> Option<u32> {
        let i = u32::try_from(r.uvar()?).ok()?;
        ((i as usize) < spans.len()).then_some(i)
    };
    let flag = |r: &mut Reader| -> Option<bool> {
        match r.u8()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    };
    let buscados: Option<Vec<u32>> = destinos.map(|ds| {
        (0u32..)
            .zip(&spans)
            .filter(|(_, (a, b))| ds.contains(&buf[*a..*b]))
            .map(|(i, _)| i)
            .collect()
    });
    let (mut targets, mut weak): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
    let n_owners = usize::try_from(r.uvar()?).ok()?;
    if n_owners > r.remaining() {
        return None;
    }
    let mut out = BTreeMap::new();
    for _ in 0..n_owners {
        let owner = ix(&mut r)?;
        let n_rows = usize::try_from(r.uvar()?).ok()?;
        if n_rows > r.remaining() {
            return None;
        }
        let mut rows = Vec::with_capacity(if buscados.is_some() { 0 } else { n_rows });
        for _ in 0..n_rows {
            let line = u32::try_from(r.uvar()?).ok()?;
            let name = ix(&mut r)?;
            let resolution = ix(&mut r)?;
            let receiver_type = if flag(&mut r)? { Some(ix(&mut r)?) } else { None };
            let proof = if flag(&mut r)? { Some(ix(&mut r)?) } else { None };
            let strong = flag(&mut r)?;
            let not_call = flag(&mut r)?;
            let exact_construction = flag(&mut r)?;
            r.list_into(&mut targets)?;
            r.list_into(&mut weak)?;
            if buscados
                .as_ref()
                .is_some_and(|b| !targets.iter().chain(&weak).any(|t| b.binary_search(t).is_ok()))
            {
                continue;
            }
            let own_all =
                |v: &[u32]| v.iter().map(|&i| own(i)).collect::<Option<Vec<String>>>();
            rows.push(CallSite {
                line,
                name: own(name)?,
                resolution: own(resolution)?,
                receiver_type: match receiver_type {
                    Some(i) => Some(own(i)?),
                    None => None,
                },
                proof: match proof {
                    Some(i) => Some(own(i)?),
                    None => None,
                },
                strong,
                not_call,
                exact_construction,
                targets: own_all(&targets)?,
                weak_targets: own_all(&weak)?,
            });
        }
        if buscados.is_none() || !rows.is_empty() {
            out.insert(own(owner)?, rows);
        }
    }
    if r.remaining() != 0 {
        return None;
    }
    Some(out)
}

/// Rebuild the string side of a packed map.
fn map_from_packed(
    m: Vec<(u32, Vec<u32>)>,
    strings: &[String],
) -> Option<BTreeMap<String, Vec<String>>> {
    m.into_iter()
        .map(|(k, vs)| {
            Some((
                strings.get(k as usize)?.clone(),
                vs.into_iter()
                    .map(|i| strings.get(i as usize).cloned())
                    .collect::<Option<Vec<_>>>()?,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcview_views::duplicates::{DupSymbol, Type12Group};

    fn sym(id: &str, name: &str, file: &str, line: u32) -> Symbol {
        Symbol {
            id: id.to_owned(),
            name: name.to_owned(),
            kind: "function".to_owned(),
            file: file.to_owned(),
            line,
            end: line + 3,
        }
    }

    /// Homonyms (same name in two files), fractional weights, `-0.0` and
    /// NaN, with every map channel populated.
    fn fixture() -> (ViewsGraph, BTreeMap<String, f64>, Option<DuplicatesReport>) {
        let a = "a.rs:1:dup".to_owned();
        let b = "b.rs:1:dup".to_owned();
        let main = "a.rs:9:main".to_owned();
        let views = ViewsGraph {
            symbols: vec![
                sym(&a, "dup", "a.rs", 1),
                sym(&b, "dup", "b.rs", 1),
                sym(&main, "main", "a.rs", 9),
            ],
            edges: BTreeMap::from([
                (main.clone(), vec![a.clone(), b.clone()]),
                (a.clone(), vec![b.clone()]),
            ]),
            strong_edges: BTreeMap::from([(main.clone(), vec![a.clone()])]),
            weights: vec![
                Weight { origin: main.clone(), target: a.clone(), weight: 0.5 },
                Weight { origin: main.clone(), target: b.clone(), weight: 0.25 },
                Weight { origin: a.clone(), target: b.clone(), weight: -0.0 },
                Weight { origin: b.clone(), target: main.clone(), weight: f64::NAN },
            ],
            call_order: BTreeMap::from([(main.clone(), vec![(3u32, a.clone())])]),
            synthetic_call_order: BTreeMap::from([(main.clone(), vec![(3u32, a.clone())])]),
            call_sites: BTreeMap::from([(
                main.clone(),
                vec![
                    CallSite {
                        line: 3,
                        name: "dup".to_owned(),
                        resolution: "annotation".to_owned(),
                        receiver_type: Some("Store".to_owned()),
                        proof: None,
                        strong: true,
                        not_call: false,
                        exact_construction: false,
                        targets: vec![a.clone()],
                        weak_targets: Vec::new(),
                    },
                    CallSite {
                        line: 4,
                        name: "dup".to_owned(),
                        resolution: "by-name-only".to_owned(),
                        receiver_type: None,
                        proof: None,
                        strong: false,
                        not_call: false,
                        exact_construction: false,
                        targets: vec![a.clone(), b.clone()],
                        weak_targets: Vec::new(),
                    },
                ],
            )]),
            // T-RUST-19GT (v11, v12): one local import site rides too.
            import_sites: BTreeMap::from([(
                main.clone(),
                vec![mcview_graph::ImportSite {
                    target: a.clone(),
                    line: 11,
                    own_read: 12,
                    nested_reads: vec![13],
                }],
            )]),
            branches: BTreeMap::from([(main.clone(), "else".to_owned())]),
            module_refs: BTreeMap::from([("a.rs".to_owned(), vec!["b.rs".to_owned()])]),
            strong_module_refs: BTreeMap::from([("a.rs".to_owned(), vec!["b.rs".to_owned()])]),
            // T-RUST-19EY (v7): one indirect row and one member line ride too.
            via_uses: BTreeMap::from([(
                a.clone(),
                vec![mcview_views::graph::ViaUse {
                    origin: main.clone(),
                    symbol: "main".to_owned(),
                    file: "a.rs".to_owned(),
                    line: 12,
                    via: "TABLE".to_owned(),
                }],
            )]),
            const_member_lines: BTreeMap::from([(
                "a.rs".to_owned(),
                BTreeMap::from([(a.clone(), 5u32)]),
            )]),
            // T-RUST-19GO rework (v8): owners, impl traits, modules, crates.
            dueno: BTreeMap::from([(a.clone(), "Store".to_owned())]),
            impl_traits: BTreeMap::from([(a.clone(), vec!["Rasgo".to_owned()])]),
            // T-RUST-19GY devolución 1 (v13): una herencia directa escrita.
            bases_directas: BTreeMap::from([(a.clone(), vec![b.clone()])]),
            symmod: BTreeMap::from([(a.clone(), "facts::config".to_owned())]),
            crate_names: BTreeMap::from([
                ("mcview_facts".to_owned(), "facts".to_owned()),
                ("raiz19".to_owned(), String::new()),
            ]),
            analyzed_files: vec!["a.rs".to_owned(), "vacio.rs".to_owned()],
            file_refs: BTreeMap::from([("a.rs".to_owned(), vec!["vacio.rs".to_owned()])]),
            file_reexports: BTreeMap::from([("a.rs".to_owned(), vec!["vacio.rs".to_owned()])]),
            roots: vec![main.clone()],
            product_roots: vec![main.clone()],
            reasons: BTreeMap::from([("product".to_owned(), 1i64)]),
            roots_by_reason: BTreeMap::from([("product".to_owned(), vec![main.clone()])]),
            levels: BTreeMap::from([(
                "ALIVE_PRODUCT".to_owned(),
                vec![main.clone(), a.clone()],
            )]),
            pagerank: vec![PageRankEntry { id: main.clone(), mass: 0.75 }],
        };
        let rank = BTreeMap::from([
            (main, 0.75),
            (a.clone(), 0.125),
            (b.clone(), -0.0),
            ("nan.rs:1:x".to_owned(), f64::NAN),
        ]);
        let dups = DuplicatesReport {
            analizadas: 1,
            blocks: 0,
            type12: vec![Type12Group {
                fingerprint: "abcd1234".to_owned(),
                symbols: vec![
                    DupSymbol { name: "dup".to_owned(), file: "a.rs".to_owned(), line: 1, kind: "function".to_owned() },
                    DupSymbol { name: "dup".to_owned(), file: "b.rs".to_owned(), line: 1, kind: "function".to_owned() },
                ],
                espejo: false,
            }],
            type3: Vec::new(),
        };
        (views, rank, Some(dups))
    }

    /// Candado (a): every field equal and every `f64` compared by bits, so
    /// `-0.0` and NaN are exact instead of "not equal to itself".
    fn same_views(x: &ViewsGraph, y: &ViewsGraph) -> bool {
        x.symbols == y.symbols
            && x.edges == y.edges
            && x.strong_edges == y.strong_edges
            && x.call_order == y.call_order
            && x.synthetic_call_order == y.synthetic_call_order
            // `call_sites` is not compared here: since v6 it lives in its
            // own entry and the main decode leaves it empty (asserted in
            // the roundtrip test below).
            && x.branches == y.branches
            && x.module_refs == y.module_refs
            && x.strong_module_refs == y.strong_module_refs
            && x.via_uses == y.via_uses
            && x.const_member_lines == y.const_member_lines
            && x.dueno == y.dueno
            && x.impl_traits == y.impl_traits
            && x.bases_directas == y.bases_directas
            && x.symmod == y.symmod
            && x.crate_names == y.crate_names
            && x.analyzed_files == y.analyzed_files
            && x.file_refs == y.file_refs
            && x.file_reexports == y.file_reexports
            && x.import_sites == y.import_sites
            && x.roots == y.roots
            && x.product_roots == y.product_roots
            && x.reasons == y.reasons
            && x.roots_by_reason == y.roots_by_reason
            && x.levels == y.levels
            && x.weights.len() == y.weights.len()
            && x.weights.iter().zip(&y.weights).all(|(a, b)| {
                a.origin == b.origin && a.target == b.target && a.weight.to_bits() == b.weight.to_bits()
            })
            && x.pagerank.len() == y.pagerank.len()
            && x.pagerank
                .iter()
                .zip(&y.pagerank)
                .all(|(a, b)| a.id == b.id && a.mass.to_bits() == b.mass.to_bits())
    }

    fn same_rank(x: &BTreeMap<String, f64>, y: &BTreeMap<String, f64>) -> bool {
        x.len() == y.len()
            && x.iter()
                .zip(y)
                .all(|((ka, va), (kb, vb))| ka == kb && va.to_bits() == vb.to_bits())
    }

    #[test]
    fn roundtrip_rebuilds_the_same_graph() {
        // Candado (a): aristas, aristas firmes, pesos bit a bit, niveles y rank.
        let (views, rank, dups) = fixture();
        let bytes = encode(&views, &rank, &dups);
        let (views2, rank2, dups2) = decode(&bytes).expect("el blob decodifica");
        assert!(
            same_views(&views2, &views),
            "el grafo reconstruido es idéntico"
        );
        assert!(same_rank(&rank2, &rank), "el rank es idéntico bit a bit");
        assert_eq!(dups2, dups);
        // v6: the main blob does not carry call_sites at all; the separate
        // entry round-trips them exactly and is read only on demand.
        assert!(
            views2.call_sites.is_empty(),
            "el blob principal no lee call_sites"
        );
        let sites_bytes = encode_call_sites(&views.call_sites);
        assert_eq!(
            decode_call_sites(&sites_bytes),
            Some(views.call_sites.clone())
        );
        assert!(decode_call_sites(&sites_bytes[..sites_bytes.len() / 2]).is_none());
        // Determinista: el mismo estado da los mismos bytes.
        assert_eq!(encode(&views, &rank, &dups), bytes);
    }

    /// T-RUST-19GB: the partial read is exactly the whole one, filtered
    /// by destination.
    #[test]
    fn rows_to_a_target_are_the_whole_read_filtered() {
        let (views, _, _) = fixture();
        let bytes = encode_call_sites(&views.call_sites);
        let todos: BTreeSet<String> = views
            .call_sites
            .values()
            .flatten()
            .flat_map(|r| r.targets.iter().chain(&r.weak_targets).cloned())
            .collect();
        assert!(!todos.is_empty());
        for t in &todos {
            let mut esperado = views.call_sites.clone();
            for filas in esperado.values_mut() {
                filas.retain(|r| r.targets.contains(t) || r.weak_targets.contains(t));
            }
            esperado.retain(|_, filas| !filas.is_empty());
            assert_eq!(
                decode_call_sites_to(&bytes, &BTreeSet::from([t.clone()])),
                Some(esperado)
            );
        }
        assert_eq!(
            decode_call_sites_to(&bytes, &BTreeSet::from(["no.rs:1:existe".to_owned()])),
            Some(BTreeMap::new())
        );
        assert!(decode_call_sites_to(&bytes[..bytes.len() / 2], &BTreeSet::new()).is_none());
    }

    #[test]
    fn ids_are_stored_once() {
        // La tabla de strings guarda cada id una vez; aristas y pesos solo
        // llevan índices. El frente compartido codifica prefijo + sufijo,
        // así que se cuenta sobre la tabla decodificada, no sobre el
        // literal crudo (que puede quedar partido).
        let (views, rank, dups) = fixture();
        let bytes = encode(&views, &rank, &dups);
        let mut r = Reader::new(&bytes);
        r.pos = MAGIC.len();
        r.uvar().expect("versión");
        let table = read_strings(&mut r).expect("tabla de strings");
        for id in ["a.rs:1:dup", "b.rs:1:dup"] {
            assert_eq!(table.iter().filter(|s| *s == id).count(), 1, "{id}");
        }
        let plain = serde_json::to_string(&(&views, &rank, &dups)).expect("json plano");
        assert!(
            bytes.len() < plain.len(),
            "compacto {} < plano {}",
            bytes.len(),
            plain.len()
        );
    }

    #[test]
    fn damaged_or_foreign_blob_is_a_miss() {
        let (views, rank, dups) = fixture();
        let bytes = encode(&views, &rank, &dups);
        assert!(decode(&bytes[..bytes.len() / 2]).is_none(), "truncado es miss");
        assert!(decode(&[]).is_none());
        // Versión ajena: se ignora sin error.
        let mut otro = bytes.clone();
        otro[4] = 2; // la versión va como uvar tras el magic
        assert!(decode(&otro).is_none(), "versión ajena es miss");
        // Basura al final: también miss.
        let mut cola = bytes.clone();
        cola.push(0);
        assert!(decode(&cola).is_none());
    }

    #[test]
    fn aligned_pairs_are_recognised() {
        // Merge ordenado de aristas + refs de módulo == pares de pesos.
        let e = vec![(1u32, vec![3u32])];
        let mr = vec![(0u32, vec![2u32])];
        assert!(pairs_align(&e, &mr, vec![(0, 2), (1, 3)].into_iter()));
        // Un par que no está en el merge: se guarda explícito.
        assert!(!pairs_align(&e, &mr, vec![(1, 3)].into_iter()));
        assert!(!pairs_align(&e, &mr, vec![(0, 2), (1, 3), (1, 3)].into_iter()));
    }

    #[test]
    fn aligned_weights_roundtrip() {
        // Grafo donde los pesos son exactamente el merge de aristas y refs:
        // ejercita el modo alineado (sin repetir origen/destino).
        let a = "a.rs:1:a".to_owned();
        let b = "b.rs:1:b".to_owned();
        let views = ViewsGraph {
            symbols: vec![sym(&a, "a", "a.rs", 1), sym(&b, "b", "b.rs", 1)],
            edges: BTreeMap::from([(a.clone(), vec![b.clone()])]),
            module_refs: BTreeMap::from([("a.rs".to_owned(), vec!["b.rs".to_owned()])]),
            weights: vec![
                Weight { origin: "a.rs".to_owned(), target: "b.rs".to_owned(), weight: 1.0 },
                Weight { origin: a.clone(), target: b.clone(), weight: 0.5 },
            ],
            ..ViewsGraph::default()
        };
        let rank = BTreeMap::new();
        let bytes = encode(&views, &rank, &None);
        let (views2, _, _) = decode(&bytes).expect("el blob alineado decodifica");
        assert!(same_views(&views2, &views));
    }
}
