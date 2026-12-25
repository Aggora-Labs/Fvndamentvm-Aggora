// Story 4.3: founder checkpoints (docs/design.md §2.3, M-1, I-8; D-18, D-42 P-7).

//! Founder checkpoints: a signed statement `{height, block_hash}` that lets a node refuse to reorg away from a block.
//!
//! # The semantics, stated once (D-42, `design.md` §2.3)
//!
//! A checkpoint is **finality-only**. It forbids reorging away from a chain the node **already follows**; it is **never** a
//! reason to switch to a branch the node does not follow. Concretely, for a stored checkpoint `(H, B)`:
//!
//!   * If `B` is on the node's main chain at height `H`, a reorg whose **lowest new block is at height `<= H`** (that is, one
//!     that would unwind `B` itself) is **refused**, whatever its accumulated difficulty; a reorg whose lowest new block is
//!     above `H` is untouched and follows normal fork choice.
//!   * **Work-parity guard (D-42, P-7).** The checkpoint is *honoured* only if the branch it names (the node's main chain since
//!     the fork point) carries at least [`WORK_PARITY_PERCENT`] percent of the heaviest known branch's work since that same
//!     fork point. Otherwise it is **ignored and logged** and the node follows the heaviest chain. So a coerced or leaked key
//!     cannot select a cheap branch (`launch-security.md` JL-3: a 21,600-block cheap branch carries ~0.055% of the honest
//!     work) and so cannot unspend a payment.
//!   * If `B` is not on the main chain, the checkpoint is not accepted when received (there is nothing to be final about) and
//!     it never causes a switch.
//!
//! # I-8: a checkpoint only chooses between branches
//!
//! Nothing in this module can create, move, burn or redirect a coin. That is made structural rather than promised: every
//! function that looks at chain state takes `&T where T: CheckpointChainView` (a read-only trait over a shared reference, with no write method),
//! the module never names `DbTransaction`, and the store holds only signed `(height, hash)` statements. The one effect a checkpoint has on
//! the chain is a *refusal* returned to the caller, which then discards an orphan fork (branch selection). The test
//! `tests/i8_checkpoints_cannot_move_money.rs` also asserts this file contains none of the write vocabulary.
//!
//! # DW-131 composition
//!
//! The refusal is **one independent predicate** among the checks in `swap_to_highest_pow_chain`. A reorg depth cap (DW-131,
//! unratified and the founder's) is a **different** predicate that must also pass; it has no seat in this module and this module
//! assumes nothing about it.
//!
//! # Verification
//!
//! A checkpoint carries `m` or more, and at most [`MAX_CHECKPOINT_SIGNATURES`], **hybrid** signatures (Story 23.5, D-844:
//! Ed25519 AND SLH-DSA-SHA2-128s, `docs/mechanisms.md` §1.5, checked by the node's one verifier `HybridStrict`) over a
//! domain-separated digest of `(network, height, block_hash)`. The digest covers the height **and** the hash, so a signature
//! cannot be replayed onto another block at the same height, and the network byte, so it cannot be replayed across networks.
//! Every signature must come from the configured key set, be valid in both halves, and use a key not already used in the same
//! checkpoint; any breach rejects the whole checkpoint (there is no partial credit). Every Ed25519 half is checked before any
//! SLH-DSA half (DW-1572). The key set and `m` are genesis-frozen constants (D-18: `m` = 1, the founder's key), read through
//! `ConsensusConstants::founder_checkpoint_*`. ⛔ On MainNet and TestNet the SLH-DSA half of the key is a placeholder, so no
//! checkpoint can be made or verified there until Story 23.8. `[CANDIDATE]`; nothing clears I-9.
//!
//! # Delivery and persistence (Story 12.30, D-231)
//!
//! A checkpoint reaches a node as an **operator-submitted signed checkpoint** ([`submit_checkpoint`]; a console command and a gRPC method
//! carry it, nothing else does: no gossip, no DNS, no block). The **compiled-in list** (D-18) stays the genesis-frozen record a release
//! ships. Two things are held beside it, and both are kept as the SIGNED checkpoint, never as a bare `(height, hash)`:
//!
//!   * the **held** runtime checkpoints (accepted and binding), and
//!   * a small **pending** set ([`MAX_PENDING_CHECKPOINTS`]): a checkpoint for a block this node has not downloaded yet. It is kept as
//!     received and judged again on every new tip ([`retry_pending`]), by the same cheap-first path as a fresh submission. **Story 16.17
//!     (DW-849, D-814 §3) narrows D-231 §2 (6):** a checkpoint is VERIFIED on admission to this list (after the cheap checks), so junk cannot fill it,
//!     and a height more than one epoch above the tip is refused without a verify.
//!
//! The cheap chain checks (height 0, unknown block, height mismatch, off-chain) run BEFORE the signature verify, so a flood of junk
//! costs no verifies. `consensus::checkpoint_file` writes both sets atomically and puts them back at start-up, after the chain is open,
//! re-verifying every signature; a restored checkpoint comes back HELD (not as a newly received advisory, Story 4.4).

use std::{
    collections::BTreeMap,
    sync::{
        RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use log::*;
use primitive_types::U512;
use sha2::Digest;
use tari_common::configuration::Network;
use tari_common_types::types::{FixedHash, HashOutput};

use crate::chain_storage::{
    ChainStorageError,
    authority_sig::{
        HYBRID_KEY_BYTES,
        HYBRID_SIGNATURE_BYTES,
        HybridPublicKey,
        HybridSecret,
        ed25519_half_verifies,
        is_remembered,
        verify_remembered,
    },
    key_check::usable_hybrid_key,
};

const LOG_TARGET: &str = "c::consensus::checkpoints";

/// `X` of D-42 / P-7: a checkpoint is honoured only if its branch carries at least this percent of the heaviest known
/// branch's work since the fork. The one named constant.
pub const WORK_PARITY_PERCENT: u64 = 50;

/// The domain-separation tag of a checkpoint digest (H-1).
pub const CHECKPOINT_DOMAIN: &[u8] = b"AGC-FOUNDER-CHECKPOINT-V1";

const _: () = assert!(CHECKPOINT_DOMAIN.len() <= phase1_math::CHAIN_TAG_MAX_BYTES);

/// **Story 12.30 (D-231 §2 (3)): the most checkpoints a node keeps PENDING**, i.e. for a block it has not downloaded yet. A small constant
/// on purpose: a pending entry is judged again on every new tip, and the set is only for the window between an operator's submission and
/// the node reaching the block. A submission past it is refused loudly ([`CheckpointError::PendingFull`]), never silently evicting an earlier one.
pub const MAX_PENDING_CHECKPOINTS: usize = 8;

/// **The most signatures one checkpoint carries** (D-846, Story 23.5: 4; 16 from Story 12.30 until then; D-18 has one). `docs/mechanisms.md`
/// §2 defines it. A checkpoint naming more is refused before any signature is verified, and a threshold above it is no policy.
pub const MAX_CHECKPOINT_SIGNATURES: usize = 4;
/// A checkpoint's wire form is `height u64 LE | block_hash 32 | n u8 | n x (key 64 | signature 7,920)`: this is the part before the signatures.
pub const CHECKPOINT_WIRE_HEADER_BYTES: usize = 8 + 32 + 1;
/// One signature on the wire: the hybrid key that made it (64) and the hybrid signature (7,920), §1.5.
pub const CHECKPOINT_SIGNATURE_WIRE_BYTES: usize = HYBRID_KEY_BYTES + HYBRID_SIGNATURE_BYTES;
/// The longest a checkpoint can be on the wire. Checked first, by arithmetic, before anything is decoded.
pub const MAX_CHECKPOINT_WIRE_BYTES: usize = CHECKPOINT_WIRE_HEADER_BYTES + MAX_CHECKPOINT_SIGNATURES * CHECKPOINT_SIGNATURE_WIRE_BYTES;

// D-846's figure, and the node's file records each checkpoint under a 2-byte length (`checkpoint_file`).
const _: () = assert!(MAX_CHECKPOINT_WIRE_BYTES == 31_977);
const _: () = assert!(MAX_CHECKPOINT_WIRE_BYTES <= u16::MAX as usize);

/// The digest a founder key signs: `SHA-256(P(domain) || network || height (u64 LE) || block_hash)`, `P` being the chain prefix
/// (D-212, `mechanisms.md` §1.2: tag, `genesis`, zeros, 64 bytes, hashed once per process). Covers the height **and** the hash (a
/// signature cannot be replayed onto another block at the same height), the network, and now the chain: `genesis` is the network's AGC
/// genesis hash (`crate::blocks::genesis_block::agc_genesis_id`), so a relaunch of the same network is separated too.
pub fn checkpoint_digest(network: Network, genesis: &[u8; 32], height: u64, block_hash: &HashOutput) -> [u8; 32] {
    let mut h = crate::chain_storage::chain_binding::prefixed_hasher(CHECKPOINT_DOMAIN, genesis);
    h.update([network.as_byte()]);
    h.update(height.to_le_bytes());
    h.update(block_hash.as_slice());
    h.finalize().into()
}

/// **Story 12.30 (D-231 §2 (4)): the signing tool's one signing step.** Signs [`checkpoint_digest`] with both halves of `secret` (Story 23.5:
/// the SLH-DSA half hedged, §1.5) and says which key made it. ⛔ The digest is ALWAYS `checkpoint_digest`'s: the tool never builds its own, so
/// what it signs is exactly what [`CheckpointPolicy::verify`] checks (`ssh-keygen -Y sign` makes SSHSIG, a different format, and verifies under neither).
pub fn sign_checkpoint(network: Network, genesis: &[u8; 32], secret: &HybridSecret, height: u64, block_hash: &HashOutput) -> CheckpointSignature {
    let digest = checkpoint_digest(network, genesis, height, block_hash);
    CheckpointSignature { key: secret.public(), signature: secret.sign(&digest) }
}

/// One signature on a checkpoint, tagged with the key that made it.
#[derive(Clone, PartialEq, Eq)]
pub struct CheckpointSignature {
    pub key: HybridPublicKey,
    pub signature: [u8; HYBRID_SIGNATURE_BYTES],
}

/// The key, and the first bytes of the signature: 7,920 of them would bury a log line or an assertion's message.
impl std::fmt::Debug for CheckpointSignature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckpointSignature")
            .field("key", &self.key)
            .field("signature_starts", &&self.signature[..8])
            .finish_non_exhaustive()
    }
}

