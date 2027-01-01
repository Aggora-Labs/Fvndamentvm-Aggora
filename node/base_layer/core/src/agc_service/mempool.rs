// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c: **Story 2.6's `PaymentMempool` in the node's mempool service.** `PaymentMempool` is the ordering policy (fee per
// byte, nullifier conflicts, a byte limit with lowest-fee-per-byte eviction: JR-11); `AgcMempool` is that pool plus the
// payment check and the chain state it is checked against, which is what makes it a *service*: it admits a payment against
// the state as of the tip, and it is told about every accepted block and every reorg.
//
// **A payment is admitted cheap before expensive** (I-10, D-26), in this order, and each step before the last costs no
// proof verification:
//
//  1. the pool's own refusal (`PaymentMempool::would_admit`): a nullifier already pending (first seen keeps the slot; no
//     replace-by-fee, that is Story 2.9's call) or a full pool the newcomer cannot beat on fee per byte;
//  2. the payment check's own order (`PaymentCheck`, in production `PaymentValidator`: lengths, the age's width, the fee
//     floor, the epoch, the city, the root window, the nullifier, the proof's decode, the two ciphertext digests, and only
//     last the proof). ⚠️ The fee is unbacked until the proof verifies (D-25 item 4): it is not a junk filter, and the junk
//     defence is Story 2.9's, per peer;
//  3. the pool's `insert`, which evicts the lowest fee-per-byte entries to make room.
//
// **Stale entries leave on the next block or reorg** (`on_block_applied`, `on_reorg`): `PaymentMempool::revalidate` drops a
// payment whose epoch boundary has passed, whose root has left the window, or whose nullifier has been mined. After a reorg
// the payments of the abandoned blocks are offered back, bounded (`MAX_REORG_READD`): each costs a proof verification, and a
// 720-block reorg at the 1B sizing is tens of millions of them, which is not something a peer may make this node do.
use super::{
    payment_conflict::{same_payment_by_fields, ConflictTable},
    item_lane::{ItemLane, LaneItem, LaneRefusal, LANE_MAX_AGE_BLOCKS, MAX_REORG_ITEM_READD},
    junk_defence::{JunkProofDefence, Origin, PaymentList, PeerAction},
};
use crate::{
    blocks::agc_block::{AgcBlock, StageAction},
    chain_storage::{
        agc_state::{AgcChainState, AgcStateError, PaymentCheck},
        authority_sig::ed25519_half_verifies,
        awards::{AwardDigest, CancelDigest},
        foundation::{term::TermItem, FoundationPayment, FoundationStoreError, MAX_FOUNDATION_SIGNATURES},
        poseidon2::Field,
    },
    validation::payment::{AnyPayment, GatedReject, MempoolRejectReason, PaymentMempool, PaymentTransaction, RejectReason},
};

/// **Story 16.20, moved by Story 18.13: the count of verifier faults this node has seen** is kept where the fault is MADE (`validation::payment`:
/// `map_verify_error` and the worker-died verdict), so a fault met applying a block counts as one met at mempool admission does. Cumulative since process start.
/// ⛔ **Report-only:** nothing reads it back into an admission, a score, a penalty or an ordering; the application layer's `verifier_fault` alert samples it.
pub use crate::validation::payment::{note_verifier_fault, verifier_fault_count};

/// The most payments of an abandoned branch `on_reorg` offers back (I-10: each is a proof verification, charged to this node
/// for a reorg the requester chose). Newest block first, in the abandoned block's own order, so the payments most likely to
/// still be valid are the ones tried. A placeholder bound like `MAX_REWIND_DEPTH`, not a consensus rule.
pub const MAX_REORG_READD: usize = 10_000;

/// Why a payment was not admitted, each a distinct, named reason.
#[derive(Debug)]
pub enum AgcMempoolError {
    /// The pool refused it (a nullifier conflict, or a full pool with nothing lower-priority to evict).
    Pool(MempoolRejectReason),
    /// The payment check refused it, with its own named reason (`RejectReason`).
    Rejected(RejectReason),
    /// The chain state could not be read (not initialised, poisoned): never an accept.
    State(AgcStateError),
    /// Story 2.6d (JR-9): the sender's verification budget (or the node's) was spent, so the proof was **not verified** and the
    /// payment was dropped. This is not a verdict on the payment.
    OverBudget,
    /// Story 2.6d (JR-9): the sender is banned; nothing was done for it.
    SenderBanned,
    /// Story 2.20: the sender's item-check budget (or the node's) was spent, so the item was **not checked**. Not a verdict.
    ItemOverBudget,
    /// Story 2.20: an item with this conflict key is already pending in the lane (first seen keeps the slot).
    ItemPending,
    /// Story 2.20: the item alone is bigger than the whole lane.
    ItemTooLarge,
    /// Story 9.9 (DW-377): the item's city already holds its quota of items in the lane (`LANE_MAX_ITEMS_PER_CITY`).
    ItemCityFull,
    /// Story 2.20: a rule refused the item on the tip (`AgcStateError::Item`): the state's own reason, verbatim.
    ItemRefused(AgcStateError),
    /// Story 8.7d (D-206): the lane already holds its quota of Foundation payments (`LANE_MAX_FOUNDATION`).
    FoundationLaneFull,
    /// Story 10.2 (D-215): the lane already holds its quota of term-decision items (`LANE_MAX_TERM`).
    TermLaneFull,
}

/// **Story 3.3c: the reason as a person reads it, and as a wallet shows it, byte for byte.** A refusal is the validator's or the
/// pool's own named reason (`NullifierAlreadySpent`, `FeeBelowFloor { .. }`, ...): the name IS the stable part, so it is not
/// reworded here and a wallet that has no table for it still prints something true.
impl std::fmt::Display for AgcMempoolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgcMempoolError::Pool(r) => write!(f, "{r:?}"),
            AgcMempoolError::Rejected(r) => write!(f, "{r:?}"),
            AgcMempoolError::State(e) => write!(f, "{e}"),
            AgcMempoolError::OverBudget => f.write_str(
                "OverBudget: this node's proof-verification budget for you is spent, so the proof was not checked; offer the payment again shortly",
            ),
            AgcMempoolError::SenderBanned => f.write_str("SenderBanned: this node is not taking payments from you for a while"),
            AgcMempoolError::ItemOverBudget => f.write_str(
                "ItemOverBudget: this node's item-check budget for you is spent, so the item was not checked; offer it again shortly",
            ),
            AgcMempoolError::ItemPending => f.write_str("ItemPending: an item for the same slot (the same C; for a release, the same C and bps) is already pending"),
            AgcMempoolError::ItemTooLarge => f.write_str("ItemTooLarge: the item is bigger than this node's whole item lane"),
            AgcMempoolError::ItemCityFull => f.write_str("ItemCityFull: this node's item lane already holds the most items it keeps for this city"),
            AgcMempoolError::ItemRefused(e) => write!(f, "{e}"),
            AgcMempoolError::FoundationLaneFull => f.write_str("FoundationLaneFull: this node's item lane already holds the most Foundation payments it keeps"),
            AgcMempoolError::TermLaneFull => f.write_str("TermLaneFull: this node's item lane already holds the most term-decision items it keeps"),
        }
    }
}

impl From<MempoolRejectReason> for AgcMempoolError {
    fn from(e: MempoolRejectReason) -> Self {
        AgcMempoolError::Pool(e)
    }
}

impl From<RejectReason> for AgcMempoolError {
    fn from(e: RejectReason) -> Self {
        AgcMempoolError::Rejected(e)
    }
}

impl From<AgcStateError> for AgcMempoolError {
    fn from(e: AgcStateError) -> Self {
        AgcMempoolError::State(e)
    }
}

/// The result of [`AgcMempool::submit_from`]: what became of the payment, and what the connection that sent it now needs.
#[derive(Debug)]
pub struct PeerSubmit {
    pub result: Result<SubmitOutcome, AgcMempoolError>,
    pub action: PeerAction,
}

