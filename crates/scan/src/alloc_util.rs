//! Allocator-parameterized hot-path buffers built on the stabilized Rust 1.101
//! `std::alloc::Allocator` API alongside reusable thread-local `bumpalo::Bump` arenas.
//!
//! Note: `bumpalo 3.19`'s `allocator_api` feature enables `#![feature(allocator_api)]`
//! (rejected on stable `rustc 1.101`), so we pair `std::alloc::Allocator` generics with
//! zero-unsafe `bumpalo::collections` (`BumpVec` / `BumpString`) backed by a per-thread arena.

use std::alloc::{Allocator, Global};
use std::cell::RefCell;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

pub use bumpalo::Bump;
pub use bumpalo::collections::{String as BumpString, Vec as BumpVec};

/// Average bytes-per-line heuristic for pre-sizing line-offset tables without over-allocating.
const AVG_BYTES_PER_LINE: usize = 40;

/// Initial capacity reserved per Rayon worker thread's reusable scratch arena.
const DEFAULT_ARENA_CAPACITY: usize = 64 * 1024;

/// Maximum arena allocation retained across files on a worker thread before shrinking back.
const MAX_RETAINED_ARENA_BYTES: usize = 1024 * 1024;

thread_local! {
    static SCAN_ARENA: RefCell<Bump> = RefCell::new(Bump::with_capacity(DEFAULT_ARENA_CAPACITY));
}

struct ArenaResetGuard<'a> {
    bump: &'a mut Bump,
}

impl Drop for ArenaResetGuard<'_> {
    fn drop(&mut self) {
        if self.bump.allocated_bytes() > MAX_RETAINED_ARENA_BYTES {
            *self.bump = Bump::with_capacity(DEFAULT_ARENA_CAPACITY);
        } else {
            self.bump.reset();
        }
    }
}

/// Runs `f` with a reusable per-thread `bumpalo::Bump` arena and resets it cleanly on exit.
///
/// Re-entrant calls on the same thread transparently fall back to a fresh temporary arena
/// rather than panicking on `RefCell` borrow conflicts.
pub fn with_scan_arena<R>(f: impl FnOnce(&Bump) -> R) -> R {
    SCAN_ARENA.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            let reset_guard = ArenaResetGuard { bump: &mut guard };
            f(reset_guard.bump)
        } else {
            let fallback = Bump::new();
            f(&fallback)
        }
    })
}

/// Byte-offset index mapping UTF-8 byte offsets to 1-based line numbers,
/// parameterized over any `std::alloc::Allocator` (defaulting to `Global`).
#[derive(Debug)]
pub struct LineIndex<A: Allocator = Global> {
    starts: Vec<usize, A>,
}

impl LineIndex<Global> {
    /// Builds a `LineIndex` backed by the global allocator.
    #[must_use]
    pub fn new(raw: &str) -> Self {
        Self::new_in(raw, Global)
    }
}

impl<A: Allocator> LineIndex<A> {
    /// Builds a `LineIndex` backed by a caller-supplied `std::alloc::Allocator`.
    #[must_use]
    pub fn new_in(raw: &str, alloc: A) -> Self {
        let est_lines = (raw.len() / AVG_BYTES_PER_LINE).saturating_add(16);
        let mut starts = Vec::with_capacity_in(est_lines, alloc);
        starts.push(0);
        for idx in memchr::memchr_iter(b'\n', raw.as_bytes()) {
            starts.push(idx + 1);
        }
        Self { starts }
    }

    /// Returns the 1-based line number containing `byte_offset`.
    #[must_use]
    pub fn line_of(&self, byte_offset: usize) -> usize {
        self.starts.partition_point(|&s| s <= byte_offset).max(1)
    }

    /// Returns the number of indexed line starts.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }
}

/// Arena-backed byte-offset index mapping UTF-8 byte offsets to 1-based line numbers.
#[derive(Debug)]
pub struct BumpLineIndex<'bump> {
    starts: BumpVec<'bump, usize>,
}

impl<'bump> BumpLineIndex<'bump> {
    /// Builds a `BumpLineIndex` inside `bump`, avoiding global heap allocations per file.
    #[must_use]
    pub fn new_in(raw: &str, bump: &'bump Bump) -> Self {
        let est_lines = (raw.len() / AVG_BYTES_PER_LINE).saturating_add(16);
        let mut starts = BumpVec::with_capacity_in(est_lines, bump);
        starts.push(0);
        for idx in memchr::memchr_iter(b'\n', raw.as_bytes()) {
            starts.push(idx + 1);
        }
        Self { starts }
    }

    /// Returns the 1-based line number containing `byte_offset`.
    #[must_use]
    pub fn line_of(&self, byte_offset: usize) -> usize {
        self.starts.partition_point(|&s| s <= byte_offset).max(1)
    }

    /// Returns the number of indexed line starts.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }
}

