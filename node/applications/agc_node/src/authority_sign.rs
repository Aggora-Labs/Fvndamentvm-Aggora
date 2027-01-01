// Copyright 2026. The AggoraCoin Project
//
// Story 16.7 (DW-707): **the logic of `agc_sign`, the one offline tool that signs every authority message** (`src/bin/agc_sign.rs` is its command line).
//
// ⭐ **Stories 23.3 to 23.5 (D-844, D-846): every authority signature but the first sync is HYBRID** (`ed25519 ‖ SLH-DSA-SHA2-128s`, `docs/mechanisms.md`
// §1.5, 7,920 bytes): a city's award and cancellation, a Foundation payment, a term seal, a founder checkpoint and BOTH halves of a re-key, each by a key of
// BOTH halves' secrets (`CityKeyMaterial`, also named `FoundationKeyMaterial` and `FounderKeyMaterial`). The first sync (`k1`) is Ed25519 and stays so.
// ⭐ **Story 23.6: such a key is read from a version-2 sealed store** (`key_store`, made by `agc_sign keygen`), on every network. **On LocalNet alone** it may
// also be the clear two-secret file: 160 hex characters, the 32-byte Ed25519 seed then the 48 bytes of FIPS 205 key generation material (`SK.seed ‖ SK.prf ‖
// PK.seed`), the form of LocalNet's published seeds and of a throwaway test key. A version-1 store holds one Ed25519 seed and signs no authority item.
// Secrets are held in `Zeroizing` buffers; the node's signing type is wiped by `WipedSecret`, and `slh-dsa`'s `zeroize` wipes its own (DW-1570).
// ⚠️ On MainNet and TestNet no signature made here is accepted by a node yet: the city keys are placeholders, and so are the SLH-DSA halves of the Foundation
// signer and of the founder key until Story 23.8.
//
// What it signs: a Foundation payment, a Foundation term decision (the seal signed, the chunks built), a city's award and cancellation, the first
// sync of an award, a founder checkpoint and (Story 18.19) EACH HALF of a city re-key batch, by two separate calls with two separate keys. What it also does: partially signs and combines an m-of-n Foundation set, verifies against the node's own
// rules, and submits an item to a running node.
//
// ⛔ **IT BUILDS NO PREIMAGE.** Every signature here is made by a function of `tari_core` that sits beside the digest the VERIFIER computes
// (`FoundationPayment::sign_as`, `TermDecisionSeal::sign_as`, `SignedAward::sign`, `SignedCancel::sign`, `StageAction::first_sync`, `sign_checkpoint`),
// so what the tool signs is exactly what the node checks, and `ssh-keygen -Y sign` (SSHSIG, which no node accepts) is never needed. A test
// (`story_16_7_the_signing_tool_builds_no_preimage`) scans this file and the binary's for a hash, a domain tag or a direct signing call.
// ⛔ **Signing is offline** (`docs/authority-keys.md` §1 rules 1 and 4): only `submit` talks to a node. On MainNet and TestNet every key, the hybrid ones and
// the one-seed `k1` of a first sync, is read from a passphrase-sealed store alone (`key_store`). A key file is read, its seed is never printed
// (`KeyMaterial`'s `Debug` redacts it) and never written, and the tool refuses to write its output over the key file.
// ⛔ **No real private key is ever an input of a test or of CI**: every test key below is a throwaway.
//
// The policy check is ON by default: the key must be the network's own (the Foundation set's key at that index, or the city's key in the network's
// table), so a mistaken key is found here and not at the node. `--no-policy-check` turns it off, for a part of an m-of-n set or a network whose set this
// build does not carry, and says so on stderr.
use std::path::Path;

use phase1_math::{AwardTerms, CancelTerms, CityPublicKey, HYBRID_SIGNATURE_BYTES};
use tari_common::configuration::Network;
use tari_core::{
    blocks::{
        agc_block::{StageAction, WireItem},
        genesis_block::agc_genesis_id,
    },
    chain_storage::{
        awards::{SignedAward, SignedCancel},
        city_counters::Roster,
        city_keys::HybridSecret,
        foundation::{
            check_block_form,
            rekey::{FounderKeySet, RekeyEntry},
            term::{build_chunks, empty_root, verify_complete, TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem, TermRemoval},
            FoundationPayment,
            FoundationSignature,
            FoundationSignerSet,
            SignerKey,
            FOUNDATION_SIGNATURE_WIRE_BYTES,
            MAX_FOUNDATION_SIGNATURES,
        },
    },
    consensus::checkpoints::{Checkpoint, CheckpointPolicy},
};

pub use crate::checkpoint_tool::{parse_key_file, KeyMaterial};
// Story 18.19: the tool's command line, its key store and its tests name these two of the node's through THIS module, which the state-reachability guard
// (`agc_state_is_reachable_from_no_live_path`) already names; no other file of the tool joins its allowlist.
pub use tari_core::chain_storage::{
    city_keys::{ed25519_public_of, hybrid_public_of, usable_city_key, CityKeySet},
    foundation::rekey::CityRekeyBatch,
};
/// Tests only: LocalNet's PUBLISHED, worthless Foundation key (both halves' secrets), in a build that carries it.
#[cfg(all(test, feature = "localnet-foundation-signer"))]
pub(crate) fn localnet_foundation_key_for_test() -> CityKeyMaterial {
    let secret = tari_core::chain_storage::foundation::localnet_signer::secret();
    CityKeyMaterial { ed_seed: secret.ed_seed.into(), slh_material: secret.slh_seed_material.into() }
}

/// Tests only: the 32-byte halves of every key of `network`'s Foundation set and founder set as this build carries them (Ed25519 half first, key by key).
#[cfg(test)]
pub(crate) fn role_keys_for_test(network: Network) -> (Vec<[u8; 32]>, Vec<[u8; 32]>) {
    (foundation_keys(network).expect("the Foundation set"), founder_halves(network).expect("the founder set"))
}

/// Tests only: `city`'s public key in `network`'s genesis table.
#[cfg(test)]
pub(crate) fn genesis_city_key_for_test(network: Network, city: u32) -> CityPublicKey {
    *CityKeySet::frozen_for(network).expect("the genesis city keys").get(city).expect("a roster city")
}
use zeroize::{Zeroize, Zeroizing};

use crate::key_store::KeyRole;

/// The network named on a command line (`localnet`, `testnet` or `mainnet`).
pub fn network_of(text: &str) -> Result<Network, String> {
    text.parse().map_err(|e| format!("--network {text:?}: {e:?}"))
}

/// The ONE chain identity every signature here is bound to: the network's AGC genesis hash.
pub fn genesis_of(network: Network) -> [u8; 32] {
    agc_genesis_id(network)
}

// ---- small readers ---------------------------------------------------------------------------------------------------------------

/// `N` bytes from `2N` hex characters.
pub fn unhex<const N: usize>(what: &str, s: &str) -> Result<[u8; N], String> {
    let s = s.trim();
    if s.starts_with("ssh-ed25519") {
        return Err(format!("{what}: expected {} hex characters, got an ssh-ed25519 line{ONE_HALF_ONLY}", 2 * N));
    }
    if s.len() != 2 * N {
        return Err(format!("{what}: expected {} hex characters, got {}", 2 * N, s.len()));
    }
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{what}: not hex"));
    }
    let mut out = [0u8; N];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).map_err(|_| format!("{what}: not hex"))?;
    }
    Ok(out)
}

/// Hex given on the command line, or `@path` naming a file that holds it (whitespace ignored).
pub fn hex_or_file(arg: &str) -> Result<Vec<u8>, String> {
    let text = match arg.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?,
        None => arg.to_string(),
    };
    let compact: String = text.split_whitespace().collect();
    hex::decode(&compact).map_err(|e| format!("not hex: {e}"))
}

/// A key for a signature on `network`, through the one reader (`checkpoint_tool::read_key_file`): a sealed key store, and on LocalNet alone a clear
/// OpenSSH key or hex seed. The passphrase comes from descriptor `passphrase_fd`, or the terminal.
pub fn read_key(network: Network, path: &Path, passphrase_fd: Option<u32>) -> Result<KeyMaterial, String> {
    crate::checkpoint_tool::read_key_file(network, path, &mut || crate::key_store::passphrase(passphrase_fd))
}

/// The seed and the public key it makes. An OpenSSH file carries its public half: if that is not the seed's, the file is damaged or forged, and nothing
/// is signed with it.
fn key_parts(key: &KeyMaterial) -> Result<(Zeroizing<[u8; 32]>, [u8; 32]), String> {
    let public = ed25519_public_of(&key.seed);
    if key.claimed_public.is_some_and(|claimed| claimed != public) {
        return Err("the key file's public half does not match its seed".to_string());
    }
    Ok((key.seed.clone(), public))
}

// ---- a hybrid key: both halves' secrets (Stories 23.3 and 23.4, D-844) ------------------------------------------------------------------

/// **A hybrid key's signing secrets, both halves** (`mechanisms.md` §1.5): the Ed25519 seed and the SLH-DSA-SHA2-128s key generation material (48 bytes).
/// A city's, a Foundation signer's ([`FoundationKeyMaterial`], Story 23.4) and the founder's ([`FounderKeyMaterial`], Story 23.5). Read from a version-2
/// store (`key_store::open_hybrid`), or on LocalNet from the clear form of [`parse_city_key_file`]. Wiped when dropped; `Debug` redacts both.
pub struct CityKeyMaterial {
    pub ed_seed: Zeroizing<[u8; 32]>,
    pub slh_material: Zeroizing<[u8; 48]>,
}

impl std::fmt::Debug for CityKeyMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CityKeyMaterial(<redacted>)")
    }
}

impl CityKeyMaterial {
    /// The secrets as the node's signing type, wiped when dropped.
    pub(crate) fn secret(&self) -> WipedSecret {
        WipedSecret(HybridSecret { ed_seed: *self.ed_seed, slh_seed_material: *self.slh_material })
    }

    /// The hybrid public key these secrets make: one SLH-DSA key generation, about 80 ms.
    pub fn public(&self) -> CityPublicKey {
        hybrid_public_of(&self.ed_seed, &self.slh_material)
    }
}

/// The node's signing type does not wipe itself, so the tool holds it in this and wipes both secrets on drop.
pub(crate) struct WipedSecret(HybridSecret);

impl std::ops::Deref for WipedSecret {
    type Target = HybridSecret;

    fn deref(&self) -> &HybridSecret {
        &self.0
    }
}

impl Drop for WipedSecret {
    fn drop(&mut self) {
        self.0.ed_seed.zeroize();
        self.0.slh_seed_material.zeroize();
    }
}

/// Why an OpenSSH key is no authority key (D-844): said wherever one is given as such.
const ONE_HALF_ONLY: &str =
    ", which holds an Ed25519 key alone: since D-844 every authority key is hybrid (Ed25519 AND SLH-DSA-SHA2-128s); make one with `agc_sign keygen`";

/// A Foundation signer's secrets: the same two-secret form as a city's (Story 23.4).
pub type FoundationKeyMaterial = CityKeyMaterial;

/// The founder's secrets: the same two-secret form again (Story 23.5).
pub type FounderKeyMaterial = CityKeyMaterial;

/// Parses LocalNet's clear form: 160 hex characters (surrounding whitespace allowed), the Ed25519 seed then the SLH-DSA material.
pub fn parse_city_key_file(contents: &[u8]) -> Result<CityKeyMaterial, String> {
    let text = std::str::from_utf8(contents).map_err(|_| "the hybrid key file is not text".to_string())?;
    let trimmed = text.trim();
    if trimmed.len() != 160 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("the hybrid key file is not 160 hex characters (32 bytes of Ed25519 seed, then 48 bytes of SLH-DSA key generation material)".to_string());
    }
    let mut all = Zeroizing::new([0u8; 80]);
    hex::decode_to_slice(trimmed, all.as_mut_slice()).map_err(|e| format!("the hybrid key file does not decode: {e}"))?;
    let (mut ed_seed, mut slh_material) = (Zeroizing::new([0u8; 32]), Zeroizing::new([0u8; 48]));
    ed_seed.copy_from_slice(&all[..32]);
    slh_material.copy_from_slice(&all[32..]);
    Ok(CityKeyMaterial { ed_seed, slh_material })
}

/// **The reader of a city key**: a version-2 sealed store on every network, and on LocalNet alone also the clear form. The passphrase of a store comes
/// from descriptor `passphrase_fd`, or the terminal.
pub fn read_city_key(network: Network, path: &Path, passphrase_fd: Option<u32>) -> Result<CityKeyMaterial, String> {
    read_hybrid_key(network, path, "a city's", passphrase_fd).map(|(key, _)| key)
}

/// **The reader behind `city-key-public`**, which opens any authority's key: the same two forms, and a refusal that names no role. It also gives the role
/// sealed in the store (Story 23.6a); a LocalNet clear key file is `unnamed`.
pub fn read_authority_key(network: Network, path: &Path, passphrase_fd: Option<u32>) -> Result<(CityKeyMaterial, KeyRole), String> {
    read_hybrid_key(network, path, "an authority", passphrase_fd)
}

/// **The reader of a Foundation signer's key** (Story 23.4): the same two forms.
pub fn read_foundation_key(network: Network, path: &Path, passphrase_fd: Option<u32>) -> Result<FoundationKeyMaterial, String> {
    read_hybrid_key(network, path, "a Foundation signer's", passphrase_fd).map(|(key, _)| key)
}

/// **The reader of the founder's key** (Story 23.5), for a checkpoint and for the founder half of a re-key: the same two forms.
pub fn read_founder_key(network: Network, path: &Path, passphrase_fd: Option<u32>) -> Result<FounderKeyMaterial, String> {
    read_hybrid_key(network, path, "the founder's", passphrase_fd).map(|(key, _)| key)
}

fn read_hybrid_key(
    network: Network,
    path: &Path,
    whose: &str,
    passphrase_fd: Option<u32>,
) -> Result<(CityKeyMaterial, KeyRole), String> {
    read_hybrid_key_with(network, path, whose, passphrase_fd.is_some(), &mut || crate::key_store::passphrase(passphrase_fd))
}

/// The one reader of a hybrid key. `passphrase` is asked for a version-2 store ONLY, and only after its header was judged; `passphrase_offered` says the
/// caller named a descriptor, which is refused for a clear file rather than left unread.
fn read_hybrid_key_with(
    network: Network,
    path: &Path,
    whose: &str,
    passphrase_offered: bool,
    passphrase: &mut dyn FnMut() -> Result<Zeroizing<Vec<u8>>, String>,
) -> Result<(CityKeyMaterial, KeyRole), String> {
    use std::io::Read;
    let at = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut bytes = Zeroizing::new(Vec::with_capacity(4097));
    std::fs::File::open(path).map_err(at)?.take(4097).read_to_end(&mut bytes).map_err(at)?;
    if bytes.len() > 4096 {
        return Err(format!("{} is too large to be a hybrid key", path.display()));
    }
    if crate::key_store::is_store(&bytes) {
        let in_file = |e: String| format!("{}: {e}", path.display());
        let version = crate::key_store::judge_header(&bytes).map_err(in_file)?;
        if version == crate::key_store::SEED_FORMAT_VERSION {
            return Err(format!(
                "refused: {} is a version-3 store, a CITY-KEY SEED (Story 6.7a): it holds the master of a network's city keys and signs nothing; derive {whose} key from it with `agc_sign city-derive`",
                path.display()
            ));
        }
        if version != crate::key_store::HYBRID_FORMAT_VERSION {
            return Err(format!(
                "refused: {} is a version-1 store, one Ed25519 seed, and {whose} key is hybrid (D-844): the key must be re-made as hybrid (Story 23.6: `agc_sign keygen`)",
                path.display()
            ));
        }
        let (key, _, role) = crate::key_store::open_hybrid(&bytes, &passphrase()?).map_err(in_file)?;
        return Ok((key, role));
    }
    let openssh = if bytes.starts_with(b"ssh-ed25519") || bytes.starts_with(b"-----BEGIN") {
        format!(". It is an OpenSSH file{ONE_HALF_ONLY}")
    } else {
        String::new()
    };
    if network != Network::LocalNet {
        return Err(format!(
            "refused on {network:?}: {} is not a sealed hybrid key store (Story 23.6): {whose} key is read there from a version-2 store alone, made by `agc_sign keygen` (docs/authority-keys.md §1a){openssh}",
            path.display()
        ));
    }
    let key = parse_city_key_file(&bytes).map_err(|e| format!("{e}{openssh}"))?;
    if passphrase_offered {
        return Err(format!("--passphrase-fd does not apply: {} is a clear key file, not a sealed store", path.display()));
    }
    Ok((key, KeyRole::Unnamed))
}

/// ⛔ The tool never writes its output over the key it was given.
pub fn refuse_to_overwrite_key(out: &Path, key_file: &Path) -> Result<(), String> {
    if same_file(out, key_file) {
        return Err(format!("{} is the key file: the tool never writes over a key", out.display()));
    }
    Ok(())
}

