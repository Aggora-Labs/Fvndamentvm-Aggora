// Copyright 2026. The AggoraCoin Project
//
// Story 9.9 (D-136, D-138): relay of admitted payments and Mechanism 3 items between peers, **method 7 of `t/agcsync/1`**, on the REAL
// `AgcSyncRpcService` called in process through the generated trait (as Story 4.5's tests do). The ten-node walk is
// `testnet/scripts/agc_live.py relay`.
//   cd node && cargo test --release -p tari_core --lib story_9_9 -- --test-threads=1
use std::sync::{Arc, Mutex};

use tari_comms::protocol::rpc::{mock::RpcRequestMock, RpcStatusCode};

use crate::{
    agc_service::{
        item_relay::{
            KIND_AWARD,
            KIND_CANCEL,
            KIND_FOUNDATION,
            KIND_PAYMENT,
            KIND_STAGE_ACTION,
            KIND_TERM_CHUNK,
            KIND_TERM_SEAL,
            KIND_TWO_INPUT_PAYMENT,
            MAX_PAYMENT_WIRE_BYTES,
            OUTCOME_ACCEPTED,
            OUTCOME_BANNED,
            OUTCOME_BUSY,
            OUTCOME_REFUSED,
        },
        item_lane::{MAX_FOUNDATION_WIRE_BYTES, MAX_ITEM_WIRE_BYTES},
    },
    base_node::sync::agc_sync::{AgcSyncRpcService, AgcSyncService},
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{
            ChainModelDriver,
            DrivenBlock,
            DrivenForkChoice,
            DrivenItemKind,
            DrivenReorg,
            DrivenTemplate,
            DrivenTip,
            DriverError,
            DriverHealth,
            PaymentSubmitError,
        },
    },
    proto::base_node::AgcRelayItemRequest,
    test_helpers::create_peer_manager,
};

type Seen = Mutex<Vec<(String, Vec<u8>, Vec<u8>)>>;

/// A driver that records what it is asked to admit and answers with a scripted result.
struct Scripted {
    seen: Seen,
    answer: Mutex<Option<PaymentSubmitError>>,
}

impl Scripted {
    fn new(answer: Option<PaymentSubmitError>) -> Arc<Self> {
        Arc::new(Scripted { seen: Mutex::new(Vec::new()), answer: Mutex::new(answer) })
    }

    fn reply(&self, what: &str, wire: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        self.seen.lock().unwrap().push((what.to_string(), wire, sender));
        match self.answer.lock().unwrap().take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

fn nothing<T>() -> Result<T, DriverError> {
    Err(DriverError::Unavailable("scripted".into()))
}

impl ChainModelDriver for Scripted {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        nothing()
    }

    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        nothing()
    }

    fn apply_block_bytes(&self, _b: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        nothing()
    }

    fn choose_fork_bytes(&self, _f: u64, _b: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        nothing()
    }

    fn reorg_or_restore_bytes(&self, _f: u64, _n: Vec<Vec<u8>>, _o: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        nothing()
    }

    fn build_template(&self, _c: Vec<u8>, _h: usize) -> Result<DrivenTemplate, DriverError> {
        nothing()
    }

    fn health(&self) -> Result<DriverHealth, DriverError> {
        nothing()
    }

    fn submit_payment(&self, wire: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        self.reply("payment", wire, sender)
    }

    fn submit_two_input_payment(&self, wire: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        self.reply("two-input payment", wire, sender)
    }

    fn submit_item(&self, kind: DrivenItemKind, wire: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
        self.reply(
            match kind {
                DrivenItemKind::Award => "award",
                DrivenItemKind::StageAction => "stage",
                DrivenItemKind::Cancel => "cancel",
                DrivenItemKind::Foundation => "foundation",
                DrivenItemKind::TermSeal => "term seal",
                DrivenItemKind::TermChunk => "term chunk",
                DrivenItemKind::TermRekey => "term rekey",
            },
            wire,
            sender,
        )
    }
}

fn mock() -> RpcRequestMock {
    RpcRequestMock::new(create_peer_manager())
}

