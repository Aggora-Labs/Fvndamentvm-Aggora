//! Story 8.1 (D-66 F3, §19; D-74): the Foundation's city permutation, a PRE-GENESIS artifact.
//!
//! ⛔ NOBODY CHOOSES THE SHUFFLE. It is derived by Fisher-Yates from a domain-separated SHA-256 of the
//! frozen roster file's bytes (`Resources/city-zone-roster.csv`, already public and hash-pinned). There is
//! no seed to pick, no system RNG, no clock, no locale. SHA-256 is right here: an offline genesis artifact,
//! not a node hot path (D-61 §4).
//!
//! The method, so Story 7.4 can rebuild it from the record alone:
//! 1. `seed = SHA256(TAG_CITY_PERMUTATION || roster_file_bytes)`.
//! 2. `block(c) = SHA256(TAG_CITY_PERMUTATION || seed || c as u64 big-endian)`, `c = 0, 1, 2, ...`. Its first
//!    8 bytes, big-endian, are the `c`-th `u64` draw of the stream (one draw per block, in order). ONE counter
//!    serves the whole shuffle: it is never reset between swaps, and a rejected draw consumes its `c`.
//! 3. `uniform(m)` (`m >= 1`): take draws until one is `< zone = (u64::MAX / m) * m` (rejection, no modulo bias; `u64::MAX`, i.e. 2^64 - 1, exactly as the code has it),
//!    return `draw % m`.
//! 4. `p = [0, 1, ..., 28413]` (roster row index, 0-based, in file order after the header). For `i` from
//!    `28413` down to `1`: `j = uniform(i + 1)`; swap `p[i], p[j]`.
//! 5. The artifact is `p` as 28,414 little-endian `u16`s (56,828 bytes).

use crate::{CITY_COUNT, TAG_CITY_PERMUTATION};

/// Cities the Foundation pays each month (D-74). Named and defined by `docs/mechanisms.md` §2
/// (`FOUNDATION_SPILL_CITIES`); this is the code's one copy (NFR4). Changing it is a fork.
pub const FOUNDATION_SPILL_CITIES: usize = 300;

// The artifact stores each roster index as a `u16`, and `derive_permutation` builds `0..CITY_COUNT as u16`,
// so `CITY_COUNT` itself must fit (at 65,536 the cast wraps to 0 and the range is empty).
const _: () = assert!(CITY_COUNT <= u16::MAX as usize, "CITY_COUNT must fit in a u16");

/// The artifact length in bytes.
pub const PERMUTATION_BYTES: usize = CITY_COUNT * 2;

// ---- SHA-256 (FIPS 180-4). The library has no runtime dependency (D-60), so it carries its own; a test
// checks it against known answers and `sha256sum -c` checks the artifact. ----

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, b) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (i, x) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

/// The deterministic draw stream (step 2).
struct Stream {
    seed: [u8; 32],
    counter: u64,
}

impl Stream {
    fn new(roster_bytes: &[u8]) -> Self {
        let mut pre = TAG_CITY_PERMUTATION.to_vec();
        pre.extend_from_slice(roster_bytes);
        Stream { seed: sha256(&pre), counter: 0 }
    }

    fn draw(&mut self) -> u64 {
        let mut pre = TAG_CITY_PERMUTATION.to_vec();
        pre.extend_from_slice(&self.seed);
        pre.extend_from_slice(&self.counter.to_be_bytes());
        self.counter += 1;
        let d = sha256(&pre);
        u64::from_be_bytes(d[..8].try_into().unwrap())
    }

    /// Uniform in `0..m`, by rejection (step 3).
    fn uniform(&mut self, m: u64) -> u64 {
        uniform_from(|| self.draw(), m)
    }
}

/// Step 3 over any draw source, so the rejection branch can be tested with scripted draws.
fn uniform_from(mut draw: impl FnMut() -> u64, m: u64) -> u64 {
    assert!(m >= 1, "uniform(0) is undefined");
    let zone = (u64::MAX / m) * m; // largest multiple of m that is <= u64::MAX; draws >= zone are rejected
    loop {
        let d = draw();
        if d < zone {
            return d % m;
        }
    }
}

/// Derives the permutation of `0..CITY_COUNT` from the frozen roster file's exact bytes.
pub fn derive_permutation(roster_bytes: &[u8]) -> Vec<u16> {
    let mut s = Stream::new(roster_bytes);
    let mut p: Vec<u16> = (0..CITY_COUNT as u16).collect();
    for i in (1..CITY_COUNT).rev() {
        let j = s.uniform(i as u64 + 1) as usize;
        p.swap(i, j);
    }
    p
}

/// The artifact bytes (step 5).
pub fn permutation_to_le_bytes(p: &[u16]) -> Vec<u8> {
    p.iter().flat_map(|c| c.to_le_bytes()).collect()
}

/// Parses an artifact; `None` if its length is wrong or it is not a permutation of `0..CITY_COUNT`.
pub fn permutation_from_le_bytes(b: &[u8]) -> Option<Vec<u16>> {
    if b.len() != PERMUTATION_BYTES {
        return None;
    }
    let v: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let mut seen = vec![false; CITY_COUNT];
    for &c in &v {
        // out of range, or a city twice: not a permutation of the roster
        if (c as usize) >= CITY_COUNT || std::mem::replace(&mut seen[c as usize], true) {
            return None;
        }
    }
    Some(v)
}

/// The roster rows the Foundation pays in `epoch`: permutation positions `(epoch * 300 + i) mod 28,414`,
/// `i` in `0..300`, a CIRCULAR walk. ⛔ Always exactly 300 cities, never a short group (D-74): a short group
/// would pay each selected city more and break F4's equal split. Returns roster row indices (the values at
/// those positions). `perm` must be the frozen permutation.
pub fn cities_for_epoch(perm: &[u16], epoch: u64) -> [u16; FOUNDATION_SPILL_CITIES] {
    assert_eq!(perm.len(), CITY_COUNT, "the permutation covers every roster city");
    positions_for_epoch(epoch).map(|q| perm[q])
}

/// The same walk, as permutation positions (what the I/O matrix states).
pub fn positions_for_epoch(epoch: u64) -> [usize; FOUNDATION_SPILL_CITIES] {
    let n = CITY_COUNT as u64;
    let start = ((epoch % n) * FOUNDATION_SPILL_CITIES as u64) % n;
    let mut out = [0usize; FOUNDATION_SPILL_CITIES];
    for (i, o) in out.iter_mut().enumerate() {
        *o = ((start + i as u64) % n) as usize;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::uniform_from;

    #[test]
    fn rejection_branch_skips_draws_at_or_above_the_zone() {
        // m = 3: zone = (u64::MAX / 3) * 3 = u64::MAX (u64::MAX is divisible by 3), so everything below it is kept
        // and u64::MAX itself is rejected.
        let mut calls = 0;
        let v = uniform_from(
            || {
                calls += 1;
                [u64::MAX, u64::MAX, 7][calls - 1]
            },
            3,
        );
        assert_eq!((v, calls), (1, 3));
        // m = 2: zone = (u64::MAX / 2) * 2 = u64::MAX - 1, so u64::MAX - 1 is rejected, u64::MAX - 2 is kept.
        let mut calls = 0;
        let v = uniform_from(
            || {
                calls += 1;
                [u64::MAX - 1, u64::MAX - 2][calls - 1]
            },
            2,
        );
        assert_eq!((v, calls), (1, 2));
    }
}
