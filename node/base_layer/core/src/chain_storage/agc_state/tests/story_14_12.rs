// Copyright 2026. The AggoraCoin Project
//
// Story 14.12 (D-815 §4): **each proof is checked once, and a block's proofs in parallel**, through the live chain state. The stand-in proof step stands for the
// verifier (the node's tests cannot prove); the real-proof differential is in `validation/payment/tests/story_14_12.rs`. ⛔ Nothing here may change a verdict:
// the parallel path blames the first failing POSITION in list order, a worker that dies is this node's fault and never lists a block, and a pool that cannot
// start is not a fault at all.
//   cd node && cargo test --release -p tari_core --lib story_14_12 -- --test-threads=1
use std::sync::{Arc, Mutex};

use super::*;
use crate::{
    agc_service::{
        junk_defence::Origin,
        mempool::AgcMempool,
        template::build_template,
    },
    validation::payment::{ProofMemory, TwoInputPayment},
};

/// One-at-a-time reference: forwards the single checks and keeps the trait's default `check_block_payments`.
struct Sequential(PaymentValidator);

impl PaymentCheck for Sequential {
    fn set_blocks_per_epoch(&mut self, n: u64) {
        self.0.set_blocks_per_epoch(n);
    }

    fn check(&mut self, tx: &PaymentTransaction, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        self.0.validate(tx, height, roots, nullifiers)
    }

    fn check_two_input(&mut self, tx: &TwoInputPayment, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        self.0.validate_two_input(tx, height, roots, nullifiers)
    }
}

fn state_with<V: PaymentCheck>(check: V) -> AgcChainState<V> {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), check, randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    extend(&mut s, 3, 10);
    s
}

fn honest_one<V: PaymentCheck>(s: &AgcChainState<V>, n: u64) -> PaymentTransaction {
    let height = s.tip_height().unwrap().unwrap() + 1;
    PaymentTransaction { epoch: phase1_math::epoch_at_height_in(height, EPOCH_LEN), ..payment(n, root_now(s)) }.sealed_standin()
}

fn honest_two<V: PaymentCheck>(s: &AgcChainState<V>, n: u64) -> TwoInputPayment {
    let height = s.tip_height().unwrap().unwrap() + 1;
    TwoInputPayment { epoch: phase1_math::epoch_at_height_in(height, EPOCH_LEN), ..two_input(n, root_now(s)) }.sealed_standin()
}

/// One proof byte changed in a scalar slot: canonical, so it passes the codec and is refused by the verifier.
fn bad_proof_one(mut tx: PaymentTransaction) -> PaymentTransaction {
    tx.proof[256 + 31] ^= 1;
    tx
}

fn bad_proof_two(mut tx: TwoInputPayment) -> TwoInputPayment {
    tx.proof[256 + 31] ^= 1;
    tx
}

/// A cheap failure: a root outside the window.
fn bad_root_one(mut tx: PaymentTransaction) -> PaymentTransaction {
    tx.root = small(0xDEAD);
    tx
}

fn bad_root_two(mut tx: TwoInputPayment) -> TwoInputPayment {
    tx.root = small(0xBEEF);
    tx
}

fn cb() -> CoinbaseOutput {
    CoinbaseOutput::new(small(77), tag(77)).expect("canonical pk")
}

/// Story 14.12 acceptance: a payment admitted to the pool, previewed in a template and applied in its block is verified ONCE and hit twice.
#[test]
fn story_14_12_a_payment_admitted_to_the_pool_is_not_checked_again_by_the_template_or_the_block() {
    let mut s = state_with(PaymentValidator::standin());
    let memory = s.proof_memory();
    let mut pool = AgcMempool::new(PaymentValidator::standin().with_memory(memory.clone()));
    let txs: Vec<PaymentTransaction> = (1..=3).map(|n| honest_one(&s, n)).collect();
    for tx in &txs {
        pool.submit(tx.clone(), &s).expect("admitted");
    }
    let admitted = memory.stats();
    assert_eq!((admitted.verified, admitted.hits), (3, 0), "one verification each, at admission");
    let template = build_template(&pool, &mut s, &cb(), 1_000).expect("a template");
    assert_eq!(template.payments.len(), 3);
    let after_template = memory.stats();
    assert_eq!((after_template.verified, after_template.hits), (3, 3), "the template's preview hit every payment");
    // The block those payments make, built WITHOUT a second preview, then applied.
    let b = build(&mut s, Build::unchecked(txs, 30));
    s.apply_block(&b).expect("applies");
    let end = memory.stats();
    assert_eq!((end.verified, end.hits), (3, 6), "verified once in total; hits twice per payment (template, apply)");
}

