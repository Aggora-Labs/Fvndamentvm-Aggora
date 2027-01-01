// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c: the tests of the mempool, the relay, the view tags, the template and the coinbase on the live path, and of the
// three obligations D-53 passed down (the bad-block list, the policy for a reorg deeper than the floor, the reorg caller that
// restores the old branch). They live beside `AgcChainState`'s own tests because they reuse its fixtures (`ModelCheck`, `build`,
// `extend`, `two_states_sharing`, the real-proof helpers): one fixture set, not two.
//
// Names: `agc_mempool_*` are selected by `cargo test -p tari_core mempool`, `agc_relay_*` by `... agc_relay`; the rest start
// `agc_state_` or `agc_service_`, one test per row of the story's I/O matrix and per acceptance criterion.
use super::*;
use crate::{
    agc_service::{
        build_template,
        max_ids_per_fetch,
        max_payments_per_block,
        rebuild_block,
        salted_short_id,
        serve_fetch,
        view_tags_of,
        AgcCompactBlock,
        AgcMempool,
        AgcMempoolError,
        AgcMinerConfig,
        AnnouncedBlock,
        FetchByShortIds,
        FetchedPayments,
        MinerConfigError,
        MAX_TEMPLATE_DROPS,
        RelayError,
        RelayPeer,
        ShortId,
        ViewTagError,
        MAX_RELAY_FETCH_ROUNDS,
        SHORT_ID_BYTES,
    },
    chain_storage::notes::MAX_VIEW_TAG_RANGE,
    validation::payment::{AnyPayment, MempoolRejectReason, PaymentValidator, DEFAULT_MEMPOOL_MAX_BYTES},
};

// ---- fixtures ---------------------------------------------------------------------------------------------------------------

/// A payment with the real wire size (a 6,528 B proof placeholder: `ModelCheck` never reads a proof) and the given fee.
fn sized(n: u64, root: Field, fee: u64) -> PaymentTransaction {
    PaymentTransaction { fee, proof: proof_of(0), ..payment(n, root) }
}

fn with_fee(n: u64, root: Field, fee: u64) -> PaymentTransaction {
    PaymentTransaction { fee, ..payment(n, root) }
}

fn one_size() -> u128 {
    u128::from(payment(0, [0u8; 32]).wire_size())
}

/// Mines the block for a template: the header over the previewed roots, a real proof of work.
fn mine_block<V: PaymentCheck>(
    s: &AgcChainState<V>,
    payments: Vec<PaymentTransaction>,
    cb: CoinbaseOutput,
    note_root: Field,
    body_root: FixedHash,
) -> AgcBlock {
    let mut header = header_for(s, note_root, body_root);
    mine(&mut header, false);
    AgcBlock { header, body: AgcBlockBody { coinbase: Some(cb), payments, ..Default::default() } }
}

// ===============================================================================================================================
// The mempool in the node's service
// ===============================================================================================================================

/// Matrix row "Valid payment submitted": admitted into the node's mempool.
#[test]
fn agc_mempool_a_valid_payment_is_accepted_into_the_nodes_mempool() {
    let check = ModelCheck::default();
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let mut pool = AgcMempool::new(check.clone());
    let p = payment(1, root_now(&s));
    let outcome = pool.submit(p.clone(), &s).expect("accepted");
    assert!(outcome.evicted.is_empty());
    assert_eq!(pool.len(), 1);
    assert_eq!(pool.get(&p.short_id()).map(|t| t.nullifier), Some(p.nullifier));
    assert_eq!(check.calls.get(), 1, "one payment check");
}

/// Matrix row "Valid payment submitted", with a stand-in proof of its statement (Story 14.8; the real verifier takes real payments in `tests/story_14_8.rs`): a real payment is accepted, and a forged one (a ciphertext
/// its proof's digest does not cover) is refused by name and never pooled.
#[test]
fn agc_mempool_a_genuine_payment_is_accepted_and_a_forged_one_is_refused_before_it_is_pooled() {
    use super::standin::{build_with_pk, miner, spend_coinbase, standin_state};
    let mut s = standin_state();
    s.apply_genesis().unwrap();
    let (sk1, pk1) = miner(1);
    let b = build_with_pk(&mut s, pk1, Vec::new());
    s.apply_block(&b).unwrap();
    for _ in 0..2 {
        let b = build_with_pk(&mut s, small(1), Vec::new());
        s.apply_block(&b).unwrap();
    }
    let genuine = spend_coinbase(&s, sk1, 1, 0, 1);
    let mut pool = AgcMempool::new(PaymentValidator::standin());

    let mut forged = genuine.clone();
    forged.carried.ct1[0] ^= 0xFF;
    match pool.submit(forged, &s) {
        Err(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed)) => {},
        other => panic!("a forged payment must be refused by name, got {other:?}"),
    }
    assert!(pool.is_empty(), "a refused payment is never pooled");

    pool.submit(genuine.clone(), &s).expect("a genuine payment is accepted");
    assert_eq!(pool.len(), 1);
    assert!(pool.get(&genuine.short_id()).is_some());
}

/// A payment the payment check refuses is refused with the check's own reason and changes nothing.
#[test]
fn agc_mempool_a_payment_the_check_refuses_is_not_pooled_and_keeps_its_reason() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let mut pool = AgcMempool::new(ModelCheck::default());
    match pool.submit(payment(1, small(424_242)), &s) {
        Err(AgcMempoolError::Rejected(RejectReason::RootNotInWindow)) => {},
        other => panic!("a root outside the window must be refused by name, got {other:?}"),
    }
    assert!(pool.is_empty());
}

/// "Cheap before expensive": a second payment with a pending nullifier is refused **before** the payment check runs, and the
/// first keeps its slot (no replace-by-fee).
#[test]
fn agc_mempool_a_nullifier_conflict_is_refused_before_any_payment_check_and_the_first_keeps_its_slot() {
    let check = ModelCheck::default();
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let mut pool = AgcMempool::new(check.clone());
    pool.submit(with_fee(1, root, 10_000), &s).unwrap();
    let calls = check.calls.get();
    match pool.submit(with_fee(1, root, 99_000_000), &s) {
        Err(AgcMempoolError::Pool(MempoolRejectReason::NullifierConflict)) => {},
        other => panic!("a nullifier conflict must be refused by name, got {other:?}"),
    }
    assert_eq!(check.calls.get(), calls, "no payment check was paid for the conflicting payment");
    assert_eq!(pool.get(&payment(1, root).short_id()).map(|t| t.fee), Some(10_000), "the first keeps its slot");
}

/// Matrix row "Mempool full": over the byte limit, the lowest fee-per-byte is evicted first; a newcomer cheaper than every
/// incumbent is refused **before** the payment check.
#[test]
fn agc_mempool_a_full_pool_evicts_the_lowest_fee_per_byte_first() {
    let check = ModelCheck::default();
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let mut pool = AgcMempool::with_byte_limit(check.clone(), one_size() * 2);
    pool.submit(with_fee(1, root, 10_000), &s).unwrap();
    pool.submit(with_fee(2, root, 20_000), &s).unwrap();
    let evicted = pool.submit(with_fee(3, root, 30_000), &s).unwrap().evicted;
    assert_eq!(evicted, vec![payment(1, root).short_id()], "the lowest fee-per-byte went first");
    assert!(pool.get(&payment(1, root).short_id()).is_none());
    assert!(pool.get(&payment(2, root).short_id()).is_some() && pool.get(&payment(3, root).short_id()).is_some());
    assert_eq!(pool.pool().total_bytes(), one_size() * 2);

    let calls = check.calls.get();
    match pool.submit(with_fee(4, root, 5_000), &s) {
        Err(AgcMempoolError::Pool(MempoolRejectReason::MempoolFull)) => {},
        other => panic!("a newcomer cheaper than every incumbent is refused by name, got {other:?}"),
    }
    assert_eq!(check.calls.get(), calls, "the full pool refused it before the payment check");
}

/// DW-116: a mempool built by default has a finite byte limit; there is no constructor that leaves it out.
#[test]
fn agc_mempool_is_never_unlimited_by_default() {
    let pool = AgcMempool::new(ModelCheck::default());
    assert_eq!(pool.pool().max_bytes(), DEFAULT_MEMPOOL_MAX_BYTES);
    assert!(pool.pool().max_bytes() < phase1_math::BLOCK_CEILING_BYTES, "a hobbyist box holds it by construction");
}

/// Matrix row "Stale entry": a payment whose nullifier was mined is dropped by `revalidate` on the next block, and the rest stay.
#[test]
fn agc_mempool_a_stale_entry_is_dropped_on_the_next_block_and_the_rest_stay() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let mut pool = AgcMempool::new(ModelCheck::default());
    let (p1, p2) = (payment(1, root), payment(2, root));
    pool.submit(p1.clone(), &s).unwrap();
    pool.submit(p2.clone(), &s).unwrap();
    let block = build(&mut s, Build::new(vec![p1.clone()], 50));
    s.apply_block(&block).unwrap();
    let dropped = pool.on_block_applied(&s).unwrap();
    assert_eq!(dropped, vec![p1.nullifier], "the mined payment, and only it");
    assert!(pool.get(&p1.short_id()).is_none() && pool.get(&p2.short_id()).is_some());
    assert_eq!(pool.len(), 1);
}

/// Matrix row "Stale entry", on a **reorg**: a pooled payment whose nullifier the new chain mined is dropped, and the abandoned
/// block's payments that are valid on the new chain go back into the pool.
#[test]
fn agc_mempool_a_reorg_drops_what_the_new_chain_mined_and_offers_the_abandoned_blocks_payments_back() {
    let (mut x, mut y, _) = two_states_sharing(4);
    let root = root_now(&x);
    let (p, q) = (payment(1, root), payment(2, root));
    let a5 = build(&mut x, Build::new(vec![p.clone()], 300));
    x.apply_block(&a5).unwrap();
    let b5 = build(&mut y, Build::new(vec![q.clone()], 400));
    y.apply_block(&b5).unwrap();
    let mut pool = AgcMempool::new(ModelCheck::default());
    pool.submit(q.clone(), &x).expect("q is valid on the old chain");

    reorg_in_tests(&mut x, 4, std::slice::from_ref(&b5)).unwrap();
    let report = pool.on_reorg(&x, std::slice::from_ref(&a5)).unwrap();
    assert_eq!(report.dropped_stale, vec![q.nullifier], "the new chain mined q");
    assert_eq!((report.readded, report.skipped, report.truncated), (1, 0, false));
    assert!(pool.get(&p.short_id()).is_some(), "p was in the abandoned block and is valid again");
    assert!(pool.get(&q.short_id()).is_none());
}

/// Story 3.3c: `on_reorg_bytes` (what the host calls after a reorg, with the old branch as bytes) does what `on_reorg` does, and a block
/// that does not decode is skipped. ⚠️ The host's own `revalidate_after_reorg` runs the real `PaymentValidator`, which cannot admit the
/// synthetic payments these tests use, so the host-thread reorg path is covered here through the pool, not through a real host.
#[test]
fn agc_mempool_on_reorg_bytes_matches_on_reorg_and_skips_a_block_that_does_not_decode() {
    let (mut x, mut y, _) = two_states_sharing(4);
    let root = root_now(&x);
    let (p, q) = (payment(1, root), payment(2, root));
    let a5 = build(&mut x, Build::new(vec![p.clone()], 300));
    x.apply_block(&a5).unwrap();
    let b5 = build(&mut y, Build::new(vec![q.clone()], 400));
    y.apply_block(&b5).unwrap();
    let mut pool = AgcMempool::new(ModelCheck::default());
    pool.submit(q.clone(), &x).expect("q is valid on the old chain");
    reorg_in_tests(&mut x, 4, std::slice::from_ref(&b5)).unwrap();
    let abandoned = vec![vec![1u8, 2, 3], a5.to_bytes().unwrap()];
    let report = pool.on_reorg_bytes(&x, &abandoned).unwrap();
    assert_eq!(report.dropped_stale, vec![q.nullifier]);
    assert_eq!((report.readded, report.skipped, report.truncated), (1, 0, false));
    assert!(pool.get(&p.short_id()).is_some() && pool.get(&q.short_id()).is_none());
}

// ===============================================================================================================================
// Relay (Story 2.6c; re-keyed on the TRANSACTION id and salted by Story 4.7, D-815 §2)
// ===============================================================================================================================

/// The salted short id of `p` under `announce`'s key: what the announcement names it by.
fn sid(announce: &AgcCompactBlock, p: &PaymentTransaction) -> ShortId {
    salted_short_id(NET, &announce.key(NET), &p.transaction_id_for_network(NET).unwrap())
}

/// A peer that serves from the block it announced, and records every request it is sent.
struct LocalPeer<'a> {
    announced: &'a AnnouncedBlock,
    requests: Vec<Vec<ShortId>>,
}

impl RelayPeer for LocalPeer<'_> {
    fn fetch(&mut self, request: &FetchByShortIds) -> Result<FetchedPayments, RelayError> {
        self.requests.push(request.short_ids.clone());
        serve_fetch(self.announced, request)
    }
}

/// A peer that answers every request with the same payments.
struct ScriptedPeer {
    answer: Vec<AnyPayment>,
    requests: Vec<Vec<ShortId>>,
}

impl RelayPeer for ScriptedPeer {
    fn fetch(&mut self, request: &FetchByShortIds) -> Result<FetchedPayments, RelayError> {
        self.requests.push(request.short_ids.clone());
        Ok(FetchedPayments { found: self.answer.clone() })
    }
}

/// Two nodes on one chain: `x` mines, `y` receives. Both hold `p1`, `p2` in their pools unless a test removes one.
struct Pair {
    x: AgcChainState<ModelCheck>,
    y: AgcChainState<ModelCheck>,
    px: AgcMempool<ModelCheck>,
    py: AgcMempool<ModelCheck>,
    p1: PaymentTransaction,
    p2: PaymentTransaction,
}

fn pair() -> Pair {
    let (x, y, _) = two_states_sharing(4);
    let root = root_now(&x);
    let (p1, p2) = (payment(1, root), payment(2, root));
    let (mut px, mut py) = (AgcMempool::new(ModelCheck::default()), AgcMempool::new(ModelCheck::default()));
    for p in [&p1, &p2] {
        px.submit(p.clone(), &x).unwrap();
    }
    py.submit(p1.clone(), &y).unwrap();
    py.submit(p2.clone(), &y).unwrap();
    Pair { x, y, px, py, p1, p2 }
}

/// `x` builds the template from its pool, mines it, applies it, and announces it: the block, its announcement, and the
/// block as `x` will serve it.
fn mine_and_announce(pair: &mut Pair) -> (AgcBlock, AgcCompactBlock, AnnouncedBlock) {
    let cb = CoinbaseOutput::new(small(700), tag(700)).unwrap();
    let t = build_template(&pair.px, &mut pair.x, &cb, 1_000).expect("template");
    assert_eq!(t.payments.len(), 2);
    let block = mine_block(&pair.x, t.payments.clone(), cb, t.preview.note_root, t.preview.body_root);
    pair.x.apply_block(&block).expect("x applies its own block");
    pair.px.on_block_applied(&pair.x).unwrap();
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    (block.clone(), announce, AnnouncedBlock::new(block, NET, 0).unwrap())
}

fn same_block(a: &AgcBlock, b: &AgcBlock) {
    assert_eq!(a.hash_for_network(NET), b.hash_for_network(NET));
    let ids = |blk: &AgcBlock| blk.body.payments.iter().map(PaymentTransaction::short_id).collect::<Vec<_>>();
    assert_eq!(ids(a), ids(b));
}

/// **The two-node relay test**, matrix rows "Block announced" and "Missing transaction": an in-process pair; a block announced
/// and rebuilt from short ids with no body fetched; then a block announced to a node that lacks one payment, and exactly that
/// payment fetched. Both rebuilt blocks apply, and the receiver ends byte for byte where the miner is.
#[test]
fn agc_relay_two_nodes_in_process_a_block_is_announced_rebuilt_from_short_ids_and_a_missing_payment_is_fetched() {
    // Block announced: the peer already holds every transaction.
    let mut pair = pair();
    let (block, announce, announced) = mine_and_announce(&mut pair);
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    let report = rebuild_block(&announce, &pair.py, &mut peer, NET).expect("rebuilt");
    assert!(peer.requests.is_empty(), "no body was fetched: the receiver held every payment");
    assert_eq!((report.from_mempool, report.fetched, report.fetch_rounds), (2, 0, 0));
    same_block(&report.block, &block);
    pair.y.apply_block(&report.block).expect("the rebuilt block applies");
    assert_eq!(pair.x.tip().unwrap(), pair.y.tip().unwrap());
    assert_same_rows(&pair.x.snapshot().unwrap(), &pair.y.snapshot().unwrap(), "the receiver is where the miner is");

    // Missing transaction: the receiver lacks p2; exactly that one is fetched.
    let mut pair = pair_without_p2_on_receiver();
    let (block, announce, announced) = mine_and_announce(&mut pair);
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    let report = rebuild_block(&announce, &pair.py, &mut peer, NET).expect("rebuilt");
    assert_eq!(peer.requests, vec![vec![sid(&announce, &pair.p2)]], "exactly the missing payment, in one request");
    assert_eq!((report.from_mempool, report.fetched, report.fetch_rounds), (1, 1, 1));
    same_block(&report.block, &block);
    pair.y.apply_block(&report.block).expect("the rebuilt block applies");
    assert_same_rows(&pair.x.snapshot().unwrap(), &pair.y.snapshot().unwrap(), "the receiver is where the miner is");
}

