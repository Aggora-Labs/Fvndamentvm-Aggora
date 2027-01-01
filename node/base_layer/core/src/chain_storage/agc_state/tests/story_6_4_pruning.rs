// Copyright 2026. The AggoraCoin Project
//
// Story 6.4 (D-224): **pruned mode: the proofs below the rewind floor are dropped, and the floor is the only line.**
//
// The module is named `story_6_4_pruning` so `cargo test --release -p tari_core --lib prun` finds every test of the story, including those
// whose own names the spec fixes (`wallet_scan_below_floor_returns_ciphertexts`, `retention_ignores_pending_forks`).
//
// Two kinds of node drive these:
// - a STATE over the test double `ModelCheck`, beside an in-memory or on-disk `KeptBlockStore` and a `Pruner` (`Rig`): exactly the pieces the
//   host assembles, without a `bb` and without a proof per payment. The payments are shaped like real ones (the real 6,528 B proof length, the
//   real ciphertext lengths), so the bytes pruned are the bytes a real node prunes;
// - a REAL `ChainModelHost` over LMDB (empty blocks: the host's validator is the real one) for what is served to a peer.
use std::{sync::OnceLock, time::Duration};

use async_trait::async_trait;
use tari_comms::protocol::rpc::{mock::RpcRequestMock, RpcStatusCode};

use super::*;
use crate::{
    base_node::sync::agc_sync::{
        decode_work,
        AgcSyncError,
        AgcSyncPeer,
        AgcSyncRpcService,
        AgcSyncService,
        AgcSynchronizer,
        AgcTipClaim,
    },
    blocks::agc_block::pruned::{is_pruned_record, prune_block_bytes, PrunedBlock, PRUNED_HEADER_BYTES, PRUNED_PAYMENT_BYTES},
    chain_storage::{
        agc_block_store::{Kept, KeptBlockStore},
        agc_selector::{
            prune_kept_blocks,
            read_ciphertexts,
            read_encrypted_outputs,
            recover_kept_blocks,
            ChainModelHost,
            HostOptions,
            Pruner,
        },
        chain_model_driver::ChainModelDriver,
    },
    proto,
    proto::base_node::{AgcChainPoint, AgcFindChainSplitRequest, AgcSyncBlocksRequest, AgcSyncHeadersRequest},
    test_helpers::create_peer_manager,
    validation::payment::PAIR_STATEMENT_LEN,
};

/// The tip every state test reaches: 80 above the first tip at which the root window evicts (`ROOT_RETENTION`), so the floor is
/// `TIP - MAX_REWIND_DEPTH` = `ROOT_WINDOW_LEN + 80` (180 at the old 100-block window and 720 depth; 280 at Story 1.25's 200 and 1,440).
/// DERIVED, so a change of the window or of the depth moves the tip with it and the floor never falls back to 0 under these tests.
pub(super) const TIP: u64 = ROOT_RETENTION + 80;
pub(super) const FLOOR_AT_TIP: u64 = TIP - MAX_REWIND_DEPTH;
/// The tip of the host tests that feed a shorter chain: 10 above the first eviction, so the floor is `ROOT_WINDOW_LEN + 10` (110 at the old constants).
const SHORT_TIP: u64 = ROOT_RETENTION + 10;
const FLOOR_AT_SHORT_TIP: u64 = SHORT_TIP - MAX_REWIND_DEPTH;

pub(super) fn rules_pr() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

pub(super) fn fresh_state(check: ModelCheck) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules_pr(), Box::new(MemAtomicStore::new()), check, randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// `TIP` blocks, a payment-bearing block (two payments, so four outputs) at every height divisible by 20.
pub(super) fn payment_chain() -> &'static Vec<AgcBlock> {
    static CHAIN: OnceLock<Vec<AgcBlock>> = OnceLock::new();
    CHAIN.get_or_init(|| {
        let mut s = fresh_state(ModelCheck::default());
        (1..=TIP)
            .map(|h| {
                let payments = if h % 20 == 0 {
                    let root = root_now(&s);
                    (0..2).map(|i| payment(h * 10 + i, root)).collect()
                } else {
                    Vec::new()
                };
                let b = build(&mut s, Build::new(payments, 10 + h));
                s.apply_block(&b).expect("a valid block");
                b
            })
            .collect()
    })
}

/// `TIP` coinbase-only blocks, for the real host (whose validator is the real one).
pub(super) fn empty_chain() -> &'static Vec<Vec<u8>> {
    static CHAIN: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    CHAIN.get_or_init(|| {
        let mut s = fresh_state(ModelCheck::default());
        extend(&mut s, TIP, 10).iter().map(|b| b.to_bytes().unwrap()).collect()
    })
}

/// The pieces the host assembles around a state: its kept blocks, and its pruner. `prune` is the operator's opt-in.
pub(super) struct Rig {
    pub(super) s: AgcChainState<ModelCheck>,
    pub(super) store: KeptBlockStore,
    pub(super) pruner: Pruner,
}

impl Rig {
    pub(super) fn new(prune: bool) -> Self {
        Self::over(fresh_state(ModelCheck::default()), KeptBlockStore::in_memory(), prune)
    }

    pub(super) fn over(mut s: AgcChainState<ModelCheck>, store: KeptBlockStore, prune: bool) -> Self {
        s.set_prune_journals(prune);
        Rig { s, store, pruner: Pruner::new(prune) }
    }

    /// What the host does for one block: the engine commits it, the bytes are kept, the pruner runs.
    pub(super) fn apply(&mut self, b: &AgcBlock) {
        self.s.apply_block(b).expect("a valid block");
        self.store.put(b.header.height, &b.to_bytes().unwrap()).unwrap();
        prune_kept_blocks(&mut self.store, &self.s, &mut self.pruner);
    }

    /// Applies the fixture's blocks from the state's tip up to `upto`.
    pub(super) fn replay(&mut self, upto: u64) {
        let from = self.s.tip_height().unwrap().unwrap();
        for b in payment_chain().iter().skip(from as usize).take(upto.saturating_sub(from) as usize) {
            self.apply(b);
        }
    }

    pub(super) fn kept(&self, h: u64) -> Kept {
        self.store.get_kept(h).unwrap()
    }

    pub(super) fn floor(&self) -> u64 {
        self.s.rewind_floor()
    }

    /// The heights of the journal rows of one table: every row whose key is 8 bytes (a height; the table's meta keys are 1 byte).
    fn journal_heights(&self, table: AgcTable) -> Vec<u64> {
        self.s
            .snapshot()
            .unwrap()
            .into_iter()
            .filter(|(t, k, _)| *t == table && k.len() == 8)
            .map(|(_, k, _)| u64::from_be_bytes(k.try_into().unwrap()))
            .collect()
    }
}

// ---- the prune line --------------------------------------------------------------------------------------------------------

/// **The line is `rewind_floor()`, at every height, and nothing is ever pruned at or above it.** Checked after EVERY block of a chain that
/// crosses the floor: whatever is pruned is below it, whatever is at or above it is whole, and the block just below it is already pruned.
#[test]
fn prune_line_never_above_rewind_floor() {
    let mut r = Rig::new(true);
    for (i, b) in payment_chain().iter().enumerate() {
        r.apply(b);
        let (tip, floor) = (i as u64 + 1, r.floor());
        // The one definition: the tip minus the deepest rewind, once the root window has started to evict.
        let expect = if tip >= ROOT_RETENTION { tip - MAX_REWIND_DEPTH } else { 0 };
        assert_eq!(floor, expect, "tip {tip}: the floor is the root window's, not a second constant");
        for h in 1..=tip {
            let kept = r.kept(h);
            if h >= floor {
                assert!(matches!(kept, Kept::Full(_)), "tip {tip}: height {h} is at or above the floor {floor} and must be whole");
            } else {
                assert!(matches!(kept, Kept::Pruned(_)), "tip {tip}: height {h} is below the floor {floor} and must be pruned");
            }
        }
    }
}

/// The prune code names no second constant: it reads `rewind_floor()` and nothing else decides a line (the grep a reviewer would run).
#[test]
fn prune_line_has_no_second_constant_in_the_prune_code() {
    let host = include_str!("../../agc_selector.rs");
    let from = host.find("pub(crate) fn prune_kept_blocks").expect("the pruner");
    let body = &host[from..from + host[from..].find("\nfn fault(").expect("the end of the pruner")];
    assert!(body.contains("rewind_floor()"));
    for banned in ["720", "1_440", "1440", "MAX_REWIND_DEPTH", "ROOT_RETENTION", "ROOT_WINDOW_LEN", "100", "200"] {
        assert!(!body.contains(banned), "the pruner must not name {banned}: the floor is the only line");
    }
    let state = include_str!("../mod.rs");
    let from = state.find("fn evict_journals_below_floor").expect("the eviction");
    let body = &state[from..from + state[from..].find("\n    /// **Story 6.4, tests and the operator's report").expect("its end")];
    assert!(body.contains("self.rewind_floor()"));
    for banned in ["720", "1_440", "1440", "MAX_REWIND_DEPTH", "ROOT_RETENTION", "ROOT_WINDOW_LEN"] {
        assert!(!body.contains(banned), "the journal eviction must not name {banned}");
    }
}

