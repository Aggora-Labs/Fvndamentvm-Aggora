// Copyright 2026. The AggoraCoin Project
//
// Story 2.6b: the tests of `AgcChainState`. Every name starts `agc_state_`, so `cargo test -p tari_core agc_state`
// selects exactly these.
//
// Two kinds of payment check drive the state:
//
// - `ModelCheck`: a test double for the *payment* check only (`PaymentCheck`). It looks up the root window and the
//   nullifier set the way the real validator's N-1 and N-4 do and otherwise accepts, so the state machine (maturity,
//   reorg, crash, determinism, the byte cap, the coinbase) is exercised block after block without a proof per payment.
//   It decides nothing the state decides: duplicates, `body_root`, `note_root`, the cap and the coinbase are the
//   state's, and are checked with it.
// - the `PaymentValidator` with its TEST-ONLY stand-in verification step (Story 14.8: `PaymentValidator::standin()`, compiled into no non-test build),
//   in the tests that need a payment to pass verification: a valid block of two payments against one root, a bad proof, a double spend across
//   blocks, and a nullifier spendable again after a reorg. The node's tests cannot prove (no Go, no `agc_prover` in `node/`); the REAL verifier is
//   exercised on real payments by `validation/payment/tests/story_14_8.rs` and `tests/story_14_8.rs`.
//
// Every block carries a genuine merge-mined RandomX proof of work (`monero_pow_for`), judged by the same validator the
// legacy path runs.
use std::{cell::Cell, rc::Rc};

use tari_storage::lmdb_store::LMDBConfig;
use tari_transaction_components::{
    consensus::{
        consensus_constants::PowAlgorithmConstants,
        emission::EmissionSchedule,
        ConsensusConstantsBuilder,
    },
    tari_proof_of_work::{Difficulty, PowAlgorithm, ProofOfWork},
};
use tari_utilities::epoch_time::EpochTime;

use super::*;
use crate::{
    blocks::{
        agc_block::{AgcBlockBody, CoinbaseOutput, CoinbaseNote},
        genesis_block::{genesis_note_root, network_leaf},
    },
    chain_storage::{
        atomic::{AtomicStore, LmdbAtomicStore, MemAtomicStore, StagedOp},
        poseidon2::from_u64,
    },
    test_helpers::merge_mining::{monero_pow_for, seed_for_height},
    validation::payment::{PairCarried, CT_LEN, PAIR_TAG_LEN, PROOF_LEN, TAG_FIELD_LEN},
};

const NET: Network = Network::LocalNet;
const M: u64 = 2; // AGC_COINBASE_MATURITY_LOCALNET
/// Blocks in an epoch on `NET` (Story 8.7a): 10 on localnet.
const EPOCH_LEN: u64 = ConsensusConstants::agc_blocks_per_epoch(NET);

fn rules() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET).build().expect("localnet rules")
}

fn randomx() -> RandomXFactory {
    // One factory per test binary: a RandomX VM costs seconds to build, and every block of every test uses one seed.
    use std::sync::OnceLock;
    static F: OnceLock<RandomXFactory> = OnceLock::new();
    F.get_or_init(RandomXFactory::default).clone()
}

// ---- the test double and the fixtures --------------------------------------------------------------------------

#[derive(Clone, Default)]
struct ModelCheck {
    calls: Rc<Cell<usize>>,
    /// A nullifier this check refuses, whatever the state says (the "a payment is refused" case).
    refuse: Option<Field>,
    /// Refuses a payment whose proof starts with this byte (Story 2.6c: how a test swaps a proof's bytes under an unchanged
    /// header hash, as a third party can, and has the check refuse the forgery and not the original).
    refuse_proof_first_byte: Option<u8>,
    /// Faults (`RejectReason::VerifierUnavailable`, Story 14.8: the in-process verifier returned `Error::Internal`) on a payment whose proof starts with this
    /// byte: a node fault, never a verdict on the payment, so it must never be charged to a sender or put a block on the bad list.
    fault_proof_first_byte: Option<u8>,
    /// Refuses with `RejectReason::Internal` BEFORE asking the gate (as a store fault in the cheap checks does) on a payment whose proof starts
    /// with this byte: no verification token was charged, so none may be given back (Story 14.8 review).
    internal_before_gate_proof_first_byte: Option<u8>,
    /// The epoch length this check was last told (Story 8.7a): it decides nothing, it only records what `AgcChainState::open`
    /// handed it, so a test can see the open's call and its value.
    told_epoch: Rc<Cell<u64>>,
}

impl PaymentCheck for ModelCheck {
    fn set_blocks_per_epoch(&mut self, blocks_per_epoch: u64) {
        self.told_epoch.set(blocks_per_epoch);
    }

    fn check_gated(
        &mut self,
        tx: &PaymentTransaction,
        height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
        gate: &mut dyn FnMut() -> bool,
    ) -> Result<(), GatedReject> {
        if self.internal_before_gate_proof_first_byte.is_some() && tx.proof.first().copied() == self.internal_before_gate_proof_first_byte {
            return Err(GatedReject::Rejected(RejectReason::Internal("a store fault in the cheap checks".into())));
        }
        if !gate() {
            return Err(GatedReject::GateDenied);
        }
        self.check(tx, height, roots, nullifiers).map_err(GatedReject::Rejected)
    }

    fn check(
        &mut self,
        tx: &PaymentTransaction,
        _height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason> {
        self.calls.set(self.calls.get() + 1);
        if self.refuse == Some(tx.nullifier) {
            return Err(RejectReason::ProofVerificationFailed);
        }
        if self.refuse_proof_first_byte.is_some() && tx.proof.first().copied() == self.refuse_proof_first_byte {
            return Err(RejectReason::ProofVerificationFailed);
        }
        if !roots.contains(&tx.root).map_err(|e| RejectReason::Internal(e.to_string()))? {
            return Err(RejectReason::RootNotInWindow);
        }
        if nullifiers.contains(&tx.nullifier).map_err(|e| RejectReason::Internal(e.to_string()))? {
            return Err(RejectReason::NullifierAlreadySpent);
        }
        if self.fault_proof_first_byte.is_some() && tx.proof.first().copied() == self.fault_proof_first_byte {
            return Err(RejectReason::VerifierUnavailable("the verifier faulted".into()));
        }
        Ok(())
    }

    /// Story 14.8a: the double's two-input check: the same state checks as `check` (the root window, BOTH nullifiers against the one set), counted
    /// as one check. It does not judge the pair's order or the fee (that is `PaymentValidator`'s, tested through it).
    fn check_two_input(
        &mut self,
        tx: &crate::validation::payment::TwoInputPayment,
        _height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason> {
        self.calls.set(self.calls.get() + 1);
        if self.refuse.is_some_and(|r| tx.nullifiers().contains(&r)) {
            return Err(RejectReason::ProofVerificationFailed);
        }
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
}

fn small(n: u64) -> Field {
    let mut f = [0u8; 32];
    f[24..].copy_from_slice(&n.to_be_bytes());
    f
}

/// A coinbase's (or a public note's) 32-byte tag field, byte 0 the view tag; distinct per `n`.
fn tag(n: u64) -> [u8; TAG_FIELD_LEN] {
    let mut t = [0u8; TAG_FIELD_LEN];
    t[0] = (n % 251) as u8;
    t[24..].copy_from_slice(&n.to_be_bytes());
    t
}

/// A payment's 4-byte view tag (Story 24.7a, D-904): distinct per `n`, its first byte the old one-byte view tag of `tag(n)`.
fn view_tag(n: u64) -> [u8; PAIR_TAG_LEN] {
    [tag(n)[0], n as u8, (n >> 8) as u8, 0]
}

/// A leaf's 32-byte tag field from a payment's 4-byte tag: the tag in bytes 0..4, the rest zero (Story 24.7a).
fn leaf_tag(t: &[u8; PAIR_TAG_LEN]) -> Field {
    let mut f = [0u8; 32];
    f[..PAIR_TAG_LEN].copy_from_slice(t);
    f
}

/// The bytes a payment carries for the outputs, no trailer: distinct per `n`.
fn carried(n: u64) -> PairCarried {
    PairCarried { ct0: [n as u8; CT_LEN], tag0: view_tag(n), ct1: [(n >> 8) as u8; CT_LEN], tag1: view_tag(n + 7), trailer: None }
}

/// A payment shaped for the state: distinct nullifier and outputs per `n`, a fee above any floor, the root given.
fn payment(n: u64, root: Field) -> PaymentTransaction {
    PaymentTransaction {
        root,
        epoch: 0,
        city: 0,
        fee: 800_000,
        owed: 0,
        nullifier: small(1_000_000 + n),
        out0: small(2_000_000 + 2 * n),
        out1: small(2_000_001 + 2 * n),
        carried: carried(n),
        proof: proof_of(0),
    }
}

/// A proof placeholder of the real length, 512 B (`ModelCheck` never reads a proof, but since D-86 `body_root` chains each payment's
/// transaction id, which hashes the whole wire encoding and so refuses a proof of any other length). `b == 0` is a CANONICAL proof that verifies
/// nothing (G1's generator, compressed, in each of the nine point slots, scalars zero: it passes the strict codec); `b == 0xFF` is that byte
/// repeated (0xFF), which has stray flag bits and is not canonical, and such a block cannot be written to bytes; any other `b` is that canonical proof with `b` in
/// its first scalar slot, so each is a distinct canonical proof.
fn proof_of(b: u8) -> Vec<u8> {
    if b == 0xFF {
        return vec![0xFF; PROOF_LEN];
    }
    let mut p = vec![0u8; PROOF_LEN];
    for o in [0usize, 32, 64, 96, 128, 160, 192, 224, 448] {
        p[o] = 0x80;
        p[o + 31] = 1;
    }
    p[256 + 31] = b; // the first scalar slot: any small value is canonical, so every `b` below 0xFF is a distinct canonical proof
    p
}

/// The proof's length on the wire, 512 B (D-234 section 2).
const PROOF_BYTES: usize = PROOF_LEN;

/// A payment that owes `owed` to `city`.
fn owing(n: u64, root: Field, city: u32, owed: u64) -> PaymentTransaction {
    PaymentTransaction { city: u16::try_from(city).expect("a city of the u16 wire"), owed, ..payment(n, root) }
}

/// Story 14.8a: a TWO-input payment shaped for the state: distinct nullifiers per `n` in the canonical order (a < b), outputs distinct from every
/// `payment(..)`'s, tuple a to city 0 and tuple b to city 1, a fee above the floor, the root given, and a canonical do-nothing proof.
fn two_input(n: u64, root: Field) -> crate::validation::payment::TwoInputPayment {
    crate::validation::payment::TwoInputPayment {
        root,
        nf_a: small(5_000_000 + 2 * n),
        nf_b: small(5_000_001 + 2 * n),
        out0: small(6_000_000 + 2 * n),
        out1: small(6_000_001 + 2 * n),
        epoch: 0,
        city_a: 0,
        owed_a: 0,
        city_b: 1,
        owed_b: 0,
        fee: 800_000,
        carried: PairCarried { tag0: view_tag(n + 3), tag1: view_tag(n + 11), ..carried(n) },
        proof: proof_of(0),
    }
}

fn mem_state(check: ModelCheck) -> AgcChainState<ModelCheck> {
    AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), check, randomx()).expect("open")
}

fn started(check: ModelCheck) -> AgcChainState<ModelCheck> {
    let mut s = mem_state(check);
    s.apply_genesis().expect("genesis");
    s
}

/// Everything about a state a rejection must not change: every committed row, the tip, and each engine's own tip.
#[derive(Debug, PartialEq, Eq)]
struct Fingerprint {
    /// How many rows, and a digest of all of them (table, key, value): a diff of the rows themselves is `diff_rows`.
    rows: (usize, String),
    tip: Option<Tip>,
    notes: (Option<u64>, u64, Field),
    roots: Option<u64>,
    nullifiers: Option<u64>,
    widths: Option<u64>,
    cities: Option<u64>,
    median: u128,
}

fn digest(rows: &[(AgcTable, Vec<u8>, Vec<u8>)]) -> (usize, String) {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for (t, k, v) in rows {
        h.update(t.name().as_bytes());
        h.update((k.len() as u64).to_be_bytes());
        h.update(k);
        h.update((v.len() as u64).to_be_bytes());
        h.update(v);
    }
    (rows.len(), hex::encode(h.finalize()))
}

/// Asserts two snapshots equal, and on a difference names the first differing row, not the whole database.
fn assert_same_rows(a: &[(AgcTable, Vec<u8>, Vec<u8>)], b: &[(AgcTable, Vec<u8>, Vec<u8>)], what: &str) {
    if a == b {
        return;
    }
    let ka: std::collections::BTreeMap<_, _> = a.iter().map(|(t, k, v)| ((*t, k.clone()), v.clone())).collect();
    let kb: std::collections::BTreeMap<_, _> = b.iter().map(|(t, k, v)| ((*t, k.clone()), v.clone())).collect();
    let mut diffs = Vec::new();
    for key in ka.keys().chain(kb.keys()) {
        if ka.get(key) != kb.get(key) {
            let (t, k) = key;
            diffs.push(format!(
                "{} key {} : left {} / right {}",
                t.name(),
                hex::encode(k),
                ka.get(key).map_or("absent".to_string(), |v| format!("{} B", v.len())),
                kb.get(key).map_or("absent".to_string(), |v| format!("{} B", v.len()))
            ));
        }
    }
    diffs.dedup();
    panic!("{what}: {} vs {} rows, {} differ; first: {:?}", a.len(), b.len(), diffs.len(), &diffs[..diffs.len().min(8)]);
}

fn fingerprint<V: PaymentCheck>(s: &AgcChainState<V>) -> Fingerprint {
    Fingerprint {
        rows: digest(&s.snapshot().unwrap()),
        tip: s.tip().unwrap(),
        notes: (s.notes().unwrap().tip_height(), s.notes().unwrap().next_index(), s.note_root().unwrap()),
        roots: s.roots().unwrap().tip_height(),
        nullifiers: s.nullifiers().unwrap().tip_height(),
        widths: s.widths().unwrap().tip_height(),
        cities: s.cities().unwrap().tip_height(),
        median: s.widths().unwrap().effective_median().unwrap(),
    }
}

/// What to build a block with.
struct Build {
    payments: Vec<PaymentTransaction>,
    coinbase_seed: u64,
    /// A `note_root` to put in the header instead of the true one.
    note_root: Option<Field>,
    /// A merge-mining hash to mine for instead of the header's own (a proof of work for some other header).
    pow_for_other: bool,
    /// The serialized header length the template says it will mine (`preview_block`'s `header_bytes`).
    header_bytes: usize,
    /// Build the template **without** `preview_block`'s judgement (its byte cap, duplicate scans and payment checks): how a
    /// test makes a block the state must then refuse. A template built the normal way is itself refused, which is what
    /// `agc_state_preview_judges_the_template_the_way_an_apply_would` proves.
    unchecked: bool,
    /// Story 2.18: Mechanism 3 items the block carries (its body, bound by `body_root`).
    awards: Vec<crate::chain_storage::awards::SignedAward>,
    cancels: Vec<crate::chain_storage::awards::SignedCancel>,
    stage_actions: Vec<crate::blocks::agc_block::StageAction>,
    /// Story 14.8a: the two-input payments the block carries (its sixth list).
    two_input: Vec<crate::validation::payment::TwoInputPayment>,
}

impl Build {
    /// Story 14.8a: a block that also carries these two-input payments.
    fn with_two_input(mut self, two_input: Vec<crate::validation::payment::TwoInputPayment>) -> Self {
        self.two_input = two_input;
        self
    }

    fn new(payments: Vec<PaymentTransaction>, coinbase_seed: u64) -> Self {
        Build {
            payments,
            coinbase_seed,
            note_root: None,
            pow_for_other: false,
            header_bytes: 1_000,
            unchecked: false,
            awards: Vec::new(),
            cancels: Vec::new(),
            stage_actions: Vec::new(),
            two_input: Vec::new(),
        }
    }

    /// A block that carries these awards and cancellations.
    fn with_items(
        mut self,
        awards: Vec<crate::chain_storage::awards::SignedAward>,
        cancels: Vec<crate::chain_storage::awards::SignedCancel>,
    ) -> Self {
        self.awards = awards;
        self.cancels = cancels;
        self
    }

    /// A block the state is expected to refuse: built without the preview's judgement.
    fn unchecked(payments: Vec<PaymentTransaction>, coinbase_seed: u64) -> Self {
        Build { unchecked: true, ..Build::new(payments, coinbase_seed) }
    }
}

/// **The test route for a block's Foundation payments** (Story 8.5, rebuilt by Story 8.7d, D-206). A payment now rides in the block's body
/// (the fourth list), so this carries `payments` there, re-binds the header's `body_root` to the body it now has and re-mines it, and applies
/// the block by `apply_block`: **the one route a real block takes**. The `note_root` is left as the caller built it, so a header that does
/// not bind the Foundation's notes is still refused by `NoteRootMismatch`. There is no second route for the two to disagree on
/// (`foundation_payment_the_test_route_and_the_block_route_agree_on_one_block` holds that).
impl<V: PaymentCheck> AgcChainState<V> {
    pub(crate) fn apply_block_with_foundation_payments(
        &mut self,
        block: &AgcBlock,
        payments: &[FoundationPayment],
    ) -> Result<AppliedBlock, AgcStateError> {
        let mut carried = block.clone();
        carried.body.foundation_payments = payments.to_vec();
        carried.header.body_root = carried.body.body_root_for_network(NET, 0).expect("a body with a root");
        mine(&mut carried.header, false);
        self.apply_block(&carried)
    }
}

fn header_for<V: PaymentCheck>(s: &AgcChainState<V>, note_root: Field, body_root: FixedHash) -> AgcBlockHeader {
    let tip = s.tip().unwrap().expect("a tip");
    let prev = s.record(tip.height).unwrap().unwrap();
    AgcBlockHeader {
        version: 0,
        height: tip.height + 1,
        prev_hash: tip.hash,
        timestamp: EpochTime::from(prev.timestamp + 10),
        note_root,
        body_root,
        pow: ProofOfWork::new(PowAlgorithm::RandomXM),
        nonce: 0,
    }
}

fn mine(header: &mut AgcBlockHeader, other: bool) {
    let hash = if other { FixedHash::from([7u8; 32]) } else { header.merge_mining_hash_for_network(NET) };
    header.pow = monero_pow_for(&rules(), header.height, hash, &seed_for_height(1), None);
}

fn build<V: PaymentCheck>(s: &mut AgcChainState<V>, b: Build) -> AgcBlock {
    let cb = CoinbaseOutput::new(small(b.coinbase_seed), tag(b.coinbase_seed)).expect("canonical pk");
    let (note_root, body_root) = if b.unchecked {
        let tip = s.tip().unwrap().expect("a tip");
        let body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(), coinbase: Some(cb), payments: b.payments.clone(), awards: b.awards.clone(), cancels: b.cancels.clone(), stage_actions: b.stage_actions.clone(), foundation_payments: Vec::new(), term_items: Vec::new(), two_input_payments: b.two_input.clone() };
        let matured = s.matured_coinbase(tip.height + 1).expect("matured");
        let leaves = body.note_leaves_for_network(NET, tip.height + 1, matured.as_ref()).expect("leaves");
        s.stage_roots(&tip, &body, &leaves, 0).expect("roots")
    } else {
        let body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
            coinbase: Some(cb),
            payments: b.payments.clone(),
            awards: b.awards.clone(),
            cancels: b.cancels.clone(),
            stage_actions: b.stage_actions.clone(),
            foundation_payments: Vec::new(),
            term_items: Vec::new(),
            two_input_payments: b.two_input.clone(),
        };
        let preview = s.preview_body(&body, b.header_bytes).expect("preview");
        (preview.note_root, preview.body_root)
    };
    let mut header = header_for(s, b.note_root.unwrap_or(note_root), body_root);
    mine(&mut header, b.pow_for_other);
    AgcBlock { header, body: AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(), coinbase: Some(cb), payments: b.payments, awards: b.awards, cancels: b.cancels, stage_actions: b.stage_actions, foundation_payments: Vec::new(), term_items: Vec::new(), two_input_payments: b.two_input } }
}

/// **The reorg the pre-fork-choice tests drive** (DW-124): they exercise what a reorg *does* (its refusals, its restore, its
/// engines), not whether the branch is heavier, so fork choice is told to accept any branch whose headers pass. The fork-choice
/// tests (`story_2_6c`) use `choose_fork` itself, with the real comparer.
fn reorg_in_tests<V: PaymentCheck>(
    x: &mut AgcChainState<V>,
    fork_height: u64,
    branch: &[AgcBlock],
) -> Result<Vec<AppliedBlock>, AgcStateError> {
    x.hooks.skip_fork_choice = true;
    let choice = x.choose_fork(fork_height, branch);
    x.hooks.skip_fork_choice = false;
    let choice = choice?;
    x.reorg(branch, choice)
}

/// Builds and applies `n` coinbase-only blocks, each with its own coinbase key.
fn extend<V: PaymentCheck>(s: &mut AgcChainState<V>, n: u64, key_base: u64) -> Vec<AgcBlock> {
    (0..n)
        .map(|i| {
            let b = build(s, Build::new(Vec::new(), key_base + i));
            s.apply_block(&b).expect("a valid empty block");
            b
        })
        .collect()
}

/// Story 9.12 (D-204 P-2): how many blocks a first release waits after its sync on this test network (the localnet's depth). A test
/// that is not about the rule builds this many plain blocks between the sync and the first release.
fn first_release_wait() -> u64 {
    ConsensusConstants::agc_first_release_depth(NET)
}

fn root_now<V: PaymentCheck>(s: &AgcChainState<V>) -> Field {
    s.roots().unwrap().root_at(s.tip_height().unwrap().unwrap()).unwrap().unwrap()
}

fn assert_rejected_and_unchanged<V: PaymentCheck>(
    s: &mut AgcChainState<V>,
    block: &AgcBlock,
    what: &str,
    is_expected: impl Fn(&AgcStateError) -> bool,
) {
    let before = fingerprint(s);
    let err = s.apply_block(block).expect_err(what);
    assert!(is_expected(&err), "{what}: got the wrong reason: {err:?}");
    assert_eq!(fingerprint(s), before, "{what}: a rejected block must change nothing");
}

// ---- genesis -------------------------------------------------------------------------------------------------

#[test]
fn agc_state_genesis_is_height_zero_with_the_empty_tree_empty_sets_and_prefilled_windows() {
    let mut s = mem_state(ModelCheck::default());
    let calls_before = s.snapshot().unwrap().len();
    assert!(matches!(s.apply_block(&build_stub()), Err(AgcStateError::NotInitialised)), "no block before the genesis");
    assert_eq!(s.snapshot().unwrap().len(), calls_before);

    let applied = s.apply_genesis().expect("genesis");
    assert_eq!(applied.height, 0);
    assert_eq!(applied.hash, get_agc_genesis_block(NET).hash_for_network(NET));
    assert_eq!(s.tip().unwrap(), Some(Tip { height: 0, hash: applied.hash }));
    assert_eq!(s.notes().unwrap().tip_height(), Some(0));
    assert_eq!(s.notes().unwrap().next_index(), 1, "the network's first leaf (Story 16.38) and nothing else");
    assert_eq!(s.notes().unwrap().commitment(0).unwrap(), Some(network_leaf(NET)), "at index 0");
    assert_eq!(s.note_root().unwrap(), genesis_note_root(NET));
    assert_eq!(s.roots().unwrap().root_at(0).unwrap(), Some(genesis_note_root(NET)));
    assert_eq!(s.nullifiers().unwrap().tip_height(), Some(0));
    assert_eq!(s.widths().unwrap().tip_height(), None, "the windows are prefilled implicitly (D-30): nothing is stored for them");
    assert_eq!(s.widths().unwrap().effective_median().unwrap(), phase1_math::MEDIAN_FLOOR_BYTES);
    assert_eq!(s.widths().unwrap().max_block_bytes().unwrap(), 2 * phase1_math::MEDIAN_FLOOR_BYTES);
    let r0 = s.record(0).unwrap().unwrap();
    assert_eq!((r0.generated_after, r0.coinbase.is_none()), (0, true), "the genesis mints nothing (FR3)");
    assert!(matches!(s.apply_genesis(), Err(AgcStateError::AlreadyInitialised)));
}

fn build_stub() -> AgcBlock {
    let mut g = get_agc_genesis_block(NET);
    g.header.height = 1;
    g
}

// ---- a valid block, and an independent recomputation -----------------------------------------------------------

#[test]
fn agc_state_a_valid_block_advances_all_four_engines_and_matches_an_independent_recomputation() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    let mut hasher = Poseidon2::new().unwrap();
    // The independent side: a second tree, fed by the test from the blocks alone, and the emission schedule's own reward.
    let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), TREE_DEPTH, &mut hasher).unwrap();
    tree.begin_block(0).unwrap();
    // Story 16.38: the genesis tree holds the network's first leaf at index 0 (a zero tag field).
    tree.append_output(&mut hasher, network_leaf(NET), [0u8; 32]).unwrap();
    tree.commit_block().unwrap();
    let mut coinbases: Vec<(u64, u64, u128)> = Vec::new(); // (height, key, amount)
    let mut spent: Vec<Field> = Vec::new();

    for h in 1..=8u64 {
        let root = root_now(&s);
        let payments: Vec<_> = if h >= 4 { (0..2).map(|i| payment(h * 10 + i, root)).collect() } else { Vec::new() };
        let fees: u128 = payments.iter().map(|p| u128::from(p.fee)).sum();
        let b = build(&mut s, Build::new(payments.clone(), 100 + h));
        let calls_before = check.calls.get();
        let applied = s.apply_block(&b).expect("a valid block");
        assert_eq!(check.calls.get() - calls_before, payments.len(), "height {h}: every payment was checked once");

        // Every engine advanced one height.
        assert_eq!((s.tip_height().unwrap(), s.notes().unwrap().tip_height(), s.roots().unwrap().tip_height()), (Some(h), Some(h), Some(h)));
        assert_eq!((s.nullifiers().unwrap().tip_height(), s.widths().unwrap().tip_height()), (Some(h), Some(h)));

        // The tree, recomputed independently: the matured coinbase of block h - M first, then each payment's outputs.
        tree.begin_block(h).unwrap();
        if h > M {
            let (ch, key, amount) = coinbases[(h - M - 1) as usize];
            let note = derive_coinbase_note(&mut hasher, &small(key), &tag(key), amount, ch, EPOCH_LEN).unwrap();
            tree.append_output(&mut hasher, *note.commitment(), *note.tag_field()).unwrap();
        }
        for p in &payments {
            // a leaf's 32 B tag field: the payment's 4 B view tag in bytes 0..4 and zeros after (Story 24.7a)
            tree.append_output(&mut hasher, p.out0, leaf_tag(&p.carried.tag0)).unwrap();
            tree.append_output(&mut hasher, p.out1, leaf_tag(&p.carried.tag1)).unwrap();
        }
        let expect_root = tree.commit_block().unwrap();
        assert_eq!(s.note_root().unwrap(), expect_root, "height {h}: the tree's root");
        assert_eq!(applied.note_root, expect_root);
        assert_eq!(s.notes().unwrap().next_index(), tree.next_index(), "height {h}: the leaf count");
        assert_eq!(s.roots().unwrap().root_at(h).unwrap(), Some(expect_root), "height {h}: the root window's entry");
        assert_eq!(b.header.note_root, expect_root, "height {h}: the header named it");

        // The coinbase amount: the schedule's reward (walked from genesis, independently of the state's running total)
        // plus the fees, with no width penalty at this size.
        let reward = EmissionSchedule::block_reward_atomic(h);
        assert_eq!(applied.coinbase_amount, reward + fees, "height {h}");
        assert_eq!(applied.width_penalty, 0);
        assert_eq!(s.record(h).unwrap().unwrap().generated_after, EmissionSchedule::supply_after(h), "height {h}");
        coinbases.push((h, 100 + h, applied.coinbase_amount));

        for p in &payments {
            assert!(s.nullifiers().unwrap().contains(&p.nullifier).unwrap(), "height {h}: nullifier recorded");
            spent.push(p.nullifier);
        }
    }
    assert!(spent.iter().all(|n| s.nullifiers().unwrap().contains(n).unwrap()));
}

// ---- rejections change nothing ---------------------------------------------------------------------------------

#[test]
fn agc_state_every_rejected_block_leaves_all_four_engines_untouched() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 4, 10);
    let root = root_now(&s);
    let good_payment = payment(1, root);

    // A wrong `prev_hash`.
    let mut b = build(&mut s, Build::new(Vec::new(), 50));
    b.header.prev_hash = FixedHash::from([9u8; 32]);
    assert_rejected_and_unchanged(&mut s, &b, "prev_hash", |e| matches!(e, AgcStateError::Header(_)));

    // A wrong height.
    let mut b = build(&mut s, Build::new(Vec::new(), 50));
    b.header.height += 1;
    assert_rejected_and_unchanged(&mut s, &b, "height", |e| matches!(e, AgcStateError::WrongHeight { .. }));

    // A proof of work for some other header.
    let b = build(&mut s, Build { pow_for_other: true, ..Build::new(Vec::new(), 50) });
    // Pinned (Story 12.7): the refusal is the Monero tag's, "the proof reconstructs root .. but the merge mining tag commits to ..", not a
    // timestamp, a nonce or a target.
    assert_rejected_and_unchanged(&mut s, &b, "proof of work", |e| {
        matches!(e, AgcStateError::Header(ValidationError::MergeMineError(crate::proof_of_work::monero_rx::MergeMineError::ValidationError(m))) if m.contains("the proof reconstructs root"))
    });

    // A nonce (a merge-mined header's own nonce must be zero).
    let mut b = build(&mut s, Build::new(Vec::new(), 50));
    b.header.nonce = 1;
    assert_rejected_and_unchanged(&mut s, &b, "nonce", |e| {
        matches!(e, AgcStateError::Header(ValidationError::BlockHeaderError(tari_node_components::blocks::BlockHeaderValidationError::InvalidNonce)))
    });

    // A timestamp at or before the median of the parents.
    let mut b = build(&mut s, Build::new(Vec::new(), 50));
    b.header.timestamp = EpochTime::from(1);
    mine(&mut b.header, false);
    assert_rejected_and_unchanged(&mut s, &b, "timestamp", |e| matches!(e, AgcStateError::Header(_)));

    // A `note_root` that is not the recomputed root (mined, so only the root is wrong).
    let b = build(&mut s, Build { note_root: Some(small(12345)), ..Build::new(vec![good_payment.clone()], 50) });
    assert_rejected_and_unchanged(&mut s, &b, "note_root", |e| matches!(e, AgcStateError::NoteRootMismatch { .. }));
    assert_eq!(s.notes().unwrap().next_index(), 3, "the aborted block's leaves are gone: only the network's first leaf and the matured coinbase notes remain");

    // A body that is not the one the header's `body_root` commits to: a payment's city changed after mining.
    let mut b = build(&mut s, Build::new(vec![good_payment.clone()], 50));
    b.body.payments[0].city = 5;
    assert_rejected_and_unchanged(&mut s, &b, "body_root (a payment)", |e| {
        matches!(e, AgcStateError::Block(AgcBlockError::BodyRootMismatch))
    });
    // ... or the coinbase key.
    let mut b = build(&mut s, Build::new(vec![good_payment.clone()], 50));
    b.body.coinbase = Some(CoinbaseOutput::new(small(51), tag(51)).unwrap());
    assert_rejected_and_unchanged(&mut s, &b, "body_root (the coinbase)", |e| {
        matches!(e, AgcStateError::Block(AgcBlockError::BodyRootMismatch))
    });

    // A payment the check refuses: reported by its index, and no engine changed.
    let refused = payment(2, root);
    let mut s2 = started(ModelCheck { refuse: Some(refused.nullifier), ..ModelCheck::default() });
    extend(&mut s2, 2, 10);
    let r2 = root_now(&s2);
    let b = build(&mut s2, Build::unchecked(vec![payment(3, r2), payment(2, r2)], 50));
    assert_rejected_and_unchanged(&mut s2, &b, "a refused payment", |e| {
        matches!(e, AgcStateError::Payment { index: 1, reason: RejectReason::ProofVerificationFailed })
    });

    // Not one of those rejections left anything staged: a valid block still applies cleanly.
    let b = build(&mut s, Build::new(vec![good_payment], 50));
    s.apply_block(&b).expect("the chain is as it was");
}

#[test]
fn agc_state_a_double_spend_across_blocks_is_rejected_whatever_root_the_proof_cites() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root_a = root_now(&s);
    let spend = payment(1, root_a);
    let b = build(&mut s, Build::new(vec![spend.clone()], 20));
    s.apply_block(&b).unwrap();
    extend(&mut s, 2, 30);
    // The same nullifier, citing a different (newer) root: still spent.
    let mut again = spend;
    again.root = root_now(&s);
    again.out0 = small(77);
    again.out1 = small(78);
    let b = build(&mut s, Build::unchecked(vec![again], 40));
    let before = fingerprint(&s);
    let err = s.apply_block(&b).unwrap_err();
    assert!(
        matches!(err, AgcStateError::Payment { index: 0, reason: RejectReason::NullifierAlreadySpent }),
        "{err:?}"
    );
    assert_eq!(fingerprint(&s), before);
}

#[test]
fn agc_state_two_payments_with_one_nullifier_in_one_block_are_rejected_before_any_is_checked() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 2, 10);
    let root = root_now(&s);
    let a = payment(1, root);
    let mut b2 = payment(2, root);
    b2.nullifier = a.nullifier;
    let b = build(&mut s, Build::unchecked(vec![a, b2], 20));
    let calls = check.calls.get();
    assert_rejected_and_unchanged(&mut s, &b, "an in-block double spend", |e| {
        matches!(e, AgcStateError::DuplicateNullifierInBlock { index: 1 })
    });
    assert_eq!(check.calls.get(), calls, "cheap before expensive: no payment was checked");
}

#[test]
fn agc_state_two_payments_proved_against_one_root_both_land() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let b = build(&mut s, Build::new(vec![payment(1, root), payment(2, root)], 20));
    let applied = s.apply_block(&b).expect("both accepted");
    assert_eq!(applied.leaves_appended, 1 + 4, "the matured coinbase and two outputs for each payment");
}

/// The root-window boundary, crossed **through `apply_block`** and not only in `roots.rs` in isolation: at tip `T` the
/// root at `T - (ROOT_WINDOW_LEN - 1)` (`T - 199` since Story 1.25; `T - 99` at the old 100 blocks) is accepted and the root at
/// `T - ROOT_WINDOW_LEN` is refused by name. (An off-by-one anywhere between the window and the validator, in either direction,
/// moves one of the two.)
#[test]
fn agc_state_the_root_window_boundary_through_apply_block_accepts_tip_minus_199_and_refuses_tip_minus_200() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, ROOT_WINDOW_LEN + 10, 10);
    let tip = s.tip_height().unwrap().unwrap();
    // Each block's root is distinct only once coinbases mature into the tree (heights above M); the heights compared sit
    // well above that.
    let at = |s: &AgcChainState<ModelCheck>, h: u64| s.roots().unwrap().root_at(h).unwrap().unwrap();
    let (edge, past) = (at(&s, tip - (ROOT_WINDOW_LEN - 1)), at(&s, tip - ROOT_WINDOW_LEN));
    assert_ne!(edge, past, "the two heights carry different roots, so the boundary is observable");
    assert!(!s.roots().unwrap().contains(&past).unwrap());

    let refused = build(&mut s, Build::unchecked(vec![payment(2, past)], 700));
    assert_rejected_and_unchanged(&mut s, &refused, "tip - ROOT_WINDOW_LEN", |e| {
        matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::RootNotInWindow })
    });
    let accepted = build(&mut s, Build::new(vec![payment(1, edge)], 500));
    s.apply_block(&accepted).expect("tip - (ROOT_WINDOW_LEN - 1) is the oldest root still inside the window");
    assert_eq!(s.tip_height().unwrap(), Some(tip + 1));
}

#[test]
fn agc_state_duplicate_output_commitments_inside_a_block_are_rejected() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    // A payment's recipient output equal to its own change output.
    let mut p = payment(1, root);
    p.out1 = p.out0;
    let b = build(&mut s, Build::unchecked(vec![p], 20));
    assert_rejected_and_unchanged(&mut s, &b, "equal outputs", |e| {
        matches!(e, AgcStateError::DuplicateOutputCommitment { .. })
    });
    // A payment output equal to another payment's output.
    let (a, mut c) = (payment(2, root), payment(3, root));
    c.out0 = a.out1;
    let b = build(&mut s, Build::unchecked(vec![a, c], 20));
    assert_rejected_and_unchanged(&mut s, &b, "colliding outputs of two payments", |e| {
        matches!(e, AgcStateError::DuplicateOutputCommitment { .. })
    });
    // A payment output equal to a coinbase commitment: the one maturing in this very block (block 2's note, at height 4).
    let cb2 = s.record(2).unwrap().unwrap().coinbase.unwrap();
    let mut hasher = Poseidon2::new().unwrap();
    let note2: CoinbaseNote =
        derive_coinbase_note(&mut hasher, &cb2.pk, &cb2.tag_field, u128::from(cb2.amount), 2, EPOCH_LEN).unwrap();
    let mut p = payment(4, root);
    p.out0 = *note2.commitment();
    let b = build(&mut s, Build::unchecked(vec![p], 20));
    let calls = check.calls.get();
    assert_rejected_and_unchanged(&mut s, &b, "an output equal to the maturing coinbase", |e| {
        matches!(e, AgcStateError::DuplicateOutputCommitment { .. })
    });
    assert_eq!(check.calls.get(), calls, "no payment was checked for any of them");
}

// ---- the byte cap, the coinbase, the width ---------------------------------------------------------------------

#[test]
fn agc_state_a_block_over_max_block_bytes_is_rejected_and_one_at_the_edge_pays_its_penalty_from_its_fees() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let max = s.widths().unwrap().max_block_bytes().unwrap();
    assert_eq!(max, 54_460, "twice the 27,230 B median floor");

    // 73 payments: past 2M (73 x 751 B = 54,823 B).
    let too_many: Vec<_> = (0..73).map(|i| payment(i, root)).collect();
    let b = build(&mut s, Build::unchecked(too_many, 20));
    assert!(b.fee_weight().unwrap() as u128 > max);
    assert_rejected_and_unchanged(&mut s, &b, "over the cap", |e| matches!(e, AgcStateError::OverTheByteCap { .. }));

    // 50 payments: above the median (27,230), under the cap, so it burns P from its fees (D-34), and only from its fees.
    let wide: Vec<_> = (0..50).map(|i| payment(1_000 + i, root)).collect();
    let fees: u128 = wide.iter().map(|p| u128::from(p.fee)).sum();
    let b = build(&mut s, Build::new(wide, 21));
    let w = b.fee_weight().unwrap() as u128;
    assert!(w > 27_230 && w <= max, "{w}");
    let applied = s.apply_block(&b).expect("a wide block within the cap");
    let m = phase1_math::MEDIAN_FLOOR_BYTES;
    let penalty = phase1_math::width_penalty(w, m);
    assert!(penalty > 0);
    assert_eq!(applied.width_penalty, penalty);
    let reward = EmissionSchedule::block_reward_atomic(4);
    assert_eq!(applied.coinbase_amount, reward + fees - penalty, "the coinbase is exactly R + fees - P");
    assert!(penalty <= fees, "D-34: the penalty never touches the block reward");
    assert_eq!(s.record(4).unwrap().unwrap().block_bytes as u128, w);
}

#[test]
fn agc_state_a_block_whose_fees_cannot_cover_the_width_penalty_is_rejected() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    // 50 payments paying no fee: above the 27,230 B median and under the 54,460 B cap, so P > 0, and nothing to burn it from.
    let wide: Vec<_> = (0..50)
        .map(|i| {
            let mut p = payment(i, root);
            p.fee = 0;
            p
        })
        .collect();
    let b = build(&mut s, Build::unchecked(wide, 20));
    assert_rejected_and_unchanged(&mut s, &b, "fees below the penalty", |e| {
        matches!(e, AgcStateError::FeesBelowWidthPenalty { fees: 0, .. })
    });
}

#[test]
fn agc_state_the_running_emission_total_equals_the_emission_schedules_walk() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 60, 10);
    for h in 0..=60u64 {
        assert_eq!(s.record(h).unwrap().unwrap().generated_after, EmissionSchedule::supply_after(h), "height {h}");
    }
}

// ---- an unauthenticated block ----------------------------------------------------------------------------------

#[test]
fn agc_state_a_block_with_a_wrong_proof_of_work_or_prev_hash_is_rejected_before_its_payments_are_decoded_or_verified() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 3, 10);
    let root = root_now(&s);

    // A decoded block with a bad proof of work and payments: the check is never reached.
    let b = build(&mut s, Build { pow_for_other: true, ..Build::new((0..3).map(|i| payment(i, root)).collect(), 20) });
    let calls = check.calls.get();
    assert_rejected_and_unchanged(&mut s, &b, "a bad proof of work", |e| matches!(e, AgcStateError::Header(_)));
    assert_eq!(check.calls.get(), calls, "no payment was verified");

    // The bytes path: a header with a wrong `prev_hash`, followed by bytes that would fail to decode as payments if
    // anyone tried. The reason is the header's, never the body's: nothing after the header was read.
    let mut good = build(&mut s, Build::new(Vec::new(), 20));
    good.header.prev_hash = FixedHash::from([3u8; 32]);
    let mut bytes = borsh::to_vec(&good.header).unwrap();
    bytes.extend_from_slice(&[0xAB; 64 + 4]);
    bytes.extend_from_slice(&vec![0xCD; 40_000]); // "payments" that decode to nothing
    let before = fingerprint(&s);
    let err = s.apply_block_bytes(&bytes).unwrap_err();
    assert!(matches!(err, AgcStateError::Header(_)), "{err:?}");
    assert_eq!(fingerprint(&s), before);

    // Same with a valid `prev_hash` and a proof of work that is for another header.
    let mut other = build(&mut s, Build { pow_for_other: true, ..Build::new(Vec::new(), 20) });
    other.body.payments.clear();
    let mut bytes = borsh::to_vec(&other.header).unwrap();
    bytes.extend_from_slice(&vec![0xCD; 40_000]);
    let err = s.apply_block_bytes(&bytes).unwrap_err();
    assert!(matches!(err, AgcStateError::Header(_)), "{err:?}");

    // The byte cap is checked from the input's length before the body is read, too: a genuine header, then more bytes
    // than `max_block_bytes` allows.
    let good = build(&mut s, Build::new(Vec::new(), 20));
    let mut bytes = borsh::to_vec(&good.header).unwrap();
    bytes.extend_from_slice(&vec![0u8; 700_000]);
    let err = s.apply_block_bytes(&bytes).unwrap_err();
    assert!(matches!(err, AgcStateError::OverTheByteCap { .. }), "{err:?}");
    assert_eq!(fingerprint(&s), before);
}

#[test]
fn agc_state_a_block_applies_from_bytes_exactly_as_it_applies_decoded() {
    let mut a = started(ModelCheck::default());
    let mut b_state = started(ModelCheck::default());
    extend(&mut a, 3, 10);
    extend(&mut b_state, 3, 10);
    let block = build(&mut a, Build::new(Vec::new(), 40));
    let bytes = block.to_bytes().unwrap();
    assert_eq!(bytes.len(), block.encoded_len().unwrap(), "the weight is the canonical length");
    let (header, rest) = AgcBlock::decode_header(&bytes).unwrap();
    assert_eq!(header, block.header);
    assert_eq!(rest.len(), bytes.len() - borsh::to_vec(&header).unwrap().len());
    a.apply_block(&block).unwrap();
    b_state.apply_block_bytes(&bytes).unwrap();
    assert_same_rows(&a.snapshot().unwrap(), &b_state.snapshot().unwrap(), "bytes path vs decoded path");
}

// ---- coinbase maturity ------------------------------------------------------------------------------------------

#[test]
fn agc_state_a_coinbase_note_is_not_in_the_tree_until_m_blocks_later_and_is_then_appended_first() {
    let mut s = started(ModelCheck::default());
    // Heights 1 and 2 (h < M + 1): no matured coinbase exists yet, so the tree is empty after both.
    extend(&mut s, 2, 10);
    assert_eq!(s.notes().unwrap().next_index(), 1, "block 1's coinbase is not in the tree at heights 1 to M (only the network's first leaf is)");
    assert_eq!(s.note_root().unwrap(), genesis_note_root(NET));

    // Height 3 = 1 + M: block 1's coinbase note is appended, *before* this block's payments' outputs.
    let root = root_now(&s);
    let p = payment(1, root);
    let b = build(&mut s, Build::new(vec![p.clone()], 12));
    s.apply_block(&b).unwrap();
    assert_eq!(s.notes().unwrap().next_index(), 4, "the network's first leaf, the matured coinbase and the payment's two outputs");
    let cb1 = s.record(1).unwrap().unwrap().coinbase.unwrap();
    let mut hasher = Poseidon2::new().unwrap();
    let note1 = derive_coinbase_note(&mut hasher, &cb1.pk, &cb1.tag_field, u128::from(cb1.amount), 1, EPOCH_LEN).unwrap();
    assert_eq!(s.notes().unwrap().commitment(1).unwrap(), Some(*note1.commitment()), "leaf 1 is the matured coinbase (leaf 0 is the network's)");
    assert_eq!(s.notes().unwrap().commitment(2).unwrap(), Some(p.out0), "then the payment's outputs");
    assert_eq!(s.notes().unwrap().commitment(3).unwrap(), Some(p.out1));
    // It is block 1's own note: the amount is what block 1 derived, `r` is its height, the stamp its epoch.
    assert_eq!(u128::from(cb1.amount), EmissionSchedule::block_reward_atomic(1));
    assert_eq!((note1.height(), note1.stamp()), (1, 0));
    // Block 3's own coinbase is not appended yet.
    assert_eq!(s.notes().unwrap().tag_field(1).unwrap(), Some(tag(10)), "the matured note carries its miner's tag field");
}

#[test]
fn agc_state_a_reorg_that_orphans_a_block_after_its_coinbase_matured_removes_the_matured_leaf() {
    // Two states sharing blocks 1 and 2 (the same blocks, applied to each).
    let (mut x, mut y, _) = two_states_sharing(2);
    // Branch A on x: heights 3, 4, 5 matured the coinbases of blocks 1, 2, 3.
    extend(&mut x, 3, 100);
    assert_eq!(x.notes().unwrap().next_index(), 4, "the network's first leaf and the coinbases of blocks 1, 2 and 3");
    // The fork point 2 orphans blocks 3, 4, 5 and so the matured leaves they appended; block 1's coinbase (mined at 1,
    // matured at 3 on the abandoned side) has gone with block 3.
    let branch_b = extend(&mut y, 4, 900);
    reorg_in_tests(&mut x, 2, &branch_b).expect("the new branch applies");
    assert_same_rows(&x.snapshot().unwrap(), &y.snapshot().unwrap(), "all four engines equal a fresh build of the new branch");
    assert_eq!(x.notes().unwrap().next_index(), 5, "the network's first leaf and branch B's own matured coinbases: blocks 1, 2 (shared) and 3, 4 of B");
}

// ---- reorgs ----------------------------------------------------------------------------------------------------

/// Builds the same first `common` blocks on two states and returns them (a shared prefix is the same blocks, so the
/// two states hold identical bytes up to the fork).
fn two_states_sharing(common: u64) -> (AgcChainState<ModelCheck>, AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    let mut x = started(ModelCheck::default());
    let blocks = extend(&mut x, common, 10);
    let mut y = started(ModelCheck::default());
    for b in &blocks {
        y.apply_block(b).unwrap();
    }
    (x, y, blocks)
}

#[test]
fn agc_state_a_three_block_reorg_leaves_all_engines_equal_to_a_fresh_build_of_the_new_branch() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100); // branch A: heights 7, 8, 9
    let branch_b = extend(&mut y, 3, 200); // branch B, built on the independent state
    let applied = reorg_in_tests(&mut x, 6, &branch_b).expect("reorg");
    assert_eq!(applied.len(), 3);
    assert_eq!(x.tip().unwrap(), y.tip().unwrap());
    assert_same_rows(&x.snapshot().unwrap(), &y.snapshot().unwrap(), "all four engines and the index equal a fresh build");
    assert_eq!(fingerprint(&x), fingerprint(&y));
}

#[test]
fn agc_state_a_deep_reorg_beyond_the_root_window_equals_a_fresh_build_and_a_returning_root_is_judged_by_the_new_branch() {
    let (mut x, mut y, _) = two_states_sharing(20);
    let root_10 = x.roots().unwrap().root_at(10).unwrap().unwrap();
    extend(&mut x, ROOT_WINDOW_LEN + 10, 1_000); // branch A to height 20 + ROOT_WINDOW_LEN + 10: the window no longer holds height 10
    assert!(!x.roots().unwrap().contains(&root_10).unwrap(), "the root at height 10 has left the window");
    let stale = build(&mut x, Build::unchecked(vec![payment(1, root_10)], 5_000));
    assert_rejected_and_unchanged(&mut x, &stale, "a root that left the window", |e| {
        matches!(e, AgcStateError::Payment { reason: RejectReason::RootNotInWindow, .. })
    });

    let branch_b = extend(&mut y, 40, 2_000); // branch B: heights 21..=60, a (ROOT_WINDOW_LEN + 10)-block-deep reorg: deeper than the window
    reorg_in_tests(&mut x, 20, &branch_b).expect("a reorg deeper than the root window");
    assert_same_rows(&x.snapshot().unwrap(), &y.snapshot().unwrap(), "deep reorg: all engines equal a fresh build");
    // The same root is back in the window and is judged by the new branch: height 10 is within ROOT_WINDOW_LEN of height 60.
    assert!(x.roots().unwrap().contains(&root_10).unwrap(), "the root returned to the window");
    let again = build(&mut x, Build::new(vec![payment(1, root_10)], 5_000));
    x.apply_block(&again).expect("accepted on the new branch");
}

#[test]
fn agc_state_a_nullifier_spent_only_on_the_abandoned_branch_is_spendable_again() {
    let (mut x, mut y, _) = two_states_sharing(4);
    let root = root_now(&x);
    let spend = payment(1, root);
    let a5 = build(&mut x, Build::new(vec![spend.clone()], 300));
    x.apply_block(&a5).unwrap();
    assert!(x.nullifiers().unwrap().contains(&spend.nullifier).unwrap());
    // On branch A it is spent: another block spending it is refused.
    let root_a = root_now(&x);
    let a6 = build(&mut x, Build::unchecked(vec![payment(1, root_a)], 301));
    assert!(matches!(
        x.apply_block(&a6),
        Err(AgcStateError::Payment { reason: RejectReason::NullifierAlreadySpent, .. })
    ));

    // Branch B does not contain it; after the reorg it is unspent, and spending it is accepted.
    let b5 = build(&mut y, Build::new(Vec::new(), 400));
    y.apply_block(&b5).unwrap();
    reorg_in_tests(&mut x, 4, std::slice::from_ref(&b5)).unwrap();
    assert!(!x.nullifiers().unwrap().contains(&spend.nullifier).unwrap(), "spent only on the abandoned branch: free again");
    let root_b = root_now(&x);
    let b6 = build(&mut x, Build::new(vec![payment(1, root_b)], 401));
    x.apply_block(&b6).expect("spendable again");
}

#[test]
fn agc_state_rewinding_to_genesis_is_a_fresh_chain_at_height_zero_and_reapplying_matches() {
    let mut x = started(ModelCheck::default());
    let fresh = started(ModelCheck::default());
    let blocks = extend(&mut x, 5, 10);
    x.rewind_to(0).unwrap();
    assert_same_rows(&x.snapshot().unwrap(), &fresh.snapshot().unwrap(), "byte-identical to a chain that only has its genesis");
    assert!(matches!(x.rewind_to(0), Err(AgcStateError::CannotRewindForward { .. })));
    for b in &blocks {
        x.apply_block(b).unwrap();
    }
    assert_eq!(x.tip_height().unwrap(), Some(5));
    // The Monero seed index went with the blocks and came back with them.
    let seed = MoneroPowData::from_header(&AgcHeaderView::new(&blocks[0].header, NET), &rules()).unwrap().randomx_key.to_vec();
    assert_eq!(x.seed_first_seen_height(&seed).unwrap(), Some(1));
    x.rewind_to(0).unwrap();
    assert_eq!(x.seed_first_seen_height(&seed).unwrap(), None, "never seen is not 'first seen at 0'");
}

// ---- determinism and the crash test ----------------------------------------------------------------------------

#[test]
fn agc_state_two_independently_built_states_given_the_same_blocks_are_byte_identical() {
    let mut a = started(ModelCheck::default());
    let blocks = {
        let mut v = Vec::new();
        for h in 1..=12u64 {
            let root = root_now(&a);
            let payments = if h >= 4 { vec![payment(h, root), payment(h + 100, root)] } else { Vec::new() };
            let b = build(&mut a, Build::new(payments, h));
            a.apply_block(&b).unwrap();
            v.push(b);
        }
        v
    };
    let mut b = started(ModelCheck::default());
    let dir = tempfile::tempdir().unwrap();
    let mut c: AgcChainState<ModelCheck> = AgcChainState::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        randomx(),
    )
    .unwrap();
    c.apply_genesis().unwrap();
    for blk in &blocks {
        b.apply_block(blk).unwrap();
        c.apply_block(blk).unwrap();
    }
    assert_same_rows(&a.snapshot().unwrap(), &b.snapshot().unwrap(), "two in-memory states");
    assert_same_rows(&a.snapshot().unwrap(), &c.snapshot().unwrap(), "in-memory and LMDB: the same bytes");
    assert_eq!(fingerprint(&a), fingerprint(&c));

    // A restart from disk finds the same state.
    let snapshot = c.snapshot().unwrap();
    drop(c);
    let c2: AgcChainState<ModelCheck> = AgcChainState::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        randomx(),
    )
    .unwrap();
    assert_same_rows(&c2.snapshot().unwrap(), &snapshot, "a restart finds the same rows");
    assert_eq!(c2.tip().unwrap(), a.tip().unwrap());
    assert_eq!(c2.note_root().unwrap(), a.note_root().unwrap());
    assert_eq!(c2.widths().unwrap().effective_median().unwrap(), a.widths().unwrap().effective_median().unwrap());
}

fn reopen(dir: &std::path::Path) -> AgcChainState<ModelCheck> {
    AgcChainState::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        randomx(),
    )
    .unwrap()
}

/// **The crash test (D-50).** A fault is injected at *every* write index of an apply, across every table, and after each
/// the process "restarts" (the environment is closed and reopened from disk): the state is exactly the pre-block state,
/// never between. Then the same block applies for real, and the fault is injected at every write index of **every batch of
/// a multi-block rewind**: a rewind is one atomic batch per block (D-53), so a crash anywhere in it leaves the chain at a
/// block boundary, with every engine at that block. The block carries payments, so every table is written: the tree's
/// cells, tag fields, tag index and journal, the root window, the nullifiers and their per-height index, the widths and the
/// chain index.
///
/// The size of each batch is learned from an in-memory twin that does the same thing, so every fault index is inside its
/// batch (`inject_fault_at` refuses an index that could never fire).
#[test]
fn agc_state_a_fault_at_every_write_index_of_an_apply_and_of_a_rewind_leaves_the_pre_state_or_the_post_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = reopen(dir.path());
    s.apply_genesis().unwrap();
    extend(&mut s, 3, 10);
    let pre = fingerprint(&s);
    let pre_rows = s.snapshot().unwrap();
    let root = root_now(&s);
    // Both payments owe something, to two different cities, so the counters table is written too (Story 2.7).
    let block = build(&mut s, Build::new(vec![owing(1, root, 5, 123), owing(2, root, 9, 456)], 77));

    // The twin: the same three blocks and the same fourth, in memory, to learn the batch sizes.
    let mut twin = started(ModelCheck::default());
    extend(&mut twin, 3, 10);
    let n = twin.apply_block(&block).unwrap().writes;
    assert!(n > 50, "the block's batch is the whole block, not one table: {n} writes");

    for i in 0..=n {
        s.inject_fault_at(Some(i));
        assert!(s.apply_block(&block).is_err(), "a fault at write {i} must fail the apply");
        // A restart: drop the state, reopen from disk.
        drop(s);
        s = reopen(dir.path());
        assert_eq!(fingerprint(&s), pre, "a fault at write {i} left the state between");
    }
    let applied = s.apply_block(&block).expect("with no fault the block lands");
    assert_eq!(applied.writes, n);
    let post = fingerprint(&s);
    let post_rows = s.snapshot().unwrap();
    assert_ne!(post, pre);
    // Which tables the committed batch touched: every one the block writes.
    let before: std::collections::BTreeSet<_> = pre_rows.iter().map(|(t, k, v)| (*t, k.clone(), v.clone())).collect();
    let tables_hit: std::collections::BTreeSet<_> = post_rows
        .iter()
        .filter(|(t, k, v)| !before.contains(&(*t, k.clone(), v.clone())))
        .map(|(t, _, _)| *t)
        .collect();
    for t in AgcTable::ALL {
        if t == AgcTable::CityRoster || t == AgcTable::CityKeys || t == AgcTable::Foundation {
            // Write-once (D-16, D-45 item 4, Story 8.3): the roster, the city keys and the Foundation account are written by the
            // genesis batch and by no block's batch, so a block that hit any of them would be the bug.
            assert!(!tables_hit.contains(&t), "no block's batch may write {}", t.name());
        } else {
            assert!(tables_hit.contains(&t), "the block's one batch must write {}", t.name());
        }
    }
    // A restart after the commit: the post-state, exactly.
    drop(s);
    s = reopen(dir.path());
    assert_eq!(fingerprint(&s), post);

    // The rewind of every block back to the genesis: four batches. What each leaves behind comes from the twin, which
    // rewinds one block at a time and records the state after each and the size of each batch.
    twin.hooks.batches.clear();
    let mut expected = vec![fingerprint(&twin)];
    for _ in 0..4 {
        let to = twin.tip_height().unwrap().unwrap() - 1;
        twin.rewind_to(to).unwrap();
        expected.push(fingerprint(&twin));
    }
    let sizes = twin.hooks.batches.clone();
    assert_eq!(sizes.len(), 4, "one atomic batch per block");
    assert!(sizes.iter().all(|w| *w > 8), "each batch spans the tables ({sizes:?})");
    assert_eq!(expected[0], post);

    for (k, size) in sizes.iter().enumerate() {
        for i in 0..=*size {
            s.inject_fault_at(Some(i));
            assert!(s.rewind_to(0).is_err(), "rewind block {k}, write {i}");
            drop(s);
            s = reopen(dir.path());
            assert_eq!(fingerprint(&s), expected[k], "a fault at write {i} of rewind batch {k} left the state between");
        }
        let to = s.tip_height().unwrap().unwrap() - 1;
        s.rewind_to(to).unwrap();
        assert_eq!(fingerprint(&s), expected[k + 1], "block {k} undone, byte for byte");
    }
    drop(s);
    s = reopen(dir.path());
    assert_eq!(fingerprint(&s), expected[4]);
    drop(s);

    // A fault in a *later* batch of one multi-block rewind: the earlier blocks are really gone, the chain sits at the
    // last block boundary reached, and it is a valid state (it equals a chain that only ever held those blocks).
    let mut m = reopen_fresh_with_blocks(dir.path());
    let top = m.tip_height().unwrap().unwrap();
    m.inject_fault_in_batch(2, Some(5));
    assert!(m.rewind_to(0).is_err());
    drop(m);
    let m = reopen(dir.path());
    assert_eq!(m.tip_height().unwrap(), Some(top - 2), "two batches committed, the third failed");
    let mut fresh = started(ModelCheck::default());
    extend(&mut fresh, top - 2, 10);
    assert_eq!(fingerprint(&m), fingerprint(&fresh), "and the state equals a fresh build of that shorter chain");
}

/// A second LMDB directory is not needed: the store at `dir` is at the genesis after the loop above, so this refills it with
/// the same four blocks the loop used and returns the state.
fn reopen_fresh_with_blocks(dir: &std::path::Path) -> AgcChainState<ModelCheck> {
    let mut s = reopen(dir);
    extend(&mut s, 4, 10);
    s
}

/// A fault during the genesis leaves the empty store, or the genesis, never between.
#[test]
fn agc_state_a_fault_at_every_write_index_of_the_genesis_leaves_the_empty_store_or_the_genesis() {
    let mut twin = mem_state(ModelCheck::default());
    let n = twin.apply_genesis().unwrap().writes;
    assert!(n > 3, "the genesis writes the tree, the root window, the nullifier index and the record ({n})");
    for i in 0..=n {
        let dir = tempfile::tempdir().unwrap();
        let mut s = reopen(dir.path());
        let empty = fingerprint(&s);
        s.inject_fault_at(Some(i));
        assert!(s.apply_genesis().is_err(), "a fault at write {i}");
        drop(s);
        let mut s = reopen(dir.path());
        assert_eq!(fingerprint(&s), empty, "a fault at write {i} left a half genesis");
        assert!(s.tip().unwrap().is_none());
        s.apply_genesis().expect("and the genesis then applies");
        assert_eq!(fingerprint(&s), fingerprint(&twin));
    }
}

/// A fault in the first apply after a reorg's rewind: the chain is left at the fork point (a valid state), the new branch's
/// first block has not landed, and the caller can retry or restore.
#[test]
fn agc_state_a_fault_between_a_reorgs_rewind_and_its_first_apply_leaves_the_fork_point() {
    let (mut x, mut y, common) = two_states_sharing(6);
    let at_fork = fingerprint(&x);
    let branch_a = extend(&mut x, 3, 100);
    let branch_b = extend(&mut y, 3, 200);
    let mut twin = started(ModelCheck::default());
    for b in &common {
        twin.apply_block(b).unwrap();
    }
    let n = twin.apply_block(&branch_b[0]).unwrap().writes;
    let depth = 3;
    for i in 0..=n {
        // The rewind is `depth` batches; the next one is the first apply of the new branch.
        x.inject_fault_in_batch(depth, Some(i));
        assert!(reorg_in_tests(&mut x, 6, &branch_b).is_err(), "a fault at write {i} of the first new block");
        assert_eq!(x.tip_height().unwrap(), Some(6), "the chain sits at the fork point");
        assert_eq!(fingerprint(&x), at_fork, "write {i}: and every engine with it");
        // Put the abandoned branch back, as the caller owns doing.
        for b in &branch_a {
            x.apply_block(b).unwrap();
        }
    }
    reorg_in_tests(&mut x, 6, &branch_b).expect("with no fault the reorg completes");
    assert_eq!(fingerprint(&x), fingerprint(&y));
}

/// **The production recovery path, with no reopen.** A storage failure at commit does not restart the node: `apply_block`
/// returns `Err` and the same state object must carry on. `reload()` rebuilds the engines from disk, so the live state is
/// the pre-block state and the next block lands at the right height. (A `reload` that did not replace the engines would
/// leave the tree, the windows and the sets a block ahead of disk and this test's fingerprint would show it.)
#[test]
fn agc_state_a_commit_failure_recovers_the_live_state_without_a_reopen_and_the_next_block_lands() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 4, 10);
    let pre = fingerprint(&s);
    let root = root_now(&s);
    let block = build(&mut s, Build::new(vec![payment(1, root), payment(2, root)], 77));
    let n = {
        let mut twin = started(ModelCheck::default());
        extend(&mut twin, 4, 10);
        twin.apply_block(&block).unwrap().writes
    };
    for i in [0, 1, n / 2, n - 1, n] {
        s.inject_fault_at(Some(i));
        let err = s.apply_block(&block).expect_err("the commit fails");
        assert!(matches!(err, AgcStateError::Store(_)), "{err:?}");
        assert_eq!(fingerprint(&s), pre, "the live state, not a reopened one, equals the pre-block state (fault {i})");
        assert_eq!(s.tip_height().unwrap(), Some(4));
        assert_eq!(s.notes().unwrap().tip_height(), Some(4), "the in-memory tree is back at the pre-block height");
    }
    // The very next block is applied on the live state, and lands at the right height with the right roots.
    let applied = s.apply_block(&block).expect("the block now lands");
    assert_eq!(applied.height, 5);
    let mut twin = started(ModelCheck::default());
    extend(&mut twin, 4, 10);
    twin.apply_block(&block).unwrap();
    assert_eq!(fingerprint(&s), fingerprint(&twin), "byte for byte what a state that never failed holds");
    // And a rewind through the recovered state works too.
    s.rewind_to(3).unwrap();
    assert_eq!(s.tip_height().unwrap(), Some(3));
}

/// A failed `reload()` poisons the state: every later `apply_*`, `rewind_to` and `reorg` refuses for good, and nothing is
/// committed again. (Before D-53 it kept the old in-memory engines over a store that no longer matched them, returned `Err`,
/// and the caller carried on.)
#[test]
fn agc_state_a_failed_reload_poisons_the_state_and_every_later_call_refuses() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 4, 10);
    let root = root_now(&s);
    let block = build(&mut s, Build::new(vec![payment(1, root)], 77));
    let next = build(&mut s, Build::new(Vec::new(), 78));
    let rows = s.snapshot().unwrap();

    s.inject_fault_at(Some(0));
    s.hooks.fail_reload = true;
    let err = s.apply_block(&block).expect_err("the commit fails and so does the rebuild");
    assert!(matches!(err, AgcStateError::Poisoned(_)), "{err:?}");

    assert!(matches!(s.apply_block(&next), Err(AgcStateError::Poisoned(_))));
    assert!(matches!(s.apply_block_bytes(&next.to_bytes().unwrap()), Err(AgcStateError::Poisoned(_))));
    assert!(matches!(s.rewind_to(1), Err(AgcStateError::Poisoned(_))));
    assert!(matches!(reorg_in_tests(&mut s, 3, std::slice::from_ref(&next)), Err(AgcStateError::Poisoned(_))));
    assert!(matches!(
        s.preview_block(&CoinbaseOutput::new(small(1), tag(1)).unwrap(), &[], 1_000),
        Err(AgcStateError::Poisoned(_))
    ));
    // Nothing of the block was committed. The one thing that was is the DURABLE POISON MARKER (DW-127): the poison survives a
    // restart, which is the point of it.
    let after = s.staged.snapshot().unwrap();
    let (marker, rest): (Vec<_>, Vec<_>) =
        after.into_iter().partition(|(t, k, _)| *t == AgcTable::Chain && k == &META_POISON.to_vec());
    assert_eq!(rest, rows, "nothing but the poison marker was committed after the failure");
    assert_eq!(marker.len(), 1, "the poison is durable: the marker is in the store");
}

/// A poisoned staging lock (a panic while a block was half staged) poisons the state too: the half block is discarded and
/// never committed (D-53: it used to be recovered with `into_inner()` and committed).
#[test]
fn agc_state_a_poisoned_staging_lock_poisons_the_state_and_the_half_block_is_never_committed() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let next = build(&mut s, Build::new(Vec::new(), 78));
    let rows = s.snapshot().unwrap();
    s.staged.poison_for_test();
    assert!(matches!(s.apply_block(&next), Err(AgcStateError::Poisoned(_))));
    assert!(matches!(s.rewind_to(1), Err(AgcStateError::Poisoned(_))));
    assert_eq!(s.staged.snapshot_of_broken().unwrap(), rows, "the half block never reached the committed rows");
}

// ---- the validator with the stand-in verification step (Story 14.8) -------------------------------------------------

pub(super) mod standin {
    use super::*;
    use crate::{chain_storage::poseidon2::{Poseidon2, TAG_NOTE_ASCII, TAG_PK_ASCII}, validation::payment::PaymentValidator};

    /// A state whose payment check is the real `PaymentValidator` with the TEST-ONLY stand-in verification step: every cheap check, the ordering and the
    /// blame are the real validator's; only the SNARK is replaced by "the proof is the stand-in proof of this statement" (`PaymentTransaction::sealed_standin`).
    pub(super) fn standin_state() -> AgcChainState<PaymentValidator> {
        AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), PaymentValidator::standin(), randomx()).expect("open")
    }

    fn hasher() -> Poseidon2 {
        Poseidon2::new().expect("hasher")
    }

    /// `pk = H(TAG_PK, sk)`.
    pub(super) fn pk_of(sk: &Field) -> Field {
        hasher().sponge(&[crate::chain_storage::poseidon2::tag(TAG_PK_ASCII), *sk]).unwrap()
    }

    /// `H(TAG_NOTE, pk, amount, r, stamp)`.
    pub(super) fn note_of(pk: &Field, amount: u64, r: &Field, stamp: u32) -> Field {
        hasher()
            .sponge(&[crate::chain_storage::poseidon2::tag(TAG_NOTE_ASCII), *pk, small(amount), *r, small(u64::from(stamp))])
            .unwrap()
    }

    /// `H(TAG_NULLIFIER, sk, commitment, r)` (Story 24.7a): `r` is the note's own blinding.
    pub(super) fn nullifier_of(sk: &Field, commitment: &Field, r: &Field) -> Field {
        hasher().nullifier(sk, commitment, r).unwrap()
    }

    /// The demurrage `owed` on `amount` at `age`: the reference model's, with the frozen table's `k`.
    pub(super) fn honest_owed(amount: u64, age: u32) -> u64 {
        let k = crate::validation::k_table_for_test().k(age);
        u64::try_from(phase1_math::owed(u128::from(amount), k)).expect("owed <= amount")
    }

    /// A miner key: `sk` and `pk = H(TAG_PK, sk)`.
    pub(super) fn miner(n: u64) -> ([u8; 32], Field) {
        let sk = small(5_000 + n);
        (sk, pk_of(&sk))
    }

    pub(super) fn build_with_pk<V: PaymentCheck>(s: &mut AgcChainState<V>, pk: Field, payments: Vec<PaymentTransaction>) -> AgcBlock {
        let cb = CoinbaseOutput::new(pk, tag(9)).expect("canonical pk");
        let preview = s.preview_block(&cb, &payments, 1_000).expect("preview");
        let mut header = header_for(s, preview.note_root, preview.body_root);
        mine(&mut header, false);
        AgcBlock { header, body: AgcBlockBody { coinbase: Some(cb), payments, ..Default::default() } }
    }

    /// The same, **without** the preview's judgement: a block the state must refuse (a bad proof, a spent nullifier, an old
    /// root), which the preview would otherwise refuse first.
    pub(super) fn build_with_pk_unchecked<V: PaymentCheck>(
        s: &mut AgcChainState<V>,
        pk: Field,
        payments: Vec<PaymentTransaction>,
    ) -> AgcBlock {
        let cb = CoinbaseOutput::new(pk, tag(9)).expect("canonical pk");
        let tip = s.tip().unwrap().expect("a tip");
        let body = AgcBlockBody { coinbase: Some(cb), payments, ..Default::default() };
        let matured = s.matured_coinbase(tip.height + 1).expect("matured");
        let leaves = body.note_leaves_for_network(NET, tip.height + 1, matured.as_ref()).expect("leaves");
        let (note_root, body_root) = s.stage_roots(&tip, &body, &leaves, 0).expect("roots");
        let mut header = header_for(s, note_root, body_root);
        mine(&mut header, false);
        AgcBlock { header, body }
    }

    /// A payment spending leaf `index` of the chain's own tree: a coinbase note this miner mined, whose opening is public to the
    /// miner (`sk`, the derived `amount`, `r = height`, `stamp = epoch_at_height`). Everything public is computed the way the wallet will, from the chain's
    /// own tree path. It carries the stand-in proof of its own statement (it verifies under `PaymentValidator::standin()` and nowhere else).
    pub(super) fn spend_coinbase<V: PaymentCheck>(s: &AgcChainState<V>, sk: Field, mined_at: u64, index: u64, salt: u64) -> PaymentTransaction {
        unsealed_spend_coinbase(s, sk, mined_at, index, salt).sealed_standin()
    }

    /// The same, with an EMPTY proof (a test that seals it itself, or never verifies it).
    pub(super) fn unsealed_spend_coinbase<V: PaymentCheck>(s: &AgcChainState<V>, sk: Field, mined_at: u64, index: u64, salt: u64) -> PaymentTransaction {
        let cb = s.record(mined_at).unwrap().unwrap().coinbase.unwrap();
        let pk = pk_of(&sk);
        assert_eq!(pk, cb.pk);
        let amount = cb.amount;
        let stamp = phase1_math::epoch_at_height_in(mined_at, s.blocks_per_epoch());
        let c_in = note_of(&pk, amount, &small(mined_at), stamp);
        // Story 16.38: `index` counts the coinbase notes in the tree in order (the caller's old numbering); leaf 0 is the network's first leaf, so the note is one leaf later.
        assert_eq!(s.notes().unwrap().commitment(index + 1).unwrap(), Some(c_in), "leaf {} is block {mined_at}'s coinbase note", index + 1);
        let epoch = phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, s.blocks_per_epoch());
        let age = epoch - stamp;
        let owed = honest_owed(amount, age);
        let (fee, v) = (1_000_000u64, 400_000_000_000u64);
        let change = amount - owed - fee - v;
        let (to_pk, r_to, r_chg) = (small(8_000 + salt), small(9_000 + salt), small(9_500 + salt));
        PaymentTransaction {
            root: s.note_root().unwrap(),
            epoch,
            city: 12,
            fee,
            owed,
            nullifier: nullifier_of(&sk, &c_in, &small(mined_at)),
            out0: note_of(&to_pk, v, &r_to, epoch),
            out1: note_of(&pk, change, &r_chg, epoch),
            carried: PairCarried {
                ct0: std::array::from_fn(|i| (i as u64 + salt) as u8),
                tag0: view_tag(salt),
                ct1: std::array::from_fn(|i| (i as u64 * 3 + salt) as u8),
                tag1: view_tag(salt + 1),
                trailer: None,
            },
            proof: Vec::new(),
        }
    }

    /// The validator through the state: a valid block of two payments against **one** root; a bad proof refused with nothing changed; a
    /// double spend across blocks; an old root; and an un-spend after a reorg. (The stand-in replaces only the SNARK: the REAL verifier does the same
    /// on real payments in `tests/story_14_8.rs`.)
    #[test]
    fn agc_state_standin_two_payments_against_one_root_a_bad_proof_a_double_spend_and_an_unspend() {
        let mut s = standin_state();
        s.apply_genesis().unwrap();
        let (sk1, pk1) = miner(1);
        let (sk2, pk2) = miner(2);
        for pk in [pk1, pk2] {
            let b = build_with_pk(&mut s, pk, Vec::new());
            s.apply_block(&b).unwrap();
        }
        // Heights 3 and 4 mature blocks 1 and 2: leaves 1 and 2 are the two miners' notes (leaf 0 is the network's first leaf, Story 16.38).
        for _ in 0..2 {
            let b = build_with_pk(&mut s, small(1), Vec::new());
            s.apply_block(&b).unwrap();
        }
        assert_eq!(s.notes().unwrap().next_index(), 3);
        let p1 = spend_coinbase(&s, sk1, 1, 0, 1);
        let p2 = spend_coinbase(&s, sk2, 2, 1, 2);
        assert_eq!(p1.root, p2.root, "both against one root");

        // A bad proof (a flipped byte): rejected by name, and every engine is untouched.
        let mut bad = p2.clone();
        bad.proof[agc_plonk_verifier::SCALAR_OFFSETS[2] + 31] ^= 0x01; // a scalar slot: the stand-in judges the scalars and ignores the point slots
        let rejected = build_with_pk_unchecked(&mut s, small(3), vec![p1.clone(), bad]);
        assert_rejected_and_unchanged(&mut s, &rejected, "a bad proof", |e| {
            matches!(e, AgcStateError::Payment { index: 1, reason: RejectReason::ProofVerificationFailed })
        });
        // A proof that does not verify: a ciphertext the proof's digest does not cover.
        let mut bad_ct = p2.clone();
        bad_ct.carried.ct1[0] ^= 0xFF;
        let rejected = build_with_pk_unchecked(&mut s, small(3), vec![bad_ct]);
        assert_rejected_and_unchanged(&mut s, &rejected, "a proof that does not verify", |e| {
            matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::ProofVerificationFailed })
        });
        // The same for each tag (Story 24.7a: the trailer, when present, is bound by the digest too).
        for tweak in [
            (|t: &mut PaymentTransaction| t.carried.tag0[0] ^= 1) as fn(&mut PaymentTransaction),
            |t| t.carried.tag1[0] ^= 1,
        ] {
            let mut bad = p2.clone();
            tweak(&mut bad);
            let rejected = build_with_pk_unchecked(&mut s, small(3), vec![bad]);
            assert_rejected_and_unchanged(&mut s, &rejected, "a statement byte the proof does not cover", |e| {
                matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::ProofVerificationFailed })
            });
        }

        // The valid block: both land.
        let tip_before = s.tip_height().unwrap().unwrap();
        let block = build_with_pk(&mut s, small(3), vec![p1.clone(), p2.clone()]);
        // The weight is the canonical length: framing plus 751 B a payment.
        assert_eq!(block.encoded_len().unwrap(), block.to_bytes().unwrap().len());
        let applied = s.apply_block(&block).expect("two payments against one root");
        assert_eq!(applied.leaves_appended, 1 + 4);
        assert_eq!(s.tip_height().unwrap(), Some(tip_before + 1));
        assert!(s.nullifiers().unwrap().contains(&p1.nullifier).unwrap() && s.nullifiers().unwrap().contains(&p2.nullifier).unwrap());

        // A double spend across blocks: the same payment again, its root still in the window.
        let again = build_with_pk_unchecked(&mut s, small(4), vec![p1.clone()]);
        assert_rejected_and_unchanged(&mut s, &again, "a double spend", |e| {
            matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::NullifierAlreadySpent })
        });

        // An old root: after the window has passed the tree's old root, a payment citing it is rejected by the root check,
        // long before any proof is looked at (a garbage proof is enough).
        let old_root = p1.root;
        for _ in 0..=ROOT_WINDOW_LEN {
            let b = build_with_pk(&mut s, small(5), Vec::new());
            s.apply_block(&b).unwrap();
        }
        let mut stale = payment(9, old_root);
        stale.proof = proof_of(0);
        // The epoch check (N-2) runs before the root check, so the stale payment claims the epoch the next block is in.
        stale.epoch = phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, s.blocks_per_epoch());
        let b = build_with_pk_unchecked(&mut s, small(6), vec![stale]);
        assert_rejected_and_unchanged(&mut s, &b, "an old root", |e| {
            matches!(e, AgcStateError::Payment { reason: RejectReason::RootNotInWindow, .. })
        });

        // Un-spend: rewind past the block that spent p1 and p2, and the same payment spends again, on a different
        // block of a different branch.
        s.rewind_to(tip_before).unwrap();
        assert!(!s.nullifiers().unwrap().contains(&p1.nullifier).unwrap());
        let other = build_with_pk(&mut s, small(7), vec![p1.clone()]);
        s.apply_block(&other).expect("a nullifier spent only on the abandoned branch is spendable again");
        assert!(s.nullifiers().unwrap().contains(&p1.nullifier).unwrap());
    }

    /// **`Error::Internal` is the node's fault on the block path** (Story 14.8; the property `agc_state_a_vk_failure_reached_through_body_root_is_this_nodes_fault_and_never_the_blocks`
    /// and Story 13.2's `a_block_carrying_one_is_listed_and_its_sender_blamed` pinned for the old child): the SAME block a healthy node accepts is refused by a node whose verifier
    /// faults, with `VerifierUnavailable`; that is this node's fault, never the block's, so it is NOT put on the bad-block list, changes no state, and the block is accepted
    /// afterwards by a node whose verifier works. An ordinary bad proof, by contrast, is the block's fault and is listed.
    #[test]
    fn agc_state_a_faulting_verifier_is_this_nodes_fault_and_the_block_is_never_listed() {
        let mut healthy = standin_state();
        let mut faulty = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), PaymentValidator::faulting(), randomx()).expect("open");
        healthy.apply_genesis().unwrap();
        faulty.apply_genesis().unwrap();
        let (sk1, pk1) = miner(1);
        // The same prefix on both (no payment in it, so no verification): block 1 pays miner 1, then three blocks to mature it.
        let mut prefix = vec![build_with_pk(&mut healthy, pk1, Vec::new())];
        healthy.apply_block(&prefix[0]).unwrap();
        for _ in 0..3 {
            let b = build_with_pk(&mut healthy, small(1), Vec::new());
            healthy.apply_block(&b).unwrap();
            prefix.push(b);
        }
        for b in &prefix {
            faulty.apply_block(b).expect("a block with no payment never reaches the verifier");
        }
        let p1 = spend_coinbase(&healthy, sk1, 1, 0, 1);
        let block = build_with_pk(&mut healthy, small(3), vec![p1.clone()]);

        let listed = faulty.bad_blocks().len();
        let before = fingerprint(&faulty);
        let err = faulty.apply_block(&block).expect_err("a faulting verifier accepts nothing");
        assert!(matches!(&err, AgcStateError::Payment { index: 0, reason: RejectReason::VerifierUnavailable(_) }), "{err:?}");
        assert!(!err.is_the_blocks_fault(), "a verifier fault is not a verdict on the block");
        assert!(err.is_this_nodes_fault(), "it is this node's");
        assert_eq!(faulty.bad_blocks().len(), listed, "the block is not bad-listed");
        assert_eq!(fingerprint(&faulty), before, "and nothing moved");

        // A bad proof, for contrast, IS the block\'s fault (a scalar flipped: the stand-in judges the scalars), and a healthy node lists it.
        let mut bad = p1.clone();
        bad.proof[agc_plonk_verifier::SCALAR_OFFSETS[2] + 31] ^= 1;
        let rejected = build_with_pk_unchecked(&mut healthy, small(4), vec![bad]);
        let e = healthy.apply_block(&rejected).expect_err("a bad proof");
        assert!(matches!(&e, AgcStateError::Payment { reason: RejectReason::ProofVerificationFailed, .. }), "{e:?}");
        assert!(e.is_the_blocks_fault() && !e.is_this_nodes_fault(), "{e:?}");

        // The block is good: a node whose verifier works accepts it.
        healthy.apply_block(&block).expect("the same block is accepted by a healthy node");
    }
}

// ---- D-53: cost, judgement before the first write, and the rules the suite could not see -------------------------

/// A store that counts reads per table and writes in total, over the in-memory store.
struct CountingStore {
    inner: MemAtomicStore,
    reads: std::sync::Arc<std::sync::Mutex<std::collections::BTreeMap<AgcTable, u64>>>,
    writes: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl crate::chain_storage::atomic::AtomicStore for CountingStore {
    fn get(&self, table: AgcTable, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        *self.reads.lock().unwrap().entry(table).or_default() += 1;
        self.inner.get(table, key)
    }

    fn seek_prefix(&self, table: AgcTable, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
        *self.reads.lock().unwrap().entry(table).or_default() += 1;
        self.inner.seek_prefix(table, prefix, from)
    }

    fn commit_batch(&mut self, ops: &[crate::chain_storage::atomic::StagedOp]) -> Result<(), StoreError> {
        self.writes.fetch_add(ops.len() as u64, std::sync::atomic::Ordering::Relaxed);
        self.inner.commit_batch(ops)
    }

    fn inject_fault_in_batch(&mut self, batches_to_skip: usize, index: Option<usize>) {
        self.inner.inject_fault_in_batch(batches_to_skip, index);
    }

    fn snapshot(&self) -> Result<Vec<crate::chain_storage::atomic::Row>, StoreError> {
        self.inner.snapshot()
    }
}

/// **The cost bound, measured through `AgcChainState::apply_block`** (the AC reads "when each is applied"; the earlier
/// measurement drove `BlockWidthWindows::push` directly and never built a state, so a `reload()` added to the end of a
/// successful apply, which rebuilds the windows from every stored height, reopened DW-71 invisibly). The store reads of the
/// width windows per apply are bounded by two (the entries leaving each window) at every height, including past the point
/// where the short window drops real entries; the root window's by the payments it checks; and a final run of wide blocks
/// costs the width tables exactly what narrow ones did. A `reload()` at the end of an apply reads every stored width: this
/// fails at once.
#[test]
fn agc_state_per_block_store_operations_through_apply_block_do_not_grow_with_the_window() {
    let reads = std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeMap::new()));
    let writes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let store = CountingStore { inner: MemAtomicStore::new(), reads: reads.clone(), writes: writes.clone() };
    let mut s: AgcChainState<ModelCheck> =
        AgcChainState::open_with(NET, rules(), Box::new(store), ModelCheck::default(), randomx()).unwrap();
    s.apply_genesis().unwrap();

    let per_apply = |s: &mut AgcChainState<ModelCheck>, payments: usize, key: u64| {
        let root = root_now(s);
        let ps: Vec<_> = (0..payments as u64).map(|i| payment(key * 1_000 + i, root)).collect();
        let b = build(s, Build::new(ps, key));
        let before = reads.lock().unwrap().clone();
        let w0 = writes.load(std::sync::atomic::Ordering::Relaxed);
        let applied = s.apply_block(&b).expect("a valid block");
        let after = reads.lock().unwrap().clone();
        let delta = |t: AgcTable| after.get(&t).copied().unwrap_or(0) - before.get(&t).copied().unwrap_or(0);
        let total: u64 = AgcTable::ALL.iter().map(|t| delta(*t)).sum();
        assert_eq!(writes.load(std::sync::atomic::Ordering::Relaxed) - w0, applied.writes as u64);
        (delta(AgcTable::BlockWidths), delta(AgcTable::Roots), total, applied.writes)
    };

    // `SHORT_WINDOW_BLOCKS` + 15 blocks of three payments (115 at the old 100-block window, 215 at Story 1.25's 200): past the short window, which starts
    // dropping real entries one block after its length. Derived, so a change of the window keeps the premise (a literal 115 stopped being "past" at 200).
    let window = phase1_math::SHORT_WINDOW_BLOCKS;
    let mut late = Vec::new();
    for h in 1..=window + 15 {
        let (width_reads, root_reads, total, _writes) = per_apply(&mut s, 3, h);
        assert!(width_reads <= 2, "height {h}: the width windows read {width_reads} rows; at most the two entries leaving");
        assert!(root_reads <= 3 + 2, "height {h}: the root window read {root_reads} rows for 3 payments");
        // Story 8.7a: localnet's epoch is 10 blocks, so every tenth block is a boundary, which is the one block that legitimately
        // rewrites every city row (`open_epoch_all`, DW-187). It is not what this test measures, so it is left out of the sample.
        if h >= window + 5 && h % EPOCH_LEN != 0 {
            late.push(total);
        }
    }
    // Wide blocks (50 payments, above the 27,230-byte median): the width tables cost exactly what narrow blocks did.
    for h in window + 16..=window + 18 {
        let (width_reads, root_reads, _total, _writes) = per_apply(&mut s, 50, h);
        assert!(width_reads <= 2, "height {h}: a wide block read {width_reads} width rows");
        assert!(root_reads <= 50 + 2, "height {h}: {root_reads} root rows for 50 payments: one per payment");
    }
    assert_eq!(s.tip_height().unwrap(), Some(window + 18));
    // The total at the end is the same order as a few blocks earlier: nothing in it scales with height.
    let (min, max) = (late.iter().min().unwrap(), late.iter().max().unwrap());
    assert!(max - min < 80, "per-apply reads vary by position in the tree only ({late:?})");
}

/// The same, for a rewind: one block's undo costs one block's reads whatever the window holds.
#[test]
fn agc_state_a_rewind_costs_per_block_reads_not_per_window_reads() {
    let reads = std::sync::Arc::new(std::sync::Mutex::new(std::collections::BTreeMap::new()));
    let store = CountingStore {
        inner: MemAtomicStore::new(),
        reads: reads.clone(),
        writes: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
    };
    let mut s: AgcChainState<ModelCheck> =
        AgcChainState::open_with(NET, rules(), Box::new(store), ModelCheck::default(), randomx()).unwrap();
    s.apply_genesis().unwrap();
    // `SHORT_WINDOW_BLOCKS` + 20 blocks (120 at the old 100-block window): the short window is full and dropping entries when the rewind undoes the last one.
    let n = phase1_math::SHORT_WINDOW_BLOCKS + 20;
    extend(&mut s, n, 10);
    let before = reads.lock().unwrap().clone();
    s.rewind_to(n - 1).unwrap();
    let after = reads.lock().unwrap().clone();
    let delta = |t: AgcTable| after.get(&t).copied().unwrap_or(0) - before.get(&t).copied().unwrap_or(0);
    assert!(delta(AgcTable::BlockWidths) <= 4, "a one-block rewind read {} width rows", delta(AgcTable::BlockWidths));
    assert!(delta(AgcTable::Roots) <= 4, "and {} root rows", delta(AgcTable::Roots));
}

// ---- rewind: bounded, and one batch per block ------------------------------------------------------------------------

#[test]
fn agc_state_a_rewind_deeper_than_the_cap_is_refused_before_anything_is_staged_and_a_permitted_one_is_a_batch_per_block() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 8, 10);
    s.set_max_rewind_depth(5);
    let pre = fingerprint(&s);
    let batches = s.hooks.batches.len();
    let err = s.rewind_to(2).expect_err("6 blocks deep, cap 5");
    assert!(matches!(err, AgcStateError::RewindTooDeep { depth: 6, max: 5 }), "{err:?}");
    assert_eq!(s.staged.staged_len(), 0, "refused before a single delete was staged");
    assert_eq!(s.hooks.batches.len(), batches, "and before any batch");
    assert_eq!(fingerprint(&s), pre);

    // A rewind at the cap is permitted, and is five atomic batches, each the size of undoing one block alone.
    let mut twin = started(ModelCheck::default());
    extend(&mut twin, 8, 10);
    twin.hooks.batches.clear();
    for h in (3..8).rev() {
        twin.rewind_to(h).unwrap();
    }
    let one_by_one = twin.hooks.batches.clone();
    s.hooks.batches.clear();
    s.rewind_to(3).unwrap();
    assert_eq!(s.hooks.batches, one_by_one, "one atomic batch per block, none holding more than one block's undo");
    assert_eq!(s.hooks.batches.len(), 5);
    assert_eq!(fingerprint(&s), fingerprint(&twin));
}

// ---- reorg: judged before the first write ---------------------------------------------------------------------------

/// Two states at a fork, x on branch A and y on branch B; returns what a test needs.
fn forked(depth_a: u64, depth_b: u64) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>, Vec<AgcBlock>, Fingerprint) {
    let (mut x, mut y, _) = two_states_sharing(6);
    let at_fork = fingerprint(&x);
    let a = extend(&mut x, depth_a, 100);
    let b = extend(&mut y, depth_b, 200);
    (x, a, b, at_fork)
}

#[test]
fn agc_state_a_reorg_is_judged_before_its_first_write() {
    let (mut x, _a, b, _) = forked(3, 3);
    let pre = fingerprint(&x);
    let batches = x.hooks.batches.len();
    let untouched = |x: &AgcChainState<ModelCheck>, what: &str| {
        assert_eq!(fingerprint(x), pre, "{what}: the old branch was not touched");
        assert_eq!(x.hooks.batches.len(), batches, "{what}: no batch was committed");
    };

    // An empty branch.
    assert!(matches!(reorg_in_tests(&mut x, 6, &[]), Err(AgcStateError::EmptyBranch)));
    untouched(&x, "empty");
    // A fork point above the tip.
    assert!(matches!(reorg_in_tests(&mut x, 10, &b), Err(AgcStateError::ForkAboveTip { fork: 10, tip: 9 })));
    untouched(&x, "fork above tip");
    // A first block that does not build on the fork point.
    let mut bad_first = b.clone();
    bad_first[0].header.prev_hash = FixedHash::from([5u8; 32]);
    assert!(matches!(reorg_in_tests(&mut x, 6, &bad_first), Err(AgcStateError::BranchDoesNotChain { index: 0 })));
    untouched(&x, "first block");
    // A later block that does not build on its predecessor (the branch's blocks out of order).
    let mut swapped = b.clone();
    swapped.swap(1, 2);
    assert!(matches!(reorg_in_tests(&mut x, 6, &swapped), Err(AgcStateError::BranchDoesNotChain { index: 1 })));
    untouched(&x, "later block");
    // The wrong height at the fork.
    assert!(matches!(reorg_in_tests(&mut x, 5, &b), Err(AgcStateError::BranchDoesNotChain { index: 0 })));
    untouched(&x, "wrong fork height");
    // A header whose proof of work does not clear its target: the third block of the branch, so two real proofs of work
    // are checked first and none of it is written.
    let mut bad_pow = b.clone();
    bad_pow[2].header.pow = monero_pow_for(&rules(), bad_pow[2].header.height, FixedHash::from([7u8; 32]), &seed_for_height(1), None);
    assert!(matches!(reorg_in_tests(&mut x, 6, &bad_pow), Err(AgcStateError::Header(_))));
    untouched(&x, "proof of work");
    // And the same branch, valid, goes through.
    reorg_in_tests(&mut x, 6, &b).expect("the honest branch");
    assert_eq!(x.tip_height().unwrap(), Some(9));
}

/// The order is depth, then chain, then proof of work: a branch that is too deep **and** wrong in every other way is
/// refused for its depth, which costs nothing, and not for the proof of work, which costs ~10 ms a header.
#[test]
fn agc_state_a_reorg_checks_the_depth_first_then_the_chain_then_the_proof_of_work() {
    let (mut x, _a, b, _) = forked(3, 3);
    x.set_max_rewind_depth(2);
    let pre = fingerprint(&x);
    let mut wrong_everywhere = b.clone();
    wrong_everywhere[0].header.prev_hash = FixedHash::from([5u8; 32]);
    wrong_everywhere[1].header.pow =
        monero_pow_for(&rules(), wrong_everywhere[1].header.height, FixedHash::from([7u8; 32]), &seed_for_height(1), None);
    assert!(matches!(reorg_in_tests(&mut x, 6, &wrong_everywhere), Err(AgcStateError::RewindTooDeep { depth: 3, max: 2 })));
    x.set_max_rewind_depth(MAX_REWIND_DEPTH);
    // Within the cap, the chain is checked before the proof of work: block 0 does not chain, and that is the reason
    // given although block 1's proof of work is also bad.
    assert!(matches!(reorg_in_tests(&mut x, 6, &wrong_everywhere), Err(AgcStateError::BranchDoesNotChain { index: 0 })));
    assert_eq!(fingerprint(&x), pre);
}

// ---- preview: it judges the template as an apply would ---------------------------------------------------------------

#[test]
fn agc_state_preview_judges_the_template_the_way_an_apply_would() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let cb = CoinbaseOutput::new(small(50), tag(50)).unwrap();
    let pre = fingerprint(&s);

    // The byte cap.
    let too_many: Vec<_> = (0..73).map(|i| payment(i, root)).collect();
    assert!(matches!(s.preview_block(&cb, &too_many, 1_000), Err(AgcStateError::OverTheByteCap { .. })));
    // The in-block duplicate scans.
    let (a, mut b) = (payment(1, root), payment(2, root));
    b.nullifier = a.nullifier;
    assert!(matches!(s.preview_block(&cb, &[a.clone(), b], 1_000), Err(AgcStateError::DuplicateNullifierInBlock { index: 1 })));
    let mut dup = payment(3, root);
    dup.out1 = dup.out0;
    assert!(matches!(s.preview_block(&cb, &[dup], 1_000), Err(AgcStateError::DuplicateOutputCommitment { .. })));
    // Every payment through the payment check: a stale root.
    let stale = payment(4, small(31_337));
    assert!(matches!(
        s.preview_block(&cb, &[stale], 1_000),
        Err(AgcStateError::Payment { index: 0, reason: RejectReason::RootNotInWindow })
    ));
    // Fees that cannot cover the width penalty.
    let free: Vec<_> = (0..50)
        .map(|i| {
            let mut p = payment(i, root);
            p.fee = 0;
            p
        })
        .collect();
    assert!(matches!(s.preview_block(&cb, &free, 1_000), Err(AgcStateError::FeesBelowWidthPenalty { .. })));
    assert_eq!(fingerprint(&s), pre, "a refused preview staged nothing that stayed");

    // The weight is the node's own arithmetic over the BODY (Story 17.18: the header is not in the fee weight), and the coinbase is derived
    // from that: the header length the caller said it will mine moves only the whole length, never the penalty or the amount.
    let wide: Vec<_> = (0..50).map(|i| payment(1_000 + i, root)).collect();
    let body_len = AgcBlockBody { coinbase: Some(cb), payments: wide.clone(), ..Default::default() }.encoded_len(0).unwrap() as u128;
    let p1 = s.preview_block(&cb, &wide, 1_000).unwrap();
    let p2 = s.preview_block(&cb, &wide, 10_000).unwrap();
    assert_eq!((p1.block_bytes, p2.block_bytes), (body_len + 1_000, body_len + 10_000));
    assert_eq!((p1.fee_weight, p2.fee_weight), (body_len, body_len));
    assert!(p1.width_penalty > 0);
    assert_eq!((p2.width_penalty, p2.coinbase_amount), (p1.width_penalty, p1.coinbase_amount));
    // And what an apply then derives for a block of exactly that weight is what the preview said.
    let calls_before = check.calls.get();
    assert!(calls_before > 0, "the preview ran the payment check");
    assert_eq!(fingerprint(&s), pre);
    let mut block = build(&mut s, Build::new(wide, 51));
    let real_len = block.encoded_len().unwrap() as u128;
    let want = s.preview_block(&cb_for(&block), &block.body.payments, (real_len - body_len) as usize).unwrap();
    block.header.note_root = want.note_root;
    assert_eq!(want.block_bytes, real_len);
    // What the docstring claims is evaluated here: apply that block and compare what the apply derived with what the preview
    // said (the header's note_root is the same value, so its proof of work still holds).
    let applied = s.apply_block(&block).expect("the previewed block applies");
    assert_eq!(applied.coinbase_amount, want.coinbase_amount, "the coinbase the apply derived is the one the preview said");
    assert_eq!(applied.width_penalty, want.width_penalty, "and the penalty");
    assert_eq!(applied.note_root, want.note_root, "and the note root");
}

fn cb_for(b: &AgcBlock) -> CoinbaseOutput {
    b.body.coinbase.unwrap()
}

// ---- every rejection reason is decided before the first payment is checked --------------------------------------------

/// "Cheap before expensive": each way a block is refused **before** its payments, and for each the payment-check counter is
/// unchanged across the refusal. The list is the matrix's rows that precede payment validation: an unauthenticated header
/// (a height, a `prev_hash`, a proof of work, a nonce, a version, a timestamp past the future limit), the byte cap, a body
/// that is not the one the header commits to (a payment, the coinbase), a block with no coinbase, fees that cannot pay the
/// width penalty, a nullifier twice and three kinds of output commitment twice.
#[test]
fn agc_state_every_refusal_that_precedes_payment_validation_costs_no_payment_check() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 4, 10);
    let root = root_now(&s);
    let p3: Vec<_> = (0..3).map(|i| payment(i, root)).collect();
    let mut reasons: Vec<(&str, AgcBlock, Box<dyn Fn(&AgcStateError) -> bool>)> = Vec::new();

    let mut b = build(&mut s, Build::new(p3.clone(), 50));
    b.header.height += 1;
    reasons.push(("height", b, Box::new(|e| matches!(e, AgcStateError::WrongHeight { .. }))));
    let mut b = build(&mut s, Build::new(p3.clone(), 50));
    b.header.prev_hash = FixedHash::from([9u8; 32]);
    reasons.push(("prev_hash", b, Box::new(|e| matches!(e, AgcStateError::Header(_)))));
    let b = build(&mut s, Build { pow_for_other: true, ..Build::new(p3.clone(), 50) });
    reasons.push(("proof of work", b, Box::new(|e| matches!(e, AgcStateError::Header(_)))));
    let mut b = build(&mut s, Build::new(p3.clone(), 50));
    b.header.nonce = 1;
    reasons.push(("nonce", b, Box::new(|e| matches!(e, AgcStateError::Header(ValidationError::BlockHeaderError(_))))));
    let mut b = build(&mut s, Build::new(p3.clone(), 50));
    b.header.version = 1;
    reasons.push((
        "version",
        b,
        Box::new(|e| matches!(e, AgcStateError::Header(ValidationError::InvalidBlockchainVersion { version: 1 }))),
    ));
    let mut b = build(&mut s, Build::new(p3.clone(), 50));
    let tip_h = s.tip_height().unwrap().unwrap() + 1;
    // `ftl()` is wall-clock; an hour past it cannot drift back inside it while the test runs (hand-run review of 2.6e, pass 2).
    b.header.timestamp = EpochTime::from(rules().consensus_constants(tip_h).ftl().as_u64() + 3_600);
    reasons.push((
        "future time limit",
        b,
        Box::new(|e| {
            matches!(
                e,
                AgcStateError::Header(ValidationError::BlockHeaderError(
                    tari_node_components::blocks::BlockHeaderValidationError::InvalidTimestampFutureTimeLimit
                ))
            )
        }),
    ));
    let b = build(&mut s, Build::unchecked((0..73).map(|i| payment(i, root)).collect(), 50));
    reasons.push(("byte cap", b, Box::new(|e| matches!(e, AgcStateError::OverTheByteCap { .. }))));
    let mut b = build(&mut s, Build::new(p3.clone(), 50));
    b.body.payments[0].city = 5;
    reasons.push(("body_root (a payment)", b, Box::new(|e| matches!(e, AgcStateError::Block(AgcBlockError::BodyRootMismatch)))));
    let mut b = build(&mut s, Build::new(p3.clone(), 50));
    b.body.coinbase = Some(CoinbaseOutput::new(small(51), tag(51)).unwrap());
    reasons.push(("body_root (the coinbase)", b, Box::new(|e| matches!(e, AgcStateError::Block(AgcBlockError::BodyRootMismatch)))));
    let mut b = build(&mut s, Build::new(p3.clone(), 50));
    b.body.coinbase = None;
    reasons.push(("no coinbase", b, Box::new(|e| matches!(e, AgcStateError::Block(_)))));
    let free: Vec<_> = (0..50)
        .map(|i| {
            let mut p = payment(i, root);
            p.fee = 0;
            p
        })
        .collect();
    let b = build(&mut s, Build::unchecked(free, 50));
    reasons.push(("fees below the penalty", b, Box::new(|e| matches!(e, AgcStateError::FeesBelowWidthPenalty { .. }))));
    let (a, mut c) = (payment(1, root), payment(2, root));
    c.nullifier = a.nullifier;
    let b = build(&mut s, Build::unchecked(vec![a, c], 50));
    reasons.push(("nullifier twice", b, Box::new(|e| matches!(e, AgcStateError::DuplicateNullifierInBlock { index: 1 }))));
    let mut p = payment(1, root);
    p.out1 = p.out0;
    let b = build(&mut s, Build::unchecked(vec![p], 50));
    reasons.push(("a payment's two outputs equal", b, Box::new(|e| matches!(e, AgcStateError::DuplicateOutputCommitment { .. }))));
    let (a, mut c) = (payment(2, root), payment(3, root));
    c.out0 = a.out1;
    let b = build(&mut s, Build::unchecked(vec![a, c], 50));
    reasons.push(("two payments' outputs equal", b, Box::new(|e| matches!(e, AgcStateError::DuplicateOutputCommitment { .. }))));
    // The coinbase maturing in the very block being built: block `tip + 1 - M`'s.
    let matured_at = s.tip_height().unwrap().unwrap() + 1 - M;
    let cbm = s.record(matured_at).unwrap().unwrap().coinbase.unwrap();
    let mut hasher = Poseidon2::new().unwrap();
    let note2 = derive_coinbase_note(&mut hasher, &cbm.pk, &cbm.tag_field, u128::from(cbm.amount), matured_at, EPOCH_LEN).unwrap();
    let mut p = payment(4, root);
    p.out0 = *note2.commitment();
    let b = build(&mut s, Build::unchecked(vec![p], 50));
    reasons.push(("an output equal to the maturing coinbase", b, Box::new(|e| matches!(e, AgcStateError::DuplicateOutputCommitment { .. }))));

    assert!(reasons.len() >= 8);
    for (what, block, is_expected) in &reasons {
        let calls = check.calls.get();
        assert_rejected_and_unchanged(&mut s, block, what, |e| is_expected(e));
        assert_eq!(check.calls.get(), calls, "{what}: the payment check was run for a block refused before its payments");
    }
}

// ---- the header rules the suite used to be unable to see --------------------------------------------------------------

fn rules_with(f: impl FnOnce(ConsensusConstantsBuilder) -> ConsensusConstantsBuilder) -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(f(ConsensusConstantsBuilder::new(NET)).build())
        .build()
        .expect("rules")
}

/// LocalNet clamps the difficulty (`min == max`), so with its constants the retarget cannot be seen. This is the same
/// rules with a ceiling: the target is then a real function of the window.
fn rules_unclamped() -> BaseNodeConsensusManager {
    rules_with(|b| {
        b.clear_proof_of_work().add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::min(),
            max_difficulty: Difficulty::from_u64(1 << 40).unwrap(),
            target_time: 60, // Story 19.13 (D-834): AGC's block target (D-805); it was 120.
        })
    })
}

/// A state whose chain index holds `samples` as heights `1..=n` over a real genesis: **no blocks and no proof of work**, so
/// the retarget is tested as the pure arithmetic it is, never through `apply_block` (raising `min_difficulty` instead would
/// make every `mine()` fail and drag RandomX into unit tests).
fn seeded_state(rules: BaseNodeConsensusManager, samples: &[(u64, u64, u64)]) -> AgcChainState<ModelCheck> {
    let mut s: AgcChainState<ModelCheck> =
        AgcChainState::open_with(NET, rules, Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).unwrap();
    s.apply_genesis().unwrap();
    let mut accumulated = s.record(0).unwrap().unwrap().accumulated_difficulty;
    for (i, (timestamp, target, adjusted)) in samples.iter().enumerate() {
        let height = i as u64 + 1;
        accumulated += u128::from(*target);
        let record = ChainRecord {
            hash: [height as u8; 32],
            timestamp: *timestamp,
            target_difficulty: *target,
            adjusted_target: *adjusted,
            generated_after: 0,
            accumulated_difficulty: accumulated,
            block_bytes: 1_000,
            coinbase: None,
            seed: None,
            seed_first_seen: false,
            first_index: 0,
            leaf_count: 0,
            public_notes: Vec::new(),
            two_input_spent: 0,
        };
        s.write_record(height, &record).unwrap();
    }
    // The named bypass of `check_aligned` (D-56 item 13): this fixture writes chain-index records and nothing else, so the
    // engines are (on purpose) not at its height and the post-commit alignment check would rightly refuse it. A grep for
    // `check_aligned` finds the route around it in `commit_unaligned_for_fixture`'s doc.
    s.commit_unaligned_for_fixture().unwrap();
    let last = samples.len() as u64;
    s.tip = Some(Tip { height: last, hash: FixedHash::from([last as u8; 32]) });
    s
}

/// 120 synthetic headers: timestamps with jitter around 60 s (Story 19.13; it was 120 s), targets that vary, adjusted targets that differ from them.
fn synthetic(n: u64) -> Vec<(u64, u64, u64)> {
    (1..=n)
        .map(|h| {
            let timestamp = 1_000_000 + h * 60 + (h * 37 % 41) * 3 / 2;
            let target = 100_000 + (h * 7_919) % 90_000;
            (timestamp, target, target + 1 + (h * 13) % 7)
        })
        .collect()
}

fn by_hand(rules: &BaseNodeConsensusManager, samples: &[(u64, u64, u64)], first: usize) -> AdjustedTarget {
    let tip = samples.len() as u64;
    let mut w = rules.new_target_difficulty(ALGO, tip + 1).unwrap();
    for (t, target, adjusted) in &samples[first..] {
        w.add_back(
            EpochTime::from(*t),
            Difficulty::from_u64(*target).unwrap(),
            Difficulty::from_u64(*adjusted).unwrap(),
        );
    }
    let c = rules.consensus_constants(tip + 1);
    w.calculate_pair(c.min_pow_difficulty(ALGO), c.max_pow_difficulty(ALGO))
}

/// **The difficulty window, pinned.** `next_target` equals a `TargetDifficultyWindow` built by hand from the same
/// triples. It fails if the `add_back` loop is deleted (the target would be an empty window's), and if `target_difficulty`
/// and `adjusted_target` are swapped (the adjusted targets here all differ from the targets, and the LWMA reads both).
#[test]
fn agc_state_next_target_equals_a_hand_built_window_over_the_same_triples() {
    let rules = rules_unclamped();
    let samples = synthetic(120);
    let s = seeded_state(rules.clone(), &samples);
    let tip = s.tip().unwrap().unwrap();
    let got = s.target_for(tip.height, tip.height, &[]).unwrap();
    let capacity = rules.consensus_constants(tip.height + 1).difficulty_block_window() as usize + 1;
    let want = by_hand(&rules, &samples, samples.len() - capacity);
    assert_eq!(got, want, "next_target is the LWMA over the last {capacity} records");

    // It is a real retarget, not a clamp: it differs from the empty window's and from the floor.
    let empty = by_hand(&rules, &samples, samples.len());
    assert_ne!(got.base, empty.base, "an empty window gives a different target: deleting the add_back loop is visible");
    assert_ne!(got.base, Difficulty::min());
    // Swapping the two columns changes the answer, so a swap in `target_for` would be seen.
    let swapped: Vec<_> = samples.iter().map(|(t, a, b)| (*t, *b, *a)).collect();
    assert_ne!(by_hand(&rules, &swapped, samples.len() - capacity), want, "the fixture can tell the two columns apart");
}

/// The extent of the window: the record `capacity` heights back is not read, and the one just inside it is.
#[test]
fn agc_state_next_target_reads_exactly_the_last_capacity_records() {
    let rules = rules_unclamped();
    let samples = synthetic(120);
    let tip_h = samples.len() as u64;
    let capacity = rules.consensus_constants(tip_h + 1).difficulty_block_window() + 1;
    let target_with = |changed: u64| {
        let mut v = samples.clone();
        let i = (changed - 1) as usize;
        v[i] = (v[i].0 + 250, v[i].1 * 3, v[i].2 * 3); // 250 s: under the 360 s solve cap at 60 s
        let s = seeded_state(rules.clone(), &v);
        let tip = s.tip().unwrap().unwrap();
        s.target_for(tip.height, tip.height, &[]).unwrap()
    };
    let base = {
        let s = seeded_state(rules.clone(), &samples);
        let tip = s.tip().unwrap().unwrap();
        s.target_for(tip.height, tip.height, &[]).unwrap()
    };
    assert_eq!(target_with(tip_h - capacity), base, "the record at tip - capacity is outside the window");
    assert_ne!(target_with(tip_h - capacity + 1), base, "the record at tip - capacity + 1 is the oldest one inside");
    assert_ne!(target_with(tip_h), base);
}

/// Story 17.20: the schedule may name a version (its constants' range) that the list-set table lacks; the header check then refuses it BY NAME with the
/// other cheap header checks, before the proof of work or the body (here the block's proof of work is stale on purpose: it is never reached). The
/// table-vs-schedule agreement itself is `list_set_every_version_a_network_can_schedule_has_an_entry`.
#[test]
fn agc_state_a_scheduled_version_without_a_list_set_is_refused_by_name_before_pow_and_body() {
    let rules = rules_with(|b| b.with_valid_blockchain_version_range(0..=5));
    let mut s: AgcChainState<ModelCheck> =
        AgcChainState::open_with(NET, rules, Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).unwrap();
    s.apply_genesis().expect("genesis");
    extend(&mut s, 2, 10);
    let mut b = build(&mut s, Build::new(Vec::new(), 50));
    b.header.version = 5; // in the schedule's range, with no table entry; the mined nonce no longer fits the header
    let e = s.apply_block(&b).unwrap_err();
    assert!(matches!(e, AgcStateError::Block(AgcBlockError::UnknownListSet(5))), "{e:?}");
    // A version outside the range is still the schedule's own refusal, first.
    b.header.version = 6;
    let e = s.apply_block(&b).unwrap_err();
    assert!(matches!(e, AgcStateError::Header(ValidationError::InvalidBlockchainVersion { version: 6 })), "{e:?}");
    // The template carries the version the constants schedule, and that version has a list set.
    assert_eq!(s.scheduled_version(3), 0);
}

/// The three header checks that used to be deletable with the suite green: an out-of-range version, a timestamp past the
/// future limit and a Monero seed older than `max_randomx_seed_height` on constants where that number is finite. (The
/// version and timestamp cases also ride in `agc_state_every_refusal_that_precedes_payment_validation_costs_no_payment_check`
/// with their reasons asserted; here they are the whole point of the test, each with the exact error.)
#[test]
fn agc_state_a_version_a_timestamp_past_the_ftl_and_an_old_seed_are_each_refused_by_name() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 2, 10);
    let mut b = build(&mut s, Build::new(Vec::new(), 50));
    b.header.version = 1;
    let e = s.apply_block(&b).unwrap_err();
    assert!(matches!(e, AgcStateError::Header(ValidationError::InvalidBlockchainVersion { version: 1 })), "{e:?}");

    let mut b = build(&mut s, Build::new(Vec::new(), 50));
    // `ftl()` is wall-clock; an hour past it cannot drift back inside it while the test runs (hand-run review of 2.6e, pass 2).
    b.header.timestamp = EpochTime::from(rules().consensus_constants(3).ftl().as_u64() + 3_600);
    let e = s.apply_block(&b).unwrap_err();
    assert!(
        matches!(
            e,
            AgcStateError::Header(ValidationError::BlockHeaderError(
                tari_node_components::blocks::BlockHeaderValidationError::InvalidTimestampFutureTimeLimit
            ))
        ),
        "{e:?}"
    );

    // A seed more than 3 blocks old. Blocks 1..=4 use the seed first seen at height 1 (4 - 1 = 3 is allowed); block 5 is
    // 4 blocks on and is refused. Every network's own constants say `u64::MAX` (AIP-0002), so the check is tried here at a limit of its own.
    let mut s = {
        let mut s: AgcChainState<ModelCheck> = AgcChainState::open_with(
            NET,
            rules_with(|b| b.with_max_randomx_seed_height(3)),
            Box::new(MemAtomicStore::new()),
            ModelCheck::default(),
            randomx(),
        )
        .unwrap();
        s.apply_genesis().unwrap();
        s
    };
    extend(&mut s, 4, 10);
    let b = build(&mut s, Build::new(Vec::new(), 60));
    let e = s.apply_block(&b).unwrap_err();
    assert!(
        matches!(
            e,
            AgcStateError::Header(ValidationError::BlockHeaderError(
                tari_node_components::blocks::BlockHeaderValidationError::OldSeedHash
            ))
        ),
        "{e:?}"
    );
}

/// **A seed of any length is a storage key, not a consensus rule** (D-55 §4). A 7-byte `randomx_key` used to make an 8-byte
/// chain-index key, the length of a height key, and under the staging overlay (one write per key) it was one silent
/// overwrite; the first fix refused such a block, which is a consensus rejection the room had no authority to add. The key is
/// now fixed-width by construction, so the block is judged exactly as the legacy validator judges it (here: accepted), the
/// seed is recorded, and no height record is damaged.
#[test]
fn agc_state_a_seed_of_any_length_is_a_fixed_width_key_and_no_block_is_refused_for_its_length() {
    for len in [0usize, 1, 7, 8, 31, 32, 33, 63] {
        let seed = vec![0xAB; len];
        let k = seed_key(&seed);
        assert_eq!(k.len(), 33, "the key is 33 bytes for a seed of {len}");
        assert_eq!(k[0], SEED_PREFIX);
        assert_ne!(k.len(), 8, "never the length of a height key");
    }
    assert_ne!(seed_key(&[1u8; 7]), seed_key(&[1u8; 8]), "two lengths of one byte value are two keys");
    // The seed that used to collide: 7 bytes. The block is applied, not refused.
    let mut s = started(ModelCheck::default());
    extend(&mut s, 2, 10);
    let mut b = build(&mut s, Build::new(Vec::new(), 50));
    b.header.pow = monero_pow_for(&rules(), b.header.height, b.header.merge_mining_hash_for_network(NET), "9f02e032f9b15d", None);
    let applied = s.apply_block(&b).expect("no block is refused for the length of its seed");
    assert_eq!(applied.height, 3);
    let seven = hex::decode("9f02e032f9b15d").unwrap();
    assert_eq!(seven.len(), 7);
    assert_eq!(s.seed_first_seen_height(&seven).unwrap(), Some(3), "recorded at the height it was first seen");
    for h in 0..=3u64 {
        assert!(s.record(h).unwrap().is_some(), "the height record at {h} is intact");
    }
    // It rewinds with the block: the seed is forgotten, the records below stay.
    s.rewind_to(2).unwrap();
    assert_eq!(s.seed_first_seen_height(&seven).unwrap(), None);
    assert!(s.record(2).unwrap().is_some());
}

// ---- open: the preconditions, and the store's genesis ----------------------------------------------------------------

#[test]
fn agc_state_open_refuses_a_second_algorithm_slot_or_none_and_a_backoff() {
    // Zero permitted algorithms: the guard that used to live in the constants data is code now.
    let none = rules_with(ConsensusConstantsBuilder::clear_proof_of_work);
    let e = AgcChainState::<ModelCheck>::open_with(NET, none, Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx());
    assert!(matches!(e, Err(AgcStateError::Unsupported(m)) if m.contains("exactly one permitted")));
    // The backoff on.
    let backoff = rules_with(|b| b.with_pow_backoff_cap(4));
    let e = AgcChainState::<ModelCheck>::open_with(NET, backoff, Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx());
    assert!(matches!(e, Err(AgcStateError::Unsupported(m)) if m.contains("pow_backoff_cap")));
    // The shipped constants open.
    assert!(AgcChainState::<ModelCheck>::open_with(NET, rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).is_ok());
}

/// A store holding another network's chain is refused at open, not opened as this one (a TestNet store as LocalNet).
#[test]
fn agc_state_open_refuses_a_store_whose_genesis_is_another_networks() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        extend(&mut s, 2, 10);
    }
    let testnet_rules = BaseNodeConsensusManager::builder(Network::TestNet).build().expect("testnet rules");
    let e = AgcChainState::<ModelCheck>::open_with(
        Network::TestNet,
        testnet_rules,
        Box::new(LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        randomx(),
    );
    assert!(matches!(e, Err(AgcStateError::GenesisMismatch { network: Network::TestNet, .. })), "{:?}", e.err());
    // The same store opens as the network it is.
    let again = reopen(dir.path());
    assert_eq!(again.tip_height().unwrap(), Some(2));
}

// ---- one authority for each fact (D-38) -------------------------------------------------------------------------------

/// The genesis uses no Monero seed and records none; "never seen" and "first seen at height 0" are different facts.
#[test]
fn agc_state_the_genesis_records_no_seed_and_never_seen_is_not_first_seen_at_zero() {
    let s = started(ModelCheck::default());
    let genesis = s.record(0).unwrap().unwrap();
    assert!(genesis.seed.is_none() && !genesis.seed_first_seen);
    let rows = s.snapshot().unwrap();
    assert!(
        !rows.iter().any(|(t, k, _)| *t == AgcTable::Chain && k.first() == Some(&SEED_PREFIX) && k.len() > 1),
        "no seed key was written by the genesis"
    );
    assert_eq!(s.seed_first_seen_height(&[7u8; 32]).unwrap(), None);
}

/// One weight per block: the chain index and the width windows hold the same number for every height, the genesis
/// included (it used to be the genesis block's own length in the index and the D-30 prefill in the windows).
#[test]
fn agc_state_the_chain_index_and_the_width_windows_hold_one_weight_per_block() {
    let mut s = started(ModelCheck::default());
    for h in 1..=6u64 {
        let root = root_now(&s);
        let b = build(&mut s, Build::new(if h > 3 { vec![payment(h, root)] } else { Vec::new() }, h));
        s.apply_block(&b).unwrap();
    }
    for h in 0..=6u64 {
        assert_eq!(
            u128::from(s.record(h).unwrap().unwrap().block_bytes),
            s.widths().unwrap().raw_width_at(h).unwrap(),
            "height {h}"
        );
    }
    assert_eq!(s.widths().unwrap().raw_width_at(0).unwrap(), phase1_math::MEDIAN_FLOOR_BYTES);
}

/// One reward: the running total after a block is the total before it plus the reward the coinbase was derived from, so
/// the coinbase amount and the emission can never name two rewards for one block.
#[test]
fn agc_state_the_reward_the_coinbase_pays_is_the_reward_the_running_total_adds() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 5, 10);
    for h in 1..=5u64 {
        let (prev, rec) = (s.record(h - 1).unwrap().unwrap(), s.record(h).unwrap().unwrap());
        let reward = rec.generated_after - prev.generated_after;
        assert_eq!(reward, phase1_math::block_reward(prev.generated_after), "height {h}");
        assert_eq!(u128::from(rec.coinbase.unwrap().amount), reward, "height {h}: no fees, no penalty");
    }
}

/// AGC's aux-chain id: the state hands the merge-mining check the value `aux_chain_id` names (the same one the pools are
/// given), at number_of_chains == 2 as at 1: the position derived through the state's id equals the one derived through
/// the id function's, for every nonce, and equals an independent computation of `SHA256(id | nonce | 'm') % 2`.
#[test]
fn agc_state_the_aux_chain_id_is_the_one_the_pools_derive_their_slot_from_at_two_chains() {
    use sha2::{Digest, Sha256};
    let s = started(ModelCheck::default());
    let id = aux_chain_id(&rules().get_genesis_block());
    assert_eq!(s.aux_chain_id(), id, "the state verifies with the value the id function names");
    for nonce in 0..32u32 {
        let derived = crate::proof_of_work::monero_rx::aux_hash_position(&s.aux_chain_id(), nonce, 2);
        assert_eq!(derived, crate::proof_of_work::monero_rx::aux_hash_position(&id, nonce, 2));
        let d = Sha256::new().chain_update(id.as_slice()).chain_update(nonce.to_le_bytes()).chain_update([b'm']).finalize();
        assert_eq!(derived, u32::from_le_bytes([d[0], d[1], d[2], d[3]]) % 2, "nonce {nonce}");
    }
    // At one chain every id lands in slot 0, which is how two different ids once looked identical.
    assert_eq!(crate::proof_of_work::monero_rx::aux_hash_position(&FixedHash::from([1u8; 32]), 5, 1), 0);
    assert_eq!(crate::proof_of_work::monero_rx::aux_hash_position(&s.aux_chain_id(), 5, 1), 0);
    // At two chains the id matters: a different id gives a different slot for some nonce.
    let other = FixedHash::from([1u8; 32]);
    assert!(
        (0..64).any(|n| {
            crate::proof_of_work::monero_rx::aux_hash_position(&other, n, 2)
                != crate::proof_of_work::monero_rx::aux_hash_position(&s.aux_chain_id(), n, 2)
        }),
        "at two chains the wrong id is the wrong slot"
    );
}

// ---- nothing live reads this ------------------------------------------------------------------------------------

pub(crate) const STATE_REACHABILITY_ALLOWED: &[&str] = &[
    // Stories 26.9 and 26.10: the known answers of the genesis manifest. They call the live functions, and the state they open is a
    // memory store that lives for one line; no node is served from it. NAMED BY EXACT FILE.
    "base_layer/core/src/blocks/genesis_kats.rs",
    "base_layer/core/src/chain_storage/agc_state/",
    // Story 2.6c: the service built on the state, itself reachable from no live path
    // (`agc_service_is_reachable_from_no_live_path` scans for it).
    "base_layer/core/src/agc_service/",
    // Story 2.6s (DW-239): NARROWED to the one file under each that names a needle. The module files (`city_counters.rs`,
    // `city_keys.rs`) name none, so they are scanned like any live file.
    "base_layer/core/src/chain_storage/city_counters/tests.rs",
    "base_layer/core/src/chain_storage/city_keys/tests.rs",
    "base_layer/core/src/chain_storage/awards",
    // Story 12.1 (D-212): the known-answer test of the five chain-bound digests. It names the award and Foundation payment DATA types to
    // build their digests, constructs no store and no state, and is `cfg(test)`. NAMED (the cache module beside it names no needle).
    "base_layer/core/src/chain_storage/chain_binding/tests.rs",
    // Story 14.12: the parallel-versus-sequential differential on REAL proofs drives the validator through the state's `PaymentCheck` trait (its
    // block-level method) and builds no state. NAMED BY EXACT FILE, `cfg(test)` only.
    "base_layer/core/src/validation/payment/tests/story_14_12.rs",
    // Story 8.3: the Foundation account, a sibling write-once table built on the city key checks.
    "base_layer/core/src/chain_storage/foundation",
    // Story 10.3: the term decision's resolver, a read-only view of the Foundation table that hands a city its schedule across terms. NAMED BY
    // EXACT FILE: it names the Foundation account and the city roster types and constructs no state.
    "base_layer/core/src/chain_storage/term_resolver.rs",
    // Story 5.4: mint at payout, a sibling module that reads the city counters (and its integration test).
    "base_layer/core/src/chain_storage/mint",
    "base_layer/core/tests/mint_never_exceeds_entitlement.rs",
    // Story 2.6d (DW-166): the atomic store names the poison sidecar type that lives in `agc_state`; it constructs no state.
    "base_layer/core/src/chain_storage/atomic.rs",
    // Story 2.6d (DW-165, DW-167): the operator's OFFLINE repair command (`agc_node --repair-agc-state`). It opens the store a
    // poisoned state left behind, with the node stopped, to print what a rewind would discard and, when confirmed, to rewind. It
    // is not the node's live path: the node's start-up reads only the sidecar file (`check_not_poisoned`), never the store.
    "applications/agc_node/src/agc_state_ops.rs",
    // Story 2.6e: the adapter (`ChainModel::select`, which opens AGC's state unconditionally since Story 2.6u). It sits beside `BlockchainDatabase`
    // and `agc_node`'s start-up is its live caller; its callers are enumerated by function in `tests/agc_open_guard.rs`.
    "base_layer/core/src/chain_storage/agc_selector.rs",
    // Story 2.6e: the function-level guard names the openers as strings; it constructs nothing.
    "base_layer/core/tests/agc_open_guard.rs",
    // Story 2.8a: the replay driver is an OFFLINE measurement harness that drives the Story 2.7 city counters from a plan file.
    // It is not a node path (nothing starts it with a node), so it is no more a live reader than a test is.
    "base_layer/core/examples/agc_replay.rs",
    // Story 16.4: the OFFLINE note-pool tool (`agc_pool_total`). It reads block files and prints the legitimate note-pool total at every height: it
    // names only `agc_state::audit` items, constructs no state and opens no database, and it is no more a live reader than `agc_replay.rs`. Named
    // by exact file; an entry that covers no offending line fails below.
    "base_layer/core/examples/agc_pool_total.rs",
    // Story 16.7 (DW-707): the logic of `agc_sign`, the OFFLINE tool that signs every authority message. It names the Foundation set, the award and cancellation
    // DATA types and the city key set, and calls their `sign` and `verify` steps (so it builds no preimage: a test scans it); it constructs no store, no
    // counter set and no account, and opens no database. A tool beside `agc_checkpoint`, no more a live reader than `agc_pay.rs`. NAMED BY EXACT FILE;
    // an entry that covers no offending line fails below.
    "applications/agc_node/src/authority_sign.rs",
    // Story 9.3: the wallet-side test tool that builds and signs Mechanism 3 items (`agc_pay award | sync | release | cancel`). It names the
    // award store's DATA types and digests (`SignedAward`, `AwardDigest`) and the key set's public-key helpers, so it signs with the
    // node's one encoding (NFR4) and constructs no store and no state. An EXAMPLE of `agc_node`, never shipped with it, and no more a
    // live reader than `agc_replay.rs`. Named, and checked: an entry that covers no offending line fails below.
    "applications/agc_node/examples/agc_pay.rs",
    // Story 8.7b (D-90 section 2): the OFFLINE agreement harness that drives N engines from one plan and compares `snapshot()`
    // byte for byte. It is a `cfg(test)` module, so it is in no shipped build; the directory entry above already covers it, and it
    // is NAMED here because D-90 section 2 requires the offline driver to be allowlisted by name, as `agc_replay.rs` is. The
    // name is checked, not decorative: an entry that covers no file fails below, so moving the harness forces this line to move.
    "base_layer/core/src/chain_storage/agc_state/tests/story_8_7b.rs",
    // Story 2.6j (D-105): the peer wire for AGC's chain (`t/agcsync/1`: the server, the header-first synchronizer) and the handler a
    // gossiped block is handed to. They convert the two consensus messages at the wire boundary exactly as the conversions above
    // do, and name only `agc_state`'s constants and error type (`MAX_BRANCH_LEN`, `MAX_BRANCH_BYTES`, `MAX_REWIND_DEPTH`, `AgcStateError`) and reach the engine ONLY through the byte-typed `ChainModelDriver` (no AGC state type crosses it). The server answers
    // `not_implemented` and the handler is never built unless the driver slot is filled, i.e. on every live node (the
    // `agc_note_model` flag was removed by Story 2.6u). NARROW on purpose: one directory and one file, no module root.
    "base_layer/core/src/base_node/sync/agc_sync/",
    "base_layer/core/src/base_node/comms_interface/agc_blocks.rs",
    // Story 2.18: the block's wire encoding of Mechanism 3's items. It names the award store's DATA types (`SignedAward`,
    // `SignedCancel`) and the signature width, and constructs no store; the one file of `blocks/agc_block/` that does.
    "base_layer/core/src/blocks/agc_block/items.rs",
    // Story 17.23: the launch-nonce test (N5/N6) hashes a sample award digest under each launch's `G` (`awards::AwardDigest`); a TEST file, named by exact path.
    "base_layer/core/src/blocks/agc_block/genesis_manifest_tests.rs",
    // Story 12.7 / DW-579: the negative-PoW attack rows drive `AgcChainState::apply_block` from an integration test. NAMED BY EXACT FILE, never
    // `base_layer/core/tests/` (D-55 section 4: a directory entry would blind this guard to every future file there;
    // `reachability_allowlists_name_files_never_directories` fails if one is added).
    "base_layer/core/tests/known_attacks.rs",
    // Story 7.4a (D-215 item 5): the genesis manifest renders the genesis-frozen inputs into the digest the AGC genesis carries. It reads ONLY
    // constants through these module paths (the roster, permutation and key-table sha256 literals, the genesis signer keys and thresholds), and
    // constructs no store, no counter set, no key set and no account. NAMED BY EXACT FILE, never `blocks/`.
    "base_layer/core/src/blocks/genesis_manifest.rs",
    // Story 16.26 (D-817): `agc_digest`'s library names `agc_state::audit` (the offline `PoolFold` of Story 16.4 and its plain-data snapshot) and nothing else of
    // the state: it constructs no state and opens no database, as `agc_pool_total.rs` does not. Read-only and keyless; no node reads what it writes
    // (`digest_guards.rs`). NAMED BY EXACT FILE; an entry that covers no offending line fails below.
    "applications/agc_node/src/digest.rs",
    // Story 18.14 (D-828): `agc_supply_audit` names `agc_state::audit` (`SupplyAudit`, `fold_block_dir`, the anchor snapshot) and nothing else of the state: it reads block files and a
    // snapshot the operator names, constructs no state and opens no database, as `digest.rs` does not. NAMED BY EXACT FILE; an entry that covers no offending line fails below.
    "applications/agc_node/src/bin/agc_supply_audit.rs",
    // Story 16.31 (D-823): `agc_node --print-constants` imports `MAX_BRANCH_LEN` and `MAX_REWIND_DEPTH` through the `agc_state` path to print them. It reads ONLY
    // constants: it constructs no state, opens no database, socket, key or log file (the flag is handled before the configuration loads), and nothing reads what it
    // prints but the ten-node harness. NAMED BY EXACT FILE; an entry that covers no offending line fails below.
    "applications/agc_node/src/print_constants.rs",
    // Story 17.6 (the register of every consensus constant): `consensus_register.rs` prints the constants of `agc_state` (`MAX_REWIND_DEPTH`, `MAX_BRANCH_LEN`,
    // `MAX_BRANCH_BYTES`, `FORMAT_VERSION`, `pow_gate::*`) and the key-table sha256 literals and sizes of `city_keys` through their module paths. It reads ONLY constants:
    // it constructs no state, no counter set, no key set and no account, and opens no database or socket. Added 2026-11-23 by the main machine, because the
    // `genesis` job's reachability scan failed on it at 7a7397ea (the server's 17.6 had not run that job). NAMED BY EXACT FILE; an entry that covers no
    // offending line fails below.
    "applications/agc_node/src/consensus_register.rs",
    // Story 18.21 (Story 16.40, D-926): the payment validator's own test file. `#[cfg(test)]` (declared inside `validation/payment/tests.rs`), compiled into no node;
    // it drives the real validator on real proofs through `PaymentCheck` and `AgcChainState::open`. Sibling of the `story_14_12.rs` entry above. NAMED BY EXACT
    // FILE; an entry that covers no offending line fails below.
    "base_layer/core/src/validation/payment/tests/story_18_21.rs",
    // Story 19.16 (Story 16.40, D-926): `grpc/agc_founder_checkpoint.rs`. The ONE line that names a needle is a `use` of the pure predicate
    // `agc_state::retirement::r_b_holds` (a `fn(u128) -> bool`) inside the file's `#[cfg(test)] mod tests`; the file's live code names none and constructs no state.
    // The entry exempts the whole file because the guard is per file, so the exemption rests on that one test-only line: a second needle in live code of this
    // file must be a new, reasoned entry or a refusal. NAMED BY EXACT FILE; an entry that covers no offending line fails below.
    "applications/agc_node/src/grpc/agc_founder_checkpoint.rs",
    // `miner_pow.rs`: the ONE line that names a needle is a `use` of the constant `MAX_REWIND_DEPTH` inside the file's `#[cfg(test)] mod tests`, which checks that
    // no rewind reaches the block the miner's seed is made of. The file's live code names none and constructs no state; a second needle in live code of this
    // file must be a new, reasoned entry or a refusal. NAMED BY EXACT FILE; an entry that covers no offending line fails below.
    "applications/agc_node/src/miner_pow.rs",
];

/// Nothing outside an exact allowlist names the state (its declaration, `pub mod`, names no path into it): every file that does is listed
/// below with the reason, and (Story 2.6s, DW-239) an entry that exempts no offending line fails as stale. The note-model flag this test
/// once spoke of was removed by Story 2.6u; the guard stands on its own premise, that the state is built only by the node's start-up
/// adapter and the offline tools named here. Comment lines are skipped; the needles are split so this test does not find itself.
#[test]
fn agc_state_is_reachable_from_no_live_path() {
    let needles = [
        concat!("Agc", "ChainState"),
        concat!("agc", "_state::"),
        concat!("Payment", "Check"),
        // Story 2.7: the city counters are a public sibling module; constructing them on a live path is the same breach.
        concat!("city", "_counters::"),
        concat!("City", "Counters::"),
        // Story 5.1a: the same for the city key table.
        concat!("city", "_keys::"),
        concat!("City", "Keys::"),
        // Story 5.2: the same for the award store.
        concat!("award", "s::"),
        concat!("Award", "Store::"),
        // ⛔ Story 8.3/8.5, ADDED BY D-90 §5 (Heiko, non-negotiable): the same for the Foundation account. The sibling
        // guard `agc_block_types_are_reachable_from_no_live_path` now exempts `chain_storage/foundation` (DW-199), and
        // ⭐ that exemption must rest on a TEST rather than on a grep made once: D-55 §4, "the check is a type, not a
        // rule". Constructing the Foundation account on a live path is the same breach as constructing the state.
        concat!("foundation", "::"),
        concat!("Foundation", "Account::"),
    ];
    let allowed = STATE_REACHABILITY_ALLOWED;
    let node = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut stack = vec![node.clone()];
    let mut scanned = 0usize;
    let mut offenders = Vec::new();
    // Story 8.7b: every allowlist entry must be needed, so a NAMED exception that is renamed or moved fails here
    // instead of standing as a stale line (D-85 section 5: a marking is checked by a test, as is its removal).
    // Story 2.6s (DW-239): "needed" is now exact: a covered file must hold a line that would otherwise be an offender.
    let mut used = vec![false; allowed.len()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("entry").path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            if path.is_dir() {
                if name != "target" && !name.starts_with('.') {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                scanned += 1;
                let rel = path.strip_prefix(&node).expect("under node").to_string_lossy().replace('\\', "/");
                let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{rel}: {e}"));
                let hits: Vec<usize> = text
                    .lines()
                    .enumerate()
                    .filter(|(_, line)| !line.trim_start().starts_with("//") && needles.iter().any(|needle| line.contains(needle)))
                    .map(|(n, _)| n + 1)
                    .collect();
                if hits.is_empty() {
                    continue;
                }
                // Story 2.6s (DW-239, D-108 §2): an entry counts as USED only if a file it covers has a line that would otherwise be an offender.
                let mut exempt = false;
                for (i, a) in allowed.iter().enumerate() {
                    if rel.starts_with(a) {
                        used[i] = true;
                        exempt = true;
                    }
                }
                if !exempt {
                    offenders.extend(hits.iter().map(|n| format!("{rel}:{n}")));
                }
            }
        }
    }
    assert!(scanned > 1_000, "the scan must actually have walked the node workspace ({scanned} files)");
    let stale: Vec<&str> = allowed.iter().zip(&used).filter(|(_, u)| !**u).map(|(a, _)| *a).collect();
    assert!(stale.is_empty(), "allowlist entries that exempt no offending line (renamed, moved or no longer needed?): {stale:?}");
    assert!(offenders.is_empty(), "AgcChainState is reachable from a live path: {offenders:?}");
}

/// Story 12.12 (DW-579, D-216 section 3): both reachability allowlists name FILES under `base_layer/core/tests/`, never a directory.
/// A directory entry there would exempt every future file in it from the guards (D-55 section 4: the guard enumerates its exceptions BY NAME).
#[test]
fn reachability_allowlists_name_files_never_directories() {
    let node = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let lists = [
        ("state", STATE_REACHABILITY_ALLOWED),
        ("block", crate::blocks::agc_block::tests::BLOCK_REACHABILITY_ALLOWED),
    ];
    for (which, list) in lists {
        // `starts_with("base_layer/core/tests")` without the slash: a bare `tests` directory entry must be caught too.
        for entry in list.iter().filter(|e| e.starts_with("base_layer/core/tests")) {
            assert!(entry.ends_with(".rs"), "{which} allowlist: `{entry}` under tests/ must be a .rs file path");
            assert!(!entry.contains(".."), "{which} allowlist: `{entry}` must not climb out of tests/");
            assert!(node.join(entry).is_file(), "{which} allowlist: `{entry}` is not an existing file");
        }
        let named = list.iter().filter(|e| **e == "base_layer/core/tests/known_attacks.rs").count();
        assert_eq!(named, 1, "{which} allowlist must name known_attacks.rs by its exact path exactly once");
    }
}

/// The maturity this state reads is the network's own number (Story 2.6u: the note-model flag half of this test died with the flag).
#[test]
fn agc_state_maturity_is_the_networks_own() {
    assert_eq!(mem_state(ModelCheck::default()).coinbase_maturity(), M);
    let _ = from_u64(0);
}

// ============================================================================================================================
// D-55: the second fix round
// ============================================================================================================================

/// `MAX_REWIND_DEPTH`'s value is asserted (D-55 §2). Every other test overrides it before it crosses the cap, so at
/// `u64::MAX` the whole suite passed and the damage was not 1,440 blocks but the chain. Its derivation is in its doc comment;
/// this fails if the number, the branch cap that rides on it, or what a state opens with changes.
#[test]
fn agc_state_max_rewind_depth_is_1440_and_is_what_a_state_opens_with() {
    assert_eq!(MAX_REWIND_DEPTH, 1_440, "one day of 60 s blocks (Story 1.25, D-810 section 4); see the doc comment for the budget it buys");
    assert_eq!(MAX_REWIND_DEPTH, 86_400 / 60, "the derivation, not a coincidence with mainnet's maturity");
    assert_eq!(MAX_BRANCH_LEN, MAX_REWIND_DEPTH);
    assert_eq!(ConsensusConstants::agc_first_release_depth(Network::MainNet), MAX_REWIND_DEPTH, "Story 9.12: mainnet's first-release wait IS the rewind cap, not a second number");
    assert_eq!(ConsensusConstants::agc_coinbase_maturity(Network::MainNet), MAX_REWIND_DEPTH, "docs/mechanisms.md section 2: mainnet's coinbase maturity IS the rewind cap, by test");
    // The wrapper's network mapping is pinned by three distinct values (core does not depend on `agc_constants` directly).
    for (n, want) in [(Network::MainNet, 1_440), (Network::TestNet, 120), (Network::LocalNet, 3)] {
        assert_eq!(ConsensusConstants::agc_first_release_depth(n), want, "{n:?}");
    }
    assert_eq!(ROOT_RETENTION, ROOT_WINDOW_LEN + MAX_REWIND_DEPTH, "the window plus the deepest permitted rewind");
    let s = mem_state(ModelCheck::default());
    assert_eq!(s.max_rewind_depth, MAX_REWIND_DEPTH, "a state opens with the constant, not a test's override");
}

/// Story 1.25 (D-810 section 4): at the REAL cap, a rewind of exactly `MAX_REWIND_DEPTH` (1,440) blocks is followed and one block more (1,441) is
/// refused before anything is staged. The other tests lower the cap with `set_max_rewind_depth`; this one does not.
#[test]
fn agc_state_at_the_real_cap_a_1440_deep_rewind_is_followed_and_1441_is_refused() {
    let mut s = started(ModelCheck::default());
    let tip = MAX_REWIND_DEPTH + 60;
    extend(&mut s, tip, 10);
    assert_eq!(s.max_rewind_depth, 1_440);
    let err = s.rewind_to(tip - 1_441).expect_err("1,441 deep, cap 1,440");
    assert!(matches!(err, AgcStateError::RewindTooDeep { depth: 1_441, max: 1_440 }), "{err:?}");
    assert_eq!(s.staged.staged_len(), 0, "refused before a single delete was staged");
    s.rewind_to(tip - 1_440).expect("exactly the cap is followed");
}

/// **Eviction's adoption is pinned at the state** (D-56): `Engines::open` must hand the root window the bounded retention.
/// `from_store` in its place retains everything, kills eviction, and the constant's own test (above) still passes: the
/// value was pinned and the wiring was not.
#[test]
fn agc_state_opens_its_root_window_with_the_bounded_retention() {
    let s = mem_state(ModelCheck::default());
    assert_eq!(s.roots.retention(), Some(ROOT_RETENTION), "opened with `from_store_retaining`, not `from_store`");
    // Story 9.1 (D-130 §3 gap 1): the award undo journal is evicted past the same retention, wired here too.
    assert_eq!(
        s.awards().unwrap().retention(),
        Some(ROOT_RETENTION),
        "the award store opened with `from_store_retaining`, not `from_store`"
    );
}

/// **A reorg is a superset of the header checks** (D-55 §2): a one-block branch with a valid proof of work and any header
/// fault the apply would refuse it for deletes nothing, and is refused with the reason the apply gives. (A
/// `validate_branch` that checked only depth, chain and proof of work let a free timestamp past the FTL through, `rewind_to`
/// deleted up to 720 blocks, and only then did the apply fail.) Each block is re-mined after the fault so its proof of work
/// is genuine.
#[test]
fn agc_state_a_reorg_whose_first_block_fails_any_header_check_deletes_nothing_and_the_apply_gives_the_same_reason() {
    let (mut x, _a, b, _) = forked(3, 3);
    let (_, mut at_fork, _) = two_states_sharing(6);
    // Story 19.7: both states read one planted clock, so "one second past the limit" stays exactly that however long the mining takes.
    let clock = EpochTime::now();
    x.hooks.clock = Some(clock.as_u64());
    at_fork.hooks.clock = Some(clock.as_u64());
    let ftl = rules().consensus_constants(7).ftl_at(clock).as_u64();
    let faults: Vec<(&str, Box<dyn Fn(&mut AgcBlockHeader)>)> = vec![
        ("version", Box::new(|h| h.version = 1)),
        ("timestamp past the future time limit", Box::new(move |h| h.timestamp = EpochTime::from(ftl + 1))),
        ("timestamp not above the median of its parents", Box::new(|h| h.timestamp = EpochTime::from(1))),
    ];
    for (what, fault) in &faults {
        let mut bad = b[0].clone();
        fault(&mut bad.header);
        mine(&mut bad.header, false);
        let pre = fingerprint(&x);
        let batches = x.hooks.batches.len();
        let pow_before = x.hooks.pow_verifications.get();
        let reorg_err = reorg_in_tests(&mut x, 6, std::slice::from_ref(&bad)).expect_err(what);
        assert!(matches!(reorg_err, AgcStateError::Header(_)), "{what}: {reorg_err:?}");
        assert_eq!(fingerprint(&x), pre, "{what}: the old branch was not touched");
        assert_eq!(x.hooks.batches.len(), batches, "{what}: no batch (no rewind) was committed");
        assert_eq!(x.hooks.pow_verifications.get(), pow_before, "{what}: refused before the proof of work, which costs ~10 ms");
        let apply_err = at_fork.apply_block(&bad).expect_err(what);
        assert_eq!(format!("{reorg_err:?}"), format!("{apply_err:?}"), "{what}: the reorg refused it for the apply's own reason");
    }
    // The same fault in the **last** block of a branch, behind two blocks that pass: still nothing deleted.
    let mut bad = b.clone();
    bad[2].header.timestamp = EpochTime::from(ftl + 1);
    mine(&mut bad[2].header, false);
    let pre = fingerprint(&x);
    assert!(matches!(reorg_in_tests(&mut x, 6, &bad), Err(AgcStateError::Header(_))));
    assert_eq!(fingerprint(&x), pre, "a late fault deletes nothing either");
}

/// The seed rule on a branch (D-55 §2: *seed age needs the seed index plus branch-derived first-seen heights*). Every block
/// of a branch uses one seed; on a chain whose `max_randomx_seed_height` is 3 the fifth block of the branch is a seed four
/// blocks old and is refused, **before** the node's own three blocks are rewound, although the seed index holds that seed at
/// the node's own height 1 (above the fork: not this branch's history).
#[test]
fn agc_state_a_reorg_judges_seed_age_from_the_branch_and_not_from_the_chain_it_is_about_to_discard() {
    let seeded = || -> AgcChainState<ModelCheck> {
        let mut s: AgcChainState<ModelCheck> = AgcChainState::open_with(
            NET,
            rules_with(|b| b.with_max_randomx_seed_height(3)),
            Box::new(MemAtomicStore::new()),
            ModelCheck::default(),
            randomx(),
        )
        .unwrap();
        s.apply_genesis().unwrap();
        s
    };
    let mut x = seeded();
    extend(&mut x, 3, 10);
    let mut y = seeded();
    let mut branch = extend(&mut y, 4, 200);
    branch.push(build(&mut y, Build::new(Vec::new(), 60)));
    assert_eq!(x.seed_first_seen_height(&hex::decode(seed_for_height(1)).unwrap()).unwrap(), Some(1));
    let pre = fingerprint(&x);
    let batches = x.hooks.batches.len();
    let e = reorg_in_tests(&mut x, 0, &branch).expect_err("the fifth block's seed is four blocks old");
    assert!(
        matches!(
            e,
            AgcStateError::Header(ValidationError::BlockHeaderError(
                tari_node_components::blocks::BlockHeaderValidationError::OldSeedHash
            ))
        ),
        "{e:?}"
    );
    assert_eq!((fingerprint(&x), x.hooks.batches.len()), (pre, batches), "nothing was deleted");
    // Four blocks of the same branch are fine (age 3 is allowed): the refusal is the fifth's alone.
    reorg_in_tests(&mut x, 0, &branch[..4]).expect("a four-block branch is within the seed's life");
    assert_eq!(x.tip_height().unwrap(), Some(4));
}

/// **Each branch header's proof of work is verified exactly once** (D-55 §2): `validate_branch` holds every block's
/// `HeaderFacts` and the apply takes them, so a reorg of `d` blocks is `d` RandomX verifications, not `2d`.
#[test]
fn agc_state_a_reorg_verifies_each_branch_headers_proof_of_work_exactly_once() {
    let (mut x, _a, b, _) = forked(3, 3);
    let before = x.hooks.pow_verifications.get();
    reorg_in_tests(&mut x, 6, &b).expect("the honest branch");
    assert_eq!(x.hooks.pow_verifications.get() - before, 3, "three branch blocks, three verifications");
    // And an ordinary apply is one.
    let blk = build(&mut x, Build::new(Vec::new(), 99));
    let before = x.hooks.pow_verifications.get();
    x.apply_block(&blk).unwrap();
    assert_eq!(x.hooks.pow_verifications.get() - before, 1);
}

/// A branch longer than `MAX_BRANCH_LEN` is refused before any of it is hashed (D-55 §2: robustness, not the breach).
#[test]
fn agc_state_a_branch_longer_than_the_cap_is_refused_before_a_single_hash() {
    let (mut x, _a, b, _) = forked(3, 3);
    let long: Vec<AgcBlock> = std::iter::repeat(b[0].clone()).take(MAX_BRANCH_LEN as usize + 1).collect();
    let pre = fingerprint(&x);
    let before = x.hooks.pow_verifications.get();
    let e = reorg_in_tests(&mut x, 6, &long).expect_err("too long");
    assert!(matches!(e, AgcStateError::BranchTooLong { len, max } if len == MAX_BRANCH_LEN + 1 && max == MAX_BRANCH_LEN), "{e:?}");
    assert_eq!((fingerprint(&x), x.hooks.pow_verifications.get()), (pre, before));
}

/// **Every reader refuses on a poisoned state** (D-55 §3), whichever way it was poisoned: the readers are `&self` and used to
/// answer from engines that may be ahead of disk, so a mempool holding `roots()` validated against a corrupted index.
#[test]
fn agc_state_every_reader_refuses_on_a_poisoned_state() {
    fn all_refuse<V: PaymentCheck>(s: &AgcChainState<V>, how: &str) {
        let refused = |e: AgcStateError| matches!(e, AgcStateError::Poisoned(_));
        assert!(s.tip().is_err_and(refused), "{how}: tip");
        assert!(s.tip_height().is_err_and(refused), "{how}: tip_height");
        assert!(s.notes().is_err_and(refused), "{how}: notes");
        assert!(s.roots().is_err_and(refused), "{how}: roots");
        assert!(s.nullifiers().is_err_and(refused), "{how}: nullifiers");
        assert!(s.widths().is_err_and(refused), "{how}: widths");
        assert!(s.record(1).is_err_and(refused), "{how}: record");
        assert!(s.note_root().is_err_and(refused), "{how}: note_root");
        assert!(s.median_timestamp_of_parents().is_err_and(refused), "{how}: median_timestamp_of_parents");
        assert!(s.seed_first_seen_height(&[1u8; 32]).is_err_and(refused), "{how}: seed_first_seen_height");
        assert!(s.snapshot().is_err_and(refused), "{how}: snapshot (the oracle does not read a broken chain as valid)");
    }
    // A failed rebuild.
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let block = build(&mut s, Build::new(Vec::new(), 77));
    s.tip().unwrap().expect("a healthy state answers");
    s.inject_fault_at(Some(0));
    s.hooks.fail_reload = true;
    assert!(s.apply_block(&block).is_err());
    all_refuse(&s, "after a failed reload");
    // A poisoned staging lock: readers refuse before any writer has noticed.
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    s.staged.poison_for_test();
    all_refuse(&s, "after a poisoned staging lock");
}

/// **The four engines and the chain index are aligned** (D-55), at open and after every commit, with the one stated exception:
/// the width windows hold nothing at genesis (D-30's implicit prefill) and equal the chain's tip above it.
/// ⭐ **Story 16.38: a tree that does not start with the network's first leaf is refused, by name.** The wrong roots are built WITHOUT the leaf: the empty tree's root (a chain that
/// forgot the leaf) and another network's genesis root (a chain that took the wrong network's), each offered as block 1's `note_root`; the state recomputes the root from its own
/// tree (which holds this network's leaf at index 0) and refuses with `NoteRootMismatch`, changing nothing.
#[test]
fn first_leaf_a_tree_that_does_not_start_with_the_networks_leaf_is_refused_by_name() {
    use crate::blocks::agc_block::EMPTY_NOTE_ROOT_DEPTH_40;
    let mut s = started(ModelCheck::default());
    assert_ne!(genesis_note_root(NET), EMPTY_NOTE_ROOT_DEPTH_40);
    let other = genesis_note_root(Network::TestNet);
    assert_ne!(other, genesis_note_root(NET));
    for (what, wrong) in [("a tree with no first leaf (the empty root)", EMPTY_NOTE_ROOT_DEPTH_40), ("another network's first leaf", other)] {
        let b = build(&mut s, Build { note_root: Some(wrong), ..Build::new(Vec::new(), 50) });
        assert_rejected_and_unchanged(&mut s, &b, what, |e| matches!(e, AgcStateError::NoteRootMismatch { recomputed, claimed } if *recomputed == genesis_note_root(NET) && *claimed == wrong));
    }
    // The honest root (block 1 appends no leaf, so it is the genesis root) is accepted.
    let good = build(&mut s, Build::new(Vec::new(), 50));
    assert_eq!(good.header.note_root, genesis_note_root(NET));
    s.apply_block(&good).unwrap();
}

/// Story 16.38: the alignment check counts the first leaf. A tree holding exactly ONE leaf more than the chain index and the nullifier set account for (the shape of a state
/// that appended a leaf the rest of the chain does not know) is `NotAligned`, naming both counts; the genesis alone is aligned with its one leaf.
#[test]
fn first_leaf_check_aligned_refuses_a_leaf_count_off_by_exactly_one() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 1, 10);
    s.check_aligned().expect("aligned: the first leaf and nothing else (block 1 matures no coinbase)");
    assert_eq!(s.notes().unwrap().next_index(), 1);
    // Rewrite block 1's tree entry so the tree holds one leaf too many, at the same height.
    s.notes.rollback_to(0).unwrap();
    s.notes.begin_block(1).unwrap();
    s.notes.append_output(&mut s.hasher, small(777), [0u8; 32]).unwrap();
    s.notes.commit_block().unwrap();
    let e = s.check_aligned().expect_err("one leaf too many");
    assert!(matches!(&e, AgcStateError::NotAligned(m) if m.contains("the note tree holds 2 leaves") && m.contains("Some(1)")), "{e:?}");
    s.staged.discard();
}

#[test]
fn agc_state_the_four_engines_and_the_chain_index_are_aligned_with_widths_none_only_at_genesis() {
    let mut s = mem_state(ModelCheck::default());
    s.check_aligned().expect("an empty store: every engine empty");
    s.apply_genesis().unwrap();
    s.check_aligned().expect("at genesis");
    assert_eq!(s.widths().unwrap().tip_height(), None, "the exception: no widths at height 0");
    for i in 0..6u64 {
        let b = build(&mut s, Build::new(Vec::new(), 10 + i));
        s.apply_block(&b).unwrap();
        s.check_aligned().unwrap_or_else(|e| panic!("after block {}: {e}", i + 1));
        assert_eq!(s.widths().unwrap().tip_height(), s.tip_height().unwrap(), "above genesis the widths equal the tip");
    }
    s.rewind_to(3).unwrap();
    s.check_aligned().expect("after a rewind");
    s.rewind_to(0).unwrap();
    s.check_aligned().expect("back at genesis: widths none again");
    // The check can fail: an engine a block ahead of the chain, and widths at genesis.
    let tip = s.tip_height().unwrap().unwrap();
    s.widths.push(tip + 1, 1_000).unwrap();
    assert!(matches!(s.check_aligned(), Err(AgcStateError::NotAligned(_))), "widths present at genesis");
    s.staged.discard();
    let mut s = started(ModelCheck::default());
    extend(&mut s, 2, 10);
    s.roots.push(3, small(1)).unwrap();
    assert!(matches!(s.check_aligned(), Err(AgcStateError::NotAligned(_))), "an engine a height ahead of the chain index");
    s.staged.discard();
    // The city counters are one of the engines the check holds to the chain (Story 2.7): one a height ahead is refused.
    let mut c = started(ModelCheck::default());
    extend(&mut c, 2, 10);
    c.check_aligned().expect("aligned before the injection");
    c.cities.begin_block(3).unwrap();
    c.cities.commit_block().unwrap();
    assert!(
        matches!(c.check_aligned(), Err(AgcStateError::NotAligned(m)) if m.contains("cities Some(3)")),
        "the city counters a height ahead of the chain index"
    );
    c.staged.discard();
    // Story 5.2: the award engine is held to the chain too: only it a height ahead is refused, and aligned passes.
    let mut a = started(ModelCheck::default());
    extend(&mut a, 2, 10);
    a.check_aligned().expect("aligned before the injection");
    a.awards.begin_block(3).unwrap();
    a.awards.commit_block().unwrap();
    assert!(
        matches!(a.check_aligned(), Err(AgcStateError::NotAligned(m)) if m.contains("awards Some(3)")),
        "the award store a height ahead of the chain index"
    );
    a.staged.discard();
    let mut s = started(ModelCheck::default());
    extend(&mut s, 2, 10);
    s.roots.push(3, small(1)).unwrap();
    // After a commit it is a poisoning, not a rejection: the commit landed.
    let e = s.commit_staged().expect_err("a misaligned commit");
    assert!(matches!(e, AgcStateError::Poisoned(_)), "{e:?}");
    assert!(matches!(s.rewind_to(1), Err(AgcStateError::Poisoned(_))), "and it never writes again");
}

/// **A store from before the format key is refused by version** (D-55): it would otherwise open, refuse every in-window root
/// (it has height keys and no root-index entries) and die later on a rollback. A wrong version is refused the same way, and a
/// fresh store is stamped.
#[test]
fn agc_state_a_store_without_the_format_version_or_with_another_is_refused_not_opened() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        extend(&mut s, 2, 10);
        let rows = s.snapshot().unwrap();
        assert!(
            rows.iter().any(|(t, k, v)| *t == AgcTable::Chain && k == &META_FORMAT.to_vec() && v == &FORMAT_VERSION.to_be_bytes().to_vec()),
            "a fresh store is stamped with the version in its first batch"
        );
    }
    let open = |dir: &std::path::Path| {
        AgcChainState::<ModelCheck>::open_with(
            NET,
            rules(),
            Box::new(LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap()),
            ModelCheck::default(),
            randomx(),
        )
    };
    let set = |dir: &std::path::Path, value: Option<Vec<u8>>| {
        let mut raw = LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap();
        raw.commit_batch(&[StagedOp { table: AgcTable::Chain, key: META_FORMAT.to_vec(), value }]).unwrap();
    };
    set(dir.path(), None);
    let e = open(dir.path()).err().expect("a store with a chain and no version");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: None, expected: FORMAT_VERSION }), "{e:?}");
    set(dir.path(), Some(99u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("another version");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(99), .. }), "{e:?}");
    // Version 1 is the store from before Story 2.7's city tables: refused by version, not opened without a roster.
    set(dir.path(), Some(1u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-1 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(1), expected: FORMAT_VERSION }), "{e:?}");
    // Version 2 is the store from before Story 5.1a's city key table: refused by version, not opened with no city key.
    set(dir.path(), Some(2u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-2 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(2), expected: FORMAT_VERSION }), "{e:?}");
    // Version 3 is the store from before Story 5.5's wider city row (16-byte counters): refused by version, not misread.
    set(dir.path(), Some(3u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-3 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(3), expected: FORMAT_VERSION }), "{e:?}");
    // Version 4 is the store from before Story 5.2's award table: refused by version, not opened with no award journal.
    set(dir.path(), Some(4u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-4 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(4), expected: FORMAT_VERSION }), "{e:?}");
    // Version 5 is the store from before Story 2.6c's nullifier count (DW-125): refused by version, not opened with no count.
    set(dir.path(), Some(5u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-5 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(5), expected: FORMAT_VERSION }), "{e:?}");
    // Version 6 is the store from before Story 8.3's Foundation table (the 15-table schema): refused, never silently migrated.
    set(dir.path(), Some(6u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-6 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(6), expected: FORMAT_VERSION }), "{e:?}");
    // Version 7 is the store from before Story 5.4's `minted` counter (101-byte city rows): refused by version, not misread.
    set(dir.path(), Some(7u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-7 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(7), expected: FORMAT_VERSION }), "{e:?}");
    // Version 8 is the store from before Story 9.1's award journal key lengths and award indexes: refused, not misread.
    set(dir.path(), Some(8u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-8 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(8), expected: FORMAT_VERSION }), "{e:?}");
    // Version 9 is the store from before Story 9.2's wider chain records (leaf span and public-note openings): refused, not misread.
    set(dir.path(), Some(9u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-9 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(9), expected: FORMAT_VERSION }), "{e:?}");
    // Version 10 is the store from before Story 4.4's `accumulated_difficulty` (the retirement rule's `A(h)`): refused, not misread.
    set(dir.path(), Some(10u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-10 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(10), expected: FORMAT_VERSION }), "{e:?}");
    // Version 11 is the store from before Story 6.4's journal-eviction cursor: refused by version, so a binary that can evict never opens
    // a store a version-11 binary wrote, and a version-11 binary never opens one that has no journal below its floor.
    set(dir.path(), Some(11u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-11 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(11), expected: FORMAT_VERSION }), "{e:?}");
    // Version 12 is the store from before Story 1.24's per-city amount in the roster record: refused by version, not misread.
    set(dir.path(), Some(12u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-12 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(12), expected: FORMAT_VERSION }), "{e:?}");
    // Version 13 is the store from before Story 14.8a's `two_input_spent` in the chain record: refused by version, not misread.
    set(dir.path(), Some(13u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-13 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(13), expected: FORMAT_VERSION }), "{e:?}");
    // Version 14 is the store from before Story 17.12's `(city, C)` award key and the new C and link hashes: refused by version, not misread.
    set(dir.path(), Some(14u32.to_be_bytes().to_vec()));
    let e = open(dir.path()).err().expect("a version-14 store");
    assert!(matches!(e, AgcStateError::FormatMismatch { found: Some(14), expected: FORMAT_VERSION }), "{e:?}");
    set(dir.path(), Some(FORMAT_VERSION.to_be_bytes().to_vec()));
    assert_eq!(open(dir.path()).ok().expect("the right version opens").tip_height().unwrap(), Some(2));
}

/// The root window evicts (D-55): a state whose window retains `window + 10` heights refuses a rewind that would need what
/// was evicted, by name and before anything is staged, and permits one to the floor.
#[test]
fn agc_state_a_rewind_below_what_the_root_window_retains_is_refused_before_anything_is_staged() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, ROOT_WINDOW_LEN + 12, 10);
    s.roots = RootWindow::from_store_retaining(s.staged.table(AgcTable::Roots), ROOT_WINDOW_LEN + 10).unwrap();
    extend(&mut s, 3, 500);
    let tip = s.tip_height().unwrap().unwrap();
    assert_eq!(tip, ROOT_WINDOW_LEN + 15);
    let floor = s.roots().unwrap().rewind_floor();
    assert_eq!(floor, tip - 10, "retaining window + 10 puts the lowest rewind target 10 below the tip");
    let pre = fingerprint(&s);
    let batches = s.hooks.batches.len();
    let e = s.rewind_to(floor - 1).expect_err("one below the floor");
    assert!(matches!(e, AgcStateError::RewindBelowRetention { target, floor: f } if target == floor - 1 && f == floor), "{e:?}");
    assert_eq!((fingerprint(&s), s.hooks.batches.len()), (pre, batches), "refused before a single delete was staged");
    s.rewind_to(floor).expect("to the floor is permitted");
    s.check_aligned().unwrap();
}

/// **Preview and apply each run a payment check per payment, so a miner previewing its own template pays twice** (D-55 §6).
/// Heiko: accept 2x for 2.6b with the number pinned, and thread the result through in 2.6c. This is the pin: an unpinned
/// cost on the dominant step is how a 2x becomes a 5x with nobody noticing. (Each check is a real UltraHonk verification
/// under `PaymentValidator`; `ModelCheck` counts the calls.)
#[test]
fn agc_state_a_template_built_and_applied_costs_exactly_two_payment_checks_per_payment() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let n = 5usize;
    let payments: Vec<_> = (0..n as u64).map(|i| payment(i, root)).collect();
    let before = check.calls.get();
    let block = build(&mut s, Build::new(payments, 50));
    assert_eq!(check.calls.get() - before, n, "the preview: one check per payment");
    let mid = check.calls.get();
    s.apply_block(&block).unwrap();
    assert_eq!(check.calls.get() - mid, n, "the apply: one check per payment");
    assert_eq!(check.calls.get() - before, 2 * n, "2x, accepted for 2.6b and pinned here; 2.6c threads the preview's result through");
}

// ---- the docstring-versus-assertion lint ------------------------------------------------------------------------------

/// Which `#[test]` functions of `src` claim a relation and fail to assert one (D-55 §6). **Crude and greppable by design.**
///
/// A test *claims a relation* when its name or its doc comment says one of the words below (`agrees with`, `equals`,
/// `replays`, ...). Such a test must contain a comparison assertion (`assert_eq!`, `assert_ne!`, `assert_same_rows(`, a
/// `matches!` inside an `assert!`, or a `==`/`!=` inside an `assert!`); and **no test may discard a value it built**
/// (`let _ = block;`), which is exactly the species the lint exists for: a test whose docstring said *what an apply then
/// derives is what the preview said* assigned a field to a block and threw the block away, so the claim was never
/// evaluated. We removed `x_blocks_replayed` and created a fresh instance of the same species three hundred lines away;
/// this removes the pattern and not only the instance.
///
/// **Second tightening (D-56 item 15):** the assertion must also *mention an identifier from the claim*: a backticked name in
/// the doc comment (each `Path::part` split into its parts), or a long word of the test's name, compared case-insensitively.
/// That catches the demonstrated failure (*"before a single hash"* with only a `pow_verifications` counter asserted)
/// without understanding English.
///
/// ⚠️ **Residual hole, stated in the lint's own source** (a lint that is seventy per cent effective and honest about its
/// thirty is a good tool; one that implies completeness is the exact defect it was built to find). This lint is a text
/// match. It does **not** know: (1) that a claim is phrased with none of the words in `CLAIMS` (*"matches"*, *"is the same
/// as"*, *"mirrors"*) and so is never examined; (2) that an assertion names a claimed identifier but compares the wrong
/// thing (a `len()` where the claim is about content); (3) that an identifier appears in an assertion's message string
/// only; (4) a claim made in a plain `//` comment or in a `#[test]` without a doc; (5) anything in a file that is not in
/// the path list of the test that calls it. A test can satisfy it and still be wrong.
fn relation_claims_without_a_comparison(src: &str, file: &str) -> Vec<String> {
    const CLAIMS: [&str; 7] = ["agrees with", "equals", "equal to", "replays", "replayed", "is what the", "byte for byte"];
    let lines: Vec<&str> = src.lines().collect();
    let mut offenders = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() != "#[test]" {
            i += 1;
            continue;
        }
        // The doc comment is the run of `///` lines above the attribute.
        let mut doc = String::new();
        let mut d = i;
        while d > 0 && lines[d - 1].trim_start().starts_with("///") {
            d -= 1;
            doc.push_str(lines[d]);
            doc.push(' ');
        }
        let Some(f) = (i + 1..lines.len().min(i + 6)).find(|&j| lines[j].trim_start().starts_with("fn ")) else {
            i += 1;
            continue;
        };
        let indent = lines[f].len() - lines[f].trim_start().len();
        let name = lines[f].trim_start()[3..].split('(').next().unwrap_or_default().to_string();
        let mut end = f + 1;
        while end < lines.len() && !(lines[end].len() - lines[end].trim_start().len() == indent && lines[end].trim() == "}") {
            end += 1;
        }
        let body = lines[f..end.min(lines.len())].join("\n");
        let claims = CLAIMS.iter().any(|c| name.replace('_', " ").contains(c) || doc.to_lowercase().contains(c));
        // The identifiers of the claim, and the text of every assertion statement (an `assert*` up to its closing `;`).
        let mut idents: Vec<String> = Vec::new();
        for (n, span) in doc.split('`').enumerate() {
            if n % 2 == 1 {
                idents.extend(
                    span.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .filter(|t| t.len() >= 4)
                        .map(str::to_string),
                );
            }
        }
        // Plus the long words of the test's name, always: a doc's backticked name is one witness of the claim, the name is
        // the other, and either one appearing in an assertion is evidence the assertion is about the claim.
        const GENERIC: [&str; 13] = [
            "state", "equals", "agrees", "with", "same", "replays", "replayed", "bytes", "that", "every", "across", "after",
            "when",
        ];
        idents.extend(name.split('_').filter(|t| t.len() >= 4 && !GENERIC.contains(t)).map(str::to_string));
        for id in &mut idents {
            *id = id.to_lowercase();
        }
        let mut assertions = String::new();
        let mut at = 0;
        while let Some(found) = body[at..].find("assert") {
            let from = at + found;
            let to = body[from..].find(";\n").map_or(body.len(), |e| from + e);
            assertions.push_str(&body[from..to]);
            assertions.push('\n');
            at = to.max(from + 1);
        }
        let assertions = assertions.to_lowercase();
        let names_the_claim = idents.is_empty() || idents.iter().any(|id| assertions.contains(id.as_str()));
        let compares = body.contains("assert_eq!(")
            || body.contains("assert_ne!(")
            || body.contains("assert_same_rows(")
            || body.contains("assert_rejected_and_unchanged(")
            || body.lines().any(|l| l.contains("assert!(") && (l.contains(" == ") || l.contains(" != ") || l.contains("matches!(")))
            || body.contains("assert!(matches!(");
        if claims && !compares {
            offenders.push(format!("{file}: `{name}` claims a relation (name or doc) and its body asserts no comparison"));
        } else if claims && !names_the_claim {
            offenders.push(format!("{file}: `{name}` claims a relation and no assertion mentions any of {idents:?}"));
        }
        for l in body.lines() {
            let t = l.trim();
            if t.starts_with("let _ = ") && t.ends_with(';') && !t.contains('(') && !t.contains('.') {
                offenders.push(format!("{file}: `{name}` discards a value it built: `{t}`"));
            }
        }
        i = end.max(i + 1);
    }
    offenders
}

#[test]
fn agc_state_no_test_claims_a_relation_its_body_never_asserts_and_none_discards_what_it_built() {
    let mut offenders = relation_claims_without_a_comparison(include_str!("tests.rs"), "agc_state/tests.rs");
    offenders.extend(relation_claims_without_a_comparison(include_str!("../atomic.rs"), "atomic.rs"));
    offenders.extend(relation_claims_without_a_comparison(include_str!("../roots.rs"), "roots.rs"));
    offenders.extend(relation_claims_without_a_comparison(include_str!("../block_width.rs"), "block_width.rs"));
    offenders.extend(relation_claims_without_a_comparison(include_str!("../notes.rs"), "notes.rs"));
    offenders.extend(relation_claims_without_a_comparison(include_str!("../nullifiers.rs"), "nullifiers.rs"));
    offenders.extend(relation_claims_without_a_comparison(include_str!("../kv.rs"), "kv.rs"));
    offenders.extend(relation_claims_without_a_comparison(
        include_str!("../../blocks/header_fields.rs"),
        "blocks/header_fields.rs",
    ));
    // The lint is itself checked: it flags the two shapes it exists for.
    let bad = "/// The preview equals the apply.\n#[test]\nfn t() {\n    let block = 1;\n    let _ = block;\n    assert!(true);\n}\n";
    assert_eq!(relation_claims_without_a_comparison(bad, "x").len(), 2, "a relation claim with no comparison, and a discarded value");
    let wrong_thing = "/// `pow_hash` equals the one the header carries.\n#[test]\nfn t() {\n    assert_eq!(1, 1);\n}\n";
    assert_eq!(
        relation_claims_without_a_comparison(wrong_thing, "x").len(),
        1,
        "a comparison that mentions no identifier of the claim"
    );
    assert!(offenders.is_empty(), "{offenders:#?}");
}

// ============================================================================================================================
// Story 2.7: the roster and `demurrage_in[city]`
// ============================================================================================================================

/// Builds and applies one block whose payments are `(n, city, owed)`, each proved against the tip's root.
fn apply_owing<V: PaymentCheck>(s: &mut AgcChainState<V>, specs: &[(u64, u32, u64)], key: u64) -> AgcBlock {
    let root = root_now(s);
    let payments = specs.iter().map(|(n, city, owed)| owing(*n, root, *city, *owed)).collect();
    let b = build(s, Build::new(payments, key));
    s.apply_block(&b).expect("a valid block");
    b
}

fn counters_of<V: PaymentCheck>(s: &AgcChainState<V>, cities: &[u32]) -> Vec<u128> {
    cities.iter().map(|c| s.cities().unwrap().demurrage_in(*c).unwrap()).collect()
}

/// Rows of the three city tables only.
fn city_rows<V: PaymentCheck>(s: &AgcChainState<V>) -> Vec<(AgcTable, Vec<u8>, Vec<u8>)> {
    s.snapshot()
        .unwrap()
        .into_iter()
        .filter(|(t, _, _)| matches!(t, AgcTable::CityRoster | AgcTable::CityCounters | AgcTable::CityJournal))
        .collect()
}

#[test]
fn agc_state_the_genesis_writes_the_whole_roster_once_and_every_counter_starts_at_zero() {
    let s = started(ModelCheck::default());
    let roster = s.cities().unwrap().roster().expect("the genesis wrote the roster");
    assert_eq!(roster.len(), 28_414);
    assert_eq!(s.cities().unwrap().tip_height(), Some(0));
    assert!(roster.iter().all(|r| r.admission_epoch == 0 && r.zone <= 4));
    assert_eq!(counters_of(&s, &[0, 1, 28_413]), vec![0, 0, 0]);
    assert!(s.cities().unwrap().demurrage_in(28_414).is_err(), "off the roster there is no counter");
}

#[test]
fn agc_state_an_accepted_payment_adds_its_owed_to_its_citys_counter_as_a_u128_and_only_that_counter() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 1, 10);
    apply_owing(&mut s, &[(1, 5, 100), (2, 5, 250), (3, 9, u64::MAX)], 20);
    apply_owing(&mut s, &[(4, 9, u64::MAX), (5, 0, 0)], 21);
    // Two credits of 2^64 - 1 pass what a u64 can hold: the counter is a u128.
    assert_eq!(counters_of(&s, &[5, 9, 0, 1]), vec![350, 2 * u128::from(u64::MAX), 0, 0]);
    assert!(counters_of(&s, &[9])[0] > u128::from(u64::MAX));
}

#[test]
fn agc_state_a_rejected_block_credits_nothing_even_for_the_payments_before_the_refused_one() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 1, 10);
    // Refused by the payment check (the double spend of an earlier nullifier), after a valid payment that owes.
    apply_owing(&mut s, &[(1, 3, 10)], 20);
    let root2 = root_now(&s);
    let bad = build(&mut s, Build::unchecked(vec![owing(2, root2, 3, 77), owing(1, root2, 4, 88)], 21));
    assert_rejected_and_unchanged(&mut s, &bad, "a double spend after a payment that owes", |e| {
        matches!(e, AgcStateError::Payment { index: 1, reason: RejectReason::NullifierAlreadySpent })
    });
    assert_eq!(counters_of(&s, &[3, 4]), vec![10, 0], "the refused block's first payment did not credit city 3");
}

/// The auditability claim, run for real: re-add every `(city, owed)` from the blocks alone and compare each counter.
#[test]
fn agc_state_an_observer_who_re_adds_every_city_and_owed_from_the_blocks_matches_every_counter() {
    use super::audit::{audit_city_counters, re_add, AuditError};
    let mut s = started(ModelCheck::default());
    let mut blocks = extend(&mut s, 1, 10);
    blocks.push(apply_owing(&mut s, &[(1, 5, 100), (2, 5, 250), (3, 28_413, 7)], 20));
    blocks.push(apply_owing(&mut s, &[(4, 5, 1), (5, 0, 9)], 21));
    blocks.extend(extend(&mut s, 1, 30));
    blocks.push(apply_owing(&mut s, &[(6, 28_413, 11)], 22));
    audit_city_counters(&s, blocks.iter()).expect("the sum of the payments is every counter");
    let sums = re_add(blocks.iter()).unwrap();
    assert_eq!(sums.get(&5), Some(&351));
    assert_eq!(sums.get(&28_413), Some(&18));
    assert_eq!(counters_of(&s, &[5, 28_413, 0]), vec![351, 18, 9]);

    // A block whose `owed` was altered under its genuine header is not the chain's block: refused, never blamed on the
    // node's counter (the body root is recomputed).
    let mut forged = blocks.clone();
    forged[2].body.payments[0].owed += 1;
    assert!(
        matches!(audit_city_counters(&s, forged.iter()), Err(AuditError::NotTheChain(m)) if m.contains("body")),
        "an edited owed is refused by the body root"
    );
    let mut forged_city = blocks.clone();
    forged_city[2].body.payments[0].city = 6;
    assert!(matches!(audit_city_counters(&s, forged_city.iter()), Err(AuditError::NotTheChain(m)) if m.contains("body")));
    // A block list that is not the chain is refused, not compared.
    assert!(matches!(audit_city_counters(&s, blocks[1..].iter()), Err(AuditError::NotTheChain(_))));
    // A broken link, a height gap and a wrong last block are each refused as not the chain.
    let mut broken_link = blocks.clone();
    broken_link[2].header.prev_hash = FixedHash::from([9u8; 32]);
    assert!(matches!(audit_city_counters(&s, broken_link.iter()), Err(AuditError::NotTheChain(m)) if m.contains("link")));
    let mut gap = blocks.clone();
    gap[2].header.height += 1;
    assert!(matches!(audit_city_counters(&s, gap.iter()), Err(AuditError::NotTheChain(m)) if m.contains("height")));
    let mut wrong_last = blocks.clone();
    wrong_last.last_mut().unwrap().header.nonce += 1;
    assert!(matches!(audit_city_counters(&s, wrong_last.iter()), Err(AuditError::NotTheChain(m)) if m.contains("tip")));
}

/// The case the audit exists for: the blocks are honest and the node's stored counter is not. An observer re-adding the
/// blocks names that city, with what the blocks add up to and what the node holds, and no other city.
#[test]
fn agc_state_the_audit_names_a_city_whose_stored_counter_was_tampered_and_no_other() {
    use super::audit::{audit_city_counters, AuditError};
    use crate::chain_storage::kv::open_chain_state_env;
    let dir = tempfile::tempdir().unwrap();
    let blocks = {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        let mut blocks = extend(&mut s, 1, 10);
        blocks.push(apply_owing(&mut s, &[(1, 5, 100), (2, 28_413, 7)], 20));
        audit_city_counters(&s, blocks.iter()).expect("honest blocks, honest counters");
        blocks
    };
    // Raise city 5's counter by one and give city 8, never paid, a counter: on disk, outside the state.
    {
        let mut env = open_chain_state_env(dir.path(), LMDBConfig::default()).unwrap();
        let row = |city: u32, n: u128| {
            let mut r = env.city_counters.get(&city.to_be_bytes()).unwrap().unwrap_or_else(|| vec![0u8; 117]);
            r[..16].copy_from_slice(&n.to_be_bytes());
            r
        };
        let (r5, r8) = (row(5, 101), row(8, 3));
        env.city_counters.put(&5u32.to_be_bytes(), &r5).unwrap();
        env.city_counters.put(&8u32.to_be_bytes(), &r8).unwrap();
    }
    let s = reopen(dir.path());
    match audit_city_counters(&s, blocks.iter()) {
        Err(AuditError::Mismatches(m)) => {
            let got: Vec<_> = m.iter().map(|x| (x.city, x.re_added, x.recorded)).collect();
            assert_eq!(got, vec![(5, 100, 101), (8, 0, 3)]);
        },
        other => panic!("expected the two tampered cities, got {other:?}"),
    }
}

#[test]
fn agc_state_a_reorg_restores_every_counter_to_a_fresh_build_of_the_new_branch() {
    let (mut x, mut y, _) = two_states_sharing(3);
    apply_owing(&mut x, &[(1, 5, 100), (2, 6, 200)], 100); // branch A credits cities 5 and 6
    apply_owing(&mut x, &[(3, 5, 1_000)], 101);
    let root_y = root_now(&y);
    let b1 = build(&mut y, Build::new(vec![owing(10, root_y, 6, 5), owing(11, root_y, 7, 6)], 200));
    y.apply_block(&b1).unwrap(); // branch B credits cities 6 and 7
    let b2 = extend(&mut y, 1, 201);
    let branch_b: Vec<AgcBlock> = std::iter::once(b1).chain(b2).collect();
    assert_eq!(counters_of(&x, &[5, 6, 7]), vec![1_100, 200, 0]);
    reorg_in_tests(&mut x, 3, &branch_b).expect("reorg");
    assert_eq!(counters_of(&x, &[5, 6, 7]), vec![0, 5, 6], "city 5 lost branch A's credits, 6 and 7 hold branch B's");
    assert_same_rows(&city_rows(&x), &city_rows(&y), "the city tables after the reorg against a fresh build of branch B");
    assert_same_rows(&x.snapshot().unwrap(), &y.snapshot().unwrap(), "and every other table too");
}

#[test]
fn agc_state_a_rewind_to_genesis_leaves_the_roster_and_zero_counters_and_the_blocks_credit_again_on_reapply() {
    let mut x = started(ModelCheck::default());
    let fresh = started(ModelCheck::default());
    let mut blocks = extend(&mut x, 1, 10);
    blocks.push(apply_owing(&mut x, &[(1, 12, 40), (2, 13, 41)], 20));
    blocks.push(apply_owing(&mut x, &[(3, 12, 2)], 21));
    let after = counters_of(&x, &[12, 13]);
    assert_eq!(after, vec![42, 41]);
    x.rewind_to(0).unwrap();
    assert_same_rows(&city_rows(&x), &city_rows(&fresh), "the city tables at height 0 against a chain that only has its genesis");
    assert_eq!(counters_of(&x, &[12, 13]), vec![0, 0]);
    for b in &blocks {
        x.apply_block(b).unwrap();
    }
    assert_eq!(counters_of(&x, &[12, 13]), after);
}

/// D-16: a zone is permanent. The roster row is written by `write_genesis_roster` alone, and no operation of the state
/// (an apply, a rewind, a reorg, a second genesis) changes it.
#[test]
fn agc_state_the_roster_rows_are_identical_after_every_operation_and_a_second_genesis_is_refused() {
    let roster_rows = |s: &AgcChainState<ModelCheck>| -> Vec<_> {
        s.snapshot().unwrap().into_iter().filter(|(t, _, _)| *t == AgcTable::CityRoster).collect()
    };
    let mut x = started(ModelCheck::default());
    let genesis_rows = roster_rows(&x);
    assert_eq!(genesis_rows.len(), 2, "the roster and the hash of the file it came from");
    extend(&mut x, 2, 10);
    apply_owing(&mut x, &[(1, 5, 9)], 20);
    assert_eq!(roster_rows(&x), genesis_rows, "after applies");
    x.rewind_to(0).unwrap();
    assert_eq!(roster_rows(&x), genesis_rows, "after a rewind to the genesis");
    assert!(matches!(x.apply_genesis(), Err(AgcStateError::AlreadyInitialised)));
    let branch = {
        let mut y = started(ModelCheck::default());
        extend(&mut y, 2, 50)
    };
    reorg_in_tests(&mut x, 0, &branch).unwrap();
    assert_eq!(roster_rows(&x), genesis_rows, "after a reorg from the genesis");
    // The engine itself refuses a second write, even called directly.
    assert!(matches!(
        x.cities.write_genesis_roster(),
        Err(crate::chain_storage::city_counters::CityError::RosterAlreadyWritten)
    ));
}

/// The crash test for the counters (§5.2z): a fault at every write index of an apply that credits cities leaves the
/// pre-state or the post-state, and the counters are never ahead of or behind the chain index after a restart.
#[test]
fn agc_state_a_fault_at_every_write_index_of_a_crediting_apply_never_leaves_a_counter_ahead_of_the_chain() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = reopen(dir.path());
    s.apply_genesis().unwrap();
    extend(&mut s, 2, 10);
    apply_owing(&mut s, &[(1, 5, 100)], 20);
    let pre = fingerprint(&s);
    let pre_counters = counters_of(&s, &[5, 6]);
    let root = root_now(&s);
    let block = build(&mut s, Build::new(vec![owing(2, root, 5, 7), owing(3, root, 6, 8)], 21));
    let mut twin = started(ModelCheck::default());
    extend(&mut twin, 2, 10);
    apply_owing(&mut twin, &[(1, 5, 100)], 20);
    let n = twin.apply_block(&block).unwrap().writes;
    for i in 0..=n {
        s.inject_fault_at(Some(i));
        assert!(s.apply_block(&block).is_err(), "a fault at write {i}");
        drop(s);
        s = reopen(dir.path());
        assert_eq!(fingerprint(&s), pre, "a fault at write {i}");
        assert_eq!(counters_of(&s, &[5, 6]), pre_counters, "a fault at write {i} moved a counter");
        assert_eq!(s.cities().unwrap().tip_height(), s.tip_height().unwrap(), "counters and chain at one height");
    }
    s.apply_block(&block).unwrap();
    assert_eq!(counters_of(&s, &[5, 6]), vec![107, 8]);
    drop(s);
    s = reopen(dir.path());
    assert_eq!(counters_of(&s, &[5, 6]), vec![107, 8], "and the credit survives a restart");
    // A fault in the rewind of that block leaves the counters of the pre-rewind state or the rewound one.
    let (rewound, rewind_writes) = {
        let mut t = twin;
        t.hooks.batches.clear();
        t.rewind_to(3).unwrap();
        (fingerprint(&t), t.hooks.batches[0])
    };
    let post = fingerprint(&s);
    for i in 0..=rewind_writes {
        s.inject_fault_at(Some(i));
        assert!(s.rewind_to(3).is_err());
        drop(s);
        s = reopen(dir.path());
        assert_eq!(fingerprint(&s), post, "a fault at write {i} of the rewind");
    }
    s.rewind_to(3).unwrap();
    assert_eq!(fingerprint(&s), rewound);
    assert_eq!(counters_of(&s, &[5, 6]), pre_counters);
}

/// A store that holds a chain and a roster other than the frozen one is refused, never opened.
#[test]
fn agc_state_a_store_whose_roster_is_not_the_frozen_one_or_is_missing_is_refused_at_open() {
    use crate::chain_storage::{atomic::LmdbAtomicStore, kv::open_chain_state_env};
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
    }
    // Flip one city's zone in the stored roster, outside the state (a corrupt or tampered disk).
    {
        let mut env = open_chain_state_env(dir.path(), LMDBConfig::default()).unwrap();
        let mut row = env.city_roster.get(&[0x00]).unwrap().unwrap();
        assert!(row.len() >= 13, "a roster record is 13 bytes");
        row[12] = (row[12] + 1) % 5;
        env.city_roster.put(&[0x00], &row).unwrap();
    }
    let err = AgcChainState::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        randomx(),
    )
    .err()
    .expect("a tampered roster must refuse");
    assert!(matches!(err, AgcStateError::Cities(crate::chain_storage::city_counters::CityError::StoredRosterMismatch(_))), "{err:?}");
}

// ============================================================================================================================
// Story 5.1a: `city_key[city]`, the trust root of Mechanism 3
// ============================================================================================================================

/// Rows of the city key table only.
fn key_rows<V: PaymentCheck>(s: &AgcChainState<V>) -> Vec<(AgcTable, Vec<u8>, Vec<u8>)> {
    s.snapshot().unwrap().into_iter().filter(|(t, _, _)| *t == AgcTable::CityKeys).collect()
}

/// The genesis writes the whole key table in its own batch (§5.2z): 28,414 distinct keys, in the roster's order, one row and the
/// hash of the file it came from.
#[test]
fn agc_state_the_genesis_writes_28414_distinct_city_keys_in_its_one_batch() {
    let s = started(ModelCheck::default());
    let keys = s.city_keys().unwrap();
    assert!(keys.is_written());
    let rows = key_rows(&s);
    assert_eq!(rows.len(), 2, "the key table and the hash of the file it came from");
    let table = &rows.iter().find(|(_, k, _)| k == &vec![0x00]).expect("the table row").2;
    // Story 23.3 (D-844): a row is a 64-byte hybrid key, `ed25519_pk ‖ slh_pk`.
    assert_eq!(table.len(), 28_414 * 64);
    let distinct: std::collections::HashSet<&[u8]> = table.chunks_exact(64).collect();
    assert_eq!(distinct.len(), 28_414, "D-45 item 4: distinct keys, not one key repeated");
    assert_eq!(keys.key(0).unwrap().as_slice(), &table[..64], "city 0 is the first row of the roster's order");
    assert_eq!(keys.key(28_413).unwrap().as_slice(), &table[28_413 * 64..]);
    assert_eq!(keys.key(28_414), None);
    // A zero signature verifies under no key.
    assert!(!keys.verify_city_sig(0, b"an award", &[0u8; 64]));
    assert!(!keys.verify_city_sig(0, &[7u8; 32], &[0u8; 7_920]));
    // Story 9.3 (D-129): a LocalNet state's genesis writes the LocalNet set, not the placeholder, so the network reaches the
    // key engine through `Engines::open`: the table is that set's bytes, the hash row is its hash, and the published seed signs.
    use crate::chain_storage::city_keys::{CityKeySet, CITY_KEYS_LOCALNET_SHA256};
    assert_eq!(NET, Network::LocalNet);
    assert_eq!(table, &CityKeySet::frozen_for(Network::LocalNet).unwrap().encode());
    let hash = &rows.iter().find(|(_, k, _)| k != &vec![0x00]).expect("the hash row").2;
    assert_eq!(hex::encode(hash), CITY_KEYS_LOCALNET_SHA256);
    use sha2::{Digest, Sha256};
    // Story 23.3 (D-844): the published LocalNet secrets of city 0 (both halves) sign a 32-byte digest.
    let digest: [u8; 32] = Sha256::digest(b"an award").into();
    let sig = crate::chain_storage::authority_sig::localnet_city_secret(0).sign(&digest);
    assert!(keys.verify_city_sig(0, &digest, &sig), "the published LocalNet secrets of city 0 sign on a LocalNet state");
}

/// Story 9.3 (D-129), the other direction: a TestNet or MainNet state's genesis writes the placeholder set and its hash through
/// `Engines::open`, never the LocalNet set whose secrets are published, so a network that does not reach the key engine fails here.
#[test]
fn agc_state_a_testnet_or_mainnet_genesis_writes_the_placeholder_key_set() {
    use crate::chain_storage::city_keys::{CityKeySet, CITY_KEYS_LOCALNET_SHA256, CITY_KEYS_SHA256};
    for network in [Network::TestNet, Network::MainNet] {
        let rules = BaseNodeConsensusManager::builder(network).build().expect("rules");
        let mut s = AgcChainState::open_with(network, rules, Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx())
            .expect("open");
        s.apply_genesis().expect("genesis");
        let rows = key_rows(&s);
        assert_eq!(rows.len(), 2, "{network}");
        let table = &rows.iter().find(|(_, k, _)| k == &vec![0x00]).expect("the table row").2;
        assert_eq!(table, &CityKeySet::frozen().unwrap().encode(), "{network}: the placeholder set");
        assert_ne!(table, &CityKeySet::frozen_for(Network::LocalNet).unwrap().encode(), "{network}");
        let hash = hex::encode(&rows.iter().find(|(_, k, _)| k != &vec![0x00]).expect("the hash row").2);
        assert_eq!(hash, CITY_KEYS_SHA256, "{network}");
        assert_ne!(hash, CITY_KEYS_LOCALNET_SHA256, "{network}");
    }
}

/// The key rows are identical after every operation the state has: an apply, a rewind to the genesis, a reorg from it, and a
/// second genesis, which is refused. The engine itself refuses a second write too.
#[test]
fn agc_state_the_city_key_rows_are_identical_after_every_operation_and_a_second_genesis_is_refused() {
    let mut x = started(ModelCheck::default());
    let genesis_rows = key_rows(&x);
    extend(&mut x, 2, 10);
    apply_owing(&mut x, &[(1, 5, 9)], 20);
    assert_eq!(key_rows(&x), genesis_rows, "after applies");
    x.rewind_to(0).unwrap();
    assert_eq!(key_rows(&x), genesis_rows, "after a rewind to the genesis");
    assert!(matches!(x.apply_genesis(), Err(AgcStateError::AlreadyInitialised)));
    let branch = {
        let mut y = started(ModelCheck::default());
        extend(&mut y, 2, 50)
    };
    reorg_in_tests(&mut x, 0, &branch).unwrap();
    assert_eq!(key_rows(&x), genesis_rows, "after a reorg from the genesis");
    assert!(matches!(
        x.city_keys.write_genesis_keys(),
        Err(crate::chain_storage::city_keys::CityKeyStoreError::AlreadyWritten)
    ));
}

/// The crash test for the key table (§5.2z, the story's own): a fault at **every** write index of the genesis batch, against a
/// real LMDB store restarted from disk each time, leaves the empty store or the whole genesis, **never the chain without its keys
/// and never keys without the chain**. The batch is checked to actually contain the key table's two writes.
#[test]
fn agc_state_a_fault_at_every_write_index_of_the_genesis_never_leaves_a_chain_without_its_city_keys() {
    let mut twin = mem_state(ModelCheck::default());
    let n = twin.apply_genesis().unwrap().writes;
    let twin_rows = twin.snapshot().unwrap();
    assert_eq!(twin_rows.iter().filter(|(t, _, _)| *t == AgcTable::CityKeys).count(), 2, "the batch holds the key table's writes");
    for i in 0..=n {
        let dir = tempfile::tempdir().unwrap();
        let mut s = reopen(dir.path());
        s.inject_fault_at(Some(i));
        assert!(s.apply_genesis().is_err(), "a fault at write {i}");
        // In the same process, without a reopen: the rebuild that follows the fault forgets the keys it had staged, so the
        // engine reports none written and a retried genesis is not refused as `AlreadyWritten`.
        assert!(!s.city_keys().unwrap().is_written(), "a fault at write {i} left the engine believing its keys written");
        let retried = s.apply_genesis().map(|_| ());
        assert!(retried.is_ok(), "a fault at write {i}: the genesis retried in-process: {retried:?}");
        assert!(s.city_keys().unwrap().is_written());
        drop(s);
        // And on a fresh store, the same fault, observed after a reopen.
        let dir = tempfile::tempdir().unwrap();
        let mut s = reopen(dir.path());
        s.inject_fault_at(Some(i));
        assert!(s.apply_genesis().is_err(), "a fault at write {i}");
        drop(s);
        let s = reopen(dir.path());
        let has_chain = s.tip().unwrap().is_some();
        let key_row_count = key_rows(&s).len();
        assert_eq!(has_chain, key_row_count == 2, "a fault at write {i}: chain {has_chain}, key rows {key_row_count}");
        assert_eq!(s.city_keys().unwrap().is_written(), has_chain, "a fault at write {i}");
        assert!(has_chain == false, "a fault at write {i} cannot have committed the genesis");
    }
}

/// A fault at every write index of an apply and of a rewind leaves the key rows exactly as the genesis wrote them: no block's
/// batch writes the table, and no partial batch can disturb it.
#[test]
fn agc_state_a_fault_at_every_write_index_of_an_apply_leaves_the_city_key_rows_as_the_genesis_wrote_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = reopen(dir.path());
    s.apply_genesis().unwrap();
    extend(&mut s, 2, 10);
    let genesis_rows = key_rows(&s);
    let root = root_now(&s);
    let block = build(&mut s, Build::new(vec![owing(1, root, 5, 123)], 77));
    let mut twin = started(ModelCheck::default());
    extend(&mut twin, 2, 10);
    let n = twin.apply_block(&block).unwrap().writes;
    for i in 0..=n {
        s.inject_fault_at(Some(i));
        assert!(s.apply_block(&block).is_err());
        drop(s);
        s = reopen(dir.path());
        assert_eq!(key_rows(&s), genesis_rows, "a fault at write {i} of an apply touched the key table");
    }
    s.apply_block(&block).unwrap();
    assert_eq!(key_rows(&s), genesis_rows, "the committed block left the key table alone");
}

/// A store that holds a chain and a key table other than the frozen one is refused, and so is one that holds a chain and none.
#[test]
fn agc_state_a_store_whose_city_keys_are_not_the_frozen_set_or_are_missing_is_refused_at_open() {
    use crate::chain_storage::{atomic::LmdbAtomicStore, kv::open_chain_state_env};
    let open = |dir: &std::path::Path| {
        AgcChainState::open_with(
            NET,
            rules(),
            Box::new(LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap()),
            ModelCheck::default(),
            randomx(),
        )
        .err()
        .expect("a store with a bad key table must refuse")
    };
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
    }
    // Flip one bit of city 3's key outside the state (a corrupt or tampered disk).
    let original = {
        let mut env = open_chain_state_env(dir.path(), LMDBConfig::default()).unwrap();
        let original = env.city_keys.get(&[0x00]).unwrap().unwrap();
        let mut row = original.clone();
        row[3 * 32] ^= 1;
        env.city_keys.put(&[0x00], &row).unwrap();
        original
    };
    let err = open(dir.path());
    assert!(
        matches!(err, AgcStateError::CityKeys(crate::chain_storage::city_keys::CityKeyStoreError::StoredMismatch(_))),
        "{err:?}"
    );
    // Restored, it opens; the row deleted (a chain with no keys), it is refused by name.
    {
        let mut env = open_chain_state_env(dir.path(), LMDBConfig::default()).unwrap();
        env.city_keys.put(&[0x00], &original).unwrap();
    }
    drop(reopen(dir.path()));
    {
        let mut env = open_chain_state_env(dir.path(), LMDBConfig::default()).unwrap();
        env.city_keys.delete(&[0x00]).unwrap();
        env.city_keys.delete(&[0x01]).unwrap();
    }
    let err = open(dir.path());
    assert!(
        matches!(err, AgcStateError::CityKeys(crate::chain_storage::city_keys::CityKeyStoreError::KeysMissing)),
        "{err:?}"
    );
}

// ============================================================================================================================
// Story 5.5: the epoch boundary opens every city's cap, inside the boundary block's one batch (D-51)
// ============================================================================================================================

/// The first block of epoch 1 (height `EPOCH_LEN`, localnet's 10: Story 8.7a, DW-186) opens every city's cap before its credits;
/// no other block does, and a rewind of that block puts the rows back as they were. Real `apply_block` / `rewind_to`, no rig.
#[test]
fn agc_state_the_first_block_of_an_epoch_opens_every_citys_cap_and_a_rewind_undoes_it() {
    let boundary = EPOCH_LEN;
    let mut s = started(ModelCheck::default());
    extend(&mut s, boundary - 2, 10);
    let rows_before = city_rows(&s);
    assert!(s.cities().unwrap().state(0).unwrap().cap_epoch.is_none(), "no epoch opened mid-epoch 0");
    extend(&mut s, 1, 900_000);
    assert_eq!(s.tip_height().unwrap(), Some(boundary - 1));
    assert_eq!(city_rows(&s).len(), rows_before.len() + 1, "the last block of epoch 0 only adds its journal record");
    // A credit big enough that a base measured AFTER it would be 10% of a million AGC, far above a
    // young city's plain cap: the cap equal to 10 % of the pre-credit holding is what shows the boundary was measured before the block's credits.
    let owed = 1_000_000 * phase1_math::COIN as u64;
    let root = root_now(&s);
    let b = build(&mut s, Build::new(vec![owing(1, root, 5, owed)], 900_001));
    s.apply_block(&b).expect("the boundary block");
    assert_eq!(s.tip_height().unwrap(), Some(boundary));
    let c = s.cities().unwrap();
    for city in [0u32, 5, 28_413] {
        let st = c.state(city).unwrap();
        assert_eq!(st.cap_epoch, Some(1), "city {city}");
        let rate = c.roster().unwrap().get(city).unwrap().genesis_rate();
        assert_eq!(st.epoch_cap, rate / 12 * 10 / 100, "city {city}: month 1, a plain 10 % (D-209)");
    }
    assert_eq!(c.demurrage_in(5).unwrap(), u128::from(owed), "the block's credit is applied after the boundary");
    assert!(c.available(5, 1).unwrap() * 10 / 100 > c.state(5).unwrap().epoch_cap, "a post-credit base would differ");
    s.rewind_to(boundary - 1).unwrap();
    assert!(s.cities().unwrap().state(0).unwrap().cap_epoch.is_none(), "the rewind put every row back");
    assert_eq!(s.cities().unwrap().demurrage_in(5).unwrap(), 0);
}

// ============================================================================================================================
// Story 5.2, carried in the block by Story 2.18: Mechanism 3's items are in the block's body (bound by `body_root`), judged in a
// pre-stage pass over scratch rows (the BLOCK's fault when refused), applied in the block's one atomic batch, each paying its
// fee from its city's treasury (D-128). design.md §2, §5.2z.
// ============================================================================================================================

mod awards {
    use std::sync::{Arc, OnceLock};

    #[allow(unused_imports)]
    use ed25519_dalek::{Signer, SigningKey};
    use crate::chain_storage::authority_sig::test_keys::TestKey;
    use phase1_math::{CancelTerms, COIN};

    use super::*;
    use crate::{
        blocks::agc_block::{item_fee, signed_sync, StageAction, WireItem},
        chain_storage::{
            awards::{AwardDigest, CancelDigest, SignedAward, SignedCancel},
            city_keys::{CityKeySet, CityKeys},
            kv::open_chain_state_env,
        },
    };

    const CITY: u32 = 5;
    const C: [u8; 32] = [7; 32];

    /// The throwaway key for `CITY`, and the frozen set with it installed. Built once: 28,414 points are validated.
    pub(super) fn signer() -> &'static (TestKey, Arc<CityKeySet>) {
        static S: OnceLock<(TestKey, Arc<CityKeySet>)> = OnceLock::new();
        S.get_or_init(|| {
            let sk = TestKey::from_bytes(&rand::random::<[u8; 32]>());
            let set = CityKeySet::frozen().unwrap().repointed_for_test(CITY, sk.verifying_key().to_bytes());
            (sk, Arc::new(set))
        })
    }

    /// Story 9.12 (D-204 P-2): switches the first-release wait OFF for a test that is about something else (a release's note, a mint, a
    /// fee). Tests of the rule itself (`..first_release..`) never call it. A state reloaded from disk gets the network's depth back.
    pub(super) fn relax_first_release<V: PaymentCheck>(s: &mut AgcChainState<V>) {
        s.awards.set_first_release_depth(0);
    }

    /// Installs the throwaway key in the state's key table, in memory only. A rebuild from disk (every recovery) puts the
    /// frozen one back, so a test arms before each attempt that may be followed by one.
    fn arm<V: PaymentCheck>(s: &mut AgcChainState<V>) {
        s.city_keys = CityKeys::with_set_for_test(signer().1.clone());
    }

    fn terms(total: u128) -> phase1_math::AwardTerms {
        phase1_math::AwardTerms {
            code: [0x0C; 32],
            city: CITY,
            total,
            schedule: vec![2500, 5000, 7500, 10_000],
            commitment: C,
            expiry_epoch: 6,
        }
    }

    fn sign_terms(t: phase1_math::AwardTerms, key: &TestKey) -> SignedAward {
        SignedAward { signature: key.sign(&t.digest(&crate::chain_storage::chain_binding::test_genesis())).to_bytes(), terms: t }
    }

    fn signed(total: u128, key: &TestKey) -> SignedAward {
        sign_terms(terms(total), key)
    }

    /// A `C` that registration accepts for the byte `c` (D-135 item 1b refuses one at or above the modulus, whose top byte is 0x30):
    /// `[c; 32]` with the top byte masked, so every distinct `c` stays a distinct, canonical `C`.
    pub(super) fn canonical_c(c: u8) -> [u8; 32] {
        let mut b = [c; 32];
        b[0] &= 0x1f;
        b
    }

    fn signed_c(c: u8, total: u128, key: &TestKey) -> SignedAward {
        sign_terms(phase1_math::AwardTerms { commitment: canonical_c(c), ..terms(total) }, key)
    }

    fn cancel_of(award: &SignedAward, key: &TestKey) -> SignedCancel {
        let t = CancelTerms { code: award.terms.code, city: award.terms.city, commitment: award.terms.commitment };
        SignedCancel { signature: key.sign(&t.digest(&crate::chain_storage::chain_binding::test_genesis())).to_bytes(), terms: t }
    }

    /// The fee of every award in these tests (they all carry four checkpoints, so one wire size).
    fn award_fee() -> u128 {
        item_fee(&signed(1, &signer().0))
    }

    /// A state at height 3 whose city 5 already holds `demurrage` of collected demurrage and an epoch-0 cap of `cap`. A block at
    /// epoch 0 never opens the epoch itself (that is the boundary block's job, 10 blocks up on LocalNet), so the row is written to
    /// disk, as the audit test does, between two opens.
    fn awardable_with(dir: &std::path::Path, demurrage: u128, cap: u128) -> AgcChainState<ModelCheck> {
        let mut s = reopen(dir);
        s.apply_genesis().unwrap();
        extend(&mut s, 3, 10);
        drop(s);
        {
            let mut env = open_chain_state_env(dir, LMDBConfig::default()).unwrap();
            let mut row = vec![0u8; 117];
            row[0..16].copy_from_slice(&demurrage.to_be_bytes());
            row[64..80].copy_from_slice(&cap.to_be_bytes());
            row[112] = 1; // cap_epoch = Some(0)
            env.city_counters.put(&CITY.to_be_bytes(), &row).unwrap();
        }
        reopen(dir)
    }

    fn awardable(dir: &std::path::Path) -> AgcChainState<ModelCheck> {
        awardable_with(dir, 1_000 * COIN, 100 * COIN)
    }

    const CITY_2: u32 = 6;

    /// DW-895 (Story 1.25): a SECOND city with its own throwaway key, so a template can carry two independent blames (two cities, each
    /// over its own cap). The frozen set with BOTH cities repointed.
    pub(super) fn signer_2() -> &'static (TestKey, Arc<CityKeySet>) {
        static S: OnceLock<(TestKey, Arc<CityKeySet>)> = OnceLock::new();
        S.get_or_init(|| {
            let sk = TestKey::from_bytes(&rand::random::<[u8; 32]>());
            let set = CityKeySet::frozen()
                .unwrap()
                .repointed_for_test(CITY, signer().0.verifying_key().to_bytes())
                .repointed_for_test(CITY_2, sk.verifying_key().to_bytes());
            (sk, Arc::new(set))
        })
    }

    fn arm_both<V: PaymentCheck>(s: &mut AgcChainState<V>) {
        s.city_keys = CityKeys::with_set_for_test(signer_2().1.clone());
    }

    /// An award of `CITY_2`, signed by its own key (the commitment byte `c` keeps each distinct).
    fn signed_city_2(c: u8, total: u128) -> SignedAward {
        sign_terms(phase1_math::AwardTerms { commitment: canonical_c(c), city: CITY_2, ..terms(total) }, &signer_2().0)
    }

    /// `awardable`, with `CITY_2` seeded the same way (1,000 coins of demurrage, an epoch-0 cap of 100).
    fn awardable_two_cities(dir: &std::path::Path) -> AgcChainState<ModelCheck> {
        let mut s = reopen(dir);
        s.apply_genesis().unwrap();
        extend(&mut s, 3, 10);
        drop(s);
        {
            let mut env = open_chain_state_env(dir, LMDBConfig::default()).unwrap();
            for city in [CITY, CITY_2] {
                let mut row = vec![0u8; 117];
                row[0..16].copy_from_slice(&(1_000 * COIN).to_be_bytes());
                row[64..80].copy_from_slice(&(100 * COIN).to_be_bytes());
                row[112] = 1; // cap_epoch = Some(0)
                env.city_counters.put(&city.to_be_bytes(), &row).unwrap();
            }
        }
        reopen(dir)
    }

    fn award_rows<V: PaymentCheck>(s: &AgcChainState<V>) -> usize {
        s.snapshot().unwrap().iter().filter(|(t, ..)| *t == AgcTable::Awards).count()
    }

    fn is_item(e: &AgcStateError, kind: &str, reason_has: &str) -> bool {
        matches!(e, AgcStateError::Item { kind: k, reason, .. } if *k == kind && reason.contains(reason_has))
    }

    /// **The crash test for the award table (D-50, §5.2z).** A fault at every write index of a block that carries an
    /// award, then of the rewind that undoes it: after each, a restart finds exactly the pre-state or exactly the
    /// post-state, never between: the award, the counters it encumbers and pays its fee from, and the chain index are one batch.
    #[test]
    fn agc_state_a_fault_at_every_write_index_of_a_block_that_registers_an_award_leaves_the_pre_state_or_the_post_state() {
        let (dir, twin_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let key = &signer().0;
        let award = signed(10 * COIN, key);
        let mut s = awardable(dir.path());
        arm(&mut s);
        let pre = fingerprint(&s);
        let pre_encumbered = s.cities().unwrap().state(CITY).unwrap().encumbered_total;
        let block = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award.clone()], vec![]));

        // The twin learns the batch sizes: the same chain, the same seeded row, the same block.
        let mut twin = awardable(twin_dir.path());
        arm(&mut twin);
        let n = twin.apply_block(&block).unwrap().writes;
        let n_plain = {
            let plain_dir = tempfile::tempdir().unwrap();
            let mut plain = awardable(plain_dir.path());
            let plain_block = build(&mut plain, Build::new(Vec::new(), 77));
            plain.apply_block(&plain_block).unwrap().writes
        };
        assert!(n > n_plain, "the award adds writes to the block's batch ({n} vs {n_plain})");

        for i in 0..=n {
            arm(&mut s);
            s.inject_fault_at(Some(i));
            assert!(s.apply_block(&block).is_err(), "a fault at write {i}");
            drop(s);
            s = reopen(dir.path());
            assert_eq!(fingerprint(&s), pre, "a fault at write {i} left the state between");
            assert!(s.awards().unwrap().get(&C).unwrap().is_none(), "a fault at write {i} left an award behind");
            assert_eq!(s.cities().unwrap().state(CITY).unwrap().encumbered_total, pre_encumbered, "write {i}");
            assert_eq!(s.cities().unwrap().state(CITY).unwrap().outflow, 0, "a fault at write {i} left a fee paid");
        }

        arm(&mut s);
        let applied = s.apply_block(&block).expect("with no fault it lands");
        assert_eq!(applied.writes, n);
        let post = fingerprint(&s);
        assert_ne!(post, pre);
        let stored = s.awards().unwrap().get(&C).unwrap().expect("registered");
        assert_eq!(stored.award.encumbered, 10 * COIN);
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().encumbered_total, pre_encumbered + 10 * COIN);
        drop(s);
        s = reopen(dir.path());
        assert_eq!(fingerprint(&s), post, "a restart after the commit: the post-state exactly");
        assert_eq!(s.awards().unwrap().get(&C).unwrap().unwrap().terms, terms(10 * COIN));

        // The rewind of that block: one batch, faulted at every index.
        twin.hooks.batches.clear();
        twin.rewind_to(3).unwrap();
        let size = twin.hooks.batches[0];
        for i in 0..=size {
            s.inject_fault_at(Some(i));
            assert!(s.rewind_to(3).is_err(), "rewind write {i}");
            drop(s);
            s = reopen(dir.path());
            assert_eq!(fingerprint(&s), post, "a fault at write {i} of the rewind left the state between");
            assert!(s.awards().unwrap().get(&C).unwrap().is_some(), "write {i}");
        }
        s.rewind_to(3).unwrap();
        assert_eq!(fingerprint(&s), pre, "the rewind put every table back, byte for byte");
        assert!(s.awards().unwrap().get(&C).unwrap().is_none());
        assert_eq!(award_rows(&s), award_rows(&twin), "the award table matches a twin rewound the same way");
    }

    /// Two awards in one block, then the block rewound: every table is back byte for byte (the journal is undone in reverse).
    #[test]
    fn agc_state_a_block_registering_two_awards_then_rewound_restores_every_table_byte_for_byte() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let pre = fingerprint(&s);
        let pre_rows = s.snapshot().unwrap();
        let key = &signer().0;
        let block = build(
            &mut s,
            Build::new(Vec::new(), 77).with_items(vec![signed(40 * COIN, key), signed_c(8, 30 * COIN, key)], vec![]),
        );
        s.apply_block(&block).unwrap();
        assert!(s.awards().unwrap().get(&C).unwrap().is_some());
        assert!(s.awards().unwrap().get(&[8; 32]).unwrap().is_some());
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().encumbered_total, 70 * COIN);
        s.rewind_to(3).unwrap();
        assert_eq!(fingerprint(&s), pre);
        assert_same_rows(&s.snapshot().unwrap(), &pre_rows, "the rewind of a two-award block");
        assert!(s.awards().unwrap().get(&C).unwrap().is_none());
        assert!(s.awards().unwrap().get(&[8; 32]).unwrap().is_none());
    }

    /// ⭐ **A refused item is the BLOCK's fault (D-127 §3.2), never the machine's.** It is judged before anything is staged, so it
    /// goes on the bad-block list like any verdict on a block, and nothing is rebuilt from disk (`recover()` never runs): the
    /// in-memory test key table survives every refusal, which a reload would have replaced with the frozen one.
    #[test]
    fn agc_state_a_block_carrying_a_refused_award_is_refused_as_the_blocks_fault_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let pre = fingerprint(&s);
        let stranger = TestKey::from_bytes(&rand::random::<[u8; 32]>());
        let mut listed = s.bad_blocks().len();
        for (what, bad, reason_has) in [
            ("another key's signature", signed(10 * COIN, &stranger), "signature"),
            ("above the cap", signed(100 * COIN + 1, &signer().0), "commitment cap"),
        ] {
            let block = build(&mut s, Build::unchecked(Vec::new(), 77).with_items(vec![bad], vec![]));
            let e = s.apply_block(&block).expect_err(what);
            assert!(is_item(&e, "award", reason_has), "{what}: {e:?}");
            assert_eq!(e.disposition(), Disposition::RefusesBlock, "{what}");
            assert!(e.is_the_blocks_fault(), "{what}: the block's fault");
            assert!(!e.is_this_nodes_fault(), "{what}: not an `internal` answer");
            assert_eq!(fingerprint(&s), pre, "{what}: the block must change nothing");
            assert!(s.awards().unwrap().get(&C).unwrap().is_none(), "{what}");
            listed += 1;
            assert_eq!(s.bad_blocks().len(), listed, "{what}: the refusal is remembered, like any verdict on a block");
            let again = s.apply_block(&block).expect_err(what);
            assert!(matches!(again, AgcStateError::BadBlock { .. }), "{what}: not judged twice: {again:?}");
        }
        // No `recover()` ran: the key table armed above is still the one in memory, so a valid award still applies WITHOUT re-arming.
        let good = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![signed(10 * COIN, &signer().0)], vec![]));
        s.apply_block(&good).expect("the refusals poisoned and rebuilt nothing");
        assert!(s.awards().unwrap().get(&C).unwrap().is_some());
    }

    /// Two awards in one block share the epoch's one cap, a duplicate `C` in the block is refused, and every award's FEE counts
    /// against the same cap (D-128).
    #[test]
    fn agc_state_awards_in_one_block_share_one_cap_with_their_fees_and_a_duplicate_c_refuses_the_block() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let pre = fingerprint(&s);
        let key = &signer().0;
        let f = award_fee();
        let block = build(
            &mut s,
            Build::unchecked(Vec::new(), 77).with_items(vec![signed(60 * COIN, key), signed_c(8, 60 * COIN, key)], vec![]),
        );
        let e = s.apply_block(&block).expect_err("60 + 60 > the 100 cap");
        assert!(is_item(&e, "award", "commitment cap"), "{e:?}");
        assert_eq!(fingerprint(&s), pre);
        let block = build(
            &mut s,
            Build::unchecked(Vec::new(), 78).with_items(vec![signed(10 * COIN, key), signed(10 * COIN, key)], vec![]),
        );
        let e = s.apply_block(&block).expect_err("same C twice");
        assert!(is_item(&e, "award", "duplicate C"), "{e:?}");
        assert_eq!(fingerprint(&s), pre);
        // 60 + 40 is NOT enough room any more: the two fees are charged to the same cap...
        let block = build(
            &mut s,
            Build::unchecked(Vec::new(), 79).with_items(vec![signed(60 * COIN, key), signed_c(8, 40 * COIN, key)], vec![]),
        );
        let e = s.apply_block(&block).expect_err("60 + 40 + two fees > the cap");
        assert!(is_item(&e, "award", "cap"), "{e:?}");
        assert_eq!(fingerprint(&s), pre);
        // ...and exactly the cap, fees included, lands.
        let block = build(
            &mut s,
            Build::new(Vec::new(), 80).with_items(vec![signed(60 * COIN, key), signed_c(8, 40 * COIN - 2 * f, key)], vec![]),
        );
        s.apply_block(&block).expect("60 + 40 - 2 fees + 2 fees is exactly the cap");
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().claimed_in_epoch, 100 * COIN);
    }

    /// ⭐ **D-128: the city's treasury pays each item `FEE_PRICE_PER_BYTE x its wire size`, and the coinbase's claimed fees include
    /// it exactly.** The fee is DERIVED from the wire size (there is no field to misstate), debited from the treasury (outflow
    /// rises, available falls by it), drawn from collected demurrage first, and counted against the cap.
    #[test]
    fn agc_state_the_fee_is_paid_from_the_cities_treasury_and_the_coinbase_claims_it_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let key = &signer().0;
        let award = signed(10 * COIN, key);
        let f = item_fee(&award);
        let wire = WireItem::wire_len(&award);
        assert_eq!(f, phase1_math::FEE_PRICE_PER_BYTE * wire as u128, "price x wire size");
        let prev = s.record(3).unwrap().unwrap();
        let reward = phase1_math::block_reward(prev.generated_after);
        let avail_before = s.cities().unwrap().available(CITY, 0).unwrap();

        let plain = build(&mut s, Build::new(Vec::new(), 77));
        let with_award = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![award.clone()], vec![]));
        let applied = s.apply_block(&with_award).unwrap();
        assert_eq!(applied.coinbase_amount, u128::from(reward) + f, "reward + the item's fee, no width penalty below the median");
        assert_eq!(applied.width_penalty, 0);
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.outflow, f, "the fee left the treasury");
        assert_eq!(row.minted, 0, "covered by collected demurrage, so nothing is minted for it");
        assert_eq!(row.claimed_in_epoch, 10 * COIN + f, "the fee counts against the monthly cap beside the award's total");
        assert_eq!(s.cities().unwrap().available(CITY, 0).unwrap(), avail_before - 10 * COIN - f);
        assert_eq!(s.record(4).unwrap().unwrap().coinbase.unwrap().amount, u64::try_from(u128::from(reward) + f).unwrap());
        // A block without items claims only the reward.
        s.rewind_to(3).unwrap();
        assert_eq!(s.apply_block(&plain).unwrap().coinbase_amount, u128::from(reward));
    }

    /// ⛔ **A city that cannot pay its items' fees makes the block's fault** (R-14 and the cap, `mechanisms.md` §5 item 9).
    #[test]
    fn agc_state_an_item_whose_city_cannot_pay_its_fee_refuses_the_block() {
        let key = &signer().0;
        // The cap: an award that takes the whole cap leaves nothing for its fee.
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let pre = fingerprint(&s);
        let block = build(&mut s, Build::unchecked(Vec::new(), 77).with_items(vec![signed(100 * COIN, key)], vec![]));
        let e = s.apply_block(&block).expect_err("the award fits the cap, its fee does not");
        assert!(is_item(&e, "award", "fee"), "{e:?}");
        assert_eq!(fingerprint(&s), pre);
        let block = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![signed(100 * COIN - award_fee(), key)], vec![]));
        s.apply_block(&block).expect("exactly the cap, fee included");

        // R-14: the cap is loose but the treasury holds 100 AGC, all of it encumbered by the award.
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable_with(dir.path(), 100 * COIN, 1_000 * COIN);
        arm(&mut s);
        let pre = fingerprint(&s);
        let block = build(&mut s, Build::unchecked(Vec::new(), 77).with_items(vec![signed(100 * COIN, key)], vec![]));
        let e = s.apply_block(&block).expect_err("the award takes everything the treasury holds");
        assert!(is_item(&e, "award", "R-14"), "{e:?}");
        assert!(e.is_the_blocks_fault());
        assert_eq!(fingerprint(&s), pre);
        let block = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![signed(100 * COIN - award_fee(), key)], vec![]));
        s.apply_block(&block).expect("leaving exactly the fee");
        assert_eq!(s.cities().unwrap().available(CITY, 0).unwrap(), 0);
    }

    /// A cancellation applies in a later block, pays its own fee, disencumbers the remainder, and a second one is refused. The
    /// cross-list order is awards, then cancellations: one block may register an award AND cancel it.
    #[test]
    fn agc_state_a_cancellation_in_a_block_settles_the_award_pays_a_fee_and_the_order_across_lists_is_awards_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let key = &signer().0;
        let award = signed(10 * COIN, key);
        let cancel = cancel_of(&award, key);
        let (fa, fc) = (item_fee(&award), item_fee(&cancel));
        let register = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award.clone()], vec![]));
        s.apply_block(&register).unwrap();
        let cancel_block = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![], vec![cancel.clone()]));
        let reward = phase1_math::block_reward(s.record(4).unwrap().unwrap().generated_after);
        let applied = s.apply_block(&cancel_block).unwrap();
        assert_eq!(applied.coinbase_amount, u128::from(reward) + fc, "the cancel's fee is the miner's");
        let stored = s.awards().unwrap().get(&C).unwrap().unwrap();
        assert!(stored.award.settled);
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.disencumbered_total, row.encumbered_total, "the remainder is back");
        assert_eq!(row.outflow, fa + fc, "both fees were paid out of the treasury");
        assert_eq!(row.claimed_in_epoch, 10 * COIN + fa, "headroom is not refunded, and the cancel's fee does not count (D-829, Story 17.14)");
        // Cancelling the settled award again, a stranger's cancel and a cancel of nothing are each the block's fault.
        let stranger = TestKey::from_bytes(&rand::random::<[u8; 32]>());
        let pre = fingerprint(&s);
        for (what, c, reason) in [
            // Story 23.3 (DW-1571): a cancellation of an award already settled is refused as a COPY, before any signature is checked and before the touch
            // that would prune the award (it was "no live award" while the touch came first, Story 9.8).
            ("a second cancel", cancel.clone(), "already settled"),
            // Story 23.3 (DW-1571): the award is settled, so even a stranger's cancel of it is refused as a copy before its signature is looked at;
            // the stranger's key against a LIVE award is checked below, where the award is registered again.
            ("a stranger's key on a settled award", cancel_of(&award, &stranger), "already settled"),
            ("an award never registered", cancel_of(&signed_c(9, 1, key), key), "no award is registered"),
        ] {
            let block = build(&mut s, Build::unchecked(Vec::new(), 90).with_items(vec![], vec![c]));
            let e = s.apply_block(&block).expect_err(what);
            assert!(is_item(&e, "cancellation", reason), "{what}: {e:?}");
            assert_eq!(fingerprint(&s), pre, "{what}");
        }
        // One block: the award, then its cancellation, in that order whatever the lists' positions.
        s.rewind_to(3).unwrap();
        let strangers = build(&mut s, Build::unchecked(Vec::new(), 92).with_items(vec![award.clone()], vec![cancel_of(&award, &stranger)]));
        let pre = fingerprint(&s);
        let e = s.apply_block(&strangers).expect_err("a stranger's key against a live award");
        assert!(is_item(&e, "cancellation", "signature"), "{e:?}");
        assert_eq!(fingerprint(&s), pre, "a stranger's key on a live award");
        let both = build(&mut s, Build::new(Vec::new(), 91).with_items(vec![award.clone()], vec![cancel]));
        s.apply_block(&both).expect("awards come before cancellations");
        assert!(s.awards().unwrap().get(&C).unwrap().unwrap().award.settled);
    }

    /// The rules that read the AWARD TABLE run in the block path too, through the judging pass's scratch view of it (follow-up
    /// review): an award whose `C` an EARLIER block registered is refused, and so is a cancel whose code is not the award's own.
    /// Each is the block's fault and changes nothing.
    #[test]
    fn agc_state_a_c_an_earlier_block_registered_and_a_cancel_naming_another_code_each_refuse_the_block() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let key = &signer().0;
        let first = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![signed(10 * COIN, key)], vec![]));
        s.apply_block(&first).unwrap();
        let pre = fingerprint(&s);
        let again = build(&mut s, Build::unchecked(Vec::new(), 78).with_items(vec![signed(5 * COIN, key)], vec![]));
        let e = s.apply_block(&again).expect_err("this C is already in the award table");
        assert!(is_item(&e, "award", "duplicate C"), "{e:?}");
        assert_eq!(fingerprint(&s), pre);
        let t = CancelTerms { code: [0xC1; 32], city: CITY, commitment: C };
        let wrong = SignedCancel { signature: key.sign(&t.digest(&crate::chain_storage::chain_binding::test_genesis())).to_bytes(), terms: t };
        let block = build(&mut s, Build::unchecked(Vec::new(), 79).with_items(vec![], vec![wrong]));
        let e = s.apply_block(&block).expect_err("the code is not the award's own");
        assert!(is_item(&e, "cancellation", "not this award's own"), "{e:?}");
        assert_eq!(fingerprint(&s), pre);
    }

    /// ⭐ **Review law (b), D-124 §3.2 as split by D-127 §3.6: a reorg across an AWARD and across a CANCEL restores the award table
    /// and the city counters exactly.** Disconnecting a block that registers, or one that cancels, and connecting another branch,
    /// lands on the bytes a node that never saw the first would have; and connecting a branch that carries an award from a state
    /// that never had it lands on the bytes of a node that applied it directly.
    #[test]
    fn agc_state_a_reorg_across_an_award_and_across_a_cancel_restores_the_award_table_and_the_city_counters_exactly() {
        let key = &signer().0;
        let award = signed(10 * COIN, key);
        let cancel = cancel_of(&award, key);
        let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut s = awardable(d1.path());
        let mut twin = awardable(d2.path());
        arm(&mut s);
        arm(&mut twin);

        // (1) Off an award: s applies the award block A, then reorgs to a plain block B at the same height.
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award.clone()], vec![]));
        let b = build(&mut twin, Build::new(Vec::new(), 78));
        s.apply_block(&a).unwrap();
        assert!(s.awards().unwrap().get(&C).unwrap().is_some());
        reorg_in_tests(&mut s, 3, std::slice::from_ref(&b)).unwrap();
        twin.apply_block(&b).unwrap();
        assert_eq!(fingerprint(&s), fingerprint(&twin), "the award block is gone, every table as if it never was");
        assert_same_rows(&s.snapshot().unwrap(), &twin.snapshot().unwrap(), "after a reorg off an award");
        assert!(s.awards().unwrap().get(&C).unwrap().is_none());
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().outflow, 0, "the fee is back too");

        // (2) Onto an award: s is on B, the branch is A (a branch with an item is judged, pure checks first, then applied).
        reorg_in_tests(&mut s, 3, std::slice::from_ref(&a)).unwrap();
        let d3 = tempfile::tempdir().unwrap();
        let mut direct = awardable(d3.path());
        arm(&mut direct);
        direct.apply_block(&a).unwrap();
        assert_eq!(fingerprint(&s), fingerprint(&direct), "a reorg onto an award equals applying it directly");
        assert!(s.awards().unwrap().get(&C).unwrap().is_some());

        // (3) Off a cancel: s is on A then the cancel block X; the branch replaces X with a plain block Y.
        let x = build(&mut s, Build::new(Vec::new(), 79).with_items(vec![], vec![cancel.clone()]));
        let y = build(&mut s, Build::new(Vec::new(), 80));
        s.apply_block(&x).unwrap();
        assert!(s.awards().unwrap().get(&C).unwrap().unwrap().award.settled);
        reorg_in_tests(&mut s, 4, std::slice::from_ref(&y)).unwrap();
        direct.apply_block(&y).unwrap();
        assert_eq!(fingerprint(&s), fingerprint(&direct), "the cancel is undone: the award is live, the counters are as before it");
        assert_same_rows(&s.snapshot().unwrap(), &direct.snapshot().unwrap(), "after a reorg off a cancel");
        assert!(!s.awards().unwrap().get(&C).unwrap().unwrap().award.settled);

        // (4) Onto a cancel, from the live-award state.
        s.rewind_to(4).unwrap();
        reorg_in_tests(&mut s, 4, std::slice::from_ref(&x)).unwrap();
        assert!(s.awards().unwrap().get(&C).unwrap().unwrap().award.settled);
        s.rewind_to(3).unwrap();
        let d4 = tempfile::tempdir().unwrap();
        let fresh = awardable(d4.path());
        assert_eq!(fingerprint(&s), fingerprint(&fresh), "back at height 3, every table is the fixture's own");
    }

    /// The pure checks of a branch (a signature, a repeated `C`) run before the rewind: a bad branch deletes nothing.
    #[test]
    fn agc_state_a_branch_with_a_forged_award_is_refused_before_anything_is_rewound() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let stranger = TestKey::from_bytes(&rand::random::<[u8; 32]>());
        // The bad branches are siblings of the block s applies at height 4, so they are built on its height-3 tip first.
        let forged = build(&mut s, Build::unchecked(Vec::new(), 78).with_items(vec![signed(10 * COIN, &stranger)], vec![]));
        let dup = build(&mut s, Build::unchecked(Vec::new(), 79).with_items(vec![signed(COIN, &signer().0), signed(2 * COIN, &signer().0)], vec![]));
        let unmined = build(&mut s, {
            let mut b = Build::unchecked(Vec::new(), 81).with_items(vec![signed(10 * COIN, &stranger)], vec![]);
            b.pow_for_other = true;
            b
        });
        let p4 = build(&mut s, Build::new(Vec::new(), 77));
        s.apply_block(&p4).unwrap();
        let before = fingerprint(&s);
        // I-10/D-26: the header's proof of work is judged BEFORE any signature. A forged-award block whose proof of work is for
        // another header is refused for its header, never reaching the signature check.
        let e = s.choose_fork(3, std::slice::from_ref(&unmined)).expect_err("an unmined forged block");
        assert!(matches!(e, AgcStateError::Header(_)), "the header is judged first: {e:?}");
        assert_eq!(fingerprint(&s), before);
        let e = s.choose_fork(3, std::slice::from_ref(&forged)).expect_err("forged");
        assert!(is_item(&e, "award", "signature"), "{e:?}");
        assert_eq!(fingerprint(&s), before, "the chain is exactly as it was");
        let e = s.choose_fork(3, std::slice::from_ref(&dup)).expect_err("a repeated C");
        assert!(is_item(&e, "award", "duplicate C"), "{e:?}");
        assert_eq!(fingerprint(&s), before);
    }

    /// ⭐ The judging pass replays the block's CREDITS before the items: an award that is affordable only because a payment in
    /// the same block credits that city's `owed` is accepted by the preview and by the apply (and refused without the payment).
    /// (The epoch boundary's spill cannot be isolated this way: the cap is measured before the spill and equals the pre-spill
    /// available at month one, so the cap binds first; the boundary replay is covered by the test below.)
    #[test]
    fn agc_state_the_judging_pass_replays_a_payments_credit_before_the_items() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable_with(dir.path(), 0, 100 * COIN);
        arm(&mut s);
        let key = &signer().0;
        let award = signed(10 * COIN, key);
        let e = s
            .preview_body(
                &AgcBlockBody { coinbase: Some(CoinbaseOutput::new(small(77), tag(77)).unwrap()), awards: vec![award.clone()], ..Default::default() },
                1_000,
            )
            .expect_err("a treasury with nothing cannot take a 10 AGC award");
        assert!(is_item(&e, "award", "available"), "{e:?}");
        let root = root_now(&s);
        let pay = owing(1, root, CITY, (50 * COIN) as u64);
        let b = Build::new(vec![pay.clone()], 77).with_items(vec![award], vec![]);
        let block = build(&mut s, b); // `build` previews: the judge accepted it
        s.apply_block(&block).expect("the apply agrees with the preview");
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.demurrage_in, 50 * COIN, "the payment's credit landed");
        assert_eq!(row.encumbered_total, 10 * COIN);
    }

    /// ⭐ `cancel_paying`'s order: the cancel frees the remainder FIRST, then the fee is charged. (1) A city with nothing available
    /// after its award can still cancel, paying from what that frees. (2) Since Story 9.1 no award is smaller than 1 AGC, so a
    /// remainder is never smaller than a fee; the cap no longer refuses a cancel (D-829, Story 17.14, amending D-128/DW-344):
    /// its fee is uncapped, R-14 alone bounds it.
    #[test]
    fn agc_state_a_cancel_pays_its_fee_from_the_remainder_it_frees_and_is_not_blocked_by_the_cap() {
        let key = &signer().0;
        let f = award_fee();
        // (1) 100 AGC held, the award takes all but its own fee: available is 0.
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable_with(dir.path(), 100 * COIN, 1_000 * COIN);
        arm(&mut s);
        let award = signed(100 * COIN - f, key);
        let register = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award.clone()], vec![]));
        s.apply_block(&register).unwrap();
        assert_eq!(s.cities().unwrap().available(CITY, 0).unwrap(), 0);
        let cancel = cancel_of(&award, key);
        let fc = item_fee(&cancel);
        let cancel_block = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![], vec![cancel]));
        s.apply_block(&cancel_block).expect("it frees 100 AGC - f, from which the fee is paid");
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.outflow, f + fc);
        assert_eq!(s.cities().unwrap().available(CITY, 0).unwrap(), 100 * COIN - f - fc);

        // (2) D-829 (Story 17.14): the award takes ALL of the epoch's cap (itself and its fee); the cancel's fee is outside the cap, so the
        // rightful holder can still cancel (DR-4), and the cap counter does not move.
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable_with(dir.path(), 1_000 * COIN, COIN + f);
        arm(&mut s);
        let tiny = signed(COIN, key);
        let register = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![tiny.clone()], vec![]));
        s.apply_block(&register).unwrap();
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().claimed_in_epoch, COIN + f, "the cap is spent");
        let cancel = cancel_of(&tiny, key);
        let fc = item_fee(&cancel);
        let cancel_block = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![], vec![cancel]));
        s.apply_block(&cancel_block).expect("the fee is charged outside the cap");
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.claimed_in_epoch, COIN + f, "the cancel's fee did not move the cap counter");
        assert_eq!(row.outflow, f + fc);
        assert!(s.awards().unwrap().get(&[7; 32]).unwrap().unwrap().award.settled, "the award is cancelled");
    }

    /// ⭐ **The scratch pass replays what the apply does to a city before its items**: at the first block of an epoch the epoch
    /// opens FIRST (the cap is the frozen one, measured at the boundary), then the block's credits. If the judge skipped it the
    /// claim would meet a city whose epoch was never opened.
    #[test]
    fn agc_state_the_judging_pass_replays_the_epoch_boundary_before_the_items() {
        let key = &signer().0;
        let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut s = awardable(d1.path());
        let mut twin = awardable(d2.path());
        arm(&mut s);
        arm(&mut twin);
        // Heights 4..=9 are epoch 0; height 10 opens epoch 1 on LocalNet.
        extend(&mut s, 6, 100);
        extend(&mut twin, 6, 100);
        assert_eq!(s.tip_height().unwrap(), Some(9));
        // The twin learns the frozen cap by applying a small award at the boundary.
        let small = build(&mut twin, Build::new(Vec::new(), 200).with_items(vec![signed(COIN, key)], vec![]));
        twin.apply_block(&small).unwrap();
        let cap = twin.cities().unwrap().state(CITY).unwrap().epoch_cap;
        assert_eq!(twin.cities().unwrap().state(CITY).unwrap().cap_epoch, Some(1));
        let f = award_fee();
        // One unit over the cap, fee included, is refused; exactly the cap lands. Both are decided by the scratch pass.
        let over = build(&mut s, Build::unchecked(Vec::new(), 201).with_items(vec![signed(cap - f + 1, key)], vec![]));
        let e = s.apply_block(&over).expect_err("one unit over the frozen cap");
        assert!(is_item(&e, "award", "commitment cap"), "{e:?}");
        let exact = build(&mut s, Build::new(Vec::new(), 202).with_items(vec![signed(cap - f, key)], vec![]));
        s.apply_block(&exact).expect("exactly the frozen cap");
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().claimed_in_epoch, cap);
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().cap_epoch, Some(1));
    }

    // ---- Story 9.1 (D-127 §3.6(b), D-128, D-129, D-130) ----------------------------------------------------------------

    /// `n` checkpoints' chain for a new award of `total` from CITY: the signed award, the links `k[1..=n+1]` (index 0 unused) and `C`.
    /// The links are the node's own Poseidon2 chain (D-47), built with the state's own hasher.
    pub(super) fn chained_award<V: PaymentCheck>(
        s: &mut AgcChainState<V>,
        seed: u64,
        total: u128,
        key: &TestKey,
        expiry_epoch: u32,
    ) -> (SignedAward, Vec<crate::chain_storage::poseidon2::Field>, [u8; 32]) {
        let code = crate::chain_storage::poseidon2::from_u64(0xC0DE); // a canonical field element: it is hashed
        let schedule = vec![2500u16, 5000, 7500, 10_000];
        let n = schedule.len();
        let mut k = vec![[0u8; 32]; n + 2];
        k[n + 1] = crate::chain_storage::poseidon2::from_u64(seed);
        for i in (1..=n).rev() {
            k[i] = s.hasher.progress_link(&code, expiry_epoch, CITY, &crate::chain_storage::chain_binding::test_genesis(), &k[i + 1]).unwrap();
        }
        let c = s.hasher.award_commitment(&code, &crate::chain_storage::city_keys::ed25519_public_of(&k[1]), expiry_epoch, CITY).unwrap();
        let t = phase1_math::AwardTerms { code, city: CITY, total, schedule, commitment: c, expiry_epoch };
        (sign_terms(t, key), k, c)
    }

    /// Applies a filler block (already built on the main node) to a second node that applied the same chain so far.
    fn twin_fill_check<V: PaymentCheck>(x: &mut AgcChainState<V>, f: &AgcBlock) {
        x.apply_block(f).expect("the same plain block applies on a node holding the same chain");
    }

    fn stage_block<V: PaymentCheck>(s: &mut AgcChainState<V>, actions: Vec<StageAction>, seed: u64, unchecked: bool) -> AgcBlock {
        let mut b = if unchecked { Build::unchecked(Vec::new(), seed) } else { Build::new(Vec::new(), seed) };
        b.stage_actions = actions;
        build(s, b)
    }

    /// ⭐ **Review law (D-124 §3.2(b), this story's half): a reorg across stage SYNC and stage RELEASE restores the award table and the
    /// city counters exactly.** The block applies a sync and a release in its one batch (judged before staging), each pays its fee
    /// from the city's treasury (the miner gets it), and disconnecting them lands on the bytes of a node that never saw them, in
    /// both directions, with the sync and release rows compared one by one.
    #[test]
    fn agc_state_a_reorg_across_a_stage_sync_and_a_stage_release_restores_the_award_table_and_the_city_counters_exactly() {
        let key = &signer().0;
        let (d1, d2, d3) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut s = awardable(d1.path());
        let mut twin = awardable(d2.path());
        let mut direct = awardable(d3.path());
        for x in [&mut s, &mut twin, &mut direct] {
            arm(x);
        }
        let (award, k, c) = chained_award(&mut s, 11, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award.clone()], vec![]));
        s.apply_block(&a).unwrap();
        twin.apply_block(&a).unwrap();
        direct.apply_block(&a).unwrap();

        // (1) The sync: binds the payee, pays nothing but its fee, and the fee is the miner's.
        let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32]);
        let fee_sync = item_fee(&sync);
        let sb = stage_block(&mut s, vec![sync], 78, false);
        let (reward5, before) = (phase1_math::block_reward(s.record(4).unwrap().unwrap().generated_after), s.cities().unwrap().state(CITY).unwrap());
        let applied = s.apply_block(&sb).unwrap();
        assert_eq!(applied.coinbase_amount, u128::from(reward5) + fee_sync, "the sync's fee is the miner's");
        let stored = s.awards().unwrap().get(&c).unwrap().unwrap();
        assert_eq!((stored.chain.payee, stored.chain.last_link), (Some([9; 32]), crate::chain_storage::city_keys::ed25519_public_of(&k[1])), "K1 is stored until the first release links k2");
        assert_eq!(stored.award.released, 0, "a first sync releases 0%");
        let after = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(after.outflow, before.outflow + fee_sync, "the fee left the treasury");
        assert_eq!(after.claimed_in_epoch, before.claimed_in_epoch, "and does NOT count against the cap (D-205, Story 9.11)");

        // (2) The release: the tranche leaves the WIPF, the fee leaves the treasury. Story 9.12: the first release waits for a deep sync.
        let fill = extend(&mut s, first_release_wait(), 700);
        direct.apply_block(&sb).unwrap();
        for f in &fill {
            twin_fill_check(&mut direct, f);
        }
        let release = StageAction::Release { c, k_i: k[2], bps: 2500 };
        let fee_release = item_fee(&release);
        let rb = stage_block(&mut s, vec![release], 79, false);
        let reward6 = phase1_math::block_reward(s.record(s.tip_height().unwrap().unwrap()).unwrap().unwrap().generated_after);
        let applied = s.apply_block(&rb).unwrap();
        assert_eq!(applied.coinbase_amount, u128::from(reward6) + fee_release);
        let stored = s.awards().unwrap().get(&c).unwrap().unwrap();
        let due = 10 * COIN * 2500 / 10_000;
        assert_eq!((stored.award.released, stored.award.progress_bps, stored.chain.last_link), (due, 2500, k[2]));
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.outflow, after.outflow + due + fee_release, "the tranche and the fee both left");
        assert_eq!(row.disencumbered_total, due, "the tranche came out of the WIPF");
        let (with_stage, with_stage_rows) = (fingerprint(&s), s.snapshot().unwrap());
        direct.apply_block(&rb).unwrap();
        assert_eq!(fingerprint(&direct), with_stage, "a second node applying the same blocks holds the same bytes");

        // (3) Off the sync and the release: the branch replaces both with one plain block.
        let p = build(&mut twin, Build::new(Vec::new(), 90));
        reorg_in_tests(&mut s, 4, std::slice::from_ref(&p)).unwrap();
        twin.apply_block(&p).unwrap();
        assert_eq!(fingerprint(&s), fingerprint(&twin), "the sync and the release are gone, every table as if they never were");
        assert_same_rows(&s.snapshot().unwrap(), &twin.snapshot().unwrap(), "after a reorg off a sync and a release");
        let back = s.awards().unwrap().get(&c).unwrap().unwrap();
        assert_eq!((back.chain.payee, back.award.released), (None, 0));
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().outflow, before.outflow, "both fees are back too");

        // (4) Onto the sync and the release: equal to a node that applied them directly, byte for byte.
        let onto: Vec<AgcBlock> = std::iter::once(sb.clone()).chain(fill.iter().cloned()).chain(std::iter::once(rb.clone())).collect();
        reorg_in_tests(&mut s, 4, &onto).unwrap();
        assert_eq!(fingerprint(&s), with_stage);
        assert_same_rows(&s.snapshot().unwrap(), &with_stage_rows, "after a reorg onto a sync and a release");
    }

    /// ⭐ A stage action that breaks a rule is the BLOCK's fault, judged before anything is staged (apply, bytes, preview), and
    /// changes nothing: an unknown `C`, a link that does not hash to `C`, a release before the first sync, a second sync, a wrong
    /// link, a checkpoint that is not the next one.
    #[test]
    fn agc_state_a_stage_action_that_breaks_a_rule_is_refused_as_the_blocks_fault_and_changes_nothing() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let (award, k, c) = chained_award(&mut s, 12, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        let mut n = 100;
        let mut refused = |s: &mut AgcChainState<ModelCheck>, what: &str, action: StageAction, reason: &str| {
            n += 1;
            let block = stage_block(s, vec![action], n, true);
            let pre = fingerprint(s);
            let e = s.apply_block(&block).expect_err(what);
            assert!(is_item(&e, "stage action", reason), "{what}: {e:?}");
            assert!(e.is_the_blocks_fault(), "{what}");
            assert_eq!(fingerprint(s), pre, "{what}: nothing changed");
            let e = s.preview_body(&block.body, 1_000).expect_err("the template is judged the same way");
            assert!(is_item(&e, "stage action", reason), "{what} (preview): {e:?}");
        };
        // Before the first sync.
        refused(&mut s, "an unknown C", signed_sync(&crate::chain_storage::chain_binding::test_genesis(), [0x44; 32], &k[1], [9; 32]), "no live award");
        refused(&mut s, "a release before the sync", StageAction::Release { c, k_i: k[2], bps: 2500 }, "not been synced");
        refused(&mut s, "a link that is not k1", signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[2], [9; 32]), "does not equal C");
        // ⛔ REVIEW LAW (Jean, D-132 §3.3), at the block level: a relay or miner copies the waiting honest sync, swaps the payee for its
        // own and is refused as the block's fault; so is a copy under a signature of its own key, or one with a garbled signature.
        let honest = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32]);
        let StageAction::Sync { k1_public, signature, .. } = honest else { unreachable!() };
        refused(&mut s, "a copied sync with a swapped payee", StageAction::Sync { c, k1_public, payee: [0xEE; 32], signature }, "signature by k1");
        let mut garbled = signature;
        garbled[0] ^= 1;
        refused(&mut s, "a garbled signature", StageAction::Sync { c, k1_public, payee: [9; 32], signature: garbled }, "signature by k1");
        refused(&mut s, "a relay's own key", signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &[0x5A; 32], [0xEE; 32]), "does not equal C");
        // After it.
        let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32]);
        let sb = stage_block(&mut s, vec![sync], 120, false);
        s.apply_block(&sb).unwrap();
        refused(&mut s, "a second sync", sync, "already synced");
        // Story 9.12: the first release waits for the sync to be deep. Refused by name now, and the rest of this test runs past it.
        refused(&mut s, "a first release one block too early", StageAction::Release { c, k_i: k[2], bps: 2500 }, "first release waits");
        extend(&mut s, first_release_wait() - 1, 600);
        refused(&mut s, "a first release at the last shallow height", StageAction::Release { c, k_i: k[2], bps: 2500 }, "first release waits");
        extend(&mut s, 1, 620);
        refused(&mut s, "a wrong first link (k3 for k2)", StageAction::Release { c, k_i: k[3], bps: 2500 }, "does not derive K1");
        refused(&mut s, "a checkpoint that is not the next", StageAction::Release { c, k_i: k[2], bps: 5000 }, "next checkpoint");
        // Two actions in ONE block are judged in order, and the second sees the first (a release then the next release is valid).
        let both = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }, StageAction::Release { c, k_i: k[3], bps: 5000 }], 130, false);
        s.apply_block(&both).expect("a release then the next release, in one block, in list order");
        assert_eq!(s.awards().unwrap().get(&c).unwrap().unwrap().award.progress_bps, 5000);
        // After the first release `last_link` is a hash-chain link, so a wrong LATER link is refused by the hash (no K1 involved).
        refused(&mut s, "a wrong later link", StageAction::Release { c, k_i: k[2], bps: 7500 }, "previous link");
        // The bytes path remembers a refusal as the block's fault.
        let bad = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }], 140, true);
        let e = s.apply_block_bytes(&bad.to_bytes().unwrap()).expect_err("a replayed link");
        assert!(is_item(&e, "stage action", "progress must strictly increase"), "{e:?}");
        let again = s.apply_block_bytes(&bad.to_bytes().unwrap()).expect_err("listed");
        assert!(matches!(again, AgcStateError::BadBlock { .. }), "{again:?}");
    }

    /// ⭐ **Every D-130 limit is a consensus check, and a block ONE OVER it is refused as the block's fault** (`mechanisms.md` §2).
    /// The count limits are checked before one signature is verified, so the over-limit items here carry no valid signature at all.
    #[test]
    fn agc_state_a_block_one_over_each_mechanism_3_limit_is_refused_as_the_blocks_fault_and_one_at_the_limit_is_not() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable_with(dir.path(), 1_000 * COIN, 500 * COIN);
        arm(&mut s);
        // Story 23.3 (D-844/D-846): a hybrid award is 8,009 B and a cancellation 7,988 B, so the COUNT limits below are reachable only under the byte budget a median
        // at the block ceiling gives (the budget is judged first); the state holds that median except where a block is applied, and for the byte-budget pin at the end.
        let mut other = story_16_5::synthetic_widths(phase1_math::BLOCK_CEILING_BYTES);
        std::mem::swap(&mut s.widths, &mut other);
        let junk_award = |city: u32, i: u32| SignedAward {
            terms: phase1_math::AwardTerms { city, commitment: [i as u8; 32], ..terms(COIN) },
            signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
        };
        let junk_cancel = |city: u32, i: u32| SignedCancel {
            terms: CancelTerms { code: [0x0C; 32], city, commitment: [i as u8; 32] },
            signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
        };
        let over = |s: &mut AgcChainState<ModelCheck>, what: &str, b: Build, kind: &str, reason: &str| {
            let block = build(s, b);
            let pre = fingerprint(s);
            let e = s.apply_block(&block).expect_err(what);
            assert!(is_item(&e, kind, reason), "{what}: {e:?}");
            assert!(e.is_the_blocks_fault(), "{what}");
            assert_eq!(fingerprint(s), pre, "{what}: nothing changed");
            let e = s.preview_body(&block.body, 1_000).expect_err("the template is judged the same way");
            assert!(is_item(&e, kind, reason), "{what} (preview): {e:?}");
        };

        // MAX_AWARDS_PER_BLOCK (32 since Story 1.25, 64 at 120 s): one more award, over enough cities that none is over its own limit (17 at 32 and 2).
        let (max_awards, max_per_city) = (phase1_math::MAX_AWARDS_PER_BLOCK, phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK);
        let cities = (max_awards + 1).div_ceil(max_per_city) as u32;
        let awards: Vec<_> = (0..=max_awards as u32).map(|i| junk_award(i % cities, i)).collect();
        assert!(cities as usize * max_per_city >= awards.len(), "no city is over its own limit: only the block is");
        over(&mut s, "MAX_AWARDS_PER_BLOCK + 1 awards", Build::unchecked(Vec::new(), 200).with_items(awards, vec![]), "award", "MAX_AWARDS_PER_BLOCK");
        // MAX_AWARDS_PER_CITY_PER_BLOCK (2 since Story 1.25, 4 at 120 s): one more award for one city (the first MAX_AWARDS_PER_CITY_PER_BLOCK are fine and signed).
        let over_city: Vec<_> = (0..=max_per_city as u8).map(|i| signed_c(40 + i, COIN, key)).collect();
        over(&mut s, "MAX_AWARDS_PER_CITY_PER_BLOCK + 1 awards for one city", Build::unchecked(Vec::new(), 201).with_items(over_city.clone(), vec![]), "award", "MAX_AWARDS_PER_CITY_PER_BLOCK");
        std::mem::swap(&mut s.widths, &mut other);
        let at_limit = Build::new(Vec::new(), 202).with_items(over_city[..max_per_city].to_vec(), vec![]);
        let at_limit = build(&mut s, at_limit);
        s.apply_block(&at_limit).expect("exactly MAX_AWARDS_PER_CITY_PER_BLOCK awards are fine");
        std::mem::swap(&mut s.widths, &mut other);
        assert_eq!(s.awards().unwrap().get(&over_city[max_per_city - 1].terms.commitment).unwrap().is_some(), true);
        // MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK = 8 (16 before Story 17.16): 9 cancellations of one city.
        let max_stage = phase1_math::MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK;
        assert_eq!(max_stage, 8);
        let cancels: Vec<_> = (0..=max_stage as u32).map(|i| junk_cancel(CITY, i)).collect();
        over(&mut s, "9 cancellations", Build::unchecked(Vec::new(), 203).with_items(vec![], cancels), "cancellation", "MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK");
        // ... and 9 stage actions of one city, whose rules are never reached (they are counted first).
        let syncs: Vec<_> = (0..=max_stage as u8).map(|_| StageAction::Sync { c: over_city[0].terms.commitment, k1_public: [1; 32], payee: [2; 32], signature: [0; 64] }).collect();
        let block = stage_block(&mut s, syncs, 204, true);
        let e = s.apply_block(&block).expect_err("9 stage actions");
        assert!(is_item(&e, "stage action", "MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK"), "{e:?}");
        assert!(e.is_the_blocks_fault());
        // ... and cancellations and stage actions are counted TOGETHER: 8 signed cancellations plus one stage action.
        let signed_cancels: Vec<_> = (0..max_stage as u8).map(|i| cancel_of(&signed_c(60 + i, COIN, key), key)).collect();
        let mut b = Build::unchecked(Vec::new(), 205).with_items(vec![], signed_cancels);
        b.stage_actions = vec![StageAction::Sync { c: over_city[0].terms.commitment, k1_public: [1; 32], payee: [2; 32], signature: [0; 64] }];
        over(&mut s, "8 cancellations and 1 stage action", b, "stage action", "MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK");
        // MIN_AWARD_TOTAL = 1 AGC.
        over(&mut s, "an award of 1 AGC less one unit", Build::unchecked(Vec::new(), 206).with_items(vec![signed_c(70, COIN - 1, key)], vec![]), "award", "MIN_AWARD_TOTAL");
        // MAX_AWARD_EXPIRY_EPOCHS = 6: this is epoch 0, so an expiry of 7 is one over (6 is accepted by every test above).
        let far = sign_terms(phase1_math::AwardTerms { expiry_epoch: 7, commitment: canonical_c(71), ..terms(COIN) }, key);
        over(&mut s, "an expiry 7 epochs ahead", Build::unchecked(Vec::new(), 207).with_items(vec![far], vec![]), "award", "MAX_AWARD_EXPIRY_EPOCHS");
        // The budget is max(M3_BLOCK_SHARE = 5% of the 27,230 B median = 1,361 B, M3_BLOCK_FLOOR_BYTES = 32,768 B) = 32,768 B (D-146, D-846): a cancellation is
        // 7,988 B, so 4 fit (31,952 B) and 5 do not (39,940 B). Spread over 16 cities so no per-city limit is near. The 4 pass the budget and are then
        // refused for their (absent) signatures; the 5 are refused for the budget BEFORE a signature is looked at. (The floor's window again, not the ceiling's.)
        std::mem::swap(&mut s.widths, &mut other);
        let many = |n: u32| -> Vec<SignedCancel> { (0..n).map(|i| junk_cancel(i % 16, i)).collect() };
        over(&mut s, "4 cancellations", Build::unchecked(Vec::new(), 208).with_items(vec![], many(4)), "cancellation", "signature");
        over(&mut s, "5 cancellations", Build::unchecked(Vec::new(), 209).with_items(vec![], many(5)), "items", "M3_BLOCK_SHARE");
        assert_eq!(phase1_math::m3_block_budget(s.widths().unwrap().effective_median().unwrap()), 32_768);
    }

    /// DW-342 and the expiry window (D-130), both sides, as the block's fault: an expiry already past, and one more than
    /// `MAX_AWARD_EXPIRY_EPOCHS` ahead. (Epoch 1 on LocalNet starts at height 10.)
    #[test]
    fn agc_state_an_award_expired_at_registration_or_too_far_ahead_is_refused_as_the_blocks_fault() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        extend(&mut s, 6, 100); // heights 4..=9, still epoch 0
        let at = |expiry: u32, c: u8| sign_terms(phase1_math::AwardTerms { expiry_epoch: expiry, commitment: canonical_c(c), ..terms(COIN) }, key);
        // Height 10 opens epoch 1: an expiry of 0 is already past; 8 is 7 ahead.
        let past = build(&mut s, Build::unchecked(Vec::new(), 300).with_items(vec![at(0, 80)], vec![]));
        assert_rejected_and_unchanged(&mut s, &past, "an expiry already past", |e| is_item(e, "award", "already past"));
        let far = build(&mut s, Build::unchecked(Vec::new(), 301).with_items(vec![at(8, 81)], vec![]));
        assert_rejected_and_unchanged(&mut s, &far, "an expiry 7 epochs ahead", |e| is_item(e, "award", "MAX_AWARD_EXPIRY_EPOCHS"));
        // The edges are fine: the registration epoch itself (1) and exactly 6 ahead (7).
        let edges = build(&mut s, Build::new(Vec::new(), 302).with_items(vec![at(1, 82), at(7, 83)], vec![]));
        s.apply_block(&edges).expect("expiry = the registration epoch, and registration + MAX_AWARD_EXPIRY_EPOCHS");
    }

    /// ⭐ **Lazy expiry (D-129, `mechanisms.md` §5 item 10), end to end through blocks.** There is no sweep: an expired award stays
    /// until a block TOUCHES its city (credits it). The touching block prunes it to a 32-byte tombstone in its own batch, its
    /// remainder stops counting against the cap, its `C` can never be registered again, a settled award goes the same way, and
    /// disconnecting the touching block restores every row and index entry byte for byte.
    #[test]
    fn agc_state_lazy_expiry_prunes_an_expired_and_a_settled_award_when_a_block_touches_the_city_and_a_reorg_restores_them() {
        let key = &signer().0;
        let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut s = awardable(d1.path());
        let mut twin = awardable(d2.path());
        arm(&mut s);
        arm(&mut twin);
        let index_rows = |s: &AgcChainState<ModelCheck>| -> usize {
            s.snapshot().unwrap().iter().filter(|(t, k, _)| *t == AgcTable::Awards && matches!(k.first(), Some(0x02 | 0x03)) && k.len() == 41).count()
        };
        // Three awards at epoch 0: C=7 expires at epoch 0, C=8 and C=9 at epoch 6. They are NOT one block's: `MAX_AWARDS_PER_CITY_PER_BLOCK` is 2 since
        // Story 1.25 (4 at 120 s) and all three are CITY's, so the third has a block of its own (heights 4 and 5), and the next block is the cancellation's.
        let expiring = sign_terms(phase1_math::AwardTerms { expiry_epoch: 0, ..terms(10 * COIN) }, key);
        let (live, to_cancel) = (signed_c(8, 10 * COIN, key), signed_c(9, 10 * COIN, key));
        assert!(phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK >= 2, "the first block carries two of CITY's awards");
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![expiring.clone(), live.clone()], vec![]));
        s.apply_block(&a).unwrap();
        twin.apply_block(&a).unwrap();
        let a2 = build(&mut s, Build::new(Vec::new(), 76).with_items(vec![to_cancel.clone()], vec![]));
        s.apply_block(&a2).unwrap();
        twin.apply_block(&a2).unwrap();
        let cancel = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![], vec![cancel_of(&to_cancel, key)]));
        s.apply_block(&cancel).unwrap();
        twin.apply_block(&cancel).unwrap();
        assert_eq!(index_rows(&s), 3, "one index entry per row: two live, one settled");
        for h in 0..3 {
            let b = extend(&mut s, 1, 400 + h);
            twin.apply_block(&b[0]).unwrap(); // heights 7..=9: still epoch 0
        }
        // Height 10 opens epoch 1: C=7 is now expired. The boundary's spill credits 300 cities, and whether CITY is among them is
        // the frozen permutation's answer, read from the Foundation before the block (the same source the judge replays). That
        // answer is PINNED below, so the test takes one deterministic path: CITY is NOT credited at this boundary, the only
        // credit it could get is a Mechanism 1 deposit, which is derived by formula and never written to the counters, and so the
        // expired award is neither pruned nor released from the cap.
        let spilled = s.foundation.boundary_credits(10).unwrap().iter().any(|(c, _)| *c == CITY);
        assert!(!spilled, "the permutation's first epoch does not spill to city {CITY}: if it ever does, pick another city");
        let b10 = extend(&mut s, 1, 500).remove(0);
        twin.apply_block(&b10).unwrap();
        assert!(!s.awards().unwrap().is_pruned(&expiring.terms.commitment).unwrap(), "no sweep, and no credit: no prune");
        assert!(!twin.awards().unwrap().is_pruned(&C).unwrap());
        assert!(s.awards().unwrap().get(&C).unwrap().is_some(), "an expired award waits, untouched, in the table");
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.cap_epoch, Some(1), "the epoch opened for the city (a boundary is not a credit)");
        assert_eq!(row.encumbered_total - row.disencumbered_total, 20 * COIN, "and it still counts: 10 expired + 10 live (9 was cancelled)");

        // A block that pays demurrage to CITY touches it (height 11). Both nodes are at height 10.
        let touch = {
            let root = root_now(&s);
            let payments = vec![owing(1, root, CITY, 5)];
            build(&mut s, Build::new(payments, 600))
        };
        let plain = build(&mut twin, Build::new(Vec::new(), 601));
        let pre_touch = fingerprint(&s);
        s.apply_block(&touch).unwrap();
        let (post_touch, post_touch_rows) = (fingerprint(&s), s.snapshot().unwrap());
        // C=7 (expired) and C=9 (cancelled, though its expiry is 5 epochs away) are tombstones; C=8 (live, unexpired) is untouched.
        // Story 9.6: the expired award's tombstone is dropped in the same block (`epoch > expiry`); the cancelled one (expiry 5 epochs
        // away) keeps its tombstone until its expiry has passed.
        let c = expiring.terms.commitment;
        assert!(s.awards().unwrap().get(&c).unwrap().is_none() && !s.awards().unwrap().is_pruned(&c).unwrap(), "the expired award is gone");
        let c = to_cancel.terms.commitment;
        assert!(s.awards().unwrap().is_pruned(&c).unwrap(), "the settled award is pruned by the touch");
        assert_eq!(s.snapshot().unwrap().iter().find(|(t, k, _)| *t == AgcTable::Awards && k[..] == [&[0u8][..], &CITY.to_be_bytes()[..], &c[..]].concat()[..]).unwrap().2, c.to_vec());
        assert!(s.awards().unwrap().get(&live.terms.commitment).unwrap().is_some());
        assert_eq!(index_rows(&s), 1, "only the live, unexpired award keeps an index entry");
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.encumbered_total - row.disencumbered_total, 10 * COIN, "the expired award's remainder stopped counting against the cap");
        // While its tombstone lives, its C is spent: the same award again is a duplicate (the block's fault). The expired award's tombstone
        // was dropped at once (Story 9.6), so the replay uses the cancelled one's C.
        let replay = build(&mut s, Build::unchecked(Vec::new(), 602).with_items(vec![sign_terms(phase1_math::AwardTerms { commitment: to_cancel.terms.commitment, expiry_epoch: 3, ..terms(COIN) }, key)], vec![]));
        assert_rejected_and_unchanged(&mut s, &replay, "a pruned C", |e| is_item(e, "award", "duplicate C"));

        // Reorg off the touch: the tombstones, the remainder and the index entries all come back as the twin (which never saw the
        // touch) holds them; then back onto it, byte for byte.
        reorg_in_tests(&mut s, 10, std::slice::from_ref(&plain)).unwrap();
        twin.apply_block(&plain).unwrap();
        assert_eq!(fingerprint(&s), fingerprint(&twin));
        assert_same_rows(&s.snapshot().unwrap(), &twin.snapshot().unwrap(), "after a reorg off a touching block");
        s.rewind_to(10).unwrap();
        assert_eq!(fingerprint(&s), pre_touch, "rewinding the replacement block lands exactly on the state before the touch");
        reorg_in_tests(&mut s, 10, std::slice::from_ref(&touch)).unwrap();
        assert_eq!(fingerprint(&s), post_touch);
        assert_same_rows(&s.snapshot().unwrap(), &post_touch_rows, "after a reorg onto a touching block");
    }

    /// ⭐ The judging pass replays the PRUNE exactly where the apply runs it: at an epoch boundary, in a block that credits the city
    /// (so it is touched) and carries an item. The scratch pass opens the epoch for the city, replays the credit, then frees the
    /// expired award, and the apply (which does the same to the real rows) agrees: no machine fault, one tombstone, one new award.
    #[test]
    fn agc_state_the_judging_pass_replays_the_prune_at_a_boundary_in_a_block_that_touches_the_city_and_the_apply_agrees() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let expiring = sign_terms(phase1_math::AwardTerms { expiry_epoch: 0, ..terms(10 * COIN) }, key);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![expiring.clone()], vec![]));
        s.apply_block(&a).unwrap();
        extend(&mut s, 5, 100); // heights 5..=9, epoch 0
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().encumbered_total - s.cities().unwrap().state(CITY).unwrap().disencumbered_total, 10 * COIN);
        let root = root_now(&s);
        let new = signed_c(21, COIN, key);
        let b = build(&mut s, Build::new(vec![owing(1, root, CITY, 5)], 700).with_items(vec![new.clone()], vec![]));
        s.apply_block(&b).expect("judged with the prune replayed, applied with the prune staged");
        assert!(s.awards().unwrap().get(&expiring.terms.commitment).unwrap().is_none(), "the touched city's expired award is pruned (and, Story 9.6, its tombstone dropped at once)");
        assert!(s.awards().unwrap().get(&new.terms.commitment).unwrap().is_some());
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.cap_epoch, Some(1));
        assert_eq!(row.encumbered_total - row.disencumbered_total, COIN, "only the new award is encumbered: the expired one stopped counting");
    }

    /// ⭐ **Story 9.6 (D-134 (b)): the drop is NOT tied to a touch, and the judge replays it.** A cancelled award's tombstone (expiry 1)
    /// survives epoch 1 (`epoch == expiry`) and is dropped, with its index entry, by the epoch-2 boundary block, which touches no
    /// city at all; a rewind restores both byte for byte. In that same block instead, the city's own key registers the dropped `C`
    /// again under another expiry: the judging pass, which replays the drop before the items, accepts it exactly as the apply does.
    #[test]
    fn agc_state_a_tombstone_is_dropped_by_a_block_that_touches_no_city_and_the_judge_replays_the_drop() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let tombstone_index = |s: &AgcChainState<ModelCheck>| -> usize {
            s.snapshot().unwrap().iter().filter(|(t, k, _)| *t == AgcTable::Awards && k.first() == Some(&0x05) && k.len() == 41).count()
        };
        let doomed = sign_terms(phase1_math::AwardTerms { commitment: canonical_c(9), expiry_epoch: 1, ..terms(10 * COIN) }, key);
        let c = doomed.terms.commitment;
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![doomed.clone()], vec![]));
        s.apply_block(&a).unwrap(); // height 4
        let cancel = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![], vec![cancel_of(&doomed, key)]));
        s.apply_block(&cancel).unwrap(); // height 5: settled
        let touch = {
            let root = root_now(&s);
            build(&mut s, Build::new(vec![owing(1, root, CITY, 5)], 600))
        };
        s.apply_block(&touch).unwrap(); // height 6: the payment touches CITY, the settled row becomes a tombstone
        assert!(s.awards().unwrap().is_pruned(&c).unwrap());
        assert_eq!(tombstone_index(&s), 1);
        extend(&mut s, 13, 900); // heights 7..=19: epoch 1 opens at 10, and `epoch == expiry` keeps the tombstone
        assert!(s.awards().unwrap().is_pruned(&c).unwrap(), "epoch 1 is not past expiry 1");

        // Height 20 opens epoch 2. Its boundary spill must not reach CITY, so the block touches no city (pinned, as the expiry test does).
        let spilled = s.foundation.boundary_credits(20).unwrap().iter().any(|(city, _)| *city == CITY);
        assert!(!spilled, "the permutation's second epoch does not spill to city {CITY}: if it ever does, pick another city");
        let pre = (fingerprint(&s), s.snapshot().unwrap());
        let plain = extend(&mut s, 1, 950).remove(0);
        assert!(plain.body.payments.is_empty() && plain.body.awards.is_empty() && plain.body.stage_actions.is_empty() && plain.body.cancels.is_empty());
        assert!(!s.awards().unwrap().is_pruned(&c).unwrap() && s.awards().unwrap().get(&c).unwrap().is_none(), "dropped, untouched");
        assert_eq!(tombstone_index(&s), 0, "and its index entry with it");
        s.rewind_to(19).unwrap();
        assert_eq!(fingerprint(&s), pre.0, "the rewind restores the dropped tombstone");
        assert_same_rows(&s.snapshot().unwrap(), &pre.1, "after rewinding the drop");
        assert!(s.awards().unwrap().is_pruned(&c).unwrap());

        // The same height again, now re-registering the dropped C under expiry 4: valid only if the judge dropped the tombstone first.
        let again = sign_terms(phase1_math::AwardTerms { commitment: c, expiry_epoch: 4, ..terms(10 * COIN) }, key);
        let b = build(&mut s, Build::new(Vec::new(), 951).with_items(vec![again], vec![]));
        s.apply_block(&b).expect("judged with the drop replayed before the items, applied with the drop staged");
        let stored = s.awards().unwrap().get(&c).unwrap().expect("a live row under the dropped C");
        assert_eq!(stored.terms.expiry_epoch, 4);
        assert_eq!(tombstone_index(&s), 0);
    }

    /// A sibling BRANCH one over a count limit is refused by `choose_fork` (`authenticate_branch`'s pure checks) before anything is
    /// rewound: `MAX_AWARDS_PER_BLOCK` + 1 awards, one more award than the per-city limit for one city, and 17 stage actions on one `C`.
    #[test]
    fn agc_state_a_branch_one_over_a_count_limit_is_refused_before_anything_is_rewound() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let junk = |city: u32, i: u32| SignedAward {
            terms: phase1_math::AwardTerms { city, commitment: [i as u8; 32], ..terms(COIN) },
            signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
        };
        let (max_awards, max_per_city) = (phase1_math::MAX_AWARDS_PER_BLOCK, phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK);
        let cities = (max_awards + 1).div_ceil(max_per_city) as u32; // enough cities that none is over its own limit
        let b65 = build(&mut s, Build::unchecked(Vec::new(), 80).with_items((0..=max_awards as u32).map(|i| junk(i % cities, i)).collect(), vec![]));
        let b5 = build(&mut s, Build::unchecked(Vec::new(), 81).with_items((0..=max_per_city as u8).map(|i| signed_c(40 + i, COIN, key)).collect(), vec![]));
        let b17 = stage_block(
            &mut s,
            (0..=phase1_math::MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK).map(|_| StageAction::Sync { c: [7; 32], k1_public: [1; 32], payee: [2; 32], signature: [0; 64] }).collect(),
            82,
            true,
        );
        let p4 = build(&mut s, Build::new(Vec::new(), 77));
        s.apply_block(&p4).unwrap();
        let before = fingerprint(&s);
        for (what, block, kind, reason) in [
            ("MAX_AWARDS_PER_BLOCK + 1 awards", &b65, "award", "MAX_AWARDS_PER_BLOCK"),
            ("one award over the per-city limit", &b5, "award", "MAX_AWARDS_PER_CITY_PER_BLOCK"),
            ("one stage action over the per-city limit on one C", &b17, "stage action", "MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK"),
        ] {
            let e = s.choose_fork(3, std::slice::from_ref(block)).expect_err(what);
            assert!(is_item(&e, kind, reason), "{what}: {e:?}");
            assert_eq!(fingerprint(&s), before, "{what}: nothing was rewound");
        }
    }

    /// ⭐ The byte budget is the flat floor at the median floor, and the share takes over only above the crossover (D-146). The median is clamped to the long-window
    /// median (the genesis prefill, 27,230 B, until the chain has a long history), so a state test cannot grow it past 1.7 x the floor (46,291 B, 5% = 2,314 B): what
    /// this test pins in the STATE is that at every median a state can have, the budget is the flat 32,768 B (D-846) and the floor of 4 cancellations (7,988 B each since Story 23.3;
    /// 124 of 132 B before) passes the budget while 5 do not. That the budget FOLLOWS a grown median above 655,360 B (45,000 B at 900,000 B) is `phase1-math`'s `the_d130_limits_are_pinned_to_
    /// mechanisms_md_section_2` (the function the state calls), as the old version of this test showed it by swapping the windows.
    #[test]
    fn agc_state_the_mechanism_3_byte_budget_is_the_flat_floor_at_the_median_floor_and_follows_the_median_above_the_crossover() {
        use crate::chain_storage::{block_width::BlockWidthWindows, kv::MemKvStore};
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let junk_cancel = |i: u32| SignedCancel {
            // 16 cities: at most 8 each (`MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK`), so only the byte budget is near.
            terms: CancelTerms { code: [0x0C; 32], city: i % 16, commitment: [i as u8; 32] },
            signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
        };
        let judge = |s: &mut AgcChainState<ModelCheck>, n: u32| {
            let body = AgcBlockBody {
                coinbase: Some(CoinbaseOutput::new(small(1), tag(1)).unwrap()),
                cancels: (0..n).map(junk_cancel).collect(),
                ..Default::default()
            };
            s.preview_body(&body, 1_000).expect_err("junk signatures never pass")
        };
        let m = s.widths().unwrap().effective_median().unwrap();
        assert_eq!(m, phase1_math::MEDIAN_FLOOR_BYTES);
        assert_eq!(phase1_math::m3_block_budget(m), phase1_math::M3_BLOCK_FLOOR_BYTES, "5% of the floor is 1,361 B: the flat floor governs");
        assert!(is_item(&judge(&mut s, 4), "cancellation", "signature"), "31,952 B fit the 32,768 B budget");
        assert!(is_item(&judge(&mut s, 5), "items", "M3_BLOCK_SHARE"), "39,940 B are over");
        // The widest median a state can have (its short window all at 1.7 x the long-window median) is still below the crossover: the budget does not move.
        let mut wide = BlockWidthWindows::from_store(Box::new(MemKvStore::new())).unwrap();
        // More than half of the short window at 46,000 B, so its median is 46,000 (60 blocks of the old 100; 120 of Story 1.25's 200).
        for h in 1..=(phase1_math::SHORT_WINDOW_BLOCKS * 3 / 5) {
            wide.push(h, 46_000).unwrap();
        }
        let m_wide = wide.effective_median().unwrap();
        assert!(m_wide > m && m_wide <= 46_291, "the clamp: {m_wide}");
        let floor_state = std::mem::replace(&mut s.widths, wide);
        assert_eq!(phase1_math::m3_block_budget(m_wide), 32_768, "still the flat floor");
        assert!(is_item(&judge(&mut s, 5), "items", "M3_BLOCK_SHARE"), "and 5 are still over at the widest median");
        s.widths = floor_state;
    }

    /// A stage action on a SETTLED (cancelled) award is refused as the block's fault and charges no fee: the state is byte for
    /// byte as it was. Story 9.8 (D-132 option 1): the sync TOUCHES the award's city, so the block prunes the settled award BEFORE
    /// it judges the sync, and the refusal reason is the no-live-award one (the row is a tombstone by then), not "settled".
    #[test]
    fn agc_state_a_stage_action_on_a_settled_but_unpruned_award_is_refused_and_charges_no_fee() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let (award, k, c) = chained_award(&mut s, 13, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award.clone()], vec![]));
        s.apply_block(&a).unwrap();
        let cancel = build(&mut s, Build::new(Vec::new(), 78).with_items(vec![], vec![cancel_of(&award, key)]));
        s.apply_block(&cancel).unwrap();
        assert!(s.awards().unwrap().get(&c).unwrap().unwrap().award.settled, "settled and (no city touched since) not pruned");
        let block = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])], 79, true);
        assert_rejected_and_unchanged(&mut s, &block, "a sync on a settled award", |e| is_item(e, "stage action", "no live award"));
    }

    /// Story 9.8 (D-132 option 1, DW-350): a city credited by nothing but its zone deposit gets its expired award pruned, and its
    /// cap back, by registering an award of its own. The control (an award that has NOT expired) shows the same new award is
    /// refused for the cap; judge and apply agree (`apply_block` judges first, so an accepted block is one they agreed on).
    #[test]
    fn agc_state_a_deposit_only_city_that_registers_an_award_regains_the_cap_its_expired_award_held() {
        let key = &signer().0;
        let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut s = awardable_with(d1.path(), 12 * COIN, 100 * COIN);
        let mut control = awardable_with(d2.path(), 12 * COIN, 100 * COIN);
        arm(&mut s);
        arm(&mut control);
        // The same chain, but the control's first award expires at epoch 6, so it never frees the cap here.
        let expiring = sign_terms(phase1_math::AwardTerms { expiry_epoch: 0, ..terms(10 * COIN) }, key);
        let lasting = sign_terms(phase1_math::AwardTerms { expiry_epoch: 6, ..terms(10 * COIN) }, key);
        for (st, first) in [(&mut s, &expiring), (&mut control, &lasting)] {
            let a = build(st, Build::new(Vec::new(), 77).with_items(vec![first.clone()], vec![]));
            st.apply_block(&a).unwrap();
            extend(st, 6, 100); // heights 5..=10: height 10 opens epoch 1, which credits no counter of CITY
        }
        // Seed `outflow` (test-only, on disk) so exactly 30 COIN is available before any prune: below the epoch's plain 10 % cap (30.333 COIN at city 5's D-843 rate of 3,616 AGC a year; about 33.5 at D-809's 4,000; D-209),
        // so the AVAILABLE treasury is what binds.
        let mut states = Vec::new();
        for (st, dir) in [(s, d1.path()), (control, d2.path())] {
            let row = st.cities().unwrap().state(CITY).unwrap();
            assert_eq!(row.cap_epoch, Some(1));
            assert_eq!(row.encumbered_total - row.disencumbered_total, 10 * COIN, "the expired award still counts: no touch yet");
            let avail = st.cities().unwrap().available(CITY, 1).unwrap();
            drop(st);
            let mut st = edit_row(dir, &[(16, avail - 30 * COIN), (96, avail - 30 * COIN)]);
            arm(&mut st);
            let now = st.cities().unwrap().available(CITY, 1).unwrap();
            assert!(now >= 30 * COIN && now < 30 * COIN + COIN, "about 30 COIN available: {now}");
            states.push(st);
        }
        let mut control = states.pop().unwrap();
        let mut s = states.pop().unwrap();
        let cap = s.cities().unwrap().state(CITY).unwrap().epoch_cap;
        // Fits the cap and, once the expired 10 COIN is freed, the treasury (with its fee); but not the 30 COIN available before.
        let total = 30 * COIN + COIN / 4; // Story 1.26 (D-843): city 5's cap is now 30.333 COIN; 32 COIN under D-809, when it was about 33.5
        assert!(total < cap && total > 30 * COIN && total + award_fee() <= 40 * COIN, "total {total}, cap {cap}");
        let new = signed_c(31, total, key);
        let refused = build(&mut control, Build::unchecked(Vec::new(), 800).with_items(vec![new.clone()], vec![]));
        assert_rejected_and_unchanged(&mut control, &refused, "no prune without expiry", |e| is_item(e, "award", "available"));

        let accepted = build(&mut s, Build::new(Vec::new(), 800).with_items(vec![new.clone()], vec![]));
        s.apply_block(&accepted).expect("the award touches its city: the expired award is pruned first, the cap is back");
        // Story 9.6: an expired award's tombstone is dropped in the block that made it (`epoch > expiry`), so nothing of it remains.
        assert!(s.awards().unwrap().get(&expiring.terms.commitment).unwrap().is_none() && !s.awards().unwrap().is_pruned(&expiring.terms.commitment).unwrap());
        assert!(s.awards().unwrap().get(&new.terms.commitment).unwrap().is_some());
        let row = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(row.encumbered_total - row.disencumbered_total, total, "only the new award is encumbered");
    }

    /// Story 9.8: a stage action and a cancellation each touch their city too (the sync's city is its award's, read before the
    /// prune), and a city that is credited AND acts is pruned once (the touched set is deduplicated, or the second listing would
    /// find a pruned row and fail as corrupt).
    #[test]
    fn agc_state_a_stage_action_and_a_cancellation_touch_their_city_and_a_credited_acting_city_is_pruned_once() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let expiring = sign_terms(phase1_math::AwardTerms { expiry_epoch: 0, ..terms(10 * COIN) }, key);
        let (live, k, c) = chained_award(&mut s, 41, COIN, key, 6);
        let doomed = signed_c(42, COIN, key);
        // Three awards of CITY, in two blocks: `MAX_AWARDS_PER_CITY_PER_BLOCK` is 2 since Story 1.25 (4 at 120 s). Heights 4 and 5.
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![expiring.clone(), live.clone()], vec![]));
        s.apply_block(&a).unwrap();
        let a2 = build(&mut s, Build::new(Vec::new(), 76).with_items(vec![doomed.clone()], vec![]));
        s.apply_block(&a2).unwrap();
        extend(&mut s, 5, 100); // to height 10, epoch 1
        // A sync alone touches CITY: the expired award is pruned in the same block.
        let sync = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])], 810, false);
        s.apply_block(&sync).expect("a sync is judged after the prune");
        assert!(s.awards().unwrap().get(&expiring.terms.commitment).unwrap().is_none(), "the sync touched its award's city");
        // A cancellation alone touches CITY: fresh expired award first.
        let d2 = tempfile::tempdir().unwrap();
        let mut t = {
            let mut t = awardable(d2.path());
            arm(&mut t);
            let a = build(&mut t, Build::new(Vec::new(), 77).with_items(vec![expiring.clone(), doomed.clone()], vec![]));
            t.apply_block(&a).unwrap();
            extend(&mut t, 6, 100);
            let cb = build(&mut t, Build::new(Vec::new(), 811).with_items(vec![], vec![cancel_of(&doomed, key)]));
            t.apply_block(&cb).expect("a cancellation touches its city");
            assert!(t.awards().unwrap().get(&expiring.terms.commitment).unwrap().is_none(), "the cancellation touched its city");
            t
        };
        // Credited AND acting (a payment's demurrage credits CITY and an award is registered for it): CITY is listed once, no corruption.
        let root = root_now(&t);
        let extra = signed_c(43, COIN, key);
        let b = build(&mut t, Build::new(vec![owing(1, root, CITY, 5)], 812).with_items(vec![extra.clone()], vec![]));
        t.apply_block(&b).expect("a credited and acting city is listed once");
        // The cancelled award was settled after cb's prune, so it is this block's one candidate: listing CITY twice would push it twice
        // and fail as corrupt on the second prune.
        assert!(t.awards().unwrap().is_pruned(&doomed.terms.commitment).unwrap(), "the settled award is pruned once");
    }

    /// Story 9.8: the touched set is the ascending, deduplicated union of the credited cities and every award's, cancellation's and
    /// stage action's city (an unknown `C` adds nothing). The 256 cap itself lives in `prune_touched`, which this story does not
    /// change; the constant is pinned here, and a 257-candidate block is a recorded deferral (see the spec's `deferred`).
    #[test]
    fn agc_state_the_touched_set_is_the_sorted_deduplicated_union_of_credits_and_item_cities() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let award = signed_c(51, COIN, key);
        let stray = StageAction::Sync { c: [0xEE; 32], k1_public: [1; 32], payee: [2; 32], signature: [0; 64] };
        let body = AgcBlockBody {
            awards: vec![award.clone(), signed_c(52, COIN, key)],
            cancels: vec![cancel_of(&award, key)],
            stage_actions: vec![stray],
            ..Default::default()
        };
        let got = touched_cities(&s.awards, &mut s.hasher, vec![9, 7, 9], &body).unwrap();
        assert_eq!(got, vec![CITY, 7, 9], "ascending, deduplicated; the award's and cancel's city (CITY=5) is included; an unknown C adds nothing");
        assert_eq!(phase1_math::MAX_PRUNE_PER_BLOCK, 256);
    }

    /// **D-205 (Story 9.11, DW-525), inverting the old DW-344 pin for stage actions:** a city that has spent its WHOLE epoch cap on
    /// awards can still sync and release, because a stage action's fee is outside `MONTHLY_COMMITMENT_CAP`; the cap counter does not
    /// move. R-14 still bounds the fee (`city_counters` / `mint.rs` tests). A cancellation's fee still counts (the cancel test above).
    #[test]
    fn agc_state_a_release_or_sync_is_accepted_at_a_spent_cap_and_does_not_move_the_cap_counter() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        // The cap holds exactly the award and its fee: nothing is left for any stage fee (the old behaviour refused both).
        let mut s = awardable_with(dir.path(), 1_000 * COIN, COIN + award_fee());
        arm(&mut s);
        relax_first_release(&mut s);
        let (award, k, c) = chained_award(&mut s, 14, COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        let spent = s.cities().unwrap().state(CITY).unwrap();
        assert_eq!(spent.claimed_in_epoch, spent.epoch_cap, "the cap is spent");
        let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32]);
        let fee_sync = item_fee(&sync);
        let sb = stage_block(&mut s, vec![sync], 78, false);
        s.apply_block(&sb).expect("a sync's fee is outside the cap");
        let release = StageAction::Release { c, k_i: k[2], bps: 2500 };
        let fee_release = item_fee(&release);
        let rb = stage_block(&mut s, vec![release], 79, false);
        s.apply_block(&rb).expect("a release's fee is outside the cap");
        let row = s.cities().unwrap().state(CITY).unwrap();
        let due = COIN * 2500 / 10_000;
        assert_eq!(row.claimed_in_epoch, spent.claimed_in_epoch, "the cap counter did not move");
        assert_eq!(row.outflow, spent.outflow + fee_sync + due + fee_release, "the fees and the tranche left the treasury");
        assert_eq!(s.awards().unwrap().get(&c).unwrap().unwrap().award.released, due, "the tranche was paid");
    }

    // ---- Story 2.19: a stage release mints a note the payee can spend ---------------------------------------------------------

    /// Overwrites fields of CITY's counter row ON DISK (offsets: `demurrage_in` 0, `outflow` 16, `epoch_cap` 64, `claimed_in_epoch` 80,
    /// `minted` 96), the way `awardable_with` seeds it, then reopens. The state must be dropped first.
    fn edit_row(dir: &std::path::Path, edits: &[(usize, u128)]) -> AgcChainState<ModelCheck> {
        {
            let mut env = open_chain_state_env(dir, LMDBConfig::default()).unwrap();
            let mut row = env.city_counters.get(&CITY.to_be_bytes()).unwrap().expect("the city's row exists");
            for (at, v) in edits {
                row[*at..*at + 16].copy_from_slice(&v.to_be_bytes());
            }
            env.city_counters.put(&CITY.to_be_bytes(), &row).unwrap();
        }
        reopen(dir)
    }

    /// A state at height 12 in EPOCH 1 (the zone deposit has begun to accrue: `deposit_in(rate, 1, admission) > 0`), whose city has
    /// `demurrage` collected and `cap` of headroom. A release there can legitimately MINT: demurrage covers little, the entitlement the rest.
    pub(super) fn awardable_epoch_1(dir: &std::path::Path, demurrage: u128, cap: u128) -> AgcChainState<ModelCheck> {
        let mut s = reopen(dir);
        s.apply_genesis().unwrap();
        extend(&mut s, 12, 10);
        assert_eq!(phase1_math::epoch_at_height_in(12, s.blocks_per_epoch()), 1);
        drop(s);
        let mut s = edit_row(dir, &[(0, demurrage), (64, cap), (80, 0)]);
        arm(&mut s);
        // Story 9.12: these tests are about releases' notes and mints, not the first-release wait (which has its own tests).
        relax_first_release(&mut s);
        s
    }

    fn accrued(s: &AgcChainState<ModelCheck>, epoch: u32) -> u128 {
        let r = s.cities().unwrap().roster().unwrap().get(CITY).unwrap().clone();
        phase1_math::deposit_in(r.genesis_rate(), epoch, r.admission_epoch).unwrap()
    }

    /// The tree root re-derived from a leaf and its membership path with the node's own hash: a wallet proves exactly this.
    fn climb<V: PaymentCheck>(s: &mut AgcChainState<V>, index: u64) -> crate::chain_storage::poseidon2::Field {
        let path = s.notes().unwrap().path(index).unwrap();
        let mut cur = s.notes().unwrap().commitment(index).unwrap().expect("the leaf");
        let mut i = index;
        for sib in path {
            cur = if i & 1 == 1 { s.hasher.node(&sib, &cur).unwrap() } else { s.hasher.node(&cur, &sib).unwrap() };
            i >>= 1;
        }
        cur
    }

    /// ⭐ **Story 2.19: a release creates a NOTE worth exactly `due`, whose opening anyone can rebuild from public block data, and the
    /// city's `minted` rises with it.** The test derives the opening INDEPENDENTLY of the node's function (the tag spelled out, the
    /// note hash by hand): `pk = payee`, `amount = due`, `r = H(AGC/v1/release-note, C, bps)`, `stamp` = the block's epoch. It checks
    /// the leaf in the tree equals it, that the leaf has a membership path to the header's `note_root` (what a spend proves), that the
    /// release added exactly one leaf beside the matured coinbase, and that `minted` rose by the mint of the release and of its fee.
    #[test]
    fn agc_state_a_release_creates_a_note_worth_exactly_due_that_anyone_can_rebuild_from_public_block_data() {
        use crate::chain_storage::poseidon2::{from_u64, tag, TAG_NOTE_ASCII};
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        // 1 AGC of collected demurrage: the release (2.5 AGC) is mostly the entitlement's.
        let mut s = awardable_epoch_1(dir.path(), COIN, 500 * COIN);
        let payee = from_u64(0x9a9a);
        let (award, k, c) = chained_award(&mut s, 21, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        let sb = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], payee)], 78, false);
        s.apply_block(&sb).unwrap();

        let release = StageAction::Release { c, k_i: k[2], bps: 2500 };
        let (fee_r, due) = (item_fee(&release), 10 * COIN * 2500 / 10_000);
        let rb = stage_block(&mut s, vec![release], 79, false);
        let (r0, leaves0) = (s.cities().unwrap().state(CITY).unwrap(), s.notes().unwrap().next_index());
        let applied = s.apply_block(&rb).unwrap();
        let (r1, leaves1) = (s.cities().unwrap().state(CITY).unwrap(), s.notes().unwrap().next_index());
        assert_eq!(rb.header.note_root, applied.note_root);

        // One leaf for the release, beside the matured coinbase (maturity 2: block 13's coinbase enters at 15).
        assert_eq!((applied.leaves_appended as u64, leaves1 - leaves0), (2, 2), "the matured coinbase, then the release's note");
        let index = leaves1 - 1;
        // The opening, rebuilt by hand from public data.
        let r = s.hasher.sponge(&[tag("AGC/v1/release-note"), c, from_u64(2500)]).unwrap();
        let stamp = phase1_math::epoch_at_height_in(applied.height, s.blocks_per_epoch());
        let commitment = s.hasher.sponge(&[tag(TAG_NOTE_ASCII), payee, from_u64(u64::try_from(due).unwrap()), r, from_u64(u64::from(stamp))]).unwrap();
        assert_eq!(s.notes().unwrap().commitment(index).unwrap(), Some(commitment), "the leaf is the note worth exactly `due`");
        assert_eq!(s.notes().unwrap().tag_field(index).unwrap(), Some([0u8; TAG_FIELD_LEN]), "no view tag: a public note");
        assert_eq!(climb(&mut s, index), applied.note_root, "and the leaf has a membership path to the header's root");
        // A different amount, a different payee or a different checkpoint is a different note: the opening binds all of it.
        let off = s.hasher.sponge(&[tag(TAG_NOTE_ASCII), payee, from_u64(u64::try_from(due - 1).unwrap()), r, from_u64(u64::from(stamp))]).unwrap();
        assert_ne!(off, commitment);

        // The counters: the tranche left the WIPF, and `minted` rose by what the release and its fee drew from the entitlement.
        let dem_left = r0.demurrage_in - (r0.outflow - r0.minted);
        let release_mint = due - due.min(dem_left);
        assert!(release_mint > 0, "this scenario mints (collected demurrage covers less than the tranche)");
        let fee_mint = fee_r - fee_r.min(dem_left.saturating_sub(due));
        assert_eq!(r1.minted - r0.minted, release_mint + fee_mint, "minted rose by exactly Σ mint (the release's, then its fee's)");
        assert_eq!(r1.outflow - r0.outflow, due + fee_r);
        assert!(r1.minted <= accrued(&s, 1), "and the city is still within its entitlement");
        // The coins in the note are the coins the release paid: Σ note value = Σ due, with nothing else created by it.
        assert_eq!(applied.coinbase_amount, u128::from(phase1_math::block_reward(s.record(14).unwrap().unwrap().generated_after)) + fee_r);
        crate::chain_storage::agc_state::audit::audit_entitlement(&s).expect("the full walk agrees");
    }

    /// ⭐ **Story 9.2: the public-note read serves a stage release's opening**, beside the matured coinbase, at the leaf the tree holds.
    /// The release's `pk` is the payee, `amount` is `due`, `r` is the release hash, `stamp` the block's epoch and the tag field all zero;
    /// `commitment` is the tree's leaf; and the matured coinbase is the block's FIRST leaf (offset 0), so the release sits at offset 1.
    /// The read survives a reopen of the store (the opening is in the chain index, not in memory), and a rewind off the release unserves it.
    #[test]
    fn story_9_2_the_public_notes_read_serves_a_stage_releases_opening_at_its_leaf() {
        use crate::chain_storage::poseidon2::from_u64;
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable_epoch_1(dir.path(), COIN, 500 * COIN);
        let payee = from_u64(0x9a9a);
        let (award, k, c) = chained_award(&mut s, 23, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        let sb = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], payee)], 78, false);
        s.apply_block(&sb).unwrap();
        let rb = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }], 79, false);
        let first = s.notes().unwrap().next_index();
        let applied = s.apply_block(&rb).unwrap();
        let due = 10 * COIN * 2500 / 10_000;

        fn check(s: &mut AgcChainState<ModelCheck>, applied_height: u64, applied_hash: &[u8], first: u64, c: [u8; 32], payee: crate::chain_storage::poseidon2::Field, due: u128) {
            use crate::chain_storage::poseidon2::{from_u64, tag, TAG_NOTE_ASCII};
            let read = s.public_notes_range(applied_height, applied_height + 1).unwrap();
            let b = &read.blocks[0];
            assert_eq!((b.height, b.first_index, b.output_count), (applied_height, first, 2), "the matured coinbase, then the release");
            assert_eq!(b.hash.as_slice(), applied_hash);
            assert_eq!(b.notes.len(), 2);
            assert_eq!(b.notes[0].leaf_index, first, "the matured coinbase is the first leaf");
            let n = &b.notes[1];
            assert_eq!(n.leaf_index, first + 1);
            let o = n.opening.clone();
            let r = s.hasher.sponge(&[tag("AGC/v1/release-note"), c, from_u64(2500)]).unwrap();
            let stamp = phase1_math::epoch_at_height_in(applied_height, s.blocks_per_epoch());
            assert_eq!((o.pk, u128::from(o.amount), o.r, o.stamp, o.tag_field), (payee, due, r, stamp, [0u8; TAG_FIELD_LEN]));
            let want = s.hasher.sponge(&[tag(TAG_NOTE_ASCII), payee, from_u64(o.amount), r, from_u64(u64::from(stamp))]).unwrap();
            assert_eq!(o.commitment, want);
            assert_eq!(s.notes().unwrap().commitment(n.leaf_index).unwrap(), Some(want), "the served opening is the tree's leaf");
        }
        check(&mut s, applied.height, applied.hash.as_slice(), first, c, payee, due);
        // The opening is in the chain index: a fresh engine over the same store serves it too.
        drop(s);
        let mut again = reopen(dir.path());
        check(&mut again, applied.height, applied.hash.as_slice(), first, c, payee, due);
        // Rewound off the release, it is not served; the block below it still is.
        again.rewind_to(applied.height - 1).unwrap();
        let after = again.public_notes_range(applied.height - 1, applied.height + 5).unwrap();
        assert_eq!((after.tip_height, after.blocks.len()), (applied.height - 1, 1), "only the block below the release remains");
    }

    /// Two releases of one award in one block append two notes, in `stage_actions` order and after the matured coinbase, each worth its own
    /// `due`: Σ note value = Σ due, and the release counter the alignment check reads is 2.
    #[test]
    fn agc_state_two_releases_in_one_block_append_two_notes_in_stage_action_order() {
        use crate::chain_storage::poseidon2::{from_u64, tag, TAG_NOTE_ASCII};
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable_epoch_1(dir.path(), COIN, 500 * COIN);
        let payee = from_u64(0x77);
        let (award, k, c) = chained_award(&mut s, 26, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        let sb = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], payee)], 78, false);
        s.apply_block(&sb).unwrap();
        assert_eq!(s.awards().unwrap().releases_made().unwrap(), 0);
        let both = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }, StageAction::Release { c, k_i: k[3], bps: 5000 }], 79, false);
        let first = s.notes().unwrap().next_index();
        let applied = s.apply_block(&both).unwrap();
        assert_eq!(applied.leaves_appended, 3, "the matured coinbase, then two release notes");
        let mut total = 0u128;
        for (i, (bps, due)) in [(2500u16, 2 * COIN + COIN / 2), (5000, 2 * COIN + COIN / 2)].into_iter().enumerate() {
            let r = s.hasher.sponge(&[tag("AGC/v1/release-note"), c, from_u64(u64::from(bps))]).unwrap();
            let want = s.hasher.sponge(&[tag(TAG_NOTE_ASCII), payee, from_u64(u64::try_from(due).unwrap()), r, from_u64(1)]).unwrap();
            assert_eq!(s.notes().unwrap().commitment(first + 1 + i as u64).unwrap(), Some(want), "release {i}");
            total += due;
        }
        assert_eq!(total, 5 * COIN, "Σ note value = Σ due = 50% of the award");
        assert_eq!(s.awards().unwrap().get(&c).unwrap().unwrap().award.released, total);
        assert_eq!(s.awards().unwrap().releases_made().unwrap(), 2);
    }

    /// The template for a block with a release carries the release's leaf: `preview_body`'s `note_root` is the one an apply derives,
    /// so a miner builds a valid header (the block builder above goes through it; this pins the leaf count and the equality directly).
    #[test]
    fn agc_state_the_template_of_a_block_with_a_release_has_the_same_note_root_as_its_apply() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable_epoch_1(dir.path(), COIN, 500 * COIN);
        let (award, k, c) = chained_award(&mut s, 22, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        let sb = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])], 78, false);
        s.apply_block(&sb).unwrap();
        let body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
            coinbase: Some(CoinbaseOutput::new(small(80), tag(80)).unwrap()),
            payments: Vec::new(),
            awards: Vec::new(),
            stage_actions: vec![StageAction::Release { c, k_i: k[2], bps: 2500 }],
            cancels: Vec::new(),
            foundation_payments: Vec::new(),
            term_items: Vec::new(),
            two_input_payments: Vec::new(),
        };
        let before = s.note_root().unwrap();
        let preview = s.preview_body(&body, 1_000).unwrap();
        assert_eq!(s.note_root().unwrap(), before, "a preview changes nothing");
        assert_ne!(preview.note_root, before);
        let plain = AgcBlockBody { stage_actions: Vec::new(), ..body.clone() };
        let without = s.preview_body(&plain, 1_000).unwrap();
        assert_ne!(preview.note_root, without.note_root, "the release's leaf is in the template's root");
    }

    /// ⭐ **DW-175: a block that would mint past a city's entitlement is refused as the block's fault, before anything is staged**, on
    /// the rows the block raised and not on the roster. The invariant "holds by construction" (R-14 bounds `outflow` by `deposit +
    /// demurrage`), so no honest block reaches the check: the test breaks the construction with a hook that raises the city's `minted` on
    /// the judging pass's scratch rows past the accrual, as a broken rule would. A city the block did NOT raise is not walked.
    #[test]
    fn agc_state_a_block_that_would_mint_past_a_citys_entitlement_is_refused_as_the_blocks_fault() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable_epoch_1(dir.path(), COIN, 500 * COIN);
        let (award, k, c) = chained_award(&mut s, 23, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        let sb = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])], 78, false);
        s.apply_block(&sb).unwrap();
        let rb = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }], 79, false);
        let over = accrued(&s, 1) + 1;
        s.hooks.break_entitlement_in_judge = Some((CITY, over));
        assert_rejected_and_unchanged(&mut s, &rb, "a release that mints past the entitlement", |e| {
            is_item(e, "items", "exceeds the accrued entitlement") && e.is_the_blocks_fault()
        });
        assert_eq!(s.awards().unwrap().get(&c).unwrap().unwrap().award.released, 0, "the tranche was not paid");
        // The template is judged the same way.
        let e = s.preview_body(&rb.body, 1_000).expect_err("the template is refused too");
        assert!(is_item(&e, "items", "exceeds the accrued entitlement"), "{e:?}");
        // A raise within the entitlement is not a violation, and the same block then lands.
        // (A refused block is remembered as bad, so the block that lands is another with the same release.)
        s.hooks.break_entitlement_in_judge = Some((CITY, 0));
        let again = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }], 80, false);
        s.apply_block(&again).expect("with the rule intact the block lands");
        s.hooks.break_entitlement_in_judge = None;
        // The audit's full walk names the city once the corruption is in the rows themselves (minted past the accrual).
        drop(s);
        let s = edit_row(dir.path(), &[(96, 1_000_000 * COIN), (16, 1_000_000 * COIN)]);
        let e = crate::chain_storage::agc_state::audit::audit_entitlement(&s).expect_err("minted exceeds the accrual");
        assert!(matches!(&e, crate::chain_storage::agc_state::audit::AuditError::Entitlement(v) if v.city == CITY), "{e:?}");
    }

    /// DW-175: a row whose `outflow` rose and whose `minted` did NOT is still checked. A release paid wholly from collected demurrage
    /// mints nothing, so only "no more charged to demurrage than collected" guards it: the hook over-charges `outflow` on the scratch
    /// rows (as a broken rule would) and the block is refused as its own fault. Checking only rows whose `minted` rose lets it land.
    #[test]
    fn agc_state_a_block_that_charges_demurrage_past_what_was_collected_without_minting_is_refused() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        // 500 AGC of collected demurrage: the 2.5 AGC release and its fee are paid from it, and nothing is minted.
        let mut s = awardable_epoch_1(dir.path(), 500 * COIN, 500 * COIN);
        let (award, k, c) = chained_award(&mut s, 27, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        let sb = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])], 78, false);
        s.apply_block(&sb).unwrap();
        let minted0 = s.cities().unwrap().state(CITY).unwrap().minted;
        let rb = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }], 79, false);
        s.hooks.break_outflow_in_judge = Some((CITY, 1_000 * COIN));
        assert_rejected_and_unchanged(&mut s, &rb, "a release that charges demurrage past what was collected", |e| {
            is_item(e, "items", "more charged to demurrage than collected") && e.is_the_blocks_fault()
        });
        s.hooks.break_outflow_in_judge = None;
        let again = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }], 80, false);
        s.apply_block(&again).expect("with the rule intact the block lands");
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().minted, minted0, "the release minted nothing: demurrage paid it");
    }

    /// ⭐ A reorg that disconnects a release removes the note and restores `minted` exactly, and re-applying it gives the same root.
    #[test]
    fn agc_state_rewinding_a_release_removes_its_note_and_restores_minted_exactly() {
        let key = &signer().0;
        let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut s = awardable_epoch_1(d1.path(), COIN, 500 * COIN);
        let mut twin = awardable_epoch_1(d2.path(), COIN, 500 * COIN);
        let (award, k, c) = chained_award(&mut s, 24, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        let sb = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])], 78, false);
        s.apply_block(&sb).unwrap();
        twin.apply_block(&a).unwrap();
        twin.apply_block(&sb).unwrap();
        let (pre, pre_rows) = (fingerprint(&s), s.snapshot().unwrap());
        let (minted0, leaves0) = (s.cities().unwrap().state(CITY).unwrap().minted, s.notes().unwrap().next_index());
        let rb = stage_block(&mut s, vec![StageAction::Release { c, k_i: k[2], bps: 2500 }], 79, false);
        s.apply_block(&rb).unwrap();
        let (post, post_rows) = (fingerprint(&s), s.snapshot().unwrap());
        assert!(s.cities().unwrap().state(CITY).unwrap().minted > minted0);
        assert_eq!(s.notes().unwrap().next_index(), leaves0 + 2);

        s.rewind_to(14).unwrap();
        assert_eq!(fingerprint(&s), pre, "the note, the mint and the award row are all back");
        assert_same_rows(&s.snapshot().unwrap(), &pre_rows, "after rewinding a release");
        assert_eq!(s.cities().unwrap().state(CITY).unwrap().minted, minted0);
        assert_eq!(s.notes().unwrap().next_index(), leaves0);
        // The same block again lands on the same bytes.
        s.apply_block(&rb).unwrap();
        assert_eq!(fingerprint(&s), post);
        assert_same_rows(&s.snapshot().unwrap(), &post_rows, "after re-applying the release");
        // And a branch that does NOT carry it (a plain block) leaves no trace: equal to a twin that never saw the release.
        let p = build(&mut twin, Build::new(Vec::new(), 90));
        reorg_in_tests(&mut s, 14, std::slice::from_ref(&p)).unwrap();
        twin.apply_block(&p).unwrap();
        assert_eq!(fingerprint(&s), fingerprint(&twin));
        assert_same_rows(&s.snapshot().unwrap(), &twin.snapshot().unwrap(), "after a reorg off a release");
    }

    /// ⭐ **DW-149: the payee a first sync binds must be a canonical field element**, or its note could never be hashed and the award
    /// would be stranded at the first release. Refused at the sync, as the block's fault, changing nothing; a canonical one binds.
    #[test]
    fn agc_state_a_first_sync_naming_a_non_canonical_payee_is_refused_before_it_can_strand_the_award() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let (award, k, c) = chained_award(&mut s, 25, 10 * COIN, key, 6);
        let a = build(&mut s, Build::new(Vec::new(), 77).with_items(vec![award], vec![]));
        s.apply_block(&a).unwrap();
        // The BN254 modulus itself and an all-ones value: neither is below it.
        for bad in [[0xff; 32], crate::validation::payment::BN254_FR_MODULUS_BE] {
            let sb = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], bad)], 78, true);
            assert_rejected_and_unchanged(&mut s, &sb, "a non-canonical payee", |e| is_item(e, "stage action", "canonical") && e.is_the_blocks_fault());
        }
        assert_eq!(s.awards().unwrap().get(&c).unwrap().unwrap().chain.payee, None, "nothing bound");
        let ok = stage_block(&mut s, vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])], 78, false);
        s.apply_block(&ok).expect("a canonical payee binds");
    }

    /// DW-175: the public audit runs the full mint walk. `audit_city_counters` over a chain whose counters re-add correctly still fails,
    /// naming the city, once a row's `minted` is past its accrual (a corrupt or hand-edited store cannot pass quietly).
    #[test]
    fn agc_state_the_city_counter_audit_also_refuses_a_row_minted_past_its_entitlement() {
        use crate::chain_storage::agc_state::audit::{audit_city_counters, AuditError};
        let dir = tempfile::tempdir().unwrap();
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        let blocks = extend(&mut s, 12, 10);
        audit_city_counters(&s, blocks.iter()).expect("an honest chain passes the whole audit");
        drop(s);
        // `minted` (96) and `outflow` (16) only: `demurrage_in`, which the re-add compares, is untouched.
        let s = edit_row(dir.path(), &[(96, 1_000_000 * COIN), (16, 1_000_000 * COIN)]);
        let e = audit_city_counters(&s, blocks.iter()).expect_err("minted exceeds the accrual");
        assert!(matches!(&e, AuditError::Entitlement(v) if v.city == CITY), "{e:?}");
    }

    /// Story 2.19, Story 13.1: a note derivation's refused input is the block's (D-61), as is a `due` no note can hold. (The classification
    /// is `From<NoteDeriveError> for AgcStateError`, the only conversion. Story 14.3: the machine-fault half, a dead `bb` hasher, is gone.)
    #[test]
    fn agc_state_a_release_note_error_refused_input_is_the_blocks_fault() {
        use crate::{blocks::agc_block::NoteDeriveError, chain_storage::poseidon2::HasherFault};
        let hash = AgcStateError::from(NoteDeriveError::Hasher(HasherFault(Poseidon2Error::NonCanonical { index: 0 })));
        assert!(hash.is_the_blocks_fault(), "{hash:?}");
        let wide = AgcStateError::from(NoteDeriveError::Block(AgcBlockError::ReleaseAmountTooLarge { due: u128::from(u64::MAX) + 1 }));
        assert!(wide.is_the_blocks_fault(), "{wide:?}");
    }

    /// Story 2.19: an award whose total no note can hold is refused AT REGISTRATION (so no release of an accepted award can fail on the
    /// note's u64 amount); the largest total a note holds is accepted by the shape rule.
    #[test]
    fn agc_state_an_award_whose_total_exceeds_a_notes_u64_amount_is_refused_at_registration() {
        let key = &signer().0;
        let dir = tempfile::tempdir().unwrap();
        let mut s = awardable(dir.path());
        arm(&mut s);
        let too_big = signed_c(0x51, u128::from(u64::MAX) + 1, key);
        let block = build(&mut s, Build::unchecked(Vec::new(), 77).with_items(vec![too_big], vec![]));
        assert_rejected_and_unchanged(&mut s, &block, "a total over u64", |e| is_item(e, "award", "u64") && e.is_the_blocks_fault());
        assert!(terms(u128::from(u64::MAX)).validate_shape().is_ok());
    }

    // Story 2.20: the mempool lane for Mechanism 3's items, the template that carries them and the proof that they apply.
    mod story_2_20;

    // Story 23.3 (D-844, DW-1571, DW-1577): the order of checks for a city's items, malleability and the signature memory, through the live state.
    mod story_23_3;

    // Story 8.7d (D-206): the Foundation's payments as the block's fourth list: the carrier, the order, the bound, the lane, the reorg.
    mod story_8_7d;

    // Story 10.2 (D-208, D-215): the Foundation's term decision as the block's fifth list. ⛔ Story 10.3 found this file was never declared
    // (its nine chain-level tests did not compile into any run); declared here.
    mod story_10_2;

    // Story 10.3 (D-208): a sealed decision becomes the city's entitlement, through the live state: the judging pass, the commit and a reorg.
    mod story_10_3;

    // Story 10.4 (D-208, D-215): a decision adds a city: the payment check, the credit, the epoch and a reorg, through the live state.
    mod story_10_4;

    // Story 10.5 (D-208, D-211, D-215 item 3): a decision removes a city: the freeze, the flag at the boundary, the refused spend and a reorg.
    mod story_10_5;

    // Story 10.6 (D-208, D-211): the term-decision READ, at, before and after a boundary, through the live state.
    mod story_10_6;

    // Story 13.1 (D-217 §4 item 2; F-2, DW-351, DW-156): a tooling failure is never the block's fault. (Story 14.3: the dead-hasher tests left with the hasher's `bb` child.)
    mod story_13_1;

    // A release note is born at age 0: award -> sync -> release -> a real proof of its spend in the same epoch owes nothing.
    mod release_age_zero;

    // Story 16.4: the legitimate note-pool total is audited at every height, across a reorg, from the blocks alone (offline, never a validity rule).
    mod story_16_4;

    // Story 16.5 (DW-830): the largest legal item of each kind through the state at the floor, the crossover and the ceiling, and the randomised
    // differential of the state against `phase1_math`. The file is `tests/story_16_5.rs` (the path is relative to this inline module's directory).
    #[path = "../story_16_5.rs"]
    mod story_16_5;

    // Story 17.8 (D-827 R5, D-828): Story 17.7's treasury-fuzzer scripts replayed through the state, the model and the audit fold (EA-8 as an ignored test).
    #[path = "../story_17_8.rs"]
    mod story_17_8;
}

// ============================================================================================================================
// Story 2.6c: the mempool, the relay, the view tags, the template and the coinbase on the live path (their own file).
// ============================================================================================================================

mod story_2_6c;

// Story 2.6d: the junk-proof defence floor (JR-9), the repair command's library half, and the cutover's other tests.
mod story_2_6d;

// Story 2.6f (D-101): driving the engine from `BlockchainDatabase` through the driver trait; the reorg-path re-checks of D-57; DW-229.
mod story_2_6f;

// Story 25.4 (DW-2380): a long reorg shows the watchdog its progress; the stage measurement.
mod story_25_4;

// Story 2.6g (D-103): the template through the driver (the host's own empty mempool, DEGRADE, the miner's flag-true loop).
mod story_2_6g;

// Story 2.6j (D-105): AGC's chain between peers (the sync server, the synchronizer, the announced-block handler, the byte door's header gate, DW-235).
mod story_2_6j;

// Story 2.6k (D-106): the crash-safe kept-block store (DW-245) and the genesis guard (DW-237).
mod story_2_6k;

// Story 2.6p (D-108): the operator's resync for a node stuck behind a deep split.
mod story_2_6p;

// Story 2.6h (D-106): the legacy write doors refuse, the kill tests.
mod story_2_6h;


// Story 2.10 (D-115): the kept-block write precedes the engine commit; a kill at each point, the adopt-by-hash, the heal.
mod story_2_10;

// Story 2.12: the founder-checkpoint view over the AGC chain index; predicate tests over a forked state.
mod story_2_12;

// Story 4.3 (D-200): the founder-checkpoint predicate wired into `choose_fork`, driven through the live reorg door.
mod story_4_3;

// Story 4.4 (D-202): checkpoint retirement, `R = min(R_a, R_b)`, and the advisory downgrade after it.
mod story_4_4;

// Story 4.5 (D-201): compact relay over the pull transport (methods 5 and 6 of `t/agcsync/1`), in process.
mod story_4_5;

// Story 4.7: compact relay on the live path: the transaction id as the relay id, salted short ids, the checks before work, the budget.
mod story_4_7;

// Story 16.16 (DW-519, DW-553): the frame tripwire (the largest legal block against the RPC frame) and the fetch path's per-peer budget and cache.
mod story_16_16;

// Story 16.25 (D-815 §3, DW-553): a block too large for one message is synced in pieces (`t/agcsync/2`), and version 1 refuses it by name.
mod story_16_25;

// Story 8.7b: independent engines hold byte-identical state (an in-crate test, so `snapshot()` needs no feature; D-55's guard is untouched).
mod story_8_7b;

// Story 8.7c: the Foundation state a live node serves (read-only).
mod story_8_7c;

// Story 9.9 (D-138): relay of admitted payments and Mechanism 3 items, method 7 of `t/agcsync/1`, in process.
mod story_9_9;
mod story_4_8_tip_line;
mod story_4_8_t7;
// Story 4.8 (D-826 §1 (i)): the LocalNet small-sync-message feature, armed by AGC_LOCALNET_ONE_MESSAGE_LIMIT.
mod story_4_8_small_sync;
mod story_9_10;

// Story 12.2 (D-213): proof of work verified once per header; a RandomX seed admitted before its VM is built; push slots per peer.
mod story_12_2;
mod story_18_12;
// Story 19.5 (D-834): a dialled peer's first header is admitted past a drained strangers' bucket; the rebuilt pin window equals the live one.
mod story_19_5;
// Story 18.13 (D-828): a stuck node says so.
mod story_18_13;
// Story 18.15 (D-828): the supply check (feature `supply-check`).
mod story_18_15;

// Story 12.3 (D-213): sync follows a heavier claim; the byte door per parent; an identical prefix costs one comparison.
mod story_12_3;

// Story 12.4 (D-213): named ban classes, relay slots per peer, a banned sender refused everywhere.
mod story_12_4;

// Story 12.7 (D-213): negative proof-of-work tests on the live path (below target at difficulty > 1, the aux-PoW refusals, a two-chain tag).
mod story_12_7;
mod story_12_28;

// Story 15.1 (DW-107): the header hash binds a hash of `pow_data`; a real merge-mined header still verifies, a swapped `pow_data` breaks the link.
mod story_15_1;

// Story 16.24 (D-812): the city re-key through the live chain state.
mod story_16_24;

// Story 6.4 (D-224): pruned mode.
mod story_6_4_pruning;
mod story_15_2;
// Story 15.3 (DW-633): one node-wide serving budget, charged by work.
mod story_15_3;
// DW-969: the sync credits verified work per header-gate chunk.
mod story_969;

// Story 12.30 (D-231): a founder checkpoint is submitted, held, kept across a restart and retried on each new tip.
mod story_12_30;

// Story 16.17 (DW-849, D-814 3): the pending set cannot be filled by junk.
mod story_16_17;

// Story 17.15 (D-828): the RandomX seed age and the future-time limit fit a 60 s block (a walk at TestNet's constants).
mod story_17_15;
// Story 19.7 (D-834): the two timestamp limits to the second, with a planted clock.
mod story_19_7;
// Story 19.6 (D-834): one Monero proof of work offered again on a sibling branch and at the next height.
mod story_19_6;
// Story 19.12 (D-834, F10): a header mined at TestNet's floor with a P2Pool-built tag and aux proof, and its one-bit neighbour.
mod story_19_12;
// Story 19.13 (D-834): fork choice on branches whose difficulty really differs, and the LWMA at 60 s with the vectors both machines run.
mod story_19_13;
// Story 19.13b (D-834): the test-only LocalNet profile whose difficulty is free to move: the start gate, the manifests, the LWMA on its constants, the database refusal.
mod story_19_13b;

// Story 12.13 (D-216): Vikram's V12.4-1 repro, moved into the tree: over budget is never a ban.
mod vikram_12_4_over_budget;

// Story 9.2 (D-131): the public notes a wallet reads: the coinbase, the leaf spans, the I-10 cap, the rewind.
mod story_9_2;

// ============================================================================================================================
// Story 8.3: the Foundation account, the 16th table, written once at genesis
// ============================================================================================================================

fn foundation_rows<V: PaymentCheck>(s: &AgcChainState<V>) -> Vec<(AgcTable, Vec<u8>, Vec<u8>)> {
    s.snapshot().unwrap().into_iter().filter(|(t, _, _)| *t == AgcTable::Foundation).collect()
}

/// A fresh store, after genesis: four rows (signers, balance, settled pointer, the genesis before-image), the genesis signer set
/// 1-of-1, and (Story 8.4) the balance the genesis boundary left: the first mint, then the first decay, less what the 300 cities took.
#[test]
fn foundation_agc_state_the_genesis_writes_the_account_and_settles_the_first_boundary_in_its_one_batch() {
    let s = started(ModelCheck::default());
    let f = s.foundation().unwrap();
    assert!(f.is_written());
    let mint = 3_000_000 * phase1_math::COIN;
    let each = (mint - mint * 995 / 1000) / 300;
    assert_eq!(f.balance(), Some(mint - 300 * each));
    assert_eq!(f.tip_height(), Some(0));
    assert_eq!(f.signer_set().unwrap(), &crate::chain_storage::foundation::FoundationSignerSet::genesis());
    assert_eq!(foundation_rows(&s).len(), 4);
}

/// No operation that is not an epoch boundary touches the Foundation rows: an apply, a rewind to genesis, a reorg from it, a
/// second genesis. (Story 8.4: `check_aligned` now compares the Foundation as its 8th engine.)
#[test]
fn foundation_agc_state_the_rows_are_identical_after_every_operation_and_a_second_write_is_refused() {
    let mut x = started(ModelCheck::default());
    let genesis_rows = foundation_rows(&x);
    extend(&mut x, 2, 10);
    apply_owing(&mut x, &[(1, 5, 9)], 20);
    assert_eq!(foundation_rows(&x), genesis_rows, "after applies");
    x.rewind_to(0).unwrap();
    assert_eq!(foundation_rows(&x), genesis_rows, "after a rewind to the genesis");
    assert!(matches!(x.apply_genesis(), Err(AgcStateError::AlreadyInitialised)));
    let branch = {
        let mut y = started(ModelCheck::default());
        extend(&mut y, 2, 50)
    };
    reorg_in_tests(&mut x, 0, &branch).unwrap();
    assert_eq!(foundation_rows(&x), genesis_rows, "after a reorg from the genesis");
    assert!(matches!(
        x.foundation.write_genesis(),
        Err(crate::chain_storage::foundation::FoundationStoreError::AlreadyWritten)
    ));
}

/// A fault at every write index of the genesis never leaves a chain without its Foundation account, nor the account without the chain.
#[test]
fn foundation_agc_state_a_fault_at_every_write_index_of_the_genesis_is_all_or_nothing() {
    let mut twin = mem_state(ModelCheck::default());
    let n = twin.apply_genesis().unwrap().writes;
    assert_eq!(foundation_rows(&twin).len(), 4, "the batch holds the Foundation table's four writes (signers, balance, pointer, before-image)");
    for i in 0..=n {
        let dir = tempfile::tempdir().unwrap();
        let mut s = reopen(dir.path());
        s.inject_fault_at(Some(i));
        assert!(s.apply_genesis().is_err(), "a fault at write {i}");
        assert!(!s.foundation().unwrap().is_written(), "a fault at write {i} left the engine believing the account written");
        drop(s);
        let s = reopen(dir.path());
        let has_chain = s.tip_height().unwrap().is_some();
        assert_eq!(foundation_rows(&s).len(), if has_chain { 4 } else { 0 }, "a fault at write {i}");
    }
}

/// A store that holds a chain and no Foundation rows is refused by name, not opened with an account that is not there.
#[test]
fn foundation_agc_state_a_chain_with_no_foundation_rows_is_refused_at_open() {
    use crate::chain_storage::{atomic::LmdbAtomicStore, kv::open_chain_state_env};
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
    }
    {
        let mut env = open_chain_state_env(dir.path(), LMDBConfig::default()).unwrap();
        env.foundation.delete(&[0x00]).unwrap();
        env.foundation.delete(&[0x01]).unwrap();
    }
    let err = AgcChainState::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        randomx(),
    )
    .err()
    .expect("a chain with no Foundation account must refuse");
    assert!(
        matches!(err, AgcStateError::Foundation(crate::chain_storage::foundation::FoundationStoreError::AccountMissing)),
        "{err:?}"
    );
}

// ============================================================================================================================
// Story 8.4: the epoch boundary, AGC's first scheduled consensus action (`mechanisms.md` §6.5)
// ============================================================================================================================

/// The genesis block is the first boundary: the first mint (BEFORE the first decay), 300 cities credited, and the whole of it
/// conserved: the counters plus the balance are exactly the mint.
#[test]
fn foundation_boundary_the_genesis_block_mints_first_and_credits_exactly_300_cities() {
    let s = started(ModelCheck::default());
    let mint = 3_000_000 * phase1_math::COIN;
    let each = (mint - mint * 995 / 1000) / 300;
    let c = s.cities().unwrap();
    let credited: Vec<u32> = (0..28_414u32).filter(|city| c.demurrage_in(*city).unwrap() != 0).collect();
    assert_eq!(credited.len(), 300);
    assert!(credited.iter().all(|city| c.demurrage_in(*city).unwrap() == each));
    let total: u128 = credited.iter().map(|city| c.demurrage_in(*city).unwrap()).sum();
    assert_eq!(total + s.foundation().unwrap().balance().unwrap(), mint, "nothing created, nothing lost");
}

/// A block that is not a boundary does nothing to the Foundation: not a row, not a counter beyond the block's own credits.
#[test]
fn foundation_boundary_any_other_block_changes_nothing_of_the_foundation() {
    let mut s = started(ModelCheck::default());
    let rows = foundation_rows(&s);
    let balance = s.foundation().unwrap().balance();
    let cities_before = counters_of(&s, &(0..28_414u32).collect::<Vec<_>>());
    extend(&mut s, 3, 10);
    assert_eq!(foundation_rows(&s), rows);
    assert_eq!(s.foundation().unwrap().balance(), balance);
    assert_eq!(counters_of(&s, &(0..28_414u32).collect::<Vec<_>>()), cities_before);
}

/// The audit re-adds the spill too (it would otherwise call every genesis credit a mismatch), and checks the balance.
#[test]
fn foundation_boundary_the_audit_counts_the_spill_and_the_balance() {
    use super::audit::{audit_city_counters, AuditError};
    let mut s = started(ModelCheck::default());
    let blocks = extend(&mut s, 2, 10);
    audit_city_counters(&s, blocks.iter()).expect("the payments plus the spill are every counter");
    // A balance that is not what the boundaries leave is named.
    let mut stale = crate::chain_storage::foundation::FoundationAccount::in_memory();
    stale.write_genesis().unwrap();
    s.foundation = stale;
    assert!(matches!(audit_city_counters(&s, blocks.iter()), Err(AuditError::FoundationBalance { recorded: Some(0), .. })));
}

/// `check_aligned` has the Foundation as its 8th engine: an account behind the chain's last boundary is refused by name.
#[test]
fn foundation_boundary_check_aligned_refuses_a_foundation_that_is_not_at_the_last_boundary() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 2, 10);
    s.check_aligned().expect("aligned");
    let mut stale = crate::chain_storage::foundation::FoundationAccount::in_memory();
    stale.write_genesis().unwrap();
    s.foundation = stale;
    let err = s.check_aligned().unwrap_err();
    assert!(matches!(&err, AgcStateError::NotAligned(m) if m.contains("foundation")), "{err:?}");
}

/// The repair refuses a Foundation ahead of the chain index and one behind the boundary its target needs: it rolls neither forward
/// nor guesses (the 8th engine in `repair_preflight`).
#[test]
fn foundation_boundary_the_repair_refuses_a_foundation_ahead_of_or_behind_the_chain() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 2, 10);
    s.repair_preflight(1).expect("an aligned store may be repaired");
    let mut ahead = crate::chain_storage::foundation::FoundationAccount::in_memory();
    ahead.write_genesis().unwrap();
    ahead.settle_boundary(0).unwrap();
    ahead.settle_boundary(phase1_math::BLOCKS_PER_EPOCH).unwrap();
    s.foundation = ahead;
    let err = s.repair_preflight(1).unwrap_err();
    assert!(matches!(&err, AgcStateError::RepairRefused(m) if m.contains("ahead")), "{err:?}");
    let mut behind = crate::chain_storage::foundation::FoundationAccount::in_memory();
    behind.write_genesis().unwrap();
    s.foundation = behind;
    let err = s.repair_preflight(1).unwrap_err();
    assert!(matches!(&err, AgcStateError::RepairRefused(m) if m.contains("Foundation")), "{err:?}");
}

/// Story 8.7a: the repair preflight's "the Foundation is behind the target's boundary" check divides by the NETWORK's epoch.
/// On localnet, target 12's boundary is 10; a Foundation settled only at 0 is behind it and the repair is refused BEFORE anything
/// is written. (Divided by mainnet's 43,200, the boundary would be 0 and this Foundation would pass.)
#[test]
fn foundation_boundary_the_repair_preflight_uses_the_networks_epoch_length() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 15, 10);
    s.repair_preflight(12).expect("an aligned store may be repaired to 12");
    let mut behind = crate::chain_storage::foundation::FoundationAccount::from_store_for_epoch(
        Box::new(crate::chain_storage::kv::MemKvStore::new()),
        NET,
        EPOCH_LEN,
    )
    .unwrap();
    behind.write_genesis().unwrap();
    behind.settle_boundary(0).unwrap();
    s.foundation = behind;
    let err = s.repair_preflight(12).unwrap_err();
    assert!(
        matches!(&err, AgcStateError::RepairRefused(m) if m.contains("boundary 10")),
        "target 12's boundary is 10 on localnet: {err:?}"
    );
    s.repair_preflight(9).expect("target 9's boundary is 0, which this Foundation has settled");
}

/// Story 8.7a: on MAINNET the state reads 43,200 everywhere since Story 1.25 (21,600 at 120 s; the AC "mainnet byte-identical"): `AgcChainState::open` tells the
/// check 43,200, the state reports it, and the Foundation it opened divides by it. And on localnet the very same open says 10.
#[test]
fn agc_epoch_a_mainnet_state_opens_on_43200_and_a_localnet_state_on_10() {
    let mainnet_rules = BaseNodeConsensusManager::builder(Network::MainNet).build().expect("mainnet rules");
    let check = ModelCheck::default();
    let s = AgcChainState::open_with(Network::MainNet, mainnet_rules, Box::new(MemAtomicStore::new()), check.clone(), randomx())
        .expect("open on mainnet");
    assert_eq!(s.blocks_per_epoch(), 43_200);
    assert_eq!(s.blocks_per_epoch(), phase1_math::BLOCKS_PER_EPOCH);
    assert_eq!(check.told_epoch.get(), phase1_math::BLOCKS_PER_EPOCH, "open told the check mainnet's length");
    assert_eq!(s.foundation.blocks_per_epoch(), phase1_math::BLOCKS_PER_EPOCH, "the Foundation opened on mainnet's length");
    let local = ModelCheck::default();
    let l = mem_state(local.clone());
    assert_eq!((l.blocks_per_epoch(), local.told_epoch.get(), l.foundation.blocks_per_epoch()), (10, 10, 10));
}

/// The engines of the boundary over one `StagedChain`, WITHOUT the 43,200 real blocks between boundaries: the same
/// `stage_epoch_boundary` the real apply calls, driven one height at a time with the city engine's own block lifecycle. (The real
/// end-to-end test is `foundation_boundary_real_blocks_across_the_first_boundary`, over localnet's 10-block epoch.)
mod boundary_rig {
    use phase1_math::BLOCKS_PER_EPOCH as EPOCH;

    use super::*;
    use crate::chain_storage::{
        atomic::{MemAtomicStore, Row, StagedChain},
        city_counters::CityCounters,
        foundation::FoundationAccount,
    };

    pub struct Rig {
        pub staged: StagedChain,
        pub cities: CityCounters,
        pub foundation: FoundationAccount,
        pub tip: u64,
    }

    fn open(staged: &StagedChain) -> (CityCounters, FoundationAccount) {
        (
            CityCounters::from_stores(
                staged.table(AgcTable::CityRoster),
                staged.table(AgcTable::CityCounters),
                staged.table(AgcTable::CityJournal),
            )
            .unwrap(),
            FoundationAccount::from_store(staged.table(AgcTable::Foundation)).unwrap(),
        )
    }

    impl Rig {
        /// The genesis block, boundary included, committed.
        pub fn new() -> Rig {
            let staged = StagedChain::new(Box::new(MemAtomicStore::new()));
            let (mut cities, mut foundation) = open(&staged);
            cities.write_genesis_roster().unwrap();
            foundation.write_genesis().unwrap();
            cities.begin_block(0).unwrap();
            assert_eq!(stage_epoch_boundary(&mut foundation, &mut cities, 0).unwrap(), 301);
            cities.commit_block().unwrap();
            staged.commit().unwrap();
            Rig { staged, cities, foundation, tip: 0 }
        }

        /// Stages the next block (a boundary if its height is one), plus `extra` credits, WITHOUT committing. Returns the
        /// number of mutations the boundary staged (0 for a block that is not one).
        pub fn stage_next(&mut self, extra: &[(u32, u128)]) -> usize {
            let h = self.tip + 1;
            self.cities.begin_block(h).unwrap();
            let n = if h % EPOCH == 0 {
                stage_epoch_boundary(&mut self.foundation, &mut self.cities, h).unwrap()
            } else {
                0
            };
            for (c, a) in extra {
                self.cities.credit(*c, *a).unwrap();
            }
            self.cities.commit_block().unwrap();
            n
        }

        pub fn next(&mut self, extra: &[(u32, u128)]) {
            self.stage_next(extra);
            self.staged.commit().unwrap();
            self.tip += 1;
        }

        pub fn advance_to(&mut self, height: u64) {
            while self.tip < height {
                self.next(&[]);
            }
        }

        /// The state's `rewind_one_block`, for these engines: the same calls in the same order, one atomic batch.
        pub fn rewind_one(&mut self) {
            let new = self.tip - 1;
            if self.cities.tip_height().is_some_and(|t| t > new) {
                self.cities.rollback_to(new).unwrap();
            }
            if self.foundation.tip_height().is_some_and(|t| t > new) {
                self.foundation.rollback_to(new).unwrap();
            }
            self.staged.commit().unwrap();
            self.tip = new;
        }

        pub fn rewind_to(&mut self, target: u64) {
            while self.tip > target {
                self.rewind_one();
            }
        }

        pub fn rows(&self) -> Vec<Row> {
            self.staged.snapshot().unwrap()
        }

        pub fn counter(&self, city: u32) -> u128 {
            self.cities.demurrage_in(city).unwrap()
        }

        /// Forgets the staging and rebuilds the engines from the committed rows, as `reload` does after a failed commit.
        pub fn reload(&mut self) {
            self.staged.discard();
            let (c, f) = open(&self.staged);
            self.cities = c;
            self.foundation = f;
        }
    }

    pub fn permutation_cities(epoch: u64) -> Vec<u32> {
        let perm = crate::chain_storage::foundation::frozen_permutation().unwrap();
        phase1_math::permutation::cities_for_epoch(&perm, epoch).iter().map(|c| u32::from(*c)).collect()
    }

    /// The matrix's first row, and the I-10 pin: a boundary block stages exactly 300 counter writes and the balance, and no other
    /// block stages any of it.
    #[test]
    fn foundation_boundary_the_write_count_is_301_forever_and_no_other_block_stages_any() {
        let mut r = Rig::new();
        r.advance_to(EPOCH - 2);
        // An ordinary block: nothing of the Foundation, no counter.
        assert_eq!(r.stage_next(&[]), 0);
        let ops = r.staged.staged_ops();
        assert!(ops.iter().all(|o| o.table != AgcTable::Foundation && o.table != AgcTable::CityCounters), "{ops:?}");
        r.staged.commit().unwrap();
        r.tip += 1;
        // The boundary block.
        assert_eq!(r.stage_next(&[]), 301, "300 counters + the balance: a number fixed in the design");
        let ops = r.staged.staged_ops();
        let count = |t: AgcTable| ops.iter().filter(|o| o.table == t).count();
        assert_eq!(count(AgcTable::CityCounters), 300, "exactly the epoch's 300 cities");
        assert_eq!(count(AgcTable::Foundation), 3, "the balance, plus its settled pointer and its before-image");
        assert_eq!(count(AgcTable::CityJournal), 2, "the block's one journal record and the tip: the same two every block writes");
        assert_eq!(ops.len(), 305, "I-10: a constant, whatever the chain holds. A change that makes this grow must fail here.");
        r.staged.commit().unwrap();
        r.tip += 1;
        // The spill is the frozen permutation's 300 cities for epoch 1, each credited the same.
        let cities = permutation_cities(1);
        // Every city's counter, exactly: epoch 0's credit (genesis) plus epoch 1's (this block), by the reference model.
        let perm = crate::chain_storage::foundation::frozen_permutation().unwrap();
        let mut model = phase1_math::foundation::FoundationState::new();
        let mut expected: std::collections::BTreeMap<u32, u128> = std::collections::BTreeMap::new();
        for epoch in 0..2u64 {
            for (c, a) in model.settle_epoch(&perm, epoch).1 {
                *expected.entry(u32::from(c)).or_default() += a;
            }
        }
        assert!(cities.iter().all(|c| expected.contains_key(c)));
        for city in 0..28_414u32 {
            assert_eq!(r.counter(city), expected.get(&city).copied().unwrap_or(0), "city {city}");
        }
        assert_eq!(r.foundation.balance(), Some(model.balance));
    }

    /// The audit's replay (`re_add_foundation`) agrees with the engine after the same boundaries, past the year mint at epoch 12.
    #[test]
    fn foundation_boundary_the_audit_replay_matches_the_engine_past_a_year_mint() {
        let tip = 13 * EPOCH + 7;
        let (sums, balance) = super::super::audit::re_add_foundation(tip, EPOCH).unwrap();
        let mut r = Rig::new();
        r.advance_to(tip);
        assert_eq!(r.foundation.balance(), Some(balance));
        for city in 0..28_414u32 {
            assert_eq!(r.counter(city), sums.get(&city).copied().unwrap_or(0), "city {city}");
        }
    }

    /// A staging error after `settle_boundary` is recovered by the same path every apply error takes (`recover` -> `reload`): the
    /// staged writes are forgotten and the engine rebuilt from disk, so the in-memory Foundation is not left ahead.
    #[test]
    fn foundation_boundary_a_discarded_boundary_leaves_the_rebuilt_foundation_at_the_last_boundary() {
        let mut r = Rig::new();
        r.advance_to(EPOCH - 1);
        r.stage_next(&[]);
        assert_eq!(r.foundation.tip_height(), Some(EPOCH), "the in-memory engine is ahead while staged");
        r.reload();
        assert_eq!(r.foundation.tip_height(), Some(0));
        assert_eq!(r.tip, EPOCH - 1);
    }

    /// Fault injection extended to the boundary block: at EVERY write index of its batch, every table is untouched; then the same
    /// block commits whole.
    #[test]
    fn agc_state_a_fault_at_every_write_index_of_the_boundary_block_leaves_every_table_untouched() {
        let mut r = Rig::new();
        r.advance_to(EPOCH - 1);
        let before = r.rows();
        let n = r.stage_next(&[(7, 1)]);
        assert_eq!(n, 301);
        let writes = r.staged.staged_len();
        r.reload();
        for i in 0..=writes {
            r.tip = EPOCH - 1;
            r.stage_next(&[(7, 1)]);
            r.staged.inject_fault_at(Some(i));
            assert!(r.staged.commit().is_err(), "a fault at write {i} must fail the batch");
            assert_eq!(r.rows(), before, "a fault at write {i} left something behind");
            r.reload();
            assert_eq!(r.foundation.tip_height(), Some(0), "the rebuilt engine is at the last boundary");
        }
        r.tip = EPOCH - 1;
        r.stage_next(&[(7, 1)]);
        r.staged.commit().unwrap();
        assert_ne!(r.rows(), before);
        assert_eq!(r.foundation.tip_height(), Some(EPOCH));
    }

    /// Rewind across a boundary: the balance and all 300 counters come back exactly; rewind TO the boundary block undoes nothing and
    /// re-applying the block gives the same bytes.
    #[test]
    fn foundation_boundary_a_rewind_across_a_boundary_restores_balance_and_all_300_counters_exactly() {
        let mut r = Rig::new();
        r.advance_to(EPOCH - 1);
        let before = r.rows();
        let balance_before = r.foundation.balance();
        r.next(&[]);
        let at_boundary = r.rows();
        r.advance_to(EPOCH + 5);
        r.rewind_to(EPOCH);
        assert_eq!(r.rows(), at_boundary, "a rewind TO the boundary block keeps the spill");
        r.rewind_to(EPOCH - 1);
        assert_eq!(r.rows(), before, "the spill is undone: every row byte for byte");
        assert_eq!(r.foundation.balance(), balance_before);
        for c in permutation_cities(1) {
            assert_eq!(r.counter(c), 0, "a counter that was zero before the boundary is zero again (its row removed)");
        }
        r.next(&[]);
        assert_eq!(r.rows(), at_boundary, "re-applied identically");
    }

    /// A reorg replacing a boundary block with a different one: the old spill is undone and the new applied once: no double credit.
    #[test]
    fn foundation_boundary_a_reorg_of_a_boundary_block_credits_each_city_once() {
        let mut r = Rig::new();
        r.advance_to(EPOCH - 1);
        let spilled = permutation_cities(1);
        let c = spilled[0];
        let base = r.counter(c);
        r.next(&[(c, 5)]); // the old boundary block
        let once = r.counter(c) - 5 - base;
        assert!(once > 0);
        r.rewind_to(EPOCH - 1);
        assert_eq!(r.counter(c), base);
        r.next(&[(c, 9)]); // a different block at the same height
        assert_eq!(r.counter(c), base + once + 9, "the spill once, plus the new block's own credit, nothing of the old");
        // And a city outside the spill is untouched by either.
        let outside = (0..28_414u32).find(|x| !spilled.contains(x) && !permutation_cities(0).contains(x)).unwrap();
        assert_eq!(r.counter(outside), 0);
    }

    /// A rewind of the full `MAX_REWIND_DEPTH` over a boundary: undone in order, balance exact.
    #[test]
    fn foundation_boundary_a_720_deep_rewind_over_a_boundary_is_exact() {
        let mut r = Rig::new();
        r.advance_to(EPOCH - 400);
        let before = r.rows();
        r.advance_to(EPOCH - 400 + MAX_REWIND_DEPTH);
        assert!(r.tip > EPOCH);
        r.rewind_to(EPOCH - 400);
        assert_eq!(r.rows(), before);
        assert_eq!(r.foundation.tip_height(), Some(0));
    }

    /// Two chains built independently to the same height hold byte-identical state, across two boundaries.
    #[test]
    fn foundation_boundary_the_same_chain_replayed_from_genesis_is_byte_identical() {
        let build = || {
            let mut r = Rig::new();
            r.advance_to(2 * EPOCH + 3);
            (r.rows(), r.foundation.balance())
        };
        let (a, ba) = build();
        let (b, bb) = build();
        assert_eq!(a, b, "the same chain replayed from genesis is byte identical");
        assert_eq!(ba, bb, "and so is the foundation balance");
        // and a rewind then re-advance is the same bytes as never having rewound
        let mut r = Rig::new();
        r.advance_to(2 * EPOCH + 3);
        r.rewind_to(EPOCH - 5);
        r.advance_to(2 * EPOCH + 3);
        assert_eq!(r.rows(), a, "a rewound and re-advanced chain is byte identical to one never rewound");
    }

    /// The conserved quantity over thirteen epochs (both year mints, epoch 0 and epoch 12): every base unit minted is in a counter
    /// or in the balance.
    #[test]
    fn foundation_boundary_nothing_is_created_or_lost_across_the_years() {
        let mut r = Rig::new();
        let total_cities = |r: &Rig| -> u128 { (0..28_414u32).map(|c| r.counter(c)).sum() };
        r.advance_to(13 * EPOCH);
        let minted = 2 * 3_000_000 * phase1_math::COIN; // epoch 0 and epoch 12
        assert_eq!(total_cities(&r) + r.foundation.balance().unwrap(), minted);
    }
}

/// The same boundary through the REAL apply and rewind: an epoch of real blocks, then the boundary block mints nothing (epoch 1 is not a
/// year epoch), decays, credits the epoch's 300 cities in the block's one batch; a rewind of it restores every row, and applying it
/// again gives the same bytes. The rig above drives the same `stage_epoch_boundary` without the blocks between. Story 8.7a (DW-186):
/// localnet's epoch is 10 blocks, so this runs in the default suite through the real `apply_block` / `rewind_to`.
#[test]
fn foundation_boundary_real_blocks_across_the_first_boundary() {
    let boundary = EPOCH_LEN;
    let mut s = started(ModelCheck::default());
    extend(&mut s, boundary - 1, 10);
    // Only the tables the boundary writes: the root window evicts its oldest root on every push and cannot give it back, so a
    // whole-store comparison would fail for a reason that is not this story's.
    let mine = |s: &AgcChainState<ModelCheck>| -> Vec<_> {
        s.snapshot()
            .unwrap()
            .into_iter()
            .filter(|(t, _, _)| matches!(t, AgcTable::Foundation | AgcTable::CityCounters | AgcTable::CityJournal))
            .collect()
    };
    let before = mine(&s);
    let balance = s.foundation().unwrap().balance().unwrap();
    let b = build(&mut s, Build::new(Vec::new(), 900_001));
    let applied = s.apply_block(&b).expect("the boundary block");
    assert_eq!(s.foundation().unwrap().tip_height(), Some(boundary));
    let owed = balance - balance * 995 / 1000;
    assert_eq!(s.foundation().unwrap().balance(), Some(balance - (owed / 300) * 300));
    assert!(applied.writes > 300, "the boundary block's one batch carries the spill ({})", applied.writes);
    let after = mine(&s);
    s.rewind_to(boundary - 1).unwrap();
    assert_eq!(mine(&s), before, "the whole boundary is undone, byte for byte");
    s.apply_block(&b).expect("re-applied");
    assert_eq!(mine(&s), after, "and applies identically");
}

/// Story 8.7a: the first YEAR boundary after genesis at a short epoch (epoch 12, height `12 * EPOCH_LEN`) MINTS, through the real
/// `apply_block`, in the block's one batch, and the chain reports a second 3,000,000 AGC issued; a rewind of that one block undoes
/// the mint and the report. `cumulative_issuance` divides by the account's own epoch length, so mainnet's 43,200 here would
/// report one mint while two had been made.
#[test]
fn foundation_boundary_real_blocks_mint_again_at_the_short_epochs_first_year_boundary() {
    let year = 12 * EPOCH_LEN;
    let mint = 3_000_000 * phase1_math::COIN;
    let mut s = started(ModelCheck::default());
    extend(&mut s, year - 1, 10);
    assert_eq!(s.foundation_cumulative_issuance().unwrap(), Some(mint), "eleven epochs past genesis: one mint");
    let foundation_rows = |s: &AgcChainState<ModelCheck>| -> Vec<_> {
        s.snapshot().unwrap().into_iter().filter(|(t, _, _)| matches!(t, AgcTable::Foundation)).collect()
    };
    let before = foundation_rows(&s);
    let balance = s.foundation().unwrap().balance().unwrap();
    let b = build(&mut s, Build::new(Vec::new(), 900_002));
    s.apply_block(&b).expect("the year boundary block");
    assert_eq!(s.foundation().unwrap().tip_height(), Some(year));
    assert_eq!(s.foundation_cumulative_issuance().unwrap(), Some(2 * mint), "epoch 12 is the second year mint");
    assert!(s.foundation().unwrap().balance().unwrap() > balance + mint / 2, "the mint reached the balance");
    s.rewind_to(year - 1).unwrap();
    assert_eq!(s.foundation_cumulative_issuance().unwrap(), Some(mint), "the rewind undoes the mint");
    assert_eq!(s.foundation().unwrap().balance(), Some(balance));
    assert_eq!(foundation_rows(&s), before, "byte for byte");
}

// Story 8.6: supply accounting for the unconditional mint

/// The reporting path on the chain state: after the genesis boundary the Foundation has issued exactly one 3,000,000 AGC mint,
/// while holding less (the decay already left for the cities), and no other block changes the figure.
#[test]
fn supply_the_chain_reports_foundation_issuance_exactly_from_genesis() {
    let mut s = started(ModelCheck::default());
    let mint = 3_000_000 * phase1_math::COIN;
    assert_eq!(s.foundation_cumulative_issuance().unwrap(), Some(mint));
    assert!(s.foundation().unwrap().balance().unwrap() < mint, "issued is not held: the decay has left");
    extend(&mut s, 3, 10);
    assert_eq!(s.foundation_cumulative_issuance().unwrap(), Some(mint), "only a year boundary changes it");
}

/// D-69, R-23: the block reward is IDENTICAL with and without the Foundation. The chain here has minted the Foundation's first
/// 3,000,000 AGC at genesis; every block's reward and running total equal a replay of the bare curve that never saw the Foundation,
/// so the mint never entered `already_generated_coins` and miners keep 100%.
#[test]
fn block_reward_identical_without_foundation() {
    let mut s = started(ModelCheck::default());
    assert_eq!(s.foundation_cumulative_issuance().unwrap(), Some(3_000_000 * phase1_math::COIN), "the Foundation HAS minted");
    extend(&mut s, 6, 10);
    let mut generated: u128 = 0; // the curve with no Foundation at all
    for h in 1..=6u64 {
        let reward = phase1_math::block_reward(generated);
        generated += reward;
        let rec = s.record(h).unwrap().unwrap();
        assert_eq!(rec.generated_after, generated, "height {h}: the running total");
        assert_eq!(u128::from(rec.coinbase.unwrap().amount), reward, "height {h}: the reward");
        assert_eq!(EmissionSchedule::supply_after(h), generated, "height {h}: the schedule is Foundation-free");
    }
}

// ============================================================================================================================
// Story 8.5: the Foundation pays a person, with a stated purpose (`mechanisms.md` §6.6). Every name starts `foundation_payment`.
// ============================================================================================================================

mod foundation_payment {
    use crate::chain_storage::authority_sig::test_keys::TestKey;
    use phase1_math::BLOCKS_PER_EPOCH as EPOCH;

    use super::*;
    use crate::chain_storage::foundation::{
        FoundationPayment, FoundationPaymentError as E, FoundationSignerSet, TestSignerSetGuard,
        FOUNDATION_PURPOSE_MAX_BYTES,
    };

    const COIN: u128 = phase1_math::COIN;

    pub(super) fn keys(n: usize) -> Vec<TestKey> {
        (0..n).map(|_| TestKey::from_bytes(&rand::random::<[u8; 32]>())).collect()
    }

    /// Installs a signer set of `keys` at `threshold` as the genesis set for this test's thread.
    pub(super) fn install(keys: &[TestKey], threshold: u32) -> TestSignerSetGuard {
        let set = FoundationSignerSet::new(keys.iter().map(|k| k.verifying_key().to_bytes()).collect(), threshold).unwrap();
        TestSignerSetGuard::install(set)
    }

    /// A payment of `amount` with `purpose`, `seq`, signed by `signers` (index, key), at exactly the fee floor. Its `expiry_height` is 10,000: inside
    /// `FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` of any block below 10,000 (Story 17.19); a test at a higher height signs with [`pay_until`].
    pub(super) fn pay(seq: u64, amount: u64, purpose: &[u8], signers: &[(u32, &TestKey)]) -> FoundationPayment {
        pay_until(seq, amount, purpose, signers, 10_000)
    }

    /// [`pay`] with the given `expiry_height` (Story 17.19: at most the carrying height + 10,080, and above it).
    pub(super) fn pay_until(seq: u64, amount: u64, purpose: &[u8], signers: &[(u32, &TestKey)], expiry_height: u64) -> FoundationPayment {
        let mut p = FoundationPayment {
            seq,
            amount,
            pk: small(5_000 + seq),
            tag_field: tag(seq),
            purpose: purpose.to_vec(),
            fee: 0,
            expiry_height,
            signatures: signers.iter().map(|(i, _)| (*i, [0u8; phase1_math::HYBRID_SIGNATURE_BYTES])).collect(),
        };
        p.fee = u64::try_from(p.fee_floor()).unwrap();
        let digest = p.digest(&crate::chain_storage::chain_binding::test_genesis());
        p.signatures = signers.iter().map(|(i, k)| (*i, k.sign(&digest).to_bytes())).collect();
        p
    }

    pub(super) fn one(k: &TestKey) -> Vec<(u32, &TestKey)> {
        vec![(0, k)]
    }

    /// A block over the tip carrying `fps` (judged by the preview), with a coinbase from `seed`.
    pub(super) fn build_fp<V: PaymentCheck>(s: &mut AgcChainState<V>, fps: &[FoundationPayment], seed: u64) -> AgcBlock {
        let cb = CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk");
        let preview = s.preview_block_with_foundation(&cb, &[], fps, 1_000).expect("preview");
        let mut header = header_for(s, preview.note_root, preview.body_root);
        mine(&mut header, false);
        // Story 8.7d (D-206): the payments are the body's own fourth list, which `body_root` binds.
        AgcBlock { header, body: AgcBlockBody { coinbase: Some(cb), payments: Vec::new(), foundation_payments: fps.to_vec(), ..Default::default() } }
    }

    pub(super) fn reason(e: &AgcStateError) -> &E {
        match e {
            AgcStateError::Foundation(FoundationStoreError::Payment(r)) => r,
            other => panic!("not a foundation payment refusal: {other:?}"),
        }
    }

    pub(super) fn balance<V: PaymentCheck>(s: &AgcChainState<V>) -> u128 {
        s.foundation().unwrap().balance().unwrap()
    }

    /// ⭐ **Story 9.2: the public-note read serves a Foundation payment's opening** at the leaf the tree holds: `pk`, `amount` and the tag
    /// field are the payment's, `r = H(TAG_FOUNDATION_NOTE, seq)`, `stamp` is the block's epoch. Payments in consecutive blocks sit at
    /// consecutive leaves, in `seq` order (a block carries one since Story 17.16).
    #[test]
    fn story_9_2_the_public_notes_read_serves_foundation_payments_in_seq_order_at_their_leaves() {
        use crate::chain_storage::poseidon2::{from_u64, tag as tag_of, TAG_FOUNDATION_NOTE_ASCII, TAG_NOTE_ASCII};
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let leaves0 = s.notes().unwrap().next_index();
        let ps = [pay(0, 4_000 * COIN as u64, b"Lagos translation of the wallet guide", &one(&k[0])), pay(1, 7 * COIN as u64, b"second", &one(&k[0]))];
        // One payment a block since Story 17.16: blocks 1 and 2.
        for (p, seed) in ps.iter().zip([10u64, 11]) {
            let block = build_fp(&mut s, std::slice::from_ref(p), seed);
            s.apply_block_with_foundation_payments(&block, std::slice::from_ref(p)).expect("a valid payment");
        }
        let read = s.public_notes_range(1, 3).unwrap();
        for (i, p) in ps.iter().enumerate() {
            let b = read.blocks[i].clone();
            assert_eq!((b.first_index, b.output_count), (leaves0 + i as u64, 1));
            assert_eq!(b.notes.len(), 1, "no matured coinbase at heights 1 and 2 (it matures later), so exactly the Foundation note");
            let n = &b.notes[0];
            assert_eq!(n.leaf_index, leaves0 + i as u64, "in seq order");
            let o = &n.opening;
            let r = s.hasher.sponge(&[tag_of(TAG_FOUNDATION_NOTE_ASCII), from_u64(p.seq)]).unwrap();
            assert_eq!((o.pk, o.amount, o.tag_field, o.r, o.stamp), (p.pk, p.amount, p.tag_field, r, 0));
            let want = s.hasher.sponge(&[tag_of(TAG_NOTE_ASCII), p.pk, from_u64(p.amount), r, from_u64(0)]).unwrap();
            assert_eq!(o.commitment, want);
            assert_eq!(s.notes().unwrap().commitment(n.leaf_index).unwrap(), Some(want), "payment {i}: the served opening is the tree's leaf");
        }
    }

    /// Row 1 and the purpose's record: the balance falls by amount + fee, the note is created, the purpose is recorded.
    #[test]
    fn foundation_payment_within_balance_decrements_creates_the_note_and_records_the_purpose() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let b0 = balance(&s);
        let leaves0 = s.notes().unwrap().next_index();
        let p = pay(0, 4_000 * COIN as u64, b"Lagos translation of the wallet guide", &one(&k[0]));
        let block = build_fp(&mut s, std::slice::from_ref(&p), 10);
        let applied = s.apply_block_with_foundation_payments(&block, std::slice::from_ref(&p)).expect("a valid payment");
        assert_eq!(balance(&s), b0 - u128::from(p.amount) - u128::from(p.fee));
        assert_eq!(s.foundation().unwrap().paid(), 1);
        assert_eq!(s.notes().unwrap().next_index(), leaves0 + 1, "one note for the recipient");
        assert_eq!(applied.leaves_appended, 1);
        let rec = s.foundation().unwrap().payment_record(0).unwrap().expect("recorded");
        assert_eq!((rec.height, rec.amount, rec.purpose.as_slice()), (1, p.amount, &p.purpose[..]));
        // The fee reaches the miner like any fee.
        assert_eq!(applied.coinbase_amount + applied.width_penalty, phase1_math::block_reward(0) + u128::from(p.fee));
        // The note is the one the chain derives from the public fields (the root the header bound is the tree's).
        let epoch_len = s.blocks_per_epoch();
        let leaf = crate::chain_storage::foundation::derive_foundation_note(&mut s.hasher, &p, 1, epoch_len).unwrap();
        assert_eq!(leaf.tag_field, p.tag_field);
        assert_eq!(s.note_root().unwrap(), block.header.note_root);
        // A second payment continues the sequence; a restart-free re-check of the counters.
        let p2 = pay(1, COIN as u64, b"second", &one(&k[0]));
        let b2 = build_fp(&mut s, std::slice::from_ref(&p2), 11);
        s.apply_block_with_foundation_payments(&b2, std::slice::from_ref(&p2)).unwrap();
        assert_eq!(s.foundation().unwrap().paid(), 2);
        assert!(s.foundation().unwrap().payment_record(1).unwrap().is_some());
    }

    /// The state survives a restart with the payment in it, and a rewind restores balance, counter, record and note set exactly.
    #[test]
    fn foundation_payment_rewind_restores_the_balance_and_the_note_set_exactly() {
        let k = keys(1);
        let _g = install(&k, 1);
        let dir = tempfile::tempdir().unwrap();
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        extend(&mut s, 2, 10);
        let pre = fingerprint(&s);
        let pre_rows = s.snapshot().unwrap();
        let p = pay(0, 10 * COIN as u64, b"a purpose", &one(&k[0]));
        let block = build_fp(&mut s, std::slice::from_ref(&p), 50);
        s.apply_block_with_foundation_payments(&block, std::slice::from_ref(&p)).unwrap();
        let post = fingerprint(&s);
        assert_ne!(post, pre);
        drop(s);
        let mut s = reopen(dir.path());
        assert_eq!(fingerprint(&s), post, "a restart finds the payment");
        assert_eq!(s.foundation().unwrap().paid(), 1);
        let after_balance = balance(&s);
        s.rewind_to(2).unwrap();
        assert_same_rows(&s.snapshot().unwrap(), &pre_rows, "rows");
        assert_eq!(fingerprint(&s), pre, "every row, the balance and the note set exactly as before");
        assert_eq!(s.foundation().unwrap().paid(), 0);
        assert!(s.foundation().unwrap().payment_record(0).unwrap().is_none());
        assert_eq!(balance(&s), after_balance + u128::from(p.amount) + u128::from(p.fee));
        // Re-applying the same block and payment gives the same bytes.
        s.apply_block_with_foundation_payments(&block, std::slice::from_ref(&p)).unwrap();
        assert_eq!(fingerprint(&s), post);
    }

    /// Row 2: a payment over the balance is refused BEFORE any write, by name; the edge is exact.
    #[test]
    fn foundation_payment_exceeding_the_balance_is_rejected_before_any_write() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let b0 = balance(&s);
        let empty = build(&mut s, Build::new(Vec::new(), 10));
        let before = fingerprint(&s);
        let probe = pay(0, COIN as u64, b"x", &one(&k[0]));
        let amount = u64::try_from(b0 - u128::from(probe.fee)).unwrap();
        let exact = pay(0, amount, b"x", &one(&k[0]));
        assert_eq!(u128::from(exact.amount) + u128::from(exact.fee), b0);
        let over = pay(0, amount + 1, b"x", &one(&k[0]));
        let err = s.apply_block_with_foundation_payments(&empty, &[over]).expect_err("over the balance");
        assert!(matches!(reason(&err), E::ExceedsBalance { .. }), "{err:?}");
        assert_eq!(fingerprint(&s), before, "rejected before any write");
        // All-or-nothing over a run: a second payment that overdraws refuses the first too. A block carries one payment since Story 17.16, so the
        // run is judged where several still meet, `check_payments` (the lane's admission of its pending run).
        let half = pay(0, amount / 2 + 1, b"x", &one(&k[0]));
        let half2 = pay(1, amount / 2 + 1, b"x", &one(&k[0]));
        let err = s.foundation().unwrap().check_payments(1, b0, &[half, half2]).expect_err("the pair overdraws");
        assert!(matches!(&err, FoundationStoreError::Payment(E::ExceedsBalance { .. })), "{err:?}");
        assert_eq!(fingerprint(&s), before);
        // The exact balance is payable: it empties the account (the 10% monthly cap is a city rule, not ported here).
        s.foundation().unwrap().check_payments(1, b0, std::slice::from_ref(&exact)).expect("the whole balance is payable");
    }

    /// Row 3: authorisation is the threshold set's and nothing else's.
    #[test]
    fn foundation_payment_signed_by_the_wrong_key_or_short_of_the_threshold_is_rejected() {
        let k = keys(2);
        let stranger = keys(1);
        let _g = install(&k, 2);
        let mut s = started(ModelCheck::default());
        let empty = build(&mut s, Build::new(Vec::new(), 10));
        let before = fingerprint(&s);
        let both = |p: &FoundationPayment| s.foundation().unwrap().check_payments(1, balance(&s), std::slice::from_ref(p));
        // A stranger's key at index 1.
        let wrong = pay(0, 5 * COIN as u64, b"x", &[(0, &k[0]), (1, &stranger[0])]);
        assert!(matches!(both(&wrong), Err(FoundationStoreError::Payment(E::BadSignature { index: 1 }))));
        // One signature of the two needed.
        let short = pay(0, 5 * COIN as u64, b"x", &[(0, &k[0])]);
        assert!(matches!(both(&short), Err(FoundationStoreError::Payment(E::ThresholdNotMet { have: 1, need: 2 }))));
        // An index past the set, a repeated index, and indices out of order.
        let past = pay(0, 5 * COIN as u64, b"x", &[(0, &k[0]), (2, &k[1])]);
        assert!(matches!(both(&past), Err(FoundationStoreError::Payment(E::SignerIndexOutOfRange { index: 2, .. }))));
        let repeated = pay(0, 5 * COIN as u64, b"x", &[(0, &k[0]), (0, &k[0])]);
        assert!(matches!(both(&repeated), Err(FoundationStoreError::Payment(E::SignerIndicesNotIncreasing { .. }))));
        let unordered = pay(0, 5 * COIN as u64, b"x", &[(1, &k[1]), (0, &k[0])]);
        assert!(matches!(both(&unordered), Err(FoundationStoreError::Payment(E::SignerIndicesNotIncreasing { .. }))));
        // A signature over a payment other than the one carried (a field was changed after signing).
        let mut tampered = pay(0, 5 * COIN as u64, b"x", &[(0, &k[0]), (1, &k[1])]);
        tampered.amount += 1;
        assert!(matches!(both(&tampered), Err(FoundationStoreError::Payment(E::BadSignature { index: 0 }))));
        // The right two keys pass.
        both(&pay(0, 5 * COIN as u64, b"x", &[(0, &k[0]), (1, &k[1])])).expect("2-of-2");
        // Through the real apply: refused, nothing changed.
        let err = s.apply_block_with_foundation_payments(&empty, &[wrong]).expect_err("wrong key");
        assert!(matches!(reason(&err), E::BadSignature { .. }), "{err:?}");
        assert_eq!(fingerprint(&s), before);
    }

    /// Rows 4 and 5: the purpose is mandatory and bounded, each with its own named reason.
    #[test]
    fn foundation_payment_the_purpose_is_mandatory_bounded_and_text() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let empty = build(&mut s, Build::new(Vec::new(), 10));
        let before = fingerprint(&s);
        let check = |p: &FoundationPayment| s.foundation().unwrap().check_payments(1, balance(&s), std::slice::from_ref(p));
        // Nothing that states a purpose: empty, blank, zero-width, punctuation only (no alphanumeric character at all).
        for none in [&b""[..], b"   ", "\u{200b}\u{200b}".as_bytes(), b"---", b"?!"] {
            assert!(
                matches!(check(&pay(0, 5 * COIN as u64, none, &one(&k[0]))), Err(FoundationStoreError::Payment(E::PurposeMissing))),
                "{none:?}"
            );
        }
        // Control characters (NUL, newline, tab, escape) are not text a watcher can read.
        for ctl in [&b"fix\0the thing"[..], b"line one\nline two", b"\t", b"\x1b[31mred"] {
            assert!(
                matches!(check(&pay(0, 5 * COIN as u64, ctl, &one(&k[0]))), Err(FoundationStoreError::Payment(E::PurposeNotText))),
                "{ctl:?}"
            );
        }
        check(&pay(0, 5 * COIN as u64, "Traducción al español, wallet guide #2".as_bytes(), &one(&k[0]))).expect("ordinary Unicode text passes");
        // The rule is a frozen code-point list, never the toolchain's Unicode tables: any other script states something.
        for other in ["वॉलेट गाइड का अनुवाद", "钱包指南翻译", "ترجمة دليل المحفظة"] {
            check(&pay(0, 5 * COIN as u64, other.as_bytes(), &one(&k[0]))).unwrap_or_else(|e| panic!("{other}: {e:?}"));
        }
        // Unicode spaces, fillers and selectors alone state nothing.
        for blank in [
            "\u{00A0}\u{3000}",
            "\u{2003}\u{FEFF}\u{3164}",
            "-\u{FE0F}-",
            "\u{2800}\u{2800}",
            "\u{E0041}\u{E0100}",
            "\u{180F}\u{17B4}",
        ] {
            assert!(
                matches!(check(&pay(0, 5 * COIN as u64, blank.as_bytes(), &one(&k[0]))), Err(FoundationStoreError::Payment(E::PurposeMissing))),
                "{blank:?}"
            );
        }
        // A bidi control makes a watcher read the text in another order: refused as not text, even inside a real purpose.
        // And so are the Unicode line and paragraph separators (a line break, like LF) and the annotation controls (hidden text).
        for bidi in [
            "pay \u{202E}rof noitalsnart",
            "a\u{2066}b",
            "a\u{200F}b",
            "a\u{0085}b",
            "line one\u{2028}line two",
            "a\u{FFF9}b",
        ] {
            assert!(
                matches!(check(&pay(0, 5 * COIN as u64, bidi.as_bytes(), &one(&k[0]))), Err(FoundationStoreError::Payment(E::PurposeNotText))),
                "{bidi:?}"
            );
        }
        let at_bound = vec![b'a'; FOUNDATION_PURPOSE_MAX_BYTES];
        check(&pay(0, 5 * COIN as u64, &at_bound, &one(&k[0]))).expect("the bound itself is allowed");
        let over = vec![b'a'; FOUNDATION_PURPOSE_MAX_BYTES + 1];
        assert!(matches!(
            check(&pay(0, 5 * COIN as u64, &over, &one(&k[0]))),
            Err(FoundationStoreError::Payment(E::PurposeTooLong { len: 257, max: 256 }))
        ));
        assert!(matches!(
            check(&pay(0, 5 * COIN as u64, &[0xff, 0xfe, b'x'], &one(&k[0]))),
            Err(FoundationStoreError::Payment(E::PurposeNotText))
        ));
        let err = s.apply_block_with_foundation_payments(&empty, &[pay(0, 5 * COIN as u64, b"", &one(&k[0]))]).expect_err("no purpose");
        assert!(matches!(reason(&err), E::PurposeMissing), "{err:?}");
        assert_eq!(fingerprint(&s), before);
    }

    /// I-10: the purpose is counted in the fee, so nobody enlarges blocks for free with it.
    #[test]
    fn foundation_payment_the_fee_counts_the_purpose_bytes() {
        let k = keys(1);
        let _g = install(&k, 1);
        let s = started(ModelCheck::default());
        let short = pay(0, 5 * COIN as u64, b"x", &one(&k[0]));
        let long = pay(0, 5 * COIN as u64, &vec![b'y'; 200], &one(&k[0]));
        assert_eq!(long.wire_size(), short.wire_size() + 199);
        assert_eq!(long.fee_floor() - short.fee_floor(), 199 * phase1_math::FEE_PRICE_PER_BYTE);
        // The long purpose at the SHORT payment's fee is refused: the fee, re-signed over the digest, is below the floor.
        let mut cheap = pay(0, 5 * COIN as u64, &vec![b'y'; 200], &one(&k[0]));
        cheap.fee = short.fee;
        let digest = cheap.digest(&crate::chain_storage::chain_binding::test_genesis());
        cheap.signatures = vec![(0, k[0].sign(&digest).to_bytes())];
        assert!(matches!(
            s.foundation().unwrap().check_payments(1, balance(&s), &[cheap]),
            Err(FoundationStoreError::Payment(E::FeeBelowFloor { .. }))
        ));
        // A second signer is also counted bytes.
        assert!(pay(0, 5 * COIN as u64, b"x", &[(0, &k[0]), (1, &k[0])]).wire_size() > short.wire_size());
    }

    /// The sequence number: a replay, a skip and a duplicate in one block are each refused by name.
    #[test]
    fn foundation_payment_replay_skip_and_duplicate_are_rejected_by_name() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let p0 = pay(0, 5 * COIN as u64, b"x", &one(&k[0]));
        let b1 = build_fp(&mut s, std::slice::from_ref(&p0), 10);
        s.apply_block_with_foundation_payments(&b1, std::slice::from_ref(&p0)).unwrap();
        let empty = build(&mut s, Build::new(Vec::new(), 11));
        let before = fingerprint(&s);
        for (what, fps, expected, got) in [
            ("a replay", vec![p0.clone()], 1, 0),
            ("a skip", vec![pay(2, 5 * COIN as u64, b"x", &one(&k[0]))], 1, 2),
        ] {
            let err = s.apply_block_with_foundation_payments(&empty, &fps).expect_err(what);
            assert_eq!(reason(&err), &E::WrongSequence { expected, got }, "{what}");
            assert_eq!(fingerprint(&s), before, "{what}");
        }
        // A duplicate: in one block the count refuses it first (1 a block since Story 17.16); over a pending run it is still the sequence.
        let twice = [pay(1, 5 * COIN as u64, b"x", &one(&k[0])), pay(1, 5 * COIN as u64, b"x", &one(&k[0]))];
        let err = s.apply_block_with_foundation_payments(&empty, &twice).expect_err("a duplicate in one block");
        assert_eq!(reason(&err), &E::TooManyInBlock { count: 2, max: 1 });
        let err = s.foundation().unwrap().check_payments(2, balance(&s), &twice).expect_err("a duplicate in a run");
        assert!(matches!(&err, FoundationStoreError::Payment(E::WrongSequence { expected: 2, got: 1 })), "{err:?}");
        assert_eq!(fingerprint(&s), before);
    }

    /// The header's `note_root` binds the payment leaves: a block that omits one fails like any other.
    #[test]
    fn foundation_payment_a_block_that_omits_the_payments_leaf_fails_the_note_root() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let empty = build(&mut s, Build::new(Vec::new(), 10));
        let before = fingerprint(&s);
        let p = pay(0, 5 * COIN as u64, b"x", &one(&k[0]));
        let err = s.apply_block_with_foundation_payments(&empty, &[p]).expect_err("the header does not bind the leaf");
        assert!(matches!(err, AgcStateError::NoteRootMismatch { .. }), "{err:?}");
        assert_eq!(fingerprint(&s), before);
    }

    /// Row 6, the supply row: a payment MOVES value, it never mints. The 3M/year mint is the only issuance.
    #[test]
    fn foundation_payment_mints_nothing() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let sum_counters = |s: &AgcChainState<ModelCheck>| -> u128 {
            (0..28_414u32).map(|c| s.cities().unwrap().demurrage_in(c).unwrap()).sum()
        };
        let (b0, cities0) = (balance(&s), sum_counters(&s));
        let issued0 = s.foundation_cumulative_issuance().unwrap();
        let generated0 = s.record(0).unwrap().unwrap().generated_after;
        let p = pay(0, 4_000 * COIN as u64, b"Lagos translation of the wallet guide", &one(&k[0]));
        let block = build_fp(&mut s, std::slice::from_ref(&p), 10);
        let applied = s.apply_block_with_foundation_payments(&block, std::slice::from_ref(&p)).unwrap();
        // The Foundation's issuance and the city counters are untouched.
        assert_eq!(s.foundation_cumulative_issuance().unwrap(), issued0, "no new Foundation issuance");
        assert_eq!(sum_counters(&s), cities0, "no city counter moved");
        // The block reward stream is the bare curve's: only the reward minted, the fee is a transfer to the miner.
        let rec = s.record(1).unwrap().unwrap();
        let reward = phase1_math::block_reward(generated0);
        assert_eq!(rec.generated_after, generated0 + reward);
        assert_eq!(applied.coinbase_amount + applied.width_penalty, reward + u128::from(p.fee));
        // Conservation: what left the balance is exactly the note plus the miner's fee. Nothing appeared.
        assert_eq!(b0 - balance(&s), u128::from(p.amount) + u128::from(p.fee));
        assert_eq!(s.foundation().unwrap().paid(), 1);
    }

    /// The audit and alignment: `paid` is held to the note count, so a Foundation that disagrees with the tree is refused by name.
    #[test]
    fn foundation_payment_check_aligned_holds_the_paid_counter_to_the_note_count() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let p = pay(0, 5 * COIN as u64, b"x", &one(&k[0]));
        let block = build_fp(&mut s, std::slice::from_ref(&p), 10);
        s.apply_block_with_foundation_payments(&block, std::slice::from_ref(&p)).unwrap();
        s.check_aligned().expect("aligned after a payment");
        // A fresh Foundation account that never paid, beside a tree that holds a Foundation note: refused.
        let mut stale = crate::chain_storage::foundation::FoundationAccount::in_memory();
        stale.write_genesis().unwrap();
        stale.settle_boundary(0).unwrap();
        s.foundation = stale;
        let err = s.check_aligned().expect_err("paid says 0, the tree holds one more leaf");
        assert!(matches!(&err, AgcStateError::NotAligned(m) if m.contains("foundation payments")), "{err:?}");
    }

    /// Row 7: a payment in an epoch-boundary block applies AFTER the boundary, in the one batch: it spends what the boundary left
    /// (post-decay) and, at a year boundary, what the mint just added. Driven through the same `stage_foundation_block` the real apply
    /// calls (the rig skips the 43,200 real blocks); a rewind of that block restores every row.
    #[test]
    fn foundation_payment_in_a_boundary_block_applies_after_the_boundary_in_one_batch() {
        use super::boundary_rig::Rig;
        let k = keys(1);
        let _g = install(&k, 1);

        // (a) A mid-year boundary: the payment is checked against the DECAYED balance.
        let mut r = Rig::new();
        r.advance_to(EPOCH - 1);
        let rows_before = r.rows();
        let pre = r.foundation.balance().unwrap();
        let post_boundary = r.foundation.balance_after_boundary(EPOCH).unwrap();
        assert!(post_boundary < pre, "the boundary decays the balance");
        let probe = pay(0, COIN as u64, b"x", &one(&k[0]));
        let max = u64::try_from(post_boundary - u128::from(probe.fee)).unwrap();
        let too_much = pay(0, max + 1, b"x", &one(&k[0]));
        assert!(matches!(
            r.foundation.check_payments(1, post_boundary, &[too_much]),
            Err(FoundationStoreError::Payment(E::ExceedsBalance { .. }))
        ));
        let p = pay_until(0, max, b"x", &one(&k[0]), EPOCH + 5_000);
        let stage = |r: &mut Rig, fps: &[FoundationPayment]| {
            let h = r.tip + 1;
            r.cities.begin_block(h).unwrap();
            stage_foundation_block(&mut r.foundation, &mut r.cities, h, fps).unwrap();
            r.cities.commit_block().unwrap();
        };
        stage(&mut r, std::slice::from_ref(&p));
        let ops = r.staged.staged_ops();
        let n_foundation = ops.iter().filter(|o| o.table == AgcTable::Foundation).count();
        // balance, settled pointer and boundary before-image (8.4's three), plus the payment's before-image, the paid counter and
        // the record of the one payment: six distinct rows (the balance is written twice, and the batch keeps the last write).
        assert_eq!(n_foundation, 3 + 3, "the boundary's writes and the payment's, in the one batch");
        r.staged.commit().unwrap();
        r.tip += 1;
        assert_eq!(r.foundation.balance(), Some(0), "the payment spent the whole post-boundary balance");
        assert_eq!(r.foundation.paid(), 1);
        // Rewind: payments first, then the boundary: every row as it was.
        r.cities.rollback_to(EPOCH - 1).unwrap();
        r.foundation.undo_block(EPOCH).unwrap();
        r.staged.commit().unwrap();
        r.tip -= 1;
        assert_eq!(r.rows(), rows_before, "a rewind over a boundary block that paid restores every row exactly");

        // (b) A year boundary: the payment can spend what the mint added in the same block (mint, decay, THEN pay).
        let mut r = Rig::new();
        r.advance_to(12 * EPOCH - 1);
        let pre = r.foundation.balance().unwrap();
        let post = r.foundation.balance_after_boundary(12 * EPOCH).unwrap();
        assert!(post > pre, "the year's mint is in the post-boundary balance");
        let big = u64::try_from(pre + 1_000 * COIN).unwrap();
        assert!(u128::from(big) > pre, "more than the account held before the boundary");
        let p = pay_until(0, big, b"x", &one(&k[0]), 12 * EPOCH + 5_000);
        stage(&mut r, std::slice::from_ref(&p));
        r.staged.commit().unwrap();
        assert_eq!(r.foundation.balance(), Some(post - u128::from(p.amount) - u128::from(p.fee)));
        // And a block with neither a boundary nor a payment still writes nothing of the Foundation.
        r.tip += 1;
        let h = r.tip + 1;
        r.cities.begin_block(h).unwrap();
        stage_foundation_block(&mut r.foundation, &mut r.cities, h, &[]).unwrap();
        r.cities.commit_block().unwrap();
        assert!(r.staged.staged_ops().iter().all(|o| o.table != AgcTable::Foundation));
    }

    /// A signature binds EVERY field of the digest: changing any one after signing is a `BadSignature` (never another reason).
    #[test]
    fn foundation_payment_tampering_with_any_signed_field_after_signing_is_a_bad_signature() {
        let k = keys(1);
        let _g = install(&k, 1);
        let s = started(ModelCheck::default());
        let check = |p: &FoundationPayment| s.foundation().unwrap().check_payments(1, balance(&s), std::slice::from_ref(p));
        // The seq is tampered to the one the account expects (0), from a payment signed for seq 5.
        let mut by_seq = pay(5, 5 * COIN as u64, b"purpose", &one(&k[0]));
        by_seq.seq = 0;
        let mut by_amount = pay(0, 5 * COIN as u64, b"purpose", &one(&k[0]));
        by_amount.amount = 6 * COIN as u64;
        let mut by_pk = pay(0, 5 * COIN as u64, b"purpose", &one(&k[0]));
        by_pk.pk = small(9_999);
        let mut by_tag = pay(0, 5 * COIN as u64, b"purpose", &one(&k[0]));
        by_tag.tag_field = tag(9_999);
        let mut by_purpose = pay(0, 5 * COIN as u64, b"purposf", &one(&k[0]));
        by_purpose.purpose = b"purpose".to_vec();
        let mut by_fee = pay(0, 5 * COIN as u64, b"purpose", &one(&k[0]));
        by_fee.fee += 1;
        for (what, p) in [
            ("seq", by_seq),
            ("amount", by_amount),
            ("pk", by_pk),
            ("tag_field", by_tag),
            ("purpose", by_purpose),
            ("fee", by_fee),
        ] {
            assert!(
                matches!(check(&p), Err(FoundationStoreError::Payment(E::BadSignature { index: 0 }))),
                "tampering with {what}: {:?}",
                check(&p)
            );
        }
        check(&pay(0, 5 * COIN as u64, b"purpose", &one(&k[0]))).expect("the untampered payment passes");
    }

    /// A recipient key that is not a canonical field element, and a zero amount, each have their own named refusal.
    #[test]
    fn foundation_payment_a_non_canonical_recipient_and_an_amount_under_the_floor_are_refused_by_name() {
        let k = keys(1);
        let _g = install(&k, 1);
        let s = started(ModelCheck::default());
        let check = |p: &FoundationPayment| s.foundation().unwrap().check_payments(1, balance(&s), std::slice::from_ref(p));
        let mut bad_pk = pay(0, 5 * COIN as u64, b"x", &one(&k[0]));
        bad_pk.pk = [0xff; 32];
        let digest = bad_pk.digest(&crate::chain_storage::chain_binding::test_genesis());
        bad_pk.signatures = vec![(0, k[0].sign(&digest).to_bytes())];
        assert!(matches!(check(&bad_pk), Err(FoundationStoreError::Payment(E::RecipientNotCanonical))));
        // Story 8.7d (D-206): the floor is `MIN_FOUNDATION_PAYMENT` (1 AGC). Zero and one base unit less are `BelowMinimum`; the floor itself passes.
        for (what, amount) in [("zero", 0u64), ("one base unit", 1), ("1 AGC less one base unit", COIN as u64 - 1)] {
            let under = pay(0, amount, b"x", &one(&k[0]));
            assert!(
                matches!(check(&under), Err(FoundationStoreError::Payment(E::BelowMinimum { amount: a, min })) if a == amount && min == COIN),
                "{what}: {:?}",
                check(&under)
            );
        }
        check(&pay(0, COIN as u64, b"x", &one(&k[0]))).expect("exactly MIN_FOUNDATION_PAYMENT is a payment");
    }

    /// m-of-n with non-contiguous indices (0 and 2 of 3) passes; a duplicate key cannot be in a set; a repeated index is refused.
    #[test]
    fn foundation_payment_two_of_three_with_non_contiguous_indices_passes_and_duplicates_are_impossible() {
        let k = keys(3);
        let _g = install(&k, 2);
        let s = started(ModelCheck::default());
        let check = |p: &FoundationPayment| s.foundation().unwrap().check_payments(1, balance(&s), std::slice::from_ref(p));
        check(&pay(0, 5 * COIN as u64, b"x", &[(0, &k[0]), (2, &k[2])])).expect("indices 0 and 2 of 3");
        check(&pay(0, 5 * COIN as u64, b"x", &[(1, &k[1]), (2, &k[2])])).expect("indices 1 and 2 of 3");
        assert!(matches!(
            check(&pay(0, 5 * COIN as u64, b"x", &[(2, &k[2])])),
            Err(FoundationStoreError::Payment(E::ThresholdNotMet { have: 1, need: 2 }))
        ));
        // One signer signing twice under two indices is not possible: the set refuses a repeated key at construction.
        let pk0 = k[0].verifying_key().to_bytes();
        assert!(matches!(
            FoundationSignerSet::new(vec![pk0, k[1].verifying_key().to_bytes(), pk0], 2),
            Err(FoundationStoreError::DuplicateSigner { first: 0, second: 2 })
        ));
        // And one index counted twice does not reach a threshold of two.
        assert!(matches!(
            check(&pay(0, 5 * COIN as u64, b"x", &[(0, &k[0]), (0, &k[0])])),
            Err(FoundationStoreError::Payment(E::SignerIndicesNotIncreasing { previous: 0, index: 0 }))
        ));
    }

    /// Two payments in one block: leaves in `seq` order, a running balance, both recorded; a rewind removes both and every row is
    /// exact; two consecutive payment blocks rewind in sequence.
    #[test]
    fn foundation_payment_two_blocks_apply_in_seq_order_and_rewind_exactly() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let genesis = fingerprint(&s);
        let b0 = balance(&s);
        let p0 = pay(0, 100 * COIN as u64, b"first purpose", &one(&k[0]));
        let p1 = pay(1, 200 * COIN as u64, b"second purpose", &one(&k[0]));
        // One a block (Story 17.16): the two together are refused by the count, and nothing is written.
        let empty = build(&mut s, Build::new(Vec::new(), 10));
        let err = s.apply_block_with_foundation_payments(&empty, &[p0.clone(), p1.clone()]).expect_err("two in one block");
        assert!(matches!(reason(&err), E::TooManyInBlock { count: 2, max: 1 }), "{err:?}");
        assert_eq!(fingerprint(&s), genesis);
        // A swapped order is refused (the sequence number), and nothing changes.
        let err = s.apply_block_with_foundation_payments(&empty, std::slice::from_ref(&p1)).expect_err("out of order");
        assert!(matches!(reason(&err), E::WrongSequence { expected: 0, got: 1 }), "{err:?}");
        assert_eq!(fingerprint(&s), genesis);

        // Two consecutive payment blocks, rewound one at a time.
        let b1 = build_fp(&mut s, std::slice::from_ref(&p0), 10);
        s.apply_block_with_foundation_payments(&b1, std::slice::from_ref(&p0)).unwrap();
        let after_one = fingerprint(&s);
        let b2 = build_fp(&mut s, std::slice::from_ref(&p1), 11);
        let applied = s.apply_block_with_foundation_payments(&b2, std::slice::from_ref(&p1)).unwrap();
        assert_eq!(applied.leaves_appended, 1);
        assert_eq!(s.foundation().unwrap().paid(), 2);
        assert_eq!(
            balance(&s),
            b0 - u128::from(p0.amount) - u128::from(p0.fee) - u128::from(p1.amount) - u128::from(p1.fee),
            "the running balance"
        );
        assert_eq!(s.foundation().unwrap().payment_record(0).unwrap().unwrap().purpose, p0.purpose);
        assert_eq!(s.foundation().unwrap().payment_record(1).unwrap().unwrap().purpose, p1.purpose);
        assert_eq!(s.foundation().unwrap().payment_record(1).unwrap().unwrap().fee, p1.fee);
        let after_two = fingerprint(&s);
        s.rewind_to(1).unwrap();
        assert_eq!(fingerprint(&s), after_one, "the second block's payment is gone, the first's stays");
        assert_eq!(s.foundation().unwrap().paid(), 1);
        assert!(s.foundation().unwrap().payment_record(0).unwrap().is_some());
        assert!(s.foundation().unwrap().payment_record(1).unwrap().is_none());
        s.apply_block_with_foundation_payments(&b2, std::slice::from_ref(&p1)).unwrap();
        assert_eq!(fingerprint(&s), after_two, "re-applying gives the same bytes");
        s.rewind_to(0).unwrap();
        assert_eq!(fingerprint(&s), genesis, "a rewind removes both payments: every row exact");
        assert!(s.foundation().unwrap().payment_record(0).unwrap().is_none());
        assert!(s.foundation().unwrap().payment_record(1).unwrap().is_none());
    }

    /// Weight: a payment's bytes are part of the block's weight everywhere weight is used: the cap, the width penalty, the record.
    /// Preview and apply agree.
    #[test]
    fn foundation_payment_its_bytes_count_toward_the_block_cap_the_penalty_and_the_record() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let p = pay(0, 5 * COIN as u64, &vec![b'w'; 200], &one(&k[0]));
        let cb = CoinbaseOutput::new(small(10), tag(10)).unwrap();
        let bare = s.preview_block(&cb, &[], 1_000).unwrap();
        let with = s.preview_block_with_foundation(&cb, &[], std::slice::from_ref(&p), 1_000).unwrap();
        assert_eq!(with.fee_weight, bare.fee_weight + p.wire_size() as u128, "preview weighs the payment");
        // Apply records the same weight.
        let block = build_fp(&mut s, std::slice::from_ref(&p), 10);
        let applied = s.apply_block_with_foundation_payments(&block, std::slice::from_ref(&p)).unwrap();
        assert_eq!(
            u128::from(s.record(1).unwrap().unwrap().block_bytes),
            block.fee_weight().unwrap() as u128,
            "the chain record holds the weight the cap and the penalty used (the payment is a term of the block's own fee weight: D-206)"
        );
        assert_eq!(applied.coinbase_amount + applied.width_penalty, phase1_math::block_reward(0) + u128::from(p.fee));

        // The width penalty reflects the extra bytes: a body just under the median owes no penalty; with the Foundation payment's bytes it
        // is above the median and owes one. (Story 17.18: the body is what is padded; a header is not weighed.)
        let median = s.widths().unwrap().effective_median().unwrap();
        let body_of = |root, ones: u64, twos: u64| AgcBlockBody {
            coinbase: Some(cb),
            payments: (0..ones).map(|i| payment(500 + i, root)).collect(),
            two_input_payments: (0..twos).map(|i| two_input(500 + i, root)).collect(),
            ..Default::default()
        };
        let mut body = body_of(root_now(&s), 26, 8);
        let under = s.preview_body(&body, 1_000).unwrap();
        assert!(under.fee_weight <= median && median < under.fee_weight + p.wire_size() as u128, "{}", under.fee_weight);
        assert_eq!(under.width_penalty, 0, "at or under the median, no penalty");
        let p1 = pay(1, 5 * COIN as u64, &vec![b'w'; 200], &one(&k[0])); // the state's next sequence number; the same weight
        body.foundation_payments = vec![p1.clone()];
        let over = s.preview_body(&body, 1_000).unwrap();
        assert_eq!(over.fee_weight, under.fee_weight + p1.wire_size() as u128);
        assert!(over.width_penalty > 0, "the payment's bytes put the block over the median: {over:?}");
        let reward = phase1_math::block_reward(s.record(1).unwrap().unwrap().generated_after);
        let fees = body.payments.iter().map(|p| u128::from(p.fee)).chain(body.two_input_payments.iter().map(|p| u128::from(p.fee))).sum::<u128>();
        assert_eq!(over.coinbase_amount, reward + fees + u128::from(p1.fee) - over.width_penalty);

        // A cap the bare body fits and the payment-bearing one does not: refused, by the cap, and nothing is written.
        let mut s = started(ModelCheck::default());
        let max = s.widths().unwrap().max_block_bytes().unwrap();
        let mut body = body_of(root_now(&s), 58, 11);
        let bare = s.preview_body(&body, 1_000).expect("the bare body is within the cap");
        assert!(bare.fee_weight <= max && max < bare.fee_weight + p.wire_size() as u128, "{}", bare.fee_weight);
        let before = fingerprint(&s);
        body.foundation_payments = vec![p.clone()];
        let err = s.preview_body(&body, 1_000).expect_err("the payment's bytes push it over the cap");
        assert!(matches!(err, AgcStateError::OverTheByteCap { .. }), "{err:?}");
        assert_eq!(fingerprint(&s), before);
    }

    /// The public re-addition audit replays the Foundation's payments from their records: a payment-bearing chain audits clean (and the
    /// replay WITHOUT payments would not agree with the recorded balance, so the payments are what makes it pass).
    #[test]
    fn foundation_payment_the_audit_replays_the_payments_on_a_payment_bearing_chain() {
        use super::super::audit::{audit_city_counters, re_add_foundation};
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let p0 = pay(0, 100 * COIN as u64, b"first", &one(&k[0]));
        let b1 = build_fp(&mut s, std::slice::from_ref(&p0), 10);
        s.apply_block_with_foundation_payments(&b1, std::slice::from_ref(&p0)).unwrap();
        let mut blocks = vec![b1];
        blocks.extend(extend(&mut s, 1, 20));
        let p1 = pay(1, 7 * COIN as u64, b"second", &one(&k[0]));
        let b3 = build_fp(&mut s, std::slice::from_ref(&p1), 30);
        s.apply_block_with_foundation_payments(&b3, std::slice::from_ref(&p1)).unwrap();
        blocks.push(b3);
        audit_city_counters(&s, blocks.iter()).expect("a chain with payments audits clean");
        let (_, without) = re_add_foundation(3, s.blocks_per_epoch()).unwrap();
        assert_ne!(Some(without), s.foundation().unwrap().balance(), "the payments are what the audit had to add");
    }

    /// The gate `plan_block` applies (`judge_foundation_payments`, the one statement of it) at a REAL boundary height, without the
    /// 21,600 blocks: at a year boundary a payment may spend the mint of the same block (more than the account held before it), and
    /// one unit over the post-boundary balance is refused; at a mid-year boundary the gate judges against the DECAYED balance, so a
    /// payment the pre-boundary balance would have covered is refused. A regression to the pre-boundary balance fails both.
    #[test]
    fn foundation_payment_the_plan_gate_judges_a_boundary_block_against_the_post_boundary_balance() {
        use super::boundary_rig::Rig;
        let k = keys(1);
        let _g = install(&k, 1);
        let probe_fee = u128::from(pay(0, COIN as u64, b"x", &one(&k[0])).fee);

        let mut r = Rig::new();
        r.advance_to(12 * EPOCH - 1);
        let pre = r.foundation.balance().unwrap();
        let post = r.foundation.balance_after_boundary(12 * EPOCH).unwrap();
        assert!(post > pre + 1_000 * COIN, "the year's mint is in the post-boundary balance");
        let all = pay_until(0, u64::try_from(post - probe_fee).unwrap(), b"x", &one(&k[0]), 12 * EPOCH + 5_000);
        assert_eq!(judge_foundation_payments(&r.foundation, 12 * EPOCH, std::slice::from_ref(&all)).unwrap(), u128::from(all.fee));
        let over = pay_until(0, all.amount + 1, b"x", &one(&k[0]), 12 * EPOCH + 5_000);
        assert!(matches!(
            judge_foundation_payments(&r.foundation, 12 * EPOCH, &[over]),
            Err(FoundationStoreError::Payment(E::ExceedsBalance { .. }))
        ));
        // At a height that is not a boundary, the same payment is judged against the balance as it stands.
        assert!(matches!(
            judge_foundation_payments(&r.foundation, 12 * EPOCH - 1, std::slice::from_ref(&all)),
            Err(FoundationStoreError::Payment(E::ExceedsBalance { .. }))
        ));
        assert_eq!(judge_foundation_payments(&r.foundation, 12 * EPOCH, &[]).unwrap(), 0, "no payments, no fee, no check");

        let mut r = Rig::new();
        r.advance_to(EPOCH - 1);
        let pre = r.foundation.balance().unwrap();
        let post = r.foundation.balance_after_boundary(EPOCH).unwrap();
        assert!(post < pre, "the boundary decays the balance");
        let covered_before_only = pay_until(0, u64::try_from(pre - probe_fee).unwrap(), b"x", &one(&k[0]), EPOCH + 5_000);
        assert!(matches!(
            judge_foundation_payments(&r.foundation, EPOCH, &[covered_before_only]),
            Err(FoundationStoreError::Payment(E::ExceedsBalance { .. }))
        ));
        // And the gate's view of the boundary is the boundary's: settling it for real leaves exactly that balance.
        let h = r.tip + 1;
        r.cities.begin_block(h).unwrap();
        stage_foundation_block(&mut r.foundation, &mut r.cities, h, &[]).unwrap();
        r.cities.commit_block().unwrap();
        r.staged.commit().unwrap();
        assert_eq!(r.foundation.balance(), Some(post));
    }

    /// `pay`, but with the given `expiry_height`, signed over it (Story 12.9).
    fn pay_expiring(expiry_height: u64, k: &TestKey) -> FoundationPayment {
        let mut p = pay(0, COIN as u64, b"x", &one(k));
        p.expiry_height = expiry_height;
        let digest = p.digest(&crate::chain_storage::chain_binding::test_genesis());
        p.signatures = vec![(0, k.sign(&digest).to_bytes())];
        p
    }

    /// Story 12.9: the plan gate accepts a payment at `expiry_height - 1` and refuses it at `expiry_height` by name, and the refusal is a
    /// verdict on the block that carries it (not this machine's fault).
    #[test]
    fn story_12_9_the_plan_gate_refuses_a_payment_at_its_expiry_height_as_a_verdict_on_the_block() {
        use super::boundary_rig::Rig;
        let k = keys(1);
        let _g = install(&k, 1);
        let mut r = Rig::new();
        r.advance_to(12 * EPOCH - 1);
        let expiry = 12 * EPOCH + 1;
        let p = pay_expiring(expiry, &k[0]);
        assert_eq!(judge_foundation_payments(&r.foundation, expiry - 1, std::slice::from_ref(&p)).unwrap(), u128::from(p.fee));
        let err = judge_foundation_payments(&r.foundation, expiry, std::slice::from_ref(&p)).expect_err("at its expiry");
        assert!(matches!(&err, FoundationStoreError::Payment(E::Expired { expiry_height, height }) if *expiry_height == expiry && *height == expiry), "{err:?}");
        assert!(err.is_a_verdict_on_a_block());
    }

    /// Story 12.9: the mempool lane's `check_foundation_chain` judges at `tip.height + 1`: accepted while that is below the expiry,
    /// refused `Expired` once it is at or past it.
    #[test]
    fn story_12_9_the_lane_check_judges_at_the_next_block_height() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        build(&mut s, Build::new(Vec::new(), 10));
        let next = s.require_tip().unwrap().height + 1;
        s.check_foundation_chain(&[pay_expiring(next + 1, &k[0])]).expect("the next block is below the expiry");
        for expiry in [next, next - 1] {
            let err = s.check_foundation_chain(&[pay_expiring(expiry, &k[0])]).expect_err("at or past the expiry");
            assert!(
                matches!(&err, AgcStateError::Foundation(FoundationStoreError::Payment(E::Expired { expiry_height, height })) if *expiry_height == expiry && *height == next),
                "{err:?}"
            );
        }
    }

    /// The audit's own refusals: a missing payment record, and a record past the `paid` counter, are each `NotTheChain` by name,
    /// never a silent skip. Reached by editing the Foundation table on disk between two opens of the state.
    #[test]
    fn foundation_payment_the_audit_refuses_a_missing_or_a_stray_payment_record() {
        use super::super::audit::{audit_city_counters, AuditError};
        use crate::chain_storage::kv::{open_chain_state_env, KvStore};
        let k = keys(1);
        let _g = install(&k, 1);
        let dir = tempfile::tempdir().unwrap();
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        let p = pay(0, 100 * COIN as u64, b"first", &one(&k[0]));
        let b1 = build_fp(&mut s, std::slice::from_ref(&p), 10);
        s.apply_block_with_foundation_payments(&b1, std::slice::from_ref(&p)).unwrap();
        let blocks = vec![b1];
        audit_city_counters(&s, blocks.iter()).expect("the untouched chain audits clean");
        drop(s);
        let record = |seq: u64| {
            let mut key = vec![0x30u8];
            key.extend_from_slice(&seq.to_be_bytes());
            key
        };
        let edit = |f: &dyn Fn(&mut crate::chain_storage::kv::LmdbKvStore)| {
            let env = open_chain_state_env(dir.path(), LMDBConfig::default()).unwrap();
            let mut t = env.table(AgcTable::Foundation).clone();
            f(&mut t);
        };
        let row = std::cell::RefCell::new(None);
        // A stray record past the counter.
        edit(&|t| {
            *row.borrow_mut() = t.get(&record(0)).unwrap();
            t.put(&record(1), row.borrow().as_ref().unwrap()).unwrap();
        });
        let s = reopen(dir.path());
        let err = audit_city_counters(&s, blocks.iter()).expect_err("a stray record");
        assert!(matches!(&err, AuditError::NotTheChain(m) if m.contains("record of payment number 1")), "{err:?}");
        drop(s);
        // A missing record.
        edit(&|t| {
            t.delete(&record(1)).unwrap();
            t.delete(&record(0)).unwrap();
        });
        let s = reopen(dir.path());
        let err = audit_city_counters(&s, blocks.iter()).expect_err("a missing record");
        assert!(matches!(&err, AuditError::NotTheChain(m) if m.contains("no record of its payment number 0")), "{err:?}");
    }

    /// The replay across an epoch boundary: a payment at the boundary block (after the settle), then the next boundary's decay and
    /// spill act on the REDUCED balance. The audit's replay equals the engine, balance and all 28,414 counters.
    #[test]
    fn foundation_payment_the_audit_replay_across_a_boundary_matches_the_engine() {
        use super::boundary_rig::Rig;
        let k = keys(1);
        let _g = install(&k, 1);
        let mut r = Rig::new();
        r.advance_to(EPOCH - 1);
        let post = r.foundation.balance_after_boundary(EPOCH).unwrap();
        let p = pay_until(0, u64::try_from(post / 2).unwrap(), b"x", &one(&k[0]), EPOCH + 5_000);
        let h = r.tip + 1;
        r.cities.begin_block(h).unwrap();
        stage_foundation_block(&mut r.foundation, &mut r.cities, h, std::slice::from_ref(&p)).unwrap();
        r.cities.commit_block().unwrap();
        r.staged.commit().unwrap();
        r.tip += 1;
        r.advance_to(2 * EPOCH + 5);
        let debit = u128::from(p.amount) + u128::from(p.fee);
        let (sums, balance) = super::super::audit::re_add_foundation_with_payments(2 * EPOCH + 5, EPOCH, &[(EPOCH, debit)]).unwrap();
        assert_eq!(r.foundation.balance(), Some(balance));
        for city in 0..28_414u32 {
            assert_eq!(r.counter(city), sums.get(&city).copied().unwrap_or(0), "city {city}");
        }
        let (_, no_payments) = super::super::audit::re_add_foundation(2 * EPOCH + 5, EPOCH).unwrap();
        assert_ne!(no_payments, balance);
        // A payment above the tip or one that overdraws is refused by the replay.
        assert!(super::super::audit::re_add_foundation_with_payments(10, EPOCH, &[(11, 1)]).is_err());
        assert!(super::super::audit::re_add_foundation_with_payments(10, EPOCH, &[(1, u128::MAX)]).is_err());
    }

    /// Through the REAL rewind path (`rewind_one_block_checked`, which calls `FoundationAccount::undo_block`, the same function the
    /// rig test calls): a block that is a boundary AND paid. Localnet's epoch is 10 blocks (Story 8.7a), so it runs in the default suite.
    #[test]
    fn foundation_payment_a_rewind_over_a_real_boundary_block_that_paid_restores_every_row() {
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        let epoch = s.blocks_per_epoch();
        extend(&mut s, epoch - 1, 10);
        let pre = fingerprint(&s);
        let pre_rows = s.snapshot().unwrap();
        let post_boundary = s.foundation().unwrap().balance_after_boundary(epoch).unwrap();
        let p = pay(0, u64::try_from(post_boundary / 3).unwrap(), b"boundary payment", &one(&k[0]));
        let block = build_fp(&mut s, std::slice::from_ref(&p), 900_000);
        s.apply_block_with_foundation_payments(&block, std::slice::from_ref(&p)).expect("a boundary block that pays");
        assert_eq!(s.tip_height().unwrap(), Some(epoch));
        assert_eq!(balance(&s), post_boundary - u128::from(p.amount) - u128::from(p.fee), "boundary first, then the payment");
        s.rewind_to(epoch - 1).unwrap();
        // Every table but the root window: it evicts the roots that left its retention (D-55, DW-113) and cannot take them back, which
        // is the window's own documented behaviour at this depth and has nothing to do with the Foundation.
        let not_roots = |rows: Vec<(AgcTable, Vec<u8>, Vec<u8>)>| -> Vec<_> {
            rows.into_iter().filter(|(t, ..)| *t != AgcTable::Roots).collect()
        };
        assert_same_rows(&not_roots(s.snapshot().unwrap()), &not_roots(pre_rows), "the rewind over a boundary block that paid");
        assert_eq!(s.foundation().unwrap().paid(), 0);
        assert_eq!(s.notes().unwrap().next_index(), pre.notes.1);
        assert_eq!(s.note_root().unwrap(), pre.notes.2);
        assert_eq!(s.foundation().unwrap().tip_height(), Some(0));
    }

    /// The bound is the one `mechanisms.md` §2 defines (the single definition site); the code only quotes it.
    #[test]
    fn foundation_payment_the_purpose_bound_is_the_one_mechanisms_md_defines() {
        let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/mechanisms.md")).unwrap();
        let row = doc
            .lines()
            .find(|l| l.contains("FOUNDATION_PURPOSE_MAX_BYTES") && l.trim_start().starts_with('|'))
            .expect("§2 defines FOUNDATION_PURPOSE_MAX_BYTES in a table row");
        let value_cell = row.split('|').nth(2).expect("the value cell").trim();
        let digits: String = value_cell.trim_start_matches('*').chars().take_while(char::is_ascii_digit).collect();
        assert_eq!(digits.parse::<usize>().expect("a number leads the value cell"), FOUNDATION_PURPOSE_MAX_BYTES, "{row}");
        // The I-2 obligation is written where a director reads it (met by the text existing, D-81 §4): §6.6, `economy.md`'s
        // Mechanism 4 bullet and the purpose field's definition (design note 9's three places).
        assert!(doc.contains("names the WORK, never a person"), "§6.6 must state the I-2 obligation");
        let economy = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/economy.md")).unwrap();
        assert!(economy.contains("purpose names the WORK, never a person"), "economy.md must state the I-2 obligation");
        let field = include_str!("../foundation.rs");
        assert!(field.contains("THE PURPOSE DESCRIBES THE WORK, NEVER THE PERSON"), "the field's definition must state it");
    }

    /// A block that carries ordinary payments AND a Foundation payment: the Foundation's note comes AFTER the block's own payment
    /// leaves (§6.6 item 7), it is the note the spec's formula gives, recomputed here from the formula and not from
    /// `derive_foundation_note`, and the coinbase takes both kinds of fee.
    #[test]
    fn foundation_payment_in_a_block_with_ordinary_payments_comes_last_and_is_the_specified_note() {
        use crate::chain_storage::poseidon2::{from_u64, tag as ptag, TAG_FOUNDATION_NOTE_ASCII, TAG_NOTE_ASCII};
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        extend(&mut s, 2, 10);
        let root = root_now(&s);
        let tx = payment(1, root);
        let fp = pay(0, 7 * COIN as u64, b"Accra meetup venue", &one(&k[0]));
        let cb = CoinbaseOutput::new(small(40), tag(40)).expect("canonical pk");
        let plain = s.preview_block(&cb, std::slice::from_ref(&tx), 1_000).expect("the plain preview");
        let mixed = s
            .preview_block_with_foundation(&cb, std::slice::from_ref(&tx), std::slice::from_ref(&fp), 1_000)
            .expect("the mixed preview");
        let mut header = header_for(&s, mixed.note_root, mixed.body_root);
        mine(&mut header, false);
        let block = AgcBlock { header, body: AgcBlockBody { coinbase: Some(cb), payments: vec![tx.clone()], ..Default::default() } };
        let leaves0 = s.notes().unwrap().next_index();
        let applied = s.apply_block_with_foundation_payments(&block, std::slice::from_ref(&fp)).expect("a valid mixed block");
        let next = s.notes().unwrap().next_index();
        assert_eq!(next, leaves0 + applied.leaves_appended as u64);
        let h = block.header.height;
        let r = s.hasher.sponge(&[ptag(TAG_FOUNDATION_NOTE_ASCII), from_u64(fp.seq)]).unwrap();
        let stamp = h / EPOCH;
        let specified = s.hasher.sponge(&[ptag(TAG_NOTE_ASCII), fp.pk, from_u64(fp.amount), r, from_u64(stamp)]).unwrap();
        let at = |i: u64| s.notes().unwrap().commitment(i).unwrap().expect("a leaf");
        // The block's own payment leaves, then the Foundation's.
        assert_eq!((at(next - 3), at(next - 2)), (tx.out0, tx.out1));
        assert_eq!(at(next - 1), specified, "the note H(TAG_NOTE, pk, amount, H(foundation-note, seq), epoch)");
        assert_eq!(s.notes().unwrap().tag_field(next - 1).unwrap(), Some(fp.tag_field));
        // Both fees reach the miner: the mixed block's coinbase is the plain one's plus exactly the Foundation fee.
        assert_eq!(
            (applied.coinbase_amount, applied.width_penalty),
            (mixed.coinbase_amount, mixed.width_penalty),
            "apply derives what the preview did"
        );
        assert_eq!(
            applied.coinbase_amount + applied.width_penalty,
            plain.coinbase_amount + plain.width_penalty + u128::from(fp.fee)
        );
    }

    /// Story 8.7a: on localnet (a 10-block epoch) a coinbase note and a Foundation note derived at height >= 10 carry stamp 1, asserted
    /// against LITERALS (not read back from the state, and not computed with the model's mainnet constant, which would give 0).
    #[test]
    fn foundation_payment_epoch_stamps_follow_the_networks_epoch_length() {
        use crate::chain_storage::poseidon2::{from_u64, tag as ptag, TAG_FOUNDATION_NOTE_ASCII, TAG_NOTE_ASCII};
        let k = keys(1);
        let _g = install(&k, 1);
        let mut s = started(ModelCheck::default());
        assert_eq!(s.blocks_per_epoch(), 10, "localnet");
        extend(&mut s, 11, 10); // heights 1..=11
        // Coinbase: block 9's note (matures at 11) is in epoch 0, block 10's (matures at 12) is in epoch 1.
        assert_eq!(s.matured_coinbase(11).unwrap().expect("block 9's note").stamp(), 0);
        assert_eq!(s.matured_coinbase(12).unwrap().expect("block 10's note").stamp(), 1);
        // Foundation: a payment in the block at height 12.
        let fp = pay(0, 7 * COIN as u64, b"stamp check", &one(&k[0]));
        let block = build_fp(&mut s, std::slice::from_ref(&fp), 900_000);
        assert_eq!(block.header.height, 12);
        let applied = s.apply_block_with_foundation_payments(&block, std::slice::from_ref(&fp)).expect("a valid block");
        let next = s.notes().unwrap().next_index();
        assert!(applied.leaves_appended >= 1);
        let r = s.hasher.sponge(&[ptag(TAG_FOUNDATION_NOTE_ASCII), from_u64(fp.seq)]).unwrap();
        let stamp_1 = s.hasher.sponge(&[ptag(TAG_NOTE_ASCII), fp.pk, from_u64(fp.amount), r, from_u64(1)]).unwrap();
        assert_eq!(s.notes().unwrap().commitment(next - 1).unwrap(), Some(stamp_1), "the Foundation note at height 12 has stamp 1");
    }

    /// Story 8.7a: the public audit replays the Foundation's boundaries at the NETWORK's epoch length. A localnet chain past its
    /// first boundary (10) audits clean, and the replay at mainnet's length (which skips boundary 10's decay and 300 credits) is a
    /// different answer, so an audit dividing by the wrong number would report an honest chain as wrong.
    #[test]
    fn foundation_payment_the_audit_replays_the_networks_epoch_boundaries() {
        use super::super::audit::{audit_city_counters, re_add_foundation};
        let mut s = started(ModelCheck::default());
        let blocks = extend(&mut s, 12, 10);
        assert_eq!(s.foundation().unwrap().tip_height(), Some(10), "boundary 10 was settled by the real apply");
        audit_city_counters(&s, blocks.iter()).expect("a localnet chain past its first boundary audits clean");
        let (spill_short, balance_short) = re_add_foundation(12, s.blocks_per_epoch()).unwrap();
        let (spill_long, balance_long) = re_add_foundation(12, phase1_math::BLOCKS_PER_EPOCH).unwrap();
        assert_eq!(Some(balance_short), s.foundation().unwrap().balance());
        assert_ne!(balance_short, balance_long, "boundary 10 decayed the balance");
        assert_ne!(spill_short, spill_long, "boundary 10 credited 300 cities");
    }

    /// The audit refuses payment records whose heights run backwards (a record the node wrote at the wrong height).
    #[test]
    fn foundation_payment_the_audit_refuses_records_out_of_height_order() {
        use super::super::audit::{audit_city_counters, AuditError};
        use crate::chain_storage::kv::{open_chain_state_env, KvStore};
        let k = keys(1);
        let _g = install(&k, 1);
        let dir = tempfile::tempdir().unwrap();
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        let p0 = pay(0, 100 * COIN as u64, b"first", &one(&k[0]));
        let b1 = build_fp(&mut s, std::slice::from_ref(&p0), 10);
        s.apply_block_with_foundation_payments(&b1, std::slice::from_ref(&p0)).unwrap();
        let p1 = pay(1, 100 * COIN as u64, b"second", &one(&k[0]));
        let b2 = build_fp(&mut s, std::slice::from_ref(&p1), 11);
        s.apply_block_with_foundation_payments(&b2, std::slice::from_ref(&p1)).unwrap();
        let blocks = vec![b1, b2];
        audit_city_counters(&s, blocks.iter()).expect("the untouched chain audits clean");
        drop(s);
        let record = |seq: u64| {
            let mut key = vec![0x30u8];
            key.extend_from_slice(&seq.to_be_bytes());
            key
        };
        {
            let env = open_chain_state_env(dir.path(), LMDBConfig::default()).unwrap();
            let mut t = env.table(AgcTable::Foundation).clone();
            let r0 = t.get(&record(0)).unwrap().unwrap();
            let r1 = t.get(&record(1)).unwrap().unwrap();
            t.put(&record(0), &r1).unwrap();
            t.put(&record(1), &r0).unwrap();
        }
        let s = reopen(dir.path());
        let err = audit_city_counters(&s, blocks.iter()).expect_err("records out of height order");
        assert!(matches!(&err, AuditError::NotTheChain(m) if m.contains("not in height order")), "{err:?}");
    }
}

// ---- DW-115 (Story 2.6i): the two difficulty-window implementations, compared -----------------------------------------

/// **The differential test.** The legacy walk (`target_difficulty_for_next_block`, over an in-memory `ChainHeaderSource`)
/// and `AgcChainState::target_for` are fed the SAME `(timestamp, target)` pairs and compared at EVERY height of a chain
/// longer than `difficulty_block_window + 1`, so the window's capacity boundary is crossed. Both the target and the
/// adjusted target are compared (`AdjustedTarget`), plus the window's length.
///
/// ⛔ A mismatch here is a chain split, not a test to adjust: which side is right is a consensus question (Story 2.6i halt
/// clause). Never change either side to make them agree; escalate.
#[test]
fn agc_state_target_for_equals_the_legacy_difficulty_walk_at_every_height() {
    use std::collections::HashMap;

    use tari_common_types::types::{FixedHash, HashOutput};
    use tari_node_components::blocks::{BlockHeader, BlockHeaderAccumulatedData, ChainHeader};

    use crate::chain_storage::legacy_difficulty_walk::{target_difficulty_for_next_block, ChainHeaderSource};
    use crate::chain_storage::ChainStorageError;

    struct MemoryChain(HashMap<HashOutput, ChainHeader>);
    impl ChainHeaderSource for MemoryChain {
        fn fetch_chain_header(&self, hash: &HashOutput) -> Result<ChainHeader, ChainStorageError> {
            self.0
                .get(hash)
                .cloned()
                .ok_or_else(|| ChainStorageError::UnexpectedResult(format!("no header for {hash}")))
        }
    }

    let rules = rules_unclamped();
    let capacity = rules.consensus_constants(1).difficulty_block_window() as usize + 1;
    // Well past the capacity: heights below it (a short window), the boundary and heights above it are all compared.
    let n = (capacity + 40) as u64;
    let samples = synthetic(n);
    // The precondition both sides rest on: the stored adjusted target IS the base (backoff off, D-53 §4 / DW-115 (2)).
    let samples: Vec<(u64, u64, u64)> = samples.into_iter().map(|(t, target, _)| (t, target, target)).collect();
    let s = seeded_state(rules.clone(), &samples);

    // The legacy chain: height 0 is the AGC state's own genesis record, then the same samples at heights 1..=n.
    let genesis = s.require_record(0).unwrap();
    let mut triples = vec![(genesis.timestamp, genesis.target_difficulty)];
    triples.extend(samples.iter().map(|(t, target, _)| (*t, *target)));
    let mut headers = HashMap::new();
    let mut hashes = Vec::new();
    let mut prev_hash = FixedHash::zero();
    for (height, (timestamp, target)) in triples.iter().enumerate() {
        let mut header = BlockHeader::new(0);
        header.pow = ProofOfWork::new(ALGO);
        header.timestamp = EpochTime::from(*timestamp);
        header.height = height as u64;
        header.prev_hash = prev_hash;
        let hash = header.hash();
        let mut accum = BlockHeaderAccumulatedData::genesis(hash, Default::default());
        accum.target_difficulty = Difficulty::from_u64(*target).unwrap();
        headers.insert(hash, ChainHeader::try_construct(header, accum).unwrap());
        hashes.push(hash);
        prev_hash = hash;
    }
    let legacy = MemoryChain(headers);

    for h in 0..=n {
        let hash = hashes[h as usize];
        let window = target_difficulty_for_next_block(&legacy, &rules, ALGO, &hash).unwrap();
        let c = rules.consensus_constants(h + 1);
        let want = window.calculate_pair(c.min_pow_difficulty(ALGO), c.max_pow_difficulty(ALGO));
        let got = s.target_for(h, h, &[]).unwrap();
        assert_eq!(got, want, "AGC and the legacy walk disagree on the target for height {}: A CHAIN SPLIT, escalate", h + 1);
        assert_eq!(window.len(), ((h as usize) + 1).min(capacity), "the legacy window's length at tip {h}");
    }
    assert!(n as usize > capacity, "the chain crosses the window capacity boundary");
}

// Story 13.2 (D-217 section 4, D-223): a bb error is the proof's fault once the canary has passed; the block path's own respawn reserve.

// Story 13.8 (D-222, Q-C39): byte 0's unreachable range is reserved and refused first; I-11 and I-12 pinned.
mod story_13_8;

// Story 16.12 (category 13): storage survives real faults; DW-123 guard; typed disk-full and corrupt refusals on a real filesystem.
mod story_16_12;
// Story 14.8a: the two-input payment's own list (one nullifier set, both tuples, one order).
mod story_14_8a;
// Story 14.12: each proof checked once, a block's proofs in parallel.
mod story_14_12;
// Story 14.9 (D-811): a committed real payment through the real verifier: submit, mine, apply, double spend, reorg away and back.
mod story_14_9;
mod story_18_21;
// Story 16.22 (D-805 section 6): a conflict with a pooled payment is held beside the pool and relayed once.
mod story_16_22;
// Story 16.37 (D-823, DW-874, DW-1024): a payment proved on one network offered to every other, at admission and in a block.
mod story_16_37;
// Story 17.17 (DR-15): the template's header margin and its refusal before building.
mod story_17_17;
// Story 17.18 (D-829 A4, DR-3): the header leaves the fee weight.
mod story_17_18;
// Story 24.7a P7b (DW-2111, D-909): the submission path's order, the conflict comparison's flag and trailer, the relay and pool bounds for both sizes.
mod story_24_7a;
// Story 24.3 (D-845): D-222's replacement hook against a proof of the measured migration size: which limit passes and which refuses.
mod story_24_3;
// Story 17.25 (D-828, DR-2): the launch-instant rules and the readers of a genesis stamp ahead of the clock.
mod story_17_25;
// Story 17.21 (D-828, EA-11): a test-only seventh list activates at a height on LocalNet (the whole file is behind `test-list7`).
#[cfg(feature = "test-list7")]
mod story_17_21;
// Story 19.4 (D-834, F6): how many RandomX caches a chain's keys make a syncing node build, and what they cost.
mod story_19_4;
// Story 19.4c (D-905): a heavier branch whose keys change in each block is adopted in one sync, and a key cycle is measured.
mod story_19_4c;
// Story 19.3 (D-857 (a) and (d), D-911): the 1.010 rise cap through the state's readers: the legacy walk, a reorg, two stamps, header sync,
// a pruned node and a restart.
mod story_19_3;
// Story 19.2c (D-905 question 4, D-912): a Monero version number nobody has confirmed refuses no block; where an entry names one, the refusal
// costs no seed token, no VM, no ban and no bad-block entry.
mod story_19_2c;
// Story 19.9 (D-834, D-912; DW-2292): replays and Monero's version-raise day end to end: a version-17 header judged by its work alone at
// MainNet's constants, an unknown coinbase output tag refused without a ban, a TestNet-mined block refused by a MainNet state, one unit of
// work under two RandomX keys, and the unknown-version warning taken only after the work check.
mod story_19_9;
