// Copyright 2026. The AggoraCoin Project
//
// Story 12.30 (D-231 §2 (5), Heiko's condition): **the LocalNet founder checkpoint key.**
//
// A 1-of-1 HYBRID key (Story 23.5, D-844: Ed25519 AND SLH-DSA-SHA2-128s) whose seeds are PUBLISHED, right here, and worthless: it exists so a
// checkpoint can be signed, submitted, held and survive a restart on a LocalNet node, and the founder half of a city re-key can be made, live (the DW-310 proving test and the ten-node legs). Its safety is not secrecy, it is that **no
// release build can reach it**, by the same four steps as the Foundation's LocalNet signer (`chain_storage/foundation/localnet_signer.rs`):
//
// * this whole module is compiled only under the `localnet-checkpoint-signer` Cargo feature, which is OFF in every release profile;
// * under the feature, `CheckpointPolicy::for_network` puts the key into LocalNet's policy and no other network's, and
//   `check_checkpoint_feature_network` (called by `agc_selector::check_start_network` before a database is opened) refuses a feature build
//   pointed at any other network;
// * `the_localnet_checkpoint_key_is_absent_from_every_release_build` fails by name if a default-features build resolves it;
// * `testnet/scripts/check_no_localnet_seed.sh` (a CI step) greps a default release binary for the seed's bytes and for the SLH-DSA
//   derivation label ([`LOCALNET_CHECKPOINT_SLH_LABEL`]).
//
// ⛔ A different seed from the Foundation signer's, so the two LocalNet keys are two keys (a Foundation payment key must never double as a
// checkpoint key even on LocalNet). `[CANDIDATE]` until Story 1.12; nothing here clears I-9.
use sha2::{Digest, Sha512};
use tari_common::configuration::Network;
use tari_common_types::types::HashOutput;

use super::checkpoints::{Checkpoint, sign_checkpoint};
use crate::chain_storage::authority_sig::{HybridPublicKey, HybridSecret};

/// The published, worthless Ed25519 seed. 32 ASCII bytes, so `grep -a` finds it in a binary that carries it.
pub const LOCALNET_CHECKPOINT_SEED: [u8; 32] = *b"AGC-LOCALNET-WORTHLESS-CKP-KEY-1";

/// The label the published SLH-DSA seed material is derived under (Story 23.5): `SHA-512(label)`, its first 48 bytes, with no index. In a
/// feature build only; the release-binary grep refuses it too.
pub const LOCALNET_CHECKPOINT_SLH_LABEL: &[u8] = b"AGC/v1/localnet-founder-slh";

/// **The published hybrid secrets of the LocalNet founder key.** Anyone can derive them.
pub fn secret() -> HybridSecret {
    let mut slh_seed_material = [0u8; 48];
    slh_seed_material.copy_from_slice(&Sha512::digest(LOCALNET_CHECKPOINT_SLH_LABEL)[..48]);
    HybridSecret { ed_seed: LOCALNET_CHECKPOINT_SEED, slh_seed_material }
}

/// The 64-byte hybrid public key of [`secret`]. One SLH-DSA key generation (about 80 ms), made once a process: every
/// `CheckpointPolicy::for_network` on a LocalNet feature build asks for it.
pub fn public_key() -> HybridPublicKey {
    static PUBLIC: std::sync::OnceLock<HybridPublicKey> = std::sync::OnceLock::new();
    *PUBLIC.get_or_init(|| secret().public())
}

/// A checkpoint on `(height, block_hash)`, signed by the published key for LocalNet's AGC genesis hash and for no other chain (a checkpoint
/// signed here verifies on no other network). It calls [`sign_checkpoint`], which calls `checkpoint_digest`: no second digest.
pub fn sign(height: u64, block_hash: &HashOutput) -> Checkpoint {
    let genesis = crate::blocks::genesis_block::agc_genesis_id(Network::LocalNet);
    Checkpoint {
        height,
        block_hash: *block_hash,
        signatures: vec![sign_checkpoint(Network::LocalNet, &genesis, &secret(), height, block_hash)],
    }
}
