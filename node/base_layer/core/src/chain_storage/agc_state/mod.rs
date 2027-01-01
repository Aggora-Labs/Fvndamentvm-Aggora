// Copyright 2026. The AggoraCoin Project
//
// Story 2.6b: **apply AGC blocks through the consensus state** — the *migrate* step of the Parallel Change (D-41).
//
// `AgcChainState` owns the four engines Stories 2.5 and 2.6 built (the note tree, the root window, the nullifier set and
// the block-width windows) and one table of per-height facts (the chain index). It applies a block through **all of them
// in one atomic write** (`atomic.rs`, `design.md` §5.2z, D-50) and rewinds them together on a reorg.
// AGC's note model is the only model on every network (the `agc_note_model` flag was removed by Story 2.6u), so `ChainModel::select` opens this state at
// start-up on every network; `agc_state_is_reachable_from_no_live_path` (tests.rs) bounds which files may name it.
//
// **How one block is applied** (cheap before expensive, I-10/D-26; every step before the last changes nothing):
//
//  0. *The byte cap* (bytes path), O(1) arithmetic over state already held, **before** anything is decoded or hashed.
//  1. *Authenticate the header*: the shape it must have above the tip (`version`, `height`, `prev_hash`), the timestamp
//     (greater than the median of the last `median_timestamp_count`, at most the future time limit below the highest of them, and at
//     most the same limit past the clock), the algorithm and
//     the nonce, the Monero seed (its age), and last **the proof of work** against the difficulty the chain's
//     own LWMA window asks of this height. Every one of these is the *same function* the legacy header validator calls,
//     reached through the `HeaderFields` seam (`blocks/header_fields.rs`): there is no second copy of a consensus check.
//  2. *Decode the body* (bytes path), then `body_root`, then the coinbase: `amount = R + fees - P` derived by the node
//     (a miner chooses only `(pk, tag_field)`, so it can neither overclaim nor burn), and the matured coinbase note of
//     block `h - M`.
//  3. *Duplicates inside the block*: one nullifier twice, or two equal output commitments (a payer's `out_*` against
//     another output or a coinbase commitment).
//  4. *Every payment* through `PaymentValidator` (Story 2.6: N-1..N-9) against the state **as of the parent**.
//  5. *Stage the writes* (the tree's leaves, then the recomputed `note_root` against the header's), and only then
//     commit **one batch across every table**. A block rejected at any step leaves every engine as it was.
//
// **What is stored per height** (the chain index, `AgcTable::Chain`): the block hash; the facts the difficulty and
// timestamp rules read back (timestamp, target and adjusted target); the cumulative emission (so a block's reward is
// O(1), not the O(height) walk `EmissionSchedule::supply_after` does); the block's coinbase `(pk, tag_field, amount)`,
// which **is** the pending-coinbase queue (block `h`'s note enters the tree at height `h + M`, and a rewind that orphans
// block `h` after `h + M` removes the matured leaf with the tree's own journal); and the Monero seed first seen at that
// height. Nothing here is pruned by default: D-18 removed Tari's pruning horizon. **Story 6.4 (D-224): a node that opts in (`set_prune_journals`, the operator's `prune_proofs`) drops the undo journals below `rewind_floor()` in the same batch as the root window's eviction (`evict_journals_below_floor`); the kept block files are the host's (`agc_block_store.rs`).**
//
// **When the state refuses to go on** (D-53): a storage failure at commit discards the staging and rebuilds every engine
// from the store (`reload`), so the live state equals the pre-block state. If that rebuild itself fails, or the staging
// lock was poisoned by a panic, the state is **poisoned**: every later `apply_*`/`rewind_to`/`reorg` returns
// `AgcStateError::Poisoned` and nothing is ever committed again. The caller restarts the node.
//
// **D-55 (the second fix round)**: a reorg is judged in full before its first delete (`validate_branch` runs the one
// implementation of the header checks, `authenticate_header_on`, for every block of the new branch, and the facts it learns are
// threaded into the apply so each proof of work is verified once); every `&self` reader refuses on a poisoned state; the four
// engines and the chain index are asserted aligned at open and after every commit (`check_aligned`, with the one stated
// exception: no widths at genesis); the store carries a format version and a store without it is refused (`FORMAT_VERSION`);
// the Monero seed is a fixed-width storage key and no block is refused for its length; and the root window evicts what left
// it, so a rewind below its retention is refused by name.
use std::collections::HashSet;

use blake2::Blake2b;
use digest::{consts::U32, Digest};

use serde::{Deserialize, Serialize};
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_transaction_components::{
    consensus::{consensus_constants::POW_BACKOFF_DISABLED, AgcCoinbaseError, ConsensusConstants},
    tari_proof_of_work::{Difficulty, PowAlgorithm, ProofOfWork},
};
use tari_utilities::epoch_time::EpochTime;

use super::{
    atomic::{AtomicStore, StagedChain},
    block_width::{BlockWidthError, BlockWidthWindows},
    awards::{AwardDigest, AwardError, AwardStore, CancelDigest, Released},
    city_counters::{CityCounters, CityError},
    city_keys::{CityKeyStoreError, CityKeys},
    foundation::{foundation_note_opening, FoundationAccount, FoundationPayment, FoundationStoreError},
    kv::{AgcTable, KvStore, StoreError},
    notes::{NoteTree, NoteTreeError, NoteTreeStorage, TREE_DEPTH},
    nullifiers::{NullifierError, NullifierSet},
    poseidon2::{Field, HasherFault, Poseidon2, Poseidon2Error},
    roots::{RootWindow, RootWindowError, ROOT_WINDOW_LEN},
};
use crate::{
    blocks::{
        agc_block::{
            derive_coinbase_note,
            max_whole_block_bytes,
            NoteDeriveError,
            item_fee,
            release_note_opening,
            AgcBlock,
            AgcBlockBody,
            AgcBlockError,
            AgcBlockHeader,
            AgcHeaderView,
            CoinbaseNote,
            CoinbaseOutput,
            NoteLeaf,
            PublicOpening,
            StageAction,
        },
        genesis_block::{aux_chain_id, get_agc_genesis_block, network_leaf as get_agc_network_leaf},
        HeaderFields,
    },
    consensus::BaseNodeConsensusManager,
    proof_of_work::{
        monero_randomx_difficulty,
        monero_rx::{verify_header_at_rules_height, MoneroPowData},
        randomx_factory::RandomXFactory,
        AdjustedTarget,
        TargetDifficultyWindow,
    },
    validation::{
        header::{
            check_blockchain_version,
            check_height,
            check_pow_data,
            check_prev_hash,
            check_seed_age,
            check_timestamp_ftl,
        },
        helpers::{
            calc_median_timestamp,
            check_achieved_difficulty,
            check_header_timestamp_greater_than_median,
            check_header_timestamp_not_far_below_highest,
            lowest_timestamp_below_highest,
        },
        payment::{AnyPayment, GatedReject, PaymentTransaction, PaymentValidator, RejectReason, TwoInputPayment, WireError},
        ValidationError,
    },
};

pub mod audit;
pub mod bad_blocks;
pub mod fork_choice;
pub mod operator;
pub mod pow_gate;
pub mod retirement;
pub mod sidecar;
pub mod supply_check;
// Story 26.10: the genesis manifest's lines for these two.
pub(crate) use fork_choice::kat_fork_choice;
pub(crate) use retirement::kat_retirement;
mod kats;
pub(crate) use kats::{kat_block_apply, kat_difficulty_window};

use pow_gate::{majority_seed, PIN_WINDOW, SeedAdmission, SeedRefusal, VerifiedHeaders, VERIFIED_HEADERS_CAPACITY};
use bad_blocks::BadBlockKey;
pub use bad_blocks::{BadBlocks, MAX_BAD_BLOCKS};
pub use fork_choice::ForkChoice;
use sidecar::{PoisonSidecar, StuckNote, StuckSidecar};

#[cfg(test)]
mod tests;

/// The only proof-of-work algorithm AGC accepts (Story 2.2): Monero RandomX, merge-mined.
const ALGO: PowAlgorithm = PowAlgorithm::RandomXM;

/// The deepest rewind or reorg this state will start (D-53 §7). **A rewind costs the depth of the branch being abandoned,
/// history already paid for once, charged again at a depth the requester chooses**: unbounded, one message could make a node
/// undo its whole chain. It is refused here, **before a single delete is staged**, and what is permitted is undone one block
/// per atomic batch (so no transaction ever holds more than one block's undo).
///
/// **Where 1,440 comes from (D-55 §2, D-810 §4, Story 1.25).** It is one day of blocks at the 60 s target (86,400 / 60; it was 720 at 120 s,
/// and D-810 §4 kept the day, Ege dissenting for 720). It *coincides* with
/// `AGC_COINBASE_MATURITY` on mainnet and **is not derived from it**: maturity is 1,440/6/2 across mainnet/testnet/localnet
/// and this is one number for all three. The budget it buys is the cost of *restoring* a rewind of this depth, which the
/// caller owns (`reorg`'s contract): at `design.md` §9's 1B-wallet sizing, 23,148 payments a block, that is 1,440 x 23,148 = 33.3M
/// UltraHonk verifications, about 54 core-hours, plus the re-download. D-53's per-block memory figure no longer bounds it
/// (a rewind is chunked, one block a batch). It is a **placeholder bound**: if the budget above is wrong the number is;
/// its policy (refuse, or resync from a founder-multisig checkpoint, I-8) is Story 2.6c's (DW-113). The test
/// `agc_state_max_rewind_depth_is_1440_and_is_what_a_state_opens_with` fails if it changes.
pub const MAX_REWIND_DEPTH: u64 = 1_440;

/// The longest new branch `reorg` will look at (D-55 §2: robustness, **not** the I-10 breach; that was ruled not to be one).
/// Chaining a branch costs one `hash_for_network` per block *before* any proof of work, and that is free to the sender, so
/// its length is bounded by bytes before the first hash: a branch longer than the deepest rewind this state permits is the
/// replacement of more history than it will ever undo. The same placeholder, with the same policy owner (DW-113).
pub const MAX_BRANCH_LEN: u64 = MAX_REWIND_DEPTH;

/// **Story 2.6j (DW-236, I-10): the most bytes of blocks one branch given as bytes may total**, whatever each block's own cap
/// allows. A branch is `MAX_BRANCH_LEN` blocks at most and each is bounded by `max_whole_block_bytes`, but that product is the 2^29 B
/// ceiling times 1,440: a peer must not be able to make a node hold or decode gigabytes it chose. This is a LOCAL policy bound
/// (nothing consensus reads it; it freezes nothing) and, like `MAX_REWIND_DEPTH`, a placeholder: a branch a node cannot take in
/// one call is taken in pieces by the caller (an extension is applied block by block and never meets this). 1 GiB.
pub const MAX_BRANCH_BYTES: u128 = 1 << 30;

/// How many heights the root window retains: the window itself plus the deepest permitted rewind (D-55). A rewind to
/// `target` needs the window `[target - (ROOT_WINDOW_LEN - 1), target]` exactly as it was, so the window's eviction horizon is this far back.
const ROOT_RETENTION: u64 = ROOT_WINDOW_LEN + MAX_REWIND_DEPTH;

/// The on-disk format of the chain index and the tables beside it, **written at the first open of a store and checked at
/// every later one** (D-55). Version 1 is the format with the root index and its undo records, the chunked rewind and the
/// hashed seed keys. A store from before this key (any D-53-era store, which has height keys and **no** root-index
/// entries) opens as no format at all and is refused: it would otherwise open, refuse every in-window root, and die later
/// on a rollback. *"Won't start" is always preferred to "silently wrong".* Bump it when a table's layout changes.
/// Version 2 (Story 2.7) adds the three city tables (roster, counters, their journal): a version-1 store has a chain and no
/// roster, and is refused by version rather than opening with every counter missing.
/// Version 3 (Story 5.1a) adds the city key table: a version-2 store has a chain and no keys, and is refused by version rather
/// than opening with no city able to authorise an award.
/// Version 5 (Story 5.2) adds the award table: a version-4 store has a chain and no award journal, and is refused by version
/// rather than opening with an award table that is not at the chain's height.
/// Version 4 (Story 5.5) widens each city row from `demurrage_in` alone to the whole account (outflow, the WIPF pair and the
/// cap's three fields): a version-3 store has 16-byte rows, and is refused by version rather than misread.
/// Version 6 (Story 2.6c, DW-125) adds the nullifier count beside the nullifier set's tip, and the durable poison marker may
/// appear in the chain index: a version-5 store has a chain and no count, and is refused by version.
/// Version 7 (Story 8.3) adds the Foundation account table: a version-6 store has a chain and no Foundation account, and is refused
/// by version rather than opening with no signer set and no balance row.
/// Version 8 (Story 5.4) widens each city row by the `minted` counter (101 -> 117 bytes, the epoch flag moves to byte 112): a
/// version-7 store has 101-byte rows and before-images, and is refused by version rather than dying on its first city read.
/// Version 9 (Story 9.1) changes the award table: each undo-journal entry carries its key's length (an award row, 33 bytes, or
/// an index entry, 41), two per-city index families (`0x02` live, `0x03` settled) sit beside the rows, and a pruned row is a
/// 32-byte tombstone of `C`. A version-8 store's journal records decode as corrupt and its awards have no index entries (so
/// they would never be pruned), and it is refused by version rather than misread on its first rewind.
/// Version 10 (Story 9.2, D-131) widens the chain index's records: each `ChainRecord` carries its block's first leaf index, its leaf count
/// and the openings of its Foundation and release notes, and each `CoinbaseRecord` its note's commitment, so the wallet-facing public-note
/// read needs no hashing and no walk of the chain. A version-9 store's records decode as corrupt; it is refused by version.
/// Version 11 (Story 4.4, D-202) widens each `ChainRecord` by `accumulated_difficulty`, the checkpoint retirement rule's `A(h)`: a
/// version-10 store's records decode as corrupt, and it is refused by version rather than misread.
/// Version 12 (Story 6.4, D-224) adds the journal-eviction cursor (`META_JOURNALS_EVICTED`, a chain-index meta key) and, with it, the
/// possibility that a store has NO undo journal below its rewind floor (a node that prunes: `set_prune_journals`). A version-11 binary would
/// open such a store, find a journal missing and call it a corrupt store; a version-12 store is refused by it, by version.
/// Version 13 (Story 1.24, D-809 item 7) widens each roster record by the city's own frozen `agc_per_year` (13 -> 21 bytes): the amount is
/// no longer a function of the zone (the 9 % country cap), so the record carries it. A version-12 store's roster decodes as malformed (or,
/// worse, as the wrong cities), and it is refused by version rather than misread.
/// Version 14 (Story 14.8a, D-813) widens each `ChainRecord` by `two_input_spent`, the running count of two-input payments: a two-input payment
/// spends TWO nullifiers and appends two leaves, so the alignment identity (`check_aligned`) needs it. A version-13 store's records decode as
/// corrupt, and it is refused by version rather than misread.
/// Version 15 (Story 17.12, D-829 A1) keys the award table by `(city, C)`: an award row is `0x00 || city || C` (37 bytes, was 33), a tombstone index
/// entry gains the city (41 bytes) and a `C` index (`0x06 || C || city`) sits beside the rows. A version-14 store's rows sit under the old keys and
/// its award identities were computed by the old hashes; it is refused by version, never reinterpreted (no MainNet or TestNet award exists).
/// Version 16 (Story 19.5, DW-1134) records every block's RandomX key in its `ChainRecord` (`seed`, and `seed_first_seen` becomes a flag),
/// so the pin window rebuilt after a restart or a rewind is the live one. A version-15 store's records decode as corrupt; it is refused by version.
pub const FORMAT_VERSION: u32 = 16;

/// A 1-byte key into the chain index: the tip height. Every height key is 8 bytes and every seed key 33, so it cannot
/// collide with either.
const META_TIP: [u8; 1] = [0xFF];
/// A 1-byte key: the format version (`FORMAT_VERSION`, 4 bytes big-endian). Distinct from the tip's key by value, from every
/// height key (8 bytes) and every seed key (33) by length.
const META_FORMAT: [u8; 1] = [0xFE];
/// A 1-byte key: **the durable poison marker** (DW-127, D-63 §3). Present means the state was poisoned and no human has repaired
/// it: the store refuses to open (`AgcStateError::DurablyPoisoned`) until `repair_rewind` clears it, and nothing else ever
/// does. Distinct from the other meta keys by value and from every height and seed key by length.
const META_POISON: [u8; 1] = [0xFD];
/// A 1-byte key: **the journal-eviction cursor** (Story 6.4): the highest height whose undo journals (the note tree's, the nullifiers'
/// by-height record, the city counters') this node has dropped, 8 bytes big-endian. Absent: none. Written in the same atomic batch as the
/// drops, and read back every block (one point read), so a restart or a `reload` resumes exactly where the batch left off.
const META_JOURNALS_EVICTED: [u8; 1] = [0xFC];
/// The most heights whose journals one block's batch may drop (Story 6.4; I-10: a number this node chose). A chain that has pruned from the
/// start drops exactly one a block, except at the root window's FIRST eviction, when the floor jumps from 0 to `ROOT_WINDOW_LEN` at once
/// (which is why this is at least that); the rest of the allowance is the catch-up of a chain that began pruning late, which therefore
/// converges without a block ever carrying more than this.
/// Story 1.25: 256 (it was 128) because the root window grew to 200 blocks at 60 s.
const MAX_JOURNAL_EVICTIONS_PER_BLOCK: u64 = 256;
const _: () = assert!(MAX_JOURNAL_EVICTIONS_PER_BLOCK >= ROOT_WINDOW_LEN, "the floor's first jump must clear in one block");
/// The prefix of a Monero-seed key (`0x02 ‖ blake2b-256(domain ‖ seed)`, 33 bytes): the height the seed was first seen at.
const SEED_PREFIX: u8 = 0x02;

/// What checks one payment against the state as of the parent. **The production implementation is
/// `PaymentValidator`**, Story 2.6's N-1..N-9 in their cheap-before-expensive order; the trait is the seam a test uses to
/// drive the state machine (maturity, reorg, crash, determinism) without a proof per payment. It never copies a rule:
/// `AgcChainState` calls it for every payment and decides nothing about a payment itself.
pub trait PaymentCheck {
    /// Told the epoch length of the network this check serves (Story 8.7a), when `AgcChainState` opens and before every `AgcMempool` check. A check that never
    /// reads an epoch (a test double) ignores it; `PaymentValidator` stores it for the N-2 check. REQUIRED, with no default, so an
    /// implementor cannot forget it.
    fn set_blocks_per_epoch(&mut self, blocks_per_epoch: u64);

