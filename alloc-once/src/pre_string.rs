//! [`PreString`] — a string that reserves its capacity **once** in a bump
//! arena and transparently spills to the heap when it outgrows that capacity.
//!
//! This is a second consumer of the crate's core pattern (see [`AllocOnce`]):
//! it owns a [`bumpalo::Bump`] plus a raw pointer into one of its heap chunks,
//! fills the arena with exactly one allocation (the reserved buffer), and never
//! resets or allocates into the arena again. The difference from `AllocOnce` is
//! that the buffer holds `u8` (which has no destructor), so no manual
//! `drop_in_place` is needed — dropping the `Bump` frees the chunk.
//!
//! ```
//! use alloc_once::PreString;
//!
//! let mut s = PreString::with_capacity(8);
//! s.push_str("hi");
//! assert!(!s.is_spilled()); // still living in the arena
//! assert_eq!(&*s, "hi");
//!
//! s.push_str(" there, world"); // outgrows 8 bytes …
//! assert!(s.is_spilled());     // … so it moved to a heap String
//! assert_eq!(&*s, "hi there, world");
//! ```
//!
//! [`AllocOnce`]: crate::AllocOnce

use core::fmt;
use core::ops::Deref;

use crate::__private::Bump;

/// A growable, UTF-8 string whose capacity is pre-allocated in a bump arena and
/// which spills to a heap [`String`] once that capacity is exceeded.
///
/// Construct one with [`PreString::with_capacity`] (or [`PreString::new`] for an
/// empty, zero-capacity value). Writes go through [`push_str`](Self::push_str)
/// and [`push`](Self::push); reads are available through
/// [`as_str`](Self::as_str) or the [`Deref`] to `str`.
///
/// While the content fits in the reserved capacity no heap allocation happens.
/// The transition to the heap is transparent: once [`is_spilled`](Self::is_spilled)
/// is `true` the value behaves like a plain `String`.
pub struct PreString {
    repr: Repr,
}

enum Repr {
    /// Backed by the pre-allocated bump arena.
    ///
    /// The soundness argument matches [`AllocOnce`](crate::AllocOnce): a
    /// `Bump`'s chunks live on the heap, so moving the `Bump` value (e.g. into
    /// this struct, or when the whole `PreString` is moved into an
    /// [`alloc_once!`](crate::alloc_once) arena) does not move the chunk memory,
    /// and `ptr` stays valid for as long as `arena` lives. The arena is filled
    /// with exactly one allocation — the buffer — and is never reset or
    /// allocated into again, so no earlier allocation can be invalidated.
    Arena {
        // `ptr` points at the start of the reserved buffer inside `arena`.
        // `buf[..len]` is always valid UTF-8 (see the type's invariant).
        ptr: *mut u8,
        cap: usize,
        len: usize,
        // Held to keep the backing chunk alive and free it on drop; the buffer
        // is `[u8]`, so a plain drop of the `Bump` is all the cleanup needed.
        // Never read directly, hence the allow.
        #[allow(dead_code)]
        arena: Bump,
    },
    /// Capacity was exceeded; storage now lives on the heap.
    Heap(String),
}

impl PreString {
    /// Create an empty string with `cap` bytes reserved in a fresh bump arena.
    ///
    /// Pushing content whose total length stays within `cap` never allocates on
    /// the heap; the first write that would exceed `cap` spills to a [`String`].
    ///
    /// ```
    /// use alloc_once::PreString;
    ///
    /// let mut s = PreString::with_capacity(4);
    /// assert_eq!(s.capacity(), 4);
    /// assert!(s.is_empty());
    /// ```
    pub fn with_capacity(cap: usize) -> Self {
        // One exactly-sized chunk. Reserve the whole buffer up front, then take
        // a raw pointer to it and drop the borrow — from here on the arena is
        // only kept alive, never touched again.
        let arena = Bump::with_capacity(cap);
        let ptr = arena.alloc_slice_fill_copy(cap, 0u8).as_mut_ptr();
        Self {
            repr: Repr::Arena {
                ptr,
                cap,
                len: 0,
                arena,
            },
        }
    }

    /// Create an empty string with zero reserved capacity.
    ///
    /// The first non-empty push spills straight to the heap. Prefer
    /// [`with_capacity`](Self::with_capacity) when a useful reservation size is
    /// known.
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// Append a string slice, spilling to the heap if it no longer fits.
    ///
    /// ```
    /// use alloc_once::PreString;
    ///
    /// let mut s = PreString::with_capacity(8);
    /// s.push_str("abc");
    /// s.push_str("def");
    /// assert_eq!(&*s, "abcdef");
    /// assert!(!s.is_spilled());
    /// ```
    pub fn push_str(&mut self, s: &str) {
        if let Repr::Arena {
            ptr, cap, len, ..
        } = &mut self.repr
        {
            if *len + s.len() <= *cap {
                // SAFETY: the destination `ptr[len..len + s.len()]` lies within
                // the reserved buffer (the `len + s.len() <= cap` check), source
                // and destination do not overlap (distinct allocations), and
                // appending a whole `&str` keeps `buf[..len]` valid UTF-8.
                unsafe {
                    core::ptr::copy_nonoverlapping(s.as_ptr(), ptr.add(*len), s.len());
                }
                *len += s.len();
                return;
            }
            // Does not fit: move to the heap, reserving room for what we're about
            // to append as well.
            self.spill(s.len());
        }

        match &mut self.repr {
            Repr::Heap(string) => string.push_str(s),
            // `spill` above guarantees the heap representation once we reach here.
            Repr::Arena { .. } => unreachable!("push_str spills before reaching the heap arm"),
        }
    }

