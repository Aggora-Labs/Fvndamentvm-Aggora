// Copyright 2026. The AggoraCoin Project
//
// Story 23.6 (D-844): **making a hybrid authority key, and its public file** (`agc_sign keygen`; `docs/authority-keys.md` §1a).
//
// `keygen` draws the Ed25519 seed (32 bytes) and the SLH-DSA seed material (48 bytes: `SK.seed ‖ SK.prf ‖ PK.seed`) from the operating system's
// generator and from nowhere else, seals them in a version-2 store (`key_store`) and writes the public half as ONE line:
//
//   agc-hybrid-v1 <ed25519 public key, 64 hex> <slh-dsa public key, 64 hex> <role> <comment>
//
// Story 23.6a: `<role>` is `unnamed`, `foundation`, `founder` or `city` ([`KeyRole`]), sealed in the store too. Off LocalNet a key is made with a role
// and never `unnamed`. The store and the public file are synced with their directories before success is reported.
//
// The SLH-DSA public key comes from `slh-dsa`'s `slh_keygen_internal`, which the crate hides ("for KAT validation"). Judged for this use: in the pinned
// 0.2.0 it builds the key through the same private function its own random key generation calls, so with 48 fresh random bytes it IS FIPS 205
// `slh_keygen` (Algorithm 21). The version is pinned exactly; a new one is judged again.
//
// ⛔ It refuses to run while a network interface other than loopback is up, unless told otherwise. ⚠️ That is a guard against a mistake, NOT a proof of
// an air gap: it reads what the kernel reports at one moment, and says nothing of Bluetooth, serial links, another network namespace or a cable put in
// later. This file signs nothing. `[CANDIDATE]`; unaudited; nothing clears I-9.
use std::{io::Read, path::Path};

use phase1_math::{key_halves, CityPublicKey};
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use zeroize::Zeroizing;

use crate::{
    authority_sign::{usable_city_key, CityKeyMaterial},
    key_store::{self, KeyRole, SyncParent},
};

// DW-1570: `slh-dsa`'s `zeroize` feature is on, so a signing key it builds wipes its secrets when dropped. This line does not build without it.
const _: fn() = || {
    fn wiped_on_drop<T: zeroize::ZeroizeOnDrop>() {}
    wiped_on_drop::<slh_dsa::SigningKey<slh_dsa::Sha2_128s>>();
};

/// The first word of a hybrid public file.
pub const PUBLIC_FILE_TAG: &str = "agc-hybrid-v1";
/// The most bytes a public file's comment may have.
pub const MAX_COMMENT_BYTES: usize = 128;
/// The most bytes a role's word has (`foundation`).
const MAX_ROLE_BYTES: usize = 10;
/// The most bytes a public file may have: the tag, two 64-character halves, the role, the comment, four spaces and a newline.
pub const MAX_PUBLIC_FILE_BYTES: usize = PUBLIC_FILE_TAG.len() + 1 + 64 + 1 + 64 + 1 + MAX_ROLE_BYTES + 1 + MAX_COMMENT_BYTES + 1;
/// Where Linux lists its network interfaces.
pub const NETWORK_INTERFACES: &str = "/sys/class/net";

/// A hybrid public key as its file says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKeyFile {
    /// `ed25519 (32) ‖ slh-dsa (32)`.
    pub key: CityPublicKey,
    pub role: KeyRole,
    pub comment: String,
}

impl PublicKeyFile {
    /// The file's one line, without its newline.
    pub fn line(&self) -> String {
        let (ed, slh) = key_halves(&self.key);
        format!("{PUBLIC_FILE_TAG} {} {} {} {}", hex::encode(ed), hex::encode(slh), self.role.word(), self.comment)
    }

    /// What `agc_sign fingerprint` prints, on one line: the [`fingerprint`], the role and the comment.
    pub fn summary(&self) -> String {
        format!("{} {} {}", fingerprint(&self.key), self.role.word(), self.comment)
    }
}

/// A comment is 1 to [`MAX_COMMENT_BYTES`] printable ASCII characters with no space at either end: nothing in it moves a terminal or adds a line.
pub(crate) fn check_comment(comment: &str) -> Result<(), String> {
    let printable = comment.bytes().all(|b| (0x20..=0x7e).contains(&b));
    if comment.is_empty() || comment.len() > MAX_COMMENT_BYTES || !printable || comment.trim() != comment {
        return Err(format!("the comment is 1 to {MAX_COMMENT_BYTES} printable ASCII characters, with no space at either end"));
    }
    Ok(())
}

fn half(what: &str, text: &str) -> Result<[u8; 32], String> {
    let mut out = [0u8; 32];
    if text.len() != 64 || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(format!("the {what} half is not 64 lower-case hex characters"));
    }
    hex::decode_to_slice(text, &mut out).map_err(|e| format!("the {what} half does not decode: {e}"))?;
    Ok(out)
}

/// **Parses a hybrid public file**: exactly one line of the form above (one newline at its end, or none), and a key the node would admit
/// (`usable_city_key`, the node's `usable_hybrid_key`). An OpenSSH `ssh-ed25519` line is refused by name.
pub fn parse_public_file(contents: &[u8]) -> Result<PublicKeyFile, String> {
    if contents.starts_with(b"ssh-ed25519") {
        return Err("an ssh-ed25519 line holds an Ed25519 key alone, and since D-844 every authority key is hybrid (Ed25519 AND SLH-DSA-SHA2-128s): it is refused for an authority key; make a hybrid key with `agc_sign keygen`".to_string());
    }
    if contents.len() > MAX_PUBLIC_FILE_BYTES {
        return Err(format!("over {MAX_PUBLIC_FILE_BYTES} bytes: not a `{PUBLIC_FILE_TAG}` public file"));
    }
    let text = std::str::from_utf8(contents).map_err(|_| "the public file is not text".to_string())?;
    let line = text.strip_suffix('\n').unwrap_or(text);
    let mut words = line.splitn(5, ' ');
    let (Some(PUBLIC_FILE_TAG), Some(ed), Some(slh), Some(role), Some(comment)) =
        (words.next(), words.next(), words.next(), words.next(), words.next())
    else {
        return Err(format!("not a public file: the one line is `{PUBLIC_FILE_TAG} <ed25519 hex> <slh-dsa hex> <role> <comment>`"));
    };
    let role = KeyRole::parse(role)?;
    check_comment(comment)?;
    let mut key = [0u8; 64];
    key[..32].copy_from_slice(&half("Ed25519", ed)?);
    key[32..].copy_from_slice(&half("SLH-DSA", slh)?);
    usable_city_key(&key).map_err(|why| format!("not a usable hybrid key: {why}"))?;
    Ok(PublicKeyFile { key, role, comment: comment.to_string() })
}

