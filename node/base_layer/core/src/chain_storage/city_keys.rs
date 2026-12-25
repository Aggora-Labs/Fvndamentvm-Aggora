// Copyright 2026. The AggoraCoin Project
//
// Story 5.1a: **`city_key[city]`, the trust root of Mechanism 3** (`design.md` §6.1a, §6.5a; D-45 items 1 and 4;
// `Proposed_ultimate_solution.md` §T). One Ed25519 public key per city, written once at genesis. Every award and every
// cancellation is authorised by one signature, checked against the key stored here for *that* city. The chain never
// contacts the social layer; it only recognises its signature.
//
// ⭐ **Story 23.3 (D-844, D-846): a city key is a 64-byte HYBRID key** (`mechanisms.md` §1.5: Ed25519 `‖` SLH-DSA-SHA2-128s, both signatures required, the Ed25519
//   half checked first). The table is one 1,818,496-byte row (city `i` at offset `64·i`), the key files are 28,414 rows of 64 bytes, and every award and
//   cancellation carries a 7,920-byte hybrid signature, verified by `HybridStrict` (`authority_sig.rs`). The widths are `CITY_KEY_BYTES` and
//   `CITY_SIGNATURE_BYTES`. The Foundation signer and the founder keys are hybrid too (Stories 23.4 and 23.5). ⭐ **Story 23.7: the one key that is still
//   Ed25519 alone is `k1`, the first sync's** (DW-1562), and its widths are named for it, `K1_KEY_BYTES` and `K1_SIGNATURE_BYTES`; no other Ed25519-only
//   width constant exists (`story_23_7_no_ed25519_only_width_constant_remains_on_an_authority_path`).
//
// * **One table, one row, written once.** The 28,414 keys are one 1,818,496-byte row (city `i` at offset `64·i`, the
//   roster's order, D-19), with the hash of the file it came from beside it, exactly as the roster is kept
//   (`city_counters.rs`): a genesis that writes it is one more write in the genesis batch, so the fault-injection test
//   that walks every write index of the genesis stays 28,414 times cheaper than a row per city would make it.
//   `write_genesis_keys` is the **only** function that puts to this table; no path subtracts, rewrites or deletes. A reorg
//   or rewind never reaches it (the genesis is height 0 and is never rewound past).
// * **The key set is verified at every start** against `CITY_KEYS_SHA256` before anything is parsed, and a table already
//   in the store must be byte-identical to it. ⭐ **Story 16.24 (D-812, D-814) decided how a city's key changes, and the design makes this check
//   stay as it is, deliberately:** a re-key does NOT rewrite this row. It is an item the Foundation's two keys sign, carried in the fifth body
//   list, whose per-city key records live in the Foundation table (`foundation/rekey.rs`, rows `0x90` and `0xA0`, one undo log with the term
//   rows). The key IN FORCE for a city at an epoch is this row's key (or the key of the decision that added the city) OVERLAID by those records:
//   `key_at`, read through the SAME resolver the city counters use, never applied, so a reorg across a seal or a switch needs no write here.
//   `write_genesis_keys` stays the only write to this table, and a store whose row differs from the frozen set is still a corrupt or tampered
//   store and is refused. Every new key is run through `usable_key` and held distinct from every key ever used, by the re-key's own checks
//   (`phase1_math::CityKeyTable::repoint` checks only roster range and distinctness among CURRENT keys, and is a test seam).
// * **Distinct, asserted at the door.** `phase1_math::CityKeyTable::new` refuses a set with a repeated key (D-45 item 4:
//   one shared key means one theft takes every treasury), and `CityKeySet` additionally refuses any entry that is not a
//   valid, non-small-order Ed25519 point. A set that fails either can never be a genesis.
// * **One verify entry point**, `CityKeys::verify_city_sig`, for Stories 5.2, 5.3 and 5.7. The rule is
//   `phase1_math::CityKeyTable::verify_city_sig` (NFR4: one copy); this module supplies the scheme and the storage.
//   ⛔ Never a second implementation.
// * ⛔ **A public key only.** The fixture (`Resources/city-signing-keys.bin`) is a *placeholder* whose keys are
//   hash-to-point outputs: no secret scalar was ever chosen, so nobody knows one. The launch set is an operations task
//   (D-45 item 4: hardware token, never on the web server) and replaces that file, and `CITY_KEYS_SHA256` with it.
// * **Story 9.3 (D-129): ONE exception, LocalNet.** `Network::LocalNet` uses `Resources/city-signing-keys-localnet.bin` instead, whose
//   secrets are PUBLISHED (seed of city `i` = `sha256("AGC/v1/localnet-city-key" || i LE)`) so a private network can sign an award. The set
//   is chosen at runtime, by the network the engine is opened for (`CityKeySet::frozen_for`, `CityKeys::from_store`): the default binary
//   serves LocalNet as well as TestNet, so no build flag could keep it out. TestNet and MainNet keep the placeholder set, byte for byte
//   (`the_testnet_and_mainnet_key_set_is_unchanged`), and a store written for one network is refused by the other.
//   ⭐ **Story 6.7a (D-921 (c)): TestNet and MainNet read TWO files now**, `Resources/city-signing-keys-testnet.bin` (a BYTE COPY of MainNet's placeholder
//   while no TestNet key is held, so no manifest line moves) and `Resources/city-signing-keys.bin`; Story 6.7 replaces TestNet's, Story 23.9 MainNet's.
// * ⛔ **This key cannot move money.** It authorises; consensus pays (I-6), bounded by §5.2a's monthly cap.
//
// ⛔ Every write goes through the `KvStore` it is handed. Story 2.6b hands it a *staged* table, so nothing persists until the
// block's one atomic batch commits (`design.md` §5.2z).
use std::sync::{Arc, OnceLock};

