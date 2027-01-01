// Copyright 2026. The AggoraCoin Project
//
// Story 2.7: **the public re-addition** (`design.md` §4.7: *"Every `(city, owed)` pair is on chain, so any observer can
// re-add them and check each city's counter to the unit"*). This is the auditability claim as code.
//
// It reads **only the blocks** (every payment's `city` and `owed` are in the body, and the body root commits to them:
// the audit recomputes every block's body root, so an edited `owed` under a genuine header is refused as not the chain
// rather than reported as the node's mismatch) and the counters the state holds; it shares nothing with the credit path
// but the blocks themselves. It never writes. An observer with the chain's blocks and no trust in this node's database
// runs it and gets either `Ok(())` or every city whose recorded counter is not the sum.
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    path::Path,
};

use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_transaction_components::consensus::ConsensusConstants;

mod mints;

use super::{AgcChainState, AgcStateError, PaymentCheck, Tip};
use crate::{
    blocks::{
        agc_block::{item_fee, AgcBlock, StageAction},
        genesis_block::get_agc_genesis_block,
    },
    chain_storage::{block_width::BlockWidthWindows, city_counters::CityError, poseidon2::Poseidon2},
};

/// One city whose recorded counter is not what its payments add up to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterMismatch {
    pub city: u32,
    /// The sum of every `owed` the blocks credit to the city.
    pub re_added: u128,
    /// What the state holds.
    pub recorded: u128,
}

