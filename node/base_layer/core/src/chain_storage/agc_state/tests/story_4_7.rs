// Copyright 2026. The AggoraCoin Project
//
// Story 4.7 (DW-517, DW-711, DW-518, DW-345's open half, DW-854; D-815 §2): **compact relay runs on the live path, a payment is named by its TRANSACTION id
// (salted, 8 bytes), and a proof variant cannot stall it.** Every test name starts `story_4_7_`. The pool, the announcement and the rebuild are
// exercised in process, as Stories 2.6c and 4.5 do; the live service is built the way `bootstrap.rs` builds it (`live_service`) over a stub driver
// whose pool is a real `AgcMempool` read through `pool_held_by_short_ids`.
//
// ⛔ No test here hard-codes a per-block number: counts come from the constants (the 60 s constants story re-derives them).
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
    Mutex,
};

use async_trait::async_trait;
use tari_comms::protocol::rpc::{mock::RpcRequestMock, RpcStatusCode};
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, ProofOfWork};
use tari_utilities::ByteArray;
use tari_utilities::epoch_time::EpochTime;

use super::{
    story_4_5::{mined_block_of, Pool, SendCheck},
    *,
};
use crate::{
    agc_service::{
        fetch_budget,
        item_relay::{PUSH_ADDED, PUSH_ALREADY_KNOWN, PUSH_NEEDS_PAYMENTS, PUSH_NEEDS_SYNC, PUSH_REFUSED},
        max_ids_per_fetch,
        nonce_seed,
        pick_nonce,
        rebuild_block,
        rebuild_block_with,
        relay,
        relay_id,
        salted_short_id,
        serve_fetch,
        AgcCompactBlock,
        AgcMempool,
        AnnouncedBlock,
        FetchByShortIds,
        FetchedPayments,
        PreparedPush,
        RebuildContext,
        RelayError,
        RelayPeer,
        ShortId,
        FETCH_REPLY_CAP_BYTES,
        MAX_RELAY_FETCH_ROUNDS,
        SHORT_ID_BYTES,
    },
    base_node::sync::agc_sync::{
        live_service,
        AgcCompactTransport,
        AgcSyncError,
        AgcSyncPeer,
        AgcSyncRpcService,
        AgcSyncService,
        CompactSyncPeer,
        FETCH_RESPONSE_CAP_BYTES,
    },
    blocks::agc_block::body_root_from_ids,
    chain_storage::chain_model_driver::{
        ChainModelDriver,
        DrivenBlock,
        DrivenForkChoice,
        DrivenPooled,
        DrivenReorg,
        DrivenTemplate,
        DrivenTip,
        DriverError,
        DriverHealth,
    },
    proto,
    proto::base_node::{AgcPushCompactRequest, AgcSyncBlocksRequest},
    test_helpers::create_peer_manager,
    validation::payment::{AnyPayment, TwoInputPayment, MAX_PAYMENT_WIRE_LEN, PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN},
};

// ---- fixtures ---------------------------------------------------------------------------------------------------------------

/// A block of the given payments in both lists, its header over their real `body_root` (no state: the relay checks the root and the shape, never a proof).
fn block_of(ones: Vec<PaymentTransaction>, twos: Vec<TwoInputPayment>) -> AgcBlock {
    let body = AgcBlockBody {
        coinbase: Some(CoinbaseOutput::new(small(700), tag(700)).unwrap()),
        payments: ones,
        two_input_payments: twos,
        ..Default::default()
    };
    let header = AgcBlockHeader {
        version: 0,
        height: 5,
        prev_hash: FixedHash::zero(),
        timestamp: EpochTime::from(1),
        note_root: [0; 32],
        body_root: body.body_root_for_network(NET, 0).unwrap(),
        pow: ProofOfWork::new(PowAlgorithm::RandomXM),
        nonce: 0,
    };
    AgcBlock::new(header, body)
}

/// A pool holding exactly these payments (admitted past the state: the relay's concern is what the pool HOLDS).
fn pool_of(payments: impl IntoIterator<Item = AnyPayment>) -> AgcMempool<ModelCheck> {
    let mut pool = AgcMempool::new(ModelCheck::default()).with_network(NET);
    for p in payments {
        pool.pool_mut_for_test().insert(p).expect("a pooled payment");
    }
    pool
}

/// The one-input payment `n` and its proof VARIANT: the same spend, another valid proof, so another transaction id (DW-711).
fn one(n: u64) -> PaymentTransaction {
    payment(n, [1; 32])
}

fn one_variant(n: u64) -> PaymentTransaction {
    PaymentTransaction { proof: proof_of(9), ..one(n) }
}

fn two(n: u64) -> TwoInputPayment {
    two_input(n, [1; 32])
}

fn two_variant(n: u64) -> TwoInputPayment {
    TwoInputPayment { proof: proof_of(9), ..two(n) }
}

fn sid_of(key: &relay::ShortIdKey, p: &AnyPayment) -> ShortId {
    salted_short_id(NET, key, &p.transaction_id_for_network(NET).unwrap())
}

/// The announcing peer: serves from the block it announced; records every request and the payment bytes it sent.
struct Announcer {
    announced: AnnouncedBlock,
    requests: Vec<Vec<ShortId>>,
    bytes_sent: usize,
}

impl Announcer {
    fn new(block: &AgcBlock) -> Self {
        Self { announced: AnnouncedBlock::new(block.clone(), NET, 0).unwrap(), requests: Vec::new(), bytes_sent: 0 }
    }
}

impl RelayPeer for Announcer {
    fn fetch(&mut self, request: &FetchByShortIds) -> Result<FetchedPayments, RelayError> {
        self.requests.push(request.short_ids.clone());
        let answer = serve_fetch(&self.announced, request)?;
        self.bytes_sent += answer.found.iter().map(|p| p.wire_size() as usize).sum::<usize>();
        Ok(answer)
    }
}

/// Every pooled payment is found by its relay id, nothing else is, and the index is exactly as long as the pool.
fn assert_index_follows_the_pool(pool: &AgcMempool<ModelCheck>, when: &str) {
    let p = pool.pool();
    let net = p.relay_network();
    let pooled: Vec<&AnyPayment> = p.ordered().collect();
    assert_eq!(p.relay_index_len(), pooled.len(), "{when}: the index is as long as the pool");
    assert_eq!(p.relay_entries().count(), pooled.len(), "{when}: and enumerates the same entries");
    for tx in pooled {
        let id = tx.transaction_id_for_network(net).unwrap();
        assert_eq!(p.get_by_relay_id(&id).map(AnyPayment::short_id), Some(tx.short_id()), "{when}: a pooled payment is found by its id");
    }
}

/// Short ids cut to `n` bytes on this thread until dropped: a collision can then be forced without 2^32 payments.
struct ShortIds(usize);

impl ShortIds {
    fn cut_to(n: usize) -> Self {
        relay::keep_short_id_bytes_for_test(n);
        ShortIds(n)
    }
}