use ed25519_dalek::{Signature, VerifyingKey};
use phase1_math::{
    CityKeyError,
    CityKeyTable,
    CityPublicKey,
    SignatureScheme,
    CITY_COUNT,
    HYBRID_ED25519_KEY_BYTES,
    HYBRID_ED25519_SIGNATURE_BYTES,
    HYBRID_KEY_BYTES,
    HYBRID_SIGNATURE_BYTES,
};
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;

pub(crate) use super::key_check::usable_hybrid_key;
pub use super::authority_sig::{localnet_city_secret, HybridSecret, HybridStrict, HYBRID_PARAMETER_SET};

#[cfg(any(test, feature = "fault-injection"))]
use crate::chain_storage::kv::ChainStateLmdb;
#[cfg(test)]
use crate::chain_storage::kv::MemKvStore;
use crate::chain_storage::kv::{KvStore, StoreError};

/// MainNet's placeholder genesis key set as committed: `Resources/city-signing-keys.bin`, pulled in the way `k_table.bin` is.
const CITY_KEYS_BIN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../Resources/city-signing-keys.bin"
));
/// `Resources/city-signing-keys.bin.sha256`: MainNet's table (Story 6.7a, D-921: TestNet has its own file now, below, which is a byte copy of this one
/// until Story 6.7 replaces it). The node refuses to start on any other bytes. Story 23.3 (D-844: 28,414 hybrid rows of 64 bytes): it was
/// `cf18f43b2af893dff447c6974a6a425f45663e19fa2f585b0080ba062283d334` (the 32-byte rows; Story 1.24's 28,414 cities, D-806's 28,536 before that).
pub const CITY_KEYS_SHA256: &str = "80f0f51fae867b89697ba9e8bfc48b7a267a9c77d7320fa61025008690c4ace5";
/// **Story 6.7a (D-921 (c)): TestNet's own table**, `Resources/city-signing-keys-testnet.bin`, pulled in the same way. ⛔ **Today it is a BYTE COPY of
/// MainNet's placeholder** (`cmp` shows them equal; a test pins both hashes to one literal), so no manifest line, no `G` and no `MANIFEST.sha256` moves with
/// the split; it exists so that Story 6.7 can replace TestNet's table with one whose keys somebody holds without touching MainNet's.
const CITY_KEYS_TESTNET_BIN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../Resources/city-signing-keys-testnet.bin"
));
/// `Resources/city-signing-keys-testnet.bin.sha256`: the same literal as [`CITY_KEYS_SHA256`] while the file is a copy (Story 6.7a).
pub const CITY_KEYS_TESTNET_SHA256: &str = "80f0f51fae867b89697ba9e8bfc48b7a267a9c77d7320fa61025008690c4ace5";
/// **Story 9.3 (D-129): the LocalNet-ONLY key set**, `Resources/city-signing-keys-localnet.bin` (built by
/// `Resources/build_localnet_city_keys.py`). ⛔ **Its secrets are PUBLISHED on purpose** (seed of city `i` =
/// `sha256("AGC/v1/localnet-city-key" || i as u32 LE)`), so a private network can sign an award. It is chosen **at runtime,
/// by network** (`CityKeySet::frozen_for`): the default binary serves LocalNet as well as TestNet (`network_check.rs`), so no
/// build flag could keep it out of a TestNet binary. TestNet and MainNet keep the placeholder set above, byte for byte.
const CITY_KEYS_LOCALNET_BIN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../Resources/city-signing-keys-localnet.bin"
));
/// `Resources/city-signing-keys-localnet.bin.sha256`. Story 23.3 (D-844: hybrid rows): it was
/// `ff00084d6d40267d0fe95c0b2b7845d208fb503a7c5a5680defbe646cae5b84c` (the 32-byte rows).
pub const CITY_KEYS_LOCALNET_SHA256: &str = "f2af949c1e405067d3f2f6d37a96a2383b3128ee858465be5c98763813951db5";