/// Story 2.18: a block's Mechanism 3 items are in no pool a receiver could rebuild them from, so the announcement carries them in
/// full (the three lists' wire bytes) and the rebuild checks them against the header's `body_root` like the payments. A tampered
/// item list cannot be repaired by any fetch.
#[test]
fn agc_relay_an_announcement_carries_the_blocks_items_in_full_and_a_tampered_list_fails_body_root() {
    use crate::{
        blocks::agc_block::{decode_lists, StageAction},
        chain_storage::awards::{SignedAward, SignedCancel},
    };
    let mut pair = pair();
    let (mut block, _, _) = mine_and_announce(&mut pair);
    let award = SignedAward {
        terms: phase1_math::AwardTerms {
            code: [1; 32],
            city: 5,
            total: 10,
            schedule: vec![5000, 10_000],
            commitment: [2; 32],
            expiry_epoch: 6,
        },
        signature: [3; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
    };
    let cancel = SignedCancel {
        terms: phase1_math::CancelTerms { code: [4; 32], city: 5, commitment: [2; 32] },
        signature: [5; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
    };
    block.body.awards = vec![award.clone()];
    block.body.cancels = vec![cancel.clone()];
    block.body.stage_actions = vec![StageAction::Release { c: [2; 32], k_i: [6; 32], bps: 5000 }];
    block.header.body_root = block.body.body_root_for_network(NET, 0).unwrap();
    let announced = AnnouncedBlock::new(block.clone(), NET, 0).unwrap();
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    assert_eq!(
        announce.items.len(),
        block.body.awards_encoded_len() + block.body.stage_actions_encoded_len() + block.body.cancels_encoded_len() + block.body.foundation_encoded_len() + block.body.term_encoded_len()
    );
    assert_eq!(AgcCompactBlock::from_bytes(&announce.to_bytes().unwrap()).unwrap(), announce, "the announcement round-trips");
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    let report = rebuild_block(&announce, &pair.py, &mut peer, NET).expect("rebuilt, items and all");
    same_block(&report.block, &block);
    assert_eq!(report.block.body.awards, vec![award]);
    assert_eq!(report.block.body.cancels, vec![cancel]);
    assert_eq!(report.block.body.stage_actions, block.body.stage_actions);
    // Story 4.7: an item list that does not decode is no longer refused by the announcement's bytes (nothing is decoded before the header is
    // checked): it is refused by name at the rebuild's decode, before any lookup. One that decodes but is not the block's fails body_root.
    let mut garbage = announce.clone();
    garbage.items = vec![0xFF; 5];
    assert_eq!(AgcCompactBlock::from_bytes(&garbage.to_bytes().unwrap()).unwrap(), garbage, "the bytes alone decode no item");
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    assert!(matches!(rebuild_block(&garbage, &pair.py, &mut peer, NET), Err(RelayError::Block(_))));
    assert!(peer.requests.is_empty(), "refused before a single ask");
    let mut forged = announce.clone();
    let (mut a, st, c, f, t) = decode_lists(&forged.items).unwrap();
    a[0].terms.total += 1;
    forged.items = crate::blocks::agc_block::encode_lists(&a, &st, &c, &f, &t).unwrap();
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    assert_eq!(rebuild_block(&forged, &pair.py, &mut peer, NET).err(), Some(RelayError::BodyRootMismatch));
}

/// **Story 8.7d (D-206): a block with a non-empty Foundation list survives announce and rebuild.** The announcement carries the fourth list
/// in `items`, the receiver rebuilds the same block (same hash, so `body_root` holds), and a tampered Foundation payment in the announcement
/// is `BodyRootMismatch`, as a tampered award is.
#[test]
fn agc_relay_an_announcement_carries_the_foundation_list_and_a_tampered_payment_fails_body_root() {
    let mut pair = pair();
    let (mut block, _, _) = mine_and_announce(&mut pair);
    let payment = crate::chain_storage::foundation::FoundationPayment {
        seq: 0,
        amount: phase1_math::COIN as u64,
        pk: small(5),
        tag_field: tag(5),
        purpose: b"Lagos translation of the wallet guide".to_vec(),
        fee: 1_000_000,
        expiry_height: 1_000_000,
        signatures: vec![(0, [7; phase1_math::HYBRID_SIGNATURE_BYTES])],
    };
    block.body.foundation_payments = vec![payment.clone()];
    block.header.body_root = block.body.body_root_for_network(NET, 0).unwrap();
    let announced = AnnouncedBlock::new(block.clone(), NET, 0).unwrap();
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    assert_eq!(announce.items.len(), crate::blocks::agc_block::EMPTY_LISTS_WIRE_BYTES - 4 + block.body.foundation_encoded_len());
    assert_eq!(AgcCompactBlock::from_bytes(&announce.to_bytes().unwrap()).unwrap(), announce, "the announcement round-trips");
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    let report = rebuild_block(&announce, &pair.py, &mut peer, NET).expect("rebuilt, the Foundation's list and all");
    same_block(&report.block, &block);
    assert_eq!(report.block.body.foundation_payments, vec![payment]);
    let mut forged = announce.clone();
    let (a, st, c, mut f, t) = crate::blocks::agc_block::decode_lists(&forged.items).unwrap();
    f[0].amount += 1;
    forged.items = crate::blocks::agc_block::encode_lists(&a, &st, &c, &f, &t).unwrap();
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    assert_eq!(rebuild_block(&forged, &pair.py, &mut peer, NET).err(), Some(RelayError::BodyRootMismatch));
}

/// **Story 10.2 (review): a block with a non-empty term list survives announce and rebuild.** The announcement carries the fifth list in
/// `items`, the receiver rebuilds the same block (so `body_root` holds), and a tampered seal in the announcement is `BodyRootMismatch`.
#[test]
fn agc_relay_an_announcement_carries_the_term_list_and_a_tampered_seal_fails_body_root() {
    use crate::chain_storage::foundation::term::{empty_root, TermDecisionSeal, TermItem};
    let mut pair = pair();
    let (mut block, _, _) = mine_and_announce(&mut pair);
    let seal = TermDecisionSeal {
        boundary_epoch: 300,
        revision: 1,
        chunk_count: 0,
        merkle_root: empty_root(),
        total: 1_000,
        removals: Vec::new(),
        signatures: vec![(0, [7; phase1_math::HYBRID_SIGNATURE_BYTES])],
    };
    block.body.term_items = vec![TermItem::Seal(seal.clone())];
    block.header.body_root = block.body.body_root_for_network(NET, 0).unwrap();
    let announced = AnnouncedBlock::new(block.clone(), NET, 0).unwrap();
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    assert_eq!(announce.items.len(), crate::blocks::agc_block::EMPTY_LISTS_WIRE_BYTES - 4 + block.body.term_encoded_len());
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    let report = rebuild_block(&announce, &pair.py, &mut peer, NET).expect("rebuilt, the term list and all");
    same_block(&report.block, &block);
    assert_eq!(report.block.body.term_items, vec![TermItem::Seal(seal)]);
    let mut forged = announce.clone();
    let (a, st, c, f, mut t) = crate::blocks::agc_block::decode_lists(&forged.items).unwrap();
    if let TermItem::Seal(s) = &mut t[0] {
        s.total += 1;
    }
    forged.items = crate::blocks::agc_block::encode_lists(&a, &st, &c, &f, &t).unwrap();
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    assert_eq!(rebuild_block(&forged, &pair.py, &mut peer, NET).err(), Some(RelayError::BodyRootMismatch));
}

/// Story 2.18: only the ANNOUNCEMENT (the message that carries items) has the widened pre-decode bound; a fetch request keeps the
/// ids-only bound, and each message is refused with `RelayError::Decode` beyond its OWN limit, before anything is allocated.
#[test]
fn agc_relay_each_message_is_refused_beyond_its_own_pre_decode_limit() {
    let max = max_ids_per_fetch().unwrap();
    // A fetch request longer than its limit (the ids plus 64 KiB): refused by length, as Decode, before any decode.
    let ids = (max + 9_000) as u64;
    let mut over = 0u64.to_le_bytes().to_vec();
    over.extend(ids.to_le_bytes());
    over.extend(std::iter::repeat(0u8).take(SHORT_ID_BYTES * ids as usize));
    assert!(matches!(FetchByShortIds::from_bytes(&over), Err(RelayError::Decode(_))));
    // The same bytes are NOT over an announcement's bound for its ids part, so the two limits really differ: an announcement whose
    // items claim more than ITS limit (ids + 64 KiB + the Mechanism 3 budget) is refused as Decode, with nothing allocated for it.
    let mut pair = pair();
    let (_, announce, _) = mine_and_announce(&mut pair);
    let mut bytes = announce.to_bytes().unwrap();
    let n = bytes.len();
    // The items (twenty bytes of empty lists: five counts) are the LAST field, behind their u64 length prefix.
    assert_eq!(&bytes[n - 28..n - 20], &20u64.to_le_bytes(), "the items' length prefix");
    bytes[n - 28..n - 20].copy_from_slice(&(1u64 << 40).to_le_bytes());
    let r = AgcCompactBlock::from_bytes(&bytes);
    assert!(matches!(r, Err(RelayError::Decode(_))), "{:?}", r.err());
    // Follow-up review patch: and the two limits DO differ. An announcement whose real items are longer than a fetch request's
    // whole limit is accepted, by length and by its bounded decode.
    let cancel = crate::chain_storage::awards::SignedCancel {
        terms: phase1_math::CancelTerms { code: [1; 32], city: 0, commitment: [2; 32] },
        signature: [3; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
    };
    let fetch_limit = 64 * 1024 + SHORT_ID_BYTES * max;
    let mut wide = announce.clone();
    wide.items = crate::blocks::agc_block::encode_lists(&[], &[], &vec![cancel; fetch_limit / 7_988 + 1] /* a cancellation is 7,988 B since Story 23.3 (132 B before) */, &[], &[]).unwrap();
    let wide_bytes = wide.to_bytes().unwrap();
    assert!(wide_bytes.len() > fetch_limit, "longer than a fetch request may be");
    assert_eq!(AgcCompactBlock::from_bytes(&wide_bytes), Ok(wide), "but within an announcement's own limit");
    // A fetch request is bounded by the tight limit: a claimed size just over it is refused even though far below the ceiling.
    let just_over = 64u64 * 1024 + SHORT_ID_BYTES as u64 * max as u64 + 1;
    let mut req = 0u64.to_le_bytes().to_vec();
    req.extend((just_over / SHORT_ID_BYTES as u64 + 1).to_le_bytes());
    req.extend(std::iter::repeat(0u8).take(just_over as usize + 64));
    assert!(matches!(FetchByShortIds::from_bytes(&req), Err(RelayError::Decode(_))));
}

fn pair_without_p2_on_receiver() -> Pair {
    let mut pair = pair();
    pair.py = AgcMempool::new(ModelCheck::default());
    pair.py.submit(pair.p1.clone(), &pair.y).unwrap();
    pair
}

/// Matrix row "Short-id collision or unknown id": an id nobody holds is asked for **once**, and a peer that lacks it ends the
/// rebuild by name; there is no second ask.
#[test]
fn agc_relay_an_unknown_short_id_is_asked_for_once_with_no_unbounded_retry() {
    let mut pair = pair();
    let (_, mut announce, announced) = mine_and_announce(&mut pair);
    let unknown: ShortId = [0x9A; SHORT_ID_BYTES];
    announce.short_ids.push(unknown);
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    let err = rebuild_block(&announce, &pair.py, &mut peer, NET).expect_err("nobody holds it");
    assert_eq!(err, RelayError::MissingTransaction { short_id: unknown });
    assert_eq!(peer.requests, vec![vec![unknown]], "asked once, for that id only");
}

/// The relay never asks a peer for more than the block it announced: every request, in every case, names only announced ids and
/// no more than the announcement held, and the rounds never exceed `MAX_RELAY_FETCH_ROUNDS`.
#[test]
fn agc_relay_never_asks_a_peer_for_more_than_the_block_it_announced() {
    let mut pair = pair_without_p2_on_receiver();
    let (_, announce, _) = mine_and_announce(&mut pair);
    let announced_ids: std::collections::HashSet<ShortId> = announce.short_ids.iter().copied().collect();
    // A peer that holds nothing and answers nothing: the worst case for the number of asks.
    let mut peer = ScriptedPeer { answer: Vec::new(), requests: Vec::new() };
    assert!(rebuild_block(&announce, &pair.py, &mut peer, NET).is_err());
    // Story 4.7: a pooled VARIANT of p1 (another city, so another transaction id) is simply an id the receiver does not hold, so p1 is asked for;
    // a peer that answers with the variant it was NOT asked for is refused whole by name, and nobody is asked twice.
    let variant = PaymentTransaction { city: 5, ..pair.p1.clone() };
    let mut liar = AgcMempool::new(ModelCheck::default());
    liar.submit(variant.clone(), &pair.y).unwrap();
    liar.submit(pair.p2.clone(), &pair.y).unwrap();
    let mut peer2 = ScriptedPeer { answer: vec![AnyPayment::One(variant.clone())], requests: Vec::new() };
    assert_eq!(
        rebuild_block(&announce, &liar, &mut peer2, NET).unwrap_err(),
        RelayError::UnrequestedTransaction { short_id: sid(&announce, &variant) }
    );
    for requests in [&peer.requests, &peer2.requests] {
        assert!(requests.len() <= usize::from(MAX_RELAY_FETCH_ROUNDS), "bounded rounds: {requests:?}");
        for request in requests {
            assert!(request.len() <= announce.short_ids.len());
            assert!(request.iter().all(|id| announced_ids.contains(id)), "only announced ids are ever asked for");
        }
    }
}

/// **DW-711, in the old test's place (Story 4.7).** A pooled payment that is a VARIANT of the block's (the same spend, another transaction id) is not
/// held by the receiver as far as the relay is concerned: exactly that payment is fetched, in the first round, and nothing is re-fetched.
#[test]
fn agc_relay_a_pooled_variant_is_fetched_alone_in_round_one_and_nothing_is_refetched() {
    let mut pair = pair();
    let (block, announce, announced) = mine_and_announce(&mut pair);
    let mut tampered = AgcMempool::new(ModelCheck::default());
    tampered.submit(PaymentTransaction { city: 5, ..pair.p1.clone() }, &pair.y).unwrap();
    tampered.submit(pair.p2.clone(), &pair.y).unwrap();
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    let report = rebuild_block(&announce, &tampered, &mut peer, NET).expect("p1 fetched alone");
    assert_eq!(peer.requests, vec![vec![sid(&announce, &pair.p1)]], "one request, for the variant's id only");
    assert_eq!((report.from_mempool, report.fetched, report.fetch_rounds, report.refetched), (1, 1, 1, 0));
    same_block(&report.block, &block);
    pair.y.apply_block(&report.block).expect("the rebuilt block applies");
}

/// A peer that sends more than it was asked for, or one payment twice, is refused whole, by name.
#[test]
fn agc_relay_an_answer_with_an_unrequested_or_repeated_payment_is_refused_whole() {
    let mut pair = pair_without_p2_on_receiver();
    let (_, announce, _) = mine_and_announce(&mut pair);
    let stray = payment(9, root_now(&pair.y));
    let mut more = ScriptedPeer { answer: vec![AnyPayment::One(pair.p2.clone()), AnyPayment::One(stray.clone())], requests: Vec::new() };
    assert_eq!(
        rebuild_block(&announce, &pair.py, &mut more, NET).unwrap_err(),
        RelayError::UnrequestedTransaction { short_id: sid(&announce, &stray) }
    );
    let mut twice = ScriptedPeer { answer: vec![AnyPayment::One(pair.p2.clone()), AnyPayment::One(pair.p2.clone())], requests: Vec::new() };
    assert_eq!(
        rebuild_block(&announce, &pair.py, &mut twice, NET).unwrap_err(),
        RelayError::RepeatedTransaction { short_id: sid(&announce, &pair.p2) }
    );
    let mut wrong = ScriptedPeer { answer: vec![AnyPayment::One(stray.clone())], requests: Vec::new() };
    assert_eq!(
        rebuild_block(&announce, &pair.py, &mut wrong, NET).unwrap_err(),
        RelayError::UnrequestedTransaction { short_id: sid(&announce, &stray) },
        "a payment that was not asked for is refused even when it is the only one"
    );
}

/// D-26: what a peer chooses must not make this node work in proportion to something the peer did not pay for. Announcements and
/// requests longer than a block could be, or naming one id twice, are refused by name before any lookup; the byte forms are
/// bounded before they are decoded, carry no trailing byte, and round-trip.
#[test]
fn agc_relay_announcements_and_requests_are_bounded_before_they_are_looked_up_or_decoded() {
    let max = max_payments_per_block().unwrap();
    assert_eq!(max, (phase1_math::BLOCK_CEILING_BYTES / crate::validation::payment::PAIR_WIRE_LEN as u128) as usize, "the ceiling over the smallest payment's wire size (751 B, Story 24.7a)");
    let mut pair = pair();
    let (_, _, announced) = mine_and_announce(&mut pair);
    let mut peer = ScriptedPeer { answer: Vec::new(), requests: Vec::new() };
    let header = {
        let mut s = started(ModelCheck::default());
        extend(&mut s, 1, 5);
        s.record(1).unwrap();
        let b = build(&mut s, Build::new(Vec::new(), 6));
        b.header
    };
    let cb = CoinbaseOutput::new(small(1), tag(1)).unwrap();
    let ids: Vec<ShortId> = (0..=max as u64).map(u64::to_le_bytes).collect();
    let too_many = AgcCompactBlock { header: header.clone(), coinbase: cb, nonce: 0, short_ids: ids.clone(), two_input_short_ids: vec![], items: vec![0; 20] };
    assert_eq!(
        rebuild_block(&too_many, &pair.py, &mut peer, NET).unwrap_err(),
        RelayError::TooManyShortIds { found: max + 1, max }
    );
    let repeats = AgcCompactBlock {
        header,
        coinbase: cb,
        nonce: 0,
        short_ids: vec![[1; SHORT_ID_BYTES], [2; SHORT_ID_BYTES], [1; SHORT_ID_BYTES]],
        two_input_short_ids: vec![],
        items: vec![0; 20],
    };
    assert_eq!(rebuild_block(&repeats, &pair.py, &mut peer, NET).unwrap_err(), RelayError::DuplicateShortId { index: 2 });
    assert!(peer.requests.is_empty(), "refused before a single ask");

    // A request carries at most what ONE REPLY can (under both frames), not a block's worth.
    let per_reply = max_ids_per_fetch().unwrap();
    assert!(per_reply <= max);
    let nonce = announced.nonce();
    assert_eq!(
        serve_fetch(&announced, &FetchByShortIds { nonce, short_ids: ids.into_iter().take(per_reply + 1).collect() }).unwrap_err(),
        RelayError::RequestTooLarge { found: per_reply + 1, max: per_reply }
    );
    assert_eq!(
        serve_fetch(&announced, &FetchByShortIds { nonce, short_ids: vec![[3; SHORT_ID_BYTES], [3; SHORT_ID_BYTES]] }).unwrap_err(),
        RelayError::DuplicateShortId { index: 1 }
    );
    // What a request for held and unheld ids returns: only what is held (here the block's own two payments, found by id).
    let key = announced.key();
    let id_of = |p: &PaymentTransaction| salted_short_id(NET, &key, &p.transaction_id_for_network(NET).unwrap());
    let served = serve_fetch(
        &announced,
        &FetchByShortIds { nonce, short_ids: vec![id_of(&pair.p1), [0x7E; SHORT_ID_BYTES], id_of(&pair.p2)] },
    )
    .unwrap();
    assert_eq!(
        served.found.iter().map(AnyPayment::short_id).collect::<Vec<_>>(),
        vec![pair.p1.short_id(), pair.p2.short_id()]
    );
    assert_eq!(
        serve_fetch(&announced, &FetchByShortIds { nonce: nonce ^ 1, short_ids: vec![id_of(&pair.p1)] }).unwrap_err(),
        RelayError::NonceMismatch,
        "ids salted under another nonce are not this block's"
    );

    // The byte forms.
    let request = FetchByShortIds { nonce: 5, short_ids: vec![[1; SHORT_ID_BYTES], [2; SHORT_ID_BYTES]] };
    let bytes = request.to_bytes().unwrap();
    assert_eq!(FetchByShortIds::from_bytes(&bytes).unwrap(), request);
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(matches!(FetchByShortIds::from_bytes(&trailing), Err(RelayError::Decode(_))), "a trailing byte");
    assert!(matches!(FetchByShortIds::from_bytes(&bytes[..bytes.len() - 1]), Err(RelayError::Decode(_))), "a truncated body");
    let mut huge_count = 0u64.to_le_bytes().to_vec();
    huge_count.extend(u64::MAX.to_le_bytes());
    assert!(matches!(FetchByShortIds::from_bytes(&huge_count), Err(RelayError::Decode(_))), "a count the bytes cannot back");
}

/// Story 9.1, DW-345's budget half (D-130): an announcement's pre-decode limit is widened by the Mechanism 3 BYTE BUDGET at the
/// largest possible median (5% of the block ceiling), no longer by the whole block ceiling. Bytes beyond it are refused by length,
/// before a decoder is built; bytes within it reach the decoder (and fail there, being zeros).
#[test]
fn agc_relay_an_announcement_is_bounded_by_the_mechanism_3_budget_not_the_block_ceiling() {
    let widened_by_the_ceiling = phase1_math::BLOCK_CEILING_BYTES as usize;
    let widened_by_the_budget = phase1_math::m3_block_budget_ceiling() as usize;
    assert!(widened_by_the_budget * 19 < widened_by_the_ceiling, "5% of the ceiling is a twentieth of it");
    // 30 MB: far past message + budget (a few MB at 8-byte ids), far below the ceiling the old limit allowed.
    let over = vec![0u8; 30_000_000];
    let e = AgcCompactBlock::from_bytes(&over).unwrap_err();
    assert!(matches!(&e, RelayError::Decode(m) if m.contains("over its limit")), "refused by length, not by the decoder: {e:?}");
    // 1 KB is within the limit, so the decoder sees it (and refuses zeros for what they are).
    let e = AgcCompactBlock::from_bytes(&vec![0u8; 1_000]).unwrap_err();
    assert!(matches!(&e, RelayError::Decode(m) if !m.contains("over its limit")), "{e:?}");
    // The exact boundary: `limit` bytes reach the decoder, `limit + 1` do not. (Both lists' ids bound the message.)
    let ids = max_payments_per_block().unwrap() + (phase1_math::BLOCK_CEILING_BYTES as usize) / crate::validation::payment::PAIR_TWO_INPUT_WIRE_LEN;
    let limit = crate::agc_service::relay::announce_limit(ids) as usize;
    let at = AgcCompactBlock::from_bytes(&vec![0u8; limit]).unwrap_err();
    assert!(matches!(&at, RelayError::Decode(m) if !m.contains("over its limit")), "at the limit: {at:?}");
    let over = AgcCompactBlock::from_bytes(&vec![0u8; limit + 1]).unwrap_err();
    assert!(matches!(&over, RelayError::Decode(m) if m.contains("over its limit")), "one over: {over:?}");
}

/// An announcement's byte form round-trips and refuses a trailing byte.
#[test]
fn agc_relay_an_announcement_round_trips_and_refuses_a_trailing_byte() {
    let mut pair = pair();
    let (_, announce, _) = mine_and_announce(&mut pair);
    let bytes = announce.to_bytes().unwrap();
    assert_eq!(AgcCompactBlock::from_bytes(&bytes).unwrap(), announce);
    let mut trailing = bytes;
    trailing.push(7);
    assert!(matches!(AgcCompactBlock::from_bytes(&trailing), Err(RelayError::Decode(_))));
    let mut ids = announce.short_ids.clone();
    ids.sort();
    let mut held = vec![sid(&announce, &pair.p1), sid(&announce, &pair.p2)];
    held.sort();
    assert_eq!(ids, held, "the announcement names exactly the block's two payments");
}

// ===============================================================================================================================
// D-53 §8, DW-112: the bad-block list
// ===============================================================================================================================

/// **Acceptance criterion (DW-112): a refused block is not paid for twice.** A block with valid proof of work and one bad
/// payment is refused after its payments were checked; resubmitted, it costs no payment check and no proof-of-work check.
#[test]
fn agc_state_a_refused_block_is_not_paid_for_twice() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 4, 10);
    let root = root_now(&s);
    let bad = payment(2, root);
    let block = build(&mut s, Build::new(vec![payment(1, root), bad.clone()], 60));
    s.validator.refuse = Some(bad.nullifier);

    let (calls, pow) = (check.calls.get(), s.hooks.pow_verifications.get());
    let first = s.apply_block(&block).expect_err("one payment is bad");
    assert!(matches!(first, AgcStateError::Payment { index: 1, reason: RejectReason::ProofVerificationFailed }), "{first:?}");
    assert_eq!(check.calls.get() - calls, 2, "the first submission paid for the payments");
    assert_eq!(s.hooks.pow_verifications.get() - pow, 1);
    assert_eq!(s.bad_blocks().len(), 1, "this node's own refusal put it on the list");

    let (calls, pow) = (check.calls.get(), s.hooks.pow_verifications.get());
    let again = s.apply_block(&block).expect_err("refused before");
    assert!(matches!(again, AgcStateError::BadBlock { hash } if hash == fixed(&block.hash_for_network(NET))), "{again:?}");
    assert_eq!(
        (check.calls.get(), s.hooks.pow_verifications.get()),
        (calls, pow),
        "the second submission costs no payment check and no proof of work"
    );
}

/// **Acceptance criterion (DW-112): a block a peer announces is not listed on the peer's say-so**, and a refusal that is this
/// machine's fault (a storage failure) is not a verdict on the block and is not listed either.
#[test]
fn agc_state_a_block_is_not_listed_on_a_peers_say_so_nor_for_a_machines_fault() {
    let mut pair = pair();
    let (block, announce, announced) = mine_and_announce(&mut pair);
    // The announcement, the rebuild and the serving of it touch no state: the list is still empty.
    let mut peer = LocalPeer { announced: &announced, requests: Vec::new() };
    let report = rebuild_block(&announce, &pair.py, &mut peer, NET).unwrap();
    assert!(pair.y.bad_blocks().is_empty(), "an announcement lists nothing");
    drop(report);
    // A commit failure refuses a *valid* block, and the block is not listed: retried, it lands.
    pair.y.inject_fault_at(Some(0));
    assert!(matches!(pair.y.apply_block(&block), Err(AgcStateError::Store(_))));
    assert!(pair.y.bad_blocks().is_empty(), "a storage fault is not a verdict on the block");
    pair.y.apply_block(&block).expect("and the valid block lands on the retry");
}

/// **A third party cannot list an honest block by swapping a proof.** A list keyed on the header hash alone would let anyone take
/// an honest header (its proof of work paid by someone else), attach a forged body, have this node refuse the forgery honestly and
/// **list the honest block**. The key binds every byte of the body: the forgery is refused for its own reason, the honest block is
/// not listed and lands, and the forgery sent again is the one that costs nothing.
///
/// D-86 (founder, 2026-10-09): the proof bytes are now bound by `body_root`, so the forgery is refused as `BodyRootMismatch` at the
/// body check **before any payment is verified** (it used to pass every header and body check and be refused by the proof).
#[test]
fn agc_state_a_third_party_cannot_list_an_honest_block_by_swapping_a_proof() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let mut s = started(check.clone());
    extend(&mut s, 4, 10);
    let root = root_now(&s);
    let honest_payment = PaymentTransaction { proof: proof_of(1), ..payment(1, root) };
    let honest = build(&mut s, Build::new(vec![honest_payment.clone()], 90));
    let mut forged = honest.clone();
    forged.body.payments[0].proof = proof_of(0xFF);
    assert_eq!(forged.hash_for_network(NET), honest.hash_for_network(NET), "the forger reuses the honest header, proof of work and all");
    assert_eq!(
        forged.check_body_root_for_network(NET),
        Err(AgcBlockError::BodyRootMismatch),
        "D-86: the header binds the proof bytes, so the forgery fails the body check"
    );

    let calls = check.calls.get();
    let first = s.apply_block(&forged).expect_err("the forged proof");
    assert!(matches!(first, AgcStateError::Block(AgcBlockError::BodyRootMismatch)), "{first:?}");
    assert_eq!(check.calls.get(), calls, "no payment proof was verified for the forgery");
    assert_eq!(s.bad_blocks().len(), 1, "the forgery, by its own bytes");
    assert!(matches!(s.apply_block(&forged), Err(AgcStateError::BadBlock { .. })), "the same forged bytes cost nothing again");
    assert_eq!(check.calls.get(), calls);

    s.apply_block(&honest).expect("the honest block, same header hash, is not listed and lands");
    assert_eq!(s.tip_height().unwrap(), Some(5));
}

