// Copyright 2026. The AggoraCoin Project
//
// Story 6.7a (D-921 item 1): **the ONE city-key generator for TestNet and MainNet.** `agc_sign city-seed-make`, `city-table`, `city-table-join`,
// `city-table-check`, `city-table-verify`, `city-key-public --seed-store` and `city-derive` are the command lines of this file; Story 6.7 (TestNet's seed act),
// Story 6.8 (the stub's `extract-city` and `issue`) and Story 23.9 (MainNet's ceremony, `docs/authority-keys.md` §1c) call them and add no second derivation.
//
// **The derivation** ([`derive_city_material`]), for a network N in {testnet, mainnet}, a 32-byte master and a city index i (a `u32`, little-endian):
//
//   Ed25519 seed        = SHA-512("AGC/v1/<N>-city-ed"  ‖ master ‖ i)[..32]
//   SLH-DSA material    = SHA-512("AGC/v1/<N>-city-slh" ‖ master ‖ i)[..48]      (`SK.seed ‖ SK.prf ‖ PK.seed`, FIPS 205 Algorithm 18)
//
// **The network is inside the tag** (D-921 (a)): the same master and index give different keys on the two networks, on both halves, and the two tags of a
// network keep its halves independent. `SHA-512(tag ‖ master ‖ i)` is a sound KDF because the master is already 32 uniform random bytes from the operating
// system (`city-seed-make`); no new crate is used. The shape is `localnet_city_secret`'s (`authority_sig.rs`) with a secret inside. LocalNet's keys are
// PUBLISHED and have their own derivation, so LocalNet (and any other network) is refused here by name. `node/scripts/city_seed_kat.py` is the independent check:
// the 80 bytes by `hashlib`, the Ed25519 half by RFC 8032's arithmetic, the SLH-DSA half by FIPS 205's algorithms written out in Python, none of it this code.
//
// **The seed store** is `key_store`'s version 3: the master, the network, the range of cities and the kind (a real seed or a REHEARSAL seed), sealed
// together. Every command that opens one refuses a store made for another network, and a city outside its range, by name.
//
// **Three guards** (D-921 (b)), each a function a test drives with values and no process:
//   * [`ceremony_guard`]: a MainNet command runs only under `--mainnet-ceremony`, never inside a loop or agent session, and (a REAL MainNet seed) only with the
//     passphrase typed at the real terminal: no `--passphrase-fd`, no `--i-am-offline-anyway`, standard input and error both terminals;
//   * the offline check (`keygen::check_offline`) before and after every passphrase;
//   * [`check_output`]: nothing made from a REHEARSAL seed has a name that does not end `.rehearsal`, and nothing a secret is in, and nothing a rehearsal
//     made, is written under a directory named `Resources` or `Public_keys`. Every file is created new and synced with its directory.
//
// No command prints a seed, a derived secret or a passphrase; the seed is only ever named by its SEED-ID (the first 8 bytes of `SHA-256("AGC/v1/city-seed-id" ‖
// seed)`, one-way), and a city's secrets are derived in memory, used and wiped; no per-city file is written by the tables. The seed is never an argument and never
// an environment variable. ⚠️ A rehearsal table of a RANDOM rehearsal seed that a human copies by hand into `Resources/` under a new name carries no marker
// (a joined table is the fixed 1,818,496 bytes): that is caught by the custody record and the founder's paper hashes (Story 23.9 B3), not by this file.
// `[CANDIDATE]`; unaudited; nothing clears I-9.
use std::{
    collections::{BTreeMap, HashMap},
    io::{IsTerminal, Read},
    path::{Component, Path},
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex,
    },
};

use phase1_math::{key_halves, CityPublicKey, CITY_COUNT};
use sha2::{Digest, Sha256, Sha512};
use tari_common::configuration::Network;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    authority_sign::{usable_city_key, CityKeyMaterial, CityKeySet},
    key_store::{self, check_city_range, KeyRole, SeedKind, SeedStore},
    keygen::{self, PublicKeyFile},
};

// ---- the derivation (D-921 (a)) --------------------------------------------------------------------------------------------------------

/// The domain tag of TestNet's Ed25519 seeds.
pub const TAG_TESTNET_ED: &[u8] = b"AGC/v1/testnet-city-ed";
/// The domain tag of TestNet's SLH-DSA key generation material.
pub const TAG_TESTNET_SLH: &[u8] = b"AGC/v1/testnet-city-slh";
/// The domain tag of MainNet's Ed25519 seeds.
pub const TAG_MAINNET_ED: &[u8] = b"AGC/v1/mainnet-city-ed";
/// The domain tag of MainNet's SLH-DSA key generation material.
pub const TAG_MAINNET_SLH: &[u8] = b"AGC/v1/mainnet-city-slh";
/// The domain tag of a seed's id.
const SEED_ID_TAG: &[u8] = b"AGC/v1/city-seed-id";