/// Tip below the root window's eviction (floor 0): nothing is pruned, and no journal is dropped.
#[test]
fn prune_nothing_when_the_tip_is_below_the_window() {
    let mut r = Rig::new(true);
    r.replay(MAX_REWIND_DEPTH);
    assert_eq!((r.floor(), r.s.journals_evicted_through().unwrap()), (0, None));
    assert!((1..=MAX_REWIND_DEPTH).all(|h| matches!(r.kept(h), Kept::Full(_))), "tip = MAX_REWIND_DEPTH: every block whole");
    r.replay(ROOT_RETENTION - 1); // up to one short of the retention: the window has not yet evicted anything
    assert_eq!(r.floor(), 0);
    assert!((1..ROOT_RETENTION).all(|h| matches!(r.kept(h), Kept::Full(_))), "tip ROOT_RETENTION - 1: still every block whole");
    // The next block makes the floor ROOT_WINDOW_LEN (the root window's first eviction): the heights below it are pruned and it is not.
    r.apply(&payment_chain()[ROOT_RETENTION as usize - 1]);
    assert_eq!(r.floor(), ROOT_WINDOW_LEN);
    assert!((1..ROOT_WINDOW_LEN).all(|h| matches!(r.kept(h), Kept::Pruned(_))));
    assert!(matches!(r.kept(ROOT_WINDOW_LEN), Kept::Full(_)), "the floor itself is kept whole");
}

/// Exactly the floor is whole; the height below it is pruned (the I/O matrix's edge).
#[test]
fn prune_exactly_the_floor_is_kept_whole_and_one_below_is_pruned() {
    let mut r = Rig::new(true);
    r.replay(TIP);
    assert_eq!(r.floor(), FLOOR_AT_TIP);
    assert!(matches!(r.kept(FLOOR_AT_TIP), Kept::Full(_)));
    assert!(matches!(r.kept(FLOOR_AT_TIP - 1), Kept::Pruned(_)));
    assert!(matches!(r.kept(FLOOR_AT_TIP + 1), Kept::Full(_)));
}

/// Off by default: a node that did not opt in prunes nothing and drops no journal, whatever the tip.
#[test]
fn prune_is_off_unless_the_operator_opts_in() {
    let mut r = Rig::new(false);
    r.replay(TIP);
    assert!((1..=TIP).all(|h| matches!(r.kept(h), Kept::Full(_))));
    assert_eq!(r.s.journals_evicted_through().unwrap(), None);
    assert_eq!(r.journal_heights(AgcTable::NullifiersByHeight).len() as u64, TIP + 1, "every height keeps its record");
    assert_eq!(HostOptions::default(), HostOptions { prune_proofs: false, ..Default::default() });
}

// ---- the pruned record -----------------------------------------------------------------------------------------------------

/// **A pruned payment keeps its 239 B statement and its 32 B `H(proof)` (271 B); the 512 B proof is gone; the journals for the height are gone.**
/// Story 14.8: renamed from `prune_a_pruned_block_keeps_424_bytes_a_payment_and_the_journals_go_with_it` (424 B was the 6,920 B payment's); Story 24.7a: 298 B became 271 B.
#[test]
fn prune_a_pruned_block_keeps_271_bytes_a_payment_and_the_journals_go_with_it() {
    let mut r = Rig::new(true);
    r.replay(TIP);
    let full = payment_chain()[39].to_bytes().unwrap(); // height 40: two payments
    assert_eq!(payment_chain()[39].header.height, 40);
    let Kept::Pruned(record) = r.kept(40) else { panic!("height 40 is below the floor {}", r.floor()) };
    assert!(is_pruned_record(&record) && !is_pruned_record(&full));
    let payments = &payment_chain()[39].body.payments;
    assert_eq!(payments.len(), 2);
    let lists = 20;
    // Story 15.2: the record's header is the 155 B stripped header, not the block's (127 B + `pow_data`).
    let full_header = borsh::to_vec(&payment_chain()[39].header).unwrap().len();
    let header_and_coinbase = full.len() - full_header + PRUNED_HEADER_BYTES - 4 - payments.len() * (PAIR_STATEMENT_LEN + PROOF_BYTES) - lists;
    assert_eq!(
        record.len(),
        8 + header_and_coinbase + 4 + payments.len() * PRUNED_PAYMENT_BYTES + lists,
        "magic + header + coinbase + count + (id + statement) a payment + the lists"
    );
    assert_eq!(PRUNED_PAYMENT_BYTES, 271, "32 B id + the 239 B statement (Story 24.7a)");
    assert_eq!(
        full.len() as i64 - record.len() as i64,
        (payments.len() * (PROOF_BYTES - 32)) as i64 - 8 + full_header as i64 - PRUNED_HEADER_BYTES as i64,
        "the saving is the proof less the id, less the magic, plus `pow_data` less its digest (Story 15.2)"
    );
    // The record reproduces every statement, and proves itself against the header.
    let parsed = PrunedBlock::from_bytes(&record).unwrap();
    parsed.check_body_root(NET).unwrap();
    for (kept, orig) in parsed.statements().unwrap().iter().zip(payments) {
        assert_eq!(kept.proof.len(), 0, "the proof is gone");
        assert_eq!(kept.to_statement_bytes(), orig.to_statement_bytes(), "everything else is the payment's");
    }
    for (kept, orig) in parsed.payments.iter().zip(payments) {
        assert_eq!(kept.id(NET), orig.transaction_id_for_network(NET).unwrap(), "the id rebuilds from statement + H(proof) (Story 13.9)");
    }
    // The journals for the pruned heights are evicted in the same batches as the roots: none below the floor, all from it up.
    let floor = r.floor();
    for table in [AgcTable::NotesJournal, AgcTable::NullifiersByHeight, AgcTable::CityJournal] {
        let heights = r.journal_heights(table);
        assert!(heights.iter().all(|h| *h >= floor), "{table:?}: no journal below the floor {floor}: {:?}", heights.iter().min());
        assert_eq!(heights.len() as u64, TIP - floor + 1, "{table:?}: every height from the floor to the tip keeps its journal");
    }
    assert_eq!(r.s.journals_evicted_through().unwrap(), Some(floor - 1), "the cursor is exactly one below the floor");
    // And the root window's own eviction left the rows it always leaves: one line, three tables and the roots together.
    assert_eq!(r.s.roots().unwrap().rewind_floor(), floor);
}

/// A rewind of the full depth still works after the journals below the floor are gone, and one block deeper is refused by name.
#[test]
fn prune_rewinds_to_the_floor_and_refuses_the_block_below() {
    let mut r = Rig::new(true);
    r.replay(TIP);
    let floor = r.floor();
    let below = r.s.rewind_to(floor - 1).expect_err("below the floor");
    assert!(matches!(below, AgcStateError::RewindBelowRetention { .. } | AgcStateError::RewindTooDeep { .. }), "{below:?}");
    r.s.rewind_to(floor).expect("a rewind of the full depth over evicted journals");
    assert_eq!(r.s.tip_height().unwrap(), Some(floor));
    // The chain goes on from there with the same blocks.
    for b in payment_chain().iter().skip(floor as usize) {
        r.s.apply_block(b).expect("re-applied");
    }
    assert_eq!(r.s.tip_height().unwrap(), Some(TIP));
}

/// Pruning changes no consensus byte: the same chain, pruning on and off, reaches the same note root, the same nullifier count and the
/// same tip hash at every height (policy is not consensus, checklist rule 11).
#[test]
fn prune_changes_no_consensus_state() {
    let (mut on, mut off) = (Rig::new(true), Rig::new(false));
    for b in payment_chain() {
        on.apply(b);
        off.apply(b);
        assert_eq!(on.s.tip().unwrap(), off.s.tip().unwrap());
        assert_eq!(on.s.note_root().unwrap(), off.s.note_root().unwrap());
    }
    assert_eq!(on.s.nullifiers().unwrap().count(), off.s.nullifiers().unwrap().count());
    let rows = |r: &Rig, keep: fn(AgcTable) -> bool| {
        r.s.snapshot().unwrap().into_iter().filter(|(t, _, _)| keep(*t)).collect::<Vec<_>>()
    };
    let consensus = |t: AgcTable| matches!(t, AgcTable::NotesCells | AgcTable::Nullifiers | AgcTable::CityCounters | AgcTable::Roots);
    assert_eq!(rows(&on, consensus), rows(&off, consensus), "every table a block's validity reads is byte-identical");
}

// ---- the readers -----------------------------------------------------------------------------------------------------------

/// **A wallet scanning below the floor gets its ciphertexts from the kept statement; the node's own pruning is never a `ModelFault`.**
#[test]
fn wallet_scan_below_floor_returns_ciphertexts() {
    let (mut pruned, mut whole) = (Rig::new(true), Rig::new(false));
    for b in payment_chain() {
        pruned.apply(b);
        whole.apply(b);
    }
    let floor = pruned.floor();
    let mut read_some = 0;
    for h in (20..floor).step_by(20) {
        assert!(matches!(pruned.kept(h), Kept::Pruned(_)) && matches!(whole.kept(h), Kept::Full(_)));
        // Block h holds a matured coinbase leaf first (h > M), then two payments' four outputs.
        let positions: Vec<u32> = (1..=4).collect();
        let p = read_ciphertexts(&pruned.s, &mut pruned.store, h, &positions).unwrap_or_else(|e| panic!("height {h}: {e:?}"));
        let w = read_ciphertexts(&whole.s, &mut whole.store, h, &positions).unwrap();
        assert_eq!(p, w, "height {h}: a pruned read answers what the whole block would");
        assert!(p.outputs.iter().all(|o| o.ciphertext.len() == CT_LEN));
        read_some += 1;
    }
    assert!(read_some >= 5);
    let p = read_encrypted_outputs(&pruned.s, &mut pruned.store, 30, 62, None).unwrap();
    let w = read_encrypted_outputs(&whole.s, &mut whole.store, 30, 62, None).unwrap();
    assert_eq!(p, w, "the pass-1 scan of a range below the floor is the same bytes");
    assert!(p.blocks.iter().map(|b| b.outputs.len()).sum::<usize>() >= 8);
}