/// Jean's miss case: a block of payments the node never saw: every lookup misses and every proof is verified; the twin state, sharing the memory, hits all.
#[test]
fn story_14_12_a_never_relayed_block_misses_every_lookup() {
    let memory = ProofMemory::new();
    let mut a = state_with(PaymentValidator::standin().with_memory(memory.clone()).with_forced_workers(4));
    let mut twin = state_with(PaymentValidator::standin().with_memory(memory.clone()));
    let ones: Vec<PaymentTransaction> = (1..=6).map(|n| honest_one(&a, n)).collect();
    let twos: Vec<TwoInputPayment> = (1..=4).map(|n| honest_two(&a, 100 + n)).collect();
    let b = build(&mut a, Build::unchecked(ones, 31).with_two_input(twos));
    let bytes = b.to_bytes().expect("bytes");
    assert_eq!(memory.stats().verified, 0, "cold");
    a.apply_block_bytes(&bytes).expect("an honest block of never-relayed payments applies");
    let cold = memory.stats();
    assert_eq!((cold.verified, cold.hits, cold.misses, cold.inserted), (10, 0, 10, 10), "every lookup missed, every proof was checked");
    twin.apply_block_bytes(&bytes).expect("the twin applies the same bytes");
    let warm = memory.stats();
    assert_eq!((warm.verified, warm.hits), (10, 10), "the twin's lookups were all hits: nothing verified twice");
}

#[derive(Clone, Copy, Debug)]
enum Bad {
    Proof,
    Root,
}

/// One block of 3 one-input and 3 two-input payments (positions 0..6) with the given positions made bad.
fn block_with<V: PaymentCheck>(s: &mut AgcChainState<V>, bad: &[(usize, Bad)], seed: u64) -> (Vec<u8>, usize) {
    let mut ones: Vec<PaymentTransaction> = (0..3).map(|i| honest_one(s, seed * 10 + i)).collect();
    let mut twos: Vec<TwoInputPayment> = (0..3).map(|i| honest_two(s, seed * 10 + 5 + i)).collect();
    for &(p, kind) in bad {
        match (p < 3, kind) {
            (true, Bad::Proof) => ones[p] = bad_proof_one(ones[p].clone()),
            (true, Bad::Root) => ones[p] = bad_root_one(ones[p].clone()),
            (false, Bad::Proof) => twos[p - 3] = bad_proof_two(twos[p - 3].clone()),
            (false, Bad::Root) => twos[p - 3] = bad_root_two(twos[p - 3].clone()),
        }
    }
    let b = build(s, Build::unchecked(ones, seed).with_two_input(twos));
    (b.to_bytes().expect("bytes"), 3)
}

fn summary<V: PaymentCheck>(s: &AgcChainState<V>, r: &Result<AppliedBlock, AgcStateError>) -> String {
    match r {
        Ok(_) => "ok".to_string(),
        Err(e) => format!("{e:?} | block's {} | node's {} | blamed {:?} | listed {}", e.is_the_blocks_fault(), e.is_this_nodes_fault(), s.blamed_payment(e, 3, 3), s.bad_blocks().len()),
    }
}

