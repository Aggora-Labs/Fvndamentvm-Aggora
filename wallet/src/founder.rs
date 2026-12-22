//! ⭐ **Story 21.31 (D-835, D-837 item 8, D-915): the wallet checks a founder checkpoint.** `[CANDIDATE]`; nothing here clears I-9.
//!
//! A founder checkpoint is a signed statement `{height, block_hash}` (the node's `consensus/checkpoints.rs`). A node holds one to refuse a reorganisation away
//! from a block it already follows. This module lets the wallet hold the newest one it has seen, from its node's read-only route `GetAgcFounderCheckpoint` or from a
//! file the user gives (`agc-wallet checkpoint add FILE`), and hold the chain it scans to it.
//!
//! # What a checkpoint is, as the node defines it (copied, and held to the node by `tests/story_21_31.rs` and the node's own test)
//!
//! * The digest the founder key signs: `SHA-256(P(CHECKPOINT_DOMAIN) || network byte || height u64 LE || block_hash)`, `P` being `phase1_math::chain_prefix`
//!   over that chain's genesis hash ([`digest`]).
//! * The wire form: `height u64 LE | block_hash 32 | n u8 | n x (key 64 | signature 7,920)`: 8,025 B for one signer, at most [`MAX_WIRE_BYTES`] (31,977 B, four
//!   signers); the length is checked before any field is read ([`Checkpoint::from_wire`]).
//! * The signature is HYBRID (Ed25519 and SLH-DSA-SHA2-128s, `docs/mechanisms.md` section 1.5), judged by `phase1_math::verify_hybrid`, the node's own rule, with the
//!   node's two halves copied from `node/base_layer/core/src/chain_storage/authority_sig.rs`, in the node's order: the count; for EVERY signature its key is in the
//!   set, no key twice, and its Ed25519 half; the threshold; only then any SLH-DSA half ([`verify`]).
//!
//! # What each network can check (G2)
//!
//! * **LocalNet:** the founder key is PUBLISHED and worthless (its seed is in the node's `localnet_checkpoint_signer.rs`; the wallet holds the PUBLIC key only).
//!   The check runs end to end, and the words say "signed with LocalNet's published key", never "vouched for by the founder".
//! * **MainNet and TestNet:** the Ed25519 half of each key is real, the SLH-DSA half a PLACEHOLDER (`SHA-256("AGC/v1/placeholder-founder-slh" || network byte)`, for
//!   which nobody holds a secret) until epics.md story 23.8. No checkpoint can be made or checked there yet, and the wallet says so by name ([`KeyKind::PlaceholderHalf`]).
//!   The day a key without the placeholder half is compiled in, the same code takes it as real and the words change by themselves.
//! * **On no network:** proof of work (D-803), whether the founder's checkpoint is on the heaviest chain, and a block the wallet scanned before it held the checkpoint
//!   and no longer keeps (outside its reorg window): that one is said UNCHECKED, and `rescan` checks it.
//!
//! # Ege's three conditions (D-837 item 8), as built
//!
//! 1. The newest checkpoint is kept and an older one never replaces it ([`Held::offer`]).
//! 2. The retirement rule is followed as far as a wallet can: by `R_b` alone ([`R_B`]). A checkpoint taken while the wallet's own scanned tip AND the checkpoint's
//!    block are both below it BINDS ([`binds`]); one taken at or above it, or one for a block at or above it, is ADVISORY and binds nothing.
//! 3. The words say what a stolen key could do ([`STOLEN_KEY`]).
//!
//! # Where it is kept
//!
//! A SIDECAR file beside the wallet file, `<wallet file>.founder` ([`sidecar_path`]): `version u8 = 1 | binding u8 | taken_at_tip u64 LE | the checkpoint's wire form`,
//! then, only after a conflict, the 32-byte hash of the second block the key signed at that height. Public data, so not sealed; written atomically; checked again on
//! every load, so an edit of the file by another local user is ignored, said, and left as found. The wallet file's format is not touched.
//!
//! ⚠️ `taken_at_tip` is the highest block the wallet had scanned without this checkpoint held: a rescan or a rollback below it lowers it, so that a block the scan
//! applied again under the checkpoint counts as checked (G5).
use crate::evidence::network_byte;
use crate::hash::Field;
use crate::scan::{FounderPin, ScanReport};
use crate::store::Store;
use agc_constants::Network;
use phase1_math::{
    verify_hybrid, HybridPublicKey, HYBRID_ED25519_KEY_BYTES, HYBRID_ED25519_SIGNATURE_BYTES, HYBRID_KEY_BYTES, HYBRID_MESSAGE_BYTES, HYBRID_SIGNATURE_BYTES,
    HYBRID_SLH_DSA_KEY_BYTES, HYBRID_SLH_DSA_SIGNATURE_BYTES,
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// The domain-separation tag of a checkpoint digest: the node's `CHECKPOINT_DOMAIN`.
pub const CHECKPOINT_DOMAIN: &[u8] = b"AGC-FOUNDER-CHECKPOINT-V1";
const _: () = assert!(CHECKPOINT_DOMAIN.len() <= phase1_math::CHAIN_TAG_MAX_BYTES);

/// The most signatures one checkpoint carries (D-846; the node's `MAX_CHECKPOINT_SIGNATURES`).
pub const MAX_SIGNATURES: usize = 4;
/// The part of the wire form before the signatures: height, block hash, count.
pub const WIRE_HEADER_BYTES: usize = 8 + 32 + 1;
/// One signature on the wire: the hybrid key (64) and the hybrid signature (7,920).
pub const SIGNATURE_WIRE_BYTES: usize = HYBRID_KEY_BYTES + HYBRID_SIGNATURE_BYTES;
/// The longest a checkpoint can be on the wire (the node's `MAX_CHECKPOINT_WIRE_BYTES`).
pub const MAX_WIRE_BYTES: usize = WIRE_HEADER_BYTES + MAX_SIGNATURES * SIGNATURE_WIRE_BYTES;
const _: () = assert!(MAX_WIRE_BYTES == 31_977 && WIRE_HEADER_BYTES + SIGNATURE_WIRE_BYTES == 8_025);

/// **`R_b`, where binding checkpoints end on every network: block 7,650,100**, the first block that takes the minted total to 90 % of the main curve
/// (`docs/security/launch-security.md` Part A; the node's `chain_storage/agc_state/retirement.rs`, pinned by its `story_4_4` test). The ONE place the wallet reads it from.
/// ⚠️ The node retires at `R = min(R_a, R_b)`; `R_a` depends on measured difficulty, which a wallet cannot see, and cannot fire while the node's threshold is
/// unset (`u64::MAX`). The day it can, a wallet binds longer than nodes (the ledger entry of this story).
pub const R_B: u64 = 7_650_100;

/// The version byte of the sidecar record.
pub const RECORD_VERSION: u8 = 1;

/// The label of the SLH-DSA placeholder half (the node's `consensus_constants.rs`): `SHA-256(label || network byte)`.
const PLACEHOLDER_LABEL: &[u8] = b"AGC/v1/placeholder-founder-slh";

const fn hex64(s: &[u8; 128]) -> HybridPublicKey {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("not a hex digit"),
        }
    }
    let mut out = [0u8; 64];
    let mut i = 0;
    while i < 64 {
        out[i] = nibble(s[2 * i]) << 4 | nibble(s[2 * i + 1]);
        i += 1;
    }
    out
}