impl Drop for ShortIds {
    fn drop(&mut self) {
        relay::keep_short_id_bytes_for_test(SHORT_ID_BYTES);
    }
}

// ---- T1: the relay id binds the proof ---------------------------------------------------------------------------------------

/// ⭐ **(a) DW-711.** The receiver holds variant B of payment P; the block carries variant A. The rebuild fetches exactly one payment (A), in round one, with
/// no second round, and the result is the full block byte for byte. The same scenario run through an in-test copy of the OLD nullifier keying shows the
/// before-cost (every held payment re-fetched), asserted, so the test shows the fix.
#[test]
fn story_4_7_a_held_variant_is_fetched_alone_in_round_one() {
    let block = block_of((1..=6).map(one).collect(), vec![]);
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    let key = announce.key(NET);
    // the receiver holds five of the block's payments and a VARIANT of the third
    let held: Vec<PaymentTransaction> = vec![one(1), one(2), one_variant(3), one(4), one(5), one(6)];
    let receiver = pool_of(held.iter().cloned().map(AnyPayment::One));
    let mut announcer = Announcer::new(&block);
    let report = rebuild_block(&announce, &receiver, &mut announcer, NET).expect("rebuilt");
    assert_eq!(report.fetch_rounds, 1, "one round");
    assert_eq!(report.refetched, 0, "nothing re-fetched");
    assert_eq!((report.from_mempool, report.fetched), (5, 1), "five from the pool, exactly the variant fetched");
    assert_eq!(announcer.requests, vec![vec![sid_of(&key, &AnyPayment::One(one(3)))]], "one request, for the announced variant's id alone");
    assert_eq!(report.fetched_bytes, u128::from(one(3).wire_size()), "bytes fetched are one payment's wire size");
    assert_eq!(report.block.to_bytes().unwrap(), block.to_bytes().unwrap(), "the full block, byte for byte");

    // The BEFORE-cost: Story 2.6c keyed the relay on the nullifier, an in-test copy. Every id is "held" (the variant shares its nullifier), so round one
    // fetches nothing, `body_root` then fails on the variant, and round two re-fetches EVERY payment taken from the pool.
    let nullifiers: Vec<_> = block.body.payments.iter().map(|p| p.nullifier).collect();
    let held_old: Vec<&PaymentTransaction> = held.iter().filter(|h| nullifiers.contains(&h.nullifier)).collect();
    let round_one_old = nullifiers.len() - held_old.len();
    let same_ids = block
        .body
        .payments
        .iter()
        .zip(&held)
        .all(|(a, b)| a.transaction_id_for_network(NET).unwrap() == b.transaction_id_for_network(NET).unwrap());
    assert!(!same_ids, "a variant fails the first rebuild's body_root");
    let before_cost = round_one_old + held_old.len();
    assert_eq!(before_cost, block.body.payments.len(), "the old keying re-fetched every held payment, the whole block");
    assert!(before_cost > report.fetched, "the fix: {} payments fetched, against {before_cost}", report.fetched);
}

/// **(b)** A variant never scores the peer: through the real `CompactSyncPeer` (where a fault would be `PeerFault`) the receiver that holds variant B rebuilds
/// the block with no fault; its pool still holds B until the block applies, and then holds neither (the nullifier is spent).
#[tokio::test(flavor = "multi_thread")]
async fn story_4_7_a_variant_never_scores_the_peer() {
    let (mut y, block, py) = mined_block_of(3);
    let variant = PaymentTransaction { proof: proof_of(9), ..block.body.payments[1].clone() };
    for p in [&block.body.payments[0], &variant, &block.body.payments[2]] {
        py.lock().unwrap().submit(p.clone(), &y).unwrap();
    }
    let transport = Arc::new(Local::new(&block));
    let peer = CompactSyncPeer::new(transport.clone(), py.clone(), NET);
    let rebuilt = peer.blocks(block.header.height, 1).await.expect("a variant is not the peer's fault");
    assert_eq!(rebuilt.len(), 1);
    assert_eq!(transport.fetches.load(Ordering::SeqCst), 1, "one fetch, for the variant");
    assert_eq!(py.lock().unwrap().len(), 3, "the pool still holds its own copy until the block applies");
    let rebuilt_block = AgcBlock::try_from(rebuilt[0].clone()).unwrap();
    assert_eq!(rebuilt_block.to_bytes().unwrap(), block.to_bytes().unwrap());
    y.apply_block(&rebuilt_block).expect("the rebuilt block applies");
    py.lock().unwrap().on_block_applied(&y).unwrap();
    let pool = py.lock().unwrap();
    assert_eq!((pool.len(), pool.pool().relay_index_len()), (0, 0), "then it holds neither the variant nor the block's own payment");
}

/// **(c)** The relay index follows the pool through every path that adds or removes a payment: an admit, an eviction for room, an applied block, a reorg that
/// puts an abandoned block's payments back.
#[test]
fn story_4_7_the_index_follows_the_pool() {
    let (mut x, mut y, _) = two_states_sharing(4);
    let root = root_now(&x);
    let size = one(0).wire_size() as u128;
    // a pool with room for exactly three payments
    let mut pool = AgcMempool::with_byte_limit(ModelCheck::default(), 3 * size).with_network(NET);
    let cheap: Vec<PaymentTransaction> = (1..=3).map(|n| PaymentTransaction { fee: 800_000 + n, ..payment(n, root) }).collect();
    for p in &cheap {
        pool.submit(p.clone(), &x).unwrap();
        assert_index_follows_the_pool(&pool, "after an admit");
    }
    // a fourth, dearer one evicts the cheapest
    let dear = PaymentTransaction { fee: 9_000_000, ..payment(4, root) };
    pool.submit(dear.clone(), &x).unwrap();
    assert_eq!(pool.len(), 3);
    assert_index_follows_the_pool(&pool, "after an eviction for room");
    assert!(pool.pool().get_by_relay_id(&AnyPayment::One(cheap[0].clone()).transaction_id_for_network(pool.pool().relay_network()).unwrap()).is_none(), "the evicted payment is not found");
    // a block that mines one of them
    let a5 = build(&mut x, Build::new(vec![dear.clone()], 300));
    x.apply_block(&a5).unwrap();
    pool.on_block_applied(&x).unwrap();
    assert_eq!(pool.len(), 2);
    assert_index_follows_the_pool(&pool, "after an applied block");
    // a reorg: the other chain mined a different payment; the abandoned block's payment goes back
    let b5 = build(&mut y, Build::new(vec![cheap[2].clone()], 400));
    y.apply_block(&b5).unwrap();
    reorg_in_tests(&mut x, 4, std::slice::from_ref(&b5)).unwrap();
    pool.on_reorg(&x, std::slice::from_ref(&a5)).unwrap();
    assert_index_follows_the_pool(&pool, "after a reorg");
    assert!(pool.get(&dear.short_id()).is_some(), "the abandoned block's payment is pooled again");
    let id = AnyPayment::One(dear.clone()).transaction_id_for_network(pool.pool().relay_network()).unwrap();
    assert!(pool.pool().get_by_relay_id(&id).is_some(), "and found by its id");
}