/// **Story 16.22: what became of a payment that conflicts with a pooled one** ([`AgcMempool::submit_or_hold_conflict`]).
#[derive(Debug)]
pub struct ConflictSubmit {
    /// The payment's answer, exactly as `submit_from` would have given it (a refusal by `NullifierConflict`), except that a HELD conflict is `Ok`.
    pub result: Result<SubmitOutcome, AgcMempoolError>,
    /// `true` only when this call verified the payment and now holds it beside the pool: the host relays it, once.
    pub held: bool,
    pub action: PeerAction,
}

/// What an admitted payment cost the pool: the nullifiers of the entries it evicted to make room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitOutcome {
    pub evicted: Vec<Field>,
}

/// What `on_reorg` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReorgReadd {
    /// The nullifiers `revalidate` dropped as stale on the new chain.
    pub dropped_stale: Vec<Field>,
    /// Payments of the abandoned blocks that were valid on the new chain and went back into the pool.
    pub readded: usize,
    /// Payments of the abandoned blocks that were not (already spent, root not in the window, pool full, ...).
    pub skipped: usize,
    /// `true` if `MAX_REORG_READD` was reached and later payments were not even tried.
    pub truncated: bool,
}

/// What `revalidate_items` did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemRevalidation {
    /// Items no longer valid on the new tip (mined, cancelled, expired, or the city can no longer pay).
    pub dropped_stale: usize,
    /// Items older than `LANE_MAX_AGE_BLOCKS`.
    pub dropped_aged: usize,
}

/// What `readd_items` did with the items of abandoned blocks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemReadd {
    pub readded: usize,
    pub skipped: usize,
    /// Abandoned blocks that did not decode (they cannot have been applied, so they carried no item the chain lost); counted, and warned.
    pub undecodable_blocks: usize,
    /// `true` if `MAX_REORG_ITEM_READD` was reached and later items were not even tried.
    pub truncated: bool,
}

/// The node's pool of pending AGC payments and the payment check that admits them.
pub struct AgcMempool<V: PaymentCheck> {
    pool: PaymentMempool,
    /// Story 2.20: the lane for Mechanism 3's items (awards, stage actions, cancellations).
    lane: ItemLane,
    validator: V,
    readd_cap: usize,
    /// JR-9: the junk-proof defence floor, between the cheap checks and the first expensive one (Story 2.6d).
    defence: JunkProofDefence<Vec<u8>>,
    /// Story 16.22: the verified conflicts held beside the pool (never in a template), one per nullifier.
    conflicts: ConflictTable,
}

impl<V: PaymentCheck> AgcMempool<V> {
    /// A pool with the default byte limit (`DEFAULT_MEMPOOL_MAX_BYTES`): **never unlimited** (DW-116).
    pub fn new(validator: V) -> Self {
        AgcMempool { pool: PaymentMempool::new(), lane: ItemLane::new(), validator, readd_cap: MAX_REORG_READD, defence: JunkProofDefence::new(0), conflicts: ConflictTable::new() }
    }

    /// ⭐ **Story 4.7: the network the pool's relay index (every pending payment's transaction id) is computed for.** The node's host sets it from its state.
    /// Call it before the first admission (an entry admitted earlier keeps the id it was indexed under; a lookup under another network recomputes).
    pub fn with_network(mut self, network: tari_common::configuration::Network) -> Self {
        self.pool = std::mem::take(&mut self.pool).with_network(network);
        self
    }

    /// A pool with an explicit byte limit (a node configuration, or a test).
    pub fn with_byte_limit(validator: V, max_bytes: u128) -> Self {
        AgcMempool {
            pool: PaymentMempool::with_byte_limit(max_bytes),
            lane: ItemLane::new(),
            validator,
            readd_cap: MAX_REORG_READD,
            defence: JunkProofDefence::new(0),
            conflicts: ConflictTable::new(),
        }
    }

    /// **Tests only**: a lower re-offer cap, so a test can reach the truncation without 10,000 payments.
    #[cfg(test)]
    pub(crate) fn set_reorg_readd_cap(&mut self, cap: usize) {
        self.readd_cap = cap;
    }

    /// **Tests only** (Story 2.6g): the pool underneath, writable, so a test can put in payments admission would have refused (the
    /// ones the state's check refuses later) without a submission endpoint, which belongs to Story 3.3c.
    #[cfg(test)]
    pub(crate) fn pool_mut_for_test(&mut self) -> &mut PaymentMempool {
        &mut self.pool
    }

    /// The ordering policy underneath: read-only here, so every change goes through `submit`, `on_block_applied` and
    /// `on_reorg`.
    pub fn pool(&self) -> &PaymentMempool {
        &self.pool
    }

    pub fn len(&self) -> usize {
        self.pool.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pool.is_empty()
    }

    /// The pending payment whose short id (nullifier) this is.
    pub fn get(&self, short_id: &Field) -> Option<&PaymentTransaction> {
        self.pool.get(short_id)
    }

    /// Admits `tx` if it is valid as of the next block on `state`'s tip and the pool will take it. See the module comment
    /// for the order; nothing changes unless it is admitted.
    ///
    /// ⭐ Story 14.8a: either shape (`AnyPayment`, or a `PaymentTransaction`/`TwoInputPayment` through `Into`): one pool, the same order of checks,
    /// every city the payment credits checked against the live roster (a two-input payment's two, each refusal naming its tuple), then the check of
    /// the payment's own shape under its own key.
    pub fn submit<W: PaymentCheck>(
        &mut self,
        tx: impl Into<AnyPayment>,
        state: &AgcChainState<W>,
    ) -> Result<SubmitOutcome, AgcMempoolError> {
        let tx = tx.into();
        self.pool.would_admit(&tx)?;
        let height = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?.saturating_add(1);
        // Story 8.7a: the pool's own validator reads the epoch length of the state it serves, never a default.
        self.validator.set_blocks_per_epoch(state.blocks_per_epoch());
        // Story 10.4: the city is on the LIVE roster at the next block's epoch (genesis, or added and admitted): cheap, and before any proof.
        state.check_payment_cities_of(&tx, phase1_math::epoch_at_height_in(height, state.blocks_per_epoch()))?;
        self.validator.check_any(&tx, height, state.roots()?, state.nullifiers()?)?;
        let evicted = self.pool.insert(tx)?;
        if !evicted.is_empty() {
            self.conflicts.retain_pooled(&self.pool);
        }
        Ok(SubmitOutcome { evicted })
    }

    /// Story 2.20: the item lane, read-only (every change goes through `submit_item_from`, `revalidate_items` and `readd_items`).
    pub fn lane(&self) -> &ItemLane {
        &self.lane
    }

    /// **Tests only**: a lane with other limits.
    #[cfg(test)]
    pub(crate) fn set_lane_for_test(&mut self, lane: ItemLane) {
        self.lane = lane;
    }