#[derive(Debug, thiserror::Error)]
pub enum AuditError {
    #[error("the blocks are not the chain: {0}")]
    NotTheChain(String),
    #[error("{0}")]
    State(#[from] AgcStateError),
    #[error("the Foundation's balance is {recorded:?} but its epoch boundaries up to height {tip} leave {re_added}")]
    FoundationBalance { recorded: Option<u128>, re_added: u128, tip: u64 },
    #[error("re-adding overflowed: {0}")]
    Overflow(#[from] CityError),
    #[error("{} cities' counters are not the sum of their payments", .0.len())]
    Mismatches(Vec<CounterMismatch>),
    /// Story 2.19 (DW-175): a city broke the mint invariant (`mint::check_entitlement`, the full roster walk).
    #[error("city {} breaks the mint invariant: {} (minted {}, outflow {}, demurrage_in {})", .0.city, .0.rule, .0.minted, .0.outflow, .0.demurrage_in)]
    Entitlement(crate::chain_storage::mint::Violation),
    #[error("total minted {minted} exceeds the total accrued entitlement {accrued} at the tip's epoch {epoch}")]
    SupplyExceedsEntitlement { minted: u128, accrued: u128, epoch: u32 },
    /// Story 16.4: the state's record of `what` at `height` is not what the blocks derive. `pool` and `in_tree` are the blocks' cumulative totals
    /// at that height (the fold's, never the state's).
    #[error("the note-pool totals part at height {height}: the state's {what} is {recorded}, the blocks derive {re_derived} (the blocks' pool total there is {pool}, of which {in_tree} is in the tree)")]
    PoolTotalsPart { height: u64, what: &'static str, re_derived: u128, recorded: u128, pool: u128, in_tree: u128 },
    /// Story 16.4: a block's `fee + owed` (or an overflow) would take the pool, or what the tree holds, below zero. Never a saturating total: only a
    /// gross counterfeit can reach it.
    #[error("the note-pool total underflows (or overflows) at height {height}: the blocks take out more than the public amounts put in")]
    PoolUnderflow { height: u64 },
    /// Story 16.4: a height of a block directory cannot be totalled (a pruned record keeps no block weight; a file is missing or unreadable).
    #[error("height {height} cannot be totalled from the block files: {why}")]
    BlockFile { height: u64, why: String },
    /// The replay of the city rules over the blocks refused what a city does in the block at `height`.
    #[error("block {height}: city {city} may not mint this: {why} (minted {minted}, entitled {entitled})")]
    CityMint { height: u64, city: u32, minted: u128, entitled: u128, why: String },
}

/// Adds `owed` per city over `blocks`, with checked arithmetic. Pure: no state is consulted.
pub fn re_add<'a>(blocks: impl IntoIterator<Item = &'a AgcBlock>) -> Result<BTreeMap<u32, u128>, CityError> {
    let mut sums: BTreeMap<u32, u128> = BTreeMap::new();
    for block in blocks {
        // Story 14.8a: every tuple of both payment lists (a two-input payment publishes two), by the one enumeration the chain credits with.
        for (city, owed) in block.body.payment_credits() {
            let slot = sums.entry(city).or_insert(0);
            *slot = phase1_math::add_demurrage(*slot, u128::from(owed)).ok_or(CityError::CounterOverflow { city })?;
        }
    }
    Ok(sums)
}

/// Story 8.4: what the Foundation's epoch boundaries up to `tip_height` add to the city counters, and the balance they leave, replayed
/// from the arithmetic alone (`phase1_math::foundation`) and the frozen permutation: no state is consulted. A pure function of the
/// tip's height, since a boundary is a block count and nothing else. `O(boundaries x 300)`, an offline audit's cost.
pub fn re_add_foundation(tip_height: u64, blocks_per_epoch: u64) -> Result<(BTreeMap<u32, u128>, u128), AuditError> {
    re_add_foundation_with_payments(tip_height, blocks_per_epoch, &[])
}

/// [`re_add_foundation`] with the Foundation's payments (Story 8.5): `payments` is `(height applied, amount + fee)` in application
/// order. A payment applies AFTER the boundary of its own block and before the next one (design note 6), so the replay settles
/// each boundary, then subtracts every payment whose height falls in `[boundary, next boundary)` and is at most `tip_height`.
/// A payment that would overdraw the replayed balance, or that sits above the tip, is `NotTheChain`.
pub fn re_add_foundation_with_payments(
    tip_height: u64,
    blocks_per_epoch: u64,
    payments: &[(u64, u128)],
) -> Result<(BTreeMap<u32, u128>, u128), AuditError> {
    if blocks_per_epoch == 0 {
        return Err(AuditError::NotTheChain("re_add_foundation: blocks_per_epoch must be non-zero (an epoch of 0 blocks)".into()));
    }
    if let Some((h, _)) = payments.iter().find(|(h, _)| *h > tip_height) {
        return Err(AuditError::NotTheChain(format!("a Foundation payment at height {h} is above the tip {tip_height}")));
    }
    let perm = crate::chain_storage::foundation::frozen_permutation()
        .map_err(|e| AuditError::NotTheChain(format!("the frozen permutation: {e}")))?;
    let mut state = phase1_math::foundation::FoundationState::new();
    let mut sums: BTreeMap<u32, u128> = BTreeMap::new();
    let mut height = 0u64;
    while height <= tip_height {
        if state
            .balance
            .checked_add(phase1_math::foundation::FOUNDATION_MINT)
            .and_then(|b| b.checked_mul(phase1_math::STEP_NUM))
            .is_none()
        {
            return Err(AuditError::NotTheChain("the Foundation's replayed balance overflows u128".into()));
        }
        let (_owed, credits) = state.settle_epoch(&perm, height / blocks_per_epoch);
        for (city, amount) in credits {
            let slot = sums.entry(u32::from(city)).or_insert(0);
            *slot = phase1_math::add_demurrage(*slot, amount).ok_or(CityError::CounterOverflow { city: u32::from(city) })?;
        }
        for (h, debit) in payments.iter().filter(|(h, _)| *h >= height && *h < height + blocks_per_epoch) {
            state.balance = state.balance.checked_sub(*debit).ok_or_else(|| {
                AuditError::NotTheChain(format!("the Foundation payment at height {h} overdraws the replayed balance"))
            })?;
        }
        height += blocks_per_epoch;
    }
    Ok((sums, state.balance))
}

/// The chain checks both audits share (Story 16.4 extracted them from `audit_city_counters`, every message unchanged): `blocks` are heights
/// `1..=n` in order, each names the hash of the one before it (the first the genesis), each body is the one its header commits to (so an edited
/// field under a genuine header is refused as not the chain), and, when a `tip` is given, there are exactly as many blocks as its height and the
/// last one is the tip.
fn check_the_chain(network: Network, genesis: FixedHash, tip: Option<Tip>, blocks: &[&AgcBlock]) -> Result<(), AuditError> {
    if let Some(tip) = tip {
        if blocks.len() as u64 != tip.height {
            return Err(AuditError::NotTheChain(format!(
                "{} blocks given, the tip is at height {}",
                blocks.len(),
                tip.height
            )));
        }
    }
    for (i, b) in blocks.iter().enumerate() {
        if b.header.height != i as u64 + 1 {
            return Err(AuditError::NotTheChain(format!(
                "the block given for height {} is at height {}",
                i + 1,
                b.header.height
            )));
        }
    }
    // Every block must name the hash of the one before it, and the first must name the genesis.
    let mut expected_prev = genesis;
    for (i, b) in blocks.iter().enumerate() {
        if b.header.prev_hash != expected_prev {
            return Err(AuditError::NotTheChain(format!(
                "block {} does not link to the block before it",
                i + 1
            )));
        }
        // The header commits to the body: an edited `(city, owed)` under a genuine header is not the chain's block.
        b.check_body_root_for_network(network).map_err(|e| {
            AuditError::NotTheChain(format!(
                "block {}'s body is not the one its header commits to: {e}",
                i + 1
            ))
        })?;
        expected_prev = b.header.hash_for_network(network);
    }
    if let (Some(tip), Some(last)) = (tip, blocks.last()) {
        if last.header.hash_for_network(network) != tip.hash {
            return Err(AuditError::NotTheChain("the last block is not the tip".into()));
        }
    }
    Ok(())
}

/// Re-adds every `(city, owed)` of `blocks` (heights `1..=tip`, in order) and compares the sum with **every** city's
/// counter in `state`, the roster's 28,414, not only the cities that were paid: a city the blocks never credit must be
/// zero.
pub fn audit_city_counters<'a, V: PaymentCheck>(
    state: &AgcChainState<V>,
    blocks: impl IntoIterator<Item = &'a AgcBlock>,
) -> Result<(), AuditError> {
    let tip = state.tip()?.ok_or(AgcStateError::NotInitialised)?;
    let blocks: Vec<&AgcBlock> = blocks.into_iter().collect();
    check_the_chain(state.network(), state.genesis_hash(), Some(tip), &blocks)?;
    let mut sums = re_add(blocks.iter().copied())?;
    // Story 8.4: the Foundation's spill is a second source of counter credit, and so is part of the sum. The balance it leaves is
    // checked too.
    for (city, amount) in audit_foundation_balance(state)? {
        let slot = sums.entry(city).or_insert(0);
        *slot = phase1_math::add_demurrage(*slot, amount).ok_or(CityError::CounterOverflow { city })?;
    }
    let cities = state.cities()?;
    let len = cities.live_len()?;
    let len32 = u32::try_from(len).map_err(|_| AuditError::NotTheChain("the roster is larger than u32".into()))?;
    let mut mismatches = Vec::new();
    for city in 0..len32 {
        let recorded = cities.demurrage_in(city)?;
        let re_added = sums.get(&city).copied().unwrap_or(0);
        if recorded != re_added {
            mismatches.push(CounterMismatch {
                city,
                re_added,
                recorded,
            });
        }
    }
    // A payment to a city off the roster has no counter to compare: report every one, not only the first.
    for (city, re_added) in sums.range(len32..) {
        mismatches.push(CounterMismatch {
            city: *city,
            re_added: *re_added,
            recorded: 0,
        });
    }
    if !mismatches.is_empty() {
        return Err(AuditError::Mismatches(mismatches));
    }
    audit_entitlement(state)
}

/// **The Foundation's balance against what the store itself records**: every epoch boundary up to the tip, replayed from the arithmetic,
/// less every payment and term fee on record. It reads no block, so a record that was damaged together with the balance is not seen.
/// Returns what those boundaries credit to each city.
pub fn audit_foundation_balance<V: PaymentCheck>(state: &AgcChainState<V>) -> Result<BTreeMap<u32, u128>, AuditError> {
    let tip = state.tip()?.ok_or(AgcStateError::NotInitialised)?;
    // Story 8.5: the Foundation's payments, replayed from their public records (height, amount, fee), one per sequence
    // number up to `paid`: a missing record is a named failure, never a silent skip.
    let foundation = state.foundation()?;
    let mut payments = Vec::new();
    for seq in 0..foundation.paid() {
        let rec = foundation
            .payment_record(seq)
            .map_err(AgcStateError::from)?
            .ok_or_else(|| AuditError::NotTheChain(format!("the Foundation has no record of its payment number {seq}")))?;
        payments.push((rec.height, u128::from(rec.amount) + u128::from(rec.fee)));
    }
    // A record past the counter is a payment the counter does not know of (a rewind deletes them all): never silently ignored.
    if foundation.payment_record(foundation.paid()).map_err(AgcStateError::from)?.is_some() {
        return Err(AuditError::NotTheChain(format!(
            "the Foundation holds a record of payment number {} but has made only {} payments",
            foundation.paid(),
            foundation.paid()
        )));
    }
    if payments.windows(2).any(|w| w[0].0 > w[1].0) {
        return Err(AuditError::NotTheChain("the Foundation's payment records are not in height order".into()));
    }
    // Story 10.2: and the fees the Foundation paid for its term decision's items (a public record per block that carried any): a debit like a
    // payment's, at the block's height. The replay's per-epoch sum does not depend on the order within an epoch.
    payments.extend(foundation.term_fee_records().map_err(AgcStateError::from)?);
    payments.sort_by_key(|(h, _)| *h);
    let (spill, balance) = re_add_foundation_with_payments(tip.height, state.blocks_per_epoch(), &payments)?;
    let recorded_balance = state.foundation()?.balance();
    if recorded_balance != Some(balance) {
        return Err(AuditError::FoundationBalance { recorded: recorded_balance, re_added: balance, tip: tip.height });
    }
    Ok(spill)
}

/// **Story 2.19 (DW-175): the node-level mint invariant, the full walk.** Every roster city's `minted <= deposit_in(rate, epoch,
/// admission_epoch)`, `minted <= outflow` and `outflow - minted <= demurrage_in` at the tip's epoch (`mint::check_entitlement`: 28,414
/// rows), and so `total_minted <= total_accrued`. The block path checks only the rows a block raised (`CityCounters::
/// check_raised_mints_within_entitlement`); this is the audit's, where a corrupt or hand-edited store cannot pass quietly.
pub fn audit_entitlement<V: PaymentCheck>(state: &AgcChainState<V>) -> Result<(), AuditError> {
    let tip = state.tip()?.ok_or(AgcStateError::NotInitialised)?;
    let epoch = phase1_math::epoch_at_height_in(tip.height, state.blocks_per_epoch());
    let cities = state.cities()?;
    if let Some(v) = crate::chain_storage::mint::check_entitlement(cities, epoch)? {
        return Err(AuditError::Entitlement(v));
    }
    let minted = crate::chain_storage::mint::total_minted(cities)?;
    let accrued = crate::chain_storage::mint::total_accrued(cities, epoch)?;
    if minted > accrued {
        return Err(AuditError::SupplyExceedsEntitlement { minted, accrued, epoch });
    }
    Ok(())
}

// ---- Story 16.4: the legitimate note-pool total -------------------------------------------------------------------------------------
//
// `phase1_math::note_pool` DEFINES it (`pool = Σ coinbase + Σ Foundation notes + Σ release notes - Σ payment fees - Σ owed`, both payment lists);
// this section computes it from the blocks and checks the state's records against it. ⛔ **It is an offline audit and NOT a validity rule:** nothing
// on the block path calls it, no block is refused or scored on its result, and nothing is stored (no `ChainRecord` field, no header field).
// ⚠️ A counterfeit inside the hidden pool changes no public number, so this total cannot see one: it is detectable only at a crossing
// (`docs/design.md` §4.7).

/// The header line of the pool tool's output (and of the totals' CSV form).
pub const POOL_CSV_HEADER: &str = "height,generated,pool,in_tree";

/// The note pool as the blocks put it, at one height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolTotals {
    pub height: u64,
    /// Every atomic unit the block reward has minted through this height (what `ChainRecord::generated_after` holds).
    pub generated: u128,
    /// `phase1_math::note_pool` `pool`: every coinbase (matured or not), Foundation note and release note, less every payment's fee and owed.
    pub pool: u128,
    /// `pool` less the coinbases of the last `M` blocks, which have not yet entered the tree.
    pub in_tree: u128,
}

