// Copyright 2026. The AggoraCoin Project
//
// Story 8.7c: the Foundation state a live node serves (`ChainModelDriver::foundation_state`). READ-ONLY: these tests drive a real
// `ChainModelHost` (the flag TRUE, LocalNet, ten-block epochs) and read; none adds a way to put a Foundation payment in a block.
// The digest is a convenience for comparing nodes and is NOT a consensus value.
//   cd node && cargo test --release -p tari_core --lib story_8_7c -- --test-threads=1
use super::*;
use crate::chain_storage::{
    agc_selector::ChainModelHost,
    chain_model_driver::{ChainModelDriver, DrivenFoundation, DriverError},
};

fn rules_true() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn start(dir: &std::path::Path) -> ChainModelHost {
    ChainModelHost::start(NET, rules_true(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start")
}

/// The first `n` blocks of one chain, as bytes (built by a twin engine, dropped before any host reads).
fn chain_bytes(n: u64) -> Vec<Vec<u8>> {
    let mut twin = AgcChainState::open_with(NET, rules_true(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx())
        .expect("open");
    twin.apply_genesis().expect("genesis");
    extend(&mut twin, n, 10).iter().map(|b| b.to_bytes().unwrap()).collect()
}

fn recompute(f: &DrivenFoundation) -> [u8; 32] {
    DrivenFoundation::compute_digest(f.balance, &f.signers, f.threshold, f.paid, f.cumulative_issuance, f.tip_height)
}

/// Before the genesis there is nothing to read; after it, the genesis state, and the digest is the documented encoding.
#[test]
fn foundation_read_a_fresh_host_answers_the_genesis_state_and_nothing_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let h = start(dir.path());
    assert!(matches!(h.foundation_state(), Err(DriverError::Unavailable(_))), "no genesis, no account: retryable, not a fault");
    h.apply_genesis().unwrap();
    let f = h.foundation_state().unwrap();
    let mint = phase1_math::foundation::FOUNDATION_MINT;
    assert!(f.balance > 0 && f.balance < mint, "the genesis boundary minted and decayed once: below the mint, above zero");
    assert_eq!((f.threshold, f.signers.len(), f.paid, f.tip_height), (1, 1, 0, Some(0)));
    assert_eq!(f.cumulative_issuance, Some(mint));
    assert_eq!(f.digest, recompute(&f), "the digest is the documented encoding of exactly these fields");
}

/// After an epoch boundary (height 10) the balance has moved; after the year turns (12 epochs, height 120) the issuance has stepped
/// by one annual mint. Two hosts on the same chain return equal digests; a different height returns a different one.
#[test]
fn foundation_read_follows_epochs_and_the_year_step_and_two_hosts_on_one_chain_agree() {
    let blocks = chain_bytes(120);
    let mint = phase1_math::foundation::FOUNDATION_MINT;
    let mut seen = Vec::new();
    for _ in 0..2 {
        let dir = tempfile::tempdir().unwrap();
        let h = start(dir.path());
        h.apply_genesis().unwrap();
        let at0 = h.foundation_state().unwrap();
        for b in &blocks[..9] {
            h.apply_block_bytes(b.clone()).unwrap();
        }
        let at9 = h.foundation_state().unwrap();
        assert_eq!((at9.balance, at9.tip_height), (at0.balance, Some(9)), "inside an epoch the balance does not move");
        h.apply_block_bytes(blocks[9].clone()).unwrap();
        let at10 = h.foundation_state().unwrap();
        assert!(at10.balance < at0.balance, "the epoch boundary decays the balance outward: it falls, never rises");
        assert_eq!(at10.cumulative_issuance, Some(mint), "no year has turned yet");
        for b in &blocks[10..] {
            h.apply_block_bytes(b.clone()).unwrap();
        }
        let at120 = h.foundation_state().unwrap();
        assert_eq!(at120.tip_height, Some(120));
        assert_eq!(at120.cumulative_issuance, Some(2 * mint), "the year turned: one more annual mint");
        assert_eq!(at120.digest, recompute(&at120));
        assert!(at0.digest != at9.digest && at9.digest != at10.digest && at10.digest != at120.digest);
        seen.push((at10.digest, at120.digest));
    }
    assert_eq!(seen[0], seen[1], "two hosts on the same chain return equal digests");
}

/// The documented encoding, pinned by a known answer: a change to the field order or widths changes this and fails here, not
/// silently on a live network. Both vectors were confirmed INDEPENDENTLY of this code (2026-10-16 review): the bytes built by hand
/// from `compute_digest`'s doc comment and hashed with `openssl dgst -keccak-256` give the same two digests. Re-made by Story 23.4 (a signer
/// is the 64-byte hybrid key), the same way, with another Keccak-256 implementation (pycryptodome), which first reproduced the old pair.
#[test]
fn foundation_read_the_digest_encoding_is_pinned_by_a_known_answer() {
    let one = DrivenFoundation::compute_digest(7, &[[1u8; 64]], 1, 2, Some(3), Some(4));
    assert_eq!(hex::encode(one), "d7c39fc8a2f4a0a11e1f88a145272b4a811ea1ef78f9803e973c64c1237bc0d4");
    let two = DrivenFoundation::compute_digest(7, &[[1u8; 64], [2u8; 64]], 2, 2, Some(3), Some(4));
    assert_eq!(hex::encode(two), "299eedeb4c3190d244d330d06144efb1c63ab7bf5a63048f3f2c0b9d206809cd");
    assert_ne!(one, two, "the signer set and threshold are covered");
    let none = DrivenFoundation::compute_digest(7, &[[1u8; 64]], 1, 2, None, None);
    assert_ne!(one, none, "an absent tip and issuance are not zeros");
}
