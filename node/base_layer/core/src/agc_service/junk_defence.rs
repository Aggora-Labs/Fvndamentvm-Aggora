// Copyright 2026. The AggoraCoin Project
//
// Story 2.6d, **JR-9: the junk-proof defence floor** (`docs/fees.md` §5.2, Jean's J-3). The live node meets junk proofs at the
// cutover, not at Story 2.9: this is the *requirement*, not the tuning. Story 2.9 tests and extends it.
//
// **The attack.** A valid proof with one scalar mutated decodes and fails to verify, with any public inputs the sender likes, so every cheap
// pre-check tests only what the sender chose and the fee is unbacked. It is not relayed, so there is no amplification: the cost lands on
// each victim. ⭐ **Story 14.8 (PLONK, in process): MEASURED 1.9 ms median and 2.8 ms p99 a verification on this server** (Story 14.5,
// `plonk-verifier/README.md`; the codec check is part of it). The budgets below were set for the UltraHonk verifier (5.9 ms + 0.5 ms) and are
// LEFT AS THEY ARE on purpose: `VERIFY_COST_US` is a flat per-attempt charge that is now a ceiling 2.3x the measured p99, so one core absorbs
// at least ~156 attempts a second and in fact about 350-520. The argument for leaving them (the other way would be to RAISE the admission
// rate, and nothing needs it): (1) this server is not the hobbyist box, whose CPU may be 2-3x slower, and the charge must hold there;
// (2) a lower charge buys no honest user anything (the budget is a backstop for floods, an honest payment is refused only past 78 a second
// for the whole node); (3) DW-802: a spammed ceiling day (the 2^26 B ceiling holds 86,258 payments a block) is a 4-core load only at a verify
// of 5.56 ms or less, and `VERIFY_COST_US` is above it, so the defence's own arithmetic never understates the cost; (4) a bad proof is
// now refused at the codec (a flag, a coordinate, a scalar) before any pairing, which costs microseconds, so the budget is spent only on
// proofs that are well-formed. A re-derivation from the measurement is Story 14.10's.
//
// **What this guarantees** (JR-9's five items, in order):
//  1. *A per-peer and a global verification budget, new peers on a small quota.* Token buckets in verifications (below).
//  2. *The cost of a bad proof is charged to the connection, never to a payment id.* A failed proof raises the sending peer's
//     score; at `DROP_SCORE` the peer is dropped and banned for `BAN_MS`. Nothing is recorded against the payment (its nullifier,
//     its id), so a hostile peer cannot make this node refuse an honest copy of a payment by sending a bad one first.
//  3. *Block validation never waits on the mempool's budget.* This module is consulted by `AgcMempool::submit_from` and nothing
//     else; `AgcChainState` does not know it exists (`agc_state_is_reachable_from_no_live_path`'s scan and
//     `agc_defence_is_not_on_the_block_path` both say so). A block's payments are always verified.
//  4. *The node's own wallet's sends are exempt* (`Origin::Local`): never budgeted, never scored.
//  5. *The default is a budget a hobbyist box cannot exceed by construction*: see the arithmetic below, pinned by a `const` assertion.
//
// **Cheap before expensive.** The budget is charged by a *gate* that `PaymentValidator::validate_gated` calls after its cheap
// checks (lengths, the age's width, the fee floor, the epoch, the city, the root window, the nullifier: no proof decode, no hash,
// no SNARK) and before the proof is decoded. A payment the cheap checks refuse never reaches the gate, so it costs its sender no
// budget and costs this node microseconds; a stale payment from an honest peer is not scored at all.
//
// **The arithmetic** (`VERIFY_COST_US` = 6.4 ms, the UltraHonk figure kept as a ceiling over PLONK's measured 1.9 ms median / 2.8 ms p99, see above; `docs/fees.md` JR-9):
//
//   one core                      = 1,000,000 us / 6,400 us            = ~156 verifications a second
//   GLOBAL_REFILL_PER_SEC = 78    = 78 x 6,400 us                      = 499,200 us a second = **half a core**, however many
//                                                                         peers there are. This is the ceiling the junk-proof flood
//                                                                         can take from a node, however large the flood. A hobbyist
//                                                                         box of 4 cores keeps >= 87% of its CPU for everything else.
//   GLOBAL_BURST = 156            = one second of one core, spent at once (a block arrives and a burst of payments with it).
//   PEER_REFILL_PER_SEC = 8       = 51 ms of CPU a second (5% of a core) from one established peer. 10 such peers fill the global
//                                   budget (10 x 8 = 80 >= 78), so no set of established peers can exceed it either.
//   NEW_PEER_REFILL_PER_SEC = 2   = 13 ms a second (1.3% of a core); NEW_PEER_BURST = 8 = 51 ms in one go. A peer must deliver
//                                   `GRADUATION_VALID` = 16 payments whose proofs VERIFY before it gets the established quota, so a
//                                   sybil that opens a thousand connections gets a thousand tiny quotas, all inside the global one.
//   FAILED_PROOF_PENALTY = 25     / DROP_SCORE = 100: **the fourth bad proof drops the peer.** A line-rate flood of junk proofs
//                                   from one connection therefore costs this node at most 4 verifications (25.6 ms) before the
//                                   connection is gone and banned for an hour. The budget is the backstop for what the score does
//                                   not catch (a flood of payments that verify slowly, or valid-looking floods from many peers).
//   (no over-budget penalty, Story 12.13): a peer that sends past its quota is refused `OverBudget` unverified, NOT scored and NEVER
//                                   dropped for volume; each refusal costs this node a map lookup and no verification.
//   SCORE_DECAY_PER_MIN = 10      : an honest peer that now and then forwards one bad payment (a relayed attack it did not
//                                   itself verify) is forgiven at 10 points a minute and never reaches `DROP_SCORE`.
//
// ⚠️ **What is bounded here is itself attacker-influenced state** (I-10), so every table is capped: `MAX_TRACKED_PEERS` peers
// (least recently seen evicted; an evicted peer returns as a NEW peer, on the small quota) and `MAX_BANNED` bans (oldest evicted).
// ⚠️ `[RESEARCH-GRADE]`: the numbers are placeholders for Story 2.9 and 6.3 to measure; the *shape* is the requirement.
use std::collections::{BTreeMap, HashMap};

use log::warn;

use crate::validation::payment::RejectReason;

/// ⭐ **Story 16.30 (D-823): a drop is warned about at most once per reason per this long** (the relay's `WARN_EVERY` is this constant, so the node has one number).
pub const DROP_WARN_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// Story 16.30: why a payment was dropped without a verification. The names are stable: a reader (the health route, the digest, an alert) matches on them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JunkDrop {
    /// The sending peer was over its own quota.
    PeerOverQuota,
    /// The node's own verification budget was spent.
    NodeBudget,
    /// The peer had its fair share of a contended budget this second (Story 13.5).
    ContendedShare,
}

impl JunkDrop {
    pub const ALL: [JunkDrop; 3] = [JunkDrop::PeerOverQuota, JunkDrop::NodeBudget, JunkDrop::ContendedShare];
    pub const fn name(self) -> &'static str {
        match self {
            JunkDrop::PeerOverQuota => "junk.peer_over_quota",
            JunkDrop::NodeBudget => "junk.node_budget",
            JunkDrop::ContendedShare => "junk.contended_share",
        }
    }
}

/// What one verification is CHARGED as costing a core. Story 14.8: PLONK measures 1.9 ms median and 2.8 ms p99 in process (`MEASURED_VERIFY_P99_US`),
/// and the 6,400 us of the UltraHonk verifier (5.9 ms to verify, 0.5 ms to decode) is kept as a deliberate ceiling over it (see the module doc).
/// Story 18.17 (DW-802), stated against the committed quiet record (`testnet/results/story-18-17/verify-speed-record.json`, server, i7-8700, load 0.5): this
/// charge is 3.4 times the one-input median (1.88 ms) and 2.9 times its p99 (2.19 ms); `VERIFY_COST_TWO_INPUT_US` is 3.8 times the two-input median
/// (1.90 ms) and 3.2 times its p99 (2.25 ms). A ceiling-day fill is a 4-core load only if a verify costs 5.56 ms or less; at the recorded figure it is
/// 1.35 cores. `plonk-verifier/tests/speed.rs` holds these figures to the constants. No value here changed.
pub const VERIFY_COST_US: u64 = 6_400;
/// The measured p99 of one PLONK verification on this server (Story 14.5, `plonk-verifier/README.md`): the figure the charge is shown against.
pub const MEASURED_VERIFY_P99_US: u64 = 2_800;

