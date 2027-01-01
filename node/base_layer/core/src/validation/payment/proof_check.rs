// Copyright 2026. The AggoraCoin Project
//
// Story 14.8: the verification step of a payment, and the ONLY place a proof is judged. Story 14.8a: under the key of the payment's SHAPE (the
// one-input key for the first list, the two-input key for the sixth), chosen by the caller from the list the payment rides, never from the proof.
use agc_plonk_verifier::{Shape, VerifyingKey};
#[cfg(test)]
use sha2::{Digest, Sha256};

#[cfg(test)]
use super::PROOF_LEN;

use crate::chain_storage::poseidon2::Field;

/// **The verification step**, and the ONLY place a proof is judged. `Real` is the PLONK verifier under the pinned key. The test-only `StandIn` accepts a
/// proof if and only if it is [`standin_proof`] of the statement: it exists so state-machine tests need no prover. `#[cfg(test)]` on the variant is the
/// guard: `a_standin_is_compiled_into_no_non_test_build` (`tests/story_14_8.rs`) reads this source and fails if the variant, its constructor or a feature
/// enabling it is reachable outside `cfg(test)`.
pub(super) enum ProofCheck {
    /// The real verifier under the two compiled-in keys: `one` (10 public inputs) and `two` (13). A proof is checked under exactly one of them.
    Real { one: Box<VerifyingKey>, two: Box<VerifyingKey> },
    #[cfg(test)]
    StandIn,
    /// Tests only: a verifier that ALWAYS faults (`Error::Internal`), to show a verifier fault is never a sender's.
    #[cfg(test)]
    Faulting,
    /// Tests only: the stand-in, except that it PANICS on the one proof bytes held in `on` (Story 14.12: a verification worker that dies).
    #[cfg(test)]
    Panicking { on: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>> },
    /// Tests only: the stand-in, except that it FAULTS (`Error::Internal`) on the one proof bytes held in `on`.
    #[cfg(test)]
    FaultingOn { on: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>> },
    /// Tests only: the stand-in, except that it does not return on the proof bytes `on` until `released` is set (a worker that hangs).
    #[cfg(test)]
    Hanging { on: Vec<u8>, released: std::sync::Arc<std::sync::atomic::AtomicBool> },
}

impl ProofCheck {
    pub(super) fn verify(&self, shape: Shape, proof: &[u8], words: &[Field]) -> Result<(), agc_plonk_verifier::Error> {
        match self {
            ProofCheck::Real { one, two } => {
                let vk = match shape {
                    Shape::OneInput => one,
                    Shape::TwoInput => two,
                };
                agc_plonk_verifier::verify(vk, proof, words)
            },
            #[cfg(test)]
            ProofCheck::Faulting => Err(agc_plonk_verifier::Error::Internal),
            #[cfg(test)]
            ProofCheck::StandIn => standin_verify(shape, proof, words),
            #[cfg(test)]
            ProofCheck::FaultingOn { on } => {
                if on.lock().map(|g| g.as_deref() == Some(proof)).unwrap_or(false) {
                    return Err(agc_plonk_verifier::Error::Internal);
                }
                standin_verify(shape, proof, words)
            },
            #[cfg(test)]
            ProofCheck::Hanging { on, released } => {
                while on.as_slice() == proof && !released.load(std::sync::atomic::Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                standin_verify(shape, proof, words)
            },
            #[cfg(test)]
            ProofCheck::Panicking { on } => {
                if on.lock().map(|g| g.as_deref() == Some(proof)).unwrap_or(false) {
                    panic!("a verification worker is made to die on this proof");
                }
                standin_verify(shape, proof, words)
            },
        }
    }

    /// Story 14.12: the pinned fingerprint of the key a proof of `shape` is checked under (the verification key's sha256 for `Real`; a fixed test constant otherwise).
    /// Part of every memory key, so a memory can never answer for a different key.
    pub(super) fn fingerprint(&self, shape: Shape) -> [u8; 32] {
        match self {
            ProofCheck::Real { one, two } => match shape {
                Shape::OneInput => one.fingerprint(),
                Shape::TwoInput => two.fingerprint(),
            },
            #[cfg(test)]
            ProofCheck::StandIn | ProofCheck::Panicking { .. } | ProofCheck::FaultingOn { .. } | ProofCheck::Hanging { .. } => [0x51; 32],
            #[cfg(test)]
            ProofCheck::Faulting => [0xFA; 32],
        }
    }
}

/// Tests only: the stand-in's verification (the strict codec, the shape's word count, then the statement's hash in the seven scalar slots).
#[cfg(test)]
fn standin_verify(shape: Shape, proof: &[u8], words: &[Field]) -> Result<(), agc_plonk_verifier::Error> {
    // The strict codec runs first, exactly as in the real verifier (a stand-in proof is a CANONICAL proof: see `standin_proof`), then the seven
    // scalar slots must be the statement's hash. The point slots are free (generator or its negation: a "re-proved" proof differs there).
    agc_plonk_verifier::Proof::from_bytes(proof)?;
    // The stand-in keeps the real verifier's shape rule: a proof is checked with exactly its shape's number of words.
    if words.len() != shape.public_inputs() {
        return Err(agc_plonk_verifier::Error::PublicInputCount { got: words.len(), want: shape.public_inputs() });
    }
    let want = standin_proof(words);
    if SCALAR_OFFSETS.iter().all(|&o| proof[o..o + 32] == want[o..o + 32]) {
        Ok(())
    } else {
        Err(agc_plonk_verifier::Error::OpeningCheck)
    }
}

/// The byte offsets of the proof's nine point slots and seven scalar slots (`agc_plonk_verifier::{POINT_OFFSETS, SCALAR_OFFSETS}`).
#[cfg(test)]
use agc_plonk_verifier::{POINT_OFFSETS, SCALAR_OFFSETS};

/// Tests only: the proof the stand-in accepts for `words`, 512 B and **canonical** (it passes the strict codec, so it round-trips the wire, the block codec and
/// the proto exactly as a real proof does): G1's generator, compressed (`0x80 | x = 1`), in each of the nine point slots, and in each of the seven scalar slots
/// a word derived from the statement (`sha256("STANDIN" || the words (10, or 13 for a two-input payment) || slot)`, top bits cleared so it is below `r`). It verifies nothing and is accepted by
/// nothing but the stand-in. ⛔ Never reachable outside `cfg(test)`.
#[cfg(test)]
pub(crate) fn standin_proof(words: &[Field]) -> Vec<u8> {
    let mut p = vec![0u8; PROOF_LEN];
    for &o in POINT_OFFSETS.iter() {
        p[o] = 0x80;
        p[o + 31] = 1;
    }
    for (i, &o) in SCALAR_OFFSETS.iter().enumerate() {
        let mut h = Sha256::new();
        h.update(b"STANDIN");
        for w in words {
            h.update(w);
        }
        h.update([i as u8]);
        let mut word: [u8; 32] = h.finalize().into();
        word[0] &= 0x1F;
        p[o..o + 32].copy_from_slice(&word);
    }
    p
}

/// Tests only: [`standin_proof`] with its point slots' signs chosen from `salt` (G or -G, both canonical), so two proofs of one statement are two different byte
/// strings, as real proofs are (zero-knowledge randomness).
#[cfg(test)]
pub(crate) fn standin_proof_salted(words: &[Field], salt: &str) -> Vec<u8> {
    let mut p = standin_proof(words);
    let h = Sha256::digest(salt.as_bytes());
    for (i, &o) in POINT_OFFSETS.iter().enumerate() {
        if (h[i / 8] >> (i % 8)) & 1 == 1 {
            p[o] = 0xC0; // the larger root of y: -G
        }
    }
    p
}

/// Tests only: the constructors of a validator whose verification step is not the real one. Compiled into no non-test build.
#[cfg(test)]
impl super::PaymentValidator {
    /// A validator whose verification step is the stand-in ([`standin_proof`]).
    pub(crate) fn standin() -> Self {
        Self::with_check(ProofCheck::StandIn)
    }

