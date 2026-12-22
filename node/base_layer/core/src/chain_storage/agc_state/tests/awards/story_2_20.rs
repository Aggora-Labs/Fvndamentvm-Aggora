// Copyright 2026. The AggoraCoin Project
//
// Story 2.20: Mechanism 3 end to end IN PROCESS. A city key holder's award, a payee's stage actions and a cancellation are offered to
// the mempool's item lane, the template carries them, the block applies them, and the state of a node that applied the same blocks
// is byte-identical. The ten-node walk is Story 9.4's.
//   cd node && cargo test --release -p tari_core --lib story_2_20 -- --test-threads=1
use super::*;
use crate::chain_storage::authority_sig::test_keys::TestKey;
use crate::chain_storage::{
    agc_selector::ChainModelHost,
    chain_model_driver::{ChainModelDriver, DrivenItemKind, PaymentSubmitError},
};
use crate::agc_service::{
    build_template,
    item_lane::{ITEM_SENDER_BURST, LANE_MAX_AGE_BLOCKS},
    template::build_template_bounded,
    AgcMempool,
    AgcMempoolError,
    AgcTemplate,
    ItemLane,
    LaneItem,
    Origin,
};

fn pool() -> AgcMempool<ModelCheck> {
    AgcMempool::new(ModelCheck::default())
}

fn coinbase(seed: u64) -> CoinbaseOutput {
    CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk")
}

/// The block a miner would make from `t`: the template's own body, its roots, a mined header.
fn block_of(s: &AgcChainState<ModelCheck>, t: &AgcTemplate) -> AgcBlock {
    let mut header = header_for(s, t.preview.note_root, t.preview.body_root);
    mine(&mut header, false);
    AgcBlock {
        header,
        body: AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
            coinbase: Some(t.coinbase),
            payments: t.payments.clone(),
            awards: t.items.awards.clone(),
            stage_actions: t.items.stage_actions.clone(),
            cancels: t.items.cancels.clone(),
            foundation_payments: t.items.foundation_payments.clone(),
            term_items: t.items.term_items.clone(),
            two_input_payments: t.two_input_payments.clone(),
        },
    }
}

fn reward_next(s: &AgcChainState<ModelCheck>) -> u128 {
    let tip = s.tip().unwrap().unwrap().height;
    u128::from(phase1_math::block_reward(s.record(tip).unwrap().unwrap().generated_after))
}

fn is_refused(e: &AgcMempoolError, reason_has: &str) -> bool {
    matches!(e, AgcMempoolError::ItemRefused(x) if x.to_string().contains(reason_has))
}