/// ⭐ **Story 14.8a (D-222 section 4, Jean): the junk budget is charged in microseconds PER LIST, never as a flat count.** Which payment list a
/// verification is for: the first list's one-input payment (12 public inputs) or the sixth list's two-input payment (17).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentList {
    OneInput,
    TwoInput,
}

/// The measured p99 of one TWO-input PLONK verification on the main machine (Story 14.8a, 2026-11-14, `plonk-verifier/tests/speed.rs`
/// `a_two_input_verify_takes_under_10_ms_median_and_p99`, 400 runs, release, run alone): median 2.07-2.08 ms, p99 2.67 ms and 3.14 ms in two
/// runs (the one-input shape on the same machine: median 2.08 ms, p99 2.32-2.40 ms). The larger p99 is the one taken: the figure the two-input
/// charge is shown against.
pub const MEASURED_VERIFY_TWO_INPUT_P99_US: u64 = 3_140;
/// What one TWO-input verification is CHARGED: `VERIFY_COST_US` unless the two-input p99, scaled by the one-input margin (6,400 / 2,800), is higher
/// (the spec's rule; the const assertions below hold it). 3,140 x 6,400 / 2,800 = 7,177.1 us, so 7,178 us (1.12 of a one-input token).
pub const VERIFY_COST_TWO_INPUT_US: u64 = 7_178;
const _: () = assert!(VERIFY_COST_TWO_INPUT_US >= VERIFY_COST_US);
const _: () = assert!(VERIFY_COST_TWO_INPUT_US * MEASURED_VERIFY_P99_US >= MEASURED_VERIFY_TWO_INPUT_P99_US * VERIFY_COST_US);
// Not more than the rule asks (a charge above the scaled p99 and above the one-input charge would refuse honest two-input payments for nothing).
const _: () = assert!(
    VERIFY_COST_TWO_INPUT_US == VERIFY_COST_US ||
        VERIFY_COST_TWO_INPUT_US * MEASURED_VERIFY_P99_US <= MEASURED_VERIFY_TWO_INPUT_P99_US * VERIFY_COST_US + MEASURED_VERIFY_P99_US
);

/// The per-list table: what one verification of `list` is charged, in microseconds of a core.
pub const fn verify_cost_us(list: PaymentList) -> u64 {
    match list {
        PaymentList::OneInput => VERIFY_COST_US,
        PaymentList::TwoInput => VERIFY_COST_TWO_INPUT_US,
    }
}

/// `list`'s charge in thousandths of a budget token (a token is `VERIFY_COST_US` of a core; the buckets count thousandths).
/// Rounded UP: the gate never takes less than the table says (review of Story 14.8a: a floor took 1,121 milli, 7,174 us, under the rule).
const fn cost_milli(list: PaymentList) -> u64 {
    (verify_cost_us(list) * 1_000).div_ceil(VERIFY_COST_US)
}
// What the gate actually takes, not only the table: at least each list's charge, and less than one milli-token above it.
const _: () = assert!(cost_milli(PaymentList::OneInput) == 1_000);
const _: () = assert!(cost_milli(PaymentList::TwoInput) * VERIFY_COST_US >= VERIFY_COST_TWO_INPUT_US * 1_000);
const _: () = assert!(cost_milli(PaymentList::TwoInput) * VERIFY_COST_US < VERIFY_COST_TWO_INPUT_US * 1_000 + VERIFY_COST_US);
/// The most CPU a node's junk-proof defence lets mempool admission take, however large the flood: half a core.
pub const MAX_ADMISSION_CPU_US_PER_SEC: u64 = 500_000;
/// Verifications a second the whole node will spend on mempool admission (all peers together).
pub const GLOBAL_REFILL_PER_SEC: u64 = 78;
/// The global bucket's size: one core-second spent at once.
pub const GLOBAL_BURST: u64 = 156;
/// An established peer's quota.
pub const PEER_REFILL_PER_SEC: u64 = 8;
pub const PEER_BURST: u64 = 32;
/// A new peer's quota, until it has delivered `GRADUATION_VALID` payments whose proofs verified.
pub const NEW_PEER_REFILL_PER_SEC: u64 = 2;
pub const NEW_PEER_BURST: u64 = 8;
pub const GRADUATION_VALID: u32 = 16;
/// A failed proof raises the sender's score by this much; `DROP_SCORE` drops it. The fourth bad proof drops the peer.
pub const FAILED_PROOF_PENALTY: u32 = 25;
/// A payment the cheap checks show to be junk (a wrong length, a fee under the floor, a city out of range): no verification was spent.
pub const MALFORMED_PENALTY: u32 = 5;
/// The score at which a peer is dropped and banned.
pub const DROP_SCORE: u32 = 100;
/// Points forgiven a minute.
pub const SCORE_DECAY_PER_MIN: u32 = 10;
/// How long a dropped peer stays banned.
pub const BAN_MS: u64 = 60 * 60 * 1000;
/// **Story 13.5 (F-4, D-216 section 5): a peer's fair share of the global bucket.** While the global bucket is below
/// `GLOBAL_CONTENDED_BELOW` tokens (somebody is likely waiting), a peer that has already taken `GLOBAL_PEER_SHARE` NET tokens
/// (taken minus refunded) inside the current one-second window is refused `OverBudget` (unscored, `Keep`), so one peer at its full
/// quota cannot drain the global bucket from the rest. Node policy, never consensus; defined here and nowhere else.
pub const GLOBAL_PEER_SHARE: u64 = 16;
/// The global bucket's contention line: half its burst.
pub const GLOBAL_CONTENDED_BELOW: u64 = GLOBAL_BURST / 2;
/// ⭐ **DW-1017 (Story 14.10, Jean J1): the global budget is SPLIT, so it is a reservation and no longer only a cap.** `GLOBAL_REFILL_PER_SEC` x
/// `VERIFY_COST_US` is still the most CPU the whole defence can ever take (half a core); what changed is who may take which half. The
/// RESERVED half (`RESERVED_REFILL_PER_SEC` = 39 a second, `RESERVED_BURST` = 78) can be drawn ONLY by a peer that has EARNED standing: it
/// delivered `GRADUATION_VALID` payments whose proofs verified (the node's own proof of real use, the same graduation the per-peer quota
/// already uses). The GENERAL half (the remaining 39 a second, burst 78) is drawn by everyone, graduated peers only after their reserved half
/// is empty. Why this is the smallest safe shape:
///  * Junk from fresh keys (an IPv4, a /64, a /48 = 65,536 keys) can only ever empty the GENERAL half. It cannot touch the reserved one, so
///    an established peer's valid, refundable payment is still admitted however many identities the flood rotates through, and no
///    per-prefix table is needed (the key here is an opaque NodeId; a prefix bucket would need the address, and a /48 attacker could
///    still use 65,536 buckets). The reservation does not depend on how identities are minted.
///  * Graduating is not free for an attacker: it needs `GRADUATION_VALID` real, fee-paying, proof-verified payments, i.e. real use (I-10, D-26).
///    A graduated key that then sends junk is dropped at its 4th bad proof and loses its standing (a banned key's record goes with it).
///  * Cost to the node does not grow: the two halves SUM to the old bucket (refill 78, burst 156), so the CPU ceiling, the burst and every
///    const assertion are unchanged. The price is paid by new peers: a crowd of NEW peers now shares 78 instead of 156 verifications in one
///    instant (`GENERAL_BURST`), 39 instead of 78 a second sustained. The JR-9 order is unchanged (spend BEFORE the proof is verified,
///    refund when valid); a local wallet is still budgeted like anyone (Story 16.14 T3(b)).
///  * The refund goes back to the half it should refill (a graduated peer's to the reserved half, overflow to the general one; a new peer's to
///    the general half), never above either burst, so a refund can never create budget.
///  * The tracked-peer table evicts never-graduated peers first, so a flood of fresh keys cannot push an established peer out of it.
/// Node policy, never consensus: no validity rule, header or wire byte is touched.
pub const RESERVED_REFILL_PER_SEC: u64 = GLOBAL_REFILL_PER_SEC / 2;
pub const RESERVED_BURST: u64 = GLOBAL_BURST / 2;
/// The general half: what everyone, including a flood of fresh identities, can take.
pub const GENERAL_REFILL_PER_SEC: u64 = GLOBAL_REFILL_PER_SEC - RESERVED_REFILL_PER_SEC;
pub const GENERAL_BURST: u64 = GLOBAL_BURST - RESERVED_BURST;
/// The general half's contention line (half of it): below it, a peer is held to `GLOBAL_PEER_SHARE`.
pub const GENERAL_CONTENDED_BELOW: u64 = GENERAL_BURST / 2;

