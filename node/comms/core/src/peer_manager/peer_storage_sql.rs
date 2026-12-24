//  Copyright 2019 The Tari Project
//
//  Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
//  following conditions are met:
//
//  1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
//  disclaimer.
//
//  2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//  following disclaimer in the documentation and/or other materials provided with the distribution.
//
//  3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
//  products derived from this software without specific prior written permission.
//
//  THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
//  INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
//  DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
//  SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
//  SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//  WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
//  USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::{cmp::min, collections::HashMap, time::Duration};

use chrono::NaiveDateTime;
use log::*;
use multiaddr::Multiaddr;

use crate::{
    net_address::{MultiaddressesWithStats, PeerAddressSource},
    peer_manager::{
        NodeId,
        PeerFeatures,
        PeerFlags,
        PeerManagerError,
        database::{GarbageCollectionStats, PeerDatabaseSql, ThisPeerIdentity},
        peer::Peer,
        peer_id::PeerId,
    },
    types::{CommsDatabase, CommsPublicKey, TransportProtocol},
};

const LOG_TARGET: &str = "comms::peer_manager::peer_storage_sql";
// The maximum number of peers to return in peer manager
const PEER_MANAGER_SYNC_PEERS: usize = 100;
// Absolute hard ceiling on the number of peers served in a single discovery response, regardless of what the caller
// requests or how the serve limit is configured. Acts as a safety margin so a peer cannot request an unbounded number
// of peers. Matches the DHT RPC per-request maximum (`DHT_RPC_MAX_PEERS_PER_REQUEST`).
const MAX_DISCOVERY_SYNC_PEERS: usize = 500;
// The maximum amount of time a peer can be inactive before being considered stale:
// ((5 days, 24h, 60m, 60s)/2 = 2.5 days)
pub const STALE_PEER_THRESHOLD_DURATION: Duration = Duration::from_secs(5 * 24 * 60 * 60 / 2);

/// PeerStorageSql provides a mechanism to keep a datastore and a local copy of all peers in sync and allow fast
/// searches using the node_id, public key or net_address of a peer.
#[derive(Clone)]
pub struct PeerStorageSql {
    peer_db: PeerDatabaseSql,
}

impl PeerStorageSql {
    /// Constructs a new PeerStorageSql, with indexes populated from the given datastore
    pub fn new_indexed(database: PeerDatabaseSql) -> Result<PeerStorageSql, PeerManagerError> {
        trace!(
            target: LOG_TARGET,
            "Peer storage is initialized. {} total entries.",
            database.size(),
        );

        Ok(PeerStorageSql { peer_db: database })
    }

    /// Get this peer's identity
    pub fn this_peer_identity(&self) -> ThisPeerIdentity {
        self.peer_db.this_peer_identity()
    }

    /// Get the size of the database
    pub fn count(&self) -> usize {
        self.peer_db.size()
    }

    /// See [`PeerDatabaseSql::add_or_update_peer_from_source`]
    pub fn add_or_update_peer_from_source(&self, peer: Peer, source: &str) -> Result<PeerId, PeerManagerError> {
        Ok(self.peer_db.add_or_update_peer_from_source(peer, source)?)
    }

    /// See [`PeerDatabaseSql::add_or_update_connected_peer`]
    pub fn add_or_update_connected_peer(&self, peer: Peer, source: &str) -> Result<PeerId, PeerManagerError> {
        Ok(self.peer_db.add_or_update_connected_peer(peer, source)?)
    }

    /// See [`PeerDatabaseSql::add_or_update_peer_relayed_by`]
    pub fn add_or_update_peer_relayed_by(&self, peer: Peer, relayer: &NodeId) -> Result<PeerId, PeerManagerError> {
        Ok(self.peer_db.add_or_update_peer_relayed_by(peer, relayer)?)
    }

    /// See [`PeerDatabaseSql::connection_source`]
    pub fn connection_source(&self, node_id: &NodeId) -> Result<String, PeerManagerError> {
        Ok(self.peer_db.connection_source(node_id)?)
    }

    /// See [`PeerDatabaseSql::add_or_update_dialled_peer`]
    pub fn add_or_update_dialled_peer(&self, peer: Peer, connected_from: &str) -> Result<PeerId, PeerManagerError> {
        Ok(self.peer_db.add_or_update_dialled_peer(peer, connected_from)?)
    }

    #[cfg(test)]
    pub(crate) fn source_columns(
        &self,
        node_id: &NodeId,
    ) -> Result<(Option<String>, Option<String>), PeerManagerError> {
        Ok(self.peer_db.source_columns(node_id)?)
    }

    /// Adds or updates a peer and sets the last connection as successful.
    /// If the peer is marked as offline, it will be unmarked.
    pub fn add_or_update_peer(&self, peer: Peer) -> Result<PeerId, PeerManagerError> {
        Ok(self.peer_db.add_or_update_peer(peer)?)
    }