/// ⭐ **Mechanism 3 end to end, in process.** Round 1: two awards are admitted (a duplicate is refused as pending), the template carries
/// both, the block applies them. Round 2: a first sync and a cancellation of the second award. Round 3: a release. After every block the
/// lane is revalidated (what was mined leaves it), the miner is paid each item's fee, and a second node that applied the same blocks
/// holds the same bytes.
#[test]
fn an_award_a_sync_a_cancel_and_a_release_go_lane_to_template_to_block_to_state() {
    let key = &signer().0;
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut s, mut twin) = (awardable(d1.path()), awardable(d2.path()));
    arm(&mut s);
    arm(&mut twin);
    // Story 9.12: this test walks the lane to the state, not the first-release wait.
    relax_first_release(&mut s);
    relax_first_release(&mut twin);
    let mut lane = pool();

    let (award, k, c) = chained_award(&mut s, 11, 10 * COIN, key, 6);
    let second = signed_c(2, 5 * COIN, key);
    let c2 = second.terms.commitment;
    assert!(lane.submit_item(LaneItem::Award(award.clone()), &mut s).is_ok());
    assert!(lane.submit_item(LaneItem::Award(second.clone()), &mut s).is_ok());
    let dup = lane.submit_item(LaneItem::Award(award.clone()), &mut s).unwrap_err();
    assert!(matches!(dup, AgcMempoolError::ItemPending), "{dup:?}");
    // Before the award is mined nothing can sync, release or cancel it, and a bad signature never gets in.
    let early_sync = lane.submit_item(LaneItem::Stage(signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])), &mut s).unwrap_err();
    assert!(is_refused(&early_sync, "no live award"), "{early_sync:?}");
    let early_cancel = lane.submit_item(LaneItem::Cancel(cancel_of(&second, key)), &mut s).unwrap_err();
    assert!(matches!(early_cancel, AgcMempoolError::ItemRefused(_)), "{early_cancel:?}");
    let forged = signed_c(3, 5 * COIN, &TestKey::from_bytes(&[3; 32]));
    let e = lane.submit_item(LaneItem::Award(forged), &mut s).unwrap_err();
    assert!(is_refused(&e, "signature"), "{e:?}");
    assert_eq!(lane.lane().len(), 2, "only the two honest awards are held");
    let before = fingerprint(&s);

    // Round 1: the template carries both awards, the block applies them, the miner is paid both fees.
    let t = build_template(&lane, &mut s, &coinbase(70), 1_000).unwrap();
    assert_eq!((t.items.awards.len(), t.items.stage_actions.len(), t.items.cancels.len()), (2, 0, 0));
    assert!(t.degraded_after.is_none());
    assert_eq!(fingerprint(&s), before, "building a template and checking items change nothing");
    let (reward, fee) = (reward_next(&s), item_fee(&award) + item_fee(&second));
    let b1 = block_of(&s, &t);
    assert_eq!(s.apply_block(&b1).unwrap().coinbase_amount, reward + fee);
    twin.apply_block(&b1).unwrap();
    assert!(s.awards().unwrap().get(&c).unwrap().is_some() && s.awards().unwrap().get(&c2).unwrap().is_some());
    let dropped = lane.revalidate_items(&mut s).unwrap();
    assert_eq!((dropped.dropped_stale, lane.lane().len()), (2, 0), "what was mined leaves the lane");

    // Round 2: the first sync (binds the payee) and the cancellation of the second award.
    let net = |s: &AgcChainState<ModelCheck>| {
        let row = s.cities().unwrap().state(CITY).unwrap();
        row.encumbered_total - row.disencumbered_total
    };
    let encumbered = net(&s);
    let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32]);
    let cancel = cancel_of(&second, key);
    assert!(lane.submit_item(LaneItem::Stage(sync), &mut s).is_ok());
    assert!(lane.submit_item(LaneItem::Cancel(cancel.clone()), &mut s).is_ok());
    // The release cannot jump the queue: the award is not synced yet.
    let jump = lane.submit_item(LaneItem::Stage(StageAction::Release { c, k_i: k[2], bps: 2500 }), &mut s).unwrap_err();
    assert!(is_refused(&jump, "not been synced"), "{jump:?}");
    let t = build_template(&lane, &mut s, &coinbase(71), 1_000).unwrap();
    assert_eq!((t.items.awards.len(), t.items.stage_actions.len(), t.items.cancels.len()), (0, 1, 1));
    let b2 = block_of(&s, &t);
    s.apply_block(&b2).unwrap();
    twin.apply_block(&b2).unwrap();
    let stored = s.awards().unwrap().get(&c).unwrap().unwrap();
    assert_eq!(stored.chain.payee, Some([9; 32]));
    assert_eq!(net(&s), encumbered - 5 * COIN, "the cancellation released its award's encumbrance");
    assert_eq!(lane.revalidate_items(&mut s).unwrap().dropped_stale, 2);
    assert!(lane.lane().is_empty());

    // Round 3: the release pays the first tranche.
    let release = StageAction::Release { c, k_i: k[2], bps: 2500 };
    assert!(lane.submit_item(LaneItem::Stage(release), &mut s).is_ok());
    let t = build_template(&lane, &mut s, &coinbase(72), 1_000).unwrap();
    assert_eq!(t.items.stage_actions, vec![release]);
    let b3 = block_of(&s, &t);
    s.apply_block(&b3).unwrap();
    twin.apply_block(&b3).unwrap();
    let stored = s.awards().unwrap().get(&c).unwrap().unwrap();
    assert_eq!((stored.award.released, stored.award.progress_bps), (10 * COIN * 2500 / 10_000, 2500));
    lane.revalidate_items(&mut s).unwrap();
    assert!(lane.lane().is_empty());
    assert_eq!(fingerprint(&s), fingerprint(&twin), "a node that applied the same blocks holds the same bytes");
}

/// **One item that cannot be mined with the others does not stop the block.** Two awards are each valid alone but over the city's cap
/// together: the template judges them as the apply would, blames the second (`Item { kind: "award", index: 1 }`), drops it and carries
/// the first. After the block the lane re-judges the dropped one and finds it no longer fits.
#[test]
fn the_template_drops_the_item_the_state_blames_and_carries_the_rest() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path()); // an epoch-0 cap of 100 coins
    arm(&mut s);
    let mut lane = pool();
    let (a, b) = (signed_c(1, 60 * COIN, key), signed_c(2, 60 * COIN, key));
    lane.submit_item(LaneItem::Award(a.clone()), &mut s).expect("fits alone");
    lane.submit_item(LaneItem::Award(b), &mut s).expect("fits alone");
    let t = build_template(&lane, &mut s, &coinbase(80), 1_000).unwrap();
    assert_eq!(t.items.awards, vec![a], "the second is blamed and dropped; the first goes in");
    assert!(t.degraded_after.is_none(), "an item drop is not a degraded template");
    let block = block_of(&s, &t);
    s.apply_block(&block).expect("the block the template described applies");
    let r = lane.revalidate_items(&mut s).unwrap();
    assert_eq!((r.dropped_stale, lane.lane().len()), (2, 0), "the mined one and the one that no longer fits both leave");
}

