// Copyright 2025 The Tari Project
// SPDX-License-Identifier: BSD-3-Clause

//! Exponential same-algorithm proof of work backoff (TIP-RFC-MT-0004).
//!
//! Tari compares competing chain tips by the product of the per-algorithm accumulated difficulties. An algorithm
//! whose difficulty grows much faster than the others therefore produces a larger relative increase per block and
//! can reorg the other algorithms disproportionately often. To counter this, a run of `r` consecutive blocks of the
//! same PoW algorithm multiplies that algorithm's target time by `m = min(2^(r-1), MAX_POW_BACKOFF_MODIFIER)`. Any
//! block of a different algorithm resets the run.
//!
//! Each PoW algorithm is its own penalty scope. AGC has a single algorithm, `RandomXM` (Story 2.2), and runs every
//! network with `pow_backoff_cap == 1`, which disables the backoff; the machinery stays because the cap is a
//! consensus constant.
//!
//! The modifier enters the LWMA only through `target_time`, so it is equivalent to multiplying the computed target
//! difficulty by `m`. No new header fields are needed: the modifier is recomputable from the PoW algorithms of the
//! preceding headers, with at most [`MAX_BACKOFF_RUN_LOOKBACK`] headers of lookback beyond the start of the LWMA
//! window.

use std::cmp::min;

use tari_transaction_components::{consensus::consensus_constants::POW_BACKOFF_CAP, tari_proof_of_work::PowAlgorithm};

/// `M_MAX` - the maximum backoff modifier that a run of same-algorithm blocks can accrue.
pub const MAX_POW_BACKOFF_MODIFIER: u64 = 32;

/// `log2(M_MAX)` - the number of headers of lookback needed (beyond the start of an LWMA window) to derive the
/// modifier of the oldest block in that window exactly. If the entire lookback is a single algorithm the run is at
/// least `MAX_BACKOFF_RUN_LOOKBACK + 1` long and the modifier is capped anyway, so no deeper walk is ever required.
pub const MAX_BACKOFF_RUN_LOOKBACK: usize = MAX_BACKOFF_RUN_EXPONENT as usize;

/// The same value as [`MAX_BACKOFF_RUN_LOOKBACK`], as the exponent type used by `u64::pow`.
const MAX_BACKOFF_RUN_EXPONENT: u32 = MAX_POW_BACKOFF_MODIFIER.ilog2();

// The consensus constants live in a lower level crate and therefore carry their own copy of the cap. The scaled LWMA
// arithmetic is only exact if the two agree, so tie them together at compile time rather than in a unit test.
const _: () = assert!(
    POW_BACKOFF_CAP == MAX_POW_BACKOFF_MODIFIER,
    "consensus POW_BACKOFF_CAP must equal MAX_POW_BACKOFF_MODIFIER"
);
// A power of two keeps `2^r` reachable exactly and bounds the de-normalisation ratio by `MAX_POW_BACKOFF_MODIFIER`.
const _: () = assert!(
    MAX_POW_BACKOFF_MODIFIER.is_power_of_two(),
    "MAX_POW_BACKOFF_MODIFIER must be a power of two"
);
const _: () = assert!(
    2u64.pow(MAX_BACKOFF_RUN_EXPONENT) == MAX_POW_BACKOFF_MODIFIER,
    "MAX_BACKOFF_RUN_LOOKBACK must be log2(MAX_POW_BACKOFF_MODIFIER)"
);

/// Tracks the trailing run of same-algorithm blocks so that the backoff modifier can be derived from headers alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PowBackoffTracker {
    last: Option<PowAlgorithm>,
    run_len: u32,
}

impl PowBackoffTracker {
    /// Creates a new, empty tracker.
    pub fn new() -> Self {
        Self::default()
    }

    /// The modifier a block of `algo` would pay when appended to the tracked chain. A `cap` of 1 (or 0) disables the
    /// backoff entirely, which is how the pre-fork behaviour is preserved.
    ///
    /// The result is always capped at [`MAX_POW_BACKOFF_MODIFIER`] regardless of `cap`. That bound is relied upon by
    /// the LWMA: it is what guarantees `adjusted_target / target <= MAX_POW_BACKOFF_MODIFIER`, which in turn keeps the
    /// scaled solve time arithmetic free of overflow. `check_pow_backoff_cap` rejects out of range caps at
    /// construction, so this clamp is only a defence in depth.
    pub fn modifier_for(&self, algo: PowAlgorithm, cap: u64) -> u64 {
        if cap <= 1 {
            return 1;
        }
        match self.last {
            Some(last) if last == algo => min(min(2u64.pow(self.run_len), cap), MAX_POW_BACKOFF_MODIFIER),
            _ => 1,
        }
    }

    /// Appends a block of `algo` to the tracked chain.
    pub fn push(&mut self, algo: PowAlgorithm) {
        if self.last == Some(algo) {
            // Saturate so that `2u64.pow(run_len)` can never overflow. Any run longer than the lookback is capped.
            self.run_len = min(self.run_len.saturating_add(1), MAX_BACKOFF_RUN_EXPONENT);
        } else {
            self.last = Some(algo);
            self.run_len = 1;
        }
    }

    /// The algorithm of the most recently pushed block, if any.
    pub fn last_algo(&self) -> Option<PowAlgorithm> {
        self.last
    }

    /// The length of the trailing run of same-algorithm blocks (saturated at [`MAX_BACKOFF_RUN_LOOKBACK`]).
    pub fn run_len(&self) -> u32 {
        self.run_len
    }
}

