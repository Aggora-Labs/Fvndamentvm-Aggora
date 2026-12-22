// Copyright 2026. The AggoraCoin Project
//
// Story 2.6d: the tests of **the junk-proof defence floor (JR-9)**. They live beside the 2.6c tests because they reuse the same
// fixtures (`ModelCheck`, `payment`, `extend`, `started`). Names start `agc_defence_` so `cargo test -p tari_core agc_defence`
// selects them.
//
// What the story's I/O matrix row says: *"Junk-proof flood: one peer sends invalid proofs at line rate. After its budget, its
// proofs are dropped without verification and it is scored down; honest peers unaffected. Peer dropped."*
use super::*;
use crate::{
    agc_service::{
        junk_defence::{
            penalty_for,
            JunkProofDefence,
            Origin,
            PeerAction,
            BAN_MS,
            DROP_SCORE,
            FAILED_PROOF_PENALTY,
            GENERAL_BURST,
            GENERAL_CONTENDED_BELOW,
            GLOBAL_BURST,
            GLOBAL_CONTENDED_BELOW,
            GLOBAL_PEER_SHARE,
            GLOBAL_REFILL_PER_SEC,
            GRADUATION_VALID,
            MALFORMED_PENALTY,
            MAX_ADMISSION_CPU_US_PER_SEC,
            MAX_BANNED,
            MAX_TRACKED_PEERS,
            NEW_PEER_BURST,
            PEER_BURST,
            RESERVED_BURST,
            SCORE_DECAY_PER_MIN,
            VERIFY_COST_US,
        },
        AgcMempool,
        AgcMempoolError,
    },
    validation::payment::PaymentValidator,
};

fn peer(n: u8) -> Origin<Vec<u8>> {
    Origin::Peer(vec![n; 13])
}

fn key(n: u32) -> Vec<u8> {
    n.to_be_bytes().to_vec()
}

fn junk(n: u64, root: Field) -> PaymentTransaction {
    PaymentTransaction { proof: proof_of(0xFF), ..payment(n, root) }
}

fn good(n: u64, root: Field) -> PaymentTransaction {
    PaymentTransaction { proof: proof_of(1), ..payment(n, root) }
}

/// A state with a few blocks, a pool over `check`, and the root payments cite.
fn rig(check: ModelCheck) -> (AgcChainState<ModelCheck>, AgcMempool<ModelCheck>, Field) {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    (s, AgcMempool::new(check), root)
}

/// Story 13.5: spends the node's WHOLE global budget at `now` with failing proofs from peers that each stay one short of a drop (3 x 52
/// = `GENERAL_BURST`, the half new peers can draw: DW-1017), so what follows meets a new peer on a node whose budget is spent. (Since the refund, valid payments never exhaust a quota.)
fn drain_global(pool: &mut AgcMempool<ModelCheck>, s: &AgcChainState<ModelCheck>, root: Field, now: u64) {
    for p in 0..(GENERAL_BURST / 3) {
        for j in 0..3u64 {
            let out = pool.submit_from(&Origin::Peer(key(900_000 + p as u32)), junk(900_000 + p * 3 + j, root), s, now);
            assert!(matches!(out.result, Err(AgcMempoolError::Rejected(_))), "{:?}", out.result);
        }
    }
}

/// **The matrix row.** One peer sends junk proofs at line rate (every one passes the cheap checks and fails the proof): the
/// fourth bad proof drops it and bans it, so the flood costs this node FOUR verifications, not hundreds; everything the peer sends
/// after that is refused with no work at all. An honest peer on the same node is unaffected throughout.
#[test]
fn agc_defence_a_flooding_peer_is_throttled_scored_down_and_dropped_and_an_honest_peer_is_unaffected() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check.clone());
    let flooder = peer(1);
    let honest = peer(2);
    let mut now = 1_000u64;
    let mut dropped_at = None;
    for i in 0..500u64 {
        let out = pool.submit_from(&flooder, junk(1_000 + i, root), &s, now);
        if let PeerAction::Drop { ban_ms, .. } = out.action {
            // Story 12.4 (O7): a banned sender's later payments also answer `Drop` (with the ban's remaining time); only the payment
            // that reached the score carries the whole ban and is not `SenderBanned`.
            if matches!(out.result, Err(AgcMempoolError::SenderBanned)) {
                assert!(ban_ms > 0 && ban_ms <= BAN_MS);
            } else {
                assert_eq!(ban_ms, BAN_MS);
                dropped_at.get_or_insert(i);
            }
        }
        now += 1; // a millisecond apart: line rate
        if i % 100 == 0 {
            // The honest peer keeps relaying real payments throughout (five in the half second the flood lasts: inside its small
            // new-peer burst), and every one lands.
            let ok = pool.submit_from(&honest, good(i, root), &s, now);
            assert!(ok.result.is_ok(), "an honest peer is unaffected at step {i}: {:?}", ok.result);
            assert_eq!(ok.action, PeerAction::Keep);
        }
    }
    assert_eq!(dropped_at, Some(u64::from(DROP_SCORE / FAILED_PROOF_PENALTY) - 1), "the fourth bad proof drops the peer");
    // 4 junk verifications + the honest peer's 5 = 9 in all. The 496 junk payments after the ban cost nothing.
    assert_eq!(check.calls.get(), 4 + 5, "a flood of 500 junk proofs cost 4 verifications");
    assert_eq!(pool.defence().banned_peers(), 1);
    // After the ban the flooder's payments are refused without work, and by name.
    let calls = check.calls.get();
    let again = pool.submit_from(&flooder, junk(9_999, root), &s, now);
    assert!(matches!(again.result, Err(AgcMempoolError::SenderBanned)));
    // Story 12.4 (O7): and the banned sender's connection is dropped, not merely refused.
    assert!(matches!(again.action, PeerAction::Drop { ban_ms, .. } if ban_ms > 0 && ban_ms <= BAN_MS), "{:?}", again.action);
    assert_eq!(check.calls.get(), calls);
    // The ban ends.
    let later = pool.submit_from(&flooder, good(9_998, root), &s, now + BAN_MS + 1);
    assert!(later.result.is_ok(), "a banned peer is let back after the ban: {:?}", later.result);
}