/// A reorg that abandons a block offers its items back: after a rewind the same award is admitted again.
#[test]
fn items_of_an_abandoned_block_are_offered_back_after_a_rewind() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    let award = signed_c(1, 10 * COIN, key);
    lane.submit_item(LaneItem::Award(award.clone()), &mut s).unwrap();
    let t = build_template(&lane, &mut s, &coinbase(90), 1_000).unwrap();
    let block = block_of(&s, &t);
    s.apply_block(&block).unwrap();
    lane.revalidate_items(&mut s).unwrap();
    assert!(lane.lane().is_empty());
    let tip = s.tip().unwrap().unwrap().height;
    s.rewind_to(tip - 1).unwrap();
    arm(&mut s);
    let back = lane.readd_items(&mut s, &[block]).unwrap();
    assert_eq!((back.readded, back.skipped), (1, 0));
    assert_eq!(lane.lane().len(), 1);
    // And an item the new chain already holds is skipped, not an error.
    let t = build_template(&lane, &mut s, &coinbase(91), 1_000).unwrap();
    let again = block_of(&s, &t);
    s.apply_block(&again).unwrap();
    let back = lane.readd_items(&mut s, &[again]).unwrap();
    assert_eq!((back.readded, back.skipped), (0, 1));
}

/// ⛔ **The I-10 answer, as a test.** A sender who offers items that do not pass spends its own budget: past `ITEM_SENDER_BURST` the
/// next is `ItemOverBudget` and NOT checked, another sender is not starved, and nothing invalid is ever stored.
#[test]
fn a_sender_flooding_junk_items_runs_out_of_budget_and_stores_nothing() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    // Story 23.3: one stranger's signature (a hybrid signature costs about a second), carried onto each junk award: the Ed25519 half fails against the city's own
    // key either way, which is the refusal under test.
    let junk_base = signed_c(1, 10 * COIN, &TestKey::from_bytes(&[5; 32]));
    let junk = |n: u8| LaneItem::Award(SignedAward { terms: phase1_math::AwardTerms { commitment: canonical_c(n), ..junk_base.terms.clone() }, signature: junk_base.signature });
    let flooder = Origin::Peer(b"flooder".to_vec());
    for n in 0..ITEM_SENDER_BURST as u8 {
        let e = lane.submit_item_from(&flooder, junk(n + 1), &mut s, 0).unwrap_err();
        assert!(is_refused(&e, "signature"), "{e:?}");
    }
    let e = lane.submit_item_from(&flooder, junk(0x40), &mut s, 0).unwrap_err();
    assert!(matches!(e, AgcMempoolError::ItemOverBudget), "{e:?}");
    assert!(e.to_string().starts_with("ItemOverBudget") && !e.to_string().contains("proof"), "an item's reason, not a payment's: {e}");
    assert!(lane.lane().is_empty(), "nothing invalid is stored");
    let honest = Origin::Peer(b"honest".to_vec());
    assert!(lane.submit_item_from(&honest, LaneItem::Award(signed_c(0x41, 10 * COIN, key)), &mut s, 0).is_ok());
    // A lane's own refusals cost no budget: a pending slot is refused before a token is spent.
    for _ in 0..(ITEM_SENDER_BURST * 2) {
        let e = lane.submit_item_from(&honest, LaneItem::Award(signed_c(0x41, 10 * COIN, key)), &mut s, 0).unwrap_err();
        assert!(matches!(e, AgcMempoolError::ItemPending), "{e:?}");
    }
}