/// ⭐ **DW-1018 (Story 14.10, Jean J2): a per-sender rate on refusals that carry no penalty** (a spent nullifier, a wrong epoch, a stale root, a city
/// not yet admitted or removed). Each costs the node a decode, the cheap checks and two state lookups, never a verification, so they were never
/// budgeted. Now each sender has a token bucket of them (`STALE_REFUSAL_BURST` at once, `STALE_REFUSAL_REFILL_PER_SEC` sustained, far above what an
/// honest relay of a reorg's stale payments needs); a refusal past it costs the sender `STALE_FLOOD_PENALTY` points, so at line rate the sender is
/// dropped within 50 excess refusals and banned. An honest peer never leaves the bucket. This bounds how long a flood lasts; it does not make the
/// 256 + 32 a second cheaper, and DW-804's measurement of the host-thread time stays owed.
pub const STALE_REFUSAL_BURST: u64 = 256;
pub const STALE_REFUSAL_REFILL_PER_SEC: u64 = 32;
pub const STALE_FLOOD_PENALTY: u32 = 2;
const _: () = assert!(STALE_FLOOD_PENALTY > 0 && DROP_SCORE / STALE_FLOOD_PENALTY >= 25, "a few excess refusals must not drop a peer");
pub const MAX_TRACKED_PEERS: usize = 1_024;
pub const MAX_BANNED: usize = 1_024;

// The default budget is one a hobbyist box cannot exceed by construction (JR-9 item 5): the global refill, at the cost of a
// verification, is at most half a core. A change to any of the numbers above that breaks this does not compile.
const _: () = assert!(GLOBAL_REFILL_PER_SEC * VERIFY_COST_US <= MAX_ADMISSION_CPU_US_PER_SEC);
const _: () = assert!(GLOBAL_BURST * VERIFY_COST_US <= 1_000_000, "the burst is at most one core-second");
// Story 14.8 (DW-802): the charge is at least twice the measured p99 (never an understatement of the cost), and above the 5.56 ms at which a spammed ceiling day stops being a 4-core load.
const _: () = assert!(VERIFY_COST_US >= 2 * MEASURED_VERIFY_P99_US && VERIFY_COST_US > 5_560);
// The two halves add up to exactly the old global bucket (the CPU ceiling is unchanged) and each is a real share (DW-1017).
const _: () = assert!(RESERVED_REFILL_PER_SEC + GENERAL_REFILL_PER_SEC == GLOBAL_REFILL_PER_SEC && RESERVED_BURST + GENERAL_BURST == GLOBAL_BURST);
const _: () = assert!(RESERVED_REFILL_PER_SEC > 0 && GENERAL_REFILL_PER_SEC > 0 && RESERVED_BURST > 0 && GENERAL_BURST > 0);
// An established peer's quota fits inside the reserved half's burst (a graduated peer is never throttled by the split alone).
const _: () = assert!(PEER_BURST <= RESERVED_BURST);
// The fair share is a real share (Story 13.5): positive, and no bigger than the bucket it divides.
const _: () = assert!(GLOBAL_PEER_SHARE > 0 && GLOBAL_PEER_SHARE <= GLOBAL_BURST && GLOBAL_CONTENDED_BELOW < GLOBAL_BURST);
// Ten established peers already fill the global budget (the global bucket, not the peers', is the ceiling).
const _: () = assert!(PEER_REFILL_PER_SEC * 10 >= GLOBAL_REFILL_PER_SEC);
// The fourth failure drops the peer: three do not, four do.
const _: () = assert!(3 * FAILED_PROOF_PENALTY < DROP_SCORE && 4 * FAILED_PROOF_PENALTY >= DROP_SCORE);

/// Where a payment came from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Origin<K> {
    /// This node's own wallet: exempt from the budget and the score (JR-9 item 4).
    Local,
    /// A peer, by whatever key the caller scores connections by (a `NodeId`'s bytes).
    Peer(K),
}

/// What the caller must do with the connection after a payment (JR-9 item 2: the cost is charged to the connection).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeerAction {
    /// Nothing: the connection is fine.
    Keep,
    /// Disconnect and ban for `ban_ms`.
    Drop { ban_ms: u64, reason: String },
}

/// A token bucket in thousandths of a verification, so a refill rate of 2 a second is exact in integers.
#[derive(Clone, Copy, Debug)]
struct Bucket {
    milli: u64,
    last_ms: u64,
}

impl Bucket {
    fn full(burst: u64, now_ms: u64) -> Self {
        Bucket { milli: burst * 1_000, last_ms: now_ms }
    }

    fn refill(&mut self, now_ms: u64, per_sec: u64, burst: u64) {
        let elapsed = now_ms.saturating_sub(self.last_ms);
        self.last_ms = self.last_ms.max(now_ms);
        // elapsed ms x tokens a second = thousandths of a token.
        self.milli = self.milli.saturating_add(elapsed.saturating_mul(per_sec)).min(burst * 1_000);
    }

    /// Story 14.8a: whether `milli` thousandths of a token are there (a list's charge).
    fn has(&self, milli: u64) -> bool {
        self.milli >= milli
    }

    fn take(&mut self, milli: u64) {
        self.milli -= milli;
    }

    /// Story 13.5: gives `milli` back, never above `burst`.
    fn give(&mut self, milli: u64, burst: u64) {
        self.milli = self.milli.saturating_add(milli).min(burst.saturating_mul(1_000));
    }
}

#[derive(Clone, Debug)]
struct PeerState {
    bucket: Bucket,
    graduated: bool,
    valid: u32,
    score: u32,
    scored_at_ms: u64,
    seen_tick: u64,
    /// Story 13.5: net global tokens taken (taken minus refunded) in the window that began at `share_window_ms`.
    share_taken: u64,
    share_window_ms: u64,
    /// DW-1018: this sender's bucket of zero-penalty refusals.
    stale: Bucket,
}

impl PeerState {
    fn new(now_ms: u64, tick: u64) -> Self {
        PeerState {
            bucket: Bucket::full(NEW_PEER_BURST, now_ms),
            graduated: false,
            valid: 0,
            score: 0,
            scored_at_ms: now_ms,
            seen_tick: tick,
            share_taken: 0,
            share_window_ms: now_ms,
            stale: Bucket::full(STALE_REFUSAL_BURST, now_ms),
        }
    }

    fn quota(&self) -> (u64, u64) {
        if self.graduated {
            (PEER_REFILL_PER_SEC, PEER_BURST)
        } else {
            (NEW_PEER_REFILL_PER_SEC, NEW_PEER_BURST)
        }
    }

    fn decay(&mut self, now_ms: u64) {
        let minutes = now_ms.saturating_sub(self.scored_at_ms) / 60_000;
        if minutes > 0 {
            let forgiven = u32::try_from(minutes.saturating_mul(u64::from(SCORE_DECAY_PER_MIN))).unwrap_or(u32::MAX);
            self.score = self.score.saturating_sub(forgiven);
            self.scored_at_ms += minutes * 60_000;
        }
    }
}

/// ⭐ **Story 16.26:** whether a refusal is a payment whose proof did not verify or did not decode (a two-input tuple's refusal counts as the one it
/// wraps). The same two reasons [`penalty_for`] charges `FAILED_PROOF_PENALTY` for, and nothing else: a stale root or a spent nullifier is not one.
pub fn is_refused_proof(reason: &RejectReason) -> bool {
    use RejectReason::*;
    match reason {
        ProofVerificationFailed | ProofDecodeRejected(_) => true,
        Tuple { reason, .. } => is_refused_proof(reason),
        _ => false,
    }
}

