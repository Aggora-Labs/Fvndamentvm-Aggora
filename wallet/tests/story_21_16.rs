//! Story 21.16 (T2): the four invariants of the stateful fuzz target, each shown FAILING on a hand-made bad state, and the committed seed scripts shown reaching
//! the states the invariants are about. The harness itself is `fuzz/src/wallet_state.rs`, the one the libFuzzer target `wallet_state` runs.
//! Run: `cargo test --release story_21_16_`.
#[path = "../../fuzz/src/wallet_state.rs"]
mod wallet_state;

use std::path::Path;
use wallet::inclusion::{Fact, PaymentRecord};
use wallet::route::Offered;
use wallet::submit::{Inclusion, NodeClaim, Scanned};
use wallet::words;
use wallet_state::*;

fn record(fact: Fact, checked: bool) -> PaymentRecord {
    PaymentRecord { fact, height: 5, block_hash: [1; 32], served_by: "n".into(), checked }
}

fn included() -> PaymentRecord {
    record(Fact::Included { first_leaf: 9 }, true)
}

/// The wallet's own `Paid` lines, from its own `words` (not a copy of them).
fn paid_lines() -> (String, String, String, String) {
    let scan = Scanned { record: included(), tip: 7, unchecked_to: None, needed_depth: 1_440 };
    let agreeing = |name: &str| NodeClaim { node: name.into(), height: Some(5), ..NodeClaim::bare(Inclusion::Included) };
    let silent = NodeClaim { node: "a".into(), ..NodeClaim::bare(Inclusion::NotYet) };
    let a = agreeing("a");
    // Story 22.11: the wallet no longer words a "confirmed by two nodes" Paid line (no second node is asked about a payment), so the invariant's two-node branch is
    // shown on a hand-made line; the wallet's own third line is the one for a payment its scan decided with no node asked.
    let two = "Paid: in block 5 of the chain your node (a) served and this wallet scanned, 2 blocks deep, confirmed by two nodes (a, b); this wallet does not check proof of work".to_string();
    let unasked = words::paid_with(&scan, wallet::status::PAID_NO_NODE_ASKED);
    (words::paid(&scan, &a), words::paid(&scan, &silent), two, unasked)
}

#[test]
fn story_21_16_paid_without_attribution_is_caught() {
    let (one, scan_only, two, unasked) = paid_lines();
    let good = included();
    assert!(paid_is_attributed(&unasked, Some(&good), false, false).is_ok());
    assert!(paid_is_attributed(&unasked, None, false, false).is_err());
    assert!(paid_is_attributed(&one, Some(&good), true, false).is_ok());
    assert!(paid_is_attributed(&scan_only, Some(&good), false, false).is_ok());
    assert!(paid_is_attributed(&two, Some(&good), true, true).is_ok());
    assert!(paid_is_attributed("a line that claims nothing", None, false, false).is_ok());
    // No record; an unchecked one; a superseded one.
    assert!(paid_is_attributed(&one, None, true, false).is_err());
    assert!(paid_is_attributed(&one, Some(&record(Fact::Included { first_leaf: 9 }, false)), true, false).is_err());
    assert!(paid_is_attributed(&one, Some(&record(Fact::Superseded, true)), true, false).is_err());
    // A node's confirmation it did not give.
    assert!(paid_is_attributed(&one, Some(&good), false, false).is_err());
    assert!(paid_is_attributed(&two, Some(&good), true, false).is_err());
    // A bare "Paid:" that names nobody.
    assert!(paid_is_attributed("Paid: it is done.", Some(&good), true, true).is_err());
    // The offer path.
    assert!(offer_is_attributed(Offered::Accepted, false, false, true).is_ok());
    assert!(offer_is_attributed(Offered::AlreadyPending, true, false, false).is_ok());
    assert!(offer_is_attributed(Offered::AlreadyIncluded { height: 3 }, false, true, false).is_ok());
    assert!(offer_is_attributed(Offered::PendingUnattributed, false, false, false).is_ok());
    assert!(offer_is_attributed(Offered::Accepted, true, true, false).is_err());
    assert!(offer_is_attributed(Offered::AlreadyPending, false, true, true).is_err());
    assert!(offer_is_attributed(Offered::AlreadyIncluded { height: 3 }, true, false, true).is_err());
}