async fn relay(svc: &AgcSyncRpcService, m: &RpcRequestMock, kind: u32, wire: Vec<u8>) -> Result<(u32, String), tari_comms::protocol::rpc::RpcStatus> {
    let r = svc.submit_agc_item(m.request_with_context(Default::default(), AgcRelayItemRequest { kind, wire })).await?;
    let r = r.into_message();
    Ok((r.outcome, r.reason))
}

/// Each kind goes to ITS driver call, with the caller's node id as the sender (the junk budget is kept against it, not against a field
/// of the message), and the bytes are the ones sent.
#[tokio::test]
async fn each_kind_reaches_the_driver_call_a_submit_uses_with_the_callers_node_id_as_sender() {
    let d = Scripted::new(None);
    let svc = AgcSyncRpcService::new(Some(d.clone()));
    let m = mock();
    for (kind, name) in [(KIND_PAYMENT, "payment"), (KIND_AWARD, "award"), (KIND_STAGE_ACTION, "stage"), (KIND_CANCEL, "cancel"), (KIND_FOUNDATION, "foundation"), (KIND_TERM_SEAL, "term seal"), (KIND_TERM_CHUNK, "term chunk"), (KIND_TWO_INPUT_PAYMENT, "two-input payment")] {
        let (o, why) = relay(&svc, &m, kind, vec![kind as u8; 9]).await.unwrap();
        assert_eq!((o, why.as_str()), (OUTCOME_ACCEPTED, ""), "{name}");
    }
    let seen = d.seen.lock().unwrap();
    assert_eq!(seen.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["payment", "award", "stage", "cancel", "foundation", "term seal", "term chunk", "two-input payment"]);
    let who = tari_utilities::ByteArray::as_bytes(m.request_with_context(Default::default(), ()).context().peer_node_id()).to_vec();
    assert!(seen.iter().all(|s| s.2 == who), "the sender is the caller's node id");
    assert!(seen.iter().enumerate().all(|(i, s)| s.1 == vec![(i as u8) + 1; 9]));
}

/// A bad kind, an empty wire and an oversize wire are a bad request BEFORE anything is verified: the driver is never asked.
#[tokio::test]
async fn a_bad_kind_an_empty_wire_or_an_oversize_wire_is_a_bad_request_before_the_driver_is_asked() {
    let d = Scripted::new(None);
    let svc = AgcSyncRpcService::new(Some(d.clone()));
    let m = mock();
    for (kind, wire) in [
        (0, vec![1]),
        (10, vec![1]), // kind 5 is the Foundation's payment since Story 8.7d (D-206), kinds 6 and 7 the term decision's seal and chunk since Story 10.2, kind 8 the two-input payment since Story 14.8a, kind 9 the city re-key since Story 16.24
        (u32::MAX, vec![1]),
        (KIND_PAYMENT, vec![]),
        (KIND_AWARD, vec![]),
        (KIND_PAYMENT, vec![0; MAX_PAYMENT_WIRE_BYTES + 1]),
        (KIND_AWARD, vec![0; MAX_ITEM_WIRE_BYTES + 1]),
        (KIND_STAGE_ACTION, vec![0; MAX_ITEM_WIRE_BYTES + 1]),
        (KIND_CANCEL, vec![0; MAX_ITEM_WIRE_BYTES + 1]),
        (KIND_FOUNDATION, vec![]),
        (KIND_FOUNDATION, vec![0; MAX_FOUNDATION_WIRE_BYTES + 1]),
        (KIND_TERM_SEAL, vec![]),
        (KIND_TERM_SEAL, vec![0; phase1_math::TERM_SEAL_MAX_BYTES + 1]),
        (KIND_TERM_CHUNK, vec![]),
        (KIND_TERM_CHUNK, vec![0; phase1_math::TERM_CHUNK_MAX_BYTES + 1]),
        (KIND_TWO_INPUT_PAYMENT, vec![]),
        (KIND_TWO_INPUT_PAYMENT, vec![0; crate::validation::payment::PAIR_TWO_INPUT_FIRST_WIRE_LEN + 1]), // one past the largest two-input payment (1,593 B, Story 24.7a); it was 823
    ] {
        let e = relay(&svc, &m, kind, wire.clone()).await.unwrap_err();
        assert_eq!(e.as_status_code(), RpcStatusCode::BadRequest, "kind {kind}, {} bytes", wire.len());
    }
    assert!(d.seen.lock().unwrap().is_empty(), "nothing was offered to the model");
    // The bounds themselves are allowed.
    assert!(relay(&svc, &m, KIND_PAYMENT, vec![0; MAX_PAYMENT_WIRE_BYTES]).await.is_ok());
    assert!(relay(&svc, &m, KIND_AWARD, vec![0; MAX_ITEM_WIRE_BYTES]).await.is_ok());
    // Story 8.7d: kind 5 has its own bound (a purpose and a signer set), and reaches the driver as the Foundation's kind.
    assert!(relay(&svc, &m, KIND_FOUNDATION, vec![0; MAX_FOUNDATION_WIRE_BYTES]).await.is_ok());
    // Story 10.2: kinds 6 and 7 have their own bounds (a seal 8 KB, a chunk 4 KB), and reach the driver as the term decision's kinds.
    assert!(relay(&svc, &m, KIND_TERM_SEAL, vec![0; phase1_math::TERM_SEAL_MAX_BYTES]).await.is_ok());
    assert!(relay(&svc, &m, KIND_TERM_CHUNK, vec![0; phase1_math::TERM_CHUNK_MAX_BYTES]).await.is_ok());
}

