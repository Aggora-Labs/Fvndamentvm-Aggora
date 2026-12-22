// Vikram, 2026-10-24. Repro for Story 12.4 finding V12.4-1: budget exhaustion ALONE becomes a comms-layer ban.
//
// Story 12.13 moved it into the tree (it was a repro outside it); it passes now that over-quota refusals are not scored.
//
// It replays, step for step, what `agc_selector.rs` `submit_payment` does with each answer: skip a
// `SenderBanned`, hand every other `action` to `BanPolicy::apply_junk_action`. The spec's own rule (START GATE note 3, and
// `FaultClass::OverBudget` = never) is "budget exhaustion alone is NEVER a ban".
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use super::*;
use crate::agc_service::{
    junk_defence::{Origin, GLOBAL_BURST, NEW_PEER_BURST},
    AgcMempool,
    AgcMempoolError,
    BanPolicy,
    FaultClass,
    PeerBanSink,
};

/// Story 13.5: valid payments are refunded and so never overrun a quota; the only way to meet `OverBudget` is a node whose global budget
/// is spent, so junk from many peers (3 each, one short of a drop) spends it first.
fn drain_global(pool: &mut AgcMempool<ModelCheck>, s: &AgcChainState<ModelCheck>, root: Field) {
    for p in 0..(GLOBAL_BURST / 3) as u8 {
        for j in 0..3u64 {
            let junk = PaymentTransaction { proof: proof_of(0xFF), ..payment(800_000 + u64::from(p) * 3 + j, root) };
            let _ = pool.submit_from(&Origin::Peer(vec![200 + p; 13]), junk, s, 5_000);
        }
    }
}

#[derive(Default)]
struct Recorder(Mutex<Vec<(Vec<u8>, Duration, FaultClass)>>);
impl PeerBanSink for Recorder {
    fn ban(&self, node_id: &[u8], duration: Duration, class: FaultClass) {
        self.0.lock().unwrap().push((node_id.to_vec(), duration, class));
    }
}

#[test]
fn vikram_12_4_an_honest_forwarder_that_only_relays_valid_payments_is_never_banned() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let mut pool = AgcMempool::new(check);
    drain_global(&mut pool, &s, root);
    let bans = BanPolicy::new();
    let rec = Arc::new(Recorder::default());
    bans.set_sink(rec.clone());
    // An honest neighbour (a 13-byte NodeId) forwarding what IT admitted: every proof verifies (proof_of(1) is "good" in ModelCheck).
    let forwarder = vec![7u8; 13];
    let origin = Origin::Peer(forwarder.clone());
    let mut over_budget = 0u64;
    for i in 0..(NEW_PEER_BURST + 60) {
        let tx = PaymentTransaction { proof: proof_of(1), ..payment(i, root) };
        let out = pool.submit_from(&origin, tx, &s, 5_000);
        if matches!(out.result, Err(AgcMempoolError::OverBudget)) {
            over_budget += 1;
        }
        // agc_selector.rs submit_payment, verbatim in effect:
        if !matches!(out.result, Err(AgcMempoolError::SenderBanned)) {
            bans.apply_junk_action(&forwarder, &out.action);
        }
    }
    assert!(over_budget > 0, "the forwarder ran past its quota (the precondition)");
    // The pass condition (before Story 12.13 the 58th forwarded payment banned it for ban_period).
    assert!(
        !bans.is_banned(&forwarder) && rec.0.lock().unwrap().is_empty(),
        "budget exhaustion alone must never be a ban (spec START GATE note 3; FaultClass::OverBudget = never), got {:?}",
        rec.0.lock().unwrap()
    );
}

/// Story 12.13: at the `BanPolicy` level, replaying what `submit_payment` does with each answer, a peer sending only valid
/// payments far past its quota (new and then established, over time) is never banned.
#[test]
fn a_peer_sending_only_valid_payments_over_quota_is_never_banned() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let mut pool = AgcMempool::new(check);
    drain_global(&mut pool, &s, root);
    let bans = BanPolicy::new();
    let rec = Arc::new(Recorder::default());
    bans.set_sink(rec.clone());
    let forwarder = vec![9u8; 13];
    let origin = Origin::Peer(forwarder.clone());
    let mut over_budget = 0u64;
    let mut n = 0u64;
    for second in 0..30u64 {
        for _ in 0..40 {
            let tx = PaymentTransaction { proof: proof_of(1), ..payment(n, root) };
            n += 1;
            let out = pool.submit_from(&origin, tx, &s, 5_000 + second * 1_000);
            if matches!(out.result, Err(AgcMempoolError::OverBudget)) {
                over_budget += 1;
                assert_eq!(out.action, crate::agc_service::junk_defence::PeerAction::Keep);
            }
            if !matches!(out.result, Err(AgcMempoolError::SenderBanned)) {
                bans.apply_junk_action(&forwarder, &out.action);
            }
        }
    }
    assert!(over_budget > NEW_PEER_BURST, "the peer ran far past its quota (the precondition)");
    assert!(!bans.is_banned(&forwarder) && rec.0.lock().unwrap().is_empty(), "{:?}", rec.0.lock().unwrap());
}
