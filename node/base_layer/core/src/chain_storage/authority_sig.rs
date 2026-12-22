// Copyright 2026. The AggoraCoin Project
//
// Story 23.2 (D-844): **the node's ONE hybrid authority-signature verifier**, `docs/mechanisms.md` §1.5: Ed25519 AND
// SLH-DSA-SHA2-128s (FIPS 205) over the same 32-byte digest, both required, the Ed25519 half checked first.
//
// ⚠️ **Carried in stages, all three now here.** The city keys use this since Story 23.3, the Foundation signer (its payments,
// its term seals and its half of a re-key) since Story 23.4, the founder checkpoint key and the re-key's founder half since
// Story 23.5. The per-award key `k1` stays Ed25519 (DW-1562). `[CANDIDATE]`; nothing clears I-9. This concerns the authority
// keys only: it does not protect the payment proof or the note key exchange.
//
// * **The rule is `phase1_math::verify_hybrid`, called, never restated** (NFR4). This module supplies its two halves.
//   The widths are defined there and quoted from §1.5; they are re-exported here, never re-declared.
// * **One verifier.** [`HybridStrict::verify`] is the only node function that ACCEPTS a signature after SLH-DSA verification.
//   The one other caller of the SLH-DSA half, `slh_dsa_half_made_by`, asks whose a half is for the signing tool and accepts nothing.
// * **A neutral module** (as `key_check` is): it touches no AGC state and names none of it, so the consensus checkpoint
//   code imports it (Story 23.5) under the reachability guard.
// * ⛔ **What the Ed25519-first order does NOT do** (§1.5 "Order", DW-1571): the halves are not bound to each other, so
//   anyone who has seen a valid signature over a digest can join its Ed25519 half to any 7,856 bytes and make this
//   function run SLH-DSA, with no secret. The order spares that computation only against a sender who cannot produce or
//   copy a valid Ed25519 half. A caller that admits items from peers needs its own cheap checks and its own budget
//   before this call (Story 23.3).
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256, Sha512};
use phase1_math::{
    HYBRID_CONTEXT,
    HYBRID_ED25519_KEY_BYTES,
    HYBRID_ED25519_SIGNATURE_BYTES,
    HYBRID_MESSAGE_BYTES,
    HYBRID_SLH_DSA_KEY_BYTES,
    HYBRID_SLH_DSA_SIGNATURE_BYTES,
    SignatureScheme,
    verify_hybrid,
};
pub use phase1_math::{HYBRID_KEY_BYTES, HYBRID_SIGNATURE_BYTES, HybridPublicKey};
use slh_dsa::{Sha2_128s, Signature as SlhSignature, SigningKey as SlhSigningKey, VerifyingKey as SlhVerifyingKey};

/// FIPS 205 §10: a hedged signature takes `n` fresh random bytes (`addrnd`), 16 for SLH-DSA-SHA2-128s.
const ADDRND_BYTES: usize = 16;

/// The hybrid scheme as the node checks it: [`phase1_math::verify_hybrid`] over a strict Ed25519 half and a pure-mode
/// SLH-DSA-SHA2-128s half. `false`, never a panic, on any key, message or signature it cannot decode.
///
/// It checks a signature, not a key's admission: that the Ed25519 half of a key is a canonical prime-order point is the
/// rule of whatever admits the key (`key_check::usable_hybrid_key`).
pub struct HybridStrict;

