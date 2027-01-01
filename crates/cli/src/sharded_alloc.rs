//! Memory allocator of the musl binaries (Alpine and every Linux on ARM64).
//!
//! musl serves every thread from one lock. The first query of a repository
//! makes millions of small allocations from all cores, so the threads spend
//! their time waiting for each other. This one keeps small blocks in shards,
//! one per thread while there are enough, and asks the system only for large
//! blocks and for the chunks the small ones are cut from.
//!
//! - A block goes back to the shard of the thread that frees it. When a shard
//!   holds two full batches of a size, one moves to the shared depot, so
//!   memory freed by one thread is reused by the others.
//! - Small blocks are never returned to the system: the process keeps its peak.
//! - Shards are static, so a thread that ends leaves nothing behind.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, UnsafeCell};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const SHARDS: usize = 64;
const MAX_ALIGN: usize = 16;
const MAX_SMALL: usize = 32 * 1024;
const CHUNK: usize = 256 * 1024;
const BATCH_BYTES: usize = 64 * 1024;
/// Eight sizes of 16 bytes up to 128, then four per doubling up to `MAX_SMALL`.
const CLASSES: usize = 40;

/// Size class of a small request, and the bytes its blocks have.
fn class_of(size: usize) -> (usize, usize) {
    if size <= 128 {
        let class = size.max(1).div_ceil(16) - 1;
        return (class, (class + 1) * 16);
    }
    let last = size - 1;
    let doubling = last.ilog2() as usize;
    let quarter = (last >> (doubling - 2)) & 3;
    (8 + (doubling - 7) * 4 + quarter, (5 + quarter) << (doubling - 2))
}

fn is_small(layout: &Layout) -> bool {
    layout.size() <= MAX_SMALL && layout.align() <= MAX_ALIGN
}

fn batch_len(block: usize) -> usize {
    (BATCH_BYTES / block).clamp(2, 256)
}

/// A free block. `next_batch` is only used by the first one of a batch in the depot.
struct Free {
    next: *mut Free,
    next_batch: *mut Free,
}

const _: () = assert!(size_of::<Free>() <= 16);

struct Lock<T> {
    busy: AtomicBool,
    value: UnsafeCell<T>,
}

// SAFETY: `with` gives access to `value` to one thread at a time.
unsafe impl<T> Sync for Lock<T> {}

impl<T> Lock<T> {
    const fn new(value: T) -> Self {
        Lock { busy: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }

    /// `f` must not panic nor allocate through this allocator.
    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let mut tries = 0u32;
        while self.busy.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            tries += 1;
            if tries.is_multiple_of(64) {
                std::thread::yield_now();
            } else {
                std::hint::spin_loop();
            }
        }
        // SAFETY: `busy` was taken above and is released below.
        let out = f(unsafe { &mut *self.value.get() });
        self.busy.store(false, Ordering::Release);
        out
    }
}

/// Free blocks of one size: the list in use and, if any, one full batch.
#[derive(Clone, Copy)]
struct Bin {
    active: *mut Free,
    len: usize,
    full: *mut Free,
}

struct Shard {
    bins: [Bin; CLASSES],
    chunk: *mut u8,
    left: usize,
}

/// On its own cache lines, so shards do not slow each other down.
#[repr(align(128))]
struct Slot(Lock<Shard>);

pub(crate) struct ShardedAlloc {
    shards: [Slot; SHARDS],
    depot: [Lock<*mut Free>; CLASSES],
    chunks: AtomicUsize,
}

static NEXT_SHARD: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Needs no destructor nor lazy start, so it is safe inside an allocator.
    static MY_SHARD: Cell<usize> = const { Cell::new(usize::MAX) };
}

fn my_shard() -> usize {
    MY_SHARD
        .try_with(|mine| {
            if mine.get() == usize::MAX {
                mine.set(NEXT_SHARD.fetch_add(1, Ordering::Relaxed) % SHARDS);
            }
            mine.get()
        })
        .unwrap_or(0)
}

