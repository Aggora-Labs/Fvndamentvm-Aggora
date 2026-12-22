//! The list of targets (`targets.tsv`, the one source) and the map from a target's name to its check. `fuzz/run.sh`, the corpus replay and the structure tests all read it.
use crate::checks::*;

pub const TARGETS_TSV: &str = include_str!("../targets.tsv");

pub struct Target {
    pub name: &'static str,
    pub max_len: usize,
    pub cpu_minutes: u32,
    pub group: &'static str,
    pub check: fn(&[u8]),
}

/// The check of a target name, or `None` for a name this crate has no check for.
pub fn check_of(name: &str) -> Option<fn(&[u8])> {
    Some(match name {
        "payment_wire" => check_payment_wire,
        "payment_statement" => check_payment_statement,
        "two_input_wire" => check_two_input_wire,
        "two_input_statement" => check_two_input_statement,
        "block" => check_block,
        "items_lists" => check_items_lists,
        "item_award" => check_item_award,
        "item_stage_action" => check_item_stage_action,
        "item_cancel" => check_item_cancel,
        "item_foundation" => check_item_foundation,
        "item_term" => check_item_term,
        "pruned_block" => check_pruned_block,
        "relay_announce" => check_relay_announce,
        "relay_fetch" => check_relay_fetch,
        "proto_payment" => check_proto_payment,
        "proto_coinbase" => check_proto_coinbase,
        "proto_header" => check_proto_header,
        "proto_block" => check_proto_block,
        "grpc_payment" => check_grpc_payment,
        "grpc_coinbase" => check_grpc_coinbase,
        "grpc_header" => check_grpc_header,
        "grpc_block" => check_grpc_block,
        "proof" => check_proof,
        "public_inputs" => check_public_inputs,
        "vk" => check_vk,
        "checkpoint" => check_checkpoint,
        "key_file" => check_key_file,
        "wallet_status" => check_wallet_status,
        // Story 18.21 (criterion 9): the whole call, parse then verify under the committed keys.
        "verify_one" => check_verify_one,
        "verify_two" => check_verify_two,
        "wallet_term" => check_wallet_term,
        "wallet_public_notes" => check_wallet_public_notes,
        "wallet_encrypted_outputs" => check_wallet_encrypted_outputs,
        "wallet_ciphertexts" => check_wallet_ciphertexts,
        "wallet_epk" => check_wallet_epk,
        "wallet_handshake" => check_wallet_handshake,
        // Story 21.16 (D-835).
        "wallet_city_counters" => check_wallet_city_counters,
        "wallet_state" => check_wallet_state,
        // Story 19.8. `monero_pow_data` is also Story 16.34's R16 merge-mining parser target: one target, not two.
        "monero_pow_data" => check_monero_pow_data,
        "monero_merkle_proof" => check_monero_merkle_proof,
        "monero_extra_field" => check_monero_extra_field,
        // Story 20.20 (D-834): the gate, the sync wire and the gossip handlers.
        "sync_gate" => check_sync_gate,
        "sync_pieces" => check_sync_pieces,
        "sync_tip" => check_sync_tip,
        "sync_requests" => check_sync_requests,
        "sync_replies" => check_sync_replies,
        "sync_text" => check_sync_text,
        "dht_envelope" => check_dht_envelope,
        "dht_envelope_body" => check_dht_envelope_body,
        "dht_peer_claim" => check_dht_peer_claim,
        "domain_header" => check_domain_header,
        "ping_pong" => check_ping_pong,
        _ => return None,
    })
}

/// Every row of `targets.tsv`. Panics on a malformed row or a name without a check: the structure tests rely on it.
pub fn targets() -> Vec<Target> {
    TARGETS_TSV
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&'static str> = l.split('\t').collect();
            assert_eq!(f.len(), 4, "targets.tsv: a row needs 4 tab-separated fields: {l:?}");
            Target {
                name: f[0],
                max_len: f[1].parse().expect("max_len"),
                cpu_minutes: f[2].parse().expect("cpu_minutes"),
                group: f[3],
                check: check_of(f[0]).unwrap_or_else(|| panic!("targets.tsv names {:?}, which has no check in registry.rs", f[0])),
            }
        })
        .collect()
}