impl PoolTotals {
    /// One line of the pool tool's output (`POOL_CSV_HEADER`).
    pub fn csv_line(&self) -> String {
        format!("{},{},{},{}", self.height, self.generated, self.pool, self.in_tree)
    }
}

/// What a block put in, as the blocks derive it: the figures the state's [`ChainRecord`](super::ChainRecord) also holds, compared by [`audit_note_pool`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inflow {
    /// `phase1_math::block_reward` over what the blocks before it minted.
    pub reward: u128,
    /// `R + fees - P`: the coinbase amount.
    pub coinbase: u128,
    /// The sum of the block's Foundation payments' `amount` and its releases' `due` (the public notes other than the coinbase).
    pub public_notes: u128,
}

/// The fold: one block at a time, from heights `1`, the pool total and the figures the state records. It reads the blocks, `phase1_math` and an
/// in-memory `BlockWidthWindows` (which is `phase1_math`'s median arithmetic over the block weights) and **nothing of the node's database**. After
/// an `Err` the fold is spent: start a new one.
pub struct PoolFold {
    next_height: u64,
    maturity: u64,
    generated: u128,
    pool: u128,
    widths: BlockWidthWindows,
    /// Blocks in an epoch on this network: the epoch of a block is what decides whether a registered `(city, C)` has lapsed (Story 18.14).
    blocks_per_epoch: u64,
    /// Every award registered so far, by `(C, city)` (Story 18.14, EA-8: the node keys its rows by the pair since Story 17.12): only what `advance` needs
    /// to derive a release's `due`, and what decides which row a stage item means.
    awards: BTreeMap<([u8; 32], u32), FoldAward>,
    /// The coinbase amounts of the last `maturity` blocks (the immature ones), and their sum.
    recent: VecDeque<u128>,
    immature: u128,
}

/// One registered award as the fold keeps it (Story 18.14): the model's `Award`, the terms that bind a sync to its row, and whether a sync bound it.
#[derive(Clone, Debug)]
struct FoldAward {
    award: phase1_math::Award,
    code: [u8; 32],
    expiry_epoch: u32,
    /// A stage sync named this row (its `k1_public` hashes to `C` under this row's terms): what a release for a `C` held by several cities means.
    bound: bool,
}

fn not_the_chain(why: impl Into<String>) -> AuditError {
    AuditError::NotTheChain(why.into())
}

impl PoolFold {
    /// A fold at the genesis: height 0, nothing minted, an empty pool (no premine). `maturity` is the network's `AGC_COINBASE_MATURITY` and
    /// `blocks_per_epoch` its `AGC_BLOCKS_PER_EPOCH`.
    ///
    /// ⭐ Story 18.14: callers outside this module build a fold through [`fold_for_network`] and [`fold_from_snapshot`] (the one path the weekly digest and the
    /// pool-total tool share), never by naming this constructor.
    pub fn new(maturity: u64, blocks_per_epoch: u64) -> Self {
        PoolFold {
            next_height: 1,
            maturity,
            blocks_per_epoch,
            generated: 0,
            pool: 0,
            widths: BlockWidthWindows::in_memory(),
            awards: BTreeMap::new(),
            recent: VecDeque::new(),
            immature: 0,
        }
    }

    /// The height the next block must have (Story 18.15: the supply check asks whether a held fold is still the chain's).
    pub fn next_height(&self) -> u64 {
        self.next_height
    }

    /// Every unit the blocks folded so far have minted (Story 18.15).
    pub fn generated(&self) -> u128 {
        self.generated
    }

    /// Folds in the next block (height `next`), returning the totals after it and what it put in.
    pub fn step(&mut self, block: &AgcBlock) -> Result<(PoolTotals, Inflow), AuditError> {
        self.step_facts(block).map(|(totals, inflow, _)| (totals, inflow))
    }