    /// Adds a peer an online peer if the peer does not already exist. When a peer already
    /// exists, the stored version will be replaced with the newly provided peer.
    pub fn add_or_update_online_peer(
        &self,
        pubkey: &CommsPublicKey,
        node_id: &NodeId,
        addresses: &[Multiaddr],
        peer_features: &PeerFeatures,
        source: &PeerAddressSource,
    ) -> Result<Peer, PeerManagerError> {
        Ok(self
            .peer_db
            .add_or_update_online_peer(pubkey, node_id, addresses, peer_features, source)?)
    }

    /// The peer with the specified node id will be soft deleted (marked as deleted)
    pub fn soft_delete_peer(&self, node_id: &NodeId) -> Result<(), PeerManagerError> {
        self.peer_db.soft_delete_peer(node_id)?;
        Ok(())
    }

    /// Find the peer with the provided NodeID
    pub fn get_peer_by_node_id(&self, node_id: &NodeId) -> Result<Option<Peer>, PeerManagerError> {
        Ok(self.peer_db.get_peer_by_node_id(node_id)?)
    }

    /// Get all peers based on a list of their node_ids
    pub fn get_peers_by_node_ids(&self, node_ids: &[NodeId]) -> Result<Vec<Peer>, PeerManagerError> {
        Ok(self.peer_db.get_peers_by_node_ids(node_ids)?)
    }

    /// Get all peers based on a list of their node_ids
    pub fn get_peer_public_keys_by_node_ids(
        &self,
        node_ids: &[NodeId],
    ) -> Result<Vec<CommsPublicKey>, PeerManagerError> {
        Ok(self.peer_db.get_peer_public_keys_by_node_ids(node_ids)?)
    }

    /// Get all banned peers
    pub fn get_banned_peers(&self) -> Result<Vec<Peer>, PeerManagerError> {
        Ok(self.peer_db.get_banned_peers()?)
    }

    pub fn find_all_starts_with(&self, partial: &[u8]) -> Result<Vec<Peer>, PeerManagerError> {
        Ok(self.peer_db.find_all_peers_match_partial_key(partial)?)
    }

    /// Find the peer with the provided PublicKey
    pub fn find_by_public_key(&self, public_key: &CommsPublicKey) -> Result<Option<Peer>, PeerManagerError> {
        Ok(self.peer_db.get_peer_by_public_key(public_key)?)
    }

    /// Check if a peer exist using the specified public_key
    pub fn exists_public_key(&self, public_key: &CommsPublicKey) -> Result<bool, PeerManagerError> {
        if let Ok(val) = self.peer_db.peer_exists_by_public_key(public_key) {
            Ok(val.is_some())
        } else {
            Ok(false)
        }
    }

    /// Check if a peer exist using the specified node_id
    pub fn exists_node_id(&self, node_id: &NodeId) -> Result<bool, PeerManagerError> {
        if let Ok(val) = self.peer_db.peer_exists_by_node_id(node_id) {
            Ok(val.is_some())
        } else {
            Ok(false)
        }
    }

    /// Return the peer by corresponding to the provided NodeId if it is not banned
    pub fn direct_identity_node_id(&self, node_id: &NodeId) -> Result<Peer, PeerManagerError> {
        let peer = self
            .get_peer_by_node_id(node_id)?
            .ok_or(PeerManagerError::peer_not_found(node_id))?;

        if peer.is_banned() {
            Err(PeerManagerError::BannedPeer)
        } else {
            Ok(peer)
        }
    }

    /// Return the peer by corresponding to the provided public key if it is not banned
    pub fn direct_identity_public_key(&self, public_key: &CommsPublicKey) -> Result<Peer, PeerManagerError> {
        let peer = self
            .find_by_public_key(public_key)?
            .ok_or(PeerManagerError::peer_not_found(&NodeId::from_public_key(public_key)))?;

        if peer.is_banned() {
            Err(PeerManagerError::BannedPeer)
        } else {
            Ok(peer)
        }
    }

    /// Return all peers, optionally filtering on supplied feature
    pub fn all(&self, features: Option<PeerFeatures>) -> Result<Vec<Peer>, PeerManagerError> {
        Ok(self.peer_db.get_all_peers(features)?)
    }

    /// Return "good" peers for syncing
    /// Criteria:
    ///  - Peer is not banned
    ///  - Peer has been seen within a defined time span (within the threshold). If there is no such peer to serve, and
    ///    the request is not for clients only, unverified nodes are served instead (`unverified_peers_for_sync`)
    ///  - Returns at most the caller's configured serve cap `max_n`, itself bounded by the absolute hard ceiling
    ///    `MAX_DISCOVERY_SYNC_PEERS` (safety margin so a peer cannot request an unbounded number of peers). A `max_n`
    ///    of 0 falls back to the hard ceiling.
    ///  - A requested `n` of 0 means "as many as the cap allows"
    ///  - Peers has an address that is reachable - with supported transport protocols
    pub fn discovery_syncing(
        &self,
        mut n: usize,
        excluded_peers: &[NodeId],
        features: Option<PeerFeatures>,
        external_addresses_only: bool,
        max_n: usize,
    ) -> Result<Vec<Peer>, PeerManagerError> {
        // The configured serve limit (`max_peers_to_sync_per_round`, supplied by the DHT RPC service) lets a node
        // serve as many peers as its peers are willing to request, but it is never allowed above the absolute hard
        // ceiling so a misconfigured node or a client requesting a huge `n` cannot force an unbounded response.
        let cap = if max_n == 0 {
            MAX_DISCOVERY_SYNC_PEERS
        } else {
            min(max_n, MAX_DISCOVERY_SYNC_PEERS)
        };
        // Serve the smaller of the client's request and our cap. A requested `n` of 0 means "as many as the cap".
        if n == 0 {
            n = cap;
        } else {
            n = min(n, cap);
        }

        let reached = self.peer_db.get_n_random_active_peers(
            n,
            excluded_peers,
            features,
            None,
            Some(STALE_PEER_THRESHOLD_DURATION),
            external_addresses_only,
            &[],
        )?;
        if !reached.is_empty() || features == Some(PeerFeatures::COMMUNICATION_CLIENT) {
            return Ok(reached);
        }
        self.unverified_peers_for_sync(n, excluded_peers, external_addresses_only)
    }