impl ShardedAlloc {
    pub(crate) const fn new() -> Self {
        const BIN: Bin = Bin { active: null_mut(), len: 0, full: null_mut() };
        ShardedAlloc {
            shards: [const { Slot(Lock::new(Shard { bins: [BIN; CLASSES], chunk: null_mut(), left: 0 })) }; SHARDS],
            depot: [const { Lock::new(null_mut()) }; CLASSES],
            chunks: AtomicUsize::new(0),
        }
    }

    fn take(&self, class: usize, block: usize) -> *mut u8 {
        self.shards[my_shard()].0.with(|shard| {
            let bin = &mut shard.bins[class];
            if bin.active.is_null() {
                bin.active = std::mem::replace(&mut bin.full, null_mut());
                if bin.active.is_null() {
                    // SAFETY: a batch in the depot starts with a valid free block.
                    bin.active = self.depot[class].with(|first| unsafe {
                        let batch = *first;
                        if !batch.is_null() {
                            *first = (*batch).next_batch;
                        }
                        batch
                    });
                }
                bin.len = if bin.active.is_null() { 0 } else { batch_len(block) };
            }
            if !bin.active.is_null() {
                let taken = bin.active;
                // SAFETY: blocks in a list are free, valid and owned by it.
                bin.active = unsafe { (*taken).next };
                bin.len -= 1;
                return taken.cast();
            }
            if shard.left < block {
                // SAFETY: the size is not zero and the alignment is a power of two.
                let chunk = unsafe { System.alloc(Layout::from_size_align_unchecked(CHUNK, MAX_ALIGN)) };
                if chunk.is_null() {
                    return null_mut();
                }
                self.chunks.fetch_add(1, Ordering::Relaxed);
                shard.chunk = chunk;
                shard.left = CHUNK;
            }
            let cut = shard.chunk;
            // SAFETY: `left >= block`, so the cut stays inside the chunk.
            shard.chunk = unsafe { cut.add(block) };
            shard.left -= block;
            cut
        })
    }

    /// # Safety
    /// `ptr` came from `take` with this class and nobody uses it any more.
    unsafe fn give(&self, ptr: *mut u8, class: usize, block: usize) {
        let freed: *mut Free = ptr.cast();
        self.shards[my_shard()].0.with(|shard| {
            let bin = &mut shard.bins[class];
            if bin.len == batch_len(block) {
                let batch = std::mem::replace(&mut bin.full, bin.active);
                bin.active = null_mut();
                bin.len = 0;
                if !batch.is_null() {
                    // SAFETY: `batch` is a full list that only this shard had.
                    self.depot[class].with(|first| unsafe {
                        (*batch).next_batch = *first;
                        *first = batch;
                    });
                }
            }
            // SAFETY: every block has room for `Free` and is aligned to 16.
            unsafe { freed.write(Free { next: bin.active, next_batch: null_mut() }) };
            bin.active = freed;
            bin.len += 1;
        });
    }
}

// SAFETY: the route of a block depends only on its layout, which the caller
// repeats when it frees; blocks are at least as large and aligned as asked.
unsafe impl GlobalAlloc for ShardedAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !is_small(&layout) {
            return unsafe { System.alloc(layout) };
        }
        let (class, block) = class_of(layout.size());
        self.take(class, block)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !is_small(&layout) {
            return unsafe { System.alloc_zeroed(layout) };
        }
        let ptr = unsafe { self.alloc(layout) };
        if !ptr.is_null() {
            unsafe { ptr.write_bytes(0, layout.size()) };
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if !is_small(&layout) {
            return unsafe { System.dealloc(ptr, layout) };
        }
        let (class, block) = class_of(layout.size());
        unsafe { self.give(ptr, class, block) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new = unsafe { Layout::from_size_align_unchecked(new_size, layout.align()) };
        match (is_small(&layout), is_small(&new)) {
            (false, false) => return unsafe { System.realloc(ptr, layout, new_size) },
            (true, true) if class_of(layout.size()) == class_of(new_size) => return ptr,
            _ => {}
        }
        let moved = unsafe { self.alloc(new) };
        if !moved.is_null() {
            unsafe {
                moved.copy_from_nonoverlapping(ptr, layout.size().min(new_size));
                self.dealloc(ptr, layout);
            }
        }
        moved
    }
}

