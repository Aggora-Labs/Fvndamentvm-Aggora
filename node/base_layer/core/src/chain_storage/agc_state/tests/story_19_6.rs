// Copyright 2026. The AggoraCoin Project
//
// Story 19.6 (D-834; the AGC-07 report, section 5): one Monero proof of work, offered a second time on AGC's own header. The rest of the
// story's tests are in `proof_of_work/monero_rx/story_19_6.rs`.
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_utilities::epoch_time::EpochTime;

use crate::{
    blocks::agc_block::{AgcBlockHeader, AgcHeaderView},
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{verify_header, MergeMineError},
    test_helpers::merge_mining::{monero_pow_for, seed_for_height},
};

/// One Monero proof of work, offered a second time: under another parent (a sibling branch), at the next height on the same parent,
/// and at the next height on top of the block it was made for.
#[test]
fn story_19_6_the_same_monero_work_on_a_sibling_branch_or_at_the_next_height_is_refused() {
    const NET: Network = Network::LocalNet;
    let rules = BaseNodeConsensusManager::builder(NET).build().expect("localnet rules");
    // Any 32 bytes: a one-chain tag does not read the aux chain id.
    let chain_id = FixedHash::from([0xA6; 32]);
    let mut accepted = AgcBlockHeader {
        version: 1,
        height: 1,
        prev_hash: FixedHash::from([1u8; 32]),
        timestamp: EpochTime::from(1_700_000_000),
        note_root: [4u8; 32],
        body_root: FixedHash::from([5u8; 32]),
        pow: Default::default(),
        nonce: 0,
    };
    let hash = accepted.merge_mining_hash_for_network(NET);
    accepted.pow = monero_pow_for(&rules, accepted.height, hash, &seed_for_height(1), None);
    let verify = |header: &AgcBlockHeader| verify_header(&AgcHeaderView::new(header, NET), &chain_id, &rules);
    verify(&accepted).expect("control: the header the work was made for");

    let mut sibling = accepted.clone();
    sibling.prev_hash = FixedHash::from([2u8; 32]);
    let mut next_height = accepted.clone();
    next_height.height += 1;
    let mut on_top = next_height.clone();
    on_top.prev_hash = accepted.hash_for_network(NET);
    for (what, replay) in [
        ("a sibling branch", sibling),
        ("the next height", next_height),
        ("the next block", on_top),
    ] {
        match verify(&replay) {
            Err(MergeMineError::ValidationError(message)) => {
                assert!(message.contains("reconstructs root"), "{what}: refused for '{message}'")
            },
            other => panic!("{what}: {other:?}"),
        }
    }
}
