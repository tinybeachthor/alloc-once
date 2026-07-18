//! Example: allocate several *different* types in one shot with `alloc_once!`,
//! use and mutate them, then let the guard free everything on drop.
//!
//! Note there is no `bumpalo` import and no arena in sight — `alloc_once!` hides
//! all of that. It packs the named values into a single tuple allocation (size
//! fixed at compile time), brings each name into scope as a `&mut` into that
//! allocation, and keeps the backing arena alive under a hidden guard.

use alloc_once::{alloc_once, PreString};

#[derive(Debug)]
struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
}

impl Particle {
    fn step(&mut self, dt: f32) {
        self.x += self.vx * dt;
        self.y += self.vy * dt;
    }
}

/// A type that owns a resource, to show the guard runs `Drop` on the way out
/// (a raw bump allocation never would).
struct Resource {
    name: &'static str,
}

impl Drop for Resource {
    fn drop(&mut self) {
        println!("  Resource({}) dropped", self.name);
    }
}

fn main() {
    // A scope so we can watch the hidden guard drop at its closing brace.
    {
        // One call, four different types, one underlying allocation. Each name
        // comes into scope as a `&mut` into that allocation — no destructure, and
        // the borrow checker allows it because the fields are disjoint.
        alloc_once!(
            count = 7i32;
            particle = Particle { x: 0.0, y: 0.0, vx: 2.0, vy: 2.0 };
            bytes = [1u8, 2, 3, 4];
            res = Resource { name: "db-conn" };
        );

        // --- use + mutate everything -----------------------------------------
        *count += 100;
        particle.step(0.5);
        bytes.iter_mut().for_each(|b| *b += 10);

        println!("count    = {count}");
        println!("particle = {particle:?}");
        println!("bytes    = {bytes:?}");
        println!("resource = {}", res.name);

        // The whole bundle is one allocation whose size is known at compile time.
        const BUNDLE_SIZE: usize = std::mem::size_of::<(i32, Particle, [u8; 4], Resource)>();
        println!("compile-time bundle size = {BUNDLE_SIZE} bytes");

        // Leaving this scope drops the hidden guard: it runs each value's
        // destructor (see Resource) and then frees the arena — no manual
        // cleanup, no bumpalo in sight.
        println!("-- leaving scope --");
    }
    println!("-- scope left, memory freed --");

    // --- PreString inside alloc_once! ----------------------------------------
    // A PreString is just an owned value, so it drops straight into an
    // alloc_once! bundle: the struct (with its own reserved buffer) is packed
    // into the outer arena, and `label` comes into scope as a `&mut PreString`.
    // Same idea nested twice — reserve once in a bump arena — and still no
    // bumpalo in sight.
    println!();
    {
        alloc_once!(
            label = PreString::with_capacity(16);
        );

        label.push_str("cache:");
        label.push_str("hot");
        println!(
            "label = {label:?} | len {} | cap {} | spilled {}",
            label.len(),
            label.capacity(),
            label.is_spilled(),
        );

        // Push past the reserved 16 bytes: the PreString transparently moves its
        // contents to a heap String, even though it lives inside the outer arena.
        label.push_str("-and-then-some-much-longer-suffix");
        println!(
            "label = {label:?} | len {} | cap {} | spilled {}",
            label.len(),
            label.capacity(),
            label.is_spilled(),
        );
    }
}
