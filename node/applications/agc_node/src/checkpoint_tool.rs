// Copyright 2026. The AggoraCoin Project
//
// Story 12.30 (D-231 §2 (4)): **the founder checkpoint signing tool's logic** (`src/bin/agc_checkpoint.rs` is its command line).
//
// ⛔ It NEVER builds a digest. The one thing it signs is `tari_core::consensus::checkpoints::checkpoint_digest`, reached through
// `sign_checkpoint` (the node's own function, which calls it), so what the tool signs is exactly what `CheckpointPolicy::verify` checks.
// `ssh-keygen -Y sign` makes SSHSIG, a different format whose signatures verify under no node, which is why this tool exists. A test
// (`the_signing_tool_uses_checkpoint_digest`) scans this file and the binary's for a second digest.
//
// ⭐ **Story 23.5 (D-844): the founder key is HYBRID** (Ed25519 and SLH-DSA, 7,920-byte signatures). It is read by
// `authority_sign::read_founder_key`: a version-2 sealed store (Story 23.6), or on LocalNet alone the clear two-secret file.
//
// ⭐ **Story 18.19 (D-828): `read_key_file` is the ONE reader of a ONE-SEED Ed25519 signing key** (`agc_sign sync`'s `k1`). On MainNet and TestNet it
// opens a passphrase-sealed key store (`key_store`) and nothing else: a clear seed file is refused by name. On LocalNet, whose keys are published or
// throwaway, it also reads an UNENCRYPTED OpenSSH Ed25519 private key or a file holding the 32-byte seed as 64 hex characters. The key never leaves
// this process, and nothing here writes it anywhere.
use std::{io::Read, path::Path};

use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_core::{
    blocks::genesis_block::agc_genesis_id,
    consensus::checkpoints::{Checkpoint, CheckpointPolicy, sign_checkpoint},
};
use zeroize::Zeroizing;

use crate::{authority_sign::FounderKeyMaterial, key_store};

/// A one-seed Ed25519 key as the tool reads it (`k1`; a founder key until Story 23.5).
#[derive(Clone, PartialEq, Eq)]
pub struct KeyMaterial {
    /// The Ed25519 seed (RFC 8032), 32 bytes, wiped when dropped.
    pub seed: Zeroizing<[u8; 32]>,
    /// The public key the file CLAIMS goes with the seed (an OpenSSH file carries it); `None` for a bare hex seed.
    pub claimed_public: Option<[u8; 32]>,
}

impl std::fmt::Debug for KeyMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The seed is never printed.
        f.debug_struct("KeyMaterial").field("seed", &"<redacted>").field("claimed_public", &self.claimed_public).finish()
    }
}

/// The most a key file may hold: an OpenSSH Ed25519 key is about 400 bytes.
const MAX_KEY_FILE_BYTES: usize = 16 * 1024;

/// **The one reader of a one-seed signing key** (Story 18.19). A sealed store is opened with the passphrase `passphrase` gives (asked for a store ONLY).
/// Anything else is a clear form: read on LocalNet alone, refused by name on every other network, whatever the command and its policy check.
pub fn read_key_file(
    network: Network,
    path: &Path,
    passphrase: &mut dyn FnMut() -> Result<Zeroizing<Vec<u8>>, String>,
) -> Result<KeyMaterial, String> {
    let at = |e: std::io::Error| format!("{}: {e}", path.display());
    // The buffer is its full size from the start: a growing one would leave copies of a seed behind.
    let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_KEY_FILE_BYTES + 1));
    std::fs::File::open(path).map_err(at)?.take(MAX_KEY_FILE_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(at)?;
    if bytes.len() > MAX_KEY_FILE_BYTES {
        return Err(format!("{} is too large to be a key", path.display()));
    }
    if key_store::is_store(&bytes) {
        // A hybrid authority key serves no second role: refused before a passphrase is asked for it.
        if key_store::version_of(&bytes) == Some(key_store::HYBRID_FORMAT_VERSION) {
            return Err(format!("{}: this store holds a hybrid authority key (version 2): it signs authority items, never a first sync", path.display()));
        }
        // Story 6.7a: a city-key SEED (version 3) signs nothing: refused by name before a passphrase is asked for it.
        if key_store::version_of(&bytes) == Some(key_store::SEED_FORMAT_VERSION) {
            return Err(format!("{}: this store is a version-3 CITY-KEY SEED: it holds the master of a network's city keys and signs nothing", path.display()));
        }
        return key_store::open(&bytes, &passphrase()?).map_err(|e| format!("{}: {e}", path.display()));
    }
    if network == Network::LocalNet {
        return parse_key_file(&bytes);
    }
    let how = "seal it with `agc_sign key-seal` and sign from the store (docs/authority-keys.md §1a)";
    Err(match parse_key_file(&bytes) {
        Ok(key) => {
            let form = if key.claimed_public.is_some() { "an unencrypted OpenSSH private key" } else { "64 hex characters of seed" };
            format!("refused on {network:?}: {} is a clear seed file ({form}): {how}", path.display())
        },
        Err(_) => format!("refused on {network:?}: {} is not a sealed key store: {how}", path.display()),
    })
}

