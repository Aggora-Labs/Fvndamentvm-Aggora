// Copyright 2026. The AggoraCoin Project
//
// Story 2.6f (D-101): **the seam between `BlockchainDatabase` and the other chain model.**
//
// Story 2.6n (D-112 input 1): the driver is held by a STANDALONE [`ChainModelHandle`] (below), no longer by `BlockchainDatabase`
// (deleted by Story 2.6t). The trait is defined HERE,
// in `chain_storage`, and names no type of the other model: **bytes in, outcome out**. The model decodes its own bytes; this
// type learns none of its types, and Story 4.3's founder-checkpoint lines in the legacy reorg path are not touched.
//
// ## Which environment is authoritative (Heiko's standing assumption, 2026-10-13)
//
// When the flag is TRUE, exactly one LMDB environment is authoritative for chain state: **`<data_dir>/agc_state`**, the model's
// own. Every entry point of this trait reads and writes that environment ALONE, and `BlockchainDatabase` never writes the
// legacy `db` on these paths. So a block is written to exactly ONE environment, and the crash-consistency question across two
// environments (DW-226) does not arise for a block: there is nothing to keep atomic between them. The legacy `db` holds only
// what the node opened it with (its own genesis). If a later story ever writes both for one block (a block store, Story 6.4),
// DW-226's crash consistency becomes that story's, and this paragraph must be revised in the same change.
//
// ## Blocking
//
// Every method here BLOCKS until the model's thread answers (an apply can take as long as a proof verification). Callers on an
// async path use `spawn_blocking`. Only `health` carries a timeout, because it is asked on a schedule and must never wedge
// behind a long command (DW-228).
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;

use crate::validation::payment::PaymentOutputs;

/// A block the model applied, copied field for field from the model's own report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenBlock {
    pub height: u64,
    pub hash: FixedHash,
    pub note_root: [u8; 32],
    pub leaves_appended: usize,
    pub coinbase_amount: u128,
    pub width_penalty: u128,
    pub writes: usize,
}

/// The model's tip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrivenTip {
    pub height: u64,
    pub hash: FixedHash,
}

/// **Story 2.6g (D-103): a block template**, as the model derived it. `block_bytes` is the template as an UNMINED block in the
/// model's canonical encoding, with an empty proof of work for the miner to fill in; the other fields are the model's report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenTemplate {
    /// The height the block would have.
    pub height: u64,
    pub block_bytes: Vec<u8>,
    /// The coinbase amount the node derived for it.
    pub coinbase_amount: u128,
    /// `Some(n)` when the template DEGRADED to coinbase-only after dropping `n` payments (D-85 §7).
    pub degraded_after: Option<usize>,
    /// **Story 19.11b: the difficulty the block's proof of work must clear** (the node's own number for this height: the adjusted target the
    /// header check compares the achieved difficulty with). Read from the same state the template was built from; it changes no rule.
    pub target_difficulty: u64,
    /// **Story 19.11b: the merge-mining hash of the template's header** (`merge_mining_hash_for_network`, the value the node computes and checks), carried for the miner.
    pub merge_mining_hash: [u8; 32],
    /// **Story 19.11b: the aux-chain id the merge-mining check is given** (`AgcChainState::aux_chain_id`), the chain id the merge-mining tag commits to.
    pub chain_id: [u8; 32],
}

/// What fork choice decided: the branch is strictly stronger by the ONE consensus comparer, or the call was an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrivenForkChoice {
    pub fork_height: u64,
    pub branch_len: usize,
    pub replaced_work: u128,
    pub replacing_work: u128,
}

/// **A chain proven by its headers alone**, from a block of this node's own chain (`fork`) up to `tip`. It may be far longer than a branch this
/// node would switch to, and it holds none of the headers.
#[derive(Clone)]
pub struct HeaderTrail {
    pub fork: DrivenTip,
    pub tip: DrivenTip,
    /// The work of the whole chain up to `tip`.
    pub work: u128,
    /// What the engine needs to judge the next header. Only the engine reads it.
    pub context: std::sync::Arc<dyn std::any::Any + Send + Sync>,
}

impl HeaderTrail {
    /// The trail that begins at `fork`, a block of this node's chain with this `work`.
    pub fn at(fork: DrivenTip, work: u128) -> Self {
        Self { fork, tip: fork, work, context: std::sync::Arc::new(()) }
    }
}

/// What a reorg attempt did. `Refused` carries the model's own refusal whole.
#[derive(Debug)]
pub enum DrivenReorg {
    /// The new branch is the chain now.
    Switched(Vec<DrivenBlock>),
    /// The new branch was refused. `restored` is `true` if the chain had been rewound and the old branch was put back.
    Refused { cause: DriverError, restored: bool },
}

/// What the model says about itself. A node that is refusing valid blocks must SAY SO.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DriverHealth {
    Healthy,
    /// The model cannot follow the heaviest chain; the text is the model's own report, whole.
    Stuck(String),
    /// The model refuses everything until an operator repairs it.
    Poisoned(String),
}

/// **Story 25.11: what the model had committed when its thread began the branch command it is in now** (checking a branch's
/// headers, weighing it, or replacing blocks with it). For a status report only: see
/// [`ChainModelDriver::report_tip_while_busy`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusyTip {
    pub tip: Option<DrivenTip>,
    /// The model's health as it was then.
    pub health: DriverHealth,
    /// `true` while blocks are being replaced: `tip` is the one held before, and the chain is moving off it.
    pub switching: bool,
}

/// The status `BlockchainDatabase` reports for its other chain model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChainModelStatus {
    /// No other model is installed (every network today): nothing to report.
    NoChainModel,
    Healthy,
    /// The model cannot follow the heaviest chain (the model's own report, whole).
    Stuck(String),
    /// The model refuses everything until an operator repairs it.
    Poisoned(String),
    /// The model did not answer: its thread is gone or was busy past the timeout. ⛔ An error asking is NEVER mapped to
    /// healthy (DW-228).
    Unavailable(String),
}

impl ChainModelStatus {
    /// `true` for everything but "no model" and "healthy".
    pub fn is_unhealthy(&self) -> bool {
        !matches!(self, ChainModelStatus::NoChainModel | ChainModelStatus::Healthy)
    }
}

/// Why a driver call failed.
#[derive(Debug, thiserror::Error)]
pub enum DriverError {
    /// The slot is empty: the node runs the legacy model.
    #[error("no other chain model is installed on this node")]
    NoChainModel,
    /// The model's thread did not answer: it is gone (it panicked or was dropped) or, for `health`, it was busy past the
    /// timeout. Distinct from a refusal by the model, so a caller can tell a dead engine from a store failure (DW-228).
    #[error("the chain model is unavailable: {0}")]
    Unavailable(String),
    /// The model's own error, whole and unparaphrased (downcast it with [`DriverError::model_error`]).
    #[error(transparent)]
    Model(Box<dyn std::error::Error + Send + Sync + 'static>),
    /// Story 2.6g: the model FAILED on its own side (a store error, a poisoned or uninitialised state, a missing mempool, a
    /// verifier outage), not because the request was bad. Distinct from `Model` so a server can answer `internal`, not
    /// `invalid_argument`. Carried whole, like `Model`.
    #[error(transparent)]
    ModelFault(Box<dyn std::error::Error + Send + Sync + 'static>),
}

impl DriverError {
    /// The model's own error, if this is one.
    pub fn model_error(&self) -> Option<&(dyn std::error::Error + Send + Sync + 'static)> {
        match self {
            DriverError::Model(e) | DriverError::ModelFault(e) => Some(e.as_ref()),
            _ => None,
        }
    }
}

/// **Story 3.3c: where a payment is, as the model sees it.** Looked up by the payment's nullifier, which is what the model's
/// pool and its spent set are keyed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrivenPaymentState {
    /// Neither in the pool nor spent on the chain (never seen, evicted, or dropped as stale).
    Unknown,
    /// In the model's mempool, not yet in a block.
    Pending,
    /// The nullifier was first spent at this height on the model's current chain.
    Included { height: u64 },
}

/// **Story 3.3c:** the answer to "where is my payment", with what a wallet needs to judge how final it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrivenPaymentStatus {
    pub state: DrivenPaymentState,
    /// The model's tip height (`None` before its genesis).
    pub tip_height: Option<u64>,
    /// How many blocks deep a payment must be before this node would no longer reorganise it away (the model's
    /// `MAX_REWIND_DEPTH`). A wallet that deletes its copy of a payment sooner can lose it to a reorg.
    pub safe_depth: u64,
}

/// **Story 16.22 (D-805 section 6): whether the payment the pool holds for a pending nullifier is the payment the caller asked about.**
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DrivenPendingIs {
    /// The caller sent no payment (or the node could not decode it): nothing was compared.
    #[default]
    NotAsked,
    /// The pool holds this payment: every field equal, the proof ignored (a proof variant is the same payment, DW-711).
    This,
    /// The pool holds a DIFFERENT payment of the same coin; the caller's is not pooled.
    Other,
}

/// **Story 16.22:** what a node says about a PENDING payment beyond "pending": which payment its pool holds, and whether it has seen a verified
/// conflicting payment of the same coin (held beside the pool, never mined by this node's template).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct DrivenPendingDetail {
    pub pending_is: DrivenPendingIs,
    pub conflict_seen: bool,
}

/// **Story 3.3c:** one city's public counters, read from the model's chain state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrivenCityCounter {
    /// The sum of every `owed` credited to the city on the current chain (Mechanism 2).
    pub demurrage_in: u128,
    /// What the city has paid out (Mechanism 3).
    pub outflow: u128,
    /// **Story 11.3, ADDITIVE:** the plain-10 % cap the node FROZE at the boundary of `cap_epoch` (`mechanisms.md` §2, D-209). It is the
    /// stored figure, never recomputed by the caller. Meaningful only when `cap_epoch` is `Some`.
    pub epoch_cap: u128,
    /// How much has moved from the treasury into awards so far in `cap_epoch` (the node's stored counter).
    pub claimed_in_epoch: u128,
    /// The epoch the cap above was opened for; `None` before the first block after genesis opens one.
    pub cap_epoch: Option<u32>,
    /// `available` (`inflow - outflow - encumbered_live`, `design.md` §5.2) at the tip's epoch, derived by the node on this call.
    pub available: u128,
}

/// **Story 16.9 (DW-522): one page of every roster city's public counters**, read at ONE tip. The request names a page and never a city, so
/// what a wallet sends is a function of the chain alone (I-7: a counter read returns every city).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenCityCountersPage {
    /// The tip this page was read at: a wallet requires every page of one read to carry the same pair.
    pub tip_height: u64,
    pub tip_hash: [u8; 32],
    /// The live roster's length (genesis cities plus added ones), so the reader knows how many pages there are.
    pub total_cities: u32,
    /// How many cities a full page holds ([`CITY_COUNTERS_PAGE`]).
    pub page_size: u32,
    /// The page index served.
    pub page: u32,
    /// The cities `page * page_size ..` in roster order (a full page, or the rest of the roster on the last).
    pub cities: Vec<DrivenCityCounter>,
}

