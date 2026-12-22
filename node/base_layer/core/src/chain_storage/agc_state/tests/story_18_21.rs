// Copyright 2026. The AggoraCoin Project
//
// Story 18.21, Part B, criterion 6 (closes DW-856's four paths; DW-835 and DW-838 by pointer to `story_14_9.rs`) `[CANDIDATE]`: REAL proofs on the paths of
// the node that Story 14.9's test does not take. The payments are the committed real payments of Story 14.9 (`tests/data/story_14_9/`, made by the wallet through
// the pinned prover for block 11 over the fixture's ten LocalNet blocks); the state is `AgcChainState::open` / `ChainModelHost::start`, whose validator is
// `PaymentValidator::new()` (the compiled-in keys, pinned by sha256). No root, note or nullifier is admitted by a seam: the blocks made the root. No stand-in.
//   (a) the relay: each payment offered by a peer as a relay item (`KIND_PAYMENT`, `KIND_TWO_INPUT_PAYMENT`) on the real `AgcSyncRpcService` over the real host;
//   (b) a peer's submission: the verification token charged and refunded for an admitted real payment, kept and scored for a refused one;
//   (c) a reorg that removes the payments' block: `on_reorg` puts them back and a template carries them again.
// The gRPC round trip of a block carrying both real payments is in `minotari_app_grpc` (`conversions/agc_block.rs`, `story_18_21_` beside `:287`).
// The fixture's own gate (sums, then the genesis id) is copied from `story_14_9.rs` (not shared: a copy, as the spec says), and runs first.
//   cd node && cargo test --release --no-default-features -p tari_core --lib -- --test-threads=1 story_18_21_
use sha2::{Digest, Sha256};
use tari_comms::{peer_manager::NodeId, protocol::rpc::mock::RpcRequestMock};
use tari_utilities::ByteArray;

use super::*;
use crate::{
    agc_service::{
        item_relay::{KIND_PAYMENT, KIND_TWO_INPUT_PAYMENT, OUTCOME_ACCEPTED, OUTCOME_REFUSED},
        mempool::{AgcMempool, AgcMempoolError},
        template::build_template,
        Origin,
    },
    base_node::sync::agc_sync::{AgcSyncRpcService, AgcSyncService},
    blocks::genesis_block::agc_genesis_id,
    chain_storage::{
        agc_selector::{payment_submit_error, ChainModelHost},
        chain_model_driver::{ChainModelDriver, DrivenPaymentState, DrivenPendingIs, PaymentSubmitError},
    },
    proto::base_node::AgcRelayItemRequest,
    test_helpers::create_peer_manager,
    validation::payment::{TwoInputPayment, WireError, PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN},
};

const REGENERATE: &str = "cd node && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release -p agc_node --no-default-features --lib write_the_story_14_9_fixture -- --ignored --nocapture --test-threads=1";

macro_rules! fixture_file {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/story_14_9/", $name)) as &'static [u8]
    };
}

const SUMS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/story_14_9/SHA256SUMS"));

struct Fixture {
    blocks: Vec<Vec<u8>>,
    one: Vec<u8>,
    two: Vec<u8>,
}

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The fixture's gate, FIRST: every file's sha256 against the committed sums, then the genesis id it was made under against this tree's (a copy of
/// `story_14_9.rs`'s `check_fixture`). A failure names the file or both ids and the one command that regenerates.
fn fixture() -> Fixture {
    let files: [(&str, &[u8]); 4] = [
        ("blocks.bin", fixture_file!("blocks.bin")),
        ("manifest.json", fixture_file!("manifest.json")),
        ("payment_one.bin", fixture_file!("payment_one.bin")),
        ("payment_two.bin", fixture_file!("payment_two.bin")),
    ];
    for (name, bytes) in files {
        let got = hex_of(&Sha256::digest(bytes));
        let want = SUMS.lines().find_map(|l| l.strip_suffix(&format!("  {name}"))).unwrap_or_else(|| panic!("SHA256SUMS commits no sha256 for {name}"));
        assert_eq!(got, want, "the fixture file {name} differs from SHA256SUMS: restore it, or regenerate with: {REGENERATE}");
    }
    let manifest: serde_json::Value = serde_json::from_slice(fixture_file!("manifest.json")).expect("the manifest");
    let made_under = manifest["genesis_id"].as_str().unwrap_or_default().to_string();
    let now = hex_of(&agc_genesis_id(NET));
    assert_eq!(made_under, now, "the fixture predates a genesis move: regenerate with: {REGENERATE}");
    let raw = fixture_file!("blocks.bin");
    let (mut blocks, mut at) = (Vec::new(), 0usize);
    while at < raw.len() {
        let len = u32::from_le_bytes(raw[at..at + 4].try_into().unwrap()) as usize;
        blocks.push(raw[at + 4..at + 4 + len].to_vec());
        at += 4 + len;
    }
    assert_eq!(blocks.len() as u64, manifest["blocks"].as_u64().unwrap());
    let f = Fixture { blocks, one: fixture_file!("payment_one.bin").to_vec(), two: fixture_file!("payment_two.bin").to_vec() };
    assert_eq!((f.one.len(), f.two.len()), (PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN), "both are first payments");
    f
}