/// `{height, block_hash, signatures}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub height: u64,
    pub block_hash: HashOutput,
    pub signatures: Vec<CheckpointSignature>,
}

/// Why bytes are not a checkpoint's wire form.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckpointWireError {
    #[error("a checkpoint is at least {min} bytes on the wire; this is {have}")]
    TooShort { have: usize, min: usize },
    #[error("a checkpoint is at most {max} bytes on the wire; this is {have}")]
    TooLong { have: usize, max: usize },
    #[error("a checkpoint carries at most {max} signatures; this names {count}")]
    TooManySignatures { count: usize, max: usize },
    #[error("{have} bytes are not the {want} that a checkpoint naming {count} signature(s) takes")]
    LengthMismatch { count: usize, have: usize, want: usize },
}

impl Checkpoint {
    /// The wire form: `height u64 LE | block_hash 32 | n u8 | n x (key 64 | signature 7,920)`. 8,025 bytes for one signer (137 before Story 23.5,
    /// when the key was 32 and the signature 64). It travels from the signing tool to a node and into the node's own file; it is never sent between
    /// nodes and is on no payment or block.
    pub fn to_wire(&self) -> Result<Vec<u8>, CheckpointWireError> {
        if self.signatures.len() > MAX_CHECKPOINT_SIGNATURES {
            return Err(CheckpointWireError::TooManySignatures { count: self.signatures.len(), max: MAX_CHECKPOINT_SIGNATURES });
        }
        let mut out = Vec::with_capacity(CHECKPOINT_WIRE_HEADER_BYTES + self.signatures.len() * CHECKPOINT_SIGNATURE_WIRE_BYTES);
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(self.block_hash.as_slice());
        out.push(u8::try_from(self.signatures.len()).expect("bounded by MAX_CHECKPOINT_SIGNATURES"));
        for s in &self.signatures {
            out.extend_from_slice(&s.key);
            out.extend_from_slice(&s.signature);
        }
        Ok(out)
    }

    /// The inverse of [`to_wire`](Self::to_wire), exact: any other length is refused, and the length is checked before anything is read.
    pub fn from_wire(bytes: &[u8]) -> Result<Self, CheckpointWireError> {
        if bytes.len() < CHECKPOINT_WIRE_HEADER_BYTES {
            return Err(CheckpointWireError::TooShort { have: bytes.len(), min: CHECKPOINT_WIRE_HEADER_BYTES });
        }
        if bytes.len() > MAX_CHECKPOINT_WIRE_BYTES {
            return Err(CheckpointWireError::TooLong { have: bytes.len(), max: MAX_CHECKPOINT_WIRE_BYTES });
        }
        let count = usize::from(bytes[40]);
        if count > MAX_CHECKPOINT_SIGNATURES {
            return Err(CheckpointWireError::TooManySignatures { count, max: MAX_CHECKPOINT_SIGNATURES });
        }
        let want = CHECKPOINT_WIRE_HEADER_BYTES + count * CHECKPOINT_SIGNATURE_WIRE_BYTES;
        if bytes.len() != want {
            return Err(CheckpointWireError::LengthMismatch { count, have: bytes.len(), want });
        }
        let height = u64::from_le_bytes(bytes[..8].try_into().expect("8 bytes"));
        let block_hash = FixedHash::from(<[u8; 32]>::try_from(&bytes[8..40]).expect("32 bytes"));
        let signatures = bytes[CHECKPOINT_WIRE_HEADER_BYTES..]
            .chunks_exact(CHECKPOINT_SIGNATURE_WIRE_BYTES)
            .map(|c| CheckpointSignature {
                key: HybridPublicKey::try_from(&c[..HYBRID_KEY_BYTES]).expect("64 bytes"),
                signature: <[u8; HYBRID_SIGNATURE_BYTES]>::try_from(&c[HYBRID_KEY_BYTES..]).expect("7,920 bytes"),
            })
            .collect();
        Ok(Self { height, block_hash, signatures })
    }
}

/// Why a checkpoint was ignored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckpointError {
    #[error("a signature is from a key that is not in the founder key set")]
    UnknownKey,
    #[error("a signature does not verify over this (network, height, hash)")]
    BadSignature,
    #[error("the same key signed more than once")]
    RepeatedKey,
    /// Story 23.5 (D-846): judged before any signature, whether the checkpoint came off the wire (which cannot carry more) or was built in code.
    #[error("{count} signatures: a checkpoint carries at most {max}")]
    TooManySignatures { count: usize, max: usize },
    #[error("only {have} distinct valid signature(s), {need} needed")]
    TooFewSignatures { have: usize, need: usize },
    #[error("the node has never seen block {0}")]
    UnknownBlock(HashOutput),
    #[error("block {hash} is at height {actual}, not the named {named}")]
    HeightMismatch { hash: HashOutput, named: u64, actual: u64 },
    #[error("block {0} is not on the chain this node follows (a checkpoint never switches branches)")]
    NotOnFollowedChain(HashOutput),
    #[error("a checkpoint at height 0 is refused: the genesis block can never be reorged away, so it can never bind")]
    GenesisCannotBind,
    #[error("a different checkpoint is already held at height {0}")]
    ConflictsWithHeldCheckpoint(u64),
    #[error("{max} checkpoints are already waiting for blocks this node has not downloaded; submit this one again once the node has judged them as its chain grows, or has restarted")]
    PendingFull { max: usize },
    /// **Story 16.17 (DW-849, D-814 §3):** a height more than one epoch above the tip cannot be a block this node is about to download; it is refused
    /// without a signature verify, so a far-future flood costs nothing and no slot.
    #[error("height {height} is more than {max_ahead} (one epoch) above this node's tip {tip}: a checkpoint waits only for a block the node is about to reach; submit it again when the node is closer")]
    TooFarAhead { height: u64, tip: u64, max_ahead: u64 },
}

/// A malformed policy (a key set that is not a set of usable hybrid keys sharing no half, or an impossible `m`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckpointPolicyError {
    #[error("founder key {index} is unusable: {reason}")]
    UnusableKey { index: usize, reason: &'static str },
    #[error("founder keys {0} and {1} share a half: they count as the same key (D-844)")]
    RepeatedKey(usize, usize),
    #[error("m = {m} is impossible with {n} key(s)")]
    ImpossibleThreshold { m: usize, n: usize },
    #[error(
        "this build carries the LocalNet founder checkpoint key (the `localnet-checkpoint-signer` feature, whose key is PUBLISHED and worthless) \
         and the network is {0}: refused, before any database opens. That feature is honoured on LocalNet alone"
    )]
    LocalnetKeyOffLocalnet(String),
}