/// [`parse_public_file`] of the file at `path`; never more than one byte past the largest such file is read.
pub fn read_public_file(path: &Path) -> Result<PublicKeyFile, String> {
    let mut bytes = Vec::with_capacity(MAX_PUBLIC_FILE_BYTES + 1);
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_PUBLIC_FILE_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    parse_public_file(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Standard base64 (RFC 4648) with no padding, as OpenSSH prints a fingerprint.
fn base64_unpadded(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut three = [0u8; 3];
        three[..chunk.len()].copy_from_slice(chunk);
        let word = u32::from_be_bytes([0, three[0], three[1], three[2]]);
        for i in 0..=chunk.len() {
            out.push(char::from(ALPHABET[((word >> (18 - 6 * i)) & 0x3f) as usize]));
        }
    }
    out
}

/// **The fingerprint of a hybrid key**: `SHA256:` and the unpadded base64 of SHA-256 over its 64 bytes (the form `docs/authority-keys.md` §0 shows).
/// ⚠️ It is NOT the `ssh-keygen -l` fingerprint of the Ed25519 half, which hashes OpenSSH's own encoding of that half alone.
pub fn fingerprint(key: &CityPublicKey) -> String {
    format!("SHA256:{}", base64_unpadded(&Sha256::digest(key)))
}

/// **Refuses a machine with a network interface up**: every entry of `interfaces` (`/sys/class/net`) that is not loopback and whose `operstate` is not
/// `down`, `notpresent` or `lowerlayerdown`. `unknown` counts as up: a tunnel that carries traffic reports it. A directory that cannot be read, or that
/// lists no interface, is refused too: what cannot be told is not offline. With `anyway`, each of these is a warning instead.
pub fn check_offline(interfaces: &Path, anyway: bool) -> Result<Option<String>, String> {
    let found = || -> Result<(), String> {
        let at = |e: std::io::Error| format!("cannot tell whether this machine is offline: {}: {e}", interfaces.display());
        let (mut seen, mut up) = (0usize, Vec::new());
        for entry in std::fs::read_dir(interfaces).map_err(at)? {
            let path = entry.map_err(at)?.path();
            // `/sys/class/net` holds a plain file too (`bonding_masters`): an interface is a directory. An entry that cannot be judged is not skipped.
            if !std::fs::metadata(&path).map_err(at)?.is_dir() {
                continue;
            }
            seen += 1;
            let read = |name: &str| std::fs::read_to_string(path.join(name)).map(|s| s.trim().to_string()).ok();
            // 772 is ARPHRD_LOOPBACK.
            if read("type").as_deref() == Some("772") {
                continue;
            }
            let state = read("operstate").unwrap_or_else(|| "unreadable".to_string());
            if !matches!(state.as_str(), "down" | "notpresent" | "lowerlayerdown") {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                up.push(format!("{name} ({state})"));
            }
        }
        if seen == 0 {
            return Err(format!("cannot tell whether this machine is offline: {} lists no interface", interfaces.display()));
        }
        if !up.is_empty() {
            up.sort();
            return Err(format!("a network interface is up: {}", up.join(", ")));
        }
        Ok(())
    };
    match found() {
        Ok(()) => Ok(None),
        Err(why) if anyway => Ok(Some(format!("--i-am-offline-anyway: {why}. A key made on a machine that can be reached may already be someone else's"))),
        Err(why) => Err(format!(
            "refused: {why}. A key is made on an offline machine (docs/authority-keys.md §1 rule 1): disconnect it, or pass --i-am-offline-anyway"
        )),
    }
}

/// What one key generation is asked for.
#[derive(Debug, Clone, Copy)]
pub struct KeygenRequest<'a> {
    /// Named in the default comment. ⚠️ A store records no network.
    pub network: Network,
    /// The sealed store to create.
    pub store: &'a Path,
    /// The public file to create.
    pub public_file: &'a Path,
    /// What the key is for. MainNet and TestNet need one that is not `unnamed`; on LocalNet `None` is `unnamed`.
    pub role: Option<KeyRole>,
    /// `None`: the network's name.
    pub comment: Option<&'a str>,
    pub offline_anyway: bool,
    /// [`NETWORK_INTERFACES`]; a test gives its own.
    pub interfaces: &'a Path,
}

/// What was made. No secret is in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generated {
    pub public: PublicKeyFile,
    pub fingerprint: String,
}

pub(crate) fn exists(path: &Path) -> Result<(), String> {
    if path.symlink_metadata().is_ok() {
        return Err(format!("{} exists: the tool never writes over an existing file here", path.display()));
    }
    Ok(())
}

pub(crate) fn write_public(path: &Path, line: &str, sync_parent: SyncParent<'_>) -> Result<(), String> {
    let file =
        std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let line = format!("{line}\n");
    key_store::fill_new(path, file, |f| key_store::write_synced(path, f, line.as_bytes(), sync_parent))
}

/// The role a request seals: off LocalNet it is named, and is not `unnamed` (DW-1698: two files that say only their network can be swapped unseen).
fn role_of(network: Network, asked: Option<KeyRole>) -> Result<KeyRole, String> {
    match (network, asked) {
        (Network::LocalNet, asked) => Ok(asked.unwrap_or(KeyRole::Unnamed)),
        (_, Some(role)) if role != KeyRole::Unnamed => Ok(role),
        (network, _) => Err(format!(
            "refused on {network:?}: a key there is made with its role, --role foundation, founder or city (docs/authority-keys.md §1b)"
        )),
    }
}

/// **Makes one hybrid key**: the role, the offline check, then the passphrase, then the seeds, the sealed store (reopened and checked: both public halves
/// and the role) and the public file (read back). It never writes over a file. Each of the two is synced with its directory. If the public file cannot be
/// written or synced, the store it just made is removed: nothing has seen the key.
pub fn keygen(
    request: &KeygenRequest<'_>,
    passphrase: &mut dyn FnMut() -> Result<Zeroizing<Vec<u8>>, String>,
) -> Result<Generated, String> {
    keygen_syncing(request, passphrase, &key_store::sync_parent_dir)
}