/// **MainNet's founder checkpoint key**, a copy of the node's `FOUNDER_CHECKPOINT_KEYS_MAINNET` (`tests/story_21_31.rs` holds it to the node's source and to
/// `Public_keys/Mainnet_Keys/id_ed25519_checkpointKey.pub`). The Ed25519 half is the founder's checkpoint key (D-200); the SLH-DSA half is the PLACEHOLDER of network byte
/// 0xA5 until epics.md story 23.8.
pub const MAINNET_KEY: HybridPublicKey =
    hex64(b"14f9823f852be089713eb2564a2caa7faf9d5f7d1d36b1b023f1a0928482a88c1173079e1eda129865342b1dfd1702634b9215faae0ed3661508630145940da8");
/// **TestNet's founder checkpoint key**, a copy of the node's `FOUNDER_CHECKPOINT_KEYS_TESTNET` (held to it and to `Public_keys/Testnet_Keys/testnet_checkpoint_key.pub`).
/// The SLH-DSA half is the PLACEHOLDER of network byte 0x14 until epics.md story 23.8.
pub const TESTNET_KEY: HybridPublicKey =
    hex64(b"2501432d619127107a4a31e29e009cb46a180b3e9b05d8e0103ebc7dfaf25f05f0d56db9c5e2d1993986a836ea6bef3506e9f4e85210ed80d67e871351cc5661");
/// **LocalNet's PUBLISHED founder key**, the public key of the node's `localnet_checkpoint_signer` (its seed is published and worthless; the wallet holds only this).
/// The node's own test holds it to `localnet_checkpoint_signer::public_key()`.
pub const LOCALNET_KEY: HybridPublicKey =
    hex64(b"1e7e35509e28974b0695f81a08c6a1d620238b0117f6b9d6bd3848d53fa8ebef3533547f1c349fda343327ebbff3fb33c629db34a607f3d4581fae3cae57082c");

/// `m` of the founder checkpoint's `m`-of-`n` (D-18, D-801: one key): the node's `FOUNDER_CHECKPOINT_THRESHOLD`.
pub const THRESHOLD: usize = 1;

/// **The sentence of Ege's third condition**, said with every "vouched for": what a stolen founder key could do to a wallet that checks no work.
pub const STOLEN_KEY: &str = "This wallet checks no proof of work: a stolen founder key could vouch for an invented chain, and this wallet would call it vouched for.";

/// The node's side of the same key, for `checkpoint show` (D-231 section 4).
pub const IN_A_NODE: &str =
    "In a node the same key can only pin a branch that already carries at least half of the work; a wallet, which checks no work, has no such limit.";

/// The SLH-DSA placeholder half of `network`'s founder key: `SHA-256("AGC/v1/placeholder-founder-slh" || network byte)`.
pub fn placeholder_half(network: Network) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(PLACEHOLDER_LABEL);
    h.update([network_byte(network)]);
    h.finalize().into()
}

/// The name a sentence gives a network.
pub fn network_name(network: Network) -> &'static str {
    match network {
        Network::MainNet => "MainNet",
        Network::TestNet => "TestNet",
        Network::LocalNet => "LocalNet",
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- the digest and the wire ----------------------------------------------------------------------------------------------------------------------------

/// **The digest a founder key signs** (the node's `checkpoint_digest`): `SHA-256(P(CHECKPOINT_DOMAIN) || network byte || height u64 LE || block_hash)`.
pub fn digest(network: Network, genesis: &Field, height: u64, block_hash: &Field) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(phase1_math::chain_prefix(CHECKPOINT_DOMAIN, genesis));
    h.update([network_byte(network)]);
    h.update(height.to_le_bytes());
    h.update(block_hash);
    h.finalize().into()
}

/// One signature on a checkpoint, with the key that made it.
#[derive(Clone, PartialEq, Eq)]
pub struct Signature {
    pub key: HybridPublicKey,
    pub signature: Box<[u8; HYBRID_SIGNATURE_BYTES]>,
}

impl std::fmt::Debug for Signature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signature").field("key", &hex(&self.key)).field("signature_starts", &hex(&self.signature[..8])).finish_non_exhaustive()
    }
}

/// `{height, block_hash, signatures}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub height: u64,
    pub block_hash: Field,
    pub signatures: Vec<Signature>,
}

/// Why bytes are not a checkpoint's wire form (the node's `CheckpointWireError`).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    #[error("a founder checkpoint is at least {min} bytes; this is {have}")]
    TooShort { have: usize, min: usize },
    #[error("a founder checkpoint is at most {max} bytes; this is {have}")]
    TooLong { have: usize, max: usize },
    #[error("a founder checkpoint carries at most {max} signatures; this names {count}")]
    TooManySignatures { count: usize, max: usize },
    #[error("{have} bytes are not the {want} that a founder checkpoint naming {count} signature(s) takes")]
    LengthMismatch { count: usize, have: usize, want: usize },
}

impl Checkpoint {
    /// The wire form (the node's `to_wire`). `None` for more than [`MAX_SIGNATURES`] signatures.
    pub fn to_wire(&self) -> Option<Vec<u8>> {
        if self.signatures.len() > MAX_SIGNATURES {
            return None;
        }
        let mut out = Vec::with_capacity(WIRE_HEADER_BYTES + self.signatures.len() * SIGNATURE_WIRE_BYTES);
        out.extend_from_slice(&self.height.to_le_bytes());
        out.extend_from_slice(&self.block_hash);
        out.push(u8::try_from(self.signatures.len()).ok()?);
        for s in &self.signatures {
            out.extend_from_slice(&s.key);
            out.extend_from_slice(&s.signature[..]);
        }
        Some(out)
    }