    /// **Story 2.20: admits one Mechanism 3 item** that arrived from `origin`. The order, cheapest first (the I-10 answer is in
    /// `item_lane.rs`): (1) the lane's own refusal (a slot already taken, an item bigger than the lane): a lookup, no budget;
    /// (1b) Story 23.3: a copy of an item already applied: a lookup, no budget; (2) for a peer, its budget and the node's ([`charge_peer`](Self::charge_peer):
    /// the Ed25519 half of an award or a cancellation first, under a cheap charge), or `ItemOverBudget` and the apply's check does not run; (3) the dry run
    /// `AgcChainState::check_items`, the apply's own judgement over scratch rows, which changes nothing; (4) the insert, which
    /// evicts the oldest entries to make room. `Origin::Local` skips (2).
    pub fn submit_item_from<W: PaymentCheck>(
        &mut self,
        origin: &Origin<Vec<u8>>,
        item: LaneItem,
        state: &mut AgcChainState<W>,
        now_ms: u64,
    ) -> Result<usize, AgcMempoolError> {
        let refusal = |r: LaneRefusal| match r {
            LaneRefusal::Pending => AgcMempoolError::ItemPending,
            LaneRefusal::TooLarge => AgcMempoolError::ItemTooLarge,
            LaneRefusal::CityFull => AgcMempoolError::ItemCityFull,
            LaneRefusal::FoundationFull => AgcMempoolError::FoundationLaneFull,
            LaneRefusal::TermFull => AgcMempoolError::TermLaneFull,
        };
        self.lane.would_admit(&item).map_err(refusal)?;
        // The tip is read BEFORE a token is spent: if no check can run (no genesis, a poisoned state) the sender is not charged.
        let tip = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?;
        // Story 23.3 (DW-1571): a copy of an item already APPLIED (an award whose `(city, C)` is a row, a cancellation of a settled award) is refused by a lookup,
        // before a check token is spent and before any signature is checked: the copy carries a published Ed25519 half and a junk SLH-DSA half.
        // A rule's refusal is `ItemRefused` (the peer's fault), anything else the node's own, as `check_item` maps it.
        let copy = match &item {
            LaneItem::Award(a) => state.refuse_applied_copy_for_lane(std::slice::from_ref(a), &[]),
            LaneItem::Cancel(c) => state.refuse_applied_copy_for_lane(&[], std::slice::from_ref(c)),
            LaneItem::Stage(_) => Ok(()),
        };
        copy.map_err(|e| match e {
            e @ AgcStateError::Item { .. } => AgcMempoolError::ItemRefused(e),
            e => AgcMempoolError::State(e),
        })?;
        if let Origin::Peer(sender) = origin {
            let wrong = || Self::city_item_has_wrong_ed25519(state, &item, tip);
            let signed = !matches!(item, LaneItem::Stage(_));
            self.charge_peer(sender, signed.then_some(&wrong as &dyn Fn() -> bool), now_ms)?;
        }
        Self::check_item(state, &item)?;
        self.item_passed(origin);
        let city = Self::item_city(state, &item)?;
        self.lane.insert(item, city, tip).map_err(refusal)
    }

    /// **What one item from a peer costs it and the node.** `wrong_ed25519` is `Some` for an item with a hybrid signature: it costs a cheap check first,
    /// and the SLH-DSA budget is spent only if no Ed25519 half is wrong. It decides the charge alone: the caller runs the apply's check either way (which
    /// stops at a wrong Ed25519 half, before any SLH-DSA), so a verdict never depends on it.
    fn charge_peer(&mut self, sender: &Vec<u8>, wrong_ed25519: Option<&dyn Fn() -> bool>, now_ms: u64) -> Result<(), AgcMempoolError> {
        let known = self.defence.is_graduated(sender);
        if let Some(wrong) = wrong_ed25519 {
            if !self.lane.charge_cheap(sender, known, now_ms) {
                return Err(AgcMempoolError::ItemOverBudget);
            }
            if wrong() {
                self.lane.ed25519_refused(sender);
                return Ok(());
            }
        }
        if !self.lane.charge(sender, known, now_ms) {
            return Err(AgcMempoolError::ItemOverBudget);
        }
        Ok(())
    }

    /// `true` only when the apply's check of this award or cancellation cannot reach SLH-DSA: its Ed25519 half is wrong under the key in force for its city
    /// at the next block (the epoch `judge_items` takes), or the city has no key. A store that cannot be read is `false`: charged in full.
    fn city_item_has_wrong_ed25519<W: PaymentCheck>(state: &AgcChainState<W>, item: &LaneItem, tip: u64) -> bool {
        let (city, digest, signature) = match item {
            LaneItem::Award(a) => (a.terms.city, a.terms.digest(&state.genesis_id()), &a.signature),
            LaneItem::Cancel(c) => (c.terms.city, c.terms.digest(&state.genesis_id()), &c.signature),
            LaneItem::Stage(_) => return false,
        };
        let epoch = phase1_math::epoch_at_height_in(tip.saturating_add(1), state.blocks_per_epoch());
        match state.city_keys().map(|keys| keys.key_at(city, epoch)) {
            Ok(Ok(Some(key))) => !ed25519_half_verifies(&key, &digest, signature),
            Ok(Ok(None)) => true,
            _ => false,
        }
    }

    /// The same for a Foundation signature list over `digest` (a payment, a term seal, a re-key's Foundation half): an index outside the signer set or a
    /// wrong Ed25519 half stops the apply before any SLH-DSA. At most `MAX_FOUNDATION_SIGNATURES` are looked at; a longer list is refused by its count.
    fn foundation_list_has_wrong_ed25519<W: PaymentCheck>(
        state: &AgcChainState<W>,
        digest: impl FnOnce(&[u8; 32]) -> [u8; 32],
        signatures: &[(u32, [u8; phase1_math::HYBRID_SIGNATURE_BYTES])],
    ) -> bool {
        let Ok(account) = state.foundation() else { return false };
        let Some(set) = account.signer_set() else { return false };
        let digest = digest(account.chain_genesis());
        signatures.iter().take(MAX_FOUNDATION_SIGNATURES).any(|(index, signature)| {
            set.signers().get(*index as usize).map_or(true, |key| !ed25519_half_verifies(key, &digest, signature))
        })
    }

    /// DW-977: an item from a peer passed its check, which earns that peer a share of the reserved budget.
    fn item_passed(&mut self, origin: &Origin<Vec<u8>>) {
        if let Origin::Peer(sender) = origin {
            self.lane.passed(sender);
        }
    }

    /// The city an item that has just PASSED the check is for: its own, or (a stage action) its award's, which the check has just
    /// found live. The selection counts a city's stage actions and cancellations together (the block's rule), so it needs it.
    fn item_city<W: PaymentCheck>(state: &AgcChainState<W>, item: &LaneItem) -> Result<u32, AgcMempoolError> {
        match item {
            LaneItem::Award(a) => Ok(a.terms.city),
            LaneItem::Cancel(c) => Ok(c.terms.city),
            // Story 17.12: a release means the row with a bound payee; a sync, the row whose terms hash to `C`, which a read-only view cannot hash, so it takes the
            // first live row (the lane's per-city count only; the block's judge resolves the city exactly, and an honest `C` has one row).
            LaneItem::Stage(StageAction::Sync { c, .. } | StageAction::Release { c, .. }) => (match item {
                LaneItem::Stage(StageAction::Release { .. }) => state.awards()?.release_city(c).map_err(AgcStateError::from)?,
                _ => state.awards()?.live_cities_of(c).map_err(AgcStateError::from)?.first().copied(),
            })
                // The check has just found the award live, so this cannot happen; if it ever did, the item is refused, never stored.
                .ok_or(AgcMempoolError::ItemRefused(AgcStateError::Item {
                    kind: "stage action",
                    index: 0,
                    reason: "no live award is registered under this C (never registered, or pruned)",
                })),
        }
    }

    /// [`submit_item_from`](Self::submit_item_from) for an item the node vouches for itself, with no budget charged: the re-offer of
    /// an abandoned branch's items after a reorg ([`readd_items`](Self::readd_items)), and tests. It is still checked, and a full lane
    /// still evicts its oldest entry for it.
    pub fn submit_item<W: PaymentCheck>(&mut self, item: LaneItem, state: &mut AgcChainState<W>) -> Result<usize, AgcMempoolError> {
        self.submit_item_from(&Origin::Local, item, state, 0)
    }

    // ---- Story 8.7d (D-206): the Foundation's payments, kind 5 of `submit_agc_item` ------------------------------------------------