    fn check(
        &mut self,
        tx: &PaymentTransaction,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason>;

    /// [`PaymentCheck::check`] with `gate` asked **after the cheap checks and before the first expensive one** (JR-9: the junk-
    /// proof defence floor). The default has no cheap/expensive split to put a gate in, so it asks the gate first: a check that
    /// cannot say where its expensive part begins is treated as all expensive. `PaymentValidator` overrides it with the real
    /// split.
    fn check_gated(
        &mut self,
        tx: &PaymentTransaction,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
        gate: &mut dyn FnMut() -> bool,
    ) -> Result<(), GatedReject> {
        if !gate() {
            return Err(GatedReject::GateDenied);
        }
        self.check(tx, height, roots, nullifiers).map_err(GatedReject::Rejected)
    }

    /// **Story 14.8a: checks one TWO-input payment** (the sixth list) against the state as of the parent. REQUIRED, with no default: an implementor
    /// cannot forget the second list (`PaymentValidator::validate_two_input` in production, under the two-input key).
    fn check_two_input(
        &mut self,
        tx: &TwoInputPayment,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason>;

    /// [`PaymentCheck::check_two_input`] with the junk-defence gate between its cheap and expensive halves; the default asks the gate first (as
    /// [`PaymentCheck::check_gated`] does), and `PaymentValidator` overrides it with the real split.
    fn check_two_input_gated(
        &mut self,
        tx: &TwoInputPayment,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
        gate: &mut dyn FnMut() -> bool,
    ) -> Result<(), GatedReject> {
        if !gate() {
            return Err(GatedReject::GateDenied);
        }
        self.check_two_input(tx, height, roots, nullifiers).map_err(GatedReject::Rejected)
    }

    /// **Story 14.12: every payment of a block** against the state as of the parent: the one-input list, then the two-input list, the FIRST failing position in list
    /// order being the error. The default is exactly the two sequential loops; `PaymentValidator` overrides it to check the proofs the memory does not know in
    /// parallel, with the same verdict, list and index.
    fn check_block_payments(
        &mut self,
        payments: &[PaymentTransaction],
        two_input: &[TwoInputPayment],
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), AgcStateError> {
        for (index, tx) in payments.iter().enumerate() {
            self.check(tx, height, roots, nullifiers).map_err(|reason| AgcStateError::Payment { index, reason })?;
        }
        for (index, tx) in two_input.iter().enumerate() {
            self.check_two_input(tx, height, roots, nullifiers).map_err(|reason| AgcStateError::TwoInputPayment { index, reason })?;
        }
        Ok(())
    }

    /// Story 14.8a: [`PaymentCheck::check`] or [`PaymentCheck::check_two_input`] by the payment's shape (what the pool's submission paths call).
    fn check_any(&mut self, tx: &AnyPayment, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        match tx {
            AnyPayment::One(tx) => self.check(tx, height, roots, nullifiers),
            AnyPayment::Two(tx) => self.check_two_input(tx, height, roots, nullifiers),
        }
    }

    /// Story 14.8a: [`PaymentCheck::check_gated`] or [`PaymentCheck::check_two_input_gated`] by the payment's shape.
    fn check_any_gated(
        &mut self,
        tx: &AnyPayment,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
        gate: &mut dyn FnMut() -> bool,
    ) -> Result<(), GatedReject> {
        match tx {
            AnyPayment::One(tx) => self.check_gated(tx, height, roots, nullifiers, gate),
            AnyPayment::Two(tx) => self.check_two_input_gated(tx, height, roots, nullifiers, gate),
        }
    }
}

impl PaymentCheck for PaymentValidator {
    fn set_blocks_per_epoch(&mut self, blocks_per_epoch: u64) {
        PaymentValidator::set_blocks_per_epoch(self, blocks_per_epoch);
    }

    fn check_gated(
        &mut self,
        tx: &PaymentTransaction,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
        gate: &mut dyn FnMut() -> bool,
    ) -> Result<(), GatedReject> {
        self.validate_gated(tx, height, roots, nullifiers, gate)
    }

    fn check(
        &mut self,
        tx: &PaymentTransaction,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason> {
        self.validate(tx, height, roots, nullifiers)
    }

    fn check_two_input(&mut self, tx: &TwoInputPayment, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        self.validate_two_input(tx, height, roots, nullifiers)
    }

    fn check_two_input_gated(
        &mut self,
        tx: &TwoInputPayment,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
        gate: &mut dyn FnMut() -> bool,
    ) -> Result<(), GatedReject> {
        self.validate_two_input_gated(tx, height, roots, nullifiers, gate)
    }

    fn check_block_payments(
        &mut self,
        payments: &[PaymentTransaction],
        two_input: &[TwoInputPayment],
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), AgcStateError> {
        self.validate_block(payments, two_input, height, roots, nullifiers).map_err(|(position, reason)| {
            if position < payments.len() {
                AgcStateError::Payment { index: position, reason }
            } else {
                AgcStateError::TwoInputPayment { index: position - payments.len(), reason }
            }
        })
    }
}

#[cfg(test)]
thread_local! {
    /// **Tests only (Story 17.18):** how many headers the header-only path (`authenticate_branch_headers`, the host gate's) authenticated on
    /// this thread, proof of work included: the gate's test counts them to show that an over-cap block costs none.
    static HEADER_AUTHENTICATIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Tests only: headers authenticated by the header-only path on this thread so far.
#[cfg(test)]
pub(crate) fn header_authentications() -> u64 {
    HEADER_AUTHENTICATIONS.with(|c| c.get())
}

/// Everything that can refuse a block or break the state, each a distinct, named reason.
#[derive(Debug, thiserror::Error)]
pub enum AgcStateError {
    #[error("storage: {0}")]
    Store(#[from] StoreError),
    #[error("note tree: {0}")]
    NoteTree(#[from] NoteTreeError),
    #[error("root window: {0}")]
    Roots(#[from] RootWindowError),
    #[error("nullifier set: {0}")]
    Nullifiers(#[from] NullifierError),
    #[error("block widths: {0}")]
    Widths(#[from] BlockWidthError),
    #[error("city counters: {0}")]
    Cities(#[from] CityError),
    #[error(transparent)]
    CityKeys(#[from] CityKeyStoreError),
    #[error("awards: {0}")]
    Awards(#[from] AwardError),
    #[error("foundation: {0}")]
    Foundation(#[from] FoundationStoreError),
    /// **Story 2.18 (D-127 §3.2, the founder's go D-124): a Mechanism 3 item the block carries was refused, and that is the BLOCK's
    /// fault** (a bad signature, a duplicate `C`, an award over the cap or R-14, a fee the city cannot pay, a stage action whose
    /// link or checkpoint is wrong, and since Story 9.1 a block one over a D-130 limit). Judged in a pre-stage pass over scratch rows, before anything is staged, so it goes on the bad-block
    /// list like any verdict on a block and never forces a `recover()`. `kind` is `award`, `stage action` or `cancellation` (`index`
    /// is its list position), `items` for the Mechanism 3 byte budget (`index` 0), or `credit` / `fees` for a sum over the block that overflows a u128 (`index` 0).
    #[error("{kind} {index} was refused: {reason}")]
    Item { kind: &'static str, index: usize, reason: &'static str },
    #[error("block: {0}")]
    Block(#[from] AgcBlockError),
    #[error("header: {0}")]
    Header(#[from] ValidationError),
    #[error("hashing: {0}")]
    Hash(#[from] Poseidon2Error),
    /// A payment the validator refused, by its index in the body and its named reason.
    #[error("payment {index} rejected: {reason:?}")]
    Payment { index: usize, reason: RejectReason },
    /// Story 14.8a: a TWO-input payment (the sixth list) refused, by its index in that list and its named reason (a tuple's refusal names the tuple).
    #[error("two-input payment {index} rejected: {reason:?}")]
    TwoInputPayment { index: usize, reason: RejectReason },
    #[error("the state has no genesis yet: apply it first")]
    NotInitialised,
    #[error("the genesis is already applied")]
    AlreadyInitialised,
    /// The store holds a chain whose height-0 block is not this network's AGC genesis: a store of another network (a
    /// TestNet store opened as LocalNet) or a corrupt one. Refused at open, before anything is read from it.
    #[error("the store's genesis is not the AGC genesis of {network:?}: it holds {found}, this network's is {expected}")]
    GenesisMismatch { network: Network, expected: String, found: String },
    #[error("a block at height {got} cannot follow the tip at {tip}")]
    WrongHeight { tip: u64, got: u64 },
    #[error("the block's {bytes} bytes are above the cap of {max} for this height (max_block_bytes(M) on the fee weight, the ceiling on the whole)")]
    OverTheByteCap { bytes: u128, max: u128 },
    #[error("the block's canonical length is {decoded} bytes but it arrived as {bytes}: one weight per block")]
    WeightMismatch { decoded: u128, bytes: u128 },
    /// Story 14.8a (I-11): `index` counts the block's nullifiers in EFFECT order across both lists: the one-input payments' (0..n), then each two-input
    /// payment's a and b (n + 2j, n + 2j + 1).
    #[error("nullifier {index} of this block is already spent earlier in this block")]
    DuplicateNullifierInBlock { index: usize },
    #[error("two outputs of this block carry one commitment (leaf {first} and leaf {second} of its appends)")]
    DuplicateOutputCommitment { first: usize, second: usize },
    #[error("the fees {fees} do not cover the width penalty {penalty} (D-34): the block cannot pay its own coinbase")]
    FeesBelowWidthPenalty { fees: u128, penalty: u128 },
    /// The root the tree committed is not the root the header was bound to. The most consensus-critical equality of an
    /// apply: it is a real error in every build, not a `debug_assert`.
    #[error("the header's note_root does not match the root the tree committed: committed {recomputed:02x?}, claimed {claimed:02x?}")]
    NoteRootMismatch { recomputed: Field, claimed: Field },
    #[error("cannot rewind to {target}: the tip is at {tip}")]
    CannotRewindForward { target: u64, tip: u64 },
    #[error("a rewind of {depth} blocks is deeper than MAX_REWIND_DEPTH ({max}): refused before anything was staged")]
    RewindTooDeep { depth: u64, max: u64 },
    #[error("the fork point {fork} is above the tip {tip}")]
    ForkAboveTip { fork: u64, tip: u64 },
    #[error("a reorg needs a new branch: it was empty")]
    EmptyBranch,
    #[error("block {index} of the new branch does not chain from the fork point (height or prev_hash)")]
    BranchDoesNotChain { index: usize },
    #[error("the new branch is {len} blocks, longer than MAX_BRANCH_LEN ({max}): refused before any of it was hashed")]
    BranchTooLong { len: u64, max: u64 },
    #[error("rewinding to {target} would need root-window history already evicted: the lowest rewind target is {floor}")]
    RewindBelowRetention { target: u64, floor: u64 },
    /// The store's format is not the one this code writes (`FORMAT_VERSION`): `None` is a store from before the key existed.
    #[error("the store's format version is {found:?} and this node writes {expected}: refused, never opened as the wrong format")]
    FormatMismatch { found: Option<u32>, expected: u32 },
    /// The four engines and the chain index are not at one height: the invariant this whole story is about.
    #[error("the engines are not aligned: {0}")]
    NotAligned(String),
    #[error("the chain index has no record for height {0}: a bug or a corrupt store")]
    MissingRecord(u64),
    #[error("the chain index is corrupt: {0}")]
    CorruptRecord(String),
    /// A failed rebuild or a poisoned staging lock: this state will never commit again. Restart the node.
    #[error("this chain state is poisoned and refuses everything: {0}")]
    Poisoned(String),
    #[error("{0}")]
    Unsupported(String),
    /// DW-112: this node refused this block before, with its proof of work valid, and does not pay for its payments twice.
    /// Raised at the top of the header check, before the proof of work, the body or a single payment.
    #[error("block {} was refused by this node before: not judged again", hex::encode(.hash))]
    BadBlock { hash: [u8; 32] },
    /// D-34: no coinbase amount exists for the block (the width penalty's bound or its zero median; the fees below the
    /// penalty is [`AgcStateError::FeesBelowWidthPenalty`]).
    #[error("coinbase: {0}")]
    Coinbase(AgcCoinbaseError),
    /// DW-114: the old branch handed to `reorg_or_restore` is not the chain's own blocks above the fork point, so a restore
    /// could not put the chain back. Refused before anything was written.
    #[error("the old branch handed over does not match the chain above the fork point {fork} (block {index})")]
    OldBranchMismatch { fork: u64, index: usize },
    /// DW-114: a reorg was refused after it had rewound, and putting the old branch back failed too. The chain is at a valid
    /// state, but at neither branch's tip, and the state is poisoned: the node must be restarted (and resynced if it cannot
    /// reach the old tip).
    #[error("the reorg was refused ({cause}) and the old branch could not be restored ({restore}): this state is poisoned")]
    RestoreFailed { cause: String, restore: String },
    /// DW-124 (D-63 §1): fork choice. The branch does not carry strictly more accumulated work than the chain it would replace,
    /// by the consensus manager's `ChainStrengthComparer` (the same answer `swap_to_highest_pow_chain` gives). Refused before
    /// anything was written.
    #[error("the branch is not stronger than the chain it would replace (work above the fork: replaced {replaced}, replacing {replacing})")]
    NotHeavier { replaced: u128, replacing: u128 },
    /// **Story 12.3 (`map-consensus.md` §0 #5): the branch's first block IS this chain's block at `fork + 1`**, so the stated fork point
    /// is not where the chains part: the branch repeats our own history. Refused by one hash comparison, before any proof of work is
    /// measured and before any rewind. Nothing was written.
    #[error("the branch's first block is this chain's own block at height {height}: it repeats our history and is no fork from {fork}")]
    IdenticalPrefix { fork: u64, height: u64 },
    /// Story 4.3 (D-200): a founder checkpoint the node follows would be unwound by this reorg, and its branch passes the work-parity
    /// guard (>= 50% of the heaviest known branch's work since the fork), so the reorg is refused whatever its accumulated work. A
    /// refusal of a branch as such: nothing was written. One predicate, independent of the depth cap and of the comparer.
    /// "The heaviest known branch" is the candidate branch: the engine holds no side branches, and a candidate lighter than the
    /// followed chain is honoured against either way. Because the predicate runs before the comparer, a branch that is lighter AND
    /// would unwind a checkpoint reports this, not `NotHeavier`.
    #[error("the reorg would unwind the founder checkpoint at height {height} (block {hash}): refused")]
    CheckpointRefused { height: u64, hash: FixedHash },
    /// DW-124: the fork choice handed to `reorg` was made for another tip, another fork point or other headers than the reorg it
    /// was handed. Refused before anything was written.
    #[error("the fork choice was made for another reorg than this one (tip, fork point or branch differ)")]
    StaleForkChoice,
    /// DW-127 (D-63 §3): the store carries the durable poison marker. **The node does not start over it**; an operator names a
    /// height and `repair_rewind` rewinds to it and clears the marker. A checkpoint cannot repair it (D-42 forbids, it does not
    /// re-point; D-62 §2).
    #[error(
        "this store was POISONED and has not been repaired: {reason}. The node will not start over it. An operator must run \
         the repair command naming a height to rewind to (`agc_node --repair-agc-state <HEIGHT>` prints what it would discard; \
         add `--confirm-repair <HEIGHT>` to do it); a founder checkpoint cannot repair it (D-42)"
    )]
    DurablyPoisoned { reason: String },
    /// DW-127: the repair command was refused before it wrote anything (`why` says what the named height must satisfy).
    #[error("the repair was refused: {0}")]
    RepairRefused(String),
    /// The repair rewound the store and then found a table that no block header commits to in a state the chain cannot be in.
    #[error("the repair found damaged data and left the store poisoned: {0}")]
    RepairFoundDamage(String),
    /// Story 12.2 (`map-mergemining.md` O-1): the header carries a RandomX seed this chain has never seen, and the sender's new-seed
    /// budget (or the node's in-flight bound) does not admit a VM build for it **now**. ⛔ **Retry later: NOT a verdict on the block** (an
    /// honest seed rotation brings one, so a refusal here must neither ban the sender nor put the block on the bad-block list, and
    /// Story 12.4 must not ban on it alone). The proof of work was not judged.
    #[error("the header's RandomX seed is new to this chain and its VM is not admitted now ({reason}): try again later")]
    SeedNotAdmitted { reason: &'static str },
    /// Story 9.2 (I-10): a public-note read wider than [`MAX_PUBLIC_NOTE_RANGE`] blocks. Its own reason, checked before the range is
    /// clamped to the chain.
    #[error("the range is {requested} blocks, over the {max} a single public-note read may span (I-10): ask again in pieces")]
    PublicNotesRange { requested: u64, max: u64 },
    /// ⭐ **Story 18.15 (D-828): the supply check found a difference** between what the state recorded for a block and what the block and its parent's
    /// recorded figures derive. A NODE STOP, never a verdict on the block (the block may be honest and the state wrong): it is the machine's fault and
    /// never reaches the bad-block list. `quantity` names what differs (`reward`, `coinbase`, `public notes`, `city counter`); `city` is set for a counter.
    #[error("supply check: at height {height} the {quantity}{} is {recorded} in the state and {re_derived} from the block", city.map(|c| format!(" of city {c}")).unwrap_or_default())]
    SupplyDifference { height: u64, quantity: &'static str, city: Option<u32>, re_derived: u128, recorded: u128 },
    /// Story 18.15: a build with the `supply-check` feature was pointed at a network that does not honour it (MainNet).
    #[error("this build carries the `supply-check` feature, which is honoured on LocalNet and TestNet alone; {0} refuses it")]
    SupplyCheckOffNetwork(String),
}

/// What an [`AgcStateError`] variant *is*, for every variant (DW-129, D-63 §4). `disposition` is an exhaustive `match` with no
/// wildcard, so **adding a variant does not compile until its author has said which of these it is**, and
/// `agc_state_the_rejection_set_is_pinned` then fails by name until the pinned table is updated too. ⛔ **A variant that can
/// refuse a block or a rewind is a reorg semantic (Ask First #1; D-55 §4): that failure is the parking trigger.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    /// A verdict on the block's own content (it would be refused again at the same cost, DW-112).
    RefusesBlock,
    /// A refusal of a rewind or a reorg as such: its depth, its fork point, its branch, its strength.
    RefusesRewindOrReorg,
    /// A refusal that is a verdict on the caller's request (the wrong height, an uninitialised state, a repair request).
    RefusesCaller,
    /// The machine's own fault: storage, hashing, a failed invariant, a poisoned state. Never a verdict on a block.
    MachineFault,
}

impl AgcStateError {
    /// See [`Disposition`]. Exhaustive on purpose.
    pub fn disposition(&self) -> Disposition {
        use AgcStateError::*;
        match self {
            // ⭐ Story 8.7d (D-206): a Foundation payment now rides in the block's body, so a refusal of one by the account's rules (its
            // form, the 1 AGC floor, the per-block count, the sequence, a signature, the balance) is a verdict on the BLOCK, exactly as
            // a refused Mechanism 3 item is (Story 2.18's precedent): it is a function of the block and the state its parent names.
            // The account's OWN failures (storage, a hash that could not be computed, an overflowed counter) stay the machine's.
            Foundation(e) if e.is_a_verdict_on_a_block() => Disposition::RefusesBlock,
            Store(_) | NoteTree(_) | Roots(_) | Nullifiers(_) | Widths(_) | Cities(_) | CityKeys(_) | Awards(_) | Foundation(_) |
            GenesisMismatch { .. } | FormatMismatch { .. } | NotAligned(_) | MissingRecord(_) | CorruptRecord(_) |
            Poisoned(_) | RestoreFailed { .. } | DurablyPoisoned { .. } | RepairFoundDamage(_) | SupplyDifference { .. } | SupplyCheckOffNetwork(_) => Disposition::MachineFault,
            // Story 14.3: a refused non-canonical input is the BLOCK's (or item's) fault, the same answer `From<HasherFault>` gives: it is
            // the hasher's only error now, and no honest block carries one. (It was a machine fault while a dead `bb` shared the variant.)
            Hash(Poseidon2Error::NonCanonical { .. }) |
            Block(_) | Header(_) | Item { .. } | Payment { .. } | TwoInputPayment { .. } | DuplicateNullifierInBlock { .. } | DuplicateOutputCommitment { .. } |
            FeesBelowWidthPenalty { .. } | NoteRootMismatch { .. } | OverTheByteCap { .. } | WeightMismatch { .. } |
            Coinbase(_) | BadBlock { .. } => Disposition::RefusesBlock,
            CannotRewindForward { .. } | RewindTooDeep { .. } | ForkAboveTip { .. } | EmptyBranch |
            BranchDoesNotChain { .. } | BranchTooLong { .. } | RewindBelowRetention { .. } | NotHeavier { .. } | IdenticalPrefix { .. } |
            CheckpointRefused { .. } | StaleForkChoice | OldBranchMismatch { .. } => Disposition::RefusesRewindOrReorg,
            NotInitialised | AlreadyInitialised | WrongHeight { .. } | Unsupported(_) | RepairRefused(_) | PublicNotesRange { .. } |
            SeedNotAdmitted { .. } => {
                Disposition::RefusesCaller
            },
        }
    }
}

impl AgcStateError {
    /// Story 12.2: whether a driver's error is the engine declining to build a RandomX VM for a seed it has never seen, yet: a budget,
    /// not a verdict (retry later, never a ban, never listed). The ONE definition the sync and the push handler both ask.
    pub fn is_seed_not_admitted_in(e: &super::chain_model_driver::DriverError) -> bool {
        e.model_error()
            .and_then(|m| m.downcast_ref::<AgcStateError>())
            .is_some_and(|s| matches!(s, AgcStateError::SeedNotAdmitted { .. }))
    }

    /// **Story 12.4:** whether a driver's error is a header whose **proof of work failed** (the work is below the target, or the Monero
    /// merge-mining data is not a valid proof): the ONE ban class a pushed block can earn. ⛔ Not a timestamp, a seed's age or a height: those
    /// are classes where honest nodes can disagree, and the machine's own failures (a RandomX factory error, a hashing failure) are not the
    /// sender's.
    pub fn is_bad_proof_of_work_in(e: &super::chain_model_driver::DriverError) -> bool {
        e.model_error().and_then(|m| m.downcast_ref::<AgcStateError>()).is_some_and(Self::is_bad_proof_of_work)
    }

    /// [`is_bad_proof_of_work_in`](Self::is_bad_proof_of_work_in) on the engine's own error (Story 12.18: the host gate asks it before the driver wraps anything).
    pub fn is_bad_proof_of_work(&self) -> bool {
        use crate::proof_of_work::monero_rx::MergeMineError;
        use tari_node_components::blocks::BlockHeaderValidationError;
        match self {
            AgcStateError::Header(ValidationError::ProofOfWorkError(_)) |
            AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::ProofOfWorkError(_))) => true,
            // A WHITELIST of the variants that prove the Monero data is not a valid proof. A local failure (a RandomX VM or factory error,
            // hashing, serializing, difficulty maths) is this node's and never bans.
            AgcStateError::Header(ValidationError::MergeMineError(m)) => matches!(
                m,
                MergeMineError::SerializedPowDataDoesNotMatch(_) |
                    MergeMineError::DeserializeError(_) |
                    MergeMineError::ValidationError(_) |
                    MergeMineError::InvalidMerkleRoot |
                    MergeMineError::CoinbasePrefixTooLarge { .. } |
                    MergeMineError::NonCanonicalCoinbasePrefix(_) |
                    MergeMineError::HexError(_)
            ),
            _ => false,
        }
    }

    /// **Story 12.4:** whether a driver's error is a refusal that depends on the clock (a header's timestamp, the future time limit): a
    /// class where honest nodes with different clocks disagree, so never a ban.
    pub fn is_clock_dependent_in(e: &super::chain_model_driver::DriverError) -> bool {
        use tari_node_components::blocks::BlockHeaderValidationError;
        e.model_error().and_then(|m| m.downcast_ref::<AgcStateError>()).is_some_and(|s| {
            matches!(
                s,
                AgcStateError::Header(ValidationError::BlockHeaderError(
                    BlockHeaderValidationError::InvalidTimestamp(_) | BlockHeaderValidationError::InvalidTimestampFutureTimeLimit
                ))
            )
        })
    }

    /// `true` if this refusal is a verdict on **the block**: its content, judged against the one state its `prev_hash`
    /// names, so repeating it would reach the same verdict at the same cost (DW-112). `false` for everything that is this
    /// machine's fault (storage, hashing, a poisoned state, a verifier that was unavailable) or a verdict on something other
    /// than the block (the caller's height, an uninitialised state): those must never put a valid block on the list.
    pub fn is_the_blocks_fault(&self) -> bool {
        match self {
            // Story 14.8: the wire encoding needs no key any more (there is no `log_n` to read from a vk), so a `WireError` is always a property of the
            // payment's own bytes and is the block's fault. A verifier fault is `RejectReason::VerifierUnavailable`, matched below and never listed.
            // Story 13.8 (D-222): a payment in the reserved byte-0 range is refused, and never remembered as a verdict on the block.
            AgcStateError::Block(AgcBlockError::Payment { source: WireError::ReservedRange { .. }, .. }) => false,
            // Story 14.8a: and the same rule on the second list (13.8's rule, the second list).
            AgcStateError::Block(AgcBlockError::TwoInputPayment { source: WireError::ReservedRange { .. }, .. }) => false,
            AgcStateError::Block(_)
            | AgcStateError::Item { .. }
            | AgcStateError::DuplicateNullifierInBlock { .. }
            | AgcStateError::DuplicateOutputCommitment { .. }
            | AgcStateError::FeesBelowWidthPenalty { .. }
            | AgcStateError::NoteRootMismatch { .. }
            | AgcStateError::WeightMismatch { .. }
            | AgcStateError::OverTheByteCap { .. } => true,
            // D-82: only the amount's overflow is a verdict on the block (a miner's reward/fees cannot make one). A zero median
            // or a penalty above its bound is documented as a *caller* bug, "never a miner's choice", so a bug in this node
            // must never put a valid block on the list.
            AgcStateError::Coinbase(AgcCoinbaseError::AmountOverflow { .. }) => true,
            AgcStateError::Coinbase(_) => false,
            // Story 14.3: as `disposition`.
            AgcStateError::Hash(Poseidon2Error::NonCanonical { .. }) => true,
            // Story 8.7d (D-206): a Foundation payment the account's rules refuse is the block's fault (see `disposition`).
            AgcStateError::Foundation(e) => e.is_a_verdict_on_a_block(),
            AgcStateError::Payment { reason, .. } | AgcStateError::TwoInputPayment { reason, .. } => {
                !matches!(reason, RejectReason::Internal(_) | RejectReason::VerifierUnavailable(_))
            },
            _ => false,
        }
    }
}

impl AgcStateError {
    /// Story 2.6g: `true` if this error is **this node's** failure rather than a refusal of what its caller sent, so a server
    /// answers it `internal`, never `invalid_argument`. Derived from the exhaustive [`Self::disposition`], so a new variant is
    /// classified where its author already had to classify it, never silently defaulted to "the caller's fault":
    /// - every `MachineFault` (including the storage failures a subsystem wraps: `NoteTree`, `Roots`, `Nullifiers`, `Widths`,
    ///   `Cities`, `CityKeys`, `Awards`, `Foundation`);
    /// - every `RefusesCaller` except `WrongHeight` (a stale template is the caller's);
    /// - a `RefusesBlock` only where [`Self::is_the_blocks_fault`]'s own exceptions name this node: an unusable embedded vk, an
    ///   unavailable verifier, an internal validator error, a coinbase computation fault that is "never a miner's choice".
    ///   `Header` stays the caller's: it is a verdict on the submitted header.
    /// - never a `RefusesRewindOrReorg`.
    pub fn is_this_nodes_fault(&self) -> bool {
        match self.disposition() {
            Disposition::MachineFault => true,
            Disposition::RefusesCaller => !matches!(self, AgcStateError::WrongHeight { .. } | AgcStateError::SeedNotAdmitted { .. }),
            Disposition::RefusesRewindOrReorg => false,
            Disposition::RefusesBlock => match self {
                AgcStateError::Payment {
                    reason: RejectReason::VerifierUnavailable(_) | RejectReason::Internal(_),
                    ..
                } |
                AgcStateError::TwoInputPayment {
                    reason: RejectReason::VerifierUnavailable(_) | RejectReason::Internal(_),
                    ..
                } => true,
                AgcStateError::Coinbase(_) => !self.is_the_blocks_fault(),
                _ => false,
            },
        }
    }
}

/// One coinbase, as the chain index keeps it: all the miner chose, and the amount the node derived. Block `h`'s note is
/// re-derived from this when it matures, at height `h + M`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoinbaseRecord {
    pub pk: Field,
    pub tag_field: crate::chain_storage::notes::TagField,
    pub amount: u64,
    /// Story 9.2: the note's commitment, `H(TAG_NOTE, pk, amount, r = height, stamp)`, so the wallet-facing read serves the coinbase's
    /// opening without hashing. It is the commitment the tree appends `M` blocks later; `matured_coinbase` still re-derives it.
    pub commitment: Field,
}

/// What the chain index stores for one height.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainRecord {
    pub hash: [u8; 32],
    pub timestamp: u64,
    /// The unadjusted target difficulty this block's proof of work was measured against (what accumulates).
    pub target_difficulty: u64,
    /// The bar the proof of work actually had to clear (equal to the target while the backoff is disabled).
    pub adjusted_target: u64,
    /// Every atomic unit the block reward has minted through this block (`design.md` §2.2), so the next reward is O(1).
    pub generated_after: u128,
    /// Story 4.4 (D-202): the sum of `target_difficulty` over heights `0..=this` (the genesis block's included), maintained in O(1)
    /// per block exactly as `generated_after` is. It is `A(h)` of `launch-security.md` A.2, the one input the checkpoint
    /// retirement rule's `R_a` needs and AGC's index did not carry. Consensus state: a pure function of the headers.
    pub accumulated_difficulty: u128,
    /// This block's weight `W`, what the width windows hold for it: since Story 17.18 its **fee weight** (`AgcBlock::fee_weight`: the encoded
    /// length minus the header's), NOT the block's length on disk or on the wire, despite the field's name. For the genesis it is the
    /// implicit D-30 prefill, `MEDIAN_FLOOR_BYTES`, because that is what the windows hold at height 0: one weight per
    /// block, so the index and the windows cannot disagree (D-38).
    pub block_bytes: u64,
    pub coinbase: Option<CoinbaseRecord>,
    /// Story 19.5 (DW-1134): the Monero RandomX key this block was merge mined under; `None` for the genesis, which has none. Local policy
    /// reads it (the pinned key is the majority of the last [`PIN_WINDOW`] of these).
    pub seed: Option<Vec<u8>>,
    /// Whether this block was the chain's first use of `seed` (so a rewind forgets it from the seed index).
    pub seed_first_seen: bool,
    /// Story 9.2: the note tree's index of this block's first leaf (the tree's size before the block), so a wallet can be told where
    /// a block's leaves sit without anyone summing the chain. 0 for the genesis.
    pub first_index: u64,
    /// Story 9.2: how many leaves this block appended (the matured coinbase, if any, two per payment, the Foundation's, the releases').
    pub leaf_count: u32,
    /// Story 9.2: the openings of this block's Foundation and release notes (the leaves after the payments'), each with its offset
    /// among the block's leaves. The matured COINBASE note's opening is not here: it is re-derived from the coinbase record of block
    /// `h - M` (`CoinbaseRecord`), which already holds it.
    pub public_notes: Vec<PublicNoteRecord>,
    /// ⭐ Story 14.8a: how many TWO-input payments the chain has applied through this block (the genesis 0), kept in O(1) per block as
    /// `generated_after` is. A two-input payment spends two nullifiers and appends two leaves (a one-input payment one and two), so the
    /// note tree's size is `matured + 2 x nullifiers - 2 x two_input_spent + ...` (`check_aligned`).
    pub two_input_spent: u64,
}

/// Story 9.2 (D-131): the widest range of blocks one wallet-facing public-note read may span (I-10). Defined in `chain_model_driver`,
/// whose doc states what it does and does not bound.
pub use super::chain_model_driver::MAX_PUBLIC_NOTE_RANGE;

/// Story 9.2: what [`AgcChainState::public_notes_range`] returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicNotesRead {
    pub tip_height: u64,
    pub tip_hash: [u8; 32],
    /// Story 3.7: the note tree's root at the tip (the tip block's header `note_root`), read in the same state as the tip.
    pub tip_note_root: Field,
    pub blocks: Vec<PublicBlockRead>,
}

/// Story 9.2: one block as a wallet's public-note pass needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicBlockRead {
    pub height: u64,
    pub hash: [u8; 32],
    pub prev_hash: [u8; 32],
    /// The block's own epoch: its Foundation and release notes are stamped with it. Its matured coinbase is NOT: it carries the
    /// epoch of the block that mined it (`h - M`) in its own `stamp`, which differs at an epoch boundary.
    pub epoch: u32,
    /// The tree index of the block's first leaf, and how many leaves it appended (encrypted outputs included).
    pub first_index: u64,
    pub output_count: u32,
    /// The block's public notes, in leaf order.
    pub notes: Vec<PublicNoteRead>,
}

/// Story 9.2: a public note and the tree index of its leaf.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicNoteRead {
    pub leaf_index: u64,
    pub opening: PublicOpening,
}

/// Story 9.2: one non-coinbase public note a block's leaves carry: where it sits among them, and its opening.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicNoteRecord {
    /// The note's position among the block's leaves (its tree index is the block's `first_index` plus this).
    pub offset: u32,
    pub opening: PublicOpening,
}

/// The tip: the last applied block's height and hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tip {
    pub height: u64,
    pub hash: FixedHash,
}

/// What applying a block did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedBlock {
    pub height: u64,
    pub hash: FixedHash,
    pub note_root: Field,
    /// How many leaves the block appended: the matured coinbase note (if any), then two per payment.
    pub leaves_appended: usize,
    /// The coinbase amount the node derived: `reward + fees - P`.
    pub coinbase_amount: u128,
    /// The width penalty burned from fees (D-34).
    pub width_penalty: u128,
    /// How many writes the block's one atomic batch held.
    pub writes: usize,
}

/// What a block template needs from the state before the header exists: the roots a header must carry and the coinbase
/// amount the node will derive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockPreview {
    pub note_root: Field,
    pub body_root: FixedHash,
    pub coinbase_amount: u128,
    pub width_penalty: u128,
    /// Story 17.18: the FEE WEIGHT the amount was derived for, the node's own arithmetic over the body. The header is not in it, so a miner
    /// whose header ends up another length gets the same amount.
    pub fee_weight: u128,
    /// The whole block's length: `fee_weight` plus the header length the caller said it will mine. Only the absolute ceiling reads it.
    pub block_bytes: u128,
}

/// Story 17.18: the two size rules of a block whose parent allows a fee weight of `max_fee_weight` (`max_block_bytes(M)`): the fee weight is
/// at most that, and the whole encoding, header included, is at most the absolute ceiling. A pure function, so both edges are testable.
fn check_block_size(fee_weight: u128, whole: u128, max_fee_weight: u128) -> Result<(), AgcStateError> {
    if fee_weight > max_fee_weight {
        return Err(AgcStateError::OverTheByteCap { bytes: fee_weight, max: max_fee_weight });
    }
    if whole > phase1_math::BLOCK_CEILING_BYTES {
        return Err(AgcStateError::OverTheByteCap { bytes: whole, max: phase1_math::BLOCK_CEILING_BYTES });
    }
    Ok(())
}

fn fixed(h: &FixedHash) -> [u8; 32] {
    let mut a = [0u8; 32];
    a.copy_from_slice(h.as_slice());
    a
}

fn height_key(h: u64) -> [u8; 8] {
    h.to_be_bytes()
}

/// The chain-index key of a Monero seed: `0x02 ‖ blake2b-256("agc-seed-key" ‖ seed)`, **33 bytes whatever the seed's length**
/// (D-55 §4). The key used to be `0x02 ‖ seed`, so a 7-byte `randomx_key` made an 8-byte key, the length of a height key, and
/// under the staging overlay's last-write-per-key rule that was one silent overwrite. That is a storage-keying bug, and it
/// is fixed as one: the key is fixed-width by construction (a type, `[u8; 33]`, not a rule a caller could skip), the
/// encoding is injective for any length by collision resistance, and **no block is refused for its seed's length**. It
/// changes no consensus semantics: a seed of any length is judged exactly as the legacy validator judges it.
///
/// **H-1 (D-56):** this is a Blake2b prefix in an LMDB key, a different convention from the circuit's Poseidon2 tags
/// (`AGC/v1/<role>`) in a disjoint namespace (`circuits/plonk/REGISTRY.md` §3, which is the one registry). Injectivity rests on
/// **exactly one variable-length field after a constant prefix**: appending a second one breaks it.
fn seed_key(seed: &[u8]) -> [u8; 33] {
    let mut hasher = Blake2b::<U32>::new();
    hasher.update(b"agc-seed-key");
    hasher.update(seed);
    let mut k = [0u8; 33];
    k[0] = SEED_PREFIX;
    k[1..].copy_from_slice(&hasher.finalize());
    k
}

/// Story 2.12: the founder-checkpoint view over the AGC chain index. **Reads only.** It holds no side branches, so it answers
/// only for the followed chain: a height above the tip is unknown, and a hash that differs at a height is "not on the followed
/// chain" (the caller tells the two apart with `followed_hash_at`). Work is the sum of `ChainRecord.target_difficulty`, the
/// pattern `choose_fork` uses for the chain it replaces.
impl<V: PaymentCheck> crate::consensus::checkpoints::CheckpointChainView for AgcChainState<V> {
    fn followed_hash_at(&self, height: u64) -> Result<Option<tari_common_types::types::HashOutput>, crate::chain_storage::ChainStorageError> {
        Ok(self.record(height).map_err(agc_to_storage)?.map(|r| FixedHash::from(r.hash)))
    }

    fn locate(&self, _hash: &tari_common_types::types::HashOutput, height_hint: u64) -> Result<Option<u64>, crate::chain_storage::ChainStorageError> {
        match self.tip_height().map_err(agc_to_storage)? {
            Some(tip) if height_hint <= tip => Ok(Some(height_hint)),
            _ => Ok(None),
        }
    }

    fn tip_height(&self) -> Result<Option<u64>, crate::chain_storage::ChainStorageError> {
        AgcChainState::tip_height(self).map_err(agc_to_storage)
    }

    fn checkpoints_retired(&self) -> Result<bool, crate::chain_storage::ChainStorageError> {
        AgcChainState::checkpoints_retired(self).map_err(agc_to_storage)
    }

    fn enforces_retired_checkpoints(&self) -> bool {
        self.enforce_retired_checkpoints
    }

    fn followed_work_above(&self, height: u64) -> Result<Option<primitive_types::U512>, crate::chain_storage::ChainStorageError> {
        let Some(tip) = AgcChainState::tip_height(self).map_err(agc_to_storage)? else {
            return Ok(None);
        };
        if height > tip {
            return Ok(None);
        }
        let mut work = primitive_types::U512::zero();
        for h in (height + 1)..=tip {
            let r = self.record(h).map_err(agc_to_storage)?.ok_or_else(|| {
                crate::chain_storage::ChainStorageError::DataInconsistencyDetected {
                    function: "agc_state::followed_work_above",
                    details: format!("no chain record at height {h}"),
                }
            })?;
            work += primitive_types::U512::from(r.target_difficulty);
        }
        Ok(Some(work))
    }
}

fn agc_to_storage(e: AgcStateError) -> crate::chain_storage::ChainStorageError {
    crate::chain_storage::ChainStorageError::CriticalError(format!("agc chain index: {e}"))
}

fn record_in(chain: &dyn KvStore, height: u64) -> Result<Option<ChainRecord>, AgcStateError> {
    match chain.get(&height_key(height))? {
        Some(bytes) => Ok(Some(
            bincode::deserialize(&bytes).map_err(|e| {
                AgcStateError::CorruptRecord(StoreError::corrupt("agc_chain", &height_key(height), e.to_string()).to_string())
            })?,
        )),
        None => Ok(None),
    }
}

/// What the durable poison marker records (DW-127: it records WHY, so an operator who must name a height is not guessing).
#[derive(Serialize, Deserialize)]
struct PoisonRecord {
    reason: String,
    /// The chain index's tip when the state was poisoned (may be `None` if it could not be read).
    tip_height: Option<u64>,
}

fn read_poison(chain: &dyn KvStore) -> Result<Option<String>, AgcStateError> {
    match chain.get(&META_POISON)? {
        None => Ok(None),
        Some(b) => {
            let record: PoisonRecord = bincode::deserialize(&b).map_err(|e| {
                // A marker that cannot be read is still a marker: the store is not opened over it.
                AgcStateError::CorruptRecord(
                    StoreError::corrupt("agc_chain", &META_POISON, format!("the poison marker is present and unreadable ({e})"))
                        .to_string(),
                )
            })?;
            Ok(Some(match record.tip_height {
                Some(h) => format!("{} (the chain index was at height {h})", record.reason),
                None => record.reason,
            }))
        },
    }
}

fn read_tip_in(chain: &dyn KvStore) -> Result<Option<Tip>, AgcStateError> {
    let Some(bytes) = chain.get(&META_TIP)? else { return Ok(None) };
    let height = u64::from_be_bytes(
        bytes.try_into().map_err(|_| {
            AgcStateError::CorruptRecord(StoreError::corrupt("agc_chain", &META_TIP, "tip height was not 8 bytes").to_string())
        })?,
    );
    let record = record_in(chain, height)?.ok_or(AgcStateError::MissingRecord(height))?;
    Ok(Some(Tip { height, hash: FixedHash::from(record.hash) }))
}

/// **What the block-width windows hold, as a named state** (DW-128, D-63 §4). `apply_genesis` pushes nothing into them (D-30's
/// prefill is implicit: height 0 and everything before it read as `MEDIAN_FLOOR_BYTES`), so "no tip" is *correct* at height 0
/// and *wrong* above it. That used to be a branch inside `check_aligned` that a reader had to infer; it is a state now, and the
/// error names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidthWindowState {
    /// The store holds no chain and the windows hold nothing.
    NoChain,
    /// The chain is at height 0 and the windows hold nothing: D-30's implicit prefill. The only place an empty window is right.
    GenesisPrefill,
    /// The windows end at the chain's tip, above the genesis.
    Filled { tip: u64 },
    /// The chain is above height 0 and the windows hold nothing: not aligned, and said so by name.
    MissingAboveGenesis { chain: u64 },
    /// The windows end at a different height from the chain, or hold something while there is no chain, or at the genesis.
    Misplaced { chain: Option<u64>, widths: Option<u64> },
}

impl WidthWindowState {
    /// The state the windows are in, given the chain index's tip and the windows' own.
    pub fn observed(chain: Option<u64>, widths: Option<u64>) -> Self {
        match (chain, widths) {
            (None, None) => WidthWindowState::NoChain,
            (Some(0), None) => WidthWindowState::GenesisPrefill,
            (Some(c), None) => WidthWindowState::MissingAboveGenesis { chain: c },
            (Some(c), Some(w)) if c > 0 && c == w => WidthWindowState::Filled { tip: w },
            (chain, widths) => WidthWindowState::Misplaced { chain, widths },
        }
    }

    /// Whether this is a state an aligned store can be in.
    pub fn is_aligned(&self) -> bool {
        matches!(
            self,
            WidthWindowState::NoChain | WidthWindowState::GenesisPrefill | WidthWindowState::Filled { .. }
        )
    }
}

/// The four engines and the chain index, built over one `StagedChain`.
struct Engines {
    notes: NoteTree,
    roots: RootWindow,
    nullifiers: NullifierSet,
    widths: BlockWidthWindows,
    cities: CityCounters,
    city_keys: CityKeys,
    awards: AwardStore,
    foundation: FoundationAccount,
    chain: Box<dyn KvStore>,
}

impl Engines {
    fn open(
        staged: &StagedChain,
        hasher: &mut Poseidon2,
        blocks_per_epoch: u64,
        network: Network,
        kat: Option<&kats::KatChain>,
    ) -> Result<Self, AgcStateError> {
        let genesis_id = match kat {
            Some(kat) => kat.genesis,
            None => crate::blocks::genesis_block::agc_genesis_id(network),
        };
        let signers = match kat {
            Some(kat) => kat.signers.clone(),
            None => crate::chain_storage::foundation::FoundationSignerSet::genesis_for(network)?,
        };
        let foundation_account = || {
            let store = staged.table(AgcTable::Foundation);
            FoundationAccount::load_for_chain(store, &signers, network, blocks_per_epoch, genesis_id)
        };
        let notes = NoteTree::new(
            NoteTreeStorage::from_stores(
                staged.table(AgcTable::NotesCells),
                staged.table(AgcTable::NotesTagFields),
                staged.table(AgcTable::NotesTagByte0),
                staged.table(AgcTable::NotesTagIndex),
                staged.table(AgcTable::NotesJournal),
            ),
            TREE_DEPTH,
            hasher,
        )?;
        let mut cities = CityCounters::from_stores(
            staged.table(AgcTable::CityRoster),
            staged.table(AgcTable::CityCounters),
            staged.table(AgcTable::CityJournal),
        )?;
        // Story 10.3 (D-208): a city's entitlement is resolved across terms from the decision store of Story 10.2 (the Foundation table),
        // read through the staged overlay so a rewind and a half-staged block are seen as the store sees them. A second, read-only view:
        // only its term reads are used. An empty store resolves every city to the genesis schedule.
        cities.set_term_source(crate::chain_storage::term_resolver::TermResolver::new(foundation_account()?));
        let mut city_keys = match kat {
            Some(kat) => CityKeys::for_kats(staged.table(AgcTable::CityKeys), network, kat.city, kat.city_key)?,
            None => CityKeys::from_store(staged.table(AgcTable::CityKeys), network)?,
        };
        if let Some(resolver) = cities.term_source() {
            city_keys.set_term_source(resolver);
        }
        // A store that holds a chain holds its keys: the genesis writes them in its own batch, so a chain without them is
        // a corrupt store (the roster has the same rule).
        if cities.tip_height().is_some() && !city_keys.is_written() {
            return Err(CityKeyStoreError::KeysMissing.into());
        }
        let foundation = foundation_account()?;
        if cities.tip_height().is_some() && !foundation.is_written() {
            return Err(FoundationStoreError::AccountMissing.into());
        }
        // Story 9.1 (D-130 §3 gap 1): the award undo journal is evicted past the rewind floor, with the same retention as the root window.
        let mut awards = AwardStore::from_store_retaining(staged.table(AgcTable::Awards), ROOT_RETENTION)?;
        // Story 9.12 (D-204 P-2): a first release waits until its sync is this deep; a function of the network and nothing else.
        awards.set_first_release_depth(ConsensusConstants::agc_first_release_depth(network));
        // D-212 (Story 12.1): every award, cancellation and first-sync signature is bound to this chain's AGC genesis hash.
        awards.set_chain_genesis(genesis_id);
        Ok(Engines {
            notes,
            roots: RootWindow::from_store_retaining(staged.table(AgcTable::Roots), ROOT_RETENTION)?,
            nullifiers: NullifierSet::from_stores(
                staged.table(AgcTable::Nullifiers),
                staged.table(AgcTable::NullifiersByHeight),
            )?,
            widths: match kat {
                // No LocalNet preset on the manifest's chain.
                Some(_) => BlockWidthWindows::from_store_with_prefill(staged.table(AgcTable::BlockWidths), phase1_math::MEDIAN_FLOOR_BYTES)?,
                None => BlockWidthWindows::from_store(staged.table(AgcTable::BlockWidths))?,
            },
            cities,
            city_keys,
            awards,
            foundation,
            chain: staged.table(AgcTable::Chain),
        })
    }
}

/// Story 10.4: the live-roster membership check of one payment's city, as the payment's own named refusal. `tables` are the decisions resolved
/// once (a block's payments), or `None` to resolve them here.
pub(crate) fn payment_city_reject(
    cities: &CityCounters,
    tables: Option<&crate::chain_storage::term_resolver::Tables>,
    city: u32,
    epoch: u32,
) -> Result<(), RejectReason> {
    if city >= phase1_math::CITY_ID_BOUND {
        return Err(RejectReason::CityOutOfRange { city });
    }
    let verdict = match tables {
        Some(t) => cities.member_at_in(t, city, epoch),
        None => cities.member_at(city, epoch),
    };
    verdict.map_err(|e| match e {
        CityError::CityNotInRoster { .. } => RejectReason::CityNotOnRoster { city },
        CityError::CityNotYetAdmitted { admission_epoch, .. } => RejectReason::CityNotYetAdmitted { city, admission_epoch },
        other => RejectReason::Internal(other.to_string()),
    })?;
    // Story 10.5 (I21, D-211): and a city the Foundation removed is no destination from its removal epoch. One row read for a payment that
    // passed the membership test; the credit that follows reads the same row.
    cities.check_not_removed(city, epoch).map_err(|e| match e {
        CityError::CityRemoved { .. } => RejectReason::CityRemoved { city },
        other => RejectReason::Internal(other.to_string()),
    })
}

/// **The epoch boundary's whole effect on state** (Story 8.4, `mechanisms.md` §6.5): the Foundation settles (mint if due, decay,
/// split) and each of the epoch's `FOUNDATION_SPILL_CITIES` cities' counters is credited its equal share. It only STAGES, into
/// the block's one open batch (the caller has opened the city block): there is no second write path. Returns the number of
/// state mutations, **fixed forever by the design: 300 counters + the Foundation's balance = 301** (I-10: nobody can make it
/// grow). The Foundation also stages two bookkeeping rows (its before-image and its settled pointer).
fn stage_epoch_boundary(
    foundation: &mut FoundationAccount,
    cities: &mut CityCounters,
    height: u64,
) -> Result<usize, AgcStateError> {
    let credits = foundation.settle_boundary(height)?;
    for (city, amount) in &credits {
        cities.credit(*city, *amount)?;
    }
    Ok(credits.len() + 1)
}

/// **The epoch boundary, if this block is one** (Story 8.4; Story 8.7d, D-206): the Foundation settles (mint, decay, spill) FIRST in a
/// boundary block, before the block's credits and items. The block's Foundation PAYMENTS are NOT staged here any more: they are the
/// LAST effect of the block (after the awards, stage actions and cancellations), by `AgcChainState::stage_and_commit`, so a payment
/// is paid against the post-decay balance, identically on every node. Only STAGES, into the block's one open batch.
fn stage_boundary_if_due(
    foundation: &mut FoundationAccount,
    cities: &mut CityCounters,
    height: u64,
) -> Result<(), AgcStateError> {
    if height % foundation.blocks_per_epoch() == 0 {
        stage_epoch_boundary(foundation, cities, height)?;
    }
    Ok(())
}

/// **Tests only** (Story 8.5, kept by Story 8.7d): the Foundation's effects of one block staged in isolation, over a rig that has no
/// awards, stage actions or cancellations: the boundary if it is one, THEN the payments. With none of the three lists between them
/// that is exactly what `stage_and_commit` does, which is the order D-206 froze (boundary, awards, stage actions, cancellations, payments).
#[cfg(test)]
fn stage_foundation_block(
    foundation: &mut FoundationAccount,
    cities: &mut CityCounters,
    height: u64,
    payments: &[FoundationPayment],
) -> Result<(), AgcStateError> {
    stage_boundary_if_due(foundation, cities, height)?;
    foundation.apply_payments(height, payments)?;
    Ok(())
}

/// **The gate a block's Foundation payments pass at plan time** (Story 8.5, design note 6), BEFORE any write: all of them, as one
/// all-or-nothing check, against the balance as it will stand AFTER this block's boundary (if it is one: mint, decay, spill), never
/// the balance before it. Returns their total fee, which joins the block's fees. `plan_block` calls this and nothing else (Story 8.7d: after `judge_items`, in the block's effect order).
fn judge_foundation_payments(
    foundation: &FoundationAccount,
    height: u64,
    payments: &[FoundationPayment],
) -> Result<u128, FoundationStoreError> {
    // Story 8.7d (D-206): the checks that are a function of the list alone (the count, the 1 AGC floor, each form) come first, before a
    // balance is read or a signature verified; `authenticate_branch` runs the same function before a reorg's rewind.
    crate::chain_storage::foundation::check_block_form(payments).map_err(FoundationStoreError::from)?;
    if payments.is_empty() {
        return Ok(0);
    }
    let start = foundation.balance_after_boundary(height)?;
    Ok(foundation.check_payments(height, start, payments)?.total_fee)
}

/// **The genesis annual rate of a roster city** (Story 10.2): the city's own frozen amount from the roster (`CityRecord::genesis_rate`, Story
/// 1.24; it was the zone's amount), `None` for an id that is not on it. What a term decision's entries are judged against ("no entry equal to
/// the genesis rate", the exact total).
fn genesis_rate_of(cities: &CityCounters) -> impl Fn(u32) -> Option<u128> + '_ {
    let roster = cities.roster();
    move |city| {
        roster
            .and_then(|r| r.get(city))
            .map(|rec| rec.genesis_rate())
    }
}

/// **Story 16.24: how `check_items_pure` judges an item's signature.** The key in force changes with a re-key, so the signature is a function of the
/// state, not of the block and the genesis table alone: at the apply it is judged under the key in force at the block's epoch; before a reorg's rewind
/// (the node is still on the other branch, whose store it reads) only what no history could make valid is refused (`CityKeys::could_have_signed`).
#[derive(Clone, Copy)]
enum SigCheck<'a> {
    AtEpoch(u32),
    BeforeRewind { branch_rekeyed: &'a HashSet<u32>, branch_has_term_items: bool },
}

impl SigCheck<'_> {
    fn verify(self, keys: &CityKeys, city: u32, msg: &[u8], signature: &[u8]) -> Result<bool, CityKeyStoreError> {
        match self {
            SigCheck::AtEpoch(epoch) => keys.try_verify_city_sig_at(city, epoch, msg, signature),
            SigCheck::BeforeRewind { branch_rekeyed, branch_has_term_items } => {
                keys.could_have_signed(city, msg, signature, branch_rekeyed, branch_has_term_items)
            },
        }
    }
}

/// **Story 16.24 (D-812): a city's standing for a re-key** (`foundation::rekey::CityStanding`), asked of the counters (the one live-roster rule,
/// `member_at`, and the one removal rule, `check_not_removed`) and never recomputed. An unreadable store is `Err`, never a verdict.
fn city_standing_of(cities: &CityCounters) -> impl Fn(u32, u32) -> Result<crate::chain_storage::foundation::rekey::CityStanding, String> + '_ {
    use crate::chain_storage::foundation::rekey::CityStanding;
    move |city, epoch| {
        match cities.member_at(city, epoch) {
            Ok(()) => {},
            Err(CityError::CityNotInRoster { .. }) => return Ok(CityStanding::NotOnRoster),
            Err(CityError::CityNotYetAdmitted { admission_epoch, .. }) => return Ok(CityStanding::NotYetAdmitted { admission_epoch }),
            Err(e) => return Err(e.to_string()),
        }
        match cities.check_not_removed(city, epoch) {
            Ok(()) => Ok(CityStanding::Live),
            Err(CityError::CityRemoved { .. }) => Ok(CityStanding::Removed),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// Story 9.8 (D-132 option 1, DW-350): the touched set of a block, ascending and deduplicated: `credited` (the cities whose
/// counters the block credits) plus every city that has a Mechanism 3 item of its own in the block (an award's or a
/// cancellation's `terms.city`, a stage action's award's city). A stage action names only `C`, so its city is read from `awards`
/// BEFORE the prune; a `C` with no live row adds nothing (the item is refused afterwards, as ever). Shared by the judge and the
/// apply so the two cannot drift. Duplicates are removed because `prune_touched` would prune a listed city's rows once per listing.
fn touched_cities(awards: &AwardStore, hasher: &mut Poseidon2, mut credited: Vec<u32>, body: &AgcBlockBody) -> Result<Vec<u32>, AgcStateError> {
    credited.extend(body.awards.iter().map(|a| a.terms.city));
    credited.extend(body.cancels.iter().map(|c| c.terms.city));
    for action in &body.stage_actions {
        // Story 17.12: the city the item will MOVE, resolved as `sync_core` / `release_core` resolve it (an honest `C` has one row; a squatted `C` has the squat's
        // too, and a sync means the row whose terms hash to `C`, a release the row with a bound payee). Judge and apply share this.
        let found = match action {
            StageAction::Sync { c, k1_public, .. } => awards.sync_city(c, k1_public, hasher)?,
            StageAction::Release { c, .. } => awards.release_city(c)?,
        };
        credited.extend(found);
    }
    credited.sort_unstable();
    credited.dedup();
    Ok(credited)
}

/// Adds to a city's replayed credit with a checked sum: an overflow is the block's fault (no honest block credits 2^128).
fn add_credit(credits: &mut std::collections::HashMap<u32, u128>, city: u32, amount: u128) -> Result<(), AgcStateError> {
    let slot = credits.entry(city).or_insert(0);
    *slot = slot
        .checked_add(amount)
        .ok_or(AgcStateError::Item { kind: "credit", index: 0, reason: "a city's credits in one block overflow a u128" })?;
    Ok(())
}

/// One sample of the difficulty window for a header that is not (yet) in the chain index: what a reorg's pre-check
/// carries for the branch it is judging.
#[derive(Clone, Copy, Debug)]
struct WindowSample {
    timestamp: u64,
    target: u64,
    adjusted: u64,
}

/// What `reload` and the commit-failure tests can be told to do (tests only).
#[cfg(test)]
#[derive(Default)]
pub(crate) struct TestHooks {
    /// Make the next `reload` fail, as a store that cannot be reopened would.
    pub(crate) fail_reload: bool,
    /// The number of writes in every batch `commit_staged` has committed, in order: how a test learns each batch's size
    /// (to fault every write index of it) and counts the batches a rewind made.
    pub(crate) batches: Vec<usize>,
    /// How many RandomX hashes the proof of work cost, in total (Story 12.2: a header already in the verified set costs none).
    pub(crate) pow_verifications: std::cell::Cell<u64>,
    /// Makes `rewind_to` refuse any target below this with `RewindBelowRetention`, **after** `validate_branch` has passed: how
    /// a test reaches `reorg`'s own handling of a refused rewind.
    pub(crate) rewind_floor_override: Option<u64>,
    /// Makes `choose_fork` accept any branch whose headers pass, as if the comparer had said it was stronger. The reorg tests
    /// that predate fork choice exercise what a reorg *does*; the fork-choice tests leave this off and use the real comparer.
    pub(crate) skip_fork_choice: bool,
    /// Overwrites the note tree's root cell in the store with these bytes right after a block's commit, as a disk fault would
    /// (32 bytes: a different root; any other length: a row that cannot be read): how a test reaches DW-122's post-commit read.
    pub(crate) tamper_committed_root: Option<Vec<u8>>,
    /// Makes `health()` panic (Story 2.6f, DW-228: the host's thread dying must read as UNHEALTHY at the first caller).
    pub(crate) panic_on_health: bool,
    /// Story 2.19 (DW-175): after the judging pass's items, raise this city's `minted` by this much on the scratch rows, as a broken
    /// rule would. The mint invariant "holds by construction" (R-14 bounds `outflow`), so no honest block can reach the check that
    /// refuses it; this is how a test shows the check is WIRED.
    pub(crate) break_entitlement_in_judge: Option<(u32, u128)>,
    /// Story 2.20: makes the `check_items` call with this index (counting from 0, every call counted in `check_items_calls`) fail
    /// as the node's own error (`NotInitialised`), not a verdict: how a test reaches the lane's handling of a node-side failure.
    pub(crate) fail_check_items_call: Option<usize>,
    pub(crate) check_items_calls: usize,
    /// Story 2.19 (DW-175): the same, raising the city's `outflow` (not `minted`), as a rule that over-charged collected demurrage
    /// without minting would: how a test pins that a row whose `outflow` alone rose is still checked.
    pub(crate) break_outflow_in_judge: Option<(u32, u128)>,
    /// Story 18.15: adds this to the coinbase amount the record holds, right before the supply check reads it.
    pub(crate) tamper_supply_coinbase: Option<u64>,
    /// Story 18.15: credits this city this much extra, right after the block's payment credits, as a broken credit path would.
    pub(crate) tamper_supply_counter: Option<(u32, u128)>,
    /// Story 18.15: adds this to the record's `generated_after`, right before the supply check reads it (a forged reward).
    pub(crate) tamper_supply_generated: Option<u128>,
    /// Story 19.7: the planted clock, in UNIX seconds, that [`AgcChainState::header_clock`] returns in place of the system clock.
    /// `None` (the default) is the system clock.
    pub(crate) clock: Option<u64>,
}

/// AGC's consensus state. See the module comment.
pub struct AgcChainState<V: PaymentCheck = PaymentValidator> {
    network: Network,
    rules: BaseNodeConsensusManager,
    maturity: u64,
    /// Blocks in an epoch on this network (Story 8.7a, D-89 §2): `ConsensusConstants::agc_blocks_per_epoch(network)`, read once at
    /// open, the one number every epoch test below uses. Mainnet's is 43,200.
    blocks_per_epoch: u64,
    /// The AGC genesis block's hash: this chain's identity (the height-0 record must carry it).
    genesis_hash: FixedHash,
    /// The aux-chain id the merge-mining check is given: the one value `aux_chain_id` names (D-53 §3).
    aux_chain_id: FixedHash,
    max_rewind_depth: u64,
    /// Story 4.4 (D-202): `H` of `launch-security.md` A.3, read once at open from
    /// `ConsensusConstants::agc_checkpoint_retirement_h`. Genesis-frozen; a test may lower it.
    retirement_h: u64,
    /// Story 4.4: the operator's opt-in to keep ENFORCING checkpoints published after `R` (`launch-security.md` A.4). Default off.
    enforce_retired_checkpoints: bool,
    /// The total-bytes bound of one branch given as bytes (`MAX_BRANCH_BYTES`; lowered only by a test).
    max_branch_bytes: u128,
    /// **Story 6.4 (D-224): the operator's opt-in to drop the undo journals below the rewind floor** (`prune_proofs`). LOCAL POLICY: nothing
    /// consensus reads it, it changes no block's validity and no state root, and it is never set by a peer. Default off.
    prune_journals: bool,
    staged: StagedChain,
    hasher: Poseidon2,
    validator: V,
    randomx: RandomXFactory,
    /// Story 18.12 (DR-8): the RandomX keys of the last [`PIN_WINDOW`] blocks, oldest first; the pin is their majority. Local policy, in memory only.
    recent_seeds: std::collections::VecDeque<Vec<u8>>,
    /// Story 18.15: the supply check's held fold (feature `supply-check` only).
    #[cfg(feature = "supply-check")]
    supply: supply_check::SupplyCheck,
    notes: NoteTree,
    roots: RootWindow,
    nullifiers: NullifierSet,
    widths: BlockWidthWindows,
    cities: CityCounters,
    city_keys: CityKeys,
    awards: AwardStore,
    foundation: FoundationAccount,
    chain: Box<dyn KvStore>,
    tip: Option<Tip>,
    /// DW-166: where the poison marker is also written, outside the store it marks (`sidecar.rs`). `None` for a store with no
    /// directory.
    sidecar: Option<PoisonSidecar>,
    /// Set for good when a rebuild fails or the staging lock is poisoned: every mutating call then refuses.
    poisoned: Option<String>,
    /// **Story 12.28 (V12.17-2):** the node's chain-model fatal signal, when this state is hosted by one. `poison` fires it, with exit
    /// code 115, AFTER the sidecar is written. `None` for a state with no host (every test that does not install one).
    fatal: Option<std::sync::Arc<crate::chain_storage::chain_model_driver::ChainModelFatal>>,
    /// DW-112: the blocks this node has refused with a valid proof of work. Bounded, LRU, written only by this state's own
    /// refusals.
    bad_blocks: BadBlocks,
    /// D-62 §2: set when a heavier chain was refused for being deeper than this node can follow. `None` while the node can
    /// follow every branch it has been shown.
    stuck: Option<StuckReport>,
    /// Story 12.2 (D-55 §B.3): header hash to the difficulty its proof of work achieved, so one header costs one RandomX hash at
    /// every door. See `pow_gate.rs`.
    verified: std::sync::Mutex<VerifiedHeaders>,
    /// Story 12.2 (O-1): the budget a never-seen RandomX seed must pass before a VM is built for it.
    seeds: std::sync::Arc<SeedAdmission>,
    /// Story 12.2: who the command being served came from (a peer's node id), set by the host around each command. `None` is this
    /// node's own work, which is not charged to a peer's seed budget.
    origin: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>,
    #[cfg(test)]
    pub(crate) hooks: TestHooks,
    /// The manifest's scripted chain (`kats.rs`): its parts are not the network's, so it is never reopened from its
    /// store (that would ask for the genesis id while it is being made).
    scripted: bool,
}

/// Clears the command's origin (and the seed budget's refusal memo) on drop. See [`AgcChainState::origin_scope`].
pub struct OriginScope {
    origin: std::sync::Arc<std::sync::Mutex<Option<Vec<u8>>>>,
    seeds: std::sync::Arc<SeedAdmission>,
}

impl Drop for OriginScope {
    fn drop(&mut self) {
        *self.origin.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.seeds.begin_command();
    }
}

/// **A node that cannot follow the heaviest chain must never look fine** (D-62 §2, the frozen matrix row "Stuck below the
/// retention floor"). A legitimate reorg deeper than `MAX_REWIND_DEPTH`, or below what the root window still holds, is
/// refused (`RewindTooDeep`, `RewindBelowRetention`, `BranchTooLong`) and the node otherwise keeps validating happily on a
/// chain that is no longer the network's. This is the record of that refusal; [`AgcChainState::stuck`] reads it, and each
/// refusal is logged at `error` level so an operator's log shows it.
///
/// **The policy (DW-113): refuse, stay on the current chain, say so, and let a manual resync recover.** ⛔ A founder
/// checkpoint cannot rescue the node: D-42's checkpoint *forbids* reorging away from a chain the node already follows and
/// does not *re-point* one, so "resync from a checkpoint" is not something the mechanism does. A manual resync is the
/// accepted outcome (causing the split needs out-mining the network for a day, the 51% assumption already priced); a silent
/// one is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StuckReport {
    /// This node's tip when it refused.
    pub tip_height: u64,
    /// The fork point of the branch it could not follow.
    pub fork_height: u64,
    /// How many blocks the branch held.
    pub branch_len: u64,
    /// The lowest rewind target the node could have used (the root window's retention floor).
    pub floor: u64,
    /// The refusal itself, rendered.
    pub reason: String,
    /// How many heavier-chain refusals of this kind there have been since the node started.
    pub refusals: u64,
    /// D-82: the work above the fork point of the **authenticated** branch that was refused: what this node's own chain must
    /// reach before it is no longer stuck.
    pub branch_work: u128,
    /// The height and header hash of the last authenticated block of the refused branch, and the hash of its fork point
    /// (the chain it forks from must still be this node's, or the work is not comparable and the report stays).
    pub branch_tip_height: u64,
    pub branch_tip_hash: [u8; 32],
    pub fork_hash: [u8; 32],
}

impl AgcChainState<PaymentValidator> {
    /// Story 14.12: a handle to the memory of passed proofs this state's validator keeps, for the host to give the pool's validator (one memory, two users).
    pub fn proof_memory(&self) -> crate::validation::payment::ProofMemory {
        self.validator.proof_memory()
    }

    /// **Story 9.10:** the height in the header of a consensus-encoded block, or `None` if the header does not decode. The host uses it to
    /// check that the bytes it offers to peers are the block it applied; it lives here so the host names no block type.
    pub fn block_bytes_height(bytes: &[u8]) -> Option<u64> {
        AgcBlock::decode_header(bytes).ok().map(|(header, _)| header.height)
    }

    /// The payments (one-input and two-input) a block's bytes carry, or `None` if they do not decode. For the tip log line (Story 4.8),
    /// so the selector names no block type (`agc_block_types_are_reachable_from_no_live_path`).
    pub fn block_bytes_payments(bytes: &[u8]) -> Option<usize> {
        AgcBlock::from_bytes(bytes).ok().map(|b| b.body.payments.len() + b.body.two_input_payments.len())
    }

    /// The state a node runs: `PaymentValidator` (the compiled-in vk, the frozen `k` table) over `base`.
    pub fn open(
        network: Network,
        rules: BaseNodeConsensusManager,
        base: Box<dyn AtomicStore>,
    ) -> Result<Self, AgcStateError> {
        let validator = PaymentValidator::new().map_err(|reason| AgcStateError::Payment { index: 0, reason })?;
        Self::open_with(network, rules, base, validator, RandomXFactory::default())
    }
}

impl AgcChainState<PaymentValidator> {
    /// The operator's repair command for a node's own store: see [`AgcChainState::repair_rewind`].
    pub fn repair_store(
        network: Network,
        rules: BaseNodeConsensusManager,
        base: Box<dyn AtomicStore>,
        target: u64,
        confirmation: &RepairConfirmation,
    ) -> Result<RepairReport, AgcStateError> {
        let validator = PaymentValidator::new().map_err(|reason| AgcStateError::Payment { index: 0, reason })?;
        Self::repair_rewind(network, rules, base, validator, RandomXFactory::default(), target, confirmation)
    }

    /// The dry run of [`AgcChainState::repair_store`]: see [`AgcChainState::repair_plan`]. Writes nothing.
    pub fn repair_store_plan(
        network: Network,
        rules: BaseNodeConsensusManager,
        base: Box<dyn AtomicStore>,
        target: u64,
    ) -> Result<RepairPlan, AgcStateError> {
        let validator = PaymentValidator::new().map_err(|reason| AgcStateError::Payment { index: 0, reason })?;
        Self::repair_plan(network, rules, base, validator, RandomXFactory::default(), target)
    }
}

impl<V: PaymentCheck> AgcChainState<V> {
    /// Opens the state over `base` (restoring whatever it holds: a node restart), with the given payment check and
    /// RandomX factory. **Fails closed** on every precondition the state's code relies on and does not itself implement:
    ///
    /// - the backoff is off on every entry of the constants (Story 2.2: `pow_backoff_cap = 1`); the state does not carry
    ///   the same-algorithm run tracker a backoff needs;
    /// - exactly one proof-of-work algorithm is permitted, on every entry (D-53 §4, precondition 3 of the difficulty
    ///   window): the legacy walk filters its window by algorithm and `target_for` filters nothing, so it is right only
    ///   while there is one algorithm. The guard used to live in the constants *data*; it is code now;
    /// - a store that already holds a chain holds **this network's AGC genesis** at height 0.
    pub fn open_with(
        network: Network,
        rules: BaseNodeConsensusManager,
        base: Box<dyn AtomicStore>,
        validator: V,
        randomx: RandomXFactory,
    ) -> Result<Self, AgcStateError> {
        Self::open_inner(network, rules, base, validator, randomx, false, None)
    }

    /// `open_with`, or (`repairing`) the open that `repair_rewind` uses: the durable poison marker is read and **not** refused,
    /// and the alignment of the engines is **not** asserted, because the repair is what makes a store aligned again.
    fn open_inner(
        network: Network,
        rules: BaseNodeConsensusManager,
        base: Box<dyn AtomicStore>,
        mut validator: V,
        randomx: RandomXFactory,
        repairing: bool,
        kat: Option<&kats::KatChain>,
    ) -> Result<Self, AgcStateError> {
        // Story 8.7a: the N-2 check and every boundary read ONE epoch length, this network's; a validator cannot hold another.
        let blocks_per_epoch = ConsensusConstants::agc_blocks_per_epoch(network);
        validator.set_blocks_per_epoch(blocks_per_epoch);
        for constants in rules.consensus_constants_vec() {
            if constants.pow_backoff_cap() != POW_BACKOFF_DISABLED {
                return Err(AgcStateError::Unsupported(
                    "the AGC chain state requires pow_backoff_cap = 1 (Story 2.2): AGC has one algorithm".into(),
                ));
            }
            if constants.current_permitted_pow_algos() != [ALGO] {
                return Err(AgcStateError::Unsupported(format!(
                    "the AGC chain state requires exactly one permitted proof-of-work algorithm ({ALGO}) on every \
                     entry of the constants: its difficulty window does not filter by algorithm. Permitted: {:?}",
                    constants.current_permitted_pow_algos()
                )));
            }
        }
        // DW-166: the sidecar is asked BEFORE the store is touched at all. A store that cannot even be read (the thing that
        // poisoned it) is exactly the store whose own marker cannot be trusted to be there.
        let sidecar = base.poison_sidecar();
        if !repairing {
            if let Some(sc) = &sidecar {
                let note = sc.read().map_err(|e| StoreError::Backend(format!("the poison sidecar could not be read: {e}")))?;
                if let Some(note) = note {
                    let reason = note.describe();
                    log::error!(
                        target: "agc::chain_state",
                        "THIS STORE IS POISONED (the sidecar {} says so) AND THE NODE WILL NOT START OVER IT: {reason}.",
                        sc.path().display()
                    );
                    return Err(AgcStateError::DurablyPoisoned { reason });
                }
            }
        }
        let staged = StagedChain::new(base);
        // The format, before anything is read as if it were this format: a chain in the store must carry this version, and a
        // fresh store is stamped with it (in the same first batch as the tree's depth marker).
        let mut stamp = staged.table(AgcTable::Chain);
        {
            let chain = &mut stamp;
            let found = match chain.get(&META_FORMAT)? {
                Some(b) => Some(u32::from_be_bytes(
                    b.try_into().map_err(|_| AgcStateError::CorruptRecord("the format version was not 4 bytes".into()))?,
                )),
                None => None,
            };
            let has_chain = chain.get(&META_TIP)?.is_some();
            if found != Some(FORMAT_VERSION) && (has_chain || found.is_some()) {
                return Err(AgcStateError::FormatMismatch { found, expected: FORMAT_VERSION });
            }
            if found.is_none() {
                chain.put(&META_FORMAT, &FORMAT_VERSION.to_be_bytes())?;
            }
            // DW-127: a store that was poisoned stays poisoned across a restart, until a human repairs it. LOUD.
            if !repairing {
                if let Some(reason) = read_poison(&**chain)? {
                    log::error!(
                        target: "agc::chain_state",
                        "THIS STORE IS POISONED AND THE NODE WILL NOT START OVER IT: {reason}. Run the repair command naming a \
                         height to rewind to (AgcChainState::repair_rewind); a founder checkpoint cannot repair it (D-42)."
                    );
                    return Err(AgcStateError::DurablyPoisoned { reason });
                }
            }
        }
        let mut hasher = Poseidon2::new()?;
        // Story 9.3: a store holding another network's chain is refused for THAT, first. The key table differs by network now (LocalNet
        // has its own set), so the engines would otherwise refuse such a store with a key mismatch that names the wrong cause.
        let genesis_hash: FixedHash = match kat {
            Some(kat) => kat.genesis.into(),
            None => get_agc_genesis_block(network).hash_for_network(network),
        };
        {
            let early = staged.table(AgcTable::Chain);
            if read_tip_in(&*early)?.is_some() {
                let found = record_in(&*early, 0)?.ok_or(AgcStateError::MissingRecord(0))?;
                if found.hash != fixed(&genesis_hash) {
                    return Err(AgcStateError::GenesisMismatch {
                        network,
                        expected: hex::encode(genesis_hash.as_slice()),
                        found: hex::encode(found.hash),
                    });
                }
            }
        }
        let engines = Engines::open(&staged, &mut hasher, blocks_per_epoch, network, kat)?;
        // A fresh store: the note tree stages its depth marker on first open. That is initialisation, not a block, so it
        // is its own (tiny) batch; a crash before it leaves a store that opens fresh again.
        if staged.staged_len() > 0 {
            staged.commit()?;
        }
        // (The manifest's chain checks no proof of work, so it has no aux-chain id and may not ask for a genesis block.)
        let aux_chain_id = match kat {
            Some(_) => FixedHash::zero(),
            None => aux_chain_id(&rules.get_genesis_block()),
        };
        // A chain in the store has this network's genesis at height 0: checked above, before the engines were opened.
        let tip = read_tip_in(&*engines.chain)?;
        let mut state = AgcChainState {
            network,
            rules,
            maturity: ConsensusConstants::agc_coinbase_maturity(network),
            blocks_per_epoch,
            genesis_hash,
            aux_chain_id,
            max_rewind_depth: MAX_REWIND_DEPTH,
            retirement_h: ConsensusConstants::agc_checkpoint_retirement_h(network),
            enforce_retired_checkpoints: false,
            max_branch_bytes: MAX_BRANCH_BYTES,
            prune_journals: false,
            staged,
            hasher,
            validator,
            randomx,
            notes: engines.notes,
            roots: engines.roots,
            nullifiers: engines.nullifiers,
            widths: engines.widths,
            cities: engines.cities,
            city_keys: engines.city_keys,
            awards: engines.awards,
            foundation: engines.foundation,
            chain: engines.chain,
            tip,
            sidecar,
            poisoned: None,
            fatal: None,
            bad_blocks: BadBlocks::new(MAX_BAD_BLOCKS),
            stuck: None,
            verified: std::sync::Mutex::new(VerifiedHeaders::new(VERIFIED_HEADERS_CAPACITY)),
            seeds: std::sync::Arc::new(SeedAdmission::new()),
            recent_seeds: std::collections::VecDeque::new(),
            #[cfg(feature = "supply-check")]
            supply: supply_check::SupplyCheck::default(),
            origin: std::sync::Arc::new(std::sync::Mutex::new(None)),
            #[cfg(test)]
            hooks: TestHooks::default(),
            scripted: kat.is_some(),
        };
        if !repairing {
            state.check_aligned()?;
            state.restore_stuck_note();
            state.repin_tip_seed();
        }
        Ok(state)
    }

    /// Story 2.6p (follow-up review): a node that was stuck when it stopped is still stuck when it starts, until its own chain
    /// reaches the refused branch's work ([`Self::clear_stuck_if_reached`], which then removes the note). Without this a restart
    /// forgot the report and nothing could ever clear the note. An unreadable note is not "not stuck" and is not a reason to
    /// refuse to start (a liveness path): it is said, loudly, and left for the operator.
    fn restore_stuck_note(&mut self) {
        let Some(note) = self.stuck_sidecar() else { return };
        match note.read() {
            Ok(None) => {},
            Ok(Some(n)) => {
                let report = stuck_report_of(&n);
                log::error!(
                    target: "agc::chain_state",
                    "THIS NODE WAS STUCK WHEN IT STOPPED and still is (the note {} says so): it was shown a heavier branch forking at \
                     height {} that it would not follow. {}",
                    note.path().display(),
                    report.fork_height,
                    resync_instruction(report.fork_height, report.floor)
                );
                self.stuck = Some(report);
                // A note left behind by a node that had already caught up (its removal failed) must not open a healthy node as
                // stuck: the same check every applied block runs, run once now. It clears the report and the note if reached.
                self.clear_stuck_if_reached();
            },
            Err(e) => log::error!(
                target: "agc::chain_state",
                "the stuck note {} could not be read ({e}): this node may be stuck; the offline resync command will refuse until \
                 the note is readable or removed",
                note.path().display()
            ),
        }
    }

    // ---- reads -------------------------------------------------------------------------------------------------

    pub fn network(&self) -> Network {
        self.network
    }

    /// Blocks in an epoch on this state's network (Story 8.7a): `ConsensusConstants::agc_blocks_per_epoch`.
    pub fn blocks_per_epoch(&self) -> u64 {
        self.blocks_per_epoch
    }

    /// **Every reader refuses once the state is poisoned** (D-55 §3). After a failed `reload()` the in-memory engines may be
    /// ahead of disk (or behind it) and nothing may answer from them: a mempool holding the `RootWindow` that `roots()`
    /// returned would validate payments against a corrupted index. They are `&self` and cannot take `live(&mut self)`'s
    /// lock-and-mark, so they ask the same two questions without writing: the flag, and the staging lock.
    fn readable(&self) -> Result<(), AgcStateError> {
        match &self.poisoned {
            Some(why) => Err(AgcStateError::Poisoned(why.clone())),
            None if self.staged.is_broken() => Err(AgcStateError::Poisoned(
                "the staging lock was poisoned by a panic while a block was half staged".into(),
            )),
            None => Ok(()),
        }
    }

    pub fn tip(&self) -> Result<Option<Tip>, AgcStateError> {
        self.readable()?;
        Ok(self.tip)
    }

    /// **Story 12.3: the tip and the work of the chain it ends** (`ChainRecord::accumulated_difficulty`, the sum of the targets of every
    /// block's proof of work from genesis), read together so the pair belongs to one chain.
    pub fn tip_claim(&self) -> Result<Option<(Tip, u128)>, AgcStateError> {
        self.readable()?;
        match self.tip {
            Some(tip) => Ok(Some((tip, self.require_record(tip.height)?.accumulated_difficulty))),
            None => Ok(None),
        }
    }

    pub fn tip_height(&self) -> Result<Option<u64>, AgcStateError> {
        self.readable()?;
        Ok(self.tip.map(|t| t.height))
    }

    /// The hash of the AGC genesis of this network: this chain's identity (what the height-0 record must carry). It is
    /// **not** the merge-mining aux-chain id; see [`AgcChainState::aux_chain_id`].
    pub fn genesis_hash(&self) -> FixedHash {
        self.genesis_hash
    }

    /// [`genesis_hash`](Self::genesis_hash) as the 32 bytes `G` of the chain prefix (D-212, `mechanisms.md` §1.2): what every signer
    /// signs for and every verifier takes from the chain state it runs in.
    pub fn genesis_id(&self) -> [u8; 32] {
        <[u8; 32]>::try_from(self.genesis_hash.as_slice()).expect("a block hash is 32 bytes")
    }

    /// The aux-chain id the merge-mining check is given and the pools derive their slot from: the one value
    /// `genesis_block::aux_chain_id` names (D-53 §3).
    pub fn aux_chain_id(&self) -> FixedHash {
        self.aux_chain_id
    }

    pub fn notes(&self) -> Result<&NoteTree, AgcStateError> {
        self.readable()?;
        Ok(&self.notes)
    }

    pub fn roots(&self) -> Result<&RootWindow, AgcStateError> {
        self.readable()?;
        Ok(&self.roots)
    }

    pub fn nullifiers(&self) -> Result<&NullifierSet, AgcStateError> {
        self.readable()?;
        Ok(&self.nullifiers)
    }

    pub fn widths(&self) -> Result<&BlockWidthWindows, AgcStateError> {
        self.readable()?;
        Ok(&self.widths)
    }

    /// The frozen roster and every city's `demurrage_in` (Story 2.7).
    pub fn cities(&self) -> Result<&CityCounters, AgcStateError> {
        self.readable()?;
        Ok(&self.cities)
    }

    /// The registered awards by `C` (Story 5.2).
    pub fn awards(&self) -> Result<&AwardStore, AgcStateError> {
        self.readable()?;
        Ok(&self.awards)
    }

    /// `city_key[city]` and the one verify entry point (`CityKeys::verify_city_sig`) Stories 5.2, 5.3 and 5.7 call (Story 5.1a).
    pub fn city_keys(&self) -> Result<&CityKeys, AgcStateError> {
        self.readable()?;
        Ok(&self.city_keys)
    }

    /// **Story 10.4 (`mechanisms.md` §3 item 7, H-3): is `city` a valid destination for a payment that claims `epoch`?** The live roster is the 28,414
    /// genesis cities plus every city a complete decision added, each from its admission epoch and not before. Refused by name: past the
    /// circuit's bound (`CityOutOfRange`), on no roster (`CityNotOnRoster`), admitted later (`CityNotYetAdmitted`), removed by the Foundation (`CityRemoved`, Story 10.5). Cheap and before any proof: a
    /// genesis city reads no store, so only a payment naming an added city pays a read. The mempool and the block's own check both call this one
    /// function (`plan_block`), so neither can disagree about who is on the roster.
    pub fn check_payment_city(&self, city: u32, epoch: u32) -> Result<(), RejectReason> {
        self.readable().map_err(|e| RejectReason::Internal(e.to_string()))?;
        payment_city_reject(&self.cities, None, city, epoch)
    }

    /// **Story 14.8a (DW-827): [`Self::check_payment_city`] for EVERY city a payment of either shape credits** (one, or a two-input payment's two, each
    /// refusal naming its tuple). The mempool's paths call this one function, the block's path `check_payment_cities`, and both reach the same
    /// `payment_city_reject`.
    pub fn check_payment_cities_of(&self, tx: &AnyPayment, epoch: u32) -> Result<(), RejectReason> {
        for (slot, city) in tx.cities() {
            self.check_payment_city(city, epoch).map_err(|reason| match slot {
                Some(slot) => RejectReason::in_tuple(slot, reason),
                None => reason,
            })?;
        }
        Ok(())
    }

    /// The Foundation's public balance and signer set (Story 8.3). Read-only: only an epoch boundary mutates it (Story 8.4).
    pub fn foundation(&self) -> Result<&FoundationAccount, AgcStateError> {
        self.readable()?;
        Ok(&self.foundation)
    }

    /// Story 8.6: total Foundation issuance so far, so the claim is checkable rather than asserted: `3,000,000 AGC x year
    /// boundaries crossed`, exactly (`FoundationAccount::cumulative_issuance`). Not the balance, which decays outward to cities.
    pub fn foundation_cumulative_issuance(&self) -> Result<Option<u128>, AgcStateError> {
        Ok(self.foundation()?.cumulative_issuance())
    }

    pub fn coinbase_maturity(&self) -> u64 {
        self.maturity
    }

    /// The blocks this node has refused with a valid proof of work (DW-112). Read-only: the list is written by this state's
    /// own refusals and nothing else.
    pub fn bad_blocks(&self) -> &BadBlocks {
        &self.bad_blocks
    }

    /// Story 2.15 (DW-309, I-10): whether the exact bytes of `bytes` (a whole block) are on the bad-block list, asked the way
    /// `apply_block_bytes` asks it: one hash over the header and the body bytes, one lookup, nothing else. Read-only in content;
    /// like `apply_block_bytes` it TOUCHES the list's eviction order (`BadBlocks::contains`), so a block that keeps being resent stays listed.
    /// A block whose header does not decode is not listed (`false`), and nor is one over the byte cap: `apply_block_bytes` refuses it
    /// before the list is asked, so it is never listed, and asking first would hash every byte an unauthenticated sender sent (I-10).
    pub fn is_bad_block_bytes(&self, bytes: &[u8]) -> bool {
        match self.check_received_bytes(bytes) {
            Ok((header, rest)) => {
                let key = BadBlockKey::of_bytes(fixed(&header.hash_for_network(self.network)), rest);
                self.bad_blocks.contains(&key.digest)
            },
            Err(_) => false,
        }
    }

    /// `Some` if this node was shown a heavier chain it could not follow (D-62 §2), until a later reorg succeeds. A node
    /// that is stuck is not fine: whoever runs it must resync.
    pub fn stuck(&self) -> Option<&StuckReport> {
        self.stuck.as_ref()
    }

    /// **Tests only** (Story 2.6i): put the state into the stuck condition without driving a refused reorg.
    #[cfg(test)]
    pub(crate) fn mark_stuck_for_test(&mut self, report: StuckReport) {
        self.stuck = Some(report);
    }

    /// **What a node's readiness reports about this state** (DW-165): a node that is refusing valid blocks must SAY SO, not look
    /// healthy. Poisoned beats stuck, which beats healthy.
    pub fn health(&self) -> StateHealth {
        #[cfg(test)]
        if self.hooks.panic_on_health {
            panic!("health() panicked on the host thread (test hook)");
        }
        if let Some(why) = &self.poisoned {
            return StateHealth::Poisoned(why.clone());
        }
        if self.staged.is_broken() {
            return StateHealth::Poisoned("the staging lock was poisoned by a panic while a block was half staged".into());
        }
        match &self.stuck {
            Some(report) => StateHealth::Stuck(report.clone()),
            None => StateHealth::Healthy,
        }
    }

    /// The note tree's current root.
    pub fn note_root(&self) -> Result<Field, AgcStateError> {
        self.readable()?;
        Ok(self.notes.root()?)
    }

    /// **Tests only** (`cfg(test)` or the `fault-injection` feature). Every committed row of every table, sorted, from
    /// **one** point in the store's history: how two states are compared byte for byte. Refuses on a poisoned state, like
    /// every reader (and like `StagedChain::snapshot`: the oracle does not read a broken chain as if it were valid).
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn snapshot(&self) -> Result<Vec<super::atomic::Row>, AgcStateError> {
        self.readable()?;
        Ok(self.staged.snapshot()?)
    }

    /// What the chain index holds for `height`.
    pub fn record(&self, height: u64) -> Result<Option<ChainRecord>, AgcStateError> {
        self.readable()?;
        record_in(&*self.chain, height)
    }

    /// **Story 9.2 (D-131): what a wallet is told about the blocks in `[start, end)`**: each block's hash, parent hash, epoch and
    /// leaf span, and the openings of the public notes its leaves carry (the matured coinbase, the Foundation's payments, the stage
    /// releases). Read from the chain index alone: no hashing, no block bytes, one record per block (plus the matured coinbase's
    /// record), so a request costs what its range holds.
    ///
    /// ⛔ **I-10: the range is capped at [`MAX_PUBLIC_NOTE_RANGE`] blocks, and the cap is checked FIRST, by arithmetic, before the range
    /// is clamped to the chain** (the `GetViewTags` rule): `(0, u64::MAX)` costs one subtraction and the refusal says nothing about
    /// the chain. The range is then clamped to the tip: heights above it are simply not served.
    ///
    /// It serves only what blocks already publish (the coinbase's pk/tag and the node-derived amount, the Foundation's and releases'
    /// public fields): no new state, and no link from a release to its award beyond the block body (I-7).
    pub fn public_notes_range(&self, start: u64, end: u64) -> Result<PublicNotesRead, AgcStateError> {
        self.readable()?;
        let requested = end.saturating_sub(start);
        if requested > MAX_PUBLIC_NOTE_RANGE {
            return Err(AgcStateError::PublicNotesRange { requested, max: MAX_PUBLIC_NOTE_RANGE });
        }
        let tip = self.tip.ok_or(AgcStateError::NotInitialised)?;
        let mut blocks = Vec::new();
        let stop = end.min(tip.height.saturating_add(1));
        let mut prev: Option<ChainRecord> = if start > 0 && start < stop { Some(self.require_record(start - 1)?) } else { None };
        for height in start..stop {
            let record = self.require_record(height)?;
            let prev_hash = match (height, &prev) {
                (0, _) => [0u8; 32],
                (_, Some(p)) => p.hash,
                (_, None) => return Err(AgcStateError::MissingRecord(height - 1)),
            };
            let epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
            let mut notes = Vec::new();
            // The matured coinbase is the block's first leaf (`matured_height`, the one statement of the rule).
            if let Some(m) = self.matured_height(height) {
                let cb = self.require_record(m)?.coinbase.ok_or_else(|| {
                    AgcStateError::CorruptRecord(format!("block {m} has no coinbase record"))
                })?;
                notes.push(PublicNoteRead {
                    leaf_index: record.first_index,
                    opening: PublicOpening {
                        pk: cb.pk,
                        amount: cb.amount,
                        r: super::poseidon2::from_u64(m),
                        stamp: phase1_math::epoch_at_height_in(m, self.blocks_per_epoch),
                        commitment: cb.commitment,
                        tag_field: cb.tag_field,
                    },
                });
            }
            for n in &record.public_notes {
                let leaf_index = record.first_index.checked_add(u64::from(n.offset)).ok_or_else(|| {
                    AgcStateError::CorruptRecord(format!("block {height}: a public note's leaf index overflows"))
                })?;
                notes.push(PublicNoteRead { leaf_index, opening: n.opening.clone() });
            }
            blocks.push(PublicBlockRead {
                height,
                hash: record.hash,
                prev_hash,
                epoch,
                first_index: record.first_index,
                output_count: record.leaf_count,
                notes,
            });
            prev = Some(record);
        }
        Ok(PublicNotesRead { tip_height: tip.height, tip_hash: fixed(&tip.hash), tip_note_root: self.notes.root()?, blocks })
    }

    fn require_record(&self, height: u64) -> Result<ChainRecord, AgcStateError> {
        self.record(height)?.ok_or(AgcStateError::MissingRecord(height))
    }

    /// The height a Monero seed was first seen at on this chain, or `None` if it has never been used. (Not `0`: a block
    /// at height 0 is the genesis, which uses no seed, and "never seen" and "first seen at 0" are different facts.)
    pub fn seed_first_seen_height(&self, seed: &[u8]) -> Result<Option<u64>, AgcStateError> {
        self.readable()?;
        match self.chain.get(&seed_key(seed))? {
            Some(b) => Ok(Some(u64::from_be_bytes(
                b.try_into().map_err(|_| AgcStateError::CorruptRecord("seed height was not 8 bytes".into()))?,
            ))),
            None => Ok(None),
        }
    }

    /// **The engines and the chain index agree** (D-55, DW-125, DW-128): the invariant this whole story exists to make true.
    ///
    /// *Heights* (D-55). Every engine's tip equals the chain index's, with one exception **that is a named state, not a
    /// convention** ([`WidthWindowState`], DW-128): `apply_genesis` pushes nothing into the width windows (D-30's prefill is
    /// implicit), so the windows are `GenesisPrefill` (no tip) exactly while the chain is at height 0 and `Filled` at the
    /// chain's tip at every height above it. A window that is absent above height 0 is `MissingAboveGenesis` and is refused by
    /// that name. A store holding no chain has every engine empty.
    ///
    /// *Contents* (DW-125, D-63 §4): two states with identical tips and different contents are not aligned. Four counters that
    /// the engines keep independently must agree, all O(1) or point reads:
    ///
    /// - the **chain index** holds a record at its tip, and a record for the genesis;
    /// - the **note tree's leaf count** is exactly the leaves the chain index says the chain appended: one matured coinbase
    ///   per height above `M`, plus **two per payment**, and payments are the **nullifier count**
    ///   (`leaves == max(0, tip - M) + 2 * nullifiers`);
    /// - the **root window** holds a root at the tip and it **is the note tree's root** (one point read: the per-apply read
    ///   bound of `agc_state_per_block_store_operations_through_apply_block_do_not_grow_with_the_window` is `payments + 2`
    ///   and this is the read that uses its slack, so a second one here fails that test);
    /// - the **Foundation's** tip (Story 8.4, the 8th engine) is the last epoch boundary at or below the chain's tip;
    /// - (the awards and the city counters are compared by tip only: no start reads their rows. The repair checks part of the
    ///   city counters, `check_uncommitted_tables`).
    ///
    /// Cheap, so it runs at open, after every commit and after every reload.
    ///
    /// ⚠️ The chain tip is read **from the store**, not from the cached `self.tip`, because inside an apply the cache is
    /// updated after the commit.
    fn check_aligned(&self) -> Result<(), AgcStateError> {
        let chain = read_tip_in(&*self.chain)?.map(|t| t.height);
        let notes = self.notes.tip_height();
        let roots = self.roots.tip_height();
        let nullifiers = self.nullifiers.tip_height();
        let widths = self.widths.tip_height();
        let cities = self.cities.tip_height();
        let awards = self.awards.tip_height();
        // Story 8.4, D-79: the 8th engine. The Foundation's tip is the last EPOCH BOUNDARY applied, so it is aligned exactly when it
        // is the greatest multiple of the epoch length at or below the chain's tip (a purely in-memory comparison: no read).
        let foundation = self.foundation.tip_height();
        let foundation_expected = chain.map(|t| t - t % self.blocks_per_epoch);
        let widths_state = WidthWindowState::observed(chain, widths);
        if notes != chain || roots != chain || nullifiers != chain || cities != chain || awards != chain || foundation != foundation_expected || !widths_state.is_aligned() {
            return Err(AgcStateError::NotAligned(format!(
                "chain index {chain:?}, notes {notes:?}, roots {roots:?}, nullifiers {nullifiers:?}, cities {cities:?}, awards {awards:?}, foundation {foundation:?} (expected {foundation_expected:?}), widths {widths:?} \
                 (the width windows are {widths_state:?}; they are GenesisPrefill at height 0 and Filled at the chain's tip above it)"
            )));
        }
        let Some(tip) = chain else { return Ok(()) };
        // ---- contents ----
        let Some(tip_record) = record_in(&*self.chain, tip)? else {
            return Err(AgcStateError::NotAligned(format!("the chain index has no record at its own tip {tip}")));
        };
        let Some(genesis_record) = record_in(&*self.chain, 0)? else {
            return Err(AgcStateError::NotAligned("the chain index has no record for the genesis".into()));
        };
        // Story 4.8 (T7): the genesis record holds the width the windows hold for height 0 (D-38), so a database made plain and opened under the
        // preset (or the reverse, with no sentinel to say so) is not aligned, and is refused here on every open.
        if u128::from(genesis_record.block_bytes) != self.widths.prefill() {
            return Err(AgcStateError::NotAligned(format!(
                "the genesis record holds a width of {} B for height 0 and the width windows are prefilled with {} B: a plain database and a width preset were mixed",
                genesis_record.block_bytes,
                self.widths.prefill()
            )));
        }
        let matured = tip.saturating_sub(self.maturity);
        // Story 8.5: each Foundation payment appends one note leaf, counted by the account's `paid`.
        // Story 2.19: and each stage release appends one note leaf, counted by the award store's `releases_made` (a storage error
        // surfaces as itself, not as a bare leaf-count mismatch).
        let releases = self.awards.releases_made()?;
        // Story 14.8a: a two-input payment spends two nullifiers for its two leaves, so each one is counted once less.
        let two_input = tip_record.two_input_spent;
        // Story 16.38: and the network's first leaf, which belongs to the genesis (index 0).
        let expected_leaves = matured
            .checked_add(1)
            .and_then(|n| n.checked_add(self.nullifiers.count().saturating_mul(2)))
            .and_then(|n| n.checked_sub(two_input.saturating_mul(2)))
            .and_then(|n| n.checked_add(self.foundation.paid()))
            .and_then(|n| n.checked_add(releases));
        if expected_leaves != Some(self.notes.next_index()) {
            return Err(AgcStateError::NotAligned(format!(
                "the note tree holds {} leaves but the chain index and the nullifier set say {expected_leaves:?} \
                 ({matured} matured coinbases + 2 x {} nullifiers - 2 x {two_input} two-input payments + {} foundation payments + {releases} releases) at height {tip}",
                self.notes.next_index(),
                self.nullifiers.count(),
                self.foundation.paid()
            )));
        }
        let tree_root = self.notes.root()?;
        match self.roots.root_at(tip)? {
            Some(r) if r == tree_root => {},
            other => {
                return Err(AgcStateError::NotAligned(format!(
                    "the root window's root at the tip {tip} is {other:02x?} and the note tree's root is {tree_root:02x?}"
                )))
            },
        }
        Ok(())
    }

    /// The height whose coinbase note enters the tree as block `height`'s first leaf, if any (`h - M`, and only from block 1).
    /// ⭐ **The ONE statement of this rule (NFR4):** `matured_coinbase` and `blamed_payment` both read it.
    fn matured_height(&self, height: u64) -> Option<u64> {
        height.checked_sub(self.maturity).filter(|h| *h >= 1)
    }

    /// Story 9.5: whether block `height`'s first leaf is a matured coinbase note (the leaves before its payments').
    pub fn block_has_matured_leaf(&self, height: u64) -> bool {
        self.has_matured_leaf(height)
    }

    /// `true` if block `height` has a matured coinbase note as the first of its note leaves (see `matured_height`).
    fn has_matured_leaf(&self, height: u64) -> bool {
        self.matured_height(height).is_some()
    }

    /// The coinbase note of `height` (`h - M` for the block being applied), re-derived from its record.
    fn matured_coinbase(&mut self, height: u64) -> Result<Option<CoinbaseNote>, AgcStateError> {
        let Some(matured_height) = self.matured_height(height) else { return Ok(None) };
        let record = self.require_record(matured_height)?;
        let cb = record
            .coinbase
            .ok_or_else(|| AgcStateError::CorruptRecord(format!("block {matured_height} has no coinbase record")))?;
        Ok(Some(derive_coinbase_note(
            &mut self.hasher,
            &cb.pk,
            &cb.tag_field,
            u128::from(cb.amount),
            matured_height,
            self.blocks_per_epoch,
        )?))
    }

    /// **Which payment of a body of `payments` a refusal blames** (D-82 §5): `Payment { index }` names it, and a
    /// `DuplicateOutputCommitment { first, second }` names two *leaf* positions, which are mapped back to the payment whose
    /// output sits there (the leaves are `[the matured coinbase, if the next height has one]` then `out_recipient`,
    /// `out_change` of each payment in order; the block's own coinbase note comes last and is no payment). `None` if the
    /// refusal blames no payment (the matured coinbase against the block's own note, or an error of another kind). A template
    /// builder drops the blamed payment and tries again, so one payment that can never be mined does not stop every block.
    ///
    /// ⭐ Story 14.8a: `payments` and `two_input` are the body's two payment lists' lengths, and the answer is a position in BOTH, in effect order: a
    /// one-input payment `i` is `i`, a two-input payment `j` is `payments + j` (each owns two leaves, in that same order after the matured coinbase).
    pub fn blamed_payment(&self, error: &AgcStateError, payments: usize, two_input: usize) -> Option<usize> {
        let fault = |reason: &RejectReason| matches!(reason, RejectReason::Internal(_) | RejectReason::VerifierUnavailable(_));
        match error {
            // A machine fault (verifier down, internal error) is no verdict on the payment: dropping on it would empty a template
            // of valid payments during an outage.
            AgcStateError::Payment { index, reason } if *index < payments && !fault(reason) => Some(*index),
            AgcStateError::TwoInputPayment { index, reason } if *index < two_input && !fault(reason) => Some(payments + *index),
            AgcStateError::DuplicateOutputCommitment { first, second } => {
                let tip = self.tip?;
                let offset = usize::from(self.has_matured_leaf(tip.height + 1));
                let owner = |leaf: usize| leaf.checked_sub(offset).map(|l| l / 2).filter(|p| *p < payments + two_input);
                owner(*second).or_else(|| owner(*first))
            },
            _ => None,
        }
    }

    fn require_tip(&self) -> Result<Tip, AgcStateError> {
        self.tip.ok_or(AgcStateError::NotInitialised)
    }

    // ---- poison and recovery -----------------------------------------------------------------------------------

    /// Refuses, for good, once the state is poisoned. Called first by everything that can write.
    fn live(&mut self) -> Result<(), AgcStateError> {
        if self.poisoned.is_none() && self.staged.is_broken() {
            self.poison("the staging lock was poisoned by a panic while a block was half staged".into());
        }
        match &self.poisoned {
            Some(why) => Err(AgcStateError::Poisoned(why.clone())),
            None => Ok(()),
        }
    }

    /// **Poisons the state, durably and loudly** (DW-127, D-63 §3). The in-memory flag makes every later call refuse; the
    /// marker written to the store makes the *next process* refuse too (`open_with` -> `DurablyPoisoned`), because a restart
    /// that cleared the poison would serve a corrupt chain confidently over the very store that may be the cause. The marker
    /// records WHY, is never cleared by the thing that set it (only `repair_rewind`, naming a height, removes it), and the
    /// first reason wins. The write is best effort by necessity (the store may be what is failing, or the staging lock may be
    /// broken): a failure to write it is logged at `error` level and the in-memory poison stands regardless.
    ///
    /// **Story 12.28 (V12.17-2, D-219):** once the sidecar (and the store marker, if it can be written) is down, a state that has a host
    /// fires its fatal signal with exit code 115 (`DbInconsistentState`): a poisoned node that kept its peers and refused everything was
    /// the zombie D-216 describes. The poison is durable, so the supervisor must not restart it (`RestartPreventExitStatus=101 115`).
    /// The first reason wins, here and in the signal. The signal fires on EVERY path out of the write, including a broken staging lock.
    fn poison(&mut self, why: String) {
        if self.poisoned.is_some() {
            return;
        }
        self.poisoned = Some(why.clone());
        self.write_poison_marker(&why);
        if let Some(fatal) = &self.fatal {
            fatal.fire_with_code(
                format!("the AGC chain state was poisoned: {why}"),
                crate::chain_storage::chain_model_driver::FATAL_EXIT_CODE_POISONED,
            );
        }
    }

    /// Tests only (Story 12.28): `poison`, for a host test that has no way to make the store fail.
    #[cfg(test)]
    pub(crate) fn poison_for_test(&mut self, why: String) {
        self.poison(why);
    }

    /// Installs the node's fatal signal (Story 12.28); the host calls it once, on its own thread, before any command runs.
    pub fn set_fatal_signal(&mut self, fatal: std::sync::Arc<crate::chain_storage::chain_model_driver::ChainModelFatal>) {
        // Story 14.8: the payment check's verifier is in-process and cannot die, so it needs no signal (it used to be a `bb` child, D-223).
        self.fatal = Some(fatal);
    }

    /// The durable half of [`Self::poison`]: logs, writes the sidecar first and then the store marker. Best effort by necessity.
    fn write_poison_marker(&mut self, why: &str) {
        let why = why.to_string();
        log::error!(
            target: "agc::chain_state",
            "THIS CHAIN STATE IS POISONED and refuses everything until an operator repairs it: {why}. It will not start again \
             over this store; run the repair command naming a height to rewind to (AgcChainState::repair_rewind)."
        );
        // DW-166: the marker's whole purpose is to survive the thing that set it, so the SIDECAR goes first, by a mechanism
        // that shares nothing with the store (a plain file, fsynced and renamed), and from the in-memory tip: nothing here
        // reads or writes the store or takes the staging lock, so a faulty store, a full map or a broken lock cannot stop it.
        let tip_in_memory = self.tip.map(|t| t.height);
        match &self.sidecar {
            Some(sc) => {
                if let Err(e) = sc.write(&why, tip_in_memory) {
                    log::error!(
                        target: "agc::chain_state",
                        "the poison sidecar {} could not be written ({e}): only the store marker, if it can be written, will \
                         stop a restart opening this store",
                        sc.path().display()
                    );
                }
            },
            None => log::warn!(
                target: "agc::chain_state",
                "this store has no poison sidecar (it has no directory): the marker lives only in the store"
            ),
        }
        if self.staged.is_broken() {
            log::error!(target: "agc::chain_state", "the poison marker could not be written to the store: the staging lock is broken");
            return;
        }
        // Whatever was half staged is exactly what is not to be written, nor read: the marker is the only thing this batch holds.
        self.staged.discard();
        let tip_height = read_tip_in(&*self.chain).ok().flatten().map(|t| t.height);
        let marker = match bincode::serialize(&PoisonRecord { reason: why, tip_height }) {
            Ok(m) => m,
            Err(e) => {
                log::error!(target: "agc::chain_state", "the poison marker could not be encoded: {e}");
                return;
            },
        };
        let mut chain = self.staged.table(AgcTable::Chain);
        let written = chain.put(&META_POISON, &marker).map_err(StoreError::from).and_then(|()| self.staged.commit().map(|_| ()));
        if let Err(e) = written {
            self.staged.discard();
            log::error!(target: "agc::chain_state", "the poison marker could not be written to the store: {e}");
        }
    }

    /// Forgets everything staged and rebuilds the engines **and the tip** from what is on disk, all or nothing: nothing of
    /// the live state is replaced unless every part of the rebuild succeeded. The only O(window) path: a storage fault on
    /// this machine, never something a block can cause. **If it fails the state is poisoned** (D-53): the engines it
    /// would have replaced are still the half-applied ones, over a store that no longer matches them, and the caller
    /// must not carry on.
    fn reload(&mut self) -> Result<(), AgcStateError> {
        match self.try_reload() {
            Ok(()) => Ok(()),
            Err(e) => {
                let why = format!("the rebuild from the store failed: {e}");
                self.poison(why.clone());
                Err(AgcStateError::Poisoned(why))
            },
        }
    }

    fn try_reload(&mut self) -> Result<(), AgcStateError> {
        #[cfg(test)]
        if std::mem::take(&mut self.hooks.fail_reload) {
            return Err(AgcStateError::Unsupported("injected reload failure".into()));
        }
        if self.scripted {
            return Err(AgcStateError::Unsupported("a scripted chain is not reopened".into()));
        }
        self.staged.discard();
        let engines = Engines::open(&self.staged, &mut self.hasher, self.blocks_per_epoch, self.network, None)?;
        if self.staged.staged_len() > 0 {
            self.staged.commit()?;
        }
        let tip = read_tip_in(&*engines.chain)?;
        self.notes = engines.notes;
        self.roots = engines.roots;
        self.nullifiers = engines.nullifiers;
        self.widths = engines.widths;
        self.cities = engines.cities;
        self.city_keys = engines.city_keys;
        self.awards = engines.awards;
        self.foundation = engines.foundation;
        self.chain = engines.chain;
        self.tip = tip;
        #[cfg(feature = "supply-check")]
        self.supply.forget();
        // DW-126: a reload runs *because* a commit failed part-way, the one moment divergence is most likely, so it is the one
        // moment the alignment is asserted. A rebuild that comes back misaligned is a failed rebuild (and `reload` poisons).
        self.check_aligned()?;
        Ok(())
    }

    /// A failure after a block's checks passed is a fault of this machine, not of the block: the staging is forgotten and
    /// the engines rebuilt from disk. Returns the error to hand the caller: the cause if the rebuild worked, `Poisoned` if
    /// it did not.
    fn recover(&mut self, cause: AgcStateError) -> AgcStateError {
        // Already poisoned (by `commit_staged`'s alignment check, say): a rebuild cannot repair disk, and it would hide it.
        if let Some(why) = &self.poisoned {
            return AgcStateError::Poisoned(why.clone());
        }
        match self.reload() {
            Ok(()) => cause,
            Err(poisoned) => poisoned,
        }
    }

    // ---- genesis -----------------------------------------------------------------------------------------------

    /// Applies the AGC genesis of this network as **height 0**: the empty tree, empty sets, and both width windows
    /// prefilled (D-30: implicitly, as `MEDIAN_FLOOR_BYTES` at every height at or before 0, so nothing is stored for
    /// it). One atomic write. The genesis uses no Monero seed, so it records none.
    pub fn apply_genesis(&mut self) -> Result<AppliedBlock, AgcStateError> {
        self.live()?;
        if self.tip.is_some() {
            return Err(AgcStateError::AlreadyInitialised);
        }
        let genesis = get_agc_genesis_block(self.network);
        self.apply_genesis_block(genesis, get_agc_network_leaf(self.network), None)
    }

    /// The body of [`apply_genesis`](Self::apply_genesis): `genesis` as height 0 over a tree whose first leaf is `leaf`.
    fn apply_genesis_block(
        &mut self,
        genesis: AgcBlock,
        leaf: Field,
        kat: Option<&kats::KatChain>,
    ) -> Result<AppliedBlock, AgcStateError> {
        genesis.check_shape()?;
        genesis.check_body_root_for_network(self.network)?;
        let hash = genesis.hash_for_network(self.network);
        let constants = self.rules.consensus_constants(0);
        let min_target = constants.min_pow_difficulty(ALGO).as_u64();

        let result = (|| -> Result<AppliedBlock, AgcStateError> {
            self.notes.begin_block(0)?;
            // Story 16.38 (D-824 §1, DW-1024): the genesis tree is NOT empty. Its one leaf, index 0, is this network's own first leaf (a tag field of 32
            // zero bytes: no view tag, no ciphertext, nothing to find), so every network's tree passes through roots no other network's does. The root
            // check just below is the guard: a genesis whose tree does not start with its network's leaf is refused by name (`NoteRootMismatch`).
            self.notes.append_output(&mut self.hasher, leaf, [0u8; crate::validation::payment::TAG_FIELD_LEN])?;
            let root = self.notes.root()?;
            if root != genesis.header.note_root {
                self.notes.abort_block()?;
                return Err(AgcStateError::NoteRootMismatch { recomputed: root, claimed: genesis.header.note_root });
            }
            self.notes.commit_block()?;
            self.roots.push(0, root)?;
            self.nullifiers.begin_block(0)?;
            self.nullifiers.commit_block()?;
            // The roster, once, in the genesis batch (D-16): the only write to it, and its counters start at zero.
            self.cities.write_genesis_roster()?;
            // The key table, once, beside it (D-45 item 4, Story 5.1a): the only write to it, in the same batch.
            // (The manifest's scripted chain holds its keys in memory already, and brings its own signer set.)
            if kat.is_none() {
                self.city_keys.write_genesis_keys()?;
            }
            // The Foundation account, once, beside them (Story 8.3, D-79): balance zero and the signer set; no block ever writes it.
            match kat {
                Some(kat) => self.foundation.write_set(kat.signers.clone())?,
                None => self.foundation.write_genesis()?,
            }
            self.cities.begin_block(0)?;
            // Story 8.4: the genesis block is the first epoch boundary: the first mint, BEFORE the first decay (`mechanisms.md` §6.2).
            // (The manifest's scripted chain gives its city collected demurrage and opens its cap, so that it can hold an award from block 1.)
            if let Some(kat) = kat {
                self.cities.credit(kat.city, phase1_math::COIN.saturating_mul(1_000))?;
            }
            stage_epoch_boundary(&mut self.foundation, &mut self.cities, 0)?;
            if let Some(kat) = kat {
                self.cities.open_epoch(kat.city, 0)?;
            }
            self.cities.commit_block()?;
            self.awards.begin_block(0)?;
            self.awards.commit_block()?;
            let record = ChainRecord {
                hash: fixed(&hash),
                timestamp: genesis.header.timestamp.as_u64(),
                target_difficulty: min_target,
                adjusted_target: min_target,
                generated_after: 0,
                accumulated_difficulty: u128::from(min_target),
                // The width the windows hold for height 0 (D-30's prefill), not the genesis block's own length.
                block_bytes: u64::try_from(self.widths.prefill()).unwrap_or(u64::MAX),
                coinbase: None,
                seed: None,
                seed_first_seen: false,
                first_index: 0,
                leaf_count: 0,
                public_notes: Vec::new(),
                two_input_spent: 0,
            };
            self.write_record(0, &record)?;
            // Story 4.8 (T7, D-822 Q-1 condition 4): a preset chain marks its width table in the genesis batch; a plain chain writes nothing.
            self.widths.stage_preset_sentinel()?;
            let writes = self.commit_staged()?;
            Ok(AppliedBlock {
                height: 0,
                hash,
                note_root: root,
                leaves_appended: 0,
                coinbase_amount: 0,
                width_penalty: 0,
                writes,
            })
        })();
        match result {
            Ok(applied) => {
                self.tip = Some(Tip { height: 0, hash });
                Ok(applied)
            },
            Err(e) => Err(self.recover(e)),
        }
    }

    // ---- applying a block --------------------------------------------------------------------------------------

    /// Applies a block received as **bytes**. In this order, each step before anything dearer: the whole-length bound (O(1), from the
    /// input's length and the width windows), then the header is decoded, the exact cap on the fee weight is judged (the length of what
    /// follows the header, Story 17.18), and the header is authenticated (its proof of work included),
    /// **and only then is the body decoded** — so a block that is too big, or has a wrong proof of work or `prev_hash`,
    /// costs its sender no payment decode and no proof verification (I-10: a decode of up to the 2^29 B ceiling must not
    /// be free to an unauthenticated sender). The decoded block's length is then checked equal to the input's: one encoding, so one
    /// weight per block, whichever way it arrived.
    pub fn apply_block_bytes(&mut self, bytes: &[u8]) -> Result<AppliedBlock, AgcStateError> {
        self.live()?;
        self.require_tip()?;
        let (header, rest) = self.check_received_bytes(bytes)?;
        // DW-112, **before anything is paid for**: the list is asked first, as the legacy validator asks
        // `check_not_bad_block` first, keyed on the header *and the exact bytes of the body* (`BadBlockKey`).
        let key = BadBlockKey::of_bytes(fixed(&header.hash_for_network(self.network)), rest);
        self.check_not_bad_block(&key)?;
        let key = Some(key);
        let facts = self.authenticate_header(&header)?;
        // From here the proof of work has cleared: a refusal that is a verdict on the block is remembered.
        let outcome = (|| {
            let block = AgcBlock::decode_body(header, rest)?;
            let decoded = block.encoded_len()? as u128;
            if decoded != bytes.len() as u128 {
                return Err(AgcStateError::WeightMismatch { decoded, bytes: bytes.len() as u128 });
            }
            let weight = block.fee_weight()? as u128;
            Ok((block, weight))
        })();
        let (block, weight) = self.note_refusal(&key, outcome)?;
        let applied = self.apply_authenticated(&block, weight, facts);
        self.note_refusal(&key, applied)
    }

    /// **DW-112: the bad-block list is asked first** (the legacy validator's own first check, `check_not_bad_block`): one
    /// hash over what the sender already sent and one lookup, before the proof of work, a decode or a payment is paid for.
    fn check_not_bad_block(&self, key: &BadBlockKey) -> Result<(), AgcStateError> {
        if self.bad_blocks.contains(&key.digest) {
            return Err(AgcStateError::BadBlock { hash: key.header_hash });
        }
        Ok(())
    }

    /// The key of a decoded block, and the list asked about it (`None`: it cannot be keyed, so it is neither checked nor
    /// listed). Hashes the block's proof bytes once, which is linear in what its sender sent.
    fn key_and_check(&self, block: &AgcBlock) -> Result<Option<BadBlockKey>, AgcStateError> {
        let key = BadBlockKey::of_body(fixed(&block.header.hash_for_network(self.network)), &block.body);
        if let Some(key) = &key {
            self.check_not_bad_block(key)?;
        }
        Ok(key)
    }

    /// DW-112: remembers a refusal that is a verdict on the block (`AgcStateError::is_the_blocks_fault`), **from this node's
    /// own judgement only**, and passes the result through. Called only after the block's proof of work cleared, so every
    /// entry stands for work somebody paid. A machine fault (storage, a poisoned state, a verifier that was down) is not a
    /// verdict and is not listed. A block that cannot be keyed (`None`: a payment the wire layout cannot hold) is never
    /// listed, and was refused before any proof was looked at.
    ///
    /// ⭐ **D-86 closed DW-112 in code.** `body_root` now chains every payment's transaction id, proof bytes included, so a
    /// proof-variant of a refused block is a different header and needs fresh proof of work: there is no "same header,
    /// another proof" for a hint to chase, and the interim `FailureHint` (D-82) is gone with the residual it half-covered.
    fn note_refusal<T>(&self, key: &Option<BadBlockKey>, result: Result<T, AgcStateError>) -> Result<T, AgcStateError> {
        if let (Err(e), Some(key)) = (&result, key.as_ref()) {
            if e.is_the_blocks_fault() {
                self.bad_blocks.insert(key.digest);
            }
        }
        result
    }

    /// Applies a block already decoded (by a caller that did the decode itself): the same steps, in the same order, with
    /// the block's weight its fee weight (the same number the bytes path reads).
    pub fn apply_block(&mut self, block: &AgcBlock) -> Result<AppliedBlock, AgcStateError> {
        self.live()?;
        self.require_tip()?;
        // Story 17.20: the weight below is a function of the header's version, so the version is judged first (a bad version is the header's refusal).
        self.check_header_version(&block.header)?;
        let weight = block.fee_weight()? as u128;
        self.check_byte_cap(weight, block.encoded_len()? as u128)?;
        let key = self.key_and_check(block)?;
        let facts = self.authenticate_header(&block.header)?;
        let applied = self.apply_authenticated(block, weight, facts);
        self.note_refusal(&key, applied)
    }

    /// Applies a block whose header `validate_branch` has **already** authenticated, proof of work included, against exactly
    /// the state this apply finds (D-55 §2: a branch block's proof of work is verified once, not twice). Everything that
    /// depends on state the header check could not know (the byte cap, which reads the width windows as of the parent, the
    /// body, the payments) still runs here.
    fn apply_prechecked(&mut self, block: &AgcBlock, facts: HeaderFacts) -> Result<AppliedBlock, AgcStateError> {
        self.live()?;
        let tip = self.require_tip()?;
        // The precondition by name (D-56): this entry point skips the header's own height check, so it states the one it
        // relies on instead of leaving it to `reorg`'s control flow.
        if block.header.height != tip.height + 1 {
            return Err(AgcStateError::WrongHeight { tip: tip.height, got: block.header.height });
        }
        let weight = block.fee_weight()? as u128;
        let whole = block.encoded_len()? as u128;
        // The header's proof of work cleared in `validate_branch`, so a refusal here is listed like any other (DW-112). The
        // list was asked in `validate_branch` already, for every block of the branch, before any of it was written.
        let key = BadBlockKey::of_body(fixed(&block.header.hash_for_network(self.network)), &block.body);
        let capped = self.check_byte_cap(weight, whole);
        self.note_refusal(&key, capped)?;
        let applied = self.apply_authenticated(block, weight, facts);
        self.note_refusal(&key, applied)
    }

    /// One height's timestamp, target and adjusted target: from the chain index up to `fork`, and from `branch` (a reorg's
    /// pre-check judging a branch before any of it is written) above it. For an ordinary apply `fork == parent` and `branch`
    /// is empty, so this is the chain index alone.
    fn sample_at(&self, h: u64, fork: u64, branch: &[WindowSample]) -> Result<WindowSample, AgcStateError> {
        if h <= fork {
            let r = self.require_record(h)?;
            Ok(WindowSample { timestamp: r.timestamp, target: r.target_difficulty, adjusted: r.adjusted_target })
        } else {
            usize::try_from(h - fork - 1)
                .ok()
                .and_then(|i| branch.get(i).copied())
                .ok_or(AgcStateError::MissingRecord(h))
        }
    }

    // ⛔ DW-115 (Story 2.6i): this and the legacy walk (`blockchain_database::target_difficulty_for_next_block`) are two
    // implementations of one rule and are NOT merged: their shared tail is `new_target_difficulty` -> `add_back` ->
    // `calculate_pair`, three calls with no logic of their own, and the rest (the sampler, and the legacy backoff replay) reads
    // a different store. They are held together by `agc_state_target_for_equals_the_legacy_difficulty_walk_at_every_height`.
    //
    /// The difficulty a block on top of `parent` must clear, from the chain's own LWMA window (the last
    /// `difficulty_block_window + 1` headers' timestamps and targets), exactly the window the legacy path builds from its
    /// database; `fork` and `branch` as in [`sample_at`](Self::sample_at).
    fn target_for(&self, parent: u64, fork: u64, branch: &[WindowSample]) -> Result<AdjustedTarget, AgcStateError> {
        let height = parent + 1;
        let constants = self.rules.consensus_constants(height);
        let capacity = constants.difficulty_block_window().saturating_add(1);
        let mut window: TargetDifficultyWindow = self
            .rules
            .new_target_difficulty(ALGO, height)
            .map_err(AgcStateError::Unsupported)?;
        let first = parent.saturating_sub(capacity - 1);
        for h in first..=parent {
            let sample = self.sample_at(h, fork, branch)?;
            let target = Difficulty::from_u64(sample.target)
                .map_err(|e| AgcStateError::CorruptRecord(format!("target at {h}: {e}")))?;
            let adjusted = Difficulty::from_u64(sample.adjusted)
                .map_err(|e| AgcStateError::CorruptRecord(format!("adjusted target at {h}: {e}")))?;
            window.add_back(EpochTime::from(sample.timestamp), target, adjusted);
        }
        Ok(window.calculate_pair(constants.min_pow_difficulty(ALGO), constants.max_pow_difficulty(ALGO)))
    }

    /// **Story 19.11b: the difficulty the NEXT block's proof of work must clear**: the adjusted target `target_for` gives the block on top of the tip,
    /// the very value the header check compares the achieved difficulty with. A read; it changes no rule.
    pub fn next_target_difficulty(&self) -> Result<u64, AgcStateError> {
        let tip = self.require_tip()?;
        Ok(self.target_for(tip.height, tip.height, &[])?.adjusted.as_u64())
    }

    /// The height `seed` was first seen at **as of `fork`** plus what the branch has already used: an index entry above
    /// `fork` belongs to a block a reorg is about to rewind and counts as never seen, and a seed the branch itself first uses
    /// at some height counts from there. For an ordinary apply `fork` is the tip and the branch is empty.
    fn seed_height_on(&self, seed: &[u8], fork: u64, branch_seeds: &[(Vec<u8>, u64)]) -> Result<Option<u64>, AgcStateError> {
        if let Some(b) = self.chain.get(&seed_key(seed))? {
            let h = u64::from_be_bytes(
                b.try_into().map_err(|_| AgcStateError::CorruptRecord("seed height was not 8 bytes".into()))?,
            );
            if h <= fork {
                return Ok(Some(h));
            }
        }
        Ok(branch_seeds.iter().find(|(s, _)| s == seed).map(|(_, h)| *h))
    }

    /// **Story 19.7: the "now" the future time limit is read against: the system clock.** Only a `cfg(test)` build of this crate can plant
    /// another one (`TestHooks::clock`). The field and the branch that reads it do not exist in any other build: `cfg(test)` is set by the
    /// test harness alone, never by a cargo feature or a build profile, so no release binary has a clock that can be set at run time.
    fn header_clock(&self) -> EpochTime {
        #[cfg(test)]
        if let Some(secs) = self.hooks.clock {
            return EpochTime::from(secs);
        }
        EpochTime::now()
    }

    /// Step 1 for the next block on the tip: everything the header alone can be checked for, **before any body is decoded**.
    fn authenticate_header(&self, header: &AgcBlockHeader) -> Result<HeaderFacts, AgcStateError> {
        let tip = self.require_tip()?;
        self.authenticate_header_on(header, tip.height, tip.hash, tip.height, &BranchSoFar::default())
    }

    /// **Story 17.20: the header's version, by the schedule and by the table.** The version must be in the range the constants schedule for the header's
    /// height (the inherited check), AND have a list-set table entry (`lists::resolve`): a version with no entry has no `body_root` and no wire layout, so
    /// it is refused here, by name, with the other cheap header checks and BEFORE any body, weight or proof of work is consulted. (The schedule and the
    /// table must agree: `list_set_every_version_a_network_can_schedule_has_an_entry` tests it for every network.)
    fn check_header_version(&self, header: &AgcBlockHeader) -> Result<(), AgcStateError> {
        let constants = self.rules.consensus_constants(header.height);
        check_blockchain_version(constants, header.version)?;
        crate::blocks::agc_block::lists::resolve(header.version)?;
        Ok(())
    }


    /// Step 1 on top of `parent` (a block at `parent_height` with `parent_hash`), against the chain index up to `fork` and
    /// `branch` above it. **The one implementation of the header checks**: an ordinary apply calls it with `fork == parent`
    /// and an empty branch, and a reorg's pre-check (`validate_branch`) calls it for every block of the new branch, so what a
    /// reorg judges before its first delete is exactly what the apply would judge after it (D-55 §2: *nothing is destroyed
    /// until the replacement has passed every check that could refuse it*).
    ///
    /// The functions are the legacy header validator's own, reached through [`HeaderFields`]. The cheap checks come first
    /// and the proof of work, the expensive one, comes last.
    fn authenticate_header_on(
        &self,
        header: &AgcBlockHeader,
        parent_height: u64,
        parent_hash: FixedHash,
        fork: u64,
        branch: &BranchSoFar,
    ) -> Result<HeaderFacts, AgcStateError> {
        if header.height != parent_height.saturating_add(1) {
            return Err(AgcStateError::WrongHeight { tip: parent_height, got: header.height });
        }
        let view = AgcHeaderView::new(header, self.network);
        let constants = self.rules.consensus_constants(header.height);

        self.check_header_version(header)?;
        check_height(&view, parent_height)?;
        check_prev_hash(&view, parent_hash)?;

        // The timestamps of the (at most) `median_timestamp_count` parents: the legacy window.
        let count = (constants.median_timestamp_count() as u64).min(header.height);
        let mut timestamps = Vec::with_capacity(count as usize);
        for h in (header.height - count)..header.height {
            timestamps.push(EpochTime::from(self.sample_at(h, fork, &branch.samples)?.timestamp));
        }
        check_header_timestamp_greater_than_median(&view, &timestamps)?;
        // A stamp may not go back further than a stamp may run ahead: without this a majority stamps the same hours again in every
        // difficulty window and holds the target at its floor.
        check_header_timestamp_not_far_below_highest(&view, &timestamps, constants.future_time_limit_seconds())?;
        check_timestamp_ftl(&view, &self.rules, self.header_clock())?;
        check_pow_data(&view, constants)?;

        // The seed's age against this chain's own seed index. One read, no cryptography, so it comes before the proof of
        // work it would otherwise be paid for. (Its *length* is not judged: that is the legacy validator's concern and no
        // rule of this path; the key is fixed-width whatever the length, `seed_key`.)
        let monero = MoneroPowData::from_header(&view, &self.rules).map_err(ValidationError::from)?;
        let seed = monero.randomx_key.to_vec();
        let seed_height = self.seed_height_on(&seed, fork, &branch.seeds)?;
        // `check_seed_age` (shared with the legacy path) reads 0 as "never seen"; the genesis uses no seed, so no real
        // seed is first seen at 0 and the two readings cannot meet.
        check_seed_age(&view, seed_height.unwrap_or(0), constants)?;

        // The proof of work, against the difficulty this height owes: the expensive header check, last.
        let target = self.target_for(parent_height, fork, &branch.samples)?;
        let achieved = self.verify_pow_once(header, &view, target, &seed, fork)?;

        Ok(HeaderFacts {
            timestamp: header.timestamp.as_u64(),
            target: achieved.target().as_u64(),
            adjusted: achieved.adjusted_target().as_u64(),
            seed,
            seed_is_new: seed_height.is_none(),
        })
    }

    /// Story 12.2 (D-55 §B.3): the proof of work of `header` against `target`, **measured once per header however many doors it passes**.
    ///
    /// A header already in the verified set is judged from its recorded achieved difficulty (an integer comparison against THIS
    /// branch's target: two branches judge one header against two targets). Otherwise, if its `seed` is new to the chain and no VM for
    /// it is cached, the cheap merge-mining checks run, the request passes the seed budget (`pow_gate.rs`: a credit, else the node-wide bucket), then the RandomX hash is computed, and the achieved
    /// difficulty is recorded only if it cleared `target`. `fork` is the height at which the header's branch leaves this chain (its parent
    /// for an ordinary apply): it decides nothing about the header, only whether the build it cost is given back (Story 19.4c).
    fn verify_pow_once(
        &self,
        header: &AgcBlockHeader,
        view: &AgcHeaderView<'_>,
        target: AdjustedTarget,
        seed: &[u8],
        fork: u64,
    ) -> Result<crate::proof_of_work::AchievedTargetDifficulty, AgcStateError> {
        let hash = header.hash_for_network(self.network);
        let cached = self.verified.lock().unwrap_or_else(|e| e.into_inner()).get(&hash);
        if let Some(a) = cached {
            let achieved = Difficulty::from_u64(a)
                .map_err(|e| AgcStateError::CorruptRecord(format!("a cached achieved difficulty {a}: {e}")))?;
            return Ok(check_achieved_difficulty(view, target, achieved)?);
        }
        let origin = self.origin.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // The VM for a seed the chain has never seen is the dear step (a 256 MiB cache, built on the host's one thread; since Story 19.5 the
        // factory's lock is not held across it): admitted before it is built. A seed whose VM is already cached builds nothing and is free.
        let mut admitted = false;
        // Story 18.12 (DR-8): EVERY build for a key that is not the pinned one is charged, a key the chain has seen before included (its machine
        // may have been evicted, and a rebuild costs the same 256 MiB cache): whether the chain has seen the key no longer waives the charge.
        if !self.randomx.contains(seed).unwrap_or(false) && !self.randomx.is_pinned(seed).unwrap_or(false) {
            // Story 12.16: the cheap merge-mining checks (tag, aux-chain binding, coinbase parse, merkle root: no RandomX) come BEFORE any
            // token or credit is spent, so a header that fails them costs the sender's budget nothing and builds nothing.
            verify_header_at_rules_height(view, &self.aux_chain_id, &self.rules, view.height()).map_err(ValidationError::from)?;
            self.seeds.admit(origin.as_deref(), seed, std::time::Instant::now()).map_err(|why| AgcStateError::SeedNotAdmitted {
                reason: match why {
                    SeedRefusal::NodeBudget => "the sender holds no build credit and the node's new-seed budget is spent",
                },
            })?;
            admitted = true;
        }
        #[cfg(test)]
        self.hooks.pow_verifications.set(self.hooks.pow_verifications.get() + 1);
        // AGC accepts Monero-merge-mined RandomX only (Story 2.2): there is no other algorithm to measure.
        let measured = monero_randomx_difficulty(view, &self.randomx, &self.aux_chain_id, &self.rules).map_err(ValidationError::from)?;
        let achieved = match check_achieved_difficulty(view, target, measured) {
            Ok(a) => a,
            Err(e) => {
                // An admitted build that ended below the target: the work was not done. The credit is burned here and the sender is
                // banned by the caller's ordinary bad-proof-of-work class (push and sync alike).
                if let (true, Some(id)) = (admitted, origin.as_deref()) {
                    self.seeds.burn(id);
                }
                return Err(e.into());
            },
        };
        self.verified.lock().unwrap_or_else(|e| e.into_inner()).insert(hash, measured.as_u64());
        // Story 19.9 (DW-2292): a Monero version this release does not know is worth the operator's eye (node policy, no verdict), and is
        // noted only HERE, once the work has cleared the target: a header refused for its seed budget or for low work takes no warning slot.
        // The Monero header is the first field of `pow_data`. The parsed `MoneroPowData` is not in hand here (`monero_randomx_difficulty`
        // returns only the difficulty), so the header is decoded again; the `Err` arm is unreachable, because `monero_randomx_difficulty` just
        // decoded this same prefix of these same bytes to measure the work, and it is ignored rather than unwrapped only so no panic is added.
        let pow_bytes = tari_utilities::ByteArray::as_bytes(&crate::blocks::HeaderFields::pow(view).pow_data);
        if let Ok(monero_header) = <monero::BlockHeader as monero::consensus::Decodable>::consensus_decode(&mut &pow_bytes[..]) {
            crate::proof_of_work::monero_rx::note_unknown_monero_version(monero_header.major_version.0);
        }
        // Story 12.16: a header above our previous tip whose proof of work verified for the first time (it was not in the verified set
        // above) earns the sender that delivered it one build credit. Replaying it earns nothing while it stays in that set: the next look is
        // a cache hit. After a restart, or once newer entries have pushed it out, it is measured, and can earn, again (DW-1907).
        // Story 19.4c (D-905): so does a header at or below the tip whose build was admitted and charged above, on a branch this node could
        // switch to (it forks no deeper than the rewind bound and not below the rewind floor): the sender gets the credit back, so a heavier
        // branch with changing keys is not held to the budget's refill rate.
        if let Some(id) = origin.as_deref() {
            // A tip that cannot be read earns nothing: an unreadable store must not hand out credits.
            if let Ok(tip) = self.tip_height() {
                let tip = tip.unwrap_or(0);
                let refunded = admitted && tip.saturating_sub(fork) <= self.max_rewind_depth && fork >= self.rewind_floor();
                if header.height > tip || refunded {
                    self.seeds.earn(id);
                }
            }
        }
        Ok(achieved)
    }

    /// **Story 12.2:** who the next command came from: the sending peer's node id, or `None` for this node's own work. The host sets it
    /// around every command a peer can cause (a push, a header check) and clears it after, so a never-seen RandomX seed is charged to
    /// the right peer's budget. Starts a new command: the seed budget's refusal memo is cleared.
    pub fn set_origin(&self, origin: Option<Vec<u8>>) {
        *self.origin.lock().unwrap_or_else(|e| e.into_inner()) = origin;
        self.seeds.begin_command();
    }

    /// **Story 12.26 (D-219 §1):** this node dialled `peer` (or `force_sync_peers` or `pinned_peers` names it): its seed credits live in the
    /// reserved outbound set, which no inbound relay can flush.
    pub fn mark_outbound_peer(&self, peer: &[u8]) {
        self.seeds.mark_outbound(peer);
    }

    /// **Story 27.8:** the peers the operator named: the last build of the dialled peers' allowance is theirs (`SeedAdmission::set_named`).
    pub fn set_named_peers(&self, peers: Vec<Vec<u8>>) {
        self.seeds.set_named(peers);
    }

    /// Tests only (Story 12.26): the reserved outbound seed-credit slots held.
    #[cfg(test)]
    pub(crate) fn outbound_slots_for_test(&self) -> usize {
        self.seeds.outbound_len()
    }

    /// **Story 12.2:** [`set_origin`](Self::set_origin) for the length of a scope: the returned guard clears the origin when it drops, on
    /// every exit including a panic, so a stale sender is never left charging the next command. It holds shared handles, not a borrow of
    /// the state, so the command it scopes may take `&mut self`.
    pub fn origin_scope(&self, origin: Option<Vec<u8>>) -> OriginScope {
        self.set_origin(origin);
        OriginScope { origin: self.origin.clone(), seeds: self.seeds.clone() }
    }

    /// Story 12.2: the verifier's RandomX factory (the one `max_randomx_vms` sizes), so a status or a test can read its slots.
    pub fn randomx_factory(&self) -> &RandomXFactory {
        &self.randomx
    }

    /// Story 12.2: how many headers' proofs of work the engine remembers having measured.
    pub fn verified_header_count(&self) -> usize {
        self.verified.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// **Story 9.10 (D-139): the most FEE WEIGHT a block at `tip + 1` may have**, `max_block_bytes(M)` (Story 17.18: the header is not in
    /// it; the same number `check_byte_cap` holds an apply to). ⛔ Not a bound on a received block's length: a check made from bytes
    /// before a decode reads [`max_whole_block_bytes`](Self::max_whole_block_bytes).
    pub fn max_block_bytes(&self) -> Result<u128, AgcStateError> {
        self.readable()?;
        Ok(self.widths.max_block_bytes()?)
    }

    /// **Story 17.18: the most WHOLE bytes a valid block at `tip + 1` can take** (`blocks::agc_block::max_whole_block_bytes`: the cap on
    /// the fee weight plus the largest header, never above the ceiling): what a received block's length is checked against before anything
    /// is decoded.
    pub fn max_whole_block_bytes(&self) -> Result<u128, AgcStateError> {
        Ok(max_whole_block_bytes(self.max_block_bytes()?))
    }

    /// **The block's two size rules** (Story 17.18), with `M` the effective median as of the parent: the FEE WEIGHT is at most
    /// `max_block_bytes(M)`, and the WHOLE encoding is at most the absolute ceiling, whatever the header.
    fn check_byte_cap(&self, fee_weight: u128, whole: u128) -> Result<(), AgcStateError> {
        check_block_size(fee_weight, whole, self.widths.max_block_bytes()?)
    }

    /// **The size rules on a block received as bytes, each at the first moment it can be judged** (I-10): the whole length against
    /// [`max_whole_block_bytes`](Self::max_whole_block_bytes) from the length alone, then, the header alone decoded, the two exact rules
    /// (the fee weight is the length of what follows the header). No payment is read. The one function the apply, the bad-block lookup and
    /// the host's gate share.
    fn check_received_bytes<'a>(&self, bytes: &'a [u8]) -> Result<(AgcBlockHeader, &'a [u8]), AgcStateError> {
        let whole = bytes.len() as u128;
        let max_whole = self.max_whole_block_bytes()?;
        if whole > max_whole {
            return Err(AgcStateError::OverTheByteCap { bytes: whole, max: max_whole });
        }
        let (header, rest) = AgcBlock::decode_header(bytes)?;
        self.check_byte_cap(rest.len() as u128, whole)?;
        Ok((header, rest))
    }

    /// Whether the bytes of a block pass the size rules an apply would ask them first (the host's gate: an over-cap block is no ban).
    pub(crate) fn received_bytes_within_caps(&self, bytes: &[u8]) -> bool {
        self.check_received_bytes(bytes).is_ok()
    }

    /// The block's money, derived **once**: the reward from Monero's rule over what has been minted so far (O(1), from the
    /// parent's running total), the width penalty and the coinbase amount `R + fees - P` for a body of `fees` and fee weight
    /// `weight`. The reward and the new running total both come from this one value.
    fn economics(&self, prev: &ChainRecord, fees: u128, weight: u128) -> Result<Economics, AgcStateError> {
        let reward = phase1_math::block_reward(prev.generated_after);
        let m = self.widths.effective_median()?;
        // Story 2.6c: the consensus manager's coinbase call site (`R + fees - P`, with `P <= C1 * (W - M)` asserted), the
        // one place both managers reach the arithmetic, not a second copy of it here.
        let coinbase = self.rules.calculate_agc_coinbase(reward, fees, weight, m).map_err(|e| match e {
            AgcCoinbaseError::FeesBelowPenalty { fees, penalty } => AgcStateError::FeesBelowWidthPenalty { fees, penalty },
            other => AgcStateError::Coinbase(other),
        })?;
        Ok(Economics { reward, penalty: coinbase.penalty, amount: coinbase.amount })
    }

    /// **No two payments of one block carry one nullifier.** A pure function of the body, so it is also one of the checks a
    /// reorg can make before its first delete (D-63 §2, bound 3): `validate_branch` and `plan_block` call this one function,
    /// so the refusal and the commit cannot disagree about it.
    ///
    /// ⭐ **Story 14.8a (I-11): ONE pass over BOTH payment lists**, in effect order (the one-input payments' nullifiers, then each two-input payment's a
    /// and b), into one set: a nullifier spent twice inside a transaction, inside a list, or across the two lists is the same refusal.
    fn check_distinct_nullifiers(body: &AgcBlockBody) -> Result<(), AgcStateError> {
        let mut nullifiers = HashSet::with_capacity(body.payments.len() + 2 * body.two_input_payments.len());
        for (index, nf) in body.spent_nullifiers().enumerate() {
            if !nullifiers.insert(nf) {
                return Err(AgcStateError::DuplicateNullifierInBlock { index });
            }
        }
        Ok(())
    }

    /// The block's payment fees, both lists.
    fn total_fees(body: &AgcBlockBody) -> u128 {
        body.payments.iter().map(|p| u128::from(p.fee)).sum::<u128>() + body.two_input_payments.iter().map(|p| u128::from(p.fee)).sum::<u128>()
    }

    /// **The pure part of judging a block's Mechanism 3 items** (Story 2.18, 9.1): everything that is a function of the block and the
    /// frozen key table alone, so a reorg can run it BEFORE its rewind (`authenticate_branch`) and `judge_items` runs the very
    /// same function. In consensus order (`design.md` §2): the D-130 COUNT limits first (a block of thousands of awards is refused
    /// before one signature is checked, I-10), then each award's shape (which holds `MIN_AWARD_TOTAL`) and ONE signature against its
    /// own city's key, no `C` repeated inside the block, then each cancellation's signature. It reads no counter and no award
    /// row. All the count limits that the list contents alone decide run FIRST, before any signature; the exact per-city count of
    /// stage actions (their city is the award's), the byte budget (it needs the effective median) and the expiry window need state
    /// and are in `judge_items` (the budget runs before this function there, being cheaper than a signature).
    fn check_items_pure(&self, body: &AgcBlockBody, sigs: SigCheck<'_>) -> Result<(), AgcStateError> {
        use phase1_math::{MAX_AWARDS_PER_BLOCK, MAX_AWARDS_PER_CITY_PER_BLOCK, MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK};
        if body.awards.len() > MAX_AWARDS_PER_BLOCK {
            return Err(AgcStateError::Item {
                kind: "award",
                index: MAX_AWARDS_PER_BLOCK,
                reason: "more than MAX_AWARDS_PER_BLOCK new awards in one block",
            });
        }
        let mut per_city: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
        for (index, award) in body.awards.iter().enumerate() {
            let n = per_city.entry(award.terms.city).or_insert(0);
            *n += 1;
            if *n > MAX_AWARDS_PER_CITY_PER_BLOCK {
                return Err(AgcStateError::Item {
                    kind: "award",
                    index,
                    reason: "more than MAX_AWARDS_PER_CITY_PER_BLOCK awards for one city in one block",
                });
            }
        }
        per_city.clear();
        for (index, cancel) in body.cancels.iter().enumerate() {
            let n = per_city.entry(cancel.terms.city).or_insert(0);
            *n += 1;
            if *n > MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK {
                return Err(AgcStateError::Item {
                    kind: "cancellation",
                    index,
                    reason: "more than MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK (8) stage actions and cancellations for one city in one block",
                });
            }
        }
        // A stage action's city is its award's, which is state; but every action on ONE `C` is for one city, so more than the
        // per-city limit on one `C` is over the limit whatever the state (the exact per-city count is `judge_items`'s).
        let mut per_c: std::collections::HashMap<[u8; 32], usize> = std::collections::HashMap::new();
        for (index, action) in body.stage_actions.iter().enumerate() {
            let c = match action {
                StageAction::Sync { c, .. } | StageAction::Release { c, .. } => *c,
            };
            let n = per_c.entry(c).or_insert(0);
            *n += 1;
            if *n > MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK {
                return Err(AgcStateError::Item {
                    kind: "stage action",
                    index,
                    reason: "more than MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK (8) stage actions and cancellations for one city in one block",
                });
            }
        }
        let mut seen = HashSet::with_capacity(body.awards.len());
        for (index, award) in body.awards.iter().enumerate() {
            let terms = &award.terms;
            terms.validate_shape().map_err(|reason| AgcStateError::Item { kind: "award", index, reason })?;
            // Story 23.3 (DW-1571): a `(city, C)` already in this block is refused BEFORE its signature is checked, so a repeat with a junk SLH-DSA half
            // costs a set lookup and not an SLH-DSA verify.
            if !seen.insert((terms.city, terms.commitment)) {
                return Err(AgcStateError::Item { kind: "award", index, reason: "duplicate C" });
            }
            if !sigs.verify(&self.city_keys, terms.city, &terms.digest(&self.genesis_id()), &award.signature)? {
                return Err(AgcStateError::Item {
                    kind: "award",
                    index,
                    reason: "the signature does not verify under the city's own key",
                });
            }
        }
        for (index, cancel) in body.cancels.iter().enumerate() {
            let t = &cancel.terms;
            if !sigs.verify(&self.city_keys, t.city, &t.digest(&self.genesis_id()), &cancel.signature)? {
                return Err(AgcStateError::Item {
                    kind: "cancellation",
                    index,
                    reason: "the signature does not verify under the city's own key",
                });
            }
        }
        Ok(())
    }

    /// **The block's Mechanism 3 items, judged before anything is staged** (Story 2.18, 9.1, D-127 §3.2; precedent
    /// [`judge_foundation_payments`]). Returns their total fee, which joins the block's fees.
    ///
    /// The ordinary engines (`CityCounters`, `AwardStore`: ONE implementation of every rule) run over SCRATCH views of their
    /// tables (`OverlayKvStore`: reads fall through to the state as of the parent, writes stay in memory) and are dropped, so
    /// this changes nothing. The scratch replays exactly what [`stage_and_commit`](Self::stage_and_commit) does to a city before
    /// its items: the epoch opens FIRST if this block is the first of its epoch, then the block's credits (the Foundation's
    /// spill at a boundary, each payment's `owed`), then (Story 9.1) the lazy PRUNE of the touched cities' award rows. A city's
    /// row depends on nobody else's, so a city is replayed the first time an item or a prune needs it. Then the items, in
    /// consensus order: awards, then stage actions (syncs and releases), then cancellations. Each pays
    /// `FEE_PRICE_PER_BYTE x its wire size` from its city's treasury under R-14 and the epoch's cap (D-128).
    ///
    /// Story 9.1 adds the limits that need state (the pure ones are in [`check_items_pure`](Self::check_items_pure)): the items'
    /// bytes against `M3_BLOCK_SHARE` of the effective median as of the parent, and `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK` for the
    /// stage actions, whose city is the award's. The expiry window is a rule of registration itself.
    ///
    /// A rule's refusal is `AgcStateError::Item` (the block's fault). A storage or corruption failure stays the machine's.
    fn judge_items(&mut self, height: u64, body: &AgcBlockBody) -> Result<JudgedItems, AgcStateError> {
        if body.awards.is_empty() &&
            body.stage_actions.is_empty() &&
            body.cancels.is_empty() &&
            body.foundation_payments.is_empty() &&
            body.term_items.is_empty()
        {
            return Ok(JudgedItems { fee: 0, touched: None, releases: Vec::new() });
        }
        // D-130: Mechanism 3's items share at most M3_BLOCK_SHARE of the median width with each other; payments keep the rest.
        // The cheapest check comes first, before one signature is verified (I-10).
        // Story 8.7d (D-206): the Foundation's payments are the fourth list inside the SAME budget. Where its flat floor governs, that is more than 5 % (DW-1653).
        // Story 10.2 (D-215): and so are the Foundation's term decision's items, the fifth list.
        // Each list's encoding carries its count; the five counts are `EMPTY_LISTS_WIRE_BYTES`, which the budget does not charge.
        let item_bytes = (body
            .awards_encoded_len()
            .saturating_add(body.stage_actions_encoded_len())
            .saturating_add(body.cancels_encoded_len())
            .saturating_add(body.foundation_encoded_len())
            .saturating_add(body.term_encoded_len()))
        .saturating_sub(crate::blocks::agc_block::EMPTY_LISTS_WIRE_BYTES) as u128;
        if item_bytes > phase1_math::m3_block_budget(self.widths.effective_median()?) {
            return Err(AgcStateError::Item {
                kind: "items",
                index: 0,
                reason: "the Mechanism 3 items, the Foundation's payments and the term decision's items take more than M3_BLOCK_SHARE (5%) of the median block width (and more than M3_BLOCK_FLOOR_BYTES)",
            });
        }
        // A block with only Foundation payments and term items has nothing more to judge here: they are judged by `judge_foundation_payments`
        // and `judge_term_items`.
        if body.awards.is_empty() && body.stage_actions.is_empty() && body.cancels.is_empty() {
            return Ok(JudgedItems { fee: 0, touched: None, releases: Vec::new() });
        }
        let epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
        // Story 16.24: the signature is judged under the key IN FORCE at this block's epoch, in the state the block extends (so a re-key sealed in this very
        // block is not yet seen: the freeze begins with the next block).
        // Story 23.3 (DW-1571): an award already applied, or a cancellation of an award already settled, is refused BEFORE any signature is checked.
        self.refuse_applied_copies(epoch, &body.awards, &body.cancels, false)?;
        self.check_items_pure(body, SigCheck::AtEpoch(epoch))?;

        let opens_epoch = epoch != phase1_math::epoch_at_height_in(height.saturating_sub(1), self.blocks_per_epoch);
        let mut cities = self.cities.scratch_over(self.staged.table(AgcTable::CityCounters));
        let mut awards = self.awards.scratch_over(self.staged.table(AgcTable::Awards));
        cities.begin_block(height)?;
        awards.begin_block(height)?;

        // What the block credits each city before its items: the epoch boundary's spill, then every payment's `owed`.
        let mut credits: std::collections::HashMap<u32, u128> = std::collections::HashMap::new();
        if height % self.foundation.blocks_per_epoch() == 0 {
            for (city, amount) in self.foundation.boundary_credits(height)? {
                add_credit(&mut credits, city, amount)?;
            }
        }
        // Story 14.8a: then each two-input payment's two tuples (a, then b), BEFORE the items: a city's budget does not depend on which shape paid it.
        for (city, owed) in body.payment_credits() {
            add_credit(&mut credits, city, u128::from(owed))?;
        }
        // The cities the block CREDITS (a non-zero credit each), ascending: the first half of what it TOUCHES (`mechanisms.md` §5 item 10).
        let mut touched: Vec<u32> = credits.iter().filter(|(_, a)| **a > 0).map(|(c, _)| *c).collect();
        touched.sort_unstable();
        // Story 9.8: and by every city with an item of its own (the stage actions' cities are read before the prune).
        let touched = touched_cities(&awards, &mut self.hasher, touched, body)?;

        // A city is replayed once, the first time anything needs its row: the epoch opens, then its credits land.
        let mut replayed: HashSet<u32> = HashSet::new();
        let mut prepare = |cities: &mut CityCounters, city: u32| -> Result<(), crate::chain_storage::city_counters::CityError> {
            // Story 10.4: the LIVE roster (genesis plus the added cities admitted by this epoch); an added city before its admission
            // epoch is not opened and takes no credit (and no payment names it: `check_payment_cities` refused the block first).
            if cities.is_live_at(city, epoch)? && replayed.insert(city) {
                if opens_epoch {
                    cities.open_epoch(city, epoch)?;
                }
                if let Some(amount) = credits.get(&city) {
                    cities.credit_at(city, *amount, epoch)?;
                }
            }
            Ok(())
        };

        // The lazy prune comes first, exactly where `stage_and_commit` runs it: after the credits, before the items.
        // Story 9.6 (D-134 (b)): then the global tombstone drop, in the budget the row prune left (the same call, the same place, as the apply).
        awards.prune_and_drop(&mut cities, &touched, epoch, &mut prepare)?;

        // The error prints "{kind} {index} was refused: {reason}", so a rule's own "award: " / "cancel: " prefix is dropped.
        let refuse = |kind: &'static str, index: usize, e: AwardError| match e {
            AwardError::Rule(reason) | AwardError::Cities(CityError::Rule(reason)) => AgcStateError::Item {
                kind,
                index,
                reason: ["award: ", "cancel: ", "sync: ", "release: "]
                    .iter()
                    .find_map(|p| reason.strip_prefix(p))
                    .unwrap_or(reason),
            },
            other => AgcStateError::Awards(other),
        };
        let mut total_fee: u128 = 0;
        let mut releases: Vec<JudgedRelease> = Vec::new();
        for (index, award) in body.awards.iter().enumerate() {
            let fee = item_fee(award);
            prepare(&mut cities, award.terms.city)?;
            awards
                .register_paying(award, &self.city_keys, &mut cities, epoch, fee)
                .map_err(|e| refuse("award", index, e))?;
            total_fee = total_fee.saturating_add(fee);
        }
        // Stage actions: the city of an action is its award's (no field of the wire form names it), so the per-city limit is
        // counted in a first pass over the whole list, before one hash is computed, with the cancellations' (which the pure pass
        // already bounded alone). An action naming no live award is refused here too.
        let mut stage_items: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
        for cancel in &body.cancels {
            *stage_items.entry(cancel.terms.city).or_insert(0) += 1;
        }
        let mut action_cities: Vec<u32> = Vec::with_capacity(body.stage_actions.len());
        for (index, action) in body.stage_actions.iter().enumerate() {
            let found = match action {
                StageAction::Sync { c, k1_public, .. } => awards.sync_city(c, k1_public, &mut self.hasher)?,
                StageAction::Release { c, .. } => awards.release_city(c)?,
            };
            let city = match found {
                Some(city) => city,
                None => {
                    return Err(AgcStateError::Item {
                        kind: "stage action",
                        index,
                        reason: "no live award is registered under this C (never registered, or pruned)",
                    })
                },
            };
            let n = stage_items.entry(city).or_insert(0);
            *n += 1;
            if *n > phase1_math::MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK {
                return Err(AgcStateError::Item {
                    kind: "stage action",
                    index,
                    reason: "more than MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK (8) stage actions and cancellations for one city in one block",
                });
            }
            action_cities.push(city);
        }
        for (index, action) in body.stage_actions.iter().enumerate() {
            let city = action_cities[index];
            let fee = item_fee(action);
            prepare(&mut cities, city)?;
            match action {
                StageAction::Sync { c, k1_public, payee, signature } => {
                    awards
                        .sync_paying(c, k1_public, *payee, signature, epoch, &mut self.hasher, &mut cities, fee)
                        .map_err(|e| refuse("stage action", index, e))?;
                },
                StageAction::Release { c, k_i, bps } => {
                    let (released, _fee_mint) = awards
                        .release_paying(c, k_i, *bps, &mut cities, epoch, &mut self.hasher, fee)
                        .map_err(|e| refuse("stage action", index, e))?;
                    // Story 2.19: the dry run's `Released` is what the block's note leaves are derived from (`plan_block`), in block order.
                    releases.push(JudgedRelease { c: *c, bps: *bps, released });
                },
            }
            total_fee = total_fee.saturating_add(fee);
        }
        for (index, cancel) in body.cancels.iter().enumerate() {
            let fee = item_fee(cancel);
            prepare(&mut cities, cancel.terms.city)?;
            awards
                .cancel_paying(cancel, &self.city_keys, &mut cities, epoch, fee)
                .map_err(|e| refuse("cancellation", index, e))?;
            total_fee = total_fee.saturating_add(fee);
        }
        // Story 2.19 (DW-175): the node-level mint invariant, on the rows this block raised `minted` on (a release's mint, or an
        // item fee's draw, D-128) and no others: never the 28,414-row walk (that is the audit's). A block that would mint past a city's
        // entitlement is refused as the block's fault, before anything is staged.
        #[cfg(test)]
        if let Some((city, extra)) = self.hooks.break_entitlement_in_judge {
            cities.tamper_state(city, |row| row.minted += extra);
        }
        #[cfg(test)]
        if let Some((city, extra)) = self.hooks.break_outflow_in_judge {
            cities.tamper_state(city, |row| row.outflow += extra);
        }
        cities.check_raised_mints_within_entitlement(epoch).map_err(|e| match e {
            CityError::Rule(reason) => AgcStateError::Item { kind: "items", index: 0, reason },
            other => AgcStateError::Cities(other),
        })?;
        Ok(JudgedItems { fee: total_fee, touched: Some(touched), releases })
    }

    /// Story 10.4: the live-roster check of every payment's city at this block's epoch. The decisions are resolved once, and only if some payment names a
    /// city past the genesis roster, so a block of genesis cities reads no decision store. Story 10.5: and a city the Foundation removed is refused (a
    /// genesis city pays one row read for it, `CityCounters::check_not_removed`).
    ///
    /// ⭐ Story 14.8a (DW-827): and BOTH tuples of every two-input payment, each refusal naming its tuple (`RejectReason::Tuple`).
    fn check_payment_cities(&self, height: u64, body: &AgcBlockBody) -> Result<(), AgcStateError> {
        let epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
        let mut tables = None;
        // The outer `Result` is this node's (the decision store could not be read: a machine fault, as before); the inner one is the verdict.
        let mut judge = |city: u32| -> Result<Result<(), RejectReason>, AgcStateError> {
            if (city as usize) < phase1_math::CITY_COUNT {
                // Story 10.5 (I21): a genesis city is always on the roster, but it may have been REMOVED: one row read (the credit reads it next).
                return Ok(payment_city_reject(&self.cities, None, city, epoch));
            }
            if tables.is_none() {
                tables = Some(self.cities.term_tables()?);
            }
            Ok(payment_city_reject(&self.cities, tables.as_ref(), city, epoch))
        };
        for (index, p) in body.payments.iter().enumerate() {
            judge(u32::from(p.city))?.map_err(|reason| AgcStateError::Payment { index, reason })?;
        }
        for (index, p) in body.two_input_payments.iter().enumerate() {
            for (slot, city, _) in p.tuples() {
                judge(city)?.map_err(|reason| AgcStateError::TwoInputPayment { index, reason: RejectReason::in_tuple(slot, reason) })?;
            }
        }
        Ok(())
    }

    /// Steps 2 to 4 for a body on top of the tip, shared by an apply and by a template's preview, so neither can drift from
    /// the other: the coinbase derived, the leaves it appends, the duplicates inside the block, and every payment through
    /// the check against the state as of the parent. Changes nothing.
    fn plan_block(
        &mut self,
        prev: &ChainRecord,
        height: u64,
        body: &AgcBlockBody,
        weight: u128,
    ) -> Result<Plan, AgcStateError> {
        // The coinbase, derived: a miner chose only `(pk, tag_field)`.
        let coinbase = body
            .coinbase
            .as_ref()
            .ok_or(AgcBlockError::CoinbasePlacement { height, present: false })?;
        // Story 10.4: every payment's city is on the LIVE roster at this block's epoch (genesis, or added and admitted), judged FIRST: cheap, no
        // proof, and before any credit is computed from it (a payment naming a city nobody can use is the block's fault, by name).
        self.check_payment_cities(height, body)?;
        // Story 2.18 (D-127 §3.2, D-128): the block's Mechanism 3 items are judged here, as one all-or-nothing pass over SCRATCH
        // city and award rows, in consensus order, BEFORE anything is staged and before a payment proof is paid for. A refused item
        // is the block's fault (`AgcStateError::Item`), and the fees of the items that pass join the block's fees (the miner's).
        let JudgedItems { fee: item_fee_total, touched: judged_touched, releases: judged_releases } = self.judge_items(height, body)?;
        // Story 8.5, 8.7d (D-206): the block's Foundation payments are judged AFTER the three lists, in the block's effect order (epoch
        // boundary, awards, stage actions, cancellations, Foundation payments), as one all-or-nothing check against the balance as it
        // will stand after the block's boundary, BEFORE any write; their fees join the block's fees (the miner's, like any fee).
        let foundation = body.foundation_payments.as_slice();
        let foundation_fee = judge_foundation_payments(&self.foundation, height, foundation)?;
        // Story 10.2 (D-215): then the term decision's items, the LAST list: the Foundation's balance pays their fee, which joins the block's fees.
        let term_fee = self.judge_term_items(height, body)?;
        let fees = Self::total_fees(body)
            .checked_add(foundation_fee)
            .ok_or_else(|| {
                FoundationStoreError::from(crate::chain_storage::foundation::FoundationPaymentError::Overflow)
            })?
            .checked_add(term_fee)
            .ok_or(AgcStateError::Item { kind: "fees", index: 0, reason: "the block's fees overflow a u128" })?
            .checked_add(item_fee_total)
            .ok_or(AgcStateError::Item { kind: "fees", index: 0, reason: "the block's fees overflow a u128" })?;
        let economics = self.economics(prev, fees, weight)?;
        let own_note = coinbase.derive_note(&mut self.hasher, economics.amount, height, self.blocks_per_epoch)?;
        let matured = self.matured_coinbase(height)?;
        let mut leaves: Vec<NoteLeaf> = body.note_leaves_for_network(self.network, height, matured.as_ref())?;
        // Story 9.2: the openings of this block's public notes that are not a coinbase (the coinbase's is re-derived from its record),
        // each with its offset among the block's leaves. Derived by the SAME functions that make the leaves, so what a wallet is served
        // can never disagree with the tree.
        let mut public_notes: Vec<PublicNoteRecord> = Vec::new();
        // Story 2.19 (D-127 §1): each stage release's note, AFTER the block's own payment leaves, in `stage_actions` order. Derived from the
        // dry run's `Released` (payee, `due`), the award's `C` and the checkpoint: public block data only.
        let epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
        for r in &judged_releases {
            let opening = release_note_opening(&mut self.hasher, &r.c, r.bps, &r.released.payee, r.released.due, epoch)?;
            public_notes.push(PublicNoteRecord { offset: leaf_offset(leaves.len())?, opening: opening.clone() });
            leaves.push(opening.leaf());
        }
        // Story 8.5, 8.7d (D-206): the Foundation's notes come LAST, after the releases', in `seq` order: the Foundation's payments are
        // the last effect of a block.
        for p in foundation {
            let opening = foundation_note_opening(&mut self.hasher, p, height, self.blocks_per_epoch)
                .map_err(FoundationStoreError::from)?;
            public_notes.push(PublicNoteRecord { offset: leaf_offset(leaves.len())?, opening: opening.clone() });
            leaves.push(opening.leaf());
        }

        // Duplicates inside the block: a nullifier twice, or two equal output commitments (the leaves it appends, and the
        // coinbase note of this block, which enters the tree `M` blocks later but is one of this block's outputs).
        Self::check_distinct_nullifiers(body)?;
        let mut commitments: std::collections::HashMap<Field, usize> =
            std::collections::HashMap::with_capacity(leaves.len() + 1);
        for (i, leaf) in leaves.iter().enumerate() {
            if let Some(first) = commitments.insert(leaf.commitment, i) {
                return Err(AgcStateError::DuplicateOutputCommitment { first, second: i });
            }
        }
        if let Some(first) = commitments.get(own_note.commitment()) {
            return Err(AgcStateError::DuplicateOutputCommitment { first: *first, second: leaves.len() });
        }

        // Every payment, against the state as of the parent (nothing of this block is applied yet): the one-input list, then (Story 14.8a) the two-input list under
        // its own key. Story 14.12: the proofs the memory has not seen are checked in parallel, the verdict being the first failing position in list order.
        self.validator.check_block_payments(&body.payments, &body.two_input_payments, height, &self.roots, &self.nullifiers)?;
        let first_index = self.notes.next_index();
        Ok(Plan { economics, own_note, leaves, judged_touched, judged_releases, first_index, public_notes })
    }

    /// Steps 2 to 5 on a block whose header is authenticated and whose size is within the cap.
    fn apply_authenticated(
        &mut self,
        block: &AgcBlock,
        weight: u128,
        facts: HeaderFacts,
    ) -> Result<AppliedBlock, AgcStateError> {
        // Story 12.27: a heartbeat point per block applied (a reorg replays many; each is progress).
        super::chain_model_watchdog::beat();
        let tip = self.require_tip()?;
        let height = block.header.height;
        block.check_shape()?;
        block.check_body_root_for_network(self.network)?;
        let prev = self.require_record(tip.height)?;
        let plan = self.plan_block(&prev, height, &block.body, weight)?;

        // ---- stage -------------------------------------------------------------------------------------------
        // The one step that can still reject (the header's `note_root`) comes first and is undone exactly by
        // `abort_block`; everything after it is a function of state already checked.
        self.notes.begin_block(height)?;
        let recomputed = match self.stage_leaves(&plan.leaves) {
            Ok(root) => root,
            Err(e) => {
                self.abort_open_block()?;
                return Err(e);
            },
        };
        if recomputed != block.header.note_root {
            self.abort_open_block()?;
            return Err(AgcStateError::NoteRootMismatch { recomputed, claimed: block.header.note_root });
        }

        let hash = block.header.hash_for_network(self.network);
        let outcome = self.stage_and_commit(block, &prev, &facts, hash, weight, &plan, recomputed);
        match outcome {
            Ok(writes) => {
                self.tip = Some(Tip { height, hash });
                self.clear_stuck_if_reached();
                Ok(AppliedBlock {
                    height,
                    hash,
                    note_root: recomputed,
                    leaves_appended: plan.leaves.len(),
                    coinbase_amount: plan.economics.amount,
                    width_penalty: plan.economics.penalty,
                    writes,
                })
            },
            // A failure after the checks is a fault of this machine, not of the block: whatever was staged is
            // forgotten and the engines are rebuilt from what is on disk.
            Err(e) => Err(self.recover(e)),
        }
    }

    fn stage_leaves(&mut self, leaves: &[NoteLeaf]) -> Result<Field, AgcStateError> {
        for leaf in leaves {
            self.notes.append_output(&mut self.hasher, leaf.commitment, leaf.tag_field)?;
        }
        Ok(self.notes.root()?)
    }

    /// Takes back a staged-but-rejected block: the tree is unwound by its own undo records, and the staged writes are
    /// forgotten. Cost: this block's own appends, never a window.
    fn abort_open_block(&mut self) -> Result<(), AgcStateError> {
        if self.notes.abort_block().is_err() {
            // The undo itself failed (a store fault): the in-memory tree cannot be trusted, so rebuild from disk.
            return self.reload();
        }
        self.staged.discard();
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn stage_and_commit(
        &mut self,
        block: &AgcBlock,
        prev: &ChainRecord,
        facts: &HeaderFacts,
        hash: FixedHash,
        weight: u128,
        plan: &Plan,
        root: Field,
    ) -> Result<usize, AgcStateError> {
        let height = block.header.height;
        // The root `commit_block` returns is the root `stage_leaves` already derived and the caller already compared with the
        // header's, so an equality *there* is a tautology (D-55 §1.4, D-56). The guarantee rests on the atomic batch. The check
        // that means something is the point read of the committed root AFTER `commit_staged` (DW-122, D-63 §4), at the end of
        // this function: it poisons and never rejects, because the block is already committed.
        self.notes.commit_block()?;
        self.nullifiers.begin_block(height)?;
        // Story 14.8a (I-11): ONE insertion pass over both lists' nullifiers, into the one set.
        for nf in block.body.spent_nullifiers() {
            self.nullifiers.insert_if_absent(nf)?;
        }
        self.nullifiers.commit_block()?;
        // Story 2.7 (N-9): `demurrage_in[city] += owed` for every payment, inside this block's one batch.
        self.cities.begin_block(height)?;
        // §5.2a, D-51: the first block of an epoch opens it for every city, BEFORE this block's credits, so the frozen
        // cap is measured from the state as of the boundary and every node takes the same base.
        let epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
        if epoch != phase1_math::epoch_at_height_in(height.saturating_sub(1), self.blocks_per_epoch) {
            self.cities.open_epoch_all(epoch)?;
        }
        // Story 8.4 (`mechanisms.md` §6.5): the boundary block settles the Foundation, in this same batch, after the epoch is
        // opened and before the block's own credits. Any other block does NOTHING here: no work, no bookkeeping. Story 8.7d (D-206):
        // the block's Foundation PAYMENTS are the last effect, below, after the cancellations.
        stage_boundary_if_due(&mut self.foundation, &mut self.cities, height)?;
        // Story 14.8a: each one-input payment's `owed`, then each two-input payment's tuple a and tuple b (the effect order, `design.md` §2.6).
        #[cfg(feature = "supply-check")]
        let supply_before = self.supply_counters_before(&block.body)?;
        for (city, owed) in block.body.payment_credits() {
            self.cities.credit_at(city, u128::from(owed), epoch)?;
        }
        #[cfg(all(test, feature = "supply-check"))]
        if let Some((city, extra)) = self.hooks.tamper_supply_counter.take() {
            self.cities.credit_at(city, extra, epoch)?;
        }
        #[cfg(feature = "supply-check")]
        if let Err(e) = self.supply_check_counters(block, &supply_before) {
            return Err(self.supply_stop(e));
        }
        // Story 5.2: awards register after the epoch is opened and the block's credits are in (the claim measures `available`
        // against the frozen cap), in the same open block, so they are in the same batch.
        //
        // Story 2.18: the block's own items, from `block.body` (every apply path reads them there, so none can pass an empty list
        // where a block carries items), in consensus order, each paying its fee (D-128). `plan_block` judged all of them over
        // scratch rows against this very state, so a refusal here is a fault of this machine, not of the block.
        self.awards.begin_block(height)?;
        // Story 9.1 (D-129, `mechanisms.md` §5 item 10): lazy expiry. The cities this block credited, and (Story 9.8, D-132) every city
        // with an item of its own in it, are TOUCHED; their settled and
        // expired award rows are pruned to tombstones (at most MAX_PRUNE_PER_BLOCK, oldest expiry first), BEFORE the items, exactly
        // where `judge_items` replays it.
        let touched = touched_cities(&self.awards, &mut self.hasher, self.cities.credited_cities(), &block.body)?;
        if let Some(judged) = &plan.judged_touched {
            if *judged != touched {
                return Err(AgcStateError::CorruptRecord(format!(
                    "block {height}: the judging pass found {} touched cities and the apply credited {}",
                    judged.len(),
                    touched.len()
                )));
            }
        }
        // Story 9.6 (D-134 (b)): the lazy prune, then the global tombstone drop in the budget it left (exactly where `judge_items` runs it).
        self.awards.prune_and_drop(&mut self.cities, &touched, epoch, |_, _| Ok(()))?;
        for award in &block.body.awards {
            self.awards.register_paying(award, &self.city_keys, &mut self.cities, epoch, item_fee(award))?;
        }
        // Story 9.1: stage syncs and releases, in the block's one batch, each paying its fee (D-128).
        let mut applied_releases: Vec<JudgedRelease> = Vec::new();
        for action in &block.body.stage_actions {
            let fee = item_fee(action);
            match action {
                StageAction::Sync { c, k1_public, payee, signature } => {
                    self.awards.sync_paying(c, k1_public, *payee, signature, epoch, &mut self.hasher, &mut self.cities, fee)?;
                },
                StageAction::Release { c, k_i, bps } => {
                    let (released, _fee_mint) =
                        self.awards.release_paying(c, k_i, *bps, &mut self.cities, epoch, &mut self.hasher, fee)?;
                    applied_releases.push(JudgedRelease { c: *c, bps: *bps, released });
                },
            }
        }
        // Story 2.19: the notes this block's leaves carry were derived from the judging pass's releases. The real engines must have
        // released exactly those (same award, same payee, same `due`), or a note in the tree would not be what the counters paid.
        if applied_releases != plan.judged_releases {
            let at = applied_releases.iter().zip(&plan.judged_releases).position(|(a, j)| a != j);
            return Err(AgcStateError::CorruptRecord(format!(
                "block {height}: the judging pass ran {} releases and the apply released {}; the first that differs is at {at:?}: \
                 judged {:?}, applied {:?}",
                plan.judged_releases.len(),
                applied_releases.len(),
                at.and_then(|i| plan.judged_releases.get(i)),
                at.and_then(|i| applied_releases.get(i)),
            )));
        }
        for cancel in &block.body.cancels {
            self.awards.cancel_paying(cancel, &self.city_keys, &mut self.cities, epoch, item_fee(cancel))?;
        }
        // Story 8.5, 8.7d (D-206): the Foundation's payments, LAST, in `seq` order, paid against the balance the boundary left (`plan_block`
        // judged all of them against exactly that). So a refusal HERE (after `plan_block` passed over this very state) can only be this machine's
        // fault, and `stage_and_commit`'s caller routes every failure through `recover`, whatever `disposition()` says of the error: the
        // block-fault classification (`FoundationStoreError::is_a_verdict_on_a_block`) applies to the PLAN-time and `authenticate_branch`
        // refusals, where the verdict is on the block. `agc_state_the_rejection_set_is_pinned` still pins the `Foundation` variant as a
        // `MachineFault` by default; the narrowing is by what the error carries.
        self.foundation.apply_payments(height, &block.body.foundation_payments)?;
        // Story 10.2 (D-215): the term decision's items, the LAST effect: the seal and chunk rows, the undo log, and the fee from the Foundation's balance.
        {
            let rate = genesis_rate_of(&self.cities);
            let standing = city_standing_of(&self.cities);
            self.foundation.apply_term_items_with(height, &block.body.term_items, &rate, &standing)?;
        }
        // Story 10.5 (D-211, I19, I20): the LAST block of the epoch before a term boundary applies the Foundation's removals for that boundary, when
        // every award of the epoch is in: that is the boundary for the encumbrance test. A removal is a flag on the city's row from the next block
        // (the first of the boundary's epoch). It is the decision's own removal list, bounded by the seal (no sweep, I-10); a removal that is not
        // applicable is SKIPPED and the rest applies. Nothing judged it in `plan_block`: it can refuse nothing (a skipped removal is not a refusal),
        // so a failure here is this machine's.
        self.stage_removals_if_due(height, epoch)?;
        // Story 2.19 (DW-175): the mint invariant on the rows this block raised, once more on the REAL rows (judged on scratch already:
        // a disagreement here is this machine's, not the block's).
        self.cities.check_raised_mints_within_entitlement(epoch)?;
        self.awards.commit_block()?;
        self.cities.commit_block()?;
        self.roots.push(height, root)?;
        // The fee weight (Story 17.18): what both medians are medians of, so a header never widens either.
        self.widths.push(height, weight)?;
        // Story 6.4 (D-224, `design.md` §5.2z): the journals that fell below the rewind floor go in THIS batch, with the roots' own eviction.
        self.evict_journals_below_floor()?;

        let record = ChainRecord {
            hash: fixed(&hash),
            timestamp: block.header.timestamp.as_u64(),
            target_difficulty: facts.target,
            adjusted_target: facts.adjusted,
            generated_after: prev.generated_after.saturating_add(plan.economics.reward),
            accumulated_difficulty: prev.accumulated_difficulty.saturating_add(u128::from(facts.target)),
            block_bytes: u64::try_from(weight).unwrap_or(u64::MAX),
            coinbase: Some(CoinbaseRecord {
                pk: *plan.own_note.pk(),
                tag_field: *plan.own_note.tag_field(),
                amount: u64::try_from(plan.economics.amount)
                    .map_err(|_| AgcBlockError::CoinbaseAmountTooLarge { amount: plan.economics.amount })?,
                commitment: *plan.own_note.commitment(),
            }),
            seed: Some(facts.seed.clone()),
            seed_first_seen: facts.seed_is_new,
            first_index: plan.first_index,
            leaf_count: leaf_offset(plan.leaves.len())?,
            public_notes: plan.public_notes.clone(),
            two_input_spent: prev.two_input_spent.saturating_add(block.body.two_input_payments.len() as u64),
        };
        #[cfg(feature = "supply-check")]
        {
            #[cfg(test)]
            let mut record = record;
            #[cfg(test)]
            if let (Some(extra), Some(c)) = (self.hooks.tamper_supply_coinbase.take(), record.coinbase.as_mut()) {
                c.amount = c.amount.wrapping_add(extra);
            }
            #[cfg(test)]
            if let Some(extra) = self.hooks.tamper_supply_generated.take() {
                record.generated_after = record.generated_after.wrapping_add(extra);
            }
            if let Err(e) = self.supply_check_record(block, prev, &record) {
                return Err(self.supply_stop(e));
            }
            self.write_record(height, &record)?;
        }
        #[cfg(not(feature = "supply-check"))]
        self.write_record(height, &record)?;
        if facts.seed_is_new {
            self.chain.put(&seed_key(&facts.seed), &height.to_be_bytes())?;
        }
        let writes = self.commit_staged()?;
        // Story 12.2 (O-1): the tip's seed keeps a VM slot the factory never evicts, so a stranger's seeds cannot push the honest
        // seed's VM out and make the next honest block pay a rebuild. A failure to pin only loses that protection.
        // Story 18.12 (DR-8): the pin is the key most of the last PIN_WINDOW blocks used, not the last one introduced.
        self.recent_seeds.push_back(facts.seed.clone());
        while self.recent_seeds.len() > PIN_WINDOW {
            self.recent_seeds.pop_front();
        }
        if let Some(k) = majority_seed(&self.recent_seeds) {
            let _ = self.randomx.pin(&k);
        }
        // DW-122: the staging is empty now, so this reads the row the store committed. It must be the root the header bound.
        // The block is already committed: a disagreement is this machine's disk or a bug, never a bad block, so it POISONS and
        // does not reject (and costs one point read a block).
        #[cfg(test)]
        if let Some(bytes) = self.hooks.tamper_committed_root.take() {
            let mut k = [0u8; 12];
            k[..4].copy_from_slice(&TREE_DEPTH.to_be_bytes());
            self.staged.table(AgcTable::NotesCells).put(&k, &bytes)?;
            self.staged.commit()?;
        }
        // A read that FAILS here is the same fault as one that disagrees: the block is committed, so it poisons too.
        let committed = match self.notes.root() {
            Ok(c) => c,
            Err(e) => {
                let why = format!("after the commit of block {height}: the note tree's committed root could not be read back: {e}");
                self.poison(why.clone());
                return Err(AgcStateError::Poisoned(why));
            },
        };
        if committed != root {
            let why = format!(
                "after the commit of block {height}: the note tree's committed root {committed:02x?} is not the root the header bound {root:02x?}"
            );
            self.poison(why.clone());
            return Err(AgcStateError::Poisoned(why));
        }
        Ok(writes)
    }

    /// **Story 10.5: the removals of the term boundary that the NEXT block opens**, if this block is the last of its epoch and that epoch's successor is a
    /// term boundary. Returns what was done (empty for any other block, with no read at all).
    fn stage_removals_if_due(&mut self, height: u64, epoch: u32) -> Result<Vec<crate::chain_storage::city_counters::RemovalOutcome>, AgcStateError> {
        if (height + 1) % self.blocks_per_epoch != 0 {
            return Ok(Vec::new());
        }
        let Some(boundary) = epoch.checked_add(1).filter(|b| phase1_math::is_term_boundary(*b)) else { return Ok(Vec::new()) };
        let awards = &self.awards;
        // Story 16.24: a VOIDED award counts as zero encumbrance at the boundary (the lazy void may leave it unpruned). The key record is read through the
        // counters' own resolver, cloned out first (the counters are borrowed mutably below).
        let terms = self.cities.term_source();
        let done = self.cities.apply_removals(boundary, |city| {
            let revision = match &terms {
                Some(t) => phase1_math::rekey::revision_at(
                    t.key_record(city).map_err(|e| CityError::Terms(format!("the key record of city {city} could not be read for a removal: {e}")))?.as_ref(),
                    boundary,
                ),
                None => 0,
            };
            awards
                .encumbered_at_with(city, boundary, revision)
                .map_err(|e| CityError::Terms(format!("the award store could not be read for a removal of city {city}: {e}")))
        })?;
        for outcome in &done {
            match outcome {
                crate::chain_storage::city_counters::RemovalOutcome::Removed { city } => {
                    log::info!(target: "agc::term", "boundary {boundary}: city {city} is removed by the Foundation's term decision");
                },
                crate::chain_storage::city_counters::RemovalOutcome::Skipped { city, why } => {
                    log::warn!(target: "agc::term", "boundary {boundary}: the removal of city {city} is skipped ({why:?}); the rest of the decision applies");
                },
            }
        }
        Ok(done)
    }

    /// **Story 6.4 (D-224): the opt-in to drop undo journals below the rewind floor.** Local policy (see the field). Takes effect at the next
    /// block applied.
    pub fn set_prune_journals(&mut self, on: bool) {
        self.prune_journals = on;
    }

    /// Whether this state drops the journals below its floor.
    pub fn prunes_journals(&self) -> bool {
        self.prune_journals
    }

    /// **The rewind floor: the ONE line below which this node prunes anything** (Story 6.4). It is `RootWindow::rewind_floor`, the lowest
    /// height a rewind can still go back to (the tip minus `MAX_REWIND_DEPTH` once the chain is longer than the root retention; `0` before),
    /// and no second constant exists: the kept-block prune, the journal eviction, the pruned-peer answer and the startup scan all read this.
    pub fn rewind_floor(&self) -> u64 {
        #[cfg(test)]
        if let Some(f) = self.hooks.rewind_floor_override {
            return f;
        }
        self.roots.rewind_floor()
    }

    /// **Story 6.4: drops the undo journals of every height strictly below [`Self::rewind_floor`]**, in the block's own batch, at most
    /// `MAX_JOURNAL_EVICTIONS_PER_BLOCK` heights a block, resuming from the cursor `META_JOURNALS_EVICTED`. A rewind never needs them: it
    /// refuses a target below the floor before it reads a journal, and reads only the journals of `(target, tip]`, all above the floor. Does
    /// nothing unless the opt-in is on, and nothing while the floor is `0`.
    fn evict_journals_below_floor(&mut self) -> Result<(), AgcStateError> {
        if !self.prune_journals {
            return Ok(());
        }
        let Some(top) = self.rewind_floor().checked_sub(1) else { return Ok(()) };
        let from = match self.chain.get(&META_JOURNALS_EVICTED)? {
            Some(b) => {
                let b: [u8; 8] = b.try_into().map_err(|_| AgcStateError::CorruptRecord("the journal-eviction cursor was not 8 bytes".into()))?;
                u64::from_be_bytes(b).saturating_add(1)
            },
            None => 0,
        };
        if from > top {
            return Ok(());
        }
        let upto = top.min(from.saturating_add(MAX_JOURNAL_EVICTIONS_PER_BLOCK - 1));
        for h in from..=upto {
            self.notes.evict_journal(h)?;
            self.nullifiers.evict_record(h)?;
            self.cities.evict_journal(h)?;
        }
        self.chain.put(&META_JOURNALS_EVICTED, &upto.to_be_bytes())?;
        Ok(())
    }

    /// **Story 6.4, tests and the operator's report: the highest height whose undo journals were dropped**, if any.
    pub fn journals_evicted_through(&self) -> Result<Option<u64>, AgcStateError> {
        match self.chain.get(&META_JOURNALS_EVICTED)? {
            Some(b) => {
                let b: [u8; 8] = b.try_into().map_err(|_| AgcStateError::CorruptRecord("the journal-eviction cursor was not 8 bytes".into()))?;
                Ok(Some(u64::from_be_bytes(b)))
            },
            None => Ok(None),
        }
    }

    fn write_record(&mut self, height: u64, record: &ChainRecord) -> Result<(), AgcStateError> {
        let bytes = bincode::serialize(record).map_err(|e| AgcStateError::CorruptRecord(e.to_string()))?;
        self.chain.put(&height_key(height), &bytes)?;
        self.chain.put(&META_TIP, &height.to_be_bytes())?;
        Ok(())
    }

    /// **The named bypass of `check_aligned`** (D-56 item 13). Commits the staging without the post-commit alignment check
    /// that `commit_staged` makes. It exists for one fixture (`seeded_state`), which writes chain-index records and no engine
    /// rows, so the engines are on purpose not at its height; that is the fixture D-53 mutation-pinned being routed around
    /// this round's headline assertion, and it is **named so that a grep for `check_aligned` finds the route around it**: an
    /// unnamed bypass is how an assertion becomes decorative. `cfg(test)`, used by nothing else.
    #[cfg(test)]
    pub(crate) fn commit_unaligned_for_fixture(&mut self) -> Result<usize, AgcStateError> {
        Ok(self.staged.commit()?)
    }

    /// **The one write.** Everything staged by this block, across every table, as one atomic batch.
    fn commit_staged(&mut self) -> Result<usize, AgcStateError> {
        let writes = self.staged.commit()?;
        #[cfg(test)]
        self.hooks.batches.push(writes);
        // After **every** commit the engines and the chain index are at one height (D-55). The commit has landed, so a
        // disagreement is a fault of this machine or a bug and never a bad block: poison, do not reject.
        if let Err(e) = self.check_aligned() {
            let why = format!("after a commit: {e}");
            self.poison(why.clone());
            return Err(AgcStateError::Poisoned(why));
        }
        Ok(writes)
    }

    // ---- block templates ---------------------------------------------------------------------------------------

    /// What a block template needs before its header exists (Story 2.6c): the `note_root` and `body_root` the header must
    /// carry and the coinbase amount the node will derive, for `payments` and a coinbase output on top of the tip.
    ///
    /// **It judges the template the way an apply would** (D-53): the byte cap, the in-block duplicate scans and every
    /// payment through the payment check run here too, so a template that could never be applied is refused now and not
    /// after it was mined. And the coinbase is **not** derived from a caller-supplied weight: the node computes the weight
    /// itself, as the length of the body it was handed plus `header_bytes`, the serialized length of the header the miner
    /// will mine (the one part of the weight the node cannot know before the proof of work exists). The weight used is
    /// returned in the preview. The leaves are staged and taken back exactly as a rejected block's are, so the state is
    /// unchanged.
    pub fn preview_block(
        &mut self,
        coinbase: &CoinbaseOutput,
        payments: &[PaymentTransaction],
        header_bytes: usize,
    ) -> Result<BlockPreview, AgcStateError> {
        let body = AgcBlockBody { coinbase: Some(*coinbase), payments: payments.to_vec(), ..Default::default() };
        self.preview_body(&body, header_bytes)
    }

    /// [`preview_block`](Self::preview_block) for a body that is also to carry Foundation payments (Story 8.5; Story 8.7d: they are the
    /// body's fourth list, so this is `preview_body` over a body that carries them). Tests only: a template reaches `preview_body`.
    #[cfg(test)]
    pub(crate) fn preview_block_with_foundation(
        &mut self,
        coinbase: &CoinbaseOutput,
        payments: &[PaymentTransaction],
        foundation: &[FoundationPayment],
        header_bytes: usize,
    ) -> Result<BlockPreview, AgcStateError> {
        let body = AgcBlockBody {
            coinbase: Some(*coinbase),
            payments: payments.to_vec(),
            foundation_payments: foundation.to_vec(),
            ..Default::default()
        };
        self.preview_body(&body, header_bytes)
    }

    /// [`preview_block`](Self::preview_block) for a whole body, every list included (Story 2.18, 8.7d): the same judgement an
    /// apply makes, the items' pre-stage pass and their fees among it, and the `body_root` over every list.
    pub fn preview_body(&mut self, body: &AgcBlockBody, header_bytes: usize) -> Result<BlockPreview, AgcStateError> {
        self.live()?;
        let tip = self.require_tip()?;
        let version = self.scheduled_version(tip.height + 1);
        // Story 17.18: the weight is the body's alone, so what the node derives (the penalty, the coinbase) does not depend on the header the
        // miner has not mined yet. The declared header counts only against the absolute ceiling, on the whole encoding.
        let fee_weight = body.encoded_len(version)? as u128;
        let block_bytes = (header_bytes as u128).saturating_add(fee_weight);
        self.check_byte_cap(fee_weight, block_bytes)?;
        let prev = self.require_record(tip.height)?;
        let plan = self.plan_block(&prev, tip.height + 1, body, fee_weight)?;
        let (note_root, body_root) = self.stage_roots(&tip, body, &plan.leaves, version)?;
        Ok(BlockPreview {
            note_root,
            body_root,
            coinbase_amount: plan.economics.amount,
            width_penalty: plan.economics.penalty,
            fee_weight,
            block_bytes,
        })
    }

    /// **Story 23.3 (DW-1571, D-844 item 7): refuses, BEFORE any signature is checked, what is certainly a copy of an item already applied.** An award
    /// whose `(city, C)` is already a row (`AwardStore::is_certain_duplicate`) and a cancellation whose target is already settled
    /// (`AwardStore::is_settled`): a copy of such an item carries a published Ed25519 half and a junk SLH-DSA half, and must cost a lookup, not an SLH-DSA verify.
    /// Nothing here refuses what the apply would accept: the refusals are the apply's own, made early (a duplicate `C`; a cancellation of a settled award).
    /// `include_tombstones` is the item lane's own policy (see `is_certain_duplicate`); a block's judgement passes `false`.
    fn refuse_applied_copies(
        &self,
        epoch: u32,
        awards: &[crate::chain_storage::awards::SignedAward],
        cancels: &[crate::chain_storage::awards::SignedCancel],
        include_tombstones: bool,
    ) -> Result<(), AgcStateError> {
        for (index, award) in awards.iter().enumerate() {
            let t = &award.terms;
            if self.awards.is_certain_duplicate(t.city, &t.commitment, t.expiry_epoch, epoch, include_tombstones)? {
                return Err(AgcStateError::Item { kind: "award", index, reason: "duplicate C" });
            }
        }
        for (index, cancel) in cancels.iter().enumerate() {
            let t = &cancel.terms;
            if self.awards.is_settled(t.city, &t.commitment)? {
                return Err(AgcStateError::Item { kind: "cancellation", index, reason: "the award is already settled" });
            }
        }
        Ok(())
    }

    /// **Story 23.3 (DW-1571): the item lane's cheap refusal, asked BEFORE a check token is spent**: would [`refuse_applied_copies`](Self::refuse_applied_copies)
    /// refuse these items from the next block on, the lane's policy included (a tombstone counts)? Reads only the award table.
    pub fn refuse_applied_copy_for_lane(
        &self,
        awards: &[crate::chain_storage::awards::SignedAward],
        cancels: &[crate::chain_storage::awards::SignedCancel],
    ) -> Result<(), AgcStateError> {
        let tip = self.require_tip()?;
        let epoch = phase1_math::epoch_at_height_in(tip.height + 1, self.blocks_per_epoch);
        self.refuse_applied_copies(epoch, awards, cancels, true)
    }

    /// **Story 2.20: would these Mechanism 3 items be accepted in the next block, alone?** The mempool lane's admission check. It is
    /// [`judge_items`](Self::judge_items) over a body of just these items on top of the tip: the very pass an apply makes (the D-130
    /// limits, every signature, every rule, every fee under R-14 and the epoch's cap), over SCRATCH city and award rows that are
    /// dropped, so **nothing is written and nothing is staged** (there is no new check path to drift from the apply). The block's
    /// payments are not here, so a city's credit from them is not counted: an item admitted now is re-judged in the real block by
    /// the template (`preview_body`), which blames and drops one that no longer passes.
    ///
    /// A rule's refusal is `AgcStateError::Item` (a verdict on the item); any other error is this node's.
    pub fn check_items(
        &mut self,
        awards: &[crate::chain_storage::awards::SignedAward],
        stage_actions: &[crate::blocks::agc_block::StageAction],
        cancels: &[crate::chain_storage::awards::SignedCancel],
    ) -> Result<(), AgcStateError> {
        #[cfg(test)]
        {
            let call = self.hooks.check_items_calls;
            self.hooks.check_items_calls += 1;
            if self.hooks.fail_check_items_call == Some(call) {
                return Err(AgcStateError::NotInitialised);
            }
        }
        self.live()?;
        let tip = self.require_tip()?;
        let body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
            coinbase: None,
            payments: Vec::new(),
            awards: awards.to_vec(),
            stage_actions: stage_actions.to_vec(),
            cancels: cancels.to_vec(),
            foundation_payments: Vec::new(),
            term_items: Vec::new(),
            two_input_payments: Vec::new(),
        };
        self.judge_items(tip.height + 1, &body).map(|_| ())
    }

    /// **Story 8.7d (D-206): would this run of Foundation payments be accepted, in order, from the next block on?** The mempool lane's
    /// admission check for kind 5: the apply's own judgement (`FoundationAccount::check_payments`: each payment's form and the 1 AGC
    /// floor, `seq` exactly the account's `paid` and then one more each, every signature, the running balance) against the balance as
    /// it will stand after the next block's boundary (if it is one). The run may be LONGER than `FOUNDATION_MAX_PAYMENTS_PER_BLOCK`:
    /// it is the director's queue, and a block takes the first of it. Nothing is written.
    ///
    /// A rule's refusal is `AgcStateError::Foundation(FoundationStoreError::Payment(_))` (a verdict on the run); any other error is this node's.
    pub fn check_foundation_chain(&mut self, run: &[FoundationPayment]) -> Result<(), AgcStateError> {
        self.live()?;
        let tip = self.require_tip()?;
        let start = self.foundation.balance_after_boundary(tip.height + 1)?;
        self.foundation.check_payments(tip.height + 1, start, run)?;
        Ok(())
    }

    /// **Story 10.2 (D-215): would this run of term decision items be accepted, in order, from the next block on?** The mempool lane's
    /// admission check for kinds 6 and 7: the apply's own judgement (`FoundationAccount::apply_term_run`: each item's form, the seal's
    /// signatures and notice, each chunk's Merkle path, the running sum, the exact total at completion, the fee against the balance) over
    /// a SCRATCH Foundation account that is dropped, at the height of the next block (after its boundary settles, if it is one). The run
    /// may hold more than one block's worth. Nothing is written.
    ///
    /// A rule's refusal is `AgcStateError::Foundation(FoundationStoreError::Term(_))` (a verdict on the run); any other error is this node's.
    pub fn check_term_chain(&mut self, run: &[crate::chain_storage::foundation::term::TermItem]) -> Result<(), AgcStateError> {
        self.live()?;
        let tip = self.require_tip()?;
        let height = tip.height + 1;
        let mut scratch = self.scratch_foundation()?;
        if height % self.blocks_per_epoch == 0 {
            scratch.settle_boundary(height)?;
        }
        let rate = genesis_rate_of(&self.cities);
        let standing = city_standing_of(&self.cities);
        scratch.apply_term_run_with(height, run, &rate, &standing)?;
        Ok(())
    }

    /// A Foundation account over a scratch view of the table as of the tip: reads fall through, writes stay in memory and are dropped.
    fn scratch_foundation(&self) -> Result<FoundationAccount, FoundationStoreError> {
        // The live account's own signer set and genesis hash (the set was checked against the network's when it was
        // loaded): asking for the genesis hash again would rebuild the genesis, and the manifest's scripted chain, which
        // has its own of both, may not ask for it at all.
        let signers = match self.foundation.signer_set() {
            Some(set) => set.clone(),
            None => crate::chain_storage::foundation::FoundationSignerSet::genesis_for(self.network)?,
        };
        FoundationAccount::load_for_chain(
            Box::new(crate::chain_storage::kv::OverlayKvStore::over(self.staged.table(AgcTable::Foundation))),
            &signers,
            self.network,
            self.blocks_per_epoch,
            *self.foundation.chain_genesis(),
        )
    }

    /// **Story 10.2: the block's term decision items, judged before anything is staged**, in the block's effect order: after the
    /// Foundation's payments (their balance is the one the items' fee is taken from). The very `apply_term_items` the apply runs, over a
    /// scratch account. Returns the items' total fee, which joins the block's fees.
    fn judge_term_items(&self, height: u64, body: &AgcBlockBody) -> Result<u128, AgcStateError> {
        if body.term_items.is_empty() {
            return Ok(0);
        }
        // The checks that are a function of the list alone come first (the counts, each form), before a signature is verified.
        crate::chain_storage::foundation::term::check_block_form(&body.term_items).map_err(FoundationStoreError::from)?;
        let mut scratch = self.scratch_foundation()?;
        if height % self.blocks_per_epoch == 0 {
            scratch.settle_boundary(height)?;
        }
        scratch.apply_payments(height, &body.foundation_payments)?;
        let rate = genesis_rate_of(&self.cities);
        let standing = city_standing_of(&self.cities);
        Ok(scratch.apply_term_items_with(height, &body.term_items, &rate, &standing)?)
    }

    /// The two roots a header over `body` must carry, **with none of `preview_block`'s judgement**: it stages the leaves,
    /// reads the root and takes them back. Private: only a test that needs to *build an invalid block* (to prove the state
    /// refuses it) uses it directly.
    fn stage_roots(
        &mut self,
        tip: &Tip,
        body: &AgcBlockBody,
        leaves: &[NoteLeaf],
        version: u16,
    ) -> Result<(Field, FixedHash), AgcStateError> {
        let body_root = body.body_root_for_network(self.network, version)?;
        self.notes.begin_block(tip.height + 1)?;
        let root = self.stage_leaves(leaves);
        self.abort_open_block()?;
        Ok((root?, body_root))
    }

    // ---- reorg -------------------------------------------------------------------------------------------------

    /// Rewinds **all four engines and the chain index together** to `target` (the block at `target` stays): a nullifier
    /// spent only above `target` is spendable again, a coinbase note that matured above it leaves the tree with the
    /// tree's own journal, and a root that left the window and returns is judged by the new branch alone.
    ///
    /// **Bounded and chunked (D-53 §7).** A rewind deeper than [`MAX_REWIND_DEPTH`] is refused before a delete is staged,
    /// and a permitted one is undone **one block per atomic batch**, so no write transaction ever holds more than one
    /// block's undo (at the 1B sizing that is ~120 MB a block, never ~120 MB times the depth). Every state in between is a
    /// valid chain state, the tip of which is the next block down; a failure part-way leaves the chain at the last block
    /// undone, with the error returned.
    pub fn rewind_to(&mut self, target: u64) -> Result<(), AgcStateError> {
        self.live()?;
        let tip = self.require_tip()?;
        if target >= tip.height {
            return Err(AgcStateError::CannotRewindForward { target, tip: tip.height });
        }
        let depth = tip.height - target;
        if depth > self.max_rewind_depth {
            return Err(AgcStateError::RewindTooDeep { depth, max: self.max_rewind_depth });
        }
        // The root window evicts what left it (D-55): a rewind that would need what it deleted is refused before anything
        // is undone. Deep enough chains reach this only by rewinding repeatedly from one height; DW-113 owns the policy.
        let floor = self.roots.rewind_floor();
        if target < floor {
            return Err(AgcStateError::RewindBelowRetention { target, floor });
        }
        #[cfg(test)]
        if let Some(floor) = self.hooks.rewind_floor_override.filter(|f| target < *f) {
            return Err(AgcStateError::RewindBelowRetention { target, floor });
        }
        let rewound = (0..depth).try_for_each(|_| self.rewind_one_block());
        // Story 12.2: the reserved seed named the old tip's; name the new tip's. Story 19.5: after a rewind that stopped part-way too, since
        // the blocks it did undo are gone from the window.
        self.repin_tip_seed();
        rewound
    }

    /// Story 12.2 (O-1): reserve a VM slot again after the tip changed other than by an apply (a rewind, a restart), which is when
    /// `stage_and_commit`'s own pin is not there to do it. Story 18.12 (DR-8): the reservation is the key most of the last [`PIN_WINDOW`]
    /// blocks used. Story 19.5 (DW-1134, DW-1249): each block's key is in its own record, so the window read here is the one the live path
    /// built, however long ago a key was first seen. No block above the genesis: the reservation is dropped.
    fn repin_tip_seed(&mut self) {
        let Some(tip) = self.tip.as_ref().map(|t| t.height) else {
            self.recent_seeds.clear();
            let _ = self.randomx.unpin();
            return;
        };
        let mut window = std::collections::VecDeque::new();
        for h in tip.saturating_sub(PIN_WINDOW as u64 - 1)..=tip {
            match self.record(h) {
                Ok(record) => window.extend(record.and_then(|r| r.seed)),
                // A read error is not "no seed": keep the pin we have rather than let a stranger's seed evict the tip's.
                Err(_) => return,
            }
        }
        self.recent_seeds = window;
        match majority_seed(&self.recent_seeds) {
            Some(k) => {
                let _ = self.randomx.pin(&k);
            }
            None => {
                let _ = self.randomx.unpin();
            }
        }
    }

    /// Undoes the tip block in one atomic batch: the engines' own undo records for that height, its chain-index entry and
    /// the seed it was first to use, and the tip pointer.
    fn rewind_one_block(&mut self) -> Result<(), AgcStateError> {
        self.rewind_one_block_checked(true)
    }

    /// `rewind_one_block`, with (`check`) or without the post-commit alignment assertion. The operator's repair is the only
    /// caller that passes `false`: it exists to make a misaligned store aligned, step by step, and asserts the alignment once,
    /// at the end. An engine already at or below the new height is left alone (it cannot be rolled back, and in a store the
    /// ordinary path wrote there is none: `check_aligned` is what proves it).
    fn rewind_one_block_checked(&mut self, check: bool) -> Result<(), AgcStateError> {
        let tip = self.require_tip()?;
        // Story 18.15: a held fold cannot un-step; a rewind drops it (the check then runs on what the parent records, never on a stale fold).
        #[cfg(feature = "supply-check")]
        self.supply.forget();
        // The genesis has nothing below it: an error, never an underflow.
        let new_height = tip
            .height
            .checked_sub(1)
            .ok_or(AgcStateError::CannotRewindForward { target: 0, tip: 0 })?;
        // Read before anything is staged: the record names the seed to forget, and the one below names the new tip.
        let record = self.require_record(tip.height)?;
        let new_tip_hash = FixedHash::from(self.require_record(new_height)?.hash);
        let result = (|| -> Result<(), AgcStateError> {
            let above = |t: Option<u64>| t.is_some_and(|t| t > new_height);
            if above(self.notes.tip_height()) {
                self.notes.rollback_to(new_height)?;
            }
            if above(self.roots.tip_height()) {
                self.roots.rollback_to(new_height)?;
            }
            if above(self.nullifiers.tip_height()) {
                self.nullifiers.rollback_to(new_height)?;
            }
            if above(self.cities.tip_height()) {
                self.cities.rollback_to(new_height)?;
            }
            if above(self.awards.tip_height()) {
                self.awards.rollback_to(new_height)?;
            }
            // Stories 8.4/8.5: the Foundation's effects of this block (its payments first, then its boundary if it is one), by the
            // ONE function that states that order. A block with neither does one point read.
            self.foundation.undo_block(tip.height)?;
            if above(self.widths.tip_height()) {
                self.widths.rollback_to(new_height)?;
            }
            self.chain.delete(&height_key(tip.height))?;
            if let (true, Some(seed)) = (record.seed_first_seen, &record.seed) {
                self.chain.delete(&seed_key(seed))?;
            }
            self.chain.put(&META_TIP, &new_height.to_be_bytes())?;
            if check {
                self.commit_staged()?;
            } else {
                self.staged.commit()?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.tip = Some(Tip { height: new_height, hash: new_tip_hash });
                // Story 25.4 (DW-2380): an undone block is progress.
                crate::chain_storage::chain_model_watchdog::beat();
                Ok(())
            },
            Err(e) => Err(self.recover(e)),
        }
    }

    /// What a reorg's new branch must satisfy **before the first write**, and the header facts it learns doing so.
    ///
    /// ⛔ **D-63 §2 STRIKES the property "every check that can refuse a block runs before the first write of a reorg"**: it is
    /// self-contradictory (the byte cap, every payment and the recomputed `note_root` need the state the rewind produces).
    /// What is implemented is a **BOUND, and it is labelled as a bound and not a close**: (1) fork choice limits what a reorg
    /// may delete (`choose_fork`, enforced at the engine by `reorg`'s argument, `ForkChoice`); (2) refusal and commit call ONE
    /// function for everything both do (`authenticate_header_on`, `check_shape`, `check_body_root_for_network`,
    /// `check_distinct_nullifiers`); (3) the cheap checks that are pure functions of the block run before the rewind.
    ///
    /// The earlier statement of the same intent, kept because it is still the right way to read the order: *nothing is
    /// destroyed until the replacement has passed every check that could refuse it* (D-55 §2), not a checklist of which
    /// checks. So every header of the branch goes through [`authenticate_header_on`], the one
    /// implementation `apply_block` itself uses (version, height, `prev_hash`, the two rules on the parents' stamps, the future time limit,
    /// `pow_data`, the seed's age, the proof of work against the difficulty the branch's own window owes it), with the
    /// context a branch supplies: the chain index up to the fork, the branch's own earlier headers above it, and the seeds
    /// the branch was first to use. Checks that need the *state* a block lands on (the byte cap, the body, the payments)
    /// cannot run until its parents are applied, and run in the apply.
    ///
    /// The order charges the requester first (D-53 §7): the depth and length caps (nothing read), then the chain (hashes and
    /// heights, nothing memory-hard), then the headers one by one, the proof of work last within each and the first failure
    /// ending it. The facts each header produced are returned and **threaded into the apply**, so a branch block's proof of
    /// work is verified once. ⛔ This is not fork choice: whether the branch is *better* is `choose_fork`'s, which calls this first and then the consensus comparer.
    fn validate_branch(&self, fork_height: u64, new_branch: &[AgcBlock]) -> Result<Vec<HeaderFacts>, AgcStateError> {
        let tip = self.require_tip()?;
        self.check_branch_bounds(tip, fork_height, new_branch.len() as u64)?;
        self.authenticate_branch(fork_height, new_branch)
    }

    /// The cheap bounds of a branch, from numbers alone (a peer chooses every one of them): the fork point is not above the tip,
    /// the depth is within the rewind bound, the length within `MAX_BRANCH_LEN`, the branch is not empty, and the fork point is
    /// not below the retention floor. The one place they are stated: `validate_branch` and the byte door's header gate both ask it.
    fn check_branch_bounds(&self, tip: Tip, fork_height: u64, len: u64) -> Result<(), AgcStateError> {
        if fork_height > tip.height {
            return Err(AgcStateError::ForkAboveTip { fork: fork_height, tip: tip.height });
        }
        let depth = tip.height - fork_height;
        if depth > self.max_rewind_depth {
            return Err(AgcStateError::RewindTooDeep { depth, max: self.max_rewind_depth });
        }
        if len > MAX_BRANCH_LEN {
            return Err(AgcStateError::BranchTooLong { len, max: MAX_BRANCH_LEN });
        }
        if len == 0 {
            return Err(AgcStateError::EmptyBranch);
        }
        let floor = self.roots.rewind_floor();
        if fork_height < floor {
            return Err(AgcStateError::RewindBelowRetention { target: fork_height, floor });
        }
        Ok(())
    }

    /// The branch's chain and every header with its proof of work, the part of [`Self::validate_branch`] after the bounds.
    /// Also what makes a branch *authenticated* for the stuck report (D-82): the bounds are cheap and a peer chooses them, a
    /// proof of work is not.
    fn authenticate_branch(&self, fork_height: u64, new_branch: &[AgcBlock]) -> Result<Vec<HeaderFacts>, AgcStateError> {
        let hashes = self.chain_branch_headers(fork_height, new_branch.iter().map(|b| &b.header))?;
        // Story 16.24: the cities a batch of this branch re-keys. The key in force on a branch the node has not followed yet can be a key one of these gave,
        // so a signature on such a city's item is judged only by the exact check, after the rewind (`SigCheck::BeforeRewind`).
        // Only batches that pass the cheap form checks count (a form-invalid batch makes its block invalid anyway); the signatures are the apply's.
        let branch_rekeyed: HashSet<u32> = new_branch
            .iter()
            .flat_map(|b| b.body.term_items.iter())
            .filter_map(|i| match i {
                crate::chain_storage::foundation::term::TermItem::Rekey(r) if r.check_form().is_ok() => Some(r),
                _ => None,
            })
            .flat_map(|r| r.entries.iter().map(|e| e.city))
            .collect();
        // A seal or a chunk anywhere in the branch can ADD a city (Story 10.4) and so change the key an id is read under: the check defers for every city.
        let branch_has_term_items = new_branch.iter().flat_map(|b| b.body.term_items.iter()).any(|i| !matches!(i, crate::chain_storage::foundation::term::TermItem::Rekey(_)));
        // Every header, in full, against the context the branch itself makes.
        let mut branch = BranchSoFar::default();
        let mut facts = Vec::with_capacity(new_branch.len());
        for (index, block) in new_branch.iter().enumerate() {
            let parent_height = fork_height + index as u64;
            // D-56: two pure functions of the block and the network, so they run before the rewind. ⛔ A REDUCTION of what a
            // bad branch can make the node delete, not a close: the checks that need the state the block lands on (the byte
            // cap, every payment, the recomputed `note_root`) cannot run until the rewind has produced that state. The real
            // defence is fork choice, which is Story 2.6c's.
            // DW-112: a block this node refused before is not judged again, whichever way it comes back.
            // Story 17.20: the version first (the shape, the weight and `body_root` below are functions of it): a version the schedule or the table lacks is the header's refusal.
            self.check_header_version(&block.header)?;
            self.key_and_check(block)?;
            block.check_shape()?;
            block.check_body_root_for_network(self.network)?;
            Self::check_distinct_nullifiers(&block.body)?;
            let f = self.authenticate_header_on(&block.header, parent_height, hashes[index], fork_height, &branch)?;
            // Story 2.18: the items' pure checks (stage actions refused, shapes, each signature, no repeated `C`) are functions of the
            // block and the frozen key table alone, so they run before the rewind too, by the very function the apply uses. They
            // come AFTER the header's proof of work (I-10/D-26): a signature is cheaper than a proof of work to the sender, so an
            // unmined block must never make this node verify one.
            self.check_items_pure(&block.body, SigCheck::BeforeRewind { branch_rekeyed: &branch_rekeyed, branch_has_term_items })?;
            // Story 8.7d (D-206): the Foundation's payments' pure checks (at most `FOUNDATION_MAX_PAYMENTS_PER_BLOCK`, each at least
            // `MIN_FOUNDATION_PAYMENT`, the form), the very function the apply's judge runs, before the rewind too.
            crate::chain_storage::foundation::check_block_form(&block.body.foundation_payments)
                .map_err(FoundationStoreError::from)?;
            // Story 10.2 (D-215): and the term decision's items' (at most one seal, first, and `TERM_CHUNKS_PER_BLOCK` chunks; each form).
            crate::chain_storage::foundation::term::check_block_form(&block.body.term_items)
                .map_err(FoundationStoreError::from)?;
            branch.extend_with(&f, block.header.height);
            facts.push(f);
            crate::chain_storage::chain_model_watchdog::beat();
        }
        Ok(facts)
    }

    /// **The branch's chain, stated once** (Story 2.6j: the header gate and `authenticate_branch` both call this, so the two can
    /// never disagree on what chains): the first header builds on the fork point, each later one on its predecessor, at
    /// consecutive heights. Returns the fork point's hash followed by each header's.
    fn chain_branch_headers<'h>(
        &self,
        fork_height: u64,
        headers: impl ExactSizeIterator<Item = &'h AgcBlockHeader>,
    ) -> Result<Vec<FixedHash>, AgcStateError> {
        let mut hashes: Vec<FixedHash> = Vec::with_capacity(headers.len() + 1);
        hashes.push(FixedHash::from(self.require_record(fork_height)?.hash));
        for (index, header) in headers.enumerate() {
            if header.height != fork_height + 1 + index as u64 || header.prev_hash != hashes[index] {
                return Err(AgcStateError::BranchDoesNotChain { index });
            }
            hashes.push(header.hash_for_network(self.network));
        }
        Ok(hashes)
    }

    /// **Fork choice** (DW-124, D-63 §1): the only way to obtain the [`ForkChoice`] `reorg` requires. In this order, each step
    /// before anything dearer and all of them before the first write: the depth and length caps, the chain, every header of
    /// the branch with its proof of work (`validate_branch`), and last the comparison. The comparison is the consensus
    /// manager's own `ChainStrengthComparer` (NFR4: nothing in `agc_state` knows what "heavier" means) applied to the work above
    /// the fork point of each side; the branch must be **strictly** stronger, as `swap_to_highest_pow_chain` requires, and
    /// otherwise this is [`AgcStateError::NotHeavier`]. ⛔ This adds no consensus rejection: it refuses exactly what the legacy
    /// path already refuses.
    ///
    /// A branch refused because this node *cannot follow it* (too deep, too long, below the retention floor) is reported as
    /// stuck (D-62 §2), here, exactly as before.
    pub fn choose_fork(&mut self, fork_height: u64, new_branch: &[AgcBlock]) -> Result<ForkChoice, AgcStateError> {
        self.live()?;
        if let Some(first) = new_branch.first() {
            self.check_not_identical_prefix(fork_height, first.header.hash_for_network(self.network))?;
        }
        let facts = match self.validate_branch(fork_height, new_branch) {
            Ok(facts) => facts,
            Err(e) => {
                self.consider_stuck(fork_height, new_branch, &e);
                return Err(e);
            },
        };
        let tip = self.require_tip()?;
        // The work of the chain being replaced: the targets its blocks' proofs of work were measured against. `validate_branch`
        // has bounded the depth by `max_rewind_depth`, so this is at most that many point reads.
        let mut replaced_targets = Vec::with_capacity((tip.height - fork_height) as usize);
        for h in (fork_height + 1)..=tip.height {
            replaced_targets.push(self.require_record(h)?.target_difficulty);
        }
        // Story 4.3 (D-200): the founder-checkpoint predicate, an INDEPENDENT check beside the depth cap in `validate_branch` and
        // in front of the comparer. Read-only (`&self`); it chooses between branches and writes nothing (I-8). Both the block-add
        // and the header-sync routes reach this function, so both are gated.
        {
            let branch_work = || -> Result<primitive_types::U512, crate::chain_storage::ChainStorageError> {
                Ok(facts.iter().fold(primitive_types::U512::zero(), |a, f| a + primitive_types::U512::from(f.target)))
            };
            let verdict = crate::consensus::checkpoints::evaluate_reorg(
                &*self,
                self.rules.checkpoint_store(),
                fork_height + 1,
                branch_work,
            )
            .map_err(|e| AgcStateError::CorruptRecord(format!("founder checkpoint predicate: {e}")))?;
            match verdict {
                crate::consensus::checkpoints::ReorgVerdict::Allowed => {},
                crate::consensus::checkpoints::ReorgVerdict::IgnoredByParityGuard { height, hash } => {
                    log::warn!(
                        target: "agc::chain_state",
                        "founder checkpoint at height {height} (block {hash}) ignored: its branch carries under the work-parity share of the fork"
                    );
                },
                crate::consensus::checkpoints::ReorgVerdict::Refused { height, hash } => {
                    return Err(AgcStateError::CheckpointRefused { height, hash });
                },
            }
        }
        let branch_hashes: Vec<FixedHash> = new_branch.iter().map(|b| b.header.hash_for_network(self.network)).collect();
        #[cfg(test)]
        let force = self.hooks.skip_fork_choice;
        #[cfg(not(test))]
        let force = false;
        fork_choice::decide(
            self.rules.chain_strength_comparer(),
            fork_height,
            tip,
            &replaced_targets,
            new_branch,
            branch_hashes,
            facts,
            force,
        )
    }

    /// **Story 12.3: one comparison.** `first` is the hash of a branch's first block; if it equals this chain's block at `fork_height + 1`
    /// the branch repeats our own history (the fork point is not where the chains part), and it is refused here, before a proof of work
    /// is measured, a payment is read or a block is rewound. A fork point at or above the tip has no block of ours to equal.
    fn check_not_identical_prefix(&self, fork_height: u64, first: FixedHash) -> Result<(), AgcStateError> {
        let height = fork_height.saturating_add(1);
        match self.record(height)? {
            Some(ours) if FixedHash::from(ours.hash) == first => Err(AgcStateError::IdenticalPrefix { fork: fork_height, height }),
            _ => Ok(()),
        }
    }

    /// A reorg: **fork choice (made, and handed in), then rewind, then apply.** `choice` is the [`ForkChoice`] `choose_fork`
    /// returned for exactly this tip, fork point and branch (otherwise [`AgcStateError::StaleForkChoice`], before anything is
    /// written): a reorg cannot be started without the comparison having said the branch is stronger, and the branch's headers,
    /// proofs of work included, were authenticated in making it (`validate_branch`, all before the first write). Then rewind to
    /// the fork point `choice.fork_height()`, then apply `new_branch` (the blocks from `fork_height + 1`) one at a time. Each
    /// step is one atomic write, so every state in between is a valid chain state: that is why the rewind is *not* done lazily,
    /// one block per applied branch block (a branch block at height `h` cannot be applied while the chain still holds its own
    /// block at `h`, and interleaving would break exactly this property). If a block of the new branch is refused after that
    /// the chain is left at the last block applied and the refusal is returned.
    ///
    /// ⛔ **Contract, answered before Story 2.6c starts (D-53 §9; it is 2.6c's acceptance criterion, not prose):** legacy
    /// `reorganize_chain` restores the old branch when a new-branch block fails; this does not. **The caller still holds the old
    /// branch's blocks and owns the restore** (`rewind_to` the fork point, `apply_block` each old block again): this state
    /// machine ratifies "the chain is at the last block applied" as the contract, because every intermediate state is valid.
    /// (`reorg_or_restore` is the caller that keeps it.)
    pub fn reorg(&mut self, new_branch: &[AgcBlock], choice: ForkChoice) -> Result<Vec<AppliedBlock>, AgcStateError> {
        self.live()?;
        let tip = self.require_tip()?;
        let fork_height = choice.fork_height();
        if !choice.is_for(tip, fork_height, new_branch, |b| b.header.hash_for_network(self.network)) {
            return Err(AgcStateError::StaleForkChoice);
        }
        if tip.height > fork_height {
            // `validate_branch` has checked the same bounds, but the rewind is the call that would be refused if they ever
            // disagreed: a refusal here is the same "cannot follow" and is reported the same way.
            if let Err(e) = self.rewind_to(fork_height) {
                // The branch was authenticated and found stronger (`choice` exists): a refusal to follow it is a stuck node.
                if Self::cannot_follow(&e) {
                    let hashes: Vec<FixedHash> = new_branch.iter().map(|b| b.header.hash_for_network(self.network)).collect();
                    self.raise_stuck(fork_height, new_branch.len() as u64, &hashes, choice.replacing_work(), &e);
                }
                return Err(e);
            }
        }
        let mut applied = Vec::with_capacity(new_branch.len());
        for (block, facts) in new_branch.iter().zip(choice.facts) {
            applied.push(self.apply_prechecked(block, facts)?);
        }
        // Not cleared here: the report clears when this node's chain has reached the work of the branch it refused
        // (`clear_stuck_if_reached`, called by every applied block), and a reorg onto some other branch does not do that (D-62 §2).
        Ok(applied)
    }

    /// `true` for the three refusals that mean *this node cannot follow the branch* (deeper than `MAX_REWIND_DEPTH`, below
    /// what the root window retains, longer than `MAX_BRANCH_LEN`), as opposed to the branch being bad.
    fn cannot_follow(why: &AgcStateError) -> bool {
        matches!(
            why,
            AgcStateError::RewindTooDeep { .. } | AgcStateError::RewindBelowRetention { .. } | AgcStateError::BranchTooLong { .. }
        )
    }

    /// D-62 §2, **amended by D-82:** a branch refused because this node *cannot follow it* is a stuck node only if the branch
    /// is **authenticated and heavier**. The three bounds checks are made before any proof of work is looked at and a peer
    /// chooses every number in them, so raising the report on the bounds alone let any peer put "THIS NODE CANNOT FOLLOW THE
    /// HEAVIEST CHAIN" in the log for free. So this authenticates the branch's headers, proofs of work included (a prefix of at
    /// most `MAX_BRANCH_LEN` blocks: the work of a prefix is real work, so a prefix that is heavier makes the branch heavier,
    /// and the cost to this node is bounded), sums what the chain being replaced did over the same span, and asks the **same
    /// `ChainStrengthComparer`** `choose_fork` asks, through the same `fork_choice::decide` that builds a [`ForkChoice`]. A bad
    /// branch (a wrong proof of work, a branch that does not chain) and a lighter one are not reported.
    fn consider_stuck(&mut self, fork_height: u64, new_branch: &[AgcBlock], why: &AgcStateError) {
        if !Self::cannot_follow(why) || new_branch.is_empty() {
            return;
        }
        let Some(tip) = self.tip else { return };
        if fork_height > tip.height {
            return;
        }
        let usable = &new_branch[..new_branch.len().min(MAX_BRANCH_LEN as usize)];
        let Ok(facts) = self.authenticate_branch(fork_height, usable) else { return };
        let hashes: Vec<FixedHash> = usable.iter().map(|b| b.header.hash_for_network(self.network)).collect();
        self.weigh_unfollowable(fork_height, new_branch.len() as u64, &hashes, &facts, why);
    }

    /// **The stuck report from headers alone**: what a sync holds of a branch this node will not switch to, since it asks for no
    /// body of one. `headers` are canonical header bytes on top of the block at `fork_height`; `longer` says the peer's chain goes
    /// on past the last of them (the peer's word). They are chained and their proofs of work verified here as at every door, then
    /// weighed by the rule `consider_stuck` uses. A report only: no fork is decided and no chain state changes. A branch this node
    /// could follow is left to fork choice (`Ok`, nothing said).
    pub fn report_unfollowable_headers(&mut self, fork_height: u64, headers: &[Vec<u8>], longer: bool) -> Result<(), AgcStateError> {
        self.live()?;
        let tip = self.require_tip()?;
        self.check_branch_lengths(headers)?;
        let Some(first) = headers.first() else { return Ok(()) };
        self.check_first_block_bytes_not_identical(fork_height, first)?;
        let Err(why) = self.check_branch_bounds(tip, fork_height, headers.len() as u64) else { return Ok(()) };
        if !Self::cannot_follow(&why) {
            return Err(why);
        }
        let headers = self.decode_headers_exact(headers)?;
        let facts = self.authenticate_branch_headers(fork_height, &headers)?;
        let hashes: Vec<FixedHash> = headers.iter().map(|h| h.hash_for_network(self.network)).collect();
        // More than was weighed: the report is then one that progress up to the weighed blocks' work does not clear.
        let branch_len = (headers.len() as u64).saturating_add(u64::from(longer));
        self.weigh_unfollowable(fork_height, branch_len, &hashes, &facts, &why);
        Ok(())
    }

    /// Raises the stuck report if an authenticated branch this node cannot follow is heavier. `hashes` and `facts` are the blocks
    /// that were authenticated; `branch_len` is more than that when the branch goes on past them.
    fn weigh_unfollowable(&mut self, fork_height: u64, branch_len: u64, hashes: &[FixedHash], facts: &[HeaderFacts], why: &AgcStateError) {
        let Some(tip) = self.tip else { return };
        let authenticated = hashes.len() as u64;
        let Some(branch_tip_hash) = hashes.last().copied() else { return };
        let branch_work: u128 = facts.iter().fold(0u128, |a, f| a.saturating_add(u128::from(f.target)));
        // The work of the chain being replaced, newest block first and **stopping once it is more than the branch can show**
        // (a cost cut, not a decision: what is handed to the comparer is the partial sum, which is already the larger).
        let mut replaced_work = 0u128;
        for h in ((fork_height + 1)..=tip.height).rev() {
            let Ok(record) = self.require_record(h) else { return };
            replaced_work = replaced_work.saturating_add(u128::from(record.target_difficulty));
            if replaced_work > branch_work {
                break;
            }
        }
        #[cfg(test)]
        let force = self.hooks.skip_fork_choice;
        #[cfg(not(test))]
        let force = false;
        let stronger = force ||
            fork_choice::is_stronger(
                self.rules.chain_strength_comparer(),
                (fork_height.saturating_add(authenticated), branch_tip_hash, branch_work),
                (tip.height, tip.hash, replaced_work),
            );
        if stronger {
            self.raise_stuck(fork_height, branch_len, hashes, branch_work, why);
            return;
        }
        // Story 18.13 (DW-1095, D-828): the like-for-like report. The comparison above sets a prefix of at most `MAX_BRANCH_LEN` blocks against the work of the
        // WHOLE chain being replaced (to the tip), so at a constant difficulty a loser whose tip is more than `MAX_BRANCH_LEN` past the fork always out-weighs the
        // prefix and was never reported. Here the authenticated prefix is set against the SAME NUMBER of this node's own blocks above the fork. ⛔ This changes what
        // the node SAYS (and lets `--repair-agc-state` run); it decides no fork and touches no rule: the refusal above stands, `choose_fork` is not consulted, and a
        // branch that is bad (authenticated above), or lighter over the like-for-like span, is not reported (D-82).
        // Only a TRUNCATED branch needs this: a whole branch is fully weighed by the comparison above, and its refusal to reorg is then a plain "not heavier".
        if branch_len <= authenticated {
            return;
        }
        // The prefix must be as heavy as that many of this node's blocks just above the fork AND as that many of its newest. The
        // blocks above an old fork point can be far easier than what the chain is mined at now, and "the chain goes on" is only
        // the peer's word: a prefix that does not reach the present difficulty says nothing about which chain is the network's.
        let span = tip.height.saturating_sub(fork_height).min(authenticated);
        let mut own_after_fork = 0u128;
        let mut own_newest = 0u128;
        for i in 0..span {
            let (Ok(after), Ok(newest)) = (self.require_record(fork_height + 1 + i), self.require_record(tip.height - i)) else {
                return;
            };
            own_after_fork = own_after_fork.saturating_add(u128::from(after.target_difficulty));
            own_newest = own_newest.saturating_add(u128::from(newest.target_difficulty));
        }
        if own_after_fork > 0 && branch_work >= own_after_fork.max(own_newest) {
            self.raise_stuck(fork_height, branch_len, hashes, branch_work, why);
        }
    }

    /// Records [`StuckReport`] and **logs it at `error` level, every time** (D-62 §2): the node refuses and otherwise keeps
    /// validating happily, so without this it is a node that cannot follow the chain while looking fine. Callers have
    /// established that the branch is authenticated and heavier (`consider_stuck`, or a `ForkChoice` in `reorg`).
    /// `hashes` are those of the blocks that were authenticated (the prefix the work was summed over), in order.
    fn raise_stuck(&mut self, fork_height: u64, branch_len: u64, hashes: &[FixedHash], branch_work: u128, why: &AgcStateError) {
        let tip_height = self.tip.map_or(0, |t| t.height);
        let refusals = self.stuck.as_ref().map_or(0, |s| s.refusals).saturating_add(1);
        let fork_hash = self.require_record(fork_height).map(|r| r.hash).unwrap_or([0u8; 32]);
        // A lighter refusal after a heavier one must not lower the bar the node has to reach to be cleared. ⛔ `branch_work` is
        // measured ABOVE ITS OWN FORK POINT, so two numbers are comparable only when the fork is the same one (D-85 F3). For a
        // different fork the NEWER report replaces the old (it is the more recent evidence of what the node cannot follow);
        // the report stays loud either way, so neither choice is silent.
        if let Some(existing) =
            self.stuck.as_mut().filter(|s| s.fork_hash == fork_hash && s.branch_work >= branch_work)
        {
            existing.refusals = refusals;
            log::error!(target: "agc::chain_state", "THIS NODE STILL CANNOT FOLLOW THE HEAVIEST CHAIN: a further refusal ({why}); refusals so far: {refusals}.");
            // Story 2.6p: a note whose first write failed (or that was removed by hand) is written again, once; a note already on
            // disk is not rewritten on every refusal.
            if self.stuck_sidecar().is_some_and(|n| !n.path().exists()) {
                if let Some(report) = self.stuck.clone() {
                    self.write_stuck_note(&report);
                }
            }
            return;
        }
        let report = StuckReport {
            tip_height,
            fork_height,
            branch_len,
            floor: self.roots.rewind_floor(),
            reason: why.to_string(),
            refusals,
            branch_work,
            branch_tip_height: fork_height.saturating_add(hashes.len() as u64),
            branch_tip_hash: hashes.last().map_or([0u8; 32], fixed),
            fork_hash,
        };
        log::error!(
            target: "agc::chain_state",
            "THIS NODE CANNOT FOLLOW THE HEAVIEST CHAIN: it was shown a heavier, authenticated branch of {} blocks forking at \
             height {} while its own tip is {} (it can rewind to {} at the lowest), and refused it: {}. It stays on its \
             current chain and is NOT in step with the network. A founder checkpoint cannot re-point it (D-42 forbids, it does \
             not re-point); resync this node manually (D-62 section 2). {} Refusals so far: {}.",
            report.branch_len,
            fork_height,
            tip_height,
            report.floor,
            report.reason,
            resync_instruction(fork_height, report.floor),
            refusals
        );
        self.write_stuck_note(&report);
        self.stuck = Some(report);
    }

    /// Story 2.6p: writes the stuck note beside the store (the WHOLE report, so a reopened engine restores it). A failure only
    /// warns: the report itself still stands in memory and in the log.
    fn write_stuck_note(&self, report: &StuckReport) {
        if let Some(note) = self.stuck_sidecar() {
            if let Err(e) = note.write(&stuck_note_of(report)) {
                log::warn!(
                    target: "agc::chain_state",
                    "the stuck note {} could not be written ({e}): the offline resync command will refuse this node as not stuck",
                    note.path().display()
                );
            }
        }
    }

    /// **The only thing that clears the stuck report** (D-62 §2, D-82): this node's own chain has reached the work of the branch
    /// it refused, judged by the same comparer (`fork_choice::reaches`). Called after every applied block. A reorg onto some
    /// *other* branch, or any shorter or lighter progress, leaves the report standing, because the node is still not on the
    /// heaviest chain it was shown. If the fork point is no longer on this node's chain the two are not comparable and the
    /// report stays (a node never looks fine on a guess). Reads the chain index from the tip down and stops as soon as the
    /// work passes the refused branch's, so it costs at most the span above the fork, and nothing when there is no report.
    fn clear_stuck_if_reached(&mut self) {
        let Some(report) = self.stuck.clone() else { return };
        let Some(tip) = self.tip else { return };
        match self.require_record(report.fork_height) {
            Ok(r) if r.hash == report.fork_hash && tip.height >= report.fork_height => {},
            _ => return,
        }
        // Story 18.13 (Vikram's V18.13-1): a report raised on a TRUNCATED branch (longer than the authenticated prefix the work was summed over) says "a branch past what
        // this node follows is at least as heavy as mine over the same span". Reaching the PREFIX's work proves nothing against such a branch (at a constant difficulty
        // the node's own next block, or a restart, would do it and the report would vanish within a block), so it is cleared only by a repair, or by this node being on
        // that fork (the fork-hash check above).
        if report.branch_tip_height < report.fork_height.saturating_add(report.branch_len) {
            return;
        }
        let mut sum = 0u128;
        for h in ((report.fork_height + 1)..=tip.height).rev() {
            let Ok(record) = self.require_record(h) else { return };
            sum = sum.saturating_add(u128::from(record.target_difficulty));
            if sum > report.branch_work {
                break;
            }
        }
        let reached = fork_choice::reaches(
            self.rules.chain_strength_comparer(),
            (tip.height, tip.hash, sum),
            (report.branch_tip_height, FixedHash::from(report.branch_tip_hash), report.branch_work),
        );
        if reached {
            log::warn!(
                target: "agc::chain_state",
                "this node's chain has reached the work of the branch it could not follow (fork {}, tip now {}): no longer stuck",
                report.fork_height,
                tip.height
            );
            self.stuck = None;
            if let Some(note) = self.stuck_sidecar() {
                if let Err(e) = note.clear() {
                    log::warn!(target: "agc::chain_state", "the stuck note {} could not be removed ({e}); remove it by hand", note.path().display());
                }
            }
        }
    }

    /// Story 2.6p: the stuck note's home, beside the poison sidecar (`None` for a store with no directory).
    fn stuck_sidecar(&self) -> Option<StuckSidecar> {
        self.sidecar.as_ref().and_then(|sc| sc.path().parent()).map(StuckSidecar::in_dir)
    }

    /// **DW-114 (D-53 §9): the reorg caller restores the old branch**, implemented where the contract lives. `reorg`'s own
    /// contract is that a refused new-branch block leaves the chain at the last block applied; legacy `reorganize_chain`
    /// restores the old branch, so this does: if the reorg is refused after it has rewound, the chain is rewound to the
    /// fork point again and `old_branch` (the blocks from `fork_height + 1` up to the tip the reorg started at, still in the
    /// caller's hand) is applied block by block, and the node's tip and every engine equal what they were before the reorg
    /// began, byte for byte.
    ///
    /// `old_branch` is checked against the chain index **before anything is written** (`OldBranchMismatch`), so a restore
    /// never promises what it cannot do. A reorg refused by `validate_branch` writes nothing and needs no restore
    /// (`ReorgOutcome::Refused { restored: false }`). If the restore itself fails the state is poisoned and
    /// `RestoreFailed` is returned: the node must be restarted. One case cannot be restored and is stated here and not
    /// hidden: the root window evicts as the chain advances, so a fork point within `new_branch.len()` blocks of the
    /// retention floor may be un-rewindable once part of the new branch is applied (the same refusal, `RewindBelowRetention`,
    /// then fails the restore).
    pub fn reorg_or_restore(
        &mut self,
        fork_height: u64,
        new_branch: &[AgcBlock],
        old_branch: &[AgcBlock],
    ) -> Result<ReorgOutcome, AgcStateError> {
        self.live()?;
        let before = self.require_tip()?;
        if fork_height > before.height {
            return Err(AgcStateError::ForkAboveTip { fork: fork_height, tip: before.height });
        }
        if old_branch.len() as u64 != before.height - fork_height {
            return Err(AgcStateError::OldBranchMismatch { fork: fork_height, index: old_branch.len() });
        }
        for (index, block) in old_branch.iter().enumerate() {
            let height = fork_height + 1 + index as u64;
            let recorded = self.require_record(height)?;
            if block.header.height != height || fixed(&block.header.hash_for_network(self.network)) != recorded.hash {
                return Err(AgcStateError::OldBranchMismatch { fork: fork_height, index });
            }
            crate::chain_storage::chain_model_watchdog::beat();
        }
        let attempt = match self.choose_fork(fork_height, new_branch) {
            Ok(choice) => self.reorg(new_branch, choice),
            Err(e) => Err(e),
        };
        let cause = match attempt {
            Ok(applied) => return Ok(ReorgOutcome::Switched(applied)),
            Err(e) => e,
        };
        // Nothing was written (the refusal came before the rewind), or the state is poisoned and cannot be restored.
        if self.poisoned.is_some() {
            return Err(cause);
        }
        if self.tip == Some(before) {
            return Ok(ReorgOutcome::Refused { cause, restored: false });
        }
        let restored = (|| -> Result<(), AgcStateError> {
            if self.require_tip()?.height > fork_height {
                self.rewind_to(fork_height)?;
            }
            for block in old_branch {
                self.apply_block(block)?;
            }
            Ok(())
        })();
        match restored {
            Ok(()) if self.tip == Some(before) => Ok(ReorgOutcome::Refused { cause, restored: true }),
            Ok(()) => Err(self.fail_restore(cause, "the old branch was re-applied and the tip is not the old tip".into())),
            // Story 14.3: a failed re-apply poisons (D-62). Story 13.13's "a dead hasher is this node's fault, so do not poison" branch left
            // with the `bb` hasher child: a native hasher cannot die, and no other cause ever took that branch.
            Err(restore) => Err(self.fail_restore(cause, restore.to_string())),
        }
    }

    // ---- the byte-level door (Story 2.6f, D-101) ----------------------------------------------------------------

    /// **Lengths only (I-10):** the branch's block count, each block's byte cap and the branch's TOTAL bytes
    /// (`max_branch_bytes`, DW-236), all from `len()` and before a single byte is read as a header, a hash or a payment.
    fn check_branch_lengths(&self, branch: &[Vec<u8>]) -> Result<(), AgcStateError> {
        let len = branch.len() as u64;
        if len > MAX_BRANCH_LEN {
            return Err(AgcStateError::BranchTooLong { len, max: MAX_BRANCH_LEN });
        }
        let mut total: u128 = 0;
        for bytes in branch {
            // **Story 12.3 (`map-consensus.md` §0 #3): the door measures a block against the LOOSEST cap any block could have, never
            // against OUR tip's.** Consensus holds each block's FEE WEIGHT (Story 17.18) to `max_block_bytes(M)` as of ITS PARENT (`apply_prechecked`), and on a
            // branch (or in our own old branch, which was valid on its own parents) that is not our tip's cap: after a surge our
            // tip's cap can be above an honest older block's, and before a surge an honest branch's later blocks are above ours. So
            // here only the number nothing can exceed (`BLOCK_CEILING_BYTES`) is a refusal; the exact per-parent cap is judged in the
            // apply, where the state of the parent exists, and the total below still bounds what is held.
            // **Story 12.22 (V12.3-5, DW-573): this is NOT a size defence.** It refuses only above `BLOCK_CEILING_BYTES`, and until Story 16.25
            // the RPC frame (`RPC_MAX_FRAME_SIZE`, 6 MiB) bound a synced block well below that. **Story 16.25 (D-815 §3, DW-553): a block above
            // one message now syncs in pieces (`t/agcsync/2`), so the frame is NO LONGER the per-block bound on a synced branch; the bounds are
            // the declared total of each block (the ceiling, and this node's own cap at tip + 1, checked before any byte is held), the
            // reassembly budget, and the total below.** A heavier branch carrying a block over its parent's cap is caught in the apply, after the
            // rewind, and restored. Left as it is on purpose (D-216 §3): this comment is the only edit of Story 16.25 here.
            if (bytes.len() as u128) > phase1_math::BLOCK_CEILING_BYTES {
                return Err(AgcStateError::OverTheByteCap { bytes: bytes.len() as u128, max: phase1_math::BLOCK_CEILING_BYTES });
            }
            total = total.saturating_add(bytes.len() as u128);
            if total > self.max_branch_bytes {
                return Err(AgcStateError::OverTheByteCap { bytes: total, max: self.max_branch_bytes });
            }
        }
        Ok(())
    }

    /// The branch of blocks the CALLER holds and is replacing (its own copy, DW-114): bounded by lengths, then decoded. It is
    /// checked against the chain index by `reorg_or_restore` before anything is written.
    fn decode_old_branch(&self, branch: &[Vec<u8>]) -> Result<Vec<AgcBlock>, AgcStateError> {
        self.check_branch_lengths(branch)?;
        branch.iter().map(decode_one_block).collect()
    }

    /// Decodes headers received as bytes, each EXACTLY one header (nothing after it). Reads no payment.
    fn decode_headers_exact(&self, headers: &[Vec<u8>]) -> Result<Vec<AgcBlockHeader>, AgcStateError> {
        headers
            .iter()
            .map(|bytes| {
                let (header, rest) = AgcBlock::decode_header(bytes)?;
                if rest.is_empty() {
                    Ok(header)
                } else {
                    Err(AgcStateError::from(AgcBlockError::HeaderNotCanonical))
                }
            })
            .collect()
    }

    /// **Story 2.6j (DW-236, I-10): the gate in front of the byte door's decode of a PEER'S branch.** The order is the point:
    /// lengths (the count, each block's cap, the total) -> each block's HEADER alone -> the branch's chain and every header's
    /// proof of work, against the context the branch makes -> and only then each block's payments. A sender who has not paid
    /// proof of work for every header never makes this node decode a payment. If the branch is out of bounds (too deep, too long,
    /// below the floor) the bound is what is returned, as before, and an authenticated branch still goes on to fork choice so the
    /// stuck report (D-82) is raised exactly as it was; a branch whose headers do not authenticate returns the bound error
    /// WITHOUT being decoded.
    fn decode_new_branch(&self, fork_height: u64, branch: &[Vec<u8>]) -> Result<Vec<AgcBlock>, AgcStateError> {
        self.check_branch_lengths(branch)?;
        if branch.is_empty() {
            return Ok(Vec::new());
        }
        // Story 12.3: our own history offered back costs one header decode and one comparison, before any proof of work.
        self.check_first_block_bytes_not_identical(fork_height, &branch[0])?;
        let tip = self.require_tip()?;
        let bounds = self.check_branch_bounds(tip, fork_height, branch.len() as u64);
        if let Err(AgcStateError::ForkAboveTip { .. }) = &bounds {
            return bounds.map(|()| Vec::new());
        }
        let headers = branch
            .iter()
            .map(|bytes| AgcBlock::decode_header(bytes).map(|(h, _)| h).map_err(AgcStateError::from))
            .collect::<Result<Vec<_>, _>>()?;
        match (bounds.is_ok(), self.authenticate_branch_headers(fork_height, &headers)) {
            (true, Err(e)) => return Err(e),
            (false, Err(_)) => return bounds.map(|()| Vec::new()),
            _ => {},
        }
        branch.iter().map(decode_one_block).collect()
    }

    /// Story 12.3: [`check_not_identical_prefix`](Self::check_not_identical_prefix) for a block (or header) given as bytes: only its
    /// header is decoded, and bytes that do not begin with a canonical header are left for the caller's own decode to refuse.
    fn check_first_block_bytes_not_identical(&self, fork_height: u64, first: &[u8]) -> Result<(), AgcStateError> {
        match AgcBlock::decode_header(first) {
            Ok((header, _)) => self.check_not_identical_prefix(fork_height, header.hash_for_network(self.network)),
            Err(_) => Ok(()),
        }
    }

    /// The branch's chain and every header's proof of work, **from headers alone** (no body is needed, and none is read): the
    /// header half of `authenticate_branch`, which keeps its body checks interleaved. Both share `chain_branch_headers`,
    /// `authenticate_header_on` and `BranchSoFar::extend_with`, so there is one statement of each header rule.
    fn authenticate_branch_headers(&self, fork_height: u64, headers: &[AgcBlockHeader]) -> Result<Vec<HeaderFacts>, AgcStateError> {
        let hashes = self.chain_branch_headers(fork_height, headers.iter())?;
        let mut branch = BranchSoFar::default();
        let mut facts = Vec::with_capacity(headers.len());
        for (index, header) in headers.iter().enumerate() {
            #[cfg(test)]
            HEADER_AUTHENTICATIONS.with(|c| c.set(c.get() + 1));
            let parent_height = fork_height + index as u64;
            let f = self.authenticate_header_on(header, parent_height, hashes[index], fork_height, &branch)?;
            branch.extend_with(&f, header.height);
            facts.push(f);
            // Story 25.4 (DW-2380): a finished header is progress.
            crate::chain_storage::chain_model_watchdog::beat();
        }
        Ok(facts)
    }

    /// **Story 2.6j:** the hash this state's network gives the block whose canonical bytes these are, from its HEADER alone (no payment is
    /// read). `None` if the bytes do not begin with a canonical header. What the host compares a kept block against the chain index with.
    pub fn hash_of_block_bytes(&self, bytes: &[u8]) -> Option<FixedHash> {
        AgcBlock::decode_header(bytes).ok().map(|(header, _)| header.hash_for_network(self.network))
    }

    /// **Story 6.4: the hash of the block a kept file holds**, whether it is the whole block or a pruned record: the header's, which both
    /// begin with. `None` if the header does not decode.
    pub fn hash_of_kept(&self, kept: &super::agc_block_store::Kept) -> Option<FixedHash> {
        use super::agc_block_store::Kept;
        match kept {
            Kept::Full(bytes) => self.hash_of_block_bytes(bytes),
            // Story 15.2: recomputed from the stripped header's parts (the digest stands for `pow_data`); a record that does not hash to the
            // chain index's hash is `Absent` to every reader.
            Kept::Pruned(bytes) => crate::blocks::agc_block::pruned::PrunedBlock::decode_header(bytes)
                .ok()
                .map(|(header, _)| header.hash_for_network(self.network)),
            Kept::Absent => None,
        }
    }

    /// **Story 6.4: the pruned record of a whole block's bytes** (`blocks::agc_block::pruned`): refused unless the block's payments, coinbase and
    /// lists hash to its header's `body_root`, so a damaged file is never made permanent by pruning it. Pure; writes nothing.
    pub fn prune_block_bytes(&self, full: &[u8]) -> Result<Vec<u8>, String> {
        crate::blocks::agc_block::pruned::prune_block_bytes(self.network, full).map_err(|e| e.to_string())
    }

    /// **Story 6.4: the payments of a kept file, whichever kind it is.** A whole block gives its payments as the consensus codec decodes them;
    /// a pruned record gives their STATEMENTS (everything but the proof, which is empty) after checking that the record's ids, coinbase and lists
    /// hash to the header's `body_root`. Either way the ciphertexts a wallet scans are the ones the block's leaves were made from.
    ///
    /// ⭐ Story 14.8a: the outputs of BOTH payment lists, in leaf order (every one-input payment's pair, then every two-input payment's), so the reads
    /// never drop the sixth list's outputs from a wallet's view.
    pub fn payments_of_kept(&self, kept: &super::agc_block_store::Kept) -> Result<Vec<crate::validation::payment::PaymentOutputs>, String> {
        use super::agc_block_store::Kept;
        use crate::validation::payment::PaymentOutputs;
        match kept {
            Kept::Full(bytes) => self.payments_of_block_bytes(bytes),
            Kept::Pruned(bytes) => {
                let record = crate::blocks::agc_block::pruned::PrunedBlock::from_bytes(bytes).map_err(|e| e.to_string())?;
                record.check_body_root(self.network).map_err(|e| e.to_string())?;
                let one = record.statements().map_err(|e| e.to_string())?;
                let two = record.two_input_statements().map_err(|e| e.to_string())?;
                Ok(one.iter().map(PaymentOutputs::from).chain(two.iter().map(PaymentOutputs::from)).collect())
            },
            Kept::Absent => Err("nothing is kept at this height".into()),
        }
    }

    /// **Story 6.4: the canonical header bytes of a kept file** (what a header sync serves), and nothing after them. ⭐ **Story 15.2: a pruned record
    /// gives `None`**: it holds the digest of `pow_data` and not the bytes, so it cannot give a header whole, and a header a peer could not
    /// re-prove would be served as if this node still held it. A pruning node answers `pruned below F` for it instead.
    pub fn header_bytes_of_kept(&self, kept: &super::agc_block_store::Kept) -> Option<Vec<u8>> {
        use super::agc_block_store::Kept;
        match kept {
            Kept::Full(bytes) => AgcBlock::decode_header(bytes).ok().and_then(|(h, _)| borsh::to_vec(&h).ok()),
            Kept::Pruned(_) | Kept::Absent => None,
        }
    }

    /// Story 9.5: the payments of a block's kept bytes, for the wallet-facing output reads. The decode is the consensus codec's (the same
    /// one that accepted the block), so what it returns is what the block's leaves were made from; `Err` carries its reason, whole.
    ///
    /// Story 14.8a: both lists' outputs, in leaf order (one-input payments first, then two-input payments).
    pub fn payments_of_block_bytes(&self, bytes: &[u8]) -> Result<Vec<crate::validation::payment::PaymentOutputs>, String> {
        use crate::validation::payment::PaymentOutputs;
        let b = AgcBlock::from_bytes(bytes).map_err(|e| e.to_string())?;
        Ok(b.body.payments.iter().map(PaymentOutputs::from).chain(b.body.two_input_payments.iter().map(PaymentOutputs::from)).collect())
    }

    /// **Story 2.6j (DW-236): the header-first check a SYNC runs before it downloads a single body.** `headers` are the canonical
    /// bytes of headers (nothing after each), the first on top of the block at `fork_height`. Bounded by the same bounds as a
    /// reorg, then chained and proved. Writes nothing; costs the sender one real proof of work a header.
    ///
    /// A branch this node *cannot follow* (deeper than the rewind bound, below the retention floor: [`Self::cannot_follow`]) is
    /// STILL chained and proved before that bound is returned, so the bound error comes back only for headers that carried their
    /// proof of work, and a bad header comes back as its own error. That lets a sync tell an honest peer on a split deeper than this
    /// node will take (not the peer's fault; no body is asked for, and [`Self::report_unfollowable_headers`] raises the stuck report
    /// if the branch is heavier, D-82) from a peer whose headers do not authenticate.
    pub fn check_headers_bytes(&self, fork_height: u64, headers: &[Vec<u8>]) -> Result<(), AgcStateError> {
        let tip = self.require_tip()?;
        self.check_branch_lengths(headers)?;
        if let Some(first) = headers.first() {
            self.check_first_block_bytes_not_identical(fork_height, first)?;
        }
        let bounds = self.check_branch_bounds(tip, fork_height, headers.len() as u64);
        if let Err(e) = &bounds {
            if !Self::cannot_follow(e) {
                return bounds;
            }
        }
        let headers = self.decode_headers_exact(headers)?;
        self.authenticate_branch_headers(fork_height, &headers)?;
        bounds
    }

    /// [`choose_fork`](Self::choose_fork) over a branch given as bytes. The same function, the same comparer: this adds a
    /// decode and nothing else (D-81 section 8: fork choice adds no consensus rejection).
    pub fn choose_fork_bytes(&mut self, fork_height: u64, new_branch: &[Vec<u8>]) -> Result<ForkChoice, AgcStateError> {
        self.live()?;
        let blocks = self.decode_new_branch(fork_height, new_branch)?;
        self.choose_fork(fork_height, &blocks)
    }

    /// [`reorg_or_restore`](Self::reorg_or_restore) over both branches given as bytes. `old_branch` is the caller's copy of the
    /// blocks being replaced (it owns the restore, DW-114); it is checked against the chain index before anything is written.
    pub fn reorg_or_restore_bytes(
        &mut self,
        fork_height: u64,
        new_branch: &[Vec<u8>],
        old_branch: &[Vec<u8>],
    ) -> Result<ReorgOutcome, AgcStateError> {
        self.live()?;
        let new_blocks = self.decode_new_branch(fork_height, new_branch)?;
        let old_blocks = self.decode_old_branch(old_branch)?;
        self.reorg_or_restore(fork_height, &new_blocks, &old_blocks)
    }

    fn fail_restore(&mut self, cause: AgcStateError, restore: String) -> AgcStateError {
        let e = AgcStateError::RestoreFailed { cause: cause.to_string(), restore };
        self.poison(e.to_string());
        log::error!(target: "agc::chain_state", "{e}");
        e
    }

    // ---- the operator's repair (DW-127, D-63 §3) ----------------------------------------------------------------

    /// **The one explicit operator command: rewind a store to a named height, and clear its poison marker.** It is the only
    /// thing that ever removes the durable marker (never the thing that set it, never a restart), it names a height (a
    /// deliberate act with a number on it), and it says what it did.
    ///
    /// ⛔ **A bare rewind is irreversible, and a mistyped height discards the wrong blocks (DW-167, D-81 §7).** So it is two
    /// steps (D-63 §3: one command, to a NAMED height, never cleared by the thing that set it, recording why, loud):
    /// [`AgcChainState::repair_plan`] is the **dry run**, which writes nothing and returns exactly which blocks would be discarded;
    /// this function refuses to rewind unless handed a [`RepairConfirmation`] **naming the same height** (and, if the
    /// confirmation recorded it, finding the tip where the dry run saw it).
    ///
    /// ⛔ It is NOT "resync from a checkpoint": D-42's checkpoint forbids reorging away from a chain the node follows and does
    /// not re-point one (D-62 §2), so no such repair exists. What this does is the same thing a rewind does, one block per
    /// atomic batch, **without** the depth cap a peer's request is held to (the operator chose the depth) and **with** the root
    /// window's retention floor (below it the history the rewind needs was evicted and the repair is refused, before anything is
    /// written: the store then needs a resync from scratch, which is the accepted outcome and not a silent one).
    ///
    /// It opens the store without refusing the marker and without asserting alignment (it exists to restore both), refuses (`RepairRefused`)
    /// a store with an engine ahead of the chain index (it does not guess which is right), rewinds to `target`, rebuilds every engine from the store, and
    /// **before it clears the marker checks two things**: the alignment (`check_aligned`: every engine's tip, the number of note
    /// leaves against the stored counts, the note root at the tip) and the tables no header commits to, as far as the store alone can
    /// judge them (`check_uncommitted_tables`, which says what stays unseen). A store that fails either stays poisoned; one
    /// that was only stuck and fails the second is poisoned then (`RepairFoundDamage`). Refused, before anything is written, if
    /// `target` is above the chain index's tip or above any engine's tip (an engine behind the chain cannot be rolled forward: name
    /// a lower height), or below the retention floor. The sidecar marker (DW-166) is cleared last of all, after the store's own.
    pub fn repair_rewind(
        network: Network,
        rules: BaseNodeConsensusManager,
        base: Box<dyn AtomicStore>,
        validator: V,
        randomx: RandomXFactory,
        target: u64,
        confirmation: &RepairConfirmation,
    ) -> Result<RepairReport, AgcStateError> {
        let mut state = Self::open_inner(network, rules, base, validator, randomx, true, None)?;
        let (tip, marker) = state.repair_preflight(target)?;
        if confirmation.to_height != target {
            return Err(AgcStateError::RepairRefused(format!(
                "the confirmation names height {} but the repair targets height {target}: nothing was discarded. A mistyped height \
                 discards the wrong blocks irreversibly, so the two must be the same number",
                confirmation.to_height
            )));
        }
        if let Some(expected) = confirmation.from_height {
            if expected != tip.height {
                return Err(AgcStateError::RepairRefused(format!(
                    "the dry run saw the chain index at height {expected} and it is at {} now: nothing was discarded. Run the dry \
                     run again and confirm what it shows",
                    tip.height
                )));
            }
        }
        let from_height = tip.height;
        for _ in target..from_height {
            state.rewind_one_block_checked(false)?;
        }
        // Rebuild every engine from what is on disk and assert that they are aligned (`check_aligned`), then check the tables no
        // header commits to. Only then is the marker cleared; a store that fails stays poisoned.
        state.try_reload()?;
        if let Err(found) = state.check_uncommitted_tables() {
            let why = format!(
                "{found}. The blocks above height {target} are already discarded. A rewind cannot mend this, so sync from zero: \
                 {RESYNC_FROM_SCRATCH}"
            );
            // A store that was only stuck has no marker yet, and without one it would start over what was just found.
            if marker.is_none() {
                state.poison(why.clone());
            }
            return Err(AgcStateError::RepairFoundDamage(why));
        }
        state.staged.discard();
        let mut chain = state.staged.table(AgcTable::Chain);
        chain.delete(&META_POISON)?;
        state.staged.commit()?;
        // DW-166: the sidecar goes last. If it cannot be removed the repair is reported as failed, because a leftover sidecar
        // would refuse the next open of a store that is in fact repaired.
        if let Some(sc) = &state.sidecar {
            sc.clear().map_err(|e| {
                StoreError::Backend(format!(
                    "the store was repaired but its poison sidecar {} could not be removed ({e}); remove it by hand",
                    sc.path().display()
                ))
            })?;
        }
        // Story 2.6p: a rewound node is no longer judged stuck by a note written before the rewind. Its first sync round raises a
        // fresh report if it still cannot follow.
        if let Some(note) = state.stuck_sidecar() {
            note.clear().map_err(|e| {
                StoreError::Backend(format!(
                    "the store was repaired but its stuck note {} could not be removed ({e}); remove it by hand",
                    note.path().display()
                ))
            })?;
        }
        log::warn!(
            target: "agc::chain_state",
            "REPAIRED: the chain state was rewound from height {from_height} to {target} by an operator and its poison marker \
             was cleared (it said: {})",
            marker.as_deref().unwrap_or("no marker")
        );
        Ok(RepairReport { from_height, to_height: target, cleared_marker: marker })
    }

    /// **What the repair checks besides the alignment.** A header commits to the note root and the body, not to these tables, so no
    /// peer and no later block would show them wrong. Read from the store alone; it stages nothing. `Err` names the check.
    ///
    /// - **City counters**: every live city's row against the mint rule at the tip (`audit::audit_entitlement`). A wrong counter
    ///   that still fits the rule is not seen.
    /// - **Spent set**: its rows, counted one by one, against its stored count. A row that holds a wrong height is not seen.
    /// - **Foundation balance**: the boundaries up to the tip less the recorded payments and term fees
    ///   (`audit::audit_foundation_balance`). A record damaged together with the balance is not seen.
    ///
    /// Not checked: among others, the award rows, the city keys, the term decisions, and whether each `demurrage_in` is the sum of
    /// its city's payments (only the blocks show that: `audit::audit_city_counters`).
    fn check_uncommitted_tables(&self) -> Result<(), String> {
        audit::audit_entitlement(self).map_err(|e| format!("the city counters check failed: {e}"))?;
        let rows = self.nullifiers.count_rows().map_err(|e| format!("the spent set check failed: {e}"))?;
        let stored = self.nullifiers.count();
        if rows != stored {
            return Err(format!("the spent set check failed: it holds {rows} rows and its stored count is {stored}"));
        }
        audit::audit_foundation_balance(self).map_err(|e| format!("the Foundation balance check failed: {e}"))?;
        Ok(())
    }

    /// **The dry run of [`AgcChainState::repair_rewind`] (DW-167): exactly what it would discard, and nothing written.** It runs
    /// every refusal the repair runs, in the same function (`repair_preflight`), so a plan that comes back is a repair that
    /// would be allowed. The returned plan lists every block that would be discarded, with its hash, and carries the
    /// confirmation that would execute it.
    pub fn repair_plan(
        network: Network,
        rules: BaseNodeConsensusManager,
        base: Box<dyn AtomicStore>,
        validator: V,
        randomx: RandomXFactory,
        target: u64,
    ) -> Result<RepairPlan, AgcStateError> {
        let state = Self::open_inner(network, rules, base, validator, randomx, true, None)?;
        let (tip, marker) = state.repair_preflight(target)?;
        let mut discards = Vec::new();
        for height in (target + 1)..=tip.height {
            let record = state.require_record(height)?;
            discards.push(DiscardedBlock { height, hash: record.hash });
        }
        Ok(RepairPlan { from_height: tip.height, to_height: target, discards, marker })
    }

    /// Every refusal a repair to `target` is subject to, before anything is written. Shared by the dry run and the repair, so
    /// they cannot disagree. Returns the chain index's tip and what the marker (store or sidecar) says.
    fn repair_preflight(&self, target: u64) -> Result<(Tip, Option<String>), AgcStateError> {
        let marker = {
            let chain = self.staged.table(AgcTable::Chain);
            match read_poison(&*chain) {
                Ok(Some(m)) => Some(m),
                Ok(None) => None,
                Err(e) => Some(e.to_string()),
            }
        };
        let marker = match (&self.sidecar, marker) {
            (_, Some(m)) => Some(m),
            (Some(sc), None) => sc.read().ok().flatten().map(|n| n.describe()),
            (None, None) => None,
        };
        let tip = self.tip.ok_or_else(|| AgcStateError::RepairRefused("the store holds no chain to rewind".into()))?;
        if target > tip.height {
            return Err(AgcStateError::RepairRefused(format!(
                "height {target} is above the chain index's tip {}: a repair rewinds, it never goes forward",
                tip.height
            )));
        }
        let lowest_engine = [
            self.notes.tip_height(),
            self.roots.tip_height(),
            self.nullifiers.tip_height(),
            self.cities.tip_height(),
            self.awards.tip_height(),
        ]
        .into_iter()
        .map(|t| t.unwrap_or(0))
        .chain(self.widths.tip_height())
        .min()
        .unwrap_or(0);
        if target > lowest_engine {
            return Err(AgcStateError::RepairRefused(format!(
                "height {target} is above an engine's tip ({lowest_engine}): an engine behind the chain index cannot be rolled \
                 forward; name a height at or below {lowest_engine}"
            )));
        }
        // Story 8.4: the Foundation's tip is a boundary height, not a block height, so it is not in `lowest_engine`. It can be
        // rolled back to `target` only if it already reached `target`'s last boundary; one that is behind cannot be rolled forward.
        let target_boundary = target - target % self.blocks_per_epoch;
        if self.foundation.tip_height().is_none_or(|t| t < target_boundary) {
            return Err(AgcStateError::RepairRefused(format!(
                "the Foundation's last settled boundary is {:?}, behind height {target}'s boundary {target_boundary}: an engine \
                 behind the chain index cannot be rolled forward; resync this store",
                self.foundation.tip_height()
            )));
        }
        let floor = self.roots.rewind_floor();
        if target < floor {
            return Err(AgcStateError::RepairRefused(format!(
                "height {target} is below the root window's retention floor {floor}: the history a rewind needs was evicted; \
                 this store cannot be repaired by rewinding and must be resynced: {RESYNC_FROM_SCRATCH}"
            )));
        }
        // Engines ahead of the chain index (a commit that landed in some tables and not in the chain index cannot happen in one
        // batch, but a store from another fault can look like it) are REFUSED, not trimmed: the repair does not guess.
        let ahead = |t: Option<u64>| t.is_some_and(|t| t > tip.height);
        let any_ahead = ahead(self.notes.tip_height()) ||
            ahead(self.roots.tip_height()) ||
            ahead(self.nullifiers.tip_height()) ||
            ahead(self.cities.tip_height()) ||
            ahead(self.awards.tip_height()) ||
            ahead(self.foundation.tip_height()) ||
            ahead(self.widths.tip_height());
        if any_ahead {
            return Err(AgcStateError::RepairRefused(
                "an engine is ahead of the chain index; the repair does not guess which of them is right: resync this store".into(),
            ));
        }
        Ok((tip, marker))
    }

    /// **Tests only** (`cfg(test)` or the `fault-injection` feature): see [`AtomicStore::inject_fault_at`].
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn inject_fault_at(&self, index: Option<usize>) {
        self.staged.inject_fault_at(index);
    }

    /// **Tests only**: the fault fires in a later batch (see [`AtomicStore::inject_fault_in_batch`]): the way a test
    /// faults the second block of a chunked rewind, or the first apply after a rewind.
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn inject_fault_in_batch(&self, batches_to_skip: usize, index: Option<usize>) {
        self.staged.inject_fault_in_batch(batches_to_skip, index);
    }

    /// **Tests only**: a smaller bad-block list, so a test can fill it without mining `MAX_BAD_BLOCKS` blocks.
    #[cfg(test)]
    pub(crate) fn set_bad_block_capacity(&mut self, cap: usize) {
        self.bad_blocks = BadBlocks::new(cap);
    }

    /// **Story 12.30 (D-231): the consensus rules this state was opened with**, whose founder checkpoint policy and store the host's
    /// submit door and its retry on each new tip read. Read-only.
    pub fn rules(&self) -> &BaseNodeConsensusManager {
        &self.rules
    }

    /// **Story 4.4 (D-202): the operator's opt-in** (`--enforce-retired-checkpoints`): keep honouring checkpoints published after `R`.
    /// Default off, in which case such a checkpoint is advisory: warned about, never held, never binding (`launch-security.md` A.4).
    pub fn set_enforce_retired_checkpoints(&mut self, enforce: bool) {
        self.enforce_retired_checkpoints = enforce;
    }

    /// **Story 4.4 (D-202): where binding checkpoints end on THIS chain**, `R = min(R_a, R_b)` (`launch-security.md` A.1), read from the
    /// followed chain's own records (never a cache), as far as its tip: `None` while neither trigger has fired. The block at `R` is the
    /// first retired one. See [`retirement`].
    pub fn retirement(&self) -> Result<retirement::Retirement, AgcStateError> {
        self.readable()?;
        let Some(tip) = self.tip_height()? else {
            return Ok(retirement::Retirement::default());
        };
        retirement::compute(
            self.blocks_per_epoch,
            self.retirement_h,
            tip,
            |h| Ok(self.record(h)?.map(|r| r.accumulated_difficulty)),
            |h| Ok(self.record(h)?.map(|r| r.generated_after)),
        )
    }

    /// Story 4.4: has this node's own chain reached `R` (`R <= tip`)? One-way along a chain, so once true it stays true as it grows.
    pub fn checkpoints_retired(&self) -> Result<bool, AgcStateError> {
        let Some(tip) = self.tip_height()? else {
            return Ok(false);
        };
        Ok(self.retirement()?.height().is_some_and(|r| r <= tip))
    }

    /// **Tests only**: a lower `H`, so a test can graduate the chain without a hashrate.
    #[cfg(test)]
    pub(crate) fn set_retirement_h(&mut self, h: u64) {
        self.retirement_h = h;
    }

    /// **Tests only**: a lower rewind bound, so a test can cross it without building 720 blocks.
    #[cfg(test)]
    pub(crate) fn set_max_rewind_depth(&mut self, depth: u64) {
        self.max_rewind_depth = depth;
    }

    /// **Tests only**: a lower total-bytes bound for a branch, so a test can cross it without building a gigabyte.
    #[cfg(test)]
    pub(crate) fn set_max_branch_bytes(&mut self, bytes: u128) {
        self.max_branch_bytes = bytes;
    }

    /// **Story 17.20: the header version the constants schedule for `height`** (the oldest valid version of that height's range): what a template's header
    /// carries and what its body's list set, `body_root` and weight are computed under.
    pub fn scheduled_version(&self, height: u64) -> u16 {
        *self.rules.consensus_constants(height).valid_blockchain_version_range().start()
    }

    /// ⭐ **Story 17.21: the bytes the list counts of the NEXT block take on the wire** (4 B a list of the set its scheduled version names): what a template reserves
    /// for an empty block's list trailer, so a version that adds a list never overshoots the cap by its count.
    pub fn next_block_counts_wire_bytes(&self) -> Result<usize, AgcStateError> {
        let tip = self.require_tip()?;
        let version = self.scheduled_version(tip.height + 1);
        Ok(crate::blocks::agc_block::lists::counts_wire_bytes(crate::blocks::agc_block::lists::resolve(version)?))
    }

    /// **Story 2.6g (D-103): the header shell a miner mines.** Everything the node knows about the next header: the oldest valid
    /// version, `tip + 1`, the tip's hash, the preview's two roots, a timestamp of `max(now, median of the parents + 1, highest of the
    /// parents - future time limit)` (so it passes both rules on the parents' stamps whatever the wall clock says), and an EMPTY proof of work (`RandomXM`, no data) and a zero
    /// nonce. The miner supplies the proof of work; nothing else about the header is the miner's to choose.
    pub fn template_header(&self, preview: &BlockPreview, now_secs: u64) -> Result<AgcBlockHeader, AgcStateError> {
        let tip = self.require_tip()?;
        let lowest = self.lowest_timestamp_of_next_block()?.as_u64();
        Ok(AgcBlockHeader {
            version: self.scheduled_version(tip.height + 1),
            height: tip.height + 1,
            prev_hash: tip.hash,
            timestamp: EpochTime::from(now_secs.max(lowest)),
            note_root: preview.note_root,
            body_root: preview.body_root,
            pow: ProofOfWork::new(ALGO),
            nonce: 0,
        })
    }

    /// Median of the last `n` parent timestamps, as the next block must beat (for a miner choosing a timestamp).
    pub fn median_timestamp_of_parents(&self) -> Result<EpochTime, AgcStateError> {
        Ok(calc_median_timestamp(&self.timestamps_of_parents()?)?)
    }

    /// The lowest stamp the next block may carry: above the median of its parents' stamps, and at most the future time limit below the
    /// highest of them. The second is above this machine's clock only when that clock went back after it took the parents.
    pub fn lowest_timestamp_of_next_block(&self) -> Result<EpochTime, AgcStateError> {
        let parents = self.timestamps_of_parents()?;
        let above_median = calc_median_timestamp(&parents)?.as_u64().saturating_add(1);
        let constants = self.rules.consensus_constants(self.require_tip()?.height + 1);
        let below_highest = lowest_timestamp_below_highest(&parents, constants.future_time_limit_seconds());
        Ok(EpochTime::from(above_median.max(below_highest.map_or(0, |t| t.as_u64()))))
    }

    /// The stamps the next block's stamp is judged against.
    fn timestamps_of_parents(&self) -> Result<Vec<EpochTime>, AgcStateError> {
        self.readable()?;
        let tip = self.require_tip()?;
        let constants = self.rules.consensus_constants(tip.height + 1);
        let count = (constants.median_timestamp_count() as u64).min(tip.height + 1);
        let mut ts = Vec::new();
        for h in (tip.height + 1 - count)..=tip.height {
            ts.push(EpochTime::from(self.require_record(h)?.timestamp));
        }
        Ok(ts)
    }
}

/// What a node reports about its AGC chain state (DW-165): the one place poison and the stuck report are turned into a status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StateHealth {
    Healthy,
    /// The node cannot follow the heaviest chain (D-62 §2): it keeps validating on a chain that is no longer the network's.
    Stuck(StuckReport),
    /// The state refuses everything until an operator repairs it (DW-127).
    Poisoned(String),
}