/// **Acceptance criterion (DW-112): the list never exceeds its cap**, and it forgets the least recently used.
#[test]
fn agc_state_the_bad_block_list_never_exceeds_its_cap_and_forgets_the_least_recently_used() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 4, 10);
    s.set_bad_block_capacity(2);
    let root = root_now(&s);
    let bad = payment(2, root);
    let blocks: Vec<AgcBlock> = (0..3).map(|i| build(&mut s, Build::new(vec![bad.clone()], 70 + i))).collect();
    s.validator.refuse = Some(bad.nullifier);
    for b in &blocks {
        assert!(matches!(s.apply_block(b), Err(AgcStateError::Payment { .. })));
        assert!(s.bad_blocks().len() <= 2, "the cap holds at every step");
    }
    assert_eq!((s.bad_blocks().len(), s.bad_blocks().capacity()), (2, 2));
    // The third is still listed (and touching it keeps it); the first was forgotten and is judged, and refused, again.
    assert!(matches!(s.apply_block(&blocks[2]), Err(AgcStateError::BadBlock { .. })));
    assert!(matches!(s.apply_block(&blocks[0]), Err(AgcStateError::Payment { .. })), "forgotten, so judged again");
    assert!(s.bad_blocks().len() <= 2);
}

/// A listed block is refused at the top of a reorg's pre-check too, before anything is written.
#[test]
fn agc_state_a_listed_block_in_a_new_branch_is_refused_before_the_first_write() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 4, 10);
    let root = root_now(&s);
    let bad = payment(2, root);
    let block = build(&mut s, Build::new(vec![bad.clone()], 80));
    s.validator.refuse = Some(bad.nullifier);
    assert!(s.apply_block(&block).is_err());
    let pre = fingerprint(&s);
    let e = reorg_in_tests(&mut s, 4, std::slice::from_ref(&block)).expect_err("listed");
    assert!(matches!(e, AgcStateError::BadBlock { .. }), "{e:?}");
    assert_eq!(fingerprint(&s), pre);
}

/// Only `AgcChainState`'s own refusal writes the list: nothing in this story's service (the relay, the mempool, the template, the
/// view tags: the code a peer's message reaches) names it, and inside the state exactly one line inserts into it.
#[test]
fn agc_state_the_bad_block_list_is_written_by_no_code_a_peer_message_reaches_and_by_one_line_of_the_state() {
    let service = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src/agc_service"));
    let mut named = Vec::new();
    for entry in std::fs::read_dir(&service).expect("read dir") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).unwrap();
        if text.lines().any(|l| !l.trim_start().starts_with("//") && l.contains(concat!("bad", "_blocks"))) {
            named.push(path.display().to_string());
        }
    }
    assert!(named.is_empty(), "the service names the AGC bad-block list: {named:?}");
    let src = include_str!("../mod.rs");
    let writes = src.lines().filter(|l| !l.trim_start().starts_with("//") && l.contains("bad_blocks.insert(")).count();
    assert_eq!(writes, 1, "exactly one line of the state inserts into the list: its own refusal");
}

// ===============================================================================================================================
// D-62 §2, DW-113: a node that cannot follow the heaviest chain says so
// ===============================================================================================================================

/// Matrix row "Stuck below the retention floor": a legitimate (authenticated, heavier) reorg deeper than the rewind bound is
/// refused, the node stays on its chain and **says so** (`stuck()`, and an `error` log), and it keeps validating happily on its
/// own chain, which is exactly why saying so is required. ⛔ **D-82: the report clears only when this node's own chain reaches the
/// work of the branch it refused**, judged by the same comparer.
#[test]
fn agc_state_a_node_that_cannot_follow_the_heaviest_chain_says_so_and_keeps_saying_so_until_its_chain_reaches_it() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 6, 100); // tip 12
    let branch = extend(&mut y, 8, 200); // forks at 6, tip 14: heavier than x's 6 blocks
    x.set_max_rewind_depth(3);
    assert!(x.stuck().is_none(), "nothing refused yet");

    let pre = fingerprint(&x);
    let e = x.choose_fork(6, &branch).expect_err("deeper than the bound");
    assert!(matches!(e, AgcStateError::RewindTooDeep { depth: 6, max: 3 }), "{e:?}");
    assert_eq!(fingerprint(&x), pre, "refused, and the node stays where it is");
    let report = x.stuck().expect("a node that cannot follow the heaviest chain must say so").clone();
    assert_eq!((report.tip_height, report.fork_height, report.branch_len, report.refusals), (12, 6, 8, 1));
    assert_eq!((report.branch_tip_height, report.branch_work), (14, 8), "the authenticated branch's height and work are kept");
    assert!(report.reason.contains("deeper than MAX_REWIND_DEPTH"), "{}", report.reason);

    x.choose_fork(6, &branch).expect_err("still refused");
    assert_eq!(x.stuck().unwrap().refusals, 2, "every refusal is counted");
    // It keeps validating happily on its own chain, and stays stuck until its own chain has the refused branch's work.
    extend(&mut x, 1, 300); // 7 of 8
    assert!(x.stuck().is_some(), "it does not look fine just because it is still applying blocks");
    extend(&mut x, 1, 310); // 8 of 8: it has reached the refused branch's work
    assert!(x.stuck().is_none(), "its own chain has reached the work of the branch it could not follow");
}

/// **D-82: a peer cannot put the stuck report in the log for free.** The three bounds checks are made before any proof of work,
/// and a branch refused for being *bad*, or for being *lighter*, is not a node that cannot follow the heaviest chain.
#[test]
fn agc_state_the_stuck_report_is_raised_only_for_an_authenticated_heavier_branch() {
    // A deeper-than-the-bound branch with a wrong proof of work: the bound fires, nothing is authenticated, nothing is reported.
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 6, 100);
    let branch = extend(&mut y, 8, 200);
    x.set_max_rewind_depth(3);
    let mut bad_pow = branch.clone();
    bad_pow[2].header.pow =
        monero_pow_for(&rules(), bad_pow[2].header.height, FixedHash::from([7u8; 32]), &seed_for_height(1), None);
    assert!(matches!(x.choose_fork(6, &bad_pow), Err(AgcStateError::RewindTooDeep { .. })));
    assert!(x.stuck().is_none(), "no proof of work, no report: any peer could otherwise raise it at error level for free");

    // An authentic but LIGHTER branch: it is refused for its depth, but this node is not behind it.
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 6, 100);
    let lighter = extend(&mut y, 3, 200);
    x.set_max_rewind_depth(3);
    assert!(matches!(x.choose_fork(6, &lighter), Err(AgcStateError::RewindTooDeep { .. })));
    assert!(x.stuck().is_none(), "a branch the node is ahead of is not a reason to say it cannot follow the chain");

    // A branch that does not even chain.
    let junk: Vec<AgcBlock> = std::iter::repeat(branch[0].clone()).take(5).collect();
    assert!(matches!(x.choose_fork(6, &junk), Err(AgcStateError::RewindTooDeep { .. })));
    assert!(x.stuck().is_none());
}

/// A branch refused for being **bad** (its proof of work) is not a stuck node; a real branch longer than the cap, whose
/// authenticated prefix is heavier, is.
#[test]
fn agc_state_a_bad_branch_is_not_a_stuck_node_and_a_real_branch_too_long_to_follow_is() {
    let (mut x, _a, b, _) = forked(3, 3);
    let mut bad_pow = b.clone();
    bad_pow[2].header.pow =
        monero_pow_for(&rules(), bad_pow[2].header.height, FixedHash::from([7u8; 32]), &seed_for_height(1), None);
    assert!(matches!(reorg_in_tests(&mut x, 6, &bad_pow), Err(AgcStateError::Header(_))));
    assert!(x.stuck().is_none(), "a bad branch is the branch's fault, not a node that cannot follow");

    // Junk repeated past the cap: refused for its length, authenticated by nothing.
    let long: Vec<AgcBlock> = std::iter::repeat(b[0].clone()).take(MAX_BRANCH_LEN as usize + 1).collect();
    assert!(matches!(x.choose_fork(6, &long), Err(AgcStateError::BranchTooLong { .. })));
    assert!(x.stuck().is_none(), "a branch of one repeated block is no chain: nothing to follow");

    // A real chain one block past the cap.
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100);
    let real = extend(&mut y, MAX_BRANCH_LEN + 1, 1_000);
    assert!(matches!(x.choose_fork(6, &real), Err(AgcStateError::BranchTooLong { .. })));
    let report = x.stuck().expect("a heavier real branch too long to follow is a node that cannot follow it");
    assert_eq!((report.fork_height, report.branch_len, report.refusals), (6, MAX_BRANCH_LEN + 1, 1));
    assert_eq!(report.branch_tip_height, 6 + MAX_BRANCH_LEN, "only the authenticated prefix is compared");
}

// ===============================================================================================================================
// D-53 §9, DW-114: the reorg caller restores the old branch
// ===============================================================================================================================

/// **Acceptance criterion (DW-114): the reorg caller restores the old branch.** A reorg whose new branch has a block the state
/// refuses *after* the rewind: the caller restores the old branch and the tip and every engine are what they were before the reorg
/// began, byte for byte.
#[test]
fn agc_state_a_reorg_whose_new_branch_has_a_block_refused_after_the_rewind_restores_the_old_branch_byte_for_byte() {
    let (mut x, mut y, _) = two_states_sharing(6);
    let old = extend(&mut x, 3, 100);
    let mut new = extend(&mut y, 2, 200);
    let root_y = root_now(&y);
    let refused_payment = payment(5, root_y);
    let third = build(&mut y, Build::new(vec![refused_payment.clone()], 202));
    y.apply_block(&third).unwrap();
    new.push(third);
    // x's own check refuses that payment: the pre-write checks pass, and the third block is refused after the rewind.
    x.validator.refuse = Some(refused_payment.nullifier);

    let before_rows = x.snapshot().unwrap();
    let before = fingerprint(&x);
    x.hooks.skip_fork_choice = true; // this exercises the restore, not the branch's strength (see `reorg_in_tests`)
    let outcome = x.reorg_or_restore(6, &new, &old).expect("the restore itself works");
    x.hooks.skip_fork_choice = false;
    match outcome {
        ReorgOutcome::Refused { cause: AgcStateError::Payment { index: 0, reason: RejectReason::ProofVerificationFailed }, restored: true } => {},
        other => panic!("a refusal after the rewind must restore the old branch, got {other:?}"),
    }
    assert_eq!(fingerprint(&x), before, "the tip and every engine are what they were");
    assert_same_rows(&x.snapshot().unwrap(), &before_rows, "byte for byte");
    assert_eq!(x.bad_blocks().len(), 1, "the refused new-branch block is listed, the old branch's are not");
    // And the node keeps working on the old branch.
    extend(&mut x, 1, 900);
    assert_eq!(x.tip_height().unwrap(), Some(10));
}

/// A reorg refused **before** the first write needs no restore and writes nothing; a handed-over old branch that is not the
/// chain's own is refused first; a good reorg switches.
#[test]
fn agc_state_a_reorg_refused_before_any_write_restores_nothing_a_wrong_old_branch_is_refused_and_a_good_reorg_switches() {
    let (mut x, mut y, _) = two_states_sharing(6);
    let old = extend(&mut x, 3, 100);
    let new = extend(&mut y, 3, 200);
    let rows = x.snapshot().unwrap();
    // The real comparer first: an equal-work branch is refused by it, with nothing written and nothing to restore.
    match x.reorg_or_restore(6, &new, &old).unwrap() {
        ReorgOutcome::Refused { cause: AgcStateError::NotHeavier { .. }, restored: false } => {},
        other => panic!("{other:?}"),
    }
    assert_same_rows(&x.snapshot().unwrap(), &rows, "an equal branch writes nothing");
    // The rest exercise the restore and the pre-write refusals, not the branch's strength (see `reorg_in_tests`).
    x.hooks.skip_fork_choice = true;

    let mut bad_pow = new.clone();
    bad_pow[2].header.pow =
        monero_pow_for(&rules(), bad_pow[2].header.height, FixedHash::from([7u8; 32]), &seed_for_height(1), None);
    match x.reorg_or_restore(6, &bad_pow, &old).unwrap() {
        ReorgOutcome::Refused { cause: AgcStateError::Header(_), restored: false } => {},
        other => panic!("a pre-write refusal restores nothing, got {other:?}"),
    }
    assert_same_rows(&x.snapshot().unwrap(), &rows, "nothing was written");

    let mut reversed = old.clone();
    reversed.reverse();
    assert!(matches!(x.reorg_or_restore(6, &new, &reversed), Err(AgcStateError::OldBranchMismatch { fork: 6, index: 0 })));
    assert!(matches!(x.reorg_or_restore(6, &new, &old[..2]), Err(AgcStateError::OldBranchMismatch { fork: 6, .. })));
    assert_same_rows(&x.snapshot().unwrap(), &rows, "a wrong old branch is refused before anything is written");

    match x.reorg_or_restore(6, &new, &old).unwrap() {
        ReorgOutcome::Switched(applied) => assert_eq!(applied.len(), 3),
        other => panic!("a good reorg switches, got {other:?}"),
    }
    x.hooks.skip_fork_choice = false;
    assert_same_rows(&x.snapshot().unwrap(), &y.snapshot().unwrap(), "the switch is a fresh build of the new branch");
}

// ===============================================================================================================================
// The coinbase at the real call site
// ===============================================================================================================================

/// Matrix row "Coinbase": the amount the node derives is what the consensus manager's call site returns for the block's reward,
/// fees, weight and median, and it is reward plus fees minus the penalty.
#[test]
fn agc_state_the_coinbase_amount_is_the_consensus_managers_reward_plus_fees_minus_the_penalty() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let payments: Vec<PaymentTransaction> = (0..3).map(|n| with_fee(n, root, 900_000 + n)).collect();
    let fees: u128 = payments.iter().map(|p| u128::from(p.fee)).sum();
    let prev = s.record(3).unwrap().unwrap();
    let median = s.widths().unwrap().effective_median().unwrap();
    let block = build(&mut s, Build::new(payments, 40));
    let weight = block.encoded_len().unwrap() as u128;
    let applied = s.apply_block(&block).unwrap();
    let derived = rules().calculate_agc_coinbase(phase1_math::block_reward(prev.generated_after), fees, weight, median).unwrap();
    assert_eq!(applied.coinbase_amount, derived.amount);
    assert_eq!(applied.width_penalty, derived.penalty);
    assert_eq!(derived.amount, derived.reward + fees - derived.penalty);
    assert!(derived.penalty <= phase1_math::FEE_PRICE_PER_BYTE * weight.saturating_sub(median), "P <= C1 * (W - M)");
}

/// **Acceptance criterion: a block that claims more than `reward + fees - P` is rejected.** A miner chooses only `(pk,
/// tag_field)`; the amount of its note is derived by the node, and the note enters the tree `M` blocks later: a block whose
/// `note_root` was computed with that matured note's amount one atomic unit too high is refused.
#[test]
fn agc_state_a_block_claiming_more_than_reward_plus_fees_minus_the_penalty_is_rejected() {
    let mut s = started(ModelCheck::default());
    for key in [21, 22] {
        let b = build(&mut s, Build::new(Vec::new(), key));
        s.apply_block(&b).unwrap();
    }
    // Height 3 matures block 1's coinbase (M = 2): leaf 0 is the note of the amount the node derived at height 1.
    let record = s.record(1).unwrap().unwrap().coinbase.unwrap();
    let mut hasher = Poseidon2::new().unwrap();
    let inflated = derive_coinbase_note(&mut hasher, &record.pk, &record.tag_field, u128::from(record.amount) + 1, 1, s.blocks_per_epoch()).unwrap();
    let tip = s.tip().unwrap().unwrap();
    let cb = CoinbaseOutput::new(small(23), tag(23)).unwrap();
    let body = AgcBlockBody { coinbase: Some(cb), payments: Vec::new(), ..Default::default() };
    let leaves = body.note_leaves_for_network(NET, 3, Some(&inflated)).unwrap();
    let (note_root, body_root) = s.stage_roots(&tip, &body, &leaves, 0).unwrap();
    let mut header = header_for(&s, note_root, body_root);
    mine(&mut header, false);
    let overclaim = AgcBlock { header, body };
    assert_rejected_and_unchanged(&mut s, &overclaim, "a coinbase claiming one unit too many", |e| {
        matches!(e, AgcStateError::NoteRootMismatch { .. })
    });
    // The honest block of the same height lands.
    let honest = build(&mut s, Build::new(Vec::new(), 23));
    s.apply_block(&honest).expect("the amount the node derives is accepted");
}

/// Matrix row "Coinbase": a wrong shape is rejected, at configuration load, by name; the miner's `pk` comes from configuration.
#[test]
fn agc_service_a_miner_key_of_the_wrong_shape_is_rejected_by_name_and_a_good_one_becomes_the_coinbase() {
    let pk = hex::encode(small(7));
    let cfg = AgcMinerConfig::from_hex(Some(&pk), None).expect("a canonical pk");
    assert_eq!((cfg.coinbase().pk, cfg.coinbase().tag_field), (small(7), [0u8; 32]));
    let tag_hex = hex::encode(tag(3));
    let cfg = AgcMinerConfig::from_hex(Some(&format!("0x{pk}")), Some(&tag_hex)).unwrap();
    assert_eq!(cfg.coinbase().tag_field, tag(3));

    assert_eq!(AgcMinerConfig::from_hex(None, None), Err(MinerConfigError::Missing));
    assert!(matches!(AgcMinerConfig::from_hex(Some("zz"), None), Err(MinerConfigError::NotHex { field: "pk", .. })));
    assert_eq!(
        AgcMinerConfig::from_hex(Some(&pk[..62]), None),
        Err(MinerConfigError::WrongLength { field: "pk", expected: 32, found: 31 })
    );
    assert_eq!(
        AgcMinerConfig::from_hex(Some(&pk), Some(&tag_hex[..60])),
        Err(MinerConfigError::WrongLength { field: "tag_field", expected: 32, found: 30 })
    );
    assert_eq!(AgcMinerConfig::from_hex(Some(&"ff".repeat(32)), None), Err(MinerConfigError::NonCanonicalPk));
}

// ===============================================================================================================================
// The rational template (H-7, JR-4)
// ===============================================================================================================================

/// Matrix row "Template" (the cap): pending payments above the byte cap, and the lowest fee-per-byte are the ones left out.
#[test]
fn agc_service_a_template_over_the_cap_leaves_out_the_lowest_fee_per_byte() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let mut pool = AgcMempool::new(ModelCheck::default());
    for n in 0..90u64 {
        pool.submit(sized(n, root, 5_000_000 + 1_000 * n), &s).unwrap();
    }
    let cb = CoinbaseOutput::new(small(77), tag(77)).unwrap();
    let t = build_template(&pool, &mut s, &cb, 1_000).expect("template");
    let cap = s.widths().unwrap().max_block_bytes().unwrap();
    assert_eq!(cap, 54_460, "twice the 27,230 B median floor");
    // Story 17.18: the cap is on the fee weight, which holds no header (and no Story 17.17 header margin, held against the ceiling alone).
    assert_eq!(t.payments.len(), 72, "(54,460 - 92) / 751 payments fit under the cap");
    assert!(t.preview.fee_weight <= cap);
    let chosen: std::collections::HashSet<Field> = t.payments.iter().map(PaymentTransaction::short_id).collect();
    for n in 0..90u64 {
        assert_eq!(chosen.contains(&payment(n, root).short_id()), n >= 18, "payment {n}: only the 18 lowest fee-per-byte are left out");
    }
    let fees: Vec<u64> = t.payments.iter().map(|p| p.fee).collect();
    assert!(fees.windows(2).all(|w| w[0] > w[1]), "highest fee-per-byte first");
}

