// Copyright 2026. The AggoraCoin Project
//
// Story 20.16 (D-834, AGC-09 N-5; DW-416, DW-617): **what an operator can do about an eclipse today: name the peers the node always keeps, and
// optionally talk to those alone.** Operator configuration and node-local policy: no wire format, validity rule, constant of `mechanisms.md`
// section 2, key or genesis byte. `[CANDIDATE]`; nothing here clears I-9.
//
// - **`pinned_peers`** (`["<public key hex>::<multiaddr>", ...]`, the same string as `force_sync_peers` and `peer_seeds`): always dialled and redialled
//   (the DHT connectivity actor: `redial_pinned`; a failed dial backs off to ten minutes and is tried again for ever), never trimmed (the allow list: the
//   reaper and `minimize_connections` skip it), never banned (`PeerManager::ban_peer*` refuses a pinned peer and logs it at ERROR: the operator
//   decides), and outside the pool's twelve (the pool neither draws nor counts an allow-listed peer). At most [`MAX_PINNED_PEERS`] (8).
// - **`connect_only`**: the connection manager dials no one but the pinned peers and accepts no one but them (`connect_only_refuses`, at the dial
//   and at the inbound handshake, before the identity exchange). It refuses to start with nothing pinned. Off by default; with it off nothing changes.
// - **`force_sync_peers` is FOLDED into the pinned set** (the old key keeps working): every peer it names is pinned as well, so a peer the operator named
//   for syncing is also dialled for ever and protected at the connection layer. Its sync meaning (the poll syncs from those peers alone, and counts
//   them as dialled: DW-617) is unchanged. The cap counts both lists together, and a note is logged.
// - **What is NOT exempted:** the listener's per-address limit is judged before the handshake, by address, so a pinned peer that dials THIS node is
//   subject to it (list its address in `listener_per_ip_exempt_cidrs`); the node dials its pinned peers itself, which no range limit touches.
use std::{collections::HashSet, str::FromStr};

use tari_comms::peer_manager::{MAX_PINNED_PEERS, NodeId, Peer};
use tari_p2p::peer_seeds::SeedPeer;

/// The two settings, judged once at start-up.
#[derive(Debug, Clone, Default)]
pub struct PinnedSettings {
    /// The peers to pin: `pinned_peers` first, then the `force_sync_peers` entries not already named, no duplicates.
    pub peers: Vec<Peer>,
    pub connect_only: bool,
    /// How many `force_sync_peers` entries were folded in (the caller logs the note when it is above zero)
    pub folded_from_force_sync: usize,
}

/// Reads the settings: `pinned_peers`, `force_sync_peers` (folded) and `connect_only`, and refuses a wrong one BY NAME. `own` is this node's id.
pub fn resolve(pinned: &[String], force_sync: &[String], connect_only: bool, own: &NodeId) -> Result<PinnedSettings, String> {
    let mut peers: Vec<Peer> = Vec::new();
    let mut seen: HashSet<NodeId> = HashSet::new();
    for s in pinned {
        let peer = Peer::from(SeedPeer::from_str(s).map_err(|e| format!("pinned_peers entry {s:?}: {e}"))?);
        if &peer.node_id == own {
            return Err(format!("pinned_peers entry {s:?} is this node itself"));
        }
        if !seen.insert(peer.node_id.clone()) {
            return Err(format!("pinned_peers names the peer {s:?} twice"));
        }
        peers.push(peer);
    }
    let mut folded = 0;
    for s in force_sync {
        let peer = Peer::from(SeedPeer::from_str(s).map_err(|e| format!("force_sync_peers entry {s:?}: {e}"))?);
        if &peer.node_id == own {
            return Err(format!("force_sync_peers entry {s:?} is this node itself"));
        }
        if seen.insert(peer.node_id.clone()) {
            peers.push(peer);
            folded += 1;
        }
    }
    if peers.len() > MAX_PINNED_PEERS {
        return Err(format!(
            "pinned_peers and force_sync_peers name {} peers together; at most {MAX_PINNED_PEERS} may be pinned",
            peers.len()
        ));
    }
    if connect_only && peers.is_empty() {
        return Err("connect_only = true needs at least one peer in pinned_peers (or force_sync_peers): with none, the node would talk to nobody".to_string());
    }
    Ok(PinnedSettings { peers, connect_only, folded_from_force_sync: folded })
}

