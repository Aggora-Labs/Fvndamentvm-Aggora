// Copyright 2026. The AggoraCoin Project
//
// Story 20.19 (D-834, E15, N-8): **a penalty that follows the address range.** A ban is by identity, and an identity is a hash of a key that costs
// nothing, so a banned attacker returned for the price of a new key. This is a second, smaller penalty that stays with the ADDRESS RANGE the ban
// came from, beside the bans by identity: it makes an identity cost an address, never a key.
//
// ## What it does
//
// Each ban of a peer (`agc_ban::units_for`, by `FaultClass::term`: a long ban adds [`LONG_BAN_UNITS`], a short one [`SHORT_BAN_UNITS`]) adds to the range of the address the peer was
// connected on. The score loses one unit every [`UNIT_DECAY`]. A range at or over [`PENALTY_THRESHOLD`] has its NEW identities read by the sync gate as
// strangers of the LOWEST class (`Class::Penalised`): behind every other stranger, still served when the gate is free after the same seasoning and
// the same one-turn-per-range rule.
//
// ## What it never does
//
// * **It never refuses a connection, a poll or a sync.** It only lowers a place in a queue. An honest peer behind a shared address (a campus, a carrier's NAT)
//   is served as any stranger is, only after the others; the first honest block it delivers makes it `Proven`, and a proven identity is never read here.
// * **It is never applied to a dialled, pinned or proven peer** (`SyncGate::class_of_in`): those classes are decided before the range is read, so an attacker
//   cannot aim the penalty at a neighbour this node trusts. A peer the node dialled, or `force_sync_peers` or a pin names, is `Dialed` whatever its range.
// * **It is never applied to loopback, an exempt source, an onion service or a proxied name** (the range is `None` or not an IP range). One onion ban would
//   otherwise penalise every Tor user at once, and an onion address costs nothing, so the range would say nothing.
//
// ## The range
//
// The range is `tari_comms::connection_manager::pool_address_group`, the ONE function Stories 18.9, 20.3 and 20.10 (and `table_group`, 20.15b) read an address with:
// an IPv4 /16 or an IPv6 /32. The spec names a /24 and a /48; a second, finer function was ruled out ("never a second one"), so the range here is the
// pool's. It is the coarser, and the cost of that is stated in `docs/design.md`: more honest neighbours share a range with an attacker.
//
// ## Bounds, and why an attacker cannot flush a real penalty
//
// At most [`MAX_RANGES_PENALISED`] ranges, a score at most [`MAX_UNITS`]. A full table first drops ranges whose score has decayed to nothing. If it is still
// full, a NEW range is recorded only by replacing the range with the lowest score, and only if that score is STRICTLY LOWER than the newcomer's (a newcomer
// starts at one ban's units, at most [`LONG_BAN_UNITS`]); otherwise the newcomer is not recorded. So (1) an attacker who creates many small penalties
// (short bans, one unit each) displaces only other one-unit penalties and never a range that is over the threshold, and (2) to displace a range that is
// over the threshold it needs a LONG ban from a range of its own, which costs it a live address range per entry and still replaces only the lowest. The
// price of a flush is therefore a whole table of address ranges, each banned for a protocol fault; a botnet of that many ranges is the stated limit.
//
// ## Which range a ban belongs to
//
// The range of the address the banned peer is CONNECTED on (`ConnectivityBanSink::ban`, read before the ban disconnects it). A peer that sent its fault and
// hung up has no connection by then, so the range the poll last saw it on stands in (`observe`, bounded by [`MAX_PEERS_SEEN`]). Never an address the peer CLAIMS
// (it is free to name any, and would aim the penalty at a victim's range). A peer the poll never saw and that is gone has none: no penalty is invented.
// Known limits (stated in `docs/design.md`): a peer that faults and closes within a poll before it was ever seen; a `seen` map flushed by many inbound identities;
// and the faults of a pinned or dialled peer, which still feed its own range (a ban of a pinned peer is refused by the peer manager, but its range still hears of the fault).
//
// ## Kept across a restart
//
// `agc_standing.dat` (version 2) keeps the table: each row a range and its score as of the write; the time the node was down decays it (a clock gone
// back counts as none, a score over [`MAX_UNITS`] is cut, a score gone is dropped). A version 1 file loads, with no ranges.
//
// Node policy, never consensus, never `mechanisms.md` §2. `[CANDIDATE]`; nothing here clears I-9.
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::Duration,
};

