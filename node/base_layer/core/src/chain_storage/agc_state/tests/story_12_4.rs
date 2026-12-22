// Copyright 2026. The AggoraCoin Project
//
// Story 12.4 (D-213): **a fault has a consequence.** Named ban classes, relay slots per peer, and a banned sender refused everywhere.
// Names carry `ban_class`, `relay_slots` and `sender_banned` so the story's `cargo test` filters find them. The service and the host are
// the REAL ones, called in process; the connection-level ban is a recording sink (the comms ban itself is `agc_node`'s test).
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use tari_comms::{
    peer_manager::NodeId,
    protocol::rpc::{mock::RpcRequestMock, RpcStatusCode},
};

use super::*;
use crate::{
    agc_service::{
        item_relay::{KIND_AWARD, KIND_PAYMENT, OUTCOME_BANNED, OUTCOME_BUSY, OUTCOME_REFUSED, PUSH_REFUSED},
        FaultClass,
        PeerBanSink,
    },
    base_node::sync::agc_sync::{AgcSyncRpcService, AgcSyncService, MAX_CONCURRENT_RELAY_CALLS, MAX_RELAY_CALLS_PER_PEER},
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{ChainModelDriver, DrivenItemKind, PaymentSubmitError},
    },
    proto::base_node::{AgcPushBlockRequest, AgcRelayItemRequest, AgcSyncHeadersRequest},
    test_helpers::create_peer_manager,
};

#[derive(Default)]
struct Recorder(Mutex<Vec<(Vec<u8>, Duration, FaultClass)>>);

impl PeerBanSink for Recorder {
    fn ban(&self, node_id: &[u8], duration: Duration, class: FaultClass) {
        self.0.lock().unwrap().push((node_id.to_vec(), duration, class));
    }
}

fn id(b: u8) -> Vec<u8> {
    vec![b; NodeId::byte_size()]
}