/// The same memory behind C's interface, for the parser: tree-sitter asks for a
/// block per syntax node and would otherwise stay on musl's lock. C frees
/// without saying the size, so each block carries it in front.
pub(crate) mod c_interface {
    use super::{ShardedAlloc, MAX_ALIGN};
    use std::alloc::{GlobalAlloc, Layout};
    use std::ffi::c_void;
    use std::io::Write as _;

    static BLOCKS: ShardedAlloc = ShardedAlloc::new();
    const HEADER: usize = MAX_ALIGN;

    fn layout(size: usize) -> Option<Layout> {
        Layout::from_size_align(size.checked_add(HEADER)?, MAX_ALIGN).ok()
    }

    /// The parser does not check for a null block: it must end here, as it does
    /// with tree-sitter's own functions.
    fn out_of_memory() -> ! {
        let _ = writeln!(std::io::stderr(), "mcview: out of memory while parsing");
        std::process::abort()
    }

    /// # Safety
    /// `block` is null or has room for `layout`, which includes the header.
    unsafe fn sized(block: *mut u8, layout: Layout) -> *mut c_void {
        if block.is_null() {
            out_of_memory();
        }
        unsafe {
            block.cast::<usize>().write(layout.size());
            block.add(HEADER).cast()
        }
    }

    /// # Safety
    /// `ptr` came from this module and is still in use.
    unsafe fn whole(ptr: *mut c_void) -> (*mut u8, Layout) {
        unsafe {
            let block = ptr.cast::<u8>().sub(HEADER);
            (block, Layout::from_size_align_unchecked(block.cast::<usize>().read(), MAX_ALIGN))
        }
    }

