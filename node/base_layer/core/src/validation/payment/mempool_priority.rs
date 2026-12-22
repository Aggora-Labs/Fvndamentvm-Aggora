// Copyright 2026. The AggoraCoin Project
//
// Story 2.6: mempool ordering by fee per byte, and nullifier conflicts (Code Map: "mempool -- fee per byte,
// nullifier conflicts"). ⛔ **This is the real ordering policy Story 6.3 attacks, not a placeholder** (the
// spec's own words) — it is a standalone, tested module operating on `PaymentTransaction`, the same
// "additive, not yet wired into the live mempool" shape as `validation::payment`'s validator itself, since
// Tari's `mempool::unconfirmed_pool` still orders Mimblewimble `Transaction`s (see this module's parent's
// doc comment for why). Tari's own `FeePriority` (`mempool::priority::prioritized_transaction`) already
// orders by an equivalent "fee per weight-unit" quantity; this is that same idea, specialised to AGC's
// literal byte size and its nullifier (in place of an `excess_sig`) as the tie-breaker.
use std::collections::BTreeMap;

use tari_common::configuration::Network;

use crate::chain_storage::poseidon2::Field;
use crate::chain_storage::{nullifiers::NullifierSet, roots::RootWindow};
use crate::validation::payment::{check_height_consistency, PaymentTransaction, RejectReason, TupleSlot, TwoInputPayment, WireError, PAIR_TWO_INPUT_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN};

/// ⭐ **Story 14.8a: a payment of EITHER shape**, what the pool, the template and the submission path carry: the one-input payment of the block's first list
/// (751 or 1,551 B) or the two-input payment of its sixth (793 or 1,593 B). The shape is the list the payment rides; nothing ever converts one into the other.
#[derive(Debug, Clone)]
pub enum AnyPayment {
    One(PaymentTransaction),
    Two(TwoInputPayment),
}

impl From<PaymentTransaction> for AnyPayment {
    fn from(tx: PaymentTransaction) -> Self {
        AnyPayment::One(tx)
    }
}

impl From<TwoInputPayment> for AnyPayment {
    fn from(tx: TwoInputPayment) -> Self {
        AnyPayment::Two(tx)
    }
}

impl AnyPayment {
    /// **Decodes a submitted payment by its EXACT length** (D-813 item 4, D-222 section 1: the length IS the version): 751 or 1,551 B is a one-input payment,
    /// 793 or 1,593 B a two-input one (the flag inside says which of the two lengths, and the codec refuses a flag the length does not fit), and any other
    /// length is refused by the one-input codec's own reason (byte 0's reserved range first, then the flag, then `WrongLength`). Nothing is ever read as the
    /// other shape. The relay does NOT use this: an item's KIND names its shape (`item_relay.rs`).
    pub fn from_wire_bytes(bytes: &[u8]) -> Result<Self, WireError> {
        if matches!(bytes.len(), PAIR_TWO_INPUT_WIRE_LEN | PAIR_TWO_INPUT_FIRST_WIRE_LEN) {
            TwoInputPayment::from_wire_bytes(bytes).map(AnyPayment::Two)
        } else {
            PaymentTransaction::from_wire_bytes(bytes).map(AnyPayment::One)
        }
    }

    /// [`AnyPayment::from_wire_bytes`] without the proof's codec check (DW-2111): the submission path decodes the proof only AFTER its cheap checks (the validator
    /// does, before it hashes the statement). Never used for a block, whose decode is strict.
    pub fn from_wire_bytes_deferring_proof(bytes: &[u8]) -> Result<Self, WireError> {
        if matches!(bytes.len(), PAIR_TWO_INPUT_WIRE_LEN | PAIR_TWO_INPUT_FIRST_WIRE_LEN) {
            TwoInputPayment::from_wire_bytes_deferring_proof(bytes).map(AnyPayment::Two)
        } else {
            PaymentTransaction::from_wire_bytes_deferring_proof(bytes).map(AnyPayment::One)
        }
    }

    pub fn to_wire_bytes(&self) -> Result<Vec<u8>, WireError> {
        match self {
            AnyPayment::One(tx) => tx.to_wire_bytes(),
            AnyPayment::Two(tx) => tx.to_wire_bytes(),
        }
    }

    pub fn fee(&self) -> u64 {
        match self {
            AnyPayment::One(tx) => tx.fee,
            AnyPayment::Two(tx) => tx.fee,
        }
    }

    pub fn wire_size(&self) -> u64 {
        match self {
            AnyPayment::One(tx) => tx.wire_size(),
            AnyPayment::Two(tx) => tx.wire_size(),
        }
    }

    pub fn root(&self) -> Field {
        match self {
            AnyPayment::One(tx) => tx.root,
            AnyPayment::Two(tx) => tx.root,
        }
    }

    pub fn epoch(&self) -> u32 {
        match self {
            AnyPayment::One(tx) => tx.epoch,
            AnyPayment::Two(tx) => tx.epoch,
        }
    }

    /// ⭐ **Story 4.7: the payment's transaction id**, the id its list's `body_root` chains (it covers the proof bytes, D-86): the one-input list's
    /// `transaction_id_for_network`, or the two-input list's own, under its own label (D-813). This CALLS those functions; it is not a second hash.
    pub fn transaction_id_for_network(&self, network: Network) -> Result<[u8; 32], WireError> {
        match self {
            AnyPayment::One(tx) => tx.transaction_id_for_network(network).map(|id| *id),
            AnyPayment::Two(tx) => tx.transaction_id_for_network(network).map(|id| *id),
        }
    }

    /// The payment's short id: its (first) nullifier. Unique among pending payments of both shapes, because no two pending payments share any nullifier.
    pub fn short_id(&self) -> Field {
        match self {
            AnyPayment::One(tx) => tx.short_id(),
            AnyPayment::Two(tx) => tx.short_id(),
        }
    }

    /// Every nullifier the payment spends: one, or two (a, b).
    pub fn nullifiers(&self) -> Vec<Field> {
        match self {
            AnyPayment::One(tx) => vec![tx.nullifier],
            AnyPayment::Two(tx) => tx.nullifiers().to_vec(),
        }
    }

    /// The two output commitments (recipient, change).
    pub fn outputs(&self) -> [Field; 2] {
        match self {
            AnyPayment::One(tx) => tx.outputs(),
            AnyPayment::Two(tx) => tx.outputs(),
        }
    }

    /// Every city the payment credits, with the tuple it is in (`None` for a one-input payment's one city).
    pub fn cities(&self) -> Vec<(Option<TupleSlot>, u32)> {
        match self {
            AnyPayment::One(tx) => vec![(None, u32::from(tx.city))],
            AnyPayment::Two(tx) => tx.tuples().iter().map(|(slot, city, _)| (Some(*slot), *city)).collect(),
        }
    }

    pub fn as_one(&self) -> Option<&PaymentTransaction> {
        match self {
            AnyPayment::One(tx) => Some(tx),
            AnyPayment::Two(_) => None,
        }
    }

    pub fn as_two(&self) -> Option<&TwoInputPayment> {
        match self {
            AnyPayment::Two(tx) => Some(tx),
            AnyPayment::One(_) => None,
        }
    }
}