/// Matrix row "Template" (the rational rule, H-7): below the cap, a payment whose fee does not cover the width penalty it would
/// newly cause is left out. The coinbase never falls by adding a payment the template took, and would fall by adding the next one
/// it skipped. Threshold 1.0.
#[test]
fn agc_service_the_rational_template_never_adds_a_payment_that_makes_the_coinbase_fall() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let mut pool = AgcMempool::new(ModelCheck::default());
    // Fees at the floor (894 a byte is 671,394 for 751 B) plus a little: the penalty above the 27,230 B median soon exceeds them. 60 payments stay under the 2m = 54,460 B cap.
    let fee_of = |n: u64| 700_000 + 100 * n;
    for n in 0..60u64 {
        pool.submit(sized(n, root, fee_of(n)), &s).unwrap();
    }
    let cb = CoinbaseOutput::new(small(78), tag(78)).unwrap();
    let t = build_template(&pool, &mut s, &cb, 1_000).expect("template");
    let reward = phase1_math::block_reward(s.record(3).unwrap().unwrap().generated_after);
    let m = s.widths().unwrap().effective_median().unwrap();
    // The coinbase of the best `k` payments (n = 59, 58, ...), at the block weight they make.
    let coinbase = |k: usize| -> u128 {
        let fees: u128 = (0..k as u64).map(|i| u128::from(fee_of(59 - i))).sum();
        // the fee weight (Story 17.18: no header): the coinbase, the payment count, the payments, and (Story 2.18) the empty lists' counts
        let w = 32 + 32 + 4 + crate::validation::payment::PAIR_WIRE_LEN as u128 * k as u128 + crate::blocks::agc_block::EMPTY_LISTS_WIRE_BYTES as u128 + crate::blocks::agc_block::TWO_INPUT_COUNT_BYTES as u128;
        phase1_math::coinbase_with_width_penalty(reward, fees, w, m).expect("fees cover the penalty here")
    };
    let l = t.payments.len();
    assert!(l > 0 && l < 60, "the template stops short of the pool ({l} of 60): the penalty outgrew the fee");
    let taken: Vec<u64> = t.payments.iter().map(|p| p.fee).collect();
    assert_eq!(taken, (0..l as u64).map(|i| fee_of(59 - i)).collect::<Vec<_>>(), "the best l by fee per byte, in order");
    assert!(coinbase(l) >= coinbase(l - 1), "the last payment taken did not make the coinbase fall");
    assert!(coinbase(l + 1) < coinbase(l), "the next payment would have: that is why it was left out");
    assert_eq!(t.preview.coinbase_amount, coinbase(l), "and the node's own preview is this coinbase");
    assert!(t.preview.coinbase_amount >= coinbase(0), "the template never pays the miner less than an empty block would");
}

/// A template, mined and applied, pays exactly the coinbase it previewed.
#[test]
fn agc_service_a_template_applied_pays_the_coinbase_it_previewed() {
    let mut pair = pair();
    let cb = CoinbaseOutput::new(small(701), tag(701)).unwrap();
    let t = build_template(&pair.px, &mut pair.x, &cb, 1_000).unwrap();
    let block = mine_block(&pair.x, t.payments.clone(), cb, t.preview.note_root, t.preview.body_root);
    let applied = pair.x.apply_block(&block).unwrap();
    assert_eq!(applied.coinbase_amount, t.preview.coinbase_amount);
    assert_eq!(applied.width_penalty, t.preview.width_penalty);
}

// ===============================================================================================================================
// View tags
// ===============================================================================================================================

/// Matrix row "View tags": a block range within the cap returns byte 0 of each output, and not the outputs.
#[test]
fn agc_service_view_tags_within_the_cap_return_byte_zero_per_output_without_the_outputs() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 2, 10);
    for key in [30, 31, 32] {
        let root = root_now(&s);
        let b = build(&mut s, Build::new(vec![payment(key, root), payment(key + 100, root)], key));
        s.apply_block(&b).unwrap();
    }
    let notes = s.notes().unwrap();
    let n = notes.next_index();
    assert!(n >= 8, "the matured coinbase notes and two outputs per payment: {n}");
    let all = view_tags_of(notes, 0, n).unwrap();
    assert_eq!((all.start, all.next_index, all.tags.len() as u64), (0, n, n), "one byte per output, nothing else");
    for i in 0..n {
        assert_eq!(all.tags[i as usize], notes.tag_field(i).unwrap().unwrap()[0], "output {i}");
    }
    let part = view_tags_of(notes, 2, 5).unwrap();
    assert_eq!((part.start, part.tags.as_slice()), (2, &all.tags[2..5]));
    assert_eq!(view_tags_of(notes, n, n + 10).unwrap().tags, Vec::<u8>::new(), "asking past the tip is empty, not an error");
}

/// Matrix row "View tags, range over the cap": `(0, u64::MAX)` is rejected with its own reason, before the range is clamped; a
/// range of exactly the cap is served.
#[test]
fn agc_service_view_tags_over_the_cap_are_rejected_with_their_own_reason() {
    let s = started(ModelCheck::default());
    let notes = s.notes().unwrap();
    match view_tags_of(notes, 0, u64::MAX) {
        Err(ViewTagError::RangeTooLarge { requested, max }) => assert_eq!((requested, max), (u64::MAX, MAX_VIEW_TAG_RANGE)),
        other => panic!("(0, u64::MAX) must be refused by its own reason, got {other:?}"),
    }
    assert!(matches!(view_tags_of(notes, 5, 5 + MAX_VIEW_TAG_RANGE + 1), Err(ViewTagError::RangeTooLarge { .. })));
    assert!(view_tags_of(notes, 0, MAX_VIEW_TAG_RANGE).is_ok(), "exactly the cap is served");
}

// ===============================================================================================================================
// Reachability (the matrix row was "Flag off"; the flag was removed by Story 2.6u)
// ===============================================================================================================================

/// Matrix row "Flag off", as it stands after Story 2.6u removed the note-model flag: nothing in the live tree outside the
/// allowlist names this story's service types, and the legacy coinbase function is still `reward + fees` (it has no width to penalise).
#[test]
fn agc_service_is_reachable_from_no_live_path() {
    let needles = [
        concat!("agc", "_service::"),
        concat!("Agc", "Mempool"),
        concat!("Agc", "CompactBlock"),
        concat!("Announced", "Block"),
        concat!("build", "_template"),
        concat!("rebuild", "_block"),
        concat!("serve", "_fetch"),
        concat!("Agc", "MinerConfig"),
        concat!("view_tags", "_of"),
    ];
    // The service and the state's own tests; the node's configuration reader (strings in, a checked key out: it builds no
    // template and pools no payment); and, line by line, the gRPC view-tag seam (`ViewTagSource`/`ViewTags`/`ViewTagError`),
    // which is `None` on every node as shipped.
    let allowed = [
        "base_layer/core/src/agc_service/",
        // Story 2.6s (DW-239): NARROWED from the whole `agc_state/` directory (19 files) to the five test files that name a needle.
        // The state's own sources are scanned like any live file.
        "base_layer/core/src/chain_storage/agc_state/tests/story_2_10.rs",
        // Story 17.18: the fee weight's tests build the coinbase-only template and drive the live push and fetch paths in process
        // (`#[cfg(test)]`, compiled into no node, NAMED BY EXACT FILE).
        "base_layer/core/src/chain_storage/agc_state/tests/story_17_18.rs",
        // Story 24.3: the placeholder's limit tests read the relay's and the lane's bounds (`#[cfg(test)]`, compiled into no node, NAMED BY EXACT FILE).
        "base_layer/core/src/chain_storage/agc_state/tests/story_24_3.rs",
        // Story 14.12: the pool, template and block share one memory of passed proofs; a `cfg(test)` file, NAMED BY EXACT FILE.
        "base_layer/core/src/chain_storage/agc_state/tests/story_14_12.rs",
        // Story 19.9 (D-912): the version-17, unknown-output-tag and replay tests read the ban class of a refusal through `FaultClass`
        // (`#[cfg(test)]`, compiled into no node, NAMED BY EXACT FILE).
        "base_layer/core/src/chain_storage/agc_state/tests/story_19_9.rs",
        "base_layer/core/src/chain_storage/agc_state/tests/story_2_6c.rs",
        "base_layer/core/src/chain_storage/agc_state/tests/story_2_6d.rs",
        "base_layer/core/src/chain_storage/agc_state/tests/story_2_6g.rs",
        "base_layer/core/src/chain_storage/agc_state/tests/story_2_6j.rs",
        // Story 4.5 (D-201): compact relay rides the pull transport on purpose (methods 5 and 6 of `t/agcsync/1`), so two files
        // name the relay's types: the RPC service (LIVE: `agc_node` registers it, so any peer can call methods 5 and 6) and the
        // compact client peer (NOT live, D-123: nothing outside tests constructs `CompactSyncPeer`; the node's sync loop still
        // takes full blocks). Narrow, by file; the test file is `#[cfg(test)]`. Nothing else in `base_node/` may name them.
        "base_layer/core/src/base_node/sync/agc_sync/service.rs",
        "base_layer/core/src/base_node/sync/agc_sync/compact.rs",
        "base_layer/core/src/chain_storage/agc_state/tests/story_4_5.rs",
        "base_layer/core/src/chain_storage/agc_state/tests/story_969.rs",
        // Story 16.16 (DW-519): the fetch path's budget and cache tests, and the frame tripwire, drive the same live RPC service in process (a `#[cfg(test)]`
        // file, compiled into no node, NAMED BY EXACT FILE like `story_4_5.rs`).
        "base_layer/core/src/chain_storage/agc_state/tests/story_16_16.rs",
        // Story 15.2 (DW-107): the pruned-read tests ask the live RPC service in process for a payments fetch and the ban class of a refusal
        // (`#[cfg(test)]`, compiled into no node, NAMED BY EXACT FILE).
        "base_layer/core/src/chain_storage/agc_state/tests/story_15_2.rs",
        // Story 2.20: the in-process end-to-end test of the item lane, the template and the block (`#[cfg(test)]`, compiled into no node).
        "base_layer/core/src/chain_storage/agc_state/tests/awards/story_2_20.rs",
        // Story 8.7d (D-206): the in-process tests of the Foundation's payments as the block's fourth list: the lane's kind 5, the template's
        // order and the reorg (`#[cfg(test)]`, compiled into no node).
        "base_layer/core/src/chain_storage/agc_state/tests/awards/story_8_7d.rs",
        // Story 10.2 (D-215): the in-process tests of the Foundation's term decision as the block's fifth list: the lane's kinds 6 and 7, the template's
        // prefix and the reorg (`#[cfg(test)]`, compiled into no node).
        "base_layer/core/src/chain_storage/agc_state/tests/awards/story_10_2.rs",
        // Story 10.4 (D-215): the in-process tests of an added city through the live state; one of them drives `AgcMempool::submit` (`#[cfg(test)]`,
        // compiled into no node). NAMED BY EXACT FILE.
        "base_layer/core/src/chain_storage/agc_state/tests/awards/story_10_4.rs",
        // Story 10.5 (D-215 item 3): the in-process tests of a removed city through the live state; the reorg test pools payments with `AgcMempool` and
        // the pool evicts the one naming the city the other branch removed (`#[cfg(test)]`, compiled into no node). NAMED BY EXACT FILE.
        "base_layer/core/src/chain_storage/agc_state/tests/awards/story_10_5.rs",
        // Story 13.8 (D-222): the in-process tests of byte 0's reserved range on the relay-fetch path name `agc_service::FaultClass` and
        // `FetchByShortIds` (`#[cfg(test)]`, compiled into no node). NAMED BY EXACT FILE.
        "base_layer/core/src/chain_storage/agc_state/tests/story_13_8.rs",
        // Story 14.8a (D-813): the in-process tests of the two-input payment's list through the live state; the roster test submits it to an
        // `AgcMempool` (`#[cfg(test)]`, compiled into no node). NAMED BY EXACT FILE.
        "base_layer/core/src/chain_storage/agc_state/tests/story_14_8a.rs",
        // Story 17.16: `template_takes_a_rekey_batch_first` builds templates beside the re-key's own live-chain helpers (`#[cfg(test)]`, compiled into
        // no node). NAMED BY EXACT FILE.
        "base_layer/core/src/chain_storage/agc_state/tests/story_16_24.rs",
        // Story 14.8a: the per-list junk charge's test names the mempool's junk-charge module in `agc_service` (JR-9 item 3 keeps that name
        // out of every file under chain_storage, this comment included: `agc_defence_is_not_on_the_block_path` scans for it)
        // (`#[cfg(test)]`, compiled into no node). NAMED BY EXACT FILE.
        "base_layer/core/src/validation/payment/tests/story_14_8a.rs",
        // Story 13.10 (J13.1-2), restored by Story 14.3: the in-process test that the pool hands the node's fatal signal to its payment check; it
        // builds an `AgcMempool` (`#[cfg(test)]`, compiled into no node). NAMED BY EXACT FILE.
        // Story 9.9 (D-138): the in-process tests of method 7 (`#[cfg(test)]`, compiled into no node; its driver double implements the trait's
        // `build_template` verb, never called), and the relay's SEND task: a live file by design, which names exactly the queue types
        // (`RelayItem`, `RelayQueue`, `SentLedger`) the host publishes admitted items on. It builds no template and pools no payment.
        "base_layer/core/src/chain_storage/agc_state/tests/story_9_9.rs",
        "applications/agc_node/src/agc_relay.rs",
        // Story 9.10 (D-139): the same shape for blocks: the in-process tests of method 8 (`#[cfg(test)]`) and the block push's SEND task, a live file
        // by design that names exactly the queue types (`BlockRelayQueue`, `RelayBlock`, `SentLedger`) the host publishes applied blocks on.
        "base_layer/core/src/chain_storage/agc_state/tests/story_9_10.rs",
        "applications/agc_node/src/agc_block_relay.rs",
        // Story 12.2 (D-213): the in-process tests of the verified-header set, the seed budget and the push slots (`#[cfg(test)]`, compiled into no
        // node): they name the host gate (`agc_service::header_gate`) and their driver double implements the trait's `build_template` verb (never called).
        "base_layer/core/src/chain_storage/agc_state/tests/story_12_2.rs",
        // Story 6.4 (D-224): the in-process tests of pruned mode: they build a host over LMDB and an in-process peer (`#[cfg(test)]`, compiled into no node),
        // and name the ban policy's `FaultClass` to show a pruning peer's refusal earns no class. NAMED BY EXACT FILE.
        "base_layer/core/src/chain_storage/agc_state/tests/story_6_4_pruning.rs",
        // Story 12.18 (D-216): Vikram's R2 and its companions drive the host gate (`agc_service::header_gate`) from the 12.7 test file (`#[cfg(test)]`, compiled into no node).
        "base_layer/core/src/chain_storage/agc_state/tests/story_12_7.rs",
        // Story 14.8 (D-233): the in-process test that a verifier FAULT is scored zero and a bad proof `FAILED_PROOF_PENALTY` reaches the junk defence's penalty
        // table (`#[cfg(test)]`, compiled into no node). NAMED BY EXACT FILE.
        "base_layer/core/src/validation/payment/tests/story_14_8.rs",
        // Story 12.4 (D-213): the ban policy lives in `agc_service` and the node names it in exactly two live files: the sync poll (it reports a
        // `ClaimNotMet` or a stalled stream to it and skips a banned peer) and the sink that carries a ban to the connectivity manager. Neither
        // builds a template or pools a payment. The in-process tests are `#[cfg(test)]`, compiled into no node.
        "base_layer/core/src/chain_storage/agc_state/tests/story_12_4.rs",
        // Story 12.13 (D-216): Vikram's V12.4-1 repro, moved into the tree; test-only, replays `submit_payment` against the pool and the ban policy.
        "base_layer/core/src/chain_storage/agc_state/tests/vikram_12_4_over_budget.rs",
        "applications/agc_node/src/agc_peer_sync.rs",
        "applications/agc_node/src/agc_ban.rs",
        "applications/agc_node/src/config.rs",
        // Story 2.6g (D-103): the host OWNS an empty `AgcMempool` and serves `build_template` on its own thread, by design; the trait
        // that declares the verb; the two RPC handlers that call it through the slot; and the readiness test double. Everything
        // else in `chain_storage` is still scanned. Story 2.6n MOVED the driver slot out of `blockchain_database.rs` into `ChainModelHandle` (in `chain_model_driver.rs`, listed below), so the old per-line exemption for `blockchain_database.rs` is gone: that file is now scanned in full, like every other.
        "base_layer/core/src/chain_storage/agc_selector.rs",
        "base_layer/core/src/chain_storage/chain_model_driver.rs",
        "applications/agc_node/src/grpc/agc_blocks.rs",
        // Story 16.14 (DW-944): the gRPC server's `#[cfg(test)]` driver double implements the trait's `build_template` verb; neither builds a template or pools a payment.
        "applications/agc_node/src/grpc/base_node_grpc_server.rs",
        // Story 3.3c: the three wallet-facing payment RPCs' handler (it reaches the engine only through the byte-typed driver, and its
        // test double implements the trait's `build_template` verb), and the `#[cfg(test)]` two-wallet end-to-end test, which mines
        // through `build_template` and is compiled into no node.
        "applications/agc_node/src/grpc/agc_payments.rs",
        "applications/agc_node/src/grpc/agc_payment_e2e.rs",
        // Story 12.14: the poll hand-off test (a fake peer and a fake chain model). A `#[cfg(test)]` file declared in `lib.rs` under that
        // attribute, so compiled into no node; NAMED BY EXACT FILE, never `agc_peer_sync.rs` (which is live code) or a directory.
        "applications/agc_node/src/agc_peer_sync_handoff_tests.rs",
        // Story 12.15 (D-216): the sync gate (live code beside `agc_peer_sync.rs`: it holds the proven ledger of `agc_service`, never a template
        // or a pool) and its virtual-time test, a `#[cfg(test)]` file compiled into no node, NAMED BY EXACT FILE.
        "applications/agc_node/src/agc_sync_gate.rs",
        "applications/agc_node/src/agc_peer_sync_gate_tests.rs",
        // Story 16.30 (D-823): the drop table (`agc_node --status` and the digest's rows) names `JunkDrop` from the live junk defence to count its refusals by reason.
        // Read-only: it counts and prints, and builds no template, pools no payment. NAMED BY EXACT FILE; an entry that covers no offending line fails below.
        "applications/agc_node/src/drop_table.rs",
        // Story 9.2 (D-131): the wallet-facing public-note read's handler. Like `agc_payments.rs` it reaches the engine only through the byte-typed
        // driver; its `#[cfg(test)]` driver double implements the trait's `build_template` verb (never called), which is the only line that names a needle.
        "applications/agc_node/src/grpc/agc_public_notes.rs",
        // Story 9.5 (D-131): the encrypted-output reads' handler, the same shape (the byte-typed driver only; the `#[cfg(test)]` double's `build_template`).
        "applications/agc_node/src/grpc/agc_encrypted_outputs.rs",
        // Story 16.26 (D-817): the digest's two read routes' handler, the same shape (the byte-typed driver only; its `#[cfg(test)]` double implements the trait's
        // `build_template` verb, never called, which is the only line that names a needle). NAMED BY EXACT FILE.
        "applications/agc_node/src/grpc/agc_digest_routes.rs",
        // Story 21.18: the header-range route's TEST file alone (its `#[cfg(test)]` driver double implements the trait's `build_template` verb, never called;
        // compiled into no node). The route's own file is not exempt. NAMED BY EXACT FILE. Admitted by the room: D-854 (Jean's condition owed: DW-1915).
        "applications/agc_node/src/grpc/agc_header_range/tests.rs",
        // Story 12.30 (D-231): the founder-checkpoint door's handler, the same shape (the byte-typed driver only; its two `#[cfg(test)]` doubles implement
        // the trait's `build_template` verb, never called, which is the only line that names a needle). NAMED BY EXACT FILE.
        "applications/agc_node/src/grpc/agc_checkpoint.rs",
        // Story 16.25 (main machine; entry added by the server, 2026-11-15): its `#[cfg(test)]` driver double implements the trait's `build_template` verb, never called; compiled into no node.
        "base_layer/core/src/chain_storage/agc_state/tests/story_16_25.rs",
        // Story 16.22: its tests drive `AgcMempool` (the conflict table beside the pool) and the host's `submit_payment` directly; `#[cfg(test)]`, compiled into no node.
        "base_layer/core/src/chain_storage/agc_state/tests/story_16_22.rs",
        // Story 15.3: the serving-budget test file wraps the driver and forwards its `build_template` verb; `#[cfg(test)]`, compiled into no node, builds no template.
        "base_layer/core/src/chain_storage/agc_state/tests/story_15_3.rs",
        // Story 4.7: its tests drive the relay, the pool and a driver double (the trait's `build_template` verb, never called); `#[cfg(test)]`, compiled into no node.
        "base_layer/core/src/chain_storage/agc_state/tests/story_4_7.rs",
        // Story 14.9 (D-811): the committed-payment test drives `AgcMempool` and `build_template` against a real state; `#[cfg(test)]`, compiled into no node.
        "base_layer/core/src/chain_storage/agc_state/tests/story_14_9.rs",
        // Story 16.37: the cross-network test offers payments proved on one network to another network's pool (admission refusal); `#[cfg(test)]`, compiled into no node.
        "base_layer/core/src/chain_storage/agc_state/tests/story_16_37.rs",
        // Story 17.17: the template-margin test builds templates through the service; `#[cfg(test)]`, compiled into no node.
        "base_layer/core/src/chain_storage/agc_state/tests/story_17_17.rs",
        // Story 17.21: the test-only seventh list's template-reserve test builds a template through the service; `#[cfg(test)]` and behind `test-list7`, compiled into no node.
        "base_layer/core/src/chain_storage/agc_state/tests/story_17_21.rs",
        // Story 23.3 (D-844, DW-1571/DW-1577): the order-of-checks and signature-memory tests drive `AgcMempool` and `build_template` against a real state; `#[cfg(test)]`, compiled into no node. NAMED BY EXACT FILE.
        "base_layer/core/src/chain_storage/agc_state/tests/awards/story_23_3.rs",
        "applications/agc_node/src/agc_state_ops.rs",
        // Stories 18.21, 19.2c and 24.7a (Story 16.40, D-926): test files of the state, each `#[cfg(test)]` and compiled into no node; they drive `AgcMempool`,
        // `build_template`, `FaultClass` and the host gate in process. NAMED BY EXACT FILE.
        "base_layer/core/src/chain_storage/agc_state/tests/story_18_21.rs",
        "base_layer/core/src/chain_storage/agc_state/tests/story_19_2c.rs",
        "base_layer/core/src/chain_storage/agc_state/tests/story_24_7a.rs",
        // Story 22.12 (Story 16.40, D-926): `agc_miner` (the regtest tool) calls `tari_core::agc_service::AgcMinerConfig::from_hex`, a pure parser of two hex
        // strings into a checked key, the same use as the `agc_node/src/config.rs` entry admitted above; it builds no template in the node, pools no payment and
        // holds no state. NAMED BY EXACT FILE.
        "applications/agc_node/src/bin/agc_miner.rs",
    ];
    let node = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut stack = vec![node.clone()];
    let (mut scanned, mut offenders) = (0usize, Vec::new());
    // Story 2.6s (D-108 §2, DW-239): the stale-entry check the sibling guards have. An entry is USED only if a file it covers holds a line
    // that would otherwise be an offender, so a moved or no-longer-needed exception fails here.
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
                let rel = path.strip_prefix(&node).unwrap().to_string_lossy().replace('\\', "/");
                let text = std::fs::read_to_string(&path).unwrap();
                let hits: Vec<usize> = text
                    .lines()
                    .enumerate()
                    .filter(|(_, line)| {
                        let is_the_seam = line.contains("ViewTag");
                        !line.trim_start().starts_with("//") && !is_the_seam && needles.iter().any(|needle| line.contains(needle))
                    })
                    .map(|(n, _)| n + 1)
                    .collect();
                if hits.is_empty() {
                    continue;
                }
                let covering: Vec<usize> = (0..allowed.len()).filter(|&i| rel.starts_with(allowed[i])).collect();
                if covering.is_empty() {
                    offenders.extend(hits.iter().map(|n| format!("{rel}:{n}")));
                } else {
                    for i in covering {
                        used[i] = true;
                    }
                }
            }
        }
    }
    assert!(scanned > 1_000, "the scan must have walked the node workspace ({scanned} files)");
    let stale: Vec<&str> = allowed.iter().zip(&used).filter(|(_, u)| !**u).map(|(a, _)| *a).collect();
    assert!(stale.is_empty(), "allowlist entries that exempt no offending line (renamed, moved or no longer needed?): {stale:?}");
    assert!(offenders.is_empty(), "this story's service is reachable from a live path: {offenders:?}");
    let legacy = rules();
    let reward = legacy.consensus_manager().get_block_reward_at(1);
    assert_eq!(legacy.consensus_manager().calculate_coinbase_and_fees(1, &[]).unwrap(), reward, "the legacy coinbase is reward + fees, unchanged");
}