/// The model's four answers are the four outcomes, the verdict's reason verbatim; a node-side failure is the node's (no outcome, and the
/// model's own words stay in the log).
#[tokio::test]
async fn the_models_answers_are_the_envelopes_outcomes() {
    let m = mock();
    let cases: Vec<(Option<PaymentSubmitError>, u32, &str)> = vec![
        (None, OUTCOME_ACCEPTED, ""),
        // (a reason Story 22.17 does not fold: the three it does are `story_22_17_*` below)
        (Some(PaymentSubmitError::Refused("ProofVerificationFailed".into())), OUTCOME_REFUSED, "ProofVerificationFailed"),
        (Some(PaymentSubmitError::Busy("OverBudget: wait".into())), OUTCOME_BUSY, "OverBudget: wait"),
        (Some(PaymentSubmitError::Banned("SenderBanned".into())), OUTCOME_BANNED, "SenderBanned"),
    ];
    for kind in [KIND_PAYMENT, KIND_AWARD] {
        for (answer, outcome, reason) in &cases {
            let a = match answer {
                None => None,
                Some(PaymentSubmitError::Refused(r)) => Some(PaymentSubmitError::Refused(r.clone())),
                Some(PaymentSubmitError::Busy(r)) => Some(PaymentSubmitError::Busy(r.clone())),
                Some(PaymentSubmitError::Banned(r)) => Some(PaymentSubmitError::Banned(r.clone())),
                Some(PaymentSubmitError::Driver(_)) => unreachable!(),
            };
            let svc = AgcSyncRpcService::new(Some(Scripted::new(a)));
            assert_eq!(relay(&svc, &m, kind, vec![1, 2, 3]).await.unwrap(), (*outcome, reason.to_string()), "kind {kind}");
        }
    }
    let svc = AgcSyncRpcService::new(Some(Scripted::new(Some(PaymentSubmitError::Driver(DriverError::Unavailable("secret detail".into()))))));
    let e = relay(&svc, &m, KIND_PAYMENT, vec![1]).await.unwrap_err();
    assert!(!e.to_string().contains("secret detail"), "{e}");
}

/// A node that does not run the chain model answers `not_implemented`, as every other method does.
#[tokio::test]
async fn a_service_without_a_chain_model_answers_not_implemented() {
    let svc = AgcSyncRpcService::new(None);
    let e = relay(&svc, &mock(), KIND_PAYMENT, vec![1]).await.unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotImplemented);
}

