// Copyright 2026. The AggoraCoin Project
//
// Story 18.19 (D-828): **the sealed key store**, the one form of a signing key the offline tools read on MainNet and TestNet, and how a secret reaches
// them. `docs/authority-keys.md` §1a has the procedure. This file is the format; its readers are `checkpoint_tool::read_key_file` (version 1, one
// Ed25519 seed: a first sync's `k1`) and `authority_sign`'s hybrid reader (version 2, every authority key: Story 23.6, D-844).
//
// **The file** (every integer big-endian). The 49-byte header is the same in both versions:
//
//   offset  bytes  field
//        0      8  magic `AGCKSTOR`
//        8      1  format version (1 or 2)
//        9      4  argon2id memory, KiB
//       13      4  argon2id passes
//       17      4  argon2id lanes
//       21     16  salt (from the operating system)
//       37     12  nonce (from the operating system)
//       49      n  ChaCha20-Poly1305 of the plaintext below, and its 16 B tag
//
//   version 1 (129 B in all): `Ed25519 seed 32 ‖ Ed25519 public key 32`.
//   version 2 (210 B in all): `Ed25519 seed 32 ‖ SLH-DSA seed material 48 (SK.seed 16, SK.prf 16, PK.seed 16) ‖ hybrid public key 64 ‖ role 1`.
//   version 3 (107 B in all, Story 6.7a, D-921): a CITY-KEY SEED, never a key: `master seed 32 ‖ network 1 ‖ first city u32 ‖ city count u32 ‖ kind 1`
//   (the integers big-endian like the header's). The master derives the 28,414 city keys of ONE network (`city_ceremony::derive_city_material`); the
//   network byte (1 TestNet, 2 MainNet), the range of cities and the kind (1 a real seed, 2 a REHEARSAL seed) are sealed with it, so a store made for
//   one network or one shard cannot be used for another and a rehearsal seed is known for what it is wherever it is opened. It signs nothing.
//
// Opening RE-DERIVES the public key from the sealed secrets (version 2: BOTH halves) and refuses a store whose stored public key differs.
//
// **The role** (Story 23.6a) is sealed, so it is authenticated with the secrets: `0` unnamed, `1` foundation, `2` founder, `3` city ([`KeyRole`]); any
// other byte is refused. It says what the key was made for. No signing command refuses a store for its role: the network's key set judges a key.
//
// The 49-byte header is the AEAD's associated data, so an edit to any byte of the file is refused. The AEAD key is argon2id(passphrase, salt). Each
// store has its own fresh salt, so each AEAD key encrypts exactly one message and the random nonce can never repeat under it.
//
// **The parameter floor.** A store whose parameters are weaker than `MIN_MEMORY_KIB`, `MIN_PASSES` and `MIN_LANES` is refused even with the right
// passphrase: an attacker who can rewrite a store cannot use that to make the next passphrase guess cheap, and a store made by another tool with
// token parameters never signs. The floor is 64 MiB and 3 passes, the memory and passes of RFC 9106 §4's second recommended option (the one for
// memory-constrained machines). A new store is sealed above it (`SEAL_MEMORY_KIB`). The ceilings stop an edited header asking for all of memory.
//
// ⛔ A passphrase comes from a terminal prompt (no echo) or from a descriptor: never an argument, never an environment variable. The tool never writes it.
// A descriptor that IS a regular file or a directory is refused, and so is one that is a terminal (what is typed there would be echoed). ⚠️ The first
// refusal is a guard against ACCIDENTS (`3< secret.txt`), not a guarantee that no clear file is read: a pipe fed from a file (`3< <(cat secret.txt)`)
// passes, and the tool cannot know what feeds a pipe. The seed, the passphrase,
// the derived key and argon2's memory are held in `Zeroizing` buffers. ⚠️ What this does not cover: swap, a core dump, a debugger, `rpassword`'s own
// line buffer and any copy a library makes on its stack. Sign on a machine with no swap and core dumps off.
// `[CANDIDATE]`; unaudited; nothing clears I-9.
use std::{
    fs::File,
    io::{IsTerminal, Read, Write},
    path::Path,
};

use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    ChaCha20Poly1305,
    Key,
    Nonce,
};
use phase1_math::{key_halves, CityPublicKey, CITY_COUNT};
use tari_common::configuration::Network;
use zeroize::Zeroizing;

use crate::{
    authority_sign::{ed25519_public_of, usable_city_key, CityKeyMaterial},
    checkpoint_tool::KeyMaterial,
};

/// The first bytes of a sealed store.
pub const MAGIC: &[u8; 8] = b"AGCKSTOR";
/// The format of ONE Ed25519 seed (a first sync's `k1`). It signs no authority item.
pub const FORMAT_VERSION: u8 = 1;
/// The format of a HYBRID authority key, both secrets (Story 23.6, D-844).
pub const HYBRID_FORMAT_VERSION: u8 = 2;
/// The format of a CITY-KEY SEED with its network, range and kind (Story 6.7a, D-921). It signs nothing.
pub const SEED_FORMAT_VERSION: u8 = 3;

/// The floor on argon2id's memory (KiB): 64 MiB (see the file header for the reason).
pub const MIN_MEMORY_KIB: u32 = 64 * 1024;
/// The floor on argon2id's passes.
pub const MIN_PASSES: u32 = 3;
/// The floor on argon2id's lanes (argon2's own minimum).
pub const MIN_LANES: u32 = 1;
/// The ceiling on the memory an edited header can ask for (1 GiB).
pub const MAX_MEMORY_KIB: u32 = 1024 * 1024;
/// The ceiling on passes.
pub const MAX_PASSES: u32 = 16;
/// The ceiling on lanes.
pub const MAX_LANES: u32 = 16;
/// What a new store is sealed with: 256 MiB.
pub const SEAL_MEMORY_KIB: u32 = 256 * 1024;
const _: () = assert!(SEAL_MEMORY_KIB >= MIN_MEMORY_KIB && SEAL_MEMORY_KIB <= MAX_MEMORY_KIB);

/// The fewest bytes a passphrase that SEALS a store may have. (Opening judges nothing: the store's own tag does.)
pub const MIN_PASSPHRASE_BYTES: usize = 12;
/// The most bytes a secret line may have: the buffer is this large from the start, so it never moves and leaves a copy behind.
const MAX_SECRET_LINE: usize = 1024;

const SALT_BYTES: usize = 16;
const NONCE_BYTES: usize = 12;
const HEADER_BYTES: usize = 8 + 1 + 4 + 4 + 4 + SALT_BYTES + NONCE_BYTES;
const TAG_BYTES: usize = 16;
/// Version 1's plaintext: the seed and its public key.
const PLAIN_BYTES: usize = 32 + 32;
/// Version 2's plaintext: the Ed25519 seed, the SLH-DSA seed material, the hybrid public key and the role byte.
const HYBRID_PLAIN_BYTES: usize = 32 + 48 + 64 + 1;
/// A version-1 store's exact length.
pub const STORE_BYTES: usize = HEADER_BYTES + PLAIN_BYTES + TAG_BYTES;
/// A version-2 store's exact length.
pub const HYBRID_STORE_BYTES: usize = HEADER_BYTES + HYBRID_PLAIN_BYTES + TAG_BYTES;
/// Version 3's plaintext: the master seed, the network byte, the first city, the count of cities and the kind byte.
const SEED_PLAIN_BYTES: usize = 32 + 1 + 4 + 4 + 1;
/// A version-3 store's exact length.
pub const SEED_STORE_BYTES: usize = HEADER_BYTES + SEED_PLAIN_BYTES + TAG_BYTES;
const _: () = assert!(STORE_BYTES == 129 && HYBRID_STORE_BYTES == 210 && SEED_STORE_BYTES == 107);

/// The network byte a seed store records for TestNet.
pub const SEED_NETWORK_TESTNET: u8 = 1;
/// The network byte a seed store records for MainNet.
pub const SEED_NETWORK_MAINNET: u8 = 2;

/// **What a seed was made for** (Story 6.7a, D-921 (b)): sealed in its version-3 store as one byte, and written into every part file made from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedKind {
    /// A seed whose keys will be real: a ceremony's.
    Real,
    /// A REHEARSAL seed (`city-seed-make --rehearsal`): nothing made from it may land in `Resources/` or `Public_keys/`, and every file made from it
    /// has a `.rehearsal` name.
    Rehearsal,
}