/// **Story 12.30 (D-231 §2 (5)): refuses a build that carries the LocalNet founder checkpoint key on any network but LocalNet.** Without the
/// `localnet-checkpoint-signer` feature (every release build) it is always `Ok`. The node calls it first thing at start-up, before a
/// database is opened or created (`agc_selector::check_start_network`), like `check_signer_feature_network` for the Foundation's key.
pub fn check_checkpoint_feature_network(network: Network) -> Result<(), CheckpointPolicyError> {
    #[cfg(feature = "localnet-checkpoint-signer")]
    if network != Network::LocalNet {
        return Err(CheckpointPolicyError::LocalnetKeyOffLocalnet(format!("{network:?}")));
    }
    #[cfg(not(feature = "localnet-checkpoint-signer"))]
    let _ = network;
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// **Tests only (Story 12.30):** how many times [`CheckpointPolicy::verify`] ran on this thread. `junk_checkpoints_cost_no_signature_verification`
    /// reads it: the claim is that a junk submission runs no verify, so the test counts the verifies rather than inferring it from an error.
    static VERIFY_CALLS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// **Tests only (Story 12.30):** the number of signature verifications run on this thread so far.
#[cfg(test)]
pub(crate) fn verify_calls() -> u64 {
    VERIFY_CALLS.with(|c| c.get())
}

#[cfg(test)]
thread_local! {
    /// **Tests only (Story 16.24):** a founder key set and threshold standing in for the network's (`for_network`).
    static FOUNDER_SET_OVERRIDE: std::cell::RefCell<Option<(Vec<HybridPublicKey>, usize)>> = const { std::cell::RefCell::new(None) };
}

/// **Tests only (Story 16.24):** while alive, [`CheckpointPolicy::for_network`] on this thread answers with `keys` at threshold `m`, so a test can sign the
/// founder half of a city re-key. It touches no constant and no genesis.
#[cfg(test)]
pub(crate) struct TestFounderSetGuard {
    previous: Option<(Vec<HybridPublicKey>, usize)>,
}

#[cfg(test)]
impl TestFounderSetGuard {
    pub(crate) fn install(keys: Vec<HybridPublicKey>, m: usize) -> Self {
        let previous = FOUNDER_SET_OVERRIDE.with(|s| s.borrow_mut().replace((keys, m)));
        TestFounderSetGuard { previous }
    }
}

#[cfg(test)]
impl Drop for TestFounderSetGuard {
    fn drop(&mut self) {
        FOUNDER_SET_OVERRIDE.with(|s| *s.borrow_mut() = self.previous.take());
    }
}

/// The founder key set and `m`. An **empty** key set is valid and inert: no checkpoint can verify against it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointPolicy {
    network: Network,
    /// D-212: the network's AGC genesis hash, which every checkpoint digest is bound to.
    genesis: [u8; 32],
    keys: Vec<HybridPublicKey>,
    m: usize,
}

impl CheckpointPolicy {
    /// Story 26.9: no key, a dummy genesis. For [`super::BaseNodeConsensusManager::for_kats`] only: nothing can verify against it.
    pub(crate) fn inert_for_kats(network: Network) -> Self {
        Self { network, genesis: crate::blocks::genesis_kats::GENESIS, keys: Vec::new(), m: 1 }
    }

    /// ⛔ Refuses an unusable hybrid key (`key_check::usable_hybrid_key`), a 32-byte HALF used twice (D-844: "never re-used" is per half), and
    /// an `m` of zero, above the number of keys, or above [`MAX_CHECKPOINT_SIGNATURES`] (no checkpoint could meet it).
    pub fn new(network: Network, keys: Vec<HybridPublicKey>, m: usize) -> Result<Self, CheckpointPolicyError> {
        for (index, key) in keys.iter().enumerate() {
            usable_hybrid_key(key).map_err(|reason| CheckpointPolicyError::UnusableKey { index, reason })?;
            let (ed, slh) = phase1_math::key_halves(key);
            let shares = |other: &HybridPublicKey| {
                let (e, s) = phase1_math::key_halves(other);
                ed == e || ed == s || slh == e || slh == s
            };
            if let Some(earlier) = keys[..index].iter().position(shares) {
                return Err(CheckpointPolicyError::RepeatedKey(earlier, index));
            }
        }
        if !keys.is_empty() && (m == 0 || m > keys.len() || m > MAX_CHECKPOINT_SIGNATURES) {
            return Err(CheckpointPolicyError::ImpossibleThreshold { m, n: keys.len() });
        }
        Ok(Self { network, genesis: crate::blocks::genesis_block::agc_genesis_id(network), keys, m })
    }

    /// The genesis-frozen policy of `network`, from `ConsensusConstants::founder_checkpoint_keys` / `_threshold`.
    pub fn for_network(network: Network) -> Result<Self, CheckpointPolicyError> {
        use tari_transaction_components::consensus::ConsensusConstants;
        // Story 16.24: tests that must sign for the founder set (a re-key's second half) stand a set in here, as `GENESIS_SET_OVERRIDE` does for the Foundation.
        #[cfg(test)]
        if let Some((keys, m)) = FOUNDER_SET_OVERRIDE.with(|s| s.borrow().clone()) {
            return Self::new(network, keys, m);
        }
        // Story 12.30 (D-231 §2 (5)): under the `localnet-checkpoint-signer` feature (off in every release profile) LocalNet's founder key is a
        // PUBLISHED, worthless one, so the submit path runs live there. It enters LocalNet's policy and no other network's; the start-up gate
        // ([`check_checkpoint_feature_network`]) refuses a feature build on any other network before a database opens.
        #[cfg(feature = "localnet-checkpoint-signer")]
        if network == Network::LocalNet {
            return Self::new(
                network,
                vec![super::localnet_checkpoint_signer::public_key()],
                ConsensusConstants::founder_checkpoint_threshold(network),
            );
        }
        Self::new(
            network,
            ConsensusConstants::founder_checkpoint_keys(network).to_vec(),
            ConsensusConstants::founder_checkpoint_threshold(network),
        )
    }

    pub fn network(&self) -> Network {
        self.network
    }

    /// The AGC genesis hash this policy's checkpoints are bound to (D-212).
    pub fn genesis(&self) -> &[u8; 32] {
        &self.genesis
    }

    pub fn threshold(&self) -> usize {
        self.m
    }

    /// **Story 16.24: the founder checkpoint keys, in the order a signer index names them** (empty: no checkpoint, and no city re-key, can ever verify).
    /// The ONE reader of the founder set beside the feature branch of [`for_network`](Self::for_network): the city re-key's second signature set and a term
    /// decision's reserved keys read it here and never re-read `founder_checkpoint_keys` (two copies of the feature rule).
    pub fn keys(&self) -> &[HybridPublicKey] {
        &self.keys
    }

    /// **Story 12.30: the cheap, signature-free shape check.** Does `checkpoint` name `m` or more DISTINCT keys, all in the founder set, in at
    /// most [`MAX_CHECKPOINT_SIGNATURES`] signatures? No curve arithmetic runs. It is what a checkpoint must pass before it may wait in the pending
    /// set, so a submission that cannot possibly verify (no signatures, a stranger's key, a repeated key) takes no slot. It proves nothing about
    /// the signatures themselves: [`verify`](Self::verify) does, and runs once the block is known.
    pub fn precheck(&self, checkpoint: &Checkpoint) -> Result<(), CheckpointError> {
        self.check_count(checkpoint)?;
        let mut seen: Vec<&HybridPublicKey> = Vec::with_capacity(checkpoint.signatures.len());
        for s in &checkpoint.signatures {
            if !self.keys.contains(&s.key) {
                return Err(CheckpointError::UnknownKey);
            }
            if seen.contains(&&s.key) {
                return Err(CheckpointError::RepeatedKey);
            }
            seen.push(&s.key);
        }
        self.check_threshold(seen.len())
    }

    fn check_count(&self, checkpoint: &Checkpoint) -> Result<(), CheckpointError> {
        let count = checkpoint.signatures.len();
        if count > MAX_CHECKPOINT_SIGNATURES {
            return Err(CheckpointError::TooManySignatures { count, max: MAX_CHECKPOINT_SIGNATURES });
        }
        Ok(())
    }

    fn check_threshold(&self, have: usize) -> Result<(), CheckpointError> {
        if self.keys.is_empty() || have < self.m {
            return Err(CheckpointError::TooFewSignatures { have, need: self.m.max(1) });
        }
        Ok(())
    }

    /// Does `checkpoint` carry `m` distinct valid founder signatures? Pure; consults no chain state.
    ///
    /// ⛔ **Story 23.5: both halves of every signature, through the node's one verifier** (`HybridStrict`, behind the memory of passes:
    /// `verify_remembered`). The order is cheap first and DW-1572's: the count; then, for EVERY signature, its key and its Ed25519 half; then the
    /// threshold; only then any SLH-DSA half. ⚠️ As §1.5 says, the order does not stop a sender who holds a copy of one valid Ed25519 half over
    /// this digest from making the SLH-DSA half be computed (DW-1571); the door is the operator's.
    pub fn verify(&self, checkpoint: &Checkpoint) -> Result<(), CheckpointError> {
        #[cfg(test)]
        VERIFY_CALLS.with(|c| c.set(c.get() + 1));
        self.check_count(checkpoint)?;
        let digest = checkpoint_digest(self.network, &self.genesis, checkpoint.height, &checkpoint.block_hash);
        let mut seen: Vec<&HybridPublicKey> = Vec::with_capacity(checkpoint.signatures.len());
        for s in &checkpoint.signatures {
            if !self.keys.contains(&s.key) {
                return Err(CheckpointError::UnknownKey);
            }
            if seen.contains(&&s.key) {
                return Err(CheckpointError::RepeatedKey);
            }
            if !is_remembered(&s.key, &digest, &s.signature) && !ed25519_half_verifies(&s.key, &digest, &s.signature) {
                return Err(CheckpointError::BadSignature);
            }
            seen.push(&s.key);
        }
        self.check_threshold(seen.len())?;
        for s in &checkpoint.signatures {
            if !verify_remembered(&s.key, &digest, &s.signature) {
                return Err(CheckpointError::BadSignature);
            }
        }
        Ok(())
    }
}