/// ⛔ Nor over ANY key file (Story 18.19: a sealed key store; Story 23.5: a clear one too), whichever key it holds and by whatever path it is named:
/// a file that starts with the store's magic, or that parses as a key file (160 hex characters of hybrid key, 64 hex characters of seed, or a PEM
/// private key), is never an output. (A hard link to a key is caught too: the bytes are read.) Nor is a hybrid PUBLIC file (Story 23.6).
pub fn refuse_to_overwrite_store(out: &Path) -> Result<(), String> {
    use std::io::Read;
    // Only a regular file is opened: reading a pipe would block.
    if !std::fs::metadata(out).is_ok_and(|m| m.is_file()) {
        return Ok(());
    }
    let mut head = Zeroizing::new(Vec::with_capacity(CLEAR_KEY_FILE_MAX_BYTES + 1));
    std::fs::File::open(out)
        .and_then(|f| f.take(CLEAR_KEY_FILE_MAX_BYTES as u64 + 1).read_to_end(&mut head))
        .map_err(|e| format!("{}: {e}", out.display()))?;
    if crate::key_store::is_store(&head) {
        return Err(format!("{} is a sealed key store: the tool never writes over a key store", out.display()));
    }
    if is_clear_key_file(&head) {
        return Err(format!("{} is a key file: the tool never writes over a key", out.display()));
    }
    if head.starts_with(crate::keygen::PUBLIC_FILE_TAG.as_bytes()) {
        return Err(format!("{} is a public key file: the tool never writes over it", out.display()));
    }
    Ok(())
}

/// The most of an existing output that is read, and the most a clear key file that PARSES holds (the bound `read_hybrid_key` reads by, four times over
/// for a PEM file with a comment).
const CLEAR_KEY_FILE_MAX_BYTES: usize = 16 * 1024;

fn is_clear_key_file(contents: &[u8]) -> bool {
    if contents.len() <= CLEAR_KEY_FILE_MAX_BYTES &&
        (parse_city_key_file(contents).is_ok() || crate::checkpoint_tool::parse_key_file(contents).is_ok())
    {
        return true;
    }
    // A passphrase-protected or foreign private key does not parse, and is a key all the same: its PEM header on any line of what was read (a bundle
    // may carry text or a certificate before it, and may be longer than what is read).
    contents.split(|b| *b == b'\n').any(|line| {
        let line = line.trim_ascii();
        line.starts_with(b"-----BEGIN ") && line.ends_with(b"PRIVATE KEY-----")
    })
}

/// ⛔ Nor over an input it was given (`--entries`, `--terms`): `what` names it. (A HARD LINK to the input is a different path to the same file and is
/// caught by `canonicalize` only when the inode is the same path; see DW-889.)
pub fn refuse_to_overwrite(out: &Path, input: &Path, what: &str) -> Result<(), String> {
    if same_file(out, input) {
        return Err(format!("{} is the {what} file you gave: the tool never writes over its input", out.display()));
    }
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

// ---- the term decision builder (moved here from `agc_pay`; `agc_pay term-decide` calls it) -----------------------------------------

/// What a decision file says, before it is sealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionFile {
    pub entries: Vec<TermEntry>,
    pub removals: Vec<TermRemoval>,
}

/// A character a person does not see, or one that changes the order the text around it is shown in (zero-width marks, soft hyphens, line and
/// direction marks, tags, the byte order mark).
fn unseen(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}' |
            '\u{E0000}'..='\u{E007F}'
    )
}

/// Parses the CSV: one entry a line (`#` comments and blank lines allowed): `rate,<city>,<annual amount>` (a roster city re-rated; a city past the
/// roster is an earlier addition's rate), `add,<city>,<zone>,<annual amount>,<key hex 128>` (a hybrid city key, 64 bytes, Story 23.3) and `remove,<city>,<reason code>,<public reason, the rest
/// of the line>`. Entries come back strictly ascending by city; a city named twice (in entries or removals, or in both) is refused here with its line,
/// because the node would refuse it without saying which line.
pub fn parse_decision(text: &str) -> Result<DecisionFile, String> {
    // A terminal obeys control characters: one in a comment can hide the line above it from the person who reads the file before signing it. Other
    // characters are not seen at all, or turn the text around. The two characters of a line's end are the only control ones taken.
    for (i, line) in text.lines().enumerate() {
        if line.chars().any(|c| c.is_control() || unseen(c)) {
            return Err(format!(
                "line {}: a control character (a tab, an escape code or the like), an invisible one or one that changes the reading direction; a comment \
                 holds none either",
                i + 1
            ));
        }
    }
    let (mut entries, mut removals): (Vec<(usize, TermEntry)>, Vec<(usize, TermRemoval)>) = (Vec::new(), Vec::new());
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let t = raw.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let bad = |what: &str| format!("line {line}: {what}: {t:?}");
        let mut f = t.splitn(4, ',').map(str::trim);
        match f.next() {
            Some("rate") => {
                let city = f.next().and_then(|c| c.parse().ok()).ok_or_else(|| bad("rate needs a city index"))?;
                let amount = f.next().and_then(|c| c.parse().ok()).ok_or_else(|| bad("rate needs an annual amount in base units"))?;
                if f.next().is_some() {
                    return Err(bad("rate takes a city and an amount only"));
                }
                entries.push((line, TermEntry::Rate { city, amount }));
            },
            Some("add") => {
                // add,<city>,<zone>,<amount>,<key>: the last two share the splitn tail, so split it again.
                let city = f.next().and_then(|c| c.parse().ok()).ok_or_else(|| bad("add needs a city id"))?;
                let zone = f.next().and_then(|c| c.parse().ok()).ok_or_else(|| bad("add needs a zone 0-4"))?;
                let tail = f.next().ok_or_else(|| bad("add needs an amount and a key"))?;
                let (amount, key) = tail.split_once(',').ok_or_else(|| bad("add needs an amount and a key"))?;
                let amount = amount.trim().parse().map_err(|_| bad("add needs an annual amount in base units"))?;
                let key = unhex::<64>("add's key", key.trim()).map_err(|e| bad(&e))?;
                entries.push((line, TermEntry::Add { city, zone, amount, key }));
            },
            Some("remove") => {
                let city = f.next().and_then(|c| c.parse().ok()).ok_or_else(|| bad("remove needs a city index"))?;
                let reason_code = f.next().and_then(|c| c.parse().ok()).ok_or_else(|| bad("remove needs a reason code (0-65535)"))?;
                let reason = f.next().ok_or_else(|| bad("remove needs a public reason: the chain requires one"))?;
                if reason.is_empty() {
                    return Err(bad("remove needs a public reason: the chain requires one"));
                }
                removals.push((line, TermRemoval { city, reason_code, reason_text: reason.as_bytes().to_vec() }));
            },
            _ => return Err(bad("a line starts with rate, add or remove")),
        }
    }
    entries.sort_by_key(|(_, e)| e.city());
    removals.sort_by_key(|(_, r)| r.city);
    let mut seen = std::collections::BTreeMap::new();
    for (line, city) in entries.iter().map(|(l, e)| (*l, e.city())).chain(removals.iter().map(|(l, r)| (*l, r.city))) {
        if let Some(first) = seen.insert(city, line) {
            return Err(format!("line {line}: city {city} is already named on line {first}"));
        }
    }
    Ok(DecisionFile { entries: entries.into_iter().map(|(_, e)| e).collect(), removals: removals.into_iter().map(|(_, r)| r).collect() })
}

/// Why `verify_complete` cannot judge this decision here, if it cannot: a `rate` entry for a city past the genesis roster re-rates an EARLIER decision's
/// addition, which only the node knows. The decision is then built on the file's word and the node's own check is the rule.
pub fn unverified_note(file: &DecisionFile) -> Option<String> {
    let roster = Roster::frozen().ok()?;
    let off: Vec<u32> = file
        .entries
        .iter()
        .filter_map(|e| match e {
            TermEntry::Rate { city, .. } if roster.get(*city).is_none() => Some(*city),
            _ => None,
        })
        .collect();
    (!off.is_empty()).then(|| {
        format!(
            "the local check (verify_complete) was SKIPPED: rate entries for cities {off:?} are past the genesis roster and re-rate earlier additions only the node knows. The total assumes each has no earlier-set rate; the node will judge the decision."
        )
    })
}

/// The unsigned seal and the chunks of a decision: the chunks, their Merkle root and the seal's `total` (the ceiling, plus each rate entry's difference
/// from the genesis rate, plus each addition's amount: `verify_complete`'s own rule), all judged by the node's `verify_complete` and the forms the chain
/// checks, so a decision that would be refused on the chain is refused here. With `unchecked` the local judgments become warnings (Story 10.7).
pub fn build_decision_with(
    boundary: u32,
    revision: u32,
    file: &DecisionFile,
    unchecked: bool,
) -> Result<(TermDecisionSeal, Vec<TermDecisionChunk>), String> {
    build_decision_as("agc_sign", boundary, revision, file, unchecked)
}

/// [`build_decision_with`] printing its warnings under the name of the calling tool (`agc_pay: warning: ...` as `agc_pay` always printed them, so no matcher of
/// that text breaks).
pub fn build_decision_as(
    who: &str,
    boundary: u32,
    revision: u32,
    file: &DecisionFile,
    unchecked: bool,
) -> Result<(TermDecisionSeal, Vec<TermDecisionChunk>), String> {
    if boundary == 0 || boundary % phase1_math::DECISION_TERM_EPOCHS != 0 {
        return Err(format!("--boundary {boundary} is not a positive multiple of {} (the first epoch of a term)", phase1_math::DECISION_TERM_EPOCHS));
    }
    if revision == 0 || revision > phase1_math::TERM_SEAL_MAX_REVISIONS {
        return Err(format!("--revision {revision} is outside 1..={} (the most revisions a boundary may have)", phase1_math::TERM_SEAL_MAX_REVISIONS));
    }
    let roster = Roster::frozen().map_err(|e| e.to_string())?;
    let rate_of = |c: u32| roster.get(c).map(|r| r.genesis_rate());
    let mut total = i128::try_from(phase1_math::CITY_ACCRUAL_CEILING).map_err(|e| e.to_string())?;
    for e in &file.entries {
        total += match (e, rate_of(e.city())) {
            (TermEntry::Rate { amount, .. }, Some(rate)) => i128::from(*amount) - i128::try_from(rate).map_err(|e| e.to_string())?,
            // A rate for a city past the roster re-rates an earlier addition (its default is zero); an add is a whole new amount.
            (e, _) => i128::from(e.amount()),
        };
    }
    let total = u64::try_from(total).map_err(|_| format!("the decision's total {total} does not fit a seal (it must be 0 to u64::MAX)"))?;
    let (chunks, root) = build_chunks(boundary, revision, &file.entries).map_err(|e| e.to_string())?;
    let seal = TermDecisionSeal {
        boundary_epoch: boundary,
        revision,
        chunk_count: u32::try_from(chunks.len()).map_err(|_| "too many chunks".to_string())?,
        merkle_root: if chunks.is_empty() { empty_root() } else { root },
        total,
        removals: file.removals.clone(),
        signatures: Vec::new(),
    };
    let judge = |what: Result<(), String>| -> Result<(), String> {
        match what {
            Err(e) if unchecked => {
                eprintln!("{who}: warning (--unchecked): {e}");
                Ok(())
            },
            other => other,
        }
    };
    judge(seal.check_form().map_err(|e| format!("the seal would be refused: {e}")))?;
    for c in &chunks {
        judge(c.check_form().map_err(|e| format!("chunk {} would be refused: {e}", c.index)))?;
    }
    match unverified_note(file) {
        None => judge(verify_complete(&seal, &chunks, &rate_of).map_err(|e| format!("the decision would be refused: {e}")))?,
        Some(why) => eprintln!("{who}: warning: {why}"),
    }
    Ok((seal, chunks))
}

// ---- the items --------------------------------------------------------------------------------------------------------------------

/// What an item is, as the tool names it on a command line (`--kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    FoundationPayment,
    TermSeal,
    TermChunk,
    Award,
    Cancel,
    StageAction,
    Checkpoint,
    /// Story 18.19: a city re-key batch (Story 16.24's format).
    Rekey,
}

impl Kind {
    pub const ALL: [Kind; 8] = [
        Kind::FoundationPayment,
        Kind::TermSeal,
        Kind::TermChunk,
        Kind::Award,
        Kind::Cancel,
        Kind::StageAction,
        Kind::Checkpoint,
        Kind::Rekey,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::FoundationPayment => "foundation-payment",
            Kind::TermSeal => "term-seal",
            Kind::TermChunk => "term-chunk",
            Kind::Award => "award",
            Kind::Cancel => "cancel",
            Kind::StageAction => "stage-action",
            Kind::Checkpoint => "checkpoint",
            Kind::Rekey => "rekey",
        }
    }

    pub fn parse(text: &str) -> Result<Kind, String> {
        Kind::ALL
            .into_iter()
            .find(|k| k.name() == text)
            .ok_or_else(|| format!("--kind {text:?}: one of {}", Kind::ALL.map(Kind::name).join(", ")))
    }
}

/// One item the tool made or reads: the very types the node decodes and verifies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Payment(FoundationPayment),
    Seal(TermDecisionSeal),
    Chunk(TermDecisionChunk),
    Award(SignedAward),
    Cancel(SignedCancel),
    Stage(StageAction),
    Checkpoint(Checkpoint),
    Rekey(CityRekeyBatch),
}

/// The ONE kind the bytes are, from the kinds that could read them: with `kind` it must be that one; without it, exactly one reader may accept them, and
/// the tool refuses to guess between two.
fn pick_one(candidates: Vec<Item>, kind: Option<Kind>, len: usize) -> Result<Item, String> {
    let candidates: Vec<Item> = candidates.into_iter().filter(|item| kind.map_or(true, |k| item.kind() == k)).collect();
    match candidates.len() {
        1 => Ok(candidates.into_iter().next().expect("one")),
        0 => Err(match kind {
            Some(k) => format!("{len} bytes are not a {}", k.name()),
            None => format!("{len} bytes are not any item this tool reads"),
        }),
        _ => Err(format!(
            "{len} bytes read as more than one kind ({}): name it with --kind",
            candidates.iter().map(|c| c.kind().name()).collect::<Vec<_>>().join(", ")
        )),
    }
}

fn exact<T: WireItem>(bytes: &[u8]) -> Option<T> {
    let mut rest = bytes;
    let item = T::read_wire(&mut rest).ok()?;
    rest.is_empty().then_some(item)
}

impl Item {
    pub fn kind(&self) -> Kind {
        match self {
            Item::Payment(_) => Kind::FoundationPayment,
            Item::Seal(_) => Kind::TermSeal,
            Item::Chunk(_) => Kind::TermChunk,
            Item::Award(_) => Kind::Award,
            Item::Cancel(_) => Kind::Cancel,
            Item::Stage(_) => Kind::StageAction,
            Item::Checkpoint(_) => Kind::Checkpoint,
            Item::Rekey(_) => Kind::Rekey,
        }
    }

    /// The item's canonical wire bytes: the node's own encoding (`WireItem`, `TermItem`, `Checkpoint::to_wire`).
    pub fn to_wire(&self) -> Result<Vec<u8>, String> {
        let one = |item: &dyn Fn(&mut Vec<u8>)| {
            let mut out = Vec::new();
            item(&mut out);
            out
        };
        Ok(match self {
            Item::Payment(p) => one(&|o| p.write_wire(o)),
            Item::Seal(s) => TermItem::Seal(s.clone()).to_wire(),
            Item::Chunk(c) => TermItem::Chunk(c.clone()).to_wire(),
            Item::Award(a) => one(&|o| a.write_wire(o)),
            Item::Cancel(c) => one(&|o| c.write_wire(o)),
            Item::Stage(s) => one(&|o| s.write_wire(o)),
            Item::Checkpoint(c) => c.to_wire().map_err(|e| e.to_string())?,
            Item::Rekey(b) => TermItem::Rekey(b.clone()).to_wire(),
        })
    }

    /// Reads one item whole. With `kind` it must be that kind. Without it, the bytes must read as EXACTLY one kind (every reader refuses a leftover
    /// byte), and if two kinds could read them, the tool refuses to guess: say `--kind`.
    pub fn from_wire(bytes: &[u8], kind: Option<Kind>) -> Result<Item, String> {
        let candidates: Vec<Item> = [
            exact::<FoundationPayment>(bytes).map(Item::Payment),
            match TermItem::read_wire(&mut &bytes[..]) {
                Ok(item) if item.wire_len() == bytes.len() => match item {
                    TermItem::Seal(s) => Some(Item::Seal(s)),
                    TermItem::Chunk(c) => Some(Item::Chunk(c)),
                    TermItem::Rekey(b) => Some(Item::Rekey(b)),
                },
                _ => None,
            },
            exact::<SignedAward>(bytes).map(Item::Award),
            exact::<SignedCancel>(bytes).map(Item::Cancel),
            exact::<StageAction>(bytes).map(Item::Stage),
            Checkpoint::from_wire(bytes).ok().map(Item::Checkpoint),
        ]
        .into_iter()
        .flatten()
        .collect();
        pick_one(candidates, kind, bytes.len())
    }