    /// What a node that has reached nobody it can serve answers a peer sync with: unbanned nodes, as the dial
    /// selection offers them (so none held over its source's quota or failed on every address). Without this a seed
    /// whose peers have all connected in would teach a joining node nothing. The receiver trusts none of it: it holds
    /// every row of a reply to this node's quota and marks none seen.
    fn unverified_peers_for_sync(
        &self,
        n: usize,
        excluded_peers: &[NodeId],
        external_addresses_only: bool,
    ) -> Result<Vec<Peer>, PeerManagerError> {
        // The candidate query also takes a peer for an internal address, and external-only serving drops such a peer
        // below. So that it does not use up a place in the reply, `n` is applied after that filter
        let limit = if external_addresses_only {
            MAX_DISCOVERY_SYNC_PEERS
        } else {
            n
        };
        let mut peers = self.peer_db.get_available_dial_candidates(
            excluded_peers,
            Some(limit),
            &[],
            true,
            true,
            0,
            &HashMap::new(),
            NaiveDateTime::MIN,
        )?;
        if external_addresses_only {
            for peer in &mut peers {
                // A failed external address is not served just because an internal one of the peer has not failed
                let external = peer
                    .addresses
                    .iter()
                    .filter(|a| a.is_external() && a.last_failed_reason().is_none())
                    .cloned()
                    .collect::<Vec<_>>();
                peer.addresses = MultiaddressesWithStats::new(external);
            }
            peers.retain(|peer| !peer.addresses.is_empty());
            peers.truncate(n);
        }
        Ok(peers)
    }

    /// Compile a list of all known peers
    pub fn get_not_banned_or_deleted_peers(&self) -> Result<Vec<Peer>, PeerManagerError> {
        Ok(self
            .peer_db
            .get_n_not_banned_or_deleted_peers(PEER_MANAGER_SYNC_PEERS)?)
    }

    /// Get available dial candidates that are communication nodes, not banned, not deleted, reachable,
    /// optionally not failed, optionally at random, and not in the excluded node IDs list
    pub fn get_available_dial_candidates(
        &self,
        exclude_node_ids: &[NodeId],
        limit: Option<usize>,
        transport_protocols: &[TransportProtocol],
        exclude_failed: bool,
        randomize: bool,
        max_per_netgroup: usize,
        netgroups_taken: &HashMap<String, usize>,
        seen_since: NaiveDateTime,
        admit_test_addresses: bool,
    ) -> Result<Vec<Peer>, PeerManagerError> {
        Ok(self.peer_db.get_admitted_dial_candidates(
            exclude_node_ids,
            limit,
            transport_protocols,
            exclude_failed,
            randomize,
            max_per_netgroup,
            netgroups_taken,
            seen_since,
            admit_test_addresses,
        )?)
    }

    /// Get all seed peers
    pub fn get_seed_peers(&self) -> Result<Vec<Peer>, PeerManagerError> {
        let seed_peers = self.peer_db.get_seed_peers()?;
        trace!(
            target: LOG_TARGET,
            "Get seed peers: {:?}",
            seed_peers.iter().map(|p| p.node_id.short_str()).collect::<Vec<_>>(),
        );
        Ok(seed_peers)
    }

    /// Compile a random list of communication node peers of size _n_ that are not banned or offline and
    /// external addresses support protocols defined in the `transport_protocols` vector.
    pub fn random_peers(
        &self,
        n: usize,
        exclude_peers: &[NodeId],
        flags: Option<PeerFlags>,
        transport_protocols: &[TransportProtocol],
        known_good: bool,
    ) -> Result<Vec<Peer>, PeerManagerError> {
        Ok(self
            .peer_db
            .get_n_random_peers(n, exclude_peers, flags, transport_protocols, known_good)?)
    }