/// Why a transaction was refused entry to the mempool (distinct from `RejectReason`, which is about a
/// transaction's own validity — a mempool can refuse an otherwise-valid transaction too).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MempoolRejectReason {
    /// N-4's mempool-side twin: "reject two transactions in one mempool with the same nullifier"
    /// (`circuits/plonk/REGISTRY.md` N-4) — whichever arrived first keeps the slot; the second is refused,
    /// never silently replaces it (that would be a fee-based replace-by-fee policy, which is Story 2.9's
    /// call, not this one's).
    NullifierConflict,
    /// JR-11 (`docs/fees.md`): a byte-limited pool (`PaymentMempool::with_byte_limit`) had nothing
    /// lower-priority than the newcomer left to evict.
    MempoolFull,
    /// D-82 §5 (JR-4, I-10, D-26): the payment's two output commitments are equal (`out0 == out1`). Two
    /// identical commitments are the same note twice, which **can never be legitimately mined** (the block's in-block scan
    /// refuses it), so it is refused outright at admission: otherwise one cheap payment, selected by every default
    /// template, stops every block until its epoch passes. The circuit leaves both blindings free, so only the pool can say
    /// so (and the circuit is not changed: D-82 §5).
    SelfDuplicateOutput,
    /// D-82 §5: an output commitment of the payment equals one a pending payment already carries. Mining both would repeat
    /// a commitment inside one block, so the first-seen payment keeps the slot (like `NullifierConflict`) and the second is
    /// refused.
    OutputCommitmentConflict,
}

/// Higher fee-per-byte sorts first; ties break on the nullifier's bytes (arbitrary but deterministic, and
/// unique across the transactions this key set ever holds, since two live entries can never share a
/// nullifier — `insert` enforces that before a key is ever built). `fee_per_byte_milli` is `fee * 1000 /
/// wire_size`, matching the extra decimal digit `mempool::priority::prioritized_transaction::FeePriority`
/// already uses for the same reason: 751-byte payments otherwise round two different fees to the
/// same per-byte integer far too often to order sensibly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct PriorityKey {
    fee_per_byte_milli: u128,
    nullifier: Field,
}

impl PriorityKey {
    /// Story 14.8a: ONE fee-per-byte order for both shapes, each on its own bytes (751 or 1,551; 793 or 1,593); the tie-break is the short id (the first nullifier).
    fn new(tx: &AnyPayment) -> Self {
        let wire_size = tx.wire_size().max(1); // wire_size is always > 0 in practice; never divide by zero
        PriorityKey {
            fee_per_byte_milli: u128::from(tx.fee()).saturating_mul(1000) / u128::from(wire_size),
            nullifier: tx.short_id(),
        }
    }
}

/// The byte budget a pool has unless its owner chose another (DW-116, Jean's JR-11, D-53 §1): **a pool is never
/// unlimited**. 2^24 B (16,777,216 B, about 22,300 payments of 751 B) is the placeholder the node ships with (Story 14.8: it was 2^28 B, half the 2^29 B
/// ceiling of the 6,920 B payment; it keeps that ratio to the 2^25 B ceiling of Story 1.25): half the
/// 2^25 B block ceiling (`phase1_math::BLOCK_CEILING_BYTES`), so a hobbyist box holds it by construction (I-10, D-26). It is NOT a
/// full ceiling block's backlog: a ceiling-wide block (reachable only after the median has grown that far) is twice the pool, and a
/// pool that must hold one is an operator's `with_byte_limit` choice. At the 27,230 B median floor it holds about 616 floor blocks
/// (`docs/fees.md` JR-11). The number is a
/// default and not a consensus constant: it is `[OPEN]` until Story 6.3 measures it, and an operator may lower or raise it
/// with [`PaymentMempool::with_byte_limit`].
pub const DEFAULT_MEMPOOL_MAX_BYTES: u128 = 1 << 24;

/// A fee-per-byte-ordered pool of pending payments of BOTH shapes (Story 14.8a: one pool, one order), keyed so that no two ever share a nullifier.
pub struct PaymentMempool {
    by_priority: BTreeMap<PriorityKey, AnyPayment>,
    /// Every pending nullifier, mapped to its entry's key in `by_priority`, so `remove` (a block that
    /// included it, or `revalidate` dropping it) is one map lookup rather than a scan of the whole pool. ⭐ Story 14.8a: a two-input entry is indexed
    /// under BOTH its nullifiers, so a conflict on either refuses a newcomer of either shape, and a block mining either evicts it.
    nullifiers: std::collections::HashMap<Field, PriorityKey>,
    /// Every pending output commitment, mapped to the short id of the pending payment that carries it (D-82 §5): what makes
    /// a cross-pool duplicate a first-seen-keeps refusal in one lookup. Each pending payment owns exactly two (a payment whose
    /// two are equal is never admitted).
    commitments: std::collections::HashMap<Field, Field>,
    /// ⭐ **Story 4.7 (DW-711, D-815 §2): the relay index.** Every pending payment's TRANSACTION id (the id `body_root` chains, which covers the proof
    /// bytes), computed ONCE at admission under `network`, so a block announced by salted short id is matched against the pool without hashing a proof
    /// again. It is kept on EVERY path that adds or removes an entry (`insert`, its evictions, `remove`, and so `revalidate`), and it is never a
    /// double-spend key: that stays the nullifier.
    relay_ids: std::collections::HashMap<PriorityKey, [u8; 32]>,
    by_relay_id: std::collections::HashMap<[u8; 32], PriorityKey>,
    /// The network the relay index is computed for. `None`: the process-wide setting, read at each admission.
    network: Option<Network>,
    /// JR-11 (`docs/fees.md`): the byte budget `insert` evicts down to, lowest fee-per-byte first, whenever a
    /// newcomer would push total pending bytes over it. **Not an `Option`: there is no unlimited pool** (DW-116), so
    /// no constructor can build one by leaving the limit out. `new()` is [`DEFAULT_MEMPOOL_MAX_BYTES`].
    max_bytes: u128,
    total_bytes: u128,
}

impl Default for PaymentMempool {
    fn default() -> Self {
        Self::new()
    }
}

impl PaymentMempool {
    /// A pool with [`DEFAULT_MEMPOOL_MAX_BYTES`]. **Never unlimited** (DW-116): the mempool is filled by broadcast,
    /// costing the sender zero on-chain bytes, so an unbounded default is an I-10 hole standing on its own.
    pub fn new() -> Self {
        Self::with_byte_limit(DEFAULT_MEMPOOL_MAX_BYTES)
    }

    /// The same pool with an explicit budget: `insert` evicts the lowest fee-per-byte entries first (only entries
    /// with a strictly lower fee-per-byte than the newcomer) whenever admitting a new transaction would push total
    /// pending bytes over `max_bytes` (JR-11).
    pub fn with_byte_limit(max_bytes: u128) -> Self {
        PaymentMempool {
            by_priority: BTreeMap::new(),
            nullifiers: std::collections::HashMap::new(),
            commitments: std::collections::HashMap::new(),
            relay_ids: std::collections::HashMap::new(),
            by_relay_id: std::collections::HashMap::new(),
            network: None,
            max_bytes,
            total_bytes: 0,
        }
    }

    /// Story 4.7: the network the relay index is computed for (a node sets it once, at construction; entries admitted before the call keep their id).
    pub fn with_network(mut self, network: Network) -> Self {
        self.network = Some(network);
        self
    }

    /// The network the relay index is computed under.
    pub fn relay_network(&self) -> Network {
        self.network.unwrap_or_else(Network::get_current_or_user_setting_or_default)
    }

    /// ⭐ Story 4.7: the pending payment whose TRANSACTION id this is (one map lookup and one tree lookup), under [`PaymentMempool::relay_network`].
    pub fn get_by_relay_id(&self, id: &[u8; 32]) -> Option<&AnyPayment> {
        self.by_relay_id.get(id).and_then(|key| self.by_priority.get(key))
    }