impl StateHealth {
    /// `true` if the node must not present itself as ready.
    pub fn is_unhealthy(&self) -> bool {
        !matches!(self, StateHealth::Healthy)
    }
}

/// Story 2.6p: the note a stuck report is written as, and the report a note restores.
fn stuck_note_of(r: &StuckReport) -> StuckNote {
    StuckNote {
        branch_len: r.branch_len,
        refusals: r.refusals,
        branch_work: r.branch_work,
        branch_tip_hash: r.branch_tip_hash,
        fork_hash: r.fork_hash,
        ..StuckNote::new(r.tip_height, r.fork_height, r.branch_tip_height, r.floor, &r.reason)
    }
}

fn stuck_report_of(n: &StuckNote) -> StuckReport {
    StuckReport {
        tip_height: n.tip_height,
        fork_height: n.fork_height,
        branch_len: n.branch_len,
        floor: n.floor,
        reason: n.reason.clone(),
        refusals: n.refusals,
        branch_work: n.branch_work,
        branch_tip_height: n.branch_tip_height,
        branch_tip_hash: n.branch_tip_hash,
        fork_hash: n.fork_hash,
    }
}

/// Story 2.6p: the operator procedure for a node stuck below what a rewind can reach. It is a procedure, not a protocol: the
/// node re-downloads the chain from its peers like a new one.
pub const RESYNC_FROM_SCRATCH: &str = "stop the node, delete the `agc_state` and `agc_blocks` directories beside its `db` \
     (keep the identity and the config), name peers on the chain you want in `force_sync_peers`, and start it: it syncs the chain \
     from them from genesis (without that setting it may rejoin the chain it was on). Nothing is lost that the network does not hold";