// ===============================================================================================================================
// Review patches: the bytes path, the failed restore, the re-offer cap, the fault classification, stuck clearing
// ===============================================================================================================================

/// An empty block (it encodes canonically) refused after its proof of work, for a wrong `note_root`.
fn refusable_empty_block<V: PaymentCheck>(s: &mut AgcChainState<V>, seed: u64) -> AgcBlock {
    build(s, Build { note_root: Some(small(9_999)), ..Build::new(Vec::new(), seed) })
}

/// A block refused through `apply_block_bytes` is listed; the same bytes resubmitted get `BadBlock` and cost no proof of work
/// and no payment check; and the entry is the same whichever way the block comes back (bytes then decoded, decoded then bytes).
#[test]
fn agc_state_a_block_refused_as_bytes_is_listed_and_the_bytes_and_the_decoded_block_hit_one_entry() {
    let check = ModelCheck::default();
    let mut s = started(check.clone());
    extend(&mut s, 3, 10);
    let block = refusable_empty_block(&mut s, 61);
    let bytes = block.to_bytes().unwrap();
    let e = s.apply_block_bytes(&bytes).expect_err("wrong note_root");
    assert!(matches!(e, AgcStateError::NoteRootMismatch { .. }), "{e:?}");
    assert_eq!(s.bad_blocks().len(), 1);
    let (calls, pow) = (check.calls.get(), s.hooks.pow_verifications.get());
    assert!(matches!(s.apply_block_bytes(&bytes), Err(AgcStateError::BadBlock { .. })));
    assert!(matches!(s.apply_block(&block), Err(AgcStateError::BadBlock { .. })), "bytes first, then decoded: one entry");
    assert_eq!((check.calls.get(), s.hooks.pow_verifications.get()), (calls, pow), "no payment check, no proof of work");
    assert_eq!(s.bad_blocks().len(), 1);

    // The reverse: decoded first, then the same block as bytes.
    let mut t = started(ModelCheck::default());
    extend(&mut t, 3, 10);
    let block = refusable_empty_block(&mut t, 62);
    assert!(matches!(t.apply_block(&block), Err(AgcStateError::NoteRootMismatch { .. })));
    let pow = t.hooks.pow_verifications.get();
    assert!(matches!(t.apply_block_bytes(&block.to_bytes().unwrap()), Err(AgcStateError::BadBlock { .. })));
    assert_eq!(t.hooks.pow_verifications.get(), pow);
    assert_eq!(t.bad_blocks().len(), 1);
}

/// If the restore itself fails, `RestoreFailed` is returned, the state is poisoned and refuses the next mutating call.
#[test]
fn agc_state_a_failed_restore_is_restore_failed_and_poisons_the_state() {
    let (mut x, mut y, _) = two_states_sharing(6);
    let old = extend(&mut x, 3, 100);
    let mut new = extend(&mut y, 2, 200);
    let root_y = root_now(&y);
    let bad = payment(5, root_y);
    let third = build(&mut y, Build::new(vec![bad.clone()], 202));
    new.push(third);
    x.validator.refuse = Some(bad.nullifier);
    // The reorg's own batches: 3 rewinds and 2 applies; the 6th batch is the restore's first rewind.
    x.inject_fault_in_batch(5, Some(0));
    x.hooks.skip_fork_choice = true; // this exercises the restore, not the branch's strength (see `reorg_in_tests`)
    let e = x.reorg_or_restore(6, &new, &old).expect_err("the restore fails");
    x.hooks.skip_fork_choice = false;
    assert!(matches!(e, AgcStateError::RestoreFailed { .. }), "{e:?}");
    assert!(matches!(x.tip(), Err(AgcStateError::Poisoned(_))), "the state is poisoned");
    assert!(matches!(x.apply_block(&old[0]), Err(AgcStateError::Poisoned(_))), "and the next mutating call is refused");
    assert!(matches!(x.rewind_to(3), Err(AgcStateError::Poisoned(_))));
}

/// `on_reorg` stops offering abandoned payments back at its cap and says it was truncated.
#[test]
fn agc_mempool_on_reorg_truncates_at_its_cap_and_says_so() {
    let (mut x, mut y, _) = two_states_sharing(4);
    let root = root_now(&x);
    let a5 = build(&mut x, Build::new(vec![payment(1, root), payment(2, root), payment(3, root)], 300));
    x.apply_block(&a5).unwrap();
    let b5 = build(&mut y, Build::new(Vec::new(), 400));
    y.apply_block(&b5).unwrap();
    reorg_in_tests(&mut x, 4, std::slice::from_ref(&b5)).unwrap();
    let mut pool = AgcMempool::new(ModelCheck::default());
    pool.set_reorg_readd_cap(2);
    let report = pool.on_reorg(&x, std::slice::from_ref(&a5)).unwrap();
    assert_eq!((report.readded, report.truncated), (2, true));
    assert_eq!(pool.len(), 2, "only the first two were tried");
    let mut roomy = AgcMempool::new(ModelCheck::default());
    let all = roomy.on_reorg(&x, std::slice::from_ref(&a5)).unwrap();
    assert_eq!((all.readded, all.truncated), (3, false));
}

/// A refusal that is this machine's (a payment `Internal` error, a verifier that was down, storage, a poisoned state) is not a
/// verdict on the block; the block's own faults are.
#[test]
fn agc_state_is_the_blocks_fault_excludes_internal_and_verifier_unavailable_payment_errors() {
    let payment_err = |reason| AgcStateError::Payment { index: 0, reason };
    assert!(!payment_err(RejectReason::Internal("disk".into())).is_the_blocks_fault());
    assert!(!payment_err(RejectReason::VerifierUnavailable("bb".into())).is_the_blocks_fault());
    assert!(payment_err(RejectReason::ProofVerificationFailed).is_the_blocks_fault());
    assert!(payment_err(RejectReason::RootNotInWindow).is_the_blocks_fault());
    assert!(!AgcStateError::Poisoned("x".into()).is_the_blocks_fault());
    assert!(!AgcStateError::NotInitialised.is_the_blocks_fault());
    assert!(!AgcStateError::WrongHeight { tip: 1, got: 5 }.is_the_blocks_fault());
    assert!(AgcStateError::NoteRootMismatch { recomputed: [0; 32], claimed: [1; 32] }.is_the_blocks_fault());
}

/// D-82 / D-62 §2: a later reorg onto an UNRELATED, weaker-than-refused branch does NOT clear the report; one that brings the
/// node's chain to the refused branch's work does. And a refusal by `rewind_to` inside `reorg` is reported too.
#[test]
fn agc_state_the_stuck_report_is_cleared_only_by_reaching_the_refused_branchs_work_and_a_refused_rewind_inside_reorg_is_reported() {
    let (mut x, mut y, common) = two_states_sharing(6);
    let a = extend(&mut x, 6, 100); // tip 12
    let deep = extend(&mut y, 7, 200); // forks at 6, 7 blocks: heavier
    x.set_max_rewind_depth(3);
    x.choose_fork(6, &deep).expect_err("too deep");
    assert!(x.stuck().is_some());
    let followable = |upto: usize, key: u64, n: u64| {
        let mut z = started(ModelCheck::default());
        for b in common.iter().chain(&a[..upto]) {
            z.apply_block(b).unwrap();
        }
        let branch = extend(&mut z, n, key);
        (z, branch)
    };
    // A branch forking at 10 (depth 2) that leaves the chain at 12 blocks: followable, but still short of the refused 13.
    let (_z, equal_height) = followable(4, 300, 2);
    reorg_in_tests(&mut x, 10, &equal_height).expect("a followable reorg");
    assert_eq!(x.tip_height().unwrap(), Some(12));
    assert!(x.stuck().is_some(), "a reorg onto some other branch is not following the heaviest chain: still stuck");
    // One more block of its own brings the chain to the work of the refused branch.
    extend(&mut x, 1, 400);
    assert!(x.stuck().is_none(), "the node's chain now has the refused branch's work: no longer stuck");

    // `rewind_to` refusing inside `reorg`, after `validate_branch` passed.
    let (mut p, _a, b, _) = forked(3, 3);
    p.hooks.rewind_floor_override = Some(100);
    let e = reorg_in_tests(&mut p, 6, &b).expect_err("the rewind is refused");
    assert!(matches!(e, AgcStateError::RewindBelowRetention { .. }), "{e:?}");
    let report = p.stuck().expect("reported").clone();
    assert_eq!((report.fork_height, report.branch_len, report.refusals), (6, 3, 1));
}

// ============================================================================================================================
// The second pass (D-63): fork choice, the bound, durable poison and the operator's repair, `reload`'s alignment, the content
// counters, the named width state, the post-commit root read, and the pinned rejection set.
// ============================================================================================================================

use crate::chain_storage::{
    atomic::LmdbAtomicStore as Lmdb,
    block_width::BlockWidthWindows,
    kv::MemKvStore,
};

/// **DW-124: fork choice is an argument of `reorg`, made by the consensus comparer.** A branch with the same accumulated work
/// as the chain it replaces is refused (`swap_to_highest_pow_chain` refuses an equal one) and nothing is written; a branch with
/// more work is accepted; and a `ForkChoice` made for one reorg cannot start another.
#[test]
fn agc_state_a_reorg_needs_a_branch_with_strictly_more_work_and_writes_nothing_when_it_has_not() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100); // the chain being replaced: 3 blocks of work above the fork
    let equal = extend(&mut y, 3, 200);
    let before = fingerprint(&x);

    let e = x.choose_fork(6, &equal).expect_err("an equal branch is not stronger");
    assert!(matches!(e, AgcStateError::NotHeavier { replaced: 3, replacing: 3 }), "{e:?}");
    assert_eq!(fingerprint(&x), before, "nothing was written");
    // One more block of work on the same fork: stronger.
    let mut longer = equal.clone();
    longer.push(build(&mut y, Build::new(Vec::new(), 203)));
    y.apply_block(longer.last().unwrap()).unwrap();
    let choice = x.choose_fork(6, &longer).expect("a stronger branch");
    assert_eq!((choice.fork_height(), choice.replaced_work(), choice.replacing_work()), (6, 3, 4));
    let applied = x.reorg(&longer, choice).expect("the reorg runs");
    assert_eq!(applied.len(), 4);
    assert_eq!(x.tip().unwrap(), y.tip().unwrap());
}

/// A weaker branch (fewer blocks of the same difficulty) is refused for the same reason, also through `reorg_or_restore`.
#[test]
fn agc_state_a_weaker_branch_is_refused_by_the_comparer_and_reorg_or_restore_restores_nothing() {
    let (mut x, mut y, _) = two_states_sharing(6);
    let old = extend(&mut x, 4, 100);
    let weak = extend(&mut y, 2, 200);
    let before = fingerprint(&x);
    match x.reorg_or_restore(6, &weak, &old).unwrap() {
        ReorgOutcome::Refused { cause: AgcStateError::NotHeavier { replaced: 4, replacing: 2 }, restored: false } => {},
        other => panic!("{other:?}"),
    }
    assert_eq!(fingerprint(&x), before);
}

/// **A `ForkChoice` is for one reorg.** One made for branch A is refused for branch B, and one made at a tip the chain has left
/// is refused: both before anything is written. (A caller cannot keep a choice and reuse it after the chain moved.)
#[test]
fn agc_state_a_fork_choice_made_for_another_reorg_is_stale_and_writes_nothing() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 2, 100);
    let mut a = extend(&mut y, 2, 200);
    a.push(build(&mut y, Build::new(Vec::new(), 203)));
    y.apply_block(a.last().unwrap()).unwrap();
    // Another branch of the same length, from another key base, on a third state.
    let (_, mut z, _) = two_states_sharing(6);
    let mut b = extend(&mut z, 2, 300);
    b.push(build(&mut z, Build::new(Vec::new(), 303)));

    let choice_a = x.choose_fork(6, &a).expect("A is stronger");
    let before = fingerprint(&x);
    let e = x.reorg(&b, choice_a.clone()).expect_err("a choice for A is not a choice for B");
    assert!(matches!(e, AgcStateError::StaleForkChoice), "{e:?}");
    assert_eq!(fingerprint(&x), before, "nothing was written");
    let e = x.reorg(&a[..2], choice_a.clone()).expect_err("nor for a shorter A");
    assert!(matches!(e, AgcStateError::StaleForkChoice), "{e:?}");

    // The chain moves: a block is added on top of its tip. The old choice names a tip the chain has left.
    let next = build(&mut x, Build::new(Vec::new(), 77));
    x.apply_block(&next).unwrap();
    let e = x.reorg(&a, choice_a).expect_err("the chain moved on");
    assert!(matches!(e, AgcStateError::StaleForkChoice), "{e:?}");
}

/// **There is one way to get a `ForkChoice`, and it asks the comparer** (D-63 §1: "not a `bool`, never a re-implementation"). A
/// source scan, like the flag-off scan: `agc_state` itself contains no construction of one and no comparison of work, and
/// `fork_choice.rs` constructs it in exactly one place, behind `ChainStrengthComparer::compare`.
#[test]
fn agc_state_a_fork_choice_is_constructed_in_exactly_one_place_and_only_after_the_consensus_comparer_said_greater() {
    let module = include_str!("../mod.rs");
    let fork = include_str!("../fork_choice.rs");
    assert!(!module.contains("ForkChoice {"), "agc_state must not construct a ForkChoice itself");
    assert_eq!(fork.matches("Ok(ForkChoice {").count(), 1, "one constructor");
    assert!(fork.contains("comparer.compare(&replacing, &replaced) == std::cmp::Ordering::Greater"), "strictly greater, by the comparer");
    assert!(module.contains("self.rules.chain_strength_comparer()"), "the consensus manager's comparer, not another");
    assert!(!module.contains("total_accumulated_difficulty"), "agc_state does not learn what heavier means (NFR4)");
    assert!(!module.contains("is_heavier"), "no bool stands in for the comparison");
    // `reorg` takes the value, not a flag.
    assert!(module.contains("pub fn reorg(&mut self, new_branch: &[AgcBlock], choice: ForkChoice)"));
}

/// **The bound, restated (D-63 §2)**: a duplicate nullifier in a branch block is a pure function of the block, and `reorg`
/// refuses it before the first write by the same function the apply uses, so the two give one reason, and no proof of work is
/// spent on the block that carries it.
#[test]
fn agc_state_a_reorg_refuses_a_branchs_duplicate_nullifier_before_the_first_write_with_the_applys_own_reason() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100);
    let mut branch = extend(&mut y, 1, 200);
    let a = payment(7, root_now(&y));
    let bad = build(&mut y, Build::unchecked(vec![a.clone(), a], 201));
    branch.push(bad.clone());
    let before = fingerprint(&x);
    let pows = x.hooks.pow_verifications.get();

    let e = x.choose_fork(6, &branch).expect_err("a duplicate nullifier");
    assert!(matches!(e, AgcStateError::DuplicateNullifierInBlock { index: 1 }), "{e:?}");
    assert_eq!(fingerprint(&x), before, "nothing was written");
    assert_eq!(x.hooks.pow_verifications.get() - pows, 1, "the first block's proof of work, and none for the block that cannot be valid");
    // The apply gives the same reason for the same block.
    let apply_err = y.apply_block(&bad).expect_err("the apply refuses it too");
    assert_eq!(format!("{e:?}"), format!("{apply_err:?}"));
}

// ---- DW-127: durable poison and the operator's repair -------------------------------------------------------------------

fn lmdb(dir: &std::path::Path) -> Box<dyn crate::chain_storage::atomic::AtomicStore> {
    Box::new(Lmdb::open(dir, tari_storage::lmdb_store::LMDBConfig::default()).unwrap())
}

fn open_at(dir: &std::path::Path) -> Result<AgcChainState<ModelCheck>, AgcStateError> {
    AgcChainState::open_with(NET, rules(), lmdb(dir), ModelCheck::default(), randomx())
}

/// Poisons a state on `dir` the way a failed rebuild does, with `n` blocks on the chain.
fn poisoned_store(dir: &std::path::Path, n: u64) -> Vec<AgcBlock> {
    let mut s = reopen(dir);
    s.apply_genesis().unwrap();
    let blocks = extend(&mut s, n, 10);
    let root = root_now(&s);
    let block = build(&mut s, Build::new(vec![payment(1, root)], 77));
    s.inject_fault_at(Some(0));
    s.hooks.fail_reload = true;
    let err = s.apply_block(&block).expect_err("the commit fails and so does the rebuild");
    assert!(matches!(err, AgcStateError::Poisoned(_)), "{err:?}");
    blocks
}

/// **DW-127 (D-63 §3): the poison survives a restart, says why, and is never cleared by the thing that set it.** A restart over
/// a poisoned store does not start; it says why; a second restart does not start either (opening is not a repair).
#[test]
fn agc_state_a_poisoned_store_stays_poisoned_across_restarts_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    poisoned_store(dir.path(), 4);
    for attempt in 0..2 {
        let e = open_at(dir.path()).err().expect("a poisoned store does not open");
        match e {
            AgcStateError::DurablyPoisoned { reason } => {
                assert!(reason.contains("the rebuild from the store failed"), "attempt {attempt}: {reason}");
                assert!(reason.contains("height 4"), "it records where the chain index was: {reason}");
            },
            other => panic!("attempt {attempt}: {other:?}"),
        }
    }
}

/// **The repair rewinds to a named height and clears the marker; the store opens, is aligned and applies blocks again.**
#[test]
fn agc_state_the_operators_repair_rewinds_to_a_named_height_clears_the_marker_and_the_store_opens_again() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = poisoned_store(dir.path(), 4);
    // A repair that is refused leaves the marker where it was: above the tip, then below nothing a human named correctly.
    let refused = AgcChainState::<ModelCheck>::repair_rewind(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), 9, &RepairConfirmation::naming(9))
        .expect_err("above the tip");
    assert!(matches!(refused, AgcStateError::RepairRefused(_)), "{refused:?}");
    assert!(matches!(open_at(dir.path()), Err(AgcStateError::DurablyPoisoned { .. })), "a refused repair clears nothing");

    let report =
        AgcChainState::<ModelCheck>::repair_rewind(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), 2, &RepairConfirmation::naming(2)).unwrap();
    assert_eq!((report.from_height, report.to_height), (4, 2));
    assert!(report.cleared_marker.unwrap().contains("the rebuild from the store failed"));

    let mut s = open_at(dir.path()).expect("the repaired store opens");
    assert_eq!(s.tip_height().unwrap(), Some(2));
    s.check_aligned().expect("and is aligned, contents included");
    // And it is a working chain: the blocks it rewound past apply again.
    s.apply_block(&blocks[2]).unwrap();
    s.apply_block(&blocks[3]).unwrap();
    assert_eq!(s.tip_height().unwrap(), Some(4));
    drop(s);
    // Repairing an unmarked store to its own tip is a no-op that says so.
    let again =
        AgcChainState::<ModelCheck>::repair_rewind(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), 4, &RepairConfirmation::naming(4)).unwrap();
    assert_eq!((again.from_height, again.to_height, again.cleared_marker), (4, 4, None));
}

