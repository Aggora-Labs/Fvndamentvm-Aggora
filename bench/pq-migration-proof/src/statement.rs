//! [RESEARCH-GRADE] Story 24.2. The migration statement as data, and a witness from a real depth-40 tree.
//!
//! "I know `sk` such that `pk = H(TAG_PK, sk)`, the note `H(TAG_NOTE, pk, amount, r, stamp)` is a leaf of a depth-40 tree with
//! root `root` through a path of `H(TAG_NODE, left, right)`, and `nullifier = H(TAG_NULLIFIER, sk, note)`." Public: `root`,
//! `nullifier`. Tags and tree convention: `circuits/plonk/REGISTRY.md` sections 2 and 3. Every hash is `agc_poseidon2::hash`.

use std::collections::BTreeMap;

use crate::params::Field;

pub const DEPTH: usize = 40;
/// Permutations in the statement: pk 1, note 2 (five inputs at rate 3), 40 nodes, nullifier 1.
pub const PERMUTATIONS: usize = 1 + 2 + DEPTH + 1;

pub const TAG_PK: &str = "AGC/v1/pk";
pub const TAG_NOTE: &str = "AGC/v1/note";
pub const TAG_NODE: &str = "AGC/v1/node";
pub const TAG_NULLIFIER: &str = "AGC/v1/nullifier";

/// A tag is the big-endian integer of its ASCII string (registry section 2).
pub fn tag(name: &str) -> Field {
    let mut f = [0u8; 32];
    f[32 - name.len()..].copy_from_slice(name.as_bytes());
    f
}

pub fn from_u64(x: u64) -> Field {
    let mut f = [0u8; 32];
    f[24..].copy_from_slice(&x.to_be_bytes());
    f
}

pub fn h(inputs: &[Field]) -> Field {
    agc_poseidon2::hash(inputs).expect("every input here is a canonical field element")
}

pub fn pk_of(sk: &Field) -> Field {
    h(&[tag(TAG_PK), *sk])
}

pub fn note_of(pk: &Field, amount: &Field, r: &Field, stamp: &Field) -> Field {
    h(&[tag(TAG_NOTE), *pk, *amount, *r, *stamp])
}

pub fn node_of(left: &Field, right: &Field) -> Field {
    h(&[tag(TAG_NODE), *left, *right])
}

pub fn nullifier_of(sk: &Field, note: &Field) -> Field {
    h(&[tag(TAG_NULLIFIER), *sk, *note])
}

/// Registry section 3: bit `i` of the index is 1 when the node on the way up is the RIGHT child at level `i`.
pub fn root_through(leaf: &Field, index: u64, path: &[Field; DEPTH]) -> Field {
    path.iter().enumerate().fold(*leaf, |cur, (i, sib)| if (index >> i) & 1 == 1 { node_of(sib, &cur) } else { node_of(&cur, sib) })
}

/// `Z[0] = 0`, `Z[i+1] = H_node(Z[i], Z[i])`.
pub fn empty_subtrees() -> [Field; DEPTH + 1] {
    let mut z = [[0u8; 32]; DEPTH + 1];
    for i in 0..DEPTH {
        z[i + 1] = node_of(&z[i], &z[i]);
    }
    z
}

/// A depth-40 note tree holding the given leaves (every other leaf empty), kept level by level and sparse.
pub struct Tree {
    levels: Vec<BTreeMap<u64, Field>>,
    empty: [Field; DEPTH + 1],
}

impl Tree {
    pub fn new(leaves: &[(u64, Field)]) -> Tree {
        let empty = empty_subtrees();
        let mut levels: Vec<BTreeMap<u64, Field>> = vec![leaves.iter().copied().collect()];
        assert!(levels[0].keys().all(|k| *k < 1u64 << DEPTH), "a leaf index is below 2^40");
        for d in 0..DEPTH {
            let below = &levels[d];
            let at = |i: u64| below.get(&i).copied().unwrap_or(empty[d]);
            let mut up = BTreeMap::new();
            for &i in below.keys() {
                up.entry(i >> 1).or_insert_with(|| node_of(&at(i & !1), &at(i | 1)));
            }
            levels.push(up);
        }
        Tree { levels, empty }
    }

    pub fn root(&self) -> Field {
        self.levels[DEPTH].get(&0).copied().unwrap_or(self.empty[DEPTH])
    }

    pub fn path(&self, index: u64) -> [Field; DEPTH] {
        let mut out = [[0u8; 32]; DEPTH];
        for (d, o) in out.iter_mut().enumerate() {
            *o = self.levels[d].get(&((index >> d) ^ 1)).copied().unwrap_or(self.empty[d]);
        }
        out
    }
}

/// The secret half.
#[derive(Clone, Debug)]
pub struct Witness {
    pub sk: Field,
    pub amount: Field,
    pub r: Field,
    pub stamp: Field,
    pub index: u64,
    pub path: [Field; DEPTH],
}