/// The (Ed25519, SLH-DSA) tags of `network`; LocalNet and any other network give an error naming why.
pub fn city_tags(network: Network) -> Result<(&'static [u8], &'static [u8]), String> {
    match network {
        Network::TestNet => Ok((TAG_TESTNET_ED, TAG_TESTNET_SLH)),
        Network::MainNet => Ok((TAG_MAINNET_ED, TAG_MAINNET_SLH)),
        other => Err(format!(
            "{other:?} has no city-key derivation here: its keys are not made from a seed (LocalNet's are PUBLISHED, `localnet_city_secret`); only testnet and mainnet are"
        )),
    }
}

fn check_city(city: u32) -> Result<(), String> {
    if city as usize >= CITY_COUNT {
        return Err(format!("city {city} is not on the roster 0..{CITY_COUNT}"));
    }
    Ok(())
}

/// **City `city`'s secrets under `master` on `network`.** Held in `Zeroizing` buffers; the hash outputs are wiped.
pub fn derive_city_material(network: Network, master: &[u8; 32], city: u32) -> Result<CityKeyMaterial, String> {
    let (tag_ed, tag_slh) = city_tags(network)?;
    check_city(city)?;
    let mut key = CityKeyMaterial { ed_seed: Zeroizing::new([0u8; 32]), slh_material: Zeroizing::new([0u8; 48]) };
    let mut ed = Sha512::new().chain_update(tag_ed).chain_update(master).chain_update(city.to_le_bytes()).finalize();
    key.ed_seed.copy_from_slice(&ed[..32]);
    ed.as_mut_slice().zeroize();
    let mut slh = Sha512::new().chain_update(tag_slh).chain_update(master).chain_update(city.to_le_bytes()).finalize();
    key.slh_material.copy_from_slice(&slh[..48]);
    slh.as_mut_slice().zeroize();
    Ok(key)
}

/// A seed's id: the first 8 bytes of `SHA-256("AGC/v1/city-seed-id" ‖ seed)`, in hex. One-way: it names the seed on paper and reveals nothing of it.
pub fn seed_id(seed: &[u8; 32]) -> String {
    hex::encode(&Sha256::new().chain_update(SEED_ID_TAG).chain_update(seed).finalize()[..8])
}

/// How many threads a derivation uses by default: every core the machine reports.
pub fn default_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// **The public keys of cities `first..first + count`**, derived in parallel (`std::thread::scope`: threads split the cities and never the arithmetic, so the
/// result is the same on any thread count). One SLH-DSA key generation is about 80 ms, so the whole roster is about 38 minutes on one core. `progress` is told
/// `(done, count)` about every 500 cities. A city's secrets exist only inside the worker that derives them.
pub fn derive_public_rows(
    network: Network,
    master: &[u8; 32],
    first: u32,
    count: u32,
    threads: usize,
    progress: &(dyn Fn(u32, u32) + Sync),
) -> Result<Vec<CityPublicKey>, String> {
    city_tags(network)?;
    check_city_range(first, count)?;
    let rows: Vec<Mutex<CityPublicKey>> = (0..count).map(|_| Mutex::new([0u8; 64])).collect();
    let (next, done) = (AtomicU32::new(0), AtomicU32::new(0));
    let failed: Mutex<Option<String>> = Mutex::new(None);
    std::thread::scope(|scope| {
        // A sane ceiling: --threads 100000 must not spawn a thread a city.
        let ceiling = (4 * default_threads()).min(count as usize).max(1);
        for _ in 0..threads.clamp(1, ceiling) {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                if at >= count || failed.lock().expect("no panic holds this lock").is_some() {
                    break;
                }
                match derive_city_material(network, master, first + at) {
                    Ok(material) => {
                        *rows[at as usize].lock().expect("no panic holds this lock") = material.public();
                        let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
                        if finished % 500 == 0 || finished == count {
                            progress(finished, count);
                        }
                    },
                    Err(e) => {
                        failed.lock().expect("no panic holds this lock").get_or_insert(e);
                        break;
                    },
                }
            });
        }
    });
    if let Some(e) = failed.into_inner().expect("no panic holds this lock") {
        return Err(e);
    }
    Ok(rows.into_iter().map(|row| row.into_inner().expect("no panic holds this lock")).collect())
}

// ---- the guards (D-921 (b)) -------------------------------------------------------------------------------------------------------------

/// **What the process looks like to the guard**, as a value: the names of its environment variables (a map; only the names matter, so the real process puts
/// an empty value for each) and whether standard input and standard error are terminals. A test builds one; [`CeremonyEnv::from_process`] reads the real one.
#[derive(Debug, Clone, Default)]
pub struct CeremonyEnv {
    pub vars: BTreeMap<String, String>,
    pub stdin_terminal: bool,
    pub stderr_terminal: bool,
}

impl CeremonyEnv {
    /// The real process: every variable's NAME (never its value), and the two terminals.
    pub fn from_process() -> Self {
        CeremonyEnv {
            vars: std::env::vars_os().map(|(name, _)| (name.to_string_lossy().into_owned(), String::new())).collect(),
            stdin_terminal: std::io::stdin().is_terminal(),
            stderr_terminal: std::io::stderr().is_terminal(),
        }
    }
}