/// ⭐ **Story 14.8 (D-234 §1): the two wallet routes serve each payment's OWN bytes.** Pass 1 serves, for each of a payment's two outputs, the
/// transaction's one `epk` (no longer the first 32 bytes of the ciphertext) and byte 0 of that output's tag; pass 2 serves that output's
/// commitment and its whole 40 B ciphertext. Checked against the payments the blocks carry, on a whole block and on a pruned record, so serving
/// another output's or another payment's `epk`, tag or ciphertext (or a slice of the ciphertext as the `epk`) fails here and not only in the
/// prover-gated end-to-end test. The fixture's payments have distinct tags and ciphertexts, so a swap is visible.
#[test]
fn the_output_routes_serve_each_payments_own_tag_and_ciphertext() {
    use crate::validation::payment::CT_LEN;
    let (mut pruned, mut whole) = (Rig::new(true), Rig::new(false));
    for b in payment_chain() {
        pruned.apply(b);
        whole.apply(b);
    }
    let floor = pruned.floor();
    let mut checked = 0;
    for (rig, label) in [(&mut pruned, "pruned"), (&mut whole, "whole")] {
        for h in [40u64, 100, floor - (floor % 20), TIP] {
            let payments = &payment_chain()[h as usize - 1].body.payments;
            assert_eq!(payments.len(), 2, "height {h}: the fixture's payment block");
            assert_ne!(payments[0].carried.tag0, payments[1].carried.tag0, "height {h}: distinct tags, so a swap is visible");
            assert!(payments.iter().all(|p| p.carried.ct0 != p.carried.ct1), "height {h}: distinct ciphertexts");
            let pass1 = read_encrypted_outputs(&rig.s, &mut rig.store, h, h + 1, None).unwrap_or_else(|e| panic!("{label} {h}: {e:?}"));
            let block = pass1.blocks.iter().find(|b| b.height == h).unwrap_or_else(|| panic!("{label} {h}: block served"));
            assert_eq!(block.outputs.len(), 2 * payments.len(), "{label} {h}: two outputs a payment");
            for (k, o) in block.outputs.iter().enumerate() {
                let p = &payments[k / 2];
                let tag = if k % 2 == 0 { p.carried.tag0 } else { p.carried.tag1 };
                assert_eq!(o.trailer, None, "{label} {h}: these payments carry no trailer");
                assert_eq!(o.tag, tag, "{label} {h}: output {k} carries its own view tag");
            }
            let positions: Vec<u32> = block.outputs.iter().map(|o| o.offset).collect();
            let pass2 = read_ciphertexts(&rig.s, &mut rig.store, h, &positions).unwrap_or_else(|e| panic!("{label} {h}: {e:?}"));
            assert_eq!(pass2.outputs.len(), positions.len());
            for (k, c) in pass2.outputs.iter().enumerate() {
                let p = &payments[k / 2];
                let (commitment, ct) = if k % 2 == 0 { (p.out0, &p.carried.ct0) } else { (p.out1, &p.carried.ct1) };
                assert_eq!(c.offset, positions[k]);
                assert_eq!(c.commitment, commitment, "{label} {h}: output {k}'s commitment");
                assert_eq!(c.ciphertext.len(), CT_LEN);
                assert_eq!(c.ciphertext.as_slice(), ct.as_slice(), "{label} {h}: output {k}'s whole 40 B ciphertext");
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 8);
}

/// A pruned height answers a block read "not held" and a header read "not held" either: Story 15.2 reversed the old premise (its record
/// used to keep the whole header, `pow_data` and all; now the record keeps the digest, which names the block but cannot be re-proved).
#[test]
fn prune_a_pruned_height_is_not_a_block_nor_a_header() {
    let mut r = Rig::new(true);
    r.replay(TIP);
    assert_eq!(r.store.get(40).unwrap(), None, "a pruned height holds no block");
    let Kept::Pruned(rec) = r.kept(40) else { panic!() };
    let want = payment_chain()[39].header.clone();
    assert_eq!(r.s.hash_of_kept(&Kept::Pruned(rec.clone())), Some(want.hash_for_network(NET)), "the record still names the block");
    assert!(crate::chain_storage::agc_selector::kept_header_checked(&r.s, &mut r.store, 40).unwrap().is_none(), "no header from a record");
    assert_eq!(r.s.header_bytes_of_kept(&Kept::Pruned(rec.clone())), None);
    // A damaged record does not belong to its header: its ids no longer hash to the header's `body_root`.
    let mut parsed = PrunedBlock::from_bytes(&rec).unwrap();
    parsed.check_body_root(NET).unwrap();
    parsed.payments[0].proof_digest = [9u8; 32];
    assert!(parsed.check_body_root(NET).is_err());
    // And a record whose header is damaged is not the chain's block: `kept_checked` reads it as nothing.
    let mut bad = rec.clone();
    bad[10] ^= 1;
    r.store.replace_with_pruned(40, &bad).unwrap();
    assert_eq!(crate::chain_storage::agc_selector::kept_checked(&r.s, &mut r.store, 40).unwrap(), Kept::Absent);
}

/// A full block whose body is damaged is never pruned (the damage would become permanent); a block of another chain at the height is left alone.
#[test]
fn prune_refuses_a_block_whose_payments_do_not_hash_to_its_header() {
    let good = payment_chain()[39].to_bytes().unwrap();
    assert!(prune_block_bytes(NET, &good).is_ok());
    let mut damaged = good.clone();
    let at = damaged.len() - 20 - 100; // inside the last payment's proof
    damaged[at] ^= 0xFF;
    assert!(prune_block_bytes(NET, &damaged).is_err(), "a flipped proof byte changes the id, so the body root no longer matches the header");
    let mut short = good.clone();
    short.truncate(short.len() - 5);
    assert!(prune_block_bytes(NET, &short).is_err());
}

/// A record that declares more payments than its bytes can hold is refused BEFORE anything is allocated for them (checklist rule 10: the edges), and a
/// record or a block cut short, empty, or with a byte too many is refused by name.
#[test]
fn prune_a_record_is_decoded_with_its_counts_bounded_by_its_bytes() {
    let record = prune_block_bytes(NET, &payment_chain()[39].to_bytes().unwrap()).unwrap();
    assert!(PrunedBlock::from_bytes(&record).is_ok());
    let rest = PrunedBlock::decode_header(&record).unwrap().1.len();
    let at = record.len() - rest + 64; // the payment count follows the coinbase
    let mut huge = record.clone();
    huge[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(PrunedBlock::from_bytes(&huge).is_err(), "4 billion payments of 271 B cannot be backed by {} bytes", record.len());
    assert!(PrunedBlock::from_bytes(&record[..record.len() - 1]).is_err(), "a byte short");
    let mut long = record.clone();
    long.push(0);
    assert!(PrunedBlock::from_bytes(&long).is_err(), "a byte too many");
    assert!(PrunedBlock::from_bytes(&[]).is_err() && PrunedBlock::from_bytes(&record[..8]).is_err(), "empty, and the magic alone");
    assert!(PrunedBlock::from_bytes(&payment_chain()[39].to_bytes().unwrap()).is_err(), "a whole block is not a pruned record");
    // A block with no payment prunes to a record with none, and back.
    let empty = payment_chain()[0].to_bytes().unwrap();
    let rec = prune_block_bytes(NET, &empty).unwrap();
    let parsed = PrunedBlock::from_bytes(&rec).unwrap();
    assert!(parsed.payments.is_empty() && parsed.statements().unwrap().is_empty());
    parsed.check_body_root(NET).unwrap();
}

/// **Policy is not consensus (checklist rule 11), by reading the source:** the opt-in is read by the journal eviction, its setter and its getter, and
/// by nothing a block's validity passes through. (`prune_changes_no_consensus_state` shows the effect; this shows the cause.)
#[test]
fn prune_policy_is_read_by_no_consensus_path() {
    let state = include_str!("../mod.rs");
    let mut readers = std::collections::BTreeSet::new();
    let lines: Vec<&str> = state.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let code = line.trim_start();
        // The field and its initialiser name it, and read nothing.
        if !code.contains("prune_journals") || code.starts_with("//") || code.contains("prune_journals:") {
            continue;
        }
        let owner = lines[..=i]
            .iter()
            .rev()
            .find_map(|l| l.trim_start().split_once("fn ").filter(|(pre, _)| pre.is_empty() || pre.ends_with("pub ") || pre.ends_with("pub(crate) ")).map(|(_, f)| f));
        readers.insert(owner.map(|f| f.split(['(', '<']).next().unwrap_or(f).to_string()).unwrap_or_default());
    }
    let allowed: std::collections::BTreeSet<String> =
        ["set_prune_journals", "prunes_journals", "evict_journals_below_floor"].map(String::from).into();
    assert_eq!(readers, allowed, "the opt-in is read outside the journal eviction, its setter and its getter");
    // No other file of the chain's state, blocks or validation names the opt-in at all.
    for (name, text) in [
        ("notes.rs", include_str!("../../notes.rs")),
        ("nullifiers.rs", include_str!("../../nullifiers.rs")),
        ("city_counters.rs", include_str!("../../city_counters.rs")),
        ("roots.rs", include_str!("../../roots.rs")),
        ("awards.rs", include_str!("../../awards.rs")),
        ("blocks/agc_block/mod.rs", include_str!("../../../blocks/agc_block/mod.rs")),
        ("validation/payment/mod.rs", include_str!("../../../validation/payment/mod.rs")),
    ] {
        assert!(!text.contains("prune_journals") && !text.contains("prune_proofs"), "{name} reads the pruning opt-in");
    }
}

/// **Story 16.27 (D-815 section 5, D-820): no consensus module reads the home-node preset, the archive count or the peer's floor advertisement.**
/// The count is advisory and shown in the node's status; the preset is local policy. A grep, in the manner of the test above.
#[test]
fn story_16_27_no_consensus_module_reads_the_census_or_the_preset() {
    for (name, text) in [
        ("notes.rs", include_str!("../../notes.rs")),
        ("nullifiers.rs", include_str!("../../nullifiers.rs")),
        ("city_counters.rs", include_str!("../../city_counters.rs")),
        ("roots.rs", include_str!("../../roots.rs")),
        ("awards.rs", include_str!("../../awards.rs")),
        ("blocks/agc_block/mod.rs", include_str!("../../../blocks/agc_block/mod.rs")),
        ("validation/payment/mod.rs", include_str!("../../../validation/payment/mod.rs")),
    ] {
        for word in ["floor_advertised", "full_block_peers", "archive_census", "ArchiveCensus", "prune_choice_line"] {
            assert!(!text.contains(word), "{name} reads `{word}`");
        }
    }
}

/// **Story 16.27: the REAL `get_agc_tip` handler says its floor, with a tip and without one** (a pruning node and a keep-everything node alike), so a
/// peer's poll can tell "keeps everything" from "never said". Deleting `floor_advertised: true` from `service.rs` fails this.
#[tokio::test]
async fn story_16_27_the_real_tip_handler_advertises_its_floor_with_a_tip_and_without() {
    let dir = tempfile::tempdir().unwrap();
    let with_tip = PrunePeer::new(&pruning_host(dir.path(), false), true).tip_response().await;
    assert!(with_tip.has_tip && with_tip.floor_advertised && with_tip.pruned_below == 0, "a keep-everything node says zero, and says it");
    let pdir = tempfile::tempdir().unwrap();
    let pruning = PrunePeer::new(&pruning_host(pdir.path(), true), true).tip_response().await;
    assert!(pruning.floor_advertised, "a pruning node advertises too");
    // No tip: a host that never applied genesis.
    let edir = tempfile::tempdir().unwrap();
    let empty = Arc::new(
        ChainModelHost::start_with_options(
            NET,
            rules_pr(),
            edir.path(),
            LMDBConfig::default(),
            crate::proof_of_work::randomx_factory::RandomXFactory::default(),
            HostOptions { prune_proofs: false, ..Default::default() },
        )
        .expect("start"),
    );
    let none = PrunePeer::new(&empty, true).tip_response().await;
    assert!(!none.has_tip, "no genesis, no tip");
    assert!(none.floor_advertised, "the answer with no tip still says the floor field is spoken");
}

/// **Story 16.27: the client's mapping of the wire answer** (`claim_from_tip_response`, the function `RpcAgcSyncPeer::tip_claim` calls): a zero-floor
/// server reads `floor_advertised` and no floor; a pruning server reads its floor; an older server (field false) reads `floor_advertised == false`.
/// Dropping the field from the mapping fails this.
#[test]
fn story_16_27_the_clients_tip_claim_carries_the_floor_advertisement_from_the_wire() {
    use crate::base_node::sync::agc_sync::claim_from_tip_response;
    let wire = |pruned_below: u64, floor_advertised: bool| proto::base_node::AgcTipResponse {
        has_tip: true,
        height: 9,
        hash: vec![7u8; 32],
        claimed_work: Vec::new(),
        pruned_below,
        floor_advertised,
    };
    let zero = claim_from_tip_response(&wire(0, true)).unwrap().unwrap();
    assert!(zero.floor_advertised && zero.pruned_below.is_none());
    let pruned = claim_from_tip_response(&wire(40, true)).unwrap().unwrap();
    assert!(pruned.floor_advertised && pruned.pruned_below == Some(40));
    let older = claim_from_tip_response(&wire(0, false)).unwrap().unwrap();
    assert!(!older.floor_advertised && older.pruned_below.is_none(), "an older server never said: unknown, not a keeper");
    let mut no_tip = wire(0, true);
    no_tip.has_tip = false;
    assert!(claim_from_tip_response(&no_tip).unwrap().is_none());
}

// ---- the reorg of the full rewind depth ----------------------------------------------------------------------------------------------------

/// **The reorg that needs the deepest history: `MAX_REWIND_DEPTH` blocks (1,440 since Story 1.25; 720 at 120 s), the new branch fails at its last block, and the OLD branch is restored from the kept
/// bytes and re-verified.** The node is not poisoned (`RestoreFailed` would poison it), and nothing it needed was pruned.
#[test]
fn a_reorg_of_the_full_rewind_depth_with_a_bad_proof_restores_with_pruning_on() {
    let bad_nullifier = small(9_999_999);
    let mut r = Rig::over(
        fresh_state(ModelCheck { refuse: Some(bad_nullifier), ..ModelCheck::default() }),
        KeptBlockStore::in_memory(),
        true,
    );
    r.replay(TIP);
    let (floor, before) = (r.floor(), r.s.tip().unwrap().unwrap());
    assert_eq!(floor, FLOOR_AT_TIP);
    // The new branch: from the floor, `MAX_REWIND_DEPTH` blocks (as deep as a reorg may go), the last of which carries the payment the state's check refuses.
    let mut twin = fresh_state(ModelCheck::default());
    for b in payment_chain().iter().take(floor as usize) {
        twin.apply_block(b).unwrap();
    }
    let mut branch = extend(&mut twin, MAX_REWIND_DEPTH - 1, 50_000);
    let root = root_now(&twin);
    let bad = PaymentTransaction { nullifier: bad_nullifier, ..payment(777, root) };
    let last = build(&mut twin, Build::new(vec![bad], 60_000));
    twin.apply_block(&last).unwrap();
    branch.push(last);
    assert_eq!(branch.len() as u64, MAX_REWIND_DEPTH);
    let new_bytes: Vec<Vec<u8>> = branch.iter().map(|b| b.to_bytes().unwrap()).collect();
    // The old branch is what the CALLER keeps: read from the kept blocks above the floor, which pruning leaves whole.
    let old_bytes: Vec<Vec<u8>> = ((floor + 1)..=TIP).map(|h| r.store.get(h).unwrap().expect("whole above the floor")).collect();
    assert_eq!(old_bytes.len() as u64, MAX_REWIND_DEPTH);

    // This test is about the restore, not about whether the branch is heavier (fork choice is `story_2_6c`'s): as `reorg_in_tests` does.
    r.s.hooks.skip_fork_choice = true;
    let verified_before = r.s.hooks.pow_verifications.get();
    let outcome = r.s.reorg_or_restore_bytes(floor, &new_bytes, &old_bytes).expect("the restore succeeded; RestoreFailed would be an Err");
    match outcome {
        ReorgOutcome::Refused { restored: true, .. } => {},
        other => panic!("the new branch has a bad proof and must be refused after the old one is put back: {other:?}"),
    }
    assert_eq!(r.s.tip().unwrap().unwrap(), before, "the old tip is the tip again");
    // Story 15.2: the restored blocks' proof of work was re-verified from the kept (whole, `pow_data`-bearing) bytes above the floor.
    assert!(
        r.s.hooks.pow_verifications.get() - verified_before >= old_bytes.len() as u64,
        "the restore re-verifies the proof of work of every block it puts back"
    );
    assert!(matches!(r.s.health(), StateHealth::Healthy), "the node is not poisoned: {:?}", r.s.health());
    // And the chain still extends from there.
    let next = build(&mut r.s, Build::new(Vec::new(), 70_000));
    r.s.apply_block(&next).expect("the restored chain extends");
}

/// A fork the node is HOLDING (fork choice said it is stronger, and the caller has not applied it) changes nothing about what is kept: no
/// proof is retained for it, and the line stays where the root window puts it. A peer cannot raise this node's disk by presenting a fork.
#[test]
fn retention_ignores_pending_forks() {
    let mut r = Rig::new(true);
    r.replay(TIP);
    let floor = r.floor();
    let kept_before: Vec<Kept> = (1..=TIP).map(|h| r.kept(h)).collect();
    let rows_before = r.s.snapshot().unwrap().len();
    // A branch from just above the floor, judged and held.
    let mut twin = fresh_state(ModelCheck::default());
    for b in payment_chain().iter().take((floor + 10) as usize) {
        twin.apply_block(b).unwrap();
    }
    let branch = extend(&mut twin, 3, 80_000);
    r.s.hooks.skip_fork_choice = true;
    let choice = r.s.choose_fork(floor + 10, &branch).expect("a held fork");
    r.s.hooks.skip_fork_choice = false;
    prune_kept_blocks(&mut r.store, &r.s, &mut r.pruner);
    assert_eq!(r.floor(), floor, "the floor did not move");
    let kept_after: Vec<Kept> = (1..=TIP).map(|h| r.kept(h)).collect();
    assert_eq!(kept_before, kept_after, "holding a fork kept nothing more and pruned nothing less");
    assert_eq!(r.s.snapshot().unwrap().len(), rows_before);
    // The held fork can still be taken: the blocks it replaces are whole.
    r.s.reorg(&branch, choice).expect("the held fork is taken");
    assert_eq!(r.s.tip_height().unwrap(), Some(floor + 13));
}

// ---- startup ---------------------------------------------------------------------------------------------------------------

/// **A pruned file inside the floor is unservable at startup, and the engine is NOT rewound to fill the "hole".**
#[test]
fn a_pruned_file_inside_the_window_is_unservable_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    let path = KeptBlockStore::dir_in(dir.path());
    let mut r = Rig::over(fresh_state(ModelCheck::default()), KeptBlockStore::in_directory(&path).unwrap(), true);
    r.replay(TIP);
    // A clean pruned store is clean: heights below the floor are not scanned, and the ones above are whole.
    let report = recover_kept_blocks(&mut r.store, &mut r.s);
    assert!(report.is_clean() && report.pruned_inside.is_empty(), "{report:?}");
    // Plant a pruned record INSIDE the window (a store copied from another node, or damage).
    let inside = r.floor() + 100;
    let record = prune_block_bytes(NET, &r.store.get(inside).unwrap().unwrap()).unwrap();
    r.store.replace_with_pruned(inside, &record).unwrap();
    let mut reopened = KeptBlockStore::in_directory(&path).unwrap();
    let report = recover_kept_blocks(&mut reopened, &mut r.s);
    assert_eq!(report.pruned_inside, vec![inside], "{report:?}");
    assert_eq!(report.unservable(), vec![inside]);
    assert!(!report.is_clean());
    assert_eq!(report.rewound_to, None, "the engine is never rewound to heal a pruned file");
    assert_eq!(r.s.tip_height().unwrap(), Some(TIP), "the chain is where it was");
    assert!(report.missing.is_empty() && report.mismatched.is_empty());
}

/// The pruned file's name is its own: a pruned height is never read as a block, and a block put over a pruned record supersedes it.
#[test]
fn prune_store_keeps_blocks_and_records_apart_across_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = KeptBlockStore::dir_in(dir.path());
    let mut s = KeptBlockStore::in_directory(&path).unwrap();
    s.put(5, b"whole five").unwrap();
    s.put(6, b"whole six").unwrap();
    s.replace_with_pruned(5, b"record five").unwrap();
    let s = KeptBlockStore::in_directory(&path).unwrap();
    assert_eq!(s.get(5).unwrap(), None);
    assert_eq!(s.get_kept(5).unwrap(), Kept::Pruned(b"record five".to_vec()));
    assert_eq!(s.get_kept(6).unwrap(), Kept::Full(b"whole six".to_vec()));
    assert_eq!(s.get_kept(7).unwrap(), Kept::Absent);
    assert_eq!(s.lowest_full_height().unwrap(), Some(6));
    let mut s = s;
    s.put(5, b"whole again").unwrap();
    assert_eq!(s.get_kept(5).unwrap(), Kept::Full(b"whole again".to_vec()));
    s.replace_with_pruned(5, b"record five").unwrap();
    s.truncate_above(4).unwrap();
    assert_eq!((s.get_kept(5).unwrap(), s.get_kept(6).unwrap()), (Kept::Absent, Kept::Absent), "a rewind forgets records too");
    assert!(s.is_empty().unwrap());
}