    /// ⭐ Story 4.7: every pending payment with its indexed transaction id, in no order: what a salted short id is matched against (one keyed hash per
    /// entry per announcement, the id itself already computed).
    pub fn relay_entries(&self) -> impl Iterator<Item = (&[u8; 32], &AnyPayment)> {
        self.relay_ids.iter().filter_map(|(key, id)| self.by_priority.get(key).map(|tx| (id, tx)))
    }

    /// How many ids the relay index holds (tests pin that it never leaks and never lags the pool).
    pub fn relay_index_len(&self) -> usize {
        self.by_relay_id.len()
    }

    /// The budget this pool evicts down to.
    pub fn max_bytes(&self) -> u128 {
        self.max_bytes
    }

    pub fn len(&self) -> usize {
        self.by_priority.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_priority.is_empty()
    }

    pub fn contains_nullifier(&self, nullifier: &Field) -> bool {
        self.nullifiers.contains_key(nullifier)
    }

    /// The pending ONE-input transaction with this nullifier (its short id, D-22 item 6), if there is one: what compact-block
    /// relay looks a block's ids up by (the two-input list is carried whole until Story 4.7, D-813 item 5). One map lookup and one tree lookup, never a scan.
    pub fn get(&self, nullifier: &Field) -> Option<&PaymentTransaction> {
        self.get_any(nullifier).and_then(AnyPayment::as_one)
    }

    /// The pending payment of either shape that spends this nullifier, if there is one.
    pub fn get_any(&self, nullifier: &Field) -> Option<&AnyPayment> {
        self.nullifiers.get(nullifier).and_then(|key| self.by_priority.get(key))
    }

    /// The sum of every pending transaction's `wire_size()`.
    pub fn total_bytes(&self) -> u128 {
        self.total_bytes
    }

    /// Inserts an already-validated transaction (the caller runs `PaymentValidator::validate` first; this
    /// pool does not re-verify anything). Refuses a second transaction with a nullifier already pending. If
    /// this pool has a byte limit (`with_byte_limit`), evicts the lowest fee-per-byte entries first to make
    /// room, refusing the newcomer instead (`MempoolRejectReason::MempoolFull`) if evicting every entry with a
    /// strictly lower fee-per-byte would still not make room. All or nothing: the eviction set is worked out
    /// first, and a refused newcomer leaves the pool exactly as it was. An equal fee-per-byte never evicts
    /// (the nullifier tiebreak is only an ordering, not a priority), so nobody can churn the pool and its
    /// relay traffic at no extra fee (I-10). Returns the nullifiers of the entries evicted to make room (empty
    /// when nothing was), the same way `revalidate` returns what it dropped, so a caller can update its relay
    /// and inventory state rather than find out later that a pending payment silently vanished.
    ///
    /// Story 14.8a: either shape (`AnyPayment`, or a `PaymentTransaction`/`TwoInputPayment` through `Into`). The evicted entries are named by their
    /// short ids (a two-input entry by its first nullifier).
    pub fn insert(&mut self, tx: impl Into<AnyPayment>) -> Result<Vec<Field>, MempoolRejectReason> {
        let tx = tx.into();
        let (key, victims) = self.plan_admission(&tx)?;
        let size = u128::from(tx.wire_size());
        let mut evicted_nullifiers = Vec::with_capacity(victims.len());
        for k in victims {
            let evicted = self.by_priority.remove(&k).expect("just read this key from the map");
            self.unindex_relay_id(&k);
            for nf in evicted.nullifiers() {
                self.nullifiers.remove(&nf);
            }
            self.forget_commitments(&evicted);
            self.total_bytes -= u128::from(evicted.wire_size());
            evicted_nullifiers.push(evicted.short_id());
        }
        for nf in tx.nullifiers() {
            self.nullifiers.insert(nf, key);
        }
        for c in tx.outputs() {
            self.commitments.insert(c, tx.short_id());
        }
        self.total_bytes += size;
        // Story 4.7: the transaction id, once. A payment the layout cannot encode has no id and is simply not relayable by id (admission never lets one in).
        if let Ok(id) = tx.transaction_id_for_network(self.relay_network()) {
            self.relay_ids.insert(key, id);
            self.by_relay_id.insert(id, key);
        }
        self.by_priority.insert(key, tx);
        Ok(evicted_nullifiers)
    }

    /// Whether `insert` would admit `tx` right now, **without changing anything and without a proof**: the nullifier is not
    /// already pending, and either there is room or evicting strictly lower fee-per-byte entries would make it. The node
    /// asks this *before* it verifies a proof (Story 2.6c: cheap before expensive), so a payment this pool would refuse
    /// anyway never costs a verification. Not a junk filter: the fee is unbacked until the proof verifies (D-25 item 4).
    pub fn would_admit(&self, tx: &AnyPayment) -> Result<(), MempoolRejectReason> {
        self.plan_admission(tx).map(|_| ())
    }

    /// The admission decision shared by `insert` and `would_admit`: the newcomer's key and the keys to evict for it, or
    /// the reason it is refused. Reads only.
    fn plan_admission(&self, tx: &AnyPayment) -> Result<(PriorityKey, Vec<PriorityKey>), MempoolRejectReason> {
        // Story 14.8a: a conflict on ANY nullifier the newcomer spends (either of a two-input payment's two), against a pending payment of either shape.
        if tx.nullifiers().iter().any(|nf| self.nullifiers.contains_key(nf)) {
            return Err(MempoolRejectReason::NullifierConflict);
        }
        let [out0, out1] = tx.outputs();
        if out0 == out1 {
            return Err(MempoolRejectReason::SelfDuplicateOutput);
        }
        if self.commitments.contains_key(&out0) || self.commitments.contains_key(&out1) {
            return Err(MempoolRejectReason::OutputCommitmentConflict);
        }
        let key = PriorityKey::new(tx);
        let size = u128::from(tx.wire_size());
        let limit = self.max_bytes;
        let mut victims = Vec::new();
        let mut remaining = self.total_bytes;
        for (k, pending) in &self.by_priority {
            if remaining + size <= limit {
                break;
            }
            if k.fee_per_byte_milli >= key.fee_per_byte_milli {
                break;
            }
            victims.push(*k);
            remaining -= u128::from(pending.wire_size());
        }
        if remaining + size > limit {
            return Err(MempoolRejectReason::MempoolFull);
        }
        Ok((key, victims))
    }

    /// Removes the transaction that spends this nullifier (a block that included it, or the sender withdrawing it), if it is
    /// still pending. Story 14.8a: a two-input entry is found by EITHER of its nullifiers and leaves under both.
    pub fn remove(&mut self, nullifier: &Field) -> Option<AnyPayment> {
        let key = *self.nullifiers.get(nullifier)?;
        let tx = self.by_priority.remove(&key)?;
        self.unindex_relay_id(&key);
        for nf in tx.nullifiers() {
            self.nullifiers.remove(&nf);
        }
        self.forget_commitments(&tx);
        self.total_bytes -= u128::from(tx.wire_size());
        Some(tx)
    }

    /// Story 4.7: drops an entry's transaction id from the relay index.
    fn unindex_relay_id(&mut self, key: &PriorityKey) {
        if let Some(id) = self.relay_ids.remove(key) {
            if self.by_relay_id.get(&id) == Some(key) {
                self.by_relay_id.remove(&id);
            }
        }
    }

    /// Releases the output commitments `tx` held in the index (only those it owns).
    fn forget_commitments(&mut self, tx: &AnyPayment) {
        let owner = tx.short_id();
        for c in tx.outputs() {
            if self.commitments.get(&c) == Some(&owner) {
                self.commitments.remove(&c);
            }
        }
    }

    /// The pending nullifiers, for tests that pin the double index never leaks.
    #[cfg(test)]
    pub(crate) fn nullifier_count(&self) -> usize {
        self.nullifiers.len()
    }

