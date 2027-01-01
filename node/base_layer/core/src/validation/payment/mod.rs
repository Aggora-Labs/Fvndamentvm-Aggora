// Copyright 2026. The AggoraCoin Project
//
// Story 2.6: validates one AGC payment end to end: the proof, the epoch, the nullifier, the city bound, the root window and the fee floor, against Story 2.5's
// live engine (`chain_storage::{notes, nullifiers, roots}`) and `reference/phase1-math`'s consensus arithmetic (NFR4: this module calls it and never
// re-implements it).
//
// ⭐ **Story 14.8 (Epic 14, D-233/D-234): the proof is PLONK on gnark, 512 B, and it is verified IN THIS PROCESS** by `agc-plonk-verifier` (Story 14.5) under the
// compiled-in keys (`GENESIS_VK`, `GENESIS_VK_TWO_INPUT`) that this node pins by their sha256 at construction and refuses to run without (DW-813). There is no
// child process, no pipe, no respawn budget, no canary, no CRS file and no `bb`: a verify that fails is a bad payment, and an `Error::Internal` of the verifier
// is a NODE fault (`RejectReason::VerifierUnavailable`), never charged to a sender. `[CANDIDATE]` until Story 1.12; nothing here is audited (I-9).
//
// ⭐ **Story 24.7a (D-848, D-900, D-904, D-909): the pair-key payment, the only payment.** The statement has 10 (one input) or 13 (two inputs) public inputs and
// carries NO age and NO `k`: **this module never reads `k_table.bin`** and no path of the node derives a `k` to validate a payment (the circuit proves the
// demurrage `owed` against the frozen k tree). The codec is `wire_pair.rs`, the only one: 751 or 1,551 B (one input), 793 or 1,593 B (two inputs), dispatched by
// length (D-813).
//
// **A value the wire never carries, by construction** (so no runtime "is this the wire value" check can be skipped): the two ciphertext digests. The node always
// recomputes each from the bytes it actually holds (`ct`, `tag`, and slot 0's `h` of the `flag || trailer`), by the ONE copy of the functions
// (`agc_poseidon2::{pair_digest_slot0, pair_digest_slot1, trailer_hash}`, which the wallet calls too), so a swapped ciphertext, tag or trailer, a stripped trailer
// and a flipped flag all fail verification the same way. The node never learns the handshake: it validates no point and no ML-KEM byte.
//
// **The order of the checks (DW-2111, I-10):** everything cheap first (the fee floor, the epoch, the nullifiers' order, the field elements, the root window, the
// spent nullifiers: no hash, no proof decode), then the proof's own codec check, then the statement words (the 800 B trailer hash is about 0.5 ms of the
// ~0.75 ms a junk payment could otherwise make a node spend), and only last the SNARK.
//
// **The stand-in (test builds only).** The node's tests cannot prove (no Go, no `agc_prover` in `node/`). State-machine tests that only need a payment
// to get past the verification step use `ProofCheck::StandIn`, which is gated by `cfg(test)` and compiled into no other build; the verification path itself
// is exercised by a committed corpus of REAL payments under the real keys (`tests/story_14_8.rs`). `PaymentValidator::new()` builds the real one.
mod mempool_priority;
mod wire_pair;
pub(crate) use wire_pair::genesis_values as wire_genesis_values;

use agc_plonk_verifier::{Shape, VerifyingKey};
use sha2::{Digest, Sha256};

use crate::chain_storage::{nullifiers::NullifierSet, poseidon2::Field, roots::RootWindow};

pub use mempool_priority::{AnyPayment, MempoolRejectReason, PaymentMempool, DEFAULT_MEMPOOL_MAX_BYTES};
/// Story 26.9: the shape part of the `kat.block.wire` line.
pub(crate) use wire_pair::kat_wire_shapes;
/// Tests only (DW-2111, Story 24.7a P7b): the count of proof decodes this thread made, for a test of another module.
#[cfg(test)]
pub(crate) use wire_pair::PROOF_DECODES;
pub use wire_pair::{
    city_to_wire,
    field_from_slice,
    is_canonical_field,
    one_input_len_at,
    MessageParts,
    one_input_statement_len_at,
    proof_digest,
    transaction_id_of_parts,
    transaction_id_of_wire_bytes,
    two_input_len_at,
    two_input_statement_len_at,
    two_input_transaction_id_of_parts,
    two_input_transaction_id_of_wire_bytes,
    PairCarried,
    PaymentTransaction,
    TupleSlot,
    TwoInputPayment,
    WireError,
    BN254_FR_MODULUS_BE,
    CT_LEN,
    LABEL_TWO_INPUT_TRANSACTION,
    MAX_PAYMENT_WIRE_LEN,
    PAIR_FIRST_WIRE_LEN,
    PAIR_PUBLIC_INPUTS,
    PAIR_STATEMENT_LEN,
    PAIR_TAG_LEN,
    PAIR_TRAILER_LEN,
    PAIR_TWO_INPUT_FIRST_WIRE_LEN,
    PAIR_TWO_INPUT_PUBLIC_INPUTS,
    PAIR_TWO_INPUT_STATEMENT_LEN,
    PAIR_TWO_INPUT_WIRE_LEN,
    PAIR_WIRE_LEN,
    PROOF_LEN,
};

/// The LIVE roster size (H-3, D-808, D-19): a city is valid only below it. NOT the circuit's bound: the circuit proves
/// `city < CITY_ID_BOUND` (65,536, D-211), headroom for added cities; the node
/// enforces membership here, and moving this is Story 10.4's.
pub const ROSTER_SIZE: u32 = 28_414;
/// The 32-byte tag FIELD of a coinbase output, a Foundation payment and the note store (D-17, `mechanisms.md` section 6.6): a payment's two 4-byte view tags
/// (D-904) are stored in its first 4 bytes, the rest zero. One definition: the store's.
pub use crate::chain_storage::notes::TAG_FIELD_LEN;
// DW-2106: a payment's city is a `u16` on the wire, and the circuit's bound is exactly that width, so no city narrows with `as`: the bound and the width agree
// at compile time, and a larger id from a message is refused by `city_to_wire`.
const _: () = assert!(phase1_math::CITY_ID_BOUND as u64 == u16::MAX as u64 + 1);