/// **(d)** Both lists: a block with payments in the one-input list and in 14.8a's two-input list rebuilds, and a variant in either is fetched alone.
#[test]
fn story_4_7_both_lists() {
    let block = block_of(vec![one(1), one(2)], vec![two(1), two(2)]);
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    assert_eq!((announce.short_ids.len(), announce.two_input_short_ids.len()), (2, 2), "one id vector per list");
    let key = announce.key(NET);
    // the receiver holds one of each exactly, and a variant of the other of each
    let receiver = pool_of([AnyPayment::One(one(1)), AnyPayment::One(one_variant(2)), AnyPayment::Two(two(1)), AnyPayment::Two(two_variant(2))]);
    let mut announcer = Announcer::new(&block);
    let report = rebuild_block(&announce, &receiver, &mut announcer, NET).expect("rebuilt");
    assert_eq!((report.from_mempool, report.fetched, report.fetch_rounds, report.refetched), (2, 2, 1, 0));
    assert_eq!(
        announcer.requests,
        vec![vec![sid_of(&key, &AnyPayment::One(one(2))), sid_of(&key, &AnyPayment::Two(two(2)))]],
        "a variant in either list is fetched alone, in its own list's slot"
    );
    assert_eq!(report.fetched_bytes, (PAIR_WIRE_LEN + PAIR_TWO_INPUT_WIRE_LEN) as u128);
    assert_eq!(report.block.to_bytes().unwrap(), block.to_bytes().unwrap());
    // a cold receiver fetches every payment of both lists, once
    let mut announcer = Announcer::new(&block);
    let cold = rebuild_block(&announce, &pool_of([]), &mut announcer, NET).unwrap();
    assert_eq!((cold.from_mempool, cold.fetched, cold.fetch_rounds), (0, 4, 1));
    assert_eq!(cold.block.to_bytes().unwrap(), block.to_bytes().unwrap(), "a cold receiver's block is byte-identical");
    // a payment of the wrong shape for its list's id is refused by name
    struct WrongShape(AnyPayment);
    impl RelayPeer for WrongShape {
        fn fetch(&mut self, _: &FetchByShortIds) -> Result<FetchedPayments, RelayError> {
            Ok(FetchedPayments { found: vec![self.0.clone()] })
        }
    }
    let one_block = block_of(vec![one(1)], vec![]);
    let one_announce = AgcCompactBlock::from_block(&one_block, NET, 0).unwrap();
    assert!(matches!(
        rebuild_block(&one_announce, &pool_of([]), &mut WrongShape(AnyPayment::Two(two(1))), NET),
        Err(RelayError::UnrequestedTransaction { .. })
    ));
}

/// **(e)** One definition: the relay id IS `transaction_id_for_network` for every fixture, and `body_root_from_ids` over the relay ids is the header's
/// `body_root`.
#[test]
fn story_4_7_the_relay_id_is_the_transaction_id() {
    let block = block_of(vec![one(1), one(2), one(3)], vec![two(1), two(2)]);
    let ones: Vec<FixedHash> = block
        .body
        .payments
        .iter()
        .map(|p| {
            let id = relay_id(&AnyPayment::One(p.clone()), NET).unwrap();
            assert_eq!(FixedHash::from(id), p.transaction_id_for_network(NET).unwrap(), "a one-input payment's relay id is its transaction id");
            FixedHash::from(id)
        })
        .collect();
    let twos: Vec<FixedHash> = block
        .body
        .two_input_payments
        .iter()
        .map(|p| {
            let id = relay_id(&AnyPayment::Two(p.clone()), NET).unwrap();
            assert_eq!(FixedHash::from(id), p.transaction_id_for_network(NET).unwrap(), "a two-input payment's relay id is its OWN list's id");
            FixedHash::from(id)
        })
        .collect();
    assert_ne!(
        relay_id(&AnyPayment::One(one(1)), NET).unwrap(),
        relay_id(&AnyPayment::One(one_variant(1)), NET).unwrap(),
        "a proof variant has another id"
    );
    let root = body_root_from_ids(NET, 0, block.body.coinbase.as_ref(), &ones, &[], &[], &[], &[], &[], &twos).unwrap();
    assert_eq!(root, block.header.body_root, "the relay ids ARE what body_root chains");
}

/// **D-815 §2 (Jean):** variant A seeded to half the receivers and variant B to the rest: every receiver rebuilds the block byte for byte, and a receiver
/// holding the OTHER variant fetches exactly one payment.
#[test]
fn story_4_7_two_variants_in_two_pools_both_rebuild() {
    let block = block_of((1..=5).map(one).collect(), vec![]);
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    for receiver in 0..6 {
        let holds_b = receiver >= 3;
        let held: Vec<PaymentTransaction> = (1..=5).map(|n| if n == 2 && holds_b { one_variant(n) } else { one(n) }).collect();
        let pool = pool_of(held.into_iter().map(AnyPayment::One));
        let mut announcer = Announcer::new(&block);
        let report = rebuild_block(&announce, &pool, &mut announcer, NET).unwrap();
        assert_eq!(report.fetched, usize::from(holds_b), "receiver {receiver}");
        assert_eq!(report.fetch_rounds, u8::from(holds_b));
        assert_eq!(report.block.to_bytes().unwrap(), block.to_bytes().unwrap(), "receiver {receiver} has the block byte for byte");
    }
}