/// Story 2.6p: what a stuck node's log tells the operator to run, for a refused branch forking at `fork_height` when the lowest
/// rewind target was `floor`.
pub fn resync_instruction(fork_height: u64, floor: u64) -> String {
    if fork_height >= floor {
        format!(
            "TO RESYNC: stop the node, run `agc_node --repair-agc-state {fork_height}` (a dry run that lists every block it would \
             discard; any height from {floor} to {fork_height} works, {fork_height} loses the least), then run it again with \
             `--confirm-repair {fork_height}` (the same number), name peers on the heavier chain in `force_sync_peers`, and restart \
             the node: it syncs from them from there (without that setting it may take back the blocks it just discarded, from a \
             peer that is still on them). When it is on that chain, take the setting out and restart."
        )
    } else {
        format!(
            "THE FORK POINT {fork_height} IS BELOW WHAT THIS NODE CAN REWIND TO ({floor}), so the repair command cannot help: \
             {RESYNC_FROM_SCRATCH}."
        )
    }
}

/// **Story 2.6p: who may use the repair command to resync, decided before anything is written.** A store that is poisoned may
/// always be repaired (the 2.6d rule). Otherwise the node must be STUCK (the engine left a stuck note beside the store) and the
/// target must be at or below the refused branch's fork point, or the rewound node would still sit on the chain it was shown to be
/// behind. Never automatic: the caller is the operator's command, and the confirmation is still the caller's to demand.
pub fn check_repair_allowed(store_dir: &std::path::Path, plan: &RepairPlan) -> Result<RepairKind, AgcStateError> {
    if plan.marker.is_some() {
        return Ok(RepairKind::Poisoned);
    }
    match sidecar::stuck_note_in(store_dir) {
        Err(e) => Err(AgcStateError::RepairRefused(format!(
            "the stuck note beside the store could not be read ({e}): nothing was discarded. The node is not marked poisoned, so \
             the command cannot tell whether it is stuck; if it is, {RESYNC_FROM_SCRATCH}"
        ))),
        Ok(None) => Err(AgcStateError::RepairRefused(
            "this node is NOT STUCK and its chain state is not poisoned: it has not been shown a heavier chain it cannot follow, so \
             there is nothing to resync and nothing was discarded. (A stuck node says so in its log and in its readiness status.)"
                .into(),
        )),
        Ok(Some(note)) if note.floor > note.fork_height => Err(AgcStateError::RepairRefused(format!(
            "this node is stuck, but the heavier chain forks at height {}, below what it can rewind to ({}): no height satisfies the \
             command, so it cannot help. Nothing was discarded. To recover: {RESYNC_FROM_SCRATCH}",
            note.fork_height, note.floor
        ))),
        Ok(Some(note)) if plan.to_height > note.fork_height => Err(AgcStateError::RepairRefused(format!(
            "height {} is above the fork point {} of the heavier chain this node cannot follow: rewinding there would leave it on \
             the chain it is stuck on. Name a height from {} to {}. Nothing was discarded.",
            plan.to_height, note.fork_height, note.floor, note.fork_height
        ))),
        Ok(Some(note)) => Ok(RepairKind::Stuck(note)),
    }
}