/// The environment variable that says a process is inside a loop or agent session, if one is set. The three the loop's hook reads
/// (an internal planning record (not published): `BMAD_LOOP_RUN_DIR`, `BMAD_LOOP_TASK_ID`, `BMAD_LOOP_EVENTS_DIR`), `CLAUDECODE` (the Claude Code CLI sets it), and every
/// other variable of those two families (`BMAD_LOOP_*`, `CLAUDE_CODE_*`: a loop session also sets `BMAD_LOOP_MODE`, `BMAD_LOOP_STORY_KEY`,
/// `BMAD_LOOP_STATE_DIR`, `CLAUDE_CODE_ENTRYPOINT` and `CLAUDE_CODE_SESSION_ID`, read from a session's `env` on 2026-12-11). Being SET is enough: an empty value counts.
pub fn loop_session_marker(env: &CeremonyEnv) -> Option<&str> {
    env.vars.keys().map(String::as_str).find(|name| {
        matches!(*name, "BMAD_LOOP_RUN_DIR" | "BMAD_LOOP_TASK_ID" | "BMAD_LOOP_EVENTS_DIR" | "CLAUDECODE") ||
            name.starts_with("BMAD_LOOP_") ||
            name.starts_with("CLAUDE_CODE_")
    })
}

/// What a command's flags say about where its secrets come from and whether it may run on a machine that can be reached.
#[derive(Debug, Clone, Copy, Default)]
pub struct Access {
    /// `--mainnet-ceremony`.
    pub mainnet_ceremony: bool,
    /// `--passphrase-fd` was given: the passphrase comes from a pipe, not the terminal.
    pub passphrase_fd: bool,
    /// `--i-am-offline-anyway` was given.
    pub offline_anyway: bool,
}

/// **The MainNet guard** (D-921 (b)). TestNet needs none of it (its coins are worthless; its seed act is the founder's by Story 6.7's rule). On MainNet, for every
/// command that makes, opens or derives from a seed store:
///   1. no `--mainnet-ceremony`: refused by name, before a passphrase is read;
///   2. inside a loop or agent session ([`loop_session_marker`]): refused by name, with or without the flag;
///   3. a REAL seed (`kind` is `Some(Real)`) also needs the passphrase typed at the real terminal, twice, no echo: `--passphrase-fd` is refused,
///      `--i-am-offline-anyway` is refused, and standard input and standard error must both be terminals. A REHEARSAL seed keeps 1 and 2 and may take its
///      passphrase from a pipe, so the rehearsal script (`testnet/scripts/city_ceremony_rehearsal.sh`), which runs outside any loop session, works.
/// `kind` is `None` before a store is opened (its kind is sealed inside it): 1 and 2 are judged before the passphrase is asked for, 3 once the kind is known.
/// Any network but TestNet and MainNet is refused (no seed derives its keys).
pub fn ceremony_guard(network: Network, kind: Option<SeedKind>, access: &Access, env: &CeremonyEnv) -> Result<(), String> {
    match network {
        Network::TestNet => return Ok(()),
        Network::MainNet => {},
        other => return city_tags(other).map(|_| ()),
    }
    if !access.mainnet_ceremony {
        return Err("refused: a MainNet city-key command runs only under --mainnet-ceremony (docs/authority-keys.md §1c); nothing was read".to_string());
    }
    if let Some(marker) = loop_session_marker(env) {
        return Err(format!(
            "refused: a MainNet city-key command never runs inside a loop or agent session, and this one is in one: the environment variable {marker} is set. Unset it and run the command by hand, on the offline machine, at a terminal (this refusal reads variable names only: it is a guard against accident, not a barrier)"
        ));
    }
    if kind == Some(SeedKind::Real) {
        if access.passphrase_fd {
            return Err("refused: a REAL MainNet seed's passphrase is typed at the terminal, twice, with no echo: --passphrase-fd is not allowed".to_string());
        }
        if access.offline_anyway {
            return Err("refused: --i-am-offline-anyway is for TestNet: a REAL MainNet seed is made and opened on a machine that is offline".to_string());
        }
        if !env.stdin_terminal || !env.stderr_terminal {
            return Err("refused: a REAL MainNet seed is made and opened at a real terminal: standard input and standard error must both be terminals".to_string());
        }
    }
    Ok(())
}

/// The offline check before or after a passphrase: refuses while a network interface is up, unless `--i-am-offline-anyway` (TestNet), when it warns.
fn offline(access: &Access, interfaces: &Path, note: &dyn Fn(&str)) -> Result<(), String> {
    if let Some(warning) = keygen::check_offline(interfaces, access.offline_anyway)? {
        note(&format!("warning: {warning}"));
    }
    Ok(())
}