/// **D-815 §2:** a short id that matches two pooled payments is fetched whole, and two payments sharing a short id inside one announcement are the
/// announcer's fault: it re-picks the nonce (and a forged announcement that repeats an id is refused by name).
#[test]
fn story_4_7_a_short_id_collision_is_fetched_whole() {
    let _cut = ShortIds::cut_to(1);
    // In the POOL: find a payment `q` whose 1-byte id collides with `p`'s under the announcement's key.
    let block = block_of(vec![one(1)], vec![]);
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    let key = announce.key(NET);
    let target = sid_of(&key, &AnyPayment::One(one(1)));
    let q = (100u64..5_000)
        .map(one)
        .find(|q| sid_of(&key, &AnyPayment::One(q.clone())) == target)
        .expect("with 1-byte ids a collision turns up within a few hundred payments");
    let receiver = pool_of([AnyPayment::One(one(1)), AnyPayment::One(q)]);
    let mut announcer = Announcer::new(&block);
    let report = rebuild_block(&announce, &receiver, &mut announcer, NET).expect("rebuilt");
    assert_eq!((report.from_mempool, report.fetched, report.fetch_rounds), (0, 1, 1), "an id two pooled payments answer to is fetched whole");
    assert_eq!(report.block.to_bytes().unwrap(), block.to_bytes().unwrap());

    // INSIDE an announcement: a block whose two payments collide under nonce 0 is announced under a nonce that makes them distinct.
    let (a, b) = (1u64..400)
        .flat_map(|n| (n + 1..=400).map(move |m| (n, m)))
        .find(|(n, m)| {
            let blk = block_of(vec![one(*n), one(*m)], vec![]);
            let key0 = relay::ShortIdKey { header_hash: *blk.header.hash_for_network(NET), nonce: 0 };
            sid_of(&key0, &AnyPayment::One(one(*n))) == sid_of(&key0, &AnyPayment::One(one(*m)))
        })
        .expect("a colliding pair");
    let blk = block_of(vec![one(a), one(b)], vec![]);
    let hash = *blk.header.hash_for_network(NET);
    let ids = [*one(a).transaction_id_for_network(NET).unwrap(), *one(b).transaction_id_for_network(NET).unwrap()];
    let (nonce, short) = pick_nonce(NET, hash, &ids, 0).expect("a nonce with distinct ids");
    assert_ne!(nonce, 0, "nonce 0 collides, so the announcer re-picked");
    assert_ne!(short[0], short[1]);
    let announce = AgcCompactBlock::from_block(&blk, NET, 0).unwrap();
    assert_eq!(announce.nonce, nonce);
    assert!(announce.check_counts().is_ok());
    // the serving side derives the very same nonce for the very same seed
    assert_eq!(AnnouncedBlock::new(blk.clone(), NET, 0).unwrap().nonce(), nonce);
    let mut forged = announce.clone();
    forged.short_ids[1] = forged.short_ids[0];
    assert_eq!(forged.check_counts().unwrap_err(), RelayError::DuplicateShortId { index: 1 }, "a repeated id is the announcer's fault, refused by name");
}

/// The hashing cost of a salted id is one keyed hash per pooled payment per announcement. Measured and printed (the number `docs/design.md` §9 records).
#[test]
fn story_4_7_the_per_announcement_hashing_cost_is_one_keyed_hash_per_pooled_payment() {
    let key = relay::ShortIdKey { header_hash: [7; 32], nonce: 1 };
    let ids: Vec<[u8; 32]> = (0..20_000u64).map(|n| *one(n).transaction_id_for_network(NET).unwrap()).collect();
    let start = std::time::Instant::now();
    let mut sink = 0u8;
    for id in &ids {
        sink ^= salted_short_id(NET, &key, id)[0];
    }
    let elapsed = start.elapsed();
    println!("story_4_7: {} salted short ids in {elapsed:?} ({:?} each; sink {sink})", ids.len(), elapsed / ids.len() as u32);
    // loose by design (a debug or a loaded machine): a keyed hash of a few hundred bytes of work is far under a millisecond
    assert!(elapsed / (ids.len() as u32) < std::time::Duration::from_millis(1));
}

// ---- T2: checks before work, and the budget ------------------------------------------------------------------------------------

/// **A junk header costs nothing:** the gate refuses the announced header, and no item was decoded and no id was fetched. A malformed count is refused
/// even before the gate.
#[test]
fn story_4_7_a_junk_header_costs_no_decode_and_no_fetch() {
    let block = block_of((1..=4).map(one).collect(), vec![]);
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    let decodes = relay::item_decodes_for_test();
    let gated = AtomicUsize::new(0);
    let gate = |_: &AgcBlockHeader| -> Result<(), RelayError> {
        gated.fetch_add(1, Ordering::SeqCst);
        Err(RelayError::HeaderRefused("its proof of work fails".into()))
    };
    let ctx = RebuildContext { network: NET, header_gate: &gate, byte_cap: None };
    let mut announcer = Announcer::new(&block);
    let empty = pool_of([]);
    let pool = crate::agc_service::PoolRef(&empty);
    let err = rebuild_block_with(&announce, &pool, &mut announcer, &ctx).unwrap_err();
    assert!(matches!(err, RelayError::HeaderRefused(_)), "{err:?}");
    assert_eq!(gated.load(Ordering::SeqCst), 1, "the gate ran");
    assert_eq!(relay::item_decodes_for_test(), decodes, "no item was decoded");
    assert!(announcer.requests.is_empty(), "no id was fetched");
    // a count no block can hold is refused before even the gate runs
    let mut over = announce.clone();
    over.short_ids = (0..=crate::agc_service::max_payments_per_block().unwrap() as u64).map(u64::to_le_bytes).collect();
    let err = rebuild_block_with(&over, &pool, &mut announcer, &ctx).unwrap_err();
    assert!(matches!(err, RelayError::TooManyShortIds { .. }), "{err:?}");
    assert_eq!(gated.load(Ordering::SeqCst), 1, "the gate did not run for it");
    // and an honest header takes the same path through to a block
    let ok = |_: &AgcBlockHeader| -> Result<(), RelayError> { Ok(()) };
    let ctx = RebuildContext { network: NET, header_gate: &ok, byte_cap: None };
    assert!(rebuild_block_with(&announce, &pool, &mut Announcer::new(&block), &ctx).is_ok());
    assert_eq!(relay::item_decodes_for_test(), decodes + 1, "now the items were decoded, once");
}

/// **Crafted ids cannot exceed the budget.** A announcer that names ids it cannot serve ends in `MissingTransaction` after round one with bytes fetched
/// within the budget computed from the same constants; a chain cap below the announcement's weight makes honest answers `OverBudget`.
#[test]
fn story_4_7_crafted_ids_cannot_exceed_the_budget() {
    let block = block_of((1..=3).map(one).collect(), vec![]);
    let mut announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    // Crafted: forty more ids, none of which the announcer can serve.
    for n in 0..40u64 {
        announce.short_ids.push((n + 1).to_le_bytes());
    }
    let budget = fetch_budget(announce.short_ids.len(), 0, None).unwrap();
    // The budget counts each id at its list's LARGER length, a first payment's (Story 24.7a: 751 B, or 1,551 B behind a trailer), so a block of first payments is
    // never refused; the chain's own byte cap bounds it below. The honest payments of this block carry no trailer: 751 B each.
    let budget_each = PAIR_FIRST_WIRE_LEN as u128;
    let each = PAIR_WIRE_LEN as u128;
    assert_eq!(budget.max_payments, announce.short_ids.len());
    assert_eq!(budget.max_bytes, announce.short_ids.len() as u128 * budget_each, "the budget is ids times one payment's LARGEST wire size, from the constants");
    assert!(budget.max_bytes <= phase1_math::BLOCK_CEILING_BYTES);
    assert_eq!(budget.max_requests, announce.short_ids.len().div_ceil(max_ids_per_fetch().unwrap()));
    let mut announcer = Announcer::new(&block);
    let err = rebuild_block(&announce, &pool_of([]), &mut announcer, NET).unwrap_err();
    assert!(matches!(err, RelayError::MissingTransaction { .. }), "{err:?}");
    assert!(announcer.bytes_sent as u128 <= budget.max_bytes, "bytes fetched are within the budget");
    assert!(announcer.requests.len() <= budget.max_requests && announcer.requests.len() <= usize::from(MAX_RELAY_FETCH_ROUNDS) * budget.max_requests);

    // A chain cap below what the announcement weighs: the honest answers are refused whole as over budget, and nothing is placed.
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap();
    let ok = |_: &AgcBlockHeader| -> Result<(), RelayError> { Ok(()) };
    let ctx = RebuildContext { network: NET, header_gate: &ok, byte_cap: Some(2 * each) };
    let empty = pool_of([]);
    let pool = crate::agc_service::PoolRef(&empty);
    let mut announcer = Announcer::new(&block);
    let err = rebuild_block_with(&announce, &pool, &mut announcer, &ctx).unwrap_err();
    assert!(matches!(err, RelayError::OverBudget(_)), "{err:?}");
}