/// **Story 16.9 (I-10, D-26):** how many cities one counters page holds. At the worst case (every 128-bit counter at `u128::MAX`, 39 digits)
/// an entry is under 230 bytes on the wire, so a page is under 230 KB: far below the wallet client's own 4 MiB decode limit and the server's
/// `MAX_GRPC_MESSAGE_SIZE` (8 MiB). 28,414 cities are 29 pages.
pub const CITY_COUNTERS_PAGE: u32 = 1_000;

/// **Story 10.6 (D-208, D-211): where a city's accrual comes from in the term the tip is in.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrivenRateSource {
    /// The genesis zone schedule (no decision names this city for the term).
    Genesis,
    /// A complete Foundation decision gave the city this term's rate.
    Decision,
    /// An ADDED city in a term no decision rates: it accrues zero (D-215 item 2).
    AddedUndecided,
}

/// **Story 10.6: the latest seal for the next term boundary** (the seal row and its progress counter; nothing is recomputed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenTermSeal {
    pub revision: u32,
    pub chunk_count: u32,
    /// How many of the seal's chunks have landed.
    pub chunks_received: u32,
    /// `chunks_received == chunk_count`: only then does the decision apply (D-211); a sealed, incomplete one is not final.
    pub complete: bool,
    pub merkle_root: [u8; 32],
    /// The term's summed yearly accrual under this decision (the seal's own figure).
    pub total: u64,
    /// The height of the block that carried the seal.
    pub seal_height: u64,
}

/// **Story 10.6:** one city a sealed decision names for removal, with the PUBLIC reason the Foundation gave. The chain records it and never
/// judges it (`mechanisms.md` §3 item 8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenTermRemoval {
    pub city: u32,
    pub reason_code: u16,
    pub reason_text: Vec<u8>,
}

/// **Story 18.19: one city's signing-key record as a node reads it** (read-only; `ChainModelDriver::city_key_state`). Everything in it is public.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrivenCityKey {
    pub tip_height: u64,
    pub tip_epoch: u32,
    pub city: u32,
    /// The revision in force at the tip's epoch (0: the city's base key, no re-key in force).
    pub revision_in_force: u32,
    /// The key in force at the tip's epoch (Story 23.3: the 64-byte hybrid key).
    pub key_in_force: phase1_math::CityPublicKey,
    /// The latest re-key sealed for the city, `None` for a city never re-keyed.
    pub latest: Option<DrivenRekeyRecord>,
}

/// Story 18.19: the latest re-key sealed for a city.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrivenRekeyRecord {
    pub revision: u32,
    pub new_key: phase1_math::CityPublicKey,
    /// The height of the block that sealed it.
    pub seal_height: u64,
    /// The epoch from which its key is in force.
    pub switch_epoch: u32,
    /// Sealed and not yet in force at the tip's epoch (the city's awards are frozen).
    pub pending: bool,
}

/// **Story 10.6:** one city's accrual standing in the term the tip is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrivenTermCity {
    pub city: u32,
    /// What the city accrues a year in the tip's term, in base units; 0 for a city removed at or before the tip's epoch.
    pub annual_rate: u128,
    pub source: DrivenRateSource,
    /// The epoch the Foundation removed the city (a permanent flag); `None` if it was not.
    pub removed_epoch: Option<u32>,
    /// Whether the latest seal for the next boundary names the city (the new-award freeze has begun).
    pub named_for_removal: bool,
}

/// **Story 10.6: a term decision as a node reads it** (reads only, never a sweep; `ChainModelDriver::term_state`).
/// ⛔ There is deliberately NO "eligible for removal" list: removal is the Foundation's discretion, not a computed eligibility.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenTerm {
    pub tip_height: u64,
    pub tip_epoch: u32,
    /// `term_of(tip_epoch)`.
    pub term: u32,
    /// The first epoch of the next term; the seal for it (if any) is `seal`.
    pub next_boundary: u64,
    pub epochs_to_boundary: u64,
    pub seal: Option<DrivenTermSeal>,
    /// The cities the latest seal names for removal, with their public reasons, ascending by city.
    pub named_for_removal: Vec<DrivenTermRemoval>,
    /// `(city, removed_epoch)` of every city a complete decision's removal list named and the chain removed, ascending by epoch then city.
    pub removed: Vec<(u32, u32)>,
    /// The asked city's standing; `None` when no city was asked for.
    pub city: Option<DrivenTermCity>,
}

/// **Story 8.7c: the Foundation account as a node reads it** (public state only: a balance, a signer set, two counters, the tip).
/// ⛔ A READ-ONLY convenience for scripts: `digest` is **not a consensus value** and no block, header or hash covers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenFoundation {
    /// The public balance (plaintext, `mechanisms.md` §6).
    pub balance: u128,
    /// The signer set's 64-byte hybrid public keys (Story 23.4), in stored order, and its threshold.
    pub signers: Vec<phase1_math::HybridPublicKey>,
    pub threshold: u32,
    /// Payments made so far (`FoundationAccount::paid`).
    pub paid: u64,
    /// Everything minted so far (`FoundationAccount::cumulative_issuance`); `None` before the genesis boundary.
    pub cumulative_issuance: Option<u128>,
    /// The model's tip height when this was read; `None` before the genesis block.
    pub tip_height: Option<u64>,
    /// See [`DrivenFoundation::compute_digest`].
    pub digest: [u8; 32],
}

/// **Story 9.3: the award table as a node reads it** (counts and a digest with no payee and no link; a read for scripts, NOT a consensus
/// value). `tip_height` is the model's tip when it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrivenAwardTable {
    pub tip_height: Option<u64>,
    pub live: u64,
    pub settled: u64,
    pub tombstones: u64,
    pub releases_made: u64,
    pub digest: [u8; 32],
}

/// **Story 9.2 (D-131): the public notes of a range of blocks, as a wallet reads them.** Public data only: what each block already
/// publishes (its hash and leaf span) and the openings of the notes whose `pk`, `amount`, `r` and `stamp` are derivable from it
/// (the matured coinbase, the Foundation's payments, the stage releases). Encrypted outputs are NOT here (Story 9.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenPublicNotes {
    /// The model's tip when this was read.
    pub tip_height: u64,
    pub tip_hash: [u8; 32],
    /// Story 3.7: the note tree's root at the tip (the tip block's header `note_root`), so a wallet that keeps its own tree can check it.
    pub tip_note_root: [u8; 32],
    /// The blocks of the range that exist (the range is clamped to the tip), in height order.
    pub blocks: Vec<DrivenPublicBlock>,
}

/// **Story 9.2:** one block of a [`DrivenPublicNotes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenPublicBlock {
    pub height: u64,
    pub hash: [u8; 32],
    pub prev_hash: [u8; 32],
    /// The block's own epoch: its Foundation and release notes are stamped with it. Its matured coinbase is NOT: it carries the
    /// epoch of the block that mined it (`h - M`) in its own `stamp`, which differs at an epoch boundary.
    pub epoch: u32,
    /// The note tree's index of the block's first leaf, and how many leaves it appended (encrypted outputs included).
    pub first_index: u64,
    pub output_count: u32,
    /// The block's public notes, in leaf order.
    pub notes: Vec<DrivenPublicNote>,
}

/// **Story 9.2:** a public note's opening and the leaf it sits at. `commitment == H(TAG_NOTE, pk, amount, r, stamp)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenPublicNote {
    pub leaf_index: u64,
    pub pk: [u8; 32],
    pub amount: u64,
    pub r: [u8; 32],
    pub stamp: u32,
    pub commitment: [u8; 32],
    pub tag_field: crate::chain_storage::notes::TagField,
}

/// Story 9.2 (D-131): the widest range of blocks one wallet-facing public-note read may span (I-10). The ONE definition: the state re-exports
/// it, and a gRPC layer checks the same number by arithmetic before it asks the model anything. A block's public notes are its matured
/// coinbase, the Foundation's payments and its stage releases, and releases are bounded only by D-130's per-city counts and Mechanism 3's
/// byte share of the block, so one block can carry many. A response therefore costs what its blocks really carry (real use, D-26) and
/// this many blocks at most, whatever the chain's length; ⚠️ it has NO byte bound of its own, so a range whose openings outgrow the gRPC
/// message limit fails rather than shrinking (deferred by Story 9.2's review).
pub const MAX_PUBLIC_NOTE_RANGE: u64 = 256;

/// ⭐ **Story 16.26: the node's own counters for the chain-health report** (`GetAgcChainHealth`): cumulative since the process started, so a reader who
/// wants a day's figure keeps two samples and subtracts. READ-ONLY: nothing in the junk-proof defence, the pool or a block reads them back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrivenJunkCounters {
    /// Payments refused because their proof failed to verify or to decode.
    pub failed_proofs: u64,
    /// Payments dropped without a verification (over a peer's quota or the node's own budget).
    pub payments_dropped_without_verification: u64,
    /// ⭐ Story 16.30: the three reasons that total is the sum of (`junk.peer_over_quota`, `junk.node_budget`, `junk.contended_share`).
    pub dropped_peer_over_quota: u64,
    pub dropped_node_budget: u64,
    pub dropped_contended_share: u64,
    /// Unix seconds when the process began counting.
    pub counted_since: u64,
}

/// **Story 9.5 (D-131): the encrypted outputs of a range of blocks, pass 1 of a wallet's scan.** For each block, the `epk` and the view tag
/// of every ENCRYPTED output it appended (a payment's recipient and change outputs); the public notes (coinbase, Foundation, releases) are
/// not here, they are Story 9.2's. Read from the block bytes the node already keeps for peer sync: no new state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenEncryptedOutputs {
    pub tip_height: u64,
    pub tip_hash: [u8; 32],
    /// The blocks served, in height order and contiguous from the first asked. May stop short of the asked range (see
    /// [`MAX_PASS_ONE_ANSWER_BYTES`]) and never skips a block: the first height NOT served WHOLE is `next_height`. ⭐ Story 24.7a (D-910): the LAST
    /// block may be served PARTLY, a whole number of payments (at least one), and then `next_cursor` is set.
    pub blocks: Vec<DrivenEncryptedBlock>,
    /// The first height of the asked range that was not served whole (the range's end if it all was, or the tip + 1 where the chain ends). When the
    /// last block is partial it is that block's height.
    pub next_height: u64,
    /// ⭐ Story 24.7a (D-910): set exactly when the last block of `blocks` is partial: the block and the index of the first payment not served. Its
    /// index is always above the one this answer started from.
    pub next_cursor: Option<DrivenPassOneCursor>,
}

/// **Story 24.7a (D-910): a place inside a block's payment run**: the block's height and the index of a payment among the block's payments (the
/// one-input list's, then the two-input list's: the order of the block's leaves). A pass-1 read continues from one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrivenPassOneCursor {
    pub height: u64,
    pub payment_index: u32,
}

