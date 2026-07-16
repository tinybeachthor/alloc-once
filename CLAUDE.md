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
brings each value into scope as a named `&mut` into that allocation. bumpalo is an implementation
detail that callers never see.

The macro takes `;`-separated `name = value` fields (trailing `;` optional) and expands to
**statements**, not an expression — invoke it in statement position, don't assign its result:

```rust
alloc_once!(
    n = 1i32;
    bytes = [10u8, 20, 30];
    s = "hello";
);
*n += 41;      // n:     &mut i32
bytes[0] = 99; // bytes: &mut [u8; 3]
```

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

`alloc_once!(a = va; b = vb; c = vc;)` expands (in `alloc-once-macros/src/lib.rs`) to two
statements:
1. `let mut GUARD = { ... };` — a block that builds the tuple `(va, vb, vc)` (the trailing comma
   makes a single value a 1-tuple `(v,)`), sizes the arena with
   `Bump::with_capacity(size_of_val(&tuple))` (exact bytes, one chunk), allocates the tuple, and
   hands the arena + pointer to `AllocOnce::__from_parts`;
2. `let (a, b, c) = &mut *GUARD;` — destructures the guard's tuple, binding each user-supplied
   name to a `&mut` of the corresponding field (match ergonomics + disjoint borrows).

`GUARD` is a hidden binding that lands in the caller's scope, so its identifier is created with a
**`mixed_site` span** (`Ident::new("__alloc_once_guard", Span::mixed_site())`) — the two references
resolve to each other under the macro's own hygiene, but caller code can neither see nor collide
with it (even a caller variable literally named `__alloc_once_guard`). The field names, in
contrast, come straight from the input tokens and keep their call-site spans, so they land as
ordinary caller-visible bindings.

The expansion uses **absolute paths** (`::alloc_once::__private::Bump`, `::alloc_once::AllocOnce`)
so it resolves in downstream crates. That absolute path does *not* resolve inside `alloc-once`
itself, which is why `alloc-once/src/lib.rs` has `extern crate self as alloc_once;` — required for
the crate's own doctests/unit tests to use the macro. Keep it.

Because the macro emits statements, callers control the arena's lifetime with an enclosing `{ }`
block: the hidden guard drops at the block's end, running destructors and freeing the arena.

### `AllocOnce<T>` guard invariants (`alloc-once/src/lib.rs`)

The guard holds a `bumpalo::Bump` plus a `*mut T` into one of its heap chunks. Soundness rests on:
- A `Bump`'s chunks live on the heap; moving the `Bump` value into the guard does **not** move the
  chunk memory, so the raw pointer stays valid for the guard's life. The guard never calls `reset`.
- Field order matters: `ptr` is declared before `arena` and `Drop` runs `drop_in_place(ptr)` in its
  body, so the value's destructor runs *before* `arena` (dropped after the body) frees the chunk.
- This is the deliberate difference from a raw `Bump::alloc`, whose values are never dropped.

The guard exposes the value via `Deref`/`DerefMut`; the macro's second statement uses that
(`&mut *guard`) to hand out one independent `&mut` per field. `AllocOnce<T>` is public because it
appears in the expansion, but callers never name it — `__from_parts` and `__private` are
`#[doc(hidden)]` plumbing for the macro only, not public API.
