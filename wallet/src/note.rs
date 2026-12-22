//! The note record and its commitment.
//!
//! The record is `(pk, amount, r, stamp)` and its commitment is `H(TAG_NOTE, pk, amount, r, stamp)`, exactly the
//! circuit's note hash (`circuits/plonk/payment/hash.go`, `circuits/plonk/REGISTRY.md`), through the one Poseidon2 (`poseidon2/`). `stamp` is the epoch the
//! note was created in (the prototype's `(pk, v, r, epoch)` of `archive/experiments/money-flow/noir/chain.py`, in the layout the circuit
//! froze: amount `u64`, stamp `u32`). Never re-invented here: `wallet/tests/wallet.rs` checks the layout against the
//! circuit's known answers.
use crate::hash::{Field, HashError, Hasher};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub pk: Field,
    /// Atomic units (`COIN` = 10^9).
    pub amount: u64,
    pub r: Field,
    /// The epoch of creation (the circuit calls it `stamp`).
    pub stamp: u32,
    pub commitment: Field,
    /// Position in the note tree, once known (Story 3.2 fills it when it scans).
    pub leaf_index: Option<u64>,
}

impl Note {
    pub fn new(h: &mut Hasher, pk: Field, amount: u64, r: Field, stamp: u32) -> Result<Note, HashError> {
        let commitment = h.note(&pk, amount, &r, stamp)?;
        Ok(Note { pk, amount, r, stamp, commitment, leaf_index: None })
    }

    /// Does the stored commitment open to the stored fields?
    pub fn verify(&self, h: &mut Hasher) -> Result<bool, HashError> {
        Ok(h.note(&self.pk, self.amount, &self.r, self.stamp)? == self.commitment)
    }

    /// The nullifier the chain will see when this note is spent: `H(TAG_NULLIFIER, sk, commitment, r)` with the note's own `r` (D-900 item 2; needs the spend key).
    pub fn nullifier(&self, h: &mut Hasher, sk: &Field) -> Result<Field, HashError> {
        h.nullifier(sk, &self.commitment, &self.r)
    }
}