// ---- what is served to a peer ----------------------------------------------------------------------------------------------

pub(super) fn pruning_host(dir: &std::path::Path, prune: bool) -> Arc<ChainModelHost> {
    let host = ChainModelHost::start_with_options(
        NET,
        rules_pr(),
        dir,
        LMDBConfig::default(),
        crate::proof_of_work::randomx_factory::RandomXFactory::default(),
        HostOptions { prune_proofs: prune, ..Default::default() },
    )
    .expect("start");
    if host.tip().expect("tip").is_none() {
        host.apply_genesis().expect("genesis");
    }
    Arc::new(host)
}

pub(super) fn feed(h: &ChainModelHost, blocks: &[Vec<u8>]) {
    for b in blocks {
        h.apply_block_bytes(b.clone()).expect("the host applies a valid block");
    }
}

use std::sync::Arc;

/// The real server in process; `announce` makes its `tip_claim` carry the floor the server told it (an up-to-date client), and without it the
/// client learns the floor only from the stream's first item.
pub(super) struct PrunePeer {
    pub(super) service: AgcSyncRpcService,
    pub(super) mock: RpcRequestMock,
    announce: bool,
    /// Story 13.12: a floor the peer CLAIMS in its tip answer, whatever the server said (a lying peer).
    lie: Option<u64>,
    header_calls: std::sync::atomic::AtomicU64,
}

