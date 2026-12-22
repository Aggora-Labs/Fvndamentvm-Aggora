// Copyright 2026. The AggoraCoin Project
//
// Story 4.8 (T7, D-822 Q-1): the LocalNet width preset, at the state's level: the genesis record, the alignment check and the byte cap read the ONE
// prefill. Prefilled chain; transport and verify only; the width rule was not exercised.
//   cd node && cargo test --release -p tari_core --lib story_4_8_t7 -- --test-threads=1
use super::*;
use crate::chain_storage::{
    block_width::{BlockWidthWindows, LOCALNET_WIDTH_PRESET_PREFILL as PRESET},
    kv::MemKvStore,
};

/// A 1B-wallet-load block: 23,148 payments of 751 B, plus 2 KiB of coinbase and header.
const ONE_B_BLOCK: u128 = 23_148 * crate::validation::payment::PAIR_WIRE_LEN as u128 + 2_048;

/// A block above 544,600 B is refused by the byte cap of an unset young chain and accepted by a preset one; the cap is the same rule on both.
/// (Story 17.28: 544,600 B is no longer the surge-reached maximum, which is 163,380 B at `SURGE_FACTOR` 3; it is kept here only as a line above any plain
/// young cap, and the preset gives `M = P` at any factor.)
#[test]
fn story_4_8_t7_the_byte_cap_refuses_a_big_block_on_a_plain_chain_and_takes_it_on_a_preset_one() {
    let plain = started(ModelCheck::default());
    assert!(matches!(plain.check_byte_cap(ONE_B_BLOCK, ONE_B_BLOCK), Err(AgcStateError::OverTheByteCap { .. })), "unset: refused");
    assert!(matches!(plain.check_byte_cap(544_601, 544_601), Err(AgcStateError::OverTheByteCap { .. })), "unset: refused just above 544,600 B");
    plain.check_byte_cap(54_460, 54_460).expect("and the plain cap is the floor's 2 x 27,230");

    let mut s = mem_state(ModelCheck::default());
    s.widths = BlockWidthWindows::in_memory_with_prefill(PRESET);
    s.apply_genesis().expect("genesis under the preset");
    s.check_byte_cap(ONE_B_BLOCK, ONE_B_BLOCK).expect("preset: a 1B-load block is within the cap");
    s.check_byte_cap(544_601, 544_601).expect("preset: and so is one just above 544,600 B");
    assert!(matches!(s.check_byte_cap(u128::from(u32::MAX), u128::from(u32::MAX)), Err(AgcStateError::OverTheByteCap { .. })), "but the ceiling still binds");
    assert_eq!(s.max_block_bytes().unwrap(), phase1_math::BLOCK_CEILING_BYTES);
}

/// The genesis record holds the width the windows hold for height 0 (D-38): the preset's prefill, not the floor; the sentinel is in the genesis
/// batch; and a plain genesis opened under the preset (or the reverse) is not aligned, on every open.
#[test]
fn story_4_8_t7_the_genesis_record_and_the_alignment_read_the_one_prefill() {
    let mut s = mem_state(ModelCheck::default());
    s.widths = BlockWidthWindows::in_memory_with_prefill(PRESET);
    s.apply_genesis().expect("genesis under the preset");
    let record = record_in(&*s.chain, 0).unwrap().expect("the genesis record");
    assert_eq!(u128::from(record.block_bytes), PRESET);
    assert_eq!(s.widths.raw_width_at(0).unwrap(), u128::from(record.block_bytes), "the index and the windows name one weight (D-38)");
    s.check_aligned().expect("a preset genesis is aligned");

    // A plain chain's genesis, then the windows swapped for a preset's: the two disagree about height 0 and the state says so.
    let mut plain = started(ModelCheck::default());
    plain.check_aligned().expect("a plain genesis is aligned");
    assert_eq!(u128::from(record_in(&*plain.chain, 0).unwrap().unwrap().block_bytes), phase1_math::MEDIAN_FLOOR_BYTES);
    plain.widths = BlockWidthWindows::from_store_with_prefill(Box::new(MemKvStore::new()), PRESET).unwrap();
    let e = plain.check_aligned().expect_err("a plain database opened under the preset");
    assert!(matches!(&e, AgcStateError::NotAligned(m) if m.contains("a plain database and a width preset were mixed")), "{e:?}");
}