/// DW-1018: a refusal that is no one's proven fault and carries no penalty, but which the sender can repeat at line rate (a stale view of the chain).
fn is_stale_refusal(reason: &RejectReason) -> bool {
    use RejectReason::*;
    match reason {
        Tuple { reason, .. } => is_stale_refusal(reason),
        WrongEpoch { .. } | RootNotInWindow | NullifierAlreadySpent | CityNotYetAdmitted { .. } | CityRemoved { .. } => true,
        _ => false,
    }
}

/// The score a rejected payment costs its sender. **Only the sender's own fault is charged** (JR-9 item 2): a payment that is
/// merely stale (an old root, a spent nullifier, the other side of an epoch boundary) is not a fault of the connection that relayed
/// it; a machine fault of this node is never charged to anyone.
pub fn penalty_for(reason: &RejectReason) -> u32 {
    use RejectReason::*;
    match reason {
        ProofVerificationFailed | ProofDecodeRejected(_) => FAILED_PROOF_PENALTY,
        // Story 14.8a: a two-input tuple's refusal is charged as the refusal it wraps.
        Tuple { reason, .. } => penalty_for(reason),
        // Story 14.8a: an unordered (or equal) nullifier pair is malformed: the honest wallet sorts it.
        NullifiersNotCanonical |
        NonCanonicalField { .. } |
        FeeBelowFloor { .. } |
        CityOutOfRange { .. } |
        CityNotOnRoster { .. } => MALFORMED_PENALTY,
        // A city that is admitted a few epochs from now, or was removed at the last boundary, is a wallet that raced it, like a stale root: not the connection's fault.
        WrongEpoch { .. } | RootNotInWindow | NullifierAlreadySpent | CityNotYetAdmitted { .. } | CityRemoved { .. } => 0,
        VerifierUnavailable(_) | Internal(_) => 0,
    }
}

/// The junk-proof defence: per-peer and global verification budgets, a score per connection, and a bounded ban list.
#[derive(Debug)]
pub struct JunkProofDefence<K: Eq + std::hash::Hash + Clone> {
    /// The GENERAL half of the global budget (DW-1017): everyone draws from it.
    global: Bucket,
    /// The RESERVED half (DW-1017): only a graduated peer draws from it, so fresh-identity junk cannot empty it.
    reserved: Bucket,
    peers: HashMap<K, PeerState>,
    /// `seen_tick -> key`, to evict the least recently seen peer.
    by_tick: BTreeMap<u64, K>,
    /// DW-1017: the same, for peers that have NOT graduated; a full table evicts from here first.
    new_by_tick: BTreeMap<u64, K>,
    tick: u64,
    /// `key -> banned until (ms)`, and the order they were banned in, to evict the oldest.
    banned: HashMap<K, u64>,
    ban_order: BTreeMap<u64, K>,
    ban_tick: u64,
    /// Verifications actually spent, for the tests and for a node's metrics.
    pub verifications_spent: u64,
    /// The total of the three refusals below (Story 16.30: it is their SUM, kept for the readers that already take it).
    pub payments_dropped_without_verification: u64,
    /// ⭐ **Story 16.30 (D-823): why a payment was dropped without a verification, one counter a reason** (`junk.peer_over_quota`, `junk.node_budget`,
    /// `junk.contended_share`). READ-ONLY for a report: nothing in this defence reads them back into a decision.
    pub dropped_peer_over_quota: u64,
    pub dropped_node_budget: u64,
    pub dropped_contended_share: u64,
    /// Story 16.30: when each reason was last warned about (ms), and how many a warn already named, so a flood writes one line per [`DROP_WARN_EVERY`].
    warn_at_ms: [Option<u64>; 3],
    warned: [u64; 3],
    /// Story 13.5: tokens given back for payments whose proofs verified AND which the pool admitted.
    pub refunds: u64,
    /// ⭐ **Story 16.26: payments refused because their proof failed to verify or to decode** (the reasons [`is_refused_proof`] names), monotonic since the
    /// process started. READ-ONLY for a report (`GetAgcChainHealth`): nothing in this defence, the pool or a block reads it back.
    pub failed_proofs: u64,
}

impl<K: Eq + std::hash::Hash + Clone> Default for JunkProofDefence<K> {
    fn default() -> Self {
        Self::new(0)
    }
}

impl<K: Eq + std::hash::Hash + Clone> JunkProofDefence<K> {
    pub fn new(now_ms: u64) -> Self {
        JunkProofDefence {
            global: Bucket::full(GENERAL_BURST, now_ms),
            reserved: Bucket::full(RESERVED_BURST, now_ms),
            peers: HashMap::new(),
            by_tick: BTreeMap::new(),
            new_by_tick: BTreeMap::new(),
            tick: 0,
            banned: HashMap::new(),
            ban_order: BTreeMap::new(),
            ban_tick: 0,
            verifications_spent: 0,
            payments_dropped_without_verification: 0,
            dropped_peer_over_quota: 0,
            dropped_node_budget: 0,
            dropped_contended_share: 0,
            warn_at_ms: [None; 3],
            warned: [0; 3],
            refunds: 0,
            failed_proofs: 0,
        }
    }

    /// `true` if `peer` is banned at `now_ms`. A banned peer's payments are refused with no work at all.
    pub fn is_banned(&mut self, peer: &K, now_ms: u64) -> bool {
        match self.banned.get(peer) {
            Some(until) if *until > now_ms => true,
            Some(_) => {
                self.banned.remove(peer);
                false
            },
            None => false,
        }
    }

    /// **Story 12.4:** how long `peer`'s ban has left at `now_ms`, or `None` if it is not banned (an ended ban is forgotten, as `is_banned` does).
    pub fn ban_remaining_ms(&mut self, peer: &K, now_ms: u64) -> Option<u64> {
        match self.banned.get(peer).copied() {
            Some(until) if until > now_ms => Some(until - now_ms),
            Some(_) => {
                self.banned.remove(peer);
                None
            },
            None => None,
        }
    }

    /// How many peers are tracked, and how many are banned (both bounded).
    pub fn tracked_peers(&self) -> usize {
        self.peers.len()
    }

    pub fn banned_peers(&self) -> usize {
        self.banned.len()
    }

    /// A peer's current score (0 for one never seen).
    pub fn score_of(&self, peer: &K) -> u32 {
        self.peers.get(peer).map_or(0, |p| p.score)
    }

    /// Whole tokens left in the reserved half (for the tests and a node's metrics).
    pub fn reserved_tokens(&self) -> u64 {
        self.reserved.milli / 1_000
    }

    pub fn is_graduated(&self, peer: &K) -> bool {
        self.peers.get(peer).is_some_and(|p| p.graduated)
    }

    fn touch(&mut self, peer: &K, now_ms: u64) -> &mut PeerState {
        self.tick += 1;
        let tick = self.tick;
        if let Some(existing) = self.peers.get_mut(peer) {
            self.by_tick.remove(&existing.seen_tick);
            self.new_by_tick.remove(&existing.seen_tick);
            existing.seen_tick = tick;
        } else {
            while self.peers.len() >= MAX_TRACKED_PEERS {
                // Fresh (never-graduated) peers go first; an established peer is evicted only when no fresh one is tracked.
                let oldest = match self.new_by_tick.keys().next().or_else(|| self.by_tick.keys().next()) {
                    Some(&t) => t,
                    None => break,
                };
                self.new_by_tick.remove(&oldest);
                if let Some(evicted) = self.by_tick.remove(&oldest) {
                    self.peers.remove(&evicted);
                }
            }
            self.peers.insert(peer.clone(), PeerState::new(now_ms, tick));
        }
        self.by_tick.insert(tick, peer.clone());
        if !self.peers.get(peer).is_some_and(|p| p.graduated) {
            self.new_by_tick.insert(tick, peer.clone());
        }
        self.peers.get_mut(peer).expect("just inserted or found")
    }

    /// The gate `PaymentValidator::validate_gated` calls once the cheap checks have passed: may this sender spend one verification
    /// now? Charges the peer's bucket **and** the global one, or neither. A refusal over quota is NOT scored (Story 12.13: spending
    /// your quota is not a fault) and returns `Keep`; it costs this node a map lookup and no verification.
    pub fn admit_verification(&mut self, peer: &K, now_ms: u64) -> Result<(), PeerAction> {
        self.admit_verification_for(peer, PaymentList::OneInput, now_ms)
    }