/// PARSES the clear forms: an OpenSSH Ed25519 private key (unencrypted), or 64 hex characters of seed. ⛔ No command calls this on a key file: they
/// read through [`read_key_file`], which knows the network.
pub fn parse_key_file(contents: &[u8]) -> Result<KeyMaterial, String> {
    let text = std::str::from_utf8(contents).map_err(|_| "the key file is not text".to_string())?;
    let trimmed = text.trim();
    if trimmed.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----") {
        return parse_openssh_ed25519(trimmed);
    }
    if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut seed = Zeroizing::new([0u8; 32]);
        hex::decode_to_slice(trimmed, seed.as_mut_slice()).map_err(|e| format!("the hex seed does not decode: {e}"))?;
        return Ok(KeyMaterial { seed, claimed_public: None });
    }
    Err("the key file is neither an OpenSSH private key nor a 64-character hex seed".to_string())
}

fn parse_openssh_ed25519(pem: &str) -> Result<KeyMaterial, String> {
    let mut body = Zeroizing::new(String::with_capacity(pem.len()));
    body.extend(pem.lines().filter(|l| !l.starts_with("-----")).flat_map(|l| l.trim().chars()));
    let raw = Zeroizing::new(base64_decode(&body)?);
    let mut r = Reader { bytes: &raw };
    r.expect(b"openssh-key-v1\0").map_err(|_| "not an openssh-key-v1 file".to_string())?;
    let cipher = r.string()?;
    let kdf = r.string()?;
    if cipher != b"none" || kdf != b"none" {
        return Err("the key is passphrase-protected: decrypt a COPY of it first (`ssh-keygen -p -N '' -f <copy>`); this tool does not decrypt OpenSSH's own format. A decrypted copy is a clear key: make it only as docs/authority-keys.md §1a and §12.3 say".to_string());
    }
    let _kdf_options = r.string()?;
    let keys = r.u32()?;
    if keys != 1 {
        return Err(format!("the file holds {keys} keys; this tool reads a file of exactly one"));
    }
    let _public_blob = r.string()?;
    let private = r.string()?;
    let mut p = Reader { bytes: private };
    let (check_a, check_b) = (p.u32()?, p.u32()?);
    if check_a != check_b {
        return Err("the private section does not decode (its two check integers differ)".to_string());
    }
    let key_type = p.string()?;
    if key_type != b"ssh-ed25519" {
        return Err(format!("the key is {}, not ssh-ed25519", String::from_utf8_lossy(key_type)));
    }
    let public = p.string()?;
    let secret = p.string()?;
    let public: [u8; 32] = public.try_into().map_err(|_| "the public key is not 32 bytes".to_string())?;
    // An OpenSSH Ed25519 "private key" is the 32-byte seed followed by the 32-byte public key.
    if secret.len() != 64 || secret[32..] != public {
        return Err("the private key is not the seed followed by the public key".to_string());
    }
    let mut seed = Zeroizing::new([0u8; 32]);
    seed.copy_from_slice(&secret[..32]);
    Ok(KeyMaterial { seed, claimed_public: Some(public) })
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn expect(&mut self, prefix: &[u8]) -> Result<(), ()> {
        match self.bytes.strip_prefix(prefix) {
            Some(rest) => {
                self.bytes = rest;
                Ok(())
            },
            None => Err(()),
        }
    }

    fn u32(&mut self) -> Result<u32, String> {
        let (head, rest) = self.bytes.split_first_chunk::<4>().ok_or("the key file is cut short")?;
        self.bytes = rest;
        Ok(u32::from_be_bytes(*head))
    }

    fn string(&mut self) -> Result<&'a [u8], String> {
        let len = self.u32()? as usize;
        if len > self.bytes.len() {
            return Err("the key file is cut short".to_string());
        }
        let (head, rest) = self.bytes.split_at(len);
        self.bytes = rest;
        Ok(head)
    }
}