/// **"After its budget, its proofs are dropped without verification."** Story 13.5 changed what spends a quota: a valid, admitted payment is
/// REFUNDED, so a new peer's valid payments past `NEW_PEER_BURST` are all admitted; what is refused is a payment that meets a node
/// whose global budget junk has spent: dropped `OverBudget` WITHOUT verification, never scored, never a `Drop`. (The per-peer quota
/// itself is pinned at the defence by `agc_defence_a_new_peer_is_on_a_small_quota_until_its_proofs_have_verified`.)
#[test]
fn agc_defence_a_peer_over_its_quota_has_its_proofs_dropped_without_verification_and_is_never_scored_down() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check.clone());
    let p = peer(3);
    for i in 0..(NEW_PEER_BURST * 3) {
        let out = pool.submit_from(&p, good(i, root), &s, 5_000);
        assert!(out.result.is_ok(), "a valid payment is refunded, so it never spends the quota: {:?}", out.result);
    }
    drain_global(&mut pool, &s, root, 5_000);
    // DW-1017: `p` has just graduated (24 verified payments) and so draws the RESERVED half, which junk cannot spend; the refused one is a NEW peer.
    assert!(pool.submit_from(&p, good(999, root), &s, 5_000).result.is_ok(), "an established peer is still served on a drained general half");
    let p = peer(4);
    let calls = check.calls.get();
    let mut results = Vec::new();
    for i in 0..80u64 {
        results.push(pool.submit_from(&p, good(1_000 + i, root), &s, 5_000));
    }
    assert_eq!(check.calls.get(), calls, "everything refused was dropped WITHOUT verification");
    assert!(results.iter().all(|r| matches!(r.result, Err(AgcMempoolError::OverBudget)) && r.action == PeerAction::Keep));
    assert_eq!(pool.defence().score_of(&vec![4u8; 13]), 0);
    assert_eq!(pool.defence().banned_peers(), 0);
    // Time refills the node's budget: one second later the peer's payments land again.
    assert!(pool.submit_from(&p, good(2_000, root), &s, 6_000).result.is_ok());
}

/// New peers are on a small quota; a peer that has delivered `GRADUATION_VALID` payments that verified gets the established one.
#[test]
fn agc_defence_a_new_peer_is_on_a_small_quota_until_its_proofs_have_verified() {
    let mut d = JunkProofDefence::<Vec<u8>>::new(0);
    let p = key(7);
    assert!(!d.is_graduated(&p));
    // Spend the new-peer burst, and report each as valid, a second apart so the bucket refills and the peer can keep going.
    for i in 0..u64::from(GRADUATION_VALID) {
        let now = i * 1_000;
        d.admit_verification(&p, now).expect("within its quota");
        assert_eq!(d.record(&p, Ok(()), now), PeerAction::Keep);
    }
    assert!(d.is_graduated(&p), "sixteen verified payments graduate a peer");
    // An established peer's burst is the larger one: PEER_BURST in a single instant.
    let now = 100_000;
    let admitted = (0..PEER_BURST * 2).filter(|_| d.admit_verification(&p, now).is_ok()).count() as u64;
    assert_eq!(admitted, PEER_BURST);
    assert!(PEER_BURST > NEW_PEER_BURST);
}

/// **The global budget is a ceiling however many peers there are:** a thousand new peers each get a small quota, and together they
/// cannot take more than `GLOBAL_BURST` verifications in one instant. A peer refused because the NODE'S budget is spent is not
/// scored (it did nothing wrong).
#[test]
fn agc_defence_the_global_budget_caps_a_crowd_of_peers_and_does_not_blame_them() {
    let mut d = JunkProofDefence::<Vec<u8>>::new(0);
    let mut spent = 0u64;
    for n in 0..1_000u32 {
        let p = key(n);
        for _ in 0..NEW_PEER_BURST {
            if d.admit_verification(&p, 0).is_ok() {
                spent += 1;
            }
        }
    }
    assert_eq!(spent, GENERAL_BURST, "a crowd of new peers shares the general half of the global budget (DW-1017)");
    assert_eq!(d.verifications_spent, GENERAL_BURST);
    // The ones that came after the budget ran out were not scored.
    assert_eq!(d.score_of(&key(999)), 0, "the node's own budget running out is not the peer's fault");
}