impl PrunePeer {
    pub(super) fn new(host: &Arc<ChainModelHost>, announce: bool) -> Self {
        let driver: Arc<dyn ChainModelDriver> = host.clone();
        Self {
            // Story 4.7: an announcement's ids are salted per block, so the compact stream and the fetch need the network.
            service: AgcSyncRpcService::new(Some(driver)).with_network(NET),
            mock: RpcRequestMock::new(create_peer_manager()),
            announce,
            lie: None,
            header_calls: std::sync::atomic::AtomicU64::new(0),
        }
    }

    pub(super) async fn tip_response(&self) -> proto::base_node::AgcTipResponse {
        self.service.get_agc_tip(self.mock.request_with_context(Default::default(), ())).await.unwrap().into_message()
    }

    pub(super) async fn blocks_stream(&self, start_height: u64, count: u64) -> Vec<Result<proto::core::AgcBlock, tari_comms::protocol::rpc::RpcStatus>> {
        let req = self.mock.request_with_context(Default::default(), AgcSyncBlocksRequest { start_height, count });
        let mut rx = self.service.sync_agc_blocks(req).await.unwrap().into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item);
        }
        out
    }
}

#[async_trait]
impl AgcSyncPeer for PrunePeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let r = self.tip_response().await;
        if !r.has_tip {
            return Ok(None);
        }
        let work = decode_work(&r.claimed_work).map_err(AgcSyncError::PeerFault)?;
        let pruned_below = self.lie.or_else(|| (self.announce && r.pruned_below > 0).then_some(r.pruned_below));
        Ok(Some(AgcTipClaim { height: r.height, hash: FixedHash::try_from(r.hash.as_slice()).unwrap(), work, pruned_below, floor_advertised: r.floor_advertised }))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        let msg = AgcFindChainSplitRequest {
            points: points.into_iter().map(|(height, h)| AgcChainPoint { height, hash: h.to_vec() }).collect(),
        };
        let r = self
            .service
            .find_agc_chain_split(self.mock.request_with_context(Default::default(), msg))
            .await
            .map_err(AgcSyncError::from)?
            .into_message();
        Ok(r.found.then_some(r.fork_height))
    }

    async fn headers(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.header_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let req = self.mock.request_with_context(Default::default(), AgcSyncHeadersRequest { start_height, count });
        let mut rx = self.service.sync_agc_headers(req).await.map_err(AgcSyncError::from)?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(AgcSyncError::from)?);
        }
        Ok(out)
    }

    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        let mut out = Vec::new();
        for item in self.blocks_stream(start_height, count).await {
            out.push(item.map_err(AgcSyncError::from)?);
        }
        Ok(out)
    }
}

/// **A pruning peer asked below its floor answers `not_found("pruned below F")` as the FIRST item of the stream; its headers are still
/// served; the requester files it as `Transport` (no ban class), and the answer earns the peer no credit.**
#[tokio::test(flavor = "multi_thread")]
async fn a_pruned_peer_below_its_floor_is_never_scored() {
    let dir = tempfile::tempdir().unwrap();
    let a = pruning_host(dir.path(), true);
    tokio::task::spawn_blocking({
        let a = a.clone();
        move || feed(&a, empty_chain())
    })
    .await
    .unwrap();
    let floor = FLOOR_AT_TIP;
    assert_eq!(a.pruning_floor().unwrap(), Some(floor));

    let peer = PrunePeer::new(&a, false);
    // The tip says where the whole blocks begin.
    assert_eq!(peer.tip_response().await.pruned_below, floor);
    // Below the floor: ONE item, an Err, not_found, "pruned below F" - never an empty stream (an empty answer after headers is `ClaimNotMet`, a ban).
    let stream = peer.blocks_stream(5, 10).await;
    assert_eq!(stream.len(), 1, "the refusal is the first and only item");
    let refused = stream[0].as_ref().err().expect("an error item");
    assert_eq!(refused.as_status_code(), RpcStatusCode::NotFound);
    assert!(refused.to_string().contains(&format!("pruned below {floor}")), "{refused:?}");
    // Straddling the floor starts below it, so it is refused whole (the requester asks again from the floor).
    assert_eq!(peer.blocks_stream(floor - 2, 10).await.len(), 1);
    // At the floor and above: whole blocks.
    let ok = peer.blocks_stream(floor, 5).await;
    assert_eq!(ok.len(), 5);
    assert!(ok.iter().all(Result::is_ok));
    // Story 15.2: headers below the floor are refused too (the record holds no `pow_data`), as `PrunedBelow(F)`.
    let e = peer.headers(5, 10).await.expect_err("headers below the floor are refused");
    assert!(matches!(&e, AgcSyncError::PrunedBelow(f) if *f == floor), "{e:?}");
    // At and above the floor: served from the whole blocks.
    let headers = peer.headers(floor, 5).await.expect("headers at the floor are served");
    assert_eq!(headers.len(), 5);
    for (i, h) in headers.iter().enumerate() {
        let expect = AgcBlock::from_bytes(&empty_chain()[floor as usize - 1 + i]).unwrap().header;
        assert_eq!(AgcBlockHeader::try_from(h.clone()).unwrap(), expect, "header {}", floor + i as u64);
    }
    // The node serves no whole block below the floor, through the driver too.
    assert_eq!(a.block_bytes_at(floor - 1).unwrap(), None);
    assert!(a.block_bytes_at(floor).unwrap().is_some());

    // The requester: a fresh node, with the peer NOT announcing its floor (the stream's refusal is what it learns).
    let bdir = tempfile::tempdir().unwrap();
    let b = pruning_host(bdir.path(), false);
    let e = AgcSynchronizer::new(b.clone()).sync_with_claim(&peer, peer.tip_claim().await.unwrap()).await.expect_err("it cannot sync from a pruned peer alone");
    assert!(matches!(&e, AgcSyncError::PrunedBelow(f) if *f == floor), "filed as the typed refusal: {e:?}");
    assert!(e.is_pruned_refusal());
    assert_eq!(crate::agc_service::ban_policy::FaultClass::of_sync_error(&e), None, "no ban class, no score");
    // With the floor announced, the requester does not even ask for a header.
    let announcing = PrunePeer::new(&a, true);
    let e = AgcSynchronizer::new(b.clone()).sync_with_claim(&announcing, announcing.tip_claim().await.unwrap()).await.expect_err("refused");
    assert!(e.is_pruned_refusal() && crate::agc_service::ban_policy::FaultClass::of_sync_error(&e).is_none(), "{e:?}");
    assert_eq!(announcing.header_calls.load(std::sync::atomic::Ordering::SeqCst), 0, "no header asked of a peer that has no block to give");
    assert_eq!(b.tip().unwrap().unwrap().height, 0, "nothing was taken");

    // The mixed network: the archive serves the same chain, and the same fresh node syncs from IT, every block verified by the host's engine.
    let cdir = tempfile::tempdir().unwrap();
    let archive = pruning_host(cdir.path(), false);
    tokio::task::spawn_blocking({
        let archive = archive.clone();
        move || feed(&archive, empty_chain())
    })
    .await
    .unwrap();
    assert_eq!(archive.pruning_floor().unwrap(), None);
    assert_eq!(PrunePeer::new(&archive, true).tip_response().await.pruned_below, 0, "an archive says zero");
    let archive_peer = PrunePeer::new(&archive, true);
    let synced = tokio::time::timeout(
        Duration::from_secs(900),
        AgcSynchronizer::new(b.clone()).sync_with_claim(&archive_peer, archive_peer.tip_claim().await.unwrap()),
    )
    .await
    .expect("in time")
    .expect("a fresh node syncs from the archive");
    assert_eq!(synced.tip.height, TIP);
    assert_eq!(b.hash_at(TIP).unwrap(), a.hash_at(TIP).unwrap());
}