/// Standard base64 (RFC 4648), padding optional. A key file is the only thing it reads.
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes().take_while(|&c| c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(format!("the key file is not base64 (byte {c:#04x})")),
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).expect("masked"));
        }
    }
    Ok(out)
}

/// A checkpoint on `(height, block_hash)` signed by `key` (both halves, Story 23.5) for `network`'s chain, in its wire form (what a node's `SubmitAgcCheckpoint` and
/// `submit-checkpoint` take). With `check_policy`, a key the network's founder set does not name is refused HERE, so a mistaken key is not
/// found out at the node: pass `false` to sign a part of an m-of-n checkpoint, or on a network whose set this build does not carry.
pub fn sign_to_wire(network: Network, height: u64, block_hash: [u8; 32], key: &FounderKeyMaterial, check_policy: bool) -> Result<Vec<u8>, String> {
    let genesis = agc_genesis_id(network);
    let block_hash = FixedHash::from(block_hash);
    let signature = sign_checkpoint(network, &genesis, &key.secret(), height, &block_hash);
    let checkpoint = Checkpoint { height, block_hash, signatures: vec![signature] };
    if check_policy {
        let policy = CheckpointPolicy::for_network(network).map_err(|e| e.to_string())?;
        policy.verify(&checkpoint).map_err(|e| format!("a node on {network:?} would refuse this checkpoint: {e}"))?;
    }
    checkpoint.to_wire().map_err(|e| e.to_string())
}

/// What a checkpoint's wire bytes say, and whether `network`'s founder set would accept the signatures (the chain is not consulted: whether the
/// block is on a node's chain is the node's to judge).
pub fn describe_wire(network: Network, wire: &[u8]) -> Result<String, String> {
    let checkpoint = Checkpoint::from_wire(wire).map_err(|e| e.to_string())?;
    let policy = CheckpointPolicy::for_network(network).map_err(|e| e.to_string())?;
    let verdict = match policy.verify(&checkpoint) {
        Ok(()) => format!("the {network:?} founder key set accepts its {} signature(s)", checkpoint.signatures.len()),
        Err(e) => format!("the {network:?} founder key set REFUSES it: {e}"),
    };
    Ok(format!(
        "height {}, block {}, {} signature(s), {} bytes; {verdict}",
        checkpoint.height,
        hex::encode(checkpoint.block_hash.as_slice()),
        checkpoint.signatures.len(),
        wire.len()
    ))
}

#[cfg(test)]
mod tests {
    use phase1_math::SignatureScheme;
    use tari_core::{
        chain_storage::authority_sig::{HybridPublicKey, HybridStrict, HYBRID_SIGNATURE_BYTES},
        consensus::checkpoints::{checkpoint_digest, CheckpointPolicy},
    };

    use super::*;