/// The checkpoints a node holds: `height -> block hash`, plus (Story 12.30) the SIGNED form of every runtime entry and the pending set.
/// Nothing here touches chain state.
#[derive(Debug, Default)]
pub struct CheckpointStore {
    held: RwLock<BTreeMap<u64, HashOutput>>,
    /// The heights the compiled-in list named. A compiled entry is a genesis-frozen constant and never gives way; a runtime entry
    /// does, once the block it names has left the followed chain (R-4).
    compiled: std::collections::BTreeSet<u64>,
    /// **Story 12.30 (D-231 §2 (1)):** the signed checkpoint behind each RUNTIME entry of `held` that [`receive_checkpoint`] accepted (or a
    /// restart put back), by height. This, not the bare pair, is what is persisted and re-verified on load. An entry placed with the
    /// pair-only `insert` (a test's) has none, and is not persisted.
    signed: RwLock<BTreeMap<u64, Checkpoint>>,
    /// **Story 12.30 (D-231 §2 (3)):** checkpoints for blocks the node has not downloaded yet, VERIFIED on admission (Story 16.17), at most [`MAX_PENDING_CHECKPOINTS`].
    pending: RwLock<Vec<Checkpoint>>,
    /// Set whenever `signed` or `pending` changes, so the host knows to write the file ([`take_changed`](Self::take_changed)).
    changed: AtomicBool,
}

/// The result of [`CheckpointStore::hold_pending`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingInsert {
    Inserted,
    /// The same `(height, hash)` is already waiting.
    Duplicate,
    /// [`MAX_PENDING_CHECKPOINTS`] are waiting already.
    Full,
}

/// **Story 12.30:** what the store keeps beyond the pairs, as a node writes it to disk and reads it back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredCheckpoints {
    /// The signed runtime checkpoints that are held, lowest height first.
    pub held: Vec<Checkpoint>,
    /// The checkpoints waiting for their block, oldest first.
    pub pending: Vec<Checkpoint>,
}

/// The result of [`CheckpointStore::insert`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreInsert {
    Inserted,
    AlreadyHeld,
    /// A different hash is held at this height; the first one stays.
    Conflict,
}

impl CheckpointStore {
    /// The compiled-in list. **Panics** on a conflicting pair (the same height, two hashes) and on a height-0 pair: both are build
    /// defects in a consensus constant, and silently keeping one of them would let two builds disagree about finality (the genesis
    /// block can never be reorged away, so a checkpoint on it can never bind: the runtime path refuses it as `GenesisCannotBind`).
    pub fn with_compiled(pairs: &[(u64, [u8; 32])]) -> Self {
        let mut store = Self::default();
        for (height, hash) in pairs {
            assert!(*height != 0, "the compiled-in checkpoint list names height 0: the genesis block can never bind");
            if store.insert(*height, FixedHash::from(*hash)) == StoreInsert::Conflict {
                panic!("the compiled-in checkpoint list names two different blocks at height {height}");
            }
            store.compiled.insert(*height);
        }
        store
    }

    /// R-4: replace the **runtime** entry held at `height` (which names `old`) with `new`. Refused (`false`) for a compiled entry
    /// or if `old` is no longer what is held. The caller has already established that `old` is off the followed chain and `new`
    /// is on it, and that `new` carries a valid signature.
    pub(crate) fn replace_runtime(&self, height: u64, old: &HashOutput, new: HashOutput) -> bool {
        if self.compiled.contains(&height) || old == &new {
            return false;
        }
        let mut held = self.held.write().unwrap_or_else(|e| e.into_inner());
        match held.get(&height) {
            Some(existing) if existing == old => {
                held.insert(height, new);
                true
            },
            _ => false,
        }
    }

    /// **Story 12.30:** remember the signed checkpoint behind the entry [`receive_checkpoint`] just accepted at its height (a replacement
    /// overwrites the stale one), and mark the store changed.
    pub(crate) fn note_signed(&self, checkpoint: &Checkpoint) {
        self.signed.write().unwrap_or_else(|e| e.into_inner()).insert(checkpoint.height, checkpoint.clone());
        self.changed.store(true, Ordering::SeqCst);
    }

    /// **Story 12.30 (D-231 §2 (2)): put back a checkpoint that was accepted before a restart, as HELD.** The caller has re-verified its
    /// signature. It goes straight into `held`, not through [`receive_checkpoint`]: that function's retirement branch would call a
    /// checkpoint received once the chain has passed `R` "new" and advisory (Story 4.4), but this one was accepted while binding checkpoints
    /// were in force, and A.4 says such a checkpoint keeps binding the history it named. Does not mark the store changed (it is what the file holds).
    /// `AlreadyHeld` for a pair already in the store (the compiled list's, or a duplicate); `Conflict` if a different hash is held there.
    pub(crate) fn restore_held(&self, checkpoint: &Checkpoint) -> StoreInsert {
        let outcome = self.insert(checkpoint.height, checkpoint.block_hash);
        if outcome == StoreInsert::Inserted {
            self.signed.write().unwrap_or_else(|e| e.into_inner()).insert(checkpoint.height, checkpoint.clone());
        }
        outcome
    }

    /// **Story 12.30:** keep `checkpoint` waiting for its block. Bounded by [`MAX_PENDING_CHECKPOINTS`]; the same `(height, hash)` is one entry.
    pub(crate) fn hold_pending(&self, checkpoint: &Checkpoint) -> PendingInsert {
        let mut pending = self.pending.write().unwrap_or_else(|e| e.into_inner());
        if pending.iter().any(|p| p.height == checkpoint.height && p.block_hash == checkpoint.block_hash) {
            return PendingInsert::Duplicate;
        }
        if pending.len() >= MAX_PENDING_CHECKPOINTS {
            return PendingInsert::Full;
        }
        pending.push(checkpoint.clone());
        self.changed.store(true, Ordering::SeqCst);
        PendingInsert::Inserted
    }

    /// **Story 12.30:** stop waiting on `checkpoint` (it was judged, one way or the other).
    pub(crate) fn drop_pending(&self, checkpoint: &Checkpoint) {
        let mut pending = self.pending.write().unwrap_or_else(|e| e.into_inner());
        let before = pending.len();
        pending.retain(|p| !(p.height == checkpoint.height && p.block_hash == checkpoint.block_hash));
        if pending.len() != before {
            self.changed.store(true, Ordering::SeqCst);
        }
    }