/// The differential on the state machine: for every pair i < j over a block of both lists, any mix of a cheap failure and a bad proof, 4 forced workers, the
/// parallel path and the one-at-a-time path return the same `AgcStateError`, the same classification, the same blamed index and the same bad-block list.
#[test]
fn story_14_12_parallel_equals_sequential_on_blocks_with_two_bad_payments() {
    let mut par = state_with(PaymentValidator::standin().with_forced_workers(4));
    let mut seq = state_with(Sequential(PaymentValidator::standin()));
    let mut seed = 200u64;
    let mut scenarios: Vec<Vec<(usize, Bad)>> = vec![vec![]];
    for i in 0..6 {
        for ki in [Bad::Proof, Bad::Root] {
            scenarios.push(vec![(i, ki)]);
            for j in (i + 1)..6 {
                for kj in [Bad::Proof, Bad::Root] {
                    scenarios.push(vec![(i, ki), (j, kj)]);
                }
            }
        }
    }
    assert_eq!(scenarios.len(), 1 + 12 + 4 * 15);
    for bad in scenarios {
        seed += 1;
        let (bytes, _) = block_with(&mut par, &bad, seed);
        let (bytes_seq, _) = block_with(&mut seq, &bad, seed);
        assert_eq!(bytes, bytes_seq, "the two states build the same block");
        let got = par.apply_block_bytes(&bytes);
        let want = seq.apply_block_bytes(&bytes);
        assert_eq!(summary(&par, &got), summary(&seq, &want), "bad positions {bad:?}");
        if let Some(&(first, _)) = bad.first() {
            // Blamed: the first bad position in list order, one-input list first.
            match got.as_ref().expect_err("a bad block is refused") {
                AgcStateError::Payment { index, .. } => assert_eq!(*index, first, "{bad:?}"),
                AgcStateError::TwoInputPayment { index, .. } => assert_eq!(*index + 3, first, "{bad:?}"),
                e => panic!("{bad:?}: {e:?}"),
            }
        }
    }
}

/// A worker that dies leaves the block unjudged: this node's fault, never listed, the host thread does not unwind; the same bytes apply once it is switched off.
#[test]
fn story_14_12_a_worker_that_dies_never_lists_the_block() {
    let on = Arc::new(Mutex::new(None));
    let mut s = state_with(PaymentValidator::panicking(on.clone()).with_forced_workers(4));
    let ones: Vec<PaymentTransaction> = (1..=8).map(|n| honest_one(&s, n)).collect();
    *on.lock().unwrap() = Some(ones[5].proof.clone());
    let b = build(&mut s, Build::unchecked(ones, 40));
    let bytes = b.to_bytes().expect("bytes");
    let e = s.apply_block_bytes(&bytes).expect_err("the verification of position 5 never completed");
    assert!(matches!(&e, AgcStateError::Payment { index: 5, reason: RejectReason::VerifierUnavailable(_) }), "{e:?}");
    assert!(e.is_this_nodes_fault() && !e.is_the_blocks_fault(), "{e:?}");
    assert_eq!(s.blamed_payment(&e, 8, 0), None, "a template keeps the payment");
    assert_eq!(s.bad_blocks().len(), 0, "never listed");
    *on.lock().unwrap() = None;
    s.apply_block_bytes(&bytes).expect("the same bytes apply once the worker no longer dies");
}

/// A pool that cannot start is no fault at all: the jobs run on the calling thread and the verdict is exact.
#[test]
fn story_14_12_a_pool_that_cannot_start_judges_exactly() {
    let mut s = state_with(PaymentValidator::standin().with_failing_spawns());
    let ones: Vec<PaymentTransaction> = (1..=8).map(|n| honest_one(&s, n)).collect();
    let b = build(&mut s, Build::unchecked(ones.clone(), 41));
    s.apply_block_bytes(&b.to_bytes().unwrap()).expect("an honest block applies");
    let mut ones: Vec<PaymentTransaction> = (21..=28).map(|n| honest_one(&s, n)).collect();
    ones[3] = bad_proof_one(ones[3].clone());
    let b = build(&mut s, Build::unchecked(ones, 42));
    let e = s.apply_block_bytes(&b.to_bytes().unwrap()).expect_err("a bad proof");
    assert!(matches!(&e, AgcStateError::Payment { index: 3, reason: RejectReason::ProofVerificationFailed }), "{e:?}");
    assert!(e.is_the_blocks_fault() && !e.is_this_nodes_fault());
    assert_eq!(s.bad_blocks().len(), 1);
}