/// **JR-9 item 2: the cost of a bad proof is charged to the CONNECTION, never to a payment id.** A hostile peer sends a payment with
/// a bad proof first; an honest peer then sends the real one with the same nullifier, and it lands. Nothing is remembered against
/// the payment.
#[test]
fn agc_defence_a_bad_proof_is_charged_to_the_sender_and_never_to_the_payment() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check);
    let hostile = peer(5);
    let honest = peer(6);
    let bad = pool.submit_from(&hostile, junk(77, root), &s, 10);
    assert!(matches!(bad.result, Err(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed))));
    assert_eq!(pool.defence().score_of(&vec![5; 13]), FAILED_PROOF_PENALTY);
    let real = pool.submit_from(&honest, good(77, root), &s, 11);
    assert!(real.result.is_ok(), "the honest copy of the same nullifier lands: {:?}", real.result);
    assert_eq!(pool.defence().score_of(&vec![6; 13]), 0);
}

/// **Story 14.8: a verifier fault is the node's, and no sender pays for it.** `Error::Internal` from the in-process verifier is `RejectReason::VerifierUnavailable`: refused
/// (nothing is admitted on a fault) but scored ZERO, so a peer whose payments hit a faulting verifier is never dropped, never banned and never loses budget it can see, however
/// many it sends; the honest payment of the same peer lands once the verifier works. (The scoring table is `penalty_for`; the block path is
/// `agc_state_a_faulting_verifier_is_this_nodes_fault_and_the_block_is_never_listed`.)
#[test]
fn agc_defence_a_verifier_fault_is_never_charged_to_the_sender_and_bans_nobody() {
    let check = ModelCheck { fault_proof_first_byte: Some(0xEE), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check);
    let sender = peer(9);
    let faulting = |n: u64| {
        let mut proof = proof_of(1);
        proof[0] = 0xEE; // the marker the test double faults on
        PaymentTransaction { proof, ..payment(n, root) }
    };
    for n in 0..200u64 {
        let out = pool.submit_from(&sender, faulting(5_000 + n), &s, 10 + n);
        assert!(matches!(&out.result, Err(AgcMempoolError::Rejected(RejectReason::VerifierUnavailable(_)))), "{:?}", out.result);
        assert_eq!(out.action, PeerAction::Keep, "a node fault never drops or bans the sender (attempt {n})");
    }
    assert_eq!(pool.defence().score_of(&vec![9; 13]), 0, "nothing was charged");
    assert_eq!(pool.defence().banned_peers(), 0);
    assert_eq!(penalty_for(&RejectReason::VerifierUnavailable("x".into())), 0);
    let ok = pool.submit_from(&sender, good(5_000, root), &s, 500);
    assert!(ok.result.is_ok(), "the same peer's honest payment lands: {:?}", ok.result);
}

/// **Story 14.8 review: only a CHARGED verification token is given back.** A verifier fault after the gate gives back the token the gate took
/// (one refund a fault); a node fault in the cheap checks, before the gate (a store error), took nothing and gives nothing back, so a run of
/// them can never lift a peer's or the node's buckets or the refund count.
#[test]
fn agc_defence_a_fault_before_the_gate_refunds_nothing_and_a_fault_after_it_refunds_its_token() {
    let check = ModelCheck { fault_proof_first_byte: Some(0xEE), internal_before_gate_proof_first_byte: Some(0xDD), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check);
    let sender = peer(9);
    let marked = |n: u64, first: u8| {
        let mut proof = proof_of(1);
        proof[0] = first;
        PaymentTransaction { proof, ..payment(n, root) }
    };
    for n in 0..50u64 {
        let out = pool.submit_from(&sender, marked(6_000 + n, 0xDD), &s, 10 + n);
        assert!(matches!(&out.result, Err(AgcMempoolError::Rejected(RejectReason::Internal(_)))), "{:?}", out.result);
        assert_eq!(out.action, PeerAction::Keep);
    }
    assert_eq!(pool.defence().refunds, 0, "nothing was charged before the gate, so nothing is given back");
    for n in 0..3u64 {
        let out = pool.submit_from(&sender, marked(7_000 + n, 0xEE), &s, 100 + n);
        assert!(matches!(&out.result, Err(AgcMempoolError::Rejected(RejectReason::VerifierUnavailable(_)))), "{:?}", out.result);
    }
    assert_eq!(pool.defence().refunds, 3, "each verifier fault gives back the one token its gate charged");
    assert_eq!(pool.defence().score_of(&vec![9; 13]), 0, "neither kind of fault is the sender's");
}

/// **The node's own wallet is exempt** (JR-9 item 4): any number of local sends are never budgeted, never scored and never tracked.
#[test]
fn agc_defence_the_nodes_own_wallet_is_exempt_from_the_budget_and_the_score() {
    let check = ModelCheck::default();
    let (s, mut pool, root) = rig(check.clone());
    for i in 0..(GLOBAL_BURST + 50) {
        let out = pool.submit_from(&Origin::Local, good(i, root), &s, 0);
        assert!(out.result.is_ok(), "{:?}", out.result);
        assert_eq!(out.action, PeerAction::Keep);
    }
    assert_eq!(pool.defence().tracked_peers(), 0);
    assert_eq!(pool.defence().verifications_spent, 0);
}

