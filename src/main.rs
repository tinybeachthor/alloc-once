//! Example: using a `bumpalo::Bump` arena to allocate several *different* types,
//! use them, mutate them, and then free everything at once.
//!
//! Key ideas demonstrated:
//!   * One arena backs allocations of many unrelated types.
//!   * `alloc` returns a `&mut T`, so allocated values are mutable in place.
//!   * `reset()` is the "dealloc": it reclaims every allocation in one shot.
//!   * Bump-allocated values never have their `Drop` run, so for owning types
//!     we use `bumpalo::boxed::Box`, which *does* drop on `reset`/arena drop.

use bumpalo::collections::{String as BumpString, Vec as BumpVec};
use bumpalo::Bump;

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

/// A type that owns a heap resource, to show `Drop` behavior in the arena.
struct Resource {
    name: &'static str,
}

impl Drop for Resource {
    fn drop(&mut self) {
        println!("  Resource({}) dropped", self.name);
    }
}

fn main() {
    // A single arena that will back many different types.
    let mut arena = Bump::new();

    // --- Round 1: allocate a bunch of different types ------------------------
    run_round(&arena);

    // `reset()` frees every allocation made above in one operation. It keeps the
    // underlying capacity around so the next round reuses the same memory.
    //
    // NOTE: `reset` needs `&mut`, which is why nothing borrowed from the arena
    // may still be alive here — the borrow checker enforces exactly that.
    arena.reset();
    println!("\n-- arena reset: all of round 1 freed at once --\n");

    // --- Round 2: reuse the same arena memory --------------------------------
    run_round(&arena);

    // When `arena` goes out of scope its backing chunks are returned to the
    // system allocator. (Plain `alloc`'d values still won't have Drop run;
    // only `bumpalo::boxed::Box` values do — see `Resource` below.)
}

/// Allocate several different types in `arena`, use and mutate them, then let
/// the caller reset/drop the arena to reclaim it all.
fn run_round(arena: &Bump) {
    // 1) A single primitive value -> &mut i32
    let counter: &mut i32 = arena.alloc(0);

    // 2) A custom struct -> &mut Particle
    let particle: &mut Particle = arena.alloc(Particle {
        x: 0.0,
        y: 0.0,
        vx: 1.5,
        vy: -0.5,
    });

    // 3) A copied slice living in the arena -> &mut [u8]
    let bytes: &mut [u8] = arena.alloc_slice_copy(&[10, 20, 30, 40]);

    // 4) A growable Vec whose backing store is in the arena.
    let mut nums: BumpVec<u32> = BumpVec::new_in(arena);

    // 5) A growable String whose backing store is in the arena.
    let mut label: BumpString = BumpString::new_in(arena);

    // 6) An owning type wrapped in bumpalo's Box so its Drop runs on reset.
    let resource = bumpalo::boxed::Box::new_in(Resource { name: "db-conn" }, arena);

    // --- use + mutate everything ---------------------------------------------
    *counter += 42;

    for _ in 0..3 {
        particle.step(0.1);
        *counter += 1;
    }

    bytes[0] = 99; // mutate the arena-backed slice in place

    nums.extend([1, 2, 3, 4, 5]);
    nums.push(6);
    nums.iter_mut().for_each(|n| *n *= 10);

    label.push_str("particle-");
    label.push_str(resource.name);

    // --- observe results -----------------------------------------------------
    println!("counter  = {}", counter);
    println!("particle = {:?}", particle);
    println!("bytes    = {:?}", bytes);
    println!("nums     = {:?}", nums.as_slice());
    println!("label    = {:?}", label.as_str());
    println!("allocated_bytes so far = {}", arena.allocated_bytes());
    // `resource` is dropped here (end of scope) because it's a bumpalo Box.
}