/// The host's route (`ChainModelDriver::submit_item`, what the gRPC method calls): the bytes go through the one wire decode first, a
/// verdict on the item is `Refused` with the state's own reason, and a sender past its budget is `Busy` (the item was NOT checked). The
/// host's key table is the frozen one, whose secret keys nobody holds, so only refusals can be shown here; the accepted path is the
/// pool-level test above.
#[test]
fn the_host_refuses_what_is_not_an_item_or_does_not_verify_and_budgets_the_sender() {
    let dir = tempfile::tempdir().unwrap();
    let rules = BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules");
    let host = ChainModelHost::start(NET, rules, dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    host.apply_genesis().expect("genesis");
    let wire = |a: &SignedAward| {
        let mut out = Vec::new();
        a.write_wire(&mut out);
        out
    };
    let sender = b"wallet".to_vec();
    // Not an item: a refusal from the one decode, nothing spent.
    for kind in [DrivenItemKind::Award, DrivenItemKind::StageAction, DrivenItemKind::Cancel, DrivenItemKind::Foundation] {
        let from = if kind == DrivenItemKind::Foundation { b"director".to_vec() } else { sender.clone() };
        let e = host.submit_item(kind, vec![1, 2, 3], from).unwrap_err();
        assert!(matches!(e, PaymentSubmitError::Refused(_)), "{e:?}");
    }
    // Story 8.7d (D-206): kind 5 through the REAL host. A whole Foundation payment signed by no signer (the genesis signer is a placeholder
    // whose private half nobody knows) is the account's own verdict, verbatim, never stored; a byte over its wire form is not one payment.
    let fp = crate::chain_storage::foundation::FoundationPayment {
        seq: 0,
        amount: COIN as u64,
        pk: small(5),
        tag_field: tag(5),
        purpose: b"Lagos translation of the wallet guide".to_vec(),
        fee: 0,
        expiry_height: 10_000,
        signatures: vec![(0, [7; phase1_math::HYBRID_SIGNATURE_BYTES])],
    };
    let mut fp = fp;
    fp.fee = u64::try_from(fp.fee_floor()).unwrap();
    let mut fwire = Vec::new();
    fp.write_wire(&mut fwire);
    match host.submit_item(DrivenItemKind::Foundation, fwire.clone(), b"director".to_vec()) {
        Err(PaymentSubmitError::Refused(why)) => assert!(why.contains("signature"), "{why}"),
        other => panic!("expected the account's refusal, got {other:?}"),
    }
    fwire.push(0);
    assert!(matches!(host.submit_item(DrivenItemKind::Foundation, fwire, b"director".to_vec()), Err(PaymentSubmitError::Refused(_))));

    // An item with a byte left over is not one item.
    let junk_base = signed_c(1, 10 * COIN, &TestKey::from_bytes(&[5; 32]));
    let mut long = wire(&junk_base);
    long.push(0);
    assert!(matches!(host.submit_item(DrivenItemKind::Award, long, sender.clone()), Err(PaymentSubmitError::Refused(_))));
    // Whole but signed by no city key: the state's own reason, verbatim.
    let junk = |n: u8| wire(&SignedAward { terms: phase1_math::AwardTerms { commitment: canonical_c(n), ..junk_base.terms.clone() }, signature: junk_base.signature });
    match host.submit_item(DrivenItemKind::Award, junk(2), sender.clone()) {
        Err(PaymentSubmitError::Refused(why)) => assert!(why.contains("signature"), "{why}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
    // The budget: the sender has spent 1 check on the item above; the rest of its burst is refused on the merits, then `Busy` and no
    // check. The host reads the wall clock, which refills a token every 200 ms (`ITEM_SENDER_REFILL_PER_SEC` is 5 since Story 23.3), so the test does not assume how fast the checks run:
    // it asserts the sender gets AT LEAST the rest of its burst checked and is then cut off, within a bounded number of offers.
    let (mut refused, mut busy) = (0u64, false);
    for n in 0..(4 * ITEM_SENDER_BURST) as u8 {
        match host.submit_item(DrivenItemKind::Award, junk(n.wrapping_add(3)), sender.clone()) {
            Err(PaymentSubmitError::Refused(_)) => refused += 1,
            Err(PaymentSubmitError::Busy(_)) => {
                busy = true;
                break;
            },
            other => panic!("expected a refusal or Busy, got {other:?}"),
        }
    }
    assert!(busy, "a sender past its budget is cut off ({refused} refusals, none Busy)");
    assert!(refused >= ITEM_SENDER_BURST - 1, "the whole burst is checked before Busy: {refused}");
    // The template is still a coinbase-only one: the lane holds nothing invalid.
    let t = host.build_template(coinbase_wire(), 1_000).expect("a template");
    let block = AgcBlock::from_bytes(&t.block_bytes).expect("decodes");
    assert!(block.body.awards.is_empty() && block.body.stage_actions.is_empty() && block.body.cancels.is_empty());
}

fn coinbase_wire() -> Vec<u8> {
    let mut v = small(7).to_vec();
    v.extend_from_slice(&tag(7));
    v
}

/// An entry older than `LANE_MAX_AGE_BLOCKS` leaves on the next revalidation (the age is checked before the item is judged again).
#[test]
fn an_item_older_than_the_age_bound_leaves_the_lane() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    lane.submit_item(LaneItem::Award(signed_c(1, 10 * COIN, key)), &mut s).unwrap();
    extend(&mut s, LANE_MAX_AGE_BLOCKS + 1, 1_000);
    arm(&mut s);
    let r = lane.revalidate_items(&mut s).unwrap();
    assert_eq!((r.dropped_aged, r.dropped_stale, lane.lane().len()), (1, 0, 0));
}

/// The lane is bounded and evicts the OLDEST.
#[test]
fn a_full_lane_evicts_the_oldest() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    let one = LaneItem::Award(signed_c(1, 10 * COIN, key)).wire_len();
    lane.set_lane_for_test(ItemLane::with_limits(one * 2, 100));
    for n in 1..=3u8 {
        lane.submit_item(LaneItem::Award(signed_c(n, 10 * COIN, key)), &mut s).unwrap();
    }
    assert_eq!(lane.lane().len(), 2);
    assert!(!lane.lane().contains(&LaneItem::Award(signed_c(1, 10 * COIN, key)).key()), "the first, the oldest, was evicted");
    assert!(lane.lane().contains(&LaneItem::Award(signed_c(3, 10 * COIN, key)).key()));
}

// ---- the template's blame, fallback and bound; the error mapping --------------------------------------------------------------

/// A state at height 3 with two registered awards A and B (chained, so both can sync) whose city has exactly `headroom` of the
/// epoch cap left: one item whose fee is at most `headroom` fits alone, two together do not.
fn two_awards_with_headroom(
    dir: &std::path::Path,
    headroom: u128,
) -> (AgcChainState<ModelCheck>, (SignedAward, Vec<Field>, [u8; 32]), (SignedAward, Vec<Field>, [u8; 32])) {
    two_awards_with_headroom_holding(dir, headroom, 1_000 * COIN)
}

/// The same, with the city holding `demurrage` of collected demurrage. At 100 coins the awards leave `available` = `headroom`, so
/// R-14 (not the cap) is what bounds a stage action's fee (D-205, Story 9.11: a sync's and a release's fee are outside the cap).
fn two_awards_with_headroom_holding(
    dir: &std::path::Path,
    headroom: u128,
    demurrage: u128,
) -> (AgcChainState<ModelCheck>, (SignedAward, Vec<Field>, [u8; 32]), (SignedAward, Vec<Field>, [u8; 32])) {
    let key = &signer().0;
    let mut s = awardable_with(dir, demurrage, 100 * COIN); // an epoch-0 cap of 100 coins
    arm(&mut s);
    let a = chained_award(&mut s, 31, 40 * COIN, key, 6);
    let fee = item_fee(&a.0);
    let b = chained_award(&mut s, 32, 100 * COIN - 40 * COIN - 2 * fee - headroom, key, 6);
    let block = build(&mut s, Build::new(Vec::new(), 60).with_items(vec![a.0.clone(), b.0.clone()], vec![]));
    s.apply_block(&block).expect("both awards fit the cap");
    (s, a, b)
}

/// A stage action that is valid alone but not with another (the city's `available` has room for one fee: R-14) is the one the state blames at
/// `stage action 1`: the template drops it and carries the first.
#[test]
fn the_template_drops_a_blamed_stage_action() {
    let dir = tempfile::tempdir().unwrap();
    let fee = item_fee(&signed_sync(&crate::chain_storage::chain_binding::test_genesis(), [0; 32], &[1; 32], [0; 32]));
    let (mut s, a, b) = two_awards_with_headroom_holding(dir.path(), fee + fee / 2, 100 * COIN);
    let mut lane = pool();
    let (sa, sb) = (signed_sync(&crate::chain_storage::chain_binding::test_genesis(), a.2, &a.1[1], [9; 32]), signed_sync(&crate::chain_storage::chain_binding::test_genesis(), b.2, &b.1[1], [8; 32]));
    lane.submit_item(LaneItem::Stage(sa), &mut s).expect("fits alone");
    lane.submit_item(LaneItem::Stage(sb), &mut s).expect("fits alone");
    let t = build_template(&lane, &mut s, &coinbase(81), 1_000).unwrap();
    assert_eq!(t.items.stage_actions, vec![sa], "the second sync is blamed and dropped");
    assert!(t.degraded_after.is_none());
    s.apply_block(&block_of(&s, &t)).expect("the block the template described applies");
}

/// The same for a cancellation, as it was: since D-829 (Story 17.14) a cancel's fee is outside the cap, so the cap no longer blames a
/// cancellation (it did, under DW-344, when the headroom left was one and a half fees). Both cancels stay in the template and apply.
#[test]
fn the_template_keeps_both_cancellations_the_cap_no_longer_blames_one() {
    let dir = tempfile::tempdir().unwrap();
    let key = &signer().0;
    let probe = SignedCancel { terms: phase1_math::CancelTerms { code: [0; 32], city: CITY, commitment: [0; 32] }, signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES] };
    let fee = item_fee(&probe);
    let (mut s, a, b) = two_awards_with_headroom(dir.path(), fee + fee / 2);
    let mut lane = pool();
    let (ca, cb) = (cancel_of(&a.0, key), cancel_of(&b.0, key));
    lane.submit_item(LaneItem::Cancel(ca.clone()), &mut s).expect("fits alone");
    lane.submit_item(LaneItem::Cancel(cb.clone()), &mut s).expect("fits alone");
    let t = build_template(&lane, &mut s, &coinbase(82), 1_000).unwrap();
    assert_eq!(t.items.cancels, vec![ca, cb], "the cap no longer blames the second cancellation (D-829)");
    s.apply_block(&block_of(&s, &t)).expect("applies");
}