/// **Cheap before expensive, on the real validator:** a payment the cheap checks refuse never reaches the budget. A flood of
/// malformed payments costs the node no verification at all (`verifications_spent` stays 0), costs the sender `MALFORMED_PENALTY`
/// each, and drops it when that adds up; a merely STALE payment (an honest relay's old root) is not scored.
#[test]
fn agc_defence_the_cheap_checks_run_before_the_budget_is_touched_and_a_stale_payment_is_not_scored() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let mut pool = AgcMempool::new(PaymentValidator::new().expect("validator"));
    let p = peer(8);
    // Stale: a root outside the window. Refused by a cheap check, never scored, never budgeted.
    for i in 0..30u64 {
        let out = pool.submit_from(&p, good(i, small(777_777)), &s, 0);
        assert!(matches!(out.result, Err(AgcMempoolError::Rejected(RejectReason::RootNotInWindow))), "{:?}", out.result);
        assert_eq!(out.action, PeerAction::Keep);
    }
    assert_eq!(pool.defence().verifications_spent, 0, "stale payments reached no verification");
    assert_eq!(pool.defence().score_of(&vec![8; 13]), 0, "a stale payment is not the relaying peer's fault");
    // Malformed: an output that is not a canonical field element (Story 24.7a: a ciphertext's length is the type's now). Cheap, scored, and no verification is ever spent.
    let mut dropped_after = None;
    for i in 0..200u64 {
        let mut bad = good(100 + i, root);
        bad.out0 = [0xFF; 32];
        let out = pool.submit_from(&p, bad, &s, 0);
        if matches!(out.action, PeerAction::Drop { .. }) {
            dropped_after.get_or_insert(i + 1);
        }
    }
    assert_eq!(dropped_after, Some(u64::from(DROP_SCORE / MALFORMED_PENALTY)), "twenty malformed payments drop the sender");
    assert_eq!(pool.defence().verifications_spent, 0, "no malformed payment reached the budget");
}

/// What each rejection costs its sender: only the sender's own fault, never a stale payment and never this node's fault.
#[test]
fn agc_defence_only_the_senders_own_fault_is_charged() {
    assert_eq!(penalty_for(&RejectReason::ProofVerificationFailed), FAILED_PROOF_PENALTY);
    assert_eq!(penalty_for(&RejectReason::FeeBelowFloor { fee: 0, wire_size: 1, required: 1 }), MALFORMED_PENALTY);
    assert_eq!(penalty_for(&RejectReason::CityOutOfRange { city: u32::MAX }), MALFORMED_PENALTY);
    // Story 10.4: an id on no roster is the sender's own fault; one admitted later is a wallet that raced the boundary, like a stale root.
    assert_eq!(penalty_for(&RejectReason::CityNotOnRoster { city: 34_101 }), MALFORMED_PENALTY);
    assert_eq!(penalty_for(&RejectReason::CityNotYetAdmitted { city: 28_414, admission_epoch: 300 }), 0);
    assert_eq!(penalty_for(&RejectReason::CityRemoved { city: 3 }), 0, "a wallet that raced the boundary");
    for free in [
        RejectReason::RootNotInWindow,
        RejectReason::NullifierAlreadySpent,
        RejectReason::WrongEpoch { claimed: 1, expected: 2 },
        RejectReason::VerifierUnavailable("bb".into()),
        RejectReason::Internal("x".into()),
    ] {
        assert_eq!(penalty_for(&free), 0, "{free:?}");
    }
}

/// An honest peer that now and then forwards a bad payment is forgiven over time and never dropped.
#[test]
fn agc_defence_a_score_decays_so_an_occasional_bad_proof_never_drops_an_honest_peer() {
    let mut d = JunkProofDefence::<Vec<u8>>::new(0);
    let p = key(1);
    let bad = RejectReason::ProofVerificationFailed;
    let mut now = 0u64;
    // One bad proof every three minutes for a day: the score never accumulates (25 in, 30 forgiven).
    for _ in 0..480 {
        d.admit_verification(&p, now).expect("quota");
        assert_eq!(d.record(&p, Err(&bad), now), PeerAction::Keep, "at {now}");
        now += 3 * 60_000;
    }
    assert!(25 < SCORE_DECAY_PER_MIN * 3 + 1);
    // Four in a row, with no time between them, drop the peer.
    let q = key(2);
    let mut action = PeerAction::Keep;
    for _ in 0..4 {
        d.admit_verification(&q, now).expect("quota");
        action = d.record(&q, Err(&bad), now);
    }
    assert!(matches!(action, PeerAction::Drop { .. }));
    assert!(d.is_banned(&q, now));
    assert!(!d.is_banned(&q, now + BAN_MS + 1));
}

/// **I-10 for the defence's own state:** the tables an attacker can grow are capped. A million connections' worth of peer keys
/// leaves at most `MAX_TRACKED_PEERS` tracked and at most `MAX_BANNED` banned.
#[test]
fn agc_defence_the_defences_own_tables_are_bounded() {
    let mut d = JunkProofDefence::<Vec<u8>>::new(0);
    let bad = RejectReason::ProofVerificationFailed;
    for n in 0..(MAX_TRACKED_PEERS as u32 + 500) {
        let _ = d.admit_verification(&key(n), u64::from(n));
        assert!(d.tracked_peers() <= MAX_TRACKED_PEERS);
    }
    let mut d = JunkProofDefence::<Vec<u8>>::new(0);
    for n in 0..(MAX_BANNED as u32 + 500) {
        for _ in 0..4 {
            d.record(&key(n), Err(&bad), 0);
        }
        assert!(d.banned_peers() <= MAX_BANNED);
        assert!(d.tracked_peers() <= MAX_TRACKED_PEERS);
    }
    assert_eq!(d.banned_peers(), MAX_BANNED);
}

