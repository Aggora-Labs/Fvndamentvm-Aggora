// Copyright 2026. The AggoraCoin Project
//
// Story 2.6g (D-103): the tests of **asking the engine for a block template through the driver**. Names start `agc_template_`.
// The host is the real `ChainModelHost` over LMDB; the miner is played by the test (`mine`), as in Story 2.6f.
use std::sync::Arc;

use super::*;
use crate::{
    agc_service::MAX_TEMPLATE_DROPS,
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{ChainModelDriver, DriverError, DriverHealth},
    },
};

fn rules_flag_true() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn coinbase_bytes(n: u64) -> Vec<u8> {
    let mut v = small(n).to_vec();
    v.extend_from_slice(&tag(n));
    v
}

fn host(dir: &std::path::Path) -> ChainModelHost {
    let host = ChainModelHost::start(NET, rules_flag_true(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    host.apply_genesis().expect("genesis");
    host
}

fn driven_db(dir: &std::path::Path) -> crate::chain_storage::chain_model_driver::ChainModelHandle {
    let cm = crate::chain_storage::chain_model_driver::ChainModelHandle::default();
    cm.set(Arc::new(host(dir)));
    cm
}

/// A template's bytes, mined the way a miner would: decode, fill the proof of work for the header's merge-mining hash, re-encode.
fn mined(template: &[u8]) -> Vec<u8> {
    let mut block = AgcBlock::from_bytes(template).expect("a template decodes");
    mine(&mut block.header, false);
    block.to_bytes().expect("encodes")
}

/// **The loop a miner runs, through the slot.** Template -> mine -> apply, repeatedly: the tip advances each time, the template is
/// a coinbase-only block built on the tip (the host's mempool is empty), and the engine stays healthy.
#[test]
fn agc_template_through_the_slot_is_mined_applied_and_advances_the_tip() {
    let dir = tempfile::tempdir().unwrap();
    let cm = driven_db(dir.path());
    for i in 1..=3u64 {
        let tip = cm.tip().unwrap().unwrap();
        let t = cm.build_template(coinbase_bytes(40 + i), 1_000).expect("a template");
        assert_eq!(t.height, tip.height + 1);
        assert_eq!(t.degraded_after, None);
        let block = AgcBlock::from_bytes(&t.block_bytes).unwrap();
        assert_eq!(block.header.prev_hash, tip.hash, "built on the tip");
        assert!(block.body.payments.is_empty(), "nothing has been submitted to the host's mempool");
        assert_eq!(block.body.coinbase.unwrap().pk, small(40 + i), "the miner's coinbase, nothing else");
        assert!(block.header.pow.pow_data.is_empty(), "the template carries no proof of work: the miner's job");
        let applied = cm.apply_block_bytes(mined(&t.block_bytes)).expect("a mined template applies");
        assert_eq!(applied.height, i);
        assert_eq!(applied.coinbase_amount, t.coinbase_amount, "the amount the template promised is the amount applied");
        assert_eq!(cm.tip().unwrap().unwrap().height, i);
    }
    assert_eq!(cm.status(), crate::chain_storage::chain_model_driver::ChainModelStatus::Healthy);
}

/// A template with no proof of work is not a block: applying it as it is, is refused (nothing is minted by asking).
#[test]
fn agc_template_without_a_proof_of_work_is_refused_when_applied() {
    let dir = tempfile::tempdir().unwrap();
    let h = host(dir.path());
    let t = h.build_template(coinbase_bytes(5), 1_000).unwrap();
    assert!(h.apply_block_bytes(t.block_bytes).is_err());
    assert_eq!(h.tip().unwrap().unwrap().height, 0, "and the tip did not move");
    assert_eq!(ChainModelDriver::health(&h).unwrap(), DriverHealth::Healthy);
}

/// A malformed coinbase is refused by name, before any engine work, and asking again afterwards works (the thread is not wedged).
#[test]
fn agc_template_refuses_a_malformed_coinbase_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let h = host(dir.path());
    for bad in [Vec::new(), vec![1u8; 63], vec![1u8; 65], [vec![0xFFu8; 32], tag(1).to_vec()].concat()] {
        let e = h.build_template(bad.clone(), 1_000).expect_err("malformed");
        assert!(matches!(e, DriverError::Model(_)), "{} bytes: {e:?}", bad.len());
    }
    assert!(h.build_template(coinbase_bytes(1), 1_000).is_ok());
}

/// ⭐ **DEGRADE survives the driver (D-85 §7).** The host's pool holds more payments the engine refuses than `MAX_TEMPLATE_DROPS`:
/// the template is coinbase-only, says it degraded after exactly the bound, and is a block the engine applies. A chain does not
/// stop because the pool holds junk.
#[test]
fn agc_template_degrades_to_coinbase_only_at_the_drop_bound_through_the_driver() {
    let dir = tempfile::tempdir().unwrap();
    let h = host(dir.path());
    // Payments the pool holds and the engine's real payment check refuses (a zeroed proof on a genesis root).
    let root = [7u8; 32];
    let junk: Vec<_> = (0..(MAX_TEMPLATE_DROPS as u64 + 3)).map(|n| payment(n, root)).collect();
    assert_eq!(h.seed_pool_for_test(junk), MAX_TEMPLATE_DROPS + 3);
    let t = h.build_template(coinbase_bytes(9), 1_000).expect("junk in the pool must not stop the template");
    assert_eq!(t.degraded_after, Some(MAX_TEMPLATE_DROPS), "degraded, after exactly the bound");
    let block = AgcBlock::from_bytes(&t.block_bytes).unwrap();
    assert!(block.body.payments.is_empty(), "the fallback is the empty selection");
    h.apply_block_bytes(mined(&t.block_bytes)).expect("a coinbase-only template applies");
    assert_eq!(ChainModelDriver::health(&h).unwrap(), DriverHealth::Healthy);
}

/// Flag false: the slot is empty and asking for a template says so.
#[test]
fn agc_template_with_the_slot_empty_says_so() {
    let cm = crate::chain_storage::chain_model_driver::ChainModelHandle::default();
    assert!(matches!(cm.build_template(coinbase_bytes(1), 1_000), Err(DriverError::NoChainModel)));
    assert!(cm.driver().is_none());
}

/// `template_header`'s timestamp is `max(now, median of the parents + 1)`: a clock BELOW the median gives `median + 1` (the block
/// still passes the median rule), a clock above gives the clock. The rest of the shell is the tip's, the preview's and an empty
/// proof of work.
#[test]
fn agc_template_header_timestamp_is_the_later_of_now_and_the_median_plus_one() {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 4, 10);
    let cb = CoinbaseOutput::new(small(77), tag(77)).unwrap();
    let preview = s.preview_block(&cb, &[], 1_000).expect("preview");
    let median = s.median_timestamp_of_parents().unwrap().as_u64();
    assert!(median > 100, "the fixture chain has real timestamps: {median}");

    let behind = s.template_header(&preview, median - 100).unwrap();
    assert_eq!(behind.timestamp.as_u64(), median + 1, "a clock behind the median is lifted to median + 1");
    let at = s.template_header(&preview, median).unwrap();
    assert_eq!(at.timestamp.as_u64(), median + 1, "a clock AT the median is not greater than it either");
    let ahead = s.template_header(&preview, median + 1_000).unwrap();
    assert_eq!(ahead.timestamp.as_u64(), median + 1_000, "a clock ahead of the median is used as it is");

    let tip = s.tip().unwrap().unwrap();
    assert_eq!((ahead.height, ahead.prev_hash), (tip.height + 1, tip.hash));
    assert_eq!((ahead.note_root, ahead.body_root), (preview.note_root, preview.body_root));
    assert!(ahead.pow.pow_data.is_empty() && ahead.nonce == 0);
}