/// ⭐ **An item can never cost the block its payments.** (b) When the refusal is the items' and no payment is blamed, the payments are
/// kept and the template does not degrade, whatever the item bound; (c) a refusal that is not one item's (here the entitlement check,
/// `Item { kind: "items" }`, which blames no index) clears the items and the build goes on, rather than erroring the template while
/// the lane holds items. And the item-drop bound is honoured: past it the items are CUT to the prefix the refused pass accepted (not
/// cleared: every one of them passes the lane's check alone, so a cleared set would come back and be refused every block), and the
/// payments stay.
#[test]
fn an_item_refusal_clears_the_items_and_never_drops_payments_or_degrades() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    let root = root_now(&s);
    lane.submit(payment(1, root), &s).expect("a payment");
    let (a, b, c) = (signed_c(1, 60 * COIN, key), signed_c(2, 60 * COIN, key), signed_c(3, 60 * COIN, key));
    for x in [&a, &b, &c] {
        lane.submit_item(LaneItem::Award(x.clone()), &mut s).expect("fits alone");
    }

    // The default bound: b and c are blamed one after the other and dropped; the payment stays.
    let t = build_template(&lane, &mut s, &coinbase(83), 1_000).unwrap();
    assert_eq!((t.items.awards.clone(), t.payments.len(), t.degraded_after), (vec![a.clone()], 1, None));

    // The bound reached (one drop allowed, two blamed): the set is cut to what was accepted before the second blame, the payment
    // stays, the template is not degraded. With NO drop allowed the cut alone still mines the head, so the lane always moves on.
    let t = build_template_bounded(&lane, &mut s, &coinbase(84), 1_000, 0).unwrap();
    assert_eq!(
        (t.items.awards.clone(), t.payments.len(), t.degraded_after),
        (vec![a.clone()], 1, None),
        "no drop allowed: the items are cut to the head the refused pass accepted"
    );
    // Bound 1 with ONE blame in the template (c is refused by the per-city limit before the cap since Story 1.25, so only b is blamed): a cut equals a
    // drop here. The two-blame cut at bound 1 is the next block of this test, on two cities (DW-895).
    let t = build_template_bounded(&lane, &mut s, &coinbase(84), 1_000, 1).unwrap();
    assert_eq!(t.items.awards, vec![a.clone()], "one blame at bound 1: dropped, the head stays");
    assert_eq!((t.payments.len(), t.degraded_after), (1, None), "and the payment is kept, undegraded");
    s.apply_block(&block_of(&s, &t)).expect("applies");
    // And the lane moves on: the mined award and the two that no longer fit the cap all leave it.
    assert_eq!(lane.revalidate_items(&mut s).unwrap().dropped_stale, 3);

    // (b2) DW-895: TWO INDEPENDENT blames in one template, at bound 1 (one drop allowed): "cut, not clear, at the bound". City 5 holds a (60) and b (60);
    // city 6, with its own key, holds d (60) and e (60). b and e each fit alone and not beside their city's first, so b is blamed (dropped: the one
    // drop allowed) and then e is blamed with the bound reached: the set is CUT to the prefix accepted before e, [a, d], not cleared to [], and
    // the payment stays.
    let dir2 = tempfile::tempdir().unwrap();
    let mut s3 = awardable_two_cities(dir2.path());
    arm_both(&mut s3);
    let mut lane3 = pool();
    lane3.submit(payment(3, root_now(&s3)), &s3).expect("a payment");
    let (a, b) = (signed_c(1, 60 * COIN, &signer().0), signed_c(2, 60 * COIN, &signer().0));
    let (d, e) = (signed_city_2(3, 60 * COIN), signed_city_2(4, 60 * COIN));
    for x in [&a, &b, &d, &e] {
        lane3.submit_item(LaneItem::Award(x.clone()), &mut s3).expect("fits alone");
    }
    let t = build_template_bounded(&lane3, &mut s3, &coinbase(84), 1_000, 1).unwrap();
    assert_eq!(t.items.awards, vec![a.clone(), d.clone()], "two blames at bound 1: cut to the prefix before the second blame, not cleared");
    assert_eq!((t.payments.len(), t.degraded_after), (1, None), "and the payment is kept, undegraded");
    let t0 = build_template_bounded(&lane3, &mut s3, &coinbase(84), 1_000, 0).unwrap();
    assert_eq!(t0.items.awards, vec![a], "at bound 0 the first blame (b) cuts: only the head mines");

    // (c) An error that blames no item (the entitlement check): the items go, the payment stays, the template is built.
    let mut s2 = awardable(tempfile::tempdir().unwrap().path());
    arm(&mut s2);
    let mut lane2 = pool();
    lane2.submit(payment(2, root_now(&s2)), &s2).unwrap();
    lane2.submit_item(LaneItem::Award(signed_c(1, 10 * COIN, key)), &mut s2).unwrap();
    s2.hooks.break_entitlement_in_judge = Some((CITY, 1_000_000 * COIN));
    let e = s2.preview_body(&block_of_items(&lane2), 1_000).expect_err("the hook makes the items' mint exceed the entitlement");
    assert!(matches!(e, AgcStateError::Item { kind: "items", .. }), "{e:?}");
    let t = build_template(&lane2, &mut s2, &coinbase(85), 1_000).expect("the template is still built");
    assert!(t.items.is_empty() && t.payments.len() == 1 && t.degraded_after.is_none());
}

