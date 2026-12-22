// Copyright 2026. The AggoraCoin Project
//
// Story 2.6b: an AGC header read through the `HeaderFields` seam (`blocks/header_fields.rs`), under a named network.
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_transaction_components::tari_proof_of_work::ProofOfWork;
use tari_utilities::epoch_time::EpochTime;

use super::AgcBlockHeader;
use crate::blocks::HeaderFields;

/// An AGC header read **under a named network**. `AgcBlockHeader::hash()` reads the process-wide current network, which
/// a node sets once and a test cannot vary; the checks here must hash under the network the chain state was built for,
/// so the view carries it and the two hashes are always `*_for_network`.
#[derive(Clone, Copy)]
pub struct AgcHeaderView<'a> {
    pub header: &'a AgcBlockHeader,
    pub network: Network,
}

impl<'a> AgcHeaderView<'a> {
    pub fn new(header: &'a AgcBlockHeader, network: Network) -> Self {
        AgcHeaderView { header, network }
    }
}

impl HeaderFields for AgcHeaderView<'_> {
    fn version(&self) -> u16 {
        self.header.version
    }

    fn height(&self) -> u64 {
        self.header.height
    }

    fn prev_hash(&self) -> FixedHash {
        self.header.prev_hash
    }

    fn timestamp(&self) -> EpochTime {
        self.header.timestamp
    }

    fn pow(&self) -> &ProofOfWork {
        &self.header.pow
    }

    fn nonce(&self) -> u64 {
        self.header.nonce
    }

    fn merge_mining_hash(&self) -> FixedHash {
        self.header.merge_mining_hash_for_network(self.network)
    }

    fn header_hash(&self) -> FixedHash {
        self.header.hash_for_network(self.network)
    }
}

#[cfg(test)]
mod tests {
    use std::convert::TryFrom;

    use tari_transaction_components::tari_proof_of_work::{PowData, ProofOfWork};

    use super::*;

    /// The mis-delegation test for AGC's own view of its header, under a named network: every accessor reads its own field, and the two
    /// hashes are the `*_for_network` ones, distinct from each other for a header with a real `pow` and `nonce`.
    #[test]
    fn agc_state_the_agc_header_view_delegates_every_accessor_to_the_right_field_and_the_right_hash() {
        let mut pow = ProofOfWork::default();
        pow.pow_data = PowData::try_from(vec![9u8, 8, 7, 6, 5]).unwrap();
        let header = AgcBlockHeader {
            version: 7,
            height: 123_456,
            prev_hash: FixedHash::from([3u8; 32]),
            timestamp: EpochTime::from(987_654_321),
            note_root: [4u8; 32],
            body_root: FixedHash::from([5u8; 32]),
            pow,
            nonce: 424_242,
        };
        let view = AgcHeaderView::new(&header, Network::LocalNet);
        assert_eq!(view.version(), 7);
        assert_eq!(view.height(), 123_456);
        assert_eq!(view.prev_hash(), FixedHash::from([3u8; 32]));
        assert_eq!(view.timestamp(), EpochTime::from(987_654_321));
        assert_eq!(view.nonce(), 424_242);
        assert_eq!(view.pow(), &header.pow);
        assert_eq!(view.merge_mining_hash(), header.merge_mining_hash_for_network(Network::LocalNet));
        assert_eq!(view.header_hash(), header.hash_for_network(Network::LocalNet));
        assert_ne!(view.header_hash(), view.merge_mining_hash());
    }
}
