// Copyright 2026. The AggoraCoin Project
// SPDX-License-Identifier: BSD-3-Clause

//! What one direct source may make this node store through Join and Discovery messages, and how often one peer's Join
//! is carried on. The rules are those of upstream Tari #8266 and #8342.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use tari_comms::{peer_manager::NodeId, types::CommsPublicKey};

/// The most peers this node did not know that one direct source (see `PeerManager::connection_source`: an address
/// range, or the peer itself on a local network) may have stored within [`SOURCE_BUDGET_WINDOW`], by
/// Join and Discovery messages together. Identities are free, and the dial quota only holds rows out of dialling, it
/// does not stop them being written. Upstream Tari's value.
pub(crate) const MAX_NEW_PEERS_PER_SOURCE: usize = 50;
/// The sliding window of [`MAX_NEW_PEERS_PER_SOURCE`].
pub(crate) const SOURCE_BUDGET_WINDOW: Duration = Duration::from_secs(60 * 60);
/// The most Join origins remembered for the cooldown. The least recently carried on is forgotten first.
const MAX_JOIN_ORIGINS: usize = 10_000;

/// When each direct source last had new peers stored.
#[derive(Debug, Default)]
pub(crate) struct SourceBudget {
    stored_at: HashMap<String, VecDeque<Instant>>,
    /// The new peers charged within the window: a peer that several sources deliver at once is charged once
    charged_peers: HashMap<NodeId, Instant>,
    last_sweep: Option<Instant>,
}

impl SourceBudget {
    /// True if `source` may still have a new peer stored at `now`. Charges nothing.
    pub fn has_headroom(&self, source: &str, now: Instant) -> bool {
        let in_window = self.stored_at.get(source).map_or(0, |times| {
            times
                .iter()
                .filter(|at| now.saturating_duration_since(**at) < SOURCE_BUDGET_WINDOW)
                .count()
        });
        in_window < MAX_NEW_PEERS_PER_SOURCE
    }

    /// Charges `source` for the new peer `peer`. False, with nothing charged, if the source has used its share.
    pub fn try_charge(&mut self, source: &str, peer: &NodeId, now: Instant) -> bool {
        self.sweep(now);
        let fresh = |at: &Instant| now.saturating_duration_since(*at) < SOURCE_BUDGET_WINDOW;
        if self.charged_peers.get(peer).is_some_and(fresh) {
            return true;
        }
        let times = self.stored_at.entry(source.to_string()).or_default();
        while times.front().is_some_and(|at| !fresh(at)) {
            times.pop_front();
        }
        if times.len() >= MAX_NEW_PEERS_PER_SOURCE {
            return false;
        }
        times.push_back(now);
        self.charged_peers.insert(peer.clone(), now);
        true
    }

    /// Forgets expired charges at most once a window, so both maps hold about two windows of charges at most.
    fn sweep(&mut self, now: Instant) {
        let fresh = |at: &Instant| now.saturating_duration_since(*at) < SOURCE_BUDGET_WINDOW;
        if self.last_sweep.as_ref().is_some_and(fresh) {
            return;
        }
        self.last_sweep = Some(now);
        self.stored_at.retain(|_, times| {
            times.retain(fresh);
            !times.is_empty()
        });
        self.charged_peers.retain(|_, at| fresh(at));
    }
}

#[derive(Debug)]
struct Carried {
    at: Instant,
    seq: u64,
    claim_updated_at: DateTime<Utc>,
}

/// The Join origins this node carried on, when, and with which claim. An origin is carried on at most once per
/// cooldown, only with a claim newer than the one it was last carried with, and never with one older than the claim
/// held for it, so that an old Join cannot be replayed.
#[derive(Debug, Default)]
pub(crate) struct JoinCooldown {
    carried: HashMap<CommsPublicKey, Carried>,
    by_age: BTreeMap<(Instant, u64), CommsPublicKey>,
    next_seq: u64,
}