fn block_of_items(p: &AgcMempool<ModelCheck>) -> AgcBlockBody {
    let sel = p.lane().select_for_block(usize::MAX);
    AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(), coinbase: Some(coinbase(1)), payments: Vec::new(), awards: sel.awards, stage_actions: sel.stage_actions, cancels: sel.cancels, foundation_payments: Vec::new(), term_items: Vec::new(), two_input_payments: Vec::new() }
}

/// (a) Every item refusal the pool can give maps to the intended driver answer, none to a catch-all: a rule's refusal, a pending slot
/// and an oversize item are verdicts on the item (`Refused`, with the state's own reason where there is one); the sender's spent budget
/// is `Busy` (not a verdict); a node-side failure is the node's (`Driver`).
#[test]
fn every_item_refusal_maps_to_its_own_driver_answer() {
    use crate::chain_storage::agc_selector::payment_submit_error;
    let rule = AgcStateError::Item { kind: "award", index: 0, reason: "duplicate C" };
    let text = rule.to_string();
    assert!(matches!(payment_submit_error(AgcMempoolError::ItemRefused(rule)), PaymentSubmitError::Refused(r) if r == text));
    assert!(matches!(payment_submit_error(AgcMempoolError::ItemPending), PaymentSubmitError::Refused(r) if r.starts_with("ItemPending")));
    assert!(matches!(payment_submit_error(AgcMempoolError::ItemTooLarge), PaymentSubmitError::Refused(r) if r.starts_with("ItemTooLarge")));
    assert!(matches!(payment_submit_error(AgcMempoolError::ItemOverBudget), PaymentSubmitError::Busy(r) if r.starts_with("ItemOverBudget")));
    assert!(matches!(payment_submit_error(AgcMempoolError::State(AgcStateError::NotInitialised)), PaymentSubmitError::Driver(_)));
}