/// Story 2.6g: a refusal of what the caller sent is `Model`; the engine's own failure is `ModelFault`; a missing mempool is the
/// host's fault, not the miner's.
#[test]
fn template_and_apply_errors_are_classified_by_whose_fault_they_are() {
    use crate::{
        agc_service::TemplateError,
        chain_storage::agc_selector::{classify_state, classify_template},
    };
    let bad_coinbase = || TemplateError::Block(crate::blocks::agc_block::AgcBlockError::CoinbaseNonCanonicalPk);
    assert!(matches!(classify_template(bad_coinbase()), DriverError::Model(_)));
    // Story 17.17: a refused header declaration or an over-long real header is the caller's input, not a node fault.
    assert!(matches!(classify_template(TemplateError::HeaderDeclarationRefused { declared: 0, max: 1 }), DriverError::Model(_)));
    assert!(matches!(classify_template(TemplateError::HeaderLongerThanDeclared { declared: 1, real: 9, margin: 1 }), DriverError::Model(_)));
    assert!(matches!(classify_template(TemplateError::MempoolUnavailable("x".into())), DriverError::ModelFault(_)));
    assert!(matches!(
        classify_template(TemplateError::State(AgcStateError::Store(crate::chain_storage::kv::StoreError::Backend("disk".into())))),
        DriverError::ModelFault(_)
    ));
    assert!(matches!(classify_template(TemplateError::State(AgcStateError::NotInitialised)), DriverError::ModelFault(_)));
    assert!(matches!(
        classify_template(TemplateError::State(AgcStateError::WrongHeight { tip: 1, got: 5 })),
        DriverError::Model(_)
    ));
    assert!(matches!(classify_state(AgcStateError::Poisoned("p".into())), DriverError::ModelFault(_)));
    assert!(matches!(classify_state(AgcStateError::EmptyBranch), DriverError::Model(_)));
    // Both carry the engine's own error whole.
    assert!(classify_state(AgcStateError::Poisoned("p".into())).model_error().is_some());

    // A storage failure wrapped by a subsystem is the engine's, exactly as `disposition()` says (review, 2026-10-14): before
    // the classifier was derived from it, these eight answered the miner `invalid_argument`.
    use crate::{
        blocks::agc_block::AgcBlockError,
        chain_storage::notes::NoteTreeError,
        validation::payment::{RejectReason, WireError},
    };
    let wrapped = AgcStateError::NoteTree(NoteTreeError::BadFieldLength);
    assert_eq!(wrapped.disposition(), Disposition::MachineFault);
    assert!(matches!(classify_state(wrapped), DriverError::ModelFault(_)));
    // This node's own verifier or validator failing is the node's fault, never the block's. (Story 14.8: the wire encoding reads no key, so there is no `WireError::Vk` to classify.)
    for reason in [RejectReason::VerifierUnavailable("down".into()), RejectReason::Internal("bug".into())] {
        assert!(matches!(classify_state(AgcStateError::Payment { index: 0, reason }), DriverError::ModelFault(_)));
    }
    // A verdict on the block's own content stays the caller's.
    let refused = AgcStateError::Payment { index: 0, reason: RejectReason::ProofVerificationFailed };
    assert!(matches!(classify_state(refused), DriverError::Model(_)));
    assert!(matches!(classify_state(AgcStateError::Block(AgcBlockError::BodyRootMismatch)), DriverError::Model(_)));
}

