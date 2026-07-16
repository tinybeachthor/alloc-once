# alloc-once

Allocate several **named** values of **different types** in a **single** bump allocation. Each name
comes into scope as a `&mut` into that allocation, and the memory is freed (running destructors)
when the scope ends.

```rust
use alloc_once::alloc_once;

// Names, `;`-separated. This brings count, bytes, and label into scope.
alloc_once!(
    count = 7i32;
    bytes = [1u8, 2, 3, 4];
    label = "hello";
);

*count += 100;
bytes[0] = 99;

assert_eq!(*count, 107);
assert_eq!(bytes[0], 99);
assert_eq!(*label, "hello");

// At the end of the enclosing scope the arena is freed, after running each
// value's destructor.
```

No arena to thread through your code, no guard to destructure, no `bumpalo` in your dependency
list — `alloc_once!` hides all of it.

## How it works

`alloc_once!(a = va; b = vb; c = vc;)` packs the values into one tuple `(va, vb, vc)`, creates a
[`bumpalo`](https://docs.rs/bumpalo) arena sized to **exactly** the bytes that tuple needs
(`Bump::with_capacity(size_of_val(&tuple))`), allocates the tuple in a single bump, and expands to
statements that bind each name to a `&mut` field of the tuple.

- **One allocation, exact size.** The tuple layout is fixed at compile time, so the arena reserves
  a single chunk of precisely the needed bytes.
- **Named `&mut` bindings.** The macro is a statement, not an expression: it introduces the names
  directly, borrowing into the arena, so there is no guard to name or destructure.
- **A hidden guard owns the arena.** A hygienic binding you can't see holds the arena for the rest
  of the scope; when it drops it runs each value's destructor and *then* frees the arena — unlike a
  raw `Bump::alloc`, whose values are never dropped. Wrap the call in a `{ }` block to bound that
  lifetime explicitly.
- **bumpalo stays hidden.** You depend only on `alloc-once`; the macro expands to paths inside this
  crate, so your code and `Cargo.toml` never mention bumpalo.

## Layout

Cargo workspace with three crates:

| Crate | Role |
|-------|------|
| `alloc-once` | Facade you depend on: the `AllocOnce<T>` guard + re-export of the macro |
| `alloc-once-macros` | The `alloc_once!` procedural macro (must be its own `proc-macro` crate) |
| `example` | Runnable demo — `cargo run -p example` |

## Try it

```bash
cargo run -p example   # runs the demo
cargo test             # unit tests + doctests
```

## Caveats

- **Exact capacity is a request.** bumpalo may round the underlying chunk up slightly for its own
  bookkeeping; the guarantee is that the bundle fits in the first chunk with no second allocation.
- **Lifetime is the enclosing scope's.** The names borrow from the hidden guard, which lives until
  the end of the scope; use a `{ }` block if you need the memory freed sooner.
- **Statement, not expression.** Invoke `alloc_once!` on its own; you can't write
  `let x = alloc_once!(...)`.

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
