// Copyright 2026. The AggoraCoin Project
//
// Story 4.8 (D-826 §1 (i)): **the LocalNet small-sync-message feature, re-armed on the T7 pattern.** A build with `localnet-small-sync-message` AND
// a LocalNet node started with `AGC_LOCALNET_ONE_MESSAGE_LIMIT=<bytes>` serves version 1's "one message" at that many bytes, so a 1.74 MB block (2,315
// payments of 751 B; 1.80 MB at the 778 B payment of before Story 24.7a) is refused whole and crosses by the poll in REAL 1 MiB pieces. The push gate keeps the real frame (`agc_node`'s
// `story_4_8_small_sync_the_push_gate_reads_the_real_frame_whatever_the_scaled_limit`). Labelled `[MEASURED, frame scaled]` wherever it is used.
// Reuses Story 16.25's fixtures (`story_16_25.rs`: the stub driver, the in-process version-2 transport, the real v1 client, the real hosts).
//   cd node && cargo test --release -p tari_core --lib story_4_8_small_sync -- --test-threads=1
//   cd node && cargo test --release -p tari_core --features localnet-small-sync-message --lib story_4_8_small_sync -- --test-threads=1
use std::{
    sync::{atomic::Ordering, Arc},
    time::Instant,
};

use prost::Message as _;
use tari_comms::protocol::rpc::{mock::RpcRequestMock, RpcStatusCode, RPC_MAX_FRAME_SIZE};

use super::{
    story_16_25::{host_in, hosts_with_blocks, items_of, node, v1_client, InProcessPieces, StubDriver},
    *,
};
use crate::{
    base_node::sync::agc_sync::{
        active_small_sync_limits,
        check_small_sync_network,
        check_small_sync_piece_env,
        small_sync_env_note,
        small_sync_limits_for,
        AgcSyncRpcService,
        AgcSyncService,
        AgcSynchronizer,
        BlockReassembly,
        PieceReservations,
        ReassemblyLimits,
        RpcAgcSyncPeer,
        Step,
        BLOCK_PIECE_BYTES,
        FETCH_RESPONSE_CAP_BYTES,
        ONE_MESSAGE_LIMIT_ENV,
    },
    chain_storage::chain_model_driver::ChainModelDriver,
    proto::base_node::{agc_block_piece::Kind, AgcSyncBlocksRequest},
    test_helpers::create_peer_manager,
};

/// D-826 §1 (i)'s value: one message is 1 MiB.
const SCALED: &str = "1048576";
/// The L6 block: 2,315 payments.
const L6_PAYMENTS: u64 = 2_315;

/// Condition 2: a build that carries the feature is refused on TestNet and MainNet (any network but LocalNet), whatever the environment says, before a
/// database opens; LocalNet passes; a build without the feature passes everywhere. A pure function, so this runs in either build; then the start gate
/// itself with this build's own feature state.
#[test]
fn story_4_8_small_sync_the_feature_is_refused_on_testnet_and_mainnet_and_honoured_on_localnet_alone() {
    for n in [Network::TestNet, Network::MainNet] {
        for env in [None, Some(SCALED)] {
            let e = check_small_sync_network(true, n, env).expect_err("a feature build on any other network is refused");
            assert!(e.contains("localnet-small-sync-message") && e.contains("refusing to start"), "{e}");
            check_small_sync_network(false, n, env).expect("a build without the feature is not this rule's business");
        }
    }
    check_small_sync_network(true, Network::LocalNet, Some(SCALED)).expect("honoured on LocalNet");
    check_small_sync_network(true, Network::LocalNet, None).expect("a feature build without the variable starts, at the real limits");
    check_small_sync_network(false, Network::LocalNet, Some(SCALED)).expect("a plain build on LocalNet starts and ignores the variable");
    for n in [Network::TestNet, Network::MainNet] {
        let r = crate::chain_storage::agc_selector::check_start_network(n);
        if cfg!(feature = "localnet-small-sync-message") {
            let e = r.expect_err("refused on every other network");
            assert!(e.to_string().contains("localnet-small-sync-message"), "{e}");
        } else if !cfg!(any(feature = "localnet-width-preset", feature = "localnet-foundation-signer", feature = "localnet-checkpoint-signer")) {
            r.unwrap_or_else(|e| panic!("{n:?}: a plain build starts: {e}"));
        }
    }
    crate::chain_storage::agc_selector::check_start_network(Network::LocalNet).expect("LocalNet starts in either build");
}