/// The repair is the only thing that clears the marker, and it checks the alignment first: a store whose engines are not at one
/// height is repaired by naming a height every engine has, and one that cannot be is refused and stays poisoned.
#[test]
fn agc_state_a_repair_asserts_alignment_before_clearing_the_marker_and_refuses_a_height_an_engine_lacks() {
    let dir = tempfile::tempdir().unwrap();
    poisoned_store(dir.path(), 5);
    // Make the nullifier set's count wrong, as a divergent disk would.
    {
        let mut raw = Lmdb::open(dir.path(), tari_storage::lmdb_store::LMDBConfig::default()).unwrap();
        raw.commit_batch(&[StagedOp {
            table: AgcTable::NullifiersByHeight,
            key: vec![0xFE],
            value: Some(99u64.to_be_bytes().to_vec()),
        }])
        .unwrap();
    }
    // Rewinding to 3 leaves the count wrong (the by-height records are fine, so it is not recomputed): still misaligned, still
    // poisoned, and the failure is NotAligned, named.
    let e = AgcChainState::<ModelCheck>::repair_rewind(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), 3, &RepairConfirmation::naming(3))
        .expect_err("a count that is wrong");
    assert!(matches!(e, AgcStateError::NotAligned(_)), "{e:?}");
    assert!(matches!(open_at(dir.path()), Err(AgcStateError::DurablyPoisoned { .. })), "the marker stands");
}

// ---- the repair also checks the tables no header commits to ------------------------------------------------------------------

/// A chain of six blocks whose fourth carries two one-input payments and a two-input one, so that the spent set holds four rows.
fn store_with_spends(dir: &std::path::Path) {
    let mut s = reopen(dir);
    s.apply_genesis().unwrap();
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let block = build(&mut s, Build::new(vec![payment(1, root), payment(2, root)], 77).with_two_input(vec![two_input(1, root)]));
    s.apply_block(&block).unwrap();
    extend(&mut s, 2, 20);
}

/// Writes `ops` into the closed store, as a faulty disk would.
fn damage(dir: &std::path::Path, ops: &[StagedOp]) {
    let mut raw = Lmdb::open(dir, tari_storage::lmdb_store::LMDBConfig::default()).unwrap();
    raw.commit_batch(ops).unwrap();
}

/// A city that minted one unit at epoch 0, when nothing had accrued: no chain can hold this row.
fn a_city_row_damaged() -> StagedOp {
    let mut row = vec![0u8; 7 * 16 + 1 + 4];
    row[7 * 16 - 1] = 1; // `minted`, the seventh counter
    StagedOp { table: AgcTable::CityCounters, key: 7u32.to_be_bytes().to_vec(), value: Some(row) }
}

/// The repair to `target` rewinds, finds the damage, names the check and leaves the store refusing to open.
fn assert_the_repair_finds(dir: &std::path::Path, target: u64, check: &str) {
    let e = AgcChainState::<ModelCheck>::repair_rewind(NET, rules(), lmdb(dir), ModelCheck::default(), randomx(), target, &RepairConfirmation::naming(target))
        .expect_err(check);
    assert!(
        matches!(&e, AgcStateError::RepairFoundDamage(m) if m.contains(check) && m.contains(crate::chain_storage::agc_state::RESYNC_FROM_SCRATCH)),
        "{e:?}"
    );
    assert!(matches!(open_at(dir), Err(AgcStateError::DurablyPoisoned { .. })), "the store stays poisoned");
}

/// A damaged city row in a poisoned store, which the rewind does not touch: the repair refuses it.
#[test]
fn agc_state_a_repair_refuses_a_damaged_city_row_that_the_rewind_does_not_touch() {
    let dir = tempfile::tempdir().unwrap();
    poisoned_store(dir.path(), 4);
    damage(dir.path(), &[a_city_row_damaged()]);
    assert_the_repair_finds(dir.path(), 2, "the city counters check failed");
}

/// A row lost from the spent set while its stored count stays: the alignment passes (it reads the count), the repair does not.
#[test]
fn agc_state_a_repair_refuses_a_spent_set_that_has_lost_a_row() {
    let dir = tempfile::tempdir().unwrap();
    store_with_spends(dir.path());
    reopen(dir.path()).poison_for_test("a fault of the test".into());
    let nullifier = payment(1, [0; 32]).nullifier;
    damage(dir.path(), &[StagedOp { table: AgcTable::Nullifiers, key: nullifier.to_vec(), value: None }]);
    assert_the_repair_finds(dir.path(), 5, "the spent set check failed");
}

/// A Foundation balance that its boundaries and records do not leave is refused.
#[test]
fn agc_state_a_repair_refuses_a_damaged_foundation_balance() {
    let dir = tempfile::tempdir().unwrap();
    poisoned_store(dir.path(), 4);
    let balance = {
        let raw = Lmdb::open(dir.path(), tari_storage::lmdb_store::LMDBConfig::default()).unwrap();
        let row = raw.get(AgcTable::Foundation, &[0x01]).unwrap().expect("the balance row");
        u128::from_be_bytes(row.try_into().unwrap())
    };
    damage(dir.path(), &[StagedOp { table: AgcTable::Foundation, key: vec![0x01], value: Some((balance + 1).to_be_bytes().to_vec()) }]);
    assert_the_repair_finds(dir.path(), 2, "the Foundation balance check failed");
}

/// A store with no marker (a stuck node is repaired too) that the repair finds damaged is marked then, so no restart opens it.
#[test]
fn agc_state_a_repair_of_an_unmarked_store_marks_it_when_it_finds_damage() {
    let dir = tempfile::tempdir().unwrap();
    store_with_spends(dir.path());
    damage(dir.path(), &[a_city_row_damaged()]);
    drop(open_at(dir.path()).expect("no start reads the city rows"));
    assert_the_repair_finds(dir.path(), 5, "the city counters check failed");
}

/// An honest store with payments, credits to cities and an epoch boundary still repairs, down to the genesis.
#[test]
fn agc_state_an_honest_store_with_spends_and_a_boundary_still_repairs() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        extend(&mut s, 3, 10);
        let root = root_now(&s);
        let two = crate::validation::payment::TwoInputPayment { owed_a: 11, owed_b: 13, ..two_input(1, root) };
        let block = build(&mut s, Build::new(vec![owing(1, root, 3, 1_000)], 77).with_two_input(vec![two]));
        s.apply_block(&block).unwrap();
        extend(&mut s, 9, 20);
        s.poison_for_test("a fault of the test".into());
    }
    // At the tip nothing is rewound; 11 is past the boundary at 10; 4 holds the payments; 3 and 0 have none.
    for target in [13, 11, 4, 3, 0] {
        AgcChainState::<ModelCheck>::repair_rewind(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), target, &RepairConfirmation::naming(target))
            .unwrap_or_else(|e| panic!("repair to {target}: {e}"));
        assert_eq!(open_at(dir.path()).expect("the repaired store opens").tip_height().unwrap(), Some(target));
    }
}

// ---- DW-165, DW-166, DW-167 (Story 2.6d): the repair is a command, the marker survives its store, a repair is confirmed ------

/// A store whose writes can be made to fail from outside: the thing that set the poison, failing again when the poison tries to
/// record itself. It delegates everything else to a real LMDB environment, **including the sidecar location**.
struct FailingStore {
    inner: Lmdb,
    failing: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl crate::chain_storage::atomic::AtomicStore for FailingStore {
    fn get(&self, table: AgcTable, key: &[u8]) -> Result<Option<Vec<u8>>, crate::chain_storage::kv::StoreError> {
        self.inner.get(table, key)
    }

    fn seek_prefix(
        &self,
        table: AgcTable,
        prefix: &[u8],
        from: &[u8],
    ) -> Result<Option<(Vec<u8>, Vec<u8>)>, crate::chain_storage::kv::StoreError> {
        self.inner.seek_prefix(table, prefix, from)
    }

    fn commit_batch(&mut self, ops: &[StagedOp]) -> Result<(), crate::chain_storage::kv::StoreError> {
        if self.failing.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(crate::chain_storage::kv::StoreError::Backend("the store cannot be written".into()));
        }
        self.inner.commit_batch(ops)
    }

    fn poison_sidecar(&self) -> Option<crate::chain_storage::agc_state::sidecar::PoisonSidecar> {
        self.inner.poison_sidecar()
    }

    fn inject_fault_in_batch(&mut self, batches_to_skip: usize, index: Option<usize>) {
        self.inner.inject_fault_in_batch(batches_to_skip, index);
    }

    fn snapshot(&self) -> Result<Vec<crate::chain_storage::atomic::Row>, crate::chain_storage::kv::StoreError> {
        self.inner.snapshot()
    }
}

/// Poisons a state on `dir` **while its store cannot be written at all**, so the in-store marker cannot land. Returns the blocks.
fn poisoned_over_a_store_that_cannot_record_it(dir: &std::path::Path, n: u64) -> Vec<AgcBlock> {
    let failing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let store = FailingStore {
        inner: Lmdb::open(dir, tari_storage::lmdb_store::LMDBConfig::default()).unwrap(),
        failing: failing.clone(),
    };
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(store), ModelCheck::default(), randomx()).unwrap();
    s.apply_genesis().unwrap();
    let blocks = extend(&mut s, n, 10);
    let root = root_now(&s);
    let block = build(&mut s, Build::new(vec![payment(1, root)], 77));
    // From here nothing can be written, and the rebuild fails: the poison cannot write its own marker into the store.
    failing.store(true, std::sync::atomic::Ordering::SeqCst);
    s.hooks.fail_reload = true;
    let err = s.apply_block(&block).expect_err("the commit fails and so does the rebuild");
    assert!(matches!(err, AgcStateError::Poisoned(_)), "{err:?}");
    blocks
}

/// **DW-166 (D-81 §7), the failure path: the poison marker must not live only in the store it is marking.** The store cannot be
/// written when the poison tries to record itself, so the in-store marker never lands. Before the sidecar, only a log line
/// remained and a restart opened UNMARKED over the very store that caused the poison. Now a restart over a HEALTHY handle on the
/// same data is still refused, with the reason, because the sidecar was written first and by a mechanism the store does not touch.
#[test]
fn agc_state_the_poison_marker_survives_a_store_that_cannot_write_it() {
    let dir = tempfile::tempdir().unwrap();
    poisoned_over_a_store_that_cannot_record_it(dir.path(), 4);
    // The in-store marker is NOT there: the store never accepted the write.
    {
        let raw = Lmdb::open(dir.path(), tari_storage::lmdb_store::LMDBConfig::default()).unwrap();
        use crate::chain_storage::atomic::AtomicStore;
        assert_eq!(raw.get(AgcTable::Chain, &[0xFD]).unwrap(), None, "the store row was never written: the premise of the test");
    }
    // ...and the sidecar is, so a restart over the store (healthy now) does not open it.
    assert!(dir.path().join(crate::chain_storage::agc_state::sidecar::SIDECAR_FILE_NAME).exists());
    let e = open_at(dir.path()).err().expect("a restart over the poisoned store must be refused");
    match e {
        AgcStateError::DurablyPoisoned { reason } => {
            assert!(reason.contains("the rebuild from the store failed"), "it says why: {reason}");
            assert!(reason.contains("height 4"), "and where the chain index was: {reason}");
        },
        other => panic!("{other:?}"),
    }
    // A second restart does not clear it either (opening is not a repair).
    assert!(matches!(open_at(dir.path()), Err(AgcStateError::DurablyPoisoned { .. })));
}

/// The sidecar alone is enough to repair from: the repair names a height, reports what the sidecar said as the marker it
/// cleared, and removes the sidecar, after which the store opens and carries on.
#[test]
fn agc_state_a_repair_clears_the_sidecar_and_the_store_opens_again() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = poisoned_over_a_store_that_cannot_record_it(dir.path(), 4);
    let report = AgcChainState::<ModelCheck>::repair_rewind(
        NET,
        rules(),
        lmdb(dir.path()),
        ModelCheck::default(),
        randomx(),
        2,
        &RepairConfirmation::naming(2),
    )
    .unwrap();
    assert_eq!((report.from_height, report.to_height), (4, 2));
    assert!(report.cleared_marker.expect("the sidecar's reason is reported").contains("the rebuild from the store failed"));
    assert!(!dir.path().join(crate::chain_storage::agc_state::sidecar::SIDECAR_FILE_NAME).exists(), "the sidecar is gone");
    let mut s = open_at(dir.path()).expect("the repaired store opens");
    assert_eq!(s.tip_height().unwrap(), Some(2));
    s.apply_block(&blocks[2]).unwrap();
}

/// The sidecar keeps the FIRST reason (a later fault does not rewrite why the first one happened), and a sidecar that cannot be
/// parsed is still a poison marker: the store is not opened over it.
#[test]
fn agc_state_the_sidecar_keeps_the_first_reason_and_an_unreadable_one_still_refuses() {
    use crate::chain_storage::agc_state::sidecar::PoisonSidecar;
    let dir = tempfile::tempdir().unwrap();
    let sc = PoisonSidecar::in_dir(dir.path());
    assert_eq!(sc.read().unwrap(), None);
    sc.write("first", Some(7)).unwrap();
    sc.write("second", Some(9)).unwrap();
    let note = sc.read().unwrap().expect("present");
    assert_eq!((note.reason.as_str(), note.tip_height), ("first", Some(7)));
    // Garbage in the file: still a marker.
    std::fs::write(sc.path(), b"not json").unwrap();
    let note = sc.read().unwrap().expect("a corrupt sidecar is still a sidecar");
    assert!(note.reason.contains("unparseable"), "{note:?}");
    sc.clear().unwrap();
    assert_eq!(sc.read().unwrap(), None);
    sc.clear().unwrap();
}

/// **DW-167 (D-81 §7): the dry run prints exactly what the repair would discard, and writes nothing.**
#[test]
fn agc_state_a_repair_dry_run_lists_exactly_the_blocks_it_would_discard_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = poisoned_store(dir.path(), 5);
    let before = {
        use crate::chain_storage::atomic::AtomicStore;
        Lmdb::open(dir.path(), tari_storage::lmdb_store::LMDBConfig::default()).unwrap().snapshot().unwrap()
    };
    let plan = AgcChainState::<ModelCheck>::repair_plan(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), 3)
        .unwrap();
    assert_eq!((plan.from_height, plan.to_height), (5, 3));
    let heights: Vec<u64> = plan.discards.iter().map(|d| d.height).collect();
    assert_eq!(heights, vec![4, 5], "exactly the blocks above the named height, lowest first");
    assert_eq!(plan.discards[0].hash.as_slice(), blocks[3].hash_for_network(NET).as_slice(), "with their hashes");
    assert!(plan.marker.as_deref().is_some_and(|m| m.contains("the rebuild from the store failed")), "{:?}", plan.marker);
    // Nothing was written: every row of every table is what it was, and the store is still poisoned.
    let after = {
        use crate::chain_storage::atomic::AtomicStore;
        Lmdb::open(dir.path(), tari_storage::lmdb_store::LMDBConfig::default()).unwrap().snapshot().unwrap()
    };
    assert_eq!(before, after, "a dry run writes nothing");
    assert!(matches!(open_at(dir.path()), Err(AgcStateError::DurablyPoisoned { .. })));
    // The dry run refuses what the repair would refuse.
    let e = AgcChainState::<ModelCheck>::repair_plan(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), 9)
        .expect_err("above the tip");
    assert!(matches!(e, AgcStateError::RepairRefused(_)), "{e:?}");
}

/// **A mistyped height discards the wrong blocks, irreversibly, so the repair refuses a confirmation that names another height**,
/// and one whose dry run saw the chain somewhere else. In both cases nothing was discarded and the marker stands.
#[test]
fn agc_state_a_repair_whose_confirmation_names_another_height_or_a_stale_tip_discards_nothing() {
    let dir = tempfile::tempdir().unwrap();
    poisoned_store(dir.path(), 5);
    let repair = |target: u64, confirm: RepairConfirmation| {
        AgcChainState::<ModelCheck>::repair_rewind(
            NET,
            rules(),
            lmdb(dir.path()),
            ModelCheck::default(),
            randomx(),
            target,
            &confirm,
        )
    };
    // 3 meant, 2 typed in the confirmation (or the other way round).
    let e = repair(3, RepairConfirmation::naming(2)).expect_err("another height");
    assert!(matches!(&e, AgcStateError::RepairRefused(m) if m.contains("names height 2") && m.contains("height 3")), "{e:?}");
    let e = repair(2, RepairConfirmation::naming(3)).expect_err("another height");
    assert!(matches!(e, AgcStateError::RepairRefused(_)), "{e:?}");
    // A confirmation made from a dry run that saw the tip at 7.
    let e = repair(3, RepairConfirmation { to_height: 3, from_height: Some(7) }).expect_err("stale");
    assert!(matches!(&e, AgcStateError::RepairRefused(m) if m.contains("dry run")), "{e:?}");
    // Nothing was discarded and the marker stands.
    assert!(matches!(open_at(dir.path()), Err(AgcStateError::DurablyPoisoned { .. })));
    let plan = AgcChainState::<ModelCheck>::repair_plan(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), 3)
        .unwrap();
    assert_eq!(plan.from_height, 5, "the chain index is where it was");
    // The plan's own confirmation executes it.
    let report = repair(3, plan.confirmation()).expect("the confirmed plan runs");
    assert_eq!((report.from_height, report.to_height), (5, 3));
}

/// **DW-165: a node that is refusing valid blocks must SAY SO.** `health()` is what a node's readiness reports: a poisoned state
/// is `Poisoned`, a state that cannot follow the heaviest chain is `Stuck`, and only a state that is neither is `Healthy`.
#[test]
fn agc_state_health_says_poisoned_or_stuck_and_only_otherwise_healthy() {
    let mut s = aligned_at(4);
    assert_eq!(s.health(), StateHealth::Healthy);
    assert!(!s.health().is_unhealthy());
    // Stuck: a heavier branch deeper than this node follows.
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 2, 100);
    let deep = extend(&mut y, 4, 200);
    x.set_max_rewind_depth(1);
    x.choose_fork(6, &deep).expect_err("too deep");
    assert!(matches!(x.health(), StateHealth::Stuck(ref r) if r.fork_height == 6), "{:?}", x.health());
    assert!(x.health().is_unhealthy());
    // Poisoned beats stuck.
    let root = root_now(&s);
    let block = build(&mut s, Build::new(vec![payment(1, root)], 77));
    s.inject_fault_at(Some(0));
    s.hooks.fail_reload = true;
    s.apply_block(&block).expect_err("poisons");
    assert!(matches!(s.health(), StateHealth::Poisoned(_)), "{:?}", s.health());
    assert!(s.health().is_unhealthy());
}

// ---- DW-126, DW-125, DW-128 ----------------------------------------------------------------------------------------------

/// A state at height `n`, and the staged chain table to tamper with.
fn aligned_at(n: u64) -> AgcChainState<ModelCheck> {
    let mut s = started(ModelCheck::default());
    extend(&mut s, n, 10);
    s.check_aligned().expect("a state this suite built is aligned");
    s
}