/// Why a repair is allowed (Story 2.6p).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RepairKind {
    Poisoned,
    Stuck(StuckNote),
}

/// One block a repair would discard (DW-167).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscardedBlock {
    pub height: u64,
    pub hash: [u8; 32],
}

/// **What a repair to `to_height` would do, exactly, from a dry run that wrote nothing (DW-167).**
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepairPlan {
    /// The chain index's tip now.
    pub from_height: u64,
    /// The height the store would be rewound to.
    pub to_height: u64,
    /// Every block that would be discarded, lowest first: `to_height + 1 ..= from_height`.
    pub discards: Vec<DiscardedBlock>,
    /// What the poison marker (the store's, or else the sidecar's) says, if there is one.
    pub marker: Option<String>,
}

impl RepairPlan {
    /// The confirmation that executes exactly this plan: it names the height and the tip the dry run saw.
    pub fn confirmation(&self) -> RepairConfirmation {
        RepairConfirmation { to_height: self.to_height, from_height: Some(self.from_height) }
    }
}

/// **The explicit confirmation a repair needs (DW-167):** the height the operator means to rewind to, typed a second time. A
/// repair whose confirmation names another height is refused before anything is discarded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepairConfirmation {
    pub to_height: u64,
    /// The tip the dry run saw, if the confirmation came from [`RepairPlan::confirmation`]: a repair that finds the chain
    /// elsewhere is refused.
    pub from_height: Option<u64>,
}

