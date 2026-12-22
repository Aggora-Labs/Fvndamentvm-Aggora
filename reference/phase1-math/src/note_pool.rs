//! Story 16.4: **the legitimate note-pool total**, defined once (NFR4).
//!
//! Every amount that enters or leaves the note tree is public (I-12, `docs/design.md` §10): a coinbase's amount, a Foundation payment's
//! amount, a release's tranche, and the `fee` and `owed` of every payment. So the total the pool of notes may legitimately hold is
//! computable at any height from the blocks alone:
//!
//! ```text
//! pool(h) = Σ coinbase amounts + Σ Foundation payment amounts + Σ release amounts − Σ payment fees − Σ payment owed
//! ```
//!
//! The last two sums run over BOTH payment lists: a one-input payment contributes its one `fee` and its one `owed`; a two-input payment
//! (Story 14.8a) its one `fee` and `owed_a + owed_b`. An item's fee (an award, a stage action, a cancellation, a term item, a Foundation
//! payment's `fee`) is paid from a city treasury or the Foundation's balance, never from a note, so it is in the coinbase (a fee reaches
//! the miner) and in no `payment_fees`.
//!
//! `in_tree(h)` is `pool(h)` less the coinbases not yet matured: a coinbase's note enters the tree `M` blocks after its block.
//!
//! ⚠️ **What this total is and is not.** It counts what PUBLIC data shows. A counterfeit inside the hidden pool (a payment whose hidden
//! outputs exceed its hidden input, possible only through a soundness break) changes no public number, so this total cannot see it. It
//! is detectable only at a crossing, when notes move to a new pool with their amounts public and the crossed sum exceeds this total.
//! No constant is defined here; the module is a pure function (`mechanisms.md` §2 stays the one definition site).

/// What one block moves in and out of the note pool, every term public. All `u128`: a total cannot overflow by summing `u64` amounts
/// in any block a node accepts, and the function checks anyway.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockFlows {
    /// The block's coinbase amount, `R + fees − P` (it enters the pool when it is mined, and the tree `M` blocks later).
    pub coinbase: u128,
    /// The sum of the block's Foundation payments' `amount` (their `fee` is in the coinbase, paid from the Foundation's balance).
    pub foundation_notes: u128,
    /// The sum of the block's releases' `due` (the tranche that becomes a note).
    pub release_notes: u128,
    /// The sum of every payment's `fee`, both lists (one `fee` each).
    pub payment_fees: u128,
    /// The sum of every payment's `owed`, both lists (a two-input payment's `owed_a + owed_b`).
    pub owed: u128,
}

/// The pool after a block: `pool_before` plus the three inflows, minus the payment fees and the `owed`. `None` on overflow, or if
/// the outflows exceed what the pool holds (never a saturating total: only a gross counterfeit can reach it).
pub fn pool_after(pool_before: u128, f: &BlockFlows) -> Option<u128> {
    pool_before
        .checked_add(f.coinbase)?
        .checked_add(f.foundation_notes)?
        .checked_add(f.release_notes)?
        .checked_sub(f.payment_fees)?
        .checked_sub(f.owed)
}

/// What the tree holds: the pool less the coinbases of the last `M` blocks, which have not matured. `None` if those exceed the pool.
pub fn in_tree(pool: u128, immature_coinbase: u128) -> Option<u128> {
    pool.checked_sub(immature_coinbase)
}