    /// Story 20.15b: the rows the tried and new tables are built from, see
    /// [`PeerDatabaseSql::get_address_table_rows`](crate::peer_manager::database::PeerDatabaseSql)
    pub fn address_table_rows(
        &self,
        limit: usize,
        transport_protocols: &[TransportProtocol],
        admit_test_addresses: bool,
    ) -> Result<Vec<crate::peer_manager::address_tables::TableRow>, PeerManagerError> {
        Ok(self
            .peer_db
            .get_address_table_rows(limit, transport_protocols, admit_test_addresses)?)
    }

    /// Unban the peer
    pub fn unban_peer(&self, node_id: &NodeId) -> Result<(), PeerManagerError> {
        let _node_id = self.peer_db.reset_banned(node_id)?;
        Ok(())
    }

    /// Unban the peer
    pub fn unban_all_peers(&self) -> Result<usize, PeerManagerError> {
        let number_unbanned = self.peer_db.reset_all_banned()?;
        Ok(number_unbanned)
    }

    pub fn reset_offline_non_wallet_peers(&self) -> Result<usize, PeerManagerError> {
        let number_offline = self.peer_db.reset_offline_non_wallet_peers()?;
        Ok(number_offline)
    }

    /// Ban the peer for the given duration. A peer that is not stored yet (typically one banned during the connection
    /// handshake) is added with only the ban, so that the ban is not lost.
    pub fn ban_peer(
        &self,
        public_key: &CommsPublicKey,
        duration: Duration,
        reason: String,
    ) -> Result<NodeId, PeerManagerError> {
        Ok(self.peer_db.ban_or_add_banned_peer(public_key, duration, reason)?)
    }

    /// Remove peers above the `max_peer_rows` cap and long soft-deleted peers. See
    /// [`PeerDatabaseSql::garbage_collect`].
    pub fn garbage_collect(
        &self,
        max_peer_rows: usize,
        connected: &[NodeId],
        seen_since: NaiveDateTime,
    ) -> Result<GarbageCollectionStats, PeerManagerError> {
        Ok(self.peer_db.garbage_collect(max_peer_rows, connected, seen_since)?)
    }

    /// Ban the peer for the given duration
    pub fn ban_peer_by_node_id(
        &self,
        node_id: &NodeId,
        duration: Duration,
        reason: String,
    ) -> Result<NodeId, PeerManagerError> {
        self.peer_db
            .set_banned(node_id, duration, reason)?
            .ok_or(PeerManagerError::peer_not_found(node_id))
    }

    pub fn is_peer_banned(&self, node_id: &NodeId) -> Result<bool, PeerManagerError> {
        let peer = self
            .get_peer_by_node_id(node_id)?
            .ok_or(PeerManagerError::peer_not_found(node_id))?;
        Ok(peer.is_banned())
    }

    /// This will store metadata inside of the metadata field in the peer provided by the nodeID.
    /// It will return None if the value was empty and the old value if the value was updated
    pub fn set_peer_metadata(
        &self,
        node_id: &NodeId,
        key: u8,
        data: Vec<u8>,
    ) -> Result<Option<Vec<u8>>, PeerManagerError> {
        Ok(self.peer_db.set_metadata(node_id, key, data)?)
    }
}

#[allow(clippy::from_over_into)]
impl Into<CommsDatabase> for PeerStorageSql {
    fn into(self) -> CommsDatabase {
        self.peer_db
    }
}

#[cfg(test)]
mod test {
    #![allow(clippy::indexing_slicing)]
    use std::{borrow::BorrowMut, iter::repeat_with};

    use chrono::{DateTime, Utc};
    use multiaddr::Multiaddr;
    use rand::RngExt;
    use tari_common_sqlite::connection::DbConnection;

    use super::*;
    use crate::{
        net_address::{MultiaddrWithStats, MultiaddressesWithStats, PeerAddressSource},
        peer_manager::{create_test_peer_add_internal_addresses, database::MIGRATIONS, peer::PeerFlags},
    };

    fn get_peer_db_sql_test_db() -> Result<PeerDatabaseSql, PeerManagerError> {
        let db_connection = DbConnection::connect_temp_file_and_migrate(MIGRATIONS).unwrap();
        Ok(PeerDatabaseSql::new(
            db_connection,
            &create_test_peer(PeerFeatures::COMMUNICATION_NODE, false),
        )?)
    }

    fn get_peer_storage_sql_test_db() -> Result<PeerStorageSql, PeerManagerError> {
        PeerStorageSql::new_indexed(get_peer_db_sql_test_db()?)
    }