/// The directory a new file `out` would be created in: `.` for a bare name.
fn parent_of(out: &Path) -> &Path {
    match out.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// Refuses `out` if its directory, resolved, is or lies under a directory named `Resources` or `Public_keys` (the case ignored).
fn refuse_repository_dirs(out: &Path, what: &str) -> Result<(), String> {
    let parent = parent_of(out);
    let resolved = parent.canonicalize().map_err(|e| format!("{}: the directory of {} cannot be resolved: {e}", parent.display(), out.display()))?;
    for component in resolved.components() {
        if let Component::Normal(name) = component {
            let name = name.to_string_lossy();
            if name.eq_ignore_ascii_case("Resources") || name.eq_ignore_ascii_case("Public_keys") {
                return Err(format!(
                    "refused: {} would be written under a directory named {name}: {what} never lands in Resources/ or Public_keys/ (D-921 (b)); write it elsewhere",
                    out.display()
                ));
            }
        }
    }
    Ok(())
}

/// **What may be written where.** Nothing is written over a file. A file made from a REHEARSAL seed has a name ending `.rehearsal` and is never written under
/// `Resources/` or `Public_keys/`; a file that holds a SECRET (a seed store, a city's key store) is never written there either, rehearsal or not.
pub fn check_output(out: &Path, kind: SeedKind, secret: bool) -> Result<(), String> {
    let Some(name) = out.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Err(format!("{} names no file", out.display()));
    };
    keygen::exists(out)?;
    if kind == SeedKind::Rehearsal {
        if !name.ends_with(".rehearsal") {
            return Err(format!("refused: {} is made from a REHEARSAL seed, so its name ends `.rehearsal`", out.display()));
        }
        refuse_repository_dirs(out, "anything made from a rehearsal seed")?;
    } else if secret {
        refuse_repository_dirs(out, "a file that holds a secret")?;
    }
    Ok(())
}

// ---- reading the sealed store ------------------------------------------------------------------------------------------------------------

/// A file's bytes, no more than `max` of them, in a buffer that is wiped.
fn read_bounded(path: &Path, max: usize) -> Result<Zeroizing<Vec<u8>>, String> {
    let at = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut bytes = Zeroizing::new(Vec::with_capacity(max + 1));
    std::fs::File::open(path).map_err(at)?.take(max as u64 + 1).read_to_end(&mut bytes).map_err(at)?;
    if bytes.len() > max {
        return Err(format!("{} is larger than {max} bytes: not what this command reads", path.display()));
    }
    Ok(bytes)
}

fn word(network: Network) -> &'static str {
    match network {
        Network::MainNet => "mainnet",
        Network::TestNet => "testnet",
        Network::LocalNet => "localnet",
    }
}

/// The range `first..first + count`, for a message.
fn span(first: u32, count: u32) -> String {
    format!("{first}..{}", u64::from(first) + u64::from(count))
}

/// What every command that opens a seed store needs from its caller. The closures are the passphrase's two sources: a terminal or a pipe in the tool, a
/// literal in a test.
pub struct Runtime<'a> {
    pub env: &'a CeremonyEnv,
    /// [`keygen::NETWORK_INTERFACES`]; a test gives its own.
    pub interfaces: &'a Path,
    /// Where a message for the operator goes (standard error, in the tool).
    pub note: &'a (dyn Fn(&str) + Sync),
    pub threads: usize,
}

type Passphrase<'a> = &'a mut dyn FnMut() -> Result<Zeroizing<Vec<u8>>, String>;

/// **Opens the seed store at `path` for `network`**: the MainNet guard (before the passphrase, then again with the store's kind), the store judged by name
/// (a version-1 or version-2 store is refused before the passphrase), the offline check before and after the passphrase, and the network the store records
/// compared with `network`.
fn open_seed_store(path: &Path, network: Network, access: &Access, rt: &Runtime<'_>, passphrase: Passphrase<'_>) -> Result<SeedStore, String> {
    city_tags(network)?;
    ceremony_guard(network, None, access, rt.env)?;
    let bytes = read_bounded(path, 4096)?;
    let in_file = |e: String| format!("{}: {e}", path.display());
    if !key_store::is_store(&bytes) {
        return Err(in_file("not a sealed key store: a seed store is made by `agc_sign city-seed-make`".to_string()));
    }
    if key_store::judge_header(&bytes).map_err(in_file)? != key_store::SEED_FORMAT_VERSION {
        return Err(in_file(
            "this store is a key (version 1 or 2), not a city-key seed (version 3): a seed store is made by `agc_sign city-seed-make`".to_string(),
        ));
    }
    offline(access, rt.interfaces, rt.note)?;
    let pass = passphrase()?;
    offline(access, rt.interfaces, rt.note)?;
    let store = key_store::open_seed(&bytes, &pass).map_err(in_file)?;
    if store.network != network {
        return Err(format!(
            "refused: {} is a seed store made for {}, and --network is {}: a store opened for the wrong network derives nothing",
            path.display(),
            word(store.network),
            word(network)
        ));
    }
    ceremony_guard(store.network, Some(store.kind), access, rt.env)?;
    Ok(store)
}

/// A city outside the store's range is refused, naming both.
fn city_in_range(store: &SeedStore, city: u32) -> Result<(), String> {
    check_city(city)?;
    if city < store.first || u64::from(city) >= u64::from(store.first) + u64::from(store.count) {
        return Err(format!("refused: city {city} is outside the seed store's range {}", span(store.first, store.count)));
    }
    Ok(())
}

// ---- city-seed-make --------------------------------------------------------------------------------------------------------------------

/// What `city-seed-make` is asked for.
pub struct SeedMake<'a> {
    pub network: Network,
    pub first: u32,
    pub count: u32,
    pub out: &'a Path,
    pub kind: SeedKind,
    pub access: Access,
}

