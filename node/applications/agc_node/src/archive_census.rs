// Copyright 2026. The AggoraCoin Project
//
// Story 16.27 (D-815 section 5, D-820): **how many of the peers this node sees keep full blocks.**
//
// What it is: a count, shown in the node's status line (`full_block_peers`), fed by the tip answers the peer poll already receives (no new
// message, no new request): a peer that says its pruning floor is zero keeps every block it applied; a peer that says a floor above zero prunes
// proofs; a peer that says nothing (an older node, or one with no tip yet) is UNKNOWN, never counted as a keeper of full blocks.
//
// What it is not: an input to anything. It is ADVISORY (Story 16.27 Boundaries): no code path refuses, throttles, ranks or syncs differently on it,
// it holds no address beyond the node ids of peers already connected, and it is dropped for a peer the moment that peer disconnects. A peer's claim
// is believed without cost because nothing acts on it; a liar can only change a number a human reads. (`archive_search.rs` reads the same answer by itself, with [`classify`],
// and says there what a lie can cost.) No consensus module reads it
// (`story_16_27_no_consensus_module_reads_the_census_or_the_preset`).

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::{Mutex, OnceLock},
};

use tari_comms::peer_manager::NodeId;
use tari_core::base_node::sync::agc_sync::AgcTipClaim;

/// What a peer said about the blocks it keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeps {
    /// It said its floor and the floor is zero: every block it applied.
    Full,
    /// It said a floor above zero: proofs are pruned below it.
    Pruned,
    /// It said nothing about a floor, or has no tip to speak of.
    Unknown,
}

/// A peer's tip answer, read as what it keeps. `None` (no tip) and a claim that advertises no floor are `Unknown`.
pub fn classify(claim: &Option<AgcTipClaim>) -> Keeps {
    match claim {
        Some(c) if c.floor_advertised && c.pruned_below.is_none() => Keeps::Full,
        Some(c) if c.floor_advertised => Keeps::Pruned,
        _ => Keeps::Unknown,
    }
}

/// The three numbers the status shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub full: usize,
    pub pruned: usize,
    pub unknown: usize,
}

impl fmt::Display for Counts {
    /// `3 (pruned 2, unknown 1)`: the number first, because it is the one the digest reads.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (pruned {}, unknown {})", self.full, self.pruned, self.unknown)
    }
}

/// The table of what each connected peer last said.
#[derive(Default)]
pub struct ArchiveCensus {
    seen: Mutex<HashMap<NodeId, Keeps>>,
}

impl ArchiveCensus {
    /// The node's one census, shared by the poll (which writes) and the status (which reads).
    pub fn global() -> &'static ArchiveCensus {
        static CENSUS: OnceLock<ArchiveCensus> = OnceLock::new();
        CENSUS.get_or_init(ArchiveCensus::default)
    }

    pub fn record(&self, peer: &NodeId, keeps: Keeps) {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).insert(peer.clone(), keeps);
    }

    /// Forget every peer not in `connected`, so the table is bounded by the connection count the node already limits (I-10).
    pub fn retain_connected(&self, connected: &HashSet<NodeId>) {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).retain(|k, _| connected.contains(k));
    }

    pub fn counts(&self) -> Counts {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).values().fold(Counts::default(), |mut c, k| {
            match k {
                Keeps::Full => c.full += 1,
                Keeps::Pruned => c.pruned += 1,
                Keeps::Unknown => c.unknown += 1,
            }
            c
        })
    }
}

#[cfg(test)]
mod tests {
    use tari_common_types::types::FixedHash;

    use super::*;

    fn claim(floor_advertised: bool, pruned_below: Option<u64>) -> Option<AgcTipClaim> {
        Some(AgcTipClaim { height: 10, hash: FixedHash::zero(), work: None, pruned_below, floor_advertised })
    }

    fn node(b: u8) -> NodeId {
        NodeId::try_from([b; NodeId::byte_size()].as_slice()).unwrap()
    }

    #[test]
    fn a_peer_is_full_only_when_it_says_a_zero_floor() {
        assert_eq!(classify(&claim(true, None)), Keeps::Full);
        assert_eq!(classify(&claim(true, Some(500))), Keeps::Pruned);
    }

    #[test]
    fn a_peer_that_advertises_nothing_or_has_no_tip_is_unknown_never_full() {
        assert_eq!(classify(&claim(false, None)), Keeps::Unknown);
        assert_eq!(classify(&claim(false, Some(5))), Keeps::Unknown);
        assert_eq!(classify(&None), Keeps::Unknown);
    }

    #[test]
    fn the_count_over_mixed_peers_none_and_departures() {
        let census = ArchiveCensus::default();
        assert_eq!(census.counts(), Counts::default(), "no peers: all zero");
        census.record(&node(1), Keeps::Full);
        census.record(&node(2), Keeps::Full);
        census.record(&node(3), Keeps::Pruned);
        census.record(&node(4), Keeps::Unknown);
        assert_eq!(census.counts(), Counts { full: 2, pruned: 1, unknown: 1 });
        census.record(&node(2), Keeps::Pruned);
        assert_eq!(census.counts(), Counts { full: 1, pruned: 2, unknown: 1 }, "a peer that changes its answer is counted once, as its last");
        census.retain_connected(&[node(1), node(3)].into_iter().collect());
        assert_eq!(census.counts(), Counts { full: 1, pruned: 1, unknown: 0 }, "a disconnected peer is forgotten");
        assert_eq!(census.counts().to_string(), "1 (pruned 1, unknown 0)");
    }
}