    #[test]
    fn test_restore() {
        // Create Peers
        let mut rng = rand::rng();
        let (_sk, pk) = CommsPublicKey::random_keypair(&mut rng);
        let node_id = NodeId::from_key(&pk);
        let net_address1 = "/ip4/1.2.3.4/tcp/8000".parse::<Multiaddr>().unwrap();
        let net_address2 = "/ip4/5.6.7.8/tcp/8000".parse::<Multiaddr>().unwrap();
        let net_address3 = "/ip4/5.6.7.8/tcp/7000".parse::<Multiaddr>().unwrap();
        let mut net_addresses =
            MultiaddressesWithStats::from_addresses_with_source(vec![net_address1], &PeerAddressSource::Config);
        net_addresses.add_or_update_addresses(&[net_address2], &PeerAddressSource::Config);
        net_addresses.add_or_update_addresses(&[net_address3], &PeerAddressSource::Config);
        let peer1 = Peer::new(
            pk,
            node_id,
            net_addresses,
            PeerFlags::default(),
            PeerFeatures::empty(),
            Default::default(),
            Default::default(),
        );

        let (_sk, pk) = CommsPublicKey::random_keypair(&mut rng);
        let node_id = NodeId::from_key(&pk);
        let net_address4 = "/ip4/9.10.11.12/tcp/7000".parse::<Multiaddr>().unwrap();
        let net_addresses =
            MultiaddressesWithStats::from_addresses_with_source(vec![net_address4], &PeerAddressSource::Config);
        let peer2: Peer = Peer::new(
            pk,
            node_id,
            net_addresses,
            PeerFlags::default(),
            PeerFeatures::empty(),
            Default::default(),
            Default::default(),
        );

        let (_sk, pk) = CommsPublicKey::random_keypair(&mut rng);
        let node_id = NodeId::from_key(&pk);
        let net_address5 = "/ip4/13.14.15.16/tcp/6000".parse::<Multiaddr>().unwrap();
        let net_address6 = "/ip4/17.18.19.20/tcp/8000".parse::<Multiaddr>().unwrap();
        let mut net_addresses =
            MultiaddressesWithStats::from_addresses_with_source(vec![net_address5], &PeerAddressSource::Config);
        net_addresses.add_or_update_addresses(&[net_address6], &PeerAddressSource::Config);
        let peer3 = Peer::new(
            pk,
            node_id,
            net_addresses,
            PeerFlags::default(),
            PeerFeatures::empty(),
            Default::default(),
            Default::default(),
        );

        // Create new datastore with a peer database
        let mut db = Some(get_peer_db_sql_test_db().unwrap());
        {
            let peer_storage = db.take().unwrap();

            // Test adding and searching for peers
            assert!(peer_storage.add_or_update_peer(peer1.clone()).is_ok());
            assert!(peer_storage.add_or_update_peer(peer2.clone()).is_ok());
            assert!(peer_storage.add_or_update_peer(peer3.clone()).is_ok());

            assert_eq!(peer_storage.size(), 3);
            assert!(peer_storage.get_peer_by_public_key(&peer1.public_key).is_ok());
            assert!(peer_storage.get_peer_by_public_key(&peer2.public_key).is_ok());
            assert!(peer_storage.get_peer_by_public_key(&peer3.public_key).is_ok());
            db = Some(peer_storage);
        }
        // Restore from existing database
        let peer_storage = PeerStorageSql::new_indexed(db.take().unwrap()).unwrap();

        assert_eq!(peer_storage.peer_db.size(), 3);
        assert!(peer_storage.find_by_public_key(&peer1.public_key).is_ok());
        assert!(peer_storage.find_by_public_key(&peer2.public_key).is_ok());
        assert!(peer_storage.find_by_public_key(&peer3.public_key).is_ok());
    }