/// **Makes a seed store**: a master from the operating system's generator and nowhere else, sealed (version 3) with its network, range and kind. Prints (gives)
/// the path, the network, the range, the kind and the seed-id; never the seed.
pub fn seed_make(request: &SeedMake<'_>, rt: &Runtime<'_>, new_passphrase: Passphrase<'_>) -> Result<Vec<String>, String> {
    city_tags(request.network)?;
    check_city_range(request.first, request.count)?;
    ceremony_guard(request.network, Some(request.kind), &request.access, rt.env)?;
    check_output(request.out, request.kind, true)?;
    offline(&request.access, rt.interfaces, rt.note)?;
    let passphrase = new_passphrase()?;
    offline(&request.access, rt.interfaces, rt.note)?;
    // The operating system's generator, and no other source of a seed.
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(seed.as_mut_slice()).map_err(|e| format!("the operating system gave no randomness: {e}"))?;
    let store = key_store::seal_seed(&seed, request.network, request.first, request.count, request.kind, &passphrase)?;
    let expected = SeedStore { seed: seed.clone(), network: request.network, first: request.first, count: request.count, kind: request.kind };
    key_store::write_new_verified_seed(request.out, &store, &passphrase, &expected)?;
    Ok(vec![
        format!("seed store: {}", request.out.display()),
        format!("network: {}", word(request.network)),
        format!("cities: {} ({} cities)", span(request.first, request.count), request.count),
        format!("kind: {}", request.kind.word()),
        format!("seed-id: {}", seed_id(&seed)),
    ])
}

// ---- the part file and the joined table --------------------------------------------------------------------------------------------------

const PART_MAGIC: &[u8; 8] = b"AGCCPART";
const PART_VERSION: u8 = 1;
/// magic 8, version 1, network 1, kind 1, first 4, count 4.
const PART_HEADER_BYTES: usize = 8 + 1 + 1 + 1 + 4 + 4;
const ROW_BYTES: usize = 64;
/// The bytes of a whole joined table: 28,414 rows of 64.
pub const TABLE_BYTES: usize = CITY_COUNT * ROW_BYTES;
/// The most a part file can be: a header, every row of the roster and the trailing hash (a full-range part is larger than a joined table).
pub const MAX_PART_BYTES: usize = PART_HEADER_BYTES + CITY_COUNT * ROW_BYTES + 32;

/// **A part of the table, public**: the keys of cities `first..first + count`, from one seed store. `AGCCPART ‖ version 1 ‖ network 1 ‖ kind 1 ‖ first u32 BE ‖
/// count u32 BE ‖ rows (64 B each) ‖ SHA-256 of all of it`. It holds no secret, and says whether its seed was a rehearsal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub network: Network,
    pub kind: SeedKind,
    pub first: u32,
    pub count: u32,
    pub rows: Vec<CityPublicKey>,
}

/// Every row passes the node's own key rule, and no half repeats within `rows`: the first fault is named by its city.
pub fn check_rows(first: u32, rows: &[CityPublicKey]) -> Result<(), String> {
    let (mut seen_ed, mut seen_slh): (HashMap<[u8; 32], u32>, HashMap<[u8; 32], u32>) = (HashMap::new(), HashMap::new());
    for (at, row) in rows.iter().enumerate() {
        let city = first + at as u32;
        usable_city_key(row).map_err(|why| format!("city {city}'s key is not a usable hybrid key: {why}"))?;
        let (ed, slh) = key_halves(row);
        if let Some(other) = seen_ed.insert(*ed, city) {
            return Err(format!("city {city} repeats the Ed25519 half of city {other}"));
        }
        if let Some(other) = seen_slh.insert(*slh, city) {
            return Err(format!("city {city} repeats the SLH-DSA half of city {other}"));
        }
    }
    Ok(())
}

impl Part {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(PART_HEADER_BYTES + self.rows.len() * ROW_BYTES + 32);
        out.extend_from_slice(PART_MAGIC);
        out.push(PART_VERSION);
        out.push(key_store::seed_network_byte(self.network).expect("a part is made for testnet or mainnet"));
        out.push(self.kind.byte());
        out.extend_from_slice(&self.first.to_be_bytes());
        out.extend_from_slice(&self.count.to_be_bytes());
        for row in &self.rows {
            out.extend_from_slice(row);
        }
        let digest = Sha256::digest(&out);
        out.extend_from_slice(&digest);
        out
    }

    /// **Parses a part file**, judging every field: the magic, the version, the network, the kind, the range, the exact length, the trailing hash, every row
    /// and that no half repeats. A wrong length or a repeated half is refused by name.
    pub fn parse(bytes: &[u8]) -> Result<Part, String> {
        if bytes.len() < PART_HEADER_BYTES + 32 || !bytes.starts_with(PART_MAGIC) {
            return Err("not a city-table part file".to_string());
        }
        if bytes[8] != PART_VERSION {
            return Err(format!("a part file of version {}: this build reads version {PART_VERSION}", bytes[8]));
        }
        let network = key_store::seed_network_of(bytes[9])?;
        let kind = SeedKind::from_byte(bytes[10])?;
        let first = u32::from_be_bytes([bytes[11], bytes[12], bytes[13], bytes[14]]);
        let count = u32::from_be_bytes([bytes[15], bytes[16], bytes[17], bytes[18]]);
        check_city_range(first, count).map_err(|e| format!("the part's range is refused: {e}"))?;
        let want = PART_HEADER_BYTES + count as usize * ROW_BYTES + 32;
        if bytes.len() != want {
            return Err(format!("the part file is {} bytes; {count} rows need exactly {want}: it was edited or cut", bytes.len()));
        }
        let (body, trailer) = bytes.split_at(bytes.len() - 32);
        if Sha256::digest(body).as_slice() != trailer {
            return Err("the part file's trailing sha256 does not match its bytes: it was edited".to_string());
        }
        let rows: Vec<CityPublicKey> = body[PART_HEADER_BYTES..]
            .chunks_exact(ROW_BYTES)
            .map(|c| <CityPublicKey>::try_from(c).expect("a chunk is 64 bytes"))
            .collect();
        check_rows(first, &rows)?;
        Ok(Part { network, kind, first, count, rows })
    }
}