/// `AgcChainState::open` (the real validator) at the fixture's tip, height 10.
fn state_at_tip(f: &Fixture) -> AgcChainState<PaymentValidator> {
    let mut s = AgcChainState::open(NET, rules(), Box::new(MemAtomicStore::new())).expect("open");
    s.apply_genesis().expect("genesis");
    for (i, b) in f.blocks.iter().enumerate() {
        s.apply_block_bytes(b).unwrap_or_else(|e| panic!("fixture block {} must apply: {e:?}", i + 1));
    }
    assert_eq!(s.tip_height().unwrap(), Some(10));
    s
}

fn cb() -> CoinbaseOutput {
    CoinbaseOutput::new(small(77), tag(77)).expect("canonical pk")
}

fn real_pool() -> AgcMempool<PaymentValidator> {
    AgcMempool::new(PaymentValidator::new().expect("the real verifier")).with_network(NET)
}

fn peer(n: u8) -> NodeId {
    NodeId::from_canonical_bytes(&[n; 13]).expect("a node id")
}

async fn relay(svc: &AgcSyncRpcService, m: &RpcRequestMock, from: &NodeId, kind: u32, wire: Vec<u8>) -> (u32, String) {
    let r = svc.submit_agc_item(m.request_with_context(from.clone(), AgcRelayItemRequest { kind, wire })).await.expect("an answer");
    let r = r.into_message();
    (r.outcome, r.reason)
}

