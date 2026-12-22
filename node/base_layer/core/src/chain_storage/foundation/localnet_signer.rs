// Copyright 2026. The AggoraCoin Project
//
// Story 8.7d (D-206, the founder, 2026-10-21): **the LocalNet Foundation signer** (Heiko's key, Jean's gate).
//
// A 1-of-1 HYBRID key (Story 23.4, D-844: Ed25519 AND SLH-DSA-SHA2-128s) whose seeds are PUBLISHED, right here, and worthless: it
// exists so the ten-node LocalNet legs can submit a real Foundation payment. Its safety is not secrecy, it is that **no release build can reach it**:
//
// * this whole module is compiled only under the `localnet-foundation-signer` Cargo feature, which is OFF in every release profile;
// * under the feature, `FoundationSignerSet::genesis_for` refuses any network but LocalNet, and `check_signer_feature_network` runs
//   before a database is opened (the `failpoints` feature, D-115, is the precedent: honoured on LocalNet alone);
// * `foundation_localnet_seed_is_unreachable_in_a_default_features_build` fails by name if a default-features build resolves it;
// * `testnet/scripts/check_no_localnet_seed.sh` (a CI step) greps a default release binary for the seeds' bytes and for the SLH-DSA
//   derivation label ([`LOCALNET_SLH_LABEL`]).
//
// ⭐ **Story 16.7:** under the further `localnet-foundation-multisig` feature (which implies this one, is off in every release profile and obeys every
// gate above unchanged) the LocalNet genesis set is a 2-of-3 set of three published, worthless keys (seeds 1 to 3), so a ten-node block can run the
// m-of-n rule the unit tests only ever ran in memory. MainNet's and TestNet's sets stay 1-of-1 and are not touched.
//
// ⚠️ `[CANDIDATE]` until Story 1.12; nothing here clears I-9. The founder's real key is an operations task before genesis.
use sha2::{Digest, Sha512};

use crate::chain_storage::{
    authority_sig::HybridSecret,
    foundation::{term::TermDecisionSeal, FoundationPayment, SignerKey},
};

/// The published, worthless Ed25519 seed. 32 ASCII bytes, so `grep -a` finds it in a binary that carries it.
pub const LOCALNET_SIGNER_SEED: [u8; 32] = *b"AGC-LOCALNET-WORTHLESS-FDN-KEY-1";

/// The label the published SLH-DSA seed material of each signer is derived under (Story 23.4). In a feature build only; the release-binary
/// grep refuses it too.
pub const LOCALNET_SLH_LABEL: &[u8] = b"AGC/v1/localnet-foundation-slh";

/// **The published hybrid secrets of LocalNet signer number `n`** (1, 2 or 3, the number its Ed25519 seed ends with): that seed, and the
/// first 48 bytes of `SHA-512("AGC/v1/localnet-foundation-slh" ‖ n as u32 LE)` as FIPS 205 key generation's material. Anyone can derive them.
fn secret_of(ed_seed: [u8; 32], n: u32) -> HybridSecret {
    let mut slh_seed_material = [0u8; 48];
    slh_seed_material.copy_from_slice(&Sha512::new().chain_update(LOCALNET_SLH_LABEL).chain_update(n.to_le_bytes()).finalize()[..48]);
    HybridSecret { ed_seed, slh_seed_material }
}

/// The secrets of the 1-of-1 signer (number 1).
pub fn secret() -> HybridSecret {
    secret_of(LOCALNET_SIGNER_SEED, 1)
}

/// The 64-byte hybrid public key of [`secret`]. One SLH-DSA key generation (about 80 ms).
pub fn public_key() -> SignerKey {
    secret().public()
}

/// **Story 16.7:** the second published, worthless seed of the 2-of-3 test set (32 ASCII bytes, findable by `grep -a`).
#[cfg(feature = "localnet-foundation-multisig")]
pub const LOCALNET_SIGNER_SEED_2: [u8; 32] = *b"AGC-LOCALNET-WORTHLESS-FDN-KEY-2";
/// **Story 16.7:** the third published, worthless seed of the 2-of-3 test set.
#[cfg(feature = "localnet-foundation-multisig")]
pub const LOCALNET_SIGNER_SEED_3: [u8; 32] = *b"AGC-LOCALNET-WORTHLESS-FDN-KEY-3";
/// **Story 16.7:** the threshold of the LocalNet test set under `localnet-foundation-multisig`: 2 of 3.
#[cfg(feature = "localnet-foundation-multisig")]
pub const MULTISIG_THRESHOLD: u32 = 2;

/// **Story 16.7:** the secrets of the 2-of-3 test set, in signer-index order (index 0 is [`secret`]).
#[cfg(feature = "localnet-foundation-multisig")]
pub fn multisig_secrets() -> [HybridSecret; 3] {
    [secret(), secret_of(LOCALNET_SIGNER_SEED_2, 2), secret_of(LOCALNET_SIGNER_SEED_3, 3)]
}

/// **Story 16.7:** the three public keys of the 2-of-3 test set, in signer-index order (index 0 is [`public_key`]).
#[cfg(feature = "localnet-foundation-multisig")]
pub fn multisig_public_keys() -> Vec<SignerKey> {
    multisig_secrets().iter().map(HybridSecret::public).collect()
}

fn localnet_genesis() -> [u8; 32] {
    crate::blocks::genesis_block::agc_genesis_id(tari_common::configuration::Network::LocalNet)
}

/// Signs `payment` (as signer 0 of the 1-of-1 set), replacing its signatures: the helper the LocalNet legs and the tests use.
/// The `fee` should already be at least the floor for ONE signature (`wire_size` counts it) since the digest covers it.
/// ⛔ D-212: the digest is chain-bound, and this key exists on LocalNet alone, so it signs for LocalNet's AGC genesis hash and for no
/// other chain (a payment signed here verifies on no other network). Since Story 16.7 it is `FoundationPayment::sign_as` over the
/// published secrets: the digest is the verifier's, built in one place.
pub fn sign_payment(payment: &mut FoundationPayment) {
    payment.signatures.clear();
    payment.sign_as(&localnet_genesis(), 0, &secret());
}

/// Signs a term-decision `seal` (Story 10.2) as signer 0 of the 1-of-1 set, replacing its signatures: the same chain-bound rule, for LocalNet's AGC
/// genesis hash and no other chain. ⛔ Like [`sign_payment`], this exists only under the `localnet-foundation-signer` feature: a build without it
/// has no way to sign a seal for any network (the Foundation's real key signs elsewhere, the founder's operations task).
pub fn sign_seal(seal: &mut TermDecisionSeal) {
    seal.signatures.clear();
    seal.sign_as(&localnet_genesis(), 0, &secret());
}