    /// The checkpoints waiting for their block, oldest first.
    pub fn pending(&self) -> Vec<Checkpoint> {
        self.pending.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// **Story 12.30:** the signed runtime checkpoints that are held and the pending ones, in one read (what the file is made of).
    pub fn stored(&self) -> StoredCheckpoints {
        let signed = self.signed.read().unwrap_or_else(|e| e.into_inner());
        let pending = self.pending.read().unwrap_or_else(|e| e.into_inner());
        StoredCheckpoints { held: signed.values().cloned().collect(), pending: pending.clone() }
    }

    /// Marks the store changed again: a write of the file failed, so the next one must try again.
    pub(crate) fn mark_changed(&self) {
        self.changed.store(true, Ordering::SeqCst);
    }

    /// Has anything the file holds changed since this was last asked? Clears the mark: the caller writes the file when it says `true`.
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::SeqCst)
    }

    /// The hash held at `height`, if any.
    pub fn get(&self, height: u64) -> Option<HashOutput> {
        self.held.read().unwrap_or_else(|e| e.into_inner()).get(&height).copied()
    }

    /// R-3: `pub(crate)`. A checkpoint reaches the store only through [`receive_checkpoint`] (which verifies its signatures), never
    /// from outside the crate through the public `checkpoint_store()` accessor.
    pub(crate) fn insert(&self, height: u64, hash: HashOutput) -> StoreInsert {
        let mut held = self.held.write().unwrap_or_else(|e| e.into_inner());
        match held.get(&height) {
            Some(existing) if *existing == hash => StoreInsert::AlreadyHeld,
            Some(_) => StoreInsert::Conflict,
            None => {
                held.insert(height, hash);
                StoreInsert::Inserted
            },
        }
    }

    /// Every held `(height, hash)` with `height >= min_height`, lowest first.
    pub fn at_or_above(&self, min_height: u64) -> Vec<(u64, HashOutput)> {
        let held = self.held.read().unwrap_or_else(|e| e.into_inner());
        held.range(min_height..).map(|(h, b)| (*h, *b)).collect()
    }

    /// The latest (highest) held checkpoint.
    pub fn latest(&self) -> Option<(u64, HashOutput)> {
        let held = self.held.read().unwrap_or_else(|e| e.into_inner());
        held.iter().next_back().map(|(h, b)| (*h, *b))
    }

    pub fn len(&self) -> usize {
        self.held.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What became of a received checkpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckpointOutcome {
    Accepted,
    AlreadyHeld,
    Ignored(CheckpointError),
    /// Story 4.4 (D-202, `launch-security.md` A.4): the chain has reached `R` and the operator has not opted in, so this checkpoint is
    /// **advisory**: it verified, it was warned about (loudly if the chain disagrees with it), and it was **not held**, so it binds
    /// nothing. `agrees_with_followed_chain` says whether the block it names is the one this node follows at that height.
    Advisory { agrees_with_followed_chain: bool },
    /// **Story 12.30 (D-231 §2 (3)):** the block it names is not downloaded yet, so it is kept (its signature VERIFIED on admission, Story 16.17 / DW-849)
    /// and judged again on every new tip ([`retry_pending`]). Only [`submit_checkpoint`] answers this.
    Pending,
}

/// Is `named_branch_work` at least [`WORK_PARITY_PERCENT`] percent of `heaviest_branch_work`? Both are work **since the
/// fork**. Integer-only; saturating so it cannot panic on any `U512`.
pub fn work_parity_honours(named_branch_work: U512, heaviest_branch_work: U512) -> bool {
    named_branch_work.saturating_mul(U512::from(100u64)) >=
        heaviest_branch_work.saturating_mul(U512::from(WORK_PARITY_PERCENT))
}

/// The minimal, read-only view of the chain a checkpoint decision needs. Four reads, all about **the chain the node
/// follows**; nothing here can write. The AGC chain index (`AgcChainState`) implements it; the legacy adapter
/// (`chain_storage::legacy_checkpoint_view`) dies with the legacy backend (Story 2.6t).
///
/// The AGC implementation holds no side branches, so it answers only for the followed chain: a height above the tip is
/// unknown, and a hash that differs from the followed chain's at that height is "not on the followed chain".
pub trait CheckpointChainView {
    /// The hash of the followed chain's block at `height`, or `None` if `height` is above the tip.
    fn followed_hash_at(&self, height: u64) -> Result<Option<HashOutput>, ChainStorageError>;

    /// The height of the block `hash`, given the height the checkpoint names as a hint. `None` means the block is unknown.
    /// An implementation that holds only the followed chain answers `Some(hint)` whenever `hint` is at or below the tip
    /// (whatever the hash there is: `followed_hash_at` then tells the two apart) and `None` above it.
    fn locate(&self, hash: &HashOutput, height_hint: u64) -> Result<Option<u64>, ChainStorageError>;

    /// The height of the followed chain's tip, or `None` for an empty chain.
    fn tip_height(&self) -> Result<Option<u64>, ChainStorageError>;

    /// Story 4.4 (D-202): has the followed chain reached `R`, where binding checkpoints end (`launch-security.md` A.1)? Default `false`:
    /// a view with no retirement rule (the legacy adapter) never retires.
    fn checkpoints_retired(&self) -> Result<bool, ChainStorageError> {
        Ok(false)
    }

    /// Story 4.4: did the operator opt in to enforcing checkpoints published after `R`? Default `false`.
    fn enforces_retired_checkpoints(&self) -> bool {
        false
    }

    /// The work of the followed chain's blocks strictly above `height`, up to and including the tip, or `None` if `height`
    /// is above the tip.
    fn followed_work_above(&self, height: u64) -> Result<Option<U512>, ChainStorageError>;
}

/// Receive a checkpoint: check the block, verify it, hold it. **Read-only on the chain** (`&T`).
///
/// ⛔ **Story 12.30 (D-231 §1, §2 (6)): the order is cheap first.** Height 0, an unknown block, a height mismatch and an off-chain block
/// are all refused BEFORE any signature is verified, so a flood of checkpoints that cannot be right costs no verification. The one
/// exception is a node past `R`, where an advisory is a statement about an authentic founder checkpoint (it is logged, and an
/// error-level log for a disagreeing one must not be forgeable), so it verifies first.
pub fn receive_checkpoint<T: CheckpointChainView>(
    db: &T,
    policy: &CheckpointPolicy,
    store: &CheckpointStore,
    checkpoint: &Checkpoint,
) -> Result<CheckpointOutcome, ChainStorageError> {
    receive_with(db, policy, store, checkpoint, OnUnknownBlock::Refuse)
}

/// **Story 12.30 (D-231 §1): the operator's door.** [`receive_checkpoint`], except that a checkpoint naming a block this node has not
/// downloaded yet is not thrown away: if its shape is plausible ([`CheckpointPolicy::precheck`], no signature work), its height is within one epoch
/// of the tip and its signature verifies (Story 16.17, DW-849: verified on admission) it waits in the pending set ([`CheckpointOutcome::Pending`]) and is
/// judged again on every new tip ([`retry_pending`]). A full set refuses it loudly.
pub fn submit_checkpoint<T: CheckpointChainView>(
    db: &T,
    policy: &CheckpointPolicy,
    store: &CheckpointStore,
    checkpoint: &Checkpoint,
) -> Result<CheckpointOutcome, ChainStorageError> {
    receive_with(db, policy, store, checkpoint, OnUnknownBlock::Hold)
}

/// What [`receive_with`] does with a checkpoint that names a block the node does not have.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnUnknownBlock {
    /// Refuse it as `UnknownBlock`, logged (a plain receive).
    Refuse,
    /// Keep it pending (a submission).
    Hold,
    /// Refuse it as `UnknownBlock` without a log line (a pending entry judged again on a new tip: still waiting is not news).
    Silent,
}

fn receive_with<T: CheckpointChainView>(
    db: &T,
    policy: &CheckpointPolicy,
    store: &CheckpointStore,
    checkpoint: &Checkpoint,
    on_unknown: OnUnknownBlock,
) -> Result<CheckpointOutcome, ChainStorageError> {
    let ignore = |e: CheckpointError| {
        warn!(
            target: LOG_TARGET,
            "IGNORED founder checkpoint (height {}, block {}): {}", checkpoint.height, checkpoint.block_hash, e
        );
        Ok(CheckpointOutcome::Ignored(e))
    };
    if checkpoint.height == 0 {
        return ignore(CheckpointError::GenesisCannotBind);
    }
    // Story 4.4: once THIS node's followed chain has reached `R`, a NEW checkpoint is advisory unless the operator opted in. Nothing
    // received after that point is held, so the store holds only checkpoints accepted while the chain was below `R` (each names a
    // height below it), and those keep binding the history they named with no per-entry "accepted when" field (A.4, "checkpoints
    // held at R keep binding"). ⚠️ "Received after `R`" is the observable proxy for A.4's "published after `R`": a checkpoint carries
    // no publication marker, so a node still syncing below `R` holds what it is sent, as any node did before `R` (A.4's ⬜: the
    // retirement HEIGHT is identical on every node, the SET of checkpoints is not). Story 12.30 closes DW-514: "keep binding" now
    // outlives a restart, because the signed checkpoints are persisted and put back HELD (`CheckpointStore::restore_held`), not
    // re-received. ⚠️ A checkpoint that WAITED (pending) across `R` is judged when its block arrives, so it is advisory then.
    if db.checkpoints_retired()? && !db.enforces_retired_checkpoints() {
        // A checkpoint already held (accepted before `R`) is reported as held, not advisory, whenever it is re-received.
        if store.get(checkpoint.height) == Some(checkpoint.block_hash) {
            return Ok(CheckpointOutcome::AlreadyHeld);
        }
        if let Err(e) = policy.verify(checkpoint) {
            return ignore(e);
        }
        let agrees = match db.locate(&checkpoint.block_hash, checkpoint.height)? {
            Some(h) if h == checkpoint.height => is_on_main_chain(db, checkpoint.height, &checkpoint.block_hash)?,
            _ => false,
        };
        if agrees {
            warn!(
                target: LOG_TARGET,
                "ADVISORY founder checkpoint (height {}, block {}): binding checkpoints have retired (R reached); it agrees with the followed chain and binds nothing",
                checkpoint.height, checkpoint.block_hash
            );
        } else {
            error!(
                target: LOG_TARGET,
                "ADVISORY founder checkpoint (height {}, block {}) does NOT match the chain this node follows (the block is unknown here, or on another branch). Binding checkpoints have retired (R reached), so the node keeps following the most-work chain; the enforce-retired-checkpoints opt-in was removed (Story 16.17, DW-509), so nothing enforces it",
                checkpoint.height, checkpoint.block_hash
            );
        }
        return Ok(CheckpointOutcome::Advisory { agrees_with_followed_chain: agrees });
    }
    // The cheap chain checks, BEFORE the signature (Story 12.30, D-231 §2 (6)).
    let actual = match db.locate(&checkpoint.block_hash, checkpoint.height)? {
        Some(h) => h,
        None => match on_unknown {
            OnUnknownBlock::Refuse => return ignore(CheckpointError::UnknownBlock(checkpoint.block_hash)),
            OnUnknownBlock::Silent => return Ok(CheckpointOutcome::Ignored(CheckpointError::UnknownBlock(checkpoint.block_hash))),
            OnUnknownBlock::Hold => {
                if store.get(checkpoint.height) == Some(checkpoint.block_hash) {
                    return Ok(CheckpointOutcome::AlreadyHeld);
                }
                if let Err(e) = policy.precheck(checkpoint) {
                    return ignore(e);
                }
                // Story 16.17 (DW-849, D-814 §3): a height more than one epoch above the tip is refused, with no verify; and what is
                // left is VERIFIED on admission, so a pending slot is only ever held by a checkpoint that verifies.
                let tip = db.tip_height()?.unwrap_or(0);
                let max_ahead = tari_transaction_components::consensus::ConsensusConstants::agc_blocks_per_epoch(policy.network());
                if checkpoint.height > tip.saturating_add(max_ahead) {
                    return ignore(CheckpointError::TooFarAhead { height: checkpoint.height, tip, max_ahead });
                }
                if let Err(e) = policy.verify(checkpoint) {
                    return ignore(e);
                }
                return match store.hold_pending(checkpoint) {
                    PendingInsert::Inserted => {
                        info!(
                            target: LOG_TARGET,
                            "Founder checkpoint (height {}, block {}) names a block this node has not downloaded: kept pending, judged again on every new tip",
                            checkpoint.height, checkpoint.block_hash
                        );
                        Ok(CheckpointOutcome::Pending)
                    },
                    PendingInsert::Duplicate => Ok(CheckpointOutcome::Pending),
                    PendingInsert::Full => ignore(CheckpointError::PendingFull { max: MAX_PENDING_CHECKPOINTS }),
                };
            },
        },
    };
    if actual != checkpoint.height {
        return ignore(CheckpointError::HeightMismatch {
            hash: checkpoint.block_hash,
            named: checkpoint.height,
            actual,
        });
    }
    if !is_on_main_chain(db, checkpoint.height, &checkpoint.block_hash)? {
        return ignore(CheckpointError::NotOnFollowedChain(checkpoint.block_hash));
    }
    if let Err(e) = policy.verify(checkpoint) {
        return ignore(e);
    }
    match store.insert(checkpoint.height, checkpoint.block_hash) {
        StoreInsert::Inserted => {
            store.note_signed(checkpoint);
            info!(
                target: LOG_TARGET,
                "Founder checkpoint accepted: height {}, block {}", checkpoint.height, checkpoint.block_hash
            );
            Ok(CheckpointOutcome::Accepted)
        },
        StoreInsert::AlreadyHeld => Ok(CheckpointOutcome::AlreadyHeld),
        StoreInsert::Conflict => {
            // R-4: a held RUNTIME entry whose block has left the followed chain (a reorg the guard let through) gives way to a
            // newly verified checkpoint for the block that is on it now. A compiled entry never does.
            if let Some(held) = store.get(checkpoint.height) {
                if !is_on_main_chain(db, checkpoint.height, &held)? &&
                    store.replace_runtime(checkpoint.height, &held, checkpoint.block_hash)
                {
                    store.note_signed(checkpoint);
                    info!(
                        target: LOG_TARGET,
                        "Founder checkpoint accepted: height {}, block {} (replaces the stale checkpoint on {}, which is off the followed chain)",
                        checkpoint.height, checkpoint.block_hash, held
                    );
                    return Ok(CheckpointOutcome::Accepted);
                }
            }
            ignore(CheckpointError::ConflictsWithHeldCheckpoint(checkpoint.height))
        },
    }
}