/// **JR-9 item 3: block validation never waits on the mempool's budget.** `AgcChainState` (which applies blocks) does not name the
/// defence, and ⛔ **nothing under `chain_storage` does** — which is a SCOPE CLAIM, so it is checked by WALKING the directory and
/// not by naming three files (D-87 §6's corollary; D-55 §4 for the sixth time: make the check a type, not a rule). A new file
/// under `chain_storage` that reaches for the defence fails here instead of standing unexamined. Only these files (story_2_6d.rs, since Story 12.13 vikram_12_4_over_budget.rs, since Story 14.12 story_14_12.rs, whose junk-charge test asks the gate through a pool, since Story 14.9 story_14_9.rs, which submits a committed real payment through `AgcMempool::submit_from` as a peer, and since Story 16.37 story_16_37.rs, which offers another network's payments to a pool to show the admission refusal), which must name
/// the defence to test it, are exempt, and the exemption is by name.
#[test]
fn agc_defence_is_not_on_the_block_path() {
    const EXEMPT: [&str; 5] = ["story_2_6d.rs", "vikram_12_4_over_budget.rs", "story_14_12.rs", "story_14_9.rs", "story_16_37.rs"];
    let needles = [concat!("junk", "_defence"), concat!("JunkProof", "Defence"), concat!("Peer", "Action")];
    let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src/chain_storage"));
    let mut stack = vec![root.clone()];
    let mut scanned = 0usize;
    let mut exempt_seen = 0usize;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if !path.extension().is_some_and(|e| e == "rs") {
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            if EXEMPT.contains(&name.as_str()) {
                exempt_seen += 1;
                continue;
            }
            scanned += 1;
            let text = std::fs::read_to_string(&path).expect("read");
            let shown = path.strip_prefix(&root).unwrap_or(&path).display().to_string();
            for needle in needles {
                assert!(
                    !text.contains(needle),
                    "chain_storage/{shown} names {needle}: block validation must never wait on the mempool's budget (JR-9 item 3)"
                );
            }
        }
    }
    assert!(scanned > 20, "the walk found only {scanned} files under chain_storage: it is not scanning");
    assert_eq!(exempt_seen, EXEMPT.len(), "an exempt file of {EXEMPT:?} was not found: move the exemption with it");
}

/// Story 8.7a: on localnet (a 10-block epoch), past height 10 the POOL's own epoch handling follows the network, not the model's
/// mainnet constant. `on_block_applied` keeps a pooled payment with epoch 1 and drops one with epoch 0 (a pool that passed
/// `BLOCKS_PER_EPOCH` would expect epoch 0 and do the opposite), and a pool whose validator is the REAL `PaymentValidator` is told the
/// state's epoch length on `submit`: epoch 0 is `WrongEpoch { expected: 1 }`, epoch 1 passes N-2 (and is refused later, on the proof).
#[test]
fn agc_epoch_the_pool_follows_the_networks_epoch_length_past_the_first_boundary() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 12, 10); // tip 12: the next block, 13, is in epoch 1
    let root = root_now(&s);
    // (a) on_block_applied, with a pool whose check ignores epochs, so both are admitted.
    let mut pool = AgcMempool::new(ModelCheck::default());
    let old = PaymentTransaction { epoch: 0, ..payment(1, root) };
    let current = PaymentTransaction { epoch: 1, ..payment(2, root) };
    pool.submit(old.clone(), &s).expect("the model check admits any epoch");
    pool.submit(current.clone(), &s).expect("the model check admits any epoch");
    let dropped = pool.on_block_applied(&s).unwrap();
    assert_eq!(dropped, vec![old.nullifier], "epoch 0 is stale at height 13; epoch 1 is kept");
    assert_eq!(pool.len(), 1, "only the epoch-1 payment remains");
    // (b) submit through the real validator: it must be told 10, not left at 21,600.
    let mut real = AgcMempool::new(PaymentValidator::new().expect("validator"));
    let wrong = PaymentTransaction { epoch: 0, ..payment(3, root) };
    match real.submit(wrong, &s) {
        Err(AgcMempoolError::Rejected(RejectReason::WrongEpoch { claimed: 0, expected: 1 })) => {},
        other => panic!("epoch 0 at height 13 on localnet must be WrongEpoch {{ expected: 1 }}, got {other:?}"),
    }
    let right = PaymentTransaction { epoch: 1, ..payment(4, root) };
    match real.submit(right, &s) {
        // The fake proof (canonical, verifies nothing) reaches the real verifier, which refuses it: that is past N-2.
        Err(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed)) => {},
        other => panic!("epoch 1 must pass N-2 at height 13 and be refused only on its (fake) proof, got {other:?}"),
    }
    // (c) the PEER path (`submit_from`, the node's receive path) tells a fresh pool's real validator the same length: an honest
    // peer's epoch-1 payment is not refused as WrongEpoch (which would score that peer down), and a stale epoch-0 one is.
    let mut from_peers = AgcMempool::new(PaymentValidator::new().expect("validator"));
    let stale = PaymentTransaction { epoch: 0, ..payment(5, root) };
    match from_peers.submit_from(&peer(1), stale, &s, 1_000).result {
        Err(AgcMempoolError::Rejected(RejectReason::WrongEpoch { claimed: 0, expected: 1 })) => {},
        other => panic!("a peer's epoch-0 payment at height 13 on localnet must be WrongEpoch {{ expected: 1 }}, got {other:?}"),
    }
    let current = PaymentTransaction { epoch: 1, ..payment(6, root) };
    match from_peers.submit_from(&peer(2), current, &s, 1_000).result {
        // The fake proof (canonical, verifies nothing) reaches the real verifier, which refuses it: that is past N-2.
        Err(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed)) => {},
        other => panic!("a peer's epoch-1 payment must pass N-2 and be refused only on its (fake) proof, got {other:?}"),
    }
}