use tari_comms::{connection_manager::{pool_address_group, PoolAddressGroup}, multiaddr::Multiaddr};
use tokio::time::Instant;

/// **One unit of penalty lasts this long.** A long ban (2 h) adds [`LONG_BAN_UNITS`] = 4 units, so a range stays over [`PENALTY_THRESHOLD`] for the 3 steps that
/// take 4 to 1 (the score is 2 or more until the third step has passed): 18 h from a single long ban, nine times the ban itself, so an identity that returns
/// the next hour from a new key still finds its range penalised, and a range that has been quiet for 18 h is clean again.
pub const UNIT_DECAY: Duration = Duration::from_secs(6 * 60 * 60);

/// A long ban (`BanTerm::Long`: a protocol violation) adds this many units to its range.
pub const LONG_BAN_UNITS: u32 = 4;

/// A short ban (`BanTerm::Short`: a stalled stream, bad pieces) adds this many. A stall is something an honest peer on a bad link can cause, so it takes
/// [`PENALTY_THRESHOLD`] of them to penalise a range.
pub const SHORT_BAN_UNITS: u32 = 1;

/// A range at or over this score has its new identities read as the lowest class: one long ban, or two short ones within the decay time.
pub const PENALTY_THRESHOLD: u32 = 2;

/// No range holds more than this. A range can therefore be over the threshold for at most `(MAX_UNITS - PENALTY_THRESHOLD + 1) x UNIT_DECAY` = 90 h after
/// its last ban, however many bans it earned (a bound on how long a shared address can stay penalised).
pub const MAX_UNITS: u32 = 16;

/// The most address ranges the table holds (I-10). Each is 21 bytes in the standing file.
pub const MAX_RANGES_PENALISED: usize = 1_024;

/// The penalised range of an address: its IPv4 /16 or IPv6 /32 as [`pool_address_group`] reads it, and `None` for loopback, an onion service, a name and a
/// memory address (nothing to penalise: see the module comment).
pub fn penalisable_range(address: &Multiaddr) -> Option<IpAddr> {
    match pool_address_group(address, &[])? {
        PoolAddressGroup::Ip(first) => Some(first),
        PoolAddressGroup::Onion | PoolAddressGroup::ProxiedName => None,
    }
}

#[derive(Clone, Copy, Debug)]
struct Entry {
    score: u32,
    as_of: Instant,
}

impl Entry {
    fn at(&self, now: Instant) -> u32 {
        let steps = now.saturating_duration_since(self.as_of).as_secs() / UNIT_DECAY.as_secs();
        u32::try_from(steps).map_or(0, |s| self.score.saturating_sub(s))
    }
}

/// The bounded table of penalties by address range.
#[derive(Debug, Default)]
pub struct RangePenalties {
    table: Mutex<HashMap<IpAddr, Entry>>,
    /// The range each connected peer was last seen on (by the poll), so a ban that arrives after the peer hung up is still carried to its range.
    seen: Mutex<HashMap<Vec<u8>, (IpAddr, Instant)>>,
}

/// The most peers whose range is remembered (the node's connections are far fewer; this bounds the map over a long run).
pub const MAX_PEERS_SEEN: usize = 2_048;

/// A remembered range older than this is forgotten when the map is full (a peer is polled every few seconds while it is connected).
pub const SEEN_TTL: Duration = Duration::from_secs(60 * 60);

impl RangePenalties {
    pub fn new() -> Self {
        Self::default()
    }