/// Position decides, not kind: a fault at i before a bad proof at j is the NODE's (H-1: no guess about j), and a bad proof at i before a fault at j is the
/// BLOCK's, listed (the one-at-a-time path returns i before reaching j).
#[test]
fn story_14_12_a_fault_before_a_bad_proof_is_the_nodes_and_a_bad_proof_before_a_fault_is_the_blocks() {
    let on = Arc::new(Mutex::new(None));
    let mut s = state_with(PaymentValidator::faulting_on(on.clone()).with_forced_workers(4));
    // Fault at 2, bad proof at 4.
    let mut ones: Vec<PaymentTransaction> = (1..=6).map(|n| honest_one(&s, n)).collect();
    *on.lock().unwrap() = Some(ones[2].proof.clone());
    ones[4] = bad_proof_one(ones[4].clone());
    let b = build(&mut s, Build::unchecked(ones, 50));
    let e = s.apply_block_bytes(&b.to_bytes().unwrap()).expect_err("a fault");
    assert!(matches!(&e, AgcStateError::Payment { index: 2, reason: RejectReason::VerifierUnavailable(_) }), "{e:?}");
    assert!(e.is_this_nodes_fault() && !e.is_the_blocks_fault());
    assert_eq!(s.bad_blocks().len(), 0);
    // Bad proof at 1, fault at 3.
    let mut ones: Vec<PaymentTransaction> = (11..=16).map(|n| honest_one(&s, n)).collect();
    *on.lock().unwrap() = Some(ones[3].proof.clone());
    ones[1] = bad_proof_one(ones[1].clone());
    let b = build(&mut s, Build::unchecked(ones, 51));
    let e = s.apply_block_bytes(&b.to_bytes().unwrap()).expect_err("a bad proof");
    assert!(matches!(&e, AgcStateError::Payment { index: 1, reason: RejectReason::ProofVerificationFailed }), "{e:?}");
    assert!(e.is_the_blocks_fault() && !e.is_this_nodes_fault());
    assert_eq!(s.bad_blocks().len(), 1, "listed");
}

/// A hit at admission still asks the junk gate, and the refund puts the token back exactly as for a verified pass: the sender's standing after a hit equals
/// its standing after a verified pass.
#[test]
fn story_14_12_a_hit_at_admission_keeps_the_junk_charge_unchanged() {
    use std::{cell::Cell, rc::Rc};
    struct Gated {
        inner: PaymentValidator,
        asked: Rc<Cell<usize>>,
    }
    impl PaymentCheck for Gated {
        fn set_blocks_per_epoch(&mut self, n: u64) {
            self.inner.set_blocks_per_epoch(n);
        }

        fn check(&mut self, tx: &PaymentTransaction, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
            self.inner.validate(tx, height, roots, nullifiers)
        }

        fn check_gated(
            &mut self,
            tx: &PaymentTransaction,
            height: u64,
            roots: &RootWindow,
            nullifiers: &NullifierSet,
            gate: &mut dyn FnMut() -> bool,
        ) -> Result<(), GatedReject> {
            let asked = self.asked.clone();
            self.inner.validate_gated(tx, height, roots, nullifiers, &mut || {
                asked.set(asked.get() + 1);
                gate()
            })
        }

        fn check_two_input(&mut self, tx: &TwoInputPayment, height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
            self.inner.validate_two_input(tx, height, roots, nullifiers)
        }
    }
    let s = state_with(PaymentValidator::standin());
    let memory = s.proof_memory();
    let (asked_a, asked_b) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let mut pool_a = AgcMempool::new(Gated { inner: PaymentValidator::standin().with_memory(memory.clone()), asked: asked_a.clone() });
    let mut pool_b = AgcMempool::new(Gated { inner: PaymentValidator::standin().with_memory(memory.clone()), asked: asked_b.clone() });
    let peer = Origin::Peer(vec![9u8]);
    let tx = honest_one(&s, 1);
    let first = pool_a.submit_from(&peer, tx.clone(), &s, 1_000);
    first.result.expect("admitted");
    assert_eq!(memory.stats().verified, 1);
    let second = pool_b.submit_from(&peer, tx.clone(), &s, 1_000);
    second.result.expect("admitted again by the other pool, from the memory");
    assert_eq!((memory.stats().verified, memory.stats().hits), (1, 1), "the second admission was a hit");
    assert_eq!((asked_a.get(), asked_b.get()), (1, 1), "a hit still asks the gate");
    assert_eq!(pool_a.defence().score_of(&vec![9u8]), pool_b.defence().score_of(&vec![9u8]));
    assert_eq!(pool_a.defence().is_graduated(&vec![9u8]), pool_b.defence().is_graduated(&vec![9u8]));
    assert_eq!(pool_a.defence().tracked_peers(), pool_b.defence().tracked_peers());
    // The token came back in both: the sender can be admitted exactly as many more times in either pool.
    for pool in [&mut pool_a, &mut pool_b] {
        for n in 2..=6 {
            let tx = honest_one(&s, n);
            pool.submit_from(&peer, tx, &s, 1_000).result.expect("the budget is intact");
        }
    }
}