/// Story 12.13: a flood past quota leaves the verification counter at the burst: a refusal is a map lookup.
#[test]
fn over_budget_refusals_cost_no_verification() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check.clone());
    drain_global(&mut pool, &s, root, 5_000);
    assert_eq!(check.calls.get() as u64, GENERAL_BURST);
    let p = peer(5);
    for i in 0..500u64 {
        let _ = pool.submit_from(&p, good(i, root), &s, 5_000);
    }
    assert_eq!(check.calls.get() as u64, GENERAL_BURST, "a refusal is a map lookup, not a verification");
    assert_eq!(pool.defence().payments_dropped_without_verification, 500);
}

/// Story 12.13: bad proofs still score and ban (4 x `FAILED_PROOF_PENALTY` reaches `DROP_SCORE`).
#[test]
fn an_invalid_proof_still_reaches_drop_score_and_bans() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check);
    let p = peer(6);
    assert_eq!(FAILED_PROOF_PENALTY * 4, DROP_SCORE);
    let mut drops = 0;
    for i in 0..4u64 {
        let out = pool.submit_from(&p, junk(i, root), &s, 1_000);
        if matches!(out.action, PeerAction::Drop { .. }) {
            drops += 1;
            assert_eq!(i, 3, "the fourth bad proof drops");
        }
    }
    assert_eq!(drops, 1);
    assert_eq!(pool.defence().banned_peers(), 1);
}

/// ⭐ **Story 10.4: a refused city is scored by its cause, before the junk-proof gate.** A decision that adds city 28,414 (admitted at epoch 300) is carried;
/// then a peer sends payments naming that city (admitted later: free, `Keep`) and the next id nobody added (the sender's fault: `MALFORMED_PENALTY` each,
/// dropped at twenty). Neither reaches the verification budget (`verifications_spent` stays 0).
#[test]
fn agc_defence_a_city_refused_by_the_live_roster_is_scored_by_its_cause_and_spends_no_verification() {
    use crate::chain_storage::foundation::term::{build_chunks, TermDecisionSeal, TermEntry, TermItem};
    let (k, added) = (super::foundation_payment::keys(1), phase1_math::CITY_COUNT as u32);
    let _g = super::foundation_payment::install(&k, 1);
    let mut s = started(ModelCheck::default());
    let rate0 = {
        let roster = crate::chain_storage::city_counters::Roster::frozen().unwrap();
        u64::try_from(roster.get(0).unwrap().genesis_rate()).unwrap()
    };
    let key = crate::chain_storage::authority_sig::test_keys::TestKey::from_bytes(&[0x42; 32]).verifying_key().to_bytes();
    let es = vec![TermEntry::Rate { city: 0, amount: rate0 - 1_000 }, TermEntry::Add { city: added, zone: 2, amount: 1_000, key }];
    let (chunks, root_m) = build_chunks(300, 1, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: 300,
        revision: 1,
        chunk_count: 1,
        merkle_root: root_m,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap(),
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k[0].sign(&digest).to_bytes())];
    let cb = CoinbaseOutput::new(small(90), tag(90)).unwrap();
    let body = AgcBlockBody { coinbase: Some(cb), term_items: vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())], ..Default::default() };
    let preview = s.preview_body(&body, 1_000).unwrap();
    let mut header = header_for(&s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    s.apply_block(&AgcBlock { header, body }).unwrap();
    extend(&mut s, 3, 10);
    let root = root_now(&s);

    let mut pool = AgcMempool::new(ModelCheck::default());
    let p = peer(9);
    for i in 0..30u64 {
        let mut tx = payment(i, root);
        tx.city = added as u16;
        let out = pool.submit_from(&p, tx, &s, 0);
        assert!(matches!(out.result, Err(AgcMempoolError::Rejected(RejectReason::CityNotYetAdmitted { .. }))), "{:?}", out.result);
        assert_eq!(out.action, PeerAction::Keep);
    }
    assert_eq!(pool.defence().score_of(&vec![9; 13]), 0, "a wallet that raced the boundary is not the relay's fault");
    assert_eq!(pool.defence().verifications_spent, 0);
    let mut dropped_after = None;
    for i in 0..200u64 {
        let mut tx = payment(100 + i, root);
        tx.city = (added + 1) as u16;
        let out = pool.submit_from(&p, tx, &s, 0);
        if i == 0 {
            assert!(matches!(out.result, Err(AgcMempoolError::Rejected(RejectReason::CityNotOnRoster { .. }))), "{:?}", out.result);
            assert_eq!(pool.defence().score_of(&vec![9; 13]), MALFORMED_PENALTY, "one point of malformed fault, exactly");
        }
        if matches!(out.action, PeerAction::Drop { .. }) {
            dropped_after.get_or_insert(i + 1);
        }
    }
    assert_eq!(dropped_after, Some(u64::from(DROP_SCORE / MALFORMED_PENALTY)), "twenty unknown cities drop the sender");
    assert_eq!(pool.defence().verifications_spent, 0, "no refused city reached the budget");
}