/// **Story 9.5:** one block of a [`DrivenEncryptedOutputs`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenEncryptedBlock {
    pub height: u64,
    pub hash: [u8; 32],
    /// The note tree's index of the block's first leaf, and how many leaves it appended (public notes included): an output's tree
    /// index is `first_index + offset`.
    pub first_index: u64,
    pub output_count: u32,
    /// The block's encrypted outputs, by increasing `offset`. ⭐ Story 24.7a (D-910): of a partial block, those of the payments served.
    pub outputs: Vec<DrivenEncryptedOutput>,
    /// Story 21.19 (D-835): every nullifier the block's payments publish, both lists, in the block's order (a two-input payment gives two). Read from
    /// the same kept bytes as `outputs`; at most one per output. A partial block lists those of the payments served, with their outputs.
    pub nullifiers: Vec<[u8; 32]>,
}

/// **Story 9.5:** an encrypted output's position among its block's leaves and its view tag. **Story 24.7a (D-904):** the tag is 4 bytes (the first 4 bytes of
/// its tag field), and the ephemeral key is no longer here: a first payment's 800 B handshake trailer (the key, then the ML-KEM ciphertext) rides with its
/// SLOT 0 output; slot 1 and a payment with no trailer carry `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenEncryptedOutput {
    pub offset: u32,
    pub tag: [u8; 4],
    pub trailer: Option<Vec<u8>>,
}

/// **Story 9.5: pass 2**, the ciphertexts of chosen outputs of ONE block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenCiphertexts {
    pub height: u64,
    pub hash: [u8; 32],
    /// One entry per position asked, in the order asked.
    pub outputs: Vec<DrivenCiphertext>,
}

/// **Story 9.5:** an output's commitment and its 40-byte ciphertext (D-234; the transaction's `epk` is pass 1's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenCiphertext {
    pub offset: u32,
    pub commitment: [u8; 32],
    pub ciphertext: Vec<u8>,
}

/// **Story 9.5: byte 0 of each output's tag field in a range**, what `GetViewTags` serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenViewTags {
    pub start: u64,
    pub tags: Vec<u8>,
    pub next_index: u64,
}

/// A refusal of a wallet-facing output read that is the CALLER's doing (I-10 caps, a bad position). Carried inside
/// [`DriverError::Model`] so a gRPC layer can answer each with its own status; anything else from these reads is this node's fault
/// ([`DriverError::ModelFault`]).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OutputReadError {
    #[error("the range is {requested} {unit}, over the {max} a single read may span (I-10): ask again in pieces")]
    Range { requested: u64, max: u64, unit: &'static str },
    #[error("{requested} positions asked, over the {max} a single read may span (I-10): ask again in pieces")]
    Positions { requested: u64, max: u64 },
    /// **Story 16.9:** a counters page past the last one of the live roster.
    #[error("page {page} is past the last: the roster has {pages} pages of the node's page size")]
    Page { page: u32, pages: u32 },
    #[error("this node has no block {0}")]
    NoSuchBlock(u64),
    /// **Story 24.7a (D-910):** a pass-1 cursor that names no place in the range asked: another block than the first of the range, a block past the end
    /// of the chain, or a payment past the end of its block.
    #[error("the cursor (block {height}, payment {payment_index}) is refused: {reason}")]
    Cursor { height: u64, payment_index: u32, reason: String },
    #[error("block {height} has no encrypted output at position {position}")]
    NotEncrypted { height: u64, position: u32 },
}

/// Story 9.5 (I-10): the widest range of BLOCKS one pass-1 read may span. Checked first, by arithmetic, before the range is clamped.
pub const MAX_ENCRYPTED_RANGE: u64 = 32;
/// **Story 24.7a (D-910, replacing Story 9.5's count of outputs): the most ENCODED bytes one pass-1 answer holds, 4 MiB.** A count of outputs cannot
/// bound an answer: an output costs 14 B, or 817 B on the slot 0 of a first payment (its 800 B handshake trailer rides with it), so one block of first
/// payments at the 2^25 B ceiling answers with about 17 MB. This bound sits under the node's own encoding limit (`MAX_GRPC_MESSAGE_SIZE`, 8 MiB) and the
/// wallet's decode limit (6 MiB), whatever a block or a range holds. An answer is a WHOLE number of payments, at least one (the largest is under 2 KB),
/// and a block that does not fit is served over several answers by a cursor; nothing is skipped or cut mid-payment. The sum is [`pass_one_payment_bytes`]'s
/// upper bound on the encoding, which a test holds to the real `encoded_len`.
pub const MAX_PASS_ONE_ANSWER_BYTES: u64 = 4 * 1024 * 1024;
/// Story 24.7a: room, in the sum, for what an answer holds besides blocks: the tip (height, 32 B hash), the caps, `next_height`, `next_cursor`.
const PASS_ONE_ANSWER_FIXED_BYTES: u64 = 256;
/// Story 24.7a: room, in the sum, for each block's own fields: its height (up to 10 B with the field key), hash (34), first index (10), leaf count (6), and its entry's key and length (up to 5).
const PASS_ONE_BLOCK_BYTES: u64 = 72;
/// Story 24.7a: a nullifier's bytes in an answer: the field key, the length, the 32 bytes.
const PASS_ONE_NULLIFIER_BYTES: u64 = 34;
/// The least one payment can add: two outputs with no trailer (14 B each) and one nullifier. A page with less room than this reads no further block.
const PASS_ONE_SMALLEST_PAYMENT_BYTES: u64 = 2 * 14 + PASS_ONE_NULLIFIER_BYTES;
/// Story 9.5 (I-10): the most positions one pass-2 read may ask for, at 72 bytes each (commitment and 40-byte ciphertext): about 290 KB.
pub const MAX_CIPHERTEXT_POSITIONS: u64 = 4_096;

/// The bytes a varint of `n` takes.
const fn varint_len(n: u64) -> u64 {
    (64 - (n | 1).leading_zeros() as u64).div_ceil(7)
}

/// **Story 24.7a (D-910): the most bytes one payment adds to a pass-1 answer**, an upper bound on its protobuf encoding: its two outputs (each an offset
/// and a 4-byte tag, each of at most 6 B with its key, and the entry's own key and length; the first also its handshake trailer, with its key and length,
/// when it has one) and its nullifiers (34 B each). The 5-byte worst case of the two varints is taken whatever the value, so the sum never undercounts.
pub fn pass_one_payment_bytes(p: &PaymentOutputs) -> u64 {
    let output = |trailer: Option<u64>| {
        let inner = 6 + 6 + trailer.map_or(0, |n| 1 + varint_len(n) + n);
        1 + varint_len(inner) + inner
    };
    output(p.trailer.as_ref().map(|t| t.len() as u64)) + output(None) + PASS_ONE_NULLIFIER_BYTES * p.nullifiers.len() as u64
}

/// **Story 24.7a (D-910): one block as pass 1 reads it**, whole: the record's facts and the payments of its kept bytes, in leaf order. The payment at
/// index `j` appends its two outputs at offsets `lead + 2j` and `lead + 2j + 1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PassOneBlockRead {
    pub height: u64,
    pub hash: [u8; 32],
    pub first_index: u64,
    pub leaf_count: u32,
    /// The offset of the block's first payment leaf: 1 after a matured coinbase leaf, else 0.
    pub lead: u32,
    pub payments: Vec<PaymentOutputs>,
}

/// `lead + 2 * j + which` as a `u32`, or `None` if it does not fit (Story 9.5 review: no unchecked arithmetic on a leaf offset).
pub(crate) fn leaf_offset_of(lead: u32, j: usize, which: usize) -> Option<u32> {
    let rel = j.checked_mul(2)?.checked_add(which)?;
    u32::try_from(rel).ok()?.checked_add(lead)
}

fn pass_one_fault(why: String) -> DriverError {
    DriverError::ModelFault(why.into())
}

/// **Story 24.7a (D-910): the pass-1 PAGE rule, as a function of the blocks alone** (the host's read and the tests share it). Takes the payments of the
/// blocks of `[start, stop)` in order, from `cursor`'s payment in the first block (or from its first payment), WHOLE PAYMENTS, until the next payment would
/// put the answer over [`MAX_PASS_ONE_ANSWER_BYTES`]; the first payment is always taken, however it sizes. Returns the blocks served (the last one possibly
/// partial), `next_height` (the first height not served whole) and, when the last block is partial, the cursor to go on from. `load(height)` reads one block;
/// a block of no payment (all its leaves public) costs only its own fields. ⛔ Nothing is skipped: a payment is served in exactly one answer of a walk that
/// follows the cursors, and a payment's two outputs, trailer and nullifiers are never apart.
///
/// A cursor is refused ([`OutputReadError::Cursor`]) when it names another block than `start`, a block at or past `stop`, or a payment index that is not
/// one of the block's payments (index 0 of a block of no payment is the block's start and is accepted).
pub fn page_pass_one(
    start: u64,
    stop: u64,
    cursor: Option<DrivenPassOneCursor>,
    mut load: impl FnMut(u64) -> Result<PassOneBlockRead, DriverError>,
) -> Result<(Vec<DrivenEncryptedBlock>, u64, Option<DrivenPassOneCursor>), DriverError> {
    let refused = |c: DrivenPassOneCursor, reason: String| {
        DriverError::Model(Box::new(OutputReadError::Cursor { height: c.height, payment_index: c.payment_index, reason }))
    };
    if let Some(c) = cursor {
        if c.height != start {
            return Err(refused(c, format!("it must name the first block of the range asked, {start}")));
        }
        if c.height >= stop {
            return Err(refused(c, format!("it is past the end: the range asked and the chain end at block {}", stop.saturating_sub(1))));
        }
    }
    let mut served: Vec<DrivenEncryptedBlock> = Vec::new();
    let mut used = PASS_ONE_ANSWER_FIXED_BYTES;
    let mut took_a_payment = false;
    let mut height = start;
    while height < stop {
        // No room for even the smallest payment: end the page before reading a block it would only drop. A block is read whole, up to the block
        // ceiling. (A payment bigger than the room left is only known once its block is read, so that read remains.)
        if took_a_payment && used.saturating_add(PASS_ONE_BLOCK_BYTES + PASS_ONE_SMALLEST_PAYMENT_BYTES) > MAX_PASS_ONE_ANSWER_BYTES {
            break;
        }
        let block = load(height)?;
        let first = match cursor {
            Some(c) if height == start => c.payment_index as usize,
            _ => 0,
        };
        let count = block.payments.len();
        if first > count || (first == count && first > 0) {
            let c = DrivenPassOneCursor { height, payment_index: first as u32 };
            return Err(refused(c, format!("it is past the end: block {height} has {count} payments")));
        }
        if !served.is_empty() && used.saturating_add(PASS_ONE_BLOCK_BYTES) > MAX_PASS_ONE_ANSWER_BYTES {
            break;
        }
        let mut end = first;
        let mut cost = PASS_ONE_BLOCK_BYTES;
        while end < count {
            let c = pass_one_payment_bytes(&block.payments[end]);
            if took_a_payment && used.saturating_add(cost).saturating_add(c) > MAX_PASS_ONE_ANSWER_BYTES {
                break;
            }
            cost += c;
            end += 1;
            took_a_payment = true;
        }
        if end == first && first < count {
            // Not one payment of this block fits after the blocks before it: it starts the next answer, whole.
            break;
        }
        used += cost;
        let mut outputs = Vec::with_capacity(2 * (end - first));
        let mut nullifiers = Vec::new();
        for (j, p) in block.payments.iter().enumerate().take(end).skip(first) {
            for (which, (_, ct, tag)) in p.outputs.iter().enumerate() {
                let tag: [u8; 4] = tag
                    .as_slice()
                    .try_into()
                    .map_err(|_| pass_one_fault(format!("block {height}: payment {j} has a tag field of the wrong length")))?;
                if ct.len() != crate::validation::payment::CT_LEN {
                    return Err(pass_one_fault(format!("block {height}: payment {j} has a ciphertext of the wrong length")));
                }
                // Story 24.7a (D-904): the handshake trailer, if the payment has one, rides with slot 0's output.
                let trailer = if which == 0 { p.trailer.clone() } else { None };
                let offset = leaf_offset_of(block.lead, j, which)
                    .ok_or_else(|| pass_one_fault(format!("block {height}: a leaf offset overflows")))?;
                outputs.push(DrivenEncryptedOutput { offset, tag, trailer });
            }
            nullifiers.extend(p.nullifiers.iter().copied());
        }
        served.push(DrivenEncryptedBlock { height, hash: block.hash, first_index: block.first_index, output_count: block.leaf_count, outputs, nullifiers });
        if end < count {
            return Ok((served, height, Some(DrivenPassOneCursor { height, payment_index: end as u32 })));
        }
        height += 1;
    }
    Ok((served, height, None))
}