    /// **Admits one Foundation payment** that arrived from `origin`. The order, cheapest first (the I-10 answer is in `item_lane.rs`):
    /// (1) the lane's own refusal (the same `seq` pending, a payment bigger than any can be, a full Foundation quota): a lookup, no budget;
    /// (2) for a peer, its budget and the node's (with no payment pending, the Ed25519 halves first, under a cheap charge: `charge_peer`), or
    /// `ItemOverBudget` and the apply's check does not run; (3) the apply's own checks
    /// over the whole pending run plus this payment (`AgcChainState::check_foundation_chain`: `seq` is exactly `paid` plus the payments
    /// already pending, the form and the 1 AGC floor, every signature, the running balance), which changes nothing; (4) the insert,
    /// which evicts nothing. `Origin::Local` skips (2).
    pub fn submit_foundation_from<W: PaymentCheck>(
        &mut self,
        origin: &Origin<Vec<u8>>,
        payment: FoundationPayment,
        state: &mut AgcChainState<W>,
        now_ms: u64,
    ) -> Result<(), AgcMempoolError> {
        let refusal = |r: LaneRefusal| match r {
            LaneRefusal::Pending => AgcMempoolError::ItemPending,
            LaneRefusal::TooLarge => AgcMempoolError::ItemTooLarge,
            LaneRefusal::CityFull => AgcMempoolError::ItemCityFull,
            LaneRefusal::FoundationFull => AgcMempoolError::FoundationLaneFull,
            LaneRefusal::TermFull => AgcMempoolError::TermLaneFull,
        };
        self.lane.foundation_would_admit(&payment).map_err(refusal)?;
        let tip = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?;
        if let Origin::Peer(sender) = origin {
            let wrong = || Self::foundation_list_has_wrong_ed25519(state, |genesis| payment.digest(genesis), &payment.signatures);
            // The pending run is judged again in front of this payment, which is not cheap: the cheap step is for a payment with nothing ahead of it.
            let alone = self.lane.foundation_len() == 0;
            self.charge_peer(sender, alone.then_some(&wrong as &dyn Fn() -> bool), now_ms)?;
        }
        let mut run = self.lane.foundation_payments();
        run.push(payment.clone());
        Self::check_foundation(state, &run)?;
        self.item_passed(origin);
        self.lane.insert_foundation(payment, tip).map_err(refusal)
    }

    /// [`submit_foundation_from`](Self::submit_foundation_from) for a payment the node vouches for itself (a reorg's re-offer, tests).
    pub fn submit_foundation<W: PaymentCheck>(
        &mut self,
        payment: FoundationPayment,
        state: &mut AgcChainState<W>,
    ) -> Result<(), AgcMempoolError> {
        self.submit_foundation_from(&Origin::Local, payment, state, 0)
    }

    /// The dry run of a Foundation run: a rule's refusal (`FoundationStoreError::Payment`) is `ItemRefused`, anything else is the node's.
    fn check_foundation<W: PaymentCheck>(state: &mut AgcChainState<W>, run: &[FoundationPayment]) -> Result<(), AgcMempoolError> {
        state.check_foundation_chain(run).map_err(|e| match e {
            e @ AgcStateError::Foundation(FoundationStoreError::Payment(_)) => AgcMempoolError::ItemRefused(e),
            e => AgcMempoolError::State(e),
        })
    }

    /// **Called after every accepted block and after a reorg attempt: makes the Foundation's pending run true to the new tip.** A payment
    /// whose `seq` is below `paid` was mined; one that no longer follows (`seq` is not `paid` plus its place in the run: a reorg moved
    /// `paid`) is DROPPED, not held, and so is everything after it; one older than `LANE_MAX_AGE_BLOCKS` leaves; and the run is cut at
    /// the first payment the apply's checks would now refuse. Returns how many were dropped. A node-side failure is returned.
    pub fn revalidate_foundation<W: PaymentCheck>(&mut self, state: &mut AgcChainState<W>) -> Result<usize, AgcMempoolError> {
        let tip = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?;
        let paid = state.foundation()?.paid();
        let mut dropped = 0usize;
        let mut run: Vec<FoundationPayment> = Vec::new();
        let mut cut = false;
        for entry in self.lane.foundation_snapshot() {
            let seq = entry.payment.seq;
            let follows = seq == paid.saturating_add(run.len() as u64);
            if cut || !follows || tip.saturating_sub(entry.admitted_at) > LANE_MAX_AGE_BLOCKS {
                self.lane.drop_foundation(seq);
                dropped += 1;
                // A gap means everything after it can no longer follow: dropped, not held. (A mined payment, seq below paid, is not a gap.)
                cut = cut || (seq >= paid);
                continue;
            }
            run.push(entry.payment.clone());
            match Self::check_foundation(state, &run) {
                Ok(()) => {},
                Err(AgcMempoolError::ItemRefused(_)) => {
                    run.pop();
                    self.lane.drop_foundation(seq);
                    dropped += 1;
                    cut = true;
                },
                Err(e) => return Err(e),
            }
        }
        Ok(dropped)
    }

    /// After a reorg that switched branches: offers the Foundation payments of the abandoned blocks back, in `seq` order, each checked
    /// against the new tip (one the new chain already carries has a `seq` below `paid` and is skipped). Returns how many went back.
    pub fn readd_foundation<W: PaymentCheck>(
        &mut self,
        state: &mut AgcChainState<W>,
        abandoned: &[AgcBlock],
    ) -> Result<usize, AgcMempoolError> {
        let mut payments: Vec<FoundationPayment> =
            abandoned.iter().flat_map(|b| b.body.foundation_payments.iter().cloned()).collect();
        payments.sort_by_key(|p| p.seq);
        let mut readded = 0usize;
        let mut first_failure: Option<AgcMempoolError> = None;
        for p in payments.into_iter().take(MAX_REORG_ITEM_READD) {
            match self.submit_foundation(p, state) {
                Ok(()) => readded += 1,
                Err(e @ AgcMempoolError::State(_)) => {
                    first_failure.get_or_insert(e);
                },
                Err(e) => {
                    log::debug!(target: "agc::mempool", "an abandoned Foundation payment was not re-added: {e}");
                },
            }
            crate::chain_storage::chain_model_watchdog::beat();
        }
        match first_failure {
            Some(e) => Err(e),
            None => Ok(readded),
        }
    }

    // ---- Story 10.2 (D-215): the Foundation's term decision, kinds 6 (a seal) and 7 (a chunk) of `submit_agc_item` ----------------------

    /// **Admits one term-decision item** (a seal or a chunk) that arrived from `origin`. The order, cheapest first (the I-10 answer is in
    /// `item_lane.rs`): (1) the lane's own refusal (the same bytes pending, an item bigger than any can be, a full term quota): a lookup, no
    /// budget; (2) for a peer, its budget and the node's (a seal or a re-key with nothing pending has its Ed25519 halves looked at first, under a cheap
    /// charge: `charge_peer`), or `ItemOverBudget` and the apply's check does not run; (3) the apply's own checks
    /// over the whole pending run plus this item (`AgcChainState::check_term_chain`: the form, a seal's signatures, notice and revision, a
    /// chunk's seal and Merkle path and running sum, the fee against the balance), which changes nothing; (4) the insert, which evicts nothing.
    /// ⛔ A chunk with no seal on the chain or ahead of it in the run is refused by name (`NoSealForChunk`). `Origin::Local` skips (2).
    pub fn submit_term_from<W: PaymentCheck>(
        &mut self,
        origin: &Origin<Vec<u8>>,
        item: TermItem,
        state: &mut AgcChainState<W>,
        now_ms: u64,
    ) -> Result<(), AgcMempoolError> {
        let refusal = |r: LaneRefusal| match r {
            LaneRefusal::Pending => AgcMempoolError::ItemPending,
            LaneRefusal::TooLarge => AgcMempoolError::ItemTooLarge,
            LaneRefusal::CityFull => AgcMempoolError::ItemCityFull,
            LaneRefusal::FoundationFull => AgcMempoolError::FoundationLaneFull,
            LaneRefusal::TermFull => AgcMempoolError::TermLaneFull,
        };
        self.lane.term_would_admit(&item).map_err(refusal)?;
        let tip = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?;
        if let Origin::Peer(sender) = origin {
            // A re-key's founder half is judged after its Foundation half's Ed25519, so the Foundation's alone says whether any SLH-DSA can run.
            let wrong = || match &item {
                TermItem::Seal(s) => Self::foundation_list_has_wrong_ed25519(state, |genesis| s.digest(genesis), &s.signatures),
                TermItem::Rekey(b) => Self::foundation_list_has_wrong_ed25519(state, |genesis| b.foundation_digest(genesis), &b.foundation_signatures),
                TermItem::Chunk(_) => false,
            };
            // As for a Foundation payment: only with no pending run to judge again. A chunk carries no signature.
            let alone = self.lane.term_len() == 0 && !matches!(item, TermItem::Chunk(_));
            self.charge_peer(sender, alone.then_some(&wrong as &dyn Fn() -> bool), now_ms)?;
        }
        let mut run = self.lane.term_items();
        run.push(item.clone());
        Self::check_term(state, &run)?;
        self.item_passed(origin);
        self.lane.insert_term(item, tip).map_err(refusal)
    }