/// Condition 1 and 3: armed by the feature AND a positive number of bytes in the variable; the feature alone, the variable alone, and an empty or zero
/// value change nothing. The piece stays the real 1 MiB unless lowered too, never raised; the limit never rises above the real one. Without the feature
/// the variable is ignored and the node says so.
#[test]
fn story_4_8_small_sync_the_feature_and_the_environment_are_both_needed() {
    assert_eq!(small_sync_limits_for(true, Some(SCALED), None), Some((1_048_576, BLOCK_PIECE_BYTES)), "D-826: 1 MiB, the real piece");
    assert_eq!(small_sync_limits_for(true, Some(" 1100 "), Some("512")), Some((1100, 512)), "the ten-node sync-pieces leg's values");
    assert_eq!(small_sync_limits_for(true, Some(SCALED), Some("9999999999")), Some((1_048_576, BLOCK_PIECE_BYTES)), "a piece is never raised");
    assert_eq!(small_sync_limits_for(true, Some("99999999999"), None), Some((FETCH_RESPONSE_CAP_BYTES, BLOCK_PIECE_BYTES)), "nor the limit");
    for (feature, limit, piece) in [
        (true, None, None),
        (true, None, Some("512")),
        (true, Some(""), None),
        (true, Some("0"), None),
        (true, Some("1MiB"), None),
        (false, Some(SCALED), None),
        (false, Some(SCALED), Some("512")),
        (false, None, None),
    ] {
        assert_eq!(small_sync_limits_for(feature, limit, piece), None, "feature {feature}, limit {limit:?}, piece {piece:?}: the real limits");
    }
    // The start-up line: a plain build names the variable as IGNORED; a feature build without it says the real limits apply; armed, the service's line.
    let ignored = small_sync_env_note(false, Some(SCALED)).expect("a plain build with the variable set says so");
    assert!(ignored.contains(ONE_MESSAGE_LIMIT_ENV) && ignored.contains("IGNORED") && !ignored.contains("AGC-LOCALNET-SMALL-SYNC"), "{ignored}");
    assert!(small_sync_env_note(true, None).expect("a feature build without it").contains("the real limits apply"));
    assert_eq!(small_sync_env_note(false, None), None);
    assert_eq!(small_sync_env_note(true, Some(SCALED)), None);
    // A plain build never leaves the real limits, whatever the process environment holds: the service on LocalNet is the real one.
    #[cfg(not(feature = "localnet-small-sync-message"))]
    {
        assert_eq!(active_small_sync_limits(), None, "a default build reads no variable");
        let svc = AgcSyncRpcService::new(None).with_network(Network::LocalNet);
        assert_eq!((svc.one_message_limit(), svc.piece_bytes()), (FETCH_RESPONSE_CAP_BYTES, BLOCK_PIECE_BYTES));
    }
    // A feature build: the feature ALONE changes nothing (the test process does not set the variable).
    #[cfg(feature = "localnet-small-sync-message")]
    if std::env::var_os(ONE_MESSAGE_LIMIT_ENV).is_none() {
        assert_eq!(active_small_sync_limits(), None, "the feature alone does not arm it");
        let svc = AgcSyncRpcService::new(None).with_network(Network::LocalNet);
        assert_eq!((svc.one_message_limit(), svc.piece_bytes()), (FETCH_RESPONSE_CAP_BYTES, BLOCK_PIECE_BYTES));
    }
}

/// A typo never runs a "scaled" measurement at the real limit: a feature build whose variable is set but is not a positive number refuses to start.
#[test]
fn story_4_8_small_sync_a_malformed_limit_is_refused_at_start_by_a_feature_build() {
    for bad in ["", "0", "1MiB", "-5"] {
        let e = check_small_sync_network(true, Network::LocalNet, Some(bad)).expect_err("refused");
        assert!(e.contains(ONE_MESSAGE_LIMIT_ENV) && e.contains("not a positive number"), "{e}");
        check_small_sync_network(false, Network::LocalNet, Some(bad)).expect("a plain build ignores it");
    }
}

/// Heiko's S-1: a malformed piece size is refused at start by an armed feature build, never silently replaced by the real piece.
#[test]
fn story_4_8_small_sync_a_malformed_piece_size_is_refused_at_start() {
    for bad in ["", "0", "512B", "-1"] {
        let e = check_small_sync_piece_env(true, Some(SCALED), Some(bad)).expect_err("refused");
        assert!(e.contains("AGC_LOCALNET_PIECE_BYTES") && e.contains("not a positive number"), "{e}");
        check_small_sync_piece_env(false, Some(SCALED), Some(bad)).expect("a plain build ignores it");
        check_small_sync_piece_env(true, None, Some(bad)).expect("an unarmed feature build serves at the real limits and reads no piece size");
    }
    check_small_sync_piece_env(true, Some(SCALED), Some("512")).expect("a positive piece size is accepted");
    check_small_sync_piece_env(true, Some(SCALED), None).expect("unset is the real piece");
}