/// The domain tag of the Foundation state digest.
pub const FOUNDATION_STATE_DIGEST_DOMAIN: &[u8] = b"AGC/v1/foundation-state-read";

impl DrivenFoundation {
    /// **The documented encoding** of the state digest: `Keccak-256` over
    /// `domain (28 bytes, FOUNDATION_STATE_DIGEST_DOMAIN)`
    /// `‖ tip_present (1: 0 or 1) ‖ tip_height (8, BE; 0 if absent)`
    /// `‖ balance (16, BE) ‖ threshold (4, BE) ‖ signer_count (4, BE) ‖ each signer (64: the hybrid key, Story 23.4)`
    /// `‖ paid (8, BE) ‖ issuance_present (1) ‖ cumulative_issuance (16, BE; 0 if absent)`.
    /// Two nodes that agree on these fields return equal digests. It is a convenience for comparing ten nodes, nothing more.
    pub fn compute_digest(
        balance: u128,
        signers: &[phase1_math::HybridPublicKey],
        threshold: u32,
        paid: u64,
        cumulative_issuance: Option<u128>,
        tip_height: Option<u64>,
    ) -> [u8; 32] {
        use sha3::{Digest, Keccak256};
        let mut h = Keccak256::new();
        h.update(FOUNDATION_STATE_DIGEST_DOMAIN);
        h.update([u8::from(tip_height.is_some())]);
        h.update(tip_height.unwrap_or(0).to_be_bytes());
        h.update(balance.to_be_bytes());
        h.update(threshold.to_be_bytes());
        h.update((signers.len() as u32).to_be_bytes());
        for s in signers {
            h.update(s);
        }
        h.update(paid.to_be_bytes());
        h.update([u8::from(cumulative_issuance.is_some())]);
        h.update(cumulative_issuance.unwrap_or(0).to_be_bytes());
        h.finalize().into()
    }
}

/// **Story 3.3c: why the model did not take a submitted payment.** `Refused` is a verdict on the payment, the model's own reason
/// whole and unparaphrased (a wallet shows it to the user as it is). The others are not verdicts on the payment: the same bytes
/// may be offered again.
#[derive(Debug, thiserror::Error)]
pub enum PaymentSubmitError {
    /// The payment is invalid (or the pool will not take it): the model's reason, verbatim.
    #[error("{0}")]
    Refused(String),
    /// JR-9: the sender's verification budget (or the node's) is spent, so the proof was NOT verified. Not a verdict.
    #[error("{0}")]
    Busy(String),
    /// JR-9: the sender is banned for a while.
    #[error("{0}")]
    Banned(String),
    /// The model itself could not answer (its thread is gone, its state is unreadable, no model is installed).
    #[error(transparent)]
    Driver(#[from] DriverError),
}

/// **Story 2.20: which list a submitted Mechanism 3 item belongs to.** The item itself travels as its canonical wire bytes (the one
/// encoding the block carries it in), so no type of the model appears in the driver's signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrivenItemKind {
    /// A `SignedAward`.
    Award,
    /// A stage action: a first sync or a release.
    StageAction,
    /// A `SignedCancel`.
    Cancel,
    /// **Story 8.7d (D-206):** a Foundation payment (kind 5), into the lane's own Foundation quota.
    Foundation,
    /// **Story 10.2 (D-215):** a term-decision seal (kind 6), into the lane's term quota.
    TermSeal,
    /// **Story 10.2 (D-215):** a term-decision chunk (kind 7), into the lane's term quota.
    TermChunk,
    /// **Story 16.24 (D-812):** a city re-key batch (relay kind 9), into the lane's term quota.
    TermRekey,
}

/// **Story 12.30 (D-231): what became of a founder checkpoint the operator submitted.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrivenCheckpointState {
    /// Verified, on the followed chain, and now held: a reorg that would unwind it is refused (subject to the D-42 work-parity guard).
    Accepted,
    /// The same block was already held (the compiled-in list's, an earlier submission's, or one restored from the file).
    AlreadyHeld,
    /// The block is not downloaded yet (and within one epoch of the tip): its signature was verified on admission (Story 16.17), it is kept and judged again on every new tip.
    Pending,
    /// Binding checkpoints have retired (`R` reached): it verified and agrees with the followed chain, and binds nothing.
    AdvisoryAgrees,
    /// Binding checkpoints have retired: it verified and DISAGREES with the followed chain, which the node keeps following.
    AdvisoryDisagrees,
}

/// **Story 12.30:** the answer to a submitted founder checkpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrivenCheckpoint {
    pub state: DrivenCheckpointState,
    /// `true` if the node's checkpoint file now holds its checkpoints as they are, so a restart keeps this one. `false` if the file could not be
    /// written (`persist_error` says why: the checkpoint is held in memory until the node stops) or the host keeps no file.
    pub persisted: bool,
    pub persist_error: Option<String>,
}

/// **Story 12.30:** why a submitted founder checkpoint was not taken. `Malformed` and `Refused` are verdicts on the bytes (the same bytes will
/// be refused again until the chain changes); `Driver` is not.
#[derive(Debug, thiserror::Error)]
pub enum CheckpointSubmitError {
    /// The bytes are not a checkpoint's wire form.
    #[error("{0}")]
    Malformed(String),
    /// The checkpoint was judged and refused: the model's reason, verbatim (an unknown key, a bad signature, a block that is not on the
    /// followed chain, a conflict with a held checkpoint, a full pending set...).
    #[error("{0}")]
    Refused(String),
    /// The model itself could not answer.
    #[error(transparent)]
    Driver(#[from] DriverError),
}

/// ⭐ **Story 4.7: what the pool held for a batch of short ids** (see [`ChainModelDriver::pooled_by_short_ids`]): per id with at least one match, its
/// pooled payments (one, or two when the id is ambiguous).
#[derive(Clone, Debug, Default)]
pub struct DrivenPooled {
    pub held: Vec<([u8; 8], Vec<crate::validation::payment::AnyPayment>)>,
}

/// **Story 21.8: what a node holds of block H for a status answer.** The two kinds stay apart in the type: a [`Pruned`](Self::Pruned) record is
/// NEVER a block, and [`ChainModelDriver::block_bytes_at`] never returns one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrivenKept {
    /// The whole block's bytes.
    Whole(Vec<u8>),
    /// The bytes of the pruned record (`blocks::agc_block::pruned`): the stripped header, each payment's statement and `H(proof)`, the lists.
    Pruned(Vec<u8>),
    /// Nothing this node can stand behind.
    NotHeld,
}

/// The driver. **No type of the model it drives appears in any signature.** (Story 4.7: `DrivenPooled` carries payments, data and never the model.)
pub trait ChainModelDriver: Send + Sync {
    /// The model's tip, or `None` before its genesis.
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError>;

    /// **Story 25.11: the tip for a status report, answered without waiting for the model's thread** while that thread is in a
    /// branch command (a switch to another chain can hold it for minutes). `None` when it is in none: ask [`tip`](Self::tip) as usual.
    ///
    /// ⛔ **Only for telling an operator or a poller what the node last held.** While `switching` is set the chain is leaving that
    /// tip, so nothing that decides on the current chain (a template, a sync or relay decision, a payment, a balance) may ask
    /// this: those ask [`tip`](Self::tip) and wait. The default keeps nothing.
    fn report_tip_while_busy(&self) -> Option<BusyTip> {
        None
    }

    /// Write the model's genesis (an empty store has no tip until it has one). Who calls this at node start is the cutover's
    /// (Story 2.6h); nothing in the node calls it today.
    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError>;

    /// Apply one block given as bytes on top of the model's tip.
    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError>;

    /// **Story 9.10 (D-139):** [`apply_block_bytes`](Self::apply_block_bytes), told which peer the block came from (`None`: the miner's
    /// submit, or a sync). A host that relays blocks never pushes the block back to that peer. The default forgets the origin.
    fn apply_block_bytes_from(&self, bytes: Vec<u8>, _from_peer: Option<Vec<u8>>) -> Result<DrivenBlock, DriverError> {
        self.apply_block_bytes(bytes)
    }

    /// **Story 9.10 (D-139): the most FEE WEIGHT a block at the tip's next height may have** (`max_block_bytes(M)`, from the width windows;
    /// Story 17.18: the header is not in it). It bounds a block's BODY, so its payments; a received block's whole length is checked against
    /// [`max_whole_block_bytes`](Self::max_whole_block_bytes). A driver that does not know its own cap states only the ceiling.
    fn max_block_bytes(&self) -> Result<u128, DriverError> {
        Ok(phase1_math::BLOCK_CEILING_BYTES)
    }

    /// **Story 17.18: the most WHOLE bytes a valid block at the tip's next height can take** (the fee-weight cap plus the largest header,
    /// never above the ceiling), so a pushed or fetched block is length-checked against THIS chain's bound before any decode (DW-345) and a
    /// valid block under a large header is not refused. Derived from `max_block_bytes`, so no host or double states it twice.
    fn max_whole_block_bytes(&self) -> Result<u128, DriverError> {
        Ok(crate::blocks::agc_block::max_whole_block_bytes(self.max_block_bytes()?))
    }

    /// **Story 9.10 (D-139): the queue of blocks this node APPLIED as its tip**, for the block relay task to push to peers; `None` for a
    /// driver that relays nothing. Bounded, drops the oldest, never blocks an apply.
    fn block_relay_queue(&self) -> Option<std::sync::Arc<crate::agc_service::BlockRelayQueue>> {
        None
    }