    /// ⭐ **Story 16.26: [`PoolFold::step`] and the figures it derived on the way** (`BlockFacts`): ADDITIVE, `step` is this with the facts dropped, so
    /// nothing about the fold's arithmetic or its errors differs. The facts are read-only copies of values the fold already computed.
    pub fn step_facts(&mut self, block: &AgcBlock) -> Result<(PoolTotals, Inflow, BlockFacts), AuditError> {
        let height = block.header.height;
        if height != self.next_height {
            return Err(not_the_chain(format!("the block given for height {} is at height {height}", self.next_height)));
        }
        let body = &block.body;
        // The state refuses a block with no coinbase (`AgcBlockError::CoinbasePlacement`), and the amount is derived, never carried, so the fold
        // cannot read one from the body: it can only refuse a body that has none, rather than count a coinbase the chain would never have minted.
        if body.coinbase.is_none() {
            return Err(not_the_chain(format!("block {height} has no coinbase")));
        }
        let sum = |what: &str, it: &mut dyn Iterator<Item = u128>| -> Result<u128, AuditError> {
            let mut total = 0u128;
            for x in it {
                total = total
                    .checked_add(x)
                    .ok_or_else(|| not_the_chain(format!("block {height}: the {what} overflow a u128")))?;
            }
            Ok(total)
        };
        // Both payment lists: one `fee` each (the one-input payment's `owed`, the two-input payment's `owed_a + owed_b`, by `payment_credits`).
        let payment_fees = sum(
            "payment fees",
            &mut body.payments.iter().map(|p| u128::from(p.fee)).chain(body.two_input_payments.iter().map(|p| u128::from(p.fee))),
        )?;
        let owed = sum("owed amounts", &mut body.payment_credits().map(|(_, owed)| u128::from(owed)))?;
        // Every other fee reaches the coinbase too, but is paid from a treasury or the Foundation's balance, never from a note.
        let item_fees = sum(
            "item fees",
            &mut body
                .awards
                .iter()
                .map(item_fee)
                .chain(body.stage_actions.iter().map(item_fee))
                .chain(body.cancels.iter().map(item_fee))
                .chain(body.term_items.iter().map(item_fee))
                .chain(body.foundation_payments.iter().map(|p| u128::from(p.fee))),
        )?;
        let fees = payment_fees.checked_add(item_fees).ok_or_else(|| not_the_chain(format!("block {height}: the fees overflow a u128")))?;

        // Mechanism 3, in the chain's order: the block's awards register, then its stage actions run. A release's tranche is the note it creates.
        // ⭐ Story 18.14 (EA-8, D-828): the node's rule, not a stricter one. The node keys an award row by `(city, C)` (Story 17.12) and refuses a second
        // registration of the pair only while its row exists: the row is dropped, and the pair can be registered again, once the epoch passes its expiry
        // (`AwardStore::drop_tombstones`, `epoch > expiry`). The fold has no prune cap to model, so it refuses a pair exactly while its award has not lapsed.
        let epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
        for award in &body.awards {
            if award.terms.total > u128::from(u64::MAX) {
                return Err(not_the_chain(format!("block {height}: an award's total does not fit a u64")));
            }
            let key = (award.terms.commitment, award.terms.city);
            if let Some(old) = self.awards.get(&key) {
                if epoch <= old.expiry_epoch {
                    return Err(not_the_chain(format!(
                        "block {height}: an award is registered under a (city {}, C) that is already registered and still live (its expiry epoch is {}, this block is in epoch {epoch})",
                        award.terms.city, old.expiry_epoch
                    )));
                }
            }
            self.awards.insert(
                key,
                FoldAward {
                    award: phase1_math::Award::new(award.terms.total, u32::MAX),
                    code: award.terms.code,
                    expiry_epoch: award.terms.expiry_epoch,
                    bound: false,
                },
            );
        }
        let mut release_notes = 0u128;
        for action in &body.stage_actions {
            if let StageAction::Sync { c, k1_public, .. } = action {
                // The row a sync means: the lone row, else the one whose terms hash to `C` under `k1_public` (the node's `sync_city`). A sync the fold
                // cannot place is left alone: the fold derives nothing from a sync but this binding.
                let rows: Vec<u32> = self.awards.range((*c, 0)..=(*c, u32::MAX)).map(|((_, city), _)| *city).collect();
                let chosen = if rows.len() == 1 {
                    Some(rows[0])
                } else {
                    let mut hasher = Poseidon2::new().map_err(|e| not_the_chain(format!("block {height}: the hasher: {e}")))?;
                    rows.iter().copied().find(|city| {
                        let row = &self.awards[&(*c, *city)];
                        phase1_math::award_commitment(|i| hasher.sponge(i), &row.code, k1_public, row.expiry_epoch, *city).is_ok_and(|h| h == *c)
                    })
                };
                if let Some(city) = chosen {
                    if let Some(row) = self.awards.get_mut(&(*c, city)) {
                        row.bound = true;
                    }
                }
            }
            if let StageAction::Release { c, bps, .. } = action {
                // The row a release means: the lone row, else the bound one, else the lowest city (the node's `release_city` and `resolve`).
                let mut under_c = self.awards.range((*c, 0)..=(*c, u32::MAX));
                let city = match (under_c.next(), under_c.next()) {
                    (None, _) => None,
                    (Some(((_, city), _)), None) => Some(*city),
                    (Some(((_, lowest), _)), Some(_)) => Some(
                        self.awards.range((*c, 0)..=(*c, u32::MAX)).find(|(_, row)| row.bound).map_or(*lowest, |((_, bound), _)| *bound),
                    ),
                };
                let city = city.ok_or_else(|| not_the_chain(format!("block {height}: a release names a C no award was registered under")))?;
                let award = &mut self.awards.get_mut(&(*c, city)).expect("the row was just found").award;
                let due = award
                    .advance(*bps, 0)
                    .map_err(|e| not_the_chain(format!("block {height}: a release is refused by the model: {e}")))?;
                release_notes = release_notes
                    .checked_add(due)
                    .ok_or_else(|| not_the_chain(format!("block {height}: the releases overflow a u128")))?;
            }
        }
        let foundation_notes = sum("Foundation payments", &mut body.foundation_payments.iter().map(|p| u128::from(p.amount)))?;

        // The coinbase, derived as the node derives it: R from what was minted before, the median as of the parent, then this block's weight joins.
        let reward = phase1_math::block_reward(self.generated);
        // Story 17.18: the weight the node judged the block by and pushed into its windows is the FEE WEIGHT, from the same one helper.
        let weight = block.fee_weight().map_err(|e| not_the_chain(format!("block {height}: {e}")))? as u128;
        let encoded_bytes = block.encoded_len().map_err(|e| not_the_chain(format!("block {height}: {e}")))? as u128;
        let median = self.widths.effective_median().map_err(|e| not_the_chain(format!("block {height}: the width windows: {e}")))?;
        let short_median = self.widths.short_median().map_err(|e| not_the_chain(format!("block {height}: the width windows: {e}")))?;
        let long_median = self.widths.long_term_median().map_err(|e| not_the_chain(format!("block {height}: the width windows: {e}")))?;
        let coinbase = phase1_math::coinbase_with_width_penalty(reward, fees, weight, median)
            .ok_or_else(|| not_the_chain(format!("block {height}: its fees do not cover the width penalty of a block of {weight} bytes over a median of {median}")))?;
        self.widths
            .push(height, weight)
            .map_err(|e| not_the_chain(format!("block {height}: the width windows: {e}")))?;

        let flows = phase1_math::note_pool::BlockFlows { coinbase, foundation_notes, release_notes, payment_fees, owed };
        let pool = phase1_math::note_pool::pool_after(self.pool, &flows).ok_or(AuditError::PoolUnderflow { height })?;
        self.recent.push_back(coinbase);
        self.immature = self.immature.checked_add(coinbase).ok_or(AuditError::PoolUnderflow { height })?;
        while self.recent.len() as u64 > self.maturity {
            // A coinbase `maturity` blocks old has entered the tree.
            let matured = self.recent.pop_front().expect("longer than a maturity of at least 0");
            self.immature -= matured;
        }
        let in_tree = phase1_math::note_pool::in_tree(pool, self.immature).ok_or(AuditError::PoolUnderflow { height })?;
        self.generated = self.generated.checked_add(reward).ok_or_else(|| not_the_chain(format!("block {height}: the minted total overflows")))?;
        self.pool = pool;
        self.next_height = height + 1;
        let public_notes = foundation_notes + release_notes; // each was summed under the same cap: both fit the pool above
        let totals = PoolTotals { height, generated: self.generated, pool, in_tree };
        // Both payment lists, one `(owed, epoch)` per input: the one-input payment's, and the two-input payment's two tuples. Story 24.7a: a payment carries no
        // age, so what the supply tripwire can know of a spent note is the payment's own epoch, which no note's age exceeds (DW-2105).
        let payments: Vec<(u128, u32)> = body
            .payments
            .iter()
            .map(|p| (u128::from(p.owed), p.epoch))
            .chain(body.two_input_payments.iter().flat_map(|p| {
                let epoch = p.epoch;
                p.tuples().into_iter().map(move |(_, _, owed)| (u128::from(owed), epoch))
            }))
            .collect();
        let payment_wire_bytes: u128 = body
            .payments
            .iter()
            .map(|p| u128::from(p.wire_size()))
            .chain(body.two_input_payments.iter().map(|p| u128::from(p.wire_size())))
            .sum();
        let facts = BlockFacts {
            height,
            timestamp: block.header.timestamp.as_u64(),
            weight,
            encoded_bytes,
            fees,
            payment_fees,
            payment_wire_bytes,
            effective_median: median,
            short_median,
            long_median,
            penalty: phase1_math::width_penalty(weight, median),
            coinbase,
            payments,
            totals,
        };
        Ok((totals, Inflow { reward, coinbase, public_notes }, facts))
    }
}

/// ⭐ **Story 16.26: the fold's state as plain data**, so a report tool that runs once a day can stop after a closed day and resume the next run without
/// re-reading the chain. READ-ONLY and offline like the fold itself. The width windows are NOT in it: they are `phase1_math`'s arithmetic over the block
/// weights, rebuilt exactly by pushing every weight again (`PoolFold::restore`), so the tool keeps the weights and no copy of the windows.
/// Since Story 17.18 every such weight is a block's FEE WEIGHT (`AgcBlock::fee_weight`, the header left out).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldSnapshot {
    /// The height the fold expects next (one past the last block folded).
    pub next_height: u64,
    pub maturity: u64,
    pub generated: u128,
    pub pool: u128,
    pub immature: u128,
    /// The coinbase amounts of the last `maturity` blocks, oldest first.
    pub recent: Vec<u128>,
    /// Blocks in an epoch (not in a digest's state file: the reader names it from the network).
    pub blocks_per_epoch: u64,
    /// Every award the fold registered, by `(C, city)` ascending.
    pub awards: Vec<FoldAwardRow>,
}

/// One award of a [`FoldSnapshot`] (Story 18.14): what `advance` needs to derive a release's `due`, and what places a stage item on its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldAwardRow {
    pub c: [u8; 32],
    pub city: u32,
    pub total: u128,
    pub progress_bps: u16,
    pub released: u128,
    pub expiry_epoch: u32,
    pub code: [u8; 32],
    pub bound: bool,
}