/// The hash of the key set `network` uses: LocalNet and TestNet each their own file (Story 6.7a), every other network (MainNet) the placeholder set.
pub fn expected_sha256(network: Network) -> &'static str {
    match network {
        Network::LocalNet => CITY_KEYS_LOCALNET_SHA256,
        Network::TestNet => CITY_KEYS_TESTNET_SHA256,
        _ => CITY_KEYS_SHA256,
    }
}

/// **`k1`'s public key `K1`**: a compressed Ed25519 key, the one key on the chain that is Ed25519 alone (the first sync's, D-132; DW-1562). ⚠️ NOT the width
/// of an authority key: a city's, the Foundation signer's and the founder's are hybrid ([`CITY_KEY_BYTES`]; Stories 23.3, 23.4, 23.5).
pub const K1_KEY_BYTES: usize = HYBRID_ED25519_KEY_BYTES;
/// **`k1`'s signature on a first sync**: an Ed25519 signature. ⚠️ NOT the width of an authority signature ([`CITY_SIGNATURE_BYTES`]), which is hybrid.
pub const K1_SIGNATURE_BYTES: usize = HYBRID_ED25519_SIGNATURE_BYTES;
/// **Story 23.3 (D-844): a city key**, `ed25519_pk ‖ slh_pk` (`mechanisms.md` §1.5): one row of the key files.
pub const CITY_KEY_BYTES: usize = HYBRID_KEY_BYTES;
/// **Story 23.3 (D-844): the signature on an award or a cancellation**, `ed25519_sig ‖ slh_sig`.
pub const CITY_SIGNATURE_BYTES: usize = HYBRID_SIGNATURE_BYTES;
const _: () = assert!(CITY_KEY_BYTES == 64 && CITY_SIGNATURE_BYTES == 7_920);

/// The key table's one row, and the key under which its source hash is kept beside it.
const KEYS_KEY: [u8; 1] = [0x00];
const KEYS_HASH_KEY: [u8; 1] = [0x01];

