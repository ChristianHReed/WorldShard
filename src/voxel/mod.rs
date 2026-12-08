//! The voxel engine, ported to Rust from the TypeScript voxel engine v0.1.0 (MIT, see `LICENSE` here).
//!
//! - [`core`]: box voxels (`voxelcore.ts`). Any triangle mesh, or a grid of cells, becomes a few long boxes of
//!   whole cubes; only faces open to the air are meshed; damage carves blocks out and throws them as debris.
//! - [`shell`]: smooth look, voxel logic (`shellcore.ts`). A thing draws as its own smooth triangles until it
//!   is hurt, then breaks into voxel-sized pieces with flat cut faces; whatever is no longer joined to the
//!   ground falls whole and shatters where it lands.
//!
//! Both know nothing about rendering: they take and give flat triangle lists (7 floats a vertex: x, y, z, r, g,
//! b, a). The game turns those into Bevy meshes. The port keeps the original's loops, order and JavaScript
//! number rules (rounding half up, `Math.hypot`), and its tests compare it with the JS engine's own output.

pub mod core;
pub mod shell;
pub mod water;

use std::collections::HashMap;
use std::hash::Hash;

/// JavaScript's `Math.round`: the nearest whole number, halves going up (toward +infinity).
pub fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 {
        f + 1.0
    } else {
        f
    }
}

/// JavaScript's `Math.hypot` of three numbers, the way V8 works it out (scaled by the largest, Kahan sum), so
/// sample counts come out the same as in the browser.
pub fn js_hypot3(a: f64, b: f64, c: f64) -> f64 {
    js_hypot(&[a, b, c])
}

/// JavaScript's `Math.hypot` of two numbers (see [`js_hypot3`]).
pub fn js_hypot2(a: f64, b: f64) -> f64 {
    js_hypot(&[a, b])
}

fn js_hypot(v: &[f64]) -> f64 {
    let mut max = 0.0f64;
    let mut nan = false;
    for &x in v {
        let a = x.abs();
        if a.is_infinite() {
            return f64::INFINITY;
        }
        if a.is_nan() {
            nan = true;
        }
        if a > max {
            max = a;
        }
    }
    if nan {
        return f64::NAN;
    }
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut comp) = (0.0f64, 0.0f64);
    for &x in v {
        let n = x.abs() / max;
        let summand = n * n - comp;
        let pre = sum + summand;
        comp = (pre - sum) - summand;
        sum = pre;
    }
    sum.sqrt() * max
}

/// A map that keeps keys in the order they were first added, like a JavaScript `Map` (setting an existing key
/// keeps its place; a removed key that comes back goes to the end). The engine's output order depends on it.
#[derive(Clone, Debug)]
pub struct OrderedMap<K, V> {
    entries: Vec<Option<(K, V)>>,
    index: HashMap<K, usize>,
}

impl<K: Hash + Eq + Copy, V> Default for OrderedMap<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Hash + Eq + Copy, V> OrderedMap<K, V> {
    pub fn new() -> Self {
        OrderedMap { entries: Vec::new(), index: HashMap::new() }
    }
    pub fn len(&self) -> usize {
        self.index.len()
    }
    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }
    pub fn contains_key(&self, k: &K) -> bool {
        self.index.contains_key(k)
    }
    pub fn get(&self, k: &K) -> Option<&V> {
        self.index.get(k).and_then(|&i| self.entries[i].as_ref().map(|e| &e.1))
    }
    pub fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        match self.index.get(k) {
            Some(&i) => self.entries[i].as_mut().map(|e| &mut e.1),
            None => None,
        }
    }
    /// Set a value; an existing key keeps its place. Returns true when the key is new.
    pub fn insert(&mut self, k: K, v: V) -> bool {
        if let Some(&i) = self.index.get(&k) {
            self.entries[i] = Some((k, v));
            false
        } else {
            self.index.insert(k, self.entries.len());
            self.entries.push(Some((k, v)));
            true
        }
    }
    pub fn get_or_insert_with(&mut self, k: K, f: impl FnOnce() -> V) -> &mut V {
        let i = match self.index.get(&k) {
            Some(&i) => i,
            None => {
                let i = self.entries.len();
                self.index.insert(k, i);
                self.entries.push(Some((k, f())));
                i
            }
        };
        &mut self.entries[i].as_mut().expect("live entry").1
    }
    pub fn remove(&mut self, k: &K) -> Option<V> {
        let i = self.index.remove(k)?;
        let v = self.entries[i].take().map(|e| e.1);
        if self.entries.len() > 64 && self.index.len() * 2 < self.entries.len() {
            self.compact();
        }
        v
    }
    fn compact(&mut self) {
        let old = std::mem::take(&mut self.entries);
        self.index.clear();
        for e in old.into_iter().flatten() {
            self.index.insert(e.0, self.entries.len());
            self.entries.push(Some(e));
        }
    }
    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.entries.iter().flatten().map(|e| (&e.0, &e.1))
    }
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.entries.iter().flatten().map(|e| &e.0)
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.entries.iter().flatten().map(|e| &e.1)
    }
}

/// A set that keeps the order keys were added in, like a JavaScript `Set`.
#[derive(Clone, Debug)]
pub struct OrderedSet<K> {
    map: OrderedMap<K, ()>,
}

impl<K: Hash + Eq + Copy> Default for OrderedSet<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Hash + Eq + Copy> OrderedSet<K> {
    pub fn new() -> Self {
        OrderedSet { map: OrderedMap::new() }
    }
    /// Add a key; true when it wasn't there yet.
    pub fn insert(&mut self, k: K) -> bool {
        if self.map.contains_key(&k) {
            return false;
        }
        self.map.insert(k, ())
    }
    pub fn contains(&self, k: &K) -> bool {
        self.map.contains_key(k)
    }
    pub fn remove(&mut self, k: &K) -> bool {
        self.map.remove(k).is_some()
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    pub fn clear(&mut self) {
        self.map.clear();
    }
    pub fn iter(&self) -> impl Iterator<Item = &K> {
        self.map.keys()
    }
}

/// A small random-number source (xorshift64*), standing in for JavaScript's `Math.random` where the engine
/// throws pieces about. Seeded, so tests repeat.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    /// 0 <= x < 1
    pub fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
    /// a <= x < b
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + self.next() * (b - a)
    }
}

#[cfg(test)]
mod tests;