    /// **The inverse of [`to_wire`](Self::to_wire), exact, as the node's `from_wire`:** the length is checked FIRST, by arithmetic, before any field is read; then
    /// the count; then the exact length the count gives.
    pub fn from_wire(bytes: &[u8]) -> Result<Checkpoint, WireError> {
        if bytes.len() < WIRE_HEADER_BYTES {
            return Err(WireError::TooShort { have: bytes.len(), min: WIRE_HEADER_BYTES });
        }
        if bytes.len() > MAX_WIRE_BYTES {
            return Err(WireError::TooLong { have: bytes.len(), max: MAX_WIRE_BYTES });
        }
        let count = usize::from(bytes[40]);
        if count > MAX_SIGNATURES {
            return Err(WireError::TooManySignatures { count, max: MAX_SIGNATURES });
        }
        let want = WIRE_HEADER_BYTES + count * SIGNATURE_WIRE_BYTES;
        if bytes.len() != want {
            return Err(WireError::LengthMismatch { count, have: bytes.len(), want });
        }
        let height = u64::from_le_bytes(bytes[..8].try_into().expect("8 bytes"));
        let block_hash: Field = bytes[8..40].try_into().expect("32 bytes");
        let signatures = bytes[WIRE_HEADER_BYTES..]
            .chunks_exact(SIGNATURE_WIRE_BYTES)
            .map(|c| Signature {
                key: c[..HYBRID_KEY_BYTES].try_into().expect("64 bytes"),
                signature: Box::new(c[HYBRID_KEY_BYTES..].try_into().expect("7,920 bytes")),
            })
            .collect();
        Ok(Checkpoint { height, block_hash, signatures })
    }

    /// The wire form or its hex (a file the user gives may hold either). The hex may carry ASCII whitespace anywhere (line breaks included) and one leading `0x`.
    /// Bytes that are not such hex are read as the wire form, whose length is checked first.
    pub fn from_file_bytes(bytes: &[u8]) -> Result<Checkpoint, WireError> {
        match hex_text(bytes) {
            Some(raw) => Checkpoint::from_wire(&raw),
            None => Checkpoint::from_wire(bytes),
        }
    }
}

/// **The longest file `checkpoint add` reads**: the hex of the longest checkpoint, with room for line breaks, spaces and a `0x`. A longer file is refused before it
/// is read whole.
pub const MAX_FILE_BYTES: u64 = 4 * MAX_WIRE_BYTES as u64 + 4_096;

/// The bytes the hex in `bytes` spells (ASCII whitespace ignored anywhere, one leading `0x` allowed), or `None` when `bytes` is not such hex.
fn hex_text(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?.trim_start();
    let text = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")).unwrap_or(text);
    let digits: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    if digits.is_empty() || digits.len() % 2 != 0 || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let nibble = |c: u8| (c as char).to_digit(16).expect("checked: an ASCII hex digit") as u8;
    Some(digits.chunks_exact(2).map(|p| nibble(p[0]) << 4 | nibble(p[1])).collect())
}

impl Checkpoint {
    /// Reads `path` as a checkpoint file ([`Checkpoint::from_file_bytes`]), refusing a file longer than [`MAX_FILE_BYTES`] before it is read whole.
    pub fn read_file(path: &Path) -> Result<Checkpoint, String> {
        use std::io::Read;
        let file = std::fs::File::open(path).map_err(|e| format!("{} could not be read: {e}", path.display()))?;
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(|e| format!("{} could not be read: {e}", path.display()))?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(format!("{} is longer than {MAX_FILE_BYTES} bytes, so it is not a founder checkpoint", path.display()));
        }
        Checkpoint::from_file_bytes(&bytes).map_err(|e| format!("{} is not a founder checkpoint: {e}", path.display()))
    }
}

// ---- the keys ------------------------------------------------------------------------------------------------------------------------------------------

/// What the compiled-in key of a network is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    /// LocalNet's: its secret is published. A checkpoint under it vouches for nothing.
    Published,
    /// A key whose SLH-DSA half is the placeholder: nobody can sign for it, so no checkpoint verifies (MainNet and TestNet until epics.md story 23.8).
    PlaceholderHalf,
    /// A key a real secret stands behind.
    Real,
}

/// The founder key set of a network, as this wallet holds it: the keys, `m`, the genesis every digest is bound to, and what kind of key it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FounderKeys {
    pub network: Network,
    pub genesis: Field,
    pub keys: Vec<HybridPublicKey>,
    pub m: usize,
    pub kind: KeyKind,
}

impl FounderKeys {
    /// **The compiled-in founder key set of `network`** (`m` = 1, D-18, D-801), bound to the wallet's own copy of its genesis hash (`chain::genesis_id`).
    pub fn for_network(network: Network) -> FounderKeys {
        let key = match network {
            Network::MainNet => MAINNET_KEY,
            Network::TestNet => TESTNET_KEY,
            Network::LocalNet => LOCALNET_KEY,
        };
        FounderKeys::with_keys(network, crate::chain::genesis_id(network), vec![key], THRESHOLD)
    }

    /// A key set for `network` and `genesis` (the compiled-in one is [`for_network`](Self::for_network)). Its kind is read from the keys: LocalNet's published key is
    /// `Published`, a key with `network`'s placeholder half is `PlaceholderHalf`, anything else `Real`. An `m` of 0 is taken as 1 by [`verify`]: no set accepts a
    /// checkpoint with no signature.
    pub fn with_keys(network: Network, genesis: Field, keys: Vec<HybridPublicKey>, m: usize) -> FounderKeys {
        let placeholder = placeholder_half(network);
        let kind = if keys.iter().any(|k| k[HYBRID_ED25519_KEY_BYTES..] == placeholder) {
            KeyKind::PlaceholderHalf
        } else if network == Network::LocalNet && keys.as_slice() == [LOCALNET_KEY] {
            KeyKind::Published
        } else {
            KeyKind::Real
        };
        FounderKeys { network, genesis, keys, m, kind }
    }
}

/// Why a checkpoint does not verify (the node's `CheckpointError`s by name).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FounderError {
    #[error("a signature is from a key that is not the founder key compiled into this wallet")]
    UnknownKey,
    #[error("a signature does not verify over this (network, chain, height, block)")]
    BadSignature,
    #[error("the same key signed more than once")]
    RepeatedKey,
    #[error("{count} signatures: a founder checkpoint carries at most {max}")]
    TooManySignatures { count: usize, max: usize },
    #[error("only {have} distinct valid signature(s), {need} needed")]
    TooFewSignatures { have: usize, need: usize },
    #[error("a checkpoint at height 0 binds nothing: the genesis block can never be reorganised away")]
    GenesisCannotBind,
}

/// The Ed25519 half: `verify_strict`, as the node's `authority_sig::ed25519_half`.
fn ed25519_half(
    key: &[u8; HYBRID_ED25519_KEY_BYTES],
    msg: &[u8; HYBRID_MESSAGE_BYTES],
    signature: &[u8; HYBRID_ED25519_SIGNATURE_BYTES],
) -> bool {
    let Ok(key) = ed25519_dalek::VerifyingKey::from_bytes(key) else {
        return false;
    };
    key.verify_strict(msg, &ed25519_dalek::Signature::from_bytes(signature)).is_ok()
}

