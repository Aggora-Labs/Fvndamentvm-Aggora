// Copyright 2026. The AggoraCoin Project
//
// Story 19.13b (D-834, AGC-07; package C-5): **a test-only profile of LocalNet whose difficulty is free to move.** LocalNet's `RandomXM` bounds are `min = max = 1`, so the LWMA window can
// never move there and no test has watched the difficulty algorithm run on LocalNet's constants. A build with the `localnet-free-difficulty` feature, started on LocalNet with
// `AGC_LOCALNET_FREE_DIFFICULTY=1`, has `min = 1` and `max = u64::MAX` and nothing else different (`ConsensusConstants::localnet_with_switch`). The profile is not a fourth network: it is
// LocalNet with that switch, and its genesis differs from the default LocalNet's (the manifest's `proof_of_work` line is a genesis input), so a profile node and a default node refuse
// each other at the genesis hash. This module holds the start gate and the marker; the constants are in `tari_transaction_components`.
//
// `[CANDIDATE]`; a profile on which difficulty can move proves nothing about the algorithm until Story 19.17 runs ten nodes on it.

use tari_common::configuration::Network;

/// The marker string compiled ONLY under `localnet-free-difficulty` (CI greps the release binaries for it, with a positive control). It reaches the binary through the start-up
/// warning of `agc_selector::check_start_network`, which names it.
#[cfg(feature = "localnet-free-difficulty")]
pub const FREE_DIFFICULTY_MARKER: &str = "AGC-LOCALNET-FREE-DIFFICULTY-v1-NOT-FOR-RELEASE";

/// **The start-up gate for the free-difficulty profile.** A build compiled with the feature is honoured on LocalNet alone: on any other network this is an error (even with the
/// variable unset: the BUILD is refused, as every other test feature's is), and on LocalNet a value that is set and is not exactly `1` is an error too. `feature_compiled` is passed
/// so the rule is testable in a build without the feature; without it this is always `Ok` and `value` is never looked at. The message names the marker only in a build that carries it
/// (a default binary must not contain the marker string).
pub fn check_free_difficulty_network(feature_compiled: bool, network: Network, value: Option<&str>) -> Result<(), String> {
    if !feature_compiled {
        return Ok(());
    }
    if network != Network::LocalNet {
        #[cfg(feature = "localnet-free-difficulty")]
        let marker = FREE_DIFFICULTY_MARKER;
        #[cfg(not(feature = "localnet-free-difficulty"))]
        let marker = "";
        return Err(format!(
            "this build carries the localnet-free-difficulty feature ({marker}), which is honoured on LocalNet alone; refusing to start on {network:?}"
        ));
    }
    #[cfg(feature = "localnet-free-difficulty")]
    tari_transaction_components::consensus::ConsensusConstants::parse_free_difficulty(value)?;
    #[cfg(not(feature = "localnet-free-difficulty"))]
    let _ = value;
    Ok(())
}