#[derive(Debug, thiserror::Error)]
pub enum CityKeyStoreError {
    #[error("the embedded city key set hashes to {found}, not the frozen {expected}: this build is not this chain")]
    HashMismatch { expected: String, found: String },
    #[error("the city key set is malformed: {0}")]
    Malformed(String),
    #[error("city key {city} is not a usable public key: {why}")]
    BadKey { city: u32, why: &'static str },
    #[error(transparent)]
    NotAGenesis(#[from] CityKeyErrorWrapper),
    #[error("the city key table is already written: it is written once, at genesis, and by no path afterwards")]
    AlreadyWritten,
    #[error("the store holds a city key table that is not the frozen one ({0}): refused, never opened")]
    StoredMismatch(String),
    #[error("the store holds a city key table's source-hash row but no table row: a partial write, refused")]
    HashRowWithoutKeys,
    #[error("the store holds a city key table row but no source-hash row: a partial write, refused")]
    KeysWithoutHashRow,
    #[error("the store holds a chain but no city key table: a corrupt store")]
    KeysMissing,
    /// Story 10.4: the decision store an added city's key is read from could not be read. A machine's fault: never read as "the signature is bad".
    #[error("the decision store an added city's key is read from is unreadable: {0}")]
    Terms(String),
    #[error("storage error: {0}")]
    Store(#[from] StoreError),
}

/// `phase1_math::CityKeyError` has no `std::error::Error` impl (that crate is dependency-free); this carries it.
#[derive(Debug, thiserror::Error)]
#[error("not a genesis key set: {0:?}")]
pub struct CityKeyErrorWrapper(pub CityKeyError);

impl From<CityKeyError> for CityKeyStoreError {
    fn from(e: CityKeyError) -> Self {
        CityKeyStoreError::NotAGenesis(CityKeyErrorWrapper(e))
    }
}

/// Ed25519 as RFC 8032, checked with `verify_strict`: a non-canonical or small-order `R`, or a small-order key, is refused,
/// so a signature has exactly one valid encoding per message. A key or signature that does not decode is `false`.
///
/// ⭐ Since Stories 23.3 to 23.5 every authority key is hybrid ([`HybridStrict`]), so this scheme is `k1`'s alone (the first sync, DW-1562).
pub struct Ed25519Strict;

impl SignatureScheme<[u8; K1_KEY_BYTES]> for Ed25519Strict {
    fn verify(public_key: &[u8; K1_KEY_BYTES], msg: &[u8], signature: &[u8]) -> bool {
        let Ok(key) = VerifyingKey::from_bytes(public_key) else { return false };
        let Ok(sig) = Signature::from_slice(signature) else { return false };
        key.verify_strict(msg, &sig).is_ok()
    }
}

/// **Story 23.3 (D-844, DW-1577): [`HybridStrict`] with the bounded memory of signatures that passed** (`authority_sig::verify_remembered`): the scheme the
/// city keys are checked by on every consensus and lane path. Same verdict as `HybridStrict`; a hit skips only the verify.
pub struct RememberedHybrid;

impl SignatureScheme<CityPublicKey> for RememberedHybrid {
    fn verify(public_key: &CityPublicKey, msg: &[u8], signature: &[u8]) -> bool {
        super::authority_sig::verify_remembered(public_key, msg, signature)
    }
}

/// **Story 9.7 (D-132): the public key of an Ed25519 seed**: the one scalar multiplication the first release spends to link `k2` to
/// `K1` (`phase1_math::check_release`'s `public_of`). Per award, once. The seed is `k1`, the 32-byte seed of RFC 8032.
pub fn ed25519_public_of(seed: &[u8; 32]) -> [u8; K1_KEY_BYTES] {
    ed25519_dalek::SigningKey::from_bytes(seed).verifying_key().to_bytes()
}

/// `seed`'s Ed25519 signature over `msg` (Story 9.7 as a test seam; Story 16.7 made it public). ⛔ **The chain never signs; a wallet, a signing tool or a
/// test does, and ONLY over a digest the verifier computes** (`StageAction::first_sync` calls this beside its digest, so no tool builds a preimage of
/// its own). `k1`'s signature: an authority signs hybrid ([`hybrid_sign`]).
pub fn ed25519_sign(seed: &[u8; 32], msg: &[u8]) -> [u8; K1_SIGNATURE_BYTES] {
    use ed25519_dalek::Signer;
    ed25519_dalek::SigningKey::from_bytes(seed).sign(msg).to_bytes()
}

/// **Story 23.2 (D-844): the hybrid signer and its public key**, beside `ed25519_sign` and under the same rule (only over a digest the
/// verifier computes). Defined in the neutral `authority_sig` module with the verifier. No chain rule uses a hybrid key yet.
pub use super::authority_sig::{hybrid_public_of, hybrid_sign};

/// **Story 23.3 (D-844): is `key` a usable city key** (`mechanisms.md` §1.5): its Ed25519 half a canonical prime-order point, the two halves different, the
/// SLH-DSA half not all zero. The check a genesis table, a term decision's ADD key and a re-key's `new_key` all pass; exposed for the offline signing tool,
/// which refuses before anybody signs what the chain would refuse.
pub fn usable_city_key(key: &CityPublicKey) -> Result<(), &'static str> {
    super::key_check::usable_hybrid_key(key)
}

/// A key-set load failure, cached in a form that can be cloned out again with its variant intact.
#[derive(Clone)]
enum Failure {
    Hash { found: String },
    Other(String),
}

/// The 28,414 keys, validated: `CITY_COUNT` of them, each half distinct across the table (`phase1_math`), each a usable hybrid key (`usable_hybrid_key`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CityKeySet {
    table: CityKeyTable,
}

impl CityKeySet {
    /// MainNet's key set this build embeds (Story 6.7a: TestNet has [`testnet`](Self::testnet)), verified against `CITY_KEYS_SHA256` **before
    /// anything is parsed** and parsed once per process.
    pub fn frozen() -> Result<Arc<CityKeySet>, CityKeyStoreError> {
        static SET: OnceLock<Result<Arc<CityKeySet>, Failure>> = OnceLock::new();
        Self::cached(&SET, CITY_KEYS_BIN, CITY_KEYS_SHA256)
    }