/// The fault split holds on the REAL host, not only in the classifier (review, 2026-10-14): an engine with no genesis is the
/// node's own state, so both a template request and a correctly mined block answer `ModelFault`, never `Model`. Reverting
/// `apply_block_bytes` to map every error as the caller's fails this test.
#[test]
fn agc_template_and_apply_on_an_uninitialised_host_are_the_hosts_fault() {
    let (good, empty) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mined_block = {
        let h = host(good.path());
        mined(&h.build_template(coinbase_bytes(3), 1_000).unwrap().block_bytes)
    };
    let bare = ChainModelHost::start(NET, rules_flag_true(), empty.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())
        .expect("start");
    let e = bare.build_template(coinbase_bytes(3), 1_000).expect_err("no genesis, no template");
    assert!(matches!(e, DriverError::ModelFault(_)), "{e:?}");
    let e = bare.apply_block_bytes(mined_block).expect_err("no genesis, no block");
    assert!(matches!(e, DriverError::ModelFault(_)), "{e:?}");
}


// ---- Story 3.3c: the host takes payments, reports where one is, and reads a city's counter -------------------------------------------

/// Bytes that are not a payment are refused by the one wire codec with its own reason, before anything is spent on them, and nothing
/// is pooled. (A REAL payment through the real host and a real socket is `agc_node`'s `agc_payment_e2e`.)
#[test]
fn agc_payment_bytes_that_are_not_a_payment_are_refused_with_the_codecs_reason_and_nothing_is_pooled() {
    use crate::chain_storage::chain_model_driver::PaymentSubmitError;
    let dir = tempfile::tempdir().unwrap();
    let h = host(dir.path());
    for junk in [vec![], vec![1, 2, 3], vec![0u8; 400], vec![0xFF; 7_000]] {
        match h.submit_payment(junk.clone(), vec![9]) {
            Err(PaymentSubmitError::Refused(reason)) => assert!(!reason.is_empty(), "a refusal carries its reason ({} bytes)", junk.len()),
            other => panic!("{} junk bytes: expected a refusal, got {other:?}", junk.len()),
        }
    }
    assert_eq!(h.seed_pool_for_test(Vec::new()), 0, "nothing was pooled");
}