    /// ⭐ **Story 14.8a: [`Self::admit_verification`] for a verification of `list`**, charging that list's cost (`verify_cost_us`) to the peer's bucket
    /// and the global one, never a flat count (D-222 section 4).
    pub fn admit_verification_for(&mut self, peer: &K, list: PaymentList, now_ms: u64) -> Result<(), PeerAction> {
        let cost = cost_milli(list);
        self.global.refill(now_ms, GENERAL_REFILL_PER_SEC, GENERAL_BURST);
        self.reserved.refill(now_ms, RESERVED_REFILL_PER_SEC, RESERVED_BURST);
        let (general_milli, reserved_milli) = (self.global.milli, self.reserved.milli);
        let state = self.touch(peer, now_ms);
        let graduated = state.graduated;
        // DW-1017: a graduated peer may draw the reserved half first, then the general one; everyone else, the general half alone.
        let from_reserved = graduated && reserved_milli >= cost;
        let global_has = from_reserved || general_milli >= cost;
        // Story 13.5's fair share applies to the half the peer draws from: a graduated peer is held to `GLOBAL_PEER_SHARE` only when the RESERVED half
        // is running low (other established peers may be waiting), anyone else only when the GENERAL half is.
        let contended = if graduated { reserved_milli } else { general_milli } < GENERAL_CONTENDED_BELOW * 1_000;
        let (rate, burst) = state.quota();
        state.bucket.refill(now_ms, rate, burst);
        state.decay(now_ms);
        if !state.bucket.has(cost) {
            // Over its quota: refused unverified, not scored, not a ban (Story 12.13, D-216). Only bad proofs and malformed wire score.
            self.drop_without_verification(JunkDrop::PeerOverQuota, now_ms);
            return Err(PeerAction::Keep);
        }
        if !global_has {
            // The node's own budget is spent: not this peer's fault, so it is not scored.
            self.drop_without_verification(JunkDrop::NodeBudget, now_ms);
            return Err(PeerAction::Keep);
        }
        if now_ms.saturating_sub(state.share_window_ms) >= 1_000 {
            state.share_window_ms = now_ms;
            state.share_taken = 0;
        }
        if contended && state.share_taken >= GLOBAL_PEER_SHARE {
            // Story 13.5: this peer has had its fair share of a contended global bucket this second: not scored, not a ban.
            self.drop_without_verification(JunkDrop::ContendedShare, now_ms);
            return Err(PeerAction::Keep);
        }
        state.share_taken += 1;
        state.bucket.take(cost);
        if from_reserved {
            self.reserved.take(cost);
        } else {
            self.global.take(cost);
        }
        self.verifications_spent += 1;
        Ok(())
    }

    /// ⭐ **Story 16.30 (D-823): the ONE place a payment dropped without a verification is counted.** Its reason's counter and the total move by one, and a warn
    /// names the reason, at most one per reason per [`DROP_WARN_EVERY`] (it carries how many since the last). Report-only: no decision reads a counter.
    fn drop_without_verification(&mut self, why: JunkDrop, now_ms: u64) {
        self.payments_dropped_without_verification += 1;
        let (i, total) = match why {
            JunkDrop::PeerOverQuota => {
                self.dropped_peer_over_quota += 1;
                (0, self.dropped_peer_over_quota)
            },
            JunkDrop::NodeBudget => {
                self.dropped_node_budget += 1;
                (1, self.dropped_node_budget)
            },
            JunkDrop::ContendedShare => {
                self.dropped_contended_share += 1;
                (2, self.dropped_contended_share)
            },
        };
        let due = self.warn_at_ms[i].map_or(true, |at| now_ms.saturating_sub(at) >= DROP_WARN_EVERY.as_millis() as u64);
        if due {
            warn!(target: "agc::junk", "{}: {} payment(s) refused without a verification since the last warning (cumulative {total})", why.name(), total - self.warned[i]);
            self.warn_at_ms[i] = Some(now_ms);
            self.warned[i] = total;
        }
    }

    /// **Story 13.5 (F-4): gives back the token `admit_verification` took, for a payment whose proof VERIFIED and which the pool ADMITTED.**
    /// The caller (`AgcMempool::submit_from`) calls it only after `pool.insert` succeeded, so a failed proof, a refusal or a drop keeps
    /// its charge: junk stays capped at `GLOBAL_REFILL_PER_SEC` x `VERIFY_COST_US` by construction. The global bucket never rises above
    /// `GLOBAL_BURST` and the peer's never above its quota's burst. A peer evicted from the table meanwhile gets nothing back (it returns
    /// as a new peer); the global bucket is refunded regardless.
    pub fn refund_verification(&mut self, peer: &K, now_ms: u64) {
        self.refund_verification_for(peer, PaymentList::OneInput, now_ms)
    }

    /// Story 14.8a: [`Self::refund_verification`] of a verification of `list` (gives back exactly what `admit_verification_for` charged it).
    pub fn refund_verification_for(&mut self, peer: &K, list: PaymentList, now_ms: u64) {
        let cost = cost_milli(list);
        self.global.refill(now_ms, GENERAL_REFILL_PER_SEC, GENERAL_BURST);
        self.reserved.refill(now_ms, RESERVED_REFILL_PER_SEC, RESERVED_BURST);
        // DW-1017: a graduated peer's token goes back to the reserved half (the overflow to the general one); anyone else's to the general half.
        if self.peers.get(peer).is_some_and(|p| p.graduated) {
            let room = (RESERVED_BURST * 1_000).saturating_sub(self.reserved.milli);
            let to_reserved = cost.min(room);
            self.reserved.give(to_reserved, RESERVED_BURST);
            self.global.give(cost - to_reserved, GENERAL_BURST);
        } else {
            self.global.give(cost, GENERAL_BURST);
        }
        if let Some(state) = self.peers.get_mut(peer) {
            let (rate, burst) = state.quota();
            state.bucket.refill(now_ms, rate, burst);
            state.bucket.give(cost, burst);
            state.share_taken = state.share_taken.saturating_sub(1);
        }
        self.refunds += 1;
    }

    /// Charges a payment's outcome to its sender. `Ok` counts toward graduating the peer to the established quota; an `Err` is
    /// charged by [`penalty_for`]. Returns what to do with the connection.
    pub fn record(&mut self, peer: &K, outcome: Result<(), &RejectReason>, now_ms: u64) -> PeerAction {
        // Story 16.26: a report-only count, taken before the peer's state is borrowed; nothing below reads it.
        if matches!(outcome, Err(reason) if is_refused_proof(reason)) {
            self.failed_proofs = self.failed_proofs.saturating_add(1);
        }
        let state = self.touch(peer, now_ms);
        state.decay(now_ms);
        match outcome {
            Ok(()) => {
                state.valid = state.valid.saturating_add(1);
                if !state.graduated && state.valid >= GRADUATION_VALID {
                    state.graduated = true;
                    let (_, burst) = state.quota();
                    state.bucket = Bucket::full(burst, now_ms);
                    let seen = state.seen_tick;
                    self.new_by_tick.remove(&seen);
                }
                PeerAction::Keep
            },
            Err(reason) => {
                let mut penalty = penalty_for(reason);
                if penalty == 0 {
                    // DW-1018: a stale refusal is free up to the sender's rate, and costs `STALE_FLOOD_PENALTY` past it.
                    if !is_stale_refusal(reason) {
                        return PeerAction::Keep;
                    }
                    state.stale.refill(now_ms, STALE_REFUSAL_REFILL_PER_SEC, STALE_REFUSAL_BURST);
                    if state.stale.has(1_000) {
                        state.stale.take(1_000);
                        return PeerAction::Keep;
                    }
                    penalty = STALE_FLOOD_PENALTY;
                }
                state.score = state.score.saturating_add(penalty);
                self.action_for(peer, now_ms, &format!("{reason:?}"))
            },
        }
    }

    fn action_for(&mut self, peer: &K, now_ms: u64, why: &str) -> PeerAction {
        let score = self.peers.get(peer).map_or(0, |p| p.score);
        if score < DROP_SCORE {
            return PeerAction::Keep;
        }
        // Drop and ban. The peer's record goes with it (a banned peer that returns after the ban is a new peer).
        if let Some(gone) = self.peers.remove(peer) {
            self.by_tick.remove(&gone.seen_tick);
            self.new_by_tick.remove(&gone.seen_tick);
        }
        self.ban(peer.clone(), now_ms + BAN_MS);
        PeerAction::Drop { ban_ms: BAN_MS, reason: format!("score {score} reached {DROP_SCORE}: {why}") }
    }