/// What one pass of [`retry_pending`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PendingRetry {
    /// Judged, and now held (or reported held, or advisory past `R`): no longer waiting.
    pub resolved: usize,
    /// Judged and refused (the block is not on the followed chain, the signature is bad, ...): dropped.
    pub dropped: usize,
    /// Still waiting for their block.
    pub waiting: usize,
}

/// **Story 12.30 (D-231 §2 (3), closes DW-213): judge every pending checkpoint again, once per new tip.** An entry whose height is above
/// the tip is left alone without being read. Any other goes through the same cheap-first path as a fresh submission, so its signature
/// is verified on admission (Story 16.17, DW-849) and once more here, only when its block is known and on the followed chain; whatever the verdict, it stops waiting (a
/// checkpoint is judged on the chain as it is then, and re-submitted if the operator still wants it). Bounded by
/// [`MAX_PENDING_CHECKPOINTS`], and free when nothing is pending.
pub fn retry_pending<T: CheckpointChainView>(
    db: &T,
    policy: &CheckpointPolicy,
    store: &CheckpointStore,
) -> Result<PendingRetry, ChainStorageError> {
    let mut done = PendingRetry::default();
    let waiting = store.pending();
    if waiting.is_empty() {
        return Ok(done);
    }
    let tip = db.tip_height()?;
    for checkpoint in waiting {
        if tip.is_none_or(|t| checkpoint.height > t) {
            done.waiting += 1;
            continue;
        }
        match receive_with(db, policy, store, &checkpoint, OnUnknownBlock::Silent)? {
            CheckpointOutcome::Ignored(CheckpointError::UnknownBlock(_)) | CheckpointOutcome::Pending => done.waiting += 1,
            CheckpointOutcome::Ignored(_) => {
                store.drop_pending(&checkpoint);
                done.dropped += 1;
            },
            CheckpointOutcome::Accepted | CheckpointOutcome::AlreadyHeld | CheckpointOutcome::Advisory { .. } => {
                store.drop_pending(&checkpoint);
                done.resolved += 1;
            },
        }
    }
    Ok(done)
}

fn is_on_main_chain<T: CheckpointChainView>(db: &T, height: u64, hash: &HashOutput) -> Result<bool, ChainStorageError> {
    Ok(db.followed_hash_at(height)?.as_ref() == Some(hash))
}

/// The checkpoint predicate's answer for one candidate reorg.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReorgVerdict {
    /// No held checkpoint is binding on this reorg. Normal fork choice applies.
    Allowed,
    /// A held checkpoint is honoured and the reorg would unwind it: **refuse**.
    Refused { height: u64, hash: HashOutput },
    /// A held checkpoint would have refused it but its branch fails the work-parity guard: ignored (logged), normal fork
    /// choice applies.
    IgnoredByParityGuard { height: u64, hash: HashOutput },
}

/// Does a held checkpoint refuse the reorg to a fork whose lowest new block is at `lowest_new_block_height` (so its common
/// ancestor with the followed chain is one below)? `heaviest_work_since_fork` is the work of the best fork's blocks since
/// that ancestor; it is asked for only if a checkpoint binds.
///
/// **Read-only** (`&T`). It is **one independent predicate**: it knows nothing of the GHSA anchor or of a depth cap, and a
/// reorg must pass every such predicate.
pub fn evaluate_reorg<T: CheckpointChainView>(
    db: &T,
    store: &CheckpointStore,
    lowest_new_block_height: u64,
    heaviest_work_since_fork: impl FnOnce() -> Result<U512, ChainStorageError>,
) -> Result<ReorgVerdict, ChainStorageError> {
    let mut ignored = None;
    let mut heaviest: Option<U512> = None;
    let mut named: Option<U512> = None;
    let mut ask = Some(heaviest_work_since_fork);
    let tip_height = db.tip_height()?;
    for (height, hash) in store.at_or_above(lowest_new_block_height) {
        // Finality-only: it binds only a block the node already follows.
        if tip_height.is_none_or(|t| height > t) || !is_on_main_chain(db, height, &hash)? {
            continue;
        }
        let named = match named {
            Some(n) => n,
            None => {
                let n = db
                    .followed_work_above(lowest_new_block_height.saturating_sub(1))?
                    .ok_or_else(|| ChainStorageError::DataInconsistencyDetected {
                        function: "checkpoints::evaluate_reorg",
                        details: format!(
                            "no followed work above the fork point at height {}",
                            lowest_new_block_height.saturating_sub(1)
                        ),
                    })?;
                named = Some(n);
                n
            },
        };
        let heaviest = match (heaviest, ask.take()) {
            (Some(w), _) => w,
            (None, Some(f)) => {
                let w = f()?;
                heaviest = Some(w);
                w
            },
            (None, None) => unreachable!("the work is asked for once and then remembered"),
        };
        if work_parity_honours(named, heaviest) {
            return Ok(ReorgVerdict::Refused { height, hash });
        }
        ignored.get_or_insert((height, hash));
    }
    Ok(match ignored {
        Some((height, hash)) => ReorgVerdict::IgnoredByParityGuard { height, hash },
        None => ReorgVerdict::Allowed,
    })
}

#[cfg(test)]
mod test {
    use super::*;
    // Story 23.5: a founder key is hybrid; `TestKey` has the shape the Ed25519 `SigningKey` had.
    use crate::chain_storage::authority_sig::test_keys::TestKey as SigningKey;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn policy(seeds: &[u8], m: usize) -> CheckpointPolicy {
        CheckpointPolicy::new(
            Network::LocalNet,
            seeds.iter().map(|s| key(*s).verifying_key().to_bytes()).collect(),
            m,
        )
        .unwrap()
    }

    fn sign(seed: u8, height: u64, hash: &HashOutput) -> CheckpointSignature {
        let k = key(seed);
        CheckpointSignature {
            key: k.verifying_key().to_bytes(),
            signature: k.sign(&checkpoint_digest(Network::LocalNet, &crate::blocks::genesis_block::agc_genesis_id(Network::LocalNet), height, hash)).to_bytes(),
        }
    }

    fn cp(height: u64, hash: HashOutput, signers: &[u8]) -> Checkpoint {
        Checkpoint {
            height,
            block_hash: hash,
            signatures: signers.iter().map(|s| sign(*s, height, &hash)).collect(),
        }
    }

    #[test]
    fn the_empty_key_set_is_inert() {
        let p = CheckpointPolicy::for_network(Network::MainNet).unwrap();
        assert!(p.verify(&cp(5, FixedHash::from([1; 32]), &[1])).is_err());
    }