/// **A fetch REPLY never exceeds either frame** (D-815 §2): a cold peer fetches a ceiling block's worth at the chain's median, in as many requests as needed,
/// and every reply message fits the messaging frame and the RPC frame, computed from the same constants. The service's own cap is the same figure.
#[test]
fn story_4_7_a_fetch_reply_never_exceeds_either_frame() {
    let per = max_ids_per_fetch().unwrap();
    let ceiling_payments = crate::agc_service::max_payments_per_block().unwrap();
    let largest = MAX_PAYMENT_WIRE_LEN; // the largest a payment is (1,593 B, a first two-input payment), what `reply_element_max` counts
    let element = 1 + 2 + largest; // field tag, a two-byte length varint, the bytes
    let rpc = tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE;
    let messaging = relay::MESSAGING_FRAME_BYTES;
    let requests = ceiling_payments.div_ceil(per);
    assert!(requests > 1, "a ceiling block's payments do not fit one reply: they are split");
    let mut asked = 0;
    for r in 0..requests {
        let ids = per.min(ceiling_payments - asked);
        asked += ids;
        let reply = ids * element + 24; // the response header
        assert!(reply <= rpc, "request {r}: a reply of {reply} B fits the RPC frame of {rpc}");
        assert!(reply <= messaging, "request {r}: and the messaging frame of {messaging}");
    }
    assert_eq!(asked, ceiling_payments, "every payment of the block is asked for exactly once");
    assert_eq!(FETCH_REPLY_CAP_BYTES, FETCH_RESPONSE_CAP_BYTES, "the relay's reply cap is the service's own");
    // a request one id over is refused by name
    let too_many = FetchByShortIds { nonce: 0, short_ids: (0..=per as u64).map(u64::to_le_bytes).collect() };
    assert!(matches!(too_many.to_bytes().and_then(|b| FetchByShortIds::from_bytes(&b)), Err(RelayError::RequestTooLarge { .. })));
    // and the real reply of a full request, encoded, fits both frames: at the WORST size (every element the largest a payment is; Story 24.7a P7b), where it was 751 B
    let payments: Vec<Vec<u8>> = (0..per as u64).map(|n| vec![n as u8; MAX_PAYMENT_WIRE_LEN]).collect();
    let msg = proto::base_node::AgcFetchPaymentsResponse { payments };
    let size = prost::Message::encoded_len(&msg) + 24;
    assert!(size <= rpc && size <= messaging, "a full request's real reply is {size} B");
}

// ---- T3: live wiring -------------------------------------------------------------------------------------------------------

/// An in-process announcer as a compact transport: serves its one block from its announcement and `serve_fetch`, counts its fetches, and can wait on a gate
/// inside a fetch.
struct Local {
    announce: AgcCompactBlock,
    announced: AnnouncedBlock,
    fetches: AtomicUsize,
    /// How many times the announcements (method 5) and the full blocks (method 4) were asked for.
    compact_calls: AtomicUsize,
    full_calls: AtomicUsize,
    gate: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    in_fetch: Mutex<Option<std::sync::mpsc::Sender<()>>>,
}

impl Local {
    fn new(block: &AgcBlock) -> Self {
        Self {
            announce: AgcCompactBlock::from_block(block, NET, 0).unwrap(),
            announced: AnnouncedBlock::new(block.clone(), NET, 0).unwrap(),
            fetches: AtomicUsize::new(0),
            compact_calls: AtomicUsize::new(0),
            full_calls: AtomicUsize::new(0),
            gate: Mutex::new(None),
            in_fetch: Mutex::new(None),
        }
    }
}

#[async_trait]
impl AgcSyncPeer for Local {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(None)
    }

    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(None)
    }

    async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok(Vec::new())
    }

    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.full_calls.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }
}

#[async_trait]
impl AgcCompactTransport for Local {
    async fn compact_blocks(&self, _: u64, _: u64) -> Result<Vec<AgcCompactBlock>, AgcSyncError> {
        self.compact_calls.fetch_add(1, Ordering::SeqCst);
        Ok(vec![self.announce.clone()])
    }

    async fn fetch_payments(&self, _: u64, _: FixedHash, request: &FetchByShortIds) -> Result<FetchedPayments, AgcSyncError> {
        self.fetches.fetch_add(1, Ordering::SeqCst);
        if let Some(tx) = self.in_fetch.lock().unwrap().take() {
            let _ = tx.send(());
        }
        let gate = self.gate.lock().unwrap().take();
        if let Some(gate) = gate {
            // wait for the test to open the gate, off the async worker
            tokio::task::spawn_blocking(move || {
                let _ = gate.recv();
            })
            .await
            .unwrap();
        }
        serve_fetch(&self.announced, request).map_err(|e| AgcSyncError::Transport(e.to_string()))
    }
}

/// ⭐ **DW-518.** A payment submitted to the pool while a rebuild waits on its fetch is admitted at once: the fetch holds no pool lock. (Before this story the
/// compact client locked the pool for the whole rebuild, fetches inside it.)
#[tokio::test(flavor = "multi_thread")]
async fn story_4_7_a_payment_is_admitted_while_a_rebuild_waits_on_its_fetch() {
    let (y, block, py) = mined_block_of(3);
    let transport = Arc::new(Local::new(&block));
    let (in_tx, in_rx) = std::sync::mpsc::channel();
    let (open, gate) = std::sync::mpsc::channel();
    *transport.in_fetch.lock().unwrap() = Some(in_tx);
    *transport.gate.lock().unwrap() = Some(gate);
    let peer = CompactSyncPeer::new(transport.clone(), py.clone(), NET);
    let height = block.header.height;
    let rebuild = tokio::spawn(async move { peer.blocks(height, 1).await });
    // wait until the rebuild is INSIDE its fetch
    tokio::task::spawn_blocking(move || in_rx.recv_timeout(std::time::Duration::from_secs(20)).expect("the rebuild reached its fetch")).await.unwrap();
    // a concurrent submission returns before the gate opens: the pool's lock is FREE (a held lock would never let `try_lock` in)
    let newcomer = payment(77, root_now(&y));
    let started = std::time::Instant::now();
    let submitted = loop {
        if let Ok(mut pool) = py.try_lock() {
            break pool.submit(newcomer, &y).map(|_| pool.len());
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(10), "the pool stayed locked while the rebuild waited on its fetch (DW-518)");
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    };
    assert_eq!(submitted.expect("admitted"), 1);
    assert!(!rebuild.is_finished(), "the rebuild is still waiting on its fetch");
    open.send(()).unwrap();
    let rebuilt = rebuild.await.unwrap().expect("the rebuild finishes once its fetch is answered");
    assert_eq!(rebuilt.len(), 1);
}

