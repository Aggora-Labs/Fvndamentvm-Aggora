//! Story 16.4 (T1): the legitimate note-pool total, against hand-computed literals.

use phase1_math::note_pool::{in_tree, pool_after, BlockFlows};

/// Three blocks worked by hand. Block 1: a coinbase of 1,000 and nothing else. Block 2: a coinbase of 1,100 (it holds the fee 40 of the
/// one payment), one one-input payment (fee 40, owed 7), a Foundation payment of 300. Block 3: a coinbase of 1,090 (fees 90), a
/// two-input payment (fee 50, owed_a 11, owed_b 13) and one-input (fee 40, owed 5), a release of 250.
#[test]
fn story_16_4_pool_after_is_exact_against_hand_literals() {
    let p1 = pool_after(0, &BlockFlows { coinbase: 1_000, ..Default::default() }).unwrap();
    assert_eq!(p1, 1_000);

    let b2 = BlockFlows { coinbase: 1_100, foundation_notes: 300, release_notes: 0, payment_fees: 40, owed: 7 };
    // 1000 + 1100 + 300 - 40 - 7
    let p2 = pool_after(p1, &b2).unwrap();
    assert_eq!(p2, 2_353);

    let b3 = BlockFlows { coinbase: 1_090, foundation_notes: 0, release_notes: 250, payment_fees: 50 + 40, owed: 11 + 13 + 5 };
    // 2353 + 1090 + 250 - 90 - 29
    let p3 = pool_after(p2, &b3).unwrap();
    assert_eq!(p3, 3_574);

    // A block of nothing moves nothing.
    assert_eq!(pool_after(p3, &BlockFlows::default()), Some(3_574));
}

#[test]
fn story_16_4_pool_after_refuses_an_underflow_and_an_overflow() {
    // The outflows take the pool below zero: refused, never saturated to 0.
    assert_eq!(pool_after(10, &BlockFlows { payment_fees: 6, owed: 5, ..Default::default() }), None);
    assert_eq!(pool_after(10, &BlockFlows { payment_fees: 10, ..Default::default() }), Some(0));
    assert_eq!(pool_after(10, &BlockFlows { payment_fees: 5, owed: 5, ..Default::default() }), Some(0));
    // Each inflow overflows on its own.
    assert_eq!(pool_after(u128::MAX, &BlockFlows { coinbase: 1, ..Default::default() }), None);
    assert_eq!(pool_after(u128::MAX, &BlockFlows { foundation_notes: 1, ..Default::default() }), None);
    assert_eq!(pool_after(u128::MAX, &BlockFlows { release_notes: 1, ..Default::default() }), None);
    // The inflows are added BEFORE the outflows leave, so a large outflow after a large inflow is not a false underflow.
    assert_eq!(pool_after(0, &BlockFlows { coinbase: 100, payment_fees: 100, ..Default::default() }), Some(0));
}

#[test]
fn story_16_4_in_tree_excludes_immature_coinbases() {
    assert_eq!(in_tree(3_574, 0), Some(3_574));
    assert_eq!(in_tree(3_574, 1_090 + 1_100), Some(1_384));
    assert_eq!(in_tree(3_574, 3_574), Some(0));
    assert_eq!(in_tree(3_574, 3_575), None);
}