fn host_in(dir: &std::path::Path) -> (Arc<ChainModelHost>, Arc<Recorder>) {
    let h = ChainModelHost::start(NET, rules(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    h.apply_genesis().unwrap();
    let rec = Arc::new(Recorder::default());
    h.ban_policy().expect("a host keeps a ban policy").set_sink(rec.clone());
    (Arc::new(h), rec)
}

fn service(h: &Arc<ChainModelHost>) -> AgcSyncRpcService {
    AgcSyncRpcService::new(Some(h.clone() as Arc<dyn ChainModelDriver>)).with_network(NET)
}

fn twin() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

async fn relay(svc: &AgcSyncRpcService, from: &[u8], kind: u32, wire: Vec<u8>) -> (u32, String) {
    let r = svc.relay_item(from.to_vec(), AgcRelayItemRequest { kind, wire }).await.unwrap().into_message();
    (r.outcome, r.reason)
}

// ---- the ban classes ----------------------------------------------------------------------------------------------------------

/// ⭐ AC: a pushed block whose proof of work fails bans its sender at the connection for `ban_period`; a block refused for its timestamp
/// bans nobody; a banned sender's next push is refused with no work; another peer is unaffected.
#[tokio::test]
async fn ban_class_a_push_whose_proof_of_work_fails_bans_its_sender_and_a_timestamp_refusal_never_does() {
    let dir = tempfile::tempdir().unwrap();
    let (h, rec) = host_in(dir.path());
    h.ban_policy().unwrap().set_periods(Duration::from_secs(7_200), Duration::from_secs(240));
    let svc = service(&h);
    let mut t = twin();
    let bad_pow = build(&mut t, Build { pow_for_other: true, ..Build::new(Vec::new(), 20) });
    let mut late = build(&mut t, Build::new(Vec::new(), 21));
    let tip_h = 1;
    late.header.timestamp = EpochTime::from(rules().consensus_constants(tip_h).ftl().as_u64() + 3_600);
    let (a, b) = (id(1), id(2));

    // b: refused for its timestamp: recorded as an ordinary refusal and NEVER banned, however often
    for _ in 0..5 {
        let r = svc.push_block(b.clone(), AgcPushBlockRequest { block: late.to_bytes().unwrap() }).await.unwrap().into_message();
        assert_eq!(r.outcome, PUSH_REFUSED);
    }
    let rb = svc.push_refusals().of(&b).expect("recorded");
    assert_eq!((rb.refused, rb.bad_proof_of_work), (5, 0));
    assert!(!h.ban_policy().unwrap().is_banned(&b), "a clock-dependent refusal is never a ban");
    assert!(rec.0.lock().unwrap().is_empty());

    // a: a proof of work that fails is the ban class
    let r = svc.push_block(a.clone(), AgcPushBlockRequest { block: bad_pow.to_bytes().unwrap() }).await.unwrap().into_message();
    assert_eq!(r.outcome, PUSH_REFUSED);
    let ra = svc.push_refusals().of(&a).expect("recorded");
    assert_eq!((ra.refused, ra.bad_proof_of_work), (0, 1), "the record tells a proof-of-work refusal from another refusal");
    assert!(h.ban_policy().unwrap().is_banned(&a));
    assert_eq!(rec.0.lock().unwrap().as_slice(), &[(a.clone(), Duration::from_secs(7_200), FaultClass::BadProofOfWork)]);

    // and a's next push is refused before any work, while b still is judged on its own push
    let e = svc.push_block(a.clone(), AgcPushBlockRequest { block: bad_pow.to_bytes().unwrap() }).await.unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::Forbidden);
    assert_eq!(svc.push_refusals().of(&a).unwrap().bad_proof_of_work, 1, "a banned push costs nothing and records nothing");
    assert!(svc.push_block(b.clone(), AgcPushBlockRequest { block: late.to_bytes().unwrap() }).await.is_ok());
}

/// A seed the node would not build a VM for is the never-ban class by name (an honest seed rotation can cause it); the classifier says so.
#[test]
fn ban_class_the_push_classifier_names_proof_of_work_and_never_a_clock_or_a_seed() {
    use crate::chain_storage::chain_model_driver::DriverError;
    let pow = DriverError::Model(Box::new(AgcStateError::Header(ValidationError::BlockHeaderError(
        tari_node_components::blocks::BlockHeaderValidationError::ProofOfWorkError(
            tari_transaction_components::tari_proof_of_work::PowError::InvalidProofOfWork,
        ),
    ))));
    assert_eq!(FaultClass::of_push_refusal(&pow), Some(FaultClass::BadProofOfWork));
    let ftl = DriverError::Model(Box::new(AgcStateError::Header(ValidationError::BlockHeaderError(
        tari_node_components::blocks::BlockHeaderValidationError::InvalidTimestampFutureTimeLimit,
    ))));
    assert_eq!(FaultClass::of_push_refusal(&ftl), Some(FaultClass::ClockDependent));
    let seed = DriverError::Model(Box::new(AgcStateError::SeedNotAdmitted { reason: "x" }));
    assert_eq!(FaultClass::of_push_refusal(&seed), Some(FaultClass::SeedNotAdmitted));
    for e in [&pow, &ftl, &seed] {
        let banned = FaultClass::of_push_refusal(e).and_then(FaultClass::term).is_some();
        assert_eq!(banned, std::ptr::eq(e, &pow));
    }
    // Story 12.4 review: only variants that PROVE an invalid Monero proof ban; a local RandomX/hashing failure never does.
    use crate::proof_of_work::monero_rx::MergeMineError;
    let mm = |m: MergeMineError| DriverError::Model(Box::new(AgcStateError::Header(ValidationError::MergeMineError(m))));
    assert_eq!(FaultClass::of_push_refusal(&mm(MergeMineError::InvalidMerkleRoot)), Some(FaultClass::BadProofOfWork));
    assert_eq!(FaultClass::of_push_refusal(&mm(MergeMineError::ValidationError("x".into()))), Some(FaultClass::BadProofOfWork));
    for local in [
        MergeMineError::HashingError("vm".into()),
        MergeMineError::SerializeError("x".into()),
        MergeMineError::ZeroAuxChains,
    ] {
        assert_eq!(FaultClass::of_push_refusal(&mm(local)), None, "a local failure is never a ban");
    }
    let other = DriverError::Model(Box::new(AgcStateError::WrongHeight { tip: 1, got: 5 }));
    assert_eq!(FaultClass::of_push_refusal(&other), None, "an unnamed refusal is no ban");
}

/// ⭐ AC: the junk defence's drop reaches the connection (DW-387). Payments that pass every cheap check and fail the proof, from one
/// node id, end in a ban recorded at the sink as `JunkDrop`; the same flood from a wallet's ADDRESS key bans no node.
#[test]
fn ban_class_the_drop_verdict_of_the_proof_budget_reaches_the_connection_for_a_node_and_never_for_a_wallet_address() {
    use crate::blocks::genesis_block::get_agc_genesis_block;
    let dir = tempfile::tempdir().unwrap();
    let (h, rec) = host_in(dir.path());
    let root = get_agc_genesis_block(NET).header.note_root;
    // Story 12.13: volume alone no longer scores, so the flood is MALFORMED payments (a fee under the floor, scored 5 each).
    let wire = |n: u64| PaymentTransaction { fee: 1, ..payment(n, root) }.to_wire_bytes().expect("wire");
    let flood = |sender: Vec<u8>, base: u64| {
        for n in 0..128 {
            if matches!(h.submit_payment(wire(base + n), sender.clone()), Err(PaymentSubmitError::Banned(_))) {
                return true;
            }
        }
        false
    };
    // a wallet over gRPC: keyed by its IPv4 octets. It is banned by the defence's own list, and by nobody else.
    assert!(flood(vec![127, 0, 0, 1], 0), "the defence's own list bans the wallet's key");
    assert!(rec.0.lock().unwrap().is_empty(), "a made-up NodeId is never banned for an address");
    // a peer: keyed by its node id. The defence's drop is now a ban at the connection.
    let peer = id(9);
    assert!(flood(peer.clone(), 1_000));
    let got = rec.0.lock().unwrap();
    assert_eq!(got.len(), 1, "one ban, however many payments follow it");
    assert_eq!((got[0].0.as_slice(), got[0].2), (peer.as_slice(), FaultClass::JunkDrop));
    assert!(h.ban_policy().unwrap().is_banned(&peer));
}

/// Items that do not decode are scored with the junk defence's own constants, and past the score they ban; a stale-but-honest refusal or a
/// spent budget does not count.
#[test]
fn ban_class_malformed_items_ban_a_sender_only_past_the_score() {
    // every item kind that decodes its own wire scores the sender; none escapes
    for (n, kind) in [DrivenItemKind::Award, DrivenItemKind::StageAction, DrivenItemKind::Cancel, DrivenItemKind::Foundation]
        .into_iter()
        .enumerate()
    {
        let dir = tempfile::tempdir().unwrap();
        let (h, rec) = host_in(dir.path());
        let peer = id(5 + n as u8);
        let mut banned_at = None;
        for i in 0..200usize {
            let r = h.submit_item(kind, vec![0xAB; 10], peer.clone());
            assert!(matches!(r, Err(PaymentSubmitError::Refused(_))), "{kind:?} {i}: {r:?}");
            if h.ban_policy().unwrap().is_banned(&peer) {
                banned_at = Some(i);
                break;
            }
        }
        let at = banned_at.unwrap_or_else(|| panic!("{kind:?}: a sender of undecodable items is banned in the end"));
        assert!(at >= 5, "{kind:?}: a few bad items are not a ban (banned at item {at})");
        assert_eq!(rec.0.lock().unwrap().as_slice()[0].2, FaultClass::MalformedItems);
    }
}

// ---- relay slots --------------------------------------------------------------------------------------------------------------

/// ⭐ AC (DW-385): one peer holding relay slots does not stop other peers' relays; the node-wide ceiling refuses everyone `busy` (not a
/// verdict), and a slot is free again when its call ends. The exhaustion path is tested.
#[tokio::test]
async fn relay_slots_one_peer_holding_its_share_leaves_the_others_admitted_and_the_ceiling_answers_busy() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _rec) = host_in(dir.path());
    let svc = service(&h);
    let slots = svc.relay_slots();
    let (a, b, c, d) = (id(1), id(2), id(3), id(4));
    let _a: Vec<_> = (0..MAX_RELAY_CALLS_PER_PEER).map(|_| slots.try_acquire(&a).expect("a's share")).collect();
    // a is at its share: its next relay is busy; b's is judged (a junk payment is `refused`, which is admitted-and-judged, not busy)
    assert_eq!(relay(&svc, &a, KIND_PAYMENT, vec![1, 2, 3]).await.0, OUTCOME_BUSY);
    assert_eq!(relay(&svc, &b, KIND_PAYMENT, vec![1, 2, 3]).await.0, OUTCOME_REFUSED, "another peer is admitted");
    assert_eq!(slots.held(), MAX_RELAY_CALLS_PER_PEER, "b's slot came back when its call ended");
    // the node-wide ceiling: fill it, and a peer with nothing held is told busy too
    let _fill: Vec<_> = (0..MAX_CONCURRENT_RELAY_CALLS - MAX_RELAY_CALLS_PER_PEER).map(|i| slots.try_acquire(&id(10 + i as u8)).expect("fill")).collect();
    assert_eq!(relay(&svc, &c, KIND_PAYMENT, vec![1, 2, 3]).await.0, OUTCOME_BUSY);
    assert_eq!(relay(&svc, &d, KIND_AWARD, vec![1, 2, 3]).await.0, OUTCOME_BUSY);
    drop(_fill);
    assert_eq!(relay(&svc, &c, KIND_PAYMENT, vec![1, 2, 3]).await.0, OUTCOME_REFUSED, "a freed slot admits again");
}