thread_local! {
    /// How many times this thread has reached the SLH-DSA verification. A count and nothing else: the order-of-checks test of `tests/story_21_31.rs` reads it, as
    /// the node's `slh_dsa_verifications` is read.
    static SLH_DSA_VERIFICATIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many SLH-DSA halves this thread has computed (a test seam: it changes nothing).
pub fn slh_dsa_verifications() -> u64 {
    SLH_DSA_VERIFICATIONS.with(std::cell::Cell::get)
}

/// The SLH-DSA half: FIPS 205 pure verification with the context string, as the node's `authority_sig::slh_dsa_half`.
fn slh_dsa_half(
    key: &[u8; HYBRID_SLH_DSA_KEY_BYTES],
    context: &[u8],
    msg: &[u8; HYBRID_MESSAGE_BYTES],
    signature: &[u8; HYBRID_SLH_DSA_SIGNATURE_BYTES],
) -> bool {
    use slh_dsa::{Sha2_128s, Signature as SlhSignature, VerifyingKey as SlhVerifyingKey};
    SLH_DSA_VERIFICATIONS.with(|n| n.set(n.get() + 1));
    let (Ok(key), Ok(signature)) = (SlhVerifyingKey::<Sha2_128s>::try_from(key.as_slice()), SlhSignature::<Sha2_128s>::try_from(signature.as_slice())) else {
        return false;
    };
    key.try_verify_with_context(msg, context, &signature).is_ok()
}

/// **Does `checkpoint` carry `m` distinct valid founder signatures under `keys`?** The node's `CheckpointPolicy::verify`, in its order: the count; then, for EVERY
/// signature, its key is in the set, no key twice, and its Ed25519 half (the rule's first three steps, the SLH-DSA half not yet run); the threshold; only then the
/// whole rule, SLH-DSA half included, for every signature. No memory of passes: a wallet checks a checkpoint a few times, not a flood.
pub fn verify(keys: &FounderKeys, checkpoint: &Checkpoint) -> Result<(), FounderError> {
    let count = checkpoint.signatures.len();
    if count > MAX_SIGNATURES {
        return Err(FounderError::TooManySignatures { count, max: MAX_SIGNATURES });
    }
    let d = digest(keys.network, &keys.genesis, checkpoint.height, &checkpoint.block_hash);
    let mut seen: Vec<&HybridPublicKey> = Vec::with_capacity(count);
    for s in &checkpoint.signatures {
        if !keys.keys.contains(&s.key) {
            return Err(FounderError::UnknownKey);
        }
        if seen.contains(&&s.key) {
            return Err(FounderError::RepeatedKey);
        }
        if !verify_hybrid(&s.key, &d, &s.signature[..], ed25519_half, |_, _, _, _| true) {
            return Err(FounderError::BadSignature);
        }
        seen.push(&s.key);
    }
    if keys.keys.is_empty() || seen.len() < keys.m.max(1) {
        return Err(FounderError::TooFewSignatures { have: seen.len(), need: keys.m.max(1) });
    }
    for s in &checkpoint.signatures {
        if !verify_hybrid(&s.key, &d, &s.signature[..], ed25519_half, slh_dsa_half) {
            return Err(FounderError::BadSignature);
        }
    }
    Ok(())
}

/// **Whether a checkpoint taken now binds** (Ege's second condition, followed by `R_b` alone): the wallet's scanned tip is below [`R_B`], and so is the
/// checkpoint's height (a checkpoint for a block at or above `R_b` was signed after retirement, so it is advisory even for a fresh or rescanning wallet).
pub fn binds(tip_height: u64, checkpoint_height: u64) -> bool {
    tip_height < R_B && checkpoint_height < R_B
}

// ---- the record ----------------------------------------------------------------------------------------------------------------------------------------

/// **The record beside the wallet file: `<wallet file>.founder`.**
pub fn sidecar_path(wallet: &Path) -> PathBuf {
    let mut name = wallet.file_name().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
    name.push(".founder");
    wallet.with_file_name(name)
}

/// The checkpoint the wallet holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Taken while the wallet's scanned tip was below [`R_B`]: it binds. Otherwise it is advisory.
    pub binding: bool,
    /// The highest block this wallet had scanned without this checkpoint held (lowered by a rescan or a rollback below it).
    pub taken_at_tip: u64,
    pub checkpoint: Checkpoint,
}

/// **What the wallet holds of founder checkpoints:** the newest it took, and, after the key signed a second block at that height, that block's hash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub record: Option<Record>,
    /// The second block the founder key signed at the held checkpoint's height. While it is set, no scan runs and no checkpoint is taken.
    pub conflict: Option<Field>,
    /// Why the record on disk was ignored when it was loaded (`None`: there was none, or it was taken).
    pub ignored: Option<String>,
}

/// What became of a checkpoint offered to the record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    /// Now held; `replaced` names the height of the older one it replaced.
    Taken { height: u64, binding: bool, replaced: Option<u64> },
    /// The same height and block is already held: nothing changed.
    Same,
    /// Older than the one held: nothing changed.
    Older { offered: u64, held: u64 },
    /// A newer checkpoint that would be ADVISORY, offered while a BINDING one is held: the binding one stays (checkpoints held before retirement keep binding, as in
    /// the node) and nothing of the newer one is stored. It is said, as advisory.
    AdvisoryNotKept { height: u64, block_hash: Field, held: u64 },
    /// The founder key signed another block at the held checkpoint's height (now, or before: a conflict stands until the user clears it).
    Conflict { height: u64, held: Field, offered: Field },
    /// It does not verify against the founder key compiled into this wallet.
    Refused(FounderError),
}