/// **DW-126: a reload asserts the alignment.** A rebuild that comes back with the chain index at another height than the engines
/// is a failed rebuild: the state is poisoned (and durably), not carried on.
#[test]
fn agc_state_reload_calls_check_aligned_and_a_misaligned_rebuild_poisons() {
    let mut s = aligned_at(4);
    s.reload().expect("a rebuild of an aligned store is aligned");
    // The chain index alone moves back one height (a divergence no single batch writes).
    let mut chain = s.staged.table(AgcTable::Chain);
    chain.put(&META_TIP, &3u64.to_be_bytes()).unwrap();
    s.commit_unaligned_for_fixture().unwrap();
    let e = s.reload().expect_err("misaligned");
    match e {
        AgcStateError::Poisoned(why) => assert!(why.contains("not aligned"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(s.rewind_to(1), Err(AgcStateError::Poisoned(_))), "and it is poisoned for good");
    let rows = s.staged.snapshot().unwrap();
    assert!(rows.iter().any(|(t, k, _)| *t == AgcTable::Chain && k == &META_POISON.to_vec()), "durably");
}

/// **DW-125: "aligned" means contents, not only tips.** Two states with identical tips and different contents are not aligned:
/// the nullifier count, the note tree's leaf count and the root window's tip root are each compared against the others.
#[test]
fn agc_state_check_aligned_compares_contents_not_only_tips() {
    // (a) the nullifier count disagrees with the note tree's leaf count
    let mut s = aligned_at(4);
    let root = root_now(&s);
    let b = build(&mut s, Build::new(vec![payment(1, root), payment(2, root)], 90));
    s.apply_block(&b).unwrap();
    assert_eq!(s.nullifiers().unwrap().count(), 2);
    s.check_aligned().unwrap();
    s.staged.table(AgcTable::NullifiersByHeight).put(&[0xFE], &3u64.to_be_bytes()).unwrap();
    s.commit_unaligned_for_fixture().unwrap();
    let e = s.reload().expect_err("tips equal, count wrong");
    assert!(matches!(&e, AgcStateError::Poisoned(w) if w.contains("leaves")), "{e:?}");

    // (b) the root window holds a different root at the tip than the note tree does
    let mut s = aligned_at(4);
    s.staged.table(AgcTable::Roots).put(&4u64.to_be_bytes(), &[7u8; 32]).unwrap();
    s.commit_unaligned_for_fixture().unwrap();
    let e = s.reload().expect_err("tips equal, root wrong");
    assert!(matches!(&e, AgcStateError::Poisoned(w) if w.contains("root window's root")), "{e:?}");

    // (c) a leaf the chain index does not account for
    let mut s = aligned_at(4);
    s.notes.begin_block(5).unwrap();
    s.notes.append_output(&mut s.hasher, small(1), [0u8; 32]).unwrap();
    s.notes.commit_block().unwrap();
    let e = s.check_aligned().expect_err("an extra leaf");
    assert!(matches!(e, AgcStateError::NotAligned(_)), "{e:?}");
}

/// **DW-128: the genesis width-window skip is a named state.**
#[test]
fn agc_state_the_width_windows_state_is_named_and_missing_above_genesis_is_refused_by_that_name() {
    use WidthWindowState::*;
    assert_eq!(WidthWindowState::observed(None, None), NoChain);
    assert_eq!(WidthWindowState::observed(Some(0), None), GenesisPrefill);
    assert_eq!(WidthWindowState::observed(Some(3), Some(3)), Filled { tip: 3 });
    assert_eq!(WidthWindowState::observed(Some(3), None), MissingAboveGenesis { chain: 3 });
    assert_eq!(WidthWindowState::observed(Some(3), Some(2)), Misplaced { chain: Some(3), widths: Some(2) });
    assert_eq!(WidthWindowState::observed(Some(0), Some(0)), Misplaced { chain: Some(0), widths: Some(0) });
    assert!(GenesisPrefill.is_aligned() && Filled { tip: 1 }.is_aligned() && NoChain.is_aligned());
    assert!(!MissingAboveGenesis { chain: 1 }.is_aligned() && !Misplaced { chain: None, widths: Some(1) }.is_aligned());

    let genesis_only = started(ModelCheck::default());
    genesis_only.check_aligned().expect("an empty window is right at height 0");
    let mut s = aligned_at(3);
    s.widths = BlockWidthWindows::from_store(Box::new(MemKvStore::new())).unwrap();
    let e = s.check_aligned().expect_err("an empty window above the genesis");
    assert!(matches!(&e, AgcStateError::NotAligned(m) if m.contains("MissingAboveGenesis")), "{e:?}");
    let _ = genesis_only.tip();
}

/// **DW-122: the committed root is read back after the commit, and a disagreement POISONS and never rejects** (the block is
/// already committed, so the caller sees `Poisoned`, not a bad block, and the bad-block list stays empty).
#[test]
fn agc_state_the_post_commit_root_read_poisons_when_the_committed_row_is_not_the_headers_root() {
    let mut s = aligned_at(3);
    let b = build(&mut s, Build::new(Vec::new(), 91));
    s.hooks.tamper_committed_root = Some(vec![0xA5; 32]);
    let e = s.apply_block(&b).expect_err("the committed root is not the header's");
    match e {
        AgcStateError::Poisoned(why) => assert!(why.contains("committed root"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(s.bad_blocks().len(), 0, "poisoned, never rejected: the block is not listed");
    assert!(matches!(s.rewind_to(1), Err(AgcStateError::Poisoned(_))));
}

/// **DW-129: the rejection set is pinned.** Every variant of `AgcStateError` is in the table below with what it is; adding a
/// variant fails to compile (`AgcStateError::disposition` is an exhaustive match) and then fails this test by name until the
/// table says what it is. ⛔ **A variant that can refuse a block or a rewind is a reorg semantic (Ask First #1, D-55 §4): when
/// this test fails for a new `RefusesBlock` or `RefusesRewindOrReorg` entry, that is the parking trigger, not a table to edit.**
#[test]
fn agc_state_the_rejection_set_is_pinned() {
    use Disposition::*;
    // Every variant, by name. The order is the enum's.
    const PINNED: &[(&str, Disposition)] = &[
        ("Store", MachineFault),
        ("NoteTree", MachineFault),
        ("Roots", MachineFault),
        ("Nullifiers", MachineFault),
        ("Widths", MachineFault),
        ("Cities", MachineFault),
        ("CityKeys", MachineFault),
        ("Awards", MachineFault),
        ("Foundation", MachineFault),
        // Story 2.18 (D-127 §3.2, the founder's go D-124): a refused Mechanism 3 item is the BLOCK's fault. This entry is the one NEW
        // verdict on a block that story was ordered to add (it replaces `Awards`/`Cities` being a machine fault for a judged
        // item); it is not a table edited to make a failure go away.
        ("Item", RefusesBlock),
        ("Block", RefusesBlock),
        ("Header", RefusesBlock),
        ("Hash", RefusesBlock), // Story 14.3: only a refused non-canonical input, which is the block's
        ("Payment", RefusesBlock),
        // Story 14.8a: a refused TWO-input payment (the sixth list) is a verdict on the block exactly as a refused one-input payment is.
        ("TwoInputPayment", RefusesBlock),
        ("NotInitialised", RefusesCaller),
        ("AlreadyInitialised", RefusesCaller),
        ("GenesisMismatch", MachineFault),
        ("WrongHeight", RefusesCaller),
        ("OverTheByteCap", RefusesBlock),
        ("WeightMismatch", RefusesBlock),
        ("DuplicateNullifierInBlock", RefusesBlock),
        ("DuplicateOutputCommitment", RefusesBlock),
        ("FeesBelowWidthPenalty", RefusesBlock),
        ("NoteRootMismatch", RefusesBlock),
        ("CannotRewindForward", RefusesRewindOrReorg),
        ("RewindTooDeep", RefusesRewindOrReorg),
        ("ForkAboveTip", RefusesRewindOrReorg),
        ("EmptyBranch", RefusesRewindOrReorg),
        ("BranchDoesNotChain", RefusesRewindOrReorg),
        ("BranchTooLong", RefusesRewindOrReorg),
        ("RewindBelowRetention", RefusesRewindOrReorg),
        ("FormatMismatch", MachineFault),
        ("NotAligned", MachineFault),
        ("MissingRecord", MachineFault),
        ("CorruptRecord", MachineFault),
        ("Poisoned", MachineFault),
        ("Unsupported", RefusesCaller),
        ("BadBlock", RefusesBlock),
        ("Coinbase", RefusesBlock),
        ("OldBranchMismatch", RefusesRewindOrReorg),
        ("RestoreFailed", MachineFault),
        ("NotHeavier", RefusesRewindOrReorg),
        // Story 12.3 (D-213, the spec's own task: "`choose_fork` refuses a branch whose first block hash equals our block at `fork + 1`
        // (`IdenticalPrefix`): one comparison"). It REFUSES a branch that repeats our own history, so it removes no consensus rule and
        // adds no way to reorg; ordered by the spec, not a table edited to make a failure go away.
        ("IdenticalPrefix", RefusesRewindOrReorg),
        // Story 4.3 (D-200, the founder): the founder-checkpoint refusal is a NEW reorg semantic, ordered by the spec and ruled at D-200
        // (finality-only, 50% work-parity guard, an independent predicate beside the depth cap). Not a table edited to make a failure go away.
        ("CheckpointRefused", RefusesRewindOrReorg),
        ("StaleForkChoice", RefusesRewindOrReorg),
        ("DurablyPoisoned", MachineFault),
        ("RepairRefused", RefusesCaller),
        // The repair's report of a damaged table after its rewind. The machine's own fault: it refuses no block and changes no rule.
        ("RepairFoundDamage", MachineFault),
        ("SeedNotAdmitted", RefusesCaller),
        // Story 9.2 (D-131): a READ wider than its cap (I-10). It refuses the caller's request and touches no block, rewind or state, so it
        // is no reorg semantic.
        ("PublicNotesRange", RefusesCaller),
        // Story 18.15 (D-828): the supply check's stop is the MACHINE's (the block may be honest and the state wrong): never bad-listed. A new node-local
        // alarm, behind the `supply-check` feature; it removes no consensus rule.
        ("SupplyDifference", MachineFault),
        ("SupplyCheckOffNetwork", MachineFault),
    ];

    // 1. The enum's source and the table name the same variants (so a new variant fails here, by name, even before anyone adds
    //    a sample for it).
    let source = include_str!("../mod.rs");
    let body = &source[source.find("pub enum AgcStateError {").expect("the enum")..];
    let body = &body[..body.find("\n}\n").expect("the enum's end")];
    let declared: Vec<String> = body
        .lines()
        .filter(|l| l.starts_with("    ") && !l.starts_with("     ") && l.trim_start().chars().next().is_some_and(|c| c.is_ascii_uppercase()))
        .map(|l| l.trim_start().chars().take_while(|c| c.is_ascii_alphanumeric()).collect())
        .collect();
    let pinned: Vec<String> = PINNED.iter().map(|(n, _)| (*n).to_string()).collect();
    for name in &declared {
        assert!(pinned.contains(name), "AgcStateError::{name} is new: say what it is in PINNED (and if it can refuse a block or a rewind, that is a reorg semantic: park it, D-55 §4)");
    }
    assert_eq!(declared, pinned, "the table and the enum list the same variants in the same order");

    // 2. Each variant's disposition is what the table says: one instance of every variant.
    let samples: Vec<AgcStateError> = vec![
        AgcStateError::Store(StoreError::Backend("x".into())),
        AgcStateError::NoteTree(crate::chain_storage::notes::NoteTreeError::BadFieldLength),
        AgcStateError::Roots(crate::chain_storage::roots::RootWindowError::NoHistory),
        AgcStateError::Nullifiers(crate::chain_storage::nullifiers::NullifierError::NoHistory),
        AgcStateError::Widths(crate::chain_storage::block_width::BlockWidthError::NoHistory),
        AgcStateError::Cities(crate::chain_storage::city_counters::CityError::RosterAlreadyWritten),
        AgcStateError::CityKeys(CityKeyStoreError::KeysMissing),
        AgcStateError::Awards(AwardError::Rule("x")),
        AgcStateError::Foundation(crate::chain_storage::foundation::FoundationStoreError::AccountMissing),
        AgcStateError::Item { kind: "award", index: 0, reason: "x" },
        AgcStateError::Block(AgcBlockError::CoinbasePlacement { height: 1, present: false }),
        AgcStateError::Header(ValidationError::SerializationError("x".into())),
        AgcStateError::Hash(Poseidon2Error::NonCanonical { index: 0 }),
        AgcStateError::Payment { index: 0, reason: RejectReason::CityOutOfRange { city: 70_000 } },
        AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::NullifiersNotCanonical },
        AgcStateError::NotInitialised,
        AgcStateError::AlreadyInitialised,
        AgcStateError::GenesisMismatch { network: NET, expected: String::new(), found: String::new() },
        AgcStateError::WrongHeight { tip: 1, got: 5 },
        AgcStateError::OverTheByteCap { bytes: 2, max: 1 },
        AgcStateError::WeightMismatch { decoded: 1, bytes: 2 },
        AgcStateError::DuplicateNullifierInBlock { index: 1 },
        AgcStateError::DuplicateOutputCommitment { first: 0, second: 1 },
        AgcStateError::FeesBelowWidthPenalty { fees: 1, penalty: 2 },
        AgcStateError::NoteRootMismatch { recomputed: [0; 32], claimed: [1; 32] },
        AgcStateError::CannotRewindForward { target: 5, tip: 1 },
        AgcStateError::RewindTooDeep { depth: 3, max: 2 },
        AgcStateError::ForkAboveTip { fork: 5, tip: 1 },
        AgcStateError::EmptyBranch,
        AgcStateError::BranchDoesNotChain { index: 0 },
        AgcStateError::BranchTooLong { len: 9, max: 3 },
        AgcStateError::RewindBelowRetention { target: 1, floor: 2 },
        AgcStateError::FormatMismatch { found: None, expected: FORMAT_VERSION },
        AgcStateError::NotAligned("x".into()),
        AgcStateError::MissingRecord(1),
        AgcStateError::CorruptRecord("x".into()),
        AgcStateError::Poisoned("x".into()),
        AgcStateError::Unsupported("x".into()),
        AgcStateError::BadBlock { hash: [0; 32] },
        AgcStateError::Coinbase(AgcCoinbaseError::AmountOverflow { reward: 1, fees: 1 }), // D-82: only the overflow is the block's fault; the others are pinned in their own test
        AgcStateError::OldBranchMismatch { fork: 1, index: 0 },
        AgcStateError::RestoreFailed { cause: "x".into(), restore: "y".into() },
        AgcStateError::NotHeavier { replaced: 2, replacing: 1 },
        AgcStateError::IdenticalPrefix { fork: 1, height: 2 },
        AgcStateError::CheckpointRefused { height: 1, hash: FixedHash::from([0u8; 32]) },
        AgcStateError::StaleForkChoice,
        AgcStateError::DurablyPoisoned { reason: "x".into() },
        AgcStateError::RepairRefused("x".into()),
        AgcStateError::RepairFoundDamage("x".into()),
        AgcStateError::SeedNotAdmitted { reason: "x" },
        AgcStateError::PublicNotesRange { requested: 257, max: 256 },
        AgcStateError::SupplyDifference { height: 1, quantity: "coinbase", city: None, re_derived: 1, recorded: 2 },
        AgcStateError::SupplyCheckOffNetwork("MainNet".into()),
    ];
    assert_eq!(samples.len(), PINNED.len(), "one sample per pinned variant");
    for (sample, (name, expected)) in samples.iter().zip(PINNED) {
        let debug = format!("{sample:?}");
        let actual: String = debug.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        assert_eq!(&actual, name, "the samples are in the table's order");
        assert_eq!(sample.disposition(), *expected, "{name}");
        // The block list's rule agrees with the pinned set: it lists the verdicts on a block, except the two that come before its
        // proof of work cleared (a header's own refusal, and the list's own hit), which are never listed.
        assert_eq!(sample.is_the_blocks_fault(), *expected == RefusesBlock && !["BadBlock", "Header"].contains(name), "{name}: is_the_blocks_fault");
    }
}

/// **Story 14.3: one answer for a refused non-canonical hash input, however it reaches the state.** Through `AgcStateError::Hash` (the `?` from a
/// raw `Poseidon2Error`), through `HasherFault`, and through `NoteDeriveError`, it is the block's fault and never the machine's.
#[test]
fn agc_state_a_refused_non_canonical_hash_input_is_the_blocks_fault_by_every_door() {
    use crate::{blocks::agc_block::NoteDeriveError, chain_storage::poseidon2::HasherFault};
    let raw = Poseidon2Error::NonCanonical { index: 1 };
    let doors = [
        AgcStateError::from(raw.clone()),
        AgcStateError::from(HasherFault(raw.clone())),
        AgcStateError::from(NoteDeriveError::from(raw.clone())),
        AgcStateError::from(NoteDeriveError::Hasher(HasherFault(raw))),
    ];
    for e in doors {
        assert!(e.is_the_blocks_fault() && !e.is_this_nodes_fault(), "{e:?}");
        assert_eq!(e.disposition(), Disposition::RefusesBlock, "{e:?}");
    }
}

// ---- the second review pass --------------------------------------------------------------------------------------------

/// After `drop`, the store holds the poison marker and a restart is refused by name.
fn assert_marker_and_refused_reopen(dir: &std::path::Path) {
    {
        let raw = Lmdb::open(dir, tari_storage::lmdb_store::LMDBConfig::default()).unwrap();
        use crate::chain_storage::atomic::AtomicStore as _;
        assert!(raw.get(AgcTable::Chain, &META_POISON).unwrap().is_some(), "the META_POISON row exists");
    }
    assert!(matches!(open_at(dir), Err(AgcStateError::DurablyPoisoned { .. })), "a reopen is refused by name");
}

/// The durable marker is written by every path that poisons, not only by `reload`: (a) the post-commit root mismatch, (a') a
/// post-commit root row that cannot even be read, (b) the post-commit alignment failure in `commit_staged`, (c) `RestoreFailed`.
#[test]
fn agc_state_every_poisoning_path_leaves_the_durable_marker_and_a_reopen_is_refused() {
    // (a) the committed root is not the header's
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        extend(&mut s, 3, 10);
        let b = build(&mut s, Build::new(Vec::new(), 91));
        s.hooks.tamper_committed_root = Some(vec![0xA5; 32]);
        assert!(matches!(s.apply_block(&b), Err(AgcStateError::Poisoned(_))));
    }
    assert_marker_and_refused_reopen(dir.path());

    // (a') the row cannot be read back: poisons, and does not escape as a plain error (the state is not left "fine")
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        extend(&mut s, 3, 10);
        let b = build(&mut s, Build::new(Vec::new(), 91));
        s.hooks.tamper_committed_root = Some(vec![1, 2, 3]);
        let e = s.apply_block(&b).expect_err("unreadable");
        assert!(matches!(&e, AgcStateError::Poisoned(w) if w.contains("could not be read back")), "{e:?}");
        assert!(matches!(s.rewind_to(1), Err(AgcStateError::Poisoned(_))));
    }
    assert_marker_and_refused_reopen(dir.path());

    // (b) a commit that lands and leaves the engines misaligned
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        extend(&mut s, 2, 10);
        s.roots.push(3, small(1)).unwrap();
        assert!(matches!(s.commit_staged(), Err(AgcStateError::Poisoned(_))));
    }
    assert_marker_and_refused_reopen(dir.path());

    // (c) RestoreFailed
    let dir = tempfile::tempdir().unwrap();
    {
        let mut x = reopen(dir.path());
        x.apply_genesis().unwrap();
        let common = extend(&mut x, 6, 10);
        let mut y = started(ModelCheck::default());
        for b in &common {
            y.apply_block(b).unwrap();
        }
        let old = extend(&mut x, 3, 100);
        let mut new = extend(&mut y, 2, 200);
        let bad = payment(5, root_now(&y));
        new.push(build(&mut y, Build::new(vec![bad.clone()], 202)));
        x.validator.refuse = Some(bad.nullifier);
        x.inject_fault_in_batch(5, Some(0));
        x.hooks.skip_fork_choice = true;
        let e = x.reorg_or_restore(6, &new, &old).expect_err("the restore fails");
        assert!(matches!(e, AgcStateError::RestoreFailed { .. }), "{e:?}");
    }
    assert_marker_and_refused_reopen(dir.path());
}

/// The genesis has nothing below it: a rewind step there is an error and changes nothing (no `0 - 1`).
#[test]
fn agc_state_a_rewind_step_at_the_genesis_is_an_error_and_not_an_underflow() {
    let mut s = started(ModelCheck::default());
    let before = fingerprint(&s);
    assert!(matches!(s.rewind_one_block(), Err(AgcStateError::CannotRewindForward { target: 0, tip: 0 })));
    assert!(matches!(s.rewind_one_block_checked(false), Err(AgcStateError::CannotRewindForward { target: 0, tip: 0 })));
    assert_eq!(fingerprint(&s), before);
}

/// **Fork choice is work, not length.** Straight at the one constructor, with the real comparer and unequal per-block targets:
/// a SHORTER branch with more total work is accepted; a LONGER branch with less is refused; equal work falls to height.
#[test]
fn agc_state_fork_choice_compares_accumulated_work_and_not_the_number_of_blocks() {
    use super::fork_choice::decide;
    let mut y = started(ModelCheck::default());
    let branch = extend(&mut y, 4, 200);
    let hashes = |n: usize| branch[..n].iter().map(|b| b.header.hash_for_network(NET)).collect::<Vec<_>>();
    let facts = |targets: &[u64]| {
        targets
            .iter()
            .map(|t| HeaderFacts { timestamp: 0, target: *t, adjusted: *t, seed: Vec::new(), seed_is_new: false })
            .collect::<Vec<_>>()
    };
    let rules = rules();
    let cmp = rules.chain_strength_comparer();
    let tip = |h: u64| Tip { height: h, hash: FixedHash::from([9u8; 32]) };

    // shorter (2 blocks of 5) beats longer (4 blocks of 1)
    let c = decide(cmp, 6, tip(10), &[1, 1, 1, 1], &branch[..2], hashes(2), facts(&[5, 5]), false).expect("more work wins");
    assert_eq!((c.replaced_work(), c.replacing_work()), (4, 10));
    // longer (4 blocks of 1) loses to shorter (2 blocks of 5)
    let e = decide(cmp, 6, tip(8), &[5, 5], &branch[..4], hashes(4), facts(&[1, 1, 1, 1]), false).expect_err("less work loses");
    assert!(matches!(e, AgcStateError::NotHeavier { replaced: 10, replacing: 4 }), "{e:?}");
    // equal work: the legacy comparer's height tiebreak, the longer branch wins and the equal-height one does not
    assert!(decide(cmp, 6, tip(8), &[2, 2], &branch[..4], hashes(4), facts(&[1, 1, 1, 1]), false).is_ok());
    assert!(decide(cmp, 6, tip(10), &[1, 1, 1, 1], &branch[..4], hashes(4), facts(&[1, 1, 1, 1]), false).is_err());
}

/// The replaced side is read from the chain index: through `choose_fork`, a chain whose blocks carry more work per block is not
/// replaced by a longer branch of cheaper blocks.
#[test]
fn agc_state_choose_fork_weighs_the_replaced_chain_by_its_recorded_targets() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100);
    let mut longer = extend(&mut y, 3, 200);
    longer.push(build(&mut y, Build::new(Vec::new(), 203)));
    x.choose_fork(6, &longer).expect("4 blocks of target 1 beat 3 of target 1");
    for h in 7..=9u64 {
        let mut record = x.record(h).unwrap().unwrap();
        record.target_difficulty = 5;
        let bytes = bincode::serialize(&record).unwrap();
        x.chain.put(&height_key(h), &bytes).unwrap();
    }
    x.commit_unaligned_for_fixture().unwrap();
    let before = fingerprint(&x);
    let e = x.choose_fork(6, &longer).expect_err("3 blocks of target 5 outweigh 4 of target 1");
    assert!(matches!(e, AgcStateError::NotHeavier { replaced: 15, replacing: 4 }), "{e:?}");
    assert_eq!(fingerprint(&x), before);
}

/// A repair to a height above an engine's tip is refused before anything is written; the height the engine has works.
#[test]
fn agc_state_a_repair_above_an_engines_tip_is_refused_and_at_it_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut s = reopen(dir.path());
        s.apply_genesis().unwrap();
        extend(&mut s, 4, 10);
        // The nullifier set alone goes back two blocks (a divergence no single batch writes).
        s.nullifiers.rollback_to(2).unwrap();
        s.commit_unaligned_for_fixture().unwrap();
    }
    let e = AgcChainState::<ModelCheck>::repair_rewind(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), 3, &RepairConfirmation::naming(3))
        .expect_err("above an engine");
    assert!(matches!(e, AgcStateError::RepairRefused(ref m) if m.contains("above an engine")), "{e:?}");
    let report =
        AgcChainState::<ModelCheck>::repair_rewind(NET, rules(), lmdb(dir.path()), ModelCheck::default(), randomx(), 2, &RepairConfirmation::naming(2)).unwrap();
    assert_eq!((report.from_height, report.to_height), (4, 2));
    assert_eq!(open_at(dir.path()).expect("aligned again").tip_height().unwrap(), Some(2));
}

// ============================================================================================================================
// The third pass (D-82, 2026-10-09): the review's verified defects
// ============================================================================================================================