/// The verification key `circuits/plonk` proves against, committed at `circuits/plonk/vk/agc_payment.vk` (a verification key is PUBLIC data; the proving key
/// and the SRS are NOT committed) and embedded from that exact file, the same pattern as the `k` table above. It is gnark v0.16.4's `VerifyingKey.WriteTo`
/// of the one-input payment circuit, made by `agc-plonk setup` on Aztec's Ignition points (`circuits/plonk/README.md`, `toolchain/pins.env`).
///
/// ⚠️ **`[CANDIDATE]` until Story 1.12 freezes spec v1.** A circuit change regenerates this file, its `.sha256`, `GENESIS_VK_SHA256` and
/// `toolchain/pins.env`'s `PLONK_VK_SHA256` in one commit, and is a different genesis. Nothing here is audited (I-9).
pub const GENESIS_VK: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../circuits/plonk/vk/agc_payment.vk"
));
/// The pin: `VerifyingKey::fingerprint()` (the sha256 of ALL the key's bytes) of the one key this node runs under. A literal on purpose, so that changing the
/// key cannot go unseen in a diff of this file; a test reads `circuits/plonk/vk/agc_payment.vk.sha256` and `toolchain/pins.env` and fails if any of the three
/// drift. `PaymentValidator::new` refuses to build (so the node refuses to run) on any other key (DW-813).
pub const GENESIS_VK_SHA256: &str = "f23f200e3df0ded05bce82ce54acdc04d821581779b948773cf846333a70ae2f";

/// ⭐ **Story 14.8a (D-234 section 3, D-222 item 1): the SECOND compiled-in key, the two-input payment circuit's** (`circuits/plonk/payment2`, Story 14.7),
/// committed at `circuits/plonk/vk/agc_payment2.vk`, copied from a pinned `agc-plonk setup -circuit two` run (reproduced on the main machine, 2026-11-14) and
/// never hand-made. It verifies the sixth list's payments and nothing else; the one-input key above verifies the first list's and nothing else (no proof
/// verifies under two keys, D-222 section 4). The same rule as the first: compiled in, pinned by its sha256 in three places, refused at start-up on any
/// drift (DW-813's pattern), and reachable from no config, flag, environment variable, signed item or checkpoint. `[CANDIDATE]` until Story 1.12.
pub const GENESIS_VK_TWO_INPUT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../circuits/plonk/vk/agc_payment2.vk"
));
/// The two-input key's pin: its `fingerprint()` (the sha256 of all its bytes), a literal so a change shows in a diff; equal to `toolchain/pins.env`'s
/// `PLONK2_VK_SHA256` and `circuits/plonk/vk/agc_payment2.vk.sha256` (a test reads both).
pub const GENESIS_VK_TWO_INPUT_SHA256: &str = "bb483429bd2e760be00c7400f4d36764d0cd29f9bc1b0d616859621a711df709";

/// **The start-up key check** (DW-813): parses `bytes` as the key of `shape` (chosen by the caller, never inferred from the key) and requires its `fingerprint()`
/// to be `pin` (lowercase hex). Factored out so a test can drive it with a wrong pin or a wrong key (the embedded bytes are `'static` and cannot be flipped). It
/// is called by [`PaymentValidator::new`] BEFORE any payment is read, once per shape with that shape's two constants (`GENESIS_VK`/`GENESIS_VK_SHA256` and
/// `GENESIS_VK_TWO_INPUT`/`GENESIS_VK_TWO_INPUT_SHA256`): no config, flag, environment variable or signed item supplies any of them.
pub(crate) fn check_vk(shape: Shape, bytes: &[u8], pin: &str) -> Result<VerifyingKey, String> {
    let vk = VerifyingKey::from_bytes_for(shape, bytes).map_err(|e| format!("the verification key is refused: {e}"))?;
    let got = hex::encode(vk.fingerprint());
    if !got.eq_ignore_ascii_case(pin) {
        return Err(format!("the verification key does not match its pinned fingerprint (DW-813): expected {pin}, got {got}"));
    }
    // The pin is of the key's whole bytes; a key whose fingerprint equals the pin is these bytes, and the file's own hash must agree.
    let file = hex::encode(Sha256::digest(bytes));
    if !file.eq_ignore_ascii_case(pin) {
        return Err(format!("the verification key bytes do not hash to the pin (DW-813): expected {pin}, got {file}"));
    }
    Ok(vk)
}

mod proof_check;
use proof_check::ProofCheck;
mod proof_memory;
pub use proof_memory::{ProofMemory, ProofMemoryStats, PROOF_MEMORY_DOMAIN, PROOF_MEMORY_ENTRIES};

/// Story 14.12: fewer cache-missing proofs than this in a block are checked on the calling thread (a spawn costs more than it saves).
pub const PARALLEL_MIN_JOBS: usize = 8;
/// Story 14.12: the most verification workers a block check starts, whatever the machine offers.
pub const MAX_VERIFY_WORKERS: usize = 8;

/// Story 14.12: the pure worker-count rule: fewer than [`PARALLEL_MIN_JOBS`] jobs run inline (0), else `min(cores, MAX_VERIFY_WORKERS, ceil(jobs / PARALLEL_MIN_JOBS))`
/// (a count of 1 also runs inline).
pub(crate) fn worker_count_for(jobs: usize, cores: usize) -> usize {
    if jobs < PARALLEL_MIN_JOBS {
        return 0;
    }
    cores.min(MAX_VERIFY_WORKERS).min(jobs.div_ceil(PARALLEL_MIN_JOBS))
}

/// Story 14.12: one verification with a panic CONTAINED, for the paths that run on the calling (host) thread: a panic is this node's fault (`Error::Internal`,
/// which maps to `VerifierUnavailable`), never an unwind through the chain-model thread.
fn verify_contained(check: &ProofCheck, shape: Shape, proof: &[u8], words: &[Field]) -> Result<(), agc_plonk_verifier::Error> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check.verify(shape, proof, words))).unwrap_or(Err(agc_plonk_verifier::Error::Internal))
}

/// Story 14.12: test-only switches of the parallel path. Empty in every non-test build.
#[derive(Clone, Debug, Default)]
pub(crate) struct ParallelKnobs {
    /// `Some(n)`: use exactly `n` workers (at most the job count) whatever the threshold.
    #[cfg(test)]
    pub(crate) force_workers: Option<usize>,
    /// Every attempt to start a worker fails (the pool cannot start).
    #[cfg(test)]
    pub(crate) fail_spawn: bool,
}