    /// The pending output commitments, for tests that pin the index never leaks.
    #[cfg(test)]
    pub(crate) fn commitment_count(&self) -> usize {
        self.commitments.len()
    }

    /// Drops every pending transaction no longer valid at `height`: mirrors `PaymentValidator::validate`'s own
    /// epoch (its cheap arithmetic step), root-window and nullifier checks -- the only checks that can turn a
    /// once-valid transaction stale purely from the passage of time (an epoch boundary crossed while it sat in
    /// the pool, its root aging out of the window, or its nullifier being mined by someone else's
    /// transaction). Returns the nullifiers actually removed. A storage error from either state lookup is
    /// propagated, never silently treated as "still valid" (mirroring `validate`'s own contract).
    pub fn revalidate(
        &mut self,
        height: u64,
        blocks_per_epoch: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<Vec<Field>, RejectReason> {
        // Same guard `PaymentValidator::validate` applies (follow-up review finding): without it, a caller
        // passing a `height` inconsistent with `roots`/`nullifiers`'s actual tip would get a silently wrong
        // staleness judgment (transactions kept or dropped against the wrong chain position) instead of a
        // rejected call.
        check_height_consistency(height, roots, nullifiers)?;
        let expected_epoch = phase1_math::epoch_at_height_in(height, blocks_per_epoch);
        let mut stale = Vec::new();
        for tx in self.by_priority.values() {
            let root_ok = roots.contains(&tx.root()).map_err(|e| RejectReason::Internal(e.to_string()))?;
            // Story 14.8a: a two-input entry is stale when EITHER of its nullifiers has been mined (a mined nullifier evicts every entry that spends it).
            let mut nullifier_spent = false;
            for nf in tx.nullifiers() {
                nullifier_spent |= nullifiers.contains(&nf).map_err(|e| RejectReason::Internal(e.to_string()))?;
            }
            if tx.epoch() != expected_epoch || !root_ok || nullifier_spent {
                stale.push(tx.short_id());
            }
        }
        for nf in &stale {
            self.remove(nf);
        }
        Ok(stale)
    }

    /// Every pending transaction, **highest fee-per-byte first** — the real block-building order (Story
    /// 6.3's attack surface), never a placeholder.
    pub fn ordered(&self) -> impl Iterator<Item = &AnyPayment> {
        self.by_priority.values().rev()
    }

    /// The spec's "Full block" matrix row, extended by D-34/D-35's rational default block template (H-7,
    /// JR-4: "add a payment only if the coinbase does not fall", threshold 1.0): walks `ordered()` (highest
    /// fee-per-byte first) and stops, **before** the byte cap and before a transaction whose own fee does not
    /// cover the *marginal* width penalty (`phase1_math::width_penalty`) it would newly cause at the current
    /// effective median `m` — since `coinbase = R + fees - P` (D-34), including such a payment would shrink
    /// the coinbase, and a rational template never does that. Below `m` the marginal penalty is always zero
    /// (`width_penalty` returns 0 for `w <= m`), so this never changes behaviour under ordinary load; it only
    /// matters once a block is already wide enough to be paying a penalty. AGC's transactions are fixed-size
    /// on the wire (751 B, or 1,551 B behind a trailer: D-909), so this is a plain greedy walk, never a bin-packing
    /// search. `cap` is `BlockWidthWindows::max_block_bytes()` / `phase1_math::max_block_bytes(m)`'s own
    /// result; `m` is `BlockWidthWindows::effective_median()` / `phase1_math::effective_median(..)` -- this
    /// function only selects from the mempool under numbers already computed elsewhere. `reserved_bytes` is
    /// whatever the body carries besides these payments (the coinbase, the counts and the items; NOT the header, which is outside the fee weight
    /// since Story 17.18, so `cap` and `m` are fee weights): it counts against `cap`
    /// and toward the width the penalty is charged on, so the template never overfills the cap or misjudges
    /// the marginal penalty by leaving those bytes out.
    ///
    /// Story 14.8a: both shapes in ONE fee-per-byte walk, each charged its own bytes (751, 1,551, 793 or 1,593); the template places each selected payment in its own list.
    pub fn select_for_block(&self, cap: u128, m: u128, reserved_bytes: u128) -> Vec<&AnyPayment> {
        let mut selected = Vec::new();
        if reserved_bytes > cap {
            return selected;
        }
        let mut used: u128 = reserved_bytes;
        for tx in self.ordered() {
            let size = u128::from(tx.wire_size());
            let new_used = used + size;
            if new_used > cap {
                break;
            }
            let marginal_penalty = phase1_math::width_penalty(new_used, m)
                .checked_sub(phase1_math::width_penalty(used, m))
                .expect("width_penalty is monotonically non-decreasing in w for a fixed m");
            if u128::from(tx.fee()) < marginal_penalty {
                // The coinbase would fall by including this payment (H-7, JR-4): a rational template skips
                // it. Skip rather than stop: `PriorityKey` orders by a *truncated* milli-fee-per-byte with a
                // nullifier tiebreak, so a later transaction in the same bucket can carry a slightly higher
                // absolute fee that does clear this same marginal penalty.
                continue;
            }
            used = new_used;
            selected.push(tx);
        }
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validation::payment::{PairCarried, CT_LEN, PAIR_TAG_LEN};

    /// The carried bytes of every test payment: no trailer (the 751 B or 793 B payment).
    fn carried() -> PairCarried {
        PairCarried { ct0: [0u8; CT_LEN], tag0: [0u8; PAIR_TAG_LEN], ct1: [0u8; CT_LEN], tag1: [0u8; PAIR_TAG_LEN], trailer: None }
    }

    fn nf(n: u8) -> Field {
        let mut f = [0u8; 32];
        f[31] = n;
        f
    }

    fn out(prefix: u8, tag: u8) -> Field {
        let mut f = [0u8; 32];
        f[30] = prefix;
        f[31] = tag;
        f
    }

    fn tx(fee: u64, nullifier_tag: u8) -> PaymentTransaction {
        PaymentTransaction {
            root: [0u8; 32],
            epoch: 0,
            city: 0,
            fee,
            owed: 0,
            nullifier: nf(nullifier_tag),
            // Distinct per nullifier tag and from each other (D-82 §5: a pool refuses equal commitments).
            out0: out(0x10, nullifier_tag),
            out1: out(0x20, nullifier_tag),
            carried: carried(),
            proof: vec![0u8; 512], // the PLONK proof's size (D-234), so wire_size is realistic: 751
        }
    }

    /// D-82 §5 (i): a payment whose two outputs are one commitment can never be mined; it is refused at admission with its
    /// own reason, and the pool is untouched.
    #[test]
    fn a_payment_with_equal_output_commitments_is_refused_at_admission() {
        let mut pool = PaymentMempool::new();
        let mut bad = tx(1_000_000, 1);
        bad.out1 = bad.out0;
        assert_eq!(pool.would_admit(&bad.clone().into()).unwrap_err(), MempoolRejectReason::SelfDuplicateOutput);
        assert_eq!(pool.insert(bad).unwrap_err(), MempoolRejectReason::SelfDuplicateOutput);
        assert!(pool.is_empty());
        assert_eq!(pool.commitment_count(), 0);
    }

    /// D-82 §5 (i), cross-pool: a commitment a pending payment already carries is first-seen-keeps, like a nullifier.
    #[test]
    fn a_commitment_already_pending_is_first_seen_keeps() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(1_000, 1)).unwrap();
        for which in 0..2 {
            let mut second = tx(9_000_000, 2);
            if which == 0 {
                second.out0 = out(0x20, 1); // the first's change
            } else {
                second.out1 = out(0x10, 1); // the first's recipient
            }
            assert_eq!(pool.insert(second).unwrap_err(), MempoolRejectReason::OutputCommitmentConflict);
        }
        assert_eq!(pool.len(), 1);
        // Once the first leaves (mined, stale, evicted), its commitments are free again and the index does not leak.
        pool.remove(&nf(1)).unwrap();
        assert_eq!(pool.commitment_count(), 0);
        let mut again = tx(2_000, 2);
        again.out0 = out(0x20, 1);
        pool.insert(again).unwrap();
        assert_eq!(pool.commitment_count(), 2);
    }