    /// [`submit_term_from`](Self::submit_term_from) for an item the node vouches for itself (a reorg's re-offer, tests).
    pub fn submit_term<W: PaymentCheck>(&mut self, item: TermItem, state: &mut AgcChainState<W>) -> Result<(), AgcMempoolError> {
        self.submit_term_from(&Origin::Local, item, state, 0)
    }

    /// The dry run of a term run: a rule's refusal (`FoundationStoreError::Term`) is `ItemRefused`, anything else is the node's.
    fn check_term<W: PaymentCheck>(state: &mut AgcChainState<W>, run: &[TermItem]) -> Result<(), AgcMempoolError> {
        state.check_term_chain(run).map_err(|e| match e {
            e @ AgcStateError::Foundation(FoundationStoreError::Term(_)) => AgcMempoolError::ItemRefused(e),
            e => AgcMempoolError::State(e),
        })
    }

    /// **Called after every accepted block and after a reorg attempt: makes the pending term run true to the new tip.** An item older than
    /// `LANE_MAX_AGE_BLOCKS` leaves; one the run no longer accepts (the block mined it, a newer seal made it stale, the cutoff passed) is
    /// DROPPED, and the rest of the run is judged without it. Returns how many were dropped. A node-side failure is returned.
    pub fn revalidate_term<W: PaymentCheck>(&mut self, state: &mut AgcChainState<W>) -> Result<usize, AgcMempoolError> {
        if self.lane.term_len() == 0 {
            return Ok(0);
        }
        let tip = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?;
        let mut dropped = 0usize;
        let mut run: Vec<TermItem> = Vec::new();
        // A node-side failure on one entry is no verdict on it, and the entries after it are judged AFTER it (a chunk needs its seal in the run): the scan
        // stops there and returns the failure, leaving the later entries in the lane for the next pass rather than dropping them for a seal that was never judged.
        let mut first_failure: Option<AgcMempoolError> = None;
        for (seq, entry) in self.lane.term_snapshot() {
            if tip.saturating_sub(entry.admitted_at) > LANE_MAX_AGE_BLOCKS {
                self.lane.drop_term(seq);
                dropped += 1;
                continue;
            }
            run.push(entry.item);
            match Self::check_term(state, &run) {
                Ok(()) => {},
                Err(AgcMempoolError::ItemRefused(_)) => {
                    run.pop();
                    self.lane.drop_term(seq);
                    dropped += 1;
                },
                Err(e) => {
                    first_failure = Some(e);
                    break;
                },
            }
        }
        match first_failure {
            Some(e) => Err(e),
            None => Ok(dropped),
        }
    }

    /// After a reorg that switched branches: offers the term items of the abandoned blocks back, in their order (oldest block first), each checked against the
    /// new tip and the run so far (one the new chain already carries, or that no longer follows, is skipped). Returns how many went back.
    pub fn readd_term<W: PaymentCheck>(&mut self, state: &mut AgcChainState<W>, abandoned: &[AgcBlock]) -> Result<usize, AgcMempoolError> {
        let mut readded = 0usize;
        let mut first_failure: Option<AgcMempoolError> = None;
        // In the order the abandoned branch had them (oldest block first): a seal must be offered before the chunks that follow it.
        for item in abandoned.iter().flat_map(|b| b.body.term_items.iter().cloned()).take(MAX_REORG_ITEM_READD) {
            match self.submit_term(item, state) {
                Ok(()) => readded += 1,
                Err(e @ AgcMempoolError::State(_)) => {
                    first_failure.get_or_insert(e);
                },
                Err(e) => {
                    log::debug!(target: "agc::mempool", "an abandoned term-decision item was not re-added: {e}");
                },
            }
            crate::chain_storage::chain_model_watchdog::beat();
        }
        match first_failure {
            Some(e) => Err(e),
            None => Ok(readded),
        }
    }

    /// The dry run of one item: a rule's refusal is `ItemRefused`, anything else is the node's own (`State`).
    fn check_item<W: PaymentCheck>(state: &mut AgcChainState<W>, item: &LaneItem) -> Result<(), AgcMempoolError> {
        let checked = match item {
            LaneItem::Award(a) => state.check_items(std::slice::from_ref(a), &[], &[]),
            LaneItem::Stage(s) => state.check_items(&[], std::slice::from_ref(s), &[]),
            LaneItem::Cancel(c) => state.check_items(&[], &[], std::slice::from_ref(c)),
        };
        checked.map_err(|e| match e {
            e @ AgcStateError::Item { .. } => AgcMempoolError::ItemRefused(e),
            e => AgcMempoolError::State(e),
        })
    }

    /// **Called after every accepted block (and after a reorg attempt): re-judges each pending item against the new tip** and drops
    /// the ones that no longer pass (mined, cancelled, expired, a city that can no longer pay), and the ones older than
    /// `LANE_MAX_AGE_BLOCKS`. A node-side failure is returned, not read as a verdict.
    pub fn revalidate_items<W: PaymentCheck>(&mut self, state: &mut AgcChainState<W>) -> Result<ItemRevalidation, AgcMempoolError> {
        let tip = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?;
        let mut out = ItemRevalidation::default();
        // A node-side failure on one entry is no verdict on it and must not leave the rest unchecked (stale entries would stay and be
        // offered to the template): keep going, and return the first such failure at the end.
        let mut first_failure: Option<AgcMempoolError> = None;
        for (seq, entry) in self.lane.snapshot() {
            if tip.saturating_sub(entry.admitted_at) > LANE_MAX_AGE_BLOCKS {
                self.lane.drop_seq(seq);
                out.dropped_aged += 1;
                continue;
            }
            match Self::check_item(state, &entry.item) {
                Ok(()) => {},
                Err(AgcMempoolError::ItemRefused(_)) => {
                    self.lane.drop_seq(seq);
                    out.dropped_stale += 1;
                },
                Err(e) => {
                    first_failure.get_or_insert(e);
                },
            }
        }
        match first_failure {
            Some(e) => Err(e),
            None => Ok(out),
        }
    }