/// A node that does not prune says zero, serves every block, and its pruning floor is `None`.
#[test]
fn prune_an_archive_node_has_no_floor_and_serves_every_block() {
    let dir = tempfile::tempdir().unwrap();
    let h = pruning_host(dir.path(), false);
    feed(&h, &empty_chain()[..60]);
    assert_eq!(h.pruning_floor().unwrap(), None);
    assert!((1..=60).all(|n| h.block_bytes_at(n).unwrap().is_some()));
}

/// **Policy and store must not disagree to a peer's cost:** a node that pruned and was restarted WITHOUT `prune_proofs` holds pruned records and
/// no whole block below its floor, so it keeps answering `pruned below F` (it does not claim to hold what it cannot give), keeps serving the
/// headers, and prunes no further.
#[test]
fn prune_a_store_that_holds_records_keeps_saying_pruned_after_the_policy_is_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    {
        let on = pruning_host(dir.path(), true);
        feed(&on, &empty_chain()[..SHORT_TIP as usize]);
        assert_eq!(on.pruning_floor().unwrap(), Some(FLOOR_AT_SHORT_TIP));
    }
    let off = pruning_host(dir.path(), false);
    assert_eq!(off.tip().unwrap().unwrap().height, SHORT_TIP);
    assert_eq!(off.pruning_floor().unwrap(), Some(FLOOR_AT_SHORT_TIP), "the store holds records, so the node still says where its whole blocks begin");
    assert_eq!(off.block_bytes_at(50).unwrap(), None);
    assert!(off.header_bytes_at(50).unwrap().is_none(), "and serves no header from the record (Story 15.2)");
    assert!(off.block_bytes_at(FLOOR_AT_SHORT_TIP).unwrap().is_some());
    // A fresh archive has no floor (the control).
    let other = tempfile::tempdir().unwrap();
    assert_eq!(pruning_host(other.path(), false).pruning_floor().unwrap(), None);
}

/// **The host really prunes:** the flag is not a no-op that only advertises a floor. Through the real host loop (apply, then `prune_kept_blocks`),
/// every height below the floor is a `.agcpruned` record and no whole block remains there, every height from the floor up is a whole
/// `.agcblock`, and the journals are evicted to exactly one below the floor. Without the flag the same chain leaves every block whole.
#[test]
fn the_host_prunes_the_disk_below_the_floor_and_only_there() {
    let count = |dir: &std::path::Path, ext: &str, lo: u64, hi: u64| {
        let kept = KeptBlockStore::dir_in(dir);
        (lo..=hi).filter(|h| kept.join(format!("{h:020}.{ext}")).exists()).count() as u64
    };
    let on_dir = tempfile::tempdir().unwrap();
    let on = pruning_host(on_dir.path(), true);
    feed(&on, &empty_chain()[..SHORT_TIP as usize]);
    let floor = on.pruning_floor().unwrap().expect("a pruning host announces its floor");
    assert_eq!(floor, FLOOR_AT_SHORT_TIP);
    assert_eq!(count(on_dir.path(), "agcpruned", 1, floor - 1), floor - 1, "every height below the floor is a record");
    assert_eq!(count(on_dir.path(), "agcblock", 1, floor - 1), 0, "and no whole block is left there");
    assert_eq!(count(on_dir.path(), "agcblock", floor, SHORT_TIP), SHORT_TIP - floor + 1, "from the floor up every block is whole");
    assert_eq!(count(on_dir.path(), "agcpruned", floor, SHORT_TIP), 0, "and nothing at or above the floor is pruned");
    let off_dir = tempfile::tempdir().unwrap();
    let off = pruning_host(off_dir.path(), false);
    feed(&off, &empty_chain()[..SHORT_TIP as usize]);
    assert_eq!(count(off_dir.path(), "agcpruned", 1, SHORT_TIP), 0, "without the flag nothing is pruned");
    assert_eq!(count(off_dir.path(), "agcblock", 1, SHORT_TIP), SHORT_TIP);
}

// ---- the measurement (design.md §9) ----------------------------------------------------------------------------------------

/// Total bytes of the files in a directory.
fn dir_bytes(path: &std::path::Path) -> u64 {
    std::fs::read_dir(path).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum()
}

/// The engine's logical bytes (every key and value of every table) by table name, and in all.
fn engine_bytes(s: &AgcChainState<ModelCheck>) -> (u64, std::collections::BTreeMap<&'static str, u64>) {
    let mut by = std::collections::BTreeMap::new();
    let mut all = 0u64;
    for (t, k, v) in s.snapshot().unwrap() {
        let n = (k.len() + v.len()) as u64;
        *by.entry(t.name()).or_insert(0) += n;
        all += n;
    }
    (all, by)
}

/// `blocks` blocks of `per_block` payments each (the real proof length: an all-zero, canonical, 6,528 B proof, because the stored bytes do not
/// depend on a proof's validity), built on `s`, which they are also applied to.
fn payment_blocks(s: &mut AgcChainState<ModelCheck>, blocks: u64, per_block: u64, tag_base: u64) -> Vec<AgcBlock> {
    (0..blocks)
        .map(|i| {
            let h = s.tip_height().unwrap().unwrap() + 1;
            let root = root_now(s);
            let payments = (0..per_block).map(|j| payment(tag_base + h * per_block + j, root)).collect();
            let b = build(s, Build::new(payments, 500_000 + h));
            s.apply_block(&b).expect("a valid block");
            let _ = i;
            b
        })
        .collect()
}

/// One run of a chain through a state, a directory of kept blocks and (if `prune`) the pruner, read at two points.
struct MeasuredRun {
    engine_a: u64,
    engine_b: u64,
    files_a: u64,
    files_b: u64,
    by_table_a: std::collections::BTreeMap<&'static str, u64>,
    by_table_b: std::collections::BTreeMap<&'static str, u64>,
}

/// Applies `chain` with pruning `prune`, reading the engine's logical bytes (every key and value) and the kept files' bytes after block `at_a` and
/// after the last block.
fn measured_run(chain: &[AgcBlock], prune: bool, at_a: usize) -> MeasuredRun {
    let dir = tempfile::tempdir().unwrap();
    let path = KeptBlockStore::dir_in(dir.path());
    let mut r = Rig::over(fresh_state(ModelCheck::default()), KeptBlockStore::in_directory(&path).unwrap(), prune);
    let (mut engine_a, mut files_a, mut by_table_a) = (0, 0, Default::default());
    for (i, b) in chain.iter().enumerate() {
        r.apply(b);
        if i + 1 == at_a {
            (engine_a, by_table_a) = engine_bytes(&r.s);
            files_a = dir_bytes(&path);
        }
    }
    let (engine_b, by_table_b) = engine_bytes(&r.s);
    MeasuredRun { engine_a, engine_b, files_a, files_b: dir_bytes(&path), by_table_a, by_table_b }
}

/// The extra bytes per payment between the two read points of `with`, over those of `base` (the same blocks without payments), for `payments`.
fn extra_per_payment(with: &MeasuredRun, base: &MeasuredRun, payments: f64) -> (f64, f64, std::collections::BTreeMap<&'static str, f64>) {
    let files = ((with.files_b as f64 - with.files_a as f64) - (base.files_b as f64 - base.files_a as f64)) / payments;
    let mut tables = std::collections::BTreeMap::new();
    for t in with.by_table_b.keys().chain(base.by_table_b.keys()) {
        let g = |r: &MeasuredRun| r.by_table_b.get(t).copied().unwrap_or(0) as f64 - r.by_table_a.get(t).copied().unwrap_or(0) as f64;
        tables.insert(*t, (g(with) - g(base)) / payments);
    }
    let engine = ((with.engine_b as f64 - with.engine_a as f64) - (base.engine_b as f64 - base.engine_a as f64)) / payments;
    (engine, files, tables)
}

fn print_measure(label: &str, off: &(f64, f64, std::collections::BTreeMap<&'static str, f64>), on: &(f64, f64, std::collections::BTreeMap<&'static str, f64>)) {
    println!("PRUNE-MEASURE[{label}]: engine rows, bytes a payment : off {:8.1}   on {:8.1}", off.0, on.0);
    println!("PRUNE-MEASURE[{label}]: kept files, bytes a payment  : off {:8.1}   on {:8.1}", off.1, on.1);
    println!("PRUNE-MEASURE[{label}]: total, bytes a payment       : off {:8.1}   on {:8.1}", off.0 + off.1, on.0 + on.1);
    for (t, on_v) in &on.2 {
        let off_v = off.2.get(t).copied().unwrap_or(0.0);
        if on_v.abs() >= 0.05 || off_v.abs() >= 0.05 {
            println!("PRUNE-MEASURE[{label}]:   table {t:<26} off {off_v:9.1}   on {on_v:9.1}");
        }
    }
}

