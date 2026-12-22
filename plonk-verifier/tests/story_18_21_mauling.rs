//! Story 18.21, criterion 11: what an attacker may change in a valid proof. `[CANDIDATE]`; nothing clears I-9.
//!
//! Can anyone WITHOUT the witness turn a valid proof into a DIFFERENT valid proof of the same statement? Each known mauling is tried on every honest proof of
//! both committed corpora under the pinned keys and is refused BY NAME: negating a point (gnark's compressed form makes -P a flag flip) or a pair of points;
//! re-scaling an opening (a KZG quotient, or a claimed value with it); replaying an opening (a quotient, a claimed value, or both) from another proof of the same
//! key. A point the transcript of gamma..zeta binds changes every challenge, so the algebraic relation refuses it (`AlgebraicRelation`); the two quotients are
//! bound only by the batching challenge, so the opening refuses them (`OpeningCheck`). And the codec gives no second encoding of one proof (parse then encode is
//! the identity), so a byte-level re-encoding is no mauling either.
//!
//! What bounds the harm if a mauling were ever found (the written answer is in the README, "Story 18.21: what an attacker may change in a valid proof"): the
//! transaction id covers the proof bytes (D-86), so a changed proof is a different transaction, and the nullifier refuses the second of the two. The node's
//! half of that is `node/base_layer/core/src/validation/payment/tests/story_18_21.rs`
//! (`story_18_21_a_valid_proof_cannot_be_turned_into_another_valid_proof_without_the_witness_the_node_bounds_it`).

mod common;
mod story_18_21_support;

use story_18_21_support::*;

use agc_plonk_verifier::{verify, Error, Proof, VerifyingKey, POINT_OFFSETS, POINT_SLOTS};
use ark_bn254::Fr;
use ark_ec::CurveGroup;

/// A point the four challenges bind (LRO, Z, H): changing it changes const_lin.
fn transcript_bound(slot: usize) -> bool {
    slot < 7
}

fn expect(vk: &VerifyingKey, what: &str, proof: &[u8], inputs: &[[u8; 32]], want: Error, n: &mut usize) {
    assert_eq!(verify(vk, proof, inputs), Err(want), "{what}: a mauled proof was not refused by {want:?}");
    *n += 1;
}

#[test]
fn story_18_21_a_valid_proof_cannot_be_turned_into_another_valid_proof_without_the_witness() {
    let (one, two) = committed_keys();
    let honest = committed_honest();
    let mut n = 0usize;
    for h in &honest {
        let vk = if h.shape == Sh::One { &one } else { &two };
        verify(vk, &h.proof, &h.inputs).unwrap_or_else(|e| panic!("{}: the control is refused: {e}", h.name));
        // no second encoding: parse then encode is the identity
        assert_eq!(Proof::from_bytes(&h.proof).expect("parses").to_bytes().as_slice(), h.proof.as_slice(), "{}: a second encoding", h.name);

        // 1. negation: every single point, and every pair
        for i in 0..9 {
            let mut p = h.proof.clone();
            p[POINT_OFFSETS[i]] ^= 0x40;
            let want = if transcript_bound(i) { Error::AlgebraicRelation } else { Error::OpeningCheck };
            expect(vk, &format!("{}: {} negated", h.name, POINT_SLOTS[i]), &p, &h.inputs, want, &mut n);
            for j in i + 1..9 {
                let mut q = p.clone();
                q[POINT_OFFSETS[j]] ^= 0x40;
                let want = if transcript_bound(i) || transcript_bound(j) { Error::AlgebraicRelation } else { Error::OpeningCheck };
                expect(vk, &format!("{}: {} and {} negated", h.name, POINT_SLOTS[i], POINT_SLOTS[j]), &q, &h.inputs, want, &mut n);
            }
        }

        // 2. re-scaling an opening by c: a quotient, both quotients, a claimed value with its quotient
        let parsed = Proof::from_bytes(&h.proof).expect("parses");
        for c in [2u64, 3, 1 << 20] {
            let c = Fr::from(c);
            let mut p = parsed.clone();
            p.batched_h = (p.batched_h * c).into_affine();
            expect(vk, &format!("{}: BatchedOpening.H x {c}", h.name), &p.to_bytes(), &h.inputs, Error::OpeningCheck, &mut n);
            let mut p = parsed.clone();
            p.shifted_h = (p.shifted_h * c).into_affine();
            expect(vk, &format!("{}: ShiftedOpening.H x {c}", h.name), &p.to_bytes(), &h.inputs, Error::OpeningCheck, &mut n);
            let mut p = parsed.clone();
            p.batched_h = (p.batched_h * c).into_affine();
            p.shifted_h = (p.shifted_h * c).into_affine();
            expect(vk, &format!("{}: both quotients x {c}", h.name), &p.to_bytes(), &h.inputs, Error::OpeningCheck, &mut n);
            let mut p = parsed.clone();
            p.shifted_claimed *= c;
            p.shifted_h = (p.shifted_h * c).into_affine();
            expect(vk, &format!("{}: Z(w zeta) and its quotient x {c}", h.name), &p.to_bytes(), &h.inputs, Error::AlgebraicRelation, &mut n);
            let mut p = parsed.clone();
            for v in p.claimed.iter_mut() {
                *v *= c;
            }
            p.batched_h = (p.batched_h * c).into_affine();
            expect(vk, &format!("{}: every claimed value and the batched quotient x {c}", h.name), &p.to_bytes(), &h.inputs, Error::AlgebraicRelation, &mut n);
        }

        // 3. replaying an opening from another proof of the same key
        for d in honest.iter().filter(|d| d.shape == h.shape && d.proof != h.proof) {
            let other = Proof::from_bytes(&d.proof).expect("parses");
            let mut p = parsed.clone();
            p.batched_h = other.batched_h;
            expect(vk, &format!("{}: BatchedOpening.H from {}", h.name, d.name), &p.to_bytes(), &h.inputs, Error::OpeningCheck, &mut n);
            let mut p = parsed.clone();
            p.shifted_h = other.shifted_h;
            expect(vk, &format!("{}: ShiftedOpening.H from {}", h.name, d.name), &p.to_bytes(), &h.inputs, Error::OpeningCheck, &mut n);
            let mut p = parsed.clone();
            p.batched_h = other.batched_h;
            p.shifted_h = other.shifted_h;
            expect(vk, &format!("{}: both quotients from {}", h.name, d.name), &p.to_bytes(), &h.inputs, Error::OpeningCheck, &mut n);
            let mut p = parsed.clone();
            p.shifted_h = other.shifted_h;
            p.shifted_claimed = other.shifted_claimed;
            expect(vk, &format!("{}: the shifted opening (quotient and Z(w zeta)) from {}", h.name, d.name), &p.to_bytes(), &h.inputs, Error::AlgebraicRelation, &mut n);
        }
    }
    // R2: 9 single + 36 pair negations, 3 x 5 re-scalings, 7 x 4 replays per proof, 16 proofs
    let per_proof = 9 + 36 + 15 + 7 * 4;
    assert_eq!(n, honest.len() * per_proof, "the number of maulings tried");
    assert_eq!(honest.len(), 16);
    println!("{n} maulings of {} honest proofs, every one refused by its named check", honest.len());
}