    /// **After a reorg that switched branches: offers the items of the abandoned blocks back** (bounded by
    /// `MAX_REORG_ITEM_READD`, newest block first, each checked against the new tip). One that no longer passes is skipped. A
    /// node-side failure on one item is no verdict on it and must not stop the rest being offered: it is returned at the end.
    pub fn readd_items<W: PaymentCheck>(
        &mut self,
        state: &mut AgcChainState<W>,
        abandoned: &[AgcBlock],
    ) -> Result<ItemReadd, AgcMempoolError> {
        let mut out = ItemReadd::default();
        let mut tried = 0usize;
        let mut first_failure: Option<AgcMempoolError> = None;
        // Story 8.7d: the Foundation's payments of the abandoned blocks go back too (in `seq` order, in their own quota), whatever else did.
        if let Err(e) = self.readd_foundation(state, abandoned) {
            first_failure.get_or_insert(e);
        }
        // Story 10.2: and so do the term decision's items (a seal, then its chunks), in their own quota.
        if let Err(e) = self.readd_term(state, abandoned) {
            first_failure.get_or_insert(e);
        }
        'blocks: for block in abandoned.iter().rev() {
            let b = &block.body;
            let items = b
                .awards
                .iter()
                .cloned()
                .map(LaneItem::Award)
                .chain(b.stage_actions.iter().copied().map(LaneItem::Stage))
                .chain(b.cancels.iter().cloned().map(LaneItem::Cancel));
            for item in items {
                if tried >= MAX_REORG_ITEM_READD {
                    out.truncated = true;
                    break 'blocks;
                }
                tried += 1;
                match self.submit_item(item, state) {
                    Ok(_) => out.readded += 1,
                    Err(e @ AgcMempoolError::State(_)) => {
                        first_failure.get_or_insert(e);
                    },
                    Err(_) => out.skipped += 1,
                }
                crate::chain_storage::chain_model_watchdog::beat();
            }
        }
        match first_failure {
            Some(e) => Err(e),
            None => Ok(out),
        }
    }

    /// [`readd_items`](Self::readd_items) for abandoned blocks given as bytes; a block that does not decode is skipped.
    pub fn readd_items_bytes<W: PaymentCheck>(
        &mut self,
        state: &mut AgcChainState<W>,
        abandoned: &[Vec<u8>],
    ) -> Result<ItemReadd, AgcMempoolError> {
        let blocks: Vec<AgcBlock> = abandoned.iter().filter_map(|b| AgcBlock::from_bytes(b).ok()).collect();
        let undecodable_blocks = abandoned.len() - blocks.len();
        if undecodable_blocks > 0 {
            log::warn!(
                target: "agc::mempool",
                "{undecodable_blocks} of {} abandoned blocks did not decode and their Mechanism 3 items are not offered back",
                abandoned.len()
            );
        }
        let mut out = self.readd_items(state, &blocks)?;
        out.undecodable_blocks = undecodable_blocks;
        Ok(out)
    }

    /// Story 16.22: the conflicts held beside the pool (read-only).
    pub fn conflicts(&self) -> &ConflictTable {
        &self.conflicts
    }

    /// **Story 16.22: [`submit_from`](Self::submit_from), except that a payment of a pooled note which is a CONFLICT (not a proof variant) is verified
    /// once, held beside the pool and reported `held`.** Everything else is `submit_from` unchanged. The order for a conflict, cheapest first, each
    /// step before the last costing no proof: (1) a banned sender; (2) a proof variant of a pooled payment is the same payment (refused as today, not
    /// held); (3) a nullifier that already has a held conflict, or a full table, refuses it by lookup; (4) the city's roster check; (5) the sender's
    /// junk gate, then the proof. A proof that fails is scored to the sender as any junk proof; a verified conflict is held and NOT scored (an honest
    /// relayer is never punished), and it earns no refund and no graduation, so conflicts cannot be farmed for budget.
    pub fn submit_or_hold_conflict<W: PaymentCheck>(
        &mut self,
        origin: &Origin<Vec<u8>>,
        tx: impl Into<AnyPayment>,
        state: &AgcChainState<W>,
        now_ms: u64,
    ) -> ConflictSubmit {
        let tx = tx.into();
        let peer = match origin {
            Origin::Peer(peer) if matches!(self.pool.would_admit(&tx), Err(MempoolRejectReason::NullifierConflict)) => peer,
            _ => {
                let s = self.submit_from(origin, tx, state, now_ms);
                return ConflictSubmit { result: s.result, held: false, action: s.action };
            },
        };
        let refused = |action| ConflictSubmit {
            result: Err(AgcMempoolError::Pool(MempoolRejectReason::NullifierConflict)),
            held: false,
            action,
        };
        if let Some(left) = self.defence.ban_remaining_ms(peer, now_ms) {
            return ConflictSubmit {
                result: Err(AgcMempoolError::SenderBanned),
                held: false,
                action: PeerAction::Drop { ban_ms: left, reason: "SenderBanned: still inside its ban".into() },
            };
        }
        let nullifiers = tx.nullifiers();
        let pooled: Vec<Field> = nullifiers.iter().copied().filter(|n| self.pool.contains_nullifier(n)).collect();
        if pooled.is_empty() {
            // `would_admit` named a conflict but none of the nullifiers is pooled (a payment repeating one nullifier): nothing to hold it against.
            return refused(PeerAction::Keep);
        }
        if pooled.iter().any(|n| self.pool.get_any(n).is_some_and(|p| same_payment_by_fields(p, &tx))) {
            return refused(PeerAction::Keep);
        }
        if self.conflicts.holds_any(&pooled) || self.conflicts.is_full() {
            return refused(PeerAction::Keep);
        }
        let height = match state.tip_height() {
            Ok(Some(h)) => h.saturating_add(1),
            Ok(None) => return ConflictSubmit { result: Err(AgcStateError::NotInitialised.into()), held: false, action: PeerAction::Keep },
            Err(e) => return ConflictSubmit { result: Err(e.into()), held: false, action: PeerAction::Keep },
        };
        let list = match &tx {
            AnyPayment::One(_) => PaymentList::OneInput,
            AnyPayment::Two(_) => PaymentList::TwoInput,
        };
        let (roots, spent) = match (state.roots(), state.nullifiers()) {
            (Ok(r), Ok(n)) => (r, n),
            (Err(e), _) | (_, Err(e)) => return ConflictSubmit { result: Err(e.into()), held: false, action: PeerAction::Keep },
        };
        self.validator.set_blocks_per_epoch(state.blocks_per_epoch());
        if let Err(reason) = state.check_payment_cities_of(&tx, phase1_math::epoch_at_height_in(height, state.blocks_per_epoch())) {
            let action = self.defence.record(peer, Err(&reason), now_ms);
            return ConflictSubmit { result: Err(AgcMempoolError::Rejected(reason)), held: false, action };
        }
        let defence = &mut self.defence;
        let mut gate_action = PeerAction::Keep;
        let mut charged = false;
        let mut gate = || match defence.admit_verification_for(peer, list, now_ms) {
            Ok(()) => {
                charged = true;
                true
            },
            Err(action) => {
                gate_action = action;
                false
            },
        };
        match self.validator.check_any_gated(&tx, height, roots, spent, &mut gate) {
            Err(GatedReject::GateDenied) => ConflictSubmit { result: Err(AgcMempoolError::OverBudget), held: false, action: gate_action },
            Err(GatedReject::Rejected(reason)) => {
                let action = self.defence.record(peer, Err(&reason), now_ms);
                if charged && matches!(reason, RejectReason::VerifierUnavailable(_) | RejectReason::Internal(_)) {
                    self.defence.refund_verification_for(peer, list, now_ms);
                }
                ConflictSubmit { result: Err(AgcMempoolError::Rejected(reason)), held: false, action }
            },
            Ok(()) => {
                self.conflicts.insert(tx, pooled);
                ConflictSubmit { result: Ok(SubmitOutcome { evicted: Vec::new() }), held: true, action: PeerAction::Keep }
            },
        }
    }

    /// The junk-proof defence (read-only): its scores, bans and counters.
    pub fn defence(&self) -> &JunkProofDefence<Vec<u8>> {
        &self.defence
    }

    /// **Admits a payment that arrived from `origin`, under the junk-proof defence (JR-9, Story 2.6d).** This is the entry point
    /// the node's receive path uses; [`AgcMempool::submit`] (no budget) remains for a payment the node vouches for itself (a
    /// re-offer after a reorg, a test).
    ///
    /// The order, cheapest first: (0) a banned sender is refused with no work; (1) the pool's own refusal; (2) the payment check's
    /// cheap steps, none of which decodes or verifies a proof; (3) **the gate**: the sender's quota and the node's global budget
    /// are charged, and if either is spent the proof is dropped without verification and the sender scored down; (4) the proof
    /// is verified, and its outcome charged to the *sender* (never to the payment). `now_ms` is the caller's clock. A
    /// `Origin::Local` payment skips (0) and (3) and is never scored.
    ///
    /// `PeerSubmit::action` is what the caller must do with the connection: drop and ban it when it says so.
    ///
    /// ⭐ Story 14.8a: either shape; the gate charges the verification of the payment's OWN list (`PaymentList`, `verify_cost_us`), never a flat count.
    pub fn submit_from<W: PaymentCheck>(
        &mut self,
        origin: &Origin<Vec<u8>>,
        tx: impl Into<AnyPayment>,
        state: &AgcChainState<W>,
        now_ms: u64,
    ) -> PeerSubmit {
        let tx = tx.into();
        let list = match &tx {
            AnyPayment::One(_) => PaymentList::OneInput,
            AnyPayment::Two(_) => PaymentList::TwoInput,
        };
        let peer = match origin {
            Origin::Local => {
                return PeerSubmit { result: self.submit(tx, state), action: PeerAction::Keep };
            },
            Origin::Peer(peer) => peer,
        };
        if let Some(left) = self.defence.ban_remaining_ms(peer, now_ms) {
            // Story 12.4 (O7): a banned sender's connection is dropped too (the caller bans it at the comms layer if it holds one), not
            // merely refused: `Keep` here let a banned peer stay connected and keep asking.
            return PeerSubmit {
                result: Err(AgcMempoolError::SenderBanned),
                action: PeerAction::Drop { ban_ms: left, reason: "SenderBanned: still inside its ban".into() },
            };
        }
        let prepared = (|| -> Result<u64, AgcMempoolError> {
            self.pool.would_admit(&tx)?;
            Ok(state.tip_height()?.ok_or(AgcStateError::NotInitialised)?.saturating_add(1))
        })();
        let height = match prepared {
            Ok(h) => h,
            Err(e) => return PeerSubmit { result: Err(e), action: PeerAction::Keep },
        };
        let (roots, nullifiers) = match (state.roots(), state.nullifiers()) {
            (Ok(r), Ok(n)) => (r, n),
            (Err(e), _) | (_, Err(e)) => return PeerSubmit { result: Err(e.into()), action: PeerAction::Keep },
        };
        self.validator.set_blocks_per_epoch(state.blocks_per_epoch());
        // Story 10.4: the live-roster membership of the city, before the junk-proof gate and any proof: a refusal here costs this node one
        // store read at most (a genesis city reads none) and spends no verification budget. A refusal is scored by `penalty_for`.
        if let Err(reason) = state.check_payment_cities_of(&tx, phase1_math::epoch_at_height_in(height, state.blocks_per_epoch())) {
            let action = self.defence.record(peer, Err(&reason), now_ms);
            return PeerSubmit { result: Err(AgcMempoolError::Rejected(reason)), action };
        }
        let defence = &mut self.defence;
        let mut gate_action = PeerAction::Keep;
        // Whether the gate CHARGED a verification token: only a charged token is ever given back (Story 14.8 review: a store fault in the
        // cheap checks, before the gate, used to refund a token nobody had taken).
        let mut charged = false;
        let mut gate = || match defence.admit_verification_for(peer, list, now_ms) {
            Ok(()) => {
                charged = true;
                true
            },
            Err(action) => {
                gate_action = action;
                false
            },
        };
        let checked = self.validator.check_any_gated(&tx, height, roots, nullifiers, &mut gate);
        match checked {
            Err(GatedReject::GateDenied) => {
                PeerSubmit { result: Err(AgcMempoolError::OverBudget), action: gate_action }
            },
            Err(GatedReject::Rejected(reason)) => {
                let action = self.defence.record(peer, Err(&reason), now_ms);
                // Story 14.8: a verifier fault (or any other fault of this node) is not the sender's: it is scored zero (`penalty_for`) and it
                // gives the verification token back, so a flaky verifier cannot spend an honest peer's admission budget.
                if charged && matches!(reason, RejectReason::VerifierUnavailable(_) | RejectReason::Internal(_)) {
                    self.defence.refund_verification_for(peer, list, now_ms);
                }
                PeerSubmit { result: Err(AgcMempoolError::Rejected(reason)), action }
            },
            Ok(()) => {
                // Story 13.5 (F-4): the proof verified. Only a payment the pool then ADMITS refunds its token and counts toward
                // graduation; one the pool refuses keeps its charge and earns nothing (the insert comes first, so the refund hangs on it).
                match self.pool.insert(tx) {
                    Ok(evicted) => {
                        if !evicted.is_empty() {
                            self.conflicts.retain_pooled(&self.pool);
                        }
                        let action = self.defence.record(peer, Ok(()), now_ms);
                        self.defence.refund_verification_for(peer, list, now_ms);
                        PeerSubmit { result: Ok(SubmitOutcome { evicted }), action }
                    },
                    Err(e) => PeerSubmit { result: Err(e.into()), action: PeerAction::Keep },
                }
            },
        }
    }

    /// Called after **every accepted block**: drops each pending payment that is no longer valid at the next height (its
    /// epoch boundary passed, its root left the window, or its nullifier was just mined). Returns the nullifiers dropped.
    pub fn on_block_applied<W: PaymentCheck>(&mut self, state: &AgcChainState<W>) -> Result<Vec<Field>, AgcMempoolError> {
        self.revalidate_after(state, false)
    }

    /// `on_block_applied`, with `after_reorg` saying the chain was REWOUND and replayed: a removed city's flag can then differ from the one the
    /// pooled payments were checked against even though the tip is mid-epoch, so every payment's city is re-checked (Story 10.5).
    fn revalidate_after<W: PaymentCheck>(&mut self, state: &AgcChainState<W>, after_reorg: bool) -> Result<Vec<Field>, AgcMempoolError> {
        let height = state.tip_height()?.ok_or(AgcStateError::NotInitialised)?.saturating_add(1);
        let mut dropped = self.pool.revalidate(height, state.blocks_per_epoch(), state.roots()?, state.nullifiers()?)?;
        // Story 10.4: and each payment whose city is no longer a valid destination at the next epoch (a reorg that dropped the decision
        // that added it). Only a payment naming a city past the genesis roster can be one, so a pool of genesis cities reads no store.
        let epoch = phase1_math::epoch_at_height_in(height, state.blocks_per_epoch());
        // Story 10.5: and, when the next block OPENS an epoch (a removal takes effect only there: the epoch's last block set the flag), each payment
        // naming a city the Foundation just removed. Between boundaries no genesis city's row can change that, so the pool is not walked for it.
        let opens_epoch = after_reorg || height % state.blocks_per_epoch() == 0;
        // Story 14.8a: every city a payment credits (a two-input payment's two), seen through the tuple that names it.
        let unplaceable: Vec<Field> = self
            .pool
            .ordered()
            .filter(|tx| {
                // Only a verdict on the city evicts; this node's own store fault (`Internal`) keeps a payment that may be valid.
                (tx.cities().iter().any(|(_, city)| (*city as usize) >= phase1_math::CITY_COUNT) || opens_epoch)
                    && state.check_payment_cities_of(tx, epoch).err().is_some_and(|r| {
                        matches!(
                            r.inner(),
                            RejectReason::CityNotOnRoster { .. } |
                                RejectReason::CityNotYetAdmitted { .. } |
                                RejectReason::CityOutOfRange { .. } |
                                RejectReason::CityRemoved { .. }
                        )
                    })
            })
            .map(|tx| tx.short_id())
            .collect();
        for nf in unplaceable {
            self.pool.remove(&nf);
            dropped.push(nf);
        }
        // Story 16.22: a conflict lives only as long as the nullifier it conflicts with stays pooled (mined, evicted, revalidated away, reorg).
        self.conflicts.retain_pooled(&self.pool);
        Ok(dropped)
    }

    /// [`AgcMempool::on_reorg`] for abandoned blocks given as bytes (the driver's currency: no block type crosses it). A block that
    /// does not decode is skipped, not an error: it cannot have been applied, so it carried no payment the chain lost.
    pub fn on_reorg_bytes<W: PaymentCheck>(
        &mut self,
        state: &AgcChainState<W>,
        abandoned: &[Vec<u8>],
    ) -> Result<ReorgReadd, AgcMempoolError> {
        let blocks: Vec<AgcBlock> = abandoned.iter().filter_map(|b| AgcBlock::from_bytes(b).ok()).collect();
        if blocks.len() != abandoned.len() {
            log::warn!(
                target: "agc::mempool",
                "{} of {} abandoned blocks did not decode and their payments are not offered back",
                abandoned.len() - blocks.len(),
                abandoned.len()
            );
        }
        self.on_reorg(state, &blocks)
    }

    /// Called after **every reorg**, with the blocks the chain abandoned: revalidates the pool against the new chain, then
    /// offers the abandoned blocks' payments back (bounded by `MAX_REORG_READD`, newest block first).
    pub fn on_reorg<W: PaymentCheck>(
        &mut self,
        state: &AgcChainState<W>,
        abandoned: &[AgcBlock],
    ) -> Result<ReorgReadd, AgcMempoolError> {
        let dropped_stale = self.revalidate_after(state, true)?;
        let (mut readded, mut skipped, mut tried, mut truncated) = (0usize, 0usize, 0usize, false);
        'blocks: for block in abandoned.iter().rev() {
            // Story 14.8a: both lists, the one-input payments first (the block's effect order).
            let both = block
                .body
                .payments
                .iter()
                .cloned()
                .map(AnyPayment::One)
                .chain(block.body.two_input_payments.iter().cloned().map(AnyPayment::Two));
            for tx in both {
                if tried >= self.readd_cap {
                    truncated = true;
                    break 'blocks;
                }
                tried += 1;
                match self.submit(tx, state) {
                    Ok(_) => readded += 1,
                    Err(AgcMempoolError::State(e)) => return Err(AgcMempoolError::State(e)),
                    Err(_) => skipped += 1,
                }
                // Story 25.4 (DW-2380): a payment offered back (a proof verified) is progress.
                crate::chain_storage::chain_model_watchdog::beat();
            }
        }
        Ok(ReorgReadd { dropped_stale, readded, skipped, truncated })
    }
}