impl RepairConfirmation {
    /// A confirmation that names `height` and nothing else (what a command-line `--confirm-repair <HEIGHT>` is).
    pub fn naming(height: u64) -> Self {
        RepairConfirmation { to_height: height, from_height: None }
    }
}

/// What the operator's repair did (`AgcChainState::repair_rewind`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepairReport {
    /// The chain index's tip before the repair.
    pub from_height: u64,
    /// The height the store was rewound to: the chain index's tip now.
    pub to_height: u64,
    /// What the poison marker said, if there was one.
    pub cleared_marker: Option<String>,
}

/// What `reorg_or_restore` did.
#[derive(Debug)]
pub enum ReorgOutcome {
    /// The new branch is the chain now.
    Switched(Vec<AppliedBlock>),
    /// The new branch was refused (`cause`). `restored` is `true` if the chain had already been rewound and the old branch
    /// was put back (the tip and every engine are what they were before the call), `false` if the refusal came before
    /// anything was written.
    Refused { cause: AgcStateError, restored: bool },
}

/// What a reorg's pre-check has already judged of the branch above the fork: one sample per block (for the difficulty and the
/// median-timestamp windows), and each seed a branch block was the first to use (for the seed-age rule). Empty for an
/// ordinary apply.
#[derive(Default)]
struct BranchSoFar {
    samples: Vec<WindowSample>,
    seeds: Vec<(Vec<u8>, u64)>,
}