/// **The two encrypted outputs of ONE payment of either shape, in leaf order** (slot 0, then slot 1), with the handshake trailer a first payment carries and
/// the nullifiers it publishes: what the wallet-facing reads serve (Story 9.5). A block's payments read as these in its leaf order: every one-input payment's,
/// then every two-input payment's, so a reader on one list never silently drops the second list's outputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentOutputs {
    /// `(commitment, ciphertext, view tag)` of slot 0's output, then of slot 1's (the ciphertext 40 B, the tag 4 B, D-904).
    pub outputs: [(Field, Vec<u8>, Vec<u8>); 2],
    /// The 800 B handshake trailer of a first payment (flag 1), `None` for flag 0: the payee's pair key is made from it (it rides with slot 0's output).
    pub trailer: Option<Vec<u8>>,
    /// One nullifier for a one-input payment; two for a two-input payment, in slot order (a, b).
    pub nullifiers: Vec<Field>,
}

fn outputs_of(carried: &PairCarried, commitments: [Field; 2], nullifiers: Vec<Field>) -> PaymentOutputs {
    PaymentOutputs {
        outputs: [
            (commitments[0], carried.ct0.to_vec(), carried.tag0.to_vec()),
            (commitments[1], carried.ct1.to_vec(), carried.tag1.to_vec()),
        ],
        trailer: carried.trailer.as_ref().map(|t| t.to_vec()),
        nullifiers,
    }
}

impl From<&PaymentTransaction> for PaymentOutputs {
    fn from(p: &PaymentTransaction) -> Self {
        outputs_of(&p.carried, p.outputs(), p.nullifiers().to_vec())
    }
}

impl From<&TwoInputPayment> for PaymentOutputs {
    fn from(p: &TwoInputPayment) -> Self {
        outputs_of(&p.carried, p.outputs(), p.nullifiers().to_vec())
    }
}

/// The result of a gated check (`PaymentValidator::validate_gated`): the payment's own refusal, or the gate's refusal to spend
/// a verification on it. **The gate's refusal is not a verdict on the payment**: it says nothing about whether the proof is good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GatedReject {
    Rejected(RejectReason),
    GateDenied,
}

/// Why a payment is rejected. Every variant is a distinct, named reason (the spec's "rejection reasons must
/// be distinct and surfaced"), so Story 2.9's tests can assert *why*, and a wallet can show the user
/// something true.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RejectReason {
    /// D-25: `fee < wire_size * FEE_PRICE_PER_BYTE`, on the whole length (751 or 1,551 B for a one-input payment, 793 or 1,593 B for a two-input one; the trailer is paid for).
    /// Story 24.7a (DW-2111): the first check made, before any field, hash or proof is read.
    FeeBelowFloor { fee: u64, wire_size: u64, required: u128 },
    /// **Story 14.8a (D-813 item 3, DW-827): a two-input payment's nullifiers are not strictly ascending** as 32-byte big-endian values (equal, or in the
    /// other order). One pair of spends has ONE encoding; the wallet swaps the inputs to meet it. Refused before the root, the nullifier set and the proof.
    NullifiersNotCanonical,
    /// **Story 14.8a: a refusal of ONE tuple of a two-input payment**, naming which (`a` or `b`): the city's bound or its place on the live roster. `reason` is
    /// never itself a `Tuple` (one level, by construction: only `RejectReason::in_tuple` builds it).
    Tuple { slot: TupleSlot, reason: Box<RejectReason> },
    /// DW-2111 (cheap, before any hash or proof decode): a field element of the payment (`root`, a nullifier, an output commitment) is at or above the BN254
    /// scalar modulus, so it is no field element and no state lookup could name it. A payment read from bytes cannot hold one; one built in memory can.
    NonCanonicalField { field: &'static str },
    /// N-2, FR11: `epoch != height / blocks_per_epoch` (the network's, Story 8.7a).
    WrongEpoch { claimed: u32, expected: u32 },
    /// H-3, D-211: `city >= CITY_ID_BOUND`, the circuit's own bound (which is also the widest id a `u16` on the wire holds, so a payment's own city can never be
    /// refused by it; the state's check of an id from elsewhere uses it). Whether an id below it
    /// is a live city is the state's check: [`RejectReason::CityNotOnRoster`], [`RejectReason::CityNotYetAdmitted`].
    CityOutOfRange { city: u32 },
    /// Story 10.4 (H-3, D-9, D-211): the id is below the circuit's bound but on no roster: not a genesis city and not added by any complete decision.
    /// The wallet rebuilds the payment with another city.
    CityNotOnRoster { city: u32 },
    /// Story 10.4 (`mechanisms.md` §3 item 7): the id is a city a complete decision adds, but at `admission_epoch`, after the epoch this payment
    /// claims. It is a valid destination from that epoch and not before; the wallet waits, or names another city.
    CityNotYetAdmitted { city: u32, admission_epoch: u32 },
    /// Story 10.5 (`mechanisms.md` §3 item 8, D-211): the city was REMOVED by the Foundation's term decision, at or before the epoch this payment
    /// claims. Nothing is lost (the payment is not spent, and a spend's demurrage must never vanish into a counter nobody can use); the wallet
    /// rebuilds it with another city.
    CityRemoved { city: u32 },
    /// N-1, H-2, D-18: `root` is not in the recent-root window, the last `ROOT_WINDOW_LEN` blocks (200 since Story 1.25).
    RootNotInWindow,
    /// N-4: this nullifier has already been spent (on the chain Story 2.5's `NullifierSet` reflects).
    NullifierAlreadySpent,
    /// D-234/Story 14.5: the proof is not the one legal encoding of a proof (a point flag, a coordinate at or above `p`, a point off the curve or the
    /// subgroup, a scalar at or above `r`, a wrong length: `agc_plonk_verifier::Error` names the check).
    ProofDecodeRejected(agc_plonk_verifier::Error),
    /// N-7: the proof did not verify against the ten (or thirteen) public inputs the node built (which may be because a ciphertext digest, the trailer's `h`,
    /// or any other field the prover's circuit run actually used disagreed with what the node derived: see this module's own doc comment).
    ProofVerificationFailed,
    /// **A NODE fault, never a verdict on the payment** (Story 14.8): the verifier returned `Error::Internal` (or was handed a key or a public-input
    /// count that is not its own), which cannot be caused by a sender's bytes. It is never scored, never a ban and never a bad-list entry; it is distinct
    /// from `ProofVerificationFailed` so a caller can tell "the verifier is at fault" from "this payment is bad".
    VerifierUnavailable(String),
    /// A storage or hashing failure unrelated to the payment's own validity (an `Err` from `RootWindow`/
    /// `NullifierSet`, or the Poseidon2 hasher) — always treated as a rejection, never an accept.
    Internal(String),
}

