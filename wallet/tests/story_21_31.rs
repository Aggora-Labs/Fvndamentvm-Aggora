//! ⭐ **Story 21.31 (D-835, D-837 item 8, D-915): a wallet checks a founder checkpoint.** `[CANDIDATE]`; nothing here clears I-9.
//!
//! Run (owed to the server, D-838): `cd wallet && cargo test --release --locked --features test-esk story_21_31_ -- --test-threads=1`.
//!
//! ⚠️ **The LocalNet checkpoints here are SIGNED AT TEST TIME** with LocalNet's PUBLISHED, worthless secret (the node's `localnet_checkpoint_signer.rs`: the seed
//! and the SLH-DSA label below are copies, and the node's own test `node/base_layer/core/tests/story_21_31.rs` holds them to the node's constants and the wallet's
//! public key to `localnet_checkpoint_signer::public_key()`). No checkpoint file is committed: a file made by a node binds LocalNet's genesis hash, and a re-genesis
//! would stale it (D-915 condition 1). The genesis each digest binds is the wallet's own `chain::genesis_id`, read at test time. The secret is a test's only: the
//! wallet's library holds the PUBLIC key alone.
//!
//! Each test's comment names the wrong behaviour it would let through.
use agc_constants::Network;
use ed25519_dalek::Signer as _;
use sha2::{Digest, Sha256, Sha512};
use slh_dsa::Sha2_128s;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use wallet::enc::ScanKey;
use wallet::founder::{
    self, Checkpoint, FounderError, FounderKeys, Held, KeyKind, Offer, Served, Signature, WireError, LOCALNET_KEY, MAINNET_KEY, MAX_WIRE_BYTES, R_B,
    TESTNET_KEY,
};
use wallet::hash::{Field, Hasher};
use wallet::keys::Keys;
use wallet::scan::{sync_pinned, BlockMeta, ChainSource, CompactOutput, FullOutput, ScanError, ScanFailed, SourceError, Tip};
use wallet::store::{Kdf, Store, REORG_WINDOW};

// ---- the test signer (LocalNet's published secret, and a second test key) -------------------------------------------------------------------------------

/// The node's `LOCALNET_CHECKPOINT_SEED` (a copy the node's test holds to it).
const LOCALNET_SEED: [u8; 32] = *b"AGC-LOCALNET-WORTHLESS-CKP-KEY-1";
/// The node's `LOCALNET_CHECKPOINT_SLH_LABEL` (a copy the node's test holds to it).
const LOCALNET_SLH_LABEL: &[u8] = b"AGC/v1/localnet-founder-slh";

struct TestSigner {
    ed: [u8; 32],
    slh: slh_dsa::SigningKey<Sha2_128s>,
}

impl TestSigner {
    /// The node's derivation (`localnet_checkpoint_signer::secret`, `authority_sig::slh_signing_key`): the SLH-DSA key from the first 48 bytes of SHA-512(label).
    fn new(ed: [u8; 32], slh_label: &[u8]) -> TestSigner {
        let m = Sha512::digest(slh_label);
        TestSigner { ed, slh: slh_dsa::SigningKey::<Sha2_128s>::slh_keygen_internal(&m[..16], &m[16..32], &m[32..48]) }
    }

    fn public(&self) -> [u8; 64] {
        let mut k = [0u8; 64];
        k[..32].copy_from_slice(&ed25519_dalek::SigningKey::from_bytes(&self.ed).verifying_key().to_bytes());
        let vk: &slh_dsa::VerifyingKey<Sha2_128s> = self.slh.as_ref();
        k[32..].copy_from_slice(&vk.to_bytes());
        k
    }

    /// The node's `sign_with` (deterministic: no added randomness, which a test may use): the Ed25519 half, then the SLH-DSA half with the hybrid context.
    fn sign(&self, digest: &[u8; 32]) -> Box<[u8; 7_920]> {
        static CACHE: Mutex<Vec<([u8; 32], [u8; 32], Box<[u8; 7_920]>)>> = Mutex::new(Vec::new());
        if let Some((_, _, s)) = CACHE.lock().unwrap().iter().find(|(e, d, _)| *e == self.ed && d == digest) {
            return s.clone();
        }
        let mut out = Box::new([0u8; 7_920]);
        out[..64].copy_from_slice(&ed25519_dalek::SigningKey::from_bytes(&self.ed).sign(digest).to_bytes());
        out[64..].copy_from_slice(&self.slh.try_sign_with_context(digest, phase1_math::HYBRID_CONTEXT, None).unwrap().to_bytes());
        CACHE.lock().unwrap().push((self.ed, *digest, out.clone()));
        out
    }

    fn checkpoint(&self, network: Network, genesis: &Field, height: u64, block_hash: &Field) -> Checkpoint {
        let d = founder::digest(network, genesis, height, block_hash);
        Checkpoint { height, block_hash: *block_hash, signatures: vec![Signature { key: self.public(), signature: self.sign(&d) }] }
    }
}

fn localnet_signer() -> &'static TestSigner {
    static S: OnceLock<TestSigner> = OnceLock::new();
    S.get_or_init(|| TestSigner::new(LOCALNET_SEED, LOCALNET_SLH_LABEL))
}

/// A key that is neither LocalNet's published one nor a placeholder: what a `Real` key set looks like to the wallet.
fn other_signer() -> &'static TestSigner {
    static S: OnceLock<TestSigner> = OnceLock::new();
    S.get_or_init(|| TestSigner::new(*b"AGC-STORY-21-31-TEST-ONLY-KEY-02", b"AGC/test/story-21-31-other-slh"))
}

fn localnet_genesis() -> Field {
    wallet::chain::genesis_id(Network::LocalNet)
}

/// A checkpoint signed with LocalNet's published key for LocalNet's genesis.
fn localnet_cp(height: u64, block_hash: &Field) -> Checkpoint {
    localnet_signer().checkpoint(Network::LocalNet, &localnet_genesis(), height, block_hash)
}

fn localnet_keys() -> FounderKeys {
    FounderKeys::for_network(Network::LocalNet)
}

// ---- a scripted chain of empty blocks --------------------------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Chain {
    /// `hashes[h - 1]` is block h's hash; block 0 (the genesis) is `[0; 32]`.
    hashes: Vec<Field>,
}

fn next_hash(prev: &Field, label: &str, h: u64) -> Field {
    Sha256::digest([&prev[..], label.as_bytes(), &h.to_le_bytes()].concat()).into()
}

impl Chain {
    fn new(n: u64, label: &str) -> Chain {
        Chain { hashes: Vec::new() }.extended(n, label)
    }

    /// This chain's first `keep` blocks, then new ones (labelled `label`) up to block `n`.
    fn fork(&self, keep: u64, n: u64, label: &str) -> Chain {
        Chain { hashes: self.hashes[..keep as usize].to_vec() }.extended(n, label)
    }

    fn extended(mut self, n: u64, label: &str) -> Chain {
        while (self.hashes.len() as u64) < n {
            let h = self.hashes.len() as u64 + 1;
            let prev = self.hashes.last().copied().unwrap_or([0u8; 32]);
            self.hashes.push(next_hash(&prev, label, h));
        }
        self
    }

    fn hash(&self, h: u64) -> Field {
        self.hashes[h as usize - 1]
    }
}

impl ChainSource for Chain {
    fn network(&self) -> Network {
        Network::LocalNet
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        Ok(Tip { height: self.hashes.len() as u64, hash: self.hashes.last().copied().unwrap_or([0u8; 32]) })
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        let hash = *self.hashes.get(height as usize - 1).ok_or(SourceError(format!("no block {height}")))?;
        let prev_hash = if height == 1 { [0u8; 32] } else { self.hashes[height as usize - 2] };
        Ok(BlockMeta { height, hash, prev_hash, epoch: wallet::view::epoch_of_height(Network::LocalNet, height), first_index: 0, output_count: 0 })
    }
    fn compact_outputs(&mut self, _height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        Ok(vec![])
    }
    fn full_outputs(&mut self, _height: u64, _positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        Ok(vec![])
    }
}

struct Wallet {
    h: Hasher,
    key: ScanKey,
    path: PathBuf,
    store: Store,
}