    /// What the item SAYS, for an operator to read before a real key signs it or a node takes it: the fields the signature covers, in plain form.
    pub fn fields(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Item::Payment(p) => json!({
                "seq": p.seq, "amount": p.amount, "recipient_pk": hex::encode(p.pk), "tag": hex::encode(p.tag_field),
                "purpose": String::from_utf8_lossy(&p.purpose), "fee": p.fee, "expiry_height": p.expiry_height,
                "signer_indices": p.signatures.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            }),
            Item::Seal(s) => json!({
                "boundary_epoch": s.boundary_epoch, "revision": s.revision, "chunk_count": s.chunk_count, "merkle_root": hex::encode(s.merkle_root),
                "total": s.total.to_string(), "removals": s.removals.iter().map(|r| json!({"city": r.city, "code": r.reason_code, "reason": String::from_utf8_lossy(&r.reason_text)})).collect::<Vec<_>>(),
                "signer_indices": s.signatures.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            }),
            Item::Chunk(c) => json!({
                "boundary_epoch": c.boundary_epoch, "index": c.index, "entries": c.entries.iter().map(entry_fields).collect::<Vec<_>>(),
            }),
            Item::Award(a) => award_fields(&a.terms),
            Item::Cancel(c) => cancel_fields(&c.terms),
            Item::Stage(StageAction::Sync { c, k1_public, payee, .. }) => sync_fields(c, k1_public, payee),
            Item::Stage(StageAction::Release { c, bps, .. }) => json!({"stage": "release", "commitment": hex::encode(c), "bps": bps}),
            Item::Checkpoint(c) => {
                let mut fields = checkpoint_fields(c.height, c.block_hash.as_slice());
                fields["signers"] = json!(c.signatures.len());
                fields
            },
            Item::Rekey(b) => rekey_fields(b),
        }
    }

    /// How many signatures the item carries (an item with no signature of its own says 0).
    pub fn signature_count(&self) -> usize {
        match self {
            Item::Payment(p) => p.signatures.len(),
            Item::Seal(s) => s.signatures.len(),
            Item::Award(_) | Item::Cancel(_) => 1,
            Item::Stage(StageAction::Sync { .. }) => 1,
            Item::Stage(StageAction::Release { .. }) | Item::Chunk(_) => 0,
            Item::Checkpoint(c) => c.signatures.len(),
            Item::Rekey(b) => b.foundation_signatures.len() + b.founder_signatures.len(),
        }
    }
}

// The fields of the items whose whole content is known before a signature is made: the command line shows these first, and `fields` reads the same.

pub fn award_fields(terms: &AwardTerms) -> serde_json::Value {
    serde_json::json!({
        "city": terms.city, "total": terms.total.to_string(), "expiry_epoch": terms.expiry_epoch, "code": hex::encode(terms.code),
        "commitment": hex::encode(terms.commitment), "schedule": terms.schedule,
    })
}

pub fn cancel_fields(terms: &CancelTerms) -> serde_json::Value {
    serde_json::json!({"city": terms.city, "code": hex::encode(terms.code), "commitment": hex::encode(terms.commitment)})
}

pub fn sync_fields(c: &[u8; 32], k1_public: &[u8; 32], payee: &[u8; 32]) -> serde_json::Value {
    serde_json::json!({"stage": "sync", "commitment": hex::encode(c), "k1_public": hex::encode(k1_public), "payee": hex::encode(payee)})
}

pub fn checkpoint_fields(height: u64, block_hash: &[u8]) -> serde_json::Value {
    serde_json::json!({"height": height, "block_hash": hex::encode(block_hash)})
}

/// One entry of a term decision, every part of it: an amount moved between two cities, or a changed key, leaves the seal's total as it was.
fn entry_fields(e: &TermEntry) -> serde_json::Value {
    match e {
        TermEntry::Rate { city, amount } => serde_json::json!({"action": "rate", "city": city, "annual_amount": amount}),
        TermEntry::Add { city, zone, amount, key } => {
            serde_json::json!({"action": "add", "city": city, "zone": zone, "annual_amount": amount, "key": hex::encode(key)})
        },
    }
}

// ---- signing ---------------------------------------------------------------------------------------------------------------------

/// How a signing subcommand runs.
#[derive(Debug, Clone, Copy)]
pub struct SignContext {
    pub network: Network,
    /// For a Foundation item: which signer of the set this key is.
    pub signer_index: u32,
    /// Sign one part of an m-of-n set: the threshold is not judged (the policy still names the key at its index).
    pub partial: bool,
    /// The key must be the network's own; off with `--no-policy-check`.
    pub policy_check: bool,
}

/// What a Foundation payment says before it is signed.
#[derive(Debug, Clone)]
pub struct PaymentSpec {
    pub seq: u64,
    pub amount: u64,
    pub to_pk: [u8; 32],
    pub tag: [u8; 32],
    pub purpose: Vec<u8>,
    /// `None`: the floor for `threshold` signatures.
    pub fee: Option<u64>,
    pub expiry_height: u64,
    /// The signatures the fee floor is counted for (`wire_size` counts each). `None`: the network's Foundation set's threshold, or 1 where this build has
    /// no set for the network.
    pub threshold: Option<u32>,
}

/// The network's Foundation set, as a refusal reason when this build does not carry one.
fn foundation_set(network: Network) -> Result<FoundationSignerSet, String> {
    FoundationSignerSet::genesis_for(network).map_err(|e| format!("this build has no Foundation signer set for {network:?}: {e}"))
}

/// The Foundation policy check: the key must be the set's key at `cx.signer_index`. Returns the set when the check is on.
fn foundation_policy(cx: &SignContext, key: &FoundationKeyMaterial) -> Result<Option<FoundationSignerSet>, String> {
    if !cx.policy_check {
        eprintln!("warning: --no-policy-check: the key is NOT checked against {:?}'s Foundation signer set", cx.network);
        return Ok(None);
    }
    let set = foundation_set(cx.network)?;
    let named = usize::try_from(cx.signer_index).ok().and_then(|i| set.signers().get(i));
    match named {
        None => Err(format!(
            "a node on {:?} would refuse this: signer index {} is not one of the set's {} signer(s)",
            cx.network,
            cx.signer_index,
            set.signers().len()
        )),
        // The public key is made (one SLH-DSA key generation, about 80 ms) only when the policy is on.
        Some(set_key) => {
            let public = key.public();
            if *set_key != public {
                return Err(format!(
                    "a node on {:?} would refuse this: the key ({}) is not the {:?} Foundation signer at index {} (pass --no-policy-check to sign anyway)",
                    cx.network,
                    hex::encode(public),
                    cx.network,
                    cx.signer_index
                ));
            }
            Ok(Some(set))
        },
    }
}

/// **A Foundation payment, signed.** The fee is fixed BEFORE the first signature (it is inside what is signed) at the floor for `threshold` signatures, so
/// every partial of an m-of-n payment signs the same fee. Judged by the chain's own form rules first, and (unless `partial`) by its own signature rule after.
pub fn sign_payment(cx: &SignContext, key: &FoundationKeyMaterial, spec: &PaymentSpec) -> Result<FoundationPayment, String> {
    sign_payment_asked(cx, key, spec, &mut |_| Ok(()))
}

/// [`sign_payment`] that hands the unsigned payment, fee and all, to `ask` before it signs: its `Err` stops there with those words.
pub fn sign_payment_asked(
    cx: &SignContext,
    key: &FoundationKeyMaterial,
    spec: &PaymentSpec,
    ask: &mut dyn FnMut(&Item) -> Result<(), String>,
) -> Result<FoundationPayment, String> {
    let genesis = genesis_of(cx.network);
    let threshold = spec.threshold.or_else(|| foundation_set(cx.network).ok().map(|s| s.threshold())).unwrap_or(1);
    // The placeholders below are allocated from this number: a threshold no item can carry (0, or more than `MAX_FOUNDATION_SIGNATURES`, D-846) is refused
    // BEFORE anything is allocated, never a gigabyte of placeholders.
    if threshold == 0 || usize::try_from(threshold).map_or(true, |t| t > MAX_FOUNDATION_SIGNATURES) {
        return Err(format!(
            "--threshold {threshold}: an item carries at most {MAX_FOUNDATION_SIGNATURES} Foundation signatures, so a threshold is 1 to {MAX_FOUNDATION_SIGNATURES}"
        ));
    }
    let mut p = FoundationPayment {
        seq: spec.seq,
        amount: spec.amount,
        pk: spec.to_pk,
        tag_field: spec.tag,
        purpose: spec.purpose.clone(),
        fee: 0,
        expiry_height: spec.expiry_height,
        // Placeholders, so `wire_size` and the fee floor count the signatures the finished payment will carry.
        signatures: (0..threshold).map(|i| (i, [0u8; HYBRID_SIGNATURE_BYTES])).collect(),
    };
    p.fee = match spec.fee {
        Some(f) => f,
        None => u64::try_from(p.fee_floor()).map_err(|_| "the fee floor does not fit a u64".to_string())?,
    };
    check_block_form(std::slice::from_ref(&p)).map_err(|e| format!("a node on {:?} would refuse this payment: {e}", cx.network))?;
    let set = foundation_policy(cx, key)?;
    p.signatures.clear();
    ask(&Item::Payment(p.clone()))?;
    p.sign_as(&genesis, cx.signer_index, &key.secret());
    if let (Some(set), false) = (&set, cx.partial) {
        p.verify_signatures(set, &genesis).map_err(|e| {
            format!("a node on {:?} would refuse this payment: {e} (to sign one part of an m-of-n set, pass --partial and join the parts with `combine`)", cx.network)
        })?;
    }
    Ok(p)
}

/// **A Foundation term decision, built and its seal signed.** The decision is judged by the node's own `verify_complete` BEFORE it is signed. The chunks
/// are unsigned (the seal's Merkle root commits them).
pub fn sign_term_seal(
    cx: &SignContext,
    key: &FoundationKeyMaterial,
    boundary: u32,
    revision: u32,
    csv: &str,
) -> Result<(TermDecisionSeal, Vec<TermDecisionChunk>), String> {
    sign_term_seal_asked(cx, key, boundary, revision, csv, &mut |_| Ok(()))
}

/// [`sign_term_seal`] that hands the unsigned seal and every chunk to `ask` before it signs: its `Err` stops there with those words.
pub fn sign_term_seal_asked(
    cx: &SignContext,
    key: &FoundationKeyMaterial,
    boundary: u32,
    revision: u32,
    csv: &str,
    ask: &mut dyn FnMut(&[Item]) -> Result<(), String>,
) -> Result<(TermDecisionSeal, Vec<TermDecisionChunk>), String> {
    let genesis = genesis_of(cx.network);
    let (mut seal, chunks) = build_decision_with(boundary, revision, &parse_decision(csv)?, false)?;
    let set = foundation_policy(cx, key)?;
    let items: Vec<Item> = std::iter::once(Item::Seal(seal.clone())).chain(chunks.iter().cloned().map(Item::Chunk)).collect();
    ask(&items)?;
    seal.sign_as(&genesis, cx.signer_index, &key.secret());
    // Again with the signature on it: a seal that fits unsigned may not fit signed (a signature is 7,924 bytes, Story 23.4).
    seal.check_form().map_err(|e| format!("a node on {:?} would refuse this seal: {e}", cx.network))?;
    // A partial seal is joined by another signature (D-846: two at most). Room for it is asked for now, before a second signer signs a seal that could
    // never be joined.
    if cx.partial {
        let joined = seal.wire_len() + FOUNDATION_SIGNATURE_WIRE_BYTES * MAX_FOUNDATION_SIGNATURES.saturating_sub(seal.signatures.len());
        if joined > phase1_math::TERM_SEAL_MAX_BYTES {
            return Err(format!(
                "a node on {:?} would refuse the joined seal: with a second signature it is {joined} bytes, the most is {} (carry fewer removals)",
                cx.network,
                phase1_math::TERM_SEAL_MAX_BYTES
            ));
        }
    }
    if let (Some(set), false) = (&set, cx.partial) {
        seal.verify_signatures(set, &genesis).map_err(|e| {
            format!("a node on {:?} would refuse this seal: {e} (to sign one part of an m-of-n set, pass --partial and join the parts with `combine`)", cx.network)
        })?;
    }
    Ok((seal, chunks))
}

/// The city policy check: the key must be the network's table's key for the city.
fn city_policy(network: Network, city: u32, key: &CityKeyMaterial, policy_check: bool) -> Result<(), String> {
    if !policy_check {
        eprintln!("warning: --no-policy-check: the key is NOT checked against {network:?}'s city key table");
        return Ok(());
    }
    let table = CityKeySet::frozen_for(network).map_err(|e| format!("{network:?}'s city key table cannot be read: {e}"))?;
    match table.get(city) {
        None => Err(format!("a node on {network:?} would refuse this: city {city} is not in its key table")),
        // The public key is made (one SLH-DSA key generation, about 80 ms) only when the policy is on.
        Some(table_key) if *table_key != key.public() => Err(format!(
            "a node on {network:?} would refuse this: the key in {network:?}'s table for city {city} is not this key (pass --no-policy-check to sign anyway)"
        )),
        Some(_) => Ok(()),
    }
}

/// **A city's award, signed** with the city's key: both halves, over the digest the verifier computes (Story 23.3).
pub fn sign_award(network: Network, policy_check: bool, key: &CityKeyMaterial, terms: AwardTerms) -> Result<SignedAward, String> {
    terms.validate_shape().map_err(|e| format!("the award is not well formed: {e}"))?;
    city_policy(network, terms.city, key, policy_check)?;
    Ok(SignedAward::sign(terms, &genesis_of(network), &key.secret()))
}

/// Tests only (Story 18.14): an award signed with a throwaway key, so a test of another module can put one in a block without naming the award store's types.
#[cfg(test)]
pub(crate) fn award_for_test(network: Network, terms: AwardTerms) -> SignedAward {
    SignedAward::sign(terms, &genesis_of(network), &HybridSecret { ed_seed: [7u8; 32], slh_seed_material: [8u8; 48] })
}

/// **A city's cancellation, signed** with the city's key (both halves, Story 23.3).
pub fn sign_cancel(network: Network, policy_check: bool, key: &CityKeyMaterial, terms: CancelTerms) -> Result<SignedCancel, String> {
    city_policy(network, terms.city, key, policy_check)?;
    Ok(SignedCancel::sign(terms, &genesis_of(network), &key.secret()))
}

/// `K1`, the public half of the sync key: a part of what a first sync says, shown before it is signed.
pub fn k1_public(key: &KeyMaterial) -> Result<[u8; 32], String> {
    key_parts(key).map(|(_, public)| public)
}

/// **The first sync of the award `c`**, signed with its chain key `k1` (the key file holds `k1`'s 32-byte seed). `K1` and the signature go out; `k1`
/// never does. There is no policy to check here: the node binds `K1` to the award through `C`.
pub fn sign_sync(network: Network, key: &KeyMaterial, c: [u8; 32], payee: [u8; 32]) -> Result<StageAction, String> {
    let (seed, _) = key_parts(key)?;
    Ok(StageAction::first_sync(&genesis_of(network), c, &seed, payee))
}

/// **A founder checkpoint, signed** (`checkpoint_tool::sign_to_wire`, which signs the node's own checkpoint digest and nothing else).
pub fn sign_checkpoint_item(network: Network, policy_check: bool, key: &FounderKeyMaterial, height: u64, hash: [u8; 32]) -> Result<Checkpoint, String> {
    if !policy_check {
        eprintln!("warning: --no-policy-check: the key is NOT checked against {network:?}'s founder key set");
    }
    let wire = crate::checkpoint_tool::sign_to_wire(network, height, hash, key, policy_check)?;
    Checkpoint::from_wire(&wire).map_err(|e| e.to_string())
}

// ---- a city re-key batch, in two halves (Story 18.19, D-812 item 3; the format and both digests are Story 16.24's) ------------------

/// What a batch of one entry says before either half is signed.
#[derive(Debug, Clone)]
pub struct RekeySpec {
    pub city: u32,
    /// The city's new key: the 64-byte hybrid key (Story 23.3).
    pub new_key: CityPublicKey,
    pub revision: u32,
    pub not_after_epoch: u32,
    pub reason_code: u16,
    pub reason: Vec<u8>,
}

/// The founder checkpoint set's hybrid keys on `network` (`CheckpointPolicy::for_network`, the one place they are read): empty where there is none.
fn founder_keys(network: Network) -> Result<Vec<CityPublicKey>, String> {
    Ok(CheckpointPolicy::for_network(network).map_err(|e| e.to_string())?.keys().to_vec())
}

/// Both 32-byte halves of every founder key of `network`.
fn founder_halves(network: Network) -> Result<Vec<[u8; 32]>, String> {
    Ok(founder_keys(network)?
        .iter()
        .flat_map(|k| {
            let (ed, slh) = phase1_math::key_halves(k);
            [*ed, *slh]
        })
        .collect())
}

/// The Foundation set's keys on `network`, both 32-byte halves of every signer. ⛔ A build with no set for the network is an ERROR, never "no keys": the other-role refusal and the new-key
/// check would otherwise pass in silence.
fn foundation_keys(network: Network) -> Result<Vec<[u8; 32]>, String> {
    Ok(foundation_set(network)?.halves().collect())
}