impl SeedKind {
    pub fn byte(self) -> u8 {
        match self {
            SeedKind::Real => 1,
            SeedKind::Rehearsal => 2,
        }
    }

    pub fn from_byte(byte: u8) -> Result<Self, String> {
        match byte {
            1 => Ok(SeedKind::Real),
            2 => Ok(SeedKind::Rehearsal),
            other => Err(format!("the seed store has an unknown kind byte {other} (1 a real seed, 2 a rehearsal seed): refused")),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            SeedKind::Real => "real",
            SeedKind::Rehearsal => "rehearsal",
        }
    }
}

/// The byte a seed store records for `network`: TestNet 1, MainNet 2; any other network has no city-key seed (LocalNet's keys are published and have
/// their own derivation).
pub fn seed_network_byte(network: Network) -> Result<u8, String> {
    match network {
        Network::TestNet => Ok(SEED_NETWORK_TESTNET),
        Network::MainNet => Ok(SEED_NETWORK_MAINNET),
        other => Err(format!("{other:?} has no city-key seed: its city keys are not derived from one (LocalNet's are published, `localnet_city_secret`)")),
    }
}

/// The network of a seed store's network byte.
pub(crate) fn seed_network_of(byte: u8) -> Result<Network, String> {
    match byte {
        SEED_NETWORK_TESTNET => Ok(Network::TestNet),
        SEED_NETWORK_MAINNET => Ok(Network::MainNet),
        other => Err(format!("the seed store records an unknown network byte {other} (1 TestNet, 2 MainNet): refused")),
    }
}

/// **A city-key seed, opened** (version 3): the master, the one network it derives for, the range of cities it covers and its kind. `Debug` redacts the master.
pub struct SeedStore {
    pub seed: Zeroizing<[u8; 32]>,
    pub network: Network,
    /// The first city of the range.
    pub first: u32,
    /// How many cities the range holds (at least 1).
    pub count: u32,
    pub kind: SeedKind,
}

impl std::fmt::Debug for SeedStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SeedStore(<redacted>, {:?}, cities {}..{}, {})", self.network, self.first, u64::from(self.first) + u64::from(self.count), self.kind.word())
    }
}

/// A range of cities is judged: at least one city, and inside the roster (`0..CITY_COUNT`).
pub fn check_city_range(first: u32, count: u32) -> Result<(), String> {
    let roster = CITY_COUNT as u64;
    if count == 0 {
        return Err("the range of cities is empty: --count is at least 1".to_string());
    }
    if u64::from(first) + u64::from(count) > roster {
        return Err(format!(
            "the range of cities {first}..{} is not inside the roster 0..{roster}",
            u64::from(first) + u64::from(count)
        ));
    }
    Ok(())
}

/// **What a hybrid key was made for** (Story 23.6a): sealed in its version-2 store as one byte and written in its public file as one word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRole {
    /// A LocalNet throwaway made with no `--role`, or a LocalNet clear key file. Never made for MainNet or TestNet.
    Unnamed,
    Foundation,
    Founder,
    City,
}

impl KeyRole {
    /// Every role, each at the index of its byte.
    pub const ALL: [KeyRole; 4] = [KeyRole::Unnamed, KeyRole::Foundation, KeyRole::Founder, KeyRole::City];

    /// The role's word in a public file and in `--role`.
    pub fn word(self) -> &'static str {
        match self {
            KeyRole::Unnamed => "unnamed",
            KeyRole::Foundation => "foundation",
            KeyRole::Founder => "founder",
            KeyRole::City => "city",
        }
    }

    /// The role of exactly that word.
    pub fn parse(word: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|role| role.word() == word)
            .ok_or_else(|| "not a role: the roles are unnamed, foundation, founder and city".to_string())
    }

    fn byte(self) -> u8 {
        match self {
            KeyRole::Unnamed => 0,
            KeyRole::Foundation => 1,
            KeyRole::Founder => 2,
            KeyRole::City => 3,
        }
    }
}

/// argon2id's cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfCost {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
}

/// What [`seal`] uses.
pub const SEAL_COST: KdfCost = KdfCost { memory_kib: SEAL_MEMORY_KIB, passes: MIN_PASSES, lanes: MIN_LANES };

/// Whether these bytes say they are a sealed store (the magic alone: [`open`] judges the rest).
pub fn is_store(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

fn check_cost(cost: KdfCost) -> Result<(), String> {
    let KdfCost { memory_kib, passes, lanes } = cost;
    if memory_kib < MIN_MEMORY_KIB || passes < MIN_PASSES || lanes < MIN_LANES {
        return Err(format!(
            "the key store's argon2id parameters (memory {memory_kib} KiB, {passes} passes, {lanes} lanes) are weaker than the floor ({MIN_MEMORY_KIB} KiB, {MIN_PASSES} passes, {MIN_LANES} lane): refused"
        ));
    }
    if memory_kib > MAX_MEMORY_KIB || passes > MAX_PASSES || lanes > MAX_LANES {
        return Err(format!(
            "the key store's argon2id parameters (memory {memory_kib} KiB, {passes} passes, {lanes} lanes) are over the ceiling ({MAX_MEMORY_KIB} KiB, {MAX_PASSES} passes, {MAX_LANES} lanes): refused"
        ));
    }
    Ok(())
}

fn derive(passphrase: &[u8], salt: &[u8], cost: KdfCost) -> Result<Zeroizing<[u8; 32]>, String> {
    let params = Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(32)).map_err(|e| format!("argon2id: {e}"))?;
    // Our own memory, so that it is wiped: `hash_password_into` frees its blocks as they are.
    let mut blocks = Zeroizing::new(vec![Block::default(); params.block_count()]);
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(passphrase, salt, key.as_mut_slice(), blocks.as_mut_slice())
        .map_err(|e| format!("argon2id: {e}"))?;
    Ok(key)
}

/// The version byte of bytes that say they are a store. `None`: not a store, or cut before the byte.
pub fn version_of(bytes: &[u8]) -> Option<u8> {
    if is_store(bytes) {
        bytes.get(MAGIC.len()).copied()
    } else {
        None
    }
}

/// A new store of `version` holding `plain`: a fresh salt and nonce from the operating system, the header as the associated data. NO judgement of the cost.
fn seal_plain(version: u8, plain: &[u8], passphrase: &[u8], cost: KdfCost) -> Result<Vec<u8>, String> {
    let mut salt = [0u8; SALT_BYTES];
    let mut nonce = [0u8; NONCE_BYTES];
    for buffer in [salt.as_mut_slice(), nonce.as_mut_slice()] {
        getrandom::fill(buffer).map_err(|e| format!("the operating system gave no randomness: {e}"))?;
    }
    let mut out = Vec::with_capacity(HEADER_BYTES + plain.len() + TAG_BYTES);
    out.extend_from_slice(MAGIC);
    out.push(version);
    for v in [cost.memory_kib, cost.passes, cost.lanes] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    let aead_key = derive(passphrase, &salt, cost)?;
    let sealed = ChaCha20Poly1305::new(Key::from_slice(aead_key.as_slice()))
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad: &out })
        .map_err(|_| "sealing failed".to_string())?;
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// The store of `key` under `passphrase`, with the cost given and NO judgement of it: [`seal`] is the judged entry; a test builds a weak store here.
fn seal_with(key: &KeyMaterial, passphrase: &[u8], cost: KdfCost) -> Result<Vec<u8>, String> {
    let public = ed25519_public_of(&key.seed);
    if key.claimed_public.is_some_and(|claimed| claimed != public) {
        return Err("the key file's public half does not match its seed".to_string());
    }
    let mut plain = Zeroizing::new([0u8; PLAIN_BYTES]);
    plain[..32].copy_from_slice(key.seed.as_slice());
    plain[32..].copy_from_slice(&public);
    seal_plain(FORMAT_VERSION, plain.as_slice(), passphrase, cost)
}

