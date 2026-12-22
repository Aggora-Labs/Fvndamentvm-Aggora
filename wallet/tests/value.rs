//! Story 3.4: true value. Every expectation is computed from `phase1_math` and the genesis file itself, never re-derived.
use agc_constants::{agc_blocks_per_epoch, Network};
use phase1_math::{absorbing_epoch, owed, spendable, KTable, COIN};
use wallet::hash::from_u64;
use wallet::note::Note;
use wallet::send::{select_note, SendError, ROSTER_SIZE};
use wallet::value::{note_value, preview, true_value, wallet_total};
use wallet::view;

fn note(amount: u64, stamp: u32) -> Note {
    // Commitments are irrelevant to valuation; the struct's fields are public.
    Note { pk: from_u64(1), amount, r: from_u64(2), stamp, commitment: from_u64(u64::from(stamp) + amount), leaf_index: None }
}

fn file_table() -> KTable {
    KTable::from_le_bytes(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../reference/phase1-math/k_table.bin")).unwrap()).unwrap()
}

#[test]
fn value_fresh_note_owns_all_and_owes_nothing() {
    let n = note(1_000 * COIN as u64, 5);
    let v = note_value(&file_table(), &n, 5);
    assert_eq!((v.age, v.owed, v.true_value), (0, 0, u128::from(n.amount)));
}

#[test]
fn value_one_year_note_is_amount_minus_owed() {
    let t = file_table();
    let n = note(1_000 * COIN as u64, 0);
    let want = u128::from(n.amount) - owed(u128::from(n.amount), t.k(12));
    assert_eq!(true_value(&n, 12).unwrap(), want);
    assert!(want < u128::from(n.amount));
}

#[test]
fn value_at_absorbing_epoch_is_zero_and_one_before_is_positive() {
    let t = file_table();
    let abs = absorbing_epoch();
    assert_eq!(abs, 7_909);
    let n = note(1_000 * COIN as u64, 0);
    assert_eq!(true_value(&n, abs).unwrap(), 0);
    assert_eq!(true_value(&n, abs + 100).unwrap(), 0);
    // One epoch before: k(7908) = 1, so a u64 amount (< 2^64) is worth floor(a*1/2^64) = 0 there as well; the spec's "owns > 0"
    // one epoch before absorption is unreachable for any u64 note. The value is still exactly the crate's integer, and the
    // largest note is still positive a few epochs earlier (k(7906) = 3).
    assert_eq!(true_value(&n, abs - 1).unwrap(), spendable(u128::from(n.amount), t.k(abs - 1)));
    let big = note(u64::MAX, 0);
    assert!(true_value(&big, abs - 3).unwrap() > 0);
    assert_eq!(true_value(&big, abs - 3).unwrap(), spendable(u128::from(big.amount), t.k(abs - 3)));
}

#[test]
fn value_total_is_the_sum_of_per_note_values_to_the_unit() {
    let t = file_table();
    // Amounts chosen so that owed on the aggregate would round differently from the sum of the parts.
    let notes = vec![note(1_000_000_007, 0), note(333_333_337, 3), note(999_999_937, 7), note(5, 9)];
    let now = 14;
    let per: u128 = notes.iter().map(|n| spendable(u128::from(n.amount), t.k(now - n.stamp))).sum();
    assert_eq!(wallet_total(&notes, now).unwrap(), per);
}

#[test]
fn value_never_exceeds_face_and_never_increases_with_the_epoch() {
    let n = note(123_456_789_012, 0);
    let mut prev = u128::from(n.amount);
    for epoch in 0..300 {
        let v = true_value(&n, epoch).unwrap();
        assert!(v <= u128::from(n.amount));
        assert!(v <= prev, "true value rose at epoch {epoch}");
        prev = v;
    }
}

#[test]
fn value_preview_matches_the_chain_charge() {
    // Two notes, so X (the wallet total) and Y (the selected note's owed) come from different sets: `select_note` spends the
    // smallest covering note, which here is the SECOND one, so a preview that valued only the spent note, or the first, fails.
    let notes = vec![note(1_000 * COIN as u64, 0), note(200 * COIN as u64, 2)];
    let (now, amount, fee, city) = (12, 100 * COIN as u64, 1_000, 17);
    let p = preview(&notes, now, amount, fee, city, &[]).unwrap();
    let t = file_table();
    let sel = select_note(&notes, now, amount, fee).unwrap();
    assert_eq!((p.note_index, p.routes, p.warning.clone()), (1, sel.owed, sel.warning));
    assert_eq!(u128::from(p.routes), owed(u128::from(notes[1].amount), t.k(10)));
    let per: u128 = notes.iter().map(|n| spendable(u128::from(n.amount), t.k(now - n.stamp))).sum();
    assert_eq!(p.you_own, per);
    assert_eq!(p.you_own, wallet_total(&notes, now).unwrap());
    assert_eq!(p.city, 17);
    assert_eq!(p.render(), format!("You own {}; this routes {} to city 17.", view::agc(p.you_own), view::agc(u128::from(p.routes))));
    // The roster bound, at the boundary: the last city is accepted, the first index past it is refused.
    assert!(preview(&notes, now, amount, fee, ROSTER_SIZE - 1, &[]).is_ok());
    assert!(matches!(preview(&notes, now, amount, fee, ROSTER_SIZE, &[]), Err(SendError::CityNotOnRoster(c)) if c == ROSTER_SIZE));
}

/// D-89 section 2: mainnet's epoch IS the model's constant. `agc-constants` may depend on nothing, so it states 43,200 as a
/// literal; this test (and the node's `agc_blocks_per_epoch_mainnet_is_21600_and_is_the_models_constant`) ties the two.
#[test]
fn value_mainnet_epoch_length_is_the_models_constant() {
    assert_eq!(agc_constants::AGC_BLOCKS_PER_EPOCH_MAINNET, phase1_math::BLOCKS_PER_EPOCH);
    assert_eq!(agc_blocks_per_epoch(Network::MainNet), phase1_math::BLOCKS_PER_EPOCH);
}

/// DW-202: the wallet's epoch agrees with the node's on every network, because both read `agc_blocks_per_epoch`.
#[test]
fn value_epoch_follows_each_networks_epoch_length() {
    for (net, len) in [(Network::MainNet, 43_200u64), (Network::TestNet, 1_440), (Network::LocalNet, 10)] {
        assert_eq!(agc_blocks_per_epoch(net), len);
        assert_eq!(view::epoch_of_height(net, 3 * len + 1), 3);
        assert_eq!(view::epoch_of_height(net, len - 1), 0);
        assert_eq!(view::epoch_of_height(net, len), 1);
    }
}

#[test]
fn value_refuses_a_corrupted_k_table() {
    let mut b = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../reference/phase1-math/k_table.bin")).unwrap();
    b[40] ^= 1;
    assert!(view::check_k_table_bytes(&b).is_err());
}
