// Copyright 2026. The AggoraCoin Project
//
// Story 15.1 (DW-107, the founder 2026-11-06): **the header hash binds a hash of `pow_data`**, `H(domain || pow_data)`, in place of the raw bytes. This
// story SAVES NO BYTES: `pow_data` is still carried in full and still read raw by the proof-of-work check, which is untouched. These tests run
// a genuinely merge-mined (real RandomX) header through `AgcChainState`: the proof of work still verifies once, a header whose `pow_data` was
// swapped after hashing hashes differently and breaks the link, and the new hash is not the old formula's.
use blake2::Blake2b;
use digest::consts::U32;
use tari_hashing::BlocksHashDomain;
use tari_transaction_components::consensus::DomainSeparatedConsensusHasher;

use super::*;
use crate::proof_of_work::monero_rx::MoneroPowData;

fn fresh() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// The header hash as it was BEFORE Story 15.1 (the raw `ProofOfWork` bytes chained), copied here to show the new hash is not it.
fn legacy_hash(h: &AgcBlockHeader) -> FixedHash {
    DomainSeparatedConsensusHasher::<BlocksHashDomain, Blake2b<U32>>::new_with_network("agc_block_header", NET)
        .chain(&h.mining_hash_for_network(NET))
        .chain(&h.pow)
        .chain(&h.nonce)
        .finalize()
        .into()
}

/// The header re-made with another valid merge-mined proof (Monero's own nonce set): the same mining hash, other `pow_data`.
fn repowered(mut block: AgcBlock, nonce: u32) -> AgcBlock {
    let hash = block.header.merge_mining_hash_for_network(NET);
    block.header.pow = monero_pow_for(&rules(), block.header.height, hash, &seed_for_height(1), Some(nonce));
    block
}

#[test]
fn story_15_1_a_real_merge_mined_header_still_verifies_once_and_applies() {
    let mut s = fresh();
    let block = build(&mut s, Build::new(Vec::new(), 10));
    assert_ne!(block.header.hash_for_network(NET), legacy_hash(&block.header), "a mined header: the new hash is not the old");
    let view = AgcHeaderView::new(&block.header, NET);
    // The PoW door reads the raw pow_data: what it returns is the parse of the same bytes.
    let verified = verify_header_at_rules_height(&view, &s.aux_chain_id(), &rules(), block.header.height).expect("verifies");
    let parsed = MoneroPowData::from_header_at_rules_height(&view, &rules(), block.header.height).expect("parses");
    assert_eq!(verified.to_blockhashing_blob(), parsed.to_blockhashing_blob());
    let before = s.hooks.pow_verifications.get();
    s.apply_block(&block).expect("a genuinely merge-mined block applies");
    assert_eq!(s.hooks.pow_verifications.get() - before, 1, "one RandomX verification, as before");
    assert_eq!(s.tip().unwrap().expect("tip").hash.as_slice(), block.header.hash_for_network(NET).as_slice());
}

#[test]
fn story_15_1_swapping_pow_data_after_hashing_changes_the_hash_and_breaks_the_link() {
    let mut s = fresh();
    let block1 = build(&mut s, Build::new(Vec::new(), 10));
    s.apply_block(&block1).expect("block 1");
    let old_hash = block1.header.hash_for_network(NET);
    let block2 = build(&mut s, Build::new(Vec::new(), 11));
    assert_eq!(block2.header.prev_hash, old_hash);

    let swapped = repowered(block1.clone(), 7);
    assert_ne!(swapped.header.pow.pow_data, block1.header.pow.pow_data, "another valid proof");
    assert_eq!(swapped.header.mining_hash_for_network(NET), block1.header.mining_hash_for_network(NET));
    assert_ne!(swapped.header.pow_data_digest_for_network(NET), block1.header.pow_data_digest_for_network(NET));
    assert_ne!(swapped.header.hash_for_network(NET), old_hash, "the swapped header has another name");

    // On a node that took the swapped header, block 2 (naming the old hash) is a broken link, and the swapped header is verified afresh
    // (the cache is keyed by the new hash and never serves the old record).
    let mut other = fresh();
    let before = other.hooks.pow_verifications.get();
    other.apply_block(&swapped).expect("the swapped header is valid on its own");
    assert_eq!(other.hooks.pow_verifications.get() - before, 1, "not served from the old header's record");
    let err = other.apply_block(&block2).expect_err("a successor naming the old hash");
    assert!(format!("{err:?}").contains("InvalidPreviousHash"), "{err:?}");
}