    /// A worthless key made for this test with `ssh-keygen -t ed25519 -N ""`; its public half is the `.pub` below.
    const OPENSSH_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\n\
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW\n\
QyNTUxOQAAACBqE8h02S9I7o6yvYQ8RtrJ2dXsaJaqWGoVFMK6Zk1oYgAAAJjnjWXE541l\n\
xAAAAAtzc2gtZWQyNTUxOQAAACBqE8h02S9I7o6yvYQ8RtrJ2dXsaJaqWGoVFMK6Zk1oYg\n\
AAAEDo8hq/BYPLY90+Levgk2hPGVEaOhBaB3IXF5P6Rq/4N2oTyHTZL0jujrK9hDxG2snZ\n\
1exolqpYahUUwrpmTWhiAAAAEndvcnRobGVzcy10ZXN0LWtleQECAw==\n\
-----END OPENSSH PRIVATE KEY-----\n";
    /// A worthless key made for this test with a passphrase (`ssh-keygen -t ed25519 -N pw`): the tool refuses it by name.
    const ENCRYPTED_OPENSSH_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\n\
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABAZEvFPve\n\
mg3WAQLAyumTc0AAAAGAAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAII+wWymOnRk0e1HW\n\
UUMhU/Cv9gKBE7qYzoHE1q57EqRIAAAAkIDsASsAV1/LAE4GN54/TrgBv4WAdXxvsHX3TH\n\
o864ng9ekAjOqIL8ZoriamiAzX5RsLP2rQHOKnywU78lffMsT6zj+Q8AMM1Lwqoi0fBEDd\n\
hExIsS/Ds8b2Jozl+pnBujAC2Wkqe1UAphS6Tka9QXYZIiqZdIdrhrllM5GBM342QkxW/9\n\
8FrC5yw3NbxqpkzA==\n\
-----END OPENSSH PRIVATE KEY-----\n";
    /// The raw 32-byte point of that key's `.pub` line (`AAAAC3NzaC1lZDI1NTE5AAAAIGoTyHTZ...`).
    const OPENSSH_PUBLIC: &str = "6a13c874d92f48ee8eb2bd843c46dac9d9d5ec6896aa586a1514c2ba664d6862";

    #[test]
    fn story_12_30_an_openssh_ed25519_key_file_is_read_and_its_public_half_is_the_files() {
        let key = parse_key_file(OPENSSH_KEY.as_bytes()).expect("parses");
        assert_eq!(hex::encode(key.claimed_public.unwrap()), OPENSSH_PUBLIC);
        // The seed really is the key's: it makes that public key.
        assert_eq!(hex::encode(crate::authority_sign::ed25519_public_of(&key.seed)), OPENSSH_PUBLIC);
        // Debug never prints the seed.
        assert!(!format!("{key:?}").contains(&hex::encode(key.seed)));
    }

    #[test]
    fn story_12_30_a_hex_seed_file_is_read_and_anything_else_is_refused_by_name() {
        let seed = "11".repeat(32);
        let key = parse_key_file(format!("{seed}\n").as_bytes()).expect("a hex seed");
        assert_eq!((*key.seed, key.claimed_public), ([0x11; 32], None));
        for bad in ["", "hello", &"zz".repeat(32), &"11".repeat(31), &"11".repeat(33)] {
            assert!(parse_key_file(bad.as_bytes()).is_err(), "{bad:?}");
        }
        assert!(parse_key_file(&[0xff, 0xfe]).is_err());
        // A passphrase-protected key (a real one, made with `ssh-keygen -t ed25519 -N pw`) says what to do.
        let e = parse_key_file(ENCRYPTED_OPENSSH_KEY.as_bytes()).unwrap_err();
        assert!(e.contains("passphrase-protected") && e.contains("decrypt a COPY"), "{e}");
        // A damaged OpenSSH body is refused, not mis-read as a key.
        let cut = &OPENSSH_KEY[..OPENSSH_KEY.len() - 120];
        assert!(parse_key_file(cut.as_bytes()).is_err());
    }

    #[test]
    fn story_12_30_base64_decodes_with_and_without_padding() {
        assert_eq!(base64_decode("TWFu").unwrap(), b"Man");
        assert_eq!(base64_decode("TWE=").unwrap(), b"Ma");
        assert_eq!(base64_decode("TWE").unwrap(), b"Ma");
        assert_eq!(base64_decode("TQ==").unwrap(), b"M");
        assert!(base64_decode("T!E=").is_err());
    }

    /// A throwaway founder key: the worthless OpenSSH key's Ed25519 seed and fixed SLH-DSA material. Not a real key.
    fn throwaway_founder() -> FounderKeyMaterial {
        FounderKeyMaterial { ed_seed: parse_key_file(OPENSSH_KEY.as_bytes()).unwrap().seed, slh_material: Zeroizing::new([0x5A; 48]) }
    }