/// ⭐ **C6 (a): the relay path.** The real host (`ChainModelHost::start`, LMDB in a temporary directory, the real validator) replays the fixture's ten blocks;
/// the real `AgcSyncRpcService` takes relay items from peers (each its own node id, so no score carries over):
/// - each payment under the OTHER shape's kind is refused by that shape's codec, by its length, and nothing is published;
/// - each payment with one proof bit changed is refused `ProofVerificationFailed` (the host's own mapping of the pool's refusal), and nothing is published;
/// - the honest one-input payment under `KIND_PAYMENT` and the two-input one under `KIND_TWO_INPUT_PAYMENT` are ACCEPTED: each is pending in the host's pool as
///   exactly the bytes sent (`pending_detail` says `This`), and the host's relay queue holds exactly those two items, under their kinds, from their senders, in order.
#[tokio::test]
async fn story_18_21_real_proofs_take_the_peer_and_relay_and_grpc_paths() {
    let f = fixture();
    let dir = tempfile::tempdir().unwrap();
    let host = std::sync::Arc::new(ChainModelHost::start(NET, rules(), dir.path(), LMDBConfig::default(), randomx()).expect("start the host"));
    host.apply_genesis().expect("genesis");
    for (i, b) in f.blocks.iter().enumerate() {
        host.apply_block_bytes(b.clone()).unwrap_or_else(|e| panic!("fixture block {} must apply on the host: {e:?}", i + 1));
    }
    let queue = host.relay_queue().expect("a host has a relay queue");
    let svc = AgcSyncRpcService::new(Some(host.clone() as std::sync::Arc<dyn ChainModelDriver>));
    let m = RpcRequestMock::new(create_peer_manager());

    // the wrong kind: the other shape's codec reads ITS flag offset and refuses the bytes by the flag or the length it implies
    let as_other = |wire: &[u8], flag_at: usize, short: usize, long: usize| -> String {
        match wire[flag_at] {
            0 => WireError::WrongLength { expected: short, found: wire.len() },
            1 => WireError::WrongLength { expected: long, found: wire.len() },
            flag => WireError::BadFlag { flag },
        }
        .to_string()
    };
    let (o, why) = relay(&svc, &m, &peer(1), KIND_TWO_INPUT_PAYMENT, f.one.clone()).await;
    let want = as_other(&f.one, 192, PAIR_TWO_INPUT_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN);
    assert_eq!((o, why.as_str()), (OUTCOME_REFUSED, want.as_str()), "a one-input payment under kind 8");
    let (o, why) = relay(&svc, &m, &peer(2), KIND_PAYMENT, f.two.clone()).await;
    let want = as_other(&f.two, 150, PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN);
    assert_eq!((o, why.as_str()), (OUTCOME_REFUSED, want.as_str()), "a two-input payment under kind 1");
    assert!(queue.is_empty(), "nothing refused is published");

    // one proof bit: refused by the verifier, named as the host names it, and nothing published
    let pvf = match payment_submit_error(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed)) {
        PaymentSubmitError::Refused(why) => why,
        other => panic!("the host maps a failed proof to a refusal, got {other:?}"),
    };
    for (n, kind, wire) in [(3u8, KIND_PAYMENT, &f.one), (4, KIND_TWO_INPUT_PAYMENT, &f.two)] {
        let mut bad = wire.clone();
        let at = bad.len() - 512 + 256 + 31; // a scalar's low byte: the proof stays canonical, so the verifier judges it
        bad[at] ^= 1;
        let (o, why) = relay(&svc, &m, &peer(n), kind, bad).await;
        assert_eq!((o, why.as_str()), (OUTCOME_REFUSED, pvf.as_str()), "kind {kind}: a changed proof bit");
    }
    assert!(queue.is_empty(), "a refused proof is never published");

    // the honest payments: accepted, pending as the bytes sent, published once each under their kinds
    let one = PaymentTransaction::from_wire_bytes(&f.one).unwrap();
    let two = TwoInputPayment::from_wire_bytes(&f.two).unwrap();
    let (o, why) = relay(&svc, &m, &peer(5), KIND_PAYMENT, f.one.clone()).await;
    assert_eq!((o, why.as_str()), (OUTCOME_ACCEPTED, ""), "the real one-input payment from a peer");
    let (o, why) = relay(&svc, &m, &peer(6), KIND_TWO_INPUT_PAYMENT, f.two.clone()).await;
    assert_eq!((o, why.as_str()), (OUTCOME_ACCEPTED, ""), "the real two-input payment from a peer");
    for (nf, wire) in [(one.nullifier, &f.one), (two.nf_a, &f.two), (two.nf_b, &f.two)] {
        assert_eq!(host.payment_status(nf).expect("status").state, DrivenPaymentState::Pending);
        assert_eq!(host.pending_detail(nf, wire.clone()).expect("detail").pending_is, DrivenPendingIs::This, "pooled as the bytes sent");
    }
    let mut published = Vec::new();
    while let Some(item) = queue.try_pop() {
        published.push((item.kind, item.wire, item.from_peer));
    }
    assert_eq!(
        published,
        vec![
            (KIND_PAYMENT, f.one.clone(), Some(peer(5).as_bytes().to_vec())),
            (KIND_TWO_INPUT_PAYMENT, f.two.clone(), Some(peer(6).as_bytes().to_vec())),
        ],
        "each admitted payment is published once, under its kind, from its sender"
    );
    println!("story_18_21 C6 relay: 2 shape exchanges and 2 changed proofs refused, 2 real payments accepted and published");
}

