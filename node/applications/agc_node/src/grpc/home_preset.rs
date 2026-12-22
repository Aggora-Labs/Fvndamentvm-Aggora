// Copyright 2026. The AggoraCoin Project
//
// Story 21.25 (D-835, D-803): **the home preset carries a door for the owner's wallet.** `c_base_node_b_non_mining_allow_methods.toml` turns the gRPC
// server on, on loopback, with EXACTLY the methods the wallet calls and none of the checkpoint, item, mining or template ones. These tests read the
// preset FILE (the way `surface.rs`'s tests read their sources) and the wallet's source as text, so a wallet route the preset lacks, or a method the
// preset allows that the wallet never calls, fails here. `[CANDIDATE]`: nothing clears I-9.
use std::{collections::BTreeSet, path::PathBuf};

use minotari_app_grpc::tari_rpc::{self, base_node_server::BaseNode};
use tari_core::chain_storage::agc_selector::HostOptions;
use tonic::{Code, Request};

use super::base_node_grpc_server::tests::{fixture_with_options, rules};
use crate::{
    grpc_method::GrpcMethod,
    surface::{Surface, GRPC_VARIANT_OF, TABLE},
};

const HOME: &str = include_str!("../../../../common/config/presets/c_base_node_b_non_mining_allow_methods.toml");
const WALLET_GRPC: &str = include_str!("../../../../../wallet/src/grpc.rs");
const WALLET_ROUTE: &str = include_str!("../../../../../wallet/src/route.rs");

/// The methods a home node must never open to a wallet door, by variant.
const FORBIDDEN: &[GrpcMethod] = &[
    GrpcMethod::SubmitAgcCheckpoint,
    GrpcMethod::SubmitAgcItem,
    GrpcMethod::GetAgcTemplate,
    GrpcMethod::SubmitAgcMined,
    GrpcMethod::GetNewBlockTemplate,
    GrpcMethod::GetNewBlock,
    GrpcMethod::GetNewBlockWithCoinbases,
    GrpcMethod::GetNewBlockTemplateWithCoinbases,
    GrpcMethod::GetNewBlockBlob,
    GrpcMethod::SubmitBlock,
    GrpcMethod::SubmitBlockBlob,
];

fn base_node() -> toml::Value {
    let v: toml::Value = toml::from_str(HOME).expect("the home preset parses as TOML");
    v["base_node"].clone()
}

/// The variants the home preset lists, in the preset's order. A name that is not a `GrpcMethod` fails the test.
fn listed() -> Vec<GrpcMethod> {
    base_node()["grpc_server_allow_methods"]
        .as_array()
        .expect("an allow list")
        .iter()
        .map(|m| m.as_str().unwrap().parse::<GrpcMethod>().unwrap_or_else(|_| panic!("{m} is not a GrpcMethod")))
        .collect()
}

fn names(v: &[GrpcMethod]) -> BTreeSet<String> {
    v.iter().map(|m| format!("{m:?}")).collect()
}

/// The proto names of every `"/tari.rpc.BaseNode/<Name>"` the wallet's gRPC code and routes spell out, as the node's `GrpcMethod` variants.
fn wallet_calls() -> Vec<GrpcMethod> {
    let mut proto = BTreeSet::new();
    for src in [WALLET_GRPC, WALLET_ROUTE] {
        for part in src.split("\"/tari.rpc.BaseNode/").skip(1) {
            proto.insert(part[..part.find('"').expect("a closing quote")].to_string());
        }
    }
    assert!(proto.len() >= 8, "the wallet's call list was read as {proto:?}: its spelling moved");
    proto
        .iter()
        .map(|p| GRPC_VARIANT_OF.iter().find(|(n, _)| n == p).unwrap_or_else(|| panic!("the wallet calls {p}, which surface.rs does not list")).1)
        .collect()
}

/// (a) The preset parses and says what the story says: gRPC on, loopback written out, pruning kept, no authentication or TLS (one operator, loopback),
/// no mining switched on.
#[test]
fn story_21_25_a_the_home_preset_opens_loopback_and_nothing_else() {
    let b = base_node();
    assert_eq!(b["grpc_enabled"].as_bool(), Some(true));
    assert_eq!(b["grpc_address"].as_str(), Some("/ip4/127.0.0.1/tcp/18142"), "loopback, written out, never a default that could widen");
    assert_eq!(b["prune_proofs"].as_bool(), Some(true), "the door works with pruning (21.8): the preset keeps it");
    for absent in ["grpc_authentication", "grpc_tls_enabled", "mining_enabled", "second_layer_grpc_enabled"] {
        assert!(b.get(absent).is_none(), "{absent} is not set in the home preset (loopback, one operator; no mining)");
    }
    assert_ne!(b.get("grpc_readiness_enabled").and_then(|v| v.as_bool()), Some(true), "the readiness listener stays off");
    assert!(HOME.contains("/ip4/127.0.0.1/tcp/18142") && !HOME.contains("0.0.0.0"), "no wider address anywhere in the file");
}