    #[allow(clippy::too_many_lines)]
    #[test]
    fn test_add_delete_find_peer() {
        let peer_storage = get_peer_storage_sql_test_db().unwrap();

        // Create Peers
        let mut rng = rand::rng();
        let (_sk, pk) = CommsPublicKey::random_keypair(&mut rng);
        let node_id = NodeId::from_key(&pk);
        let net_address1 = "/ip4/1.2.3.4/tcp/8000".parse::<Multiaddr>().unwrap();
        let net_address2 = "/ip4/5.6.7.8/tcp/8000".parse::<Multiaddr>().unwrap();
        let net_address3 = "/ip4/5.6.7.8/tcp/7000".parse::<Multiaddr>().unwrap();
        let mut net_addresses =
            MultiaddressesWithStats::from_addresses_with_source(vec![net_address1], &PeerAddressSource::Config);
        net_addresses.add_or_update_addresses(&[net_address2], &PeerAddressSource::Config);
        net_addresses.add_or_update_addresses(&[net_address3], &PeerAddressSource::Config);
        let peer1 = Peer::new(
            pk,
            node_id,
            net_addresses,
            PeerFlags::default(),
            PeerFeatures::empty(),
            Default::default(),
            Default::default(),
        );

        let (_sk, pk) = CommsPublicKey::random_keypair(&mut rng);
        let node_id = NodeId::from_key(&pk);
        let net_address4 = "/ip4/9.10.11.12/tcp/7000".parse::<Multiaddr>().unwrap();
        let net_addresses =
            MultiaddressesWithStats::from_addresses_with_source(vec![net_address4], &PeerAddressSource::Config);
        let peer2: Peer = Peer::new(
            pk,
            node_id,
            net_addresses,
            PeerFlags::default(),
            PeerFeatures::empty(),
            Default::default(),
            Default::default(),
        );

        let (_sk, pk) = CommsPublicKey::random_keypair(&mut rng);
        let node_id = NodeId::from_key(&pk);
        let net_address5 = "/ip4/13.14.15.16/tcp/6000".parse::<Multiaddr>().unwrap();
        let net_address6 = "/ip4/17.18.19.20/tcp/8000".parse::<Multiaddr>().unwrap();
        let mut net_addresses =
            MultiaddressesWithStats::from_addresses_with_source(vec![net_address5], &PeerAddressSource::Config);
        net_addresses.add_or_update_addresses(&[net_address6], &PeerAddressSource::Config);
        let peer3 = Peer::new(
            pk,
            node_id,
            net_addresses,
            PeerFlags::default(),
            PeerFeatures::empty(),
            Default::default(),
            Default::default(),
        );
        // Test adding and searching for peers
        peer_storage.add_or_update_peer(peer1.clone()).unwrap(); // assert!(peer_storage.add_or_update_peer(peer1.clone()).is_ok());
        assert!(peer_storage.add_or_update_peer(peer2.clone()).is_ok());
        assert!(peer_storage.add_or_update_peer(peer3.clone()).is_ok());

        assert_eq!(peer_storage.peer_db.size(), 3);

        assert_eq!(
            peer_storage
                .find_by_public_key(&peer1.public_key)
                .unwrap()
                .unwrap()
                .public_key,
            peer1.public_key
        );
        assert_eq!(
            peer_storage
                .find_by_public_key(&peer2.public_key)
                .unwrap()
                .unwrap()
                .public_key,
            peer2.public_key
        );
        assert_eq!(
            peer_storage
                .find_by_public_key(&peer3.public_key)
                .unwrap()
                .unwrap()
                .public_key,
            peer3.public_key
        );

        assert_eq!(
            peer_storage
                .get_peer_by_node_id(&peer1.node_id)
                .unwrap()
                .unwrap()
                .node_id,
            peer1.node_id
        );
        assert_eq!(
            peer_storage
                .get_peer_by_node_id(&peer2.node_id)
                .unwrap()
                .unwrap()
                .node_id,
            peer2.node_id
        );
        assert_eq!(
            peer_storage
                .get_peer_by_node_id(&peer3.node_id)
                .unwrap()
                .unwrap()
                .node_id,
            peer3.node_id
        );

        peer_storage.find_by_public_key(&peer1.public_key).unwrap().unwrap();
        peer_storage.find_by_public_key(&peer2.public_key).unwrap().unwrap();
        peer_storage.find_by_public_key(&peer3.public_key).unwrap().unwrap();

        // Test delete of border case peer
        assert!(peer_storage.soft_delete_peer(&peer3.node_id).is_ok());

        // It is a logical delete, so there should still be 3 peers in the db
        assert_eq!(peer_storage.peer_db.size(), 3);

        assert_eq!(
            peer_storage
                .find_by_public_key(&peer1.public_key)
                .unwrap()
                .unwrap()
                .public_key,
            peer1.public_key
        );
        assert_eq!(
            peer_storage
                .find_by_public_key(&peer2.public_key)
                .unwrap()
                .unwrap()
                .public_key,
            peer2.public_key
        );
        assert!(
            peer_storage
                .find_by_public_key(&peer3.public_key)
                .unwrap()
                .unwrap()
                .deleted_at
                .is_some()
        );

        assert_eq!(
            peer_storage
                .get_peer_by_node_id(&peer1.node_id)
                .unwrap()
                .unwrap()
                .node_id,
            peer1.node_id
        );
        assert_eq!(
            peer_storage
                .get_peer_by_node_id(&peer2.node_id)
                .unwrap()
                .unwrap()
                .node_id,
            peer2.node_id
        );
        assert!(
            peer_storage
                .get_peer_by_node_id(&peer3.node_id)
                .unwrap()
                .unwrap()
                .deleted_at
                .is_some()
        );
    }

    fn create_test_peer(features: PeerFeatures, ban: bool) -> Peer {
        let mut rng = rand::rng();

        let (_sk, pk) = CommsPublicKey::random_keypair(&mut rng);
        let node_id = NodeId::from_key(&pk);

        let mut net_addresses = MultiaddressesWithStats::from_addresses_with_source(vec![], &PeerAddressSource::Config);

        // Create 1 to 4 random addresses
        for _i in 1..=rand::rng().random_range(1..4) {
            let n = [
                rand::rng().random_range(1..255),
                rand::rng().random_range(1..255),
                rand::rng().random_range(1..255),
                rand::rng().random_range(1..255),
                rand::rng().random_range(5000..9000),
            ];
            let net_address = format!("/ip4/{}.{}.{}.{}/tcp/{}", n[0], n[1], n[2], n[3], n[4])
                .parse::<Multiaddr>()
                .unwrap();
            net_addresses.add_or_update_addresses(&[net_address], &PeerAddressSource::Config);
        }

        let mut peer = Peer::new(
            pk,
            node_id,
            net_addresses,
            PeerFlags::default(),
            features,
            Default::default(),
            Default::default(),
        );
        if ban {
            peer.ban_for(Duration::from_secs(600), "".to_string());
        }
        peer
    }