/// `height` must agree with the tip `roots`/`nullifiers` are actually at, or a caller could get the epoch
/// checked against one height while the root/nullifier state is silently a different one (a caller wiring
/// bug, not a payment's own invalidity). Shared by `PaymentValidator::validate` (step 6) and
/// `PaymentMempool::revalidate` (`mempool_priority.rs`), which take the same `height` alongside the same two
/// engines and need the identical guard (follow-up review findings on both). Pure integer comparisons against
/// each engine's own already-loaded tip (no I/O). A tip of `None` (no history yet) constrains nothing: there
/// is no "wrong" state to disagree with before the very first block.
pub(crate) fn check_height_consistency(height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
    if let Some(tip) = roots.tip_height() {
        if tip.checked_add(1) != Some(height) {
            return Err(RejectReason::Internal(format!(
                "height {height} is inconsistent with the root window's tip ({tip}); caller must pass a height \
                 and a root/nullifier state that describe the same chain position"
            )));
        }
    }
    if let Some(tip) = nullifiers.tip_height() {
        if tip.checked_add(1) != Some(height) {
            return Err(RejectReason::Internal(format!(
                "height {height} is inconsistent with the nullifier set's tip ({tip}); caller must pass a \
                 height and a root/nullifier state that describe the same chain position"
            )));
        }
    }
    Ok(())
}

impl RejectReason {
    /// Story 14.8a: `reason`, naming the two-input tuple it refuses. A reason that already names a tuple is not wrapped twice.
    ///
    /// ⛔ A fault of THIS node (`Internal`, `VerifierUnavailable`) is never wrapped: it is no verdict on a tuple, and every caller that keeps a
    /// valid block off the bad-block list (`is_the_blocks_fault`, `is_this_nodes_fault`, `blamed_payment`) matches it on the outer reason. Wrapped,
    /// a disk read error on tuple b would bad-list a valid block (review of Story 14.8a, H-1).
    pub fn in_tuple(slot: TupleSlot, reason: RejectReason) -> RejectReason {
        match reason {
            r @ (RejectReason::Tuple { .. } | RejectReason::Internal(_) | RejectReason::VerifierUnavailable(_)) => r,
            r => RejectReason::Tuple { slot, reason: Box::new(r) },
        }
    }

    /// The refusal itself, seen through a [`RejectReason::Tuple`] (what a caller matching on a city verdict reads).
    pub fn inner(&self) -> &RejectReason {
        match self {
            RejectReason::Tuple { reason, .. } => reason,
            r => r,
        }
    }
}

/// Everything `validate` needs that is not per-transaction: the verification step (the two pinned keys). No `k` table: the statement has no age (Story 24.7a).
pub struct PaymentValidator {
    proof_check: ProofCheck,
    /// Blocks in an epoch on the network this validator serves (Story 8.7a, D-89 §2), for the N-2 check. Mainnet's
    /// (`phase1_math::BLOCKS_PER_EPOCH`) until [`PaymentCheck::set_blocks_per_epoch`] says otherwise; `AgcChainState` always says.
    blocks_per_epoch: u64,
    /// Story 14.12: the passes this validator remembers (shared with the other validator on the host thread through [`PaymentValidator::with_memory`]).
    memory: ProofMemory,
    knobs: ParallelKnobs,
}

impl PaymentValidator {
    /// Builds the validator for **the** genesis verification key, `GENESIS_VK`, compiled into this binary from
    /// `circuits/plonk/vk/agc_payment.vk`. The caller supplies no key, so no caller can hand it a differently-built one; and construction **fails
    /// closed** unless the key parses as the one-input payment key and its fingerprint is exactly `GENESIS_VK_SHA256` (DW-813: the same check
    /// `k_table.bin` gets at start-up, D-6). A node built against a rebuilt circuit refuses to start instead of silently verifying against another
    /// chain's key. It starts no process and opens no file.
    ///
    /// ⚠️ The vk is `[CANDIDATE]` until Story 1.12 freezes spec v1 (see `GENESIS_VK`).
    /// Story 14.8a: and the two-input key, `GENESIS_VK_TWO_INPUT`, by the same check under `Shape::TwoInput` against `GENESIS_VK_TWO_INPUT_SHA256`. Either key
    /// drifting from its pin refuses the whole validator: a node runs both keys or none.
    pub fn new() -> Result<Self, RejectReason> {
        let one = check_vk(Shape::OneInput, GENESIS_VK, GENESIS_VK_SHA256).map_err(RejectReason::Internal)?;
        let two = check_vk(Shape::TwoInput, GENESIS_VK_TWO_INPUT, GENESIS_VK_TWO_INPUT_SHA256).map_err(RejectReason::Internal)?;
        Ok(PaymentValidator {
            proof_check: ProofCheck::Real { one: Box::new(one), two: Box::new(two) },
            blocks_per_epoch: phase1_math::BLOCKS_PER_EPOCH,
            memory: ProofMemory::new(),
            knobs: ParallelKnobs::default(),
        })
    }

    /// Story 14.12: this validator remembers its passes in `memory` (the pool's and the chain state's validators share one).
    pub fn with_memory(mut self, memory: ProofMemory) -> Self {
        self.memory = memory;
        self
    }

    /// Story 14.12: a handle to the memory of passes.
    pub fn proof_memory(&self) -> ProofMemory {
        self.memory.clone()
    }

    /// Sets the epoch length the N-2 check divides by (Story 8.7a). `AgcChainState` calls this at open with its network's
    /// `agc_blocks_per_epoch`, so a validator can never disagree with the state it serves.
    pub fn set_blocks_per_epoch(&mut self, blocks_per_epoch: u64) {
        assert!(blocks_per_epoch > 0, "an epoch of 0 blocks");
        self.blocks_per_epoch = blocks_per_epoch;
    }