    /// Append a single character, spilling to the heap if it no longer fits.
    pub fn push(&mut self, c: char) {
        let mut buf = [0u8; 4];
        self.push_str(c.encode_utf8(&mut buf));
    }

    /// Move the current contents into a heap [`String`], replacing the arena
    /// representation. `additional` is extra capacity to reserve for a write
    /// that is about to follow. The old `Bump` drops at the end of this method,
    /// freeing its chunk.
    fn spill(&mut self, additional: usize) {
        if matches!(self.repr, Repr::Heap(_)) {
            return;
        }
        let current = self.as_str();
        let mut string = String::with_capacity(current.len() + additional);
        string.push_str(current);
        self.repr = Repr::Heap(string);
    }

    /// Borrow the contents as a string slice.
    pub fn as_str(&self) -> &str {
        match &self.repr {
            // SAFETY: `ptr` points at a buffer of `cap` bytes valid for the
            // arena's life, and `buf[..len]` is maintained as valid UTF-8 by the
            // only writers (`push_str`/`push`).
            Repr::Arena { ptr, len, .. } => unsafe {
                let bytes = core::slice::from_raw_parts(*ptr, *len);
                core::str::from_utf8_unchecked(bytes)
            },
            Repr::Heap(string) => string.as_str(),
        }
    }

    /// The number of bytes currently used.
    pub fn len(&self) -> usize {
        match &self.repr {
            Repr::Arena { len, .. } => *len,
            Repr::Heap(string) => string.len(),
        }
    }

    /// Whether the string is empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The current capacity in bytes: the reserved arena size while arena-backed,
    /// or the heap [`String`]'s capacity once spilled.
    pub fn capacity(&self) -> usize {
        match &self.repr {
            Repr::Arena { cap, .. } => *cap,
            Repr::Heap(string) => string.capacity(),
        }
    }

    /// Whether the string has outgrown its reserved capacity and now lives on
    /// the heap.
    pub fn is_spilled(&self) -> bool {
        matches!(self.repr, Repr::Heap(_))
    }
}

impl Default for PreString {
    fn default() -> Self {
        Self::new()
    }
}

impl Deref for PreString {
    type Target = str;

    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for PreString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for PreString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Show the string contents, not the raw pointer a derived impl would.
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl From<&str> for PreString {
    fn from(s: &str) -> Self {
        // Reserve exactly enough so a converted value fits without spilling.
        let mut out = Self::with_capacity(s.len());
        out.push_str(s);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::PreString;
    use crate::alloc_once;

    #[test]
    fn stays_in_arena_under_capacity() {
        let mut s = PreString::with_capacity(8);
        s.push_str("abc");
        s.push_str("de");
        assert_eq!(&*s, "abcde");
        assert_eq!(s.len(), 5);
        assert_eq!(s.capacity(), 8);
        assert!(!s.is_spilled());
    }

    #[test]
    fn exact_fit_does_not_spill_one_more_byte_does() {
        let mut s = PreString::with_capacity(5);
        s.push_str("hello"); // exactly cap
        assert!(!s.is_spilled());
        assert_eq!(&*s, "hello");
        assert_eq!(s.capacity(), 5);

        s.push_str("!"); // one byte over
        assert!(s.is_spilled());
        assert_eq!(&*s, "hello!");
        assert_eq!(s.len(), 6);
    }

    #[test]
    fn push_char_across_spill_boundary() {
        let mut s = PreString::with_capacity(3);
        s.push('a');
        s.push('b');
        assert!(!s.is_spilled());
        // '€' is 3 bytes: 2 used + 3 > 3, so this spills.
        s.push('€');
        assert!(s.is_spilled());
        assert_eq!(&*s, "ab€");
    }

    #[test]
    fn from_str_fits_exactly() {
        let s = PreString::from("hello world");
        assert!(!s.is_spilled());
        assert_eq!(s.capacity(), "hello world".len());
        assert_eq!(&*s, "hello world");
    }

    #[test]
    fn deref_and_display() {
        let mut s = PreString::with_capacity(16);
        s.push_str("Hello");
        let as_ref: &str = &s;
        assert_eq!(as_ref, "Hello");
        assert_eq!(as_ref.to_uppercase(), "HELLO"); // str methods via Deref
        assert_eq!(format!("{s}"), "Hello");
        assert_eq!(format!("{s:?}"), "\"Hello\"");
    }

    #[test]
    fn works_as_alloc_once_field() {
        // The PreString (with its inner Bump + pointer) is stored in the
        // alloc_once! tuple arena; the pointer survives the move because the
        // chunk lives on the heap. Pushing past capacity spills to the heap.
        alloc_once!(s = PreString::with_capacity(4););
        s.push_str("ab");
        assert!(!s.is_spilled());
        s.push_str("cdef"); // 2 + 4 > 4
        assert!(s.is_spilled());
        assert_eq!(&**s, "abcdef");
    }

    #[test]
    fn zero_capacity_spills_on_first_push() {
        let mut s = PreString::new();
        assert_eq!(s.capacity(), 0);
        assert!(!s.is_spilled());
        s.push_str("x");
        assert!(s.is_spilled());
        assert_eq!(&*s, "x");
    }

    #[test]
    fn empty_arena_string_reads_back() {
        let s = PreString::with_capacity(8);
        assert!(s.is_empty());
        assert_eq!(&*s, "");
        assert!(!s.is_spilled());
    }
}