    /// **`the_signing_tool_uses_checkpoint_digest`** (D-231 §2 (4)). The tool's output verifies under `CheckpointPolicy::verify` for the
    /// chain it was signed for and for no other network; and a source scan finds no second digest in the tool or in the node's signing step.
    #[test]
    fn the_signing_tool_uses_checkpoint_digest() {
        let key = throwaway_founder();
        let public = key.public();
        let hash = [0x42u8; 32];
        // (1) The tool's output is a checkpoint that `CheckpointPolicy::verify` accepts, under a policy that names the key.
        let wire = sign_to_wire(Network::LocalNet, 77, hash, &key, false).expect("signs");
        assert_eq!(wire.len(), 8_025, "height 8 + hash 32 + count 1 + one signature (key 64 + signature 7,920)");
        let checkpoint = Checkpoint::from_wire(&wire).expect("the wire form decodes");
        assert_eq!((checkpoint.height, checkpoint.block_hash.as_slice()), (77, &hash[..]));
        assert_eq!(checkpoint.signatures[0].key, public);
        let policy = CheckpointPolicy::new(Network::LocalNet, vec![public], 1).unwrap();
        assert_eq!(policy.verify(&checkpoint), Ok(()));
        // It is the digest `checkpoint_digest` makes, and only that one: the signature does not verify over any other height, hash or chain.
        let genesis = agc_genesis_id(Network::LocalNet);
        let digest = checkpoint_digest(Network::LocalNet, &genesis, 77, &checkpoint.block_hash);
        let signature = &checkpoint.signatures[0].signature;
        assert!(hybrid_check(&public, &digest, signature), "the signature is over checkpoint_digest(network, genesis, height, hash)");
        let other_height = checkpoint_digest(Network::LocalNet, &genesis, 78, &checkpoint.block_hash);
        assert!(!hybrid_check(&public, &other_height, signature));
        let other_chain = checkpoint_digest(Network::TestNet, &agc_genesis_id(Network::TestNet), 77, &checkpoint.block_hash);
        assert!(!hybrid_check(&public, &other_chain, signature));

        // (2) The policy check refuses a key the network's founder set does not name, before a node has to.
        // (Without the `localnet-checkpoint-signer` feature LocalNet's compiled set is empty; with it, the set is the published key alone. Either way
        // this key is not in it.)
        let e = sign_to_wire(Network::LocalNet, 77, hash, &key, true);
        assert!(e.unwrap_err().contains("would refuse"), "a key outside the network's founder set is refused by the tool");

        // (3) The scan: neither this file nor the binary builds a digest of its own. The only signing step is `sign_checkpoint`.
        for (name, source) in [
            ("checkpoint_tool.rs", include_str!("checkpoint_tool.rs")),
            ("bin/agc_checkpoint.rs", include_str!("bin/agc_checkpoint.rs")),
        ] {
            let code = non_test_code(source);
            for forbidden in ["Sha256", "sha2", "Blake2", "Keccak", "Digest", "prefixed_hasher", "CHECKPOINT_DOMAIN", "AGC-FOUNDER-CHECKPOINT", ".sign("] {
                assert!(!code.contains(forbidden), "{name} names `{forbidden}`: the tool must not build or sign its own digest");
            }
        }
        assert!(non_test_code(include_str!("checkpoint_tool.rs")).contains("sign_checkpoint(network, &genesis, &key.secret()"));
        // And the node's one signing step reaches `checkpoint_digest` and builds no hasher of its own.
        let node = include_str!("../../../base_layer/core/src/consensus/checkpoints.rs");
        let step = node.split("pub fn sign_checkpoint(").nth(1).expect("sign_checkpoint exists").split("\n}\n").next().unwrap();
        assert!(step.contains("checkpoint_digest(network, genesis, height, block_hash)"), "{step}");
        assert_eq!(node.matches("prefixed_hasher(").count(), 1, "exactly one digest is built in checkpoints.rs: checkpoint_digest's");
    }

    /// The source without its `mod tests` block and without comment lines.
    fn non_test_code(source: &str) -> String {
        source
            .split("#[cfg(test)]\nmod tests {")
            .next()
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn hybrid_check(key: &HybridPublicKey, digest: &[u8; 32], signature: &[u8; HYBRID_SIGNATURE_BYTES]) -> bool {
        // The check `CheckpointPolicy::verify` makes (`HybridStrict`), applied to a digest this test chose.
        HybridStrict::verify(key, digest, signature)
    }
}
