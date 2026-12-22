// Copyright 2021. The Tari Project
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
// disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
// following disclaimer in the documentation and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
// products derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::convert::TryFrom;

use tari_common_types::types::{FixedHash, PrivateKey};
use tari_node_components::blocks::BlockHeader;
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, PowData, ProofOfWork};
use tari_utilities::{ByteArray, epoch_time::EpochTime};

use super::core as proto;
//---------------------------------- BlockHeader --------------------------------------------//

impl TryFrom<proto::BlockHeader> for BlockHeader {
    type Error = String;

    fn try_from(header: proto::BlockHeader) -> Result<Self, Self::Error> {
        let total_kernel_offset =
            PrivateKey::from_canonical_bytes(&header.total_kernel_offset).map_err(|err| err.to_string())?;

        let total_script_offset =
            PrivateKey::from_canonical_bytes(&header.total_script_offset).map_err(|err| err.to_string())?;

        let pow = match header.pow {
            Some(p) => ProofOfWork::try_from(p)?,
            None => return Err("No proof of work provided".into()),
        };
        Ok(Self {
            version: u16::try_from(header.version).map_err(|err| err.to_string())?,
            height: header.height,
            prev_hash: FixedHash::try_from(header.prev_hash).map_err(|err| err.to_string())?,
            timestamp: EpochTime::from(header.timestamp),
            output_mr: FixedHash::try_from(header.output_mr).map_err(|err| err.to_string())?,
            block_output_mr: FixedHash::try_from(header.block_output_mr).unwrap_or_default(),
            output_smt_size: header.output_mmr_size,
            kernel_mr: FixedHash::try_from(header.kernel_mr).map_err(|err| err.to_string())?,
            kernel_mmr_size: header.kernel_mmr_size,
            input_mr: FixedHash::try_from(header.input_mr).map_err(|err| err.to_string())?,
            total_kernel_offset,
            total_script_offset,
            nonce: header.nonce,
            pow,
        })
    }
}

impl From<BlockHeader> for proto::BlockHeader {
    fn from(header: BlockHeader) -> Self {
        Self {
            version: u32::from(header.version),
            height: header.height,
            prev_hash: header.prev_hash.to_vec(),
            timestamp: header.timestamp.as_u64(),
            output_mr: header.output_mr.to_vec(),
            block_output_mr: header.block_output_mr.to_vec(),
            kernel_mr: header.kernel_mr.to_vec(),
            input_mr: header.input_mr.to_vec(),
            total_kernel_offset: header.total_kernel_offset.to_vec(),
            total_script_offset: header.total_script_offset.to_vec(),
            nonce: header.nonce,
            pow: Some(proto::ProofOfWork::from(header.pow)),
            kernel_mmr_size: header.kernel_mmr_size,
            output_mmr_size: header.output_smt_size,
        }
    }
}

//---------------------------------- ProofOfWork --------------------------------------------//
#[allow(deprecated)]
impl TryFrom<proto::ProofOfWork> for ProofOfWork {
    type Error = String;

    fn try_from(pow: proto::ProofOfWork) -> Result<Self, Self::Error> {
        Ok(Self {
            pow_algo: PowAlgorithm::try_from(pow.pow_algo)?,
            pow_data: PowData::try_from(pow.pow_data).map_err(|e| e.to_string())?,
        })
    }
}

#[allow(deprecated)]
impl From<ProofOfWork> for proto::ProofOfWork {
    fn from(pow: ProofOfWork) -> Self {
        Self {
            pow_algo: pow.pow_algo as u64,
            pow_data: pow.pow_data.to_vec(),
        }
    }
}

#[cfg(test)]
mod test {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use borsh::{BorshDeserialize, BorshSerialize};

    use super::*;

    /// The algorithm bytes Tari gave Sha3x, RandomXT and Cuckaroo. AGC deleted those algorithms (Story 2.2), so a
    /// header carrying one of them must fail to decode at every entry point, never decode as some other algorithm.
    const REMOVED_ALGORITHM_BYTES: [u8; 3] = [1, 2, 3];

    /// A header with a recognisable `pow_data`, so a test can find the algorithm byte in its borsh encoding.
    fn header_with_marked_pow_data() -> (BlockHeader, Vec<u8>) {
        let marker = vec![0xa5u8; 7];
        let mut header = BlockHeader::new(0);
        header.pow = ProofOfWork {
            pow_algo: PowAlgorithm::RandomXM,
            pow_data: PowData::try_from(marker.clone()).unwrap(),
        };
        (header, marker)
    }

    /// The p2p path: headers arrive as `proto::BlockHeader` and are converted here.
    #[test]
    fn a_proto_header_with_a_removed_algorithm_is_rejected() {
        let (header, _) = header_with_marked_pow_data();
        let proto_header = proto::BlockHeader::from(header);
        assert!(BlockHeader::try_from(proto_header.clone()).is_ok());

        for algo in REMOVED_ALGORITHM_BYTES {
            let mut crafted = proto_header.clone();
            crafted.pow.as_mut().unwrap().pow_algo = u64::from(algo);
            let err = BlockHeader::try_from(crafted).unwrap_err();
            assert_eq!(err, "Invalid PoWAlgorithm", "algorithm byte {algo}");
        }
    }

    /// The borsh path (`submit_block_blob`, the database): the algorithm byte is a borsh discriminant.
    #[test]
    fn a_borsh_header_with_a_removed_algorithm_is_rejected() {
        let (header, marker) = header_with_marked_pow_data();
        let mut bytes = Vec::new();
        header.serialize(&mut bytes).unwrap();
        assert!(BlockHeader::deserialize(&mut bytes.as_slice()).is_ok());

        // `pow` is encoded as the algorithm byte, then `pow_data` as a u32 length followed by its bytes.
        let marker_at = bytes
            .windows(marker.len())
            .position(|window| window == marker.as_slice())
            .expect("the marker is in the encoding");
        let algo_at = marker_at - 4 - 1;
        assert_eq!(bytes[algo_at], PowAlgorithm::RandomXM as u8);

        for algo in REMOVED_ALGORITHM_BYTES {
            let mut crafted = bytes.clone();
            crafted[algo_at] = algo;
            assert!(
                BlockHeader::deserialize(&mut crafted.as_slice()).is_err(),
                "algorithm byte {algo} decoded"
            );
        }
    }
}
