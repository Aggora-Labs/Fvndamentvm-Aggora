// Copyright 2026. The AggoraCoin Project
//
// Story 2.6a: the coinbase note, derived in one place, and the note-tree leaves a block appends, in consensus order.
//
// **The coinbase note** (D-41 item 6, decided by Heiko, Ege and Jean in party mode, 2026-09-28; documented for wallets
// in `circuits/plonk/REGISTRY.md` §3.5). The miner chooses `(pk, tag_field)` and nothing else. The node derives:
//
// - `amount = reward + fees - P` (Story 2.6's `phase1_math::coinbase_with_width_penalty`: a miner can neither
//   overclaim nor burn),
// - `r = height` (unique per block, so two coinbases can never share a commitment or a nullifier),
// - `stamp = epoch_at_height_in(height, blocks_per_epoch)`, the network's epoch length (Story 8.7a),
//
// and the commitment is `H(TAG_NOTE, pk, amount, r, stamp)`: the same tagged Poseidon2 as the circuit, through the
// same `Poseidon2` handle the note tree uses (two implementations of a hash is two chains). Precedent: Monero derives
// the commitment of a public-amount output as `zeroCommit(amount)` (`blockchain_db.cpp:237`). What is public is that
// this `pk` mined this block, and the whole opening. ⚠️ **The later spend CAN be joined to the block** (corrected by
// Story 22.6, 2026-11-28; D-204 P-4): the nullifier needs `sk` and gives nothing away, but a spend at age >= 1
// publishes `(owed, age)`, which matches this public `amount` and `stamp`. A spend at age 0 publishes no such figure;
// the note it creates can still be followed at its own next spend when its amount follows from this one (finding L2 of
// the AGC-17 report).
// A coinbase mined in an epoch's last `M + 1` blocks cannot be spent at age 0 at all: its leaf enters in block `h + M`,
// so the first block that can spend it is `h + M + 1`.
//
// **The leaves, in consensus order.** At height `h`, the tree appends first the **matured coinbase note of block
// `h - M`** (`M` = `AGC_COINBASE_MATURITY`: 1,440 mainnet, 6 testnet, 2 localnet, one number for the chain's life,
// `ConsensusConstants::agc_coinbase_maturity`; none while there is no such block),
// then, for each payment in body order, its `out0` and then its `out1` (`circuits/plonk/REGISTRY.md`
// §6, N-9). Block `h`'s own coinbase note is appended at height `h + M`. The genesis has no coinbase, so height `M`
// appends none.
use tari_common::configuration::Network;
use tari_transaction_components::consensus::ConsensusConstants;

use super::{AgcBlockError, CoinbaseOutput};
use crate::{
    chain_storage::poseidon2::{self, Field, HasherFault, Poseidon2},
    validation::payment::{is_canonical_field, PaymentTransaction, TwoInputPayment, TAG_FIELD_LEN, PAIR_TAG_LEN},
};

/// The root of the empty note tree at depth 40 (D-227; it was 32): `circuits/plonk/REGISTRY.md` §3.4's `empty[40]`, the value the AGC
/// genesis carries as its `note_root`. A test checks it against a `NoteTree` built independently and against the
/// README's hex.
pub const EMPTY_NOTE_ROOT_DEPTH_40: Field = [
    0x10, 0x76, 0xd3, 0x6b, 0xa8, 0xa2, 0x90, 0x51, 0x6d, 0xf3, 0xcf, 0x0a, 0x61, 0x63, 0x22, 0x41, 0xb6, 0xdf, 0xb9,
    0xbd, 0x5d, 0x23, 0x61, 0x90, 0xf1, 0x13, 0x79, 0x11, 0x04, 0xf5, 0xcf, 0xba,
];

/// What the note tree stores for one output: the commitment (the leaf itself, unchanged: README §3.3) and the
/// 32-byte tag field (D-17) alongside it. Exactly what `NoteTree::append_output` takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteLeaf {
    pub commitment: Field,
    pub tag_field: [u8; TAG_FIELD_LEN],
}

/// **A public note's opening** (Story 9.2): everything a wallet needs to rebuild and spend a note whose `pk`, `amount`, `r` and `stamp`
/// are all derivable from public block data (a coinbase, a Foundation payment, a stage release), plus the commitment and tag field the
/// chain holds for it. Made only by the `*_opening` functions here and in `foundation.rs`, from the SAME derivation the tree's leaf comes
/// from, so a served opening can never disagree with the leaf (`commitment == H(TAG_NOTE, pk, amount, r, stamp)`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PublicOpening {
    pub pk: Field,
    pub amount: u64,
    pub r: Field,
    pub stamp: u32,
    pub commitment: Field,
    pub tag_field: [u8; TAG_FIELD_LEN],
}