    #[test]
    fn m_of_n_accepts_m_distinct_and_rejects_fewer() {
        let p = policy(&[1, 2, 3], 2);
        let h = FixedHash::from([7; 32]);
        assert_eq!(p.verify(&cp(9, h, &[1, 3])), Ok(()));
        assert_eq!(p.verify(&cp(9, h, &[1, 2, 3])), Ok(()));
        assert_eq!(
            p.verify(&cp(9, h, &[2])),
            Err(CheckpointError::TooFewSignatures { have: 1, need: 2 })
        );
        assert!(p.verify(&cp(9, h, &[])).is_err());
    }

    #[test]
    fn a_repeated_key_is_not_two_signatures() {
        let p = policy(&[1, 2], 2);
        let h = FixedHash::from([7; 32]);
        assert_eq!(p.verify(&cp(9, h, &[1, 1])), Err(CheckpointError::RepeatedKey));
    }

    #[test]
    fn a_key_outside_the_set_is_refused() {
        let p = policy(&[1], 1);
        let h = FixedHash::from([7; 32]);
        assert_eq!(p.verify(&cp(9, h, &[9])), Err(CheckpointError::UnknownKey));
        assert_eq!(p.verify(&cp(9, h, &[1, 9])), Err(CheckpointError::UnknownKey));
    }

    #[test]
    fn a_signature_replayed_onto_another_block_or_height_or_network_fails() {
        let p = policy(&[1], 1);
        let a = FixedHash::from([7; 32]);
        let b = FixedHash::from([8; 32]);
        let mut replay = cp(9, a, &[1]);
        replay.block_hash = b;
        assert_eq!(p.verify(&replay), Err(CheckpointError::BadSignature));
        let mut replay = cp(9, a, &[1]);
        replay.height = 10;
        assert_eq!(p.verify(&replay), Err(CheckpointError::BadSignature));
        // Same key, same (height, hash), different network: a different digest.
        assert_ne!(
            checkpoint_digest(Network::LocalNet, &crate::blocks::genesis_block::agc_genesis_id(Network::LocalNet), 9, &a),
            checkpoint_digest(Network::MainNet, &crate::blocks::genesis_block::agc_genesis_id(Network::LocalNet), 9, &a)
        );
    }

    /// **D-212 / Story 12.1:** a checkpoint signed for another chain's genesis is `BadSignature`; signed for this policy's own, accepted.
    #[test]
    fn a_checkpoint_signed_for_another_chain_is_refused() {
        let p = policy(&[1], 1);
        let hash = FixedHash::from([7; 32]);
        let k = key(1);
        let sign_for = |g: &[u8; 32]| Checkpoint {
            height: 9,
            block_hash: hash,
            signatures: vec![CheckpointSignature {
                key: k.verifying_key().to_bytes(),
                signature: k.sign(&checkpoint_digest(Network::LocalNet, g, 9, &hash)).to_bytes(),
            }],
        };
        assert_eq!(p.verify(&sign_for(p.genesis())), Ok(()));
        assert_eq!(p.verify(&sign_for(&[0x77; 32])), Err(CheckpointError::BadSignature));
        assert_ne!(
            checkpoint_digest(Network::LocalNet, &[0x11; 32], 9, &hash),
            checkpoint_digest(Network::LocalNet, &[0x12; 32], 9, &hash),
            "a relaunch of the same network (another genesis) is separated too"
        );
    }

    #[test]
    fn a_corrupted_signature_is_refused() {
        let p = policy(&[1], 1);
        let mut c = cp(9, FixedHash::from([7; 32]), &[1]);
        c.signatures[0].signature[0] ^= 1;
        assert_eq!(p.verify(&c), Err(CheckpointError::BadSignature));
    }

    /// **Story 23.5 (D-844): both halves of every signature, and every Ed25519 half before any SLH-DSA half (DW-1572).**
    #[test]
    fn story_23_5_a_checkpoint_needs_both_halves_of_each_signature() {
        use crate::chain_storage::authority_sig::{reset_signature_memory, slh_dsa_verifications};
        let p = policy(&[1, 2], 2);
        let h = FixedHash::from([7; 32]);
        let good = cp(9, h, &[1, 2]);
        reset_signature_memory();
        assert_eq!(p.verify(&good), Ok(()));
        // A signature is the Ed25519 half (bytes 0..64) then the SLH-DSA half (64..7,920).
        for i in 0..2 {
            for at in [0, 63] {
                let mut c = good.clone();
                c.signatures[i].signature[at] ^= 1;
                reset_signature_memory();
                let before = slh_dsa_verifications();
                assert_eq!(p.verify(&c), Err(CheckpointError::BadSignature), "signature {i}, Ed25519 byte {at}");
                assert_eq!(slh_dsa_verifications(), before, "no SLH-DSA half is computed while any Ed25519 half is bad");
            }
            for at in [64, 4_000, HYBRID_SIGNATURE_BYTES - 1] {
                let mut c = good.clone();
                c.signatures[i].signature[at] ^= 1;
                reset_signature_memory();
                assert_eq!(p.verify(&c), Err(CheckpointError::BadSignature), "signature {i}, SLH-DSA byte {at}");
            }
        }
        // This checkpoint's Ed25519 half beside an SLH-DSA half that is genuine, by the same key, but over another height.
        let other = cp(10, h, &[1, 2]);
        let mut c = good.clone();
        c.signatures[1].signature[64..].copy_from_slice(&other.signatures[1].signature[64..]);
        reset_signature_memory();
        assert_eq!(p.verify(&c), Err(CheckpointError::BadSignature), "an SLH-DSA half of another message");
        // The reverse: another message's Ed25519 half beside this one's SLH-DSA half.
        let mut c = good.clone();
        c.signatures[1].signature[..64].copy_from_slice(&other.signatures[1].signature[..64]);
        reset_signature_memory();
        assert_eq!(p.verify(&c), Err(CheckpointError::BadSignature), "an Ed25519 half of another message");
        // A key with a founder's Ed25519 half and another SLH-DSA half is not a founder key.
        let mut c = good.clone();
        let stranger = key(3).verifying_key().to_bytes();
        c.signatures[0].key[32..].copy_from_slice(&stranger[32..]);
        assert_eq!(p.verify(&c), Err(CheckpointError::UnknownKey));
        assert_eq!(p.verify(&good), Ok(()), "the honest checkpoint still verifies");
    }

    /// **Story 23.5 (D-846): at most four signatures, judged before any signature; the sizes are derived from that number.**
    #[test]
    fn story_23_5_a_checkpoint_carries_at_most_four_signatures() {
        use crate::chain_storage::authority_sig::{reset_signature_memory, slh_dsa_verifications};
        assert_eq!(MAX_CHECKPOINT_SIGNATURES, 4);
        assert_eq!(CHECKPOINT_SIGNATURE_WIRE_BYTES, 7_984);
        assert_eq!(MAX_CHECKPOINT_WIRE_BYTES, 31_977);
        let seeds = [1u8, 2, 3, 4, 5];
        let p = policy(&seeds, 4);
        let h = FixedHash::from([7; 32]);
        assert_eq!(cp(9, h, &[1]).to_wire().unwrap().len(), 8_025);
        let four = cp(9, h, &[1, 2, 3, 4]);
        let wire = four.to_wire().unwrap();
        assert_eq!(wire.len(), MAX_CHECKPOINT_WIRE_BYTES);
        assert_eq!(Checkpoint::from_wire(&wire), Ok(four.clone()));
        assert_eq!(p.precheck(&four), Ok(()));
        assert_eq!(p.verify(&four), Ok(()));
        // Five valid signatures by five founder keys: refused, with no SLH-DSA half computed.
        let five = cp(9, h, &seeds);
        let too_many = CheckpointError::TooManySignatures { count: 5, max: 4 };
        reset_signature_memory();
        let before = slh_dsa_verifications();
        assert_eq!(p.precheck(&five), Err(too_many.clone()));
        assert_eq!(p.verify(&five), Err(too_many));
        assert_eq!(slh_dsa_verifications(), before);
        assert!(matches!(five.to_wire(), Err(CheckpointWireError::TooManySignatures { count: 5, max: 4 })));
        // Off the wire: a count byte of five, and a body that really holds five.
        let mut lying = wire.clone();
        lying[40] = 5;
        assert!(matches!(Checkpoint::from_wire(&lying), Err(CheckpointWireError::TooManySignatures { count: 5, max: 4 })));
        let mut long = lying.clone();
        long.extend_from_slice(&wire[41..41 + CHECKPOINT_SIGNATURE_WIRE_BYTES]);
        assert!(matches!(Checkpoint::from_wire(&long), Err(CheckpointWireError::TooLong { have: 39_961, max: 31_977 })));
        // No policy can ask for five.
        let five_keys = seeds.iter().map(|s| key(*s).verifying_key().to_bytes()).collect();
        assert!(matches!(
            CheckpointPolicy::new(Network::LocalNet, five_keys, 5),
            Err(CheckpointPolicyError::ImpossibleThreshold { m: 5, n: 5 })
        ));
    }