// ---- SenderBanned acts --------------------------------------------------------------------------------------------------------

/// ⭐ `SenderBanned` acts (O7): a banned sender is refused with NO work on every door: a relayed item of any kind, a pushed block, and a
/// sync stream, not only payments; and the ban ends.
#[tokio::test]
async fn sender_banned_is_refused_at_the_relay_the_push_and_the_stream_and_the_ban_ends() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _rec) = host_in(dir.path());
    let svc = service(&h);
    let policy = h.ban_policy().unwrap();
    let peer = id(7);
    let t0 = std::time::Instant::now();
    assert!(policy.report_at(&peer, FaultClass::ClaimNotMet, t0));
    let mut t = twin();
    let block = build(&mut t, Build::new(Vec::new(), 30)).to_bytes().unwrap();

    for kind in 1..=5u32 {
        assert_eq!(relay(&svc, &peer, kind, vec![1, 2, 3]).await.0, OUTCOME_BANNED, "kind {kind}");
    }
    let e = svc.push_block(peer.clone(), AgcPushBlockRequest { block: block.clone() }).await.unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::Forbidden);
    let node = NodeId::try_from(peer.as_slice()).unwrap();
    let m = RpcRequestMock::new(create_peer_manager());
    let e = svc
        .sync_agc_headers(m.request_with_context(node, AgcSyncHeadersRequest { start_height: 1, count: 1 }))
        .await
        .err()
        .expect("a banned peer opens no stream");
    assert_eq!(e.as_status_code(), RpcStatusCode::Forbidden);
    assert_eq!(svc.stream_sessions().len(), 0);

    // other peers are admitted throughout, and the ban ends with its period
    assert_eq!(relay(&svc, &id(8), KIND_PAYMENT, vec![1, 2, 3]).await.0, OUTCOME_REFUSED);
    assert!(!policy.is_banned_at(&peer, t0 + policy.period(crate::agc_service::BanTerm::Long)));
}

