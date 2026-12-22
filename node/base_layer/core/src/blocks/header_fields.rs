// Copyright 2026. The AggoraCoin Project
//
// Story 2.6b: the one seam between the header types and the consensus checks that read them.
//
// The proof-of-work, difficulty and timestamp validators (`proof_of_work::monero_rx`, `validation::helpers`,
// `validation::header`) were written against Tari's `BlockHeader`. AGC's note model has its own header
// (`AgcBlockHeader`, Story 2.6a), which carries the same fields those checks read plus two roots they never touch.
// **Nothing is copied**: each check is generic over this trait and reads only these accessors, so there is one copy of
// every rule and a change to a rule is a change to both models at once (the story's "No second copy of a consensus
// check").
//
// The trait reads fields and two hashes; it decides nothing. `BlockHeader`'s impl delegates to its own fields and
// methods, so the legacy path (the flag is off on every network) is byte-identical.
use tari_common_types::types::FixedHash;
use tari_node_components::blocks::BlockHeader;
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, ProofOfWork};
use tari_utilities::epoch_time::EpochTime;

/// What the proof-of-work, difficulty, timestamp and seed-age checks read from a header.
pub trait HeaderFields {
    fn version(&self) -> u16;
    fn height(&self) -> u64;
    fn prev_hash(&self) -> FixedHash;
    fn timestamp(&self) -> EpochTime;
    fn pow(&self) -> &ProofOfWork;
    fn nonce(&self) -> u64;
    /// What the Monero coinbase's merge-mining tag must commit to.
    fn merge_mining_hash(&self) -> FixedHash;
    /// The block hash.
    fn header_hash(&self) -> FixedHash;

    fn pow_algo(&self) -> PowAlgorithm {
        self.pow().pow_algo
    }
}

impl HeaderFields for BlockHeader {
    fn version(&self) -> u16 {
        self.version
    }

    fn height(&self) -> u64 {
        self.height
    }

    fn prev_hash(&self) -> FixedHash {
        self.prev_hash
    }

    fn timestamp(&self) -> EpochTime {
        self.timestamp
    }

    fn pow(&self) -> &ProofOfWork {
        &self.pow
    }

    fn nonce(&self) -> u64 {
        self.nonce
    }

    fn merge_mining_hash(&self) -> FixedHash {
        BlockHeader::merge_mining_hash(self)
    }

    fn header_hash(&self) -> FixedHash {
        self.hash()
    }
}

#[cfg(test)]
mod tests {
    use std::convert::TryFrom;

    use tari_transaction_components::tari_proof_of_work::PowData;

    use super::*;

    /// **The mis-delegation test** (D-53's mandatory tier for a seam). Every field of the header is distinct and non-default,
    /// so an accessor that reads the wrong field (`height` for `version`, `nonce` for `height`, `prev_hash` for a root) or
    /// the wrong hash cannot return the right value by accident; and `header_hash` differs from `merge_mining_hash` **for
    /// this header** (they are equal for one with the default `pow` and `nonce`), so swapping those two cannot pass.
    #[test]
    fn agc_state_the_block_header_impl_delegates_every_accessor_to_the_right_field_and_the_right_hash() {
        let mut header = BlockHeader::new(7);
        header.height = 123_456;
        header.prev_hash = FixedHash::from([3u8; 32]);
        header.timestamp = EpochTime::from(987_654_321);
        header.input_mr = FixedHash::from([4u8; 32]);
        header.output_mr = FixedHash::from([5u8; 32]);
        header.block_output_mr = FixedHash::from([6u8; 32]);
        header.output_smt_size = 11;
        header.kernel_mr = FixedHash::from([8u8; 32]);
        header.kernel_mmr_size = 13;
        header.nonce = 424_242;
        header.pow.pow_data = PowData::try_from(vec![1u8, 2, 3, 4, 5, 6, 7]).unwrap();

        assert_eq!(HeaderFields::version(&header), 7);
        assert_eq!(HeaderFields::height(&header), 123_456);
        assert_eq!(HeaderFields::prev_hash(&header), FixedHash::from([3u8; 32]));
        assert_eq!(HeaderFields::timestamp(&header), EpochTime::from(987_654_321));
        assert_eq!(HeaderFields::nonce(&header), 424_242);
        assert_eq!(HeaderFields::pow(&header), &header.pow);
        assert_eq!(HeaderFields::pow(&header).pow_data, header.pow.pow_data);
        assert_eq!(HeaderFields::pow_algo(&header), header.pow.pow_algo);
        assert_eq!(HeaderFields::merge_mining_hash(&header), header.merge_mining_hash());
        assert_eq!(HeaderFields::header_hash(&header), header.hash());
        assert_ne!(
            HeaderFields::header_hash(&header),
            HeaderFields::merge_mining_hash(&header),
            "for this header the two hashes differ, so a swap between them cannot pass"
        );
        // Each is also different from the default header's: none of the values above is a default one.
        let default = BlockHeader::new(0);
        assert_ne!(HeaderFields::version(&header), HeaderFields::version(&default));
        assert_ne!(HeaderFields::height(&header), HeaderFields::height(&default));
        assert_ne!(HeaderFields::prev_hash(&header), HeaderFields::prev_hash(&default));
        assert_ne!(HeaderFields::nonce(&header), HeaderFields::nonce(&default));
        assert_ne!(HeaderFields::merge_mining_hash(&header), HeaderFields::merge_mining_hash(&default));
    }
}