#[test]
fn story_21_16_a_note_both_free_and_spent_is_caught() {
    let (a, b) = ([1u8; 32], [2u8; 32]);
    assert!(no_note_free_and_spent(&[a], &[(b, "the store marks it spent")]).is_ok());
    assert!(no_note_free_and_spent(&[], &[(a, "x")]).is_ok());
    let why = no_note_free_and_spent(&[b, a], &[(a, "a payment of it waits in the outbox")]).unwrap_err();
    assert!(why.contains("waits in the outbox"), "{why}");
}

#[test]
fn story_21_16_included_without_the_scans_record_is_caught() {
    let (one, _, _, _) = paid_lines();
    let good = included();
    let superseded = record(Fact::Superseded, true);
    for line in ["Included (2 blocks, shallow).", one.as_str(), "Included, not yet archived: both agree."] {
        assert!(included_has_record(line, Some(&good), true).is_ok(), "{line}");
        assert!(included_has_record(line, None, true).is_err(), "{line}");
        assert!(included_has_record(line, Some(&record(Fact::Included { first_leaf: 9 }, false)), true).is_err(), "{line}");
        assert!(included_has_record(line, Some(&superseded), true).is_err(), "{line}");
        // A record that no block the wallet was served supports.
        assert!(included_has_record(line, Some(&good), false).is_err(), "{line}");
    }
    assert!(included_has_record("Superseded: another payment.", Some(&superseded), false).is_ok());
    assert!(included_has_record("Superseded: another payment.", None, false).is_err());
    assert!(included_has_record("Superseded: another payment.", Some(&good), true).is_err());
    assert!(included_has_record("Confirmed by two nodes: kept.", None, false).is_err());
    assert!(included_has_record("a payment is waiting for the node", None, false).is_ok());
}

#[test]
fn story_21_16_a_store_over_its_bound_is_caught() {
    let held = Held { blocks: 4, coins: 3, payments: 3 };
    assert!(store_is_bounded(store_bound(&held), &held).is_ok());
    assert!(store_is_bounded(store_bound(&held) + 1, &held).is_err());
    // The bound grows with what is held and with nothing else.
    assert!(store_bound(&Held { blocks: 5, ..held }) > store_bound(&held));
    assert!(store_bound(&Held { coins: 4, ..held }) > store_bound(&held));
    assert!(store_bound(&Held { payments: 4, ..held }) > store_bound(&held));
}

/// The committed seed scripts run clean AND reach the states the invariants speak of: a harness whose node the wallet refuses would assert nothing.
#[test]
fn story_21_16_the_seed_scripts_reach_every_state() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fuzz/seeds/wallet_state");
    let mut names: Vec<_> = std::fs::read_dir(&dir).expect("the seeds").map(|e| e.expect("an entry").path()).collect();
    names.sort();
    let mut total = Reached::default();
    for path in &names {
        let r = run_script(&std::fs::read(path).expect("a seed"));
        eprintln!("{}: {r:?}", path.file_name().unwrap().to_string_lossy());
        total.steps += r.steps;
        total.scans_ok += r.scans_ok;
        total.scans_failed += r.scans_failed;
        total.included_records += r.included_records;
        total.superseded_records += r.superseded_records;
        total.paid_lines += r.paid_lines;
        total.archived += r.archived;
        total.released += r.released;
        total.offers_settled += r.offers_settled;
        total.offers_unsettled += r.offers_unsettled;
        total.offers_refused += r.offers_refused;
    }
    for (what, n) in [
        ("a scan that succeeds", total.scans_ok),
        ("a scan that fails", total.scans_failed),
        ("an included record", total.included_records),
        ("a superseded record", total.superseded_records),
        ("a Paid line", total.paid_lines),
        ("an archived payment", total.archived),
        ("a released payment", total.released),
        ("an offer that settles", total.offers_settled),
        ("an offer that does not", total.offers_unsettled),
        ("an offer that fails", total.offers_refused),
    ] {
        assert!(n > 0, "no seed script reaches {what}: {total:?}");
    }
}