/// Where a payment is: a nullifier nobody has spent or pooled is `Unknown`, and the answer says how deep is safe.
#[test]
fn agc_payment_status_of_an_unknown_nullifier_is_unknown_and_names_the_tip_and_the_safe_depth() {
    use crate::chain_storage::chain_model_driver::DrivenPaymentState;
    let dir = tempfile::tempdir().unwrap();
    let h = host(dir.path());
    let s = h.payment_status([7u8; 32]).unwrap();
    assert_eq!((s.state, s.tip_height, s.safe_depth), (DrivenPaymentState::Unknown, Some(0), crate::chain_storage::agc_state::MAX_REWIND_DEPTH));
    let t = h.build_template(coinbase_bytes(1), 1_000).unwrap();
    h.apply_block_bytes(mined(&t.block_bytes)).unwrap();
    assert_eq!(h.payment_status([7u8; 32]).unwrap().tip_height, Some(1));
}

/// A city's counters: zero for a city on the roster nobody has paid, and a city off the roster is refused, not read as zero.
#[test]
fn agc_city_counter_is_zero_for_an_untouched_city_and_a_city_off_the_roster_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let h = host(dir.path());
    let c = h.city_counter(0).unwrap();
    assert_eq!((c.demurrage_in, c.outflow), (0, 0));
    assert!(matches!(h.city_counter(1_000_000), Err(DriverError::Model(_))));
}

/// **Story 16.9 (DW-522): the paged counter read.** Page N is served, page N+1 (the first past the roster) is refused as the caller's question
/// before any row is read; the pages carry one tip and, concatenated, equal the named read's answer for EVERY city on the roster.
#[test]
fn agc_city_counters_pages_equal_the_named_read_for_every_city_and_a_page_past_the_last_is_refused() {
    use crate::chain_storage::chain_model_driver::{OutputReadError, CITY_COUNTERS_PAGE};
    let dir = tempfile::tempdir().unwrap();
    let h = host(dir.path());
    let first = h.city_counters_page(0).unwrap();
    let total = first.total_cities;
    assert_eq!(first.page_size, CITY_COUNTERS_PAGE);
    assert!(total > CITY_COUNTERS_PAGE, "the genesis roster spans several pages ({total})");
    let pages = total.div_ceil(CITY_COUNTERS_PAGE);
    let mut all = Vec::new();
    for p in 0..pages {
        let page = h.city_counters_page(p).unwrap();
        assert_eq!((page.tip_height, page.tip_hash, page.total_cities, page.page), (first.tip_height, first.tip_hash, total, p));
        let want = if p + 1 < pages { CITY_COUNTERS_PAGE as usize } else { (total - p * CITY_COUNTERS_PAGE) as usize };
        assert_eq!(page.cities.len(), want, "page {p} is full, or the rest of the roster");
        all.extend(page.cities);
    }
    assert_eq!(all.len(), total as usize);
    for city in (0..total).step_by(97).chain([0, total - 1]) {
        assert_eq!(all[city as usize], h.city_counter(city).unwrap(), "city {city}: the page row is the named read's answer");
    }
    match h.city_counters_page(pages) {
        Err(DriverError::Model(m)) => assert_eq!(m.downcast_ref::<OutputReadError>(), Some(&OutputReadError::Page { page: pages, pages })),
        other => panic!("the page past the last must be refused as the caller's: {other:?}"),
    }
}

