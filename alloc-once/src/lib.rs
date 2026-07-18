//! `alloc_once!` — allocate several different-typed values in a single bump
//! allocation and get back a guard that owns the arena.
//!
//! This crate is a thin facade over [`bumpalo`]: it re-exports the [`alloc_once`]
//! procedural macro and provides the [`AllocOnce`] guard the macro expands into.
//! Callers never name bumpalo themselves.
//!
//! Each value is given a name. The macro expands to statements that bring those
//! names into scope as `&mut` references into the arena — no separate
//! destructure, and no guard to name (a hidden binding owns the arena):
//!
//! ```
//! use alloc_once::alloc_once;
//!
//! alloc_once!(
//!     n = 1i32;
//!     bytes = [10u8, 20, 30];
//!     s = "hello";
//! );
//! *n += 41;      // n:     &mut i32
//! bytes[0] = 99; // bytes: &mut [u8; 3]
//! assert_eq!((*n, bytes[0], *s), (42, 99, "hello"));
//! // At the end of the scope the hidden guard drops: it runs the values'
//! // destructors, then frees the arena.
//! ```
//!
//! The same "reserve backing storage once in a bump arena" idea also powers
//! [`PreString`], a growable string that pre-allocates its capacity in an arena
//! and transparently spills to a heap `String` only once it overflows.

// The `alloc_once!` expansion refers to this crate by its absolute path
// (`::alloc_once::...`). That resolves fine in downstream crates, but inside this
// crate itself the name isn't in the extern prelude, so alias the crate to itself
// to make the macro usable in our own doctests and unit tests.
extern crate self as alloc_once;

pub use alloc_once_macros::alloc_once;

mod pre_string;
pub use pre_string::PreString;

/// Implementation details referenced by the [`alloc_once!`] expansion.
///
/// Not part of the public API — do not use directly.
#[doc(hidden)]
pub mod __private {
    pub use bumpalo::Bump;
}

/// Owns a bump arena and the single value allocated inside it.
///
/// The value is the tuple the [`alloc_once!`] macro builds from the named
/// fields; the macro keeps the guard under a hidden binding and hands out a
/// `&mut` to each field. Access the value through `Deref`/`DerefMut` (`&*guard`
/// / `&mut *guard`). When the guard is dropped it runs the value's destructor
/// and then frees the arena — unlike a raw `bumpalo::Bump::alloc`, whose values
/// are never dropped.
///
/// Construct one with the [`alloc_once!`] macro rather than by hand.
pub struct AllocOnce<T> {
    // `ptr` points into a heap chunk owned by `arena`. A `Bump`'s chunks live on
    // the heap, so moving the `Bump` value into this struct does not move the
    // chunk memory, and the pointer stays valid for as long as the guard lives.
    //
    // Field order matters: `ptr` is listed first so that, combined with the
    // manual `Drop` below, the value is dropped before `arena` frees its memory.
    ptr: *mut T,
    // Held only to keep the backing memory alive and to free it on drop; never
    // read directly, hence the allow.
    #[allow(dead_code)]
    arena: bumpalo::Bump,
}

impl<T> AllocOnce<T> {
    /// Build a guard from an arena and a pointer to a value allocated inside it.
    ///
    /// # Safety
    ///
    /// `ptr` must point to a valid, initialized `T` that was allocated in
    /// `arena` and is uniquely owned by the returned guard. The [`alloc_once!`]
    /// macro is the only intended caller.
    #[doc(hidden)]
    pub unsafe fn __from_parts(arena: bumpalo::Bump, ptr: *mut T) -> Self {
        Self { ptr, arena }
    }
}

impl<T> core::ops::Deref for AllocOnce<T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: `ptr` is valid for the guard's lifetime and uniquely owned.
        unsafe { &*self.ptr }
    }
}

impl<T> core::ops::DerefMut for AllocOnce<T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: `&mut self` guarantees unique access to the owned value.
        unsafe { &mut *self.ptr }
    }
}

impl<T> Drop for AllocOnce<T> {
    fn drop(&mut self) {
        // SAFETY: the guard is the sole owner of the value, so dropping it here
        // is sound and cannot double-drop. `arena` is dropped right after this
        // body runs, freeing the chunk the value lived in.
        unsafe { core::ptr::drop_in_place(self.ptr) }
    }
}

#[cfg(test)]
mod tests {
    use crate::alloc_once;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn single_value() {
        alloc_once!(only = 1u8;);
        *only += 1;
        assert_eq!(*only, 2);
    }

    #[test]
    fn many_different_types() {
        alloc_once!(
            n = 1i32;
            bytes = [10u8, 20, 30];
            s = "hello";
        );
        *n += 41;
        bytes[0] = 99;
        assert_eq!((*n, bytes[0], *s), (42, 99, "hello"));
    }

    #[test]
    fn hidden_guard_does_not_collide_with_caller() {
        // The macro's guard binding is hygienic: a caller variable that happens
        // to share its internal name is untouched, and stacked invocations keep
        // their earlier borrows alive.
        let __alloc_once_guard = 7u8;
        alloc_once!(a = 1u8;);
        alloc_once!(b = 2u8;);
        *a += 10;
        *b += 20;
        assert_eq!((__alloc_once_guard, *a, *b), (7, 11, 22));
    }

    #[test]
    fn trailing_semicolon_optional() {
        alloc_once!(a = 1u8; b = 2u8);
        assert_eq!((*a, *b), (1, 2));
    }

    #[test]
    fn drops_value_when_guard_drops() {
        // A value whose Drop flips a shared flag, proving the guard runs
        // destructors (a raw bump allocation would not). The hidden guard drops
        // at the end of the block, so open one explicitly to observe it.
        struct Flag(Rc<Cell<bool>>);
        impl Drop for Flag {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }

        let dropped = Rc::new(Cell::new(false));
        {
            alloc_once!(flag = Flag(Rc::clone(&dropped)););
            let _ = &flag;
            assert!(!dropped.get());
        }
        assert!(dropped.get());
    }
}