impl SignatureScheme<HybridPublicKey> for HybridStrict {
    fn verify(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> bool {
        verify_hybrid(public_key, msg, signature, ed25519_half, slh_dsa_half)
    }
}

/// The Ed25519 half: `verify_strict`, the check `Ed25519Strict` makes (one Ed25519 implementation, `ed25519-dalek`).
fn ed25519_half(
    key: &[u8; HYBRID_ED25519_KEY_BYTES],
    msg: &[u8; HYBRID_MESSAGE_BYTES],
    signature: &[u8; HYBRID_ED25519_SIGNATURE_BYTES],
) -> bool {
    let Ok(key) = VerifyingKey::from_bytes(key) else {
        return false;
    };
    key.verify_strict(msg, &Signature::from_bytes(signature)).is_ok()
}

#[cfg(test)]
thread_local! {
    /// **The test seam:** how many times this thread has reached the SLH-DSA verification. In no shipped build.
    static SLH_DSA_VERIFICATIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// **The SLH-DSA parameter set** the hybrid scheme uses, by its FIPS 205 designation, read from the `slh-dsa` type the verifier is instantiated with, so the name
/// the genesis manifest and the consensus register carry (Story 23.3, DW-1573) cannot drift from the parameters actually checked. `mechanisms.md` §1.5.
pub const HYBRID_PARAMETER_SET: &str = <Sha2_128s as slh_dsa::ParameterSet>::NAME;

/// **Test seam:** how many times this thread has reached the SLH-DSA verification (Story 23.3's order-of-checks tests count it).
#[cfg(test)]
pub(crate) fn slh_dsa_verifications() -> u64 {
    SLH_DSA_VERIFICATIONS.with(std::cell::Cell::get)
}

/// The SLH-DSA half: FIPS 205 pure verification with a context string. ⛔ The only SLH-DSA verification in the node,
/// reached only through `verify_hybrid`; to ACCEPT a signature, only after the Ed25519 half passed ([`slh_dsa_half_made_by`]
/// asks whose a signature is and accepts nothing).
fn slh_dsa_half(
    key: &[u8; HYBRID_SLH_DSA_KEY_BYTES],
    context: &[u8],
    msg: &[u8; HYBRID_MESSAGE_BYTES],
    signature: &[u8; HYBRID_SLH_DSA_SIGNATURE_BYTES],
) -> bool {
    #[cfg(test)]
    SLH_DSA_VERIFICATIONS.with(|n| n.set(n.get() + 1));
    let (Ok(key), Ok(signature)) = (
        SlhVerifyingKey::<Sha2_128s>::try_from(key.as_slice()),
        SlhSignature::<Sha2_128s>::try_from(signature.as_slice()),
    ) else {
        return false;
    };
    key.try_verify_with_context(msg, context, &signature).is_ok()
}

/// **Whether the SLH-DSA half of `signature` over `msg` was made by the SLH-DSA half of `public_key`.** ⛔ The Ed25519 half is NOT judged, so this accepts
/// nothing: it only answers whose an SLH-DSA half is. For the signing tool's one-secret-in-both-roles refusal (Story 23.5) and nothing else; no block,
/// lane or checkpoint is judged through it.
pub(crate) fn slh_dsa_half_made_by(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> bool {
    verify_hybrid(public_key, msg, signature, |_, _, _| true, slh_dsa_half)
}

/// FIPS 205 key generation from `SK.seed ‖ SK.prf ‖ PK.seed`, 16 bytes each (`slh_keygen_internal`, Algorithm 18).
///
/// ⚠️ `slh-dsa` marks this function `#[doc(hidden)]`, "published for KAT validation purposes but not intended for
/// general use". The signer and `hybrid_public_of` depend on it; the tool that makes a real key (Story 23.6) judges
/// that first.
fn slh_signing_key(slh_seed_material: &[u8; 48]) -> SlhSigningKey<Sha2_128s> {
    SlhSigningKey::<Sha2_128s>::slh_keygen_internal(
        &slh_seed_material[..16],
        &slh_seed_material[16..32],
        &slh_seed_material[32..],
    )
}

/// The hybrid public key, `ed25519_pk ‖ slh_pk`, of an Ed25519 seed and FIPS 205 key generation's 48 bytes. For tests
/// and tools.
pub fn hybrid_public_of(ed_seed: &[u8; 32], slh_seed_material: &[u8; 48]) -> HybridPublicKey {
    let slh = slh_signing_key(slh_seed_material);
    let slh_public: &SlhVerifyingKey<Sha2_128s> = slh.as_ref();
    let mut out = [0u8; HYBRID_KEY_BYTES];
    out[..HYBRID_ED25519_KEY_BYTES].copy_from_slice(&SigningKey::from_bytes(ed_seed).verifying_key().to_bytes());
    out[HYBRID_ED25519_KEY_BYTES..].copy_from_slice(&slh_public.to_bytes());
    out
}

/// The hybrid signature over `msg`, **hedged** (fresh random `addrnd`, §1.5 "Signing"). ⛔ **The chain never signs; a
/// wallet, a signing tool or a test does, and ONLY over a digest the verifier computes**, the rule of `ed25519_sign`.
/// The 32-byte type is that digest's.
///
/// ⚠️ `slh-dsa` is built without its `zeroize` feature, so the SLH-DSA secret is not wiped from memory: a signing tool
/// that holds a real key turns it on first (DW-1570, Story 23.6).
pub fn hybrid_sign(
    ed_seed: &[u8; 32],
    slh_seed_material: &[u8; 48],
    msg: &[u8; HYBRID_MESSAGE_BYTES],
) -> [u8; HYBRID_SIGNATURE_BYTES] {
    let addrnd: [u8; ADDRND_BYTES] = rand::random();
    sign_with(ed_seed, slh_seed_material, msg, Some(&addrnd))
}

/// The **deterministic** variant (no `addrnd`), for the published known answers of `mechanisms.md` §11 only.
#[cfg(test)]
fn hybrid_sign_deterministic(
    ed_seed: &[u8; 32],
    slh_seed_material: &[u8; 48],
    msg: &[u8; HYBRID_MESSAGE_BYTES],
) -> [u8; HYBRID_SIGNATURE_BYTES] {
    sign_with(ed_seed, slh_seed_material, msg, None)
}

fn sign_with(
    ed_seed: &[u8; 32],
    slh_seed_material: &[u8; 48],
    msg: &[u8; HYBRID_MESSAGE_BYTES],
    addrnd: Option<&[u8]>,
) -> [u8; HYBRID_SIGNATURE_BYTES] {
    let slh = slh_signing_key(slh_seed_material)
        .try_sign_with_context(msg, HYBRID_CONTEXT, addrnd)
        .expect("the context is 16 bytes, at most 255");
    let mut out = [0u8; HYBRID_SIGNATURE_BYTES];
    out[..HYBRID_ED25519_SIGNATURE_BYTES].copy_from_slice(&SigningKey::from_bytes(ed_seed).sign(msg).to_bytes());
    out[HYBRID_ED25519_SIGNATURE_BYTES..].copy_from_slice(&slh.to_bytes());
    out
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 23.3 (DW-1577): **a bounded memory of hybrid signatures that PASSED**, the sibling of the proof memory (`validation::payment::proof_memory`).
// After each block the item lane re-judges up to `LANE_MAX_ITEMS` items, and a block's own apply judges the items the lane already checked; without a memory
// every one of those is an SLH-DSA verify again (about 1 s of a core for a full lane without SHA instructions). The memory answers one question: "did this
// exact (key, digest, signature) verify?" Process memory only: never persisted, never sent, empty at every start. ⛔ It decides nothing a verifier would decide
// differently: a hit skips ONLY the signature check (the state checks around it run as before), a failed check is never inserted, and an evicted entry costs one
// re-check. ⚠️ A node-local optimisation: nodes may differ freely in its size, since a hit only skips work.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// The domain of a memory key (the node's byte-string convention, like `agc-verified-proof-v1`); registered in `circuits/plonk/REGISTRY.md` §2's node-side list.
/// Namespace: process memory, Blake2b-256, never stored or sent.
pub const SIGNATURE_MEMORY_DOMAIN: &[u8] = b"agc-verified-signature-v1";
/// The most passes the memory holds, least recently used out. Chosen by relation (a compile-time assertion in `item_lane.rs`: at least four lanes' worth of
/// `LANE_MAX_ITEMS`): every item a FULL lane can hold stays remembered, with room for the items of the blocks between two re-judgements. Each entry is one 32-byte key plus a tick, held twice (about 100 B with the tables'
/// overhead): 4,096 entries are about 400 KB however long peers feed it.
pub const SIGNATURE_MEMORY_ENTRIES: usize = 4_096;

struct SignatureTable {
    tick: u64,
    by_key: std::collections::HashMap<[u8; 32], u64>,
    by_tick: std::collections::BTreeMap<u64, [u8; 32]>,
}

/// What the memory has done since the process began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SignatureMemoryStats {
    /// Hybrid verifications actually run (a hit runs none; a refused one counts).
    pub verified: u64,
    pub hits: u64,
}

#[cfg(not(test))]
static SIGNATURE_MEMORY: std::sync::Mutex<Option<SignatureTable>> = std::sync::Mutex::new(None);
// ⚠️ **Test seam (after review of Story 23.3):** in a test build the memory is per THREAD, so a test that counts verifications is not disturbed by another test (or by
// the shard it runs in) that verified the same bytes (a test key's signature is memoised, so two tests can offer identical bytes); `reset_signature_memory` empties it.
// The shipped build has the process-wide `Mutex` above, unchanged.
#[cfg(test)]
thread_local! {
    static SIGNATURE_MEMORY: std::cell::RefCell<Option<SignatureTable>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` on the memory. `None` if the lock is poisoned (a miss: the caller checks the signature in full).
fn with_memory<R>(f: impl FnOnce(&mut SignatureTable) -> R) -> Option<R> {
    let init = |slot: &mut Option<SignatureTable>| -> R {
        f(slot.get_or_insert_with(|| SignatureTable { tick: 0, by_key: Default::default(), by_tick: Default::default() }))
    };
    #[cfg(not(test))]
    {
        SIGNATURE_MEMORY.lock().ok().map(|mut guard| init(&mut *guard))
    }
    #[cfg(test)]
    {
        Some(SIGNATURE_MEMORY.with(|cell| init(&mut cell.borrow_mut())))
    }
}

/// Puts `key` in as the most recent pass and evicts the least recently used while over [`SIGNATURE_MEMORY_ENTRIES`].
fn remember(table: &mut SignatureTable, key: [u8; 32]) {
    table.tick += 1;
    let tick = table.tick;
    if let Some(old) = table.by_key.insert(key, tick) {
        table.by_tick.remove(&old);
    }
    table.by_tick.insert(tick, key);
    while table.by_key.len() > SIGNATURE_MEMORY_ENTRIES {
        let Some((&oldest, &victim)) = table.by_tick.iter().next() else { break };
        table.by_tick.remove(&oldest);
        table.by_key.remove(&victim);
    }
}

/// **Test seam:** empties this thread's memory.
#[cfg(test)]
pub(crate) fn reset_signature_memory() {
    SIGNATURE_MEMORY.with(|cell| *cell.borrow_mut() = None);
}
static SIGNATURE_VERIFIED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static SIGNATURE_HITS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The key of one check: everything the verifier READS, injectively: the domain, the public key (fixed 64 bytes), then the message and the signature, each with a
/// 4-byte big-endian length. Never an item id.
fn signature_memory_key(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> [u8; 32] {
    use blake2::Blake2b;
    use digest::consts::U32;
    let mut h = Blake2b::<U32>::new();
    h.update(SIGNATURE_MEMORY_DOMAIN);
    h.update(public_key);
    h.update((msg.len() as u32).to_be_bytes());
    h.update(msg);
    h.update((signature.len() as u32).to_be_bytes());
    h.update(signature);
    h.finalize().into()
}

/// **Story 23.4 (DW-1572): the Ed25519 half of one hybrid signature alone**, for a caller that judges SEVERAL signatures and must refuse on
/// any bad Ed25519 half before it computes any SLH-DSA half. The very check `HybridStrict` makes first. ⛔ **It accepts nothing:** a `true`
/// here is not a verification, and the caller MUST still call [`verify_remembered`] (or `HybridStrict`) on every signature.
pub(crate) fn ed25519_half_verifies(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> bool {
    let (Ok(msg), Some(signature)) =
        (<&[u8; HYBRID_MESSAGE_BYTES]>::try_from(msg), signature.get(..HYBRID_ED25519_SIGNATURE_BYTES))
    else {
        return false;
    };
    let (ed, _) = phase1_math::key_halves(public_key);
    <&[u8; HYBRID_ED25519_SIGNATURE_BYTES]>::try_from(signature).is_ok_and(|signature| ed25519_half(ed, msg, signature))
}

/// **Story 23.4: did this exact `(public_key, msg, signature)` already pass in full here?** A read of the memory that changes neither its
/// order nor its counters. A poisoned lock is a miss.
pub(crate) fn is_remembered(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> bool {
    let key = signature_memory_key(public_key, msg, signature);
    with_memory(|table| table.by_key.contains_key(&key)) == Some(true)
}

/// [`HybridStrict::verify`], skipping the check when this exact `(public_key, msg, signature)` already PASSED in this process. A refusal is never remembered. A
/// poisoned lock is a miss: the check runs.
pub fn verify_remembered(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> bool {
    use std::sync::atomic::Ordering;
    let key = signature_memory_key(public_key, msg, signature);
    let hit = with_memory(|table| {
        let Some(old) = table.by_key.get(&key).copied() else { return false };
        table.by_tick.remove(&old);
        table.tick += 1;
        let tick = table.tick;
        table.by_tick.insert(tick, key);
        table.by_key.insert(key, tick);
        true
    });
    if hit == Some(true) {
        SIGNATURE_HITS.fetch_add(1, Ordering::Relaxed);
        return true;
    }
    SIGNATURE_VERIFIED.fetch_add(1, Ordering::Relaxed);
    let passed = HybridStrict::verify(public_key, msg, signature);
    if passed {
        with_memory(|table| remember(table, key));
    }
    passed
}

/// The memory's counters (process-wide). For tests and the node's own measurements.
pub fn signature_memory_stats() -> SignatureMemoryStats {
    use std::sync::atomic::Ordering;
    SignatureMemoryStats { verified: SIGNATURE_VERIFIED.load(Ordering::Relaxed), hits: SIGNATURE_HITS.load(Ordering::Relaxed) }
}

/// The entries held now (0 if the lock is poisoned).
pub fn signature_memory_len() -> usize {
    with_memory(|table| table.by_key.len()).unwrap_or(0)
}

/// **Story 23.3 (D-844): a city's signing secrets, the Ed25519 seed and FIPS 205 key generation's 48 bytes (`SK.seed ‖ SK.prf ‖ PK.seed`).**
/// ⛔ **Secrets: the chain never holds one.** A signing tool, a wallet or a test does, and signs ONLY a digest the verifier computes
/// (`SignedAward::sign`, `SignedCancel::sign`). Today's forms are the LocalNet city seeds (published, worthless: [`localnet_city_secret`]) and test
/// keys; the sealed key file of a real signer is Story 23.6's.
#[derive(Clone, PartialEq, Eq)]
pub struct HybridSecret {
    pub ed_seed: [u8; 32],
    pub slh_seed_material: [u8; 48],
}

impl std::fmt::Debug for HybridSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HybridSecret(..)")
    }
}

impl HybridSecret {
    /// The hybrid public key of these secrets, `ed25519_pk ‖ slh_pk`. One SLH-DSA key generation (about 80 ms).
    pub fn public(&self) -> HybridPublicKey {
        #[cfg(test)]
        {
            // One SLH-DSA key generation is about 80 ms and the suite asks for the same key thousands of times: remembered, in this crate's own tests only.
            static CACHE: std::sync::Mutex<Option<std::collections::HashMap<Vec<u8>, HybridPublicKey>>> = std::sync::Mutex::new(None);
            let key = [self.ed_seed.as_slice(), self.slh_seed_material.as_slice()].concat();
            if let Some(hit) = CACHE.lock().expect("no panic holds this lock").get_or_insert_with(Default::default).get(&key) {
                return *hit;
            }
            let public = hybrid_public_of(&self.ed_seed, &self.slh_seed_material);
            CACHE.lock().expect("no panic holds this lock").get_or_insert_with(Default::default).insert(key, public);
            public
        }
        #[cfg(not(test))]
        hybrid_public_of(&self.ed_seed, &self.slh_seed_material)
    }

    /// The hybrid signature over a 32-byte digest, hedged. (In this crate's own tests a signature over a digest already signed by the same secrets
    /// is remembered, since a signature costs about a second and the suite signs the same item many times; `hybrid_sign` itself never is.)
    pub fn sign(&self, digest: &[u8; HYBRID_MESSAGE_BYTES]) -> [u8; HYBRID_SIGNATURE_BYTES] {
        #[cfg(test)]
        {
            static CACHE: std::sync::Mutex<Option<std::collections::HashMap<Vec<u8>, [u8; HYBRID_SIGNATURE_BYTES]>>> =
                std::sync::Mutex::new(None);
            let key = [self.ed_seed.as_slice(), self.slh_seed_material.as_slice(), digest.as_slice()].concat();
            if let Some(hit) = CACHE.lock().expect("no panic holds this lock").get_or_insert_with(Default::default).get(&key) {
                return *hit;
            }
            let signature = hybrid_sign(&self.ed_seed, &self.slh_seed_material, digest);
            CACHE.lock().expect("no panic holds this lock").get_or_insert_with(Default::default).insert(key, signature);
            signature
        }
        #[cfg(not(test))]
        hybrid_sign(&self.ed_seed, &self.slh_seed_material, digest)
    }
}

/// **The published LocalNet secrets of city `city`** (`Resources/build_localnet_city_keys.py`): the Ed25519 seed is
/// `sha256("AGC/v1/localnet-city-key" ‖ city as u32 LE)` (Story 9.3), the SLH-DSA seed material the first 48 bytes of
/// `sha512("AGC/v1/localnet-city-slh" ‖ city as u32 LE)` (Story 23.3). Anyone can sign as a LocalNet city; no other network uses them.
pub fn localnet_city_secret(city: u32) -> HybridSecret {
    let ed_seed: [u8; 32] = Sha256::new().chain_update(b"AGC/v1/localnet-city-key").chain_update(city.to_le_bytes()).finalize().into();
    let mut slh_seed_material = [0u8; 48];
    slh_seed_material
        .copy_from_slice(&Sha512::new().chain_update(b"AGC/v1/localnet-city-slh").chain_update(city.to_le_bytes()).finalize()[..48]);
    HybridSecret { ed_seed, slh_seed_material }
}

#[cfg(test)]
mod tests;

/// **Story 23.3: the throwaway hybrid keys of this crate's tests**, shaped like the `ed25519_dalek::SigningKey` the tests used before the city keys became hybrid
/// (`from_bytes`, `verifying_key().to_bytes()`, `sign(..).to_bytes()`), so a test changes its type and not its logic. ⛔ Tests only (`cfg(test)`): a published
/// seed derivation, no chain holds one.
#[cfg(test)]
pub(crate) mod test_keys {
    use super::{HybridSecret, HybridPublicKey, HYBRID_SIGNATURE_BYTES};
    use sha2::{Digest, Sha512};

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct TestKey(pub HybridSecret);
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct TestPublic(pub HybridPublicKey);
    pub(crate) struct TestSignature(pub [u8; HYBRID_SIGNATURE_BYTES]);

    impl TestKey {
        /// From a 32-byte seed: the Ed25519 seed is the seed, the SLH-DSA material the first 48 bytes of `sha512("AGC/v1/test-slh" || seed)`.
        pub(crate) fn from_bytes(seed: &[u8; 32]) -> Self {
            let mut slh_seed_material = [0u8; 48];
            slh_seed_material.copy_from_slice(&Sha512::new().chain_update(b"AGC/v1/test-slh").chain_update(seed).finalize()[..48]);
            TestKey(HybridSecret { ed_seed: *seed, slh_seed_material })
        }

        pub(crate) fn random() -> Self {
            Self::from_bytes(&rand::random::<[u8; 32]>())
        }

        pub(crate) fn verifying_key(&self) -> TestPublic {
            TestPublic(self.0.public())
        }

        pub(crate) fn sign(&self, digest: &[u8]) -> TestSignature {
            let digest: &[u8; 32] = digest.try_into().expect("a test signs a 32-byte digest");
            TestSignature(self.0.sign(digest))
        }
    }

    impl TestPublic {
        pub(crate) fn to_bytes(&self) -> HybridPublicKey {
            self.0
        }
    }

    impl TestSignature {
        pub(crate) fn to_bytes(&self) -> [u8; HYBRID_SIGNATURE_BYTES] {
            self.0
        }
    }
}