/// ⭐ **Story 13.5 (F-4): valid payments at the design's sized rate are never `OverBudget`.** 200 peers each deliver one valid payment
/// a second for 5 seconds (200 a second, above `GLOBAL_REFILL_PER_SEC` = 78, and each peer far inside its own quota): every one is
/// verified and admitted. Without the refund the global bucket (156 + 78 a second) refuses over half of them.
#[test]
fn valid_payments_at_the_sized_rate_are_never_over_budget() {
    let check = ModelCheck::default();
    let (s, mut pool, root) = rig(check.clone());
    let mut n = 0u64;
    for second in 0..5u64 {
        for p in 0..200u32 {
            let now = second * 1_000 + u64::from(p); // spread across the second
            let out = pool.submit_from(&Origin::Peer(key(p)), good(n, root), &s, now);
            n += 1;
            assert!(out.result.is_ok(), "second {second}, peer {p}: {:?}", out.result);
        }
    }
    assert_eq!(check.calls.get() as u64, n, "every payment was verified");
    assert_eq!(pool.defence().payments_dropped_without_verification, 0);
    assert_eq!(pool.defence().refunds, n);
}

/// ⭐ **Story 13.5: junk is still capped at half a core.** Many peers each send three failing proofs (one short of the drop), over ten
/// seconds: the work done is bounded by the burst plus ten seconds of refill, and no refund was given for any failure.
#[test]
fn junk_still_capped_at_half_a_core() {
    const _: () = assert!(GLOBAL_REFILL_PER_SEC * VERIFY_COST_US <= MAX_ADMISSION_CPU_US_PER_SEC);
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check.clone());
    let mut n = 0u64;
    for second in 0..10u64 {
        for p in 0..400u32 {
            let peer_key = key(second as u32 * 1_000 + p);
            for _ in 0..3 {
                let _ = pool.submit_from(&Origin::Peer(peer_key.clone()), junk(n, root), &s, second * 1_000);
                n += 1;
            }
        }
    }
    let spent = check.calls.get() as u64;
    assert!(spent <= GLOBAL_BURST + GLOBAL_REFILL_PER_SEC * 9, "a junk flood verified {spent}, over the cap");
    assert_eq!(pool.defence().refunds, 0, "a failed proof never refunds");
    assert!(spent * VERIFY_COST_US <= MAX_ADMISSION_CPU_US_PER_SEC * 9 + GLOBAL_BURST * VERIFY_COST_US);
}

/// ⭐ **Story 13.5: a verified proof that is not admitted gets no refund.** (`submit_from` asks the pool `would_admit` BEFORE the gate, so a
/// duplicate or conflicting payment is refused before any charge; after it the insert is the only thing that refunds.) The defence is
/// asked directly too: a charge with no `refund_verification` stays charged.
#[test]
fn a_valid_proof_that_is_not_admitted_gets_no_refund() {
    let check = ModelCheck::default();
    let (s, mut pool, root) = rig(check.clone());
    let p = peer(40);
    assert!(pool.submit_from(&p, good(7, root), &s, 0).result.is_ok());
    assert_eq!(pool.defence().refunds, 1);
    // The same nullifier again: refused by the pool before the gate: no verification, no charge, no refund.
    let before = pool.defence().verifications_spent;
    let again = pool.submit_from(&p, good(7, root), &s, 0);
    assert!(again.result.is_err());
    assert_eq!(pool.defence().verifications_spent, before);
    assert_eq!(pool.defence().refunds, 1);
    // At the defence: a charge never refunded is spent for good.
    let mut d = JunkProofDefence::<Vec<u8>>::new(0);
    let k = key(1);
    for _ in 0..NEW_PEER_BURST {
        d.admit_verification(&k, 0).expect("quota");
    }
    assert!(d.admit_verification(&k, 0).is_err(), "no refund was given, so the quota stays spent");
    d.refund_verification(&k, 0);
    assert!(d.admit_verification(&k, 0).is_ok(), "one refund buys exactly one more");
    assert!(d.admit_verification(&k, 0).is_err());
}

/// ⭐ **Story 13.5 (D-216 section 5): one peer cannot take more than its share of a contended global bucket.**
#[test]
fn a_peer_cannot_take_more_than_its_share_of_the_global_bucket_while_others_wait() {
    let mut d = JunkProofDefence::<Vec<u8>>::new(0);
    let a = key(9_999);
    for _ in 0..GRADUATION_VALID {
        d.record(&a, Ok(()), 0);
    }
    assert!(d.is_graduated(&a));
    // Uncontended: a lone established peer may use its whole burst.
    assert_eq!((0..PEER_BURST * 2).filter(|_| d.admit_verification(&a, 0).is_ok()).count() as u64, PEER_BURST);

    // Contended (DW-1017: judged on the RESERVED half for an established peer): two other established peers take it below the line, then `a` asks.
    let mut d = JunkProofDefence::<Vec<u8>>::new(0);
    for p in [&a, &key(9_998), &key(9_997)] {
        for _ in 0..GRADUATION_VALID {
            d.record(p, Ok(()), 0);
        }
    }
    for _ in 0..PEER_BURST {
        d.admit_verification(&key(9_998), 0).expect("quota");
    }
    for _ in 0..(RESERVED_BURST - PEER_BURST - GENERAL_CONTENDED_BELOW + 1) {
        d.admit_verification(&key(9_997), 0).expect("quota");
    }
    assert!(d.reserved_tokens() < GENERAL_CONTENDED_BELOW);
    let took_a = (0..PEER_BURST).filter(|_| d.admit_verification(&a, 0).is_ok()).count() as u64;
    assert_eq!(took_a, GLOBAL_PEER_SHARE, "the peer is held to its share while the bucket is contended");
    assert_eq!(d.score_of(&a), 0, "and it is not scored for it");
    assert!(d.admit_verification(&key(500), 0).is_ok(), "another peer still gets in");
    // A new second, a new share.
    assert!(d.admit_verification(&a, 1_000).is_ok());
}