/// The L6 block: a real block's header and coinbase with 2,315 payments of 751 B in its body (served by a stub, so its roots need not match: the
/// version-1 path decodes and converts, the version-2 path slices canonical bytes, and neither validates).
fn l6_block_bytes() -> Vec<u8> {
    let (_da, _db, _a, _b, blocks) = hosts_with_blocks(1);
    let mut big = blocks[0].clone();
    big.body.payments = (0..L6_PAYMENTS).map(|n| payment(n, [1; 32])).collect();
    big.to_bytes().expect("the L6 block encodes")
}

/// ⭐ D-826 §1 (i): a block ABOVE the scaled limit and BELOW 6 MiB. Under the real limits version 1 sends it whole; under feature + variable (1 MiB)
/// version 1 refuses it by name, and version 2 serves it in REAL-size pieces (1 MiB: two of them) that reassemble to the same canonical bytes.
#[tokio::test]
async fn story_4_8_small_sync_a_block_above_the_scaled_limit_and_below_six_mib_goes_in_real_size_pieces() {
    let bytes = l6_block_bytes();
    let proto_len = crate::proto::core::AgcBlock::try_from(&AgcBlock::from_bytes(&bytes).unwrap()).unwrap().encoded_len();
    let (limit, piece) = small_sync_limits_for(true, Some(SCALED), None).unwrap();
    assert!(proto_len > limit && proto_len < FETCH_RESPONSE_CAP_BYTES && bytes.len() < RPC_MAX_FRAME_SIZE, "{proto_len} B: above 1 MiB, under 6 MiB");
    assert!((1_700_000..1_800_000).contains(&bytes.len()), "the L6 block is about 1.74 MB (2,315 payments of 751 B; it was 1.80 MB at 778 B): {}", bytes.len());
    let driver = StubDriver::with(&[(1, bytes.clone())]);
    let mock = RpcRequestMock::new(create_peer_manager());

    // The real limits: one message.
    let plain = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    let mut rx = plain.sync_agc_blocks(mock.request_with_context(node(1), AgcSyncBlocksRequest { start_height: 1, count: 1 })).await.unwrap().into_inner();
    assert_eq!(rx.recv().await.expect("an item").expect("served whole at the real limit").encoded_len(), proto_len);

    // Feature + variable: refused whole, by name (the syncing node then opens version 2).
    let scaled = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_one_message_limit(limit).with_piece_bytes(piece);
    assert_eq!(scaled.piece_bytes(), BLOCK_PIECE_BYTES, "the piece size stays the real one");
    let mut rx = scaled.sync_agc_blocks(mock.request_with_context(node(2), AgcSyncBlocksRequest { start_height: 1, count: 1 })).await.unwrap().into_inner();
    let refused = rx.recv().await.expect("an item").expect_err("refused by name");
    assert_eq!((refused.as_status_code(), refused.details()), (RpcStatusCode::BadRequest, "too large for one message 1"));

    // Version 2: a START and ceil(len / 1 MiB) = 2 CHUNKs, the first a whole MiB, reassembled under the node's own limits to the same bytes.
    let items = items_of(&scaled.pieces_service(), &mock, 3, 1, 1).await.expect("served in pieces");
    assert_eq!(items.len(), 1 + bytes.len().div_ceil(BLOCK_PIECE_BYTES));
    assert_eq!(items.len(), 3, "a 1.74 MB block is two real pieces");
    match items[1].as_ref().unwrap().kind.as_ref().unwrap() {
        Kind::Chunk(c) => assert_eq!(c.data.len(), BLOCK_PIECE_BYTES, "a real-size piece"),
        other => panic!("{other:?}"),
    }
    let mut re = BlockReassembly::new(ReassemblyLimits::default(), Arc::new(PieceReservations::default()), b"peer", 1, 1, None);
    let mut got = None;
    for item in items {
        if let Step::Block { height, bytes } = re.push(item.expect("an honest item"), Instant::now()).expect("honest pieces") {
            got = Some((height, bytes));
        }
    }
    re.finish().unwrap();
    assert_eq!(got, Some((1, bytes)), "reassembled to the same canonical bytes");
}