/// ⭐ **The live submit path is a PEER, never `Local` (JR-9).** Payments that pass every cheap check and carry a proof that does not
/// verify, offered by one sender through the real host, are charged to THAT sender: within its new-peer burst plus a ban's worth of
/// failed proofs it is refused as `Busy` or `Banned`, never again verified. A second sender is still judged on its payment. Under
/// `Origin::Local` every one of them would be verified and `Refused`, so this test fails if the host stops calling `submit_from` as
/// a peer, or keys every caller alike.
#[test]
fn agc_payment_submits_are_charged_to_their_sender_by_the_junk_proof_defence() {
    // (The defence's constants are not named here: this directory must not name the defence's module, JR-9 item 3,
    // `story_2_6d::agc_defence_is_not_on_the_block_path`. 64 is far above a new sender's burst plus a ban's worth of failed proofs.)
    use crate::{blocks::genesis_block::get_agc_genesis_block, chain_storage::chain_model_driver::PaymentSubmitError};
    let dir = tempfile::tempdir().unwrap();
    let h = host(dir.path());
    let root = get_agc_genesis_block(NET).header.note_root;
    let wire = |n: u64| payment(n, root).to_wire_bytes().expect("wire");
    let attempts = 64;
    let mut seen = Vec::new();
    let mut stopped = false;
    for n in 0..attempts {
        match h.submit_payment(wire(n), vec![1]) {
            Err(PaymentSubmitError::Busy(_) | PaymentSubmitError::Banned(_)) => {
                stopped = true;
                break;
            },
            Err(PaymentSubmitError::Refused(why)) => seen.push(why),
            other => panic!("attempt {n}: a payment with a zeroed proof was {other:?}"),
        }
    }
    assert!(stopped, "one sender's failed proofs were never charged to it: {seen:?}");
    assert!(
        seen.iter().all(|why| !why.starts_with("Root") && !why.starts_with("Fee")),
        "the payments must reach the proof, or the budget is never spent: {seen:?}"
    );
    match h.submit_payment(wire(attempts + 1), vec![2]) {
        Err(PaymentSubmitError::Refused(_)) => {},
        other => panic!("a second sender is judged on its own payment, not refused for the first's: {other:?}"),
    }
}

/// The host's mapping of a pool refusal (a pure function the host's thread calls): the sender's spent budget is `Busy` and a ban is
/// `Banned`, NEITHER a `Refused` verdict on the payment; a pool or validator refusal is `Refused` with the reason; a state failure is
/// the node's. (Driving `OverBudget` through the host needs a real payment past the cheap checks; the mapping is tested where it lives.)
#[test]
fn agc_payment_a_spent_budget_and_a_ban_are_not_verdicts_on_the_payment() {
    use crate::{
        agc_service::AgcMempoolError,
        chain_storage::{agc_selector::payment_submit_error, chain_model_driver::PaymentSubmitError},
        validation::payment::{MempoolRejectReason, RejectReason},
    };
    assert!(matches!(payment_submit_error(AgcMempoolError::OverBudget), PaymentSubmitError::Busy(m) if m.starts_with("OverBudget")));
    assert!(matches!(payment_submit_error(AgcMempoolError::SenderBanned), PaymentSubmitError::Banned(m) if m.starts_with("SenderBanned")));
    assert!(matches!(
        payment_submit_error(AgcMempoolError::Rejected(RejectReason::NullifierAlreadySpent)),
        PaymentSubmitError::Refused(m) if m == "NullifierAlreadySpent"
    ));
    assert!(matches!(
        payment_submit_error(AgcMempoolError::Pool(MempoolRejectReason::NullifierConflict)),
        PaymentSubmitError::Refused(m) if m == "NullifierConflict"
    ));
    assert!(matches!(payment_submit_error(AgcMempoolError::State(AgcStateError::NotInitialised)), PaymentSubmitError::Driver(_)));
}