    #[test]
    fn eviction_releases_the_evicted_payments_commitments() {
        let one = u128::from(tx(0, 0).wire_size());
        let mut pool = PaymentMempool::with_byte_limit(one);
        pool.insert(tx(1_000, 1)).unwrap();
        pool.insert(tx(900_000, 2)).unwrap(); // evicts the first
        assert_eq!(pool.commitment_count(), 2);
        assert!(pool.contains_nullifier(&nf(2)) && !pool.contains_nullifier(&nf(1)));
    }

    #[test]
    fn orders_by_fee_per_byte_highest_first() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(1_000, 1)).unwrap();
        pool.insert(tx(50_000, 2)).unwrap();
        pool.insert(tx(10_000, 3)).unwrap();
        let order: Vec<u64> = pool.ordered().map(|t| t.fee()).collect();
        assert_eq!(order, vec![50_000, 10_000, 1_000], "highest fee-per-byte must come first");
    }

    #[test]
    fn a_second_transaction_with_the_same_nullifier_is_refused() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(1_000, 7)).unwrap();
        let err = pool.insert(tx(999_999, 7)).unwrap_err();
        assert_eq!(err, MempoolRejectReason::NullifierConflict);
        // The first transaction's own fee is what stays, not silently replaced by the higher-fee second one.
        assert_eq!(pool.len(), 1);
        assert_eq!(pool.ordered().next().unwrap().fee(), 1_000);
    }

    #[test]
    fn remove_frees_the_nullifier_for_a_later_transaction() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(1_000, 9)).unwrap();
        assert!(pool.contains_nullifier(&nf(9)));
        let removed = pool.remove(&nf(9)).unwrap();
        assert_eq!(removed.fee(), 1_000);
        assert!(!pool.contains_nullifier(&nf(9)));
        assert!(pool.is_empty());
        // Now a fresh spend of the same nullifier (e.g. it was mined, and this is the reorg case) can enter.
        pool.insert(tx(2_000, 9)).unwrap();
        assert_eq!(pool.len(), 1);
    }

    #[test]
    fn removing_an_absent_nullifier_is_a_harmless_none() {
        let mut pool = PaymentMempool::new();
        assert!(pool.remove(&nf(1)).is_none());
    }

    #[test]
    fn full_block_leaves_out_the_lowest_fee_per_byte() {
        // The spec's matrix row: "Full block | over the byte cap | lowest fee-per-byte left out". Four
        // transactions, each the same wire size (`tx`'s fixed `proof` length), so the cap is set
        // to fit exactly three of them — the three highest fee-per-byte must be selected, and the lowest
        // must be the one left out.
        let mut pool = PaymentMempool::new();
        pool.insert(tx(10_000, 1)).unwrap(); // lowest fee-per-byte
        pool.insert(tx(50_000, 2)).unwrap();
        pool.insert(tx(40_000, 3)).unwrap();
        pool.insert(tx(30_000, 4)).unwrap();

        let one_tx_size = u128::from(tx(0, 0).wire_size());
        let cap = one_tx_size * 3; // room for exactly three of the four

        // Well under the floor even after all four, so the rational-template penalty check never binds here:
        // only the byte cap decides this test.
        let selected = pool.select_for_block(cap, phase1_math::MEDIAN_FLOOR_BYTES, 0);
        let selected_fees: Vec<u64> = selected.iter().map(|t| t.fee()).collect();

        assert_eq!(selected.len(), 3, "exactly three transactions fit under the cap");
        assert_eq!(selected_fees, vec![50_000, 40_000, 30_000], "highest fee-per-byte selected first, in order");
        assert!(!selected_fees.contains(&10_000), "the lowest fee-per-byte transaction must be left out");
    }

    #[test]
    fn a_cap_too_small_for_even_one_transaction_selects_nothing() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(10_000, 1)).unwrap();
        let selected = pool.select_for_block(1, phase1_math::MEDIAN_FLOOR_BYTES, 0);
        assert!(selected.is_empty());
    }

    #[test]
    fn a_cap_with_room_to_spare_selects_everything() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(10_000, 1)).unwrap();
        pool.insert(tx(50_000, 2)).unwrap();
        let generous_cap = u128::from(tx(0, 0).wire_size()) * 10;
        let selected = pool.select_for_block(generous_cap, phase1_math::MEDIAN_FLOOR_BYTES, 0);
        assert_eq!(selected.len(), 2);
    }

    /// D-34/D-35 (H-7, JR-4): a rational default template adds a payment only if doing so does not shrink the
    /// coinbase, i.e. only while its own fee covers the *marginal* width penalty it would newly cause. Three
    /// equal-size transactions, a cap with room for all three, but the third's fee cannot cover the marginal
    /// penalty of pushing the block from 2m to 3m bytes -- so it must be excluded even though the byte cap has
    /// room to spare.
    #[test]
    fn a_marginal_penalty_exceeding_the_fee_stops_the_rational_template_before_the_cap_does() {
        let mut pool = PaymentMempool::new();
        let one_tx_size = u128::from(tx(0, 0).wire_size());
        let m = one_tx_size; // already at the effective median after exactly one transaction
        let cap = one_tx_size * 10; // generous: the cap must never be what stops this test

        let marginal_2 = phase1_math::width_penalty(2 * m, m) - phase1_math::width_penalty(m, m);
        let marginal_3 = phase1_math::width_penalty(3 * m, m) - phase1_math::width_penalty(2 * m, m);
        assert!(marginal_3 > marginal_2, "the penalty grows superlinearly above the median");

        // Fees well apart (not just past each threshold by 1): at this wire size, `PriorityKey`'s
        // `fee_per_byte_milli` is `fee * 1000 / 751`, so fees only a few units apart round to the *same*
        // milli-fee-per-byte and the nullifier tiebreak (not the fee) would decide processing order --
        // defeating the point of this test. Comfortable multiplicative margins avoid that.
        let fee_2 = u64::try_from(marginal_2 * 2).expect("fits u64 at this test's scale"); // clears its own marginal penalty with room to spare
        let fee_3 = u64::try_from(marginal_2 / 4).expect("fits u64 at this test's scale"); // strictly the lowest fee; also well under its own (larger) marginal penalty
        let fee_1 = u64::try_from(marginal_3 * 5).expect("fits u64 at this test's scale"); // trivially clears a zero marginal penalty (used starts at 0, far below m), and is the clear highest

        pool.insert(tx(fee_1, 1)).unwrap();
        pool.insert(tx(fee_2, 2)).unwrap();
        pool.insert(tx(fee_3, 3)).unwrap();

        let selected = pool.select_for_block(cap, m, 0);
        let selected_tags: Vec<u8> = selected.iter().map(|t| t.short_id()[31]).collect();
        assert_eq!(
            selected_tags,
            vec![1, 2],
            "tx 3's fee does not cover the marginal penalty of a third transaction, so it is excluded though the byte cap has room to spare"
        );
    }

    /// DW-116: an unlimited pool cannot be built by default. `new()`, `default()` and an explicit limit all carry a finite
    /// budget, and a pool made by default evicts when it is full of default-sized room (checked with a tiny limit,
    /// so the test does not need 2^24 bytes of payments).
    #[test]
    fn a_pool_built_by_default_has_a_finite_byte_limit() {
        assert_eq!(PaymentMempool::new().max_bytes(), DEFAULT_MEMPOOL_MAX_BYTES);
        assert_eq!(PaymentMempool::default().max_bytes(), DEFAULT_MEMPOOL_MAX_BYTES);
        assert!(DEFAULT_MEMPOOL_MAX_BYTES > 0 && DEFAULT_MEMPOOL_MAX_BYTES < phase1_math::BLOCK_CEILING_BYTES);
        assert_eq!(PaymentMempool::with_byte_limit(7).max_bytes(), 7);
    }

    #[test]
    fn a_byte_limited_pool_evicts_the_lowest_fee_per_byte_to_make_room() {
        let one_tx_size = u128::from(tx(0, 0).wire_size());
        let mut pool = PaymentMempool::with_byte_limit(one_tx_size * 2); // room for exactly two
        assert!(pool.insert(tx(10_000, 1)).unwrap().is_empty(), "nothing is evicted while there is room");
        assert!(pool.insert(tx(20_000, 2)).unwrap().is_empty());
        // A third, higher-fee transaction evicts the lowest fee-per-byte one to make room, and says so.
        assert_eq!(pool.insert(tx(30_000, 3)).unwrap(), vec![nf(1)]);
        assert_eq!(pool.len(), 2);
        assert!(!pool.contains_nullifier(&nf(1)), "the lowest fee-per-byte transaction must be evicted");
        assert!(pool.contains_nullifier(&nf(2)));
        assert!(pool.contains_nullifier(&nf(3)));
        assert_eq!(pool.total_bytes(), one_tx_size * 2);
    }

    #[test]
    fn a_byte_limited_pool_refuses_a_newcomer_with_nothing_lower_priority_to_evict() {
        let one_tx_size = u128::from(tx(0, 0).wire_size());
        let mut pool = PaymentMempool::with_byte_limit(one_tx_size); // room for exactly one
        pool.insert(tx(50_000, 1)).unwrap();
        let err = pool.insert(tx(10_000, 2)).unwrap_err(); // lower fee-per-byte than the incumbent
        assert_eq!(err, MempoolRejectReason::MempoolFull);
        assert_eq!(pool.len(), 1);
        assert!(pool.contains_nullifier(&nf(1)));
    }

    /// Review finding: eviction used to remove the lowest entries one at a time and only then discover it
    /// still could not make room, losing them *and* refusing the newcomer. Now the eviction set is decided
    /// first: a limit smaller than one transaction refuses the newcomer and leaves the pool untouched.
    #[test]
    fn a_refused_newcomer_evicts_nothing() {
        let one_tx_size = u128::from(tx(0, 0).wire_size());
        let mut pool = PaymentMempool::with_byte_limit(one_tx_size * 2);
        pool.insert(tx(10_000, 1)).unwrap();
        pool.insert(tx(20_000, 2)).unwrap();
        // Shrink the budget below one transaction: even evicting both incumbents cannot make room.
        pool.max_bytes = one_tx_size - 1;
        let err = pool.insert(tx(90_000, 3)).unwrap_err();
        assert_eq!(err, MempoolRejectReason::MempoolFull);
        assert_eq!(pool.len(), 2, "a refused newcomer must not have evicted anything");
        assert!(pool.contains_nullifier(&nf(1)) && pool.contains_nullifier(&nf(2)));
        assert_eq!(pool.total_bytes(), one_tx_size * 2);
    }

    /// Review finding (I-10): `PriorityKey`'s nullifier tiebreak let a newcomer at the *same* fee-per-byte
    /// evict an incumbent whose nullifier merely sorted lower, so anyone could churn the pool for free.
    #[test]
    fn an_equal_fee_per_byte_newcomer_never_evicts() {
        let one_tx_size = u128::from(tx(0, 0).wire_size());
        let mut pool = PaymentMempool::with_byte_limit(one_tx_size);
        pool.insert(tx(10_000, 1)).unwrap();
        let err = pool.insert(tx(10_000, 200)).unwrap_err(); // same fee, a nullifier that sorts higher
        assert_eq!(err, MempoolRejectReason::MempoolFull);
        assert!(pool.contains_nullifier(&nf(1)));
        assert!(!pool.contains_nullifier(&nf(200)));
    }

    /// `remove` and `revalidate` must give their bytes back to the budget, or a byte-limited pool slowly
    /// fills with bytes that are no longer in it.
    #[test]
    fn remove_and_revalidate_give_their_bytes_back_to_the_budget() {
        let one_tx_size = u128::from(tx(0, 0).wire_size());
        let mut pool = PaymentMempool::with_byte_limit(one_tx_size * 2);
        pool.insert(tx(10_000, 1)).unwrap();
        pool.insert(tx(20_000, 2)).unwrap();
        pool.remove(&nf(1)).unwrap();
        assert_eq!(pool.total_bytes(), one_tx_size);

        // tx 2's nullifier is mined, so revalidate drops it.
        let mut roots = RootWindow::in_memory();
        roots.push(1, [0u8; 32]).unwrap();
        let mut nulls = NullifierSet::in_memory();
        nulls.begin_block(1).unwrap();
        nulls.insert_if_absent(nf(2)).unwrap();
        nulls.commit_block().unwrap();
        assert_eq!(pool.revalidate(2, phase1_math::BLOCKS_PER_EPOCH, &roots, &nulls).unwrap(), vec![nf(2)]);
        assert_eq!(pool.total_bytes(), 0);

        // The freed budget admits two newcomers with no eviction at all, even at the lowest fee.
        pool.insert(tx(1, 3)).unwrap();
        pool.insert(tx(1, 4)).unwrap();
        assert_eq!(pool.len(), 2);
        assert_eq!(pool.total_bytes(), one_tx_size * 2);
    }

    /// `revalidate`'s root condition on its own: epoch right, nullifier unspent, but the root has left the
    /// root window (`ROOT_WINDOW_LEN`: 100 blocks at 120 s, 200 at Story 1.25's 60 s). Without this, dropping `!root_ok` from the staleness test broke nothing.
    #[test]
    fn revalidate_drops_a_transaction_whose_root_aged_out_of_the_window() {
        let root_at = |h: u64| {
            let mut f = [0u8; 32];
            f[24..].copy_from_slice(&h.to_be_bytes());
            f
        };
        let window = crate::chain_storage::roots::ROOT_WINDOW_LEN;
        let mut roots = RootWindow::in_memory();
        for h in 1..=window + 1 {
            roots.push(h, root_at(h)).unwrap();
        }
        let nulls = NullifierSet::in_memory();
        let mut pool = PaymentMempool::new();
        let mut aged = tx(10_000, 1);
        aged.root = root_at(1); // window + 1 blocks back from the tip: out of the window
        let mut fresh = tx(10_000, 2);
        fresh.root = root_at(2); // exactly `window` blocks back: still in it
        pool.insert(aged).unwrap();
        pool.insert(fresh).unwrap();
        let stale = pool.revalidate(window + 2, phase1_math::BLOCKS_PER_EPOCH, &roots, &nulls).unwrap();
        assert_eq!(stale, vec![nf(1)]);
        assert!(pool.contains_nullifier(&nf(2)));
        assert_eq!(pool.len(), 1);
    }

    /// The header and coinbase bytes a block carries count against the cap: with room for three payments
    /// but one payment's worth already reserved, only two are selected.
    #[test]
    fn reserved_bytes_count_against_the_cap() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(10_000, 1)).unwrap();
        pool.insert(tx(20_000, 2)).unwrap();
        pool.insert(tx(30_000, 3)).unwrap();
        let one_tx_size = u128::from(tx(0, 0).wire_size());
        let cap = one_tx_size * 3;
        let fees: Vec<u64> = pool
            .select_for_block(cap, phase1_math::MEDIAN_FLOOR_BYTES, one_tx_size)
            .iter()
            .map(|t| t.fee())
            .collect();
        assert_eq!(fees, vec![30_000, 20_000]);
        assert!(pool.select_for_block(cap, phase1_math::MEDIAN_FLOOR_BYTES, cap + 1).is_empty());
    }

    /// Review finding: the rational template used to *stop* at the first payment whose fee did not cover the
    /// marginal penalty. The walk is by fee per byte, and the penalty a payment adds grows with its BYTES, so the payment walked first can be the one
    /// that cannot pay for its width while a later, narrower one can; the later one must still be taken. (Story 14.8: the old form of this test
    /// relied on two fees one unit apart sharing a milli-fee-per-byte bucket, which a 751 B payment no longer allows (1,000/751 > 1), so the property is pinned
    /// with payments of different widths, which is what makes the first one in the walk unprofitable.)
    #[test]
    fn the_rational_template_skips_a_payment_rather_than_stopping_at_it() {
        let m: u128 = 2_000;
        let reserved: u128 = 1_500;
        let mut wide = tx(490_000, 1);
        wide.carried.trailer = Some(Box::new([0u8; crate::validation::payment::PAIR_TRAILER_LEN])); // 1,551 B on the wire: a wide payment (a first payment's trailer)
        let narrow = tx(200_000, 2); // 751 B
        let (w, n) = (u128::from(wide.wire_size()), u128::from(narrow.wire_size()));
        let p_wide = phase1_math::width_penalty(reserved + w, m) - phase1_math::width_penalty(reserved, m);
        let p_narrow = phase1_math::width_penalty(reserved + n, m) - phase1_math::width_penalty(reserved, m);
        assert!(u128::from(wide.fee) < p_wide, "the wide payment cannot pay for its width: {} < {p_wide}", wide.fee);
        assert!(u128::from(narrow.fee) >= p_narrow, "the narrow one can: {} >= {p_narrow}", narrow.fee);
        let mut pool = PaymentMempool::new();
        pool.insert(wide).unwrap();
        pool.insert(narrow).unwrap();
        assert_eq!(pool.ordered().next().unwrap().fee(), 490_000, "the wide payment is walked first (more fee per byte)");
        let fees: Vec<u64> = pool.select_for_block(w * 10, m, reserved).iter().map(|t| t.fee()).collect();
        assert_eq!(fees, vec![200_000], "the unprofitable first payment is skipped, not a reason to stop");
    }

    #[test]
    fn revalidate_drops_a_transaction_whose_epoch_boundary_has_passed() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(10_000, 1)).unwrap();
        // tx(..)'s root, pushed at height - 1 so the new height/tip consistency guard is satisfied and only
        // the epoch condition is under test (an empty window would make every transaction stale regardless).
        let mut roots = RootWindow::in_memory();
        roots.push(phase1_math::BLOCKS_PER_EPOCH - 1, [0u8; 32]).unwrap();
        let nulls = NullifierSet::in_memory();
        // tx(..)'s epoch is 0; a height far into epoch 1 makes it stale by the epoch check alone.
        let stale = pool.revalidate(phase1_math::BLOCKS_PER_EPOCH, phase1_math::BLOCKS_PER_EPOCH, &roots, &nulls).unwrap();
        assert_eq!(stale, vec![nf(1)]);
        assert!(pool.is_empty());
    }

    #[test]
    fn revalidate_drops_a_transaction_whose_nullifier_was_mined() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(10_000, 1)).unwrap();
        let mut roots = RootWindow::in_memory();
        roots.push(1, [0u8; 32]).unwrap(); // tx(..)'s root, so only the nullifier condition is under test
        let mut nulls = NullifierSet::in_memory();
        nulls.begin_block(1).unwrap();
        nulls.insert_if_absent(nf(1)).unwrap();
        nulls.commit_block().unwrap();
        // height 2: both engines' tip is 1, satisfying the new height/tip consistency guard.
        let stale = pool.revalidate(2, phase1_math::BLOCKS_PER_EPOCH, &roots, &nulls).unwrap();
        assert_eq!(stale, vec![nf(1)]);
        assert!(pool.is_empty());
    }

    #[test]
    fn revalidate_keeps_a_transaction_that_is_still_good() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(10_000, 1)).unwrap();
        let nulls = NullifierSet::in_memory();
        // tx(..)'s root is all-zero and never in an empty window, so it must be pushed for the transaction to
        // still count as good.
        let mut roots = RootWindow::in_memory();
        roots.push(1, [0u8; 32]).unwrap();
        // height 2: roots' tip is 1, satisfying the new height/tip consistency guard (nulls' tip is None,
        // unconstrained).
        let stale = pool.revalidate(2, phase1_math::BLOCKS_PER_EPOCH, &roots, &nulls).unwrap();
        assert!(stale.is_empty());
        assert_eq!(pool.len(), 1);
    }

    /// Follow-up review finding: `revalidate` needs the same height/tip consistency guard `validate` has --
    /// without it, a caller passing a `height` inconsistent with `roots`' actual tip would get a silently
    /// wrong staleness judgment instead of a rejected call.
    #[test]
    fn revalidate_refuses_a_height_inconsistent_with_the_root_windows_tip() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(10_000, 1)).unwrap();
        let mut roots = RootWindow::in_memory();
        roots.push(1, [0u8; 32]).unwrap(); // tip = 1, so only height 2 is consistent
        let nulls = NullifierSet::in_memory();
        match pool.revalidate(5, phase1_math::BLOCKS_PER_EPOCH, &roots, &nulls) {
            Err(RejectReason::Internal(_)) => {},
            other => panic!("a height inconsistent with the root window's tip must be refused, got {other:?}"),
        }
        // Refused before anything is dropped.
        assert_eq!(pool.len(), 1);
    }

    // ---- Story 14.8a: one pool, both shapes ------------------------------------------------------------------------------------------------------

    /// A two-input payment spending nullifiers `a` and `b` (tags), with outputs distinct from every `tx()` and from each other.
    fn tx2(fee: u64, a: u8, b: u8) -> TwoInputPayment {
        TwoInputPayment {
            root: [0u8; 32],
            nf_a: nf(a),
            nf_b: nf(b),
            out0: out(0x30, a),
            out1: out(0x40, a),
            epoch: 0,
            city_a: 0,
            owed_a: 0,
            city_b: 0,
            owed_b: 0,
            fee,
            carried: carried(),
            proof: vec![0u8; 512],
        }
    }

    /// The pool indexes a two-input entry under BOTH nullifiers: a newcomer of either shape that spends either one is refused (first seen keeps the
    /// slot, no replace-by-fee), in both directions; the index never leaks.
    #[test]
    fn story_14_8a_a_pending_conflict_on_either_nullifier_refuses_the_newcomer() {
        // The two-input payment first, then a one-input spend of each of its nullifiers, at a far higher fee.
        let mut pool = PaymentMempool::new();
        pool.insert(tx2(1_000_000, 1, 2)).unwrap();
        assert_eq!(pool.nullifier_count(), 2, "indexed under both nullifiers");
        for n in [1, 2] {
            let one: AnyPayment = tx(900_000_000, n).into();
            assert_eq!(pool.would_admit(&one).unwrap_err(), MempoolRejectReason::NullifierConflict, "one-input spend of n{n}");
            assert_eq!(pool.insert(tx(900_000_000, n)).unwrap_err(), MempoolRejectReason::NullifierConflict);
        }
        // A second two-input payment sharing one nullifier.
        assert_eq!(pool.insert(tx2(900_000_000, 2, 3)).unwrap_err(), MempoolRejectReason::NullifierConflict);
        assert_eq!(pool.len(), 1);
        // The reverse: a one-input payment first, then a two-input payment spending its nullifier in either slot.
        let mut pool = PaymentMempool::new();
        pool.insert(tx(1_000, 5)).unwrap();
        assert_eq!(pool.insert(tx2(900_000_000, 5, 6)).unwrap_err(), MempoolRejectReason::NullifierConflict, "slot a");
        assert_eq!(pool.insert(tx2(900_000_000, 4, 5)).unwrap_err(), MempoolRejectReason::NullifierConflict, "slot b");
        assert_eq!((pool.len(), pool.nullifier_count()), (1, 1));
    }

    /// A block mining EITHER nullifier evicts the two-input entry (`revalidate`), and removing it by either nullifier frees both and its commitments.
    #[test]
    fn story_14_8a_a_mined_nullifier_evicts_the_two_input_entry() {
        for mined in [1u8, 2u8] {
            let mut pool = PaymentMempool::new();
            pool.insert(tx2(1_000_000, 1, 2)).unwrap();
            pool.insert(tx(1_000_000, 9)).unwrap();
            let mut roots = RootWindow::in_memory();
            roots.push(0, [0u8; 32]).unwrap();
            let mut spent = NullifierSet::in_memory();
            spent.begin_block(0).unwrap();
            spent.insert_if_absent(nf(mined)).unwrap();
            spent.commit_block().unwrap();
            // Height 1 sits on tip 0; the root is in the window and the epoch is right, so only the mined nullifier makes the entry stale.
            let dropped = pool.revalidate(1, phase1_math::BLOCKS_PER_EPOCH, &roots, &spent).unwrap();
            assert_eq!(dropped, vec![nf(1)], "the two-input entry, named by its short id (n1), mined n{mined}; the one-input payment stays");
            assert!(pool.get(&nf(9)).is_some());
            assert!(pool.get_any(&nf(1)).is_none() && pool.get_any(&nf(2)).is_none());
            assert!(!pool.contains_nullifier(&nf(1)) && !pool.contains_nullifier(&nf(2)));
        }
        let mut pool = PaymentMempool::new();
        pool.insert(tx2(1_000_000, 1, 2)).unwrap();
        let removed = pool.remove(&nf(2)).expect("found by its SECOND nullifier");
        assert!(removed.as_two().is_some());
        assert_eq!((pool.len(), pool.nullifier_count(), pool.commitment_count(), pool.total_bytes()), (0, 0, 0, 0));
    }

    /// ONE fee-per-byte order over both shapes, each charged its own bytes: a two-input payment at the D-25 floor (894 x 793) and a one-input payment at
    /// the floor (894 x 751) pay the same per byte; a richer one of either shape is walked first; the selection charges 793 B for a two-input entry.
    #[test]
    fn story_14_8a_the_template_orders_both_shapes_by_fee_per_byte() {
        let mut pool = PaymentMempool::new();
        pool.insert(tx(894 * 751, 1)).unwrap();
        pool.insert(tx2(894 * 793 * 3, 2, 3)).unwrap(); // 3x the floor per byte
        pool.insert(tx(894 * 751 * 2, 4)).unwrap(); // 2x
        pool.insert(tx2(894 * 793 * 4 / 10, 5, 6)).unwrap(); // below the floor per byte (the pool does not judge the floor; the validator does)
        let order: Vec<(bool, u64)> = pool.ordered().map(|p| (p.as_two().is_some(), p.wire_size())).collect();
        assert_eq!(order, vec![(true, 793), (false, 751), (false, 751), (true, 793)]);
        assert_eq!(pool.total_bytes(), 2 * 751 + 2 * 793);
        // A cap that holds the first two only: 793 + 751.
        let picked = pool.select_for_block(793 + 751, phase1_math::MEDIAN_FLOOR_BYTES, 0);
        assert_eq!(picked.iter().map(|p| p.short_id()[31]).collect::<Vec<_>>(), vec![2, 4]);
    }

    // ---- Story 16.36 (D-823): B6, the pool's byte budget, with the honest control in the same function ----------------------------------------

    /// A payment with a wide nullifier and distinct outputs, so tens of thousands can be pooled.
    fn wide(fee: u64, n: u32) -> PaymentTransaction {
        let id = |prefix: u8| {
            let mut f = [0u8; 32];
            f[24] = 1;
            f[27] = prefix;
            f[28..].copy_from_slice(&n.to_be_bytes());
            f
        };
        PaymentTransaction { nullifier: id(1), out0: id(2), out1: id(3), ..tx(fee, 0) }
    }

    /// B6. An attacker fills the DEFAULT pool (`DEFAULT_MEMPOOL_MAX_BYTES`) with valid payments at the floor fee. Bound (derived): an honest payment paying
    /// strictly more per byte than the fill is admitted AT ONCE, by evicting the lowest fee-per-byte entry (never by waiting), and the pool never exceeds its
    /// byte budget; one paying the SAME fee per byte is refused (`MempoolFull`: the stated tie rule, so nobody churns the pool at no extra fee). Control: the
    /// honest payment on an empty pool. Filling at the floor is PAID use (each payment pays its fee and a proof was verified: I-10), an accepted limit; trigger:
    /// a measured fee floor that costs the attacker less than a node's cost of carrying the fill (Story 6.3 sizes the budget).
    #[test]
    fn story_16_36_b6_a_pool_full_at_the_floor_fee_still_admits_a_payment_that_pays_more() {
        let (floor, honest_fee) = (1_000u64, 50_000u64);
        let mut empty = PaymentMempool::new();
        assert!(empty.insert(wide(honest_fee, 0)).unwrap().is_empty(), "control: the honest payment on an empty pool");
        let mut pool = PaymentMempool::new();
        let mut n = 1u32;
        let cap = DEFAULT_MEMPOOL_MAX_BYTES / u128::from(wide(floor, 0).wire_size()) + 10;
        loop {
            assert!(u128::from(n) <= cap, "the pool never reported MempoolFull after {n} payments (budget / size + 10 = {cap})");
            match pool.insert(wide(floor, n)) {
                Ok(_) => n += 1,
                Err(MempoolRejectReason::MempoolFull) => break,
                Err(e) => panic!("filling the pool: {e:?}"),
            }
        }
        assert!(pool.total_bytes() <= DEFAULT_MEMPOOL_MAX_BYTES && pool.total_bytes() + u128::from(wide(floor, 0).wire_size()) > DEFAULT_MEMPOOL_MAX_BYTES);
        let filled = pool.len();
        // The same fee per byte as the fill: refused.
        assert_eq!(pool.insert(wide(floor, n + 1)).unwrap_err(), MempoolRejectReason::MempoolFull, "the tie rule: an equal fee never evicts");
        // The honest payment pays more: admitted at once, one floor payment evicted, the budget kept.
        let evicted = pool.insert(wide(honest_fee, n + 2)).expect("a payment that pays more is admitted into a full pool");
        assert_eq!(evicted.len(), 1);
        assert_eq!(pool.len(), filled);
        assert!(pool.total_bytes() <= DEFAULT_MEMPOOL_MAX_BYTES);
        // The attacker cannot take the slot back at the floor.
        assert_eq!(pool.insert(wide(floor, n + 3)).unwrap_err(), MempoolRejectReason::MempoolFull);
        println!("16.36 B6: the default pool held {filled} floor-fee payments; one paying {honest_fee} instead of {floor} was admitted by evicting one");
    }
}