impl PoolFold {
    /// The state after the last block folded (see [`FoldSnapshot`]).
    pub fn snapshot(&self) -> FoldSnapshot {
        FoldSnapshot {
            next_height: self.next_height,
            maturity: self.maturity,
            generated: self.generated,
            pool: self.pool,
            immature: self.immature,
            recent: self.recent.iter().copied().collect(),
            blocks_per_epoch: self.blocks_per_epoch,
            awards: self
                .awards
                .iter()
                .map(|((c, city), a)| FoldAwardRow {
                    c: *c,
                    city: *city,
                    total: a.award.total,
                    progress_bps: a.award.progress_bps,
                    released: a.award.released,
                    expiry_epoch: a.expiry_epoch,
                    code: a.code,
                    bound: a.bound,
                })
                .collect(),
        }
    }

    /// A fold put back from a snapshot and the raw weight of every block folded so far (`weights[i]` is height `i + 1`'s). Refused, by name, when the
    /// weights are not exactly the blocks before `next_height` or the windows cannot take them.
    pub fn restore(snapshot: &FoldSnapshot, weights: &[u128]) -> Result<PoolFold, AuditError> {
        if snapshot.next_height < 1 || weights.len() as u64 != snapshot.next_height - 1 {
            return Err(not_the_chain(format!(
                "the snapshot expects height {} next, so {} weights, and {} were given",
                snapshot.next_height,
                snapshot.next_height.saturating_sub(1),
                weights.len()
            )));
        }
        let mut widths = BlockWidthWindows::in_memory();
        for (i, w) in weights.iter().enumerate() {
            widths.push(i as u64 + 1, *w).map_err(|e| not_the_chain(format!("block {}: the width windows: {e}", i + 1)))?;
        }
        let awards = snapshot
            .awards
            .iter()
            .map(|r| {
                let mut a = phase1_math::Award::new(r.total, u32::MAX);
                a.progress_bps = r.progress_bps;
                a.released = r.released;
                ((r.c, r.city), FoldAward { award: a, code: r.code, expiry_epoch: r.expiry_epoch, bound: r.bound })
            })
            .collect();
        if snapshot.blocks_per_epoch == 0 {
            return Err(not_the_chain("the snapshot's blocks_per_epoch is zero"));
        }
        Ok(PoolFold {
            next_height: snapshot.next_height,
            maturity: snapshot.maturity,
            blocks_per_epoch: snapshot.blocks_per_epoch,
            generated: snapshot.generated,
            pool: snapshot.pool,
            widths,
            awards,
            recent: snapshot.recent.iter().copied().collect(),
            immature: snapshot.immature,
        })
    }
}

/// ⭐ **Story 16.26: what one block cost, as the fold derived it** (read-only; nothing is stored and no rule reads it). The medians are the windows' values
/// AS OF THE PARENT, before this block's weight joined them: the figures the block was judged against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockFacts {
    pub height: u64,
    /// The header's timestamp, in seconds since the Unix epoch (the day a row belongs to is its UTC date).
    pub timestamp: u64,
    /// `AgcBlock::fee_weight` (Story 17.18): the weight the width rule reads, the header left out.
    pub weight: u128,
    /// `AgcBlock::encoded_len`: the whole block's bytes, header included (what it costs to send and keep; no rule but the ceiling reads it).
    pub encoded_bytes: u128,
    /// Every fee the block's coinbase returns (payments and items).
    pub fees: u128,
    /// The payments' fees alone (the one-input and the two-input lists).
    pub payment_fees: u128,
    /// The wire bytes of the block's payments (both lists): what the fee floor prices.
    pub payment_wire_bytes: u128,
    /// `M` as of the parent.
    pub effective_median: u128,
    /// `Ms`, the plain median of the short window as of the parent.
    pub short_median: u128,
    /// `Ml`, the long-term median as of the parent, floored.
    pub long_median: u128,
    /// `phase1_math::width_penalty(weight, effective_median)`.
    pub penalty: u128,
    pub coinbase: u128,
    /// `(owed, epoch)` of every payment input (Story 24.7a: the payment's epoch bounds every age it can name; no age is on the wire), in list order (the one-input list, then the two-input list's slot a and slot b).
    pub payments: Vec<(u128, u32)>,
    /// The pool totals after this block.
    pub totals: PoolTotals,
}

/// **The totals from the blocks alone** (no state, no database): the chain checks of [`audit_city_counters`] (heights, links, body roots; there is no
/// tip to compare), then the fold over heights `1..=n`. One entry per height.
pub fn re_add_note_pool<'a>(
    network: Network,
    genesis_hash: FixedHash,
    maturity: u64,
    blocks: impl IntoIterator<Item = &'a AgcBlock>,
) -> Result<Vec<PoolTotals>, AuditError> {
    let blocks: Vec<&AgcBlock> = blocks.into_iter().collect();
    check_the_chain(network, genesis_hash, None, &blocks)?;
    let mut fold = PoolFold::new(maturity, ConsensusConstants::agc_blocks_per_epoch(network));
    let mut out = Vec::with_capacity(blocks.len());
    for b in blocks {
        out.push(fold.step(b)?.0);
    }
    Ok(out)
}

/// **The state against the blocks, at every height.** The blocks must be the state's chain (`1..=tip`, the last one the tip). The fold derives each
/// height's reward, coinbase amount and public-note amounts; each is compared with what the state's chain-index record for that height holds, and the
/// FIRST disagreement, lowest height first, is [`AuditError::PoolTotalsPart`]. Returns the totals at every height.
///
/// ⛔ Offline: no block path calls this (Story 16.4).
pub fn audit_note_pool<'a, V: PaymentCheck>(
    state: &AgcChainState<V>,
    blocks: impl IntoIterator<Item = &'a AgcBlock>,
) -> Result<Vec<PoolTotals>, AuditError> {
    let tip = state.tip()?.ok_or(AgcStateError::NotInitialised)?;
    let blocks: Vec<&AgcBlock> = blocks.into_iter().collect();
    check_the_chain(state.network(), state.genesis_hash(), Some(tip), &blocks)?;
    let mut fold = PoolFold::new(state.coinbase_maturity(), state.blocks_per_epoch());
    let mut out = Vec::with_capacity(blocks.len());
    let mut previous = state.record(0)?.ok_or(AgcStateError::MissingRecord(0))?;
    for b in blocks {
        let (totals, inflow) = fold.step(b)?;
        let height = totals.height;
        let record = state.record(height)?.ok_or(AgcStateError::MissingRecord(height))?;
        let part = |what: &'static str, re_derived: u128, recorded: u128| AuditError::PoolTotalsPart {
            height,
            what,
            re_derived,
            recorded,
            pool: totals.pool,
            in_tree: totals.in_tree,
        };
        // The reward: what the running total rose by. A running total that FELL is a mismatch too (recorded as 0).
        let recorded_reward = record.generated_after.checked_sub(previous.generated_after).unwrap_or(0);
        if recorded_reward != inflow.reward || record.generated_after != totals.generated {
            return Err(part("reward", inflow.reward, recorded_reward));
        }
        let recorded_coinbase = record.coinbase.as_ref().map_or(0, |c| u128::from(c.amount));
        if recorded_coinbase != inflow.coinbase {
            return Err(part("coinbase", inflow.coinbase, recorded_coinbase));
        }
        // Checked: a sum that overflows a u128 is a mismatch (recorded as the maximum), never a wrapped or clamped total that could agree.
        let recorded_notes = record
            .public_notes
            .iter()
            .try_fold(0u128, |a, n| a.checked_add(u128::from(n.opening.amount)))
            .unwrap_or(u128::MAX);
        if recorded_notes != inflow.public_notes {
            return Err(part("public notes", inflow.public_notes, recorded_notes));
        }
        previous = record;
        out.push(totals);
    }
    Ok(out)
}

/// The height a file name spells in `KeptBlockStore`'s one form, `<height:020>.<ext>`: exactly twenty ASCII digits, then the extension. Any other
/// spelling (`5.agcblock`, `+5.agcblock`) is not a block file of the store and is ignored, so the reader cannot count a file it would never read.
fn height_of(name: &str, ext: &str) -> Option<u64> {
    let stem = name.strip_suffix(ext)?.strip_suffix('.')?;
    if stem.len() != 20 || !stem.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    stem.parse::<u64>().ok()
}