/// Budget, stale and rule refusals of items that DECODE are not malformed items: a run of them from one node id never bans.
#[test]
fn ban_class_budget_and_rule_refusals_of_wellformed_items_never_ban() {
    let dir = tempfile::tempdir().unwrap();
    let (h, rec) = host_in(dir.path());
    let peer = id(6);
    let mut fp = crate::chain_storage::foundation::FoundationPayment {
        seq: 0,
        amount: phase1_math::COIN as u64,
        pk: small(5),
        tag_field: tag(5),
        purpose: b"Lagos translation of the wallet guide".to_vec(),
        fee: 0,
        expiry_height: 10_000,
        signatures: vec![(0, [7; phase1_math::HYBRID_SIGNATURE_BYTES])],
    };
    fp.fee = u64::try_from(fp.fee_floor()).unwrap();
    let mut wire = Vec::new();
    crate::blocks::agc_block::WireItem::write_wire(&fp, &mut wire);
    let (mut refused, mut busy) = (0, 0);
    for _ in 0..200 {
        match h.submit_item(DrivenItemKind::Foundation, wire.clone(), peer.clone()) {
            Err(PaymentSubmitError::Refused(_)) => refused += 1,
            Err(PaymentSubmitError::Busy(_)) => busy += 1,
            other => panic!("{other:?}"),
        }
    }
    assert!(refused > 0 && busy > 0, "both a rule's refusal and a spent budget happened ({refused}, {busy})");
    assert!(!h.ban_policy().unwrap().is_banned(&peer), "well-formed items are never scored as malformed");
    assert!(rec.0.lock().unwrap().is_empty());
}