    #[test]
    fn get_just_seeds() {
        let peer_storage = get_peer_storage_sql_test_db().unwrap();

        let seeds = repeat_with(|| {
            let mut peer = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
            peer.add_flags(PeerFlags::SEED);
            peer
        })
        .take(5)
        .collect::<Vec<_>>();

        for p in &seeds {
            peer_storage.add_or_update_peer(p.clone()).unwrap();
        }

        let nodes = repeat_with(|| create_test_peer(PeerFeatures::COMMUNICATION_NODE, false))
            .take(5)
            .collect::<Vec<_>>();

        for p in &nodes {
            peer_storage.add_or_update_peer(p.clone()).unwrap();
        }
        let retrieved_seeds = peer_storage.get_seed_peers().unwrap();
        assert_eq!(retrieved_seeds.len(), seeds.len());
        for seed in seeds {
            assert!(retrieved_seeds.iter().any(|p| p.node_id == seed.node_id));
        }
    }

    #[test]
    fn discovery_syncing_returns_correct_peers() {
        let peer_storage = get_peer_storage_sql_test_db().unwrap();

        // Threshold duration + a minute
        #[allow(clippy::cast_possible_wrap)] // Won't wrap around, numbers are static
        let above_the_threshold = Utc::now().timestamp() - (STALE_PEER_THRESHOLD_DURATION.as_secs() + 60) as i64;

        let never_seen_peer = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
        let banned_peer = create_test_peer(PeerFeatures::COMMUNICATION_NODE, true);

        let mut not_active_peer = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
        let address = not_active_peer.addresses.best().unwrap();
        let mut address = MultiaddrWithStats::new(address.address().clone(), PeerAddressSource::Config);
        address.mark_last_attempted(DateTime::from_timestamp(above_the_threshold, 0).unwrap().naive_utc());
        not_active_peer
            .addresses
            .merge(&MultiaddressesWithStats::from(vec![address]));

        let mut good_peer = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
        let good_addresses = good_peer.addresses.borrow_mut();
        let good_address = good_addresses.addresses()[0].address().clone();
        good_addresses.mark_last_seen_now(&good_address);

        let mut good_seed = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
        good_seed.flags = PeerFlags::SEED;
        let good_addresses = good_seed.addresses.borrow_mut();
        let good_address = good_addresses.addresses()[0].address().clone();
        good_addresses.mark_last_seen_now(&good_address);

        assert!(peer_storage.add_or_update_peer(never_seen_peer).is_ok());
        assert!(peer_storage.add_or_update_peer(not_active_peer).is_ok());
        assert!(peer_storage.add_or_update_peer(banned_peer).is_ok());
        assert!(peer_storage.add_or_update_peer(good_peer).is_ok());
        assert!(peer_storage.add_or_update_peer(good_seed.clone()).is_ok());

        assert_eq!(peer_storage.all(None).unwrap().len(), 5);
        assert_eq!(
            peer_storage
                .discovery_syncing(
                    100,
                    &[good_seed.node_id],
                    Some(PeerFeatures::COMMUNICATION_NODE),
                    false,
                    100
                )
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            peer_storage
                .discovery_syncing(100, &[], Some(PeerFeatures::COMMUNICATION_NODE), false, 100)
                .unwrap()
                .len(),
            2
        );
    }

    /// A seed whose peers have only ever connected to it still teaches a joining node about them, and stops serving
    /// unverified rows once it has reached a peer itself
    #[test]
    fn story_20_2_a_node_that_has_reached_nobody_still_serves_its_inbound_peers() {
        let peer_storage = get_peer_storage_sql_test_db().unwrap();
        let mut inbound = (0..3)
            .map(|n| {
                let mut peer = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
                let address = format!("/ip4/23.{n}.1.1/tcp/18189").parse::<Multiaddr>().unwrap();
                peer.addresses =
                    MultiaddressesWithStats::from_addresses_with_source(vec![address], &PeerAddressSource::Config);
                peer
            })
            .collect::<Vec<_>>();
        for peer in &inbound {
            peer_storage
                .add_or_update_connected_peer(peer.clone(), "range:ip4:99.9")
                .unwrap();
        }
        let banned = create_test_peer(PeerFeatures::COMMUNICATION_NODE, true);
        peer_storage.add_or_update_peer(banned).unwrap();
        // External-only serving: a peer with only an internal address, or whose one external address has failed, is
        // left out
        let internal: Multiaddr = "/ip4/192.168.1.1/tcp/18189".parse().unwrap();
        let failed: Multiaddr = "/ip4/23.200.1.1/tcp/18189".parse().unwrap();
        for addresses in [vec![internal.clone()], vec![
            failed.clone(),
            "/ip4/192.168.1.2/tcp/18189".parse().unwrap(),
        ]] {
            let mut peer = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
            peer.addresses = MultiaddressesWithStats::from_addresses_with_source(addresses, &PeerAddressSource::Config);
            peer.addresses
                .mark_failed_connection_attempt(&failed, "unreachable".to_string());
            peer_storage.add_or_update_peer(peer).unwrap();
        }
        let serve = || {
            let mut node_ids = peer_storage
                .discovery_syncing(100, &[], Some(PeerFeatures::COMMUNICATION_NODE), true, 100)
                .unwrap()
                .into_iter()
                .map(|p| p.node_id)
                .collect::<Vec<_>>();
            node_ids.sort();
            node_ids
        };
        let mut expected = inbound.iter().map(|p| p.node_id.clone()).collect::<Vec<_>>();
        expected.sort();
        assert_eq!(serve(), expected);
        // The peers left out take no place in a reply shorter than the table
        for _ in 0..20 {
            let one = peer_storage
                .discovery_syncing(1, &[], Some(PeerFeatures::COMMUNICATION_NODE), true, 100)
                .unwrap();
            assert_eq!(one.len(), 1);
            assert!(expected.contains(&one[0].node_id));
        }

        // Once it has reached one by its own dial, only that one is served
        let mut reached = inbound.remove(0);
        let address = reached.addresses.address_iter().next().unwrap().clone();
        reached.addresses.mark_last_seen_now(&address);
        peer_storage.add_or_update_peer(reached.clone()).unwrap();
        assert_eq!(serve(), vec![reached.node_id]);
    }