    /// The poll saw `peer` connected on `range`. Bounded by [`MAX_PEERS_SEEN`]: at the cap the entries older than [`SEEN_TTL`] go, then the oldest.
    pub fn observe(&self, peer: &[u8], range: IpAddr, now: Instant) {
        let mut m = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() >= MAX_PEERS_SEEN && !m.contains_key(peer) {
            m.retain(|_, (_, at)| now.saturating_duration_since(*at) < SEEN_TTL);
            if m.len() >= MAX_PEERS_SEEN {
                if let Some(oldest) = m.iter().min_by_key(|(_, (_, at))| *at).map(|(k, _)| k.clone()) {
                    m.remove(&oldest);
                }
            }
        }
        m.insert(peer.to_vec(), (range, now));
    }

    /// The range `peer` was last seen on, if the poll saw it.
    /// An entry older than [`SEEN_TTL`] is not returned (it is filtered here, whether or not the map is full).
    pub fn last_seen_range(&self, peer: &[u8], now: Instant) -> Option<IpAddr> {
        self.seen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(peer)
            .filter(|(_, at)| now.saturating_duration_since(*at) < SEEN_TTL)
            .map(|(r, _)| *r)
    }

    /// A ban that earns `units` (`agc_ban::units_for`: [`LONG_BAN_UNITS`], [`SHORT_BAN_UNITS`], or none) came from `range`. Returns whether the range's penalty
    /// was recorded.
    pub fn note_ban(&self, range: IpAddr, units: u32, now: Instant) -> bool {
        if units == 0 {
            return false;
        }
        let mut t = self.table.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = t.get_mut(&range) {
            // the whole steps that have run are spent; the fraction of a step is kept, so a ban never shortens what is left of the step
            let steps = now.saturating_duration_since(e.as_of).as_secs() / UNIT_DECAY.as_secs();
            let current = e.at(now);
            e.score = current.saturating_add(units).min(MAX_UNITS);
            e.as_of += UNIT_DECAY.saturating_mul(u32::try_from(steps).unwrap_or(u32::MAX));
            return true;
        }
        let units = units.min(MAX_UNITS);
        if t.len() >= MAX_RANGES_PENALISED {
            t.retain(|_, e| e.at(now) > 0);
            if t.len() >= MAX_RANGES_PENALISED {
                // Full of live penalties: only a STRICTLY lower one makes room, so small penalties never push out a bigger one.
                let lowest = t.iter().min_by_key(|(_, e)| (e.at(now), e.as_of)).map(|(k, e)| (*k, e.at(now)));
                match lowest {
                    Some((k, score)) if score < units => {
                        t.remove(&k);
                    },
                    _ => return false,
                }
            }
        }
        t.insert(range, Entry { score: units, as_of: now });
        true
    }

    /// The range's score now.
    pub fn score_at(&self, range: IpAddr, now: Instant) -> u32 {
        self.table.lock().unwrap_or_else(|e| e.into_inner()).get(&range).map_or(0, |e| e.at(now))
    }

    /// Is `range` over the threshold? `None` (no range: loopback, an exempt source, an onion) never is.
    pub fn is_penalised(&self, range: Option<PoolAddressGroup>, now: Instant) -> bool {
        match range {
            Some(PoolAddressGroup::Ip(ip)) => self.score_at(ip, now) >= PENALTY_THRESHOLD,
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn seen_len(&self) -> usize {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.table.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// What a restart keeps: every range with a score left, and the score now.
    pub fn snapshot(&self) -> Vec<(IpAddr, u32)> {
        let now = Instant::now();
        self.table.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, e)| (*k, e.at(now))).filter(|(_, s)| *s > 0).collect()
    }

    /// Put a range back with `score` (cut to [`MAX_UNITS`]). Bounded as a new ban is. Returns whether it is held.
    pub fn restore(&self, range: IpAddr, score: u32) -> bool {
        if score == 0 {
            return false;
        }
        let now = Instant::now();
        let mut t = self.table.lock().unwrap_or_else(|e| e.into_inner());
        let score = score.min(MAX_UNITS);
        if t.len() >= MAX_RANGES_PENALISED && !t.contains_key(&range) {
            return false;
        }
        t.insert(range, Entry { score, as_of: now });
        true
    }
}
