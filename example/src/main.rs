//! Example: allocate several *different* types in one shot with `alloc_once!`,
//! use and mutate them, then let the guard free everything on drop.
//!
//! Note there is no `bumpalo` import and no arena in sight — `alloc_once!` hides
//! all of that. It packs the values into a single tuple allocation (size fixed
//! at compile time) and hands back a guard that owns the backing arena.

use alloc_once::alloc_once;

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
    // One call, four different types, one underlying allocation.
    let mut guard = alloc_once!(
        7i32,
        Particle { x: 0.0, y: 0.0, vx: 2.0, vy: 2.0 },
        [1u8, 2, 3, 4],
        Resource { name: "db-conn" },
    );

    // Deref to the tuple, then destructure into independent &mut references.
    // Match ergonomics makes each binding a `&mut` of the corresponding field,
    // and the borrow checker allows it because the fields are disjoint.
    let (count, particle, bytes, res) = &mut *guard;

    // --- use + mutate everything ---------------------------------------------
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

    // Dropping the guard runs each value's destructor (see Resource) and then
    // frees the arena — no manual cleanup, no bumpalo in sight.
    println!("-- dropping guard --");
    drop(guard);
    println!("-- guard dropped, memory freed --");
}