    /// Fork choice for a branch (bytes, from `fork_height + 1`), through the ONE comparer. Writes nothing.
    fn choose_fork_bytes(&self, fork_height: u64, new_branch: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError>;

    /// Choose, rewind and apply, restoring the old branch if the new one is refused after the rewind. `old_branch` is the
    /// caller's copy of the blocks being replaced (`fork_height + 1` up to the tip).
    fn reorg_or_restore_bytes(
        &self,
        fork_height: u64,
        new_branch: Vec<Vec<u8>>,
        old_branch: Vec<Vec<u8>>,
    ) -> Result<DrivenReorg, DriverError>;

    /// **Story 2.6g (D-103): a template for the next block**, for a miner whose coinbase is `coinbase` (the model's own wire shape,
    /// bytes) and whose header will serialize to `header_bytes`. The model's mempool is its own (Story 3.3c: [`ChainModelDriver::submit_payment`]
    /// fills it), so a template carries the payments it holds. Degrades rather than failing closed (D-85 §7).
    fn build_template(&self, coinbase: Vec<u8>, header_bytes: usize) -> Result<DrivenTemplate, DriverError>;

    /// **Story 9.9 (D-138): the queue of items this node ADMITTED**, for the relay task to send to peers; `None` for a driver that admits
    /// nothing. One queue per node, bounded, and a full queue drops its oldest: admission never waits for the relay.
    fn relay_queue(&self) -> Option<std::sync::Arc<crate::agc_service::RelayQueue>> {
        None
    }

    /// **Story 12.4: the ban policy** this driver's junk defence and item lane report to, and the RPC services consult; `None` for a driver
    /// that keeps none. One per node: its ledger is the one place a ban is recorded.
    fn ban_policy(&self) -> Option<std::sync::Arc<crate::agc_service::BanPolicy>> {
        None
    }

    /// **How many more blocks this node takes from peers before it asks the others which chain they are on** (`extension_credit.rs`). One per
    /// node, because a sync and a push both spend it; `None` for a driver that keeps none. Node policy, never a rule about a block.
    fn extension_credit(&self) -> Option<std::sync::Arc<crate::base_node::sync::agc_sync::ExtensionCredit>> {
        None
    }

    /// **Story 12.17 (DW-576): the signal that this driver's chain-model thread DIED by panic**, for the node to exit on. `None` for a
    /// driver with no thread of its own. A clean shutdown never fires it.
    fn fatal_signal(&self) -> Option<std::sync::Arc<ChainModelFatal>> {
        None
    }

    /// **Story 3.3c: offer one payment (its wire bytes, `PaymentTransaction::from_wire_bytes`) to the model's mempool**, on behalf
    /// of `sender` (whoever the caller says sent it: the junk-proof defence, JR-9, budgets and bans per sender, and a payment that
    /// arrived over a connection is never `Local`). It is admitted only if it is valid on the model's tip as of the next block;
    /// nothing changes otherwise. Blocks until the model answers (a proof verification).
    fn submit_payment(&self, _wire: Vec<u8>, _sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        Err(PaymentSubmitError::Driver(DriverError::Unavailable("this driver does not take payments".into())))
    }

    /// **Story 14.8a: [`ChainModelDriver::submit_payment`] for a TWO-input payment** (exactly 793 B, or 1,593 B behind a trailer, `TwoInputPayment::from_wire_bytes`): decoded as that
    /// shape only. The relay's kind 8 and the gRPC route's exact-length dispatch (D-813 item 4) call it; `submit_payment` takes only a one-input payment.
    fn submit_two_input_payment(&self, _wire: Vec<u8>, _sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        Err(PaymentSubmitError::Driver(DriverError::Unavailable("this driver does not take payments".into())))
    }

    /// **Story 2.20: offer one Mechanism 3 item (its canonical wire bytes, as the block carries it) to the model's item lane**, on behalf
    /// of `sender`. It is admitted only if it would be accepted in the next block on the model's tip, alone (the apply's own judgement,
    /// writing nothing); the lane is bounded and its admission budgeted (`agc_service/item_lane.rs`, the I-10 answer). Answers like
    /// [`ChainModelDriver::submit_payment`]: `Refused` is a verdict on the item, `Busy` is not.
    fn submit_item(&self, _kind: DrivenItemKind, _wire: Vec<u8>, _sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        Err(PaymentSubmitError::Driver(DriverError::Unavailable("this driver does not take Mechanism 3 items".into())))
    }

    /// **Story 12.30 (D-231): offer one founder checkpoint (its wire bytes, `Checkpoint::from_wire`) to the model.** The operator's door and
    /// the only one: no peer, block or gossip carries a checkpoint. The cheap chain checks run before any signature is verified; a checkpoint
    /// for a block the model has not downloaded waits and is judged again on every new tip; the answer is given after the file is written.
    fn submit_checkpoint(&self, _wire: Vec<u8>) -> Result<DrivenCheckpoint, CheckpointSubmitError> {
        Err(CheckpointSubmitError::Driver(DriverError::Unavailable("this driver does not take founder checkpoints".into())))
    }

    /// ⭐ **Story 4.7 (DW-518, D-815 §2): the pool's payments for a batch of salted short ids, as ONE snapshot.** `header_hash` and `nonce` are the key of the
    /// announcement the 8-byte ids belong to (`agc_service::relay`); for each id wanted, the pooled payments (at most two: a second is proof the id is not
    /// unique) whose salted short id it is. CLONES: the host thread answers once and holds nothing after, so a caller that then fetches from a peer holds no
    /// pool lock and no host command across the round trip. The default holds nothing (a driver with no pool).
    fn pooled_by_short_ids(&self, _network: Network, _header_hash: [u8; 32], _nonce: u64, _wanted: Vec<[u8; 8]>) -> Result<DrivenPooled, DriverError> {
        Ok(DrivenPooled::default())
    }

    /// **Story 3.3c: where the payment with this nullifier is** (pool, a block, or nowhere), and how deep a payment must be to be
    /// safe from a reorganisation.
    fn payment_status(&self, _nullifier: [u8; 32]) -> Result<DrivenPaymentStatus, DriverError> {
        Err(DriverError::Unavailable("this driver does not report payments".into()))
    }

    /// **Story 16.22: for a PENDING nullifier, whether the pool holds the payment in `payment` (its wire bytes, or empty for "not asked") and
    /// whether a conflict was seen.** Read-only; the default answers "not asked, none seen".
    fn pending_detail(&self, _nullifier: [u8; 32], _payment: Vec<u8>) -> Result<DrivenPendingDetail, DriverError> {
        Ok(DrivenPendingDetail::default())
    }

    /// **Story 3.3c: a city's public counters** on the model's current chain.
    fn city_counter(&self, _city: u32) -> Result<DrivenCityCounter, DriverError> {
        Err(DriverError::Unavailable("this driver does not report city counters".into()))
    }

    /// **Story 16.9 (DW-522): page `page` of every live city's public counters**, in roster order, read at one tip. A page past the last is
    /// the caller's question (`OutputReadError::Range`-style model error), checked BEFORE the chain is read.
    fn city_counters_page(&self, _page: u32) -> Result<DrivenCityCountersPage, DriverError> {
        Err(DriverError::Unavailable("this driver does not report city counters".into()))
    }

    /// **Story 10.6: the term decision a city can see coming** (read-only; `Unavailable` before the genesis): the tip's term, the latest seal for
    /// the next boundary, the cities it names for removal with their public reasons, the removed list, and `city`'s own standing.
    fn term_state(&self, _city: Option<u32>) -> Result<DrivenTerm, DriverError> {
        Err(DriverError::Unavailable("this driver does not report term decisions".into()))
    }

    /// **Story 18.19: a city's signing-key record** on the model's current chain (read-only; `Unavailable` before the genesis): the revision in
    /// force at the tip, and the latest re-key with its switch epoch. A city on no roster is the caller's question.
    fn city_key_state(&self, _city: u32) -> Result<DrivenCityKey, DriverError> {
        Err(DriverError::Unavailable("this driver does not report city keys".into()))
    }

    /// **Story 8.7c: the Foundation's public state** on the model's current chain (read-only; `Unavailable` before the genesis).
    fn foundation_state(&self) -> Result<DrivenFoundation, DriverError> {
        Err(DriverError::Unavailable("this driver does not report the Foundation".into()))
    }

    /// **Story 9.3: the award table's counts and digest** on the model's current chain (`Unavailable` before the genesis). The host serves it
    /// from a cache per tip, so a caller cannot make the node rescan the table by asking again (I-10).
    fn award_table(&self) -> Result<DrivenAwardTable, DriverError> {
        Err(DriverError::Unavailable("this driver does not report the award table".into()))
    }

    /// **Story 9.2 (D-131): the public notes of the blocks in `[start, end)`** on the model's current chain, for a wallet's by-`pk` pass.
    /// ⛔ I-10: a range over [`MAX_PUBLIC_NOTE_RANGE`] blocks is refused with its own reason, before it is clamped to the chain.
    fn public_notes(&self, _start: u64, _end: u64) -> Result<DrivenPublicNotes, DriverError> {
        Err(DriverError::Unavailable("this driver does not serve public notes".into()))
    }

    /// ⭐ **Story 16.26: the junk-proof defence's counters** (read-only; see [`DrivenJunkCounters`]). `Unavailable` for a driver with no pool.
    fn junk_counters(&self) -> Result<DrivenJunkCounters, DriverError> {
        Err(DriverError::Unavailable("this driver does not report the junk-proof counters".into()))
    }

    /// **Story 9.5 (D-131): pass 1.** The view tag (and a first payment's handshake trailer) of every encrypted output of the blocks in `[start, end)`,
    /// and each block's nullifiers. ⛔ I-10: a range over [`MAX_ENCRYPTED_RANGE`] blocks is refused with [`OutputReadError::Range`] before it is clamped
    /// to the chain, and an answer is bounded by [`MAX_PASS_ONE_ANSWER_BYTES`] ENCODED bytes (Story 24.7a, D-910), never by a count of outputs: it holds a
    /// whole number of payments, at least one, and may end inside a block, where `next_cursor` goes on. `cursor` (a place `start`'s block was left at by an
    /// earlier answer) must name the first block of the range and a payment of it ([`OutputReadError::Cursor`] otherwise). Served from the kept block
    /// bytes, each checked against the chain index.
    fn encrypted_outputs(&self, _start: u64, _end: u64, _cursor: Option<DrivenPassOneCursor>) -> Result<DrivenEncryptedOutputs, DriverError> {
        Err(DriverError::Unavailable("this driver does not serve encrypted outputs".into()))
    }

    /// **Story 9.5: pass 2.** The commitment and ciphertext of the outputs at `positions` (offsets among the leaves of the block at
    /// `height`), in the order asked. ⛔ I-10: more than [`MAX_CIPHERTEXT_POSITIONS`] positions are refused before the block is read.
    fn ciphertexts_at(&self, _height: u64, _positions: Vec<u32>) -> Result<DrivenCiphertexts, DriverError> {
        Err(DriverError::Unavailable("this driver does not serve ciphertexts".into()))
    }

    /// **Story 9.5 (DW-340): the live view-tag read**, from the model's own note tree. The range cap is `notes::MAX_VIEW_TAG_RANGE`,
    /// checked first, by arithmetic ([`OutputReadError::Range`]).
    fn view_tags(&self, _start: u64, _end: u64) -> Result<DrivenViewTags, DriverError> {
        Err(DriverError::Unavailable("this driver does not serve view tags".into()))
    }

    /// What the model says about itself. **Bounded by a timeout** (DW-228): `Err(Unavailable)` if it does not answer.
    fn health(&self) -> Result<DriverHealth, DriverError>;

    // ---- Story 2.6j (D-105): what a node needs to SERVE and to SYNC the model's chain to a peer. Still bytes in, bytes out.
    // The defaults say "not served", so a driver that predates the peer wire (a test double) needs nothing.

    /// **Story 12.3: the tip and the work its chain has accumulated**, read in ONE call so the pair is one chain's: `accumulated_difficulty`
    /// (the sum of the targets of every block's proof of work from genesis, the integer fork choice sums above a fork point). The work is
    /// `None` for a driver that does not keep it (a test double); a peer is then told nothing about work and a caller must not rely on it.
    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        Ok(self.tip()?.map(|t| (t, None)))
    }

