//! Poseidon2 as the circuit and the node compute it: the standalone crate `poseidon2/` (`agc-poseidon2`), called IN THIS PROCESS.
//!
//! ⭐ **Story 14.3 (Epic 14, D-233): it no longer starts `bb`.** It used to spawn a `bb msgpack run` child and hash over a pipe (it needed the
//! pinned binary, the CRS file and `PATH` just to hash). The permutation and the sponge are now one crate that the node calls too (H-1: a
//! second implementation is a second chain). It was proven byte for byte against the old toolchain's hash before Story 14.8 removed that
//! toolchain (the record is `poseidon2/golden/hashing-golden.txt`); the PLONK circuit is held to the same answers by
//! `circuits/plonk/payment/hash_test.go`. Mirrors `node/.../chain_storage/poseidon2.rs`; the wallet must never carry a hash of its own.

/// A BN254 scalar-field element as 32 big-endian bytes.
pub type Field = [u8; 32];

pub const TAG_PK: &str = "AGC/v1/pk";
pub const TAG_NOTE: &str = "AGC/v1/note";
pub const TAG_NULLIFIER: &str = "AGC/v1/nullifier";

pub fn from_u64(x: u64) -> Field {
    let mut f = [0u8; 32];
    f[24..].copy_from_slice(&x.to_be_bytes());
    f
}

/// The domain-tag registry's tag for an ASCII name: its big-endian integer (`circuits/plonk/REGISTRY.md`).
pub fn tag(name: &str) -> Field {
    assert!(name.len() <= 31);
    let mut f = [0u8; 32];
    f[32 - name.len()..].copy_from_slice(name.as_bytes());
    f
}

/// README section 3.4's `node(6, 7)` known answer, kept as a test fixture.
#[cfg(test)]
const NODE_6_7: Field = [
    0x2d, 0xb4, 0xa3, 0x50, 0xd1, 0xff, 0x19, 0xe5, 0x53, 0x01, 0x8f, 0x4c, 0xd5, 0x01, 0x8f, 0xb7, 0x71, 0x75, 0xf7,
    0xd4, 0x35, 0x0b, 0x5c, 0xae, 0xb2, 0x00, 0xc7, 0x3e, 0x41, 0x2e, 0x13, 0xb7,
];

/// Why a hash was refused. **There is exactly one reason** (the `bb` child is gone: no spawn, no pipe, no wrong binary).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HashError {
    /// D-61 section 3: input `index` is at or above the BN254 scalar modulus. Refused BEFORE hashing, with the same variant the node's
    /// hasher uses; the pinned `bb` refuses such a value too, and a native hasher that quietly reduced it would be a different hash.
    #[error("poseidon2 input {index} is not a canonical BN254 field element (>= the modulus); refused before hashing (D-61)")]
    NonCanonical { index: usize },
}

impl From<agc_poseidon2::Error> for HashError {
    fn from(e: agc_poseidon2::Error) -> Self {
        match e {
            agc_poseidon2::Error::NonCanonical { index } => HashError::NonCanonical { index },
        }
    }
}

/// The wallet's hasher. A unit: no process, no pipe, no CRS, no `PATH`. `&mut self` is kept only so that no caller changes.
#[derive(Debug, Default)]
pub struct Hasher(());

impl Hasher {
    /// A hasher. Infallible; it returns `Result` only so the callers that `?` or `.expect` it do not change.
    pub fn new() -> Result<Self, HashError> {
        Ok(Hasher(()))
    }

    pub fn sponge(&mut self, inputs: &[Field]) -> Result<Field, HashError> {
        Ok(agc_poseidon2::hash(inputs)?)
    }

    /// `pk = H(TAG_PK, sk)`.
    pub fn pk(&mut self, sk: &Field) -> Result<Field, HashError> {
        self.sponge(&[tag(TAG_PK), *sk])
    }

    /// `commitment = H(TAG_NOTE, pk, amount, r, stamp)`.
    pub fn note(&mut self, pk: &Field, amount: u64, r: &Field, stamp: u32) -> Result<Field, HashError> {
        self.sponge(&[tag(TAG_NOTE), *pk, from_u64(amount), *r, from_u64(u64::from(stamp))])
    }