/// ⭐ **C6 (b) and (c): a peer's submission charges and refunds, and a reorg re-adds, with REAL proofs.** On `AgcChainState::open` at the fixture's tip:
/// - a two-input payment with one proof bit changed, from a peer: one verification spent, NOT refunded, counted as a failed proof, the sender scored
///   (`ProofVerificationFailed`, by name);
/// - the honest two-input payment from another peer, then the one-input one: each spends one verification and refunds it (the pool admitted it), no failed
///   proof, no score: what the stand-in tests say of the gate, now with the real verifier;
/// - the direct path agrees: a pool fed by `submit` (no gate) admits the same two;
/// - a template carries both, the block applies; a heavier branch from block 10 without them reorgs the node away; `on_reorg` puts BOTH back (`readded` 2, none
///   skipped, none stale) and a new template carries both again.
#[test]
fn story_18_21_real_proofs_take_the_peer_and_relay_and_grpc_paths_charge_refund_and_reorg() {
    let f = fixture();
    let mut s = state_at_tip(&f);
    let one = PaymentTransaction::from_wire_bytes(&f.one).unwrap();
    let two = TwoInputPayment::from_wire_bytes(&f.two).unwrap();

    // (b) the charge and the refund
    let mut pool = real_pool();
    let (bad_peer, good_peer, other_peer) = (vec![0xB1u8], vec![0xB2u8], vec![0xB3u8]);
    let mut bad = two.clone();
    bad.proof[256 + 31] ^= 1;
    let d0 = (pool.defence().verifications_spent, pool.defence().refunds, pool.defence().failed_proofs);
    let r = pool.submit_from(&Origin::Peer(bad_peer.clone()), bad, &s, 0);
    assert!(matches!(r.result, Err(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed))), "{:?}", r.result);
    let d1 = (pool.defence().verifications_spent, pool.defence().refunds, pool.defence().failed_proofs);
    assert_eq!(d1, (d0.0 + 1, d0.1, d0.2 + 1), "a failed real proof: charged, not refunded, counted");
    assert!(pool.defence().score_of(&bad_peer) > 0, "the sender of a failed proof is scored");
    let r = pool.submit_from(&Origin::Peer(good_peer.clone()), two.clone(), &s, 0);
    assert!(matches!(r.result, Ok(_)), "the real two-input payment from a peer: {:?}", r.result);
    let d2 = (pool.defence().verifications_spent, pool.defence().refunds, pool.defence().failed_proofs);
    assert_eq!(d2, (d1.0 + 1, d1.1 + 1, d1.2), "an admitted real payment: charged, then refunded");
    assert_eq!(pool.defence().score_of(&good_peer), 0);
    let r = pool.submit_from(&Origin::Peer(other_peer.clone()), one.clone(), &s, 0);
    assert!(matches!(r.result, Ok(_)), "the real one-input payment from a peer: {:?}", r.result);
    let d3 = (pool.defence().verifications_spent, pool.defence().refunds, pool.defence().failed_proofs);
    assert_eq!(d3, (d2.0 + 1, d2.1 + 1, d2.2));
    assert_eq!(pool.len(), 2);
    // the direct path (no gate) admits the same two
    let mut direct = real_pool();
    direct.submit(two.clone(), &s).expect("direct: the two-input payment");
    direct.submit(one.clone(), &s).expect("direct: the one-input payment");
    assert_eq!(direct.len(), pool.len());
    println!("story_18_21 C6 charge: verifications {} -> {}, refunds {} -> {}, failed proofs {} -> {}", d0.0, d3.0, d0.1, d3.1, d0.2, d3.2);

    // (c) mine, apply, reorg away, re-add
    let template = build_template(&pool, &mut s, &cb(), 1_000).expect("a template");
    assert_eq!((template.payments.len(), template.two_input_payments.len()), (1, 1));
    let b11 = build(&mut s, Build::new(template.payments.clone(), 30).with_two_input(template.two_input_payments.clone()));
    s.apply_block(&b11).expect("the block of the real payments applies");
    pool.on_block_applied(&s).expect("revalidated");
    assert!(pool.is_empty(), "mined payments leave the pool");
    let mut off = state_at_tip(&f);
    let branch_off = extend(&mut off, 2, 40);
    let choice = s.choose_fork(10, &branch_off).expect("the heavier branch is chosen");
    s.reorg(&branch_off, choice).expect("the node reorgs away from block 11");
    for nf in [one.nullifier, two.nf_a, two.nf_b] {
        assert!(!s.nullifiers().unwrap().contains(&nf).unwrap(), "unspent again");
    }
    let back = pool.on_reorg(&s, &[b11.clone()]).expect("re-add");
    assert_eq!((back.readded, back.skipped, back.dropped_stale.len(), back.truncated), (2, 0, 0, false), "both real payments back in the pool");
    assert_eq!(pool.len(), 2);
    let again = build_template(&pool, &mut s, &cb(), 1_000).expect("a template");
    assert_eq!(again.payments, vec![one.clone()], "the one-input payment, again");
    assert_eq!(again.two_input_payments, vec![two.clone()], "the two-input payment, again");
    println!("story_18_21 C6 reorg: readded {}, skipped {}", back.readded, back.skipped);
}