    /// **Story 12.3:** the accumulated work of the model's chain up to and including `height` (see [`tip_claim`](Self::tip_claim)); `None`
    /// above the tip.
    /// The default keeps none, like [`tip_claim`](Self::tip_claim)'s: `Ok(None)`, "no work known".
    fn work_at(&self, _height: u64) -> Result<Option<u128>, DriverError> {
        Ok(None)
    }

    /// The hash of the model's block at `height`, from its chain index; `None` above the tip.
    fn hash_at(&self, _height: u64) -> Result<Option<FixedHash>, DriverError> {
        Err(DriverError::Unavailable("this driver does not serve chain history".into()))
    }

    /// The bytes of the model's block at `height` (a block the model accepted and this node kept), **checked against the chain
    /// index before it is returned**; `None` if there is none or the copy is not the chain's block. Genesis is never served (every
    /// node derives its own).
    fn block_bytes_at(&self, _height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        Err(DriverError::Unavailable("this driver does not serve blocks".into()))
    }

    /// **Story 21.8: what a PAYMENT STATUS answer reads for `height`: the whole block, or below a pruning node's floor its pruned record.** Its
    /// header's hash is checked against the chain index, as [`block_bytes_at`](Self::block_bytes_at)'s is; a record's body is NOT checked here (the
    /// reader does that, `PrunedBlock::check_body_root`, before it believes a word of it). One kept item is read. Only the status handler asks:
    /// every reader that wants a block still asks [`block_bytes_at`](Self::block_bytes_at). The default holds no record.
    fn status_kept_at(&self, height: u64) -> Result<DrivenKept, DriverError> {
        Ok(self.block_bytes_at(height)?.map_or(DrivenKept::NotHeld, DrivenKept::Whole))
    }

    /// **Story 6.4: the canonical bytes of the model's header at `height`, and the bytes of disk the read cost** (the meter a header stream
    /// is held to). ⭐ Story 15.2: a node that prunes drops `pow_data` below its floor, so it answers `None` here too, as
    /// [`block_bytes_at`](Self::block_bytes_at) does (the service says `pruned below F`). The default derives it from the whole block; the host reads the kept file.
    fn header_bytes_at(&self, height: u64) -> Result<Option<(Vec<u8>, u64)>, DriverError> {
        Ok(self.block_bytes_at(height)?.and_then(|bytes| {
            let cost = bytes.len() as u64;
            // `header_bytes_of` is the one place the canonical header is cut off the front of a block's bytes; this module names no AGC block type.
            crate::agc_service::header_gate::header_bytes_of(&bytes).map(|h| (h, cost))
        }))
    }

    /// **Story 6.4 (D-224): the height below which this node holds no whole block**, or `None` if it holds every block it has applied (the
    /// archive role, and the default). It is the rewind floor of a node that prunes. A request for a block below it is answered
    /// `not_found("pruned below F")` first, and a peer is told F in its tip answer so it asks someone else.
    fn pruning_floor(&self) -> Result<Option<u64>, DriverError> {
        Ok(None)
    }

    /// **The header-first gate of a sync (DW-236):** `headers` are the canonical bytes of consecutive headers whose first sits on
    /// top of the model's block at `fork_height`. The model chains them and verifies every proof of work, reading no payment, and
    /// writes nothing. A peer that cannot pass this has made the node do no more than the proofs of work it was able to pay for.
    fn check_headers_bytes(&self, _fork_height: u64, _headers: Vec<Vec<u8>>) -> Result<(), DriverError> {
        Err(DriverError::Unavailable("this driver does not check headers".into()))
    }

    /// **Story 12.2:** [`check_headers_bytes`](Self::check_headers_bytes) on behalf of the sending peer (its node id), so a header's
    /// never-seen RandomX seed is charged to that peer's new-seed budget. A refusal for the budget is `AgcStateError::SeedNotAdmitted`:
    /// retry later, not the peer's fault. The default ignores the sender.
    fn check_headers_bytes_from(&self, fork_height: u64, headers: Vec<Vec<u8>>, _from_peer: Option<Vec<u8>>) -> Result<(), DriverError> {
        self.check_headers_bytes(fork_height, headers)
    }

    /// **Headers that go on from `trail`**, checked as the header gate checks them. Returns the trail as far as they passed, and the refusal that
    /// stopped it. It writes nothing and decides no fork; a sync uses it to choose which peer to follow. The default follows none: `Ok(None)`.
    fn extend_trail(
        &self,
        _trail: HeaderTrail,
        _headers: Vec<Vec<u8>>,
        _from_peer: Option<Vec<u8>>,
    ) -> Result<Option<(HeaderTrail, Option<DriverError>)>, DriverError> {
        Ok(None)
    }

    /// **A branch this node will not switch to, told from its headers alone** (the sync asks for no body of one). `headers` are what
    /// [`check_headers_bytes_from`](Self::check_headers_bytes_from) passed up to the bound's refusal; `longer` says the peer's chain
    /// goes on past the last of them. The model weighs them and reports itself stuck if it should (D-82). It decides no fork and
    /// changes no chain state. The default keeps no report.
    fn report_unfollowable(
        &self,
        _fork_height: u64,
        _headers: Vec<Vec<u8>>,
        _longer: bool,
        _from_peer: Option<Vec<u8>>,
    ) -> Result<(), DriverError> {
        Ok(())
    }

    /// **Story 12.26 (D-219 §1):** tell the model that THIS node dialled `peer` (or `force_sync_peers` or `pinned_peers` names it), so the seed
    /// credits that peer earns live in a reserved set no inbound relay can flush. Only the node's own dial or settings may call it. The default
    /// does nothing.
    fn mark_outbound_peer(&self, _peer: Vec<u8>) -> Result<(), DriverError> {
        Ok(())
    }

    /// **Story 27.8 (DW-1485):** tell the model which peers the operator named, once, at start: the last build of the dialled peers' allowance
    /// is theirs. The default does nothing.
    fn set_named_peers(&self, _peers: Vec<Vec<u8>>) -> Result<(), DriverError> {
        Ok(())
    }
}

/// A driver that only has to exist, so a test can fill the slot. Every verb is unreachable: whoever uses it reads `is_set()` and
/// nothing else (Story 2.11's state machine). Here, and not in the test, because Story 2.6c's reachability scan allows the
/// trait's verbs to be named in this file and no wider (condition 7: no allowlist is widened).
#[cfg(test)]
pub(crate) struct SlotFiller;

#[cfg(test)]
impl ChainModelDriver for SlotFiller {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        unreachable!("SlotFiller fills a slot and nothing else")
    }

    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unreachable!("SlotFiller fills a slot and nothing else")
    }

    fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        unreachable!("SlotFiller fills a slot and nothing else")
    }

    fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        unreachable!("SlotFiller fills a slot and nothing else")
    }

    fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        unreachable!("SlotFiller fills a slot and nothing else")
    }

    fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
        unreachable!("SlotFiller fills a slot and nothing else")
    }

    fn health(&self) -> Result<DriverHealth, DriverError> {
        unreachable!("SlotFiller fills a slot and nothing else")
    }
}

/// How long `health` waits for the model's thread before it reports the model unavailable.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(5);

/// **Story 2.17 (DW-330): how a driver says "busy".** A driver whose thread is ALIVE but whose Health slot is taken by another
/// caller answers `DriverError::Unavailable` whose text starts with this prefix; [`ChainModelHandle::try_status`] is the one reader.
/// (A distinct `DriverError` variant would force an arm into every exhaustive match on it, in the gRPC and HTTP servers, which this
/// story's scope does not touch.) A dead thread and a silence past the timeout do NOT carry it. ⛔ Busy is never healthy.
pub const HEALTH_BUSY_PREFIX: &str = "busy: ";

/// **Story 2.6n (D-112 input 1): the AGC `ChainModelDriver` slot, moved OUT of `BlockchainDatabase`.** A cheap, cloneable handle
/// (clones share one slot): the node start-up fills it once, and everything that serves or syncs the other chain model reads it.
/// Empty on a node that runs no other model, and then every entry point answers [`DriverError::NoChainModel`].
///
#[derive(Clone, Default)]
pub struct ChainModelHandle {
    slot: Arc<Mutex<Option<Arc<dyn ChainModelDriver>>>>,
}

impl std::fmt::Debug for ChainModelHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChainModelHandle").field("is_set", &self.is_set()).finish()
    }
}

impl ChainModelHandle {
    /// Hold the other chain model's driver (clones of this handle share it). Never called when the node runs the legacy model.
    pub fn set(&self, model: Arc<dyn ChainModelDriver>) {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        *slot = Some(model);
    }

    /// Is anything in the slot?
    pub fn is_set(&self) -> bool {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// The driver, cloned out of the slot so the lock is NOT held across a (possibly long) call.
    fn model(&self) -> Result<Arc<dyn ChainModelDriver>, DriverError> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or(DriverError::NoChainModel)
    }

    /// The driver in the slot, if there is one. `None` on every node that runs no other model.
    pub fn driver(&self) -> Option<Arc<dyn ChainModelDriver>> {
        self.model().ok()
    }