impl Held {
    /// **The record beside `wallet`, checked again under `keys`.** A file that is not there is no record; one that does not parse or does not verify (another
    /// network's, another chain's, or edited) is IGNORED with a sentence and left as found.
    pub fn load(wallet: &Path, keys: &FounderKeys) -> Held {
        let path = sidecar_path(wallet);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Held::default(),
            Err(e) => return Held { ignored: Some(record_ignored(&path, &e.to_string())), ..Held::default() },
        };
        match Held::from_bytes(&bytes).and_then(|held| {
            let record = held.record.as_ref().expect("a parsed record");
            verify(keys, &record.checkpoint).map_err(|e| e.to_string())?;
            if record.checkpoint.height == 0 {
                return Err(FounderError::GenesisCannotBind.to_string());
            }
            Ok(held)
        }) {
            Ok(held) => held,
            Err(why) => Held { ignored: Some(record_ignored(&path, &why)), ..Held::default() },
        }
    }

    /// The record's bytes: `version | binding | taken_at_tip | wire | [conflict]`. Empty when nothing is held.
    pub fn to_bytes(&self) -> Vec<u8> {
        let Some(r) = &self.record else { return Vec::new() };
        let Some(wire) = r.checkpoint.to_wire() else { return Vec::new() };
        let mut out = Vec::with_capacity(10 + wire.len() + 32);
        out.push(RECORD_VERSION);
        out.push(u8::from(r.binding));
        out.extend_from_slice(&r.taken_at_tip.to_le_bytes());
        out.extend_from_slice(&wire);
        if let Some(c) = &self.conflict {
            out.extend_from_slice(c);
        }
        out
    }

    /// Parses a record (no signature check: [`load`](Self::load) makes it).
    pub fn from_bytes(bytes: &[u8]) -> Result<Held, String> {
        const HEAD: usize = 10;
        if bytes.len() < HEAD + WIRE_HEADER_BYTES || bytes.len() > HEAD + MAX_WIRE_BYTES + 32 {
            return Err(format!("{} bytes is no record's length", bytes.len()));
        }
        if bytes[0] != RECORD_VERSION {
            return Err(format!("version {} is not this wallet's ({RECORD_VERSION})", bytes[0]));
        }
        let binding = match bytes[1] {
            0 => false,
            1 => true,
            b => return Err(format!("the binding byte is {b}, not 0 or 1")),
        };
        let taken_at_tip = u64::from_le_bytes(bytes[2..HEAD].try_into().expect("8 bytes"));
        let count = usize::from(bytes[HEAD + 40]).min(MAX_SIGNATURES + 1);
        let wire_len = WIRE_HEADER_BYTES + count * SIGNATURE_WIRE_BYTES;
        let rest = bytes.len().checked_sub(HEAD + wire_len).ok_or_else(|| "the checkpoint in it is cut short".to_string())?;
        let conflict = match rest {
            0 => None,
            32 => Some(bytes[HEAD + wire_len..].try_into().expect("32 bytes")),
            _ => return Err("the bytes after the checkpoint are not a block hash".into()),
        };
        let checkpoint = Checkpoint::from_wire(&bytes[HEAD..HEAD + wire_len]).map_err(|e| e.to_string())?;
        // A conflict names a SECOND block: one equal to the held block is no conflict, and is never believed (review, 2026-12-11).
        if conflict == Some(checkpoint.block_hash) {
            return Err("the conflict it records names the held block itself".into());
        }
        Ok(Held { record: Some(Record { binding, taken_at_tip, checkpoint }), conflict, ignored: None })
    }

    /// **Writes the record beside `wallet`, atomically** (a temporary file in the same directory, then a rename). Nothing held: the file is removed.
    pub fn save(&self, wallet: &Path) -> std::io::Result<()> {
        let path = sidecar_path(wallet);
        if self.record.is_none() {
            return match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let mut tmp_name = path.file_name().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
        tmp_name.push(format!(".tmp-{}", std::process::id()));
        let tmp = path.with_file_name(tmp_name);
        // A temporary file left by an earlier run of this process id (or a link planted at its name) is removed first, and the file is made NEW: a write never goes
        // through a link. A failed write removes it (review, 2026-12-11).
        let _ = std::fs::remove_file(&tmp);
        let written = (|| {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            f.write_all(&self.to_bytes())?;
            f.sync_all()
        })();
        if let Err(e) = written {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        std::fs::rename(&tmp, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
        }
        Ok(())
    }

    /// **`checkpoint clear --yes`: removes the record beside `wallet`** (the user's act, never a node's). `true` if there was one.
    pub fn clear(wallet: &Path) -> std::io::Result<bool> {
        match std::fs::remove_file(sidecar_path(wallet)) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// **Offers `candidate` to the record** (Ege's first condition): checked under `keys` first; the newest is kept and an older one never replaces it; the same
    /// height and block changes nothing; another block at the held height is a CONFLICT, recorded, and it stops every scan until the user clears the record.
    /// Binding if `tip_height` (the wallet's own scanned tip) AND the checkpoint's height are both below [`R_B`] ([`binds`]), advisory otherwise; a newer advisory one
    /// never replaces a held binding one ([`Offer::AdvisoryNotKept`]).
    pub fn offer(&mut self, keys: &FounderKeys, candidate: &Checkpoint, tip_height: u64) -> Offer {
        if candidate.height == 0 {
            return Offer::Refused(FounderError::GenesisCannotBind);
        }
        if let Err(e) = verify(keys, candidate) {
            return Offer::Refused(e);
        }
        let mut replaced = None;
        if let Some(r) = &self.record {
            let held = &r.checkpoint;
            if let Some(offered) = self.conflict {
                return Offer::Conflict { height: held.height, held: held.block_hash, offered };
            }
            if held.height == candidate.height {
                if held.block_hash == candidate.block_hash {
                    return Offer::Same;
                }
                self.conflict = Some(candidate.block_hash);
                return Offer::Conflict { height: held.height, held: held.block_hash, offered: candidate.block_hash };
            }
            if candidate.height < held.height {
                return Offer::Older { offered: candidate.height, held: held.height };
            }
            if r.binding && !binds(tip_height, candidate.height) {
                return Offer::AdvisoryNotKept { height: candidate.height, block_hash: candidate.block_hash, held: held.height };
            }
            replaced = Some(held.height);
        }
        let binding = binds(tip_height, candidate.height);
        self.record = Some(Record { binding, taken_at_tip: tip_height, checkpoint: candidate.clone() });
        Offer::Taken { height: candidate.height, binding, replaced }
    }

    /// **What the scan holds the chain to.** `published` is LocalNet's key (for the words).
    pub fn pin(&self, keys: &FounderKeys) -> Option<FounderPin> {
        self.record.as_ref().map(|r| FounderPin {
            height: r.checkpoint.height,
            block_hash: r.checkpoint.block_hash,
            binding: r.binding,
            conflict: self.conflict,
            published: keys.kind == KeyKind::Published,
        })
    }

    /// A rescan or a rollback took the store below the block the record was taken at: what is scanned again is scanned under the checkpoint. `true` if it changed.
    pub fn follow_store(&mut self, store: &Store) -> bool {
        let last = store.last_scanned_height();
        match self.record.as_mut() {
            Some(r) if last < r.taken_at_tip => {
                r.taken_at_tip = last;
                true
            },
            _ => false,
        }
    }
}

// ---- what a node serves --------------------------------------------------------------------------------------------------------------------------------

/// What a node's `GetAgcFounderCheckpoint` answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Served {
    /// The node does not offer the route (older than this story, or the operator did not allow it).
    NotOffered,
    /// The route failed, for this reason.
    Failed(String),
    /// The bytes (empty: the node holds none) and the node's word on whether binding checkpoints have retired.
    Answer { checkpoint: Vec<u8>, retired: bool },
}

/// **Offers what a node served to the record and says what happened.** `node` names the node in the sentences; `store` is the wallet's (its tip decides binding or
/// advisory, and a block it still keeps is compared at once). Nothing a node serves can make the wallet drop or replace a newer checkpoint it holds.
pub fn take_served(held: &mut Held, keys: &FounderKeys, served: Served, store: &Store, node: &str) -> Vec<String> {
    served_lines(held, keys, served, store, node).into_iter().map(capitalised).collect()
}

fn capitalised(line: String) -> String {
    let mut c = line.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => line,
    }
}