/// ⭐ **Story 13.5 (review): the fair share is judged on NET tokens, through `submit_from`.** With the global bucket contended (below
/// `GLOBAL_CONTENDED_BELOW`), one peer's valid, admitted payments are each refunded, so it is never held to `GLOBAL_PEER_SHARE`.
#[test]
fn a_contended_bucket_does_not_hold_a_peer_whose_payments_are_refunded_to_its_share() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check);
    // 25 peers x 3 failing proofs = 75 spent: the general half sits at 3, below the contention line.
    for p in 0..25u32 {
        for j in 0..3u64 {
            let _ = pool.submit_from(&Origin::Peer(key(700_000 + p)), junk(700_000 + u64::from(p) * 3 + j, root), &s, 0);
        }
    }
    let p = peer(60);
    for i in 0..(GLOBAL_PEER_SHARE * 3) {
        let out = pool.submit_from(&p, good(i, root), &s, 0);
        assert!(out.result.is_ok(), "payment {i}: a refunded payment does not spend the share: {:?}", out.result);
    }
}

/// ⭐ **Story 13.5 (review): refunds never lift a bucket above its burst, and a refund for a peer the table no longer holds still credits
/// the global bucket.**
#[test]
fn refunds_never_exceed_the_burst_and_an_unknown_peer_still_refunds_the_global_bucket() {
    let mut d = JunkProofDefence::<Vec<u8>>::new(0);
    let k = key(1);
    for _ in 0..100 {
        d.admit_verification(&k, 0).expect("quota");
        d.refund_verification(&k, 0);
    }
    // Drain from other peers at the same instant: exactly GENERAL_BURST admissions (what a new peer can draw), no more.
    let mut got = 0u64;
    'drain: for n in 10..10_000u32 {
        for _ in 0..NEW_PEER_BURST {
            if d.admit_verification(&key(n), 0).is_err() {
                break 'drain;
            }
            got += 1;
        }
    }
    assert_eq!(got, GENERAL_BURST, "refunds left the general half at its burst, not above it");
    // A peer the table never held: the global bucket is credited, nothing panics.
    d.refund_verification(&key(99_999), 0);
    assert!(d.admit_verification(&key(88_888), 0).is_ok());
}

/// ⭐ **Story 16.26: the report's counter of refused proofs.** `failed_proofs` rises by one for each payment whose proof fails and by NOTHING for a
/// stale payment (a reason `penalty_for` charges 0), a malformed one or a valid one; and nothing in the defence reads it back (the ban still comes
/// at the fourth bad proof, counted or not).
#[test]
fn story_16_26_failed_proofs_counts_a_refused_proof_and_nothing_else() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check);
    let p = peer(3);
    assert_eq!(pool.defence().failed_proofs, 0);
    // A stale payment, a valid one and a malformed one: none is a refused proof.
    let _ = pool.submit_from(&p, good(1, small(777_777)), &s, 0);
    assert!(pool.submit_from(&p, good(2, root), &s, 0).result.is_ok());
    let mut bad = good(3, root);
    bad.out0 = [0xFF; 32];
    let _ = pool.submit_from(&p, bad, &s, 0);
    assert_eq!(pool.defence().failed_proofs, 0, "a stale, a valid and a malformed payment are not refused proofs");
    // Each junk proof counts exactly once.
    for i in 0..3u64 {
        let out = pool.submit_from(&p, junk(10 + i, root), &s, 1);
        assert!(matches!(out.result, Err(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed))), "{:?}", out.result);
        assert_eq!(pool.defence().failed_proofs, i + 1);
    }
    assert!(crate::agc_service::junk_defence::is_refused_proof(&RejectReason::ProofVerificationFailed));
    // A two-input tuple's refusal counts as the one it wraps; a decode refusal is a refused proof; a stale payment never is.
    use crate::validation::payment::TupleSlot;
    let wrapped = |r| RejectReason::Tuple { slot: TupleSlot::B, reason: Box::new(r) };
    assert!(crate::agc_service::junk_defence::is_refused_proof(&wrapped(RejectReason::ProofVerificationFailed)));
    assert!(crate::agc_service::junk_defence::is_refused_proof(&RejectReason::ProofDecodeRejected(agc_plonk_verifier::Error::NotTheOnlyEncoding)));
    assert!(!crate::agc_service::junk_defence::is_refused_proof(&wrapped(RejectReason::RootNotInWindow)));
    assert!(!crate::agc_service::junk_defence::is_refused_proof(&RejectReason::RootNotInWindow));
    assert!(!crate::agc_service::junk_defence::is_refused_proof(&RejectReason::NullifierAlreadySpent));
}