fn check_new_passphrase(passphrase: &[u8]) -> Result<(), String> {
    if passphrase.len() < MIN_PASSPHRASE_BYTES {
        return Err(format!("a new store's passphrase has at least {MIN_PASSPHRASE_BYTES} bytes"));
    }
    Ok(())
}

/// **Seals `key` under `passphrase`** at [`SEAL_COST`] (version 1).
pub fn seal(key: &KeyMaterial, passphrase: &[u8]) -> Result<Vec<u8>, String> {
    check_new_passphrase(passphrase)?;
    seal_with(key, passphrase, SEAL_COST)
}

/// A version-2 store that CLAIMS `public` for `key` with the role byte `role`, at `cost`, with no judgement of any of them: [`seal_hybrid`] is the
/// judged entry; a test builds a store that lies about a half, or carries no known role, here.
fn seal_hybrid_with(key: &CityKeyMaterial, public: &CityPublicKey, role: u8, passphrase: &[u8], cost: KdfCost) -> Result<Vec<u8>, String> {
    let mut plain = Zeroizing::new([0u8; HYBRID_PLAIN_BYTES]);
    plain[..32].copy_from_slice(key.ed_seed.as_slice());
    plain[32..80].copy_from_slice(key.slh_material.as_slice());
    plain[80..144].copy_from_slice(public);
    plain[144] = role;
    seal_plain(HYBRID_FORMAT_VERSION, plain.as_slice(), passphrase, cost)
}

/// **Seals a hybrid key and its role under `passphrase`** at [`SEAL_COST`] (version 2), and gives the public key it sealed beside it. A public key
/// the node would not admit is never sealed.
pub fn seal_hybrid(key: &CityKeyMaterial, role: KeyRole, passphrase: &[u8]) -> Result<(Vec<u8>, CityPublicKey), String> {
    check_new_passphrase(passphrase)?;
    let public = key.public();
    usable_city_key(&public).map_err(|why| format!("the key is not a usable hybrid key: {why}"))?;
    Ok((seal_hybrid_with(key, &public, role.byte(), passphrase, SEAL_COST)?, public))
}

/// The cost a store's header asks for, judged: the exact length of its version first, then the floor and the ceiling. No argon2 work.
fn header_cost(bytes: &[u8], length: usize) -> Result<KdfCost, String> {
    if bytes.len() != length {
        return Err(format!("the key store was edited or truncated: {} bytes, a store of its version has {length}", bytes.len()));
    }
    let be = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let cost = KdfCost { memory_kib: be(9), passes: be(13), lanes: be(17) };
    check_cost(cost)?;
    Ok(cost)
}

/// **What can be judged of a store without its passphrase**: the magic, the version, that version's exact length and the argon2id cost. Gives the version.
pub fn judge_header(bytes: &[u8]) -> Result<u8, String> {
    if !is_store(bytes) {
        return Err("not a sealed key store".to_string());
    }
    let (version, length) = match version_of(bytes) {
        Some(FORMAT_VERSION) => (FORMAT_VERSION, STORE_BYTES),
        Some(HYBRID_FORMAT_VERSION) => (HYBRID_FORMAT_VERSION, HYBRID_STORE_BYTES),
        Some(SEED_FORMAT_VERSION) => (SEED_FORMAT_VERSION, SEED_STORE_BYTES),
        Some(version) => return Err(format!("the key store has an unknown version {version} (this build reads versions 1, 2 and 3)")),
        None => return Err("the key store was edited or truncated: it ends before its version".to_string()),
    };
    header_cost(bytes, length)?;
    Ok(version)
}

/// The plaintext of a store whose header was judged: the AEAD tag judges the passphrase and every byte at once.
fn open_plain(bytes: &[u8], passphrase: &[u8], cost: KdfCost, plain_bytes: usize) -> Result<Zeroizing<Vec<u8>>, String> {
    let salt = &bytes[21..21 + SALT_BYTES];
    let nonce = &bytes[21 + SALT_BYTES..HEADER_BYTES];
    let aead_key = derive(passphrase, salt, cost)?;
    let plain = Zeroizing::new(
        ChaCha20Poly1305::new(Key::from_slice(aead_key.as_slice()))
            .decrypt(Nonce::from_slice(nonce), Payload { msg: &bytes[HEADER_BYTES..], aad: &bytes[..HEADER_BYTES] })
            .map_err(|_| "the key store does not open: a wrong passphrase, or the store was edited".to_string())?,
    );
    if plain.len() != plain_bytes {
        return Err("the key store was edited: its sealed part is not of its version's size".to_string());
    }
    Ok(plain)
}

/// **Opens a version-1 store** (one Ed25519 seed). The length, the magic, the version and the parameters are judged before any argon2 work; then the
/// AEAD tag judges the passphrase and every byte at once; then the public key inside must be the seed's.
pub fn open(bytes: &[u8], passphrase: &[u8]) -> Result<KeyMaterial, String> {
    if !is_store(bytes) {
        return Err("not a sealed key store".to_string());
    }
    if let Some(version) = version_of(bytes).filter(|v| *v != FORMAT_VERSION) {
        if version == SEED_FORMAT_VERSION {
            return Err(format!(
                "the key store is a version-{SEED_FORMAT_VERSION} CITY-KEY SEED (Story 6.7a): it holds the master of a network's city keys and signs nothing, a first sync least of all; derive a city's key from it with `agc_sign city-derive`"
            ));
        }
        return Err(format!(
            "the key store has an unknown version {version} for a one-seed key (this reader reads version {FORMAT_VERSION}; version {HYBRID_FORMAT_VERSION} holds a hybrid authority key and signs no first sync)"
        ));
    }
    let cost = header_cost(bytes, STORE_BYTES)?;
    let plain = open_plain(bytes, passphrase, cost, PLAIN_BYTES)?;
    let mut seed = Zeroizing::new([0u8; 32]);
    seed.copy_from_slice(&plain[..32]);
    let mut public = [0u8; 32];
    public.copy_from_slice(&plain[32..]);
    if ed25519_public_of(&seed) != public {
        return Err("the key store's public key is not its seed's".to_string());
    }
    Ok(KeyMaterial { seed, claimed_public: Some(public) })
}

/// **Opens a version-2 store** (a hybrid authority key), and RE-DERIVES BOTH public halves from the sealed secrets: a store whose stored public key
/// differs in either half is refused, and so is one whose role byte is no role. A version-1 store is refused by name. Gives the secrets, the public key
/// (checked) and the role.
pub fn open_hybrid(bytes: &[u8], passphrase: &[u8]) -> Result<(CityKeyMaterial, CityPublicKey, KeyRole), String> {
    match judge_header(bytes)? {
        HYBRID_FORMAT_VERSION => {},
        SEED_FORMAT_VERSION => {
            return Err(format!(
                "a version-{SEED_FORMAT_VERSION} store is a CITY-KEY SEED (Story 6.7a): it signs nothing; derive a city's key from it with `agc_sign city-derive`"
            ));
        },
        _ => {
            return Err("a version-1 store holds ONE Ed25519 seed and signs no authority item (D-844): the key must be re-made as hybrid (Story 23.6: `agc_sign keygen`)".to_string());
        },
    }
    let cost = header_cost(bytes, HYBRID_STORE_BYTES)?;
    let plain = open_plain(bytes, passphrase, cost, HYBRID_PLAIN_BYTES)?;
    let mut key = CityKeyMaterial { ed_seed: Zeroizing::new([0u8; 32]), slh_material: Zeroizing::new([0u8; 48]) };
    key.ed_seed.copy_from_slice(&plain[..32]);
    key.slh_material.copy_from_slice(&plain[32..80]);
    let mut stored = [0u8; 64];
    stored.copy_from_slice(&plain[80..144]);
    let role = KeyRole::ALL
        .get(usize::from(plain[144]))
        .copied()
        .ok_or_else(|| format!("the key store has an unknown role byte {} (0 to 3 are roles): refused", plain[144]))?;
    let derived = key.public();
    let (stored_ed, stored_slh) = key_halves(&stored);
    let (ed, slh) = key_halves(&derived);
    if stored_ed != ed {
        return Err("the key store's Ed25519 public half is not its seed's".to_string());
    }
    if stored_slh != slh {
        return Err("the key store's SLH-DSA public half is not its seed material's".to_string());
    }
    Ok((key, stored, role))
}

