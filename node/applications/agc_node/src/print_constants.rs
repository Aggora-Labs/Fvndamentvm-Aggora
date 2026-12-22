//! Story 16.31 (D-823): `agc_node --print-constants`. One JSON object of the numbers the node owns, for the network asked, printed with no
//! database, socket, key or log file opened (the flag is handled before the configuration loads). The ten-node harness reads it once per
//! run, so a number the node owns is never typed in a script (DW-968: the harness registered three awards a block after the limit was two).
//! Read-only; no validity rule, no genesis byte.

use serde_json::{json, Map, Value};
use tari_common::configuration::Network;
use tari_core::{
    chain_storage::{agc_state::{MAX_BRANCH_LEN, MAX_REWIND_DEPTH}, roots::ROOT_WINDOW_LEN},
    validation::payment::{PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN},
};
use tari_transaction_components::consensus::ConsensusConstants;

/// The constants, by name. Times are in milliseconds (`*_MS`). Every value is a JSON integer.
pub fn constants_json(network: Network) -> Value {
    let mut m = Map::new();
    let mut put = |k: &str, v: u64| {
        m.insert(k.to_string(), json!(v));
    };
    put("MAX_REWIND_DEPTH", MAX_REWIND_DEPTH);
    put("MAX_BRANCH_LEN", MAX_BRANCH_LEN);
    put("ROOT_WINDOW_LEN", ROOT_WINDOW_LEN);
    put("AGC_COINBASE_MATURITY_MAINNET", ConsensusConstants::agc_coinbase_maturity(Network::MainNet));
    put("AGC_COINBASE_MATURITY_TESTNET", ConsensusConstants::agc_coinbase_maturity(Network::TestNet));
    put("AGC_COINBASE_MATURITY_LOCALNET", ConsensusConstants::agc_coinbase_maturity(Network::LocalNet));
    put("AGC_COINBASE_MATURITY", ConsensusConstants::agc_coinbase_maturity(network));
    put("BLOCKS_PER_EPOCH", ConsensusConstants::agc_blocks_per_epoch(network));
    put("MAX_AWARDS_PER_CITY_PER_BLOCK", phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK as u64);
    put("CITY_COUNT", phase1_math::CITY_COUNT as u64);
    // Story 24.7a: each shape has two lengths (the second behind flag 1, the 800 B handshake trailer); the plain names are the SMALLEST (a bound on a count).
    put("WIRE_ONE_INPUT", PAIR_WIRE_LEN as u64);
    put("WIRE_TWO_INPUT", PAIR_TWO_INPUT_WIRE_LEN as u64);
    put("WIRE_ONE_INPUT_FIRST", PAIR_FIRST_WIRE_LEN as u64);
    put("WIRE_TWO_INPUT_FIRST", PAIR_TWO_INPUT_FIRST_WIRE_LEN as u64);
    put("AGC_FIRST_RELEASE_DEPTH", ConsensusConstants::agc_first_release_depth(network));
    put("DECISION_TERM_EPOCHS", u64::from(phase1_math::DECISION_TERM_EPOCHS));
    put("DECISION_NOTICE_EPOCHS", u64::from(phase1_math::DECISION_NOTICE_EPOCHS));
    put("REMOVAL_WINDOW_EPOCHS", u64::from(phase1_math::REMOVAL_WINDOW_EPOCHS));
    put("TERM_CHUNKS_PER_BLOCK", phase1_math::TERM_CHUNKS_PER_BLOCK as u64);
    put("WORK_PARITY_PERCENT", tari_core::consensus::checkpoints::WORK_PARITY_PERCENT);
    put("MAX_PENDING_CHECKPOINTS", tari_core::consensus::checkpoints::MAX_PENDING_CHECKPOINTS as u64);
    put("AGC_RELAY_SEND_DEADLINE_MS", crate::agc_relay::SEND_DEADLINE.as_millis() as u64);
    put("AGC_RELAY_MAX_ATTEMPTS", u64::from(crate::agc_relay::MAX_ATTEMPTS));
    put("AGC_RELAY_RETRY_DELAY_MS", crate::agc_relay::RETRY_DELAY.as_millis() as u64);
    put("AGC_RELAY_RETRY_WINDOW_MS", crate::agc_relay::RETRY_WINDOW.as_millis() as u64);
    put("AGC_BLOCK_RELAY_SEND_DEADLINE_MS", crate::agc_block_relay::SEND_DEADLINE.as_millis() as u64);
    put("AGC_PEER_SYNC_POLL_INTERVAL_MS", crate::agc_peer_sync::POLL_INTERVAL.as_millis() as u64);
    put("AGC_SYNC_GATE_ZERO_WORK_LIMIT_MS", crate::agc_sync_gate::ZERO_WORK_LIMIT.as_millis() as u64);
    // Story 20.10: the stated bound of the sync gate, for a peer this node dialled (the wire leg reads it from here, never recomputes it)
    put("AGC_SYNC_GATE_DIALLED_PERIOD_MS", crate::agc_sync_gate::DIALLED_PERIOD.as_millis() as u64);
    put("AGC_SYNC_GATE_MAX_NO_PROGRESS_GRANTS", u64::from(crate::agc_sync_gate::MAX_NO_PROGRESS_GRANTS));
    put("AGC_SYNC_GATE_MAX_DIALLED_WAITERS", u64::from(crate::agc_sync_gate::MAX_DIALLED_WAITERS));
    put("AGC_SYNC_GATE_MAX_TURN_MS", crate::agc_sync_gate::MAX_TURN.as_millis() as u64);
    put("AGC_SYNC_GATE_DIALLED_GRANT_BOUND_MS", crate::agc_sync_gate::DIALLED_GRANT_BOUND.as_millis() as u64);
    Value::Object(m)
}