#[cfg(test)]
mod story_16_20_counter_tests {
    use tari_common::configuration::Network;

    use super::*;
    use crate::{
        chain_storage::atomic::MemAtomicStore,
        consensus::BaseNodeConsensusManager,
        proof_of_work::randomx_factory::RandomXFactory,
        validation::payment::{PairCarried, PaymentValidator, CT_LEN, PAIR_TAG_LEN, PROOF_LEN},
    };

    /// Story 16.20: a verifier fault counts; an invalid proof (the sender's fault) and an `Internal` of the node's own do not.
    #[test]
    fn story_16_20_only_a_verifier_fault_moves_the_counter() {
        let before = verifier_fault_count();
        note_verifier_fault(&RejectReason::Internal("disk".into()));
        assert_eq!(verifier_fault_count(), before, "an Internal is not the verifier's");
        note_verifier_fault(&RejectReason::VerifierUnavailable("the verifier faulted".into()));
        assert_eq!(verifier_fault_count(), before + 1);
    }

    fn small(n: u64) -> Field {
        let mut f = [0u8; 32];
        f[24..].copy_from_slice(&n.to_be_bytes());
        f
    }

    /// A canonical do-nothing proof of the real length (G1's generator in each point slot): it passes the strict codec, so a verification is reached.
    fn canonical_proof() -> Vec<u8> {
        let mut p = vec![0u8; PROOF_LEN];
        for o in [0usize, 32, 64, 96, 128, 160, 192, 224, 448] {
            p[o] = 0x80;
            p[o + 31] = 1;
        }
        p
    }