/// ⭐ **Never relay what the node refused.** The REAL host: junk offered as a payment and as each kind of item (from the gRPC route's
/// side and from a peer's, which are the same two calls) is refused, and the host's relay queue stays EMPTY. The positive half (an
/// admitted item reaches the queue, and a known one does not again) is shown on ten nodes, because the host's key set and validator are
/// the real ones and only a live network can admit a real proof or a signed award.
#[test]
fn the_host_publishes_nothing_it_refused() {
    use crate::consensus::BaseNodeConsensusManager;
    use tari_transaction_components::consensus::ConsensusConstantsBuilder;
    use tari_common::configuration::Network;
    use tari_storage::lmdb_store::LMDBConfig;
    let dir = tempfile::tempdir().unwrap();
    let rules = BaseNodeConsensusManager::builder(Network::LocalNet)
        .add_consensus_constants(ConsensusConstantsBuilder::new(Network::LocalNet).build())
        .build()
        .expect("rules");
    let host = ChainModelHost::start(Network::LocalNet, rules, dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    host.apply_genesis().expect("genesis");
    let queue = host.relay_queue().expect("a host has a relay queue");
    assert!(queue.is_empty());
    assert!(host.submit_payment(vec![7; 100], b"peer".to_vec()).is_err());
    assert!(host.submit_payment(vec![7; 100], b"grpc".to_vec()).is_err());
    for kind in [DrivenItemKind::Award, DrivenItemKind::StageAction, DrivenItemKind::Cancel] {
        assert!(host.submit_item(kind, vec![1, 2, 3], b"peer".to_vec()).is_err());
    }
    assert!(queue.is_empty(), "a refused payment or item is never published");
}

/// ⭐ **Story 14.8a (D-813 item 4): kind 8 carries ONLY a two-input payment (793 B, or 1,593 B with the trailer), and no kind is ever reinterpreted by its length.** At the relay:
/// kind 8 above 1,593 B is a bad request before the model is asked, and kind 10 is not a kind (9 is the city re-key since Story 16.24). In the model: a kind-8 item of 751 B (a one-input
/// payment's length) and a kind-1 item of 793 B (a two-input payment's) are each refused by their OWN shape's codec, by length, never decoded as the
/// other; nobody is banned and nothing is published.
#[test]
fn story_14_8a_kind_8_carries_only_822_bytes() {
    use tari_storage::lmdb_store::LMDBConfig;
    use crate::validation::payment::{PAIR_TWO_INPUT_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN};
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let d = Scripted::new(None);
        let svc = AgcSyncRpcService::new(Some(d.clone()));
        let m = mock();
        for (kind, wire) in [(KIND_TWO_INPUT_PAYMENT, vec![0; PAIR_TWO_INPUT_FIRST_WIRE_LEN + 1]), (10, vec![0; PAIR_TWO_INPUT_WIRE_LEN]), (10, vec![0; PAIR_WIRE_LEN])] {
            let e = relay(&svc, &m, kind, wire).await.unwrap_err();
            assert_eq!(e.as_status_code(), RpcStatusCode::BadRequest, "kind {kind}");
        }
        assert!(d.seen.lock().unwrap().is_empty());
        // Exactly the largest two-input length of kind 8 reaches the two-input verb, and nothing else does.
        relay(&svc, &m, KIND_TWO_INPUT_PAYMENT, vec![0; PAIR_TWO_INPUT_FIRST_WIRE_LEN]).await.unwrap();
        assert_eq!(d.seen.lock().unwrap()[0].0, "two-input payment");
    });
    // The model: each verb decodes ONLY its own shape.
    let dir = tempfile::tempdir().unwrap();
    let net = tari_common::configuration::Network::LocalNet;
    let rules = crate::consensus::BaseNodeConsensusManager::builder(net)
        .add_consensus_constants(tari_transaction_components::consensus::ConsensusConstantsBuilder::new(net).build())
        .build()
        .expect("rules");
    let host = ChainModelHost::start(net, rules, dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())
        .expect("start");
    host.apply_genesis().expect("genesis");
    let queue = host.relay_queue().expect("queue");
    let bans = host.ban_policy().expect("bans");
    let sender = b"peer-14-8a".to_vec();
    match host.submit_two_input_payment(vec![1; PAIR_WIRE_LEN], sender.clone()) {
        Err(PaymentSubmitError::Refused(why)) => {
            assert!(why.contains(&PAIR_TWO_INPUT_FIRST_WIRE_LEN.to_string()) && why.contains(&PAIR_WIRE_LEN.to_string()), "{why}")
        },
        other => panic!("a one-input-length kind-8 item must be refused by the two-input codec, got {other:?}"),
    }
    match host.submit_payment(vec![1; PAIR_TWO_INPUT_WIRE_LEN], sender.clone()) {
        Err(PaymentSubmitError::Refused(why)) => {
            assert!(why.contains(&PAIR_WIRE_LEN.to_string()) || why.contains(&crate::validation::payment::PAIR_FIRST_WIRE_LEN.to_string()), "{why}");
            assert!(why.contains(&PAIR_TWO_INPUT_WIRE_LEN.to_string()), "{why}")
        },
        other => panic!("a two-input-length kind-1 item must be refused by the one-input codec, got {other:?}"),
    }
    assert!(queue.is_empty(), "nothing published");
    assert!(!bans.is_banned(&sender));
}

