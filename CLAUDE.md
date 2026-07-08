# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```bash
cargo build                       # build all workspace members
cargo run -p example              # run the demo binary
cargo test                        # unit tests + doctests across the workspace
cargo test -p alloc-once          # test just the facade crate (holds all tests)
cargo test -p alloc-once single_value   # run a single test by name
cargo test -p alloc-once --doc    # run only doctests
```

There is no separate lint step configured; treat `cargo build` warnings as errors to fix.

## Architecture

This is a Cargo workspace whose whole purpose is the `alloc_once!` macro: it packs several
(possibly different-typed) values into **one** bump allocation sized to exactly fit them, and
returns a guard that owns the arena. bumpalo is an implementation detail that callers never see.

Three crates, and the split between them is load-bearing:

- **`alloc-once-macros/`** — the `#[proc_macro]` crate. A `proc-macro = true` crate can *only*
  export procedural macros, so it cannot also re-export bumpalo or host the guard type.
- **`alloc-once/`** — the facade lib callers depend on. It re-exports the macro
  (`pub use alloc_once_macros::alloc_once`), defines the `AllocOnce<T>` guard, and re-exports
  `bumpalo::Bump` under a `#[doc(hidden)] pub mod __private`. This is the only reason bumpalo can
  be fully hidden from downstream crates — they depend on `alloc-once` alone.
- **`example/`** — demo binary. It depends *only* on `alloc-once` and never names bumpalo; that
  constraint is the point, so don't add a bumpalo dependency here.

### How the macro expansion fits together

`alloc_once!(a, b, c)` expands (in `alloc-once-macros/src/lib.rs`) to a block that:
1. builds the tuple `(a, b, c)` — the trailing comma makes a single value a 1-tuple `(v,)`;
2. sizes the arena with `Bump::with_capacity(size_of_val(&tuple))` — exact bytes, one chunk;
3. allocates the tuple and hands the arena + pointer to `AllocOnce::__from_parts`.

The expansion uses **absolute paths** (`::alloc_once::__private::Bump`, `::alloc_once::AllocOnce`)
so it resolves in downstream crates. That absolute path does *not* resolve inside `alloc-once`
itself, which is why `alloc-once/src/lib.rs` has `extern crate self as alloc_once;` — required for
the crate's own doctests/unit tests to use the macro. Keep it.

### `AllocOnce<T>` guard invariants (`alloc-once/src/lib.rs`)

The guard holds a `bumpalo::Bump` plus a `*mut T` into one of its heap chunks. Soundness rests on:
- A `Bump`'s chunks live on the heap; moving the `Bump` value into the guard does **not** move the
  chunk memory, so the raw pointer stays valid for the guard's life. The guard never calls `reset`.
- Field order matters: `ptr` is declared before `arena` and `Drop` runs `drop_in_place(ptr)` in its
  body, so the value's destructor runs *before* `arena` (dropped after the body) frees the chunk.
- This is the deliberate difference from a raw `Bump::alloc`, whose values are never dropped.

Access the value via `Deref`/`DerefMut`: `let (a, b, c) = &mut *guard;` yields an independent `&mut`
to each tuple field (match ergonomics + disjoint borrows).

`__from_parts` and `__private` are `#[doc(hidden)]` plumbing for the macro only — not public API.