/// A version-3 store holding exactly `plain`, at `cost`, with no judgement of its fields: [`seal_seed`] is the judged entry; a test seals a store that
/// names a network, a kind or a range no honest tool would (its tag is good, so only the reader's own checks can refuse it).
fn seal_seed_with(plain: &[u8; SEED_PLAIN_BYTES], passphrase: &[u8], cost: KdfCost) -> Result<Vec<u8>, String> {
    seal_plain(SEED_FORMAT_VERSION, plain.as_slice(), passphrase, cost)
}

fn seed_plain(seed: &[u8; 32], network_byte: u8, first: u32, count: u32, kind_byte: u8) -> Zeroizing<[u8; SEED_PLAIN_BYTES]> {
    let mut plain = Zeroizing::new([0u8; SEED_PLAIN_BYTES]);
    plain[..32].copy_from_slice(seed);
    plain[32] = network_byte;
    plain[33..37].copy_from_slice(&first.to_be_bytes());
    plain[37..41].copy_from_slice(&count.to_be_bytes());
    plain[41] = kind_byte;
    plain
}

/// **Seals a city-key seed under `passphrase`** at [`SEAL_COST`] (version 3), recording its network, its range of cities and its kind. A network with no
/// seed (LocalNet), an empty range or one outside the roster is never sealed.
pub fn seal_seed(seed: &[u8; 32], network: Network, first: u32, count: u32, kind: SeedKind, passphrase: &[u8]) -> Result<Vec<u8>, String> {
    check_new_passphrase(passphrase)?;
    let network_byte = seed_network_byte(network)?;
    check_city_range(first, count)?;
    seal_seed_with(&seed_plain(seed, network_byte, first, count, kind.byte()), passphrase, SEAL_COST)
}

/// **Opens a version-3 store** (a city-key seed). The length, magic, version and parameters are judged before any argon2 work, then the AEAD tag judges the
/// passphrase and every byte at once, then the network byte, the kind byte and the range are each judged. A version-1 or version-2 store is refused by
/// name.
pub fn open_seed(bytes: &[u8], passphrase: &[u8]) -> Result<SeedStore, String> {
    match judge_header(bytes)? {
        SEED_FORMAT_VERSION => {},
        FORMAT_VERSION => {
            return Err("a version-1 store holds ONE Ed25519 seed (a first sync's k1), not a city-key seed: a seed store is made by `agc_sign city-seed-make`".to_string());
        },
        _ => {
            return Err("a version-2 store holds a hybrid authority KEY, not a city-key seed: a seed store is made by `agc_sign city-seed-make`".to_string());
        },
    }
    let cost = header_cost(bytes, SEED_STORE_BYTES)?;
    let plain = open_plain(bytes, passphrase, cost, SEED_PLAIN_BYTES)?;
    let mut seed = Zeroizing::new([0u8; 32]);
    seed.copy_from_slice(&plain[..32]);
    let network = seed_network_of(plain[32])?;
    let first = u32::from_be_bytes([plain[33], plain[34], plain[35], plain[36]]);
    let count = u32::from_be_bytes([plain[37], plain[38], plain[39], plain[40]]);
    check_city_range(first, count).map_err(|e| format!("the seed store's range is refused: {e}"))?;
    let kind = SeedKind::from_byte(plain[41])?;
    Ok(SeedStore { seed, network, first, count, kind })
}

/// A new version-3 store, reopened with `passphrase`: it must hold exactly `expected` (the seed, the network, the range and the kind).
pub fn write_new_verified_seed(path: &Path, store: &[u8], passphrase: &[u8], expected: &SeedStore) -> Result<(), String> {
    write_new_checked(path, store, &sync_parent_dir, |back| {
        let opened = open_seed(back, passphrase)?;
        if opened.seed != expected.seed {
            return Err("it opens to another seed".to_string());
        }
        if (opened.network, opened.first, opened.count, opened.kind) != (expected.network, expected.first, expected.count, expected.kind) {
            return Err("it opens to another network, range or kind".to_string());
        }
        Ok(())
    })
}

/// How the directory of a new file is synced: [`sync_parent_dir`], or in a test one that fails. It is given the new FILE's path.
pub(crate) type SyncParent<'a> = &'a dyn Fn(&Path) -> std::io::Result<()>;

/// The directory that holds `path`'s name: `.` for a bare file name.
fn parent_dir_of(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// **Syncs the directory that holds `path`** (DW-1697): a file's own `sync_all` keeps its bytes, not its NAME, which a power cut can still lose.
/// Unix only; elsewhere it does nothing.
pub(crate) fn sync_parent_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        File::open(parent_dir_of(path))?.sync_all()
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Fills a NEW file: its bytes, the file's own sync, then the sync of its directory.
pub(crate) fn write_synced(path: &Path, file: &mut File, bytes: &[u8], sync_parent: SyncParent<'_>) -> std::io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()?;
    sync_parent(path).map_err(|e| std::io::Error::new(e.kind(), format!("its directory does not sync: {e}")))
}

/// Writes a NEW store: never over an existing file, readable by its owner alone, and synced with its directory.
pub fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_new_syncing(path, bytes, &sync_parent_dir)
}

fn write_new_syncing(path: &Path, bytes: &[u8], sync_parent: SyncParent<'_>) -> Result<(), String> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path).map_err(|e| format!("{}: {e} (the tool never writes over an existing file here)", path.display()))?;
    fill_new(path, file, |f| write_synced(path, f, bytes, sync_parent))
}

/// Fills the file just created at `path`; if that fails, the partial file is removed.
pub(crate) fn fill_new(path: &Path, mut file: File, fill: impl FnOnce(&mut File) -> std::io::Result<()>) -> Result<(), String> {
    fill(&mut file).map_err(|e| {
        drop(file);
        match std::fs::remove_file(path) {
            Ok(()) => format!("{}: {e} (the partial file is removed)", path.display()),
            Err(also) => format!("{}: {e}; and the partial file could NOT be removed ({also}): delete it", path.display()),
        }
    })
}