    /// **Story 6.7a (D-921 (c)):** TestNet's own set, verified against `CITY_KEYS_TESTNET_SHA256`. Today the same bytes as MainNet's.
    pub fn testnet() -> Result<Arc<CityKeySet>, CityKeyStoreError> {
        static SET: OnceLock<Result<Arc<CityKeySet>, Failure>> = OnceLock::new();
        Self::cached(&SET, CITY_KEYS_TESTNET_BIN, CITY_KEYS_TESTNET_SHA256)
    }

    /// **Story 9.3:** the LocalNet-only set (published secrets), verified against `CITY_KEYS_LOCALNET_SHA256`.
    pub fn localnet() -> Result<Arc<CityKeySet>, CityKeyStoreError> {
        static SET: OnceLock<Result<Arc<CityKeySet>, Failure>> = OnceLock::new();
        Self::cached(&SET, CITY_KEYS_LOCALNET_BIN, CITY_KEYS_LOCALNET_SHA256)
    }

    /// The set `network` uses, chosen at runtime: LocalNet the published-secret set, TestNet its own (Story 6.7a), MainNet the placeholder.
    pub fn frozen_for(network: Network) -> Result<Arc<CityKeySet>, CityKeyStoreError> {
        match network {
            Network::LocalNet => Self::localnet(),
            Network::TestNet => Self::testnet(),
            _ => Self::frozen(),
        }
    }

    fn cached(
        cell: &'static OnceLock<Result<Arc<CityKeySet>, Failure>>,
        bytes: &'static [u8],
        expected: &'static str,
    ) -> Result<Arc<CityKeySet>, CityKeyStoreError> {
        cell.get_or_init(|| {
            CityKeySet::verify_and_parse_against(bytes, expected)
                .map(Arc::new)
                .map_err(|e| match e {
                    CityKeyStoreError::HashMismatch { found, .. } => Failure::Hash { found },
                    other => Failure::Other(other.to_string()),
                })
        })
        .clone()
        .map_err(|f| match f {
            Failure::Hash { found } => CityKeyStoreError::HashMismatch { expected: expected.into(), found },
            Failure::Other(why) => CityKeyStoreError::Malformed(why),
        })
    }

    /// Checks `bytes` against `CITY_KEYS_SHA256` (MainNet's placeholder set) and only then parses it. `frozen`, `testnet` and `localnet` do the same
    /// over their embedded file and hash, through `cached`.
    pub fn verify_and_parse(bytes: &[u8]) -> Result<CityKeySet, CityKeyStoreError> {
        Self::verify_and_parse_against(bytes, CITY_KEYS_SHA256)
    }

    fn verify_and_parse_against(bytes: &[u8], expected: &str) -> Result<CityKeySet, CityKeyStoreError> {
        let found = hex::encode(Sha256::digest(bytes));
        if found != expected {
            return Err(CityKeyStoreError::HashMismatch { expected: expected.into(), found });
        }
        CityKeySet::parse(bytes)
    }

    /// Parses the raw format: `CITY_COUNT` keys of 64 bytes (`ed25519_pk ‖ slh_pk`, Story 23.3), no header, row `i` for the city at roster position `i`.
    pub fn parse(bytes: &[u8]) -> Result<CityKeySet, CityKeyStoreError> {
        if bytes.len() % CITY_KEY_BYTES != 0 {
            return Err(CityKeyStoreError::Malformed(format!(
                "{} bytes is not a whole number of {CITY_KEY_BYTES}-byte keys",
                bytes.len()
            )));
        }
        let keys = bytes
            .chunks_exact(CITY_KEY_BYTES)
            .map(|c| <CityPublicKey>::try_from(c).expect("chunk is 64 bytes"))
            .collect();
        CityKeySet::from_keys(keys)
    }

    /// A set from keys already in hand: the same validation as `parse`, so a test's set is held to the genesis's rules.
    pub fn from_keys(keys: Vec<CityPublicKey>) -> Result<CityKeySet, CityKeyStoreError> {
        for (city, key) in keys.iter().enumerate() {
            usable_hybrid_key(key).map_err(|why| CityKeyStoreError::BadKey { city: city as u32, why })?;
        }
        Ok(CityKeySet {
            table: CityKeyTable::new(keys)?,
        })
    }

    /// **Tests only**: this set with `city` re-pointed to `key`, run through the model's own re-point rule and held to the
    /// genesis's key rules. Production has no re-point (B.5 is open); Story 5.2's re-point rows use this.
    #[cfg(test)]
    pub(crate) fn repointed_for_test(&self, city: u32, key: CityPublicKey) -> CityKeySet {
        let mut table = self.table.clone();
        table.repoint(city, key).expect("the model's re-point rule accepts this re-point");
        CityKeySet::from_keys(table.iter().copied().collect()).expect("a usable key")
    }