/// The heights a block directory holds, by extension: `(blocks, pruned records)`.
fn heights_in(dir: &Path) -> Result<(BTreeSet<u64>, BTreeSet<u64>), AuditError> {
    let io = |e: std::io::Error| AuditError::BlockFile { height: 1, why: format!("cannot read the directory {}: {e}", dir.display()) };
    let (mut blocks, mut pruned) = (BTreeSet::new(), BTreeSet::new());
    for entry in std::fs::read_dir(dir).map_err(io)? {
        let name = entry.map_err(io)?.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some(h) = height_of(name, "agcblock") {
            blocks.insert(h);
        } else if let Some(h) = height_of(name, "agcpruned") {
            pruned.insert(h);
        }
    }
    Ok((blocks, pruned))
}

/// **The totals from block files alone** (`<height:020>.agcblock`, as `KeptBlockStore` keeps them): reads heights `1..` until the first with no file,
/// decodes each, and runs [`re_add_note_pool`] with the network's own maturity and genesis. Read-only: it never writes, and (unlike
/// `KeptBlockStore::in_directory`) never deletes a stale `.tmp`.
///
/// Refused by name, with the height: a height kept only as a `.agcpruned` record (it keeps no block weight, so the height cannot be totalled; a
/// ledger entry owns that), and any file above a missing height.
pub fn note_pool_from_block_dir(dir: &Path, network: Network) -> Result<Vec<PoolTotals>, AuditError> {
    let (blocks, pruned) = heights_in(dir)?;
    // A directory with no height 1 (empty, the wrong path, only stale `.tmp` files) holds no chain to total: refused, never an empty success.
    if !blocks.contains(&1) && !pruned.contains(&1) {
        return Err(AuditError::BlockFile { height: 1, why: format!("no block file for height 1 in {}", dir.display()) });
    }
    let mut decoded = Vec::new();
    let mut height = 1u64;
    loop {
        if blocks.contains(&height) {
            let file = dir.join(format!("{height:020}.agcblock"));
            let bytes = std::fs::read(&file)
                .map_err(|e| AuditError::BlockFile { height, why: format!("cannot read {}: {e}", file.display()) })?;
            let block = AgcBlock::from_bytes(&bytes).map_err(|e| not_the_chain(format!("the file for height {height} does not decode: {e}")))?;
            decoded.push(block);
        } else if pruned.contains(&height) {
            return Err(AuditError::BlockFile {
                height,
                why: "kept only as a pruned record, which holds no block weight (Story 6.4): the height cannot be totalled".into(),
            });
        } else {
            break;
        }
        height += 1;
    }
    let highest = blocks.iter().chain(pruned.iter()).next_back().copied().unwrap_or(0);
    if highest > height {
        return Err(AuditError::BlockFile { height, why: format!("the file is missing, and the directory holds one for height {highest}") });
    }
    re_add_note_pool(
        network,
        get_agc_genesis_block(network).hash_for_network(network),
        ConsensusConstants::agc_coinbase_maturity(network),
        decoded.iter(),
    )
}

// ---- Story 18.14 (D-828): the anchored supply audit, over the ONE fold -----------------------------------------------------------------------------------
//
// ⭐ The weekly digest (Story 16.26) and the `agc_supply_audit` tool both fold blocks through [`PoolFold`], and both reach it only through the two
// constructors below: `agc_node`'s `story_18_14_one_fold` test fails if either file names `PoolFold::new` or `PoolFold::restore` itself.
// ⛔ Offline, read-only: the audit reads BLOCKS and a stated anchor, never the database of the node it audits (EA-8, D-827 R12).

/// The one way to start a fold at the genesis of `network`.
pub fn fold_for_network(network: Network) -> PoolFold {
    PoolFold::new(ConsensusConstants::agc_coinbase_maturity(network), ConsensusConstants::agc_blocks_per_epoch(network))
}

/// The one way to put a fold back from a snapshot and the weight of every block before it.
pub fn fold_from_snapshot(snapshot: &FoldSnapshot, weights: &[u128]) -> Result<PoolFold, AuditError> {
    PoolFold::restore(snapshot, weights)
}