impl BranchSoFar {
    /// What a header just authenticated at `height` adds to the context the next header of the branch is judged against.
    fn extend_with(&mut self, f: &HeaderFacts, height: u64) {
        self.samples.push(WindowSample { timestamp: f.timestamp, target: f.target, adjusted: f.adjusted });
        if f.seed_is_new {
            self.seeds.push((f.seed.clone(), height));
        }
    }
}

/// What step 1 learned that the apply records.
#[derive(Clone, Debug)]
struct HeaderFacts {
    timestamp: u64,
    target: u64,
    adjusted: u64,
    seed: Vec<u8>,
    seed_is_new: bool,
}

/// A block's money, derived once (`economics`).
struct Economics {
    reward: u128,
    penalty: u128,
    amount: u128,
}

/// What steps 2 to 4 settled about a body: its money, the coinbase note it mints, the leaves it appends.
struct Plan {
    economics: Economics,
    own_note: CoinbaseNote,
    leaves: Vec<NoteLeaf>,
    /// The cities the judging pass found the block touching (`None`: the block carries no Mechanism 3 items, so nothing was judged).
    /// The apply compares it with the cities the real counters were credited: two derivations of one set must agree.
    judged_touched: Option<Vec<u32>>,
    /// Story 2.19: the releases the judging pass ran, in block order, whose notes `leaves` ends with. The apply compares what the real
    /// award store releases with them: two derivations of one list must agree.
    judged_releases: Vec<JudgedRelease>,
    /// Story 9.2: the tree index of the block's first leaf (the tree's size before it), and the openings of its non-coinbase public notes.
    first_index: u64,
    public_notes: Vec<PublicNoteRecord>,
}