fn served_lines(held: &mut Held, keys: &FounderKeys, served: Served, store: &Store, node: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let (bytes, retired) = match served {
        Served::NotOffered => {
            lines.push(serves_none(node, held));
            return lines;
        },
        Served::Failed(why) => {
            lines.push(format!("The founder checkpoint could not be read from {node}: {why}. {}", stands(held)));
            return lines;
        },
        Served::Answer { checkpoint, retired } => (checkpoint, retired),
    };
    if bytes.is_empty() {
        lines.push(serves_none(node, held));
        return lines;
    }
    let candidate = match Checkpoint::from_wire(&bytes) {
        Ok(c) => c,
        Err(e) => {
            lines.push(format!("{node} served something that is not a founder checkpoint ({e}); it was not taken. {}", stands(held)));
            return lines;
        },
    };
    lines.extend(offer_lines(held, keys, &candidate, store, &format!("{node} served")));
    if retired && store.last_scanned_height() < R_B {
        lines.push(format!(
            "{node} says binding founder checkpoints have retired on its chain; this wallet follows block {} alone (the nodes may also end them earlier, by measured mining), so a checkpoint it takes while its own scanned tip and the checkpoint's block are below that block still binds here.",
            group(R_B)
        ));
    }
    lines
}

/// The sentences for an offer of `candidate` (from a node, or a file the user gave: `from` says which).
pub fn offer_lines(held: &mut Held, keys: &FounderKeys, candidate: &Checkpoint, store: &Store, from: &str) -> Vec<String> {
    let mut lines = Vec::new();
    match held.offer(keys, candidate, store.last_scanned_height()) {
        Offer::Taken { height, binding, replaced } => {
            let older = replaced.map_or(String::new(), |r| format!(" in place of the older one at block {r}"));
            let how = if binding { "It binds" } else { "It is advisory and binds nothing" };
            lines.push(format!("{from} a founder checkpoint at block {height}, {}; this wallet now holds it{older}. {how}.", signed_with(keys)));
            let r = held.record.as_ref().expect("just taken");
            if r.taken_at_tip >= height {
                match store.block_hash(height) {
                    Some(stored) if stored == r.checkpoint.block_hash => {},
                    Some(_) if !r.binding => lines.push(advisory(keys.kind, height, false)),
                    Some(stored) => {
                        lines.push(contradicted(height, &r.checkpoint.block_hash, Some(&stored), keys.kind == KeyKind::Published, Contradiction::StoredBefore))
                    },
                    None => lines.push(unchecked(height)),
                }
            }
        },
        Offer::AdvisoryNotKept { height, block_hash, held: h } => {
            let agrees = store.block_hash(height).is_none_or(|x| x == block_hash);
            lines.push(format!(
                "{} The binding founder checkpoint this wallet holds (block {h}) stays, and nothing of the newer one is kept.",
                advisory(keys.kind, height, agrees)
            ));
        },
        Offer::Same => {},
        Offer::Older { offered, held: h } => {
            lines.push(format!("{from} an older founder checkpoint (block {offered}) than the one this wallet holds (block {h}): nothing changed."))
        },
        Offer::Conflict { height, held: a, offered: b } => lines.push(conflict(height, &a, &b, keys.kind == KeyKind::Published)),
        Offer::Refused(e) => {
            lines.push(format!(
                "{from} a checkpoint that does not verify against the founder key compiled into this wallet ({e}); it was not taken. {}",
                stands(held)
            ));
            if keys.kind == KeyKind::PlaceholderHalf {
                lines.push(none_held(keys));
            }
        },
    }
    lines
}

/// **`checkpoint add`**: offers `candidate` to the record beside `wallet` and says what happened. A record that was ignored on load is said first and is never saved
/// over (it is left as found): what is taken is then held for this command only.
pub fn add_lines(wallet: &Path, keys: &FounderKeys, candidate: &Checkpoint, store: &Store) -> Vec<String> {
    let mut held = Held::load(wallet, keys);
    let was = held.clone();
    let mut lines: Vec<String> = held.ignored.iter().cloned().collect();
    lines.extend(offer_lines(&mut held, keys, candidate, store, "The file holds"));
    if held.record != was.record || held.conflict != was.conflict {
        if held.ignored.is_some() {
            lines.push("The record file was not changed (it is left as found); what this wallet took is held for this command only.".into());
        } else if let Err(e) = held.save(wallet) {
            lines.push(format!("The founder checkpoint record could not be written ({e}); it is held for this command only."));
        }
    }
    lines
}

/// **The sentences after a scan: what the held checkpoint says of the chain this wallet scanned.** `report` is the scan's (it says what the node served at the
/// checkpoint's height, if the scan read that block).
pub fn state_lines(held: &Held, keys: &FounderKeys, store: &Store, report: Option<&ScanReport>) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(why) = &held.ignored {
        lines.push(why.clone());
    }
    let Some(r) = &held.record else {
        lines.push(none_held(keys));
        return lines;
    };
    let c = &r.checkpoint;
    if let Some(other) = &held.conflict {
        lines.push(conflict(c.height, &c.block_hash, other, keys.kind == KeyKind::Published));
        return lines;
    }
    let last = store.last_scanned_height();
    if last < c.height {
        lines.push(format!(
            "This wallet holds a founder checkpoint at block {}, and the chain it scanned ends at block {last}, below it: the node is behind, and the checkpoint stays held.",
            c.height
        ));
        return lines;
    }
    let seen = store.block_hash(c.height).or_else(|| report.and_then(|r| r.checkpoint_served.filter(|(h, _)| *h == c.height).map(|(_, x)| x)));
    let checked = r.taken_at_tip < c.height || seen.is_some();
    if !checked {
        lines.push(unchecked(c.height));
        return lines;
    }
    if seen.is_none() && !r.binding {
        // Advisory, its block scanned AFTER it was taken (nothing stopped on it) and no longer kept: whether they agreed is not known (review, 2026-12-11).
        lines.push(advisory_unknown(keys.kind, c.height));
        return lines;
    }
    if !r.binding {
        lines.push(advisory(keys.kind, c.height, seen.is_none_or(|x| x == c.block_hash)));
        return lines;
    }
    if let Some(x) = seen.filter(|x| *x != c.block_hash) {
        lines.push(contradicted(c.height, &c.block_hash, Some(&x), keys.kind == KeyKind::Published, Contradiction::StoredBefore));
        return lines;
    }
    lines.push(vouched(keys.kind, c.height));
    if keys.kind != KeyKind::Published && report.is_some_and(|r| r.checkpoint_header_unchecked) {
        lines.push(header_unchecked(c.height));
    }
    lines
}