/// **The item-drop bound tells a drop from a cut.** Awards a (60) and b (60) and a first sync are each valid alone; b does not fit beside a,
/// the sync does. With drops allowed b is dropped and the template carries a AND the sync; with none allowed the first refusal (b) cuts the set
/// to a, and the sync (after b in block order) waits for the next block.
/// ⭐ Story 1.25: the item after b was a THIRD award of the same city (10); `MAX_AWARDS_PER_CITY_PER_BLOCK` is 2 since the 60 s target (4 at 120 s), so a
/// third award of one city cannot ride the block and the item after the blamed one is now another KIND, a stage action, which follows the awards in
/// block order exactly as the third award followed b in the list.
#[test]
fn a_drop_keeps_the_items_after_the_blamed_one_and_a_cut_does_not() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path()); // an epoch-0 cap of 100 coins
    arm(&mut s);
    assert!(phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK >= 2, "a and b ride one block");
    // An award registered first (10 of the cap), whose first sync is the item that comes after the awards.
    let (x, k, cx) = chained_award(&mut s, 12, 10 * COIN, key, 6);
    let registered = build(&mut s, Build::new(Vec::new(), 61).with_items(vec![x], vec![]));
    s.apply_block(&registered).expect("the award registers");
    let mut lane = pool();
    let (a, b) = (signed_c(1, 60 * COIN, key), signed_c(2, 60 * COIN, key));
    let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), cx, &k[1], [9; 32]);
    for item in [LaneItem::Award(a.clone()), LaneItem::Award(b), LaneItem::Stage(sync.clone())] {
        lane.submit_item(item, &mut s).expect("fits alone");
    }
    let dropped = build_template_bounded(&lane, &mut s, &coinbase(86), 1_000, 1).unwrap();
    assert_eq!(
        (dropped.items.awards, dropped.items.stage_actions),
        (vec![a.clone()], vec![sync]),
        "b is dropped and the item after it still goes in"
    );
    let cut = build_template_bounded(&lane, &mut s, &coinbase(86), 1_000, 0).unwrap();
    assert_eq!((cut.items.awards, cut.items.stage_actions.is_empty()), (vec![a], true), "at the bound the set is cut before b, so the sync waits");
}

/// A stage action admitted through the lane is filed under its AWARD's city (read from the award row), which the per-city selection
/// counts.
#[test]
fn a_stage_action_is_filed_under_its_awards_city() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let (award, k, c) = chained_award(&mut s, 12, 10 * COIN, key, 6);
    let block = build(&mut s, Build::new(Vec::new(), 61).with_items(vec![award], vec![]));
    s.apply_block(&block).expect("the award registers");
    let mut lane = pool();
    lane.submit_item(LaneItem::Stage(signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], [9; 32])), &mut s).expect("the award is live");
    let entries = lane.lane().snapshot();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].1.city, CITY, "the award's city (5), not a default");
}

/// **Revalidation goes on past a node-side failure.** Three mined items are pending; the first check fails as the node's own error:
/// the other two are still judged and dropped, the failed one is kept (no verdict on it), and the failure is returned.
/// ⭐ Story 1.25: the three were three awards of one city; `MAX_AWARDS_PER_CITY_PER_BLOCK` is 2 since the 60 s target (4 at 120 s), so the third item is a
/// first sync (of an award registered before), which rides the same block as the two awards.
#[test]
fn revalidation_goes_on_past_a_node_failure() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    assert!(phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK >= 2, "the two awards ride one block");
    let (x, k, cx) = chained_award(&mut s, 12, 10 * COIN, key, 6);
    let registered = build(&mut s, Build::new(Vec::new(), 61).with_items(vec![x], vec![]));
    s.apply_block(&registered).expect("the award registers");
    let mut lane = pool();
    for n in 1..=2 {
        lane.submit_item(LaneItem::Award(signed_c(n, 10 * COIN, key)), &mut s).unwrap();
    }
    lane.submit_item(LaneItem::Stage(signed_sync(&crate::chain_storage::chain_binding::test_genesis(), cx, &k[1], [9; 32])), &mut s).unwrap();
    let t = build_template(&lane, &mut s, &coinbase(87), 1_000).unwrap();
    assert_eq!((t.items.awards.len(), t.items.stage_actions.len()), (2, 1), "all three ride the block");
    s.apply_block(&block_of(&s, &t)).unwrap();
    s.hooks.check_items_calls = 0;
    s.hooks.fail_check_items_call = Some(0);
    let e = lane.revalidate_items(&mut s).unwrap_err();
    assert!(matches!(e, AgcMempoolError::State(_)), "{e:?}");
    assert_eq!(lane.lane().len(), 1, "the two after the failure were judged stale and dropped");
    assert_eq!(s.hooks.check_items_calls, 3, "every entry was checked");
}

