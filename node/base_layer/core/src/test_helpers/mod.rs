// Copyright 2019. The Tari Project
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

//! Common test helper functions that are small and useful enough to be included in the main crate, rather than the
//! integration test folder.
// Overflow in test code panics, which is the desired failure mode for a test.
#![allow(clippy::arithmetic_side_effects)]
use std::sync::Arc;

use blake2::Blake2b;
pub use block_spec::{BlockSpec, BlockSpecs};
use digest::consts::U32;
use rand::RngExt;
use tari_common::configuration::Network;
use tari_common_sqlite::connection::DbConnection;
use tari_common_types::{
    tari_address::TariAddress,
    types::{CompressedPublicKey, PrivateKey},
};
use tari_comms::{
    PeerManager,
    multiaddr::Multiaddr,
    net_address::{MultiaddressesWithStats, PeerAddressSource},
    peer_manager::{
        NodeId,
        Peer,
        PeerFeatures,
        PeerFlags,
        database::{MIGRATIONS, PeerDatabaseSql},
    },
    types::{CommsPublicKey, TransportProtocol},
};
use tari_crypto::keys::SecretKey;
use tari_node_components::blocks::{Block, BlockHeader, BlockHeaderAccumulatedData, ChainHeader};
use tari_transaction_components::{
    consensus::consensus_constants::ConsensusConstants,
    key_manager::{KeyManager, TariKeyId, TransactionKeyManagerInterface},
    tari_proof_of_work::Difficulty,
};

use crate::{
    blocks::BlockHeaderAccumulatedDataBuilder,
    consensus::BaseNodeConsensusManager,
    proof_of_work::AchievedTargetDifficulty,
};

#[macro_use]
mod block_spec;
pub mod merge_mining;

pub fn create_consensus_rules() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(Network::LocalNet).build().unwrap()
}

pub fn create_consensus_constants(height: u64) -> ConsensusConstants {
    create_consensus_rules().consensus_constants(height).clone()
}

pub fn default_coinbase_entities(key_manager: &KeyManager) -> (TariKeyId, TariAddress) {
    let wallet_private_spend_key = PrivateKey::random(&mut rand::rng());
    let wallet_private_view_key = PrivateKey::random(&mut rand::rng());
    let _key = key_manager
        .create_encrypted_key(wallet_private_view_key.clone(), None)
        .unwrap();
    let script_key_id = key_manager
        .create_encrypted_key(wallet_private_spend_key.clone(), None)
        .unwrap();
    let wallet_payment_address = TariAddress::new_dual_address_with_default_features(
        CompressedPublicKey::from_secret_key(&wallet_private_view_key),
        CompressedPublicKey::from_secret_key(&wallet_private_spend_key),
        Network::LocalNet,
    )
    .unwrap();
    (script_key_id, wallet_payment_address)
}

/// The number of low nonce bits that [`mine_to_difficulty`] uses to record the difficulty it was asked for.
const MINED_DIFFICULTY_BITS: u32 = 32;

pub fn mine_to_difficulty(mut block: Block, difficulty: Difficulty) -> Result<Block, String> {
    // AGC mines Monero-merge-mined RandomX only (Story 2.2), so there is no cheap nonce sweep that reaches an exact
    // difficulty. Instead the difficulty asked for is recorded in the low half of the nonce, where a test double can
    // read it back with `mined_difficulty`. The high half is fresh entropy: when starting from the same nonce, in
    // tests it becomes common to mine the same block more than once without the hash changing.
    let recorded = u32::try_from(difficulty.as_u64())
        .map_err(|_| format!("difficulty {difficulty} is too large to record in a test nonce"))?;
    let entropy: u32 = rand::rng().random();
    block.header.nonce = (u64::from(entropy) << MINED_DIFFICULTY_BITS) | u64::from(recorded);
    Ok(block)
}

/// The difficulty a header was "mined" to by [`mine_to_difficulty`]. Only meaningful for test blocks, whose validators
/// are doubles: a real RandomXM header must carry a zero nonce.
pub fn mined_difficulty(header: &BlockHeader) -> Difficulty {
    Difficulty::from_u64(header.nonce & u64::from(u32::MAX)).unwrap_or_else(|_| Difficulty::min())
}

fn create_test_peer() -> Peer {
    let mut rng = rand::rng();
    let (_sk, pk) = CommsPublicKey::random_keypair(&mut rng);
    let node_id = NodeId::from_key(&pk);
    let addresses = MultiaddressesWithStats::from_addresses_with_source(
        vec!["/ip4/123.0.0.123/tcp/8000".parse::<Multiaddr>().unwrap()],
        &PeerAddressSource::Config,
    );
    Peer::new(
        pk,
        node_id,
        addresses,
        PeerFlags::default(),
        PeerFeatures::empty(),
        Default::default(),
        Default::default(),
    )
}

pub fn create_peer_manager() -> Arc<PeerManager> {
    let db_connection = DbConnection::connect_temp_file_and_migrate(MIGRATIONS).unwrap();
    let peers_db = PeerDatabaseSql::new(db_connection, &create_test_peer()).unwrap();
    Arc::new(PeerManager::new(peers_db, TransportProtocol::get_all()).unwrap())
}

pub fn create_chain_header(header: BlockHeader, prev_accum: &BlockHeaderAccumulatedData) -> ChainHeader {
    let achieved_target_diff = AchievedTargetDifficulty::try_construct(
        header.pow_algo(),
        Difficulty::from_u64(Difficulty::min().as_u64() + 1).unwrap(),
        Difficulty::from_u64(Difficulty::min().as_u64() + 1).unwrap(),
        Difficulty::from_u64(Difficulty::min().as_u64() + 1).unwrap(),
    )
    .unwrap();
    let accumulated_data = BlockHeaderAccumulatedDataBuilder::from_previous(prev_accum)
        .with_hash(header.hash())
        .with_achieved_target_difficulty(achieved_target_diff)
        .with_total_kernel_offset(header.total_kernel_offset.clone())
        .build(&create_consensus_constants(header.height))
        .unwrap();
    ChainHeader::try_construct(header, accumulated_data).unwrap()
}

pub fn new_public_key() -> CompressedPublicKey {
    CompressedPublicKey::random_keypair(&mut rand::rng()).1
}

pub fn make_hash<T: AsRef<[u8]>>(preimage: T) -> [u8; 32] {
    use digest::Digest;
    Blake2b::<U32>::default()
        .chain_update(preimage.as_ref())
        .finalize()
        .into()
}

pub fn make_hash2<T: AsRef<[u8]>, U: AsRef<[u8]>>(preimage1: T, preimage2: U) -> [u8; 32] {
    use digest::Digest;
    Blake2b::<U32>::default()
        .chain_update(preimage1.as_ref())
        .chain_update(preimage2.as_ref())
        .finalize()
        .into()
}