/// The public half: all a verifier is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Public {
    pub root: Field,
    pub nullifier: Field,
}

impl Public {
    /// Both values are below the BN254 scalar modulus. A verifier refuses any other encoding: `x` and `x + p` are one field
    /// element, so accepting both would give one note two nullifiers.
    pub fn is_canonical(&self) -> bool {
        self.root < agc_poseidon2::BN254_FR_MODULUS_BE && self.nullifier < agc_poseidon2::BN254_FR_MODULUS_BE
    }
}

/// `x + p` as 32 big-endian bytes, for the refusal tests (`x < p`, so it fits).
#[cfg(test)]
pub(crate) fn plus_modulus(x: &Field) -> Field {
    let mut out = [0u8; 32];
    let mut carry = 0u16;
    for i in (0..32).rev() {
        let v = u16::from(x[i]) + u16::from(agc_poseidon2::BN254_FR_MODULUS_BE[i]) + carry;
        out[i] = v as u8;
        carry = v >> 8;
    }
    assert_eq!(carry, 0);
    out
}

/// The statement computed natively. A proof is of these values.
pub fn evaluate(w: &Witness) -> Public {
    assert!(w.index < 1u64 << DEPTH);
    let note = note_of(&pk_of(&w.sk), &w.amount, &w.r, &w.stamp);
    Public { root: root_through(&note, w.index, &w.path), nullifier: nullifier_of(&w.sk, &note) }
}

/// A reproducible witness from a REAL tree: sixteen notes of other keys at indices 0..16, plus ours at an index whose bits go
/// both ways high up the tree. The values are test values, never anyone's key.
pub fn sample() -> (Witness, Public) {
    const INDEX: u64 = 0x5A_5A5A_5A5B;
    let secret = |i: u64| h(&[tag("pqmp/sample"), from_u64(i)]);
    let sk = secret(1);
    let (amount, r, stamp) = (from_u64(1_234_000_000_000), secret(2), from_u64(17));
    let mut leaves: Vec<(u64, Field)> = (0..16u64)
        .map(|i| (i, note_of(&pk_of(&secret(100 + i)), &from_u64(i + 1), &secret(200 + i), &from_u64(i))))
        .collect();
    leaves.push((INDEX, note_of(&pk_of(&sk), &amount, &r, &stamp)));
    let tree = Tree::new(&leaves);
    let w = Witness { sk, amount, r, stamp, index: INDEX, path: tree.path(INDEX) };
    let public = evaluate(&w);
    assert_eq!(public.root, tree.root(), "the path must reach the tree's own root");
    (w, public)
}

#[cfg(test)]
mod tests {
    // [RESEARCH-GRADE] Known answers of `circuits/plonk/REGISTRY.md` section 4.
    use super::*;
    use crate::params::from_hex;

    fn kat(s: &str) -> Field {
        from_hex(s)
    }

    #[test]
    fn story_24_2_the_statement_hashes_reproduce_the_registry_known_answers() {
        assert_eq!(pk_of(&from_u64(1)), kat("203af5eb93c957e7cf1129b92ab72675ae26a8ea46e9918dfd5ddf943c42ac5c"));
        assert_eq!(
            note_of(&from_u64(2), &from_u64(3), &from_u64(4), &from_u64(5)),
            kat("19def547cd150a0baf905cb566ac50bd4e48b855b7472afd07544a68544de0f7")
        );
        assert_eq!(node_of(&from_u64(6), &from_u64(7)), kat("2db4a350d1ff19e553018f4cd5018fb77175f7d4350b5caeb200c73e412e13b7"));
        assert_eq!(nullifier_of(&from_u64(8), &from_u64(9)), kat("1fef91b96c1ec9c8b325cb087a1cee5db13377d4a45b42ceca100d98cb358ecf"));
        let path: [Field; DEPTH] = std::array::from_fn(|i| from_u64(1000 + i as u64));
        assert_eq!(
            root_through(&from_u64(42), 12345, &path),
            kat("22d08c9aeb293f97ce3805429b51eb43d6d1ecf8045dd42866f7e5411b16c4c8")
        );
        let z = empty_subtrees();
        assert_eq!(z[1], kat("0acac2fdb94b081e2a3363a8260437b62665ebc2f9fd15d59adf9ddb576ec384"));
        assert_eq!(z[DEPTH], kat("1076d36ba8a290516df3cf0a61632241b6dfb9bd5d236190f113791104f5cfba"));
    }

    #[test]
    fn story_24_2_the_sample_witness_is_a_leaf_of_a_real_depth_40_tree() {
        let (w, public) = sample();
        assert_eq!(evaluate(&w), public);
        assert_eq!(Tree::new(&[]).root(), empty_subtrees()[DEPTH]);
        let mut other = w.clone();
        other.sk = from_u64(1);
        assert_ne!(evaluate(&other).root, public.root, "another key does not reach the root");
    }
}
