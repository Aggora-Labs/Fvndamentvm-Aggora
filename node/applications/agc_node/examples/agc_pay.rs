// Copyright 2026. The AggoraCoin Project
//
// Story 3.3d: **the wallet side of the ten-node payment test.** `testnet/scripts/agc_live.py payment` drives this the way it drives
// `agc_miner`: one JSON line on stdout per call, everything else on stderr. It is the REAL wallet crate (`wallet/`, a dev-dependency of
// this crate and nowhere else: the wallet imports nothing from node/) building a REAL PLONK payment (751 B, or 1,551 B with the handshake trailer of a first payment; Story 24.7a) through the pinned `agc_prover` (Story 14.8), and the
// wallet's own `GrpcTransport` talking to a live node. It is an EXAMPLE, not a binary: it is test tooling, never shipped with the node.
//
//   new       a wallet file (testnet passphrase, Kdf::TESTING) and its keys: prints the address and the note key `pk`
//             (`agc_miner --coinbase-pk` pays it)
//   build     reads the chain a node KEPT on disk, rebuilds the wallet's view of the note tree with the wallet's own Poseidon2, checks
//             it against EVERY block's `note_root`, and builds `--count` payments of the same note (same nullifier, different
//             randomness: the second is a double spend of the first)
//   submit    offers a payment file to a node with the wallet's transport; the node's refusal comes back verbatim
//   status    where the node says a payment is, and which payment it says spent the nullifier (DW-271)
//   scan      Stories 9.2 and 9.5 (D-131): the wallet's own scan of a LIVE node through `GetAgcPublicNotes`, `GetAgcEncryptedOutputs` and
//             `GetAgcCiphertexts` (`GrpcChainSource`, no data directory read): the coinbase notes AND the payments it finds, with their leaf and amount
//   counter   a city's public counters on a node
//   confirm   `submit::confirm` with a transport that forgets at `--depth` (the shipped depth (MAX_REWIND_DEPTH, 1,440) is far deeper than a local test mines)
//   spent     how many nullifiers a wallet has recorded as spent
//   award     Story 9.3: a Mechanism 3 AWARD for a city, signed with that city's LocalNet key (its secret is PUBLISHED, `Resources/
//             build_localnet_city_keys.py`: the seed of city `i` is `sha256("AGC/v1/localnet-city-key" || i LE)`). It draws the award's hash
//             chain `k(n+1) -> ... -> k1` (`k(i-1) = H(TAG_PROGRESS_LINK, code, k(i))`), takes `K1 = public(k1)`, derives
//             `C = H(TAG_AWARD_COMMIT, code, K1_hi, K1_lo, expiry_epoch)` (D-132/D-134/D-135) and writes everything to `--out`
//   sync      the FIRST sync of that award: `K1`, the payee and `k1`'s signature over `sync_message(G, C, payee)` (never `k1` itself; `G` is the chain's genesis hash, D-212)
//   release   release number `--n` (1-based): the next link `k(n+1)` and checkpoint `schedule[n-1]`
//   cancel    a cancellation of the award, signed with the city's key over `CancelDigest`
//   (each of the four submits through `SubmitAgcItem` when `--node` is given; without it, it only builds and prints the wire bytes)
//   award --node N   Story 11.3 (D-209): before it offers, prints the NODE's own cap figures for the city ("this epoch's cap A AGC, already
//             claimed B, headroom H": `GetAgcCityCounter`'s `epoch_cap` and `claimed_in_epoch`, never recomputed here) and refuses LOCALLY an
//             award whose total plus its item fee is over the headroom, naming the number and suggesting `--split`. A COURTESY, not the check:
//             the node's refusal is the rule, and `--no-preflight` sends the award regardless so that refusal can be seen.
//   award --split     cuts the task into the FEWEST awards that fit successive epochs' headroom: the first from the node's figure now, later
//             ones from `--later-headrooms a,b,..` (atomic units the operator read for those epochs: the node reports only the present epoch
//             and each award changes the next epoch's cap, so the tool will not guess). Each part is its own award (own code, own `C`, expiry
//             `--expiry-epoch + k`), written to `<out>.part<k>`; only part 1 is offered. Each pays its own item fee. The parts never sum to more
//             than `--total`, which is what the operator confirmed; what the listed headrooms cannot cover is reported as `remaining`.
//   award --sign-as C   Story 6.0: sign the award with city C's key instead of its own city's (the chain must refuse it)
//   counters  Story 6.0: every city's public counters on a node, in one process (the MVP acceptance diff reads all 28,414)
//   value     Story 6.0 (D-7): what a wallet's notes are really worth at a height (`a - owed(a, K[age])`, the wallet crate's own figures)
//   foundation-pay  Story 6.0 (DW-531): a Foundation payment SIGNED WITH THE LOCALNET 1-of-1 SIGNER, offered as kind 5 of `SubmitAgcItem`.
//             ⛔ Compiled only under the `localnet-foundation-signer` Cargo feature (the published, worthless seed): a default-features
//             `agc_pay` has the subcommand but refuses it, and carries no seed. Build with
//             `cargo build --release -p agc_node --bins --examples --features localnet-foundation-signer` (what `testnet/scripts/up.sh --build` uses for the bins).
//
//   term-decide  Story 10.6 (D-208, D-211, D-215): build a Foundation TERM DECISION from a CSV, seal it with the LocalNet 1-of-1 signer and write
//             `seal.bin` and `chunk-<i>.bin` to `--out-dir`; with `--node` it offers the SEAL (kind 6 of `SubmitAgcItem`). The CSV has one entry a
//             line (`#` comments and blank lines allowed): `rate,<city>,<annual amount>` (a roster city re-rated; a city past the roster is an
//             earlier addition's rate), `add,<city>,<zone>,<annual amount>,<key hex 128>` and `remove,<city>,<reason code>,<public reason, the rest of
//             the line>`. The tool computes the seal's `total` and judges the whole decision with the node's own `verify_complete` BEFORE it signs,
//             so a bad file fails here, by name. ⛔ Compiled with the signer only under the `localnet-foundation-signer` feature, like `foundation-pay`.
//   term       Story 10.7: READ a node's `GetAgcTerm` (the tip's term, the latest seal and how many of its chunks landed, the cities named for removal and
//             the removed ones; with `--city`, that city's standing) and print it as one JSON line, so the ten-node harness can compare every node's term state.
//   rekey-submit FILE   Story 18.19: offers the combined re-key batch in FILE (`agc_sign rekey-combine`) to `--node` as `term_rekey` of
//             `SubmitAgcItem` (relay kind 9) and prints the node's reply; a refused batch EXITS NOT ZERO (every other command here exits 0 on a refusal
//             it printed). It reads no key: the batch is already signed in two halves. Both re-key commands use `agc_sign submit`'s time limits.
//   rekey-state CITY    Story 18.19: `--node`'s `GetAgcCityKey` for CITY as one JSON line (the revision and key in force; the latest re-key, whether
//             it is pending, and the epoch of its switch). The node must list `get_agc_city_key`.
//   term-offer   Story 10.6: offers one file `term-decide` wrote (a seal or a chunk, told apart by its tag byte) to `--node`. A chunk is accepted
//             only once its seal is in a block, so offer the seal, wait for it to land, then the chunks.
// ⚠️ **Why it reads the node's data directory.** There is no wallet-facing block reader on the node (DW-69), so a wallet cannot learn
// the chain from a node over RPC yet. `build` reads `<node data>/agc_blocks/*.agcblock`, the copy the node keeps for serving peers
// (`agc_block_store.rs`), on THIS machine. It trusts none of it: every block must hash to the next block's `prev_hash`, end at the tip
// hash the caller names (which the caller read from the node's HTTP service), and rebuild a tree whose root equals the block's own
// `note_root`. A wrong file fails there, by name.
// ⚠️ A coinbase amount is `reward + fees` (payments' and, Story 9.4, Mechanism 3 items' and, Story 10.7, a term decision's per-byte fees), derived here from `phase1_math::block_reward` (the one copy of the rule); the penalty is
// assumed 0 (true while a block is no wider than the median floor). If it were not, the root check fails and says so.
// ⛔ Localnet only. `[CANDIDATE]`: the circuit is not audited (I-9). Nothing here is a wallet for money.
use std::{io::Read, path::{Path, PathBuf}, process::ExitCode};

use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use tari_core::{
    blocks::{
        agc_block::{StageAction, WireItem},
    },
    chain_storage::awards::{SignedAward, SignedCancel},
};
use tari_transaction_components::consensus::ConsensusConstants;
use wallet::{
    enc::ScanKey,
    grpc::{GrpcChainSource, GrpcTransport},
    hash::{Field, Hasher},
    keys::Keys,
    note::Note,
    plonk::prover::{Circuit, PinnedProver},
    pair_pay::BuiltPlonk,
    pair_state::Payer,
    send::build_payment,
    store::{Kdf, Store},
    submit::{self, SubmitError},
};


/// D-212 (Story 12.1): the AGC genesis hash `G` of the chain `agc_pay` signs for. Every signature it makes is bound to it, so an item built
/// here verifies on LocalNet and on no other chain.
fn chain_genesis() -> [u8; 32] {
    tari_core::blocks::genesis_block::agc_genesis_id(NET)
}