/// **Joins parts into the 1,818,496-byte table**, or names the first fault: a part for another network, a rehearsal part beside a real one, a gap, an overlap
/// (a repeated city), a sum other than 28,414, and (the node's own parser) a half that repeats across parts or a row the node would refuse. Parts are given in
/// any order; the table is in roster order.
pub fn join_parts(network: Network, parts: &[Part]) -> Result<Vec<u8>, String> {
    city_tags(network)?;
    let Some(head) = parts.first() else { return Err("no part was given".to_string()) };
    for (i, part) in parts.iter().enumerate() {
        if part.network != network {
            return Err(format!("part {} is for {}, and --network is {}: parts of two networks never join", i + 1, word(part.network), word(network)));
        }
        if part.kind != head.kind {
            return Err(format!(
                "part {} is a {} part and part 1 is a {} part: a rehearsal part never joins a real one",
                i + 1,
                part.kind.word(),
                head.kind.word()
            ));
        }
    }
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by_key(|&i| (parts[i].first, i));
    let mut next = 0u64;
    for (at, &i) in order.iter().enumerate() {
        let part = &parts[i];
        let first = u64::from(part.first);
        if first < next {
            // The part actually overlapped: the earlier one (in sorted order) whose range reaches past this part's first city.
            let overlapped = order[..at].iter().rev().find(|&&j| u64::from(parts[j].first) + u64::from(parts[j].count) > first).copied();
            let who = overlapped.map_or_else(String::new, |j| format!("part {} (cities {})", j + 1, span(parts[j].first, parts[j].count)));
            return Err(format!(
                "part {} (cities {}) overlaps {who}: city {first} is covered twice",
                i + 1,
                span(part.first, part.count)
            ));
        }
        if first > next {
            return Err(format!("no part covers cities {next}..{first}: a gap before part {} (cities {})", i + 1, span(part.first, part.count)));
        }
        next = first + u64::from(part.count);
    }
    if next != CITY_COUNT as u64 {
        return Err(format!("the parts cover cities 0..{next}, not the roster's 0..{CITY_COUNT}"));
    }
    let mut table = Vec::with_capacity(TABLE_BYTES);
    for &i in &order {
        for row in &parts[i].rows {
            table.extend_from_slice(row);
        }
    }
    CityKeySet::parse(&table).map_err(|e| format!("the joined table is not accepted by the node's own parser: {e}"))?;
    Ok(table)
}

/// The `.sha256` line of a file named `name`: `<64 hex>  <name>`.
fn sha256_line(bytes: &[u8], name: &str) -> String {
    format!("{}  {name}", hex::encode(Sha256::digest(bytes)))
}

// ---- city-table --------------------------------------------------------------------------------------------------------------------------

/// **Makes a part file from a seed store**: every city of the store's range, derived in parallel, each row checked, written new. The range is the store's.
pub fn table_make(
    network: Network,
    seed_store: &Path,
    out: &Path,
    access: &Access,
    rt: &Runtime<'_>,
    passphrase: Passphrase<'_>,
) -> Result<Vec<String>, String> {
    city_tags(network)?;
    keygen::exists(out)?;
    let store = open_seed_store(seed_store, network, access, rt, passphrase)?;
    check_output(out, store.kind, false)?;
    let progress = |done: u32, of: u32| (rt.note)(&format!("derived {done} of {of} cities"));
    let rows = derive_public_rows(store.network, &store.seed, store.first, store.count, rt.threads, &progress)?;
    check_rows(store.first, &rows)?;
    let part = Part { network: store.network, kind: store.kind, first: store.first, count: store.count, rows };
    let bytes = part.encode();
    key_store::write_new(out, &bytes)?;
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(vec![
        format!("part: {}", out.display()),
        format!("network: {}", word(store.network)),
        format!("cities: {} ({} cities)", span(store.first, store.count), store.count),
        format!("kind: {}", store.kind.word()),
        format!("seed-id: {}", seed_id(&store.seed)),
        sha256_line(&bytes, &name),
    ])
}