/// **Writes a new store and proves it**: reads back the file just written and asks `check` of its bytes. Only then is success reported. A file that
/// fails the check is removed (this call created it).
fn write_new_checked(
    path: &Path,
    store: &[u8],
    sync_parent: SyncParent<'_>,
    check: impl FnOnce(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    write_new_syncing(path, store, sync_parent)?;
    let read_back = || -> Result<(), String> {
        let mut back = Vec::with_capacity(store.len() + 1);
        File::open(path).and_then(|f| f.take(store.len() as u64 + 1).read_to_end(&mut back)).map_err(|e| e.to_string())?;
        check(&back)
    };
    read_back().map_err(|e| {
        let removed = match std::fs::remove_file(path) {
            Ok(()) => "removed".to_string(),
            Err(also) => format!("NOT removed ({also}): delete it"),
        };
        format!("{}: the store just written does not check ({e}); nothing is sealed, and the file is {removed}", path.display())
    })
}

/// A new version-1 store, reopened with `passphrase`: its public half must be `public`.
pub fn write_new_verified(path: &Path, store: &[u8], passphrase: &[u8], public: &[u8; 32]) -> Result<(), String> {
    write_new_checked(path, store, &sync_parent_dir, |back| {
        if open(back, passphrase)?.claimed_public != Some(*public) {
            return Err("it opens to another public key".to_string());
        }
        Ok(())
    })
}

/// A new version-2 store, reopened with `passphrase`: both re-derived public halves must be `public`'s and the sealed role `role`.
pub fn write_new_verified_hybrid(
    path: &Path,
    store: &[u8],
    passphrase: &[u8],
    public: &CityPublicKey,
    role: KeyRole,
) -> Result<(), String> {
    write_new_verified_hybrid_syncing(path, store, passphrase, public, role, &sync_parent_dir)
}

/// [`write_new_verified_hybrid`] with the directory sync named, for [`crate::keygen`] and its test.
pub(crate) fn write_new_verified_hybrid_syncing(
    path: &Path,
    store: &[u8],
    passphrase: &[u8],
    public: &CityPublicKey,
    role: KeyRole,
    sync_parent: SyncParent<'_>,
) -> Result<(), String> {
    write_new_checked(path, store, sync_parent, |back| {
        let (_, opened, opened_role) = open_hybrid(back, passphrase)?;
        if opened != *public {
            return Err("it opens to another public key".to_string());
        }
        if opened_role != role {
            return Err("it opens to another role".to_string());
        }
        Ok(())
    })
}

// ---- how a secret reaches the tool ------------------------------------------------------------------------------------------------

/// A descriptor the caller passed, opened for reading. One that is a regular file or a directory is refused (a guard against accidents: a pipe may
/// still be fed from a file), and so is a terminal (its input is echoed).
fn open_descriptor(what: &str, fd: u32) -> Result<File, String> {
    let path = format!("/dev/fd/{fd}");
    let meta = std::fs::metadata(&path).map_err(|e| format!("{what} descriptor {fd}: {e}"))?;
    if meta.is_file() || meta.is_dir() {
        return Err(format!(
            "{what} descriptor {fd} is a file (or a directory): refused, so that a clear secret on disk is not passed by accident; pass a pipe, or omit the flag to be asked with no echo"
        ));
    }
    let file = File::open(&path).map_err(|e| format!("{what} descriptor {fd}: {e}"))?;
    if file.is_terminal() {
        return Err(format!(
            "{what} descriptor {fd} is a terminal: what you type there would be echoed; omit --passphrase-fd / --seed-fd to be asked with no echo"
        ));
    }
    Ok(file)
}

/// One line, byte by byte (nothing past the newline is consumed, so one pipe can carry two secrets), into a buffer that never moves.
fn read_line(what: &str, from: &mut impl Read) -> Result<Zeroizing<Vec<u8>>, String> {
    let mut line = Zeroizing::new(Vec::with_capacity(MAX_SECRET_LINE));
    let mut byte = Zeroizing::new([0u8; 1]);
    loop {
        match from.read(byte.as_mut_slice()) {
            Ok(0) => break,
            Ok(_) if byte[0] == b'\n' => break,
            Ok(_) if line.len() == MAX_SECRET_LINE => return Err(format!("{what}: a line over {MAX_SECRET_LINE} bytes")),
            Ok(_) => line.push(byte[0]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {},
            Err(e) => return Err(format!("{what}: {e}")),
        }
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    if line.is_empty() {
        return Err(format!("{what} is empty"));
    }
    Ok(line)
}

fn prompt(what: &str, text: &str) -> Result<Zeroizing<Vec<u8>>, String> {
    let typed = rpassword::prompt_password(text)
        .map_err(|e| format!("{what}: no terminal to ask on ({e}); pass a descriptor that is a pipe"))?;
    let typed = Zeroizing::new(typed.into_bytes());
    if typed.is_empty() {
        return Err(format!("{what} is empty"));
    }
    Ok(typed)
}

/// The passphrase that opens a store: from descriptor `fd`, or asked on the terminal with no echo.
pub fn passphrase(fd: Option<u32>) -> Result<Zeroizing<Vec<u8>>, String> {
    match fd {
        Some(fd) => read_line("the passphrase", &mut open_descriptor("the passphrase", fd)?),
        None => prompt("the passphrase", "key store passphrase: "),
    }
}

/// The passphrase of a NEW store: from descriptor `fd`, or typed twice on the terminal.
pub fn new_passphrase(fd: Option<u32>) -> Result<Zeroizing<Vec<u8>>, String> {
    if fd.is_some() {
        return passphrase(fd);
    }
    typed_twice(&mut |text| prompt("the passphrase", text))
}

/// A new passphrase asked twice through `ask`: both entries must be the same.
fn typed_twice(ask: &mut dyn FnMut(&str) -> Result<Zeroizing<Vec<u8>>, String>) -> Result<Zeroizing<Vec<u8>>, String> {
    let first = ask("new key store passphrase: ")?;
    let second = ask("the same passphrase again: ")?;
    if first != second {
        return Err("the two passphrases differ: nothing is sealed".to_string());
    }
    Ok(first)
}

/// The text of the seed `key-seal` seals: from descriptor `fd` (one line of 64 hex characters, or a whole unencrypted OpenSSH private key up to its
/// `-----END` line), or 64 hex characters typed on the terminal with no echo. This function opens no file by name (what feeds a pipe is not its to know).
pub fn seed_text(fd: Option<u32>) -> Result<Zeroizing<Vec<u8>>, String> {
    let Some(fd) = fd else { return prompt("the seed", "seed (64 hex characters): ") };
    let mut from = open_descriptor("the seed", fd)?;
    let first = read_line("the seed", &mut from)?;
    if !first.starts_with(b"-----BEGIN") {
        return Ok(first);
    }
    let mut text = Zeroizing::new(Vec::with_capacity(8 * MAX_SECRET_LINE));
    let mut line = first;
    loop {
        if text.len() + line.len() + 1 > 8 * MAX_SECRET_LINE {
            return Err("the seed: no -----END line within the size of a key".to_string());
        }
        text.extend_from_slice(&line);
        text.push(b'\n');
        if line.starts_with(b"-----END") {
            return Ok(text);
        }
        line = read_line("the seed", &mut from)?;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn story_18_19_a_new_passphrase_is_typed_twice_and_a_mismatch_seals_nothing() {
        let entries = |a: &'static str, b: &'static str| {
            let mut next = vec![b, a];
            super::typed_twice(&mut move |_| Ok(zeroize::Zeroizing::new(next.pop().expect("two prompts").as_bytes().to_vec())))
        };
        assert_eq!(entries("one passphrase", "one passphrase").unwrap().as_slice(), b"one passphrase");
        assert!(entries("one passphrase", "one passphrasf").unwrap_err().contains("differ"));
    }

    use tari_common::configuration::Network;

    use super::*;
    use crate::checkpoint_tool::{parse_key_file, read_key_file};

    const PASS: &[u8] = b"a throwaway passphrase for a test";

    fn key() -> KeyMaterial {
        // A throwaway seed: bytes this test chose.
        parse_key_file("5a".repeat(32).as_bytes()).unwrap()
    }

    fn refusal(r: Result<KeyMaterial, String>) -> String {
        r.expect_err("refused")
    }

    /// **K6, K7.** A store round-trips; a wrong passphrase, EVERY flipped byte, a truncation, a longer file, an unknown version and parameters under
    /// the floor (sealed properly under them, so only the floor can refuse) or over the ceiling are each refused by name; the seed is not in the bytes
    /// and `Debug` does not print it.
    #[test]
    fn story_18_19_a_sealed_key_store_roundtrips_and_refuses_a_wrong_passphrase() {
        let key = key();
        let store = seal(&key, PASS).expect("seals");
        assert_eq!(store.len(), STORE_BYTES);
        assert!(!store.windows(32).any(|w| w == key.seed.as_slice()), "the seed is in the store in clear");
        let opened = open(&store, PASS).expect("opens");
        assert_eq!(opened.seed, key.seed);
        assert_eq!(opened.claimed_public, Some(ed25519_public_of(&key.seed)));
        assert!(format!("{opened:?}").contains("<redacted>") && !format!("{opened:?}").contains("90, 90"));
        // Two stores of one key share no salt, no nonce and no ciphertext.
        let again = seal(&key, PASS).unwrap();
        for range in [21..37, 37..49, 49..STORE_BYTES] {
            assert_ne!(store[range.clone()], again[range]);
        }
        assert_eq!(&store[..21], &again[..21]);
        assert_eq!(KdfCost { memory_kib: SEAL_MEMORY_KIB, passes: 3, lanes: 1 }, SEAL_COST);

        assert!(refusal(open(&store, b"a throwaway passphrase for a tesT")).contains("wrong passphrase"));
        assert!(seal(&key, b"eleven byte").unwrap_err().contains("at least 12"));
        // A key file whose claimed public half is not its seed's (damaged or forged) is never sealed.
        let forged = KeyMaterial { seed: key.seed.clone(), claimed_public: Some([1; 32]) };
        assert!(seal(&forged, PASS).unwrap_err().contains("does not match its seed"));

        // A store at the floor itself, which keeps the flip loop below cheap.
        let floor = KdfCost { memory_kib: MIN_MEMORY_KIB, passes: MIN_PASSES, lanes: MIN_LANES };
        let at_floor = seal_with(&key, PASS, floor).unwrap();
        assert!(open(&at_floor, PASS).is_ok(), "the floor itself is accepted");
        for at in 0..STORE_BYTES {
            let mut edited = at_floor.clone();
            // The lowest bit, except in the three cost words, where the highest of each byte takes the value over a ceiling or leaves it under one.
            edited[at] ^= if (9..21).contains(&at) { 0x80 } else { 1 };
            let e = refusal(open(&edited, PASS));
            let named = ["wrong passphrase, or the store was edited", "unknown version", "weaker than the floor", "over the ceiling", "not a sealed key store"];
            assert!(named.iter().any(|n| e.contains(n)), "byte {at}: {e}");
        }
        for cut in [STORE_BYTES - 1, HEADER_BYTES, 9] {
            assert!(refusal(open(&at_floor[..cut], PASS)).contains("edited or truncated"), "{cut}");
        }
        let longer = [at_floor.clone(), vec![0]].concat();
        assert!(refusal(open(&longer, PASS)).contains("edited or truncated"));
        let mut other_version = at_floor.clone();
        other_version[8] = 2;
        assert!(refusal(open(&other_version, PASS)).contains("unknown version 2"));

        for weak in [
            KdfCost { memory_kib: MIN_MEMORY_KIB - 1, ..floor },
            KdfCost { passes: MIN_PASSES - 1, ..floor },
            KdfCost { memory_kib: 8, passes: 1, lanes: 1 },
        ] {
            let weak_store = seal_with(&key, PASS, weak).unwrap();
            assert!(refusal(open(&weak_store, PASS)).contains("weaker than the floor"), "{weak:?}");
        }
        assert!(check_cost(KdfCost { lanes: 0, ..floor }).unwrap_err().contains("weaker"));
        let ceiling = KdfCost { memory_kib: MAX_MEMORY_KIB, passes: MAX_PASSES, lanes: MAX_LANES };
        assert_eq!(check_cost(ceiling), Ok(()), "the ceiling itself is accepted");
        for huge in [KdfCost { memory_kib: MAX_MEMORY_KIB + 1, ..floor }, KdfCost { passes: MAX_PASSES + 1, ..floor }, KdfCost { lanes: MAX_LANES + 1, ..floor }] {
            assert!(check_cost(huge).unwrap_err().contains("over the ceiling"), "{huge:?}");
        }
    }

    /// The one reader: a store opens on every network with the passphrase, which is asked for a store ONLY; a clear file is read on LocalNet alone.
    #[test]
    fn story_18_19_the_one_reader_asks_a_passphrase_for_a_store_and_refuses_a_clear_file_off_localnet() {
        let dir = tempfile::tempdir().unwrap();
        let (store_path, clear_path) = (dir.path().join("store"), dir.path().join("clear"));
        write_new(&store_path, &seal(&key(), PASS).unwrap()).unwrap();
        std::fs::write(&clear_path, "5a".repeat(32)).unwrap();
        assert!(write_new(&clear_path, b"x").unwrap_err().contains("never writes over"));
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            let mut asked = 0;
            let opened = read_key_file(network, &store_path, &mut || {
                asked += 1;
                Ok(Zeroizing::new(PASS.to_vec()))
            })
            .expect("the store opens");
            assert_eq!((opened.seed, asked), (key().seed, 1));
            let mut never = || -> Result<Zeroizing<Vec<u8>>, String> { panic!("a passphrase was asked for a clear file") };
            let read = read_key_file(network, &clear_path, &mut never);
            match network {
                Network::LocalNet => assert_eq!(read.unwrap().seed, key().seed),
                _ => assert!(refusal(read).contains("clear seed"), "{network:?}"),
            }
        }
        std::fs::write(&clear_path, "neither a store nor a seed").unwrap();
        let mut never = || -> Result<Zeroizing<Vec<u8>>, String> { panic!("asked") };
        assert!(refusal(read_key_file(Network::MainNet, &clear_path, &mut never)).contains("not a sealed key store"));
    }

    /// A partial file does not survive a failed write, and a store that does not read back is removed and never reported as sealed.
    #[test]
    fn story_18_19_a_failed_or_unverified_write_leaves_no_store() {
        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("partial");
        let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&partial).unwrap();
        let e = fill_new(&partial, file, |f| {
            f.write_all(b"half")?;
            Err(std::io::Error::other("the disk is full"))
        })
        .unwrap_err();
        assert!(e.contains("the disk is full") && e.contains("partial file is removed"), "{e}");
        assert!(!partial.exists());

        let store = seal(&key(), PASS).unwrap();
        let public = ed25519_public_of(&key().seed);
        let good = dir.path().join("good");
        write_new_verified(&good, &store, PASS, &public).expect("a good store checks");
        assert_eq!(std::fs::read(&good).unwrap(), store);
        let mut damaged = store.clone();
        damaged[STORE_BYTES - 1] ^= 1;
        for (name, bytes, pass, want) in [
            ("damaged", &damaged, PASS, public),
            ("other-passphrase", &store, b"another passphrase here".as_slice(), public),
            ("other-key", &store, PASS, [1u8; 32]),
        ] {
            let at = dir.path().join(name);
            let e = write_new_verified(&at, bytes, pass, &want).unwrap_err();
            assert!(e.contains("does not check") && e.contains("nothing is sealed"), "{name}: {e}");
            assert!(!at.exists(), "{name}: a store that does not check is left");
        }
        // An existing file is refused by the write and is NOT removed by the failure.
        assert!(write_new_verified(&good, &store, PASS, &public).is_err() && good.exists());
    }

    /// A throwaway hybrid key: bytes this test chose.
    fn hybrid_key() -> CityKeyMaterial {
        CityKeyMaterial { ed_seed: Zeroizing::new([0x5a; 32]), slh_material: Zeroizing::new([0x6b; 48]) }
    }

    const FLOOR: KdfCost = KdfCost { memory_kib: MIN_MEMORY_KIB, passes: MIN_PASSES, lanes: MIN_LANES };

    fn hybrid_refusal(r: Result<(CityKeyMaterial, CityPublicKey, KeyRole), String>) -> String {
        r.expect_err("refused")
    }

    /// **Story 23.6.** A version-2 store opens only if BOTH stored public halves are what its secrets re-derive: a store sealed properly over another
    /// Ed25519 half, another SLH-DSA half, or other secrets under the same public key is refused (the AEAD tag is good in each, so only the
    /// re-derivation can refuse). A version-1 store signs no authority item, and a version-2 store is no one-seed key.
    #[test]
    fn story_23_6_a_store_opens_only_if_both_public_halves_rederive() {
        let key = hybrid_key();
        let public = key.public();
        let (store, sealed_public) = seal_hybrid(&key, KeyRole::Foundation, PASS).expect("seals");
        assert_eq!((store.len(), sealed_public, store[8]), (HYBRID_STORE_BYTES, public, HYBRID_FORMAT_VERSION));
        let (opened, opened_public, role) = open_hybrid(&store, PASS).expect("the honest store opens");
        assert_eq!(role, KeyRole::Foundation);
        assert_eq!((opened.ed_seed, opened.slh_material, opened_public), (key.ed_seed.clone(), key.slh_material.clone(), public));
        for secret in [key.ed_seed.as_slice(), key.slh_material.as_slice()] {
            assert!(!store.windows(secret.len()).any(|w| w == secret), "a secret is in the store in clear");
        }
        assert!(hybrid_refusal(open_hybrid(&store, b"a throwaway passphrase for a tesT")).contains("wrong passphrase"));
        assert!(seal_hybrid(&key, KeyRole::Foundation, b"eleven byte").unwrap_err().contains("at least 12"));

        let other = CityKeyMaterial { ed_seed: Zeroizing::new([0x11; 32]), slh_material: Zeroizing::new([0x22; 48]) }.public();
        let lie = |from: usize| {
            let mut claimed = public;
            claimed[from..from + 32].copy_from_slice(&other[from..from + 32]);
            hybrid_refusal(open_hybrid(&seal_hybrid_with(&key, &claimed, 1, PASS, FLOOR).unwrap(), PASS))
        };
        assert!(lie(0).contains("Ed25519 public half"), "{}", lie(0));
        let said = lie(32);
        assert!(said.contains("SLH-DSA public half"), "{said}");
        // Other secrets under the honest public key: each secret alone is enough to refuse.
        for (ed_seed, slh_material, half) in [([0x77u8; 32], [0x6bu8; 48], "Ed25519"), ([0x5a; 32], [0x77; 48], "SLH-DSA")] {
            let swapped = CityKeyMaterial { ed_seed: Zeroizing::new(ed_seed), slh_material: Zeroizing::new(slh_material) };
            let said = hybrid_refusal(open_hybrid(&seal_hybrid_with(&swapped, &public, 1, PASS, FLOOR).unwrap(), PASS));
            assert!(said.contains(half), "{said}");
        }

        // The two versions never stand for each other.
        let one_seed = seal_with(&super::tests::key(), PASS, FLOOR).unwrap();
        let said = hybrid_refusal(open_hybrid(&one_seed, PASS));
        assert!(said.contains("version-1") && said.contains("re-made as hybrid"), "{said}");
        assert!(refusal(open(&store, PASS)).contains("hybrid authority key"));
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("hybrid.store");
        write_new_verified_hybrid(&at, &store, PASS, &public, KeyRole::Foundation).expect("a good store checks");
        let mut never = || -> Result<Zeroizing<Vec<u8>>, String> { panic!("a passphrase was asked") };
        assert!(refusal(read_key_file(Network::LocalNet, &at, &mut never)).contains("hybrid authority key"));
        let wrong = dir.path().join("wrong.store");
        let said = write_new_verified_hybrid(&wrong, &store, PASS, &other, KeyRole::Foundation).unwrap_err();
        assert!(said.contains("does not check") && !wrong.exists(), "{said}");
        let said = write_new_verified_hybrid(&wrong, &store, PASS, &public, KeyRole::Founder).unwrap_err();
        assert!(said.contains("another role") && !wrong.exists(), "{said}");
    }

    /// **Story 23.6.** EVERY byte of a version-2 store is flipped in turn, and each edit is refused by name; so are a truncation, a longer file, an
    /// unknown version and parameters under the floor.
    #[test]
    fn story_23_6_an_edited_store_byte_is_refused() {
        let key = hybrid_key();
        let public = key.public();
        let store = seal_hybrid_with(&key, &public, 1, PASS, FLOOR).unwrap();
        assert!(open_hybrid(&store, PASS).is_ok(), "the control: the floor itself opens");
        let named = [
            "wrong passphrase, or the store was edited",
            "unknown version",
            "edited or truncated",
            "weaker than the floor",
            "over the ceiling",
            "not a sealed key store",
        ];
        for at in 0..HYBRID_STORE_BYTES {
            let mut edited = store.clone();
            // The lowest bit, except in the three cost words, where the highest of each byte takes the value over a ceiling or leaves it under one.
            edited[at] ^= if (9..21).contains(&at) { 0x80 } else { 1 };
            let said = hybrid_refusal(open_hybrid(&edited, PASS));
            assert!(named.iter().any(|n| said.contains(n)), "byte {at}: {said}");
        }
        for cut in [HYBRID_STORE_BYTES - 1, STORE_BYTES, HEADER_BYTES, 9, 8] {
            assert!(hybrid_refusal(open_hybrid(&store[..cut], PASS)).contains("edited or truncated"), "{cut}");
        }
        let longer = [store.clone(), vec![0]].concat();
        assert!(hybrid_refusal(open_hybrid(&longer, PASS)).contains("edited or truncated"));
        let mut other_version = store.clone();
        // Version 3 is a city-key seed since Story 6.7a: the next free number is the unknown one.
        other_version[8] = 4;
        assert!(hybrid_refusal(open_hybrid(&other_version, PASS)).contains("unknown version 4"));
        // A version-2 store relabelled as version 1 is refused by its length, before any argon2 work.
        let mut relabelled = store.clone();
        relabelled[8] = FORMAT_VERSION;
        assert!(refusal(open(&relabelled, PASS)).contains("edited or truncated"));
        let weak = seal_hybrid_with(&key, &public, 1, PASS, KdfCost { passes: MIN_PASSES - 1, ..FLOOR }).unwrap();
        assert!(hybrid_refusal(open_hybrid(&weak, PASS)).contains("weaker than the floor"));
    }

    /// **Story 23.6a.** Each of the four role bytes opens as its role; a store sealed PROPERLY over any other byte is refused by name (its tag is good,
    /// so only the role check can refuse); the sealed role byte cannot be edited into another role; a store without one (209 B) is refused by length.
    #[test]
    fn story_23_6a_a_store_with_an_unknown_or_edited_role_is_refused() {
        let key = hybrid_key();
        let public = key.public();
        let sealed_with = |role: u8| seal_hybrid_with(&key, &public, role, PASS, FLOOR).unwrap();
        for (byte, role, word) in [
            (0u8, KeyRole::Unnamed, "unnamed"),
            (1, KeyRole::Foundation, "foundation"),
            (2, KeyRole::Founder, "founder"),
            (3, KeyRole::City, "city"),
        ] {
            assert_eq!(open_hybrid(&sealed_with(byte), PASS).expect(word).2, role);
            assert_eq!((role.byte(), role.word(), KeyRole::parse(word)), (byte, word, Ok(role)));
        }
        for unknown in [4u8, 0x80, 0xff] {
            let said = hybrid_refusal(open_hybrid(&sealed_with(unknown), PASS));
            assert!(said.contains(&format!("unknown role byte {unknown}")), "{said}");
        }
        for bad in ["", "Foundation", "founder ", "mainnet"] {
            assert!(KeyRole::parse(bad).is_err(), "{bad:?}");
        }
        // The role byte is the last byte of the sealed part. A stream cipher lets an editor flip it from foundation (1) to founder (2); the tag refuses.
        let mut edited = sealed_with(KeyRole::Foundation.byte());
        assert_eq!(edited.len(), 210);
        edited[HYBRID_STORE_BYTES - TAG_BYTES - 1] ^= 1 ^ 2;
        assert!(hybrid_refusal(open_hybrid(&edited, PASS)).contains("wrong passphrase, or the store was edited"));
        // Story 23.6's 209-byte form, which had no role: refused by its length, before any argon2 work.
        let without_role = seal_plain(HYBRID_FORMAT_VERSION, &[0u8; HYBRID_PLAIN_BYTES - 1], PASS, FLOOR).unwrap();
        assert_eq!(without_role.len(), 209);
        assert!(judge_header(&without_role).unwrap_err().contains("edited or truncated"));
        assert!(hybrid_refusal(open_hybrid(&without_role, PASS)).contains("edited or truncated"));
    }

    /// **Story 6.7a (D-921 (b)).** A version-3 seed store round-trips with its network, range and kind; the master is not in its bytes and `Debug` does not print
    /// it; a wrong passphrase, EVERY flipped byte, a truncation, a longer file, an unknown version, parameters under the floor, a network, a kind or a range no
    /// honest tool seals (each sealed PROPERLY, so only the reader's own check can refuse it) are each refused by name; LocalNet, an empty range and a range past
    /// the roster are never sealed; and the three versions refuse each other, by name, both ways.
    #[test]
    fn story_6_7a_the_seed_store_round_trips_binds_its_network_and_every_tamper_is_refused() {
        let seed = [0x11u8; 32];
        for (network, byte, first, count, kind) in [
            (Network::TestNet, 1u8, 0u32, 28_414u32, SeedKind::Real),
            (Network::MainNet, 2, 7_103, 7_103, SeedKind::Rehearsal),
            (Network::MainNet, 2, 28_413, 1, SeedKind::Real),
        ] {
            let store = seal_seed(&seed, network, first, count, kind, PASS).expect("seals");
            assert_eq!((store.len(), store[8]), (SEED_STORE_BYTES, SEED_FORMAT_VERSION));
            assert!(!store.windows(32).any(|w| w == seed), "the master is in the store in clear");
            let opened = open_seed(&store, PASS).expect("opens");
            assert_eq!((opened.network, opened.first, opened.count, opened.kind), (network, first, count, kind));
            assert_eq!(*opened.seed, seed);
            assert_eq!(seed_network_byte(network), Ok(byte));
            let shown = format!("{opened:?}");
            assert!(shown.contains("<redacted>") && !shown.contains("17, 17"), "{shown}");
        }
        let store = seal_seed(&seed, Network::TestNet, 0, 28_414, SeedKind::Real, PASS).unwrap();
        assert!(open_seed(&store, b"a throwaway passphrase for a tesT").unwrap_err().contains("wrong passphrase"));
        assert!(seal_seed(&seed, Network::TestNet, 0, 1, SeedKind::Real, b"eleven byte").unwrap_err().contains("at least 12"));
        // Two stores of one seed share no salt, no nonce and no ciphertext.
        let again = seal_seed(&seed, Network::TestNet, 0, 28_414, SeedKind::Real, PASS).unwrap();
        for range in [21..37, 37..49, 49..SEED_STORE_BYTES] {
            assert_ne!(store[range.clone()], again[range]);
        }

        // Never sealed: LocalNet, an empty range, a range past the roster (and the last city alone is fine).
        assert!(seal_seed(&seed, Network::LocalNet, 0, 1, SeedKind::Real, PASS).unwrap_err().contains("no city-key seed"));
        assert!(seal_seed(&seed, Network::TestNet, 5, 0, SeedKind::Real, PASS).unwrap_err().contains("empty"));
        assert!(seal_seed(&seed, Network::TestNet, 28_413, 2, SeedKind::Real, PASS).unwrap_err().contains("not inside the roster"));
        assert!(seal_seed(&seed, Network::TestNet, u32::MAX, u32::MAX, SeedKind::Real, PASS).unwrap_err().contains("not inside the roster"));

        // EVERY byte flipped, on a store at the floor (which keeps the loop cheap).
        let plain = seed_plain(&seed, 1, 0, 28_414, 1);
        let at_floor = seal_seed_with(&plain, PASS, FLOOR).unwrap();
        assert!(open_seed(&at_floor, PASS).is_ok(), "the control: the floor itself opens");
        let named = [
            "wrong passphrase, or the store was edited",
            "unknown version",
            "edited or truncated",
            "weaker than the floor",
            "over the ceiling",
            "not a sealed key store",
            "not a city-key seed",
            "holds a hybrid authority KEY",
        ];
        for at in 0..SEED_STORE_BYTES {
            let mut edited = at_floor.clone();
            edited[at] ^= if (9..21).contains(&at) { 0x80 } else { 1 };
            let said = open_seed(&edited, PASS).expect_err("refused");
            assert!(named.iter().any(|n| said.contains(n)), "byte {at}: {said}");
        }
        for cut in [SEED_STORE_BYTES - 1, HEADER_BYTES, 9] {
            assert!(open_seed(&at_floor[..cut], PASS).unwrap_err().contains("edited or truncated"), "{cut}");
        }
        assert!(open_seed(&[at_floor.clone(), vec![0]].concat(), PASS).unwrap_err().contains("edited or truncated"));
        let mut unknown = at_floor.clone();
        unknown[8] = 4;
        assert!(open_seed(&unknown, PASS).unwrap_err().contains("unknown version 4"));
        let weak = seal_seed_with(&plain, PASS, KdfCost { passes: MIN_PASSES - 1, ..FLOOR }).unwrap();
        assert!(open_seed(&weak, PASS).unwrap_err().contains("weaker than the floor"));

        // A store sealed properly over a field no honest tool seals: its tag is good, so only the reader's own judgement refuses it.
        for (what, plain, said) in [
            ("network 0", seed_plain(&seed, 0, 0, 1, 1), "unknown network byte 0"),
            ("network 3", seed_plain(&seed, 3, 0, 1, 1), "unknown network byte 3"),
            ("kind 0", seed_plain(&seed, 1, 0, 1, 0), "unknown kind byte 0"),
            ("kind 3", seed_plain(&seed, 1, 0, 1, 3), "unknown kind byte 3"),
            ("an empty range", seed_plain(&seed, 1, 5, 0, 1), "empty"),
            ("a range past the roster", seed_plain(&seed, 2, 28_413, 2, 1), "not inside the roster"),
            ("a range that wraps", seed_plain(&seed, 2, u32::MAX, 2, 1), "not inside the roster"),
        ] {
            let said_by = open_seed(&seal_seed_with(&plain, PASS, FLOOR).unwrap(), PASS).expect_err(what);
            assert!(said_by.contains(said), "{what}: {said_by}");
        }
        // The plaintext's size is the version's: a 41-byte one (no kind byte) is refused by its length, before any argon2 work.
        let short = seal_plain(SEED_FORMAT_VERSION, &[0u8; SEED_PLAIN_BYTES - 1], PASS, FLOOR).unwrap();
        assert!(judge_header(&short).unwrap_err().contains("edited or truncated"));

        // The three versions never stand for each other, in either direction.
        let one_seed = seal_with(&key(), PASS, FLOOR).unwrap();
        let two_hybrid = seal_hybrid_with(&hybrid_key(), &hybrid_key().public(), 3, PASS, FLOOR).unwrap();
        assert!(open_seed(&one_seed, PASS).unwrap_err().contains("version-1 store holds ONE Ed25519 seed"));
        assert!(open_seed(&two_hybrid, PASS).unwrap_err().contains("version-2 store holds a hybrid authority KEY"));
        assert!(open(&store, PASS).unwrap_err().contains("CITY-KEY SEED"));
        assert!(open_hybrid(&store, PASS).unwrap_err().contains("CITY-KEY SEED"));
        assert_eq!(judge_header(&store), Ok(SEED_FORMAT_VERSION));
        // ... nor does a signing command read one: refused by name BEFORE a passphrase is asked for it.
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().join("seed.seedstore");
        let expected = SeedStore { seed: Zeroizing::new(seed), network: Network::TestNet, first: 0, count: 28_414, kind: SeedKind::Real };
        write_new_verified_seed(&at, &store, PASS, &expected).expect("a good store checks");
        let mut never = || -> Result<Zeroizing<Vec<u8>>, String> { panic!("a passphrase was asked") };
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            assert!(refusal(read_key_file(network, &at, &mut never)).contains("CITY-KEY SEED"), "{network:?}");
        }
        let wrong = dir.path().join("wrong.seedstore");
        let other = SeedStore { first: 1, count: 3, ..expected };
        let said = write_new_verified_seed(&wrong, &store, PASS, &other).unwrap_err();
        assert!(said.contains("does not check") && !wrong.exists(), "{said}");
        assert!(write_new_verified_seed(&at, &store, PASS, &other).is_err() && at.exists(), "an existing file is refused and kept");
    }

    #[test]
    fn story_18_19_a_secret_line_stops_at_its_newline_and_a_file_descriptor_is_refused() {
        let mut two: &[u8] = b"first secret\r\nsecond\n";
        assert_eq!(read_line("x", &mut two).unwrap().as_slice(), b"first secret");
        assert_eq!(read_line("x", &mut two).unwrap().as_slice(), b"second");
        assert!(read_line("x", &mut two).unwrap_err().contains("is empty"));
        let long = vec![b'a'; MAX_SECRET_LINE + 1];
        assert!(read_line("x", &mut long.as_slice()).unwrap_err().contains("over"));
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let file = tempfile::tempfile().unwrap();
            let fd = u32::try_from(file.as_raw_fd()).unwrap();
            assert!(open_descriptor("the passphrase", fd).unwrap_err().contains("is a file"));
        }
        // A terminal is refused: what is typed on it is echoed. (`/dev/ptmx` opens a pseudo-terminal's master, which is a terminal.)
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            let terminal = std::fs::OpenOptions::new().read(true).write(true).open("/dev/ptmx").expect("a pseudo-terminal");
            assert!(terminal.is_terminal());
            let fd = u32::try_from(terminal.as_raw_fd()).unwrap();
            for what in ["the passphrase", "the seed"] {
                let e = open_descriptor(what, fd).unwrap_err();
                assert!(e.contains("is a terminal") && e.contains("omit --passphrase-fd / --seed-fd"), "{e}");
            }
        }
    }
}