    /// ⭐ **Story 24.7a (D-900 item 2): `nullifier = H(TAG_NULLIFIER, sk, commitment, r)`**, `r` the note's own blinding, the one wire that opens its commitment.
    /// The two-input form is computed nowhere. Without `r`, nobody holding only `sk` can name a spend.
    pub fn nullifier(&mut self, sk: &Field, commitment: &Field, r: &Field) -> Result<Field, HashError> {
        self.sponge(&[tag(TAG_NULLIFIER), *sk, *commitment, *r])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Field {
        let s = s.trim().trim_start_matches("0x");
        let mut f = [0u8; 32];
        for i in 0..32 {
            f[i] = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap();
        }
        f
    }

    /// `poseidon2/golden/hashing-golden.txt`, written by the (since removed) harness's `golden` bin from the PINNED `bb`. Produced, and this test green,
    /// on the unmodified tree before Story 14.3 swapped the hasher; committed with this story.
    fn golden() -> std::collections::BTreeMap<String, Field> {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../poseidon2/golden/hashing-golden.txt"))
            .expect("the golden hashing record");
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let (k, v) = l.split_once(" = ").expect("key = value");
                (k.to_string(), unhex(v))
            })
            .collect()
    }

    /// **Story 14.3, the wallet's golden record:** the same 64 notes the node builds, as the wallet derives them (pk, commitment,
    /// nullifier), and the wallet's membership root through the final tree's paths -- the wallet scan results of the spec.
    #[test]
    fn the_golden_hashing_record_is_reproduced_byte_for_byte() {
        let g = golden();
        let mut h = Hasher::new().expect("hasher");
        let mut leaves = Vec::new();
        for i in 0..64u64 {
            let sk = from_u64(i + 1000);
            let pk = h.pk(&sk).unwrap();
            let c = h.note(&pk, 100 + i, &from_u64(7 * i + 3), (i % 7) as u32).unwrap();
            let nf = h.nullifier(&sk, &c, &from_u64(7 * i + 3)).unwrap();
            assert_eq!(pk, g[&format!("pk.{i}")], "pk.{i}");
            assert_eq!(c, g[&format!("note.{i}")], "note.{i}");
            assert_eq!(nf, g[&format!("nullifier.{i}")], "nullifier.{i}");
            leaves.push(c);
        }
        // The membership path of each note against the 64-leaf tree, built here from the wallet's own sponge: level l of a tree with 64
        // leaves has its siblings among the leaves (below level 6) and among the empty subtrees (above).
        let mut empty = vec![[0u8; 32]];
        for l in 0..40 {
            let z = empty[l];
            empty.push(h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap());
        }
        assert_eq!(empty[1], g["empty1"]);
        assert_eq!(empty[40], g["empty40"]);
        // Each note's membership path AS OF its own append (the tree of the first i + 1 leaves), folded up by the README 3.3 convention,
        // reaches that append's root: a different value for every note.
        for i in 0..64usize {
            let mut levels: Vec<Vec<Field>> = vec![leaves[..=i].to_vec()];
            for l in 0..40 {
                let below = &levels[l];
                let mut up = Vec::new();
                for pair in 0..(below.len() + 1) / 2 {
                    let left = below[2 * pair];
                    let right = below.get(2 * pair + 1).copied().unwrap_or(empty[l]);
                    up.push(h.sponge(&[tag("AGC/v1/node"), left, right]).unwrap());
                }
                levels.push(up);
            }
            assert_eq!(levels[40][0], g[&format!("root.{i}")], "root.{i}");
            let mut cur = leaves[i];
            let mut idx = i;
            for l in 0..40 {
                let sib = levels[l].get(idx ^ 1).copied().unwrap_or(empty[l]);
                cur = if idx & 1 == 1 { h.sponge(&[tag("AGC/v1/node"), sib, cur]).unwrap() } else { h.sponge(&[tag("AGC/v1/node"), cur, sib]).unwrap() };
                idx >>= 1;
            }
            assert_eq!(cur, g[&format!("path_root.{i}")], "path_root.{i}");
        }
    }

    fn hex(f: &Field) -> String {
        let mut s = String::from("0x");
        for b in f {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    /// **Story 14.3: every known answer of `circuits/plonk/REGISTRY.md` section 3.4 that the wallet computes**, through its own `Hasher`:
    /// `pk`, `note`, `node`, `nullifier`, the tree root through a path, `empty[1]` and `empty[40]`.
    /// (Story 14.8: the ciphertext digest is now ONE function in `poseidon2/`, and its known answer is asserted here through
    /// the wallet's wrapper `plonk_pay::digest`, against the same vector the Rust vector file and the Go circuit carry.)
    #[test]
    fn the_known_answers_of_readme_3_4() {
        let mut h = Hasher::new().unwrap();
        assert_eq!(hex(&h.pk(&from_u64(1)).unwrap()), "0x203af5eb93c957e7cf1129b92ab72675ae26a8ea46e9918dfd5ddf943c42ac5c");
        assert_eq!(hex(&h.note(&from_u64(2), 3, &from_u64(4), 5).unwrap()), "0x19def547cd150a0baf905cb566ac50bd4e48b855b7472afd07544a68544de0f7");
        assert_eq!(h.sponge(&[tag("AGC/v1/node"), from_u64(6), from_u64(7)]).unwrap(), NODE_6_7);
        // Story 24.7a: the nullifier takes the note's own `r` (D-909); the old two-input form's answer is history.
        assert_eq!(hex(&h.nullifier(&from_u64(8), &from_u64(9), &from_u64(10)).unwrap()), "0x0add4e501f577f660ad4dd582597709fdb66b5e0b84db258b5796034fe336aec");
        let pat = |n: usize, s: usize| -> Vec<u8> { (0..n).map(|i| ((i * 7 + s) % 256) as u8).collect() };
        // The two digests of the pair-key format (REGISTRY.md section 9), through the one function the node calls.
        let (ct, tg): ([u8; 40], [u8; 4]) = (pat(40, 3).try_into().unwrap(), pat(4, 5).try_into().unwrap());
        assert_eq!(hex(&agc_poseidon2::pair_digest_slot0(&ct, &tg, &from_u64(11)).unwrap()), "0x06f3407e377060dee4e6313f0851e6492ee96a600d93a32525baa0d7176fa115");
        assert_eq!(hex(&agc_poseidon2::pair_digest_slot1(&ct, &tg).unwrap()), "0x25c9bf99efa1b45b136556b5132fee9c0dc93af944258a6bb0a836cd6506a0a7");
        let mut z = from_u64(0);
        for level in 1..=40 {
            z = h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap();
            if level == 1 {
                assert_eq!(hex(&z), "0x0acac2fdb94b081e2a3363a8260437b62665ebc2f9fd15d59adf9ddb576ec384");
            }
        }
        assert_eq!(hex(&z), "0x1076d36ba8a290516df3cf0a61632241b6dfb9bd5d236190f113791104f5cfba");
        let mut cur = from_u64(42);
        for level in 0..40u64 {
            let sib = from_u64(1000 + level);
            cur = if (12345u64 >> level) & 1 == 1 {
                h.sponge(&[tag("AGC/v1/node"), sib, cur]).unwrap()
            } else {
                h.sponge(&[tag("AGC/v1/node"), cur, sib]).unwrap()
            };
        }
        assert_eq!(hex(&cur), "0x22d08c9aeb293f97ce3805429b51eb43d6d1ecf8045dd42866f7e5411b16c4c8");
    }

    /// **Story 14.3: a non-canonical input (at or above the BN254 modulus) is refused BEFORE hashing, with `NonCanonical { index }`**, at every
    /// position and width, exactly as the node's hasher refuses it (D-61 section 3). The largest canonical value hashes.
    #[test]
    fn a_non_canonical_input_is_refused_at_every_position() {
        let modulus = agc_poseidon2::BN254_FR_MODULUS_BE;
        let mut p_plus_1 = modulus;
        p_plus_1[31] += 1;
        let mut p_minus_1 = modulus;
        p_minus_1[31] -= 1;
        let mut h = Hasher::new().unwrap();
        let good = [from_u64(1), from_u64(2), from_u64(3), p_minus_1];
        for width in 1..=4usize {
            for pos in 0..width {
                for bad in [modulus, p_plus_1, [0xFF; 32], [0x31; 32]] {
                    let mut inputs = good[..width].to_vec();
                    inputs[pos] = bad;
                    assert_eq!(h.sponge(&inputs), Err(HashError::NonCanonical { index: pos }), "width {width} pos {pos}");
                }
            }
        }
        assert!(h.sponge(&[p_minus_1]).is_ok());
        assert_eq!(h.pk(&modulus), Err(HashError::NonCanonical { index: 1 }));
        assert_eq!(h.nullifier(&from_u64(1), &[0xFF; 32], &from_u64(3)), Err(HashError::NonCanonical { index: 2 }));
        assert_eq!(h.nullifier(&from_u64(1), &from_u64(2), &[0xFF; 32]), Err(HashError::NonCanonical { index: 3 }));
    }

    /// Serialises the tests that change the process environment, and restores `PATH`, `HOME` and `AGC_CRS_DIR` on drop: even on a panic, and
    /// to UNSET when they were originally unset. Same shape as the node's `EnvGuard` in `chain_storage/poseidon2.rs`.
    struct EnvGuard {
        saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    const CRS_DIR_ENV: &str = "AGC_CRS_DIR";

    impl EnvGuard {
        const VARS: [&'static str; 3] = ["PATH", "HOME", CRS_DIR_ENV];

        fn new() -> Self {
            static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _lock = ENV.lock().unwrap_or_else(|e| e.into_inner());
            EnvGuard { saved: Self::VARS.iter().map(|k| (*k, std::env::var_os(k))).collect(), _lock }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (k, v) in &self.saved {
                // SAFETY: serialised by the mutex above; the suite runs with --test-threads=1. (Safe in this crate's edition 2021, `unsafe` in
                // the node's 2024: the block is kept so the two files read alike.)
                #[allow(unused_unsafe)]
                unsafe {
                    match v {
                        Some(v) => std::env::set_var(k, v),
                        None => std::env::remove_var(k),
                    }
                }
            }
        }
    }

    /// **Story 14.3: hashing needs no `bb`.** With `PATH` empty, no `HOME` and `AGC_CRS_DIR` naming a directory that does not exist, the
    /// hasher starts and gives the known answers.
    #[test]
    fn hashing_needs_no_bb_no_path_and_no_crs_file() {
        let _env = EnvGuard::new();
        // SAFETY: as in `EnvGuard::drop`.
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("PATH", "");
            std::env::remove_var("HOME");
            std::env::set_var(CRS_DIR_ENV, "/nonexistent-agc-crs-dir-story-14-3");
        }
        let mut h = Hasher::new().expect("hasher");
        assert_eq!(h.sponge(&[tag("AGC/v1/node"), from_u64(6), from_u64(7)]).unwrap(), NODE_6_7);
        assert_eq!(hex(&h.pk(&from_u64(1)).unwrap()), "0x203af5eb93c957e7cf1129b92ab72675ae26a8ea46e9918dfd5ddf943c42ac5c");
    }

    /// **Story 14.3: before/after hashing time** (evidence, not a gate): `cargo test --release --lib timing -- --ignored --nocapture`.
    /// 10,000 notes appended to a depth-40 tree is 400,000 node hashes; the wallet computes the same number of hashes (it keeps no
    /// tree of its own in this test, so this is the same sponge calls through its own `Hasher`; the wallet's real tree, `tree.rs`, hashes about twice per leaf).
    #[test]
    #[ignore]
    fn timing_400000_node_hashes() {
        let mut h = Hasher::new().expect("hasher");
        let start = std::time::Instant::now();
        let mut acc = from_u64(1);
        for _ in 0..400_000 {
            acc = h.sponge(&[tag("AGC/v1/node"), acc, from_u64(2)]).unwrap();
        }
        println!("TIMING wallet: 400,000 node hashes: {:?} ({})", start.elapsed(), acc[31]);
    }
}