impl PublicOpening {
    /// The leaf this opening commits to.
    pub fn leaf(&self) -> NoteLeaf {
        NoteLeaf { commitment: self.commitment, tag_field: self.tag_field }
    }
}

/// A coinbase note, in full: the opening a wallet needs to spend it (`pk`, `amount`, `r`, `stamp`), its commitment,
/// and the leaf the tree appends `maturity` blocks after `height`.
///
/// **Only [`derive_coinbase_note`] makes one outside this module tree**: the fields are not writable from anywhere
/// else (read them through the accessors), so a note that reaches [`note_leaves`] always has `r`, `stamp` and
/// `commitment` consistent with `(pk, amount, height)`. What `note_leaves` itself can check is that it is the note of
/// the *right height*; that it was derived from *that block's* `(pk, tag_field)` is the caller's, who holds the block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoinbaseNote {
    /// The height of the block that carries this coinbase (`r`, as an integer).
    pub(super) height: u64,
    pub(super) pk: Field,
    pub(super) amount: u64,
    /// `r = height` as a field element.
    pub(super) r: Field,
    /// `epoch_at_height_in(height, blocks_per_epoch)`: the network's epoch.
    pub(super) stamp: u32,
    /// `H(TAG_NOTE, pk, amount, r, stamp)`.
    pub(super) commitment: Field,
    pub(super) tag_field: [u8; TAG_FIELD_LEN],
}

impl CoinbaseNote {
    /// The height of the block that carries this coinbase (`r`, as an integer).
    pub fn height(&self) -> u64 {
        self.height
    }

    /// The miner's public key.
    pub fn pk(&self) -> &Field {
        &self.pk
    }

    /// The derived amount (`reward + fees - P`).
    pub fn amount(&self) -> u64 {
        self.amount
    }

    /// `r = height` as a field element.
    pub fn r(&self) -> &Field {
        &self.r
    }

    /// `epoch_at_height_in(height, blocks_per_epoch)`: the network's epoch.
    pub fn stamp(&self) -> u32 {
        self.stamp
    }

    /// `H(TAG_NOTE, pk, amount, r, stamp)`.
    pub fn commitment(&self) -> &Field {
        &self.commitment
    }

    /// The 32-byte tag field the miner chose.
    pub fn tag_field(&self) -> &[u8; TAG_FIELD_LEN] {
        &self.tag_field
    }

    /// The leaf this note appends to the tree, once it has matured.
    pub fn leaf(&self) -> NoteLeaf {
        NoteLeaf { commitment: self.commitment, tag_field: self.tag_field }
    }
}