fn wallet(name: &str, network: Network) -> Wallet {
    let dir = std::env::temp_dir().join(format!("agc-story-21-31-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Hasher::new().unwrap();
    let (entropy, me) = Keys::generate(network, &mut h).unwrap();
    let path = dir.join("w.agcw");
    let store = Store::create(&path, "pw", Kdf::TESTING, &entropy, network, me.address(), true).unwrap();
    let key = ScanKey::from_keys(&me).unwrap();
    Wallet { h, key, path, store }
}

impl Wallet {
    fn scan(&mut self, chain: &mut Chain, held: &Held, keys: &FounderKeys) -> Result<wallet::scan::ScanReport, ScanFailed> {
        sync_pinned(&mut self.store, &self.key, chain, &mut self.h, held.pin(keys))
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn repo_file(rel: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

// ---- 1-6: the digest, the signature, the keys, the wire -------------------------------------------------------------------------------------------------

/// **1.** Lets through: a wallet digest that differs from the node's (a missing network byte, a missing chain prefix, a big-endian height): every checkpoint the
/// node signs would fail in the wallet, or one made for another network or chain would pass. The table is shared with the node's own test
/// (`node/base_layer/core/tests/story_21_31.rs`), which holds it to `checkpoint_digest`, so neither side can move alone.
#[test]
fn story_21_31_the_digest_is_the_nodes_digest_for_every_network() {
    let table = repo_file("wallet/tests/data/checkpoint_digests.txt");
    let mut rows = 0;
    for line in table.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let network = match f[0] {
            "MainNet" => Network::MainNet,
            "TestNet" => Network::TestNet,
            "LocalNet" => Network::LocalNet,
            other => panic!("unknown network {other}"),
        };
        let genesis: Field = unhex(f[1]).try_into().unwrap();
        let height: u64 = f[2].parse().unwrap();
        let block: Field = unhex(f[3]).try_into().unwrap();
        assert_eq!(hex(&founder::digest(network, &genesis, height, &block)), f[4], "{line}");
        rows += 1;
    }
    // three networks, two genesis inputs, heights 1, 7 and u64::MAX, two block hashes
    assert_eq!(rows, 3 * 2 * 3 * 2);
}

/// **2.** Lets through: a wallet that cannot check what the node's LocalNet signer makes (a wrong network byte, prefix or key literal), so the check would
/// never run anywhere. The digest the wallet recomputes is what the Ed25519 half signed.
#[test]
fn story_21_31_a_checkpoint_the_nodes_own_localnet_signer_made_verifies_in_the_wallet() {
    assert_eq!(localnet_signer().public(), LOCALNET_KEY, "the wallet's LocalNet key is the published seed's public key");
    let hash = [0x42u8; 32];
    let cp = localnet_cp(7, &hash);
    let wire = cp.to_wire().unwrap();
    assert_eq!(wire.len(), 8_025);
    let parsed = Checkpoint::from_wire(&wire).unwrap();
    assert_eq!(parsed, cp);
    assert_eq!(founder::verify(&localnet_keys(), &parsed), Ok(()));
    let d = founder::digest(Network::LocalNet, &localnet_genesis(), 7, &hash);
    let vk = ed25519_dalek::VerifyingKey::from_bytes(&LOCALNET_KEY[..32].try_into().unwrap()).unwrap();
    let sig = ed25519_dalek::Signature::from_bytes(&parsed.signatures[0].signature[..64].try_into().unwrap());
    assert!(vk.verify_strict(&d, &sig).is_ok(), "the Ed25519 half signs the wallet's digest");
    assert_eq!(localnet_keys().kind, KeyKind::Published);
    assert_eq!(localnet_keys().genesis, localnet_genesis());
}

/// **3.** Lets through: a checkpoint of another network, another chain, another height or block, a forged half, a repeated key, none, or too many.
#[test]
fn story_21_31_a_checkpoint_of_another_network_or_chain_or_height_or_hash_does_not_verify() {
    let keys = localnet_keys();
    let cp = localnet_cp(7, &[0x42; 32]);
    assert_eq!(founder::verify(&keys, &cp), Ok(()));
    assert_eq!(founder::verify(&FounderKeys::for_network(Network::MainNet), &cp), Err(FounderError::UnknownKey));
    assert_eq!(founder::verify(&FounderKeys::for_network(Network::TestNet), &cp), Err(FounderError::UnknownKey));
    let other_chain = localnet_signer().checkpoint(Network::LocalNet, &[0x5a; 32], 7, &[0x42; 32]);
    assert_eq!(founder::verify(&keys, &other_chain), Err(FounderError::BadSignature), "another chain's genesis");
    let other_network = localnet_signer().checkpoint(Network::TestNet, &localnet_genesis(), 7, &[0x42; 32]);
    assert_eq!(founder::verify(&keys, &other_network), Err(FounderError::BadSignature), "another network's byte");
    let wire = cp.to_wire().unwrap();
    for (what, at) in [("the height", 0usize), ("the hash", 20), ("the Ed25519 half", 41 + 64 + 3), ("the SLH-DSA half", 41 + 64 + 64 + 100)] {
        let mut w = wire.clone();
        w[at] ^= 0x01;
        let bent = Checkpoint::from_wire(&w).unwrap();
        assert_eq!(founder::verify(&keys, &bent), Err(FounderError::BadSignature), "{what} changed");
    }
    let mut twice = cp.clone();
    twice.signatures.push(cp.signatures[0].clone());
    assert_eq!(founder::verify(&keys, &twice), Err(FounderError::RepeatedKey));
    let none = Checkpoint { signatures: vec![], ..cp.clone() };
    assert_eq!(founder::verify(&keys, &none), Err(FounderError::TooFewSignatures { have: 0, need: 1 }));
    let five = Checkpoint { signatures: vec![cp.signatures[0].clone(); 5], ..cp.clone() };
    assert_eq!(founder::verify(&keys, &five), Err(FounderError::TooManySignatures { count: 5, max: 4 }));
    for len in [wire.len() - 1, wire.len() + 1] {
        let mut w = wire.clone();
        w.resize(len, 0);
        assert!(matches!(Checkpoint::from_wire(&w), Err(WireError::LengthMismatch { .. })), "a wire of {len} bytes");
    }
}

/// **4.** Lets through: a hybrid check that accepts one half alone, or that computes the costly SLH-DSA half before the Ed25519 half and the threshold have
/// passed; and a MainNet or TestNet key whose placeholder half lets a signature through.
#[test]
fn story_21_31_either_half_alone_is_not_a_signature_and_the_placeholder_half_never_verifies() {
    let keys = localnet_keys();
    let cp = localnet_cp(11, &[0x07; 32]);
    let mut slh_zeroed = cp.clone();
    slh_zeroed.signatures[0].signature[64..].fill(0);
    let before = founder::slh_dsa_verifications();
    assert_eq!(founder::verify(&keys, &slh_zeroed), Err(FounderError::BadSignature), "the Ed25519 half alone");
    assert_eq!(founder::slh_dsa_verifications(), before + 1, "the SLH-DSA half was judged, after the Ed25519 half passed");
    let mut ed_wrong = cp.clone();
    ed_wrong.signatures[0].signature[..64].copy_from_slice(&localnet_cp(12, &[0x07; 32]).signatures[0].signature[..64]);
    let before = founder::slh_dsa_verifications();
    assert_eq!(founder::verify(&keys, &ed_wrong), Err(FounderError::BadSignature), "the SLH-DSA half alone");
    assert_eq!(founder::slh_dsa_verifications(), before, "the SLH-DSA half is never computed for a signature whose Ed25519 half fails");
    let short = Checkpoint { signatures: vec![], ..cp.clone() };
    let before = founder::slh_dsa_verifications();
    assert!(founder::verify(&keys, &short).is_err());
    assert_eq!(founder::slh_dsa_verifications(), before, "nor below the threshold");

    // Review P10: a 2-of-2 set, one valid signature: refused at the threshold, and the SLH-DSA half is never computed below it.
    let two = FounderKeys::with_keys(Network::LocalNet, localnet_genesis(), vec![LOCALNET_KEY, other_signer().public()], 2);
    let before = founder::slh_dsa_verifications();
    assert_eq!(founder::verify(&two, &cp), Err(FounderError::TooFewSignatures { have: 1, need: 2 }));
    assert_eq!(founder::slh_dsa_verifications(), before, "the SLH-DSA half runs only after the threshold is met");
    // Review P4: a set built with m = 0 never accepts a checkpoint with no signature.
    let zero = FounderKeys::with_keys(Network::LocalNet, localnet_genesis(), vec![LOCALNET_KEY], 0);
    assert_eq!(founder::verify(&zero, &short), Err(FounderError::TooFewSignatures { have: 0, need: 1 }));

    for network in [Network::MainNet, Network::TestNet] {
        let compiled = FounderKeys::for_network(network);
        assert_eq!(compiled.kind, KeyKind::PlaceholderHalf, "{network:?}");
        assert_eq!(compiled.m, 1);
        // A key whose Ed25519 half is one we can sign for and whose SLH-DSA half is the network's placeholder: even a valid Ed25519 half does not pass.
        let mut key = localnet_signer().public();
        key[32..].copy_from_slice(&founder::placeholder_half(network));
        let set = FounderKeys::with_keys(network, wallet::chain::genesis_id(network), vec![key], 1);
        assert_eq!(set.kind, KeyKind::PlaceholderHalf);
        let mut signed = localnet_signer().checkpoint(network, &set.genesis, 9, &[0x09; 32]);
        signed.signatures[0].key = key;
        assert_eq!(founder::verify(&set, &signed), Err(FounderError::BadSignature), "{network:?}: the placeholder half verifies nothing");
        assert_eq!(founder::verify(&compiled, &signed), Err(FounderError::UnknownKey));
    }
}

/// The `0x..` bytes of the node's `pub const NAME` block, `//` comments removed (a comment holds `0xA5` and `0x14`).
fn node_key_bytes(source: &str, name: &str) -> Vec<u8> {
    let start = source.find(&format!("pub const {name}")).unwrap_or_else(|| panic!("{name} not in the node's source"));
    let body = &source[start..];
    let body = &body[..body.find("]];").expect("the block ends")];
    body.lines()
        .map(|l| l.split("//").next().unwrap())
        .flat_map(|l| l.split(|c: char| c == ',' || c.is_whitespace() || c == '[' || c == ']' || c == '=' || c == '&'))
        .filter_map(|t| t.strip_prefix("0x"))
        .map(|t| u8::from_str_radix(t, 16).unwrap())
        .collect()
}

fn base64_decode(s: &str) -> Vec<u8> {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes().filter(|c| *c != b'=') {
        acc = acc << 6 | A.iter().position(|a| *a == c).expect("base64") as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

/// The raw Ed25519 point of an OpenSSH public key file: its base64 blob's last 32 bytes.
fn openssh_point(rel: &str) -> Vec<u8> {
    let text = repo_file(rel);
    let blob = base64_decode(text.split_whitespace().nth(1).expect("an OpenSSH key line"));
    blob[blob.len() - 32..].to_vec()
}

/// **5.** Lets through: a wallet whose compiled-in founder keys drift from the node's (a re-genesis or Story 23.8 that moves a key and leaves the wallet's copy
/// behind), from `Public_keys/`, or from the placeholder formula.
#[test]
fn story_21_31_the_wallets_founder_keys_are_the_nodes_and_the_public_keys_files() {
    let source = repo_file("node/base_layer/transaction_components/src/consensus/consensus_constants.rs");
    assert_eq!(node_key_bytes(&source, "FOUNDER_CHECKPOINT_KEYS_MAINNET"), MAINNET_KEY.to_vec());
    assert_eq!(node_key_bytes(&source, "FOUNDER_CHECKPOINT_KEYS_TESTNET"), TESTNET_KEY.to_vec());
    assert!(source.contains("pub const FOUNDER_CHECKPOINT_THRESHOLD: usize = 1;"), "m = 1, as the wallet's THRESHOLD");
    assert_eq!(founder::THRESHOLD, 1);
    assert_eq!(openssh_point("Public_keys/Mainnet_Keys/id_ed25519_checkpointKey.pub"), MAINNET_KEY[..32].to_vec());
    assert_eq!(openssh_point("Public_keys/Testnet_Keys/testnet_checkpoint_key.pub"), TESTNET_KEY[..32].to_vec());
    for (network, byte, key) in [(Network::MainNet, 0xA5u8, MAINNET_KEY), (Network::TestNet, 0x14, TESTNET_KEY)] {
        let formula: [u8; 32] = Sha256::digest([&b"AGC/v1/placeholder-founder-slh"[..], &[byte]].concat()).into();
        assert_eq!(founder::placeholder_half(network), formula);
        assert_eq!(key[32..], formula, "{network:?}: the SLH-DSA half is the placeholder until Story 23.8");
    }
    assert_eq!(localnet_signer().public(), LOCALNET_KEY);
    assert_eq!(FounderKeys::for_network(Network::MainNet).keys, vec![MAINNET_KEY]);
    assert_eq!(FounderKeys::for_network(Network::TestNet).keys, vec![TESTNET_KEY]);
    assert_eq!(FounderKeys::for_network(Network::LocalNet).keys, vec![LOCALNET_KEY]);
}

/// **6.** Lets through: a decoder that reads a field before the length is known good, or accepts a length the node refuses.
#[test]
fn story_21_31_the_wire_form_is_the_nodes_form_and_any_other_length_is_refused_first() {
    let sig = |k: u8| Signature { key: [k; 64], signature: Box::new([k; 7_920]) };
    let one = Checkpoint { height: 7, block_hash: [3; 32], signatures: vec![sig(1)] };
    let four = Checkpoint { height: u64::MAX, block_hash: [4; 32], signatures: (1..=4).map(sig).collect() };
    for cp in [&one, &four] {
        let w = cp.to_wire().unwrap();
        assert_eq!(Checkpoint::from_wire(&w).as_ref(), Ok(cp));
    }
    assert_eq!(one.to_wire().unwrap().len(), 8_025);
    assert_eq!(four.to_wire().unwrap().len(), 31_977);
    assert_eq!(MAX_WIRE_BYTES, 31_977);
    // Every byte 0xFF: a count byte of 255 that a decoder reading first would act on.
    assert_eq!(Checkpoint::from_wire(&[0xFF; 40]), Err(WireError::TooShort { have: 40, min: 41 }));
    assert_eq!(Checkpoint::from_wire(&vec![0xFF; 31_978]), Err(WireError::TooLong { have: 31_978, max: 31_977 }));
    let w = one.to_wire().unwrap();
    assert!(matches!(Checkpoint::from_wire(&w[..8_024]), Err(WireError::LengthMismatch { count: 1, have: 8_024, want: 8_025 })));
    let mut long = w.clone();
    long.push(0);
    assert!(matches!(Checkpoint::from_wire(&long), Err(WireError::LengthMismatch { count: 1, have: 8_026, want: 8_025 })));
    let mut five = w.clone();
    five[40] = 5;
    assert_eq!(Checkpoint::from_wire(&five), Err(WireError::TooManySignatures { count: 5, max: 4 }));
    let too_many = Checkpoint { signatures: (1..=5).map(sig).collect(), ..one.clone() };
    assert_eq!(too_many.to_wire(), None);
    // The file form: the wire bytes or their hex.
    assert_eq!(Checkpoint::from_file_bytes(hex(&w).as_bytes()).as_ref(), Ok(&one));
    assert_eq!(Checkpoint::from_file_bytes(format!("{}\n", hex(&w)).as_bytes()).as_ref(), Ok(&one));
    assert_eq!(Checkpoint::from_file_bytes(&w).as_ref(), Ok(&one));
    // Review P8: hex with whitespace and line breaks anywhere and an optional `0x`; a file past the bound is refused before it is read whole.
    let h = hex(&w);
    let wrapped: String = h.as_bytes().chunks(64).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("\n  ");
    assert_eq!(Checkpoint::from_file_bytes(format!("0x{wrapped}\r\n").as_bytes()).as_ref(), Ok(&one));
    assert_eq!(Checkpoint::from_file_bytes(format!(" 0X{h} ").as_bytes()).as_ref(), Ok(&one));
    assert!(Checkpoint::from_file_bytes(format!("{h}0").as_bytes()).is_err(), "an odd count of digits is not hex, and not a wire either");
    let dir = std::env::temp_dir().join(format!("agc-story-21-31-{}-file", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("cp.hex");
    std::fs::write(&good, &wrapped).unwrap();
    assert_eq!(Checkpoint::read_file(&good).as_ref(), Ok(&one));
    let huge = dir.join("huge.bin");
    std::fs::write(&huge, vec![b'0'; founder::MAX_FILE_BYTES as usize + 1]).unwrap();
    assert!(Checkpoint::read_file(&huge).unwrap_err().contains("longer than"));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- 7-14: the record and the scan -----------------------------------------------------------------------------------------------------------------------

/// **7.** Lets through: a MainNet or TestNet wallet that implies a check it cannot make (its key's SLH-DSA half is a placeholder), or that takes a LocalNet
/// checkpoint a node serves it.
#[test]
fn story_21_31_a_mainnet_wallet_with_no_real_checkpoint_says_none_is_held_and_why() {
    for (network, name) in [(Network::MainNet, "MainNet"), (Network::TestNet, "TestNet")] {
        let keys = FounderKeys::for_network(network);
        let line = founder::none_held(&keys);
        assert!(line.contains("placeholder") && line.contains(name) && line.contains("none can be made"), "{line}");
        assert!(line.contains("beyond your node's word"), "{line}");
        let w = wallet(&format!("none-{name}"), network);
        let mut held = Held::load(&w.path, &keys);
        assert_eq!(held, Held::default());
        assert_eq!(founder::state_lines(&held, &keys, &w.store, None), vec![line.clone()]);
        let served = Served::Answer { checkpoint: localnet_cp(7, &[0x42; 32]).to_wire().unwrap(), retired: false };
        let said = founder::take_served(&mut held, &keys, served, &w.store, "this node");
        assert!(
            said.iter().any(|l| l.contains("served a checkpoint that does not verify against the founder key compiled into this wallet")),
            "{said:?}"
        );
        assert!(said.contains(&line), "a refusal on {name} says why none can be made (review P7): {said:?}");
        assert_eq!(held.record, None, "nothing taken");
        assert_eq!(held.pin(&keys), None, "the scan goes on unchanged");
        assert!(!founder::sidecar_path(&w.path).exists());
    }
}

/// **8.** Lets through: an older checkpoint replacing a newer one (a node serving an old checkpoint would loosen what binds), or a record that grows.
#[test]
fn story_21_31_the_newest_checkpoint_is_kept_and_an_older_one_never_replaces_it() {
    let keys = localnet_keys();
    let w = wallet("newest", Network::LocalNet);
    let mut held = Held::default();
    assert!(matches!(held.offer(&keys, &localnet_cp(7, &[7; 32]), 0), Offer::Taken { height: 7, binding: true, replaced: None }));
    assert_eq!(held.offer(&keys, &localnet_cp(5, &[5; 32]), 0), Offer::Older { offered: 5, held: 7 });
    assert_eq!(held.record.as_ref().unwrap().checkpoint.height, 7);
    assert!(matches!(held.offer(&keys, &localnet_cp(9, &[9; 32]), 0), Offer::Taken { height: 9, replaced: Some(7), .. }));
    assert_eq!(held.offer(&keys, &localnet_cp(9, &[9; 32]), 0), Offer::Same);
    assert_eq!(held.offer(&keys, &localnet_cp(7, &[7; 32]), 0), Offer::Older { offered: 7, held: 9 });
    held.save(&w.path).unwrap();
    let bytes = std::fs::read(founder::sidecar_path(&w.path)).unwrap();
    assert_eq!(bytes.len(), 10 + 8_025, "one record");
    let loaded = Held::load(&w.path, &keys);
    assert_eq!(loaded.record.unwrap().checkpoint.block_hash, [9; 32]);
}

/// **9.** Lets through: a founder key that signed two histories going unnoticed (the wallet silently taking the second, or scanning on).
#[test]
fn story_21_31_two_checkpoints_at_one_height_that_disagree_stop_the_scan_and_say_so() {
    let keys = localnet_keys();
    let mut w = wallet("conflict", Network::LocalNet);
    let mut chain = Chain::new(20, "main");
    let (a, b) = (chain.hash(7), [0xbb; 32]);
    let mut held = Held::default();
    assert!(matches!(held.offer(&keys, &localnet_cp(7, &a), 0), Offer::Taken { .. }));
    assert_eq!(held.offer(&keys, &localnet_cp(7, &b), 0), Offer::Conflict { height: 7, held: a, offered: b });
    assert_eq!(held.record.as_ref().unwrap().checkpoint.block_hash, a, "the first is kept");
    held.save(&w.path).unwrap();
    let held = Held::load(&w.path, &keys);
    assert_eq!(held.conflict, Some(b), "the conflict survives a restart");
    // Every later offer says the conflict again, a newer one included.
    let mut again = held.clone();
    assert!(matches!(again.offer(&keys, &localnet_cp(9, &chain.hash(9)), 0), Offer::Conflict { height: 7, .. }));
    let err = w.scan(&mut chain, &held, &keys).unwrap_err();
    assert!(matches!(err.error, ScanError::CheckpointConflict { height: 7, held: x, offered: y, .. } if x == a && y == b), "{}", err.error);
    let text = err.error.to_string();
    assert!(text.contains(&hex(&a)) && text.contains(&hex(&b)) && text.contains("checkpoint clear --yes"), "{text}");
    assert_eq!(w.store.last_scanned_height(), 0, "nothing scanned");
    assert!(founder::show_lines(&held, &keys, &w.store).iter().any(|l| l.contains(&hex(&b))), "show repeats it");
    assert!(Held::clear(&w.path).unwrap());
    let freed = Held::load(&w.path, &keys);
    assert_eq!(freed, Held::default());
    w.scan(&mut chain, &freed, &keys).unwrap();
    assert_eq!(w.store.last_scanned_height(), 20);
}

/// **10.** Lets through: a scan that stores a chain whose block at a binding checkpoint's height is not the checkpoint's, or stores that block before refusing.
#[test]
fn story_21_31_a_chain_that_does_not_hold_the_checkpoints_block_is_refused_and_nothing_is_stored() {
    let keys = localnet_keys();
    let mut chain = Chain::new(300, "rig");
    let mut w = wallet("contradicted", Network::LocalNet);
    let mut held = Held::default();
    assert!(matches!(held.offer(&keys, &localnet_cp(7, &[0xee; 32]), 0), Offer::Taken { binding: true, .. }));
    let err = w.scan(&mut chain, &held, &keys).unwrap_err();
    assert!(
        matches!(err.error, ScanError::CheckpointContradicted { height: 7, vouched, served: Some(s), published: true, at: founder::Contradiction::Scanning } if vouched == [0xee; 32] && s == chain.hash(7)),
        "{}",
        err.error
    );
    assert_eq!(w.store.last_scanned_height(), 6);
    assert_eq!(w.store.block_hash(7), None, "nothing of block 7 stored");
    assert!(err.error.to_string().contains("Nothing from block 7 on was stored"), "{}", err.error);

    let mut w = wallet("contradicted-right", Network::LocalNet);
    let mut held = Held::default();
    assert!(matches!(held.offer(&keys, &localnet_cp(7, &chain.hash(7)), 0), Offer::Taken { binding: true, .. }));
    let report = w.scan(&mut chain, &held, &keys).unwrap();
    assert_eq!(w.store.last_scanned_height(), 300);
    assert_eq!(report.checkpoint_served, Some((7, chain.hash(7))));
    let lines = founder::state_lines(&held, &keys, &w.store, Some(&report));
    assert_eq!(lines, vec!["Signed with LocalNet's published key (anyone can sign for it) up to block 7.".to_string()]);
}

/// **11.** Lets through: a node rolling the wallet back below a binding checkpoint it has scanned past (an invented history from below the checkpoint).
#[test]
fn story_21_31_a_reorganisation_below_a_binding_checkpoint_is_refused() {
    let keys = localnet_keys();
    let mut chain = Chain::new(40, "main");
    let mut w = wallet("reorg", Network::LocalNet);
    w.scan(&mut chain, &Held::default(), &keys).unwrap();
    let mut held = Held::default();
    assert!(matches!(held.offer(&keys, &localnet_cp(30, &chain.hash(30)), 40), Offer::Taken { binding: true, .. }));
    let mut below = chain.fork(25, 50, "below");
    let err = w.scan(&mut below, &held, &keys).unwrap_err();
    assert!(
        matches!(err.error, ScanError::CheckpointContradicted { height: 30, served: Some(s), at: founder::Contradiction::Fork, .. } if s == below.hash(30)),
        "{}",
        err.error
    );
    // The words say the wallet stayed on its chain, not that nothing was stored (review, 2026-12-11).
    assert!(err.error.to_string().contains("stays on the chain it scanned"), "{}", err.error);
    assert_eq!(w.store.last_scanned_height(), 40, "the store unchanged");
    assert_eq!(w.store.block_hash(30), Some(chain.hash(30)));
    assert_eq!(w.store.block_hash(40), Some(chain.hash(40)));
    let mut above = chain.fork(35, 50, "above");
    let report = w.scan(&mut above, &held, &keys).unwrap();
    assert_eq!(report.rolled_back_to, Some(35), "a fork above the checkpoint is followed as before");
    assert_eq!(w.store.last_scanned_height(), 50);
    assert_eq!(w.store.block_hash(36), Some(above.hash(36)));
}

/// **12.** Lets through: a wallet whose retirement height drifts from the node's, a checkpoint taken after it that binds, or a binding one that stops binding.
#[test]
fn story_21_31_after_the_retirement_height_a_new_checkpoint_is_advisory_and_binds_nothing() {
    assert_eq!(R_B, 7_650_100);
    let retirement = repo_file("node/base_layer/core/src/chain_storage/agc_state/retirement.rs");
    assert!(retirement.contains("block 7,650,100 on every network"), "the node's retirement.rs names R_b");
    let pinned = repo_file("node/base_layer/core/src/chain_storage/agc_state/tests/story_4_4.rs");
    assert!(pinned.contains("assert_eq!(at(7_650_100).r_b, Some(7_650_100)"), "the node's test pins R_b at the wallet's figure");
    let constants = repo_file("node/base_layer/transaction_components/src/consensus/consensus_constants.rs");
    for n in ["MAINNET", "TESTNET", "LOCALNET"] {
        assert!(
            constants.contains(&format!("pub const AGC_CHECKPOINT_RETIREMENT_H_{n}: u64 = u64::MAX;")),
            "R_a cannot fire on {n}; the day it can, the wallet's R_b-alone rule binds longer than nodes (the ledger entry of Story 21.31)"
        );
    }
    let keys = localnet_keys();
    let mut chain = Chain::new(20, "main");
    let mut w = wallet("advisory", Network::LocalNet);
    w.scan(&mut chain, &Held::default(), &keys).unwrap();
    // Taken at a tip at R_b: advisory. A contradicting chain is said, not refused.
    let mut advisory = Held::default();
    assert!(matches!(advisory.offer(&keys, &localnet_cp(7, &[0xee; 32]), R_B), Offer::Taken { binding: false, .. }));
    assert!(matches!(Held::default().offer(&keys, &localnet_cp(7, &[0xee; 32]), R_B - 1), Offer::Taken { binding: true, .. }));
    let mut longer = chain.clone().extended(25, "main");
    let report = w.scan(&mut longer, &advisory, &keys).unwrap();
    let lines = founder::state_lines(&advisory, &keys, &w.store, Some(&report));
    assert_eq!(lines, vec![founder::advisory(KeyKind::Published, 7, false)]);
    assert!(lines[0].contains("does NOT agree") && lines[0].contains("7,650,100") && lines[0].contains("binds nothing"));
    // Under LocalNet's published key the advisory sentence never says "The founder signed" (review P9).
    assert!(!lines[0].contains("founder signed") && lines[0].contains("published key"), "{}", lines[0]);
    assert!(founder::advisory(KeyKind::Real, 7, true).starts_with("The founder signed a checkpoint at block 7"));
    // A checkpoint for a block at or above R_b is advisory even for a fresh wallet (review P2).
    assert!(!founder::binds(0, R_B) && founder::binds(0, R_B - 1) && !founder::binds(R_B, 7));
    assert!(matches!(Held::default().offer(&keys, &localnet_cp(R_B, &[1; 32]), 0), Offer::Taken { height: R_B, binding: false, .. }));
    // One taken before keeps binding after: offered again at a tip past R_b, it is the same record, still binding.
    let mut binding = Held::default();
    assert!(matches!(binding.offer(&keys, &localnet_cp(7, &[0xee; 32]), 0), Offer::Taken { binding: true, .. }));
    assert_eq!(binding.offer(&keys, &localnet_cp(7, &[0xee; 32]), R_B + 10), Offer::Same);
    assert!(binding.record.as_ref().unwrap().binding);
    // A NEWER checkpoint that would be advisory never replaces the binding one (review P1): the binding record stays, nothing of the newer one is kept.
    assert_eq!(
        binding.offer(&keys, &localnet_cp(9, &longer.hash(9)), R_B),
        Offer::AdvisoryNotKept { height: 9, block_hash: longer.hash(9), held: 7 }
    );
    assert_eq!(binding.record.as_ref().unwrap().checkpoint.height, 7);
    assert!(binding.record.as_ref().unwrap().binding);
    let mut via_lines = binding.clone();
    let said = founder::offer_lines(&mut via_lines, &keys, &localnet_cp(R_B, &[2; 32]), &w.store, "The file holds");
    assert_eq!(via_lines, binding, "offered at height R_b to a wallet below it: advisory, and the binding record stays");
    assert!(said.iter().any(|l| l.contains("binds nothing") && l.contains("stays")), "{said:?}");
    let mut fresh = wallet("advisory-binding", Network::LocalNet);
    let err = fresh.scan(&mut longer, &binding, &keys).unwrap_err();
    assert!(matches!(err.error, ScanError::CheckpointContradicted { height: 7, .. }), "{}", err.error);
}

/// **13.** Lets through: a wallet claiming a checkpoint for a block it scanned before holding it, and no longer keeps (it never compared the two).
#[test]
fn story_21_31_a_checkpoint_scanned_past_before_it_was_held_is_said_unchecked() {
    let keys = localnet_keys();
    let tip = REORG_WINDOW + 100;
    let mut chain = Chain::new(tip, "long");
    let mut w = wallet("unchecked", Network::LocalNet);
    w.scan(&mut chain, &Held::default(), &keys).unwrap();
    assert_eq!(w.store.block_hash(7), None, "block 7 is outside the window the wallet keeps");
    let mut held = Held::default();
    let said = founder::offer_lines(&mut held, &keys, &localnet_cp(7, &chain.hash(7)), &w.store, "The file holds");
    assert!(said.iter().any(|l| *l == founder::unchecked(7)), "{said:?}");
    let lines = founder::state_lines(&held, &keys, &w.store, None);
    assert_eq!(lines, vec![founder::unchecked(7)]);
    assert!(founder::unchecked(7).contains("cannot check it; `rescan` checks it"));
    // An ADVISORY record whose block was scanned after it was taken, and is no longer kept, is never said "scanned before it held" (review, 2026-12-11).
    let advisory = Held { record: Some(founder::Record { binding: false, taken_at_tip: 0, checkpoint: localnet_cp(7, &chain.hash(7)) }), ..Held::default() };
    assert_eq!(founder::state_lines(&advisory, &keys, &w.store, None), vec![founder::advisory_unknown(KeyKind::Published, 7)]);
    // `rescan` checks it.
    w.store.rescan(1).unwrap();
    assert!(held.follow_store(&w.store));
    let report = w.scan(&mut chain, &held, &keys).unwrap();
    assert_eq!(founder::state_lines(&held, &keys, &w.store, Some(&report)), vec![founder::vouched(KeyKind::Published, 7)]);
}

/// **14.** Lets through: a record on disk believed without a check (another local user's edit, another network's or chain's checkpoint).
#[test]
fn story_21_31_the_record_survives_a_restart_and_is_verified_again_on_load() {
    let keys = localnet_keys();
    let w = wallet("record", Network::LocalNet);
    let mut held = Held::default();
    held.offer(&keys, &localnet_cp(7, &[7; 32]), 3);
    held.save(&w.path).unwrap();
    let loaded = Held::load(&w.path, &keys);
    assert_eq!((loaded.record.as_ref(), loaded.conflict, loaded.ignored.as_ref()), (held.record.as_ref(), None, None));
    let path = founder::sidecar_path(&w.path);
    assert_eq!(path.file_name().unwrap(), "w.agcw.founder");
    let good = std::fs::read(&path).unwrap();
    let mut bent = good.clone();
    bent[10 + 41 + 64 + 200] ^= 0x01;
    std::fs::write(&path, &bent).unwrap();
    let ignored = Held::load(&w.path, &keys);
    assert_eq!(ignored.record, None);
    assert!(ignored.ignored.as_deref().is_some_and(|s| s.contains("was ignored and left as it is")), "{ignored:?}");
    assert_eq!(std::fs::read(&path).unwrap(), bent, "the file is left as found");
    // Review P5: `checkpoint add` says the ignored sentence and never saves over the file; nor does a scan's pass that takes one from a node.
    let said = founder::add_lines(&w.path, &keys, &localnet_cp(9, &[9; 32]), &w.store);
    assert!(said[0].contains("was ignored and left as it is") && said.iter().any(|l| l.contains("held for this command only")), "{said:?}");
    assert_eq!(std::fs::read(&path).unwrap(), bent, "`checkpoint add` left the file as found");
    let ask = || Served::Answer { checkpoint: localnet_cp(9, &[9; 32]).to_wire().unwrap(), retired: false };
    let pass = founder::Pass::before_scan(&w.store, Network::LocalNet, Some(&ask as &dyn Fn() -> Served), "your node");
    assert_eq!(pass.pin().map(|p| p.height), Some(9), "held for this command");
    assert_eq!(std::fs::read(&path).unwrap(), bent, "a scan's pass left the file as found");
    std::fs::write(&path, &good).unwrap();
    let other_chain = FounderKeys::with_keys(Network::LocalNet, [0x5a; 32], vec![LOCALNET_KEY], 1);
    assert_eq!(Held::load(&w.path, &other_chain).record, None, "another chain's genesis");
    assert_eq!(Held::load(&w.path, &FounderKeys::for_network(Network::MainNet)).record, None, "another network");
    let mut truncated = good.clone();
    truncated.truncate(100);
    std::fs::write(&path, &truncated).unwrap();
    assert!(Held::load(&w.path, &keys).ignored.is_some());
    let mut versioned = good.clone();
    versioned[0] = 2;
    std::fs::write(&path, &versioned).unwrap();
    assert!(Held::load(&w.path, &keys).ignored.is_some());
}

/// **12b (review P12).** Lets through: `route`'s one scan (`founder::Pass`) not writing the record a node served, not saying what it holds, or not holding the chain
/// to a binding record on disk; and the second node's copy (`Pass::with_record`, the original wallet's record, never written) scanned with no pin (review P3).
/// Not covered through `tests/hostile_node.rs`'s gRPC rig: that target is out of every mutation scope and about 100 s a run, and `route::scan_node_with` adds only
/// the transport around this same `Pass`; the CLI leg is the ten-node one (the AGC-16.ten_node waiver).
#[test]
fn story_21_31_one_scan_through_pass_writes_the_record_and_holds_the_chain_to_it() {
    let keys = localnet_keys();
    let mut chain = Chain::new(20, "main");
    let mut w = wallet("pass", Network::LocalNet);
    let served = localnet_cp(7, &chain.hash(7)).to_wire().unwrap();
    let ask = || Served::Answer { checkpoint: served.clone(), retired: false };
    let pass = founder::Pass::before_scan(&w.store, Network::LocalNet, Some(&ask as &dyn Fn() -> Served), "your node");
    assert!(founder::sidecar_path(&w.path).exists(), "the record a node served is written beside the wallet");
    let pin = pass.pin();
    assert!(pin.is_some_and(|p| p.binding && p.height == 7));
    let scanned = sync_pinned(&mut w.store, &w.key, &mut chain, &mut w.h, pin);
    let report = pass.after_scan(scanned, &w.store).unwrap();
    assert!(report.founder.iter().any(|l| l.contains("a founder checkpoint at block 7") && l.contains("now holds it")), "{:?}", report.founder);
    assert!(report.founder.iter().any(|l| l == "Signed with LocalNet's published key (anyone can sign for it) up to block 7."), "{:?}", report.founder);
    assert_eq!(Held::load(&w.path, &keys).record.map(|r| r.checkpoint.block_hash), Some(chain.hash(7)));

    // A binding record on disk that the chain contradicts: the scan through `Pass`'s pin stops at block 7 and stores nothing of it.
    let mut v = wallet("pass-contradicted", Network::LocalNet);
    let mut held = Held::default();
    held.offer(&keys, &localnet_cp(7, &[0xee; 32]), 0);
    held.save(&v.path).unwrap();
    let on_disk = std::fs::read(founder::sidecar_path(&v.path)).unwrap();
    let pass = founder::Pass::before_scan(&v.store, Network::LocalNet, None, "your node");
    let scanned = sync_pinned(&mut v.store, &v.key, &mut chain, &mut v.h, pass.pin());
    let err = pass.after_scan(scanned, &v.store).unwrap_err();
    assert!(matches!(err.error, ScanError::CheckpointContradicted { height: 7, .. }), "{}", err.error);
    assert_eq!(v.store.last_scanned_height(), 6);
    assert_eq!(v.store.block_hash(7), None);

    // The second node's COPY (another file, no record beside it) is held to the ORIGINAL wallet's record, which its scan never writes.
    let mut copy = wallet("pass-copy", Network::LocalNet);
    assert!(!founder::sidecar_path(&copy.path).exists());
    let pass = founder::Pass::with_record(&copy.store, Network::LocalNet, None, "your second node", &v.path, false);
    let scanned = sync_pinned(&mut copy.store, &copy.key, &mut chain, &mut copy.h, pass.pin());
    assert!(matches!(pass.after_scan(scanned, &copy.store).unwrap_err().error, ScanError::CheckpointContradicted { height: 7, .. }));
    assert_eq!(copy.store.last_scanned_height(), 6);
    assert!(!founder::sidecar_path(&copy.path).exists(), "nothing written beside the copy");
    assert_eq!(std::fs::read(founder::sidecar_path(&v.path)).unwrap(), on_disk, "the original's record unchanged");
}

// ---- 16-17: a lying node, the words ---------------------------------------------------------------------------------------------------------------------

/// **16.** Lets through: any hostile answer of the lying node (`checkpoint-other-block`, `checkpoint-bad-signature`, `checkpoint-over-long`, `drop-checkpoint`)
/// or an older one changing a held record.
#[test]
fn story_21_31_a_node_that_lies_about_the_checkpoint_is_refused_by_the_wallet() {
    let keys = localnet_keys();
    let w = wallet("liar", Network::LocalNet);
    let mut held = Held::default();
    held.offer(&keys, &localnet_cp(9, &[9; 32]), 0);
    let before = held.clone();
    let honest = localnet_cp(9, &[9; 32]).to_wire().unwrap();
    // The lying node's bends (`node/applications/agc_node/src/lying_node.rs`), done here to the same bytes.
    let mut other_block = honest.clone();
    other_block[8..40].iter_mut().for_each(|b| *b ^= 0xff);
    let mut bad_signature = honest.clone();
    bad_signature[41 + 64] ^= 0x01;
    let mut over_long = honest.clone();
    over_long.resize(31_978, 0);
    let older = localnet_cp(5, &[5; 32]).to_wire().unwrap();
    for (what, served) in [
        ("another block", Served::Answer { checkpoint: other_block, retired: false }),
        ("a bad signature", Served::Answer { checkpoint: bad_signature, retired: false }),
        ("an over-long field", Served::Answer { checkpoint: over_long, retired: false }),
        ("an older one", Served::Answer { checkpoint: older, retired: false }),
        ("an empty one", Served::Answer { checkpoint: vec![], retired: false }),
        ("the route dropped", Served::NotOffered),
        ("a failed read", Served::Failed("the node did not answer".into())),
    ] {
        let said = founder::take_served(&mut held, &keys, served, &w.store, "your node");
        assert_eq!(held, before, "{what}: {said:?}");
        assert!(!said.is_empty(), "{what}: something is said");
    }
}

/// The string literals of a Rust source, roughly: the text between pairs of `"` on lines that are not comments.
fn literals(source: &str) -> Vec<String> {
    source
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .flat_map(|l| l.split('"').skip(1).step_by(2).map(str::to_string).collect::<Vec<_>>())
        .collect()
}

/// **17.** Lets through: words that claim more than the check (a "vouched for" without what a stolen key could do; "verified", "safe", "confirmed", "trusted",
/// "hides"), or docs that drop the sentence.
#[test]
fn story_21_31_the_words_say_what_a_stolen_key_could_do() {
    let stolen = "This wallet checks no proof of work: a stolen founder key could vouch for an invented chain, and this wallet would call it vouched for.";
    assert_eq!(founder::STOLEN_KEY, stolen);
    let source = include_str!("../src/founder.rs");
    for doc in [include_str!("../../docs/wallet/wallet-ux.md"), include_str!("../../docs/research/wallet-checks-headers-and-work-research-note.md"), include_str!("../README.md")] {
        assert!(doc.contains(stolen), "every document of the story carries the sentence");
    }
    for lit in literals(source) {
        let lower = lit.to_lowercase();
        for word in ["verified", "safe", "confirmed", "trusted", "hides"] {
            assert!(!lower.split(|c: char| !c.is_alphanumeric()).any(|w| w == word), "{word:?} in {lit:?}");
        }
    }
    // A REAL key set (a test key, neither published nor a placeholder): "vouched for" always comes with the stolen-key sentence.
    let signer = other_signer();
    let keys = FounderKeys::with_keys(Network::LocalNet, localnet_genesis(), vec![signer.public()], 1);
    assert_eq!(keys.kind, KeyKind::Real);
    let mut chain = Chain::new(12, "main");
    let mut w = wallet("words", Network::LocalNet);
    let mut held = Held::default();
    assert!(matches!(held.offer(&keys, &signer.checkpoint(Network::LocalNet, &keys.genesis, 7, &chain.hash(7)), 0), Offer::Taken { .. }));
    let report = w.scan(&mut chain, &held, &keys).unwrap();
    let lines = founder::state_lines(&held, &keys, &w.store, Some(&report));
    // The rig serves no header (`ChainSource::block_header`'s default), so the hash at block 7 is the node's word, and the words say so (review, 2026-12-11).
    assert!(report.checkpoint_header_unchecked);
    assert_eq!(lines, vec![format!("Vouched for by the founder's key up to block 7. {stolen}"), founder::header_unchecked(7)]);
    let show = founder::show_lines(&held, &keys, &w.store);
    assert!(show.iter().any(|l| l.contains("7,650,100") && l.contains("advisory")), "show adds the retirement sentence: {show:?}");
    assert!(show.iter().any(|l| l == stolen) && show.iter().any(|l| l.contains("half of the work")), "{show:?}");
    // LocalNet's published key never says "vouched for".
    let published = founder::vouched(KeyKind::Published, 7);
    assert!(!published.contains("ouched") && published.contains("published key"), "{published}");
    // The MainNet sentence says "placeholder".
    assert!(founder::none_held(&FounderKeys::for_network(Network::MainNet)).contains("placeholder"));
}

// ---- review, 2026-12-11: the transport, the wire layout, the second node, the commands ------------------------------------------------------------------

#[path = "common/stub.rs"]
mod stub;

/// The node's `GetAgcFounderCheckpointResponse`, numbered as `base_node.proto` numbers it (the transport test holds the numbers to the proto's text).
#[derive(Clone, PartialEq, prost::Message)]
struct NodeFounderCheckpoint {
    #[prost(bytes = "vec", tag = "1")]
    checkpoint: Vec<u8>,
    #[prost(bool, tag = "2")]
    retired: bool,
}

/// Lets through: a wallet whose own prost messages for the route are not the node's (every real answer then fails to decode, and the wallet never takes a
/// checkpoint from its node), or a closed route (`UNIMPLEMENTED`, `PERMISSION_DENIED`) said as a failed read instead of "serves none".
#[test]
fn story_21_31_the_transport_reads_the_nodes_answer_and_a_closed_route_serves_none() {
    use prost::Message as _;
    use wallet::grpc::GrpcTransport;
    use wallet::submit::TransportError;
    let proto = repo_file("node/applications/minotari_app_grpc/proto/base_node.proto");
    let at = proto.find("message GetAgcFounderCheckpointResponse {").expect("the node's response message");
    let body = &proto[at..at + proto[at..].find('}').unwrap()];
    assert!(body.contains("bytes checkpoint = 1;") && body.contains("bool retired = 2;"), "{body}");
    assert!(proto.contains("message GetAgcFounderCheckpointRequest {}"), "the request is empty");

    let wire = localnet_cp(7, &[7; 32]).to_wire().unwrap();
    let answer = NodeFounderCheckpoint { checkpoint: wire.clone(), retired: true }.encode_to_vec();
    let asked: std::sync::Arc<Mutex<Vec<(String, Vec<u8>)>>> = Default::default();
    let log = asked.clone();
    let t = GrpcTransport::scripted(Box::new(move |path: &str, body: &[u8]| -> Result<Vec<u8>, TransportError> {
        log.lock().unwrap().push((path.to_string(), body.to_vec()));
        Ok(answer.clone())
    }));
    assert_eq!(t.founder_checkpoint(), Served::Answer { checkpoint: wire, retired: true });
    assert_eq!(*asked.lock().unwrap(), vec![("/tari.rpc.BaseNode/GetAgcFounderCheckpoint".to_string(), Vec::new())], "one EMPTY request");
    for (code, not_offered) in [(tonic::Code::Unimplemented, true), (tonic::Code::PermissionDenied, true), (tonic::Code::Unavailable, false)] {
        let t = GrpcTransport::scripted(Box::new(move |_: &str, _: &[u8]| -> Result<Vec<u8>, TransportError> { Err(TransportError::Unreachable(format!("closed ({code})"))) }));
        let served = t.founder_checkpoint();
        assert_eq!(served == Served::NotOffered, not_offered, "{code:?}: {served:?}");
        if !not_offered {
            assert!(matches!(served, Served::Failed(ref m) if m.contains("closed")), "{served:?}");
        }
    }
}

/// Lets through: a wallet wire layout that differs from the node's (the order of key and signature, the width of a field): every wallet test round-trips its
/// own bytes, so only a table both sides hold catches it. The node's test `story_21_31_the_wire_layout_is_the_nodes_byte_for_byte` holds the same line.
#[test]
fn story_21_31_the_wire_layout_is_the_nodes_byte_for_byte() {
    let table = repo_file("wallet/tests/data/checkpoint_wire.txt");
    let want = table.lines().find_map(|l| l.strip_prefix("sha256 ")).expect("the sha256 line").trim().to_string();
    let cp = Checkpoint {
        height: 7,
        block_hash: [0x42; 32],
        signatures: vec![
            Signature { key: [0x11; 64], signature: Box::new([0x22; 7_920]) },
            Signature { key: [0x33; 64], signature: Box::new([0x44; 7_920]) },
        ],
    };
    let wire = cp.to_wire().unwrap();
    assert_eq!(wire.len(), 41 + 2 * 7_984);
    assert_eq!(hex(Sha256::digest(&wire).as_slice()), want);
    assert_eq!(Checkpoint::from_wire(&wire).unwrap(), cp);
}

/// Lets through: a second node's checkpoint taken, or a lying second node's said as real (no signature check, a genesis checkpoint), or the words mislabelling
/// newer and older.
#[test]
fn story_21_31_the_second_nodes_checkpoint_is_said_and_never_taken() {
    let keys = localnet_keys();
    let mut held = Held::default();
    assert!(matches!(held.offer(&keys, &localnet_cp(9, &[9; 32]), 0), Offer::Taken { .. }));
    let before = held.clone();
    let say = |served: Served| founder::second_node_line(&held, &keys, "Your second node", served);
    let wire = |h: u64, b: &Field| Served::Answer { checkpoint: localnet_cp(h, b).to_wire().unwrap(), retired: false };
    assert!(say(wire(9, &[9; 32])).contains("serves the founder checkpoint this wallet holds (block 9)"));
    assert!(say(wire(12, &[1; 32])).contains("NEWER founder checkpoint (block 12)"));
    assert!(say(wire(5, &[1; 32])).contains("older founder checkpoint (block 5)"));
    assert!(say(wire(9, &[1; 32])).contains("two different blocks at block 9"));
    let mut bad = localnet_cp(12, &[1; 32]).to_wire().unwrap();
    bad[41 + 64] ^= 0x01;
    assert!(say(Served::Answer { checkpoint: bad, retired: false }).contains("does not verify"));
    let genesis = say(wire(0, &[1; 32]));
    assert!(genesis.contains("does not verify") && genesis.contains("nothing of it was taken"), "{genesis}");
    assert!(say(Served::NotOffered).contains("serves no founder checkpoint"));
    assert_eq!(held, before, "nothing of a second node's answer is taken");
}

/// Lets through: a record whose conflict names the held block itself believed (every scan stopped, the same hash printed twice), or a contradiction found in
/// what this wallet already stores said as "nothing was stored" with no way out.
#[test]
fn story_21_31_a_record_naming_its_own_block_as_the_conflict_is_ignored_and_the_words_say_where() {
    let keys = localnet_keys();
    let mut held = Held::default();
    assert!(matches!(held.offer(&keys, &localnet_cp(7, &[7; 32]), 0), Offer::Taken { .. }));
    held.conflict = Some([7; 32]);
    assert!(Held::from_bytes(&held.to_bytes()).is_err(), "a conflict with the held block itself");
    held.conflict = Some([8; 32]);
    assert!(Held::from_bytes(&held.to_bytes()).is_ok(), "a conflict with another block");

    let stored = founder::contradicted(7, &[7; 32], Some(&[8; 32]), true, founder::Contradiction::StoredBefore);
    assert!(stored.contains("already holds another block at block 7") && stored.contains("rescan --from 7"), "{stored}");
    assert!(!stored.contains("Nothing from block 7 on was stored"), "{stored}");
    let fork = founder::contradicted(30, &[7; 32], Some(&[8; 32]), false, founder::Contradiction::Fork);
    assert!(fork.contains("stays on the chain it scanned") && !fork.contains("Nothing from block"), "{fork}");
    // The words of the advisory record whose block is no longer kept: agreement is not known, and never "the founder signed" under LocalNet's key.
    let unknown = founder::advisory_unknown(KeyKind::Published, 7);
    assert!(unknown.contains("cannot say whether") && unknown.contains("binds nothing") && !unknown.contains("founder signed"), "{unknown}");
}

/// A loopback node for the CLI: `chain`'s blocks, all empty, and `checkpoint` on `GetAgcFounderCheckpoint`; every method asked is logged, in order.
fn cli_node(chain: Chain, checkpoint: Vec<u8>) -> (String, std::sync::Arc<Mutex<Vec<String>>>) {
    use prost::Message as _;
    let log: std::sync::Arc<Mutex<Vec<String>>> = Default::default();
    let seen = log.clone();
    let mut h = Hasher::new().unwrap();
    let root = stub::hand_root(&mut h, &[agc_constants::agc_network_leaf(Network::LocalNet)]);
    let tip = chain.hashes.len() as u64;
    let hash_at = move |k: u64| if k == 0 { wallet::chain::genesis_id(Network::LocalNet).to_vec() } else { chain.hash(k).to_vec() };
    let handler: stub::Handler = std::sync::Arc::new(move |name: &str, bytes: &[u8]| {
        seen.lock().unwrap().push(name.to_string());
        match name {
            "GetAgcFounderCheckpoint" => Ok(NodeFounderCheckpoint { checkpoint: checkpoint.clone(), retired: false }.encode_to_vec()),
            "GetAgcPublicNotes" => {
                let r = stub::PubReq::decode(bytes).unwrap();
                let blocks = (r.start.max(1)..r.end.min(tip + 1))
                    .map(|k| stub::PubBlock {
                        height: k,
                        hash: hash_at(k),
                        prev_hash: hash_at(k - 1),
                        epoch: wallet::view::epoch_of_height(Network::LocalNet, k),
                        first_index: 1,
                        output_count: 0,
                        notes: vec![],
                    })
                    .collect();
                Ok(stub::PubResp { tip_height: tip, tip_hash: hash_at(tip), max_range: 128, blocks, tip_note_root: root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" => {
                let r = stub::PubReq::decode(bytes).unwrap();
                // As `tests/cli_send.rs`'s stub answers it.
                let blocks: Vec<stub::EncBlock> = (r.start..r.end.min(tip + 1))
                    .map(|k| stub::EncBlock { height: k, hash: hash_at(k), first_index: 1, output_count: 0, ..Default::default() })
                    .collect();
                let next_height = r.start + blocks.len() as u64;
                Ok(stub::EncResp { tip_height: tip, tip_hash: hash_at(tip), max_range: 32, max_outputs: 1 << 20, blocks, next_height }.encode_to_vec())
            },
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    });
    (stub::serve(handler), log)
}

/// A LocalNet wallet file (passphrase `pw`) no process holds open.
fn cli_wallet(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agc-story-21-31-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = Hasher::new().unwrap();
    let (entropy, me) = Keys::generate(Network::LocalNet, &mut h).unwrap();
    let path = dir.join("w.agcw");
    drop(Store::create(&path, "pw", Kdf::TESTING, &entropy, Network::LocalNet, me.address(), true).unwrap());
    path
}

fn cli(wallet: &Path, args: &[&str]) -> (bool, String, String) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut c = Command::new(env!("CARGO_BIN_EXE_agc-wallet"))
        .args(["--wallet", wallet.to_str().unwrap(), "--passphrase-stdin"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = c.stdin.take().unwrap().write_all(b"pw\n");
    let o = c.wait_with_output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

/// Lets through: a `scan` that no longer asks the route (or asks it after the chain), that does not write the record a node served, or whose output drops the
/// founder sentences; a `checkpoint clear` that removes the record without `--yes`; a contradicting chain whose scan does not fail the command.
#[test]
fn story_21_31_scan_asks_the_route_first_keeps_the_record_says_it_and_the_commands_hold_to_it() {
    let chain = Chain::new(12, "cli");
    let good = localnet_cp(7, &chain.hash(7)).to_wire().unwrap();
    let (addr, log) = cli_node(chain.clone(), good.clone());
    let w = cli_wallet("scan");
    let (ok, out, err) = cli(&w, &["scan", "--node", &addr, "--network", "local"]);
    assert!(ok, "{out} {err}");
    assert!(out.contains("now holds it"), "{out}");
    assert!(out.contains("Signed with LocalNet's published key (anyone can sign for it) up to block 7."), "{out}");
    assert!(founder::sidecar_path(&w).exists(), "the record the node served is written beside the wallet");
    {
        let asked = log.lock().unwrap();
        let founder_at = asked.iter().position(|m| m == "GetAgcFounderCheckpoint").expect("the route is asked");
        let chain_at = asked.iter().position(|m| m == "GetAgcPublicNotes").expect("the chain is read");
        assert!(founder_at < chain_at, "asked before the chain: {asked:?}");
        assert_eq!(asked.iter().filter(|m| *m == "GetAgcFounderCheckpoint").count(), 1, "asked once: {asked:?}");
    }

    let (ok, out, err) = cli(&w, &["checkpoint", "show", "--network", "local"]);
    assert!(ok && out.contains("Held: block 7"), "{out} {err}");
    let (ok, out, err) = cli(&w, &["checkpoint", "clear", "--network", "local"]);
    assert!(!ok && format!("{out}{err}").contains("--yes"), "{out} {err}");
    assert!(founder::sidecar_path(&w).exists(), "nothing is removed without --yes");

    // A node whose block 7 is another, serving the checkpoint of the first chain: the record binds (taken at tip 0), the scan stops at block 7, the command fails.
    let (bad_addr, _) = cli_node(chain.fork(5, 12, "other"), good);
    let w2 = cli_wallet("contradicted");
    let (ok, out, err) = cli(&w2, &["scan", "--node", &bad_addr, "--network", "local"]);
    assert!(!ok, "{out} {err}");
    assert!(format!("{out}{err}").contains("Nothing from block 7 on was stored"), "{out} {err}");

    let (ok, out, err) = cli(&w, &["checkpoint", "clear", "--yes", "--network", "local"]);
    assert!(ok && out.contains("was removed"), "{out} {err}");
    assert!(!founder::sidecar_path(&w).exists());
}