    pub fn len(&self) -> usize {
        self.table.len()
    }

    pub fn is_empty(&self) -> bool {
        self.table.is_empty()
    }

    pub fn get(&self, city: u32) -> Option<&CityPublicKey> {
        self.table.get(city)
    }

    pub fn iter(&self) -> impl Iterator<Item = &CityPublicKey> {
        self.table.iter()
    }

    /// The bytes the table's row holds: every key, in roster order.
    pub fn encode(&self) -> Vec<u8> {
        self.table.iter().flatten().copied().collect()
    }
}

/// `city_key[city]`, over one store.
pub struct CityKeys {
    store: Box<dyn KvStore>,
    /// `None` until the genesis writes it (a store holding no chain).
    keys: Option<Arc<CityKeySet>>,
    /// The network whose key set this engine holds and writes (Story 9.3).
    network: Network,
    /// **Story 10.4: where an ADDED city's key is read from** (the decision store, `term_resolver`): a city a complete decision added has its
    /// key in the decision's `add` entry (32 B, one key per city, D-45), not in the genesis row, which stays frozen by hash. `None` = no city
    /// was ever added (every engine that never sees a Foundation).
    terms: Option<std::rc::Rc<crate::chain_storage::term_resolver::TermResolver>>,
}

impl CityKeys {
    /// Opens over the one store for `network`. **Verifies the key set at every start**: that network's embedded file must hash
    /// to `expected_sha256(network)`, and a table already in the store must be byte-identical to it and carry that source hash.
    pub fn from_store(store: Box<dyn KvStore>, network: Network) -> Result<Self, CityKeyStoreError> {
        let frozen = CityKeySet::frozen_for(network)?;
        let expected = expected_sha256(network);
        let keys = match store.get(&KEYS_KEY)? {
            None if store.get(&KEYS_HASH_KEY)?.is_some() => return Err(CityKeyStoreError::HashRowWithoutKeys),
            Some(_) if store.get(&KEYS_HASH_KEY)?.is_none() => return Err(CityKeyStoreError::KeysWithoutHashRow),
            Some(stored) => {
                if stored != frozen.encode() {
                    return Err(CityKeyStoreError::StoredMismatch(
                        "its bytes differ from the embedded key set".into(),
                    ));
                }
                let hash = store.get(&KEYS_HASH_KEY)?.unwrap_or_default();
                if hash != hex::decode(expected).expect("a constant hex string") {
                    return Err(CityKeyStoreError::StoredMismatch("its recorded source hash differs".into()));
                }
                Some(frozen)
            },
            None => None,
        };
        Ok(CityKeys { store, keys, network, terms: None })
    }

    /// **Tests only**: a fresh engine over an in-memory store.
    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self::from_store(Box::new(MemKvStore::new()), Network::TestNet).expect("a fresh in-memory store holds nothing to refuse")
    }

    #[cfg(any(test, feature = "fault-injection"))]
    pub fn from_lmdb_env(env: &ChainStateLmdb, network: Network) -> Result<Self, CityKeyStoreError> {
        Self::from_store(Box::new(env.city_keys.clone()), network)
    }

    /// **Tests only**: an engine holding `set`, as if the genesis had written it.
    #[cfg(test)]
    pub(crate) fn with_set_for_test(set: Arc<CityKeySet>) -> Self {
        let mut e = Self::in_memory();
        e.keys = Some(set);
        e
    }

    /// **Tests only (Story 6.7a): an engine for `network` holding `set`**, as if that network's genesis had written it: a derived table stands in for the
    /// embedded one, so an award signed by a derived key is judged by the network's own rules.
    #[cfg(test)]
    pub(crate) fn from_set_for_test(set: Arc<CityKeySet>, network: Network) -> Self {
        let mut e = Self::from_store(Box::new(MemKvStore::new()), network).expect("a fresh in-memory store holds nothing to refuse");
        e.keys = Some(set);
        e
    }

    /// Story 10.4: gives this engine the resolver that reads an added city's key (the SAME resolver the city counters read, so the two can never
    /// disagree about who is on the roster). Call once at open.
    pub fn set_term_source(&mut self, resolver: std::rc::Rc<crate::chain_storage::term_resolver::TermResolver>) {
        self.terms = Some(resolver);
    }