/// D-82 §5 (i): a payment whose two outputs are one commitment is refused AT ADMISSION with its own reason, before any payment
/// check (cheap before expensive), and a cross-pool duplicate is first-seen-keeps.
#[test]
fn agc_mempool_a_payment_that_can_never_be_mined_is_refused_at_admission_before_any_check() {
    let check = ModelCheck::default();
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let mut pool = AgcMempool::new(check.clone());

    let mut selfsame = payment(1, root);
    selfsame.out1 = selfsame.out0;
    match pool.submit(selfsame, &s) {
        Err(AgcMempoolError::Pool(MempoolRejectReason::SelfDuplicateOutput)) => {},
        other => panic!("equal outputs must be refused by name, got {other:?}"),
    }
    assert_eq!(check.calls.get(), 0, "refused before the payment check");
    assert!(pool.is_empty());

    let first = payment(2, root);
    pool.submit(first.clone(), &s).expect("a normal payment");
    let mut clash = payment(3, root);
    clash.out1 = first.out0;
    let calls = check.calls.get();
    match pool.submit(clash, &s) {
        Err(AgcMempoolError::Pool(MempoolRejectReason::OutputCommitmentConflict)) => {},
        other => panic!("a commitment already pending must be refused by name, got {other:?}"),
    }
    assert_eq!(check.calls.get(), calls, "refused before the payment check");
    assert_eq!(pool.len(), 1, "first seen keeps the slot");
}

/// D-82 §5 (ii): a payment the pool admitted but the template's judgement blames (here: its output repeats the coinbase note
/// maturing in this very block, which only the state knows) is DROPPED and the template is built without it, instead of every
/// template failing until the payment ages out.
#[test]
fn agc_service_build_template_drops_the_payment_the_preview_blames_and_retries() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    // The coinbase note of block 2 matures at height 4: the next block.
    let cb2 = s.record(2).unwrap().unwrap().coinbase.unwrap();
    let mut hasher = Poseidon2::new().unwrap();
    let note2 = derive_coinbase_note(&mut hasher, &cb2.pk, &cb2.tag_field, u128::from(cb2.amount), 2, s.blocks_per_epoch()).unwrap();
    let mut pool = AgcMempool::new(ModelCheck::default());
    let (good_a, good_b) = (sized(1, root, 5_000_000), sized(3, root, 4_000_000));
    let mut poison = sized(2, root, 6_000_000); // the best fee per byte, so it is selected first (index 0)
    poison.out0 = *note2.commitment();
    for p in [&poison, &good_a, &good_b] {
        pool.submit(p.clone(), &s).expect("the pool cannot know the maturing note");
    }
    let cb = CoinbaseOutput::new(small(80), tag(80)).unwrap();
    // Without the drop `preview_block` refuses the selection with `DuplicateOutputCommitment`.
    assert!(matches!(
        s.preview_block(&cb, &[poison.clone(), good_a.clone(), good_b.clone()], 1_000),
        Err(AgcStateError::DuplicateOutputCommitment { .. })
    ));
    let t = build_template(&pool, &mut s, &cb, 1_000).expect("the template is built without the blamed payment");
    let ids: Vec<Field> = t.payments.iter().map(PaymentTransaction::short_id).collect();
    assert_eq!(ids, vec![good_a.short_id(), good_b.short_id()]);
    // And it is a block the state applies.
    let block = mine_block(&s, t.payments.clone(), cb, t.preview.note_root, t.preview.body_root);
    s.apply_block(&block).expect("applies");
}

/// A payment the state's check refuses after the pool admitted it (`Payment { index }`) is dropped the same way; and the retry is
/// BOUNDED: more than `MAX_TEMPLATE_DROPS` such payments DEGRADES to a coinbase-only template (D-85 §7), not unbounded work and
/// not a stopped chain.
#[test]
fn agc_service_build_template_drops_a_refused_payment_and_the_retry_is_bounded() {
    let mut s = started(ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() });
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let mut pool = AgcMempool::new(ModelCheck::default()); // the pool's own check accepts what the state's later refuses
    let bad = |n: u64| PaymentTransaction { proof: proof_of(0xFF), ..sized(n, root, 7_000_000 + n) };
    let good = sized(500, root, 4_000_000);
    pool.submit(good.clone(), &s).unwrap();
    pool.submit(bad(1), &s).unwrap();
    let cb = CoinbaseOutput::new(small(81), tag(81)).unwrap();
    let t = build_template(&pool, &mut s, &cb, 1_000).expect("one refused payment does not stop the template");
    assert_eq!(t.payments.iter().map(PaymentTransaction::short_id).collect::<Vec<_>>(), vec![good.short_id()]);
    assert_eq!(t.degraded_after, None, "one drop is an ordinary template, not a degraded one");

    for n in 2..=(MAX_TEMPLATE_DROPS as u64 + 2) {
        pool.submit(bad(n), &s).unwrap();
    }
    // ⭐ D-85 §7 (F2): at the bound the template DEGRADES to a coinbase-only block (and logs at `warn`) instead of failing closed:
    // a chain that stops is strictly worse than a chain that earns less this round.
    let t = build_template(&pool, &mut s, &cb, 1_000).expect("17 or more blamed payments must not stop every block");
    assert!(t.payments.is_empty(), "the fallback is the empty selection");
    // The signal, and the bound pinned EXACTLY: 18 blamed payments in the pool, so a bound of 17 would report 17 here.
    assert_eq!(t.degraded_after, Some(MAX_TEMPLATE_DROPS), "the template says it degraded, after exactly the bound");
    let block = mine_block(&s, Vec::new(), cb, t.preview.note_root, t.preview.body_root);
    s.apply_block(&block).expect("a coinbase-only template is a block the state applies");
}

/// `blamed_payment` maps a refusal back to a payment, and to none when it blames none.
#[test]
fn agc_state_blamed_payment_maps_leaf_positions_back_to_payments() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10); // the next block (4) has a matured coinbase leaf: leaves are [coinbase, p0r, p0c, p1r, p1c]
    let dup = |first, second| AgcStateError::DuplicateOutputCommitment { first, second };
    assert_eq!(s.blamed_payment(&dup(0, 3), 2, 0), Some(1), "the coinbase leaf is no payment; the second leaf is payment 1's");
    assert_eq!(s.blamed_payment(&dup(1, 2), 2, 0), Some(0));
    assert_eq!(s.blamed_payment(&dup(1, 5), 2, 0), Some(0), "the block's own coinbase note (past the leaves) blames the first");
    assert_eq!(s.blamed_payment(&dup(0, 5), 2, 0), None, "the matured coinbase against the block's own note blames no payment");
    assert_eq!(
        s.blamed_payment(&AgcStateError::Payment { index: 1, reason: RejectReason::ProofVerificationFailed }, 2, 0),
        Some(1)
    );
    assert_eq!(s.blamed_payment(&AgcStateError::Payment { index: 9, reason: RejectReason::RootNotInWindow }, 2, 0), None);
    assert_eq!(s.blamed_payment(&AgcStateError::EmptyBranch, 2, 0), None);
    assert_eq!(
        s.blamed_payment(&AgcStateError::Payment { index: 1, reason: RejectReason::VerifierUnavailable("bb".into()) }, 2, 0),
        None,
        "a verifier outage is no verdict on the payment: nothing is dropped for it"
    );
    assert_eq!(
        s.blamed_payment(&AgcStateError::Payment { index: 1, reason: RejectReason::Internal("x".into()) }, 2, 0),
        None
    );
    // Story 14.8a: a position in BOTH lists, one-input first: two-input payment j is `payments + j`, and its leaves follow the one-input ones.
    assert_eq!(
        s.blamed_payment(&AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::NullifiersNotCanonical }, 2, 1),
        Some(2),
        "the first two-input payment is position 2 after two one-input payments"
    );
    assert_eq!(s.blamed_payment(&AgcStateError::TwoInputPayment { index: 1, reason: RejectReason::RootNotInWindow }, 2, 1), None);
    assert_eq!(
        s.blamed_payment(&AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::VerifierUnavailable("v".into()) }, 2, 1),
        None
    );
    assert_eq!(s.blamed_payment(&dup(1, 6), 2, 1), Some(2), "leaf 6 is the two-input payment's change (leaves 5, 6 after the coinbase and four)");
}

/// **DW-112, closed in code by D-86.** A block refused for one bad payment is sent again as a proof-variant (a different proof byte
/// somewhere, so the exact-bytes list misses): it is refused as `BodyRootMismatch` and costs **no payment check at all**, because
/// the header binds the proof bytes. (It was *one* check under D-82's interim `FailureHint`, and ~N under D-85's rotation.) An
/// honest variant is a different body, hence a different header, and lands as a block of its own, after fresh proof of work.
#[test]
fn agc_state_a_proof_variant_of_a_refused_block_costs_no_payment_check_and_an_honest_one_is_a_new_block() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let mut s = started(check.clone());
    extend(&mut s, 4, 10);
    let root = root_now(&s);
    let ok = |n: u64| PaymentTransaction { proof: proof_of(1), ..payment(n, root) };
    let rotten = PaymentTransaction { proof: proof_of(0xFF), ..payment(9, root) };
    // The bad payment is LAST, after five good ones: the first pass pays for all six.
    let body = vec![ok(1), ok(2), ok(3), ok(4), ok(5), rotten];
    let original = build(&mut s, Build::unchecked(body.clone(), 90));

    let calls = check.calls.get();
    let first = s.apply_block(&original).expect_err("the last payment is bad");
    assert!(matches!(first, AgcStateError::Payment { index: 5, reason: RejectReason::ProofVerificationFailed }), "{first:?}");
    assert_eq!(check.calls.get() - calls, 6, "the first pass paid for every payment");

    // Variant 1: one proof byte of ANOTHER payment changes (a different exact key, the same header).
    let mut v1 = original.clone();
    v1.body.payments[0].proof = proof_of(2);
    assert_eq!(v1.hash_for_network(NET), original.hash_for_network(NET), "the attacker reuses the header it paid for");
    let calls = check.calls.get();
    assert!(matches!(s.apply_block(&v1), Err(AgcStateError::Block(AgcBlockError::BodyRootMismatch))));
    assert_eq!(check.calls.get() - calls, 0, "a proof-variant costs no payment verification");

    // Variant 2: the failing payment's own proof bytes change to other garbage: the same.
    let mut v2 = original.clone();
    v2.body.payments[5].proof = {
        let mut p = proof_of(0xFF);
        p[PROOF_BYTES - 1] = 1;
        p
    };
    let calls = check.calls.get();
    assert!(matches!(s.apply_block(&v2), Err(AgcStateError::Block(AgcBlockError::BodyRootMismatch))));
    assert_eq!(check.calls.get() - calls, 0, "nor does a second variant");

    // The honest variant: a valid proof for that payment is a different body, so its block needs its own header (fresh proof of work)
    // and is another block, not a retransmission of the refused one.
    let mut honest_body = body;
    honest_body[5].proof = proof_of(1);
    let honest = build(&mut s, Build::new(honest_body, 90));
    assert_ne!(honest.hash_for_network(NET), original.hash_for_network(NET), "a proof-variant is another block");
    s.apply_block(&honest).expect("an honest variant, mined as its own block, lands");
    assert_eq!(s.tip_height().unwrap(), Some(5));
}

/// ⭐ **The successor of D-85's `agc_state_rotating_the_bad_proof_defeats_the_failure_hint_marked_residual` (D-86; D-85 §5: a marking
/// is checked by a test, and so is its removal).** That test asserted that three rotations of which payment carries the bad proof
/// shared ONE `hash_for_network` ("one header, one proof of work") and each cost a full pass, without limit. This one asserts the
/// opposite: the three variants have **three different headers once `body_root` is made to match**, each therefore costing the
/// attacker fresh proof of work, and **as a retransmission under the one header, each is refused before any payment check.**
#[test]
fn agc_state_rotating_the_bad_proof_changes_the_header_so_each_variant_needs_fresh_proof_of_work() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let mut s = started(check.clone());
    extend(&mut s, 4, 10);
    let root = root_now(&s);
    let n = 6usize;
    let ok = |k: u64| PaymentTransaction { proof: proof_of(1), ..payment(k, root) };
    let base: Vec<PaymentTransaction> = (1..=n as u64).map(ok).collect();
    let with_bad = |at: usize, garbage: u8| {
        let mut v = base.clone();
        v[at].proof = proof_of(garbage);
        v
    };
    // Variant A: payment N-1 is corrupted. Variant B: N-1 gets its valid proof back and N-2 is corrupted. Variant C: back to N-1.
    let a = build(&mut s, Build::unchecked(with_bad(n - 1, 0xFF), 95));
    let b = build(&mut s, Build::unchecked(with_bad(n - 2, 0xFF), 95));
    let mut c_body = with_bad(n - 1, 0xFF);
    c_body[n - 1].proof[PROOF_BYTES - 1] = 7; // other garbage, so the exact-bytes list cannot be what stops it
    let c = build(&mut s, Build::unchecked(c_body, 95));

    // D-85 asserted these three shared one hash. They must DIFFER: each variant is another block, with another proof of work.
    let hashes = [a.hash_for_network(NET), b.hash_for_network(NET), c.hash_for_network(NET)];
    assert_ne!(hashes[0], hashes[1], "rotating the bad proof changes the header");
    assert_ne!(hashes[0], hashes[2], "and so does the other garbage");
    assert_ne!(hashes[1], hashes[2]);
    assert_ne!(a.header.body_root, b.header.body_root);

    // The first pass pays in full (the attacker paid one proof of work for it)...
    let calls = check.calls.get();
    assert!(matches!(s.apply_block(&a), Err(AgcStateError::Payment { index, .. }) if index == n - 1));
    assert_eq!(check.calls.get() - calls, n, "the first pass pays for every payment");

    // ...and rotating the bad proof UNDER THAT HEADER (what D-85 showed was free, and unlimited) is refused before any proof is checked.
    let mut rotated = a.clone();
    rotated.body.payments[n - 1].proof = proof_of(1);
    rotated.body.payments[n - 2].proof = proof_of(0xFF);
    assert_eq!(rotated.hash_for_network(NET), a.hash_for_network(NET), "the attacker reuses the header he paid for");
    let calls = check.calls.get();
    assert!(matches!(s.apply_block(&rotated), Err(AgcStateError::Block(AgcBlockError::BodyRootMismatch))));
    let mut again = rotated.clone();
    again.body.payments[n - 2].proof = proof_of(1);
    again.body.payments[n - 1].proof[PROOF_BYTES - 1] = 9;
    again.body.payments[n - 1].proof[0] = 0xFF;
    assert!(matches!(s.apply_block(&again), Err(AgcStateError::Block(AgcBlockError::BodyRootMismatch))));
    assert_eq!(check.calls.get() - calls, 0, "every rotation under one header is free to refuse, and costs the attacker a new proof of work to try");
}

/// ⭐ D-85 F3: `branch_work` is measured above a refusal's OWN fork point, so a refusal from a DIFFERENT fork is not compared with
/// the existing report's number. The newer report replaces the old; the same fork keeps the heavier one (a lighter refusal does not
/// lower the bar).
#[test]
fn agc_state_the_stuck_report_compares_work_only_between_refusals_of_the_same_fork() {
    let (mut x, mut y, common) = two_states_sharing(6);
    let a = extend(&mut x, 6, 100); // tip 12
    let deep = extend(&mut y, 7, 200); // forks at 6: work 7 above its fork
    x.set_max_rewind_depth(3);
    x.choose_fork(6, &deep).expect_err("too deep");
    assert_eq!((x.stuck().unwrap().fork_height, x.stuck().unwrap().branch_work), (6, 7));
    // A second refusal forking at 8 (depth 4 > 3) with 6 blocks: heavier than the 4 blocks it replaces, but LESS work above its own
    // fork than the first report shows (7). It must not be discarded as "lighter".
    let mut z = started(ModelCheck::default());
    for blk in common.iter().chain(&a[..2]) {
        z.apply_block(blk).unwrap();
    }
    let other = extend(&mut z, 6, 300);
    x.choose_fork(8, &other).expect_err("too deep");
    let report = x.stuck().unwrap();
    assert_eq!((report.fork_height, report.branch_work, report.refusals), (8, 6, 2), "the newer fork's report replaces the old");
    // The same fork again, lighter than what is reported, leaves the report as it is and only counts.
    x.choose_fork(8, &other[..5]).expect_err("too deep");
    assert_eq!((x.stuck().unwrap().branch_work, x.stuck().unwrap().refusals), (6, 3));
    // The same fork again, HEAVIER than what is reported, raises the bar (the node must now reach the heavier branch's work).
    let longer: Vec<AgcBlock> = other.iter().cloned().chain(extend(&mut z, 1, 400)).collect();
    x.choose_fork(8, &longer).expect_err("too deep");
    let report = x.stuck().unwrap();
    assert_eq!((report.fork_height, report.branch_work, report.refusals), (8, 7, 4), "a heavier refusal of the same fork replaces");
}

/// Matrix row "Duplicate commitment, across blocks": **accepted** (D-53 §2, D-62). No global commitment check exists; the
/// in-block scan stays (`agc_state_duplicate_output_commitments_inside_a_block_are_rejected`).
#[test]
fn agc_state_a_commitment_already_on_chain_is_accepted_in_a_later_block() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    // A payer's output, mined.
    let first = payment(1, root);
    let b4 = build(&mut s, Build::new(vec![first.clone()], 20));
    s.apply_block(&b4).unwrap();
    // A coinbase note that has matured into the tree: block 2's, which entered at height 4.
    let cb2 = s.record(2).unwrap().unwrap().coinbase.unwrap();
    let mut hasher = Poseidon2::new().unwrap();
    let note2: CoinbaseNote = derive_coinbase_note(&mut hasher, &cb2.pk, &cb2.tag_field, u128::from(cb2.amount), 2, s.blocks_per_epoch()).unwrap();
    let root = root_now(&s);

    // Later blocks carry payments whose outputs equal commitments already on chain: a payer output and a coinbase note.
    let mut again = payment(2, root);
    again.out0 = first.out0;
    let b5 = build(&mut s, Build::new(vec![again.clone()], 21));
    s.apply_block(&b5).expect("a payer output equal to one on chain is accepted");
    let mut over_coinbase = payment(3, root);
    over_coinbase.out1 = *note2.commitment();
    let b6 = build(&mut s, Build::new(vec![over_coinbase], 22));
    s.apply_block(&b6).expect("an output equal to an earlier coinbase note is accepted");
    assert_eq!(s.tip_height().unwrap(), Some(6));
    // Both landed as leaves of their own: duplicates collapse (positionally independent nullifiers), they do not multiply.
    let notes = s.notes().unwrap();
    assert!(notes.commitment(0).is_ok());
}

/// D-82: the relay serves from the block it ANNOUNCED (the one `body_root` binds). ⭐ Story 4.7: a pooled VARIANT of the block's payment has another
/// transaction id, so it is another id. ⭐ Story 22.17 (D-836): and from that block ALONE: the serving side is given no pool, so the variant's id and the
/// id of a payment of no block get nothing.
#[test]
fn agc_relay_serve_fetch_answers_from_the_announced_block_alone() {
    let mut pair = pair();
    let (block, _announce, announced) = mine_and_announce(&mut pair);
    let key = announced.key();
    let id_of = |p: &PaymentTransaction| salted_short_id(NET, &key, &p.transaction_id_for_network(NET).unwrap());
    // A VARIANT of p1 (the same nullifier, another fee) and a payment that is in no block: what a pool could hold and the serving side is never given.
    let variant = PaymentTransaction { fee: pair.p1.fee + 123, ..pair.p1.clone() };
    let extra = payment(9, root_now(&pair.y));

    let ask = |ids: Vec<ShortId>| FetchByShortIds { nonce: announced.nonce(), short_ids: ids };
    let served = serve_fetch(&announced, &ask(vec![id_of(&pair.p1)])).unwrap();
    assert_eq!(served.found.len(), 1);
    assert_eq!(served.found[0].fee(), block.body.payments[0].fee, "the announced block's payment, not the pooled variant");
    assert_ne!(served.found[0].fee(), variant.fee);
    let unheld = serve_fetch(&announced, &ask(vec![id_of(&variant), id_of(&extra)])).unwrap();
    assert!(unheld.found.is_empty(), "an id the block does not hold gets nothing");
}

/// D-82: only an `AmountOverflow` is a verdict on the block. `ZeroMedian` and `PenaltyAboveBound` are caller bugs ("never a
/// miner's choice"), so a bug in this node must not put a valid block on the list.
#[test]
fn agc_state_is_the_blocks_fault_blames_the_block_only_for_a_coinbase_overflow() {
    assert!(AgcStateError::Coinbase(AgcCoinbaseError::AmountOverflow { reward: 1, fees: 2 }).is_the_blocks_fault());
    assert!(!AgcStateError::Coinbase(AgcCoinbaseError::ZeroMedian).is_the_blocks_fault());
    assert!(!AgcStateError::Coinbase(AgcCoinbaseError::PenaltyAboveBound { block_bytes: 3, median: 1 }).is_the_blocks_fault());
    assert!(!AgcStateError::Coinbase(AgcCoinbaseError::FeesBelowPenalty { fees: 1, penalty: 2 }).is_the_blocks_fault());
}

/// ⛔ **D-82's rule, at the seam D-86 opened, as it stands after Story 14.8.** Since D-86, `body_root` is computed through the wire encoding. That encoding used to
/// ask the **embedded verification key** for `log_n`, so `WireError::Vk(_)` was reachable from `check_body_root_for_network` and was this node's own fault, never the
/// block's. ⭐ There is no `log_n` now and no key is read by the encoding (`WireError::Vk` is gone, a deleted subject), so **every `WireError` is a property of the
/// payment's own bytes and is the block's fault**: a node whose key were unusable would refuse to START (`check_vk`), and a verifier fault is
/// `RejectReason::VerifierUnavailable`, which is not the block's fault (`agc_state_a_verifier_fault_is_this_nodes_fault...`).
#[test]
fn agc_state_every_wire_error_reached_through_body_root_is_the_blocks_fault() {
    use crate::validation::payment::WireError;
    for source in [
        WireError::Proof(agc_plonk_verifier::Error::ProofLength { got: 8 }),
        WireError::WrongLength { expected: 751, found: 8 },
        WireError::BadLength { field: "ct0", expected: 40, found: 39 },
        WireError::FieldTooWide { field: "city", value: u64::from(u32::MAX), bytes: 2 },
        WireError::NonCanonicalField { field: "root" },
    ] {
        let e = AgcStateError::Block(AgcBlockError::Payment { index: 0, source });
        assert!(e.is_the_blocks_fault(), "{e:?}");
    }
}