fn hex32s(h: &[u8; 32]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex32s(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// A checkpointed anchor of the supply audit: everything it needs to carry on from `fold.next_height` with no block below it. The operator names its
/// sha256 ([`AnchorSnapshot::sha256_hex`]) and the tool refuses a file that does not match before it folds a block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchorSnapshot {
    pub network: Network,
    pub fold: FoldSnapshot,
    /// The raw weight of every block folded so far (`weights[i]` is height `i + 1`'s): the width windows are rebuilt from it. Since Story
    /// 17.18 each is the block's FEE WEIGHT (`BlockFacts::weight`); an anchor written before it holds whole lengths and must be made again.
    pub weights: Vec<u128>,
    /// The hash of the last block folded (the genesis's, for an anchor at genesis).
    pub last_hash: [u8; 32],
    /// Σ `owed` credited to each city by payments so far.
    pub city_sums: BTreeMap<u32, u128>,
    /// Every Foundation debit so far, `(height, amount + fee)`, ascending by height: payments and the fees of its term items.
    pub debits: Vec<(u64, u128)>,
}

impl AnchorSnapshot {
    const FIRST_LINE: &'static str = "agc_supply_anchor v1";

    /// The file's text: one fact a line, in a fixed order, so the same anchor always hashes the same.
    pub fn to_text(&self) -> String {
        use std::fmt::Write as _;
        let f = &self.fold;
        let mut s = format!("{}\nnetwork {:?}\nnext_height {}\nlast_hash {}\n", Self::FIRST_LINE, self.network, f.next_height, hex32s(&self.last_hash));
        let _ = writeln!(s, "maturity {}\nblocks_per_epoch {}\ngenerated {}\npool {}\nimmature {}", f.maturity, f.blocks_per_epoch, f.generated, f.pool, f.immature);
        let list = |v: &[u128]| v.iter().map(u128::to_string).collect::<Vec<_>>().join(",");
        let _ = writeln!(s, "recent {}\nweights {}", list(&f.recent), list(&self.weights));
        for r in &f.awards {
            let _ = writeln!(
                s,
                "award {} {} {} {} {} {} {} {}",
                hex32s(&r.c),
                r.city,
                r.total,
                r.progress_bps,
                r.released,
                r.expiry_epoch,
                hex32s(&r.code),
                u8::from(r.bound)
            );
        }
        for (city, sum) in &self.city_sums {
            let _ = writeln!(s, "city {city} {sum}");
        }
        for (h, d) in &self.debits {
            let _ = writeln!(s, "debit {h} {d}");
        }
        s
    }

    /// The sha256 of [`to_text`](Self::to_text)'s bytes, lowercase hex: the figure the operator names.
    pub fn sha256_hex(text: &str) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Reads an anchor, **refusing it before anything else when its sha256 is not `expected_sha256`** (case-insensitive). A file for another network is refused.
    pub fn parse_verified(text: &str, expected_sha256: &str, network: Network) -> Result<AnchorSnapshot, AuditError> {
        let actual = Self::sha256_hex(text);
        if !actual.eq_ignore_ascii_case(expected_sha256.trim()) {
            return Err(not_the_chain(format!("the snapshot's sha256 is {actual}, not the {} the operator named: refused before any block is folded", expected_sha256.trim())));
        }
        Self::parse(text, network)
    }

    fn parse(text: &str, network: Network) -> Result<AnchorSnapshot, AuditError> {
        let bad = |why: &str| not_the_chain(format!("the snapshot is malformed ({why})"));
        let mut lines = text.lines();
        if lines.next() != Some(Self::FIRST_LINE) {
            return Err(bad("wrong first line"));
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let (mut net, mut next, mut last, mut maturity, mut bpe, mut generated, mut pool, mut immature) = (None, None, None, None, None, None, None, None);
        let (mut recent, mut weights) = (None, None);
        let (mut awards, mut city_sums, mut debits) = (Vec::new(), BTreeMap::new(), Vec::new());
        let nums = |rest: &str| -> Option<Vec<u128>> {
            if rest.is_empty() {
                Some(Vec::new())
            } else {
                rest.split(',').map(|v| v.parse::<u128>().ok()).collect()
            }
        };
        for line in lines {
            let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
            if !matches!(key, "award" | "city" | "debit") && !seen.insert(key) {
                return Err(bad(&format!("the key `{key}` appears twice")));
            }
            match key {
                "network" => net = Some(rest.to_string()),
                "next_height" => next = rest.parse::<u64>().ok(),
                "last_hash" => last = Some(unhex32s(rest).ok_or_else(|| bad("last_hash"))?),
                "maturity" => maturity = rest.parse::<u64>().ok(),
                "blocks_per_epoch" => bpe = rest.parse::<u64>().ok(),
                "generated" => generated = rest.parse::<u128>().ok(),
                "pool" => pool = rest.parse::<u128>().ok(),
                "immature" => immature = rest.parse::<u128>().ok(),
                "recent" => recent = Some(nums(rest).ok_or_else(|| bad("recent"))?),
                "weights" => weights = Some(nums(rest).ok_or_else(|| bad("weights"))?),
                "award" => {
                    let f: Vec<&str> = rest.split(' ').collect();
                    let row = (|| {
                        Some(FoldAwardRow {
                            c: unhex32s(f.first()?)?,
                            city: f.get(1)?.parse().ok()?,
                            total: f.get(2)?.parse().ok()?,
                            progress_bps: f.get(3)?.parse().ok()?,
                            released: f.get(4)?.parse().ok()?,
                            expiry_epoch: f.get(5)?.parse().ok()?,
                            code: unhex32s(f.get(6)?)?,
                            bound: match *f.get(7)? {
                                "0" => false,
                                "1" => true,
                                _ => return None,
                            },
                        })
                    })();
                    awards.push(row.ok_or_else(|| bad("award"))?);
                },
                "city" => {
                    let (c, v) = rest.split_once(' ').ok_or_else(|| bad("city"))?;
                    let id = c.parse::<u32>().map_err(|_| bad("city"))?;
                    if city_sums.insert(id, v.parse::<u128>().map_err(|_| bad("city"))?).is_some() {
                        return Err(bad("a city is listed twice"));
                    }
                },
                "debit" => {
                    let (h, v) = rest.split_once(' ').ok_or_else(|| bad("debit"))?;
                    debits.push((h.parse::<u64>().map_err(|_| bad("debit"))?, v.parse::<u128>().map_err(|_| bad("debit"))?));
                },
                _ => return Err(bad("an unknown line")),
            }
        }
        if net.as_deref() != Some(&format!("{network:?}")) {
            return Err(not_the_chain(format!("the snapshot is for network {}, this audit is for {network:?}", net.unwrap_or_default())));
        }
        let next_height = next.filter(|n| *n >= 1).ok_or_else(|| bad("next_height"))?;
        let weights = weights.ok_or_else(|| bad("weights"))?;
        if weights.len() as u64 != next_height - 1 {
            return Err(bad("the weights do not match the height"));
        }
        let (maturity, bpe) = (maturity.ok_or_else(|| bad("maturity"))?, bpe.ok_or_else(|| bad("blocks_per_epoch"))?);
        if maturity != ConsensusConstants::agc_coinbase_maturity(network) || bpe != ConsensusConstants::agc_blocks_per_epoch(network) {
            return Err(bad(&format!("maturity {maturity} and blocks_per_epoch {bpe} are not {network:?}'s own constants")));
        }
        let recent = recent.ok_or_else(|| bad("recent"))?;
        if recent.len() as u64 > maturity {
            return Err(bad("more recent coinbases than the maturity"));
        }
        if awards.windows(2).any(|w: &[FoldAwardRow]| (w[0].c, w[0].city) >= (w[1].c, w[1].city)) {
            return Err(bad("award lines are not strictly ascending by (C, city): a pair is listed twice or out of order"));
        }
        if debits.windows(2).any(|w: &[(u64, u128)]| w[0].0 >= w[1].0) {
            return Err(bad("debit heights are not strictly ascending"));
        }
        Ok(AnchorSnapshot {
            network,
            fold: FoldSnapshot {
                next_height,
                maturity,
                generated: generated.ok_or_else(|| bad("generated"))?,
                pool: pool.ok_or_else(|| bad("pool"))?,
                immature: immature.ok_or_else(|| bad("immature"))?,
                recent,
                blocks_per_epoch: bpe,
                awards,
            },
            weights,
            last_hash: last.ok_or_else(|| bad("last_hash"))?,
            city_sums,
            debits,
        })
    }
}

/// What the anchored audit prints: the figures the blocks derive, with the anchor they started from, and what it did and did not check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupplyReport {
    /// `genesis`, or `snapshot <sha256> (next height N)`.
    pub anchor: String,
    pub totals: PoolTotals,
    pub tip_hash: [u8; 32],
    /// The Foundation's balance at the tip, replayed (`re_add_foundation_with_payments`).
    pub foundation_balance: u128,
    /// Everything the Foundation has paid out: its payments and the fees of its term items (the debits the replay subtracts).
    pub foundation_outflow: u128,
    /// Every city's `demurrage_in`: payments' `owed` plus the Foundation's spill, for ids `0..max(ROSTER_LEN, highest credited id + 1)`.
    pub cities: Vec<u128>,
    /// Whether every block from the genesis passed the node's city rules ([`SupplyAudit::check_city_mints`]).
    pub city_mints_checked: bool,
}

impl SupplyReport {
    /// The printed form: `key value` lines, then one `city <id> <demurrage_in>` line per city.
    pub fn render(&self) -> String {
        use std::fmt::Write as _;
        // The two limits are part of the report, so that a clean exit is not read as more than it is. They are before `cities`, so
        // that the city rows still follow their count.
        let mut s = format!(
            "anchor {}\nheight {}\ntip_hash {}\ngenerated {}\npool {}\nin_tree {}\nfoundation_balance {}\nfoundation_outflow {}\n\
             checked no nullifier is spent twice in the blocks above the anchor\n\
             {}\n\
             cities {}\n",
            self.anchor,
            self.totals.height,
            hex32s(&self.tip_hash),
            self.totals.generated,
            self.totals.pool,
            self.totals.in_tree,
            self.foundation_balance,
            self.foundation_outflow,
            if self.city_mints_checked {
                "checked no city minted more than it was entitled to, by the node's own city rules"
            } else {
                "not_checked whether a city's new coins stay within its entitlement"
            },
            self.cities.len()
        );
        for (i, v) in self.cities.iter().enumerate() {
            let _ = writeln!(s, "city {i} {v}");
        }
        s
    }
}

/// The most cities past the genesis roster the report will print rows for (Story 10.4 adds cities one id at a time; this is a bound on a report's memory, not a rule).
pub const MAX_ADDED_CITIES: usize = 100_000;

/// The supply audit: [`PoolFold`] plus the two things the pool total does not carry (each city's `owed` credits and the Foundation's debits), advanced one
/// block at a time with the chain checks (height, link, body root) a block directory needs, and the refusal of a nullifier spent twice.
pub struct SupplyAudit {
    network: Network,
    anchor: String,
    fold: PoolFold,
    last_hash: [u8; 32],
    weights: Vec<u128>,
    city_sums: BTreeMap<u32, u128>,
    debits: Vec<(u64, u128)>,
    /// Every nullifier spent by the blocks folded in this run, with the height that spent it. Not part of a snapshot, so a second
    /// spend of a note first spent below the anchor is not seen.
    spent: HashMap<[u8; 32], u64>,
    /// The node's city engines, run beside the fold. `None`: city mints are not checked ([`SupplyAudit::check_city_mints`]).
    pub(super) mints: Option<mints::CityReplay>,
}

impl SupplyAudit {
    /// From the genesis.
    pub fn from_genesis(network: Network) -> SupplyAudit {
        let mut last_hash = [0u8; 32];
        last_hash.copy_from_slice(get_agc_genesis_block(network).hash_for_network(network).as_slice());
        SupplyAudit { network, anchor: "genesis".into(), fold: fold_for_network(network), last_hash, weights: Vec::new(), city_sums: BTreeMap::new(), debits: Vec::new(), spent: HashMap::new(), mints: None }
    }

    /// From an anchor already verified against the operator's hash (`AnchorSnapshot::parse_verified`).
    pub fn from_anchor(anchor: &AnchorSnapshot, sha256: &str) -> Result<SupplyAudit, AuditError> {
        Ok(SupplyAudit {
            network: anchor.network,
            anchor: format!("snapshot {sha256} (next height {})", anchor.fold.next_height),
            fold: fold_from_snapshot(&anchor.fold, &anchor.weights)?,
            last_hash: anchor.last_hash,
            weights: anchor.weights.clone(),
            city_sums: anchor.city_sums.clone(),
            debits: anchor.debits.clone(),
            spent: HashMap::new(),
            mints: None,
        })
    }

    /// Also check every city's mints, from here on. Only before the first block: the city rows follow from every block since the
    /// genesis, and a snapshot does not hold them.
    pub fn check_city_mints(&mut self) -> Result<(), AuditError> {
        if self.fold.next_height != 1 {
            return Err(not_the_chain("city mints can be checked only from the genesis: a snapshot does not hold the city rows"));
        }
        self.mints = Some(mints::CityReplay::at_genesis(self.network)?);
        Ok(())
    }

    /// The height the next block must have.
    pub fn next_height(&self) -> u64 {
        self.fold.next_height
    }

    /// Folds in the next block: it must link to the one before, carry the body its header commits to and spend no nullifier again.
    /// After an `Err` the audit is spent.
    pub fn step(&mut self, block: &AgcBlock) -> Result<PoolTotals, AuditError> {
        let height = block.header.height;
        if height != self.fold.next_height {
            return Err(not_the_chain(format!("the block given for height {} is at height {height}", self.fold.next_height)));
        }
        if block.header.prev_hash.as_slice() != self.last_hash.as_slice() {
            return Err(not_the_chain(format!("block {height} does not link to the block before it")));
        }
        block
            .check_body_root_for_network(self.network)
            .map_err(|e| not_the_chain(format!("block {height}'s body is not the one its header commits to: {e}")))?;
        // Both payment lists, by the one enumeration the chain's own duplicate check uses. A second spend changes no public total,
        // so the fold alone would end clean over it.
        for nullifier in block.body.spent_nullifiers() {
            if let Some(first) = self.spent.insert(nullifier, height) {
                return Err(not_the_chain(format!(
                    "a nullifier is spent twice, in block {first} and in block {height}: {}",
                    hex32s(&nullifier)
                )));
            }
        }
        let (totals, _inflow, facts) = self.fold.step_facts(block)?;
        if let Some(mints) = &mut self.mints {
            mints.step(block)?;
        }
        for (city, owed) in block.body.payment_credits() {
            let slot = self.city_sums.entry(city).or_insert(0);
            *slot = phase1_math::add_demurrage(*slot, u128::from(owed)).ok_or(CityError::CounterOverflow { city })?;
        }
        let overflow = || not_the_chain(format!("block {height}: the Foundation's debits overflow a u128"));
        let mut debit = 0u128;
        for p in &block.body.foundation_payments {
            debit = debit.checked_add(u128::from(p.amount)).and_then(|d| d.checked_add(u128::from(p.fee))).ok_or_else(overflow)?;
        }
        for t in &block.body.term_items {
            debit = debit.checked_add(item_fee(t)).ok_or_else(overflow)?;
        }
        if debit > 0 {
            self.debits.push((height, debit));
        }
        self.weights.push(facts.weight);
        self.last_hash.copy_from_slice(block.header.hash_for_network(self.network).as_slice());
        Ok(totals)
    }

    /// The state to resume from: write [`AnchorSnapshot::to_text`] and keep its sha256.
    pub fn anchor_snapshot(&self) -> AnchorSnapshot {
        AnchorSnapshot {
            network: self.network,
            fold: self.fold.snapshot(),
            weights: self.weights.clone(),
            last_hash: self.last_hash,
            city_sums: self.city_sums.clone(),
            debits: self.debits.clone(),
        }
    }

    /// The figures at the tip: the pool total, every city's counter and the Foundation's balance and outflow.
    pub fn report(&self) -> Result<SupplyReport, AuditError> {
        let tip = self.fold.next_height - 1;
        let bpe = self.fold.blocks_per_epoch;
        let (spill, balance) = re_add_foundation_with_payments(tip, bpe, &self.debits)?;
        let mut sums = self.city_sums.clone();
        for (city, amount) in spill {
            let slot = sums.entry(city).or_insert(0);
            *slot = phase1_math::add_demurrage(*slot, amount).ok_or(CityError::CounterOverflow { city })?;
        }
        let roster = crate::chain_storage::city_counters::ROSTER_LEN;
        if let Some(max) = sums.keys().next_back() {
            if *max as usize >= roster + MAX_ADDED_CITIES {
                return Err(not_the_chain(format!(
                    "a payment credits city {max}, beyond the roster ({roster}) and any plausible number of added cities ({MAX_ADDED_CITIES}): the report will not allocate that many rows"
                )));
            }
        }
        let len = sums.keys().next_back().map_or(0, |m| *m as usize + 1).max(roster);
        let mut cities = vec![0u128; len];
        for (c, v) in sums {
            cities[c as usize] = v;
        }
        let snap = self.fold.snapshot();
        let totals = PoolTotals {
            height: tip,
            generated: snap.generated,
            pool: snap.pool,
            in_tree: phase1_math::note_pool::in_tree(snap.pool, snap.immature).ok_or(AuditError::PoolUnderflow { height: tip })?,
        };
        let foundation_outflow = self.debits.iter().try_fold(0u128, |a, (_, d)| a.checked_add(*d)).ok_or_else(|| not_the_chain("the Foundation's outflow overflows a u128"))?;
        let city_mints_checked = self.mints.is_some();
        Ok(SupplyReport { anchor: self.anchor.clone(), totals, tip_hash: self.last_hash, foundation_balance: balance, foundation_outflow, cities, city_mints_checked })
    }
}

/// Reads heights from `from` while a block file exists in `dir` and folds each; the block directory reader of both tools. Returns how many were folded.
/// A pruned record or a gap is a named error ([`AuditError::BlockFile`]); a block that does not chain is [`AuditError::NotTheChain`].
pub fn fold_block_dir(audit: &mut SupplyAudit, dir: &Path) -> Result<u64, AuditError> {
    let (blocks, pruned) = heights_in(dir)?;
    let first = audit.next_height();
    if !blocks.contains(&first) {
        let why = if pruned.contains(&first) {
            "kept only as a pruned record, which holds no block weight (Story 6.4): the height cannot be totalled".to_string()
        } else {
            format!("no block file for height {first} in {}", dir.display())
        };
        return Err(AuditError::BlockFile { height: first, why });
    }
    let mut folded = 0u64;
    loop {
        let height = audit.next_height();
        if !blocks.contains(&height) {
            break;
        }
        let file = dir.join(format!("{height:020}.agcblock"));
        let bytes = std::fs::read(&file).map_err(|e| AuditError::BlockFile { height, why: format!("cannot read {}: {e}", file.display()) })?;
        let block = AgcBlock::from_bytes(&bytes).map_err(|e| not_the_chain(format!("the file for height {height} does not decode: {e}")))?;
        audit.step(&block)?;
        folded += 1;
    }
    let highest = blocks.iter().next_back().copied().unwrap_or(0);
    if highest >= audit.next_height() {
        return Err(AuditError::BlockFile {
            height: audit.next_height(),
            why: format!("the file is missing, and the directory holds one for height {highest}"),
        });
    }
    Ok(folded)
}