    fn ban(&mut self, peer: K, until_ms: u64) {
        while self.banned.len() >= MAX_BANNED {
            let Some((&oldest, _)) = self.ban_order.iter().next() else { break };
            if let Some(evicted) = self.ban_order.remove(&oldest) {
                self.banned.remove(&evicted);
            }
        }
        self.ban_tick += 1;
        self.ban_order.insert(self.ban_tick, peer.clone());
        self.banned.insert(peer, until_ms);
    }
}

#[cfg(test)]
mod tests {
    //! DW-1017 / DW-1018 (Story 14.10, Jean's `j1_*` and `j2_*`, ported from his simulation of this very file). A simulated clock; no sleeps.
    use super::*;

    type D = JunkProofDefence<u64>;

    fn graduate(d: &mut D, peer: u64, now: u64) {
        for _ in 0..GRADUATION_VALID {
            d.admit_verification(&peer, now).expect("within a new peer's burst");
            d.record(&peer, Ok(()), now);
            d.refund_verification(&peer, now);
        }
        assert!(d.is_graduated(&peer));
    }

    /// One graduated honest peer relays `honest_rate` valid payments a second (each refunded) while `sybils` fresh connections send junk at line
    /// rate and rotate to a new identity at each ban. Returns (honest admitted, honest offered, junk verifications).
    fn run(sybils: u64, honest_rate: u64, secs: u64) -> (u64, u64, u64) {
        let mut d = D::new(0);
        let honest = 1u64;
        graduate(&mut d, honest, 0);
        let start = 100_000u64;
        let mut next_id = 1_000u64;
        let mut live: Vec<u64> = (0..sybils)
            .map(|_| {
                next_id += 1;
                next_id
            })
            .collect();
        let (mut ok, mut offered, mut junk) = (0u64, 0u64, 0u64);
        for t in 0..secs * 1_000 {
            let now = start + t;
            for s in live.iter_mut() {
                if d.admit_verification(s, now).is_ok() {
                    junk += 1;
                    if matches!(d.record(s, Err(&RejectReason::ProofVerificationFailed), now), PeerAction::Drop { .. }) {
                        next_id += 1;
                        *s = next_id;
                    }
                }
            }
            for _ in (t * honest_rate) / 1_000..((t + 1) * honest_rate) / 1_000 {
                offered += 1;
                if d.admit_verification(&honest, now).is_ok() {
                    d.record(&honest, Ok(()), now);
                    d.refund_verification(&honest, now);
                    ok += 1;
                }
            }
        }
        (ok, offered, junk)
    }

    #[test]
    fn baseline_no_attacker_an_honest_peer_is_never_refused() {
        let (ok, off, _) = run(0, 40, 30);
        assert_eq!(ok, off);
    }

    /// F-14.10-J1 (DW-1017): junk from up to 120 fresh identities, rotated at every ban, no longer starves an established peer's valid payments.
    #[test]
    fn j1_junk_from_fresh_identities_cannot_starve_an_established_peer() {
        for sybils in [1u64, 8, 40, 120] {
            let (ok, off, junk) = run(sybils, 40, 30);
            assert_eq!(ok, off, "{sybils} sybils: honest admitted {ok} of {off}");
            // The cap still holds: junk never takes more than the whole budget would.
            assert!(junk <= GLOBAL_REFILL_PER_SEC * 30 + GLOBAL_BURST, "{sybils} sybils: {junk} junk verifications");
        }
    }

    /// The reservation itself: fresh keys empty the GENERAL half and not one token more, and a graduated peer still gets through.
    #[test]
    fn j1_fresh_keys_can_take_only_the_general_half() {
        let mut d = D::new(0);
        graduate(&mut d, 1, 0);
        let got = (100..100 + 10_000u64).filter(|k| d.admit_verification(k, 0).is_ok()).count() as u64;
        assert_eq!(got, GENERAL_BURST, "10,000 fresh identities at one instant take only the general half");
        // Held only to the fair share of a reserved half it is the sole user of: at least that many, in one instant.
        for i in 0..GLOBAL_PEER_SHARE {
            assert!(d.admit_verification(&1, 0).is_ok(), "established peer's admission {i} is still served");
        }
        assert!(d.reserved.milli <= RESERVED_BURST * 1_000);
    }

    /// A refund never creates budget: refunding more than was taken leaves both halves at or under their bursts.
    #[test]
    fn j1_refunds_never_lift_either_half_above_its_burst() {
        let mut d = D::new(0);
        graduate(&mut d, 1, 0);
        for _ in 0..1_000 {
            d.refund_verification(&1, 0);
            d.refund_verification(&2, 0);
        }
        assert!(d.reserved.milli <= RESERVED_BURST * 1_000 && d.global.milli <= GENERAL_BURST * 1_000);
    }

    /// The tracked-peer table is bounded and a flood of fresh keys evicts fresh keys, never an established peer.
    #[test]
    fn j1_a_flood_of_fresh_keys_never_evicts_an_established_peer() {
        let mut d = D::new(0);
        graduate(&mut d, 1, 0);
        for k in 10..10 + 4 * MAX_TRACKED_PEERS as u64 {
            d.admit_verification(&k, 1).ok();
        }
        assert!(d.tracked_peers() <= MAX_TRACKED_PEERS);
        assert!(d.is_graduated(&1), "the established peer is still tracked, still on its quota");
    }

    /// F-14.10-J2 (DW-1018): a flood of zero-penalty refusals from one sender ends in a drop; an honest burst of stale payments does not.
    #[test]
    fn j2_a_flood_of_zero_penalty_refusals_is_dropped() {
        let mut d = D::new(0);
        let mut dropped_at = None;
        for i in 0..1_000_000u64 {
            let r = [RejectReason::NullifierAlreadySpent, RejectReason::RootNotInWindow, RejectReason::WrongEpoch { claimed: 1, expected: 2 }][(i % 3) as usize].clone();
            if matches!(d.record(&7, Err(&r), i), PeerAction::Drop { .. }) {
                dropped_at = Some(i);
                break;
            }
        }
        let i = dropped_at.expect("1,000,000 stale refusals from one sender must end in a drop");
        assert!(i < STALE_REFUSAL_BURST + 100, "dropped after {i} refusals, a bounded few past the burst");
        assert!(d.is_banned(&7, i));
    }

    #[test]
    fn j2_an_honest_peer_relaying_stale_payments_within_the_rate_is_never_scored() {
        let mut d = D::new(0);
        // A reorg's worth at once (the whole burst), then the sustained rate for a minute.
        for _ in 0..STALE_REFUSAL_BURST {
            assert_eq!(d.record(&7, Err(&RejectReason::NullifierAlreadySpent), 0), PeerAction::Keep);
        }
        for s in 1..=60u64 {
            for _ in 0..STALE_REFUSAL_REFILL_PER_SEC {
                assert_eq!(d.record(&7, Err(&RejectReason::RootNotInWindow), s * 1_000), PeerAction::Keep);
            }
        }
        assert_eq!(d.score_of(&7), 0);
        // And a machine fault is never charged.
        for i in 0..10_000u64 {
            assert_eq!(d.record(&8, Err(&RejectReason::Internal("x".into())), i), PeerAction::Keep);
        }
        assert_eq!(d.score_of(&8), 0);
    }

    // ---- Story 16.36 (D-823): B1 and B1b, each with its honest control in the same function ----------------------------------------------------

    /// B1. Bound (derived): the reserved half refills at least as fast as a graduated peer's own quota (`RESERVED_REFILL_PER_SEC >= PEER_REFILL_PER_SEC`),
    /// and fresh identities can draw only the general half, so a graduated peer offering at `PEER_REFILL_PER_SEC` is admitted AT ITS OFFER (zero wait).
    /// The no-attacker control is the first leg; the attacker rotates identities at every ban (`run`).
    #[test]
    fn story_16_36_b1_fresh_identity_junk_never_costs_an_established_peer_an_admission() {
        const _: () = assert!(RESERVED_REFILL_PER_SEC >= PEER_REFILL_PER_SEC);
        let (ok, off, junk) = run(0, PEER_REFILL_PER_SEC, 30);
        assert_eq!((ok, off, junk), (off, off, 0), "control: with no attacker every honest offer is admitted");
        for sybils in [1u64, 8, 40, 120] {
            let (ok, off, junk) = run(sybils, PEER_REFILL_PER_SEC, 30);
            assert_eq!(ok, off, "{sybils} fresh identities at line rate: the graduated peer was admitted {ok} of {off} offers");
            assert!(junk <= GENERAL_REFILL_PER_SEC * 30 + GENERAL_BURST, "{sybils} sybils took {junk}: more than the general half");
        }
    }