    /// **Story 10.4: `city_key[city]` over the LIVE roster, BEFORE any re-key**: the genesis row's key, or the key the decision that added the city gave
    /// it (the city's BASE key, revision 0). `Ok(None)` for an id on no roster; `Err` if the decision store cannot be read (never `None`: an unreadable
    /// store is not a missing key). ⛔ Story 16.24: the key a city signs with at an epoch is [`key_at`](Self::key_at), never this.
    pub fn key_of(&self, city: u32) -> Result<Option<CityPublicKey>, CityKeyStoreError> {
        if let Some(k) = self.key(city) {
            return Ok(Some(*k));
        }
        match &self.terms {
            Some(t) => t.added_key(city).map_err(|e| CityKeyStoreError::Terms(e.to_string())),
            None => Ok(None),
        }
    }

    /// **Story 16.24: `city_key[city]` AT `epoch`** (`mechanisms.md` §5 item 11): the base key overlaid by the city's re-key record, a pure function of
    /// the store and the epoch (`phase1_math::rekey::CityKeyRecord::key_at`). `Ok(None)` for an id on no roster; `Err` for a store that cannot be read.
    pub fn key_at(&self, city: u32, epoch: u32) -> Result<Option<CityPublicKey>, CityKeyStoreError> {
        let Some(base) = self.key_of(city)? else { return Ok(None) };
        let Some(terms) = &self.terms else { return Ok(Some(base)) };
        Ok(Some(match terms.key_record(city).map_err(|e| CityKeyStoreError::Terms(e.to_string()))? {
            Some(record) => record.key_at(epoch, &base),
            None => base,
        }))
    }

    /// Whether the genesis has written the table.
    pub fn is_written(&self) -> bool {
        self.keys.is_some()
    }

    pub fn set(&self) -> Option<&CityKeySet> {
        self.keys.as_deref()
    }

    /// `city_key[city]`, if the table is written and `city` is on the roster.
    pub fn key(&self, city: u32) -> Option<&CityPublicKey> {
        self.keys.as_ref().and_then(|k| k.get(city))
    }

    /// **The one write to the key table, anywhere** (D-45 item 4): the frozen key set, with the hash of the file it came
    /// from, written if and only if the table holds none. Called once, by the genesis, inside the genesis batch.
    /// Story 26.10: the keys of the genesis manifest's scripted chain, held in memory and never stored: `key` for `city`, filler
    /// that signs nothing for every other city. Loading a network's own set costs seconds, and the manifest must not.
    pub(crate) fn for_kats(store: Box<dyn KvStore>, network: Network, city: u32, key: CityPublicKey) -> Result<Self, CityKeyStoreError> {
        let mut keys = vec![[0u8; CITY_KEY_BYTES]; CITY_COUNT];
        for (i, filler) in keys.iter_mut().enumerate() {
            let tag = u32::try_from(i).unwrap_or(u32::MAX).to_le_bytes();
            filler[..4].copy_from_slice(&tag);
            filler[32..36].copy_from_slice(&tag);
        }
        if let Some(slot) = keys.get_mut(city as usize) {
            *slot = key;
        }
        let set = CityKeySet { table: CityKeyTable::new(keys)? };
        Ok(CityKeys { store, keys: Some(Arc::new(set)), network, terms: None })
    }

    pub fn write_genesis_keys(&mut self) -> Result<(), CityKeyStoreError> {
        self.write_set(CityKeySet::frozen_for(self.network)?)
    }

    fn write_set(&mut self, set: Arc<CityKeySet>) -> Result<(), CityKeyStoreError> {
        if self.keys.is_some() || self.store.get(&KEYS_KEY)?.is_some() {
            return Err(CityKeyStoreError::AlreadyWritten);
        }
        debug_assert_eq!(set.len(), CITY_COUNT);
        self.store.put(&KEYS_KEY, &set.encode())?;
        self.store.put(
            &KEYS_HASH_KEY,
            &hex::decode(expected_sha256(self.network)).expect("a constant hex string"),
        )?;
        self.keys = Some(set);
        Ok(())
    }