#[cfg(test)]
mod tests {
    use tari_comms::peer_manager::{NodeIdentity, PeerFeatures};
    use tari_utilities::hex::Hex;

    use super::*;

    fn identity() -> NodeIdentity {
        NodeIdentity::random(&mut rand::rng(), "/ip4/203.0.113.9/tcp/18189".parse().unwrap(), PeerFeatures::COMMUNICATION_NODE)
    }

    fn entry(id: &NodeIdentity) -> String {
        format!("{}::/ip4/203.0.113.9/tcp/18189", id.public_key().to_hex())
    }

    #[test]
    fn story_20_16_the_unconfigured_node_pins_nothing_and_is_not_connect_only() {
        let own = identity();
        let s = resolve(&[], &[], false, own.node_id()).unwrap();
        assert!(s.peers.is_empty() && !s.connect_only && s.folded_from_force_sync == 0, "an unconfigured node is exactly as before");
        assert!(!crate::config::BaseNodeConfig::default().connect_only);
        assert!(crate::config::BaseNodeConfig::default().pinned_peers.is_empty());
    }

    #[test]
    fn story_20_16_a_malformed_entry_is_refused_by_name() {
        let own = identity();
        let e = resolve(&["not a peer".to_string()], &[], false, own.node_id()).unwrap_err();
        assert!(e.contains("pinned_peers entry \"not a peer\""), "{e}");
        let e = resolve(&[], &["nope".to_string()], false, own.node_id()).unwrap_err();
        assert!(e.contains("force_sync_peers entry"), "{e}");
        let a = identity();
        let e = resolve(&[entry(&a), entry(&a)], &[], false, own.node_id()).unwrap_err();
        assert!(e.contains("twice"), "{e}");
        let e = resolve(&[entry(&own)], &[], false, own.node_id()).unwrap_err();
        assert!(e.contains("this node itself"), "{e}");
    }

    #[test]
    fn story_20_16_the_cap_is_enforced_on_the_two_lists_together() {
        let own = identity();
        let ids: Vec<NodeIdentity> = (0..=MAX_PINNED_PEERS).map(|_| identity()).collect();
        let all: Vec<String> = ids.iter().map(entry).collect();
        let ok = resolve(&all[..MAX_PINNED_PEERS], &[], false, own.node_id()).unwrap();
        assert_eq!(ok.peers.len(), MAX_PINNED_PEERS);
        let e = resolve(&all, &[], false, own.node_id()).unwrap_err();
        assert!(e.contains("at most"), "{e}");
        // eight pinned and one more in force_sync_peers is nine together
        let e = resolve(&all[..MAX_PINNED_PEERS], &all[MAX_PINNED_PEERS..], false, own.node_id()).unwrap_err();
        assert!(e.contains("at most"), "{e}");
    }

    #[test]
    fn story_20_16_connect_only_with_nothing_pinned_is_refused_by_name() {
        let own = identity();
        let e = resolve(&[], &[], true, own.node_id()).unwrap_err();
        assert!(e.contains("connect_only"), "{e}");
        let a = identity();
        assert!(resolve(&[entry(&a)], &[], true, own.node_id()).unwrap().connect_only);
    }

    #[test]
    fn story_20_16_force_sync_peers_is_folded_into_the_pinned_set_without_duplicates() {
        let own = identity();
        let (a, b) = (identity(), identity());
        let s = resolve(&[entry(&a)], &[entry(&a), entry(&b)], false, own.node_id()).unwrap();
        assert_eq!(s.peers.len(), 2, "a peer named in both lists is pinned once");
        assert_eq!(s.folded_from_force_sync, 1);
        assert_eq!(s.peers[0].node_id, *a.node_id());
        assert_eq!(s.peers[1].node_id, *b.node_id());
        // the old key alone still gives connect_only something to talk to
        assert!(resolve(&[], &[entry(&b)], true, own.node_id()).is_ok());
    }
}