/// The host builds the pool's validator on the state's memory (one memory, two users): driven through the very function the host calls
/// (`agc_selector::pool_on_states_memory`), by behaviour: a payment admitted to THAT pool is a hit when the state checks it, and costs no second verification.
#[test]
fn story_14_12_the_host_gives_the_pool_the_states_memory() {
    let mut s = state_with(PaymentValidator::standin());
    let mut pool = crate::chain_storage::agc_selector::pool_on_states_memory(PaymentValidator::standin(), &s, None);
    let tx = honest_one(&s, 1);
    pool.submit_from(&Origin::Peer(vec![9u8]), tx.clone(), &s, 1_000).result.expect("admitted");
    let admitted = s.proof_memory().stats();
    assert_eq!((admitted.verified, admitted.hits), (1, 0), "the pool's admission verified once, in the state's memory");
    let b = build(&mut s, Build::unchecked(vec![tx], 70));
    s.apply_block_bytes(&b.to_bytes().expect("bytes")).expect("applies");
    let applied = s.proof_memory().stats();
    assert_eq!((applied.verified, applied.hits), (1, 1), "the block's check was a hit: no second verification");
}

/// Hits and misses INTERLEAVED in one block: the payments the pool admitted are hits, the rest are checked in parallel, and a bad proof among the misses is blamed by
/// its list position (not by arrival order, and not displaced by the hits around it).
#[test]
fn story_14_12_a_block_of_hits_and_misses_blames_the_first_bad_position() {
    let mut s = state_with(PaymentValidator::standin().with_forced_workers(4));
    let memory = s.proof_memory();
    let mut pool = crate::chain_storage::agc_selector::pool_on_states_memory(PaymentValidator::standin(), &s, None);
    let mut ones: Vec<PaymentTransaction> = (1..=6).map(|n| honest_one(&s, n)).collect();
    for i in [0usize, 2, 4] {
        pool.submit_from(&Origin::Peer(vec![9u8]), ones[i].clone(), &s, 1_000).result.expect("admitted: a hit later");
    }
    ones[3] = bad_proof_one(ones[3].clone());
    ones[5] = bad_proof_one(ones[5].clone());
    let before = memory.stats();
    let b = build(&mut s, Build::unchecked(ones, 80));
    let e = s.apply_block_bytes(&b.to_bytes().expect("bytes")).expect_err("positions 3 and 5 are bad");
    assert!(matches!(&e, AgcStateError::Payment { index: 3, reason: RejectReason::ProofVerificationFailed }), "{e:?}");
    assert!(e.is_the_blocks_fault() && !e.is_this_nodes_fault());
    assert_eq!(memory.stats().hits - before.hits, 3, "the three admitted payments were hits");
    assert_eq!(s.bad_blocks().len(), 1, "listed");
}

/// A verifier panic on the INLINE path (3 misses, no knobs) is contained: this node's fault, never listed, and the host thread does not unwind.
#[test]
fn story_14_12_a_panic_on_the_inline_block_path_never_lists_the_block() {
    let on = Arc::new(Mutex::new(None));
    let mut s = state_with(PaymentValidator::panicking(on.clone()));
    let ones: Vec<PaymentTransaction> = (1..=3).map(|n| honest_one(&s, n)).collect();
    *on.lock().unwrap() = Some(ones[1].proof.clone());
    let b = build(&mut s, Build::unchecked(ones, 60));
    let bytes = b.to_bytes().expect("bytes");
    let e = s.apply_block_bytes(&bytes).expect_err("position 1 faulted");
    assert!(matches!(&e, AgcStateError::Payment { index: 1, reason: RejectReason::VerifierUnavailable(_) }), "{e:?}");
    assert!(e.is_this_nodes_fault() && !e.is_the_blocks_fault());
    assert_eq!(s.bad_blocks().len(), 0);
    *on.lock().unwrap() = None;
    s.apply_block_bytes(&bytes).expect("applies once the verifier no longer panics");
}