    /// **The verify entry point** (`spec-5-1a` task 2), used by Stories 5.2, 5.3 and the cancellation path: is `signature`
    /// over `msg` valid under the key stored for `city`? `false` for a city not on the roster, for a signature that is
    /// another city's, for any change to `msg`, and for a signature of the wrong length or one that does not decode.
    ///
    /// ⛔ **Tests and tools only, and it answers at epoch 0 (the genesis key, before any re-key can be in force).** No consensus path calls it: every
    /// one calls [`try_verify_city_sig_at`](Self::try_verify_city_sig_at) with the block's epoch (Story 16.24), because the key in force changes with
    /// a re-key.
    ///
    /// ⛔ **The rule is `phase1_math::CityKeyTable::verify_city_sig`, called, never restated** (NFR4): the off-roster
    /// guard and the no-early-return shape (the scheme runs against a placeholder off the roster, and the two facts are
    /// combined at the end) are that function's. This supplies the scheme (the hybrid one, Story 23.3) and the stored table. Before
    /// the genesis there is no table and nothing verifies; whether a chain has a genesis is public.
    ///
    /// ⚠️ **The caller owns domain separation.** `msg` must be a form that cannot be mistaken for another statement
    /// (an award is not a cancellation, `design.md` §6.4 H-1). This checks a signature, not what it says.
    #[cfg(test)]
    pub fn verify_city_sig(&self, city: u32, msg: &[u8], signature: &[u8]) -> bool {
        // For callers that cannot act on a store error (tests, tools): an unreadable store verifies nothing.
        self.try_verify_city_sig(city, msg, signature).unwrap_or(false)
    }

    /// [`verify_city_sig`](Self::verify_city_sig) with the store error kept apart from the verdict (Story 10.4), at epoch 0. ⛔ Tests only: see
    /// [`try_verify_city_sig_at`](Self::try_verify_city_sig_at).
    #[cfg(test)]
    pub fn try_verify_city_sig(&self, city: u32, msg: &[u8], signature: &[u8]) -> Result<bool, CityKeyStoreError> {
        self.try_verify_city_sig_at(city, 0, msg, signature)
    }

    /// **The consensus verify entry point (Story 16.24): is `signature` over `msg` valid under the key IN FORCE for `city` at `epoch`?** `Ok(false)` is a
    /// signature that does not verify (or an id on no roster); `Err` is a store that could not be read, which is this machine's fault and never the block's.
    /// A city with no re-key in force is checked by the model's table (`CityKeyTable::verify_city_sig`, the one rule, NFR4); a re-keyed city is checked
    /// under its record's key by the same scheme. `epoch` is the BLOCK's epoch: the state it reads is the parent's, so a re-key sealed in this very block
    /// is not yet seen (the freeze begins with the next block, D-814 §1 (c)).
    pub fn try_verify_city_sig_at(&self, city: u32, epoch: u32, msg: &[u8], signature: &[u8]) -> Result<bool, CityKeyStoreError> {
        let Some(in_force) = self.key_at(city, epoch)? else { return Ok(false) };
        match &self.keys {
            Some(set) if set.get(city) == Some(&in_force) => Ok(set.table.verify_city_sig::<RememberedHybrid>(city, msg, signature)),
            Some(_) => Ok(RememberedHybrid::verify(&in_force, msg, signature)),
            None => Ok(false),
        }
    }

    /// **Story 16.24: the PRE-REWIND signature check of a branch's item** (`authenticate_branch`, which runs before the node has rewound to the fork): a
    /// signature that verifies under NO key this city could be signing with on ANY history is refused early; anything else is deferred to the exact check at
    /// the block's epoch (`judge_items`). It is sound because the key in force on an unknown branch is the base key, or one a re-key gave: if the city
    /// has no record in the store and no batch of the branch names it (`branch_rekeyed`), its only possible key is the base key, and that is checked;
    /// otherwise the answer is `true` (deferred), which costs only that a bad signature on a re-keyed city waits for the apply's own check.
    ///
    /// ⛔ **It DEFERS, and never refuses, whenever our store cannot know the city's key on the branch (the room, Jean, D-814 follow-up):** a city past
    /// the genesis roster (Story 10.4: a branch may ADD that very id with another key, so the key read from our store is unsound), and EVERY city if the
    /// branch carries any term seal or chunk (`branch_has_term_items`: a decision of the branch is what adds a city). A valid branch is never refused here.
    pub fn could_have_signed(
        &self,
        city: u32,
        msg: &[u8],
        signature: &[u8],
        branch_rekeyed: &std::collections::HashSet<u32>,
        branch_has_term_items: bool,
    ) -> Result<bool, CityKeyStoreError> {
        if branch_has_term_items || (city as usize) >= CITY_COUNT {
            return Ok(true);
        }
        let rekeyed = branch_rekeyed.contains(&city) ||
            match &self.terms {
                Some(t) => t.key_record(city).map_err(|e| CityKeyStoreError::Terms(e.to_string()))?.is_some(),
                None => false,
            };
        if rekeyed {
            return Ok(true);
        }
        self.try_verify_city_sig_at(city, 0, msg, signature)
    }
}

#[cfg(test)]
mod tests;