/// **`checkpoint show`**: the state in words, the conflict repeated, and what a stolen key could do.
pub fn show_lines(held: &Held, keys: &FounderKeys, store: &Store) -> Vec<String> {
    let mut lines = state_lines(held, keys, store, None);
    if let Some(r) = &held.record {
        lines.push(format!(
            "Held: block {} ({}), taken when this wallet had scanned to block {}, {}.",
            r.checkpoint.height,
            hex(&r.checkpoint.block_hash),
            r.taken_at_tip,
            if r.binding { "binding" } else { "advisory" }
        ));
    }
    lines.push(retirement_line());
    if keys.kind != KeyKind::Published {
        lines.push(STOLEN_KEY.into());
        lines.push(IN_A_NODE.into());
    }
    lines
}

/// **The second node's answer beside the first's** (`scan --second-node`): which is newer. Nothing of it is taken.
pub fn second_node_line(held: &Held, keys: &FounderKeys, second: &str, served: Served) -> String {
    capitalised(second_line(held, keys, second, served))
}

fn second_line(held: &Held, keys: &FounderKeys, second: &str, served: Served) -> String {
    let theirs = match served {
        Served::Answer { checkpoint, .. } if !checkpoint.is_empty() => match Checkpoint::from_wire(&checkpoint).map_err(|e| e.to_string()).and_then(|c| {
            if c.height == 0 {
                return Err(FounderError::GenesisCannotBind.to_string());
            }
            verify(keys, &c).map_err(|e| e.to_string())?;
            Ok(c)
        }) {
            Ok(c) => c,
            Err(why) => {
                let why_none = if keys.kind == KeyKind::PlaceholderHalf { format!(" {}", none_held(keys)) } else { String::new() };
                return format!("{second} served a founder checkpoint that does not verify against the key compiled into this wallet ({why}); nothing of it was taken.{why_none}");
            },
        },
        Served::Answer { .. } | Served::NotOffered => return format!("{second} serves no founder checkpoint; nothing of it was taken."),
        Served::Failed(why) => return format!("The founder checkpoint could not be read from {second}: {why}."),
    };
    let Some(mine) = held.record.as_ref().map(|r| &r.checkpoint) else {
        return format!("{second} serves a founder checkpoint at block {}; this wallet holds none, and takes nothing from a second node.", theirs.height);
    };
    if theirs.height == mine.height && theirs.block_hash == mine.block_hash {
        format!("{second} serves the founder checkpoint this wallet holds (block {}).", mine.height)
    } else if theirs.height == mine.height {
        conflict(mine.height, &mine.block_hash, &theirs.block_hash, keys.kind == KeyKind::Published)
    } else if theirs.height > mine.height {
        format!(
            "{second} serves a NEWER founder checkpoint (block {}) than the one this wallet holds (block {}); nothing of it was taken: a scan of your own node, or `agc-wallet checkpoint add FILE`, takes one. The two nodes are said, not judged.",
            theirs.height, mine.height
        )
    } else {
        format!("{second} serves an older founder checkpoint (block {}) than the one this wallet holds (block {}).", theirs.height, mine.height)
    }
}

// ---- one scan --------------------------------------------------------------------------------------------------------------------------------------------

/// **What one scan does with the founder checkpoint** (`route::scan_node_founder` only names it). Before: the record beside the wallet file is loaded (checked again),
/// follows a rescan or a rollback below it, and, when the scan asks (`scan`, `rescan`), the node's answer is offered to it; a changed record is written. After: the
/// report carries what was said and what the checkpoint says of the chain scanned.
pub struct Pass {
    keys: FounderKeys,
    held: Held,
    said: Vec<String>,
    asked: bool,
}

impl Pass {
    /// The record beside `store`'s own wallet file, written back when it changed.
    pub fn before_scan(store: &Store, network: Network, ask: Option<&dyn Fn() -> Served>, node: &str) -> Pass {
        Pass::with_record(store, network, ask, node, store.path(), true)
    }

    /// **The record beside `wallet` (not necessarily `store`'s own file), held to `store`'s chain.** `write`: a changed record is written back beside `wallet`.
    /// `scan --second-node` scans a COPY of the wallet file at another path against the second node: it holds that scan to the wallet's OWN record (`wallet` is the
    /// original file) and never writes it (`write` false), so a binding checkpoint binds the second node's chain too.
    pub fn with_record(store: &Store, network: Network, ask: Option<&dyn Fn() -> Served>, node: &str, wallet: &Path, write: bool) -> Pass {
        let keys = FounderKeys::for_network(network);
        let mut held = Held::load(wallet, &keys);
        let was = held.clone();
        held.follow_store(store);
        let mut said = ask.map_or_else(Vec::new, |ask| take_served(&mut held, &keys, ask(), store, node));
        let changed = held.record != was.record || held.conflict != was.conflict;
        if changed && write {
            if held.ignored.is_some() {
                // The file on disk did not verify and is LEFT AS FOUND: never saved over.
                said.push("The record file was not changed (it is left as found); what this wallet took is held for this command only.".into());
            } else if let Err(e) = held.save(wallet) {
                said.push(format!("The founder checkpoint record beside this wallet could not be written ({e}); it is held for this command only."));
            }
        }
        Pass { keys, held, said, asked: ask.is_some() }
    }

    /// What the scan holds the chain to.
    pub fn pin(&self) -> Option<FounderPin> {
        self.held.pin(&self.keys)
    }

    /// The report of a scan that asked carries the sentences; one that did not ask says nothing.
    pub fn after_scan(self, result: Result<ScanReport, crate::scan::ScanFailed>, store: &Store) -> Result<ScanReport, crate::scan::ScanFailed> {
        if !self.asked {
            return result;
        }
        match result {
            Ok(mut report) => {
                report.founder = self.said;
                report.founder.extend(state_lines(&self.held, &self.keys, store, Some(&report)));
                Ok(report)
            },
            Err(mut failed) => {
                failed.partial.founder = self.held.ignored.into_iter().chain(self.said).collect();
                Err(failed)
            },
        }
    }
}

// ---- the words (one function per state, T7) ------------------------------------------------------------------------------------------------------------

fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn signed_with(keys: &FounderKeys) -> &'static str {
    match keys.kind {
        KeyKind::Published => "signed with LocalNet's published key (anyone can sign for it)",
        KeyKind::PlaceholderHalf | KeyKind::Real => "signed with the founder's key",
    }
}