/// **The measurement the spec asks for (Story 6.4): bytes a payment adds, engine plus kept files, between payment 5,000 and payment 10,000 of a
/// chain of `MAX_REWIND_DEPTH + 280` blocks of 10 payments, against a baseline of as many empty blocks, with pruning off and on.** Printed (`--nocapture`); the
/// assertions pin the SHAPE (what is kept per payment, what is gone), not a machine's timings. The proof bytes are an all-zero canonical proof of
/// the real length, so the files are the size a real payment's are.
///
/// ⚠️ **This window is not a steady state, and the output says so.** The rewind window is `MAX_REWIND_DEPTH` (1,440 blocks since Story 1.25; 720 at 120 s) and this chain is that plus 280 long, so between
/// payment 5,000 (block 500) and payment 10,000 (block 1,000) the pruned node is still FILLING its window: no journal is evicted and no file pruned
/// until block 1,440 or so. `prune_measure_steady_state_bytes_per_payment` measures the same quantity once the window is full.
/// ⚠️ A loopback / in-memory figure: it measures bytes, not bandwidth, and is not a mainnet guarantee. And LocalNet's epoch is 10 blocks (mainnet's
/// is 43,200): the baseline subtracts the epoch boundaries' own rows, which are the same in both chains.
#[test]
#[ignore = "a measurement, minutes long: cargo test --release -p tari_core --lib prune_measure -- --ignored --nocapture"]
fn prune_measure_bytes_per_payment_engine_and_kept_files() {
    const BLOCKS: u64 = MAX_REWIND_DEPTH + 280;
    const PER_BLOCK: u64 = 10;
    let started = std::time::Instant::now();
    let mut builder = fresh_state(ModelCheck::default());
    let blocks = payment_blocks(&mut builder, BLOCKS, PER_BLOCK, 0);
    let mut empty_builder = fresh_state(ModelCheck::default());
    let empty = extend(&mut empty_builder, BLOCKS, 40_000);
    let at = (BLOCKS / 2) as usize;
    let (off, on) = (measured_run(&blocks, false, at), measured_run(&blocks, true, at));
    let (empty_off, empty_on) = (measured_run(&empty, false, at), measured_run(&empty, true, at));
    let payments = (BLOCKS / 2 * PER_BLOCK) as f64;
    let (m_off, m_on) = (extra_per_payment(&off, &empty_off, payments), extra_per_payment(&on, &empty_on, payments));
    println!("PRUNE-MEASURE[literal]: {BLOCKS} blocks x {PER_BLOCK} payments, payment 5,000 -> 10,000, baseline {BLOCKS} empty blocks, floor at the end {}; {:?}", BLOCKS - MAX_REWIND_DEPTH, started.elapsed());
    print_measure("literal", &m_off, &m_on);
    println!(
        "PRUNE-MEASURE[literal]: at payment 10,000: engine {} B / kept files {} B (off); engine {} B / kept files {} B (on)",
        off.engine_b, off.files_b, on.engine_b, on.files_b
    );
    // The shape. With pruning on, the files hold the `MAX_REWIND_DEPTH` blocks above the floor whole and the rest pruned.
    let record = |n: u64| n * PRUNED_PAYMENT_BYTES as u64;
    let whole_block = |n: u64| n * (PAIR_STATEMENT_LEN + PROOF_BYTES) as u64;
    let expect_on_payments = whole_block((MAX_REWIND_DEPTH + 1) * PER_BLOCK) + record((BLOCKS - MAX_REWIND_DEPTH - 1) * PER_BLOCK);
    let on_minus_empty = on.files_b - empty_on.files_b;
    assert!(
        on_minus_empty.abs_diff(expect_on_payments) < 40 * BLOCKS,
        "the files hold {on_minus_empty} B of payments, expected about {expect_on_payments}"
    );
    // What pruning saved in the files is exactly the proofs of the blocks below the floor (less each record's id and the magic).
    let saved = off.files_b - on.files_b;
    let expect_saved = (BLOCKS - MAX_REWIND_DEPTH - 1) * (PER_BLOCK * (PROOF_BYTES as u64 - 32) - 8);
    assert!(saved.abs_diff(expect_saved) < 8 * BLOCKS, "pruning saved {saved} B of files, expected about {expect_saved}");
    assert!(on.engine_b < off.engine_b, "the journals below the floor are gone, so the engine is smaller with pruning on");
    assert!((m_off.1 - 751.0).abs() < 1.0, "a whole payment costs 751 B of files");
}

/// **Story 4.8 (T4): where the steady-state measurement reads, as a function of the rewind depth `d`**: `(blocks, first read point)` = `(d + 1,080, d + 580)`. At `d` = 720
/// that is (1,800, 1,300), the original literals; at 1,440 it is (2,520, 2,020). The first read point is above `d` by construction, so the window is full there and the floor
/// (`at - d`) cannot underflow.
fn steady_state_read_points(depth: u64) -> (u64, u64) {
    (depth + 1_080, depth + 580)
}

/// Story 4.8 (T4): the read points keep the window full and never underflow, at the shipped depth and at the 720 the 708.1 B figure was taken at.
#[test]
fn the_steady_state_read_points_follow_the_rewind_depth_and_never_underflow() {
    assert_eq!(steady_state_read_points(720), (1_800, 1_300), "at depth 720 they are the original literals, so the 708.1 B row is reproducible");
    for d in [720u64, MAX_REWIND_DEPTH, 2 * MAX_REWIND_DEPTH] {
        let (blocks, at) = steady_state_read_points(d);
        assert!(at > d, "the first read point ({at}) is above the depth ({d}): the window is full and `at - depth` does not underflow");
        assert!(at - d >= 1 && blocks > at && blocks - at == 500, "payments measured: {} blocks", blocks - at);
        assert!(at.checked_sub(d).is_some() && blocks.checked_sub(d).is_some());
    }
    assert_eq!(steady_state_read_points(MAX_REWIND_DEPTH), (2_520, 2_020));
}

/// **The same quantity once the window is FULL AND its composition is constant** (a steady state): every block carries 10 payments, so at both read
/// points the `MAX_REWIND_DEPTH`-block window above the floor holds that many blocks of payments, a node prunes one block and evicts one height's journals for
/// every block it applies, and what a payment adds is what it keeps for good. (The blocks below the first read point are payment blocks too: with payments only
/// at the end the window would still be filling.)
///
/// **Story 4.8 (T4): the read points are taken FROM `MAX_REWIND_DEPTH`** (`steady_state_read_points`), not written as literals: at 1,440 (Story 1.25) the old literals
/// (block 1,300, end 1,800) put the first read point inside a window that was not yet full, and `1,300 - 1,440` underflowed under `overflow-checks = true`. The first read
/// point is 580 blocks above the floor's first full window, the last 1,080, which are the offsets the 720-deep original had (1,300 and 1,800); D-815 section 6's 708.1 B was taken at depth 720.
#[test]
#[ignore = "a measurement, minutes long: cargo test --release -p tari_core --lib prune_measure -- --ignored --nocapture"]
fn prune_measure_steady_state_bytes_per_payment() {
    const PER_BLOCK: u64 = 10;
    let (blocks_n, at_n) = steady_state_read_points(MAX_REWIND_DEPTH);
    let (blocks_total, at) = (blocks_n, at_n as usize);
    assert!(at as u64 > MAX_REWIND_DEPTH, "the first read point {at} must be above the rewind depth {MAX_REWIND_DEPTH}: the window is full there");
    let started = std::time::Instant::now();
    let mut builder = fresh_state(ModelCheck::default());
    let blocks = payment_blocks(&mut builder, blocks_total, PER_BLOCK, 0);
    let mut empty_builder = fresh_state(ModelCheck::default());
    let empty = extend(&mut empty_builder, blocks_total, 90_000);
    let (on, empty_on) = (measured_run(&blocks, true, at), measured_run(&empty, true, at));
    let payments = ((blocks_total as usize - at) as u64 * PER_BLOCK) as f64;
    let m_on = extra_per_payment(&on, &empty_on, payments);
    let no_off = (0.0, 0.0, std::collections::BTreeMap::new());
    println!("PRUNE-MEASURE[steady]: {blocks_total} blocks x {PER_BLOCK} payments; block {at} -> {blocks_total} = {payments} payments, floor {} -> {}, rewind depth {MAX_REWIND_DEPTH}; {:?}", at as u64 - MAX_REWIND_DEPTH, blocks_total - MAX_REWIND_DEPTH, started.elapsed());
    print_measure("steady", &no_off, &m_on);
    println!("PRUNE-MEASURE[steady]: at block {blocks_total}: engine {} B / kept files {} B (pruning on); `off` column is not measured here", on.engine_b, on.files_b);
    // A payment kept for good costs its 271 B in the files plus its share of the block's own header, coinbase and lists.
    // (The empty baseline carries the blocks' own bytes, so the difference is the payments' records alone: 271.0.)
    assert!((m_on.1 - PRUNED_PAYMENT_BYTES as f64).abs() < 1.0, "files: {:.1} B a payment, expected the 271 B record", m_on.1);
    // The journals do not grow with the chain: the three journal tables add (almost) nothing once the window is full.
    for journal in ["agc_notes_journal", "agc_nullifiers_by_height", "agc_city_journal"] {
        let g = m_on.2.get(journal).copied().unwrap_or(0.0);
        assert!(g.abs() < 25.0, "{journal} still grows by {g:.1} B a payment with a full window and pruning on");
    }
}

