// Copyright 2026. The AggoraCoin Project
//
// Story 18.12 (D-828; DR-8): **every RandomX build for a key that is not the pinned one is charged to the seed budget, and the pin is the key
// most of the last PIN_WINDOW blocks used.** Real RandomX; few distinct seeds; each test has its own factory.
use super::*;

fn state_over(factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), factory).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn seed_hex(n: u64) -> String {
    format!("{n:064x}")
}

fn seeded_block(s: &mut AgcChainState<ModelCheck>, coinbase_seed: u64, seed: &str) -> AgcBlock {
    let mut b = build(s, Build::new(Vec::new(), coinbase_seed));
    b.header.pow = monero_pow_for(&rules(), b.header.height, b.header.merge_mining_hash_for_network(NET), seed, None);
    b
}

fn origin(n: u8) -> Option<Vec<u8>> {
    Some(vec![n; 4])
}

/// R1/R2: a key the chain has SEEN (so `seed_is_new` is false) whose machine is not cached and is not the pin is charged like a new one:
/// two strangers are admitted (burst 2), the third is refused "retry later", and the honest pinned key is still served beside them (R0).
#[test]
fn a_build_for_an_unpinned_key_is_charged_to_the_budget_even_when_the_key_was_seen() {
    let (a, b) = (seed_hex(1), seed_hex(2));
    let factory = RandomXFactory::new(1);
    let mut s = state_over(factory.clone());
    s.set_origin(None);
    // Chain A, B, A, A: the pin is A (three of four); B was built for its request only (the one slot is the pinned A's).
    let mut applied = Vec::new();
    for (i, k) in [&a, &b, &a, &a].iter().enumerate() {
        let blk = seeded_block(&mut s, 100 + i as u64, k);
        s.apply_block(&blk).expect("own work is never charged");
        applied.push(blk);
    }
    assert!(factory.is_pinned(&hex::decode(&a).unwrap()).unwrap());
    let key_b = hex::decode(&b).unwrap();
    assert!(!factory.contains(&key_b).unwrap(), "B's machine was not kept");
    assert!(s.seed_first_seen_height(&key_b).unwrap().is_some(), "B is a key the chain has SEEN");

    // Rivals on the tip naming the seen-but-uncached B, each from another stranger.
    let rivals: Vec<Vec<u8>> = (0..3).map(|i| borsh::to_vec(&seeded_block(&mut s, 500 + i, &b).header).unwrap()).collect();
    let tip = s.tip().unwrap().unwrap().height;
    let builds = factory.builds().unwrap();
    s.set_origin(origin(1));
    s.check_headers_bytes(tip, &rivals[0..1]).expect("first stranger: a token");
    s.set_origin(origin(2));
    s.check_headers_bytes(tip, &rivals[1..2]).expect("second stranger: a token");
    s.set_origin(origin(3));
    let e = s.check_headers_bytes(tip, &rivals[2..3]).expect_err("the budget is spent");
    assert!(matches!(e, AgcStateError::SeedNotAdmitted { .. }), "{e:?}");
    assert_eq!(factory.builds().unwrap() - builds, 2, "no third build");
    // R0/R2: the pinned honest machine was never evicted and an honest header on A is served at no charge.
    assert!(factory.contains(&hex::decode(&a).unwrap()).unwrap());
    let honest = borsh::to_vec(&seeded_block(&mut s, 900, &a).header).unwrap();
    s.set_origin(origin(4));
    s.check_headers_bytes(tip, &[honest]).expect("the pinned key is never charged");
}

/// R3/R4: the pin is the majority key of the recent blocks, and the key introduced LAST does not take it; in a young window it is the most used
/// of the blocks there are. After `repin_tip_seed` (a restart or a rewind) the same key is chosen.
#[test]
fn the_pinned_key_is_the_one_most_of_the_recent_blocks_used() {
    let (a, b) = (seed_hex(1), seed_hex(2));
    let factory = RandomXFactory::new(3);
    let mut s = state_over(factory.clone());
    s.set_origin(None);
    for (i, k) in [&a, &a, &a, &b].iter().enumerate() {
        let blk = seeded_block(&mut s, 100 + i as u64, k);
        s.apply_block(&blk).unwrap();
    }
    let (ka, kb) = (hex::decode(&a).unwrap(), hex::decode(&b).unwrap());
    assert!(factory.is_pinned(&ka).unwrap(), "B was introduced last but A carries three of four");
    assert!(!factory.is_pinned(&kb).unwrap());
    // Drop the pin first, so the assertion cannot pass on a repin that changed nothing.
    factory.unpin().unwrap();
    assert!(!factory.is_pinned(&ka).unwrap());
    s.repin_tip_seed();
    assert!(factory.is_pinned(&ka).unwrap(), "rebuilt from the index, the same key");
}