/// **Story 13.1 (F-2, DW-351): why a note could not be derived.** Either the INPUT is wrong ([`Block`](Self::Block): a non-canonical `pk`,
/// an amount no note holds, which is a verdict on the block) or the node's own hasher failed ([`Hasher`](Self::Hasher): this node's fault,
/// never a verdict on anything). The two are kept apart by the type: there is no `From<HasherFault> for AgcBlockError`, so a hasher
/// failure cannot be turned into a block error with `?`, and every caller must choose what it is (the state maps it to a machine fault).
#[derive(Debug, thiserror::Error)]
pub enum NoteDeriveError {
    #[error(transparent)]
    Block(#[from] AgcBlockError),
    #[error(transparent)]
    Hasher(#[from] HasherFault),
}

impl From<poseidon2::Poseidon2Error> for NoteDeriveError {
    /// A `NonCanonical` input was refused before hashing (D-61): it is a verdict on whoever supplied the value (a release's payee or `C`),
    /// never a machine fault. (Story 14.3: it is the hasher's only error, so `NoteDeriveError::Hasher` is no longer built from here; the match
    /// is exhaustive, so a second variant must choose.)
    fn from(e: poseidon2::Poseidon2Error) -> Self {
        match e {
            poseidon2::Poseidon2Error::NonCanonical { .. } => {
                NoteDeriveError::Block(AgcBlockError::Invalid(format!("a note input is not a canonical field element: {e}")))
            },
        }
    }
}

/// Derives the coinbase note of the block at `height` for `(pk, tag_field)` and the node-derived `amount`
/// (`reward + fees - P`), the one function the node, the block template (Story 2.6c) and, later, the wallet all use.
///
/// Fails closed on a `pk` that is not a canonical field element, and on an `amount` a note cannot hold: the
/// circuit's `amount` is a `u64` (range-checked), so a larger one would be a note nobody can spend.
pub fn derive_coinbase_note(
    hasher: &mut Poseidon2,
    pk: &Field,
    tag_field: &[u8; TAG_FIELD_LEN],
    amount: u128,
    height: u64,
    blocks_per_epoch: u64,
) -> Result<CoinbaseNote, NoteDeriveError> {
    if !is_canonical_field(pk) {
        return Err(AgcBlockError::CoinbaseNonCanonicalPk.into());
    }
    let amount = u64::try_from(amount).map_err(|_| AgcBlockError::CoinbaseAmountTooLarge { amount })?;
    let r = poseidon2::from_u64(height);
    let stamp = phase1_math::epoch_at_height_in(height, blocks_per_epoch);
    let commitment = hasher.sponge(&[
        poseidon2::tag(poseidon2::TAG_NOTE_ASCII),
        *pk,
        poseidon2::from_u64(amount),
        r,
        poseidon2::from_u64(u64::from(stamp)),
    ])?;
    Ok(CoinbaseNote { height, pk: *pk, amount, r, stamp, commitment, tag_field: *tag_field })
}

/// The note a stage RELEASE creates (Story 2.19, D-127 §1): the coinbase/Foundation form, derived from PUBLIC block data only, so the
/// payee's wallet can rebuild its opening and spend it with the existing circuit (`circuits/plonk/REGISTRY.md` §3.6).
///
/// `pk = payee` (bound at the award's first sync, and canonical: refused there otherwise), `amount = due` (the whole tranche: NOT
/// `Released.mint`, which is only the supply attribution), `r = H(TAG_RELEASE_NOTE, C, bps)` (unique to one release), `stamp` = the
/// block's `epoch`, and an all-zero tag field (no view tag: a public note, found by Story 9.2's rule). The commitment is
/// `H(TAG_NOTE, pk, amount, r, stamp)`, the same note hash through the same handle as a coinbase's. Fails closed on a `due` a note
/// cannot hold (registration already bounds an award's total at u64, so this is a defence).
pub fn derive_release_note(
    hasher: &mut Poseidon2,
    c: &[u8; 32],
    bps: u16,
    payee: &Field,
    due: u128,
    epoch: u32,
) -> Result<NoteLeaf, NoteDeriveError> {
    release_note_opening(hasher, c, bps, payee, due, epoch).map(|o| o.leaf())
}

/// [`derive_release_note`] with the whole opening (Story 9.2). The ONE derivation: the leaf above is this opening's leaf.
pub fn release_note_opening(
    hasher: &mut Poseidon2,
    c: &[u8; 32],
    bps: u16,
    payee: &Field,
    due: u128,
    epoch: u32,
) -> Result<PublicOpening, NoteDeriveError> {
    let amount = u64::try_from(due).map_err(|_| AgcBlockError::ReleaseAmountTooLarge { due })?;
    let r = hasher.sponge(&[poseidon2::tag(poseidon2::TAG_RELEASE_NOTE_ASCII), *c, poseidon2::from_u64(u64::from(bps))])?;
    let commitment = hasher.sponge(&[
        poseidon2::tag(poseidon2::TAG_NOTE_ASCII),
        *payee,
        poseidon2::from_u64(amount),
        r,
        poseidon2::from_u64(u64::from(epoch)),
    ])?;
    Ok(PublicOpening { pk: *payee, amount, r, stamp: epoch, commitment, tag_field: [0u8; TAG_FIELD_LEN] })
}

impl CoinbaseOutput {
    /// [`derive_coinbase_note`] for this output.
    pub fn derive_note(
        &self,
        hasher: &mut Poseidon2,
        amount: u128,
        height: u64,
        blocks_per_epoch: u64,
    ) -> Result<CoinbaseNote, NoteDeriveError> {
        derive_coinbase_note(hasher, &self.pk, &self.tag_field, amount, height, blocks_per_epoch)
    }
}

/// The leaves the block at `height` appends to the note tree, **in consensus order**: first the matured coinbase
/// note of block `height - maturity`, then for each payment in body order its `out0` and then its
/// `out1`. A pure function: no tree, no hashing.
///
/// `matured_coinbase` is the already-derived note of block `height - maturity`, and it must be exactly that: `None`
/// exactly when there is no such block with a coinbase (the genesis, block 0, has none, so `height <= maturity`), and
/// `Some` with `height - maturity` as its own height otherwise. **What this checks** is the presence and the height:
/// a caller that hands over the note of another block is refused, by name, rather than silently building a different
/// tree. A [`CoinbaseNote`] can only come from [`derive_coinbase_note`], so it is always self-consistent; **that it
/// was derived from block `height - maturity`'s own `(pk, tag_field)` and amount is the caller's** (Story 2.6b holds
/// that block), because this pure function never sees it.
///
/// **`maturity` is `AGC_COINBASE_MATURITY`** (`ConsensusConstants::agc_coinbase_maturity(network)`): one number per
/// network for the chain's life (D-41 item 6, second amendment), so a block's note always enters the tree exactly
/// `maturity` blocks after it was mined and the queue is in order. It is **never** Tari's decreasing launch ramp
/// (720, 540, 360, 180 by height: the legacy `coinbase_min_maturity`), which would make later blocks mature before
/// earlier ones and skip the notes of the blocks between `h - 720` and `h - 540` at the step down. **A maturity of 0
/// is refused** ([`AgcBlockError::ZeroMaturity`]): it would append a block's own coinbase note in the block that
/// mined it.
pub fn note_leaves(
    height: u64,
    maturity: u64,
    matured_coinbase: Option<&CoinbaseNote>,
    payments: &[PaymentTransaction],
) -> Result<Vec<NoteLeaf>, AgcBlockError> {
    note_leaves_with_two_input(height, maturity, matured_coinbase, payments, &[])
}

/// ⭐ **Story 14.8a: [`note_leaves`] with the SIXTH list**: after the one-input payments' outputs, each two-input payment's `out0` then
/// `out1`, in list order (`design.md` §2.6, the effect order: the matured coinbase, the one-input outputs, the two-input outputs, then the
/// releases and the Foundation's notes, which the state appends). The one implementation; [`note_leaves`] is this with no two-input payment.
pub fn note_leaves_with_two_input(
    height: u64,
    maturity: u64,
    matured_coinbase: Option<&CoinbaseNote>,
    payments: &[PaymentTransaction],
    two_input: &[TwoInputPayment],
) -> Result<Vec<NoteLeaf>, AgcBlockError> {
    if maturity == 0 {
        return Err(AgcBlockError::ZeroMaturity);
    }
    let expected = height.checked_sub(maturity).filter(|h| *h >= 1);
    if expected != matured_coinbase.map(|n| n.height) {
        return Err(AgcBlockError::MaturedCoinbase {
            height,
            maturity,
            expected,
            given: matured_coinbase.map(|n| n.height),
        });
    }
    let mut leaves = Vec::with_capacity(payments.len().saturating_add(two_input.len()).saturating_mul(2).saturating_add(1));
    if let Some(note) = matured_coinbase {
        leaves.push(note.leaf());
    }
    // D-904: each output's tag is FOUR bytes on the wire (the types hold them as arrays, so no length can be wrong); the store's tag field is the 32 bytes
    // reserved at genesis, the tag in its first 4 bytes and the rest zero.
    let tag_field_of = |tag: &[u8; PAIR_TAG_LEN]| {
        let mut tag_field = [0u8; TAG_FIELD_LEN];
        tag_field[..PAIR_TAG_LEN].copy_from_slice(tag);
        tag_field
    };
    for p in payments {
        leaves.push(NoteLeaf { commitment: p.out0, tag_field: tag_field_of(&p.carried.tag0) });
        leaves.push(NoteLeaf { commitment: p.out1, tag_field: tag_field_of(&p.carried.tag1) });
    }
    for p in two_input {
        leaves.push(NoteLeaf { commitment: p.out0, tag_field: tag_field_of(&p.carried.tag0) });
        leaves.push(NoteLeaf { commitment: p.out1, tag_field: tag_field_of(&p.carried.tag1) });
    }
    Ok(leaves)
}

/// [`note_leaves`] with `maturity` read from **`AGC_COINBASE_MATURITY`** for `network`
/// (`ConsensusConstants::agc_coinbase_maturity`: 1,440 mainnet, 6 testnet, 2 localnet): the matured-coinbase rule as a
/// node applies it, so no caller ever supplies its own `M`.
pub fn note_leaves_for_network(
    network: Network,
    height: u64,
    matured_coinbase: Option<&CoinbaseNote>,
    payments: &[PaymentTransaction],
) -> Result<Vec<NoteLeaf>, AgcBlockError> {
    note_leaves(height, ConsensusConstants::agc_coinbase_maturity(network), matured_coinbase, payments)
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("EMPTY_NOTE_ROOT_DEPTH_40", hex::encode(EMPTY_NOTE_ROOT_DEPTH_40)),
    ]
}