/// **One unsigned batch**, the body both halves read and sign. Refused here, before anybody signs it (one bad entry costs the day): the chain's form
/// rules, revision 0, a new key that is not a usable hybrid key, and one this build already knows on `network` (a genesis city key, a Foundation
/// or founder key). The revision against the city's record, the keys earlier re-keys and decisions gave, the roster and the epoch window are the
/// node's: only it holds them.
pub fn make_rekey(network: Network, spec: &RekeySpec) -> Result<CityRekeyBatch, String> {
    let batch = CityRekeyBatch {
        not_after_epoch: spec.not_after_epoch,
        reason_code: spec.reason_code,
        reason_text: spec.reason.clone(),
        entries: vec![RekeyEntry { city: spec.city, new_key: spec.new_key, revision: spec.revision }],
        foundation_signatures: Vec::new(),
        founder_signatures: Vec::new(),
    };
    batch.check_form().map_err(|e| format!("a node would refuse this batch: {e}"))?;
    if spec.revision == 0 {
        return Err("--revision is the city's latest revision + 1: the first re-key is 1".to_string());
    }
    usable_city_key(&spec.new_key).map_err(|e| format!("the new key is not a usable hybrid key: {e}"))?;
    // Story 23.3 (D-844): "never re-used" is per HALF: neither the Ed25519 half nor the SLH-DSA half may be any genesis city key's, a Foundation signer's or a founder key's.
    let (ed, slh) = phase1_math::key_halves(&spec.new_key);
    let table = CityKeySet::frozen_for(network).map_err(|e| format!("{network:?}'s city key table cannot be read: {e}"))?;
    if table.iter().any(|k| {
        let (e, s) = phase1_math::key_halves(k);
        [ed, slh].iter().any(|h| *h == e || *h == s)
    }) {
        return Err(format!("a half of the new key is a half of a city key of {network:?}'s genesis table: a node would refuse it"));
    }
    let (foundation, founder) = (foundation_keys(network)?, founder_halves(network)?);
    if [ed, slh].iter().any(|h| foundation.contains(h) || founder.contains(h)) {
        return Err(format!("a half of the new key is a Foundation or founder key of {network:?}: a node would refuse it"));
    }
    Ok(batch)
}

/// Which half of a batch a command signs. There is no way to ask for both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RekeyRole {
    Foundation,
    Founder,
}

impl RekeyRole {
    pub fn name(self) -> &'static str {
        match self {
            RekeyRole::Foundation => "Foundation",
            RekeyRole::Founder => "founder",
        }
    }
}

/// The ONE key a re-key signing command takes, and with it the half it signs. Both are hybrid keys (Stories 23.4 and 23.5).
#[derive(Clone, Copy)]
pub enum RekeyKey<'a> {
    Foundation(&'a FoundationKeyMaterial),
    Founder(&'a FounderKeyMaterial),
}

impl RekeyKey<'_> {
    pub fn role(&self) -> RekeyRole {
        match self {
            RekeyKey::Foundation(_) => RekeyRole::Foundation,
            RekeyKey::Founder(_) => RekeyRole::Founder,
        }
    }
}

/// **Signs ONE half of `batch` as signer `cx.signer_index`**, with the node's own signing function for that role. Refused before signing:
/// a batch the chain's form rules refuse; a signer index of this role that is already signed (for the founder half, ANY signature: it carries exactly one,
/// D-846); a key one of whose halves is the OTHER role's on this network; a key either of whose halves already made a signature of the other half in this
/// file (these two hold with the policy check off); and, with the policy check on, a key that is not the role's set's key at that index. ⚠️ None of this
/// can know what a machine holds: that the two keys never meet is a rule of custody (`docs/authority-keys.md` §1 rule 2); the tool takes one key,
/// writes none, and refuses to make both halves with one.
pub fn sign_rekey_half(cx: &SignContext, key: RekeyKey<'_>, batch: &mut CityRekeyBatch) -> Result<(), String> {
    let role = key.role();
    let genesis = genesis_of(cx.network);
    batch.check_form().map_err(|e| format!("a node on {:?} would refuse this batch: {e}", cx.network))?;
    let taken = match role {
        RekeyRole::Foundation => batch.foundation_signatures.iter().any(|(index, _)| *index == cx.signer_index).then_some(cx.signer_index),
        // The founder half carries exactly one signature (D-846): a second, at any index, is refused here and by the node.
        RekeyRole::Founder => batch.founder_signatures.first().map(|(index, _)| *index),
    };
    if let Some(index) = taken {
        return Err(format!(
            "refused: the {} half at signer index {index} is already signed in this batch: the tool never replaces a signature (to sign again, start from an unsigned copy)",
            role.name()
        ));
    }
    let one_key_both = |why: &str| {
        Err(format!("refused: {why}: one key may not sign both halves of a re-key (the {} half needs the {0} key)", role.name()))
    };
    const OTHER_ROLE: &str = "this key belongs to the other role on this network";
    const SIGNED_OTHER: &str = "this key already signed the other half in this file";
    match key {
        RekeyKey::Foundation(key) => {
            let public = key.public();
            let (ed, slh) = phase1_math::key_halves(&public);
            let founder = founder_halves(cx.network)?;
            if founder.contains(ed) || founder.contains(slh) {
                return one_key_both(OTHER_ROLE);
            }
            if batch.founder_half_signed_by_ed25519(&genesis, ed) || batch.founder_half_signed_by_slh_dsa(&genesis, &public) {
                return one_key_both(SIGNED_OTHER);
            }
            foundation_policy(cx, key)?;
            batch.sign_foundation_as(&genesis, cx.signer_index, &key.secret());
        },
        RekeyKey::Founder(key) => {
            let public = key.public();
            let (ed, slh) = phase1_math::key_halves(&public);
            let foundation = foundation_keys(cx.network)?;
            if foundation.contains(ed) || foundation.contains(slh) {
                return one_key_both(OTHER_ROLE);
            }
            if batch.foundation_half_signed_by_ed25519(&genesis, ed) || batch.foundation_half_signed_by_slh_dsa(&genesis, &public) {
                return one_key_both(SIGNED_OTHER);
            }
            founder_policy(cx, &public)?;
            batch.sign_founder_as(&genesis, cx.signer_index, &key.secret());
        },
    }
    Ok(())
}

/// The founder policy check: the key must be the founder set's key at `cx.signer_index`.
fn founder_policy(cx: &SignContext, public: &CityPublicKey) -> Result<(), String> {
    if !cx.policy_check {
        eprintln!("warning: --no-policy-check: the key is NOT checked against {:?}'s founder key set", cx.network);
        return Ok(());
    }
    let keys = founder_keys(cx.network)?;
    match usize::try_from(cx.signer_index).ok().and_then(|i| keys.get(i)) {
        Some(key) if key == public => Ok(()),
        _ => Err(format!(
            "a node on {:?} would refuse this: the key ({}) is not the {:?} founder key at index {} of {} (pass --no-policy-check to sign anyway)",
            cx.network,
            hex::encode(public),
            cx.network,
            cx.signer_index,
            keys.len()
        )),
    }
}

/// What an operator or a signer reads of a batch. A reason the form rules refuse is shown as hex: it is never sent to a terminal as text.
fn rekey_fields(b: &CityRekeyBatch) -> serde_json::Value {
    use serde_json::json;
    let reason = match b.check_form() {
        Ok(()) => String::from_utf8_lossy(&b.reason_text).into_owned(),
        Err(_) => format!("(not shown as text: the batch's form is refused) hex {}", hex::encode(&b.reason_text)),
    };
    json!({
        "not_after_epoch": b.not_after_epoch, "reason_code": b.reason_code, "reason": reason,
        "entries": b.entries.iter().map(|e| json!({"city": e.city, "new_key": hex::encode(e.new_key), "revision": e.revision})).collect::<Vec<_>>(),
        "foundation_signer_indices": b.foundation_signatures.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        "founder_signer_indices": b.founder_signatures.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
    })
}

/// **The node's own offline check of a batch** (`CityRekeyBatch::verify_halves`: the form rules, both signature sets under their own tags, and the
/// two-roles rule), under the network's sets or the keys given for either role. The epoch window, the revision, the roster and the new key's
/// distinctness need the chain, and the node judges them when the batch is submitted.
pub fn verify_rekey(batch: &CityRekeyBatch, network: Network, foundation: &Trust, founder: &Trust) -> Result<Verdict, String> {
    let (foundation_set, foundation_who) = trusted_set(network, foundation)?;
    let (founder_set, founder_who) = match founder {
        Trust::Network => {
            let policy = CheckpointPolicy::for_network(network).map_err(|e| e.to_string())?;
            if policy.keys().is_empty() {
                return Ok(Verdict {
                    accepted: false,
                    says: format!("this build has no founder key for {network:?}, so a node built like it REFUSES every re-key"),
                });
            }
            let threshold = u32::try_from(policy.threshold()).map_err(|e| e.to_string())?;
            let set = FounderKeySet::new(policy.keys().to_vec(), threshold).map_err(|e| e.to_string())?;
            (set, format!("the {network:?} founder key set"))
        },
        Trust::FounderKeys { keys, threshold } => FounderKeySet::new(keys.clone(), *threshold)
            .map(|s| (s, format!("the given {}-of-{} founder key set", threshold, keys.len())))
            .map_err(|e| format!("the keys given are not a founder key set: {e}"))?,
        Trust::SignerKeys { .. } => return Err("the founder half is judged by founder keys, not by Foundation signer keys".to_string()),
        Trust::CityKey(_) => return Err("a city key judges an award or a cancellation, not a re-key half".to_string()),
    };
    let who = format!("{foundation_who} (Foundation half) with {founder_who} (founder half)");
    Ok(verdict(
        batch.verify_halves(&genesis_of(network), &foundation_set, &founder_set),
        format!("{who} accepts both halves (the epoch window, the revision, the roster and the new key's distinctness are the node's, at submit)"),
        &who,
    ))
}

// ---- the terms files -------------------------------------------------------------------------------------------------------------

fn json_field<'a>(v: &'a serde_json::Value, name: &str) -> Result<&'a serde_json::Value, String> {
    v.get(name).ok_or_else(|| format!("the terms file has no \"{name}\""))
}

fn json_u64(v: &serde_json::Value, name: &str) -> Result<u64, String> {
    json_field(v, name)?.as_u64().ok_or_else(|| format!("\"{name}\" is not a whole number"))
}

fn json_hex32(v: &serde_json::Value, name: &str) -> Result<[u8; 32], String> {
    unhex::<32>(name, json_field(v, name)?.as_str().ok_or_else(|| format!("\"{name}\" is not a hex string"))?)
}

/// The keys of a terms file: the six that are signed, and the two `agc_pay award` writes beside them, which are not read.
const TERMS_KEYS: [&str; 8] = ["code", "city", "total", "schedule", "commitment", "expiry_epoch", "keys", "award_wire"];

/// A JSON object in which each key is one of [`TERMS_KEYS`] and is there once. A plain JSON value would keep the LAST of a repeated key, while a
/// person reads the first.
struct TermsObject(serde_json::Map<String, serde_json::Value>);

impl<'de> serde::Deserialize<'de> for TermsObject {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Once;
        impl<'de> serde::de::Visitor<'de> for Once {
            type Value = TermsObject;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<TermsObject, A::Error> {
                use serde::de::Error;
                let mut object = serde_json::Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if !TERMS_KEYS.contains(&key.as_str()) {
                        return Err(A::Error::custom(format!("the key {key:?} is not one a terms file holds ({})", TERMS_KEYS.join(", "))));
                    }
                    if object.insert(key.clone(), map.next_value()?).is_some() {
                        return Err(A::Error::custom(format!("the key {key:?} is given twice")));
                    }
                }
                Ok(TermsObject(object))
            }
        }
        deserializer.deserialize_map(Once)
    }
}

/// An award's terms from JSON: `{"code": hex64, "city": n, "total": "base units", "schedule": [bps, ...], "commitment": hex64, "expiry_epoch": n}`. The
/// file `agc_pay award` writes has these fields and `keys` and `award_wire`, which are ignored here: this tool never reads an award's hash chain. Any other
/// key, a key given twice and an invisible or direction-changing character are refused.
pub fn parse_award_terms(text: &str) -> Result<AwardTerms, String> {
    if text.chars().any(unseen) {
        return Err("the terms file is refused: it holds an invisible character or one that changes the reading direction".to_string());
    }
    let TermsObject(object) = serde_json::from_str(text).map_err(|e| match e.classify() {
        serde_json::error::Category::Data => format!("the terms file is refused: {e}"),
        _ => format!("the terms file is not JSON: {e}"),
    })?;
    let v = serde_json::Value::Object(object);
    let total = match json_field(&v, "total")? {
        serde_json::Value::String(s) => s.parse::<u128>().map_err(|_| "\"total\" is not a whole number of base units".to_string())?,
        n => u128::from(n.as_u64().ok_or("\"total\" is not a whole number of base units")?),
    };
    let schedule = json_field(&v, "schedule")?
        .as_array()
        .ok_or("\"schedule\" is not a list")?
        .iter()
        .map(|x| x.as_u64().and_then(|n| u16::try_from(n).ok()).ok_or_else(|| "a schedule entry is not 0 to 65535".to_string()))
        .collect::<Result<Vec<u16>, String>>()?;
    Ok(AwardTerms {
        code: json_hex32(&v, "code")?,
        city: u32::try_from(json_u64(&v, "city")?).map_err(|_| "\"city\" does not fit a u32".to_string())?,
        total,
        schedule,
        commitment: json_hex32(&v, "commitment")?,
        expiry_epoch: u32::try_from(json_u64(&v, "expiry_epoch")?).map_err(|_| "\"expiry_epoch\" does not fit a u32".to_string())?,
    })
}

// ---- combining and verifying -----------------------------------------------------------------------------------------------------

/// **Joins the partial signatures of one Foundation payment or term seal** into one item. Every part must carry the same unsigned body (the fee and
/// the `seq` and the expiry included: they are inside what is signed, so a part with another body signs a different message), and no signer index may
/// appear twice: a repeated index is refused here, by number, and the node refuses it too (`SignerIndicesNotIncreasing`). The result is sorted by
/// index. The threshold is NOT judged here: `verify` does that.
pub fn combine(items: Vec<Item>) -> Result<Item, String> {
    /// The parts' signatures in one list, sorted by signer index; a repeated index is refused by number.
    fn merge<const N: usize>(parts: Vec<Vec<(u32, [u8; N])>>) -> Result<Vec<(u32, [u8; N])>, String> {
        let mut merged: Vec<(u32, [u8; N], usize)> = Vec::new();
        for (part, signatures) in parts.iter().enumerate() {
            for (index, signature) in signatures {
                if let Some((_, _, first)) = merged.iter().find(|(i, _, _)| i == index) {
                    return Err(format!("signer index {index} is signed twice (parts {} and {}): a signer counts once", first + 1, part + 1));
                }
                merged.push((*index, *signature, part));
            }
        }
        merged.sort_by_key(|(i, _, _)| *i);
        Ok(merged.into_iter().map(|(i, s, _)| (i, s)).collect())
    }
    /// D-846: no item carries more Foundation signatures than the chain takes, so a join that would is refused here, by number.
    fn merge_foundation(parts: Vec<Vec<(u32, FoundationSignature)>>) -> Result<Vec<(u32, FoundationSignature)>, String> {
        let merged = merge(parts)?;
        if merged.len() > MAX_FOUNDATION_SIGNATURES {
            return Err(format!(
                "the parts carry {} Foundation signatures: an item carries at most {MAX_FOUNDATION_SIGNATURES}",
                merged.len()
            ));
        }
        Ok(merged)
    }
    let mut iter = items.into_iter();
    let first = iter.next().ok_or("combine needs at least one part")?;
    match first {
        Item::Payment(first) => {
            let mut body = first.clone();
            body.signatures.clear();
            let mut parts = vec![first.signatures];
            for (n, item) in iter.enumerate() {
                let Item::Payment(p) = item else { return Err(format!("part {} is a {}, not a foundation-payment", n + 2, item.kind().name())) };
                let mut other = p.clone();
                other.signatures.clear();
                if other != body {
                    return Err(format!(
                        "part {} does not carry the same unsigned payment as part 1 (so the digests differ): every part must agree on seq, amount, recipient, purpose, fee and expiry",
                        n + 2
                    ));
                }
                parts.push(p.signatures);
            }
            body.signatures = merge_foundation(parts)?;
            // The joined payment must be one the chain's form rules accept (the fee floor counts EVERY joined signature): refused here, not at the node.
            check_block_form(std::slice::from_ref(&body)).map_err(|e| format!("the joined payment would be refused by the chain's form rules: {e}"))?;
            Ok(Item::Payment(body))
        },
        Item::Seal(first) => {
            let mut body = first.clone();
            body.signatures.clear();
            let mut parts = vec![first.signatures];
            for (n, item) in iter.enumerate() {
                let Item::Seal(s) = item else { return Err(format!("part {} is a {}, not a term-seal", n + 2, item.kind().name())) };
                let mut other = s.clone();
                other.signatures.clear();
                if other != body {
                    return Err(format!("part {} does not carry the same unsigned seal as part 1 (so the digests differ)", n + 2));
                }
                parts.push(s.signatures);
            }
            body.signatures = merge_foundation(parts)?;
            body.check_form().map_err(|e| format!("the joined seal would be refused by the chain's form rules: {e}"))?;
            Ok(Item::Seal(body))
        },
        Item::Rekey(first) => {
            let unsigned = |b: &CityRekeyBatch| {
                let mut b = b.clone();
                b.foundation_signatures.clear();
                b.founder_signatures.clear();
                b
            };
            let mut body = unsigned(&first);
            let body_wire = TermItem::Rekey(body.clone()).to_wire();
            let (mut foundation, mut founder) = (vec![first.foundation_signatures], vec![first.founder_signatures]);
            for (n, item) in iter.enumerate() {
                let Item::Rekey(b) = item else { return Err(format!("part {} is a {}, not a rekey", n + 2, item.kind().name())) };
                if TermItem::Rekey(unsigned(&b)).to_wire() != body_wire {
                    return Err(format!(
                        "part {} does not carry the same batch as part 1: the bodies are not byte-identical (every part must agree on not_after_epoch, the reason and every entry)",
                        n + 2
                    ));
                }
                foundation.push(b.foundation_signatures);
                founder.push(b.founder_signatures);
            }
            body.foundation_signatures = merge_foundation(foundation)?;
            body.founder_signatures = merge(founder)?;
            for (half, missing) in [("Foundation", body.foundation_signatures.is_empty()), ("founder", body.founder_signatures.is_empty())] {
                if missing {
                    return Err(format!("a re-key batch needs both halves: the {half} half is missing"));
                }
            }
            body.check_form().map_err(|e| format!("the joined batch would be refused by the chain's form rules: {e}"))?;
            Ok(Item::Rekey(body))
        },
        other => Err(format!("combine joins the parts of a foundation-payment, a term-seal or a rekey; this is a {}", other.kind().name())),
    }
}

