// Copyright 2026. The AggoraCoin Project
//
// Story 7.4a (FR3, D-214 section 4): genesis allocates nothing, on every AGC network. "No premine" is a property of the genesis
// block, so it is asserted over the genesis blocks: the AGC genesis has no coinbase, no payment and no Mechanism 3, Foundation or
// term item, an empty note tree (the root of the empty tree at the circuit's depth, `EMPTY_NOTE_ROOT_DEPTH_40` since D-227; the
// spec was written at depth 32), zero outputs and zero supply; the legacy genesis the consensus manager still holds (DW-334) has no
// input, output or kernel; and `get_pre_mine_items` is empty. `[CANDIDATE]`: nothing clears I-9.
//
// This file names AGC block types, so it is NAMED BY EXACT FILE in `BLOCK_REACHABILITY_ALLOWED` (never the directory).
use tari_common::configuration::Network;
use tari_core::blocks::{
    agc_block::EMPTY_NOTE_ROOT_DEPTH_40,
    genesis_block::{genesis_note_root, get_agc_genesis_block, get_genesis_block},
    genesis_manifest::{carried_digest, inputs_digest, NETWORKS},
    pre_mine::get_pre_mine_items,
};

#[test]
fn every_agc_genesis_allocates_nothing() {
    assert_eq!(NETWORKS, [Network::MainNet, Network::TestNet, Network::LocalNet], "a network was added: this test must cover it");
    for network in NETWORKS {
        let block = get_agc_genesis_block(network);
        let body = &block.body;
        assert!(body.coinbase.is_none(), "{network}: a genesis coinbase would be a premine");
        assert!(body.payments.is_empty(), "{network}: payments");
        assert!(body.awards.is_empty(), "{network}: Mechanism 3 awards");
        assert!(body.stage_actions.is_empty(), "{network}: stage actions");
        assert!(body.cancels.is_empty(), "{network}: cancellations");
        assert!(body.foundation_payments.is_empty(), "{network}: Foundation payments");
        assert!(body.term_items.is_empty(), "{network}: term items");
        // Zero outputs, zero supply: no note is in the tree and nothing was minted, so nothing exists at genesis.
        // Story 16.38 (D-824 section 1): the tree holds exactly ONE leaf, the network's own first leaf, which is no coin (nobody holds an opening for it), so
        // nothing is allocated; it is the root of a tree that is NOT the empty one, and `genesis_note_root` is what the chain rebuilds it to.
        assert_eq!(block.header.note_root, genesis_note_root(network), "{network}: the note tree holds only the network's first leaf");
        assert_ne!(block.header.note_root, EMPTY_NOTE_ROOT_DEPTH_40, "{network}: the first leaf makes the root differ from the empty tree's");
        assert_eq!(block.header.height, 0);
        assert_eq!(block.header.nonce, 0);
        // The manifest digest rides in the not-before bytes, and those bytes allocate nothing: they are text and a hash.
        assert_eq!(carried_digest(&block.header.pow.pow_data), Some(inputs_digest(network)), "{network}");
        // The mining-side commitment of the body is the one of the EMPTY body.
        assert_eq!(block.header.body_root, block.body.body_root_for_network(network, 0).expect("an empty body has a root"), "{network}");
    }
}

#[test]
fn the_legacy_genesis_and_the_pre_mine_tables_allocate_nothing() {
    for network in NETWORKS {
        let legacy = get_genesis_block(network);
        let body = &legacy.block().body;
        assert!(body.inputs().is_empty(), "{network}: legacy genesis inputs");
        assert!(body.outputs().is_empty(), "{network}: legacy genesis outputs");
        assert!(body.kernels().is_empty(), "{network}: legacy genesis kernels");
        assert!(get_pre_mine_items(network).expect("pre-mine items").is_empty(), "{network}: get_pre_mine_items");
    }
}