/// [`keygen`] with the directory sync named: a test gives one that fails.
fn keygen_syncing(
    request: &KeygenRequest<'_>,
    passphrase: &mut dyn FnMut() -> Result<Zeroizing<Vec<u8>>, String>,
    sync_parent: SyncParent<'_>,
) -> Result<Generated, String> {
    // Judged first: a refused role asks nothing and writes nothing.
    let role = role_of(request.network, request.role)?;
    let first = check_offline(request.interfaces, request.offline_anyway)?;
    if let Some(warning) = &first {
        eprintln!("warning: {warning}");
    }
    let comment = match request.comment {
        Some(comment) => comment.to_string(),
        None => format!("{:?}", request.network).to_lowercase(),
    };
    check_comment(&comment)?;
    exists(request.store)?;
    exists(request.public_file)?;
    if request.store == request.public_file {
        return Err("--out and --pub name one file".to_string());
    }
    let passphrase = passphrase()?;
    // Asked again: a prompt can wait for any length of time, and an interface may have come up meanwhile. With the flag, a warning is said here only if
    // none was said above.
    let again = check_offline(request.interfaces, request.offline_anyway)?;
    if let (None, Some(warning)) = (first, again) {
        eprintln!("warning: {warning}");
    }
    // The operating system's generator, and no other source of a seed.
    let mut key = CityKeyMaterial { ed_seed: Zeroizing::new([0u8; 32]), slh_material: Zeroizing::new([0u8; 48]) };
    for buffer in [key.ed_seed.as_mut_slice(), key.slh_material.as_mut_slice()] {
        getrandom::fill(buffer).map_err(|e| format!("the operating system gave no randomness: {e}"))?;
    }
    let (store, public) = key_store::seal_hybrid(&key, role, &passphrase)?;
    let public = PublicKeyFile { key: public, role, comment };
    key_store::write_new_verified_hybrid_syncing(request.store, &store, &passphrase, &public.key, role, sync_parent)?;
    let written = write_public(request.public_file, &public.line(), sync_parent).and_then(|()| {
        // A read error removes the file too: no public file is left for a key whose store is removed below.
        if !read_public_file(request.public_file).is_ok_and(|back| back == public) {
            let _ = std::fs::remove_file(request.public_file);
            return Err(format!("{}: the public file just written does not read back", request.public_file.display()));
        }
        Ok(())
    });
    if let Err(e) = written {
        let store_left = match std::fs::remove_file(request.store) {
            Ok(()) => "the store just made is removed".to_string(),
            Err(also) => format!("the store just made could NOT be removed ({also}): delete it"),
        };
        return Err(format!("{e}; no key is made, and {store_left}"));
    }
    let fingerprint = fingerprint(&public.key);
    Ok(Generated { public, fingerprint })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkpoint_tool::base64_decode;

    const PASS: &[u8] = b"a throwaway passphrase for a test";

    fn passphrase() -> Result<Zeroizing<Vec<u8>>, String> {
        Ok(Zeroizing::new(PASS.to_vec()))
    }

    /// A fake `/sys/class/net`: `(name, type, operstate)`.
    fn interfaces(dir: &Path, name: &str, list: &[(&str, &str, &str)]) -> std::path::PathBuf {
        let net = dir.join(name);
        std::fs::create_dir_all(&net).unwrap();
        for (interface, kind, state) in list {
            std::fs::create_dir_all(net.join(interface)).unwrap();
            std::fs::write(net.join(interface).join("type"), format!("{kind}\n")).unwrap();
            std::fs::write(net.join(interface).join("operstate"), format!("{state}\n")).unwrap();
        }
        net
    }

    fn offline(dir: &Path) -> std::path::PathBuf {
        interfaces(dir, "offline", &[("lo", "772", "unknown"), ("eth0", "1", "down")])
    }

    fn request<'a>(store: &'a Path, public_file: &'a Path, net: &'a Path) -> KeygenRequest<'a> {
        KeygenRequest { network: Network::LocalNet, store, public_file, role: None, comment: None, offline_anyway: false, interfaces: net }
    }

    /// **The pin of a COMMITTED hybrid public file**: it holds the node's whole 64-byte key, and the role its NAME stands for
    /// (`foundation.hybrid.pub`: `foundation`; `checkpoint.hybrid.pub`: `founder`), so that two swapped files are found (DW-1698).
    fn check_committed_hybrid(path: &Path, node_key: &[u8]) -> Result<(), String> {
        let role = match path.file_name().and_then(|name| name.to_str()) {
            Some("foundation.hybrid.pub") => KeyRole::Foundation,
            Some("checkpoint.hybrid.pub") => KeyRole::Founder,
            other => return Err(format!("{other:?} is no committed hybrid file's name")),
        };
        let file = read_public_file(path)?;
        if file.key.as_slice() != node_key {
            return Err(format!("{}: not the node's key", path.display()));
        }
        if file.role != role {
            return Err(format!("{}: it says the role {}, and this file is the {}'s", path.display(), file.role.word(), role.word()));
        }
        Ok(())
    }

    /// **Story 26.4 (DW-2112).** The authority places whose compiled key is a REAL key, with its committed hybrid file. ⛔ EMPTY while every one is
    /// still a placeholder: the commit that compiles a real key in (Story 26.7 for TestNet) adds its place here, in the same change as the file.
    const PLACES_WITH_A_REAL_KEY: &[(Network, KeyRole)] = &[];

    /// What one authority place holds.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum KeyState {
        /// The compiled SLH-DSA half is the hash of a public label: nobody can sign, and no hybrid public file may exist.
        Placeholder,
        /// A real key: its hybrid public file is committed under its exact name and equals the node's 64 bytes.
        Committed,
    }

    /// `(directory, the old ssh-ed25519 file, the hybrid file)` of an authority place.
    fn place_files(network: Network, role: KeyRole) -> (&'static str, &'static str, &'static str) {
        match (network, role) {
            (Network::MainNet, KeyRole::Foundation) => ("Mainnet_Keys", "id_ed25519_foundationKey.pub", "foundation.hybrid.pub"), // gitleaks:allow (a file name)
            (Network::MainNet, KeyRole::Founder) => ("Mainnet_Keys", "id_ed25519_checkpointKey.pub", "checkpoint.hybrid.pub"),
            (Network::TestNet, KeyRole::Foundation) => ("Testnet_Keys", "testnet_foundation_key.pub", "foundation.hybrid.pub"),
            (Network::TestNet, KeyRole::Founder) => ("Testnet_Keys", "testnet_checkpoint_key.pub", "checkpoint.hybrid.pub"),
            other => panic!("{other:?} is no authority place"),
        }
    }

    /// Whether `half` is a placeholder this repository makes: `SHA-256(label ‖ network byte)` for the Foundation's or the founder's label.
    fn is_placeholder_half(half: &[u8]) -> bool {
        [Network::MainNet, Network::TestNet, Network::LocalNet].into_iter().any(|network| {
            [&b"AGC/v1/placeholder-foundation-slh"[..], &b"AGC/v1/placeholder-founder-slh"[..]]
                .into_iter()
                .any(|label| Sha256::new().chain_update(label).chain_update([network.as_byte()]).finalize().as_slice() == half)
        })
    }

    /// **The check of `Public_keys/` against the node's compiled keys** (DW-2112, DW-2113). `keys` are the places with the node's 64 bytes.
    /// It fails, naming the file, on: a file that is neither a place's old nor its hybrid file (a misnamed key); a real key with no hybrid file (never
    /// a fall back to the Ed25519 half); a hybrid file beside a placeholder key; another key or role; a comment that does not say its network, or
    /// says the other one; and a 32-byte half used by two places.
    fn check_authority_keys(public_keys: &Path, keys: &[(Network, KeyRole, Vec<u8>)]) -> Result<Vec<KeyState>, String> {
        for directory in ["Mainnet_Keys", "Testnet_Keys"] {
            let at = public_keys.join(directory);
            for entry in std::fs::read_dir(&at).map_err(|e| format!("{}: {e}", at.display()))? {
                let name = entry.map_err(|e| e.to_string())?.file_name().to_string_lossy().into_owned();
                let known = keys.iter().any(|(network, role, _)| {
                    let (dir, ssh, hybrid) = place_files(*network, *role);
                    dir == directory && (name == ssh || name == hybrid)
                });
                if !known {
                    return Err(format!("{directory}/{name}: not a name this repository reads; an authority key is foundation.hybrid.pub or checkpoint.hybrid.pub"));
                }
            }
        }
        for entry in std::fs::read_dir(public_keys).map_err(|e| format!("{}: {e}", public_keys.display()))? {
            let name = entry.map_err(|e| e.to_string())?.file_name().to_string_lossy().into_owned();
            if name != "Mainnet_Keys" && name != "Testnet_Keys" {
                return Err(format!("Public_keys/{name}: not a name this repository reads"));
            }
        }
        let mut halves: Vec<(&[u8], String)> = Vec::new();
        let mut states = Vec::new();
        for (network, role, node_key) in keys {
            let (directory, ssh, hybrid) = place_files(*network, *role);
            let what = format!("{network:?} {}", role.word());
            if node_key.len() != 64 {
                return Err(format!("{what}: the node holds {} bytes, not one 64-byte hybrid key", node_key.len()));
            }
            for half in node_key.chunks(32) {
                if let Some((_, other)) = halves.iter().find(|(seen, _)| *seen == half) {
                    return Err(format!("{what} and {other} hold the same 32-byte half: every authority key is its own"));
                }
                halves.push((half, what.clone()));
            }
            let at = public_keys.join(directory).join(hybrid);
            let present = at.symlink_metadata().is_ok();
            if is_placeholder_half(&node_key[32..]) {
                if present {
                    return Err(format!("{directory}/{hybrid}: committed, but the {what} key the node holds is still a PLACEHOLDER"));
                }
                let old = public_keys.join(directory).join(ssh);
                let blob = std::fs::read_to_string(&old).map_err(|e| format!("{directory}/{ssh}: {e}"))?;
                let blob = blob.split_whitespace().nth(1).and_then(|b| base64_decode(b).ok()).ok_or(format!("{directory}/{ssh}: no key blob"))?;
                if blob.len() < 32 || blob[blob.len() - 32..] != node_key[..32] {
                    return Err(format!("{directory}/{ssh}: not the Ed25519 half of the node's {what} key"));
                }
                states.push(KeyState::Placeholder);
                continue;
            }
            if !present {
                return Err(format!("{directory}/{hybrid}: MISSING, and the node holds a real {what} key: commit the public file under exactly this name"));
            }
            check_committed_hybrid(&at, node_key)?;
            let comment = read_public_file(&at)?.comment.to_lowercase();
            let (own, other) = match network {
                Network::MainNet => ("mainnet", "testnet"),
                _ => ("testnet", "mainnet"),
            };
            if !comment.contains(own) || comment.contains(other) {
                return Err(format!("{directory}/{hybrid}: its comment must name its network ({own}) and no other"));
            }
            states.push(KeyState::Committed);
        }
        Ok(states)
    }

    /// **Story 26.4 (DW-2112, DW-2113).** On throwaway files: a missing and a misnamed hybrid file fail by name, a placeholder is a state of its
    /// own that accepts no hybrid file, and a file of the other network or a key used twice is refused.
    #[test]
    fn story_26_4_a_missing_or_misnamed_hybrid_file_fails_the_pin_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let net = offline(dir.path());
        let make = |name: &str, role: KeyRole, comment: &str| {
            let (store, public_file) = (dir.path().join(format!("{name}.store")), dir.path().join(format!("{name}.pub")));
            let asked = KeygenRequest { network: Network::TestNet, role: Some(role), comment: Some(comment), ..request(&store, &public_file, &net) };
            keygen(&asked, &mut passphrase).expect("keygen").public
        };
        let foundation = make("f", KeyRole::Foundation, "AGC TestNet Foundation");
        let keys_dir = dir.path().join("Public_keys");
        for directory in ["Mainnet_Keys", "Testnet_Keys"] {
            std::fs::create_dir_all(keys_dir.join(directory)).unwrap();
        }
        let testnet = keys_dir.join("Testnet_Keys");
        let put = |name: &str, file: &PublicKeyFile| std::fs::write(testnet.join(name), format!("{}\n", file.line())).unwrap();
        let held = vec![(Network::TestNet, KeyRole::Foundation, foundation.key.to_vec())];

        let e = check_authority_keys(&keys_dir, &held).unwrap_err();
        assert!(e.contains("Testnet_Keys/foundation.hybrid.pub: MISSING"), "{e}");
        for misnamed in ["foundation-testnet.hybrid.pub", "foundation.pub", "Foundation.hybrid.pub"] {
            put(misnamed, &foundation);
            let e = check_authority_keys(&keys_dir, &held).unwrap_err();
            assert!(e.contains(&format!("Testnet_Keys/{misnamed}: not a name")), "{e}");
            std::fs::remove_file(testnet.join(misnamed)).unwrap();
        }
        put("foundation.hybrid.pub", &foundation);
        assert_eq!(check_authority_keys(&keys_dir, &held), Ok(vec![KeyState::Committed]));
        for comment in ["a comment", "AGC MainNet Foundation", "TestNet and MainNet"] {
            put("foundation.hybrid.pub", &PublicKeyFile { comment: comment.to_string(), ..foundation.clone() });
            let e = check_authority_keys(&keys_dir, &held).unwrap_err();
            assert!(e.contains("must name its network"), "{comment}: {e}");
        }
        // One key in two places.
        put("foundation.hybrid.pub", &foundation);
        put("checkpoint.hybrid.pub", &foundation);
        let twice = vec![held[0].clone(), (Network::TestNet, KeyRole::Founder, foundation.key.to_vec())];
        assert!(check_authority_keys(&keys_dir, &twice).unwrap_err().contains("same 32-byte half"));
        std::fs::remove_file(testnet.join("checkpoint.hybrid.pub")).unwrap();

        // The placeholder state: the label's hash as the SLH-DSA half, the ssh file for the Ed25519 half, and NO hybrid file.
        let mut placeholder = foundation.key.to_vec();
        placeholder[32..].copy_from_slice(&Sha256::new().chain_update(b"AGC/v1/placeholder-foundation-slh").chain_update([Network::TestNet.as_byte()]).finalize());
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../Public_keys/Testnet_Keys/testnet_foundation_key.pub");
        let ssh = std::fs::read_to_string(repo).unwrap();
        let blob = base64_decode(ssh.split_whitespace().nth(1).unwrap()).unwrap();
        placeholder[..32].copy_from_slice(&blob[blob.len() - 32..]);
        std::fs::write(testnet.join("testnet_foundation_key.pub"), &ssh).unwrap();
        let waiting = vec![(Network::TestNet, KeyRole::Foundation, placeholder)];
        let e = check_authority_keys(&keys_dir, &waiting).unwrap_err();
        assert!(e.contains("still a PLACEHOLDER"), "{e}");
        std::fs::remove_file(testnet.join("foundation.hybrid.pub")).unwrap();
        assert_eq!(check_authority_keys(&keys_dir, &waiting), Ok(vec![KeyState::Placeholder]));
    }

    /// **Story 23.6a.** Off LocalNet `keygen` refuses no role and `unnamed` before a passphrase is asked, with nothing written; the role it is given is
    /// sealed in the store and written in the public file. On LocalNet the role may be left out.
    #[test]
    fn story_23_6a_keygen_requires_a_role_off_localnet_and_seals_it() {
        let dir = tempfile::tempdir().unwrap();
        let net = offline(dir.path());
        let mut never = || -> Result<Zeroizing<Vec<u8>>, String> { panic!("a passphrase was asked for a keygen with no role") };
        let (no_store, no_public) = (dir.path().join("no.store"), dir.path().join("no.pub"));
        for network in [Network::MainNet, Network::TestNet] {
            for role in [None, Some(KeyRole::Unnamed)] {
                let asked = KeygenRequest { network, role, ..request(&no_store, &no_public, &net) };
                let e = keygen(&asked, &mut never).unwrap_err();
                assert!(e.contains("--role") && e.contains(&format!("{network:?}")), "{e}");
                assert!(!no_store.exists() && !no_public.exists());
            }
        }
        for (i, (network, role, sealed)) in [
            (Network::MainNet, Some(KeyRole::Foundation), KeyRole::Foundation),
            (Network::MainNet, Some(KeyRole::Founder), KeyRole::Founder),
            (Network::TestNet, Some(KeyRole::City), KeyRole::City),
            (Network::LocalNet, None, KeyRole::Unnamed),
            (Network::LocalNet, Some(KeyRole::Unnamed), KeyRole::Unnamed),
            (Network::LocalNet, Some(KeyRole::Founder), KeyRole::Founder),
        ]
        .into_iter()
        .enumerate()
        {
            let (store, public_file) = (dir.path().join(format!("{i}.store")), dir.path().join(format!("{i}.pub")));
            let made = keygen(&KeygenRequest { network, role, ..request(&store, &public_file, &net) }, &mut passphrase).expect("keygen");
            assert_eq!(made.public.role, sealed, "{i}");
            let (_, public, in_store) = key_store::open_hybrid(&std::fs::read(&store).unwrap(), PASS).expect("opens");
            assert_eq!((in_store, public), (sealed, made.public.key), "{i}");
            let line = std::fs::read_to_string(&public_file).unwrap();
            let words: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(words[3], sealed.word(), "{line}");
            let back = read_public_file(&public_file).unwrap();
            assert_eq!(back, made.public);
            // What `fingerprint --pub` prints: the fingerprint `keygen` gave (over the 64 key bytes alone), the role and the comment.
            assert_eq!(back.summary(), format!("{} {} {}", made.fingerprint, sealed.word(), made.public.comment));
            assert_eq!(made.fingerprint, fingerprint(&made.public.key));
        }
    }

    /// **Story 23.6a.** The pin comparison accepts a committed file of its own role, and refuses one of any other role although its key bytes are the
    /// node's: the founder's file put where the Foundation's is committed fails.
    #[test]
    fn story_23_6a_a_public_file_of_the_other_role_fails_the_pin() {
        let dir = tempfile::tempdir().unwrap();
        let net = offline(dir.path());
        let made = |name: &str, role: KeyRole| {
            let (store, public_file) = (dir.path().join(format!("{name}.store")), dir.path().join(format!("{name}.pub")));
            keygen(&KeygenRequest { role: Some(role), ..request(&store, &public_file, &net) }, &mut passphrase).expect("keygen").public
        };
        let (foundation, founder) = (made("foundation", KeyRole::Foundation), made("founder", KeyRole::Founder));
        let committed = dir.path().join("committed");
        std::fs::create_dir_all(&committed).unwrap();
        let put = |name: &str, file: &PublicKeyFile| {
            let path = committed.join(name);
            std::fs::write(&path, format!("{}\n", file.line())).unwrap();
            path
        };

        assert_eq!(check_committed_hybrid(&put("foundation.hybrid.pub", &foundation), &foundation.key), Ok(()));
        assert_eq!(check_committed_hybrid(&put("checkpoint.hybrid.pub", &founder), &founder.key), Ok(()));
        // The two files swapped, against the keys the node holds for each place.
        assert!(check_committed_hybrid(&put("foundation.hybrid.pub", &founder), &foundation.key).is_err());
        assert!(check_committed_hybrid(&put("checkpoint.hybrid.pub", &foundation), &founder.key).is_err());
        // The two files AND the two compiled keys swapped: the bytes agree, so only the role can refuse.
        let e = check_committed_hybrid(&put("foundation.hybrid.pub", &founder), &founder.key).unwrap_err();
        assert!(e.contains("role founder") && e.contains("foundation's"), "{e}");
        let e = check_committed_hybrid(&put("checkpoint.hybrid.pub", &foundation), &foundation.key).unwrap_err();
        assert!(e.contains("role foundation") && e.contains("founder's"), "{e}");
        for other in [KeyRole::City, KeyRole::Unnamed] {
            let file = PublicKeyFile { role: other, ..foundation.clone() };
            for name in ["foundation.hybrid.pub", "checkpoint.hybrid.pub"] {
                let e = check_committed_hybrid(&put(name, &file), &file.key).unwrap_err();
                assert!(e.contains(&format!("role {}", other.word())), "{e}");
            }
        }
        assert!(check_committed_hybrid(&put("foundation.pub", &foundation), &foundation.key).is_err(), "an unknown name pins nothing");
    }

    /// **Story 23.6a (DW-1697).** Both new files are synced with their directory, after their bytes are in them; a directory sync that fails, on either,
    /// leaves no file and reports no success. The real sync takes a bare file name (`.`) and fails where there is no directory.
    #[test]
    fn story_23_6a_a_failed_directory_sync_makes_no_key() {
        let dir = tempfile::tempdir().unwrap();
        let net = offline(dir.path());
        let (store, public_file) = (dir.path().join("k.store"), dir.path().join("k.pub"));
        let asked = request(&store, &public_file, &net);
        for failing in [&store, &public_file] {
            let sync = |path: &Path| {
                if path == failing.as_path() {
                    Err(std::io::Error::other("the directory would not sync"))
                } else {
                    Ok(())
                }
            };
            let e = keygen_syncing(&asked, &mut passphrase, &sync).unwrap_err();
            assert!(e.contains("its directory does not sync") && e.contains("is removed"), "{e}");
            assert!(!store.exists() && !public_file.exists(), "{}: a file is left", failing.display());
        }
        // The store's own writer, which `key-seal` shares (`write_new`): the same.
        let key = CityKeyMaterial { ed_seed: Zeroizing::new([0x5a; 32]), slh_material: Zeroizing::new([0x6b; 48]) };
        let (sealed, public) = key_store::seal_hybrid(&key, KeyRole::Unnamed, PASS).unwrap();
        let fails = |_: &Path| Err(std::io::Error::other("the directory would not sync"));
        let e = key_store::write_new_verified_hybrid_syncing(&store, &sealed, PASS, &public, KeyRole::Unnamed, &fails).unwrap_err();
        assert!(e.contains("its directory does not sync") && !store.exists(), "{e}");

        let synced = std::cell::RefCell::new(Vec::new());
        let record = |path: &Path| {
            synced.borrow_mut().push((path.to_path_buf(), std::fs::metadata(path)?.len()));
            key_store::sync_parent_dir(path)
        };
        let made = keygen_syncing(&asked, &mut passphrase, &record).expect("keygen");
        let line_bytes = made.public.line().len() as u64 + 1;
        assert_eq!(synced.into_inner(), [(store.clone(), key_store::HYBRID_STORE_BYTES as u64), (public_file.clone(), line_bytes)]);

        key_store::sync_parent_dir(Path::new("a-bare-name")).expect("a bare name's directory is `.`");
        assert!(key_store::sync_parent_dir(&dir.path().join("no-such-directory/k")).is_err());
    }

    /// **Story 23.6.** `keygen` writes a version-2 store and a public file that agree (the store re-derives both halves of the line's key), a
    /// fingerprint over the 64 bytes, two different keys on two runs, and never writes over a file.
    #[test]
    fn story_23_6_keygen_makes_a_hybrid_store_and_a_public_file_that_agree() {
        let dir = tempfile::tempdir().unwrap();
        let net = offline(dir.path());
        let (store, public_file) = (dir.path().join("k.store"), dir.path().join("k.pub"));
        let named = KeygenRequest { comment: Some("Foundation, a throwaway"), ..request(&store, &public_file, &net) };
        let made = keygen(&named, &mut passphrase).expect("keygen");

        let bytes = std::fs::read(&store).unwrap();
        assert_eq!((bytes.len(), bytes[8]), (key_store::HYBRID_STORE_BYTES, key_store::HYBRID_FORMAT_VERSION));
        let (secrets, sealed_public, sealed_role) = key_store::open_hybrid(&bytes, PASS).expect("the store opens");
        assert_eq!((sealed_public, sealed_role), (made.public.key, made.public.role));
        assert_eq!(secrets.public(), made.public.key, "the sealed secrets make the public key");
        assert_ne!(secrets.ed_seed.as_slice(), &secrets.slh_material[..32], "two independent draws");
        let line = std::fs::read_to_string(&public_file).unwrap();
        assert_eq!(line, format!("{}\n", made.public.line()));
        assert_eq!(read_public_file(&public_file).unwrap(), made.public);
        assert_eq!(made.public.comment, "Foundation, a throwaway");
        let (ed, slh) = key_halves(&made.public.key);
        assert!(line.starts_with(&format!("agc-hybrid-v1 {} {} ", hex::encode(ed), hex::encode(slh))), "{line}");
        let b64 = made.fingerprint.strip_prefix("SHA256:").expect("SHA256:");
        assert_eq!(b64.len(), 43, "32 bytes, unpadded");
        assert_eq!(base64_decode(b64).unwrap(), Sha256::digest(made.public.key).to_vec());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&store).unwrap().permissions().mode() & 0o777, 0o600);
        }

        // Never over a file: an existing store, an existing public file, one path for both.
        let mut never = || -> Result<Zeroizing<Vec<u8>>, String> { panic!("a passphrase was asked for a refused keygen") };
        let fresh = dir.path().join("fresh");
        for (s, p) in [(&store, &fresh), (&fresh, &public_file), (&fresh, &fresh)] {
            let e = keygen(&request(s, p, &net), &mut never).unwrap_err();
            assert!(e.contains("never writes over") || e.contains("one file"), "{e}");
            assert!(!fresh.exists());
        }
        assert_eq!((std::fs::read(&store).unwrap(), std::fs::read_to_string(&public_file).unwrap()), (bytes, line));
        // A comment that would add a line or move a terminal is refused before anything is made.
        for bad in ["two\nlines", "esc \u{1b}[2K", "", " padded", &"x".repeat(MAX_COMMENT_BYTES + 1)] {
            let e = keygen(&KeygenRequest { comment: Some(bad), ..request(&fresh, &dir.path().join("p"), &net) }, &mut never).unwrap_err();
            assert!(e.contains("printable ASCII"), "{bad:?}: {e}");
        }
        // A public file that cannot be written leaves no store.
        let unwritable = dir.path().join("no-such-directory/k.pub");
        let e = keygen(&request(&fresh, &unwritable, &net), &mut passphrase).unwrap_err();
        assert!(e.contains("no key is made") && !fresh.exists(), "{e}");
        // A short passphrase makes nothing.
        let mut short = || Ok(Zeroizing::new(b"short".to_vec()));
        assert!(keygen(&request(&fresh, &dir.path().join("p"), &net), &mut short).unwrap_err().contains("at least 12"));
        assert!(!fresh.exists() && !dir.path().join("p").exists());
        // Another run is another key, in both halves.
        let second = keygen(&request(&fresh, &dir.path().join("p"), &net), &mut passphrase).unwrap();
        let (ed2, slh2) = key_halves(&second.public.key);
        assert!(ed2 != ed && slh2 != slh);
        assert_eq!(second.public.comment, "localnet", "the default comment is the network");
    }

    /// **Story 23.6.** Any interface but loopback that is not down refuses `keygen`, before a passphrase is asked and with nothing written;
    /// `--i-am-offline-anyway` turns the refusal into a warning.
    #[test]
    fn story_23_6_keygen_refuses_with_a_network_interface_up() {
        let dir = tempfile::tempdir().unwrap();
        let quiet = interfaces(
            dir.path(),
            "quiet",
            &[("lo", "772", "unknown"), ("eth0", "1", "down"), ("wlan0", "1", "notpresent"), ("veth0", "1", "lowerlayerdown")],
        );
        std::fs::write(quiet.join("bonding_masters"), "\n").unwrap();
        assert_eq!(check_offline(&quiet, false), Ok(None));
        assert_eq!(check_offline(&quiet, true), Ok(None), "no warning where there is nothing to warn of");

        let mut never = || -> Result<Zeroizing<Vec<u8>>, String> { panic!("a passphrase was asked on a connected machine") };
        for (name, kind, state) in [("eth0", "1", "up"), ("wg0", "65534", "unknown"), ("wlan0", "1", "dormant"), ("x0", "1", "testing")] {
            let net = interfaces(dir.path(), &format!("up-{name}-{state}"), &[("lo", "772", "unknown"), (name, kind, state)]);
            let (store, public_file) = (dir.path().join("never.store"), dir.path().join("never.pub"));
            let e = keygen(&request(&store, &public_file, &net), &mut never).unwrap_err();
            assert!(e.contains(&format!("{name} ({state})")) && e.contains("--i-am-offline-anyway"), "{e}");
            assert!(!store.exists() && !public_file.exists());
            let warning = check_offline(&net, true).unwrap().expect("a warning");
            assert!(warning.contains(name) && warning.contains("--i-am-offline-anyway"), "{warning}");
        }
        // What cannot be told is not offline: no directory, an empty one, an interface with no operstate.
        let empty = interfaces(dir.path(), "empty", &[]);
        let mute = interfaces(dir.path(), "mute", &[("lo", "772", "unknown")]);
        std::fs::create_dir_all(mute.join("eth9")).unwrap();
        for net in [dir.path().join("no-such"), empty, mute] {
            assert!(check_offline(&net, false).unwrap_err().starts_with("refused"), "{}", net.display());
            assert!(check_offline(&net, true).unwrap().is_some());
        }
        // An interface that comes up while the passphrase is typed: the second look refuses, and nothing is written.
        let net = interfaces(dir.path(), "later", &[("lo", "772", "unknown"), ("eth0", "1", "down")]);
        let (store, public_file) = (dir.path().join("later.store"), dir.path().join("later.pub"));
        let mut comes_up = || {
            std::fs::write(net.join("eth0/operstate"), "up\n").unwrap();
            passphrase()
        };
        let e = keygen(&request(&store, &public_file, &net), &mut comes_up).unwrap_err();
        assert!(e.contains("eth0 (up)"), "{e}");
        assert!(!store.exists() && !public_file.exists());
        // `/sys/class/net` holds LINKS to the interfaces' directories: a link is followed, never skipped.
        #[cfg(unix)]
        {
            let linked = dir.path().join("linked");
            std::fs::create_dir_all(&linked).unwrap();
            for name in ["lo", "eth0"] {
                std::os::unix::fs::symlink(quiet.join(name), linked.join(name)).unwrap();
            }
            assert_eq!(check_offline(&linked, false), Ok(None));
            let connected = interfaces(dir.path(), "link-target", &[("eth1", "1", "up")]);
            std::os::unix::fs::symlink(connected.join("eth1"), linked.join("eth1")).unwrap();
            let e = check_offline(&linked, false).unwrap_err();
            assert!(e.contains("eth1 (up)"), "{e}");
        }
        // With the flag, the key is made on a connected machine.
        let net = interfaces(dir.path(), "online", &[("eth0", "1", "up")]);
        let (store, public_file) = (dir.path().join("anyway.store"), dir.path().join("anyway.pub"));
        keygen(&KeygenRequest { offline_anyway: true, ..request(&store, &public_file, &net) }, &mut passphrase).expect("made anyway");
        assert!(store.exists() && public_file.exists());
    }

    /// **Story 23.6.** The public file's form round-trips; anything else is refused, an `ssh-ed25519` line with a message that names D-844.
    ///
    /// **How the two forms coexist** (the last block, `check_authority_keys`; Story 26.4, DW-2112): while a compiled key is a named PLACEHOLDER, its
    /// Ed25519 half is compared with the `ssh-ed25519` file and no hybrid file may exist; a real key must have its hybrid file, compared whole. There
    /// is no fall back from one to the other.
    #[test]
    fn story_23_6_the_public_file_form_round_trips_and_refuses_ssh_ed25519() {
        // The Ed25519 half is a real point (the Story 12.30 throwaway's); the SLH-DSA half is any non-zero string.
        const ED: &str = "6a13c874d92f48ee8eb2bd843c46dac9d9d5ec6896aa586a1514c2ba664d6862";
        let slh = "5a".repeat(32);
        let line = format!("agc-hybrid-v1 {ED} {slh} unnamed a comment with spaces");
        for contents in [line.clone(), format!("{line}\n")] {
            let parsed = parse_public_file(contents.as_bytes()).expect("parses");
            assert_eq!(parsed.line(), line);
            assert_eq!(parsed.comment, "a comment with spaces");
            assert_eq!(hex::encode(parsed.key), format!("{ED}{slh}"));
        }
        let longest = format!("agc-hybrid-v1 {ED} {slh} foundation {}\n", "c".repeat(MAX_COMMENT_BYTES));
        assert!(KeyRole::ALL.iter().all(|role| role.word().len() <= MAX_ROLE_BYTES));
        assert_eq!(longest.len(), MAX_PUBLIC_FILE_BYTES);
        assert!(parse_public_file(longest.as_bytes()).is_ok());
        for bad in [
            String::new(),
            format!("agc-hybrid-v1 {ED} {slh}"),
            // No role word, a role with no comment, a word that is no role, a doubled space around it.
            format!("agc-hybrid-v1 {ED} {slh} c"),
            format!("agc-hybrid-v1 {ED} {slh} a comment with spaces"),
            format!("agc-hybrid-v1 {ED} {slh} city"),
            format!("agc-hybrid-v1 {ED} {slh} City c"),
            format!("agc-hybrid-v1 {ED} {slh}  city c"),
            format!("agc-hybrid-v1 {ED} {slh} city  c"),
            format!("agc-hybrid-v2 {ED} {slh} unnamed c"),
            format!("agc-hybrid-v1  {ED} {slh} unnamed c"),
            format!(" {line}"),
            format!("{line}\r\n"),
            format!("{line}\n\n"),
            format!("{line}\n{line}\n"),
            format!("agc-hybrid-v1 {} {slh} unnamed c", ED.to_uppercase()),
            format!("agc-hybrid-v1 {} {slh} unnamed c", &ED[2..]),
            format!("agc-hybrid-v1 {ED} {slh}00 unnamed c"),
            format!("agc-hybrid-v1 {ED} {} unnamed c", "zz".repeat(32)),
            format!("agc-hybrid-v1 {ED} {} unnamed c", "00".repeat(32)),
            format!("agc-hybrid-v1 {ED} {ED} unnamed c"),
            format!("agc-hybrid-v1 {} {slh} unnamed c", "00".repeat(32)),
            format!("{longest} "),
            "ssh-rsa AAAA c".to_string(),
        ] {
            assert!(parse_public_file(bad.as_bytes()).is_err(), "{bad:?}");
        }
        // The same reason where such a line is typed as a hex key argument (`--new-key`, `--key`, `--founder-key`).
        let e = crate::authority_sign::unhex::<64>("--new-key", "ssh-ed25519 AAAAC3Nz a-comment").unwrap_err();
        assert!(e.contains("ssh-ed25519") && e.contains("D-844"), "{e}");

        let keys = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../Public_keys");
        let ssh = [
            ("Mainnet_Keys/id_ed25519_foundationKey.pub", "Mainnet_Keys/foundation.hybrid.pub"),
            ("Mainnet_Keys/id_ed25519_checkpointKey.pub", "Mainnet_Keys/checkpoint.hybrid.pub"),
            ("Testnet_Keys/testnet_foundation_key.pub", "Testnet_Keys/foundation.hybrid.pub"),
            ("Testnet_Keys/testnet_checkpoint_key.pub", "Testnet_Keys/checkpoint.hybrid.pub"),
        ];
        for (old, _) in ssh {
            let e = parse_public_file(&std::fs::read(keys.join(old)).expect(old)).unwrap_err();
            assert!(e.contains("ssh-ed25519") && e.contains("D-844") && e.contains("hybrid"), "{old}: {e}");
        }
        // A build with a LocalNet signer feature has no MainNet or TestNet signer set to compare with.
        #[cfg(not(any(feature = "localnet-foundation-signer", feature = "localnet-checkpoint-signer")))]
        {
            let held: Vec<(Network, KeyRole, Vec<u8>)> = [Network::MainNet, Network::TestNet]
                .into_iter()
                .flat_map(|network| {
                    let (foundation, founder) = crate::authority_sign::role_keys_for_test(network);
                    [(network, KeyRole::Foundation, foundation.concat()), (network, KeyRole::Founder, founder.concat())]
                })
                .collect();
            let states = check_authority_keys(&keys, &held).unwrap_or_else(|e| panic!("{e}"));
            for ((network, role, _), state) in held.iter().zip(states) {
                let expected = if PLACES_WITH_A_REAL_KEY.contains(&(*network, *role)) { KeyState::Committed } else { KeyState::Placeholder };
                assert_eq!(state, expected, "{network:?} {}: PLACES_WITH_A_REAL_KEY says otherwise", role.word());
            }
        }
    }
}