    fn payment(n: u64, root: Field, proof: Vec<u8>) -> PaymentTransaction {
        PaymentTransaction {
            root,
            epoch: 0,
            city: 0,
            fee: 800_000,
            owed: 0,
            nullifier: small(1_000_000 + n),
            out0: small(2_000_000 + 2 * n),
            out1: small(2_000_001 + 2 * n),
            carried: PairCarried {
                ct0: [n as u8; CT_LEN],
                tag0: [n as u8; PAIR_TAG_LEN],
                ct1: [(n >> 8) as u8; CT_LEN],
                tag1: [n as u8 ^ 7; PAIR_TAG_LEN],
                trailer: None,
            },
            proof,
        }
    }

    /// A state at genesis (tip 0, one root) and a mempool whose validator's verifier always faults (`PaymentValidator::faulting`).
    fn rig() -> (AgcChainState<PaymentValidator>, AgcMempool<PaymentValidator>, Field) {
        let rules = BaseNodeConsensusManager::builder(Network::LocalNet).build().expect("localnet rules");
        let mut state =
            AgcChainState::open_with(Network::LocalNet, rules, Box::new(MemAtomicStore::new()), PaymentValidator::faulting(), RandomXFactory::default())
                .expect("open");
        state.apply_genesis().expect("genesis");
        let root = state.roots().unwrap().root_at(0).unwrap().unwrap();
        (state, AgcMempool::new(PaymentValidator::faulting()), root)
    }

    /// Story 16.20, review patch 3: through a REAL mempool whose verifier faults, BOTH submit paths (`submit_from`, and `submit_or_hold_conflict`'s conflict arm
    /// against a pooled payment) raise `verifier_fault_count()` by exactly one, and an ordinary invalid proof (not canonical: the sender's fault) raises it by none.
    /// Deltas only: the counter is process-global.
    #[test]
    fn story_16_20_a_faulting_verifier_moves_the_counter_on_both_submit_paths_and_an_invalid_proof_does_not() {
        let (state, mut pool, root) = rig();
        let peer = Origin::Peer(vec![1u8]);

        // Plain path: a canonical proof reaches the (faulting) verifier.
        let before = verifier_fault_count();
        let out = pool.submit_from(&peer, payment(1, root, canonical_proof()), &state, 1_000);
        assert!(matches!(out.result, Err(AgcMempoolError::Rejected(RejectReason::VerifierUnavailable(_)))), "{:?}", out.result);
        assert_eq!(verifier_fault_count(), before + 1, "the plain path counts one fault");

        // An ordinary invalid proof: through the stand-in verifier (which, like the real one, refuses a canonical proof that does not prove the statement), the
        // sender's fault: refused with a verdict on the payment, counted by nobody.
        let mut honest = AgcMempool::new(PaymentValidator::standin());
        let before = verifier_fault_count();
        let out = honest.submit_from(&peer, payment(2, root, canonical_proof()), &state, 1_000);
        assert!(matches!(out.result, Err(AgcMempoolError::Rejected(ref r)) if !matches!(r, RejectReason::VerifierUnavailable(_) | RejectReason::Internal(_))), "{:?}", out.result);
        assert_eq!(verifier_fault_count(), before, "an invalid proof is not a verifier fault");

        // Conflict path: pool a payment (test-only insert, no verification), then offer a CONFLICT of the same note (a different fee) from a peer.
        let pooled = payment(3, root, canonical_proof());
        pool.pool_mut_for_test().insert(pooled.clone()).expect("pooled");
        let conflict = PaymentTransaction { fee: pooled.fee + 1, ..pooled };
        let before = verifier_fault_count();
        let out = pool.submit_or_hold_conflict(&peer, conflict, &state, 1_000);
        assert!(!out.held && matches!(out.result, Err(AgcMempoolError::Rejected(RejectReason::VerifierUnavailable(_)))), "{:?}", out.result);
        assert_eq!(verifier_fault_count(), before + 1, "the conflict path counts one fault");
    }
}