    /// B1, the accepted limit: a NEW honest peer (one that has not yet graduated) draws the general half the flood is draining. Offering at its own quota,
    /// `NEW_PEER_REFILL_PER_SEC`, it needs `GRADUATION_VALID` admitted payments to graduate. The measured floor is printed: with no flood the time it
    /// takes; under a saturating flood none are admitted while it lasts, and graduation resumes within the control's time after the flood ends. The price
    /// of the reserved split (DW-1017): the reserve belongs to peers that have proved themselves.
    #[test]
    fn story_16_36_b1_a_new_honest_peer_graduates_only_when_the_flood_leaves_the_general_half_room() {
        // Returns (milliseconds from `from` until the new peer is graduated or None within `secs`, junk verifications, honest admissions).
        fn newcomer(sybils: u64, flood_secs: u64, secs: u64) -> (Option<u64>, u64, bool, u64) {
            let mut d = D::new(0);
            let (honest, start) = (1u64, 100_000u64);
            let mut next_id = 1_000 + sybils;
            let mut live: Vec<u64> = (0..sybils).map(|i| 1_000 + i).collect();
            let (mut junk, mut graduated_at, mut admitted_in_flood) = (0u64, None, 0u64);
            let step = (1_000 / NEW_PEER_REFILL_PER_SEC).max(1);
            for t in 0..secs * 1_000 {
                let now = start + t;
                if t < flood_secs * 1_000 {
                    for s in live.iter_mut() {
                        if d.admit_verification(s, now).is_ok() {
                            junk += 1;
                            if matches!(d.record(s, Err(&RejectReason::ProofVerificationFailed), now), PeerAction::Drop { .. }) {
                                next_id += 1;
                                *s = next_id;
                            }
                        }
                    }
                }
                if t % step == 0 && d.admit_verification(&honest, now).is_ok() {
                    if t < flood_secs * 1_000 {
                        admitted_in_flood += 1;
                    }
                    d.record(&honest, Ok(()), now);
                    d.refund_verification(&honest, now);
                    if graduated_at.is_none() && d.is_graduated(&honest) {
                        graduated_at = Some(t);
                    }
                }
            }
            (graduated_at, junk, d.is_banned(&honest, start + secs * 1_000), admitted_in_flood)
        }
        let control_ms = newcomer(0, 0, 60).0.expect("control: with no flood a new peer graduates");
        let bound_ms = (GRADUATION_VALID as u64 + 1) * 1_000 / NEW_PEER_REFILL_PER_SEC;
        assert!(control_ms <= bound_ms, "control: graduated after {control_ms} ms, the bound is {bound_ms} ms");
        let (under, junk, banned, admitted) = newcomer(120, 60, 60);
        println!("16.36 B1: new peer graduates after {control_ms} ms with no flood; under a saturating flood (120 identities, {junk} junk verifications) {under:?}");
        assert!(junk > 0);
        assert_eq!((under, admitted, banned), (None, 0, false), "under a saturating flood the new peer is never admitted and never banned");
        // The flood ends after 20 s: the new peer graduates within the control's bound of that moment.
        let (after, ..) = newcomer(120, 20, 60);
        let after = after.expect("once the flood ends the new peer graduates");
        assert!(after <= 20_000 + bound_ms, "graduated at {after} ms, the bound is {} ms", 20_000 + bound_ms);
    }

    /// B1b (DW-1018). Bound: an honest peer relaying stale payments at or under `STALE_REFUSAL_REFILL_PER_SEC` (after a reorg's burst of
    /// `STALE_REFUSAL_BURST`) is never scored, while a sender over the rate is dropped within a bounded few refusals past the burst. Control and attacker
    /// are two senders on one defence.
    #[test]
    fn story_16_36_b1b_a_stale_flood_is_dropped_and_an_honest_relayer_beside_it_is_never_scored() {
        let mut d = D::new(0);
        let (honest, flooder) = (7u64, 8u64);
        let mut flooder_dropped_at = None;
        for s in 0..120u64 {
            for k in 0..STALE_REFUSAL_REFILL_PER_SEC {
                let now = s * 1_000 + k * (1_000 / STALE_REFUSAL_REFILL_PER_SEC).max(1);
                // the flooder offers 100 times the honest rate, the honest peer exactly its rate
                if flooder_dropped_at.is_none() {
                    for _ in 0..100 {
                        if matches!(d.record(&flooder, Err(&RejectReason::NullifierAlreadySpent), now), PeerAction::Drop { .. }) {
                            flooder_dropped_at = Some(s);
                            break;
                        }
                    }
                }
                assert_eq!(d.record(&honest, Err(&RejectReason::RootNotInWindow), now), PeerAction::Keep, "honest refusal {k} of second {s}");
            }
        }
        assert!(flooder_dropped_at.is_some_and(|s| s <= 2 + STALE_REFUSAL_BURST / STALE_REFUSAL_REFILL_PER_SEC), "{flooder_dropped_at:?}");
        assert_eq!(d.score_of(&honest), 0);
    }

    // ---- Story 16.30 (D-823): one counter a reason, each driven down its own path, and the total is their sum -----------------------------------------

    fn reasons(d: &D) -> [u64; 3] {
        [d.dropped_peer_over_quota, d.dropped_node_budget, d.dropped_contended_share]
    }

    fn sum_holds(d: &D) {
        assert_eq!(d.payments_dropped_without_verification, reasons(d).iter().sum::<u64>(), "the total is the sum of the reasons");
    }

    /// `junk.peer_over_quota`: one fresh peer spends its burst (`NEW_PEER_BURST`); the next payment is refused, and only that reason moves.
    #[test]
    fn story_16_30_junk_peer_over_quota_counts() {
        let mut d = D::new(0);
        for _ in 0..NEW_PEER_BURST {
            d.admit_verification(&1, 0).expect("within a new peer's burst");
        }
        assert_eq!(reasons(&d), [0, 0, 0]);
        assert!(d.admit_verification(&1, 0).is_err());
        assert_eq!(reasons(&d), [1, 0, 0]);
        sum_holds(&d);
    }

    /// `junk.node_budget`: fresh identities empty the general half (`GENERAL_BURST`); a further fresh identity is refused for the node's budget.
    #[test]
    fn story_16_30_junk_node_budget_counts() {
        let mut d = D::new(0);
        let got = (100..100 + 10_000u64).filter(|k| d.admit_verification(k, 0).is_ok()).count() as u64;
        assert_eq!(got, GENERAL_BURST);
        // Every refusal past the half is the node's budget (each identity's own bucket was full), and nothing else moved.
        assert_eq!(d.dropped_node_budget, 10_000 - GENERAL_BURST);
        assert_eq!((d.dropped_peer_over_quota, d.dropped_contended_share), (0, 0));
        sum_holds(&d);
    }

    /// `junk.contended_share`: a graduated peer draws the reserved half below its contention line, and then is held to `GLOBAL_PEER_SHARE` a second.
    #[test]
    fn story_16_30_junk_contended_share_counts() {
        let mut d = D::new(0);
        graduate(&mut d, 1, 0);
        graduate(&mut d, 2, 0);
        // The first peer takes a big part of the reserved half (its own burst), so the half is below the contention line for the second.
        while d.admit_verification(&1, 0).is_ok() {}
        let before = reasons(&d);
        let mut served = 0;
        while d.admit_verification(&2, 0).is_ok() {
            served += 1;
        }
        assert_eq!(served, GLOBAL_PEER_SHARE, "the second peer is held to its fair share of a contended half");
        let after = reasons(&d);
        assert_eq!(after[2] - before[2], 1, "exactly one contended-share refusal");
        sum_holds(&d);
    }