/// ⭐ The poll end to end: the limits the feature and the variable give (here a 1-byte message, so the fixture's real blocks are above it; the piece
/// left at the real 1 MiB) drive `AgcSynchronizer` over REAL hosts into version 2, and every block arrives byte for byte, the tips agreeing.
#[tokio::test]
async fn story_4_8_small_sync_the_scaled_limit_drives_the_poll_into_pieces_end_to_end() {
    let (limit, piece) = small_sync_limits_for(true, Some("1"), None).unwrap();
    assert_eq!(piece, BLOCK_PIECE_BYTES);
    let (_da, _db, a, b, blocks) = hosts_with_blocks(4);
    let service = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_one_message_limit(limit).with_piece_bytes(piece);
    let (client, id, _guard) = v1_client(service.clone()).await;
    let transport = InProcessPieces::new(&service, id.clone());
    let reservations = Arc::new(PieceReservations::default());
    let peer = RpcAgcSyncPeer::for_node(client, &id).with_pieces(transport.clone(), reservations.clone());
    let out = AgcSynchronizer::new(b.clone() as Arc<dyn ChainModelDriver>).sync_with(&peer).await.expect("the poll goes through the pieces");
    assert_eq!(out.blocks_applied, 4);
    assert!(transport.opens.load(Ordering::SeqCst) >= 1, "version 2 was used");
    assert_eq!(b.tip().unwrap(), a.tip().unwrap());
    for (i, blk) in blocks.iter().enumerate() {
        assert_eq!(b.block_bytes_at(i as u64 + 1).unwrap().unwrap(), blk.to_bytes().unwrap());
    }
    assert!(reservations.is_empty());
    // And a fresh node over the plain service takes the same blocks through version 1 alone.
    let plain = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    let (client, id, _guard2) = v1_client(plain.clone()).await;
    let transport = InProcessPieces::new(&plain, id.clone());
    let peer = RpcAgcSyncPeer::for_node(client, &id).with_pieces(transport.clone(), Arc::new(PieceReservations::default()));
    let fresh = tempfile::tempdir().unwrap();
    let c = host_in(fresh.path());
    AgcSynchronizer::new(c.clone() as Arc<dyn ChainModelDriver>).sync_with(&peer).await.expect("a plain sync");
    assert_eq!(transport.opens.load(Ordering::SeqCst), 0, "the real limit opens no second session");
    assert_eq!(c.tip().unwrap(), a.tip().unwrap());
}

/// Condition 4, the node half: the marker exists only in a feature build, and `lib.sh` (which `check_no_localnet_seed.sh` greps with) carries it.
#[test]
#[cfg(feature = "localnet-small-sync-message")]
fn story_4_8_small_sync_the_marker_is_the_one_the_scripts_grep_for() {
    use crate::base_node::sync::agc_sync::LOCALNET_SMALL_SYNC_MARKER;
    assert_eq!(LOCALNET_SMALL_SYNC_MARKER, "AGC-LOCALNET-SMALL-SYNC-MESSAGE-v1-NOT-FOR-RELEASE");
    let lib = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testnet/scripts/lib.sh")).unwrap();
    assert!(lib.contains(&format!("SMALL_SYNC_MARKER=\"{LOCALNET_SMALL_SYNC_MARKER}\"")), "lib.sh names another marker");
    let check = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testnet/scripts/check_no_localnet_seed.sh")).unwrap();
    assert!(check.contains("$SMALL_SYNC_MARKER"), "the release grep does not look for it");
    let e = check_small_sync_network(true, Network::MainNet, None).unwrap_err();
    assert!(e.contains(LOCALNET_SMALL_SYNC_MARKER), "a feature build's refusal names its marker: {e}");
}

/// Condition 4 and 5, the default-binary half (the CI grep's positive control is `check_no_localnet_seed.sh` and `ci.yml`): without the feature the marker
/// constant does not exist (this test could not name it), no text a default build emits carries it, and the one definition is feature-gated.
#[test]
#[cfg(not(feature = "localnet-small-sync-message"))]
fn story_4_8_small_sync_a_default_build_carries_no_marker_text() {
    let e = check_small_sync_network(true, Network::MainNet, Some(SCALED)).unwrap_err();
    assert!(!e.contains("AGC-LOCALNET-SMALL-SYNC"), "{e}");
    assert!(!small_sync_env_note(false, Some(SCALED)).unwrap().contains("AGC-LOCALNET-SMALL-SYNC"));
    let src = include_str!("../../../base_node/sync/agc_sync/pieces.rs");
    let at = src.find("pub const LOCALNET_SMALL_SYNC_MARKER").unwrap();
    assert!(src[..at].trim_end().ends_with("#[cfg(feature = \"localnet-small-sync-message\")]"), "the marker constant must be feature-gated");
    assert_eq!(src.matches("AGC-LOCALNET-SMALL-SYNC-MESSAGE-v1-NOT-FOR-RELEASE").count(), 1, "the marker's text appears once, in the gated constant");
}