/// ⭐ **The poll's rule (T3 (3)).** A round of at most `COMPACT_POLL_MAX_BLOCKS` blocks is taken as announcements, and each announcement's header is compared with
/// the AUTHENTICATED one before an item is decoded or an id fetched; a longer round is a catch-up and stays on the full path (method 4).
#[tokio::test(flavor = "multi_thread")]
async fn story_4_7_the_poll_takes_a_short_gap_compact_and_a_catch_up_in_full() {
    use crate::base_node::sync::agc_sync::{BlockAsk, COMPACT_POLL_MAX_BLOCKS};
    let (_y, block, py) = mined_block_of(2);
    let transport = Arc::new(Local::new(&block));
    let peer = CompactSyncPeer::new(transport.clone(), py, NET);
    let height = block.header.height;
    let progress = std::sync::atomic::AtomicU64::new(0);
    let header = borsh::to_vec(&block.header).unwrap();
    fn ask<'a>(height: u64, count: u64, headers: &'a [Vec<u8>], progress: &'a std::sync::atomic::AtomicU64) -> BlockAsk<'a> {
        BlockAsk { start: height, count, fork: height - 1, headers, progress, start_block_cap: None, lanes: None }
    }
    // a short gap: compact, rebuilt, fetched
    let got = peer.blocks_authenticated(&ask(height, 1, std::slice::from_ref(&header), &progress)).await.expect("a short gap goes compact");
    assert_eq!(got.len(), 1);
    assert_eq!((transport.compact_calls.load(Ordering::SeqCst), transport.full_calls.load(Ordering::SeqCst)), (1, 0));
    assert_eq!(transport.fetches.load(Ordering::SeqCst), 1);
    // an announcement whose header is not the authenticated one is refused before anything is fetched
    let mut other = block.header.clone();
    other.nonce += 1;
    let wrong = borsh::to_vec(&other).unwrap();
    let e = peer.blocks_authenticated(&ask(height, 1, std::slice::from_ref(&wrong), &progress)).await.unwrap_err();
    assert!(matches!(e, AgcSyncError::PeerFault(ref m) if m.contains("authenticated")), "{e:?}");
    assert_eq!(transport.fetches.load(Ordering::SeqCst), 1, "nothing was fetched for it");
    // a catch-up longer than the rule: the full path, no announcement asked for
    let before = transport.compact_calls.load(Ordering::SeqCst);
    peer.blocks_authenticated(&ask(height, COMPACT_POLL_MAX_BLOCKS + 1, &[], &progress)).await.expect("the full path answers");
    assert_eq!((transport.compact_calls.load(Ordering::SeqCst), transport.full_calls.load(Ordering::SeqCst)), (before, 1));
}

/// A stub driver for the live service: it holds a block, a real pool (read through `pool_held_by_short_ids`, as the host answers), and records what the
/// receive side asks of it.
struct LiveDriver {
    block: Option<AgcBlock>,
    pool: Mutex<AgcMempool<SendCheck>>,
    tip: Mutex<DrivenTip>,
    applied: Mutex<Vec<Vec<u8>>>,
    pool_reads: AtomicUsize,
    header_checks: AtomicUsize,
    header_refusal: Mutex<Option<String>>,
}

impl LiveDriver {
    /// A node whose tip is the block's parent (it would build on it), holding `pooled` payments, and the block when `serving`.
    fn new(block: &AgcBlock, pooled: &[PaymentTransaction], serving: bool) -> Arc<Self> {
        let mut pool = AgcMempool::new(SendCheck).with_network(NET);
        for p in pooled {
            pool.pool_mut_for_test().insert(p.clone()).unwrap();
        }
        Arc::new(Self {
            block: serving.then(|| block.clone()),
            pool: Mutex::new(pool),
            tip: Mutex::new(DrivenTip { height: block.header.height - 1, hash: block.header.prev_hash }),
            applied: Mutex::new(Vec::new()),
            pool_reads: AtomicUsize::new(0),
            header_checks: AtomicUsize::new(0),
            header_refusal: Mutex::new(None),
        })
    }
}

fn unavailable<T>() -> Result<T, DriverError> {
    Err(DriverError::Unavailable("stub".into()))
}

impl ChainModelDriver for LiveDriver {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        Ok(Some(*self.tip.lock().unwrap()))
    }

    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unavailable()
    }

    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        let block = AgcBlock::from_bytes(&bytes).map_err(|e| DriverError::Model(Box::new(e)))?;
        self.applied.lock().unwrap().push(bytes);
        let hash = block.hash_for_network(NET);
        *self.tip.lock().unwrap() = DrivenTip { height: block.header.height, hash };
        Ok(DrivenBlock { height: block.header.height, hash, note_root: [0; 32], leaves_appended: 0, coinbase_amount: 0, width_penalty: 0, writes: 0 })
    }

    fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        unavailable()
    }

    fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        unavailable()
    }

    fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
        unavailable()
    }

    fn health(&self) -> Result<DriverHealth, DriverError> {
        unavailable()
    }

    fn max_block_bytes(&self) -> Result<u128, DriverError> {
        Ok(phase1_math::BLOCK_CEILING_BYTES)
    }

    fn check_headers_bytes_from(&self, _: u64, _: Vec<Vec<u8>>, _: Option<Vec<u8>>) -> Result<(), DriverError> {
        self.header_checks.fetch_add(1, Ordering::SeqCst);
        match self.header_refusal.lock().unwrap().clone() {
            Some(why) => Err(DriverError::Model(why.into())),
            None => Ok(()),
        }
    }

    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        Ok(self.block.as_ref().filter(|b| b.header.height == height).map(|b| b.hash_for_network(NET)))
    }

    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        Ok(self.block.as_ref().filter(|b| b.header.height == height).map(|b| b.to_bytes().unwrap()))
    }

    fn pooled_by_short_ids(&self, network: Network, header_hash: [u8; 32], nonce: u64, wanted: Vec<[u8; 8]>) -> Result<DrivenPooled, DriverError> {
        self.pool_reads.fetch_add(1, Ordering::SeqCst);
        let pool = self.pool.lock().unwrap();
        let key = relay::ShortIdKey { header_hash, nonce };
        Ok(DrivenPooled { held: crate::agc_service::pool_held_by_short_ids(&pool, network, &key, &wanted).into_iter().collect() })
    }
}