    /// A drop is warned about at most once per reason per `DROP_WARN_EVERY`, and the counter still counts every one.
    #[test]
    fn story_16_30_junk_warns_are_rate_limited_but_every_drop_is_counted() {
        let mut d = D::new(0);
        let every = DROP_WARN_EVERY.as_millis() as u64;
        d.drop_without_verification(JunkDrop::NodeBudget, 1_000);
        d.drop_without_verification(JunkDrop::NodeBudget, 1_000 + every - 1);
        assert_eq!((d.dropped_node_budget, d.warned[1]), (2, 1), "two counted, one warned about");
        d.drop_without_verification(JunkDrop::NodeBudget, 1_000 + every);
        assert_eq!((d.dropped_node_budget, d.warned[1]), (3, 3), "the next warn names the ones since");
        assert_eq!(d.warned[0], 0, "another reason has its own limiter");
    }

    /// Nothing in this file's decision code reads a drop counter back: the only lines that mention one are the increment, the sum and the report.
    #[test]
    fn story_16_30_no_decision_reads_a_drop_counter() {
        let src = include_str!("junk_defence.rs");
        let code = &src[..src.find("#[cfg(test)]").expect("tests follow")];
        for name in ["dropped_peer_over_quota", "dropped_node_budget", "dropped_contended_share"] {
            for (n, line) in code.lines().enumerate() {
                let t = line.trim_start();
                if t.starts_with("//") || !line.contains(name) {
                    continue;
                }
                let ok = line.contains("+= 1") || line.contains(&format!("{name}: 0")) || line.contains(&format!("pub {name}:")) || line.contains(&format!("self.{name})"));
                assert!(ok, "junk_defence.rs:{}: {name} is read: {line}", n + 1);
            }
        }
    }
}

/// ⭐ **Story 16.34 (D-823, T2): a seeded property fuzzer for the defence's liveness property (DW-1017).** Events: honest established peers offering valid
/// payments inside their own quota, junk from fresh keys at a random line rate (failed proofs, stale refusals, malformed wire, returning keys), on a
/// simulated clock. ORACLE: an established (graduated) peer inside its own quota is never refused, never banned, and never scored while that junk arrives.
/// A short run is in the ordinary suite; the long run is `#[ignore]` and belongs to the night tier (`AGC_PROP_SEED`, `AGC_PROP_CASES` from the environment).
/// A failing seed is printed with the tail of its event sequence; commit it as a regression case with its fix. On DW-1017's pre-fix defence (one global
/// bucket, no reservation) the short run fails by name. `[CANDIDATE]`: a clean run is evidence about the sequences tried, not proof (I-9).
#[cfg(test)]
mod property_fuzz {
    use super::*;

    type D = JunkProofDefence<u64>;

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Self {
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03 | 1)
        }

        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
    }

    fn env_u64(name: &str, default: u64) -> u64 {
        std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
    }

    /// One case. `Err` names the violated property, the seed and the last events.
    fn case(seed: u64) -> Result<(), String> {
        let mut r = Rng::new(seed);
        let mut d = D::new(0);
        let honest_n = 1 + r.below(3);
        for h in 1..=honest_n {
            for _ in 0..GRADUATION_VALID {
                d.admit_verification(&h, 0).map_err(|_| format!("seed {seed}: setup refused"))?;
                d.record(&h, Ok(()), 0);
                d.refund_verification(&h, 0);
            }
            assert!(d.is_graduated(&h));
        }
        let secs = 5 + r.below(26);
        let junk_per_ms = r.below(60);
        let start = 100_000u64;
        let mut next_id = 10_000u64;
        let mut recent: Vec<u64> = Vec::new();
        let mut events: std::collections::VecDeque<String> = std::collections::VecDeque::new();
        let mut note = |e: String| {
            if events.len() >= 40 {
                events.pop_front();
            }
            events.push_back(e);
        };
        // (done_at, peer, list) of honest verifications still running; (next offer allowed at) per honest peer.
        let mut running: Vec<(u64, u64, PaymentList)> = Vec::new();
        let mut next_ok = vec![start; honest_n as usize + 1];
        for t in 0..secs * 1_000 {
            let now = start + t;
            running.retain(|&(done, p, list)| {
                if done <= now {
                    d.record(&p, Ok(()), now);
                    d.refund_verification_for(&p, list, now);
                    false
                } else {
                    true
                }
            });
            for _ in 0..r.below(junk_per_ms + 1) {
                let kind = r.below(10);
                let key = if kind == 6 && !recent.is_empty() {
                    recent[r.below(recent.len() as u64) as usize]
                } else {
                    next_id += 1;
                    if recent.len() < 256 {
                        recent.push(next_id);
                    }
                    next_id
                };
                match kind {
                    7 => {
                        note(format!("{now} stale refusal from {key}"));
                        d.record(&key, Err(&RejectReason::RootNotInWindow), now);
                    },
                    8 => {
                        note(format!("{now} malformed from {key}"));
                        d.record(&key, Err(&RejectReason::NonCanonicalField { field: "root" }), now);
                    },
                    _ => {
                        let list = if r.below(4) == 0 { PaymentList::TwoInput } else { PaymentList::OneInput };
                        if d.is_banned(&key, now) {
                            continue;
                        }
                        if d.admit_verification_for(&key, list, now).is_ok() {
                            note(format!("{now} junk proof from {key} admitted ({list:?})"));
                            d.record(&key, Err(&RejectReason::ProofVerificationFailed), now);
                        } else {
                            note(format!("{now} junk from {key} refused"));
                        }
                    },
                }
            }
            for h in 1..=honest_n {
                if now < next_ok[h as usize] || r.below(40) != 0 && now > next_ok[h as usize] + 400 {
                    continue;
                }
                if r.below(100) < 30 {
                    // inside its own quota: one offer at most every ceil(charge / refill) ms, and it finishes (record + refund) within 3 ms.
                    let list = if r.below(3) == 0 { PaymentList::TwoInput } else { PaymentList::OneInput };
                    let gap = (cost_milli(list) * 1_000).div_ceil(PEER_REFILL_PER_SEC * 1_000);
                    next_ok[h as usize] = now + gap;
                    note(format!("{now} honest {h} offers ({list:?})"));
                    if let Err(a) = d.admit_verification_for(&h, list, now) {
                        let tail: Vec<String> = events.iter().cloned().collect();
                        return Err(format!(
                            "seed {seed}: the established peer {h} (inside its own quota) was refused ({a:?}) at +{t} ms with {junk_per_ms} junk events/ms: DW-1017's property is broken.\n  last events:\n    {}",
                            tail.join("\n    ")
                        ));
                    }
                    running.push((now + 1 + r.below(3), h, list));
                }
            }
            for h in 1..=honest_n {
                if d.is_banned(&h, now) || d.score_of(&h) != 0 || !d.is_graduated(&h) {
                    return Err(format!("seed {seed}: honest peer {h} lost standing at +{t} ms (banned {}, score {}, graduated {})", d.is_banned(&h, now), d.score_of(&h), d.is_graduated(&h)));
                }
            }
        }
        Ok(())
    }

    fn run_cases(default_cases: u64, default_seed: u64) {
        let (cases, seed0) = (env_u64("AGC_PROP_CASES", default_cases), env_u64("AGC_PROP_SEED", default_seed));
        let failures: Vec<String> = (0..cases).filter_map(|i| case(seed0.wrapping_add(i)).err()).collect();
        assert!(failures.is_empty(), "{} of {cases} cases failed (first seed shown; re-run with AGC_PROP_SEED=<seed> AGC_PROP_CASES=1):\n{}", failures.len(), failures[0]);
        println!("junk property fuzzer: {cases} cases from seed {seed0}: an established peer inside its quota was never refused");
    }

    /// The short run (the ordinary suite): 24 seeds.
    #[test]
    fn property_fuzz_an_established_peer_is_never_refused_while_fresh_key_junk_arrives() {
        run_cases(24, 1);
    }

    /// The night tier's long run: `AGC_PROP_CASES` (default 3,000) cases from `AGC_PROP_SEED`.
    #[test]
    #[ignore = "Story 16.34: the night tier's long run (the maintainers' local CI runner (not published))"]
    fn long_property_fuzz_an_established_peer_is_never_refused_while_fresh_key_junk_arrives() {
        run_cases(3_000, 1_000_000);
    }
}