    /// **Story 23.5: one verifier.** A checkpoint's signature passes the node's `HybridStrict` (its memory of passes records it), and no library
    /// source of the node or of `tari_core` makes an Ed25519 check of its own on an authority path: `verify_strict` is written in `HybridStrict`'s
    /// module and in `Ed25519Strict`, and `Ed25519Strict` is named only on `k1`'s path (the first sync, Story 9.7).
    #[test]
    fn story_23_5_the_checkpoint_verifies_through_the_one_hybrid_verifier() {
        use crate::chain_storage::authority_sig::{is_remembered, reset_signature_memory};
        let p = policy(&[1], 1);
        let h = FixedHash::from([7; 32]);
        let c = cp(9, h, &[1]);
        let digest = checkpoint_digest(Network::LocalNet, p.genesis(), 9, &h);
        let s = &c.signatures[0];
        reset_signature_memory();
        assert!(!is_remembered(&s.key, &digest, &s.signature));
        assert_eq!(p.verify(&c), Ok(()));
        assert!(is_remembered(&s.key, &digest, &s.signature), "the pass went through the one verifier");

        fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("a source directory") {
                let path = entry.expect("an entry").path();
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                if path.is_dir() {
                    if name != "tests" {
                        sources(&path, out);
                    }
                } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                    out.push(path);
                }
            }
        }
        // By path under each crate's `src`, never by file name alone: a second `city_keys.rs` elsewhere is not on the list.
        let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        for (label, root) in [("core", core.join("src")), ("agc_node", core.join("../../applications/agc_node/src"))] {
            let mut found = Vec::new();
            sources(&root, &mut found);
            for path in found {
                let relative = path.strip_prefix(&root).expect("under its root").to_str().expect("a UTF-8 path").replace('\\', "/");
                files.push((format!("{label}/{relative}"), path));
            }
        }
        const CHECK_NOTHING_THEMSELVES: [&str; 5] = [
            "core/consensus/checkpoints.rs",
            "core/consensus/checkpoint_file.rs",
            "core/consensus/localnet_checkpoint_signer.rs",
            "core/chain_storage/foundation/rekey.rs",
            "agc_node/checkpoint_tool.rs",
        ];
        for listed in CHECK_NOTHING_THEMSELVES {
            assert!(files.iter().any(|(name, _)| name == listed), "{listed} is no longer there: move the list with it");
        }
        let (mut strict, mut k1_scheme) = (Vec::new(), Vec::new());
        for (name, path) in &files {
            let text = std::fs::read_to_string(path).expect("a source file");
            let uncommented: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            // The library part: up to the file's inline test module, however it is introduced.
            let mut code = uncommented.as_str();
            for cut in ["#[cfg(test)]\nmod test {", "mod tests {"] {
                code = code.split(cut).next().unwrap_or_default();
            }
            if code.contains("verify_strict(") {
                strict.push(name.as_str());
            }
            if code.contains("Ed25519Strict") {
                k1_scheme.push(name.as_str());
            }
            assert!(!code.lines().any(|l| l.contains("ed25519_dalek") && l.contains("Verifier")), "{name} imports dalek's Verifier");
            // An import written over several lines: each `use` statement is read to its `;`.
            let mut statement: Option<String> = None;
            for line in code.lines().map(str::trim_start) {
                if statement.is_none() && ["use ", "pub use ", "pub(crate) use "].iter().any(|p| line.starts_with(p)) {
                    statement = Some(String::new());
                }
                if let Some(s) = statement.as_mut() {
                    s.push_str(line);
                    s.push(' ');
                    if line.contains(';') {
                        assert!(!(s.contains("ed25519_dalek") && s.contains("Verifier")), "{name} imports dalek's Verifier: {s}");
                        statement = None;
                    }
                }
            }
            if CHECK_NOTHING_THEMSELVES.contains(&name.as_str()) {
                assert!(!code.contains("verify_strict") && !code.contains("Ed25519Strict"), "{name} checks a signature itself");
            }
        }
        strict.sort_unstable();
        k1_scheme.sort_unstable();
        assert!(files.len() > 100, "the walk read the sources");
        assert_eq!(strict, ["core/chain_storage/authority_sig.rs", "core/chain_storage/city_keys.rs"]);
        // `genesis_kats.rs` (Story 26.1) is no authority path: it runs the scheme on published and hostile vectors, and every verdict goes into the
        // manifest's hash and nowhere else, which the lines below hold.
        assert_eq!(
            k1_scheme,
            ["core/blocks/agc_block/items.rs", "core/blocks/genesis_kats.rs", "core/chain_storage/awards.rs", "core/chain_storage/city_keys.rs"]
        );
        let kats = include_str!("../blocks/genesis_kats.rs");
        for line in kats.lines().map(str::trim).filter(|l| l.contains("Ed25519Strict::")) {
            assert!(line.starts_with("k.flag(Ed25519Strict::verify("), "genesis_kats.rs does more than hash a verdict: {line}");
        }
    }

    // Story 23.5's `story_23_5_keys_sharing_one_half_are_refused_by_both_constructors` builds the re-key's founder set too, so it lives beside it, in
    // `chain_storage/foundation/rekey/tests.rs` (moved by Story 23.7: this file may not name that module, `agc_state_is_reachable_from_no_live_path`).

    #[test]
    fn a_malformed_policy_is_refused() {
        let k = key(1).verifying_key().to_bytes();
        assert!(matches!(
            CheckpointPolicy::new(Network::LocalNet, vec![k, k], 1),
            Err(CheckpointPolicyError::RepeatedKey(0, 1))
        ));
        assert!(matches!(
            CheckpointPolicy::new(Network::LocalNet, vec![k], 2),
            Err(CheckpointPolicyError::ImpossibleThreshold { .. })
        ));
        assert!(matches!(
            CheckpointPolicy::new(Network::LocalNet, vec![[0u8; 64]], 1),
            Err(CheckpointPolicyError::UnusableKey { .. })
        ));
    }

    /// Jean's JL-3 cheap fork (`ls7_cheap_fork.py`, honest work over 21,600 blocks 5.962e15, the cheap branch 3.266e12, ratio
    /// 5.48e-04): a checkpoint on it is ignored. A branch at exactly 50% is honoured, and one just under is not.
    #[test]
    fn the_work_parity_guard_ignores_the_cheap_fork_and_honours_half() {
        let honest = U512::from(5_962_000_000_000_000u64);
        let cheap = U512::from(3_266_000_000_000u64);
        assert!(!work_parity_honours(cheap, honest));
        assert!(work_parity_honours(honest / 2, honest));
        assert!(!work_parity_honours(honest / 2 - 1, honest));
        assert!(work_parity_honours(honest, honest));
        assert!(work_parity_honours(U512::zero(), U512::zero()));
        assert!(!work_parity_honours(U512::zero(), U512::one()));
        // No panic at the extremes.
        assert!(work_parity_honours(U512::MAX, U512::MAX));
    }

    #[test]
    fn a_compiled_list_populates_the_store() {
        let (a, b) = ([1u8; 32], [2u8; 32]);
        let s = CheckpointStore::with_compiled(&[(5, a), (9, b)]);
        assert_eq!(s.len(), 2);
        assert_eq!(s.latest(), Some((9, FixedHash::from(b))));
        assert_eq!(s.at_or_above(6), vec![(9, FixedHash::from(b))]);
        assert_eq!(s.at_or_above(5).len(), 2);
        assert!(CheckpointStore::with_compiled(&[]).is_empty());
    }

    #[test]
    #[should_panic(expected = "two different blocks at height 5")]
    fn a_conflicting_compiled_list_fails_loudly() {
        CheckpointStore::with_compiled(&[(5, [1; 32]), (5, [2; 32])]);
    }

    #[test]
    #[should_panic(expected = "height 0")]
    fn a_compiled_height_zero_pair_fails_loudly() {
        CheckpointStore::with_compiled(&[(0, [1; 32])]);
    }

    #[test]
    fn only_a_runtime_entry_can_be_replaced() {
        let s = CheckpointStore::with_compiled(&[(5, [1; 32])]);
        let (old, new) = (FixedHash::from([1; 32]), FixedHash::from([2; 32]));
        assert!(!s.replace_runtime(5, &old, new), "a compiled entry never gives way");
        assert_eq!(s.insert(9, old), StoreInsert::Inserted);
        assert!(!s.replace_runtime(9, &new, new), "the old hash must be what is held");
        assert!(!s.replace_runtime(9, &old, old), "a no-op is not a replacement");
        assert!(s.replace_runtime(9, &old, new));
        assert_eq!(s.get(9), Some(new));
    }

    #[test]
    fn the_store_keeps_the_first_checkpoint_at_a_height() {
        let s = CheckpointStore::default();
        let (a, b) = (FixedHash::from([1; 32]), FixedHash::from([2; 32]));
        assert_eq!(s.insert(5, a), StoreInsert::Inserted);
        assert_eq!(s.insert(5, a), StoreInsert::AlreadyHeld);
        assert_eq!(s.insert(5, b), StoreInsert::Conflict);
        assert_eq!(s.latest(), Some((5, a)));
        assert_eq!(s.at_or_above(6), vec![]);
        assert_eq!(s.at_or_above(5), vec![(5, a)]);
    }
}