/// (b) The allow list equals the set of methods the wallet calls, read from the wallet's source.
#[test]
fn story_21_25_b_the_allow_list_is_exactly_the_wallets_calls() {
    let listed = listed();
    assert_eq!(listed.len(), names(&listed).len(), "no method is listed twice");
    let (have, want) = (names(&listed), names(&wallet_calls()));
    let missing: Vec<_> = want.difference(&have).collect();
    let extra: Vec<_> = have.difference(&want).collect();
    assert!(missing.is_empty(), "the wallet calls these and the home preset does not allow them: {missing:?}");
    assert!(extra.is_empty(), "the home preset allows these and the wallet never calls them: {extra:?}");
}

/// (c) No allowed method is a forbidden one; every allowed name is a row of `surface.rs`.
#[test]
fn story_21_25_c_no_forbidden_method_and_every_name_is_a_surface_row() {
    let listed = listed();
    for f in FORBIDDEN {
        assert!(!listed.contains(f), "the home preset must not allow {f:?}");
    }
    for m in &listed {
        let proto = GRPC_VARIANT_OF.iter().find(|(_, v)| v == m).unwrap_or_else(|| panic!("{m:?} has no proto name in surface.rs")).0;
        assert!(TABLE.iter().any(|r| r.surface == Surface::Grpc && r.name == proto), "{proto} has no row in surface.rs TABLE");
    }
    for (line, text) in HOME.lines().enumerate() {
        let t = text.trim_start();
        if t.starts_with('#') {
            continue;
        }
        for bad in ["get_new_block", "submit_block", "get_agc_template", "submit_agc_mined", "submit_agc_item", "submit_agc_checkpoint"] {
            assert!(!t.contains(bad), "line {}: the home preset names {bad} outside a comment", line + 1);
        }
    }
}

/// (d) The other presets' gRPC lines are unchanged. The check: every other preset file is read, and its ACTIVE (uncommented) gRPC lines are pinned
/// (the mining preset's three; none in any other file). The story's diff also touches no other file of the directory (`git status --short
/// node/common/config/presets` shows the home preset alone).
#[test]
fn story_21_25_d_the_other_presets_grpc_lines_are_unchanged() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../common/config/presets");
    let mut seen = 0;
    for e in std::fs::read_dir(&dir).expect("the presets directory") {
        let path = e.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".toml") || name == "c_base_node_b_non_mining_allow_methods.toml" {
            continue;
        }
        seen += 1;
        let text = std::fs::read_to_string(&path).unwrap();
        let active: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('#') && l.contains("grpc") && l.contains('='))
            .collect();
        if name == "c_base_node_b_mining_allow_methods.toml" {
            assert_eq!(active, ["grpc_enabled = true", "grpc_readiness_enabled = true", "grpc_server_allow_methods = ["], "{name}");
        } else {
            assert!(active.is_empty(), "{name} gained an active gRPC line: {active:?}");
        }
    }
    assert!(seen >= 10, "the presets directory was read ({seen} files)");
}

/// (e) **A fresh home node answers the wallet.** A node built the way the home preset says (the preset's allow list, no mining, proofs pruned) answers
/// `GetAgcPaymentStatus` and `GetAgcPublicNotes`, and refuses a method the preset does not list with the node's own refusal.
#[tokio::test]
async fn story_21_25_e_a_fresh_home_node_answers_the_wallet() {
    let prune = base_node()["prune_proofs"].as_bool().unwrap();
    let f = fixture_with_options(true, false, listed(), rules(), HostOptions { prune_proofs: prune, ..Default::default() });

    let ask = tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0u8; 32], payment: vec![], with_evidence: false };
    f.server.get_agc_payment_status(Request::new(ask)).await.expect("the home node answers a payment-status request");

    let ask = tari_rpc::AgcPublicNotesRequest { start_height: 0, end_height: 1 };
    let notes = f.server.get_agc_public_notes(Request::new(ask)).await.expect("the home node answers a public-notes request").into_inner();
    assert_eq!(notes.tip_height, 0, "a fresh node is at its genesis");

    // Not listed: the node's own refusal (PERMISSION_DENIED, "not made available"), never an answer.
    let denied = |c: Result<(), tonic::Status>| c.expect_err("refused").code();
    assert_eq!(denied(f.server.submit_agc_checkpoint(Request::new(Default::default())).await.map(|_| ())), Code::PermissionDenied);
    assert_eq!(denied(f.server.submit_agc_item(Request::new(Default::default())).await.map(|_| ())), Code::PermissionDenied);
    assert_eq!(denied(f.server.get_agc_block_template(Request::new(Default::default())).await.map(|_| ())), Code::PermissionDenied);
    assert_eq!(denied(f.server.submit_agc_block(Request::new(Default::default())).await.map(|_| ())), Code::PermissionDenied);
    assert_eq!(denied(f.server.get_agc_city_counter(Request::new(Default::default())).await.map(|_| ())), Code::PermissionDenied);
}