    /// Validates one payment against consensus state as of `height` (the block it would be accepted into, or
    /// the next height a mempool would place it at). Cheapest checks first (the spec's DoS-ordering task, DW-2111):
    /// the fee floor and the field elements (arithmetic), the epoch, then two state lookups (root window, nullifier set), then the proof's
    /// own decode, then the statement words (the ciphertext digests and the trailer's hash), and only last the full SNARK
    /// verification, so an invalid transaction never costs a hash or a proof where a cheaper check already decides it.
    ///
    /// Does **not** insert `tx.nullifier` into `nullifiers` or push anything into `roots` — this is a pure
    /// check; the caller applies its effects only once the transaction is actually accepted into a block
    /// (the same separation Story 2.5's `NullifierSet::insert_if_absent` already keeps from `contains`).
    pub fn validate(
        &mut self,
        tx: &PaymentTransaction,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason> {
        self.validate_cheap(tx, height, roots, nullifiers)?;
        self.validate_proof(tx)
    }

    /// [`PaymentValidator::validate`] with a **gate between the cheap checks and the expensive ones** (Story 2.6d, JR-9, the junk-
    /// proof defence floor). The cheap checks (the fee floor, the fields, the epoch, the root window, the nullifier: no proof decode, no hash, no
    /// SNARK) run first; then `gate` is asked whether the *sender* may spend a verification, and only if it says yes does the proof
    /// get decoded, the words hashed and the SNARK verified. A payment the cheap checks refuse never touches the gate, so an
    /// honest peer's stale payments cost it no budget; a payment that passes them and is then refused the gate costs this node
    /// nothing more. The gate is the only difference from `validate`: the same two functions run in the same order.
    pub fn validate_gated(
        &mut self,
        tx: &PaymentTransaction,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
        gate: &mut dyn FnMut() -> bool,
    ) -> Result<(), GatedReject> {
        self.validate_cheap(tx, height, roots, nullifiers).map_err(GatedReject::Rejected)?;
        if !gate() {
            return Err(GatedReject::GateDenied);
        }
        self.validate_proof(tx).map_err(GatedReject::Rejected)
    }

    /// The cheap half of [`PaymentValidator::validate`]: everything that decides a payment without decoding its proof or hashing its trailer (DW-2111).
    fn validate_cheap(
        &mut self,
        tx: &PaymentTransaction,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason> {
        // 1. The fee floor (D-25) on the WHOLE length, trailer included (a first payment pays for its 800 B): a hard consensus rule, never a junk-scoring
        //    heuristic (Story 2.9's job). The first check, as the cheapest and the one a spammer must pay.
        let wire_size = tx.wire_size();
        let required = phase1_math::FEE_PRICE_PER_BYTE * u128::from(wire_size);
        if u128::from(tx.fee) < required {
            return Err(RejectReason::FeeBelowFloor { fee: tx.fee, wire_size, required });
        }

        // 2. The field elements (a payment read from bytes holds none above the modulus; one built in memory can).
        check_fields_canonical(&[("root", &tx.root), ("nullifier", &tx.nullifier), ("out0", &tx.out0), ("out1", &tx.out1)])?;

        // 3. The epoch (N-2, FR11): a block-height division, no state lookup. The city bound (H-3, D-211) is the type's: a `u16` is below `CITY_ID_BOUND`;
        //    membership of the live roster is the state's check, made before this one (`AgcChainState::check_payment_city`).
        let expected_epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
        if tx.epoch != expected_epoch {
            return Err(RejectReason::WrongEpoch { claimed: tx.epoch, expected: expected_epoch });
        }

        // 4. `height` must agree with the tip `roots`/`nullifiers` are actually at (follow-up review finding):
        //    without this, the epoch check above and the two state lookups below could each be satisfied
        //    against a *different* height with nothing to catch it -- a caller wiring bug, not a payment's own
        //    invalidity, so it is checked once, here, rather than trusted implicitly by every call site. Shared
        //    with `PaymentMempool::revalidate` (`mempool_priority.rs`), which takes the same `height` alongside
        //    the same two engines and needs the identical guard (second follow-up review finding).
        check_height_consistency(height, roots, nullifiers)?;

        // 5. The root window (N-1, H-2, D-18): one state lookup, no cryptography.
        if !roots.contains(&tx.root).map_err(|e| RejectReason::Internal(e.to_string()))? {
            return Err(RejectReason::RootNotInWindow);
        }

        // 6. The nullifier (N-4): one state lookup.
        if nullifiers.contains(&tx.nullifier).map_err(|e| RejectReason::Internal(e.to_string()))? {
            return Err(RejectReason::NullifierAlreadySpent);
        }

        Ok(())
    }

    /// The expensive half of [`PaymentValidator::validate`]: the proof's codec check, then the statement words, then the verification. Run only once everything
    /// cheaper has agreed (and, on the mempool's path, the sender's budget allows).
    fn validate_proof(&mut self, tx: &PaymentTransaction) -> Result<(), RejectReason> {
        // 7. The proof's own codec (one legal encoding). A payment decoded by `from_wire_bytes_deferring_proof` has not had it yet (DW-2111).
        tx.check_proof_encoding().map_err(proof_decode_reason)?;
        // 8. The ten public inputs in the frozen order, the digests derived from the bytes the transaction carries (the trailer hashed here, never earlier).
        let words = tx.statement_words().map_err(words_fault)?;
        // 9. The one expensive step (N-7), under the ONE-input key.
        self.verify_remembering(Shape::OneInput, &tx.proof, &words)
    }

    /// Story 14.12: the one expensive step, through the memory of passes. A hit is exactly "this (key, shape, proof, words) verified": it skips ONLY the verify call. A
    /// miss verifies, and only an `Ok` is remembered (a refusal or a fault of this machine never is).
    fn verify_remembering(&self, shape: Shape, proof: &[u8], words: &[Field]) -> Result<(), RejectReason> {
        let key = ProofMemory::key(&self.proof_check.fingerprint(shape), shape, proof, words);
        if self.memory.contains_and_touch(&key) {
            return Ok(());
        }
        self.memory.count_verified(1);
        self.proof_check.verify(shape, proof, words).map_err(map_verify_error)?;
        self.memory.insert_passed(key);
        Ok(())
    }

    /// **Story 14.12: every payment of a block** (the one-input list, then the two-input list), with the expensive proofs not found in the memory checked in
    /// PARALLEL. Returns the first failing position in list order as `(position, reason)`, the position counting the one-input list first (`>= payments.len()` is
    /// the two-input list), exactly what the one-at-a-time path blames: (a) in order, the cheap half, the words and the memory lookup of each position, stopping at the
    /// first position whose cheap half or words fail (`c`); (b) the misses before `c` are the jobs; (c) the jobs run (inline when few, or when no worker can start);
    /// (d) the first non-pass in list order wins, else `c`'s failure, else `Ok`; (e) every passed job is remembered. ⛔ H-1: a position whose verification never
    /// completed is `VerifierUnavailable`, this node's fault, never the block's. "The first error to ARRIVE" is wrong: the verdict is by position.
    pub fn validate_block(
        &mut self,
        payments: &[PaymentTransaction],
        two_input: &[TwoInputPayment],
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), (usize, RejectReason)> {
        struct Job<'a> {
            position: usize,
            shape: Shape,
            proof: &'a [u8],
            words: Vec<Field>,
            key: [u8; 32],
        }
        let n1 = payments.len();
        let mut jobs: Vec<Job<'_>> = Vec::new();
        let mut stop: Option<(usize, RejectReason)> = None;
        for position in 0..n1 + two_input.len() {
            let (shape, proof, words) = if position < n1 {
                let tx = &payments[position];
                let step = self.validate_cheap(tx, height, roots, nullifiers).and_then(|()| self.words_of_one(tx));
                match step {
                    Ok(w) => (Shape::OneInput, tx.proof.as_slice(), w),
                    Err(e) => {
                        stop = Some((position, e));
                        break;
                    },
                }
            } else {
                let tx = &two_input[position - n1];
                let step = self.validate_two_input_cheap(tx, height, roots, nullifiers).and_then(|()| self.words_of_two(tx));
                match step {
                    Ok(w) => (Shape::TwoInput, tx.proof.as_slice(), w),
                    Err(e) => {
                        stop = Some((position, e));
                        break;
                    },
                }
            };
            let key = ProofMemory::key(&self.proof_check.fingerprint(shape), shape, proof, &words);
            if !self.memory.contains_and_touch(&key) {
                jobs.push(Job { position, shape, proof, words, key });
            }
        }

        // (c) the proofs: `None` is a job that never completed.
        let mut results: Vec<Option<Result<(), agc_plonk_verifier::Error>>> = (0..jobs.len()).map(|_| None).collect();
        let workers = self.worker_count(jobs.len());
        if workers <= 1 {
            for (i, job) in jobs.iter().enumerate() {
                let r = verify_contained(&self.proof_check, job.shape, job.proof, &job.words);
                let failed = r.is_err();
                results[i] = Some(r);
                // Story 25.4 (DW-2380): a proof verified on this thread is progress.
                crate::chain_storage::chain_model_watchdog::beat();
                if failed {
                    break; // the scan below stops at the first non-pass; later jobs are never read
                }
            }
        } else {
            let slots: Vec<std::sync::Mutex<Option<Result<(), agc_plonk_verifier::Error>>>> = (0..jobs.len()).map(|_| std::sync::Mutex::new(None)).collect();
            let next = std::sync::atomic::AtomicUsize::new(0);
            let first_bad = std::sync::atomic::AtomicUsize::new(usize::MAX);
            let proof_check = &self.proof_check;
            // A big block takes longer to check than the chain-model watchdog waits, so each proof a worker finishes is a heartbeat of the thread that
            // waits here. Never on a timer: a worker that hangs adds nothing and the watchdog still ends the node. Each job is taken once and the block's
            // size bounds their number, so a block cannot keep the beats going for ever.
            let heartbeat = crate::chain_storage::chain_model_watchdog::current();
            #[cfg(test)]
            let fail_spawn = self.knobs.fail_spawn;
            let (jobs_ref, slots_ref, next_ref, bad_ref, heartbeat_ref) = (&jobs, &slots, &next, &first_bad, &heartbeat);
            let started = std::thread::scope(|scope| {
                let mut handles = Vec::new();
                for w in 0..workers {
                    #[cfg(test)]
                    if fail_spawn {
                        continue;
                    }
                    let spawned = std::thread::Builder::new().name(format!("agc-verify-{w}")).spawn_scoped(scope, move || loop {
                        let i = next_ref.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        if i >= jobs_ref.len() || i > bad_ref.load(std::sync::atomic::Ordering::SeqCst) {
                            return;
                        }
                        let job = &jobs_ref[i];
                        let r = proof_check.verify(job.shape, job.proof, &job.words);
                        if r.is_err() {
                            bad_ref.fetch_min(i, std::sync::atomic::Ordering::SeqCst);
                        }
                        if let Ok(mut slot) = slots_ref[i].lock() {
                            *slot = Some(r);
                        }
                        if let Some(heartbeat) = heartbeat_ref {
                            heartbeat.beat();
                        }
                    });
                    if let Ok(h) = spawned {
                        handles.push(h);
                    }
                }
                let started = handles.len();
                for h in handles {
                    let _ = h.join(); // a worker that died leaves its job's slot empty: `VerifierUnavailable` below
                }
                started
            });
            if started == 0 {
                // A pool that cannot start is not a fault: the jobs run here, and the verdict is exact.
                for (i, job) in jobs.iter().enumerate() {
                    let r = verify_contained(&self.proof_check, job.shape, job.proof, &job.words);
                    let failed = r.is_err();
                    results[i] = Some(r);
                    crate::chain_storage::chain_model_watchdog::beat();
                    if failed {
                        break;
                    }
                }
            } else {
                for (i, slot) in slots.into_iter().enumerate() {
                    results[i] = slot.into_inner().ok().flatten();
                }
            }
        }

        // (d) and (e), on this thread: the first non-pass in list order, every pass remembered.
        let mut verdict: Option<(usize, RejectReason)> = None;
        let mut checked = 0u64;
        for (job, result) in jobs.iter().zip(results) {
            match result {
                Some(r) => {
                    checked += 1;
                    match r {
                        Ok(()) => self.memory.insert_passed(job.key),
                        Err(e) => {
                            if verdict.is_none() {
                                verdict = Some((job.position, map_verify_error(e)));
                            }
                        },
                    }
                },
                None => {
                    // Never run (a worker died, or the scan will not reach it). Only the first non-pass matters.
                    if verdict.is_none() {
                        let died = RejectReason::VerifierUnavailable("a verification worker died".to_string());
                        note_verifier_fault(&died);
                        verdict = Some((job.position, died));
                    }
                },
            }
        }
        self.memory.count_verified(checked);
        match verdict {
            Some(v) => Err(v),
            None => stop.map_or(Ok(()), Err),
        }
    }

    /// How many workers a block check with `jobs` cache misses uses: 0 or 1 means inline.
    fn worker_count(&self, jobs: usize) -> usize {
        #[cfg(test)]
        if let Some(n) = self.knobs.force_workers {
            return n.min(jobs);
        }
        if jobs < PARALLEL_MIN_JOBS {
            return 0;
        }
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        worker_count_for(jobs, cores)
    }

    /// The proof's codec check, then the ten words of a one-input payment (the expensive half's first two steps, shared with the block path).
    fn words_of_one(&self, tx: &PaymentTransaction) -> Result<Vec<Field>, RejectReason> {
        tx.check_proof_encoding().map_err(proof_decode_reason)?;
        Ok(tx.statement_words().map_err(words_fault)?.to_vec())
    }

    /// As [`PaymentValidator::words_of_one`], the thirteen words of a two-input payment.
    fn words_of_two(&self, tx: &TwoInputPayment) -> Result<Vec<Field>, RejectReason> {
        tx.check_proof_encoding().map_err(proof_decode_reason)?;
        Ok(tx.statement_words().map_err(words_fault)?.to_vec())
    }

    /// **Validates one TWO-input payment** against consensus state as of `height`, in the cheap-before-expensive order of the spec (I-10,
    /// D-26): the fee floor on its whole length (D-25), the field elements, the epoch, the nullifiers' ONE strict order (D-813, DW-2104), the height, the
    /// root, both nullifiers, then the proof's codec, the thirteen words and the proof under the TWO-input key. Pure: inserts nothing. The live-roster check of
    /// both cities is the state's (`AgcChainState::check_payment_cities_of`), made before this one.
    pub fn validate_two_input(&mut self, tx: &TwoInputPayment, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        self.validate_two_input_cheap(tx, height, roots, nullifiers)?;
        self.validate_two_input_proof(tx)
    }

    /// [`PaymentValidator::validate_two_input`] with the junk-defence gate between the cheap half and the expensive one, as `validate_gated` is for the first list.
    pub fn validate_two_input_gated(
        &mut self,
        tx: &TwoInputPayment,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
        gate: &mut dyn FnMut() -> bool,
    ) -> Result<(), GatedReject> {
        self.validate_two_input_cheap(tx, height, roots, nullifiers).map_err(GatedReject::Rejected)?;
        if !gate() {
            return Err(GatedReject::GateDenied);
        }
        self.validate_two_input_proof(tx).map_err(GatedReject::Rejected)
    }

    /// The cheap half of [`PaymentValidator::validate_two_input`]: no proof decode, no hash, no SNARK.
    fn validate_two_input_cheap(&mut self, tx: &TwoInputPayment, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        // 1. The fee floor (D-25) on the payment's OWN whole length, trailer included: 894 x 793 = 708,942 atomic units at the floor of a repeat payment (no new constant,
        //    `mechanisms.md` §2 untouched).
        let wire_size = tx.wire_size();
        let required = phase1_math::FEE_PRICE_PER_BYTE * u128::from(wire_size);
        if u128::from(tx.fee) < required {
            return Err(RejectReason::FeeBelowFloor { fee: tx.fee, wire_size, required });
        }
        // 2. The field elements.
        check_fields_canonical(&[("root", &tx.root), ("nf_a", &tx.nf_a), ("nf_b", &tx.nf_b), ("out0", &tx.out0), ("out1", &tx.out1)])?;
        // 3. The epoch (N-2).
        let expected_epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
        if tx.epoch != expected_epoch {
            return Err(RejectReason::WrongEpoch { claimed: tx.epoch, expected: expected_epoch });
        }
        // 4. D-813 item 3, DW-2104: one order for the pair, STRICTLY ascending (a == b is not an order): a comparison of two 32-byte strings. The cities' bound is the type's.
        if !tx.nullifiers_are_canonical() {
            return Err(RejectReason::NullifiersNotCanonical);
        }
        // 5. The height agrees with the engines' tip; 6. the root window; 7. both nullifiers.
        check_height_consistency(height, roots, nullifiers)?;
        if !roots.contains(&tx.root).map_err(|e| RejectReason::Internal(e.to_string()))? {
            return Err(RejectReason::RootNotInWindow);
        }
        for nf in tx.nullifiers() {
            if nullifiers.contains(&nf).map_err(|e| RejectReason::Internal(e.to_string()))? {
                return Err(RejectReason::NullifierAlreadySpent);
            }
        }
        Ok(())
    }

    /// The expensive half: the proof's codec, the thirteen words, the proof under the TWO-input key.
    fn validate_two_input_proof(&mut self, tx: &TwoInputPayment) -> Result<(), RejectReason> {
        tx.check_proof_encoding().map_err(proof_decode_reason)?;
        let words = tx.statement_words().map_err(words_fault)?;
        self.verify_remembering(Shape::TwoInput, &tx.proof, &words)
    }
}

/// A field element at or above the modulus, refused by name (the cheap half of both shapes).
fn check_fields_canonical(fields: &[(&'static str, &Field)]) -> Result<(), RejectReason> {
    match fields.iter().find(|(_, value)| !is_canonical_field(value)) {
        Some(&(field, _)) => Err(RejectReason::NonCanonicalField { field }),
        None => Ok(()),
    }
}

/// A proof that is not the one legal encoding: the sender's fault, by the verifier crate's own named reason.
fn proof_decode_reason(e: WireError) -> RejectReason {
    match e {
        WireError::Proof(inner) => RejectReason::ProofDecodeRejected(inner),
        other => RejectReason::Internal(other.to_string()),
    }
}

/// The words of a payment could not be derived: the hash refused an input every decode keeps below the modulus, so it is a fault of THIS node, never a sender's.
fn words_fault(e: WireError) -> RejectReason {
    RejectReason::Internal(e.to_string())
}

/// **Story 18.13 (DW-1053, D-825 section 3): the ONE report-only count of verifier faults**, kept where the fault is made (`map_verify_error` and the
/// worker-died verdict), so mempool admission and block application both move it. It counts `VerifierUnavailable` only, never `Internal`, and an invalid proof
/// (the sender's fault) never. Cumulative since process start. ⛔ Nothing reads it back into a verdict, a score, a ban or an ordering; `alerts.rs` samples it.
static VERIFIER_FAULTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The verifier faults counted since process start.
pub fn verifier_fault_count() -> u64 {
    VERIFIER_FAULTS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Counts `reason` if it is a verifier fault.
pub fn note_verifier_fault(reason: &RejectReason) {
    if matches!(reason, RejectReason::VerifierUnavailable(_)) {
        VERIFIER_FAULTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The mapping `validate`'s final step applies to a verifier refusal. **`Error::Internal`, a key that is not the shape's key and a public-input count
/// that is not the shape's (10 or 13) cannot be caused by a sender's bytes** (the node built the words, and the key is compiled in), so they are the node's fault
/// (`VerifierUnavailable`: never scored, never a ban, never a bad-list entry). The codec's refusals are `ProofDecodeRejected` and every other refusal is
/// `ProofVerificationFailed`. Factored out so a test can drive each arm.
pub(crate) fn map_verify_error(e: agc_plonk_verifier::Error) -> RejectReason {
    use agc_plonk_verifier::Error as E;
    match e {
        E::Internal | E::Key(_) | E::PublicInputCount { .. } => {
            let fault = RejectReason::VerifierUnavailable(format!("the verifier faulted: {e}"));
            note_verifier_fault(&fault);
            fault
        },
        E::ProofLength { .. }
        | E::PointUncompressed { .. }
        | E::PointIdentity { .. }
        | E::PointXNotCanonical { .. }
        | E::PointNotOnCurve { .. }
        | E::PointNotInSubgroup { .. }
        | E::PointSignFlag { .. }
        | E::ScalarNotCanonical { .. }
        | E::NotTheOnlyEncoding => RejectReason::ProofDecodeRejected(e),
        E::PublicInputNotCanonical { .. }
        | E::DegenerateChallenge
        | E::DegenerateBatch
        | E::AlgebraicRelation
        | E::OpeningCheck => RejectReason::ProofVerificationFailed,
    }
}

// ⛔ Keep this AFTER `GENESIS_VK` and `ProofCheck`: the static key scan
// (`no_config_cli_env_signed_item_or_checkpoint_path_reaches_a_verification_key`) reads each file only up to its FIRST `#[cfg(test)]`,
// so a `cfg(test)` item above the key would silently hide the rest of this file from it. (Story 14.8: `ProofCheck`'s `#[cfg(test)]` variant
// and the stand-in functions are inside that prefix on purpose; the scan reads only the text before the first `#[cfg(test)]`, which is the key's.)
#[cfg(test)]
pub(crate) use proof_check::{standin_proof, standin_proof_salted};
#[cfg(test)]
mod tests;

/// Story 26.9: the fee floor and the order of the cheap checks, as the mempool and the block check ask them.
pub(crate) fn kat_fee_floor(k: &mut crate::blocks::genesis_kats::Kat) {
    use crate::blocks::genesis_kats::{golden, PAYMENT, PAYMENT_TWO};
    let mut validator = PaymentValidator::new().expect("the pinned keys parse");
    let one = PaymentTransaction::from_wire_bytes(&golden(PAYMENT).wire).expect("the committed payment decodes");
    let two = TwoInputPayment::from_wire_bytes(&golden(PAYMENT_TWO).wire).expect("the committed payment decodes");
    let roots_of = |root: &Field| {
        let mut roots = RootWindow::in_memory();
        roots.push(1, *root).expect("an empty window");
        roots
    };
    // One variation of one field at a time; the refusal's KIND is recorded (its place in the order) as a fixed number.
    fn number(reason: &RejectReason) -> u32 {
        match reason {
            RejectReason::FeeBelowFloor { .. } => 1,
            RejectReason::NullifiersNotCanonical => 2,
            RejectReason::Tuple { slot, reason } => {
                let tuple: u32 = match slot {
                    TupleSlot::A => 100,
                    TupleSlot::B => 200,
                };
                tuple.saturating_add(number(reason))
            },
            RejectReason::NonCanonicalField { .. } => 3,
            RejectReason::WrongEpoch { .. } => 4,
            RejectReason::CityOutOfRange { .. } => 5,
            RejectReason::CityNotOnRoster { .. } => 6,
            RejectReason::CityNotYetAdmitted { .. } => 7,
            RejectReason::CityRemoved { .. } => 8,
            RejectReason::RootNotInWindow => 9,
            RejectReason::NullifierAlreadySpent => 10,
            RejectReason::ProofDecodeRejected(_) => 11,
            RejectReason::ProofVerificationFailed => 12,
            RejectReason::VerifierUnavailable(_) => 13,
            RejectReason::Internal(_) => 14,
        }
    }
    let outcome = |k: &mut crate::blocks::genesis_kats::Kat, verdict: Result<(), RejectReason>| {
        k.code(verdict.err().map_or(0, |reason| number(&reason)));
    };
    // The floor of each golden payment, typed: a formula here would follow the function it checks.
    let floor: u64 = 671_394;
    for (fee, epoch, height, known, spent) in [
        (floor, 0u32, 2u64, true, false),
        (floor - 1, 0, 2, true, false),
        (floor, 1, 2, true, false),
        (floor, 0, 3, true, false),
        (floor, 0, 2, false, false),
        (floor, 0, 2, true, true),
    ] {
        let mut tx = one.clone();
        tx.fee = fee;
        tx.epoch = epoch;
        let roots = roots_of(if known { &tx.root } else { &tx.out0 });
        let mut nullifiers = NullifierSet::in_memory();
        if spent {
            nullifiers.begin_block(1).expect("an empty set");
            nullifiers.insert_if_absent(tx.nullifier).expect("new");
        }
        outcome(k, validator.validate_cheap(&tx, height, &roots, &nullifiers));
    }
    let floor: u64 = 1_424_142;
    for (fee, epoch, swapped) in [(floor, 0u32, false), (floor - 1, 0, false), (floor, 1, false), (floor, 0, true)] {
        let mut tx = two.clone();
        tx.fee = fee;
        tx.epoch = epoch;
        if swapped {
            std::mem::swap(&mut tx.nf_a, &mut tx.nf_b);
        }
        let roots = roots_of(&tx.root);
        outcome(k, validator.validate_two_input_cheap(&tx, 2, &roots, &NullifierSet::in_memory()));
    }
}