/// Validates a `pow_backoff_cap` from the consensus constants. The cap must be a power of two no greater than
/// [`MAX_POW_BACKOFF_MODIFIER`]; `1` means the backoff is disabled.
pub fn check_pow_backoff_cap(cap: u64) -> Result<(), String> {
    if cap == 0 || !cap.is_power_of_two() || cap > MAX_POW_BACKOFF_MODIFIER {
        return Err(format!(
            "pow_backoff_cap must be a power of two in 1..={MAX_POW_BACKOFF_MODIFIER}, but {cap} was given"
        ));
    }
    Ok(())
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("MAX_POW_BACKOFF_MODIFIER", MAX_POW_BACKOFF_MODIFIER.to_string()),
    ]
}

#[cfg(test)]
mod test {
    use super::*;

    const CAP: u64 = MAX_POW_BACKOFF_MODIFIER;

    #[test]
    fn empty_tracker_has_no_penalty() {
        let tracker = PowBackoffTracker::new();
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, CAP), 1);
    }

    #[test]
    fn run_doubles_the_modifier_up_to_the_cap() {
        let mut tracker = PowBackoffTracker::new();
        // The first RandomXM block after nothing pays nothing
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, CAP), 1);
        tracker.push(PowAlgorithm::RandomXM);
        // r = 2 => 2^1
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, CAP), 2);
        tracker.push(PowAlgorithm::RandomXM);
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, CAP), 4);
        tracker.push(PowAlgorithm::RandomXM);
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, CAP), 8);
        tracker.push(PowAlgorithm::RandomXM);
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, CAP), 16);
        tracker.push(PowAlgorithm::RandomXM);
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, CAP), 32);
        // Capped from here on, no overflow no matter how long the run gets
        for _ in 0..1000 {
            tracker.push(PowAlgorithm::RandomXM);
            assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, CAP), 32);
        }
    }

    // AGC accepts Monero-merge-mined RandomX only (Story 2.2): there is no second algorithm to reset a run, so the
    // "different algorithm resets the run" behaviour is unreachable and the two-algorithm scope tests are gone with
    // it.

    #[test]
    fn cap_of_one_disables_the_backoff() {
        let mut tracker = PowBackoffTracker::new();
        for _ in 0..10 {
            tracker.push(PowAlgorithm::RandomXM);
            assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, 1), 1);
            assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, 0), 1);
        }
    }

    #[test]
    fn a_lower_cap_clamps_the_modifier() {
        let mut tracker = PowBackoffTracker::new();
        for _ in 0..10 {
            tracker.push(PowAlgorithm::RandomXM);
        }
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, 4), 4);
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, 8), 8);
    }

    #[test]
    fn a_short_run_is_not_capped_by_a_large_cap() {
        let mut tracker = PowBackoffTracker::new();
        tracker.push(PowAlgorithm::RandomXM);
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, 32), 2);
        assert_eq!(tracker.modifier_for(PowAlgorithm::RandomXM, 2), 2);
    }

    #[test]
    fn it_validates_the_configured_cap() {
        for good in [1u64, 2, 4, 8, 16, 32] {
            assert!(check_pow_backoff_cap(good).is_ok(), "{good}");
        }
        for bad in [0u64, 3, 5, 6, 24, 64, u64::MAX] {
            assert!(check_pow_backoff_cap(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_modifier_never_exceeds_the_compile_time_cap() {
        // Even a nonsensical cap that slipped past validation cannot break the LWMA's overflow bound
        let mut tracker = PowBackoffTracker::new();
        for _ in 0..10 {
            tracker.push(PowAlgorithm::RandomXM);
            assert!(tracker.modifier_for(PowAlgorithm::RandomXM, u64::MAX) <= MAX_POW_BACKOFF_MODIFIER);
            assert!(tracker.modifier_for(PowAlgorithm::RandomXM, 1024) <= MAX_POW_BACKOFF_MODIFIER);
        }
    }

    // AGC has no history to grandfather (Story 2.2): the backoff is disabled from genesis on every network, so
    // `pow_backoff_cap` is 1 everywhere and no long RandomX run is ever penalised.
    #[test]
    fn the_backoff_is_disabled_from_genesis_on_every_network() {
        use tari_common::configuration::Network;
        use tari_transaction_components::consensus::{
            ConsensusConstants,
            consensus_constants::POW_BACKOFF_DISABLED,
        };

        for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
            for constants in ConsensusConstants::for_network(network) {
                assert_eq!(
                    constants.pow_backoff_cap(),
                    POW_BACKOFF_DISABLED,
                    "{network}: backoff cap is not disabled"
                );
            }
        }
    }

    #[test]
    fn every_configured_cap_is_valid() {
        use tari_common::configuration::Network;
        use tari_transaction_components::consensus::ConsensusConstants;

        for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
            for constants in ConsensusConstants::for_network(network) {
                assert!(
                    check_pow_backoff_cap(constants.pow_backoff_cap()).is_ok(),
                    "{network} has an invalid pow_backoff_cap {}",
                    constants.pow_backoff_cap()
                );
            }
        }
    }

    #[test]
    fn run_len_saturates_at_the_lookback() {
        let mut tracker = PowBackoffTracker::new();
        for _ in 0..100 {
            tracker.push(PowAlgorithm::RandomXM);
        }
        assert_eq!(tracker.run_len(), MAX_BACKOFF_RUN_EXPONENT);
        assert_eq!(tracker.last_algo(), Some(PowAlgorithm::RandomXM));
    }
}