fn node(b: u8) -> tari_comms::peer_manager::NodeId {
    tari_comms::peer_manager::NodeId::try_from(&vec![b; tari_comms::peer_manager::NodeId::byte_size()][..]).unwrap()
}

/// ⭐ **Story 22.17 (D-836): a node's pool is not a public index.** On the service built the way `bootstrap.rs` builds it, whose host pool holds a payment
/// that is in no announced block and a proof VARIANT of one that is, a fetch is answered from the named block alone: the ids the block does not hold get
/// nothing, and the pool is not even read. (The test replaces Story 4.7's, which asserted the pooled payment WAS served.)
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_serves_only_the_named_blocks_payments_never_the_pool() {
    let block = block_of(vec![one(1), one(2)], vec![two(1)]);
    let (extra, variant) = (one(50), one_variant(2));
    let driver = LiveDriver::new(&block, &[extra.clone(), variant.clone()], true);
    *driver.tip.lock().unwrap() = DrivenTip { height: block.header.height, hash: block.hash_for_network(NET) };
    let service: AgcSyncRpcService = live_service(Some(driver.clone() as Arc<dyn ChainModelDriver>), NET);
    let mock = RpcRequestMock::new(create_peer_manager());
    // the announcement as the service serves it
    let mut rx = service
        .sync_agc_blocks_compact(mock.request_with_context(node(1), AgcSyncBlocksRequest { start_height: block.header.height, count: 1 }))
        .await
        .unwrap()
        .into_inner();
    let announce = AgcCompactBlock::from_bytes(&rx.recv().await.unwrap().unwrap().announcement).unwrap();
    let key = announce.key(NET);
    let fetch = |short_ids: Vec<ShortId>| {
        let ask = FetchByShortIds { nonce: announce.nonce, short_ids };
        let msg = crate::base_node::sync::agc_sync::fetch_request(block.header.height, block.hash_for_network(NET), ask.to_bytes().unwrap());
        let request = mock.request_with_context(node(1), msg);
        let service = service.clone();
        async move { service.fetch_agc_payments(request).await.unwrap().into_message().payments }
    };
    let pooled_only = vec![sid_of(&key, &AnyPayment::One(extra.clone())), sid_of(&key, &AnyPayment::One(variant.clone()))];
    assert!(fetch(pooled_only.clone()).await.is_empty(), "an id the named block does not hold gets nothing, pooled or not");
    // beside ids the block does hold (one of each shape), only those are served
    let mixed = vec![pooled_only[0], announce.short_ids[0], pooled_only[1], announce.two_input_short_ids[0]];
    assert_eq!(
        fetch(mixed).await,
        vec![one(1).to_wire_bytes().unwrap(), AnyPayment::Two(two(1)).to_wire_bytes().unwrap()],
        "the named block's payments and nothing else"
    );
    assert_eq!(driver.pool_reads.load(Ordering::SeqCst), 0, "the serving side never reads the pool");
}

/// Calls method 9 on a service with the announcement of the block under test.
struct Pusher {
    mock: RpcRequestMock,
    announcement: Vec<u8>,
}

impl Pusher {
    async fn call(
        &self,
        service: AgcSyncRpcService,
        sender: u8,
        payments: Vec<Vec<u8>>,
    ) -> Result<proto::base_node::AgcPushCompactResponse, tari_comms::protocol::rpc::RpcStatus> {
        let request = AgcPushCompactRequest { announcement: self.announcement.clone(), payments };
        service.push_agc_compact_block(self.mock.request_with_context(node(sender), request)).await.map(|r| r.into_message())
    }
}

/// The compact push: **(i)** a peer that holds every payment takes the block from the announcement alone (no payment byte crosses), **(ii)** a peer lacking some
/// names them and takes exactly those in a second call, **(iii)** a junk header is refused by the header gate before any pool read, and **(iv)** the sender's
/// `PreparedPush` offers only the block's own payments.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_7_the_push_is_compact_and_falls_back() {
    let block = block_of(vec![one(1), one(2), one(3)], vec![two(1)]);
    let prepared = PreparedPush::new(&block.to_bytes().unwrap(), NET, 7).unwrap();
    let pusher = Pusher { mock: RpcRequestMock::new(create_peer_manager()), announcement: prepared.announcement().to_vec() };
    let call = |service: &AgcSyncRpcService, sender: u8, payments: Vec<Vec<u8>>| pusher.call(service.clone(), sender, payments);

    // (i) holds everything: one call, ADDED, the rebuilt block is the block, and the request carried no payment
    let all: Vec<PaymentTransaction> = vec![one(1), one(2), one(3)];
    let driver = LiveDriver::new(&block, &all, false);
    driver.pool.lock().unwrap().pool_mut_for_test().insert(two(1)).unwrap();
    let service = live_service(Some(driver.clone() as Arc<dyn ChainModelDriver>), NET);
    let r = call(&service, 1, Vec::new()).await.unwrap();
    assert_eq!((r.outcome, r.missing.len()), (PUSH_ADDED, 0), "{}", r.reason);
    assert_eq!(driver.applied.lock().unwrap().as_slice(), &[block.to_bytes().unwrap()], "applied byte for byte");
    assert_eq!(driver.header_checks.load(Ordering::SeqCst), 1, "the header was checked");

    // (ii) lacks two: names exactly them, takes exactly them in the second call
    let driver = LiveDriver::new(&block, &[one(1)], false);
    let service = live_service(Some(driver.clone() as Arc<dyn ChainModelDriver>), NET);
    let r = call(&service, 1, Vec::new()).await.unwrap();
    assert_eq!(r.outcome, PUSH_NEEDS_PAYMENTS, "{}", r.reason);
    assert_eq!(r.missing.len(), 3, "two one-input payments and the two-input one");
    assert!(driver.applied.lock().unwrap().is_empty(), "nothing applied yet");
    let payments = prepared.payments_for(&r.missing).expect("the block's own payments");
    assert_eq!(payments.len(), 3);
    let r_missing_first = r.missing[0].clone();
    let r = call(&service, 2, payments.clone()).await.unwrap();
    assert_eq!(r.outcome, PUSH_ADDED, "{}", r.reason);
    assert_eq!(driver.applied.lock().unwrap().as_slice(), &[block.to_bytes().unwrap()]);
    // a payment nobody asked for in the second call is refused whole
    let driver = LiveDriver::new(&block, &[one(1)], false);
    let service = live_service(Some(driver.clone() as Arc<dyn ChainModelDriver>), NET);
    let stray = one(9).to_wire_bytes().unwrap();
    let r = call(&service, 3, vec![stray]).await.unwrap();
    assert_eq!(r.outcome, PUSH_REFUSED, "{}", r.reason);
    assert!(driver.applied.lock().unwrap().is_empty());
    // the sender offers only the block's own: an id the block does not hold gets the full push instead
    assert!(prepared.payments_for(&[vec![0u8; 8]]).is_none());
    assert!(prepared.payments_for(&[vec![0u8; 3]]).is_none(), "an id that is not 8 bytes");
    // review pass 2026-11-15: a repeated id (a hostile receiver's amplification) is refused before any payment is cloned
    let mut twice = vec![r_missing_first.clone(), r_missing_first.clone()];
    assert!(prepared.payments_for(&twice).is_none(), "a repeated id is not a missing list");
    twice.truncate(1);
    assert!(prepared.payments_for(&twice).is_some(), "the same id once is served");

    // (iii) a junk header: the gate refuses it before the pool is read or an item decoded
    let driver = LiveDriver::new(&block, &[], false);
    *driver.header_refusal.lock().unwrap() = Some("its proof of work fails".into());
    let service = live_service(Some(driver.clone() as Arc<dyn ChainModelDriver>), NET);
    let r = call(&service, 4, Vec::new()).await.unwrap();
    assert_eq!(r.outcome, PUSH_REFUSED, "{}", r.reason);
    assert_eq!(driver.pool_reads.load(Ordering::SeqCst), 0, "no pool read for a junk header");

    // a block this node already holds as its tip is known, with no pool read
    let driver = LiveDriver::new(&block, &[], true);
    *driver.tip.lock().unwrap() = DrivenTip { height: block.header.height, hash: block.hash_for_network(NET) };
    let service = live_service(Some(driver.clone() as Arc<dyn ChainModelDriver>), NET);
    let r = call(&service, 5, Vec::new()).await.unwrap();
    assert_eq!(r.outcome, PUSH_ALREADY_KNOWN);
    assert_eq!(driver.pool_reads.load(Ordering::SeqCst), 0);
}