/// Splits `raw` into line slices stored in a pre-sized `Vec` backed by `alloc`.
#[must_use]
pub fn collect_lines_in<A: Allocator>(raw: &str, alloc: A) -> Vec<&str, A> {
    let est_lines = (raw.len() / AVG_BYTES_PER_LINE).saturating_add(16);
    let mut lines = Vec::with_capacity_in(est_lines, alloc);
    lines.extend(raw.lines());
    lines
}

/// Splits `raw` into line slices stored in a pre-sized `BumpVec` inside `bump`.
#[must_use]
pub fn collect_lines_in_bump<'src, 'bump>(
    raw: &'src str,
    bump: &'bump Bump,
) -> BumpVec<'bump, &'src str> {
    let est_lines = (raw.len() / AVG_BYTES_PER_LINE).saturating_add(16);
    let mut lines = BumpVec::with_capacity_in(est_lines, bump);
    lines.extend(raw.lines());
    lines
}

/// Reads up to `cap` bytes from `path` into a pre-sized `Vec<u8, A>` allocated via `alloc`.
///
/// Returns `None` if the file cannot be opened/read or exceeds `cap` bytes.
#[must_use]
pub fn read_bounded_bytes_in<A: Allocator>(
    path: &Path,
    cap: usize,
    alloc: A,
) -> Option<Vec<u8, A>> {
    read_bounded_into(
        path,
        cap,
        |hint| Vec::with_capacity_in(hint, alloc),
        Vec::extend_from_slice,
        Vec::len,
    )
}

/// Reads up to `cap` bytes from `path` into a pre-sized `BumpVec<u8>` allocated inside `bump`.
///
/// Returns `None` if the file cannot be opened/read or exceeds `cap` bytes.
#[must_use]
pub fn read_bounded_bytes_in_bump<'bump>(
    path: &Path,
    cap: usize,
    bump: &'bump Bump,
) -> Option<BumpVec<'bump, u8>> {
    read_bounded_into(
        path,
        cap,
        |hint| BumpVec::with_capacity_in(hint, bump),
        BumpVec::extend_from_slice,
        BumpVec::len,
    )
}

fn read_bounded_into<B>(
    path: &Path,
    cap: usize,
    init: impl FnOnce(usize) -> B,
    mut extend: impl FnMut(&mut B, &[u8]),
    mut current_len: impl FnMut(&B) -> usize,
) -> Option<B> {
    let mut handle = fs::File::open(path).ok()?;
    let meta = handle.metadata().ok();
    if let Some(ref m) = meta
        && m.is_file()
        && u64::try_from(cap).is_ok_and(|cap_u64| m.len() > cap_u64)
    {
        return None;
    }
    let hinted_len = meta
        .and_then(|m| usize::try_from(m.len()).ok())
        .map_or(0, |len| len.min(cap));
    let mut buf = init(hinted_len);
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let n = match handle.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        if current_len(&buf).saturating_add(n) > cap {
            return None;
        }
        extend(&mut buf, &chunk[..n]);
    }
    Some(buf)
}

#[cfg(test)]
mod tests {
    use std::alloc::System;

    use super::*;

    #[test]
    fn line_index_supports_global_and_system_allocators() {
        let src = "alpha\nbeta\ngamma\n";
        let global_idx = LineIndex::new(src);
        let sys_idx = LineIndex::new_in(src, System);
        assert_eq!(global_idx.line_count(), sys_idx.line_count());
        assert_eq!(global_idx.line_of(0), 1);
        assert_eq!(sys_idx.line_of(6), 2);
        assert_eq!(sys_idx.line_of(11), 3);

        let utf8 = "café\n🚀\nend";
        let utf8_idx = LineIndex::new(utf8);
        assert_eq!(utf8_idx.line_count(), 3);
        assert_eq!(utf8_idx.line_of(0), 1);
        assert_eq!(utf8_idx.line_of("café\n".len()), 2);
        assert_eq!(utf8_idx.line_of("café\n🚀\n".len()), 3);
    }

    #[test]
    fn collect_lines_in_preserves_lines() {
        let lines = collect_lines_in("a\nb\nc", System);
        assert_eq!(lines.as_slice(), &["a", "b", "c"]);
    }

    #[test]
    fn with_scan_arena_resets_and_handles_reentrancy() {
        let src = "alpha\nbeta\ngamma\n";
        let outer = with_scan_arena(|bump| {
            let lines = collect_lines_in_bump(src, bump);
            let idx = BumpLineIndex::new_in(src, bump);
            let inner_count = with_scan_arena(|nested_bump| {
                let nested_lines = collect_lines_in_bump("one\ntwo", nested_bump);
                nested_lines.len()
            });
            (
                lines.len(),
                idx.line_count(),
                idx.line_of(6),
                idx.line_of(11),
                inner_count,
            )
        });
        assert_eq!(outer, (3, 4, 2, 3, 2));

        let reused = with_scan_arena(|bump| {
            let lines = collect_lines_in_bump("x\ny", bump);
            lines.len()
        });
        assert_eq!(reused, 2);
    }
}