/// Story 9.2: a leaf's offset inside its block. A block cannot hold 2^32 leaves (its byte cap is far below), so this is a defence.
/// One block of a branch decoded: a finished unit of work, so a heartbeat (Story 25.4).
fn decode_one_block(bytes: &Vec<u8>) -> Result<AgcBlock, AgcStateError> {
    let block = AgcBlock::from_bytes(bytes)?;
    crate::chain_storage::chain_model_watchdog::beat();
    Ok(block)
}

fn leaf_offset(n: usize) -> Result<u32, AgcStateError> {
    u32::try_from(n).map_err(|_| AgcStateError::CorruptRecord(format!("a block with {n} leaves")))
}

/// **Story 13.1 (F-2, DW-351; the Story 2.19 precedent, now by type): a note's derivation error, classified.** The hasher failing is THIS
/// node's fault (a dead `bb` child, DW-156) and must never put an honest block on the bad-block list, so it is `Hash` (a machine fault); a
/// `pk` or an amount no note can hold stays a verdict on the block. `NoteDeriveError` keeps the two apart, so every `?` on a derivation
/// (the block's own coinbase, a matured coinbase, a release note) classifies correctly, and no hasher failure can reach `AgcBlockError`.
impl From<NoteDeriveError> for AgcStateError {
    fn from(e: NoteDeriveError) -> Self {
        match e {
            NoteDeriveError::Hasher(fault) => AgcStateError::from(fault),
            NoteDeriveError::Block(b) => AgcStateError::Block(b),
        }
    }
}

/// The only conversion a [`HasherFault`] has. A refused non-canonical input (D-61) is a verdict on whoever supplied it and is the block's.
/// (Story 14.3: it was the only fault a hasher could still have been blamed for once the dead-`bb` branch is counted out; the match is
/// exhaustive, so a second `Poseidon2Error` variant must choose here.)
impl From<HasherFault> for AgcStateError {
    fn from(e: HasherFault) -> Self {
        match e.0 {
            Poseidon2Error::NonCanonical { .. } => {
                AgcStateError::Block(AgcBlockError::Invalid(format!("a note input is not a canonical field element: {}", e.0)))
            },
        }
    }
}

/// What the judging pass hands `plan_block` (Story 2.18, 2.19).
struct JudgedItems {
    /// The items' total fee.
    fee: u128,
    /// The cities the block touches (`None`: no items, so nothing was judged).
    touched: Option<Vec<u32>>,
    releases: Vec<JudgedRelease>,
}

/// One stage release as the judging pass ran it: the award's `C`, the checkpoint, and what the release paid and to whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct JudgedRelease {
    c: [u8; 32],
    bps: u16,
    released: Released,
}

/// Story 26.9: the block's two size limits, as the block check asks them.
pub(crate) fn kat_block_size(k: &mut crate::blocks::genesis_kats::Kat) {
    let whole = |fee_weight: u128| crate::blocks::agc_block::max_whole_block_bytes(fee_weight);
    for max in [0u128, 100_000, 1 << 25] {
        for fee_weight in [0, max, max + 1] {
            for size in [0, whole(max), whole(max) + 1] {
                k.flag(check_block_size(fee_weight, size, max).is_ok());
            }
        }
    }
}