/// **Story 20.10: the sync gate's stated bound** for `dialled` peers this node dialled waiting and a longest hold of `turn` a grant: the node's own
/// `agc_sync_gate::dialled_grant_bound`, so a test tool reads the bound from the node and never recomputes it.
pub fn sync_gate_dialled_grant_bound(dialled: u32, turn: std::time::Duration) -> std::time::Duration {
    crate::agc_sync_gate::dialled_grant_bound(dialled, turn)
}

/// The flag's whole job: the JSON, on one line, for `network` (the default network when `--network` is absent).
pub fn print_constants(network: Option<Network>) -> String {
    constants_json(network.unwrap_or_default()).to_string()
}

#[cfg(test)]
mod story_16_31_print_constants {
    use super::*;

    const WANTED: &[&str] = &[
        "MAX_REWIND_DEPTH", "MAX_BRANCH_LEN", "ROOT_WINDOW_LEN", "AGC_COINBASE_MATURITY_MAINNET", "AGC_COINBASE_MATURITY_TESTNET",
        "AGC_COINBASE_MATURITY_LOCALNET", "AGC_COINBASE_MATURITY", "BLOCKS_PER_EPOCH", "MAX_AWARDS_PER_CITY_PER_BLOCK", "CITY_COUNT",
        "WIRE_ONE_INPUT", "WIRE_TWO_INPUT", "WIRE_ONE_INPUT_FIRST", "WIRE_TWO_INPUT_FIRST", "AGC_FIRST_RELEASE_DEPTH", "DECISION_TERM_EPOCHS", "DECISION_NOTICE_EPOCHS",
        "REMOVAL_WINDOW_EPOCHS", "TERM_CHUNKS_PER_BLOCK", "WORK_PARITY_PERCENT", "MAX_PENDING_CHECKPOINTS", "AGC_RELAY_SEND_DEADLINE_MS", "AGC_RELAY_MAX_ATTEMPTS", "AGC_RELAY_RETRY_DELAY_MS",
        "AGC_RELAY_RETRY_WINDOW_MS", "AGC_BLOCK_RELAY_SEND_DEADLINE_MS", "AGC_PEER_SYNC_POLL_INTERVAL_MS", "AGC_SYNC_GATE_ZERO_WORK_LIMIT_MS",
        "AGC_SYNC_GATE_DIALLED_PERIOD_MS", "AGC_SYNC_GATE_MAX_NO_PROGRESS_GRANTS", "AGC_SYNC_GATE_MAX_DIALLED_WAITERS", "AGC_SYNC_GATE_MAX_TURN_MS",
        "AGC_SYNC_GATE_DIALLED_GRANT_BOUND_MS",
    ];

    #[test]
    fn print_constants_has_every_name_as_an_integer() {
        let v: Value = serde_json::from_str(&print_constants(Some(Network::LocalNet))).unwrap();
        for k in WANTED {
            assert!(v[*k].is_u64(), "{k} missing or not an integer in {v}");
        }
        assert_eq!(v.as_object().unwrap().len(), WANTED.len(), "a name was added: add it to WANTED and to the harness table");
    }

    #[test]
    fn print_constants_follows_the_network_and_the_source() {
        let l: Value = serde_json::from_str(&print_constants(Some(Network::LocalNet))).unwrap();
        let m: Value = serde_json::from_str(&print_constants(Some(Network::MainNet))).unwrap();
        assert_eq!(l["BLOCKS_PER_EPOCH"], 10);
        assert_eq!(l["AGC_COINBASE_MATURITY"], 2);
        assert_eq!(m["BLOCKS_PER_EPOCH"], phase1_math::BLOCKS_PER_EPOCH);
        assert_eq!(m["AGC_COINBASE_MATURITY"], m["MAX_REWIND_DEPTH"]);
        assert_eq!(m["MAX_AWARDS_PER_CITY_PER_BLOCK"], phase1_math::MAX_AWARDS_PER_CITY_PER_BLOCK as u64);
    }
}