impl JoinCooldown {
    /// True if a Join from `origin`, whose newest claim is `incoming` while `stored` is the newest one already held for
    /// it, is to be carried on. A true answer is recorded. The two may be the same claim: a newcomer that connected
    /// here was stored by its handshake before its Join arrived. A claim on the wire has whole seconds.
    pub fn admit(
        &mut self,
        origin: &CommsPublicKey,
        incoming: Option<DateTime<Utc>>,
        stored: Option<DateTime<Utc>>,
        now: Instant,
        interval: Duration,
    ) -> bool {
        let entry = self.carried.get(origin);
        let Some(incoming) = incoming.filter(|incoming| {
            stored.is_none_or(|stored| incoming.timestamp() >= stored.timestamp()) &&
                entry.is_none_or(|entry| *incoming > entry.claim_updated_at)
        }) else {
            return false;
        };
        if entry.is_some_and(|entry| now.saturating_duration_since(entry.at) < interval) {
            return false;
        }
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        if let Some(previous) = self.carried.insert(origin.clone(), Carried {
            at: now,
            seq,
            claim_updated_at: incoming,
        }) {
            self.by_age.remove(&(previous.at, previous.seq));
        }
        self.by_age.insert((now, seq), origin.clone());
        while self.carried.len() > MAX_JOIN_ORIGINS {
            let Some((_, oldest)) = self.by_age.pop_first() else {
                break;
            };
            self.carried.remove(&oldest);
        }
        true
    }
}

/// The state the DHT handler's tasks share.
#[derive(Debug, Default)]
pub(crate) struct GossipGates {
    pub budget: SourceBudget,
    pub joins: JoinCooldown,
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::test_utils::make_node_identity;

    fn node_id() -> NodeId {
        NodeId::from_public_key(make_node_identity().public_key())
    }

    #[test]
    fn story_20_29_a_sources_budget_of_new_peers_runs_out_and_frees_after_the_window() {
        let mut budget = SourceBudget::default();
        let (source, other) = ("range:ip4:23.1", "range:ip4:23.2");
        let start = Instant::now();
        let first = node_id();
        assert!(budget.try_charge(source, &first, start));
        for _ in 1..MAX_NEW_PEERS_PER_SOURCE {
            assert!(budget.try_charge(source, &node_id(), start));
        }
        assert!(!budget.has_headroom(source, start));
        assert!(!budget.try_charge(source, &node_id(), start));
        // A peer already charged is admitted again, and another source has its own share
        assert!(budget.try_charge(source, &first, start));
        assert!(budget.try_charge(other, &node_id(), start));
        let later = start + SOURCE_BUDGET_WINDOW;
        assert!(budget.has_headroom(source, later));
        assert!(budget.try_charge(source, &node_id(), later));
    }

    #[test]
    fn story_20_29_a_join_is_carried_on_once_per_cooldown_and_never_replayed() {
        let mut joins = JoinCooldown::default();
        let origin = make_node_identity().public_key().clone();
        let interval = Duration::from_secs(600);
        let secs = |n| DateTime::from_timestamp(n, 0);
        let now = Instant::now();
        assert!(joins.admit(&origin, secs(10), None, now, interval));
        assert!(!joins.admit(&origin, secs(10), None, now, interval));
        // The same claim as the stored one is carried on, once; an older one is not
        let other = make_node_identity().public_key().clone();
        assert!(!joins.admit(&other, secs(10), secs(11), now, interval));
        assert!(joins.admit(&other, secs(11), secs(11), now, interval));
        assert!(!joins.admit(&other, secs(11), secs(11), now + interval, interval));
        // Newer, but inside the cooldown
        assert!(!joins.admit(&origin, secs(11), None, now, interval));
        let later = now + interval;
        assert!(!joins.admit(&origin, secs(10), None, later, interval));
        assert!(joins.admit(&origin, secs(11), None, later, interval));
        assert!(!joins.admit(&origin, None, None, later + interval, interval));
    }
}