/// **100,000 payments' worth of kept bytes**, from blocks of 10 payments whose proof bytes are one real-length proof (the stored bytes do not
/// depend on validity), written to disk whole and then pruned. Measures the files only (the engine's rows are the test above): the figure
/// `design.md` §9 quotes for what a pruned payment costs on disk, at a scale a chain test cannot reach through the note tree.
#[test]
#[ignore = "a measurement, minutes long: cargo test --release -p tari_core --lib prune_measure -- --ignored --nocapture"]
fn prune_measure_100k_payments_of_kept_files() {
    const BLOCKS: u64 = 10_000;
    const PER_BLOCK: u64 = 10;
    let mut s = fresh_state(ModelCheck::default());
    let one = payment_blocks(&mut s, 1, PER_BLOCK, 0).remove(0);
    let (header, body) = (one.header.clone(), one.body.clone());
    let dir = tempfile::tempdir().unwrap();
    let path = KeptBlockStore::dir_in(dir.path());
    let mut store = KeptBlockStore::in_directory(&path).unwrap();
    let whole = one.to_bytes().unwrap();
    let t0 = std::time::Instant::now();
    for h in 1..=BLOCKS {
        // Only the height differs: the kept store keys by it; pruning authenticates a block against ITS header, so every copy is the same block.
        store.put(h, &whole).unwrap();
    }
    let written = dir_bytes(&path);
    assert_eq!(header.height, 1);
    let mut pruned_bytes = 0u64;
    for h in 1..=BLOCKS {
        let record = prune_block_bytes(NET, &store.get(h).unwrap().unwrap()).unwrap();
        pruned_bytes += record.len() as u64;
        store.replace_with_pruned(h, &record).unwrap();
    }
    let after = dir_bytes(&path);
    let payments = BLOCKS * PER_BLOCK;
    println!(
        "PRUNE-MEASURE-100K: {payments} payments in {BLOCKS} blocks: whole {written} B ({:.1} B a payment), pruned {after} B ({:.1} B a payment, {:.1} B of it the payments' ids and statements), in {:?}",
        written as f64 / payments as f64,
        after as f64 / payments as f64,
        (PER_BLOCK * PRUNED_PAYMENT_BYTES as u64) as f64 / PER_BLOCK as f64,
        t0.elapsed()
    );
    assert_eq!(after, pruned_bytes);
    assert_eq!(body.payments.len() as u64, PER_BLOCK);
    assert!(after * 10 < written, "a pruned payment is a sixteenth of a whole one, headers and lists included");
}

/// **Story 13.12 (DW-636, second half): a floor above the peer's own tip is not believed.** A peer that CLAIMS `pruned_below` past its tip
/// would otherwise make this node skip it on a number no honest node can produce; the claim is ignored and the sync asks for headers.
#[tokio::test(flavor = "multi_thread")]
async fn a_floor_above_the_peers_tip_is_not_believed() {
    let dir = tempfile::tempdir().unwrap();
    let a = pruning_host(dir.path(), true);
    tokio::task::spawn_blocking({
        let a = a.clone();
        move || feed(&a, empty_chain())
    })
    .await
    .unwrap();
    let bdir = tempfile::tempdir().unwrap();
    let b = pruning_host(bdir.path(), false);
    let mut liar = PrunePeer::new(&a, true);
    let tip_height = liar.tip_claim().await.unwrap().unwrap().height;
    liar.lie = Some(tip_height + 1_000);
    let claim = liar.tip_claim().await.unwrap().unwrap();
    assert!(claim.pruned_below.unwrap() > claim.height);
    let e = AgcSynchronizer::new(b.clone()).sync_with_claim(&liar, Some(claim)).await.expect_err("it still cannot get blocks");
    assert!(liar.header_calls.load(std::sync::atomic::Ordering::SeqCst) > 0, "the lie did not stop the sync from asking: {e:?}");
    // A floor AT the tip is believable (a node may prune right up to its tip).
    let mut honest = PrunePeer::new(&a, true);
    honest.lie = Some(tip_height);
    let claim = honest.tip_claim().await.unwrap().unwrap();
    let e = AgcSynchronizer::new(b).sync_with_claim(&honest, Some(claim)).await.expect_err("refused");
    assert!(matches!(e, AgcSyncError::PrunedBelow(f) if f == tip_height), "{e:?}");
    assert_eq!(honest.header_calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

/// ⭐ **Story 21.8: what a payment status reads for a height.** A whole block at or above the floor is the block; one still whole BELOW a pruning
/// node's floor (the pruner has not reached it) is handed out as the record it would become, checked as pruning checks it and written nowhere; a
/// damaged one is not held; a record is a record.
#[test]
fn story_21_8_a_status_read_hands_out_a_record_below_the_floor_and_never_a_block_it_cannot_stand_behind() {
    use crate::chain_storage::{agc_selector::status_kept_checked, chain_model_driver::DrivenKept};
    let mut r = Rig::new(false);
    for b in &payment_chain()[..40] {
        r.apply(b);
    }
    let whole = payment_chain()[19].to_bytes().unwrap();
    let record = prune_block_bytes(NET, &whole).unwrap();
    assert_eq!(status_kept_checked(&r.s, &mut r.store, 20, false).unwrap(), DrivenKept::Whole(whole.clone()));
    assert_eq!(status_kept_checked(&r.s, &mut r.store, 20, true).unwrap(), DrivenKept::Pruned(record.clone()));
    assert!(matches!(r.store.get_kept(20).unwrap(), Kept::Full(_)), "nothing was written");
    assert_eq!(status_kept_checked(&r.s, &mut r.store, 41, true).unwrap(), DrivenKept::NotHeld, "above the tip");
    // A damaged body under an intact header: pruning would refuse it, so a status read below the floor holds nothing there.
    let header_len = whole.len() - AgcBlock::decode_header(&whole).unwrap().1.len();
    let mut damaged = whole.clone();
    damaged[header_len + 64 + 4 + 40] ^= 1;
    match &mut r.store {
        KeptBlockStore::Memory { blocks, .. } => {
            blocks.insert(20, damaged);
        },
        KeptBlockStore::Directory(_) => unreachable!("the rig keeps its blocks in memory"),
    }
    assert_eq!(status_kept_checked(&r.s, &mut r.store, 20, true).unwrap(), DrivenKept::NotHeld);
    // And a record already made is handed out as one, floor or no floor.
    r.store.replace_with_pruned(20, &record).unwrap();
    for below_floor in [false, true] {
        assert_eq!(status_kept_checked(&r.s, &mut r.store, 20, below_floor).unwrap(), DrivenKept::Pruned(record.clone()));
    }
}

/// **Story 21.8: what the HOST hands a status read below the floor.** An archive node hands out the whole block (it behaves as before); a pruning
/// node that finds a whole block still below its floor (a pruner backlog) hands out its record, and still serves no block there.
#[test]
fn story_21_8_the_host_hands_out_a_record_below_the_floor_only_when_it_prunes() {
    use crate::chain_storage::chain_model_driver::DrivenKept;
    const AT: u64 = 50;
    let whole = empty_chain()[AT as usize - 1].clone();
    let off_dir = tempfile::tempdir().unwrap();
    let off = pruning_host(off_dir.path(), false);
    feed(&off, &empty_chain()[..SHORT_TIP as usize]);
    assert_eq!(off.status_kept_at(AT).unwrap(), DrivenKept::Whole(whole.clone()));

    let on_dir = tempfile::tempdir().unwrap();
    let on = pruning_host(on_dir.path(), true);
    feed(&on, &empty_chain()[..SHORT_TIP as usize]);
    let kept = KeptBlockStore::dir_in(on_dir.path());
    std::fs::remove_file(kept.join(format!("{AT:020}.agcpruned"))).expect("the pruner made a record there");
    std::fs::write(kept.join(format!("{AT:020}.agcblock")), &whole).unwrap();
    assert_eq!(on.status_kept_at(AT).unwrap(), DrivenKept::Pruned(prune_block_bytes(NET, &whole).unwrap()));
    assert_eq!(on.block_bytes_at(AT).unwrap(), None);
}

/// A header is served from the front of its kept file. The block behind it is not read, however large the file is, and a header longer than the
/// first read is still read whole.
#[test]
fn a_header_read_takes_the_front_of_a_kept_block_and_not_the_whole_file() {
    use crate::chain_storage::agc_selector::{kept_header_checked, kept_header_front, HEADER_FRONT_BYTES};
    let dir = tempfile::tempdir().unwrap();
    let mut r = Rig::over(fresh_state(ModelCheck::default()), KeptBlockStore::in_directory(dir.path()).unwrap(), false);
    // A short chain of its own: every block costs a proof of work.
    let blocks = extend(&mut fresh_state(ModelCheck::default()), 3, 10);
    for b in &blocks {
        r.apply(b);
    }
    let whole = blocks[2].to_bytes().unwrap();
    let header = whole[..whole.len() - AgcBlock::decode_header(&whole).unwrap().1.len()].to_vec();
    // Bytes after the block stand for a large body: only the header is checked by a header read.
    let mut large = whole.clone();
    large.resize(1 << 20, 0);
    r.store.put(3, &large).unwrap();
    let (served, cost) = kept_header_checked(&r.s, &mut r.store, 3).unwrap().expect("held");
    assert_eq!(served, header);
    assert_eq!(cost, HEADER_FRONT_BYTES as u64, "the front, not the file");
    // A front that is not the chain's header serves nothing.
    r.store.put(3, &blocks[1].to_bytes().unwrap()).unwrap();
    assert_eq!(kept_header_checked(&r.s, &mut r.store, 3).unwrap(), None);
    assert_eq!(kept_header_checked(&r.s, &mut r.store, 4).unwrap(), None, "above the tip");

    // A header whose proof-of-work data does not fit the first read.
    let mut long = blocks[2].clone();
    long.header.pow.pow_data = tari_transaction_components::tari_proof_of_work::PowData::try_from(vec![7; 60_000]).unwrap();
    let mut bytes = long.to_bytes().unwrap();
    bytes.resize(1 << 20, 0);
    r.store.put(3, &bytes).unwrap();
    let (front, cost) = kept_header_front(&r.store, 3).unwrap().expect("held");
    let (read, _) = AgcBlock::decode_header(&front).expect("the whole header was read");
    assert_eq!(read.pow.pow_data.len(), 60_000);
    assert!(cost < 100 * 1024, "{cost}");
}