/// Story 20.12a: a compact push (method 9) that adds a block gives its range's charge back, so a budget of one serves a second call.
#[tokio::test(flavor = "multi_thread")]
async fn story_20_12a_a_compact_push_that_adds_a_block_costs_its_range_nothing() {
    let block = block_of(vec![one(1)], Vec::new());
    let prepared = PreparedPush::new(&block.to_bytes().unwrap(), NET, 7).unwrap();
    let driver = LiveDriver::new(&block, &[one(1)], false);
    let service = live_service(Some(driver.clone() as Arc<dyn ChainModelDriver>), NET)
        .with_free_push_window(crate::base_node::sync::agc_sync::FREE_PUSH_WINDOW, 1);
    let origin = tari_comms::protocol::rpc::SessionOrigin {
        dialled: false,
        range: Some(tari_comms::connection_manager::PoolAddressGroup::Ip(std::net::IpAddr::from([203, 1, 0, 0]))),
    };
    let request = || AgcPushCompactRequest { announcement: prepared.announcement().to_vec(), payments: Vec::new() };
    let first = service.push_compact_block_from(vec![1; 32], origin, request()).await.unwrap().into_message();
    assert_eq!(first.outcome, PUSH_ADDED, "{}", first.reason);
    // the node is put back on the block's parent, so the same push adds it again
    *driver.tip.lock().unwrap() = DrivenTip { height: block.header.height - 1, hash: block.header.prev_hash };
    let second = service.push_compact_block_from(vec![1; 32], origin, request()).await.unwrap().into_message();
    assert_eq!(second.outcome, PUSH_ADDED, "the range was not charged for the block it added: {}", second.reason);
}

/// **At most one rebuild in flight per peer.** A peer that already holds its push slot is told the block needs a sync, and no pool is read, no header is
/// checked and nothing is decoded for it.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_7_one_rebuild_per_peer() {
    let block = block_of(vec![one(1)], vec![]);
    let prepared = PreparedPush::new(&block.to_bytes().unwrap(), NET, 7).unwrap();
    let driver = LiveDriver::new(&block, &[], false);
    let service = live_service(Some(driver.clone() as Arc<dyn ChainModelDriver>), NET);
    let mock = RpcRequestMock::new(create_peer_manager());
    let held = service.push_slots().try_acquire(node(1).as_bytes()).expect("a slot for peer 1");
    let request = AgcPushCompactRequest { announcement: prepared.announcement().to_vec(), payments: Vec::new() };
    let r = service.push_agc_compact_block(mock.request_with_context(node(1), request.clone())).await.unwrap().into_message();
    assert_eq!(r.outcome, PUSH_NEEDS_SYNC, "peer 1 already has a rebuild in flight");
    assert_eq!((driver.pool_reads.load(Ordering::SeqCst), driver.header_checks.load(Ordering::SeqCst)), (0, 0), "no work was done for it");
    // another peer is unaffected
    let r = service.push_agc_compact_block(mock.request_with_context(node(2), request.clone())).await.unwrap().into_message();
    assert_ne!(r.outcome, PUSH_NEEDS_SYNC);
    drop(held);
    let r = service.push_agc_compact_block(mock.request_with_context(node(1), request)).await.unwrap().into_message();
    assert_ne!(r.outcome, PUSH_NEEDS_SYNC, "the slot frees when the first is done");
}

/// A service with no chain model answers method 9 `not_implemented`, as methods 1-8 do: the sender's cue to send the full block (method 8).
#[tokio::test]
async fn story_4_7_a_node_without_method_9_is_sent_the_full_block() {
    let service = AgcSyncRpcService::new(None).with_network(NET);
    let mock = RpcRequestMock::new(create_peer_manager());
    let e = service
        .push_agc_compact_block(mock.request_with_context(node(1), AgcPushCompactRequest { announcement: vec![1], payments: vec![] }))
        .await
        .unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotImplemented);
}

/// The announcement a peer sends is small beside the block: 8 B an id against a whole payment.
#[test]
fn story_4_7_the_announcement_is_about_a_fraction_of_the_block() {
    let block = block_of((1..=40).map(one).collect(), vec![]);
    let announce = AgcCompactBlock::from_block(&block, NET, 0).unwrap().to_bytes().unwrap();
    let full = block.to_bytes().unwrap();
    assert!(announce.len() * 10 < full.len(), "announcement {} B against block {} B", announce.len(), full.len());
    let ids_bytes = 40 * SHORT_ID_BYTES;
    assert!(announce.len() >= ids_bytes, "and it does carry the ids");
}

#[test]
fn story_4_7_the_nonce_is_this_nodes_choice_and_stable() {
    let hash = [3u8; 32];
    assert_eq!(nonce_seed(1, &hash), nonce_seed(1, &hash), "the same block is announced under the same nonce every time");
    assert_ne!(nonce_seed(1, &hash), nonce_seed(2, &hash), "another secret, another nonce");
    assert_ne!(nonce_seed(1, &hash), nonce_seed(1, &[4u8; 32]), "another block, another nonce");
}