    /// A validator whose verifier always faults (`Error::Internal`).
    pub(crate) fn faulting() -> Self {
        Self::with_check(ProofCheck::Faulting)
    }

    /// Story 14.12: a stand-in validator that panics inside the verification of the proof bytes held in `on` (set it to `Some(proof)` to arm, `None` to disarm).
    pub(crate) fn panicking(on: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>) -> Self {
        Self::with_check(ProofCheck::Panicking { on })
    }

    /// Story 14.12: a stand-in validator whose verifier FAULTS on the proof bytes held in `on`.
    pub(crate) fn faulting_on(on: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>) -> Self {
        Self::with_check(ProofCheck::FaultingOn { on })
    }

    /// A stand-in validator that does not return from the verification of the proof bytes `on` until `released` is set.
    pub(crate) fn hanging(on: Vec<u8>, released: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        Self::with_check(ProofCheck::Hanging { on, released })
    }

    fn with_check(proof_check: ProofCheck) -> Self {
        super::PaymentValidator {
            proof_check,
            blocks_per_epoch: phase1_math::BLOCKS_PER_EPOCH,
            memory: super::ProofMemory::new(),
            knobs: super::ParallelKnobs::default(),
        }
    }

    /// Story 14.12: four workers are wanted and every attempt to start one fails (a pool that cannot start).
    pub(crate) fn with_failing_spawns(mut self) -> Self {
        self.knobs.force_workers = Some(4);
        self.knobs.fail_spawn = true;
        self
    }

    /// Story 14.12: forces the number of verification workers (so a test runs 4 on any machine).
    pub(crate) fn with_forced_workers(mut self, workers: usize) -> Self {
        self.knobs.force_workers = Some(workers);
        self
    }

    /// Is this validator's verification step the real verifier under the pinned key?
    pub(crate) fn is_real(&self) -> bool {
        matches!(self.proof_check, ProofCheck::Real { .. })
    }
}

#[cfg(test)]
impl super::PaymentTransaction {
    /// Tests only: this transaction with the proof the stand-in accepts for ITS statement (so it passes `StandIn` verification and fails any other).
    pub(crate) fn sealed_standin(mut self) -> Self {
        let words = self.statement_words().expect("a well-formed transaction has a statement");
        self.proof = standin_proof(&words);
        self
    }
}

#[cfg(test)]
impl super::TwoInputPayment {
    /// Tests only: this two-input payment with the proof the stand-in accepts for ITS thirteen words.
    pub(crate) fn sealed_standin(mut self) -> Self {
        let words = self.statement_words().expect("a well-formed two-input payment has a statement");
        self.proof = standin_proof(&words);
        self
    }
}
