// Copyright 2026. The AggoraCoin Project
//
// Story 16.22 (D-805 section 6): **a payment that conflicts with a pooled one, held BESIDE the pool and relayed once.**
//
// Policy only, no consensus rule. The pool still keeps the first-seen payment of a nullifier and the template still takes only pooled payments
// (`PaymentMempool`, untouched); a block carrying the conflict instead of the pooled payment is judged exactly as today. What this module adds is
// that a SECOND, different payment of a pooled note is no longer invisible: one verified conflict per nullifier is kept so the status reply can say
// "a conflict was seen", and the host relays it once so other nodes can say the same.
//
// **Same or conflict, by fields.** Two payments of one note are "the same" when every field but the proof is equal (DW-711: a proof variant of a
// payment is the same payment, not a double spend); any other difference is a conflict. [`same_payment_by_fields`] is the one function, used by
// the status reply and by the admission of a conflict.
//
// **I-10 (D-26): who can make a node more expensive, and must they be real usage to do it?** A conflict is held only after its proof verifies,
// under the sender's junk budget (the gate of `submit_from`), and only against a nullifier the pool holds. At most ONE per nullifier; the table is
// capped by [`MAX_HELD_CONFLICTS`] (no larger than the pool's own entry bound) and an entry leaves when a nullifier it conflicts with leaves the
// pool. Every later conflict for a held nullifier, every proof variant, and every conflict once the table is full is refused by a lookup, before any
// proof work. So N conflicts cost at most ONE verification per pooled nullifier, and the pooled payment's author (a real spend) is the only one who
// can open that slot.
use std::collections::HashMap;

use crate::{
    chain_storage::poseidon2::Field,
    validation::payment::{AnyPayment, PaymentMempool, PaymentTransaction, TwoInputPayment, DEFAULT_MEMPOOL_MAX_BYTES, PAIR_WIRE_LEN},
};

/// The most conflicts the host holds at once. Node policy, never consensus. ⛔ Must not exceed the pool's own entry bound: the smallest payment the
/// pool takes is the 751 B one-input payment, so the pool holds at most `DEFAULT_MEMPOOL_MAX_BYTES / 751` entries (a test pins this).
pub const MAX_HELD_CONFLICTS: usize = 4096;

/// The smallest wire size of a payment the pool takes (the one-input payment with no trailer): a bound on a COUNT uses the smallest length.
const SMALLEST_PAYMENT_BYTES: u128 = PAIR_WIRE_LEN as u128;

/// The most entries the default pool can hold.
pub const POOL_ENTRY_BOUND: usize = (DEFAULT_MEMPOOL_MAX_BYTES / SMALLEST_PAYMENT_BYTES) as usize;

const _: () = assert!(MAX_HELD_CONFLICTS <= POOL_ENTRY_BOUND, "the conflict table must not outgrow the pool");

/// Every field but the proof, **the flag and the trailer included** (Story 24.7a, D-901: the trailer is bound by the proof, so a payment with another trailer
/// or another flag is another payment of the note, never "the same one"): the carried bytes are compared whole.
fn one_by_fields(a: &PaymentTransaction, b: &PaymentTransaction) -> bool {
    a.root == b.root &&
        a.epoch == b.epoch &&
        a.city == b.city &&
        a.fee == b.fee &&
        a.owed == b.owed &&
        a.nullifier == b.nullifier &&
        a.out0 == b.out0 &&
        a.out1 == b.out1 &&
        a.carried == b.carried
}

fn two_by_fields(a: &TwoInputPayment, b: &TwoInputPayment) -> bool {
    a.root == b.root &&
        a.epoch == b.epoch &&
        a.nf_a == b.nf_a &&
        a.nf_b == b.nf_b &&
        a.city_a == b.city_a &&
        a.owed_a == b.owed_a &&
        a.city_b == b.city_b &&
        a.owed_b == b.owed_b &&
        a.fee == b.fee &&
        a.out0 == b.out0 &&
        a.out1 == b.out1 &&
        a.carried == b.carried
}

/// **Whether two payments are the same payment: every field equal, the proof ignored, and the same shape.** A proof variant is "same"; a
/// one-field change is a conflict. A one-input and a two-input payment are never the same.
pub fn same_payment_by_fields(a: &AnyPayment, b: &AnyPayment) -> bool {
    match (a, b) {
        (AnyPayment::One(x), AnyPayment::One(y)) => one_by_fields(x, y),
        (AnyPayment::Two(x), AnyPayment::Two(y)) => two_by_fields(x, y),
        _ => false,
    }
}

#[derive(Debug)]
struct Held {
    tx: AnyPayment,
    /// The pooled nullifiers this conflict touches (each indexed to this entry).
    keys: Vec<Field>,
}

/// The conflicts held beside the pool: at most one per nullifier, at most [`MAX_HELD_CONFLICTS`].
#[derive(Debug, Default)]
pub struct ConflictTable {
    entries: HashMap<u64, Held>,
    index: HashMap<Field, u64>,
    next_id: u64,
}

impl ConflictTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn is_full(&self) -> bool {
        self.entries.len() >= MAX_HELD_CONFLICTS
    }

    /// Whether a conflict is held for this (pooled) nullifier.
    pub fn holds(&self, nullifier: &Field) -> bool {
        self.index.contains_key(nullifier)
    }

    /// The conflict held for this nullifier, if any.
    pub fn get(&self, nullifier: &Field) -> Option<&AnyPayment> {
        self.index.get(nullifier).and_then(|id| self.entries.get(id)).map(|h| &h.tx)
    }

    /// Whether any of `nullifiers` already has a held conflict.
    pub fn holds_any(&self, nullifiers: &[Field]) -> bool {
        nullifiers.iter().any(|n| self.index.contains_key(n))
    }

    /// Holds `tx` against the pooled nullifiers `keys`. The caller has checked the table is not full and that none of `keys` is held.
    pub fn insert(&mut self, tx: AnyPayment, keys: Vec<Field>) {
        debug_assert!(!keys.is_empty(), "a held conflict with no pooled nullifier would never be pruned");
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        for k in &keys {
            self.index.insert(*k, id);
        }
        self.entries.insert(id, Held { tx, keys });
    }

    /// Drops every conflict whose nullifier has left the pool (mined, evicted, revalidated away, a reorg). Bounded by the table's cap.
    pub fn retain_pooled(&mut self, pool: &PaymentMempool) {
        if self.entries.is_empty() {
            return;
        }
        let gone: Vec<u64> =
            self.entries.iter().filter(|(_, h)| h.keys.iter().any(|k| !pool.contains_nullifier(k))).map(|(id, _)| *id).collect();
        for id in gone {
            if let Some(h) = self.entries.remove(&id) {
                for k in h.keys {
                    self.index.remove(&k);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_no_larger_than_the_pool() {
        assert!(MAX_HELD_CONFLICTS <= POOL_ENTRY_BOUND);
    }
}