/// ⭐ **Story 22.17 (D-836): a peer cannot tell from a refusal's reason whether this node holds its payment, knows its coin is spent, or holds a conflicting
/// one.** The refusals are the ones a real pool gives (`payment_submit_error`, the host's own mapping) and the held-beside sentence of Story 16.22; each
/// reaches a peer, for either payment shape, as the one class. Another reason, and an item that is not a payment, are unchanged.
#[tokio::test]
async fn story_22_17_a_peers_held_spent_and_conflicting_payments_get_one_class() {
    use super::{build, extend, root_now, payment, started, Build, ModelCheck};
    use crate::{
        agc_service::AgcMempool,
        base_node::sync::agc_sync::PEER_REFUSAL_NOT_TAKEN,
        chain_storage::agc_selector::{payment_submit_error, HELD_BESIDE_REASON},
        validation::payment::PaymentTransaction,
    };
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let mut pool = AgcMempool::new(ModelCheck::default());
    let held = payment(1, root_now(&s));
    pool.submit(held.clone(), &s).expect("admitted");
    let mut refused = |tx: PaymentTransaction, s: &_| match payment_submit_error(pool.submit(tx, s).expect_err("refused")) {
        PaymentSubmitError::Refused(reason) => reason,
        other => panic!("{other:?}"),
    };
    let same = refused(held.clone(), &s);
    let conflicting = refused(PaymentTransaction { fee: held.fee + 1, ..held.clone() }, &s);
    let same_output = refused(PaymentTransaction { out0: held.out0, ..payment(2, root_now(&s)) }, &s);
    let mined = payment(3, root_now(&s));
    let block = build(&mut s, Build::new(vec![mined.clone()], 300));
    s.apply_block(&block).expect("applies");
    let spent = refused(mined, &s);
    assert_eq!(
        [same.as_str(), conflicting.as_str(), same_output.as_str(), spent.as_str()],
        ["NullifierConflict", "NullifierConflict", "OutputCommitmentConflict", "NullifierAlreadySpent"],
        "the model's own reasons"
    );
    let held_beside = HELD_BESIDE_REASON.to_string();

    let m = mock();
    let answer = |kind: u32, reason: String| {
        let svc = AgcSyncRpcService::new(Some(Scripted::new(Some(PaymentSubmitError::Refused(reason)))));
        let m = &m;
        async move { relay(&svc, m, kind, vec![1, 2, 3]).await.unwrap() }
    };
    for kind in [KIND_PAYMENT, KIND_TWO_INPUT_PAYMENT] {
        for reason in [&same, &conflicting, &same_output, &spent, &held_beside] {
            assert_eq!(answer(kind, reason.clone()).await, (OUTCOME_REFUSED, PEER_REFUSAL_NOT_TAKEN.to_string()), "kind {kind}: {reason}");
        }
        assert_eq!(answer(kind, "RootNotInWindow".into()).await, (OUTCOME_REFUSED, "RootNotInWindow".to_string()), "another reason is unchanged");
    }
    assert_eq!(answer(KIND_AWARD, "ItemPending".into()).await, (OUTCOME_REFUSED, "ItemPending".to_string()), "an item is not a payment");
}