    pub(crate) unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
        let l = layout(size).unwrap_or_else(|| out_of_memory());
        unsafe { sized(BLOCKS.alloc(l), l) }
    }

    pub(crate) unsafe extern "C" fn calloc(count: usize, size: usize) -> *mut c_void {
        let l = count.checked_mul(size).and_then(layout).unwrap_or_else(|| out_of_memory());
        unsafe { sized(BLOCKS.alloc_zeroed(l), l) }
    }

    pub(crate) unsafe extern "C" fn realloc(ptr: *mut c_void, size: usize) -> *mut c_void {
        if ptr.is_null() {
            return unsafe { malloc(size) };
        }
        let new = layout(size).unwrap_or_else(|| out_of_memory());
        unsafe {
            let (block, old) = whole(ptr);
            sized(BLOCKS.realloc(block, old, new.size()), new)
        }
    }

    pub(crate) unsafe extern "C" fn free(ptr: *mut c_void) {
        if !ptr.is_null() {
            unsafe {
                let (block, layout) = whole(ptr);
                BLOCKS.dealloc(block, layout);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(size: usize) -> Layout {
        Layout::from_size_align(size, 8).unwrap()
    }

    #[test]
    fn every_small_size_fits_its_class_with_little_waste() {
        let mut before = (0, 16);
        for size in 1..=MAX_SMALL {
            let (class, block) = class_of(size);
            assert!(class < CLASSES && block >= size && block % 16 == 0, "{size}: {class} {block}");
            assert!(block < size + 16 || block * 4 <= size * 5 + 4, "{size} wastes too much: {block}");
            assert!((class, block) == before || (class == before.0 + 1 && block > before.1), "{size}");
            before = (class, block);
        }
        assert_eq!(before, (CLASSES - 1, MAX_SMALL));
    }

    /// Threads allocate, grow, and free blocks of other threads; each block
    /// keeps the bytes its owner wrote.
    #[test]
    fn blocks_never_overlap_across_threads() {
        static ALLOC: ShardedAlloc = ShardedAlloc::new();
        type Block = (usize, usize, u8);
        let shared: std::sync::Mutex<Vec<Block>> = std::sync::Mutex::new(Vec::new());
        let check = |(ptr, size, mark): Block| {
            let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, size) };
            assert!(bytes.iter().all(|b| *b == mark), "a block of {size} bytes was overwritten");
        };
        std::thread::scope(|s| {
            for t in 0..8u64 {
                let (shared, check) = (&shared, &check);
                s.spawn(move || {
                    let mut seed = t + 1;
                    for i in 0..20_000u64 {
                        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        let size = 1 + (seed >> 40) as usize % if i % 50 == 0 { 80_000 } else { 700 };
                        let mark = (seed >> 33) as u8;
                        let mut ptr = unsafe { ALLOC.alloc(layout(size)) };
                        assert!(!ptr.is_null() && (ptr as usize).is_multiple_of(8));
                        unsafe { ptr.write_bytes(mark, size) };
                        let mut len = size;
                        if i % 3 == 0 {
                            len = 1 + size * 2 / (1 + i as usize % 4);
                            ptr = unsafe { ALLOC.realloc(ptr, layout(size), len) };
                            check((ptr as usize, size.min(len), mark));
                            unsafe { ptr.write_bytes(mark, len) };
                        }
                        let other = {
                            let mut blocks = shared.lock().unwrap();
                            blocks.push((ptr as usize, len, mark));
                            let at = (seed >> 20) as usize % blocks.len();
                            (blocks.len() > 500).then(|| blocks.swap_remove(at))
                        };
                        if let Some(block) = other {
                            check(block);
                            unsafe { ALLOC.dealloc(block.0 as *mut u8, layout(block.1)) };
                        }
                    }
                });
            }
        });
        for block in shared.into_inner().unwrap() {
            check(block);
            unsafe { ALLOC.dealloc(block.0 as *mut u8, layout(block.1)) };
        }
    }

    /// The server answers many queries: new threads allocate what another one
    /// frees. The memory must be reused, not grow with each round.
    #[test]
    fn memory_freed_by_another_thread_is_reused() {
        static ALLOC: ShardedAlloc = ShardedAlloc::new();
        let round = || {
            let blocks: Vec<usize> = std::thread::scope(|s| {
                let threads: Vec<_> = (0..4)
                    .map(|_| s.spawn(|| (0..20_000).map(|_| unsafe { ALLOC.alloc(layout(100)) } as usize).collect::<Vec<_>>()))
                    .collect();
                threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
            });
            for ptr in blocks {
                unsafe { ALLOC.dealloc(ptr as *mut u8, layout(100)) };
            }
            ALLOC.chunks.load(Ordering::Relaxed)
        };
        // Each new thread opens a shard until all are in use. Half the rounds
        // go over every shard six times; the other half must add nothing.
        let seen: Vec<usize> = (0..SHARDS * 3).map(|_| round()).collect();
        assert_eq!(seen[seen.len() / 2], seen[seen.len() - 1], "still growing: {seen:?}");
    }

    #[test]
    fn zeroed_memory_is_zero_after_reuse() {
        static ALLOC: ShardedAlloc = ShardedAlloc::new();
        for size in [1, 16, 100, 5_000, 40_000] {
            unsafe {
                let dirty = ALLOC.alloc(layout(size));
                dirty.write_bytes(0xAB, size);
                ALLOC.dealloc(dirty, layout(size));
                let clean = ALLOC.alloc_zeroed(layout(size));
                assert!(std::slice::from_raw_parts(clean, size).iter().all(|b| *b == 0), "{size}");
                ALLOC.dealloc(clean, layout(size));
            }
        }
    }

    #[test]
    fn c_interface_keeps_contents() {
        use c_interface::{calloc, free, malloc, realloc};
        unsafe {
            free(std::ptr::null_mut());
            for size in [0, 1, 40, 3_000, 32_760, 100_000] {
                let ptr = malloc(size).cast::<u8>();
                assert!(!ptr.is_null() && (ptr as usize).is_multiple_of(MAX_ALIGN), "{size}");
                ptr.write_bytes(7, size);
                let grown = realloc(ptr.cast(), size * 2 + 50).cast::<u8>();
                let kept = std::slice::from_raw_parts(grown, size);
                assert!(kept.iter().all(|b| *b == 7), "{size}");
                grown.write_bytes(7, size * 2 + 50);
                free(grown.cast());
                let clean = calloc(size * 2 + 50, 1).cast::<u8>();
                assert!(std::slice::from_raw_parts(clean, size * 2 + 50).iter().all(|b| *b == 0), "{size}");
                let small = realloc(clean.cast(), 1).cast::<u8>();
                assert_eq!(*small, 0);
                free(small.cast());
            }
            let first = realloc(std::ptr::null_mut(), 10);
            assert!(!first.is_null());
            free(first);
        }
    }

    /// Each request runs in a process of its own, because it must end it.
    #[test]
    fn the_parser_stops_with_a_message_when_memory_runs_out() {
        use c_interface::{calloc, malloc, realloc};
        const CASE: &str = "MCVIEW_TEST_OUT_OF_MEMORY";
        // The first two are valid sizes that no system has; the others overflow.
        let huge = isize::MAX as usize - 64;
        if let Ok(case) = std::env::var(CASE) {
            let got = unsafe {
                match case.as_str() {
                    "malloc" => malloc(huge),
                    "realloc" => realloc(malloc(10), huge),
                    "malloc overflow" => malloc(usize::MAX - 3),
                    "calloc overflow" => calloc(usize::MAX, 2),
                    _ => realloc(malloc(10), usize::MAX - 3),
                }
            };
            println!("went on with {got:?}");
            return;
        }
        for case in ["malloc", "realloc", "malloc overflow", "calloc overflow", "realloc overflow"] {
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "--nocapture", "sharded_alloc::tests::the_parser_stops_with_a_message_when_memory_runs_out"])
                .env(CASE, case)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success() && said.contains("out of memory while parsing"), "{case}: {:?} {said}", out.status);
        }
    }

    #[test]
    fn large_alignments_are_respected() {
        static ALLOC: ShardedAlloc = ShardedAlloc::new();
        for align in [32, 64, 4096] {
            let asked = Layout::from_size_align(100, align).unwrap();
            let blocks: Vec<*mut u8> = (0..50).map(|_| unsafe { ALLOC.alloc(asked) }).collect();
            for ptr in blocks {
                assert!(!ptr.is_null() && (ptr as usize).is_multiple_of(align), "{align}: {ptr:?}");
                unsafe { ALLOC.dealloc(ptr, asked) };
            }
        }
    }

    #[test]
    fn a_block_that_moves_frees_its_old_place() {
        static ALLOC: ShardedAlloc = ShardedAlloc::new();
        for _ in 0..50_000 {
            unsafe {
                let ptr = ALLOC.alloc(layout(100));
                ALLOC.dealloc(ALLOC.realloc(ptr, layout(100), 1_000), layout(1_000));
            }
        }
        assert_eq!(ALLOC.chunks.load(Ordering::Relaxed), 1);
    }

    /// Every list has the length the allocator believes: a batch that is too
    /// long would hoard memory, one that is too short would hand out null.
    #[test]
    fn lists_have_the_length_they_declare() {
        let alloc = ShardedAlloc::new();
        let count = |mut at: *mut Free| {
            let mut n = 0;
            while !at.is_null() {
                n += 1;
                at = unsafe { (*at).next };
            }
            n
        };
        let (class, block) = class_of(5_000);
        let mut used = Vec::new();
        let mut moved_to_depot = 0;
        for (take, give) in [(100, 90), (5, 15), (70, 30), (40, 75), (3, 0), (20, 28)] {
            used.extend((0..take).map(|_| unsafe { alloc.alloc(layout(5_000)) }));
            for ptr in used.drain(..give) {
                unsafe { alloc.dealloc(ptr, layout(5_000)) };
            }
            alloc.shards[my_shard()].0.with(|shard| {
                let bin = &shard.bins[class];
                assert_eq!(count(bin.active), bin.len, "after {take} and {give}");
                assert!(bin.full.is_null() || count(bin.full) == batch_len(block));
            });
            alloc.depot[class].with(|first| {
                let mut batch = *first;
                while !batch.is_null() {
                    assert_eq!(count(batch), batch_len(block));
                    moved_to_depot += 1;
                    batch = unsafe { (*batch).next_batch };
                }
            });
        }
        assert!(moved_to_depot > 0 && used.is_empty());
    }
}