/// Whose keys judge an item.
#[derive(Debug, Clone)]
pub enum Trust {
    /// The network's own: its Foundation set, its city key table, its founder key set.
    Network,
    /// ⭐ Story 23.5: these 64-byte hybrid FOUNDER keys instead (and this threshold), for a checkpoint or the founder half of a re-key: for a network this
    /// build does not carry the keys of, or a throwaway key under test.
    FounderKeys { keys: Vec<CityPublicKey>, threshold: u32 },
    /// ⭐ Story 23.4: these 64-byte hybrid Foundation keys instead (and this threshold), for a payment, a term seal or the Foundation half of a re-key.
    SignerKeys { keys: Vec<SignerKey>, threshold: u32 },
    /// ⭐ Story 23.3: this one city key (the 64-byte hybrid key) instead, for an award or a cancellation alone.
    CityKey(CityPublicKey),
}

/// The node's verdict on an item, and the rule that refused it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub accepted: bool,
    pub says: String,
}

fn verdict<E: std::fmt::Display>(result: Result<(), E>, accepted: String, refused_by: &str) -> Verdict {
    match result {
        Ok(()) => Verdict { accepted: true, says: accepted },
        Err(e) => Verdict { accepted: false, says: format!("{refused_by} REFUSES it: {e}") },
    }
}

fn trusted_set(network: Network, trust: &Trust) -> Result<(FoundationSignerSet, String), String> {
    match trust {
        Trust::Network => foundation_set(network).map(|s| (s, format!("the {network:?} Foundation signer set"))),
        Trust::CityKey(_) => Err("a city key judges an award or a cancellation only".to_string()),
        Trust::FounderKeys { .. } => Err("a Foundation signature is judged by the Foundation's keys, not by founder keys".to_string()),
        Trust::SignerKeys { keys, threshold } => FoundationSignerSet::new(keys.clone(), *threshold)
            .map(|s| (s, format!("the given {}-of-{} signer set", threshold, keys.len())))
            .map_err(|e| format!("the keys given are not a signer set: {e}")),
    }
}

/// **Judges `item` with the node's own verifier for `network`**, against `trust`'s keys, and says which rule refused it. A chunk and a release carry no
/// signature, and are refused here as nothing to verify. ⚠️ A sync's check is its signature under its own `K1`: that `K1` hashes to the award's `C` is the
/// node's, which holds the award.
pub fn verify(item: &Item, network: Network, trust: &Trust) -> Result<Verdict, String> {
    let genesis = genesis_of(network);
    // Every way the keys given could be ignored or mean nothing is refused by name, before anything is judged.
    let given = match trust {
        Trust::FounderKeys { keys, threshold } => Some((keys.len(), *threshold)),
        Trust::SignerKeys { keys, threshold } => Some((keys.len(), *threshold)),
        Trust::Network | Trust::CityKey(_) => None,
    };
    if let Some((keys, threshold)) = given {
        if keys == 0 {
            return Err("--key was given no key".to_string());
        }
        if threshold == 0 || usize::try_from(threshold).map_or(true, |t| t > keys) {
            return Err(format!("--threshold {threshold}: with {keys} key(s) it is 1 to {keys}"));
        }
        match item {
            Item::Stage(_) | Item::Chunk(_) => {
                return Err(format!("--key does not apply to a {}: it carries no signature the keys could judge (a sync is checked under its own K1)", item.kind().name()))
            },
            Item::Rekey(_) => {
                return Err("--key does not apply to a rekey: it has two sets of keys; use `rekey-verify --foundation-key .. --founder-key ..`".to_string())
            },
            Item::Award(_) | Item::Cancel(_) => {
                return Err(format!("{} is signed by a city's hybrid key: --key takes its 64 bytes (128 hex characters)", item.kind().name()))
            },
            Item::Payment(_) | Item::Seal(_) if matches!(trust, Trust::FounderKeys { .. }) => {
                return Err(format!("a {} is signed by the Foundation's hybrid keys, never judged by founder keys", item.kind().name()))
            },
            Item::Checkpoint(_) if matches!(trust, Trust::SignerKeys { .. }) => {
                return Err("a checkpoint is signed by the founder's hybrid key, never judged by Foundation signer keys".to_string())
            },
            _ => {},
        }
    }
    if matches!(trust, Trust::CityKey(_)) && !matches!(item, Item::Award(_) | Item::Cancel(_)) {
        return Err(format!("a city key judges an award or a cancellation: a {} is not judged by it", item.kind().name()));
    }
    Ok(match item {
        Item::Payment(p) => {
            let (set, who) = trusted_set(network, trust)?;
            let n = p.signatures.len();
            let v = verdict(p.verify_signatures(&set, &genesis), format!("{who} accepts its {n} signature(s) (threshold {})", set.threshold()), &who);
            // "Accepted" must mean the node would accept it: the chain's own form rules (purpose, the floor, the recipient, the fee floor for THIS many signatures).
            match (v.accepted, check_block_form(std::slice::from_ref(p))) {
                (true, Err(e)) => Verdict { accepted: false, says: format!("{who} accepts the signatures, but the chain's form rules REFUSE the payment: {e}") },
                _ => v,
            }
        },
        Item::Seal(s) => {
            let (set, who) = trusted_set(network, trust)?;
            let n = s.signatures.len();
            let v = verdict(s.verify_signatures(&set, &genesis), format!("{who} accepts its {n} signature(s) (threshold {})", set.threshold()), &who);
            // The seal's own form rules (boundary, revision, bounds, removals). Its chunks and its total are judged where they are built (`term-seal`), and by
            // the node when the last chunk lands.
            match (v.accepted, s.check_form()) {
                (true, Err(e)) => Verdict { accepted: false, says: format!("{who} accepts the signatures, but the chain's form rules REFUSE the seal: {e}") },
                _ => v,
            }
        },
        Item::Award(a) => match trust {
            Trust::Network => {
                let table = CityKeySet::frozen_for(network).map_err(|e| format!("{network:?}'s city key table cannot be read: {e}"))?;
                let who = format!("{network:?}'s key for city {}", a.terms.city);
                verdict(a.verify(&table, &genesis).then_some(()).ok_or("the signature does not verify under the city's key"), format!("{who} accepts it"), &who)
            },
            Trust::FounderKeys { .. } | Trust::SignerKeys { .. } => unreachable!("refused above: an award is judged by a hybrid city key"),
            Trust::CityKey(key) => {
                verdict(
                    a.verify_under_key(key, &genesis).then_some(()).ok_or("the signature does not verify under that key"),
                    "the key given accepts it".to_string(),
                    "the key given",
                )
            },
        },
        Item::Cancel(c) => match trust {
            Trust::Network => {
                let table = CityKeySet::frozen_for(network).map_err(|e| format!("{network:?}'s city key table cannot be read: {e}"))?;
                let who = format!("{network:?}'s key for city {}", c.terms.city);
                verdict(c.verify(&table, &genesis).then_some(()).ok_or("the signature does not verify under the city's key"), format!("{who} accepts it"), &who)
            },
            Trust::FounderKeys { .. } | Trust::SignerKeys { .. } => unreachable!("refused above: a cancellation is judged by a hybrid city key"),
            Trust::CityKey(key) => {
                verdict(
                    c.verify_under_key(key, &genesis).then_some(()).ok_or("the signature does not verify under that key"),
                    "the key given accepts it".to_string(),
                    "the key given",
                )
            },
        },
        Item::Stage(s @ StageAction::Sync { .. }) => verdict(
            s.sync_signature_verifies(&genesis).then_some(()).ok_or("the signature by k1 over (C, payee) does not verify under K1 for this chain"),
            "k1's signature over (C, payee) verifies under K1 for this chain (that K1 hashes to the award's C is the node's check)".to_string(),
            "the sync rule",
        ),
        Item::Rekey(b) => verify_rekey(b, network, &Trust::Network, &Trust::Network)?,
        Item::Stage(StageAction::Release { .. }) => return Err("a release carries no signature: the node checks its link against the award's hash chain".to_string()),
        Item::Chunk(_) => return Err("a chunk carries no signature: its seal's Merkle root commits it".to_string()),
        Item::Checkpoint(cp) => {
            let policy = match trust {
                Trust::Network => CheckpointPolicy::for_network(network),
                Trust::FounderKeys { keys, threshold } => CheckpointPolicy::new(network, keys.clone(), usize::try_from(*threshold).unwrap_or(usize::MAX)),
                Trust::SignerKeys { .. } | Trust::CityKey(_) => unreachable!("refused above: a checkpoint is judged by the founder's keys"),
            }
            .map_err(|e| e.to_string())?;
            verdict(
                policy.verify(cp),
                format!("the {network:?} founder key set accepts its {} signature(s)", cp.signatures.len()),
                &format!("the {network:?} founder key set"),
            )
        },
    })
}

// ---- submitting ------------------------------------------------------------------------------------------------------------------

/// How long `submit` waits to connect, and for one answer.
pub const SUBMIT_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
pub const SUBMIT_REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Whether a failed submit's status is NO VERDICT: a request that ran out of time or a connection that broke may have happened AFTER the node took
/// the item, so neither is reported as a refusal. (A node's own `Unavailable` or `Internal` lands here too: reading its state first is safe.)
pub fn is_no_verdict(code: tonic::Code) -> bool {
    use tonic::Code;
    matches!(code, Code::Cancelled | Code::DeadlineExceeded | Code::Unavailable | Code::Unknown | Code::Internal)
}

fn submit_failure(status: &tonic::Status) -> String {
    if is_no_verdict(status.code()) {
        format!(
            "no verdict ({:?}: {}): the node may or may not have taken it; read the node's state before submitting again",
            status.code(),
            status.message()
        )
    } else {
        format!("refused by the node ({:?}): {}", status.code(), status.message())
    }
}