fn stands(held: &Held) -> String {
    match &held.record {
        Some(r) => format!("The checkpoint this wallet holds (block {}) stands.", r.checkpoint.height),
        None => "This wallet holds none.".into(),
    }
}

fn serves_none(node: &str, held: &Held) -> String {
    format!("{node} serves no founder checkpoint. {}", stands(held))
}

fn record_ignored(path: &Path, why: &str) -> String {
    format!(
        "The founder checkpoint record {} was ignored and left as it is: {why}. This wallet holds no checkpoint until it takes one; `agc-wallet checkpoint clear --yes` removes the file.",
        path.display()
    )
}

/// (1), (and the other networks' "none held"): no checkpoint is held.
pub fn none_held(keys: &FounderKeys) -> String {
    match keys.kind {
        KeyKind::PlaceholderHalf => format!(
            "No founder checkpoint is held, and none can be made for {} yet: the founder key's post-quantum half has not been made (it is a placeholder until the keys are made). Nothing here vouches for this chain beyond your node's word.",
            network_name(keys.network)
        ),
        KeyKind::Published => "No founder checkpoint is held. LocalNet's founder key is published: anyone can sign for it, so one would vouch for nothing.".into(),
        KeyKind::Real => "No founder checkpoint is held: nothing here vouches for this chain beyond your node's word.".into(),
    }
}

/// (2) and (3): held, binding, and the chain this wallet scanned holds its block.
pub fn vouched(kind: KeyKind, height: u64) -> String {
    match kind {
        KeyKind::Published => format!("Signed with LocalNet's published key (anyone can sign for it) up to block {height}."),
        KeyKind::PlaceholderHalf | KeyKind::Real => format!("Vouched for by the founder's key up to block {height}. {STOLEN_KEY}"),
    }
}

/// (4): a checkpoint taken after binding checkpoints retired. Under LocalNet's published key it never says "the founder signed".
pub fn advisory(kind: KeyKind, height: u64, agrees: bool) -> String {
    let who = match kind {
        KeyKind::Published => "A checkpoint signed with LocalNet's published key (anyone can sign for it)",
        KeyKind::PlaceholderHalf | KeyKind::Real => "The founder signed a checkpoint",
    };
    format!(
        "{who} at block {height} after binding checkpoints retired (block {}). It {} with the chain this wallet scanned and binds nothing.",
        group(R_B),
        if agrees { "agrees" } else { "does NOT agree" }
    )
}

/// (4b): an advisory checkpoint whose block this wallet scanned after taking it, and no longer keeps: agreement is not known.
pub fn advisory_unknown(kind: KeyKind, height: u64) -> String {
    let who = match kind {
        KeyKind::Published => "A checkpoint signed with LocalNet's published key (anyone can sign for it)",
        KeyKind::PlaceholderHalf | KeyKind::Real => "The founder signed a checkpoint",
    };
    format!(
        "{who} at block {height} after binding checkpoints retired (block {}). This wallet no longer keeps that block, so it cannot say whether the chain it scanned agrees; it binds nothing.",
        group(R_B)
    )
}

/// (3b): the scan read the checkpoint's block, but the node gave no header for it, so its hash is the node's word (Story 21.18's check did not run there).
pub fn header_unchecked(height: u64) -> String {
    format!(
        "Your node gave no header for block {height}, so this wallet could not hold that block to its hash: the hash the founder's key signed is matched only to what your node said."
    )
}

/// (5): a block scanned before the checkpoint was held, and no longer kept.
pub fn unchecked(height: u64) -> String {
    format!("This wallet scanned block {height} before it held this checkpoint and cannot check it; `rescan` checks it.")
}

/// Where the chain was found not to hold a binding checkpoint's block (each has its own words: what was stored, and the way out).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contradiction {
    /// The scan read the block at the checkpoint's height and it is another: nothing of it, or after it, was stored.
    Scanning,
    /// This wallet already holds another block at that height (scanned before it held the checkpoint): no scan runs on until a rescan from that height.
    StoredBefore,
    /// The node's chain leaves the one this wallet scanned below that height: this wallet stays on the chain it scanned.
    Fork,
}

/// (6): the node's chain, or this wallet's, does not hold the block the checkpoint names. `at` says where it was found (and so what was stored, and the way out).
pub fn contradicted(height: u64, vouched: &Field, served: Option<&Field>, published: bool, at: Contradiction) -> String {
    let who = if published { "LocalNet's published key signed for" } else { "the founder vouched for" };
    let theirs = served.map_or_else(|| "your node's chain does not reach it".to_string(), |s| format!("your node's {}", hex(s)));
    match at {
        Contradiction::Scanning => format!(
            "Your node's chain does not contain the block {who} at block {height} (the checkpoint's {}, {theirs}). Nothing from block {height} on was stored, and nothing below it was rolled back on this node's word.",
            hex(vouched)
        ),
        Contradiction::StoredBefore => format!(
            "This wallet already holds another block at block {height} ({}) than the one {who} there ({}): it was scanned before the checkpoint was held. No scan runs on until `agc-wallet rescan --from {height}` (or lower) scans it again against a node whose chain holds that block; `agc-wallet checkpoint clear --yes` removes the checkpoint instead.",
            served.map_or_else(|| "unknown".to_string(), |s| hex(s)),
            hex(vouched)
        ),
        Contradiction::Fork => format!(
            "Your node's chain leaves the chain this wallet scanned below block {height}, where {who} {} ({theirs} there). This wallet stays on the chain it scanned, which holds that block: nothing was rolled back on this node's word.",
            hex(vouched)
        ),
    }
}

/// (7): the founder key signed two blocks at one height.
pub fn conflict(height: u64, held: &Field, offered: &Field, published: bool) -> String {
    let what = if published {
        "LocalNet's published key signed two different blocks at block {h} (anyone can sign for that key, so this says nothing about the founder)"
    } else {
        "The founder key signed two different blocks at block {h}: the key was stolen, or the founder made a mistake"
    };
    format!(
        "{} ({} and {}). This wallet keeps the first it held ({}) and scans no further until you have read this: `agc-wallet checkpoint show` repeats it, and `agc-wallet checkpoint clear --yes` removes the record.",
        what.replace("{h}", &height.to_string()),
        hex(held),
        hex(offered),
        hex(held)
    )
}

/// What `show` says of the retirement rule, as this wallet follows it.
pub fn retirement_line() -> String {
    format!(
        "Binding founder checkpoints end at block {} on every network (this wallet follows that height alone; the nodes may end them earlier, once the mining measured on the chain reaches a threshold not yet set). A checkpoint for a block at or above it, or one this wallet takes when its scanned tip is at or above it, is advisory and binds nothing; one that bound when it was taken keeps binding.",
        group(R_B)
    )
}