#[derive(Parser)]
#[clap(about = "The wallet side of the Story 3.3d ten-node payment test (localnet only)")]
struct Cli {
    #[clap(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    New { #[clap(long)] wallet: PathBuf },
    Build {
        #[clap(long)] wallet: PathBuf,
        /// The recipient's wallet file (only its address is read).
        #[clap(long)] to_wallet: PathBuf,
        #[clap(long)] amount: u64,
        #[clap(long, default_value_t = 7)] city: u32,
        /// A node's `<data>/agc_blocks` directory.
        #[clap(long)] kept_blocks: PathBuf,
        #[clap(long)] tip_height: u64,
        /// The tip's hash, 64 hex characters, as the node's `/get_agc_tip` reports it.
        #[clap(long)] tip_hash: String,
        #[clap(long)] out_dir: PathBuf,
        /// How many payments of the SAME note to build (the second and later are double spends of the first).
        #[clap(long, default_value_t = 2)] count: usize,
        /// Story 14.9: build TWO-input payments (793 B, or 1,593 B with a trailer). `--amount` is then ignored: the amount is the wallet's largest note plus half of it, which no single
        /// note covers, so the selection rule (D-234 section 3) must take the two-input circuit; a wallet whose notes cannot do it is an error. `--count`
        /// payments of the same pair (the second and later are double spends of the first).
        #[clap(long)] two_input: bool,
    },
    Submit { #[clap(long)] payment: PathBuf, #[clap(long)] node: String },
    Status { #[clap(long)] payment: PathBuf, #[clap(long)] node: String },
    Counter { #[clap(long)] city: u32, #[clap(long)] node: String },
    /// Scan a live node's chain for this wallet's public (coinbase, Foundation, release) notes, through the wallet's own scan path.
    Scan { #[clap(long)] wallet: PathBuf, #[clap(long)] node: String },
    Confirm {
        #[clap(long)] wallet: PathBuf,
        #[clap(long)] payment: PathBuf,
        #[clap(long)] node: String,
        #[clap(long)] depth: u64,
        /// DW-1038, kept so a caller that passes it still works: STRICT is now the default (Story 16.30), so this changes nothing.
        #[clap(long, hide = true, conflicts_with = "report_only")] require_included: bool,
        /// Story 16.30: exit 0 when the node gave an ANSWER about the payment (`included`, `not_included` or `conflict`), for the ten-node harness that reads `not_yet` and
        /// `superseded` as results. Without it ONLY `included` exits 0, and each other outcome has its own code (`agc_chain/confirm.rs`). The JSON line is the same.
        #[clap(long)] report_only: bool,
    },
    Spent { #[clap(long)] wallet: PathBuf },
    /// Story 6.0: the public counters of cities `[from, to)` on a node, in ONE process; prints only the cities whose counters are not both 0.
    Counters {
        #[clap(long)] node: String,
        #[clap(long, default_value_t = 0)] from: u32,
        #[clap(long, default_value_t = phase1_math::CITY_COUNT as u32)] to: u32,
    },
    /// Story 6.0 (D-7): the true value of a wallet's stored notes at `--height`'s epoch (`a - owed(a, K[age])`), face value beside it.
    Value { #[clap(long)] wallet: PathBuf, #[clap(long)] height: u64 },
    /// Story 6.0 (DW-531): build, sign (the LocalNet 1-of-1 signer) and with `--node` submit a Foundation payment. Needs the
    /// `localnet-foundation-signer` feature; without it this refuses and no seed is in the binary.
    FoundationPay {
        /// Must equal the account's `paid` counter (the harness reads it from `/get_agc_foundation`).
        #[clap(long)] seq: u64,
        #[clap(long)] amount: u64,
        /// The recipient's note key, 64 hex characters (a wallet's `pk`). A FRESH key for every payment.
        #[clap(long)] to_pk: String,
        /// The note's tag field, 64 hex characters.
        #[clap(long, default_value = "3333333333333333333333333333333333333333333333333333333333333333")] tag: String,
        /// The stated purpose: the WORK, never a person (D-68, I-2).
        #[clap(long)] purpose: String,
        /// The fee; default the floor for one signature.
        #[clap(long)] fee: Option<u64>,
        /// Story 12.9 (D-213): the block height at or past which the payment is refused. Story 17.19: it MUST be at most the carrying block's height
        /// plus 10,080, so the default is the `--node`'s tip + `DEFAULT_EXPIRY_AHEAD` (2 880); with no `--node` there is no default and it is required.
        #[clap(long)] expiry_height: Option<u64>,
        #[clap(long)] node: Option<String>,
    },
    /// Story 10.6: build, seal (the LocalNet 1-of-1 signer) and with `--node` offer the seal of a term decision read from `--entries`.
    TermDecide {
        /// The first epoch of the term this decision is for: the NEXT boundary, a multiple of 300.
        #[clap(long)] boundary: u32,
        #[clap(long, default_value_t = 1)] revision: u32,
        /// The decision's entries (see the header of this file for the format).
        #[clap(long)] entries: PathBuf,
        /// Where `seal.bin` and `chunk-<i>.bin` are written.
        #[clap(long)] out_dir: PathBuf,
        #[clap(long)] node: Option<String>,
        /// Story 10.7 (test tooling): build and sign even a decision this tool's own checks would refuse (a total over the ceiling, say), printing each
        /// refusal as a warning, so the NODE's refusal of it can be observed on a live network. The node judges it either way.
        #[clap(long)] unchecked: bool,
    },
    /// Story 10.7: read a node's term state (`GetAgcTerm`); with `--city`, that city's standing too. Read-only.
    Term { #[clap(long)] node: String, #[clap(long)] city: Option<u32> },
    /// Story 10.6: offer one file `term-decide` wrote (a seal or a chunk) to a node.
    TermOffer { #[clap(long)] file: PathBuf, #[clap(long)] node: String },
    /// Story 18.19: submit a combined re-key batch file (`agc_sign rekey-combine` wrote it) to a node; prints the node's reply. Reads no key.
    RekeySubmit { file: PathBuf, #[clap(long)] node: String },
    /// Story 18.19: read a city's signing-key record from a node (`GetAgcCityKey`): the revision in force, a pending re-key and its switch epoch.
    RekeyState { city: u32, #[clap(long)] node: String },
    /// Build (and with `--node`, submit) a signed award for `--city`, and write its keys and terms to `--out`.
    Award {
        #[clap(long)] city: u32,
        /// The award's total, in the smallest unit (1 AGC = 1e9; the minimum award is 1 AGC).
        #[clap(long)] total: u128,
        /// Cumulative basis points at each checkpoint: strictly increasing, ending at 10000.
        #[clap(long, default_value = "2500,5000,7500,10000")] schedule: String,
        /// The last epoch the award can be synced or released in (at most 6 epochs after the registration epoch).
        #[clap(long)] expiry_epoch: u32,
        /// The award's 32-byte label, 64 hex characters; random if omitted.
        #[clap(long)] code: Option<String>,
        #[clap(long)] out: PathBuf,
        #[clap(long)] node: Option<String>,
        /// Story 6.0: sign with THIS city's key instead of `--city`'s own (a negative test: the chain must refuse it).
        #[clap(long)] sign_as: Option<u32>,
        /// Story 11.3: skip the local headroom check (the node's own refusal is still the rule); for seeing that refusal.
        #[clap(long)] no_preflight: bool,
        /// Story 11.3: split `--total` into the fewest awards that fit successive epochs' headroom (needs `--node`).
        #[clap(long)] split: bool,
        /// Story 11.3 (with `--split`): the headroom, in atomic units, of the epochs AFTER this one, comma separated.
        #[clap(long)] later_headrooms: Option<String>,
    },
    /// The first sync of an award file: bind `--payee-pk` (a wallet's `pk`, 64 hex) with `k1`'s signature.
    Sync { #[clap(long)] award: PathBuf, #[clap(long)] payee_pk: String, #[clap(long)] node: Option<String> },
    /// Release number `--n` (1-based) of an award file.
    Release { #[clap(long)] award: PathBuf, #[clap(long)] n: usize, #[clap(long)] node: Option<String> },
    /// Cancel an award file, signed by its city's key.
    Cancel { #[clap(long)] award: PathBuf, #[clap(long)] node: Option<String> },
}

// Story 4.8 (T3): the chain reader (`hex`, `open`, `keys_of`, `Tree`, `Mirror`, `read_chain`, `spendable_notes`) moved to the module `agc_load` shares.
#[path = "agc_chain/mod.rs"]
mod agc_chain;
use agc_chain::{hex, keys_of, open, read_chain, spendable_notes, NET, PASS};

// ---- Story 9.3: Mechanism 3 items (localnet only: the city key's secret is published) ------------------------------------------------

/// ⭐ Story 23.3 (D-844): a LocalNet city's key is HYBRID (`ed25519 ‖ SLH-DSA-SHA2-128s`); both halves' secrets are published and derived by the node's one copy of
/// the rule (`city_keys::localnet_city_secret`, pinned against `Resources/build_localnet_city_keys.py`), so a seed that drifted from it signs nothing.
fn localnet_city_signer(city: u32) -> tari_core::chain_storage::city_keys::HybridSecret {
    tari_core::chain_storage::city_keys::localnet_city_secret(city)
}

// The node's own public-key derivation (one copy).
use tari_core::chain_storage::city_keys::ed25519_public_of;

fn sign(seed: &ed25519_dalek::SigningKey, msg: &[u8]) -> [u8; 64] {
    use ed25519_dalek::Signer;
    seed.sign(msg).to_bytes()
}

/// 31 random bytes in the low end of a field element (so it is below the modulus, whatever the bytes).
fn random_field() -> Result<Field, String> {
    let mut f = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut u| u.read_exact(&mut f[1..])).map_err(|e| format!("no randomness: {e}"))?;
    Ok(f)
}

/// An award as `award` writes it: its terms and its whole hash chain. ⛔ It holds `k1..k(n+1)`, the award's secrets: a localnet file.
struct AwardFile {
    terms: phase1_math::AwardTerms,
    /// `keys[i]` is `k(i+1)`; `keys.len() == schedule.len() + 1`.
    keys: Vec<Field>,
}

impl AwardFile {
    fn write(&self, path: &Path, award_wire: &[u8]) -> Result<(), String> {
        let t = &self.terms;
        let v = json!({
            "code": hex(&t.code), "city": t.city, "total": t.total.to_string(), "schedule": t.schedule, "expiry_epoch": t.expiry_epoch,
            "commitment": hex(&t.commitment), "keys": self.keys.iter().map(|k| hex(k)).collect::<Vec<_>>(), "award_wire": hex(award_wire),
        });
        // create_new: never overwrite a file that may hold a live award's secrets; mode 0600: only its owner reads them.
        let bytes = serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?;
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.write(true).create_new(true).open(path).and_then(|mut f| std::io::Write::write_all(&mut f, &bytes)).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn read(path: &Path) -> Result<AwardFile, String> {
        let v: Value = serde_json::from_slice(&std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?).map_err(|e| e.to_string())?;
        let s = |k: &str| v[k].as_str().ok_or_else(|| format!("{}: no {k}", path.display()));
        let schedule: Vec<u16> = v["schedule"].as_array().ok_or("no schedule")?.iter().map(|x| x.as_u64().and_then(|n| u16::try_from(n).ok()).ok_or("bad schedule entry")).collect::<Result<_, _>>()?;
        let keys: Vec<Field> = v["keys"].as_array().ok_or("no keys")?.iter().map(|k| unhex::<32>("key", k.as_str().unwrap_or(""))).collect::<Result<_, _>>()?;
        if keys.len() != schedule.len() + 1 {
            return Err(format!("{}: {} keys for {} checkpoints (need one more key than checkpoints)", path.display(), keys.len(), schedule.len()));
        }
        Ok(AwardFile {
            terms: phase1_math::AwardTerms {
                code: unhex("code", s("code")?)?,
                city: u32::try_from(v["city"].as_u64().ok_or("no city")?).ok().filter(|c| (*c as usize) < phase1_math::CITY_COUNT).ok_or("city is off the roster")?,
                total: s("total")?.parse().map_err(|_| "total")?,
                schedule,
                commitment: unhex("commitment", s("commitment")?)?,
                expiry_epoch: u32::try_from(v["expiry_epoch"].as_u64().ok_or("no expiry_epoch")?).map_err(|_| "expiry_epoch")?,
            },
            keys,
        })
    }
}

/// Builds a signed award: draws `k(n+1)`, walks the link down to `k1`, takes `K1 = public(k1)`, derives `C` (the one copy of the rule:
/// `phase1_math::award_commitment`, over the wallet's Poseidon2; Story 17.12: it names the city, and every link names the expiry, the city and this chain's genesis) and signs the digest with the city's published key.
#[cfg_attr(not(test), allow(dead_code))]
fn build_award(h: &mut Hasher, city: u32, total: u128, schedule: Vec<u16>, expiry_epoch: u32, code: [u8; 32]) -> Result<(AwardFile, SignedAward), String> {
    build_award_signed_by(h, city, city, total, schedule, expiry_epoch, code)
}

/// [`build_award`], signed with `signer_city`'s key (Story 6.0: `signer_city != city` is the negative test, an award the chain must refuse).
fn build_award_signed_by(h: &mut Hasher, city: u32, signer_city: u32, total: u128, schedule: Vec<u16>, expiry_epoch: u32, code: [u8; 32]) -> Result<(AwardFile, SignedAward), String> {
    if schedule.is_empty() || schedule.len() > phase1_math::MAX_CHECKPOINTS {
        return Err(format!("a schedule has 1 to {} checkpoints", phase1_math::MAX_CHECKPOINTS));
    }
    if code >= phase1_math::HASH_FIELD_MODULUS_BE {
        return Err("--code is not a field element (at or above the BN254 modulus): the chain hash would refuse it".into());
    }
    let n = schedule.len();
    let mut keys = vec![[0u8; 32]; n + 1];
    keys[n] = random_field()?;
    for i in (0..n).rev() {
        keys[i] = phase1_math::progress_link(|inp| h.sponge(inp), &code, expiry_epoch, city, &chain_genesis(), &keys[i + 1]).map_err(|e| e.to_string())?;
    }
    let k1_public = ed25519_public_of(&keys[0]);
    let commitment = phase1_math::award_commitment(|inp| h.sponge(inp), &code, &k1_public, expiry_epoch, city).map_err(|e| e.to_string())?;
    let terms = phase1_math::AwardTerms { code, city, total, schedule, commitment, expiry_epoch };
    terms.validate_shape().map_err(|e| format!("the award is not well formed: {e}"))?;
    let signed = SignedAward::sign(terms.clone(), &chain_genesis(), &localnet_city_signer(signer_city));
    Ok((AwardFile { terms, keys }, signed))
}

/// The first sync: `K1`, the payee and `k1`'s signature over `sync_message(G, C, payee)`.
fn build_sync(f: &AwardFile, payee: Field) -> StageAction {
    let c = f.terms.commitment;
    StageAction::Sync {
        c,
        k1_public: ed25519_public_of(&f.keys[0]),
        payee,
        signature: sign(&ed25519_dalek::SigningKey::from_bytes(&f.keys[0]), &phase1_math::sync_message(&chain_genesis(), &c, &payee)),
    }
}

/// Release number `n` (1-based): checkpoint `schedule[n-1]`, presenting `k(n+1)`.
fn build_release(f: &AwardFile, n: usize) -> Result<StageAction, String> {
    if n == 0 || n > f.terms.schedule.len() {
        return Err(format!("--n is 1 to {} (the award has {} checkpoints)", f.terms.schedule.len(), f.terms.schedule.len()));
    }
    Ok(StageAction::Release { c: f.terms.commitment, k_i: f.keys[n], bps: f.terms.schedule[n - 1] })
}

fn build_cancel(f: &AwardFile) -> SignedCancel {
    let terms = phase1_math::CancelTerms { code: f.terms.code, city: f.terms.city, commitment: f.terms.commitment };
    SignedCancel::sign(terms, &chain_genesis(), &localnet_city_signer(f.terms.city))
}

fn wire_of<T: WireItem>(item: &T) -> Vec<u8> {
    let mut out = Vec::with_capacity(item.wire_len());
    item.write_wire(&mut out);
    out
}

/// The `SubmitAgcItem` slot an item kind goes in.
fn item_of(kind: &str, wire: Vec<u8>) -> Result<minotari_app_grpc::tari_rpc::submit_agc_item_request::Item, String> {
    use minotari_app_grpc::tari_rpc::submit_agc_item_request::Item;
    match kind {
        "award" => Ok(Item::Award(wire)),
        "stage_action" => Ok(Item::StageAction(wire)),
        "cancel" => Ok(Item::Cancel(wire)),
        "foundation_payment" => Ok(Item::FoundationPayment(wire)),
        "term_seal" => Ok(Item::TermSeal(wire)),
        "term_chunk" => Ok(Item::TermChunk(wire)),
        "term_rekey" => Ok(Item::TermRekey(wire)),
        other => Err(format!("no such item kind: {other}")),
    }
}

/// Offers one item to `node` through `SubmitAgcItem`; the node's verdict comes back verbatim. Without a node, builds only.
fn offer(kind: &str, wire: Vec<u8>, node: Option<&str>) -> Result<Value, String> {
    use minotari_app_grpc::tari_rpc::{base_node_client::BaseNodeClient, SubmitAgcItemRequest};
    let item = item_of(kind, wire.clone())?;
    let Some(node) = node else {
        return Ok(json!({"kind": kind, "wire_bytes": wire.len(), "wire": hex(&wire), "result": "built"}));
    };
    let uri = if node.contains("://") { node.to_string() } else { format!("http://{node}") };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let verdict = rt.block_on(async {
        let mut client = BaseNodeClient::connect(uri.clone()).await.map_err(|e| format!("cannot reach {uri}: {e}"))?;
        Ok::<_, String>(client.submit_agc_item(SubmitAgcItemRequest { item: Some(item) }).await)
    })?;
    Ok(match verdict {
        Ok(_) => json!({"kind": kind, "wire_bytes": wire.len(), "wire": hex(&wire), "result": "accepted"}),
        Err(status) => json!({"kind": kind, "wire_bytes": wire.len(), "result": "rejected", "code": format!("{:?}", status.code()), "reason": status.message()}),
    })
}

/// Story 6.0 (DW-531): a Foundation payment signed with the LocalNet 1-of-1 signer. ⛔ The seed lives in `tari_core`'s
/// `localnet_signer` module, compiled only under the `localnet-foundation-signer` feature; without it this is a refusal and the binary
/// carries no seed (`check_no_localnet_seed.sh` greps the release `agc_node`; this example is test tooling and is never shipped).
#[cfg(feature = "localnet-foundation-signer")]
const DEFAULT_EXPIRY_AHEAD: u64 = 2_880; // two days of 60 s blocks, as docs/authority-keys.md advises
#[cfg(feature = "localnet-foundation-signer")]
const _: () = assert!(DEFAULT_EXPIRY_AHEAD <= phase1_math::FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS); // a default the chain would refuse does not compile

#[cfg(feature = "localnet-foundation-signer")]
fn foundation_pay(seq: u64, amount: u64, to_pk: &str, tag: &str, purpose: &str, fee: Option<u64>, expiry_height: Option<u64>, node: Option<&str>) -> Result<Value, String> {
    use tari_core::chain_storage::foundation::{localnet_signer, FoundationPayment};
    // Story 17.19 (DW-566): the chain refuses an expiry more than 10,080 blocks past the carrying block, so no absolute default can be right: read the tip.
    let expiry_height = match (expiry_height, node) {
        (Some(h), _) => h,
        (None, Some(n)) => term_read(n, None)?["tip_height"].as_u64().ok_or("the node reported no tip height")?.saturating_add(DEFAULT_EXPIRY_AHEAD),
        (None, None) => return Err("--expiry-height is required without --node (a payment's expiry is at most the carrying height + 10,080)".into()),
    };
    let mut p = FoundationPayment {
        seq,
        amount,
        pk: unhex::<32>("--to-pk", to_pk)?,
        tag_field: unhex::<32>("--tag", tag)?,
        purpose: purpose.as_bytes().to_vec(),
        fee: 0,
        expiry_height,
        // One (placeholder) signature, so `wire_size` and the fee floor count it; `sign_payment` replaces it.
        signatures: vec![(0, [0u8; phase1_math::HYBRID_SIGNATURE_BYTES])],
    };
    p.fee = match fee {
        Some(f) => f,
        None => u64::try_from(p.fee_floor()).map_err(|_| "the fee floor over u64".to_string())?,
    };
    localnet_signer::sign_payment(&mut p);
    let wire = wire_of(&p);
    let mut v = offer("foundation_payment", wire, node)?;
    v["seq"] = json!(seq);
    v["amount"] = json!(amount);
    v["fee"] = json!(p.fee);
    v["purpose"] = json!(purpose);
    Ok(v)
}

#[cfg(not(feature = "localnet-foundation-signer"))]
fn foundation_pay(_: u64, _: u64, _: &str, _: &str, _: &str, _: Option<u64>, _: Option<u64>, _: Option<&str>) -> Result<Value, String> {
    Err("foundation-pay needs an agc_pay built with `--features localnet-foundation-signer`: this build carries no Foundation signer, by design".into())
}


// ---- Story 10.6 (D-208, D-211, D-215): a Foundation term decision, built from a CSV and sealed on LocalNet ---------------------------------

// The CSV parser and the decision builder (`parse_decision`, `build_decision_with`, `unverified_note`, `unhex`) MOVED to `agc_node::authority_sign` (Story 16.7), so
// `agc_sign term-seal` and this example build a decision with the ONE builder. `build_decision` stays here for the tests, as it was.
use agc_node::authority_sign::unhex;
#[cfg(any(test, feature = "localnet-foundation-signer"))]
use agc_node::authority_sign::parse_decision;
#[cfg(feature = "localnet-foundation-signer")]
use agc_node::authority_sign::build_decision_as;
#[cfg(test)]
use agc_node::authority_sign::build_decision_with;
#[cfg(test)]
use agc_node::authority_sign::{unverified_note, DecisionFile};

/// [`build_decision_with`] with the local judgments on: the form the tests use.
#[cfg(test)]
fn build_decision(
    boundary: u32,
    revision: u32,
    file: &DecisionFile,
) -> Result<(tari_core::chain_storage::foundation::term::TermDecisionSeal, Vec<tari_core::chain_storage::foundation::term::TermDecisionChunk>), String> {
    build_decision_with(boundary, revision, file, false)
}

/// `term-decide`: build, seal with the LocalNet signer, write the files, and with `--node` offer the seal.
#[cfg(feature = "localnet-foundation-signer")]
fn term_decide(boundary: u32, revision: u32, entries: &Path, out_dir: &Path, node: Option<&str>, unchecked: bool) -> Result<Value, String> {
    use tari_core::chain_storage::foundation::{localnet_signer, term::TermItem};
    let text = std::fs::read_to_string(entries).map_err(|e| format!("{}: {e}", entries.display()))?;
    let (mut seal, chunks) = build_decision_as("agc_pay", boundary, revision, &parse_decision(&text)?, unchecked)?;
    localnet_signer::sign_seal(&mut seal);
    // Again with the signature on it (Story 23.4): a seal that fits unsigned may not fit signed.
    if !unchecked {
        seal.check_form().map_err(|e| format!("the signed seal would be refused: {e}"))?;
    }
    std::fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    let seal_wire = TermItem::Seal(seal.clone()).to_wire();
    std::fs::write(out_dir.join("seal.bin"), &seal_wire).map_err(|e| e.to_string())?;
    for c in &chunks {
        std::fs::write(out_dir.join(format!("chunk-{}.bin", c.index)), TermItem::Chunk(c.clone()).to_wire()).map_err(|e| e.to_string())?;
    }
    let mut v = offer("term_seal", seal_wire, node)?;
    v["boundary"] = json!(boundary);
    v["revision"] = json!(revision);
    v["chunks"] = json!(chunks.len());
    v["total"] = json!(seal.total.to_string());
    v["removals"] = json!(seal.removals.len());
    v["next"] = json!("offer each chunk-<i>.bin with `term-offer` once the seal is in a block");
    Ok(v)
}

#[cfg(not(feature = "localnet-foundation-signer"))]
fn term_decide(_: u32, _: u32, _: &Path, _: &Path, _: Option<&str>, _: bool) -> Result<Value, String> {
    Err("term-decide needs an agc_pay built with `--features localnet-foundation-signer`: this build carries no Foundation signer, by design".into())
}

/// `term`: the node's `GetAgcTerm`, verbatim, as one JSON line (Story 10.7). Read-only; it computes nothing (NFR4).
fn term_read(node: &str, city: Option<u32>) -> Result<Value, String> {
    use minotari_app_grpc::tari_rpc::{base_node_client::BaseNodeClient, AgcTermRequest};
    let uri = if node.contains("://") { node.to_string() } else { format!("http://{node}") };
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let r = rt.block_on(async {
        let mut client = BaseNodeClient::connect(uri.clone()).await.map_err(|e| format!("cannot reach {uri}: {e}"))?;
        client
            .get_agc_term(AgcTermRequest { with_city: city.is_some(), city: city.unwrap_or(0) })
            .await
            .map_err(|s| format!("GetAgcTerm: {:?}: {}", s.code(), s.message()))
    })?;
    let r = r.into_inner();
    let seal = r.seal.as_ref().map(|s| {
        json!({"revision": s.revision, "chunk_count": s.chunk_count, "chunks_received": s.chunks_received, "complete": s.complete,
               "merkle_root": hex(&s.merkle_root), "total": s.total, "seal_height": s.seal_height})
    });
    let named: Vec<Value> = r.named_for_removal.iter()
        .map(|n| json!({"city": n.city, "reason_code": n.reason_code, "reason": String::from_utf8_lossy(&n.reason_text)}))
        .collect();
    let removed: Vec<Value> = r.removed.iter().map(|c| json!([c.city, c.removed_epoch])).collect();
    let city_row = r.city.as_ref().map(|c| {
        json!({"city": c.city, "annual_rate": c.annual_rate, "source": c.source, "removed": c.removed, "removed_epoch": c.removed_epoch,
               "named_for_removal": c.named_for_removal})
    });
    Ok(json!({"tip_height": r.tip_height, "tip_epoch": r.tip_epoch, "term": r.term, "next_boundary": r.next_boundary,
              "epochs_to_boundary": r.epochs_to_boundary, "has_seal": r.has_seal, "seal": seal, "named_for_removal": named,
              "removed": removed, "city": city_row}))
}

/// `term-offer`: one file `term-decide` wrote, told apart by its tag byte (0 seal, 1 chunk), through `SubmitAgcItem`.
fn term_offer(file: &Path, node: &str) -> Result<Value, String> {
    use tari_core::chain_storage::foundation::term::TermItem;
    let wire = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut rest = wire.as_slice();
    let kind = match TermItem::read_wire(&mut rest) {
        Ok(TermItem::Seal(_)) if rest.is_empty() => "term_seal",
        Ok(TermItem::Chunk(_)) if rest.is_empty() => "term_chunk",
        _ => return Err(format!("{} is not exactly one term seal or chunk", file.display())),
    };
    offer(kind, wire, Some(node))
}

// ---- Story 18.19: a city re-key batch, submitted and read back. Neither reads a key. ---------------------------------------------------

/// The wire bytes of a batch file `agc_sign` wrote (one line of hex): exactly one re-key batch.
fn rekey_wire(file: &Path) -> Result<Vec<u8>, String> {
    use tari_core::chain_storage::foundation::term::TermItem;
    let wire = agc_node::authority_sign::hex_or_file(&format!("@{}", file.display()))?;
    let mut rest = wire.as_slice();
    match TermItem::read_wire(&mut rest) {
        Ok(TermItem::Rekey(_)) if rest.is_empty() => Ok(wire),
        _ => Err(format!("{} is not exactly one re-key batch", file.display())),
    }
}

/// A client for the two re-key commands, under the limits `agc_sign submit` uses: a node that accepts the connection and never answers must not hang an
/// operator's script.
async fn rekey_client(
    node: &str,
    connect: std::time::Duration,
    request: std::time::Duration,
) -> Result<minotari_app_grpc::tari_rpc::base_node_client::BaseNodeClient<tonic::transport::Channel>, String> {
    let uri = if node.contains("://") { node.to_string() } else { format!("http://{node}") };
    let endpoint = tonic::transport::Endpoint::from_shared(uri.clone())
        .map_err(|e| format!("{uri} is not an address: {e}"))?
        .connect_timeout(connect)
        .timeout(request);
    let channel = endpoint.connect().await.map_err(|e| format!("cannot reach {uri}: {e}"))?;
    Ok(minotari_app_grpc::tari_rpc::base_node_client::BaseNodeClient::new(channel))
}

/// `rekey-submit`: the batch through `SubmitAgcItem` (`term_rekey`). The output is the node's reply and nothing else; a refusal is printed and the exit is
/// NOT zero (`exit_status`).
fn rekey_submit(file: &Path, node: &str) -> Result<Value, String> {
    use agc_node::authority_sign::{SUBMIT_CONNECT_TIMEOUT, SUBMIT_REQUEST_TIMEOUT};
    rekey_submit_within(file, node, SUBMIT_CONNECT_TIMEOUT, SUBMIT_REQUEST_TIMEOUT)
}

fn rekey_submit_within(file: &Path, node: &str, connect: std::time::Duration, request: std::time::Duration) -> Result<Value, String> {
    use minotari_app_grpc::tari_rpc::SubmitAgcItemRequest;
    let item = item_of("term_rekey", rekey_wire(file)?)?;
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let verdict = rt.block_on(async {
        let mut client = rekey_client(node, connect, request).await?;
        Ok::<_, String>(client.submit_agc_item(SubmitAgcItemRequest { item: Some(item) }).await)
    })?;
    match verdict {
        Ok(_) => Ok(json!({"result": "accepted"})),
        // The request limit ran out or the connection broke: that is no verdict of the node's, and the batch may have arrived.
        Err(status) if agc_node::authority_sign::is_no_verdict(status.code()) => Err(format!(
            "no verdict ({:?}: {}): the node may or may not have taken the batch; read `rekey-state` before submitting again",
            status.code(),
            status.message()
        )),
        Err(status) => Ok(json!({"result": "rejected", "code": format!("{:?}", status.code()), "reason": status.message()})),
    }
}

/// `rekey-state`: the node's `GetAgcCityKey`, verbatim, as one JSON line. Read-only; it computes nothing.
fn rekey_state(city: u32, node: &str) -> Result<Value, String> {
    use agc_node::authority_sign::{SUBMIT_CONNECT_TIMEOUT, SUBMIT_REQUEST_TIMEOUT};
    rekey_state_within(city, node, SUBMIT_CONNECT_TIMEOUT, SUBMIT_REQUEST_TIMEOUT)
}

fn rekey_state_within(city: u32, node: &str, connect: std::time::Duration, request: std::time::Duration) -> Result<Value, String> {
    use minotari_app_grpc::tari_rpc::AgcCityKeyRequest;
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let r = rt.block_on(async {
        let mut client = rekey_client(node, connect, request).await?;
        client.get_agc_city_key(AgcCityKeyRequest { city }).await.map_err(|s| format!("GetAgcCityKey: {:?}: {}", s.code(), s.message()))
    })?;
    Ok(rekey_state_json(&r.into_inner()))
}

/// The exit status of a command that printed `reply`. `strict` (`rekey-submit`): only an accepted batch is 0, so a 24-hour script cannot read a refused
/// re-key as submitted. Every other command exits 0 once it has printed the node's answer (the harnesses read a refusal there as a result).
fn exit_status(strict: bool, reply: &Value) -> u8 {
    u8::from(strict && reply["result"] != "accepted")
}

fn rekey_state_json(r: &minotari_app_grpc::tari_rpc::AgcCityKeyResponse) -> Value {
    let rekey = r.has_rekey.then(|| {
        json!({"revision": r.rekey_revision, "new_key": hex(&r.rekey_new_key), "seal_height": r.rekey_seal_height,
               "switch_epoch": r.rekey_switch_epoch, "pending": r.rekey_pending})
    });
    json!({"city": r.city, "tip_height": r.tip_height, "tip_epoch": r.tip_epoch, "revision_in_force": r.revision_in_force,
           "key_in_force": hex(&r.key_in_force), "rekey": rekey})
}

// ---- Story 11.3 (D-209): what the plain cap allows, said before the node has to refuse ---------------------------------------------

/// The item fee an award of this wire size pays (D-128: `FEE_PRICE_PER_BYTE x wire size`). It counts against the cap too, in the same
/// cumulative counter as the award's total (`phase1_math::charge_fee`), so the headroom must hold `total + fee`.
fn award_fee(wire_len: usize) -> u128 {
    wire_len as u128 * phase1_math::FEE_PRICE_PER_BYTE
}

/// Atomic units as AGC text: nine decimals, trailing zeros trimmed down to two.
fn agc(atoms: u128) -> String {
    let frac = format!("{:09}", atoms % phase1_math::COIN);
    let frac = frac.trim_end_matches('0');
    format!("{}.{:0<2}", atoms / phase1_math::COIN, frac)
}

/// The preflight line. Every figure is the NODE's (`epoch_cap`, `claimed_in_epoch`); only the difference is taken here.
fn preflight_line(cap: &wallet::grpc::CityCap) -> String {
    match cap.cap_epoch {
        Some(e) => format!(
            "this epoch's cap {} AGC (epoch {e}), already claimed {}, headroom {}",
            agc(cap.epoch_cap),
            agc(cap.claimed_in_epoch),
            agc(cap.headroom())
        ),
        None => "no epoch is open on this node yet (no block after genesis): the cap is not set, headroom 0".to_string(),
    }
}

/// The local courtesy refusal: `total + fee` over the node's headroom. `Ok` is not a promise the node accepts (it may judge other things).
fn check_headroom(total: u128, fee: u128, cap: &wallet::grpc::CityCap) -> Result<(), String> {
    let (need, room) = (total.saturating_add(fee), cap.headroom());
    if need <= room {
        return Ok(());
    }
    let largest = room.saturating_sub(fee);
    Err(format!(
        "an award of {} AGC plus its fee {} AGC is {} AGC, over this epoch's headroom of {} AGC ({}); the node would refuse it. The largest award that fits now is {} AGC. \
         Split the task across epochs with --split (each part pays its own fee), or pass --no-preflight to let the node judge",
        agc(total),
        agc(fee),
        agc(need),
        agc(room),
        preflight_line(cap),
        agc(largest)
    ))
}

/// The fewest awards that fit successive epochs' headroom: epoch `k` takes `min(left, headroom_k - fee)`. Returns the part totals and what
/// the listed epochs could not cover. ⛔ Never returns parts summing to more than `total`. A part is at least `MIN_AWARD_TOTAL`, so a
/// remainder that would fall under it is left on the part before it.
fn plan_split(total: u128, fee: u128, headrooms: &[u128]) -> Result<(Vec<u128>, u128), String> {
    let min = phase1_math::MIN_AWARD_TOTAL;
    if total < min {
        return Err(format!("--total {} AGC is under the minimum award of {} AGC", agc(total), agc(min)));
    }
    let (mut parts, mut left) = (Vec::new(), total);
    for (k, h) in headrooms.iter().enumerate() {
        if left == 0 {
            break;
        }
        let room = h.saturating_sub(fee);
        if room < min {
            return Err(format!("epoch +{k}: headroom {} AGC less the fee {} AGC leaves {} AGC, under the minimum award of {} AGC", agc(*h), agc(fee), agc(room), agc(min)));
        }
        let mut take = left.min(room);
        if left > take && left - take < min {
            // Leave exactly the minimum for the next part rather than a dust remainder nobody can award.
            take = left - min;
            if take < min {
                return Err(format!("{} AGC cannot be cut into two awards of at least {} AGC that fit headroom {} AGC", agc(left), agc(min), agc(room)));
            }
        }
        parts.push(take);
        left -= take;
    }
    Ok((parts, left))
}

/// The node's cap figures for `city`, or `None` (with a note on stderr) from a node that predates them.
fn read_cap(node: &str, city: u32) -> Result<Option<wallet::grpc::CityCap>, String> {
    let c = GrpcTransport::new(node).map_err(|e| format!("{e:?}"))?.city_counter(city).map_err(|e| format!("city {city}: {e:?}"))?;
    if c.cap.is_none() {
        eprintln!("agc_pay: {node} reports no cap figures (it predates Story 11.3): no preflight");
    }
    Ok(c.cap)
}

#[allow(clippy::too_many_arguments)]
fn award_split(
    h: &mut Hasher, city: u32, signer: u32, total: u128, schedule: Vec<u16>, expiry_epoch: u32, out: &Path, node: Option<&str>,
    cap: Option<wallet::grpc::CityCap>, later: &str,
) -> Result<Value, String> {
    let cap = cap.ok_or("--split needs --node (and no --no-preflight): it cuts the task by the headroom the NODE reports")?;
    let later: Vec<u128> = later
        .split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(|x| x.parse::<u128>().map_err(|_| format!("--later-headrooms: {x:?} is not an amount in atomic units")))
        .collect::<Result<_, _>>()?;
    // The fee does not depend on the total: one probe award gives the wire size every part has.
    let (_, probe) = build_award_signed_by(h, city, signer, phase1_math::MIN_AWARD_TOTAL, schedule.clone(), expiry_epoch, random_field()?)?;
    let fee = award_fee(wire_of(&probe).len());
    let headrooms: Vec<u128> = std::iter::once(cap.headroom()).chain(later).collect();
    let (parts, remaining) = plan_split(total, fee, &headrooms)?;
    // A hard check, before anything is built or offered: the parts never sum to more than the confirmed total.
    let sum: u128 = parts.iter().sum();
    if sum.checked_add(remaining) != Some(total) {
        return Err(format!("split arithmetic: {sum} + {remaining} != {total}"));
    }
    eprintln!("agc_pay: {}; fee per award {} AGC; {} award(s), {} AGC remaining", preflight_line(&cap), agc(fee), parts.len(), agc(remaining));
    // Build and write every part BEFORE offering any: a failure on part k must not leave part 1 already submitted.
    let mut built = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let expiry = expiry_epoch.checked_add(i as u32).ok_or("--expiry-epoch plus the part's epoch offset overflows")?;
        let (file, signed) = build_award_signed_by(h, city, signer, *part, schedule.clone(), expiry, random_field()?)?;
        let wire = wire_of(&signed);
        let path = PathBuf::from(format!("{}.part{}", out.display(), i + 1));
        file.write(&path, &wire)?;
        built.push((wire, path, expiry, hex(&file.terms.commitment)));
    }
    let mut rows = Vec::new();
    for (i, (wire, path, expiry, commitment)) in built.into_iter().enumerate() {
        // Only the part that fits THIS epoch is offered; a later part waits for its epoch and a fresh preflight.
        let mut v = offer("award", wire, if i == 0 { node } else { None })?;
        v["part"] = json!(i + 1);
        v["epoch_offset"] = json!(i);
        v["total"] = json!(parts[i].to_string());
        v["fee"] = json!(fee.to_string());
        v["expiry_epoch"] = json!(expiry);
        v["commitment"] = json!(commitment);
        v["file"] = json!(path);
        rows.push(v);
    }
    Ok(json!({"split": rows, "planned": sum.to_string(), "remaining": remaining.to_string(), "total": total.to_string(), "fee_each": fee.to_string()}))
}

fn run(cmd: Cmd) -> Result<Value, String> {
    match cmd {
        Cmd::Award { city, total, schedule, expiry_epoch, code, out, node, sign_as, no_preflight, split, later_headrooms } => {
            let mut h = Hasher::new().map_err(|e| e.to_string())?;
            let schedule: Vec<u16> = schedule.split(',').map(|s| s.trim().parse::<u16>().map_err(|_| format!("--schedule: {s:?} is not basis points"))).collect::<Result<_, _>>()?;
            // Story 11.3: the node's own cap figures, read before anything is built or written.
            let cap = match (&node, no_preflight) {
                (Some(n), false) => read_cap(n, city)?,
                _ => None,
            };
            if !split && later_headrooms.is_some() {
                return Err("--later-headrooms needs --split".into());
            }
            if split {
                if code.is_some() {
                    return Err("--split gives every part its own code: do not pass --code".into());
                }
                return award_split(&mut h, city, sign_as.unwrap_or(city), total, schedule, expiry_epoch, &out, node.as_deref(), cap, later_headrooms.as_deref().unwrap_or(""));
            }
            let code = match code {
                Some(c) => unhex::<32>("--code", &c)?,
                None => random_field()?,
            };
            let (file, signed) = build_award_signed_by(&mut h, city, sign_as.unwrap_or(city), total, schedule, expiry_epoch, code)?;
            let wire = wire_of(&signed);
            let preflight = match &cap {
                Some(cap) => {
                    eprintln!("agc_pay: {}", preflight_line(cap));
                    check_headroom(total, award_fee(wire.len()), cap)?;
                    Some(preflight_line(cap))
                },
                None => None,
            };
            file.write(&out, &wire)?;
            let mut v = offer("award", wire, node.as_deref())?;
            v["commitment"] = json!(hex(&file.terms.commitment));
            v["file"] = json!(out);
            if let Some(p) = preflight {
                v["preflight"] = json!(p);
            }
            Ok(v)
        },
        Cmd::Sync { award, payee_pk, node } => {
            let f = AwardFile::read(&award)?;
            offer("stage_action", wire_of(&build_sync(&f, unhex("--payee-pk", &payee_pk)?)), node.as_deref())
        },
        Cmd::Release { award, n, node } => {
            let f = AwardFile::read(&award)?;
            offer("stage_action", wire_of(&build_release(&f, n)?), node.as_deref())
        },
        Cmd::Cancel { award, node } => {
            let f = AwardFile::read(&award)?;
            offer("cancel", wire_of(&build_cancel(&f)), node.as_deref())
        },
        Cmd::New { wallet } => {
            let mut h = Hasher::new().map_err(|e| e.to_string())?;
            let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).map_err(|e| e.to_string())?;
            if let Some(dir) = wallet.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            Store::create(&wallet, PASS, Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).map_err(|e| e.to_string())?;
            Ok(json!({"wallet": wallet, "pk": hex(&keys.address().pk), "address": keys.pair_address().to_text(agc_constants::Network::LocalNet), "network": "LocalNet"}))
        },
        Cmd::Build { wallet, to_wallet, amount, city, kept_blocks, tip_height, tip_hash, out_dir, count, two_input } => {
            let epoch_len = ConsensusConstants::agc_blocks_per_epoch(NET);
            let maturity = ConsensusConstants::agc_coinbase_maturity(NET);
            let mut h = Hasher::new().map_err(|e| e.to_string())?;
            let mut store = open(&wallet)?;
            let keys = keys_of(&store, &mut h)?;
            // Story 24.7a: the recipient's address in the pair-key format holds its ML-KEM key, which the store does not keep: it is derived again from the seed.
            let recipient = keys_of(&open(&to_wallet)?, &mut h)?.pair_address().clone();
            let chain = read_chain(&mut h, &kept_blocks, tip_height, &tip_hash, epoch_len, maturity)?;
            // The wallet's spendable notes: its own matured coinbases and (Story 9.4) the release notes minted to it.
            let notes = spendable_notes(&mut h, &chain, keys.address().pk, tip_height, epoch_len, maturity)?;
            if notes.is_empty() {
                return Err(format!("the wallet holds no matured coinbase and no release note at height {tip_height} (maturity {maturity}): mine to it, or release an award to it, first"));
            }
            let epoch = u32::try_from((tip_height + 1) / epoch_len).map_err(|_| "epoch")?;
            let amount = if two_input {
                let largest = notes.iter().map(|n| n.amount).max().ok_or("no notes")?;
                largest + largest / 2
            } else {
                amount
            };
            let plan = submit::plan_spend(Some(city), None, recipient, amount, epoch).map_err(|e| e.to_string())?;
            let mut lookups = Vec::new();
            for n in &notes {
                lookups.push(n.leaf_index.map(|i| chain.tree.membership(i)).transpose()?);
            }
            let look = |n: &Note| notes.iter().position(|x| x.commitment == n.commitment).and_then(|i| lookups[i].clone());
            let prover = PinnedProver::pinned().map_err(|e| format!("the pinned PLONK prover: {e}"))?;
            std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            for i in 0..count {
                if two_input {
                    let prover2 = PinnedProver::pinned().map_err(|e| format!("the pinned PLONK prover: {e}"))?.for_circuit(Circuit::Two);
                    let built = wallet::send::build_payment_excluding(&mut h, &keys, &mut Payer::new(), &notes, &[], &look, &plan.request, &prover, &prover2)
                        .map_err(|e| format!("payment {i}: {e}"))?;
                    let p = match built {
                        BuiltPlonk::Two(p) => p,
                        BuiltPlonk::One(_) => return Err(format!("payment {i}: one note covered {amount}; --two-input needs a wallet whose notes cannot")),
                    };
                    let path = out_dir.join(format!("payment-{i}.agcpay"));
                    // Story 21.26a: recorded before the payment is written where it can be offered from.
                    store.record_sent(&[p.sent_record(agc_constants::Network::LocalNet)]).map_err(|e| e.to_string())?;
                    wallet::send::write_wire(&p.wire, &path).map_err(|e| e.to_string())?;
                    let st = &p.statement;
                    out.push(json!({
                        "file": path, "nullifier": hex(&st.nf_a), "nullifier_a": hex(&st.nf_a), "nullifier_b": hex(&st.nf_b),
                        "owed_a": st.owed_a, "owed_b": st.owed_b, "owed": u128::from(st.owed_a) + u128::from(st.owed_b),
                        "city_a": st.city_a, "city_b": st.city_b, "city": st.city_a, "epoch": epoch, "wire_bytes": p.wire.len(), "amount": amount,
                    }));
                    continue;
                }
                let p = build_payment(&mut h, &keys, &mut Payer::new(), &notes, &[], &look, &plan.request, &prover)
                    .map_err(|e| format!("payment {i}: {e}"))?;
                let path = out_dir.join(format!("payment-{i}.agcpay"));
                store.record_sent(&[p.sent_record(agc_constants::Network::LocalNet)]).map_err(|e| e.to_string())?;
                p.write_to(&path).map_err(|e| e.to_string())?;
                out.push(json!({
                    "file": path, "nullifier": hex(&p.nullifier), "owed": p.statement.owed,
                    "city": p.statement.city, "epoch": epoch, "wire_bytes": p.wire.len(),
                    // Story 9.5: the two output commitments, so a live test can say which notes a scan MUST find.
                    "recipient_commitment": hex(&p.recipient_commitment), "change_commitment": hex(&p.change_note.commitment),
                    "change_amount": p.change_note.amount,
                }));
            }
            // The kept-block mirror's own account of what the wallet holds (Story 9.2 compares it with what the route's scan finds).
            let held: Vec<Value> = notes.iter().map(|n| json!({"leaf_index": n.leaf_index, "amount": n.amount, "commitment": hex(&n.commitment)})).collect();
            Ok(json!({"payments": out, "notes_held": notes.len(), "held": held, "tip_height": tip_height, "tree_root": hex(&chain.tree.root())}))
        },
        Cmd::Submit { payment, node } => {
            let t = GrpcTransport::new(&node).map_err(|e| format!("{e:?}"))?;
            Ok(match submit::submit(&payment, &t, None) {
                Ok(()) => json!({"result": "accepted"}),
                Err(SubmitError::Rejected(reason)) => json!({"result": "rejected", "reason": reason}),
                Err(SubmitError::Unreachable(why)) => json!({"result": "unreachable", "detail": why}),
                Err(e) => return Err(e.to_string()),
            })
        },
        Cmd::Status { payment, node } => {
            let wire = std::fs::read(&payment).map_err(|e| format!("{}: {e}", payment.display()))?;
            let st = GrpcTransport::new(&node).map_err(|e| format!("{e:?}"))?.status(&wire).map_err(|e| format!("{e:?}"))?;
            let (state, height) = match st.state {
                wallet::grpc::PaymentState::Unknown => ("unknown", 0),
                wallet::grpc::PaymentState::Pending => ("pending", 0),
                wallet::grpc::PaymentState::Included { height } => ("included", height),
            };
            Ok(json!({"state": state, "included_height": height, "tip_height": st.tip_height, "safe_depth": st.safe_depth,
                      "spent_by": format!("{:?}", st.spent_by).to_lowercase()}))
        },
        Cmd::Scan { wallet, node } => {
            let mut store = open(&wallet)?;
            let report = scan_wallet(&mut store, &node, &[])?;
            let notes: Vec<Value> = store
                .notes()
                .map_err(|e| e.to_string())?
                .iter()
                .map(|n| json!({"leaf_index": n.leaf_index, "amount": n.amount, "stamp": n.stamp, "commitment": hex(&n.commitment)}))
                .collect();
            Ok(json!({
                "blocks_scanned": report.blocks_scanned, "found": report.found.len(), "notes": notes,
                "last_scanned_height": store.last_scanned_height(), "rolled_back_to": report.rolled_back_to,
                "encrypted_outputs_skipped": report.encrypted_outputs_skipped, "public_notes_seen": report.stats.public_notes,
                "rescanned_from": report.rescanned_from, "dropped": report.stats.dropped,
                "outputs_seen": report.stats.outputs, "tag_matches": report.stats.tag_matches, "decrypt_attempts": report.stats.decrypt_attempts,
            }))
        },
        Cmd::Counter { city, node } => {
            let c = GrpcTransport::new(&node).map_err(|e| format!("{e:?}"))?.city_counter(city).map_err(|e| format!("{e:?}"))?;
            // Decimal strings, as the node sends them: a 128-bit counter does not fit a JSON number.
            let mut v = json!({"city": city, "demurrage_in": c.demurrage_in.to_string(), "outflow": c.outflow.to_string()});
            // Story 10.7 (additive): `available` at the node's tip epoch (entitlement + demurrage_in - outflow - encumbered), so a harness can read an
            // entitlement back as `available - demurrage_in + outflow + encumbered`; absent from a node that predates the cap fields.
            if let Some(cap) = c.cap {
                v["available"] = json!(cap.available.to_string());
            }
            Ok(v)
        },
        Cmd::Term { node, city } => term_read(&node, city),
        Cmd::Confirm { .. } => unreachable!("`main` hands `confirm` to `confirm_cmd`, which owns its exit code (Story 16.30)"),
        Cmd::Counters { node, from, to } => {
            if from >= to || to as usize > phase1_math::CITY_COUNT {
                return Err(format!("--from {from} --to {to}: need from < to <= {}", phase1_math::CITY_COUNT));
            }
            let t = GrpcTransport::new(&node).map_err(|e| format!("{e:?}"))?;
            let mut rows = serde_json::Map::new();
            // DW-970: one paged read of every city (1,000 a page), then the slice; not a whole read per city.
            let all = t.every_city_counter().map_err(|e| format!("counters: {e:?}"))?;
            if all.len() < to as usize {
                return Err(format!("the node serves {} cities, --to {to} is past them", all.len()));
            }
            for city in from..to {
                let c = all[city as usize];
                if c.demurrage_in != 0 || c.outflow != 0 {
                    rows.insert(city.to_string(), json!([c.demurrage_in.to_string(), c.outflow.to_string()]));
                }
            }
            Ok(json!({"read": to - from, "nonzero": rows.len(), "cities": rows}))
        },
        Cmd::Value { wallet, height } => {
            let store = open(&wallet)?;
            let notes = store.notes().map_err(|e| e.to_string())?;
            let epoch = phase1_math::epoch_at_height_in(height, ConsensusConstants::agc_blocks_per_epoch(NET));
            let table = wallet::view::k_table()?;
            let rows: Vec<Value> = notes
                .iter()
                .map(|n| {
                    let v = wallet::value::note_value(&table, n, epoch);
                    json!({"face": n.amount, "stamp": n.stamp, "age": v.age, "true_value": v.true_value.to_string(), "owed": v.owed.to_string()})
                })
                .collect();
            let total = wallet::value::wallet_total(&notes, epoch)?;
            Ok(json!({"epoch": epoch, "notes": rows, "total_true_value": total.to_string()}))
        },
        Cmd::FoundationPay { seq, amount, to_pk, tag, purpose, fee, expiry_height, node } => foundation_pay(seq, amount, &to_pk, &tag, &purpose, fee, expiry_height, node.as_deref()),
        Cmd::TermDecide { boundary, revision, entries, out_dir, node, unchecked } => term_decide(boundary, revision, &entries, &out_dir, node.as_deref(), unchecked),
        Cmd::TermOffer { file, node } => term_offer(&file, &node),
        Cmd::RekeySubmit { file, node } => rekey_submit(&file, &node),
        Cmd::RekeyState { city, node } => rekey_state(city, &node),
        Cmd::Spent { wallet } => {
            let store = open(&wallet)?;
            Ok(json!({"spent_nullifiers": store.spent_nullifiers().len(), "list": store.spent_nullifiers().iter().collect::<Vec<_>>()}))
        },
    }
}

fn main() -> ExitCode {
    match Cli::parse().cmd {
        Cmd::Confirm { wallet, payment, node, depth, report_only, .. } => confirm_cmd(&wallet, &payment, &node, depth, report_only),
        cmd => {
            let strict = matches!(cmd, Cmd::RekeySubmit { .. });
            match run(cmd) {
                Ok(v) => {
                    println!("{v}");
                    ExitCode::from(exit_status(strict, &v))
                },
                Err(e) => {
                    eprintln!("agc_pay: {e}");
                    ExitCode::FAILURE
                },
            }
        },
    }
}

/// The wallet's own scan of `node` into `store`, through its routes (the `scan` command, and what `confirm` does first). `payments`: payment files this
/// tool keeps outside the wallet's own `outbox/` and `archive/`, for the scan to match each block against (Story 21.9).
fn scan_wallet(store: &mut Store, node: &str, payments: &[PathBuf]) -> Result<wallet::scan::ScanReport, String> {
    let mut h = Hasher::new().map_err(|e| e.to_string())?;
    let keys = keys_of(store, &mut h)?;
    let key = ScanKey::from_keys(&keys).ok_or("the wallet's view key is not usable")?;
    // Story 16.38: this harness drives LocalNet nodes (the transport says so too): its first note-tree leaf is LocalNet's.
    let mut source = GrpcChainSource::new(node).map_err(|e| format!("{e:?}"))?.with_network(agc_constants::Network::LocalNet);
    wallet::scan::sync_watching(store, &key, &mut source, &mut h, payments).map_err(|f| f.to_string())
}

/// `payment` and the `*.agcpay` files in its directory.
fn payment_files_beside(payment: &Path) -> Vec<PathBuf> {
    let dir = payment.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "agcpay")).collect()).unwrap_or_default();
    // The payment asked about is watched whatever its name is.
    files.push(payment.to_path_buf());
    files.sort();
    files
}

/// ⭐ **Story 16.30 (D-823; DW-1038): `confirm` goes through the ONE confirm function (`agc_chain/confirm.rs`) and exits with its code: only `included` is 0**
/// (`--report-only` also lets `not_included` and `conflict` through, for the harness). The JSON line keeps the wallet's verdict word under `confirmation` and adds
/// `outcome` and `exit_code`; the reason is on stderr.
fn confirm_cmd(wallet: &Path, payment: &Path, node: &str, depth: u64, report_only: bool) -> ExitCode {
    use agc_chain::confirm::{confirm_payment, Outcome};
    let fail = |o: Outcome, why: String| {
        eprintln!("agc_pay: confirm: {}: {why}", o.name());
        println!("{}", json!({"confirmation": "error", "outcome": o.name(), "exit_code": o.code(), "file_exists": payment.exists(), "evidence_failure": null}));
        ExitCode::from(o.code())
    };
    // Story 14.9: the evidence a node serves is hashed under its NETWORK's wire byte (Story 16.6); this tool is LocalNet-only, and a transport left at the
    // wallet's MainNet default failed every honest block's evidence ("evidence_fails") on the ten-node `payment` leg.
    let t = match GrpcTransport::new(node) {
        Ok(t) => t.with_final_depth(depth).with_network(agc_constants::Network::LocalNet),
        Err(e) => return fail(Outcome::Usage, format!("--node {node}: {e:?}")),
    };
    let mut store = match open(wallet) {
        Ok(s) => s,
        Err(e) => return fail(Outcome::Usage, e),
    };
    // Story 21.9: the wallet moves a payment only on the record its OWN scan made of it, so this tool scans the node before it asks. `build` writes its
    // payments into one directory, not into the wallet's outbox, and a block is read once: every payment file of that directory is watched, so the first
    // `confirm` records the ones the later ones are asked about too.
    if let Err(e) = scan_wallet(&mut store, node, &payment_files_beside(payment)) {
        return fail(Outcome::Unknown, format!("the wallet's scan of {node} failed, so nothing was learned: {e}"));
    }
    let c = confirm_payment(payment, &t, &mut store, depth);
    let evidence_failure = (c.outcome == Outcome::EvidenceFails).then(|| c.why.clone());
    println!(
        "{}",
        json!({"confirmation": c.verdict, "outcome": c.outcome.name(), "exit_code": c.outcome.code(), "file_exists": payment.exists(),
               "spent_nullifiers": store.spent_nullifiers().len(), "evidence_failure": evidence_failure})
    );
    if c.outcome != Outcome::Included {
        eprintln!("agc_pay: confirm: {}: {}", c.outcome.name(), c.why);
    }
    ExitCode::from(c.outcome.exit_code(report_only))
}

#[cfg(test)]
mod tests {
    use phase1_math::{check_release, check_sync, Award, ChainState};
    use tari_core::{
        blocks::agc_block::WireItem as _,
        chain_storage::{
            city_keys::{ed25519_public_of as node_public_of, CityKeySet, Ed25519Strict},
        },
    };

    use super::*;
    use super::agc_chain::{item_fees, Coinbase, Mirror, Released, Tree};
    use tari_common::configuration::Network;
    use wallet::hash::from_u64;

    const CITY: u32 = 11;

    /// A 64-byte city key whose two halves differ (Story 23.3: halves that are equal are refused wherever a city key is admitted).
    fn city_key_of(n: u8) -> [u8; 64] {
        let mut k = [n; 64];
        k[32..].fill(n + 1);
        k
    }

    /// Story 9.3: every item `agc_pay` builds verifies under the node's OWN rules (`phase1_math::check_sync` / `check_release`, the
    /// node's `Ed25519Strict`), and the award and cancel signatures verify under the LocalNet key set the node embeds, not the placeholder.
    #[test]
    fn the_items_agc_pay_builds_pass_the_nodes_own_checks() {
        let mut h = Hasher::new().unwrap();
        let (file, signed) = build_award(&mut h, CITY, 10 * phase1_math::COIN, vec![2500, 5000, 10_000], 9, [0x01; 32]).unwrap();
        let t = &file.terms;
        // C is the D-132/D-134/D-135 form over K1, and the award's own wire round-trips.
        let k1_public = ed25519_public_of(&file.keys[0]);
        assert_eq!(k1_public, ed25519_dalek::SigningKey::from_bytes(&file.keys[0]).verifying_key().to_bytes(), "K1 is k1's Ed25519 key");
        assert_eq!(t.commitment, phase1_math::award_commitment(|i| h.sponge(i), &t.code, &k1_public, 9, CITY).unwrap());
        t.validate_shape().unwrap();
        t.check_commitment_canonical().unwrap();
        let wire = wire_of(&signed);
        assert_eq!(wire.len(), signed.wire_len());
        let back = SignedAward::read_wire(&mut wire.as_slice()).unwrap();
        assert_eq!(back, signed);
        // The city's published key signs award and cancel; the placeholder set does not know it.
        let local = CityKeySet::frozen_for(Network::LocalNet).unwrap();
        let placeholder = CityKeySet::frozen_for(Network::TestNet).unwrap();
        let city_key = *local.get(CITY).unwrap();
        let secret = localnet_city_signer(CITY);
        assert_eq!(city_key, tari_core::chain_storage::city_keys::hybrid_public_of(&secret.ed_seed, &secret.slh_seed_material));
        // Both halves must verify (Story 23.3): the award's and the cancel's signatures are the 7,920-byte hybrid ones.
        assert!(signed.verify_under_key(&city_key, &chain_genesis()));
        assert!(!signed.verify_under_key(placeholder.get(CITY).unwrap(), &chain_genesis()));
        let cancel = build_cancel(&file);
        assert!(cancel.verify_under_key(&city_key, &chain_genesis()));
        // The first sync: K1, the payee and k1's signature (never k1) verify; a different payee does not.
        let payee = [3u8; 32];
        let StageAction::Sync { c, k1_public: shown, payee: p, signature } = build_sync(&file, payee) else { panic!("a sync") };
        assert_eq!((c, shown, p), (t.commitment, k1_public, payee));
        let mut award = Award::new(t.total, t.expiry_epoch);
        let fresh = ChainState::default();
        check_sync::<_, Ed25519Strict>(|i| h.sponge(i), t, &award, &fresh, &shown, &payee, &signature, 8, &chain_genesis()).unwrap();
        assert!(check_sync::<_, Ed25519Strict>(|i| h.sponge(i), t, &award, &fresh, &shown, &[4u8; 32], &signature, 8, &chain_genesis()).is_err());
        // Every release in turn: the first links k2 to K1, each later one to the previous link.
        let mut state = ChainState { payee: Some(payee), last_link: k1_public, linked: false, sync_height: 0 };
        for n in 1..=3 {
            let StageAction::Release { k_i, bps, .. } = build_release(&file, n).unwrap() else { panic!("a release") };
            assert_eq!(bps, t.schedule[n - 1]);
            check_release(|i| h.sponge(i), node_public_of, t, &award, &state, &k_i, bps, 8, 100, 0, &chain_genesis()).unwrap_or_else(|e| panic!("release {n}: {e}"));
            award.advance(bps, 8).unwrap();
            state = ChainState { payee: Some(payee), last_link: k_i, linked: true, sync_height: 0 };
        }
        assert!(build_release(&file, 0).is_err() && build_release(&file, 4).is_err());
        // A release out of order (the second link at the first position) is refused.
        let StageAction::Release { k_i, bps, .. } = build_release(&file, 2).unwrap() else { panic!() };
        let first = ChainState { payee: Some(payee), last_link: k1_public, linked: false, sync_height: 0 };
        assert!(check_release(|i| h.sponge(i), node_public_of, t, &Award::new(t.total, 9), &first, &k_i, bps, 8, 100, 0, &chain_genesis()).is_err());
    }

    /// Story 9.4: `build` spends a note an award's release minted, not only a coinbase. The payee's spendable set is its matured coinbases
    /// then its release notes (each with its own leaf), and nobody else's note is in it.
    #[test]
    fn a_release_note_is_spendable_by_its_payee_and_only_by_it() {
        let mut h = Hasher::new().unwrap();
        let (me, other) = ([1u8; 32], [2u8; 32]);
        let (epoch_len, maturity) = (10u64, 2u64);
        let cb = |height, pk, amount| Coinbase { height, pk, amount };
        let rel = |pk, amount, leaf| Released { pk, amount, r: from_u64(9 + leaf), stamp: 1, leaf };
        let chain = Mirror {
            tree: Tree::new(&mut h).unwrap(),
            coinbases: vec![cb(1, me, 7), cb(2, other, 8), cb(3, me, 9)],
            released: vec![rel(me, 25, 4), rel(other, 30, 5), rel(me, 50, 6)],
            // block 3 appended the coinbase of block 1 as leaf 0 and block 4 that of block 2 as leaf 1.
            first_leaf: vec![0, 0, 0, 0, 1],
            spent: Default::default(),
        };
        // Tip 4: block 1's coinbase has matured (1 + 2 <= 4), block 3's has not (3 + 2 > 4); both of my release notes are in the tree.
        let notes = spendable_notes(&mut h, &chain, me, 4, epoch_len, maturity).unwrap();
        let held: Vec<(Option<u64>, u64)> = notes.iter().map(|n| (n.leaf_index, n.amount)).collect();
        assert_eq!(held, vec![(Some(0), 7), (Some(4), 25), (Some(6), 50)]);
        let want = Note::new(&mut h, me, 25, from_u64(13), 1).unwrap();
        assert_eq!(notes[1].commitment, want.commitment, "the opening is the chain's r and the release's epoch stamp");
        let theirs = spendable_notes(&mut h, &chain, other, 4, epoch_len, maturity).unwrap();
        assert_eq!(theirs.iter().map(|n| (n.leaf_index, n.amount)).collect::<Vec<_>>(), vec![(Some(1), 8), (Some(5), 30)], "the other key's matured coinbase, then its release note");
        assert!(spendable_notes(&mut h, &chain, [3u8; 32], 4, epoch_len, maturity).unwrap().is_empty());
    }

    /// The mirror's coinbase amount carries every Mechanism 3 item's per-byte fee: the term whose absence made the first live run red.
    #[test]
    fn item_fees_are_the_price_times_every_items_wire_bytes() {
        assert_eq!(item_fees(&[vec![], vec![], vec![]]), 0);
        assert_eq!(item_fees(&[vec![100, 50], vec![30], vec![20]]), 200 * phase1_math::FEE_PRICE_PER_BYTE);
    }

    /// Story 6.0: `--sign-as` signs an award for city 3 with city 4's key. It verifies under city 4's key and NOT under city 3's own,
    /// so the chain, which checks the award's own city's key, must refuse it.
    #[test]
    fn an_award_signed_as_another_city_verifies_under_that_citys_key_only() {
        let mut h = Hasher::new().unwrap();
        let (_, signed) = build_award_signed_by(&mut h, 3, 4, phase1_math::COIN, vec![10_000], 7, [9; 32]).unwrap();
        let local = CityKeySet::frozen_for(Network::LocalNet).unwrap();
        assert!(signed.verify_under_key(local.get(4).unwrap(), &chain_genesis()), "both halves of city 4's hybrid signature (Story 23.3)");
        assert!(!signed.verify_under_key(local.get(3).unwrap(), &chain_genesis()));
        assert_eq!(signed.terms.city, 3, "the award still names city 3");
    }

    /// The award file round-trips through disk: what `sync`, `release` and `cancel` read is what `award` wrote.
    #[test]
    fn an_award_file_round_trips() {
        let mut h = Hasher::new().unwrap();
        let (file, signed) = build_award(&mut h, 3, phase1_math::COIN, vec![5000, 10_000], 7, [9; 32]).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("award.json");
        file.write(&path, &wire_of(&signed)).unwrap();
        let back = AwardFile::read(&path).unwrap();
        assert_eq!((back.terms, back.keys), (file.terms, file.keys));
        assert!(build_award(&mut h, 3, phase1_math::COIN, vec![], 7, [9; 32]).is_err(), "no checkpoints");
        assert!(unhex::<32>("x", "zz").is_err());
        assert_eq!(unhex::<1>("x", "+f").unwrap_err(), "x: not hex");
        assert!(offer("award ", vec![], None).is_err(), "an unknown kind is refused, never sent as a cancel");
        // Each kind goes in its own `SubmitAgcItem` slot, with its bytes untouched.
        use minotari_app_grpc::tari_rpc::submit_agc_item_request::Item;
        assert_eq!(item_of("award", vec![1]), Ok(Item::Award(vec![1])));
        assert_eq!(item_of("stage_action", vec![2]), Ok(Item::StageAction(vec![2])));
        assert_eq!(item_of("cancel", vec![3]), Ok(Item::Cancel(vec![3])));
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        assert!(build_award(&mut h, 3, phase1_math::COIN, vec![10_000], 7, [0xFF; 32]).is_err(), "a code over the modulus");
    }

    fn cap(epoch_cap: u128, claimed: u128) -> wallet::grpc::CityCap {
        wallet::grpc::CityCap { epoch_cap, claimed_in_epoch: claimed, cap_epoch: Some(1), available: epoch_cap * 10 }
    }

    const CSV: &str = "# a decision\nrate, 0, 1000\nremove, 5, 3, dormant, for the whole term\n\nrate,2,2000\n";

    /// Story 10.6: the file parses into entries ascending by city and a removal whose public reason keeps its commas; a city named twice, a line
    /// that is none of the three kinds and a removal with no reason are refused with their line.
    #[test]
    fn a_decision_file_parses_sorted_and_refuses_what_the_node_would() {
        use tari_core::chain_storage::foundation::term::TermEntry;
        let d = parse_decision(CSV).unwrap();
        assert_eq!(d.entries, vec![TermEntry::Rate { city: 0, amount: 1000 }, TermEntry::Rate { city: 2, amount: 2000 }]);
        assert_eq!((d.removals[0].city, d.removals[0].reason_code, d.removals[0].reason_text.as_slice()), (5, 3, b"dormant, for the whole term".as_slice()));
        assert!(parse_decision("rate,0,1\nrate,0,2").unwrap_err().contains("line 2: city 0 is already named on line 1"));
        assert!(parse_decision("rate,0,1\nremove,0,1,x").unwrap_err().contains("already named"), "a city both re-rated and removed");
        assert!(parse_decision("grant,0,1").unwrap_err().contains("line 1"));
        assert!(parse_decision("remove,5,3").unwrap_err().contains("public reason"));
        assert!(parse_decision("remove,5,3,").unwrap_err().contains("public reason"));
        assert!(parse_decision("add,28414,1,5,zz").unwrap_err().contains("add's key"));
    }

    /// Story 10.6: the seal's total is the ceiling plus each difference from the genesis rate, the chunks and root match `build_chunks`, and the node's own
    /// `verify_complete` accepts what the tool built. A decision that sets a rate equal to the genesis one is refused here, by the node's rule.
    #[test]
    fn a_built_decision_totals_the_ceiling_plus_its_differences_and_passes_the_nodes_check() {
        let genesis = |c: u32| {
            let r = tari_core::chain_storage::city_counters::Roster::frozen().unwrap();
            r.get(c).unwrap().genesis_rate()
        };
        let (g0, g2) = (genesis(0), genesis(2));
        let text = format!("rate,0,{}\nrate,2,{}\nremove,5,3,idle\n", g0 - 1_000, g2 + 4);
        let (seal, chunks) = build_decision(300, 1, &parse_decision(&text).unwrap()).unwrap();
        assert_eq!(u128::from(seal.total), phase1_math::CITY_ACCRUAL_CEILING - 1_000 + 4);
        assert_eq!((seal.boundary_epoch, seal.revision, seal.chunk_count, seal.removals.len()), (300, 1, 1, 1));
        assert_eq!(chunks.len(), 1);
        let err = build_decision(300, 1, &parse_decision(&format!("rate,0,{g0}")).unwrap()).unwrap_err();
        assert!(err.contains("would be refused"), "{err}");
        // A removal-only decision has no chunk and the empty root.
        let (seal, chunks) = build_decision(300, 1, &parse_decision("remove,5,1,idle").unwrap()).unwrap();
        assert!(chunks.is_empty() && seal.chunk_count == 0);
        assert_eq!(seal.merkle_root, tari_core::chain_storage::foundation::term::empty_root());
        assert_eq!(u128::from(seal.total), phase1_math::CITY_ACCRUAL_CEILING, "a removal frees no room in the decision that makes it");
    }

    /// Story 10.6: a decision that ADDS a city: the total is the ceiling plus the addition's amount, and the node's own `verify_complete` computes the same
    /// number (it is called here on the built seal, and also by `build_decision`, which would have refused a mismatch).
    #[test]
    fn a_decision_with_an_add_entry_totals_what_verify_complete_computes() {
        use tari_core::chain_storage::{city_counters::Roster, foundation::term::verify_complete};
        // Story 23.3: an added city's key is a 64-byte hybrid key (128 hex characters).
        let key = hex(&tari_core::chain_storage::city_keys::hybrid_public_of(&[0x42; 32], &[0x43; 48]));
        let first = phase1_math::CITY_COUNT;
        // The ceiling is the cap, so the addition is paid for by lowering city 0 by the same.
        let g0 = Roster::frozen().unwrap().get(0).map(|r| r.genesis_rate()).unwrap();
        let text = format!("rate,0,{}\nadd,{first},2,1000,{key}\n", g0 - 1_000);
        let file = parse_decision(&text).unwrap();
        assert_eq!(unverified_note(&file), None, "an add is judged locally");
        let (seal, chunks) = build_decision(300, 1, &file).unwrap();
        assert_eq!(u128::from(seal.total), phase1_math::CITY_ACCRUAL_CEILING, "-1,000 for city 0, +1,000 for the addition");
        let roster = Roster::frozen().unwrap();
        let rate_of = |c: u32| roster.get(c).map(|r| r.genesis_rate());
        verify_complete(&seal, &chunks, &rate_of).expect("the node's rule computes the same total");
        // The wrong id (not the next free one) is refused locally, by the node's rule.
        let bad = parse_decision(&format!("rate,0,{}\nadd,{},2,1000,{key}\n", g0 - 1_000, first + 1)).unwrap();
        assert!(build_decision(300, 1, &bad).unwrap_err().contains("would be refused"));
    }

    /// Story 10.6: a `rate` for a city past the roster re-rates an earlier addition: the total counts the whole amount, the local check is skipped, and the tool
    /// SAYS so (`unverified_note`, printed on stderr by `build_decision`). The node's `verify_complete` without the earlier additions would refuse it, which is
    /// exactly why the tool cannot judge it.
    #[test]
    fn a_rate_past_the_roster_is_built_with_a_warning_that_the_local_check_was_skipped() {
        let past = phase1_math::CITY_COUNT;
        let g0 = tari_core::chain_storage::city_counters::Roster::frozen().unwrap().get(0).map(|r| r.genesis_rate()).unwrap();
        let file = parse_decision(&format!("rate,0,{}\nrate,{past},500\n", g0 - 500)).unwrap();
        let note = unverified_note(&file).expect("the skipped check is announced");
        assert!(note.contains("SKIPPED") && note.contains(&past.to_string()), "{note}");
        let (seal, chunks) = build_decision(300, 1, &file).unwrap();
        assert_eq!(u128::from(seal.total), phase1_math::CITY_ACCRUAL_CEILING, "-500 for city 0, +500 for the whole amount of the earlier addition's rate");
        let roster = tari_core::chain_storage::city_counters::Roster::frozen().unwrap();
        let rate_of = |c: u32| roster.get(c).map(|r| r.genesis_rate());
        assert!(tari_core::chain_storage::foundation::term::verify_complete(&seal, &chunks, &rate_of).is_err(), "only the node, which knows the earlier additions, can judge it");
    }

    /// Story 10.6: the boundary must be a positive multiple of 300 and the revision 1 to 8, checked before anything is built.
    #[test]
    fn the_boundary_and_the_revision_are_checked_before_building() {
        let file = parse_decision("remove,5,1,idle").unwrap();
        for b in [0u32, 1, 299, 301, 450] {
            assert!(build_decision(b, 1, &file).unwrap_err().contains("multiple of 300"), "boundary {b}");
        }
        for r in [0u32, 9, 100] {
            assert!(build_decision(300, r, &file).unwrap_err().contains("1..=8"), "revision {r}");
        }
        assert!(build_decision(600, 8, &file).is_ok() && build_decision(300, 1, &file).is_ok());
    }

    /// Story 10.6: `term-offer` tells a seal from a chunk by its bytes and refuses anything else; the item slots are kinds 6 and 7.
    #[test]
    fn term_offer_reads_a_seal_or_a_chunk_and_nothing_else() {
        use minotari_app_grpc::tari_rpc::submit_agc_item_request::Item;
        use tari_core::chain_storage::foundation::term::TermItem;
        assert_eq!(item_of("term_seal", vec![1]), Ok(Item::TermSeal(vec![1])));
        assert_eq!(item_of("term_chunk", vec![2]), Ok(Item::TermChunk(vec![2])));
        let dir = tempfile::tempdir().unwrap();
        let (seal, chunks) = build_decision(300, 1, &parse_decision(CSV.replace("rate, 0, 1000\n", "").replace("rate,2,2000", "rate,2,1").as_str()).unwrap()).unwrap();
        let (sp, cp, junk) = (dir.path().join("seal.bin"), dir.path().join("chunk-0.bin"), dir.path().join("junk.bin"));
        std::fs::write(&sp, TermItem::Seal(seal).to_wire()).unwrap();
        std::fs::write(&cp, TermItem::Chunk(chunks[0].clone()).to_wire()).unwrap();
        std::fs::write(&junk, b"nope").unwrap();
        // No node is listening on port 1: the kind is decided before the connection, so a refusal of the FILE is the only one named "not exactly one".
        assert!(term_offer(&junk, "127.0.0.1:1").unwrap_err().contains("not exactly one term seal or chunk"));
        for good in [&sp, &cp] {
            let e = term_offer(good, "127.0.0.1:1").unwrap_err();
            assert!(e.contains("cannot reach"), "a real seal or chunk reaches the connection step: {e}");
        }
    }

    /// Story 18.19: `rekey-submit` takes exactly one re-key batch file (the kind is decided before any connection) and offers it as `term_rekey`;
    /// `rekey-state` prints the node's record, and `null` for a city never re-keyed.
    #[test]
    fn story_18_19_rekey_submit_and_state_read_a_batch_and_no_key() {
        use minotari_app_grpc::tari_rpc::{submit_agc_item_request::Item, AgcCityKeyResponse};
        use tari_core::chain_storage::foundation::{rekey::{CityRekeyBatch, RekeyEntry}, term::TermItem};
        assert_eq!(item_of("term_rekey", vec![9]), Ok(Item::TermRekey(vec![9])));
        let batch = CityRekeyBatch {
            not_after_epoch: 3,
            reason_code: 1,
            reason_text: b"stolen".to_vec(),
            entries: vec![RekeyEntry { city: 5, new_key: city_key_of(7), revision: 1 }],
            foundation_signatures: vec![(0, [1; 7_920])],
            founder_signatures: vec![(0, [2; 7_920])],
        };
        let wire = TermItem::Rekey(batch).to_wire();
        let dir = tempfile::tempdir().unwrap();
        let (good, junk) = (dir.path().join("combined.hex"), dir.path().join("junk.hex"));
        std::fs::write(&good, format!("{}\n", hex(&wire))).unwrap();
        std::fs::write(&junk, "0011\n").unwrap();
        assert_eq!(rekey_wire(&good), Ok(wire));
        assert!(rekey_submit(&junk, "127.0.0.1:1").unwrap_err().contains("not exactly one re-key batch"));
        assert!(rekey_submit(&good, "127.0.0.1:1").unwrap_err().contains("cannot reach"));
        assert!(rekey_state(5, "127.0.0.1:1").unwrap_err().contains("cannot reach"));
        let mut r = AgcCityKeyResponse { city: 5, tip_epoch: 2, key_in_force: vec![1; 32], ..Default::default() };
        assert_eq!(rekey_state_json(&r)["rekey"], Value::Null);
        r.has_rekey = true;
        r.rekey_pending = true;
        r.rekey_switch_epoch = 5;
        r.tip_height = 29;
        r.revision_in_force = 3;
        r.rekey_revision = 4;
        r.rekey_new_key = vec![2; 32];
        r.rekey_seal_height = 21;
        let v = rekey_state_json(&r);
        // Every key `rekey_drill.sh` reads, each with its own value.
        assert_eq!((&v["key_in_force"], &v["tip_epoch"], &v["revision_in_force"]), (&json!("01".repeat(32)), &json!(2), &json!(3)));
        assert_eq!(
            (&v["rekey"]["revision"], &v["rekey"]["pending"], &v["rekey"]["switch_epoch"], &v["rekey"]["seal_height"]),
            (&json!(4), &json!(true), &json!(5), &json!(21))
        );
        assert_eq!((&v["city"], &v["tip_height"], &v["rekey"]["new_key"]), (&json!(5), &json!(29), &json!("02".repeat(32))));
        // Neither command takes a key, a wallet or a passphrase.
        for args in [["agc_pay", "rekey-submit", "--help"], ["agc_pay", "rekey-state", "--help"]] {
            let help = <Cli as clap::Parser>::try_parse_from(args).err().expect("help").to_string();
            assert!(!help.contains("key-file") && !help.contains("passphrase") && !help.contains("--wallet"), "{help}");
        }
    }

    /// **Story 18.19 (item 11, 12): a refused re-key is not exit 0, and a silent node does not hang either command.** A real gRPC server that serves no
    /// `BaseNode` answers the submit with a refusal (`Unimplemented`), end to end through the command's own function; a listener that never answers
    /// runs into the request limit, reported as NO verdict.
    #[test]
    fn story_18_19_a_refused_rekey_exits_nonzero_and_a_silent_node_times_out() {
        use std::time::{Duration, Instant};
        use tari_core::chain_storage::foundation::{rekey::{CityRekeyBatch, RekeyEntry}, term::TermItem};
        assert_eq!(exit_status(true, &json!({"result": "accepted"})), 0);
        for refused in [json!({"result": "rejected", "code": "InvalidArgument"}), json!({}), json!({"result": "built"})] {
            assert_eq!(exit_status(true, &refused), 1, "{refused}");
            assert_eq!(exit_status(false, &refused), 0, "the other commands keep their exit: the drill reads an expected refusal from `award`");
        }
        let batch = CityRekeyBatch {
            not_after_epoch: 3,
            reason_code: 1,
            reason_text: b"stolen".to_vec(),
            entries: vec![RekeyEntry { city: 5, new_key: city_key_of(7), revision: 1 }],
            foundation_signatures: vec![(0, [1; 7_920])],
            founder_signatures: vec![(0, [2; 7_920])],
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("combined.hex");
        std::fs::write(&file, hex(&TermItem::Rekey(batch).to_wire())).unwrap();

        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        rt.spawn(async move {
            let (_reporter, health) = tonic_health::server::health_reporter();
            tonic::transport::Server::builder().add_service(health).serve(addr).await.expect("the server");
        });
        let started = Instant::now();
        while std::net::TcpStream::connect(addr).is_err() {
            assert!(started.elapsed() < Duration::from_secs(10), "the server did not come up");
            std::thread::sleep(Duration::from_millis(20));
        }
        let reply = rekey_submit(&file, &addr.to_string()).expect("the node answered");
        assert_eq!((&reply["result"], &reply["code"]), (&json!("rejected"), &json!("Unimplemented")), "{reply}");
        assert_eq!(exit_status(true, &reply), 1);

        // Accepts the connection (the kernel does) and never says a byte.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = silent.local_addr().unwrap().to_string();
        let limit = Duration::from_secs(1);
        let started = Instant::now();
        let e = rekey_submit_within(&file, &at, limit, limit).unwrap_err();
        assert!(e.contains("may or may not have taken the batch"), "{e}");
        let e = rekey_state_within(5, &at, limit, limit).unwrap_err();
        assert!(e.contains("GetAgcCityKey") || e.contains("cannot reach"), "{e}");
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        assert_eq!(
            (agc_node::authority_sign::SUBMIT_CONNECT_TIMEOUT, agc_node::authority_sign::SUBMIT_REQUEST_TIMEOUT),
            (Duration::from_secs(10), Duration::from_secs(60))
        );
    }

    /// **Story 18.19: every `pay_tool` call of `testnet/scripts/rekey_drill.sh` is parsed by THIS program's own command line** (the subcommand, every
    /// long option whole, the positional arguments and the required ones), with each shell variable replaced by `1`.
    #[test]
    fn story_18_19_every_agc_pay_call_of_the_drill_script_parses() {
        let script = include_str!("../../../../testnet/scripts/rekey_drill.sh").replace("\\\n", " ");
        let mut seen = std::collections::BTreeSet::new();
        let mut calls = 0;
        for line in script.lines().filter(|l| !l.trim_start().starts_with('#')) {
            for call in line.split("pay_tool ").skip(1) {
                // The words of this call alone: up to a pipe, a redirection, the end of a substitution or of the command.
                let call = call.split(['|', '>', '<', ';']).next().unwrap();
                let call = call.split(")\"").next().unwrap();
                let words: Vec<String> = call
                    .split_whitespace()
                    .map(|w| w.trim_matches('"').to_string())
                    .map(|w| if w.starts_with('$') { "1".to_string() } else { w })
                    .collect();
                let argv = std::iter::once("agc_pay".to_string()).chain(words.clone());
                if let Err(e) = <Cli as clap::Parser>::try_parse_from(argv) {
                    panic!("the drill calls `agc_pay {}`, which agc_pay refuses: {e}", words.join(" "));
                }
                seen.insert(words[0].clone());
                calls += 1;
            }
        }
        assert_eq!(seen.iter().map(String::as_str).collect::<Vec<_>>(), vec!["award", "counter", "rekey-state", "rekey-submit"]);
        assert!(calls >= 7, "the scan read {calls} calls: it is not reading the script");
        // It can fail: a part of a flag's name is not the flag.
        assert!(<Cli as clap::Parser>::try_parse_from(["agc_pay", "counter", "--cit", "1", "--node", "1"]).is_err());
    }

    /// Story 10.7: `--unchecked` builds a decision one base unit over the ceiling, which the checked path refuses; the seal's total is exactly that.
    #[test]
    fn unchecked_builds_an_over_ceiling_decision_that_the_checked_path_refuses() {
        use tari_core::chain_storage::city_counters::Roster;
        let g0 = Roster::frozen().unwrap().get(0).map(|r| r.genesis_rate()).unwrap();
        let text = format!("rate,0,{}\n", g0 + 1);
        let file = parse_decision(&text).unwrap();
        assert!(build_decision_with(300, 1, &file, false).unwrap_err().contains("would be refused"));
        let (seal, _) = build_decision_with(300, 1, &file, true).unwrap();
        assert_eq!(u128::from(seal.total), phase1_math::CITY_ACCRUAL_CEILING + 1);
        // and through `term_decide` itself: with the signer it writes the over-ceiling seal only when unchecked; without it, it refuses both ways.
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("d.csv");
        std::fs::write(&csv, &text).unwrap();
        let (out_c, out_u) = (dir.path().join("checked"), dir.path().join("unchecked"));
        let (checked, unchecked) = (term_decide(300, 1, &csv, &out_c, None, false), term_decide(300, 1, &csv, &out_u, None, true));
        assert!(checked.is_err() && !out_c.exists(), "the checked path writes nothing");
        #[cfg(feature = "localnet-foundation-signer")]
        assert!(unchecked.is_ok() && out_u.join("seal.bin").exists());
        #[cfg(not(feature = "localnet-foundation-signer"))]
        assert!(unchecked.is_err());
    }

    /// Without the signer feature `term-decide` refuses and signs nothing; with it, the seal carries one signature that verifies under the published
    /// LocalNet key over the chain-bound digest, and under no other chain's genesis.
    #[test]
    fn term_decide_signs_only_with_the_localnet_signer_and_only_for_localnet() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("d.csv");
        std::fs::write(&csv, "remove,5,3,idle\n").unwrap();
        let out = dir.path().join("out");
        let r = term_decide(300, 1, &csv, &out, None, false);
        #[cfg(not(feature = "localnet-foundation-signer"))]
        {
            assert!(r.unwrap_err().contains("carries no Foundation signer"));
            assert!(!out.exists(), "nothing was written");
        }
        #[cfg(feature = "localnet-foundation-signer")]
        {
            use tari_core::chain_storage::foundation::{localnet_signer, term::TermItem};
            let v = r.unwrap();
            assert_eq!((v["result"].as_str(), v["chunks"].as_u64(), v["removals"].as_u64()), (Some("built"), Some(0), Some(1)));
            let wire = std::fs::read(out.join("seal.bin")).unwrap();
            let TermItem::Seal(seal) = TermItem::read_wire(&mut wire.as_slice()).unwrap() else { panic!("a seal") };
            assert_eq!(seal.signatures.len(), 1);
            // Story 23.4: the published key is hybrid, and the seal's signature is judged by the node's own rule (both halves).
            let set = tari_core::chain_storage::foundation::FoundationSignerSet::new(vec![localnet_signer::public_key()], 1).unwrap();
            assert!(seal.verify_signatures(&set, &chain_genesis()).is_ok());
            let other = tari_core::blocks::genesis_block::agc_genesis_id(Network::TestNet);
            assert!(seal.verify_signatures(&set, &other).is_err(), "a signature made for LocalNet verifies on no other chain");
        }
    }

    /// Story 11.3: the preflight at, one unit under and one unit over the headroom. The headroom is the NODE's `epoch_cap - claimed`,
    /// and an award needs `total + fee` of it.
    #[test]
    fn the_preflight_accepts_up_to_the_headroom_and_refuses_one_unit_over_with_the_number() {
        let (c, fee) = (cap(33_333_333_333, 0), 112 * 300);
        let room = c.headroom();
        assert_eq!(room, 33_333_333_333, "the headroom is the node's epoch_cap less what is claimed");
        assert!(check_headroom(room - fee, fee, &c).is_ok(), "exactly at the headroom");
        assert!(check_headroom(room - fee - 1, fee, &c).is_ok(), "one unit under");
        let e = check_headroom(room - fee + 1, fee, &c).unwrap_err();
        assert!(e.contains("33.333333333 AGC") && e.contains("--split") && e.contains(&agc(room - fee)), "names the headroom and the way out: {e}");
        // Already claimed shrinks it; the line shows the node's figures.
        let c = cap(33_333_333_333, 10 * phase1_math::COIN);
        assert_eq!(c.headroom(), 33_333_333_333 - 10 * phase1_math::COIN);
        assert_eq!(preflight_line(&c), "this epoch's cap 33.333333333 AGC (epoch 1), already claimed 10.00, headroom 23.333333333");
        // No epoch open: nothing may be claimed.
        let none = wallet::grpc::CityCap { cap_epoch: None, ..c };
        assert_eq!(none.headroom(), 0);
        assert!(check_headroom(phase1_math::COIN, fee, &none).is_err());
    }

    /// The fee is the real one: the award's wire size times the price, the rule `item_fees` and the node use.
    #[test]
    fn an_awards_fee_is_its_wire_bytes_times_the_price() {
        let mut h = Hasher::new().unwrap();
        let (_, signed) = build_award(&mut h, CITY, phase1_math::COIN, vec![10_000], 9, [1; 32]).unwrap();
        assert_eq!(award_fee(wire_of(&signed).len()), item_fees(&[vec![wire_of(&signed).len()], vec![], vec![]]));
    }

    /// Story 11.3: a 25 AGC task over three epochs of 10 AGC headroom (plus the fee each) is three awards, 10 + 10 + 5, never more than the task.
    #[test]
    fn a_big_task_splits_into_the_fewest_awards_that_fit_three_epochs() {
        let (fee, coin) = (50_000u128, phase1_math::COIN);
        let (parts, left) = plan_split(25 * coin, fee, &[10 * coin + fee, 10 * coin + fee, 10 * coin + fee]).unwrap();
        assert_eq!((parts.clone(), left), (vec![10 * coin, 10 * coin, 5 * coin], 0));
        assert_eq!(parts.iter().sum::<u128>(), 25 * coin);
        // Fits one epoch: one award. Headroom for later epochs is not touched.
        assert_eq!(plan_split(5 * coin, fee, &[10 * coin + fee, 10 * coin]).unwrap(), (vec![5 * coin], 0));
        // Not enough epochs listed: the plan covers what it can and says what remains; it never exceeds the task.
        let (parts, left) = plan_split(25 * coin, fee, &[10 * coin + fee, 10 * coin + fee]).unwrap();
        assert_eq!((parts, left), (vec![10 * coin, 10 * coin], 5 * coin));
        // A dust remainder is avoided: 20.5 over 10 + 10 would leave 0.5 (under the 1 AGC minimum), so the second part gives some up.
        let (parts, left) = plan_split(20 * coin + coin / 2, fee, &[10 * coin + fee, 10 * coin + fee, 10 * coin + fee]).unwrap();
        assert_eq!((parts.clone(), left), (vec![10 * coin, 9 * coin + coin / 2, coin], 0));
        assert!(parts.iter().all(|p| *p >= coin));
        // A headroom the fee eats is an error, not a zero award.
        assert!(plan_split(5 * coin, fee, &[fee]).is_err());
        assert!(plan_split(coin / 2, fee, &[10 * coin]).is_err(), "under the minimum award");
    }
}