    /// Write the other model's genesis (the cutover decides when).
    pub fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        self.model()?.apply_genesis()
    }

    /// Apply one block, given as bytes, on top of the other model's tip.
    pub fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        self.model()?.apply_block_bytes(bytes)
    }

    /// Fork choice for a branch given as bytes. Writes nothing.
    pub fn choose_fork_bytes(&self, fork_height: u64, new_branch: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        self.model()?.choose_fork_bytes(fork_height, new_branch)
    }

    /// Choose, rewind and apply; the old branch is restored if the new one is refused after the rewind.
    pub fn reorg_or_restore_bytes(
        &self,
        fork_height: u64,
        new_branch: Vec<Vec<u8>>,
        old_branch: Vec<Vec<u8>>,
    ) -> Result<DrivenReorg, DriverError> {
        self.model()?.reorg_or_restore_bytes(fork_height, new_branch, old_branch)
    }

    /// A template for the next block from the other model, for a miner's coinbase.
    pub fn build_template(&self, coinbase: Vec<u8>, header_bytes: usize) -> Result<DrivenTemplate, DriverError> {
        self.model()?.build_template(coinbase, header_bytes)
    }

    /// The other model's tip.
    pub fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        self.model()?.tip()
    }

    /// **The first caller of the model's `health()` (DW-228).** ⛔ An error asking (the thread gone, a timeout, or busy with
    /// another caller's Health: Story 2.17) is `Unavailable`, NEVER `Healthy`: a node whose engine cannot answer must not look fine.
    pub fn status(&self) -> ChainModelStatus {
        match self.try_status() {
            Ok(status) => status,
            Err(busy) => ChainModelStatus::Unavailable(busy),
        }
    }

    /// **Story 2.17 (DW-330): [`status`](Self::status), but "busy" is told apart.** `Err(why)` only when the model's thread is alive
    /// and ANOTHER caller's Health is in flight, so this call got no answer of its own (a caller that must have one may ask again).
    /// Every other outcome, including a dead thread and a silence past the timeout, is `Ok(..)` exactly as `status` gives it.
    /// ⛔ Busy is NEVER healthy: `status` maps it to `Unavailable`.
    pub fn try_status(&self) -> Result<ChainModelStatus, String> {
        let driver = match self.model() {
            Ok(d) => d,
            Err(_) => return Ok(ChainModelStatus::NoChainModel),
        };
        match driver.health() {
            Ok(DriverHealth::Healthy) => Ok(ChainModelStatus::Healthy),
            Ok(DriverHealth::Stuck(report)) => Ok(ChainModelStatus::Stuck(report)),
            Ok(DriverHealth::Poisoned(why)) => Ok(ChainModelStatus::Poisoned(why)),
            Err(DriverError::Unavailable(why)) if why.starts_with(HEALTH_BUSY_PREFIX) => Err(why),
            Err(e) => Ok(ChainModelStatus::Unavailable(e.to_string())),
        }
    }
}


/// **Story 12.17 (DW-576): "the chain-model thread died by panic", as a thing the node can wait on.**
///
/// A node whose chain-model thread is gone answers every verb "the chain-model thread is gone" for the life of the process while it
/// keeps its peers and reads READY. It must not look alive: the node waits on this and exits non-zero (a supervisor restarts it).
/// Process lifecycle only; nothing here is consensus-visible.
#[derive(Debug, Default)]
pub struct ChainModelFatal {
    /// The first reason and the process exit code that goes with it (Story 12.28: the code follows the REASON).
    reason: std::sync::Mutex<Option<(String, i32)>>,
    notify: tokio::sync::Notify,
}

/// The exit code of a fatal signal that names none: a dead or stalled thread (`ExitCode::UnknownError`, 102), which the unit restarts.
pub const FATAL_EXIT_CODE_DEFAULT: i32 = tari_common::exit_codes::ExitCode::UnknownError as i32;
/// **Story 12.28 (V12.17-2): the exit code of a runtime-poisoned chain state** (`ExitCode::DbInconsistentState`, 115): the poison is
/// durable, so the unit must not restart into it (`RestartPreventExitStatus=101 115`).
pub const FATAL_EXIT_CODE_POISONED: i32 = tari_common::exit_codes::ExitCode::DbInconsistentState as i32;

impl ChainModelFatal {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record `reason` (the first one wins) and wake the waiter, with the default exit code (102). Never panics.
    pub fn fire(&self, reason: impl Into<String>) {
        self.fire_with_code(reason, FATAL_EXIT_CODE_DEFAULT);
    }

    /// [`ChainModelFatal::fire`] with the exit code the process must end with. The first fire wins, reason AND code together. Never panics.
    pub fn fire_with_code(&self, reason: impl Into<String>, code: i32) {
        {
            let mut r = self.reason.lock().unwrap_or_else(|e| e.into_inner());
            if r.is_none() {
                *r = Some((reason.into(), code));
            }
        }
        self.notify.notify_one();
    }

    /// Why the thread died, if it did.
    pub fn reason(&self) -> Option<String> {
        self.reason.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(r, _)| r.clone())
    }

    /// The exit code that goes with the first reason, if one has fired.
    pub fn exit_code(&self) -> Option<i32> {
        self.reason.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, c)| *c)
    }

    /// Resolves when the thread has died by panic (at once if it already has).
    pub async fn wait(&self) -> String {
        loop {
            if let Some(r) = self.reason() {
                return r;
            }
            self.notify.notified().await;
        }
    }
}

/// Held for the life of the chain-model thread. Its `Drop` fires the signal ONLY when the thread is unwinding from a panic; a clean
/// return, and the host's ordinary `Drop`, leave it silent.
pub struct UnwindGuard {
    fatal: std::sync::Arc<ChainModelFatal>,
}

impl UnwindGuard {
    pub fn new(fatal: std::sync::Arc<ChainModelFatal>) -> Self {
        Self { fatal }
    }
}

impl Drop for UnwindGuard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let name = std::thread::current().name().unwrap_or("unnamed").to_string();
            self.fatal.fire(format!("the {name} thread panicked (the panic hook logged where)"));
        }
    }
}

/// **Story 24.7a (D-910): the pass-1 page rule, over synthetic blocks** (no proofs, no chain: the rule is a function of the blocks' payments alone).
/// Run: `cd node && cargo test --release -p tari_core --lib story_24_7a_pass_one -- --test-threads=1`.
#[cfg(test)]
mod story_24_7a_pass_one {
    use super::*;

    const LEDGER_FIRST_PAYMENT_BYTES: u64 = 1_593;

    /// A synthetic payment: every field distinct per `seed`, so a repeat, a skip or a swap shows. `trailer` makes it a first payment.
    fn payment(seed: u32, trailer: bool, nullifiers: usize) -> PaymentOutputs {
        let word = |tag: u8, i: u32| {
            let mut f = [tag; 32];
            f[..4].copy_from_slice(&i.to_be_bytes());
            f
        };
        PaymentOutputs {
            outputs: [(word(1, seed), vec![0xAA; 40], seed.to_be_bytes().to_vec()), (word(2, seed), vec![0xBB; 40], (!seed).to_be_bytes().to_vec())],
            trailer: trailer.then(|| {
                let mut t = vec![0xCC; 800];
                t[..4].copy_from_slice(&seed.to_be_bytes());
                t
            }),
            nullifiers: (0..nullifiers as u32).map(|k| word(3 + k as u8, seed)).collect(),
        }
    }

    fn block(height: u64, first_index: u64, lead: u32, payments: Vec<PaymentOutputs>) -> PassOneBlockRead {
        PassOneBlockRead { height, hash: [height as u8; 32], first_index, leaf_count: lead + 2 * payments.len() as u32, lead, payments }
    }

    /// Follows the cursors from `start` to the end of `[start, stop)`, as a wallet does. Returns every answer: its blocks, its `next_height`, its cursor.
    fn walk(
        blocks: &[PassOneBlockRead],
        start: u64,
        stop: u64,
    ) -> Vec<(Vec<DrivenEncryptedBlock>, u64, Option<DrivenPassOneCursor>)> {
        let mut answers = Vec::new();
        let (mut at, mut cursor) = (start, None);
        while at < stop {
            let a = page_pass_one(at, stop, cursor, |h| Ok(blocks[(h - blocks[0].height) as usize].clone())).unwrap();
            assert!(!a.0.is_empty(), "an answer to a range with blocks in it serves at least one");
            let advanced = match a.2 {
                Some(c) => (c.height, c.payment_index) > (at, cursor.map_or(0, |c: DrivenPassOneCursor| c.payment_index)),
                None => a.1 > at,
            };
            assert!(advanced, "every answer advances");
            at = a.1;
            cursor = a.2;
            answers.push(a);
        }
        answers
    }

    /// The answer's real size by the rule's own upper bound: each block's fields and each payment's.
    fn answer_bytes(a: &[DrivenEncryptedBlock], blocks: &[PassOneBlockRead]) -> u64 {
        let mut total = PASS_ONE_ANSWER_FIXED_BYTES;
        for b in a {
            let src = &blocks[(b.height - blocks[0].height) as usize];
            total += PASS_ONE_BLOCK_BYTES;
            // The payments served are those whose first offset is among the block's served outputs.
            let first = b.outputs.first().map(|o| ((o.offset - src.lead) / 2) as usize);
            if let Some(first) = first {
                let n = b.outputs.len() / 2;
                total += src.payments[first..first + n].iter().map(pass_one_payment_bytes).sum::<u64>();
            }
        }
        total
    }

    /// ⭐ THE MAIN TEST. A kept block of 21,063 first payments (the 2^25 B ceiling over a first payment's 1,593 B) answers with about 17 MB in one piece, over both limits.
    /// Paged: every answer is under the bound, the union of the answers is the block's outputs and nullifiers in order, none repeated and none skipped, a payment's
    /// two outputs, trailer and nullifier are never apart, and the walk ends at the next height.
    #[test]
    fn story_24_7a_a_block_of_first_payments_at_the_ceiling_is_paged_whole() {
        let n = (phase1_math::BLOCK_CEILING_BYTES / u128::from(LEDGER_FIRST_PAYMENT_BYTES)) as usize;
        assert_eq!(n, 21_063);
        let payments: Vec<PaymentOutputs> = (0..n as u32).map(|i| payment(i, true, 1)).collect();
        let whole: u64 = payments.iter().map(pass_one_payment_bytes).sum();
        assert!(whole > 17_000_000 && whole > 4 * MAX_PASS_ONE_ANSWER_BYTES, "the block's pass-1 data is about {whole} B: far over one answer");
        let chain = [block(7, 100, 1, payments.clone()), block(8, 100 + 1 + 2 * n as u64, 0, vec![])];
        let answers = walk(&chain, 7, 9);
        assert!(answers.len() >= 5, "{} answers", answers.len());

        let (mut outputs, mut nullifiers) = (Vec::new(), Vec::new());
        for (i, (served, next_height, cursor)) in answers.iter().enumerate() {
            assert!(answer_bytes(served, &chain) <= MAX_PASS_ONE_ANSWER_BYTES, "answer {i} is {} B", answer_bytes(served, &chain));
            assert!(served.len() <= 2 && served.iter().all(|b| b.height == 7 || b.height == 8));
            assert!(served.iter().filter(|b| b.height == 7).all(|b| b.first_index == 100 && b.output_count == 1 + 2 * n as u32), "the block's own facts are equal on every answer");
            for b in served.iter().filter(|b| b.height == 7) {
                assert_eq!(b.outputs.len() % 2, 0, "a page is whole payments");
                assert_eq!(b.nullifiers.len(), b.outputs.len() / 2);
                for pair in b.outputs.chunks(2) {
                    assert_eq!(pair[1].offset, pair[0].offset + 1, "a payment's two outputs are adjacent");
                    assert!(pair[0].trailer.is_some() && pair[1].trailer.is_none(), "the trailer rides with slot 0");
                }
                outputs.extend(b.outputs.clone());
                nullifiers.extend(b.nullifiers.clone());
            }
            if i + 1 < answers.len() {
                let c = cursor.expect("an answer before the last stops inside the block");
                assert_eq!((c.height, *next_height), (7, 7), "a partial block is where the next answer starts");
                assert_eq!(c.payment_index as usize * 2, outputs.len(), "the cursor is the payments served so far");
            } else {
                assert_eq!((*cursor, *next_height), (None, 9), "the last answer ends the range");
                assert_eq!(served.last().unwrap().height, 8, "and carries the next, empty, block");
            }
        }
        assert_eq!(outputs.len(), 2 * n);
        assert!(outputs.iter().enumerate().all(|(k, o)| o.offset as usize == 1 + k), "every offset once, in order, from the lead");
        let want: Vec<DrivenEncryptedOutput> = payments
            .iter()
            .enumerate()
            .flat_map(|(j, p)| {
                (0..2).map(move |w| DrivenEncryptedOutput {
                    offset: 1 + 2 * j as u32 + w as u32,
                    tag: <[u8; 4]>::try_from(p.outputs[w].2.as_slice()).unwrap(),
                    trailer: (w == 0).then(|| p.trailer.clone().unwrap()),
                })
            })
            .collect();
        assert_eq!(outputs, want, "the union of the pages is the block's outputs, trailers included");
        assert_eq!(nullifiers, payments.iter().flat_map(|p| p.nullifiers.clone()).collect::<Vec<_>>(), "and its nullifiers, in the block's order");
    }