    #[test]
    fn discovery_syncing_peers_with_external_addresses_only() {
        let peer_storage = get_peer_storage_sql_test_db().unwrap();
        let nodes = repeat_with(|| create_test_peer_add_internal_addresses(false, PeerFeatures::COMMUNICATION_NODE))
            .take(5)
            .collect::<Vec<_>>();
        let wallets =
            repeat_with(|| create_test_peer_add_internal_addresses(false, PeerFeatures::COMMUNICATION_CLIENT))
                .take(5)
                .collect::<Vec<_>>();
        for peer in nodes.iter().chain(wallets.iter()) {
            peer_storage.add_or_update_peer(peer.clone()).unwrap();
        }

        // Assert that peers have internal and external addresses
        let nodes_all_addresses = peer_storage
            .discovery_syncing(100, &[], Some(PeerFeatures::COMMUNICATION_NODE), false, 100)
            .unwrap();
        assert!(
            nodes_all_addresses
                .iter()
                .all(|p| { p.addresses.addresses().iter().any(|addr| addr.is_external()) })
        );
        assert!(
            nodes_all_addresses
                .iter()
                .all(|p| { p.addresses.addresses().iter().any(|addr| !addr.is_external()) })
        );

        // Assert that peers have external addresses only
        let nodes_external_addresses_only = peer_storage
            .discovery_syncing(100, &[], Some(PeerFeatures::COMMUNICATION_NODE), true, 100)
            .unwrap();
        assert!(
            nodes_external_addresses_only
                .iter()
                .all(|p| { p.addresses.addresses().iter().all(|addr| addr.is_external()) })
        );
    }

    #[test]
    fn ban_on_unknown_key_is_persisted() {
        use tari_common_sqlite::{DbProfile, connection::DbConnectionUrl};

        let temp_dir = tempfile::tempdir().unwrap();
        let db_url = DbConnectionUrl::File(temp_dir.path().join("peers.db"));
        let this_peer = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
        let open = || {
            let db_connection = DbConnection::connect_and_migrate(&db_url, MIGRATIONS, None, DbProfile::Cache).unwrap();
            PeerStorageSql::new_indexed(PeerDatabaseSql::new(db_connection, &this_peer).unwrap()).unwrap()
        };

        // A key banned during the handshake, before it was ever stored
        let unknown = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
        let storage = open();
        assert!(storage.find_by_public_key(&unknown.public_key).unwrap().is_none());
        let node_id = storage
            .ban_peer(
                &unknown.public_key,
                Duration::from_secs(3600),
                "Invalid multiaddr".to_string(),
            )
            .unwrap();
        assert_eq!(node_id, unknown.node_id);

        let peer = storage.find_by_public_key(&unknown.public_key).unwrap().unwrap();
        assert!(peer.is_banned());
        assert_eq!(peer.reason_banned(), "Invalid multiaddr");
        assert!(storage.is_peer_banned(&unknown.node_id).unwrap());
        // It carries only the ban: never a dial candidate
        assert_eq!(peer.features, PeerFeatures::NONE);
        assert!(
            storage
                .get_available_dial_candidates(
                    &[],
                    None,
                    &TransportProtocol::get_all(),
                    false,
                    false,
                    0,
                    &HashMap::new(),
                    NaiveDateTime::MIN,
                    false
                )
                .unwrap()
                .is_empty()
        );
        drop(storage);

        // Survives a restart
        let storage = open();
        let peer = storage.find_by_public_key(&unknown.public_key).unwrap().unwrap();
        assert!(peer.is_banned());

        // Banning a stored peer still updates it in place
        let known = create_test_peer(PeerFeatures::COMMUNICATION_NODE, false);
        storage.add_or_update_peer(known.clone()).unwrap();
        storage
            .ban_peer(&known.public_key, Duration::from_secs(3600), "Again".to_string())
            .unwrap();
        let peer = storage.find_by_public_key(&known.public_key).unwrap().unwrap();
        assert!(peer.is_banned());
        assert_eq!(peer.addresses, known.addresses);
        assert_eq!(storage.count(), 2);
    }
}