/// **Offers `item` to a running node** (the one network step): a slot of `SubmitAgcItem`, or `SubmitAgcCheckpoint`. `Ok` carries the node's
/// acceptance line; a refusal is an `Err` with the node's reason verbatim, so a script can record it.
pub fn submit(grpc: &str, item: &Item) -> Result<String, String> {
    use minotari_app_grpc::tari_rpc::{self, base_node_client::BaseNodeClient, submit_agc_item_request::Item as Slot};
    let wire = item.to_wire()?;
    let slot = match item {
        Item::Award(_) => Some(Slot::Award(wire.clone())),
        Item::Stage(_) => Some(Slot::StageAction(wire.clone())),
        Item::Cancel(_) => Some(Slot::Cancel(wire.clone())),
        Item::Payment(_) => Some(Slot::FoundationPayment(wire.clone())),
        Item::Seal(_) => Some(Slot::TermSeal(wire.clone())),
        Item::Chunk(_) => Some(Slot::TermChunk(wire.clone())),
        Item::Checkpoint(_) => None,
        Item::Rekey(_) => Some(Slot::TermRekey(wire.clone())),
    };
    let uri = if grpc.contains("://") { grpc.to_string() } else { format!("http://{grpc}") };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(async {
        // A node that accepts the connection and never answers must not hang the operator: 10 s to connect, 60 s for a request.
        let endpoint = tonic::transport::Endpoint::from_shared(uri.clone())
            .map_err(|e| format!("{uri} is not an address: {e}"))?
            .connect_timeout(SUBMIT_CONNECT_TIMEOUT)
            .timeout(SUBMIT_REQUEST_TIMEOUT);
        let channel = endpoint.connect().await.map_err(|e| format!("cannot reach {uri}: {e}"))?;
        let mut client = BaseNodeClient::new(channel);
        match slot {
            Some(slot) => match client.submit_agc_item(tari_rpc::SubmitAgcItemRequest { item: Some(slot) }).await {
                Ok(_) => Ok(format!("accepted by the node: {} ({} bytes)", item.kind().name(), wire.len())),
                Err(status) => Err(submit_failure(&status)),
            },
            None => match client.submit_agc_checkpoint(tari_rpc::SubmitAgcCheckpointRequest { checkpoint: wire.clone() }).await {
                Ok(r) => {
                    let r = r.into_inner();
                    let state = tari_rpc::AgcCheckpointState::try_from(r.state).map(|s| s.as_str_name()).unwrap_or("UNKNOWN");
                    if r.state == tari_rpc::AgcCheckpointState::AgcCheckpointUnspecified as i32 || state == "UNKNOWN" {
                        return Err("the node's answer carried no known state: do not assume the checkpoint was accepted".to_string());
                    }
                    if !r.persist_error.is_empty() {
                        return Err(format!("the node holds the checkpoint in memory only: its file could not be written ({})", r.persist_error));
                    }
                    Ok(format!("{state}; persisted: {}", r.persisted))
                },
                Err(status) => Err(submit_failure(&status)),
            },
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway key made for this test with `ssh-keygen -t ed25519 -N ''` (the `checkpoint_tool.rs` precedent). NOT a real key: no authority key's
    /// private half is ever in a test, in CI or in the repository.
    const THROWAWAY_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----\n\
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW\n\
QyNTUxOQAAACBqE8h02S9I7o6yvYQ8RtrJ2dXsaJaqWGoVFMK6Zk1oYgAAAJjnjWXE541l\n\
xAAAAAtzc2gtZWQyNTUxOQAAACBqE8h02S9I7o6yvYQ8RtrJ2dXsaJaqWGoVFMK6Zk1oYg\n\
AAAEDo8hq/BYPLY90+Levgk2hPGVEaOhBaB3IXF5P6Rq/4N2oTyHTZL0jujrK9hDxG2snZ\n\
1exolqpYahUUwrpmTWhiAAAAEndvcnRobGVzcy10ZXN0LWtleQECAw==\n\
-----END OPENSSH PRIVATE KEY-----\n";
    /// The raw 32-byte point of that key's `.pub` line.
    const THROWAWAY_PUBLIC: &str = "6a13c874d92f48ee8eb2bd843c46dac9d9d5ec6896aa586a1514c2ba664d6862";
    const NETWORKS: [Network; 3] = [Network::LocalNet, Network::TestNet, Network::MainNet];

    fn key() -> KeyMaterial {
        parse_key_file(THROWAWAY_KEY.as_bytes()).expect("the throwaway key reads")
    }

    fn public() -> [u8; 32] {
        unhex::<32>("public", THROWAWAY_PUBLIC).unwrap()
    }

    /// The throwaway HYBRID key (a city's since Story 23.3, a Foundation signer's since Story 23.4): the throwaway's Ed25519 seed and fixed SLH-DSA material.
    /// Not a real key.
    fn city_key() -> CityKeyMaterial {
        CityKeyMaterial { ed_seed: key().seed, slh_material: Zeroizing::new([0x5A; 48]) }
    }

    /// Its hybrid public key, made once (an SLH-DSA key generation is about 80 ms).
    fn city_public() -> CityPublicKey {
        static P: std::sync::OnceLock<CityPublicKey> = std::sync::OnceLock::new();
        *P.get_or_init(|| city_key().public())
    }

    fn cx(network: Network) -> SignContext {
        SignContext { network, signer_index: 0, partial: false, policy_check: false }
    }

    fn spec() -> PaymentSpec {
        PaymentSpec {
            seq: 4,
            amount: 2 * phase1_math::COIN as u64,
            to_pk: [9u8; 32].map(|b| b & 0x1f),
            tag: [7u8; 32],
            purpose: b"Lagos translation of the wallet guide".to_vec(),
            fee: None,
            expiry_height: 5_000,
            threshold: Some(1),
        }
    }

    fn terms() -> AwardTerms {
        AwardTerms {
            code: [1; 32],
            city: 11,
            total: 10 * phase1_math::COIN,
            schedule: vec![2500, 5000, 10_000],
            commitment: [2; 32],
            expiry_epoch: 9,
        }
    }

    fn cancel_terms() -> CancelTerms {
        CancelTerms { code: [1; 32], city: 11, commitment: [2; 32] }
    }

    const CSV: &str = "rate,2,1\nremove,5,1,idle for a term\n";

    /// The throwaway hybrid key as the founder's (Story 23.5).
    fn trust() -> Trust {
        Trust::FounderKeys { keys: vec![city_public()], threshold: 1 }
    }

    /// What judges `item` for the throwaway: its hybrid key, in the role the item's kind asks for.
    fn trust_for(item: &Item) -> Trust {
        match item {
            Item::Payment(_) | Item::Seal(_) => Trust::SignerKeys { keys: vec![city_public()], threshold: 1 },
            Item::Award(_) | Item::Cancel(_) => Trust::CityKey(city_public()),
            _ => trust(),
        }
    }

    /// Three throwaway Foundation signers for the m-of-n tests. Not real keys.
    fn signer(i: usize) -> FoundationKeyMaterial {
        let byte = [0x11u8, 0x22, 0x33][i];
        CityKeyMaterial { ed_seed: Zeroizing::new([byte; 32]), slh_material: Zeroizing::new([byte ^ 0x40; 48]) }
    }

    /// Their hybrid public keys, made once.
    fn signer_keys() -> Vec<SignerKey> {
        static P: std::sync::OnceLock<Vec<SignerKey>> = std::sync::OnceLock::new();
        P.get_or_init(|| (0..3).map(|i| signer(i).public()).collect()).clone()
    }

    /// One item of each of the six signed kinds, all signed by the ONE throwaway seed for `network`.
    fn six(network: Network) -> [Item; 6] {
        let k = key();
        let (seal, _) = sign_term_seal_with_set(network, &city_key());
        [
            Item::Payment(sign_payment(&cx(network), &city_key(), &spec()).unwrap()),
            Item::Seal(seal),
            Item::Award(sign_award(network, false, &city_key(), terms()).unwrap()),
            Item::Cancel(sign_cancel(network, false, &city_key(), cancel_terms()).unwrap()),
            Item::Stage(sign_sync(network, &k, [2; 32], [3; 32]).unwrap()),
            Item::Checkpoint(sign_checkpoint_item(network, false, &city_key(), 77, [0x42; 32]).unwrap()),
        ]
    }

    /// The seal of `CSV` needs the term decision's roster check, which is the same on every network.
    fn sign_term_seal_with_set(network: Network, key: &FoundationKeyMaterial) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
        sign_term_seal(&cx(network), key, 300, 1, CSV).expect("the seal builds and signs")
    }

    fn accepted(item: &Item, network: Network) -> bool {
        // A sync is checked under its own `K1` and takes no key (`--key` on one is refused by name); every other kind is judged by the throwaway key.
        let trust = if matches!(item, Item::Stage(_)) { Trust::Network } else { trust_for(item) };
        match verify(item, network, &trust) {
            Ok(v) => v.accepted,
            Err(e) => panic!("{e}"),
        }
    }

    /// **The 6 x 3 x 3 table (I/O row 3):** one throwaway seed signs every kind for every network and each output is verified by the node's own verifier
    /// for every network. Exactly the 18 diagonal cells verify.
    #[test]
    fn story_16_7_one_seed_signs_every_kind_on_three_networks_and_each_signature_verifies_on_its_own_network_only() {
        assert_eq!(hex::encode(public()), THROWAWAY_PUBLIC);
        let mut diagonal = 0;
        for signed_for in NETWORKS {
            for (n, item) in six(signed_for).iter().enumerate() {
                for verified_on in NETWORKS {
                    let ok = accepted(item, verified_on);
                    assert_eq!(ok, signed_for == verified_on, "kind {n} ({}), signed for {signed_for:?}, verified on {verified_on:?}", item.kind().name());
                    diagonal += usize::from(ok);
                }
            }
        }
        assert_eq!(diagonal, 18, "exactly the 18 diagonal cells of 54 verify");
    }

    /// The signature of kind A lifted into kind B (same key) verifies nowhere but at home: the domain tags differ.
    #[test]
    fn story_16_7_a_signature_of_one_kind_verifies_as_no_other_kind() {
        let net = Network::LocalNet;
        let items = six(net);
        // Stories 23.3 to 23.5: every signature but the sync's is the 7,920-byte hybrid one and the sync's is 64 bytes, so a signature is lifted by its bytes:
        // into the 64-byte slot its first 64 bytes (a hybrid signature's Ed25519 half), into a 7,920-byte slot the bytes padded with zeros.
        let sig = |i: &Item| -> Vec<u8> {
            match i {
                Item::Payment(p) => p.signatures[0].1.to_vec(),
                Item::Seal(s) => s.signatures[0].1.to_vec(),
                Item::Award(a) => a.signature.to_vec(),
                Item::Cancel(c) => c.signature.to_vec(),
                Item::Stage(StageAction::Sync { signature, .. }) => signature.to_vec(),
                Item::Checkpoint(c) => c.signatures[0].signature.to_vec(),
                other => panic!("{other:?}"),
            }
        };
        // `graft(carrier, sig)`: the carrier's own body with this signature in its signature slot.
        let graft = |carrier: &Item, s: Vec<u8>| -> Item {
            let narrow = |s: &[u8]| -> [u8; 64] {
                let mut out = [0u8; 64];
                out.copy_from_slice(&s[..64]);
                out
            };
            let wide = |s: &[u8]| -> [u8; tari_core::chain_storage::city_keys::CITY_SIGNATURE_BYTES] {
                let mut out = [0u8; tari_core::chain_storage::city_keys::CITY_SIGNATURE_BYTES];
                out[..s.len()].copy_from_slice(s);
                out
            };
            let mut out = carrier.clone();
            match &mut out {
                Item::Payment(p) => p.signatures = vec![(0, wide(&s))],
                Item::Seal(x) => x.signatures = vec![(0, wide(&s))],
                Item::Award(a) => a.signature = wide(&s),
                Item::Cancel(c) => c.signature = wide(&s),
                Item::Stage(StageAction::Sync { signature, .. }) => *signature = narrow(&s),
                Item::Checkpoint(c) => c.signatures[0].signature = wide(&s),
                other => panic!("{other:?}"),
            }
            out
        };
        let mut crossings = 0;
        for (a, from) in items.iter().enumerate() {
            for (b, into) in items.iter().enumerate() {
                let ok = accepted(&graft(into, sig(from)), net);
                assert_eq!(ok, a == b, "the signature of kind {a} ({}) presented as kind {b} ({})", from.kind().name(), into.kind().name());
                crossings += usize::from(a != b);
            }
        }
        assert_eq!(crossings, 30);
    }

    fn flip(bytes: [u8; 32]) -> [u8; 32] {
        let mut b = bytes;
        b[31] ^= 1;
        b
    }

    /// **Every signed field, one assert each:** changed by one unit or one bit, the signature no longer verifies, for every kind.
    #[test]
    fn story_16_7_every_signed_field_of_a_payment_is_covered() {
        let net = Network::LocalNet;
        let good = sign_payment(&cx(net), &city_key(), &spec()).unwrap();
        assert!(accepted(&Item::Payment(good.clone()), net));
        let mutants: Vec<(&str, FoundationPayment)> = vec![
            ("seq", FoundationPayment { seq: good.seq + 1, ..good.clone() }),
            ("amount", FoundationPayment { amount: good.amount + 1, ..good.clone() }),
            ("pk", FoundationPayment { pk: flip(good.pk), ..good.clone() }),
            ("tag_field", FoundationPayment { tag_field: flip(good.tag_field), ..good.clone() }),
            ("purpose", FoundationPayment { purpose: [good.purpose.clone(), b"!".to_vec()].concat(), ..good.clone() }),
            ("fee", FoundationPayment { fee: good.fee + 1, ..good.clone() }),
            ("expiry_height", FoundationPayment { expiry_height: good.expiry_height + 1, ..good.clone() }),
        ];
        for (field, m) in mutants {
            assert!(!accepted(&Item::Payment(m), net), "a payment with another {field} verifies");
        }
    }

    #[test]
    fn story_16_7_every_signed_field_of_a_term_seal_is_covered() {
        let net = Network::LocalNet;
        let (good, _) = sign_term_seal(&cx(net), &city_key(), 300, 1, "rate,2,1\nremove,5,1,idle\nremove,9,2,gone\n").unwrap();
        assert!(accepted(&Item::Seal(good.clone()), net));
        let change = |f: &dyn Fn(&mut TermDecisionSeal)| {
            let mut m = good.clone();
            f(&mut m);
            m
        };
        let mutants: Vec<(&str, TermDecisionSeal)> = vec![
            ("boundary_epoch", change(&|s| s.boundary_epoch += 300)),
            ("revision", change(&|s| s.revision += 1)),
            ("chunk_count", change(&|s| s.chunk_count += 1)),
            ("merkle_root", change(&|s| s.merkle_root = flip(s.merkle_root))),
            ("total", change(&|s| s.total += 1)),
            ("removals (count)", change(&|s| {
                s.removals.pop();
            })),
            ("removals (city)", change(&|s| s.removals[0].city += 1)),
            ("removals (code)", change(&|s| s.removals[0].reason_code += 1)),
            ("removals (text)", change(&|s| s.removals[0].reason_text.push(b'!'))),
        ];
        for (field, m) in mutants {
            assert!(!accepted(&Item::Seal(m), net), "a seal with another {field} verifies");
        }
    }

    #[test]
    fn story_16_7_every_signed_field_of_an_award_and_a_cancellation_is_covered() {
        let net = Network::LocalNet;
        let good = sign_award(net, false, &city_key(), terms()).unwrap();
        assert!(accepted(&Item::Award(good.clone()), net));
        let change = |f: &dyn Fn(&mut AwardTerms)| {
            let mut m = good.clone();
            f(&mut m.terms);
            m
        };
        let mutants: Vec<(&str, SignedAward)> = vec![
            ("code", change(&|t| t.code = flip(t.code))),
            ("city", change(&|t| t.city += 1)),
            ("total", change(&|t| t.total += 1)),
            ("expiry_epoch", change(&|t| t.expiry_epoch += 1)),
            ("commitment", change(&|t| t.commitment = flip(t.commitment))),
            ("schedule (length)", change(&|t| t.schedule.push(10_000))),
            ("schedule (an entry)", change(&|t| t.schedule[0] += 1)),
        ];
        for (field, m) in mutants {
            assert!(!accepted(&Item::Award(m), net), "an award with another {field} verifies");
        }
        let good = sign_cancel(net, false, &city_key(), cancel_terms()).unwrap();
        assert!(accepted(&Item::Cancel(good.clone()), net));
        let change = |f: &dyn Fn(&mut CancelTerms)| {
            let mut m = good.clone();
            f(&mut m.terms);
            m
        };
        let mutants: Vec<(&str, SignedCancel)> = vec![
            ("code", change(&|t| t.code = flip(t.code))),
            ("city", change(&|t| t.city += 1)),
            ("commitment", change(&|t| t.commitment = flip(t.commitment))),
        ];
        for (field, m) in mutants {
            assert!(!accepted(&Item::Cancel(m), net), "a cancellation with another {field} verifies");
        }
    }

    #[test]
    fn story_16_7_every_signed_field_of_a_sync_and_a_checkpoint_is_covered() {
        let net = Network::LocalNet;
        let good = sign_sync(net, &key(), [2; 32], [3; 32]).unwrap();
        assert!(accepted(&Item::Stage(good), net));
        let StageAction::Sync { c, k1_public, payee, signature } = good else { panic!("a sync") };
        for (field, m) in [
            ("c", StageAction::Sync { c: flip(c), k1_public, payee, signature }),
            ("payee", StageAction::Sync { c, k1_public, payee: flip(payee), signature }),
            ("K1 (the key the signature is checked under)", StageAction::Sync { c, k1_public: flip(k1_public), payee, signature }),
        ] {
            assert!(!accepted(&Item::Stage(m), net), "a sync with another {field} verifies");
        }
        let good = sign_checkpoint_item(net, false, &city_key(), 77, [0x42; 32]).unwrap();
        assert!(accepted(&Item::Checkpoint(good.clone()), net));
        let mut m = good.clone();
        m.height += 1;
        assert!(!accepted(&Item::Checkpoint(m), net), "a checkpoint at another height verifies");
        let mut m = good;
        m.block_hash = flip(<[u8; 32]>::try_from(m.block_hash.as_slice()).unwrap()).into();
        assert!(!accepted(&Item::Checkpoint(m), net), "a checkpoint for another block verifies");
    }

    /// `G` is signed too: a chain whose genesis hash differs by ONE BIT verifies nothing (the node on that chain would compute another digest). The
    /// verifier takes `G` from the network, so this is shown at the signing step: a signature made for `G` does not verify under `G'`.
    #[test]
    fn story_16_7_one_flipped_bit_of_the_chain_identity_separates_every_kind() {
        let net = Network::LocalNet;
        let g = genesis_of(net);
        let (mut g2, other) = (g, genesis_of(Network::TestNet));
        g2[0] ^= 1;
        assert_ne!(g, other);
        let k = key();
        let p = sign_payment(&cx(net), &city_key(), &spec()).unwrap();
        let set = FoundationSignerSet::new(vec![city_public()], 1).unwrap();
        let (seal, _) = sign_term_seal(&cx(net), &city_key(), 300, 1, CSV).unwrap();
        let a = sign_award(net, false, &city_key(), terms()).unwrap();
        let c = sign_cancel(net, false, &city_key(), cancel_terms()).unwrap();
        let s = sign_sync(net, &k, [2; 32], [3; 32]).unwrap();
        for g_wrong in [g2, other] {
            assert!(p.verify_signatures(&set, &g).is_ok() && p.verify_signatures(&set, &g_wrong).is_err());
            assert!(seal.verify_signatures(&set, &g).is_ok() && seal.verify_signatures(&set, &g_wrong).is_err());
            assert!(a.verify_under_key(&city_public(), &g) && !a.verify_under_key(&city_public(), &g_wrong));
            assert!(c.verify_under_key(&city_public(), &g) && !c.verify_under_key(&city_public(), &g_wrong));
            assert!(s.sync_signature_verifies(&g) && !s.sync_signature_verifies(&g_wrong));
        }
    }

    /// Partials at indices 0 and 2 of a 2-of-3 set are joined into one item, sorted by index and judged by the node's rule; the same partial twice, two
    /// partials at one index and partials of different bodies are refused by the tool; one partial is below the threshold and a hand-built duplicate is
    /// refused by the verifier (never counted twice).
    #[test]
    fn story_16_7_partials_combine_in_index_order_and_a_signer_never_counts_twice() {
        let net = Network::LocalNet;
        let keys = signer_keys();
        let mut sp = spec();
        sp.threshold = Some(2);
        let part = |index: u32, sp: &PaymentSpec| {
            let k = signer(index as usize);
            Item::Payment(sign_payment(&SignContext { network: net, signer_index: index, partial: true, policy_check: false }, &k, sp).unwrap())
        };
        let (p0, p1, p2) = (part(0, &sp), part(1, &sp), part(2, &sp));
        let two_of_three = Trust::SignerKeys { keys: keys.clone(), threshold: 2 };
        // D-846: three parts are one signature more than any item carries.
        let e = combine(vec![p0.clone(), p1.clone(), p2.clone()]).unwrap_err();
        assert!(e.contains("3 Foundation signatures") && e.contains("at most 2"), "{e}");
        let Item::Payment(joined) = combine(vec![p2.clone(), p0.clone()]).unwrap() else { panic!("a payment") };
        assert_eq!(joined.signatures.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![0, 2], "sorted by signer index");
        assert!(verify(&Item::Payment(joined.clone()), net, &two_of_three).unwrap().accepted);
        assert!(joined.fee >= u64::try_from(joined.fee_floor()).unwrap(), "the fee covers both signatures");
        // One partial is below the threshold.
        let one = verify(&p0, net, &two_of_three).unwrap();
        assert!(!one.accepted && one.says.contains("threshold is 2"), "{}", one.says);
        // The same partial twice, and two partials at one index.
        for dup in [vec![p0.clone(), p0.clone()], vec![p0.clone(), p1.clone(), p1.clone()]] {
            let e = combine(dup).unwrap_err();
            assert!(e.contains("signer index") && e.contains("twice"), "{e}");
        }
        // Different bodies (fee, seq, expiry) are different digests: refused.
        let fee0 = match &p0 {
            Item::Payment(p) => p.fee,
            _ => unreachable!(),
        };
        for change in [|s: &mut PaymentSpec| s.fee = s.fee.map(|f| f + 1), |s: &mut PaymentSpec| s.seq += 1, |s: &mut PaymentSpec| s.expiry_height += 1] {
            let mut other = sp.clone();
            other.fee = Some(fee0);
            change(&mut other);
            let e = combine(vec![p0.clone(), part(1, &other)]).unwrap_err();
            assert!(e.contains("digests differ"), "{e}");
        }
        // Hand-built lists: the node's rule refuses a repeated index, an out-of-order list and one below threshold, each by name.
        let Item::Payment(good) = p0.clone() else { panic!() };
        let Item::Payment(other_part) = p1.clone() else { panic!() };
        let (s0, s1) = (good.signatures[0], other_part.signatures[0]);
        let verify_list = |list: Vec<(u32, FoundationSignature)>| {
            let mut p = good.clone();
            p.signatures = list;
            verify(&Item::Payment(p), net, &two_of_three).unwrap().says
        };
        assert!(verify_list(vec![s0, s0]).contains("not strictly increasing"));
        assert!(verify_list(vec![s1, s0]).contains("not strictly increasing"));
        assert!(verify_list(vec![s0]).contains("threshold is 2"));
        assert!(verify_list(vec![s0, s1]).contains("accepts"), "{}", verify_list(vec![s0, s1]));
        // One key at two indices is not a set at all.
        assert!(FoundationSignerSet::new(vec![keys[0], keys[0]], 1).is_err());
        // A signature at an index that holds another key is the node's `BadSignature`.
        assert!(verify_list(vec![(1, s0.1), (2, s1.1)]).contains("does not verify"));
    }

    // (Not under a signer feature: there a build has no Foundation set for TestNet at all, and refuses that way.)
    #[cfg(not(feature = "localnet-foundation-signer"))]
    #[test]
    fn story_16_7_policy_check_refuses_a_key_the_network_does_not_name() {
        // A throwaway key is not TestNet's Foundation signer: refused before signing, with the node's reason.
        let policy_on = |network| SignContext { network, signer_index: 0, partial: false, policy_check: true };
        let e = sign_payment(&policy_on(Network::TestNet), &city_key(), &spec()).unwrap_err();
        assert!(e.contains("a node on TestNet would refuse") && e.contains("Foundation signer at index 0"), "{e}");
        // The same with --no-policy-check signs, and verifies under a set naming the throwaway key with TestNet's G, and not under another network's.
        let p = sign_payment(&cx(Network::TestNet), &city_key(), &spec()).unwrap();
        assert!(accepted(&Item::Payment(p.clone()), Network::TestNet));
        assert!(!accepted(&Item::Payment(p), Network::LocalNet));
        // An index past the set, a seal and a checkpoint are refused the same way.
        let e = sign_payment(&SignContext { signer_index: 3, ..policy_on(Network::TestNet) }, &city_key(), &spec()).unwrap_err();
        assert!(e.contains("would refuse"), "{e}");
        assert!(sign_term_seal(&policy_on(Network::TestNet), &city_key(), 300, 1, CSV).unwrap_err().contains("would refuse"));
        assert!(sign_checkpoint_item(Network::TestNet, true, &city_key(), 77, [0x42; 32]).unwrap_err().contains("would refuse"));
        // An award signed with a key that is not the city's: refused by the policy check; with --no-policy-check it signs and the node's table refuses it.
        let e = sign_award(Network::LocalNet, true, &city_key(), terms()).unwrap_err();
        assert!(e.contains("would refuse") && e.contains("for city 11"), "{e}");
        let e = sign_cancel(Network::LocalNet, true, &city_key(), cancel_terms()).unwrap_err();
        assert!(e.contains("would refuse"), "{e}");
        let signed = sign_award(Network::LocalNet, false, &city_key(), terms()).unwrap();
        assert!(!verify(&Item::Award(signed), Network::LocalNet, &Trust::Network).unwrap().accepted, "the node's own table refuses it");
    }

    /// The published secrets of LocalNet's city `city` (`Resources/build_localnet_city_keys.py`: both halves, Story 23.3).
    fn localnet_city_key(city: u32) -> CityKeyMaterial {
        let secret = tari_core::chain_storage::city_keys::localnet_city_secret(city);
        CityKeyMaterial { ed_seed: secret.ed_seed.into(), slh_material: secret.slh_seed_material.into() }
    }

    /// **The policy check ON, success path, and `Trust::Network` accepting** (verification gap): a LocalNet city's published key signs its own award and
    /// cancellation with the policy ON, and the node's own table for LocalNet accepts both; the same key under another city is refused by the policy.
    #[test]
    fn story_16_7_a_cities_published_key_signs_with_the_policy_on_and_the_network_table_accepts_it() {
        let net = Network::LocalNet;
        let k = localnet_city_key(11);
        let award = sign_award(net, true, &k, terms()).expect("the city's own key passes the policy check");
        let v = verify(&Item::Award(award.clone()), net, &Trust::Network).unwrap();
        assert!(v.accepted, "{}", v.says);
        let cancel = sign_cancel(net, true, &k, cancel_terms()).expect("and for the cancellation");
        assert!(verify(&Item::Cancel(cancel), net, &Trust::Network).unwrap().accepted);
        // Another city's key is refused by the policy, and a table-checked award for another city does not verify.
        let other = localnet_city_key(12);
        assert!(sign_award(net, true, &other, terms()).unwrap_err().contains("for city 11"));
        let mut moved = award.clone();
        moved.terms.city = 12;
        assert!(!verify(&Item::Award(moved), net, &Trust::Network).unwrap().accepted);
        // The same award is refused on another network's table (the placeholder) as well: the chain identity differs.
        assert!(!verify(&Item::Award(award), Network::TestNet, &Trust::Network).unwrap().accepted);
    }

    /// Under `localnet-foundation-signer` (1-of-1): the PUBLISHED seed at index 0 signs a payment and a seal on LocalNet with the policy ON, and the network's own
    /// set accepts both. (A CI step builds the crate's tests with the feature and runs this.)
    #[cfg(all(feature = "localnet-foundation-signer", not(feature = "localnet-foundation-multisig")))]
    #[test]
    fn story_16_7_signer_the_published_seed_signs_with_the_policy_on_and_the_network_set_accepts_it() {
        let net = Network::LocalNet;
        let k = localnet_foundation_key_for_test();
        let on = SignContext { network: net, signer_index: 0, partial: false, policy_check: true };
        let mut sp = spec();
        sp.threshold = None; // the network's own set's threshold
        let p = sign_payment(&on, &k, &sp).expect("the published seed passes the policy check at index 0");
        let v = verify(&Item::Payment(p), net, &Trust::Network).unwrap();
        assert!(v.accepted, "{}", v.says);
        let (seal, _) = sign_term_seal(&on, &k, 300, 1, CSV).expect("and signs a seal");
        assert!(verify(&Item::Seal(seal), net, &Trust::Network).unwrap().accepted);
        // Index 1 is not in a 1-of-1 set: refused by the policy.
        assert!(sign_payment(&SignContext { signer_index: 1, ..on }, &k, &sp).unwrap_err().contains("would refuse"));
        // Another network has no set in this build at all.
        assert!(sign_payment(&SignContext { network: Network::TestNet, ..on }, &k, &sp).is_err());
    }

    /// Under `localnet-foundation-multisig`: two published seeds sign PARTS with the policy ON (a lone signature is not called finished), `combine` joins
    /// them and the network's own 2-of-3 set accepts the result, for a payment and for a seal.
    #[cfg(feature = "localnet-foundation-multisig")]
    #[test]
    fn story_16_7_multisig_the_published_parts_sign_with_the_policy_on_and_combine_under_the_network_set() {
        let net = Network::LocalNet;
        let key = |i: usize| {
            let secret = tari_core::chain_storage::foundation::localnet_signer::multisig_secrets()[i].clone();
            CityKeyMaterial { ed_seed: secret.ed_seed.into(), slh_material: secret.slh_seed_material.into() }
        };
        let on = |index: u32, partial: bool| SignContext { network: net, signer_index: index, partial, policy_check: true };
        let mut sp = spec();
        sp.threshold = None;
        let e = sign_payment(&on(0, false), &key(0), &sp).unwrap_err();
        assert!(e.contains("would refuse") && e.contains("--partial"), "{e}");
        let (p0, p2) = (sign_payment(&on(0, true), &key(0), &sp).unwrap(), sign_payment(&on(2, true), &key(2), &sp).unwrap());
        let Item::Payment(joined) = combine(vec![Item::Payment(p2), Item::Payment(p0)]).unwrap() else { panic!() };
        let v = verify(&Item::Payment(joined), net, &Trust::Network).unwrap();
        assert!(v.accepted, "{}", v.says);
        // The right key at the wrong index is refused by the policy.
        assert!(sign_payment(&on(1, true), &key(0), &sp).unwrap_err().contains("would refuse"));
        let (s0, s1) = (sign_term_seal(&on(0, true), &key(0), 300, 1, CSV).unwrap().0, sign_term_seal(&on(1, true), &key(1), 300, 1, CSV).unwrap().0);
        let Item::Seal(joined) = combine(vec![Item::Seal(s0), Item::Seal(s1)]).unwrap() else { panic!() };
        assert!(verify(&Item::Seal(joined), net, &Trust::Network).unwrap().accepted);
    }

    /// `combine` of two partial TERM SEALS (verification gap): joined and accepted by a 2-of-3 set; seals of different bodies refused; a repeated index refused.
    #[test]
    fn story_16_7_partial_term_seals_combine_and_the_same_refusals_hold() {
        let net = Network::LocalNet;
        let keys = signer_keys();
        let part = |index: u32, revision: u32, csv: &str| {
            let k = signer(index as usize);
            Item::Seal(sign_term_seal(&SignContext { network: net, signer_index: index, partial: true, policy_check: false }, &k, 300, revision, csv).unwrap().0)
        };
        let (a0, a2) = (part(0, 1, CSV), part(2, 1, CSV));
        let Item::Seal(joined) = combine(vec![a2.clone(), a0.clone()]).unwrap() else { panic!("a seal") };
        assert_eq!(joined.signatures.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![0, 2], "sorted by signer index");
        let two_of_three = Trust::SignerKeys { keys, threshold: 2 };
        assert!(verify(&Item::Seal(joined), net, &two_of_three).unwrap().accepted);
        assert!(!verify(&a0, net, &two_of_three).unwrap().accepted, "one part is below the threshold");
        // Another revision, and another entries file, are other bodies: refused, the digests differ.
        for other in [part(2, 2, CSV), part(2, 1, "rate,2,1\nremove,9,2,gone\n")] {
            let e = combine(vec![a0.clone(), other]).unwrap_err();
            assert!(e.contains("digests differ"), "{e}");
        }
        // The same part twice: refused naming the index.
        let e = combine(vec![a0.clone(), a0.clone()]).unwrap_err();
        assert!(e.contains("signer index 0 is signed twice"), "{e}");
        // A seal and a payment are not parts of one item.
        let e = combine(vec![a0, Item::Payment(sign_payment(&cx(net), &city_key(), &spec()).unwrap())]).unwrap_err();
        assert!(e.contains("not a term-seal"), "{e}");
    }

    /// `verify` and `combine` of a payment judge the chain's FORM rules too, so "accepted" means a node would accept it: parts signed for a fee that covers ONE
    /// signature, joined into two, carry valid signatures and still refuse (the fee floor counts both).
    #[test]
    fn story_16_7_verify_and_combine_run_the_form_rules_the_node_runs() {
        let net = Network::LocalNet;
        let keys = signer_keys();
        let mut one = spec();
        one.threshold = Some(1); // the fee covers ONE signature
        let part = |index: u32| {
            let k = signer(index as usize);
            sign_payment(&SignContext { network: net, signer_index: index, partial: true, policy_check: false }, &k, &one).unwrap()
        };
        let (p0, p2) = (part(0), part(2));
        let e = combine(vec![Item::Payment(p0.clone()), Item::Payment(p2.clone())]).unwrap_err();
        assert!(e.contains("form rules") && e.contains("below the floor"), "{e}");
        let mut by_hand = p0;
        by_hand.signatures.push(p2.signatures[0]);
        let v = verify(&Item::Payment(by_hand), net, &Trust::SignerKeys { keys, threshold: 2 }).unwrap();
        assert!(!v.accepted && v.says.contains("accepts the signatures, but the chain's form rules REFUSE"), "{}", v.says);
    }

    /// `--threshold` and `--key` that could be ignored or mean nothing are refused by name; a threshold no set can have is refused before anything is allocated.
    #[test]
    fn story_16_7_a_threshold_or_key_that_means_nothing_is_refused_by_name() {
        let net = Network::LocalNet;
        let items = six(net);
        let keys = |threshold| Trust::FounderKeys { keys: vec![city_public()], threshold };
        let hybrid = |threshold| Trust::SignerKeys { keys: vec![city_public()], threshold };
        let payment = &items[0];
        assert!(verify(payment, net, &hybrid(0)).unwrap_err().contains("--threshold 0"));
        assert!(verify(payment, net, &hybrid(2)).unwrap_err().contains("it is 1 to 1"), "more than the keys given");
        assert!(verify(payment, net, &Trust::SignerKeys { keys: vec![], threshold: 1 }).unwrap_err().contains("no key"));
        // Stories 23.4 and 23.5: a Foundation item is judged under Foundation keys alone, a checkpoint under founder keys alone (both are hybrid keys), and a
        // threshold above what an item carries (D-846) is not a signer set at all.
        assert!(verify(payment, net, &keys(1)).unwrap_err().contains("hybrid keys"));
        assert!(verify(&items[1], net, &keys(1)).unwrap_err().contains("hybrid keys"));
        assert!(verify(&items[5], net, &hybrid(1)).unwrap_err().contains("founder's hybrid key"));
        let three = Trust::SignerKeys { keys: signer_keys(), threshold: 3 };
        assert!(verify(payment, net, &three).unwrap_err().contains("not a signer set"));
        // `--key` on a sync, and founder keys (with any threshold) on an award, mean nothing: Story 23.3, an award is judged under a city's own hybrid key.
        let (award, sync) = (&items[2], &items[4]);
        assert!(verify(sync, net, &keys(1)).unwrap_err().contains("--key does not apply to a stage-action"));
        let two_keys = Trust::FounderKeys { keys: vec![city_public(), signer_keys()[0]], threshold: 2 };
        assert!(verify(award, net, &two_keys).unwrap_err().contains("signed by a city's hybrid key"));
        assert!(verify(award, net, &keys(1)).unwrap_err().contains("signed by a city's hybrid key"), "and with no threshold to speak of");
        // A payment's fee floor is counted for `threshold` placeholders: 0 and more than an item carries are refused first.
        for bad in [0u32, MAX_FOUNDATION_SIGNATURES as u32 + 1, u32::MAX] {
            let mut sp = spec();
            sp.threshold = Some(bad);
            let e = sign_payment(&cx(net), &city_key(), &sp).unwrap_err();
            assert!(e.contains(&format!("--threshold {bad}")) && e.contains(&format!("1 to {MAX_FOUNDATION_SIGNATURES}")), "{e}");
        }
        let mut most = spec();
        most.threshold = Some(MAX_FOUNDATION_SIGNATURES as u32);
        sign_payment(&SignContext { partial: true, ..cx(net) }, &city_key(), &most).expect("MAX_FOUNDATION_SIGNATURES is the most an item carries");
    }

    /// Story 23.4: a signature is 7,924 of a seal's 24,576 bytes, so a decision that fits unsigned may not fit signed, and one that fits with one signature may
    /// not fit with two. The tool refuses both before anything is written.
    #[test]
    fn story_23_4_a_seal_with_no_room_for_its_signatures_is_refused_by_the_tool() {
        let removals = |n: u32| -> String { (0..n).map(|city| format!("remove,{city},1,{}\n", "a".repeat(256))).collect() };
        let net = Network::LocalNet;
        let partial = SignContext { partial: true, ..cx(net) };
        // 40 removals are 10,560 bytes: one signature fits, two do not.
        sign_term_seal(&cx(net), &city_key(), 300, 1, &removals(40)).expect("one signature fits");
        let e = sign_term_seal(&partial, &city_key(), 300, 1, &removals(40)).unwrap_err();
        assert!(e.contains("with a second signature"), "{e}");
        // 70 removals are 18,480 bytes: they fit unsigned, not with one signature.
        let e = sign_term_seal(&cx(net), &city_key(), 300, 1, &removals(70)).unwrap_err();
        assert!(e.contains("would refuse this seal") && !e.contains("second signature"), "{e}");
    }

    /// The tool refuses to guess between two kinds the bytes could read as, and `--kind` settles it.
    #[test]
    fn story_16_7_bytes_that_read_as_two_kinds_need_a_kind() {
        let items = six(Network::LocalNet);
        let (award, cancel) = (items[2].clone(), items[3].clone());
        let e = pick_one(vec![award.clone(), cancel.clone()], None, 153).unwrap_err();
        assert!(e.contains("more than one kind (award, cancel)") && e.contains("name it with --kind"), "{e}");
        assert_eq!(pick_one(vec![award.clone(), cancel.clone()], Some(Kind::Cancel), 153).unwrap(), cancel);
        assert_eq!(pick_one(vec![award.clone()], None, 153).unwrap(), award);
        assert!(pick_one(vec![award], Some(Kind::Cancel), 153).unwrap_err().contains("not a cancel"));
        assert!(pick_one(vec![], None, 7).unwrap_err().contains("not any item this tool reads"));
    }

    /// `verify` shows what the item SAYS (so an operator can read it before a real key signs it or a node takes it).
    #[test]
    fn story_16_7_fields_show_what_the_signature_covers() {
        let items = six(Network::LocalNet);
        let f = items[0].fields();
        assert_eq!((f["seq"].as_u64(), f["amount"].as_u64()), (Some(4), Some(2_000_000_000)));
        assert_eq!(f["recipient_pk"].as_str().map(str::len), Some(64));
        assert!(f["fee"].as_u64().unwrap() > 0 && f["purpose"].as_str().unwrap().contains("Lagos"));
        assert_eq!(items[1].fields()["boundary_epoch"].as_u64(), Some(300));
        assert_eq!(items[2].fields()["city"].as_u64(), Some(11));
        assert_eq!(items[4].fields()["payee"].as_str().map(str::len), Some(64));
        assert_eq!(items[5].fields()["height"].as_u64(), Some(77));
    }

    /// A passphrase-protected key, a damaged file and a key whose public half is not its seed's are refused by name (the existing reader, and `key_parts`).
    #[test]
    fn story_16_7_a_damaged_or_mismatched_key_file_is_refused_by_name() {
        let mut lying = key();
        lying.claimed_public = Some([1u8; 32]);
        // The one-seed key readers are the ones a claimed public half can lie to (the hybrid form carries none, so a founder key cannot lie this way).
        assert!(parse_city_key_file(THROWAWAY_KEY.as_bytes()).unwrap_err().contains("160 hex characters"), "an OpenSSH key is not a hybrid key");
        assert!(sign_sync(Network::LocalNet, &lying, [2; 32], [3; 32]).unwrap_err().contains("does not match its seed"));
        let cut = &THROWAWAY_KEY[..THROWAWAY_KEY.len() - 120];
        assert!(parse_key_file(cut.as_bytes()).is_err());
        assert!(parse_key_file(b"hello").is_err());
    }

    /// The fee of an m-of-n payment is the floor for `threshold` signatures, fixed before the first partial, so every partial signs the same fee.
    #[test]
    fn story_16_7_the_fee_of_an_m_of_n_payment_is_the_floor_for_the_threshold() {
        let net = Network::LocalNet;
        let mut one = spec();
        one.threshold = Some(1);
        let mut two = spec();
        two.threshold = Some(2);
        let (f1, f2) = (
            sign_payment(&cx(net), &city_key(), &one).unwrap().fee,
            sign_payment(&SignContext { partial: true, ..cx(net) }, &city_key(), &two).unwrap().fee,
        );
        assert_eq!(f2 - f1, 7_924 * u64::try_from(phase1_math::FEE_PRICE_PER_BYTE).unwrap(), "one more signature is 7,924 bytes more of fee");
        // An explicit fee under the floor of the finished payment is refused by the chain's own form rule, before anything is signed.
        let mut low = two.clone();
        low.fee = Some(f2 - 1);
        let e = sign_payment(&SignContext { partial: true, ..cx(net) }, &city_key(), &low).unwrap_err();
        assert!(e.contains("below the floor"), "{e}");
    }

    #[test]
    fn story_16_7_items_round_trip_and_a_wire_that_could_be_two_kinds_is_not_guessed() {
        for item in six(Network::LocalNet) {
            let wire = item.to_wire().unwrap();
            assert_eq!(Item::from_wire(&wire, None).unwrap(), item, "{}", item.kind().name());
            assert_eq!(Item::from_wire(&wire, Some(item.kind())).unwrap(), item);
        }
        assert!(Item::from_wire(&[1, 2, 3], None).is_err());
        let (_, chunks) = sign_term_seal(&cx(Network::LocalNet), &city_key(), 300, 1, "rate,2,1\n").unwrap();
        assert_eq!(Item::from_wire(&Item::Chunk(chunks[0].clone()).to_wire().unwrap(), None).unwrap().kind(), Kind::TermChunk);
        assert!(verify(&Item::Chunk(chunks[0].clone()), Network::LocalNet, &Trust::Network).is_err(), "a chunk has nothing to verify");
    }

    #[test]
    fn story_16_7_the_award_terms_file_is_read_and_a_bad_one_refused() {
        let text = format!(
            r#"{{"code":"{}","city":11,"total":"10000000000","schedule":[2500,5000,10000],"commitment":"{}","expiry_epoch":9,"keys":["ignored"]}}"#,
            hex::encode([1u8; 32]),
            hex::encode([2u8; 32])
        );
        assert_eq!(parse_award_terms(&text).unwrap(), terms());
        assert!(parse_award_terms("not json").is_err());
        assert!(parse_award_terms(&text.replace("\"city\":11,", "")).unwrap_err().contains("no \"city\""));
        assert!(parse_award_terms(&text.replace("2500", "70000")).is_err());
    }

    #[test]
    fn story_16_7_the_tool_never_writes_over_the_key() {
        let dir = std::env::temp_dir().join(format!("agc-sign-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let key_file = dir.join("k");
        std::fs::write(&key_file, THROWAWAY_KEY).unwrap();
        assert!(refuse_to_overwrite_key(&key_file, &key_file).unwrap_err().contains("never writes over a key"));
        assert!(refuse_to_overwrite_key(&dir.join("./k"), &key_file).is_err(), "the same file by another spelling");
        assert!(refuse_to_overwrite_key(&dir.join("out.hex"), &key_file).is_ok());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **Story 18.19's twin (K13):** neither the tool, its command line, the key store nor the checkpoint tool names a re-key digest or tag, hashes, or signs
    /// by hand; each half is signed by the node's own function, which signs the verifier's own digest; the offline check calls the node's; and no command
    /// reads a key file past the one reader.
    #[test]
    fn story_18_19_the_tool_builds_no_preimage() {
        let forbidden = [
            "Sha256", "sha2", "Blake2", "Keccak", "Digest", "foundation_digest", "founder_digest", "digest_under", "REKEY_FOUNDATION_DOMAIN",
            "REKEY_FOUNDER_DOMAIN", "AGC/v1/rekey", "prefixed_hasher", "chain_prefix", ".sign(", "SigningKey", "ed25519_dalek", "ed25519_sign",
        ];
        let sources = [
            ("authority_sign.rs", include_str!("authority_sign.rs")),
            ("bin/agc_sign.rs", include_str!("bin/agc_sign.rs")),
            ("key_store.rs", include_str!("key_store.rs")),
            ("checkpoint_tool.rs", include_str!("checkpoint_tool.rs")),
        ];
        for (name, source) in sources {
            let code = non_test_code(source);
            for word in forbidden {
                assert!(!code.contains(word), "{name} names `{word}`: the tool must not build a preimage or sign by hand");
            }
        }
        let code = non_test_code(include_str!("authority_sign.rs"));
        for step in ["batch.sign_foundation_as(&genesis", "batch.sign_founder_as(&genesis", "batch.verify_halves(&genesis_of(network)"] {
            assert!(code.contains(step), "the tool no longer calls `{step}`");
        }
        let node = include_str!("../../../base_layer/core/src/chain_storage/foundation/rekey.rs");
        for (function, digest) in [("pub fn sign_foundation_as(", "self.foundation_digest(genesis)"), ("pub fn sign_founder_as(", "self.founder_digest(genesis)")] {
            let step = node.split(function).nth(1).expect(function).split("\n    }\n").next().unwrap();
            assert!(step.contains(digest) && !step.contains("prefixed_hasher"), "{step}");
        }
        assert_eq!(node.matches("prefixed_hasher(").count(), 1, "rekey.rs builds its digests in one place");
        // ⛔ The one reader: neither binary reads a `--key-file` itself. `parse_key_file` is in `agc_sign` for `key-seal` alone.
        let (sign_bin, checkpoint_bin) = (non_test_code(include_str!("bin/agc_sign.rs")), non_test_code(include_str!("bin/agc_checkpoint.rs")));
        // Story 23.5: `agc_checkpoint` reads the founder's hybrid key through its one reader, and nothing else.
        assert!(!checkpoint_bin.contains("parse_key_file") && !checkpoint_bin.contains("read_key_file") && checkpoint_bin.contains("read_founder_key(network, &key_file"));
        assert!(!checkpoint_bin.contains("std::fs::read(") && !checkpoint_bin.contains("std::fs::read_to_string(&key_file"));
        assert_eq!(sign_bin.matches("parse_key_file(").count(), 2, "key-seal's two sources of a seed, and nothing else");
        for read in ["std::fs::read(&common.key_file", "std::fs::read(key_file", "std::fs::read_to_string(&common.key_file", "std::fs::read_to_string(key_file"] {
            assert!(!sign_bin.contains(read), "{read}");
        }
    }

    /// A reason the form rules refuse (here a bidirectional override, which JSON does not escape) is shown to a signer as hex, never as text.
    #[test]
    fn story_18_19_a_refused_reason_is_shown_as_hex_not_text() {
        let fields = |reason: &str| {
            Item::Rekey(CityRekeyBatch {
                not_after_epoch: 9,
                reason_code: 1,
                reason_text: reason.as_bytes().to_vec(),
                entries: vec![RekeyEntry { city: 5, new_key: [3; 64], revision: 1 }],
                foundation_signatures: Vec::new(),
                founder_signatures: Vec::new(),
            })
            .fields()
        };
        assert_eq!(fields("the key was stolen")["reason"], "the key was stolen");
        for hostile in ["stolen \u{202e}neves", "stolen\u{1b}[2K"] {
            let said = fields(hostile)["reason"].as_str().unwrap().to_string();
            assert!(said.contains("not shown as text") && said.contains(&hex::encode(hostile)), "{said}");
            assert!(!said.contains(['\u{202e}', '\u{1b}']), "{said:?}");
        }
    }

    #[test]
    fn story_18_19_a_broken_or_late_submit_is_no_verdict() {
        use tonic::{Code, Status};
        for code in [Code::Cancelled, Code::DeadlineExceeded, Code::Unavailable, Code::Unknown, Code::Internal] {
            let said = super::submit_failure(&Status::new(code, "x"));
            assert!(said.contains("may or may not have taken it") && !said.contains("refused"), "{code:?}: {said}");
        }
        for code in [Code::InvalidArgument, Code::ResourceExhausted, Code::PermissionDenied, Code::Unimplemented] {
            assert!(super::submit_failure(&Status::new(code, "x")).starts_with("refused by the node"), "{code:?}");
        }
    }

    /// ⛔ **No second preimage:** neither this file nor the binary names a hash, a domain tag, a chain prefix or a direct signing call. The only signing
    /// steps are `tari_core`'s, beside the digest the verifier computes.
    #[test]
    fn story_16_7_the_signing_tool_builds_no_preimage() {
        let forbidden = [
            "Sha256",
            "sha2",
            "Blake2",
            "Keccak",
            "Digest",
            "prefixed_hasher",
            "chain_prefix",
            "sync_message",
            "AWARD_DIGEST_TAG",
            "CANCEL_DIGEST_TAG",
            "FOUNDATION_PAYMENT_DOMAIN",
            "TERM_SEAL_DOMAIN",
            "TAG_SYNC_SIGNATURE",
            "CHECKPOINT_DOMAIN",
            ".sign(",
            "SigningKey",
            "ed25519_dalek",
        ];
        for (name, source) in [("authority_sign.rs", include_str!("authority_sign.rs")), ("bin/agc_sign.rs", include_str!("bin/agc_sign.rs"))] {
            let code = non_test_code(source);
            for word in forbidden {
                assert!(!code.contains(word), "{name} names `{word}`: the tool must not build a preimage or sign by hand");
            }
        }
        // The signing steps it does use are the ones that sit beside the digests.
        let code = non_test_code(include_str!("authority_sign.rs"));
        for step in ["p.sign_as(&genesis", "seal.sign_as(&genesis", "SignedAward::sign(terms", "SignedCancel::sign(terms", "StageAction::first_sync(", "sign_to_wire("] {
            assert!(code.contains(step), "the tool no longer calls `{step}`");
        }
        // And each of those steps, in the node, reaches the verifier's own digest and builds no hasher of its own.
        let payment = include_str!("../../../base_layer/core/src/chain_storage/foundation.rs");
        let step = payment.split("pub fn sign_as(").nth(1).expect("FoundationPayment::sign_as").split("\n    }\n").next().unwrap();
        assert!(step.contains("self.digest(genesis)") && !step.contains("prefixed_hasher"), "{step}");
        let seal = include_str!("../../../base_layer/core/src/chain_storage/foundation/term.rs");
        let step = seal.split("pub fn sign_as(").nth(1).expect("TermDecisionSeal::sign_as").split("\n    }\n").next().unwrap();
        assert!(step.contains("self.digest(genesis)") && !step.contains("prefixed_hasher"), "{step}");
        let awards = include_str!("../../../base_layer/core/src/chain_storage/awards.rs");
        assert_eq!(awards.matches("prefixed_hasher(").count(), 2, "awards.rs builds exactly two digests: the award's and the cancellation's");
        assert_eq!(payment.matches("prefixed_hasher(").count(), 1, "foundation.rs builds exactly one digest: the payment's");
        assert_eq!(seal.matches("prefixed_hasher(").count(), 1, "term.rs builds exactly one digest: the seal's");
    }

    /// A key made by `keygen` (LocalNet's name, a fake offline machine), read back from its store on MainNet through the tool's own reader.
    fn tool_made(dir: &Path, name: &str) -> (CityKeyMaterial, CityPublicKey) {
        let interfaces = dir.join(format!("{name}-net"));
        std::fs::create_dir_all(interfaces.join("lo")).unwrap();
        std::fs::write(interfaces.join("lo/type"), "772\n").unwrap();
        let (store, public_file) = (dir.join(format!("{name}.store")), dir.join(format!("{name}.pub")));
        let passphrase = || Ok(Zeroizing::new(b"a throwaway passphrase for a test".to_vec()));
        let made = crate::keygen::keygen(
            &crate::keygen::KeygenRequest {
                network: Network::LocalNet,
                store: &store,
                public_file: &public_file,
                role: None,
                comment: None,
                offline_anyway: false,
                interfaces: &interfaces,
            },
            &mut { passphrase },
        )
        .expect("keygen");
        let (key, _) = read_hybrid_key_with(Network::MainNet, &store, "a throwaway", false, &mut { passphrase }).expect("the store reads");
        let public = crate::keygen::read_public_file(&public_file).expect("the public file reads").key;
        assert_eq!((key.public(), made.public.key), (public, public));

        // A damaged store is refused BEFORE a passphrase is asked, and no output goes over the public file.
        let sealed = std::fs::read(&store).unwrap();
        let mut weak = sealed.clone();
        weak[9..13].copy_from_slice(&1u32.to_be_bytes());
        for (bytes, why) in [(&sealed[..sealed.len() - 1], "truncated"), (&weak[..], "weaker than the floor")] {
            let damaged = dir.join(format!("{name}.damaged"));
            std::fs::write(&damaged, bytes).unwrap();
            let mut never = || -> Result<Zeroizing<Vec<u8>>, String> { panic!("a passphrase was asked for a damaged store") };
            let e = read_hybrid_key_with(Network::MainNet, &damaged, "a throwaway", false, &mut never).err().expect("refused");
            assert!(e.contains(why), "{e}");
        }
        assert!(refuse_to_overwrite_store(&public_file).unwrap_err().contains("public key file"));
        (key, public)
    }

    /// **Story 23.6: one item of EACH authority kind, signed with a key the tool made, verifies under the node's own `HybridStrict`** over the digest
    /// the node computes, under that key and under no other, and each half of the signature is needed. A re-key's two halves are signed by two keys.
    #[test]
    fn story_23_6_a_tool_signature_verifies_with_the_node_verifier() {
        use phase1_math::SignatureScheme;
        use tari_core::{
            chain_storage::{authority_sig::HybridStrict, awards::{AwardDigest, CancelDigest}},
            consensus::checkpoints::checkpoint_digest,
        };
        let dir = tempfile::tempdir().unwrap();
        let (key, public) = tool_made(dir.path(), "first");
        let (founder, founder_public) = tool_made(dir.path(), "second");
        assert_ne!(public, founder_public, "two runs of keygen make two keys");
        // An OpenSSH private key given as an authority key is refused with the reason, on every network, and no passphrase is asked.
        let openssh = dir.path().join("openssh");
        std::fs::write(&openssh, "-----BEGIN OPENSSH PRIVATE KEY-----\n").unwrap();
        for network in [Network::MainNet, Network::LocalNet] {
            let mut never = || -> Result<Zeroizing<Vec<u8>>, String> { panic!("a passphrase was asked for an OpenSSH file") };
            let e = read_hybrid_key_with(network, &openssh, "a throwaway", false, &mut never).err().expect("refused");
            assert!(e.contains("OpenSSH") && e.contains("D-844"), "{network:?}: {e}");
        }
        let net = Network::MainNet;
        let genesis = genesis_of(net);

        let payment = sign_payment(&cx(net), &key, &spec()).unwrap();
        let (seal, _) = sign_term_seal(&cx(net), &key, 300, 1, CSV).unwrap();
        let award = sign_award(net, false, &key, terms()).unwrap();
        let cancel = sign_cancel(net, false, &key, cancel_terms()).unwrap();
        let checkpoint = sign_checkpoint_item(net, false, &key, 77, [0x42; 32]).unwrap();
        // The re-key on LocalNet, one half by each key.
        let local = Network::LocalNet;
        let mut batch = make_rekey(
            local,
            &RekeySpec { city: 5, new_key: city_public(), revision: 1, not_after_epoch: 9, reason_code: 1, reason: b"a test".to_vec() },
        )
        .unwrap();
        sign_rekey_half(&cx(local), RekeyKey::Foundation(&key), &mut batch).unwrap();
        sign_rekey_half(&cx(local), RekeyKey::Founder(&founder), &mut batch).unwrap();
        let rekey_genesis = genesis_of(local);

        let signed: [(&str, CityPublicKey, [u8; 32], [u8; HYBRID_SIGNATURE_BYTES]); 7] = [
            ("foundation-payment", public, payment.digest(&genesis), payment.signatures[0].1),
            ("term-seal", public, seal.digest(&genesis), seal.signatures[0].1),
            ("award", public, award.terms.digest(&genesis), award.signature),
            ("cancel", public, cancel.terms.digest(&genesis), cancel.signature),
            (
                "checkpoint",
                public,
                checkpoint_digest(net, &genesis, 77, &checkpoint.block_hash),
                checkpoint.signatures[0].signature,
            ),
            ("rekey, Foundation half", public, batch.foundation_digest(&rekey_genesis), batch.foundation_signatures[0].1),
            ("rekey, founder half", founder_public, batch.founder_digest(&rekey_genesis), batch.founder_signatures[0].1),
        ];
        for (kind, signer, digest, signature) in &signed {
            assert!(HybridStrict::verify(signer, digest, signature), "{kind}");
            let other = if *signer == public { founder_public } else { public };
            assert!(!HybridStrict::verify(&other, digest, signature), "{kind}: under another key");
            for at in [0, 64] {
                let mut forged = *signature;
                forged[at] ^= 1;
                assert!(!HybridStrict::verify(signer, digest, &forged), "{kind}: byte {at} flipped");
            }
        }
        // Hedged (`mechanisms.md` §1.5): the same key over the same digest gives another SLH-DSA half, and the same Ed25519 half.
        let again = sign_award(net, false, &key, terms()).unwrap().signature;
        assert_eq!(again[..64], award.signature[..64]);
        assert_ne!(again[64..], award.signature[64..]);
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
}