// ---- city-table-join, city-table-check ------------------------------------------------------------------------------------------------

/// **Joins part files into the table**, writing it new beside its `.sha256` line. Joined REHEARSAL parts are written only to a name ending `.rehearsal` and
/// never under `Resources/` or `Public_keys/`; a real join writes beside the committed table and never over it (a file that exists is refused).
pub fn table_join(network: Network, part_paths: &[&Path], out: &Path, note: &dyn Fn(&str)) -> Result<Vec<String>, String> {
    city_tags(network)?;
    let mut parts = Vec::with_capacity(part_paths.len());
    for path in part_paths {
        let bytes = read_bounded(path, MAX_PART_BYTES)?;
        parts.push(Part::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    let kind = parts.first().map_or(SeedKind::Real, |p| p.kind);
    let sidecar = {
        let mut name = out.as_os_str().to_owned();
        name.push(if kind == SeedKind::Rehearsal { ".sha256.rehearsal" } else { ".sha256" });
        std::path::PathBuf::from(name)
    };
    let table = join_parts(network, &parts)?;
    check_output(out, kind, false)?;
    check_output(&sidecar, kind, false)?;
    key_store::write_new(out, &table)?;
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let line = sha256_line(&table, &name);
    if let Err(e) = key_store::write_new(&sidecar, format!("{line}\n").as_bytes()) {
        // The table was created new by this call: it is removed, so a half-made pair is never left behind.
        let left = match std::fs::remove_file(out) {
            Ok(()) => "the table just written is removed".to_string(),
            Err(also) => format!("the table just written could NOT be removed ({also}): delete {}", out.display()),
        };
        return Err(format!("{e}; {left}"));
    }
    note(&format!("wrote {} bytes to {} and its sha256 line to {}", table.len(), out.display(), sidecar.display()));
    Ok(vec![line, format!("table: {}", out.display()), format!("kind: {}", kind.word())])
}

/// **Checks a joined table, public**: parses it with the node's own parser and gives its hash and `ok`. Reads no seed.
pub fn table_check(path: &Path) -> Result<Vec<String>, String> {
    let bytes = read_bounded(path, TABLE_BYTES)?;
    let set = CityKeySet::parse(&bytes).map_err(|e| format!("{}: not a table the node accepts: {e}", path.display()))?;
    if set.len() != CITY_COUNT {
        return Err(format!("{}: {} rows; the roster has {CITY_COUNT}", path.display(), set.len()));
    }
    Ok(vec![format!("sha256 {}", hex::encode(Sha256::digest(&bytes[..]))), format!("ok: {} rows of 64 bytes, every half distinct", set.len())])
}

// ---- city-table-verify -------------------------------------------------------------------------------------------------------------------

/// **Re-derives and compares**: the rows of a part file (or, of a joined table, the rows in the store's range) against what the seed gives, naming the first row
/// that differs. A part for another network or kind, or outside the store's range, is refused by name before anything is derived.
pub fn table_verify(
    network: Network,
    seed_store: &Path,
    table: &Path,
    access: &Access,
    rt: &Runtime<'_>,
    passphrase: Passphrase<'_>,
) -> Result<Vec<String>, String> {
    city_tags(network)?;
    // The store first: it refuses while a network interface is up, before anything else is said about the files.
    let store = open_seed_store(seed_store, network, access, rt, passphrase)?;
    let bytes = read_bounded(table, MAX_PART_BYTES)?;
    let (first, count, theirs): (u32, u32, Vec<CityPublicKey>) = if bytes.starts_with(PART_MAGIC) {
        let part = Part::parse(&bytes).map_err(|e| format!("{}: {e}", table.display()))?;
        if part.network != store.network {
            return Err(format!("refused: the part is for {}, and the seed store for {}", word(part.network), word(store.network)));
        }
        if part.kind != store.kind {
            return Err(format!("refused: the part is a {} part, and the seed store a {} seed", part.kind.word(), store.kind.word()));
        }
        let inside = part.first >= store.first && u64::from(part.first) + u64::from(part.count) <= u64::from(store.first) + u64::from(store.count);
        if !inside {
            return Err(format!(
                "refused: the part's cities {} are not inside the seed store's range {}",
                span(part.first, part.count),
                span(store.first, store.count)
            ));
        }
        (part.first, part.count, part.rows)
    } else if bytes.len() == TABLE_BYTES {
        let start = store.first as usize * ROW_BYTES;
        let end = start + store.count as usize * ROW_BYTES;
        let rows = bytes[start..end].chunks_exact(ROW_BYTES).map(|c| <CityPublicKey>::try_from(c).expect("a chunk is 64 bytes")).collect();
        (store.first, store.count, rows)
    } else {
        return Err(format!("{}: neither a part file nor a joined table of {TABLE_BYTES} bytes", table.display()));
    };
    // In chunks, so the FIRST row that differs is named as soon as its chunk is derived (a wrong file costs one chunk, not the roster).
    const CHUNK: u32 = 512;
    let mut done = 0u32;
    while done < count {
        let take = CHUNK.min(count - done);
        let ours = derive_public_rows(store.network, &store.seed, first + done, take, rt.threads, &|_, _| {})?;
        for (at, ours) in ours.iter().enumerate() {
            let theirs = &theirs[done as usize + at];
            if theirs != ours {
                return Err(format!(
                    "row {} differs: the file has {}, the seed derives {}",
                    first as usize + done as usize + at,
                    hex::encode(theirs),
                    hex::encode(ours)
                ));
            }
        }
        done += take;
        (rt.note)(&format!("verified {done} of {count} cities"));
    }
    Ok(vec![format!(
        "ok: cities {} of {} equal what seed {} derives for {}",
        span(first, count),
        table.display(),
        seed_id(&store.seed),
        word(store.network)
    )])
}

// ---- city-key-public and city-derive -----------------------------------------------------------------------------------------------------

/// **One city's public key** from a seed store: the 128 hex characters. A city outside the store's range is refused.
pub fn key_public(
    network: Network,
    seed_store: &Path,
    city: u32,
    access: &Access,
    rt: &Runtime<'_>,
    passphrase: Passphrase<'_>,
) -> Result<String, String> {
    let store = open_seed_store(seed_store, network, access, rt, passphrase)?;
    city_in_range(&store, city)?;
    let material = derive_city_material(store.network, &store.seed, city)?;
    Ok(hex::encode(material.public()))
}

/// What `city-derive` is asked for.
pub struct Derive<'a> {
    pub network: Network,
    pub seed_store: &'a Path,
    pub city: u32,
    /// The city's own key store (version 2, role `city`), under a NEW passphrase.
    pub out: &'a Path,
    /// The city's public file.
    pub public_file: &'a Path,
    pub comment: Option<&'a str>,
    /// A joined table (or a part) to check the derived public key against.
    pub table: Option<&'a Path>,
    pub access: Access,
}

/// **Hands a city its key**: the city's secrets, derived from the seed store, sealed in a version-2 store (role `city`) under a new passphrase, and its public
/// file (`agc-hybrid-v1 ... city ...`). Given a table, the public half must be that table's row. The city's secrets are in memory only until they are sealed.
pub fn derive_one(request: &Derive<'_>, rt: &Runtime<'_>, passphrase: Passphrase<'_>, new_passphrase: Passphrase<'_>) -> Result<Vec<String>, String> {
    city_tags(request.network)?;
    keygen::exists(request.out)?;
    keygen::exists(request.public_file)?;
    if request.out == request.public_file {
        return Err("--out and --pub name one file".to_string());
    }
    let store = open_seed_store(request.seed_store, request.network, &request.access, rt, passphrase)?;
    city_in_range(&store, request.city)?;
    check_output(request.out, store.kind, true)?;
    check_output(request.public_file, store.kind, false)?;
    let comment = match request.comment {
        Some(comment) => comment.to_string(),
        None => format!("{} city {}", word(store.network), request.city),
    };
    keygen::check_comment(&comment)?;
    let material = derive_city_material(store.network, &store.seed, request.city)?;
    let public = material.public();
    if let Some(table) = request.table {
        let bytes = read_bounded(table, MAX_PART_BYTES)?;
        let theirs = if bytes.starts_with(PART_MAGIC) {
            let part = Part::parse(&bytes).map_err(|e| format!("{}: {e}", table.display()))?;
            request.city.checked_sub(part.first).and_then(|at| part.rows.get(at as usize).copied())
        } else if bytes.len() == TABLE_BYTES {
            bytes.chunks_exact(ROW_BYTES).nth(request.city as usize).and_then(|c| <CityPublicKey>::try_from(c).ok())
        } else {
            return Err(format!("{}: neither a part file nor a joined table of {TABLE_BYTES} bytes", table.display()));
        };
        match theirs {
            Some(row) if row == public => {},
            Some(_) => return Err(format!("refused: the key derived for city {} is not row {} of {}", request.city, request.city, table.display())),
            None => return Err(format!("refused: {} holds no row for city {}", table.display(), request.city)),
        }
    }
    let new = new_passphrase()?;
    offline(&request.access, rt.interfaces, rt.note)?;
    let (sealed, sealed_public) = key_store::seal_hybrid(&material, KeyRole::City, &new)?;
    debug_assert_eq!(sealed_public, public);
    key_store::write_new_verified_hybrid(request.out, &sealed, &new, &public, KeyRole::City)?;
    let file = PublicKeyFile { key: public, role: KeyRole::City, comment };
    let written = keygen::write_public(request.public_file, &file.line(), &key_store::sync_parent_dir).and_then(|()| {
        if keygen::read_public_file(request.public_file).is_ok_and(|back| back == file) {
            Ok(())
        } else {
            let _ = std::fs::remove_file(request.public_file);
            Err(format!("{}: the public file just written does not read back", request.public_file.display()))
        }
    });
    if let Err(e) = written {
        let left = match std::fs::remove_file(request.out) {
            Ok(()) => "the store just made is removed".to_string(),
            Err(also) => format!("the store just made could NOT be removed ({also}): delete it"),
        };
        return Err(format!("{e}; no key is made, and {left}"));
    }
    Ok(vec![file.line(), keygen::fingerprint(&file.key)])
}

#[cfg(test)]
mod tests;