    /// A page that has no room for another payment does not read the next block. Every block read here is a block served.
    #[test]
    fn story_24_7a_pass_one_a_full_page_reads_no_block_it_does_not_serve() {
        assert_eq!(PASS_ONE_SMALLEST_PAYMENT_BYTES, pass_one_payment_bytes(&payment(0, false, 1)));
        // Room for the fixed parts and one block, filled with the smallest payments to within one payment and a block's own fields.
        let room = MAX_PASS_ONE_ANSWER_BYTES - PASS_ONE_ANSWER_FIXED_BYTES - PASS_ONE_BLOCK_BYTES;
        let n = (room / PASS_ONE_SMALLEST_PAYMENT_BYTES - 1) as u32;
        let left = room - u64::from(n) * PASS_ONE_SMALLEST_PAYMENT_BYTES;
        assert!(left >= PASS_ONE_BLOCK_BYTES && left < PASS_ONE_BLOCK_BYTES + PASS_ONE_SMALLEST_PAYMENT_BYTES, "{left}");
        let chain = [
            block(1, 0, 0, (0..n).map(|i| payment(i, false, 1)).collect()),
            block(2, 2 * u64::from(n), 0, vec![payment(n, false, 1)]),
        ];
        let mut read = Vec::new();
        let (served, next_height, cursor) = page_pass_one(1, 3, None, |h| {
            read.push(h);
            Ok(chain[(h - 1) as usize].clone())
        })
        .unwrap();
        assert_eq!((served.len(), next_height, cursor), (1, 2, None));
        assert_eq!(read, vec![1], "the second block was read and dropped");
    }

    /// A payment planted in the last page is found there, whole, with its trailer; and a payment that opens a page (a trailer on a page boundary) is whole too.
    #[test]
    fn story_24_7a_a_payment_planted_in_the_last_page_is_found_and_a_trailer_on_a_page_boundary_is_whole() {
        let n = 12_000usize;
        let mut payments: Vec<PaymentOutputs> = (0..n as u32).map(|i| payment(i, true, 1)).collect();
        payments[n - 1] = payment(0xDEAD_BEEF, true, 2);
        let chain = [block(3, 0, 0, payments.clone())];
        let answers = walk(&chain, 3, 4);
        assert!(answers.len() >= 3);
        let last = &answers.last().unwrap().0[0];
        let at = last.outputs.len() - 2;
        assert_eq!(last.outputs[at].tag, 0xDEAD_BEEFu32.to_be_bytes(), "the planted payment is the last two outputs of the last page");
        assert_eq!(last.outputs[at].trailer.as_ref().map(|t| t[..4].to_vec()), Some(0xDEAD_BEEFu32.to_be_bytes().to_vec()));
        assert_eq!(last.nullifiers.len(), last.outputs.len() / 2 + 1, "its two nullifiers came with it");
        assert_eq!(last.outputs[at + 1].offset as usize, 2 * n - 1);
        // Every page boundary falls between payments: each page after the first opens on a payment's slot 0 and its trailer.
        for (served, _, _) in answers.iter().skip(1) {
            let first = &served[0].outputs[0];
            assert!(first.trailer.is_some() && first.offset % 2 == 0, "a page opens on a payment's first output, with its trailer");
        }
    }

    /// A cursor is refused when it names another block than the first asked, a block at or past the range's end, or a payment the block does not have.
    #[test]
    fn story_24_7a_a_cursor_past_the_end_is_refused_and_a_replayed_cursor_is_harmless() {
        let chain = [block(5, 0, 0, (0..10).map(|i| payment(i, false, 1)).collect()), block(6, 20, 0, vec![])];
        let load = |h: u64| Ok(chain[(h - 5) as usize].clone());
        let refused = |start, stop, c: Option<DrivenPassOneCursor>| match page_pass_one(start, stop, c, load) {
            Err(DriverError::Model(m)) => matches!(m.downcast_ref::<OutputReadError>(), Some(OutputReadError::Cursor { .. })),
            other => {
                let _ = other;
                false
            },
        };
        let at = |height, payment_index| Some(DrivenPassOneCursor { height, payment_index });
        assert!(refused(5, 7, at(5, 10)), "payment 10 of a block of 10");
        assert!(refused(5, 7, at(5, 11)), "past it");
        assert!(refused(5, 7, at(5, u32::MAX)));
        assert!(refused(5, 7, at(6, 1)), "payment 1 of a block of none");
        assert!(refused(5, 7, at(6, 0)), "another block than the first asked");
        assert!(refused(5, 7, at(4, 0)), "below it");
        assert!(refused(5, 6, at(6, 0)), "a block outside the range asked");
        assert!(refused(7, 7, at(7, 0)), "an empty range has no place to continue from");
        assert!(!refused(5, 7, at(5, 9)), "the last payment");
        assert!(!refused(5, 7, at(5, 0)), "the first");
        assert!(!refused(6, 7, at(6, 0)), "the start of a block of no payment");
        // A replayed cursor is a read of the same place: the same answer, byte for byte; nothing is held between two.
        let c = at(5, 4);
        let a = page_pass_one(5, 7, c, load).unwrap();
        assert_eq!(a, page_pass_one(5, 7, c, load).unwrap());
        assert_eq!(a.0[0].outputs[0].offset, 8, "from payment 4: its first output is at offset 8");
        assert_eq!(a.0[0].outputs.len(), 12, "and the six payments after it, whole");
        assert_eq!(a.1, 7);
    }

    /// A page holds one payment at least, however big the payment is, so a walk never stalls on one; a payment is never cut.
    #[test]
    fn story_24_7a_a_page_holds_one_payment_at_least_and_a_payment_is_never_cut() {
        let mut huge = payment(1, true, 2);
        huge.trailer = Some(vec![9; 5 * 1024 * 1024]);
        let chain = [block(1, 0, 0, vec![payment(0, false, 1), huge.clone(), payment(2, true, 1)])];
        let answers = walk(&chain, 1, 2);
        let sizes: Vec<usize> = answers.iter().map(|(b, _, _)| b[0].outputs.len() / 2).collect();
        assert_eq!(sizes, vec![1, 1, 1], "the first payment, then the one over the bound alone, then the last");
        assert_eq!(answers[1].0[0].outputs[0].trailer.as_ref().map(Vec::len), Some(5 * 1024 * 1024));
        assert_eq!(answers[1].0[0].nullifiers.len(), 2);
    }

    /// A 32-block range of mid-sized blocks of first payments (the range cap, `MAX_ENCRYPTED_RANGE`): each answer is under the bound, blocks are whole except
    /// the last of an answer, and a walk visits every payment of every block once, in order.
    #[test]
    fn story_24_7a_a_range_of_32_mid_sized_first_payment_blocks_is_served_in_pages_in_order() {
        let per = 1_500usize;
        let mut first_index = 0u64;
        let chain: Vec<PassOneBlockRead> = (0..MAX_ENCRYPTED_RANGE)
            .map(|h| {
                let b = block(h, first_index, 0, (0..per as u32).map(|i| payment(h as u32 * 100_000 + i, true, 1)).collect());
                first_index += u64::from(b.leaf_count);
                b
            })
            .collect();
        let answers = walk(&chain, 0, MAX_ENCRYPTED_RANGE);
        assert!(answers.len() >= 10 && answers.len() <= 14, "{} answers for about 42 MB", answers.len());
        let mut seen: Vec<(u64, u32)> = Vec::new();
        for (i, (served, next_height, cursor)) in answers.iter().enumerate() {
            assert!(answer_bytes(served, &chain) <= MAX_PASS_ONE_ANSWER_BYTES, "answer {i}");
            for (k, b) in served.iter().enumerate() {
                let whole = b.outputs.len() == 2 * per;
                assert!(whole || k == 0 || k + 1 == served.len(), "only the first (a tail) and the last (a head) block of an answer are partial");
                seen.extend(b.outputs.chunks(2).map(|p| (b.height, p[0].offset)));
            }
            let last = served.last().unwrap();
            match cursor {
                Some(c) => assert_eq!((c.height, *next_height), (last.height, last.height)),
                None => assert_eq!(*next_height, last.height + 1),
            }
        }
        let want: Vec<(u64, u32)> = (0..MAX_ENCRYPTED_RANGE).flat_map(|h| (0..per as u32).map(move |j| (h, 2 * j))).collect();
        assert_eq!(seen, want, "every payment of every block once, in order");
    }

    /// The sum is an upper bound on the real encoding (the real `encoded_len` is held to it in `agc_node`); here, its pieces are as the proto has them.
    #[test]
    fn story_24_7a_the_byte_sum_counts_a_trailer_and_a_nullifier_as_the_proto_encodes_them() {
        // A repeat payment's two outputs of 14 B and one nullifier of 34; a first payment adds the trailer's 800 B, its key (1) and its length (2), and one more length byte on the output's entry.
        assert_eq!(pass_one_payment_bytes(&payment(1, false, 1)), 14 + 14 + 34);
        assert_eq!(pass_one_payment_bytes(&payment(1, true, 1)), (14 + 803 + 1) + 14 + 34);
        assert_eq!(pass_one_payment_bytes(&payment(1, true, 2)), (14 + 803 + 1) + 14 + 2 * 34);
        assert_eq!((varint_len(0), varint_len(127), varint_len(128), varint_len(u64::MAX)), (1, 1, 2, 10));
        assert!(MAX_PASS_ONE_ANSWER_BYTES < 6 * 1024 * 1024, "under the wallet's decode limit, and so under the node's 8 MiB");
    }
}