/// **The re-add after a reorg, from bytes:** an abandoned block that does not decode is counted and skipped, the one that does is
/// offered back, and a node-side failure on one item does not stop the rest (it is returned at the end).
#[test]
fn abandoned_blocks_as_bytes_are_offered_back_and_one_that_does_not_decode_is_skipped() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    for n in 1..=2 {
        lane.submit_item(LaneItem::Award(signed_c(n, 10 * COIN, key)), &mut s).unwrap();
    }
    let t = build_template(&lane, &mut s, &coinbase(88), 1_000).unwrap();
    let block = block_of(&s, &t);
    s.apply_block(&block).unwrap();
    lane.revalidate_items(&mut s).unwrap();
    assert!(lane.lane().is_empty());
    let tip = s.tip().unwrap().unwrap().height;
    s.rewind_to(tip - 1).unwrap();
    arm(&mut s);
    let bytes = vec![block.to_bytes().unwrap(), vec![0xff; 7]];
    // The first item's check fails as the node's own error: the second is still offered back, and the failure is returned.
    s.hooks.check_items_calls = 0;
    s.hooks.fail_check_items_call = Some(0);
    let e = lane.readd_items_bytes(&mut s, &bytes).unwrap_err();
    assert!(matches!(e, AgcMempoolError::State(_)), "{e:?}");
    assert_eq!(lane.lane().len(), 1, "the item after the failure was offered back");
    s.hooks.fail_check_items_call = None;
    let back = lane.readd_items_bytes(&mut s, &bytes).unwrap();
    assert_eq!((back.readded, back.skipped, back.undecodable_blocks, back.truncated), (1, 1, 1, false));
    assert_eq!(lane.lane().len(), 2);
}

/// A sender is not charged when no check can run.
#[test]
fn a_sender_is_not_charged_without_a_tip() {
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    lane.submit_item(LaneItem::Award(signed_c(1, 10 * COIN, key)), &mut s).unwrap();
    // A fresh state with no genesis has no tip: the peer's token is not spent.
    let mut bare = reopen(tempfile::tempdir().unwrap().path());
    let peer = Origin::Peer(b"p".to_vec());
    for _ in 0..(ITEM_SENDER_BURST * 2) {
        let e = lane.submit_item_from(&peer, LaneItem::Award(signed_c(2, 10 * COIN, key)), &mut bare, 0).unwrap_err();
        assert!(matches!(e, AgcMempoolError::State(_)), "never OverBudget while no check can run: {e:?}");
    }
    assert!(lane.lane().budget().tracked_senders() == 0, "no budget was touched");
}

/// **Story 9.9 (DW-377, D-138): a city holds at most its quota of the lane**, so one city's key holder cannot fill every node's lane. The
/// item over the quota is refused as `ItemCityFull` BEFORE a check budget is spent, nothing already held is evicted for it, and another
/// city's room is untouched.
#[test]
fn a_city_over_its_quota_is_refused_and_evicts_nobody() {
    use crate::agc_service::item_lane::LANE_MAX_ITEMS_PER_CITY;
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    lane.set_lane_for_test(ItemLane::new().with_city_quota(2));
    let peer = Origin::Peer(b"p".to_vec());
    for n in 1..=2u8 {
        lane.submit_item_from(&peer, LaneItem::Award(signed_c(n, 10 * COIN, key)), &mut s, 0).expect("within the quota");
    }
    let held = lane.lane().len();
    let e = lane.submit_item_from(&peer, LaneItem::Award(signed_c(3, 10 * COIN, key)), &mut s, 0).unwrap_err();
    assert!(matches!(e, AgcMempoolError::ItemCityFull), "{e:?}");
    assert_eq!(lane.lane().len(), held, "nothing was evicted to make room");
    assert!(lane.lane().contains(&LaneItem::Award(signed_c(1, 10 * COIN, key)).key()), "the oldest is still there");
    assert_eq!(lane.lane().budget().tracked_senders(), 1);
    // The refusal is a verdict on the item, not the sender's budget.
    assert!(matches!(
        crate::chain_storage::agc_selector::payment_submit_error(e),
        PaymentSubmitError::Refused(r) if r.starts_with("ItemCityFull")
    ));
    assert_eq!(lane.lane().held_by_city(signed_c(1, 10 * COIN, key).terms.city), 2);
    assert_eq!(LANE_MAX_ITEMS_PER_CITY * 8, crate::agc_service::item_lane::LANE_MAX_ITEMS, "eight cities fill the lane");
}
